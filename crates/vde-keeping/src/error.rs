use std::{fmt, io, path::PathBuf};

use rustix::io::Errno;
use thiserror::Error;

use crate::ids::{PackId, PieceId, SnapshotId};

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Error)]
pub enum Error {
    #[error("random bytes unavailable: {source}")]
    Randomness { source: getrandom::Error },

    #[error("key derivation failed: {source}")]
    KeyDerivation { source: argon2::Error },

    #[error("password cost out of bounds: memory={memory_kib} KiB passes={passes} lanes={lanes}")]
    InvalidKdfParams {
        memory_kib: u32,
        passes: u32,
        lanes: u32,
    },

    #[error("wrong password or recovery key")]
    WrongCredentials,

    #[error("none of the store's keys can be read")]
    NoReadableKeySlot,

    #[error("invalid recovery key: {reason}")]
    InvalidRecoveryKey { reason: RecoveryKeyFault },

    #[error("the new key did not read back as it was written")]
    KeySlotNotWritten,

    #[error("cannot remove the last key slot")]
    CannotRemoveLastKeySlot,

    #[error("store already initialized")]
    AlreadyInitialized,

    #[error("store not initialized")]
    NotInitialized,

    #[error("the folder holds backups but no config")]
    BackupsWithoutConfig,

    #[error("{object} cannot be read: {fault}")]
    Malformed { object: Object, fault: Fault },

    #[error("piece {piece_id} is nowhere in the store")]
    MissingPiece { piece_id: PieceId },

    #[error("missing snapshot {snapshot_id}")]
    MissingSnapshot { snapshot_id: SnapshotId },

    #[error("folders of snapshot {snapshot_id} cannot be read, so nothing is thinned out")]
    UnreadableSnapshot { snapshot_id: SnapshotId },

    #[error("a thinning took away what this run built on, {attempts} times over")]
    OverrunByThinning { attempts: usize },

    #[error("the store did not list the claim of this run for ten minutes")]
    ClaimNotListed,

    #[error("object not found: {path}")]
    ObjectNotFound { path: String },

    #[error("object already there: {path}")]
    ObjectExists { path: String },

    #[error("object {path} is larger than {limit} bytes")]
    ObjectTooLarge { path: String, limit: u64 },

    #[error("invalid store object path: {path}")]
    InvalidObjectPath { path: String },

    #[error("no store at {}", path.display())]
    StoreNotFound { path: PathBuf },

    #[error("another file system lies at {} than when the store was opened", path.display())]
    StoreMoved { path: PathBuf },

    #[error("{what} is longer than {limit}")]
    TooLong { what: Lengthy, limit: usize },

    #[error("the restored folders hold more than the snapshot says")]
    MoreThanSaid { said: u64 },

    #[error("entry not found in snapshot: {}", path.display())]
    EntryNotFound { path: PathBuf },

    #[error("not a directory: {}", path.display())]
    NotADirectory { path: PathBuf },

    #[error("entry is not a regular file: {}", path.display())]
    NotAFile { path: PathBuf },

    #[error("target already exists: {}", path.display())]
    TargetExists { path: PathBuf },

    #[error("path escapes target directory")]
    PathEscape,

    #[error("invalid exclusion pattern: {pattern}")]
    InvalidPattern { pattern: String },

    #[error("store error at {}: {source}", path.display())]
    StoreIo { path: PathBuf, source: io::Error },

    #[error("filesystem error at {}: {source}", path.display())]
    FsIo { path: PathBuf, source: io::Error },

    #[error("a thread of the run could not be started: {source}")]
    Thread { source: io::Error },

    #[error("encryption failure")]
    EncryptionFailed,

