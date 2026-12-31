use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet, HashMap, VecDeque},
    ffi::{OsStr, OsString},
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom, Write},
    os::{
        fd::OwnedFd,
        unix::ffi::{OsStrExt, OsStringExt},
    },
    path::{Component, Path, PathBuf},
};

use rustix::{
    fs::{
        AtFlags, CWD, Mode, OFlags, ResolveFlags, Timespec, Timestamps, UTIME_OMIT, chownat,
        fchown, fstat, fstatvfs, futimens, linkat, mkdirat, openat2, symlinkat, unlinkat,
        utimensat,
    },
    io::Errno,
    process::geteuid,
};

use crate::{
    error::{Error, Result},
    tar::Sparse,
    unpacking::{Owner, Reading},
    watching::Watching,
};

pub(crate) const MOST_MEMORY: u64 = 512 << 20;
pub(crate) const PIECE: usize = 128 * 1024;

const ONLY_BENEATH: ResolveFlags = ResolveFlags::BENEATH.union(ResolveFlags::NO_SYMLINKS);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub most_entries: u64,
    pub longest_names: u64,
    pub keeps_free: u64,
    pub free_share: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    Device,
    LinkOutside,
    HardLinkOutside,
    Taken,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeftOut {
    pub name: PathBuf,
    pub why: Why,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Top {
    One(OsString),
    Several,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Unpacked {
    pub top: Top,
    pub left_out: Vec<LeftOut>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Node {
    Folder,
    File,
    Link,
}

struct Linked {
    target: Vec<u8>,
    changed: Option<i64>,
}

type Links = BTreeMap<PathBuf, Linked>;

pub(crate) struct Tree<'a> {
    archive: &'a Path,
    at: &'a Path,
    root: OwnedFd,
    nodes: HashMap<PathBuf, Node>,
    links: Links,
    folder_times: HashMap<PathBuf, i64>,
    left_out: Vec<LeftOut>,
    entries: u64,
    unlooked: Option<u64>,
    named: u64,
    owner: Option<Owner>,
    limits: Limits,
    watching: &'a dyn Watching,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            most_entries: 1_000_000,
            longest_names: 256 << 20,
            keeps_free: 256 << 20,
            free_share: 20,
        }
    }
}

impl<'a> Tree<'a> {
    pub(crate) fn new(archive: &'a Path, at: &'a Path, reading: &Reading<'a>) -> Result<Self> {
        let failed = |errno: Errno| Error::written(at, errno.into());
        let above = if reading.owner.is_some() {
            ResolveFlags::NO_SYMLINKS
        } else {
            ResolveFlags::empty()
        };

        let root = openat2(
            CWD,
            at,
            OFlags::PATH | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
            above,
        )
        .map_err(failed)?;
        let is_ours = fstat(&root).map_err(failed)?.st_uid == geteuid().as_raw();

        if reading.owner.is_some() && !is_ours {
            return Err(failed(Errno::PERM));
        }

        Ok(Self {
            archive,
            at,
            root,
            nodes: HashMap::new(),
            links: Links::new(),
            folder_times: HashMap::new(),
            left_out: Vec::new(),
            entries: 0,
            unlooked: None,
            named: 0,
            owner: reading.owner,
            limits: reading.limits,
            watching: reading.watching,
        })
    }

    pub(crate) fn folder(&mut self, place: &Path, changed: Option<i64>) -> Result<()> {
        self.count(place)?;
        self.make_folders(place)?;

        if let Some(changed) = changed {
            self.folder_times.insert(place.to_path_buf(), changed);
        }

        Ok(())
    }

