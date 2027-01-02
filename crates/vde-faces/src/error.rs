use std::{fmt, io, path::PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::words;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, Deserialize, Serialize)]
pub enum UnsupportedFormat {
    Woff,
    Woff2,
    Type1,
    Bitmap,
}

impl fmt::Display for UnsupportedFormat {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Woff => formatter.write_str("WOFF"),
            Self::Woff2 => formatter.write_str("WOFF2"),
            Self::Type1 => formatter.write_str("Type 1"),
            Self::Bitmap => formatter.write_str("Bitmap"),
        }
    }
}

#[derive(Debug, Error)]
pub enum Error {
    #[error("{}", words::could_not_read(path.display()))]
    Read {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    #[error("{}", words::could_not_write(path.display()))]
    Write {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    #[error("{}", words::file_too_large(path.display()))]
    FileTooLarge { path: PathBuf, size: u64, max: u64 },

    #[error("{}", words::archive_too_large(path.display()))]
    ArchiveTooLarge { path: PathBuf, max: u64 },

    #[error("{}", words::too_many_archive_entries(*count, *max, path.display()))]
    TooManyArchiveEntries {
        path: PathBuf,
        count: usize,
        max: usize,
    },

    #[error("{}", words::unsupported_format(format))]
    UnsupportedFormat {
        path: PathBuf,
        format: UnsupportedFormat,
    },

    #[error("{}", words::not_a_font(path.display()))]
    NotAFont { path: PathBuf },

    #[error("{}", words::overlapping_tables(path.display()))]
    OverlappingTables { path: PathBuf },

    #[error("{}", words::too_many_faces(path.display()))]
    TooManyFaces { path: PathBuf, count: u32, max: u32 },

    #[error("{}", words::no_family_name(path.display()))]
    NoFamilyName { path: PathBuf },

    #[error("{}", words::no_fonts_in_archive(path.display()))]
    NoFontsInArchive { path: PathBuf },

    #[error("{}", words::already_exists(path.display()))]
    AlreadyExists { path: PathBuf },

    #[error("{}", words::unsafe_file_name(name))]
    UnsafeFileName { name: String },

    #[error("{}", words::system_font_cannot_be_removed(path.display()))]
    SystemFontCannotBeRemoved { path: PathBuf },

    #[error("{}", words::config_folder_not_read(folder.display()))]
    ConfigFolderNotRead { folder: PathBuf },

    #[error("{}", words::could_not_trash(path.display()))]
    Trash {
        path: PathBuf,
        #[source]
        source: Box<vde_work::Error>,
    },

    #[error("{}", words::reader_failed(path.display()))]
    Apart {
        path: PathBuf,
        #[source]
        source: Box<vde_apart::Error>,
    },

    #[error("{}", words::archive_error(path.display()))]
    Archive {
        path: PathBuf,
        #[source]
        source: Box<vde_packing::Error>,
    },

    #[error("{}", words::stopped())]
    Stopped,
}
