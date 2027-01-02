use std::{
    any::Any,
    cell::OnceCell,
    collections::{HashMap, HashSet, hash_map::Entry},
    mem,
    os::fd::BorrowedFd,
    path::Path,
    rc::{Rc, Weak},
    sync::Arc,
    time::Duration,
};

use rustix::fs::makedev;
use vde_color::{Described, Filter, looks_otherwise};
use vde_config::{Glass, Pane};
use vde_core::{DeviceNumber, DmaBuf, Layout, Point, Rect, Rgb, Rgba, Scale, Seen, Size};
use vde_edid::Edid;
use vde_render::{Content, Framed, Image, Meter, Parcel, Picture, Quad, Renderer, Scene};
use vde_vk::Priority;
use vde_widgets::Measure;

use crate::{
    above::Pointed,
    across::{Copy, FromOthers, Lacking, Parcels, Party, Sent, Turn},
    captures::Captures,
    error::{Error, Result},
    lens::Looked,
    lights::{self, Lights},
    measures::Measures,
    monitor::{AsItIs, Course, Monitor, Whole, Wishes},
    outside::{
        kms::{self, Card, Connector, Found, Headset, Level, Mode, Output, Picture as Shown},
        seat::{Control, DeviceId, Taken},
    },
    planned::Way,
    raised::{Covers, Layer, Pace, Raise, Rounded, Spot, Up, drawn_in_order, in_the_open},
    screen::best_mode,
    serve,
    shapes::Shaped,
    shell::{
        Attached, Beat, Behind, Buffer, Drawn, Fill, Flashed, Gpu, Haste, Head, HeadMode,
        HeadShown, KnownCard, Laid, Look, Piece, Placed, Plate, Pointer, PointerLook, Rows,
        SeenControl, Shape, Shell, Stale, Subject, SurfaceId, View, Written,
    },
    stage::Stage,
    titles::{Manner, Titles, cut_of},
    trouble::Trouble,
};

const MOST_TRIES: usize = 4;
const MOST_TRIES_TO_OPEN: usize = 25;
const BETWEEN_TRIES_TO_OPEN: Duration = Duration::from_millis(200);
const SCREENS_ARE_DRAWN_AT: Priority = if cfg!(feature = "nested") {
    Priority::Ordinary
} else {
    Priority::High
};

struct Kept {
    number: u64,
    picture: Picture,
    written: Option<Written>,
    attached: Option<Rc<Attached>>,
    carried: Option<Carried>,
    content: Rc<Content>,
    kind: PictureKind,
}

enum Missed {
    Attached(Rc<Attached>),
    Written(Written),
}

struct Carried {
    attached: Rc<Attached>,
    copy: Option<Rc<Copy>>,
}

#[derive(Clone, Copy, Debug)]
struct Reopening {
    tries: usize,
    at: Duration,
}

#[derive(Debug, PartialEq, Eq)]
pub enum DrawnAnew {
    Done,
    NotYet,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PictureKind {
    Written { size: Size, has_alpha: bool },
    Drawn { size: Size, format: u32 },
}

#[derive(Debug)]
enum Fate {
    Drawn,
    TakenAway,
    Dark(kms::Error),
    DeviceLost,
    Missed(Error),
}

#[derive(Debug, Default)]
struct Failures {
    last: Option<Duration>,
    many: usize,
}

pub struct Graphics {
    pub id: DeviceId,
    pub card: Card,
    pub monitors: Vec<Monitor>,
    pub number: DeviceNumber,
    pub headsets: Vec<Headset>,
    pub may_a_lease_be_over: bool,
    renderer: Renderer,
    titles: Titles,
    kept: HashMap<SurfaceId, Kept>,
    former: HashMap<SurfaceId, Picture>,
    imported: HashMap<u64, Option<Picture>>,
    as_they_are: HashMap<u64, Option<Rc<Shown>>>,
    to_raise: HashMap<u64, Option<Rc<Shown>>>,
    paces: HashMap<SurfaceId, Pace>,
    captures: Captures,
    lights: Lights<Meter>,
    dark: Vec<Connector>,
    refused: HashMap<String, Vec<Mode>>,
    failures: HashMap<String, Failures>,
    looks_again: bool,
    needs_clear: bool,
    clear_tries: usize,
    is_ours: bool,
    darkened: HashSet<String>,
    last_number: u64,
    is_lost: bool,
    reopening: Option<Reopening>,
    missed: HashMap<SurfaceId, Missed>,
    warned_of: HashSet<SurfaceId>,
    room: Trouble,
    has_one_unlit_for_want: bool,
    readable: HashSet<Layout>,
    parcels: Parcels<Renderer>,
    from_others: FromOthers<Parcel>,
    copies: HashMap<u64, (Weak<Copy>, Picture)>,
    may_still_be_read: Vec<AsItIs>,
    failed_with: Option<Error>,
    are_all_in_eight_bits: bool,
}

#[derive(Default)]
struct LaidOnce(OnceCell<Vec<Laid>>);

#[derive(Clone, Copy)]
struct PointerOver<'a> {
    pointed: Option<&'a Pointed>,
    drawn_in: Option<&'a Pointed>,
}

struct Chosen {
    surface: SurfaceId,
    lender: Rc<Attached>,
    spot: Spot,
    way: Way,
}

struct Unset {
    connector: Connector,
    mode: Mode,
    error: Error,
}

impl PictureKind {
    fn of(buffer: &Buffer) -> Self {
        match buffer {
            Buffer::Written(written) => Self::Written {
                size: written.size,
                has_alpha: written.has_alpha,
            },
            Buffer::Drawn(drawn) => Self::Drawn {
                size: drawn.memory.size,
                format: drawn.memory.format,
            },
        }
    }

    const fn size(self) -> Size {
        match self {
            Self::Written { size, .. } | Self::Drawn { size, .. } => size,
        }
    }
}

impl Fate {
    fn of(drawn: Result<()>) -> Self {
        match drawn {
            Ok(()) => Self::Drawn,
            Err(Error::Kms(error)) if error.is_for_want_of_the_screen() => Self::TakenAway,

            Err(Error::Kms(error)) if !error.is_for_want_of_memory() => Self::Dark(error),

            Err(error) if error.is_of_a_lost_device() => Self::DeviceLost,
            Err(error) => Self::Missed(error),
        }
    }
}

impl Failures {
    fn are_too_many(&mut self, now: Duration) -> bool {
        const FORGOTTEN_AFTER: Duration = Duration::from_secs(60);

        let is_forgotten = self
            .last
            .replace(now)
            .is_none_or(|last| last + FORGOTTEN_AFTER < now);

        self.many = if is_forgotten { 1 } else { self.many + 1 };
        self.many >= MOST_TRIES
    }
}

impl LaidOnce {
    fn on(&self, shell: &Shell) -> &[Laid] {
        self.0.get_or_init(|| shell.laid(Subject::AllAsItMoves))
    }
}

impl Party for Graphics {
    type Parcel = Parcel;

    fn of_others(&self) -> &FromOthers<Parcel> {
        &self.from_others
    }

    fn of_others_mut(&mut self) -> &mut FromOthers<Parcel> {
        &mut self.from_others
    }

    fn reads(&mut self, drawn: &Drawn) -> bool {
        let picture = self.picture_of(drawn);

        self.is_lost |= picture.as_ref().is_err_and(Error::is_of_a_lost_device);
        matches!(picture, Ok(Some(_)))
    }

    fn carries(
        &mut self,
        surface: SurfaceId,
        drawn: &Arc<Drawn>,
        turn: Turn<'_>,
    ) -> Result<Option<Sent<Parcel>>> {
        self.parcels
            .carry(&self.renderer, surface, drawn, turn)
            .inspect_err(|error| self.is_lost |= error.is_of_a_lost_device())
    }

    fn carries_by_hand(&mut self) {
        if self.parcels.goes_by_hand() {
            tracing::warn!(
                adapter = self.renderer.adapter().name,
                "what this graphics card draws goes to the others through the processor"
            );
        }
    }

    fn takes(&mut self, copy: &Rc<Copy>) -> bool {
        if copy.memory.is_none() {
            return true;
        }

        match self.picture_of_a_copy(copy) {
            Ok(_) => true,

            Err(error) => {
                let is_lost = error.is_of_a_lost_device();

                self.is_lost |= is_lost;
                is_lost || error.is_for_want_of_memory()
            }
        }
    }

    fn has_any_from_others(&self) -> bool {
        self.from_others.lacks_any() || self.all_carried().next().is_some()
    }

    fn looks_across(&mut self, shell: &Shell) -> Vec<(SurfaceId, Rc<Attached>)> {
        let shown = if self.has_any_from_others() {
            let lit = || {
                self.monitors
                    .iter()
                    .filter(|monitor| self.is_ours && !self.darkened.contains(monitor.name()))
            };
            let mut shown = shell.shown_on(lit().map(|monitor| monitor.stage.of.as_str()));

            shown.extend(shell.captured_on(lit().map(Monitor::name)));
            shown
        } else {
            HashSet::new()
        };
        let lacking = self.from_others.looks(all_carried_of(&self.kept), &shown);

        self.kept
            .retain(|surface, _| self.from_others.still_shows(*surface, &shown));
        lacking
    }

    fn keeps_parcels_only_of(&mut self, surfaces: &HashSet<SurfaceId>) {
        self.parcels.keeps_only(surfaces);
    }

    fn takes_what_came_over(&mut self) -> bool {
        let arrived = self.from_others.arrived();
        let has_come = !arrived.is_empty();

        for (surface, coming) in arrived {
            let given = (&coming.attached, Some(&coming.copy));
            let taken = self.keep(surface, given, &Rows::ALL);

            self.goes_on_after(surface, taken, || {
                Missed::Attached(Rc::clone(&coming.attached))
            });

            for monitor in &mut self.monitors {
                monitor.has_changed_only_in(surface);
            }
        }

        has_come
    }

    fn goes_without(&mut self, surface: SurfaceId, copying: Option<&Error>) {
        let lacked = self.from_others.goes_without(surface, copying);
        let waits = lacked.filter(|lacked| {
            copying
                .or(lacked.why.as_ref())
                .is_some_and(Error::is_for_want_of_memory)
        });

        match waits {
            Some(lacked) => {
                self.missed
                    .insert(surface, Missed::Attached(lacked.attached));
                self.is_short_of_room(copying.or(lacked.why.as_ref()));
            }

            None => self.lets_go_of(surface),
        }
    }
}

impl Graphics {
    pub fn open(control: &Control, path: &Path, wishes: &Wishes) -> Result<Self> {
        let taken = control.take(path)?;
        let id = taken.id;

        Self::over(taken, path, wishes).inspect_err(|_| {
            if let Err(error) = control.let_go(id) {
                tracing::warn!(
                    error = &error as &dyn std::error::Error,
                    "a graphics card was not let go"
                );
            }
        })
    }

    pub const fn is_ours(&self) -> bool {
        self.is_ours
    }

    pub fn was_given_up(&mut self) {
        self.is_ours = false;
        self.darkened.clear();
        self.may_still_be_read.clear();
        self.from_others.looks_again();

        for monitor in &mut self.monitors {
            monitor.trouble = Trouble::default();
            monitor.was_taken_away();
        }
    }