    pub(crate) fn file(
        &mut self,
        place: &Path,
        changed: Option<i64>,
        runs: bool,
        source: &mut dyn Read,
        read_failed: &dyn Fn(io::Error) -> Error,
    ) -> Result<()> {
        const PLAIN: Mode = Mode::from_raw_mode(0o666);
        const RUNNABLE: Mode = Mode::from_raw_mode(0o777);

        self.count(place)?;

        let (folder, name) = self.make_room_for(place)?;

        self.watching.at(&name);

        let opened = openat2(
            &folder,
            &name,
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            if runs { RUNNABLE } else { PLAIN },
            ONLY_BENEATH,
        )
        .map_err(|errno| self.not_written(place, errno.into()))?;
        let mut into = File::from(opened);
        let mut piece = vec![0; PIECE];

        self.nodes.insert(place.to_path_buf(), Node::File);

        loop {
            self.goes_on()?;

            let read = match source.read(&mut piece) {
                Ok(0) => break,
                Ok(read) => read,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(read_failed(error)),
            };

            self.has_room(read as u64)?;
            into.write_all(&piece[..read])
                .map_err(|source| self.not_written(place, source))?;
        }

        if let Some((person, group)) = self.owner.map(Owner::ids) {
            fchown(&into, person, group).map_err(|errno| self.not_written(place, errno.into()))?;
        }

        if let Some(changed) = changed {
            futimens(&into, &times(changed))
                .map_err(|errno| self.not_written(place, errno.into()))?;
        }

        Ok(())
    }

    pub(crate) fn sparse_file(
        &mut self,
        place: &Path,
        changed: Option<i64>,
        runs: bool,
        sparse: &Sparse,
        source: &mut dyn Read,
        read_failed: &dyn Fn(io::Error) -> Error,
    ) -> Result<()> {
        const PLAIN: Mode = Mode::from_raw_mode(0o666);
        const RUNNABLE: Mode = Mode::from_raw_mode(0o777);

        self.count(place)?;

        let (folder, name) = self.make_room_for(place)?;

        self.watching.at(&name);

        let opened = openat2(
            &folder,
            &name,
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            if runs { RUNNABLE } else { PLAIN },
            ONLY_BENEATH,
        )
        .map_err(|errno| self.not_written(place, errno.into()))?;
        let mut into = File::from(opened);
        let mut piece = vec![0; PIECE];

        self.nodes.insert(place.to_path_buf(), Node::File);

        for extent in &sparse.extents {
            if extent.length == 0 {
                continue;
            }

            into.seek(SeekFrom::Start(extent.offset))
                .map_err(|source| self.not_written(place, source))?;

            let mut left = extent.length;

            while left > 0 {
                self.goes_on()?;

                let wanted = usize::try_from(left).unwrap_or(usize::MAX).min(piece.len());
                let read = match source.read(&mut piece[..wanted]) {
                    Ok(0) => {
                        return Err(read_failed(io::Error::from(io::ErrorKind::UnexpectedEof)));
                    }

                    Ok(read) => read,
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                    Err(error) => return Err(read_failed(error)),
                };

                self.has_room(read as u64)?;
                into.write_all(&piece[..read])
                    .map_err(|source| self.not_written(place, source))?;
                left -= read as u64;
            }
        }

        into.set_len(sparse.real_size)
            .map_err(|source| self.not_written(place, source))?;

        if let Some((person, group)) = self.owner.map(Owner::ids) {
            fchown(&into, person, group).map_err(|errno| self.not_written(place, errno.into()))?;
        }

        if let Some(changed) = changed {
            futimens(&into, &times(changed))
                .map_err(|errno| self.not_written(place, errno.into()))?;
        }

        Ok(())
    }

    pub(crate) fn link(
        &mut self,
        place: PathBuf,
        target: Vec<u8>,
        changed: Option<i64>,
    ) -> Result<()> {
        self.count(&place)?;
        self.links.insert(place, Linked { target, changed });
        Ok(())
    }

    pub(crate) fn hard_link(&mut self, place: &Path, target: Option<&Path>) -> Result<()> {
        self.count(place)?;

        let Some(target) = target
            .filter(|target| *target != place && self.nodes.get(*target) == Some(&Node::File))
        else {
            self.note_left_out(place, Why::HardLinkOutside);
            return Ok(());
        };

        let (folder, name) = self.make_room_for(place)?;
        let (from, from_name) = self.folder_of(target)?;

        linkat(&from, &from_name, &folder, &name, AtFlags::empty())
            .map_err(|errno| self.not_written(place, errno.into()))?;
        self.nodes.insert(place.to_path_buf(), Node::File);
        Ok(())
    }

