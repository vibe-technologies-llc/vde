use std::{
    collections::HashSet,
    ffi::OsStr,
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process,
    sync::{
        Arc, LazyLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use rustix::fs::statvfs;
use vde_core::{Picture, Secret};
use vde_packing::{
    Change, Error as PackingError, Format, Kind, Level, Limits, Packing, Reading, Top, Watching,
    edit, list_each, name_without_ending, pack_with, read_entries, test, unpack, unpack_chosen,
};
use vde_programs::{Dress, Mimes, Openers, icon_of, open};
use vde_status::{AskedOfOngoing, Ongoing, TellsOngoing, Tidings};
use vde_toolkit::{Post, Stay};
use vde_words::sized;
use vde_work::{Bin, Done, Going, Work, name_of};

use crate::{
    app::Message,
    tree::{FileKind, classify_file, is_photo_previewable, is_text_previewable},
    words,
};

const PROGRAM_ID: &str = "vde-archive";
const FIRST_BATCH: usize = 200;
const NEXT_BATCH: usize = 2_000;
const THUMB_MAX_FILE: u64 = 16 << 20;
const THUMB_MAX_TOTAL: u64 = 48 << 20;
const PREVIEW_IMAGE_MAX: u64 = 16 << 20;
const PREVIEW_TEXT_MAX: u64 = 128 << 10;
const THUMB_SIDE: u32 = 96;
const PREVIEW_SIDE: u32 = 520;

static WORK_NUMBERS: AtomicU64 = AtomicU64::new(1);
static SESSION_DIR: LazyLock<Mutex<Option<PathBuf>>> = LazyLock::new(|| Mutex::new(None));
static ONGOING_BUS: LazyLock<OngoingHub> = LazyLock::new(OngoingHub::default);

#[derive(Clone, Debug)]
pub struct ArchiveMeta {
    pub kind: Kind,
    pub archive_bytes: u64,
    pub free_bytes: u64,
}

#[derive(Clone, Debug)]
pub enum ScanOutcome {
    Done { thumbs: Vec<(PathBuf, Picture)> },
    LockedNamesHidden,
    WrongPassword,
    Damaged,
    UnsafeNames,
    Rar,
    NotAnArchive,
    UnknownMethod,
    Failed(String),
}

#[derive(Clone, Debug)]
pub struct WorkProgress {
    pub done: u64,
    pub whole: u64,
    pub current: String,
    pub started: Instant,
}

#[derive(Clone, Debug)]
pub enum WorkOutcome {
    Unpacked {
        result_path: PathBuf,
        into: PathBuf,
        files: u64,
        binned_archive: Option<Vec<Done>>,
    },
    Packed {
        archive: PathBuf,
        into: PathBuf,
        size: u64,
    },
    Tested {
        files: u64,
    },
    Edited {
        archive: PathBuf,
        undo: Vec<Done>,
        summary: String,
    },
    WrongPassword,
    NeedsPassword,
    NoRoom {
        needed: u64,
        free: u64,
    },
    Damaged,
    UnsafeNames,
    Stopped,
    Failed(String),
}

#[derive(Clone, Debug)]
pub enum PreviewContent {
    Image(Picture),
    Text(String),
    Unavailable,
}

#[derive(Clone, Debug, Default)]
pub struct SourceProbe {
    pub files: u64,
    pub bytes: u64,
    pub mostly_media: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Icons {
    pub archive_large: Option<Picture>,
    pub archive_small: Option<Picture>,
    pub folder_large: Option<Picture>,
    pub folder_small: Option<Picture>,
    pub by_kind: Vec<(FileKind, Picture)>,
}

struct ActiveJob {
    number: u64,
    stop: Arc<AtomicBool>,
    ongoing: Ongoing,
}

#[derive(Default)]
struct OngoingHub {
    jobs: Mutex<Vec<ActiveJob>>,
}

struct ProgressWatcher {
    number: u64,
    stop: Arc<AtomicBool>,
    expected: AtomicU64,
    done: AtomicU64,
    current: Mutex<String>,
    started: Instant,
    last_sent: Mutex<Instant>,
    post: Post<Message>,
    behind: Arc<AtomicBool>,
}

impl OngoingHub {
    fn register(&self, number: u64, stop: Arc<AtomicBool>, title: String) {
        let mut jobs = self.jobs.lock();

        jobs.push(ActiveJob {
            number,
            stop,
            ongoing: Ongoing {
                number,
                program: PROGRAM_ID.to_owned(),
                what: title,
                can_be_stopped: true,
                ..Ongoing::default()
            },
        });
        self.publish(&jobs);
    }

    fn update(&self, number: u64, share: Option<f32>, about: String) {
        let mut jobs = self.jobs.lock();

        if let Some(job) = jobs.iter_mut().find(|job| job.number == number) {
            job.ongoing.share = share;
            job.ongoing.about = about;
            self.publish(&jobs);
        }
    }

    fn finish(&self, number: u64) {
        let mut jobs = self.jobs.lock();

        let before = jobs.len();

        jobs.retain(|job| job.number != number);

        if jobs.len() < before {
            self.publish(&jobs);
        }
    }

    fn handle(&self, asked: AskedOfOngoing) {
        let jobs = self.jobs.lock();

        match asked {
            AskedOfOngoing::Stop(number) => {
                if let Some(job) = jobs.iter().find(|job| job.number == number) {
                    job.stop.store(true, Ordering::Relaxed);
                }
            }

            AskedOfOngoing::StopAll => {
                for job in jobs.iter() {
                    job.stop.store(true, Ordering::Relaxed);
                }
            }

            AskedOfOngoing::Show => {}
        }
    }

    fn publish(&self, jobs: &[ActiveJob]) {
        static TELLS: LazyLock<TellsOngoing> =
            LazyLock::new(|| TellsOngoing::heeding(|asked| ONGOING_BUS.handle(asked)));

        if cfg!(test) {
            return;
        }

        TELLS.goes_on(jobs.iter().map(|job| job.ongoing.clone()).collect());
    }
}

impl ProgressWatcher {
    fn new(
        number: u64,
        stop: Arc<AtomicBool>,
        post: Post<Message>,
        behind: Arc<AtomicBool>,
    ) -> Self {
        let now = Instant::now();

        Self {
            number,
            stop,
            expected: AtomicU64::new(0),
            done: AtomicU64::new(0),
            current: Mutex::new(String::new()),
            started: now,
            last_sent: Mutex::new(now - Duration::from_secs(1)),
            post,
            behind,
        }
    }

    fn notify(&self, force: bool) {
        let mut last = self.last_sent.lock();

        if !force && last.elapsed() < Duration::from_millis(80) {
            return;
        }

        *last = Instant::now();
        drop(last);

        let done = self.done.load(Ordering::Relaxed);
        let whole = self.expected.load(Ordering::Relaxed);
        let current = self.current.lock().clone();

        let share = (whole > 0).then(|| (done as f64 / whole as f64).clamp(0.0, 1.0) as f32);
        let about = if whole > 0 {
            words::progress_of(sized(done), sized(whole))
        } else {
            String::new()
        };

        ONGOING_BUS.update(self.number, share, about);

        if !self.behind.load(Ordering::Relaxed) {
            self.post.send(Message::WorkProgress(
                self.number,
                WorkProgress {
                    done,
                    whole,
                    current,
                    started: self.started,
                },
            ));
        }
    }
}

impl Watching for ProgressWatcher {
    fn expect(&self, bytes: u64) {
        self.expected.store(bytes, Ordering::Relaxed);
        self.notify(true);
    }

    fn advance(&self, bytes: u64) {
        self.done.fetch_add(bytes, Ordering::Relaxed);
        self.notify(false);
    }

    fn at(&self, name: &OsStr) {
        *self.current.lock() = name.to_string_lossy().into_owned();
        self.notify(false);
    }

    fn is_stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
}

pub fn next_work_number() -> u64 {
    WORK_NUMBERS.fetch_add(1, Ordering::Relaxed)
}

pub fn free_space(folder: &Path) -> u64 {
    let target = if folder.exists() {
        folder
    } else {
        folder.parent().unwrap_or(Path::new("/"))
    };

    statvfs(target)
        .map(|stat| stat.f_bavail.saturating_mul(stat.f_frsize))
        .unwrap_or(0)
}

pub fn cleanup_session_dir() {
    if let Some(dir) = SESSION_DIR.lock().take() {
        let _ = fs::remove_dir_all(dir);
    }
}

pub fn session_dir() -> Result<PathBuf, std::io::Error> {
    let mut guard = SESSION_DIR.lock();

    if let Some(dir) = guard.as_ref()
        && dir.is_dir()
    {
        return Ok(dir.clone());
    }

    let base = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|path| path.is_dir())
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join(format!("vde-archive-{}", process::id()));

    fs::create_dir_all(&dir)?;
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
    *guard = Some(dir.clone());
    Ok(dir)
}

pub fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Zip => "ZIP",
        Kind::SevenZip => "7z",
        Kind::Tar => "tar",
        Kind::TarGzip => "tar.gz",
        Kind::TarXz => "tar.xz",
        Kind::TarZstd => "tar.zst",
        Kind::TarBzip2 => "tar.bz2",
        Kind::Gzip => "gzip",
        Kind::Xz => "xz",
        Kind::Zstd => "zstd",
        Kind::Bzip2 => "bzip2",
        Kind::Rar => "RAR",
    }
}

