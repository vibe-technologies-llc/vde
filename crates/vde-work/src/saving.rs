use std::{
    fs::{self, File, Metadata, OpenOptions, Permissions},
    io::{self, BufWriter, Write},
    os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt, fchown},
    path::{Path, PathBuf},
};

use rustix::{
    fs::{Access, XattrFlags, access, fsetxattr},
    io::Errno,
};

use crate::{
    copying::{Keeps, held_as, is_a_loss, names_of_attributes, part_in},
    held::Owner,
    words,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    device: u64,
    file: u64,
    length: u64,
    changed_at: (i64, i64),
}

#[derive(Debug, thiserror::Error)]
pub enum Unsaved {
    #[error("{}", words::changed_by_another(path.display()))]
    Changed { path: PathBuf },
    #[error("{}", words::only_to_be_read(path.display()))]
    ReadOnly { path: PathBuf },
    #[error("{}", words::no_file(path.display()))]
    NotAFile { path: PathBuf },
    #[error("{}", words::not_written(path.display()))]
    Write {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{}", words::half_written(kept.display(), path.display()))]
    HalfWritten {
        path: PathBuf,
        kept: PathBuf,
        #[source]
        source: io::Error,
    },
}

impl Stamp {
    fn of_what_is(about: &Metadata) -> Self {
        Self {
            device: about.dev(),
            file: about.ino(),
            length: about.len(),
            changed_at: (about.mtime(), about.mtime_nsec()),
        }
    }

    pub fn of_open(file: &File) -> io::Result<Self> {
        Ok(Self::of_what_is(&file.metadata()?))
    }

    pub fn of(path: &Path) -> io::Result<Option<Self>> {
        Ok(about(path)?.as_ref().map(Self::of_what_is))
    }

    pub fn written(self) -> String {
        let (seconds, nanos) = self.changed_at;

        format!(
            "{} {} {} {seconds} {nanos}",
            self.device, self.file, self.length
        )
    }

    pub fn read(written: &str) -> Option<Self> {
        let mut parts = written.split(' ');

        let mut next = || parts.next();

        let stamp = Self {
            device: next()?.parse().ok()?,
            file: next()?.parse().ok()?,
            length: next()?.parse().ok()?,
            changed_at: (next()?.parse().ok()?, next()?.parse().ok()?),
        };

        next().is_none().then_some(stamp)
    }

