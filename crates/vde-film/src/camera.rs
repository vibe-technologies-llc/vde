use std::{
    fs,
    io::{self, Write},
    os::fd::{AsFd, BorrowedFd},
    path::Path,
    time::{Duration, Instant},
};

use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    io::Errno,
    process::nice,
};
use vde_core::{DeviceNumber, Rect, Size};
use vde_filming::{Hears, Microphones, Sound, Writer};
use vde_render::{Filmer, Sheet, Studio};
use vde_status::Ear;
use vde_wayland::{Cast, CastNews, Depth, FilmFrame, Pace, Sheet as Lent, ToCast};

use crate::{
    door::Door,
    error::{Error, Result},
};

const AT_MOST_A_SECOND: u32 = 60;
const BEGAN: &[u8] = b"it films\n";
const SHEETS: usize = 3;
const STILL_FOR: Duration = Duration::from_secs(1);

pub struct Camera {
    cast: Cast,
    studio: Studio,
    door: Door,
    part: Option<Rect>,
    what: ToCast,
    frame: Option<FilmFrame>,
    filmer: Filmer,
    sheets: Vec<(Lent, Sheet)>,
    under_way: Option<usize>,
    last: Option<usize>,
    pace: Pace,
    pictures_a_second: u32,
    filmed_at: Option<Instant>,
    begun_at: Option<Instant>,
    reached: Duration,
    pictures: u32,
    microphones: Option<Microphones>,
    sound: Option<Sound>,
}

impl Camera {
    pub fn before(what: &ToCast, part: Option<Rect>, has_the_pointer: bool) -> Result<Self> {
        const BEHIND_THE_OTHERS: i32 = 10;

        let door = Door::open()?;
        let cast = Cast::of(what, has_the_pointer)?.ok_or(Error::NotThere)?;
        let studio = Studio::open(cast.device().map(DeviceNumber::of))?;
        let size = cast.size().ok_or(Error::NotThere)?;

        let filmer = studio.filmer(size, part.unwrap_or(whole(size)), AT_MOST_A_SECOND)?;

        if filmer.is_by_the_processor() {
            let _ = nice(BEHIND_THE_OTHERS)
                .inspect_err(|error| eprintln!("vde-film: this stays ahead: {error}"));
        }

        let pace = Pace::of(Some(filmer.pictures_a_second()));
        let mut camera = Self {
            cast,
            studio,
            door,
            part,
            what: what.clone(),
            frame: None,
            filmer,
            sheets: Vec::new(),
            under_way: None,
            last: None,
            pace,
            pictures_a_second: AT_MOST_A_SECOND,
            filmed_at: None,
            begun_at: None,
            reached: Duration::ZERO,
            pictures: 0,
            microphones: None,
            sound: None,
        };

        camera.lay_the_sheets(size)?;
        Ok(camera)
    }

    pub fn films(mut self, path: &Path, ears: Vec<Ear>) -> Result<()> {
        let microphones = Microphones::of(ears.into_iter().map(listening).collect())?;
        let writer = Writer::begin(
            path,
            self.filmer.size(),
            self.filmer.head(),
            microphones.as_ref().map(Microphones::track),
        )?;

        self.microphones = microphones;

        let went = self.runs(&writer);

        self.frame = None;

        let now = Instant::now();
        let lasted = self.time_of(now);

        if let Some(sound) = self.sound.take() {
            sound.ends(now);
        }

        let written = writer.ends(lasted);

        if self.pictures == 0 {
            let _ = fs::remove_file(path);

            return went.and(Err(Error::NothingSeen));
        }

        went.and(written.map_err(Error::from))
    }

    fn runs(&mut self, writer: &Writer) -> Result<()> {
        loop {
            let mut taken = None;

            for news in self.cast.look()? {
                match news {
                    CastNews::Taken { shown } => {
                        taken = self.under_way.take().map(|at| (at, shown));
                    }

                    CastNews::Failed => self.under_way = None,
                    CastNews::Lit(_) => {}
                    CastNews::Over => return Ok(()),

                    CastNews::Sized(size) => {
                        self.last = None;
                        self.under_way = None;
                        taken = None;
                        self.filmer
                            .looks_at(size, self.part.unwrap_or(whole(size)))?;
                        self.lay_the_sheets(size)?;
                    }
                }
            }

            if let Some((at, shown)) = taken {
                self.last = Some(at);
                self.pace.saw_one(shown);

                let begun = *self.begun_at.get_or_insert(shown);

                if let Some(microphones) = self.microphones.take() {
                    self.sound = Some(microphones.begin(begun, writer.says()));
                }
            }

            self.take_the_next()?;

            let still = || {
                let at = self.last.filter(|_| self.is_still())?;

                Some((at, Instant::now()))
            };

            if let Some((at, shown)) = taken.or_else(still) {
                self.film(at, shown, writer)?;
            }

            if self.is_ended()? {
                return Ok(());
            }
        }
    }

