use std::{
    collections::{HashMap, HashSet},
    ffi::{CStr, CString, OsStr},
    fs::{self, File},
    hash::{DefaultHasher, Hash, Hasher},
    io, iter,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::Duration,
};

use parking_lot::{Condvar, Mutex};
use rustix::{
    fs::{AtFlags, FileType, Mode, OFlags, RawDir, openat, statat, unlinkat},
    io::Errno,
};

use crate::{
    bin::{self, Bin, Notes},
    copying::Going,
    error::{Error, Result},
    held::opened,
};

const A_LISTING: usize = 64 << 10;
const TO_LIST: OFlags = OFlags::RDONLY
    .union(OFlags::DIRECTORY)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::NONBLOCK)
    .union(OFlags::CLOEXEC);

#[derive(Debug, Default)]
pub(crate) struct Ended {
    pub deleted: u64,
    pub stays: Vec<PathBuf>,
    pub failed: Vec<Error>,
}

struct Top {
    path: PathBuf,
    notes: Option<Notes>,
    has_given_up: AtomicBool,
}

struct Folder {
    file: File,
    top: Arc<Top>,
    lies: Option<Lies>,
    known_as: u64,
    keeps_something: AtomicBool,
}

struct Lies {
    within: Arc<Folder>,
    name: CString,
    root: Option<usize>,
    is_tried_again: bool,
}

struct Ahead<'a> {
    within: Option<Arc<File>>,
    root: &'a Root<'a>,
    name: CString,
    above: u64,
}

struct Root<'a> {
    path: &'a Path,
    within: Arc<Folder>,
    name: CString,
    is_gone: AtomicBool,
}

enum Job {
    Roots(Vec<usize>),
    Files(Arc<Folder>, Vec<CString>),
    Folder(Lies),
}

#[derive(Default)]
struct Waiting {
    jobs: Vec<Job>,
    at_work: usize,
}

struct Deleting<'a> {
    going: &'a Going,
    hands: usize,
    outermost: Vec<&'a Path>,
    roots: Vec<Root<'a>>,
    waiting: Mutex<Waiting>,
    has_changed: Condvar,
    is_over: Condvar,
    done: AtomicU64,
    deleted: AtomicU64,
    whole: AtomicU64,
    is_counted: AtomicBool,
    listed: Mutex<HashSet<u64>>,
    wants_a_name: AtomicBool,
    name: Mutex<String>,
    failed: Mutex<Vec<Error>>,
}

#[derive(Default)]
struct Listed {
    files: Vec<(u64, CString)>,
    folders: Vec<CString>,
}

impl Waiting {
    fn is_over(&self) -> bool {
        self.jobs.is_empty() && self.at_work == 0
    }
}

impl Folder {
    fn path_of(&self, name: &CStr) -> PathBuf {
        let mut names = vec![name];
        let mut folder = self;

        while let Some(lies) = &folder.lies {
            names.push(&lies.name);
            folder = &lies.within;
        }

        let mut path = folder.top.path.clone();

        path.extend(
            names
                .into_iter()
                .rev()
                .map(|name| OsStr::from_bytes(name.to_bytes())),
        );
        path
    }

    fn holds_a_folder(&self, name: &CStr) -> bool {
        statat(&self.file, name, AtFlags::SYMLINK_NOFOLLOW)
            .is_ok_and(|about| FileType::from_raw_mode(about.st_mode) == FileType::Directory)
    }
}

impl Listed {
    fn of(folder: &File, room: &mut Vec<u8>) -> io::Result<Self> {
        let mut listed = Self::default();
        let mut entries = RawDir::new(folder, room.spare_capacity_mut());

        while let Some(entry) = entries.next() {
            let entry = entry?;
            let name = entry.file_name();

            if matches!(name.to_bytes(), b"." | b"..") {
                continue;
            }

            let is_a_folder = match entry.file_type() {
                FileType::Directory => true,

                FileType::Unknown => {
                    statat(folder, name, AtFlags::SYMLINK_NOFOLLOW).is_ok_and(|about| {
                        FileType::from_raw_mode(about.st_mode) == FileType::Directory
                    })
                }

                _ => false,
            };

            if is_a_folder {
                listed.folders.push(name.to_owned());
            } else {
                listed.files.push((entry.ino(), name.to_owned()));
            }
        }

        Ok(listed)
    }

