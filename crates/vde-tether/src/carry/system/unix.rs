use std::{
    fs::{self, DirBuilder, DirEntry, File},
    io,
    os::unix::fs::{DirBuilderExt as _, FileExt},
    path::{Path, PathBuf},
};

use rustix::{
    fs::{CWD, RenameFlags, renameat_with, statvfs},
    io::Errno,
};

pub(in crate::carry) fn make_hidden_dir(path: &Path) -> io::Result<()> {
    DirBuilder::new().recursive(true).mode(0o700).create(path)
}

pub(in crate::carry) fn make_private_dir(path: &Path) -> io::Result<()> {
    DirBuilder::new().recursive(true).mode(0o700).create(path)
}

pub(in crate::carry) fn free_room(folder: &Path) -> io::Result<u64> {
    let about = statvfs(folder)?;

    Ok(about.f_bavail.saturating_mul(about.f_frsize))
}

pub(in crate::carry) fn rename_if_free(from: &Path, to: &Path) -> io::Result<bool> {
    match renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE) {
        Ok(()) => Ok(true),
        Err(Errno::EXIST | Errno::NOTEMPTY) => Ok(false),

        Err(Errno::INVAL | Errno::NOSYS | Errno::OPNOTSUPP) => {
            if fs::symlink_metadata(to).is_err() {
                fs::rename(from, to).map(|()| true)
            } else {
                Ok(false)
            }
        }

        Err(error) => Err(error.into()),
    }
}

#[cfg(any(target_os = "linux", target_os = "android"))]
pub(in crate::carry) fn uses_windows_names(folder: &Path) -> bool {
    const FAT: u64 = 0x4d44;
    const EXFAT: u64 = 0x2011_bab0;
    const NTFS: u64 = 0x5346_544e;
    const NTFS3: u64 = 0x7366_746e;
    const SMB: u64 = 0x517b;
    const SMB2: u64 = 0xfe53_4d42;
    const CIFS: u64 = 0xff53_4d42;

    let Some(existing) = folder.ancestors().find(|ancestor| ancestor.exists()) else {
        return false;
    };

    rustix::fs::statfs(existing).is_ok_and(|about| {
        matches!(
            about.f_type as u64,
            FAT | EXFAT | NTFS | NTFS3 | SMB | SMB2 | CIFS
        )
    })
}

#[cfg(not(any(target_os = "linux", target_os = "android")))]
pub(in crate::carry) fn uses_windows_names(_: &Path) -> bool {
    false
}

pub(in crate::carry) fn fs_path(path: &Path) -> PathBuf {
    path.to_path_buf()
}

pub(in crate::carry) fn read_at(file: &File, at: u64, into: &mut [u8]) -> io::Result<usize> {
    loop {
        match FileExt::read_at(file, into, at) {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            read => return read,
        }
    }
}

pub(in crate::carry) fn write_all_at(file: &File, at: u64, bytes: &[u8]) -> io::Result<()> {
    FileExt::write_all_at(file, bytes, at)
}

pub(in crate::carry) fn is_link(entry: &DirEntry, _: Option<&Path>) -> io::Result<bool> {
    Ok(entry.file_type()?.is_symlink())
}

pub(in crate::carry) fn is_plain_dir(path: &Path) -> io::Result<bool> {
    let kind = fs::symlink_metadata(path)?.file_type();

    Ok(kind.is_dir() && !kind.is_symlink())
}

pub(in crate::carry) fn is_plain_dir_entry(entry: &DirEntry) -> io::Result<bool> {
    let kind = entry.file_type()?;

    Ok(kind.is_dir() && !kind.is_symlink())
}

pub(in crate::carry) fn canonical_root(_: &Path) -> Option<PathBuf> {
    None
}

pub(in crate::carry) fn check_readable(_: &Path) -> io::Result<()> {
    Ok(())
}

pub(in crate::carry) fn open_for_reading(path: &Path) -> io::Result<File> {
    File::open(path)
}
