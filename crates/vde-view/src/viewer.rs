use std::{
    cell::RefCell,
    collections::HashMap,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{Arc, mpsc::channel},
    thread,
    time::Duration,
};

use vde_core::{Chord, Key, Keypad, Modifiers, Picture, Rgb, Size};
use vde_dates::Dates;
use vde_picture::Headroom;
use vde_programs::{Dress, Mimes, own_icons};
use vde_toolkit::{
    About, App, Area, Canvas, Carried, Closer, Command, Desk, Drawn, Element, Gives, Ground, Hand,
    Heeded, Input, Leaf, Look, Looking, Piece, Stepping, TitleButton, Tone, Wide,
    config::{self, Settings},
    is_leftward_now,
    theme::Appearance,
    wayland,
    widgets::{Entry, Icon, Measure, Rect, Sketch},
};
use vde_words::common;
use vde_work::{Bin, Done, Going, Orders, Outcome, Sorting, Watch, Work, name_of};

use crate::{
    crop::{self, Crop},
    cropping::{self, Saved},
    error::Error,
    facts::Facts,
    folder::{self, Beside, Listed, Order},
    loading::{Held, Loader, Shown, Told},
    playing::{Frame, Player},
    programs, squares,
    thumbs::{self, Thumbs},
    turning::{Side, Turned, Turner, Why, back},
    words,
};

const FACTS: &str = "facts";
const STRIP: f32 = 72.0;
const CELL: f32 = thumbs::SIDE + 8.0;
const PITCH: f32 = CELL + 10.0;

#[derive(Clone, Debug)]
pub enum Message {
    Told(Told),
    Thumb(thumbs::Read),
    Beside(u64, Beside),
    SomethingChanged(PathBuf),
    Step(i32),
    Show(PathBuf),
    Dropped(Vec<PathBuf>),
    Open(PathBuf),
    First,
    Last,
    Look(Look),
    Turn(Side),
    Turned(Turned),
    Crop(crop::Told),
    Cropped(PathBuf, Result<Saved, Arc<Error>>),
    Frame(Frame),
    PlayOrPause,
    OneFrame,
    FillTheScreen,
    ShowOneAfterAnother,
    Tick(u64),
    Leave,
    Copy,
    ThrowAway,
    Undo,
    Thrown(PathBuf, Arc<Outcome>),
    BroughtBack(PathBuf, Arc<Outcome>),
    CopyIsGone(PathBuf, Arc<Outcome>),
    HangUp,
    Mark,
    ShowInItsFolder,
    Facts,
    ToldFacts(Facts),
    Failed(Arc<Error>),
    Icons(Option<Picture>, Option<Picture>),
}

#[derive(Debug)]
struct Slides {
    number: u64,
    is_paused: bool,
}

#[derive(Debug)]
enum Deed {
    Threw(PathBuf, Vec<Done>),
    Turned(PathBuf, Side),
    Copied(PathBuf),
    Replaced(PathBuf, Vec<Done>),
}

pub struct Viewer {
    all: Vec<PathBuf>,
    changed: HashMap<PathBuf, i64>,
    own_sorting: Option<Sorting>,
    orders_in: Option<PathBuf>,
    listings_asked: u64,
    listing_shown: u64,
    at: usize,
    number: u64,
    of_the_first: Option<(u32, u32)>,
    size: Size,
    wide: f32,
    tall: f32,
    loader: Loader,
    thumbs: Thumbs,
    closer: Option<(PathBuf, Rc<[Piece]>)>,
    last: RefCell<Option<Element<Message>>>,
    done: Vec<Deed>,
    turner: Turner,
    crop: Option<Crop>,
    player: Option<Player>,
    played: u64,
    facts: Option<Facts>,
    slides: Option<Slides>,
    slid: u64,
    fills_the_screen: bool,
    settings: Settings,
    mimes: Arc<Mimes>,
    watch: Option<Watch>,
    icon: Option<Picture>,
    big_icon: Option<Picture>,
    has_asked_for_the_icon: bool,
}

impl Viewer {
    pub fn of(picture: PathBuf, settings: Settings, mimes: Mimes) -> Self {
        const LARGEST: Size = Size {
            width: 2400,
            height: 1500,
        };

        let of_the_first = size_told_soon(&picture);
        let size = window_for(of_the_first, LARGEST);

        Self {
            all: vec![picture],
            changed: HashMap::new(),
            own_sorting: None,
            orders_in: Orders::place().and_then(|place| Some(place.parent()?.to_path_buf())),
            listings_asked: 0,
            listing_shown: 0,
            at: 0,
            number: 0,
            of_the_first,
            size,
            wide: size.width as f32,
            tall: size.height as f32,
            loader: Loader::default(),
            thumbs: Thumbs::default(),
            closer: None,
            last: RefCell::default(),
            done: Vec::new(),
            turner: Turner::default(),
            crop: None,
            player: None,
            played: 0,
            facts: None,
            slides: None,
            slid: 0,
            fills_the_screen: false,
            settings,
            mimes: Arc::new(mimes),
            watch: None,
            icon: None,
            big_icon: None,
            has_asked_for_the_icon: false,
        }
    }

    #[cfg(test)]
    pub fn shows_a_picture(&self) -> bool {
        self.shown()
            .is_some_and(|path| matches!(self.loader.held(path), Some(Held::Shown(_))))
    }

    #[cfg(test)]
    pub fn is_ready_for_the_next(&self) -> bool {
        self.shows_a_picture()
            && self.all.len() > 1
            && self
                .all
                .get(self.at + 1)
                .is_none_or(|path| matches!(self.loader.held(path), Some(Held::Shown(_))))
    }

    fn shown(&self) -> Option<&PathBuf> {
        self.all.get(self.at)
    }

    fn canvas(&self) -> String {
        format!("picture {}", self.number)
    }

    fn cells(&self) -> usize {
        let fit = (self.wide / PITCH).floor().max(1.0) as usize;

        (fit - 1) / 2
    }

    fn go_to(&mut self, at: usize) {
        if at != self.at {
            self.crop = None;
            self.at = at;
            self.number += 1;
        }

        self.gather();
    }

    fn step(&mut self, by: i32) {
        let at = self.at.saturating_add_signed(by as isize);

        self.go_to(at.min(self.all.len().saturating_sub(1)));
    }

