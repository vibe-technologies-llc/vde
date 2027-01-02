use std::io::{self, Read};

use thiserror::Error;

pub const VERSION: u32 = 3;
pub const MAX_PACKET_LEN: usize = 256 << 10;
pub const MAX_READ_LEN: u32 = 128 << 10;
pub const MAX_WRITE_LEN: usize = 128 << 10;
pub const MAX_PATH_LEN: usize = 4096;
pub const MAX_OPEN_HANDLES: usize = 64;
pub const MAX_IN_FLIGHT: usize = 64;
pub const MAX_ENTRIES_PER_READDIR: usize = 128;
pub const MAX_READDIR_BYTES: usize = 128 << 10;

pub const SSH_FXP_INIT: u8 = 1;
pub const SSH_FXP_VERSION: u8 = 2;
pub const SSH_FXP_OPEN: u8 = 3;
pub const SSH_FXP_CLOSE: u8 = 4;
pub const SSH_FXP_READ: u8 = 5;
pub const SSH_FXP_WRITE: u8 = 6;
pub const SSH_FXP_LSTAT: u8 = 7;
pub const SSH_FXP_FSTAT: u8 = 8;
pub const SSH_FXP_SETSTAT: u8 = 9;
pub const SSH_FXP_FSETSTAT: u8 = 10;
pub const SSH_FXP_OPENDIR: u8 = 11;
pub const SSH_FXP_READDIR: u8 = 12;
pub const SSH_FXP_REMOVE: u8 = 13;
pub const SSH_FXP_MKDIR: u8 = 14;
pub const SSH_FXP_RMDIR: u8 = 15;
pub const SSH_FXP_REALPATH: u8 = 16;
pub const SSH_FXP_STAT: u8 = 17;
pub const SSH_FXP_RENAME: u8 = 18;
pub const SSH_FXP_READLINK: u8 = 19;
pub const SSH_FXP_SYMLINK: u8 = 20;
pub const SSH_FXP_STATUS: u8 = 101;
pub const SSH_FXP_HANDLE: u8 = 102;
pub const SSH_FXP_DATA: u8 = 103;
pub const SSH_FXP_NAME: u8 = 104;
pub const SSH_FXP_ATTRS: u8 = 105;
pub const SSH_FXP_EXTENDED: u8 = 200;
pub const SSH_FXP_EXTENDED_REPLY: u8 = 201;

pub const SSH_FX_OK: u32 = 0;
pub const SSH_FX_EOF: u32 = 1;
pub const SSH_FX_NO_SUCH_FILE: u32 = 2;
pub const SSH_FX_PERMISSION_DENIED: u32 = 3;
pub const SSH_FX_FAILURE: u32 = 4;
pub const SSH_FX_BAD_MESSAGE: u32 = 5;
pub const SSH_FX_OP_UNSUPPORTED: u32 = 8;

pub const SSH_FXF_READ: u32 = 0x01;
pub const SSH_FXF_WRITE: u32 = 0x02;
pub const SSH_FXF_APPEND: u32 = 0x04;
pub const SSH_FXF_CREAT: u32 = 0x08;
pub const SSH_FXF_TRUNC: u32 = 0x10;
pub const SSH_FXF_EXCL: u32 = 0x20;

const ATTR_SIZE: u32 = 0x01;
const ATTR_UIDGID: u32 = 0x02;
const ATTR_PERMISSIONS: u32 = 0x04;
const ATTR_ACMODTIME: u32 = 0x08;
const ATTR_EXTENDED: u32 = 0x8000_0000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum WireError {
    #[error("a packet ended before its fields did")]
    Short,
    #[error("a packet claimed an invalid length of {length} bytes")]
    InvalidLength { length: usize },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Attrs {
    pub size: Option<u64>,
    pub uid_gid: Option<(u32, u32)>,
    pub permissions: Option<u32>,
    pub times: Option<(u32, u32)>,
}

pub struct Parts<'a> {
    left: &'a [u8],
}

impl<'a> Parts<'a> {
    pub const fn new(bytes: &'a [u8]) -> Self {
        Self { left: bytes }
    }

    pub fn u32(&mut self) -> Result<u32, WireError> {
        let (chunk, rest) = self.left.split_first_chunk().ok_or(WireError::Short)?;

        self.left = rest;
        Ok(u32::from_be_bytes(*chunk))
    }

    pub fn u64(&mut self) -> Result<u64, WireError> {
        let (chunk, rest) = self.left.split_first_chunk().ok_or(WireError::Short)?;

        self.left = rest;
        Ok(u64::from_be_bytes(*chunk))
    }

    pub fn bytes(&mut self) -> Result<&'a [u8], WireError> {
        let len = self.u32()? as usize;
        let (slice, rest) = self.left.split_at_checked(len).ok_or(WireError::Short)?;

