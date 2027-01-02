use std::ops::Range;

use toml::Spanned;

use crate::{Flaw, FlawKind, Trouble, Values};

const MOST_PARTS: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Path,
    Query,
    Form,
    Header,
    Plain,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Template {
    parts: Vec<Part>,
    at: Range<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Part {
    Text(String),
    Filled(String),
}

impl Template {
    pub fn read(said: &Spanned<String>) -> Result<Self, Flaw> {
        Self::within(said.get_ref(), said.span())
    }

    pub fn within(said: &str, at: Range<usize>) -> Result<Self, Flaw> {
        let refused = |kind: FlawKind| kind.within(at.clone());
        let mut parts = Vec::new();
        let mut text = String::new();
        let mut letters = said.chars().peekable();

        while let Some(letter) = letters.next() {
            match letter {
                '{' if letters.next_if_eq(&'{').is_some() => text.push('{'),
                '}' if letters.next_if_eq(&'}').is_some() => text.push('}'),
                '}' => return Err(refused(FlawKind::Unclosed)),

                '{' => {
                    let mut name = String::new();

                    loop {
                        match letters.next() {
                            Some('}') => break,
                            Some(letter) => name.push(letter),
                            None => return Err(refused(FlawKind::Unclosed)),
                        }
                    }

                    if !is_a_name(&name) {
                        return Err(refused(FlawKind::NoName { said: name }));
                    }

                    if !text.is_empty() {
                        parts.push(Part::Text(std::mem::take(&mut text)));
                    }

                    parts.push(Part::Filled(name));
                }

                letter => text.push(letter),
            }
        }

        if !text.is_empty() {
            parts.push(Part::Text(text));
        }

        if parts.len() > MOST_PARTS {
            return Err(refused(FlawKind::TooLong { limit: MOST_PARTS }));
        }

        Ok(Self { parts, at })
    }

    pub fn at(&self) -> Range<usize> {
        self.at.clone()
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.parts.iter().filter_map(|part| match part {
            Part::Filled(name) => Some(name.as_str()),
            Part::Text(_) => None,
        })
    }

    pub fn only_name(&self) -> Option<&str> {
        match self.parts.as_slice() {
            [Part::Filled(name)] => Some(name),
            _ => None,
        }
    }

    pub fn begins_with(&self) -> &str {
        match self.parts.first() {
            Some(Part::Text(text)) => text,
            _ => "",
        }
    }

    pub fn checked(&self, is_known: &dyn Fn(&str) -> bool) -> Result<(), Flaw> {
        match self.names().find(|name| !is_known(name)) {
            None => Ok(()),

            Some(name) => Err(FlawKind::UnknownName {
                name: name.to_owned(),
            }
            .within(self.at())),
        }
    }

    pub fn can_be_filled(&self, values: &Values) -> bool {
        self.names().all(|name| {
            values
                .get(name)
                .is_some_and(|value| value.written().is_some())
        })
    }

    pub fn filled(&self, values: &Values, place: Place) -> Result<String, Trouble> {
        let mut all = String::new();

        for part in &self.parts {
            match part {
                Part::Text(text) => all.push_str(text),
                Part::Filled(name) => all.push_str(&encoded(&written(values, name)?, place)),
            }
        }

        if place == Place::Header && !is_a_line(&all) {
            return Err(Trouble::NotAHeader {
                name: self.names().next().unwrap_or_default().to_owned(),
            });
        }

        Ok(all)
    }

    pub fn filled_as_an_address(&self, values: &Values) -> Result<String, Trouble> {
        let mut all = String::new();
        let mut place = Place::Path;

        for part in &self.parts {
            match part {
                Part::Text(text) => {
                    if text.contains('?') {
                        place = Place::Query;
                    }

                    all.push_str(text);
                }

                Part::Filled(name) => all.push_str(&encoded(&written(values, name)?, place)),
            }
        }

        let (path, _) = all.split_once('?').unwrap_or((&all, ""));
        let leads_out = path
            .split(['/', '\\'])
            .any(|step| matches!(step.replace("%2E", ".").as_str(), "." | ".."));

        if leads_out && self.names().next().is_some() {
            return Err(Trouble::LeadsOut);
        }

        Ok(all)
    }
}

pub fn is_a_name(said: &str) -> bool {
    const LONGEST: usize = 64;

    (1..=LONGEST).contains(&said.len())
        && said
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

pub fn percent_encoded(text: &str) -> String {
    const DIGITS: &[u8; 16] = b"0123456789ABCDEF";

    let mut all = String::with_capacity(text.len());

    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            all.push(char::from(byte));
        } else {
            all.extend([
                '%',
                char::from(DIGITS[usize::from(byte >> 4)]),
                char::from(DIGITS[usize::from(byte & 15)]),
            ]);
        }
    }

    all
}