    fn gather(&self) {
        const READY_ON_EACH_SIDE: i32 = 2;

        let near = |away: i32| self.all.get(self.at.checked_add_signed(away as isize)?);
        let outward =
            |farthest: i32| std::iter::once(0).chain((1..=farthest).flat_map(|away| [away, -away]));

        self.loader.want(
            outward(READY_ON_EACH_SIDE)
                .filter_map(near)
                .cloned()
                .collect(),
        );
        self.thumbs.want(
            outward(2 * self.cells() as i32)
                .skip(1 + 2 * READY_ON_EACH_SIDE as usize)
                .filter_map(near)
                .cloned(),
        );

        for path in outward(READY_ON_EACH_SIDE).filter_map(near) {
            self.see_small(path);
        }
    }

    fn see_small(&self, path: &Path) {
        if !self.thumbs.knows(path)
            && let Some(Held::Shown(shown)) = self.loader.held(path)
        {
            self.thumbs.see(path, &shown.halvings);
        }
    }

    fn is_broken(&self) -> bool {
        self.shown()
            .is_some_and(|path| matches!(self.loader.held(path), Some(Held::Broken)))
    }

    fn refuses_to_change_a_raw_file(&self, desk: &mut Desk<Message>) -> bool {
        let is_a_raw_file = self.shown().is_some_and(|path| {
            matches!(self.loader.held(path), Some(Held::Shown(shown)) if shown.is_only_looked_at)
        });

        if is_a_raw_file {
            desk.say(words::raw_is_only_looked_at());
        }

        is_a_raw_file
    }

    fn watch_the_folder(&self) {
        if let (Some(watch), Some(folder)) =
            (&self.watch, self.shown().and_then(|path| path.parent()))
        {
            let watched: Vec<PathBuf> = std::iter::once(folder.to_path_buf())
                .chain(self.orders_in.clone())
                .collect();

            watch.look_at_soon(&watched);
        }
    }

    fn look_at_what_changed(&mut self, folder: &Path, desk: &Desk<Message>) {
        let Some(shown) = self.shown().and_then(|path| path.parent()) else {
            return;
        };

        if folder == shown {
            self.look_for_what_lies_beside(desk);
        } else if self.orders_in.as_deref() == Some(folder) {
            let (shown, own_sorting, post) = (shown.to_path_buf(), self.own_sorting, desk.post());

            thread::spawn(move || {
                if Orders::of_the_person().of(&shown) != own_sorting {
                    post.send(Message::SomethingChanged(shown));
                }
            });
        }
    }

    fn look_at_what_was_dropped(&self, paths: Vec<PathBuf>, desk: &Desk<Message>) {
        let (post, mimes) = (desk.post(), Arc::clone(&self.mimes));
        let general = self.settings.files.clone();

        thread::spawn(move || {
            let order = Order::of_the_person(general);

            match folder::first_of_the_dropped(&paths, &order, &mimes) {
                Ok(Some(path)) => post.send(Message::Open(path)),
                Ok(None) => true,
                Err(error) => post.send(Message::Failed(Arc::new(error))),
            }
        });
    }

    fn open(&mut self, path: PathBuf, desk: &Desk<Message>) {
        if let Some(at) = self.all.iter().position(|there| *there == path) {
            self.go_to(at);
            return;
        }

        self.all = vec![path];
        self.at = 0;
        self.number += 1;
        self.crop = None;
        self.changed.clear();
        self.watch_the_folder();
        self.gather();
        self.look_for_what_lies_beside(desk);
    }

    fn look_for_what_lies_beside(&mut self, desk: &Desk<Message>) {
        let Some(shown) = self.shown().cloned() else {
            return;
        };
        let (post, mimes) = (desk.post(), Arc::clone(&self.mimes));
        let general = self.settings.files.clone();

        self.listings_asked += 1;

        let number = self.listings_asked;

        thread::spawn(move || {
            let order = Order::of_the_person(general);

            post.send(match folder::pictures_beside(&shown, &order, &mimes) {
                Ok(beside) => Message::Beside(number, beside),
                Err(error) => Message::Failed(Arc::new(error)),
            })
        });
    }

    fn lie_beside(&mut self, number: u64, Beside { own, all: listed }: Beside) {
        let Some(at) = self
            .shown()
            .and_then(|shown| listed.iter().position(|listed| listed.path == *shown))
            .filter(|_| number > self.listing_shown)
        else {
            return;
        };

        self.listing_shown = number;
        self.own_sorting = own;

        for Listed { path, changed } in &listed {
            if self.turner.is_awaited(path) {
                continue;
            }

            if self
                .changed
                .get(path)
                .is_some_and(|before| before != changed)
            {
                self.loader.forget(path);
                self.thumbs.forget(path);
            }
        }

        self.changed = listed
            .iter()
            .map(|listed| (listed.path.clone(), listed.changed))
            .collect();
        self.all = listed.into_iter().map(|listed| listed.path).collect();
        self.at = at;
        self.gather();
    }

    fn throw_away(&self, desk: &Desk<Message>) {
        let Some(path) = self.shown().cloned() else {
            return;
        };
        let post = desk.post();

        thread::spawn(move || {
            let outcome = done(Work::Bin(vec![path.clone()]));

            post.send(Message::Thrown(path, Arc::new(outcome)))
        });
    }

    fn is_thrown(&mut self, path: PathBuf, outcome: &Outcome, desk: &mut Desk<Message>) {
        if let Some(trouble) = outcome.failed.first() {
            desk.say(trouble.told.clone());
            return;
        }

        self.done
            .push(Deed::Threw(path.clone(), outcome.done.clone()));
        desk.say(words::moved_to_the_bin());

        self.leaves_out(&path, desk);
    }

    fn leaves_out(&mut self, path: &Path, desk: &mut Desk<Message>) {
        if self.all.len() == 1 {
            self.leave(desk);
            return;
        }

        if let Some(at) = self.all.iter().position(|there| there == path) {
            self.all.remove(at);

            if at < self.at || self.at == self.all.len() {
                self.at -= 1;
            }

            self.number += 1;
            self.gather();
        }
    }

    fn undo(&mut self, desk: &Desk<Message>) {
        let (path, all) = match self.done.pop() {
            Some(Deed::Threw(path, all)) => (path, all),

            Some(Deed::Turned(path, side)) => {
                self.turn(path, back(side), Why::TakenBack);
                return;
            }

            Some(Deed::Copied(path)) => {
                let post = desk.post();

                thread::spawn(move || {
                    let outcome = done(Work::Bin(vec![path.clone()]));

                    post.send(Message::CopyIsGone(path, Arc::new(outcome)))
                });
                return;
            }

            Some(Deed::Replaced(path, all)) => {
                let put = Work::Bin(vec![path.clone()]);
                let post = desk.post();

                thread::spawn(move || {
                    let binned = done(put);
                    let outcome = if binned.failed.is_empty() {
                        done(Work::Undo(all))
                    } else {
                        binned
                    };

                    post.send(Message::BroughtBack(path, Arc::new(outcome)))
                });
                return;
            }

            None => return,
        };
        let post = desk.post();

        thread::spawn(move || {
            let outcome = done(Work::Undo(all));

            post.send(Message::BroughtBack(path, Arc::new(outcome)))
        });
    }

