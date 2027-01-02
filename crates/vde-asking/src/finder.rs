use std::{collections::BTreeMap, ops::Range, sync::Arc};

use regex::{Regex, RegexBuilder};
use toml::{Spanned, Value as Written};

use crate::{
    Flaw, FlawKind, Path, Place, Template, Value, Values, asker::Found, template::percent_encoded,
};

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
    Built(Arc<Built>),
}

#[derive(Debug)]
struct Built {
    template: Template,
    from: BTreeMap<String, Finder>,
}

impl Finder {
    pub fn read(written: &Spanned<Written>) -> Result<Self, Flaw> {
        Self::knowing(written, &|_| false)
    }

    pub fn knowing(
        written: &Spanned<Written>,
        is_known: &dyn Fn(&str) -> bool,
    ) -> Result<Self, Flaw> {
        let at = written.span();

        let ways = match written.get_ref() {
            Written::Array(all) if (1..=MOST_WAYS).contains(&all.len()) => all
                .iter()
                .map(|way| way_in(way, &at, is_known))
                .collect::<Result<Vec<_>, _>>(),

            other => way_in(other, &at, is_known).map(|way| vec![way]),
        };

        ways.map(Self)
    }

    pub fn finds(&self, answer: &Found) -> Option<Value> {
        self.finds_with(answer, &Values::default())
    }

    pub fn finds_with(&self, answer: &Found, given: &Values) -> Option<Value> {
        self.0.iter().find_map(|way| way.finds(answer, given))
    }

    pub fn finds_in(&self, answer: &Found, item: &serde_json::Value) -> Option<Value> {
        self.0.iter().find_map(|way| match way {
            Way::Path(path) => Value::found(path.one(item)?),
            other => other.finds(answer, &Values::default()),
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
    fn finds(&self, answer: &Found, given: &Values) -> Option<Value> {
        match self {
            Self::Built(built) => {
                let found: Values = built
                    .from
                    .iter()
                    .filter_map(|(name, finder)| Some((name.clone(), finder.finds(answer)?)))
                    .collect();
                let given: Values = given
                    .iter()
                    .filter(|(name, _)| built.template.names().any(|wanted| wanted == *name))
                    .filter_map(|(name, value)| {
                        let text = percent_encoded(&value.written()?);

                        Some((name.to_owned(), Value::text(text)))
                    })
                    .collect();

                let values = given.joined(&found);

                built
                    .template
                    .filled(&values, Place::Plain)
                    .ok()
                    .map(Value::text)
            }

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

fn way_in(
    written: &Written,
    at: &Range<usize>,
    is_known: &dyn Fn(&str) -> bool,
) -> Result<Way, Flaw> {
    if let Written::Table(table) = written
        && let Some(build) = table.get("build")
    {
        return built_in(table, build, at, is_known).map(|built| Way::Built(Arc::new(built)));
    }

    plain_way_in(written).map_err(|kind| kind.within(at.clone()))
}

fn built_in(
    table: &toml::Table,
    build: &Written,
    at: &Range<usize>,
    is_known: &dyn Fn(&str) -> bool,
) -> Result<Built, Flaw> {
    const PARTS: [&str; 2] = ["build", "from"];

    let refused = || FlawKind::Finder.within(at.clone());
    let build = build.as_str().ok_or_else(refused)?;

    if table.keys().any(|name| !PARTS.contains(&name.as_str())) {
        return Err(refused());
    }

    let from: BTreeMap<String, Finder> = match table.get("from") {
        None => BTreeMap::new(),

        Some(from) => from
            .as_table()
            .ok_or_else(refused)?
            .iter()
            .map(|(name, way)| {
                let way = plain_way_in(way).map_err(|kind| kind.within(at.clone()))?;

                Ok((name.clone(), Finder(vec![way])))
            })
            .collect::<Result<_, Flaw>>()?,
    };
    let template = Template::within(build, at.clone())?;

    template.checked(&|name| from.contains_key(name) || is_known(name))?;
    Ok(Built { template, from })
}

fn plain_way_in(written: &Written) -> Result<Way, FlawKind> {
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
