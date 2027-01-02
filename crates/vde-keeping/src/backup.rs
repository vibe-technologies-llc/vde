use std::{
    collections::HashMap,
    ffi::OsStr,
    fs, io,
    num::NonZero,
    os::{
        fd::OwnedFd,
        unix::ffi::{OsStrExt, OsStringExt},
    },
    path::{Path, PathBuf},
    sync::{
        Arc,
        mpsc::{SyncSender, sync_channel},
    },
    thread,
};

use parking_lot::Mutex;
use rustix::{
    fs::{
        AtFlags, CWD, Dir, FileType, Mode, OFlags, Stat, fstat, major, minor, openat, readlinkat,
        statat,
    },
    io::Errno,
    system::uname,
};
use vde_packing::Level;

use crate::{
    bounds::{
        DEEPEST, LONGEST_NAME, LONGEST_PATH, MOST_IN_A_LISTING, MOST_LISTED_AT_ONCE, MOST_TAGS,
    },
    btrfs::Frozen,
    catalogue::Catalogue,
    claims::{Settled, Standing},
    clock::Clock,
    cutting::Cuts,
    error::{Error, Lengthy, Result},
    exclude::{Candidate, ExcludedEntry, ExclusionReason, Exclusions},
    ids::SnapshotId,
    keys::{Keys, PieceKind},
    listing::{Attributes, Node, Sort, Span, found},
    pack::PieceRef,
    packer::{Packed, Packer},
    pieces::Pieces,
    reading::{Files, Job, Read, Waits, reads_files},
    records::{Retirements, SnapshotData, SnapshotSummary},
    sealed::Sealed,
    source::{FOLDER, attributes_at, attributes_of, is_of_the_whole_source, node_of, opened},
    store::Store,
    wire::Writer,
};

