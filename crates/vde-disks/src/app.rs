use std::{
    cell::RefCell,
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
    thread,
    time::{SystemTime, UNIX_EPOCH},
};

use vde_core::{Chord, Key, KeyEvent, Modifiers, Picture};
use vde_dates::Dates;
use vde_drives::{Deed, Disk, Error, Image, Move, Part, Readings, Speed, Verdict};
use vde_programs::{Dress, own_icons};
use vde_toolkit::{
    About, App, Command, Desk, Dialog, Element, Heeded, Input, Post, Steer, Stepping, Stroke,
    Towards, Visited,
    config::Settings,
    own_name,
    soft_graph::Kept,
    widgets::{Icon, Measure, Rect},
};
use vde_work::{Asked, Choosing, Rule, Sort, Wanted};

use crate::{
    acts::{OnADrive, OnAPart, Standing},
    asking::{Asks, Erase, Erasing},
    bench::{BENCH, Errand, Finished, Outcome, Seen, Underway},
    draft::{Draft, Stretch, stretches_of},
    history::History,
    listing::Order,
    measured::{Measured, Tested},
    moves,
    naming::{kind_of, part_called, told_of_an_errand, told_of_an_error, told_of_the_end},
    values::Value,
    view::{self, Hatched},
    words,
};

pub const SEARCH: &str = "search";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Drive,
    Health,
    Speed,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Period {
    Quarter,
    #[default]
    HalfAYear,
    Year,
}

type Visit = (Option<String>, Page);

#[derive(Clone, Debug)]
pub enum Source {
    Disk(Box<Disk>),
    Part(Box<Part>),
}

#[derive(Clone, Debug)]
pub enum Message {
    Icons(Option<Picture>, Option<Picture>),
    Seen(Arc<Seen>),
    Underway(Vec<Underway>),
    Finished(Finished),
    Measured(String, Speed),
    Readings(String, Readings),
    Remembered(History),
    MovesLeft(Vec<Move>),
    SpeedsKept(Measured),
    Chooses(String),
    ChoosesPiece(u64),
    Goes(Page),
    GoesOn(String, Page),
    Sorts(Order),
    Searches(String),
    TakesTheFirstFound,
    LooksForSomething,
    Drafts(Option<Box<Draft>>),
    Drags(Stroke),
    Steers(Steer),
    AsksOfTheDraft,
    PointsAtTheCurve(Stroke),
    LooksAtTheCurve(bool),
    ShowsTheProperties(Option<PathBuf>),
    LooksAtTheLast(Period),
    LooksAtTheValue(Value),
    Steps(Stepping),
    Asks(Box<Asks>),
    ShowsPassphrases,
    Does,
    NotNow,
    Begins(Box<Errand>),
    Stops(u64),
    SavesAnImage(Box<Source>),
    WritesAnImage(Box<Disk>),
    OpensAnImage,
    OpensInFiles(Box<Part>),
    Copies(String),
    CopiesWhatIsShown(String),
    Failed(String),
    TakesOutWhatIsChosen,
}

#[derive(Default)]
pub struct Disks {
    pub seen: Arc<Seen>,
    pub page: Page,
    visited: Visited<Visit>,
    pub width: f32,
    pub height: f32,
    pub asking: Option<Asks>,
    shows_passphrases: bool,
    pub history: History,
    pub moves_left: Vec<Move>,
    chosen: Option<String>,
    piece: Option<u64>,
    underway: Vec<Underway>,
    readings: HashMap<String, (u64, Readings)>,
    speeds: HashMap<String, Speed>,
    measured: Measured,
    pub order: Order,
    pub sought: String,
    is_looked_for: bool,
    pub draft: Option<Draft>,
    grabbed: Option<f32>,
    is_over_the_edge: bool,
    properties: Option<PathBuf>,
    pub period: Period,
    pub value: Option<Value>,
    pub pointed: Option<(f32, f32)>,
    graphs: RefCell<HashMap<String, Kept>>,
    hatches: RefCell<HashMap<(usize, bool), Hatched>>,
    pub dates: Dates,
    pub text_share: f32,
    icons: (Option<Picture>, Option<Picture>),
}

