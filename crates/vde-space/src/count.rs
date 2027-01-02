use std::{
    cmp::Ordering,
    collections::{HashSet, VecDeque},
    ffi::{CStr, OsStr, OsString},
    io,
    mem::MaybeUninit,
    os::{
        fd::{AsFd, OwnedFd},
        unix::ffi::OsStrExt,
    },
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering as AtomicOrdering},
    },
    thread,
    time::Duration,
};

use parking_lot::{Condvar, Mutex};
use rustix::fs::{
    AtFlags, CWD, FileType, Mode, OFlags, RawDir, ResolveFlags, fstat, fstatvfs, openat, openat2,
    statat,
};

const BLOCK_BYTES: u64 = 512;
const BATCH_INTERVAL: Duration = Duration::from_millis(250);
const DIR_FLAGS: OFlags = OFlags::RDONLY
    .union(OFlags::DIRECTORY)
    .union(OFlags::CLOEXEC);
const SUBDIR_RESOLVE: ResolveFlags = ResolveFlags::NO_SYMLINKS
    .union(ResolveFlags::BENEATH)
    .union(ResolveFlags::NO_XDEV);
const HARDLINK_SHARDS: usize = 16;
const MAX_DIRECT_FILES: usize = 64;
const MAX_SHALLOW_CHILDREN: usize = 48;
const KEEP_SHALLOW_TOP: usize = 24;
const MAX_DEEP_CHILDREN: usize = 32;
const KEEP_DEEP_TOP: usize = 16;
const SOFT_NODE_LIMIT: usize = 4096;
const MAX_UNREADABLE_NAMES: usize = 100;
const MAX_SNAPSHOT_DEPTH: usize = 12;
const DIR_BUF_BYTES: usize = 32 * 1024;
const MAX_OPEN_QUEUED_FDS: usize = 96;

