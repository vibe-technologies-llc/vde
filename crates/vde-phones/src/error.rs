use std::{io, path::PathBuf};

use thiserror::Error;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Error)]
pub enum Error {
    #[error("no state folder could be found")]
    NoStateFolder,
    #[error("could not prepare state folder {}", path.display())]
    StateFolder {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("could not open control door")]
    Door(#[from] vde_phones_client::Error),
    #[error("could not listen for signals")]
    Signals {
        #[source]
        source: io::Error,
    },
    #[error("could not spawn worker thread")]
    Thread {
        #[source]
        source: io::Error,
    },
}
