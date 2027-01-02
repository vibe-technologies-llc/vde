use std::{
    collections::HashSet,
    fmt,
    fs::File,
    io::{self, Read, Seek, SeekFrom, Write},
    os::{
        fd::{AsFd, OwnedFd},
        unix::ffi::OsStrExt,
    },
    path::{Path, PathBuf},
    sync::Arc,
};

use parking_lot::Mutex;
use rustix::{
    fs::{
        AtFlags, CWD, Dir, FileType, Mode, OFlags, RenameFlags, Stat, fstat, linkat, mkdirat,
        openat, renameat, renameat_with, statat, syncfs, unlinkat,
    },
    io::Errno,
};

use crate::{
    error::{Error, Result},
    ids::{ClaimId, IndexId, PackId, RetireId, SlotId, SnapshotId, encode_hex},
    keys::random,
};

const UNFINISHED: &str = ".tmp.";

#[derive(Clone, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub struct ObjectPath(String);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObjectInfo {
    pub path: ObjectPath,
    pub size: u64,
}

pub trait Store: Send + Sync {
    fn put(&self, path: &ObjectPath, data: &[u8]) -> Result<()>;

    fn get_range(&self, path: &ObjectPath, offset: u64, len: usize) -> Result<Vec<u8>>;

    fn list(&self, prefix: &str) -> Result<Vec<ObjectInfo>>;

    fn delete(&self, path: &ObjectPath) -> Result<()>;

    fn clear_unfinished(&self) -> Result<usize> {
        Ok(0)
    }

    fn get_at_most(&self, path: &ObjectPath, limit: usize) -> Result<Vec<u8>> {
        let bytes = self.get_range(path, 0, limit + 1)?;

        if bytes.len() > limit {
            return Err(Error::ObjectTooLarge {
                path: path.to_string(),
                limit: limit as u64,
            });
        }

        Ok(bytes)
    }

    fn holds(&self, path: &ObjectPath) -> Result<bool> {
        match self.get_range(path, 0, 1) {
            Ok(_) => Ok(true),
            Err(Error::ObjectNotFound { .. }) => Ok(false),
            Err(error) => Err(error),
        }
    }
}

#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiskStep {
    CreateDir,
    SyncDir,
    CreateTemp,
    WriteTemp,
    SyncTemp,
    Rename,
    SyncNamed,
    Unlink,
}

type DiskHook = Arc<dyn Fn(DiskStep, &Path) -> io::Result<()> + Send + Sync>;

#[derive(Clone)]
pub struct LocalStore {
    root: PathBuf,
    device: u64,
    lasting: Arc<Mutex<HashSet<String>>>,
    hook: Option<DiskHook>,
}

struct Placed {
    root: OwnedFd,
    parent: OwnedFd,
    name: String,
}

impl ObjectPath {
    pub fn parse(raw: impl Into<String>) -> Result<Self> {
        let path = raw.into();
        let is_a_part = |part: &str| {
            !part.is_empty() && !part.starts_with('.') && part.bytes().all(is_safe_path_byte)
        };

        if path.split('/').all(is_a_part) {
            Ok(Self(path))
        } else {
            Err(Error::InvalidObjectPath { path })
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub(crate) fn config() -> Self {
        Self("config".to_owned())
    }

    pub(crate) fn key_slot(id: SlotId) -> Self {
        Self(format!("keys/{id}.key"))
    }

    pub(crate) fn pack(id: PackId) -> Self {
        Self(format!("packs/{}/{id}", encode_hex(&id.as_bytes()[..1])))
    }

    pub(crate) fn index(id: IndexId) -> Self {
        Self(format!("indexes/{id}"))
    }

    pub(crate) fn snapshot(id: SnapshotId) -> Self {
        Self(format!("snapshots/{id}"))
    }

    pub(crate) fn claim(id: ClaimId) -> Self {
        Self(format!("claims/{id}"))
    }

    pub(crate) fn retirement(id: RetireId) -> Self {
        Self(format!("retiring/{id}"))
    }

    pub(crate) fn holds_nothing_when_empty(&self) -> bool {
        ["packs/", "indexes/", "claims/", "retiring/"]
            .iter()
            .any(|folder| self.0.starts_with(folder))
    }

    pub(crate) fn as_a_pack(&self) -> Option<PackId> {
        let id = self.0.rsplit('/').next().and_then(PackId::from_hex)?;

        (Self::pack(id) == *self).then_some(id)
    }

    pub(crate) fn as_a_key_slot(&self) -> Option<SlotId> {
        SlotId::from_hex(self.0.strip_prefix("keys/")?.strip_suffix(".key")?)
    }
}

impl fmt::Display for ObjectPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

const fn is_safe_path_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.')
}

impl<S: Store + ?Sized> Store for Arc<S> {
    fn put(&self, path: &ObjectPath, data: &[u8]) -> Result<()> {
        (**self).put(path, data)
    }

