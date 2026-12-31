use std::{io, path::PathBuf};

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("it takes a screen or a window, its name and a file")]
    NotAsked,
    #[error("what is to be filmed is not there")]
    NotThere,
    #[error("the graphics card gives no memory that can be filmed")]
    NoSheet,
    #[error("there is no folder for the time of the session")]
    NoRuntimeFolder,
    #[error("something is filmed already")]
    FilmsAlready,
    #[error("nothing was seen, so there is no film")]
    NothingSeen,
    #[error("{} could not be written", path.display())]
    NotWritten {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("could not wait for what comes next")]
    Waiting {
        #[source]
        source: io::Error,
    },
    #[error("nobody could be told of the film")]
    NotTold {
        #[source]
        source: io::Error,
    },
    #[error(transparent)]
    Filming(#[from] vde_filming::Error),
    #[error(transparent)]
    Wayland(#[from] vde_wayland::Error),
    #[error(transparent)]
    Render(#[from] vde_render::Error),
}

#[cfg(test)]
mod tests {
    use super::Error;

    #[test]
    fn error_stays_small_enough_for_result_large_err() {
        assert!(size_of::<Error>() <= 128, "{}", size_of::<Error>());
    }
}
