use std::ops::Range;

use crate::{
    functions::{Function, Takes},
    natural::Natural,
    number::Number,
    ratio::Ratio,
    trouble::{Result, Trouble},
    ways::DecimalMark,
};

pub(crate) const MOST_BYTES: usize = 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sign {
    Plus,
    Minus,
    Times,
    Divide,
    Power,
    Caret,
    Pipe,
    Ampersand,
    Tilde,
    Open,
    Close,
    Percent,
    Bang,
    Separator,
    Root,
    Arrow,
    Up,
    Down,
    Raised(u8),
    Equals,
}

#[derive(Debug)]
pub(crate) enum Token<'text> {
    Number(Number),
    Word(&'text str),
    Sign(Sign),
}

#[derive(Debug)]
pub(crate) struct Spotted<'text> {
    pub token: Token<'text>,
    pub at: Range<usize>,
}

struct Digits<'text> {
    text: &'text str,
    start: usize,
    end: usize,
    mark: DecimalMark,
    is_in_a_list: bool,
}

impl Digits<'_> {
    fn scanned(mut self) -> Result<(Number, usize)> {
        for (prefix, radix) in [("0x", 16), ("0b", 2), ("0o", 8)] {
            let begins = self.text[self.start..]
                .get(..prefix.len())
                .is_some_and(|begins| begins.eq_ignore_ascii_case(prefix));

            if begins {
                return self.in_radix(prefix.len(), radix);
            }
        }

        let mut whole: String = self.run().to_owned();

        let is_grouped = self.gather_groups(&mut whole);
        let part = self.part(is_grouped)?;
        let exponent = self.exponent()?;

        let top = Natural::parsed(whole.chars().chain(part.chars()), 10);
        let places = exponent - part.len() as i64;
        let scale = Natural::from(10).power(places.unsigned_abs() as u32);

        let ratio = if places < 0 {
            Ratio::new(false, top, scale)
        } else {
            Ratio::natural(top.times(&scale))
        };

        let number = Number::fitting(ratio).map_err(|snag| snag.at(self.start..self.end))?;

        Ok((number, self.end))
    }

    fn in_radix(mut self, prefix: usize, radix: u32) -> Result<(Number, usize)> {
        let from = self.start + prefix;
        let length = self.text[from..]
            .find(|letter: char| !letter.is_ascii_alphanumeric())
            .unwrap_or(self.text.len() - from);

        self.end = from + length;

        let digits = &self.text[from..self.end];
        let is_a_number = !digits.is_empty() && digits.chars().all(|digit| digit.is_digit(radix));

        if !is_a_number {
            return Err(Trouble::Digits {
                at: self.start..self.end,
            });
        }

        let ratio = Ratio::natural(Natural::parsed(digits.chars(), radix));
        let number = Number::fitting(ratio).map_err(|snag| snag.at(self.start..self.end))?;

        Ok((number, self.end))
    }

    fn run(&mut self) -> &str {
        let from = self.end;
        let length = digits_at(&self.text[from..]);

        self.end = from + length;
        &self.text[from..self.end]
    }

    fn next(&self) -> Option<char> {
        self.text[self.end..].chars().next()
    }

    fn is_followed_by_digit(&self, sign: char) -> bool {
        self.text[self.end + sign.len_utf8()..].starts_with(|digit: char| digit.is_ascii_digit())
    }

    fn parts(&self, sign: char) -> bool {
        self.is_in_a_list && self.mark == DecimalMark::Point && sign == ','
    }

    fn gather_groups(&mut self, whole: &mut String) -> bool {
        const GROUP: usize = 3;

        if whole.is_empty() || whole.len() > GROUP || whole.starts_with('0') {
            return false;
        }

        let mut between = None;

        while let Some(sign) = self.next() {
            let is_space = matches!(sign, ' ' | '\u{a0}' | '\u{202f}' | '\u{2009}' | '\'' | '’');
            let is_mark = sign == self.mark.between_groups() && !self.parts(sign);

            if !(is_space || is_mark) || between.is_some_and(|between| between != sign) {
                break;
            }

            let after = self.end + sign.len_utf8();

            if digits_at(&self.text[after..]) != GROUP {
                break;
            }

            whole.push_str(&self.text[after..after + GROUP]);
            self.end = after + GROUP;
            between = Some(sign);
        }

        between.is_some()
    }

    fn part(&mut self, is_grouped: bool) -> Result<String> {
        let mark = self.mark.written();
        let is_a_point_for_the_comma =
            self.mark == DecimalMark::Comma && !is_grouped && self.next() == Some('.');

        let part = match self.next() {
            Some(sign)
                if (sign == mark || is_a_point_for_the_comma)
                    && self.is_followed_by_digit(sign) =>
            {
                self.end += sign.len_utf8();
                self.run().to_owned()
            }

            Some(sign) if sign == mark && self.end + 1 == self.text.len() => {
                self.end += 1;
                String::new()
            }

            _ => String::new(),
        };

        match self.next() {
            Some(sign @ ('.' | ',')) if self.is_followed_by_digit(sign) && !self.parts(sign) => {
                Err(Trouble::Digits {
                    at: self.start..self.end + 1,
                })
            }

            _ => Ok(part),
        }
    }

    fn exponent(&mut self) -> Result<i64> {
        const FARTHEST: i64 = 1000;

        let rest = &self.text[self.end..];
        let Some(after) = rest.strip_prefix(['e', 'E']) else {
            return Ok(0);
        };

        let unsigned = after.strip_prefix(['+', '-', '−']).unwrap_or(after);
        let length = digits_at(unsigned);

        if length == 0 {
            return Ok(0);
        }

        let digits = &unsigned[..length];
        let is_negative = after.starts_with(['-', '−']);

        self.end = self.text.len() - unsigned.len() + length;

        let exponent = digits
            .parse::<i64>()
            .ok()
            .filter(|exponent| *exponent <= FARTHEST)
            .ok_or(Trouble::OutOfRange {
                at: self.start..self.end,
            })?;

        Ok(if is_negative { -exponent } else { exponent })
    }
}