    pub fn rest(&mut self, is_dark: impl Fn(&str) -> bool) {
        if !self.is_ours {
            return;
        }

        self.darkened
            .retain(|name| self.monitors.iter().any(|monitor| monitor.name() == name));

        for monitor in &mut self.monitors {
            let wants_dark = is_dark(&monitor.stage.of);
            let was_dark = self.darkened.contains(monitor.name());

            if wants_dark && !was_dark {
                self.darkened.insert(monitor.name().to_owned());
                self.from_others.looks_again();
                monitor.trouble = Trouble::default();

                if let Err(error) = monitor.darken() {
                    tracing::warn!(
                        screen = monitor.name(),
                        error = &error as &dyn std::error::Error,
                        "a screen does not go dark"
                    );
                }
            } else if !wants_dark && was_dark {
                self.darkened.remove(monitor.name());
                self.from_others.looks_again();
                monitor.has_changed();
            }
        }
    }

    pub fn came_back(&mut self) {
        self.was_given_up();
        self.clear_tries = 0;
        self.clear();
    }

    pub fn next_start(&mut self, now: Duration) -> Option<Duration> {
        if !self.is_ours {
            return None;
        }

        if let Some(reopening) = self.reopening {
            return Some(reopening.at);
        }

        let settles = self.lights.settles_at();

        self.monitors
            .iter_mut()
            .filter(|monitor| !self.darkened.contains(monitor.name()))
            .filter_map(|monitor| {
                if monitor.shapes.has_changed(now) {
                    monitor.has_changed_over_the_pictures();
                }

                let turns = monitor.shapes.changes_at();
                let sharpens = monitor.trouble.blurs_again_at();

                monitor
                    .starts(now)
                    .into_iter()
                    .chain(turns)
                    .chain(sharpens)
                    .chain(monitor.is_overdue_at())
                    .chain(monitor.lets_go_of_the_third_at())
                    .min()
            })
            .chain(settles)
            .chain(self.room.tries_again_at())
            .min()
    }

    pub fn beats(&self, now: Duration) -> impl Iterator<Item = (&str, Beat)> {
        self.monitors.iter().map(move |monitor| {
            let beat = Beat {
                shown: monitor.rhythm.next_beat(now),
                period: monitor.period(),
                varies: monitor.rhythm.varies(),
            };

            (monitor.name(), beat)
        })
    }

    pub fn heed(&mut self, wishes: &Wishes) {
        for monitor in &mut self.monitors {
            monitor.heed(wishes, &self.renderer);
        }

        self.titles.heed(&wishes.head, self.renderer.letters());
    }

    pub fn has_changed(&mut self, stale: &Stale) {
        for monitor in &mut self.monitors {
            match stale.is_only_in(&monitor.stage.of) {
                None => {
                    self.from_others.looks_again();
                    monitor.has_changed();
                }

                Some(surfaces) => {
                    for surface in surfaces {
                        monitor.has_changed_only_in(surface);
                    }
                }
            }
        }
    }

    pub fn tell_what_is_shown_as_it_is(&self, shell: &mut Shell) {
        for monitor in &self.monitors {
            tell_of(monitor, shell);
        }
    }

    pub fn look_at_what_fills(&mut self, shell: &mut Shell) {
        for monitor in &mut self.monitors {
            let filling = shell.what_fills(&monitor.stage.of);

            monitor.is_filled(
                filling.map(|surface| shell.how_it_fills(surface)),
                filling.and_then(|surface| shell.colours_of(surface)),
            );
            tell_what_fills(monitor, shell);
        }
    }

    pub fn pointer_has_moved(&mut self, drawn_by: Option<SurfaceId>) {
        if drawn_by
            .is_some_and(|surface| self.from_others.lacks_it(surface) || self.is_carried(surface))
        {
            self.from_others.looks_again();
        }

        for monitor in &mut self.monitors {
            monitor.has_changed_over_the_pictures();
        }
    }

    pub fn look_through(&mut self, looked: Option<Looked>, shell: &mut Shell) {
        for monitor in &mut self.monitors {
            let glass = looked.and_then(|looked| {
                let stage = &monitor.stage;
                let glass = looked.glass_on(shell.area_of(&stage.of)?, stage.scale)?;

                Some(stage.seen_through(glass))
            });

            if monitor.is_seen_through(glass) {
                tell_of(monitor, shell);
            }
        }
    }

    pub fn lend_the_tables(&mut self, shell: &mut Shell) {
        for monitor in &mut self.monitors {
            shell.takes_tables(monitor.name(), monitor.table_length());
            monitor.is_lent(shell.table_lent_to(monitor.name()));
        }
    }

    pub fn filter(&mut self, filter: Filter, shell: &mut Shell) {
        for monitor in &mut self.monitors {
            if monitor.filter(filter) {
                tell_of(monitor, shell);
            }
        }
    }

    pub fn keep_a_new_one(
        &mut self,
        surface: SurfaceId,
        (attached, copy): (&Rc<Attached>, Option<&Rc<Copy>>),
        rows: &Rows,
        now: Duration,
    ) {
        self.paces.entry(surface).or_default().had_a_picture(now);

        let still_waits = self.missed.contains_key(&surface)
            && self.room.waits_until(now).is_some()
            && self.takes_room(surface, &attached.buffer);

        if still_waits {
            self.missed
                .insert(surface, Missed::Attached(Rc::clone(attached)));
            return;
        }

        let taken = self.keep(surface, (attached, copy), rows);

        self.goes_on_after(surface, taken, || Missed::Attached(Rc::clone(attached)));
    }

    fn takes_room(&self, surface: SurfaceId, buffer: &Buffer) -> bool {
        match buffer {
            Buffer::Drawn(drawn) => !self.imported.contains_key(&drawn.number),
            Buffer::Written(written) => self.picture_alike(surface, written).is_none(),
        }
    }

    fn has_nothing_of(&self, surface: SurfaceId, shell: &Shell) -> bool {
        if self.missed.is_empty() && self.warned_of.is_empty() {
            return false;
        }

        let surface = shell.content_framed_by(surface).unwrap_or(surface);
        let is_not_taken = self.missed.contains_key(&surface) || self.warned_of.contains(&surface);

        is_not_taken && !self.kept.contains_key(&surface)
    }

    fn picture_alike(&self, surface: SurfaceId, buffer: &Written) -> Option<Picture> {
        let kept = self.kept.get(&surface)?;
        let written = kept.written.as_ref()?;

        ((written.size, written.has_alpha) == (buffer.size, buffer.has_alpha))
            .then(|| kept.picture.clone())
    }

    fn keep(
        &mut self,
        surface: SurfaceId,
        (attached, copy): (&Rc<Attached>, Option<&Rc<Copy>>),
        rows: &Rows,
    ) -> Result<()> {
        self.last_number += 1;

        let lacked = self.from_others.has_another(surface);
        let rows = &lacked.map_or_else(|| rows.clone(), |lacked| lacked.rows.and(rows));

        let kind = PictureKind::of(&attached.buffer);
        let content = Rc::new(self.content_of(surface, kind, rows));
        let was_carried = self.is_carried(surface);
        let former = self
            .kept
            .get(&surface)
            .filter(|kept| kept.kind.size() != kind.size())
            .map(|kept| kept.picture.clone());

        let taken = match &attached.buffer {
            Buffer::Written(buffer) => self.keep_a_copy(surface, buffer, rows),

            Buffer::Drawn(drawn) => match (self.picture_of(drawn), copy) {
                (Ok(Some(picture)), _) => {
                    self.keep_as_it_is(surface, picture, attached);
                    Ok(())
                }

                (Err(error), _) if error.is_of_a_lost_device() => Err(error),
                (_, Some(copy)) => self.keep_what_was_carried(surface, (attached, copy), rows),
                (Err(error), None) if error.is_for_want_of_memory() => Err(error),

                (without, None) => {
                    let lacking = Lacking {
                        attached: Rc::clone(attached),
                        rows: rows.clone(),
                        why: without.err(),
                    };

                    self.from_others.lacks(surface, lacking);
                    return Ok(());
                }
            },
        };

        match taken {
            Ok(()) => {
                self.missed.remove(&surface);
            }

            Err(error) if error.is_of_a_lost_device() => {
                self.is_lost = true;
                self.missed
                    .insert(surface, Missed::Attached(Rc::clone(attached)));
                return Ok(());
            }

            Err(error) => return Err(error),
        }

        if let Some(former) = former {
            self.former.insert(surface, former);
        }

        if let Some(kept) = self.kept.get_mut(&surface) {
            kept.number = self.last_number;
            kept.picture = kept.picture.clone().holding(Rc::clone(&content));
            kept.content = content;
            kept.kind = kind;
        }

        if was_carried != self.is_carried(surface) {
            self.from_others.looks_again();
        }

        Ok(())
    }

    fn content_of(&self, surface: SurfaceId, kind: PictureKind, rows: &Rows) -> Content {
        let before = self.kept.get(&surface).filter(|kept| kept.kind == kind);

        before.map_or_else(
            || Content {
                source: self.last_number,
                version: self.last_number,
                spoiled: Vec::new(),
            },
            |kept| kept.content.followed_by(self.last_number, rows.spoiled()),
        )
    }

    fn keep_a_copy(&mut self, surface: SurfaceId, buffer: &Written, rows: &Rows) -> Result<()> {
        let alike = self.picture_alike(surface, buffer);
        let is_alike = alike.is_some();

        let (picture, rows) = match alike {
            Some(picture) => (picture, rows),
            None => (
                self.renderer.picture(buffer.size, buffer.has_alpha)?,
                &Rows::ALL,
            ),
        };

        picture.fill_rows(buffer.stride, rows.range(), |rows, bytes| {
            buffer.read(rows.start, bytes)
        })?;

        match self.kept.get_mut(&surface).filter(|_| is_alike) {
            Some(kept) => kept.written = Some(buffer.clone()),

            None => {
                self.kept.insert(
                    surface,
                    Kept {
                        number: self.last_number,
                        picture,
                        written: Some(buffer.clone()),
                        attached: None,
                        carried: None,
                        content: Rc::default(),
                        kind: PictureKind::Written {
                            size: buffer.size,
                            has_alpha: buffer.has_alpha,
                        },
                    },
                );
            }
        }

        Ok(())
    }

    fn keep_as_it_is(&mut self, surface: SurfaceId, picture: Picture, attached: &Rc<Attached>) {
        let lender = Rc::clone(attached) as Rc<dyn Any>;

        self.kept.insert(
            surface,
            Kept {
                number: self.last_number,
                picture: picture.lent_by(lender),
                written: None,
                attached: Some(Rc::clone(attached)),
                carried: None,
                content: Rc::default(),
                kind: PictureKind::of(&attached.buffer),
            },
        );
    }

    fn keep_what_was_carried(
        &mut self,
        surface: SurfaceId,
        (attached, copy): (&Rc<Attached>, &Rc<Copy>),
        rows: &Rows,
    ) -> Result<()> {
        let kind = PictureKind::of(&attached.buffer);

        let (picture, held) = if copy.memory.is_some() {
            let lender = Rc::clone(copy) as Rc<dyn Any>;

            (
                self.picture_of_a_copy(copy)?.lent_by(lender),
                Some(Rc::clone(copy)),
            )
        } else {
            (self.filled_by_hand(surface, copy, kind, rows)?, None)
        };

        self.kept.insert(
            surface,
            Kept {
                number: self.last_number,
                picture,
                written: None,
                attached: None,
                carried: Some(Carried {
                    attached: Rc::clone(attached),
                    copy: held,
                }),
                content: Rc::default(),
                kind,
            },
        );
        self.from_others.was_shown(surface);

        Ok(())
    }

