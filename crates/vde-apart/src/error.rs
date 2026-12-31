use std::io;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the program that reads files apart did not run")]
    NotStarted {
        #[source]
        source: io::Error,
    },
    #[error("a process could not be held to its limits")]
    NotLimited {
        #[source]
        source: io::Error,
    },
    #[error("a process could not be shut in")]
    NotBound {
        #[source]
        source: Box<seccompiler::Error>,
    },
    #[error("nothing more could be said to who asked")]
    NotAnswered {
        #[source]
        source: io::Error,
    },
    #[error("the program that reads files apart ended while it read")]
    Broke {
        #[source]
        source: io::Error,
    },
    #[error("the program that reads files apart said nothing for too long")]
    Silent,
    #[error("more than {most} bytes came of one file")]
    TooMuch { most: u64 },
    #[error("the file could not be read")]
    NotRead,
    #[error("nobody wants to know any more")]
    CalledOff,
}
