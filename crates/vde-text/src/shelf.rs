use std::{
    ffi::OsStr,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    str,
};

const HEAD: &[u8] = b"vde fonts 2\n";

pub(crate) struct Writer(Vec<u8>);

pub(crate) struct Reader<'bytes>(&'bytes [u8]);

impl Default for Writer {
    fn default() -> Self {
        Self(HEAD.to_vec())
    }
}

impl Writer {
    pub fn number(&mut self, number: u32) {
        self.0.extend(number.to_le_bytes());
    }

    pub fn long(&mut self, number: i64) {
        self.0.extend(number.to_le_bytes());
    }

    pub fn text(&mut self, text: &str) {
        self.bytes(text.as_bytes());
    }

    pub fn path(&mut self, path: &Path) {
        self.bytes(path.as_os_str().as_bytes());
    }

    pub fn several<T>(&mut self, all: &[T], write: impl Fn(&mut Self, &T)) {
        self.number(all.len() as u32);

        for one in all {
            write(self, one);
        }
    }

    pub fn done(self) -> Vec<u8> {
        self.0
    }

    fn bytes(&mut self, bytes: &[u8]) {
        self.number(bytes.len() as u32);
        self.0.extend(bytes);
    }
}

impl<'bytes> Reader<'bytes> {
    pub fn of(bytes: &'bytes [u8]) -> Option<Self> {
        bytes.strip_prefix(HEAD).map(Self)
    }

    pub fn number(&mut self) -> Option<u32> {
        self.next().map(u32::from_le_bytes)
    }

    pub fn long(&mut self) -> Option<i64> {
        self.next().map(i64::from_le_bytes)
    }

    pub fn text(&mut self) -> Option<&'bytes str> {
        str::from_utf8(self.bytes()?).ok()
    }

    pub fn path(&mut self) -> Option<PathBuf> {
        self.bytes()
            .map(|bytes| PathBuf::from(OsStr::from_bytes(bytes)))
    }

    pub fn several<T>(&mut self, mut read: impl FnMut(&mut Self) -> Option<T>) -> Option<Vec<T>> {
        let count = self.number()? as usize;

        if count > self.0.len() {
            return None;
        }

        (0..count).map(|_| read(self)).collect()
    }

    fn bytes(&mut self) -> Option<&'bytes [u8]> {
        let length = self.number()? as usize;
        let (bytes, rest) = self.0.split_at_checked(length)?;

        self.0 = rest;
        Some(bytes)
    }

    fn next<const LENGTH: usize>(&mut self) -> Option<[u8; LENGTH]> {
        let (bytes, rest) = self.0.split_first_chunk()?;

        self.0 = rest;
        Some(*bytes)
    }
}
