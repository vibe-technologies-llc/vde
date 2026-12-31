use std::{io, path::PathBuf};

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the camera was not allowed")]
    Refused,
    #[error("the desktop could not be asked for the camera")]
    Portal {
        #[source]
        source: Box<zbus::Error>,
    },
    #[error("the desktop gave no answer about the camera")]
    NoAnswer,
    #[error("the camera could not be spoken to")]
    Stream(#[from] vde_stream::Error),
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
    #[error("{} is not understood", path.display())]
    NotUnderstood {
        path: PathBuf,
        #[source]
        source: Box<toml_edit::de::Error>,
    },
    #[error("what was chosen could not be written down")]
    NotSaid {
        #[source]
        source: Box<toml_edit::ser::Error>,
    },
    #[error("{} has no name left for another", folder.display())]
    NoName { folder: PathBuf },
    #[error("could not wait for what comes next")]
    Waiting {
        #[source]
        source: io::Error,
    },
    #[error("the camera gave no picture to film")]
    NothingSeen,
    #[error("there is no folder for pictures and films")]
    NoFolders,
    #[error("no films can be made on this computer")]
    NoFilms(#[source] Box<vde_toolkit::render::Error>),
    #[error("a picture of the film could not be coded")]
    NotCoded(#[source] Box<vde_toolkit::render::Error>),
    #[error(transparent)]
    Filming(#[from] vde_filming::Error),
    #[error(transparent)]
    Picture(#[from] vde_picture::Error),
    #[error(transparent)]
    Window(#[from] vde_toolkit::Error),
}

impl From<zbus::Error> for Error {
    fn from(source: zbus::Error) -> Self {
        Self::Portal {
            source: Box::new(source),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Error;

    #[test]
    fn error_stays_small_enough_for_result_large_err() {
        assert!(size_of::<Error>() <= 128, "{}", size_of::<Error>());
    }
}