    fn is_brought_back(&mut self, path: PathBuf, outcome: &Outcome, desk: &mut Desk<Message>) {
        if let Some(trouble) = outcome.failed.first() {
            desk.say(trouble.told.clone());
            return;
        }

        desk.say(words::brought_back());
        self.loader.forget(&path);
        self.thumbs.forget(&path);
        self.closer.take_if(|(closer, _)| *closer == path);

        match self.all.iter().position(|there| *there == path) {
            Some(at) => self.at = at,
            None => self.all.insert(self.at, path),
        }

        self.crop = None;
        self.number += 1;
        self.gather();
        self.look_for_what_lies_beside(desk);
    }

    fn turn(&mut self, path: PathBuf, side: Side, why: Why) {
        self.player.take_if(|player| player.path == path);
        self.loader.is_being_turned(&path, side);
        self.thumbs.turn(&path, side);
        self.closer.take_if(|(closer, _)| *closer == path);

        if let Some(at) = self.all.iter().position(|there| *there == path) {
            self.go_to(at);
        }

        self.turner.turn(path, side, why);
    }

    fn is_turned(&mut self, turned: Turned, desk: &mut Desk<Message>) {
        let Turned {
            path,
            side,
            why,
            changed,
        } = turned;

        self.turner.has_turned(&path);

        match changed {
            Ok(changed) => {
                self.changed.insert(path.clone(), changed);

                if why == Why::Asked {
                    self.done.push(Deed::Turned(path.clone(), side));
                }
            }

            Err(source) => {
                self.loader.is_being_turned(&path, back(side));
                self.thumbs.turn(&path, back(side));

                let error = match *source {
                    vde_picture::Error::CannotBeTurned { .. } => Error::CannotBeTurned,
                    _ => Error::NotTurned { source },
                };

                desk.say(error.to_string());
            }
        }

        if !self.turner.is_awaited(&path) {
            self.loader.is_written(&path);
        }
    }

    fn play_what_moves(&mut self, desk: &Desk<Message>) {
        let shown = self
            .shown()
            .filter(|path| {
                !self.turner.is_awaited(path)
                    && matches!(self.loader.held(path), Some(Held::Shown(shown)) if shown.is_moving)
            })
            .cloned();

        if shown.as_ref() == self.player.as_ref().map(|player| &player.path) {
            return;
        }

        self.player = shown.map(|path| {
            let post = desk.post();

            self.played += 1;
            Player::of(path, self.played, move |frame| {
                post.send(Message::Frame(frame))
            })
        });
    }

    fn begin_to_crop(&mut self, desk: &mut Desk<Message>) {
        if self.refuses_to_change_a_raw_file(desk) {
            return;
        }

        let Some(path) = self.shown().cloned() else {
            return;
        };

        match self.loader.held(&path) {
            Some(Held::Shown(shown)) if !shown.is_moving => {
                if self.fills_the_screen {
                    self.slides = None;
                    self.fill_the_screen(false, desk);
                }

                self.crop = Some(Crop::of(path, shown.size, shown.grid));
            }

            Some(Held::Shown(_)) => desk.say(words::cannot_be_cropped()),
            _ => {}
        }
    }

    fn scale_while_cropping(&self) -> f32 {
        let whole = self
            .shown()
            .and_then(|path| match self.loader.held(path)? {
                Held::Shown(shown) => Some(shown.size),
                Held::Broken => None,
            })
            .unwrap_or(self.size);

        (self.wide / whole.width.max(1) as f32)
            .min((self.tall - STRIP) / whole.height.max(1) as f32)
            .clamp(0.001, 1.0)
    }

    fn crop(&mut self, told: crop::Told, desk: &mut Desk<Message>) {
        let scale = self.scale_while_cropping();
        let Some(crop) = self.crop.as_mut().filter(|crop| !crop.is_being_saved) else {
            if matches!(told, crop::Told::Begins) && self.crop.is_none() {
                self.begin_to_crop(desk);
            }

            return;
        };
        let steps = |by: i32| (by as f32 / scale).round() as i32;

        match told {
            crop::Told::Begins | crop::Told::GivesUp => self.crop = None,
            crop::Told::Stroke(stroke) => crop.stroked(stroke, scale),
            crop::Told::Shape(shape) => crop.shape(shape),
            crop::Told::TurnsTheShape => crop.turn_the_shape(),
            crop::Told::Moves(right, down) => crop.moves((steps(right), steps(down))),
            crop::Told::Grows(right, down) => crop.grows((steps(right), steps(down))),
            crop::Told::KeepsTheStored(keeps) => crop.keeps_the_stored(keeps),

            crop::Told::Saves(keeps) => {
                crop.is_being_saved = true;

                let (path, part, post) = (crop.path.clone(), crop.frame, desk.post());
                let coding = crop.coding();

                thread::spawn(move || {
                    let saved = cropping::saved(&path, part, coding, keeps, &Bin::of_the_person());

                    post.send(Message::Cropped(path, saved.map_err(Arc::new)))
                });
            }
        }
    }

    fn is_cropped(
        &mut self,
        of: &Path,
        saved: Result<Saved, Arc<Error>>,
        desk: &mut Desk<Message>,
    ) {
        let awaited = self
            .crop
            .as_mut()
            .filter(|crop| crop.is_being_saved && crop.path == of);
        let is_awaited = awaited.is_some();

        let Saved { path, before } = match saved {
            Ok(saved) => saved,

            Err(error) => {
                if let Some(crop) = awaited {
                    crop.is_being_saved = false;
                }

                desk.say(error.to_string());
                return;
            }
        };

        if is_awaited || before.is_some() {
            self.crop.take_if(|crop| crop.path == of);
            self.number += u64::from(self.shown().is_some_and(|shown| shown == of));
        }

        if let Some(before) = before {
            desk.say(words::replaced());
            self.loader.forget(&path);
            self.thumbs.forget(&path);
            self.closer = None;
            self.done.push(Deed::Replaced(path, before));
        } else {
            desk.say(words::saved_as(name_of(&path)));
            self.done.push(Deed::Copied(path.clone()));

            if !self.all.contains(&path)
                && let Some(at) = self.all.iter().position(|there| there == of)
            {
                self.all.insert(at + 1, path);

                if is_awaited {
                    self.at = at + 1;
                } else if at < self.at {
                    self.at += 1;
                }
            }
        }

        self.gather();
        self.look_for_what_lies_beside(desk);
    }