pub(crate) fn scanned(text: &str, mark: DecimalMark) -> Result<Vec<Spotted<'_>>> {
    if text.len() > MOST_BYTES {
        return Err(Trouble::TooLong {
            at: text.floor_char_boundary(MOST_BYTES)..text.len(),
            most: MOST_BYTES,
        });
    }

    let mut found: Vec<Spotted> = Vec::new();
    let mut lists = Vec::new();
    let mut start = 0;

    while let Some(letter) = text[start..].chars().next() {
        let after = start + letter.len_utf8();
        let rest = &text[after..];

        let starts_a_number = letter.is_ascii_digit()
            || letter == mark.written() && rest.starts_with(|digit: char| digit.is_ascii_digit());

        let (token, end) = if letter.is_whitespace() {
            start = after;
            continue;
        } else if starts_a_number {
            let digits = Digits {
                text,
                start,
                end: start,
                mark,
                is_in_a_list: lists.last() == Some(&true),
            };
            let (number, end) = digits.scanned()?;

            (Token::Number(number), end)
        } else if letter.is_alphabetic() || letter == '°' {
            let length = rest
                .find(|next: char| !(next.is_alphabetic() || next.is_ascii_digit()))
                .unwrap_or(rest.len());

            (Token::Word(&text[start..after + length]), after + length)
        } else {
            let unknown = Trouble::UnknownSign {
                at: start..after,
                sign: letter,
            };
            let (sign, length) = sign_at(&text[start..]).ok_or(unknown)?;

            (Token::Sign(sign), start + length)
        };

        match token {
            Token::Sign(Sign::Open) => {
                lists.push(matches!(
                    found.last(),
                    Some(Spotted { token: Token::Word(word), .. })
                        if Function::named(word).is_some_and(|function| function.takes() != Takes::One)
                ));
            }

            Token::Sign(Sign::Close) => {
                lists.pop();
            }

            _ => {}
        }

        found.push(Spotted {
            token,
            at: start..end,
        });
        start = end;
    }

    Ok(found)
}

fn sign_at(rest: &str) -> Option<(Sign, usize)> {
    const SIGNS: [(&str, Sign); 30] = [
        ("**", Sign::Power),
        ("<<", Sign::Up),
        (">>", Sign::Down),
        ("->", Sign::Arrow),
        ("+", Sign::Plus),
        ("-", Sign::Minus),
        ("−", Sign::Minus),
        ("–", Sign::Minus),
        ("*", Sign::Times),
        ("×", Sign::Times),
        ("·", Sign::Times),
        ("⋅", Sign::Times),
        ("/", Sign::Divide),
        ("÷", Sign::Divide),
        (":", Sign::Divide),
        ("^", Sign::Caret),
        ("|", Sign::Pipe),
        ("&", Sign::Ampersand),
        ("~", Sign::Tilde),
        ("(", Sign::Open),
        (")", Sign::Close),
        ("%", Sign::Percent),
        ("!", Sign::Bang),
        (",", Sign::Separator),
        (";", Sign::Separator),
        ("√", Sign::Root),
        ("→", Sign::Arrow),
        ("²", Sign::Raised(2)),
        ("³", Sign::Raised(3)),
        ("=", Sign::Equals),
    ];

    SIGNS
        .iter()
        .find(|(written, _)| rest.starts_with(written))
        .map(|(written, sign)| (*sign, written.len()))
}

fn digits_at(text: &str) -> usize {
    text.find(|letter: char| !letter.is_ascii_digit())
        .unwrap_or(text.len())
}