impl Period {
    pub const ALL: [Self; 3] = [Self::Quarter, Self::HalfAYear, Self::Year];

    pub const fn days(self) -> u16 {
        match self {
            Self::Quarter => 91,
            Self::HalfAYear => 182,
            Self::Year => 365,
        }
    }
}

impl Disks {
    fn place(&self) -> Visit {
        (self.disk().map(|disk| disk.id().to_owned()), self.page)
    }

    pub fn disk(&self) -> Option<&Disk> {
        self.chosen
            .as_deref()
            .and_then(|chosen| self.seen.disk(chosen))
            .or_else(|| self.seen.disks.first())
    }

    pub fn stretches<'a>(&self, disk: &'a Disk) -> Vec<Stretch<'a>> {
        stretches_of(disk, self.draft.as_ref())
    }

    pub fn stretch<'a>(&self, disk: &'a Disk) -> Option<Stretch<'a>> {
        let all = self.stretches(disk);

        if let Some(draft) = &self.draft {
            return all.into_iter().find(|stretch| {
                stretch
                    .part
                    .is_some_and(|part| part.device == draft.part().device)
            });
        }

        all.iter()
            .find(|stretch| Some(stretch.start) == self.piece)
            .or_else(|| {
                all.iter()
                    .filter(|stretch| !stretch.is_free())
                    .max_by_key(|stretch| stretch.size)
                    .or_else(|| all.first())
            })
            .copied()
    }

    pub fn standing(&self, disk: &Disk) -> Standing {
        Standing {
            is_busy: self.is_busy(disk),
            has_a_move_left: self.move_left_on(disk).is_some(),
            reads_at: self.speed_of(disk).and_then(Speed::reads_at),
        }
    }

    pub fn on_a_part(&self, disk: &Disk, part: &Part) -> OnAPart {
        OnAPart::of(&self.seen, disk, part, self.standing(disk))
    }

    pub fn is_folded(&self) -> bool {
        view::is_too_narrow_for_the_sidebar(self.width) && !self.is_looked_for
    }

    pub fn listed(&self) -> impl Iterator<Item = &Disk> {
        let of = |is_plugged_in: bool| {
            self.seen
                .disks
                .iter()
                .filter(move |disk| disk.is_plugged_in == is_plugged_in)
        };
        let sought = self.sought.trim().to_lowercase();

        of(false)
            .chain(of(true))
            .filter(move |disk| is_found(disk, &sought))
    }

    pub fn kept(&self, graph: &str) -> Kept {
        self.graphs
            .borrow_mut()
            .entry(graph.to_owned())
            .or_default()
            .clone()
    }

    pub fn hatched(&self, place: usize, is_low: bool) -> Hatched {
        self.hatches
            .borrow_mut()
            .entry((place, is_low))
            .or_default()
            .clone()
    }

    pub fn is_looked_at_narrowly(&self) -> bool {
        const LEAST: f32 = 600.0;

        self.room() / self.text_share.max(1.0) < LEAST
    }

    pub fn grown(&self, wide: f32) -> f32 {
        const GROWS_BY: f32 = 0.5;

        (wide * (1.0 + (self.text_share - 1.0).max(0.0) * GROWS_BY)).round()
    }

    pub fn as_wide_as_its_text(&self, wide: f32) -> f32 {
        (wide * self.text_share.max(1.0)).round()
    }

    pub fn room(&self) -> f32 {
        let sidebar = if self.is_folded() {
            view::FOLDED
        } else {
            self.grown(view::SIDEBAR)
        };

        self.width - sidebar - 2.0 * view::AROUND
    }

    pub fn underway_on(&self, disk: &Disk) -> impl Iterator<Item = &Underway> {
        self.underway
            .iter()
            .filter(|underway| underway.disk == disk.id())
    }

    pub fn is_busy(&self, disk: &Disk) -> bool {
        self.underway_on(disk).next().is_some()
    }

    pub fn move_left_on(&self, disk: &Disk) -> Option<&Move> {
        self.moves_left
            .iter()
            .find(|left| left.is_on(disk))
            .filter(|_| !self.is_busy(disk) && !disk.is_of_the_machine())
    }

    pub fn turns_what_begins_at_start(&self, disk: &Disk, part: &Part, wanted: bool) -> bool {
        let asked = told_of_an_errand(&Errand::Does(Deed::BeginsAtStart(
            Box::new(part.clone()),
            wanted,
        )));

        self.underway_on(disk)
            .any(|underway| underway.what == asked)
    }

    pub fn measures(&self, disk: &Disk) -> Option<u64> {
        let named = words::doing_measures(&disk.name);

        self.underway_on(disk)
            .find(|underway| underway.what == named)
            .map(|underway| underway.number)
    }

    pub fn readings_of(&self, disk: &Disk) -> Option<&Readings> {
        self.readings.get(disk.id()).map(|(_, readings)| readings)
    }

    pub fn speed_of(&self, disk: &Disk) -> Option<&Speed> {
        self.speeds
            .get(disk.id())
            .or_else(|| Some(&self.measured.of(disk).last()?.speed))
    }

    pub fn tests_of(&self, disk: &Disk) -> (Option<&Tested>, Option<&Tested>) {
        let kept = self.measured.of(disk);

        if self.speeds.contains_key(disk.id()) {
            (None, kept.last())
        } else {
            (kept.last(), kept.iter().rev().nth(1))
        }
    }

    pub fn used_of(&self, disk: &Disk) -> Option<(u64, u64)> {
        let used: Vec<u64> = disk
            .parts()
            .iter()
            .filter_map(|part| Some(self.seen.used.get(&part.device)?.0))
            .collect();

        (!used.is_empty()).then(|| (used.iter().sum(), disk.size))
    }

    pub fn verdict(&self, disk: &Disk) -> Option<Verdict> {
        let verdict = disk.health.as_ref()?.verdict;
        let is_worth_watching = self
            .readings_of(disk)
            .is_some_and(Readings::are_worth_watching);

        Some(if is_worth_watching {
            verdict.max(Verdict::Watch)
        } else {
            verdict
        })
    }

    fn reads_the_health(&mut self) {
        for disk in &self.seen.disks {
            let Some(health) = &disk.health else {
                continue;
            };
            let is_known = self
                .readings
                .get(disk.id())
                .is_some_and(|(looked_at, _)| *looked_at == health.looked_at);

            if !is_known {
                let before = self
                    .readings
                    .remove(disk.id())
                    .map(|(_, readings)| readings)
                    .unwrap_or_default();

                self.readings
                    .insert(disk.id().to_owned(), (health.looked_at, before));
                BENCH.reads_the_health_of(disk);
            }
        }
    }

    fn hears_of_the_end(&mut self, finished: &Finished, desk: &mut Desk<Message>) {
        match (&*finished.outcome, &finished.errand) {
            (Outcome::Failed(Error::WrongPassphrase), Errand::Does(Deed::Unlock(part, secret))) => {
                self.asking = Some(Asks::Unlocks {
                    part: part.clone(),
                    secret: secret.clone(),
                    is_wrong: true,
                });
            }

            (Outcome::Measured(speed), Errand::Measures(disk)) => {
                let at = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs();

                self.speeds.remove(disk.id());
                self.measured.gains(
                    disk,
                    Tested {
                        speed: speed.clone(),
                        at,
                    },
                );
            }

            (Outcome::Failed(_), Errand::Measures(disk)) => {
                self.speeds.remove(disk.id());
                self.says_how_it_ended(finished, desk);
            }

            _ => self.says_how_it_ended(finished, desk),
        }
    }

    fn says_how_it_ended(&self, finished: &Finished, desk: &mut Desk<Message>) {
        if let Some((title, body)) = told_of_the_end(finished) {
            desk.say(if body.is_empty() {
                title
            } else {
                format!("{title}. {body}")
            });
        }
    }

    fn leaves_what_was_begun(&mut self) {
        self.draft = None;
        self.grabbed = None;
        self.pointed = None;
    }

    fn steps(&mut self, by: isize) -> Heeded {
        let all: Vec<&str> = self.listed().map(Disk::id).collect();
        let Some(chosen) = self.disk().map(Disk::id) else {
            return Heeded::Not;
        };

        let at = all.iter().position(|disk| *disk == chosen).unwrap_or(0);
        let Some(next) = all.get(
            at.saturating_add_signed(by)
                .min(all.len().saturating_sub(1)),
        ) else {
            return Heeded::Not;
        };

        self.chosen = Some((*next).to_owned());
        self.piece = None;
        self.leaves_what_was_begun();
        Heeded::Anew
    }

    fn steps_among(&mut self, by: isize, is_in_the_table: bool) -> Heeded {
        let Some(disk) = self
            .disk()
            .filter(|_| self.page == Page::Drive && self.draft.is_none())
        else {
            return Heeded::Not;
        };
        let mut all = self.stretches(disk);

        if is_in_the_table {
            self.order.sorts(&mut all, &self.seen);
        }

        let chosen = self.stretch(disk).map(|stretch| stretch.start);
        let at = all
            .iter()
            .position(|stretch| Some(stretch.start) == chosen)
            .unwrap_or_default();
        let next = at
            .saturating_add_signed(by)
            .min(all.len().saturating_sub(1));

        self.piece = all.get(next).map(|stretch| stretch.start);
        Heeded::Anew
    }

    fn asks_of_the_draft(&mut self) {
        if let Some(draft) = self
            .draft
            .as_ref()
            .filter(|draft| draft.changes_something())
        {
            self.asking = Some(draft.asks());
        }
    }

    fn steers(&mut self, steer: Steer) {
        const FAR: f64 = 10.0;

        let Some(draft) = &self.draft else {
            return;
        };
        let steps = match steer {
            Steer::Moves(Towards::Left | Towards::Down) => -1.0,
            Steer::Moves(Towards::Right | Towards::Up) => 1.0,
            Steer::Sizes(Towards::Left | Towards::Down) => -FAR,
            Steer::Sizes(Towards::Right | Towards::Up) => FAR,
            Steer::Takes => return self.asks_of_the_draft(),
            Steer::Back => return self.draft = None,
        };

        self.draft = Some(draft.with(draft.sizing().stepped_by(steps)));
    }

    fn is_dragged(&mut self, stroke: Stroke) {
        let wide = self.room();
        let (Some(disk), Some(draft)) = (self.disk(), &self.draft) else {
            return;
        };

        match stroke {
            Stroke::Over { across, .. } => {
                self.is_over_the_edge = draft.is_held_at(disk, across * wide, wide);
            }

            Stroke::Begins { across, .. } => {
                let x = across * wide;
                let edge = draft.edge_within(disk, wide).unwrap_or(x);
                let is_held = draft.is_held_at(disk, x, wide);

                let grabbed = if is_held { x - edge } else { 0.0 };
                let dragged = draft.dragged_to(disk, x - grabbed, wide);

                self.grabbed = Some(grabbed);
                self.is_over_the_edge = true;
                self.draft = dragged.or_else(|| self.draft.take());
            }

            Stroke::Goes { across, .. } => {
                let Some(grabbed) = self.grabbed else {
                    return;
                };
                let dragged = draft.dragged_to(disk, across * wide - grabbed, wide);

                self.draft = dragged.or_else(|| self.draft.take());
            }

            Stroke::Ends => self.grabbed = None,
        }
    }

    fn act_by(&self, event: &KeyEvent) -> Option<Message> {
        let disk = self.disk().filter(|_| self.page == Page::Drive)?;
        let acts = self.on_a_part(disk, self.stretch(disk)?.part?);

        match (event.key, event.modifiers.without_locks()) {
            (Key::Enter, held) if held.is_empty() => acts.unlocks.or(acts.opens),
            (Key::Enter, Modifiers::ALT) => acts.shows,
            (Key::Function(2), held) if held.is_empty() => acts.renames,
            (Key::Delete, held) if held.is_empty() => acts.removes,
            _ => None,
        }
    }

    fn hears_a_key(&mut self, event: &KeyEvent, desk: &mut Desk<Message>) -> Heeded {
        if self.asking.is_some() || self.properties.is_some() {
            return Heeded::Not;
        }

        let held = event.modifiers.without_locks();
        let onwards = if vde_words::spoken().is_leftward() {
            -1
        } else {
            1
        };

        if self.draft.is_some() && held.is_empty() {
            let steer = match event.key {
                Key::Left => Steer::Moves(Towards::Left),
                Key::Right => Steer::Moves(Towards::Right),
                Key::Enter => Steer::Takes,
                Key::Escape => Steer::Back,
                _ => return Heeded::Not,
            };

            self.steers(steer);
            return Heeded::Anew;
        }

        if let Some(message) = self.draft.is_none().then(|| self.act_by(event)).flatten() {
            self.update(message, desk);
            return Heeded::Anew;
        }

        match (event.key, held) {
            (Key::Up, Modifiers::CONTROL) => self.steps(-1),
            (Key::Down, Modifiers::CONTROL) => self.steps(1),
            (_, held) if !held.is_empty() => Heeded::Not,

            (Key::Up, _) => self.steps_among(-1, true),
            (Key::Down, _) => self.steps_among(1, true),
            (Key::Left, _) => self.steps_among(-onwards, false),
            (Key::Right, _) => self.steps_among(onwards, false),

            (Key::Escape, _) if self.is_looked_for || !self.sought.is_empty() => {
                self.is_looked_for = false;
                self.sought.clear();
                Heeded::Anew
            }

            (Key::Escape, _) if self.page != Page::Drive => {
                self.page = Page::Drive;
                self.pointed = None;
                Heeded::Anew
            }

            _ => Heeded::Not,
        }
    }

    fn chooses(&mut self, disk: String, page: Page, desk: &mut Desk<Message>) {
        self.visited.leaves(self.place());
        self.chosen = Some(disk);
        self.piece = None;
        self.page = page;
        self.is_looked_for = false;
        self.leaves_what_was_begun();
        desk.renew_the_commands();
    }

    fn takes_the_first_found(&mut self, desk: &mut Desk<Message>) {
        let sought = self.sought.trim().to_lowercase();
        let Some(disk) = self.listed().next().filter(|_| !sought.is_empty()) else {
            return;
        };
        let id = disk.id().to_owned();

        let piece = stretches_of(disk, None)
            .into_iter()
            .find(|stretch| {
                stretch
                    .part
                    .is_some_and(|part| part_called(part).to_lowercase().contains(&sought))
            })
            .map(|stretch| stretch.start);

        self.chooses(id, Page::Drive, desk);
        self.piece = piece;
        self.sought.clear();
    }

    fn part_at(&self, device: &Path) -> Option<(&Disk, &Part)> {
        self.seen.disks.iter().find_map(|disk| {
            let part = disk
                .parts()
                .into_iter()
                .find(|part| part.device == device)?;

            Some((disk, part))
        })
    }
}

