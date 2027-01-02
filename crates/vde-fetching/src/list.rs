use std::{
    fs::{File, OpenOptions},
    path::{Path, PathBuf},
    time::SystemTime,
};

use rustix::fs::FlockOperation;
use serde::{Deserialize, Serialize};

use crate::{
    Address, CannotStart, Checksum, Clash, DownloadLimits, Link, Magnet, Pieces, Priority, Reason,
    Source, Torrent,
    disk::write_whole,
    torrent::metainfo::{Identity, InfoHash},
};

const MARK: &[u8; 8] = b"fetched6";
const BEFORE_PROTOCOLS: &[u8; 8] = b"fetched5";
const BEFORE_SELECT_ONLY: &[u8; 8] = b"fetched4";
const BEFORE_SECOND_NAMES: &[u8; 8] = b"fetched3";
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

    if let Some(body) = verified(bytes, BEFORE_PROTOCOLS) {
        return read_before::<BeforeProtocolsSource>(body);
    }

    if let Some(body) = verified(bytes, BEFORE_SELECT_ONLY) {
        return read_before::<BeforeSelectOnlySource>(body);
    }

    if let Some(body) = verified(bytes, BEFORE_SECOND_NAMES) {
        return read_before::<BeforeSecondNamesSource>(body);
    }

    if let Some(body) = verified(bytes, BEFORE_WEB_SEEDS) {
        return read_before::<BeforeWebSeedsSource>(body);
    }

    read_before::<BeforeSource>(verified(bytes, BEFORE)?)
}

fn read_before<'a, S: Deserialize<'a> + Into<Source>>(body: &'a [u8]) -> Option<Vec<Kept>> {
    let before: Vec<KeptBefore<S>> = postcard::from_bytes(body).ok()?;

    Some(before.into_iter().map(Kept::from).collect())
}

fn verified<'a>(bytes: &'a [u8], mark: &[u8; 8]) -> Option<&'a [u8]> {
    let rest = bytes.strip_prefix(mark)?;
    let (sum, body) = rest.split_at_checked(4)?;

    (crc32fast::hash(body).to_le_bytes() == *sum).then_some(body)
}

#[derive(Deserialize, Serialize)]
struct BeforeProtocolsAddress {
    secure: bool,
    host: String,
    port: u16,
    path: String,
}

impl From<BeforeProtocolsAddress> for Address {
    fn from(before: BeforeProtocolsAddress) -> Self {
        Self::from_http_parts(before.secure, before.host, before.port, before.path)
    }
}

#[derive(Deserialize, Serialize)]
struct BeforeProtocolsLink {
    address: BeforeProtocolsAddress,
    mirrors: Vec<BeforeProtocolsAddress>,
    name: Option<String>,
    size: Option<u64>,
    checksum: Option<Checksum>,
    pieces: Option<Pieces>,
}

impl From<BeforeProtocolsLink> for Link {
    fn from(before: BeforeProtocolsLink) -> Self {
        Self {
            address: before.address.into(),
            mirrors: before.mirrors.into_iter().map(Address::from).collect(),
            name: before.name,
            size: before.size,
            checksum: before.checksum,
            pieces: before.pieces,
        }
    }
}

#[derive(Deserialize, Serialize)]
enum BeforeProtocolsSource {
    Link(BeforeProtocolsLink),
    Magnet(Magnet),
    Torrent(Torrent),
}

impl From<BeforeProtocolsSource> for Source {
    fn from(before: BeforeProtocolsSource) -> Self {
        match before {
            BeforeProtocolsSource::Link(link) => Self::Link(link.into()),
            BeforeProtocolsSource::Magnet(magnet) => Self::Magnet(magnet),
            BeforeProtocolsSource::Torrent(torrent) => Self::Torrent(torrent),
        }
    }
}

#[derive(Deserialize, Serialize)]
struct KeptBefore<S> {
    id: u64,
    source: S,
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
    came_from: Option<BeforeProtocolsAddress>,
    size: Option<u64>,
    done: u64,
    sent: u64,
    can_go_on: bool,
    stage: Stage,
}

