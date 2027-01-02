use std::{
    fs::File,
    os::{fd::OwnedFd, unix::fs::FileExt},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::Receiver,
    },
};

use parking_lot::{Condvar, Mutex};
use rustix::{
    fs::{FileType, Stat, fstat},
    io::Errno,
};

use crate::{
    bounds::MOST_IN_A_PIECE,
    clock::now_ns,
    cutting::Cuts,
    error::{Error, Result},
    keys::PieceKind,
    listing::{Node, Sort, Span},
    packer::Packer,
    source::{Extent, attributes_of, extents, is_the_same_state, node_of, opened_file},
    store::Store,
};

const READ_AT_ONCE: usize = 2 * MOST_IN_A_PIECE;

pub enum Read {
    Kept {
        node: Node,
        unread_attributes: Option<Errno>,
    },
    Missed {
        errno: Errno,
    },
    NoFile,
}

pub struct Job {
    above: Arc<OwnedFd>,
    name: Vec<u8>,
    promise: Promise,
}

#[derive(Clone)]
pub struct Waits(Arc<Shared>);

struct Promise(Arc<Shared>);

#[derive(Default)]
struct Shared {
    settled: Mutex<Option<Settled>>,
    is_settled: Condvar,
}

enum Settled {
    Read(Arc<Read>),
    Failed,
}

pub struct Files<'a, S: ?Sized> {
    packer: &'a Packer<'a, S>,
    cuts: u64,
    retries: usize,
    failure: Mutex<Option<Error>>,
    have_failed: AtomicBool,
}

enum Attempt {
    Steady(Read),
    Moving(Read),
}

impl Job {
    pub fn new(above: Arc<OwnedFd>, name: Vec<u8>) -> (Self, Waits) {
        let shared = Arc::<Shared>::default();
        let job = Self {
            above,
            name,
            promise: Promise(Arc::clone(&shared)),
        };

        (job, Waits(shared))
    }
}

impl Promise {
    fn settles(&self, how: Settled) {
        let mut settled = self.0.settled.lock();

        if settled.is_none() {
            *settled = Some(how);
            self.0.is_settled.notify_all();
        }
    }
}

impl Drop for Promise {
    fn drop(&mut self) {
        self.settles(Settled::Failed);
    }
}

impl Waits {
    pub fn settled(&self) -> Result<Arc<Read>> {
        let mut settled = self.0.settled.lock();

        loop {
            match &*settled {
                Some(Settled::Read(read)) => return Ok(Arc::clone(read)),

                Some(Settled::Failed) => return Err(Error::WorkerGone),

                None => self.0.is_settled.wait(&mut settled),
            }
        }
    }
}

pub fn reads_files<S: Store + ?Sized>(files: &Files<'_, S>, jobs: &Mutex<Receiver<Job>>) {
    let mut buffer = Vec::new();

    loop {
        let job = jobs.lock().recv();
        let Ok(job) = job else {
            return;
        };

        match files.read(&job.above, &job.name, &mut buffer) {
            Ok(read) => job.promise.settles(Settled::Read(Arc::new(read))),
            Err(error) => files.fails(error),
        }
    }
}

impl<'a, S: Store + ?Sized> Files<'a, S> {
    pub const fn new(packer: &'a Packer<'a, S>, cuts: u64, retries: usize) -> Self {
        Self {
            packer,
            cuts,
            retries,
            failure: Mutex::new(None),
            have_failed: AtomicBool::new(false),
        }
    }

    pub fn have_failed(&self) -> bool {
        self.have_failed.load(Ordering::Relaxed)
    }

    pub fn failure(&self) -> Option<Error> {
        self.failure.lock().take()
    }

    fn fails(&self, error: Error) {
        self.failure.lock().get_or_insert(error);
        self.have_failed.store(true, Ordering::Relaxed);
    }

    fn read(&self, above: &OwnedFd, name: &[u8], buffer: &mut Vec<u8>) -> Result<Read> {
        let mut tries = 0;

        loop {
            match self.attempt(above, name, buffer)? {
                Attempt::Steady(read) => return Ok(read),
                Attempt::Moving(read) if tries == self.retries => return Ok(read),
                Attempt::Moving(_) => tries += 1,
            }
        }
    }

