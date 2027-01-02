use std::{net::SocketAddr, ops::Range, path::PathBuf, sync::Arc};

use vde_fetching::{Checksum, DownloadLimits, Priority, SignIn, Source};

use crate::fetches::{Number, Stand};

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub number: Number,
    pub key: u64,
    pub name: String,
    pub folder: Arc<std::path::Path>,
    pub stand: Stand,
    pub size: Option<u64>,
    pub done: u64,
    pub down: u64,
    pub up: u64,
    pub is_torrent: bool,
    pub limits: DownloadLimits,
    pub error_code: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    pub path: PathBuf,
    pub size: u64,
    pub done: u64,
    pub is_wanted: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub host: String,
    pub address: Option<SocketAddr>,
    pub is_peer: bool,
    pub down: u64,
    pub up: u64,
}

#[derive(Clone, Debug, Default)]
pub struct Inside {
    pub uris: Vec<String>,
    pub info_hash: Option<String>,
    pub files: Vec<Part>,
    pub links: Vec<Link>,
    pub finished: Vec<Range<u64>>,
    pub sent: u64,
    pub seeders: u32,
    pub trackers: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct Wanted {
    pub source: Source,
    pub folder: PathBuf,
    pub instead: Option<PathBuf>,
    pub name: Option<String>,
    pub checksum: Option<Checksum>,
    pub sign_in: Option<SignIn>,
    pub referrer: Option<String>,
    pub limits: DownloadLimits,
    pub is_paused: bool,
    pub files: Vec<Priority>,
}

pub trait Served {
    fn rows(&self) -> Vec<Row>;

    fn inside(&self, number: Number) -> Option<Inside>;

    fn adds(&self, wanted: Wanted) -> Option<Number>;

    fn limits(&self, number: Number, limits: DownloadLimits);
}
