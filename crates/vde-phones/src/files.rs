use std::{
    fs, io,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    slice,
    sync::Arc,
    thread,
};

use vde_programs::{FOLDER, Mimes, Openers, is_a_program, open, own, visit};
use vde_tether::{Destination, IntoFolder, Item, Landing, Reached, TransferId};

use crate::clean::clean_http_address;

pub const DISK_RESERVE: u64 = 256 * 1024 * 1024;
const ACTIVATION_TOKEN: &str = "XDG_ACTIVATION_TOKEN";

pub type RoomCheck = Arc<dyn Fn(&Path) -> io::Result<u64> + Send + Sync>;

pub fn default_room_check() -> RoomCheck {
    Arc::new(IntoFolder::room)
}

pub fn default_downloads_folder() -> PathBuf {
    vde_programs::own_folder("XDG_DOWNLOAD_DIR", "Downloads")
        .or_else(|| std::env::home_dir().map(|home| home.join("Downloads")))
        .unwrap_or_else(std::env::temp_dir)
}

pub fn check_room(
    folder: &Path,
    needed: u64,
    reserve: u64,
    room: &RoomCheck,
) -> Result<(), (u64, u64)> {
    let Ok(free) = room(folder) else {
        return Ok(());
    };
    let usable = free.saturating_sub(reserve);

    if usable < needed {
        Err((usable, needed))
    } else {
        Ok(())
    }
}

pub struct BoundedFolder {
    inner: IntoFolder,
    folder: PathBuf,
    reserve: u64,
    room: RoomCheck,
}

impl BoundedFolder {
    pub fn new(folder: PathBuf, transfer: TransferId, reserve: u64, room: RoomCheck) -> Self {
        let inner = IntoFolder::new(folder.clone(), transfer);

        Self {
            inner,
            folder,
            reserve,
            room,
        }
    }

    pub fn has_begun(&self) -> bool {
        self.inner.has_begun()
    }

    fn ensure_room(&self, needed: u64) -> io::Result<()> {
        if check_room(&self.folder, needed, self.reserve, &self.room).is_err() {
            return Err(io::Error::new(
                io::ErrorKind::StorageFull,
                "not enough free disk space",
            ));
        }

        Ok(())
    }
}

impl Destination for BoundedFolder {
    fn reached(&mut self) -> io::Result<Reached> {
        self.ensure_room(0)?;
        self.inner.reached()
    }

    fn begin(&mut self, index: u32, item: &Item) -> io::Result<Box<dyn Landing>> {
        self.ensure_room(item.size())?;
        self.inner.begin(index, item)
    }

    fn ended(&mut self, index: u32, item: &Item, landing: Box<dyn Landing>) -> io::Result<()> {
        self.inner.ended(index, item, landing)
    }

    fn finish(&mut self) -> io::Result<Vec<String>> {
        self.inner.finish()
    }

    fn abandon(&mut self) -> io::Result<()> {
        self.inner.abandon()
    }
}

pub fn is_executable_or_program(path: &Path) -> bool {
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return true;
    };

    if metadata.is_dir() {
        return false;
    }

    if metadata.is_symlink() {
        return true;
    }

    if metadata.permissions().mode() & 0o111 != 0 {
        return true;
    }

    if path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            ext.eq_ignore_ascii_case("desktop") || ext.eq_ignore_ascii_case("appimage")
        })
    {
        return true;
    }

    let mimes = Mimes::load();
    let kind = mimes.of_a_file(path);

    kind == "application/x-desktop" || is_a_program(&mimes, &kind)
}

pub fn show_in_files(path: PathBuf, token: Option<String>) {
    thread::spawn(move || {
        let folder = path.parent().unwrap_or(&path);
        let environment = env_for(token);

        match own("vde-files") {
            Some(mut files) if path.exists() => {
                files.command = files.command.replace("%f", "--show %f");

                if let Err(error) = open(&files, slice::from_ref(&path), &environment) {
                    tracing::warn!(%error, path = %path.display(), "could not show file in Files");
                }
            }

            _ => {
                let mimes = Mimes::load();
                let openers = Openers::load();

                if let Some(program) = openers.of(FOLDER, &mimes).first() {
                    let _ = open(program, &[folder.to_path_buf()], &environment);
                }
            }
        }
    });
}

