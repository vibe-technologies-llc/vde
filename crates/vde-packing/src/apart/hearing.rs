use std::{
    fs::File,
    io::{self, Write},
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
};

use rustix::io::Errno;
use vde_apart::Poured;
use vde_core::Secret;
use zeroize::Zeroizing;

use super::{Asked, Job, Told, UNPACKS, ring::Ring};
use crate::{
    error::{Error, Result},
    names::{Splits, placed},
    tree::{Limits, PIECE},
    watching::Watching,
    whole::Whole,
};

const READ_AHEAD: usize = 64 << 10;
const LARGEST_MESSAGE: usize = 4 << 20;

#[derive(Clone, Copy)]
enum Piece {
    None,
    Inline(usize),
    Lent { at: u64, left: usize },
    Within { at: u64, left: u64 },
}

pub(crate) struct Heard<'a> {
    poured: Poured,
    ring: Option<Ring>,
    whole: Option<Whole>,
    copied: Vec<u8>,
    held: Vec<u8>,
    start: usize,
    end: usize,
    piece: Piece,
    archive: PathBuf,
    goal: PathBuf,
    watching: &'a dyn Watching,
}

pub(crate) enum Moving {
    NotRead(Error),
    NotWritten(io::Error),
}

impl<'a> Heard<'a> {
    pub(crate) fn asking(
        archive: &Path,
        (read, goal): (&Whole, Option<(&File, &Path)>),
        (password, limits): (Option<&Secret>, Limits),
        watching: &'a dyn Watching,
        job: Job,
    ) -> Result<Self> {
        let asked = Asked {
            name: archive.file_name().unwrap_or_default().to_os_string(),
            password: password.map(Secret::reveal),
            limits,
            job,
        };
        let not_started = |source| Error::ReaderNotStarted {
            path: archive.to_path_buf(),
            source,
        };
        let unsaid = |source| {
            not_started(vde_apart::Error::NotAnswered {
                source: io::Error::other(source),
            })
        };

        let size = postcard::experimental::serialized_size(&asked).map_err(unsaid)?;
        let mut said = Zeroizing::new(vec![0; size]);

        postcard::to_slice(&asked, &mut said).map_err(unsaid)?;

        let whole = match asked.job {
            Job::Unpack { .. } => Some(
                read.files()
                    .and_then(Whole::of)
                    .map_err(|source| Error::read(archive, source))?,
            ),

            Job::List | Job::Pour | Job::Test | Job::Edit(_) => None,
        };
        let ring = match asked.job {
            Job::Unpack { .. } | Job::Pour => Some(
                Ring::made()
                    .map_err(|source| not_started(vde_apart::Error::NotStarted { source }))?,
            ),

            Job::List | Job::Test | Job::Edit(_) => None,
        };
        let handed = ring.as_ref().map(Ring::file).or(goal.map(|(file, _)| file));
        let pours = if cfg!(test) {
            vde_apart::poured_shut_in
        } else {
            vde_apart::poured
        };

        let read = read
            .files()
            .map_err(|source| Error::read(archive, source))?;
        let poured = pours(&UNPACKS, &read, handed, &said).map_err(not_started)?;
        let goal = goal.map_or(Path::new(""), |(_, path)| path);

        let mut heard = Self::over(poured, archive, goal, watching);

        heard.ring = ring;
        heard.whole = whole;
        Ok(heard)
    }

    #[cfg(test)]
    pub(crate) fn lending(mut self, whole: Whole) -> Self {
        self.whole = Some(whole);
        self
    }

    pub(crate) fn over(
        poured: Poured,
        archive: &Path,
        goal: &Path,
        watching: &'a dyn Watching,
    ) -> Self {
        Self {
            poured,
            ring: None,
            whole: None,
            copied: Vec::new(),
            held: vec![0; 2 * READ_AHEAD],
            start: 0,
            end: 0,
            piece: Piece::None,
            archive: archive.to_path_buf(),
            goal: goal.to_path_buf(),
            watching,
        }
    }

    pub(crate) fn next(&mut self) -> Result<Told> {
        loop {
            if self.watching.is_stopped() {
                return Err(Error::Stopped);
            }

            if !matches!(self.piece, Piece::None) {
                return Err(self.garbled());
            }

            self.holds(4)?;

            let mut length = [0; 4];

            length.copy_from_slice(&self.held[self.start..self.start + 4]);

            let length = u32::from_le_bytes(length) as usize;

            if length > LARGEST_MESSAGE {
                return Err(self.garbled());
            }

            self.holds(4 + length)?;

            let message = &self.held[self.start + 4..self.start + 4 + length];
            let told: Told = postcard::from_bytes(message).map_err(|_| self.garbled())?;

            self.start += 4 + length;

            match told {
                Told::Expects(bytes) => self.watching.expect(bytes),
                Told::Advanced(bytes) => self.watching.advance(bytes),
                Told::Failed(fault) => return Err(fault.into_error(&self.archive, &self.goal)),
                told => return Ok(told),
            }
        }
    }