pub fn scan_archive(
    scan_id: u64,
    path: PathBuf,
    target_folder: PathBuf,
    password: Option<Secret>,
    stop: Arc<AtomicBool>,
    post: Post<Message>,
) {
    thread::spawn(move || {
        let archive_bytes = fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
        let free_bytes = free_space(&target_folder);
        let kind = match Kind::of(&path) {
            Ok(Some(kind)) => kind,

            Ok(None) => {
                post.send(Message::ScanFinished(scan_id, ScanOutcome::NotAnArchive));
                return;
            }

            Err(error) => {
                post.send(Message::ScanFinished(
                    scan_id,
                    ScanOutcome::Failed(error.to_string()),
                ));
                return;
            }
        };

        post.send(Message::ScanMeta(
            scan_id,
            ArchiveMeta {
                kind,
                archive_bytes,
                free_bytes,
            },
        ));

        if kind == Kind::Rar {
            post.send(Message::ScanFinished(scan_id, ScanOutcome::Rar));
            return;
        }

        let watcher = StopOnly(Arc::clone(&stop));
        let reading = Reading {
            owner: None,
            password: password.as_ref(),
            limits: Limits::default(),
            watching: &watcher,
        };
        let mut batch = Vec::with_capacity(FIRST_BATCH);
        let mut first_sent = false;
        let mut photo_candidates: Vec<PathBuf> = Vec::new();
        let mut any_locked = false;

        let result = list_each(&path, &reading, &mut |entry| {
            if stop.load(Ordering::Relaxed) {
                return false;
            }

            if entry.is_locked {
                any_locked = true;
            }

            if photo_candidates.len() < 4
                && entry.sort == vde_packing::Sort::File
                && !entry.is_locked
                && is_photo_previewable(&entry.name.to_string_lossy())
            {
                photo_candidates.push(entry.name.clone());
            }

            batch.push(entry);

            let limit = if first_sent { NEXT_BATCH } else { FIRST_BATCH };

            if batch.len() >= limit {
                first_sent = true;
                post.send(Message::ScanBatch(scan_id, std::mem::take(&mut batch)));
            }

            true
        });

        if !batch.is_empty() && !stop.load(Ordering::Relaxed) {
            post.send(Message::ScanBatch(scan_id, batch));
        }

        if stop.load(Ordering::Relaxed) {
            return;
        }

        let outcome = match result {
            Ok(()) => {
                let thumbs = if !photo_candidates.is_empty() && !any_locked {
                    load_card_thumbs(&path, &photo_candidates, &reading)
                } else {
                    Vec::new()
                };

                ScanOutcome::Done { thumbs }
            }

            Err(PackingError::NeedsPassword { .. }) => ScanOutcome::LockedNamesHidden,
            Err(PackingError::WrongPassword { .. }) => ScanOutcome::WrongPassword,
            Err(PackingError::Rar { .. }) => ScanOutcome::Rar,

            Err(PackingError::NotAnArchive { .. } | PackingError::HoldsFiles { .. }) => {
                ScanOutcome::NotAnArchive
            }

            Err(PackingError::UnsafeName { .. }) => ScanOutcome::UnsafeNames,
            Err(PackingError::UnknownMethod { .. }) => ScanOutcome::UnknownMethod,
            Err(
                PackingError::Damaged { .. }
                | PackingError::DamagedZip { .. }
                | PackingError::DamagedSevenZip { .. },
            ) => ScanOutcome::Damaged,
            Err(PackingError::Stopped) => return,
            Err(error) => ScanOutcome::Failed(error.to_string()),
        };

        post.send(Message::ScanFinished(scan_id, outcome));
    });
}

