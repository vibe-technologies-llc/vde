use std::{
    collections::{HashMap, VecDeque},
    ffi::OsString,
    io::{self, BufReader, BufWriter, Read, Write},
    os::{
        fd::{AsFd, OwnedFd},
        unix::ffi::{OsStrExt, OsStringExt},
    },
    path::{Path, PathBuf},
    sync::Arc,
};

use rustix::{
    fs::{
        AtFlags, Mode, OFlags, RawDir, Stat, StatVfs, Timespec, Timestamps, fstat, fsync,
        ftruncate, futimens, statat,
    },
    io::{Errno, pread, pwrite, write},
};
use thiserror::Error;

use crate::sftp::{
    BrowseRoot,
    confined::{ConfinedRoot, Strategy, apply_chmod, ensure_clean_path_slice, is_valid_root_name},
    wire::{
        Attrs, MAX_ENTRIES_PER_READDIR, MAX_OPEN_HANDLES, MAX_PACKET_LEN, MAX_PATH_LEN,
        MAX_READ_LEN, MAX_READDIR_BYTES, MAX_WRITE_LEN, PacketWriter, Parts, SSH_FX_BAD_MESSAGE,
        SSH_FX_EOF, SSH_FX_FAILURE, SSH_FX_NO_SUCH_FILE, SSH_FX_OK, SSH_FX_OP_UNSUPPORTED,
        SSH_FX_PERMISSION_DENIED, SSH_FXF_APPEND, SSH_FXF_CREAT, SSH_FXF_EXCL, SSH_FXF_READ,
        SSH_FXF_TRUNC, SSH_FXF_WRITE, SSH_FXP_ATTRS, SSH_FXP_CLOSE, SSH_FXP_DATA, SSH_FXP_EXTENDED,
        SSH_FXP_EXTENDED_REPLY, SSH_FXP_FSETSTAT, SSH_FXP_FSTAT, SSH_FXP_HANDLE, SSH_FXP_INIT,
        SSH_FXP_LSTAT, SSH_FXP_MKDIR, SSH_FXP_NAME, SSH_FXP_OPEN, SSH_FXP_OPENDIR, SSH_FXP_READ,
        SSH_FXP_READDIR, SSH_FXP_READLINK, SSH_FXP_REALPATH, SSH_FXP_REMOVE, SSH_FXP_RENAME,
        SSH_FXP_RMDIR, SSH_FXP_SETSTAT, SSH_FXP_STAT, SSH_FXP_SYMLINK, SSH_FXP_VERSION,
        SSH_FXP_WRITE, VERSION, WireError, read_packet, write_status,
    },
};

const MAX_DEPTH: usize = 64;
const RAWDIR_BUF_LEN: usize = 8192;

#[derive(Debug, Error)]
pub enum ProtocolError {
    #[error(transparent)]
    Wire(#[from] WireError),
    #[error("the client sent another packet before init")]
    NotInitialized,
    #[error("the client sent init twice")]
    AlreadyInitialized,
}

enum Target<'a> {
    VirtualRoot,
    Inside {
        root_index: usize,
        components: Vec<Vec<u8>>,
        _marker: std::marker::PhantomData<&'a ()>,
    },
}

enum OpenHandle {
    File(OpenFile),
    Dir(OpenDir),
    VirtualRootDir { listed: bool },
}

struct OpenFile {
    fd: OwnedFd,
    real_path: PathBuf,
    appends: bool,
    modified: bool,
}

struct OpenDir {
    root_index: usize,
    dir_components: Vec<Vec<u8>>,
    fd: OwnedFd,
    buf: Vec<u8>,
    pending: VecDeque<OsString>,
    done: bool,
}

pub type ChangeHook = Arc<dyn Fn(&Path) + Send + Sync>;

pub struct SftpServer {
    roots: Vec<ConfinedRoot>,
    on_change: Option<ChangeHook>,
    initialized: bool,
    next_handle: u64,
    handles: HashMap<u64, OpenHandle>,
}

impl SftpServer {
    pub fn new(roots: &[BrowseRoot], on_change: Option<ChangeHook>) -> Self {
        Self::with_strategy(roots, on_change, Strategy::platform_default())
    }

    pub fn with_strategy(
        roots: &[BrowseRoot],
        on_change: Option<ChangeHook>,
        strategy: Strategy,
    ) -> Self {
        let mut confined = Vec::new();
        let mut seen = Vec::new();

        for root in roots {
            if !is_valid_root_name(&root.name)
                || !ensure_clean_path_slice(&root.path)
                || seen.iter().any(|existing: &String| existing == &root.name)
            {
                continue;
            }

            if let Ok(opened) =
                ConfinedRoot::open(root.name.clone(), root.path.clone(), &root.hide, strategy)
            {
                seen.push(root.name.clone());
                confined.push(opened);
            }
        }

        Self {
            roots: confined,
            on_change,
            initialized: false,
            next_handle: 1,
            handles: HashMap::new(),
        }
    }

