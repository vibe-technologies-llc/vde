use std::{io, path::PathBuf};

use thiserror::Error;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Error)]
pub enum Error {
    #[error("the gamepad at {path} may not be opened")]
    PermissionDenied {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("the gamepad at {path} is gone")]
    NotFound {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("could not open the gamepad at {path}")]
    Open {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("could not read the gamepad at {path}")]
    Read {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("could not write axis calibration to the gamepad at {path}")]
    WriteCalibration {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("the gamepad does not offer that motor")]
    UnsupportedMotor,
    #[error("the gamepad may not be written to for rumble")]
    MotorPermissionDenied {
        #[source]
        source: io::Error,
    },
    #[error("could not drive the motors of the gamepad")]
    Motor {
        #[source]
        source: io::Error,
    },
    #[error("could not watch for gamepads coming and going")]
    Watch {
        #[source]
        source: io::Error,
    },
}

impl Error {
    pub(crate) fn opening(path: PathBuf, source: io::Error) -> Self {
        match source.kind() {
            io::ErrorKind::PermissionDenied => Self::PermissionDenied { path, source },
            io::ErrorKind::NotFound => Self::NotFound { path, source },
            _ => Self::Open { path, source },
        }
    }
}
