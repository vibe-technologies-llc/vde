use std::{
    fs,
    io::{self, Write},
    os::fd::{AsFd, BorrowedFd},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    io::Errno,
    process::nice,
};
use vde_core::{DeviceNumber, Point, Rect, Size};
use vde_filming::{Hears, Microphones, Sound, Writer};
use vde_render::{Filmer, Studio, Together};
use vde_status::Ear;
use vde_wayland::{Cast, CastNews, FilmEar, FilmFrame, FilmWish, Pace, ToCast};

use crate::{
    door::Door,
    error::{Error, Result},
    sheets::{Lending, Sheets},
};

const AT_MOST_A_SECOND: u32 = 60;
const BEGAN: &[u8] = b"it films\n";
const STILL_FOR: Duration = Duration::from_secs(1);
const SIZE_TOLD_EVERY: Duration = Duration::from_secs(1);
const LOUDNESS_TOLD_EVERY: Duration = Duration::from_millis(66);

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
    sheets: Option<Sheets>,
    under_way: Option<usize>,
    is_seen: bool,
    refused_times: u32,
    rests_until: Option<Instant>,
    begins_anew: bool,
}

#[derive(Clone, Copy)]
struct Fresh {
    since: Instant,
    shown: Instant,
}

pub struct Camera {
    lenses: Vec<Lens>,
    lending: Lending,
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
    rested: Duration,
    rests_since: Option<Instant>,
    reached: Duration,
    pictures: u32,
    microphones: Option<Microphones>,
    sound: Option<Sound>,
    ears: Vec<Ear>,
    path: PathBuf,
    size_told_at: Option<Instant>,
    loudness_told_at: Option<Instant>,
    is_measured: bool,
}

impl Lens {
    fn of(what: ToCast, piece: Option<Piece>, has_the_pointer: bool) -> Result<Self> {
        let mut cast = Cast::of(&what, has_the_pointer)?.ok_or(Error::NotThere)?;

        cast.is_for_a_recording();

        Ok(Self {
            cast,
            what,
            piece,
            sheets: None,
            under_way: None,
            is_seen: false,
            refused_times: 0,
            rests_until: None,
            begins_anew: false,
        })
    }

    fn size(&self) -> Result<Size> {
        self.cast.size().ok_or(Error::NotThere)
    }

    fn lay_the_sheets(
        &mut self,
        lending: &mut Lending,
        filmer: &Filmer,
        together: Option<&Together>,
    ) -> Result<()> {
        self.under_way = None;
        self.sheets = None;

        let laid = lending.lays(&self.cast, together.is_some(), |memory| {
            Ok(match together {
                Some(together) => together.piece(memory).map_err(vde_render::Error::from)?,
                None => filmer.sheet(memory)?,
            })
        })?;

        self.sheets = Some(laid);
        Ok(())
    }

    fn was_taken(&mut self) -> Result<Option<usize>> {
        let at = self.under_way.take();

        if let (Some(_), Some(sheets)) = (at, &mut self.sheets) {
            self.refused_times = 0;
            sheets.was_taken()?;
        }

        Ok(at)
    }

    fn was_refused(&mut self, lending: &mut Lending) {
        const BEFORE_IT_IS_NO_ACCIDENT: u32 = 2;

        if self.under_way.take().is_none() {
            return;
        }

        self.refused_times += 1;
        self.rests_until = Some(Instant::now() + rest_after(self.refused_times));

        if self.refused_times >= BEFORE_IT_IS_NO_ACCIDENT
            && let Some(sheets) = &self.sheets
        {
            lending.was_refused(sheets);
        }
    }

    fn begins_anew_once_rested(&mut self) {
        let is_rested = self
            .rests_until
            .take_if(|until| *until <= Instant::now())
            .is_some();

        if is_rested {
            self.cast.begin_anew();
            self.begins_anew = true;
        }
    }

    fn is_told_anew(&mut self) {
        self.rests_until = None;

        if !std::mem::take(&mut self.begins_anew) {
            self.refused_times = 0;
        }
    }

    fn asks_in(&self, due_in: Duration) -> Option<Duration> {
        if self.under_way.is_some() || self.cast.is_taking() || self.begins_anew {
            return None;
        }

        Some(self.rests_until.map_or(due_in, |until| {
            until.saturating_duration_since(Instant::now())
        }))
    }

