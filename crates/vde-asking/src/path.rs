use std::{iter::Peekable, str::Chars};

use serde_json::Value;

use crate::FlawKind;

const MOST_STEPS: usize = 32;
const MOST_FOUND: usize = 10_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Path(Vec<Step>);

#[derive(Clone, Debug, PartialEq, Eq)]
enum Step {
    Key(String),
    Place(usize),
    Each,
}

impl Path {
    pub fn read(said: &str) -> Result<Self, FlawKind> {
        if said == "$" {
            return Ok(Self(Vec::new()));
        }

        steps_in(said)
            .filter(|steps| steps.len() <= MOST_STEPS)
            .map(Self)
            .ok_or_else(|| FlawKind::Path {
                said: said.to_owned(),
            })
    }

    pub fn one<'a>(&self, within: &'a Value) -> Option<&'a Value> {
        self.all(within).into_iter().next()
    }

    pub fn all<'a>(&self, within: &'a Value) -> Vec<&'a Value> {
        let mut found = vec![within];

        for step in &self.0 {
            found = match step {
                Step::Key(key) => found
                    .into_iter()
                    .filter_map(|value| value.as_object()?.get(key))
                    .collect(),

                Step::Place(place) => found
                    .into_iter()
                    .filter_map(|value| value.as_array()?.get(*place))
                    .collect(),

                Step::Each => found
                    .into_iter()
                    .filter_map(Value::as_array)
                    .flatten()
                    .take(MOST_FOUND)
                    .collect(),
            };
        }

        found
    }
}

fn steps_in(said: &str) -> Option<Vec<Step>> {
    let mut letters = said.chars().peekable();
    let mut steps = Vec::new();

    while let Some(letter) = letters.peek().copied() {
        match letter {
            '[' => {
                letters.next();
                steps.push(place_in(&mut letters)?);
            }

            '.' if !steps.is_empty() => {
                letters.next();
                steps.push(Step::Key(key_in(&mut letters)?));
            }

            _ if steps.is_empty() => steps.push(Step::Key(key_in(&mut letters)?)),
            _ => return None,
        }
    }

    (!steps.is_empty()).then_some(steps)
}

fn place_in(letters: &mut Peekable<Chars<'_>>) -> Option<Step> {
    let mut said = String::new();

    loop {
        match letters.next()? {
            ']' => break,
            letter => said.push(letter),
        }
    }

    if said == "*" {
        return Some(Step::Each);
    }

    (!said.is_empty() && said.bytes().all(|byte| byte.is_ascii_digit()))
        .then(|| said.parse().ok())
        .flatten()
        .map(Step::Place)
}

fn key_in(letters: &mut Peekable<Chars<'_>>) -> Option<String> {
    let mut key = String::new();

    if letters.next_if_eq(&'"').is_some() {
        loop {
            match letters.next()? {
                '"' => return Some(key),
                '\\' => key.push(letters.next()?),
                letter => key.push(letter),
            }
        }
    }

    while let Some(letter) =
        letters.next_if(|letter| letter.is_alphanumeric() || matches!(letter, '_' | '-' | '$'))
    {
        key.push(letter);
    }

    (!key.is_empty()).then_some(key)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::Path;

    #[test]
    fn a_path_leads_to_one_value_or_to_each_of_a_list() {
        let answer = json!({
            "data": {"files": [{"id": 1, "a.b": "x"}, {"id": 2}, {"name": "no id"}]},
        });
        let all = |path: &str| {
            Path::read(path)
                .unwrap()
                .all(&answer)
                .into_iter()
                .cloned()
                .collect::<Vec<_>>()
        };

        assert_eq!(all("data.files[*].id"), [json!(1), json!(2)]);
        assert_eq!(all("data.files[1].id"), [json!(2)]);
        assert_eq!(all("data.files[0].\"a.b\""), [json!("x")]);
        assert!(all("data.files[9].id").is_empty());
        assert!(all("data.id").is_empty());
        assert_eq!(Path::read("[0]").unwrap().one(&json!([7])), Some(&json!(7)));
    }

    #[test]
    fn what_is_no_path_is_refused() {
        for said in [
            "", ".", "a.", "a..b", "a[", "a[]", "a[-1]", "a[1", "a b", "a[x]", "\"a", "$.a[+1]",
        ] {
            assert!(Path::read(said).is_err(), "{said}");
        }

        assert!(Path::read(&["a"; 33].join(".")).is_err());
    }
}
