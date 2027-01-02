use std::{
    any::Any,
    cell::Cell,
    collections::VecDeque,
    env, fs,
    path::{Path, PathBuf},
    process::{Command as Process, Stdio},
    rc::Rc,
    thread,
    time::{Duration, Instant},
};

use jiff::ZonedDateTime;
use vde_core::{Chord, Key, KeyEvent, Modifiers, Picture, Pixels, Size};
use vde_eye::{Frame, Lensed, Order, Sight};
use vde_programs::own_icons;
use vde_status::Device;
use vde_stream::Mode;
use vde_toolkit::{
    About, App, Command, Desk, Element, Heeded, Input, Leaf, OwnAsked, OwnSettings, Resting,
    SettingsTab, Stepping, Stroke, TitleButton, TitleWord,
    config::Settings,
    sheet::Change,
    soft_graph,
    wayland::{Files, PointerButton},
    widgets::{Entry, Icon, Measure, Rect},
};
use vde_words::common;
use vde_work::{Bin, Done, Going, Work};

use crate::{
    choosing::chosen_mode,
    dials::{self, Control, turned_to},
    filming::{Film, Reached, Running, as_saved, can_film, room_beside},
    kept::{Kept, OfACamera},
    parts::Warmths,
    takes::{Folders, Sort, THUMB_WIDE, Take, made_small},
    thumbs::{Small, Thumbs, still_of_a_film},
    values, view, words,
    world::{Sees, World},
};

const LOOKED_WIDE: u32 = 2560;
const HEARD: usize = 48;