    fn lays_into(&self, together: &mut Together, at: usize) -> Result<()> {
        let (Some(piece), Some(sheets)) = (&self.piece, &self.sheets) else {
            return Ok(());
        };

        if let Some(from) = piece.from.shared_with(&whole(sheets.size)) {
            together
                .lay(sheets.seen(at), from, piece.to)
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

    fn shows_its_control(&self, part: Option<Rect>, film: Size) {
        let Some(size) = self.cast.size() else {
            return;
        };

        match (&self.what, &self.piece) {
            (ToCast::Screen(screen), Some(piece)) => {
                self.cast.has_its_control_by(screen, around(piece, film));
            }

            (ToCast::Screen(screen), None) => {
                self.cast
                    .has_its_control_by(screen, part.unwrap_or(whole(size)));
            }

            (ToCast::Window(window), _) => self.cast.has_its_control_by_the_window(window),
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
        let mut lending = Lending::of(Studio::open(first.cast.device().map(DeviceNumber::of))?);

        let (together, part, seen) = match wanted {
            Wanted::One(_, part) => (None, *part, first.size()?),
            Wanted::Across { size, .. } => (Some(lending.studio.together(*size)?), None, *size),
        };

        let filmer = lending
            .studio
            .filmer(seen, part.unwrap_or(whole(seen)), AT_MOST_A_SECOND)?;

        if filmer.is_by_the_processor() {
            let _ = nice(BEHIND_THE_OTHERS)
                .inspect_err(|error| eprintln!("vde-film: this stays ahead: {error}"));
        }

        for lens in &mut lenses {
            lens.lay_the_sheets(&mut lending, &filmer, together.as_ref())?;
        }

        let pace = Pace::of(Some(filmer.pictures_a_second()));

        Ok(Self {
            lenses,
            lending,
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
            rested: Duration::ZERO,
            rests_since: None,
            reached: Duration::ZERO,
            pictures: 0,
            microphones: None,
            sound: None,
            ears: Vec::new(),
            path: PathBuf::new(),
            size_told_at: None,
            loudness_told_at: None,
            is_measured: false,
        })
    }

    pub fn films(mut self, path: &Path, ears: Vec<Ear>) -> Result<()> {
        let microphones = Microphones::of(ears.iter().copied().map(listening).collect())?;
        let writer = Writer::begin(
            path,
            self.filmer.size(),
            self.filmer.head(),
            microphones.as_ref().map(Microphones::track),
        )?;

        self.microphones = microphones;
        self.ears = ears;
        self.path = path.to_path_buf();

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
                            let at = self.lenses[lens].was_taken()?;

                            taken = at.map(|at| (lens, at, shown)).or(taken);

                            if let (Some(at), Some(together)) = (at, &mut self.together) {
                                self.lenses[lens].lays_into(together, at)?;
                                self.lenses[lens].is_seen = true;
                                self.freshen(shown, writer);
                            }
                        }

                        CastNews::Failed => self.lenses[lens].was_refused(&mut self.lending),
                        CastNews::Lit(_) => {}
                        CastNews::Over => return Ok(()),

                        CastNews::Sized(size) => {
                            self.last = None;
                            self.lenses[lens].is_told_anew();
                            taken = None;

                            if self.together.is_none() {
                                self.filmer
                                    .looks_at(size, self.part.unwrap_or(whole(size)))?;
                            }

                            self.lenses[lens].lay_the_sheets(
                                &mut self.lending,
                                &self.filmer,
                                self.together.as_ref(),
                            )?;
                        }
                    }
                }
            }

            if self.is_asked_to_end() {
                return Ok(());
            }

            self.tell_how_it_goes(Instant::now());

            let taken = taken.filter(|_| self.together.is_none());

            if let Some((_, at, shown)) = taken {
                self.last = Some(at);
                self.pace.saw_one(shown);
                self.begin_to_hear(shown, writer);
            }