impl App for Disks {
    type Message = Message;

    fn is_found_where_it_was(&self) -> bool {
        true
    }

    fn title(&self) -> String {
        words::disks().to_owned()
    }

    fn icon(&self) -> Option<Picture> {
        self.icons.0.clone()
    }

    fn about(&self) -> Option<About> {
        Some(About {
            name: words::disks(),
            sentence: words::disks_about(),
            picture: self.icons.1.clone(),
        })
    }

    fn size(&self) -> vde_core::Size {
        vde_core::Size {
            width: 1000,
            height: 700,
        }
    }

    fn least_size(&self) -> vde_core::Size {
        vde_core::Size {
            width: 560,
            height: 440,
        }
    }

    fn page(&self) -> String {
        format!(
            "{}:{:?}",
            self.disk().map(Disk::id).unwrap_or_default(),
            self.page
        )
    }

    fn view(&self) -> Element<Message> {
        view::window(self)
    }

    fn dialog(&self) -> Option<Dialog<Message>> {
        if let Some(asks) = &self.asking {
            return Some(asks.dialog(&self.seen, self.shows_passphrases));
        }

        let (disk, part) = self.part_at(self.properties.as_deref()?)?;

        Some(view::properties(self, disk, part))
    }

    fn pointer(&self) -> &'static str {
        if self.is_over_the_edge || self.grabbed.is_some() {
            "col-resize"
        } else {
            "default"
        }
    }

    fn strokes_past_its_edges(&self) -> bool {
        true
    }

    fn begin(&mut self, desk: &mut Desk<Message>) {
        let post = desk.post();

        self.seen = BENCH.joined_by(desk.post(), desk.door().cloned());
        self.reads_the_health();
        reads_the_history(desk.post());
        reads_the_moves(desk.post());
        reads_the_speeds(desk.post());
        thread::spawn(move || {
            const SMALL: u32 = 20;
            const LARGE: u32 = 96;

            let drawn = |side| vde_programs::icon_of(own_icons::DISKS, &Dress::default(), side);

            post.send(Message::Icons(drawn(SMALL), drawn(LARGE)))
        });
    }

    fn settled(&mut self, settings: &Settings, _: &mut Desk<Message>) {
        self.text_share = settings.text_of(&own_name()).share() as f32;
        self.dates = Dates::of_the_person(settings.time.hours);
    }

    fn is_fitted(&mut self, width: f32, height: f32) -> bool {
        let has_changed = (self.width, self.height) != (width, height);

        (self.width, self.height) = (width, height);
        has_changed
    }

    fn hears(
        &mut self,
        input: Input<'_>,
        _: Rect,
        _: &Measure,
        desk: &mut Desk<Message>,
    ) -> Heeded {
        match input {
            Input::Key(event) => self.hears_a_key(event, desk),

            _ => Heeded::Not,
        }
    }

    fn stepped(&self, stepping: Stepping, _: Option<&str>) -> Option<Message> {
        Some(Message::Steps(stepping))
    }

    fn commands(&self) -> Vec<Command<Message>> {
        let is_plugged_in = self.disk().is_some_and(|disk| disk.is_plugged_in);
        let takes_out = is_plugged_in.then(|| {
            Command::new(
                Icon::Eject,
                words::take_out(),
                Message::TakesOutWhatIsChosen,
            )
            .on(Chord::new(Modifiers::CONTROL, Key::Letter('e')))
        });

        takes_out
            .into_iter()
            .chain([
                Command::new(Icon::Open, words::open_an_image(), Message::OpensAnImage)
                    .on(Chord::new(Modifiers::CONTROL, Key::Letter('o'))),
                Command::new(
                    Icon::Search,
                    words::drive_or_partition(),
                    Message::LooksForSomething,
                )
                .on(Chord::new(Modifiers::CONTROL, Key::Letter('f'))),
            ])
            .collect()
    }

    fn update(&mut self, message: Message, desk: &mut Desk<Message>) {
        match message {
            Message::Icons(small, large) => self.icons = (small, large),

            Message::Seen(seen) => {
                self.seen = seen;
                self.reads_the_health();

                let holds_on = self
                    .disk()
                    .zip(self.draft.as_ref())
                    .is_some_and(|(disk, draft)| draft.still_holds_on(disk));

                if !holds_on {
                    self.draft = None;
                    self.grabbed = None;
                }

                desk.renew_the_commands();
            }

            Message::Underway(underway) => self.underway = underway,

            Message::Finished(finished) => {
                self.hears_of_the_end(&finished, desk);
                reads_the_moves(desk.post());
            }

            Message::Measured(disk, speed) => {
                self.speeds.insert(disk, speed);
            }

            Message::Readings(disk, readings) => {
                if let Some(known) = self.readings.get_mut(&disk) {
                    known.1 = readings;
                }
            }

            Message::Remembered(history) => self.history = history,
            Message::MovesLeft(left) => self.moves_left = left,
            Message::SpeedsKept(measured) => self.measured = measured,
            Message::Chooses(disk) => self.chooses(disk, Page::Drive, desk),

            Message::GoesOn(disk, page) => {
                self.chooses(disk, page, desk);
                reads_the_history(desk.post());
            }

            Message::Sorts(order) => self.order = order,
            Message::Searches(sought) => self.sought = sought,
            Message::TakesTheFirstFound => self.takes_the_first_found(desk),

            Message::LooksForSomething => {
                self.is_looked_for = true;
                desk.give_the_keys_to_a_field(SEARCH);
            }

            Message::Drafts(draft) => {
                self.draft = draft.map(|draft| *draft);
                self.grabbed = None;
                self.page = Page::Drive;
            }

            Message::Drags(stroke) => self.is_dragged(stroke),
            Message::Steers(steer) => self.steers(steer),
            Message::AsksOfTheDraft => self.asks_of_the_draft(),

            Message::PointsAtTheCurve(stroke) => {
                if let Stroke::Over { across, down }
                | Stroke::Begins { across, down }
                | Stroke::Goes { across, down } = stroke
                {
                    self.pointed = Some((across, down));
                }
            }

            Message::LooksAtTheCurve(is_looked_at) => {
                if !is_looked_at {
                    self.pointed = None;
                }
            }

            Message::ShowsTheProperties(device) => self.properties = device,
            Message::LooksAtTheLast(period) => self.period = period,
            Message::LooksAtTheValue(value) => self.value = Some(value),

            Message::Steps(stepping) => {
                let is_there = |(disk, _): &Visit| {
                    self.seen
                        .disks
                        .iter()
                        .any(|known| Some(known.id()) == disk.as_deref())
                };

                if let Some((disk, page)) = self.visited.steps(stepping, self.place(), is_there) {
                    self.chosen = disk;
                    self.piece = None;
                    self.page = page;
                    self.leaves_what_was_begun();
                    desk.renew_the_commands();
                }
            }

            Message::ChoosesPiece(start) => self.piece = Some(start),

            Message::Goes(page) => {
                self.visited.leaves(self.place());
                self.page = page;
                self.leaves_what_was_begun();
                reads_the_history(desk.post());
            }

            Message::Asks(asks) => {
                self.shows_passphrases &= self.asking.is_some();

                if let Some(draft) = Draft::of_what_is_asked(&asks) {
                    self.draft = Some(draft);
                }

                self.asking = Some(*asks);
            }

            Message::NotNow => self.asking = None,
            Message::ShowsPassphrases => self.shows_passphrases = !self.shows_passphrases,

            Message::Does => {
                let can_be_done = self
                    .asking
                    .as_ref()
                    .is_some_and(|asks| asks.can_be_done(&self.seen));

                if let Some(errand) = self
                    .asking
                    .take_if(|_| can_be_done)
                    .and_then(|asks| asks.errand())
                {
                    self.draft = None;
                    BENCH.begins(errand);
                }
            }

            Message::Begins(errand) => BENCH.begins(*errand),
            Message::Stops(number) => BENCH.stops(number),

            Message::SavesAnImage(source) => {
                let name = match &*source {
                    Source::Disk(disk) => disk.name.clone(),
                    Source::Part(part) => part_called(part),
                };

                saves_an_image(*source, format!("{}.img", name.replace('/', "-")), desk);
            }

            Message::WritesAnImage(disk) => writes_an_image(disk, desk),
            Message::OpensAnImage => opens_an_image(desk),

            Message::OpensInFiles(part) => {
                let post = desk.post();

                thread::spawn(move || {
                    let opened = vde_programs::open_the_drive(
                        &part.device,
                        &vde_toolkit::said_to_a_new_program(),
                    );

                    if let Err(error) = opened {
                        post.send(Message::Failed(error.to_string()));
                    }
                });
            }

            Message::Copies(text) => {
                desk.copy(text);
                desk.say(words::is_copied());
            }

            Message::CopiesWhatIsShown(text) => {
                desk.copy(text);
                desk.say(words::what_is_shown_is_copied());
            }

            Message::Failed(why) => desk.say(why),

            Message::TakesOutWhatIsChosen => {
                if let Some(disk) = self.disk()
                    && let Some(message) = OnADrive::of(disk, self.is_busy(disk)).takes_out
                {
                    self.update(message, desk);
                }
            }
        }
    }
}

