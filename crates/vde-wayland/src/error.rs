use std::io;

use wayland_client::{ConnectError, DispatchError, backend::WaylandError, globals::GlobalError};

use crate::Station;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("no Wayland compositor could be reached")]
    NoCompositor {
        #[source]
        source: ConnectError,
    },
    #[error("the compositor did not say what it offers")]
    NoRegistry {
        #[source]
        source: GlobalError,
    },
    #[error("the compositor does not offer {interface}")]
    NotOffered { interface: &'static str },
    #[error("nobody said which screen a {station:?} is put on")]
    NoScreenGiven { station: Station },
    #[error("the connection to the compositor broke")]
    ConnectionLost {
        #[source]
        source: WaylandError,
    },
    #[error("the compositor said what could not be understood")]
    NotUnderstood {
        #[source]
        source: Box<DispatchError>,
    },
    #[error("there is no memory for a picture")]
    NoMemory {
        #[source]
        source: io::Error,
    },
    #[error("could not wait for what comes next")]
    Waiting {
        #[source]
        source: io::Error,
    },
}

impl Error {
    pub fn is_of_a_lost_connection(&self) -> bool {
        let broken = match self {
            Self::ConnectionLost { source } => Some(source),
            Self::NoRegistry {
                source: GlobalError::Backend(source),
            } => Some(source),
            Self::NotUnderstood { source } => match &**source {
                DispatchError::Backend(source) => Some(source),
                DispatchError::BadMessage { .. } => None,
            },
            _ => None,
        };

        matches!(broken, Some(WaylandError::Io(_)))
    }
}

#[cfg(test)]
mod tests {
    use std::io;

    use wayland_client::{
        DispatchError,
        backend::{WaylandError, protocol::ProtocolError},
    };

    use super::Error;

    #[test]
    fn a_connection_is_lost_when_it_breaks_and_not_when_the_program_was_wrong() {
        let not_understood = |source| Error::NotUnderstood {
            source: Box::new(DispatchError::Backend(source)),
        };
        let broken = WaylandError::Io(io::ErrorKind::BrokenPipe.into());
        let wrong = WaylandError::Protocol(ProtocolError {
            code: 1,
            object_id: 1,
            object_interface: "wl_surface".to_owned(),
            message: String::new(),
        });

        assert!(not_understood(broken).is_of_a_lost_connection());
        assert!(!not_understood(wrong).is_of_a_lost_connection());
        assert!(!Error::NotOffered { interface: "" }.is_of_a_lost_connection());
    }

    #[test]
    fn error_stays_small_enough_for_result_large_err() {
        assert!(size_of::<Error>() <= 128, "{}", size_of::<Error>());
    }
}
