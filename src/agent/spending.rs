use std::collections::BTreeMap;

use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

use super::provider::Provider;

pub const MAX_OUTPUT: u64 = 8192;

#[derive(Clone, Copy, Deserialize, Serialize)]
pub struct Rates {
    pub input: f64,
    pub output: f64,
}

impl Rates {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            [self.input, self.output]
                .iter()
                .all(|r| r.is_finite() && (0.0..=1_000_000.0).contains(r)),
            "Enter non-negative USD rates per million tokens"
        );
        Ok(())
    }
}

#[derive(Clone, Copy, Default)]
pub struct Tokens {
    pub input: u64,
    pub output: u64,
    pub cached: u64,
    pub written: u64,
    pub long_write: u64,
    pub reported: bool,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Spending {
    pub limit: Option<f64>,
    pub spent_micros: u64,
    pub held_micros: u64,
    pub unpriced: usize,
    pub by_model: BTreeMap<String, u64>,
    rates: BTreeMap<String, Rates>,
}

#[derive(Clone, Copy)]
pub struct Price {
    rates: Rates,
    cached: f64,
    write: f64,
    long_write: f64,
    tier: Option<(u64, f64, f64)>,
}

impl Price {
    fn total(self, t: Tokens) -> f64 {
        let (input_factor, output_factor) = self
            .tier
            .filter(|(limit, _, _)| t.input > *limit)
            .map(|(_, i, o)| (i, o))
            .unwrap_or((1.0, 1.0));
        let cached = t.cached.min(t.input);
        let written = t.written.min(t.input - cached);
        let long = t.long_write.min(written);
        ((t.input - cached - written) as f64 * self.rates.input
            + cached as f64 * self.cached
            + (written - long) as f64 * self.write
            + long as f64 * self.long_write)
            * input_factor
            + t.output as f64 * self.rates.output * output_factor
    }
}

fn key(provider: Provider, model: &str) -> String {
    format!("{provider:?}/{model}")
}

impl Spending {
    pub fn configure(
        &mut self,
        provider: Provider,
        model: &str,
        limit: Option<f64>,
        rates: Option<Rates>,
    ) -> Result<()> {
        ensure!(
            limit.is_none_or(|v| v.is_finite() && (0.0..=1_000_000.0).contains(&v)),
            "Enter a non-negative conversation limit in USD"
        );
        let model = key(provider, model);
        if let Some(rates) = rates {
            rates.validate()?;
            self.rates.insert(model, rates);
        } else {
            self.rates.remove(&model);
        }
        self.limit = limit;
        Ok(())
    }

    pub fn custom(&self, provider: Provider, model: &str) -> Option<&Rates> {
        self.rates.get(&key(provider, model))
    }

    pub fn price(&self, provider: Provider, model: &str) -> Option<Price> {
        if let Some(r) = self.custom(provider, model) {
            return Some(Price {
                rates: *r,
                cached: r.input,
                write: r.input,
                long_write: r.input,
                tier: None,
            });
        }
        // Standard API rates, USD per million tokens, December 2026. Custom models use explicit rates.
        let (input, output, cached, write, tier) = match (provider, model) {
            (Provider::OpenAi, "gpt-6.2-sol" | "gpt-6.1-sol") => {
                (2., 10., 0.1, 2.5, Some((272_000, 2., 1.5)))
            }
            (Provider::OpenAi, "gpt-6.2-astra") => (8., 40., 0.4, 10., Some((272_000, 2., 1.5))),
            (Provider::Anthropic, "claude-opus-5-5") => (2., 10., 0.2, 2.5, None),
            (Provider::Anthropic, "claude-sonnet-5-5") => (1., 5., 0.1, 1.25, None),
            (Provider::Anthropic, "claude-haiku-5-5") => {
                (0.05, 0.25, 0.005, 0.0625, Some((100_000, 5., 5.)))
            }
            _ => return None,
        };
        Some(Price {
            rates: Rates { input, output },
            cached,
            write,
            long_write: if provider == Provider::OpenAi {
                2.5 * input
            } else {
                2. * input
            },
            tier,
        })
    }

