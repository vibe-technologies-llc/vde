use std::{
    collections::VecDeque,
    env,
    ffi::{OsStr, OsString},
    fs::{self, File, Metadata, Permissions},
    io,
    os::{
        fd::{AsFd, AsRawFd, OwnedFd},
        unix::{
            ffi::OsStringExt,
            fs::{MetadataExt, PermissionsExt},
        },
    },
    path::{self, Component, Path, PathBuf},
    sync::Arc,
};

use rustix::{
    fs::{
        AtFlags, CWD, FileType, Gid, Mode, OFlags, RenameFlags, ResolveFlags, Uid, chownat, fstat,
        mkdirat, openat, openat2, readlinkat, renameat, renameat_with, symlinkat, unlinkat,
    },
    io::Errno,
    process::geteuid,
};

const ONLY_THEIRS: Mode = Mode::RUSR.union(Mode::WUSR);
const IN_THE_WAY: OFlags = OFlags::PATH.union(OFlags::NOFOLLOW).union(OFlags::CLOEXEC);
const NEW_FILE: OFlags = OFlags::WRONLY.union(OFlags::CREATE).union(OFlags::EXCL);

pub struct Held(File);

#[derive(Clone)]
pub struct Spot {
    folder: Arc<File>,
    path: PathBuf,
}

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

    pub fn within(&self, name: &OsStr) -> io::Result<Self> {
        held_within(&self.0, name)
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

    pub fn aim(&self) -> io::Result<PathBuf> {
        aim_of(&self.0)
    }

    pub fn entries(&self) -> io::Result<fs::ReadDir> {
        fs::read_dir(reached(&self.0))
    }
}

impl Spot {
    pub fn at(path: &Path) -> io::Result<Self> {
        let (folder, _) = path
            .parent()
            .zip(path.file_name())
            .ok_or(io::ErrorKind::InvalidInput)?;

        Ok(Self {
            folder: Arc::new(opened(folder, OFlags::PATH | OFlags::DIRECTORY)?),
            path: path.to_path_buf(),
        })
    }

    pub fn within(folder: &Arc<File>, path: PathBuf) -> Self {
        Self {
            folder: Arc::clone(folder),
            path,
        }
    }

