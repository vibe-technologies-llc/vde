use std::{
    cell::RefCell,
    collections::HashMap,
    env,
    ffi::{OsStr, OsString},
    path::{Component, Path, PathBuf},
    rc::Rc,
    sync::{Arc, LazyLock},
    thread,
    time::Instant,
};

use vde_core::{Chord, Key, Modifiers, Picture, Size};
use vde_dates::Dates;
use vde_phones_client::{
    Client as PhonesClient, Device as PairedDevice, DeviceKey, Watching as PhonesWatching,
};
use vde_programs::{Dress, FOLDER, Kinds, Mimes, Openers, is_a_program};
use vde_shares::Meant;
use vde_toolkit::{
    About, Album, App, Command, Desk, Dialog, Element, Heeded, Input, Leaf, Neighbour, OwnAsked,
    OwnSettings, Parcel, Pick, SettingsTab, Shuffle, Stepping, TabAsked, Zoom,
    config::{self, Arranged, Detail, Settings, Sorted},
    sheet::Change,
    theme::Appearance,
    wayland,
    widgets::{Icon, Measure, Pane, Question, Rect, Tab, TabId, TabSign, Tabs},
};
use vde_words::common;
use vde_work::{Bin, Echoes, Folder, Found, Orders, Sorting, Trouble, Watch, Way, Why, title_of};

use crate::{
    admin::{Admin, Asking, Pending},
    asking,
    beside::{Beside, Siding},
    by_day::{ByDay, Days, Shots},
    choosing::{self, Choice, Chooser},
    completing::Below,
    counts::{Count, Counted, Counts},
    doing::{Deed, Doing, Naming},
    drive,
    error::Error,
    finding::{self, Scope},
    glancing::Glances,
    going::Shown,
    keeper::{Keeper, Kept},
    keys, menus,
    packing::{self, Packer, Packs},
    pictures::{Made, Pictures, Wanted},
    places::Places,
    plugged::{Plug, Plugged},
    properties,
    renaming::{self, Renames},
    seen::{InOrder, Job, Ready, Seen, Step, Stood},
    shares::{Net, Shares},
    side, sizes,
    unfolded::Unfolded,
    view,
    weighing::Weighing,
    words,
};

const ICON: &str = vde_programs::own_icons::FILES;

#[derive(Clone, Debug, PartialEq)]
pub enum Arranging {
    By(Sorted),
    Falling(bool),
    FoldersFirst(bool),
    HiddenLast(bool),
    OnItsOwn(bool),
    Hidden(bool),
    As(Arranged),
    PhotosByDay(bool),
    Zoom(Zoom),
    Sidebar(Option<f32>),
    OffTheSide(String),
    AtTheSide(String, Shuffle),
    Column(Detail, bool),
    ColumnWide(Detail, Option<f32>),
}

#[derive(Clone, Debug)]
pub enum Message {
    Begun(Orders),
    Go(PathBuf),
    GoInATab(PathBuf),
    Step(Step),
    Up,
    Read(TabId, u64, Arc<Result<Folder, Trouble>>, Option<Arc<Ready>>),
    Ordered(TabId, u64, Arc<InOrder>),
    Unfold(OsString),
    Fold(OsString),
    Unfolded(TabId, PathBuf, OsString, Arc<Result<Unfolded, Trouble>>),
    KnowsTheShots(TabId),
    OfferSorting,
    OfferPrograms,
    TellAboutWhatIsChosen,
    Drive(drive::Said),
    Devices(Arc<Vec<PairedDevice>>),
    SendToDevice(DeviceKey, Vec<PathBuf>),
    Say(String),
    Changed(PathBuf),
    Weighed(u64, u64),
    Counted(Counted, Option<Count>),
    BinHolds(bool),
    Drawn(Wanted, Made),
    Programs(Arc<Openers>),
    Placed(Arc<Places>),
    Picked(Pick),
    Open(Vec<PathBuf>),
    ChooseAProgram(Vec<PathBuf>),
    OpenWith(String, Vec<PathBuf>),
    OpenATerminal(PathBuf),
    OpenSpace(PathBuf),
    MakeItUsual(bool),
    Arrange(Arranging),
    TypeAPath,
    CompleteThePath,
    KnownBelow(Arc<Below>),
    Typed(String),
    GoToWhatIsTyped,
    Seek(String),
    StopTyping,
    ShowTheWork(Option<u64>),
    Found(TabId, u64, Arc<Found>),
    SearchIn(Scope),
    FindInside,
    SortByFolder,
    ShowInItsFolder(PathBuf),
    OpenWhileCarrying(PathBuf),
    Keep(PathBuf, bool),
    CopyThePaths(Vec<PathBuf>),
    Do(Deed),
    Plug(Plug),
    Packs(Packs),
    Net(Net),
    Admin(Asking),
    Choose(Choice),
    Own(OwnAsked),
    ShowsPasswords,
    Side(Siding),
    In(TabId, Box<Self>),
    NewTab,
    CloseTheTab,
    NextTab,
    PreviousTab,
}

#[derive(Clone, Debug, Default)]
pub struct Opening {
    pub kind: String,
    pub files: Vec<PathBuf>,
    pub is_usual: bool,
}

pub struct Files {
    pub own: OwnSettings,
    pub tabs: Tabs,
    pub seen: HashMap<TabId, Seen>,
    pub beside: HashMap<TabId, Beside>,
    pub share: Option<f32>,
    pub by: config::Files,
    row_in_the_dialog: Option<u32>,
    pub orders: Orders,
    pub drive: Option<drive::Shown>,
    pub text: f32,
    pub width: f32,
    pub dates: Dates,
    pub mimes: Arc<Kinds>,
    pub openers: Arc<Openers>,
    pub usual_kept_in: Option<PathBuf>,
    pub runs_kept_in: Option<PathBuf>,
    pub pictures: Rc<Pictures>,
    pub counts: Rc<Counts>,
    pub weighing: Weighing,
    shots: Arc<Shots>,
    albums: RefCell<Vec<(Arc<Days>, Rc<Album>)>>,
    pub places: Rc<Places>,
    pub devices: Arc<Vec<PairedDevice>>,
    phones_watching: Option<PhonesWatching>,
    pub is_the_bin_full: bool,
    pub typed: Option<String>,
    pub shows_passwords: bool,
    pub marked_below: Option<usize>,
    pub below: Arc<Below>,
    pub opening: Opening,
    pub doing: Doing,
    pub plugged: Plugged,
    pub shares: Shares,
    pub glances: Glances,
    pub packer: Packer,
    pub admin: Admin,
    pub chooser: Option<Chooser>,
    pub scope: Scope,
    shown_work: Option<u64>,
    stood: HashMap<TabId, Stood>,
    pub(crate) asked: u64,
    chooses: Vec<OsString>,
    tells_about: Option<Vec<PathBuf>>,
    watch: Option<Watch>,
    pub(crate) in_the_settings: config::Files,
    echoes: Echoes<config::Files>,
    keeper: Option<Keeper>,
}

impl Files {
    pub fn showing(paths: &[PathBuf], tells_about: bool) -> Self {
        let folder = paths.first().and_then(|path| path.parent());

        Self {
            chooses: paths
                .iter()
                .filter_map(|path| path.file_name().map(Into::into))
                .collect(),
            tells_about: tells_about.then(|| paths.to_vec()),
            ..Self::new(folder.map_or_else(|| PathBuf::from("/"), Into::into))
        }
    }

    pub fn opening_the_drive(device: PathBuf) -> Self {
        let mut files = Self::new(env::home_dir().unwrap_or_else(|| PathBuf::from("/")));

        files.plugged.wanted = Some(device);
        files
    }

    pub fn new(path: PathBuf) -> Self {
        let tabs = Tabs::with(tab_of(&path));

        Self {
            own: OwnSettings::new(),
            seen: HashMap::from([(tabs.focused().id, Seen::at(path))]),
            tabs,
            beside: HashMap::new(),
            share: None,
            by: config::Files::default(),
            row_in_the_dialog: None,
            orders: Orders::default(),
            drive: None,
            text: 1.0,
            width: f32::MAX,
            dates: Dates::default(),
            mimes: Arc::new(LazyLock::new(Mimes::load)),
            openers: Arc::default(),
            usual_kept_in: None,
            runs_kept_in: None,
            pictures: Rc::default(),
            counts: Rc::default(),
            weighing: Weighing::default(),
            shots: Arc::default(),
            albums: RefCell::default(),
            places: Rc::default(),
            devices: Arc::default(),
            phones_watching: None,
            is_the_bin_full: false,
            typed: None,
            shows_passwords: false,
            marked_below: None,
            below: Arc::default(),
            opening: Opening::default(),
            doing: Doing::default(),
            plugged: Plugged::default(),
            shares: Shares::default(),
            glances: Glances::default(),
            packer: Packer::default(),
            admin: Admin::default(),
            chooser: None,
            scope: Scope::default(),
            shown_work: None,
            stood: HashMap::new(),
            chooses: Vec::new(),
            tells_about: None,
            watch: None,
            asked: 0,
            in_the_settings: config::Files::default(),
            echoes: Echoes::default(),
            keeper: None,
        }
    }

    pub fn sized_as_shown(&self) -> config::Files {
        const MOST_IN_A_DIALOG: u32 = 20;

        let row_size = match (&self.chooser, self.row_in_the_dialog) {
            (None, _) => self.by.row_size,
            (Some(_), Some(row)) => row,
            (Some(_), None) => self.by.row_size.min(MOST_IN_A_DIALOG),
        };

        config::Files {
            row_size,
            ..self.by.clone()
        }
    }

    fn keep_the_size(&mut self, size: u32) {
        let mut by = self.sized_as_shown();

        sizes::keep(&mut by, size);

        if self.chooser.is_some() {
            self.row_in_the_dialog = Some(by.row_size);
            by.row_size = self.by.row_size;
        }

        self.by = by;
    }

    pub fn is_narrow(&self) -> bool {
        const NARROWEST: f32 = 660.0;

        self.width < NARROWEST * self.text.max(1.0)
    }

    pub fn room_of_a_page(&self) -> f32 {
        const USUAL_SIDEBAR: f32 = 236.0;
        const SIDEBAR_OF_SIGNS: f32 = 52.0;
        const SHARE_OF_THE_SIDEBAR: f32 = 0.36;

        let usual = USUAL_SIDEBAR.min(self.width * SHARE_OF_THE_SIDEBAR);

        self.width
            - if self.is_narrow() {
                SIDEBAR_OF_SIGNS
            } else {
                self.by.sidebar.map_or(usual, |wide| wide as f32)
            }
    }

    pub fn shows_the_work(&mut self, number: Option<u64>) {
        self.shown_work = number;
    }

    pub fn going_shown(&self) -> Option<Shown<'_>> {
        let number = self.shown_work?;
        let running = &self.doing.running;
        let failed = self.doing.failed.as_ref();

