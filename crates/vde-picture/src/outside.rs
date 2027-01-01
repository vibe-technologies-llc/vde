mod call;
mod colours;
mod playing;
mod room;
mod showing;
mod telling;

use std::{
    env,
    ffi::OsStr,
    fs::{self, File},
    io::{self, IoSlice, IoSliceMut, Read, Write},
    mem::MaybeUninit,
    os::{
        fd::{AsFd, BorrowedFd, OwnedFd},
        unix::{net::UnixStream, process::CommandExt},
    },
    path::Path,
    process::{Command, ExitCode, Stdio},
    sync::OnceLock,
    thread,
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    fs::{MemfdFlags, memfd_create},
    io::Errno,
    net::{
        RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, SendAncillaryBuffer,
        SendAncillaryMessage, SendFlags, recvmsg, sendmsg,
    },
    process::{
        Pid, PidfdFlags, Resource, Rlimit, Signal, nice, pidfd_open, pidfd_send_signal, setrlimit,
    },
};
use vde_apart::{is_of_the_system, may_only_reckon};
use vde_core::{Maps, Pixels, Rect, Size, Written, covering};

pub(crate) use crate::outside::telling::{cut, told, turned};
pub use crate::outside::{
    call::Call,
    playing::Playing,
    showing::{Seen, Wanted, read_outside, seen},
};
use crate::{
    cutting::Coding,
    error::{Error, Result},
    gain::Headroom,
    preview::{Small, first_in, preview_in},
    read::{Keeps, MOST_BYTES, decoded, opened, whole},
    round::in_a_circle,
    turn::Side,
};

const ASKED_TO_MAKE_SMALL: &str = "--makes-pictures-small";
const ASKED_TO_SHOW: &str = "--makes-pictures";
const ASKED_TO_PLAY: &str = "--plays-pictures";
const NAMED: &str = "vde-pictures";
const LARGEST_SIDE: u32 = 4096;
const PATIENCE: Duration = Duration::from_secs(20);
const MOST_FILES: usize = 3;