    fn frame_of(&self, path: &Path) -> Option<&Arc<[Picture]>> {
        self.player
            .as_ref()
            .filter(|player| player.path == path)?
            .frame
            .as_ref()
    }

    fn ask_for_the_facts(&self, desk: &Desk<Message>) {
        let Some(path) = self.shown().cloned() else {
            return;
        };
        let size = match self.loader.held(&path) {
            Some(Held::Shown(shown)) => Some((shown.size.width, shown.size.height)),
            _ => None,
        };
        let (post, mimes) = (desk.post(), Arc::clone(&self.mimes));
        let hours = self.settings.time.hours;

        thread::spawn(move || {
            let dates = Dates::of_the_person(hours);

            post.send(Message::ToldFacts(Facts::of(path, size, &mimes, &dates)))
        });
    }

    fn hang_up(&self, desk: &Desk<Message>) {
        let Some(path) = self.shown().cloned() else {
            return;
        };
        let post = desk.post();

        thread::spawn(move || {
            if let Err(source) = Settings::change(|settings| {
                settings.wallpaper.picture = Some(path);
                settings.wallpaper.screens.clear();
            }) {
                post.send(Message::Failed(Arc::new(Error::NotHungUp { source })));
            }
        });
    }

    fn starts(&self, program: &'static str, how: &'static str, desk: &mut Desk<Message>) {
        if let Some(path) = self.shown()
            && let Err(error) = programs::start(program, how, path)
        {
            desk.say(error.to_string());
        }
    }

    fn fill_the_screen(&mut self, fills: bool, desk: &mut Desk<Message>) {
        self.fills_the_screen = fills;
        desk.fill_the_screen(fills);
    }

    fn leave(&mut self, desk: &mut Desk<Message>) {
        if self.crop.take().is_some() {
            return;
        }

        if self.slides.take().is_some() || self.fills_the_screen {
            self.fill_the_screen(false, desk);
        } else {
            desk.close();
        }
    }

    fn show_one_after_another(&mut self, desk: &mut Desk<Message>) {
        if let Some(slides) = &mut self.slides {
            slides.is_paused = !slides.is_paused;
        } else {
            self.slides = Some(Slides {
                number: 0,
                is_paused: false,
            });
            self.fill_the_screen(true, desk);
        }

        self.await_the_next(desk);
    }

    fn await_the_next(&mut self, desk: &Desk<Message>) {
        const EACH: Duration = Duration::from_secs(5);

        let Some(slides) = self.slides.as_mut().filter(|slides| !slides.is_paused) else {
            return;
        };

        self.slid += 1;
        slides.number = self.slid;

        let (number, post) = (self.slid, desk.post());

        thread::spawn(move || {
            thread::sleep(EACH);
            post.send(Message::Tick(number))
        });
    }

    fn tick(&mut self, number: u64, desk: &Desk<Message>) {
        let is_due = self
            .slides
            .as_ref()
            .is_some_and(|slides| slides.number == number && !slides.is_paused);

        if is_due {
            let next = (self.at + 1) % self.all.len().max(1);

            self.go_to(next);
            self.await_the_next(desk);
        }
    }

    fn piece_of(&self, path: &Path, shown: &Shown) -> Canvas<Message> {
        let frame = self.frame_of(path);
        let closer = self
            .closer
            .as_ref()
            .filter(|(closer, _)| closer == path && frame.is_none())
            .map(|(_, pieces)| Closer {
                than: shown.scale(),
                pieces: Rc::clone(pieces),
            });

        let crop = self.crop.as_ref().filter(|crop| crop.path == path);
        let carried = Carried {
            paths: vec![path.to_path_buf()],
            seen: self.thumbs.of(path),
        };

        Canvas {
            key: if crop.is_some() {
                format!("crop {}", self.number)
            } else {
                self.canvas()
            },
            size: shown.size,
            tall: 0.0,
            pieces: Rc::from([frame.map_or_else(
                || shown.piece(),
                |frame| Piece {
                    halvings: Arc::clone(frame),
                    ..shown.piece()
                },
            )]),
            closer,
            under: shown.is_see_through.then(squares::behind_a_picture),
            over: crop.map(Crop::drawing),
            hand: if crop.is_some() {
                Hand::Draws(Rc::new(|stroke| Message::Crop(crop::Told::Stroke(stroke))))
            } else {
                Hand::Looks(Rc::new(Message::Step))
            },
            gives: crop
                .is_none()
                .then(|| Rc::new(move || carried.clone()) as Gives),
            lies_in: None,
        }
    }

    fn picture(&self) -> Vec<Element<Message>> {
        let Some(path) = self.shown() else {
            return vec![Element::Spread];
        };

        match self.loader.held(path) {
            Some(Held::Shown(shown)) => {
                let canvas = Element::Canvas(self.piece_of(path, &shown));

                self.last.replace(Some(canvas.clone()));
                vec![canvas.takes(Message::Dropped)]
            }

            Some(Held::Broken) => vec![
                Element::Spread,
                Element::Hollow(
                    Icon::Image,
                    words::cannot_be_opened().to_owned(),
                    words::damaged_or_unknown().to_owned(),
                ),
                Element::Spread,
            ],

            None => vec![self.last.borrow().clone().unwrap_or(Element::Spread)],
        }
    }

    fn strip(&self) -> Element<Message> {
        let around = self.cells() as isize;

        let cells = (-around..=around)
            .map(|away| {
                self.at
                    .checked_add_signed(away)
                    .and_then(|at| self.all.get(at))
                    .map_or_else(nothing, |path| self.cell(path, away == 0))
            })
            .collect();

        Element::middle(Element::beside(cells))
    }

    fn cell(&self, path: &Path, is_shown: bool) -> Element<Message> {
        const RING: f32 = 2.0;
        const ROUND: f32 = 6.0;
        const SIGN: f32 = 18.0;

        let picture = self.thumbs.of(path);
        let drawn = Element::Drawn(Drawn {
            wide: Some(CELL),
            tall: CELL,
            draw: Rc::new(move |cell, on| {
                let side = on.of(thumbs::SIDE);
                let rect = cell.centered(side, side);

                match &picture {
                    Some(picture) => on.picture(rect, picture),

                    None => {
                        let (raised, faint) = (on.wear.raised, on.wear.off);

                        on.fill(rect, raised, on.of(ROUND));
                        on.icon_within(rect, SIGN, Icon::Image, faint, raised);
                    }
                }

                if is_shown {
                    let round = ROUND + (CELL - thumbs::SIDE) / 2.0;

                    on.border(cell, on.wear.accent, on.of(round), on.of(RING));
                }
            }),
        });
        let name = path.display().to_string();

        Element::gliding(
            name.clone(),
            Element::Area(Box::new(Area {
                wide: Wide::Fixed(CELL),
                means: (!is_shown).then(|| Message::Show(path.to_path_buf())),
                told: Some(name_of(path)),
                ..Area::of(name, drawn)
            })),
        )
    }