        running
            .iter()
            .find(|running| running.number == number)
            .map(Shown::Running)
            .or(failed.map(Shown::Failed))
            .or(running.first().map(Shown::Running))
    }

    pub fn by_for(&self, folder: &Path) -> config::Files {
        self.orders.by_for(&self.by, folder)
    }

    pub fn shown(&self) -> &Seen {
        &self.seen[&self.in_use()]
    }

    pub fn shown_mut(&mut self) -> &mut Seen {
        let side = self.in_use();

        self.seen.get_mut(&side).expect("every side shows a folder")
    }

    pub fn go(&mut self, path: PathBuf, desk: &Desk<Message>) {
        self.own.step_back();
        self.typed = None;
        self.shown_work = None;
        self.asked += 1;

        if self.named_in_place().is_some() {
            self.doing.naming = None;
        }

        let number = self.asked;

        self.shown_mut().ask(path, Step::Onward, number);
        self.read(self.in_use(), desk);
    }

    pub fn step(&mut self, tab: TabId, step: Step, desk: &Desk<Message>) {
        self.asked += 1;

        let number = self.asked;
        let is_asked = self
            .seen
            .get_mut(&tab)
            .is_some_and(|seen| seen.step(step, number));

        if is_asked {
            self.read(tab, desk);
        }
    }

    fn read_the_first_folder(&mut self, orders: Orders, desk: &Desk<Message>) {
        self.orders = orders;

        for side in self.sides() {
            self.read_anew(side, desk);
        }

        let chooses = std::mem::take(&mut self.chooses);

        if !chooses.is_empty() {
            self.shown_mut().choose_once_read(chooses);
        }
    }

    pub(crate) fn read_anew(&mut self, tab: TabId, desk: &Desk<Message>) {
        self.asked += 1;

        let number = self.asked;
        let Some(seen) = self.seen.get_mut(&tab) else {
            return;
        };
        let is_searching = seen.search.as_ref().is_some_and(|search| search.is_going);

        match &mut seen.asked {
            Some(asked) => {
                asked.number = number;
                self.read(tab, desk);
            }

            None => self.step(tab, Step::Again, desk),
        }

        if is_searching {
            self.look(tab, desk);
        }
    }

    pub(crate) fn read(&mut self, tab: TabId, desk: &Desk<Message>) {
        self.groups_by_day(tab);

        let Some((asked, seen)) = self
            .seen
            .get(&tab)
            .and_then(|seen| Some((seen.asked.clone()?, seen)))
        else {
            return;
        };

        let recipe = seen.recipe(&self.by_for(&asked.path), &asked.path);
        let (mimes, post) = (Arc::clone(&self.mimes), desk.post());

        thread::spawn(move || {
            let read = Folder::read(asked.found(), &mimes).map_err(Trouble::from);
            let ready = read
                .as_ref()
                .ok()
                .map(|folder| Arc::new(recipe.ready(folder)));

            post.send(Message::Read(tab, asked.number, Arc::new(read), ready))
        });
    }

    pub fn album_of(&self, days: &Arc<Days>, tall: f32) -> Rc<Album> {
        const KEPT: usize = 4;

        let mut albums = self.albums.borrow_mut();

        let known = albums
            .iter()
            .find(|(of, album)| Arc::ptr_eq(of, days) && album.tall == tall);

        if let Some((_, album)) = known {
            return Rc::clone(album);
        }

        let album = Rc::new(Album::of(days.days.clone(), Arc::clone(&days.shapes), tall));

        albums.truncate(KEPT - 1);
        albums.insert(0, (Arc::clone(days), Rc::clone(&album)));
        album
    }

    fn groups_by_day(&mut self, tab: TabId) {
        let by_day = ByDay {
            shots: Arc::clone(&self.shots),
            dates: self.dates,
        };

        if let Some(seen) = self.seen.get_mut(&tab) {
            seen.by_day = Some(by_day);
        }
    }

    fn look_at_the_photos(&self, tab: TabId, desk: &Desk<Message>) {
        const AT_FIRST: usize = 48;
        const MOST_FAR_AWAY: usize = 400;

        let Some(listing) = self
            .seen
            .get(&tab)
            .map(|seen| &seen.listing)
            .filter(|listing| listing.days.is_some())
        else {
            return;
        };
        let (folder, order) = (Arc::clone(&listing.folder), Arc::clone(&listing.order));
        let (shots, post) = (Arc::clone(&self.shots), desk.post());

        if !shots.begins_with(&folder.path) {
            return;
        }

        thread::spawn(move || {
            let mut unknown = shots.unknown_of(&folder, &order);

            if folder.is_far_away {
                unknown.truncate(MOST_FAR_AWAY);
            }

            let later = unknown.split_off(unknown.len().min(AT_FIRST));

            if !unknown.is_empty() && !later.is_empty() {
                unknown.into_iter().for_each(|photo| shots.learn(photo));
                post.send(Message::KnowsTheShots(tab));
                unknown = Vec::new();
            }

            let learnt_more = !(unknown.is_empty() && later.is_empty());

            unknown
                .into_iter()
                .chain(later)
                .for_each(|photo| shots.learn(photo));
            shots.is_done_with(&folder.path);

            if learnt_more {
                post.send(Message::KnowsTheShots(tab));
            }
        });
    }

    fn unfold(&mut self, tab: TabId, name: OsString, desk: &Desk<Message>) {
        let wanted = self
            .seen
            .get_mut(&tab)
            .and_then(|seen| seen.unfold(name.clone()));

        if wanted.is_some() {
            self.read_inside(tab, name, desk);
        }
    }

    fn read_inside_again(&self, tab: TabId, desk: &Desk<Message>) {
        let names: Vec<OsString> = self
            .seen
            .get(&tab)
            .into_iter()
            .flat_map(|seen| seen.listing.inside.names())
            .map(OsStr::to_owned)
            .collect();

        for name in names {
            self.read_inside(tab, name, desk);
        }
    }

    fn read_inside(&self, tab: TabId, name: OsString, desk: &Desk<Message>) {
        let Some(seen) = self.seen.get(&tab) else {
            return;
        };
        let above = seen.path().to_path_buf();

        let recipe = seen.recipe(&self.by_for(&above), &above);
        let (mimes, post) = (Arc::clone(&self.mimes), desk.post());

        thread::spawn(move || {
            let unfolded = Folder::read(above.join(&name), &mimes)
                .map(|folder| Unfolded::of(name.clone(), folder, recipe))
                .map_err(Trouble::from);

            post.send(Message::Unfolded(tab, above, name, Arc::new(unfolded)))
        });
    }

    fn take_what_unfolds(
        &mut self,
        (tab, above, name): (TabId, &Path, &OsStr),
        unfolded: Arc<Result<Unfolded, Trouble>>,
        desk: &mut Desk<Message>,
    ) {
        let by = self.by_for(above);
        let Some(seen) = self.seen.get_mut(&tab).filter(|seen| seen.path() == above) else {
            return;
        };

        match Arc::unwrap_or_clone(unfolded) {
            Ok(unfolded) => {
                seen.take_what_unfolds(unfolded, &by);
                self.watch_what_is_shown();
            }

            Err(trouble) => {
                let was_shown = seen.listing.inside.holds(name);

                seen.fold(name);

                if !was_shown {
                    desk.say(trouble.told);
                }
            }
        }
    }

    pub(crate) fn arrange_a_tab(&mut self, tab: TabId, desk: &Desk<Message>) {
        self.groups_by_day(tab);

        let Some(path) = self.seen.get(&tab).map(|seen| seen.path().to_path_buf()) else {
            return;
        };
        let by = self.by_for(&path);
        let Some(Job {
            number,
            folder,
            recipe,
        }) = self.seen.get_mut(&tab).and_then(|seen| seen.arrange(&by))
        else {
            self.look_at_the_photos(tab, desk);
            return;
        };
        let post = desk.post();

        thread::spawn(move || {
            post.send(Message::Ordered(
                tab,
                number,
                Arc::new(recipe.order(&folder)),
            ))
        });
    }

    pub fn arrange_every_tab(&mut self, desk: &Desk<Message>) {
        let tabs: Vec<TabId> = self.seen.keys().copied().collect();

        for tab in tabs {
            let is_searched_anew = self.seen.get(&tab).is_some_and(|seen| {
                seen.search.as_ref().is_some_and(|search| {
                    search.shows_hidden != self.by_for(seen.path()).shows_hidden
                })
            });

            if is_searched_anew {
                self.look(tab, desk);
            } else {
                self.arrange_a_tab(tab, desk);
            }
        }
    }

    fn mark_the_tabs_that_are_read(&mut self) {
        for (tab, seen) in &self.seen {
            let is_read = seen
                .asked
                .as_ref()
                .is_some_and(|asked| !seen.is_read || asked.path != seen.path());

            if let Some(tab) = self.tabs.tab_mut(*tab) {
                tab.works(is_read);
            }
        }
    }

    pub fn take(
        &mut self,
        tab: TabId,
        number: u64,
        read: Arc<Result<Folder, Trouble>>,
        ready: Option<Arc<Ready>>,
        desk: &mut Desk<Message>,
    ) {
        let by = match read.as_ref() {
            Ok(folder) => self.by_for(&folder.path),
            Err(_) => self.by.clone(),
        };
        let Some(seen) = self.seen.get_mut(&tab) else {
            return;
        };

        if seen
            .asked
            .as_ref()
            .is_none_or(|asked| asked.number != number)
        {
            return;
        }

        match Arc::unwrap_or_clone(read) {
            Ok(folder) => {
                let is_another = seen.path() != folder.path;

                if is_another {
                    self.pictures.forget_what_waits();
                    self.counts.forget_what_waits();
                }

                let is_out_of_order = seen.take(folder, ready.map(Arc::unwrap_or_clone), &by);

                let is_to_be_searched = match &seen.search {
                    Some(search) => search.is_outdated,
                    None => is_another && seen.sought.is_some(),
                };

                if is_to_be_searched {
                    self.look(tab, desk);
                } else if is_out_of_order {
                    self.arrange_a_tab(tab, desk);
                } else {
                    self.look_at_the_photos(tab, desk);
                }

                self.name_the_tab_of(tab);
                self.watch_what_is_shown();
                self.plugged.measure(desk);

                self.take_out_what_is_gone();

                if let Some(paths) = self.tells_about.take() {
                    self.update(Message::Do(Deed::TellAbout(paths)), desk);
                }
            }

            Err(trouble) => {
                let asked = seen
                    .asked
                    .clone()
                    .filter(|asked| trouble.why == Why::Denied && !self.shares.hold(&asked.path));

                match (asked, self.admin.helper()) {
                    (Some(asked), Some(helper)) => helper.read(number, asked.path),

                    (Some(asked), None) => {
                        seen.asked = None;
                        self.offer_an_administrator(Pending::Look(tab, asked.path), desk);
                    }

                    (None, _) => {
                        let denied_nfs = seen
                            .asked
                            .as_ref()
                            .filter(|_| trouble.why == Why::Denied)
                            .and_then(|asked| self.shares.nfs_denied_reading(&asked.path));
                        let lost_phone = seen
                            .asked
                            .as_ref()
                            .filter(|_| trouble.why == Why::Cut)
                            .and_then(|asked| self.shares.phone_holding(&asked.path))
                            .map(|(key, _)| {
                                self.devices
                                    .iter()
                                    .find(|device| device.key == key)
                                    .map(|device| menus::clean_device_name(&device.name))
                                    .filter(|name| !name.is_empty())
                                    .unwrap_or_else(|| words::phone_default_name().to_owned())
                            });
                        let lost = seen
                            .asked
                            .take()
                            .filter(|_| trouble.why == Why::Cut)
                            .and_then(|asked| {
                                let (computer, at) = self.shares.computer_holding(&asked.path)?;

                                Some((computer, at, asked.path))
                            });

                        match (lost, lost_phone, denied_nfs) {
                            (Some((computer, at, path)), _, _) => {
                                self.offer_to_reach_again(&computer, at, &path, desk);
                            }

                            (None, Some(phone_name), _) => {
                                desk.say(words::phone_away(&phone_name));
                            }

                            (None, None, Some(note)) => desk.say(note),
                            (None, None, None) => desk.say(trouble.told),
                        }
                    }
                }
            }
        }
    }

    pub fn measure_spaces(&mut self, desk: &Desk<Message>) {
        let phone_mounts: Vec<PathBuf> = self
            .shares
            .joined
            .iter()
            .filter_map(|joined| match joined {
                vde_shares::Joined::Phone { phone, at }
                    if self.devices.iter().any(|device| {
                        device.key.0 == phone.0 && device.is_near && device.allows.browse_files
                    }) =>
                {
                    Some(at.clone())
                }

                _ => None,
            })
            .collect();

        self.plugged.measure_with_extra(phone_mounts, desk);
    }

    pub fn watch_what_is_shown(&self) {
        if let Some(watch) = &self.watch {
            let paths: Vec<PathBuf> = self
                .seen
                .values()
                .flat_map(|seen| {
                    let unfolded = seen.listing.inside.names();

                    std::iter::once(seen.path().to_path_buf())
                        .chain(seen.listing.folder.gathered_from.iter().cloned())
                        .chain(unfolded.map(|name| seen.path().join(name)))
                })
                .chain(self.places.bin().map(Path::to_path_buf))
                .collect();

            watch.look_at_soon(&paths);
        }
    }

    pub(crate) fn look_into_the_bin(&self, desk: &Desk<Message>) {
        let Some(shown) = self.places.bin().map(Path::to_path_buf) else {
            return;
        };
        let seen = desk.post();

        thread::spawn(move || {
            let bin = Bin::of_the_person();

            seen.send(Message::BinHolds(
                bin.files() == shown && bin.holds_something(),
            ))
        });
    }

    fn learn_the_places(&mut self, places: Arc<Places>, desk: &Desk<Message>) {
        self.places = Rc::new(Arc::unwrap_or_clone(places));
        self.watch_what_is_shown();
        self.look_into_the_bin(desk);
    }

    fn sees_a_change(&mut self, folder: &Path, desk: &Desk<Message>) {
        if self.places.bin() == Some(folder) {
            self.look_into_the_bin(desk);
        }

        if !self.doing.is_emptied_and_was_just_read(folder) {
            self.read_again(folder, desk);
        }
    }

    pub(crate) fn read_again(&mut self, folder: &Path, desk: &Desk<Message>) {
        let tabs: Vec<TabId> = self
            .seen
            .iter()
            .filter(|(_, seen)| seen.shows(folder) && seen.asked.is_none())
            .map(|(tab, _)| *tab)
            .collect();

        for tab in tabs {
            self.step(tab, Step::Again, desk);
        }

        let unfolded: Vec<(TabId, OsString)> = self
            .seen
            .iter()
            .filter_map(|(tab, seen)| Some((*tab, seen.unfolded_at(folder)?)))
            .collect();

        for (tab, name) in unfolded {
            self.read_inside(tab, name, desk);
        }
    }

    fn open_in_a_tab(&mut self, path: PathBuf, desk: &Desk<Message>) {
        if self.chooser.is_some() {
            self.go(path, desk);
            return;
        }

        self.own.step_back();
        self.typed = None;
        self.asked += 1;

        let shown = self.shown();
        let is_the_same = shown.path() == path && shown.search.is_none() && shown.sought.is_none();

        let mut seen = if is_the_same {
            Seen::beside(shown)
        } else {
            Seen::at(path.clone())
        };

        seen.ask(path.clone(), Step::Again, self.asked);

        let tab = self.tabs.open_beside_the_focused(tab_of(&path));

        self.seen.insert(tab, seen);
        self.read(tab, desk);
    }

    fn close(&mut self, tab: TabId, desk: &mut Desk<Message>) {
        if self.tabs.open().len() == 1 || self.chooser.is_some() {
            let home = env::home_dir().filter(|home| {
                self.own.tab() != SettingsTab::Closed && home != self.shown().path()
            });

            if let Some(home) = home {
                self.go(home, desk);
                self.own.come_to_the_front();
            } else {
                self.leave(desk);
            }

            return;
        }

        self.tabs.close(tab);
        self.seen.remove(&tab);

        if let Some(beside) = self.beside.remove(&tab) {
            self.seen.remove(&beside.side);
        }

        self.watch_what_is_shown();
    }

    fn pick(&mut self, pick: Pick, desk: &mut Desk<Message>) {
        self.end_the_naming_in_place(desk);

        let several = self.shown().listing.chosen.count() > 1;

        match pick {
            Pick::Out => self.go_up(desk),

            Pick::Open(at) if several && self.shown().listing.chosen.holds(at) => {
                self.open(self.shown().listing.chosen_paths(), desk);
            }

            Pick::Open(_) | Pick::OpenElsewhere(_) => {
                self.shown_mut().pick(&pick, Instant::now());

                let paths = self.shown().listing.chosen_paths();

                match paths.as_slice() {
                    [path]
                        if self.kind_of(path) == FOLDER
                            && matches!(pick, Pick::OpenElsewhere(_)) =>
                    {
                        self.open_in_a_tab(path.clone(), desk);
                    }

                    _ => self.open(paths, desk),
                }
            }

            Pick::Name(at) => {
                let listing = &self.shown().listing;
                let named = (!listing.folder.is_a_bin())
                    .then(|| listing.chosen_paths().pop())
                    .flatten()
                    .filter(|_| listing.chosen.holds(at));

                if let Some(path) = named {
                    self.does(Deed::Name(Naming::Anew(path)), desk);
                }
            }

            pick => self.shown_mut().pick(&pick, Instant::now()),
        }

        self.takes_a_choice_from_the_list();
    }

    fn open_while_carrying(&mut self, folder: PathBuf, desk: &Desk<Message>) {
        let shown = self.shown();
        let is_carried = shown.listing.chosen_paths().contains(&folder);

        if is_carried || folder == shown.path() {
            return;
        }

        let stood = shown.where_it_stands();

        self.stood.entry(self.in_use()).or_insert(stood);
        self.go(folder, desk);
    }

    pub(crate) fn forget_where_it_stood(&mut self, side: TabId) {
        self.stood.remove(&side);
    }

    fn come_back(&mut self, desk: &Desk<Message>) {
        for (tab, stood) in std::mem::take(&mut self.stood) {
            self.asked += 1;

            let number = self.asked;

            if let Some(seen) = self.seen.get_mut(&tab) {
                seen.come_back(stood, number);
                self.read(tab, desk);
            }
        }
    }

    fn go_up(&mut self, desk: &Desk<Message>) {
        if let Some(above) = self.shown().path().parent() {
            let above = self.as_the_one_bin(above);

            self.go(above, desk);
        }
    }

    pub fn as_the_one_bin(&self, folder: &Path) -> PathBuf {
        if self.shown().listing.folder.bin.as_deref() == Some(folder) {
            Bin::of_the_person().files()
        } else {
            folder.to_path_buf()
        }
    }

    pub fn read_the_bin_again(&mut self, desk: &Desk<Message>) {
        let the_bin = Bin::of_the_person().files();

        self.read_again(&the_bin, desk);
    }

    pub fn kind_of(&self, path: &Path) -> String {
        self.shown().listing.kind_of(path, &self.mimes)
    }

    fn open(&mut self, paths: Vec<PathBuf>, desk: &mut Desk<Message>) {
        const MOST_AT_ONCE: usize = 12;

        if let [path] = paths.as_slice()
            && self.kind_of(path) == FOLDER
        {
            self.go(path.clone(), desk);
            return;
        }

        if self.chooser.is_some() {
            self.choose(Choice::Accept, desk);
            return;
        }

        if paths.len() > MOST_AT_ONCE {
            let asked = words::open_many_title(paths.len() as u64);

            desk.ask(Question::new(
                asked,
                String::new(),
                words::open_many_accept(),
                Message::Open(paths),
            ));
            return;
        }

        self.open_now(paths, desk);
    }

    fn open_now(&mut self, paths: Vec<PathBuf>, desk: &mut Desk<Message>) {
        let mut together: Vec<(String, Vec<PathBuf>)> = Vec::new();
        let mut unknown = Vec::new();
        let mut programs = Vec::new();

        for path in paths {
            let kind = self.kind_of(&path);

            if kind == FOLDER {
                self.open_in_a_tab(path, desk);
                continue;
            }

            if is_a_program(&self.mimes, &kind) {
                programs.push((path, kind));
                continue;
            }

            let program = self
                .openers
                .of(&kind, &self.mimes)
                .first()
                .map(|program| program.id.clone());

            match program {
                None => unknown.push(path),
                Some(id) => match together.iter_mut().find(|(known, _)| *known == id) {
                    Some((_, files)) => files.push(path),
                    None => together.push((id, vec![path])),
                },
            }
        }

        for (id, files) in together {
            self.start(&id, &files, desk);
        }

        if !programs.is_empty() {
            self.open_program_files(programs, desk);
        }

        if !unknown.is_empty() {
            self.choose_a_program(unknown, desk);
        }
    }

    fn choose_a_program(&mut self, files: Vec<PathBuf>, desk: &mut Desk<Message>) {
        if let Some(first) = files.first() {
            self.opening = Opening {
                kind: self.kind_of(first),
                files,
                is_usual: false,
            };
            desk.raise(view::OPENING);
        }
    }

    fn start(&self, id: &str, files: &[PathBuf], desk: &mut Desk<Message>) {
        let program = self
            .openers
            .programs()
            .iter()
            .find(|program| program.id == id);

        if let Some(program) = program {
            let (program, files, post) = (program.clone(), files.to_vec(), desk.post());

            thread::spawn(move || {
                let environment = vde_toolkit::said_to_a_new_program();

                if let Err(error) = vde_programs::open(&program, &files, &environment) {
                    post.send(Message::Say(told(&error)));
                }
            });
        }
    }

    pub fn make_usual(&mut self, kind: &str, id: &str, desk: &mut Desk<Message>) {
        Arc::make_mut(&mut self.openers).remember_usual(&[kind], id);

        let usual = Kept::Usual {
            kind: kind.to_owned(),
            program: id.to_owned(),
            list: self.usual_kept_in.clone(),
        };

        self.keeper
            .get_or_insert_with(|| kept_by(None, desk))
            .keep(usual);
    }

    fn open_with(&mut self, id: &str, files: &[PathBuf], desk: &mut Desk<Message>) {
        if self.opening.is_usual && self.opening.files == files {
            let kind = self.opening.kind.clone();

            self.make_usual(&kind, id, desk);
        }

        desk.leave_the_leaf();
        self.start(id, files, desk);
    }

    fn arrange(&mut self, arranging: Arranging, desk: &mut Desk<Message>) {
        let folder = self.shown().path().to_path_buf();
        let shown = self.by_for(&folder);
        let reorders = matches!(
            arranging,
            Arranging::By(_)
                | Arranging::Falling(_)
                | Arranging::FoldersFirst(_)
                | Arranging::HiddenLast(_)
                | Arranging::OnItsOwn(_)
                | Arranging::Hidden(_)
                | Arranging::As(_)
                | Arranging::PhotosByDay(_)
        );

        match arranging {
            Arranging::By(sorted) => {
                if let Some(search) = &mut self.shown_mut().search {
                    search.by_folder = None;
                }

                let is_falling = shown.sorted == sorted && !shown.is_falling;

                self.sort(&folder, Sorting { sorted, is_falling });
            }

            Arranging::Falling(is_falling) => self.sort(
                &folder,
                Sorting {
                    is_falling,
                    ..Sorting::of(&shown)
                },
            ),

            Arranging::OnItsOwn(true) => {
                self.orders.keep(&folder, Sorting::of(&shown));
                self.keep_the_orders();
            }

            Arranging::OnItsOwn(false) => {
                self.orders.forget(&folder);
                self.keep_the_orders();
            }

            Arranging::FoldersFirst(puts) => self.by.puts_folders_first = puts,
            Arranging::HiddenLast(puts) => self.by.puts_hidden_last = puts,
            Arranging::Hidden(shows) => self.by.shows_hidden = shows,

            Arranging::As(arranged) => self.by.arranged = arranged,
            Arranging::PhotosByDay(groups) => self.by.groups_photos_by_day = groups,

            Arranging::Zoom(zoom) => {
                self.keep_the_size(sizes::zoomed(&self.sized_as_shown(), zoom));
            }

            Arranging::Sidebar(wide) => self.by.sidebar = wide.map(|wide| wide.round() as u32),

            Arranging::OffTheSide(key) => {
                if !self.by.side_hidden.contains(&key) {
                    self.by.side_hidden.push(key);
                }
            }

            Arranging::AtTheSide(key, Shuffle::To(place)) => {
                self.by.side_order = side::moved(&self.at_the_side(), &key, place);
            }

            Arranging::AtTheSide(_, Shuffle::Away | Shuffle::LetGo) => {}

            Arranging::Column(detail, is_shown) => {
                self.by.columns.retain(|column| *column != detail);

                if is_shown {
                    self.by.columns.push(detail);
                    self.by.columns.sort_unstable();
                }
            }

            Arranging::ColumnWide(detail, Some(wide)) => {
                self.by.column_widths.insert(detail, wide.round() as u32);
            }

            Arranging::ColumnWide(detail, None) => {
                self.by.column_widths.remove(&detail);
            }
        }

        if reorders {
            self.arrange_every_tab(desk);
        }

        self.echoes.sent(self.by.clone());
        self.keep_later(Kept::Settings(self.by.clone()));
    }

    fn sort(&mut self, folder: &Path, sorting: Sorting) {
        if self.orders.of(folder).is_some() {
            self.orders.keep(folder, sorting);
            self.keep_the_orders();
        } else {
            sorting.put_into(&mut self.by);
        }
    }

    fn keep_the_orders(&self) {
        self.keep_later(Kept::Orders(self.orders.clone()));
    }

    fn keep_later(&self, kept: Kept) {
        if let Some(keeper) = &self.keeper {
            keeper.keep(kept);
        }
    }

    fn go_to_what_is_typed(&mut self, desk: &mut Desk<Message>) {
        let Some(typed) = self.typed.take() else {
            return;
        };
        let typed = typed.trim();

        match Meant::read(typed) {
            Some(Meant::Share(address)) => {
                self.go_about_the_net(Net::Visit(address), desk);
                return;
            }

            Some(Meant::Computer(computer)) => {
                self.go_about_the_net(Net::Reach(computer), desk);
                return;
            }

            None => {}
        }

        self.go(self.path_meant_by(typed), desk);
    }

    pub fn path_meant_by(&self, typed: &str) -> PathBuf {
        let home = env::home_dir().unwrap_or_default();

        let path = if let Some(path) = vde_core::path_of(typed) {
            path
        } else if typed == "~" {
            home
        } else if let Some(below) = typed.strip_prefix("~/") {
            home.join(below)
        } else {
            self.shown().path().join(typed)
        };

        tidied(&path)
    }

    fn seek(&mut self, sought: Option<String>, desk: &Desk<Message>) {
        self.shown_mut().sought = sought;
        self.look(self.in_use(), desk);
    }

    fn take_what_was_found(&mut self, tab: TabId, number: u64, found: &Found) {
        let Some(path) = self.seen.get(&tab).map(|seen| seen.path().to_path_buf()) else {
            return;
        };
        let by = self.by_for(&path);

        if let Some(seen) = self.seen.get_mut(&tab) {
            seen.take_what_was_found(number, found, &by);
        }
    }

    fn keep(&mut self, path: &Path, is_kept: bool) {
        Rc::make_mut(&mut self.places).keep(path, is_kept);
        self.keep_later(Kept::Favourite {
            path: path.to_path_buf(),
            is_kept,
        });
    }

    fn commands_that_do(&self) -> Vec<Command<Message>> {
        let control = |key| Chord::new(Modifiers::CONTROL, key);
        let does = |icon, name: &str, deed| Command::new(icon, name, Message::Do(deed));

        let mut commands = vec![
            does(
                Icon::Plus,
                words::command_new_folder(),
                Deed::Name(Naming::AFolder),
            )
            .on(Chord::new(
                Modifiers::CONTROL | Modifiers::SHIFT,
                Key::Letter('n'),
            )),
            does(
                Icon::File,
                words::command_new_file(),
                Deed::Name(Naming::AFile),
            ),
            does(Icon::Paste, common::paste(), Deed::Paste).on(keys::PASTE),
            does(Icon::Undo, common::undo(), Deed::Undo).on(control(Key::Letter('z'))),
            does(Icon::Redo, common::redo(), Deed::Redo).on(Chord::new(
                Modifiers::CONTROL | Modifiers::SHIFT,
                Key::Letter('z'),
            )),
        ];

        commands.push(if self.admin.helper().is_some() {
            Command::new(
                Icon::Lock,
                words::admin_stop(),
                Message::Admin(Asking::Stop),
            )
        } else {
            Command::new(
                Icon::Lock,
                words::admin_begin(),
                Message::Admin(Asking::Begin(None)),
            )
        });

        if self.is_in_the_bin() {
            commands.push(does(
                Icon::Trash,
                words::status_empty_bin(),
                Deed::EmptyTheBin,
            ));
        }

        if let Some(path) = finding::chosen_one(self.shown()) {
            commands.push(
                Command::new(
                    Icon::Folder,
                    words::menu_show_in_folder(),
                    Message::ShowInItsFolder(path),
                )
                .on(control(Key::Enter)),
            );
        }

        let listing = &self.shown().listing;

        commands.push(
            Command::new(
                Icon::Info,
                words::menu_properties(),
                Message::TellAboutWhatIsChosen,
            )
            .on(keys::PROPERTIES),
        );

        if listing.chosen.is_empty() {
            return commands;
        }

        let renames = match listing.chosen.count() {
            1 => listing
                .chosen_paths()
                .pop()
                .map(|path| (words::command_rename(), Deed::Name(Naming::Anew(path)))),
            _ => Some((words::command_rename_all(), Deed::NameAll(Renames::Begin))),
        };

        commands
            .extend(renames.map(|(text, deed)| does(Icon::Pencil, text, deed).on(keys::RENAME)));
        commands.extend([
            does(Icon::Copy, common::copy(), Deed::Take(false)).on(keys::COPY),
            does(Icon::Scissors, common::cut(), Deed::Take(true)).on(keys::CUT),
            does(Icon::Trash, words::menu_move_to_bin(), Deed::ThrowAway).on(keys::THROW_AWAY),
            does(Icon::Trash, words::command_delete_for_good(), Deed::Delete).on(keys::DELETE),
        ]);
        commands
    }

    fn commands_for_the_sides(&self) -> Vec<Command<Message>> {
        let sides = |icon, name: &str, siding, modifiers, key| {
            Command::new(icon, name, Message::Side(siding))
                .on(Chord::new(modifiers, Key::Function(key)))
        };
        let (none, shift) = (Modifiers::NONE, Modifiers::SHIFT);

        if self.chooser.is_some() {
            return Vec::new();
        }

        if self.the_other().is_none() {
            return vec![sides(
                Icon::Halves,
                words::side_open(),
                Siding::Turn,
                none,
                3,
            )];
        }

        let mut commands = vec![
            sides(Icon::Halves, words::side_close(), Siding::Turn, none, 3),
            sides(
                Icon::Arrow,
                words::side_turn(),
                Siding::TurnToTheOther,
                none,
                6,
            ),
        ];

        if !self.shown().listing.chosen.is_empty() {
            commands.extend([
                sides(
                    Icon::Copy,
                    words::side_copy(),
                    Siding::Bring(Way::Copy),
                    shift,
                    5,
                ),
                sides(
                    Icon::Arrow,
                    words::side_move(),
                    Siding::Bring(Way::Move),
                    shift,
                    6,
                ),
            ]);
        }

        commands
    }

    fn is_typing(&self) -> bool {
        self.typed.is_some() || self.shown().sought.is_some() || self.named_in_place().is_some()
    }
}

