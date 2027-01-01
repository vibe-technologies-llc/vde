pub(crate) mod bencode;
pub(crate) mod metainfo;

use std::{path::PathBuf, sync::Arc};

use parking_lot::Mutex;
use smol::channel::Receiver;

use crate::{
    Clash, Found, Id, Leftover, Magnet, Priority, Reason, Setup, SharedFile, Source, Torrent,
    haul::{Facts, Outcome},
    http::{Client, Crew},
    list::Kept,
    progress::Progress,
    throttle::Throttle,
};

pub(crate) struct Share {
    pub(crate) id: Id,
    pub(crate) source: Source,
    pub(crate) folder: PathBuf,
    pub(crate) name: Option<String>,
    pub(crate) kept: Option<PathBuf>,
    pub(crate) clash: Clash,
    pub(crate) files: Vec<Priority>,
    pub(crate) progress: Arc<Progress>,
    pub(crate) facts: Arc<Mutex<Facts>>,
    pub(crate) down: [Arc<Throttle>; 2],
    pub(crate) up: [Arc<Throttle>; 2],
    pub(crate) people: u32,
    pub(crate) share_until: Option<f32>,
    pub(crate) stop: Receiver<()>,
}

pub(crate) struct Swarms;

impl Swarms {
    pub(crate) fn new(_crew: Crew, _client: Arc<Client>, _setup: &Setup) -> Arc<Self> {
        Arc::new(Self)
    }

    pub(crate) fn choose(&self, _id: Id, _files: &[Priority]) {}

    pub(crate) async fn inspect(&self, _magnet: Magnet) -> Result<Found, Reason> {
        Err(Reason::NobodyHasTheList)
    }

    pub(crate) async fn run(&self, _share: Share) -> Outcome {
        Outcome::Failed {
            reason: Reason::NobodyHasTheList,
            wait: None,
        }
    }
}

pub(crate) fn clean_up(_id: Id, _kept: &Kept, _leftover: Leftover) {}

pub(crate) fn found(torrent: Torrent, people: u32) -> Found {
    Found {
        name: torrent.0.name.clone(),
        size: Some(torrent.0.size),
        can_go_on: true,
        files: torrent.0.files.clone().into(),
        people,
        source: Source::Torrent(torrent),
    }
}

pub(crate) fn files_of(source: &Source, priorities: &[Priority]) -> Arc<[SharedFile]> {
    match source {
        Source::Torrent(torrent) => torrent
            .0
            .files
            .iter()
            .enumerate()
            .filter(|(_, file)| !file.is_padding)
            .map(|(place, file)| SharedFile {
                path: file.path.clone(),
                size: file.size,
                done: 0,
                priority: priorities.get(place).copied().unwrap_or_default(),
            })
            .collect(),
        Source::Link(_) | Source::Magnet(_) => Arc::default(),
    }
}
