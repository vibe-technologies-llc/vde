use std::{
    fs::File,
    io::{self, Seek, SeekFrom, Write},
    os::unix::fs::FileExt,
};

use rustix::fs::{MemfdFlags, SealFlags, fcntl_add_seals, ftruncate, memfd_create, sendfile};

use crate::tree::PIECE;

pub(crate) const SLOTS: usize = 16;

pub(crate) struct Ring {
    file: File,
    next: usize,
}

impl Ring {
    pub(crate) fn made() -> io::Result<Self> {
        let flags = MemfdFlags::CLOEXEC | MemfdFlags::ALLOW_SEALING;
        let held = memfd_create("what is unpacked", flags)?;

        ftruncate(&held, (SLOTS * PIECE) as u64)?;
        fcntl_add_seals(&held, SealFlags::SHRINK | SealFlags::GROW | SealFlags::SEAL)?;
        Ok(Self::over(File::from(held)))
    }

    pub(crate) fn over(file: File) -> Self {
        Self { file, next: 0 }
    }

    pub(crate) fn file(&self) -> &File {
        &self.file
    }

    pub(crate) fn takes(&mut self, bytes: &[u8]) -> io::Result<()> {
        let at = self.starts();

        self.file.seek(SeekFrom::Start(at))?;
        self.file.write_all(bytes)?;
        self.turns();
        Ok(())
    }

    pub(crate) fn starts(&self) -> u64 {
        (self.next * PIECE) as u64
    }

    pub(crate) fn turns(&mut self) {
        self.next = (self.next + 1) % SLOTS;
    }

    pub(crate) fn copies(&self, into: &mut [u8], at: u64) -> io::Result<()> {
        self.file.read_exact_at(into, at)
    }

    pub(crate) fn sends(
        &self,
        into: &File,
        at: &mut u64,
        most: usize,
    ) -> rustix::io::Result<usize> {
        sendfile(into, &self.file, Some(at), most)
    }
}
