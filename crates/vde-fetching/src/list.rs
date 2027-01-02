use std::{
    fs::{File, OpenOptions},
    path::{Path, PathBuf},
    time::SystemTime,
};

use rustix::fs::FlockOperation;
use serde::{Deserialize, Serialize};

use crate::{
    Address, CannotStart, Checksum, Clash, DownloadLimits, Link, Magnet, Priority, Reason, Source,
    Torrent, disk::write_whole, torrent::metainfo::InfoHash,
};

const MARK: &[u8; 8] = b"fetched3";
const BEFORE_WEB_SEEDS: &[u8; 8] = b"fetched2";
const BEFORE: &[u8; 8] = b"fetched1";

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub(crate) enum Stage {
    Waits,
    Paused,
    Finished { at: SystemTime, is_settled: bool },
    Failed(Reason),
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub(crate) struct Kept {
    pub(crate) id: u64,
    pub(crate) source: Source,
    pub(crate) folder: PathBuf,
    pub(crate) name: Option<String>,
    pub(crate) clash: Clash,
    pub(crate) checksum: Option<Checksum>,
    pub(crate) matches: Option<bool>,
    pub(crate) referrer: Option<String>,
    pub(crate) limits: DownloadLimits,
    pub(crate) files: Vec<Priority>,
    pub(crate) may_leave_encryption: bool,
    pub(crate) added: SystemTime,
    pub(crate) path: Option<PathBuf>,
    pub(crate) came_from: Option<Address>,
    pub(crate) size: Option<u64>,
    pub(crate) done: u64,
    pub(crate) sent: u64,
    pub(crate) can_go_on: bool,
    pub(crate) stage: Stage,
}

pub(crate) struct Store {
    path: PathBuf,
    _lock: File,
}

impl Store {
    pub(crate) fn open(folder: &Path) -> Result<(Self, Vec<Kept>), CannotStart> {
        let refused = |why| CannotStart::StateFolder {
            folder: folder.to_owned(),
            why,
        };

        std::fs::create_dir_all(folder).map_err(refused)?;

        let lock = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(folder.join("lock"))
            .map_err(refused)?;

        rustix::fs::flock(&lock, FlockOperation::NonBlockingLockExclusive).map_err(|_| {
            CannotStart::InUse {
                folder: folder.to_owned(),
            }
        })?;

        let path = folder.join("downloads");
        let kept = match std::fs::read(&path) {
            Ok(bytes) => read(&bytes).unwrap_or_else(|| {
                let _ = std::fs::rename(&path, folder.join("downloads.unreadable"));

                Vec::new()
            }),
            Err(why) if why.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(why) => return Err(refused(why)),
        };

        Ok((Self { path, _lock: lock }, kept))
    }

    pub(crate) fn path(&self) -> PathBuf {
        self.path.clone()
    }
}

pub(crate) fn write(path: &Path, kept: &[Kept]) {
    let mut bytes = MARK.to_vec();

    match postcard::to_stdvec(kept) {
        Ok(body) => {
            bytes.extend_from_slice(&crc32fast::hash(&body).to_le_bytes());
            bytes.extend_from_slice(&body);

            if let Err(trouble) = write_whole(path, &bytes) {
                tracing::error!("the list of downloads was not kept: {trouble}");
            }
        }

        Err(trouble) => tracing::error!("the list of downloads was not kept: {trouble}"),
    }
}

fn read(bytes: &[u8]) -> Option<Vec<Kept>> {
    if let Some(body) = verified(bytes, MARK) {
        return postcard::from_bytes(body).ok();
    }

    if let Some(body) = verified(bytes, BEFORE_WEB_SEEDS) {
        let before: Vec<BeforeWebSeedsKept> = postcard::from_bytes(body).ok()?;

        return Some(before.into_iter().map(Kept::from).collect());
    }

    let body = verified(bytes, BEFORE)?;
    let before: Vec<BeforeKept> = postcard::from_bytes(body).ok()?;

    Some(before.into_iter().map(Kept::from).collect())
}

fn verified<'a>(bytes: &'a [u8], mark: &[u8; 8]) -> Option<&'a [u8]> {
    let rest = bytes.strip_prefix(mark)?;
    let (sum, body) = rest.split_at_checked(4)?;

    (crc32fast::hash(body).to_le_bytes() == *sum).then_some(body)
}

