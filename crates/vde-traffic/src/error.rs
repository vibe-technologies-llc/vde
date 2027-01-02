use std::{io, path::PathBuf};

use aya::{EbpfError, maps::MapError, programs::ProgramError};

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the program that counts could not be put together")]
    NotPutTogether(#[from] object::write::Error),
    #[error("the kernel did not take what counts")]
    NotTaken(#[from] EbpfError),
    #[error("the kernel did not run what counts")]
    NotRun(#[from] ProgramError),
    #[error("what was counted could not be read")]
    NotRead(#[from] MapError),
    #[error("{name} is missing in what was given to the kernel")]
    Missing { name: &'static str },
    #[error("the programs of the person could not be found at {}", path.display())]
    NoPrograms {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}
