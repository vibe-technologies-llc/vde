use std::{
    collections::VecDeque,
    ffi::{OsStr, OsString},
    os::{
        fd::{AsFd, OwnedFd},
        unix::ffi::{OsStrExt, OsStringExt},
    },
    path::{Path, PathBuf},
};

#[cfg(target_os = "linux")]
use rustix::fs::{ResolveFlags, openat2};
use rustix::{
    fs::{
        AtFlags, CWD, Mode, OFlags, Stat, StatVfs, Timestamps, fchmod, fstat, fstatvfs, ftruncate,
        futimens, mkdirat, openat, readlinkat, renameat, statat, unlinkat,
    },
    io::Errno,
};

const MAX_SYMLINK_HOPS: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Strategy {
    #[cfg(target_os = "linux")]
    Openat2,
    WalkOpenat,
}

impl Strategy {
    pub const fn platform_default() -> Self {
        #[cfg(target_os = "linux")]
        {
            Self::Openat2
        }

        #[cfg(not(target_os = "linux"))]
        {
            Self::WalkOpenat
        }
    }
}

pub struct ConfinedRoot {
    name: String,
    path: PathBuf,
    dir: OwnedFd,
    hidden: Vec<Vec<Vec<u8>>>,
    strategy: Strategy,
}

pub struct ParentAndName {
    parent: Option<OwnedFd>,
    name: OsString,
}

impl ParentAndName {
    pub fn dir_fd<'a>(&'a self, root: &'a ConfinedRoot) -> rustix::fd::BorrowedFd<'a> {
        match &self.parent {
            Some(fd) => fd.as_fd(),
            None => root.dir.as_fd(),
        }
    }

    pub fn name(&self) -> &OsStr {
        &self.name
    }
}