    fn filled_by_hand(
        &self,
        surface: SurfaceId,
        copy: &Copy,
        kind: PictureKind,
        rows: &Rows,
    ) -> Result<Picture> {
        let (size, format) = (copy.kind.size, copy.kind.format);
        let ours = self.kept.get(&surface).filter(|kept| {
            kept.kind == kind
                && kept
                    .carried
                    .as_ref()
                    .is_some_and(|carried| carried.copy.is_none())
        });

        let (picture, rows) = match ours {
            Some(kept) => (kept.picture.clone(), rows),
            None => (self.renderer.picture_to_fill_in(size, format)?, &Rows::ALL),
        };

        picture.fill_from(&copy.parcel, format, &rows.range())?;
        Ok(picture)
    }

    fn picture_of(&mut self, drawn: &Drawn) -> Result<Option<Picture>> {
        match self.imported.entry(drawn.number) {
            Entry::Occupied(known) => Ok(known.get().clone()),

            Entry::Vacant(free) => {
                let imported = imported_by(&self.renderer, &self.readable, &drawn.memory);

                if !imported.as_ref().is_err_and(Error::is_for_want_of_memory) {
                    free.insert(imported.as_ref().ok().cloned());
                }

                imported.map(Some)
            }
        }
    }

    fn picture_of_a_copy(&mut self, copy: &Rc<Copy>) -> Result<Picture> {
        let known = &mut self.copies;

        known.retain(|_, (copy, _)| copy.strong_count() > 0);

        if let Some((_, picture)) = known.get(&copy.number) {
            return Ok(picture.clone());
        }

        let memory = copy.memory.as_ref().ok_or(Error::CopyLendsNothing)?;
        let picture = imported_by(&self.renderer, &self.readable, memory)?;

        known.insert(copy.number, (Rc::downgrade(copy), picture.clone()));
        Ok(picture)
    }

    fn is_carried(&self, surface: SurfaceId) -> bool {
        self.kept
            .get(&surface)
            .is_some_and(|kept| kept.carried.is_some())
    }

    fn all_carried(&self) -> impl Iterator<Item = (SurfaceId, &Rc<Attached>)> {
        all_carried_of(&self.kept)
    }

    pub fn asks_anew(&mut self) {
        self.from_others.asks_anew(all_carried_of(&self.kept));
    }

    pub fn has_to_draw_anew(&self, now: Duration) -> bool {
        self.is_lost && self.is_ours && self.reopening.is_none_or(|reopening| reopening.at <= now)
    }

    fn opened_anew(&mut self, is_alone: bool, now: Duration) -> Result<Option<Renderer>> {
        let card = Some(self.card.number()?);

        if is_alone {
            let opened = self.renderer.opened_anew(card).map_err(Error::from);

            return match opened {
                Err(error) if error.is_for_want_of_memory() => {
                    self.waits_to_open(now);
                    Ok(None)
                }

                opened => opened.map(Some),
            };
        }

        let tries = self.reopening.map_or(1, |reopening| reopening.tries + 1);

        if tries >= MOST_TRIES_TO_OPEN {
            return Ok(Some(self.renderer.opened_anew_by_any(card)?));
        }

        let opened = self.renderer.opened_anew_by_its_own(card).ok().flatten();

        self.reopening = opened.is_none().then(|| Reopening {
            tries,
            at: now + BETWEEN_TRIES_TO_OPEN,
        });
        Ok(opened)
    }

    fn waits_to_open(&mut self, now: Duration) {
        let tries = self.reopening.map_or(1, |reopening| reopening.tries + 1);

        if self.reopening.is_none() {
            tracing::warn!("there is no memory to open the graphics card again, which is tried on");
        }

        self.reopening = Some(Reopening {
            tries,
            at: now + BETWEEN_TRIES_TO_OPEN,
        });
    }

    pub fn draw_anew(&mut self, is_alone: bool, now: Duration) -> Result<DrawnAnew> {
        let Some(renderer) = self.opened_anew(is_alone, now)? else {
            return Ok(DrawnAnew::NotYet);
        };

        mem::take(&mut self.captures).fail();
        self.is_lost = false;
        self.reopening = None;
        self.imported.clear();
        self.former.clear();
        self.as_they_are.clear();
        self.to_raise.clear();
        self.parcels = Parcels::default();
        self.copies.clear();
        self.readable = renderer.layouts().into_iter().collect();
        self.titles = self.titles.written_with(renderer.letters());
        self.lights = lights_of(&renderer);
        self.renderer = renderer;

        for monitor in &mut self.monitors {
            if let Err(error) = monitor.is_drawn_by(&self.renderer) {
                self.is_lost |= error.is_of_a_lost_device();
                monitor.waits_for_an_easel();
                tracing::warn!(
                    screen = monitor.name(),
                    error = &error as &dyn std::error::Error,
                    "a screen is not drawn anew yet"
                );
            }
        }

        let missed = mem::take(&mut self.missed);
        let lacking = self.from_others.all_lacking();

        for (surface, kept) in mem::take(&mut self.kept) {
            if missed.contains_key(&surface) || lacking.contains_key(&surface) {
                continue;
            }

            let Kept {
                written,
                attached,
                carried,
                ..
            } = kept;
            let (attached, copy) = match (attached, carried) {
                (None, Some(Carried { attached, copy })) => (Some(attached), copy),
                (attached, _) => (attached, None),
            };

            let missed = match (written, attached) {
                (Some(written), _) => Missed::Written(written),
                (None, Some(attached)) => Missed::Attached(attached),
                (None, None) => continue,
            };

            self.takes_it_again(surface, missed, copy.as_ref());
        }

        let without = lacking
            .into_iter()
            .map(|(surface, lacking)| (surface, Missed::Attached(lacking.attached)));

        for (surface, missed) in without.chain(missed) {
            self.takes_it_again(surface, missed, None);
        }

        Ok(DrawnAnew::Done)
    }

    fn takes_it_again(&mut self, surface: SurfaceId, missed: Missed, copy: Option<&Rc<Copy>>) {
        let taken = match &missed {
            Missed::Attached(attached) => self.keep(surface, (attached, copy), &Rows::ALL),
            Missed::Written(written) => self.keep_a_copy(surface, written, &Rows::ALL),
        };

        self.goes_on_after(surface, taken, || missed);
    }

    fn goes_on_after(
        &mut self,
        surface: SurfaceId,
        taken: Result<()>,
        missed: impl FnOnce() -> Missed,
    ) {
        let Err(error) = taken else {
            self.warned_of.remove(&surface);
            return;
        };

        if error.is_for_want_of_memory() {
            self.missed.insert(surface, missed());
            self.is_short_of_room(Some(&error));
            return;
        }

        self.is_lost |= error.is_of_a_lost_device();
        self.missed.remove(&surface);

        if self.warned_of.insert(surface) {
            tracing::warn!(
                error = &error as &dyn std::error::Error,
                "a program's picture cannot be taken, and its last one stays"
            );
        }
    }

    fn is_short_of_room(&mut self, error: Option<&Error>) {
        let now = serve::now();

        if self.room.waits_until(now).is_some() {
            return;
        }

        if self.room.failed(now) {
            tracing::warn!(
                adapter = self.renderer.adapter().name,
                error = error.map(|error| error as &dyn std::error::Error),
                "the graphics memory is full: what was shown last stays, and the rest is tried again"
            );
        }

        self.former.clear();
        self.captures.lets_go_of_what_it_can_spare();
        self.renderer.lets_go_of_what_it_can_spare();

        for monitor in &mut self.monitors {
            monitor.lets_go_of_what_it_can_spare(now);
        }
    }

    pub const fn is_out_of_room(&self) -> bool {
        self.room.is_failing()
    }

    pub fn tries_what_it_had_no_room_for(&mut self, now: Duration) {
        let is_due = self.room.tries_again_at().is_some_and(|at| at <= now);

        if !is_due || self.is_lost || !self.is_ours {
            return;
        }

        let lights_one_again = mem::take(&mut self.has_one_unlit_for_want);

        self.looks_again |= lights_one_again;

        for (surface, missed) in mem::take(&mut self.missed) {
            self.takes_it_again(surface, missed, None);

            for monitor in &mut self.monitors {
                monitor.has_changed_only_in(surface);
            }
        }

        let is_a_screen_failing = self
            .monitors
            .iter()
            .any(|monitor| monitor.trouble.is_failing());

        let is_short_still = is_a_screen_failing || lights_one_again || !self.missed.is_empty();

        if is_short_still {
            if self.room.waits_until(now).is_none() {
                self.room.failed(now);
            }
        } else if self.room.succeeded(now) {
            tracing::info!(
                adapter = self.renderer.adapter().name,
                "there is graphics memory again"
            );
        }
    }

    pub fn discard(&mut self, drawn: u64) {
        self.imported.remove(&drawn);
        self.as_they_are.remove(&drawn);
        self.to_raise.remove(&drawn);
        self.parcels.discard(drawn);
        self.captures.forget(drawn);
    }

    pub fn offered(&self) -> Result<Option<Gpu>> {
        let adapter = self.renderer.adapter();
        let layouts = self.renderer.layouts();
        let Some(device) = adapter.render.or(adapter.card) else {
            return Ok(None);
        };

        if layouts.is_empty() {
            return Ok(None);
        }

        Gpu::new(device, layouts)
            .map(Some)
            .map_err(|source| Error::Formats { source })
    }

    pub fn as_a_card(&self, draws_for_programs: bool) -> KnownCard {
        let adapter = self.renderer.adapter();
        let device = adapter
            .render
            .or(adapter.card)
            .map(|device: DeviceNumber| makedev(device.major, device.minor));

        KnownCard {
            device,
            drawn_on: self.renderer.layouts_to_draw_on().into(),
            screens: self
                .monitors
                .iter()
                .map(|monitor| monitor.name().to_owned())
                .collect(),
            draws_for_programs,
        }
    }