    fn get_range(&self, path: &ObjectPath, offset: u64, len: usize) -> Result<Vec<u8>> {
        (**self).get_range(path, offset, len)
    }

    fn list(&self, prefix: &str) -> Result<Vec<ObjectInfo>> {
        (**self).list(prefix)
    }

    fn delete(&self, path: &ObjectPath) -> Result<()> {
        (**self).delete(path)
    }

    fn clear_unfinished(&self) -> Result<usize> {
        (**self).clear_unfinished()
    }
}

impl fmt::Debug for LocalStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LocalStore")
            .field("root", &self.root)
            .finish()
    }
}

impl LocalStore {
    pub fn create(root: impl Into<PathBuf>) -> Result<Self> {
        let root = root.into();
        let mut missing: Vec<&Path> = root
            .ancestors()
            .filter(|folder| !folder.as_os_str().is_empty())
            .take_while(|folder| !folder.exists())
            .collect();

        while let Some(folder) = missing.pop() {
            let above = match folder.parent() {
                Some(above) if !above.as_os_str().is_empty() => above,
                _ => Path::new("."),
            };

            match mkdirat(CWD, folder, Mode::RWXU) {
                Ok(()) | Err(Errno::EXIST) => {}
                Err(errno) => return Err(Error::store_io(folder, errno)),
            }

            sync(&folder_at(folder)?, above)?;
            sync(&folder_at(above)?, above)?;
        }

        Self::open(root)
    }

    pub fn open(root: impl Into<PathBuf>) -> Result<Self> {
        let root = root.into();
        let folder = folder_at(&root)?;

        let device = stat_of(&folder, &root)?.st_dev;

        Ok(Self {
            root,
            device,
            lasting: Arc::default(),
            hook: None,
        })
    }

