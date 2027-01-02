#![allow(dead_code)]

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
};

use rustix::{
    fs::{AtFlags, CWD, Timespec, Timestamps, utimensat},
    io::Errno,
};
use vde_core::Secret;
use vde_keeping::{
    BackupOptions, CheckOptions, CheckReport, ContentCheck, Error, Exclusions, KdfParams,
    MemoryStore, ObjectInfo, ObjectPath, RecoveryKey, Repository, Result, Store,
};

pub const PASSWORD: &str = "correct-horse-battery-staple";

pub struct Scratch(PathBuf);

impl Scratch {
    pub fn new(name: &str) -> Self {
        let scratch = Self(
            PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
                .join("keeping")
                .join(name),
        );

        scratch.clears();
        fs::create_dir_all(scratch.0.join("src")).unwrap();
        scratch
    }

    pub fn at(&self, path: &str) -> PathBuf {
        self.0.join(path)
    }

    pub fn src(&self) -> PathBuf {
        self.at("src")
    }

    fn clears(&self) {
        opens_every_folder(&self.0);

        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        self.clears();
    }
}

fn opens_every_folder(folder: &Path) {
    use std::os::unix::fs::PermissionsExt;

    if !folder.symlink_metadata().is_ok_and(|about| about.is_dir()) {
        return;
    }

    let _ = fs::set_permissions(folder, fs::Permissions::from_mode(0o700));

    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        opens_every_folder(&entry.path());
    }
}

pub fn all() -> BackupOptions {
    BackupOptions {
        exclusions: Exclusions::none(),
        use_btrfs_snapshot: false,
        threads: 2,
        ..BackupOptions::default()
    }
}

pub fn whole() -> CheckOptions {
    CheckOptions {
        content: ContentCheck::All,
        ..CheckOptions::default()
    }
}

pub fn noise(seed: u64, length: usize) -> Vec<u8> {
    let mut state = seed.wrapping_mul(2) | 1;

    (0..length)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 24) as u8
        })
        .collect()
}

pub fn made<S: Store>(store: S) -> (Repository<S>, RecoveryKey) {
    Repository::init_with_kdf(store, &Secret::of(PASSWORD), KdfParams::LEAST).unwrap()
}

pub fn in_memory() -> (Repository<MemoryStore>, MemoryStore) {
    let store = MemoryStore::new();

    (made(store.clone()).0, store)
}

pub fn bytes(store: &impl Store, path: &ObjectPath) -> Vec<u8> {
    store.get_range(path, 0, usize::MAX).unwrap()
}

pub fn first(store: &impl Store, folder: &str) -> ObjectPath {
    store.list(folder).unwrap()[0].path.clone()
}

pub fn spoils(store: &MemoryStore, path: &ObjectPath, at: usize) {
    let mut spoilt = bytes(store, path);

    spoilt[at] ^= 1;
    store.replace(path, spoilt);
}

pub fn is_whole<S: Store>(repository: &Repository<S>) -> CheckReport {
    let report = repository.check(&whole()).unwrap();

    assert!(report.is_ok(), "{report:?}");
    report
}

pub fn cut_off(path: &str) -> Error {
    Error::StoreIo {
        path: path.into(),
        source: io::Error::new(io::ErrorKind::Interrupted, "cut off"),
    }
}

pub fn failing(errno: Errno) -> Error {
    Error::StoreIo {
        path: "store".into(),
        source: errno.into(),
    }
}

pub fn sets_times(path: &Path, accessed: (i64, i64), modified: (i64, i64)) {
    let spec = |(tv_sec, tv_nsec)| Timespec { tv_sec, tv_nsec };

    utimensat(
        CWD,
        path,
        &Timestamps {
            last_access: spec(accessed),
            last_modification: spec(modified),
        },
        AtFlags::SYMLINK_NOFOLLOW,
    )
    .unwrap();
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asked {
    Put,
    Get,
    List,
    Delete,
}

type Hook = Arc<dyn Fn(Asked, &str) -> Result<()> + Send + Sync>;

#[derive(Clone)]
pub struct Watched {
    pub inner: MemoryStore,
    hook: Hook,
}

impl Watched {
    pub fn new(
        inner: MemoryStore,
        hook: impl Fn(Asked, &str) -> Result<()> + Send + Sync + 'static,
    ) -> Self {
        Self {
            inner,
            hook: Arc::new(hook),
        }
    }
}

impl Store for Watched {
    fn put(&self, path: &ObjectPath, data: &[u8]) -> Result<()> {
        (self.hook)(Asked::Put, path.as_str())?;
        self.inner.put(path, data)
    }

    fn get_range(&self, path: &ObjectPath, offset: u64, len: usize) -> Result<Vec<u8>> {
        (self.hook)(Asked::Get, path.as_str())?;
        self.inner.get_range(path, offset, len)
    }

    fn list(&self, prefix: &str) -> Result<Vec<ObjectInfo>> {
        (self.hook)(Asked::List, prefix)?;
        self.inner.list(prefix)
    }

    fn delete(&self, path: &ObjectPath) -> Result<()> {
        (self.hook)(Asked::Delete, path.as_str())?;
        self.inner.delete(path)
    }
}
