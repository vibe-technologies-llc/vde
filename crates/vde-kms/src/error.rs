use std::{io, path::PathBuf};

use vde_color::NoPlan;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("could not list the graphics cards in {}", path.display())]
    Listing {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("could not open {}", path.display())]
    Open {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{} did not say what is connected to it", path.display())]
    Connectors {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{} is no graphics card with changes made whole", path.display())]
    NotAtomic {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("the graphics card has no property {name}")]
    NoProperty { name: &'static str },
    #[error("the screen has no plane above the rest")]
    NoPlaneAbove,
    #[error("a picture in the format {format:#010x} is not known")]
    Format { format: u32 },
    #[error("{} did not take a picture", path.display())]
    Picture {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{} did not take what was written into a picture", path.display())]
    Writing {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{} refused what was to be shown", path.display())]
    Commit {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{} did not keep how bright a screen gets", path.display())]
    Glow {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{} did not keep the colour table of a screen", path.display())]
    Table {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("a plane of the screen cannot change colours")]
    NoPipeline,
    #[error("no plane of the screen makes the colours right")]
    Plan(#[source] NoPlan),
    #[error("{} did not keep how a plane changes colours", path.display())]
    Pipeline {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("a graphics card did not keep a timeline")]
    Timeline {
        #[source]
        source: io::Error,
    },
    #[error("{} is another graphics card by now", path.display())]
    AnotherCard { path: PathBuf },
    #[error("whoever opens {} now would steer its screens", path.display())]
    WouldSteer { path: PathBuf },
    #[error("{} has nothing to spare that the headset could be lit by", path.display())]
    NothingToSpare { path: PathBuf },
    #[error("{} did not lend a headset", path.display())]
    Lending {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{} did not take a headset back", path.display())]
    TakingBack {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{} did not say what it has shown", path.display())]
    Flips {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}

impl Error {
    pub fn was_interrupted(&self) -> bool {
        matches!(
            self,
            Self::Flips { source, .. } if source.kind() == io::ErrorKind::Interrupted
        )
    }

    pub fn is_for_want_of_another_mode(&self) -> bool {
        matches!(
            self,
            Self::Commit { source, .. } if !matches!(
                source.kind(),
                io::ErrorKind::PermissionDenied | io::ErrorKind::Unsupported
            )
        )
    }

    pub fn is_for_want_of_memory(&self) -> bool {
        std::error::Error::source(self)
            .and_then(|source| source.downcast_ref::<io::Error>())
            .is_some_and(|source| source.kind() == io::ErrorKind::OutOfMemory)
    }

    pub const fn is_for_want_of_a_master(&self) -> bool {
        matches!(self, Self::WouldSteer { .. })
    }

    pub fn is_for_want_of_the_screen(&self) -> bool {
        matches!(
            self,
            Self::Commit { source, .. } | Self::TakingBack { source, .. }
                if source.kind() == io::ErrorKind::PermissionDenied
        )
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
