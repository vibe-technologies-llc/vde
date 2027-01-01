use std::{
    fs::{self, DirBuilder, File, OpenOptions},
    io::{self, Read, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt},
    path::Path,
};

use rustix::fs::{FileType, Mode, OFlags, Stat, fstat, open, stat};

pub enum Unread {
    Failed(io::Error),
    NotTrusted,
}

pub fn of_the_owner_alone(path: &Path, owner: u32, longest: u64) -> Result<Option<String>, Unread> {
    let failed = |errno: rustix::io::Errno| Unread::Failed(errno.into());
    let file = match open(
        path,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::NOCTTY | OFlags::CLOEXEC,
        Mode::empty(),
    ) {
        Ok(file) => File::from(file),
        Err(rustix::io::Errno::NOENT) => return Ok(None),
        Err(errno) => return Err(failed(errno)),
    };

    let held = fstat(&file).map_err(failed)?;
    let folder = path.parent().unwrap_or(Path::new("/"));
    let around = stat(folder).map_err(failed)?;
    let is_a_file = FileType::from_raw_mode(held.st_mode) == FileType::RegularFile;

    if !is_a_file || [held, around].iter().any(|held| !is_only_of(held, owner)) {
        return Err(Unread::NotTrusted);
    }

    let mut said = String::new();

    file.take(longest)
        .read_to_string(&mut said)
        .map_err(Unread::Failed)?;
    Ok(Some(said))
}

pub fn for_all_to_read(path: &Path, content: &str) -> io::Result<()> {
    const READ_BY_ALL: u32 = 0o644;
    const ENTERED_BY_ALL: u32 = 0o755;

    if let Some(folder) = path.parent().filter(|folder| !folder.is_dir()) {
        DirBuilder::new()
            .recursive(true)
            .mode(ENTERED_BY_ALL)
            .create(folder)?;
        fs::set_permissions(folder, fs::Permissions::from_mode(ENTERED_BY_ALL))?;
    }

    let beside = path.with_added_extension("new");

    match fs::remove_file(&beside) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }

    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(READ_BY_ALL)
        .open(&beside)?;

    file.set_permissions(fs::Permissions::from_mode(READ_BY_ALL))?;
    file.write_all(content.as_bytes())?;
    file.sync_all()?;
    fs::rename(&beside, path)
}

fn is_only_of(held: &Stat, owner: u32) -> bool {
    const WRITABLE_BY_OTHERS: u32 = 0o022;

    held.st_uid == owner && held.st_mode & WRITABLE_BY_OTHERS == 0
}