    fn count(&self) -> u64 {
        (self.files.len() + self.folders.len()) as u64
    }
}

impl<'a> Deleting<'a> {
    fn of(
        paths: &'a [PathBuf],
        hands: usize,
        (bin, going): (&Bin, &'a Going),
        settles: impl Fn(&Path) -> Result<PathBuf>,
    ) -> (Self, Vec<Error>) {
        let mut failed = Vec::new();
        let mut folders: HashMap<&Path, Option<Arc<Folder>>> = HashMap::new();
        let mut roots = Vec::new();

        let outermost = outermost_of(paths);

        for path in outermost.iter().copied() {
            let Some((folder, name)) = path.parent().zip(path.file_name()) else {
                failed.push(Error::deleted(path, io::ErrorKind::InvalidInput.into()));
                continue;
            };

            let within = folders.entry(folder).or_insert_with(|| {
                let held = settles(folder).and_then(|settled| {
                    opened(&settled, OFlags::PATH | OFlags::DIRECTORY)
                        .map_err(|source| Error::deleted(path, source))
                });

                match held {
                    Ok(file) => Some(Arc::new(Folder {
                        file,
                        known_as: hashed(0, folder.as_os_str().as_bytes()),
                        top: Arc::new(Top {
                            path: folder.to_path_buf(),
                            notes: bin::holds(folder).then(|| bin.notes_beside(path)).flatten(),
                            has_given_up: AtomicBool::new(false),
                        }),
                        lies: None,
                        keeps_something: AtomicBool::new(false),
                    })),

                    Err(error) => {
                        failed.push(error);
                        None
                    }
                }
            });

            if let Some(within) = within
                && let Ok(name) = CString::new(name.as_bytes())
            {
                roots.push(Root {
                    path,
                    within: Arc::clone(within),
                    name,
                    is_gone: AtomicBool::new(false),
                });
            }
        }

        let whole = roots.len() as u64;
        let deleting = Self {
            going,
            hands,
            outermost,
            roots,
            waiting: Mutex::default(),
            has_changed: Condvar::new(),
            is_over: Condvar::new(),
            done: AtomicU64::new(0),
            deleted: AtomicU64::new(0),
            whole: AtomicU64::new(whole),
            is_counted: AtomicBool::new(false),
            listed: Mutex::default(),
            wants_a_name: AtomicBool::new(true),
            name: Mutex::default(),
            failed: Mutex::default(),
        };

        (deleting, failed)
    }

    fn goes_on(&self) {
        const EVERY: Duration = Duration::from_millis(120);

        let all: Vec<usize> = (0..self.roots.len()).collect();

        let mut jobs: Vec<Job> = self.in_turns(all).map(Job::Roots).collect();

        jobs.reverse();
        self.waiting.lock().jobs = jobs;

        thread::scope(|scope| {
            for _ in 0..self.hands {
                scope.spawn(|| self.serves());
            }

            let mut is_being_counted = false;
            let mut waiting = self.waiting.lock();

            while !waiting.is_over() {
                let waited = self.is_over.wait_for(&mut waiting, EVERY);

                if !waited.timed_out() {
                    continue;
                }

                drop(waiting);

                if !is_being_counted {
                    is_being_counted = true;
                    scope.spawn(|| self.counts());
                }

                self.tells();
                waiting = self.waiting.lock();
            }
        });
    }

    fn tells(&self) {
        let whole = if self.is_counted.load(Ordering::Acquire) {
            self.whole.load(Ordering::Relaxed)
        } else {
            0
        };

        let done = self.done.load(Ordering::Relaxed);
        let done = if whole > 0 { done.min(whole) } else { done };

        self.going.tells(done, whole, self.name.lock().clone());
        self.wants_a_name.store(true, Ordering::Relaxed);
    }

    fn in_turns<T>(&self, all: Vec<T>) -> impl Iterator<Item = Vec<T>> + use<T> {
        const IN_ONE_TURN: usize = 128;

        let each = if self.hands > 1 {
            IN_ONE_TURN
        } else {
            all.len().max(1)
        };
        let mut all = all.into_iter();

        iter::from_fn(move || {
            let turn: Vec<T> = all.by_ref().take(each).collect();

            (!turn.is_empty()).then_some(turn)
        })
    }

    fn serves(&self) {
        let mut room = Vec::with_capacity(A_LISTING);
        let mut next = self.next(false);

        while let Some(job) = next {
            self.does(job, &mut room);
            next = self.next(true);
        }
    }

    fn does(&self, job: Job, room: &mut Vec<u8>) {
        match job {
            Job::Roots(roots) => self.deletes_the_roots(roots),
            Job::Files(within, names) => self.deletes_the_files(within, &names),
            Job::Folder(lies) => self.deletes_the_folder(lies, room),
        }
    }

    fn next(&self, has_ended_one: bool) -> Option<Job> {
        let mut waiting = self.waiting.lock();

        if has_ended_one {
            waiting.at_work -= 1;
        }

        loop {
            if self.going.is_stopped() {
                waiting.jobs.clear();
            }

            if let Some(job) = waiting.jobs.pop() {
                waiting.at_work += 1;
                return Some(job);
            }

            if waiting.is_over() {
                self.has_changed.notify_all();
                self.is_over.notify_all();
                return None;
            }

            self.has_changed.wait(&mut waiting);
        }
    }

    fn gives(&self, jobs: Vec<Job>) {
        let for_others = jobs.len().saturating_sub(1);

        self.waiting.lock().jobs.extend(jobs);

        for _ in 0..for_others.min(self.hands) {
            self.has_changed.notify_one();
        }
    }

    fn halts(&self, top: &Top) -> bool {
        self.going.is_stopped() || top.has_given_up.load(Ordering::Relaxed)
    }

    fn names(&self, name: &CStr) {
        if self.wants_a_name.load(Ordering::Relaxed)
            && self.wants_a_name.swap(false, Ordering::Relaxed)
        {
            *self.name.lock() = name.to_string_lossy().into_owned();
        }
    }

    fn deletes_the_roots(&self, roots: Vec<usize>) {
        let mut folders = Vec::new();

        for at in roots {
            let root = &self.roots[at];

            if self.going.is_stopped() {
                return;
            }

            if root.within.top.has_given_up.load(Ordering::Relaxed) {
                continue;
            }

            self.names(&root.name);

            match unlinkat(&root.within.file, &root.name, AtFlags::empty()) {
                Ok(()) => {
                    self.is_deleted();
                    self.is_rid_of(at);
                }

                Err(_) if root.within.holds_a_folder(&root.name) => {
                    folders.push(Job::Folder(Lies {
                        within: Arc::clone(&root.within),
                        name: root.name.clone(),
                        root: Some(at),
                        is_tried_again: false,
                    }));
                }

                Err(errno) => self.fails(&root.within, &root.name, errno),
            }
        }

        folders.reverse();
        self.gives(folders);
    }

    fn deletes_the_files(&self, within: Arc<Folder>, names: &[CString]) {
        for name in names {
            if self.halts(&within.top) {
                return;
            }

            self.deletes_a_file(&within, name);
        }

        self.is_done_with_a_part_of(within);
    }

    fn deletes_a_file(&self, within: &Folder, name: &CStr) {
        self.names(name);

        match unlinkat(&within.file, name, AtFlags::empty()) {
            Ok(()) => self.is_deleted(),

            Err(Errno::NOENT) => {
                self.done.fetch_add(1, Ordering::Relaxed);
            }

            Err(errno) => self.fails(within, name, errno),
        }
    }

    fn deletes_the_folder(&self, lies: Lies, room: &mut Vec<u8>) {
        const WORTH_SHARING: usize = 256;

        if self.halts(&lies.within.top) {
            return;
        }

        self.names(&lies.name);

        let listed = openat(&lies.within.file, &lies.name, TO_LIST, Mode::empty())
            .map_err(io::Error::from)
            .and_then(|folder| {
                let file = File::from(folder);
                let listed = Listed::of(&file, room)?;

                Ok((file, listed))
            });

        let (file, listed) = match listed {
            Ok(listed) => listed,
            Err(source) => return self.deletes_what_cannot_be_listed(lies, source),
        };

        let known_as = hashed(lies.within.known_as, lies.name.to_bytes());

        self.is_listed(known_as, listed.count());

        let Listed { mut files, folders } = listed;
        let is_shared_out = self.hands > 1 && files.len() > WORTH_SHARING;

        files.sort_unstable_by_key(|(number, _)| *number);

        let files: Vec<CString> = files.into_iter().map(|(_, name)| name).collect();
        let (shared, own) = if is_shared_out {
            (files, Vec::new())
        } else {
            (Vec::new(), files)
        };
        let turns: Vec<Vec<CString>> = self.in_turns(shared).collect();
        let folder = Arc::new(Folder {
            file,
            top: Arc::clone(&lies.within.top),
            lies: Some(lies),
            known_as,
            keeps_something: AtomicBool::new(false),
        });

        let jobs: Vec<Job> = folders
            .into_iter()
            .map(|name| {
                Job::Folder(Lies {
                    within: Arc::clone(&folder),
                    name,
                    root: None,
                    is_tried_again: false,
                })
            })
            .chain(
                turns
                    .into_iter()
                    .map(|names| Job::Files(Arc::clone(&folder), names)),
            )
            .collect();

        if !jobs.is_empty() {
            self.gives(jobs);
        }

        self.deletes_the_files(folder, &own);
    }

    fn deletes_what_cannot_be_listed(&self, lies: Lies, source: io::Error) {
        let Lies {
            within, name, root, ..
        } = lies;

        match unlinkat(&within.file, &name, AtFlags::REMOVEDIR) {
            Ok(()) => {
                self.is_deleted();
                self.is_rid_of_one(root);
            }

            Err(Errno::NOENT) if root.is_none() => {
                self.done.fetch_add(1, Ordering::Relaxed);
            }

            Err(_) => self.fails_by(&within, &name, source),
        }

        self.is_done_with_a_part_of(within);
    }

    fn is_done_with_a_part_of(&self, folder: Arc<Folder>) {
        let mut next = Some(folder);

        while let Some(Folder {
            file,
            top,
            lies: Some(lies),
            keeps_something,
            ..
        }) = next.and_then(Arc::into_inner)
        {
            if self.halts(&top) {
                return;
            }

            let keeps_something = keeps_something.into_inner();

            drop(file);

            match unlinkat(&lies.within.file, &lies.name, AtFlags::REMOVEDIR) {
                Ok(()) => {
                    self.is_deleted();
                    self.is_rid_of_one(lies.root);
                }

                Err(Errno::NOENT) => {
                    self.done.fetch_add(1, Ordering::Relaxed);
                    self.is_rid_of_one(lies.root);
                }

                Err(Errno::NOTEMPTY | Errno::EXIST) if keeps_something => {
                    self.done.fetch_add(1, Ordering::Relaxed);
                    lies.within.keeps_something.store(true, Ordering::Release);
                }

                Err(Errno::NOTEMPTY | Errno::EXIST) if !lies.is_tried_again => {
                    self.gives(vec![Job::Folder(Lies {
                        is_tried_again: true,
                        ..lies
                    })]);
                    return;
                }

                Err(errno) => self.fails(&lies.within, &lies.name, errno),
            }

            next = Some(lies.within);
        }
    }

    fn is_deleted(&self) {
        self.done.fetch_add(1, Ordering::Relaxed);
        self.deleted.fetch_add(1, Ordering::Relaxed);
    }

    fn is_rid_of_one(&self, root: Option<usize>) {
        if let Some(at) = root {
            self.is_rid_of(at);
        }
    }

    fn is_rid_of(&self, at: usize) {
        let root = &self.roots[at];

        if let Some(notes) = &root.within.top.notes
            && let Some(name) = root.path.file_name()
        {
            notes.forget(name);
        }

        root.is_gone.store(true, Ordering::Relaxed);
        self.going.is_rid_of(root.path);
    }

    fn fails(&self, within: &Folder, name: &CStr, errno: Errno) {
        self.fails_by(within, name, errno.into());
    }

    fn fails_by(&self, within: &Folder, name: &CStr, source: io::Error) {
        self.done.fetch_add(1, Ordering::Relaxed);
        within.keeps_something.store(true, Ordering::Release);

        let is_all_over = source.kind() == io::ErrorKind::ReadOnlyFilesystem;

        if is_all_over && within.top.has_given_up.swap(true, Ordering::Relaxed) {
            return;
        }

        self.failed
            .lock()
            .push(Error::deleted(&within.path_of(name), source));
    }

    fn is_listed(&self, known_as: u64, count: u64) {
        if self.is_counted.load(Ordering::Acquire) {
            return;
        }

        if self.listed.lock().insert(known_as) {
            self.whole.fetch_add(count, Ordering::Relaxed);
        }
    }

    fn counts(&self) {
        let mut room = Vec::with_capacity(A_LISTING);
        let mut ahead: Vec<Ahead<'_>> = self
            .roots
            .iter()
            .map(|root| Ahead {
                within: None,
                root,
                name: root.name.clone(),
                above: root.within.known_as,
            })
            .collect();

        while let Some(next) = ahead.pop() {
            if self.going.is_stopped() || self.waiting.lock().is_over() {
                return;
            }

            let Ahead {
                within,
                root,
                name,
                above,
            } = next;

            let file = within.as_deref().unwrap_or(&root.within.file);

            let Ok(folder) = openat(file, &name, TO_LIST, Mode::empty()).map(File::from) else {
                continue;
            };
            let Ok(listed) = Listed::of(&folder, &mut room) else {
                continue;
            };

            let known_as = hashed(above, name.to_bytes());
            let folder = Arc::new(folder);

            self.is_listed(known_as, listed.count());
            ahead.extend(listed.folders.into_iter().map(|name| Ahead {
                within: Some(Arc::clone(&folder)),
                root,
                name,
                above: known_as,
            }));
        }

        self.is_counted.store(true, Ordering::Release);
    }
}

pub(crate) fn deleted(
    paths: &[PathBuf],
    hands: usize,
    (bin, going): (&Bin, &Going),
    settles: impl Fn(&Path) -> Result<PathBuf>,
) -> Ended {
    let (deleting, mut failed) = Deleting::of(paths, hands, (bin, going), settles);

    deleting.goes_on();
    failed.append(&mut deleting.failed.lock());

    let gone: HashSet<&Path> = deleting
        .roots
        .iter()
        .filter(|root| root.is_gone.load(Ordering::Relaxed))
        .map(|root| root.path)
        .collect();

    Ended {
        deleted: deleting.deleted.load(Ordering::Relaxed),
        stays: deleting
            .outermost
            .iter()
            .filter(|path| !gone.contains(*path))
            .map(|path| path.to_path_buf())
            .collect(),
        failed,
    }
}

fn outermost_of(paths: &[PathBuf]) -> Vec<&Path> {
    let all: HashSet<&Path> = paths.iter().map(PathBuf::as_path).collect();
    let mut taken = HashSet::new();

    paths
        .iter()
        .map(PathBuf::as_path)
        .filter(|path| {
            !path
                .ancestors()
                .skip(1)
                .any(|above| all.contains(above) && lies_within(path, above))
        })
        .filter(|path| taken.insert(*path))
        .collect()
}

fn lies_within(path: &Path, above: &Path) -> bool {
    let settled = |path: &Path| fs::canonicalize(path).ok();

    fs::symlink_metadata(above).is_ok_and(|about| about.is_dir())
        && path
            .parent()
            .and_then(settled)
            .zip(settled(above))
            .is_some_and(|(folder, above)| folder.starts_with(above))
}

fn hashed(above: u64, name: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();

    (above, name).hash(&mut hasher);
    hasher.finish()
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        os::unix::fs::{PermissionsExt, symlink},
        path::{Path, PathBuf},
        sync::{Arc, atomic::Ordering},
        time::{Duration, Instant},
    };