    fn entries(&self) -> Vec<Vec<Entry<Message>>> {
        if self.crop.is_some() {
            return Vec::new();
        }

        let entry = |icon, text: &str, chord: Chord, means| Entry {
            means,
            icon,
            text: text.to_owned(),
            about: String::new(),
            chords: vec![chord.to_string()],
            marked: None,
        };
        let control = |letter| Chord::new(Modifiers::CONTROL, Key::Letter(letter));
        let plain = |key| Chord::new(Modifiers::NONE, key);

        let plays = self.player.as_ref().map(|player| {
            let (icon, text) = if player.is_paused() {
                (Icon::Play, words::play())
            } else {
                (Icon::Paused, words::pause())
            };

            entry(icon, text, plain(Key::Letter('p')), Message::PlayOrPause)
        });

        let turns = vec![
            entry(
                Icon::Restart,
                words::turn_right(),
                plain(Key::Letter('r')),
                Message::Turn(Side::Right),
            ),
            entry(
                Icon::TurnBack,
                words::turn_left(),
                Chord::new(Modifiers::SHIFT, Key::Letter('r')),
                Message::Turn(Side::Left),
            ),
            entry(
                Icon::Crop,
                words::crop(),
                plain(Key::Letter('c')),
                Message::Crop(crop::Told::Begins),
            ),
        ];

        vec![
            plays.into_iter().chain(turns).collect(),
            vec![
                entry(Icon::Copy, common::copy(), control('c'), Message::Copy),
                entry(
                    Icon::Pencil,
                    words::add_marks(),
                    control('e'),
                    Message::Mark,
                ),
            ],
            vec![
                entry(
                    Icon::Image,
                    words::use_as_wallpaper(),
                    control('b'),
                    Message::HangUp,
                ),
                entry(
                    Icon::Play,
                    words::slide_show(),
                    plain(Key::Function(5)),
                    Message::ShowOneAfterAnother,
                ),
                entry(
                    Icon::Fill,
                    words::full_screen(),
                    plain(Key::Function(11)),
                    Message::FillTheScreen,
                ),
                entry(
                    Icon::Folder,
                    words::show_in_folder(),
                    Chord::new(Modifiers::CONTROL | Modifiers::SHIFT, Key::Letter('o')),
                    Message::ShowInItsFolder,
                ),
            ],
            vec![entry(
                Icon::Trash,
                words::move_to_the_bin(),
                plain(Key::Delete),
                Message::ThrowAway,
            )],
        ]
    }

    fn crops_by_key(&self, key: Key, is_shifted: bool) -> Option<Message> {
        const FAR: i32 = 10;

        let goes = |right: i32, down: i32| {
            if is_shifted {
                crop::Told::Grows(right * FAR, down * FAR)
            } else {
                crop::Told::Moves(right * FAR, down * FAR)
            }
        };

        self.crop.as_ref()?;

        Some(Message::Crop(match key {
            Key::Right => goes(1, 0),
            Key::Left => goes(-1, 0),
            Key::Down => goes(0, 1),
            Key::Up => goes(0, -1),
            Key::Enter => crop::Told::Saves(crop::Keeps::Both),
            Key::Escape | Key::Letter('c') => crop::Told::GivesUp,
            _ => return None,
        }))
    }

    fn does_by_key(&self, key: Key, desk: &mut Desk<Message>) -> Option<Message> {
        const PART_OF_THE_VIEW: f32 = 0.2;

        let aside = |by: (f32, f32), step: Option<i32>, desk: &mut Desk<Message>| {
            let otherwise = step.map_or(Message::Step(0), Message::Step);

            desk.look_aside(self.canvas(), by, otherwise);
            Message::Step(0)
        };
        let forward = if is_leftward_now() { -1 } else { 1 };

        Some(match key {
            Key::Right => aside((PART_OF_THE_VIEW, 0.0), Some(forward), desk),
            Key::Left => aside((-PART_OF_THE_VIEW, 0.0), Some(-forward), desk),
            Key::Down => aside((0.0, PART_OF_THE_VIEW), None, desk),
            Key::Up => aside((0.0, -PART_OF_THE_VIEW), None, desk),

            Key::Letter(' ') if self.slides.is_some() => Message::ShowOneAfterAnother,
            Key::PageDown | Key::Letter(' ') => Message::Step(1),
            Key::PageUp | Key::Backspace => Message::Step(-1),
            Key::Home => Message::First,
            Key::End => Message::Last,

            Key::Letter('+' | '=') | Key::Keypad(Keypad::Add) => Message::Look(Look::Closer(1.0)),
            Key::Letter('-') | Key::Keypad(Keypad::Subtract) => Message::Look(Look::Closer(-1.0)),
            Key::Letter('0') | Key::Keypad(Keypad::Digit(0)) => Message::Look(Look::Fitted),
            Key::Letter('1') | Key::Keypad(Keypad::Digit(1)) => Message::Look(Look::PixelByPixel),
            Key::Letter('.') => Message::OneFrame,
            Key::Letter('i') => Message::Facts,
            Key::Letter('f') => Message::FillTheScreen,
            Key::Escape => Message::Leave,
            _ => return None,
        })
    }
}

impl App for Viewer {
    type Message = Message;

    fn title(&self) -> String {
        self.shown().map_or_else(String::new, |path| name_of(path))
    }

    fn title_beside(&self) -> Option<String> {
        (self.all.len() > 1)
            .then(|| words::place_of(self.all.len() as u64, (self.at + 1).to_string()))
    }

    fn icon(&self) -> Option<Picture> {
        self.icon.clone()
    }

    fn about(&self) -> Option<About> {
        Some(About {
            name: words::pictures(),
            sentence: words::about_sentence(),
            picture: self.big_icon.clone(),
        })
    }

    fn size(&self) -> Size {
        self.size
    }

    fn size_within(&self, most: Size) -> Size {
        window_for(self.of_the_first, most)
    }

    fn least_size(&self) -> Size {
        Size {
            width: 420,
            height: 300,
        }
    }

    fn is_fitted(&mut self, width: f32, height: f32) -> bool {
        let before = self.cells();

        self.wide = width;
        self.tall = height;

        let has_changed = self.cells() != before;

        if has_changed {
            self.gather();
        }

        has_changed
    }

