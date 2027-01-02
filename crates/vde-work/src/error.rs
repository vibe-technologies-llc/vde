use std::{
    error,
    ffi::OsString,
    io,
    path::{Path, PathBuf},
};

use crate::{held::AnothersLink, packed, trouble::Fault, words};

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{}", words::could_not_read(path.display()))]
    Read {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{}", words::link_of_another(link.display()))]
    AnothersLink { link: PathBuf },
    #[error("{}", words::could_not_write(path.display()))]
    Written {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{}", words::could_not_delete(path.display()))]
    NotDeleted {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{}", words::neither_file_nor_folder(path.display()))]
    NotAFile { path: PathBuf },
    #[error("{}", words::into_itself(path.display()))]
    IntoItself { path: PathBuf },
    #[error("{}", words::not_a_name(name.display()))]
    NotAName { name: OsString },
    #[error("{}", words::not_an_export(export))]
    NotAnExport { export: String },
    #[error("{}", words::not_a_port())]
    NotAPort,
    #[error("{}", words::name_too_long(name.display()))]
    TooLong { name: OsString },
    #[error("{}", words::not_binned(path.display()))]
    NotBinned {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{}", words::not_replaced(at.display()))]
    NotReplaced {
        at: PathBuf,
        by: PathBuf,
        into: PathBuf,
    },
    #[error("{}", words::not_known_where(path.display()))]
    NotKnownWhere { path: PathBuf },
    #[error("{}", words::was_stopped())]
    Stopped,
    #[error("{}", words::not_joined(host, share))]
    NotJoined {
        host: String,
        share: String,
        #[source]
        source: io::Error,
    },
    #[error("{}", words::already_joined(host, share))]
    AlreadyJoined { host: String, share: String },
    #[error("{}", words::too_many_shares(most))]
    TooManyShares { most: usize },
    #[error("{}", words::not_parted(path.display()))]
    NotParted {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{}", words::not_a_share(path.display()))]
    NotAShare { path: PathBuf },
    #[error("{}", words::needs_a_password(path.display()))]
    Locked { path: PathBuf },
    #[error("{}", words::wrong_password(path.display()))]
    WrongPassword { path: PathBuf },
    #[error("{}", packed::told(source))]
    Packing {
        #[source]
        source: Box<vde_packing::Error>,
    },
    #[error("{}", words::nobody_asks())]
    NobodyAsks,
    #[error("{}", words::not_known_person(person))]
    NotKnownPerson { person: u32 },
    #[error("{}", words::unsafe_bin(path.display()))]
    UnsafeBin { path: PathBuf },
    #[error("{}", words::not_allowed())]
    NotAllowed,
    #[error("{}", words::helper_not_started())]
    NotHelped {
        #[source]
        source: io::Error,
    },
    #[error("{}", words::helper_not_understood())]
    NotUnderstood {
        #[source]
        source: postcard::Error,
    },
}

impl Error {
    pub fn read(path: &Path, source: io::Error) -> Self {
        Self::Read {
            path: path.to_path_buf(),
            source,
        }
    }

    pub fn written(path: &Path, source: io::Error) -> Self {
        Self::Written {
            path: path.to_path_buf(),
            source,
        }
    }

    pub fn deleted(path: &Path, source: io::Error) -> Self {
        Self::NotDeleted {
            path: path.to_path_buf(),
            source,
        }
    }

    pub(crate) fn settling(folder: &Path, source: io::Error) -> Self {
        match source
            .get_ref()
            .and_then(|source| source.downcast_ref::<AnothersLink>())
        {
            Some(AnothersLink(link)) => Self::AnothersLink { link: link.clone() },
            None => Self::written(folder, source),
        }
    }

    pub(crate) fn packing(error: vde_packing::Error, into: &Path) -> Self {
        match error {
            vde_packing::Error::Read { path, source } => Self::Read { path, source },
            vde_packing::Error::Written { source, .. } => Self::written(into, source),
            vde_packing::Error::Stopped => Self::Stopped,
            vde_packing::Error::NeedsPassword { path } => Self::Locked { path },
            vde_packing::Error::WrongPassword { path } => Self::WrongPassword { path },
            source => Self::Packing {
                source: Box::new(source),
            },
        }
    }

    pub fn told(&self) -> String {
        if matches!(self, Self::Packing { .. }) {
            return self.to_string();
        }

        let Some(source) = error::Error::source(self) else {
            return self.to_string();
        };
        let kind = source.downcast_ref::<io::Error>().map(io::Error::kind);

        let reason = match kind {
            Some(io::ErrorKind::StorageFull) => return words::drive_is_full().to_owned(),
            Some(io::ErrorKind::QuotaExceeded) => return words::room_is_used_up().to_owned(),
            Some(io::ErrorKind::ReadOnlyFilesystem) => return words::drive_only_read().to_owned(),
            kind => kind
                .and_then(reason_of)
                .map_or_else(|| vde_words::reason(source), str::to_owned),
        };

        format!("{self}: {reason}")
    }

    pub fn fault(&self) -> Option<Fault> {
        let (path, source) = match self {
            Self::Read { path, source }
            | Self::Written { path, source }
            | Self::NotDeleted { path, source }
            | Self::NotBinned { path, source } => (path, source),
            _ => return None,
        };
        let reason = match source.kind() {
            io::ErrorKind::StorageFull => words::drive_is_full().to_owned(),
            io::ErrorKind::QuotaExceeded => words::room_is_used_up().to_owned(),
            io::ErrorKind::ReadOnlyFilesystem => words::drive_only_read().to_owned(),
            kind => reason_of(kind).map_or_else(|| vde_words::reason(source), str::to_owned),
        };

        Some(Fault {
            path: path.clone(),
            reason,
        })
    }

    pub fn ends_it_all(&self) -> bool {
        match self {
            Self::Stopped => true,
            Self::Written { source, .. } => matches!(
                source.kind(),
                io::ErrorKind::StorageFull
                    | io::ErrorKind::QuotaExceeded
                    | io::ErrorKind::ReadOnlyFilesystem
            ),
            _ => false,
        }
    }
}

fn reason_of(kind: io::ErrorKind) -> Option<&'static str> {
    match kind {
        io::ErrorKind::PermissionDenied => Some(words::has_no_right()),
        io::ErrorKind::ResourceBusy => Some(words::is_in_use()),
        io::ErrorKind::DirectoryNotEmpty => Some(words::is_being_filled()),
        io::ErrorKind::NotFound => Some(words::is_not_there()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::{io, path::Path};

    use super::Error;

    #[test]
    fn a_full_drive_is_told_once_and_without_the_name_of_a_file_on_its_way() {
        let failed = |kind: io::ErrorKind| {
            Error::written(Path::new("/x/.vde-part-1/a"), io::Error::from(kind)).told()
        };

        assert!(!failed(io::ErrorKind::StorageFull).contains("vde-part"));
        assert!(!failed(io::ErrorKind::QuotaExceeded).contains("vde-part"));
        assert!(failed(io::ErrorKind::PermissionDenied).contains("/x/"));
    }

    #[test]
    fn error_stays_small_enough_for_result_large_err() {
        assert!(size_of::<Error>() <= 128, "{}", size_of::<Error>());
    }
}
