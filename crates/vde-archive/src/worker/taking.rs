use std::{
    ffi::OsStr,
    fs::{self, DirBuilder, File},
    io,
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    process,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::Duration,
};

use parking_lot::{Mutex, RwLock};
use rustix::{
    fs::{FlockOperation, OFlags, flock},
    process::geteuid,
};
use vde_core::Secret;
use vde_packing::{Limits, Reading, Watching, unpack_chosen};
use vde_programs::{Mimes, Openers, open};
use vde_toolkit::Post;
use vde_work::name_of;

use super::next_work_number;
use crate::{app::Message, error::Failure, words};

const FOLDER_NAME: &str = "vde-archive-";

static SESSION: Session = Session::new();

pub struct Session {
    folder: Mutex<Option<Held>>,
    unpacking: RwLock<()>,
    has_ended: AtomicBool,
}

pub struct Held {
    pub path: PathBuf,
    _locked: File,
}

impl Session {
    pub const fn new() -> Self {
        Self {
            folder: Mutex::new(None),
            unpacking: RwLock::new(()),
            has_ended: AtomicBool::new(false),
        }
    }

    pub fn ends(&self) {
        const MOST_WAITED: Duration = Duration::from_secs(5);

        self.has_ended.store(true, Ordering::Relaxed);

        let _nothing_is_unpacked = self.unpacking.try_write_for(MOST_WAITED);

        if let Some(held) = self.folder.lock().take() {
            let _ = fs::remove_dir_all(&held.path);
        }
    }

    pub fn unpacked(
        &self,
        base: &Path,
        (archive, entries): (&Path, &[PathBuf]),
        password: Option<&Secret>,
        begun: &dyn Fn(&Path),
    ) -> Result<Vec<PathBuf>, Failure> {
        let _unpacks = self.unpacking.read();

        if self.is_stopped() {
            return Err(vde_packing::Error::Stopped.into());
        }

        let folder = self
            .folder_below(base)
            .map_err(|source| Failure::written(archive, source))?
            .join(format!("item-{}", next_work_number()));

        begun(&folder);

        let reading = Reading {
            owner: None,
            password,
            limits: Limits::default(),
            watching: self,
        };

        unpack_chosen(archive, &folder, &reading, entries)?;

        Ok(entries
            .iter()
            .map(|entry| folder.join(entry))
            .filter(|path| fs::symlink_metadata(path).is_ok())
            .collect())
    }

    fn folder_below(&self, base: &Path) -> io::Result<PathBuf> {
        let mut folder = self.folder.lock();

        if let Some(held) = folder.as_ref()
            && fs::symlink_metadata(&held.path).is_ok_and(|about| about.is_dir())
        {
            return Ok(held.path.clone());
        }

        let held = private_folder_below(base)?;
        let path = held.path.clone();

        *folder = Some(held);
        Ok(path)
    }
}

impl Watching for Session {
    fn expect(&self, _: u64) {}

    fn advance(&self, _: u64) {}

    fn at(&self, _: &OsStr) {}

    fn is_stopped(&self) -> bool {
        self.has_ended.load(Ordering::Relaxed)
    }
}

pub fn cleanup_session_dir() {
    SESSION.ends();
}

pub fn clear_what_was_left() {
    thread::spawn(|| clear_what_was_left_in(&folder_for_now()));
}

pub fn clear_what_was_left_in(base: &Path) {
    let is_number = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    let Ok(all) = fs::read_dir(base) else {
        return;
    };

    for one in all.flatten() {
        let is_of_a_session = one
            .file_name()
            .to_str()
            .and_then(|name| name.strip_prefix(FOLDER_NAME))
            .is_some_and(|rest| rest.splitn(2, '-').all(is_number));

        if is_of_a_session && let Ok(_nobody_has_it) = locked(&one.path()) {
            let _ = fs::remove_dir_all(one.path());
        }
    }
}

pub fn unpacked_for_now(
    archive: &Path,
    entries: &[PathBuf],
    password: Option<&Secret>,
    begun: &dyn Fn(&Path),
) -> Result<Vec<PathBuf>, Failure> {
    SESSION.unpacked(&folder_for_now(), (archive, entries), password, begun)
}

pub fn private_folder_below(base: &Path) -> io::Result<Held> {
    const MOST_TRIED: u32 = 100;

    let name = format!("{FOLDER_NAME}{}", process::id());

    for number in 0..MOST_TRIED {
        let path = match number {
            0 => base.join(&name),
            _ => base.join(format!("{name}-{number}")),
        };

        match DirBuilder::new().mode(0o700).create(&path) {
            Ok(()) => {
                if let Ok(locked) = locked(&path) {
                    return Ok(Held {
                        path,
                        _locked: locked,
                    });
                }
            }

            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }

    Err(io::ErrorKind::AlreadyExists.into())
}

pub fn copy_out(
    archive: PathBuf,
    entries: Vec<PathBuf>,
    password: Option<Secret>,
    post: Post<Message>,
) {
    thread::spawn(move || {
        let copied = unpacked_for_now(&archive, &entries, password.as_ref(), &|_| {});

        post.send(match copied {
            Ok(paths) => Message::CopiedOut(paths),
            Err(failure) => Message::Status(failure.to_string()),
        })
    });
}

pub fn open_entry(archive: PathBuf, entry: PathBuf, password: Option<Secret>, post: Post<Message>) {
    thread::spawn(move || {
        let not_opened = || post.send(Message::Status(words::status_open_failed(name_of(&entry))));
        let extracted = unpacked_for_now(
            &archive,
            std::slice::from_ref(&entry),
            password.as_ref(),
            &|_| {},
        );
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

fn folder_for_now() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|path| path.is_dir())
        .unwrap_or_else(std::env::temp_dir)
}

fn locked(folder: &Path) -> io::Result<File> {
    let only_a_folder = OFlags::DIRECTORY | OFlags::NOFOLLOW;
    let opened = File::options()
        .read(true)
        .custom_flags(only_a_folder.bits().cast_signed())
        .open(folder)?;
    let about = opened.metadata()?;

    if about.uid() != geteuid().as_raw() {
        return Err(io::ErrorKind::PermissionDenied.into());
    }

    flock(&opened, FlockOperation::NonBlockingLockExclusive)?;

    let now = fs::symlink_metadata(folder)?;

    if (now.dev(), now.ino()) != (about.dev(), about.ino()) {
        return Err(io::ErrorKind::NotFound.into());
    }

    Ok(opened)
}
