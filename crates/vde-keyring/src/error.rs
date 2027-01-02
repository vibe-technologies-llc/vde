use crate::words;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Refusal {
    #[error("{}", words::the_keyring_is_locked())]
    Locked,

    #[error("{}", words::it_is_gone())]
    Gone,

    #[error("{why}")]
    Failed { why: String },

    #[error("{}", words::unreachable_title())]
    Unreached,

    #[error("{}", words::not_verified_title())]
    NotVerified,

    #[error("{}", words::not_understood())]
    NotUnderstood,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NotSaved {
    #[error("{why}")]
    NotWritten { why: String },

    #[error("{why}")]
    KeyNotMade { why: String },

    #[error(transparent)]
    Refused(Refusal),
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NotBroughtBack {
    #[error("{}", words::not_the_copy_password())]
    NotThePassword,

    #[error("{}", words::not_the_password())]
    NotTheLoginPassword,

    #[error("{}", words::cannot_check())]
    CannotCheck,

    #[error("{}", words::not_a_copy())]
    NotACopy,

    #[error("{why}")]
    NotRead { why: String },

    #[error("{why}")]
    KeyNotMade { why: String },

    #[error(transparent)]
    Refused(Refusal),
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NotBroughtOver {
    #[error("{}", words::not_the_wallet_password())]
    NotThePassword,

    #[error("{}", words::sealed_with_gnupg())]
    SealedWithGnuPg,

    #[error("{}", words::wallet_not_read(why))]
    NotRead { why: String },

    #[error("{why}")]
    NotSealed { why: String },

    #[error(transparent)]
    Refused(Refusal),
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Toolkit(#[from] vde_toolkit::Error),
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

impl From<vde_wallets::Error> for NotBroughtOver {
    fn from(error: vde_wallets::Error) -> Self {
        match error {
            vde_wallets::Error::NotThePassword => Self::NotThePassword,
            vde_wallets::Error::SealedWithGnuPg => Self::SealedWithGnuPg,
            error => Self::NotRead {
                why: vde_words::reason(&error),
            },
        }
    }
}
