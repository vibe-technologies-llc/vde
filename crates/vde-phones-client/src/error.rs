use std::{io, path::PathBuf};

use thiserror::Error;

use crate::types::Refusal;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Error)]
pub enum Error {
    #[error("the phone service is not listening at {}", path.display())]
    NobodyHome {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("the door at {} could not be opened", path.display())]
    NotWritten {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("the program at {} is not part of this session", path.display())]
    NotOfThisSession { path: PathBuf },
    #[error("the control line broke")]
    LineBroke {
        #[source]
        source: io::Error,
    },
    #[error("a message of {length} bytes exceeds the limit of {limit} bytes")]
    TooLong { length: usize, limit: usize },
    #[error("protocol version {got} is not supported (expected {supported})")]
    UnsupportedVersion { got: u8, supported: u8 },
    #[error("a message could not be understood")]
    Malformed {
        #[source]
        source: serde_json::Error,
    },
    #[error("a message was empty")]
    Empty,
    #[error("a message could not be written")]
    NotWorded {
        #[source]
        source: serde_json::Error,
    },
    #[error("unexpected reply from the phone service")]
    UnexpectedReply,
    #[error("{0}")]
    Refused(#[from] Refusal),
}
