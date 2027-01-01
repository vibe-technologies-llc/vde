use std::{
    collections::{HashMap, HashSet, VecDeque},
    ffi::OsString,
    fs,
    os::unix::{ffi::OsStringExt, fs::MetadataExt},
    path::{Component, Path, PathBuf},
};

use rustix::fs::{major, minor};

pub const MOUNTED: &str = "/proc/self/mountinfo";

#[derive(Clone, Debug, Default, Hash, PartialEq, Eq)]
pub struct Filesystem(String);

#[derive(Debug)]
struct Mount {
    at: PathBuf,
    filesystem: Filesystem,
    format: String,
    from: PathBuf,
}

#[derive(Debug)]
pub struct Mounts(Vec<Mount>);

impl Filesystem {
    pub fn called(name: &str) -> Self {
        Self(name.to_owned())
    }
}

impl Mount {
    fn may_not_answer(&self) -> bool {
        const OF_ANOTHER: [&str; 14] = [
            "9p", "afs", "autofs", "ceph", "cifs", "coda", "fuse", "lustre", "ncpfs", "nfs",
            "nfs4", "smb3", "smbfs", "virtiofs",
        ];

        self.format.starts_with("fuse.") || OF_ANOTHER.contains(&self.format.as_str())
    }

    fn takes_several_over_the_network(&self) -> bool {
        matches!(
            self.format.as_str(),
            "cifs" | "fuse.vde-afar" | "nfs" | "nfs4" | "smb3"
        )
    }
}

impl Mounts {
    pub fn now() -> Self {
        Self::read(&fs::read_to_string(MOUNTED).unwrap_or_default())
    }

    pub fn looked_up() -> impl Fn(&Path) -> Filesystem {
        let mounts = Self::now();

        move |path| mounts.filesystem_of(path, link_at)
    }

    pub(crate) fn read(table: &str) -> Self {
        const DEVICE: usize = 2;
        const PLACE: usize = 4;

        Self(
            table
                .lines()
                .filter_map(|line| {
                    let (mount, source) = line.split_once(" - ")?;
                    let mount: Vec<&str> = mount.split(' ').collect();
                    let mut source = source.split(' ');

                    let format = source.next()?;

                    Some(Mount {
                        at: unescaped(mount.get(PLACE)?),
                        filesystem: Filesystem((*mount.get(DEVICE)?).to_owned()),
                        format: format.to_owned(),
                        from: unescaped(source.next()?),
                    })
                })
                .collect(),
        )
    }

    pub(crate) fn that_may_not_answer_in(&self, folder: &Path) -> HashSet<OsString> {
        if !self.0.iter().any(Mount::may_not_answer) {
            return HashSet::new();
        }

        let folder = self.settled(folder, link_at);

        self.0
            .iter()
            .filter(|mount| mount.at.parent() == Some(folder.as_path()))
            .filter(|mount| {
                self.holding(&mount.at)
                    .is_some_and(|last| last.may_not_answer() && last.format != "autofs")
            })
            .filter_map(|mount| mount.at.file_name().map(Into::into))
            .collect()
    }

    pub(crate) fn of_another_filesystem_below(&self, root: &Path) -> HashSet<PathBuf> {
        let settled = self.settled(root, link_at);
        let Some(own) = self.holding(&settled).map(|mount| &mount.filesystem) else {
            return HashSet::new();
        };

        self.0
            .iter()
            .filter_map(|mount| mount.at.strip_prefix(&settled).ok())
            .filter(|below| !below.as_os_str().is_empty())
            .filter(|below| {
                self.holding(&settled.join(below))
                    .is_some_and(|last| last.filesystem != *own)
            })
            .map(Path::to_path_buf)
            .collect()
    }

    pub(crate) fn below(&self, folder: &Path) -> impl Iterator<Item = &Path> {
        self.0
            .iter()
            .map(|mount| mount.at.as_path())
            .filter(move |at| *at != folder && at.starts_with(folder))
    }