    #[error("a thread of the run ended before its work was done")]
    WorkerGone,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Object {
    Config,
    KeySlot,
    Pack { pack_id: PackId },
    Piece { piece_id: PieceId },
    Index,
    Snapshot,
    Claim,
    Retirement,
    Listing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    Magic,
    Version { found: u16 },
    OtherId,
    OtherStore,
    Checksum,
    Seal,
    CutShort,
    Trailing { bytes: usize },
    Tag { found: u8 },
    Limit { found: u64, limit: u64 },
    Size { said: u64, was: u64 },
    Squeezed,
    OtherContents,
    Name,
    Order,
    Spans,
    Time,
    Text,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lengthy {
    Hostname,
    Root,
    Tag,
    Tags,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoveryKeyFault {
    WrongLength { found: usize, expected: usize },
    InvalidCharacter { byte: u8 },
    NonZeroPaddingBits,
    ChecksumMismatch,
}

impl fmt::Display for Object {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Config => f.write_str("the config"),
            Self::KeySlot => f.write_str("a key slot"),
            Self::Pack { pack_id } => write!(f, "pack {pack_id}"),
            Self::Piece { piece_id } => write!(f, "piece {piece_id}"),
            Self::Index => f.write_str("an index"),
            Self::Snapshot => f.write_str("a snapshot"),
            Self::Claim => f.write_str("a claim"),
            Self::Retirement => f.write_str("a retirement"),
            Self::Listing => f.write_str("a folder's listing"),
        }
    }
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Magic => f.write_str("it does not begin as one does"),
            Self::Version { found } => write!(f, "it is of the unknown version {found}"),
            Self::OtherId => f.write_str("it says it is another one"),
            Self::OtherStore => f.write_str("it belongs to another store"),
            Self::Checksum => f.write_str("its checksum is wrong"),
            Self::Seal => f.write_str("its seal is broken"),
            Self::CutShort => f.write_str("it ends too early"),
            Self::Trailing { bytes } => write!(f, "{bytes} bytes follow its end"),
            Self::Tag { found } => write!(f, "it holds the unknown tag {found}"),
            Self::Limit { found, limit } => write!(f, "it says {found} where {limit} is the most"),
            Self::Size { said, was } => write!(f, "it says {said} bytes and has {was}"),
            Self::Squeezed => f.write_str("it does not decompress"),
            Self::OtherContents => f.write_str("its contents are not what was kept"),
            Self::Name => f.write_str("it holds a name that no file can have"),
            Self::Order => f.write_str("its names are doubled or out of order"),
            Self::Spans => f.write_str("the parts of a file do not make up its size"),
            Self::Time => f.write_str("it holds an impossible time"),
            Self::Text => f.write_str("it holds text that is not UTF-8"),
        }
    }
}

impl fmt::Display for Lengthy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Hostname => "the name of the computer",
            Self::Root => "the path that is kept",
            Self::Tag => "a tag",
            Self::Tags => "the list of tags",
        })
    }
}

impl fmt::Display for RecoveryKeyFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WrongLength { found, expected } => {
                write!(f, "expected {expected} characters, got {found}")
            }

            Self::InvalidCharacter { byte } => write!(f, "invalid character 0x{byte:02x}"),
            Self::NonZeroPaddingBits => f.write_str("non-zero padding bits"),
            Self::ChecksumMismatch => f.write_str("checksum mismatch"),
        }
    }
}

impl Object {
    pub(crate) const fn is(self, fault: Fault) -> Error {
        Error::Malformed {
            object: self,
            fault,
        }
    }
}

impl Error {
    pub(crate) fn store_io(path: impl Into<PathBuf>, source: impl Into<io::Error>) -> Self {
        Self::StoreIo {
            path: path.into(),
            source: source.into(),
        }
    }

    pub(crate) fn fs_io(path: impl Into<PathBuf>, source: impl Into<io::Error>) -> Self {
        Self::FsIo {
            path: path.into(),
            source: source.into(),
        }
    }

    pub(crate) const fn is_gone(&self) -> bool {
        matches!(self, Self::ObjectNotFound { .. })
    }

    pub(crate) fn is_of_the_contents(&self) -> bool {
        match self {
            Self::Malformed { .. }
            | Self::ObjectNotFound { .. }
            | Self::ObjectTooLarge { .. }
            | Self::MissingPiece { .. } => true,
            Self::StoreIo { source, .. } => Errno::from_io_error(source) == Some(Errno::IO),
            _ => false,
        }
    }
}
