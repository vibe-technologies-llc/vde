use std::{io, path::PathBuf};

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(
        "nothing was started, as {word:?} means nothing here: the desktop is started without an option, the login screen with --greeter"
    )]
    NotUnderstood { word: String },
    #[error("XDG_RUNTIME_DIR does not say where the session's socket goes")]
    NoRuntimeFolder,
    #[error("every display name in {} is taken", folder.display())]
    NoFreeDisplay { folder: PathBuf },
    #[error("could not open the display {}", path.display())]
    Display {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("could not open the door of the keyring at {}", path.display())]
    Secrets {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{} is open to others, so the door of the keyring is not put there", folder.display())]
    OpenToOthers { folder: PathBuf },
    #[error("could not open a display for X11 at {}", path.display())]
    X11Display {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("could not tell where the parts of the desktop are installed")]
    Unplaced {
        #[source]
        source: io::Error,
    },
    #[error("{part} kept failing, and there is no desktop without it")]
    GaveUp { part: &'static str },
    #[error(transparent)]
    Supervisor(#[from] vde_supervisor::Error),
}

#[cfg(test)]
mod tests {
    use super::Error;

    #[test]
    fn error_stays_small_enough_for_result_large_err() {
        assert!(size_of::<Error>() <= 128, "{}", size_of::<Error>());
    }
}