    #[doc(hidden)]
    pub fn with_hook(mut self, hook: DiskHook) -> Self {
        self.hook = Some(hook);
        self
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn steps(&self, step: DiskStep, path: &str) -> Result<()> {
        let Some(hook) = &self.hook else {
            return Ok(());
        };

        hook(step, Path::new(path)).map_err(|source| self.failed(path, source))
    }

    fn failed(&self, path: &str, source: impl Into<io::Error>) -> Error {
        Error::store_io(self.root.join(path), source)
    }

    fn folder(&self) -> Result<OwnedFd> {
        let folder = folder_at(&self.root)?;

        if stat_of(&folder, &self.root)?.st_dev != self.device {
            return Err(Error::StoreMoved {
                path: self.root.clone(),
            });
        }

        Ok(folder)
    }

    fn placed(&self, path: &ObjectPath) -> Result<Option<Placed>> {
        let root = self.folder()?;
        let (folder, name) = path.0.rsplit_once('/').unwrap_or((".", &path.0));

        match openat(&root, folder, FOLDER, Mode::empty()) {
            Ok(parent) => Ok(Some(Placed {
                root,
                parent,
                name: name.to_owned(),
            })),
            Err(Errno::NOENT) => Ok(None),
            Err(errno) => Err(self.failed(folder, errno)),
        }
    }

    fn made_to_last(&self, path: &ObjectPath) -> Result<()> {
        let Some((folders, _)) = path.0.rsplit_once('/') else {
            return Ok(());
        };

        if self.lasting.lock().contains(folders) {
            return Ok(());
        }

        let root = self.folder()?;
        let ends = folders
            .match_indices('/')
            .map(|(at, _)| at)
            .chain([folders.len()]);

        for end in ends {
            let folder = &folders[..end];
            let above = folder.rsplit_once('/').map_or(".", |(above, _)| above);

            self.steps(DiskStep::CreateDir, folder)?;

            match mkdirat(&root, folder, Mode::RWXU) {
                Ok(()) | Err(Errno::EXIST) => {}
                Err(errno) => return Err(self.failed(folder, errno)),
            }

            self.syncs(&root, folder)?;
            self.syncs(&root, above)?;
        }

        self.lasting.lock().insert(folders.to_owned());
        Ok(())
    }

    fn syncs(&self, root: &OwnedFd, folder: &str) -> Result<()> {
        let opened = openat(root, folder, FOLDER, Mode::empty())
            .map_err(|errno| self.failed(folder, errno))?;

        self.steps(DiskStep::SyncDir, folder)?;
        sync(&opened, &self.root.join(folder))
    }

    fn written(
        &self,
        placed: &Placed,
        folder: &str,
        unfinished: &str,
        data: &[u8],
    ) -> Result<File> {
        let path = format!("{folder}/{unfinished}");

        self.steps(DiskStep::CreateTemp, &path)?;

        let mut file = openat(
            &placed.parent,
            unfinished,
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::RUSR | Mode::WUSR,
        )
        .map(File::from)
        .map_err(|errno| self.failed(&path, errno))?;

        self.steps(DiskStep::WriteTemp, &path)?;
        file.write_all(data)
            .map_err(|source| self.failed(&path, source))?;
        self.steps(DiskStep::SyncTemp, &path)?;
        file.sync_all()
            .map_err(|source| self.failed(&path, source))?;
        Ok(file)
    }

    fn named(&self, placed: &Placed, unfinished: &str, path: &ObjectPath) -> Result<()> {
        self.steps(DiskStep::Rename, &path.0)?;

        match moved_where_nothing_is(&placed.parent, unfinished, &placed.name) {
            Ok(()) => Ok(()),
            Err(Errno::EXIST) => Err(Error::ObjectExists {
                path: path.to_string(),
            }),
            Err(errno) => Err(self.failed(&path.0, errno)),
        }
    }

    fn walks(
        &self,
        folder: &OwnedFd,
        path: &str,
        found: &mut impl FnMut(&OwnedFd, &str, &str, &Stat),
    ) -> Result<()> {
        for entry in Dir::read_from(folder).map_err(|errno| self.failed(path, errno))? {
            let entry = entry.map_err(|errno| self.failed(path, errno))?;
            let Ok(name) = entry.file_name().to_str() else {
                continue;
            };

            if name == "." || name == ".." {
                continue;
            }

            let inside = if path.is_empty() {
                name.to_owned()
            } else {
                format!("{path}/{name}")
            };
            let stat = match statat(folder, name, AtFlags::SYMLINK_NOFOLLOW) {
                Ok(stat) => stat,
                Err(Errno::NOENT) => continue,
                Err(errno) => return Err(self.failed(&inside, errno)),
            };

            match FileType::from_raw_mode(stat.st_mode) {
                FileType::Directory if !name.starts_with('.') => {
                    self.walks_below(folder, name, &inside, found)?;
                }

                FileType::RegularFile => found(folder, &inside, name, &stat),
                _ => {}
            }
        }

        Ok(())
    }

    fn walks_below(
        &self,
        above: &OwnedFd,
        name: &str,
        path: &str,
        found: &mut impl FnMut(&OwnedFd, &str, &str, &Stat),
    ) -> Result<()> {
        match openat(above, name, FOLDER, Mode::empty()) {
            Ok(folder) => self.walks(&folder, path, found),
            Err(Errno::NOENT) => Ok(()),
            Err(errno) => Err(self.failed(path, errno)),
        }
    }
}

impl Store for LocalStore {
    fn put(&self, path: &ObjectPath, data: &[u8]) -> Result<()> {
        self.made_to_last(path)?;

        let placed = self
            .placed(path)?
            .ok_or_else(|| self.failed(&path.0, Errno::NOENT))?;
        let folder = path.0.rsplit_once('/').map_or(".", |(folder, _)| folder);
        let unfinished = format!("{UNFINISHED}{}", encode_hex(&random::<16>()?));

        let named = self
            .written(&placed, folder, &unfinished, data)
            .and_then(|file| self.named(&placed, &unfinished, path).map(|()| file));

        let file = match named {
            Ok(file) => file,

            Err(error) => {
                let _ = unlinkat(&placed.parent, &unfinished, AtFlags::empty());

                return Err(error);
            }
        };

        self.steps(DiskStep::SyncNamed, &path.0)?;
        file.sync_all()
            .map_err(|source| self.failed(&path.0, source))?;
        self.syncs(&placed.root, folder)
    }

    fn get_range(&self, path: &ObjectPath, offset: u64, len: usize) -> Result<Vec<u8>> {
        let gone = || Error::ObjectNotFound {
            path: path.to_string(),
        };
        let placed = self.placed(path)?.ok_or_else(gone)?;

        let mut file = match openat(
            &placed.parent,
            &placed.name,
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
            Mode::empty(),
        ) {
            Ok(file) => File::from(file),
            Err(Errno::NOENT) => return Err(gone()),
            Err(errno) => return Err(self.failed(&path.0, errno)),
        };

        let about = file
            .metadata()
            .map_err(|source| self.failed(&path.0, source))?;

        if !about.is_file() {
            return Err(gone());
        }

        let held = about.len().saturating_sub(offset).min(len as u64);
        let mut bytes = Vec::with_capacity(held as usize);

        file.seek(SeekFrom::Start(offset))
            .and_then(|_| file.take(len as u64).read_to_end(&mut bytes))
            .map_err(|source| self.failed(&path.0, source))?;
        Ok(bytes)
    }

