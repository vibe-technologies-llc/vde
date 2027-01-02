#[derive(Clone, Debug)]
enum Token {
    Byte(u8),
    AnyByte,
    OneOf {
        ranges: Vec<(u8, u8)>,
        is_turned_round: bool,
    },
    Name,
    Path,
    Folders,
    WithinFolders,
}

#[derive(Clone, Debug)]
pub struct Glob(Vec<Token>);

impl Glob {
    pub fn parse(pattern: &[u8]) -> Option<Self> {
        let mut tokens = Vec::new();
        let mut left = pattern;

        while let Some((&first, rest)) = left.split_first() {
            left = rest;

            match first {
                b'*' => {
                    let stars = rest.iter().take_while(|&&byte| byte == b'*').count();

                    left = &rest[stars..];

                    if stars == 0 {
                        tokens.push(Token::Name);
                    } else if let Some(after) = left.strip_prefix(b"/") {
                        left = after;
                        tokens.extend([Token::Folders, Token::WithinFolders]);
                    } else {
                        tokens.push(Token::Path);
                    }
                }

                b'?' => tokens.push(Token::AnyByte),

                b'[' => {
                    let (token, rest) = one_of(rest)?;

                    left = rest;
                    tokens.push(token);
                }

                byte => tokens.push(Token::Byte(byte)),
            }
        }

        Some(Self(tokens))
    }

    pub fn matches(&self, text: &[u8]) -> bool {
        let mut at = vec![false; self.0.len() + 1];

        self.reaches(&mut at, 0);

        for &byte in text {
            let mut next = vec![false; at.len()];

            for (place, token) in self.0.iter().enumerate() {
                if !at[place] {
                    continue;
                }

                match token {
                    Token::Byte(wanted) if *wanted == byte => self.reaches(&mut next, place + 1),
                    Token::AnyByte if byte != b'/' => self.reaches(&mut next, place + 1),

                    Token::OneOf {
                        ranges,
                        is_turned_round,
                    } if byte != b'/'
                        && ranges.iter().any(|(from, to)| (from..=to).contains(&&byte))
                            != *is_turned_round =>
                    {
                        self.reaches(&mut next, place + 1);
                    }

                    Token::Name if byte != b'/' => self.reaches(&mut next, place),
                    Token::Path => self.reaches(&mut next, place),

                    Token::Folders | Token::WithinFolders => {
                        let within = if matches!(token, Token::Folders) {
                            place + 1
                        } else {
                            place
                        };

                        next[within] = true;

                        if byte == b'/' {
                            self.reaches(&mut next, within + 1);
                        }
                    }

                    _ => {}
                }
            }

            at = next;
        }

        at[self.0.len()]
    }

    fn reaches(&self, at: &mut [bool], place: usize) {
        at[place] = true;

        match self.0.get(place) {
            Some(Token::Name | Token::Path) => self.reaches(at, place + 1),
            Some(Token::Folders) => self.reaches(at, place + 2),
            _ => {}
        }
    }
}

fn one_of(class: &[u8]) -> Option<(Token, &[u8])> {
    let (is_turned_round, mut left) = match class {
        [b'!' | b'^', rest @ ..] => (true, rest),
        _ => (false, class),
    };
    let mut ranges = Vec::new();

    loop {
        match left {
            [b']', rest @ ..] if !ranges.is_empty() => {
                let token = Token::OneOf {
                    ranges,
                    is_turned_round,
                };

                return Some((token, rest));
            }

            [from, b'-', to, rest @ ..] if *to != b']' => {
                ranges.push((*from, *to));
                left = rest;
            }

            [byte, rest @ ..] => {
                ranges.push((*byte, *byte));
                left = rest;
            }

            [] => return None,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::Glob;

    fn matches(pattern: &str, text: &str) -> bool {
        Glob::parse(pattern.as_bytes())
            .expect("the pattern is right")
            .matches(text.as_bytes())
    }

    #[test]
    fn stars_marks_and_sets_match_as_in_a_list_of_ignored_files() {
        for (pattern, text) in [
            ("*.iso", "a.iso"),
            ("a*c", "abbc"),
            ("a*c", "ac"),
            ("**/build", "build"),
            ("**/build", "a/b/build"),
            ("a/**", "a/b/c"),
            ("a/**/c", "a/c"),
            ("a/**/c", "a/b/b/c"),
            ("a**c", "a/b/c"),
            ("?[0-9][!a]", "x7b"),
            ("[]]", "]"),
            ("*", ""),
        ] {
            assert!(matches(pattern, text), "{pattern} matches {text}");
        }

        for (pattern, text) in [
            ("*.iso", "a/b.iso"),
            ("**/build", "abuild"),
            ("**/build", "a/abuild"),
            ("a/**/c", "a/bc"),
            ("?", "/"),
            ("[!a]", "/"),
            ("[!a]", "a"),
            ("a", ""),
            ("a", "ab"),
        ] {
            assert!(!matches(pattern, text), "{pattern} does not match {text}");
        }

        assert!(Glob::parse(b"a[bc").is_none());
    }

    #[test]
    fn a_pattern_of_many_stars_takes_no_longer_than_a_plain_one() {
        let begun = Instant::now();

        assert!(!matches(&"a*".repeat(40), &("a".repeat(250) + "b/")));
        assert!(begun.elapsed() < Duration::from_secs(1));
    }
}