    pub(crate) fn place(&self, raw: &[u8]) -> Result<PathBuf> {
        match placed(raw, Splits::AtSlashes) {
            Ok(Some(place)) if place.as_os_str().as_bytes() == raw => Ok(place),
            _ => Err(Error::UnsafeName {
                path: self.archive.clone(),
                name: String::from_utf8_lossy(raw).into_owned(),
            }),
        }
    }

    pub(crate) fn ready(&mut self) -> Result<usize> {
        let fits = |length: u32| length > 0 && length as usize <= PIECE;

        loop {
            match self.piece {
                Piece::Inline(left) | Piece::Lent { left, .. } => return Ok(left),
                Piece::Within { left, .. } => return Ok(left.min(PIECE as u64) as usize),
                Piece::None => {}
            }

            match self.next()? {
                Told::Bytes(length) if fits(length) => {
                    self.piece = Piece::Inline(length as usize);
                }

                Told::Held(length) if fits(length) => {
                    let at = self
                        .ring
                        .as_ref()
                        .map(Ring::starts)
                        .ok_or_else(|| self.garbled())?;

                    self.piece = Piece::Lent {
                        at,
                        left: length as usize,
                    };
                }

                Told::Within { at, length } if length > 0 && self.has_within(at, length) => {
                    self.piece = Piece::Within { at, left: length };
                }

                Told::Ends => return Ok(0),
                _ => return Err(self.garbled()),
            }
        }
    }

    pub(crate) fn moves(
        &mut self,
        mut into: &File,
        most: usize,
    ) -> std::result::Result<(), Moving> {
        let mut left = most;

        while left > 0 {
            match self.piece {
                Piece::None => return Err(Moving::NotRead(self.garbled())),

                Piece::Inline(_) => {
                    if self.start == self.end {
                        self.fills().map_err(Moving::NotRead)?;
                    }

                    let held = (self.end - self.start).min(left);

                    into.write_all(&self.held[self.start..self.start + held])
                        .map_err(Moving::NotWritten)?;
                    self.start += held;
                    left -= held;
                    self.took(held).map_err(Moving::NotRead)?;
                }

                Piece::Within { at, .. } => {
                    let copied = self.copied(into, at, left)?;

                    left -= copied;
                    self.took(copied).map_err(Moving::NotRead)?;
                }

                Piece::Lent { at, .. } => {
                    let sent = self.sent(into, at, left)?;

                    left -= sent;
                    self.took(sent).map_err(Moving::NotRead)?;
                }
            }
        }

        Ok(())
    }

    pub(crate) fn reads(&mut self, into: &mut [u8]) -> Result<usize> {
        let most = self.ready()?.min(into.len());

        if most == 0 {
            return Ok(0);
        }

        let read = match self.piece {
            Piece::Lent { at, .. } => {
                let ring = self.ring.as_ref().ok_or_else(|| self.garbled())?;

                ring.copies(&mut into[..most], at)
                    .map_err(|_| self.garbled())?;
                most
            }

            Piece::Within { .. } => return Err(self.garbled()),

            Piece::Inline(_) | Piece::None => {
                if self.start == self.end {
                    self.fills()?;
                }

                let held = (self.end - self.start).min(most);

                into[..held].copy_from_slice(&self.held[self.start..self.start + held]);
                self.start += held;
                held
            }
        };

        self.took(read)?;
        Ok(read)
    }

    fn has_within(&self, at: u64, length: u64) -> bool {
        self.whole
            .as_ref()
            .zip(at.checked_add(length))
            .is_some_and(|(whole, past)| past <= whole.length())
    }