impl From<OwnAsked> for Message {
    fn from(asked: OwnAsked) -> Self {
        Self::Own(asked)
    }
}

impl From<Change> for Message {
    fn from(change: Change) -> Self {
        Self::Own(change.into())
    }
}

impl App for Files {
    type Message = Message;

    fn is_found_where_it_was(&self) -> bool {
        self.chooser.is_none()
    }

    fn keeps_what_is_brought(&self) -> bool {
        self.chooser.is_none()
    }

    fn title(&self) -> String {
        if self.own.is_in_front() {
            return common::files().to_owned();
        }

        self.chooser.as_ref().map_or_else(
            || self.shown().title(),
            |chooser| chooser.title().to_owned(),
        )
    }

    fn page(&self) -> String {
        if self.own.is_in_front() {
            return "settings".to_owned();
        }

        let shown: Vec<String> = self
            .sides()
            .iter()
            .map(|side| format!("{side:?} {}", self.seen[side].path().display()))
            .collect();

        shown.join(" | ")
    }

    fn parent(&self) -> Option<String> {
        self.chooser.as_ref()?.asked.parent.clone()
    }

    fn size(&self) -> Size {
        if self.chooser.is_some() {
            return Size {
                width: 940,
                height: 620,
            };
        }

        Size {
            width: 1100,
            height: 720,
        }
    }

