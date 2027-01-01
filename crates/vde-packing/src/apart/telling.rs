use std::{
    cell::{Cell, RefCell},
    ffi::OsStr,
    fs::File,
    io::{self, Read, Write},
    os::unix::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use super::{
    Told,
    ring::{Ring, SLOTS},
};
use crate::{
    error::{Error, Result},
    tar::{Sparse, Within},
    tree::{PIECE, Why},
    watching::Watching,
};

const HELD_BEFORE_IT_GOES: usize = 32 << 10;

struct Lent {
    ring: Ring,
    returned: File,
    free: usize,
}

pub(crate) struct Outlet {
    out: File,
    lent: RefCell<Option<Lent>>,
    held: RefCell<Vec<u8>>,
    advanced: Cell<u64>,
    sent: Cell<Instant>,
    is_gone: Cell<bool>,
}

pub(crate) struct Teller<'a> {
    outlet: &'a Outlet,
    piece: Vec<u8>,
}

impl Outlet {
    pub(crate) fn new(out: File) -> Self {
        Self {
            out,
            lent: RefCell::new(None),
            held: RefCell::new(Vec::with_capacity(2 * HELD_BEFORE_IT_GOES)),
            advanced: Cell::new(0),
            sent: Cell::new(Instant::now()),
            is_gone: Cell::new(false),
        }
    }

    pub(crate) fn with_a_ring(out: File, ring: Option<File>, returned: File) -> Self {
        let outlet = Self::new(out);

        *outlet.lent.borrow_mut() = ring.map(|file| Lent {
            ring: Ring::over(file),
            returned,
            free: SLOTS,
        });
        outlet
    }

    pub(crate) fn say(&self, told: &Told) {
        let is_too_much = {
            let mut held = self.held.borrow_mut();
            let advanced = self.advanced.take();

            if advanced > 0 {
                framed(&mut held, &Told::Advanced(advanced));
            }

            framed(&mut held, told);
            held.len() >= HELD_BEFORE_IT_GOES
        };

        if is_too_much {
            let _ = self.flush();
        }
    }

    pub(crate) fn flush(&self) -> io::Result<()> {
        let mut held = self.held.borrow_mut();

        let written = (&self.out).write_all(&held);

        held.clear();
        self.sent.set(Instant::now());

        if written.is_err() {
            self.is_gone.set(true);
        }

        written
    }

    pub(crate) fn piece(&self, bytes: &[u8]) -> Result<()> {
        let length = u32::try_from(bytes.len()).unwrap_or(u32::MAX);

        match self.lent.borrow_mut().as_mut() {
            Some(lent) if bytes.len() >= HELD_BEFORE_IT_GOES => {
                self.lend(lent, bytes).map_err(|_| Error::Stopped)?;
            }

            _ => {
                self.say(&Told::Bytes(length));
                self.held.borrow_mut().extend_from_slice(bytes);
            }
        }

        if self.is_gone.get() {
            return Err(Error::Stopped);
        }

        Ok(())
    }

    fn lend(&self, lent: &mut Lent, bytes: &[u8]) -> io::Result<()> {
        if lent.free == 0 {
            let mut returned = [0; SLOTS];

            self.flush()?;
            lent.free = (&lent.returned).read(&mut returned)?;

            if lent.free == 0 {
                return Err(io::ErrorKind::BrokenPipe.into());
            }
        }

        lent.ring.takes(bytes)?;
        lent.free -= 1;
        self.say(&Told::Held(u32::try_from(bytes.len()).unwrap_or(u32::MAX)));
        self.flush()
    }
}

impl Watching for Outlet {
    fn expect(&self, bytes: u64) {
        self.say(&Told::Expects(bytes));
    }

    fn advance(&self, bytes: u64) {
        self.advanced.set(self.advanced.get() + bytes);
    }

    fn at(&self, _: &OsStr) {}

    fn is_stopped(&self) -> bool {
        const HEARD_FROM_EVERY: Duration = Duration::from_millis(100);

        if self.sent.get().elapsed() >= HEARD_FROM_EVERY {
            self.say(&Told::Advanced(0));

            let _ = self.flush();
        }

        self.is_gone.get()
    }
}

impl<'a> Teller<'a> {
    pub(crate) fn new(outlet: &'a Outlet) -> Self {
        Self {
            outlet,
            piece: vec![0; PIECE],
        }
    }

    pub(crate) fn folder(&mut self, place: &Path, changed: Option<i64>) -> Result<()> {
        self.tell(Told::Folder {
            place: bytes_of(place),
            changed,
        })
    }

