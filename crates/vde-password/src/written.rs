use std::{
    fs::{self, DirBuilder, OpenOptions},
    io::{self, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt},
    path::Path,
};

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
