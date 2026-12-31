use std::ops::Range;

use crate::units::Kind;

pub type Result<T> = std::result::Result<T, Trouble>;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Trouble {
    #[error("there is nothing to reckon")]
    Empty { at: Range<usize> },
    #[error("a sum is at most {most} bytes long")]
    TooLong { at: Range<usize>, most: usize },
    #[error("brackets and signs go at most {most} deep")]
    TooDeep { at: Range<usize>, most: usize },
    #[error("{sign} means nothing in a sum")]
    UnknownSign { at: Range<usize>, sign: char },
    #[error("this word is not known")]
    UnknownWord { at: Range<usize> },
    #[error("these digits make no number")]
    Digits { at: Range<usize> },
    #[error("this does not belong here")]
    Unexpected { at: Range<usize> },
    #[error("a number is missing here")]
    MissingNumber { at: Range<usize> },
    #[error("a unit is missing here")]
    MissingUnit { at: Range<usize> },
    #[error("this takes {wanted} numbers and was given {found}")]
    Arguments {
        at: Range<usize>,
        wanted: usize,
        found: usize,
    },
    #[error("nothing can be divided by zero")]
    DividedByZero { at: Range<usize> },
    #[error("the number is too large or too small")]
    OutOfRange { at: Range<usize> },
    #[error("this takes too long to reckon")]
    TooMuchWork { at: Range<usize> },
    #[error("there is no such number")]
    Undefined { at: Range<usize> },
    #[error("only a whole number can stand here")]
    NotWhole { at: Range<usize> },
    #[error("only a percentage can be taken of something")]
    NotAShare { at: Range<usize> },
    #[error("these are not of one kind")]
    MixedKinds {
        at: Range<usize>,
        left: Option<Kind>,
        right: Option<Kind>,
    },
    #[error("these two make nothing that has a unit")]
    NoSuchKind {
        at: Range<usize>,
        left: Option<Kind>,
        right: Option<Kind>,
    },
    #[error("only a plain number can stand here")]
    NotPlain { at: Range<usize>, kind: Kind },
    #[error("this does not fit in {bits} bits")]
    TooWide { at: Range<usize>, bits: u32 },
}

impl Trouble {
    pub fn at(&self) -> Range<usize> {
        match self {
            Self::Empty { at }
            | Self::TooLong { at, .. }
            | Self::TooDeep { at, .. }
            | Self::UnknownSign { at, .. }
            | Self::UnknownWord { at }
            | Self::Digits { at }
            | Self::Unexpected { at }
            | Self::MissingNumber { at }
            | Self::MissingUnit { at }
            | Self::Arguments { at, .. }
            | Self::DividedByZero { at }
            | Self::OutOfRange { at }
            | Self::TooMuchWork { at }
            | Self::Undefined { at }
            | Self::NotWhole { at }
            | Self::NotAShare { at }
            | Self::MixedKinds { at, .. }
            | Self::NoSuchKind { at, .. }
            | Self::NotPlain { at, .. }
            | Self::TooWide { at, .. } => at.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Trouble;

    #[test]
    fn a_trouble_stays_small_enough_for_result_large_err() {
        assert!(size_of::<Trouble>() <= 128, "{}", size_of::<Trouble>());
    }
}
