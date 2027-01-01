use std::{fmt, ops::Range};

use serde::de::DeserializeOwned;
use toml_edit::{Document, DocumentMut, Item, Key, TableLike, Value};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Skipped(Vec<Step>);

#[derive(Clone, Debug, PartialEq, Eq)]
enum Step {
    Named(String),
    At(usize),
}

impl Skipped {
    fn of(text: &str, wrong: &Range<usize>) -> Option<Self> {
        let file = Document::parse(text).ok()?;
        let mut way = Vec::new();

        goes_to(file.as_table(), wrong, &mut way).then_some(Self(way))
    }

    fn names(&self) -> Vec<&str> {
        self.0
            .iter()
            .map_while(|step| match step {
                Step::Named(name) => Some(name.as_str()),
                Step::At(_) => None,
            })
            .collect()
    }

    fn is_taken_out_of(&self, file: &mut DocumentMut) -> bool {
        let Some((last, before)) = self.0.split_last() else {
            return false;
        };
        let mut item = Some(file.as_item_mut());

        for step in before {
            item = item.and_then(|item| match step {
                Step::Named(name) => item.as_table_like_mut()?.get_mut(name),
                Step::At(at) => item.get_mut(*at),
            });
        }

        match (item, last) {
            (Some(item), Step::Named(name)) => item
                .as_table_like_mut()
                .is_some_and(|table| table.remove(name).is_some()),

            (Some(Item::Value(Value::Array(array))), Step::At(at)) if *at < array.len() => {
                array.remove(*at);
                true
            }

            (Some(Item::ArrayOfTables(tables)), Step::At(at)) if *at < tables.len() => {
                tables.remove(*at);
                true
            }

            _ => false,
        }
    }
}

impl fmt::Display for Skipped {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (nth, step) in self.0.iter().enumerate() {
            match step {
                Step::Named(name) if nth == 0 => formatter.write_str(name)?,
                Step::Named(name) => write!(formatter, ".{name}")?,
                Step::At(at) => write!(formatter, "[{at}]")?,
            }
        }

        Ok(())
    }
}

pub fn understood<T: DeserializeOwned>(
    text: &str,
) -> Result<(T, Vec<Skipped>), Box<toml::de::Error>> {
    let mut skipped = Vec::new();
    let mut left = None;

    loop {
        let text = left.as_deref().unwrap_or(text);

        let wrong = match toml::from_str(text) {
            Ok(read) => return Ok((read, skipped)),
            Err(wrong) => wrong,
        };
        let found = wrong
            .span()
            .and_then(|span| Skipped::of(text, &span))
            .and_then(|one| {
                let mut file: DocumentMut = text.parse().ok()?;

                one.is_taken_out_of(&mut file).then_some((one, file))
            });

        let Some((one, file)) = found else {
            return Err(Box::new(wrong));
        };

        skipped.push(one);
        left = Some(file.to_string());
    }
}

pub fn keep_what_was_skipped(
    skipped: &[Skipped],
    written: &DocumentMut,
    untouched: &DocumentMut,
    changed: &mut DocumentMut,
) {
    for one in skipped {
        let names = one.names();
        let said = |file: &DocumentMut| item_at(file, &names).map(|(_, item)| item.to_string());

        if said(untouched) == said(changed)
            && let Some((key, item)) = item_at(written, &names)
        {
            put_back(changed, &names, key, item);
        }
    }
}

fn goes_to(table: &dyn TableLike, wrong: &Range<usize>, way: &mut Vec<Step>) -> bool {
    let holds = |span: Option<Range<usize>>| {
        span.is_some_and(|span| span.start <= wrong.start && wrong.end <= span.end)
    };

    for (name, item) in table.iter() {
        way.push(Step::Named(name.to_owned()));

        let is_within = match item {
            Item::ArrayOfTables(tables) => tables.iter().enumerate().any(|(at, table)| {
                way.push(Step::At(at));

                let is_it = goes_to(table, wrong, way) || holds(table.span());

                if !is_it {
                    way.pop();
                }

                is_it
            }),

            Item::Value(Value::Array(array)) => array
                .iter()
                .position(|value| holds(value.span()))
                .inspect(|at| way.push(Step::At(*at)))
                .is_some(),

            item => item
                .as_table_like()
                .is_some_and(|table| goes_to(table, wrong, way)),
        };

        if is_within || holds(item.span()) || holds(table.key(name).and_then(Key::span)) {
            return true;
        }

        way.pop();
    }

    false
}

fn item_at<'a>(file: &'a DocumentMut, names: &[&str]) -> Option<(&'a Key, &'a Item)> {
    let (last, before) = names.split_last()?;

    before
        .iter()
        .try_fold(file.as_item(), |item, name| item.get(name))?
        .as_table_like()?
        .get_key_value(last)
}

fn put_back(file: &mut DocumentMut, names: &[&str], key: &Key, item: &Item) {
    let within =
        names[..names.len().saturating_sub(1)]
            .iter()
            .try_fold(file.as_item_mut(), |item, name| {
                Some(
                    item.as_table_like_mut()?
                        .entry(name)
                        .or_insert_with(toml_edit::table),
                )
            });

    if let Some(table) = within.and_then(Item::as_table_like_mut) {
        table.remove(key.get());
        table.entry_format(key).or_insert_with(|| item.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::understood;
    use crate::{Part, Settings};

    fn read(text: &str) -> (Settings, Vec<String>) {
        let (settings, skipped) = understood(text).unwrap();

        (settings, skipped.iter().map(ToString::to_string).collect())
    }

    #[test]
    fn a_part_of_the_taskbar_of_a_later_version_is_left_out_and_the_rest_holds() {
        let (settings, skipped) = read(
            "accent = \"pink\"\n\n[panel]\nthickness = 46\nparts = [\"start\", \"of-tomorrow\", \
             \"day\"]\n\n[day]\nfollows = true\ndark-from = \"17:00\"\n",
        );

        assert_eq!(settings.panel.parts, [Part::Start, Part::Day]);
        assert_eq!(settings.panel.thickness, 46);
        assert!(settings.day.follows);
        assert_eq!(settings.day.dark_from.to_string(), "17:00");
        assert_eq!(skipped, ["panel.parts[1]"]);
    }

    #[test]
    fn each_value_that_says_nothing_is_left_out_by_itself() {
        let usual = Settings::default();

        let (settings, skipped) = read(
            "appearance = \"striped\"\n\n[panel]\nedge = \"middle\"\nfloating = true\n\n\
             [day]\ndark-from = \"25:00\"\n\n[screens.DP-1]\nmain = true\nstands = 7\n",
        );

        assert_eq!(settings.appearance, usual.appearance);
        assert_eq!(settings.panel.edge, usual.panel.edge);
        assert!(settings.panel.floats);
        assert_eq!(settings.day.dark_from, usual.day.dark_from);
        assert!(settings.screens["DP-1"].is_main);

        let mut skipped = skipped;

        skipped.sort();

        assert_eq!(
            skipped,
            [
                "appearance",
                "day.dark-from",
                "panel.edge",
                "screens.DP-1.stands",
            ]
        );
    }

    #[test]
    fn a_group_that_is_no_group_is_left_out() {
        let (settings, skipped) = read("panel = 7\naccent = \"pink\"\n");

        assert_eq!(settings.panel, Settings::default().panel);
        assert_eq!(skipped, ["panel"]);
    }

    #[test]
    fn what_is_no_toml_at_all_is_refused() {
        assert!(understood::<Settings>("accent = = \"pink\"").is_err());
    }
}