static OUTSIDE: OnceLock<Outside> = OnceLock::new();

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cut {
    Round,
    Square,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Purpose {
    MakingSmall,
    Showing,
    Playing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shape {
    Whole {
        is_far_away: bool,
    },
    Cut(Cut),
    First,
    Drawn,
    Looked {
        apart: i32,
        with_colours: bool,
        headroom: Headroom,
    },
    Read {
        with_colours: bool,
    },
    Told,
    Cropped {
        part: Rect,
        coding: Coding,
    },
    Turned(Side),
    Played {
        with_colours: bool,
    },
    Advanced,
    Frame,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Order {
    shape: Shape,
    side: u32,
    length: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Done {
    #[default]
    Failed,
    Made,
    Ended,
    CannotBeTurned,
    CannotBeCut,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Carries {
    #[default]
    EightBits,
    TenBits,
    HalfFloats,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Said {
    done: Done,
    is_moving: bool,
    is_only_looked_at: bool,
    carries: Carries,
    follows_the_light: bool,
    grid: Option<(Size, u16)>,
    size: Size,
    length: u64,
}

#[derive(Debug)]
struct Hand {
    talk: UnixStream,
    process: OwnedFd,
}

#[derive(Debug)]
struct Pool {
    at_rest: Mutex<Vec<Hand>>,
    most: usize,
}

struct Outside {
    program: Box<dyn Fn(Purpose) -> Command + Send + Sync>,
    maps: &'static dyn Maps,
    patience: Duration,
    small: Pool,
    shown: Pool,
}

impl Drop for Hand {
    fn drop(&mut self) {
        let _ = pidfd_send_signal(&self.process, Signal::KILL);
    }
}

impl Cut {
    fn made_of(self, pixels: &Pixels, side: u32) -> Pixels {
        let small = covering(pixels, square(side));

        match self {
            Self::Round => in_a_circle(small),
            Self::Square => small,
        }
    }
}

impl Purpose {
    const fn asked(self) -> &'static str {
        match self {
            Self::MakingSmall => ASKED_TO_MAKE_SMALL,
            Self::Showing => ASKED_TO_SHOW,
            Self::Playing => ASKED_TO_PLAY,
        }
    }

    fn of(said: &OsStr) -> Option<Self> {
        [Self::MakingSmall, Self::Showing, Self::Playing]
            .into_iter()
            .find(|purpose| said == OsStr::new(purpose.asked()))
    }

    const fn rests_for(self) -> Option<Timespec> {
        let seconds = match self {
            Self::MakingSmall => 10,
            Self::Showing => 60,
            Self::Playing => return None,
        };

        Some(Timespec {
            tv_sec: seconds,
            tv_nsec: 0,
        })
    }

    fn is_held_back(self) -> io::Result<()> {
        const BEHIND_WHAT_IS_SEEN: i32 = 5;
        const MEMORY: u64 = 2 << 30;
        const MEMORY_OF_WHAT_IS_SHOWN: u64 = 3 << 30;
        const SECONDS_IN_ALL: u64 = 120;
        const SECONDS_OF_A_MOVING_PICTURE: u64 = 3600;

        let (memory, seconds) = match self {
            Self::MakingSmall => (MEMORY, SECONDS_IN_ALL),
            Self::Showing => (MEMORY_OF_WHAT_IS_SHOWN, SECONDS_IN_ALL),
            Self::Playing => (MEMORY_OF_WHAT_IS_SHOWN, SECONDS_OF_A_MOVING_PICTURE),
        };

        if self == Self::MakingSmall {
            let _ = nice(BEHIND_WHAT_IS_SEEN);
        }

        for (resource, most) in [
            (Resource::As, memory),
            (Resource::Cpu, seconds),
            (Resource::Core, 0),
            (Resource::Fsize, 0),
        ] {
            setrlimit(
                resource,
                Rlimit {
                    current: Some(most),
                    maximum: Some(most),
                },
            )?;
        }

        Ok(())
    }
}

impl Order {
    const LENGTH: usize = 32;

    fn written(self) -> [u8; Self::LENGTH] {
        let mut numbers = [0_i32; 4];

        let (shape, detail) = match self.shape {
            Shape::Whole { is_far_away } => (0, u8::from(is_far_away)),
            Shape::Cut(cut) => (1, u8::from(cut == Cut::Square)),
            Shape::First => (2, 0),

            Shape::Looked {
                apart,
                with_colours,
                headroom,
            } => {
                numbers[0] = apart;
                numbers[1] = i32::from(headroom.hundredths());
                (3, u8::from(with_colours))
            }

            Shape::Read { with_colours } => (4, u8::from(with_colours)),
            Shape::Told => (5, 0),

            Shape::Cropped { part, coding } => {
                numbers = [
                    part.origin.x,
                    part.origin.y,
                    part.size.width,
                    part.size.height,
                ];
                (6, u8::from(coding == Coding::Anew))
            }

            Shape::Turned(side) => (7, u8::from(side == Side::Left)),
            Shape::Played { with_colours } => (8, u8::from(with_colours)),
            Shape::Advanced => (9, 0),
            Shape::Frame => (10, 0),
            Shape::Drawn => (11, 0),
        };
        let mut written = [0; Self::LENGTH];

        written[0] = shape;
        written[1] = detail;
        written[4..8].copy_from_slice(&self.side.to_ne_bytes());
        written[8..16].copy_from_slice(&self.length.to_ne_bytes());

        for (number, into) in numbers
            .into_iter()
            .zip(written[16..].as_chunks_mut::<4>().0)
        {
            *into = number.to_ne_bytes();
        }

        written
    }

    fn read(written: &[u8; Self::LENGTH]) -> Option<Self> {
        let number = |at: usize| i32::from_ne_bytes(written[at..].first_chunk().copied()?).into();
        let numbers: [Option<i32>; 4] = [16, 20, 24, 28].map(number);
        let [x, y, width, height] = numbers.map(Option::unwrap_or_default);
        let detail = written[1] == 1;

        let shape = match written[0] {
            0 => Shape::Whole {
                is_far_away: detail,
            },
            1 => Shape::Cut(if detail { Cut::Square } else { Cut::Round }),
            2 => Shape::First,
            3 => Shape::Looked {
                apart: x,
                with_colours: detail,
                headroom: Headroom::from_hundredths(u16::try_from(y).ok()?),
            },
            4 => Shape::Read {
                with_colours: detail,
            },
            5 => Shape::Told,
            6 => Shape::Cropped {
                part: Rect::new(x, y, width, height),
                coding: if detail {
                    Coding::Anew
                } else {
                    Coding::AsStored
                },
            },
            7 => Shape::Turned(if detail { Side::Left } else { Side::Right }),
            8 => Shape::Played {
                with_colours: detail,
            },
            9 => Shape::Advanced,
            10 => Shape::Frame,
            11 => Shape::Drawn,
            _ => return None,
        };

        Some(Self {
            shape,
            side: u32::from_ne_bytes(*written[4..].first_chunk()?),
            length: u64::from_ne_bytes(*written[8..].first_chunk()?),
        })
    }

    fn made_of(self, file: File, path: &Path) -> Result<Small> {
        match self.shape {
            Shape::Whole { is_far_away } => {
                preview_in(file, self.length, path, self.side, is_far_away)
            }

            Shape::Cut(cut) => {
                let bytes = whole(file, path, self.length, MOST_BYTES)?;

                let decoded = decoded(&bytes, self.side)?;

                Ok(Small {
                    whole: decoded.size,
                    pixels: cut.made_of(&decoded, self.side),
                })
            }

            Shape::First => first_in(file, path, self.side),
            Shape::Drawn => drawn_no_larger(file, path, self.length, self.side),
            _ => Err(Error::Unknown),
        }
    }

    fn could_have_made(self, size: Size) -> bool {
        let fits = |length: i32| (1..=self.side.cast_signed()).contains(&length);

        match self.shape {
            Shape::Whole { .. } | Shape::First | Shape::Drawn => {
                fits(size.width) && fits(size.height)
            }

            Shape::Cut(_) => size == square(self.side),
            _ => false,
        }
    }
}

impl Carries {
    const fn of(written: &Written) -> Self {
        match written {
            Written::InEightBits(_) => Self::EightBits,
            Written::InTenBits(_) => Self::TenBits,
            Written::InHalfFloats(_) => Self::HalfFloats,
        }
    }
}

impl Said {
    const LENGTH: usize = 32;

    fn made(size: Size) -> Self {
        Self {
            done: Done::Made,
            size,
            ..Self::default()
        }
    }

    fn of(done: Done) -> Self {
        Self {
            done,
            ..Self::default()
        }
    }

    fn written(self) -> [u8; Self::LENGTH] {
        let mut written = [0; Self::LENGTH];
        let (block, orientation) = self.grid.unwrap_or_default();

        written[0] = match self.done {
            Done::Failed => 0,
            Done::Made => 1,
            Done::Ended => 2,
            Done::CannotBeTurned => 3,
            Done::CannotBeCut => 4,
        };
        written[1] = u8::from(self.is_moving)
            | u8::from(self.is_only_looked_at) << 1
            | u8::from(self.follows_the_light) << 2
            | match self.carries {
                Carries::EightBits => 0,
                Carries::TenBits => 1,
                Carries::HalfFloats => 2,
            } << 3;
        written[2..4].copy_from_slice(&orientation.to_ne_bytes());

        for (number, into) in [self.size.width, self.size.height, block.width, block.height]
            .into_iter()
            .zip(written[4..20].as_chunks_mut::<4>().0)
        {
            *into = number.to_ne_bytes();
        }

        written[24..].copy_from_slice(&self.length.to_ne_bytes());
        written
    }

    fn read(written: &[u8; Self::LENGTH]) -> Option<Self> {
        let number = |at: usize| written[at..].first_chunk().copied().map(i32::from_ne_bytes);

        let done = match written[0] {
            0 => Done::Failed,
            1 => Done::Made,
            2 => Done::Ended,
            3 => Done::CannotBeTurned,
            4 => Done::CannotBeCut,
            _ => return None,
        };
        let orientation = u16::from_ne_bytes(*written[2..].first_chunk()?);
        let block = Size {
            width: number(12)?,
            height: number(16)?,
        };

        Some(Self {
            done,
            is_moving: written[1] & 1 != 0,
            is_only_looked_at: written[1] & 2 != 0,
            carries: match written[1] >> 3 {
                0 => Carries::EightBits,
                1 => Carries::TenBits,
                2 => Carries::HalfFloats,
                _ => return None,
            },
            follows_the_light: written[1] & 4 != 0,
            grid: (block != Size::default()).then_some((block, orientation)),
            size: Size {
                width: number(4)?,
                height: number(8)?,
            },
            length: u64::from_ne_bytes(*written[24..].first_chunk()?),
        })
    }
}

impl Hand {
    fn begins(mut program: Command) -> io::Result<Self> {
        let (talk, theirs) = UnixStream::pair()?;
        let mut child = program
            .env_clear()
            .current_dir("/")
            .stdin(OwnedFd::from(theirs))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;

        let process = pidfd_open(Pid::from_child(&child), PidfdFlags::empty());

        if process.is_err() {
            let _ = child.kill();
        }

        thread::spawn(move || child.wait());

        Ok(Self {
            talk,
            process: process?,
        })
    }

    fn is_there(&self) -> bool {
        let now = Timespec::default();

        matches!(
            poll(&mut [PollFd::new(&self.process, PollFlags::IN)], Some(&now)),
            Ok(0)
        )
    }
}

impl Pool {
    const fn of(most: usize) -> Self {
        Self {
            at_rest: Mutex::new(Vec::new()),
            most,
        }
    }

    fn one_at_rest(&self) -> Option<Hand> {
        let mut at_rest = self.at_rest.lock();

        at_rest.retain(Hand::is_there);
        at_rest.pop()
    }

    fn rests(&self, hand: Hand) {
        let mut at_rest = self.at_rest.lock();

        if at_rest.len() < self.most {
            at_rest.push(hand);
        }
    }
}

impl Outside {
    fn new(
        program: impl Fn(Purpose) -> Command + Send + Sync + 'static,
        maps: &'static dyn Maps,
        patience: Duration,
    ) -> Self {
        const MOST_SHOWING: usize = 2;

        Self {
            program: Box::new(program),
            maps,
            patience,
            small: Pool::of(usize::MAX),
            shown: Pool::of(MOST_SHOWING),
        }
    }

    fn begins(&self, purpose: Purpose) -> Result<Hand> {
        Hand::begins((self.program)(purpose)).map_err(|source| Error::NoHelper { source })
    }

    fn made_by<T>(
        &self,
        purpose: Purpose,
        path: &Path,
        call: &Call,
        asks: impl Fn(&UnixStream, Instant) -> Result<io::Result<T>>,
    ) -> Result<T> {
        let pool = if purpose == Purpose::MakingSmall {
            &self.small
        } else {
            &self.shown
        };
        let called_off = || Error::CalledOff {
            path: path.to_path_buf(),
        };
        let not_made = || Error::NotRead {
            path: path.to_path_buf(),
        };
        let mut at_rest = pool.one_at_rest();

        loop {
            let is_fresh = at_rest.is_none();
            let hand = match at_rest.take() {
                Some(hand) => hand,
                None => self.begins(purpose)?,
            };

            if !call.holds(&hand.process) {
                pool.rests(hand);
                return Err(called_off());
            }

            let made = asks(&hand.talk, Instant::now() + self.patience);

            if call.lets_go() {
                return Err(called_off());
            }

            let made = match made {
                Ok(made) => made,

                Err(error) => {
                    pool.rests(hand);
                    return Err(error);
                }
            };

            match made {
                Ok(made) => {
                    pool.rests(hand);
                    return Ok(made);
                }

                Err(error) if is_fresh || error.kind() == io::ErrorKind::TimedOut => {
                    return Err(not_made());
                }

                Err(_) => {}
            }
        }
    }

    fn made(&self, path: &Path, side: u32, shape: Shape, opened: Opener<'_>) -> Result<Small> {
        let made = self.made_by(
            Purpose::MakingSmall,
            path,
            &Call::default(),
            |talk, until| {
                let (file, length) = opened()?;
                let order = Order {
                    shape,
                    side,
                    length,
                };

                Ok(asked(talk, order, &file, until))
            },
        );

        match made {
            Ok(Some(small)) => Ok(small),

            Ok(None) | Err(Error::NotRead { .. }) => Err(Error::NotMadeSmall {
                path: path.to_path_buf(),
            }),

            Err(error) => Err(error),
        }
    }

    fn warms_up(&self) {
        if let Ok(hand) = self.begins(Purpose::Showing) {
            self.shown.rests(hand);
        }
    }
}

type Opener<'a> = &'a dyn Fn() -> Result<(File, u64)>;

pub fn makes_pictures(maps: &'static dyn Maps) -> Option<ExitCode> {
    let Some(purpose) = env::args_os().nth(1).and_then(|said| Purpose::of(&said)) else {
        OUTSIDE.get_or_init(|| Outside::new(this_program, maps, PATIENCE));
        return None;
    };

    Some(vde_core::outcome(
        "pictures made",
        made_until_left(purpose, maps),
    ))
}

pub fn makes_pictures_by(
    program: impl Fn() -> Command + Send + Sync + 'static,
    maps: &'static dyn Maps,
    patience: Duration,
) {
    OUTSIDE.get_or_init(|| Outside::new(move |_| program(), maps, patience));
}

pub fn warms_up() {
    if let Some(outside) = OUTSIDE.get() {
        outside.warms_up();
    }
}

pub fn made_until_left_by(maps: &'static dyn Maps) -> Result<()> {
    made_until_left(Purpose::Showing, maps)
}

fn made_until_left(purpose: Purpose, maps: &dyn Maps) -> Result<()> {
    let failed = |source| Error::NoHelper { source };
    let talk = io::stdin().as_fd().try_clone_to_owned().map_err(failed)?;

    let _ = fs::write("/proc/self/comm", NAMED);

    purpose.is_held_back().map_err(failed)?;
    may_only_reckon().map_err(|source| Error::NotBound {
        source: Box::new(source),
    })?;
    serve(&mut File::from(talk), purpose.rests_for().as_ref(), maps).map_err(failed)
}

fn serve(talk: &mut File, rests_for: Option<&Timespec>, maps: &dyn Maps) -> io::Result<()> {
    let mut played = playing::Played::default();

    loop {
        match poll(&mut [PollFd::new(&*talk, PollFlags::IN)], rests_for) {
            Ok(0) => return Ok(()),
            Ok(_) => {}
            Err(Errno::INTR) => continue,
            Err(errno) => return Err(errno.into()),
        }

        let Some((order, files)) = taken(talk)? else {
            return Ok(());
        };
        let mut files = files.into_iter();

        let mut next_file = || files.next().ok_or(io::ErrorKind::InvalidData);

        match order.shape {
            Shape::Whole { .. } | Shape::Cut(_) | Shape::First | Shape::Drawn => {
                match order.made_of(next_file()?, Path::new("")) {
                    Ok(made) => {
                        talk.write_all(&said_of(made.pixels.size, made.whole))?;
                        talk.write_all(&made.pixels.bytes)?;
                    }

                    Err(_) => talk.write_all(&said_of(Size::default(), Size::default()))?,
                }
            }

            Shape::Looked {
                apart,
                with_colours,
                headroom,
            } => {
                let (picture, kept) = (next_file()?, next_file()?);
                let looking = showing::Looking {
                    apart,
                    with_colours,
                    headroom,
                };

                showing::looked(talk, order, looking, picture, kept, files.next(), maps)?;
            }

            Shape::Read { with_colours } => {
                let (picture, room) = (next_file()?, next_file()?);

                showing::read(talk, order, with_colours, picture, room, maps)?;
            }

            Shape::Told => telling::tells(talk, next_file()?)?,

            Shape::Cropped { part, coding } => {
                telling::cuts(talk, next_file()?, order.length, part, coding)?;
            }

            Shape::Turned(side) => telling::turns(talk, next_file()?, order.length, side)?,

            Shape::Played { with_colours } => {
                let keeps = Keeps::colours_and_depth(with_colours);

                played.opens(talk, next_file()?, order.length, keeps)?;
            }

            Shape::Advanced => played.advances(talk)?,
            Shape::Frame => played.shows(talk, next_file()?, maps)?,
        }
    }
}

fn asked(
    talk: &UnixStream,
    order: Order,
    file: &File,
    until: Instant,
) -> io::Result<Option<Small>> {
    hand_over(talk, &order.written(), &[file.as_fd()])?;

    let mut told = [0; 16];

    hears(talk, &mut told, until)?;

    let [size, whole] = sizes_in(told);

    if size == Size::default() {
        return Ok(None);
    }

    if !order.could_have_made(size) || whole.width < 1 || whole.height < 1 {
        return Err(io::ErrorKind::InvalidData.into());
    }

    let mut bytes = vec![0; size.width as usize * size.height as usize * Pixels::BYTES_OF_ONE];

    hears(talk, &mut bytes, until)?;

    Ok(Some(Small {
        pixels: Pixels { size, bytes },
        whole,
    }))
}

fn hears(mut talk: &UnixStream, mut into: &mut [u8], until: Instant) -> io::Result<()> {
    while !into.is_empty() {
        let left = until.saturating_duration_since(Instant::now());

        if left.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }

        talk.set_read_timeout(Some(left))?;

        match talk.read(into) {
            Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(length) => into = &mut into[length..],
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
            Err(error) => return Err(error),
        }
    }

    Ok(())
}

fn hears_said(talk: &UnixStream, until: Instant) -> io::Result<Said> {
    let mut said = [0; Said::LENGTH];

    hears(talk, &mut said, until)?;
    Said::read(&said).ok_or_else(|| io::ErrorKind::InvalidData.into())
}

fn said_of(size: Size, whole: Size) -> [u8; 16] {
    let mut said = [0; 16];

    for (length, into) in [size.width, size.height, whole.width, whole.height]
        .into_iter()
        .zip(said.as_chunks_mut::<4>().0)
    {
        *into = length.to_ne_bytes();
    }

    said
}

fn sizes_in(said: [u8; 16]) -> [Size; 2] {
    let length = |place: usize| i32::from_ne_bytes(said.as_chunks::<4>().0[place]);

    [0, 2].map(|place| Size {
        width: length(place),
        height: length(place + 1),
    })
}

fn hand_over(talk: &UnixStream, order: &[u8], files: &[BorrowedFd<'_>]) -> io::Result<()> {
    let mut room = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(MOST_FILES))];

    let mut beside = SendAncillaryBuffer::new(&mut room);

    beside.push(SendAncillaryMessage::ScmRights(files));

    let sent = sendmsg(
        talk,
        &[IoSlice::new(order)],
        &mut beside,
        SendFlags::NOSIGNAL,
    )?;

    if sent == order.len() {
        Ok(())
    } else {
        Err(io::ErrorKind::WriteZero.into())
    }
}

fn taken(talk: &File) -> io::Result<Option<(Order, Vec<File>)>> {
    let mut written = [0; Order::LENGTH];
    let mut room = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(MOST_FILES))];

    let mut beside = RecvAncillaryBuffer::new(&mut room);

    let heard = recvmsg(
        talk,
        &mut [IoSliceMut::new(&mut written)],
        &mut beside,
        RecvFlags::CMSG_CLOEXEC,
    )?;
    let files = beside
        .drain()
        .filter_map(|message| match message {
            RecvAncillaryMessage::ScmRights(files) => Some(files.map(File::from)),
            _ => None,
        })
        .flatten()
        .collect();

    if heard.bytes == 0 {
        return Ok(None);
    }

    if heard.bytes != written.len() {
        return Err(io::ErrorKind::InvalidData.into());
    }

    Order::read(&written)
        .map(|order| Some((order, files)))
        .ok_or_else(|| io::ErrorKind::InvalidData.into())
}

pub fn icon(path: &Path, side: u32) -> Result<Pixels> {
    let side = side.clamp(1, LARGEST_SIDE);
    let (file, length) = opened(path)?;

    if is_of_the_system(&file) {
        drawn_no_larger(file, path, length, side).map(|small| small.pixels)
    } else {
        made(path, side, Shape::Drawn).map(|small| small.pixels)
    }
}

pub fn made_small_outside(path: &Path, side: u32, cut: Cut) -> Result<Pixels> {
    made(path, side, Shape::Cut(cut)).map(|small| small.pixels)
}

pub fn preview(path: &Path, side: u32, is_far_away: bool) -> Result<Pixels> {
    made(path, side, Shape::Whole { is_far_away }).map(|small| small.pixels)
}

pub fn first_preview(path: &Path, side: u32) -> Result<Pixels> {
    made(path, side, Shape::First).map(|small| small.pixels)
}

pub fn preview_of(bytes: &[u8], path: &Path, side: u32) -> Result<Pixels> {
    small_of(bytes, path, side).map(|small| small.pixels)
}

pub fn made_small(bytes: &[u8], side: u32) -> Result<Small> {
    small_of(bytes, Path::new(""), side)
}

fn small_of(bytes: &[u8], path: &Path, side: u32) -> Result<Small> {
    let not_kept = |source| Error::NoHelper { source };
    let held =
        memfd_create("a picture", MemfdFlags::CLOEXEC).map_err(|errno| not_kept(errno.into()))?;
    let mut held = File::from(held);

    held.write_all(bytes).map_err(not_kept)?;

    made_from(path, side, Shape::Whole { is_far_away: false }, &|| {
        let mut held = held.try_clone().map_err(not_kept)?;

        io::Seek::rewind(&mut held).map_err(not_kept)?;
        Ok((held, bytes.len() as u64))
    })
}

fn made(path: &Path, side: u32, shape: Shape) -> Result<Small> {
    made_from(path, side, shape, &|| opened(path))
}

fn made_from(path: &Path, side: u32, shape: Shape, opened: Opener<'_>) -> Result<Small> {
    let side = side.clamp(1, LARGEST_SIDE);

    match OUTSIDE.get() {
        Some(outside) => outside.made(path, side, shape, opened),

        None => {
            let (file, length) = opened()?;
            let order = Order {
                shape,
                side,
                length,
            };

            order.made_of(file, path)
        }
    }
}

fn drawn_no_larger(file: File, path: &Path, length: u64, side: u32) -> Result<Small> {
    let bytes = whole(file, path, length, MOST_BYTES)?;

    let drawn = decoded(&bytes, side)?;

    let whole = drawn.size;
    let longest = whole.width.max(whole.height);
    let most = side.cast_signed();

    if longest <= most {
        return Ok(Small {
            pixels: drawn,
            whole,
        });
    }

    let narrowed = |length: i32| {
        let length = i64::from(length) * i64::from(most) / i64::from(longest);

        i32::try_from(length.max(1)).unwrap_or(most)
    };
    let to = Size {
        width: narrowed(whole.width),
        height: narrowed(whole.height),
    };

    Ok(Small {
        pixels: vde_core::scaled(&drawn, to),
        whole,
    })
}

fn this_program(purpose: Purpose) -> Command {
    let mut program = Command::new("/proc/self/exe");

    program.arg0(NAMED).arg(purpose.asked());
    program
}

fn square(side: u32) -> Size {
    let across = side.min(LARGEST_SIDE).cast_signed();

    Size {
        width: across,
        height: across,
    }
}

#[cfg(test)]
mod tests {
    use std::{
        collections::HashSet,
        env,
        fs::{self, File},
        io::{self, Seek, SeekFrom, Write},
        net::Shutdown,
        ops::{Deref, DerefMut},
        os::unix::{fs::FileExt, net::UnixStream},
        path::{Path, PathBuf},
        process::{self, Command},
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
        thread,
        time::{Duration, Instant},
    };

    use vde_apart::may_only_reckon;
    use vde_color::{Chromaticity, Colours, Described, Primaries, RollOff, Signal, Transfer};
    use vde_core::{Deep, Lit, Maps, Picture, Pixels, Rect, Size, Written};

    use super::{
        Call, Cut, Order, Outside, Purpose, Seen, Shape, Small, Wanted, asked, colours, icon,
        opened, serve,
    };
    use crate::{
        colour::tests::{
            a_curve_with_a_knee, gamma_curve, grey_profile, p3_profile_that_says_what_it_is,
            p3_profile_with_the_curve, table_curve,
        },
        cutting::Coding,
        error::Error,
        gain::Headroom,
        made::{
            DeepFrame, GifFrame, coloured, extended_header, gif_of, lossless_chunk, moving_png,
            painted as painted_jpeg, png_header, png_of, profile_segments, sixteen_bit_png,
            small_png, webp_of, with_a_map, xmp_segment, zlib,
        },
        moving::Moving,
        raw::tests::a_raw_file,
        read::Keeps,
        turn::Side,
        written::{Format, write_a_png},
    };

    const PATIENCE: Duration = Duration::from_secs(20);

    struct Copied;

    struct WrittenBack {
        file: File,
        bytes: Vec<u8>,
    }

    impl Deref for WrittenBack {
        type Target = [u8];

        fn deref(&self) -> &[u8] {
            &self.bytes
        }
    }

    impl DerefMut for WrittenBack {
        fn deref_mut(&mut self) -> &mut [u8] {
            &mut self.bytes
        }
    }

    impl Drop for WrittenBack {
        fn drop(&mut self) {
            self.file.seek(SeekFrom::Start(0)).unwrap();
            self.file.write_all(&self.bytes).unwrap();
        }
    }

    impl Maps for Copied {
        fn lent(
            &self,
            file: &File,
            length: usize,
        ) -> io::Result<Arc<dyn AsRef<[u8]> + Send + Sync>> {
            let mut bytes = vec![0; length];

            file.read_exact_at(&mut bytes, 0)?;
            Ok(Arc::new(bytes))
        }

        fn filled(
            &self,
            file: File,
            length: usize,
        ) -> io::Result<Box<dyn DerefMut<Target = [u8]>>> {
            Ok(Box::new(WrittenBack {
                file,
                bytes: vec![0; length],
            }))
        }
    }

    fn folder(name: &str) -> PathBuf {
        let folder = env::temp_dir().join(format!("vde-picture-outside-{name}-{}", process::id()));

        fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn red() -> Pixels {
        painted(40, 20)
    }

    fn large() -> Pixels {
        painted(2400, 1600)
    }

    fn painted(width: i32, height: i32) -> Pixels {
        Pixels {
            size: Size { width, height },
            bytes: [0, 0, 255, 255].repeat((width * height) as usize),
        }
    }

    fn order(shape: Shape, side: u32, length: u64) -> Order {
        Order {
            shape,
            side,
            length,
        }
    }

    fn told_by(told: &'static [u8], order: Order) -> io::Result<Option<Small>> {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let file = File::open("/dev/null").unwrap();

        let held = thread::spawn(move || {
            (&theirs).write_all(told).unwrap();
            theirs.shutdown(Shutdown::Write).unwrap();
            theirs
        });

        let answered = asked(&ours, order, &file, Instant::now() + PATIENCE);

        drop(held.join().unwrap());
        answered
    }

    fn served() -> (UnixStream, thread::JoinHandle<()>) {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let held = thread::spawn(move || {
            let mut talk = File::from(std::os::fd::OwnedFd::from(theirs));

            may_only_reckon().unwrap();
            serve(&mut talk, None, &Copied).unwrap();
        });

        (ours, held)
    }

    fn helper(named: &str) -> Command {
        let mut program = Command::new("/proc/self/exe");

        program.args(["--ignored", "--exact", &format!("outside::tests::{named}")]);
        program
    }

    fn outside(program: impl Fn(Purpose) -> Command + Send + Sync + 'static) -> &'static Outside {
        Box::leak(Box::new(Outside::new(program, &Copied, PATIENCE)))
    }

    fn well_behaved() -> Command {
        helper("pictures_are_made_here_for_the_tests_above")
    }

    #[test]
    fn a_gain_map_is_worked_in_by_the_one_that_decodes_and_only_for_a_screen_with_light_past_white()
    {
        let folder = folder("gain-map");
        let path = folder.join("phone.jpg");
        let base = painted_jpeg(16, 8, &[], |_, _| 255);
        let map = painted_jpeg(
            8,
            8,
            &[xmp_segment(
                "hdrgm:Version=\"1.0\" hdrgm:GainMapMax=\"2\" hdrgm:HDRCapacityMax=\"2\"/>",
            )],
            |_, _| 255,
        );
        let (talk, held) = served();
        let outside = outside(|_| well_behaved());

        fs::write(&path, with_a_map(&base, &[], &map)).unwrap();

        let looked = |headroom, with_colours| {
            let wanted = Wanted {
                side: 64,
                apart: 4096,
                with_the_large: false,
                with_colours,
                headroom,
            };
            let (file, length) = opened(&path).unwrap();
            let shape = Shape::Looked {
                apart: wanted.apart,
                with_colours,
                headroom,
            };

            outside
                .asked_to_look(
                    &talk,
                    order(shape, wanted.side, length),
                    &file,
                    wanted,
                    Instant::now() + PATIENCE,
                )
                .unwrap()
                .unwrap()
        };
        let plain = looked(Headroom::NONE, true);
        let raised = looked(Headroom::of(4.0), true);
        let in_srgb = looked(Headroom::of(4.0), false);

        assert!(plain.follows_the_light && raised.follows_the_light);
        assert!(!in_srgb.follows_the_light);
        assert!(!plain.kept[0].is_deep() && !in_srgb.kept[0].is_deep());
        assert_eq!(plain.kept[0].bytes, in_srgb.kept[0].bytes);
        assert_eq!(plain.kept[0].bytes[..4], [255; 4]);
        assert!(raised.kept[0].is_deep());

        drop(talk);
        held.join().unwrap();
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_picture_is_cut_to_a_square_or_a_circle() {
        let square = Cut::Square.made_of(&red(), 8);
        let round = Cut::Round.made_of(&red(), 8);

        assert_eq!(square.bytes, [0, 0, 255, 255].repeat(8 * 8));
        assert_eq!(round.bytes[..4], [0, 0, 0, 0]);
        assert_eq!(round.bytes[4 * (8 * 4 + 4)..][..4], [0, 0, 255, 255]);
    }

    #[test]
    fn an_order_is_read_as_it_was_written() {
        for shape in [
            Shape::Whole { is_far_away: false },
            Shape::Whole { is_far_away: true },
            Shape::Cut(Cut::Round),
            Shape::Cut(Cut::Square),
            Shape::First,
            Shape::Looked {
                apart: 4096,
                with_colours: true,
                headroom: Headroom::NONE,
            },
            Shape::Read { with_colours: true },
            Shape::Told,
            Shape::Cropped {
                part: Rect::new(1, 2, 3, 4),
                coding: Coding::AsStored,
            },
            Shape::Cropped {
                part: Rect::new(-1, i32::MAX, 0, 9),
                coding: Coding::Anew,
            },
            Shape::Turned(Side::Left),
            Shape::Turned(Side::Right),
            Shape::Played {
                with_colours: false,
            },
            Shape::Played { with_colours: true },
            Shape::Advanced,
            Shape::Frame,
        ] {
            let order = order(shape, 0x0102_0304, 0x0102_0304_0506_0708);

            assert_eq!(Order::read(&order.written()), Some(order));
        }

        assert_eq!(Order::read(&[99; Order::LENGTH]), None);
    }

    #[test]
    fn every_kind_of_picture_is_decoded_by_who_may_open_nothing() {
        const SVG: &str = "<svg xmlns='http://www.w3.org/2000/svg' width='40' height='20'><rect width='40' height='20' fill='red'/></svg>";

        let folder = folder("kinds");
        let pictures = [
            ("png", Some(Format::Png)),
            ("jpeg", Some(Format::Jpeg)),
            ("webp", Some(Format::WebP)),
            ("svg", None),
        ]
        .map(|(name, format)| {
            let path = folder.join(name);

            match format {
                Some(format) => fs::write(&path, format.encoded(&large()).unwrap()).unwrap(),
                None => fs::write(&path, SVG).unwrap(),
            }

            path
        });
        let (ours, theirs) = UnixStream::pair().unwrap();
        let secret = folder.join("svg");

        let held = thread::spawn(move || {
            let mut talk = File::from(std::os::fd::OwnedFd::from(theirs));

            may_only_reckon().unwrap();

            let is_shut_out = File::open(secret).is_err()
                && Command::new("/bin/true").spawn().is_err()
                && std::net::TcpStream::connect("127.0.0.1:1")
                    .is_err_and(|error| error.kind() == io::ErrorKind::PermissionDenied);

            serve(&mut talk, None, &Copied).unwrap();
            is_shut_out
        });

        for path in &pictures {
            let (file, length) = opened(path).unwrap();

            let made = asked(
                &ours,
                order(Shape::Whole { is_far_away: false }, 20, length),
                &file,
                Instant::now() + PATIENCE,
            )
            .unwrap()
            .unwrap_or_else(|| panic!("{}", path.display()));

            let whole = if *path == pictures[3] {
                (20, 10)
            } else {
                (2400, 1600)
            };

            assert_eq!(made.pixels.size.width, 20, "{}", path.display());
            assert_eq!((made.whole.width, made.whole.height), whole);
            assert!(
                made.pixels.bytes[2] > 240 && made.pixels.bytes[0] < 16,
                "{}",
                path.display()
            );
        }

        drop(ours);

        assert!(held.join().unwrap());

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_picture_looked_at_by_who_may_open_nothing_is_as_one_looked_at_here() {
        let folder = folder("looked");
        let [large, moving, raw, plain] =
            ["large", "moving", "raw", "plain"].map(|name| folder.join(name));

        fs::write(&large, Format::Jpeg.encoded(&painted(1300, 900)).unwrap()).unwrap();
        fs::write(&moving, a_moving_picture(2)).unwrap();
        fs::write(&raw, a_raw_file()).unwrap();
        fs::write(&plain, "no picture").unwrap();

        let (ours, held) = served();
        let outside = outside(|_| well_behaved());
        let wanted = |with_the_large| Wanted {
            side: 64,
            apart: 600,
            with_the_large,
            with_colours: false,
            headroom: Headroom::NONE,
        };

        let looked = |path: &Path, with_the_large| {
            let (file, length) = opened(path).unwrap();
            let order = order(
                Shape::Looked {
                    apart: 600,
                    with_colours: false,
                    headroom: Headroom::NONE,
                },
                64,
                length,
            );

            outside
                .asked_to_look(
                    &ours,
                    order,
                    &file,
                    wanted(with_the_large),
                    Instant::now() + PATIENCE,
                )
                .unwrap()
        };

        for (path, with_the_large) in [
            (&large, true),
            (&large, false),
            (&moving, true),
            (&raw, true),
        ] {
            let apart = looked(path, with_the_large).unwrap();
            let here = super::seen(path, wanted(with_the_large), &Call::default()).unwrap();
            let bytes = |levels: &[vde_core::Picture]| {
                levels
                    .iter()
                    .map(|level| (level.size, level.bytes.to_vec()))
                    .collect::<Vec<_>>()
            };

            assert_eq!(apart.size, here.size);
            assert_eq!(bytes(&apart.large), bytes(&here.large));
            assert_eq!(bytes(&apart.kept), bytes(&here.kept));
            assert_eq!(apart.grid, here.grid);
            assert_eq!(apart.is_moving, here.is_moving);
            assert_eq!(apart.is_only_looked_at, here.is_only_looked_at);
        }

        let small_levels = looked(&large, true).unwrap();

        assert_eq!(small_levels.large.len(), 2);
        assert_eq!(small_levels.kept[0].size.width, 325);
        assert!(looked(&large, false).unwrap().large.is_empty());
        assert!(looked(&moving, true).unwrap().is_moving);
        assert!(looked(&raw, true).unwrap().is_only_looked_at);
        assert!(looked(&plain, true).is_none());

        drop(ours);
        held.join().unwrap();
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn no_more_is_believed_than_was_asked_for() {
        const FOUR_BY_FOUR: [u8; 80] = {
            let mut told = [7; 80];
            let mut place = 0;

            while place < 16 {
                told[place] = 0;
                place += 1;
            }

            told[0] = 4;
            told[4] = 4;
            told[8] = 90;
            told[12] = 60;
            told
        };

        let square = |side| order(Shape::Cut(Cut::Square), side, 1);
        let whole = |side| order(Shape::Whole { is_far_away: false }, side, 1);

        let small = told_by(&FOUR_BY_FOUR, square(4)).unwrap().unwrap();

        assert_eq!(small.pixels.bytes, [7; 64]);
        assert_eq!((small.whole.width, small.whole.height), (90, 60));
        assert!(told_by(&FOUR_BY_FOUR, whole(9)).unwrap().is_some());
        assert!(told_by(&[0; 16], square(4)).unwrap().is_none());
        assert!(told_by(&FOUR_BY_FOUR, square(5)).is_err());
        assert!(told_by(&FOUR_BY_FOUR, whole(3)).is_err());
        assert!(told_by(&FOUR_BY_FOUR[..79], square(4)).is_err());
        assert!(told_by(&[0xff; 80], whole(4)).is_err());
    }

    #[test]
    fn an_icon_is_drawn_apart_or_here_alike_and_is_no_larger_than_it_was_asked() {
        const DRAWING: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="3" height="2">
            <rect width="3" height="2" fill="#ff0000"/></svg>"##;

        let folder = folder("icons");
        let (drawing, painted) = (folder.join("drawing.svg"), folder.join("painted.png"));
        let lying = folder.join("lying.png");

        fs::write(&drawing, DRAWING).unwrap();
        write_a_png(&large(), File::create(&painted).unwrap()).unwrap();
        fs::write(&lying, "no picture").unwrap();

        let outside = outside(|_| well_behaved());
        let apart = |path: &Path| outside.made(path, 30, Shape::Drawn, &|| opened(path));

        for (path, size) in [(&drawing, (30, 20)), (&painted, (30, 20))] {
            let made = apart(path).unwrap().pixels;
            let here = icon(path, 30).unwrap();

            assert_eq!((made.size.width, made.size.height), size);
            assert_eq!(made, here);
        }

        assert!(matches!(apart(&lying), Err(Error::NotMadeSmall { .. })));

        outside.small.at_rest.lock().clear();
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn one_process_makes_many_pictures_and_another_takes_the_place_of_one_that_ends() {
        let folder = folder("many");
        let (good, bad) = (folder.join("good"), folder.join("bad"));

        write_a_png(&large(), File::create(&good).unwrap()).unwrap();
        fs::write(&bad, "no picture").unwrap();

        let outside = outside(|_| well_behaved());
        let made = |path: &Path| outside.made(path, 8, Shape::Cut(Cut::Square), &|| opened(path));
        let at_rest = || {
            outside
                .small
                .at_rest
                .lock()
                .iter()
                .map(process_of)
                .collect::<Vec<_>>()
        };

        assert_eq!(made(&good).unwrap().pixels.size.width, 8);

        let first = at_rest();

        assert!(matches!(made(&bad), Err(Error::NotMadeSmall { .. })));
        assert_eq!(made(&good).unwrap().pixels.size.width, 8);
        assert_eq!(at_rest(), first);
        assert_eq!(first.len(), 1);

        let _ = rustix::process::pidfd_send_signal(
            &outside.small.at_rest.lock()[0].process,
            rustix::process::Signal::KILL,
        );

        assert_eq!(made(&good).unwrap().pixels.size.width, 8);
        assert_ne!(at_rest(), first);

        outside.small.at_rest.lock().clear();
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_picture_that_reaches_past_srgb_is_handed_over_as_written_with_its_colours_beside() {
        const P3_RED: [u8; 3] = [255, 0, 0];
        const WITHIN_SRGB: [u8; 3] = [200, 100, 50];
        const WITHIN_SRGB_BROUGHT_IN: [u8; 4] = [30, 93, 215, 255];

        let folder = folder("wider");
        let profile = p3_profile_that_says_what_it_is();
        let iccp = (*b"iCCP", [&b"p3\0\0"[..], &zlib(&profile)].concat());
        let wider_png = small_png(std::slice::from_ref(&iccp), P3_RED);
        let wider_jpeg = coloured(16, 8, &profile_segments(&profile, 2), [76, 85, 255]);
        let narrow_png = small_png(&[iccp], WITHIN_SRGB);
        let plain_png = small_png(&[], P3_RED);
        let webp = webp_of(&[
            extended_header(0x20, 2, 1),
            (*b"ICCP", profile.clone()),
            (
                *b"VP8L",
                lossless_chunk(2, 1, &[[255, 0, 0, 255]; 2].concat())[8..].to_vec(),
            ),
        ]);

        let outside = outside(|_| well_behaved());
        let looked = |bytes: &[u8], with_colours| {
            let path = folder.join("picture");
            let wanted = Wanted {
                side: 64,
                apart: 4096,
                with_the_large: false,
                with_colours,
                headroom: Headroom::NONE,
            };

            fs::write(&path, bytes).unwrap();

            let apart = outside.seen(&path, wanted, &Call::default()).unwrap();
            let here = super::seen(&path, wanted, &Call::default()).unwrap();
            let first = apart.kept[0].clone();

            assert_eq!(first.bytes, here.kept[0].bytes);
            assert_eq!(first.colours(), here.kept[0].colours());
            assert!(
                apart
                    .kept
                    .iter()
                    .all(|level| level.colours() == first.colours())
            );
            first
        };
        let read = |bytes: &[u8], with_colours| {
            let path = folder.join("picture");

            fs::write(&path, bytes).unwrap();

            let apart = outside
                .read(&path, 64, with_colours, &Call::default())
                .unwrap();
            let here = super::read_outside(&path, 64, with_colours).unwrap();

            assert_eq!(apart.bytes, here.bytes);
            assert_eq!(apart.colours(), here.colours());
            apart
        };

        for bytes in [&wider_png, &wider_jpeg, &webp] {
            let kept = looked(bytes, true);
            let brought_in = looked(bytes, false);

            for with_colours in [true, false] {
                let looked_at = looked(bytes, with_colours);
                let read_whole = read(bytes, with_colours);

                assert_eq!(read_whole.bytes, looked_at.bytes);
                assert_eq!(read_whole.colours(), looked_at.colours());
            }

            let colours = kept.colours().unwrap();
            let [blue, green, red, _] = *kept.bytes.first_chunk().unwrap();

            assert!(colours.are_plausible() && colours.primaries.reaches_past_srgb());
            assert!(
                red >= 253 && green <= 2 && blue <= 2,
                "{red} {green} {blue}"
            );
            assert_eq!(brought_in.colours(), None);
        }

        let narrow = looked(&narrow_png, true);
        let plain = looked(&plain_png, true);

        assert_eq!(narrow.colours(), None);
        assert_eq!(narrow.bytes[..4], WITHIN_SRGB_BROUGHT_IN);
        assert_eq!(plain.colours(), None);
        assert_eq!(plain.bytes[..4], [0, 0, 255, 255]);

        fs::remove_dir_all(folder).unwrap();
    }

    const PQ: ([u8; 4], [u8; 4]) = (*b"cICP", [9, 16, 0, 1]);
    const PATCHES: [f64; 3] = [100.0, 203.0, 1000.0];

    fn in_pq(nits: f64) -> f64 {
        Transfer::Pq { white_nits: 203.0 }.encoded(nits / 203.0)
    }

    fn patches_in_pq() -> Vec<u8> {
        sixteen_bit_png((96, 32), &[(PQ.0, PQ.1.to_vec())], |x, _| {
            vec![(in_pq(PATCHES[(x / 32) as usize]) * 65_535.0).round() as u16; 3]
        })
    }

    fn seen_both_ways(folder: &Path, bytes: &[u8], with_colours: bool) -> Picture {
        let path = folder.join("picture");
        let wanted = Wanted {
            side: 64,
            apart: 4096,
            with_the_large: false,
            with_colours,
            headroom: Headroom::NONE,
        };

        fs::write(&path, bytes).unwrap();

        let apart = outside(|_| well_behaved())
            .seen(&path, wanted, &Call::default())
            .unwrap();
        let here = super::seen(&path, wanted, &Call::default()).unwrap();

        assert_eq!(apart.kept.len(), here.kept.len());

        for (apart, here) in apart.kept.iter().zip(&here.kept) {
            assert_eq!(apart.bytes, here.bytes);
            assert_eq!(apart.written(), here.written());
        }

        apart.kept[0].clone()
    }

    #[test]
    fn patches_in_pq_keep_their_light_and_are_rolled_off_for_who_wants_srgb() {
        const HALF_A_CODE: f64 = 0.5 / 1023.0 + 1e-9;

        let folder = folder("pq");
        let bytes = patches_in_pq();

        let deep = seen_both_ways(&folder, &bytes, true);
        let brought_in = seen_both_ways(&folder, &bytes, false);
        let path = folder.join("picture");
        let hung = super::read_outside(&path, 64, true).unwrap();
        let small = super::preview(&path, 64, false).unwrap();

        let described = deep.described().unwrap();
        let rolls = RollOff::between(described.most_light(), 1.0).unwrap();

        assert!(deep.is_deep() && deep.is_opaque());
        assert!((described.most_light() / (1000.0 / 203.0) - 1.0).abs() < 0.02);
        assert_eq!(
            (described.primaries, described.signal),
            (Primaries::BT2020, Signal::Pq)
        );
        assert!(!brought_in.is_deep() && !hung.is_deep());
        assert_eq!(brought_in.colours(), None);
        assert_eq!(hung.bytes, brought_in.bytes);

        for (patch, nits) in PATCHES.into_iter().enumerate() {
            let at = (16 * 96 + 16 + 32 * patch) * 4;
            let codes = Deep::codes_of(*deep.bytes[at..].first_chunk().unwrap());
            let shade = Transfer::REFERENCE.encoded(rolls.rolled(nits / 203.0).min(1.0)) * 255.0;

            for code in codes {
                assert!((f64::from(code) / 1023.0 - in_pq(nits)).abs() <= HALF_A_CODE);
            }

            for channel in &brought_in.bytes[at..at + 3] {
                assert!(
                    (f64::from(*channel) - shade).abs() <= 2.0,
                    "{nits}: {channel} {shade}"
                );
            }
        }

        assert_eq!(small.size.width, 64);

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_gradient_of_sixteen_bits_keeps_more_levels_than_eight_bits_hold() {
        let folder = folder("gradient");
        let grey = sixteen_bit_png((2048, 2), &[], |x, _| vec![(x * 32) as u16]);
        let rgb = sixteen_bit_png((2048, 2), &[], |x, _| vec![(x * 32) as u16; 3]);

        for bytes in [grey, rgb] {
            let deep = seen_both_ways(&folder, &bytes, true);
            let levels: HashSet<u16> = deep
                .bytes
                .as_chunks()
                .0
                .iter()
                .map(|pixel| Deep::codes_of(*pixel)[1])
                .collect();

            assert_eq!(deep.described(), Some(Described::SRGB));
            assert!(levels.len() > 1000, "{}", levels.len());
        }

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_deep_picture_with_a_grey_profile_or_one_of_a_table_is_written_anew_in_ten_bits() {
        let folder = folder("bent");
        let profiled = |profile: Vec<u8>| {
            let packed = zlib(&profile);

            (*b"iCCP", [&b"bent\0\0"[..], &packed].concat())
        };
        let code = |light: f64| (Transfer::REFERENCE.encoded(light) * 1023.0).round() as u16;
        let grey = sixteen_bit_png(
            (3, 1),
            &[profiled(grey_profile(gamma_curve(1.8)))],
            |x, _| vec![x as u16 * 20_001],
        );
        let table = sixteen_bit_png(
            (3, 1),
            &[profiled(p3_profile_with_the_curve(table_curve(
                a_curve_with_a_knee,
            )))],
            |x, _| vec![x as u16 * 20_001; 3],
        );
        let sample = |at: u16| f64::from(at * 20_001) / 65_535.0;

        for (bytes, primaries, curve) in [
            (
                grey,
                Primaries::BT709,
                &(|signal: f64| signal.powf(1.8)) as &dyn Fn(f64) -> f64,
            ),
            (table, Primaries::DISPLAY_P3, &a_curve_with_a_knee),
        ] {
            let deep = seen_both_ways(&folder, &bytes, true);
            let colours = deep.written();

            let Written::InTenBits(Deep { colours, .. }) = colours else {
                panic!("not deep");
            };

            assert_eq!(colours.signal, Signal::REFERENCE);
            assert!(colours.primaries.are_near(&primaries));

            for (at, pixel) in deep.bytes.as_chunks().0.iter().enumerate() {
                let [red, green, blue] = Deep::codes_of(*pixel);
                let wanted = code(curve(sample(at as u16)));

                for seen in [red, green, blue] {
                    assert!(seen.abs_diff(wanted) <= 2, "{at}: {seen} {wanted}");
                }
            }
        }

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn what_holds_no_more_than_eight_bits_would_stays_in_eight_as_it_was() {
        let folder = folder("not-deep");
        let alike = |alpha: u16| {
            sixteen_bit_png((4, 2), &[], move |x, _| {
                let sample = (x as u16 * 60) * 257;

                vec![sample, sample, sample, alpha]
            })
        };

        for bytes in [alike(0xffff), alike(0x4000)] {
            let kept = seen_both_ways(&folder, &bytes, true);
            let usual = seen_both_ways(&folder, &bytes, false);

            assert!(!kept.is_deep());
            assert_eq!(kept.bytes, usual.bytes);
        }

        fs::remove_dir_all(folder).unwrap();
    }

    fn light_of_every_pixel(picture: &Picture) -> Vec<[f64; 4]> {
        picture
            .bytes
            .as_chunks()
            .0
            .iter()
            .map(|pixel| Lit::light_of(*pixel).map(f64::from))
            .collect()
    }

    fn lit(picture: &Picture) -> Lit {
        match picture.written() {
            Written::InHalfFloats(lit) => lit,
            written => panic!("{written:?} is not in half floats"),
        }
    }

    #[test]
    fn a_see_through_gradient_of_sixteen_bits_keeps_its_levels_and_is_light_times_its_alpha() {
        const WIDTH: u32 = 2048;
        const ALPHAS: [u16; 2] = [0x8000, 0x2001];

        let folder = folder("clear-gradient");
        let sample = |x: u32| (x * 32) as u16;
        let alpha = |y: u32| ALPHAS[y as usize];

        let grey = sixteen_bit_png((WIDTH, 2), &[], |x, y| vec![sample(x), alpha(y)]);
        let rgb = sixteen_bit_png((WIDTH, 2), &[], |x, y| {
            vec![sample(x), sample(x), sample(x), alpha(y)]
        });

        for bytes in [grey, rgb] {
            let shown = seen_both_ways(&folder, &bytes, true);
            let unasked = seen_both_ways(&folder, &bytes, false);
            let pixels = light_of_every_pixel(&shown);
            let levels: HashSet<u64> = pixels[..WIDTH as usize]
                .iter()
                .map(|[light, ..]| light.to_bits())
                .collect();

            assert!(levels.len() > 1000, "{}", levels.len());
            assert!(!shown.is_opaque());
            assert_eq!(
                lit(&shown),
                Lit {
                    primaries: Primaries::BT709,
                    most_light: 1.0
                }
            );
            assert_eq!(unasked.written(), Written::default());
            assert_eq!(unasked.bytes.len() * 2, shown.bytes.len());

            for (at, [red, green, blue, seen]) in pixels.into_iter().enumerate() {
                let (x, y) = (at as u32 % WIDTH, at as u32 / WIDTH);

                let share = f64::from(alpha(y)) / 65_535.0;
                let light =
                    Signal::REFERENCE.decoded([f64::from(sample(x)) / 65_535.0; 3])[0] * share;

                assert!((seen - share).abs() < 1e-3);

                for channel in [red, green, blue] {
                    assert!(
                        (channel - light).abs() <= light * 1e-3 + 1e-7,
                        "{x} {y}: {channel} {light}"
                    );
                }
            }
        }

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_see_through_picture_in_pq_or_hlg_keeps_its_light_past_white() {
        let folder = folder("clear-past-white");

        for (signal, point) in [(Signal::Pq, 16), (Signal::Hlg, 18)] {
            let nits = signal.usual_nits();
            let light_of = |written: f64| {
                let sample = (written * 65_535.0).round() / 65_535.0;

                signal.decoded([sample; 3])[0] * nits.most / nits.white
            };
            let parts = [0.3, 0.6, 0.9, 1.0];
            let bytes = sixteen_bit_png((4, 1), &[(*b"cICP", vec![9, point, 0, 1])], |x, _| {
                let sample = (parts[x as usize] * 65_535.0_f64).round() as u16;

                vec![sample, sample, sample, if x == 3 { 0 } else { 0x8000 }]
            });

            let shown = seen_both_ways(&folder, &bytes, true);
            let brought_in = seen_both_ways(&folder, &bytes, false);
            let told = lit(&shown);
            let pixels = light_of_every_pixel(&shown);
            let most = light_of(0.9);

            assert_eq!(told.primaries, Primaries::BT2020);
            assert!(most > 2.0);
            assert!(
                (told.most_light / most - 1.0).abs() < 0.03,
                "{told:?} {most}"
            );
            assert_eq!(pixels[3], [0.0; 4]);
            assert_eq!(brought_in.written(), Written::default());

            for (pixel, part) in pixels.iter().zip(&parts[..3]) {
                let light = light_of(*part) * f64::from(0x8000) / 65_535.0;

                for channel in &pixel[..3] {
                    assert!((channel / light - 1.0).abs() < 2e-3, "{pixel:?} {light}");
                }
            }
        }

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_large_see_through_picture_is_halved_in_light_in_both_rooms_and_turned_as_a_whole() {
        const WIDTH: u32 = 1200;

        let folder = folder("clear-and-large");
        let path = folder.join("picture");
        let wanted = Wanted {
            side: 64,
            apart: 512,
            with_the_large: true,
            with_colours: true,
            headroom: Headroom::NONE,
        };

        fs::write(
            &path,
            sixteen_bit_png((WIDTH, 2), &[], |x, _| {
                if x % 2 == 0 {
                    vec![0xffff, 0xffff]
                } else {
                    vec![x as u16, 0]
                }
            }),
        )
        .unwrap();

        let apart = outside(|_| well_behaved())
            .seen(&path, wanted, &Call::default())
            .unwrap();
        let here = super::seen(&path, wanted, &Call::default()).unwrap();
        let sides = |levels: &[Picture]| levels.iter().map(|it| it.size.width).collect::<Vec<_>>();

        assert_eq!(sides(&apart.large), [1200, 600]);
        assert_eq!(sides(&apart.kept), [300, 150]);

        for (apart, here) in apart
            .large
            .iter()
            .chain(&apart.kept)
            .zip(here.large.iter().chain(&here.kept))
        {
            assert_eq!(apart.bytes, here.bytes);
            assert_eq!(apart.written(), here.written());
        }

        for level in apart.large[1..].iter().chain(&apart.kept) {
            assert!(
                light_of_every_pixel(level)
                    .iter()
                    .all(|pixel| *pixel == [0.5; 4])
            );
        }

        let turned = Side::Right.turned(&apart.large[0]);
        let (before, after) = (
            light_of_every_pixel(&apart.large[0]),
            light_of_every_pixel(&turned),
        );

        assert_eq!((turned.size.width, turned.size.height), (2, 1200));
        assert_eq!(turned.written(), apart.large[0].written());

        for (x, pixel) in before[..WIDTH as usize].iter().enumerate() {
            assert_eq!(after[2 * x], *pixel);
        }

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    #[ignore = "it writes and reads a picture of 67 million pixels"]
    fn a_see_through_picture_too_large_for_half_floats_is_shown_in_eight_bits() {
        const SIDE: u32 = 8200;

        let folder = folder("vast-and-clear");
        let path = folder.join("picture");
        let row: Vec<u8> = (0..SIDE)
            .flat_map(|x| [x as u16, 0x8000])
            .flat_map(u16::to_be_bytes)
            .collect();
        let wanted = Wanted {
            side: 64,
            apart: 4096,
            with_the_large: false,
            with_colours: true,
            headroom: Headroom::NONE,
        };

        let mut encoder = png::Encoder::new(File::create(&path).unwrap(), SIDE, SIDE);

        encoder.set_color(png::ColorType::GrayscaleAlpha);
        encoder.set_depth(png::BitDepth::Sixteen);
        encoder.set_compression(png::Compression::Fast);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&row.repeat(SIDE as usize))
            .unwrap();

        let seen = super::seen(&path, wanted, &Call::default()).unwrap();

        assert!(seen.kept.iter().all(|level| !level.is_deep()));

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_picture_in_pq_of_eight_bits_and_one_that_was_turned_are_deep_as_well() {
        let folder = folder("deep-too");
        let turned = [
            &b"II*\0\x08\0\0\0\x01\0"[..],
            &[0x12, 0x01, 3, 0, 1, 0, 0, 0],
            &[6, 0],
            &[0; 6],
        ]
        .concat();
        let eight = small_png(&[(PQ.0, PQ.1.to_vec())], [128, 128, 128]);
        let upright = sixteen_bit_png(
            (3, 1),
            &[(PQ.0, PQ.1.to_vec()), (*b"eXIf", turned)],
            |x, _| vec![x as u16 * 20_001; 3],
        );

        let eight = seen_both_ways(&folder, &eight, true);
        let upright = seen_both_ways(&folder, &upright, true);
        let code = |at: usize| Deep::codes_of(upright.bytes.as_chunks().0[at])[0];

        assert_eq!(Deep::codes_of(eight.bytes.as_chunks().0[0]), [514; 3]);
        assert!(upright.is_deep());
        assert_eq!((upright.size.width, upright.size.height), (1, 3));
        assert_eq!([code(0), code(1), code(2)], [0, 312, 624]);

        fs::remove_dir_all(folder).unwrap();
    }

    const LOOKED_AT_DEEP: Wanted = Wanted {
        side: 64,
        apart: 4096,
        with_the_large: true,
        with_colours: true,
        headroom: Headroom::NONE,
    };

    fn goes_through_every_cut_and_spoilt(whole: &[u8], reads: impl Fn(&[u8])) {
        for length in 0..whole.len() {
            reads(&whole[..length]);
        }

        for place in 0..whole.len() {
            let mut spoilt = whole.to_vec();

            spoilt[place] ^= 0xff;
            reads(&spoilt);
        }
    }

    fn looks_at_every_cut_and_spoilt(name: &str, whole: &[u8]) {
        let folder = folder(name);
        let path = folder.join("picture");

        goes_through_every_cut_and_spoilt(whole, |bytes| {
            fs::write(&path, bytes).unwrap();

            let _ = super::seen(&path, LOOKED_AT_DEEP, &Call::default());
        });

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_deep_picture_too_large_cut_off_or_spoilt_is_refused_without_a_fault() {
        let whole = sixteen_bit_png((5, 3), &[(PQ.0, PQ.1.to_vec())], |x, y| {
            vec![(x * 9001) as u16, (y * 20_003) as u16, 777]
        });
        let folder = folder("vast-deep");
        let path = folder.join("picture");

        for (width, height) in [(40_000, 1), (1, 40_000), (30_000, 30_000), (0, 4)] {
            let vast = png_of(&[
                png_header(width, height, 16, 6),
                (*b"IDAT", zlib(&[0; 64])),
                (*b"IEND", Vec::new()),
            ]);
            let outside = outside(|_| well_behaved());

            fs::write(&path, vast).unwrap();

            assert!(super::seen(&path, LOOKED_AT_DEEP, &Call::default()).is_err());
            assert!(
                outside
                    .seen(&path, LOOKED_AT_DEEP, &Call::default())
                    .is_err()
            );
        }

        fs::remove_dir_all(folder).unwrap();
        looks_at_every_cut_and_spoilt("hostile-deep", &whole);
    }

    #[test]
    fn a_deep_see_through_picture_cut_off_or_spoilt_is_read_without_a_fault() {
        let whole = sixteen_bit_png((5, 3), &[(PQ.0, PQ.1.to_vec())], |x, y| {
            vec![(x * 9001) as u16, (y * 20_003) as u16, 777, 0x8001]
        });

        looks_at_every_cut_and_spoilt("hostile-clear", &whole);
    }

    #[test]
    fn a_deep_moving_picture_cut_off_or_spoilt_is_played_without_a_fault() {
        let whole = a_deep_moving_picture(18);

        goes_through_every_cut_and_spoilt(&whole, |bytes| {
            let Ok(mut playing) = Moving::of(Arc::from(bytes), Keeps::ColoursAndDepth) else {
                return;
            };

            for _ in 0..4 {
                if !matches!(playing.next(), Ok(Some(_))) {
                    return;
                }
            }
        });
    }

    #[test]
    fn a_deep_answer_is_believed_only_where_it_was_asked_for_and_can_be() {
        let size = Size {
            width: 40,
            height: 20,
        };
        let deep = |most_light| {
            colours::all_of(&Written::InTenBits(Deep {
                colours: Colours {
                    primaries: Primaries::BT2020,
                    signal: Signal::Pq,
                },
                most_light,
            }))
        };
        let answered = |told, with_colours| {
            let said = super::Said {
                carries: super::Carries::TenBits,
                ..super::Said::made(size)
            };

            looked_at_by_who_answers(said, told, with_colours)
        };

        let believed = answered(deep(5.0), true).unwrap().unwrap();

        assert!(believed.kept[0].is_deep());

        for (told, with_colours) in [
            (deep(5.0), false),
            (deep(f64::NAN), true),
            (deep(5.0)[..40].to_vec(), true),
            (Vec::new(), true),
        ] {
            assert_eq!(
                answered(told, with_colours).unwrap_err().kind(),
                io::ErrorKind::InvalidData
            );
        }
    }

    #[test]
    fn half_floats_are_believed_only_where_they_were_asked_for_and_hold_light() {
        const SIZE: Size = Size {
            width: 40,
            height: 20,
        };
        const WHITE: [u16; 4] = [0x3c00; 4];
        const INFINITE: u16 = 0x7c00;
        const NO_NUMBER: u16 = 0x7e00;
        const LESS_THAN_0: u16 = 0xbc00;
        const MORE_THAN_1: u16 = 0x3c01;

        let light = |most_light| {
            colours::all_of(&Written::InHalfFloats(Lit {
                primaries: Primaries::BT2020,
                most_light,
            }))
        };
        let in_pq = colours::all_of(&Written::InTenBits(Deep {
            colours: Colours {
                primaries: Primaries::BT2020,
                signal: Signal::Pq,
            },
            most_light: 5.0,
        }));
        let answered = |size, told, with_colours, pixel: [u16; 4]| {
            let said = super::Said {
                carries: super::Carries::HalfFloats,
                ..super::Said::made(size)
            };
            let last = [
                vec![0; 799 * Lit::BYTES_OF_ONE],
                pixel.iter().flat_map(|half| half.to_ne_bytes()).collect(),
            ]
            .concat();

            looked_at_by_who_wrote(&last, said, told, with_colours)
        };

        let believed = answered(SIZE, light(5.0), true, WHITE).unwrap().unwrap();

        assert_eq!(lit(&believed.kept[0]).most_light, 5.0);
        assert_eq!(light_of_every_pixel(&believed.kept[0])[799], [1.0; 4]);

        for (told, with_colours, pixel) in [
            (light(5.0), false, WHITE),
            (light(f64::NAN), true, WHITE),
            (light(51.0), true, WHITE),
            (light(5.0)[..40].to_vec(), true, WHITE),
            (Vec::new(), true, WHITE),
            (in_pq, true, WHITE),
            (light(5.0), true, [INFINITE, 0, 0, WHITE[3]]),
            (light(5.0), true, [0, NO_NUMBER, 0, WHITE[3]]),
            (light(5.0), true, [0, 0, LESS_THAN_0, WHITE[3]]),
            (light(5.0), true, [0, 0, 0, MORE_THAN_1]),
        ] {
            assert_eq!(
                answered(SIZE, told, with_colours, pixel)
                    .unwrap_err()
                    .kind(),
                io::ErrorKind::InvalidData
            );
        }

        let too_large = Size {
            width: 8200,
            height: 8200,
        };

        assert_eq!(
            answered(too_large, light(5.0), true, WHITE)
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidData
        );
    }

    #[test]
    fn colours_no_picture_can_have_are_not_believed_of_who_read_it() {
        let size = Size {
            width: 40,
            height: 20,
        };
        let honest = Colours {
            primaries: Primaries::DISPLAY_P3,
            signal: Signal::Srgb,
        };
        let without_corners = Colours {
            primaries: Primaries {
                red: Chromaticity {
                    x: f64::NAN,
                    y: 0.0,
                },
                ..Primaries::DISPLAY_P3
            },
            ..honest
        };
        let too_bright = Colours {
            signal: Signal::Pq,
            ..honest
        };
        let falling = Colours {
            signal: Signal::Gamma(-1.0),
            ..honest
        };

        for (told, believed) in [
            (colours::written(&honest), Some(honest)),
            (colours::written(&without_corners), None),
            (colours::written(&too_bright), None),
            (colours::written(&falling), None),
            (vec![0xff; 65], None),
        ] {
            let answered = looked_at_by_who_says(size, told, true).unwrap();

            assert_eq!(answered.unwrap().kept[0].colours(), believed);
        }

        let unasked = looked_at_by_who_says(size, colours::written(&honest), false).unwrap();
        let too_long = looked_at_by_who_says(size, vec![0; 4096], true);

        assert_eq!(unasked.unwrap().kept[0].colours(), None);
        assert_eq!(too_long.unwrap_err().kind(), io::ErrorKind::InvalidData);
    }

    fn looked_at_by_who_says(
        size: Size,
        told: Vec<u8>,
        with_colours: bool,
    ) -> io::Result<Option<Seen>> {
        looked_at_by_who_answers(super::Said::made(size), told, with_colours)
    }

    fn looked_at_by_who_answers(
        said: super::Said,
        told: Vec<u8>,
        with_colours: bool,
    ) -> io::Result<Option<Seen>> {
        looked_at_by_who_wrote(&[0; 1 << 16], said, told, with_colours)
    }

    fn looked_at_by_who_wrote(
        pixels: &[u8],
        said: super::Said,
        told: Vec<u8>,
        with_colours: bool,
    ) -> io::Result<Option<Seen>> {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let file = File::open("/dev/null").unwrap();
        let answer = super::Said {
            length: told.len() as u64,
            ..said
        };
        let wanted = Wanted {
            side: 64,
            apart: 4096,
            with_the_large: false,
            with_colours,
            headroom: Headroom::NONE,
        };
        let order = order(
            Shape::Looked {
                apart: wanted.apart,
                with_colours,
                headroom: Headroom::NONE,
            },
            wanted.side,
            0,
        );
        let pixels = pixels.to_vec();

        let held = thread::spawn(move || {
            let mut talk = File::from(std::os::fd::OwnedFd::from(theirs));

            let (_, files) = super::taken(&talk).unwrap().unwrap();

            files[1].write_all_at(&pixels, 0).unwrap();

            let _ = talk.write_all(&[answer.written().to_vec(), told].concat());
        });
        let answered = outside(|_| well_behaved()).asked_to_look(
            &ours,
            order,
            &file,
            wanted,
            Instant::now() + PATIENCE,
        );

        held.join().unwrap();
        answered
    }

    #[test]
    fn one_that_crashes_hangs_or_lies_is_an_error_and_the_next_picture_is_read() {
        let folder = folder("badly");
        let (good, lie) = (folder.join("good"), folder.join("lie"));

        write_a_png(&red(), File::create(&good).unwrap()).unwrap();

        let said =
            |width: i32, height: i32| super::Said::made(Size { width, height }).written().to_vec();
        let wanted = Wanted {
            side: 64,
            apart: 4096,
            with_the_large: true,
            with_colours: false,
            headroom: Headroom::NONE,
        };

        let lies = [
            "exit 3".to_owned(),
            "kill -KILL $$".to_owned(),
            format!("cat {} >&0; exec sleep 30", lie.display()),
        ];
        let answers = [
            said(100_000, 100_000),
            said(-4, 4),
            said(30_000, 30_000),
            said(400, 300),
            b"short".to_vec(),
        ];

        let turns = lies
            .iter()
            .take(2)
            .map(|script| (script.clone(), Vec::new()))
            .chain(answers.into_iter().map(|answer| (lies[2].clone(), answer)))
            .chain([("exec sleep 30".to_owned(), Vec::new())]);

        for (script, answer) in turns {
            fs::write(&lie, &answer).unwrap();

            let started = AtomicUsize::new(0);
            let told = script.clone();

            let outside = Box::leak(Box::new(Outside::new(
                move |_| {
                    if started.fetch_add(1, Ordering::Relaxed) == 0 {
                        let mut program = Command::new("/bin/sh");

                        program.args(["-c", &told]);
                        program
                    } else {
                        well_behaved()
                    }
                },
                &Copied,
                Duration::from_secs(2),
            )));
            let call = Call::default();

            let failed = outside.seen(&good, wanted, &call);

            assert!(
                matches!(failed, Err(Error::NotRead { .. })),
                "{script} {answer:?} {failed:?}"
            );

            let next = outside.seen(&good, wanted, &call).unwrap();

            assert_eq!(next.kept[0].bytes[..4], [0, 0, 255, 255], "{script}");
        }

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn one_that_reaches_for_another_file_is_refused() {
        let folder = folder("reaching");
        let path = folder.join("picture");

        write_a_png(&red(), File::create(&path).unwrap()).unwrap();

        let outside = outside(|_| helper("another_file_is_reached_for_here"));

        let made = outside
            .made(&path, 1, Shape::Cut(Cut::Square), &|| opened(&path))
            .unwrap();

        assert_eq!(made.pixels.bytes, [0, 0, 255, 255]);

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_picture_that_is_no_longer_wanted_is_called_off_at_once() {
        let folder = folder("off");
        let path = folder.join("picture");

        write_a_png(&red(), File::create(&path).unwrap()).unwrap();

        let outside = outside(|_| {
            let mut program = Command::new("/bin/sh");

            program.args(["-c", "exec sleep 30"]);
            program
        });
        let call = Call::default();
        let other = call.clone();
        let wanted = Wanted {
            side: 64,
            apart: 4096,
            with_the_large: false,
            with_colours: false,
            headroom: Headroom::NONE,
        };

        let began = Instant::now();
        let off = thread::spawn(move || {
            thread::sleep(Duration::from_millis(200));
            other.off();
        });
        let failed = outside.seen(&path, wanted, &call);

        off.join().unwrap();

        assert!(matches!(failed, Err(Error::CalledOff { .. })), "{failed:?}");
        assert!(began.elapsed() < Duration::from_secs(10));
        assert!(matches!(
            outside.seen(&path, wanted, &call),
            Err(Error::CalledOff { .. })
        ));

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn what_a_camera_wrote_is_told_and_files_are_cut_and_turned_by_who_may_open_nothing() {
        let folder = folder("told");
        let (path, gif) = (folder.join("picture"), folder.join("gif"));

        fs::write(&path, Format::Png.encoded(&red()).unwrap()).unwrap();
        fs::write(&gif, a_moving_picture(2)).unwrap();

        let outside = outside(|_| well_behaved());
        let cut = |path: &Path| {
            let shape = Shape::Cropped {
                part: Rect::new(0, 0, 10, 8),
                coding: Coding::Anew,
            };

            outside.written_anew(path, shape, || opened(path))
        };

        assert_eq!(outside.told(&path).unwrap().size, Some((40, 20)));
        assert_eq!(
            crate::decoded(&cut(&path).unwrap(), 0).unwrap().size,
            Size {
                width: 10,
                height: 8
            }
        );
        assert!(matches!(cut(&gif), Err(Error::CannotBeCut { .. })));

        let turned = outside
            .written_anew(&path, Shape::Turned(Side::Right), || opened(&path))
            .unwrap();

        assert_eq!(
            crate::decoded(&turned, 0).unwrap().size,
            Size {
                width: 20,
                height: 40
            }
        );

        fs::write(&path, "<svg xmlns='http://www.w3.org/2000/svg'/>").unwrap();

        assert!(matches!(
            outside.written_anew(&path, Shape::Turned(Side::Right), || opened(&path)),
            Err(Error::CannotBeTurned { .. })
        ));

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_moving_picture_is_played_frame_by_frame_by_who_may_open_nothing() {
        let folder = folder("playing");
        let (moving, still) = (folder.join("moving"), folder.join("still"));

        fs::write(&moving, a_moving_picture(3)).unwrap();
        write_a_png(&red(), File::create(&still).unwrap()).unwrap();

        let outside = outside(|_| well_behaved());
        let call = Call::default();

        assert!(outside.plays(&still, true, &call).unwrap().is_none());

        let mut apart = outside.plays(&moving, true, &call).unwrap().unwrap();

        let mut shade = || {
            let lasts = apart.advance().unwrap().unwrap();
            let frame = apart.frame().unwrap();

            assert_eq!(lasts, Duration::from_millis(50));
            frame[0].bytes[..4].to_vec()
        };

        let seen: Vec<_> = (0..4).map(|_| shade()).collect();

        assert!(seen[0] != seen[1] && seen[1] != seen[2] && seen[2] != seen[0]);
        assert_eq!(seen[0], seen[3]);

        call.off();

        assert!(matches!(apart.advance(), Err(Error::CalledOff { .. })));

        fs::remove_dir_all(folder).unwrap();
    }

    fn a_deep_moving_picture(point: u8) -> Vec<u8> {
        let frame = |signal: u16, then, is_laid_over| DeepFrame {
            at: (0, 0),
            size: (3, 2),
            rgba: vec![[signal, signal, signal, 0xc000]; 6],
            then,
            is_laid_over,
        };

        moving_png(
            (3, 2),
            16,
            &[(*b"cICP", vec![9, point, 0, 1])],
            &[
                frame(0x8001, 0, false),
                frame(0xb003, 2, true),
                frame(0xf005, 1, true),
            ],
        )
    }

    #[test]
    fn a_moving_picture_in_pq_or_hlg_keeps_its_light_from_its_first_look_through_every_frame() {
        let folder = folder("playing-deep");
        let path = folder.join("moving");
        let outside = outside(|_| well_behaved());
        let call = Call::default();

        for point in [16, 18] {
            let bytes = a_deep_moving_picture(point);
            let first = seen_both_ways(&folder, &bytes, true);

            fs::write(&path, &bytes).unwrap();

            let mut here = Moving::of(Arc::from(bytes.as_slice()), Keeps::ColoursAndDepth).unwrap();
            let mut apart = outside.plays(&path, true, &call).unwrap().unwrap();
            let mut unasked = outside.plays(&path, false, &call).unwrap().unwrap();
            let mut in_eight_bits =
                Moving::of(Arc::from(bytes.as_slice()), Keeps::NothingOfItsOwn).unwrap();

            assert!(lit(&first).most_light > 2.0);

            for number in 0..6 {
                apart.advance().unwrap().unwrap();
                unasked.advance().unwrap().unwrap();

                let (shown, plain) = (&apart.frame().unwrap()[0], &unasked.frame().unwrap()[0]);

                assert_eq!(shown.written(), first.written());
                assert_eq!(shown.bytes[..], here.next().unwrap().unwrap().pixels.bytes);
                assert_eq!(plain.written(), Written::default());
                assert_eq!(
                    plain.bytes[..],
                    in_eight_bits.next().unwrap().unwrap().pixels.bytes
                );

                if number == 0 {
                    assert_eq!(shown.bytes, first.bytes);
                }
            }
        }

        fs::remove_dir_all(folder).unwrap();
    }

    fn a_moving_picture(frames: u8) -> Vec<u8> {
        let shades: Vec<[u8; 4]> = (0..frames).map(|frame| [frame; 4]).collect();
        let frames: Vec<GifFrame<'_>> = shades
            .iter()
            .map(|indices| GifFrame {
                at: (0, 0),
                size: (2, 2),
                indices,
                delay: 5,
                dispose: gif::DisposalMethod::Keep,
                is_interlaced: false,
            })
            .collect();

        gif_of((2, 2), gif::Repeat::Infinite, &frames)
    }

    fn process_of(hand: &super::Hand) -> String {
        use std::os::fd::AsRawFd;

        let about = format!("/proc/self/fdinfo/{}", hand.process.as_raw_fd());

        fs::read_to_string(about).unwrap()
    }

    #[test]
    #[ignore = "only the tests above start it"]
    fn pictures_are_made_here_for_the_tests_above() {
        if rustix::net::sockopt::socket_type(io::stdin()).is_ok() {
            let mut talk = File::from(rustix::io::dup(io::stdin()).unwrap());

            may_only_reckon().unwrap();
            serve(&mut talk, None, &Copied).unwrap();
        }
    }

    #[test]
    #[ignore = "only the test above starts it"]
    fn another_file_is_reached_for_here() {
        if rustix::net::sockopt::socket_type(io::stdin()).is_ok() {
            let mut talk = File::from(rustix::io::dup(io::stdin()).unwrap());
            let mut order = [0; Order::LENGTH];

            io::Read::read_exact(&mut talk, &mut order).unwrap();
            may_only_reckon().unwrap();

            let is_refused = File::open("/etc/passwd")
                .is_err_and(|error| error.kind() == io::ErrorKind::PermissionDenied);
            let shade = if is_refused {
                [0, 0, 255, 255]
            } else {
                [255, 0, 0, 255]
            };
            let size = Size {
                width: 1,
                height: 1,
            };

            talk.write_all(&super::said_of(size, size)).unwrap();
            talk.write_all(&shade).unwrap();
        }
    }
}
