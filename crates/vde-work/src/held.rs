use std::{
    collections::VecDeque,
    env,
    ffi::{OsStr, OsString},
    fs::{self, File, Metadata, Permissions},
    io,
    os::{
        fd::{AsRawFd, OwnedFd},
        unix::{
            ffi::OsStringExt,
            fs::{MetadataExt, PermissionsExt},
        },
    },
    path::{self, Component, Path, PathBuf},
};

use rustix::{
    fs::{
        AtFlags, CWD, FileType, Gid, Mode, OFlags, ResolveFlags, Uid, chownat, fstat, mkdirat,
        openat, openat2, readlinkat, symlinkat, unlinkat,
    },
    io::Errno,
    process::geteuid,
};

pub struct Held(File);

#[derive(Debug, thiserror::Error)]
#[error("{} is a link of another person", .0.display())]
pub struct AnothersLink(pub PathBuf);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owner {
    WhoeverCopies,
    AsBefore,
    These { person: u32, group: u32 },
}

impl Held {
    pub fn new(path: &Path) -> io::Result<Self> {
        opened(path, OFlags::PATH | OFlags::NOFOLLOW).map(Self)
    }

    pub fn from(file: &File) -> io::Result<Self> {
        file.try_clone().map(Self)
    }

    pub fn about(&self) -> io::Result<Metadata> {
        self.0.metadata()
    }

    pub fn give(&self, person: Option<u32>, group: Option<u32>) -> io::Result<()> {
        chownat(
            &self.0,
            "",
            person.map(Uid::from_raw),
            group.map(Gid::from_raw),
            AtFlags::EMPTY_PATH,
        )?;
        Ok(())
    }

    pub fn allow(&self, mode: u32) -> io::Result<()> {
        fs::set_permissions(reached(&self.0), Permissions::from_mode(mode))
    }

    pub fn entries(&self) -> io::Result<fs::ReadDir> {
        fs::read_dir(reached(&self.0))
    }
}

impl Owner {
    pub fn takes(self, path: &Path, before: &Metadata) -> io::Result<()> {
        let (person, group) = match self {
            Self::WhoeverCopies => return Ok(()),
            Self::AsBefore => (before.uid(), before.gid()),
            Self::These { person, group } => (person, group),
        };
        let held = Held::new(path)?;

        held.give(Some(person), Some(group))?;

        if self == Self::AsBefore && !before.is_symlink() {
            held.allow(before.permissions().mode())?;
        }

        Ok(())
    }
}

pub fn opened(path: &Path, flags: OFlags) -> io::Result<File> {
    const ONLY_THEIRS: Mode = Mode::RUSR.union(Mode::WUSR);

    let mode = if flags.contains(OFlags::CREATE) {
        ONLY_THEIRS
    } else {
        Mode::empty()
    };
    let opened = openat2(
        CWD,
        path,
        flags | OFlags::CLOEXEC,
        mode,
        ResolveFlags::NO_SYMLINKS,
    )?;

    Ok(opened.into())
}

pub fn settled_past_the_links_of_others(
    folder: &Path,
    trusted: &[u32],
    makes_what_is_missing: bool,
) -> io::Result<PathBuf> {
    const MOST_FOLLOWED: u32 = 40;
    const PLAIN: Mode = Mode::from_raw_mode(0o777);

    let found_in = |folder: &OwnedFd, name: &OsStr| {
        openat(
            folder,
            name,
            OFlags::PATH | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )
    };
    let root = OwnedFd::from(opened(Path::new("/"), OFlags::PATH | OFlags::DIRECTORY)?);
    let mut ahead: VecDeque<OsString> = parts_of(&path::absolute(folder)?).collect();
    let mut passed: Vec<(OwnedFd, OsString)> = Vec::new();
    let mut followed = 0;

    while let Some(part) = ahead.pop_front() {
        if part == ".." {
            passed.pop();
            continue;
        }

        let above = passed.last().map_or(&root, |(folder, _)| folder);
        let found = match found_in(above, &part) {
            Err(Errno::NOENT) if makes_what_is_missing => {
                mkdirat(above, &part, PLAIN)?;
                found_in(above, &part)?
            }

            found => found?,
        };
        let about = fstat(&found)?;

        if FileType::from_raw_mode(about.st_mode) != FileType::Symlink {
            passed.push((found, part));
            continue;
        }

        if !trusted.contains(&about.st_uid) {
            let link = joined(&passed).join(part);

            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                AnothersLink(link),
            ));
        }

        followed += 1;

        if followed > MOST_FOLLOWED {
            return Err(Errno::LOOP.into());
        }

        let aim = readlinkat(&found, "", Vec::new())?.into_bytes();
        let aim = PathBuf::from(OsString::from_vec(aim));

        if aim.is_absolute() {
            passed.clear();
        }

        let through: Vec<OsString> = parts_of(&aim).collect();

        for part in through.into_iter().rev() {
            ahead.push_front(part);
        }
    }

    Ok(joined(&passed))
}

pub fn trusted_by_the_machine() -> Option<[u32; 2]> {
    const ROOT: u32 = 0;

    let asker = env::var("PKEXEC_UID")
        .ok()
        .and_then(|person| person.parse().ok());

    geteuid().is_root().then(|| [ROOT, asker.unwrap_or(ROOT)])
}

pub fn without_others_links_above(path: &Path) -> io::Result<PathBuf> {
    match (trusted_by_the_machine(), path.parent(), path.file_name()) {
        (Some(trusted), Some(folder), Some(name)) => {
            Ok(settled_past_the_links_of_others(folder, &trusted, false)?.join(name))
        }

        _ => without_links_above(path),
    }
}

