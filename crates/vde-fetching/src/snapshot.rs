use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime},
};

use serde::{Deserialize, Serialize};

use crate::{DownloadLimits, Priority, Reason, Source, TorrentFile};

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
pub struct Id(pub(crate) u64);

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct Inquiry(pub(crate) u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Waiting {
    ForItsTurn,
    ForTheSchedule,
    ToTryAgain { at: SystemTime, attempt: u32 },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    Waiting(Waiting),
    Starting,
    Downloading,
    Checking {
        checked: u64,
    },
    Sharing,
    Paused,
    NeedsSignIn {
        host: String,
        realm: String,
        refused: bool,
    },
    NameTaken {
        path: PathBuf,
    },
    Finished {
        at: SystemTime,
    },
    Failed(Reason),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Download {
    pub id: Id,
    pub name: String,
    pub folder: Arc<Path>,
    pub state: State,
    pub size: Option<u64>,
    pub done: u64,
    pub down: u64,
    pub up: u64,
    pub time_left: Option<Duration>,
    pub added: SystemTime,
    pub is_torrent: bool,
    pub can_go_on: bool,
    pub limits: DownloadLimits,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    pub downloads: Vec<Arc<Download>>,
    pub down: u64,
    pub up: u64,
    pub revision: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub source: Source,
    pub name: String,
    pub size: Option<u64>,
    pub can_go_on: bool,
    pub files: Arc<[TorrentFile]>,
    pub priorities: Vec<Priority>,
    pub people: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Changed,
    Finished {
        id: Id,
        path: PathBuf,
    },
    Failed {
        id: Id,
        reason: Reason,
    },
    NeedsSignIn {
        id: Id,
        host: String,
        realm: String,
        refused: bool,
    },
    NameTaken {
        id: Id,
        path: PathBuf,
    },
    Inspected {
        inquiry: Inquiry,
        found: Result<Found, Reason>,
    },
    InspectionNeedsSignIn {
        inquiry: Inquiry,
        host: String,
        realm: String,
        refused: bool,
    },
}

impl State {
    pub const fn is_running(&self) -> bool {
        matches!(
            self,
            Self::Starting | Self::Downloading | Self::Checking { .. } | Self::Sharing
        )
    }

    pub const fn is_unfinished(&self) -> bool {
        !matches!(self, Self::Finished { .. } | Self::Sharing)
    }
}

impl Download {
    pub fn path(&self) -> PathBuf {
        self.folder.join(&self.name)
    }

    pub fn part_done(&self) -> Option<f32> {
        self.size.map(|size| {
            if size == 0 {
                1.0
            } else {
                self.done as f32 / size as f32
            }
        })
    }
}

impl Snapshot {
    pub fn get(&self, id: Id) -> Option<&Arc<Download>> {
        self.downloads.iter().find(|download| download.id == id)
    }
}