    fn title_buttons(&self) -> Vec<TitleButton<Message>> {
        const WIDE_ENOUGH_FOR_ALL: f32 = 700.0;
        const WIDE_ENOUGH_TO_TURN: f32 = 520.0;

        let looks = |icon, name, looks| TitleButton {
            looks: Some(looks),
            ..TitleButton::of(icon, name)
        };
        let does = |icon, name, chord, means| TitleButton {
            means: Some(means),
            chord: Some(chord),
            ..TitleButton::of(icon, name)
        };
        let is_broken = self.is_broken();

        if self.crop.is_some() {
            return Vec::new();
        }

        let mut buttons = if is_broken {
            Vec::new()
        } else {
            vec![
                looks(
                    Icon::Minus,
                    words::smaller(),
                    Looking::Closer(self.canvas(), -1.0),
                ),
                looks(
                    Icon::Blank,
                    words::whole_picture(),
                    Looking::HowClose(self.canvas()),
                ),
                looks(
                    Icon::Plus,
                    words::larger(),
                    Looking::Closer(self.canvas(), 1.0),
                ),
            ]
        };

        if let Some(player) = &self.player {
            let (icon, name) = if player.is_paused() {
                (Icon::Play, words::play())
            } else {
                (Icon::Paused, words::pause())
            };

            buttons.push(does(
                icon,
                name,
                Chord::new(Modifiers::NONE, Key::Letter('p')),
                Message::PlayOrPause,
            ));
        }

        if self.wide >= WIDE_ENOUGH_TO_TURN && !is_broken {
            buttons.push(does(
                Icon::Restart,
                words::turn_right(),
                Chord::new(Modifiers::NONE, Key::Letter('r')),
                Message::Turn(Side::Right),
            ));

            if self.player.is_none() {
                buttons.push(does(
                    Icon::Crop,
                    words::crop(),
                    Chord::new(Modifiers::NONE, Key::Letter('c')),
                    Message::Crop(crop::Told::Begins),
                ));
            }
        }

        if self.wide >= WIDE_ENOUGH_FOR_ALL && !is_broken {
            buttons.extend([
                does(
                    Icon::Pencil,
                    words::add_marks(),
                    Chord::new(Modifiers::CONTROL, Key::Letter('e')),
                    Message::Mark,
                ),
                does(
                    Icon::Copy,
                    common::copy(),
                    Chord::new(Modifiers::CONTROL, Key::Letter('c')),
                    Message::Copy,
                ),
            ]);
        }

        let entries = self.entries();

        buttons.extend([
            TitleButton {
                raises: Some(FACTS),
                chord: Some(Chord::new(Modifiers::NONE, Key::Letter('i'))),
                ..TitleButton::of(Icon::Info, words::facts())
            },
            does(
                Icon::Trash,
                words::move_to_the_bin(),
                Chord::new(Modifiers::NONE, Key::Delete),
                Message::ThrowAway,
            ),
            TitleButton {
                menu: Some(Rc::new(move || entries.clone())),
                ..TitleButton::of(Icon::More, words::more())
            },
        ]);
        buttons
    }

    fn menu(&self) -> Vec<Vec<Entry<Message>>> {
        self.entries()
    }

    fn draw_what_is_behind(&self, whole: Rect, on: &mut Sketch<'_>) {
        const BLACK: Rgb = Rgb::new(0, 0, 0);

        if self.fills_the_screen {
            on.fill(whole, BLACK, 0.0);
        }
    }

    fn view(&self) -> Element<Message> {
        let mut parts = self.picture();

        if let Some(crop) = &self.crop {
            parts.push(crop.bar(self.wide, STRIP, Message::Crop));
        } else if !self.fills_the_screen && self.all.len() > 1 {
            parts.push(Element::Area(Box::new(Area {
                ground: Ground::Bar,
                least: STRIP,
                ..Area::of("strip", self.strip())
            })));
        }

        Element::stacked(parts)
    }

    fn leaf(&self, name: &str) -> Option<Leaf<Message>> {
        let facts = self
            .facts
            .as_ref()
            .filter(|facts| self.shown() == Some(&facts.path));

        (name == FACTS).then(|| {
            facts.map_or_else(
                || Leaf {
                    view: Element::toned(words::facts_awaited(), Tone::Faint),
                    wide: 320.0,
                    tallest: 420.0,
                },
                Facts::leaf,
            )
        })
    }

    fn leaf_turned(&mut self, name: &'static str, is_open: bool, desk: &mut Desk<Message>) {
        if name == FACTS && is_open {
            self.ask_for_the_facts(desk);
        }
    }

    fn is_lit(&mut self, times_white: f64) {
        self.loader.is_lit(Headroom::of(times_white));
    }

