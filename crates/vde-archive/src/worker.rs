use std::{
    collections::HashSet,
    ffi::{OsStr, OsString},
    fs::{self, DirBuilder},
    io,
    os::unix::{
        ffi::{OsStrExt, OsStringExt},
        fs::{DirBuilderExt, PermissionsExt},
    },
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
use rustix::{
    fs::{CWD, RenameFlags, renameat_with, statvfs},
    io::Errno,
};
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
    error::Failure,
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
    Failed(Arc<Failure>),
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
        left_out: u64,
        binned_archive: Option<Vec<Done>>,
    },
    Packed {
        archive: PathBuf,
        into: PathBuf,
        size: u64,
        left_out: u64,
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
    NameTaken(String),
    Stopped,
    Failed(Arc<Failure>),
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

pub fn session_dir() -> io::Result<PathBuf> {
    let mut guard = SESSION_DIR.lock();

    if let Some(dir) = guard.as_ref()
        && fs::symlink_metadata(dir).is_ok_and(|about| about.is_dir())
    {
        return Ok(dir.clone());
    }

    let base = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|path| path.is_dir())
        .unwrap_or_else(std::env::temp_dir);
    let dir = private_folder_below(&base)?;

    *guard = Some(dir.clone());
    Ok(dir)
}

pub fn private_folder_below(base: &Path) -> io::Result<PathBuf> {
    const MOST_TRIED: u32 = 100;

    let name = format!("vde-archive-{}", process::id());

    for number in 0..MOST_TRIED {
        let folder = match number {
            0 => base.join(&name),
            _ => base.join(format!("{name}-{number}")),
        };

        match DirBuilder::new().mode(0o700).create(&folder) {
            Ok(()) => return Ok(folder),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }

    Err(io::ErrorKind::AlreadyExists.into())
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
                let failure = Failure::from(error);

                post.send(Message::ScanFinished(
                    scan_id,
                    ScanOutcome::Failed(Arc::new(failure)),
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
            Err(error) => ScanOutcome::Failed(Arc::new(error.into())),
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
    move_to_bin: Option<Bin>,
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
            move_to_bin.as_ref(),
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
    stay: Option<Arc<Stay>>,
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

        if behind.load(Ordering::Relaxed) {
            notify_behind(&outcome, &archive);
        } else {
            post.send(Message::WorkFinished(number, outcome));
        }

        drop(stay);
    });
}

#[allow(clippy::too_many_arguments)]
pub fn start_edit(
    number: u64,
    archive: PathBuf,
    changes: Vec<Change>,
    password: Option<Secret>,
    summary: String,
    bin: Bin,
    stop: Arc<AtomicBool>,
    behind: Arc<AtomicBool>,
    stay: Option<Arc<Stay>>,
    post: Post<Message>,
) {
    let title = words::editing_title(name_of(&archive));

    ONGOING_BUS.register(number, Arc::clone(&stop), title.clone());

    thread::spawn(move || {
        let watcher =
            ProgressWatcher::new(number, Arc::clone(&stop), post.clone(), Arc::clone(&behind));
        let outcome = run_edit(
            &archive,
            &changes,
            password.as_ref(),
            summary,
            &bin,
            &watcher,
        );

        ONGOING_BUS.finish(number);

        if behind.load(Ordering::Relaxed) {
            notify_behind(&outcome, &archive);
        } else {
            post.send(Message::WorkFinished(number, outcome));
        }

        drop(stay);
    });
}

pub fn open_entry(archive: PathBuf, entry: PathBuf, password: Option<Secret>, post: Post<Message>) {
    thread::spawn(move || {
        let not_opened = || post.send(Message::Status(words::status_open_failed(name_of(&entry))));
        let extracted = next_item_folder()
            .map_err(|source| Failure::written(&archive, source))
            .and_then(|folder| {
                extract_into(
                    &folder,
                    &archive,
                    std::slice::from_ref(&entry),
                    password.as_ref(),
                )
            });
        let extracted = match extracted {
            Ok(paths) => paths,

            Err(failure) => {
                post.send(Message::Status(failure.to_string()));
                return;
            }
        };
        let Some(first) = extracted.first() else {
            not_opened();
            return;
        };

        if without_the_right_to_run(first).is_err() {
            not_opened();
            return;
        }

        let openers = Openers::load();
        let mimes = Mimes::load();
        let Some(mime) = opened_as(first, &mimes) else {
            post.send(Message::Status(words::status_program_not_opened(name_of(
                &entry,
            ))));
            return;
        };

        let launched = openers
            .of(&mime, &mimes)
            .first()
            .is_some_and(|program| open(program, std::slice::from_ref(first), &[]).is_ok());

        if !launched {
            not_opened();
        }
    });
}

pub fn without_the_right_to_run(path: &Path) -> io::Result<()> {
    let about = fs::metadata(path)?;

    if about.is_file() {
        let mode = about.permissions().mode() & !0o111;

        fs::set_permissions(path, fs::Permissions::from_mode(mode))?;
    }

    Ok(())
}

pub fn opened_as(path: &Path, mimes: &Mimes) -> Option<String> {
    const TEXT: &str = "text/plain";
    const STARTED_BY_ITS_ENDING: [&str; 12] = [
        "exe",
        "msi",
        "bat",
        "cmd",
        "com",
        "scr",
        "lnk",
        "jar",
        "appimage",
        "run",
        "msix",
        "flatpakref",
    ];
    const PROGRAMS: [&str; 10] = [
        "application/x-executable",
        "application/x-pie-executable",
        "application/x-sharedlib",
        "application/x-ms-dos-executable",
        "application/x-msdownload",
        "application/vnd.microsoft.portable-executable",
        "application/x-msi",
        "application/java-archive",
        "application/x-java-archive",
        "application/vnd.appimage",
    ];
    const SCRIPTS: [&str; 5] = ["desktop", "sh", "py", "pl", "rb"];

    let mime = mimes.of_a_file(path);
    let lineage = mimes.lineage(&mime);
    let ending = path
        .extension()
        .map(|ending| ending.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let is_among = |kinds: &[&str]| lineage.iter().any(|known| kinds.contains(&known.as_str()));

    if STARTED_BY_ITS_ENDING.contains(&ending.as_str()) {
        return None;
    }

    if SCRIPTS.contains(&ending.as_str()) {
        return Some(TEXT.to_owned());
    }

    if is_among(&PROGRAMS) {
        return is_among(&[TEXT]).then(|| TEXT.to_owned());
    }

    Some(mime)
}

pub fn load_preview(
    preview_id: u64,
    archive: PathBuf,
    entry: PathBuf,
    password: Option<Secret>,
    stop: Arc<AtomicBool>,
    post: Post<Message>,
) {
    thread::spawn(move || {
        let name = entry.to_string_lossy().into_owned();
        let watching = StopOnly(Arc::clone(&stop));
        let reading = Reading {
            owner: None,
            password: password.as_ref(),
            limits: Limits::default(),
            watching: &watching,
        };
        let bytes_of = |most| {
            read_entries(&archive, &|path| path == entry, &reading, most, most)
                .ok()
                .and_then(|items| items.into_iter().next())
                .map(|(_, bytes)| bytes)
        };

        let content = if is_photo_previewable(&name) {
            bytes_of(PREVIEW_IMAGE_MAX)
                .and_then(|bytes| vde_picture::made_small(&bytes, PREVIEW_SIDE).ok())
                .map(|small| PreviewContent::Image(Picture::from(small.pixels)))
        } else if is_text_previewable(&name) {
            bytes_of(PREVIEW_TEXT_MAX)
                .map(|bytes| PreviewContent::Text(String::from_utf8_lossy(&bytes).into_owned()))
        } else {
            None
        };

        if !stop.load(Ordering::Relaxed) {
            post.send(Message::PreviewLoaded(
                preview_id,
                content.unwrap_or(PreviewContent::Unavailable),
            ));
        }
    });
}

pub fn next_item_folder() -> io::Result<PathBuf> {
    Ok(session_dir()?.join(format!("item-{}", next_work_number())))
}

pub fn extract_into(
    folder: &Path,
    archive: &Path,
    entries: &[PathBuf],
    password: Option<&Secret>,
) -> Result<Vec<PathBuf>, Failure> {
    let reading = Reading {
        owner: None,
        password,
        limits: Limits::default(),
        watching: &vde_packing::Unwatched,
    };

    unpack_chosen(archive, folder, &reading, &|path| {
        entries.iter().any(|wanted| path.starts_with(wanted))
    })?;

    Ok(entries
        .iter()
        .map(|entry| folder.join(entry))
        .filter(|path| fs::symlink_metadata(path).is_ok())
        .collect())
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

pub fn bin_archive(path: PathBuf, bin: Bin, post: Post<Message>) {
    thread::spawn(move || {
        let work = Work::Bin(vec![path]);
        let outcome = work.done_by(&bin, &Going::new(|_| {}));

        if outcome.failed.is_empty() && !outcome.done.is_empty() {
            post.send(Message::ArchiveBinned(outcome.done));
        } else {
            post.send(Message::Status(words::status_bin_failed().to_owned()));
        }
    });
}

pub fn undo_bin(done: Vec<Done>, reopen: Option<PathBuf>, bin: Bin, post: Post<Message>) {
    thread::spawn(move || {
        let work = Work::Undo(done);
        let outcome = work.done_by(&bin, &Going::new(|_| {}));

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
            let small = vde_picture::made_small(&bytes, THUMB_SIDE).ok()?;

            Some((entry_path, Picture::from(small.pixels)))
        })
        .collect()
}

fn run_unpack(
    archive: &Path,
    into: &Path,
    chosen: Option<&HashSet<PathBuf>>,
    password: Option<&Secret>,
    move_to_bin: Option<&Bin>,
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

            return WorkOutcome::Failed(Arc::new(Failure::written(into, error)));
        }
    };

    if matches!(unpacked.top, Top::One(_)) {
        let _ = fs::remove_dir_all(&staging);
    }

    let files = count_files_below(&final_path);
    let binned_archive = move_to_bin.and_then(|bin| {
        let outcome = Work::Bin(vec![archive.to_path_buf()]).done_by(bin, &Going::new(|_| {}));

        outcome.failed.is_empty().then_some(outcome.done)
    });

    WorkOutcome::Unpacked {
        result_path: final_path,
        into: into.to_path_buf(),
        files,
        left_out: unpacked.left_out.len() as u64,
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

    let left_out = match pack_with(sources, &staging, &packing) {
        Ok(left_out) => left_out.len() as u64,
        Err(error) => return map_work_error(error),
    };

    let final_path = match move_to_free(&staging, into, OsStr::new(file_name)) {
        Ok(path) => path,

        Err(error) => {
            let _ = fs::remove_file(&staging);

            return WorkOutcome::Failed(Arc::new(Failure::written(into, error)));
        }
    };
    let size = fs::metadata(&final_path)
        .map(|meta| meta.len())
        .unwrap_or(0);

    WorkOutcome::Packed {
        archive: final_path,
        into: into.to_path_buf(),
        size,
        left_out,
    }
}

fn run_edit(
    asked: &Path,
    changes: &[Change],
    password: Option<&Secret>,
    summary: String,
    bin: &Bin,
    watcher: &ProgressWatcher,
) -> WorkOutcome {
    let failed = |failure| WorkOutcome::Failed(Arc::new(failure));
    let archive = match fs::canonicalize(asked) {
        Ok(archive) => archive,
        Err(error) => return failed(Failure::read(asked, error)),
    };
    let Some(parent) = archive.parent() else {
        return failed(Failure::NoFolderAbove { archive });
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

    if let Err(error) = edit(&archive, &staging, changes, &reading, Level::Normal) {
        return map_work_error(error);
    }

    let binned = Work::Bin(vec![archive.clone()]).done_by(bin, &Going::new(|_| {}));

    if let Some(trouble) = binned.failed.into_iter().next() {
        let _ = fs::remove_file(&staging);

        return failed(Failure::Bin(trouble));
    }

    if let Err(error) = moved_over_nothing(&staging, &archive) {
        let _ = Work::Undo(binned.done).done_by(bin, &Going::new(|_| {}));
        let _ = fs::remove_file(&staging);

        return failed(Failure::written(&archive, error));
    }

    let mut undo = binned.done;

    undo.push(Done::Made(archive));

    WorkOutcome::Edited {
        archive: asked.to_path_buf(),
        undo,
        summary,
    }
}

fn moved_over_nothing(from: &Path, to: &Path) -> io::Result<()> {
    match renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE) {
        Ok(()) => Ok(()),

        Err(Errno::INVAL | Errno::NOSYS | Errno::OPNOTSUPP) => {
            if fs::symlink_metadata(to).is_ok() {
                return Err(io::ErrorKind::AlreadyExists.into());
            }

            fs::rename(from, to)
        }

        Err(errno) => Err(errno.into()),
    }
}

pub fn move_to_free(from: &Path, into: &Path, wanted: &OsStr) -> io::Result<PathBuf> {
    const MOST_TRIED: u32 = 10_000;

    let is_folder = fs::symlink_metadata(from).is_ok_and(|meta| meta.is_dir());
    let bytes = wanted.as_bytes();

    let ending = bytes
        .iter()
        .rposition(|byte| *byte == b'.')
        .filter(|at| *at > 0 && !is_folder)
        .unwrap_or(bytes.len());

    for number in 1..MOST_TRIED {
        let name = match number {
            1 => wanted.to_os_string(),

            _ => OsString::from_vec(
                [
                    &bytes[..ending],
                    format!(" ({number})").as_bytes(),
                    &bytes[ending..],
                ]
                .concat(),
            ),
        };
        let to = into.join(name);

        match moved_over_nothing(from, &to) {
            Ok(()) => return Ok(to),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }

    Err(io::ErrorKind::AlreadyExists.into())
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
        PackingError::NameTaken { name, .. } => WorkOutcome::NameTaken(name_of(&name)),
        PackingError::Damaged { .. }
        | PackingError::DamagedZip { .. }
        | PackingError::DamagedSevenZip { .. } => WorkOutcome::Damaged,
        other => WorkOutcome::Failed(Arc::new(other.into())),
    }
}

fn notify_behind(outcome: &WorkOutcome, archive: &Path) {
    if cfg!(test) {
        return;
    }

    let told = |title: String, body: String| Tidings {
        program: words::app_name().to_owned(),
        icon: PROGRAM_ID.to_owned(),
        title,
        body,
        ..Tidings::default()
    };
    let about_the_archive = |title: &str| told(title.to_owned(), name_of(archive));

    let tidings = match outcome {
        WorkOutcome::Unpacked { into, files, .. } => told(
            words::unpacked_title().to_owned(),
            words::unpacked_summary(*files, name_of(into), name_of(archive)),
        ),

        WorkOutcome::Packed {
            archive,
            into,
            size,
            ..
        } => told(
            words::packed_title().to_owned(),
            words::packed_summary(name_of(into), name_of(archive), sized(*size)),
        ),

        WorkOutcome::Tested { files } => told(
            words::tested_title().to_owned(),
            words::tested_about(*files),
        ),

        WorkOutcome::Edited { summary, .. } => about_the_archive(summary),
        WorkOutcome::Stopped => return,
        WorkOutcome::WrongPassword => about_the_archive(words::password_wrong()),
        WorkOutcome::NeedsPassword => about_the_archive(words::locked_title()),
        WorkOutcome::NoRoom { .. } => about_the_archive(words::no_room_title()),
        WorkOutcome::Damaged => about_the_archive(words::damaged_title()),
        WorkOutcome::UnsafeNames => about_the_archive(words::unsafe_title()),
        WorkOutcome::NameTaken(name) => about_the_archive(&words::status_name_taken(name.clone())),
        WorkOutcome::Failed(failure) => told(name_of(archive), failure.to_string()),
    };

    if let Err(error) = tidings.left(PROGRAM_ID, 0) {
        eprintln!("{PROGRAM_ID}: nobody was told: {error}");
    }
}