    pub(crate) fn that_answer(&self) -> impl Iterator<Item = &Path> {
        self.0.iter().map(|mount| mount.at.as_path()).filter(|at| {
            at.ancestors().all(|folder| {
                self.holding(folder)
                    .is_none_or(|mount| !mount.may_not_answer())
            })
        })
    }

    pub(crate) fn that_may_be_silent(&self) -> impl Iterator<Item = &Path> {
        self.0.iter().map(|mount| mount.at.as_path()).filter(|at| {
            let waits_to_be_mounted = self
                .holding(at)
                .is_some_and(|mount| mount.format == "autofs");

            !waits_to_be_mounted
                && at.ancestors().any(|folder| {
                    self.holding(folder)
                        .is_some_and(|mount| mount.may_not_answer())
                })
        })
    }

    pub(crate) fn is_mounted_at(&self, path: &Path) -> bool {
        self.0.iter().any(|mount| mount.at == path)
    }

    pub(crate) fn can_be_asked(&self, path: &Path) -> bool {
        self.holding(&self.settled(path, link_at))
            .is_none_or(|mount| !mount.may_not_answer())
    }

    pub(crate) fn asked_from(&self, folder: &Path) -> impl Fn(&Path) -> bool {
        let here = self.holding(&self.settled(folder, link_at));
        let is_here = move |mount: &Mount| here.is_some_and(|here| here.at == mount.at);

        move |path| {
            self.holding(&self.settled(path, link_at))
                .is_none_or(|mount| !mount.may_not_answer() || is_here(mount))
        }
    }

    pub(crate) fn hands_for(
        &self,
        paths: &[PathBuf],
        into: &Path,
        spins: impl Fn(&str, &Path) -> Option<bool>,
    ) -> usize {
        const SEVERAL: usize = 8;

        let mut folders = HashMap::new();

        let from: HashSet<PathBuf> = paths
            .iter()
            .filter_map(|path| {
                let (folder, name) = path.parent().zip(path.file_name())?;
                let settled = folders
                    .entry(folder)
                    .or_insert_with(|| self.settled(folder, link_at));

                Some(settled.join(name))
            })
            .collect();

        let into = self.settled(into, link_at);
        let holding: Vec<&Mount> = folders
            .values()
            .chain([&into])
            .filter_map(|folder| self.holding(folder))
            .collect();

        let below = self
            .0
            .iter()
            .filter(|mount| mount.at.ancestors().any(|at| from.contains(at)));
        let takes_several = |mount: &Mount| {
            matches!(mount.format.as_str(), "tmpfs" | "ramfs")
                || mount.takes_several_over_the_network()
                || !mount.may_not_answer() && spins(&mount.filesystem.0, &mount.from) == Some(false)
        };

        if !holding.is_empty() && holding.into_iter().chain(below).all(takes_several) {
            SEVERAL
        } else {
            1
        }
    }

    fn holding(&self, path: &Path) -> Option<&Mount> {
        self.0
            .iter()
            .filter(|mount| path.starts_with(&mount.at))
            .max_by_key(|mount| mount.at.as_os_str().len())
    }

    fn filesystem_of(
        &self,
        path: &Path,
        read_link: impl Fn(&Path) -> Option<PathBuf>,
    ) -> Filesystem {
        self.holding(&self.settled(path, read_link))
            .map(|mount| mount.filesystem.clone())
            .unwrap_or_default()
    }

    fn settled(&self, path: &Path, read_link: impl Fn(&Path) -> Option<PathBuf>) -> PathBuf {
        const MOST_LINKS: usize = 40;

        let mut ahead = parts_of(path);
        let mut settled = PathBuf::from("/");
        let mut links = 0;

        while let Some(part) = ahead.pop_front() {
            if part == ".." {
                settled.pop();
                continue;
            }

            let next = settled.join(part);

            if self.holding(&next).is_some_and(Mount::may_not_answer) {
                settled = next;
                settled.extend(ahead);
                break;
            }

            match read_link(&next).filter(|_| links < MOST_LINKS) {
                Some(target) => {
                    links += 1;

                    if target.is_absolute() {
                        settled = PathBuf::from("/");
                    }

                    let mut through = parts_of(&target);

                    through.append(&mut ahead);
                    ahead = through;
                }

                None => settled = next,
            }
        }

        settled
    }
}