#[allow(clippy::too_many_arguments)]
pub fn start_unpack(
    number: u64,
    archive: PathBuf,
    into: PathBuf,
    chosen: Option<HashSet<PathBuf>>,
    password: Option<Secret>,
    move_to_bin: bool,
    stop: Arc<AtomicBool>,
    behind: Arc<AtomicBool>,
    stay: Option<Arc<Stay>>,
    post: Post<Message>,
) {
    let title = words::unpacking_title(name_of(&archive));

    ONGOING_BUS.register(number, Arc::clone(&stop), title.clone());

    thread::spawn(move || {
        let watcher =
            ProgressWatcher::new(number, Arc::clone(&stop), post.clone(), Arc::clone(&behind));
        let outcome = run_unpack(
            &archive,
            &into,
            chosen.as_ref(),
            password.as_ref(),
            move_to_bin,
            &watcher,
        );

        ONGOING_BUS.finish(number);

        if behind.load(Ordering::Relaxed) {
            notify_behind(&outcome, &archive);
            drop(stay);
            return;
        }

        post.send(Message::WorkFinished(number, outcome));
        drop(stay);
    });
}

#[allow(clippy::too_many_arguments)]
pub fn start_pack(
    number: u64,
    sources: Vec<PathBuf>,
    into: PathBuf,
    file_name: String,
    format: Format,
    level: Level,
    password: Option<Secret>,
    stop: Arc<AtomicBool>,
    behind: Arc<AtomicBool>,
    stay: Option<Arc<Stay>>,
    post: Post<Message>,
) {
    let title = words::packing_title(&file_name);

    ONGOING_BUS.register(number, Arc::clone(&stop), title.clone());

    thread::spawn(move || {
        let watcher =
            ProgressWatcher::new(number, Arc::clone(&stop), post.clone(), Arc::clone(&behind));
        let outcome = run_pack(
            &sources,
            &into,
            &file_name,
            format,
            level,
            password.as_ref(),
            &watcher,
        );

        ONGOING_BUS.finish(number);

        if behind.load(Ordering::Relaxed) {
            notify_behind(&outcome, Path::new(&file_name));
            drop(stay);
            return;
        }

        post.send(Message::WorkFinished(number, outcome));
        drop(stay);
    });
}