impl<S: Into<Source>> From<KeptBefore<S>> for Kept {
    fn from(before: KeptBefore<S>) -> Self {
        Self {
            id: before.id,
            source: before.source.into(),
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
            came_from: before.came_from.map(Address::from),
            size: before.size,
            done: before.done,
            sent: before.sent,
            can_go_on: before.can_go_on,
            stage: before.stage,
        }
    }
}

#[derive(Deserialize, Serialize)]
struct BeforeSelectOnlyMagnet {
    name: Option<String>,
    identity: Identity,
    trackers: Vec<String>,
    people: Vec<String>,
    web_seeds: Vec<String>,
}

#[derive(Deserialize, Serialize)]
enum BeforeSelectOnlySource {
    Link(BeforeProtocolsLink),
    Magnet(BeforeSelectOnlyMagnet),
    Torrent(Torrent),
}

#[derive(Deserialize, Serialize)]
struct BeforeSecondNamesMagnet {
    name: Option<String>,
    info_hash: InfoHash,
    trackers: Vec<String>,
    people: Vec<String>,
    web_seeds: Vec<String>,
}

#[derive(Deserialize, Serialize)]
enum BeforeSecondNamesSource {
    Link(BeforeProtocolsLink),
    Magnet(BeforeSecondNamesMagnet),
    Torrent(Torrent),
}

#[derive(Deserialize, Serialize)]
struct BeforeMagnet {
    name: Option<String>,
    info_hash: InfoHash,
    trackers: Vec<String>,
    people: Vec<String>,
}

#[derive(Deserialize, Serialize)]
enum BeforeWebSeedsSource {
    Link(BeforeProtocolsLink),
    Magnet(BeforeMagnet),
    Torrent(Torrent),
}

