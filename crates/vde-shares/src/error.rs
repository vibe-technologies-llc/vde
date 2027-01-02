use std::{io, path::PathBuf};

use smb2::ErrorKind;

use crate::words;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{}", words::wants_a_login(host))]
    WantsALogin { host: String, is_wrong: bool },
    #[error("{}", words::host_not_found(host))]
    NotFound { host: String },
    #[error("{}", words::no_such_share(host, share))]
    NoSuchShare { host: String, share: String },
    #[error("{}", words::no_answer(host))]
    NoAnswer { host: String },
    #[error("{}", words::nfs_kerberos_not_supported(host))]
    KerberosNotSupported { host: String },
    #[error("{}", words::refused(host, source))]
    Refused {
        host: String,
        #[source]
        source: Box<smb2::Error>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Unreached {
    #[error("{}", words::not_reached(host))]
    NotReached { host: String },
    #[error("{}", words::host_not_found(host))]
    NotKnown { host: String },
    #[error("{}", words::key_changed(host))]
    KeyChanged { host: String },
    #[error("{}", words::key_not_accepted(host))]
    NotTrusted { host: String },
    #[error("{}", words::not_let_in(host))]
    Refused { host: String },
    #[error("{}", words::no_files_over_ssh(host))]
    NoSftp { host: String },
    #[error("{}", words::no_ssh_here())]
    NoSsh { host: String },
    #[error("{}", words::no_fuse_here())]
    NoFuse { host: String },
    #[error("{}", words::no_folder_for(host))]
    NoFolder { host: String },
    #[error("{}", words::nothing_to_reach_with(host))]
    NoHelper { host: String },
    #[error("{}", words::called_off())]
    CalledOff { host: String },
    #[error("{}", words::phone_away(host))]
    PhoneAway { host: String },
    #[error("{}", words::phone_not_allowed(host))]
    PhoneNotAllowed { host: String },
    #[error("{}", words::phone_unknown(host))]
    PhoneUnknown { host: String },
}

#[derive(Debug, thiserror::Error)]
pub enum NotLooked {
    #[error("no socket to ask the network with")]
    NoSocket {
        #[source]
        source: io::Error,
    },
    #[error("no number by chance to ask the network with")]
    NoChance {
        #[source]
        source: getrandom::Error,
    },
}

#[derive(Debug, thiserror::Error)]
#[error("{}", words::not_let_go(at.display()))]
pub struct NotLetGo {
    pub at: PathBuf,
    #[source]
    pub source: io::Error,
}

#[derive(Debug, thiserror::Error)]
pub enum KeyringError {
    #[error("{}", words::keyring_not_there(source))]
    NotThere {
        #[source]
        source: Box<zbus::Error>,
    },
    #[error("{}", words::keyring_refused(source))]
    Refused {
        #[source]
        source: Box<zbus::Error>,
    },
    #[error("{}", words::keyring_dismissed())]
    Dismissed,
    #[error("{}", words::keyring_garbled())]
    Garbled,
    #[error("{}", words::keyring_not_sealed(source))]
    NotSealed {
        #[source]
        source: vde_vault::Error,
    },
}

impl From<vde_secrets_client::Error> for KeyringError {
    fn from(error: vde_secrets_client::Error) -> Self {
        use vde_secrets_client::Error as Client;

        match error {
            Client::NotThere { source } => Self::NotThere { source },
            Client::Refused { source } => Self::Refused { source },
            Client::Dismissed => Self::Dismissed,
            Client::Garbled => Self::Garbled,
            Client::NotSealed { source } => Self::NotSealed { source },
        }
    }
}

type Kind = (&'static str, fn(String) -> Unreached);

impl Unreached {
    const CODES: [Kind; 14] = [
        ("not-reached", |host| Self::NotReached { host }),
        ("not-known", |host| Self::NotKnown { host }),
        ("key-changed", |host| Self::KeyChanged { host }),
        ("not-trusted", |host| Self::NotTrusted { host }),
        ("refused", |host| Self::Refused { host }),
        ("no-sftp", |host| Self::NoSftp { host }),
        ("no-ssh", |host| Self::NoSsh { host }),
        ("no-fuse", |host| Self::NoFuse { host }),
        ("no-folder", |host| Self::NoFolder { host }),
        ("no-helper", |host| Self::NoHelper { host }),
        ("called-off", |host| Self::CalledOff { host }),
        ("phone-away", |host| Self::PhoneAway { host }),
        ("phone-not-allowed", |host| Self::PhoneNotAllowed { host }),
        ("phone-unknown", |host| Self::PhoneUnknown { host }),
    ];

    pub(crate) fn code(&self) -> &'static str {
        let of_the_same_kind = |(_, of): &&Kind| {
            std::mem::discriminant(&of(String::new())) == std::mem::discriminant(self)
        };

        Self::CODES
            .iter()
            .find(of_the_same_kind)
            .map_or("no-helper", |(code, _)| code)
    }

    pub(crate) fn of_code(code: &[u8], host: &str) -> Option<Self> {
        Self::CODES
            .iter()
            .find(|(known, _)| known.as_bytes() == code)
            .map(|(_, of)| of(host.to_owned()))
    }
}

impl Error {
    pub(crate) fn told_by(host: &str, share: Option<&str>, source: smb2::Error) -> Self {
        let host = host.to_owned();

        match source.kind() {
            ErrorKind::AuthRequired | ErrorKind::GuestSessionRefused => Self::WantsALogin {
                host,
                is_wrong: true,
            },
            ErrorKind::AccessDenied | ErrorKind::SigningRequired => Self::WantsALogin {
                host,
                is_wrong: false,
            },
            ErrorKind::HostLookupFailed => Self::NotFound { host },
            ErrorKind::ConnectionLost | ErrorKind::TimedOut => Self::NoAnswer { host },

            kind => match share {
                Some(share) if kind == ErrorKind::NotFound => Self::NoSuchShare {
                    host,
                    share: share.to_owned(),
                },
                _ => Self::Refused {
                    host,
                    source: Box::new(source),
                },
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Error, Unreached};

    #[test]
    fn why_a_computer_was_not_reached_is_passed_on_by_a_word_and_read_back() {
        for (code, _) in Unreached::CODES {
            let why = Unreached::of_code(code.as_bytes(), "box").unwrap();

            assert_eq!(why.code(), code);
        }

        assert_eq!(Unreached::of_code(b"other", "box"), None);
    }

    #[test]
    fn error_stays_small_enough_for_result_large_err() {
        assert!(size_of::<Error>() <= 128, "{}", size_of::<Error>());
    }
}
