use std::ops::Range;

use serde::de::DeserializeOwned;
use thiserror::Error;
use toml::Spanned;

use crate::words;

const LONGEST: usize = 256 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Error)]
#[error("{kind}")]
pub struct Flaw {
    pub kind: FlawKind,
    pub at: Option<Range<usize>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum FlawKind {
    #[error("{said}")]
    NotToml { said: String },
    #[error("{}", words::flaw_too_long(limit / 1024))]
    TooLong { limit: usize },
    #[error("{}", words::flaw_unclosed())]
    Unclosed,
    #[error("{}", words::flaw_no_name(said))]
    NoName { said: String },
    #[error("{}", words::flaw_unknown_name(name))]
    UnknownName { name: String },
    #[error("{}", words::flaw_address(said))]
    Address { said: String },
    #[error("{}", words::flaw_host_is_filled())]
    HostIsFilled,
    #[error("{}", words::flaw_not_encrypted(host))]
    NotEncrypted { host: String },
    #[error("{}", words::flaw_method(said))]
    Method { said: String },
    #[error("{}", words::flaw_header(name))]
    Header { name: String },
    #[error("{}", words::flaw_path(said))]
    Path { said: String },
    #[error("{}", words::flaw_condition(said))]
    Condition { said: String },
    #[error("{}", words::flaw_pattern(said))]
    Pattern { said: String },
    #[error("{}", words::flaw_finder())]
    Finder,
    #[error("{}", words::flaw_several_bodies())]
    SeveralBodies,
    #[error("{}", words::flaw_body_with_get())]
    BodyWithGet,
    #[error("{}", words::flaw_body_value())]
    BodyValue,
    #[error("{}", words::flaw_file(name))]
    File { name: String },
    #[error("{}", words::flaw_missing(name))]
    Missing { name: String },
    #[error("{}", words::flaw_value(name))]
    Value { name: String },
}

impl FlawKind {
    pub fn at<T>(self, written: &Spanned<T>) -> Flaw {
        Flaw {
            kind: self,
            at: Some(written.span()),
        }
    }

    pub const fn anywhere(self) -> Flaw {
        Flaw {
            kind: self,
            at: None,
        }
    }

    pub const fn within(self, at: Range<usize>) -> Flaw {
        Flaw {
            kind: self,
            at: Some(at),
        }
    }
}

impl Flaw {
    pub fn line_in(&self, text: &str) -> Option<usize> {
        let at = self.at.as_ref()?.start.min(text.len());

        Some(
            text.as_bytes()[..at]
                .iter()
                .filter(|byte| **byte == b'\n')
                .count(),
        )
    }
}

pub fn read<T: DeserializeOwned>(text: &str) -> Result<T, Flaw> {
    if text.len() > LONGEST {
        return Err(FlawKind::TooLong { limit: LONGEST }.anywhere());
    }

    toml::from_str(text).map_err(|refused| Flaw {
        at: refused.span(),
        kind: FlawKind::NotToml {
            said: refused.message().lines().collect::<Vec<_>>().join(" "),
        },
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::{FlawKind, read};

    #[test]
    fn what_is_wrong_in_a_file_is_told_with_its_line() {
        let text = "one = 1\ntwo = 2\nthree = = 3\n";
        let flaw = read::<BTreeMap<String, u32>>(text).unwrap_err();

        assert!(matches!(flaw.kind, FlawKind::NotToml { .. }));
        assert_eq!(flaw.line_in(text), Some(2));
    }

    #[test]
    fn a_file_that_is_far_too_long_is_not_read() {
        let text = "#".repeat(super::LONGEST + 1);

        assert!(matches!(
            read::<BTreeMap<String, u32>>(&text).unwrap_err().kind,
            FlawKind::TooLong { .. }
        ));
    }
}