    pub(crate) fn leave_out(&mut self, place: &Path, why: Why) -> Result<()> {
        self.count(place)?;
        self.note_left_out(place, why);
        Ok(())
    }

    pub(crate) fn finish(mut self) -> Result<Unpacked> {
        let links = self.links_that_stay_inside();

        for (place, link) in &links {
            self.goes_on()?;
            self.make_link(place, link)?;
        }

        self.date_and_give_the_folders()?;

        let tops: BTreeSet<&OsStr> = self
            .nodes
            .keys()
            .filter_map(|place| top_of(place))
            .collect();
        let only = (tops.len() == 1)
            .then(|| tops.first().copied())
            .flatten()
            .filter(|top| self.nodes.get(Path::new(top)) != Some(&Node::Link));

        Ok(Unpacked {
            top: only.map_or(Top::Several, |top| Top::One(top.to_os_string())),
            left_out: self.left_out,
        })
    }

    fn note_left_out(&mut self, place: &Path, why: Why) {
        self.left_out.push(LeftOut {
            name: place.to_path_buf(),
            why,
        });
    }

    fn links_that_stay_inside(&mut self) -> Links {
        let mut links = Links::new();

        for (place, link) in std::mem::take(&mut self.links) {
            let is_taken = self.nodes.contains_key(&place)
                || place.ancestors().skip(1).any(|above| {
                    links.contains_key(above) || self.nodes.get(above) == Some(&Node::File)
                });

            if is_taken {
                self.note_left_out(&place, Why::Taken);
            } else {
                links.insert(place, link);
            }
        }

        self.leave_out_those_leaving(&mut links, 0);

        let tops: BTreeSet<&OsStr> = self
            .nodes
            .keys()
            .chain(links.keys())
            .filter_map(|place| top_of(place))
            .collect();
        let is_one_folder = tops.len() == 1
            && tops
                .first()
                .is_some_and(|top| !links.contains_key(Path::new(top)));

        if is_one_folder {
            self.leave_out_those_leaving(&mut links, 1);
        }

        links
    }

    fn leave_out_those_leaving(&mut self, links: &mut Links, floor: usize) {
        let leaving: Vec<PathBuf> = links
            .iter()
            .filter(|(place, link)| !stays_inside(place, &link.target, floor, links))
            .map(|(place, _)| place.clone())
            .collect();

        for place in leaving {
            links.remove(&place);
            self.note_left_out(&place, Why::LinkOutside);
        }
    }

    fn make_link(&mut self, place: &Path, link: &Linked) -> Result<()> {
        if self.nodes.contains_key(place) {
            self.note_left_out(place, Why::Taken);
            return Ok(());
        }

        let (folder, name) = self.make_room_for(place)?;
        let target = OsStr::from_bytes(&link.target);

        symlinkat(target, &folder, &name).map_err(|errno| self.not_written(place, errno.into()))?;
        self.nodes.insert(place.to_path_buf(), Node::Link);

        if let Some((person, group)) = self.owner.map(Owner::ids) {
            chownat(&folder, &name, person, group, AtFlags::SYMLINK_NOFOLLOW)
                .map_err(|errno| self.not_written(place, errno.into()))?;
        }

        if let Some(changed) = link.changed {
            utimensat(&folder, &name, &times(changed), AtFlags::SYMLINK_NOFOLLOW)
                .map_err(|errno| self.not_written(place, errno.into()))?;
        }

        Ok(())
    }

