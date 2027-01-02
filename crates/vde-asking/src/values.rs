use std::{collections::BTreeMap, fmt, sync::Arc};

use vde_core::Secret;

const LONGEST_FOUND: usize = 64 * 1024;

#[derive(Clone, PartialEq, Eq)]
pub struct Attached {
    pub name: String,
    pub kind: String,
    pub bytes: Arc<[u8]>,
}

#[derive(Clone, PartialEq)]
pub enum Value {
    Text(String),
    Exact(serde_json::Value),
    Secret(Secret),
    File(Attached),
}

#[derive(Clone, Default, PartialEq)]
pub struct Values(BTreeMap<String, Value>);

impl Value {
    pub fn text(text: impl Into<String>) -> Self {
        Self::Text(text.into())
    }

    pub fn found(found: &serde_json::Value) -> Option<Self> {
        match found {
            serde_json::Value::String(text) if text.len() <= LONGEST_FOUND => {
                Some(Self::Text(text.clone()))
            }

            serde_json::Value::Number(_) | serde_json::Value::Bool(_) => {
                Some(Self::Exact(found.clone()))
            }

            _ => None,
        }
    }

    pub fn written(&self) -> Option<String> {
        match self {
            Self::Text(text) => Some(text.clone()),
            Self::Exact(exact) => Some(exact.to_string()),
            Self::Secret(secret) => Some(secret.reveal().to_owned()),
            Self::File(_) => None,
        }
    }

    pub fn in_json(&self) -> Option<serde_json::Value> {
        match self {
            Self::Exact(exact) => Some(exact.clone()),
            other => other.written().map(serde_json::Value::String),
        }
    }
}

impl Values {
    pub fn with(mut self, name: &str, value: Value) -> Self {
        self.sets(name, value);
        self
    }

    pub fn sets(&mut self, name: &str, value: Value) {
        self.0.insert(name.to_owned(), value);
    }

    pub fn get(&self, name: &str) -> Option<&Value> {
        self.0.get(name)
    }

    pub fn written(&self, name: &str) -> Option<String> {
        self.get(name)?.written()
    }

    pub fn joined(mut self, others: &Self) -> Self {
        self.0.extend(
            others
                .0
                .iter()
                .map(|(name, value)| (name.clone(), value.clone())),
        );
        self
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &Value)> {
        self.0.iter().map(|(name, value)| (name.as_str(), value))
    }

    pub fn secrets(&self) -> impl Iterator<Item = &Secret> {
        self.0.values().filter_map(|value| match value {
            Value::Secret(secret) if !secret.is_empty() => Some(secret),
            _ => None,
        })
    }
}

impl FromIterator<(String, Value)> for Values {
    fn from_iter<All: IntoIterator<Item = (String, Value)>>(all: All) -> Self {
        Self(all.into_iter().collect())
    }
}

impl fmt::Debug for Attached {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "File of {} bytes", self.bytes.len())
    }
}

impl fmt::Debug for Value {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Text(_) => formatter.write_str("Text"),
            Self::Exact(_) => formatter.write_str("Exact"),
            Self::Secret(_) => formatter.write_str("Secret"),
            Self::File(file) => file.fmt(formatter),
        }
    }
}

impl fmt::Debug for Values {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

#[cfg(test)]
mod tests {
    use vde_core::Secret;

    use super::{Attached, Value, Values};

    #[test]
    fn nothing_that_was_given_is_seen_when_values_are_written_to_a_log() {
        let values = Values::default()
            .with("key", Value::Secret(Secret::of("tern-4711")))
            .with("link", Value::text("https://one.example/?token=gull"))
            .with(
                "file",
                Value::File(Attached {
                    name: "harbour.torrent".to_owned(),
                    kind: String::new(),
                    bytes: b"cormorant".as_slice().into(),
                }),
            );
        let said = format!("{values:?}");

        for hidden in ["tern", "gull", "harbour", "cormorant"] {
            assert!(!said.contains(hidden), "{said}");
        }

        assert!(said.contains("key") && said.contains("link"));
    }
}