    pub fn taking(&self) -> impl Iterator<Item = BorrowedFd<'_>> {
        self.captures
            .drawing()
            .chain(self.lights.measuring())
            .chain(self.from_others.fences())
    }

    pub fn hand_over_pictures(&mut self) {
        self.captures.hand_over();
    }

    fn take_a_picture(&mut self, monitor: &mut Monitor, shell: &mut Shell, now: Duration) {
        let shown = monitor.rhythm.shows_at(now);

        if shell.watches_the_pointer() {
            let look = self
                .pointed_on(monitor, shell, now)
                .map(|pointed| PointerLook {
                    number: pointed.number,
                    area: pointed.area,
                    tip: pointed.tip,
                });

            shell.the_pointer_looks(monitor.name(), look);
        }

        shell.draws_what_is_seen_at(Some(shown));
        self.captures
            .keep_the_easels_of(|session| shell.is_captured_by(session));

        let on_their_way = self
            .from_others
            .on_their_way(|surface| self.kept.contains_key(&surface));

        for capture in shell.captures_due(monitor.name(), &on_their_way) {
            let pointed = self
                .pointed_on(monitor, shell, now)
                .filter(|_| capture.has_the_pointer);
            let laid = shell.laid(capture.view.subject);

            let scene = self.scene_of(
                monitor,
                shell,
                (&laid, pointed.as_ref()),
                Overlays::NONE,
                &capture.view,
            );

            let unchanged = self.captures.take(capture, &scene, shown, &self.renderer);

            if let Some(capture) = unchanged {
                shell.goes_on_waiting(capture);
            }
        }
    }

    pub fn forget_what_was_before(&mut self, shell: &Shell) {
        self.former
            .retain(|surface, _| shell.still_shows_the_former(*surface));
    }

    pub fn forget(&mut self, surface: SurfaceId) {
        self.from_others.was_shown(surface);
        self.parcels.forget(surface);
        self.lets_go_of(surface);
    }

    fn lets_go_of(&mut self, surface: SurfaceId) {
        self.from_others.lets_go_of(surface);
        self.kept.remove(&surface);
        self.former.remove(&surface);
        self.missed.remove(&surface);
        self.warned_of.remove(&surface);
        self.paces.remove(&surface);
        self.titles.forget(surface);
        self.lights.forget(surface);
    }

    pub fn measure(&self) -> Measure {
        self.renderer.letters().measure(1.0)
    }

    pub fn troubles(&self) -> impl Iterator<Item = &Trouble> {
        self.monitors
            .iter()
            .filter(|monitor| self.is_ours && !self.darkened.contains(monitor.name()))
            .map(|monitor| &monitor.trouble)
    }

    pub fn takes_the_failure(&mut self) -> Option<Error> {
        self.failed_with
            .take_if(|error| !error.is_for_want_of_memory())
    }

    pub fn draw(&mut self, shell: &mut Shell, now: Duration) {
        self.hear_of_the_light(shell, now);

        if !self.is_ours || self.reopening.is_some() {
            return;
        }

        let before = self.monitors.len();
        let all_deep = self
            .monitors
            .iter()
            .filter(|monitor| monitor.is_deep_without_being_asked())
            .count();
        let mut kept = Vec::with_capacity(before);
        let mut must_give_way = false;
        let mut is_without_room = false;

        for mut monitor in mem::take(&mut self.monitors) {
            if self.darkened.contains(monitor.name()) {
                kept.push(monitor);
                continue;
            }

            let others_deep = all_deep - usize::from(monitor.is_deep_without_being_asked());

            if monitor.trouble.blurs_again(now) {
                monitor.has_changed();
            }

            if let Err(error) = monitor.lets_go_of_the_third(now) {
                self.is_lost |= error.is_of_a_lost_device();
            }

            let starts = monitor.starts(now).is_some_and(|starts| starts <= now);
            let was_drawn_before = monitor.has_one_waiting();

            let drawn = if starts {
                let pointed = self.pointed_on(&mut monitor, shell, now);

                if monitor.rhythm.under_way().is_some() {
                    self.draw_ahead_on(&mut monitor, shell, pointed.as_ref(), now)
                } else {
                    self.draw_on(&mut monitor, shell, pointed.as_ref(), now)
                }
            } else {
                Ok(())
            };
            let is_due = starts && !monitor.is_left_to_the_flip();

            monitor.goes_without_a_refused_depth(&self.renderer);

            let went_without_hdr = monitor.goes_without_hdr(&self.renderer);

            if monitor.takes_otherwise() || went_without_hdr {
                tell_of(&monitor, shell);
            }

            if is_due && !was_drawn_before || monitor.rhythm.is_at_rest() {
                self.take_a_picture(&mut monitor, shell, now);
            }

            match Fate::of(drawn) {
                Fate::Drawn => {
                    if is_due && monitor.trouble.succeeded(now) {
                        tracing::info!(screen = monitor.name(), "a screen is drawn again");
                    }

                    kept.push(monitor);
                }

                Fate::TakenAway => {
                    self.is_ours = false;
                    kept.push(monitor);
                }

                Fate::Dark(error) => {
                    let mode = monitor.output().mode();

                    tracing::warn!(
                        screen = monitor.name(),
                        ?mode,
                        error = &error as &dyn std::error::Error,
                        "a screen goes dark"
                    );

                    let fails_all_the_time = self
                        .failures
                        .entry(monitor.name().to_owned())
                        .or_default()
                        .are_too_many(now);

                    let may_be_of_the_mode = error.is_for_want_of_another_mode();
                    let has_to_change = !monitor.was_ever_lit() || fails_all_the_time;

                    match given_up_for(has_to_change, may_be_of_the_mode, others_deep) {
                        GivenUp::Nothing => {}
                        GivenUp::TenBitsOfTheOthers => must_give_way = true,

                        GivenUp::Mode => refuse(
                            self.refused.entry(monitor.name().to_owned()).or_default(),
                            mode,
                            &monitor.output().connector.modes,
                            may_be_of_the_mode,
                        ),
                    }

                    self.may_still_be_read.extend(monitor.all_lent());
                    self.looks_again = true;
                }

                Fate::DeviceLost => {
                    self.is_lost = true;
                    kept.push(monitor);
                }

                Fate::Missed(error) => {
                    if monitor.missed_a_frame(now) {
                        tracing::warn!(
                            screen = monitor.name(),
                            error = &error as &dyn std::error::Error,
                            "a screen cannot be drawn and is tried again"
                        );
                    }

                    is_without_room |= error.is_for_want_of_memory();
                    self.failed_with = Some(error);
                    kept.push(monitor);
                }
            }
        }

        self.monitors = kept;
        shell.draws_what_is_seen_at(None);

        if is_without_room {
            self.is_short_of_room(None);
        }

        if must_give_way {
            self.leaves_room_for_another_screen();
        }

        if !self.is_ours {
            self.was_given_up();
        } else if self.monitors.len() < before {
            self.clear_tries = 0;
            self.clear();
        }
    }

    fn leaves_room_for_another_screen(&mut self) {
        tracing::warn!("no screen is sent more than eight bits a colour, so that another has room");
        self.are_all_in_eight_bits = true;

        for monitor in &mut self.monitors {
            monitor.gives_up_ten_bits(&self.renderer);
        }
    }

    pub fn darkens_what_was_never_shown(&mut self, now: Duration) -> bool {
        let is_one_overdue = self
            .monitors
            .iter()
            .any(|monitor| monitor.is_overdue_at().is_some_and(|at| at <= now));

        if !self.is_ours || !is_one_overdue {
            return false;
        }

        let before = self.monitors.len();
        let mut kept = Vec::new();
        let mut has_darkened = false;

        for mut monitor in mem::take(&mut self.monitors) {
            let is_let_be = !self.is_ours || self.darkened.contains(monitor.name());

            if is_let_be || !monitor.was_never_shown(now) {
                kept.push(monitor);
                continue;
            }

            tracing::warn!(
                screen = monitor.name(),
                "the card never said that a picture was shown, and the screen is lit anew"
            );

            match monitor.darken() {
                Ok(()) => has_darkened = true,

                Err(Error::Kms(error)) if error.is_for_want_of_the_screen() => {
                    self.is_ours = false;
                    kept.push(monitor);
                    continue;
                }

                Err(error) => tracing::warn!(
                    screen = monitor.name(),
                    error = &error as &dyn std::error::Error,
                    "a screen does not go dark"
                ),
            }

            let loses_all_the_time = self
                .failures
                .entry(monitor.name().to_owned())
                .or_default()
                .are_too_many(now);

            if !loses_all_the_time {
                kept.push(monitor);
                continue;
            }

            tracing::warn!(
                screen = monitor.name(),
                "a screen that loses its pictures again and again stays dark"
            );
            refuse(
                self.refused.entry(monitor.name().to_owned()).or_default(),
                monitor.output().mode(),
                &monitor.output().connector.modes,
                false,
            );
            self.may_still_be_read.extend(monitor.all_lent());
            self.looks_again = true;
        }

        self.monitors = kept;

        if !self.is_ours {
            self.was_given_up();
        } else if self.monitors.len() < before {
            self.clear_tries = 0;
            self.clear();
        }

        has_darkened
    }

    fn hear_of_the_light(&mut self, shell: &Shell, now: Duration) {
        let turns = self.lights.hear(now);

        if turns.is_empty() {
            return;
        }

        let laid = shell.laid(Subject::AllAsItMoves);

        for monitor in &mut self.monitors {
            let (room, screen) = (monitor.room(), shell.area_of(&monitor.stage.of));
            let is_drawn = |surface| {
                monitor.raising().surface() != Some(surface)
                    && laid.iter().any(|laid| {
                        shows_a_picture(laid, screen)
                            .is_some_and(|placed| placed.surface == surface)
                    })
            };

            let is_seen = turns.iter().any(|turn| {
                looks_otherwise(turn.before, turn.after, room) && is_drawn(turn.surface)
            });

            if is_seen {
                monitor.has_changed();
            }
        }
    }

    fn measure_the_light(
        &mut self,
        monitor: &Monitor,
        shell: &Shell,
        (laid, scene): (&LaidOnce, &Scene),
        now: Duration,
    ) {
        if self.lights.knows_nothing() && !shell.leaves_light_unsaid() {
            return;
        }

        let (room, screen) = (monitor.room(), shell.area_of(&monitor.stage.of));

        for laid in laid.on(shell) {
            let Some(placed) = shows_a_picture(laid, screen) else {
                continue;
            };
            let surface = placed.surface;

            if monitor.raising().surface() == Some(surface) {
                continue;
            }

            let (Some(kept), Some(seen)) = (self.kept.get(&surface), shell.seen_of(surface)) else {
                continue;
            };

            if !scene.shows(&kept.picture) {
                continue;
            }

            let shown = lights::Shown {
                surface,
                number: kept.number,
                picture: &kept.picture,
                seen,
                written: written_in(placed),
            };

            self.lights.show(&shown, room, now);
        }
    }

    fn draw_ahead_on(
        &mut self,
        monitor: &mut Monitor,
        shell: &mut Shell,
        pointed: Option<&Pointed>,
        now: Duration,
    ) -> Result<()> {
        let is_above = monitor.is_whole_without_the_pointer(pointed);
        let drawn_in = pointed.filter(|_| !is_above);

        shell.draws_what_is_seen_at(Some(monitor.rhythm.next_beat(now)));

        let laid = LaidOnce::default();
        let is_left_to_the_flip = drawn_in.is_none()
            && self.shown_as_it_is(monitor, shell, pointed).is_some()
            || self.has_one_to_raise(
                monitor,
                (shell, &laid),
                PointerOver { pointed, drawn_in },
                now,
            )
            || !monitor.has_a_third_image(now);

        if is_left_to_the_flip {
            monitor.leaves_the_next_to_the_flip();
            return Ok(());
        }

        let scene = self.scene_on(monitor, (shell, &laid), drawn_in);

        monitor.draw_ahead(
            &scene,
            shell.due_on(monitor.name()),
            drawn_in.is_some(),
            now,
        )?;
        self.measure_the_light(monitor, shell, (&laid, &scene), now);
        Ok(())
    }

    fn draw_on(
        &mut self,
        monitor: &mut Monitor,
        shell: &mut Shell,
        pointed: Option<&Pointed>,
        now: Duration,
    ) -> Result<()> {
        if monitor.is_without_an_easel() {
            monitor.is_drawn_by(&self.renderer)?;
        }

        if monitor.has_one_waiting() {
            monitor.draw(Some(Whole::DrawnBefore), Raise::AsBefore, pointed, now)?;
            return Ok(());
        }

        let needs_the_whole = monitor.needs_the_whole(pointed);

        if !needs_the_whole
            && !monitor.is_the_raised_stale()
            && monitor.draw(None, Raise::AsBefore, pointed, now)? == Course::Taken
        {
            monitor.answer_the_cursors(shell.due_of_the_cursors_on(monitor.name()), now);
            return Ok(());
        }

        let is_above = monitor.is_whole_without_the_pointer(pointed);

        monitor.wait_with(shell.due_on(monitor.name()));

        if (is_above || pointed.is_none())
            && let Some(theirs) = self.shown_as_it_is(monitor, shell, pointed)
            && monitor.takes_whole(&theirs)
        {
            let drawn = theirs
                .lender
                .drawn()
                .filter(|_| monitor.spot_to_ask(&theirs).is_none())
                .map(|drawn| drawn.number);
            let surface = theirs.surface;

            match monitor.draw(Some(Whole::AsItIs(theirs)), Raise::Nothing, pointed, now)? {
                Course::Taken => {
                    self.lights.forget(surface);
                    return Ok(());
                }

                Course::Refused => {
                    if let Some(drawn) = drawn {
                        self.as_they_are.insert(drawn, None);
                    }
                }
            }
        }

        shell.draws_what_is_seen_at(Some(monitor.rhythm.next_beat(now)));

        let drawn_in = pointed.filter(|_| !is_above);
        let laid = LaidOnce::default();

        let raised = self
            .raised_on(
                monitor,
                (shell, &laid),
                PointerOver { pointed, drawn_in },
                now,
            )
            .map(|up| {
                let is_drawn_beneath = needs_the_whole || !monitor.raising().needs_no_drawing(&up);

                (up, is_drawn_beneath)
            });

        let mut last_drawn = None;

        drawn_in_order(raised, |is_drawn, raise| {
            let scene = is_drawn.then(|| self.scene_on(monitor, (shell, &laid), drawn_in));
            let course = monitor.draw(scene.as_ref().map(Whole::Drawn), raise, pointed, now);

            last_drawn = scene.or(last_drawn.take());
            course
        })?;

        if let Some(surface) = monitor.raising().surface() {
            self.lights.forget(surface);
        }

        if let Some(scene) = last_drawn {
            self.measure_the_light(monitor, shell, (&laid, &scene), now);
        }

        Ok(())
    }

    fn raised_on(
        &mut self,
        monitor: &mut Monitor,
        (shell, laid): (&mut Shell, &LaidOnce),
        pointer: PointerOver<'_>,
        now: Duration,
    ) -> Option<Up<AsItIs>> {
        let Chosen {
            surface,
            lender,
            spot,
            way,
        } = self.chosen_to_raise(monitor, (shell, laid), pointer, now)?;

        shell.shows_above(
            monitor.name(),
            taken_of(&monitor.output().taken_above, Some(&way)),
        );
        shell.may_be_raised(monitor.name(), surface);

        let drawn = lender.drawn()?;
        let picture = self
            .to_raise
            .entry(drawn.number)
            .or_insert_with(|| {
                monitor
                    .output()
                    .picture_to_raise(&drawn.memory)
                    .ok()
                    .map(Rc::new)
            })
            .clone()?;
        let lent = AsItIs {
            surface,
            picture,
            lender,
            recoloured: way.recoloured(),
        };

        monitor
            .may_raise(spot, &lent, (self.paces.get(&surface)?, now))
            .then_some(Up {
                surface,
                spot,
                lent,
            })
    }

    fn has_one_to_raise(
        &self,
        monitor: &Monitor,
        (shell, laid): (&Shell, &LaidOnce),
        pointer: PointerOver<'_>,
        now: Duration,
    ) -> bool {
        self.chosen_to_raise(monitor, (shell, laid), pointer, now)
            .is_some_and(|Chosen { lender, spot, .. }| {
                let is_refused = lender
                    .drawn()
                    .and_then(|drawn| self.to_raise.get(&drawn.number))
                    .is_some_and(Option::is_none);

                !is_refused && !monitor.raising().has_refused(&spot)
            })
    }

    fn chosen_to_raise(
        &self,
        monitor: &Monitor,
        (shell, laid): (&Shell, &LaidOnce),
        pointer: PointerOver<'_>,
        now: Duration,
    ) -> Option<Chosen> {
        let is_at_rest = monitor.can_raise()
            && monitor.stage.area.size == monitor.size()
            && self.may_anything_be_raised(monitor, now)
            && shell.is_at_rest_on(&monitor.stage.of);

        if !is_at_rest {
            return None;
        }

        let open = in_the_open(
            &self.layers_on(monitor, shell, laid.on(shell)),
            monitor.size(),
            pointer.drawn_in.map(|pointed| pointed.area),
        );
        let (surface, area) =
            monitor
                .raising()
                .chosen(&open, |surface| self.paces.get(&surface), now)?;

        let lender = self.kept.get(&surface)?.attached.clone()?;
        let drawn = lender.drawn()?;
        let way = monitor
            .way_of(Level::Above, &shell.colours_of(surface)?)
            .filter(|way| way.takes(drawn.memory.format))?;

        let would_recolour_the_pointer = matches!(way, Way::Recoloured(_))
            && monitor.output().recolours_the_pointer()
            && pointer
                .pointed
                .is_some_and(|pointed| pointed.area.meets(&area));

        if would_recolour_the_pointer {
            return None;
        }

        let spot = Spot::of(&drawn.memory, area).in_colours(way.as_recoloured());

        Some(Chosen {
            surface,
            spot,
            way,
            lender,
        })
    }

    fn may_anything_be_raised(&self, monitor: &Monitor, now: Duration) -> bool {
        monitor.raising().surface().is_some() || self.paces.values().any(|pace| pace.is_lively(now))
    }

    fn layers_on(&self, monitor: &Monitor, shell: &Shell, laid: &[Laid]) -> Vec<Layer> {
        let stage = &monitor.stage;
        let screen = shell.area_of(&stage.of).unwrap_or_default();
        let whole_pixels = |length: f64| (length * stage.scale.factor()).ceil() as i32;

        let layer = |area| Layer {
            area: in_pixels(stage, screen, area),
            covers: Covers::All,
            rounded: None,
            raises: None,
        };

        laid.iter()
            .map(|laid| match laid {
                Laid::Plate(plate) => layer(plate.area),

                Laid::Picture(placed) if placed.piece == Piece::Line => Layer {
                    covers: Covers::ItsEdge {
                        thickness: whole_pixels(1.0) + 1,
                    },
                    ..layer(placed.area)
                },

                Laid::Picture(placed) => {
                    let plain = layer(placed.area);

                    Layer {
                        area: shown_at(shell, placed, stage.scale, plain.area),
                        rounded: placed
                            .round
                            .filter(|round| round.corner > 0.0)
                            .map(|round| Rounded {
                                area: in_pixels(stage, screen, round.area),
                                corner: whole_pixels(f64::from(round.corner)),
                            }),
                        raises: self
                            .may_be_shown_as_it_is(monitor, shell, placed)
                            .then_some(placed.surface),
                        ..plain
                    }
                }
            })
            .collect()
    }

    fn may_be_shown_as_it_is(&self, monitor: &Monitor, shell: &Shell, placed: &Placed) -> bool {
        let is_plain = placed.piece == Piece::Picture
            && placed.seen == Seen::WHOLE
            && placed.opacity >= 1.0
            && !placed.is_a_miniature
            && !placed.is_former;
        let is_lent = self
            .kept
            .get(&placed.surface)
            .is_some_and(|kept| kept.attached.is_some());
        let screen = monitor.described();

        is_plain
            && is_lent
            && placed.stored.is_as_a_screen_takes_it()
            && !placed.colours.is_said_to_be_brighter_than(&screen)
            && monitor.way_of(Level::Above, &placed.colours).is_some()
            && shell.is_an_opaque_window(placed.surface)
    }

    fn shown_as_it_is(
        &mut self,
        monitor: &Monitor,
        shell: &Shell,
        pointed: Option<&Pointed>,
    ) -> Option<AsItIs> {
        let stage = &monitor.stage;
        let filling = shell
            .what_fills(&stage.of)
            .filter(|_| stage.area.size == monitor.size())?;

        let (written, screen) = (shell.colours_of(filling)?, monitor.described());

        let is_too_bright = shell.haste_of(filling) == Haste::AtTheBeat
            && written.is_said_to_be_brighter_than(&screen);

        let is_as_taken = shell.stored_of(filling)?.is_as_a_screen_takes_it();

        if is_too_bright || !is_as_taken {
            return None;
        }

        let lender = self.kept.get(&filling)?.attached.clone()?;
        let drawn = lender.drawn()?;
        let recoloured = monitor
            .way_of(Level::Screen, &written)
            .filter(|way| way.takes(drawn.memory.format))?
            .recoloured();
        let would_recolour_the_pointer =
            recoloured.is_some() && pointed.is_some() && monitor.output().recolours_the_pointer();

        if would_recolour_the_pointer {
            return None;
        }

        let whole = Rect {
            size: monitor.output().size(),
            ..Rect::default()
        };

        let spot = Spot::of(&drawn.memory, whole).in_colours(recoloured.as_ref());

        if !monitor.may_fill_with(&spot) {
            return None;
        }

        let picture = self
            .as_they_are
            .entry(drawn.number)
            .or_insert_with(|| {
                monitor
                    .output()
                    .picture_of_another(&drawn.memory)
                    .ok()
                    .map(Rc::new)
            })
            .clone()?;

        Some(AsItIs {
            surface: filling,
            picture,
            lender,
            recoloured,
        })
    }

    pub fn hear_flips(&mut self, mut measures: Option<&mut Measures>) -> Result<()> {
        for flip in self.card.flips()? {
            for monitor in &mut self.monitors {
                if monitor.crtc() == flip.crtc
                    && let Some(frame) = monitor.was_shown(flip.at)
                    && let Some(measures) = &mut measures
                {
                    measures.was_shown(monitor.name(), frame, flip.at);
                }
            }
        }

        Ok(())
    }

    fn scene_on(
        &self,
        monitor: &Monitor,
        (shell, laid): (&Shell, &LaidOnce),
        pointed: Option<&Pointed>,
    ) -> Scene {
        let whole = View {
            screen: monitor.name().to_owned(),
            area: Rect {
                size: monitor.size(),
                ..Rect::default()
            },
            subject: Subject::AllAsItMoves,
            is_for_others: false,
        };

        let frames = shell.frames_on(monitor.name());
        let controls = shell.controls_on(monitor.name());
        let flash = shell.flash_on(monitor.name());

        self.scene_of(
            monitor,
            shell,
            (laid.on(shell), pointed),
            Overlays {
                frames: &frames,
                controls: &controls,
                flash,
            },
            &whole,
        )
    }

    fn scene_of(
        &self,
        monitor: &Monitor,
        shell: &Shell,
        (laid, pointed): (&[Laid], Option<&Pointed>),
        overlays: Overlays<'_>,
        view: &View,
    ) -> Scene {
        if view.subject == Subject::Pointer {
            return scene_of_the_pointer(pointed, view.area);
        }

        let mut scene = if view.subject.is_shown_alone() {
            let mut scene = Scene::default();

            scene.framed = Some(Framed::see_through(view.area.size));
            scene
        } else {
            monitor.ground()
        };
        let stage = &monitor.stage;
        let screen = shell.area_of(&stage.of).unwrap_or_default();
        let scale = stage.scale;
        let moved = |area: Rect| Rect {
            origin: Point {
                x: area.origin.x.saturating_sub(view.area.origin.x),
                y: area.origin.y.saturating_sub(view.area.origin.y),
            },
            ..area
        };

        let in_pixels = |area: Rect| in_pixels(stage, screen, area);

        for laid in laid {
            let placed = match laid {
                Laid::Picture(placed) => **placed,

                Laid::Plate(Plate {
                    fill: Fill::Title(frame),
                    ..
                }) if view.is_for_others && shell.is_kept_from_captures(*frame)
                    || self.has_nothing_of(*frame, shell) =>
                {
                    continue;
                }

                Laid::Plate(Plate {
                    fill: Fill::Switcher,
                    ..
                }) => {
                    self.titles.draw_the_switcher(
                        (shell, self.renderer.letters()),
                        |area| moved(in_pixels(area)),
                        &Manner {
                            scale,
                            glass: Some(*shell.glass()).filter(|glass| {
                                glass.is_behind(Pane::Search) && !monitor.trouble.is_without_blur()
                            }),
                            is_for_others: view.is_for_others,
                        },
                        &mut scene,
                    );
                    continue;
                }

                Laid::Plate(Plate {
                    fill: Fill::Press, ..
                }) => {
                    self.titles.draw_the_press(
                        (shell, self.renderer.letters()),
                        |area| moved(in_pixels(area)),
                        scale,
                        &mut scene,
                    );
                    continue;
                }

                Laid::Plate(plate) => {
                    self.titles.draw_a_plate(
                        plate,
                        (shell, self.renderer.letters()),
                        (moved(in_pixels(plate.area)), scale),
                        &mut scene,
                    );
                    continue;
                }
            };

            let on_screen = |area: Rect| moved(in_pixels(area));
            let Placed {
                surface,
                area,
                seen,
                opacity,
                stored,
                piece,
                round,
                ..
            } = placed;
            let is_a_shadow_from_another_screen =
                piece == Piece::Shadow && round.is_some_and(|round| !round.area.meets(&screen));

            if is_a_shadow_from_another_screen || self.has_nothing_of(surface, shell) {
                continue;
            }

            let cut = round.map(|round| {
                let of_all = if piece == Piece::Picture {
                    1.0
                } else {
                    opacity
                };

                cut_of(round, on_screen(round.area), scale, of_all)
            });

            scene.round(cut);

            if view.is_for_others && piece != Piece::Shadow && shell.is_kept_from_captures(surface)
            {
                scene.quad(Quad {
                    area: on_screen(area),
                    colour: Rgba {
                        red: 0,
                        green: 0,
                        blue: 0,
                        alpha: (opacity * 255.0).round() as u8,
                    },
                    corner: 0,
                });
                continue;
            }

            if let (true, Some(round)) = (piece != Piece::Picture, round) {
                self.titles.draw(
                    &placed,
                    (shell, self.renderer.letters()),
                    (on_screen(area), on_screen(round.area), scale),
                    &mut scene,
                );
            } else if let Some(kept) = self.kept.get(&surface) {
                let is_blurred_behind = !view.subject.is_shown_alone()
                    && !placed.is_a_miniature
                    && !placed.is_former
                    && !monitor.trouble.is_without_blur();

                if is_blurred_behind && let Some(behind) = shell.blurred_behind(surface) {
                    blur_behind(
                        behind,
                        &placed,
                        (cut, scale),
                        shell.glass(),
                        on_screen,
                        &mut scene,
                    );
                }

                let former = self.former.get(&surface).filter(|_| placed.is_former);
                let shown = if former.is_none() {
                    shown_at(shell, &placed, scale, in_pixels(area))
                } else {
                    in_pixels(area)
                };

                scene.image(Image {
                    area: moved(shown),
                    seen,
                    picture: former.unwrap_or(&kept.picture).clone(),
                    opacity,
                    colours: self.lights.colours_of(surface, written_in(&placed)),
                    stored,
                    is_opaque: former.is_none() && shell.hides_what_is_below(surface),
                });
            }
        }

        scene.round(None);

        for (part, opacity) in overlays.frames {
            self.titles.frame_a_film(
                (*part, view.area.size),
                *opacity,
                (shell, self.renderer.letters()),
                scale,
                &mut scene,
            );
        }

        for control in overlays.controls {
            self.titles.draw_a_control(
                control,
                self.renderer.letters(),
                (moved(in_pixels(control.area)), scale),
                &mut scene,
            );
        }

        if let Some(flash) = overlays.flash {
            draw_flash(flash, self.titles.wear().text, scale, &mut scene);
        }

        if let Some(pointed) = pointed {
            let image = pointed.image();

            scene.image(Image {
                area: moved(image.area),
                ..image
            });
        }

        stage.darken_around(monitor.size(), view.area.origin, &mut scene);
        scene.leave_out_what_is_hidden(view.area.size);
        scene
    }

    fn pointed_on(&self, monitor: &mut Monitor, shell: &Shell, now: Duration) -> Option<Pointed> {
        monitor.shapes.rests();

        let Pointer {
            exactly_at: [x, y],
            look,
            larger_by,
            rested,
            is_where_the_input_said,
            ..
        } = shell.pointer()?;
        let screen = shell.area_of(&monitor.stage.of)?;
        let scale = monitor.stage.scale;

        let Shaped {
            number,
            picture,
            tip,
            size,
            seen,
            colours,
            stored,
        } = match look {
            Look::Nothing => return None,

            Look::Shape(_) | Look::Surface { .. }
                if let Some(share) = rested.filter(|_| larger_by <= 1.0) =>
            {
                let shape = match look {
                    Look::Shape(shape) => shape,
                    _ => Shape::Default,
                };

                monitor.shapes.ringed(shape, share, &self.renderer).ok()?
            }

            Look::Surface { .. } if larger_by > 1.0 => monitor
                .shapes
                .shaped(Shape::Default, larger_by, now, &self.renderer)
                .ok()?,

            Look::Shape(shape) => monitor
                .shapes
                .shaped(shape, larger_by, now, &self.renderer)
                .ok()?,

            Look::Surface { surface, tip } => {
                let kept = self.kept.get(&surface)?;

                Shaped {
                    number: kept.number,
                    picture: kept.picture.clone(),
                    tip: shell.tip_as_drawn(surface, tip, scale),
                    size: shell.size_as_drawn(surface, scale)?,
                    seen: shell.seen_of(surface)?,
                    colours: shell.colours_of(surface)?,
                    stored: shell.stored_of(surface)?,
                }
            }
        };
        let pixel = |place: f64, start: i32, tip: i32| {
            let pixel = ((place - f64::from(start)) * scale.factor()).round() as i32;

            pixel.saturating_sub(tip)
        };

        let area = monitor.stage.placed(Rect {
            origin: Point {
                x: pixel(x, screen.origin.x, tip.x),
                y: pixel(y, screen.origin.y, tip.y),
            },
            size,
        });

        if area.is_empty() || !area.meets(&monitor.stage.area) {
            monitor.shapes.rests();
            return None;
        }

        Some(Pointed {
            number,
            area,
            tip,
            is_where_the_input_said,
            seen,
            picture,
            colours,
            stored,
        })
    }

    pub fn find_the_screens(&self, wishes: &Wishes) -> Result<Found> {
        Ok(found_on(&self.card, wishes, &self.refused)?)
    }

    pub fn take_up(&mut self, found: Found, wishes: &Wishes) -> bool {
        let Found {
            outputs,
            dark,
            headsets,
        } = found;
        let mut before = mem::take(&mut self.monitors);
        let mut has_changed = false;
        let mut unset = Vec::new();

        for output in outputs {
            let known = before.iter().position(|monitor| {
                monitor.output().is_the_same_as(&output) && monitor.is_as_wished(wishes)
            });

            if let Some(at) = known {
                self.monitors.push(before.remove(at));
            } else {
                has_changed = true;

                match monitor_on(output, &self.renderer, wishes, !self.are_all_in_eight_bits) {
                    Ok(monitor) => self.monitors.push(monitor),
                    Err(screen) => unset.push(*screen),
                }
            }
        }

        for gone in &before {
            tracing::info!(screen = gone.name(), "a screen is gone");
        }

        has_changed |= !before.is_empty() || self.dark != dark;
        self.dark = dark;
        self.headsets = headsets;
        self.forget_the_refused_of_those_unplugged(&unset);
        self.tries_other_modes(unset);
        drop(before);

        if has_changed {
            self.from_others.looks_again();
            self.as_they_are.clear();
            self.to_raise.clear();
            self.clear_tries = 0;
            self.clear();
        } else if self.needs_clear {
            self.clear();
        }

        has_changed
    }

    fn tries_other_modes(&mut self, unset: Vec<Unset>) {
        for Unset {
            connector,
            mode,
            error,
        } in unset
        {
            if error.is_for_want_of_memory() {
                self.is_short_of_room(Some(&error));
                self.has_one_unlit_for_want = true;
            }

            if !error.may_be_of_the_mode() {
                continue;
            }

            refuse(
                self.refused.entry(connector.name).or_default(),
                mode,
                &connector.modes,
                true,
            );
            self.looks_again = true;
        }
    }

    fn forget_the_refused_of_those_unplugged(&mut self, unset: &[Unset]) {
        let here: HashSet<&str> = self
            .monitors
            .iter()
            .map(Monitor::name)
            .chain(self.dark.iter().map(|dark| dark.name.as_str()))
            .chain(unset.iter().map(|screen| screen.connector.name.as_str()))
            .collect();

        self.refused.retain(|name, _| here.contains(name.as_str()));
        self.failures.retain(|name, _| here.contains(name.as_str()));
    }

    pub fn has_room_for_the_dark(&mut self) {
        self.looks_again |= !self.dark.is_empty();
    }

    pub const fn has_to_be_cleared(&mut self) {
        self.needs_clear = true;
        self.looks_again = true;
    }

    pub fn looks_again(&mut self) -> bool {
        mem::take(&mut self.looks_again)
    }

    pub fn forgets_what_was_refused(&mut self) {
        self.refused.clear();
        self.failures.clear();
    }

    pub fn heads(&self) -> impl Iterator<Item = Head> {
        self.monitors
            .iter()
            .map(|monitor| head_of(&monitor.output().connector, Some(monitor.head())))
            .chain(self.dark.iter().map(|dark| head_of(dark, None)))
    }

    fn clear(&mut self) {
        let outputs: Vec<_> = self.monitors.iter().map(Monitor::output).collect();
        let outcome = self.card.clear_for(&outputs);

        match after_clear(&outcome, self.clear_tries) {
            AfterClear::Cleared => {
                self.is_ours = true;
                self.clear_tries = 0;
                self.needs_clear = false;
                self.may_still_be_read.clear();
            }

            AfterClear::GivenUp => {
                self.clear_tries = 0;
                self.needs_clear = false;
                self.was_given_up();
            }

            AfterClear::TryAgain => {
                if let Err(error) = &outcome {
                    tracing::warn!(
                        error = error as &dyn std::error::Error,
                        "what the card showed before is not cleared yet"
                    );
                }

                self.is_ours = true;
                self.clear_tries += 1;
                self.needs_clear = true;
                self.looks_again = true;
            }

            AfterClear::LetBe => {
                if let Err(error) = &outcome {
                    tracing::warn!(
                        error = error as &dyn std::error::Error,
                        "what the card showed before stays"
                    );
                }

                self.is_ours = true;
                self.needs_clear = false;
            }
        }
    }

    fn over(taken: Taken, path: &Path, wishes: &Wishes) -> Result<Self> {
        let card = Card::given(path, taken.fd);
        let Found {
            outputs,
            dark,
            headsets,
        } = found_on(&card, wishes, &HashMap::new())?;
        let number = card.number()?;
        let renderer = Renderer::open_at(Some(number), SCREENS_ARE_DRAWN_AT)?;
        let mut monitors = Vec::new();
        let mut unset = Vec::new();

        tracing::info!(
            card = %path.display(),
            adapter = renderer.adapter().name,
            queue = ?renderer.standing(),
            "a graphics card is taken"
        );

        for output in outputs {
            match monitor_on(output, &renderer, wishes, true) {
                Ok(monitor) => monitors.push(monitor),
                Err(screen) => unset.push(*screen),
            }
        }

        let mut graphics = Self {
            id: taken.id,
            card,
            monitors,
            number,
            headsets,
            may_a_lease_be_over: true,
            titles: Titles::of(wishes.head.clone(), renderer.letters()),
            lights: lights_of(&renderer),
            readable: renderer.layouts().into_iter().collect(),
            renderer,
            kept: HashMap::new(),
            former: HashMap::new(),
            imported: HashMap::new(),
            as_they_are: HashMap::new(),
            to_raise: HashMap::new(),
            paces: HashMap::new(),
            captures: Captures::default(),
            dark,
            refused: HashMap::new(),
            failures: HashMap::new(),
            looks_again: false,
            needs_clear: false,
            clear_tries: 0,
            is_ours: false,
            darkened: HashSet::new(),
            last_number: 0,
            is_lost: false,
            reopening: None,
            missed: HashMap::new(),
            warned_of: HashSet::new(),
            room: Trouble::default(),
            has_one_unlit_for_want: false,
            parcels: Parcels::default(),
            from_others: FromOthers::default(),
            copies: HashMap::new(),
            may_still_be_read: Vec::new(),
            failed_with: None,
            are_all_in_eight_bits: false,
        };

        graphics.tries_other_modes(unset);

        if taken.is_active {
            graphics.came_back();
        }

        Ok(graphics)
    }
}