    pub(crate) fn file(
        &mut self,
        place: &Path,
        changed: Option<i64>,
        runs: bool,
        source: &mut dyn Read,
        read_failed: &dyn Fn(io::Error) -> Error,
    ) -> Result<()> {
        self.tell(Told::File {
            place: bytes_of(place),
            changed,
            runs,
        })?;
        self.pour(source, None, read_failed)?;
        self.tell(Told::Ends)
    }

    pub(crate) fn sparse_file(
        &mut self,
        place: &Path,
        changed: Option<i64>,
        runs: bool,
        sparse: &Sparse,
        source: &mut dyn Read,
        read_failed: &dyn Fn(io::Error) -> Error,
    ) -> Result<()> {
        let stored = sparse.extents.iter().map(|extent| extent.length).sum();

        self.tell(Told::Sparse {
            place: bytes_of(place),
            changed,
            runs,
            sparse: sparse.clone(),
        })?;
        self.pour(source, Some(stored), read_failed)?;
        self.tell(Told::Ends)
    }

    pub(crate) fn stored_file(
        &mut self,
        place: &Path,
        changed: Option<i64>,
        runs: bool,
        sparse: Option<Sparse>,
        Within { at, length }: Within,
    ) -> Result<()> {
        let place = bytes_of(place);

        self.tell(match sparse {
            Some(sparse) => Told::Sparse {
                place,
                changed,
                runs,
                sparse,
            },

            None => Told::File {
                place,
                changed,
                runs,
            },
        })?;
        self.tell(Told::Within { at, length })?;
        self.tell(Told::Ends)
    }

    pub(crate) fn link(
        &mut self,
        place: PathBuf,
        mut target: Vec<u8>,
        changed: Option<i64>,
    ) -> Result<()> {
        const LONGER_THAN_ANY_LINK: usize = 4096;

        target.truncate(LONGER_THAN_ANY_LINK);
        self.tell(Told::Link {
            place: place.into_os_string().into_vec(),
            target,
            changed,
        })
    }

    pub(crate) fn hard_link(&mut self, place: &Path, target: Option<&Path>) -> Result<()> {
        self.tell(Told::HardLink {
            place: bytes_of(place),
            target: target.map(bytes_of),
        })
    }

    pub(crate) fn leave_out(&mut self, place: &Path, why: Why) -> Result<()> {
        self.tell(Told::LeftOut {
            place: bytes_of(place),
            why,
        })
    }

    fn tell(&mut self, told: Told) -> Result<()> {
        self.outlet.say(&told);

        if self.outlet.is_stopped() {
            return Err(Error::Stopped);
        }

        Ok(())
    }

    fn pour(
        &mut self,
        source: &mut dyn Read,
        stored: Option<u64>,
        read_failed: &dyn Fn(io::Error) -> Error,
    ) -> Result<()> {
        let mut left = stored.unwrap_or(u64::MAX);

        loop {
            let wanted = usize::try_from(left).unwrap_or(usize::MAX).min(PIECE);
            let (filled, ended) = filled(source, &mut self.piece[..wanted]);

            if filled > 0 {
                self.outlet.piece(&self.piece[..filled])?;
                left -= filled as u64;
            }

            match ended {
                Some(Err(error)) => return Err(read_failed(error)),

                Some(Ok(())) if stored.is_some() && left > 0 => {
                    return Err(read_failed(io::ErrorKind::UnexpectedEof.into()));
                }

                Some(Ok(())) => return Ok(()),
                None if left == 0 => return Ok(()),
                None => {}
            }
        }
    }
}

pub(crate) fn framed(held: &mut Vec<u8>, told: &impl serde::Serialize) {
    let at = held.len();

    held.extend_from_slice(&[0; 4]);

    if let Ok(mut filled) = postcard::to_extend(told, std::mem::take(held)) {
        let length = u32::try_from(filled.len() - at - 4).unwrap_or(u32::MAX);

        filled[at..at + 4].copy_from_slice(&length.to_le_bytes());
        *held = filled;
    }
}

fn filled(source: &mut dyn Read, into: &mut [u8]) -> (usize, Option<io::Result<()>>) {
    let mut size = 0;

    while size < into.len() {
        match source.read(&mut into[size..]) {
            Ok(0) => return (size, Some(Ok(()))),
            Ok(read) => size += read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return (size, Some(Err(error))),
        }
    }

    (size, None)
}

fn bytes_of(place: &Path) -> Vec<u8> {
    place.as_os_str().as_bytes().to_vec()
}