pub fn start_test(
    number: u64,
    archive: PathBuf,
    password: Option<Secret>,
    stop: Arc<AtomicBool>,
    behind: Arc<AtomicBool>,
    post: Post<Message>,
) {
    let title = words::testing_title(name_of(&archive));

    ONGOING_BUS.register(number, Arc::clone(&stop), title.clone());

    thread::spawn(move || {
        let watcher =
            ProgressWatcher::new(number, Arc::clone(&stop), post.clone(), Arc::clone(&behind));
        let reading = Reading {
            owner: None,
            password: password.as_ref(),
            limits: Limits::default(),
            watching: &watcher,
        };
        let outcome = match test(&archive, &reading) {
            Ok(files) => WorkOutcome::Tested { files },
            Err(error) => map_work_error(error),
        };

        ONGOING_BUS.finish(number);
        post.send(Message::WorkFinished(number, outcome));
    });
}

#[allow(clippy::too_many_arguments)]
pub fn start_edit(
    number: u64,
    archive: PathBuf,
    changes: Vec<Change>,
    password: Option<Secret>,
    summary: String,
    stop: Arc<AtomicBool>,
    behind: Arc<AtomicBool>,
    post: Post<Message>,
) {
    let title = words::editing_title(name_of(&archive));

    ONGOING_BUS.register(number, Arc::clone(&stop), title.clone());

    thread::spawn(move || {
        let watcher =
            ProgressWatcher::new(number, Arc::clone(&stop), post.clone(), Arc::clone(&behind));
        let outcome = run_edit(&archive, &changes, password.as_ref(), summary, &watcher);

        ONGOING_BUS.finish(number);
        post.send(Message::WorkFinished(number, outcome));
    });
}

