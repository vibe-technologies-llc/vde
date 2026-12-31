use std::{
    fs::{self, File, Metadata, OpenOptions, Permissions},
    io::{self, Write},
    os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt, fchown},
    path::{Path, PathBuf},
    process,
    sync::atomic::{AtomicU64, Ordering},
};

use rustix::{
    fs::{Access, XattrFlags, access, fgetxattr, flistxattr, fsetxattr},
    io::Errno,
};

use crate::error::{Error, Result};

pub(super) fn replace(aim: &Path, held: &File, before: &Metadata, bytes: &[u8]) -> Result<()> {
    let failed = |source| Error::Write {
        path: aim.to_path_buf(),
        source,
    };

    access(aim, Access::WRITE_OK).map_err(|errno| failed(errno.into()))?;

    let folder = aim.parent().unwrap_or(Path::new("/"));
    let part = part_in(folder);
    let put = written(&part, held, before, bytes)
        .map_err(failed)
        .and_then(|is_owned_alike| {
            let now = fs::metadata(aim).map_err(failed)?;

            if stamp_of(&now) != stamp_of(before) {
                return Err(Error::Changed {
                    path: aim.to_path_buf(),
                });
            }

            if is_owned_alike && before.nlink() == 1 {
                fs::rename(&part, aim).map_err(failed)
            } else {
                poured_over(&part, aim).map_err(|source| Error::HalfWritten {
                    path: aim.to_path_buf(),
                    kept: part.clone(),
                    source,
                })
            }
        });

    if !matches!(put, Err(Error::HalfWritten { .. })) {
        match fs::remove_file(&part) {
            Err(source) if source.kind() != io::ErrorKind::NotFound && put.is_ok() => {
                return Err(failed(source));
            }

            _ => {}
        }
    }

    put
}

pub fn written_like(part: &Path, like: &Path, bytes: &[u8]) -> io::Result<()> {
    let held = File::open(like)?;
    let before = held.metadata()?;

    let put = put(begun(part)?, &held, &before, bytes).and_then(|is_owned_alike| {
        if is_owned_alike {
            Ok(())
        } else {
            fs::set_permissions(part, rights_among_others(before.mode()))
        }
    });

    if put.is_err() {
        let _ = fs::remove_file(part);
    }

    put
}

fn stamp_of(about: &Metadata) -> (u64, u64, u64, i64, i64) {
    (
        about.dev(),
        about.ino(),
        about.len(),
        about.mtime(),
        about.mtime_nsec(),
    )
}

fn part_in(folder: &Path) -> PathBuf {
    static NUMBER: AtomicU64 = AtomicU64::new(0);

    let number = NUMBER.fetch_add(1, Ordering::Relaxed);

    folder.join(format!(".vde-turn-{}-{number}", process::id()))
}

fn written(part: &Path, held: &File, before: &Metadata, bytes: &[u8]) -> io::Result<bool> {
    put(begun(part)?, held, before, bytes)
}

fn begun(part: &Path) -> io::Result<File> {
    const ONLY_THE_OWNER: u32 = 0o600;

    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(ONLY_THE_OWNER)
        .open(part)
}

fn put(mut file: File, held: &File, before: &Metadata, bytes: &[u8]) -> io::Result<bool> {
    const RIGHTS: u32 = 0o7777;

    file.write_all(bytes)?;

    let own = file.metadata()?;
    let is_owned_alike = (own.uid(), own.gid()) == (before.uid(), before.gid())
        || fchown(&file, Some(before.uid()), Some(before.gid())).is_ok();

    if is_owned_alike {
        file.set_permissions(Permissions::from_mode(before.mode() & RIGHTS))?;
        keep_the_attributes(held, &file)?;
    }

    file.sync_all()?;
    Ok(is_owned_alike)
}

fn rights_among_others(mode: u32) -> Permissions {
    const OWNER_AND_OTHERS: u32 = 0o707;
    const OTHERS: u32 = 0o007;

    Permissions::from_mode(mode & (OWNER_AND_OTHERS | (mode & OTHERS) << 3))
}

fn keep_the_attributes(from: &File, to: &File) -> io::Result<()> {
    let Some(names) = filled(|into| flistxattr(from, into))? else {
        return Ok(());
    };

    for name in names.split(|byte| *byte == 0) {
        if name.is_empty() {
            continue;
        }

        let kept = filled(|into| fgetxattr(from, name, into)).and_then(|value| match value {
            Some(value) => {
                fsetxattr(to, name, &value, XattrFlags::empty()).map_err(io::Error::from)
            }

            None => Ok(()),
        });
        let is_of_the_machine = name.starts_with(b"security.") || name.starts_with(b"trusted.");

        match kept {
            Err(error) if !is_of_the_machine => return Err(error),
            _ => {}
        }
    }

    Ok(())
}

fn filled(ask: impl Fn(&mut [u8]) -> rustix::io::Result<usize>) -> io::Result<Option<Vec<u8>>> {
    const MOST: usize = 64 << 10;

    let mut bytes = vec![0; MOST];

    match ask(&mut bytes) {
        Ok(length) => {
            bytes.truncate(length);
            Ok(Some(bytes))
        }

        Err(Errno::NOTSUP | Errno::NODATA) => Ok(None),
        Err(errno) => Err(errno.into()),
    }
}

fn poured_over(part: &Path, aim: &Path) -> io::Result<()> {
    let mut from = File::open(part)?;
    let mut into = OpenOptions::new().write(true).open(aim)?;

    let length = io::copy(&mut from, &mut into)?;

    into.set_len(length)?;
    into.sync_all()
}

#[cfg(test)]
mod tests {
    use std::{
        fs::{self, File, Permissions},
        io,
        os::unix::fs::PermissionsExt,
    };

    use rustix::fs::{XattrFlags, fsetxattr};

    use super::{filled, rights_among_others, written_like};
    use crate::made::scratch;

    #[test]
    fn what_is_written_like_another_has_its_rights_and_attributes_and_goes_over_no_file() {
        const NAME: &str = "user.vde.test";

        let folder = scratch("written-like");
        let (like, part) = (folder.join("like"), folder.join("part"));

        fs::write(&like, "old").unwrap();
        fs::set_permissions(&like, Permissions::from_mode(0o640)).unwrap();

        let has_attributes = fsetxattr(
            File::open(&like).unwrap(),
            NAME,
            b"kept",
            XattrFlags::empty(),
        )
        .is_ok();

        written_like(&part, &like, b"new").unwrap();

        let written = File::open(&part).unwrap();
        let mode = written.metadata().unwrap().permissions().mode();
        let kept = filled(|into| rustix::fs::fgetxattr(&written, NAME, into)).unwrap();

        assert_eq!(fs::read(&part).unwrap(), b"new");
        assert_eq!(mode & 0o777, 0o640);
        assert_eq!(kept.is_some_and(|kept| kept == b"kept"), has_attributes);

        let again = written_like(&part, &like, b"newer").unwrap_err();

        assert_eq!(again.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&part).unwrap(), b"new");
    }

    #[test]
    fn a_group_of_its_own_is_given_no_more_than_everybody() {
        for (before, after) in [
            (0o664, 0o644),
            (0o640, 0o600),
            (0o600, 0o600),
            (0o775, 0o755),
        ] {
            assert_eq!(rights_among_others(before).mode(), after, "{before:o}");
        }
    }
}