fn all_carried_of(
    kept: &HashMap<SurfaceId, Kept>,
) -> impl Iterator<Item = (SurfaceId, &Rc<Attached>)> {
    kept.iter()
        .filter_map(|(surface, kept)| Some((*surface, &kept.carried.as_ref()?.attached)))
}

fn imported_by(
    renderer: &Renderer,
    readable: &HashSet<Layout>,
    memory: &DmaBuf,
) -> Result<Picture> {
    let layout = Layout {
        format: memory.format,
        modifier: memory.modifier,
        planes: memory.planes.len() as u32,
    };

    if !readable.contains(&layout) {
        return Err(Error::LayoutNotRead {
            format: layout.format,
            modifier: layout.modifier,
        });
    }

    Ok(renderer.imported(memory)?)
}

fn lights_of(renderer: &Renderer) -> Lights<Meter> {
    let meter = renderer.meter().inspect_err(|error| {
        tracing::warn!(
            error = error as &dyn std::error::Error,
            "the light of pictures that do not say it is not measured"
        );
    });

    Lights::measured_by(meter.ok())
}

const fn written_in(placed: &Placed) -> lights::Written {
    lights::Written {
        colours: placed.colours,
        stored: placed.stored,
    }
}

#[derive(Clone, Copy)]
struct Overlays<'a> {
    frames: &'a [(Rect, f32)],
    controls: &'a [SeenControl],
    flash: Option<Flashed>,
}

