use thiserror::Error;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum Garbled {
    #[error("it ends too soon")]
    CutOff,
    #[error("a number is longer than it may be")]
    NumberTooLong,
    #[error("field {field} is missing")]
    Missing { field: u32 },
    #[error("field {field} is of another kind")]
    OtherKind { field: u32 },
    #[error("field {field} has a number that does not fit")]
    NumberTooLarge { field: u32 },
    #[error("field {field} has {length} bytes where {most} are allowed")]
    TooLong {
        field: u32,
        length: usize,
        most: usize,
    },
    #[error("field {field} comes more than {most} times")]
    TooMany { field: u32, most: usize },
    #[error("field {field} has {found} bytes where there are always {expected}")]
    OtherLength {
        field: u32,
        found: usize,
        expected: usize,
    },
    #[error("field {field} is not text")]
    NotText { field: u32 },
    #[error("a frame of kind {kind} comes where it has no place")]
    OutOfTurn { kind: u8 },
    #[error("a word is longer than {most} bytes")]
    WordTooLong { most: usize },
}
