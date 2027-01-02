use std::{
    ffi::OsStr,
    io::{self, Read, Seek, SeekFrom},
    path::Path,
};

pub trait Watching {
    fn expect(&self, bytes: u64);
    fn advance(&self, bytes: u64);
    fn at(&self, name: &OsStr);
    fn is_stopped(&self) -> bool;
    fn wrote(&self, _place: &Path, _bytes: u64) {}
}

pub struct Unwatched;

#[derive(Debug, thiserror::Error)]
#[error("it was stopped")]
pub(crate) struct HeldUp;

pub(crate) struct Followed<'a, R> {
    inner: R,
    watching: &'a dyn Watching,
    counts: bool,
}

impl Watching for Unwatched {
    fn expect(&self, _: u64) {}

    fn advance(&self, _: u64) {}

    fn at(&self, _: &OsStr) {}

    fn is_stopped(&self) -> bool {
        false
    }
}

impl<'a, R> Followed<'a, R> {
    pub(crate) fn counting(inner: R, watching: &'a dyn Watching) -> Self {
        Self {
            inner,
            watching,
            counts: true,
        }
    }

    pub(crate) fn stoppable(inner: R, watching: &'a dyn Watching) -> Self {
        Self {
            inner,
            watching,
            counts: false,
        }
    }
}

impl<R: Read> Read for Followed<'_, R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.watching.is_stopped() {
            return Err(io::Error::other(HeldUp));
        }

        let read = self.inner.read(buffer)?;

        if self.counts {
            self.watching.advance(read as u64);
        }

        Ok(read)
    }
}

impl<R: Seek> Seek for Followed<'_, R> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.inner.seek(to)
    }
}