    pub fn is_unchanged_whatever_the_drive_is_numbered(self, now: Self) -> bool {
        Self {
            device: now.device,
            ..self
        } == now
    }
}

fn stays_after_a_power_cut(file: &Path) -> io::Result<()> {
    let folder = File::open(file.parent().unwrap_or(Path::new("/")));

    match folder.and_then(|folder| folder.sync_all()) {
        Err(error) if Errno::from_io_error(&error) == Some(Errno::IO) => Err(error),
        _ => Ok(()),
    }
}

pub fn saved(
    path: &Path,
    expected: Option<Option<Stamp>>,
    write: impl FnOnce(&mut dyn Write) -> io::Result<()>,
) -> Result<Stamp, Unsaved> {
    let failed = |source| Unsaved::Write {
        path: path.to_path_buf(),
        source,
    };
    let changed = || Unsaved::Changed {
        path: path.to_path_buf(),
    };

    let aim = aim_of(path).map_err(failed)?;
    let before = about(&aim).map_err(failed)?;

    if let Some(before) = &before {
        if !before.is_file() {
            return Err(Unsaved::NotAFile {
                path: path.to_path_buf(),
            });
        }

        match access(&aim, Access::WRITE_OK) {
            Ok(()) => {}

            Err(Errno::ACCESS | Errno::ROFS | Errno::PERM) => {
                return Err(Unsaved::ReadOnly {
                    path: path.to_path_buf(),
                });
            }

            Err(errno) => return Err(failed(errno.into())),
        }
    }

    let stands = before.as_ref().map(Stamp::of_what_is);

    if expected.is_some_and(|expected| expected != stands) {
        return Err(changed());
    }

    let part = part_in(aim.parent().unwrap_or(Path::new("/")));
    let written = written(&part, &aim, before.as_ref(), write).map_err(failed);

    let put = written.and_then(|is_owned_alike| {
        if Stamp::of(&aim).map_err(failed)? != stands {
            return Err(changed());
        }

        let has_other_names = before.as_ref().is_some_and(|before| before.nlink() > 1);

        if is_owned_alike && !has_other_names {
            return fs::rename(&part, &aim)
                .and_then(|()| stays_after_a_power_cut(&aim))
                .map_err(failed);
        }

        poured_over(&part, &aim).map_err(|source| Unsaved::HalfWritten {
            path: path.to_path_buf(),
            kept: part.clone(),
            source,
        })
    });

    if !matches!(put, Err(Unsaved::HalfWritten { .. })) {
        let _ = fs::remove_file(&part);
    }

    put?;
    Stamp::of(&aim)
        .map_err(failed)?
        .ok_or_else(|| failed(io::ErrorKind::NotFound.into()))
}

fn about(path: &Path) -> io::Result<Option<Metadata>> {
    match fs::metadata(path) {
        Ok(about) => Ok(Some(about)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn aim_of(path: &Path) -> io::Result<PathBuf> {
    const MOST_LINKS: usize = 40;

    let mut aim = path.to_path_buf();

    for _ in 0..MOST_LINKS {
        match fs::read_link(&aim) {
            Ok(to) => aim = aim.parent().unwrap_or(Path::new("/")).join(to),

            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::InvalidInput | io::ErrorKind::NotFound
                ) =>
            {
                return Ok(aim);
            }

            Err(error) => return Err(error),
        }
    }

    Err(Errno::LOOP.into())
}

fn written(
    part: &Path,
    aim: &Path,
    before: Option<&Metadata>,
    write: impl FnOnce(&mut dyn Write) -> io::Result<()>,
) -> io::Result<bool> {
    const ONLY_THE_OWNER: u32 = 0o600;
    const AS_ANY_FILE: u32 = 0o666;
    const RIGHTS: u32 = 0o7777;

    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(if before.is_some() {
            ONLY_THE_OWNER
        } else {
            AS_ANY_FILE
        })
        .open(part)?;
    let mut into = BufWriter::new(file);

    write(&mut into)?;

    let file = into.into_inner().map_err(io::IntoInnerError::into_error)?;
    let mut is_owned_alike = true;

    if let Some(before) = before {
        let own = file.metadata()?;

        if (own.uid(), own.gid()) != (before.uid(), before.gid()) {
            is_owned_alike = fchown(&file, Some(before.uid()), Some(before.gid())).is_ok();
        }

        if is_owned_alike {
            file.set_permissions(Permissions::from_mode(before.mode() & RIGHTS))?;
            keep_the_attributes(&File::open(aim)?, &file)?;
        }
    }

    file.sync_all()?;
    Ok(is_owned_alike)
}

fn keep_the_attributes(from: &File, to: &File) -> io::Result<()> {
    const ALL: Keeps = Keeps {
        owner: Owner::WhoeverCopies,
        everything: true,
    };

    for name in names_of_attributes(from, ALL) {
        let kept =
            held_as(from, &name).and_then(|held| fsetxattr(to, &*name, &held, XattrFlags::empty()));

        match kept {
            Err(errno) if is_a_loss(&name, errno) => return Err(errno.into()),
            _ => {}
        }
    }

    Ok(())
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
        fs, io,
        os::unix::fs::{MetadataExt, PermissionsExt, symlink},
        path::Path,
    };

    use super::{Stamp, Unsaved, saved};
    use crate::scratch::Scratch;

    fn put(path: &Path, expected: Option<Option<Stamp>>, text: &str) -> Result<Stamp, Unsaved> {
        saved(path, expected, |into| into.write_all(text.as_bytes()))
    }

    fn rights(path: &Path) -> u32 {
        fs::metadata(path).unwrap().permissions().mode() & 0o7777
    }

    #[test]
    fn a_stamp_is_read_as_it_was_written_and_tells_a_change_apart_from_a_new_number_of_the_drive() {
        let scratch = Scratch::new("saved-stamp");
        let path = scratch.at("a.txt");

        fs::write(&path, "text").unwrap();

        let stamp = Stamp::of(&path).unwrap().unwrap();
        let renumbered = Stamp {
            device: stamp.device + 1,
            ..stamp
        };

        assert_eq!(Stamp::read(&stamp.written()), Some(stamp));
        assert_eq!(Stamp::read("1 2 3"), None);
        assert_eq!(Stamp::read(&format!("{} 7", stamp.written())), None);
        assert!(renumbered.is_unchanged_whatever_the_drive_is_numbered(stamp));

        fs::write(&path, "longer text").unwrap();

        let changed = Stamp::of(&path).unwrap().unwrap();

        assert!(!stamp.is_unchanged_whatever_the_drive_is_numbered(changed));
    }

    #[test]
    fn a_file_is_replaced_and_keeps_its_rights_and_nothing_is_left_beside_it() {
        let scratch = Scratch::new("saved-rights");
        let path = scratch.at("a.txt");

        fs::write(&path, "before").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o750)).unwrap();

        let stamp = put(&path, Some(Stamp::of(&path).unwrap()), "after").unwrap();

        assert_eq!(fs::read_to_string(&path).unwrap(), "after");
        assert_eq!(rights(&path), 0o750);
        assert_eq!(Stamp::of(&path).unwrap(), Some(stamp));
        assert_eq!(fs::read_dir(scratch.at(".")).unwrap().count(), 1);
    }