    pub fn open_handle_count(&self) -> usize {
        self.handles.len()
    }

    pub fn handle_packet(
        &mut self,
        kind: u8,
        body: &[u8],
        out: &mut Vec<u8>,
    ) -> Result<(), ProtocolError> {
        if kind == SSH_FXP_INIT {
            if self.initialized {
                return Err(ProtocolError::AlreadyInitialized);
            }

            let mut parts = Parts::new(body);

            let _client_version = parts.u32()?;

            self.initialized = true;
            write_version(out);
            return Ok(());
        }

        if !self.initialized {
            return Err(ProtocolError::NotInitialized);
        }

        let mut parts = Parts::new(body);

        let id = parts.u32()?;

        match self.dispatch(kind, id, &mut parts, out) {
            Ok(()) => Ok(()),

            Err(WireError::Short | WireError::InvalidLength { .. }) => {
                write_status(out, id, SSH_FX_BAD_MESSAGE);
                Ok(())
            }
        }
    }

    fn dispatch(
        &mut self,
        kind: u8,
        id: u32,
        parts: &mut Parts<'_>,
        out: &mut Vec<u8>,
    ) -> Result<(), WireError> {
        match kind {
            SSH_FXP_OPEN => self.handle_open(id, parts, out),
            SSH_FXP_CLOSE => self.handle_close(id, parts, out),
            SSH_FXP_READ => self.handle_read(id, parts, out),
            SSH_FXP_WRITE => self.handle_write(id, parts, out),
            SSH_FXP_LSTAT => self.handle_stat(id, parts, out, false),
            SSH_FXP_STAT => self.handle_stat(id, parts, out, true),
            SSH_FXP_FSTAT => self.handle_fstat(id, parts, out),
            SSH_FXP_SETSTAT => self.handle_setstat(id, parts, out),
            SSH_FXP_FSETSTAT => self.handle_fsetstat(id, parts, out),
            SSH_FXP_OPENDIR => self.handle_opendir(id, parts, out),
            SSH_FXP_READDIR => self.handle_readdir(id, parts, out),
            SSH_FXP_REMOVE => self.handle_remove(id, parts, out),
            SSH_FXP_MKDIR => self.handle_mkdir(id, parts, out),
            SSH_FXP_RMDIR => self.handle_rmdir(id, parts, out),
            SSH_FXP_REALPATH => self.handle_realpath(id, parts, out),
            SSH_FXP_RENAME => self.handle_rename(id, parts, out, false),
            SSH_FXP_READLINK => self.handle_readlink(id, parts, out),

            SSH_FXP_SYMLINK => {
                let _ = parts.bytes()?;
                let _ = parts.bytes()?;

                write_status(out, id, SSH_FX_OP_UNSUPPORTED);
                Ok(())
            }

            SSH_FXP_EXTENDED => self.handle_extended(id, parts, out),

            _ => {
                write_status(out, id, SSH_FX_OP_UNSUPPORTED);
                Ok(())
            }
        }
    }

    fn notify_change(&self, path: &Path) {
        if let Some(hook) = &self.on_change {
            hook(path);
        }
    }

    fn allocate_handle(&mut self, handle: OpenHandle) -> Result<u64, u32> {
        if self.handles.len() >= MAX_OPEN_HANDLES {
            return Err(SSH_FX_FAILURE);
        }

        let key = self.next_handle;

        self.next_handle = self.next_handle.wrapping_add(1).max(1);
        self.handles.insert(key, handle);
        Ok(key)
    }

    fn resolve(&self, raw: &[u8], allow_dot: bool, for_write: bool) -> Result<Target<'_>, u32> {
        if raw.is_empty() || raw.len() > MAX_PATH_LEN || raw.contains(&0) {
            return Err(SSH_FX_PERMISSION_DENIED);
        }

        if raw == b"/" || (allow_dot && raw == b".") {
            return Ok(Target::VirtualRoot);
        }

        if !raw.starts_with(b"/") {
            return Err(SSH_FX_PERMISSION_DENIED);
        }

        let mut parts: Vec<Vec<u8>> = Vec::new();