    fn is_fitted(&mut self, width: f32, _: f32) -> bool {
        let has_changed = self.width != width;

        self.width = width;
        has_changed
    }

    fn least_size(&self) -> Size {
        Size {
            width: 480,
            height: 300,
        }
    }

    fn icon(&self) -> Option<Picture> {
        const SIDE: u32 = 32;

        self.pictures.of(Wanted::Icon {
            name: ICON.to_owned(),
            side: SIDE,
        })
    }

    fn settings_tab(&self) -> SettingsTab {
        self.own.tab()
    }

    fn opens_its_settings(&self) -> Option<Message> {
        (!self.own.is_in_front()).then_some(Message::Own(OwnAsked::Open))
    }

    fn about(&self) -> Option<About> {
        const SIDE: u32 = 96;

        self.chooser.is_none().then(|| About {
            name: common::files(),
            sentence: words::app_about(),
            picture: self.pictures.of(Wanted::Icon {
                name: ICON.to_owned(),
                side: SIDE,
            }),
        })
    }

    fn begin(&mut self, desk: &mut Desk<Message>) {
        let (drawn, changed, programs) = (desk.post(), desk.post(), desk.post());
        let counted = desk.post();

        self.pictures = Rc::new(Pictures::drawn_by(&self.mimes, move |wanted, made| {
            drawn.send(Message::Drawn(wanted, made))
        }));
        self.counts = Rc::new(Counts::made_by(move |what, count| {
            counted.send(Message::Counted(what, count))
        }));
        self.watch = Watch::new(move |folder| changed.send(Message::Changed(folder)));
        self.places = Rc::new(Places::known());

        let placed = desk.post();

        thread::spawn(move || placed.send(Message::Placed(Arc::new(Places::here()))));

        let kept_at = Orders::place();
        let begun = desk.post();

        self.keeper = Some(kept_by(kept_at.clone(), desk));
        self.takes_up_what_goes_on_behind(desk);
        self.plugged = Plugged::watched(self.plugged.wanted.take(), desk);
        self.shares = Shares::watched(desk);

        let phones_post = desk.post();
        let phones_client = PhonesClient::here();
        let initial_client = phones_client.clone();

        thread::spawn(move || {
            if let Ok(state) = initial_client.state() {
                phones_post.send(Message::Devices(Arc::new(state.devices)));
            }
        });

        let watch_post = desk.post();

        self.phones_watching = phones_client
            .watch(move |state| {
                watch_post.send(Message::Devices(Arc::new(state.devices)));
            })
            .ok();

        thread::spawn(move || programs.send(Message::Programs(Arc::new(Openers::load()))));
        thread::spawn(move || {
            begun.send(Message::Begun(
                kept_at
                    .as_deref()
                    .map(Orders::load_from)
                    .unwrap_or_default(),
            ))
        });
    }