pub(crate) fn spins(device: &str, from: &Path) -> Option<bool> {
    let of = |device: &str| {
        ["queue/rotational", "../queue/rotational"]
            .into_iter()
            .find_map(|told| fs::read_to_string(format!("/sys/dev/block/{device}/{told}")).ok())
            .map(|told| told.trim() != "0")
    };

    of(device).or_else(|| {
        let node = fs::metadata(from).ok()?.rdev();

        of(&format!("{}:{}", major(node), minor(node)))
    })
}

pub fn unescaped(field: &str) -> PathBuf {
    let bytes = field.as_bytes();
    let mut plain = Vec::with_capacity(bytes.len());
    let mut at = 0;

    while at < bytes.len() {
        let code = field
            .get(at + 1..at + 4)
            .filter(|_| bytes[at] == b'\\')
            .and_then(|octal| u8::from_str_radix(octal, 8).ok());

        plain.push(code.unwrap_or(bytes[at]));
        at += if code.is_some() { 4 } else { 1 };
    }

    PathBuf::from(OsString::from_vec(plain))
}

fn link_at(path: &Path) -> Option<PathBuf> {
    fs::read_link(path).ok()
}

fn parts_of(path: &Path) -> VecDeque<OsString> {
    path.components()
        .filter_map(|part| match part {
            Component::Normal(name) => Some(name.to_owned()),
            Component::ParentDir => Some(OsString::from("..")),
            Component::Prefix(_) | Component::RootDir | Component::CurDir => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{Filesystem, Mounts};

    const MOUNTS: &str = "\
22 1 0:20 / / rw,noatime shared:1 - btrfs /dev/nvme0n1p2 rw\n\
40 22 8:1 / /run/media/a\\040b rw shared:9 - vfat /dev/sda1 rw\n\
50 22 0:44 / /run/vde/shares/photos rw shared:20 - cifs //box/photos rw\n\
51 22 0:44 / /home/a/photos rw shared:20 - cifs //box/photos rw\n\
60 22 0:50 / /mnt/later rw shared:30 - autofs systemd-1 rw\n\
61 60 0:51 / /mnt/later rw shared:31 - nfs4 box:/export rw\n";

    fn of(path: &str, links: &[(&str, &str)]) -> Filesystem {
        Mounts::read(MOUNTS).filesystem_of(Path::new(path), |asked| {
            assert!(
                !asked.starts_with("/run/vde/shares/photos") && !asked.starts_with("/mnt/later"),
                "{} lies on a share and was asked about",
                asked.display()
            );

            links
                .iter()
                .find(|(link, _)| Path::new(link) == asked)
                .map(|(_, target)| PathBuf::from(target))
        })
    }

    #[test]
    fn a_path_lies_on_what_was_mounted_last_at_the_longest_start_of_it() {
        let named = Filesystem::called;

        assert_eq!(of("/home/a/file", &[]), named("0:20"));
        assert_eq!(of("/run/media/a b/file", &[]), named("8:1"));
        assert_eq!(of("/run/vde/shares/photos/a/b", &[]), named("0:44"));
        assert_eq!(of("/home/a/photos/b", &[]), named("0:44"));
        assert_eq!(of("/mnt/later/b", &[]), named("0:51"));
        assert_eq!(of("/run/vde/shares/photos-more", &[]), named("0:20"));
    }

    #[test]
    fn a_link_into_a_share_is_followed_without_asking_the_share_anything() {
        let links = [
            ("/home/a/near", "/run/media/a b"),
            ("/home/a/far", "../../run/vde/shares/photos"),
            ("/home/a/twice", "far/summer"),
        ];
        let named = Filesystem::called;

        assert_eq!(of("/home/a/near/file", &links), named("8:1"));
        assert_eq!(of("/home/a/far/file", &links), named("0:44"));
        assert_eq!(of("/home/a/twice", &links), named("0:44"));
    }

    #[test]
    fn links_that_lead_in_a_circle_are_given_up() {
        let links = [("/a", "/b"), ("/b", "/a")];

        assert_eq!(of("/a/file", &links), Filesystem::called("0:20"));
    }

    #[test]
    fn only_shares_mounted_right_inside_a_folder_are_left_unasked() {
        let table = "\
22 1 0:20 / / rw shared:1 - btrfs /dev/nvme0n1p2 rw\n\
50 22 0:44 / /mnt/photos rw shared:20 - cifs //box/photos rw\n\
51 22 0:45 / /mnt/sshfs rw shared:21 - fuse.sshfs box: rw\n\
52 22 8:1 / /mnt/windows rw shared:22 - fuseblk /dev/sda1 rw\n\
53 22 8:2 / /mnt/disk rw shared:23 - ext4 /dev/sdb1 rw\n\
54 22 0:46 / /mnt/later rw shared:24 - autofs systemd-1 rw\n\
55 22 0:47 / /mnt/disk/deeper rw shared:25 - nfs box:/export rw\n";

        let mut names: Vec<_> = Mounts::read(table)
            .that_may_not_answer_in(Path::new("/mnt"))
            .into_iter()
            .collect();

        names.sort();

        assert_eq!(names, ["photos", "sshfs"]);
    }

    #[test]
    fn several_copy_at_once_to_and_from_a_share_but_not_where_a_drive_spins() {
        let table = "\
22 1 0:20 / / rw shared:1 - btrfs /dev/nvme0n1p2 rw\n\
40 22 8:1 / /mnt/disk rw shared:9 - ext4 /dev/sda1 rw\n\
41 22 0:30 / /tmp rw shared:10 - tmpfs tmpfs rw\n\
50 22 0:44 / /mnt/box rw shared:20 - cifs //box/photos rw\n\
52 22 8:17 / /mnt/stick rw shared:22 - vfat /dev/sdb1 rw\n\
53 22 0:45 / /home/a/deep/disk rw shared:23 - ext4 /dev/sda2 rw\n\
54 22 0:46 / /mnt/afar rw shared:24 - fuse.vde-afar sftp://box rw\n\
55 22 0:47 / /mnt/other rw shared:25 - fuse.other other rw\n";
        let mounts = Mounts::read(table);
        let hands = |paths: &[&str], into: &str| {
            let paths: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();

            mounts.hands_for(&paths, Path::new(into), |_, from| {
                match from.to_str().unwrap() {
                    "/dev/nvme0n1p2" => Some(false),
                    "/dev/sdb1" => None,

                    "//box/photos" | "sftp://box" | "other" => {
                        panic!("a share is asked of no drive")
                    }

                    _ => Some(true),
                }
            })
        };

        assert!(hands(&["/home/a/x", "/home/a/y"], "/home/b") > 1);
        assert!(hands(&["/tmp/x"], "/home/b") > 1);
        assert_eq!(hands(&["/home/a/x", "/mnt/disk/y"], "/home/b"), 1);
        assert_eq!(hands(&["/home/a/x"], "/mnt/disk"), 1);
        assert!(hands(&["/home/a/x"], "/mnt/box") > 1);
        assert!(hands(&["/mnt/box/x"], "/home/b") > 1);
        assert!(hands(&["/mnt/box/x"], "/mnt/afar") > 1);
        assert_eq!(hands(&["/mnt/disk/x"], "/mnt/box"), 1);
        assert_eq!(hands(&["/mnt/box/x"], "/mnt/stick"), 1);
        assert_eq!(hands(&["/home/a/x"], "/mnt/other"), 1);
        assert_eq!(hands(&["/home/a/x"], "/mnt/stick"), 1);
        assert_eq!(hands(&["/home/a/deep"], "/home/b"), 1);
    }

    #[test]
    fn without_a_table_all_lies_together() {
        let of = |path: &str| Mounts::read("").filesystem_of(Path::new(path), |_| None);

        assert_eq!(of("/a"), of("/b/c"));
    }
}
