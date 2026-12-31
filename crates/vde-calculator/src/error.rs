use std::{io, path::PathBuf};

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Shown(#[from] vde_toolkit::Error),

    #[error("{} could not be read", path.display())]
    Unread {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    #[error("{} is damaged at line {line}", path.display())]
    Damaged { path: PathBuf, line: usize },

    #[error("{} could not be written", path.display())]
    NotKept {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}
