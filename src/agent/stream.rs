use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};

use super::provider::Provider;

/// SSE records can cross HTTP chunks, including in the middle of a UTF-8 character.
#[derive(Default)]
pub struct Events {
    line: Vec<u8>,
    data: String,
}

impl Events {
    pub fn feed(&mut self, bytes: &[u8], mut event: impl FnMut(&str) -> Result<()>) -> Result<()> {
        for part in bytes.split_inclusive(|byte| *byte == b'\n') {
            self.line.extend_from_slice(part);
            if part.last() != Some(&b'\n') {
                continue;
            }
            let line = std::str::from_utf8(&self.line)?.trim_end_matches(['\r', '\n']);
            if line.is_empty() {
                if !self.data.is_empty() {
                    event(self.data.trim_end_matches('\n'))?;
                    self.data.clear();
                }
            } else if let Some(data) = line.strip_prefix("data:") {
                self.data.push_str(data.strip_prefix(' ').unwrap_or(data));
                self.data.push('\n');
            }
            self.line.clear();
        }
        Ok(())
    }
}

pub struct Stream {
    provider: Provider,
    message: Value,
    arguments: String,
    text: String,
    open_block: Option<usize>,
    pub completed: bool,
}

impl Stream {
    pub fn new(provider: Provider) -> Self {
        Self {
            provider,
            message: Value::Null,
            arguments: String::new(),
            text: String::new(),
            open_block: None,
            completed: false,
        }
    }

    pub fn event(&mut self, data: &str, delta: &mut impl FnMut(&str)) -> Result<()> {
        if self.completed {
            return Ok(());
        }
        if data == "[DONE]" {
            ensure!(
                self.provider == Provider::Compatible,
                "The provider ended the stream before completion"
            );
            self.completed = true;
            return Ok(());
        }
        let value: Value = serde_json::from_str(data).context("Reading provider stream event")?;
        if let Some(error) = value.get("error").filter(|v| !v.is_null()) {
            bail!(
                "Model provider: {}",
                error["message"].as_str().unwrap_or("Stream failed")
            );
        }
        match self.provider {
            Provider::OpenAi => match value["type"].as_str() {
                Some("response.output_text.delta" | "response.refusal.delta") => {
                    if let Some(text) = value["delta"].as_str() {
                        delta(text);
                    }
                }
                Some("response.completed") => {
                    self.message = value["response"].clone();
                    self.completed = true;
                }
                Some("response.failed" | "response.incomplete")
                    if value["response"]["usage"].is_object() =>
                {
                    self.message = value["response"].clone();
                    self.completed = true;
                }
                Some("response.failed" | "response.incomplete" | "error") => bail!(
                    "OpenAI stream stopped: {}",
                    value
                        .pointer("/response/error/message")
                        .or_else(|| value.pointer("/response/incomplete_details/reason"))
                        .or_else(|| value.get("message"))
                        .and_then(Value::as_str)
                        .unwrap_or("Incomplete response")
                ),
                _ => {}
            },
            Provider::Anthropic => match value["type"].as_str() {
                Some("message_start") => {
                    ensure!(
                        self.message.is_null() && value["message"]["content"].is_array(),
                        "Invalid Claude message start"
                    );
                    self.message = value["message"].clone();
                }
                Some("content_block_start") => {
                    let blocks = self.message["content"]
                        .as_array_mut()
                        .context("Missing Claude message start")?;
                    ensure!(
                        value["index"].as_u64() == Some(blocks.len() as u64),
                        "Unexpected Claude block index"
                    );
                    ensure!(
                        self.open_block.is_none() && value["content_block"].is_object(),
                        "Overlapping Claude content blocks"
                    );
                    self.open_block = Some(blocks.len());
                    self.arguments.clear();
                    blocks.push(value["content_block"].clone());
                }
                Some("content_block_delta") => {
                    let index = value["index"]
                        .as_u64()
                        .context("Missing Claude block index")?
                        as usize;
                    ensure!(
                        self.open_block == Some(index),
                        "Unexpected Claude block delta"
                    );
                    let block = self.message["content"]
                        .get_mut(index)
                        .context("Missing Claude block")?;
                    let part = &value["delta"];
                    let field = match part["type"].as_str() {
                        Some("input_json_delta") => {
                            self.arguments.push_str(
                                part["partial_json"]
                                    .as_str()
                                    .context("Missing tool arguments")?,
                            );
                            return Ok(());
                        }
                        Some("text_delta") => "text",
                        Some("thinking_delta") => "thinking",
                        Some("signature_delta") => "signature",
                        _ => return Ok(()),
                    };
                    let fragment = part[field].as_str().context("Invalid Claude delta")?;
                    if field == "text" {
                        delta(fragment);
                    }
                    // Coalesce potentially many small fragments in a String until the block ends.
                    if field == "signature" {
                        block[field] =
                            json!(format!("{}{fragment}", block[field].as_str().unwrap_or("")));
                    } else {
                        self.text.push_str(fragment);
                    }
                }
                Some("content_block_stop") => {
                    let i = value["index"]
                        .as_u64()
                        .context("Missing Claude block index")?
                        as usize;
                    ensure!(
                        self.open_block.take() == Some(i),
                        "Unexpected Claude block stop"
                    );
                    let block = self.message["content"]
                        .get_mut(i)
                        .context("Missing Claude block")?;
                    if !self.arguments.is_empty() {
                        block["input"] = serde_json::from_str(&self.arguments)
                            .context("Incomplete Claude tool arguments")?;
                        self.arguments.clear();
                    }
                    if !self.text.is_empty() {
                        let field = if block["type"] == "thinking" {
                            "thinking"
                        } else {
                            "text"
                        };
                        block[field] = json!(format!(
                            "{}{}",
                            block[field].as_str().unwrap_or(""),
                            self.text
                        ));
                        self.text.clear();
                    }
                }
                Some("message_delta") => {
                    self.message["stop_reason"] = value["delta"]["stop_reason"].clone();
                    if let Some(usage) = value["usage"].as_object() {
                        for (k, v) in usage {
                            if !v.is_null() {
                                self.message["usage"][k] = v.clone();
                            }
                        }
                    }
                }
                Some("message_stop") => {
                    ensure!(
                        self.open_block.is_none() && self.message.is_object(),
                        "Incomplete Claude content block"
                    );
                    self.completed = true;
                }
                _ => {}
            },
            Provider::Compatible => {
                if self.message.is_null() {
                    self.message = json!({"choices":[{"message":{"role":"assistant"}}]});
                }
                if let Some(usage) = value.get("usage").filter(|v| v.is_object()) {
                    self.message["usage"] = usage.clone();
                }
                let Some(choice) = value["choices"].get(0) else {
                    return Ok(());
                };
                let target = &mut self.message["choices"][0];
                if !choice["finish_reason"].is_null() {
                    target["finish_reason"] = choice["finish_reason"].clone();
                }
                if let Some(text) = choice["delta"]["content"].as_str() {
                    delta(text);
                    self.text.push_str(text);
                }
                for call in choice["delta"]["tool_calls"]
                    .as_array()
                    .into_iter()
                    .flatten()
                {
                    ensure!(call["index"] == 0, "Parallel tool calls are unavailable");
                    let message = &mut target["message"];
                    if message["tool_calls"].is_null() {
                        message["tool_calls"] = json!([{"type":"function","function":{}}]);
                    }
                    let tool = &mut message["tool_calls"][0];
                    if let Some(id) = call["id"].as_str() {
                        tool["id"] = json!(id);
                    }
                    if let Some(kind) = call["type"].as_str() {
                        ensure!(kind == "function", "Unexpected tool type");
                    }
                    if let Some(name) = call["function"]["name"].as_str() {
                        tool["function"]["name"] = json!(format!(
                            "{}{name}",
                            tool["function"]["name"].as_str().unwrap_or("")
                        ));
                    }
                    if let Some(fragment) = call["function"]["arguments"].as_str() {
                        self.arguments.push_str(fragment);
                    }
                }
            }
        }
        Ok(())
    }

