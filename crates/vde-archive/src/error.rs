use std::{io, path::PathBuf};

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the window could not run")]
    Toolkit(#[from] vde_toolkit::Error),
    #[error("the archive {path} could not be reached")]
    Path {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}