        for piece in raw[1..].split(|byte| *byte == b'/') {
            match piece {
                b"" | b"." => {}
                b".." => return Err(SSH_FX_PERMISSION_DENIED),
                name if name.len() > 255 => return Err(SSH_FX_PERMISSION_DENIED),

                name => {
                    parts.push(name.to_vec());

                    if parts.len() > MAX_DEPTH {
                        return Err(SSH_FX_PERMISSION_DENIED);
                    }
                }
            }
        }

        let Some((root_name, rest)) = parts.split_first() else {
            return Ok(Target::VirtualRoot);
        };
        let Some(root_index) = self
            .roots
            .iter()
            .position(|root| root.name().as_bytes() == root_name.as_slice())
        else {
            return Err(if for_write && rest.is_empty() {
                SSH_FX_PERMISSION_DENIED
            } else {
                SSH_FX_NO_SUCH_FILE
            });
        };

        if self.roots[root_index].is_hidden(rest) {
            return Err(SSH_FX_PERMISSION_DENIED);
        }

        Ok(Target::Inside {
            root_index,
            components: rest.to_vec(),
            _marker: std::marker::PhantomData,
        })
    }

    fn resolve_inside(&self, raw: &[u8], for_write: bool) -> Result<(usize, Vec<Vec<u8>>), u32> {
        match self.resolve(raw, false, for_write)? {
            Target::Inside {
                root_index,
                components,
                ..
            } if !components.is_empty() => Ok((root_index, components)),
            _ => Err(SSH_FX_PERMISSION_DENIED),
        }
    }

    fn handle_open(
        &mut self,
        id: u32,
        parts: &mut Parts<'_>,
        out: &mut Vec<u8>,
    ) -> Result<(), WireError> {
        let path = parts.bytes()?;
        let pflags = parts.u32()?;
        let attrs = parts.attrs()?;

        if self.handles.len() >= MAX_OPEN_HANDLES {
            write_status(out, id, SSH_FX_FAILURE);
            return Ok(());
        }

        let (root_index, components) = match self.resolve_inside(path, pflags & SSH_FXF_CREAT != 0)
        {
            Ok(resolved) => resolved,

            Err(status) => {
                write_status(out, id, status);
                return Ok(());
            }
        };

        let mut oflags = match (pflags & SSH_FXF_READ != 0, pflags & SSH_FXF_WRITE != 0) {
            (true, true) => OFlags::RDWR,
            (false, true) => OFlags::WRONLY,
            (true, false) | (false, false) => OFlags::RDONLY,
        };
        let appends = pflags & SSH_FXF_APPEND != 0;

        if appends {
            oflags |= OFlags::APPEND;
        }

        if pflags & SSH_FXF_CREAT != 0 {
            oflags |= OFlags::CREATE;
        }

        if pflags & SSH_FXF_TRUNC != 0 {
            oflags |= OFlags::TRUNC;
        }

        if pflags & SSH_FXF_EXCL != 0 {
            oflags |= OFlags::EXCL;
        }

        let mode = Mode::from_bits_truncate(attrs.permissions.unwrap_or(0o644) & 0o777);
        let root = &self.roots[root_index];
        let real_path = root.real_path(&components);

        let fd = match root.open_file(&components, oflags, mode) {
            Ok(fd) => fd,

            Err(errno) => {
                write_status(out, id, status_of(errno));
                return Ok(());
            }
        };

        let modified = pflags & (SSH_FXF_CREAT | SSH_FXF_TRUNC) != 0;

        match self.allocate_handle(OpenHandle::File(OpenFile {
            fd,
            real_path,
            appends,
            modified,
        })) {
            Ok(handle) => write_handle(out, id, handle),
            Err(status) => write_status(out, id, status),
        }

        Ok(())
    }

    fn handle_close(
        &mut self,
        id: u32,
        parts: &mut Parts<'_>,
        out: &mut Vec<u8>,
    ) -> Result<(), WireError> {
        let Some(key) = parse_handle(parts.bytes()?) else {
            write_status(out, id, SSH_FX_FAILURE);
            return Ok(());
        };

        let Some(handle) = self.handles.remove(&key) else {
            write_status(out, id, SSH_FX_FAILURE);
            return Ok(());
        };

        if let OpenHandle::File(file) = handle {
            let modified_path = file.modified.then_some(file.real_path);

            drop(file.fd);

            if let Some(path) = modified_path {
                self.notify_change(&path);
            }
        }

        write_status(out, id, SSH_FX_OK);
        Ok(())
    }

    fn handle_read(
        &mut self,
        id: u32,
        parts: &mut Parts<'_>,
        out: &mut Vec<u8>,
    ) -> Result<(), WireError> {
        let Some(key) = parse_handle(parts.bytes()?) else {
            write_status(out, id, SSH_FX_FAILURE);
            return Ok(());
        };
        let offset = parts.u64()?;
        let requested = parts.u32()?;

        if offset > i64::MAX as u64 {
            write_status(out, id, SSH_FX_EOF);
            return Ok(());
        }

        let Some(OpenHandle::File(file)) = self.handles.get(&key) else {
            write_status(out, id, SSH_FX_FAILURE);
            return Ok(());
        };

        let len = requested.min(MAX_READ_LEN) as usize;
        let mut buf = vec![0_u8; len];

        match pread(&file.fd, &mut buf, offset) {
            Ok(0) => write_status(out, id, SSH_FX_EOF),

            Ok(n) => {
                let mut writer = PacketWriter::begin(out, SSH_FXP_DATA);

                writer.u32(id).bytes(&buf[..n]);
                writer.finish();
            }

            Err(errno) => write_status(out, id, status_of(errno)),
        }

        Ok(())
    }

    fn handle_write(
        &mut self,
        id: u32,
        parts: &mut Parts<'_>,
        out: &mut Vec<u8>,
    ) -> Result<(), WireError> {
        let Some(key) = parse_handle(parts.bytes()?) else {
            write_status(out, id, SSH_FX_FAILURE);
            return Ok(());
        };
        let offset = parts.u64()?;
        let data = parts.bytes()?;

        if data.len() > MAX_WRITE_LEN || offset > i64::MAX as u64 {
            write_status(out, id, SSH_FX_BAD_MESSAGE);
            return Ok(());
        }

        let Some(OpenHandle::File(file)) = self.handles.get_mut(&key) else {
            write_status(out, id, SSH_FX_FAILURE);
            return Ok(());
        };

        let mut written = 0;

        while written < data.len() {
            let result = if file.appends {
                write(&file.fd, &data[written..])
            } else {
                pwrite(&file.fd, &data[written..], offset + written as u64)
            };

            match result {
                Ok(0) => {
                    write_status(out, id, SSH_FX_FAILURE);
                    return Ok(());
                }

                Ok(n) => written += n,
                Err(Errno::INTR) => {}

                Err(errno) => {
                    write_status(out, id, status_of(errno));
                    return Ok(());
                }
            }
        }

        file.modified = true;
        write_status(out, id, SSH_FX_OK);
        Ok(())
    }

    fn handle_stat(
        &self,
        id: u32,
        parts: &mut Parts<'_>,
        out: &mut Vec<u8>,
        follow: bool,
    ) -> Result<(), WireError> {
        let path = parts.bytes()?;

        match self.resolve(path, false, false) {
            Ok(Target::VirtualRoot) => {
                write_attrs(out, id, virtual_root_attrs());
            }

            Ok(Target::Inside {
                root_index,
                components,
                ..
            }) => {
                let root = &self.roots[root_index];
                let stat = if follow {
                    root.stat(&components)
                } else {
                    root.lstat(&components)
                };

                match stat {
                    Ok(stat) => write_attrs(out, id, attrs_of(&stat)),
                    Err(errno) => write_status(out, id, status_of(errno)),
                }
            }

            Err(status) => write_status(out, id, status),
        }

        Ok(())
    }

    fn handle_fstat(
        &self,
        id: u32,
        parts: &mut Parts<'_>,
        out: &mut Vec<u8>,
    ) -> Result<(), WireError> {
        let Some(key) = parse_handle(parts.bytes()?) else {
            write_status(out, id, SSH_FX_FAILURE);
            return Ok(());
        };

        match self.handles.get(&key) {
            Some(OpenHandle::File(file)) => match fstat(&file.fd) {
                Ok(stat) => write_attrs(out, id, attrs_of(&stat)),
                Err(errno) => write_status(out, id, status_of(errno)),
            },
            Some(OpenHandle::Dir(dir)) => match fstat(&dir.fd) {
                Ok(stat) => write_attrs(out, id, attrs_of(&stat)),
                Err(errno) => write_status(out, id, status_of(errno)),
            },

            Some(OpenHandle::VirtualRootDir { .. }) => {
                write_attrs(out, id, virtual_root_attrs());
            }

            None => write_status(out, id, SSH_FX_FAILURE),
        }

        Ok(())
    }

    fn handle_setstat(
        &self,
        id: u32,
        parts: &mut Parts<'_>,
        out: &mut Vec<u8>,
    ) -> Result<(), WireError> {
        let path = parts.bytes()?;
        let attrs = parts.attrs()?;

        let (root_index, components) = match self.resolve_inside(path, true) {
            Ok(resolved) => resolved,

            Err(status) => {
                write_status(out, id, status);
                return Ok(());
            }
        };

        let root = &self.roots[root_index];
        let timestamps = attrs.times.map(timestamps_of);

        match root.setstat(&components, attrs.size, attrs.permissions, timestamps) {
            Ok(()) => {
                if attrs.size.is_some() {
                    self.notify_change(&root.real_path(&components));
                }

                write_status(out, id, SSH_FX_OK);
            }

            Err(errno) => write_status(out, id, status_of(errno)),
        }

        Ok(())
    }

    fn handle_fsetstat(
        &mut self,
        id: u32,
        parts: &mut Parts<'_>,
        out: &mut Vec<u8>,
    ) -> Result<(), WireError> {
        let Some(key) = parse_handle(parts.bytes()?) else {
            write_status(out, id, SSH_FX_FAILURE);
            return Ok(());
        };
        let attrs = parts.attrs()?;

        let Some(OpenHandle::File(file)) = self.handles.get_mut(&key) else {
            write_status(out, id, SSH_FX_FAILURE);
            return Ok(());
        };

        if let Some(size) = attrs.size {
            if let Err(errno) = ftruncate(&file.fd, size) {
                write_status(out, id, status_of(errno));
                return Ok(());
            }

            file.modified = true;
        }

        if let Some(mode) = attrs.permissions
            && let Err(errno) = apply_chmod(&file.fd, mode)
        {
            write_status(out, id, status_of(errno));
            return Ok(());
        }

        if let Some(times) = attrs.times {
            let timestamps = timestamps_of(times);

            if let Err(errno) = futimens(&file.fd, &timestamps) {
                write_status(out, id, status_of(errno));
                return Ok(());
            }
        }

        write_status(out, id, SSH_FX_OK);
        Ok(())
    }

    fn handle_opendir(
        &mut self,
        id: u32,
        parts: &mut Parts<'_>,
        out: &mut Vec<u8>,
    ) -> Result<(), WireError> {
        let path = parts.bytes()?;

        if self.handles.len() >= MAX_OPEN_HANDLES {
            write_status(out, id, SSH_FX_FAILURE);
            return Ok(());
        }

        let open_dir = match self.resolve(path, false, false) {
            Ok(Target::VirtualRoot) => OpenHandle::VirtualRootDir { listed: false },

            Ok(Target::Inside {
                root_index,
                components,
                ..
            }) => match self.roots[root_index].open_dir(&components) {
                Ok(fd) => OpenHandle::Dir(OpenDir {
                    root_index,
                    dir_components: components,
                    fd,
                    buf: Vec::with_capacity(RAWDIR_BUF_LEN),
                    pending: VecDeque::new(),
                    done: false,
                }),

                Err(errno) => {
                    write_status(out, id, status_of(errno));
                    return Ok(());
                }
            },

            Err(status) => {
                write_status(out, id, status);
                return Ok(());
            }
        };

        match self.allocate_handle(open_dir) {
            Ok(handle) => write_handle(out, id, handle),
            Err(status) => write_status(out, id, status),
        }

        Ok(())
    }

    fn handle_readdir(
        &mut self,
        id: u32,
        parts: &mut Parts<'_>,
        out: &mut Vec<u8>,
    ) -> Result<(), WireError> {
        let Some(key) = parse_handle(parts.bytes()?) else {
            write_status(out, id, SSH_FX_FAILURE);
            return Ok(());
        };

        let Some(handle) = self.handles.get_mut(&key) else {
            write_status(out, id, SSH_FX_FAILURE);
            return Ok(());
        };

        match handle {
            OpenHandle::File(_) => {
                write_status(out, id, SSH_FX_FAILURE);
            }

            OpenHandle::VirtualRootDir { listed } => {
                if *listed {
                    write_status(out, id, SSH_FX_EOF);
                    return Ok(());
                }

                *listed = true;

                let mut entries = Vec::with_capacity(self.roots.len());

                for root in &self.roots {
                    let attrs = root
                        .stat_root()
                        .map(|stat| attrs_of(&stat))
                        .unwrap_or_else(|_| virtual_root_attrs());

                    entries.push((root.name().as_bytes().to_vec(), attrs));
                }

                if entries.is_empty() {
                    write_status(out, id, SSH_FX_EOF);
                } else {
                    write_names(out, id, &entries);
                }
            }

            OpenHandle::Dir(dir) => {
                let root = &self.roots[dir.root_index];
                let mut entries: Vec<(Vec<u8>, Attrs)> = Vec::new();
                let mut approx_bytes = 0_usize;

                while entries.len() < MAX_ENTRIES_PER_READDIR && approx_bytes < MAX_READDIR_BYTES {
                    if dir.pending.is_empty() {
                        if dir.done {
                            break;
                        }

                        let mut raw = RawDir::new(dir.fd.as_fd(), dir.buf.spare_capacity_mut());
                        let mut read_any = false;

                        while let Some(next) = raw.next() {
                            read_any = true;

                            let Ok(entry) = next else {
                                dir.done = true;
                                break;
                            };
                            let name = entry.file_name().to_bytes();

                            if matches!(name, b"." | b"..")
                                || root.is_child_hidden(&dir.dir_components, name)
                            {
                                continue;
                            }

                            dir.pending.push_back(OsString::from_vec(name.to_vec()));
                        }

                        if !read_any {
                            dir.done = true;
                            break;
                        }
                    }

                    while let Some(name) = dir.pending.pop_front() {
                        let Ok(stat) =
                            statat(dir.fd.as_fd(), name.as_os_str(), AtFlags::SYMLINK_NOFOLLOW)
                        else {
                            continue;
                        };
                        let bytes = name.as_os_str().as_bytes().to_vec();

                        approx_bytes += bytes.len() + 48;
                        entries.push((bytes, attrs_of(&stat)));

                        if entries.len() >= MAX_ENTRIES_PER_READDIR
                            || approx_bytes >= MAX_READDIR_BYTES
                        {
                            break;
                        }
                    }
                }

                if entries.is_empty() {
                    write_status(out, id, SSH_FX_EOF);
                } else {
                    write_names(out, id, &entries);
                }
            }
        }

        Ok(())
    }

    fn handle_remove(
        &self,
        id: u32,
        parts: &mut Parts<'_>,
        out: &mut Vec<u8>,
    ) -> Result<(), WireError> {
        let path = parts.bytes()?;

        let (root_index, components) = match self.resolve_inside(path, true) {
            Ok(resolved) => resolved,

            Err(status) => {
                write_status(out, id, status);
                return Ok(());
            }
        };

        let root = &self.roots[root_index];

        match root.unlink(&components) {
            Ok(()) => {
                self.notify_change(&root.real_path(&components));
                write_status(out, id, SSH_FX_OK);
            }

            Err(errno) => write_status(out, id, status_of(errno)),
        }

        Ok(())
    }

    fn handle_mkdir(
        &self,
        id: u32,
        parts: &mut Parts<'_>,
        out: &mut Vec<u8>,
    ) -> Result<(), WireError> {
        let path = parts.bytes()?;
        let attrs = parts.attrs()?;

        let (root_index, components) = match self.resolve_inside(path, true) {
            Ok(resolved) => resolved,

            Err(status) => {
                write_status(out, id, status);
                return Ok(());
            }
        };

        let mode = Mode::from_bits_truncate(attrs.permissions.unwrap_or(0o755) & 0o777);
        let root = &self.roots[root_index];

        match root.mkdir(&components, mode) {
            Ok(()) => {
                self.notify_change(&root.real_path(&components));
                write_status(out, id, SSH_FX_OK);
            }

            Err(errno) => write_status(out, id, status_of(errno)),
        }

        Ok(())
    }

    fn handle_rmdir(
        &self,
        id: u32,
        parts: &mut Parts<'_>,
        out: &mut Vec<u8>,
    ) -> Result<(), WireError> {
        let path = parts.bytes()?;

        let (root_index, components) = match self.resolve_inside(path, true) {
            Ok(resolved) => resolved,

            Err(status) => {
                write_status(out, id, status);
                return Ok(());
            }
        };

        let root = &self.roots[root_index];

        match root.rmdir(&components) {
            Ok(()) => {
                self.notify_change(&root.real_path(&components));
                write_status(out, id, SSH_FX_OK);
            }

            Err(errno) => write_status(out, id, status_of(errno)),
        }

        Ok(())
    }

    fn handle_realpath(
        &self,
        id: u32,
        parts: &mut Parts<'_>,
        out: &mut Vec<u8>,
    ) -> Result<(), WireError> {
        let path = parts.bytes()?;

        match self.resolve(path, true, false) {
            Ok(Target::VirtualRoot) => {
                write_names(out, id, &[(b"/".to_vec(), virtual_root_attrs())]);
            }

            Ok(Target::Inside {
                root_index,
                components,
                ..
            }) => {
                let root = &self.roots[root_index];
                let stat = match root.stat(&components) {
                    Ok(stat) => stat,

                    Err(errno) => {
                        write_status(out, id, status_of(errno));
                        return Ok(());
                    }
                };
                let mut canonical = Vec::new();

                canonical.push(b'/');
                canonical.extend_from_slice(root.name().as_bytes());

                for comp in &components {
                    canonical.push(b'/');
                    canonical.extend_from_slice(comp);
                }

                write_names(out, id, &[(canonical, attrs_of(&stat))]);
            }

            Err(status) => write_status(out, id, status),
        }

        Ok(())
    }

    fn handle_rename(
        &self,
        id: u32,
        parts: &mut Parts<'_>,
        out: &mut Vec<u8>,
        replace: bool,
    ) -> Result<(), WireError> {
        let old = parts.bytes()?;
        let new = parts.bytes()?;

        let (old_root, old_components) = match self.resolve_inside(old, true) {
            Ok(resolved) => resolved,

            Err(status) => {
                write_status(out, id, status);
                return Ok(());
            }
        };

        let (new_root, new_components) = match self.resolve_inside(new, true) {
            Ok(resolved) => resolved,

            Err(status) => {
                write_status(out, id, status);
                return Ok(());
            }
        };

        if old_root != new_root {
            write_status(out, id, SSH_FX_FAILURE);
            return Ok(());
        }

        let root = &self.roots[old_root];

        match root.rename(&old_components, &new_components, replace) {
            Ok(()) => {
                self.notify_change(&root.real_path(&old_components));
                self.notify_change(&root.real_path(&new_components));
                write_status(out, id, SSH_FX_OK);
            }

            Err(errno) => write_status(out, id, status_of(errno)),
        }

        Ok(())
    }

    fn handle_readlink(
        &self,
        id: u32,
        parts: &mut Parts<'_>,
        out: &mut Vec<u8>,
    ) -> Result<(), WireError> {
        let path = parts.bytes()?;

        let (root_index, components) = match self.resolve_inside(path, false) {
            Ok(resolved) => resolved,

            Err(status) => {
                write_status(out, id, status);
                return Ok(());
            }
        };

        match self.roots[root_index].readlink(&components) {
            Ok(target) => write_names(out, id, &[(target, Attrs::default())]),
            Err(errno) => write_status(out, id, status_of(errno)),
        }

        Ok(())
    }

    fn handle_extended(
        &self,
        id: u32,
        parts: &mut Parts<'_>,
        out: &mut Vec<u8>,
    ) -> Result<(), WireError> {
        let name = parts.bytes()?;

        match name {
            b"posix-rename@openssh.com" => self.handle_rename(id, parts, out, true),

            b"statvfs@openssh.com" => {
                let path = parts.bytes()?;
                let vfs = match self.resolve(path, true, false) {
                    Ok(Target::VirtualRoot) => match self.roots.first() {
                        Some(root) => root.statvfs_root(),

                        None => {
                            write_status(out, id, SSH_FX_NO_SUCH_FILE);
                            return Ok(());
                        }
                    },

                    Ok(Target::Inside {
                        root_index,
                        components,
                        ..
                    }) => self.roots[root_index].statvfs_at(&components),

                    Err(status) => {
                        write_status(out, id, status);
                        return Ok(());
                    }
                };

                match vfs {
                    Ok(vfs) => write_statvfs(out, id, &vfs),
                    Err(errno) => write_status(out, id, status_of(errno)),
                }

                Ok(())
            }

            b"fsync@openssh.com" => {
                let Some(key) = parse_handle(parts.bytes()?) else {
                    write_status(out, id, SSH_FX_FAILURE);
                    return Ok(());
                };

                let Some(OpenHandle::File(file)) = self.handles.get(&key) else {
                    write_status(out, id, SSH_FX_FAILURE);
                    return Ok(());
                };

                match fsync(&file.fd) {
                    Ok(()) => write_status(out, id, SSH_FX_OK),
                    Err(errno) => write_status(out, id, status_of(errno)),
                }

                Ok(())
            }

            b"limits@openssh.com" => {
                let mut writer = PacketWriter::begin(out, SSH_FXP_EXTENDED_REPLY);

                writer
                    .u32(id)
                    .u64(MAX_PACKET_LEN as u64)
                    .u64(u64::from(MAX_READ_LEN))
                    .u64(MAX_WRITE_LEN as u64)
                    .u64(MAX_OPEN_HANDLES as u64);
                writer.finish();
                Ok(())
            }

            _ => {
                write_status(out, id, SSH_FX_OP_UNSUPPORTED);
                Ok(())
            }
        }
    }
}