impl Overlays<'_> {
    const NONE: Self = Self {
        frames: &[],
        controls: &[],
        flash: None,
    };
}

fn draw_flash(flash: Flashed, text: Rgb, scale: Scale, scene: &mut Scene) {
    const BORDER: i32 = 6;

    let alpha = (flash.opacity.clamp(0.0, 0.5) * 255.0).round() as u8;

    if alpha == 0 || flash.area.size.width <= 0 || flash.area.size.height <= 0 {
        return;
    }

    let colour = Rgba {
        red: text.red,
        green: text.green,
        blue: text.blue,
        alpha,
    };

    if !flash.is_still {
        scene.quad(Quad {
            area: flash.area,
            colour,
            corner: u16::try_from(flash.corner.max(0)).unwrap_or(u16::MAX),
        });
        return;
    }

    let border = scale.to_physical(BORDER).max(2);
    let Rect {
        origin: Point { x, y },
        size: Size { width, height },
    } = flash.area;

    let across = border.min(width);
    let down = border.min(height);
    let middle = height.saturating_sub(2 * down);

    for edge in [
        Rect::new(x, y, width, down),
        Rect::new(x, y + height - down, width, down),
        Rect::new(x, y + down, across, middle),
        Rect::new(x + width - across, y + down, across, middle),
    ] {
        if edge.size.width > 0 && edge.size.height > 0 {
            scene.quad(Quad {
                area: edge,
                colour,
                corner: 0,
            });
        }
    }
}