    use parking_lot::Mutex;

    use super::{A_LISTING, Deleting, Ended, deleted};
    use crate::{
        bin::Bin,
        copying::{Going, Told},
        error::Error,
        held::Spot,
        scratch::Scratch,
    };

    const IN_THE_TREE: u64 = 1 + 7 * (1 + 3 + 1 + 2) + 300;

    fn plant(at: &Path) -> PathBuf {
        let tree = at.join("tree");

        for folder in 0..7 {
            let below = tree.join(format!("folder {folder}"));

            fs::create_dir_all(below.join("deeper")).unwrap();

            for file in 0..3 {
                fs::write(below.join(format!("file {file}")), "here").unwrap();
            }

            for file in 0..2 {
                fs::write(below.join(format!("deeper/file {file}")), "below").unwrap();
            }
        }

        for file in 0..300 {
            fs::write(tree.join(format!("{file}.txt")), "many").unwrap();
        }

        tree
    }

    fn quiet() -> Going {
        Going::new(|_| {})
    }

    fn gone(paths: &[PathBuf], hands: usize, bin: &Bin) -> Ended {
        deleted(paths, hands, (bin, &quiet()), |folder| {
            Ok(folder.to_path_buf())
        })
    }

    fn begun<'a>(paths: &'a [PathBuf], going: &'a Going) -> Deleting<'a> {
        let (deleting, failed) = Deleting::of(paths, 4, (&Bin::nobody(), going), |folder| {
            Ok(folder.to_path_buf())
        });
        let all = (0..deleting.roots.len()).collect();

        assert!(failed.is_empty());

        deleting.waiting.lock().jobs = deleting.in_turns(all).map(super::Job::Roots).collect();
        deleting
    }