#[derive(Deserialize, Serialize)]
struct BeforeMagnet {
    name: Option<String>,
    info_hash: InfoHash,
    trackers: Vec<String>,
    people: Vec<String>,
}

impl From<BeforeMagnet> for Magnet {
    fn from(before: BeforeMagnet) -> Self {
        Self {
            name: before.name,
            info_hash: before.info_hash,
            trackers: before.trackers,
            people: before.people,
            web_seeds: Vec::new(),
        }
    }
}

#[derive(Deserialize, Serialize)]
enum BeforeWebSeedsSource {
    Link(Link),
    Magnet(BeforeMagnet),
    Torrent(Torrent),
}

#[derive(Deserialize, Serialize)]
struct BeforeWebSeedsKept {
    id: u64,
    source: BeforeWebSeedsSource,
    folder: PathBuf,
    name: Option<String>,
    clash: Clash,
    checksum: Option<Checksum>,
    matches: Option<bool>,
    referrer: Option<String>,
    limits: DownloadLimits,
    files: Vec<Priority>,
    may_leave_encryption: bool,
    added: SystemTime,
    path: Option<PathBuf>,
    came_from: Option<Address>,
    size: Option<u64>,
    done: u64,
    sent: u64,
    can_go_on: bool,
    stage: Stage,
}

impl From<BeforeWebSeedsKept> for Kept {
    fn from(before: BeforeWebSeedsKept) -> Self {
        let source = match before.source {
            BeforeWebSeedsSource::Link(link) => Source::Link(link),
            BeforeWebSeedsSource::Magnet(magnet) => Source::Magnet(magnet.into()),
            BeforeWebSeedsSource::Torrent(torrent) => Source::Torrent(torrent),
        };

        Self {
            id: before.id,
            source,
            folder: before.folder,
            name: before.name,
            clash: before.clash,
            checksum: before.checksum,
            matches: before.matches,
            referrer: before.referrer,
            limits: before.limits,
            files: before.files,
            may_leave_encryption: before.may_leave_encryption,
            added: before.added,
            path: before.path,
            came_from: before.came_from,
            size: before.size,
            done: before.done,
            sent: before.sent,
            can_go_on: before.can_go_on,
            stage: before.stage,
        }
    }
}

#[derive(Deserialize, Serialize)]
struct BeforeLink {
    address: Address,
    mirrors: Vec<Address>,
    name: Option<String>,
    size: Option<u64>,
    checksum: Option<Checksum>,
}

#[derive(Deserialize, Serialize)]
enum BeforeSource {
    Link(BeforeLink),
    Magnet(BeforeMagnet),
    Torrent(Torrent),
}

#[derive(Deserialize, Serialize)]
struct BeforeKept {
    id: u64,
    source: BeforeSource,
    folder: PathBuf,
    name: Option<String>,
    clash: Clash,
    checksum: Option<Checksum>,
    matches: Option<bool>,
    referrer: Option<String>,
    limits: DownloadLimits,
    files: Vec<Priority>,
    may_leave_encryption: bool,
    added: SystemTime,
    path: Option<PathBuf>,
    came_from: Option<Address>,
    size: Option<u64>,
    done: u64,
    sent: u64,
    can_go_on: bool,
    stage: Stage,
}