fn scene_of_the_pointer(pointed: Option<&Pointed>, area: Rect) -> Scene {
    let mut scene = Scene::default();

    scene.framed = Some(Framed::see_through(area.size));

    if let Some(pointed) = pointed {
        let image = pointed.image();

        scene.image(Image {
            area: Rect {
                origin: Point {
                    x: image.area.origin.x.saturating_sub(area.origin.x),
                    y: image.area.origin.y.saturating_sub(area.origin.y),
                },
                ..image.area
            },
            ..image
        });
    }

    scene
}

fn shows_a_picture(laid: &Laid, screen: Option<Rect>) -> Option<&Placed> {
    match laid {
        Laid::Picture(placed) => Some(&**placed).filter(|placed| {
            placed.piece == Piece::Picture
                && !placed.is_former
                && screen.is_some_and(|screen| placed.area.meets(&screen))
        }),
        Laid::Plate(_) => None,
    }
}

fn in_pixels(stage: &Stage, screen: Rect, area: Rect) -> Rect {
    stage.placed(stage.scale.area(Rect {
        origin: Point {
            x: area.origin.x.saturating_sub(screen.origin.x),
            y: area.origin.y.saturating_sub(screen.origin.y),
        },
        size: area.size,
    }))
}

fn shown_at(shell: &Shell, placed: &Placed, scale: Scale, area: Rect) -> Rect {
    Rect {
        size: shell
            .pixels_as_drawn(placed.surface, placed.area.size, scale)
            .unwrap_or(area.size),
        ..area
    }
}

fn found_on(
    card: &Card,
    wishes: &Wishes,
    refused: &HashMap<String, Vec<Mode>>,
) -> kms::Result<Found> {
    card.outputs(&|connector| {
        let wished = wishes.on(&connector.name);
        let refused = refused.get(&connector.name).map_or(&[][..], Vec::as_slice);

        best_mode(&connector.modes, wished.mode, refused)
            .filter(|_| wished.is_on || wishes.lights_all)
    })
}

fn head_of(connector: &Connector, shown: Option<HeadShown>) -> Head {
    const MILLIHERTZ_IN_NANOS: u128 = 1_000_000_000_000;

    Head {
        name: connector.name.clone(),
        model: connector
            .edid
            .as_deref()
            .and_then(|edid| Edid::parsed(edid).ok())
            .and_then(|edid| edid.name),
        millimetres: connector.millimetres,
        modes: connector
            .modes
            .iter()
            .map(|mode| HeadMode {
                size: Size {
                    width: mode.width.into(),
                    height: mode.height.into(),
                },
                millihertz: MILLIHERTZ_IN_NANOS
                    .checked_div(mode.period.as_nanos())
                    .and_then(|millihertz| i32::try_from(millihertz).ok())
                    .unwrap_or_default(),
            })
            .collect(),
        shown,
    }
}