pub fn open_entry(archive: PathBuf, entry: PathBuf, password: Option<Secret>, post: Post<Message>) {
    thread::spawn(move || {
        let extracted =
            match extract_for_session(&archive, std::slice::from_ref(&entry), password.as_ref()) {
                Ok(paths) => paths,

                Err(_) => {
                    post.send(Message::Status(words::status_open_failed(name_of(&entry))));
                    return;
                }
            };

        if let Some(first) = extracted.first() {
            let openers = Openers::load();
            let mimes = Mimes::load();
            let mime = mimes.of_a_file(first);

            let launched = openers
                .of(&mime, &mimes)
                .first()
                .is_some_and(|program| open(program, std::slice::from_ref(first), &[]).is_ok());

            if !launched {
                post.send(Message::Status(words::status_open_failed(name_of(&entry))));
            }
        }
    });
}

pub fn load_preview(
    preview_id: u64,
    archive: PathBuf,
    entry: PathBuf,
    password: Option<Secret>,
    post: Post<Message>,
) {
    thread::spawn(move || {
        let name = entry.to_string_lossy().into_owned();
        let reading = Reading {
            owner: None,
            password: password.as_ref(),
            limits: Limits::default(),
            watching: &vde_packing::Unwatched,
        };

        let content = if is_photo_previewable(&name) {
            match read_entries(
                &archive,
                &|path| path == entry,
                &reading,
                PREVIEW_IMAGE_MAX,
                PREVIEW_IMAGE_MAX,
            ) {
                Ok(mut items) if !items.is_empty() => {
                    let (_, bytes) = items.remove(0);

                    match vde_picture::decoded(&bytes, PREVIEW_SIDE) {
                        Ok(pixels) => PreviewContent::Image(Picture::from(pixels)),
                        Err(_) => PreviewContent::Unavailable,
                    }
                }

                _ => PreviewContent::Unavailable,
            }
        } else if is_text_previewable(&name) {
            match read_entries(
                &archive,
                &|path| path == entry,
                &reading,
                PREVIEW_TEXT_MAX,
                PREVIEW_TEXT_MAX,
            ) {
                Ok(mut items) if !items.is_empty() => {
                    let (_, bytes) = items.remove(0);
                    let text = String::from_utf8_lossy(&bytes).into_owned();

                    PreviewContent::Text(text)
                }

                _ => PreviewContent::Unavailable,
            }
        } else {
            PreviewContent::Unavailable
        };

        post.send(Message::PreviewLoaded(preview_id, content));
    });
}

pub fn extract_for_session(
    archive: &Path,
    entries: &[PathBuf],
    password: Option<&Secret>,
) -> Result<Vec<PathBuf>, PackingError> {
    let dir = session_dir().map_err(|source| PackingError::Written {
        path: archive.to_path_buf(),
        source,
    })?;
    let sub = dir.join(format!("item-{}", next_work_number()));
    let reading = Reading {
        owner: None,
        password,
        limits: Limits::default(),
        watching: &vde_packing::Unwatched,
    };

    unpack_chosen(archive, &sub, &reading, &|path| {
        entries
            .iter()
            .any(|wanted| path == wanted || path.starts_with(wanted))
    })?;

    let mut out = Vec::new();

    for entry in entries {
        let candidate = sub.join(entry);

        if candidate.exists() {
            out.push(candidate);
        }
    }

    if out.is_empty() && sub.exists() {
        out.push(sub);
    }

    Ok(out)
}