    #[test]
    fn all_that_is_in_a_folder_goes_and_what_a_link_leads_to_stays() {
        for hands in [1, 8] {
            let scratch = Scratch::new("delete-all");
            let tree = plant(&scratch.at("."));
            let kept = scratch.at("kept");

            fs::create_dir(&kept).unwrap();
            fs::write(kept.join("a"), "a").unwrap();
            symlink(&kept, tree.join("link")).unwrap();
            symlink(&kept, scratch.at("outer link")).unwrap();

            let paths = [
                tree.clone(),
                tree.join("folder 1/deeper"),
                scratch.at("outer link"),
            ];
            let ended = gone(&paths, hands, &Bin::nobody());

            assert!(ended.failed.is_empty(), "{:?}", ended.failed);
            assert!(ended.stays.is_empty());
            assert_eq!(ended.deleted, IN_THE_TREE + 2);
            assert!(!tree.exists());
            assert!(!scratch.at("outer link").is_symlink());
            assert!(kept.join("a").is_file());
        }
    }

    #[test]
    fn the_count_is_right_however_much_was_deleted_before_it_was_counted() {
        for already in 0..40 {
            let scratch = Scratch::new("delete-counted");
            let paths = [plant(&scratch.at("."))];
            let going = quiet();

            let deleting = begun(&paths, &going);
            let mut room = Vec::with_capacity(A_LISTING);
            let mut next = deleting.next(false);

            for _ in 0..already {
                let Some(job) = next else {
                    break;
                };

                deleting.does(job, &mut room);
                next = deleting.next(true);
            }

            deleting.counts();

            while let Some(job) = next {
                assert!(deleting.is_counted.load(Ordering::Relaxed));

                deleting.does(job, &mut room);
                next = deleting.next(true);
            }

            assert_eq!(deleting.whole.load(Ordering::Relaxed), IN_THE_TREE);
            assert_eq!(deleting.done.load(Ordering::Relaxed), IN_THE_TREE);
            assert!(!paths[0].exists());
        }
    }