    fn pointer(&self) -> &'static str {
        self.crop.as_ref().map_or("default", Crop::pointer)
    }

    fn begin(&mut self, desk: &mut Desk<Message>) {
        let (told, thumb, changed) = (desk.post(), desk.post(), desk.post());

        self.loader
            .begin(move |loaded| told.send(Message::Told(loaded)));
        self.thumbs
            .begin(move |read| thumb.send(Message::Thumb(read)));

        let turned = desk.post();

        self.turner
            .begin(move |file| turned.send(Message::Turned(file)));
        self.watch = Watch::new(move |folder| changed.send(Message::SomethingChanged(folder)));

        self.watch_the_folder();
        self.gather();
        self.look_for_what_lies_beside(desk);
    }

    fn settled(&mut self, settings: &Settings, desk: &mut Desk<Message>) {
        const SIDE: u32 = 32;
        const BIG_SIDE: u32 = 96;

        let goes_otherwise = orders_otherwise(&self.settings.files, &settings.files);

        self.settings = settings.clone();

        if goes_otherwise {
            self.look_for_what_lies_beside(desk);
        }

        if self.has_asked_for_the_icon {
            return;
        }

        self.has_asked_for_the_icon = true;

        let post = desk.post();
        let dress = Dress {
            theme: settings.icons.theme.clone(),
            folders: None,
            is_on_dark: settings.appearance == Appearance::Dark,
            accent: Some(settings.accent_on_dark()),
        };

        thread::spawn(move || {
            post.send(Message::Icons(
                vde_programs::icon_of(own_icons::VIEW, &dress, SIDE),
                vde_programs::icon_of(own_icons::VIEW, &dress, BIG_SIDE),
            ))
        });
    }

    fn hears(
        &mut self,
        input: Input<'_>,
        _whole: Rect,
        _measure: &Measure,
        desk: &mut Desk<Message>,
    ) -> Heeded {
        let Input::Key(event) = input else {
            return Heeded::Not;
        };
        let held = event.modifiers.without_locks();

        if held != Modifiers::NONE && held != Modifiers::SHIFT {
            return Heeded::Not;
        }

        let means = if self.crop.is_some() {
            self.crops_by_key(event.key, held == Modifiers::SHIFT)
        } else {
            self.does_by_key(event.key, desk)
        };

        match means {
            Some(means) => {
                self.update(means, desk);
                Heeded::Anew
            }

            None => Heeded::Not,
        }
    }

    fn update(&mut self, message: Message, desk: &mut Desk<Message>) {
        match message {
            Message::Told(Told::Held(path)) => {
                self.closer.take_if(|(closer, _)| *closer == path);
                self.see_small(&path);
            }

            Message::Told(Told::Closer(path)) => {
                if self.shown() == Some(&path)
                    && let Some(pieces) = self.loader.closer(&path)
                {
                    self.closer = Some((path, pieces.into()));
                }
            }

            Message::Thumb(read) => self.thumbs.learn(read),
            Message::Beside(number, beside) => self.lie_beside(number, beside),
            Message::SomethingChanged(folder) => self.look_at_what_changed(&folder, desk),
            Message::Step(0) => {}
            Message::Step(by) => self.step(by),
            Message::First => self.go_to(0),
            Message::Last => self.go_to(self.all.len().saturating_sub(1)),

            Message::Show(path) => {
                if let Some(at) = self.all.iter().position(|there| *there == path) {
                    self.go_to(at);
                }
            }

            Message::Dropped(paths) => self.look_at_what_was_dropped(paths, desk),
            Message::Open(path) => self.open(path, desk),
            Message::Look(look) => desk.look(self.canvas(), look),

            Message::Turn(side) => {
                if !self.refuses_to_change_a_raw_file(desk)
                    && let Some(path) = self.shown().cloned()
                {
                    self.turn(path, side, Why::Asked);
                }
            }

            Message::Turned(turned) => self.is_turned(turned, desk),
            Message::Crop(told) => self.crop(told, desk),
            Message::Cropped(of, saved) => self.is_cropped(&of, saved, desk),

            Message::Frame(Frame { of, halvings }) => {
                if let Some(player) = self.player.as_mut().filter(|player| player.number == of) {
                    player.frame = Some(halvings);
                }
            }

            Message::PlayOrPause => {
                if let Some(player) = &self.player {
                    player.plays_or_pauses();
                }
            }

            Message::OneFrame => {
                if let Some(player) = &self.player {
                    player.steps();
                }
            }

            Message::FillTheScreen => self.fill_the_screen(!self.fills_the_screen, desk),
            Message::ShowOneAfterAnother => self.show_one_after_another(desk),
            Message::Tick(number) => self.tick(number, desk),
            Message::Leave => self.leave(desk),

            Message::Copy => {
                if let Some(path) = self.shown() {
                    desk.copy_files(wayland::Files {
                        paths: vec![path.clone()],
                        are_cut: false,
                    });
                    desk.say(words::copied());
                }
            }

            Message::ThrowAway => self.throw_away(desk),
            Message::Undo => self.undo(desk),
            Message::Thrown(path, outcome) => self.is_thrown(path, &outcome, desk),
            Message::BroughtBack(path, outcome) => self.is_brought_back(path, &outcome, desk),
            Message::CopyIsGone(path, outcome) => match outcome.failed.first() {
                Some(trouble) => desk.say(trouble.told.clone()),

                None => {
                    desk.say(words::copy_is_gone());

                    if self.shown() == Some(&path) {
                        self.at = self.at.saturating_sub(1);
                        self.number += 1;
                    }

                    self.leaves_out(&path, desk);
                }
            },

            Message::HangUp => {
                if !self.refuses_to_change_a_raw_file(desk) {
                    self.hang_up(desk);
                }
            }

            Message::Mark => {
                if !self.refuses_to_change_a_raw_file(desk) {
                    self.starts(programs::MARKS, "edit", desk);
                }
            }

            Message::ShowInItsFolder => self.starts(programs::FILES, "--show", desk),
            Message::Facts => desk.raise(FACTS),
            Message::ToldFacts(facts) => self.facts = Some(facts),
            Message::Failed(error) => desk.say(error.to_string()),

            Message::Icons(icon, big_icon) => {
                self.icon = icon;
                self.big_icon = big_icon;
            }
        }

        self.play_what_moves(desk);
    }

    fn stepped(&self, stepping: Stepping, _: Option<&str>) -> Option<Message> {
        self.crop.is_none().then_some(Message::Step(match stepping {
            Stepping::Back => -1,
            Stepping::Forward => 1,
        }))
    }

    fn commands(&self) -> Vec<Command<Message>> {
        let on = |modifiers, key, icon, name: &str, means| {
            Command::new(icon, name, means).on(Chord::new(modifiers, key))
        };
        let control = Modifiers::CONTROL;

        let mut commands: Vec<Command<Message>> = vec![
            on(
                control,
                Key::Letter('z'),
                Icon::Undo,
                common::undo(),
                Message::Undo,
            ),
            on(
                control,
                Key::Letter('w'),
                Icon::Close,
                common::close(),
                Message::Leave,
            ),
        ];

        for entry in self.entries().into_iter().flatten() {
            let command = Command::new(entry.icon, entry.text, entry.means);

            commands.push(
                match entry.chords.first().and_then(|chord| chord.parse().ok()) {
                    Some(chord) => command.on(chord),
                    None => command,
                },
            );
        }

        commands
    }
}

fn nothing() -> Element<Message> {
    Element::Drawn(Drawn {
        wide: Some(CELL),
        tall: CELL,
        draw: Rc::new(|_, _| {}),
    })
}

fn orders_otherwise(before: &config::Files, after: &config::Files) -> bool {
    let decides = |by: &config::Files| {
        (
            by.sorted,
            by.is_falling,
            by.puts_folders_first,
            by.shows_hidden,
        )
    };

    decides(before) != decides(after)
}

fn done(work: Work) -> Outcome {
    work.done_by(&Bin::of_the_person(), &Going::new(|_| {}))
}

fn size_told_soon(picture: &Path) -> Option<(u32, u32)> {
    const SOON: Duration = Duration::from_millis(250);

    let (says, heard) = channel();
    let picture = picture.to_path_buf();

    thread::spawn(move || says.send(vde_picture::shot(&picture).ok().and_then(|shot| shot.size)));

    heard.recv_timeout(SOON).ok().flatten()
}

