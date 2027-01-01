use std::{
    fs::{self, DirBuilder, File, OpenOptions},
    io::{self, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt},
    path::Path,
};

pub fn written_whole(path: &Path, text: &str) -> io::Result<()> {
    const READ_BY_ALL: u32 = 0o644;

    let beside = path.with_added_extension("new");

    gone(&beside)?;

    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(READ_BY_ALL)
        .open(&beside)?;

    file.set_permissions(fs::Permissions::from_mode(READ_BY_ALL))?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    fs::rename(&beside, path)?;
    path.parent().map_or(Ok(()), settled)
}

pub fn settled(folder: &Path) -> io::Result<()> {
    match File::open(folder) {
        Ok(folder) => folder.sync_all(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

pub fn held(folder: &Path) -> io::Result<File> {
    made(folder)?;

    let folder = File::open(folder)?;

    folder.lock()?;
    Ok(folder)
}

pub fn made(folder: &Path) -> io::Result<()> {
    const ENTERED_BY_ALL: u32 = 0o755;

    DirBuilder::new()
        .recursive(true)
        .mode(ENTERED_BY_ALL)
        .create(folder)
}

pub fn gone(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}