fn monitor_on(
    output: Output,
    renderer: &Renderer,
    wishes: &Wishes,
    may_be_deep: bool,
) -> std::result::Result<Monitor, Box<Unset>> {
    let connector = output.connector.clone();
    let mode = output.mode();

    match Monitor::on(output, renderer, wishes, may_be_deep) {
        Ok(monitor) => {
            tracing::info!(screen = connector.name, "a screen is found");
            Ok(monitor)
        }

        Err(error) => {
            tracing::warn!(
                screen = connector.name,
                ?mode,
                error = &error as &dyn std::error::Error,
                "a screen is not set up"
            );

            Err(Box::new(Unset {
                connector,
                mode,
                error,
            }))
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum GivenUp {
    Nothing,
    TenBitsOfTheOthers,
    Mode,
}

const fn given_up_for(
    has_to_change: bool,
    may_be_of_the_mode: bool,
    others_deep: usize,
) -> GivenUp {
    match (has_to_change, may_be_of_the_mode, others_deep) {
        (false, ..) => GivenUp::Nothing,
        (true, true, 1..) => GivenUp::TenBitsOfTheOthers,
        (true, ..) => GivenUp::Mode,
    }
}

fn refuse(refused: &mut Vec<Mode>, mode: Mode, modes: &[Mode], may_another_do: bool) {
    refused.push(mode);

    if refused.len() >= MOST_TRIES || !may_another_do {
        refused.clear();
        refused.extend_from_slice(modes);
    }
}

fn tell_of(monitor: &Monitor, shell: &mut Shell) {
    let raised = monitor
        .raising()
        .surface()
        .and_then(|raised| shell.colours_of(raised))
        .unwrap_or(Described::SRGB);
    let above = monitor.way_of(Level::Above, &raised);

    tell_what_fills(monitor, shell);
    shell.shows_above(
        monitor.name(),
        taken_of(&monitor.output().taken_above, above.as_ref()),
    );
    shell.shows_colours(monitor.name(), monitor.described());
}

fn tell_what_fills(monitor: &Monitor, shell: &mut Shell) {
    let written = shell
        .what_fills(&monitor.stage.of)
        .and_then(|filling| shell.colours_of(filling))
        .unwrap_or(Described::SRGB);
    let way = monitor.way_of(Level::Screen, &written);

    shell.shows_as_they_are(
        monitor.name(),
        taken_of(&monitor.output().taken_as_they_are, way.as_ref()),
    );
}

fn taken_of<'a>(
    layouts: &'a [(u32, u64)],
    way: Option<&'a Way>,
) -> impl Iterator<Item = (u32, u64)> + Clone + 'a {
    layouts
        .iter()
        .copied()
        .filter(move |(format, _)| way.is_some_and(|way| way.takes(*format)))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AfterClear {
    Cleared,
    GivenUp,
    TryAgain,
    LetBe,
}

fn after_clear(outcome: &kms::Result<()>, tries: usize) -> AfterClear {
    match outcome {
        Ok(()) => AfterClear::Cleared,
        Err(error) if error.is_for_want_of_the_screen() => AfterClear::GivenUp,
        Err(_) if tries < MOST_TRIES => AfterClear::TryAgain,
        Err(_) => AfterClear::LetBe,
    }
}

fn blur_behind(
    Behind { size, parts }: &Behind,
    placed: &Placed,
    (cut, scale): (Option<vde_render::Round>, Scale),
    glass: &Glass,
    on_screen: impl Fn(Rect) -> Rect,
    scene: &mut Scene,
) {
    let Placed { area, opacity, .. } = placed;
    let whole = placed.uncut.unwrap_or(*area);
    let along = |length: i32, of: i32, whole: i32| {
        (i64::from(length) * i64::from(of) / i64::from(whole.max(1))) as i32
    };

    let shown = |part: Rect| {
        let left = along(part.origin.x, whole.size.width, size.width);
        let top = along(part.origin.y, whole.size.height, size.height);

        Rect::new(
            whole.origin.x.saturating_add(left),
            whole.origin.y.saturating_add(top),
            along(part.right(), whole.size.width, size.width) - left,
            along(part.bottom(), whole.size.height, size.height) - top,
        )
    };

    let mut shape = scene.items().len();
    let mut last_around = None;

    for part in parts {
        let card = shown(part.area);

        let (Some(shows), Some(around)) =
            (card.shared_with(area), shown(part.around).shared_with(area))
        else {
            continue;
        };

        let card = on_screen(card);
        let own = (cut.is_none() && part.corner > 0).then(|| vde_render::Round {
            window: vde_widgets::Rect::new(
                card.origin.x as f32,
                card.origin.y as f32,
                card.size.width as f32,
                card.size.height as f32,
            ),
            corner: scale.to_physical(part.corner) as f32,
            opacity: 1.0,
        });

        if last_around.replace(part.around) != Some(part.around) {
            shape = scene.items().len();
        }

        scene.round(own.or(cut));
        scene.blurred(vde_render::Blurred {
            area: on_screen(shows),
            around: on_screen(around),
            shape,
            spread: (glass.spreads() * scale.factor()) as f32,
            grain: glass.grain(),
            opacity: vde_render::Blurred::share_while_it_fades(*opacity, glass.hides()),
        });
    }

    scene.round(cut);
}

#[cfg(test)]
mod tests {
    use std::{io, time::Duration};

    use vde_kms::{self as kms, Mode};
    use vde_pace::Refresh;

    use super::{Failures, Fate, GivenUp, MOST_TRIES, given_up_for, refuse};
    use crate::{error::Error as Failed, rhythm::Rhythm, shell::Haste};

    #[test]
    fn a_frame_that_cannot_be_drawn_is_missed_and_ends_nothing() {
        let drawn = Err(Failed::Render(vde_render::Error::NoCorrection));

        assert!(matches!(Fate::of(drawn), Fate::Missed(_)));
        assert!(matches!(Fate::of(Ok(())), Fate::Drawn));
    }

    #[test]
    fn a_card_without_memory_for_a_frame_keeps_its_screen_lit_and_another_refusal_darkens_it() {
        let refused = |kind: io::ErrorKind| {
            Fate::of(Err(Failed::Kms(kms::Error::Commit {
                path: "/dev/dri/card0".into(),
                source: kind.into(),
            })))
        };

        assert!(matches!(
            refused(io::ErrorKind::OutOfMemory),
            Fate::Missed(_)
        ));
        assert!(matches!(
            refused(io::ErrorKind::InvalidInput),
            Fate::Dark(_)
        ));
        assert!(matches!(
            refused(io::ErrorKind::PermissionDenied),
            Fate::TakenAway
        ));
    }

    #[test]
    fn a_screen_that_fails_again_and_again_is_not_lit_the_same_way_without_end() {
        let mut failures = Failures::default();

        let mut fails_at = |second| failures.are_too_many(Duration::from_secs(second));

        assert_eq!([1, 2, 3].map(&mut fails_at), [false; 3]);
        assert!(fails_at(4));
        assert!(!fails_at(100));
    }

    #[test]
    fn a_screen_that_loses_every_flip_is_lit_anew_thrice_and_then_stays_dark() {
        const COMES_WITHIN: Duration = Duration::from_secs(5);
        const STOOD_STILL_BY_THE_KERNEL: Duration = Duration::from_secs(20);

        let mut rhythm = Rhythm::new(
            Refresh::Fixed {
                period: Duration::from_millis(10),
            },
            Duration::ZERO,
        );
        let mut failures = Failures::default();
        let mut now = Duration::from_secs(1);

        let stays_dark = [(); MOST_TRIES].map(|()| {
            rhythm.starts(now);
            rhythm.begins(now, Haste::AtTheBeat);
            now += STOOD_STILL_BY_THE_KERNEL;
            rhythm.was_done(now);
            now = rhythm.is_overdue_at(Some(COMES_WITHIN)).unwrap();

            assert!(rhythm.was_never_shown(Some(COMES_WITHIN), now, || true));

            rhythm.was_taken_away();
            failures.are_too_many(now)
        });

        assert_eq!(stays_dark, [false, false, false, true]);
    }

    fn mode(width: u16) -> Mode {
        Mode {
            width,
            height: 1080,
            is_interlaced: false,
            hertz: 60,
            period: Duration::from_secs(1) / 60,
            blank: Duration::ZERO,
        }
    }

    #[test]
    fn a_screen_loses_its_mode_only_once_no_other_has_ten_bits_to_give_up() {
        assert_eq!(given_up_for(true, true, 2), GivenUp::TenBitsOfTheOthers);
        assert_eq!(given_up_for(true, true, 0), GivenUp::Mode);
        assert_eq!(given_up_for(true, false, 2), GivenUp::Mode);
        assert_eq!(given_up_for(false, true, 2), GivenUp::Nothing);
    }

    #[test]
    fn a_refused_mode_leaves_the_others_to_be_tried_a_bounded_number_of_times() {
        let modes: Vec<Mode> = (0..8).map(mode).collect();
        let mut refused = Vec::new();

        for (tried, mode) in modes.iter().take(MOST_TRIES - 1).enumerate() {
            refuse(&mut refused, *mode, &modes, true);

            assert_eq!(refused, modes[..=tried]);
        }

        refuse(&mut refused, modes[MOST_TRIES - 1], &modes, true);

        assert_eq!(refused, modes);

        let mut at_once = Vec::new();

        refuse(&mut at_once, modes[0], &modes, false);

        assert_eq!(at_once, modes);
    }

    #[cfg(not(feature = "nested"))]
    mod on_a_card {
        use std::{io, path::PathBuf};

        use vde_kms::Error;

        use super::super::{AfterClear, MOST_TRIES, after_clear};
        use crate::error::Error as Failed;

        fn refused(kind: io::ErrorKind) -> vde_kms::Result<()> {
            Err(Error::Commit {
                path: PathBuf::from("/dev/dri/card0"),
                source: io::Error::from(kind),
            })
        }

        #[test]
        fn a_screen_is_not_tried_in_another_mode_for_what_no_mode_could_help() {
            let kms = |kind| Failed::Kms(refused(kind).unwrap_err());

            assert!(Failed::NoRefresh.may_be_of_the_mode());
            assert!(kms(io::ErrorKind::InvalidInput).may_be_of_the_mode());
            assert!(!kms(io::ErrorKind::PermissionDenied).may_be_of_the_mode());
            assert!(!kms(io::ErrorKind::OutOfMemory).may_be_of_the_mode());
            assert!(Failed::Render(vde_render::Error::NoCorrection).may_be_of_the_mode());
            assert!(!Failed::NoCard.may_be_of_the_mode());
        }

        #[test]
        fn a_refused_clear_gives_up_only_for_want_of_the_screen_and_tries_a_bounded_number_of_times()
         {
            assert_eq!(after_clear(&Ok(()), 0), AfterClear::Cleared);
            assert_eq!(after_clear(&Ok(()), MOST_TRIES), AfterClear::Cleared);

            for tries in 0..=MOST_TRIES {
                assert_eq!(
                    after_clear(&refused(io::ErrorKind::PermissionDenied), tries),
                    AfterClear::GivenUp
                );
            }

            for tries in 0..MOST_TRIES {
                assert_eq!(
                    after_clear(&refused(io::ErrorKind::InvalidInput), tries),
                    AfterClear::TryAgain
                );
            }

            assert_eq!(
                after_clear(&refused(io::ErrorKind::InvalidInput), MOST_TRIES),
                AfterClear::LetBe
            );
        }
    }

    #[test]
    #[ignore = "draws with a graphics card and is looked at by a person"]
    fn the_flash_is_drawn_over_a_window_and_over_the_screen_in_both_themes() {
        use std::{fs, path::Path};

        use vde_color::Display;
        use vde_core::{Pixels, Rect, Rgba, Scale, Size};
        use vde_render::{Onto, Quad, Renderer, Scene};
        use vde_theme::{Appearance, Theme, Wear};

        use super::{Flashed, draw_flash};
        use crate::shell::flashing::PEAK;

        const INTO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/h/pictures");
        const SIZE: Size = Size {
            width: 800,
            height: 500,
        };

        fs::create_dir_all(INTO).unwrap();

        let renderer = Renderer::open_to_draw().unwrap();
        let solid = |rgb: vde_core::Rgb| Rgba {
            red: rgb.red,
            green: rgb.green,
            blue: rgb.blue,
            alpha: u8::MAX,
        };
        let window = Rect::new(160, 80, 480, 320);

        for (name, appearance) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
            let wear = Wear::of(Theme::of(appearance));

            for (which, flash) in [
                (
                    "window",
                    Flashed {
                        area: window,
                        opacity: PEAK,
                        corner: 12,
                        is_still: false,
                    },
                ),
                (
                    "screen",
                    Flashed {
                        area: Rect::new(0, 0, SIZE.width, SIZE.height),
                        opacity: PEAK,
                        corner: 0,
                        is_still: false,
                    },
                ),
            ] {
                let mut canvas = renderer
                    .canvas_to_read(Onto::plain(SIZE), &Display::SRGB)
                    .unwrap();
                let mut scene = Scene::default();

                scene.quad(Quad {
                    area: Rect::new(0, 0, SIZE.width, SIZE.height),
                    colour: solid(wear.floor),
                    corner: 0,
                });
                scene.quad(Quad {
                    area: window,
                    colour: solid(wear.ground),
                    corner: 12,
                });
                scene.quad(Quad {
                    area: Rect::new(window.origin.x, window.origin.y, window.size.width, 34),
                    colour: solid(wear.bar),
                    corner: 12,
                });
                scene.quad(Quad {
                    area: Rect::new(window.origin.x + 24, window.origin.y + 64, 220, 18),
                    colour: solid(wear.text),
                    corner: 4,
                });
                scene.quad(Quad {
                    area: Rect::new(window.origin.x + 24, window.origin.y + 98, 320, 12),
                    colour: solid(wear.faint),
                    corner: 4,
                });
                scene.quad(Quad {
                    area: Rect::new(window.origin.x + 360, window.origin.y + 268, 96, 28),
                    colour: solid(wear.accent),
                    corner: 7,
                });
                draw_flash(flash, wear.text, Scale::ONE, &mut scene);
                canvas.draw_to_read(&scene).unwrap();

                let pixels = Pixels {
                    size: SIZE,
                    bytes: canvas.read().unwrap().unwrap(),
                };
                let path = Path::new(INTO).join(format!("{name}-flash-{which}.ppm"));
                let mut written = format!("P6 {} {} 255\n", SIZE.width, SIZE.height).into_bytes();

                for [blue, green, red, _] in pixels.bytes.as_chunks::<4>().0 {
                    written.extend([red, green, blue]);
                }

                fs::write(path, written).unwrap();
            }
        }
    }
}
