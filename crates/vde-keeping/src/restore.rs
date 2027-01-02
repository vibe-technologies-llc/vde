use std::{
    collections::HashMap,
    ffi::{OsStr, OsString},
    fs::{self, File},
    io,
    os::{
        fd::{AsFd, OwnedFd},
        unix::{
            ffi::{OsStrExt, OsStringExt},
            fs::FileExt,
        },
    },
    path::{Path, PathBuf},
    thread,
};

use rustix::{
    fs::{
        AtFlags, CWD, FileType, Gid, Mode, OFlags, Timespec, Timestamps, Uid, XattrFlags, chownat,
        fchmod, fchown, fremovexattr, fsetxattr, futimens, linkat, lsetxattr, makedev, mkdirat,
        mknodat, openat, renameat, statat, symlinkat, syncfs, unlinkat, utimensat,
    },
    io::Errno,
};

use crate::{
    error::{Error, Result},
    ids::encode_hex,
    keys::{PieceKind, random},
    listing::{Node, Sort, Span, Time},
    looking::node_at,
    pieces::{Depth, Pieces},
    records::SnapshotData,
    source::{FOLDER, attributes_of, path_through},
    store::{Store, moved_where_nothing_is},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OverwritePolicy {
    #[default]
    Refuse,
    SkipExisting,
    Overwrite,
}

#[derive(Clone, Debug)]
pub struct RestoreOptions {
    pub overwrite: OverwritePolicy,
    pub subpath: Option<PathBuf>,
    pub restore_ownership: bool,
    pub restore_privileges: bool,
    pub restore_devices: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RestoreSkipReason {
    AlreadyExists,
    DeviceDisabled,
    DeviceNotPermitted,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RestoreSkipped {
    pub path: PathBuf,
    pub reason: RestoreSkipReason,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RestoreFault {
    DamagedInStore,
    NotWritten { kind: io::ErrorKind },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RestoreFailed {
    pub path: PathBuf,
    pub fault: RestoreFault,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lack {
    Owner { kind: io::ErrorKind },
    Mode { kind: io::ErrorKind },
    Times { kind: io::ErrorKind },
    Attribute { name: Vec<u8>, kind: io::ErrorKind },
    Privileges,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RestoreLacking {
    pub path: PathBuf,
    pub lack: Lack,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RestoreReport {
    pub files_restored: u64,
    pub dirs_restored: u64,
    pub symlinks_restored: u64,
    pub hardlinks_restored: u64,
    pub special_restored: u64,
    pub bytes_restored: u64,
    pub skipped: Vec<RestoreSkipped>,
    pub failed: Vec<RestoreFailed>,
    pub lacking: Vec<RestoreLacking>,
}

struct Linked {
    path: PathBuf,
    contents: [u8; 32],
    place: (u64, u64),
}

struct Restoring<'a, S: ?Sized> {
    pieces: &'a Pieces<'a, S>,
    options: &'a RestoreOptions,
    target: PathBuf,
    root: OwnedFd,
    links: HashMap<u64, Linked>,
    path: PathBuf,
    said: u64,
    left: u64,
    report: RestoreReport,
}

enum Trouble {
    WithThisOne(RestoreFault),
    WithAll(Error),
}

type Tried<T> = std::result::Result<T, Trouble>;

enum Ends {
    Made,
    AlreadyThere,
}

impl Default for RestoreOptions {
    fn default() -> Self {
        Self {
            overwrite: OverwritePolicy::Refuse,
            subpath: None,
            restore_ownership: true,
            restore_privileges: false,
            restore_devices: false,
        }
    }
}

impl RestoreReport {
    pub const fn is_whole(&self) -> bool {
        self.failed.is_empty()
    }
}

impl From<Error> for Trouble {
    fn from(error: Error) -> Self {
        if error.is_of_the_contents() {
            Self::WithThisOne(RestoreFault::DamagedInStore)
        } else {
            Self::WithAll(error)
        }
    }
}

pub fn restore_tree<S: Store + ?Sized>(
    pieces: &Pieces<'_, S>,
    snapshot: &SnapshotData,
    target: &Path,
    options: &RestoreOptions,
) -> Result<RestoreReport> {
    const DEEP_STACK: usize = 64 << 20;

    let top = match &options.subpath {
        Some(path) => node_at(pieces, &snapshot.top, path)?,
        None => snapshot.top.clone(),
    };
    let Sort::Folder { listing } = &top.sort else {
        return Err(Error::NotADirectory {
            path: options.subpath.clone().unwrap_or_default(),
        });
    };

    let nodes = pieces.listing(listing)?;
    let depth = Depth::default().below(listing)?;
    let is_new = !target.exists();

    if is_new {
        makes_folders(target)?;
    }

    let mut restoring = Restoring::into(pieces, snapshot, options, target)?;

    if options.overwrite == OverwritePolicy::Refuse {
        restoring.refuses_what_is_there(&nodes)?;
    }

    thread::scope(|scope| {
        thread::Builder::new()
            .name("keeping restore".to_owned())
            .stack_size(DEEP_STACK)
            .spawn_scoped(scope, || {
                let root = restoring
                    .root
                    .try_clone()
                    .map_err(|source| Error::fs_io(target, source))?;

                restoring.fills(&root, nodes, depth)?;

                if is_new || options.overwrite == OverwritePolicy::Overwrite {
                    restoring.gives_metadata(&root, &top);
                }

                restoring.ends()
            })
            .map_err(|source| Error::Thread { source })?
            .join()
            .map_err(|_| Error::WorkerGone)?
    })
}

pub fn restore_file<S: Store + ?Sized>(
    pieces: &Pieces<'_, S>,
    snapshot: &SnapshotData,
    path: &Path,
    target: &Path,
    options: &RestoreOptions,
) -> Result<RestoreReport> {
    let mut node = node_at(pieces, &snapshot.top, path)?;
    let name = target.file_name().ok_or(Error::PathEscape)?;
    let above = match target.parent() {
        Some(above) if !above.as_os_str().is_empty() => above,
        _ => Path::new("."),
    };

    if !matches!(node.sort, Sort::File { .. }) {
        return Err(Error::NotAFile {
            path: path.to_path_buf(),
        });
    }

    if !above.exists() {
        makes_folders(above)?;
    }

    node.name = name.as_bytes().to_vec();

    let mut restoring = Restoring::into(pieces, snapshot, options, above)?;

    let root = restoring
        .root
        .try_clone()
        .map_err(|source| Error::fs_io(above, source))?;

    if options.overwrite == OverwritePolicy::Refuse {
        restoring.refuses_what_is_there(std::slice::from_ref(&node))?;
    }

    restoring.restores(&root, &node, Depth::default())?;
    restoring.ends()
}

fn makes_folders(path: &Path) -> Result<()> {
    fs::create_dir_all(path).map_err(|source| Error::fs_io(path, source))
}

fn is_of_the_whole_target(errno: Errno) -> bool {
    matches!(
        errno,
        Errno::NOSPC
            | Errno::DQUOT
            | Errno::ROFS
            | Errno::IO
            | Errno::NODEV
            | Errno::NXIO
            | Errno::STALE
            | Errno::NOTCONN
            | Errno::MFILE
            | Errno::NFILE
            | Errno::NOMEM
    )
}

fn kind_of(errno: Errno) -> io::ErrorKind {
    io::Error::from(errno).kind()
}

fn is_a_privilege(name: &[u8]) -> bool {
    name == b"security.capability" || name.starts_with(b"trusted.")
}

fn is_an_access_list(name: &[u8]) -> bool {
    name == b"system.posix_acl_access" || name == b"system.posix_acl_default"
}

const fn times_of(node: &Node) -> Timestamps {
    const fn spec(time: Time) -> Timespec {
        Timespec {
            tv_sec: time.sec,
            tv_nsec: time.nsec as _,
        }
    }

    Timestamps {
        last_access: spec(node.atime),
        last_modification: spec(node.mtime),
    }
}

fn contents_of(node: &Node) -> [u8; 32] {
    let mut writer = crate::wire::Writer::default();

    Node {
        name: b"linked".to_vec(),
        ..node.clone()
    }
    .written(&mut writer);
    *blake3::hash(&writer.into_bytes()).as_bytes()
}

impl<'a, S: Store + ?Sized> Restoring<'a, S> {
    fn into(
        pieces: &'a Pieces<'a, S>,
        snapshot: &SnapshotData,
        options: &'a RestoreOptions,
        target: &Path,
    ) -> Result<Self> {
        let root = openat(
            CWD,
            target,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(|errno| Error::fs_io(target, errno))?;
        let said = snapshot.summary.entries();

        Ok(Self {
            pieces,
            options,
            target: target.to_path_buf(),
            root,
            links: HashMap::new(),
            path: PathBuf::new(),
            said,
            left: said,
            report: RestoreReport::default(),
        })
    }

    fn refuses_what_is_there(&self, nodes: &[Node]) -> Result<()> {
        for node in nodes {
            let name = OsStr::from_bytes(&node.name);

            match statat(&self.root, name, AtFlags::SYMLINK_NOFOLLOW) {
                Err(Errno::NOENT) => {}

                Ok(_) => {
                    return Err(Error::TargetExists {
                        path: self.target.join(name),
                    });
                }

                Err(errno) => return Err(Error::fs_io(self.target.join(name), errno)),
            }
        }

        Ok(())
    }

    fn ends(mut self) -> Result<RestoreReport> {
        syncfs(&self.root).map_err(|errno| Error::fs_io(&self.target, errno))?;
        Ok(std::mem::take(&mut self.report))
    }

    fn fills(&mut self, folder: &OwnedFd, nodes: Vec<Node>, depth: Depth) -> Result<()> {
        for node in nodes {
            self.restores(folder, &node, depth)?;
        }

        Ok(())
    }

    fn restores(&mut self, folder: &OwnedFd, node: &Node, depth: Depth) -> Result<()> {
        self.left = self
            .left
            .checked_sub(1)
            .ok_or(Error::MoreThanSaid { said: self.said })?;
        self.path.push(OsStr::from_bytes(&node.name));

        let tried = match &node.sort {
            Sort::Folder { .. } => self.folder(folder, node, depth),
            Sort::File { .. } => self.file(folder, node),
            Sort::Symlink { target } => self.symlink(folder, node, target),
            _ => self.special(folder, node),
        };

        match tried {
            Ok(()) => {}
            Err(Trouble::WithAll(error)) => return Err(error),

            Err(Trouble::WithThisOne(fault)) => self.report.failed.push(RestoreFailed {
                path: self.path.clone(),
                fault,
            }),
        }

        self.path.pop();
        Ok(())
    }

    fn trouble(&self, errno: Errno) -> Trouble {
        if is_of_the_whole_target(errno) {
            Trouble::WithAll(Error::fs_io(self.target.join(&self.path), errno))
        } else {
            Trouble::WithThisOne(RestoreFault::NotWritten {
                kind: kind_of(errno),
            })
        }
    }

    fn folder(&mut self, above: &OwnedFd, node: &Node, depth: Depth) -> Tried<()> {
        let Sort::Folder { listing } = &node.sort else {
            return Ok(());
        };

        let below = depth.below(listing)?;
        let nodes = self.pieces.listing(listing)?;
        let name = node.name.as_slice();

        let is_new = match mkdirat(above, name, Mode::RWXU) {
            Ok(()) => true,
            Err(Errno::EXIST) => self.makes_way_for_a_folder(above, name)?,
            Err(errno) => return Err(self.trouble(errno)),
        };
        let folder = match openat(above, name, FOLDER, Mode::empty()) {
            Ok(folder) => folder,

            Err(Errno::NOTDIR | Errno::LOOP)
                if self.options.overwrite == OverwritePolicy::SkipExisting =>
            {
                self.skips(RestoreSkipReason::AlreadyExists);
                return Ok(());
            }

            Err(errno) => return Err(self.trouble(errno)),
        };

        self.fills(&folder, nodes, below)
            .map_err(Trouble::WithAll)?;

        if is_new || self.options.overwrite == OverwritePolicy::Overwrite {
            self.gives_metadata(&folder, node);
        }

        self.report.dirs_restored += 1;
        Ok(())
    }

    fn makes_way_for_a_folder(&self, above: &OwnedFd, name: &[u8]) -> Tried<bool> {
        let there =
            statat(above, name, AtFlags::SYMLINK_NOFOLLOW).map_err(|errno| self.trouble(errno))?;

        if FileType::from_raw_mode(there.st_mode) == FileType::Directory
            || self.options.overwrite != OverwritePolicy::Overwrite
        {
            return Ok(false);
        }

        unlinkat(above, name, AtFlags::empty())
            .and_then(|()| mkdirat(above, name, Mode::RWXU))
            .map_err(|errno| self.trouble(errno))?;
        Ok(true)
    }

    fn skips(&mut self, reason: RestoreSkipReason) {
        self.report.skipped.push(RestoreSkipped {
            path: self.path.clone(),
            reason,
        });
    }

    fn is_passed_over(&mut self, folder: &OwnedFd, node: &Node) -> bool {
        let is_there = self.options.overwrite == OverwritePolicy::SkipExisting
            && statat(folder, node.name.as_slice(), AtFlags::SYMLINK_NOFOLLOW).is_ok();

        if is_there {
            self.skips(RestoreSkipReason::AlreadyExists);
        }

        is_there
    }

    fn made(
        &mut self,
        folder: &OwnedFd,
        node: &Node,
        makes: impl FnOnce(&mut Self, &[u8]) -> Tried<()>,
    ) -> Tried<Ends> {
        let unfinished = format!(".vde-keeping-{}", encode_hex(&random::<8>()?)).into_bytes();
        let name = node.name.as_slice();

        let made = makes(self, &unfinished).and_then(|()| {
            let moved = match self.options.overwrite {
                OverwritePolicy::Overwrite => renameat(folder, unfinished.as_slice(), folder, name),

                _ => moved_where_nothing_is(
                    folder,
                    OsStr::from_bytes(&unfinished),
                    OsStr::from_bytes(name),
                ),
            };

            match moved {
                Ok(()) => Ok(Ends::Made),
                Err(Errno::EXIST) => Ok(Ends::AlreadyThere),
                Err(errno) => Err(self.trouble(errno)),
            }
        });

        if !matches!(made, Ok(Ends::Made)) {
            let _ = unlinkat(folder, unfinished.as_slice(), AtFlags::empty());
        }

        if matches!(made, Ok(Ends::AlreadyThere)) {
            self.skips(RestoreSkipReason::AlreadyExists);
        }

        made
    }

    fn file(&mut self, folder: &OwnedFd, node: &Node) -> Tried<()> {
        let &Sort::File { size, link, .. } = &node.sort else {
            return Ok(());
        };

        if self.is_passed_over(folder, node) || self.is_linked(folder, node, link)? {
            return Ok(());
        }

        let mut place = None;

        let ends = self.made(folder, node, |this, unfinished| {
            let file = openat(
                folder,
                unfinished,
                OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::RUSR | Mode::WUSR,
            )
            .map(File::from)
            .map_err(|errno| this.trouble(errno))?;

            this.writes(&file, node)?;
            this.gives_metadata(&file, node);

            if this.options.overwrite == OverwritePolicy::Overwrite
                && statat(folder, node.name.as_slice(), AtFlags::SYMLINK_NOFOLLOW).is_ok()
            {
                file.sync_all().map_err(|error| this.trouble_of(&error))?;
            }

            place = rustix::fs::fstat(&file)
                .ok()
                .map(|stat| (stat.st_dev, stat.st_ino));
            Ok(())
        })?;

        if let Ends::AlreadyThere = ends {
            return Ok(());
        }

        if link != 0
            && let Some(place) = place
        {
            self.links.insert(
                link,
                Linked {
                    path: self.path.clone(),
                    contents: contents_of(node),
                    place,
                },
            );
        }

        self.report.files_restored += 1;
        self.report.bytes_restored += size;
        Ok(())
    }

    fn trouble_of(&self, error: &io::Error) -> Trouble {
        Errno::from_io_error(error).map_or(
            Trouble::WithThisOne(RestoreFault::NotWritten { kind: error.kind() }),
            |errno| self.trouble(errno),
        )
    }

    fn writes(&self, file: &File, node: &Node) -> Tried<()> {
        let Sort::File { size, spans, .. } = &node.sort else {
            return Ok(());
        };

        let mut at = 0;

        for span in spans {
            if let Span::Piece(piece) = span {
                let plain = self.pieces.piece(PieceKind::Data, *piece)?;

                file.write_all_at(&plain, at)
                    .map_err(|error| self.trouble_of(&error))?;
            }

            at += span.len();
        }

        if matches!(spans.last(), Some(Span::Hole { .. })) {
            file.set_len(*size)
                .map_err(|error| self.trouble_of(&error))?;
        }

        Ok(())
    }

    fn is_linked(&mut self, folder: &OwnedFd, node: &Node, link: u64) -> Tried<bool> {
        let Some(linked) = self.links.get(&link).filter(|_| link != 0) else {
            return Ok(false);
        };

        if linked.contents != contents_of(node) {
            return Ok(false);
        }

        let (path, place) = (linked.path.clone(), linked.place);

        let Some((above, name)) = self.found_again(&path, place) else {
            return Ok(false);
        };
        let mut could_link = true;

        let ends = self.made(folder, node, |_, unfinished| {
            could_link = linkat(
                &above,
                name.as_os_str(),
                folder,
                unfinished,
                AtFlags::empty(),
            )
            .is_ok();

            if could_link {
                Ok(())
            } else {
                Err(Trouble::WithThisOne(RestoreFault::NotWritten {
                    kind: io::ErrorKind::Unsupported,
                }))
            }
        });

        if !could_link {
            return Ok(false);
        }

        if let Ends::Made = ends? {
            self.report.hardlinks_restored += 1;
        }

        Ok(true)
    }

    fn found_again(&self, path: &Path, place: (u64, u64)) -> Option<(OwnedFd, OsString)> {
        let name = path.file_name()?.to_os_string();
        let mut folder = self.root.try_clone().ok()?;

        for part in path.parent()?.components() {
            folder = openat(&folder, part.as_os_str(), FOLDER, Mode::empty()).ok()?;
        }

        let stat = statat(&folder, name.as_os_str(), AtFlags::SYMLINK_NOFOLLOW).ok()?;

        ((stat.st_dev, stat.st_ino) == place).then_some((folder, name))
    }

    fn symlink(&mut self, folder: &OwnedFd, node: &Node, target: &[u8]) -> Tried<()> {
        if self.is_passed_over(folder, node) {
            return Ok(());
        }

        let ends = self.made(folder, node, |this, unfinished| {
            symlinkat(target, folder, unfinished).map_err(|errno| this.trouble(errno))?;
            this.gives_metadata_without_opening(folder, unfinished, node);
            Ok(())
        })?;

        if let Ends::Made = ends {
            self.report.symlinks_restored += 1;
        }

        Ok(())
    }

    fn special(&mut self, folder: &OwnedFd, node: &Node) -> Tried<()> {
        let (sort, device) = match node.sort {
            Sort::CharDevice { major, minor } => (FileType::CharacterDevice, makedev(major, minor)),

            Sort::BlockDevice { major, minor } => (FileType::BlockDevice, makedev(major, minor)),
            _ => (FileType::Fifo, 0),
        };
        let is_a_device = sort != FileType::Fifo;

        if is_a_device && !self.options.restore_devices {
            self.skips(RestoreSkipReason::DeviceDisabled);
            return Ok(());
        }

        if self.is_passed_over(folder, node) {
            return Ok(());
        }

        let mut is_permitted = true;

        let ends = self.made(folder, node, |this, unfinished| {
            mknodat(folder, unfinished, sort, Mode::RUSR | Mode::WUSR, device).map_err(
                |errno| {
                    is_permitted = !(is_a_device && errno == Errno::PERM);
                    this.trouble(errno)
                },
            )?;
            this.gives_metadata_without_opening(folder, unfinished, node);
            Ok(())
        });

        if !is_permitted {
            self.skips(RestoreSkipReason::DeviceNotPermitted);
            return Ok(());
        }

        if let Ends::Made = ends? {
            self.report.special_restored += 1;
        }

        Ok(())
    }

    fn lacks(&mut self, lack: Lack) {
        self.report.lacking.push(RestoreLacking {
            path: self.path.clone(),
            lack,
        });
    }

    fn owners_of(&self, node: &Node) -> Option<(Option<Uid>, Option<Gid>)> {
        self.options
            .restore_ownership
            .then(|| (Some(Uid::from_raw(node.uid)), Some(Gid::from_raw(node.gid))))
    }

    fn mode_of(&mut self, node: &Node, has_its_owner: bool) -> Mode {
        const SET_ID: u32 = 0o6000;

        let may_have_privileges = self.options.restore_privileges && has_its_owner;
        let is_a_folder = matches!(node.sort, Sort::Folder { .. });

        if node.mode & SET_ID == 0 || is_a_folder || may_have_privileges {
            return Mode::from_raw_mode(node.mode);
        }

        self.lacks(Lack::Privileges);
        Mode::from_raw_mode(node.mode & !SET_ID)
    }

    fn gives_metadata(&mut self, file: impl AsFd, node: &Node) {
        let file = file.as_fd();
        let owned = self
            .owners_of(node)
            .map(|(owner, group)| fchown(file, owner, group));
        let has_its_owner = owned == Some(Ok(()));

        if let Some(Err(errno)) = owned {
            self.lacks(Lack::Owner {
                kind: kind_of(errno),
            });
        }

        for (name, _) in attributes_of(file).unwrap_or_default() {
            if is_an_access_list(&name) && !node.attributes.iter().any(|(kept, _)| *kept == name) {
                let _ = fremovexattr(file, name.as_slice());
            }
        }

        for (name, value) in &node.attributes {
            if self.holds_back(name, has_its_owner) {
                continue;
            }

            if let Err(errno) = fsetxattr(file, name.as_slice(), value, XattrFlags::empty()) {
                self.lacks(Lack::Attribute {
                    name: name.clone(),
                    kind: kind_of(errno),
                });
            }
        }

        let mode = self.mode_of(node, has_its_owner);

        if let Err(errno) = fchmod(file, mode) {
            self.lacks(Lack::Mode {
                kind: kind_of(errno),
            });
        }

        if let Err(errno) = futimens(file, &times_of(node)) {
            self.lacks(Lack::Times {
                kind: kind_of(errno),
            });
        }
    }

    fn holds_back(&mut self, attribute: &[u8], has_its_owner: bool) -> bool {
        let is_held_back =
            is_a_privilege(attribute) && !(self.options.restore_privileges && has_its_owner);

        if is_held_back {
            self.lacks(Lack::Privileges);
        }

        is_held_back
    }

    fn gives_metadata_without_opening(&mut self, folder: &OwnedFd, name: &[u8], node: &Node) {
        let owned = self
            .owners_of(node)
            .map(|(owner, group)| chownat(folder, name, owner, group, AtFlags::SYMLINK_NOFOLLOW));

        if let Some(Err(errno)) = owned {
            self.lacks(Lack::Owner {
                kind: kind_of(errno),
            });
        }

        let path = OsString::from_vec(path_through(folder, name));
        let has_its_owner = owned == Some(Ok(()));

        for (name, value) in &node.attributes {
            if self.holds_back(name, has_its_owner) {
                continue;
            }

            if let Err(errno) = lsetxattr(
                path.as_os_str(),
                name.as_slice(),
                value,
                XattrFlags::empty(),
            ) {
                self.lacks(Lack::Attribute {
                    name: name.clone(),
                    kind: kind_of(errno),
                });
            }
        }

        if !matches!(node.sort, Sort::Symlink { .. }) {
            let mode = self.mode_of(node, has_its_owner);

            if let Err(errno) = rustix::fs::chmodat(folder, name, mode, AtFlags::empty()) {
                self.lacks(Lack::Mode {
                    kind: kind_of(errno),
                });
            }
        }

        if let Err(errno) = utimensat(folder, name, &times_of(node), AtFlags::SYMLINK_NOFOLLOW) {
            self.lacks(Lack::Times {
                kind: kind_of(errno),
            });
        }
    }
}