#[derive(Clone, Debug, Default)]
pub struct Stop(Arc<AtomicBool>);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DiskSpace {
    pub free: u64,
    pub whole: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Folded {
    pub count: u64,
    pub bytes: u64,
    pub items: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Node {
    pub name: OsString,
    pub shown: String,
    pub bytes: u64,
    pub items: u64,
    pub changed: i64,
    pub is_folder: bool,
    pub is_scanning: bool,
    pub children: Vec<Node>,
    pub folded: Folded,
    pub rank: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Unreadable {
    pub count: usize,
    pub names: Vec<PathBuf>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub root_path: PathBuf,
    pub root: Node,
    pub space: Option<DiskSpace>,
    pub unreadable: Unreadable,
    pub scanning_at: Option<PathBuf>,
    pub is_done: bool,
    pub is_stopped: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum CountError {
    #[error("{path} could not be opened: {source}")]
    RootNotOpened {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    #[error("{path} could not be inspected: {source}")]
    RootNotStatted {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}

#[derive(Clone, Debug)]
struct DirectFile {
    name: OsString,
    bytes: u64,
    changed: i64,
}

struct DirSlot {
    parent: Option<usize>,
    depth: usize,
    name: OsString,
    bytes: u64,
    items: u64,
    changed: i64,
    pending: usize,
    is_scanning: bool,
    subdirs: Vec<usize>,
    files: Vec<DirectFile>,
    folded: Folded,
}

struct Arena {
    slots: Vec<Option<DirSlot>>,
    free: Vec<usize>,
    live: usize,
    unreadable: Unreadable,
    scanning_at: Option<PathBuf>,
}

struct PendingDir {
    slot: usize,
    rel_path: PathBuf,
    fd: Option<OwnedFd>,
}

struct Queue {
    items: VecDeque<PendingDir>,
    open_fds: usize,
    active_workers: usize,
    busy_workers: usize,
}

struct Hardlinks {
    shards: [Mutex<HashSet<(u64, u64)>>; HARDLINK_SHARDS],
}

struct FoundDir {
    name: OsString,
    bytes: u64,
    changed: i64,
    fd: Option<OwnedFd>,
}

struct ScannedDir {
    self_bytes: u64,
    self_items: u64,
    files: Vec<DirectFile>,
    direct_folded: Folded,
    subdirs: Vec<FoundDir>,
    unreadable: Vec<PathBuf>,
}

struct Walk {
    root_path: PathBuf,
    root_fd: OwnedFd,
    root_dev: u64,
    space: Option<DiskSpace>,
    stop: Stop,
    arena: Mutex<Arena>,
    queue: Mutex<Queue>,
    queue_ready: Condvar,
    finished: Condvar,
    hardlinks: Hardlinks,
}

impl Stop {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn stop(&self) {
        self.0.store(true, AtomicOrdering::Release);
    }

    pub fn is_stopped(&self) -> bool {
        self.0.load(AtomicOrdering::Acquire)
    }
}

impl Folded {
    pub const fn is_empty(&self) -> bool {
        self.count == 0
    }

    pub fn add(&mut self, count: u64, bytes: u64, items: u64) {
        self.count += count;
        self.bytes += bytes;
        self.items += items;
    }
}

impl Node {
    pub fn at(&self, trail: &[OsString]) -> Option<&Self> {
        let mut current = self;

        for name in trail {
            current = current
                .children
                .iter()
                .find(|child| child.is_folder && &child.name == name)?;
        }

        Some(current)
    }

    pub fn remove_at(&mut self, parent_trail: &[OsString], name: &OsStr) -> Option<Self> {
        let removed = remove_recursive(self, parent_trail, name)?;

        Some(removed)
    }

    pub fn insert_at(&mut self, parent_trail: &[OsString], child: Self) -> bool {
        insert_recursive(self, parent_trail, child)
    }

    pub fn sort_children(&mut self) {
        self.children.sort_by(|one, other| {
            other
                .bytes
                .cmp(&one.bytes)
                .then_with(|| one.name.cmp(&other.name))
        });
    }

    pub fn rank_children(&mut self) {
        for (rank, child) in self.children.iter_mut().enumerate() {
            child.rank = rank;
        }
    }

    pub const fn is_empty_folder(&self) -> bool {
        self.is_folder && self.children.is_empty() && self.folded.is_empty() && !self.is_scanning
    }
}

impl Snapshot {
    pub fn at(&self, trail: &[OsString]) -> Option<&Node> {
        self.root.at(trail)
    }

    pub fn path_of(&self, trail: &[OsString]) -> PathBuf {
        let mut path = self.root_path.clone();

        for part in trail {
            path.push(part);
        }

        path
    }
}

impl Hardlinks {
    fn new() -> Self {
        Self {
            shards: std::array::from_fn(|_| Mutex::new(HashSet::new())),
        }
    }

    fn insert(&self, dev: u64, ino: u64) -> bool {
        let hash = ino.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ dev;
        let shard = (hash as usize) % HARDLINK_SHARDS;

        self.shards[shard].lock().insert((dev, ino))
    }
}

impl Arena {
    fn new(root_name: OsString, root_blocks: u64, changed: i64) -> Self {
        let root = DirSlot {
            parent: None,
            depth: 0,
            name: root_name,
            bytes: root_blocks,
            items: 0,
            changed,
            pending: 1,
            is_scanning: true,
            subdirs: Vec::new(),
            files: Vec::new(),
            folded: Folded::default(),
        };

        Self {
            slots: vec![Some(root)],
            free: Vec::new(),
            live: 1,
            unreadable: Unreadable::default(),
            scanning_at: None,
        }
    }

    fn alloc(&mut self, slot: DirSlot) -> usize {
        self.live += 1;

        if let Some(index) = self.free.pop() {
            self.slots[index] = Some(slot);
            index
        } else {
            let index = self.slots.len();

            self.slots.push(Some(slot));
            index
        }
    }

    fn reclaim_subtree(&mut self, slot_index: usize) {
        let mut stack = vec![slot_index];

        while let Some(index) = stack.pop() {
            if let Some(slot) = self.slots[index].take() {
                self.live = self.live.saturating_sub(1);
                self.free.push(index);
                stack.extend(slot.subdirs);
            }
        }
    }

    fn add_to_ancestors(&mut self, mut slot_index: Option<usize>, bytes: u64, items: u64) {
        while let Some(index) = slot_index {
            let Some(slot) = self.slots[index].as_mut() else {
                break;
            };

            slot.bytes = slot.bytes.saturating_add(bytes);
            slot.items = slot.items.saturating_add(items);
            slot_index = slot.parent;
        }
    }

    fn record_unreadable(&mut self, path: PathBuf) {
        self.unreadable.count += 1;

        if self.unreadable.names.len() < MAX_UNREADABLE_NAMES {
            self.unreadable.names.push(path);
        }
    }

    fn finish_slot(&mut self, mut current: usize) {
        loop {
            let (parent, finished) = {
                let Some(slot) = self.slots[current].as_mut() else {
                    return;
                };

                slot.pending = slot.pending.saturating_sub(1);

                if slot.pending > 0 {
                    return;
                }

                slot.is_scanning = false;
                (slot.parent, true)
            };

            if finished {
                self.fold_finished(current);
            }

            let Some(next) = parent else {
                return;
            };

            current = next;
        }
    }

    fn fold_finished(&mut self, slot_index: usize) {
        let root_bytes = self.slots[0].as_ref().map_or(0, |root| root.bytes);
        let live = self.live;

        let Some(slot) = self.slots[slot_index].as_ref() else {
            return;
        };

        let depth = slot.depth;
        let parent_bytes = slot.bytes;

        enum EntryRef {
            Dir(usize, u64, u64),
            File(usize, u64),
        }

        let mut entries = Vec::with_capacity(slot.subdirs.len() + slot.files.len());

        for &child_idx in &slot.subdirs {
            if let Some(child) = self.slots[child_idx].as_ref() {
                entries.push(EntryRef::Dir(child_idx, child.bytes, child.items));
            }
        }

        for (file_idx, file) in slot.files.iter().enumerate() {
            entries.push(EntryRef::File(file_idx, file.bytes));
        }

        let (max_kept, keep_top) = if depth <= 2 {
            (MAX_SHALLOW_CHILDREN, KEEP_SHALLOW_TOP)
        } else {
            (MAX_DEEP_CHILDREN, KEEP_DEEP_TOP)
        };

        if entries.len() <= keep_top && (depth <= 2 || live <= SOFT_NODE_LIMIT) {
            return;
        }

        entries.sort_by(|one, other| {
            let bytes = |entry: &EntryRef| match *entry {
                EntryRef::Dir(_, b, _) | EntryRef::File(_, b) => b,
            };

            bytes(other).cmp(&bytes(one))
        });

        let mut kept_dirs = Vec::new();
        let mut kept_file_indices = Vec::new();
        let mut dropped_dirs = Vec::new();
        let mut extra_folded = Folded::default();

        for (rank, entry) in entries.into_iter().enumerate() {
            let (bytes, items) = match entry {
                EntryRef::Dir(_, b, i) => (b, i.saturating_add(1)),
                EntryRef::File(_, b) => (b, 1),
            };
            let keep = if rank >= max_kept {
                false
            } else if depth <= 2 {
                rank < keep_top || bytes.saturating_mul(1000) >= parent_bytes
            } else if live > SOFT_NODE_LIMIT {
                rank < keep_top && bytes.saturating_mul(500) >= root_bytes
            } else {
                rank < keep_top || bytes.saturating_mul(500) >= parent_bytes
            };

            if keep {
                match entry {
                    EntryRef::Dir(idx, _, _) => kept_dirs.push(idx),
                    EntryRef::File(idx, _) => kept_file_indices.push(idx),
                }
            } else {
                extra_folded.add(1, bytes, items);

                if let EntryRef::Dir(idx, _, _) = entry {
                    dropped_dirs.push(idx);
                }
            }
        }

        if extra_folded.is_empty() {
            return;
        }

        if let Some(slot) = self.slots[slot_index].as_mut() {
            let old_files = std::mem::take(&mut slot.files);
            let mut keep_flags = vec![false; old_files.len()];

            for idx in kept_file_indices {
                keep_flags[idx] = true;
            }

            slot.files = old_files
                .into_iter()
                .enumerate()
                .filter_map(|(idx, file)| keep_flags[idx].then_some(file))
                .collect();
            slot.subdirs = kept_dirs;
            slot.folded
                .add(extra_folded.count, extra_folded.bytes, extra_folded.items);
        }

        for dir_idx in dropped_dirs {
            self.reclaim_subtree(dir_idx);
        }
    }

    fn export(&self, slot_index: usize, depth: usize) -> Node {
        let Some(slot) = self.slots[slot_index].as_ref() else {
            return Node::default();
        };

        let mut children = Vec::with_capacity(slot.subdirs.len() + slot.files.len());
        let mut folded = slot.folded;

        if depth < MAX_SNAPSHOT_DEPTH {
            for &child_idx in &slot.subdirs {
                if self.slots[child_idx].is_some() {
                    children.push(self.export(child_idx, depth + 1));
                }
            }

            for file in &slot.files {
                children.push(Node {
                    name: file.name.clone(),
                    shown: file.name.to_string_lossy().into_owned(),
                    bytes: file.bytes,
                    items: 1,
                    changed: file.changed,
                    is_folder: false,
                    is_scanning: false,
                    ..Node::default()
                });
            }

            children.sort_by(|one, other| {
                other
                    .bytes
                    .cmp(&one.bytes)
                    .then_with(|| one.name.cmp(&other.name))
            });
        } else {
            for &child_idx in &slot.subdirs {
                if let Some(child) = self.slots[child_idx].as_ref() {
                    folded.add(1, child.bytes, child.items.saturating_add(1));
                }
            }

            for file in &slot.files {
                folded.add(1, file.bytes, 1);
            }
        }

        let mut node = Node {
            name: slot.name.clone(),
            shown: slot.name.to_string_lossy().into_owned(),
            bytes: slot.bytes,
            items: slot.items,
            changed: slot.changed,
            is_folder: true,
            is_scanning: slot.is_scanning,
            children,
            folded,
            rank: 0,
        };

        node.rank_children();
        node
    }
}

impl Walk {
    fn open(root_path: PathBuf, stop: Stop) -> Result<Arc<Self>, CountError> {
        let root_fd = openat(CWD, &root_path, DIR_FLAGS, Mode::empty()).map_err(|errno| {
            CountError::RootNotOpened {
                path: root_path.clone(),
                source: io::Error::from(errno),
            }
        })?;
        let root_stat = fstat(&root_fd).map_err(|errno| CountError::RootNotStatted {
            path: root_path.clone(),
            source: io::Error::from(errno),
        })?;
        let space = fstatvfs(&root_fd).ok().map(|vfs| {
            let unit = if vfs.f_frsize > 0 {
                vfs.f_frsize
            } else {
                vfs.f_bsize
            };

            DiskSpace {
                free: vfs.f_bavail.saturating_mul(unit),
                whole: vfs.f_blocks.saturating_mul(unit),
            }
        });
        let root_name = root_path
            .file_name()
            .map_or_else(|| root_path.as_os_str().to_owned(), OsStr::to_owned);
        let root_blocks = blocks_to_bytes(root_stat.st_blocks);

        let mut queue = VecDeque::new();

        queue.push_back(PendingDir {
            slot: 0,
            rel_path: PathBuf::new(),
            fd: None,
        });

        Ok(Arc::new(Self {
            root_path,
            root_fd,
            root_dev: root_stat.st_dev,
            space,
            stop,
            arena: Mutex::new(Arena::new(root_name, root_blocks, root_stat.st_mtime)),
            queue: Mutex::new(Queue {
                items: queue,
                open_fds: 0,
                active_workers: 0,
                busy_workers: 0,
            }),
            queue_ready: Condvar::new(),
            finished: Condvar::new(),
            hardlinks: Hardlinks::new(),
        }))
    }

    fn snapshot(&self, is_done: bool, is_stopped: bool) -> Snapshot {
        let arena = self.arena.lock();

        Snapshot {
            root_path: self.root_path.clone(),
            root: arena.export(0, 0),
            space: self.space,
            unreadable: arena.unreadable.clone(),
            scanning_at: if is_done || is_stopped {
                None
            } else {
                arena.scanning_at.clone()
            },
            is_done,
            is_stopped,
        }
    }

    fn pop_work(&self) -> Option<PendingDir> {
        let mut queue = self.queue.lock();

        loop {
            if self.stop.is_stopped() {
                return None;
            }

            if let Some(item) = queue.items.pop_front() {
                if item.fd.is_some() {
                    queue.open_fds = queue.open_fds.saturating_sub(1);
                }

                queue.busy_workers += 1;
                return Some(item);
            }

            if queue.busy_workers == 0 {
                self.queue_ready.notify_all();
                return None;
            }

            self.queue_ready
                .wait_for(&mut queue, Duration::from_millis(50));
        }
    }

    fn worker(&self) {
        let _ = rustix::process::nice(5);

        let mut buf = vec![MaybeUninit::<u8>::uninit(); DIR_BUF_BYTES];

        while let Some(item) = self.pop_work() {
            self.process_dir(item, &mut buf);

            let mut queue = self.queue.lock();

            queue.busy_workers = queue.busy_workers.saturating_sub(1);

            if queue.items.is_empty() && queue.busy_workers == 0 {
                self.queue_ready.notify_all();
                self.finished.notify_all();
            }
        }

        let mut queue = self.queue.lock();

        queue.active_workers = queue.active_workers.saturating_sub(1);

        if queue.active_workers == 0 {
            self.finished.notify_all();
        }
    }

    fn open_pending(&self, item: &mut PendingDir) -> io::Result<OwnedFd> {
        if let Some(fd) = item.fd.take() {
            return Ok(fd);
        }

        if item.rel_path.as_os_str().is_empty() {
            return Ok(openat(&self.root_fd, ".", DIR_FLAGS, Mode::empty())?);
        }

        Ok(openat2(
            &self.root_fd,
            &item.rel_path,
            DIR_FLAGS,
            Mode::empty(),
            SUBDIR_RESOLVE,
        )?)
    }

    fn process_dir(&self, mut item: PendingDir, buf: &mut [MaybeUninit<u8>]) {
        if self.stop.is_stopped() {
            return;
        }

        let dir_fd = match self.open_pending(&mut item) {
            Ok(fd) => fd,

            Err(_) => {
                let mut arena = self.arena.lock();

                arena.record_unreadable(item.rel_path);
                arena.finish_slot(item.slot);
                return;
            }
        };

        let Ok(dir_stat) = fstat(&dir_fd) else {
            let mut arena = self.arena.lock();

            arena.record_unreadable(item.rel_path);
            arena.finish_slot(item.slot);
            return;
        };

        if dir_stat.st_dev != self.root_dev {
            self.arena.lock().finish_slot(item.slot);
            return;
        }

        let scanned = self.scan_entries(&dir_fd, &item.rel_path, buf);

        if self.stop.is_stopped() {
            return;
        }

        let mut new_pending = Vec::with_capacity(scanned.subdirs.len());
        let mut opened_fds = 0_usize;

        {
            let mut arena = self.arena.lock();

            arena.scanning_at = Some(item.rel_path.clone());

            for path in scanned.unreadable {
                arena.record_unreadable(path);
            }

            let mut subdir_blocks = 0_u64;
            let subdir_count = scanned.subdirs.len() as u64;
            let depth = arena.slots[item.slot].as_ref().map_or(0, |s| s.depth) + 1;

            for FoundDir {
                name,
                bytes,
                changed,
                fd,
            } in scanned.subdirs
            {
                let rel_path = if item.rel_path.as_os_str().is_empty() {
                    PathBuf::from(&name)
                } else {
                    item.rel_path.join(&name)
                };

                subdir_blocks = subdir_blocks.saturating_add(bytes);

                let child_slot = arena.alloc(DirSlot {
                    parent: Some(item.slot),
                    depth,
                    name,
                    bytes,
                    items: 0,
                    changed,
                    pending: 1,
                    is_scanning: true,
                    subdirs: Vec::new(),
                    files: Vec::new(),
                    folded: Folded::default(),
                });

                if let Some(parent) = arena.slots[item.slot].as_mut() {
                    parent.subdirs.push(child_slot);
                    parent.pending += 1;
                }

                if fd.is_some() {
                    opened_fds += 1;
                }

                new_pending.push(PendingDir {
                    slot: child_slot,
                    rel_path,
                    fd,
                });
            }

            if let Some(slot) = arena.slots[item.slot].as_mut() {
                slot.files = scanned.files;
                slot.folded.add(
                    scanned.direct_folded.count,
                    scanned.direct_folded.bytes,
                    scanned.direct_folded.items,
                );
            }

            arena.add_to_ancestors(
                Some(item.slot),
                scanned.self_bytes.saturating_add(subdir_blocks),
                scanned.self_items.saturating_add(subdir_count),
            );
            arena.finish_slot(item.slot);
        }

        if !new_pending.is_empty() {
            let mut queue = self.queue.lock();

            queue.open_fds += opened_fds;

            for pending in new_pending {
                queue.items.push_back(pending);
            }

            self.queue_ready.notify_all();
        }
    }

    fn scan_entries(
        &self,
        dir_fd: &OwnedFd,
        rel_path: &Path,
        buf: &mut [MaybeUninit<u8>],
    ) -> ScannedDir {
        let mut self_bytes = 0_u64;
        let mut self_items = 0_u64;
        let mut files: Vec<DirectFile> = Vec::new();
        let mut direct_folded = Folded::default();
        let mut subdirs = Vec::new();
        let mut unreadable = Vec::new();
        let mut raw = RawDir::new(dir_fd.as_fd(), buf);
        let mut can_keep_fd = self.queue.lock().open_fds < MAX_OPEN_QUEUED_FDS;

        while let Some(entry) = raw.next() {
            if self.stop.is_stopped() {
                break;
            }

            let Ok(entry) = entry else {
                unreadable.push(rel_path.to_path_buf());
                break;
            };
            let name_cstr = entry.file_name();

            if is_dot_or_dotdot(name_cstr) {
                continue;
            }

            let stat = match statat(dir_fd.as_fd(), name_cstr, AtFlags::SYMLINK_NOFOLLOW) {
                Ok(stat) => stat,

                Err(_) => {
                    unreadable.push(rel_path.join(OsStr::from_bytes(name_cstr.to_bytes())));
                    continue;
                }
            };

            if stat.st_dev != self.root_dev {
                continue;
            }

            let blocks = blocks_to_bytes(stat.st_blocks);
            let kind = FileType::from_raw_mode(stat.st_mode);

            if kind == FileType::Directory {
                let name = OsStr::from_bytes(name_cstr.to_bytes()).to_owned();
                let fd = if can_keep_fd {
                    match openat2(
                        dir_fd.as_fd(),
                        name_cstr,
                        DIR_FLAGS,
                        Mode::empty(),
                        SUBDIR_RESOLVE,
                    ) {
                        Ok(fd) => {
                            if subdirs.len() >= 16 {
                                can_keep_fd = false;
                            }

                            Some(fd)
                        }

                        Err(errno)
                            if errno == rustix::io::Errno::MFILE
                                || errno == rustix::io::Errno::NFILE =>
                        {
                            can_keep_fd = false;
                            None
                        }

                        Err(_) => {
                            unreadable.push(rel_path.join(&name));
                            continue;
                        }
                    }
                } else {
                    None
                };

                subdirs.push(FoundDir {
                    name,
                    bytes: blocks,
                    changed: stat.st_mtime,
                    fd,
                });
                continue;
            }

            let is_duplicate_link =
                stat.st_nlink > 1 && !self.hardlinks.insert(stat.st_dev, stat.st_ino);

            if is_duplicate_link {
                continue;
            }

            self_bytes = self_bytes.saturating_add(blocks);
            self_items = self_items.saturating_add(1);

            let name = OsStr::from_bytes(name_cstr.to_bytes()).to_owned();

            insert_direct_file(
                &mut files,
                &mut direct_folded,
                DirectFile {
                    name,
                    bytes: blocks,
                    changed: stat.st_mtime,
                },
            );
        }

        ScannedDir {
            self_bytes,
            self_items,
            files,
            direct_folded,
            subdirs,
            unreadable,
        }
    }
}

pub fn count_in_background(
    root: PathBuf,
    stop: Stop,
    mut on_update: impl FnMut(Snapshot) -> bool + Send + 'static,
) -> Result<(), CountError> {
    let walk = Walk::open(root, stop.clone())?;

    thread::spawn(move || {
        let workers = thread::available_parallelism()
            .map_or(4, |count| count.get())
            .clamp(2, 8);

        walk.queue.lock().active_workers = workers;

        let mut handles = Vec::with_capacity(workers);

        for _ in 0..workers {
            let walk = Arc::clone(&walk);

            handles.push(thread::spawn(move || walk.worker()));
        }

        loop {
            let done = {
                let mut queue = walk.queue.lock();

                if queue.active_workers == 0 {
                    true
                } else {
                    walk.finished.wait_for(&mut queue, BATCH_INTERVAL);
                    queue.active_workers == 0
                }
            };

            if done {
                break;
            }

            let snapshot = walk.snapshot(false, false);

            if !on_update(snapshot) {
                stop.stop();
                walk.queue_ready.notify_all();
                break;
            }
        }

        for handle in handles {
            let _ = handle.join();
        }

        let is_stopped = stop.is_stopped();
        let final_snapshot = walk.snapshot(!is_stopped, is_stopped);

        let _ = on_update(final_snapshot);
    });

    Ok(())
}

#[cfg(test)]
pub fn count_sync(root: &Path, stop: &Stop) -> Result<Snapshot, CountError> {
    let (sender, receiver) = std::sync::mpsc::channel();

    count_in_background(root.to_path_buf(), stop.clone(), move |snapshot| {
        let done = snapshot.is_done || snapshot.is_stopped;
        let _ = sender.send(snapshot);
        !done
    })?;

    let mut last = Snapshot::default();

    while let Ok(snapshot) = receiver.recv() {
        let finished = snapshot.is_done || snapshot.is_stopped;

        last = snapshot;

        if finished {
            break;
        }
    }

    Ok(last)
}

fn blocks_to_bytes(blocks: i64) -> u64 {
    blocks.max(0).cast_unsigned().saturating_mul(BLOCK_BYTES)
}

fn is_dot_or_dotdot(name: &CStr) -> bool {
    matches!(name.to_bytes(), b"." | b"..")
}

fn insert_direct_file(files: &mut Vec<DirectFile>, folded: &mut Folded, file: DirectFile) {
    if files.len() < MAX_DIRECT_FILES {
        files.push(file);
        return;
    }

    let smallest = files
        .iter()
        .enumerate()
        .min_by(|(_, one), (_, other)| {
            one.bytes
                .cmp(&other.bytes)
                .then_with(|| other.name.cmp(&one.name))
        })
        .map(|(idx, _)| idx);

    if let Some(idx) = smallest {
        let ordering = file
            .bytes
            .cmp(&files[idx].bytes)
            .then_with(|| files[idx].name.cmp(&file.name));

        if ordering == Ordering::Greater {
            let evicted = std::mem::replace(&mut files[idx], file);

            folded.add(1, evicted.bytes, 1);
            return;
        }
    }

    folded.add(1, file.bytes, 1);
}

fn remove_recursive(node: &mut Node, trail: &[OsString], name: &OsStr) -> Option<Node> {
    if let Some((first, rest)) = trail.split_first() {
        let child = node
            .children
            .iter_mut()
            .find(|child| child.is_folder && &child.name == first)?;
        let removed = remove_recursive(child, rest, name)?;

        node.bytes = node.bytes.saturating_sub(removed.bytes);
        node.items = node
            .items
            .saturating_sub(removed.items.saturating_add(u64::from(removed.is_folder)));
        return Some(removed);
    }

    let position = node.children.iter().position(|child| child.name == name)?;
    let removed = node.children.remove(position);

    node.bytes = node.bytes.saturating_sub(removed.bytes);
    node.items = node
        .items
        .saturating_sub(removed.items.saturating_add(u64::from(removed.is_folder)));
    Some(removed)
}

fn insert_recursive(node: &mut Node, trail: &[OsString], child: Node) -> bool {
    let delta_bytes = child.bytes;
    let delta_items = child.items.saturating_add(u64::from(child.is_folder));

    if let Some((first, rest)) = trail.split_first() {
        let Some(next) = node
            .children
            .iter_mut()
            .find(|entry| entry.is_folder && &entry.name == first)
        else {
            return false;
        };

        if insert_recursive(next, rest, child) {
            node.bytes = node.bytes.saturating_add(delta_bytes);
            node.items = node.items.saturating_add(delta_items);
            node.sort_children();
            return true;
        }

        return false;
    }

    node.children.push(child);
    node.bytes = node.bytes.saturating_add(delta_bytes);
    node.items = node.items.saturating_add(delta_items);
    node.sort_children();
    true
}

#[cfg(test)]
mod tests {
    use std::{
        env,
        ffi::OsString,
        fs::{self, Permissions},
        os::unix::fs::{MetadataExt, PermissionsExt, symlink},
        path::{Path, PathBuf},
        process,
        sync::atomic::{AtomicUsize, Ordering},
        time::Instant,
    };

    use super::{Stop, blocks_to_bytes, count_in_background, count_sync};

    static COUNTER: AtomicUsize = AtomicUsize::new(0);

    struct Scratch(PathBuf);

    impl Scratch {
        fn new(label: &str) -> Self {
            let id = COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = env::temp_dir().join(format!("vde-space-{label}-{}-{id}", process::id()));

            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            restore_permissions(&self.0);

            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn restore_permissions(path: &Path) {
        let _ = fs::set_permissions(path, Permissions::from_mode(0o755));

        if let Ok(entries) = fs::read_dir(path) {
            for entry in entries.flatten() {
                let path = entry.path();

                if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                    restore_permissions(&path);
                }
            }
        }
    }

    #[test]
    fn files_are_measured_by_blocks_and_hard_links_are_counted_once() {
        let scratch = Scratch::new("hardlinks");
        let data = vec![0x42_u8; 64 * 1024];
        let original = scratch.path().join("original.bin");
        let linked = scratch.path().join("linked.bin");

        fs::write(&original, &data).unwrap();
        fs::hard_link(&original, &linked).unwrap();

        let expected = blocks_to_bytes(fs::symlink_metadata(&original).unwrap().blocks() as i64);
        let root_blocks =
            blocks_to_bytes(fs::symlink_metadata(scratch.path()).unwrap().blocks() as i64);
        let snapshot = count_sync(scratch.path(), &Stop::new()).unwrap();

        assert!(snapshot.is_done);
        assert!(!snapshot.is_stopped);
        assert_eq!(snapshot.root.bytes, root_blocks + expected);
        assert_eq!(snapshot.root.items, 1);
    }

    #[test]
    fn symlinks_to_folders_and_files_are_never_followed() {
        let scratch = Scratch::new("symlinks");
        let outside = Scratch::new("outside");

        fs::write(outside.path().join("huge.bin"), vec![1_u8; 256 * 1024]).unwrap();
        symlink(outside.path(), scratch.path().join("escape-dir")).unwrap();
        symlink(
            outside.path().join("huge.bin"),
            scratch.path().join("escape-file"),
        )
        .unwrap();
        symlink(scratch.path(), scratch.path().join("loop")).unwrap();

        let snapshot = count_sync(scratch.path(), &Stop::new()).unwrap();

        assert!(snapshot.is_done);
        assert!(
            snapshot.root.bytes < 64 * 1024,
            "got {}",
            snapshot.root.bytes
        );
        assert!(snapshot.unreadable.count == 0);
    }

    #[test]
    fn unreadable_folders_are_counted_and_named_without_stalling() {
        let scratch = Scratch::new("unreadable");
        let locked = scratch.path().join("secret");
        let open = scratch.path().join("open");

        fs::create_dir(&locked).unwrap();
        fs::create_dir(&open).unwrap();
        fs::write(locked.join("hidden.bin"), vec![9_u8; 16 * 1024]).unwrap();
        fs::write(open.join("visible.bin"), vec![9_u8; 32 * 1024]).unwrap();
        fs::set_permissions(&locked, Permissions::from_mode(0o000)).unwrap();

        let snapshot = count_sync(scratch.path(), &Stop::new()).unwrap();

        assert!(snapshot.is_done);
        assert_eq!(snapshot.unreadable.count, 1);
        assert_eq!(snapshot.unreadable.names, [PathBuf::from("secret")]);
        assert!(snapshot.root.at(&[OsString::from("open")]).unwrap().bytes >= 32 * 1024);
    }

    #[test]
    fn many_small_direct_files_are_folded_so_memory_stays_bounded() {
        let scratch = Scratch::new("folded");

        for i in 0..200 {
            let name = scratch.path().join(format!("file-{i:03}.dat"));
            let size = if i == 0 { 64 * 1024 } else { 4096 };

            fs::write(name, vec![1_u8; size]).unwrap();
        }

        let snapshot = count_sync(scratch.path(), &Stop::new()).unwrap();

        assert!(snapshot.is_done);
        assert_eq!(snapshot.root.items, 200);
        assert!(snapshot.root.children.len() <= 64);
        assert!(snapshot.root.folded.count >= 136);
        assert_eq!(snapshot.root.children[0].shown, "file-000.dat");
    }

    #[test]
    fn a_scan_can_be_stopped_early() {
        let scratch = Scratch::new("stop");

        for dir in 0..20 {
            let folder = scratch.path().join(format!("d{dir}"));

            fs::create_dir(&folder).unwrap();

            for file in 0..20 {
                fs::write(folder.join(format!("f{file}")), b"x").unwrap();
            }
        }

        let stop = Stop::new();

        stop.stop();

        let snapshot = count_sync(scratch.path(), &stop).unwrap();

        assert!(snapshot.is_stopped);
        assert!(!snapshot.is_done);
    }

    #[test]
    fn removing_and_restoring_a_node_keeps_ancestor_totals_exact() {
        let scratch = Scratch::new("remove");
        let sub = scratch.path().join("videos");

        fs::create_dir(&sub).unwrap();
        fs::write(sub.join("film.bin"), vec![7_u8; 32 * 1024]).unwrap();

        let mut snapshot = count_sync(scratch.path(), &Stop::new()).unwrap();

        let before_bytes = snapshot.root.bytes;
        let before_items = snapshot.root.items;

        let removed = snapshot
            .root
            .remove_at(
                &[OsString::from("videos")],
                OsString::from("film.bin").as_os_str(),
            )
            .unwrap();

        assert_eq!(snapshot.root.bytes, before_bytes - removed.bytes);
        assert_eq!(snapshot.root.items, before_items - 1);

        assert!(
            snapshot
                .root
                .insert_at(&[OsString::from("videos")], removed)
        );
        assert_eq!(snapshot.root.bytes, before_bytes);
        assert_eq!(snapshot.root.items, before_items);
    }

    #[test]
    fn counting_reports_batches_on_background_threads() {
        let scratch = Scratch::new("batches");

        fs::write(scratch.path().join("a.bin"), vec![1_u8; 8192]).unwrap();

        let (sender, receiver) = std::sync::mpsc::channel();

        count_in_background(scratch.path().to_path_buf(), Stop::new(), move |snapshot| {
            let done = snapshot.is_done;
            let _ = sender.send(snapshot);
            !done
        })
        .unwrap();

        let final_snapshot = receiver.into_iter().last().unwrap();

        assert!(final_snapshot.is_done);
        assert_eq!(final_snapshot.root.items, 1);
    }

    #[test]
    #[ignore = "measures 200,000 files in TMPDIR"]
    fn two_hundred_thousand_files_are_counted_quickly_with_bounded_tree() {
        const DIRS: usize = 200;
        const FILES_PER_DIR: usize = 1000;

        let scratch = Scratch::new("bench-200k");

        for dir in 0..DIRS {
            let folder = scratch.path().join(format!("dir-{dir:03}"));

            fs::create_dir(&folder).unwrap();

            for file in 0..FILES_PER_DIR {
                fs::File::create(folder.join(format!("f-{file:04}"))).unwrap();
            }
        }

        let started = Instant::now();
        let snapshot = count_sync(scratch.path(), &Stop::new()).unwrap();
        let elapsed = started.elapsed();

        eprintln!(
            "200,000 files counted in {:.1} ms (root children: {}, folded: {})",
            elapsed.as_secs_f64() * 1000.0,
            snapshot.root.children.len(),
            snapshot.root.folded.count,
        );

        assert!(snapshot.is_done);
        assert_eq!(snapshot.root.items, (DIRS + DIRS * FILES_PER_DIR) as u64);
        assert!(snapshot.root.children.len() <= 48);
    }
}
