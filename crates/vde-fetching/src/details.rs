use std::{net::SocketAddr, ops::Range, path::PathBuf, sync::Arc, time::Duration};

use crate::{Address, Checksum, DownloadLimits, Priority, Source};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Via {
    Http1,
    Http2,
    Ftp,
    Ftps,
    Sftp,
    Torrent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectionState {
    Connecting,
    Loading,
    Waiting,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Connection {
    pub host: String,
    pub address: Option<SocketAddr>,
    pub via: Via,
    pub encrypted: bool,
    pub state: ConnectionState,
    pub down: u64,
    pub up: u64,
    pub loaded: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkedPart {
    pub at: u64,
    pub until: u64,
    pub by: Option<usize>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pace {
    pub down: u64,
    pub up: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpeedOverTime {
    pub step: Duration,
    pub down: Vec<u64>,
    pub up: Vec<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChecksumState {
    NotGiven,
    CheckedWhenFinished(Checksum),
    Matches(Checksum),
    Differs(Checksum),
}

#[derive(Clone, Debug, PartialEq)]
pub struct SharedFile {
    pub path: PathBuf,
    pub size: u64,
    pub done: u64,
    pub priority: Priority,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Peer {
    pub address: SocketAddr,
    pub program: String,
    pub part_held: f32,
    pub down: u64,
    pub up: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Swarm {
    pub known_people: u32,
    pub people_with_everything: u32,
    pub sent: u64,
    pub peers: Vec<Peer>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Details {
    pub source: Source,
    pub came_from: Option<Address>,
    pub path: PathBuf,
    pub size: Option<u64>,
    pub finished_parts: Vec<Range<u64>>,
    pub worked_parts: Vec<WorkedPart>,
    pub connections: Vec<Connection>,
    pub speed: SpeedOverTime,
    pub last_minute: Vec<Pace>,
    pub checksum: ChecksumState,
    pub limits: DownloadLimits,
    pub files: Arc<[SharedFile]>,
    pub swarm: Option<Swarm>,
}
