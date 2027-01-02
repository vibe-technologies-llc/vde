use std::{path::PathBuf, time::Duration};

use thiserror::Error;
use vde_fetching::{AskError, NotAnAddress, Reason};

#[derive(Debug, Error)]
pub enum Error {
    #[error("no network connection")]
    NoNetwork,
    #[error("the service refused the request ({status})")]
    Refused { status: u16 },
    #[error("the certificate or proxy is not trusted")]
    Untrusted,
    #[error("too many questions were asked")]
    TooManyQuestions { retry_after: Option<Duration> },
    #[error("the service had trouble ({status})")]
    ServiceTrouble { status: u16 },
    #[error("the service did not answer within {} ms", after.as_millis())]
    TimedOut { after: Duration },
    #[error("the request was stopped")]
    Stopped,
    #[error("the answer was larger than {limit} bytes")]
    TooLarge { limit: usize },
    #[error("the answer was not understood: {what}")]
    NotUnderstood { what: Malformed },
    #[error("no place was found for {query:?}")]
    NoSuchPlace { query: String },
    #[error("the cache at {path} cannot be read: {why}")]
    CacheUnreadable { path: PathBuf, why: CacheFault },
    #[error("the cache at {path} cannot be written: {why}")]
    CacheUnwritable {
        path: PathBuf,
        #[source]
        why: std::io::Error,
    },
    #[error("the service address is invalid: {0}")]
    InvalidAddress(#[from] NotAnAddress),
}

#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum Malformed {
    #[error("broken JSON")]
    Json,
    #[error("broken XML")]
    Xml,
    #[error("document nested too deeply")]
    TooDeep,
    #[error("too many items in answer")]
    TooManyItems,
    #[error("invalid date or time")]
    DateTime,
    #[error("unknown time zone {name:?}")]
    TimeZone { name: String },
    #[error("invalid coordinates")]
    Coordinate,
    #[error("series lengths do not match")]
    SeriesLength,
    #[error("missing field {field}")]
    MissingField { field: &'static str },
    #[error("service error: {reason}")]
    ServiceError { reason: String },
    #[error("non-finite number")]
    NonFiniteNumber,
    #[error("forecast holds no data")]
    EmptyForecast,
}

#[derive(Debug, Error)]
pub enum CacheFault {
    #[error("I/O error: {0}")]
    Io(#[source] std::io::Error),
    #[error("file is larger than {limit} bytes")]
    TooLarge { limit: usize },
    #[error("truncated header")]
    Truncated,
    #[error("wrong file header")]
    BadMagic,
    #[error("unsupported cache version {found}")]
    UnsupportedVersion { found: u32 },
    #[error("checksum does not match")]
    BadChecksum,
    #[error("broken payload")]
    CorruptPayload,
    #[error("cached data failed validation")]
    InvalidData,
}

impl From<AskError> for Error {
    fn from(error: AskError) -> Self {
        match error {
            AskError::Stopped => Self::Stopped,
            AskError::TimedOut { after } => Self::TimedOut { after },
            AskError::TooLarge { limit } => Self::TooLarge { limit },
            AskError::NeedsSignIn { .. } => Self::Refused { status: 401 },
            AskError::Failed(reason) => match *reason {
                Reason::HostNotFound { .. }
                | Reason::HostUnreachable { .. }
                | Reason::ConnectionRefused { .. }
                | Reason::ConnectionLost { .. } => Self::NoNetwork,
                Reason::Silent { seconds, .. } => Self::TimedOut {
                    after: Duration::from_secs(seconds),
                },
                Reason::NotTrusted { .. }
                | Reason::ProcessorTooOld
                | Reason::ProxyRefused { .. }
                | Reason::ProxyUnreadable { .. }
                | Reason::ProxyNotSupported { .. }
                | Reason::LeavesSecureConnection { .. }
                | Reason::PlainTextSignIn { .. }
                | Reason::TlsFailed { .. }
                | Reason::HostKeyChanged { .. }
                | Reason::HostKeyNotTrusted { .. } => Self::Untrusted,
                Reason::NotAllowed { status } => Self::Refused { status },
                Reason::ServerBusy { .. } => Self::TooManyQuestions { retry_after: None },
                Reason::ServerTrouble { status }
                | Reason::NotThere { status }
                | Reason::UnexpectedStatus { status } => Self::ServiceTrouble { status },
                Reason::TooManyRedirects { .. }
                | Reason::RedirectUnreadable
                | Reason::Garbled { .. }
                | Reason::KeepsChanging
                | Reason::LengthDiffers { .. }
                | Reason::ChecksumDiffers { .. }
                | Reason::DiskFull { .. }
                | Reason::FolderMissing { .. }
                | Reason::NotWritable { .. }
                | Reason::DiskTrouble { .. }
                | Reason::NobodyHasTheList
                | Reason::PieceChecksumDiffers { .. }
                | Reason::TorrentHalvesDiffer
                | Reason::TorrentTooNew { .. }
                | Reason::TorrentUnreadable
                | Reason::IsAFolder
                | Reason::SshNotInstalled
                | Reason::NoSftp { .. } => Self::NotUnderstood {
                    what: Malformed::Json,
                },
            },
        }
    }
}
