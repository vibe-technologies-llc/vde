use std::{
    collections::HashSet,
    ffi::{OsStr, OsString},
    fs,
    os::{
        fd::OwnedFd,
        unix::ffi::{OsStrExt, OsStringExt},
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use rustix::{
    fs::{AtFlags, CWD, FlockOperation, Mode, OFlags, Stat, flock, fstat, openat, statat, statfs},
    process::geteuid,
};

use crate::{ids::encode_hex, keys::random};

const TOP_OF_A_VOLUME: u64 = 256;
const PLACE_OF_ANOTHER_VOLUME: u64 = 2;
const FROZEN: &str = ".vde-keeping-snap-";

pub struct Frozen {
    volume: PathBuf,
    folder: PathBuf,
    mounted_over: HashSet<PathBuf>,
    _held: OwnedFd,
}

struct Mount {
    point: PathBuf,
    lets_people_delete_volumes: bool,
}

impl Frozen {
    pub fn of(root: &Path) -> Option<Self> {
        const BTRFS: i64 = 0x9123_683e;

        if statfs(root).ok()?.f_type != BTRFS {
            return None;
        }

        let mounts = mounts();
        let may_delete = geteuid().is_root()
            || mounts
                .iter()
                .filter(|mount| root.starts_with(&mount.point))
                .max_by_key(|mount| mount.point.as_os_str().len())
                .is_some_and(|mount| mount.lets_people_delete_volumes);
        let above = volume_of(root)?;

        if !may_delete {
            return None;
        }

        clears_the_forgotten(&above);

        let volume = above.join(format!("{FROZEN}{}", encode_hex(&random::<8>().ok()?)));
        let is_made = asks_btrfs(&[
            OsStr::new("snapshot"),
            above.as_os_str(),
            volume.as_os_str(),
        ]);

        if !is_made {
            return None;
        }

        let Some(held) = held(&volume) else {
            deletes(&volume);
            return None;
        };
        let frozen = Self {
            folder: volume.join(root.strip_prefix(&above).ok()?),
            volume,
            mounted_over: mounts
                .into_iter()
                .filter_map(|mount| Some(mount.point.strip_prefix(root).ok()?.to_path_buf()))
                .collect(),
            _held: held,
        };
        let inode = |path: &Path| stat_of(path).map(|stat| stat.st_ino);

        (inode(&frozen.folder) == inode(root)).then_some(frozen)
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    pub fn is_elsewhere(&self, path: &Path, stat: &Stat) -> bool {
        stat.st_ino == PLACE_OF_ANOTHER_VOLUME || self.mounted_over.contains(path)
    }
}

impl Drop for Frozen {
    fn drop(&mut self) {
        deletes(&self.volume);
    }
}

fn stat_of(path: &Path) -> Option<Stat> {
    statat(CWD, path, AtFlags::SYMLINK_NOFOLLOW).ok()
}

fn volume_of(root: &Path) -> Option<PathBuf> {
    let device = stat_of(root)?.st_dev;

    root.ancestors()
        .map_while(|folder| stat_of(folder).map(|stat| (folder, stat)))
        .take_while(|(_, stat)| stat.st_dev == device)
        .find(|(_, stat)| stat.st_ino == TOP_OF_A_VOLUME)
        .map(|(folder, _)| folder.to_path_buf())
}

fn held(volume: &Path) -> Option<OwnedFd> {
    let folder = openat(
        CWD,
        volume,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .ok()?;

    flock(&folder, FlockOperation::NonBlockingLockExclusive).ok()?;

    let (opened, named) = (fstat(&folder).ok()?, stat_of(volume)?);

    ((opened.st_dev, opened.st_ino) == (named.st_dev, named.st_ino)
        && named.st_ino == TOP_OF_A_VOLUME)
        .then_some(folder)
}

fn clears_the_forgotten(above: &Path) {
    let Ok(entries) = fs::read_dir(above) else {
        return;
    };

    for entry in entries.flatten() {
        if entry.file_name().as_bytes().starts_with(FROZEN.as_bytes())
            && let Some(_held) = held(&entry.path())
        {
            deletes(&entry.path());
        }
    }
}

fn deletes(volume: &Path) -> bool {
    asks_btrfs(&[OsStr::new("delete"), volume.as_os_str()])
}

fn asks_btrfs(what: &[&OsStr]) -> bool {
    Command::new("btrfs")
        .arg("subvolume")
        .args(what)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

fn mounts() -> Vec<Mount> {
    fs::read("/proc/self/mountinfo")
        .unwrap_or_default()
        .split(|&byte| byte == b'\n')
        .filter_map(mount)
        .collect()
}

fn mount(line: &[u8]) -> Option<Mount> {
    let fields: Vec<&[u8]> = line.split(|&byte| byte == b' ').collect();
    let dash = fields.iter().position(|field| *field == b"-")?;
    let lets = |options: &[u8]| {
        options
            .split(|&byte| byte == b',')
            .any(|option| option == b"user_subvol_rm_allowed")
    };

    Some(Mount {
        point: PathBuf::from(unescaped(fields.get(4)?)),
        lets_people_delete_volumes: fields.get(5).is_some_and(|options| lets(options))
            || fields.get(dash + 3).is_some_and(|options| lets(options)),
    })
}

fn unescaped(field: &[u8]) -> OsString {
    let mut out = Vec::with_capacity(field.len());
    let mut left = field;

    while let Some((&first, rest)) = left.split_first() {
        let octal = rest
            .first_chunk::<3>()
            .filter(|digits| {
                first == b'\\' && digits.iter().all(|digit| (b'0'..=b'7').contains(digit))
            })
            .map(|digits| {
                digits
                    .iter()
                    .fold(0_u32, |sum, digit| sum * 8 + u32::from(digit - b'0'))
            });

        if let Some(byte) = octal {
            out.push(byte as u8);
            left = &rest[3..];
        } else {
            out.push(first);
            left = rest;
        }
    }

    OsString::from_vec(out)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::mount;

    #[test]
    fn a_mount_is_read_with_its_spaces_and_options() {
        let line = b"36 35 0:31 /home /mnt/my\\040drive rw,relatime shared:1 - btrfs /dev/sda1 rw,user_subvol_rm_allowed,subvolid=256";
        let plain = b"37 35 0:31 / /mnt/b rw - btrfs /dev/sda1 rw";

        let mounted = mount(line).expect("the line is whole");

        assert_eq!(mounted.point, Path::new("/mnt/my drive"));
        assert!(mounted.lets_people_delete_volumes);
        assert!(
            !mount(plain)
                .expect("the line is whole")
                .lets_people_delete_volumes
        );
        assert!(mount(b"cut short").is_none());
    }
}