    pub fn finish(mut self) -> Result<Value> {
        ensure!(
            self.completed,
            "The provider stream ended before completion"
        );
        if self.provider == Provider::Compatible {
            ensure!(
                self.message.pointer("/choices/0/message").is_some(),
                "Empty compatible provider stream"
            );
            let message = &mut self.message["choices"][0]["message"];
            message["content"] = json!(self.text);
            if !message["tool_calls"].is_null() {
                message["tool_calls"][0]["function"]["arguments"] = json!(self.arguments);
            }
        }
        Ok(self.message)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_stream_reassembles_utf8_usage_and_tool_arguments_across_http_chunks() -> Result<()> {
        let values = [
            json!({"type":"message_start","message":{"content":[],"usage":{"input_tokens":8}}}),
            json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"café"}}),
            json!({"type":"content_block_stop","index":0}),
            json!({"type":"content_block_start","index":1,"content_block":{"type":"tool_use","name":"autoschematic","id":"c","input":{}}}),
            json!({"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"action\""}}),
            json!({"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":":\"project\"}"}}),
            json!({"type":"content_block_stop","index":1}),
            json!({"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"output_tokens":4}}),
            json!({"type":"message_stop"}),
        ];
        let mut decoder = Events::default();
        let mut stream = Stream::new(Provider::Anthropic);
        let mut text = String::new();
        for value in values {
            let wire = format!(": heartbeat\r\nevent: message\r\ndata: {value}\r\n\r\n");
            for chunk in wire.as_bytes().chunks(1) {
                decoder.feed(chunk, |s| stream.event(s, &mut |part| text.push_str(part)))?;
            }
        }
        let final_message = stream.finish()?;
        assert_eq!(text, "café");
        assert_eq!(final_message["content"][1]["input"]["action"], "project");
        assert_eq!(
            final_message["usage"],
            json!({"input_tokens":8,"output_tokens":4})
        );
        Ok(())
    }

    #[test]
    fn responses_requires_completion_and_keeps_native_items_for_the_next_step() -> Result<()> {
        let mut stream = Stream::new(Provider::OpenAi);
        let mut parts = String::new();
        stream.event(
            &json!({"type":"response.output_text.delta","delta":"Review"}).to_string(),
            &mut |s| parts.push_str(s),
        )?;
        assert_eq!(parts, "Review");
        assert!(!stream.completed);
        let response = json!({"status":"completed","output":[{"type":"function_call","namespace":"batik","id":"call"}]});
        stream.event(
            &json!({"type":"response.completed","response":response}).to_string(),
            &mut |_| {},
        )?;
        assert_eq!(stream.finish()?, response);
        for provider in [Provider::OpenAi, Provider::Compatible, Provider::Anthropic] {
            assert!(Stream::new(provider).finish().is_err());
        }
        let mut empty = Stream::new(Provider::Compatible);
        empty.event("[DONE]", &mut |_| {})?;
        assert!(empty.finish().is_err());
        Ok(())
    }
}