        self.left = rest;
        Ok(slice)
    }

    pub fn attrs(&mut self) -> Result<Attrs, WireError> {
        let flags = self.u32()?;
        let mut attrs = Attrs::default();

        if flags & ATTR_SIZE != 0 {
            attrs.size = Some(self.u64()?);
        }

        if flags & ATTR_UIDGID != 0 {
            attrs.uid_gid = Some((self.u32()?, self.u32()?));
        }

        if flags & ATTR_PERMISSIONS != 0 {
            attrs.permissions = Some(self.u32()?);
        }

        if flags & ATTR_ACMODTIME != 0 {
            attrs.times = Some((self.u32()?, self.u32()?));
        }

        if flags & ATTR_EXTENDED != 0 {
            let count = self.u32()?;

            for _ in 0..count {
                self.bytes()?;
                self.bytes()?;
            }
        }

        Ok(attrs)
    }
}

pub struct PacketWriter<'a> {
    out: &'a mut Vec<u8>,
    start: usize,
}

impl<'a> PacketWriter<'a> {
    pub fn begin(out: &'a mut Vec<u8>, kind: u8) -> Self {
        let start = out.len();

        out.extend_from_slice(&[0; 4]);
        out.push(kind);
        Self { out, start }
    }

    pub fn u32(&mut self, value: u32) -> &mut Self {
        self.out.extend_from_slice(&value.to_be_bytes());
        self
    }

    pub fn u64(&mut self, value: u64) -> &mut Self {
        self.out.extend_from_slice(&value.to_be_bytes());
        self
    }

    pub fn bytes(&mut self, value: &[u8]) -> &mut Self {
        self.u32(value.len() as u32);
        self.out.extend_from_slice(value);
        self
    }

    pub fn attrs(&mut self, attrs: Attrs) -> &mut Self {
        let mut flags = 0_u32;

        if attrs.size.is_some() {
            flags |= ATTR_SIZE;
        }

        if attrs.uid_gid.is_some() {
            flags |= ATTR_UIDGID;
        }

        if attrs.permissions.is_some() {
            flags |= ATTR_PERMISSIONS;
        }

        if attrs.times.is_some() {
            flags |= ATTR_ACMODTIME;
        }

        self.u32(flags);

        if let Some(size) = attrs.size {
            self.u64(size);
        }

        if let Some((uid, gid)) = attrs.uid_gid {
            self.u32(uid).u32(gid);
        }

        if let Some(permissions) = attrs.permissions {
            self.u32(permissions);
        }

        if let Some((atime, mtime)) = attrs.times {
            self.u32(atime).u32(mtime);
        }

        self
    }

    pub fn finish(self) {
        let body_len = (self.out.len() - self.start - 4) as u32;

        self.out[self.start..self.start + 4].copy_from_slice(&body_len.to_be_bytes());
    }
}

pub fn write_status(out: &mut Vec<u8>, id: u32, code: u32) {
    let mut writer = PacketWriter::begin(out, SSH_FXP_STATUS);

    writer.u32(id).u32(code).bytes(b"").bytes(b"");
    writer.finish();
}

pub fn read_packet(from: &mut impl Read) -> io::Result<Option<(u8, Vec<u8>)>> {
    let mut head = [0_u8; 5];

    if !read_exact_or_eof(from, &mut head)? {
        return Ok(None);
    }

    let length = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;

    if length == 0 || length > MAX_PACKET_LEN {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            WireError::InvalidLength { length },
        ));
    }

    let mut body = vec![0_u8; length - 1];

    from.read_exact(&mut body)?;
    Ok(Some((head[4], body)))
}

fn read_exact_or_eof(from: &mut impl Read, buf: &mut [u8]) -> io::Result<bool> {
    let mut read = 0;

    while read < buf.len() {
        match from.read(&mut buf[read..]) {
            Ok(0) if read == 0 => return Ok(false),
            Ok(0) => return Err(io::Error::from(io::ErrorKind::UnexpectedEof)),
            Ok(n) => read += n,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }

    Ok(true)
}

#[derive(Default)]
pub struct PacketFramer {
    buf: Vec<u8>,
    pos: usize,
}

impl PacketFramer {
    pub fn push(&mut self, bytes: &[u8]) {
        if self.pos == self.buf.len() {
            self.buf.clear();
            self.pos = 0;
        } else if self.pos > 0 && self.pos >= self.buf.len() / 2 {
            self.buf.copy_within(self.pos.., 0);
            self.buf.truncate(self.buf.len() - self.pos);
            self.pos = 0;
        }

        self.buf.extend_from_slice(bytes);
    }

    pub fn next(&mut self) -> Result<Option<(u8, Vec<u8>)>, WireError> {
        let avail = &self.buf[self.pos..];

        if avail.len() < 4 {
            return Ok(None);
        }

        let length = u32::from_be_bytes([avail[0], avail[1], avail[2], avail[3]]) as usize;

        if length == 0 || length > MAX_PACKET_LEN {
            return Err(WireError::InvalidLength { length });
        }

        if avail.len() < 4 + length {
            return Ok(None);
        }

        let kind = avail[4];
        let body = avail[5..4 + length].to_vec();

        self.pos += 4 + length;

        if self.pos == self.buf.len() {
            self.buf.clear();
            self.pos = 0;
        }

        Ok(Some((kind, body)))
    }
}