    fn date_and_give_the_folders(&self) -> Result<()> {
        let owner = self.owner.map(Owner::ids);
        let mut folders: Vec<&PathBuf> = self
            .nodes
            .iter()
            .filter(|(place, node)| {
                **node == Node::Folder
                    && (owner.is_some() || self.folder_times.contains_key(*place))
            })
            .map(|(place, _)| place)
            .collect();

        folders.sort_by_cached_key(|place| Reverse(place.components().count()));

        for place in folders {
            let folder = self.opened(place, OFlags::RDONLY)?;
            let failed = |errno: Errno| self.not_written(place, errno.into());

            if let Some(changed) = self.folder_times.get(place) {
                futimens(&folder, &times(*changed)).map_err(failed)?;
            }

            if let Some((person, group)) = owner {
                fchown(&folder, person, group).map_err(failed)?;
            }
        }

        if let Some((person, group)) = owner {
            chownat(&self.root, "", person, group, AtFlags::EMPTY_PATH)
                .map_err(|errno| Error::written(self.at, errno.into()))?;
        }

        Ok(())
    }

    fn make_room_for(&mut self, place: &Path) -> Result<(OwnedFd, OsString)> {
        if let Some(above) = place.parent() {
            self.make_folders(above)?;
        }

        let (folder, name) = self.folder_of(place)?;

        match self.nodes.get(place) {
            Some(Node::Folder) => Err(self.twice(place)),

            Some(Node::File | Node::Link) => {
                unlinkat(&folder, &name, AtFlags::empty())
                    .map_err(|errno| self.not_written(place, errno.into()))?;
                self.nodes.remove(place);
                Ok((folder, name))
            }

            None => Ok((folder, name)),
        }
    }

    fn make_folders(&mut self, place: &Path) -> Result<()> {
        const PLAIN: Mode = Mode::from_raw_mode(0o777);

        let mut made = PathBuf::new();

        for part in place.components() {
            made.push(part);

            match self.nodes.get(&made) {
                Some(Node::Folder) => {}
                Some(Node::File | Node::Link) => return Err(self.twice(&made)),

                None => {
                    self.count(&made)?;
                    self.has_room(0)?;

                    let (above, name) = self.folder_of(&made)?;

                    mkdirat(&above, &name, PLAIN)
                        .map_err(|errno| self.not_written(&made, errno.into()))?;
                    self.nodes.insert(made.clone(), Node::Folder);
                }
            }
        }

        Ok(())
    }

    fn folder_of(&self, place: &Path) -> Result<(OwnedFd, OsString)> {
        let name = place.file_name().unwrap_or_default().to_os_string();
        let above = place.parent().unwrap_or(Path::new(""));

        Ok((self.opened(above, OFlags::PATH)?, name))
    }

    fn opened(&self, place: &Path, how: OFlags) -> Result<OwnedFd> {
        let place = if place.as_os_str().is_empty() {
            Path::new(".")
        } else {
            place
        };

        openat2(
            &self.root,
            place,
            how | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
            ONLY_BENEATH,
        )
        .map_err(|errno| self.not_written(place, errno.into()))
    }

    fn count(&mut self, place: &Path) -> Result<()> {
        self.entries += 1;
        self.named += place.as_os_str().len() as u64;

        if self.entries > self.limits.most_entries || self.named > self.limits.longest_names {
            return Err(Error::TooMany {
                path: self.archive.to_path_buf(),
                most: self.limits.most_entries,
            });
        }

        Ok(())
    }

    fn has_room(&mut self, next: u64) -> Result<()> {
        const LOOKS_EVERY: u64 = 16 << 20;

        let unlooked = self.unlooked.map(|written| written + next);

        if unlooked.is_some_and(|written| written < LOOKS_EVERY) {
            self.unlooked = unlooked;
            return Ok(());
        }

        let drive = fstatvfs(&self.root).map_err(|errno| Error::written(self.at, errno.into()))?;
        let free = drive.f_bavail.saturating_mul(drive.f_frsize);
        let whole = drive.f_blocks.saturating_mul(drive.f_frsize);
        let kept = self
            .limits
            .keeps_free
            .min(whole / self.limits.free_share.max(1));

        if free < kept.saturating_add(next) {
            return Err(Error::NoRoom {
                path: self.archive.to_path_buf(),
                free,
            });
        }

        self.unlooked = Some(0);
        Ok(())
    }