impl Drop for SftpServer {
    fn drop(&mut self) {
        for handle in std::mem::take(&mut self.handles).into_values() {
            if let OpenHandle::File(OpenFile {
                fd,
                real_path,
                modified: true,
                ..
            }) = handle
            {
                drop(fd);
                self.notify_change(&real_path);
            }
        }
    }
}

pub fn serve(from: impl Read, into: impl Write, mut server: SftpServer) -> io::Result<()> {
    let mut reader = BufReader::with_capacity(64 << 10, from);
    let mut writer = BufWriter::with_capacity(64 << 10, into);
    let mut out = Vec::with_capacity(64 << 10);

    while let Some((kind, body)) = read_packet(&mut reader)? {
        out.clear();

        if server.handle_packet(kind, &body, &mut out).is_err() {
            return Err(io::Error::from(io::ErrorKind::InvalidData));
        }

        writer.write_all(&out)?;
        writer.flush()?;
    }

    Ok(())
}

fn write_version(out: &mut Vec<u8>) {
    let mut writer = PacketWriter::begin(out, SSH_FXP_VERSION);

    writer
        .u32(VERSION)
        .bytes(b"posix-rename@openssh.com")
        .bytes(b"1")
        .bytes(b"statvfs@openssh.com")
        .bytes(b"2")
        .bytes(b"fsync@openssh.com")
        .bytes(b"1")
        .bytes(b"limits@openssh.com")
        .bytes(b"1");
    writer.finish();
}

