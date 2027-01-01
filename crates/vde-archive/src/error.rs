use std::{io, path::PathBuf};

use vde_work::Trouble;

use crate::words;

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

#[derive(Debug, thiserror::Error)]
pub enum Failure {
    #[error("{}", .0.told())]
    Work(#[from] vde_work::Error),
    #[error("{}", .0.told)]
    Bin(Trouble),
    #[error("{}", words::status_edit_failed())]
    NoFolderAbove { archive: PathBuf },
    #[error(transparent)]
    NotReadApart(#[from] vde_apart::Error),
}

impl Failure {
    pub fn read(path: &std::path::Path, source: io::Error) -> Self {
        vde_work::Error::read(path, source).into()
    }

    pub fn written(path: &std::path::Path, source: io::Error) -> Self {
        vde_work::Error::written(path, source).into()
    }
}

impl From<vde_packing::Error> for Failure {
    fn from(error: vde_packing::Error) -> Self {
        match error {
            vde_packing::Error::Read { path, source } => Self::read(&path, source),
            vde_packing::Error::Written { path, source } => Self::written(&path, source),

            source => vde_work::Error::Packing {
                source: Box::new(source),
            }
            .into(),
        }
    }
}
