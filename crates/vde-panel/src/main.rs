mod bar;
mod beginning;
mod calendar;
mod emblems;
mod error;
mod faces;
mod films;
mod flight;
mod hearing;
mod hidden;
mod hung;
mod keeping;
mod knobs;
mod menus;
mod missed;
mod ongoing;
mod phones;
#[cfg(test)]
mod pictures;
mod playing;
mod plugged;
mod power;
mod previews;
mod quick;
#[cfg(test)]
mod quick_scenes;
#[cfg(test)]
mod scenes;
#[cfg(test)]
mod speed;
mod stacks;
mod start;
#[cfg(test)]
mod start_scenes;
mod status;
mod staying_lit;
mod words;
mod worn;

use std::{
    cell::OnceCell,
    collections::{HashMap, HashSet},
    path::PathBuf,
    process::ExitCode,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use jiff::{Timestamp, ZonedDateTime};
use vde_connections::{
    bluetooth::{self, Teeth},
    network::{self, Air},
    sound, stays_in_order,
};
use vde_core::{Edge, Key, KeyEvent, Picture, Rect, Size};
use vde_dates::{Dates, Place as OnEarth, QuietSchedule, is_light_at};
use vde_programs::{Dress, Entry as Program, Used, WereOpen};
use vde_search::{Ending, Typed};
use vde_status::{
    Around, Clock, Drive, Emblems, Lights, Mixer, Of, OfEmblems, Play, Players, Playing, Sound,
    Tallies, Tally, Told, Tuner,
};
use vde_taskbar::key_of;
use vde_toolkit::{
    App, Crew, Desk, Element, Heeded, Input, Keys, Leaf, Place, Ready, Seat, Shuffle, Stretches,
    config::{
        self, Aeroplane, Hiding, OwnSign, Panel as Taskbar, Part, Rule, SeenIcon, Settings, Shows,
        StartStands, THE_COLOR_PICKER, THE_SCREEN_KEYBOARD, THE_SECOND_SCREEN, THE_TASK_MANAGER,
        taskbar::ClockShows,
    },
    launched::StandsAt,
    sheet::Change,
    theme::Appearance,
    wayland::{
        Bearing, Bell, Choosing, Desks, Hides, Knob, Open, OpenWindow, OpenWindows, StuckKeys,
        Summons, Unanswering, screens_here,
    },
    widgets::{Entry, Measure},
};
use vde_work::OneSetting;

use crate::{
    calendar::Calendar,
    emblems::Shelf,
    error::{Error, Result},
    faces::{Drawing, Faces, Found, Known, Memory},
    films::Films,
    flight::Antenna,
    keeping::Keeping,
    knobs::Turning,
    menus::{Menu, menu_of_a_window, menu_of_the_desktop, menu_of_the_panel},
    missed::Basket,
    ongoing::AtWork,
    plugged::Plugged,
    quick::{Night, Page, Quick, Seen},
    stacks::{Belongs, Stack, put_in_order, shuffled, stacks},
    start::{Asked, FilePictures, Lately, Place as Own, Start},
    status::{News, Status},
};

struct Sources {
    clock: Clock,
    windows: OpenWindows,
}

struct Panel {
    now: ZonedDateTime,
    dates: Dates,
    crew: Crew<Message>,
    seat: Option<Seat<Message>>,
    on: Option<String>,
    missing: Option<String>,
    open: Vec<OpenWindow>,
    order: Vec<String>,
    beginning: HashSet<String>,
    begun_last: Option<(String, Instant)>,
    kept_lit_by: Option<String>,
    films: u32,
    filming: Films,
    remotes: u32,
    layout: u32,
    stuck: StuckKeys,
    is_sent_elsewhere: bool,
    is_filled: bool,
    is_asked_to_stay: bool,
    is_unfolded: bool,
    desks: Desks,
    names_of_desks: Rc<[String]>,
    sources: Option<Sources>,
    bell: Option<Bell>,
    stand: Stand,
    settings: Settings,
    faces: Option<Faces>,
    memory: Memory,
    told: Tallies,
    status: Status,
    tuner: Option<Arc<Tuner>>,
    were_open: Option<Arc<WereOpen>>,
    lights: Option<Lights>,
    start: Start,
    air: Air,
    teeth: Teeth,
    worn: Option<worn::Worn>,
    are_apple_headphones_here: bool,
    phones: phones::Phones,
    phones_watch: Option<phones::Watcher>,
    open_leaf: Option<&'static str>,
    basket: Basket,
    shelf: Shelf,
    tallies: HashMap<String, Tally>,
    players: Option<Players>,
    playing: Vec<Playing>,
    calendar: Calendar,
    turning: Turning,
    at_work: AtWork,
    plugged: Plugged,
    quick: Quick,
    stands: Option<OnEarth>,
    night: Night,
    quiet_schedule: QuietSchedule,
    task_managers: Vec<Program>,
    offered: OnceCell<Rc<Menu>>,
    dragged: Option<Dragged>,
    keeping: Keeping,
    seconds: Option<Arc<AtomicBool>>,
    previewed: Vec<String>,
    room: (f32, f32),
    screen_size: Option<Size>,
}

struct Dragged {
    id: String,
    taskbar: Taskbar,
    was_unfolded: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Stand {
    edge: Edge,
    screen: Option<String>,
    is_everywhere: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Behind {
    program: String,
    windows: Vec<String>,
    in_front: Option<String>,
}

#[derive(Clone, Debug)]
enum Message {
    Told(ZonedDateTime),
    ScreenCame,
    ShowWhatWasCopied,
    Search,
    UseLayout(u32),
    Open(Open),
    Stuck(StuckKeys),
    Pressed(OpenWindow),
    Peeked(Vec<String>),
    Brought(OpenWindow),
    Close(Vec<OpenWindow>),
    EndTheApp(OpenWindow),
    Hangs(Unanswering),
    Maximize(OpenWindow),
    Minimize(OpenWindow),
    PutAway(Vec<OpenWindow>),
    Raise(&'static str),
    Second,
    Fill(OpenWindow),
    StayOnTop(OpenWindow),
    TakeAPicture(OpenWindow),
    KeepFromCaptures(OpenWindow),
    RulesFor(String),
    Put(OpenWindow, &'static str),
    MoveTo(OpenWindow, String),
    More(OpenWindow),
    Offer(Vec<Vec<Entry<Message>>>),
    Show(u32),
    Send(Vec<OpenWindow>, Option<u32>),
    Begin(Box<Program>),
    AnotherWindow(Box<Program>),
    HasNotBegun(String),
    ShouldHaveCome(Behind),
    Unfold(bool),
    DraggedAnIcon(String, Shuffle),
    ShowAnIcon(String, Shows),
    Pin(String, bool),
    Shuffled(String, usize, Shuffle),
    PinToTheMenu(String, bool),
    Start(Asked),
    OpenTheFile(PathBuf),
    End(Ending),
    Leave(Ending),
    Lock,
    SwitchPerson,
    StopWhatIsShared,
    StopTheRemotes,
    Films(films::Asked),
    OpenTheMenu,
    Failed(String),
    Found(Found),
    Heard(News),
    ChooseProfile(String),
    Network(network::Asked),
    Bluetooth(bluetooth::Asked),
    Phones(phones::Asked),
    Missed(missed::Asked),
    Quiet(bool),
    StayLit(bool),
    Silence(String, bool),
    TurnTheCalendar(i32),
    OpenTheSettings(&'static str),
    ArrangeTheQuickSettings(Option<config::QuickTile>),
    OpenATerminal,
    ShowTheDesktop,
    ShowAllWindows,
    Set(Change),
    SetUp(Part),
    SetUpStart(vde_start::Chosen),
    HideInStart(vde_start::Chosen),
    PinAtTheTop(String),
    ForgetRecentFiles,
    ShowTheSetting(OneSetting),
    RunTyped(Typed),
    Copy(String),
    Knob(Knob),
    Run(String),
    Strike(usize),
    Sound(sound::Asked),
    Playing(Vec<Playing>),
    Play(String, Play),
    Emblems(OfEmblems),
    Tallied,
    Emblem(emblems::Asked),
    Turned(i32),
    Quick(quick::Asked),
    Ongoing(ongoing::Asked),
    Plugged(plugged::Asked),
    StretchTheStart(Option<(f32, f32)>),
}

impl Stand {
    fn of(settings: &Settings) -> Self {
        Self {
            edge: settings.panel.edge,
            screen: settings.panel.screen.clone(),
            is_everywhere: settings.panel.is_everywhere,
        }
    }
}

impl From<Change> for Message {
    fn from(change: Change) -> Self {
        Self::Set(change)
    }
}

impl From<network::Asked> for Message {
    fn from(asked: network::Asked) -> Self {
        Self::Network(asked)
    }
}

impl From<bluetooth::Asked> for Message {
    fn from(asked: bluetooth::Asked) -> Self {
        Self::Bluetooth(asked)
    }
}

impl From<sound::Asked> for Message {
    fn from(asked: sound::Asked) -> Self {
        Self::Sound(asked)
    }
}

impl Belongs for OpenWindow {
    fn program(&self) -> &str {
        &self.app_id
    }
}

impl Panel {
    fn turns_the_start(&mut self, event: &KeyEvent, desk: &Desk<Message>) -> Heeded {
        if !matches!(desk.who_has_the_keys(), Keys::Field(key) if key == start::NAME)
            || !event.modifiers.without_locks().is_empty()
        {
            return Heeded::Not;
        }

        let onwards = if vde_words::spoken().is_leftward() {
            -1
        } else {
            1
        };
        let turned = match event.key {
            Key::Right => self.start.turned(&self.settings, onwards),
            Key::Left => self.start.turned(&self.settings, -onwards),
            _ => None,
        };

        turned.map_or(Heeded::Not, |asked| {
            self.start.take(asked);
            Heeded::Anew
        })
    }
}

impl App for Panel {
    type Message = Message;

    fn title(&self) -> String {
        words::panel().to_owned()
    }

    fn place(&self) -> Place {
        place_for(&self.settings)
    }

    fn screen(&self) -> Option<String> {
        self.settings.panel.screen.clone()
    }

    fn settled(&mut self, settings: &Settings, desk: &mut Desk<Message>) {
        if Stand::of(settings) != self.stand {
            desk.close();
        }

        self.dates =
            Dates::of_the_person(settings.time.hours).beginning_on(settings.time.week_begins);

        if self.faces.is_none() || dress_of(settings) != dress_of(&self.settings) {
            let post = desk.post();

            let found = Faces::found_by(dress_of(settings), self.memory.clone(), move |found| {
                post.send(Message::Found(found))
            });

            self.faces = Some(found.shown_until_found(self.faces.take()));

            if let Some(faces) = &self.faces {
                faces.look_for_all();
            }
        }

        if *settings.desks.names != *self.names_of_desks {
            self.names_of_desks = settings.desks.names.as_slice().into();
        }

        if settings.panel.pinned != self.settings.panel.pinned {
            self.order.clear();
        }

        self.quiet_schedule.settings_changed(
            &self.settings.notifications.quiet_hours,
            &settings.notifications.quiet_hours,
        );

        self.tune(settings);

        if settings.ease.hearing.balance() != self.settings.ease.hearing.balance() {
            let balance = settings.ease.hearing.balance();

            self.mix(|mixer| mixer.balance(balance));
        }

        let comes_back_as_before = settings.windows.come_back == self.settings.windows.come_back;

        self.settings = settings.clone();
        self.offered.take();

        if !comes_back_as_before {
            self.keep_what_is_open();
        }

        self.look_at_the_night();
        self.follow_the_day(desk);
        self.look_for_faces();
    }

    fn lies(&mut self, marked: &[(String, Rect)]) {
        let screen = self.on.as_deref().unwrap_or_default();

        for window in &self.open {
            let at = marked
                .iter()
                .find(|(windows, _)| windows.split('\n').any(|known| known == window.identifier))
                .map_or(Rect::default(), |(_, at)| *at);

            window.has_its_button_at(screen, at);
        }
    }

    fn begin(&mut self, desk: &mut Desk<Message>) {
        let Some(Sources { clock, windows }) = self.sources.take() else {
            return;
        };
        let (of_the_clock, of_windows, of_the_crew) = (desk.post(), desk.post(), desk.post());
        let of_the_keys = desk.post();

        self.seat = Some(self.crew.joined(self.on.clone(), move |message| {
            of_the_crew.send(message);
        }));

        self.shelf.look();
        self.look_at_the_tallies();
        self.look_for_faces();
        read_what_was_used(desk.post());
        clock.tell_every_minute(move |told| of_the_clock.send(Message::Told(told)));
        self.status.watch(&desk.post());

        let balance = self.settings.ease.hearing.balance();

        if balance != 0 {
            self.mix(|mixer| mixer.balance(balance));
        }

        self.basket.watch(&desk.post());
        self.at_work.watch(&desk.post());
        self.filming.watch(&desk.post());
        self.plugged.watch(&desk.post());
        self.air.watch(false, &desk.post());
        remember_the_flight(desk.post());
        look_where_the_computer_stands(desk.post());

        if let Some(lights) = &self.lights {
            let of_the_lights = desk.post();

            lights.tell(move |lights| {
                of_the_lights.send(Message::Quick(quick::Asked::Lit(lights.to_vec())))
            });
        }

        let of_players = desk.post();

        self.players = Some(Players::watched(move |playing| {
            of_players.send(Message::Playing(playing))
        }));
        windows.tell_with_the_stuck_keys(
            move |open| of_windows.send(Message::Open(open)),
            move |stuck| of_the_keys.send(Message::Stuck(stuck)),
        );

        if self.seat.as_ref().is_some_and(Seat::is_the_first) {
            self.teeth.watch_as_default(&desk.post());
            self.worn = Some(worn::Worn::default());
            beginning::begin_once();

            let of_what_hangs = desk.post();

            hung::is_told_what_hangs(move |hangs| {
                of_what_hangs.send(Message::Hangs(hangs));
            });
        } else {
            self.teeth.watch(&desk.post());
        }

        let of_phones = desk.post();

        self.phones_watch = phones::watch(vde_phones_client::Client::here(), move |state| {
            let _ = of_phones.send(Message::Phones(phones::Asked::Heard(state)));
        });

        if let Some(screen) = self.missing.take() {
            let post = desk.post();
            let watched = vde_toolkit::once_there_is_a_screen(screen, move || {
                post.send(Message::ScreenCame);
            });

            if let Err(error) = watched {
                eprintln!("vde-panel: no word of screens to come: {error}");
            }
        }
    }

    fn leaf(&self, name: &str) -> Option<Leaf<Message>> {
        match name {
            start::NAME => Some(
                self.start
                    .leaf(&self.settings, self.at_work.all(), &self.dates),
            ),

            missed::NAME => {
                let now = ZonedDateTime::now();
                let calendar = self.calendar.view(now.date(), self.dates);
                let quiet_about = self.quiet_about();
                let quiet = self.is_quiet().then_some(quiet_about.as_str());

                Some(self.basket.leaf(
                    &self.settings.notifications,
                    quiet,
                    &now,
                    &self.dates,
                    calendar,
                    &self.settings.text,
                ))
            }

            quick::NAME => Some(self.quick.leaf(&self.seen())),
            plugged::NAME => Some(self.plugged.leaf()),
            hidden::NAME => Some(self.hidden_leaf()),

            ongoing::NAME => {
                let faces = self.faces.as_ref();

                Some(
                    self.at_work
                        .leaf(|program| faces?.of(program)?.picture.clone()),
                )
            }

            previews::NAME => self.windows_leaf(),
            _ => None,
        }
    }

    fn is_fitted(&mut self, width: f32, height: f32) -> bool {
        self.room = (width, height);
        self.screen_size = None;
        false
    }

    fn stretches(&self, leaf: &str) -> Option<Stretches<Message>> {
        (leaf == start::NAME).then(|| Stretches {
            least: config::Start::SMALLEST as f32,
            most: config::Start::LARGEST as f32,
            told: Rc::new(Message::StretchTheStart),
        })
    }

    fn grows_out_of_the_bar(&self, leaf: &str) -> bool {
        leaf == start::NAME
    }

    fn stands_at(&self, leaf: &str) -> StandsAt {
        match self.settings.start.stands {
            _ if leaf != start::NAME => StandsAt::ItsButton,
            StartStands::Button => StandsAt::ItsButton,
            StartStands::Start => StandsAt::TheStart,
            StartStands::Middle => StandsAt::TheMiddle,
            StartStands::End => StandsAt::TheEnd,
        }
    }

    fn is_of_cards(&self, leaf: &str) -> bool {
        leaf == missed::NAME
    }

    fn takes_a_card(&self, leaf: &str) -> bool {
        leaf == missed::NAME && self.basket.is_there()
    }

    fn hears(
        &mut self,
        input: Input<'_>,
        _whole: vde_toolkit::widgets::Rect,
        _measure: &Measure,
        desk: &mut Desk<Message>,
    ) -> Heeded {
        match input {
            Input::Key(event) => self.turns_the_start(event, desk),
            _ => Heeded::Not,
        }
    }

    fn backs_out(&self, leaf: &str) -> Option<Message> {
        if leaf == start::NAME {
            return self.start.backs_out();
        }

        if leaf != quick::NAME {
            return None;
        }

        if self.air.asks_something() {
            return Some(Message::Network(network::Asked::NotNow));
        }

        (self.quick.page != quick::Page::Home)
            .then_some(Message::Quick(quick::Asked::Go(quick::Page::Home)))
    }

    fn page(&self) -> String {
        self.quick.page.name().to_owned()
    }

    fn leaf_turned(&mut self, name: &'static str, is_open: bool, desk: &mut Desk<Message>) {
        if is_open {
            self.open_leaf = Some(name);
        } else if self.open_leaf == Some(name) {
            self.open_leaf = None;
        }

        match name {
            quick::NAME if is_open => self.open_the_quick_settings(desk),
            quick::NAME => self.close_the_quick_settings(),
            plugged::NAME => self.plugged.turned(is_open, &desk.post()),

            missed::NAME => {
                self.basket.turned(is_open);
                self.calendar.come_back();
            }

            previews::NAME if !is_open => self.previewed.clear(),

            _ => {}
        }

        if name == start::NAME {
            let post = desk.post();

            self.start.begin(move |learned| {
                post.send(Message::Start(Asked::Learned(learned)));
            });
            read_what_was_used(desk.post());

            if is_open {
                read_what_was_opened_lately(
                    self.settings.clone(),
                    self.start.pictures.clone(),
                    desk.post(),
                );
            }

            if let Some(faces) = self.faces.as_ref().filter(|_| is_open) {
                faces.look_for_all();
            }
        }
    }

    fn menu(&self) -> Vec<Vec<Entry<Message>>> {
        self.what_the_bar_offers().as_ref().clone()
    }

    fn view(&self) -> Element<Message> {
        self.bar().into()
    }

    fn update(&mut self, message: Message, desk: &mut Desk<Message>) {
        self.take_in(message, desk);
        self.keep_time(desk);
    }
}

impl Sources {
    fn new() -> Result<Self> {
        Ok(Self {
            clock: Clock::new().map_err(|source| Error::NoClock { source })?,
            windows: OpenWindows::watched().map_err(vde_toolkit::Error::from)?,
        })
    }
}

impl Panel {
    fn new(
        settings: Settings,
        crew: Crew<Message>,
        on: Option<String>,
        sources: Option<Sources>,
        emblems: Option<Emblems>,
    ) -> Self {
        Self {
            crew,
            seat: None,
            on,
            missing: None,
            now: ZonedDateTime::now(),
            dates: Dates::default(),
            open: Vec::new(),
            order: Vec::new(),
            beginning: HashSet::new(),
            begun_last: None,
            kept_lit_by: None,
            films: 0,
            filming: Films::default(),
            remotes: 0,
            layout: 0,
            stuck: StuckKeys::default(),
            is_sent_elsewhere: false,
            is_filled: false,
            is_asked_to_stay: false,
            is_unfolded: false,
            desks: Desks::default(),
            names_of_desks: Rc::default(),
            bell: sources.as_ref().map(|sources| sources.windows.bell()),
            faces: None,
            memory: Memory::default(),
            told: Tallies::default(),
            stand: Stand::of(&settings),
            settings,
            sources,
            status: Status::default(),
            tuner: None,
            were_open: None,
            lights: None,
            start: Start::default(),
            air: Air::default(),
            teeth: Teeth::default(),
            worn: None,
            are_apple_headphones_here: false,
            phones: phones::Phones::default(),
            phones_watch: None,
            open_leaf: None,
            basket: Basket::default(),
            shelf: Shelf::of(emblems),
            tallies: HashMap::new(),
            players: None,
            playing: Vec::new(),
            calendar: Calendar::default(),
            at_work: AtWork::default(),
            plugged: Plugged::default(),
            turning: Turning::default(),
            quick: Quick::default(),
            stands: None,
            night: Night::default(),
            quiet_schedule: QuietSchedule::default(),
            task_managers: Vec::new(),
            offered: OnceCell::new(),
            dragged: None,
            keeping: Keeping::default(),
            seconds: None,
            previewed: Vec::new(),
            room: (0.0, 0.0),
            screen_size: None,
        }
    }

    fn follow_the_day(&mut self, desk: &mut Desk<Message>) {
        let day = self.settings.day;

        if !day.follows {
            return;
        }

        let appearance = if is_light_at(&day, self.stands.as_ref(), &self.now) {
            Appearance::Light
        } else {
            Appearance::Dark
        };

        if self.settings.appearance != appearance {
            self.change(|settings| settings.appearance = appearance, desk);
        }
    }

    fn look_at_the_night(&mut self) {
        self.night = Night::of(
            &self.settings.night_light,
            self.stands.as_ref(),
            &self.dates,
            &self.now,
        );
    }

    fn ring(&self, rung: impl FnOnce(&Bell)) {
        if let Some(bell) = &self.bell {
            rung(bell);
        }
    }

    fn tune(&self, settings: &Settings) {
        if let Some(tuner) = &self.tuner {
            tuner.wants(
                settings.sound.clone(),
                settings.ease.hearing.is_mono,
                self.are_apple_headphones_here,
            );
        }
    }

    fn follow_the_headphones(&mut self) {
        let peers = self
            .teeth
            .state()
            .map_or(&[][..], |state| state.peers.as_slice());
        let are_apple_headphones_here = peers
            .iter()
            .any(|peer| peer.is_joined && peer.may_speak_as_apple_does());
        let around = worn::Around {
            sound: self.status.sound(),
            playing: &self.playing,
            settings: &self.settings.sound,
        };

        let deeds = self
            .worn
            .as_mut()
            .map_or_else(Vec::new, |worn| worn.follow(peers, &around));

        if are_apple_headphones_here != self.are_apple_headphones_here {
            self.are_apple_headphones_here = are_apple_headphones_here;
            self.tune(&self.settings);
        }

        for deed in deeds {
            self.heed(deed);
        }
    }

    fn heed(&self, deed: worn::Deed) {
        match deed {
            worn::Deed::Pause(player) => self.play_on(player, Play::Pause),
            worn::Deed::GoOn(player) => self.play_on(player, Play::GoOn),

            worn::Deed::Loudness { output, share } => {
                self.mix(|mixer| mixer.put(Of::Output(output), share));
            }
        }
    }

    fn play_on(&self, player: String, play: Play) {
        if let Some(players) = &self.players {
            players.play_on(player, play);
        }
    }

    fn play(&self, play: Play) {
        if let Some(players) = &self.players {
            players.play(play);
        }
    }

    fn mix(&self, done: impl FnOnce(&Mixer)) {
        if let Some(mixer) = self.status.mixer() {
            done(mixer);
        }
    }

    fn turn(&mut self, knob: Knob) {
        const A_NOTCH: f32 = 0.05;

        let brighten = |by| {
            if let Some((says, lights)) = self.basket.says().zip(self.lights.as_ref()) {
                lights.raise(by, move |share| says.say(knobs::said_of_the_light(share)));
            }
        };
        let input = self.status.sound().and_then(Sound::input);

        match knob {
            Knob::Louder => self.mix(|mixer| mixer.raise(A_NOTCH)),
            Knob::Quieter => self.mix(|mixer| mixer.raise(-A_NOTCH)),
            Knob::Silent => self.mix(Mixer::mute_or_not_the_output),
            Knob::Brighter => brighten(A_NOTCH),
            Knob::Darker => brighten(-A_NOTCH),
            Knob::PlayOrPause => self.play(Play::PlayOrPause),
            Knob::Stop => self.play(Play::Stop),
            Knob::Next => self.play(Play::Next),
            Knob::Previous => self.play(Play::Previous),
            Knob::Picture => knobs::take_a_picture("part"),
            Knob::PictureOfTheScreen => knobs::take_a_picture("screen"),
            Knob::PictureOfTheWindow => knobs::take_a_picture("window"),
            Knob::Film => knobs::film_or_stop(),

            Knob::Microphone => {
                if let Some(input) = input {
                    self.mix(|mixer| mixer.mute_or_not(Of::Input(input.index)));
                }
            }
        }

        self.turning.turned(knob);
        self.say_what_was_turned();
    }

    fn say_what_was_turned(&mut self) {
        let sound = self.status.sound();
        let said = self
            .turning
            .told_of(sound.and_then(Sound::output), sound.and_then(Sound::input));

        if let (Some(said), Some(says)) = (said, self.basket.says()) {
            says.say(said);
        }
    }

    fn look_for_faces(&mut self) {
        let own = self.own_drawings();

        if let Some(faces) = &mut self.faces {
            let players = self
                .status
                .sound()
                .into_iter()
                .flat_map(|sound| &sound.players)
                .filter_map(|player| player.icon.as_deref());
            let open = self.open.iter().map(|window| window.app_id.as_str());
            let pinned = self.settings.panel.pinned.iter().map(String::as_str);

            let lit = self.kept_lit_by.as_deref();

            let playing = self
                .playing
                .iter()
                .filter_map(|playing| playing.icon.as_deref());

            let at_work = self
                .at_work
                .all()
                .iter()
                .map(|ongoing| ongoing.program.as_str());

            let opened = self.settings.panel.own.iter().map(|own| own.opens.as_str());

            faces.look_for(
                pinned
                    .chain(open)
                    .chain(players)
                    .chain(playing)
                    .chain(lit)
                    .chain(at_work)
                    .chain(opened),
            );
            faces.look_for_drawings(
                self.shelf
                    .drawings()
                    .chain(own)
                    .chain(self.playing.iter().filter_map(playing::cover_of))
                    .chain(self.open.iter().filter_map(|window| {
                        Some(Drawing {
                            name: window.icon_name.clone()?,
                            folder: None,
                        })
                    })),
            );
        }
    }

    fn keep(
        &mut self,
        kept: impl FnOnce(&mut Settings) -> &mut Vec<String>,
        program: &str,
        is_pinned: bool,
        desk: &mut Desk<Message>,
    ) {
        let change = |settings: &mut Settings| {
            let kept = kept(settings);

            kept.retain(|known| known != program);

            if is_pinned {
                kept.push(program.to_owned());
            }
        };

        self.change(change, desk);
        self.look_for_faces();
    }

    fn keep_the_order(&mut self, desk: &mut Desk<Message>) {
        let order = self.order.clone();
        let place = move |program: &String| {
            order
                .iter()
                .position(|known| known == program)
                .unwrap_or(order.len())
        };

        if !self.settings.panel.pinned.is_sorted_by_key(&place) {
            self.change(|settings| settings.panel.pinned.sort_by_key(place), desk);
        }
    }

    fn change(&mut self, change: impl FnOnce(&mut Settings), desk: &mut Desk<Message>) {
        match Settings::change(change) {
            Ok(settings) => {
                self.settings = settings;
                self.offered.take();
                self.look_at_the_night();
            }

            Err(error) => self.warn(error.to_string(), desk),
        }
    }

    fn keep_from_captures(&mut self, window: &OpenWindow, desk: &mut Desk<Message>) {
        let changed = |rules: &[Rule]| {
            Rule::keeping_from_captures(
                rules,
                (&window.app_id, &window.title),
                !window.is_kept_from_captures,
            )
        };

        if changed(&self.settings.rules).is_none() {
            open_the_rules_for(&window.identifier, desk);
            return;
        }

        self.change(
            |settings| {
                if let Some(rules) = changed(&settings.rules) {
                    settings.rules = rules;
                }
            },
            desk,
        );
    }

    fn warn(&self, of: String, desk: &mut Desk<Message>) {
        match self.basket.says() {
            Some(says) => says.warn(of),
            None => desk.say(of),
        }
    }

    fn what_the_bar_offers(&self) -> Rc<Menu> {
        let offered = self
            .offered
            .get_or_init(|| Rc::new(menu_of_the_panel(&self.settings, self.task_manager())));

        Rc::clone(offered)
    }

    fn task_manager(&self) -> Option<&Program> {
        vde_programs::task_manager(&self.task_managers, self.settings.task_manager.as_deref())
    }

    fn open_the_task_manager(&self, desk: &mut Desk<Message>) {
        let chosen = self.settings.task_manager.clone();
        let post = desk.post();

        desk.leave_the_leaf();
        thread::spawn(move || {
            let managers = vde_programs::task_managers(&vde_programs::all());
            let Some(manager) = vde_programs::task_manager(&managers, chosen.as_deref()) else {
                post.send(Message::Failed(words::no_task_manager().to_owned()));
                return;
            };

            if let Err(error) = vde_programs::start(manager, &vde_toolkit::said_to_a_new_program())
            {
                post.send(Message::Failed(error.to_string()));
            }
        });
    }

    fn drag_an_icon(&mut self, id: &str, place: usize) {
        let Some(dragged) = &mut self.dragged else {
            self.dragged = Some(Dragged {
                id: id.to_owned(),
                taskbar: self.settings.panel.clone(),
                was_unfolded: self.is_unfolded,
            });
            return;
        };

        if is_our_own(id) {
            let seen = if dragged.taskbar.items().contains(&Part::Signs) {
                self.shelf.seen_behind(&dragged.taskbar, self.is_unfolded)
            } else {
                0
            };
            let shows = if place <= seen {
                Shows::BehindTheArrow
            } else {
                Shows::Always
            };

            dragged.taskbar.show(id, shows);
        } else {
            self.shelf
                .dragged_to(&mut dragged.taskbar, id, place, self.is_unfolded);
        }

        self.is_unfolded |= dragged.taskbar.shows(id) == Shows::BehindTheArrow;
    }

    fn let_go_of_an_icon(&mut self, desk: &mut Desk<Message>) {
        let Some(Dragged {
            taskbar,
            was_unfolded,
            ..
        }) = self.dragged.take()
        else {
            return;
        };

        self.is_unfolded = was_unfolded;
        self.change(
            |settings| {
                settings.panel.put_away = taskbar.put_away;
                settings.panel.never_shown = taskbar.never_shown;
                settings.panel.icon_order = taskbar.icon_order;
            },
            desk,
        );
        self.fold_if_nothing_is_behind();
    }

    fn forget_what_was_dragged_away(&mut self) {
        let is_gone = |dragged: &Dragged| {
            let has_our_own = OwnSign::ALL
                .into_iter()
                .any(|sign| sign.id() == dragged.id && self.has_the_sign(sign));

            !has_our_own
                && self
                    .shelf
                    .all()
                    .all(|(emblem, _)| emblem.id != dragged.id || emblem.is_hidden)
        };

        if self.dragged.as_ref().is_some_and(is_gone) {
            let was_unfolded = self
                .dragged
                .take()
                .is_some_and(|dragged| dragged.was_unfolded);

            self.is_unfolded = was_unfolded;
        }
    }

    fn fold_if_nothing_is_behind(&mut self) {
        self.is_unfolded &= !self.settings.panel.put_away.is_empty();
    }

    fn remember_the_icons(&mut self) {
        if !self.seat.as_ref().is_some_and(Seat::is_the_first) {
            return;
        }

        let faces = self.faces.as_ref();
        let here = self
            .shelf
            .all()
            .filter(|(emblem, _)| !emblem.id.is_empty())
            .map(|(emblem, picture)| {
                let drawn = emblems::drawing_of(emblem).and_then(|drawing| faces?.drawn(&drawing));
                let seen = SeenIcon {
                    id: emblem.id.clone(),
                    name: emblem.name.clone(),
                };

                (seen, drawn.or_else(|| picture.cloned()))
            })
            .collect();

        self.keeping.keep(here);
    }

    fn run(command: String, desk: &mut Desk<Message>) {
        begin_apart(desk, move |environment| {
            match vde_programs::of_a_file(&command) {
                Some(program) => vde_programs::start(&program, environment),
                None => vde_programs::run(&command, environment),
            }
        });
    }

    fn open_the_settings(page: &str, setting: Option<&str>, desk: &mut Desk<Message>) {
        if let Some(settings) = vde_search::settings_at(page, setting) {
            begin_the(settings, desk);
        }
    }

    fn strike(&self, place: usize, desk: &mut Desk<Message>) {
        let stacks = self.stacks();
        let Some(stack) = stacks.get(place) else {
            return;
        };
        let active = stack.windows.iter().position(|window| window.is_active);

        match (stack.windows.as_slice(), active) {
            ([], _) => {
                if let Some(program) = self.known(stack).entry {
                    begin_the(program, desk);
                }
            }

            ([window], Some(_)) => window.press(),

            (windows, active) => {
                let next = active.map_or(0, |at| (at + 1) % windows.len());

                windows[next].activate();
            }
        }
    }

    fn keep_what_is_open(&self) {
        let Some(were_open) = &self.were_open else {
            return;
        };
        let mut windows: Vec<String> = Vec::new();

        if self.settings.windows.come_back {
            for window in &self.open {
                if !windows.contains(&window.app_id) {
                    windows.push(window.app_id.clone());
                }
            }
        }

        were_open.are(windows);
    }

    fn forget_what_has_begun(&mut self) {
        if self.beginning.is_empty() {
            return;
        }

        for stack in self.stacks() {
            if let Some(entry) = self
                .known(&stack)
                .entry
                .filter(|_| !stack.windows.is_empty())
            {
                self.beginning.remove(&entry.id);
            }
        }
    }

    fn look_at_the_tallies(&mut self) {
        self.tallies = self.told.all();
    }

    fn was_begun_just_now(&mut self, program: &str) -> bool {
        const A_DOUBLE_CLICK: Duration = Duration::from_millis(500);

        let now = Instant::now();
        let was_begun = self
            .begun_last
            .as_ref()
            .is_some_and(|(last, at)| last == program && now < *at + A_DOUBLE_CLICK);

        if !was_begun {
            self.begun_last = Some((program.to_owned(), now));
        }

        was_begun
    }

    fn wait_for_its_window(&mut self, program: &str, desk: &mut Desk<Message>) {
        const LONG_ENOUGH: Duration = Duration::from_secs(8);

        if self.beginning.insert(program.to_owned()) {
            let (post, program) = (desk.post(), program.to_owned());

            thread::spawn(move || {
                thread::sleep(LONG_ENOUGH);
                post.send(Message::HasNotBegun(program));
            });
        }
    }

    fn behind(&self, program: &str) -> Option<Behind> {
        let windows: Vec<String> = self
            .open
            .iter()
            .filter(|window| {
                self.faces
                    .as_ref()
                    .and_then(|faces| faces.of(&window.app_id)?.entry.as_ref())
                    .is_some_and(|entry| entry.id == program)
            })
            .map(|window| window.identifier.clone())
            .collect();
        let in_front = self
            .open
            .iter()
            .find(|window| window.is_active)
            .map(|window| window.identifier.clone());

        let is_behind = in_front
            .as_ref()
            .is_none_or(|in_front| !windows.contains(in_front));

        (is_behind && !windows.is_empty()).then(|| Behind {
            program: program.to_owned(),
            windows,
            in_front,
        })
    }

    fn look_whether_it_comes_forward(&self, program: &str, desk: &Desk<Message>) {
        const BY_ITSELF_WITHIN: Duration = Duration::from_millis(900);

        if let Some(behind) = self.behind(program) {
            let post = desk.post();

            thread::spawn(move || {
                thread::sleep(BY_ITSELF_WITHIN);
                post.send(Message::ShouldHaveCome(behind));
            });
        }
    }

    fn bring_forward(&self, behind: &Behind) {
        let mut windows = self
            .open
            .iter()
            .filter(|window| behind.windows.contains(&window.identifier));

        let seen = windows.clone().find(|window| !window.is_minimized);

        if let Some(window) = seen.or_else(|| windows.next()) {
            window.activate();
        }
    }

    fn is_quiet(&self) -> bool {
        self.quiet_schedule
            .is_quiet(&self.settings.notifications, &self.now)
    }

    fn keeps_quiet(&self) -> bool {
        self.is_quiet()
            || (self.settings.notifications.quiet_while_filmed && self.films > 0)
            || (self.settings.notifications.quiet_in_full_screen && self.is_filled)
    }

    fn quiet_about(&self) -> String {
        self.quiet_schedule
            .quiet_until(&self.settings.notifications, &self.now)
            .map(|until| {
                let time = until.to_zoned_datetime(self.now.time_zone().clone()).time();

                words::until(self.dates.time(time))
            })
            .unwrap_or_default()
    }

    fn can_show_bluetooth(&self) -> bool {
        let is_free = match self.open_leaf {
            None => true,

            Some(open) => {
                open == quick::NAME && self.quick.page == Page::Home && !self.air.asks_something()
            }
        };

        is_free
            && self.settings.panel.items().contains(&Part::Status)
            && self.teeth.sign::<Message>().is_some()
    }

    fn name_of_what_hangs(&self, hangs: &Unanswering) -> String {
        self.faces
            .as_ref()
            .and_then(|faces| faces.of(&hangs.app_id)?.name())
            .unwrap_or_else(|| first_said(&hangs.title, &hangs.app_id))
            .to_owned()
    }

    fn stacks(&self) -> Vec<Stack<OpenWindow>> {
        let panel = &self.settings.panel;

        let is_shown = |window: &&OpenWindow| {
            let is_on_the_screen = !panel.is_everywhere
                || !panel.shows_only_its_windows
                || self.on.as_ref() == Some(&window.screen);

            window.is_here && is_on_the_screen
        };
        let shown: Vec<OpenWindow> = self.open.iter().filter(is_shown).cloned().collect();
        let mut all = stacks(&shown, &panel.pinned, panel.is_stacked, |program| {
            self.faces
                .as_ref()
                .map_or(program, |faces| faces.id_of(program))
                .to_owned()
        });

        put_in_order(&mut all, &self.order);
        all
    }

    fn stays_for_whoever_asks(&mut self, desk: &mut Desk<Message>) {
        let is_asked = self.remotes > 0
            || self.is_sent_elsewhere
            || self
                .open
                .iter()
                .any(|window| window.is_here && window.asks_to_be_seen);

        if std::mem::replace(&mut self.is_asked_to_stay, is_asked) != is_asked {
            desk.stays(is_asked);
        }
    }

    fn known(&self, stack: &Stack<OpenWindow>) -> Known {
        let of_the_window = stack.windows.first().map(|window| window.app_id.as_str());

        of_the_window
            .into_iter()
            .chain([stack.program.as_str()])
            .find_map(|program| self.faces.as_ref()?.of(program))
            .cloned()
            .unwrap_or_default()
    }

    fn is_awaited(&self, stack: &Stack<OpenWindow>) -> bool {
        self.faces.as_ref().is_some_and(|faces| {
            faces.is_awaited(&stack.program)
                || stack
                    .windows
                    .first()
                    .is_some_and(|window| faces.is_awaited(&window.app_id))
        })
    }

    fn icon_of(
        &self,
        window: &OpenWindow,
        is_a_last_resort: bool,
        of_the_program: Option<Picture>,
    ) -> Option<Picture> {
        vde_toolkit::wayland::WindowIcon {
            name: window.icon_name.clone(),
            picture: window.icon.clone(),
            is_a_last_resort,
        }
        .chosen(
            |name| {
                self.faces.as_ref()?.drawn(&Drawing {
                    name: name.to_owned(),
                    folder: None,
                })
            },
            of_the_program,
        )
    }

    fn picture_of(&self, stack: &Stack<OpenWindow>, known: &Known) -> Option<Picture> {
        match stack.windows.as_slice() {
            [window] => self.icon_of(
                window,
                known.entry.is_some() && window.icon_name.is_none(),
                known.picture.clone(),
            ),
            [window, ..] => self.icon_of(window, true, known.picture.clone()),
            [] => known.picture.clone(),
        }
    }

    fn take_in(&mut self, message: Message, desk: &mut Desk<Message>) {
        match message {
            Message::Told(now) => {
                self.now = now;
                self.quiet_schedule.clear_expired(self.now.timestamp());
                self.look_at_the_night();
                self.follow_the_day(desk);
            }

            Message::ScreenCame => desk.close(),

            Message::StretchTheStart(size) => {
                let usual = Settings::default().start.size();
                let (width, height) = size.map_or(usual, |(wide, tall)| (wide as u32, tall as u32));

                self.change(
                    |settings| {
                        settings.start.width = width;
                        settings.start.height = height;
                    },
                    desk,
                );
            }

            Message::ShowWhatWasCopied => self.ring(|bell| bell.ring(Choosing::OfWhatWasCopied)),

            Message::Open(open) => {
                self.desks = open.desks_on(self.on.as_deref());
                self.is_filled = open.is_filled();
                self.open = open.windows;
                self.kept_lit_by = open.kept_lit_by;
                self.films = open.films;
                self.remotes = open.remotes;
                self.layout = open.layout;
                self.is_sent_elsewhere = open.is_sent_elsewhere;
                self.keep_what_is_open();
                self.forget_what_has_begun();
                self.stays_for_whoever_asks(desk);

                if let Some(menu) = open.menu
                    && self.on.as_ref().is_none_or(|on| *on == menu.screen)
                {
                    let offered = match &menu.of {
                        Some(window) => {
                            menu_of_a_window(window, &self.named_desks(), &self.settings.keys)
                        }

                        None => menu_of_the_desktop(&self.settings, self.start.own("vde-files")),
                    };

                    desk.offer_at(offered, menu.at);
                }

                self.look_for_faces();
            }

            Message::Stuck(stuck) => self.stuck = stuck,
            Message::Found(Found::All(programs)) => self.start.learn(programs),

            Message::Found(Found::TaskManagers(managers)) => {
                self.task_managers = managers;
                self.offered.take();
            }

            Message::Found(Found::Program(program, known)) => {
                if let Some(faces) = &mut self.faces {
                    faces.learn(program, *known);
                }
            }

            Message::Found(Found::Drawing(drawing, picture)) => {
                if let Some(faces) = &mut self.faces {
                    faces.learn_a_drawing(drawing, picture);
                }

                self.remember_the_icons();
            }

            Message::Playing(mut playing) => {
                if self.open_leaf == Some(quick::NAME) {
                    stays_in_order(&mut playing, &self.playing, |playing| {
                        playing.player.clone()
                    });
                }

                self.playing = playing;

                if let Some(worn) = &mut self.worn {
                    worn.players_changed(&self.playing);
                }

                self.look_for_faces();
            }

            Message::Play(player, play) => {
                if matches!(play, Play::PlayOrPause) {
                    self.quick.paused_here(player.clone());
                }

                if let Some(players) = &self.players {
                    players.play_on(player, play);
                }
            }

            Message::Emblems(OfEmblems::All(all)) => {
                self.shelf.learn(all);
                self.forget_what_was_dragged_away();
                self.look_for_faces();
                self.remember_the_icons();
            }

            Message::Tallied => self.look_at_the_tallies(),

            Message::Emblems(OfEmblems::HasOnlyAMenu(key)) => {
                desk.offer(self.shelf.menu_of(&key, &self.settings.panel));
            }

            Message::Emblem(asked) => {
                if let Some(menu) = self.shelf.take(asked) {
                    desk.offer(menu);
                }
            }

            Message::Pressed(window) => window.press(),

            Message::Peeked(windows) => {
                if windows.len() > 1 && self.screen_size.is_none() && self.bell.is_some() {
                    self.screen_size = self.size_of_the_screen();
                }

                self.previewed = windows;
            }

            Message::Brought(window) => {
                window.activate();
                desk.leave_the_leaf();
            }

            Message::Minimize(window) => window.minimize(),

            Message::PutAway(windows) => {
                for window in windows.iter().filter(|window| !window.is_minimized) {
                    window.minimize();
                }
            }

            Message::Raise(leaf) => desk.raise(leaf),
            Message::Second => self.now = ZonedDateTime::now(),
            Message::Maximize(window) => window.maximize(),
            Message::Fill(window) => window.fill(),
            Message::StayOnTop(window) => window.stay_on_top(!window.stays_on_top),
            Message::TakeAPicture(window) => knobs::take_a_picture_of(&window),

            Message::KeepFromCaptures(window) => self.keep_from_captures(&window, desk),
            Message::RulesFor(identifier) => open_the_rules_for(&identifier, desk),

            Message::Put(window, tile) => window.put(tile),
            Message::MoveTo(window, screen) => window.move_to(&screen),
            Message::Offer(menu) => desk.offer(menu),

            Message::More(window) => {
                desk.offer(menu_of_a_window(
                    &window,
                    &self.named_desks(),
                    &self.settings.keys,
                ));
            }

            Message::Close(windows) => {
                for window in &windows {
                    window.close();
                }
            }

            Message::EndTheApp(window) => window.end(),

            Message::Hangs(hangs) => {
                let name = self.name_of_what_hangs(&hangs);

                hung::ask_about(hangs, name);
            }

            Message::Show(desk) => self.desks.show(desk),

            Message::Send(windows, desk) => {
                for window in &windows {
                    window.send(desk);
                }
            }

            Message::Heard(news) => {
                self.status.hear(news);
                self.air.hear_of_the_wifi(
                    self.status
                        .network()
                        .and_then(|network| network.radios.wifi),
                );
                self.land_if_everything_is_on();
                self.say_what_was_turned();
                self.look_for_faces();
            }

            Message::ChooseProfile(profile) => self.status.choose_profile(profile),

            Message::Bluetooth(asked) => {
                let is_asked = matches!(asked, bluetooth::Asked::Heard(Told::Asked(_)));

                self.teeth.take(asked);
                self.follow_the_headphones();
                self.land_if_everything_is_on();

                if is_asked && !self.teeth.is_open() {
                    if self.can_show_bluetooth() {
                        self.show_the_question(desk);
                    } else {
                        self.teeth.take(bluetooth::Asked::Answer(false));
                    }
                }
            }

            Message::Phones(asked) => match asked {
                phones::Asked::Heard(state) => {
                    self.phones.heard(state);

                    if self.quick.page == Page::Phone && !self.phones.has_any() {
                        self.quick.go(Page::Home);
                    }
                }

                phones::Asked::Ring(device) => phones::ring_in_background(device),
                phones::Asked::SendFiles(device) => phones::send_files_in_background(device),
            },

            Message::Missed(asked) => {
                if let missed::Asked::Heard(Some(missed)) = &asked {
                    let until = (missed.quiet_suppressed_until > 0)
                        .then(|| Timestamp::from_second(missed.quiet_suppressed_until).ok())
                        .flatten();

                    self.quiet_schedule.set_suppressed_until(until);
                    self.quiet_schedule.clear_expired(self.now.timestamp());
                }

                self.basket.take(asked);
            }

            Message::TurnTheCalendar(months) => self.calendar.turn(months),

            Message::Silence(program, is_silenced) => {
                self.change(
                    |settings| settings.notifications.silence(&program, is_silenced),
                    desk,
                );
            }

            Message::Quiet(is_quiet) => {
                let mut notifications = self.settings.notifications.clone();

                self.quiet_schedule
                    .set_by_hand(is_quiet, &mut notifications, &self.now);

                let suppressed = self
                    .quiet_schedule
                    .suppressed_until()
                    .map_or(0, Timestamp::as_second);

                if let Some(says) = self.basket.says() {
                    says.suppress_quiet_until(suppressed);
                }

                let wanted = notifications.is_quiet;

                if self.settings.notifications.is_quiet != wanted {
                    self.change(|settings| settings.notifications.is_quiet = wanted, desk);
                }
            }

            Message::StayLit(is_lit) => staying_lit::turn(is_lit, desk.post()),
            Message::Knob(knob) => self.turn(knob),

            Message::Run(command) if command == THE_TASK_MANAGER => {
                self.open_the_task_manager(desk);
            }

            Message::Run(command) if command == THE_SCREEN_KEYBOARD => self.change(
                |settings| {
                    settings.ease.types_on_the_screen = !settings.ease.types_on_the_screen;
                },
                desk,
            ),

            Message::Run(command) if command == THE_SECOND_SCREEN => {
                if let Some(second_screen) = vde_search::second_screen() {
                    begin_the(second_screen, desk);
                }
            }

            Message::Run(command) if command == THE_COLOR_PICKER => {
                vde_search::pick_a_color(Duration::ZERO);
            }

            Message::Run(command) => Self::run(command, desk),
            Message::ShowTheDesktop => self.ring(Bell::show_the_desktop),
            Message::ShowAllWindows => self.ring(Bell::show_all_windows),

            Message::Set(change) => {
                self.change(|settings| change.make(settings), desk);
                self.look_for_faces();
            }

            Message::UseLayout(layout) => self.ring(|bell| bell.use_layout(layout)),
            Message::Search => self.ring(|bell| bell.ring(Choosing::BySearch)),

            Message::OpenATerminal => begin_apart(desk, |environment| {
                vde_programs::open_a_terminal(None, environment)
            }),

            Message::SetUp(chosen) => set_up(config::Page::Panel, &key_of(chosen), desk),

            Message::SetUpStart(chosen) => {
                set_up(config::Page::Start, &chosen.to_string(), desk);
            }

            Message::HideInStart(chosen) => self.change(
                |settings| vde_start::carry(&mut settings.start, &chosen, Shuffle::Away),
                desk,
            ),

            Message::PinAtTheTop(program) => self.change(
                |settings| {
                    vde_start::put(&mut settings.start.pinned, &program, Shuffle::To(0));
                },
                desk,
            ),

            Message::ForgetRecentFiles => {
                let (settings, pictures) = (self.settings.clone(), self.start.pictures.clone());
                let post = desk.post();

                thread::spawn(move || {
                    if let Err(error) = vde_programs::RecentFiles::forget() {
                        post.send(Message::Failed(error.to_string()));
                    } else {
                        tell_what_was_opened_lately(&settings, &pictures, &post);
                    }
                });
            }

            Message::OpenTheSettings(page) => Self::open_the_settings(page, None, desk),

            Message::ArrangeTheQuickSettings(tile) => {
                let place = tile.map(vde_taskbar::place_of_a_tile);

                Self::open_the_settings(config::Page::Quick.id(), place.as_deref(), desk);
            }

            Message::ShowTheSetting(setting) => {
                Self::open_the_settings(&setting.page, Some(&setting.id()), desk);
            }

            Message::Copy(text) => {
                desk.copy(text);
                desk.leave_the_leaf();
            }

            Message::RunTyped(typed) => {
                let program = typed.entry();

                desk.leave_the_leaf();
                begin_apart(desk, move |environment| {
                    vde_programs::begin(&program, environment)
                });
            }

            Message::Strike(place) => self.strike(place, desk),

            Message::Network(network::Asked::Join(nearby)) if nearby.needs_a_certificate() => {
                Self::open_the_settings("Network", None, desk);
            }

            Message::Network(asked) => {
                let is_heard = matches!(asked, network::Asked::Heard(_));
                let is_refused = matches!(asked, network::Asked::NotTurned(..));

                self.air.take(asked, &desk.post());

                if is_refused && let Some(why) = self.air.wifi().failed().map(str::to_owned) {
                    self.is_not_let_fly(why);
                }

                if is_heard && self.open_leaf != Some(quick::NAME) {
                    self.air.end();
                }
            }

            Message::Quick(asked) => self.asked_of_quick(asked, desk),
            Message::Sound(asked) => self.mix(|mixer| asked.of(mixer)),
            Message::Turned(down) => self.status.turn_the_sound(down),
            Message::OpenTheMenu => desk.raise(start::NAME),
            Message::Failed(why) => self.warn(why, desk),

            Message::Ongoing(asked) => {
                if matches!(asked, ongoing::Asked::Show(_)) {
                    desk.leave_the_leaf();
                }

                let had = self.at_work.all().len();

                self.at_work.take(asked);

                if self.at_work.all().len() != had {
                    self.look_for_faces();
                }

                if self.at_work.all().is_empty() && self.open_leaf == Some(ongoing::NAME) {
                    desk.leave_the_leaf();
                }
            }

            Message::Plugged(plugged::Asked::Open(drive)) => open_the_drive(&drive, desk),

            Message::Plugged(asked) => {
                let is_open = self.open_leaf == Some(plugged::NAME);

                self.plugged.take(asked, is_open, &desk.post());

                if is_open && !self.plugged.is_there() {
                    desk.leave_the_leaf();
                }
            }

            Message::AnotherWindow(program) => {
                desk.leave_the_leaf();
                self.take_in(Message::Begin(program), desk);
            }

            Message::Begin(program) => {
                if self.was_begun_just_now(&program.id) {
                    return;
                }

                self.wait_for_its_window(&program.id, desk);
                self.look_whether_it_comes_forward(&program.id, desk);
                begin_the(*program, desk);
            }

            Message::Unfold(is_unfolded) => self.is_unfolded = is_unfolded,

            Message::DraggedAnIcon(id, Shuffle::To(place)) => self.drag_an_icon(&id, place),
            Message::DraggedAnIcon(_, Shuffle::LetGo) => self.let_go_of_an_icon(desk),

            Message::ShowAnIcon(id, shows) => {
                self.change(
                    |settings| {
                        settings.panel.show(&id, shows);

                        if shows == Shows::Always && settings.panel.tray.icons_at_most.is_some() {
                            settings.panel.puts_the_icon_first(&id);
                        }
                    },
                    desk,
                );
                self.fold_if_nothing_is_behind();
            }

            Message::HasNotBegun(program) => {
                self.beginning.remove(&program);
            }

            Message::ShouldHaveCome(behind) => {
                if self.behind(&behind.program).as_ref() == Some(&behind) {
                    self.bring_forward(&behind);
                }
            }

            Message::Start(Asked::First) => {
                if let Some(meant) = self.start.first() {
                    self.take_in(meant, desk);
                }
            }

            Message::Start(Asked::Typed(typed)) => {
                let post = desk.post();
                let (settings, pictures) = (self.settings.clone(), self.start.pictures.clone());

                self.start.search.seek(typed.clone(), move |learned| {
                    if let vde_search::Learned::Files(files) = &learned {
                        pictures.look_for(files, &settings);
                    }

                    post.send(Message::Start(Asked::Learned(learned)));
                });
                self.start.take(Asked::Typed(typed));
            }

            Message::OpenTheFile(path) => open_the_file(path, desk),

            Message::Start(Asked::Carried(app, Shuffle::To(place))) => {
                self.start.carries(&self.settings, &app, place);
            }

            Message::Start(Asked::Carried(_, Shuffle::LetGo)) => {
                if let Some(pinned) = self.start.lets_go() {
                    self.change(|settings| settings.start.pinned = pinned, desk);
                }
            }

            Message::Start(asked) => self.start.take(asked),

            Message::Films(asked) => self.filming.take(asked),
            Message::StopTheRemotes => self.ring(Bell::end_the_remotes),

            Message::StopWhatIsShared => self.ring(|bell| {
                bell.stop_the_films();
                bell.end_the_remotes();
            }),

            Message::Lock => {
                desk.leave_the_leaf();
                self.ring(Bell::lock);
            }

            Message::SwitchPerson => {
                desk.leave_the_leaf();
                self.ring(Bell::lock_for_another);
            }

            Message::End(ending) => {
                desk.leave_the_leaf();

                let post = desk.post();

                thread::spawn(move || match ending.once_nothing_goes_on() {
                    Ok(()) => post.send(Message::Leave(ending)),
                    Err(error) => post.send(Message::Failed(error.to_string())),
                });
            }

            Message::Leave(Ending::LogOut) => self.ring(Bell::leave),

            Message::Leave(Ending::Machine(leaving)) => {
                let post = desk.post();

                leaving.begin(move |why| {
                    post.send(Message::Failed(why.to_string()));
                });
            }

            Message::Pin(program, is_pinned) => {
                self.keep(
                    |settings| &mut settings.panel.pinned,
                    &program,
                    is_pinned,
                    desk,
                );
            }

            Message::Shuffled(program, nth, Shuffle::To(place)) => {
                self.order = shuffled(&self.stacks(), &program, nth, place);
            }

            Message::Shuffled(.., Shuffle::LetGo) => self.keep_the_order(desk),
            Message::Shuffled(.., Shuffle::Away) | Message::DraggedAnIcon(_, Shuffle::Away) => {}

            Message::PinToTheMenu(program, is_pinned) => {
                self.keep(
                    |settings| &mut settings.start.pinned,
                    &program,
                    is_pinned,
                    desk,
                );
            }
        }
    }

    fn seen(&self) -> Seen<'_> {
        Seen {
            sound: self.status.sound(),
            network: self.status.network(),
            battery: self.status.battery(),
            profiles: self.status.power_profiles(),
            air: &self.air,
            teeth: &self.teeth,
            phones: &self.phones,
            playing: &self.playing,
            faces: self.faces.as_ref(),
            is_quiet: self.is_quiet(),
            quiet_about: self.quiet_about(),
            stays_lit: staying_lit::is_on(),
            night: self.night.clone(),
            now: Instant::now(),
            settings: &self.settings,
        }
    }

    fn open_the_quick_settings(&mut self, desk: &mut Desk<Message>) {
        self.watch_the_air(self.quick.page == Page::Wifi, desk);

        if self.quick.page == Page::Bluetooth {
            self.teeth.turned(true);
        }

        if let Some(players) = &self.players {
            players.look();
        }

        if let Some(lights) = &self.lights {
            lights.look_again();
        }

        if self.is_running() {
            remember_the_flight(desk.post());
        }
    }

    fn watch_the_air(&mut self, looks: bool, desk: &mut Desk<Message>) {
        if self.is_running() {
            self.air.watch(looks, &desk.post());
        }
    }

    fn close_the_quick_settings(&mut self) {
        if self.quick.page == Page::Bluetooth {
            self.teeth.turned(false);
        }

        self.air.end();
        self.quick.close();
    }

    const fn is_running(&self) -> bool {
        self.seat.is_some()
    }

    fn turn_to_the_page(&mut self, page: Page, desk: &mut Desk<Message>) {
        let left = self.quick.page;

        self.quick.go(page);

        if left == page {
            return;
        }

        match left {
            Page::Bluetooth => self.teeth.turned(false),

            Page::Wifi => {
                self.air.leave_the_password();
                self.watch_the_air(false, desk);
            }

            Page::Tunnels => self.air.leave_the_password(),

            _ => {}
        }

        match page {
            Page::Bluetooth => self.teeth.turned(true),
            Page::Wifi => self.watch_the_air(true, desk),
            _ => {}
        }
    }

    fn show_the_question(&mut self, desk: &mut Desk<Message>) {
        if self.open_leaf == Some(quick::NAME) {
            self.turn_to_the_page(Page::Bluetooth, desk);
        } else {
            self.quick.go(Page::Bluetooth);
            desk.raise(quick::NAME);
        }
    }

    fn asked_of_quick(&mut self, asked: quick::Asked, desk: &mut Desk<Message>) {
        const UNTIL_THE_MENU_IS_GONE: Duration = Duration::from_millis(250);

        match asked {
            quick::Asked::Go(page) => self.turn_to_the_page(page, desk),
            quick::Asked::Unfold(fold) => self.quick.unfold(fold),
            quick::Asked::ChoosePlayer(player) => self.quick.choose(player),

            quick::Asked::Seek(player, to) => {
                self.quick.sought(player.clone(), to, Instant::now());

                if let Some(players) = &self.players {
                    players.seek(player, to);
                }
            }

            quick::Asked::Brighten(screen, share) => {
                self.quick.brighten(&screen, share);

                if let Some(lights) = &self.lights {
                    lights.put(screen, share);
                }
            }

            quick::Asked::Lit(lights) => self.quick.lit(lights),

            quick::Asked::Fly(is_on) => self.fly(is_on, desk),

            quick::Asked::NotFlown(attempt) => {
                let antennas = quick::antennas(&self.seen());

                if self.quick.flight.gives_up(attempt, antennas) {
                    keep_the_flight(self.quick.flight.to_be_kept());
                }
            }

            quick::Asked::NotLetFly(why) => self.is_not_let_fly(why),

            quick::Asked::PicksAColor => {
                desk.leave_the_leaf();
                vde_search::pick_a_color(UNTIL_THE_MENU_IS_GONE);
            }

            quick::Asked::Takes(knob) => {
                let post = desk.post();

                desk.leave_the_leaf();
                thread::spawn(move || {
                    thread::sleep(UNTIL_THE_MENU_IS_GONE);
                    post.send(Message::Knob(knob));
                });
            }

            quick::Asked::Warm(is_on) => {
                self.change(|settings| settings.night_light.is_on = is_on, desk);
            }

            quick::Asked::Stands(place) => {
                self.stands = place;
                self.look_at_the_night();
                self.follow_the_day(desk);
            }

            quick::Asked::Remembered(before) => {
                self.quick.flight.remembered(before);
                self.land_if_everything_is_on();
            }

            quick::Asked::Tick => {}
        }
    }

    fn fly(&mut self, is_on: bool, desk: &Desk<Message>) {
        let antennas = quick::antennas(&self.seen());
        let (says, post) = (desk.post(), desk.post());

        let turned = self.quick.flight.turn(is_on, antennas, move |attempt| {
            says.send(Message::Quick(quick::Asked::NotFlown(attempt)));
        });

        keep_the_flight(self.quick.flight.to_be_kept());

        for (antenna, is_on) in turned {
            match antenna {
                Antenna::Wifi => self.air.take(network::Asked::Turn(is_on), &post),

                Antenna::Broadband => {
                    let post = post.clone();

                    Around::turn_broadband(is_on, move |done| {
                        if let Err(why) = done {
                            let refused = quick::Asked::NotLetFly(why.to_string());

                            post.send(Message::Quick(refused));
                        }
                    });
                }

                Antenna::Bluetooth => self.teeth.take(bluetooth::Asked::Turn(is_on)),
            }
        }
    }

    fn is_not_let_fly(&mut self, why: String) {
        let antennas = quick::antennas(&self.seen());

        if self.quick.flight.is_refused(why, antennas) {
            keep_the_flight(self.quick.flight.to_be_kept());
        }
    }

    fn land_if_everything_is_on(&mut self) {
        let antennas = quick::antennas(&self.seen());

        if self.quick.flight.hear(antennas) {
            keep_the_flight(None);
        }
    }

    fn keep_time(&mut self, desk: &mut Desk<Message>) {
        let moves = self.open_leaf == Some(quick::NAME) && self.quick.moves(&self.playing);
        let post = desk.post();

        self.quick.keep_time_for(moves, |goes_on| {
            quick::tick_every_second(post.clone(), goes_on)
        });
        self.filming.keep_time(!self.is_filled, &desk.post());
        self.tell_the_seconds(desk);
    }

    fn tell_the_seconds(&mut self, desk: &Desk<Message>) {
        let taskbar = &self.settings.panel;
        let is_wanted = taskbar.clock.has_seconds
            && taskbar.clock_shows() != ClockShows::Date
            && !is_upright(&self.settings)
            && !self.is_filled
            && self.is_running()
            && taskbar.items().contains(&Part::Time);

        match (&self.seconds, is_wanted) {
            (None, true) => {
                let goes_on = Arc::new(AtomicBool::new(true));

                tell_every_second(desk.post(), Arc::clone(&goes_on));
                self.seconds = Some(goes_on);
            }

            (Some(goes_on), false) => {
                goes_on.store(false, Ordering::Relaxed);
                self.seconds = None;
            }

            _ => {}
        }
    }
}

fn tell_every_second(post: vde_toolkit::Post<Message>, goes_on: Arc<AtomicBool>) {
    const A_SECOND: u64 = 1_000_000_000;

    thread::spawn(move || {
        while goes_on.load(Ordering::Relaxed) {
            let now = ZonedDateTime::now().timestamp();
            let past = u64::from(now.subsec_nanosecond().unsigned_abs());

            thread::sleep(Duration::from_nanos(A_SECOND - past % A_SECOND));

            if !goes_on.load(Ordering::Relaxed) || !post.send(Message::Second) {
                break;
            }
        }
    });
}

fn is_our_own(id: &str) -> bool {
    OwnSign::ALL.into_iter().any(|sign| sign.id() == id)
}

fn read_what_was_used(post: vde_toolkit::Post<Message>) {
    thread::spawn(move || post.send(Message::Start(Asked::Used(Used::load()))));
}

fn read_what_was_opened_lately(
    settings: Settings,
    pictures: FilePictures,
    post: vde_toolkit::Post<Message>,
) {
    thread::spawn(move || tell_what_was_opened_lately(&settings, &pictures, &post));
}

fn tell_what_was_opened_lately(
    settings: &Settings,
    pictures: &FilePictures,
    post: &vde_toolkit::Post<Message>,
) {
    let places = Own::all(&settings.start.places);

    post.send(Message::Start(Asked::Lately(
        Lately::all(settings, pictures),
        places,
    )));
}

fn open_the_rules_for(identifier: &str, desk: &mut Desk<Message>) {
    let page = config::Page::WindowRules.id();

    if let Some(settings) = vde_search::settings_of_a_window(page, identifier) {
        begin_the(settings, desk);
    }
}

fn set_up(page: config::Page, chosen: &str, desk: &mut Desk<Message>) {
    if let Some(settings) = vde_search::settings_of_a_window(page.id(), chosen) {
        begin_the(settings, desk);
    }
}

fn begin_the(program: Program, desk: &mut Desk<Message>) {
    desk.leave_the_leaf();
    begin_apart(desk, move |environment| {
        vde_programs::start(&program, environment)
    });
}

fn begin_apart(
    desk: &mut Desk<Message>,
    begin: impl FnOnce(&[(&str, String)]) -> vde_programs::Result<()> + Send + 'static,
) {
    let post = desk.post();

    thread::spawn(move || {
        if let Err(error) = begin(&vde_toolkit::said_to_a_new_program()) {
            post.send(Message::Failed(error.to_string()));
        }
    });
}

fn remember_the_flight(post: vde_toolkit::Post<Message>) {
    thread::spawn(move || {
        let before = Aeroplane::place().and_then(|path| Aeroplane::load_from(&path));

        post.send(Message::Quick(quick::Asked::Remembered(before)));
    });
}

fn look_where_the_computer_stands(post: vde_toolkit::Post<Message>) {
    thread::spawn(move || {
        let place = OnEarth::of_the_time_zone();

        post.send(Message::Quick(quick::Asked::Stands(place)));
    });
}

fn keep_the_flight(before: Option<Aeroplane>) {
    let Some(path) = Aeroplane::place().filter(|_| !cfg!(test)) else {
        return;
    };

    thread::spawn(move || {
        if let Err(error) = Aeroplane::keep_at(&path, before) {
            eprintln!("vde-panel: what aeroplane mode turned off is not remembered: {error}");
        }
    });
}

fn open_the_drive(drive: &Drive, desk: &mut Desk<Message>) {
    let device = drive.device.clone();

    desk.leave_the_leaf();
    begin_apart(desk, move |environment| {
        vde_programs::open_the_drive(&device, environment)
    });
}

fn open_the_file(path: PathBuf, desk: &mut Desk<Message>) {
    let post = desk.post();

    desk.leave_the_leaf();
    thread::spawn(move || {
        let environment = vde_toolkit::said_to_a_new_program();

        if let Err(error) = vde_search::open(&path, &environment) {
            post.send(Message::Failed(error.to_string()));
        }
    });
}

fn thickness_of(settings: &Settings) -> u32 {
    const LEAST_UPRIGHT: u32 = 36;

    let thick = settings.panel.thick();

    if is_upright(settings) {
        thick.max(LEAST_UPRIGHT)
    } else {
        thick
    }
}

const fn is_upright(settings: &Settings) -> bool {
    matches!(settings.panel.edge, Edge::Left | Edge::Right)
}

fn place_for(settings: &Settings) -> Place {
    const FLOATS_BY: u32 = 8;
    const SHADE: u32 = 12;

    let floats = if settings.panel.floats { FLOATS_BY } else { 0 };
    let shades = if settings.panel.floats { SHADE } else { 0 };
    let clears = if settings.panel.makes_way {
        0
    } else {
        2 * floats
    };

    Place::Panel {
        edge: settings.panel.edge,
        thickness: thickness_of(settings),
        bearing: Bearing {
            floats,
            shades,
            clears,
            hides: match settings.panel.hides {
                Hiding::Never => Hides::Never,
                Hiding::WhenTouched => Hides::WhenTouched,
                Hiding::Always => Hides::Always,
            },
        },
        yields: settings.panel.makes_way,
    }
}

fn name_of(stack: &Stack<OpenWindow>, known: &Known) -> String {
    let name = match (stack.windows.as_slice(), known.name()) {
        ([window], _) => return said_of(window),
        (_, Some(name)) => name,
        ([window, ..], None) => title_of(window),
        ([], None) => &stack.program,
    };

    if stack.windows.iter().any(|window| window.is_hung) {
        words::is_not_responding(name)
    } else {
        name.to_owned()
    }
}

fn said_of(window: &OpenWindow) -> String {
    let title = title_of(window);

    if window.is_hung {
        words::is_not_responding(title)
    } else {
        title.to_owned()
    }
}

fn title_of(window: &OpenWindow) -> &str {
    first_said(&window.title, &window.app_id)
}

fn first_said<'a>(title: &'a str, app_id: &'a str) -> &'a str {
    [title, app_id]
        .into_iter()
        .map(str::trim)
        .find(|name| !name.is_empty())
        .unwrap_or(words::untitled())
}

fn dress_of(settings: &Settings) -> Dress {
    Dress {
        theme: settings.icons.theme.clone(),
        folders: settings.folders(),
        is_on_dark: settings.appearance == Appearance::Dark,
        accent: Some(settings.accent_on_dark()),
    }
}

fn main() -> ExitCode {
    if let Some(made) = vde_picture::makes_pictures(&vde_toolkit::render::Pages) {
        return made;
    }

    vde_toolkit::config::speak();
    vde_core::outcome("vde-panel", done())
}

fn done() -> Result<()> {
    let ready = Ready::new()?;
    let crew = Crew::default();
    let memory = Memory::default();

    let tuner = Tuner::keeping(
        ready.settings().sound.clone(),
        ready.settings().ease.hearing.is_mono,
    )
    .inspect_err(|error| eprintln!("vde-panel: sound is not tuned: {error}"))
    .ok()
    .map(Arc::new);

    let were_open = Arc::new(WereOpen::kept());
    let lights = Lights::watched(|| {
        let here = screens_here().unwrap_or_default().into_iter();

        here.filter(|screen| screen.is_on)
            .map(|screen| screen.name)
            .collect()
    });
    let of_emblems = crew.clone();
    let emblems = Emblems::watched(move |of| of_emblems.tell_all(&of.into()));

    let of_tallies = crew.clone();
    let told = Tallies::watched(move || of_tallies.tell_all(&Message::Tallied));

    knobs::watch(crew.clone());
    watch_for_the_menu(crew.clone());

    loop {
        let settings = ready.settings().as_ref().clone();

        if settings.panel.is_everywhere {
            let (crew, emblems) = (crew.clone(), emblems.clone());
            let (memory, told) = (memory.clone(), told.clone());
            let (tuner, lights) = (tuner.clone(), lights.clone());
            let were_open = Arc::clone(&were_open);

            vde_toolkit::run_on_each_named_screen(move |screen| {
                let sources = Sources::new()
                    .inspect_err(|error| eprintln!("vde-panel: {error}"))
                    .ok();

                Panel {
                    memory: memory.clone(),
                    told: told.clone(),
                    tuner: tuner.clone(),
                    were_open: Some(Arc::clone(&were_open)),
                    lights: Some(lights.clone()),
                    ..Panel::new(
                        settings.clone(),
                        crew.clone(),
                        screen,
                        sources,
                        Some(emblems.clone()),
                    )
                }
            })?;
        } else {
            let missing = settings
                .panel
                .screen
                .clone()
                .filter(|screen| !ready.has_screen(screen));

            let is_bound = settings.panel.screen.is_some() && missing.is_none();
            let ended = ready.run(Panel {
                missing,
                memory: memory.clone(),
                told: told.clone(),
                tuner: tuner.clone(),
                were_open: Some(Arc::clone(&were_open)),
                lights: Some(lights.clone()),
                ..Panel::new(
                    settings,
                    crew.clone(),
                    None,
                    Some(Sources::new()?),
                    Some(emblems.clone()),
                )
            });

            match ended {
                Err(vde_toolkit::Error::ScreenGone { .. }) if is_bound => {}
                ended => ended?,
            }
        }
    }
}

fn watch_for_the_menu(crew: Crew<Message>) {
    thread::spawn(move || {
        let Ok(mut summons) = Summons::awaited(&[Choosing::FromAMenu]) else {
            return;
        };

        while summons.wait().is_ok() {
            crew.tell_the_one_on(summons.screen(), Message::OpenTheMenu);
        }
    });
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use jiff::civil::{Weekday, date};
    use vde_connections::{bluetooth, network};
    use vde_core::{Edge, Key, KeyEvent, Modifiers};
    use vde_dates::Dates;
    use vde_status::{Answer, Asking, Bluetooth, Emblem, Lock, Nearby, Question, Told};
    use vde_toolkit::{
        App, Desk, Docked, Element, Film, Offscreen, Place,
        config::{Buttons, Part, Settings, WeekBegins},
        wayland::{Pointed, PointerButton, StuckKeys, Touched},
        widgets::{Measure, Shape},
    };

    use super::{Crew, Message, Panel, first_said, place_for, quick};

    const A_BELL: &str = "3 missed notifications";

    fn a_bar_with_three_programs() -> Offscreen<Panel> {
        let mut settings = Settings::default();

        settings.panel.put_away.clear();

        let mut panel = Panel::new(settings.clone(), Crew::default(), None, None, None);

        panel.shelf.learn(
            ["Parley", "Cloud", "Jukebox"]
                .map(|name| Emblem {
                    key: name.to_owned(),
                    id: name.to_owned(),
                    name: name.to_owned(),
                    ..Emblem::default()
                })
                .into(),
        );

        let mut bar = Offscreen::of(panel, &settings, Measure::like(1.0, 8.0, 17.0));

        bar.is_sized(900, 48);
        bar
    }

    fn middle_of(bar: &Offscreen<Panel>, told: &str) -> (f64, f64) {
        let at = bar.lies_at(told).unwrap();

        (
            f64::from(at.x + at.width / 2.0),
            f64::from(at.y + at.height / 2.0),
        )
    }

    #[test]
    fn an_icon_is_dragged_onto_the_arrow_that_comes_for_it_and_back_out() {
        const ARROW: &str = "Show hidden icons";
        const OPEN_ARROW: &str = "Hide icons";

        let mut bar = a_bar_with_three_programs();
        let at = |bar: &mut Offscreen<Panel>, (x, y)| bar.points(Pointed::Moved { x, y });
        let behind = |bar: &Offscreen<Panel>| bar.app().taskbar().put_away.clone();

        assert!(bar.lies_at(ARROW).is_none());

        let (x, y) = middle_of(&bar, "Cloud");

        at(&mut bar, (x, y));
        bar.points(Pointed::Pressed {
            button: PointerButton::Left,
            at: 0,
        });
        at(&mut bar, (x - 10.0, y));

        assert!(bar.lies_at(ARROW).is_some());
        assert!(behind(&bar).is_empty());

        let onto_the_arrow = middle_of(&bar, ARROW);

        at(&mut bar, onto_the_arrow);

        assert_eq!(behind(&bar), ["Cloud"]);
        assert!(middle_of(&bar, "Cloud").0 < middle_of(&bar, OPEN_ARROW).0);

        let beside_the_last = middle_of(&bar, "Jukebox");

        at(&mut bar, (beside_the_last.0 + 10.0, beside_the_last.1));

        assert!(behind(&bar).is_empty());
        assert_eq!(
            bar.app().taskbar().icon_order,
            ["Parley", "Jukebox", "Cloud"]
        );
    }

    #[test]
    fn a_finger_carries_an_icon_behind_the_arrow_and_a_tap_only_presses_it() {
        const ARROW: &str = "Show hidden icons";

        let mut bar = a_bar_with_three_programs();

        let (x, y) = middle_of(&bar, "Cloud");

        bar.feels(Touched::Down { id: 1, x, y, at: 0 });
        bar.feels(Touched::Moved {
            id: 1,
            x: x - 3.0,
            y,
        });

        assert!(bar.app().dragged.is_none());

        bar.feels(Touched::Moved {
            id: 1,
            x: x - 10.0,
            y,
        });

        let (x, y) = middle_of(&bar, ARROW);

        bar.feels(Touched::Moved { id: 1, x, y });

        assert_eq!(bar.app().taskbar().put_away, ["Cloud"]);

        bar.feels(Touched::Up { id: 1 });

        assert!(bar.app().dragged.is_none());

        let (x, y) = middle_of(&bar, "Parley");

        bar.feels(Touched::Down {
            id: 2,
            x,
            y,
            at: 900,
        });
        bar.feels(Touched::Up { id: 2 });

        assert!(bar.app().dragged.is_none());
    }

    #[test]
    fn our_own_signs_are_carried_onto_the_arrow_and_off_it_as_those_of_programs_are() {
        const ARROW: &str = "Show hidden icons";

        for (told, id) in [
            (A_BELL, "vde:notifications"),
            ("Clipboard history (Super+V)", "vde:clipboard"),
        ] {
            let mut bar = a_bar_with_three_programs();

            bar.says(Message::Missed(crate::missed::Asked::Heard(Some(
                vde_status::Missed {
                    count: 3,
                    ..vde_status::Missed::default()
                },
            ))));

            let (x, y) = middle_of(&bar, told);

            bar.points(Pointed::Moved { x, y });
            bar.points(Pointed::Pressed {
                button: PointerButton::Left,
                at: 0,
            });
            bar.points(Pointed::Moved { x: x - 12.0, y });

            assert!(bar.app().taskbar().put_away.is_empty(), "{told}");

            let (arrow, y) = middle_of(&bar, ARROW);

            bar.points(Pointed::Moved { x: arrow, y });

            assert_eq!(bar.app().taskbar().put_away, [id]);
            assert!(
                bar.app().taskbar().icon_order.is_empty(),
                "{told} keeps its place"
            );

            bar.points(Pointed::Moved { x, y });

            assert!(bar.app().taskbar().put_away.is_empty(), "{told}");
        }
    }

    #[test]
    fn a_locked_bar_lets_none_of_our_own_signs_be_dragged() {
        let mut bar = a_bar_with_three_programs();

        bar.app_mut().settings.panel.is_locked = true;
        bar.says(Message::Tallied);

        let (x, y) = middle_of(&bar, "Clipboard history (Super+V)");

        bar.points(Pointed::Moved { x, y });
        bar.points(Pointed::Pressed {
            button: PointerButton::Left,
            at: 0,
        });
        bar.points(Pointed::Moved { x: x - 60.0, y });

        assert!(bar.app().dragged.is_none());
    }

    #[test]
    fn the_bell_would_take_a_card_that_is_held_over_it_once_notifications_are_there() {
        let mut bar = a_bar_with_three_programs();

        assert!(bar.lies_at(A_BELL).is_none());

        bar.says(Message::Missed(crate::missed::Asked::Heard(Some(
            vde_status::Missed {
                count: 3,
                ..vde_status::Missed::default()
            },
        ))));

        let bell = middle_of(&bar, A_BELL);
        let program = middle_of(&bar, "Cloud");

        assert!(bar.hangs_a_card(bell));
        assert!(!bar.hangs_a_card(program));
    }

    #[test]
    fn an_answer_is_typed_into_the_centre_and_sent_by_enter() {
        let mut bar = a_bar_with_three_programs();
        let click = |bar: &mut Offscreen<Panel>, (x, y): (f64, f64)| {
            bar.points(Pointed::Moved { x, y });
            bar.points(Pointed::Pressed {
                button: PointerButton::Left,
                at: 0,
            });
            bar.points(Pointed::Released {
                button: PointerButton::Left,
            });
        };
        let typed = |bar: &mut Offscreen<Panel>, key, text: &str| {
            bar.types(&KeyEvent {
                text: text.to_owned(),
                ..KeyEvent::pressed(key, Modifiers::NONE)
            });
        };

        bar.says(Message::Missed(crate::missed::Asked::Heard(Some(
            vde_status::Missed {
                count: 1,
                notices: vec![vde_status::Notice {
                    id: 4,
                    program: "Parley".to_owned(),
                    summary: "Mira".to_owned(),
                    reply: Some("Reply to Mira".to_owned()),
                    ..vde_status::Notice::default()
                }],
                quiet_suppressed_until: 0,
            },
        ))));

        let bell = middle_of(&bar, "1 missed notification");

        click(&mut bar, bell);
        bar.says(Message::Missed(crate::missed::Asked::Write(
            4,
            "On".to_owned(),
        )));

        let (x, y) = middle_of(&bar, "Send");

        click(&mut bar, (x - 100.0, y));
        typed(&mut bar, Key::Letter('x'), "x");

        assert!(bar.lies_at("Send").is_some());

        typed(&mut bar, Key::Enter, "\r");

        assert!(bar.lies_at("Send").is_none());
    }

    #[test]
    fn a_locked_bar_lets_no_icon_be_dragged() {
        let mut bar = a_bar_with_three_programs();

        bar.app_mut().settings.panel.is_locked = true;
        bar.says(Message::Tallied);

        let (x, y) = middle_of(&bar, "Cloud");

        bar.points(Pointed::Moved { x, y });
        bar.points(Pointed::Pressed {
            button: PointerButton::Left,
            at: 0,
        });
        bar.points(Pointed::Moved { x: x - 60.0, y });

        assert!(bar.app().dragged.is_none());
    }

    #[test]
    fn a_window_without_a_title_is_named_after_its_program() {
        assert_eq!(first_said("Notes", "org.example.editor"), "Notes");
        assert_eq!(first_said(" ", "org.example.editor"), "org.example.editor");
        assert_eq!(first_said("", ""), "Untitled");
    }

    #[test]
    fn an_upright_panel_is_slim_whatever_its_windows_are_shown_by() {
        let thickness = |edge, buttons| {
            let mut settings = Settings::default();

            settings.panel.edge = edge;
            settings.panel.buttons = buttons;

            match place_for(&settings) {
                Place::Panel { thickness, .. } => thickness,
                _ => 0,
            }
        };

        assert_eq!(thickness(Edge::Bottom, Buttons::Names), 44);
        assert_eq!(thickness(Edge::Left, Buttons::Icons), 44);
        assert_eq!(thickness(Edge::Left, Buttons::Names), 44);
    }

    #[test]
    fn a_double_click_begins_an_app_once() {
        let mut panel = Panel::new(Settings::default(), Crew::default(), None, None, None);

        assert!(!panel.was_begun_just_now("files"));
        assert!(panel.was_begun_just_now("files"));
        assert!(!panel.was_begun_just_now("editor"));
        assert!(!panel.was_begun_just_now("files"));
    }

    #[test]
    fn a_page_is_gone_to_and_back_from_and_escape_leaves_a_password_first() {
        let mut panel = Panel::new(Settings::default(), Crew::default(), None, None, None);
        let mut desk = Desk::default();
        let turn_to = |page| Message::Quick(quick::Asked::Go(page));

        panel.leaf_turned(quick::NAME, true, &mut desk);
        panel.update(turn_to(super::Page::Wifi), &mut desk);

        assert_eq!(panel.page(), "wifi");

        let back = panel.backs_out(quick::NAME).unwrap();

        panel.update(back, &mut desk);

        assert_eq!(panel.page(), "home");
        assert!(panel.backs_out(quick::NAME).is_none());

        panel.update(turn_to(super::Page::Wifi), &mut desk);

        let cabin = Nearby::unknown("Cabin", 80, Lock::Password);

        panel.update(
            Message::Network(network::Asked::Join(Box::new(cabin))),
            &mut desk,
        );

        let left = panel.backs_out(quick::NAME).unwrap();

        panel.update(left, &mut desk);

        assert_eq!(panel.page(), "wifi");

        panel.update(turn_to(super::Page::Home), &mut desk);

        assert_eq!(panel.page(), "home");

        panel.update(turn_to(super::Page::Power), &mut desk);
        panel.leaf_turned(quick::NAME, false, &mut desk);

        assert_eq!(panel.page(), "home");
    }

    #[test]
    fn the_clock_is_on_the_bar_whatever_order_was_saved_until_it_is_taken_off() {
        for parts in [vec![], vec![Part::Signs], vec![Part::Day, Part::Start]] {
            let mut settings = Settings::default();

            settings.panel.parts = parts.clone();

            let mut panel = Panel::new(settings, Crew::default(), None, None, None);
            let has_a_clock = |panel: &Panel| {
                panel
                    .bar()
                    .parts
                    .iter()
                    .any(|part| matches!(part, Docked::Half(half) if half.key == "clock"))
            };

            assert!(has_a_clock(&panel), "{parts:?}");

            panel.settings.panel.removes(Part::Time);

            assert!(!has_a_clock(&panel), "{parts:?}");
        }
    }

    #[test]
    fn the_keyboard_and_the_clipboard_stand_after_the_icons_of_programs() {
        let small_ones = |parts: Vec<Part>| {
            let mut settings = Settings::default();

            settings.keyboard.layout = Some("us,it".to_owned());
            settings.panel.parts = parts;
            settings.panel.put_away.clear();

            let mut panel = Panel::new(settings, Crew::default(), None, None, None);
            let chat = Emblem {
                key: "chat".to_owned(),
                id: "chat".to_owned(),
                ..Emblem::default()
            };

            panel.shelf.learn(vec![chat]);

            panel
                .bar()
                .parts
                .into_iter()
                .filter_map(|part| match part {
                    Docked::Small(small) => Some(small.key),
                    _ => None,
                })
                .collect::<Vec<String>>()
        };

        assert_eq!(
            small_ones(vec![Part::Clipboard, Part::Keyboard, Part::Signs]),
            ["chat", "clipboard", "keyboard"]
        );
        assert_eq!(
            small_ones(vec![Part::Keyboard, Part::Clipboard, Part::Signs]),
            ["chat", "keyboard", "clipboard"]
        );
        assert_eq!(
            small_ones(vec![Part::Keyboard, Part::Space, Part::Signs]),
            ["keyboard", "chat"]
        );
    }

    #[test]
    fn a_panel_without_signs_refuses_a_bluetooth_question_and_closing_the_leaf_refuses_too() {
        let mut settings = Settings::default();

        settings.panel.removes(Part::Status);

        let mut panel = Panel::new(settings, Crew::default(), None, None, None);
        let mut desk = Desk::default();

        let mut bluetooth = Bluetooth::default();

        bluetooth.is_on = true;

        panel.update(
            Message::Bluetooth(bluetooth::Asked::Heard(Told::State(Some(
                bluetooth.clone(),
            )))),
            &mut desk,
        );

        let (question, heard) = Question::asked(Some("Phone".to_owned()), Asking::Join);

        panel.update(
            Message::Bluetooth(bluetooth::Asked::Heard(Told::Asked(question))),
            &mut desk,
        );

        assert_eq!(heard.try_recv(), Ok(Answer::No));

        let mut shown = Panel::new(Settings::default(), Crew::default(), None, None, None);

        shown.update(
            Message::Bluetooth(bluetooth::Asked::Heard(Told::State(Some(bluetooth)))),
            &mut desk,
        );

        let (question, heard) = Question::asked(Some("Phone".to_owned()), Asking::Join);

        shown.update(
            Message::Bluetooth(bluetooth::Asked::Heard(Told::Asked(question))),
            &mut desk,
        );

        assert!(shown.can_show_bluetooth());
        assert!(heard.try_recv().is_err());

        shown.quick.go(super::Page::Bluetooth);
        shown.leaf_turned(quick::NAME, true, &mut desk);

        assert!(heard.try_recv().is_err());

        shown.leaf_turned(quick::NAME, false, &mut desk);

        assert_eq!(heard.try_recv(), Ok(Answer::No));
    }

    #[test]
    fn a_new_minute_changes_the_time_alone_and_a_bar_at_rest_asks_for_no_picture() {
        let settings = Settings::default();
        let panel = Panel::new(settings.clone(), Crew::default(), None, None, None);

        let mut bar = Offscreen::of(panel, &settings, Measure::like(1.0, 8.0, 17.0));
        let mut film = Film::of(&settings.motion);

        bar.is_sized(900, 44);
        bar.says(Message::Told("2027-01-02T14:32[UTC]".parse().unwrap()));
        bar.rests(&mut film);

        let (before, goes_on) = bar.goes_on(&mut film, Duration::from_secs(1));

        assert!(!goes_on);

        bar.says(Message::Told("2027-01-02T14:33[UTC]".parse().unwrap()));
        bar.rests(&mut film);

        let (after, goes_on) = bar.goes_on(&mut film, Duration::from_secs(1));
        let changed: Vec<&Shape> = after
            .iter()
            .zip(&before)
            .filter(|(new, old)| new != old)
            .map(|(new, _)| new)
            .collect();

        assert!(!goes_on);
        assert_eq!(after.len(), before.len());
        assert!(
            matches!(changed[..], [Shape::Text { text, .. }] if text.contains("33")),
            "{changed:?}"
        );
    }

    #[test]
    fn the_clock_is_drawn_once_while_the_panel_changes_its_width() {
        let settings = Settings::default();
        let panel = Panel::new(settings.clone(), Crew::default(), None, None, None);

        let mut bar = Offscreen::of(panel, &settings, Measure::like(1.0, 8.0, 17.0));
        let mut film = Film::of(&settings.motion);
        let time = bar.app().dates.time(bar.app().now.time());

        bar.is_sized(900, 48);
        bar.rests(&mut film);

        let clocks_in = |shapes: &[Shape]| {
            shapes
                .iter()
                .filter(|shape| matches!(shape, Shape::Text { text, .. } if text == &time))
                .count()
        };

        let (shapes, _) = bar.goes_on(&mut film, Duration::ZERO);

        assert_eq!(clocks_in(&shapes), 1);

        bar.says(Message::Stuck(StuckKeys {
            once: Modifiers::SHIFT,
            ..StuckKeys::default()
        }));

        for step in 0..25 {
            let (shapes, _) = bar.goes_on(&mut film, Duration::from_millis(8));

            assert_eq!(clocks_in(&shapes), 1, "after a sign arrives, step {step}");
        }

        bar.is_sized(1200, 48);

        for step in 0..25 {
            let (shapes, _) = bar.goes_on(&mut film, Duration::from_millis(8));

            assert_eq!(
                clocks_in(&shapes),
                1,
                "after widening the panel, step {step}"
            );
        }

        bar.says(Message::Stuck(StuckKeys::default()));

        for step in 0..25 {
            let (shapes, _) = bar.goes_on(&mut film, Duration::from_millis(8));

            assert_eq!(clocks_in(&shapes), 1, "after the sign leaves, step {step}");
        }
    }

    #[test]
    fn a_restarted_panel_restores_quiet_hours_suppression_from_the_service() {
        use jiff::{Timestamp, tz::TimeZone};
        use vde_toolkit::config::{Hours, OfDay, QuietHours, Weekday};

        let mut settings = Settings::default();

        settings.time.hours = Hours::TwentyFour;
        settings.notifications.quiet_hours = QuietHours {
            is_on: true,
            from: OfDay::at(22, 0),
            until: OfDay::at(7, 0),
            days: Weekday::ALL.to_vec(),
        };

        let panel = Panel::new(settings.clone(), Crew::default(), None, None, None);
        let mut bar = Offscreen::of(panel, &settings, Measure::like(1.0, 8.0, 17.0));
        let during = "2026-05-01T23:00:00Z"
            .parse::<Timestamp>()
            .unwrap()
            .to_zoned_datetime(TimeZone::UTC);
        let ends = "2026-05-02T07:00:00Z".parse::<Timestamp>().unwrap();

        bar.says(Message::Told(during));

        assert!(bar.app().is_quiet());
        assert_eq!(bar.app().quiet_about(), "Until 07:00");

        bar.says(Message::Missed(crate::missed::Asked::Heard(Some(
            vde_status::Missed {
                count: 0,
                notices: Vec::new(),
                quiet_suppressed_until: ends.as_second(),
            },
        ))));

        assert!(!bar.app().is_quiet());
        assert_eq!(bar.app().quiet_about(), "");
    }

    #[test]
    fn panel_passes_the_window_check() {
        let mut bar = a_bar_with_three_programs();

        bar.check().assert_clean();
    }

    #[test]
    fn changing_the_first_day_of_the_week_turns_the_calendar_at_once() {
        let mut settings = Settings::default();

        settings.time.week_begins = WeekBegins::Monday;

        let mut panel = Panel::new(settings.clone(), Crew::default(), None, None, None);
        let mut desk = Desk::default();

        panel.settled(&settings, &mut desk);

        assert_eq!(panel.dates.begins_on(), Weekday::Monday);

        let calendar_week = |panel: &Panel| {
            let Element::Several(_, parts) = panel.calendar.view(date(2027, 1, 1), panel.dates)
            else {
                panic!("calendar is a column");
            };

            parts
                .into_iter()
                .find_map(|part| match part {
                    Element::Month(calendar) => Some(calendar.dates.week()),
                    _ => None,
                })
                .unwrap()
        };

        assert_eq!(calendar_week(&panel)[0], "Mo");

        settings.time.week_begins = WeekBegins::Sunday;
        panel.settled(&settings, &mut desk);

        assert_eq!(panel.dates.begins_on(), Weekday::Sunday);
        assert_eq!(calendar_week(&panel)[0], "Su");

        settings.time.week_begins = WeekBegins::Saturday;
        panel.settled(&settings, &mut desk);

        assert_eq!(panel.dates.begins_on(), Weekday::Saturday);
        assert_eq!(calendar_week(&panel)[0], "Sa");

        settings.time.week_begins = WeekBegins::Language;
        panel.settled(&settings, &mut desk);

        assert_eq!(
            panel.dates.begins_on(),
            Dates::of_the_person(settings.time.hours).begins_on()
        );
    }

    #[test]
    fn panel_phone_quick_settings_pass_the_window_check() {
        use vde_phones_client::{
            Battery as PhoneBattery, Device as PhoneDevice, DeviceKey, DeviceKind, Powers, State,
        };

        let sample_phones = State {
            devices: vec![
                PhoneDevice {
                    key: DeviceKey([1; 32]),
                    name: "Pixel 9".to_owned(),
                    remote_name: "Pixel 9".to_owned(),
                    kind: DeviceKind::Phone,
                    system: "Android 15".to_owned(),
                    version: "0.1.0".to_owned(),
                    is_near: true,
                    has_introduced: true,
                    battery: Some(PhoneBattery {
                        percent: 72,
                        is_charging: true,
                    }),
                    may: Powers::DEFAULT_MAY,
                    can: Powers::ALL,
                    allows: Powers::ALL,
                    sends_clipboard: false,
                    last_used_secs: 200,
                },
                PhoneDevice {
                    key: DeviceKey([2; 32]),
                    name: "Harbour Tablet".to_owned(),
                    remote_name: "Harbour Tablet".to_owned(),
                    kind: DeviceKind::Tablet,
                    system: "Android 15".to_owned(),
                    version: "0.1.0".to_owned(),
                    is_near: false,
                    has_introduced: true,
                    battery: None,
                    may: Powers::DEFAULT_MAY,
                    can: Powers::ALL,
                    allows: Powers::ALL,
                    sends_clipboard: false,
                    last_used_secs: 0,
                },
            ],
            ..State::default()
        };

        let mut bar = a_bar_with_three_programs();

        bar.says(Message::Phones(crate::phones::Asked::Heard(Some(
            sample_phones,
        ))));
        bar.raises(quick::NAME);
        bar.check().assert_clean();

        bar.says(Message::Quick(quick::Asked::Go(quick::Page::Phone)));
        bar.check().assert_clean();
    }
}