    fn settled(&mut self, settings: &Settings, desk: &mut Desk<Message>) {
        self.pictures.dress(Dress {
            theme: settings.icons.theme.clone(),
            folders: settings.folders(),
            is_on_dark: settings.appearance == Appearance::Dark,
            accent: Some(settings.accent_on_dark()),
        });
        self.own.settled(settings);
        self.text = settings.text_of(&vde_toolkit::own_name()).share() as f32;
        self.dates = Dates::of_the_person(settings.time.hours);

        let is_older = self
            .echoes
            .is_older_than_what_was_said_last(&settings.files);

        if !is_older && self.in_the_settings != settings.files {
            let before = Sorting::of(&self.by);
            let shown = (
                self.by.puts_folders_first,
                self.by.puts_hidden_last,
                self.by.shows_hidden,
                self.by.arranged,
                self.by.groups_photos_by_day,
            );

            self.in_the_settings = settings.files.clone();
            self.by = settings.files.clone();

            if before != Sorting::of(&self.by)
                || shown
                    != (
                        self.by.puts_folders_first,
                        self.by.puts_hidden_last,
                        self.by.shows_hidden,
                        self.by.arranged,
                        self.by.groups_photos_by_day,
                    )
            {
                self.arrange_every_tab(desk);
            }
        }
    }

    fn view(&self) -> Element<Message> {
        view::of(self)
    }

    fn dialog(&self) -> Option<Dialog<Message>> {
        packing::dialog(self)
            .or_else(|| asking::dialog(self))
            .or_else(|| drive::dialog(self))
            .or_else(|| properties::dialog(self))
    }

    fn leaf(&self, name: &str) -> Option<Leaf<Message>> {
        if let Some(leaf) = self.own.leaf(name) {
            return Some(leaf);
        }

        match name {
            choosing::SORTS => choosing::sorts(self),
            choosing::ASKED => choosing::asked(self),
            view::OPENING => Some(view::opening(self)),
            view::NAMING => view::naming(self),
            view::RENAMING => renaming::leaf(self),
            view::CLASHING => asking::clashing(self),
            view::UNLOCKING => view::unlocking(self),
            view::VISITING => view::visiting(self),
            view::LOCKED => packing::password_leaf(self),
            _ => None,
        }
    }

    fn leaf_turned(&mut self, name: &'static str, is_open: bool, desk: &mut Desk<Message>) {
        self.own.leaf_turned();
        self.shows_passwords = false;

        match name {
            _ if is_open => {}
            view::NAMING => self.doing.naming = None,
            view::RENAMING => self.doing.renaming = None,
            view::CLASHING => self.ask_about_the_next_clash(desk),
            view::UNLOCKING => self.plugged.close_the_lock(),
            view::VISITING if desk.is_taken_away() => self.shares.put_the_visit_aside(),
            view::VISITING => self.shares.close_the_door(),

            view::LOCKED => {
                if self.packer.close_the_lock() {
                    desk.raise(view::LOCKED);
                }
            }

            _ => {}
        }
    }

    fn pasted(&mut self, files: wayland::Files, desk: &mut Desk<Message>) {
        self.bring(files, desk);
    }

    fn carrying_ends(&mut self, is_dropped: bool, desk: &mut Desk<Message>) {
        if is_dropped {
            self.stood.clear();
        } else {
            self.come_back(desk);
        }
    }

    fn asked_to_close(&mut self, desk: &mut Desk<Message>) {
        self.leave(desk);
    }

    fn keys_came(&mut self, desk: &mut Desk<Message>) {
        self.glances.has_the_keys = true;
        self.comes_to_the_front_or_leaves_it(desk);
    }

    fn keys_left(&mut self, desk: &mut Desk<Message>) {
        self.glances.has_the_keys = false;
        self.comes_to_the_front_or_leaves_it(desk);
    }

    fn comes_into_sight(&mut self, is_in_sight: bool, desk: &mut Desk<Message>) {
        self.glances.is_hidden = !is_in_sight;
        self.comes_to_the_front_or_leaves_it(desk);
    }

