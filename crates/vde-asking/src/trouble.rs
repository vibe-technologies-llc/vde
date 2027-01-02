use std::time::Duration;

use thiserror::Error;
use vde_fetching::Reason;

use crate::words;

#[derive(Clone, PartialEq, Eq)]
pub struct Said(String);

#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum Trouble {
    #[error("{}", words::key_refused())]
    KeyRefused { said: Option<Said> },
    #[error("{}", words::refused_with(&said.0))]
    Refused { status: u16, said: Said },
    #[error("{}", words::refused_without_words(status))]
    RefusedWithoutWords { status: u16 },
    #[error("{}", words::too_often())]
    TooOften {
        wait: Option<Duration>,
        said: Option<Said>,
    },
    #[error("{}", words::not_found_in_the_answer(name))]
    NotFound { name: String },
    #[error("{}", words::not_readable())]
    NotReadable,
    #[error("{}", words::too_large())]
    TooLarge { limit: usize },
    #[error("{}", words::too_slow())]
    TooSlow { after: Duration },
    #[error("{}", words::stopped())]
    Stopped,
    #[error("{}", words::not_reached(host))]
    NotReached { host: String, reason: Box<Reason> },
    #[error("{}", words::leads_elsewhere(to))]
    LeadsElsewhere { from: String, to: String },
    #[error("{}", words::leaves_encryption(to))]
    LeavesEncryption { to: String },
    #[error("{}", words::too_many_redirects())]
    TooManyRedirects { limit: u32 },
    #[error("{}", words::value_missing(name))]
    ValueMissing { name: String },
    #[error("{}", words::not_a_header(name))]
    NotAHeader { name: String },
    #[error("{}", words::leads_out())]
    LeadsOut,
    #[error("{}", words::not_an_address())]
    NotAnAddress,
}

impl Said {
    pub fn by_the_service(said: &str) -> Option<Self> {
        const LONGEST: usize = 300;

        let line = said
            .chars()
            .map(|letter| {
                if letter.is_control() || is_unseen(letter) {
                    ' '
                } else {
                    letter
                }
            })
            .collect::<String>();
        let line = line.split_whitespace().collect::<Vec<_>>().join(" ");

        let cut = match line.char_indices().nth(LONGEST) {
            Some((at, _)) => format!("{}…", &line[..at]),
            None => line,
        };

        (!cut.is_empty()).then_some(Self(cut))
    }

    pub fn words(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Said {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{:?}", self.0)
    }
}

impl Trouble {
    pub const fn said(&self) -> Option<&Said> {
        match self {
            Self::KeyRefused { said } | Self::TooOften { said, .. } => said.as_ref(),
            Self::Refused { said, .. } => Some(said),
            _ => None,
        }
    }

    pub fn told_by(&self, service: &str) -> String {
        match self {
            Self::KeyRefused { said: Some(said) } => words::key_refused_with_words(&said.0),

            Self::Refused { said, .. }
            | Self::TooOften {
                said: Some(said), ..
            } => words::service_said(&said.0, service),

            other => other.to_string(),
        }
    }

    pub const fn may_pass_by_itself(&self) -> bool {
        match self {
            Self::TooOften { .. } | Self::TooSlow { .. } | Self::NotReached { .. } => true,

            Self::Refused { status, .. } | Self::RefusedWithoutWords { status } => {
                matches!(*status, 500..=599)
            }

            _ => false,
        }
    }
}

const fn is_unseen(letter: char) -> bool {
    matches!(
        letter,
        '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}'
    )
}

#[cfg(test)]
mod tests {
    use super::Said;

    #[test]
    fn what_a_service_says_is_one_line_of_bounded_length() {
        assert_eq!(
            Said::by_the_service(" a\n\tb\u{202e}c\u{1b}[31m ")
                .unwrap()
                .words(),
            "a b c [31m"
        );
        assert_eq!(Said::by_the_service("\r\n "), None);
        assert_eq!(
            Said::by_the_service(&"ä".repeat(1000))
                .unwrap()
                .words()
                .chars()
                .count(),
            301
        );
    }
}