fn write_handle(out: &mut Vec<u8>, id: u32, handle: u64) {
    let mut writer = PacketWriter::begin(out, SSH_FXP_HANDLE);

    writer.u32(id).bytes(&handle.to_be_bytes());
    writer.finish();
}

fn parse_handle(raw: &[u8]) -> Option<u64> {
    raw.try_into().ok().map(u64::from_be_bytes)
}

fn write_attrs(out: &mut Vec<u8>, id: u32, attrs: Attrs) {
    let mut writer = PacketWriter::begin(out, SSH_FXP_ATTRS);

    writer.u32(id).attrs(attrs);
    writer.finish();
}

fn write_names(out: &mut Vec<u8>, id: u32, entries: &[(Vec<u8>, Attrs)]) {
    let mut writer = PacketWriter::begin(out, SSH_FXP_NAME);

    writer.u32(id).u32(entries.len() as u32);

    for (name, attrs) in entries {
        writer.bytes(name).bytes(b"").attrs(*attrs);
    }

    writer.finish();
}

fn write_statvfs(out: &mut Vec<u8>, id: u32, vfs: &StatVfs) {
    let mut writer = PacketWriter::begin(out, SSH_FXP_EXTENDED_REPLY);

    writer
        .u32(id)
        .u64(vfs.f_bsize)
        .u64(vfs.f_frsize)
        .u64(vfs.f_blocks)
        .u64(vfs.f_bfree)
        .u64(vfs.f_bavail)
        .u64(vfs.f_files)
        .u64(vfs.f_ffree)
        .u64(vfs.f_favail)
        .u64(vfs.f_fsid)
        .u64(vfs.f_flag.bits())
        .u64(vfs.f_namemax);
    writer.finish();
}