    fn goes_on(&self) -> Result<()> {
        if self.watching.is_stopped() {
            return Err(Error::Stopped);
        }

        Ok(())
    }

    fn twice(&self, place: &Path) -> Error {
        Error::Twice {
            path: self.archive.to_path_buf(),
            name: place.to_path_buf(),
        }
    }

    fn not_written(&self, place: &Path, source: io::Error) -> Error {
        Error::written(&self.at.join(place), source)
    }
}

pub(crate) fn discard(folder: &Path) {
    let _ = fs::remove_dir_all(folder);
}

fn times(changed: i64) -> Timestamps {
    Timestamps {
        last_access: Timespec {
            tv_sec: 0,
            tv_nsec: UTIME_OMIT,
        },
        last_modification: Timespec {
            tv_sec: changed,
            tv_nsec: 0,
        },
    }
}

fn top_of(place: &Path) -> Option<&OsStr> {
    place.components().next().map(Component::as_os_str)
}

fn stays_inside(link: &Path, target: &[u8], floor: usize, links: &Links) -> bool {
    const LONGEST: usize = 4095;
    const MOST_FOLLOWED: usize = 40;

    let parts = |target: &[u8]| -> Option<Vec<OsString>> {
        let is_usable = !target.is_empty()
            && target.len() <= LONGEST
            && !target.contains(&0)
            && !target.starts_with(b"/");

        is_usable.then(|| {
            target
                .split(|byte| *byte == b'/')
                .filter(|part| !part.is_empty() && *part != b".")
                .map(|part| OsString::from_vec(part.to_vec()))
                .collect()
        })
    };

    let mut here: PathBuf = link.parent().unwrap_or(Path::new("")).to_path_buf();

    let mut depth = here.components().count();
    let mut followed = 0;
    let Some(mut ahead) = parts(target).map(VecDeque::from) else {
        return false;
    };

    if depth < floor {
        return false;
    }

    while let Some(part) = ahead.pop_front() {
        if part == ".." {
            if depth <= floor {
                return false;
            }

            here.pop();
            depth -= 1;
            continue;
        }

        here.push(part);
        depth += 1;

        if let Some(link) = links.get(&here) {
            followed += 1;

            let Some(through) = parts(&link.target).filter(|_| followed <= MOST_FOLLOWED) else {
                return false;
            };

            here.pop();
            depth -= 1;

            for part in through.into_iter().rev() {
                ahead.push_front(part);
            }
        }
    }

    true
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{Linked, Links, stays_inside};

    #[test]
    fn a_link_is_followed_through_the_others_before_it_is_believed() {
        let links: Links = [
            ("here", "."),
            ("up", "here/.."),
            ("sub/back", ".."),
            ("sub/out", "back/.."),
            ("one", "two"),
            ("two", "one"),
        ]
        .into_iter()
        .map(|(place, target)| {
            let link = Linked {
                target: target.as_bytes().to_vec(),
                changed: None,
            };

            (PathBuf::from(place), link)
        })
        .collect();
        let is_inside = |place: &str| {
            let target = &links[&PathBuf::from(place)].target;

            stays_inside(&PathBuf::from(place), target, 0, &links)
        };

        assert!(is_inside("here"));
        assert!(is_inside("sub/back"));
        assert!(!is_inside("up"));
        assert!(!is_inside("sub/out"));
        assert!(!is_inside("one"));
        assert!(!stays_inside(&PathBuf::from("a"), b"/etc", 0, &links));
        assert!(!stays_inside(&PathBuf::from("a"), b"", 0, &links));
        assert!(!stays_inside(&PathBuf::from("pkg/a"), b"../x", 1, &links));
        assert!(stays_inside(&PathBuf::from("pkg/a"), b"b/../c", 1, &links));
    }
}
