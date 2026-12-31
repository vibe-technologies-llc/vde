use std::{fmt, io, path::PathBuf};

use rustix::io::Errno;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{variable} is not set, so this is no session of a seat")]
    NoSession { variable: &'static str },
    #[error("logind failed while {op}")]
    Logind {
        op: Op,
        #[source]
        source: Box<zbus::Error>,
    },
    #[error("logind did not give {}", path.display())]
    NotGiven {
        path: PathBuf,
        #[source]
        source: Box<zbus::Error>,
    },
    #[error("{} is no device", path.display())]
    NoDevice {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("logind could not be listened to")]
    Listening {
        #[source]
        source: io::Error,
    },
    #[error("logind is no longer there")]
    Gone,
    #[error("RealtimeKit failed while {step}")]
    RealtimeKit {
        step: Raising,
        #[source]
        source: Box<zbus::Error>,
    },
    #[error("the kernel failed while {step}")]
    Permission {
        step: Permitting,
        #[source]
        source: Errno,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Connecting,
    FindingTheSession,
    TakingControl,
    GivingUpADevice,
    LettingADeviceGo,
    SwitchingTheConsole,
}

impl Op {
    pub(crate) fn failed(self) -> impl FnOnce(zbus::Error) -> Error {
        move |source| Error::Logind {
            op: self,
            source: Box::new(source),
        }
    }
}

impl fmt::Display for Op {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Connecting => "being connected to",
            Self::FindingTheSession => "finding the session",
            Self::TakingControl => "giving control of the session",
            Self::GivingUpADevice => "taking a device back",
            Self::LettingADeviceGo => "letting a device go",
            Self::SwitchingTheConsole => "switching the console",
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Raising {
    Connecting,
    AskingHowFar,
    Asking,
}

impl Raising {
    pub(crate) fn failed(self) -> impl FnOnce(zbus::Error) -> Error {
        move |source| Error::RealtimeKit {
            step: self,
            source: Box::new(source),
        }
    }
}

impl fmt::Display for Raising {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Connecting => "being connected to",
            Self::AskingHowFar => "being asked how far it goes",
            Self::Asking => "being asked for a higher priority",
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Permitting {
    Reading,
    TakingUp,
    GoingFirst,
    GivingBack,
    BeingSeenAgain,
}

impl Permitting {
    pub(crate) fn failed(self) -> impl FnOnce(Errno) -> Error {
        move |source| Error::Permission { step: self, source }
    }
}

impl fmt::Display for Permitting {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Reading => "saying what is permitted",
            Self::TakingUp => "putting the permission to go first into effect",
            Self::GoingFirst => "raising the priority",
            Self::GivingBack => "taking the permission to go first back",
            Self::BeingSeenAgain => "letting other programs see what this one is",
        })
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
