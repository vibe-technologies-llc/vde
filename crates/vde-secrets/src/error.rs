use std::io;

use zbus::DBusError;

use crate::safe::Refusal;

pub type Result<T, E = Error> = std::result::Result<T, E>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the vault cannot be begun")]
    NoVault { source: vde_vault::Error },

    #[error("the door for VDE's own programs cannot be opened")]
    NoDoor { source: vde_vault::Error },

    #[error("secrets could not be offered on the session bus")]
    NotOffered { source: Box<zbus::Error> },
}

#[derive(Debug, DBusError)]
#[zbus(prefix = "org.freedesktop.Secret.Error")]
pub enum Refused {
    #[zbus(error)]
    ZBus(zbus::Error),
    IsLocked(String),
    NoSession(String),
    NoSuchObject(String),
}

#[derive(Debug, thiserror::Error)]
pub enum NotAsked {
    #[error("nobody could be asked")]
    NoWindow { source: io::Error },
}

impl Refused {
    pub fn nothing_at(path: &str) -> Self {
        Self::NoSuchObject(format!("nothing is kept at {path}"))
    }
}

impl From<Refusal> for Refused {
    fn from(refusal: Refusal) -> Self {
        let said = refusal.to_string();

        match refusal {
            Refusal::Closed | Refusal::MustAsk | Refusal::Never => Self::IsLocked(said),
            Refusal::NotThere => Self::NoSuchObject(said),

            Refusal::TooLong { .. } | Refusal::Full => Self::ZBus(zbus::Error::FDO(Box::new(
                zbus::fdo::Error::LimitsExceeded(said),
            ))),

            Refusal::Unreadable
            | Refusal::CanBeRead
            | Refusal::NotPutAside { .. }
            | Refusal::NobodyByThatName { .. }
            | Refusal::Vault(_) => {
                Self::ZBus(zbus::Error::FDO(Box::new(zbus::fdo::Error::Failed(said))))
            }
        }
    }
}

impl From<Refused> for zbus::fdo::Error {
    fn from(refused: Refused) -> Self {
        match refused {
            Refused::ZBus(error) => Self::ZBus(error),
            Refused::NoSuchObject(said) => Self::UnknownObject(said),
            Refused::IsLocked(said) | Refused::NoSession(said) => Self::Failed(said),
        }
    }
}