#[derive(Clone, Debug)]
pub enum Message {
    Icons(Option<Picture>, Option<Picture>),
    Sight(Sight),
    CanFilm,
    Heard(Vec<Device>),
    Found(Vec<Take>),
    Drawn(PathBuf, Option<Picture>),
    Named(PathBuf, String),
    Shutter,
    Counted(u64),
    Brightens,
    Taken(Result<(Take, Picture), String>),
    Films(bool),
    Times,
    TimesBy(u32),
    Mirrors,
    Chooses(String),
    Sized([i32; 2]),
    Paced(u32),
    Listens(Option<String>),
    SavesMirrored,
    Turns(u32, i32),
    Slides(u32, i32),
    Strokes(u32, Stroke),
    PutsBack,
    PutsBackOne(dials::Sort),
    Silences,
    Filming(Reached),
    AsksAgain,
    TriesAgain,
    UsesAnother,
    Looks,
    LooksAt(usize),
    Small(PathBuf, Small),
    Weighed(PathBuf, u64),
    Goes(isize),
    Back,
    Opens,
    Copies,
    ShowsInFolder,
    Bins,
    Binned(Result<Vec<Done>, String>),
    Undoes,
    Undone(Option<String>),
    Forgets(u64),
    HintOver(u64),
    OpensTheFolder,
    Shows(PathBuf),
    FillsTheScreen,
    Closes,
    Own(OwnAsked),
    About,
    Say(&'static str),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Stage {
    #[default]
    Asking,
    Refused,
    Unreachable,
    NoCamera,
    Starting,
    Live,
    Busy {
        device: Option<PathBuf>,
        program: Option<String>,
    },
    Silent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Counting {
    pub number: u64,
    pub left: u32,
}

pub struct Filmed {
    pub running: Option<Running>,
    pub begun: Instant,
    pub bytes: u64,
    pub left: Option<Duration>,
    pub heard: VecDeque<f32>,
    pub heard_at: Instant,
    pub curve: soft_graph::Kept,
    pub is_silent: bool,
    pub is_ending: bool,
    pub is_unplugged: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Looking {
    pub at: usize,
    pub picture: Option<Picture>,
    pub bytes: Option<u64>,
}

pub struct Camera {
    pub folders: Folders,
    pub kept: Kept,
    pub cameras: Vec<Lensed>,
    pub stage: Stage,
    pub frame: Option<Frame>,
    pub counting: Option<Counting>,
    pub filmed: Option<Filmed>,
    pub takes: Rc<Vec<Take>>,
    pub thumbs: Rc<Thumbs>,
    pub warmths: Warmths,
    pub is_listed: bool,
    pub thumb: Option<Picture>,
    pub looking: Option<Looking>,
    pub microphones: Vec<Device>,
    pub binned: Option<(u64, Vec<Done>)>,
    pub hint: Option<u64>,
    pub own: OwnSettings,
    pub icons: (Option<Picture>, Option<Picture>),
    pub can_film: bool,
    pub is_dimmed: bool,
    pub width: f32,
    pub height: f32,
    pub text_share: f32,
    pub gives_lies: Rc<Cell<Rect>>,
    world: Rc<dyn World>,
    eye: Option<Box<dyn Sees>>,
    keeper: Option<Resting<Kept>>,
    listening: Option<Box<dyn Any>>,
    film_seen: Option<(PathBuf, Picture)>,
    used: Option<(String, Mode)>,
    turned: Option<String>,
    pressed_at: Option<(f32, f32)>,
    number: u64,
    is_walking: bool,
    is_seen: bool,
    is_full_screen: bool,
    is_closing: bool,
}

impl Filmed {
    fn hears(&mut self, loudness: f32) {
        const EVERY: Duration = Duration::from_millis(100);

        if self.heard_at.elapsed() >= EVERY {
            self.heard_at = Instant::now();
            self.heard.pop_front();
            self.heard
                .push_back(if self.is_silent { 0.0 } else { loudness });
        }
    }
}

impl From<OwnAsked> for Message {
    fn from(asked: OwnAsked) -> Self {
        Self::Own(asked)
    }
}

impl From<Change> for Message {
    fn from(change: Change) -> Self {
        Self::Own(OwnAsked::Change(change))
    }
}

impl Camera {
    pub fn new(
        world: Rc<dyn World>,
        folders: Folders,
        kept: Kept,
        kept_at: Option<PathBuf>,
    ) -> Self {
        const RESTS_FOR: Duration = Duration::from_millis(400);

        let keeper = kept_at.map(|path| {
            Resting::after(RESTS_FOR, move |all: Vec<Kept>| {
                if let Some(kept) = all.last()
                    && let Err(error) = kept.written_to(&path)
                {
                    eprintln!("vde-camera: {error}");
                }
            })
        });

        Self {
            folders,
            kept,
            cameras: Vec::new(),
            stage: Stage::default(),
            frame: None,
            counting: None,
            filmed: None,
            takes: Rc::default(),
            thumbs: Rc::default(),
            warmths: Warmths::default(),
            is_listed: false,
            thumb: None,
            looking: None,
            microphones: Vec::new(),
            binned: None,
            hint: None,
            own: OwnSettings::new(),
            icons: (None, None),
            can_film: false,
            is_dimmed: false,
            width: 1052.0,
            height: 594.0,
            text_share: 1.0,
            gives_lies: Rc::default(),
            world,
            eye: None,
            keeper,
            listening: None,
            film_seen: None,
            used: None,
            turned: None,
            pressed_at: None,
            number: 0,
            is_walking: false,
            is_seen: true,
            is_full_screen: false,
            is_closing: false,
        }
    }

    pub fn lensed(&self) -> Option<&Lensed> {
        let (name, _) = self.used.as_ref()?;

        self.cameras.iter().find(|camera| camera.name == *name)
    }

    pub const fn used(&self) -> Option<&(String, Mode)> {
        self.used.as_ref()
    }

    pub fn control(&self, sort: dials::Sort) -> Option<Control> {
        Control::of(sort, &self.lensed()?.knobs)
    }

    pub fn is_narrow(&self) -> bool {
        const NARROW_BELOW: f32 = 640.0;

        self.width < NARROW_BELOW
    }

    pub const fn is_dead(&self) -> bool {
        !matches!(self.stage, Stage::Live | Stage::Starting | Stage::Asking)
    }

    pub fn films(&self) -> bool {
        self.kept.takes_films && self.can_film
    }

    pub fn is_filming(&self) -> bool {
        self.filmed.is_some()
    }

    pub fn last(&self) -> Option<&Take> {
        self.takes.last()
    }

    pub fn looked_at(&self) -> Option<&Take> {
        self.takes.get(self.looking.as_ref()?.at)
    }

    pub fn microphone(&self) -> Option<Option<&Device>> {
        let kept = self
            .used
            .as_ref()
            .and_then(|(name, _)| self.kept.cameras.get(name))
            .and_then(|of| of.microphone.as_deref());
        let usual = || self.microphones.iter().find(|device| device.is_chosen);

        match kept {
            Some("") => None,

            Some(name) => Some(
                self.microphones
                    .iter()
                    .find(|device| device.name == name)
                    .or_else(usual),
            ),

            None => Some(usual()),
        }
    }

    fn keeps(&mut self) {
        if let Some(keeper) = &self.keeper {
            keeper.keep(self.kept.clone());
        }
    }

    fn order(&self, order: Order) {
        if let Some(eye) = &self.eye {
            eye.order(order);
        }
    }

    fn of_the_camera(&mut self, change: impl FnOnce(&mut OfACamera)) {
        let Some(name) = self.used.as_ref().map(|(name, _)| name.clone()) else {
            return;
        };

        change(self.kept.of(&name));
        self.keeps();
    }

    fn chooses_anew(&mut self) {
        let wanted = self.kept.camera.as_ref();
        let chosen = self
            .cameras
            .iter()
            .find(|camera| Some(&camera.name) == wanted)
            .or_else(|| self.cameras.first());
        let used = chosen.and_then(|camera| {
            let kept = self.kept.cameras.get(&camera.name);
            let mode = chosen_mode(&camera.modes, &kept.cloned().unwrap_or_default())?;

            Some((camera.name.clone(), mode))
        });
        let is_another =
            used.as_ref().map(|used| &used.0) != self.used.as_ref().map(|used| &used.0);

        if used != self.used {
            self.used.clone_from(&used);
            self.order(Order::Use(used.clone()));
        }

        if is_another {
            self.turned = None;
            self.frame = None;

            if self.is_filming() {
                self.ends_the_film();

                if let Some(filmed) = &mut self.filmed {
                    filmed.is_unplugged = true;
                }
            }
        }

        let Some((name, _)) = used else {
            return;
        };
        let has_knobs = self.lensed().is_some_and(|camera| !camera.knobs.is_empty());

        if has_knobs && self.turned.as_ref() != Some(&name) {
            let knobs = self
                .kept
                .cameras
                .get(&name)
                .map(|of| of.knobs.clone())
                .unwrap_or_default();

            for (knob, value) in knobs {
                self.turns_in_the_picture(knob, value);
                self.order(Order::Turn(knob, value));
            }

            self.turned = Some(name);
        }
    }

    fn turns_in_the_picture(&mut self, knob: u32, value: i32) {
        let Some((name, _)) = &self.used else {
            return;
        };

        let found = self
            .cameras
            .iter_mut()
            .filter(|camera| camera.name == *name)
            .flat_map(|camera| &mut camera.knobs)
            .find(|(known, _)| known.id == knob);

        if let Some((_, turned)) = found {
            *turned = value;
        }
    }

    fn sees(&mut self, sight: Sight, desk: &mut Desk<Message>) {
        match sight {
            Sight::Asking => self.stage = Stage::Asking,
            Sight::Refused => self.stage = Stage::Refused,
            Sight::Unreachable => self.stage = Stage::Unreachable,

            Sight::Cameras(cameras) => {
                self.cameras = cameras;
                self.chooses_anew();

                if self.cameras.is_empty() {
                    self.stage = Stage::NoCamera;
                    self.frame = None;
                    self.counting = None;
                } else if matches!(
                    self.stage,
                    Stage::NoCamera | Stage::Asking | Stage::Unreachable | Stage::Refused
                ) {
                    self.stage = Stage::Starting;
                }
            }

            Sight::Starting => self.stage = Stage::Starting,

            Sight::Frame => self.takes_the_newest(),

            Sight::Busy(program) => {
                self.gives_up_the_picture();
                self.stage = Stage::Busy {
                    device: program.clone(),
                    program: None,
                };

                if let Some(program) = program {
                    name_of_the_program(program, desk);
                }
            }

            Sight::Silent => {
                self.gives_up_the_picture();
                self.stage = Stage::Silent;
            }
        }

        desk.renew_the_commands();
    }

    fn takes_the_newest(&mut self) {
        if self.looking.is_some() || self.own.is_in_front() || !self.is_seen {
            return;
        }

        if let Some(frame) = self.eye.as_ref().and_then(|eye| eye.newest()) {
            self.frame = Some(frame);
            self.stage = Stage::Live;
        }
    }

    fn gives_up_the_picture(&mut self) {
        self.frame = None;
        self.counting = None;

        if self.is_filming() {
            self.ends_the_film();
        }
    }

    fn presses_the_shutter(&mut self, desk: &mut Desk<Message>) {
        if self.is_filming() {
            self.ends_the_film();
            return;
        }

        if self.counting.take().is_some() {
            return;
        }

        if self.stage != Stage::Live || self.looking.is_some() {
            return;
        }

        if self.kept.timer == 0 {
            self.shoots(desk);
            return;
        }

        self.number += 1;
        self.counting = Some(Counting {
            number: self.number,
            left: self.kept.timer,
        });
        after(Duration::from_secs(1), Message::Counted(self.number), desk);
    }

    fn counts(&mut self, number: u64, desk: &mut Desk<Message>) {
        let Some(counting) = self.counting.as_mut().filter(|one| one.number == number) else {
            return;
        };

        counting.left -= 1;

        if counting.left > 0 {
            after(Duration::from_secs(1), Message::Counted(number), desk);
            return;
        }

        self.counting = None;
        self.shoots(desk);
    }

    fn shoots(&mut self, desk: &mut Desk<Message>) {
        if self.films() {
            self.begins_the_film(desk);
        } else {
            self.takes_a_photo(desk);
        }
    }

    fn takes_a_photo(&mut self, desk: &mut Desk<Message>) {
        const DIMS_FOR: Duration = Duration::from_millis(120);

        let Some(frame) = self.frame.clone() else {
            return;
        };
        let (folders, saves_mirrored) = (self.folders.clone(), self.kept.saves_mirrored);
        let post = desk.post();

        self.is_dimmed = true;
        after(DIMS_FOR, Message::Brightens, desk);
        thread::spawn(move || {
            let pixels = Pixels {
                size: frame.picture.size,
                bytes: as_saved(&frame, saves_mirrored).into_owned(),
            };
            let kept = folders
                .keep_photo(&pixels, &ZonedDateTime::now())
                .map(|path| {
                    let take = Take {
                        path,
                        sort: Sort::Photo,
                    };

                    (take, made_small(&pixels))
                })
                .map_err(|error| error.to_string());

            post.send(Message::Taken(kept))
        });
    }

    fn begins_the_film(&mut self, desk: &mut Desk<Message>) {
        if self.frame.is_none() {
            return;
        }

        let folders = self.folders.clone();
        let ears = self
            .microphone()
            .map(|device| self.world.ears(device.map(|device| device.index)))
            .unwrap_or_default();
        let post = desk.post();

        let (running, frames) = Film {
            place: Some(Box::new(move || {
                folders.free_path(Sort::Film, &ZonedDateTime::now())
            })),
            coders: self.world.coders(),
            ears,
            is_saved_mirrored: self.kept.saves_mirrored,
            room: Box::new(room_beside),
        }
        .begin(move |reached| {
            post.send(Message::Filming(reached));
        });

        self.order(Order::Films(Some(frames)));
        self.filmed = Some(Filmed {
            running: Some(running),
            begun: Instant::now(),
            bytes: 0,
            left: None,
            heard: VecDeque::from([0.0; HEARD]),
            heard_at: Instant::now(),
            curve: soft_graph::Kept::default(),
            is_silent: false,
            is_ending: false,
            is_unplugged: false,
        });
        desk.renew_the_commands();
    }

    fn ends_the_film(&mut self) {
        if let Some(filmed) = &mut self.filmed
            && !filmed.is_ending
        {
            filmed.is_ending = true;
            self.order(Order::Films(None));
        }
    }

    fn hears_of_the_film(&mut self, reached: Reached, desk: &mut Desk<Message>) {
        match reached {
            Reached::Going {
                bytes,
                left,
                loudness,
            } => {
                if let Some(filmed) = &mut self.filmed {
                    (filmed.bytes, filmed.left) = (bytes, left);
                    filmed.hears(loudness);
                }

                return;
            }

            Reached::Kept {
                path,
                thumb,
                is_out_of_room,
            } => {
                let filmed = self.filmed.take();

                if is_out_of_room {
                    desk.say(words::no_room_film_saved());
                } else if filmed.as_ref().is_some_and(|filmed| filmed.is_unplugged) {
                    desk.say(words::unplugged_film_saved());
                }

                self.thumb = Some(made_small(&thumb.copied()));
                self.film_seen = Some((path.clone(), thumb));
                self.keeps_the_take(Take {
                    path,
                    sort: Sort::Film,
                });
            }

            Reached::Failed => {
                self.filmed = None;
                desk.say(words::film_failed());
            }
        }

        self.order(Order::Films(None));

        if self.is_closing {
            desk.close();
        } else if !self.is_seen {
            self.order(Order::Look(false));
        }

        desk.renew_the_commands();
    }

    fn looks_at(&mut self, at: usize, desk: &mut Desk<Message>) {
        let Some(take) = self.takes.get(at).cloned() else {
            return;
        };
        let at_first = self
            .last()
            .filter(|last| **last == take)
            .and_then(|_| self.thumb.clone())
            .or_else(|| self.thumbs.wanted(&take.path).picture);
        let film_seen = self
            .film_seen
            .as_ref()
            .filter(|(path, _)| *path == take.path)
            .map(|(_, seen)| seen.clone());

        let is_seen_already = film_seen.is_some();

        self.counting = None;
        self.looking = Some(Looking {
            at,
            picture: film_seen.or(at_first),
            bytes: None,
        });
        weigh(take.path.clone(), desk);

        if !is_seen_already {
            draw_from_the_disk(take, LOOKED_WIDE, desk);
        }

        desk.renew_the_commands();
    }

    fn shows_the_hint(&mut self, desk: &mut Desk<Message>) {
        const SHOWN_TIMES: u32 = 3;
        const SHOWN_FOR: Duration = Duration::from_secs(4);

        if self.kept.hints >= SHOWN_TIMES {
            return;
        }

        self.kept.hints += 1;
        self.keeps();
        self.number += 1;
        self.hint = Some(self.number);
        after(SHOWN_FOR, Message::HintOver(self.number), desk);
    }

    fn goes_back(&mut self, desk: &mut Desk<Message>) {
        self.looking = None;
        self.hint = None;
        self.thumbs.forgets();
        self.takes_the_newest();
        desk.renew_the_commands();
    }

    fn in_hand(&self) -> Option<&Take> {
        if self.looking.is_some() {
            self.looked_at()
        } else {
            self.last()
        }
    }

    fn bins(&mut self, desk: &mut Desk<Message>) {
        let Some(path) = self.in_hand().map(|take| take.path.clone()) else {
            return;
        };
        let post = desk.post();

        thread::spawn(move || {
            let outcome = Work::Bin(vec![path]).done_by(&Bin::of_the_person(), &Going::new(|_| {}));

            post.send(Message::Binned(match outcome.failed.into_iter().next() {
                Some(trouble) => Err(format!("{trouble:?}")),
                None => Ok(outcome.done),
            }))
        });
    }

    fn has_binned(&mut self, done: Vec<Done>, desk: &mut Desk<Message>) {
        const UNDONE_WITHIN: Duration = Duration::from_secs(8);

        self.number += 1;
        self.binned = Some((self.number, done));
        after(UNDONE_WITHIN, Message::Forgets(self.number), desk);
        self.finds_the_takes(desk);
    }

    fn undoes(&mut self, desk: &mut Desk<Message>) {
        let Some((_, done)) = self.binned.take() else {
            return;
        };
        let post = desk.post();

        thread::spawn(move || {
            let outcome = Work::Undo(done).done_by(&Bin::of_the_person(), &Going::new(|_| {}));
            let trouble = outcome.failed.first().map(|trouble| format!("{trouble:?}"));

            post.send(Message::Undone(trouble))
        });
    }

    fn finds_the_takes(&self, desk: &Desk<Message>) {
        let (folders, post) = (self.folders.clone(), desk.post());

        thread::spawn(move || post.send(Message::Found(folders.takes())));
    }

    fn has_found(&mut self, takes: Vec<Take>, desk: &mut Desk<Message>) {
        let looked_at = self.looked_at().cloned();
        let last_before = self.takes.last().cloned();

        self.takes = Rc::new(takes);
        self.is_listed = true;

        if self.takes.last() != last_before.as_ref() {
            self.thumb = None;

            if let Some(last) = self.takes.last() {
                draw_from_the_disk(last.clone(), THUMB_WIDE as u32, desk);
            }
        }

        if let Some(before) = self.looking.as_ref().map(|looking| looking.at) {
            let still_there = looked_at
                .and_then(|looked_at| self.takes.iter().position(|take| *take == looked_at));

            match still_there {
                Some(at) => {
                    if let Some(looking) = &mut self.looking {
                        looking.at = at;
                    }
                }

                None if self.takes.is_empty() => self.goes_back(desk),
                None => self.looks_at(before.saturating_sub(1).min(self.takes.len() - 1), desk),
            }
        }

        desk.renew_the_commands();
    }

    fn has_drawn(&mut self, path: &Path, picture: Option<Picture>) {
        if self.looked_at().is_some_and(|take| take.path == path)
            && let Some(looking) = &mut self.looking
            && picture.is_some()
        {
            looking.picture.clone_from(&picture);
        }

        if self.last().is_some_and(|take| take.path == path)
            && let Some(picture) = picture
        {
            self.thumb
                .get_or_insert_with(|| made_small(&picture.copied()));
        }
    }

    fn takes_films(&mut self, takes_films: bool, desk: &mut Desk<Message>) {
        if self.is_filming() || self.counting.is_some() || (takes_films && !self.can_film) {
            return;
        }

        self.kept.takes_films = takes_films;
        self.keeps();
        self.hears_the_microphones_where_films_are_made(desk);
        desk.renew_the_commands();
    }

    fn hears_the_microphones_where_films_are_made(&mut self, desk: &Desk<Message>) {
        if !self.films() || self.listening.is_some() {
            return;
        }

        let post = desk.post();

        self.listening = Some(self.world.microphones(Box::new(move |microphones| {
            post.send(Message::Heard(microphones));
        })));
    }

    fn times_by(&mut self, seconds: u32) {
        self.kept.timer = seconds;
        self.keeps();
    }

    fn cycles_the_timer(&mut self) {
        let next = values::TIMES
            .into_iter()
            .find(|time| *time > self.kept.timer)
            .unwrap_or_default();

        self.times_by(next);
    }

    fn turns(&mut self, knob: u32, value: i32) {
        self.turns_in_the_picture(knob, value);
        self.order(Order::Turn(knob, value));
        self.of_the_camera(|of| of.turns(knob, value));
    }

    fn slides(&mut self, knob: u32, value: i32) {
        let by_itself = dials::Sort::that_turns(knob)
            .and_then(|sort| self.control(sort))
            .and_then(|control| control.by_itself)
            .filter(|by_itself| by_itself.is_on);

        if let Some(by_itself) = by_itself {
            self.turns(by_itself.id, by_itself.off);
        }

        self.turns(knob, value);
    }

    fn strokes(&mut self, knob: u32, stroke: Stroke) {
        let (Stroke::Begins { across, .. } | Stroke::Goes { across, .. }) = stroke else {
            return;
        };
        let control = dials::Sort::that_turns(knob).and_then(|sort| self.control(sort));

        if let Some(control) = control {
            let share = f64::from(across.clamp(0.0, 1.0));

            self.slides(knob, turned_to(&control.dial, share));
        }
    }

    fn keeps_the_take(&mut self, take: Take) {
        let takes = Rc::make_mut(&mut self.takes);

        takes.retain(|known| known.path != take.path);
        takes.push(take);
    }

    fn learns_a_small_one(&self, path: PathBuf, mut small: Small) {
        if small.picture.is_none()
            && let Some((filmed, seen)) = &self.film_seen
            && *filmed == path
        {
            small.picture = Some(made_small(&seen.copied()));
        }

        self.thumbs.learns(path, small);
    }

    fn puts_back_one(&mut self, sort: dials::Sort) {
        let Some(camera) = self.lensed() else {
            return;
        };
        let usual: Vec<(u32, i32)> = camera
            .knobs
            .iter()
            .map(|(knob, _)| (knob.id, knob.usual))
            .filter(|(id, _)| *id == sort.id() || Some(*id) == sort.by_itself())
            .collect();

        for (knob, value) in &usual {
            self.turns_in_the_picture(*knob, *value);
            self.order(Order::Turn(*knob, *value));
        }

        self.of_the_camera(|of| {
            of.knobs
                .retain(|(known, _)| usual.iter().all(|(knob, _)| knob != known));
        });
    }

    fn puts_back(&mut self) {
        let Some(camera) = self.lensed() else {
            return;
        };
        let usual: Vec<(u32, i32)> = camera
            .knobs
            .iter()
            .map(|(knob, _)| (knob.id, knob.usual))
            .collect();

        for (knob, value) in usual {
            self.turns_in_the_picture(knob, value);
            self.order(Order::Turn(knob, value));
        }

        self.of_the_camera(|of| of.knobs.clear());
    }

    fn opens_the_take(&self, desk: &Desk<Message>) {
        const PHOTOS: &str = "image/jpeg";
        const FILMS: &str = "video/mp4";

        let Some(Take { path, sort }) = self.in_hand().cloned() else {
            return;
        };
        let kind = match sort {
            Sort::Photo => PHOTOS,
            Sort::Film => FILMS,
        };
        let post = desk.post();

        thread::spawn(move || {
            let mimes = vde_programs::Mimes::load();
            let opened = vde_programs::Openers::load()
                .of(kind, &mimes)
                .first()
                .map(|program| {
                    vde_programs::open(
                        program,
                        std::slice::from_ref(&path),
                        &vde_toolkit::said_to_a_new_program(),
                    )
                });

            if !matches!(opened, Some(Ok(()))) {
                post.send(Message::Say(words::not_opened()));
            }
        });
    }

    fn copies(&self, desk: &mut Desk<Message>) {
        if let Some(take) = self.in_hand() {
            desk.copy_files(Files {
                paths: vec![take.path.clone()],
                are_cut: false,
            });
        }
    }

    fn comes_forward_or_leaves(&mut self, is_seen: bool) {
        self.is_seen = is_seen;

        if is_seen {
            self.order(Order::Look(true));
        } else {
            self.counting = None;

            if !self.is_filming() {
                self.order(Order::Look(false));
                self.frame = None;
            }
        }
    }

    fn steps_out(&mut self, desk: &mut Desk<Message>) -> Heeded {
        if self.counting.take().is_some() {
            return Heeded::Anew;
        }

        if self.looking.is_some() {
            self.goes_back(desk);
        } else if self.is_full_screen {
            self.fills_the_screen(desk);
        } else if !self.is_filming() {
            desk.close();
        }

        Heeded::Anew
    }

    fn fills_the_screen(&mut self, desk: &mut Desk<Message>) {
        self.is_full_screen = !self.is_full_screen;
        desk.fill_the_screen(self.is_full_screen);
    }

    fn hears_a_key(&mut self, event: &KeyEvent, desk: &mut Desk<Message>) -> Heeded {
        let held = event.modifiers.without_locks();
        let asks_for_a_menu = matches!(event.key, Key::Menu) && held.is_empty()
            || event.key == Key::Function(10) && held == Modifiers::SHIFT;

        if event.key == Key::Tab {
            self.is_walking = true;
            return Heeded::Not;
        }

        if asks_for_a_menu && !self.is_walking {
            let menu = self.menu_of_a_take();

            if !menu.is_empty() {
                desk.offer(menu);
                return Heeded::Anew;
            }
        }

        if !held.is_empty() {
            return Heeded::Not;
        }

        let onwards: isize = if vde_words::spoken().is_leftward() {
            -1
        } else {
            1
        };

        match event.key {
            Key::Escape => {
                self.is_walking = false;
                self.steps_out(desk)
            }

            Key::Enter | Key::Letter(' ') if !self.is_walking && self.looking.is_none() => {
                self.presses_the_shutter(desk);
                Heeded::Anew
            }

            Key::Enter | Key::Letter(' ') if !self.is_walking => {
                self.opens_the_take(desk);
                Heeded::Anew
            }

            Key::Left | Key::Right | Key::Up | Key::Down if self.looking.is_some() => {
                let by = match event.key {
                    Key::Left => -onwards,
                    Key::Right => onwards,
                    Key::Up => -1,
                    _ => 1,
                };

                desk.post().send(Message::Goes(by));
                Heeded::Anew
            }

            _ => Heeded::Not,
        }
    }

    fn hears_the_pointer(&mut self, input: Input<'_>, desk: &mut Desk<Message>) -> Heeded {
        const CARRIED_FROM: f32 = 8.0;

        match input {
            Input::Pressed(at, button) => {
                self.is_walking = false;

                let is_given = self.looking.is_some() || !self.is_filming();
                let is_on_what_is_given = is_given && self.gives_lies.get().holds(at.0, at.1);

                self.pressed_at =
                    (button == PointerButton::Left && is_on_what_is_given).then_some(at);

                if self.pressed_at.is_some() {
                    return Heeded::AsBefore;
                }
            }

            Input::Pointed(Some(at)) => {
                let is_carried = self
                    .pressed_at
                    .is_some_and(|from| (at.0 - from.0).hypot(at.1 - from.1) >= CARRIED_FROM);

                if is_carried {
                    self.pressed_at = None;
                    self.carries(desk);
                    return Heeded::AsBefore;
                }
            }

            Input::Released(..) => {
                if self.pressed_at.take().is_some() && self.looking.is_none() {
                    desk.post().send(Message::Looks);
                    return Heeded::AsBefore;
                }
            }

            Input::Pointed(None) => self.pressed_at = None,
            _ => {}
        }

        Heeded::Not
    }

    fn carries(&self, desk: &mut Desk<Message>) {
        let Some(take) = self.in_hand() else {
            return;
        };
        let seen = self
            .looking
            .as_ref()
            .and_then(|looking| looking.picture.as_ref())
            .map(|picture| made_small(&picture.copied()))
            .or_else(|| self.thumb.clone());

        desk.carry(vde_toolkit::Carried {
            paths: vec![take.path.clone()],
            seen,
        });
    }

    pub fn menu_of_a_take(&self) -> Vec<Vec<Entry<Message>>> {
        if self.in_hand().is_none() {
            return Vec::new();
        }

        let entry = |icon, text: &str, means, chord: Option<Chord>| Entry {
            chords: chord.iter().map(ToString::to_string).collect(),
            ..values::entry(icon, text, means)
        };
        let alone = |key| Some(Chord::new(Modifiers::NONE, key));

        let open = if self.looking.is_none() {
            entry(
                Icon::Open,
                common::open(),
                Message::Looks,
                alone(Key::Letter('l')),
            )
        } else {
            entry(
                Icon::Open,
                common::open(),
                Message::Opens,
                alone(Key::Enter),
            )
        };

        vec![
            vec![
                open,
                entry(
                    Icon::Copy,
                    common::copy(),
                    Message::Copies,
                    Some(Chord::new(Modifiers::CONTROL, Key::Letter('c'))),
                ),
                entry(
                    Icon::FolderOpen,
                    words::show_in_folder(),
                    Message::ShowsInFolder,
                    None,
                ),
            ],
            vec![entry(
                Icon::Trash,
                words::move_to_bin(),
                Message::Bins,
                alone(Key::Delete),
            )],
        ]
    }

    fn cameras_and_microphones(&self) -> Vec<Vec<Entry<Message>>> {
        let used = self.used.as_ref().map(|(name, _)| name);
        let cameras = self
            .cameras
            .iter()
            .map(|camera| {
                values::one_of_them(
                    camera.label.clone(),
                    Some(&camera.name) == used,
                    Message::Chooses(camera.name.clone()),
                )
            })
            .collect();

        if !self.films() {
            return vec![cameras];
        }

        let chosen = self.microphone();
        let microphones = self
            .microphones
            .iter()
            .map(|device| {
                values::one_of_them(
                    device.name.clone(),
                    chosen
                        .flatten()
                        .is_some_and(|one| one.index == device.index),
                    Message::Listens(Some(device.name.clone())),
                )
            })
            .chain([values::one_of_them(
                words::no_microphone().to_owned(),
                chosen.is_none(),
                Message::Listens(Some(String::new())),
            )])
            .collect();

        vec![cameras, microphones]
    }

    fn app_menu(&self) -> Vec<Vec<Entry<Message>>> {
        let can_be_put_back = self.lensed().is_some_and(|camera| !camera.knobs.is_empty());
        let saves_mirrored = values::one_of_them(
            words::save_mirrored().to_owned(),
            self.kept.saves_mirrored,
            Message::SavesMirrored,
        );
        let put_back = values::entry(Icon::Undo, words::put_back(), Message::PutsBack);

        vec![
            [Some(saves_mirrored), can_be_put_back.then_some(put_back)]
                .into_iter()
                .flatten()
                .collect(),
            vec![
                Entry {
                    chords: vec![Chord::new(Modifiers::CONTROL, Key::Letter(',')).to_string()],
                    ..values::entry(
                        Icon::Settings,
                        common::settings(),
                        Message::Own(OwnAsked::Open),
                    )
                },
                values::entry(Icon::Info, words::about(), Message::About),
            ],
        ]
    }
}

impl App for Camera {
    type Message = Message;

    fn title(&self) -> String {
        words::camera().to_owned()
    }

    fn icon(&self) -> Option<Picture> {
        self.icons.0.clone()
    }

    fn about(&self) -> Option<About> {
        Some(About {
            name: words::camera(),
            sentence: words::camera_about(),
            picture: self.icons.1.clone(),
        })
    }

    fn size(&self) -> Size {
        Size {
            width: 1052,
            height: 628,
        }
    }

    fn least_size(&self) -> Size {
        Size {
            width: 480,
            height: 300,
        }
    }

    fn pointer(&self) -> &'static str {
        "default"
    }

    fn page(&self) -> String {
        match &self.looking {
            Some(looking) => format!("look:{}", looking.at),
            None => "live".to_owned(),
        }
    }

    fn view(&self) -> Element<Message> {
        view::window(self)
    }

    fn begin(&mut self, desk: &mut Desk<Message>) {
        let post = desk.post();

        thread::spawn(move || {
            const SMALL: u32 = 18;
            const LARGE: u32 = 128;

            let drawn = |side| own_icons::drawn(own_icons::CAMERA, side, None);

            post.send(Message::Icons(drawn(SMALL), drawn(LARGE)))
        });

        let post = desk.post();
        let coders = self.world.coders();

        thread::spawn(move || {
            if can_film(&coders) {
                post.send(Message::CanFilm);
            }
        });

        let post = desk.post();
        let eye = self.world.eye(Box::new(move |sight| {
            post.send(Message::Sight(sight));
        }));

        match eye {
            Ok(eye) => {
                eye.order(Order::Mirrored(self.kept.is_mirrored));
                self.eye = Some(eye);
            }

            Err(error) => {
                eprintln!("vde-camera: {error}");
                self.stage = Stage::Unreachable;
            }
        }

        self.finds_the_takes(desk);
        desk.give_the_keys_to_an_area(view::SHUTTER);

        let post = desk.post();

        self.thumbs
            .begin(move |path, small| post.send(Message::Small(path, small)));
    }

    fn comes_into_sight(&mut self, is_seen: bool, _: &mut Desk<Message>) {
        self.comes_forward_or_leaves(is_seen);
    }

    fn asked_to_close(&mut self, desk: &mut Desk<Message>) {
        if self.is_filming() {
            self.is_closing = true;
            self.ends_the_film();
        } else {
            desk.close();
        }
    }

    fn settled(&mut self, settings: &Settings, _: &mut Desk<Message>) {
        self.own.settled(settings);
        self.text_share = settings.text_of(&vde_toolkit::own_name()).share() as f32;
    }

    fn is_fitted(&mut self, width: f32, height: f32) -> bool {
        let has_changed = (self.width, self.height) != (width, height);

        (self.width, self.height) = (width, height);
        has_changed
    }

    fn title_buttons(&self) -> Vec<TitleButton<Message>> {
        if self.own.is_in_front() {
            return Vec::new();
        }

        let entries = self.app_menu();

        vec![
            TitleButton {
                means: Some(Message::OpensTheFolder),
                ..TitleButton::of(Icon::FolderOpen, words::open_folder())
            },
            TitleButton {
                menu: Some(Rc::new(move || entries.clone())),
                ..TitleButton::of(Icon::More, words::more())
            },
        ]
    }

    fn title_word(&self) -> Option<TitleWord<Message>> {
        let camera = self
            .lensed()
            .filter(|_| !self.own.is_in_front())
            .filter(|_| {
                !matches!(
                    self.stage,
                    Stage::Asking | Stage::Refused | Stage::Unreachable | Stage::NoCamera
                )
            })?;
        let menu = (!self.is_filming()).then(|| values::menu_of(self.cameras_and_microphones()));

        Some(TitleWord {
            text: camera.label.clone(),
            told: words::which_camera().to_owned(),
            menu,
        })
    }

    fn opens_above(&self) -> Option<f32> {
        (!self.own.is_in_front()).then_some(values::ABOVE_THE_LINE)
    }

    fn is_of_cards(&self, leaf: &str) -> bool {
        leaf == values::MORE || dials::Sort::of_the_leaf(leaf).is_some()
    }

    fn has_settings(&self) -> bool {
        true
    }

    fn settings_tab(&self) -> SettingsTab {
        self.own.tab()
    }

    fn opens_its_settings(&self) -> Option<Message> {
        Some(Message::Own(OwnAsked::Open))
    }

    fn leaf(&self, name: &str) -> Option<Leaf<Message>> {
        self.own.leaf(name).or_else(|| values::leaf(self, name))
    }

    fn leaf_turned(&mut self, _: &'static str, is_open: bool, _: &mut Desk<Message>) {
        if !is_open {
            self.own.leaf_turned();
        }
    }

    fn stepped(&self, stepping: Stepping, _: Option<&str>) -> Option<Message> {
        let goes_back =
            stepping == Stepping::Back && self.looking.is_some() && !self.own.is_in_front();

        goes_back.then_some(Message::Back)
    }

    fn commands(&self) -> Vec<Command<Message>> {
        let mut all = self.own.commands();

        if self.own.is_in_front() {
            return all;
        }

        let letter = |letter| Chord::new(Modifiers::NONE, Key::Letter(letter));
        let control = |letter| Chord::new(Modifiers::CONTROL, Key::Letter(letter));
        let command = |icon, name: &str, means, chord| Command::new(icon, name, means).on(chord);

        all.push(command(
            Icon::Close,
            common::close(),
            Message::Closes,
            control('w'),
        ));
        all.push(command(
            Icon::Fill,
            words::full_screen(),
            Message::FillsTheScreen,
            Chord::new(Modifiers::NONE, Key::Function(11)),
        ));
        all.push(command(
            Icon::Fill,
            words::full_screen(),
            Message::FillsTheScreen,
            letter('f'),
        ));

        if self.looking.is_none() {
            all.extend([
                command(
                    Icon::Camera,
                    words::photo(),
                    Message::Films(false),
                    letter('p'),
                ),
                command(Icon::Film, words::film(), Message::Films(true), letter('v')),
                command(Icon::Timer, words::timer(), Message::Times, letter('t')),
                command(
                    Icon::Exchange,
                    words::mirror(),
                    Message::Mirrors,
                    letter('m'),
                ),
            ]);

            if self.last().is_some() {
                all.push(command(
                    Icon::Image,
                    words::last_taken(),
                    Message::Looks,
                    letter('l'),
                ));
            }
        }

        if self.in_hand().is_some() {
            all.extend([
                command(Icon::Copy, common::copy(), Message::Copies, control('c')),
                command(
                    Icon::Trash,
                    words::move_to_bin(),
                    Message::Bins,
                    Chord::new(Modifiers::NONE, Key::Delete),
                ),
                command(
                    Icon::Folder,
                    words::show_in_folder(),
                    Message::ShowsInFolder,
                    Chord::new(Modifiers::CONTROL | Modifiers::SHIFT, Key::Letter('o')),
                ),
            ]);
        }

        if self.binned.is_some() {
            all.push(command(
                Icon::Undo,
                common::undo(),
                Message::Undoes,
                control('z'),
            ));
        }

        all
    }

    fn hears(
        &mut self,
        input: Input<'_>,
        _: Rect,
        _: &Measure,
        desk: &mut Desk<Message>,
    ) -> Heeded {
        if self.own.is_in_front() {
            return Heeded::Not;
        }

        match input {
            Input::Key(event) => self.hears_a_key(event, desk),
            _ => self.hears_the_pointer(input, desk),
        }
    }

    fn update(&mut self, message: Message, desk: &mut Desk<Message>) {
        match message {
            Message::Icons(small, large) => self.icons = (small, large),
            Message::Sight(sight) => self.sees(sight, desk),

            Message::CanFilm => {
                self.can_film = true;
                self.hears_the_microphones_where_films_are_made(desk);
                desk.renew_the_commands();
            }

            Message::Heard(microphones) => self.microphones = microphones,
            Message::Found(takes) => self.has_found(takes, desk),
            Message::Drawn(path, picture) => self.has_drawn(&path, picture),

            Message::Named(path, name) => {
                if let Stage::Busy { device, program } = &mut self.stage
                    && device.as_ref() == Some(&path)
                {
                    *program = Some(name);
                }
            }

            Message::Shutter => self.presses_the_shutter(desk),
            Message::Counted(number) => self.counts(number, desk),

            Message::Brightens => self.is_dimmed = false,

            Message::Taken(Ok((take, thumb))) => {
                self.keeps_the_take(take);
                self.thumb = Some(thumb);
                desk.renew_the_commands();
            }

            Message::Taken(Err(why)) => {
                eprintln!("vde-camera: {why}");
                desk.say(words::photo_failed());
            }

            Message::Films(takes_films) => self.takes_films(takes_films, desk),
            Message::Times => self.cycles_the_timer(),
            Message::TimesBy(seconds) => self.times_by(seconds),

            Message::Mirrors => {
                self.kept.is_mirrored = !self.kept.is_mirrored;
                self.keeps();
                self.order(Order::Mirrored(self.kept.is_mirrored));
            }

            Message::Chooses(camera) => {
                self.kept.camera = Some(camera);
                self.keeps();
                self.chooses_anew();
            }

            Message::Sized(size) => {
                self.of_the_camera(|of| of.size = Some(size));
                self.chooses_anew();
            }

            Message::Paced(rate) => {
                self.of_the_camera(|of| of.rate = Some(rate));
                self.chooses_anew();
            }

            Message::Listens(microphone) => {
                self.of_the_camera(|of| of.microphone = microphone);
            }

            Message::SavesMirrored => {
                self.kept.saves_mirrored = !self.kept.saves_mirrored;
                self.keeps();
            }

            Message::Turns(knob, value) => self.turns(knob, value),
            Message::Slides(knob, value) => self.slides(knob, value),
            Message::Strokes(knob, stroke) => self.strokes(knob, stroke),
            Message::PutsBack => self.puts_back(),
            Message::PutsBackOne(sort) => self.puts_back_one(sort),

            Message::Silences => {
                if let Some(filmed) = &mut self.filmed {
                    filmed.is_silent = !filmed.is_silent;

                    if let Some(running) = &filmed.running {
                        running.is_silenced(filmed.is_silent);
                    }
                }
            }

            Message::Filming(reached) => self.hears_of_the_film(reached, desk),
            Message::AsksAgain => self.order(Order::AskAgain),

            Message::TriesAgain => {
                self.stage = Stage::Starting;
                self.order(Order::Again);
            }

            Message::UsesAnother => {
                let at = self.used.as_ref().and_then(|(name, _)| {
                    self.cameras.iter().position(|camera| camera.name == *name)
                });
                let next = at.map_or(0, |at| (at + 1) % self.cameras.len().max(1));

                if let Some(camera) = self.cameras.get(next) {
                    self.kept.camera = Some(camera.name.clone());
                    self.keeps();
                    self.stage = Stage::Starting;
                    self.chooses_anew();
                }
            }

            Message::Looks => {
                if !self.takes.is_empty() && !self.is_filming() {
                    self.looks_at(self.takes.len() - 1, desk);
                    self.shows_the_hint(desk);
                }
            }

            Message::LooksAt(at) => {
                if self
                    .looking
                    .as_ref()
                    .is_some_and(|looking| looking.at != at)
                {
                    self.looks_at(at, desk);
                }
            }

            Message::Small(path, small) => self.learns_a_small_one(path, small),

            Message::Weighed(path, bytes) => {
                if self.looked_at().is_some_and(|take| take.path == path)
                    && let Some(looking) = &mut self.looking
                {
                    looking.bytes = Some(bytes);
                }
            }

            Message::Goes(by) => {
                if let Some(at) = self.looking.as_ref().map(|looking| looking.at) {
                    let next = at
                        .saturating_add_signed(-by)
                        .min(self.takes.len().saturating_sub(1));

                    if next != at {
                        self.looks_at(next, desk);
                    }
                }
            }

            Message::Back => self.goes_back(desk),
            Message::Opens => self.opens_the_take(desk),
            Message::Copies => self.copies(desk),

            Message::ShowsInFolder => {
                if let Some(take) = self.in_hand() {
                    show_in_files(&["--show".as_ref(), take.path.as_os_str()], desk);
                }
            }

            Message::Bins => {
                if !self.is_filming() {
                    self.bins(desk);
                }
            }

            Message::Binned(Ok(done)) => self.has_binned(done, desk),

            Message::Binned(Err(why)) => {
                eprintln!("vde-camera: {why}");
                desk.say(words::not_binned());
            }

            Message::Undoes => self.undoes(desk),

            Message::Undone(trouble) => {
                if let Some(why) = trouble {
                    eprintln!("vde-camera: {why}");
                }

                self.finds_the_takes(desk);
            }

            Message::Forgets(number) => {
                if self
                    .binned
                    .as_ref()
                    .is_some_and(|(known, _)| *known == number)
                {
                    self.binned = None;
                    desk.renew_the_commands();
                }
            }

            Message::HintOver(number) => {
                if self.hint == Some(number) {
                    self.hint = None;
                }
            }

            Message::OpensTheFolder => {
                let sort = if self.films() {
                    Sort::Film
                } else {
                    Sort::Photo
                };

                open_the_folder(self.folders.of(sort).to_path_buf(), desk);
            }

            Message::Shows(folder) => show_in_files(&[folder.as_os_str()], desk),
            Message::FillsTheScreen => self.fills_the_screen(desk),
            Message::Closes => self.asked_to_close(desk),

            Message::Own(asked) => {
                self.own.update(asked, desk);
                self.takes_the_newest();
            }

            Message::About => desk.show_the_about(),
            Message::Say(said) => desk.say(said),
        }
    }
}

fn after(time: Duration, message: Message, desk: &Desk<Message>) {
    let post = desk.post();

    thread::spawn(move || {
        thread::sleep(time);
        post.send(message)
    });
}

fn draw_from_the_disk(take: Take, side: u32, desk: &Desk<Message>) {
    let post = desk.post();

    thread::spawn(move || {
        let Take { path, sort } = take;

        let picture = match sort {
            Sort::Photo => vde_picture::preview(&path, side, false)
                .inspect_err(|error| eprintln!("vde-camera: {}: {error}", path.display()))
                .ok()
                .map(Picture::from),
            Sort::Film => still_of_a_film(&path, side),
        };

        post.send(Message::Drawn(path, picture))
    });
}

fn weigh(path: PathBuf, desk: &Desk<Message>) {
    let post = desk.post();

    thread::spawn(move || {
        if let Ok(about) = fs::metadata(&path) {
            post.send(Message::Weighed(path, about.len()));
        }
    });
}

fn name_of_the_program(program: PathBuf, desk: &Desk<Message>) {
    let post = desk.post();

    thread::spawn(move || {
        let entries = vde_programs::all();
        let (entry, name) = vde_programs::kept_by(&entries, &program.to_string_lossy());
        let name = entry.map(|entry| entry.name.clone()).or(name);

        if let Some(name) = name {
            post.send(Message::Named(program, name));
        }
    });
}

fn open_the_folder(folder: PathBuf, desk: &Desk<Message>) {
    let post = desk.post();

    thread::spawn(move || {
        if let Err(error) = fs::create_dir_all(&folder) {
            eprintln!("vde-camera: {}: {error}", folder.display());
        }

        post.send(Message::Shows(folder));
    });
}

fn show_in_files(arguments: &[&std::ffi::OsStr], desk: &Desk<Message>) {
    const FILES: &str = "vde-files";

    let started = env::current_exe().and_then(|this| {
        Process::new(this.with_file_name(FILES))
            .args(arguments)
            .envs(vde_toolkit::said_to_a_new_program())
            .stdin(Stdio::null())
            .spawn()
    });

    match started {
        Ok(mut begun) => {
            thread::spawn(move || begun.wait());
        }

        Err(error) => {
            eprintln!("vde-camera: {FILES} could not be started: {error}");
            desk.post().send(Message::Say(words::not_opened()));
        }
    }
}