fn window_for(picture: Option<(u32, u32)>, most: Size) -> Size {
    const USUAL: (u32, u32) = (1500, 1000);
    const LEAST: Size = Size {
        width: 640,
        height: 420,
    };
    const AROUND: i32 = STRIP as i32 + 38;
    const SHARE: f32 = 0.85;

    let (width, height) = picture.unwrap_or(USUAL);
    let (widest, tallest) = (most.width as f32 * SHARE, most.height as f32 * SHARE);

    let scale = (widest / width.max(1) as f32)
        .min((tallest - AROUND as f32) / height.max(1) as f32)
        .min(1.0);
    let within = |length: f32, least: i32, most: i32| (length as i32).max(least).min(most);

    Size {
        width: within(width as f32 * scale, LEAST.width, most.width),
        height: within(
            (height as f32 * scale) + AROUND as f32,
            LEAST.height,
            most.height,
        ),
    }
}

#[cfg(test)]
mod tests {
    use std::{
        fs, io,
        path::PathBuf,
        sync::Arc,
        thread,
        time::{Duration, Instant},
    };

    use vde_core::Size;
    use vde_programs::Mimes;
    use vde_toolkit::{App, Desk, config::Settings};

    use super::{Deed, Message, Viewer, window_for};
    use crate::{
        crop::{self, Crop},
        cropping::Saved,
        error::Error,
        loading::Held,
        scratch::Scratch,
        turning::Side,
    };

    #[test]
    fn a_raw_file_is_looked_at_and_nothing_is_done_to_it() {
        const PATIENCE: Duration = Duration::from_secs(20);

        let scratch = Scratch::new("raw");
        let path = scratch.raw("a.dng", (40, 30));
        let before = fs::read(&path).unwrap();

        let mut viewer = Viewer::of(path.clone(), Settings::default(), Mimes::load());
        let mut desk = Desk::default();

        viewer.loader.begin(|_| true);
        viewer.turner.begin(|_| true);
        viewer.loader.want(vec![path.clone()]);

        let until = Instant::now() + PATIENCE;

        while viewer.loader.held(&path).is_none() {
            assert!(Instant::now() < until);

            thread::sleep(Duration::from_millis(5));
        }

        viewer.update(Message::Turn(Side::Right), &mut desk);
        viewer.update(Message::Crop(crop::Told::Begins), &mut desk);

        let Some(Held::Shown(shown)) = viewer.loader.held(&path) else {
            panic!("nothing is shown");
        };

        assert!(shown.is_only_looked_at);
        assert_eq!(
            shown.size,
            Size {
                width: 40,
                height: 30
            }
        );
        assert!(!viewer.turner.is_awaited(&path));
        assert!(viewer.crop.is_none());
        assert_eq!(fs::read(&path).unwrap(), before);
    }

    fn being_cropped(name: &str) -> (Scratch, PathBuf, Viewer) {
        let scratch = Scratch::new(name);
        let path = scratch.picture("a.png", (40, 20));
        let mut viewer = Viewer::of(path.clone(), Settings::default(), Mimes::load());

        let whole = Size {
            width: 40,
            height: 20,
        };
        let mut crop = Crop::of(path.clone(), whole, None);

        crop.is_being_saved = true;
        viewer.crop = Some(crop);
        (scratch, path, viewer)
    }

    #[test]
    fn a_crop_that_ends_after_another_picture_was_dropped_is_told_and_can_be_taken_back() {
        let (scratch, path, mut viewer) = being_cropped("crop-left");
        let dropped = scratch.picture("dropped.png", (10, 10));
        let copy = scratch.picture("a part.png", (10, 8));
        let mut desk = Desk::default();

        viewer.update(Message::Open(dropped.clone()), &mut desk);

        let number = viewer.number;

        for before in [None, Some(Vec::new())] {
            let mut desk = Desk::default();
            let is_replaced = before.is_some();
            let saved = Saved {
                path: if is_replaced {
                    path.clone()
                } else {
                    copy.clone()
                },
                before,
            };

            viewer.update(Message::Cropped(path.clone(), Ok(saved)), &mut desk);

            assert!(format!("{desk:?}").contains("said: Some("));
            assert!(match viewer.done.last() {
                Some(Deed::Copied(of)) => !is_replaced && *of == copy,
                Some(Deed::Replaced(of, _)) => is_replaced && *of == path,
                _ => false,
            });
            assert_eq!(viewer.shown(), Some(&dropped));
        }

        assert_eq!(viewer.all, [dropped]);
        assert_eq!(viewer.number, number);
    }

    #[test]
    fn a_crop_that_fails_after_another_picture_was_dropped_says_so_and_leaves_a_new_crop_alone() {
        let (scratch, path, mut viewer) = being_cropped("crop-left-failed");
        let dropped = scratch.picture("dropped.png", (10, 10));
        let mut desk = Desk::default();

        viewer.update(Message::Open(dropped.clone()), &mut desk);

        let mut crop = Crop::of(dropped, Size::default(), None);

        crop.is_being_saved = true;
        viewer.crop = Some(crop);

        let failed = Arc::new(Error::NotWritten {
            path: path.clone(),
            source: io::ErrorKind::StorageFull.into(),
        });

        viewer.update(Message::Cropped(path, Err(failed)), &mut desk);

        assert!(format!("{desk:?}").contains("said: Some("));
        assert!(viewer.crop.is_some_and(|crop| crop.is_being_saved));
    }

    #[test]
    fn a_copy_that_was_awaited_is_shown_beside_its_picture() {
        let (scratch, path, mut viewer) = being_cropped("crop-awaited");
        let copy = scratch.picture("a part.png", (10, 8));
        let saved = Saved {
            path: copy.clone(),
            before: None,
        };

        viewer.update(
            Message::Cropped(path.clone(), Ok(saved)),
            &mut Desk::default(),
        );

        assert_eq!(viewer.all, [path, copy.clone()]);
        assert_eq!(viewer.shown(), Some(&copy));
        assert!(viewer.crop.is_none());
    }

    #[test]
    fn a_window_has_the_shape_of_its_picture_and_fits_the_screen() {
        let screen = Size {
            width: 1920,
            height: 1040,
        };
        let shape = |size: Size| size.width as f32 / (size.height - 110) as f32;

        let wide = window_for(Some((6000, 4000)), screen);
        let upright = window_for(Some((3000, 4000)), screen);
        let tiny = window_for(Some((32, 32)), screen);

        assert!((shape(wide) - 1.5).abs() < 0.01);
        assert!(wide.width < screen.width && wide.height < screen.height);
        assert!((shape(upright) - 0.75).abs() < 0.2);
        assert_eq!((tiny.width, tiny.height), (640, 420));
        assert_eq!(window_for(None, tiny).width, tiny.width);
    }
}