pub fn probe_sources(sources: Vec<PathBuf>, post: Post<Message>) {
    thread::spawn(move || {
        let mut files = 0_u64;
        let mut bytes = 0_u64;
        let mut media = 0_u64;
        let mut stack = sources;

        while let Some(path) = stack.pop() {
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };

            if meta.is_dir() {
                if let Ok(entries) = fs::read_dir(&path) {
                    for entry in entries.flatten() {
                        stack.push(entry.path());
                    }
                }
            } else if meta.is_file() {
                files += 1;
                bytes = bytes.saturating_add(meta.len());

                if matches!(
                    classify_file(&name_of(&path)),
                    FileKind::Photo | FileKind::Film | FileKind::Archive
                ) {
                    media += 1;
                }
            }
        }

        let mostly_media = files > 0 && media * 2 >= files;

        post.send(Message::SourcesProbed(SourceProbe {
            files,
            bytes,
            mostly_media,
        }));
    });
}

pub fn load_icons(dress: Dress, post: Post<Message>) {
    thread::spawn(move || {
        let pick = |names: &[&str], size: u32| -> Option<Picture> {
            names.iter().find_map(|name| icon_of(name, &dress, size))
        };
        let by_kind = [
            (FileKind::Folder, pick(&["folder", "inode-directory"], 20)),
            (
                FileKind::Photo,
                pick(&["image-x-generic", "image-jpeg", "image-png"], 20),
            ),
            (FileKind::Film, pick(&["video-x-generic", "video-mp4"], 20)),
            (
                FileKind::Music,
                pick(&["audio-x-generic", "audio-mpeg"], 20),
            ),
            (
                FileKind::Document,
                pick(
                    &["application-pdf", "x-office-document", "text-x-generic"],
                    20,
                ),
            ),
            (
                FileKind::Code,
                pick(&["text-x-script", "text-x-generic"], 20),
            ),
            (
                FileKind::Archive,
                pick(&["application-zip", "package-x-generic"], 20),
            ),
            (
                FileKind::Program,
                pick(&["application-x-executable", "text-x-script"], 20),
            ),
            (FileKind::Other, pick(&["text-x-generic", "unknown"], 20)),
        ]
        .into_iter()
        .filter_map(|(kind, picture)| Some((kind, picture?)))
        .collect();

        let icons = Icons {
            archive_large: pick(
                &[
                    "application-zip",
                    "package-x-generic",
                    "application-x-archive",
                ],
                48,
            ),
            archive_small: pick(
                &[
                    "application-zip",
                    "package-x-generic",
                    "application-x-archive",
                ],
                32,
            ),
            folder_large: pick(&["folder-download", "folder", "inode-directory"], 24),
            folder_small: pick(&["folder", "inode-directory"], 16),
            by_kind,
        };

        post.send(Message::IconsLoaded(Box::new(icons)));
    });
}

pub fn bin_archive(path: PathBuf, post: Post<Message>) {
    thread::spawn(move || {
        let work = Work::Bin(vec![path]);
        let outcome = work.done_by(&Bin::of_the_person(), &Going::new(|_| {}));

        if outcome.failed.is_empty() && !outcome.done.is_empty() {
            post.send(Message::ArchiveBinned(outcome.done));
        } else {
            post.send(Message::Status(words::status_bin_failed().to_owned()));
        }
    });
}

pub fn undo_bin(done: Vec<Done>, reopen: Option<PathBuf>, post: Post<Message>) {
    thread::spawn(move || {
        let work = Work::Undo(done);
        let outcome = work.done_by(&Bin::of_the_person(), &Going::new(|_| {}));

        if outcome.failed.is_empty() {
            post.send(Message::UndoFinished(reopen));
        } else {
            post.send(Message::Status(words::status_undo_failed().to_owned()));
        }
    });
}

struct StopOnly(Arc<AtomicBool>);

impl Watching for StopOnly {
    fn expect(&self, _: u64) {}

    fn advance(&self, _: u64) {}

    fn at(&self, _: &OsStr) {}