impl From<BeforeKept> for Kept {
    fn from(before: BeforeKept) -> Self {
        let source = match before.source {
            BeforeSource::Link(link) => Source::Link(Link {
                address: link.address,
                mirrors: link.mirrors,
                name: link.name,
                size: link.size,
                checksum: link.checksum,
                pieces: None,
            }),
            BeforeSource::Magnet(magnet) => Source::Magnet(magnet.into()),
            BeforeSource::Torrent(torrent) => Source::Torrent(torrent),
        };

        Self {
            id: before.id,
            source,
            folder: before.folder,
            name: before.name,
            clash: before.clash,
            checksum: before.checksum,
            matches: before.matches,
            referrer: before.referrer,
            limits: before.limits,
            files: before.files,
            may_leave_encryption: before.may_leave_encryption,
            added: before.added,
            path: before.path,
            came_from: before.came_from,
            size: before.size,
            done: before.done,
            sent: before.sent,
            can_go_on: before.can_go_on,
            stage: before.stage,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_download_list_written_before_pieces_existed_still_loads() {
        let address = Address::read("https://a.example/atlas.iso").expect("an address");
        let mirror = Address::read("https://b.example/atlas.iso").expect("a mirror");
        let checksum = Checksum::read(&"a".repeat(64)).expect("a checksum");

        let old = vec![BeforeKept {
            id: 7,
            source: BeforeSource::Link(BeforeLink {
                address: address.clone(),
                mirrors: vec![mirror.clone()],
                name: Some("atlas.iso".to_owned()),
                size: Some(4096),
                checksum: Some(checksum.clone()),
            }),
            folder: PathBuf::from("/tmp/downloads"),
            name: Some("atlas.iso".to_owned()),
            clash: Clash::AddNumber,
            checksum: Some(checksum.clone()),
            matches: None,
            referrer: None,
            limits: DownloadLimits::default(),
            files: Vec::new(),
            may_leave_encryption: false,
            added: SystemTime::UNIX_EPOCH,
            path: Some(PathBuf::from("/tmp/downloads/atlas.iso")),
            came_from: Some(address.clone()),
            size: Some(4096),
            done: 1024,
            sent: 0,
            can_go_on: true,
            stage: Stage::Paused,
        }];
        let body = postcard::to_stdvec(&old).expect("encoded");
        let mut bytes = BEFORE.to_vec();

        bytes.extend_from_slice(&crc32fast::hash(&body).to_le_bytes());
        bytes.extend_from_slice(&body);

        let loaded = read(&bytes).expect("loaded");

        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].id, 7);
        assert_eq!(loaded[0].done, 1024);
        assert_eq!(loaded[0].stage, Stage::Paused);
        assert_eq!(
            loaded[0].source,
            Source::Link(Link {
                address,
                mirrors: vec![mirror],
                name: Some("atlas.iso".to_owned()),
                size: Some(4096),
                checksum: Some(checksum),
                pieces: None,
            })
        );
    }

    #[test]
    fn a_download_list_written_before_web_seeds_existed_still_loads() {
        let old = vec![BeforeWebSeedsKept {
            id: 9,
            source: BeforeWebSeedsSource::Magnet(BeforeMagnet {
                name: Some("Atlas".to_owned()),
                info_hash: [3; 20],
                trackers: vec!["http://t.example/announce".to_owned()],
                people: Vec::new(),
            }),
            folder: PathBuf::from("/tmp/downloads"),
            name: None,
            clash: Clash::AddNumber,
            checksum: None,
            matches: None,
            referrer: None,
            limits: DownloadLimits::default(),
            files: Vec::new(),
            may_leave_encryption: false,
            added: SystemTime::UNIX_EPOCH,
            path: None,
            came_from: None,
            size: None,
            done: 0,
            sent: 0,
            can_go_on: false,
            stage: Stage::Paused,
        }];
        let body = postcard::to_stdvec(&old).expect("encoded");
        let mut bytes = BEFORE_WEB_SEEDS.to_vec();

        bytes.extend_from_slice(&crc32fast::hash(&body).to_le_bytes());
        bytes.extend_from_slice(&body);

        let loaded = read(&bytes).expect("loaded");

        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].id, 9);
        assert_eq!(
            loaded[0].source,
            Source::Magnet(Magnet {
                name: Some("Atlas".to_owned()),
                info_hash: [3; 20],
                trackers: vec!["http://t.example/announce".to_owned()],
                people: Vec::new(),
                web_seeds: Vec::new(),
            })
        );
    }
}
