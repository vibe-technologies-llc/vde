use std::collections::BTreeMap;

use serde_json::Value;

use crate::{
    error::{Bound, Error, Garbled},
    limits,
};

pub(crate) fn parsed(bytes: &[u8]) -> Result<Value, Error> {
    if depth_of(bytes) > limits::DEPTH {
        return Err(Error::TooMuch(Bound::Depth));
    }

    let value: Value =
        serde_json::from_slice(bytes).map_err(|_| Error::NotUnderstood(Garbled::Json))?;

    if has_too_many_entries(&value) {
        return Err(Error::TooMuch(Bound::Entries));
    }

    Ok(value)
}

fn depth_of(bytes: &[u8]) -> usize {
    let mut depth = 0_usize;
    let mut deepest = 0;
    let mut in_text = false;
    let mut escaped = false;

    for byte in bytes {
        if in_text {
            in_text = escaped || *byte != b'"';
            escaped = !escaped && *byte == b'\\';
            continue;
        }

        match byte {
            b'"' => in_text = true,

            b'{' | b'[' => {
                depth += 1;
                deepest = deepest.max(depth);
            }

            b'}' | b']' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }

    deepest
}

fn has_too_many_entries(value: &Value) -> bool {
    match value {
        Value::Array(items) => {
            items.len() > limits::ENTRIES || items.iter().any(has_too_many_entries)
        }

        Value::Object(fields) => {
            fields.len() > limits::ENTRIES || fields.values().any(has_too_many_entries)
        }

        _ => false,
    }
}

pub(crate) fn clean(raw: &str) -> String {
    clean_up_to(raw, limits::TEXT)
}

pub(crate) fn clean_up_to(raw: &str, most: usize) -> String {
    let mut out = String::new();
    let mut letters = raw.chars().peekable();

    while let Some(letter) = letters.next() {
        if out.len() + letter.len_utf8() > most {
            break;
        }

        match letter {
            '\u{1b}' => match letters.next() {
                Some('[') => {
                    let _ = letters.find(|end| ('\u{40}'..='\u{7e}').contains(end));
                }

                Some(']') => {
                    while let Some(end) = letters.next() {
                        if end == '\u{7}' || (end == '\u{1b}' && letters.next().is_some()) {
                            break;
                        }
                    }
                }

                _ => {}
            },
            '\t' | '\n' => out.push(' '),
            other if is_shown(other) => out.push(other),
            _ => {}
        }
    }

    out
}

pub(crate) fn is_shown(letter: char) -> bool {
    !letter.is_control()
        && !matches!(
            letter,
            '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
        )
}

pub(crate) trait Fields {
    fn at(&self, name: &str) -> &Value;
    fn text(&self, name: &str) -> Option<String>;
    fn whole(&self, name: &str) -> Option<u64>;
    fn signed(&self, name: &str) -> Option<i64>;
    fn flag(&self, name: &str) -> Option<bool>;
    fn items(&self, name: &str) -> &[Value];
    fn texts(&self, name: &str) -> Vec<String>;
    fn entries(&self, name: &str) -> Vec<(String, &Value)>;
    fn labels(&self, name: &str) -> BTreeMap<String, String>;
}

impl Fields for Value {
    fn at(&self, name: &str) -> &Value {
        self.get(name).unwrap_or(&Value::Null)
    }

    fn text(&self, name: &str) -> Option<String> {
        self.at(name)
            .as_str()
            .map(clean)
            .filter(|text| !text.is_empty())
    }

    fn whole(&self, name: &str) -> Option<u64> {
        self.at(name).as_u64()
    }

    fn signed(&self, name: &str) -> Option<i64> {
        self.at(name).as_i64()
    }

    fn flag(&self, name: &str) -> Option<bool> {
        self.at(name).as_bool()
    }

    fn items(&self, name: &str) -> &[Value] {
        self.at(name).as_array().map_or(&[], Vec::as_slice)
    }

    fn texts(&self, name: &str) -> Vec<String> {
        self.items(name)
            .iter()
            .filter_map(Value::as_str)
            .map(clean)
            .collect()
    }

    fn entries(&self, name: &str) -> Vec<(String, &Value)> {
        self.at(name)
            .as_object()
            .into_iter()
            .flatten()
            .map(|(key, value)| (clean(key), value))
            .collect()
    }

    fn labels(&self, name: &str) -> BTreeMap<String, String> {
        self.entries(name)
            .into_iter()
            .map(|(key, value)| (key, clean(value.as_str().unwrap_or_default())))
            .collect()
    }
}

pub(crate) fn listed(value: &Value) -> Result<&[Value], Error> {
    match value {
        Value::Array(items) => Ok(items),
        Value::Null => Ok(&[]),
        _ => Err(Error::NotUnderstood(Garbled::Shape)),
    }
}