    fn is_stopped(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

fn load_card_thumbs(
    path: &Path,
    candidates: &[PathBuf],
    reading: &Reading,
) -> Vec<(PathBuf, Picture)> {
    let Ok(items) = read_entries(
        path,
        &|entry| candidates.iter().any(|candidate| candidate == entry),
        reading,
        THUMB_MAX_FILE,
        THUMB_MAX_TOTAL,
    ) else {
        return Vec::new();
    };

    items
        .into_iter()
        .filter_map(|(entry_path, bytes)| {
            let pixels = vde_picture::decoded(&bytes, THUMB_SIDE).ok()?;

            Some((entry_path, Picture::from(pixels)))
        })
        .collect()
}

fn run_unpack(
    archive: &Path,
    into: &Path,
    chosen: Option<&HashSet<PathBuf>>,
    password: Option<&Secret>,
    move_to_bin: bool,
    watcher: &ProgressWatcher,
) -> WorkOutcome {
    let name = archive.file_name().unwrap_or_default();
    let staging = into.join(format!(
        ".vde-archive-part-{}-{}",
        process::id(),
        next_work_number()
    ));
    let reading = Reading {
        owner: None,
        password,
        limits: Limits::default(),
        watching: watcher,
    };

    let result = match chosen {
        Some(selected) => unpack_chosen(archive, &staging, &reading, &|path| {
            selected
                .iter()
                .any(|wanted| path == wanted || path.starts_with(wanted))
        }),
        None => unpack(archive, &staging, &reading),
    };

    let unpacked = match result {
        Ok(unpacked) => unpacked,
        Err(error) => return map_work_error(error),
    };

    let (source, wanted) = match &unpacked.top {
        Top::One(top) => (staging.join(top), top.clone()),
        Top::Several => (staging.clone(), name_without_ending(name)),
    };

    let final_path = match move_to_free(&source, into, &wanted) {
        Ok(path) => path,

        Err(error) => {
            let _ = fs::remove_dir_all(&staging);

            return WorkOutcome::Failed(error.to_string());
        }
    };

    if matches!(unpacked.top, Top::One(_)) {
        let _ = fs::remove_dir_all(&staging);
    }

    let files = count_files_below(&final_path);
    let binned_archive = if move_to_bin {
        let outcome = Work::Bin(vec![archive.to_path_buf()])
            .done_by(&Bin::of_the_person(), &Going::new(|_| {}));

        outcome.failed.is_empty().then_some(outcome.done)
    } else {
        None
    };

    WorkOutcome::Unpacked {
        result_path: final_path,
        into: into.to_path_buf(),
        files,
        binned_archive,
    }
}

fn run_pack(
    sources: &[PathBuf],
    into: &Path,
    file_name: &str,
    format: Format,
    level: Level,
    password: Option<&Secret>,
    watcher: &ProgressWatcher,
) -> WorkOutcome {
    let staging = into.join(format!(
        ".vde-archive-new-{}-{}",
        process::id(),
        next_work_number()
    ));
    let packing = Packing {
        format,
        level,
        password,
        owner: None,
        watching: watcher,
    };

    if let Err(error) = pack_with(sources, &staging, &packing) {
        return map_work_error(error);
    }

    let final_path = match move_to_free(&staging, into, OsStr::new(file_name)) {
        Ok(path) => path,

        Err(error) => {
            let _ = fs::remove_file(&staging);

            return WorkOutcome::Failed(error.to_string());
        }
    };
    let size = fs::metadata(&final_path)
        .map(|meta| meta.len())
        .unwrap_or(0);

    WorkOutcome::Packed {
        archive: final_path,
        into: into.to_path_buf(),
        size,
    }
}

fn run_edit(
    archive: &Path,
    changes: &[Change],
    password: Option<&Secret>,
    summary: String,
    watcher: &ProgressWatcher,
) -> WorkOutcome {
    let Some(parent) = archive.parent() else {
        return WorkOutcome::Failed(words::status_edit_failed().to_owned());
    };
    let staging = parent.join(format!(
        ".vde-archive-edit-{}-{}",
        process::id(),
        next_work_number()
    ));
    let reading = Reading {
        owner: None,
        password,
        limits: Limits::default(),
        watching: watcher,
    };

    if let Err(error) = edit(archive, &staging, changes, &reading, Level::Normal) {
        return map_work_error(error);
    }

    let bin_outcome =
        Work::Bin(vec![archive.to_path_buf()]).done_by(&Bin::of_the_person(), &Going::new(|_| {}));

    if !bin_outcome.failed.is_empty() {
        let _ = fs::remove_file(&staging);

        return WorkOutcome::Failed(words::status_edit_failed().to_owned());
    }

    if let Err(error) = fs::rename(&staging, archive) {
        let _ = Work::Undo(bin_outcome.done).done_by(&Bin::of_the_person(), &Going::new(|_| {}));
        let _ = fs::remove_file(&staging);

        return WorkOutcome::Failed(error.to_string());
    }

    WorkOutcome::Edited {
        archive: archive.to_path_buf(),
        undo: bin_outcome.done,
        summary,
    }
}

fn move_to_free(from: &Path, into: &Path, wanted: &OsStr) -> Result<PathBuf, std::io::Error> {
    let is_folder = fs::symlink_metadata(from).is_ok_and(|meta| meta.is_dir());
    let candidate = into.join(wanted);

    if !candidate.exists() {
        fs::rename(from, &candidate)?;
        return Ok(candidate);
    }

    let text = wanted.to_string_lossy();
    let (stem, ext) = if is_folder {
        (text.as_ref(), "")
    } else {
        match text.rfind('.').filter(|at| *at > 0) {
            Some(at) => (&text[..at], &text[at..]),
            None => (text.as_ref(), ""),
        }
    };

    for number in 2_u32..10_000 {
        let next = into.join(format!("{stem} ({number}){ext}"));

        if !next.exists() {
            fs::rename(from, &next)?;
            return Ok(next);
        }
    }

    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "no free name available",
    ))
}

