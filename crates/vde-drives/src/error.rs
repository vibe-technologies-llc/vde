use std::{io, path::PathBuf};

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{} belongs to the system that runs", device.display())]
    OfTheMachine { device: PathBuf },
    #[error("{} has to be unlocked first", device.display())]
    Locked { device: PathBuf },
    #[error("{} holds nothing that can be done with this way", device.display())]
    DoesNotFit { device: PathBuf },
    #[error("{size} bytes of {} leave no room for its files", device.display())]
    LeavesNoRoom { device: PathBuf, size: u64 },
    #[error("{} gives nothing any more from byte {at} on", device.display())]
    GivesNothing { device: PathBuf, at: u64 },
    #[error("the files on {} are damaged", device.display())]
    Damaged { device: PathBuf },
    #[error("the partition table of {} is damaged or of an unknown kind", device.display())]
    TableNotUnderstood { device: PathBuf },
    #[error("the kernel still looks for a partition of {} at its old place", device.display())]
    NewPlaceNotKnown { device: PathBuf },
    #[error("how far it is could not be noted")]
    NotNoted {
        #[source]
        source: io::Error,
    },
    #[error("{} is one of several in the same drive", device.display())]
    SharesItsDrive { device: PathBuf },
    #[error("the drive says it did not erase itself")]
    NotErased,
    #[error("it is not open")]
    NotOpen,
    #[error("something on it is still in use")]
    Busy,
    #[error("this may not be done")]
    NotAllowed,
    #[error("nothing was done")]
    Dismissed,
    #[error("that is not its passphrase")]
    WrongPassphrase,
    #[error("it was stopped")]
    Stopped,
    #[error("UDisks says: {said}")]
    Refused { said: String },
    #[error("UDisks cannot do that here: {said}")]
    NotSupported { said: String },
    #[error("UDisks is not reached")]
    NotReached(#[source] zbus::Error),
    #[error("{} is larger than the {drive} bytes of the drive", path.display())]
    TooLarge { path: PathBuf, drive: u64 },
    #[error("{} starts no computer of today", path.display())]
    StartsNothing { path: PathBuf },
    #[error("{} is no longer there", device.display())]
    Gone { device: PathBuf },
    #[error("{} is too large for the stick and cannot be split", path.display())]
    CannotBeSplit { path: PathBuf },
    #[error(transparent)]
    Image(#[from] vde_packing::Error),
    #[error("{} is not read", path.display())]
    Read {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{} is not written", path.display())]
    Write {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("what was written to {} is not what is read back at byte {at}", device.display())]
    Differs { device: PathBuf, at: u64 },
}

impl From<zbus::Error> for Error {
    fn from(error: zbus::Error) -> Self {
        let zbus::Error::MethodError(name, said, _) = &error else {
            return Self::NotReached(error);
        };
        let said = said.as_deref().unwrap_or_default().trim();

        match name.rsplit('.').next().unwrap_or_default() {
            "NotAuthorizedDismissed" => Self::Dismissed,
            "NotAuthorized" | "NotAuthorizedCanObtain" => Self::NotAllowed,
            "NotMounted" => Self::NotOpen,
            "DeviceBusy" => Self::Busy,
            "Cancelled" => Self::Stopped,

            "NotSupported" => Self::NotSupported {
                said: said.to_owned(),
            },

            _ if said.contains("passphrase") || said.contains("Operation not permitted") => {
                Self::WrongPassphrase
            }

            _ => Self::Refused {
                said: said.to_owned(),
            },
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