    pub fn beside(&self, path: PathBuf) -> Self {
        Self::within(&self.folder, path)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn name(&self) -> &OsStr {
        self.path.file_name().unwrap_or_default()
    }

    pub fn folder(&self) -> &File {
        &self.folder
    }

    pub fn held(&self) -> io::Result<Held> {
        held_within(&self.folder, self.name())
    }

    pub fn opened(&self, flags: OFlags) -> io::Result<File> {
        self.opened_as(flags, Mode::empty())
    }

    pub fn makes_a_folder(&self) -> io::Result<File> {
        mkdirat(&self.folder, self.name(), Mode::from_raw_mode(0o777))?;
        self.opened(OFlags::RDONLY | OFlags::DIRECTORY)
    }

    pub fn makes_a_file(&self) -> io::Result<File> {
        self.opened_as(NEW_FILE, Mode::from_raw_mode(0o666))
    }

    pub fn makes_a_file_of_ones_own(&self) -> io::Result<File> {
        self.opened_as(NEW_FILE, ONLY_THEIRS)
    }

    pub fn makes_a_link(&self, aim: &Path) -> io::Result<Held> {
        symlinkat(aim, &self.folder, self.name())?;
        self.held()
    }

    pub fn moves_to(&self, to: &Self) -> io::Result<()> {
        let moved = renameat_with(
            &self.folder,
            self.name(),
            &to.folder,
            to.name(),
            RenameFlags::NOREPLACE,
        );

        match moved {
            Err(Errno::INVAL | Errno::NOSYS | Errno::NOTSUP) if to.held().is_err() => {
                self.moves_over(to)
            }

            Err(Errno::INVAL | Errno::NOSYS | Errno::NOTSUP) => {
                Err(io::ErrorKind::AlreadyExists.into())
            }

            moved => moved.map_err(io::Error::from),
        }
    }

    pub fn moves_over(&self, to: &Self) -> io::Result<()> {
        Ok(renameat(&self.folder, self.name(), &to.folder, to.name())?)
    }

    pub fn removes_the_file(&self) -> io::Result<()> {
        Ok(unlinkat(&self.folder, self.name(), AtFlags::empty())?)
    }

    pub fn removes_the_empty_folder(&self) -> io::Result<()> {
        Ok(unlinkat(&self.folder, self.name(), AtFlags::REMOVEDIR)?)
    }

    pub fn removes_it_all(&self) -> io::Result<()> {
        if self.held()?.about()?.is_dir() {
            fs::remove_dir_all(reached(&self.folder).join(self.name()))
        } else {
            self.removes_the_file()
        }
    }

    fn opened_as(&self, flags: OFlags, mode: Mode) -> io::Result<File> {
        let opened = openat2(
            &self.folder,
            self.name(),
            flags | OFlags::CLOEXEC,
            mode,
            ResolveFlags::NO_SYMLINKS | ResolveFlags::BENEATH,
        )?;

        Ok(opened.into())
    }
}

impl Owner {
    pub fn takes(self, held: &Held, before: &Metadata) -> io::Result<()> {
        let (person, group) = match self {
            Self::WhoeverCopies => return Ok(()),
            Self::AsBefore => (before.uid(), before.gid()),
            Self::These { person, group } => (person, group),
        };

        if held.about()?.file_type() != before.file_type() {
            return Err(io::ErrorKind::PermissionDenied.into());
        }

        held.give(Some(person), Some(group))?;

        if self == Self::AsBefore && !before.is_symlink() {
            held.allow(before.permissions().mode())?;
        }

        Ok(())
    }
}

pub fn opened(path: &Path, flags: OFlags) -> io::Result<File> {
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

    let found_in = |folder: &OwnedFd, name: &OsStr| openat(folder, name, IN_THE_WAY, Mode::empty());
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

        let aim = aim_of(&found)?;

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

pub fn without_links_above(path: &Path) -> io::Result<PathBuf> {
    match (path.parent(), path.file_name()) {
        (Some(folder), Some(name)) => Ok(fs::canonicalize(folder)?.join(name)),
        _ => fs::canonicalize(path),
    }
}

fn held_within(folder: &File, name: &OsStr) -> io::Result<Held> {
    let held = openat(folder, name, IN_THE_WAY, Mode::empty())?;

    Ok(Held(held.into()))
}

fn aim_of(link: impl AsFd) -> io::Result<PathBuf> {
    let aim = readlinkat(link, "", Vec::new())?.into_bytes();

    Ok(PathBuf::from(OsString::from_vec(aim)))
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
        AnothersLink, Held, Spot, opened, settled_past_the_links_of_others, without_links_above,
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
        assert!(Spot::at(&kept.join("whole/under")).is_err());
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

    #[test]
    fn a_folder_held_open_is_worked_in_though_a_link_stands_in_for_it_by_then() {
        let scratch = Scratch::new("swapped");
        let kept = fs::canonicalize(scratch.at(".")).unwrap();
        let listed = |folder: &str| {
            let mut names: Vec<_> = fs::read_dir(kept.join(folder))
                .unwrap()
                .map(|entry| entry.unwrap().file_name())
                .collect();

            names.sort();
            names
        };

        for folder in ["theirs", "secret"] {
            fs::create_dir_all(kept.join(folder).join("tree/deep")).unwrap();
            fs::write(kept.join(folder).join("tree/deep/a"), folder).unwrap();
            fs::write(kept.join(folder).join("file"), folder).unwrap();
        }

        let spots =
            ["tree", "file", "folder", "new", "link"].map(|name| kept.join("theirs").join(name));
        let [tree, file, folder, new, link] = spots.map(|path| Spot::at(&path).unwrap());

        fs::rename(kept.join("theirs"), kept.join("aside")).unwrap();
        symlink("secret", kept.join("theirs")).unwrap();

        tree.removes_it_all().unwrap();
        file.removes_it_all().unwrap();
        folder.makes_a_folder().unwrap();
        new.makes_a_file().unwrap();
        link.makes_a_link(&kept).unwrap();
        new.moves_to(&new.beside(kept.join("theirs/renamed")))
            .unwrap();

        assert_eq!(listed("secret"), ["file", "tree"]);
        assert_eq!(listed("aside"), ["folder", "link", "renamed"]);
        assert!(Spot::at(&kept.join("theirs/file")).is_err());
    }

    #[test]
    fn a_link_is_removed_and_not_what_it_leads_to() {
        let scratch = Scratch::new("link-removed");
        let kept = fs::canonicalize(scratch.at(".")).unwrap();

        fs::create_dir(kept.join("real")).unwrap();
        fs::write(kept.join("real/a"), "a").unwrap();
        symlink("real", kept.join("link")).unwrap();

        Spot::at(&kept.join("link"))
            .unwrap()
            .removes_it_all()
            .unwrap();

        assert!(!kept.join("link").is_symlink());
        assert!(kept.join("real/a").is_file());
    }
}