    fn update(&mut self, message: Message, desk: &mut Desk<Message>) {
        match message {
            Message::Begun(orders) => self.read_the_first_folder(orders, desk),
            Message::Go(path) => self.go(path, desk),
            Message::GoInATab(path) => self.open_in_a_tab(path, desk),

            Message::Step(step) => {
                self.step(self.in_use(), step, desk);

                if step == Step::Again {
                    self.look_again(self.in_use(), desk);
                    self.read_inside_again(self.in_use(), desk);
                }
            }

            Message::Up => self.go_up(desk),
            Message::Read(tab, number, read, ready) => self.take(tab, number, read, ready, desk),

            Message::Ordered(tab, number, order) => {
                if let Some(seen) = self.seen.get_mut(&tab) {
                    let by = self.orders.by_for(&self.by, seen.path());

                    seen.ordered(number, Arc::unwrap_or_clone(order), &by);
                }

                self.look_at_the_photos(tab, desk);
                self.take_out_what_is_gone();
            }

            Message::Unfold(name) => self.unfold(self.in_use(), name, desk),
            Message::Fold(name) => self.shown_mut().fold(&name),

            Message::Unfolded(tab, above, name, unfolded) => {
                self.take_what_unfolds((tab, &above, &name), unfolded, desk);
            }

            Message::ShowTheWork(number) => {
                self.own.step_back();
                self.shown_work = number;
            }

            Message::KnowsTheShots(tab) => self.arrange_a_tab(tab, desk),

            Message::TellAboutWhatIsChosen => {
                let chosen = self.shown().listing.chosen_paths();
                let told_about = if chosen.is_empty() {
                    vec![self.shown().path().to_path_buf()]
                } else {
                    chosen
                };

                self.does(Deed::TellAbout(told_about), desk);
            }

            Message::OfferSorting => {
                desk.offer(menus::of_sorting(&menus::Around::of(self, self.in_use())))
            }

            Message::OfferPrograms => {
                desk.offer(menus::of_programs(&menus::Around::of(self, self.in_use())))
            }

            Message::Drive(said) => self.about_a_drive(said, desk),

            Message::Devices(devices) => {
                self.devices = devices;

                let forgotten: Vec<PathBuf> = self
                    .shares
                    .joined
                    .iter()
                    .filter_map(|joined| match joined {
                        vde_shares::Joined::Phone { phone, at }
                            if !self.devices.iter().any(|device| device.key.0 == phone.0) =>
                        {
                            Some(at.clone())
                        }

                        _ => None,
                    })
                    .collect();

                for at in forgotten {
                    self.go_about_the_net(Net::LetGo(at), desk);
                }

                self.measure_spaces(desk);
            }

            Message::SendToDevice(device, paths) => {
                let found = self
                    .devices
                    .iter()
                    .find(|known| known.key == device)
                    .map(|known| (known.name.clone(), known.is_near));
                let post = desk.post();

                thread::spawn(move || {
                    let (name, is_near) = found.unwrap_or_else(|| (String::new(), true));

                    match PhonesClient::here().send_files(device, paths) {
                        Ok(_) => {
                            let message = if is_near {
                                words::send_to_sent(&name)
                            } else {
                                words::send_to_waiting(&name)
                            };

                            post.send(Message::Say(message));
                        }

                        Err(error) => {
                            eprintln!("vde-files: could not send to device: {error}");
                            post.send(Message::Say(words::send_to_failed(&name)));
                        }
                    }
                });
            }

            Message::Say(said) => desk.say(said),
            Message::Changed(folder) => self.sees_a_change(&folder, desk),
            Message::BinHolds(something) => self.is_the_bin_full = something,
            Message::Weighed(number, bytes) => self.learns_the_weight(number, bytes),
            Message::Counted(what, count) => self.counts.learn(what, count),
            Message::Drawn(wanted, made) => self.pictures.learn(wanted, made),
            Message::Programs(openers) => self.openers = openers,
            Message::Placed(places) => self.learn_the_places(places, desk),
            Message::Picked(pick) => self.pick(pick, desk),
            Message::Open(paths) => self.open_now(paths, desk),
            Message::ChooseAProgram(files) => self.choose_a_program(files, desk),
            Message::OpenWith(id, files) => self.open_with(&id, &files, desk),
            Message::OpenATerminal(folder) => open_a_terminal(folder, desk),
            Message::OpenSpace(folder) => open_space(folder, desk),
            Message::MakeItUsual(is_usual) => self.opening.is_usual = is_usual,
            Message::Arrange(arranging) => self.arrange(arranging, desk),
            Message::Typed(typed) => self.type_a_path(typed, desk),
            Message::CompleteThePath => self.complete_what_is_typed(desk),
            Message::KnownBelow(below) => self.learn_what_lies_below(below),
            Message::GoToWhatIsTyped => self.go_to_what_is_typed(desk),

            Message::Seek(sought) => {
                self.own.step_back();
                self.seek(Some(sought), desk);
            }

            Message::Found(tab, number, found) => self.take_what_was_found(tab, number, &found),
            Message::SearchIn(scope) => self.search_in(scope, desk),

            Message::FindInside => {
                if self.shown().sought.is_none() {
                    self.shown_mut().sought = Some(String::new());
                }

                self.typed = None;
                self.search_in(Scope::Inside, desk);
            }

            Message::SortByFolder => {
                self.shown_mut().sort_by_folder();
                self.arrange_a_tab(self.in_use(), desk);
            }

            Message::ShowInItsFolder(path) => self.show_in_its_folder(&path, desk),
            Message::OpenWhileCarrying(folder) => self.open_while_carrying(folder, desk),
            Message::Keep(path, is_kept) => self.keep(&path, is_kept),
            Message::Plug(plug) => self.plug(plug, desk),
            Message::Net(net) => self.go_about_the_net(net, desk),
            Message::Admin(asking) => self.administer(asking, desk),
            Message::Choose(choice) => self.choose(choice, desk),

            Message::NewTab | Message::NextTab | Message::PreviousTab if self.chooser.is_some() => {
            }

            Message::Do(deed) => self.does(deed, desk),
            Message::Packs(said) => self.packs(said, desk),
            Message::Own(asked) => self.own.update(asked, desk),
            Message::ShowsPasswords => self.shows_passwords = !self.shows_passwords,
            Message::Side(siding) => self.side(siding, desk),

            Message::In(side, message) => {
                self.turn_to(side);
                self.update(*message, desk);
            }

            Message::NewTab => self.open_in_a_tab(self.shown().path().to_path_buf(), desk),
            Message::CloseTheTab if self.own.is_in_front() => self.own.leave(),
            Message::CloseTheTab => self.close(self.tabs.focused().id, desk),
            Message::NextTab => self.own.turn(&mut self.tabs, Neighbour::Next),
            Message::PreviousTab => self.own.turn(&mut self.tabs, Neighbour::Previous),

            Message::TypeAPath => {
                self.seek(None, desk);

                let path = self.shown().path().display().to_string();

                self.typed = Some(if path.ends_with('/') {
                    path
                } else {
                    format!("{path}/")
                });
            }

            Message::StopTyping if self.named_in_place().is_some() => {
                self.doing.naming = None;
            }

            Message::StopTyping => {
                self.typed = None;
                self.seek(None, desk);
            }

            Message::CopyThePaths(paths) => {
                let lines: Vec<String> = paths
                    .iter()
                    .map(|path| path.display().to_string())
                    .collect();

                self.doing.note_copied();
                desk.copy(lines.join("\n"));
            }
        }

        self.mark_the_tabs_that_are_read();
        self.glance_at_what_lies_far(desk);
        self.weighs_what_is_chosen(desk);
    }

    fn hears(
        &mut self,
        input: Input<'_>,
        _: Rect,
        _: &Measure,
        desk: &mut Desk<Message>,
    ) -> Heeded {
        let Input::Key(event) = input else {
            return Heeded::Not;
        };

        if self.packer.dialog.is_none() {
            return self.marks_what_could_be_meant(event, desk);
        }

        let Some(said) = self.packer.typed(event) else {
            return Heeded::Not;
        };

        self.packs(Packs::Compress(said), desk);
        Heeded::Anew
    }

    fn stepped(&self, stepping: Stepping, region: Option<&str>) -> Option<Message> {
        if self.own.is_in_front() {
            return None;
        }

        let pointed_at = self.sides().into_iter().find(|side| {
            region.is_some_and(|region| region.starts_with(&view::region_of_a_side(*side)))
        });
        let step = Message::Step(match stepping {
            Stepping::Back => Step::Back,
            Stepping::Forward => Step::Forward,
        });

        Some(match pointed_at {
            Some(side) => Message::In(side, Box::new(step)),
            None => step,
        })
    }

    fn commands(&self) -> Vec<Command<Message>> {
        let control = |key| Chord::new(Modifiers::CONTROL, key);
        let alt = |key| Chord::new(Modifiers::ALT, key);
        let plain = |key| Chord::new(Modifiers::NONE, key);
        let arrange =
            |icon, name: &str, arranging| Command::new(icon, name, Message::Arrange(arranging));

        let mut commands = vec![
            Command::new(
                Icon::Left,
                words::command_go_back(),
                Message::Step(Step::Back),
            )
            .on(alt(Key::Left)),
            Command::new(
                Icon::Right,
                words::command_go_forward(),
                Message::Step(Step::Forward),
            )
            .on(alt(Key::Right)),
            Command::new(Icon::Up, words::command_go_above(), Message::Up).on(keys::ABOVE),
            Command::new(Icon::Pencil, words::toolbar_type_path(), Message::TypeAPath)
                .on(control(Key::Letter('l'))),
            Command::new(
                Icon::Network,
                words::share_connect(),
                Message::Net(Net::Connect),
            ),
            Command::new(
                Icon::Search,
                words::toolbar_find_in_folder(),
                Message::Seek(self.shown().sought.clone().unwrap_or_default()),
            )
            .on(control(Key::Letter('f'))),
            Command::new(
                Icon::Search,
                words::command_find_inside(),
                Message::FindInside,
            )
            .on(Chord::new(
                Modifiers::CONTROL | Modifiers::SHIFT,
                Key::Letter('f'),
            )),
            Command::new(
                Icon::Restart,
                words::command_read_again(),
                Message::Step(Step::Again),
            )
            .on(plain(Key::Function(5))),
            Command::new(Icon::Plus, words::menu_new_tab(), Message::NewTab).on(keys::NEW_TAB),
            Command::new(
                Icon::Close,
                words::command_close_tab(),
                Message::CloseTheTab,
            )
            .on(control(Key::Letter('w'))),
            Command::new(Icon::Arrow, words::command_next_tab(), Message::NextTab)
                .on(control(Key::PageDown)),
            Command::new(
                Icon::Left,
                words::command_previous_tab(),
                Message::PreviousTab,
            )
            .on(control(Key::PageUp)),
            arrange(
                Icon::Look,
                if self.by.shows_hidden {
                    words::menu_hide_hidden()
                } else {
                    words::menu_show_hidden()
                },
                Arranging::Hidden(!self.by.shows_hidden),
            )
            .on(keys::HIDDEN),
            arrange(
                Icon::Grid,
                words::command_show_icons(),
                Arranging::As(Arranged::Grid),
            )
            .on(keys::ICONS),
            arrange(
                Icon::Rows,
                words::command_show_list(),
                Arranging::As(Arranged::List),
            )
            .on(keys::LIST),
            arrange(
                Icon::Plus,
                words::command_larger(),
                Arranging::Zoom(Zoom::By(1)),
            )
            .on(control(Key::Letter('+'))),
            arrange(
                Icon::Minus,
                words::command_smaller(),
                Arranging::Zoom(Zoom::By(-1)),
            )
            .on(control(Key::Letter('-'))),
            arrange(
                Icon::Look,
                words::command_usual_size(),
                Arranging::Zoom(Zoom::Usual),
            )
            .on(control(Key::Letter('0'))),
            Command::new(
                Icon::Copy,
                words::menu_copy_folder_path(),
                Message::CopyThePaths(vec![self.shown().path().to_path_buf()]),
            ),
        ];

        commands.extend(self.commands_that_do());
        commands.extend(self.commands_for_the_sides());

        if self.own.is_in_front() {
            commands.retain(|command| {
                matches!(
                    command.means,
                    Message::NewTab
                        | Message::CloseTheTab
                        | Message::NextTab
                        | Message::PreviousTab
                )
            });
            commands.extend(self.own.commands());
            return commands;
        }

        if self.chooser.is_none() {
            commands.extend(self.own.commands());
        }

        if self.is_typing() {
            commands.push(
                Command::new(
                    Icon::Close,
                    words::command_stop_typing(),
                    Message::StopTyping,
                )
                .on(plain(Key::Escape)),
            );
        }

        if !self.could_be_meant().is_empty() {
            commands.push(
                Command::new(
                    Icon::Folder,
                    words::command_complete_path(),
                    Message::CompleteThePath,
                )
                .on(plain(Key::Tab)),
            );
        }

        if self.chooser.is_some() {
            commands.retain(|command| {
                !matches!(
                    command.means,
                    Message::NewTab | Message::NextTab | Message::PreviousTab
                )
            });

            if !self.is_typing() {
                commands.push(
                    Command::new(
                        Icon::Close,
                        words::command_choose_nothing(),
                        Message::Choose(Choice::Cancel),
                    )
                    .on(plain(Key::Escape)),
                );
            }
        }

        commands
    }

    fn tabs(&self) -> Option<&Tabs> {
        self.chooser.is_none().then_some(&self.tabs)
    }

    fn sign_of_tab(&self, tab: TabId) -> Option<TabSign> {
        let path = &self.seen.get(&tab)?.listing.folder.path;

        Some(
            view::picture_of_a_folder(self, path)
                .map_or(TabSign::Icon(Icon::Folder), TabSign::Picture),
        )
    }

    fn can_give_away(&self, tab: TabId) -> bool {
        self.may_move(tab)
    }

    fn tab_leaves(&mut self, tab: TabId, _desk: &mut Desk<Message>) -> Option<Parcel> {
        self.gives_away(tab).map(Parcel::of)
    }

    fn tab_arrives(&mut self, parcel: Parcel, place: usize, desk: &mut Desk<Message>) {
        match parcel.opened() {
            Some(moved) => self.takes_in(moved, place, desk),
            None => eprintln!("vde-files: what arrived is not a tab of Files"),
        }
    }

    fn glimpse_of(&self, tab: TabId) -> Vec<String> {
        self.seen.get(&tab).map(Seen::glimpse).unwrap_or_default()
    }

