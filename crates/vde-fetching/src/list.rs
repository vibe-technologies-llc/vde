use std::{
    fs::{File, OpenOptions},
    path::{Path, PathBuf},
    time::SystemTime,
};

use rustix::fs::FlockOperation;
use serde::{Deserialize, Serialize};

use crate::{
    Address, CannotStart, Checksum, Clash, DownloadLimits, Priority, Reason, Source,
    disk::write_whole,
};

const MARK: &[u8; 8] = b"fetched1";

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
    let rest = bytes.strip_prefix(MARK)?;
    let (sum, body) = rest.split_at_checked(4)?;

    (crc32fast::hash(body).to_le_bytes() == *sum)
        .then(|| postcard::from_bytes(body).ok())
        .flatten()
}