fn is_found(disk: &Disk, sought: &str) -> bool {
    let has = |name: &str| name.to_lowercase().contains(sought);

    sought.is_empty()
        || has(&disk.name)
        || has(kind_of(disk))
        || disk.parts().into_iter().any(|part| has(&part_called(part)))
}

fn reads_the_speeds(post: Post<Message>) {
    if cfg!(test) {
        return;
    }

    thread::spawn(move || post.send(Message::SpeedsKept(Measured::read())));
}

fn reads_the_history(post: Post<Message>) {
    if cfg!(test) {
        return;
    }

    thread::spawn(move || post.send(Message::Remembered(History::read())));
}

fn reads_the_moves(post: Post<Message>) {
    if cfg!(test) {
        return;
    }

    thread::spawn(move || post.send(Message::MovesLeft(moves::left())));
}

fn chosen(
    choosing: Choosing,
    desk: &Desk<Message>,
    told: impl FnOnce(PathBuf) -> Message + Send + 'static,
) {
    let post: Post<Message> = desk.post();

    thread::spawn(move || {
        let choosing = Choosing {
            parent: post.name_of_the_window(),
            ..choosing
        };

        match choosing.put(&Asked::default()) {
            Ok(chosen) => {
                if let Some(path) = chosen.and_then(|chosen| chosen.paths.into_iter().next()) {
                    post.send(told(path));
                }
            }

            Err(error) => {
                post.send(Message::Failed(error.to_string()));
            }
        }
    });
}