    fn list(&self, prefix: &str) -> Result<Vec<ObjectInfo>> {
        let mut listed = Vec::new();
        let folder = prefix.rsplit_once('/').map_or("", |(folder, _)| folder);

        let mut lists = |_: &OwnedFd, path: &str, _: &str, stat: &Stat| {
            if let Ok(path) = ObjectPath::parse(path)
                && path.0.starts_with(prefix)
            {
                listed.push(ObjectInfo {
                    path,
                    size: u64::try_from(stat.st_size).unwrap_or(0),
                });
            }
        };
        let root = self.folder()?;

        if folder.is_empty() {
            self.walks(&root, folder, &mut lists)?;
        } else {
            self.walks_below(&root, folder, folder, &mut lists)?;
        }

        listed.sort_by(|one, other| one.path.cmp(&other.path));
        Ok(listed)
    }

    fn delete(&self, path: &ObjectPath) -> Result<()> {
        let Some(placed) = self.placed(path)? else {
            return Ok(());
        };

        self.steps(DiskStep::Unlink, &path.0)?;

        match unlinkat(&placed.parent, &placed.name, AtFlags::empty()) {
            Ok(()) => {}
            Err(Errno::NOENT) => return Ok(()),
            Err(errno) => return Err(self.failed(&path.0, errno)),
        }

        self.syncs(
            &placed.root,
            path.0.rsplit_once('/').map_or(".", |(folder, _)| folder),
        )
    }

    fn clear_unfinished(&self) -> Result<usize> {
        const A_DAY: i64 = 24 * 3600;

        let mut left = Vec::new();

        self.walks(&self.folder()?, "", &mut |folder, path, name, stat| {
            let is_cut_off = stat.st_size == 0
                && ObjectPath::parse(path).is_ok_and(|path| path.holds_nothing_when_empty());

            if (is_cut_off || name.starts_with(UNFINISHED))
                && let Ok(folder) = folder.try_clone()
            {
                left.push((folder, name.to_owned(), stat.st_mtime));
            }
        })?;

        if left.is_empty() {
            return Ok(0);
        }

        let now = self.time_of_the_drive()?;
        let mut cleared = 0;

        for (folder, name, written) in left {
            if now.saturating_sub(written) > A_DAY
                && unlinkat(&folder, &name, AtFlags::empty()).is_ok()
            {
                cleared += 1;
            }
        }

        Ok(cleared)
    }
}

impl LocalStore {
    fn time_of_the_drive(&self) -> Result<i64> {
        let root = self.folder()?;
        let name = format!("{UNFINISHED}{}", encode_hex(&random::<16>()?));

        let file = openat(
            &root,
            &name,
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::CLOEXEC,
            Mode::RUSR | Mode::WUSR,
        )
        .map_err(|errno| self.failed(&name, errno))?;
        let stat = fstat(&file).map_err(|errno| self.failed(&name, errno));

        let _ = unlinkat(&root, &name, AtFlags::empty());

        stat.map(|stat| stat.st_mtime)
    }
}

const FOLDER: OFlags = OFlags::RDONLY
    .union(OFlags::DIRECTORY)
    .union(OFlags::CLOEXEC);

pub fn moved_where_nothing_is(
    folder: impl AsFd,
    from: impl AsRef<std::ffi::OsStr>,
    to: impl AsRef<std::ffi::OsStr>,
) -> std::result::Result<(), Errno> {
    let (folder, from, to) = (
        folder.as_fd(),
        from.as_ref().as_bytes(),
        to.as_ref().as_bytes(),
    );

    match renameat_with(folder, from, folder, to, RenameFlags::NOREPLACE) {
        Err(Errno::INVAL | Errno::NOSYS | Errno::NOTSUP) => {}
        settled => return settled,
    }

    match linkat(folder, from, folder, to, AtFlags::empty()) {
        Ok(()) => return unlinkat(folder, from, AtFlags::empty()),
        Err(Errno::PERM | Errno::NOTSUP | Errno::NOSYS | Errno::INVAL | Errno::MLINK) => {}
        Err(errno) => return Err(errno),
    }

    match statat(folder, to, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(_) => Err(Errno::EXIST),
        Err(Errno::NOENT) => renameat(folder, from, folder, to),
        Err(errno) => Err(errno),
    }
}

fn folder_at(path: &Path) -> Result<OwnedFd> {
    openat(CWD, path, FOLDER, Mode::empty()).map_err(|errno| match errno {
        Errno::NOENT | Errno::NOTDIR => Error::StoreNotFound {
            path: path.to_path_buf(),
        },
        errno => Error::store_io(path, errno),
    })
}

fn stat_of(folder: &OwnedFd, path: &Path) -> Result<Stat> {
    fstat(folder).map_err(|errno| Error::store_io(path, errno))
}

fn sync(folder: &OwnedFd, path: &Path) -> Result<()> {
    rustix::fs::fsync(folder)
        .or_else(|errno| match errno {
            Errno::INVAL => syncfs(folder),
            errno => Err(errno),
        })
        .map_err(|errno| Error::store_io(path, errno))
}