            if self.rests_since.is_some() {
                if self.is_ended()? {
                    return Ok(());
                }

                continue;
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

    fn is_asked_to_end(&mut self) -> bool {
        let wishes: Vec<FilmWish> = self
            .lenses
            .iter_mut()
            .flat_map(|lens| lens.cast.wishes())
            .collect();

        for wish in &wishes {
            match wish {
                FilmWish::Pause => self.rests(Instant::now()),
                FilmWish::Resume => self.goes_on(Instant::now()),
                FilmWish::Hear(ear, is_on) => self.hears(*ear, *is_on),
                FilmWish::Measure(is_measured) => self.is_measured = *is_measured,
                FilmWish::Stop => {}
            }
        }

        wishes.contains(&FilmWish::Stop)
    }

    fn rests(&mut self, now: Instant) {
        if self.pictures == 0 || self.rests_since.is_some() {
            return;
        }

        self.rests_since = Some(now);

        if let Some(sound) = &self.sound {
            sound.rests(now);
        }

        self.tell_the_time(now);
    }

    fn goes_on(&mut self, now: Instant) {
        let Some(since) = self.rests_since.take() else {
            return;
        };

        self.rested += now.saturating_duration_since(since);

        if let Some(sound) = &self.sound {
            sound.goes_on(now);
        }

        self.tell_the_time(now);
    }

    fn hears(&self, ear: FilmEar, is_on: bool) {
        let place = self.ears.iter().position(|own| named(*own) == Some(ear));

        if let (Some(place), Some(sound), Some(first)) = (place, &self.sound, self.lenses.first()) {
            sound.is_silenced(place, !is_on);
            first.cast.hears(ear, is_on);
        }
    }

    fn tell_how_it_goes(&mut self, now: Instant) {
        let Some(first) = self.lenses.first().filter(|_| self.pictures > 0) else {
            return;
        };

        if is_due(self.size_told_at, SIZE_TOLD_EVERY, now) {
            self.size_told_at = Some(now);

            if let Ok(known) = fs::metadata(&self.path) {
                first.cast.has_grown_to(known.len());
            }
        }

        if let Some(ear) = self.ear_that_is_measured()
            && let Some(sound) = &self.sound
            && is_due(self.loudness_told_at, LOUDNESS_TOLD_EVERY, now)
        {
            self.loudness_told_at = Some(now);
            first
                .cast
                .is_as_loud_as(sound.loudest_since_last_asked(ear));
        }
    }

    fn ear_that_is_measured(&self) -> Option<usize> {
        self.ears
            .iter()
            .position(|ear| *ear == Ear::Microphone)
            .filter(|_| self.is_measured && self.rests_since.is_none())
    }

    fn tell_the_time(&self, now: Instant) {
        if let Some(first) = self.lenses.first() {
            first
                .cast
                .has_recorded(self.time_of(now), self.rests_since.is_none());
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
        let due_in = self.is_due_in();

        for lens in &mut self.lenses {
            lens.begins_anew_once_rested();

            if lens.asks_in(due_in).is_none_or(|wait| !wait.is_zero()) {
                continue;
            }

            if let Some(sheets) = &lens.sheets
                && let Some(at) = sheets.free_beside(self.last)
            {
                lens.cast.take(sheets.written(at))?;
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
        let sheet = match (&self.together, at, &self.lenses[0].sheets) {
            (Some(together), ..) => together.made(),
            (None, Some(at), Some(sheets)) => sheets.seen(at),
            (None, ..) => return Ok(()),
        };
        let coded = self.filmer.film(sheet, false)?;

        writer.picture(coded.to_vec(), when, vde_filming::is_key(coded))?;
        self.filmed_at = Some(Instant::now());
        self.reached = when;
        self.pictures += 1;
        self.keeps_up();

        if self.pictures == 1 {
            self.frame_what_is_filmed();
            self.show_the_control();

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

    fn show_the_control(&self) {
        let film = self
            .together
            .as_ref()
            .map_or_else(|| self.filmer.size(), Together::size);

        if let Some(first) = self.lenses.first() {
            first.shows_its_control(self.part, film);

            for ear in self.ears.iter().copied().filter_map(named) {
                first.cast.hears(ear, true);
            }
        }

        self.tell_the_time(Instant::now());
    }

    fn time_of(&self, now: Instant) -> Duration {
        self.begun_at.map_or(Duration::ZERO, |begun| {
            self.rests_since
                .map_or(now, |since| since.min(now))
                .saturating_duration_since(begun)
                .saturating_sub(self.rested)
        })
    }

    fn is_due_in(&self) -> Duration {
        self.pace.asks_in(Instant::now())
    }

    fn is_still(&self) -> bool {
        self.filmed_at.is_some_and(|at| at.elapsed() >= STILL_FOR)
    }

    fn is_ended(&self) -> Result<bool> {
        let is_at_rest = self.rests_since.is_some();
        let due_in = self.is_due_in();
        let still = self
            .filmed_at
            .map_or(STILL_FOR, |at| STILL_FOR.saturating_sub(at.elapsed()));

        let until = [
            self.lenses
                .iter()
                .filter_map(|lens| lens.asks_in(due_in))
                .min(),
            self.last.map(|_| still),
            self.is_filmed_in(),
            self.ear_that_is_measured().map(|_| {
                self.loudness_told_at.map_or(Duration::ZERO, |at| {
                    LOUDNESS_TOLD_EVERY.saturating_sub(at.elapsed())
                })
            }),
        ]
        .into_iter()
        .flatten()
        .min()
        .unwrap_or(STILL_FOR);
        let until = (!is_at_rest).then(|| Timespec {
            tv_sec: until.as_secs().cast_signed(),
            tv_nsec: until.subsec_nanos().into(),
        });
        let fds: Vec<BorrowedFd<'_>> = std::iter::once(self.door.as_fd())
            .chain(self.lenses.iter().map(|lens| lens.cast.waits_on()))
            .collect();
        let mut polled: Vec<_> = fds
            .iter()
            .map(|fd| PollFd::from_borrowed_fd(*fd, PollFlags::IN))
            .collect();

        match poll(&mut polled, until.as_ref()) {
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

fn rest_after(refused_times: u32) -> Duration {
    const FIRST: Duration = Duration::from_millis(30);
    const LONGEST: Duration = Duration::from_secs(1);

    FIRST
        .saturating_mul(1 << refused_times.saturating_sub(1).min(5))
        .min(LONGEST)
}

const fn named(ear: Ear) -> Option<FilmEar> {
    match ear {
        Ear::Computer => Some(FilmEar::Computer),
        Ear::Microphone => Some(FilmEar::Microphone),
        Ear::Source(_) => None,
    }
}

fn is_due(last: Option<Instant>, every: Duration, now: Instant) -> bool {
    last.is_none_or(|last| now.saturating_duration_since(last) >= every)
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
