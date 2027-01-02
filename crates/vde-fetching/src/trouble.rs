use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{Address, Algorithm};

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Error, Serialize)]
pub enum Reason {
    #[error("no server is called {host}")]
    HostNotFound { host: String },
    #[error("{host} cannot be reached")]
    HostUnreachable { host: String },
    #[error("{host} refuses connections")]
    ConnectionRefused { host: String },
    #[error("the connection to {host} was lost")]
    ConnectionLost { host: String },
    #[error("{host} sent nothing for {seconds} s")]
    Silent { host: String, seconds: u64 },
    #[error("{host} is not trusted: {why}")]
    NotTrusted { host: String, why: Distrust },
    #[error("this processor lacks what secure connections need")]
    ProcessorTooOld,
    #[error("the proxy {proxy} answered {status}")]
    ProxyRefused { proxy: String, status: u16 },
    #[error("the address of the proxy for {scheme} cannot be read")]
    ProxyUnreadable { scheme: String },
    #[error("the file is not there ({status})")]
    NotThere { status: u16 },
    #[error("the server does not allow it ({status})")]
    NotAllowed { status: u16 },
    #[error("the server is too busy ({status})")]
    ServerBusy { status: u16 },
    #[error("the server has trouble ({status})")]
    ServerTrouble { status: u16 },
    #[error("the server gave an answer that does not fit ({status})")]
    UnexpectedStatus { status: u16 },
    #[error("{from} leads on to {to}, which is not encrypted")]
    LeavesSecureConnection { from: Address, to: Address },
    #[error("more than {limit} redirects")]
    TooManyRedirects { limit: u32 },
    #[error("a redirect leads to an address that cannot be read")]
    RedirectUnreadable,
    #[error("{host} sent something that cannot be read: {what}")]
    Garbled { host: String, what: Garbled },
    #[error("the file on the server changed again and again")]
    KeepsChanging,
    #[error("the file has {found} bytes in place of {expected}")]
    LengthDiffers { expected: u64, found: u64 },
    #[error("the {algorithm} checksum is {found} in place of {expected}")]
    ChecksumDiffers {
        algorithm: Algorithm,
        expected: String,
        found: String,
    },
    #[error("{needed} bytes are needed in {folder} and {free} are free")]
    DiskFull {
        folder: PathBuf,
        needed: u64,
        free: u64,
    },
    #[error("the folder {folder} is not there")]
    FolderMissing { folder: PathBuf },
    #[error("{path} may not be written")]
    NotWritable { path: PathBuf },
    #[error("{path} cannot be written (error {code})")]
    DiskTrouble { path: PathBuf, code: i32 },
    #[error("the list of files could not be had from anyone")]
    NobodyHasTheList,
    #[error("piece {piece} has the wrong {algorithm} checksum")]
    PieceChecksumDiffers { piece: u64, algorithm: Algorithm },
    #[error("the two halves of the torrent do not describe the same files")]
    TorrentHalvesDiffer,
    #[error("the torrent is of version {version}, which is not known")]
    TorrentTooNew { version: u64 },
    #[error("the torrent cannot be read")]
    TorrentUnreadable,
    #[error("the proxy cannot carry {scheme}")]
    ProxyNotSupported { scheme: String },
    #[error("{host} has no encryption, so the sign-in was not sent")]
    PlainTextSignIn { host: String },
    #[error("{host} offered encryption and then failed to start it")]
    TlsFailed { host: String },
    #[error("that address names a folder, not a file")]
    IsAFolder,
    #[error("ssh is not installed on this computer")]
    SshNotInstalled,
    #[error("the host key of {host} has changed")]
    HostKeyChanged { host: String },
    #[error("the host key of {host} was not accepted")]
    HostKeyNotTrusted { host: String },
    #[error("{host} does not offer SFTP")]
    NoSftp { host: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Error, Serialize)]
pub enum Distrust {
    #[error("the certificate has expired")]
    Expired,
    #[error("the certificate is not valid yet")]
    NotValidYet,
    #[error("the certificate belongs to another server")]
    OtherName,
    #[error("nobody trusted signed the certificate")]
    UnknownIssuer,
    #[error("the certificate was withdrawn")]
    Revoked,
    #[error("the certificate is broken")]
    Broken,
    #[error("no common way to encrypt")]
    NoCommonWay,
    #[error("no certificates to trust were found on this computer")]
    NoRoots,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Error, Serialize)]
pub enum Garbled {
    #[error("the head of the answer")]
    Head,
    #[error("a head that is too long")]
    HeadTooLong,
    #[error("a length")]
    Length,
    #[error("another part than was asked for")]
    Part,
    #[error("the pieces of the answer")]
    Chunks,
    #[error("encryption")]
    Encryption,
    #[error("HTTP/2")]
    SecondVersion,
    #[error("more than was announced")]
    TooMuch,
    #[error("the description of a torrent")]
    Torrent,
    #[error("a reply")]
    Reply,
    #[error("a data port")]
    DataPort,
}
