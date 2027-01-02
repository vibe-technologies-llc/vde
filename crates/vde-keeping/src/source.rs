use std::{
    fs::File,
    io::{self, Read},
    os::fd::{AsFd, AsRawFd, OwnedFd},
};

use rustix::{
    fs::{
        FileType, Mode, OFlags, SeekFrom, Stat, fgetxattr, flistxattr, fstat, lgetxattr,
        llistxattr, openat, seek,
    },
    io::Errno,
};

use crate::{
    bounds::{LONGEST_ATTRIBUTE, LONGEST_NAME, MOST_ATTRIBUTES},
    listing::{Attributes, Node, Sort, Time},
};

pub const FOLDER: OFlags = OFlags::RDONLY
    .union(OFlags::DIRECTORY)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::CLOEXEC);

const TO_READ: OFlags = OFlags::RDONLY
    .union(OFlags::NOFOLLOW)
    .union(OFlags::NONBLOCK)
    .union(OFlags::NOCTTY)
    .union(OFlags::CLOEXEC);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Extent {
    Hole { len: u64 },
    Data { offset: u64, len: u64 },
}

pub fn opened(above: &OwnedFd, name: &[u8], how: OFlags) -> Result<OwnedFd, Errno> {
    match openat(above, name, how | OFlags::NOATIME, Mode::empty()) {
        Err(Errno::PERM) => openat(above, name, how, Mode::empty()),
        settled => settled,
    }
}

pub fn opened_file(above: &OwnedFd, name: &[u8]) -> Result<(File, Stat), Errno> {
    let file = opened(above, name, TO_READ)?;
    let stat = fstat(&file)?;

    Ok((File::from(file), stat))
}

pub fn beginning_of(folder: &OwnedFd, name: &str, most: usize) -> Option<Vec<u8>> {
    let (file, stat) = opened_file(folder, name.as_bytes()).ok()?;
    let mut bytes = Vec::with_capacity(most);

    if FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile {
        return None;
    }

    file.take(most as u64).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

pub const fn is_of_the_whole_source(errno: Errno) -> bool {
    matches!(
        errno,
        Errno::MFILE
            | Errno::NFILE
            | Errno::NOMEM
            | Errno::NODEV
            | Errno::NXIO
            | Errno::NOTCONN
            | Errno::STALE
            | Errno::HOSTDOWN
            | Errno::HOSTUNREACH
            | Errno::NETDOWN
            | Errno::NETUNREACH
            | Errno::TIMEDOUT
            | Errno::SHUTDOWN
    )
}

pub fn extents(file: &File, size: u64) -> io::Result<Vec<Extent>> {
    const LEAST_HOLE: u64 = 64 << 10;

    let whole = Extent::Data {
        offset: 0,
        len: size,
    };
    let mut extents = Vec::new();
    let mut at = 0;
    let mut begun = 0;

    if size <= LEAST_HOLE {
        return Ok(if size == 0 { Vec::new() } else { vec![whole] });
    }

    while at < size {
        let data = match seek(file, SeekFrom::Data(at)) {
            Ok(data) => data.min(size),
            Err(Errno::NXIO) => size,
            Err(Errno::INVAL | Errno::NOTSUP | Errno::NOSYS) => return Ok(vec![whole]),
            Err(errno) => return Err(errno.into()),
        };

        if data - at >= LEAST_HOLE {
            if at > begun {
                extents.push(Extent::Data {
                    offset: begun,
                    len: at - begun,
                });
            }

            extents.push(Extent::Hole { len: data - at });
            begun = data;
        }

        if data == size {
            break;
        }

        at = match seek(file, SeekFrom::Hole(data)) {
            Ok(hole) => hole.min(size),
            Err(Errno::NXIO) => size,
            Err(Errno::INVAL | Errno::NOTSUP | Errno::NOSYS) => return Ok(vec![whole]),
            Err(errno) => return Err(errno.into()),
        };
    }

    if begun < size {
        extents.push(Extent::Data {
            offset: begun,
            len: size - begun,
        });
    }

    Ok(extents)
}

pub fn attributes_of(file: impl AsFd) -> Result<Attributes, Errno> {
    let file = file.as_fd();

    attributes(
        |names| flistxattr(file, names),
        |name, value| fgetxattr(file, name, value),
    )
}

pub fn attributes_at(above: &OwnedFd, name: &[u8]) -> Result<Attributes, Errno> {
    let path = path_through(above, name);

    attributes(
        |names| llistxattr(path.as_slice(), names),
        |name, value| lgetxattr(path.as_slice(), name, value),
    )
}

pub fn path_through(above: &OwnedFd, name: &[u8]) -> Vec<u8> {
    let mut path = format!("/proc/self/fd/{}/", above.as_raw_fd()).into_bytes();

    path.extend_from_slice(name);
    path
}

fn attributes(
    lists: impl Fn(&mut [u8]) -> Result<usize, Errno>,
    gets: impl Fn(&[u8], &mut [u8]) -> Result<usize, Errno>,
) -> Result<Attributes, Errno> {
    const LONGEST_LIST: usize = 64 << 10;

    let mut names = vec![0; 1 << 10];

    let listed = match lists(&mut names) {
        Err(Errno::RANGE) => {
            names = vec![0; LONGEST_LIST];
            lists(&mut names)
        }

        settled => settled,
    };
    let mut attributes = Attributes::new();

    let length = match listed {
        Ok(length) => length,
        Err(Errno::NOTSUP | Errno::NOSYS) => return Ok(attributes),
        Err(errno) => return Err(errno),
    };
    let names = names[..length]
        .split(|&byte| byte == 0)
        .filter(|name| !name.is_empty() && name.len() <= LONGEST_NAME);

    for name in names.take(MOST_ATTRIBUTES) {
        let mut value = vec![0; 1 << 10];

        let got = match gets(name, &mut value) {
            Err(Errno::RANGE) => {
                value = vec![0; LONGEST_ATTRIBUTE];
                gets(name, &mut value)
            }

            settled => settled,
        };

        match got {
            Ok(length) => {
                value.truncate(length);
                attributes.push((name.to_vec(), value));
            }

            Err(Errno::NODATA) => {}
            Err(errno) => return Err(errno),
        }
    }

    attributes.sort_unstable();
    Ok(attributes)
}

pub fn node_of(stat: &Stat, name: &[u8], sort: Sort, attributes: Attributes) -> Node {
    let time = |sec, nsec: u64| Time {
        sec,
        nsec: nsec as u32,
    };

    Node {
        name: name.to_vec(),
        sort,
        mode: Mode::from_raw_mode(stat.st_mode).as_raw_mode(),
        uid: stat.st_uid,
        gid: stat.st_gid,
        mtime: time(stat.st_mtime, stat.st_mtime_nsec),
        atime: time(stat.st_atime, stat.st_atime_nsec),
        ctime: time(stat.st_ctime, stat.st_ctime_nsec),
        inode: stat.st_ino,
        flags: 0,
        attributes,
    }
}

pub fn is_the_same_state(one: &Stat, other: &Stat) -> bool {
    let state = |stat: &Stat| {
        (
            stat.st_size,
            (stat.st_mtime, stat.st_mtime_nsec),
            (stat.st_ctime, stat.st_ctime_nsec),
        )
    };

    state(one) == state(other)
}
