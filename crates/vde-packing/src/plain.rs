use std::{
    fs::File,
    io::{self, BufReader, Read},
};

use crate::{
    tar::cut_short,
    watching::{HeldUp, Watching},
};

pub(crate) trait Stored: Read {
    fn lends(&mut self, bytes: u64) -> io::Result<Option<u64>>;
}

pub(crate) struct Plain<'a> {
    from: BufReader<File>,
    at: u64,
    ends: u64,
    watching: &'a dyn Watching,
}

impl<'a> Plain<'a> {
    pub(crate) fn over(file: File, watching: &'a dyn Watching) -> io::Result<Self> {
        const READ_AHEAD: usize = 64 << 10;

        let ends = file.metadata()?.len();

        watching.expect(ends);

        Ok(Self {
            from: BufReader::with_capacity(READ_AHEAD, file),
            at: 0,
            ends,
            watching,
        })
    }
}

impl Read for Plain<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.watching.is_stopped() {
            return Err(io::Error::other(HeldUp));
        }

        let read = self.from.read(buffer)?;

        self.at += read as u64;
        self.watching.advance(read as u64);
        Ok(read)
    }
}

impl Stored for Plain<'_> {
    fn lends(&mut self, bytes: u64) -> io::Result<Option<u64>> {
        const WORTH_IT: u64 = 1 << 20;

        if bytes < WORTH_IT {
            return Ok(None);
        }

        let at = self.at;
        let past = at
            .checked_add(bytes)
            .filter(|past| *past <= self.ends)
            .ok_or_else(cut_short)?;

        self.from
            .seek_relative(i64::try_from(bytes).map_err(|_| cut_short())?)?;
        self.at = past;
        Ok(Some(at))
    }
}

impl Stored for Box<dyn Read + '_> {
    fn lends(&mut self, _: u64) -> io::Result<Option<u64>> {
        Ok(None)
    }
}
