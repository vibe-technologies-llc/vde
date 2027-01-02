use std::{ops::Range, sync::Arc};

use regex::{Regex, RegexBuilder};
use toml::{Spanned, Value as Written};

use crate::{Flaw, FlawKind, Path, Value, asker::Found};

const MOST_WAYS: usize = 8;
const LONGEST_PATTERN: usize = 1024;

#[derive(Clone, Debug)]
pub struct Finder(Vec<Way>);

#[derive(Clone, Debug)]
enum Way {
    Path(Path),
    Header(String),
    Text,
    Pattern(Arc<Regex>, usize),
}

impl Finder {
    pub fn read(written: &Spanned<Written>) -> Result<Self, Flaw> {
        Self::within(written.get_ref(), written.span())
    }

    pub fn within(written: &Written, at: Range<usize>) -> Result<Self, Flaw> {
        let ways = match written {
            Written::Array(all) if (1..=MOST_WAYS).contains(&all.len()) => {
                all.iter().map(way_in).collect::<Result<Vec<_>, _>>()
            }

            other => way_in(other).map(|way| vec![way]),
        };

        ways.map(Self).map_err(|kind| kind.within(at))
    }

    pub fn whole_text() -> Self {
        Self(vec![Way::Text])
    }

    pub fn header(name: &str) -> Self {
        Self(vec![Way::Header(name.to_owned())])
    }

    pub fn path(said: &str) -> Result<Self, FlawKind> {
        Ok(Self(vec![Way::Path(Path::read(said)?)]))
    }

    pub fn pattern(said: &str, group: usize) -> Result<Self, FlawKind> {
        Ok(Self(vec![pattern_in(said, group)?]))
    }

    pub fn finds(&self, answer: &Found) -> Option<Value> {
        self.0.iter().find_map(|way| way.finds(answer))
    }

    pub fn finds_in(&self, answer: &Found, item: &serde_json::Value) -> Option<Value> {
        self.0.iter().find_map(|way| match way {
            Way::Path(path) => Value::found(path.one(item)?),
            other => other.finds(answer),
        })
    }

    pub fn finds_all<'a>(&self, answer: &'a Found) -> Vec<&'a serde_json::Value> {
        let Some(json) = answer.json() else {
            return Vec::new();
        };

        self.0
            .iter()
            .filter_map(|way| match way {
                Way::Path(path) => Some(path.all(json)),
                _ => None,
            })
            .find(|found| !found.is_empty())
            .unwrap_or_default()
    }
}

impl Way {
    fn finds(&self, answer: &Found) -> Option<Value> {
        match self {
            Self::Path(path) => Value::found(path.one(answer.json()?)?),
            Self::Header(name) => answer.header(name).map(Value::text),

            Self::Text => {
                let text = answer.text()?.trim();

                (!text.is_empty()).then(|| Value::found(&serde_json::Value::from(text)))?
            }

            Self::Pattern(pattern, group) => {
                let found = pattern.captures(answer.text()?)?.get(*group)?;

                Value::found(&serde_json::Value::from(found.as_str()))
            }
        }
    }
}

fn way_in(written: &Written) -> Result<Way, FlawKind> {
    let text = |value: &Written| value.as_str().map(str::to_owned).ok_or(FlawKind::Finder);

    let Written::Table(table) = written else {
        return Path::read(&text(written)?).map(Way::Path);
    };

    if let Some(header) = table.get("header").filter(|_| table.len() == 1) {
        return Ok(Way::Header(text(header)?));
    }

    if table.len() == 1 && table.get("text").and_then(Written::as_bool) == Some(true) {
        return Ok(Way::Text);
    }

    let group = match table.get("group") {
        None => 0,
        Some(group) => group
            .as_integer()
            .and_then(|group| usize::try_from(group).ok())
            .ok_or(FlawKind::Finder)?,
    };

    match table.get("pattern") {
        Some(pattern) if table.len() == 1 + usize::from(table.contains_key("group")) => {
            pattern_in(&text(pattern)?, group)
        }

        _ => Err(FlawKind::Finder),
    }
}

fn pattern_in(said: &str, group: usize) -> Result<Way, FlawKind> {
    const MOST_BYTES: usize = 1024 * 1024;

    let refused = || FlawKind::Pattern {
        said: said.to_owned(),
    };

    if said.len() > LONGEST_PATTERN {
        return Err(refused());
    }

    RegexBuilder::new(said)
        .size_limit(MOST_BYTES)
        .dfa_size_limit(MOST_BYTES)
        .build()
        .ok()
        .filter(|pattern| group < pattern.captures_len())
        .map(|pattern| Way::Pattern(Arc::new(pattern), group))
        .ok_or_else(refused)
}
