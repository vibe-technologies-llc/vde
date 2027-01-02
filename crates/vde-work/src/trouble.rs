use std::{io, path::PathBuf};

use serde::{Deserialize, Serialize};

use crate::{error::Error, said};

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum Why {
    Denied,
    Cut,
    TooLong,
    NotBinned(#[serde(with = "said::path")] PathBuf),
    NotReplaced {
        #[serde(with = "said::path")]
        by: PathBuf,
        #[serde(with = "said::path")]
        into: PathBuf,
    },
    Locked(#[serde(with = "said::path")] PathBuf),
    WrongPassword(#[serde(with = "said::path")] PathBuf),
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Trouble {
    pub told: String,
    pub why: Why,
    pub at: Option<Fault>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Fault {
    #[serde(with = "said::path")]
    pub path: PathBuf,
    pub reason: String,
}

impl From<Error> for Trouble {
    fn from(error: Error) -> Self {
        let told = error.told();
        let at = error.fault();
        let why = match error {
            Error::Read { source, .. }
            | Error::Written { source, .. }
            | Error::NotDeleted { source, .. }
            | Error::NotBinned { source, .. }
            | Error::NotJoined { source, .. }
                if source.kind() == io::ErrorKind::PermissionDenied =>
            {
                Why::Denied
            }

            Error::Read { source, .. } if source.kind() == io::ErrorKind::NotConnected => Why::Cut,

            Error::TooLong { .. } => Why::TooLong,
            Error::Locked { path } => Why::Locked(path),
            Error::WrongPassword { path } => Why::WrongPassword(path),
            Error::NotBinned { path, .. } => Why::NotBinned(path),
            Error::NotReplaced { by, into, .. } => Why::NotReplaced { by, into },
            _ => Why::Other,
        };

        Self { told, why, at }
    }
}

#[cfg(test)]
mod tests {
    use std::{io, path::Path};

    use rustix::io::Errno;

    use super::{Trouble, Why};
    use crate::error::Error;

    #[test]
    fn a_folder_whose_line_is_cut_is_told_apart_from_one_that_may_not_be_read() {
        let why = |errno: Errno| {
            let source = io::Error::from_raw_os_error(errno.raw_os_error());

            Trouble::from(Error::read(Path::new("/a"), source)).why
        };

        assert_eq!(why(Errno::NOTCONN), Why::Cut);
        assert_eq!(why(Errno::ACCESS), Why::Denied);
        assert_eq!(why(Errno::IO), Why::Other);
    }

    #[test]
    fn what_could_not_be_deleted_says_where_it_is_and_why_apart() {
        let error = Error::deleted(
            Path::new("/scans/passport.jpg"),
            io::Error::from(io::ErrorKind::PermissionDenied),
        );
        let fault = Trouble::from(error).at.unwrap();

        assert_eq!(fault.path, Path::new("/scans/passport.jpg"));
        assert!(!fault.reason.contains("passport"), "{}", fault.reason);
    }
}
