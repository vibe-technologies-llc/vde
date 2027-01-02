use crate::buds::{Control, Mode};

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("a packet of {length} bytes is longer than any the headphones send")]
    TooLong { length: usize },
    #[error("a packet of {length} bytes ends before the {needed} it has to have")]
    CutShort { needed: usize, length: usize },
    #[error("the headphones told of {count} batteries at once")]
    TooManyParts { count: usize },
    #[error("the headphones do not offer {mode:?}")]
    NotOffered { mode: Mode },
    #[error("the headphones do not tell of {control:?}")]
    NotTold { control: Control },
    #[error("the adaptive mode has no strength of {strength}")]
    TooStrong { strength: u8 },
    #[error("a press of the stem goes through two modes at least, not {count}")]
    TooFewModes { count: usize },
}
