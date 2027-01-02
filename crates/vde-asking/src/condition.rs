use std::{cmp::Ordering, iter::Peekable, str::Chars};

use serde_json::Value;

use crate::{FlawKind, Path};

const MOST_TERMS: usize = 64;

#[derive(Clone, Debug, PartialEq)]
pub struct Condition(Vec<Vec<Term>>);

#[derive(Clone, Debug, PartialEq)]
struct Term {
    path: Path,
    holds: Holds,
    is_turned_round: bool,
}

#[derive(Clone, Debug, PartialEq)]
enum Holds {
    IsTrue,
    Is(Value),
    IsNot(Value),
    IsOneOf(Vec<Value>),
    Compares(Comparison, f64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Comparison {
    Less,
    AtMost,
    More,
    AtLeast,
}

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Path(String),
    Literal(Value),
    Sign(&'static str),
    Begins,
    Ends,
    Comma,
}

impl Condition {
    pub fn read(said: &str) -> Result<Self, FlawKind> {
        tokens_in(said)
            .and_then(|tokens| read_from(&tokens))
            .ok_or_else(|| FlawKind::Condition {
                said: said.to_owned(),
            })
    }

    pub fn holds(&self, answer: &Value) -> bool {
        self.0
            .iter()
            .any(|all| all.iter().all(|term| term.holds_in(answer)))
    }
}

impl Term {
    fn holds_in(&self, answer: &Value) -> bool {
        let found = self.path.all(answer);
        let found_or_nothing = if found.is_empty() {
            vec![&Value::Null]
        } else {
            found
        };

        let holds = found_or_nothing
            .into_iter()
            .all(|value| self.holds.for_one(value));

        holds != self.is_turned_round
    }
}

impl Holds {
    fn for_one(&self, value: &Value) -> bool {
        match self {
            Self::IsTrue => match value {
                Value::Null => false,
                Value::Bool(is_true) => *is_true,
                Value::Number(number) => number.as_f64() != Some(0.0),
                Value::String(text) => !text.is_empty(),
                Value::Array(all) => !all.is_empty(),
                Value::Object(all) => !all.is_empty(),
            },

            Self::Is(wanted) => is_the_same(value, wanted),
            Self::IsNot(other) => !is_the_same(value, other),
            Self::IsOneOf(all) => all.iter().any(|wanted| is_the_same(value, wanted)),

            Self::Compares(comparison, with) => value
                .as_f64()
                .or_else(|| value.as_str()?.trim().parse().ok())
                .and_then(|number| number.partial_cmp(with))
                .is_some_and(|order| comparison.fits(order)),
        }
    }
}

impl Comparison {
    const fn fits(self, order: Ordering) -> bool {
        match self {
            Self::Less => order.is_lt(),
            Self::AtMost => order.is_le(),
            Self::More => order.is_gt(),
            Self::AtLeast => order.is_ge(),
        }
    }
}

fn is_the_same(one: &Value, other: &Value) -> bool {
    match (one, other) {
        (Value::Number(one), Value::Number(other)) => one.as_f64() == other.as_f64(),
        _ => one == other,
    }
}

fn tokens_in(said: &str) -> Option<Vec<Token>> {
    const SIGNS: [&str; 6] = ["==", "!=", "<=", ">=", "<", ">"];

    let mut tokens = Vec::new();
    let mut left = said.trim_start();

    while !left.is_empty() {
        if let Some(sign) = SIGNS.into_iter().find(|sign| left.starts_with(sign)) {
            tokens.push(Token::Sign(sign));
            left = left[sign.len()..].trim_start();
            continue;
        }

        let begins_a_list = matches!(tokens.last(), Some(Token::Path(word)) if word == "in");
        let mut letters = left.chars().peekable();

        let token = match left.chars().next()? {
            '[' if begins_a_list => {
                letters.next();
                Token::Begins
            }

            ']' => {
                letters.next();
                Token::Ends
            }

            ',' => {
                letters.next();
                Token::Comma
            }

            '"' if !begins_a_path(tokens.last()) => Token::Literal(text_in(&mut letters, '"')?),
            '\'' => Token::Literal(text_in(&mut letters, '\'')?),
            _ => word_in(&mut letters, begins_a_path(tokens.last())),
        };
        let rest: usize = letters.map(char::len_utf8).sum();

        tokens.push(token);
        left = left[left.len() - rest..].trim_start();
    }

    Some(tokens)
}

fn begins_a_path(before: Option<&Token>) -> bool {
    match before {
        None => true,
        Some(Token::Path(word)) => matches!(word.as_str(), "and" | "or" | "not"),
        _ => false,
    }
}

fn text_in(letters: &mut Peekable<Chars<'_>>, ends: char) -> Option<Value> {
    let mut text = String::new();

    letters.next();

    loop {
        match letters.next()? {
            '\\' => text.push(letters.next()?),
            letter if letter == ends => return Some(Value::String(text)),
            letter => text.push(letter),
        }
    }
}

fn word_in(letters: &mut Peekable<Chars<'_>>, is_a_path: bool) -> Token {
    let mut word = String::new();
    let mut is_quoted = false;
    let mut is_within = false;

    while let Some(letter) = letters.next_if(|letter| {
        is_quoted
            || !letter.is_whitespace()
                && !matches!(letter, '=' | '!' | '<' | '>' | ',')
                && (*letter != ']' || is_within)
    }) {
        match letter {
            '"' => is_quoted = !is_quoted,
            '[' if !is_quoted => is_within = true,
            ']' if !is_quoted => is_within = false,
            _ => {}
        }

        word.push(letter);
    }

    if word.is_empty() {
        word.extend(letters.next());
    }

    match word.as_str() {
        _ if is_a_path => Token::Path(word),
        "true" => Token::Literal(Value::Bool(true)),
        "false" => Token::Literal(Value::Bool(false)),
        "null" => Token::Literal(Value::Null),
        _ => match serde_json::from_str::<serde_json::Number>(&word) {
            Ok(number) => Token::Literal(Value::Number(number)),
            Err(_) => Token::Path(word),
        },
    }
}

fn read_from(tokens: &[Token]) -> Option<Condition> {
    let mut any = vec![Vec::new()];
    let mut left = tokens;

    for _ in 0..MOST_TERMS {
        let (term, rest) = term_in(left)?;

        any.last_mut()?.push(term);

        let Some((between, rest)) = rest.split_first() else {
            return Some(Condition(any));
        };

        match between {
            Token::Path(word) if word == "and" => {}
            Token::Path(word) if word == "or" => any.push(Vec::new()),
            _ => return None,
        }

        left = rest;
    }

    None
}

fn term_in(tokens: &[Token]) -> Option<(Term, &[Token])> {
    let is_turned_round = matches!(tokens, [Token::Path(word), ..] if word == "not");
    let (path, rest) = tokens[usize::from(is_turned_round)..].split_first()?;
    let Token::Path(path) = path else {
        return None;
    };
    let path = Path::read(path).ok()?;

    let (holds, rest) = match rest {
        [Token::Sign("=="), Token::Literal(wanted), rest @ ..] => (Holds::Is(wanted.clone()), rest),

        [Token::Sign("!="), Token::Literal(other), rest @ ..] => {
            (Holds::IsNot(other.clone()), rest)
        }

        [
            Token::Sign(sign),
            Token::Literal(Value::Number(number)),
            rest @ ..,
        ] => {
            let comparison = match *sign {
                "<" => Comparison::Less,
                "<=" => Comparison::AtMost,
                ">" => Comparison::More,
                _ => Comparison::AtLeast,
            };

            (Holds::Compares(comparison, number.as_f64()?), rest)
        }

        [Token::Path(word), Token::Begins, rest @ ..] if word == "in" => {
            let (all, rest) = list_in(rest)?;

            (Holds::IsOneOf(all), rest)
        }

        [] => (Holds::IsTrue, rest),

        [Token::Path(word), ..] if matches!(word.as_str(), "and" | "or") => (Holds::IsTrue, rest),

        _ => return None,
    };

    Some((
        Term {
            path,
            holds,
            is_turned_round,
        },
        rest,
    ))
}

fn list_in(tokens: &[Token]) -> Option<(Vec<Value>, &[Token])> {
    let mut all = Vec::new();
    let mut left = tokens;

    loop {
        match left {
            [Token::Literal(value), Token::Comma, rest @ ..] => {
                all.push(value.clone());
                left = rest;
            }

            [Token::Literal(value), Token::Ends, rest @ ..] => {
                all.push(value.clone());
                return Some((all, rest));
            }

            _ => return None,
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::Condition;

    #[test]
    fn a_condition_is_held_against_the_answer() {
        let answer = json!({
            "status": "downloaded",
            "progress": "43.5",
            "count": 3,
            "data": {"is_ready": true, "error": null, "files": [{"n": 1}, {"n": 2}]},
        });

        for (said, holds) in [
            ("data.is_ready == true", true),
            ("data.is_ready", true),
            ("not data.is_ready", false),
            ("data.error == null", true),
            ("data.error != null", false),
            ("data.nothing", false),
            ("not data.nothing", true),
            ("status in [\"downloaded\", \"ready\"]", true),
            ("status in ['waiting']", false),
            ("status == \"downloaded\" and count >= 3", true),
            ("status == \"x\" or count > 2", true),
            ("status == \"x\" or count > 3 and data.is_ready", false),
            ("progress < 44", true),
            ("progress <= 43", false),
            ("count == 3.0", true),
            ("data.files[*].n > 0", true),
            ("data.files[*].n > 1", false),
            ("data.files[1].n == 2", true),
        ] {
            assert_eq!(
                Condition::read(said).unwrap().holds(&answer),
                holds,
                "{said}"
            );
        }
    }

    #[test]
    fn what_is_no_condition_is_refused() {
        for said in [
            "",
            "a ==",
            "== 1",
            "a == b",
            "a = 1",
            "a in []",
            "a in [1",
            "a and",
            "a < \"x\"",
            "a == \"x",
            "a b",
            "!a",
            "a == 1 2",
        ] {
            assert!(Condition::read(said).is_err(), "{said}");
        }
    }
}
