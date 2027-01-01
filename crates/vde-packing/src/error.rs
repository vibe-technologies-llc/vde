use std::{
    io,
    path::{Path, PathBuf},
};

use zip::result::ZipError;

use crate::{made::TooManyParts, packing::Format, whole::MOST_PARTS};

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{} could not be read", path.display())]
    Read {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{} could not be written", path.display())]
    Written {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{} is no archive", path.display())]
    NotAnArchive { path: PathBuf },
    #[error("{} holds files, not the picture of a drive", path.display())]
    HoldsFiles { path: PathBuf },
    #[error("{} is a RAR archive, which cannot be read", path.display())]
    Rar { path: PathBuf },
    #[error("{} is damaged", path.display())]
    Damaged {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("the ZIP archive {} is damaged", path.display())]
    DamagedZip {
        path: PathBuf,
        #[source]
        source: ZipError,
    },
    #[error("the 7z archive {} is damaged", path.display())]
    DamagedSevenZip {
        path: PathBuf,
        #[source]
        source: Box<sevenz_rust2::Error>,
    },
    #[error("{} is packed in a way that is not known", path.display())]
    UnknownMethod { path: PathBuf },
    #[error("{} needs more memory to unpack than is given", path.display())]
    TooMuchMemory { path: PathBuf },
    #[error("{} holds a file with holes in it, which is not unpacked", path.display())]
    Sparse { path: PathBuf, name: String },
    #[error("{} is locked with a password", path.display())]
    NeedsPassword { path: PathBuf },
    #[error("the password for {} is wrong", path.display())]
    WrongPassword { path: PathBuf },
    #[error("{} names a file outside itself: {name:?}", path.display())]
    UnsafeName { path: PathBuf, name: String },
    #[error("{} already holds {}", path.display(), name.display())]
    NameTaken { path: PathBuf, name: PathBuf },
    #[error("{} uses {} as a file and as a folder", path.display(), name.display())]
    Twice { path: PathBuf, name: PathBuf },
    #[error("{} holds more than {most} files and folders", path.display())]
    TooMany { path: PathBuf, most: u64 },
    #[error("there is not enough room left to unpack {}", path.display())]
    NoRoom { path: PathBuf, free: u64 },
    #[error("it was stopped")]
    Stopped,
    #[error("{} changed while it was packed", path.display())]
    Changed { path: PathBuf },
    #[error("the name of {} cannot be written into this kind of archive", path.display())]
    NameNotText { path: PathBuf },
    #[error("the ZIP archive {} could not be written", path.display())]
    ZipNotWritten {
        path: PathBuf,
        #[source]
        source: ZipError,
    },
    #[error("the 7z archive {} could not be written", path.display())]
    SevenZipNotWritten {
        path: PathBuf,
        #[source]
        source: Box<sevenz_rust2::Error>,
    },
    #[error("{format:?} archives cannot be locked with a password")]
    PasswordNotSupported { format: Format },
    #[error("{} would be in more than {most} parts", path.display())]
    TooManyParts { path: PathBuf, most: usize },
    #[error("{} cannot be changed in place", path.display())]
    CannotEdit { path: PathBuf },
    #[error("the process that reads {} could not be started", path.display())]
    ReaderNotStarted {
        path: PathBuf,
        #[source]
        source: vde_apart::Error,
    },
    #[error("the process that reads {} ended before it was done", path.display())]
    ReaderEnded {
        path: PathBuf,
        #[source]
        source: vde_apart::Error,
    },
    #[error("the process that reads {} stopped answering", path.display())]
    ReaderSilent { path: PathBuf },
    #[error("the process that reads {} said what cannot be true", path.display())]
    ReaderGarbled { path: PathBuf },
}

impl Error {
    pub(crate) fn read(path: &Path, source: io::Error) -> Self {
        Self::Read {
            path: path.to_path_buf(),
            source,
        }
    }

    pub(crate) fn written(path: &Path, source: io::Error) -> Self {
        if source
            .get_ref()
            .is_some_and(|inner| inner.is::<TooManyParts>())
        {
            return Self::TooManyParts {
                path: path.to_path_buf(),
                most: MOST_PARTS,
            };
        }

        Self::Written {
            path: path.to_path_buf(),
            source,
        }
    }

    pub(crate) fn damaged(path: &Path, source: io::Error) -> Self {
        if source.kind() == io::ErrorKind::OutOfMemory {
            return Self::TooMuchMemory {
                path: path.to_path_buf(),
            };
        }

        Self::Damaged {
            path: path.to_path_buf(),
            source,
        }
    }

    pub(crate) fn holds_files(path: &Path) -> Self {
        Self::HoldsFiles {
            path: path.to_path_buf(),
        }
    }

    pub(crate) fn not_an_archive(path: &Path) -> Self {
        Self::NotAnArchive {
            path: path.to_path_buf(),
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
