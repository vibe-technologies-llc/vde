mod adding;
mod choosing;
pub(crate) mod commands;
mod limiting;
mod listing;
mod opened;
mod ordering;
mod providing;
mod signing;

use std::{
    collections::HashSet,
    path::PathBuf,
    rc::Rc,
    sync::{Arc, LazyLock},
    thread,
    time::Instant,
};

use vde_core::{Picture, Secret, Size};
use vde_dates::Dates;
use vde_document::Action;
use vde_programs::{DrawnIcons, Dress, FOLDER, Kinds, Mimes, WantedIcon, own_icons};
use vde_services::{Asked as AskedOfServices, Services};
use vde_toolkit::{
    About, App, Chosen, Command, Desk, Dialog, Element, Heeded, Input, Leaf, OwnAsked, OwnSettings,
    Pick, SettingsTab, Shuffle, Steer, Stroke, TabAsked, Towards, TypedAhead,
    config::Settings,
    sheet::Change as SheetChange,
    soft_graph::Kept,
    theme::Appearance,
    wayland::Files,
    widgets::{Measure, Question, Rect},
};
use vde_words::common;
use vde_work::{Space, name_of};

pub use self::{
    adding::{Adding, Looked, LookedUp},
    limiting::Limiting,
    listing::{Counts, Place},
    opened::{Room, Stretch},
    ordering::{Column, Detail, DetailsSorted, Group, Row, Sorted, Totals},
    providing::{KnownProvider, With},
    signing::{Of, Signing},
};
use crate::{
    behind::Behind,
    fetches::{
        DAYS, Details, Download, Event, HOURS, Hour, Limits, Number, Pace, Told, Week, Wish,
        is_a_list_of_files, links_in,
    },
    kinds::Sort,
    opening,
    prefs::Prefs,
    providers::trade,
    tree::Tree,
    view, words,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Part {
    #[default]
    Files,
    Peers,
    Overview,
}

#[derive(Clone, Debug)]
pub enum Message {
    Heard(Event),
    AskedAgain(String, Option<String>),
    IconDrawn(WantedIcon, Option<Picture>),
    KindsKnown,
    Goes(Place),
    SearchTyped(String),
    Search,
    StepBack,
    Folds(Group),
    Sorts(Column),
    SortsDetails(Detail),
    LooksBack(Stretch),
    RoomIs(Space),
    Picked(Pick),
    Carried(Number, Shuffle),
    Adds,
    Pastes,
    Brings(Vec<String>),
    BringsFiles(Vec<PathBuf>),
    LinkTyped(String),
    LinksWritten(Action),
    Ticks(usize),
    TicksAll,
    PicksToAdd(Pick),
    PicksAFile(Pick),
    AddsNow,
    ChoosesWhereTo,
    SavesTo(PathBuf),
    ChoosesWhereFor(usize),
    SavesOneTo(usize, PathBuf),
    PutsAway,
    Unfolds(PathBuf),
    TicksAFile(usize),
    PausesOrGoesOn,
    Pauses,
    GoesOn,
    PausesAll,
    GoesOnAll,
    Retries(Number),
    ToTheTop,
    Moves(isize),
    CopiesTheLink,
    Shows,
    Opens,
    TellsDetails,
    Turns(Part),
    PointsAt(Option<usize>),
    Removes,
    RemovesNow(Vec<Number>),
    BinsTheFiles,
    SignsIn,
    SignsInTo(Number),
    AllowsWithoutEncryption(Number),
    SignsInBy(Option<String>),
    UserTyped(String),
    PasswordTyped(Secret),
    TogglesPassword,
    TogglesRemember,
    SignsInNow,
    Limits(Limited),
    AsksForALimit,
    OffersLimits,
    LimitsTo(u32),
    LimitsDownload(u32),
    LimitsUpload(u32),
    RemovesTheLimits,
    Brush(Hour),
    Paints(Stroke),
    Steers(Steer),
    TogglesNotices,
    TogglesBeginning,
    ChoosesTheUsualFolder,
    UsualFolder(PathBuf),
    ChoosesTheFolderOf(Sort),
    FolderOf(Sort, PathBuf),
    UsualFolderFor(Sort),
    TogglesStayingAwake,
    TogglesOtherPrograms,
    PortTyped(String),
    UsesThePort,
    CopiesTheSecret,
    MakesANewSecret,
    LimitsAre(Limits),
    KeepsGoing,
    StopsAndCloses,
    CloseTheTab,
    Own(OwnAsked),
    Sheet(SheetChange),
    Providers(AskedOfServices),
    DownloadsWith(With),
    UsualProvider(Option<String>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Limited {
    Down(u32),
    Up(u32),
    AtOnce(u32),
    ByServer(u32),
    Schedule,
}

#[derive(Clone, Debug, Default)]
pub struct Brushing {
    pub with: Hour,
    pub stands_at: (usize, usize),
    began: Option<((usize, usize), Week)>,
}

#[derive(Clone, Default)]
pub struct Graphs {
    pub small: Kept,
    pub of_one: Kept,
    pub of_all: Kept,
}

pub struct FetchApp {
    pub behind: Arc<Behind>,
    pub told: Told,
    pub place: Place,
    pub shown: Rc<Vec<Row>>,
    pub sorted: Option<Sorted>,
    pub totals: Totals,
    pub details_sorted: DetailsSorted,
    pub folded: HashSet<Group>,
    pub chosen: Chosen,
    pub counts: Counts,
    pub search: String,
    pub is_searching: bool,
    pub opened: Option<Number>,
    pub pointed: Option<usize>,
    pub details: Option<Details>,
    pub tree: Rc<Tree>,
    pub unfolded: HashSet<PathBuf>,
    pub files_picked: Chosen,
    pub part: Part,
    pub stretch: Stretch,
    pub past: Rc<[Pace]>,
    pub room: Room,
    pub graphs: Graphs,
    pub adding: Option<Adding>,
    pub signing: Option<Signing>,
    pub limiting: Option<Limiting>,
    pub prefs: Prefs,
    pub brushing: Brushing,
    pub own: OwnSettings,
    pub services: Option<Services>,
    pub providers: Vec<KnownProvider>,
    pub port_typed: Option<String>,
    pub icons: Rc<DrawnIcons>,
    pub kinds: Arc<Kinds>,
    pub dates: Dates,
    pub app_icon: Option<Picture>,
    pub size: (f32, f32),
    held: Vec<usize>,
    past_until: Instant,
    carried: Option<(Number, usize)>,
    links: Vec<String>,
    typed: TypedAhead,
    awaits_what_is_pasted: bool,
    window: u64,
    dress: Dress,
}

impl From<OwnAsked> for Message {
    fn from(asked: OwnAsked) -> Self {
        Self::Own(asked)
    }
}

impl From<AskedOfServices> for Message {
    fn from(asked: AskedOfServices) -> Self {
        Self::Providers(asked)
    }
}

impl From<SheetChange> for Message {
    fn from(change: SheetChange) -> Self {
        Self::Sheet(change)
    }
}

impl FetchApp {
    pub fn new(behind: Arc<Behind>, prefs: Prefs, links: Vec<String>) -> Self {
        let services = behind.places().map(|places| Services::of(trade(places)));

        Self {
            behind,
            services,
            providers: Vec::new(),
            told: Told::default(),
            place: Place::All,
            shown: Rc::default(),
            sorted: None,
            totals: Totals::default(),
            details_sorted: DetailsSorted::default(),
            folded: HashSet::new(),
            chosen: Chosen::default(),
            counts: Counts::default(),
            search: String::new(),
            is_searching: false,
            opened: None,
            pointed: None,
            details: None,
            tree: Rc::default(),
            unfolded: HashSet::new(),
            files_picked: Chosen::default(),
            part: Part::default(),
            stretch: Stretch::default(),
            past: Rc::from([]),
            room: Room::default(),
            graphs: Graphs::default(),
            adding: None,
            signing: None,
            limiting: None,
            prefs,
            brushing: Brushing {
                with: Hour::Limited,
                ..Brushing::default()
            },
            own: OwnSettings::new(),
            port_typed: None,
            icons: Rc::default(),
            kinds: Arc::new(LazyLock::new(Mimes::load)),
            dates: Dates::default(),
            app_icon: own_icons::drawn(own_icons::FETCH, 32, None),
            size: (0.0, 0.0),
            held: Vec::new(),
            past_until: Instant::now(),
            carried: None,
            links,
            typed: TypedAhead::default(),
            awaits_what_is_pasted: false,
            window: 0,
            dress: Dress::default(),
        }
    }

    pub fn icon_at(&self, name: &str, side: u32) -> Option<Picture> {
        self.icons.of(WantedIcon::at(name, side))
    }

    pub fn kind_of(&self, name: &str, has_files: bool) -> String {
        kind_of(&self.kinds, name, has_files)
    }

    pub fn is_narrow(&self) -> bool {
        const NARROW_BELOW: f32 = 720.0;

        self.size.0 > 0.0 && self.size.0 < NARROW_BELOW * self.grown()
    }

    pub fn grown(&self) -> f32 {
        self.own.share_of_the_text().max(1.0) as f32
    }

    fn hears_of(&mut self, event: Event, desk: &mut Desk<Message>) {
        match event {
            Event::Told(told) => {
                self.is_told(told);
                self.looks_at_the_speed();
                self.looks_at_the_room(desk);
            }

            Event::Details(details) => {
                if self.opened == Some(details.number) {
                    self.learns(details);
                }
            }

            Event::Found(link, found) => self.link_was_looked_up(&link, found),
            Event::AreSeveral(link, links) => self.link_is_several(&link, links),
            Event::Finished(download) => desk.announce(words::was_downloaded(&download.name)),
            Event::Failed(download) => desk.announce(words::was_not_downloaded(&download.name)),

            Event::FolderNotMade { folder, instead } => {
                desk.say(words::folder_not_made(folder.display(), name_of(&instead)))
            }
        }
    }

    fn learns(&mut self, details: Details) {
        let is_of_the_same_files = self.details.as_ref().is_some_and(|known| {
            known.number == details.number && known.files.len() == details.files.len()
        });

        if !is_of_the_same_files {
            self.tree = Rc::new(Tree::of(&details.files));
            self.unfolded = self.tree.folders_at_the_top();
            self.files_picked = Chosen::default();
        }

        if self
            .pointed
            .is_some_and(|server| server >= details.servers.len())
        {
            self.pointed = None;
        }

        self.details = Some(details);
    }

    fn is_told(&mut self, told: Told) {
        self.takes_the_list(told);

        if let Some((number, to)) = self.carried {
            self.moves_at_once(number, to);
        }
    }

    fn limits(&mut self, change: impl FnOnce(&mut Limits)) {
        change(&mut self.prefs.limits);
        self.behind.knows(&self.prefs);
        self.behind.wishes(Wish::Limit(self.prefs.limits.clone()));
        self.prefs.save_in_background();
    }

    fn prefers(&mut self, change: impl FnOnce(&mut Prefs)) {
        change(&mut self.prefs);
        self.behind.notifies(self.prefs.notifies);
        self.behind.stays_awake(self.prefs.stays_awake);
        self.behind.knows(&self.prefs);
        self.prefs.save_in_background();
    }

    fn uses_the_port(&mut self) {
        let Some(port) = self
            .port_typed
            .take()
            .and_then(|typed| typed.trim().parse::<u16>().ok())
            .filter(|port| *port > 0)
        else {
            return;
        };

        self.prefers(|prefs| prefs.other_programs.port = port);
        self.behind.serves();
    }

    pub(crate) fn day_of_row(&self, row: usize) -> usize {
        (self.dates.begins_on().to_monday_zero_offset() as usize + row) % DAYS
    }

    fn paints(&mut self, stroke: Stroke) {
        let hour_at = |across: f32, down: f32| {
            let place = |share: f32, count: usize| ((share * count as f32) as usize).min(count - 1);

            (place(down, DAYS), place(across, HOURS))
        };

        let at = match stroke {
            Stroke::Begins { across, down } => {
                let at = hour_at(across, down);

                self.brushing.began = Some((at, self.prefs.limits.week.clone()));
                at
            }

            Stroke::Goes { across, down } => hour_at(across, down),

            Stroke::Ends => {
                if self.brushing.began.take().is_some() {
                    self.limits(|_| {});
                }

                return;
            }

            Stroke::Over { .. } => return,
        };

        if let Some((from, before)) = &self.brushing.began {
            let mut week = before.clone();
            let rows = from.0.min(at.0)..=from.0.max(at.0);
            let hours = (from.1, at.1);

            for row in rows {
                let day = self.day_of_row(row);

                week.paints(((day, hours.0), (day, hours.1)), self.brushing.with);
            }

            self.prefs.limits.week = week;
            self.brushing.stands_at = at;
        }
    }

    fn steers(&mut self, steer: Steer) {
        let (day, hour) = self.brushing.stands_at;

        match steer {
            Steer::Moves(towards) | Steer::Sizes(towards) => {
                self.brushing.stands_at = match towards {
                    Towards::Left => (day, hour.saturating_sub(1)),
                    Towards::Right => (day, (hour + 1).min(HOURS - 1)),
                    Towards::Up => (day.saturating_sub(1), hour),
                    Towards::Down => ((day + 1).min(DAYS - 1), hour),
                };
            }

            Steer::Takes => {
                let day = self.day_of_row(day);
                let with = self.brushing.with;

                self.limits(|limits| limits.week.paints(((day, hour), (day, hour)), with));
            }

            Steer::Back => {}
        }
    }

    fn steps_back(&mut self) {
        if self.opened.is_some() {
            self.closes_the_details();
        } else if !self.search.is_empty() || self.is_searching {
            self.search.clear();
            self.is_searching = false;
            self.lists_anew();
        } else {
            self.chosen = Chosen::default();
        }
    }

    fn removes(&mut self, desk: &mut Desk<Message>) {
        let chosen = self.chosen_downloads();
        let numbers: Vec<Number> = chosen.iter().map(|download| download.number).collect();
        let unfinished: Vec<&Arc<Download>> = chosen
            .iter()
            .filter(|download| !download.stand.is_finished() && download.done > 0)
            .collect();

        match unfinished.as_slice() {
            [] if numbers.is_empty() => {}
            [] => self.removes_now(numbers),

            [first, others @ ..] => {
                let asked = if others.is_empty() {
                    words::remove_one(&first.name)
                } else {
                    words::remove_several(unfinished.len() as u64)
                };

                desk.ask(
                    Question::new(
                        asked,
                        words::remove_about().to_owned(),
                        words::remove(),
                        Message::RemovesNow(numbers),
                    )
                    .or(common::cancel())
                    .unless_sure(),
                );
            }
        }
    }

    fn removes_now(&self, numbers: Vec<Number>) {
        self.behind.wishes(Wish::Remove {
            numbers,
            with_what_is_there: false,
        });
    }

    fn bins_the_files(&self) {
        let chosen = self.chosen_downloads();
        let numbers = chosen.iter().map(|download| download.number).collect();
        let behind = Arc::clone(&self.behind);

        let paths: Vec<PathBuf> = chosen
            .iter()
            .filter(|download| download.stand.is_finished())
            .map(|download| download.path())
            .collect();

        thread::spawn(move || {
            let bin = vde_work::Bin::of_the_person();

            for path in paths {
                match bin.take(&path) {
                    Ok(binned) => bin.keep_in_mind(&binned),
                    Err(error) => eprintln!("vde-fetch: {} stays: {error}", path.display()),
                }
            }

            behind.wishes(Wish::Remove {
                numbers,
                with_what_is_there: false,
            });
        });
    }

    fn changes_the_limits(&mut self, limited: Limited) {
        self.limits(|limits| match limited {
            Limited::Down(down) => limits.down = down,
            Limited::Up(up) => limits.up = up,
            Limited::AtOnce(at_once) => limits.at_once = at_once,
            Limited::ByServer(by_server) => limits.by_server = by_server,
            Limited::Schedule => limits.has_schedule = !limits.has_schedule,
        });
    }

    fn moves_by(&self, by: isize) {
        if self.sorted.is_none()
            && let Some(download) = self.only_chosen()
            && let Some(at) = self.chosen.items().next()
            && let Some(place) = at.checked_add_signed(by)
            && let Some(to) = self.is_carried_to(download.number, place)
            && self
                .told
                .downloads
                .get(to)
                .is_some_and(|other| other.number != download.number)
        {
            self.behind.wishes(Wish::Move(download.number, to));
        }
    }
}

pub fn kind_of(kinds: &Arc<Kinds>, name: &str, has_files: bool) -> String {
    const UNKNOWN: &str = "application/octet-stream";

    if has_files {
        return FOLDER.to_owned();
    }

    LazyLock::get(kinds)
        .and_then(|kinds| kinds.of_a_name(name))
        .unwrap_or(UNKNOWN)
        .to_owned()
}

impl Drop for FetchApp {
    fn drop(&mut self) {
        self.behind.window_closes(self.window);
    }
}

impl App for FetchApp {
    type Message = Message;

    fn title(&self) -> String {
        words::app_name().to_owned()
    }

    fn icon(&self) -> Option<Picture> {
        self.app_icon.clone()
    }

    fn page(&self) -> String {
        if self.own.is_in_front() {
            return "settings".to_owned();
        }

        match self.opened {
            Some(number) => format!("{} {number}", self.place.key()),
            None => self.place.key(),
        }
    }

    fn about(&self) -> Option<About> {
        Some(About {
            name: words::app_name(),
            sentence: words::app_about(),
            picture: own_icons::drawn(own_icons::FETCH, 64, None),
        })
    }

    fn settings_tab(&self) -> SettingsTab {
        self.own.tab()
    }

    fn opens_its_settings(&self) -> Option<Message> {
        (!self.own.is_in_front()).then_some(Message::Own(OwnAsked::Open))
    }

    fn tab_asked(&mut self, asked: TabAsked, desk: &mut Desk<Message>) {
        self.own.tab_asked(asked, desk);
    }

    fn leaf(&self, name: &str) -> Option<Leaf<Message>> {
        self.own.leaf(name)
    }

    fn leaf_turned(&mut self, _name: &'static str, is_open: bool, _desk: &mut Desk<Message>) {
        if !is_open {
            self.own.leaf_turned();
        }
    }

    fn commands(&self) -> Vec<Command<Message>> {
        self.all_commands()
    }

    fn begin(&mut self, desk: &mut Desk<Message>) {
        let (drawn, known) = (desk.post(), desk.post());

        self.icons = Rc::new(DrawnIcons::drawn_by(&self.kinds, move |wanted, picture| {
            drawn.send(Message::IconDrawn(wanted, picture))
        }));
        self.icons.dress(self.dress.clone());

        let kinds = Arc::clone(&self.kinds);

        thread::spawn(move || {
            LazyLock::force(&kinds);
            known.send(Message::KindsKnown)
        });

        let (window, told) = self.behind.window_opens(desk.post(), desk.door().cloned());

        self.window = window;
        self.behind.notifies(self.prefs.notifies);
        self.behind.stays_awake(self.prefs.stays_awake);
        self.behind.knows(&self.prefs);
        self.takes_the_list(told);
        self.looks_at_the_room(desk);

        if let Some(services) = &self.services {
            services.reads(&desk.post());
        }

        let links = std::mem::take(&mut self.links);

        self.brings(links);
    }

    fn settled(&mut self, settings: &Settings, _desk: &mut Desk<Message>) {
        self.dress = Dress {
            theme: settings.icons.theme.clone(),
            folders: settings.folders(),
            is_on_dark: settings.appearance == Appearance::Dark,
            accent: Some(settings.accent_on_dark()),
        };
        self.icons.dress(self.dress.clone());
        self.dates =
            Dates::of_the_person(settings.time.hours).beginning_on(settings.time.week_begins);
        self.app_icon = own_icons::drawn(own_icons::FETCH, 32, Some(settings.theme().accent));
        self.own.settled(settings);
    }

    fn size(&self) -> Size {
        Size {
            width: 1000,
            height: 660,
        }
    }

    fn least_size(&self) -> Size {
        Size {
            width: 400,
            height: 320,
        }
    }

    fn catches_up(&mut self) -> bool {
        let is_due = self
            .speed_goes_on_at()
            .is_some_and(|at| at <= Instant::now());

        if is_due {
            self.looks_at_the_speed();
        }

        is_due
    }

    fn catches_up_at(&self) -> Option<Instant> {
        self.speed_goes_on_at()
    }

    fn is_fitted(&mut self, width: f32, height: f32) -> bool {
        let has_changed = self.size != (width, height);

        self.size = (width, height);
        has_changed
    }

    fn keys_came(&mut self, _desk: &mut Desk<Message>) {
        self.behind.is_looked_at(true);
    }

    fn keys_left(&mut self, _desk: &mut Desk<Message>) {
        self.behind.is_looked_at(false);
    }

    fn hears(
        &mut self,
        input: Input<'_>,
        _whole: Rect,
        _measure: &Measure,
        desk: &mut Desk<Message>,
    ) -> Heeded {
        let Input::Text(text) = input else {
            return Heeded::Not;
        };

        if !std::mem::take(&mut self.awaits_what_is_pasted) {
            return Heeded::Not;
        }

        let links = links_in(text);

        if links.is_empty() {
            desk.say(words::no_link_pasted());
        }

        self.brings(links);
        Heeded::Anew
    }

    fn pasted(&mut self, files: Files, desk: &mut Desk<Message>) {
        self.update(Message::BringsFiles(files.paths), desk);
    }

    fn asked_to_close(&mut self, desk: &mut Desk<Message>) {
        if self.told.goes_on() {
            desk.ask(
                Question::new(
                    words::close_title().to_owned(),
                    words::close_about().to_owned(),
                    words::keep_going(),
                    Message::KeepsGoing,
                )
                .or_else(words::stop_and_close(), Message::StopsAndCloses)
                .or(common::cancel()),
            );
        } else {
            desk.close();
        }
    }

    fn dialog(&self) -> Option<Dialog<Message>> {
        view::dialog(self)
    }

    fn view(&self) -> Element<Message> {
        if self.own.is_in_front() {
            return view::settings(self);
        }

        view::window(self)
    }

    fn update(&mut self, message: Message, desk: &mut Desk<Message>) {
        match message {
            Message::Heard(event) => self.hears_of(event, desk),

            Message::AskedAgain(said, token) => {
                desk.come_forward(token.unwrap_or_default());
                self.brings(links_in(&said));
            }

            Message::IconDrawn(wanted, picture) => self.icons.learn(wanted, picture),
            Message::KindsKnown => {}
            Message::Goes(place) => self.goes_to(place),

            Message::SearchTyped(search) => {
                self.search = search;

                if self.place == Place::Speed {
                    self.goes_to(Place::All);
                }

                self.closes_the_details();
                self.lists_anew();
            }

            Message::Search => {
                self.is_searching = true;
                desk.give_the_keys_to_a_field(view::SEARCH);
            }

            Message::StepBack => self.steps_back(),
            Message::Folds(group) => self.folds(group),
            Message::Sorts(by) => self.sorts(by),
            Message::SortsDetails(by) => self.details_sorted = self.details_sorted.after(by),

            Message::LooksBack(stretch) => {
                self.stretch = stretch;
                self.looks_at_the_speed();
            }

            Message::RoomIs(space) => self.room.space = Some(space),
            Message::Picked(pick) => self.is_picked(&pick),

            Message::Carried(number, Shuffle::To(place)) => {
                if let Some(to) = self.is_carried_to(number, place) {
                    self.carried = Some((number, to));
                    self.moves_at_once(number, to);
                }
            }

            Message::Carried(number, Shuffle::Away | Shuffle::LetGo) => {
                if let Some((_, to)) = self.carried.take() {
                    self.behind.wishes(Wish::Move(number, to));
                }
            }

            Message::Adds => self.adding = Some(Adding::new()),

            Message::Pastes => {
                self.awaits_what_is_pasted = true;
                desk.paste();
            }

            Message::Brings(links) => self.brings(links),

            Message::BringsFiles(paths) => {
                let links: Vec<String> = paths
                    .iter()
                    .filter(|path| is_a_list_of_files(path))
                    .map(|path| path.display().to_string())
                    .collect();

                if links.is_empty() {
                    desk.say(words::only_lists_of_files());
                }

                self.brings(links);
            }

            Message::LinkTyped(text) => self.link_typed(text),
            Message::LinksWritten(action) => self.links_written(action),
            Message::Ticks(at) => self.ticks(at),
            Message::TicksAll => self.ticks_all(),
            Message::PicksToAdd(pick) => self.picks_to_add(&pick),
            Message::PicksAFile(pick) => self.picks_a_file(&pick),
            Message::AddsNow => self.adds_now(),

            Message::ChoosesWhereTo => {
                let folder = self.shown_folder();

                self.chooses_a_folder(folder, Message::SavesTo, desk);
            }

            Message::SavesTo(folder) => {
                if let Some(adding) = &mut self.adding {
                    adding.chosen = Some(folder);
                }
            }

            Message::ChoosesWhereFor(at) => {
                let folder = self.shown_folder_of(at);

                self.chooses_a_folder(folder, move |chosen| Message::SavesOneTo(at, chosen), desk);
            }

            Message::SavesOneTo(at, folder) => self.saves_one_to(at, folder),
            Message::PutsAway => self.puts_away(),

            Message::Unfolds(path) => self.unfolds(path),

            Message::TicksAFile(at) => self.ticks_a_file(at),

            Message::PausesOrGoesOn => {
                if self.goes_on_next() {
                    self.goes_on();
                } else {
                    self.pauses();
                }
            }

            Message::Pauses => self.pauses(),
            Message::GoesOn => self.goes_on(),
            Message::PausesAll => self.pauses_these(&self.told.downloads),
            Message::GoesOnAll => self.goes_on_with_these(&self.told.downloads),
            Message::Retries(number) => self.behind.wishes(Wish::GoOn(vec![number])),
            Message::ToTheTop => self.to_the_top(),
            Message::Moves(by) => self.moves_by(by),

            Message::CopiesTheLink => {
                let links: Vec<String> = self
                    .chosen_downloads()
                    .iter()
                    .filter_map(|download| self.behind.link_of(download.number))
                    .collect();

                desk.copy(links.join("\n"));
                desk.say(words::link_copied());
            }

            Message::Shows => {
                if let Some(download) = self.chosen_downloads().first() {
                    opening::shows(download.path(), None);
                }
            }

            Message::Opens => {
                for download in self.chosen_downloads() {
                    if download.stand.is_finished() {
                        opening::opens(download.path(), None);
                    }
                }
            }

            Message::TellsDetails => self.opens_the_details(),
            Message::Turns(part) => self.part = part,
            Message::PointsAt(server) => self.pointed = server,
            Message::Removes => self.removes(desk),
            Message::RemovesNow(numbers) => self.removes_now(numbers),
            Message::BinsTheFiles => self.bins_the_files(),

            Message::SignsIn => self.asks_to_sign_in(),

            Message::SignsInTo(number) => {
                self.chooses_only(number);
                self.asks_to_sign_in();
            }

            Message::AllowsWithoutEncryption(number) => {
                self.behind.wishes(Wish::AllowWithoutEncryption(number));
            }

            Message::SignsInBy(browser) => self.signs_in_by(browser),
            Message::UserTyped(user) => self.user_typed(user),
            Message::PasswordTyped(password) => self.password_typed(password),
            Message::TogglesPassword => self.toggles_the_password(),
            Message::TogglesRemember => self.toggles_remember(),
            Message::SignsInNow => self.signs_in_now(),

            Message::Limits(limited) => self.changes_the_limits(limited),
            Message::Brush(with) => self.brushing.with = with,
            Message::Paints(stroke) => self.paints(stroke),
            Message::Steers(steer) => self.steers(steer),

            Message::TogglesNotices => self.prefers(|prefs| prefs.notifies = !prefs.notifies),

            Message::TogglesBeginning => {
                self.prefers(|prefs| prefs.begins_at_once = !prefs.begins_at_once);
            }

            Message::ChoosesTheUsualFolder => {
                self.chooses_a_folder(self.prefs.folder(), Message::UsualFolder, desk);
            }

            Message::UsualFolder(folder) => {
                self.prefers(|prefs| prefs.folder = Some(folder));
                self.looks_at_the_room(desk);
            }

            Message::ChoosesTheFolderOf(sort) => {
                let folder = self
                    .prefs
                    .folders
                    .get(&sort)
                    .cloned()
                    .unwrap_or_else(|| self.prefs.folder());

                self.chooses_a_folder(folder, move |chosen| Message::FolderOf(sort, chosen), desk);
            }

            Message::FolderOf(sort, folder) => {
                self.prefers(|prefs| {
                    prefs.folders.insert(sort, folder);
                });
            }

            Message::UsualFolderFor(sort) => {
                self.prefers(|prefs| {
                    prefs.folders.remove(&sort);
                });
            }

            Message::TogglesStayingAwake => {
                self.prefers(|prefs| prefs.stays_awake = !prefs.stays_awake);
            }

            Message::TogglesOtherPrograms => {
                self.port_typed = None;
                self.prefers(|prefs| {
                    prefs.other_programs.may_add = !prefs.other_programs.may_add;
                });
                self.behind.serves();
            }

            Message::PortTyped(typed) => self.port_typed = Some(typed),
            Message::UsesThePort => self.uses_the_port(),

            Message::CopiesTheSecret => {
                if let Some(secret) = self.behind.secret() {
                    desk.copy(secret.reveal());
                    desk.say(words::secret_copied());
                }
            }

            Message::MakesANewSecret => {
                self.behind.makes_a_new_secret();
                desk.say(words::new_secret_made());
            }

            Message::LimitsAre(limits) => self.prefs.limits = limits,
            Message::AsksForALimit => self.asks_for_a_limit(),
            Message::OffersLimits => desk.offer(view::limits_of_what_is_chosen(self)),
            Message::LimitsTo(down) => self.limits_to(down),

            Message::LimitsDownload(down) => {
                self.limits_the_chosen(|speeds| speeds.down = down);
            }

            Message::LimitsUpload(up) => self.limits_the_chosen(|speeds| speeds.up = up),
            Message::RemovesTheLimits => self.removes_the_limits(),

            Message::KeepsGoing => {
                self.behind.keeps_going();
                desk.close();
            }

            Message::StopsAndCloses => desk.close(),
            Message::CloseTheTab if self.own.is_in_front() => self.own.leave(),
            Message::CloseTheTab => self.asked_to_close(desk),
            Message::Own(asked) => self.own.update(asked, desk),
            Message::Sheet(change) => self.own.update(OwnAsked::Change(change), desk),
            Message::Providers(asked) => self.takes_of_the_services(asked, desk),
            Message::DownloadsWith(with) => self.downloads_with(with),

            Message::UsualProvider(usual) => {
                self.prefers(|prefs| prefs.usual_provider = usual);
            }
        }
    }
}
