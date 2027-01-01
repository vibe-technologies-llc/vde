use std::{io, path::PathBuf};

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("there is no folder to keep the list of downloads in")]
    NoStateFolder,
    #[error("the downloads could not be begun")]
    NotBegun(#[from] vde_fetching::CannotStart),
    #[error("the window could not run")]
    Toolkit(#[from] vde_toolkit::Error),
    #[error("the file {path} could not be reached")]
    Path {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}