    #[test]
    fn a_share_is_told_once_all_is_counted_and_never_goes_back() {
        let scratch = Scratch::new("delete-told");
        let paths = [plant(&scratch.at("."))];
        let told: Arc<Mutex<Vec<Told>>> = Arc::default();
        let heard = Arc::clone(&told);
        let going = Going::new(move |told| heard.lock().push(told));

        let deleting = begun(&paths, &going);

        let mut room = Vec::with_capacity(A_LISTING);
        let mut next = deleting.next(false);
        let mut done = 0;

        while let Some(job) = next {
            deleting.does(job, &mut room);
            next = deleting.next(true);
            done += 1;

            if done == 3 {
                deleting.counts();
            }

            deleting.tells();
        }

        let told = told.lock();
        let shares: Vec<f64> = told
            .iter()
            .filter(|told| told.whole > 0)
            .map(|told| told.done as f64 / told.whole as f64)
            .collect();

        assert_eq!(told[0].whole, 0);
        assert!(told[0].done < IN_THE_TREE);
        assert!(shares.is_sorted());
        assert_eq!(shares.last(), Some(&1.0));
        assert_eq!(told.last().unwrap().gone, paths);
        assert!(!told.last().unwrap().name.is_empty());
    }

    #[test]
    fn what_may_not_be_deleted_is_told_with_its_reason_and_the_rest_goes() {
        if rustix::process::geteuid().is_root() {
            return;
        }

        let scratch = Scratch::new("delete-locked");
        let tree = plant(&scratch.at("."));
        let locked = tree.join("folder 3/deeper");
        let missing = scratch.at("missing");

        fs::set_permissions(&locked, fs::Permissions::from_mode(0o555)).unwrap();

        let paths = [tree.clone(), missing.clone()];
        let ended = gone(&paths, 8, &Bin::nobody());
        let mut told: Vec<(PathBuf, std::io::ErrorKind)> = ended
            .failed
            .into_iter()
            .map(|error| match error {
                Error::NotDeleted { path, source } => (path, source.kind()),
                other => panic!("{other}"),
            })
            .collect();

        told.sort();
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();

        assert_eq!(
            told,
            [
                (missing.clone(), std::io::ErrorKind::NotFound),
                (locked.join("file 0"), std::io::ErrorKind::PermissionDenied),
                (locked.join("file 1"), std::io::ErrorKind::PermissionDenied),
            ]
        );
        assert_eq!(ended.stays, [tree.clone(), missing]);
        assert_eq!(ended.deleted, IN_THE_TREE - 5);
        assert_eq!(fs::read_dir(&tree).unwrap().count(), 1);
    }