    fn lay_the_sheets(&mut self, size: Size) -> Result<()> {
        self.sheets.clear();

        for _ in 0..SHEETS {
            let memory = self.studio.lend(size, self.cast.modifiers(Depth::Eight))?;
            let lent = self.cast.sheet_of_the_gpu(&memory).ok_or(Error::NoSheet)?;
            let seen = self.filmer.sheet(&memory)?;

            self.sheets.push((lent, seen));
        }

        Ok(())
    }

    fn take_the_next(&mut self) -> Result<()> {
        if self.under_way.is_some() || self.cast.is_taking() || !self.is_due_in().is_zero() {
            return Ok(());
        }

        let free = (0..self.sheets.len()).find(|at| Some(*at) != self.last);

        if let Some(at) = free {
            self.cast.take(&self.sheets[at].0)?;
            self.under_way = Some(at);
        }

        Ok(())
    }

    fn film(&mut self, at: usize, shown: Instant, writer: &Writer) -> Result<()> {
        const AT_LEAST_APART: Duration = Duration::from_millis(1);

        let when = if self.pictures == 0 {
            self.time_of(shown)
        } else {
            self.time_of(shown).max(self.reached + AT_LEAST_APART)
        };
        let coded = self.filmer.film(&self.sheets[at].1, false)?;

        writer.picture(coded.to_vec(), when, vde_filming::is_key(coded))?;
        self.filmed_at = Some(Instant::now());
        self.reached = when;
        self.pictures += 1;
        self.keeps_up();

        if self.pictures == 1 {
            self.frame_what_is_filmed();

            let _ = io::stdout()
                .write_all(BEGAN)
                .and_then(|()| io::stdout().flush());
        }

        Ok(())
    }

    fn keeps_up(&mut self) {
        let pictures_a_second = self.filmer.pictures_a_second();

        if pictures_a_second != self.pictures_a_second {
            self.pictures_a_second = pictures_a_second;
            self.pace = Pace::of(Some(pictures_a_second));
        }
    }

    fn frame_what_is_filmed(&mut self) {
        let part = self
            .part
            .filter(|part| self.cast.size().is_some_and(|size| *part != whole(size)));

        let framed = match (&self.what, part) {
            (ToCast::Screen(screen), Some(part)) => FilmFrame::around(screen, part),
            (ToCast::Window(window), _) => FilmFrame::around_a_window(window),
            (ToCast::Screen(_), None) => return,
        };

        self.frame = framed
            .inspect_err(|error| eprintln!("vde-film: what is filmed is not framed: {error}"))
            .ok();
    }

    fn time_of(&self, now: Instant) -> Duration {
        self.begun_at
            .map_or(Duration::ZERO, |begun| now.duration_since(begun))
    }

    fn is_due_in(&self) -> Duration {
        self.pace.asks_in(Instant::now())
    }

    fn is_still(&self) -> bool {
        self.filmed_at.is_some_and(|at| at.elapsed() >= STILL_FOR)
    }

    fn is_ended(&self) -> Result<bool> {
        let until = if self.under_way.is_some() {
            self.filmed_at
                .map_or(STILL_FOR, |at| STILL_FOR.saturating_sub(at.elapsed()))
        } else {
            self.is_due_in()
        };
        let until = Timespec {
            tv_sec: until.as_secs().cast_signed(),
            tv_nsec: until.subsec_nanos().into(),
        };
        let fds: [BorrowedFd<'_>; 2] = [self.door.as_fd(), self.cast.waits_on()];
        let mut polled = fds.map(|fd| PollFd::from_borrowed_fd(fd, PollFlags::IN));

        match poll(&mut polled, Some(&until)) {
            Ok(_) | Err(Errno::INTR) => Ok(!polled[0].revents().is_empty()),

            Err(errno) => Err(Error::Waiting {
                source: errno.into(),
            }),
        }
    }
}

fn listening(ear: Ear) -> Hears {
    Box::new(move |hears| {
        if let Err(error) = ear.listens(hears) {
            eprintln!("vde-film: {ear:?} is not heard: {error}");
        }
    })
}

const fn whole(size: Size) -> Rect {
    Rect::new(0, 0, size.width, size.height)
}
