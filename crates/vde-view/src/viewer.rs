mod album;
mod commands;
mod foot;
mod seen;
mod slides;

use std::{
    cell::RefCell,
    collections::HashMap,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{Arc, mpsc::channel},
    thread,
    time::Duration,
};

use vde_core::{Modifiers, Picture, Rgb, Size};
use vde_dates::Dates;
use vde_picture::Headroom;
use vde_programs::{Dress, Mimes, own_icons};
use vde_toolkit::{
    About, Album, App, Command, Desk, Element, Heeded, Input, Look, Pick, Piece, Stepping,
    TitleButton,
    config::{self, Settings},
    theme::Appearance,
    wayland::{self, PointerButton},
    widgets::{Entry, Measure, Rect, Sketch},
};
use vde_words::numbers;
use vde_work::{Bin, Done, Going, Orders, Outcome, Sorting, Watch, Work, name_of};

use self::{foot::FOOT, seen::Arrow, slides::Slides};
use crate::{
    crop::{self, Crop},
    cropping::{self, Saved},
    days::{self, Days, Shots},
    details::{Details, Facts, Seen},
    error::Error,
    folder::{self, Beside, Listed, Order},
    loading::{Held, Loader, Told},
    playing::{Frame, Player},
    programs,
    thumbs::{self, Cut, Thumbs},
    turning::{Side, Turned, Turner, Why, back},
    words,
};

const TITLE: f32 = 34.0;

#[derive(Clone, Debug)]
pub enum Message {
    Told(Told),
    Thumb(thumbs::Read),
    Beside(u64, Beside, Days),
    SomethingChanged(PathBuf),
    Step(i32),
    Show(PathBuf),
    Dropped(Vec<PathBuf>),
    Open(PathBuf),
    First,
    Last,
    Look(Look),
    Along(f64),
    Leaves,
    TurnsToTheFolder,
    Picked(Pick),
    Preview(thumbs::Read),
    Sort(Sorting),
    Choose,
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
    Every(u64),
    HidesTheBar(u64),
    NoteIsOver(u64),
    Leave,
    Close,
    Copy,
    ThrowAway,
    Undo,
    Thrown(PathBuf, Arc<Outcome>),
    BroughtBack(PathBuf, Arc<Outcome>),
    CopyIsGone(PathBuf, Arc<Outcome>),
    HangUp,
    Mark,
    ShowInItsFolder,
    Details,
    ToldFacts(Facts),
    Failed(Arc<Error>),
    Icons(Option<Picture>, Option<Picture>),
}

#[derive(Debug)]
enum Deed {
    Threw(PathBuf, Vec<Done>),
    Turned(PathBuf, Side),
    Copied(PathBuf),
    Replaced(PathBuf, Vec<Done>),
}

pub struct Viewer {
    folder: PathBuf,
    all: Rc<Vec<PathBuf>>,
    shots: Arc<Shots>,
    days: Days,
    laid: Rc<Album>,
    dates: Dates,
    is_in_the_folder: bool,
    is_pressed: bool,
    near: Option<Arrow>,
    note: Option<(u64, &'static str)>,
    notes: u64,
    shows_the_details: bool,
    details: Details,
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
    album: Rc<Thumbs>,
    has_begun_the_album: bool,
    closer: Option<(PathBuf, Rc<[Piece]>)>,
    last: RefCell<Option<Element<Message>>>,
    done: Vec<Deed>,
    turner: Turner,
    crop: Option<Crop>,
    player: Option<Player>,
    played: u64,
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
        let of_the_first = size_told_soon(&picture);
        let folder = picture.parent().map(Path::to_path_buf).unwrap_or_default();

        Self::with(vec![picture], folder, of_the_first, settings, mimes)
    }

    pub fn of_an_empty(folder: PathBuf, settings: Settings, mimes: Mimes) -> Self {
        Self::with(Vec::new(), folder, None, settings, mimes)
    }

