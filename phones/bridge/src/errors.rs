use std::io;

use thiserror::Error;
use uniffi::UnexpectedUniFFICallbackError;
use vde_tether::{CannotStart, NotACode, Refused, TooLong};

use crate::people::Power;

#[derive(Clone, Debug, PartialEq, Eq, Error, uniffi::Error)]
pub enum PhoneError {
    #[error("no computer with that key is known")]
    Unknown,
    #[error("the computer is away")]
    Away,
    #[error("the computer does not allow {power:?}")]
    NotAllowed { power: Power },
    #[error("too much waits to be sent already")]
    TooMuchWaits,
    #[error("it has {length} bytes, and {most} go through")]
    TooLong { length: u64, most: u64 },
    #[error("nothing is there to be sent")]
    NothingToSend,
    #[error("no transfer of that id stands")]
    NoSuchTransfer,
    #[error("that transfer was answered already")]
    AlreadyAnswered,
    #[error("there are {free} bytes of room, and {needed} are needed")]
    NoRoom { free: u64, needed: u64 },
    #[error("that is not an address")]
    NotAnAddress,
    #[error("the phone has no randomness to make a key of")]
    NoRandomness,
    #[error("the engine has stopped")]
    Stopped,
}

#[derive(Clone, Debug, PartialEq, Eq, Error, uniffi::Error)]
pub enum StartError {
    #[error("what was kept cannot be loaded")]
    StoreFailed,
    #[error("what was kept was written by a newer version of the app")]
    KeptByNewer,
    #[error("what was kept cannot be read")]
    KeptIsSpoilt,
    #[error("nothing was kept yet, and only the app itself may begin it")]
    NothingKept,
    #[error("the phone has no randomness to make a key of")]
    NoRandomness,
    #[error("no thread could be begun")]
    NoThread,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Error, uniffi::Error)]
pub enum CodeError {
    #[error("it is something else than a code of VDE")]
    SomethingElse,
    #[error("it is a code of VDE that cannot be read")]
    Spoilt,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Error, uniffi::Error)]
pub enum FileError {
    #[error("it is not there")]
    NotThere,
    #[error("it may not be opened")]
    NotAllowed,
    #[error("it is no file that can be read from any place in it")]
    NotAFile,
    #[error("there are more files than go in one sending")]
    TooMany,
    #[error("it cannot be read")]
    CannotBeRead,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Error, uniffi::Error)]
pub enum StoreError {
    #[error("the store cannot be opened now")]
    NotNow,
    #[error("the store does not work")]
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Error, uniffi::Error)]
pub enum HookError {
    #[error("the app threw an error of its own")]
    Failed,
}

impl From<UnexpectedUniFFICallbackError> for StoreError {
    fn from(_: UnexpectedUniFFICallbackError) -> Self {
        Self::Failed
    }
}

impl From<UnexpectedUniFFICallbackError> for HookError {
    fn from(_: UnexpectedUniFFICallbackError) -> Self {
        Self::Failed
    }
}

impl From<StoreError> for io::Error {
    fn from(error: StoreError) -> Self {
        Self::new(
            match error {
                StoreError::NotNow => io::ErrorKind::PermissionDenied,
                StoreError::Failed => io::ErrorKind::Other,
            },
            error,
        )
    }
}

impl From<HookError> for io::Error {
    fn from(error: HookError) -> Self {
        Self::other(error)
    }
}

impl From<Refused> for PhoneError {
    fn from(refused: Refused) -> Self {
        match refused {
            Refused::Unknown | Refused::TooManyKnown => Self::Unknown,
            Refused::Away => Self::Away,
            Refused::NotAllowed { power } => Self::NotAllowed {
                power: power.into(),
            },
            Refused::TooMuchWaits => Self::TooMuchWaits,
            Refused::LongerThanAWord => Self::TooLong {
                length: u64::MAX,
                most: vde_tether::words::LONGEST_WORD as u64,
            },
            Refused::TooLong(too_long) => too_long.into(),
            Refused::NoRoom { free, needed } => Self::NoRoom { free, needed },
            Refused::NoChance => Self::NoRandomness,
            Refused::Nothing => Self::NothingToSend,
            Refused::NoSuchTransfer => Self::NoSuchTransfer,
            Refused::Answered => Self::AlreadyAnswered,
            Refused::NotAnAddress => Self::NotAnAddress,
            Refused::Stopped => Self::Stopped,
        }
    }
}

impl From<TooLong> for PhoneError {
    fn from(too_long: TooLong) -> Self {
        Self::TooLong {
            length: too_long.length as u64,
            most: too_long.most as u64,
        }
    }
}

impl From<CannotStart> for StartError {
    fn from(error: CannotStart) -> Self {
        match error {
            CannotStart::NotLoaded(_) | CannotStart::NotSaved(_) => Self::StoreFailed,
            CannotStart::NotKept(vde_tether::NotKept::ByNewer { .. }) => Self::KeptByNewer,
            CannotStart::NotKept(_) => Self::KeptIsSpoilt,
            CannotStart::NothingKept => Self::NothingKept,
            CannotStart::NoChance(_) => Self::NoRandomness,
            CannotStart::NoThread(_) | CannotStart::NoPort(_) => Self::NoThread,
        }
    }
}

impl From<NotACode> for CodeError {
    fn from(error: NotACode) -> Self {
        match error {
            NotACode::OtherKind => Self::SomethingElse,
            NotACode::TooLong | NotACode::StrangeLetter | NotACode::Garbled(_) => Self::Spoilt,
        }
    }
}

impl From<io::Error> for FileError {
    fn from(error: io::Error) -> Self {
        match error.kind() {
            io::ErrorKind::NotFound => Self::NotThere,
            io::ErrorKind::PermissionDenied => Self::NotAllowed,
            io::ErrorKind::FileTooLarge => Self::TooMany,
            _ => Self::CannotBeRead,
        }
    }
}