    #[test]
    fn once_stopped_nothing_more_goes_and_what_is_gone_is_known() {
        let scratch = Scratch::new("delete-stopped");
        let paths = [plant(&scratch.at("."))];
        let going = quiet();

        let deleting = begun(&paths, &going);

        let mut room = Vec::with_capacity(A_LISTING);

        for is_first in [true, false, false] {
            let job = deleting.next(!is_first).unwrap();

            deleting.does(job, &mut room);
        }

        going.stop();

        assert!(deleting.next(true).is_none());

        let is_gone = deleting.deleted.load(Ordering::Relaxed);

        assert!(is_gone > 0);
        assert!(paths[0].exists());

        let mut count = 0;
        let mut ahead = paths.to_vec();

        while let Some(path) = ahead.pop() {
            count += 1;

            if path.is_dir() {
                ahead.extend(
                    fs::read_dir(path)
                        .unwrap()
                        .map(|entry| entry.unwrap().path()),
                );
            }
        }

        assert_eq!(is_gone + count, IN_THE_TREE);
    }

    #[test]
    fn the_notes_of_what_was_in_the_trash_go_with_it() {
        let scratch = Scratch::new("delete-binned");
        let bin = Bin::at(scratch.at("Trash"));

        let binned: Vec<PathBuf> = ["a", "b"]
            .map(|name| {
                fs::write(scratch.at(name), name).unwrap();
                bin.take(&scratch.at(name)).unwrap().file
            })
            .to_vec();

        let ended = gone(&binned, 8, &bin);

        assert!(ended.failed.is_empty());

        for folder in ["Trash/files", "Trash/info"] {
            assert_eq!(fs::read_dir(scratch.at(folder)).unwrap().count(), 0);
        }
    }