    fn attempt(&self, above: &OwnedFd, name: &[u8], buffer: &mut Vec<u8>) -> Result<Attempt> {
        let missed = |errno| Ok(Attempt::Steady(Read::Missed { errno }));
        let read_at = now_ns();
        let (file, before) = match opened_file(above, name) {
            Ok(opened) => opened,
            Err(Errno::LOOP) => return Ok(Attempt::Steady(Read::NoFile)),
            Err(errno) => return missed(errno),
        };

        if FileType::from_raw_mode(before.st_mode) != FileType::RegularFile {
            return Ok(Attempt::Steady(Read::NoFile));
        }

        let (attributes, unread_attributes) = match attributes_of(&file) {
            Ok(attributes) => (attributes, None),
            Err(errno) => (Vec::new(), Some(errno)),
        };
        let spans = match self.spans(&file, &before, buffer)? {
            Ok(spans) => spans,
            Err(errno) => return missed(errno),
        };
        let after = match fstat(&file) {
            Ok(after) => after,
            Err(errno) => return missed(errno),
        };

        let size = spans.iter().map(Span::len).sum();
        let is_steady =
            is_the_same_state(&before, &after) && i64::try_from(size) == Ok(before.st_size);
        let sort = Sort::File {
            size,
            link: 0,
            spans,
        };
        let mut node = node_of(&after, name, sort, attributes);

        if !is_steady {
            node.flags |= Node::CHANGED_WHILE_READ;
        }

        if is_too_fresh_to_tell(&after, read_at) {
            node.flags |= Node::TOO_FRESH_TO_TELL;
        }

        let read = Read::Kept {
            node,
            unread_attributes,
        };

        Ok(if is_steady {
            Attempt::Steady(read)
        } else {
            Attempt::Moving(read)
        })
    }

    fn spans(
        &self,
        file: &File,
        stat: &Stat,
        buffer: &mut Vec<u8>,
    ) -> Result<std::result::Result<Vec<Span>, Errno>> {
        let size = u64::try_from(stat.st_size).unwrap_or(0);
        let errno = |error: &std::io::Error| Errno::from_io_error(error).unwrap_or(Errno::IO);

        let extents = match extents(file, size) {
            Ok(extents) => extents,
            Err(error) => return Ok(Err(errno(&error))),
        };
        let mut spans = Vec::new();

        for extent in extents {
            let (mut at, end) = match extent {
                Extent::Hole { len } => {
                    spans.push(Span::Hole { len });
                    continue;
                }

                Extent::Data { offset, len } => (offset, offset + len),
            };

            buffer.clear();

            loop {
                let wanted = (end - at).min((READ_AT_ONCE - buffer.len()) as u64) as usize;
                let held = buffer.len();

                buffer.resize(held + wanted, 0);

                let got = match read_fully(file, &mut buffer[held..], at) {
                    Ok(got) => got,
                    Err(error) => return Ok(Err(errno(&error))),
                };

                buffer.truncate(held + got);
                at += got as u64;

                let is_the_end = at == end || got < wanted;
                let mut begun = 0;

                for length in Cuts::OF_DATA.of(buffer, self.cuts, is_the_end) {
                    let plain = &buffer[begun..begun + length];

                    spans.push(Span::Piece(self.packer.keeps(PieceKind::Data, plain)?));
                    begun += length;
                }

                buffer.drain(..begun);

                if is_the_end {
                    break;
                }
            }
        }

        Ok(Ok(spans))
    }
}

pub fn is_too_fresh_to_tell(stat: &Stat, read_at: i64) -> bool {
    const A_SECOND: i64 = 1_000_000_000;
    const COARSEST_TICK: i64 = 2 * A_SECOND;

    stat.st_ctime
        .max(stat.st_mtime)
        .saturating_add(1)
        .saturating_mul(A_SECOND)
        >= read_at.saturating_sub(COARSEST_TICK)
}

fn read_fully(file: &File, into: &mut [u8], offset: u64) -> std::io::Result<usize> {
    let mut read = 0;

    while read < into.len() {
        match file.read_at(&mut into[read..], offset + read as u64) {
            Ok(0) => break,
            Ok(got) => read += got,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }

    Ok(read)
}