    /// Bound the whole next request, including the system prompt and tools. One UTF-8 byte per
    /// input token plus framing is deliberately conservative. Reduce the generation cap to fit.
    pub fn quote(
        &self,
        price: Option<Price>,
        input_bound: u64,
        subscription: bool,
    ) -> Result<Quote> {
        let mut result = Quote {
            price,
            hold: 0,
            max_output: MAX_OUTPUT,
        };
        let Some(limit) = self.limit else {
            return Ok(result);
        };
        ensure!(
            !subscription,
            "Manage ChatGPT plan limits in ChatGPT Settings or select an API connection for a USD budget"
        );
        let price = price.ok_or_else(|| {
            anyhow::anyhow!("Set input and output rates for this model before using a USD limit")
        })?;
        let remaining = ((limit * 1_000_000.).floor() as u64)
            .saturating_sub(self.spent_micros.saturating_add(self.held_micros));
        let mut t = Tokens {
            input: input_bound,
            written: if price.write > price.rates.input {
                input_bound
            } else {
                0
            },
            long_write: input_bound,
            ..Default::default()
        };
        let base = price.total(t);
        t.output = 1;
        let per_output = price.total(t) - base;
        ensure!(
            remaining as f64 >= base + per_output,
            "The next request exceeds this conversation’s spending limit"
        );
        if per_output > 0.0 {
            result.max_output =
                (((remaining as f64 - base) / per_output).floor() as u64).min(MAX_OUTPUT);
        }
        ensure!(
            result.max_output >= 16,
            "The remaining budget is too small for a model response"
        );
        t.output = result.max_output;
        result.hold = price.total(t).ceil() as u64;
        ensure!(
            result.hold <= remaining,
            "The next request exceeds this conversation’s spending limit"
        );
        Ok(result)
    }

    pub fn settle(&mut self, provider: Provider, model: &str, quote: &Quote, tokens: Tokens) {
        if let Some(price) = quote.price
            && tokens.reported
        {
            self.held_micros = self.held_micros.saturating_sub(quote.hold);
            let cost = price.total(tokens).ceil() as u64;
            self.spent_micros = self.spent_micros.saturating_add(cost);
            let total = self
                .by_model
                .entry(format!("{} · {model}", provider.label()))
                .or_default();
            *total = total.saturating_add(cost);
        } else {
            self.unpriced += 1;
        }
    }
}

#[derive(Default)]
pub struct Quote {
    pub price: Option<Price>,
    pub hold: u64,
    pub max_output: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caps_apply_to_followups_and_cached_rates_match_the_selected_model() -> Result<()> {
        let mut book = Spending::default();
        let api = Provider::OpenAi;
        let model = "gpt-6.2-sol";
        book.configure(api, model, Some(0.01), None)?;
        let p = book.price(api, model);
        let quote = book.quote(p, 100, false)?;
        assert!(quote.max_output < MAX_OUTPUT);
        book.held_micros += quote.hold;
        assert!(book.quote(p, 100, false).is_err());
        book.settle(
            api,
            model,
            &quote,
            Tokens {
                input: 100,
                output: 10,
                cached: 20,
                written: 20,
                long_write: 10,
                reported: true,
            },
        );
        assert_eq!(book.spent_micros, 297);
        assert_eq!(book.held_micros, 0);
        assert!(book.quote(None, 100, false).is_err());
        assert!(book.quote(p, 100, true).is_err());
        let next = book.quote(p, 100, false)?;
        assert!(next.max_output < quote.max_output);
        book.held_micros += next.hold;
        book.settle(api, model, &next, Tokens::default());
        assert_eq!(book.held_micros, next.hold);
        assert_eq!(book.unpriced, 1);
        Ok(())
    }
}