    fn is_measured(name: &str, planted: fn(&Path) -> Vec<PathBuf>) {
        const TIMES: usize = 5;

        let took = |by: &dyn Fn(&[PathBuf])| {
            let scratch = Scratch::new("delete-measured");
            let paths = planted(&scratch.at("."));

            rustix::fs::syncfs(fs::File::open(scratch.at(".")).unwrap()).unwrap();

            let began = Instant::now();

            by(&paths);

            let took = began.elapsed();

            assert!(paths.iter().all(|path| !path.exists()));
            took
        };
        let before = |paths: &[PathBuf]| {
            for path in paths {
                Spot::at(path).unwrap().removes_it_all().unwrap();
            }
        };
        let after = |hands: usize| {
            move |paths: &[PathBuf]| {
                assert!(gone(paths, hands, &Bin::nobody()).failed.is_empty());
            }
        };

        let mut all: [Vec<Duration>; 3] = Default::default();

        for _ in 0..TIMES {
            all[0].push(took(&before));
            all[1].push(took(&after(1)));
            all[2].push(took(&after(4)));
        }

        let [before, alone, by_four] = all.map(|mut all| {
            all.sort();
            all[TIMES / 2].as_secs_f64() * 1000.0
        });

        println!("{name}: before {before:.1} ms, now {alone:.1} ms alone, {by_four:.1} ms by four");
    }