    fn sent(
        &self,
        mut into: &File,
        mut at: u64,
        most: usize,
    ) -> std::result::Result<usize, Moving> {
        let Some(ring) = &self.ring else {
            return Err(Moving::NotRead(self.garbled()));
        };
        let most = match self.piece {
            Piece::Lent { left, .. } => left.min(most),
            Piece::Inline(_) | Piece::Within { .. } | Piece::None => 0,
        };

        match ring.sends(into, &mut at, most) {
            Ok(0) => Err(Moving::NotRead(self.garbled())),
            Ok(sent) => Ok(sent),
            Err(Errno::INTR) => self.sent(into, at, most),

            Err(Errno::INVAL | Errno::NOSYS) => {
                let mut copied = vec![0; most];

                ring.copies(&mut copied, at)
                    .map_err(|_| Moving::NotRead(self.garbled()))?;
                into.write_all(&copied).map_err(Moving::NotWritten)?;
                Ok(most)
            }

            Err(errno) => Err(Moving::NotWritten(errno.into())),
        }
    }

    fn copied(
        &mut self,
        mut into: &File,
        at: u64,
        most: usize,
    ) -> std::result::Result<usize, Moving> {
        let Some(whole) = &self.whole else {
            return Err(Moving::NotRead(self.garbled()));
        };
        let most = most.min(PIECE);

        self.copied.resize(PIECE, 0);

        whole
            .read_exact_at(&mut self.copied[..most], at)
            .map_err(|source| {
                Moving::NotRead(match source.kind() {
                    io::ErrorKind::UnexpectedEof => Error::damaged(&self.archive, source),
                    _ => Error::read(&self.archive, source),
                })
            })?;
        into.write_all(&self.copied[..most])
            .map_err(Moving::NotWritten)?;
        Ok(most)
    }

    fn took(&mut self, taken: usize) -> Result<()> {
        match self.piece {
            Piece::None => {}

            Piece::Inline(left) => {
                self.piece = match left.saturating_sub(taken) {
                    0 => Piece::None,
                    left => Piece::Inline(left),
                };
            }

            Piece::Within { at, left } => {
                let taken = taken as u64;

                self.watching.advance(taken);
                self.piece = match left.saturating_sub(taken) {
                    0 => Piece::None,
                    left => Piece::Within {
                        at: at + taken,
                        left,
                    },
                };
            }

            Piece::Lent { at, left } if left > taken => {
                self.piece = Piece::Lent {
                    at: at + taken as u64,
                    left: left - taken,
                };
            }

            Piece::Lent { .. } => {
                self.piece = Piece::None;

                if let Some(ring) = &mut self.ring {
                    ring.turns();
                }

                let watching = self.watching;

                self.poured.feeds(&[1], &|| watching.is_stopped()).or_else(
                    |error| match error {
                        vde_apart::Error::Broke { .. } => Ok(()),
                        error => Err(self.told_of(error)),
                    },
                )?;
            }
        }

        Ok(())
    }

    pub(crate) fn feeds(&mut self, bytes: &[u8]) -> Result<()> {
        let watching = self.watching;

        match self.poured.feeds(bytes, &|| watching.is_stopped()) {
            Ok(()) => Ok(()),

            Err(error @ vde_apart::Error::Broke { .. }) => {
                let error = self.told_of(error);

                self.next().and(Err(error))
            }

            Err(error) => Err(self.told_of(error)),
        }
    }

    pub(crate) fn garbled(&self) -> Error {
        Error::ReaderGarbled {
            path: self.archive.clone(),
        }
    }

    fn holds(&mut self, wanted: usize) -> Result<()> {
        if self.start + wanted > self.held.len() {
            self.held.copy_within(self.start..self.end, 0);
            self.end -= self.start;
            self.start = 0;

            if wanted > self.held.len() {
                self.held.resize(wanted, 0);
            }
        }

        while self.end - self.start < wanted {
            self.fills()?;
        }

        Ok(())
    }

    fn fills(&mut self) -> Result<()> {
        if self.start == self.end {
            self.start = 0;
            self.end = 0;
        } else if self.end == self.held.len() {
            self.held.copy_within(self.start..self.end, 0);
            self.end -= self.start;
            self.start = 0;
        }

        let room = self.end..self.held.len().min(self.end + READ_AHEAD);
        let watching = self.watching;

        let read = self
            .poured
            .read(&mut self.held[room], &|| watching.is_stopped())
            .map_err(|error| self.told_of(error))?;

        if read == 0 {
            return Err(self.ended());
        }

        self.end += read;
        Ok(())
    }

    fn ended(&self) -> Error {
        self.told_of(vde_apart::Error::Broke {
            source: io::ErrorKind::UnexpectedEof.into(),
        })
    }

    fn told_of(&self, error: vde_apart::Error) -> Error {
        let path = self.archive.clone();

        match error {
            vde_apart::Error::CalledOff => Error::Stopped,
            vde_apart::Error::Silent => Error::ReaderSilent { path },
            source => Error::ReaderEnded { path, source },
        }
    }
}