fn images_of(endings: &[&str]) -> Vec<Sort> {
    vec![
        Sort {
            name: words::images().to_owned(),
            rules: endings
                .iter()
                .map(|ending| Rule::Named((*ending).to_owned()))
                .collect(),
        },
        Sort {
            name: words::every_file().to_owned(),
            rules: vec![Rule::Named("*".to_owned())],
        },
    ]
}

fn saves_an_image(source: Source, name: String, desk: &Desk<Message>) {
    chosen(
        Choosing {
            title: words::save_an_image().to_owned(),
            wanted: Wanted::ANewFile { name },
            ..Choosing::default()
        },
        desk,
        move |path| {
            Message::Begins(Box::new(match source {
                Source::Disk(disk) => Errand::SavesADisk(disk, path),
                Source::Part(part) => Errand::SavesAPart(part, path),
            }))
        },
    );
}

fn writes_an_image(disk: Box<Disk>, desk: &Desk<Message>) {
    chosen(
        Choosing {
            title: words::choose_what_to_write().to_owned(),
            sorts: images_of(&[
                "*.iso",
                "*.img",
                "*.raw",
                "*.img.xz",
                "*.img.gz",
                "*.img.zst",
                "*.img.bz2",
                "*.iso.xz",
                "*.iso.gz",
                "*.raw.xz",
                "*.raw.zst",
            ]),
            ..Choosing::default()
        },
        desk,
        move |path| match Image::of(&path) {
            Ok(image) => Message::Asks(Box::new(Asks::Erases(Erasing {
                what: Erase::Image(disk, path, image),
                typed: String::new(),
            }))),
            Err(error) => Message::Failed(told_of_an_error(&error)),
        },
    );
}

fn opens_an_image(desk: &Desk<Message>) {
    chosen(
        Choosing {
            title: words::open_an_image().to_owned(),
            sorts: images_of(&["*.iso", "*.img", "*.raw"]),
            ..Choosing::default()
        },
        desk,
        |path| Message::Begins(Box::new(Errand::Does(Deed::OpenAnImage(path)))),
    );
}
