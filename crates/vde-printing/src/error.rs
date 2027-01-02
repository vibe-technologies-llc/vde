use std::{io, path::PathBuf};

use crate::ipp::Status;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bound {
    HeadLine,
    HeadLines,
    ChunkLine,
    Body,
    Depth,
    Values,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Garbled {
    StatusLine,
    Header,
    Length,
    Chunk,
    Version,
    AnotherAnswer,
    Structure,
    Shape,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("no print service answers at {}", socket.display())]
    NotThere {
        socket: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("not allowed to speak to the print service at {}", socket.display())]
    NotAllowed { socket: PathBuf },
    #[error("signing in as somebody who may manage printers is needed")]
    SignInNeeded,
    #[error("there is no printer {name}")]
    NoSuchPrinter { name: String },
    #[error("there is no job {number}")]
    NoSuchJob { number: u32 },
    #[error("there is a printer {name} already")]
    NameTaken { name: String },
    #[error("a printer cannot be named {name:?}")]
    NotAName { name: String },
    #[error("no printer can be reached at {address:?}")]
    NotAnAddress { address: String },
    #[error("the printer cannot be set to {word:?}")]
    NotAChoice { word: String },
    #[error("the printer did not answer or cannot be used without a driver: {said}")]
    PrinterNotReached { said: String },
    #[error("the printer {name} takes no jobs")]
    TakesNoJobs { name: String },
    #[error("it cannot be done as things are: {said}")]
    NotPossible { said: String },
    #[error("the print service refused ({status:#06x}): {said}", status = status.0)]
    Refused { status: Status, said: String },
    #[error("the print service answered with {status} of HTTP")]
    NoAnswerOfIpp { status: u16 },
    #[error("the answer was cut off")]
    CutOff,
    #[error("no answer in time")]
    TooSlow,
    #[error("the answer was not understood: {0:?}")]
    NotUnderstood(Garbled),
    #[error("the answer was longer than is taken: {0:?}")]
    TooMuch(Bound),
    #[error("nowhere to keep what this person chose")]
    NoHome,
    #[error("{} could not be read", path.display())]
    NotRead {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{} could not be written", path.display())]
    NotWritten {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{} is larger than such a file is", path.display())]
    TooLarge { path: PathBuf },
    #[error("the network could not be looked over")]
    NotLooked(#[source] zbus::Error),
    #[error("speaking over the socket failed")]
    Io(#[source] io::Error),
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum About<'a> {
    Nothing,
    Printer(&'a str),
    Job(u32),
}

impl Error {
    pub(crate) fn from_io(source: io::Error) -> Self {
        match source.kind() {
            io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut => Self::TooSlow,

            io::ErrorKind::UnexpectedEof
            | io::ErrorKind::ConnectionReset
            | io::ErrorKind::BrokenPipe => Self::CutOff,

            _ => Self::Io(source),
        }
    }

    pub(crate) fn from_http(status: u16) -> Self {
        match status {
            401 | 403 => Self::SignInNeeded,
            _ => Self::NoAnswerOfIpp { status },
        }
    }

    pub(crate) fn from_ipp(status: Status, said: String, about: About<'_>) -> Self {
        match (status, about) {
            (Status::FORBIDDEN | Status::NOT_AUTHENTICATED | Status::NOT_AUTHORIZED, _) => {
                Self::SignInNeeded
            }

            (Status::NOT_FOUND, About::Printer(name)) => Self::NoSuchPrinter {
                name: name.to_owned(),
            },

            (Status::NOT_FOUND, About::Job(number)) => Self::NoSuchJob { number },
            (Status::NOT_POSSIBLE, _) => Self::NotPossible { said },
            (Status::DEVICE_ERROR, _) => Self::PrinterNotReached { said },

            (Status::NOT_ACCEPTING_JOBS, About::Printer(name)) => Self::TakesNoJobs {
                name: name.to_owned(),
            },

            _ => Self::Refused { status, said },
        }
    }

    pub(crate) fn tells_of_an_absent_service(&self) -> bool {
        matches!(self, Self::NotThere { .. })
    }
}
