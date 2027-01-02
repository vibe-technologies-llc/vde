use std::io;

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
    #[error("could not wait for what comes next")]
    Waiting {
        #[source]
        source: io::Error,
    },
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