impl ConfinedRoot {
    pub fn open(
        name: String,
        path: PathBuf,
        hide: &[PathBuf],
        strategy: Strategy,
    ) -> Result<Self, Errno> {
        let dir = openat(
            CWD,
            &path,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
        )?;
        let hidden = hide
            .iter()
            .map(|entry| {
                entry
                    .as_os_str()
                    .as_bytes()
                    .split(|byte| *byte == b'/')
                    .filter(|part| !part.is_empty())
                    .map(|part| part.to_ascii_lowercase())
                    .collect::<Vec<_>>()
            })
            .filter(|parts| !parts.is_empty())
            .collect();

        Ok(Self {
            name,
            path,
            dir,
            hidden,
            strategy,
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn real_path(&self, components: &[Vec<u8>]) -> PathBuf {
        let mut out = self.path.clone();

        for comp in components {
            out.push(OsStr::from_bytes(comp));
        }

        out
    }

    pub fn is_hidden(&self, components: &[Vec<u8>]) -> bool {
        if self.hidden.is_empty() || components.is_empty() {
            return false;
        }

        self.hidden.iter().any(|prefix| {
            components.len() >= prefix.len()
                && components
                    .iter()
                    .zip(prefix)
                    .all(|(comp, hidden)| comp.eq_ignore_ascii_case(hidden))
        })
    }

    pub fn is_child_hidden(&self, parent: &[Vec<u8>], child: &[u8]) -> bool {
        if self.hidden.is_empty() {
            return false;
        }

        let depth = parent.len() + 1;

        self.hidden.iter().any(|prefix| {
            depth >= prefix.len()
                && parent
                    .iter()
                    .chain(std::iter::once(&child.to_vec()))
                    .zip(prefix)
                    .all(|(comp, hidden)| comp.eq_ignore_ascii_case(hidden))
        })
    }

    pub fn stat_root(&self) -> Result<Stat, Errno> {
        fstat(&self.dir)
    }

    pub fn statvfs_root(&self) -> Result<StatVfs, Errno> {
        fstatvfs(&self.dir)
    }

    pub fn statvfs_at(&self, components: &[Vec<u8>]) -> Result<StatVfs, Errno> {
        if components.is_empty() {
            return self.statvfs_root();
        }

        let fd = self.open_beneath(
            components,
            OFlags::RDONLY | OFlags::CLOEXEC,
            Mode::empty(),
            true,
        )?;

        fstatvfs(&fd)
    }

    pub fn lstat(&self, components: &[Vec<u8>]) -> Result<Stat, Errno> {
        if components.is_empty() {
            return self.stat_root();
        }

        let target = self.resolve_parent(components)?;

        statat(
            target.dir_fd(self),
            target.name(),
            AtFlags::SYMLINK_NOFOLLOW,
        )
    }

    pub fn stat(&self, components: &[Vec<u8>]) -> Result<Stat, Errno> {
        if components.is_empty() {
            return self.stat_root();
        }

        let fd = self.open_beneath(
            components,
            OFlags::RDONLY | OFlags::CLOEXEC,
            Mode::empty(),
            true,
        )?;

        fstat(&fd)
    }

    pub fn open_dir(&self, components: &[Vec<u8>]) -> Result<OwnedFd, Errno> {
        if components.is_empty() {
            return openat(
                &self.dir,
                ".",
                OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
                Mode::empty(),
            );
        }

        self.open_beneath(
            components,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
            true,
        )
    }

    pub fn open_file(
        &self,
        components: &[Vec<u8>],
        flags: OFlags,
        mode: Mode,
    ) -> Result<OwnedFd, Errno> {
        if components.is_empty() {
            return Err(Errno::ISDIR);
        }

        let flags = flags | OFlags::CLOEXEC;
        let mode = if flags.contains(OFlags::CREATE) {
            mode
        } else {
            Mode::empty()
        };

        self.open_beneath(components, flags, mode, !flags.contains(OFlags::EXCL))
    }

    pub fn mkdir(&self, components: &[Vec<u8>], mode: Mode) -> Result<(), Errno> {
        let target = self.resolve_parent(components)?;

        mkdirat(target.dir_fd(self), target.name(), mode)
    }

    pub fn unlink(&self, components: &[Vec<u8>]) -> Result<(), Errno> {
        let target = self.resolve_parent(components)?;

        unlinkat(target.dir_fd(self), target.name(), AtFlags::empty())
    }

    pub fn rmdir(&self, components: &[Vec<u8>]) -> Result<(), Errno> {
        let target = self.resolve_parent(components)?;

        unlinkat(target.dir_fd(self), target.name(), AtFlags::REMOVEDIR)
    }

    pub fn rename(&self, from: &[Vec<u8>], to: &[Vec<u8>], replace: bool) -> Result<(), Errno> {
        let src = self.resolve_parent(from)?;
        let dst = self.resolve_parent(to)?;

        if !replace && statat(dst.dir_fd(self), dst.name(), AtFlags::SYMLINK_NOFOLLOW).is_ok() {
            return Err(Errno::EXIST);
        }

        renameat(src.dir_fd(self), src.name(), dst.dir_fd(self), dst.name())
    }

    pub fn readlink(&self, components: &[Vec<u8>]) -> Result<Vec<u8>, Errno> {
        let target = self.resolve_parent(components)?;
        let link = readlinkat(target.dir_fd(self), target.name(), Vec::new())?;

        Ok(link.into_bytes())
    }

    pub fn setstat(
        &self,
        components: &[Vec<u8>],
        size: Option<u64>,
        permissions: Option<u32>,
        times: Option<Timestamps>,
    ) -> Result<(), Errno> {
        if components.is_empty() {
            return Err(Errno::ACCESS);
        }

        if let Some(size) = size {
            let fd = self.open_beneath(
                components,
                OFlags::WRONLY | OFlags::CLOEXEC,
                Mode::empty(),
                true,
            )?;

            ftruncate(&fd, size)?;

            if let Some(mode) = permissions {
                apply_chmod(&fd, mode)?;
            }

            if let Some(timestamps) = times {
                futimens(&fd, &timestamps)?;
            }

            return Ok(());
        }

        let fd = self.open_beneath(
            components,
            OFlags::RDONLY | OFlags::CLOEXEC,
            Mode::empty(),
            true,
        )?;

        if let Some(mode) = permissions {
            apply_chmod(&fd, mode)?;
        }

        if let Some(timestamps) = times {
            futimens(&fd, &timestamps)?;
        }

        Ok(())
    }

    fn resolve_parent(&self, components: &[Vec<u8>]) -> Result<ParentAndName, Errno> {
        let (last, parents) = components.split_last().ok_or(Errno::INVAL)?;

        let parent = if parents.is_empty() {
            None
        } else {
            Some(self.open_beneath(
                parents,
                OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
                Mode::empty(),
                true,
            )?)
        };

        Ok(ParentAndName {
            parent,
            name: OsString::from_vec(last.clone()),
        })
    }

    fn open_beneath(
        &self,
        components: &[Vec<u8>],
        flags: OFlags,
        mode: Mode,
        follow_final: bool,
    ) -> Result<OwnedFd, Errno> {
        let flags = flags | OFlags::NONBLOCK;

        match self.strategy {
            #[cfg(target_os = "linux")]
            Strategy::Openat2 => {
                let rel = join_relative(components);
                let effective = if follow_final {
                    flags
                } else {
                    flags | OFlags::NOFOLLOW
                };

                match openat2(
                    &self.dir,
                    &rel,
                    effective,
                    mode,
                    ResolveFlags::BENEATH | ResolveFlags::NO_MAGICLINKS,
                ) {
                    Err(Errno::NOSYS) => self.walk_openat(components, flags, mode, follow_final),
                    outcome => outcome,
                }
            }

            Strategy::WalkOpenat => self.walk_openat(components, flags, mode, follow_final),
        }
    }

    fn walk_openat(
        &self,
        components: &[Vec<u8>],
        flags: OFlags,
        mode: Mode,
        follow_final: bool,
    ) -> Result<OwnedFd, Errno> {
        let mut pending: VecDeque<Vec<u8>> = components.iter().cloned().collect();
        let mut stack: Vec<OwnedFd> = Vec::new();
        let mut hops = 0;

        loop {
            let Some(comp) = pending.pop_front() else {
                return match stack.pop() {
                    Some(fd) => Ok(fd),
                    None => openat(
                        &self.dir,
                        ".",
                        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
                        Mode::empty(),
                    ),
                };
            };

            let current_dir = stack.last().map_or(self.dir.as_fd(), AsFd::as_fd);
            let name = OsStr::from_bytes(&comp);
            let is_last = pending.is_empty();

            if !is_last {
                match openat(
                    current_dir,
                    name,
                    OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                    Mode::empty(),
                ) {
                    Ok(next) => {
                        stack.push(next);
                        continue;
                    }

                    Err(Errno::LOOP | Errno::NOTDIR) => {
                        hops += 1;

                        if hops > MAX_SYMLINK_HOPS {
                            return Err(Errno::LOOP);
                        }

                        let target = readlinkat(current_dir, name, Vec::new())?;

                        expand_symlink(target.as_bytes(), &mut stack, &mut pending)?;
                        continue;
                    }

                    Err(errno) => return Err(errno),
                }
            }

            let step_flags = flags | OFlags::NOFOLLOW | OFlags::CLOEXEC;

            match openat(current_dir, name, step_flags, mode) {
                Ok(fd) => return Ok(fd),

                Err(Errno::LOOP) if follow_final => {
                    hops += 1;

                    if hops > MAX_SYMLINK_HOPS {
                        return Err(Errno::LOOP);
                    }

                    let target = readlinkat(current_dir, name, Vec::new())?;

                    expand_symlink(target.as_bytes(), &mut stack, &mut pending)?;
                }

                Err(Errno::NOTDIR) if follow_final && flags.contains(OFlags::DIRECTORY) => {
                    let target = match readlinkat(current_dir, name, Vec::new()) {
                        Ok(target) => target,
                        Err(Errno::INVAL) => return Err(Errno::NOTDIR),
                        Err(errno) => return Err(errno),
                    };

                    hops += 1;

                    if hops > MAX_SYMLINK_HOPS {
                        return Err(Errno::LOOP);
                    }

                    expand_symlink(target.as_bytes(), &mut stack, &mut pending)?;
                }

                Err(errno) => return Err(errno),
            }
        }
    }
}

fn expand_symlink(
    target: &[u8],
    stack: &mut Vec<OwnedFd>,
    pending: &mut VecDeque<Vec<u8>>,
) -> Result<(), Errno> {
    if target.is_empty() || target.starts_with(b"/") || target.contains(&0) {
        return Err(Errno::XDEV);
    }

    let mut to_prepend = Vec::new();

    for part in target.split(|byte| *byte == b'/') {
        match part {
            b"" | b"." => {}

            b".." => {
                if to_prepend.pop().is_none() && stack.pop().is_none() {
                    return Err(Errno::XDEV);
                }
            }

            normal => to_prepend.push(normal.to_vec()),
        }
    }

    for part in to_prepend.into_iter().rev() {
        pending.push_front(part);
    }

    Ok(())
}

#[cfg(target_os = "linux")]
fn join_relative(components: &[Vec<u8>]) -> PathBuf {
    let mut joined = Vec::new();

    for (index, comp) in components.iter().enumerate() {
        if index > 0 {
            joined.push(b'/');
        }

        joined.extend_from_slice(comp);
    }

    PathBuf::from(OsString::from_vec(joined))
}

pub fn apply_chmod(fd: impl AsFd, mode: u32) -> Result<(), Errno> {
    let mode = Mode::from_bits_truncate(mode & 0o7777);

    match fchmod(fd, mode) {
        #[cfg(target_os = "android")]
        Err(Errno::PERM | Errno::OPNOTSUPP | Errno::NOSYS) => Ok(()),
        other => other,
    }
}

pub fn is_valid_root_name(name: &str) -> bool {
    let bytes = name.as_bytes();

    !bytes.is_empty()
        && bytes.len() <= 255
        && !matches!(bytes, b"." | b"..")
        && !bytes.iter().any(|byte| matches!(byte, b'/' | 0))
}

pub fn ensure_clean_path_slice(path: &Path) -> bool {
    !path.as_os_str().is_empty()
}
