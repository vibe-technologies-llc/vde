use std::{io, path::PathBuf, sync::Arc};

use vde_toolkit::config;

use crate::words;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{}", words::no_pictures_in(folder.display()))]
    NoneThere { folder: PathBuf },
    #[error("{}", words::not_a_picture(vde_work::name_of(path)))]
    NotAPicture { path: PathBuf },
    #[error("the working folder is not known")]
    NoFolder {
        #[source]
        source: io::Error,
    },
    #[error("{}", words::could_not_start(program))]
    NotStarted {
        program: &'static str,
        #[source]
        source: io::Error,
    },
    #[error("{}", words::could_not_crop())]
    NotCropped {
        #[source]
        source: vde_picture::Error,
    },
    #[error("{}", words::could_not_write(path.display()))]
    NotWritten {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{}", trouble.told)]
    NotBinned { trouble: vde_work::Trouble },
    #[error("{}", trouble.told)]
    NotPutInPlace { trouble: vde_work::Trouble },
    #[error("{}", words::could_not_turn())]
    NotTurned {
        #[source]
        source: Arc<vde_picture::Error>,
    },
    #[error("{}", words::cannot_be_turned())]
    CannotBeTurned,
    #[error("{}", words::could_not_hang_up())]
    NotHungUp {
        #[source]
        source: config::Error,
    },
    #[error(transparent)]
    Toolkit(#[from] vde_toolkit::Error),
    #[error(transparent)]
    Work(#[from] vde_work::Error),
}