fn virtual_root_attrs() -> Attrs {
    Attrs {
        size: Some(0),
        uid_gid: None,
        permissions: Some(0o040_555),
        times: Some((0, 0)),
    }
}

fn attrs_of(stat: &Stat) -> Attrs {
    let atime = u32::try_from(stat.st_atime.max(0)).unwrap_or(u32::MAX);
    let mtime = u32::try_from(stat.st_mtime.max(0)).unwrap_or(u32::MAX);

    Attrs {
        size: Some(stat.st_size.max(0) as u64),
        uid_gid: Some((stat.st_uid, stat.st_gid)),
        permissions: Some(stat.st_mode),
        times: Some((atime, mtime)),
    }
}

fn timestamps_of((atime, mtime): (u32, u32)) -> Timestamps {
    Timestamps {
        last_access: Timespec {
            tv_sec: i64::from(atime),
            tv_nsec: 0,
        },
        last_modification: Timespec {
            tv_sec: i64::from(mtime),
            tv_nsec: 0,
        },
    }
}

const fn status_of(errno: Errno) -> u32 {
    match errno {
        Errno::NOENT => SSH_FX_NO_SUCH_FILE,
        Errno::ACCESS | Errno::PERM | Errno::XDEV | Errno::LOOP => SSH_FX_PERMISSION_DENIED,
        Errno::OPNOTSUPP | Errno::NOSYS => SSH_FX_OP_UNSUPPORTED,
        _ => SSH_FX_FAILURE,
    }
}