fn written(values: &Values, name: &str) -> Result<String, Trouble> {
    values.written(name).ok_or_else(|| Trouble::ValueMissing {
        name: name.to_owned(),
    })
}

fn encoded(text: &str, place: Place) -> String {
    match place {
        Place::Path | Place::Query | Place::Form => percent_encoded(text),
        Place::Header | Place::Plain => text.to_owned(),
    }
}

fn is_a_line(text: &str) -> bool {
    text.chars()
        .all(|letter| letter == '\t' || !letter.is_control())
}

#[cfg(test)]
mod tests {
    use super::{Place, Template};
    use crate::{FlawKind, Trouble, Value, Values};

    fn template(said: &str) -> Template {
        Template::within(said, 0..said.len()).unwrap()
    }

    fn with(text: &str) -> Values {
        Values::default().with("it", Value::text(text))
    }

    #[test]
    fn a_value_cannot_break_out_of_the_place_it_stands_in() {
        let address = template("https://one.example/get/{it}/file?name={it}#x");

        assert_eq!(
            address
                .filled_as_an_address(&with("a/b?c&d=e#f g\r\n%"))
                .unwrap(),
            "https://one.example/get/a%2Fb%3Fc%26d%3De%23f%20g%0D%0A%25/file?name=a%2Fb%3Fc%26d%3De%23f%20g%0D%0A%25#x"
        );

        for out in ["..", "."] {
            assert_eq!(
                address.filled_as_an_address(&with(out)),
                Err(Trouble::LeadsOut)
            );
        }

        assert_eq!(
            template("Bearer {it}").filled(&with("a\r\nHost: two.example"), Place::Header),
            Err(Trouble::NotAHeader {
                name: "it".to_owned()
            })
        );
        assert_eq!(
            template("{it}")
                .filled(&with("a&b=c d"), Place::Form)
                .unwrap(),
            "a%26b%3Dc%20d"
        );
    }

    #[test]
    fn braces_are_written_twice_and_what_is_left_open_is_refused() {
        assert_eq!(
            template("{{{it}}}")
                .filled(&with("x"), Place::Plain)
                .unwrap(),
            "{x}"
        );

        for (said, flaw) in [
            ("{it", FlawKind::Unclosed),
            ("it}", FlawKind::Unclosed),
            (
                "{a b}",
                FlawKind::NoName {
                    said: "a b".to_owned(),
                },
            ),
            (
                "{}",
                FlawKind::NoName {
                    said: String::new(),
                },
            ),
        ] {
            assert_eq!(Template::within(said, 3..9).unwrap_err().kind, flaw);
        }
    }

    #[test]
    fn a_name_nobody_gives_is_told_before_anything_is_sent() {
        let template = template("{it} {else}");

        assert_eq!(
            template.checked(&|name| name == "it").unwrap_err().kind,
            FlawKind::UnknownName {
                name: "else".to_owned()
            }
        );
        assert!(template.checked(&|_| true).is_ok());
    }
}