    fn tab_asked(&mut self, asked: TabAsked, desk: &mut Desk<Message>) {
        self.typed = None;

        self.own.tab_asked(asked, desk);

        match asked {
            TabAsked::Open => self.update(Message::NewTab, desk),
            TabAsked::Close(tab) => self.close(tab, desk),
            TabAsked::Move(tab, place) => self.tabs.move_to(tab, place),

            TabAsked::Focus(tab) => {
                self.tabs.focus(tab);
            }

            TabAsked::OpenTheSettings | TabAsked::LeaveTheSettings => {}
        }
    }
}

fn kept_by(orders: Option<PathBuf>, desk: &Desk<Message>) -> Keeper {
    let troubled = desk.post();

    Keeper::writing(orders, move |error: Error| {
        troubled.send(Message::Say(told(&error)));
    })
}

fn open_a_terminal(folder: PathBuf, desk: &Desk<Message>) {
    let post = desk.post();

    thread::spawn(move || {
        let environment = vde_toolkit::said_to_a_new_program();

        if let Err(error) = vde_programs::open_a_terminal(Some(&folder), &environment) {
            post.send(Message::Say(told(&error)));
        }
    });
}

fn open_space(folder: PathBuf, desk: &Desk<Message>) {
    let post = desk.post();

    thread::spawn(move || {
        let program = env::current_exe().map(|exe| exe.with_file_name("vde-space"));
        let begun = program.and_then(|space| {
            std::process::Command::new(space)
                .arg(&folder)
                .envs(vde_toolkit::said_to_a_new_program())
                .stdin(std::process::Stdio::null())
                .spawn()
        });

        match begun {
            Ok(mut child) => {
                let _ = child.wait();
            }

            Err(error) => {
                post.send(Message::Say(error.to_string()));
            }
        }
    });
}

pub(crate) fn tab_of(path: &Path) -> Tab {
    let mut tab = Tab::of(Pane::new(String::new()));

    tab.rename(&title_of(path));
    tab
}

fn tidied(path: &Path) -> PathBuf {
    let mut tidied = PathBuf::new();

    for part in path.components() {
        if part == Component::ParentDir {
            tidied.pop();
        } else {
            tidied.push(part);
        }
    }

    tidied
}

