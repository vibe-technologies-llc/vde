use std::{io, time::Duration};

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("nobody here has the number {person}")]
    Nobody { person: u32 },
    #[error("who has an account here is not known")]
    NoPeople {
        #[source]
        source: io::Error,
    },
    #[error("unix_chkpwd, which knows whether a password is right, is not here")]
    NoChecker,
    #[error("unix_chkpwd could not be asked")]
    NotAsked {
        #[source]
        source: io::Error,
    },
    #[error("what changes a password did not start or cannot be waited for")]
    NotStarted {
        #[source]
        source: io::Error,
    },
    #[error("what changes a password said nothing for {waited:?}")]
    Silent { waited: Duration },
    #[error("what was typed is more than one line")]
    NotOneLine,
    #[error("who logs in by themselves cannot be read")]
    AutologinNotRead {
        #[source]
        source: io::Error,
    },
    #[error("others than the administrator may write who logs in by themselves")]
    AutologinNotTrusted,
    #[error("who logs in by themselves was not written down")]
    AutologinNotKept {
        #[source]
        source: io::Error,
    },
    #[error("{name} cannot be logged in by themselves")]
    MayNotLogInByThemselves { name: String },
    #[error("the security keys that open the lock cannot be read")]
    KeysNotRead {
        #[source]
        source: io::Error,
    },
    #[error("others than the administrator may write which security keys open the lock")]
    KeysNotTrusted,
    #[error("the security keys that open the lock were not written down")]
    KeysNotKept {
        #[source]
        source: io::Error,
    },
    #[error("what was told of a security key is not whole")]
    BrokenKey,
    #[error("no more than {most} security keys are kept for one person")]
    TooManyKeys { most: usize },
    #[error("that security key is kept already")]
    KeyKeptAlready,
    #[error("no security key of that name is kept")]
    NoSuchKey,
    #[error("how one may sign in without a password cannot be read")]
    WaysNotRead {
        #[source]
        source: io::Error,
    },
    #[error("others than the administrator may write how one signs in without a password")]
    WaysNotTrusted,
    #[error("how one may sign in without a password was not written down")]
    WaysNotKept {
        #[source]
        source: io::Error,
    },
    #[error("the administrator has said how polkit's questions are answered")]
    PamSetByTheAdministrator,
    #[error("PAM's module for fingers, or a stack for polkit to keep to, is not here")]
    NoFingerForPam,
    #[error("PAM's module that runs a program, or a stack for polkit to keep to, is not here")]
    NoKeyForPam,
    #[error("how polkit's questions are answered was not written down")]
    PamNotKept {
        #[source]
        source: io::Error,
    },
    #[error("getent, which knows people who are not in /etc/passwd, is not here")]
    NoDirectory,
    #[error("getent could not be asked")]
    NotLookedUp {
        #[source]
        source: io::Error,
    },
    #[error("who has an account elsewhere was not said within {waited:?}")]
    DirectorySilent { waited: Duration },
}

#[cfg(test)]
mod tests {
    use super::Error;

    #[test]
    fn error_stays_small_enough_for_result_large_err() {
        assert!(size_of::<Error>() <= 128, "{}", size_of::<Error>());
    }
}
