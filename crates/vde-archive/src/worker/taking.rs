use std::{
    fs::{self, DirBuilder},
    io,
    os::unix::fs::{DirBuilderExt, PermissionsExt},
    path::{Path, PathBuf},
    process,
    sync::LazyLock,
    thread,
};

use parking_lot::Mutex;
use vde_core::Secret;
use vde_packing::{Limits, Reading, unpack_chosen};
use vde_programs::{Mimes, Openers, open};
use vde_toolkit::Post;
use vde_work::name_of;

use super::next_work_number;
use crate::{app::Message, error::Failure, words};

pub(super) static SESSION_DIR: LazyLock<Mutex<Option<PathBuf>>> =
    LazyLock::new(|| Mutex::new(None));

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