pub fn made_folder(path: &Path) -> io::Result<()> {
    let (folder, name) = held_folder(path)?;

    Ok(mkdirat(folder, name, Mode::from_raw_mode(0o777))?)
}

pub fn made_file(path: &Path) -> io::Result<()> {
    let (folder, name) = held_folder(path)?;

    openat(
        folder,
        name,
        OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::from_raw_mode(0o666),
    )?;
    Ok(())
}

pub fn made_link(aim: &Path, path: &Path) -> io::Result<()> {
    let (folder, name) = held_folder(path)?;

    Ok(symlinkat(aim, folder, name)?)
}

pub fn removed_folder(path: &Path) -> io::Result<()> {
    let (folder, name) = held_folder(path)?;

    Ok(unlinkat(folder, name, AtFlags::REMOVEDIR)?)
}

pub fn held_folder(path: &Path) -> io::Result<(File, &Path)> {
    let (folder, name) = path
        .parent()
        .zip(path.file_name())
        .ok_or(io::ErrorKind::InvalidInput)?;

    Ok((
        opened(folder, OFlags::PATH | OFlags::DIRECTORY)?,
        Path::new(name),
    ))
}

pub fn without_links_above(path: &Path) -> io::Result<PathBuf> {
    match (path.parent(), path.file_name()) {
        (Some(folder), Some(name)) => Ok(fs::canonicalize(folder)?.join(name)),
        _ => fs::canonicalize(path),
    }
}

fn parts_of(path: &Path) -> impl DoubleEndedIterator<Item = OsString> {
    path.components().filter_map(|part| match part {
        Component::Normal(name) => Some(name.to_os_string()),
        Component::ParentDir => Some(OsString::from("..")),
        Component::Prefix(_) | Component::RootDir | Component::CurDir => None,
    })
}

fn joined(passed: &[(OwnedFd, OsString)]) -> PathBuf {
    let mut path = PathBuf::from("/");

    path.extend(passed.iter().map(|(_, name)| name));
    path
}

fn reached(file: &File) -> PathBuf {
    PathBuf::from(format!("/proc/self/fd/{}", file.as_raw_fd()))
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        os::unix::fs::{PermissionsExt, symlink},
    };

    use rustix::{fs::OFlags, process::getuid};

    use super::{
        AnothersLink, Held, made_folder, opened, settled_past_the_links_of_others,
        without_links_above,
    };
    use crate::scratch::Scratch;

    #[test]
    fn links_are_followed_only_where_one_who_is_trusted_made_them() {
        let scratch = Scratch::new("trusted");
        let kept = fs::canonicalize(scratch.at(".")).unwrap();
        let own = [getuid().as_raw()];

        fs::create_dir_all(kept.join("real/below")).unwrap();
        symlink(kept.join("real"), kept.join("whole")).unwrap();
        symlink("real/below/..", kept.join("round")).unwrap();
        symlink("loop", kept.join("loop")).unwrap();

        for way in ["whole/below", "round/below", "real/../whole/./below"] {
            let settled = settled_past_the_links_of_others(&kept.join(way), &own, false);

            assert_eq!(settled.unwrap(), kept.join("real/below"), "{way}");

            if way != "real/below" {
                let refused = settled_past_the_links_of_others(&kept.join(way), &[], false);
                let refused = refused.unwrap_err();

                assert!(
                    refused
                        .get_ref()
                        .is_some_and(|source| source.is::<AnothersLink>()),
                    "{way}: {refused}"
                );
            }
        }

        assert!(settled_past_the_links_of_others(&kept.join("loop"), &own, false).is_err());
        assert!(settled_past_the_links_of_others(&kept.join("gone"), &own, false).is_err());
        assert!(settled_past_the_links_of_others(&kept.join("whole/new"), &[], true).is_err());
        assert!(!kept.join("real/new").exists());
        assert_eq!(
            settled_past_the_links_of_others(&kept.join("whole/new/deeper"), &own, true).unwrap(),
            kept.join("real/new/deeper")
        );
        assert!(made_folder(&kept.join("whole/under")).is_err());
        assert!(!kept.join("real/under").exists());
    }

    #[test]
    fn nothing_is_reached_through_a_link_that_was_put_in_the_way() {
        let scratch = Scratch::new("held");
        let kept = fs::canonicalize(scratch.at(".")).unwrap();

        fs::create_dir(kept.join("secret")).unwrap();
        fs::write(kept.join("secret/a.txt"), "a").unwrap();
        fs::set_permissions(kept.join("secret/a.txt"), fs::Permissions::from_mode(0o600)).unwrap();
        symlink("secret", kept.join("folder")).unwrap();
        symlink("secret/a.txt", kept.join("file")).unwrap();

        assert!(opened(&kept.join("folder/a.txt"), OFlags::RDONLY).is_err());
        assert!(opened(&kept.join("file"), OFlags::RDONLY).is_err());
        assert!(opened(&kept.join("secret/a.txt"), OFlags::RDONLY).is_ok());

        let link = Held::new(&kept.join("file")).unwrap();

        assert!(link.about().unwrap().is_symlink());
        assert!(link.allow(0o777).is_err());

        let file = Held::new(&without_links_above(&kept.join("folder/a.txt")).unwrap()).unwrap();

        file.allow(0o640).unwrap();

        assert_eq!(file.about().unwrap().permissions().mode() & 0o777, 0o640);
    }
}