pub fn told(error: &dyn std::error::Error) -> String {
    match error.source() {
        Some(source) => format!("{error}: {source}"),
        None => error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use std::{
        env, fs,
        path::{Path, PathBuf},
        process,
        sync::{Arc, mpsc::channel},
        thread,
        time::{Duration, Instant},
    };

    use rustix::fs::{CWD, FileType, Mode, mknodat};
    use vde_toolkit::{
        App, Desk, Offscreen, OwnAsked, Pick, SettingsTab, TabAsked, Zoom,
        config::{Arranged, Detail, Settings, Sorted},
        wayland,
        widgets::{Icon, Measure, Moving, Shape, Size},
    };
    use vde_words::common;

    use super::{Arranging, Files, Folder, Message, Orders, Sorting, Trouble};
    use crate::{
        doing::Deed,
        places::{Place, Places},
        words,
    };

    const PATIENCE: Duration = Duration::from_secs(10);

    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let folder = env::temp_dir().join(format!("vde-files-{name}-{}", process::id()));

            fs::create_dir_all(&folder).unwrap();
            Self(folder)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn pipe_at(path: &Path) {
        mknodat(CWD, path, FileType::Fifo, Mode::RUSR | Mode::WUSR, 0).unwrap();
    }

    fn answers_in_time<T: Send + 'static>(what: impl FnOnce() -> T + Send + 'static) -> T {
        let (done, is_done) = channel();

        thread::spawn(move || done.send(what()));
        is_done
            .recv_timeout(PATIENCE)
            .expect("the thread that takes the keys waits for what never answers")
    }

    fn heard_until(files: &mut Files, desk: &mut Desk<Message>, is_so: impl Fn(&Files) -> bool) {
        while !is_so(files) {
            let message = desk.next_posted(PATIENCE).expect("an answer");

            files.update(message, desk);
        }
    }

    #[test]
    fn a_folder_is_reached_by_keys_alone_and_nothing_in_the_window_is_without_words() {
        let scratch = Scratch::new("walked");
        let home = scratch.0.join("people/home");

        fs::create_dir_all(home.join("Projects")).unwrap();

        for name in ["letter.txt", "photo.png"] {
            fs::write(home.join(name), name).unwrap();
        }

        let mut files = Files::showing(std::slice::from_ref(&home), false);
        let mut desk = Desk::default();

        files.update(Message::Begun(Orders::default()), &mut desk);
        heard_until(&mut files, &mut desk, |files| files.shown().asked.is_none());
        files.update(
            Message::Placed(Arc::new(Places {
                own: vec![Place {
                    key: "",
                    path: home.clone(),
                    name: "Home".to_owned(),
                    icon: "user-home",
                    sign: Icon::Folder,
                }],
                favourites: Vec::new(),
            })),
            &mut desk,
        );

        let settings = Settings::default();
        let mut window = Offscreen::of(files, &settings, Measure::like(1.0, 8.0, 17.0));

        window.is_sized(1100, 800);

        let checked = window.check_with(&[vde_toolkit::Exception {
            kind: vde_toolkit::ExceptionKind::CutOffAtTwiceText,
            words: "1 of 1 selec…",
            reason: "the short form stands there once the person's own text size is that large",
        }]);

        assert!(checked.stops > 3, "{checked}");

        checked.assert_clean();
    }

    #[test]
    fn the_path_keeps_room_for_a_name_however_narrow_the_window_is() {
        const ROOM_FOR_A_NAME: f32 = 60.0;

        let scratch = Scratch::new("narrow");
        let files = Files::showing(std::slice::from_ref(&scratch.0), false);
        let settings = Settings::default();

        let mut window = Offscreen::of(files, &settings, Measure::like(1.0, 8.0, 17.0));

        for width in [480, 560, 640, 720, 800, 1100] {
            window.is_sized(width, 420);

            let before = window.lies_at(words::toolbar_forward()).unwrap();
            let after = window.lies_at(words::command_more()).unwrap();

            assert!(after.x - before.right() >= ROOM_FOR_A_NAME, "{width}");
        }
    }

    #[test]
    fn what_a_file_is_is_never_asked_by_the_thread_that_takes_the_keys() {
        let scratch = Scratch::new("pipe");
        let pipe = scratch.0.join("pipe");

        pipe_at(&pipe);

        answers_in_time(move || {
            let mut files = Files::new(PathBuf::from("/"));

            files.update(
                Message::Do(Deed::TellAbout(vec![pipe])),
                &mut Desk::default(),
            );
        });
    }

    #[test]
    fn the_first_folder_is_read_once_it_is_known_how_folders_are_sorted() {
        let mut files = Files::showing(&[PathBuf::from("/usr/share")], false);
        let mut desk = Desk::default();
        let mut orders = Orders::default();
        let largest_first = Sorting {
            sorted: Sorted::Size,
            is_falling: true,
        };

        orders.keep(Path::new("/usr"), largest_first);

        assert!(files.shown().asked.is_none());

        files.update(Message::Begun(orders), &mut desk);

        assert!(files.shown().asked.is_some());

        heard_until(&mut files, &mut desk, |files| files.shown().asked.is_none());

        assert_eq!(Sorting::of(&files.by_for(Path::new("/usr"))), largest_first);
        assert_eq!(
            files.shown().listing.chosen_paths(),
            [PathBuf::from("/usr/share")]
        );
    }

    #[test]
    fn what_a_typed_path_is_is_asked_by_the_thread_that_reads() {
        let mut files = Files::new(PathBuf::from("/"));
        let mut desk = Desk::default();

        files.update(Message::Typed("/etc/passwd".to_owned()), &mut desk);
        files.update(Message::GoToWhatIsTyped, &mut desk);

        assert_eq!(
            files.shown().asked.as_ref().map(|asked| asked.path.clone()),
            Some(PathBuf::from("/etc/passwd"))
        );

        heard_until(&mut files, &mut desk, |files| files.shown().asked.is_none());

        assert_eq!(files.shown().path(), Path::new("/etc"));
        assert_eq!(
            files.shown().listing.chosen_paths(),
            [PathBuf::from("/etc/passwd")]
        );
    }

    #[test]
    fn what_is_there_already_is_looked_for_off_the_thread_that_takes_the_keys() {
        let scratch = Scratch::new("clash");
        let (from, into) = (scratch.0.join("from"), scratch.0.join("into"));

        for folder in [&from, &into] {
            fs::create_dir(folder).unwrap();
            fs::write(folder.join("a"), "a").unwrap();
        }

        let mut files = Files::new(into);
        let mut desk = Desk::default();

        files.pasted(
            wayland::Files {
                paths: vec![from.join("a")],
                are_cut: false,
            },
            &mut desk,
        );

        assert!(files.doing.clashing.is_none());

        heard_until(&mut files, &mut desk, |files| {
            files.doing.clashing.is_some()
        });
    }

    #[test]
    fn what_is_told_about_is_looked_at_off_the_thread_that_takes_the_keys() {
        let mut files = Files::new(PathBuf::from("/"));
        let mut desk = Desk::default();

        files.update(
            Message::Do(Deed::TellAbout(vec![PathBuf::from("/usr")])),
            &mut desk,
        );

        assert!(files.doing.about.all.is_empty());

        heard_until(&mut files, &mut desk, |files| {
            files.doing.properties.is_some()
        });

        assert_eq!(files.doing.about.all.len(), 1);
    }

    fn read_of(path: PathBuf, files: &Files) -> Arc<Result<Folder, Trouble>> {
        Arc::new(Folder::read(path, &files.mimes).map_err(Trouble::from))
    }

    fn settle(files: &mut Files, desk: &mut Desk<Message>) {
        let asked: Vec<_> = files
            .seen
            .iter()
            .filter_map(|(tab, seen)| Some((*tab, seen.asked.clone()?)))
            .collect();

        for (tab, asked) in asked {
            let read = read_of(asked.found(), files);

            files.update(Message::Read(tab, asked.number, read, None), desk);
        }
    }

    fn after(files: &mut Files, message: Message) -> String {
        let mut desk = Desk::default();

        files.update(message, &mut desk);
        settle(files, &mut desk);
        files.shown().path().display().to_string()
    }

    fn files() -> Files {
        let mut files = Files::new(PathBuf::from("/"));

        after(&mut files, Message::Step(super::Step::Again));
        files
    }

    #[test]
    fn a_folder_that_cannot_be_read_leaves_the_one_shown() {
        let mut files = files();

        assert_eq!(
            after(&mut files, Message::Go(PathBuf::from("/nonexistent"))),
            "/"
        );
        assert_eq!(
            after(&mut files, Message::Go(PathBuf::from("/usr"))),
            "/usr"
        );
        assert_eq!(after(&mut files, Message::Up), "/");
        assert_eq!(
            files.shown().listing.chosen_paths(),
            [PathBuf::from("/usr")]
        );
        assert_eq!(after(&mut files, Message::Step(super::Step::Back)), "/usr");
    }

    #[test]
    fn a_folder_of_a_computer_whose_line_is_lost_offers_to_connect_again() {
        let mut files = files();
        let mut desk = Desk::default();
        let tab = files.tabs.focused().id;

        files.shares.joined = vec![vde_shares::Joined::Computer {
            computer: vde_shares::Computer::read("sftp://box").unwrap(),
            at: PathBuf::from("/usr"),
        }];
        files.update(Message::Go(PathBuf::from("/usr/share")), &mut desk);

        let asked = files.shown().asked.clone().unwrap();
        let lost = Trouble {
            told: "it could not be read".to_owned(),
            why: vde_work::Why::Cut,
            at: None,
        };

        files.update(
            Message::Read(tab, asked.number, std::sync::Arc::new(Err(lost)), None),
            &mut desk,
        );

        let visit = files.shares.visit.as_ref().unwrap();

        assert_eq!(visit.typed, "sftp://box/share");
        assert_eq!(visit.lost, Some(PathBuf::from("/usr")));
        assert_eq!(files.shown().path(), Path::new("/"));
    }

    #[test]
    fn a_folder_read_too_late_is_not_shown() {
        let mut files = files();
        let mut desk = Desk::default();
        let tab = files.tabs.focused().id;

        files.update(Message::Go(PathBuf::from("/usr")), &mut desk);

        let late = files.shown().asked.clone().unwrap();

        files.update(Message::Go(PathBuf::from("/etc")), &mut desk);

        let read = read_of(late.path, &files);

        files.update(Message::Read(tab, late.number, read, None), &mut desk);

        assert_eq!(files.shown().path(), Path::new("/"));

        settle(&mut files, &mut desk);

        assert_eq!(files.shown().path(), Path::new("/etc"));
    }

    #[test]
    fn every_tab_shows_a_folder_of_its_own() {
        let mut files = files();
        let mut desk = Desk::default();
        let first = files.tabs.focused().id;

        assert_eq!(
            after(&mut files, Message::GoInATab(PathBuf::from("/usr"))),
            "/usr"
        );
        assert_eq!(files.tabs.focused().title(), "usr");

        files.tab_asked(TabAsked::Focus(first), &mut desk);

        assert_eq!(files.shown().path(), Path::new("/"));

        files.tab_asked(TabAsked::Close(first), &mut desk);

        assert_eq!(files.shown().path(), Path::new("/usr"));
        assert_eq!(files.seen.len(), 1);
    }

    #[test]
    fn a_folder_opens_where_it_is_and_a_typed_path_goes_there() {
        let mut files = files();

        after(&mut files, Message::Seek("var".to_owned()));

        assert_eq!(files.shown().listing.order.len(), 1);
        assert_eq!(after(&mut files, Message::Picked(Pick::Open(0))), "/var");

        after(&mut files, Message::TypeAPath);
        after(&mut files, Message::Typed("../etc/passwd".to_owned()));

        assert_eq!(after(&mut files, Message::GoToWhatIsTyped), "/etc");
        assert_eq!(files.shown().listing.chosen.count(), 1);
    }

    #[test]
    fn a_folder_sorted_on_its_own_keeps_its_order_and_leaves_the_others_alone() {
        let mut files = files();
        let size = vde_toolkit::config::Sorted::Size;
        let kind = vde_toolkit::config::Sorted::Kind;

        after(&mut files, Message::Go(PathBuf::from("/usr")));
        after(&mut files, Message::Arrange(Arranging::OnItsOwn(true)));
        after(&mut files, Message::Arrange(Arranging::By(size)));

        assert_eq!(files.by_for(&PathBuf::from("/usr")).sorted, size);
        assert_eq!(files.by.sorted, vde_toolkit::config::Sorted::Name);

        after(&mut files, Message::Go(PathBuf::from("/etc")));
        after(&mut files, Message::Arrange(Arranging::By(kind)));

        assert_eq!(files.by_for(&PathBuf::from("/usr")).sorted, size);
        assert_eq!(files.by_for(&PathBuf::from("/etc")).sorted, kind);

        after(&mut files, Message::Go(PathBuf::from("/usr")));
        after(&mut files, Message::Arrange(Arranging::OnItsOwn(false)));

        assert_eq!(files.by_for(&PathBuf::from("/usr")).sorted, kind);
    }

    #[test]
    fn zooming_changes_the_size_of_what_is_shown_and_the_usual_one_puts_it_back() {
        let mut files = files();
        let zoom = |zoom| Message::Arrange(Arranging::Zoom(zoom));

        after(&mut files, zoom(Zoom::By(2)));

        assert_eq!(files.by.icon(), 128);

        after(&mut files, Message::Arrange(Arranging::As(Arranged::List)));
        after(&mut files, zoom(Zoom::By(-1)));

        assert_eq!((files.by.icon(), files.by.icon_in_a_row()), (128, 16));

        after(&mut files, zoom(Zoom::Usual));

        assert_eq!(files.by.icon_in_a_row(), 20);
    }

    #[test]
    fn the_sidebar_and_the_columns_are_remembered_as_they_were_chosen() {
        let mut files = files();

        let mut arrange = |arranging| {
            after(&mut files, Message::Arrange(arranging));
            files.by.clone()
        };

        assert_eq!(arrange(Arranging::Sidebar(Some(300.4))).sidebar, Some(300));
        assert_eq!(arrange(Arranging::Sidebar(None)).sidebar, None);
        assert_eq!(
            arrange(Arranging::Column(Detail::Owner, true)).columns,
            [Detail::Size, Detail::Kind, Detail::Changed, Detail::Owner]
        );
        assert_eq!(
            arrange(Arranging::Column(Detail::Kind, false)).columns,
            [Detail::Size, Detail::Changed, Detail::Owner]
        );
        assert_eq!(
            arrange(Arranging::ColumnWide(Detail::Size, Some(140.0))).column_widths,
            [(Detail::Size, 140)].into()
        );
        assert!(
            arrange(Arranging::ColumnWide(Detail::Size, None))
                .column_widths
                .is_empty()
        );
    }

    #[test]
    fn a_second_press_on_a_head_turns_the_order_around() {
        let mut files = files();
        let by = Arranging::By(vde_toolkit::config::Sorted::Size);

        after(&mut files, Message::Arrange(by.clone()));

        assert!(!files.by.is_falling);

        after(&mut files, Message::Arrange(by.clone()));

        assert!(files.by.is_falling);
    }

    #[test]
    fn the_window_is_called_as_the_tab_in_front_is() {
        let mut files = files();

        after(&mut files, Message::Go(PathBuf::from("/etc")));

        assert_eq!(files.title(), "etc");
        assert_eq!(files.title(), files.tabs.focused().title());
    }

    #[test]
    fn a_place_or_a_search_beside_the_settings_shows_the_folder_and_keeps_their_tab() {
        let scratch = Scratch::new("settings-beside");
        let mut window = Offscreen::of(
            Files::new(scratch.0.clone()),
            &Settings::default(),
            Measure::like(1.0, 8.0, 17.0),
        );

        for asks in [
            Message::Go(PathBuf::from("/usr")),
            Message::Seek("notes".to_owned()),
        ] {
            window.says(Message::Own(OwnAsked::Open));

            assert!(window.app().own.is_in_front());

            window.says(asks);

            assert_eq!(window.app().own.tab(), SettingsTab::Behind);
        }

        let began = Instant::now();

        while window.app().shown().path() != Path::new("/usr") {
            assert!(began.elapsed() < PATIENCE);

            thread::sleep(Duration::from_millis(5));
            window.hears_what_is_posted();
        }
    }

    #[test]
    fn the_settings_keep_a_readable_width_and_their_name_begins_where_the_rows_do() {
        const READABLE: f32 = 840.0;

        let scratch = Scratch::new("settings-wide");

        for wide in [760, 1400, 2560] {
            let mut window = Offscreen::of(
                Files::new(scratch.0.clone()),
                &Settings::default(),
                Measure::like(1.0, 8.0, 17.0),
            );

            window.is_sized(wide, 700);
            window.says(Message::Own(OwnAsked::Open));

            let shapes = window.shapes();
            let begins = |words: &str, is_large: bool| {
                shapes
                    .iter()
                    .find_map(|shape| match shape {
                        Shape::Text { x, text, size, .. }
                            if *text == words && (*size == Size::Large) == is_large =>
                        {
                            Some(*x)
                        }

                        _ => None,
                    })
                    .unwrap()
            };
            let widest = shapes
                .iter()
                .filter_map(|shape| match shape {
                    Shape::Moving(Moving::Growing { rect, .. }) => Some(rect.width),
                    _ => None,
                })
                .fold(0.0, f32::max);

            assert!(widest > 300.0 && widest <= READABLE, "{wide}: {widest}");
            assert_eq!(
                begins(common::settings(), true),
                begins(words::settings_group_files(), false),
                "{wide}"
            );
        }
    }

    #[test]
    fn the_list_view_of_files_is_told_as_a_table_with_headers_rows_and_cells() {
        let folder = env::temp_dir().join(format!("vde-files-table-heard-{}", process::id()));

        let _ = fs::remove_dir_all(&folder);

        fs::create_dir_all(&folder).unwrap();

        for i in 0..40 {
            fs::write(folder.join(format!("note-{i:02}.txt")), format!("line {i}")).unwrap();
        }

        let mut app = Files::new(folder.clone());

        app.by.arranged = vde_toolkit::config::Arranged::List;

        let mut window = Offscreen::of(app, &Settings::default(), Measure::like(1.0, 8.0, 17.0));

        window.is_sized(900, 400);

        let began = std::time::Instant::now();

        while window
            .app()
            .seen
            .values()
            .all(|seen| seen.listing.order.len() < 40)
        {
            assert!(began.elapsed() < Duration::from_secs(5));

            window.hears_what_is_posted();
            std::thread::sleep(Duration::from_millis(10));
        }

        let root = window.heard();
        let mut nodes = Vec::new();

        root.each(&mut |node| nodes.push(node.clone()));

        let table = nodes
            .iter()
            .find(|node| node.table.is_some())
            .expect("Files list view has a node with TableInfo");
        let info = table.table.as_ref().expect("Table carries TableInfo");

        assert_eq!(info.rows, 40);
        assert!(info.columns >= 2, "expected at least 2 columns: {info:?}");
        assert!(!info.headers.is_empty());
        assert!(nodes.iter().any(|node| {
            matches!(
                node.role,
                vde_toolkit::aloud::Role::TableRow | vde_toolkit::aloud::Role::TreeItem
            )
        }));
        assert!(
            nodes
                .iter()
                .any(|node| node.role == vde_toolkit::aloud::Role::TableCell && node.cell.is_some())
        );

        let sheet = info.sheet.as_ref().expect("Files table provides FileCells");

        assert_eq!(sheet.cell_name(39, 0).as_deref(), Some("note-39.txt"));

        let _ = fs::remove_dir_all(&folder);
    }
}