    #[test]
    fn a_file_in_a_folder_that_cannot_be_read_is_saved_all_the_same() {
        let scratch = Scratch::new("saved-blind");
        let folder = scratch.at("blind");
        let path = folder.join("a.txt");

        fs::create_dir(&folder).unwrap();
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o300)).unwrap();

        let done = put(&path, None, "text");

        fs::set_permissions(&folder, fs::Permissions::from_mode(0o700)).unwrap();

        assert!(done.is_ok());
        assert_eq!(fs::read_to_string(&path).unwrap(), "text");
    }

    #[test]
    fn a_link_stays_one_and_another_name_of_a_file_keeps_holding_it() {
        let scratch = Scratch::new("saved-links");
        let (path, link, other) = (
            scratch.at("a.txt"),
            scratch.at("link.txt"),
            scratch.at("other.txt"),
        );

        fs::write(&path, "before and longer").unwrap();
        symlink("a.txt", &link).unwrap();
        put(&link, None, "through").unwrap();

        assert!(link.is_symlink());
        assert_eq!(fs::read_to_string(&path).unwrap(), "through");

        fs::hard_link(&path, &other).unwrap();

        let file = fs::metadata(&path).unwrap().ino();

        put(&path, None, "both").unwrap();

        assert_eq!(fs::read_to_string(&other).unwrap(), "both");
        assert_eq!(fs::metadata(&path).unwrap().ino(), file);
        assert_eq!(fs::read_dir(scratch.at(".")).unwrap().count(), 3);
    }

    #[test]
    fn what_somebody_else_wrote_is_not_written_over_unless_that_is_meant() {
        let scratch = Scratch::new("saved-over");
        let path = scratch.at("a.txt");

        let first = put(&path, Some(None), "mine").unwrap();

        assert!(matches!(
            put(&path, Some(None), "again"),
            Err(Unsaved::Changed { .. })
        ));

        fs::write(&path, "theirs, which is longer").unwrap();

        assert!(matches!(
            put(&path, Some(Some(first)), "mine again"),
            Err(Unsaved::Changed { .. })
        ));
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "theirs, which is longer"
        );

        put(&path, None, "mine after all").unwrap();

        assert_eq!(fs::read_to_string(&path).unwrap(), "mine after all");
    }

    #[test]
    fn a_save_that_fails_leaves_the_file_as_it_was() {
        let scratch = Scratch::new("saved-failing");
        let path = scratch.at("a.txt");

        fs::write(&path, "kept").unwrap();

        let failed = saved(&path, None, |into| {
            into.write_all(&[b'x'; 100_000])?;
            Err(io::ErrorKind::StorageFull.into())
        });

        assert!(matches!(failed, Err(Unsaved::Write { .. })));
        assert_eq!(fs::read_to_string(&path).unwrap(), "kept");
        assert_eq!(fs::read_dir(scratch.at(".")).unwrap().count(), 1);
    }

    #[test]
    fn a_file_that_may_only_be_read_and_a_folder_are_refused() {
        let scratch = Scratch::new("saved-refused");
        let path = scratch.at("a.txt");

        fs::write(&path, "kept").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o400)).unwrap();

        if fs::OpenOptions::new().write(true).open(&path).is_err() {
            assert!(matches!(
                put(&path, None, "no"),
                Err(Unsaved::ReadOnly { .. })
            ));
        }

        assert_eq!(fs::read_to_string(&path).unwrap(), "kept");
        assert!(matches!(
            put(&scratch.at("."), None, "no"),
            Err(Unsaved::NotAFile { .. })
        ));
    }
}