#[derive(Clone, Debug)]
pub struct BackupOptions {
    pub exclusions: Exclusions,
    pub cross_filesystems: bool,
    pub use_btrfs_snapshot: bool,
    pub compression: Level,
    pub threads: usize,
    pub parent: Option<SnapshotId>,
    pub tags: Vec<String>,
    pub hostname: Option<Vec<u8>>,
    pub recorded_root: Option<Vec<u8>>,
    pub max_file_retries: usize,
    #[doc(hidden)]
    pub clock: Clock,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkipReason {
    Socket,
    Disappeared,
    UnknownFileType,
    Unreadable { kind: io::ErrorKind },
    AttributesUnreadable { kind: io::ErrorKind },
    TooDeep,
    TooLarge,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkippedEntry {
    pub path: PathBuf,
    pub reason: SkipReason,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackupReport {
    pub snapshot_id: SnapshotId,
    pub parent: Option<SnapshotId>,
    pub files_count: u64,
    pub unchanged_files_count: u64,
    pub dirs_count: u64,
    pub logical_bytes: u64,
    pub new_stored_bytes: u64,
    pub used_btrfs_snapshot: bool,
    pub changed_while_reading: Vec<PathBuf>,
    pub excluded: Vec<ExcludedEntry>,
    pub skipped: Vec<SkippedEntry>,
}

struct Source {
    frozen: Option<Frozen>,
    root: PathBuf,
    recorded: SnapshotData,
}

#[derive(Default)]
struct Seen {
    summary: SnapshotSummary,
    unchanged: u64,
    changed_while_reading: Vec<PathBuf>,
    excluded: Vec<ExcludedEntry>,
    skipped: Vec<SkippedEntry>,
}

struct Walk<'a, S: ?Sized> {
    keys: &'a Keys,
    packer: &'a Packer<'a, S>,
    standing: &'a Standing<'a, S>,
    options: &'a BackupOptions,
    source: &'a Source,
    before: Option<&'a Pieces<'a, S>>,
    files: &'a Files<'a, S>,
    jobs: SyncSender<Job>,
    links: HashMap<(u64, u64), Waits>,
    devices: Vec<u64>,
    path: PathBuf,
    seen: Seen,
}

struct Folder<'a> {
    fd: &'a Arc<OwnedFd>,
    before: Option<&'a Node>,
    depth: usize,
    is_hidden: bool,
}

struct Found {
    name: Vec<u8>,
    stat: Stat,
    what: What,
}

enum What {
    Known(Box<Node>),
    Read(Waits),
    Folder(Listed),
}

struct Listed {
    node: Node,
    weight: u64,
}

impl Default for BackupOptions {
    fn default() -> Self {
        Self {
            exclusions: Exclusions::with_defaults(),
            cross_filesystems: false,
            use_btrfs_snapshot: true,
            compression: Level::Normal,
            threads: thread::available_parallelism()
                .map_or(1, NonZero::get)
                .min(8),
            parent: None,
            tags: Vec::new(),
            hostname: None,
            recorded_root: None,
            max_file_retries: 3,
            clock: Clock::default(),
        }
    }
}

pub fn run<S: Store + ?Sized>(
    store: &S,
    keys: &Keys,
    source_root: &Path,
    options: &BackupOptions,
) -> Result<BackupReport> {
    const ATTEMPTS: usize = 5;

    let source = Source::of(source_root, options)?;

    for _ in 0..ATTEMPTS {
        let (standing, retirements) = Standing::takes(store, keys, &options.clock)?;

        match attempt(store, keys, &source, options, &standing, &retirements) {
            Ok((Settled::Kept, report)) => {
                standing.lets_go();
                return Ok(report);
            }

            Ok((Settled::KeptButNotListed, report)) => return Ok(report),
            Ok((Settled::OverrunByAThinning, _)) => standing.lets_go(),

            Err(error) => {
                standing.lets_go();
                return Err(error);
            }
        }
    }

    Err(Error::OverrunByThinning { attempts: ATTEMPTS })
}

fn attempt<S: Store + ?Sized>(
    store: &S,
    keys: &Keys,
    source: &Source,
    options: &BackupOptions,
    standing: &Standing<'_, S>,
    retirements: &Retirements,
) -> Result<(Settled, BackupReport)> {
    let catalogue = Arc::new(Catalogue::load(store, keys, retirements)?);
    let pieces = Pieces::of(store, keys, Arc::clone(&catalogue));
    let parent = parent_of(store, keys, &source.recorded, options.parent)?;
    let packer = Packer::new(store, keys, options.compression, catalogue, Some(standing))?;
    let started = options.clock.now();

    let (top, seen) = walked(
        keys,
        &packer,
        standing,
        options,
        source,
        parent.as_ref().map(|(_, parent)| (&pieces, &parent.top)),
    )?;
    let Packed {
        stored_bytes,
        relied_on,
        ..
    } = packer.finishes()?;
    let parent = parent.map(|(id, _)| id);
    let snapshot_id = SnapshotId::random()?;

    let snapshot = SnapshotData {
        created_at_ns: started,
        finished_at_ns: options.clock.now(),
        parent,
        summary: SnapshotSummary {
            new_stored_bytes: stored_bytes,
            changed_while_reading_count: seen.changed_while_reading.len() as u64,
            unreadable_count: seen
                .skipped
                .iter()
                .filter(|entry| entry.reason.is_a_loss())
                .count() as u64,
            used_btrfs_snapshot: source.frozen.is_some(),
            ..seen.summary
        },
        top,
        ..source.recorded.clone()
    };
    let settled = standing.keeps(snapshot_id, &snapshot, &relied_on)?;

    Ok((
        settled,
        BackupReport {
            snapshot_id,
            parent,
            files_count: snapshot.summary.files_count,
            unchanged_files_count: seen.unchanged,
            dirs_count: snapshot.summary.dirs_count,
            logical_bytes: snapshot.summary.logical_bytes,
            new_stored_bytes: stored_bytes,
            used_btrfs_snapshot: snapshot.summary.used_btrfs_snapshot,
            changed_while_reading: seen.changed_while_reading,
            excluded: seen.excluded,
            skipped: seen.skipped,
        },
    ))
}

fn parent_of<S: Store + ?Sized>(
    store: &S,
    keys: &Keys,
    recorded: &SnapshotData,
    named: Option<SnapshotId>,
) -> Result<Option<(SnapshotId, SnapshotData)>> {
    if let Some(id) = named {
        return match SnapshotData::got(store, keys, id) {
            Ok(parent) => Ok(Some((id, parent))),
            Err(error) if error.is_gone() => Err(Error::MissingSnapshot { snapshot_id: id }),
            Err(error) => Err(error),
        };
    }

    let mut newest: Option<(SnapshotId, SnapshotData)> = None;

    for id in SnapshotId::listed(store)? {
        let snapshot = match SnapshotData::got(store, keys, id) {
            Ok(snapshot) => snapshot,
            Err(error) if error.is_of_the_contents() => continue,
            Err(error) => return Err(error),
        };

        if snapshot.is_of_the_same_series(recorded)
            && newest
                .as_ref()
                .is_none_or(|(_, newest)| newest.created_at_ns < snapshot.created_at_ns)
        {
            newest = Some((id, snapshot));
        }
    }

    Ok(newest)
}

fn walked<S: Store + ?Sized>(
    keys: &Keys,
    packer: &Packer<'_, S>,
    standing: &Standing<'_, S>,
    options: &BackupOptions,
    source: &Source,
    before: Option<(&Pieces<'_, S>, &Node)>,
) -> Result<(Node, Seen)> {
    const DEEP_STACK: usize = 64 << 20;

    let threads = options.threads.clamp(1, 64);
    let files = &Files::new(packer, keys.cuts(), options.max_file_retries);

    let walked = thread::scope(|scope| {
        let (jobs, waiting) = sync_channel(2 * threads);
        let waiting = Arc::new(Mutex::new(waiting));

        for _ in 0..threads {
            let waiting = Arc::clone(&waiting);

            thread::Builder::new()
                .name("keeping files".to_owned())
                .spawn_scoped(scope, move || reads_files(files, &waiting))
                .map_err(|source| Error::Thread { source })?;
        }

        drop(waiting);
        thread::Builder::new()
            .name("keeping folders".to_owned())
            .stack_size(DEEP_STACK)
            .spawn_scoped(scope, move || {
                Walk {
                    keys,
                    packer,
                    standing,
                    options,
                    source,
                    before: before.map(|(pieces, _)| pieces),
                    files,
                    jobs,
                    links: HashMap::new(),
                    devices: Vec::new(),
                    path: PathBuf::new(),
                    seen: Seen::default(),
                }
                .whole(before.map(|(_, top)| top))
            })
            .map_err(|source| Error::Thread { source })?
            .join()
            .map_err(|_| Error::WorkerGone)?
    });

    walked.map_err(|error| files.failure().unwrap_or(error))
}

impl SkipReason {
    const fn is_a_loss(self) -> bool {
        !matches!(self, Self::Socket | Self::Disappeared)
    }

    fn of(errno: Errno) -> Self {
        match errno {
            Errno::NOENT => Self::Disappeared,
            errno => Self::Unreadable {
                kind: io::Error::from(errno).kind(),
            },
        }
    }
}

impl Source {
    fn of(source_root: &Path, options: &BackupOptions) -> Result<Self> {
        let root =
            fs::canonicalize(source_root).map_err(|source| Error::fs_io(source_root, source))?;

        if !root.is_dir() {
            return Err(Error::NotADirectory { path: root });
        }

        let hostname = options
            .hostname
            .clone()
            .unwrap_or_else(|| uname().nodename().to_bytes().to_vec());
        let recorded_root = options
            .recorded_root
            .clone()
            .unwrap_or_else(|| root.clone().into_os_string().into_vec());

        within(Lengthy::Hostname, hostname.len(), LONGEST_NAME)?;
        within(Lengthy::Root, recorded_root.len(), LONGEST_PATH)?;
        within(Lengthy::Tags, options.tags.len(), MOST_TAGS)?;

        for tag in &options.tags {
            within(Lengthy::Tag, tag.len(), LONGEST_NAME)?;
        }

        let may_be_frozen = options.use_btrfs_snapshot && !options.cross_filesystems;
        let stat =
            statat(CWD, &root, AtFlags::empty()).map_err(|errno| Error::fs_io(&root, errno))?;

        Ok(Self {
            frozen: may_be_frozen.then(|| Frozen::of(&root)).flatten(),
            recorded: SnapshotData {
                created_at_ns: 0,
                finished_at_ns: 0,
                computer: this_computer(),
                hostname,
                root: recorded_root,
                parent: None,
                tags: options.tags.clone(),
                summary: SnapshotSummary::default(),
                top: node_of(
                    &stat,
                    TOP,
                    Sort::Folder {
                        listing: Vec::new(),
                    },
                    Vec::new(),
                ),
            },
            root,
        })
    }

    fn folder(&self) -> &Path {
        self.frozen
            .as_ref()
            .map_or(self.root.as_path(), Frozen::folder)
    }

    fn is_elsewhere(&self, path: &Path, stat: &Stat) -> bool {
        self.frozen
            .as_ref()
            .is_some_and(|frozen| frozen.is_elsewhere(path, stat))
    }
}

const TOP: &[u8] = b"top";

const fn within(what: Lengthy, found: usize, limit: usize) -> Result<()> {
    if found > limit {
        Err(Error::TooLong { what, limit })
    } else {
        Ok(())
    }
}

fn this_computer() -> [u8; 16] {
    let id = fs::read("/etc/machine-id").unwrap_or_default();
    let named = blake3::derive_key("vde-keeping v1 computer", id.trim_ascii());
    let mut computer = [0; 16];

    computer.copy_from_slice(&named[..16]);
    computer
}

fn is_a_hidden_name(name: &[u8]) -> bool {
    name.starts_with(b".")
}

impl<S: Store + ?Sized> Walk<'_, S> {
    fn whole(mut self, before: Option<&Node>) -> Result<(Node, Seen)> {
        let root = self.source.folder().to_path_buf();
        let whole = |errno| Error::fs_io(&root, errno);

        let fd = openat(
            CWD,
            &root,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map(Arc::new)
        .map_err(whole)?;
        let stat = fstat(&fd).map_err(whole)?;
        let is_hidden = self
            .source
            .root
            .file_name()
            .is_some_and(|name| is_a_hidden_name(name.as_bytes()));

        self.devices.push(stat.st_dev);

        let listed = self.folder(
            &Folder {
                fd: &fd,
                before,
                depth: 0,
                is_hidden,
            },
            TOP,
            &stat,
        )?;

        Ok((listed.node, self.seen))
    }

    fn folder(&mut self, folder: &Folder<'_>, name: &[u8], stat: &Stat) -> Result<Listed> {
        self.standing.beats()?;
        self.seen.summary.dirs_count += 1;

        let before = self.nodes_before(folder.before)?;
        let mut entries = Vec::new();

        for name in self.names(folder)? {
            self.path.push(OsStr::from_bytes(&name));

            let found = self.finds(folder, name, &before);

            self.path.pop();
            entries.extend(found?);
        }

        let mut listing = Listing::default();

        for entry in entries {
            self.path.push(OsStr::from_bytes(&entry.name));

            let listed = self.settles(folder, entry);

            if let Ok(Some(listed)) = &listed
                && !listing.takes(listed)
            {
                self.skips(SkipReason::TooLarge);
            }

            self.path.pop();
            listed?;
        }

        let weight = listing.weight();
        let listing = self.keeps_listing(&listing.writer.into_bytes())?;

        Ok(Listed {
            node: self.node_of_folder(folder, name, stat, listing)?,
            weight,
        })
    }

    fn node_of_folder(
        &mut self,
        folder: &Folder<'_>,
        name: &[u8],
        stat: &Stat,
        listing: Vec<PieceRef>,
    ) -> Result<Node> {
        let attributes = self.attributes(attributes_of(folder.fd))?;
        let mut node = node_of(stat, name, Sort::Folder { listing }, attributes);

        if let Some(before) = folder.before
            && (before.ctime, before.mtime, before.inode) == (node.ctime, node.mtime, node.inode)
        {
            node.atime = before.atime;
        }

        Ok(node)
    }

    fn nodes_before(&self, before: Option<&Node>) -> Result<Vec<Node>> {
        let (Some(pieces), Some(Sort::Folder { listing })) =
            (self.before, before.map(|node| &node.sort))
        else {
            return Ok(Vec::new());
        };

        match pieces.listing(listing) {
            Err(error) if error.is_of_the_contents() => Ok(Vec::new()),
            settled => settled,
        }
    }

    fn names(&mut self, folder: &Folder<'_>) -> Result<Vec<Vec<u8>>> {
        let mut names = Vec::new();

        let listed = Dir::read_from(folder.fd).and_then(|entries| {
            for entry in entries {
                let name = entry?.file_name().to_bytes().to_vec();

                if name != b"." && name != b".." {
                    names.push(name);
                }
            }

            Ok(())
        });

        if let Err(errno) = listed {
            self.misses(errno)?;
        }

        names.sort_unstable();
        names.dedup();
        Ok(names)
    }

    fn finds(
        &mut self,
        folder: &Folder<'_>,
        name: Vec<u8>,
        before: &[Node],
    ) -> Result<Option<Found>> {
        let stat = match statat(folder.fd, name.as_slice(), AtFlags::SYMLINK_NOFOLLOW) {
            Ok(stat) => stat,

            Err(errno) => {
                self.misses(errno)?;
                return Ok(None);
            }
        };
        let sort = FileType::from_raw_mode(stat.st_mode);

        if sort == FileType::Directory {
            return self.finds_folder(folder, name, stat, before);
        }

        if let Some(reason) = self.options.exclusions.leaves_out(&Candidate {
            path: &self.path,
            is_in_a_hidden_folder: folder.is_hidden,
            above: folder.fd,
            folder: None,
            store_id: self.keys.store_id(),
        }) {
            self.leaves_out(reason);
            return Ok(None);
        }

        if sort == FileType::RegularFile {
            let what = self.finds_file(folder, &name, &stat, found(before, &name))?;

            return Ok(Some(Found { name, stat, what }));
        }

        let node = self.node_of_another(folder, &name, &stat, sort)?;

        Ok(node.map(|node| Found {
            name,
            stat,
            what: What::Known(Box::new(node)),
        }))
    }

    fn finds_folder(
        &mut self,
        folder: &Folder<'_>,
        name: Vec<u8>,
        stat: Stat,
        before: &[Node],
    ) -> Result<Option<Found>> {
        let is_elsewhere =
            stat.st_dev != self.devices[0] || self.source.is_elsewhere(&self.path, &stat);

        if is_elsewhere && !self.options.cross_filesystems {
            self.leaves_out(ExclusionReason::OtherFilesystem);
            return Ok(None);
        }

        if folder.depth == DEEPEST {
            self.skips(SkipReason::TooDeep);
            return Ok(None);
        }

        let fd = match opened(folder.fd, &name, FOLDER) {
            Ok(fd) => fd,

            Err(errno) => {
                self.misses(errno)?;
                return Ok(None);
            }
        };

        if let Some(reason) = self.options.exclusions.leaves_out(&Candidate {
            path: &self.path,
            is_in_a_hidden_folder: folder.is_hidden,
            above: folder.fd,
            folder: Some(&fd),
            store_id: self.keys.store_id(),
        }) {
            self.leaves_out(reason);
            return Ok(None);
        }

        let below = Folder {
            fd: &Arc::new(fd),
            before: found(before, &name),
            depth: folder.depth + 1,
            is_hidden: folder.is_hidden || is_a_hidden_name(&name),
        };
        let listed = self.folder(&below, &name, &stat)?;

        Ok(Some(Found {
            name,
            stat,
            what: What::Folder(listed),
        }))
    }

    fn finds_file(
        &mut self,
        folder: &Folder<'_>,
        name: &[u8],
        stat: &Stat,
        before: Option<&Node>,
    ) -> Result<What> {
        if let Some(before) = before
            && is_unchanged(before, stat)
            && self.has_all_of(before)
        {
            self.seen.unchanged += 1;
            return Ok(What::Known(Box::new(Node {
                name: name.to_vec(),
                ..before.clone()
            })));
        }

        let linked = (stat.st_nlink > 1).then_some((stat.st_dev, stat.st_ino));

        if let Some(waits) = linked.and_then(|linked| self.links.get(&linked)) {
            return Ok(What::Read(waits.clone()));
        }

        let waits = self.reads(folder, name)?;

        if let Some(linked) = linked {
            self.links.insert(linked, waits.clone());
        }

        Ok(What::Read(waits))
    }

    fn reads(&self, folder: &Folder<'_>, name: &[u8]) -> Result<Waits> {
        let (job, waits) = Job::new(Arc::clone(folder.fd), name.to_vec());

        if self.files.have_failed() {
            return Err(Error::WorkerGone);
        }

        self.jobs.send(job).map_err(|_| Error::WorkerGone)?;
        Ok(waits)
    }

    fn has_all_of(&self, node: &Node) -> bool {
        let Sort::File { spans, .. } = &node.sort else {
            return false;
        };

        spans.iter().all(|span| match span {
            Span::Piece(piece) => self.packer.has(*piece),
            Span::Hole { .. } => true,
        })
    }

    fn settles(&mut self, folder: &Folder<'_>, entry: Found) -> Result<Option<Listed>> {
        let node = match entry.what {
            What::Folder(listed) => return Ok(Some(listed)),
            What::Known(node) => *node,

            What::Read(waits) => match self.settled_file(folder, &entry.name, &waits)? {
                Some(node) => node,
                None => return Ok(None),
            },
        };
        let node = self.linked(node, &entry.stat);

        match &node.sort {
            Sort::File { size, .. } => {
                self.seen.summary.files_count += 1;
                self.seen.summary.logical_bytes += size;
            }

            _ => self.seen.summary.others_count += 1,
        }

        if node.has_changed_while_read() {
            self.seen.changed_while_reading.push(self.path.clone());
        }

        Ok(Some(Listed { node, weight: 0 }))
    }

    fn settled_file(
        &mut self,
        folder: &Folder<'_>,
        name: &[u8],
        waits: &Waits,
    ) -> Result<Option<Node>> {
        let mut read = waits.settled()?;

        if matches!(
            *read,
            Read::Missed {
                errno: Errno::NOENT
            }
        ) {
            read = self.reads(folder, name)?.settled()?;
        }

        match &*read {
            Read::Kept {
                node,
                unread_attributes,
            } => {
                if let Some(errno) = unread_attributes {
                    self.attributes(Err(*errno))?;
                }

                Ok(Some(Node {
                    name: name.to_vec(),
                    ..node.clone()
                }))
            }

            Read::Missed { errno } => {
                self.misses(*errno)?;
                Ok(None)
            }

            Read::NoFile => {
                self.skips(SkipReason::Disappeared);
                Ok(None)
            }
        }
    }

    fn linked(&mut self, mut node: Node, stat: &Stat) -> Node {
        if let Sort::File { link, .. } = &mut node.sort {
            *link = if stat.st_nlink > 1 {
                let device = self.number_of(stat.st_dev);

                node.inode ^ device.rotate_right(8)
            } else {
                0
            };
        }

        node
    }

    fn number_of(&mut self, device: u64) -> u64 {
        let known = self.devices.iter().position(|known| *known == device);

        known.unwrap_or_else(|| {
            self.devices.push(device);
            self.devices.len() - 1
        }) as u64
    }

    fn node_of_another(
        &mut self,
        folder: &Folder<'_>,
        name: &[u8],
        stat: &Stat,
        sort: FileType,
    ) -> Result<Option<Node>> {
        let sort = match sort {
            FileType::Symlink => match readlinkat(folder.fd, name, Vec::new()) {
                Ok(target) => Sort::Symlink {
                    target: target.into_bytes(),
                },

                Err(errno) => {
                    self.misses(errno)?;
                    return Ok(None);
                }
            },

            FileType::Fifo => Sort::Fifo,

            FileType::CharacterDevice => Sort::CharDevice {
                major: major(stat.st_rdev),
                minor: minor(stat.st_rdev),
            },

            FileType::BlockDevice => Sort::BlockDevice {
                major: major(stat.st_rdev),
                minor: minor(stat.st_rdev),
            },

            FileType::Socket => {
                self.skips(SkipReason::Socket);
                return Ok(None);
            }

            _ => {
                self.skips(SkipReason::UnknownFileType);
                return Ok(None);
            }
        };
        let attributes = self.attributes(attributes_at(folder.fd, name))?;

        Ok(Some(node_of(stat, name, sort, attributes)))
    }

    fn attributes(&mut self, read: std::result::Result<Attributes, Errno>) -> Result<Attributes> {
        match read {
            Ok(attributes) => Ok(attributes),
            Err(Errno::NOENT) => Ok(Vec::new()),
            Err(errno) if is_of_the_whole_source(errno) => Err(self.failed(errno)),

            Err(errno) => {
                self.skips(SkipReason::AttributesUnreadable {
                    kind: io::Error::from(errno).kind(),
                });
                Ok(Vec::new())
            }
        }
    }

    fn keeps_listing(&self, bytes: &[u8]) -> Result<Vec<PieceRef>> {
        let mut at = 0;

        Cuts::OF_LISTINGS
            .of(bytes, self.keys.cuts(), true)
            .into_iter()
            .map(|length| {
                let piece = &bytes[at..at + length];

                at += length;
                self.packer.keeps(PieceKind::Listing, piece)
            })
            .collect()
    }

    fn failed(&self, errno: Errno) -> Error {
        Error::fs_io(self.source.folder().join(&self.path), errno)
    }

    fn misses(&mut self, errno: Errno) -> Result<()> {
        if is_of_the_whole_source(errno) || self.path.as_os_str().is_empty() {
            return Err(self.failed(errno));
        }

        self.skips(SkipReason::of(errno));
        Ok(())
    }

    fn skips(&mut self, reason: SkipReason) {
        self.seen.skipped.push(SkippedEntry {
            path: self.path.clone(),
            reason,
        });
    }

    fn leaves_out(&mut self, reason: ExclusionReason) {
        self.seen.excluded.push(ExcludedEntry {
            path: self.path.clone(),
            reason,
        });
    }
}

#[derive(Default)]
struct Listing {
    writer: Writer,
    heaviest: u64,
}

impl Listing {
    fn takes(&mut self, listed: &Listed) -> bool {
        let mut writer = Writer::default();

        listed.node.written(&mut writer);

        let node = writer.into_bytes();
        let length = (self.writer.len() + node.len()) as u64;
        let heaviest = self.heaviest.max(listed.weight);

        if length > MOST_IN_A_LISTING || length + heaviest > MOST_LISTED_AT_ONCE {
            return false;
        }

        self.heaviest = heaviest;
        self.writer.raw(&node);
        true
    }

    const fn weight(&self) -> u64 {
        self.heaviest + self.writer.len() as u64
    }
}

fn is_unchanged(before: &Node, stat: &Stat) -> bool {
    let Sort::File { size, .. } = &before.sort else {
        return false;
    };
    let now = node_of(stat, &before.name, Sort::Fifo, Vec::new());

    before.is_settled()
        && i64::try_from(*size) == Ok(stat.st_size)
        && (before.mtime, before.ctime, before.inode) == (now.mtime, now.ctime, now.inode)
        && (before.mode, before.uid, before.gid) == (now.mode, now.uid, now.gid)
}