    fn with(
        all: Vec<PathBuf>,
        folder: PathBuf,
        of_the_first: Option<(u32, u32)>,
        settings: Settings,
        mimes: Mimes,
    ) -> Self {
        const LARGEST: Size = Size {
            width: 2400,
            height: 1500,
        };

        let size = window_for(of_the_first, LARGEST);

        Self {
            folder,
            all: Rc::new(all),
            shots: Arc::default(),
            days: Days::default(),
            laid: Rc::default(),
            dates: Dates::of_the_person(settings.time.hours),
            is_in_the_folder: false,
            is_pressed: false,
            near: None,
            note: None,
            notes: 0,
            shows_the_details: false,
            details: Details::default(),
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
            thumbs: Thumbs::cut(Cut::Strip),
            album: Rc::new(Thumbs::cut(Cut::Album)),
            has_begun_the_album: false,
            closer: None,
            last: RefCell::default(),
            done: Vec::new(),
            turner: Turner::default(),
            crop: None,
            player: None,
            played: 0,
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
    pub fn awaits_nothing(&self) -> bool {
        let is_loaded = self
            .shown()
            .is_none_or(|path| self.loader.held(path).is_some());

        is_loaded && self.thumbs.awaits_nothing() && self.album.awaits_nothing()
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

    fn name_of_the_folder(&self) -> String {
        name_of(&self.folder)
    }

    fn is_narrow(&self) -> bool {
        const NARROW: f32 = 560.0;

        self.wide < NARROW
    }

    fn has_room_for_words(&self) -> bool {
        const WIDE_ENOUGH: f32 = 760.0;

        self.wide >= WIDE_ENOUGH * (self.settings.text.size as f32).max(1.0)
    }

    fn sorting(&self) -> Sorting {
        self.own_sorting
            .unwrap_or_else(|| Sorting::of(&self.settings.files))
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
            self.in_the_strip()
                .filter(|(at, ..)| at.abs_diff(self.at) > READY_ON_EACH_SIDE as usize)
                .map(|(at, ..)| self.all[at].clone()),
        );

        for path in outward(READY_ON_EACH_SIDE).filter_map(near) {
            self.see_small(path);
        }
    }

    fn see_small(&self, path: &Path) {
        if self.thumbs.knows(path) && self.album.knows(path) {
            return;
        }

        let Some(Held::Shown(shown)) = self.loader.held(path) else {
            return;
        };

        if !self.thumbs.knows(path) {
            self.thumbs.see(path, &shown.halvings);
        }

        if self.is_in_the_folder && !self.album.knows(path) {
            self.album.see(path, &shown.halvings);
        }
    }

    fn is_broken(&self) -> bool {
        self.shown()
            .is_some_and(|path| matches!(self.loader.held(path), Some(Held::Broken)))
    }

    fn looks(&mut self, look: Look, desk: &mut Desk<Message>) {
        if !self.is_in_the_folder {
            desk.look(self.canvas(), look);
            return;
        }

        match look {
            Look::Closer(notches) if notches < 0.0 => {}
            Look::Closer(_) | Look::Fitted => self.enters(self.at),

            Look::PixelByPixel | Look::Along(_) | Look::Scaled(_) => {
                self.enters(self.at);
                desk.look(self.canvas(), look);
            }
        }
    }

    fn goes_along(&mut self, along: f32, desk: &mut Desk<Message>) {
        const NEARER_TO_THE_FOLDER: f32 = 0.15;

        if along < NEARER_TO_THE_FOLDER {
            self.leaves_for_the_folder(desk);
        } else if !self.is_broken() {
            self.looks(Look::Along(along), desk);
        } else {
            self.enters(self.at);
        }
    }

    fn is_pointed(
        &mut self,
        at: Option<(f32, f32)>,
        (whole, measure): (Rect, &Measure),
        desk: &Desk<Message>,
    ) -> Heeded {
        const REACHES: f32 = 96.0;
        const PANE: f32 = 272.0;

        let (title, foot) = if self.fills_the_screen {
            (0.0, 0.0)
        } else {
            (measure.of(TITLE), measure.of(FOOT))
        };
        let pane = if self.shows_the_details && !self.fills_the_screen {
            measure.of(PANE)
        } else {
            0.0
        };
        let right = whole.right() - pane;

        let near = at
            .filter(|(_, y)| *y > whole.y + title && *y < whole.bottom() - foot)
            .and_then(|(x, _)| {
                if x < whole.x + measure.of(REACHES) {
                    Some(Arrow::Before)
                } else if x < right && x > right - measure.of(REACHES) {
                    Some(Arrow::After)
                } else {
                    None
                }
            });

        let has_changed = std::mem::replace(&mut self.near, near) != near;
        let shows_the_bar = self.has_moved_over_the_slides(desk);

        if has_changed || shows_the_bar {
            Heeded::Anew
        } else {
            Heeded::Not
        }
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
        if let Some(watch) = &self.watch {
            let watched: Vec<PathBuf> = std::iter::once(self.folder.clone())
                .chain(self.orders_in.clone())
                .collect();

            watch.look_at_soon(&watched);
        }
    }

    fn look_at_what_changed(&mut self, folder: &Path, desk: &Desk<Message>) {
        let shown = &self.folder;

        if folder == shown {
            self.look_for_what_lies_beside(desk);
        } else if self.orders_in.as_deref() == Some(folder) {
            let (shown, own_sorting, post) = (shown.clone(), self.own_sorting, desk.post());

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
            self.enters(at);
            self.go_to(at);
            return;
        }

        self.folder = path.parent().map(Path::to_path_buf).unwrap_or_default();
        self.all = Rc::new(vec![path]);
        self.days = Days::default();
        self.is_in_the_folder = false;
        self.at = 0;
        self.number += 1;
        self.crop = None;
        self.changed.clear();
        self.watch_the_folder();
        self.gather();
        self.look_for_what_lies_beside(desk);
    }

    fn look_for_what_lies_beside(&mut self, desk: &Desk<Message>) {
        const SOON: Duration = Duration::from_millis(150);

        let (shown, folder) = (self.shown().cloned(), self.folder.clone());
        let (post, mimes, shots) = (
            desk.post(),
            Arc::clone(&self.mimes),
            Arc::clone(&self.shots),
        );
        let (general, dates) = (self.settings.files.clone(), self.dates);

        self.listings_asked += 1;

        let number = self.listings_asked;

        thread::spawn(move || {
            let order = Order::of_the_person(general);
            let by = order.of_folders.by_for(&order.general, &folder);

            let Beside { own, all } = match &shown {
                Some(shown) => match folder::pictures_beside(shown, &order, &mimes) {
                    Ok(beside) => beside,
                    Err(error) => return post.send(Message::Failed(Arc::new(error))),
                },

                None => Beside {
                    own: order.of_folders.of(&folder),
                    all: folder::pictures_in(&folder, &order, &mimes).unwrap_or_default(),
                },
            };
            let lies = |all: Vec<Listed>| {
                let (all, days) = days::laid_by_day(all, &shots, &by, &dates);

                post.send(Message::Beside(number, Beside { own, all }, days))
            };

            if shots.read_all(&all, Some(SOON)) {
                return lies(all);
            }

            let is_awaited = lies(all.clone());

            shots.read_all(&all, None);
            is_awaited && lies(all)
        });
    }

    fn lie_beside(&mut self, number: u64, Beside { own, all: listed }: Beside, days: Days) {
        if number < self.listing_shown {
            return;
        }

        let at = match self.shown() {
            Some(shown) => listed.iter().position(|listed| listed.path == *shown),
            None => (!listed.is_empty()).then_some(0),
        };
        let Some(at) = at else {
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
                self.album.forget(path);
            }
        }

        self.changed = listed
            .iter()
            .map(|listed| (listed.path.clone(), listed.changed))
            .collect();
        self.all = Rc::new(listed.into_iter().map(|listed| listed.path).collect());
        self.at = at;
        self.laid = self.laid_anew(&days);
        self.days = days;
        self.gather();
    }

    fn laid_anew(&self, days: &Days) -> Rc<Album> {
        let tall = if self.is_narrow() {
            album::TALL_WHEN_NARROW
        } else {
            album::TALL
        };

        Rc::new(Album::of(days.days.clone(), Arc::clone(&days.shapes), tall).keeping_its_height())
    }

    fn sort(&self, sorting: Sorting, desk: &Desk<Message>) {
        let (folder, post) = (self.folder.clone(), desk.post());

        thread::spawn(move || {
            let Some(place) = Orders::place() else {
                return false;
            };
            let mut orders = Orders::of_the_person();

            orders.keep(&folder, sorting);

            post.send(match orders.write_to(&place) {
                Ok(()) => Message::SomethingChanged(folder),
                Err(source) => Message::Failed(Arc::new(Error::NotWritten {
                    path: place,
                    source,
                })),
            })
        });
    }

    fn choose(&self, desk: &Desk<Message>) {
        let post = desk.post();

        thread::spawn(move || match crate::chosen() {
            Ok(Some(path)) => post.send(Message::Open(path)),
            Ok(None) => true,
            Err(error) => post.send(Message::Failed(Arc::new(error))),
        });
    }

    fn note(&mut self, told: &'static str, desk: &Desk<Message>) {
        const STAYS: Duration = Duration::from_secs(6);

        self.notes += 1;
        self.note = Some((self.notes, told));

        let (number, post) = (self.notes, desk.post());

        thread::spawn(move || {
            thread::sleep(STAYS);
            post.send(Message::NoteIsOver(number))
        });
    }

    fn leaves_out_of_the_days(&mut self, at: usize) {
        let mut before = 0;

        for day in &mut self.days.days {
            if at < before + day.count {
                day.count -= 1;
                break;
            }

            before += day.count;
        }

        self.days.days.retain(|day| day.count > 0);
        self.days.shapes = without(&self.days.shapes, at);
        self.days.moments = without(&self.days.moments, at);
        self.laid = self.laid_anew(&self.days);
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
        self.note(words::moved_to_the_bin(), desk);
        self.leaves_out(&path, desk);
    }

    fn leaves_out(&mut self, path: &Path, desk: &mut Desk<Message>) {
        if self.all.len() == 1 {
            self.leave(desk);
            return;
        }

        if let Some(at) = self.all.iter().position(|there| there == path) {
            Rc::make_mut(&mut self.all).remove(at);
            self.leaves_out_of_the_days(at);

            if at < self.at || self.at == self.all.len() {
                self.at -= 1;
            }

            self.number += 1;
            self.gather();
        }
    }

    fn undo(&mut self, desk: &Desk<Message>) {
        self.note = None;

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
        self.album.forget(&path);
        self.closer.take_if(|(closer, _)| *closer == path);

        match self.all.iter().position(|there| *there == path) {
            Some(at) => self.at = at,
            None => Rc::make_mut(&mut self.all).insert(self.at, path),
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
        self.album.turn(&path, side);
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
                self.album.turn(&path, back(side));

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

                self.enters(self.at);

                self.crop = Some(Crop::of(path, shown.size, shown.grid));
            }

            Some(Held::Shown(_)) => desk.say(words::cannot_be_cropped()),
            _ => {}
        }
    }

