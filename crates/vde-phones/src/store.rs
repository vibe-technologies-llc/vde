use std::{
    collections::BTreeMap,
    fs::{self, DirBuilder, File, OpenOptions},
    io::{self, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    process,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use vde_phones_client::{DeviceKey, TransferId};
use vde_tether::{Kept, Store};
use zeroize::Zeroizing;

pub const WEEK_SECS: u64 = 7 * 24 * 60 * 60;
const FOLDER_MODE: u32 = 0o700;
const FILE_MODE: u32 = 0o600;
const STATE_VERSION: u8 = 1;
const KEPT_FILE: &str = "kept";
const STATE_FILE: &str = "state.json";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeptStatus {
    Empty,
    Ready { has_known: bool },
    Damaged { aside: PathBuf },
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct DeviceMeta {
    #[serde(default)]
    pub nickname: Option<String>,
    #[serde(default)]
    pub sends_clipboard: bool,
    #[serde(default)]
    pub accepted_files: bool,
    #[serde(default)]
    pub steer_revoked: bool,
    #[serde(default)]
    pub media_defaults_applied: bool,
    #[serde(default)]
    pub last_used_secs: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct PendingLink {
    pub device: DeviceKey,
    pub address: String,
    pub created_at_secs: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct PendingTransfer {
    pub transfer: TransferId,
    pub device: DeviceKey,
    pub paths: Vec<PathBuf>,
    pub created_at_secs: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct LocalState {
    #[serde(default = "current_version")]
    pub version: u8,
    #[serde(default)]
    pub devices: BTreeMap<DeviceKey, DeviceMeta>,
    #[serde(default)]
    pub pending_links: Vec<PendingLink>,
    #[serde(default)]
    pub pending_transfers: Vec<PendingTransfer>,
}

const fn current_version() -> u8 {
    STATE_VERSION
}

impl Default for LocalState {
    fn default() -> Self {
        Self {
            version: STATE_VERSION,
            devices: BTreeMap::new(),
            pending_links: Vec::new(),
            pending_transfers: Vec::new(),
        }
    }
}

impl LocalState {
    pub fn prune_expired(&mut self, now_secs: u64) -> bool {
        let before = self.pending_links.len() + self.pending_transfers.len();

        self.pending_links
            .retain(|item| now_secs.saturating_sub(item.created_at_secs) <= WEEK_SECS);
        self.pending_transfers
            .retain(|item| now_secs.saturating_sub(item.created_at_secs) <= WEEK_SECS);

        self.pending_links.len() + self.pending_transfers.len() != before
    }

    pub fn forget_device(&mut self, device: DeviceKey) {
        self.devices.remove(&device);
        self.pending_links.retain(|item| item.device != device);
        self.pending_transfers.retain(|item| item.device != device);
    }
}

#[derive(Clone, Debug)]
pub struct KeptFile {
    path: PathBuf,
}

impl KeptFile {
    pub fn in_folder(folder: &Path) -> Self {
        Self {
            path: folder.join(KEPT_FILE),
        }
    }

    #[cfg(test)]
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Store for KeptFile {
    fn load(&self) -> io::Result<Option<Zeroizing<Vec<u8>>>> {
        match fs::read(&self.path) {
            Ok(bytes) => Ok(Some(Zeroizing::new(bytes))),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn save(&self, bytes: &[u8]) -> io::Result<()> {
        write_atomic(&self.path, bytes)
    }
}

pub fn ensure_private_folder(folder: &Path) -> io::Result<()> {
    DirBuilder::new()
        .recursive(true)
        .mode(FOLDER_MODE)
        .create(folder)?;
    fs::set_permissions(folder, fs::Permissions::from_mode(FOLDER_MODE))
}

pub fn inspect_kept(folder: &Path) -> io::Result<KeptStatus> {
    let path = folder.join(KEPT_FILE);

    let bytes = match fs::read(&path) {
        Ok(bytes) => Zeroizing::new(bytes),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(KeptStatus::Empty),
        Err(error) => return Err(error),
    };

    let _ = fs::set_permissions(&path, fs::Permissions::from_mode(FILE_MODE));

    match Kept::read(&bytes) {
        Ok(kept) => Ok(KeptStatus::Ready {
            has_known: !kept.others.is_empty(),
        }),

        Err(_) => {
            let aside = put_aside(&path)?;

            Ok(KeptStatus::Damaged { aside })
        }
    }
}

pub fn load_local_state(folder: &Path) -> io::Result<(LocalState, bool)> {
    let path = folder.join(STATE_FILE);

    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,

        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok((LocalState::default(), false));
        }

        Err(error) => return Err(error),
    };

    match serde_json::from_slice::<LocalState>(&bytes) {
        Ok(mut state) if state.version <= STATE_VERSION => {
            if state.prune_expired(now_secs()) {
                let _ = save_local_state(folder, &state);
            }

            Ok((state, false))
        }

        _ => {
            let _ = put_aside(&path)?;

            Ok((LocalState::default(), true))
        }
    }
}

pub fn save_local_state(folder: &Path, state: &LocalState) -> io::Result<()> {
    let bytes = serde_json::to_vec(state)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;

    write_atomic(&folder.join(STATE_FILE), &bytes)
}

pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    static NEXT: AtomicU64 = AtomicU64::new(0);

    let folder = path
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "path has no parent"))?;

    ensure_private_folder(folder)?;

    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("file");
    let sequence = NEXT.fetch_add(1, Ordering::Relaxed);
    let temp = folder.join(format!(".{name}.tmp.{}.{sequence}", process::id()));

    let write_result = (|| -> io::Result<()> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(FILE_MODE)
            .open(&temp)?;

        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(())
    })();

    if let Err(error) = write_result {
        let _ = fs::remove_file(&temp);

        return Err(error);
    }

    if let Err(error) = fs::rename(&temp, path) {
        let _ = fs::remove_file(&temp);

        return Err(error);
    }

    if let Ok(dir) = File::open(folder) {
        let _ = dir.sync_all();
    }

    Ok(())
}

pub fn put_aside(path: &Path) -> io::Result<PathBuf> {
    let folder = path
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "path has no parent"))?;
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("file");

    for index in 1..1000_u32 {
        let target = if index == 1 {
            folder.join(format!("{name}.damaged"))
        } else {
            folder.join(format!("{name}.damaged.{index}"))
        };

        if !target.exists() {
            fs::rename(path, &target)?;

            let _ = fs::set_permissions(&target, fs::Permissions::from_mode(FILE_MODE));

            return Ok(target);
        }
    }

    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "too many damaged backups",
    ))
}

pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

pub fn default_state_folder() -> Option<PathBuf> {
    std::env::var_os("XDG_STATE_HOME")
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::home_dir().map(|home| home.join(".local/state")))
        .map(|base| base.join("vde").join("phones"))
}

#[cfg(test)]
mod tests {
    use std::{
        env, fs,
        os::unix::fs::PermissionsExt,
        path::PathBuf,
        process,
        sync::atomic::{AtomicU64, Ordering},
    };

    use vde_tether::{Kept, Store};

    use super::{
        KeptFile, KeptStatus, LocalState, PendingLink, WEEK_SECS, ensure_private_folder,
        inspect_kept, load_local_state, save_local_state, write_atomic,
    };

    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            static COUNT: AtomicU64 = AtomicU64::new(0);

            let n = COUNT.fetch_add(1, Ordering::Relaxed);
            let folder =
                env::temp_dir().join(format!("vde-phones-store-{name}-{}-{n}", process::id()));

            let _ = fs::remove_dir_all(&folder);
            Self(folder)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn kept_file_has_private_rights_and_survives_an_interrupted_temp_write() {
        let scratch = Scratch::new("rights");

        ensure_private_folder(&scratch.0).unwrap();

        let kept = Kept::by_chance().unwrap();
        let bytes = kept.written();
        let store = KeptFile::in_folder(&scratch.0);

        store.save(&bytes).unwrap();

        let folder_mode = fs::metadata(&scratch.0).unwrap().permissions().mode() & 0o777;
        let file_mode = fs::metadata(store.path()).unwrap().permissions().mode() & 0o777;

        assert_eq!(folder_mode, 0o700);
        assert_eq!(file_mode, 0o600);

        let stray_temp = scratch.0.join(".kept.tmp.interrupted");

        fs::write(&stray_temp, b"half written garbage").unwrap();

        let loaded = store.load().unwrap().unwrap();

        assert_eq!(loaded.as_slice(), bytes.as_slice());
        assert_eq!(
            inspect_kept(&scratch.0).unwrap(),
            KeptStatus::Ready { has_known: false }
        );
    }

    #[test]
    fn damaged_kept_file_is_put_aside_and_reported_not_discarded() {
        let scratch = Scratch::new("damaged");

        ensure_private_folder(&scratch.0).unwrap();

        let store = KeptFile::in_folder(&scratch.0);

        write_atomic(store.path(), b"\x01broken-kept-payload").unwrap();

        let status = inspect_kept(&scratch.0).unwrap();

        let KeptStatus::Damaged { aside } = status else {
            panic!("expected damaged status, got {status:?}");
        };

        assert!(!store.path().exists());
        assert!(aside.exists());
        assert_eq!(fs::read(&aside).unwrap(), b"\x01broken-kept-payload");
        assert_eq!(
            fs::metadata(&aside).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }

    #[test]
    fn pending_words_older_than_a_week_are_pruned_and_fresh_ones_stay() {
        let scratch = Scratch::new("pending");
        let now = 2_000_000_000;
        let mut state = LocalState::default();
        let device = vde_phones_client::DeviceKey([7; 32]);

        state.pending_links.push(PendingLink {
            device,
            address: "https://old.example".to_owned(),
            created_at_secs: now - WEEK_SECS - 10,
        });
        state.pending_links.push(PendingLink {
            device,
            address: "https://fresh.example".to_owned(),
            created_at_secs: now - 60,
        });

        assert!(state.prune_expired(now));
        assert_eq!(state.pending_links.len(), 1);
        assert_eq!(state.pending_links[0].address, "https://fresh.example");

        save_local_state(&scratch.0, &state).unwrap();

        let (loaded, damaged) = load_local_state(&scratch.0).unwrap();

        assert!(!damaged);
        assert_eq!(loaded.pending_links.len(), 1);
    }
}