    #[test]
    #[ignore = "measures the drive that TMPDIR lies on, before and after"]
    fn many_files_of_a_folder_are_measured() {
        is_measured("20,000 small files in a folder", |at| {
            let folder = at.join("small");

            fs::create_dir(&folder).unwrap();

            for file in 0..20_000 {
                fs::write(folder.join(format!("{file}.txt")), [7; 2000]).unwrap();
            }

            vec![folder]
        });
    }

    #[test]
    #[ignore = "measures the drive that TMPDIR lies on, before and after"]
    fn many_chosen_files_are_measured() {
        is_measured("20,000 small files chosen", |at| {
            (0..20_000)
                .map(|file| {
                    let path = at.join(format!("{file}.txt"));

                    fs::write(&path, [7; 2000]).unwrap();
                    path
                })
                .collect()
        });
    }

    #[test]
    #[ignore = "measures the drive that TMPDIR lies on, before and after"]
    fn many_folders_are_measured() {
        is_measured("20,000 small files in 500 folders", |at| {
            for file in 0..20_000 {
                let folder = at.join(format!("wide/{}/{}", file % 20, file / 20 % 25));

                fs::create_dir_all(&folder).unwrap();
                fs::write(folder.join(format!("{file}.txt")), [7; 2000]).unwrap();
            }

            vec![at.join("wide")]
        });
    }

    #[test]
    #[ignore = "measures the drive that TMPDIR lies on, before and after"]
    fn a_deep_tree_is_measured() {
        is_measured("a tree 800 deep", |at| {
            let mut folder = at.join("deep");

            for _ in 0..800 {
                fs::create_dir(&folder).unwrap();

                for file in 0..5 {
                    fs::write(folder.join(file.to_string()), [7; 2000]).unwrap();
                }

                folder.push("d");
            }

            vec![at.join("deep")]
        });
    }

    #[test]
    #[ignore = "measures the drive that TMPDIR lies on, before and after"]
    fn a_huge_file_is_measured() {
        is_measured("one file of 1 GB", |at| {
            let path = at.join("huge");

            std::io::copy(
                &mut std::io::Read::take(std::io::repeat(7), 1 << 30),
                &mut fs::File::create(&path).unwrap(),
            )
            .unwrap();
            vec![path]
        });
    }
}