    fn scale_while_cropping(&self) -> f32 {
        const AROUND: f32 = 32.0;

        let whole = self
            .shown()
            .and_then(|path| match self.loader.held(path)? {
                Held::Shown(shown) => Some(shown.size),
                Held::Broken => None,
            })
            .unwrap_or(self.size);

        ((self.wide - AROUND) / whole.width.max(1) as f32)
            .min((self.tall - TITLE - FOOT - AROUND) / whole.height.max(1) as f32)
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
            self.note(words::replaced(), desk);
            self.loader.forget(&path);
            self.thumbs.forget(&path);
            self.album.forget(&path);
            self.closer = None;
            self.done.push(Deed::Replaced(path, before));
        } else {
            desk.say(words::saved_as(name_of(&path)));
            self.done.push(Deed::Copied(path.clone()));

            if !self.all.contains(&path)
                && let Some(at) = self.all.iter().position(|there| there == of)
            {
                Rc::make_mut(&mut self.all).insert(at + 1, path);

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
        let Some(path) = self.shown().cloned().filter(|_| self.shows_the_details) else {
            return;
        };
        let seen = match self.loader.held(&path) {
            Some(Held::Shown(shown)) => Seen {
                size: Some((shown.size.width, shown.size.height)),
                written: shown.halvings.first().map(Picture::written),
                small: self.thumbs.of(&path),
            },
            _ => Seen::default(),
        };
        let (post, mimes, dates) = (desk.post(), Arc::clone(&self.mimes), self.dates);

        thread::spawn(move || {
            post.send(Message::ToldFacts(Facts::of(path, &seen, &mimes, &dates)))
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
        } else if self.is_in_the_folder {
            self.enters(self.at);
        } else {
            desk.close();
        }
    }
}

impl App for Viewer {
    type Message = Message;

    fn title(&self) -> String {
        self.shown()
            .filter(|_| !self.is_in_the_folder)
            .map_or_else(|| self.name_of_the_folder(), |path| name_of(path))
    }

    fn title_before(&self) -> Option<(String, Message)> {
        let lies_in = self.name_of_the_folder();

        (!self.is_in_the_folder && self.shown().is_some() && !self.is_narrow())
            .then_some((lies_in, Message::Leaves))
            .filter(|(name, _)| !name.is_empty())
    }

    fn title_beside(&self) -> Option<String> {
        if self.is_in_the_folder {
            return Some(numbers().whole(self.all.len() as u64));
        }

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
        let (before, was_narrow) = (self.wide, self.is_narrow());

        self.wide = width;
        self.tall = height;

        if was_narrow != self.is_narrow() {
            self.laid = self.laid_anew(&self.days);
        }

        let has_changed = (before - width).abs() > f32::EPSILON;

        if has_changed {
            self.gather();
        }

        has_changed
    }

    fn title_buttons(&self) -> Vec<TitleButton<Message>> {
        self.title_commands()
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
        self.whole_view()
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
        self.dates = Dates::of_the_person(settings.time.hours);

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
        whole: Rect,
        measure: &Measure,
        desk: &mut Desk<Message>,
    ) -> Heeded {
        let event = match input {
            Input::Key(event) => {
                self.is_pressed = false;
                event
            }

            Input::Pointed(at) => return self.is_pointed(at, (whole, measure), desk),

            Input::Pressed(_, button) => {
                self.is_pressed = self.is_in_the_folder && button == PointerButton::Left;
                return Heeded::Not;
            }

            _ => return Heeded::Not,
        };
        let held = event.modifiers.without_locks();

        if held != Modifiers::NONE && held != Modifiers::SHIFT {
            return Heeded::Not;
        }

        let means = if self.crop.is_some() {
            self.crops_by_key(event.key, held == Modifiers::SHIFT)
        } else if self.shown().is_none() {
            None
        } else if self.is_in_the_folder {
            self.does_in_the_folder_by_key(event.key)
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
        let before = self.shown().cloned();

        match message {
            Message::Told(Told::Held(path)) => {
                self.closer.take_if(|(closer, _)| *closer == path);
                self.see_small(&path);

                if self.shown() == Some(&path) {
                    self.ask_for_the_facts(desk);
                }
            }

            Message::Told(Told::Closer(path)) => {
                if self.shown() == Some(&path)
                    && let Some(pieces) = self.loader.closer(&path)
                {
                    self.closer = Some((path, pieces.into()));
                }
            }

            Message::Thumb(read) => self.thumbs.learn(read),
            Message::Preview(read) => self.album.learn(read),
            Message::Beside(number, beside, days) => self.lie_beside(number, beside, days),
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
            Message::Choose => self.choose(desk),
            Message::Sort(sorting) => self.sort(sorting, desk),
            Message::Picked(pick) => self.is_picked(&pick),
            Message::Leaves => self.leaves_for_the_folder(desk),
            Message::Along(along) => self.goes_along(along as f32, desk),

            Message::TurnsToTheFolder => {
                if self.is_in_the_folder {
                    self.enters(self.at);
                } else {
                    self.leaves_for_the_folder(desk);
                }
            }

            Message::Look(look) => self.looks(look, desk),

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
            Message::Every(seconds) => self.shows_each_for(seconds, desk),
            Message::HidesTheBar(moves) => self.hides_the_bar(moves, desk),

            Message::NoteIsOver(number) => {
                self.note.take_if(|(shown, _)| *shown == number);
            }

            Message::Leave => self.leave(desk),
            Message::Close => desk.close(),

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

            Message::Details => {
                self.enters(self.at);
                self.shows_the_details = !self.shows_the_details;
                self.ask_for_the_facts(desk);
            }

            Message::ToldFacts(facts) => {
                if self.shown().is_some_and(|shown| facts.is_of(shown)) {
                    self.details.learn(facts);
                }
            }

            Message::Failed(error) => desk.say(error.to_string()),

            Message::Icons(icon, big_icon) => {
                self.icon = icon;
                self.big_icon = big_icon;
            }
        }

        if self.shown() != before.as_ref() {
            self.ask_for_the_facts(desk);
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
        self.all_commands()
    }
}

fn without<T: Copy>(all: &[T], at: usize) -> Arc<[T]> {
    all.iter()
        .enumerate()
        .filter(|(place, _)| *place != at)
        .map(|(_, one)| *one)
        .collect()
}

fn orders_otherwise(before: &config::Files, after: &config::Files) -> bool {
    let decides = |by: &config::Files| {
        (
            by.sorted,
            by.is_falling,
            by.puts_folders_first,
            by.shows_hidden,
            by.groups_photos_by_day,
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
    const AROUND: i32 = (FOOT + TITLE) as i32;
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
    use vde_dates::Dates;
    use vde_programs::Mimes;
    use vde_toolkit::{App, Desk, config::Settings};

    use super::{
        Beside, Days, Deed, Listed, Message, Outcome, Pick, Shots, Viewer, days, window_for,
    };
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

            assert_eq!(viewer.note.is_some(), is_replaced);
            assert_eq!(desk.said().is_some(), !is_replaced);
            assert!(match viewer.done.last() {
                Some(Deed::Copied(of)) => !is_replaced && *of == copy,
                Some(Deed::Replaced(of, _)) => is_replaced && *of == path,
                _ => false,
            });
            assert_eq!(viewer.shown(), Some(&dropped));
        }

        assert_eq!(*viewer.all, [dropped]);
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

        assert_eq!(*viewer.all, [path, copy.clone()]);
        assert_eq!(viewer.shown(), Some(&copy));
        assert!(viewer.crop.is_none());
    }

    #[test]
    fn a_window_has_the_shape_of_its_picture_and_fits_the_screen() {
        let screen = Size {
            width: 1920,
            height: 1040,
        };
        let shape = |size: Size| size.width as f32 / (size.height - 92) as f32;

        let wide = window_for(Some((6000, 4000)), screen);
        let upright = window_for(Some((3000, 4000)), screen);
        let tiny = window_for(Some((32, 32)), screen);

        assert!((shape(wide) - 1.5).abs() < 0.01);
        assert!(wide.width < screen.width && wide.height < screen.height);
        assert!((shape(upright) - 0.75).abs() < 0.2);
        assert_eq!((tiny.width, tiny.height), (640, 420));
        assert_eq!(window_for(None, tiny).width, tiny.width);
    }

    fn listed(names: &[&str]) -> Beside {
        Beside {
            own: None,
            all: names
                .iter()
                .map(|name| Listed {
                    path: PathBuf::from(format!("/photos/{name}")),
                    changed: 0,
                })
                .collect(),
        }
    }

    fn with_four() -> Viewer {
        let mut viewer = Viewer::of(
            PathBuf::from("/photos/b"),
            Settings::default(),
            Mimes::load(),
        );
        let beside = listed(&["a", "b", "c", "d"]);
        let (all, days) = days::laid_by_day(
            beside.all.clone(),
            &Shots::default(),
            &Settings::default().files,
            &Dates::default(),
        );

        viewer.lie_beside(1, Beside { all, ..beside }, days);
        viewer
    }

    #[test]
    fn zooming_out_of_a_picture_leads_to_its_folder_and_picking_another_opens_that() {
        let mut viewer = with_four();
        let mut desk = Desk::default();
        let first = viewer.canvas();

        assert_eq!(viewer.title_before().unwrap().0, "photos");

        viewer.update(Message::Along(0.05), &mut desk);

        assert!(viewer.is_in_the_folder);
        assert_eq!(viewer.title(), "photos");

        viewer.update(Message::Picked(Pick::Only(2)), &mut desk);

        assert!(viewer.is_in_the_folder);
        assert_eq!(viewer.shown(), Some(&PathBuf::from("/photos/c")));

        viewer.update(Message::Picked(Pick::Open(3)), &mut desk);

        assert!(!viewer.is_in_the_folder);
        assert_eq!(viewer.title(), "d");
        assert_ne!(viewer.canvas(), first);
    }

    #[test]
    fn a_press_of_the_mouse_opens_what_the_arrows_only_go_to() {
        let mut viewer = with_four();
        let mut desk = Desk::default();

        viewer.update(Message::Leaves, &mut desk);
        viewer.is_pressed = true;
        viewer.update(Message::Picked(Pick::Only(0)), &mut desk);

        assert!(!viewer.is_in_the_folder);
        assert_eq!(viewer.at, 0);
    }

    #[test]
    fn what_is_moved_to_the_trash_leaves_its_day_and_can_be_taken_back_from_its_note() {
        let mut viewer = with_four();
        let mut desk = Desk::default();
        let thrown = Arc::new(Outcome::default());

        viewer.update(
            Message::Thrown(PathBuf::from("/photos/b"), Arc::clone(&thrown)),
            &mut desk,
        );

        assert_eq!(viewer.all.len(), 3);
        assert_eq!(viewer.days.shapes.len(), 3);
        assert_eq!(viewer.days.days[0].count, 3);
        assert_eq!(viewer.title(), "c");

        let (number, _) = viewer.note.unwrap();

        viewer.update(Message::NoteIsOver(number - 1), &mut desk);

        assert!(viewer.note.is_some());

        viewer.update(Message::NoteIsOver(number), &mut desk);

        assert!(viewer.note.is_none());
        assert_eq!(viewer.done.len(), 1);
    }

    #[test]
    fn a_slideshow_begins_from_the_folder_and_its_bar_hides_once_nothing_moves() {
        let mut viewer = with_four();
        let mut desk = Desk::default();
        let bar = |viewer: &Viewer| {
            viewer
                .slides
                .as_ref()
                .is_some_and(|slides| slides.shows_its_bar)
        };

        viewer.update(Message::Leaves, &mut desk);
        viewer.update(Message::ShowOneAfterAnother, &mut desk);

        assert!(!viewer.is_in_the_folder && viewer.fills_the_screen);
        assert!(bar(&viewer));

        viewer.update(Message::HidesTheBar(0), &mut desk);

        assert!(!bar(&viewer));
        assert!(viewer.has_moved_over_the_slides(&desk));

        viewer.update(Message::HidesTheBar(0), &mut desk);

        assert!(bar(&viewer));

        viewer.update(Message::Leave, &mut desk);

        assert!(viewer.slides.is_none() && !viewer.fills_the_screen);
    }

    #[test]
    fn a_folder_without_images_waits_for_the_first() {
        let mut viewer =
            Viewer::of_an_empty(PathBuf::from("/photos"), Settings::default(), Mimes::load());

        assert!(viewer.title_commands().is_empty());

        viewer.lie_beside(1, listed(&["a"]), Days::default());

        assert_eq!(viewer.title(), "a");
    }
}