fn count_files_below(path: &Path) -> u64 {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return 0;
    };

    if !meta.is_dir() {
        return 1;
    }

    let mut count = 0_u64;
    let mut stack = vec![path.to_path_buf()];

    while let Some(dir) = stack.pop() {
        if let Ok(entries) = fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let child = entry.path();

                if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                    stack.push(child);
                } else {
                    count += 1;
                }
            }
        }
    }

    count
}

fn map_work_error(error: PackingError) -> WorkOutcome {
    match error {
        PackingError::WrongPassword { .. } => WorkOutcome::WrongPassword,
        PackingError::NeedsPassword { .. } => WorkOutcome::NeedsPassword,
        PackingError::NoRoom { free, .. } => WorkOutcome::NoRoom { needed: 0, free },
        PackingError::UnsafeName { .. } => WorkOutcome::UnsafeNames,
        PackingError::Stopped => WorkOutcome::Stopped,
        PackingError::Damaged { .. }
        | PackingError::DamagedZip { .. }
        | PackingError::DamagedSevenZip { .. } => WorkOutcome::Damaged,
        other => WorkOutcome::Failed(other.to_string()),
    }
}

fn notify_behind(outcome: &WorkOutcome, archive: &Path) {
    if cfg!(test) {
        return;
    }

    let tidings = match outcome {
        WorkOutcome::Unpacked { into, files, .. } => Tidings {
            program: words::app_name().to_owned(),
            icon: PROGRAM_ID.to_owned(),
            title: words::unpacked_title().to_owned(),
            body: words::unpacked_summary(*files, name_of(into), name_of(archive)),
            ..Tidings::default()
        },

        WorkOutcome::Packed {
            archive,
            into,
            size,
        } => Tidings {
            program: words::app_name().to_owned(),
            icon: PROGRAM_ID.to_owned(),
            title: words::packed_title().to_owned(),
            body: words::packed_summary(name_of(into), name_of(archive), sized(*size)),
            ..Tidings::default()
        },

        WorkOutcome::Stopped => return,

        _ => Tidings {
            program: words::app_name().to_owned(),
            icon: PROGRAM_ID.to_owned(),
            title: words::damaged_title().to_owned(),
            body: name_of(archive),
            ..Tidings::default()
        },
    };

    tidings.told(PROGRAM_ID, |_| {});
}
