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
use vde_core::{DeviceNumber, Point, Rect, Size};
use vde_filming::{Hears, Microphones, Sound, Writer};
use vde_render::{Filmer, Sheet, Studio, Together};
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Piece {
    pub screen: String,
    pub from: Rect,
    pub to: Rect,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Wanted {
    One(ToCast, Option<Rect>),
    Across { size: Size, pieces: Vec<Piece> },
}

struct Lens {
    cast: Cast,
    what: ToCast,
    piece: Option<Piece>,
    sheets: Vec<(Lent, Sheet)>,
    under_way: Option<usize>,
    is_seen: bool,
}

#[derive(Clone, Copy)]
struct Fresh {
    since: Instant,
    shown: Instant,
}

pub struct Camera {
    lenses: Vec<Lens>,
    studio: Studio,
    door: Door,
    part: Option<Rect>,
    together: Option<Together>,
    fresh: Option<Fresh>,
    frames: Vec<FilmFrame>,
    filmer: Filmer,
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

impl Lens {
    fn of(what: ToCast, piece: Option<Piece>, has_the_pointer: bool) -> Result<Self> {
        let cast = Cast::of(&what, has_the_pointer)?.ok_or(Error::NotThere)?;

        Ok(Self {
            cast,
            what,
            piece,
            sheets: Vec::new(),
            under_way: None,
            is_seen: false,
        })
    }

    fn size(&self) -> Result<Size> {
        self.cast.size().ok_or(Error::NotThere)
    }

    fn lay_the_sheets(
        &mut self,
        studio: &Studio,
        filmer: &Filmer,
        together: Option<&Together>,
    ) -> Result<()> {
        let size = self.size()?;
        let count = if together.is_some() { 1 } else { SHEETS };

        self.sheets.clear();

        for _ in 0..count {
            let memory = studio.lend(size, self.cast.modifiers(Depth::Eight))?;
            let lent = self.cast.sheet_of_the_gpu(&memory).ok_or(Error::NoSheet)?;
            let seen = match together {
                Some(together) => together.piece(&memory).map_err(vde_render::Error::from)?,
                None => filmer.sheet(&memory)?,
            };

            self.sheets.push((lent, seen));
        }

        Ok(())
    }

    fn lays_into(&self, together: &mut Together, at: usize) -> Result<()> {
        let Some(piece) = &self.piece else {
            return Ok(());
        };

        if let Some(from) = piece.from.shared_with(&whole(self.size()?)) {
            together
                .lay(&self.sheets[at].1, from, piece.to)
                .map_err(vde_render::Error::from)?;
        }

        Ok(())
    }

    fn framed(&self, part: Option<Rect>, film: Size) -> Option<vde_wayland::Result<FilmFrame>> {
        let size = self.cast.size()?;

        match (&self.what, &self.piece, part) {
            (ToCast::Screen(screen), Some(piece), _) => {
                (piece.from != whole(size)).then(|| FilmFrame::around(screen, around(piece, film)))
            }

            (ToCast::Screen(screen), None, Some(part)) => {
                (part != whole(size)).then(|| FilmFrame::around(screen, part))
            }

            (ToCast::Window(window), ..) => Some(FilmFrame::around_a_window(window)),
            (ToCast::Screen(_), None, None) => None,
        }
    }
}

impl Camera {
    pub fn before(wanted: &Wanted, has_the_pointer: bool) -> Result<Self> {
        const BEHIND_THE_OTHERS: i32 = 10;

        let door = Door::open()?;
        let mut lenses = match wanted {
            Wanted::One(what, _) => vec![Lens::of(what.clone(), None, has_the_pointer)?],

            Wanted::Across { pieces, .. } => pieces
                .iter()
                .map(|piece| {
                    let what = ToCast::Screen(piece.screen.clone());

                    Lens::of(what, Some(piece.clone()), has_the_pointer)
                })
                .collect::<Result<_>>()?,
        };

        let first = lenses.first().ok_or(Error::NotThere)?;
        let studio = Studio::open(first.cast.device().map(DeviceNumber::of))?;

        let (together, part, seen) = match wanted {
            Wanted::One(_, part) => (None, *part, first.size()?),
            Wanted::Across { size, .. } => (Some(studio.together(*size)?), None, *size),
        };

        let filmer = studio.filmer(seen, part.unwrap_or(whole(seen)), AT_MOST_A_SECOND)?;

        if filmer.is_by_the_processor() {
            let _ = nice(BEHIND_THE_OTHERS)
                .inspect_err(|error| eprintln!("vde-film: this stays ahead: {error}"));
        }

        for lens in &mut lenses {
            lens.lay_the_sheets(&studio, &filmer, together.as_ref())?;
        }

        let pace = Pace::of(Some(filmer.pictures_a_second()));

        Ok(Self {
            lenses,
            studio,
            door,
            part,
            together,
            fresh: None,
            frames: Vec::new(),
            filmer,
            last: None,
            pace,
            pictures_a_second: AT_MOST_A_SECOND,
            filmed_at: None,
            begun_at: None,
            reached: Duration::ZERO,
            pictures: 0,
            microphones: None,
            sound: None,
        })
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

        self.frames.clear();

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

            for lens in 0..self.lenses.len() {
                for news in self.lenses[lens].cast.look()? {
                    match news {
                        CastNews::Taken { shown } => {
                            let at = self.lenses[lens].under_way.take();

                            taken = at.map(|at| (lens, at, shown)).or(taken);

                            if let (Some(at), Some(together)) = (at, &mut self.together) {
                                self.lenses[lens].lays_into(together, at)?;
                                self.lenses[lens].is_seen = true;
                                self.freshen(shown, writer);
                            }
                        }

                        CastNews::Failed => self.lenses[lens].under_way = None,
                        CastNews::Lit(_) => {}
                        CastNews::Over => return Ok(()),

                        CastNews::Sized(size) => {
                            self.last = None;
                            self.lenses[lens].under_way = None;
                            taken = None;

                            if self.together.is_none() {
                                self.filmer
                                    .looks_at(size, self.part.unwrap_or(whole(size)))?;
                            }

                            self.lenses[lens].lay_the_sheets(
                                &self.studio,
                                &self.filmer,
                                self.together.as_ref(),
                            )?;
                        }
                    }
                }
            }

            let taken = taken.filter(|_| self.together.is_none());

            if let Some((_, at, shown)) = taken {
                self.last = Some(at);
                self.pace.saw_one(shown);
                self.begin_to_hear(shown, writer);
            }

            self.take_the_next()?;

            if self.together.is_some() {
                if let Some(shown) = self.is_to_be_filmed() {
                    self.fresh = None;
                    self.film(None, shown, writer)?;
                }
            } else {
                let still = || {
                    let at = self.last.filter(|_| self.is_still())?;

                    Some((at, Instant::now()))
                };

                if let Some((at, shown)) = taken.map(|(_, at, shown)| (at, shown)).or_else(still) {
                    self.film(Some(at), shown, writer)?;
                }
            }

            if self.is_ended()? {
                return Ok(());
            }
        }
    }

    fn begin_to_hear(&mut self, shown: Instant, writer: &Writer) {
        let begun = *self.begun_at.get_or_insert(shown);

        if let Some(microphones) = self.microphones.take() {
            self.sound = Some(microphones.begin(begun, writer.says()));
        }
    }

    fn freshen(&mut self, shown: Instant, writer: &Writer) {
        match &mut self.fresh {
            Some(fresh) => fresh.shown = fresh.shown.max(shown),

            None => {
                self.fresh = Some(Fresh {
                    since: Instant::now(),
                    shown,
                });
                self.pace.saw_one(shown);
            }
        }

        if self.lenses.iter().all(|lens| lens.is_seen) {
            self.begin_to_hear(shown, writer);
        }
    }

    fn is_filmed_in(&self) -> Option<Duration> {
        if self.together.is_none() || !self.lenses.iter().all(|lens| lens.is_seen) {
            return None;
        }

        let step = Duration::from_secs(1) / self.pictures_a_second;
        let since_the_last = self.filmed_at.map_or(step, |at| at.elapsed());

        let Some(fresh) = self.fresh else {
            return Some(STILL_FOR.saturating_sub(since_the_last));
        };
        let for_the_others = if self.lenses.iter().all(|lens| lens.under_way.is_none()) {
            Duration::ZERO
        } else {
            (step / 2).saturating_sub(fresh.since.elapsed())
        };

        Some(for_the_others.max((step * 3 / 4).saturating_sub(since_the_last)))
    }

    fn is_to_be_filmed(&self) -> Option<Instant> {
        self.is_filmed_in()
            .filter(Duration::is_zero)
            .map(|_| self.fresh.map_or_else(Instant::now, |fresh| fresh.shown))
    }

    fn take_the_next(&mut self) -> Result<()> {
        if !self.is_due_in().is_zero() {
            return Ok(());
        }

        let last = self.last.filter(|_| self.together.is_none());

        for lens in &mut self.lenses {
            if lens.under_way.is_some() || lens.cast.is_taking() {
                continue;
            }

            let free = (0..lens.sheets.len()).find(|at| Some(*at) != last);

            if let Some(at) = free {
                lens.cast.take(&lens.sheets[at].0)?;
                lens.under_way = Some(at);
            }
        }

        Ok(())
    }

    fn film(&mut self, at: Option<usize>, shown: Instant, writer: &Writer) -> Result<()> {
        const AT_LEAST_APART: Duration = Duration::from_millis(1);

        let when = if self.pictures == 0 {
            self.time_of(shown)
        } else {
            self.time_of(shown).max(self.reached + AT_LEAST_APART)
        };
        let sheet = match (&self.together, at) {
            (Some(together), _) => together.made(),
            (None, Some(at)) => &self.lenses[0].sheets[at].1,
            (None, None) => return Ok(()),
        };
        let coded = self.filmer.film(sheet, false)?;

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
        let film = self
            .together
            .as_ref()
            .map_or_else(|| self.filmer.size(), Together::size);

        self.frames = self
            .lenses
            .iter()
            .filter_map(|lens| lens.framed(self.part, film))
            .filter_map(|framed| {
                framed
                    .inspect_err(|error| {
                        eprintln!("vde-film: what is filmed is not framed: {error}");
                    })
                    .ok()
            })
            .collect();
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
        let is_under_way = |lens: &Lens| lens.under_way.is_some();
        let still = self
            .filmed_at
            .map_or(STILL_FOR, |at| STILL_FOR.saturating_sub(at.elapsed()));

        let until = [
            self.lenses
                .iter()
                .any(|lens| !is_under_way(lens))
                .then(|| self.is_due_in()),
            self.lenses
                .iter()
                .any(is_under_way)
                .then_some(still)
                .filter(|_| self.together.is_none()),
            self.is_filmed_in(),
        ]
        .into_iter()
        .flatten()
        .min()
        .unwrap_or(STILL_FOR);
        let until = Timespec {
            tv_sec: until.as_secs().cast_signed(),
            tv_nsec: until.subsec_nanos().into(),
        };
        let fds: Vec<BorrowedFd<'_>> = std::iter::once(self.door.as_fd())
            .chain(self.lenses.iter().map(|lens| lens.cast.waits_on()))
            .collect();
        let mut polled: Vec<_> = fds
            .iter()
            .map(|fd| PollFd::from_borrowed_fd(*fd, PollFlags::IN))
            .collect();

        match poll(&mut polled, Some(&until)) {
            Ok(_) | Err(Errno::INTR) => Ok(!polled[0].revents().is_empty()),

            Err(errno) => Err(Error::Waiting {
                source: errno.into(),
            }),
        }
    }
}

fn around(piece: &Piece, film: Size) -> Rect {
    let along = |length: i32, from: i32, to: i32| {
        (f64::from(length) * f64::from(from) / f64::from(to.max(1))).round() as i32
    };
    let across = |length| along(length, piece.from.size.width, piece.to.size.width);
    let down = |length| along(length, piece.from.size.height, piece.to.size.height);

    Rect {
        origin: Point {
            x: piece.from.origin.x - across(piece.to.origin.x),
            y: piece.from.origin.y - down(piece.to.origin.y),
        },
        size: Size {
            width: across(film.width),
            height: down(film.height),
        },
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

#[cfg(test)]
mod tests {
    use vde_core::{Rect, Size};

    use super::{Piece, around};

    #[test]
    fn the_frame_on_a_screen_is_that_of_the_whole_film_also_where_it_goes_past_the_screen() {
        let film = Size {
            width: 450,
            height: 200,
        };
        let piece = Piece {
            screen: "DP-2".to_owned(),
            from: Rect::new(0, 0, 200, 140),
            to: Rect::new(250, 60, 200, 140),
        };
        let sparser = Piece {
            from: Rect::new(0, 0, 100, 70),
            ..piece.clone()
        };

        assert_eq!(around(&piece, film), Rect::new(-250, -60, 450, 200));
        assert_eq!(around(&sparser, film), Rect::new(-125, -30, 225, 100));
    }
}