#[derive(Deserialize, Serialize)]
struct BeforeLink {
    address: BeforeProtocolsAddress,
    mirrors: Vec<BeforeProtocolsAddress>,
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

impl From<BeforeSelectOnlyMagnet> for Magnet {
    fn from(before: BeforeSelectOnlyMagnet) -> Self {
        Self {
            name: before.name,
            identity: before.identity,
            trackers: before.trackers,
            people: before.people,
            web_seeds: before.web_seeds,
            select_only: Vec::new(),
        }
    }
}

impl From<BeforeSecondNamesMagnet> for Magnet {
    fn from(before: BeforeSecondNamesMagnet) -> Self {
        Self {
            name: before.name,
            identity: Identity::First(before.info_hash),
            trackers: before.trackers,
            people: before.people,
            web_seeds: before.web_seeds,
            select_only: Vec::new(),
        }
    }
}

impl From<BeforeMagnet> for Magnet {
    fn from(before: BeforeMagnet) -> Self {
        Self {
            name: before.name,
            identity: Identity::First(before.info_hash),
            trackers: before.trackers,
            people: before.people,
            web_seeds: Vec::new(),
            select_only: Vec::new(),
        }
    }
}

impl From<BeforeLink> for Link {
    fn from(before: BeforeLink) -> Self {
        Self {
            address: before.address.into(),
            mirrors: before.mirrors.into_iter().map(Address::from).collect(),
            name: before.name,
            size: before.size,
            checksum: before.checksum,
            pieces: None,
        }
    }
}

impl From<BeforeSelectOnlySource> for Source {
    fn from(before: BeforeSelectOnlySource) -> Self {
        match before {
            BeforeSelectOnlySource::Link(link) => Self::Link(link.into()),
            BeforeSelectOnlySource::Magnet(magnet) => Self::Magnet(magnet.into()),
            BeforeSelectOnlySource::Torrent(torrent) => Self::Torrent(torrent),
        }
    }
}

impl From<BeforeSecondNamesSource> for Source {
    fn from(before: BeforeSecondNamesSource) -> Self {
        match before {
            BeforeSecondNamesSource::Link(link) => Self::Link(link.into()),
            BeforeSecondNamesSource::Magnet(magnet) => Self::Magnet(magnet.into()),
            BeforeSecondNamesSource::Torrent(torrent) => Self::Torrent(torrent),
        }
    }
}

impl From<BeforeWebSeedsSource> for Source {
    fn from(before: BeforeWebSeedsSource) -> Self {
        match before {
            BeforeWebSeedsSource::Link(link) => Self::Link(link.into()),
            BeforeWebSeedsSource::Magnet(magnet) => Self::Magnet(magnet.into()),
            BeforeWebSeedsSource::Torrent(torrent) => Self::Torrent(torrent),
        }
    }
}

impl From<BeforeSource> for Source {
    fn from(before: BeforeSource) -> Self {
        match before {
            BeforeSource::Link(link) => Self::Link(link.into()),
            BeforeSource::Magnet(magnet) => Self::Magnet(magnet.into()),
            BeforeSource::Torrent(torrent) => Self::Torrent(torrent),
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
        let old_address = BeforeProtocolsAddress {
            secure: true,
            host: "a.example".to_owned(),
            port: 443,
            path: "/atlas.iso".to_owned(),
        };
        let old_mirror = BeforeProtocolsAddress {
            secure: true,
            host: "b.example".to_owned(),
            port: 443,
            path: "/atlas.iso".to_owned(),
        };

        let old = vec![KeptBefore {
            id: 7,
            source: BeforeSource::Link(BeforeLink {
                address: old_address,
                mirrors: vec![old_mirror],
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
            came_from: Some(BeforeProtocolsAddress {
                secure: true,
                host: "a.example".to_owned(),
                port: 443,
                path: "/atlas.iso".to_owned(),
            }),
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
        let old = vec![KeptBefore {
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
                identity: Identity::First([3; 20]),
                trackers: vec!["http://t.example/announce".to_owned()],
                people: Vec::new(),
                web_seeds: Vec::new(),
                select_only: Vec::new(),
            })
        );
    }

    #[test]
    fn a_download_list_written_before_second_names_existed_still_loads_whole() {
        let loaded = read(include_bytes!("../tests/lists/fetched3")).expect("loaded");
        let links: Vec<String> = loaded.iter().map(|kept| kept.source.to_string()).collect();

        assert_eq!(
            loaded.iter().map(|kept| kept.id).collect::<Vec<_>>(),
            [1, 2, 3, 4]
        );
        assert!(loaded.iter().all(|kept| kept.done == 131_072
            && kept.sent == 9
            && kept.files == [Priority::Usual]
            && kept.stage == Stage::Paused));
        assert_eq!(
            links[..2],
            [
                "https://a.example/atlas.iso",
                "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567&dn=Atlas\
                 &tr=http%3A%2F%2Ft.example%2Fannounce&ws=http%3A%2F%2Fw.example%2F",
            ]
        );
        assert!(links[2].starts_with(
            "magnet:?xt=urn:btih:6c68c1bcc24c65b6fef4724d8234b67e0e9ac6a4\
             &xt=urn:btmh:1220108ac2c3718ce722e6896edc56c4afa98f1d711ecaace7aad74fca418ebd03de&"
        ));
        assert!(links[3].starts_with("magnet:?xt=urn:btih:"));
        assert!(!links[3].contains("btmh"));
    }

    #[test]
    fn a_download_list_keeps_torrents_and_magnets_of_version_two() {
        let mut kept = read(include_bytes!("../tests/lists/fetched3")).expect("loaded");
        let torrent = Source::torrent(include_bytes!("../tests/torrents/v2_only.torrent"))
            .expect("a torrent");
        let magnet = Source::read(&torrent.to_string()).expect("a magnet");
        let path = std::env::temp_dir().join(format!("fetching-list-{}", std::process::id()));

        kept[0].source = torrent;
        kept[1].source = magnet;
        write(&path, &kept);

        let loaded = read(&std::fs::read(&path).expect("written")).expect("loaded");

        assert_eq!(loaded, kept);

        std::fs::remove_file(path).expect("removed");
    }

    #[test]
    fn a_download_list_written_before_select_only_existed_still_loads() {
        let old = vec![KeptBefore {
            id: 12,
            source: BeforeSelectOnlySource::Magnet(BeforeSelectOnlyMagnet {
                name: Some("Atlas".to_owned()),
                identity: Identity::Second([4; 32]),
                trackers: vec!["http://t.example/announce".to_owned()],
                people: Vec::new(),
                web_seeds: vec!["http://w.example/".to_owned()],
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
        let mut bytes = BEFORE_SELECT_ONLY.to_vec();

        bytes.extend_from_slice(&crc32fast::hash(&body).to_le_bytes());
        bytes.extend_from_slice(&body);

        let loaded = read(&bytes).expect("loaded");

        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].id, 12);
        assert_eq!(
            loaded[0].source,
            Source::Magnet(Magnet {
                name: Some("Atlas".to_owned()),
                identity: Identity::Second([4; 32]),
                trackers: vec!["http://t.example/announce".to_owned()],
                people: Vec::new(),
                web_seeds: vec!["http://w.example/".to_owned()],
                select_only: Vec::new(),
            })
        );
    }

    #[test]
    fn a_download_list_written_before_ftp_and_sftp_existed_still_loads() {
        let old = vec![KeptBefore {
            id: 15,
            source: BeforeProtocolsSource::Link(BeforeProtocolsLink {
                address: BeforeProtocolsAddress {
                    secure: true,
                    host: "a.example".to_owned(),
                    port: 443,
                    path: "/atlas.iso".to_owned(),
                },
                mirrors: vec![BeforeProtocolsAddress {
                    secure: false,
                    host: "b.example".to_owned(),
                    port: 8080,
                    path: "/atlas.iso".to_owned(),
                }],
                name: Some("atlas.iso".to_owned()),
                size: Some(8192),
                checksum: None,
                pieces: None,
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
            came_from: Some(BeforeProtocolsAddress {
                secure: true,
                host: "a.example".to_owned(),
                port: 443,
                path: "/atlas.iso".to_owned(),
            }),
            size: Some(8192),
            done: 0,
            sent: 0,
            can_go_on: true,
            stage: Stage::Paused,
        }];
        let body = postcard::to_stdvec(&old).expect("encoded");
        let mut bytes = BEFORE_PROTOCOLS.to_vec();

        bytes.extend_from_slice(&crc32fast::hash(&body).to_le_bytes());
        bytes.extend_from_slice(&body);

        let loaded = read(&bytes).expect("loaded");

        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].id, 15);
        assert_eq!(loaded[0].source.to_string(), "https://a.example/atlas.iso");
        assert_eq!(
            loaded[0].came_from.as_ref().map(ToString::to_string),
            Some("https://a.example/atlas.iso".to_owned())
        );

        let mut next = loaded;
        let ftp = Source::read("ftp://ada:secret@files.example/pub/a.iso").expect("ftp");
        let sftp = Source::read("sftp://ada@box.example/srv/a.iso").expect("sftp");
        let path = std::env::temp_dir().join(format!("fetching-list-proto-{}", std::process::id()));

        next[0].source = ftp;
        next.push(Kept {
            id: 16,
            source: sftp,
            ..next[0].clone()
        });
        write(&path, &next);

        let raw = std::fs::read(&path).expect("written");

        assert!(!raw.windows(6).any(|window| window == b"secret"));

        let reloaded = read(&raw).expect("reloaded");

        assert_eq!(reloaded, next);

        std::fs::remove_file(path).expect("removed");
    }

    #[test]
    fn a_download_list_keeps_magnet_select_only_ranges() {
        let mut kept = read(include_bytes!("../tests/lists/fetched3")).expect("loaded");
        let magnet =
            Source::read("magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567&so=0,2,4-6")
                .expect("a magnet");
        let path = std::env::temp_dir().join(format!("fetching-list-so-{}", std::process::id()));

        kept[0].source = magnet;
        write(&path, &kept);

        let loaded = read(&std::fs::read(&path).expect("written")).expect("loaded");

        assert_eq!(loaded, kept);

        std::fs::remove_file(path).expect("removed");
    }
}