pub fn open_received_file(path: PathBuf, token: Option<String>) {
    thread::spawn(move || {
        if is_executable_or_program(&path) {
            show_in_files(path, token);
            return;
        }

        let mimes = Mimes::load();
        let kind = mimes.of_a_file(&path);
        let openers = Openers::load();
        let environment = env_for(token);

        if let Some(program) = openers.of(&kind, &mimes).first()
            && let Err(error) = open(program, slice::from_ref(&path), &environment)
        {
            tracing::warn!(%error, path = %path.display(), "could not open received file");
        }
    });
}

pub fn open_received_link(address: String, token: Option<String>) {
    let Some(address) = clean_http_address(&address) else {
        return;
    };

    thread::spawn(move || {
        let scheme = address
            .split_once(':')
            .map_or("https", |(scheme, _)| scheme);
        let openers = Openers::load();
        let mimes = Mimes::load();
        let environment = env_for(token);

        if let Some(program) = openers
            .of(&format!("x-scheme-handler/{scheme}"), &mimes)
            .first()
            && let Err(error) = visit(program, &address, &environment)
        {
            tracing::warn!(%error, "could not open received link");
        }
    });
}

fn env_for(token: Option<String>) -> Vec<(&'static str, String)> {
    token
        .map(|token| (ACTIVATION_TOKEN, token))
        .into_iter()
        .collect()
}

#[cfg(test)]
mod tests {
    use std::{
        env, fs,
        os::unix::fs::PermissionsExt,
        path::PathBuf,
        process,
        sync::{
            Arc,
            atomic::{AtomicU64, Ordering},
        },
    };

    use super::{check_room, is_executable_or_program};

    fn scratch(name: &str) -> PathBuf {
        static COUNT: AtomicU64 = AtomicU64::new(0);

        let n = COUNT.fetch_add(1, Ordering::Relaxed);
        let folder = env::temp_dir().join(format!("vde-phones-files-{name}-{}-{n}", process::id()));

        fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn programs_and_scripts_are_never_marked_safe_to_open_while_documents_and_folders_are() {
        let folder = scratch("program-check");
        let photo = folder.join("holiday.jpg");
        let script = folder.join("run.sh");
        let binary = folder.join("tool");
        let desktop = folder.join("launch.desktop");
        let subdir = folder.join("album");

        fs::write(&photo, b"\xff\xd8\xff\xe0").unwrap();
        fs::write(&script, b"#!/bin/sh\necho hi\n").unwrap();
        fs::write(&binary, b"\x7fELF\x02\x01\x01\0").unwrap();
        fs::set_permissions(&binary, fs::Permissions::from_mode(0o755)).unwrap();
        fs::write(&desktop, b"[Desktop Entry]\nName=Bad\nExec=sh\n").unwrap();
        fs::create_dir_all(&subdir).unwrap();

        assert!(!is_executable_or_program(&photo));
        assert!(!is_executable_or_program(&subdir));
        assert!(is_executable_or_program(&script));
        assert!(is_executable_or_program(&binary));
        assert!(is_executable_or_program(&desktop));

        let _ = fs::remove_dir_all(folder);
    }

    #[test]
    fn room_check_keeps_the_reserve_so_the_disk_cannot_fill_to_the_last_byte() {
        let room = Arc::new(|_: &std::path::Path| Ok(1000_u64));

        assert!(check_room(std::path::Path::new("/tmp"), 500, 400, &(room.clone() as _)).is_ok());
        assert_eq!(
            check_room(std::path::Path::new("/tmp"), 700, 400, &(room as _)),
            Err((600, 700))
        );
    }
}
