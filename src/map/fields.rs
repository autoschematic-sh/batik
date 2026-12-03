use std::{borrow::Cow, fmt};

use anyhow::Result;
use autoschematic_core::util::RON;
use serde::{
    Deserialize, Deserializer,
    de::{EnumAccess, MapAccess, SeqAccess, VariantAccess, Visitor},
};

/// Keep source slices when a decoder can borrow them. For an escaped or folded
/// string the decoder may only have a computed value, so only its field is known.
enum Value<'a> {
    Text(Cow<'a, str>),
    Map(Vec<(String, Value<'a>)>),
    Seq(Vec<Value<'a>>),
    Other,
}

struct Values;

impl<'de> Deserialize<'de> for Value<'de> {
    fn deserialize<D: Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        de.deserialize_any(Values)
    }
}

impl<'de> Visitor<'de> for Values {
    type Value = Value<'de>;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a resource definition")
    }

    fn visit_borrowed_str<E>(self, text: &'de str) -> Result<Self::Value, E> {
        Ok(Value::Text(Cow::Borrowed(text)))
    }
    fn visit_str<E>(self, text: &str) -> Result<Self::Value, E> {
        Ok(Value::Text(Cow::Owned(text.into())))
    }
    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
        let mut entries = Vec::new();
        while let Some((key, value)) = map.next_entry::<ron::Value, Value>()? {
            let key = match key {
                ron::Value::String(name) => name,
                other => ron::to_string(&other).unwrap_or_default(),
            };
            entries.push((key, value));
        }
        Ok(Value::Map(entries))
    }
    fn visit_seq<S: SeqAccess<'de>>(self, mut seq: S) -> Result<Self::Value, S::Error> {
        let mut values = Vec::new();
        while let Some(value) = seq.next_element()? {
            values.push(value);
        }
        Ok(Value::Seq(values))
    }
    fn visit_some<D: Deserializer<'de>>(self, de: D) -> Result<Self::Value, D::Error> {
        Value::deserialize(de)
    }
    fn visit_enum<A: EnumAccess<'de>>(self, tagged: A) -> Result<Self::Value, A::Error> {
        tagged.variant::<String>()?.1.newtype_variant()
    }
    fn visit_unit<E>(self) -> Result<Self::Value, E> {
        Ok(Value::Other)
    }
    fn visit_none<E>(self) -> Result<Self::Value, E> {
        Ok(Value::Other)
    }
    fn visit_bool<E>(self, _: bool) -> Result<Self::Value, E> {
        Ok(Value::Other)
    }
    fn visit_u64<E>(self, _: u64) -> Result<Self::Value, E> {
        Ok(Value::Other)
    }
    fn visit_i64<E>(self, _: i64) -> Result<Self::Value, E> {
        Ok(Value::Other)
    }
    fn visit_u128<E>(self, _: u128) -> Result<Self::Value, E> {
        Ok(Value::Other)
    }
    fn visit_i128<E>(self, _: i128) -> Result<Self::Value, E> {
        Ok(Value::Other)
    }
    fn visit_f64<E>(self, _: f64) -> Result<Self::Value, E> {
        Ok(Value::Other)
    }
    fn visit_char<E>(self, _: char) -> Result<Self::Value, E> {
        Ok(Value::Other)
    }
    fn visit_bytes<E>(self, _: &[u8]) -> Result<Self::Value, E> {
        Ok(Value::Other)
    }
}

fn visit(value: Value, path: &mut String, report: &mut impl FnMut(&str, Cow<str>)) {
    let parent = path.len();
    match value {
        Value::Text(text) => report(if path.is_empty() { "$" } else { path }, text),
        Value::Map(entries) => {
            for (key, child) in entries {
                if !key.is_empty() && key.chars().all(|c| c == '_' || c.is_alphanumeric()) {
                    if parent > 0 {
                        path.push('.');
                    }
                    path.push_str(&key);
                } else {
                    path.push_str(&format!("[{}]", serde_json::Value::String(key)));
                }
                visit(child, path, report);
                path.truncate(parent);
            }
        }
        Value::Seq(items) => {
            for (index, child) in items.into_iter().enumerate() {
                path.push_str(&format!("[{index}]"));
                visit(child, path, report);
                path.truncate(parent);
            }
        }
        Value::Other => {}
    }
}

pub(super) fn scan(
    ext: &str,
    source: &str,
    mut report: impl FnMut(&str, &str, Option<usize>),
) -> Result<()> {
    let docs: Vec<Value> = match ext {
        "ron" => vec![RON.from_str(source)?],
        "json" => vec![serde_json::from_str(source)?],
        "yaml" | "yml" => serde_saphyr::from_multiple(source)?,
        _ => return Ok(()),
    };
    let newlines: Vec<_> = source.match_indices('\n').map(|(i, _)| i).collect();
    let multiple = docs.len() > 1;
    for (i, doc) in docs.into_iter().enumerate() {
        let mut path = if multiple {
            format!("document[{}]", i + 1)
        } else {
            String::new()
        };
        visit(doc, &mut path, &mut |field, text| {
            let line = match &text {
                Cow::Borrowed(slice) => (slice.as_ptr() as usize)
                    .checked_sub(source.as_ptr() as usize)
                    .filter(|&offset| offset <= source.len().saturating_sub(slice.len()))
                    .map(|offset| 1 + newlines.partition_point(|&i| i < offset)),
                Cow::Owned(_) => None,
            };
            report(field, &text, line);
        });
    }
    Ok(())
}
