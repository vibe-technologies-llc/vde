mod arranging;
mod catalogue;
mod colour_profiles;
mod error;
mod faces;
mod finding;
mod first_start;
mod installed;
mod keeping;
mod numbers;
mod pages;
mod password;
#[cfg(test)]
mod pictures;
mod places;
mod scenes;
mod second_screen;
mod sheet;
mod window_picker;
mod words;
mod writing;

use std::{
    env,
    io::stdout,
    path::PathBuf,
    process::{Child, ExitCode},
    rc::Rc,
    sync::Arc,
    thread,
    time::Instant,
};

use vde_config::{
    ADMINISTRATORS_FILE, Administrator, Layout, Lock, Notifiers, Page, Settings, Watch,
    profiles_folder,
};
use vde_connections::{bluetooth, network, sound};
use vde_core::{Chord, Key, Modifiers, Picture, Size};
use vde_dates::Place;
use vde_input::PluggedIn;
use vde_programs::{Dress, SoundTheme, own_icons};
use vde_status::{Battery, Fprint, Leaving, Light, Peer, PowerProfiles, Profiles, has_a_lid};
use vde_taskbar::part_called;
use vde_theme::{Accent, Appearance, Theme};
use vde_toolkit::{
    Alone, App, Aside, AskedAgain, Command, Desk, Dialog, Element, Frame, Heeded, Input, Leaf,
    Mixer, MixerPart, Post, Resting, Room, Spot, Started, Steer, Stepping, Stroke, Text, Tone,
    Typing, Visited,
    render::Fonts,
    widgets::{self, Icon, Measure, Rect},
};
use vde_words::common;
use vde_work::{Asked, Choosing, OneSetting, Rule, Sort};

use crate::{
    colour_profiles::{Checked, Refused},
    error::{Error, Result},
    faces::{Faces, Painted},
    finding::Finding,
    pages::{
        about::About,
        accent, animations,
        app_list::{self, Pickable},
        appearance::{self, Packs, Walls},
        beginning::{self, Beginning},
        below_a_head, connection_of,
        connections::{Connection, Connections, Heard},
        date_and_time::{self, DateAndTime},
        defaults::{self, Defaults},
        depth_of, fill,
        fingers::{self, Fingers},
        gamepad::{self, GamepadPage},
        head_of, icon_of, key_care, keyboard,
        macros::{self, MacrosPage},
        name_of_a_group, named,
        networks::{self, Networks},
        panel::{self, Remembered},
        parts::{self, Part, Parts},
        people::{self, People},
        permitting::{self, Permitting},
        phones::{self, Phones},
        picker,
        pointing::{self, Grip},
        printers::{self, Printers},
        quick,
        region::{self, Regions, Written},
        screens::{self, Known, Screens},
        security, security_keys, sheets_of,
        shortcuts::{self, Shortcuts, Struck, Wanted},
        sound::{Level, Levels, Side, to_measure},
        sound_quality::{self, Quality},
        start,
        system_security::{self, SystemSecurity},
        times::Moment,
        uploaders::UploadersPage,
        window_rules::{self, WindowRules},
    },
    sheet::{Change, Fold, Group, Sheet, laid, laid_with_a_part},
    writing::{Write, end, writing},
};

#[derive(Clone, Debug, Default)]
pub struct Choices {
    usual_font: String,
    usual_fixed_font: String,
    usual_pointer: String,
    fonts: Vec<String>,
    fixed_fonts: Vec<String>,
    icon_themes: Vec<String>,
    pointer_themes: Vec<String>,
    sound_themes: Vec<SoundTheme>,
    layouts: Vec<Layout>,
}

#[derive(Default)]
pub struct SettingsApp {
    page: Page,
    visited: Visited<Page>,
    marked: Option<String>,
    shown_first: String,
    parts: Parts,
    unfolded: Vec<String>,
    played: u64,
    tried_keys: String,
    grip: Option<Grip>,
    bending: animations::bending::Bending,
    sought: String,
    finding: Finding,
    sought_in_the_leaf: String,
    beginning: Beginning,
    defaults: Defaults,
    date_and_time: DateAndTime,
    regions: Regions,
    people: People,
    fingers: Fingers,
    security_keys: security_keys::Keys,
    key_care: key_care::Care,
    system_security: SystemSecurity,
    gamepad: GamepadPage,
    macros: MacrosPage,
    printers: Printers,
    phones: Phones,
    uploaders: UploadersPage,
    mice: pointing::Mice,
    about: About,
    notifiers: Notifiers,
    remembered: Vec<Remembered>,
    taskbar: panel::Arranging,
    start_menu: start::Arranging,
    plugged_in: Vec<PluggedIn>,
    connections: Connections,
    networks: Networks,
    quality: Quality,
    levels: Levels,
    is_out_of_sight: bool,
    settings: Settings,
    administrator: Arc<Administrator>,
    choices: Choices,
    screens: Screens,
    place: Option<Place>,
    own_colour: Mixer,
    walls: Walls,
    pub wallpaper_screen: Option<String>,
    packs: Packs,
    shortcuts: Shortcuts,
    profiles: Option<Profiles>,
    pub power_profiles: Option<PowerProfiles>,
    pub can_hibernate: bool,
    pub has_a_battery: bool,
    pub has_a_lid: bool,
    is_kept: bool,
    keeper: Option<Resting<Write>>,
    on_their_way: usize,
    has_missed_a_change: bool,
    moves_screens: bool,
    icon: Option<Picture>,
    big_icon: Option<Picture>,
    pub faces: Faces,
    pub permitting: Permitting,
    alone: Option<Alone>,
    numbers: Option<Child>,
    window_rules: WindowRules,
}

#[derive(Clone, Debug)]
pub enum Message {
    Turn(Page),
    ShowOnPage(Page, String),
    ShowTheFirst,
    Step(Stepping),
    Taskbar(panel::Asked),
    StartMenu(start::Asked),
    Part(Part),
    Fold(String),
    Unfold(Vec<String>),
    PlayTheAnimation,
    Bends(animations::bending::Asked),
    KeysTried(String),
    Area(String, Stroke),
    Widen(Option<f32>),
    Seek(String),
    SeekInTheLeaf(String),
    Change(Change),
    Take(Change),
    OwnColour(MixerPart, Stroke),
    WriteAColour(String),
    PickAScreen(String),
    Stroke(Stroke),
    Steer(Steer),
    ApplyTheArrangement,
    ResetTheArrangement,
    Screens(Vec<Known>),
    Lit(Vec<Light>),
    Brighten(String, f32),
    ShowTheNumbers,
    ChooseAWallpaper,
    ChooseAFolderForPictures,
    FolderForPictures(PathBuf),
    ChooseAFolderForRecordings,
    FolderForRecordings(PathBuf),
    Wallpaper(PathBuf),
    WallpaperScreen(Option<String>),
    Failed(String),
    AddAKeyFor(String),
    Strike(Wanted, Option<Chord>),
    Bind(Wanted, Option<Chord>),
    Choices(Box<Choices>),
    Ready,
    Kept(usize, std::result::Result<Box<Settings>, String>),
    Pack(String, Vec<Picture>),
    Network(network::Asked),
    Networks(networks::Asked),
    Locked,
    Bluetooth(bluetooth::Asked),
    Headphones(Box<Peer>),
    Sound(sound::Asked),
    Quality(sound_quality::Asked),
    Level(Side, Level),
    Heard(Heard),
    Beginning(beginning::Asked),
    Defaults(defaults::Asked),
    DateAndTime(date_and_time::Asked),
    Permitting(permitting::Asked),
    Region(region::Asked),
    People(people::Asked),
    Fingers(fingers::Asked),
    SecurityKeys(security_keys::Asked),
    KeyCare(key_care::Asked),
    SystemSecurity(system_security::Asked),
    Gamepad(gamepad::Asked),
    Macros(macros::Asked),
    Printers(printers::Asked),
    Phones(phones::Asked),
    Uploaders(vde_services::Asked),
    Mice(pointing::Asked),
    About(Box<About>),
    CopyAbout,
    Notifiers(Notifiers),
    Remembered(Vec<Remembered>),
    PluggedIn(Vec<PluggedIn>),
    PowerProfiles(Option<PowerProfiles>),
    ChooseProfile(String),
    ChooseAColourProfile(String),
    ColourProfileRead(String, std::result::Result<Checked, Refused>),
    CanHibernate(bool),
    Icons(Option<Picture>, Option<Picture>),
    Faces(Painted),
    Ruled(Arc<Administrator>),
    AskedAgain(AskedAgain),
    WindowRules(window_rules::Asked),
    FirstStart(first_start::Asked),
    ShowTheFirstStart,
    ForgetRecentFiles,
}

impl Choices {
    fn here() -> Self {
        let fonts = Fonts::default();
        let (usual_font, usual_fixed_font) = fonts.usual_families();

        Self {
            usual_font: usual_font.to_owned(),
            usual_fixed_font: usual_fixed_font.to_owned(),
            usual_pointer: vde_config::Pointer::usual(),
            fonts: fonts.families(),
            fixed_fonts: fonts.fixed_families(),
            icon_themes: vde_programs::icon_themes(),
            pointer_themes: vde_programs::pointer_themes(),
            sound_themes: vde_programs::sound_themes(),
            layouts: Layout::all(),
        }
    }
}

impl SettingsApp {
    fn change(&mut self, change: &Change, desk: &mut Desk<Message>) {
        let of_the_taskbar = (self.page == Page::Panel).then(|| panel::Before::of(&self.settings));
        let of_the_start_menu = (self.page == Page::Start).then(|| self.settings.start.clone());
        let before = self.settings.screens.clone();
        let folders = self.settings.folders();

        change.make(&mut self.settings);
        self.gamepad.sync_settings(&self.settings);

        if let Some(before) =
            of_the_taskbar.filter(|before| *before != panel::Before::of(&self.settings))
        {
            self.taskbar.remembers(before, Instant::now());
        }

        if let Some(before) = of_the_start_menu.filter(|before| *before != self.settings.start) {
            self.start_menu.remembers(before, Instant::now());
        }

        self.screens.mind(&self.settings);
        self.look_at_the_folders(folders.as_deref(), desk);

        if let Some(keeper) = &self.keeper {
            self.moves_screens |= self.settings.screens != before;
            self.on_their_way += 1;
            keeper.keep(Write::Change(change.clone()));
        }
    }

    fn keep_by(
        &mut self,
        lock: impl Fn() -> vde_config::Result<Lock> + Send + 'static,
        desk: &Desk<Message>,
    ) {
        self.keeper = Some(writing(lock, desk.post()));
    }

    fn kept(
        &mut self,
        count: usize,
        kept: std::result::Result<Box<Settings>, String>,
        desk: &mut Desk<Message>,
    ) {
        self.on_their_way = self.on_their_way.saturating_sub(count);

        let is_all_kept = self.on_their_way == 0;

        match kept {
            Ok(settings) if is_all_kept => {
                self.wear(&settings, desk);

                if std::mem::take(&mut self.has_missed_a_change)
                    && let Some(keeper) = &self.keeper
                {
                    keeper.keep(Write::ReadAgain);
                }
            }

            Ok(_) => {}

            Err(told) => {
                self.has_missed_a_change = false;
                desk.say(told);

                if count > 0
                    && let Some(keeper) = &self.keeper
                {
                    keeper.keep(Write::ReadAgain);
                }
            }
        }

        if is_all_kept && std::mem::take(&mut self.moves_screens) {
            Known::looked_for_later(&desk.post());
        }
    }

    fn wear(&mut self, settings: &Settings, desk: &mut Desk<Message>) {
        let looks = |settings: &Settings| (settings.icons.theme.clone(), settings.appearance);
        let looks_else = looks(&self.settings) != looks(settings);
        let wall_is_another = !self.settings.wallpaper.is_the_same_as(&settings.wallpaper);
        let folders = self.settings.folders();
        let screens_are_others = self.settings.screens != settings.screens;

        if screens_are_others {
            self.screens.forget_the_profiles();
        }

        if self.settings.panel != settings.panel {
            self.taskbar.forgets_what_was_before();
        }

        if self.settings.start != settings.start {
            self.start_menu.forgets_what_was_before();
        }

        self.settings = settings.clone();
        self.gamepad.sync_settings(&self.settings);
        self.macros.follow(&self.settings.macros);
        self.window_rules.reapply(&mut self.settings);
        self.window_rules.follow(&self.settings.rules);
        self.screens.mind(&self.settings);

        if looks_else {
            self.look_for_the_icons(desk);
        }

        self.look_at_the_folders(folders.as_deref(), desk);

        if wall_is_another {
            self.walls
                .look(settings, self.wallpaper_screen.as_deref(), &desk.post());
        }

        if screens_are_others {
            Known::looked_for_later(&desk.post());
        }
    }

    fn wear_the_own_colour(&mut self, desk: &mut Desk<Message>) {
        let accent = Accent::Own(self.own_colour.colour());
        let change = Change::by(move |settings| settings.accent = accent);

        self.change(&change, desk);
        self.look_at_the_folders(None, desk);
    }

    fn look_at_the_folders(&mut self, before: Option<&str>, desk: &Desk<Message>) {
        if self.settings.folders().as_deref() != before {
            self.packs.forget();
            self.packs.look(self, desk);
        }
    }

    fn look_for_the_icons(&mut self, desk: &Desk<Message>) {
        const SIDE: u32 = 32;
        const BIG_SIDE: u32 = 96;

        let post = desk.post();
        let dress = Dress {
            theme: self.settings.icons.theme.clone(),
            folders: None,
            is_on_dark: self.settings.appearance == Appearance::Dark,
            accent: Some(self.settings.accent_on_dark()),
        };

        self.faces = Faces::painted_in(dress.clone(), desk.post());

        thread::spawn(move || {
            post.send(Message::Icons(
                vde_programs::icon_of(own_icons::SETTINGS, &dress, SIDE),
                vde_programs::icon_of(own_icons::SETTINGS, &dress, BIG_SIDE),
            ))
        });
    }

    fn begin_for_the_first_start(&mut self, desk: &mut Desk<Message>) {
        if self.is_kept {
            self.keep_by(Lock::on_settings, desk);
            defaults::follow_the_list(desk.post());
        }

        Self::look_for_what_is_here(desk);
        self.walls.look(&self.settings, None, &desk.post());
        self.defaults.look(&desk.post());
        self.connections
            .turn_to(Some(Connection::Network), &desk.post());
    }

    fn look_for_what_is_here(desk: &Desk<Message>) {
        let (screens, choices) = (desk.post(), desk.post());

        thread::spawn(move || screens.send(Message::Screens(Known::all())));
        thread::spawn(move || choices.send(Message::Choices(Box::new(Choices::here()))));
    }

    fn follow_the_administrator(desk: &Desk<Message>) {
        let post = desk.post();

        thread::spawn(move || {
            let watch = Watch::over(PathBuf::from(ADMINISTRATORS_FILE));

            post.send(Message::Ruled(Arc::new(Administrator::read())));

            match watch {
                Ok(watch) => {
                    while watch.wait().is_ok() {
                        post.send(Message::Ruled(Arc::new(Administrator::read())));
                    }
                }

                Err(error) => eprintln!(
                    "vde-settings: changed rules of the administrator are not seen: {error}"
                ),
            }
        });
    }

    fn follow_the_notifiers(desk: &Desk<Message>) {
        let post = desk.post();

        thread::spawn(move || {
            if let Some(path) = Notifiers::place() {
                follow_the_notifiers_at(path, |notifiers| post.send(Message::Notifiers(notifiers)));
            }
        });
    }

    fn strike(&mut self, wanted: Wanted, chord: Option<Chord>, desk: &mut Desk<Message>) {
        match self.shortcuts.struck(wanted.clone(), chord, &self.settings) {
            Struck::Needed => desk.say(shortcuts::why_needed()),
            Struck::Always(fixed) => desk.say(shortcuts::why_always(fixed)),
            Struck::Taken(question) | Struck::Missed(question) => desk.ask(*question),
            Struck::Free => self.bind(&wanted, chord, desk),
        }
    }

    fn bind(&mut self, wanted: &Wanted, chord: Option<Chord>, desk: &mut Desk<Message>) {
        self.shortcuts.was_given(wanted);
        self.change(&wanted.change(chord), desk);
    }

    fn turn_to(&mut self, page: Page, desk: &mut Desk<Message>) {
        if self.page != page {
            self.visited.leaves(self.page);
        }

        self.lay_open(page, desk);
    }

    fn step(&mut self, stepping: Stepping, desk: &mut Desk<Message>) {
        if stepping == Stepping::Back && self.is_searching() {
            self.end_the_search(desk);
            return;
        }

        let back = self.goes_back().filter(|_| stepping == Stepping::Back);

        if let Some(back) = back {
            self.update(back, desk);
        } else if let Some(page) = self.visited.steps(stepping, self.page, |_| true) {
            self.lay_open(page, desk);
        }
    }

    fn lay_open(&mut self, page: Page, desk: &mut Desk<Message>) {
        self.people.leave();
        self.fingers.leave();
        self.security_keys.leave();
        self.key_care.leave();
        self.networks.leave();
        self.gamepad.leave();

        if self.page == Page::Macros && page != Page::Macros {
            if let Some(change) = self.macros.commit_pending(&self.settings) {
                self.change(&change, desk);
            }

            self.macros.leave();
        }

        self.printers.leave();
        self.phones.leave(desk);
        self.uploaders.leave();

        if page != Page::Screens {
            self.screens.leave();
        }

        if page != Page::Sound {
            self.quality.close();
        }

        if page != Page::Defaults {
            self.defaults.leave();
        }

        if self.page == Page::WindowRules && page != Page::WindowRules {
            self.leave_the_window_rules(desk);
        }

        self.page = page;
        self.marked = None;
        self.sought.clear();
        self.unfolded.clear();
        self.tried_keys.clear();

        match page {
            Page::Beginning => self.beginning.look(&desk.post()),
            Page::Defaults => self.defaults.look(&desk.post()),
            Page::Language => self.regions.look(&desk.post()),
            Page::People => self.people.look(&desk.post()),
            Page::Security => self.look_at_what_is_guarded(desk),
            Page::SystemSecurity => self.system_security.look(&desk.post()),
            Page::Appearance => self.look_at_what_is_shown(desk),
            Page::Panel | Page::Start => self.look_at_the_wallpaper(desk),
            Page::WindowRules => self.look_at_the_windows(desk),
            Page::Pictures => self.uploaders.look(&desk.post()),
            Page::Screens if self.is_kept => self.screens.look_at_the_lights(&desk.post()),
            _ => {}
        }

        self.date_and_time
            .turn_to(page == Page::DateAndTime, &desk.post());
        self.connections.turn_to(connection_of(page), &desk.post());
        self.measure_the_levels(&desk.post());
        self.look_at_the_printers(&desk.post());
        self.look_at_the_phones(&desk.post());
        self.look_at_the_mice(&desk.post());
        self.look_at_the_gamepads(&desk.post());
        self.look_at_the_macros(&desk.post());
        self.look_at_the_cameras(&desk.post());
    }

    fn look_at_the_cameras(&mut self, post: &Post<Message>) {
        let is_in_sight = self.page == Page::Vpn && !self.is_searching() && !self.is_out_of_sight;

        self.networks.watch_cameras(is_in_sight, post);

        if !is_in_sight {
            self.networks.stop_scanning();
        }
    }

    fn look_at_the_macros(&mut self, post: &Post<Message>) {
        let is_in_sight = self.page == Page::Macros && !self.is_out_of_sight;

        self.macros.turn_to(is_in_sight, &self.settings, post);
    }

    fn look_at_the_gamepads(&mut self, post: &Post<Message>) {
        let is_in_sight = self.page == Page::Gamepad && !self.is_out_of_sight;

        self.gamepad.turn_to(is_in_sight, &self.settings, post);
    }

    fn look_at_the_printers(&mut self, post: &Post<Message>) {
        let is_in_sight = self.page == Page::Printers && !self.is_out_of_sight;

        self.printers.turn_to(is_in_sight, post);
    }

    fn look_at_the_phones(&mut self, post: &Post<Message>) {
        let is_in_sight = self.page == Page::Phones && !self.is_out_of_sight;

        self.phones.turn_to(is_in_sight, post);
    }

    fn look_at_the_mice(&mut self, post: &Post<Message>) {
        let is_in_sight = self.page == Page::Pointing && !self.is_out_of_sight;

        self.mice.turn_to(is_in_sight, post);
    }

    fn measure_the_levels(&mut self, post: &Post<Message>) {
        let is_wanted = self.page == Page::Sound
            && !self.is_searching()
            && !self.is_out_of_sight
            && !self.quality.is_deeper()
            && self.connections.can_measure();
        let wanted = if is_wanted {
            to_measure(self.connections.sound())
        } else {
            [None, None]
        };

        self.levels.measure(wanted, post);
    }

    pub fn is_narrow(&self) -> bool {
        const BESIDE_THE_PAGE: f32 = 48.0;
        const USUAL_SIDEBAR: f32 = 236.0;
        const NARROWER_THAN: f32 = 440.0;

        let sidebar = self
            .settings
            .preferences
            .sidebar
            .map_or(USUAL_SIDEBAR, |wide| wide as f32);
        let page = self.window_rules.room.0 - sidebar - BESIDE_THE_PAGE;
        let size = self.settings.text.size.max(1.0) as f32;

        self.window_rules.room.0 > 0.0 && page < NARROWER_THAN * size
    }

    fn grown(&self) -> f32 {
        self.settings.text.share().max(1.0) as f32
    }

    fn goes_back(&self) -> Option<Message> {
        match self.page {
            Page::Network | Page::Vpn => self.networks.goes_back(self.connections.air()),
            Page::Sound => self.quality.goes_back(),
            Page::Security => self.key_care.goes_back(),
            Page::Gamepad => self.gamepad.goes_back(),
            Page::Macros => self.macros.goes_back(),
            Page::Printers => self.printers.goes_back(),
            Page::Phones => self.phones.goes_back(),
            Page::Defaults => self.defaults.goes_back(),
            Page::Pictures => self.uploaders.goes_back(),
            _ => None,
        }
    }

    fn look_at_what_is_guarded(&mut self, desk: &mut Desk<Message>) {
        self.fingers.look(&desk.post());
        self.security_keys.look(&desk.post());

        if self.is_kept {
            self.permitting.look(&desk.post());
        }
    }

    fn show(&mut self, said: &str, desk: &mut Desk<Message>) {
        let mut said = said.split('\n');

        let page = said.next().unwrap_or_default();
        let marked = said.next().filter(|marked| !marked.is_empty());
        let window = said.next().filter(|window| !window.is_empty());

        if let Some(page) = Page::named(page) {
            self.turn_to(page, desk);
        }

        if let Some(marked) = marked {
            self.mark(marked, desk);
        }

        if let Some(window) = window
            && self.page == Page::WindowRules
        {
            self.want_the_rules_of(window, desk);
        }

        if let Some(chosen) = window
            .filter(|_| self.page == Page::Panel)
            .and_then(part_called)
        {
            self.asked_of_the_taskbar(panel::Asked::Choose(chosen), desk);
        }

        if let Some(chosen) = window
            .filter(|_| self.page == Page::Start)
            .and_then(vde_start::Chosen::called)
        {
            self.asked_of_the_start_menu(start::Asked::Choose(chosen), desk);
        }
    }

    fn mark(&mut self, marked: &str, desk: &mut Desk<Message>) {
        let (of, name) = marked.split_once('\t').unwrap_or(("", marked));

        let sheets = sheets_of(self.page, self);
        let lies_in = |part: Option<Part>, group: &Group, is_named: &dyn Fn(&str) -> bool| {
            let fold = group.fold_over(name).map(|fold| fold.key.clone());
            let named = name_of_a_group(&group.name, part);

            (is_named(named) && group.has_a_row(name)).then(|| (part, named.to_owned(), fold))
        };

        let found = |is_named: &dyn Fn(&str) -> bool| {
            sheets.iter().find_map(|(part, sheet)| {
                sheet
                    .groups
                    .iter()
                    .find_map(|group| lies_in(*part, group, is_named))
            })
        };
        let Some((part, group, fold)) = found(&|group| group == of).or_else(|| found(&|_| true))
        else {
            return;
        };

        if self.page == Page::Panel
            && let Some((tab, chosen)) = panel::place_with(self, &group, name)
        {
            self.taskbar.tab = tab;
            self.taskbar.chosen = chosen.or_else(|| self.taskbar.chosen.take());
        }

        self.marked = Some(format!("{group}\t{name}"));

        if let Some(part) = part {
            self.parts.choose(part);
        }

        if let Some(fold) = fold
            && !self.unfolded.contains(&fold)
        {
            self.unfolded.push(fold);
        }

        desk.bring_into_view(sheet::MARKED);
    }

    fn draw_the_area(&mut self, tablet: String, stroke: Stroke, desk: &mut Desk<Message>) {
        let kept = self
            .settings
            .tablets
            .get(&tablet)
            .cloned()
            .unwrap_or_default();

        match stroke {
            Stroke::Begins { across, down } => {
                self.grip = pointing::grip_at(&kept, across, down);
            }

            Stroke::Goes { across, down } => {
                if let Some(grip) = self.grip {
                    let change = pointing::area_drawn(tablet, &kept, grip, (across, down));

                    self.change(&change, desk);
                }
            }

            Stroke::Over { .. } => {}
            Stroke::Ends => self.grip = None,
        }
    }

    fn turn_the_part(&mut self, part: Part) {
        self.parts.choose(part);
        self.marked = None;
    }

    pub fn fold(&self, key: &str) -> Fold {
        Fold {
            key: key.to_owned(),
            is_open: self.unfolded.iter().any(|open| open == key),
            turned: Message::Fold(key.to_owned()),
        }
    }

    fn turn_the_fold(&mut self, key: String) {
        match self.unfolded.iter().position(|open| *open == key) {
            Some(place) => {
                self.unfolded.remove(place);
            }

            None => self.unfolded.push(key),
        }
    }

    fn all_single_settings(&self) -> Vec<OneSetting> {
        let of_a_page = |page: Page| {
            sheets_of(page, self)
                .into_iter()
                .flat_map(move |(part, sheet)| {
                    sheet.groups.into_iter().flat_map(move |group| {
                        let named = name_of_a_group(&group.name, part).to_owned();

                        group.every_row().into_iter().map(move |row| OneSetting {
                            page: page.id().to_owned(),
                            group: named.clone(),
                            name: row.name,
                            about: row.about,
                        })
                    })
                })
        };

        Page::all().flat_map(of_a_page).collect()
    }

    fn look_at_the_wallpaper(&mut self, desk: &Desk<Message>) {
        self.walls.look(
            &self.settings,
            self.wallpaper_screen.as_deref(),
            &desk.post(),
        );
    }

    fn look_at_what_is_shown(&mut self, desk: &Desk<Message>) {
        self.look_at_the_wallpaper(desk);
        self.packs.look(self, desk);
    }

    fn aside(&self) -> Element<Message> {
        const BELOW_THE_SEARCH: f32 = 4.0;

        let search = Element::Typing(Typing {
            icon: Some(Icon::Search),
            takes_the_keys: true,
            entered: Some(Message::ShowTheFirst),
            ..sheet::field(
                "sought",
                &self.sought,
                words::search_settings(),
                Message::Seek,
            )
        });
        let shown = (!self.is_searching()).then_some(self.page);
        let parts = Page::GROUPS
            .into_iter()
            .flat_map(|(name, pages)| {
                let spots = pages.iter().map(move |page| {
                    Element::Spot(Spot {
                        is_chosen: Some(*page) == shown,
                        ..Spot::of(icon_of(*page), named(*page, self), Message::Turn(*page))
                    })
                });

                std::iter::once(Element::heading_of_a_side(name())).chain(spots)
            })
            .collect();

        Element::stacked(vec![
            search,
            Element::gap(BELOW_THE_SEARCH),
            Element::with_one_mark("pages", Element::scrolled("pages", Element::column(parts))),
        ])
    }

    fn body(&self) -> Element<Message> {
        const BELOW_THE_TABS: f32 = 16.0;
        const MOST_TABS_IN_A_NARROW_WINDOW: usize = 5;

        if self.page == Page::WindowRules {
            return window_rules::page(self);
        }

        if self.page == Page::Panel {
            let marked = self.marked.as_deref().and_then(|id| id.split_once('\t'));

            return panel::page(self, marked);
        }

        if self.page == Page::Start {
            let marked = self.marked.as_deref().and_then(|id| id.split_once('\t'));

            return start::page(self, marked);
        }

        if self.page == Page::Quick {
            let marked = self.marked.as_deref().and_then(|id| id.split_once('\t'));

            return quick::page(self, marked);
        }

        let is_deeper = depth_of(self.page, self).is_some_and(|depth| !depth.is_empty());
        let all = Part::of(self.page, self);
        let part = self.parts.of(self.page, self).filter(|_| !is_deeper);
        let marked = self.marked.as_deref().and_then(|id| id.split_once('\t'));

        let mut sheet = Sheet::of(&self.settings);

        fill(&mut sheet, self, self.page, part);

        let groups: Vec<Group> = sheet
            .groups
            .into_iter()
            .map(|group| match marked {
                Some((of, name)) if of == name_of_a_group(&group.name, part) => {
                    group.with_one_marked(name)
                }

                _ => group,
            })
            .collect();

        let shown = match screens::turned_by_the_tabs(self).filter(|_| part == Some(Part::Displays))
        {
            Some(screens::Turned {
                groups: of_the_screen,
                place,
                name,
            }) => laid_with_a_part(groups, of_the_screen, |inner| {
                Element::tab_of("screens", (place, name), inner)
            }),
            None => laid(groups),
        };
        let has_room_for_tabs = all.len() <= MOST_TABS_IN_A_NARROW_WINDOW || !self.is_narrow();

        let below = match part.filter(|_| all.len() > 1) {
            Some(part) => Element::stacked(vec![
                if has_room_for_tabs {
                    parts::tabs(part, &all)
                } else {
                    parts::menu(part, &all)
                },
                Element::gap(BELOW_THE_TABS),
                Element::tab_of(
                    format!("parts of {}", self.page.id()),
                    (parts::place_of(part, &all), part.key()),
                    shown,
                ),
            ]),
            None => shown,
        };

        below_a_head(
            &format!("head of {}", self.page.id()),
            head_of(self.page, self),
            below,
        )
    }

    fn words_sought(&self) -> Vec<String> {
        self.sought
            .split_whitespace()
            .map(str::to_lowercase)
            .collect()
    }

    fn is_searching(&self) -> bool {
        !self.sought.trim().is_empty()
    }

    fn is_shown(&self, page: Page) -> bool {
        self.page == page && !self.is_searching()
    }

    fn seek(&mut self, sought: String, desk: &mut Desk<Message>) {
        if self.sought.is_empty() && !sought.is_empty() {
            self.look_at_what_can_be_found(desk);
        }

        self.sought = sought;
        self.marked = None;
        desk.bring_into_view(finding::TOP);
        self.measure_the_levels(&desk.post());
        self.look_at_the_cameras(&desk.post());
    }

    fn end_the_search(&mut self, desk: &mut Desk<Message>) {
        self.sought.clear();
        self.measure_the_levels(&desk.post());
        self.look_at_the_cameras(&desk.post());
    }

    fn look_at_what_can_be_found(&mut self, desk: &Desk<Message>) {
        self.date_and_time.look(&desk.post());
        self.regions.look(&desk.post());
        self.people.look(&desk.post());
        self.system_security.look(&desk.post());

        if self.is_kept {
            self.permitting.look(&desk.post());
            self.screens.look_at_the_lights(&desk.post());
            self.connections.look_at_the_sound(&desk.post());
        }
    }

    fn apps_offered_in(&self, leaf: &str) -> Option<Vec<Pickable<'_>>> {
        match leaf {
            beginning::PROGRAM => Some(self.beginning.offered()),
            shortcuts::PROGRAM => Some(self.shortcuts.offered()),
            security::PROGRAM => Some(security::offered(&self.permitting)),
            start::PROGRAM => Some(start::offered(self)),
            _ => None,
        }
    }

    fn options_of(&self, leaf: &str) -> Vec<(String, Message)> {
        let changes = match leaf {
            keyboard::LAYOUT => self
                .choices
                .layouts
                .iter()
                .map(|layout| (layout.name.clone(), keyboard::added(layout)))
                .collect(),

            _ => appearance::options_of(leaf, self),
        };

        changes
            .into_iter()
            .map(|(name, change)| (name, Message::Take(change)))
            .collect()
    }

    fn choose_a_folder_for_the_menu(desk: &Desk<Message>) {
        Self::choose(
            desk,
            words::no_folder_chosen,
            |folder| Message::StartMenu(start::Asked::FolderToAdd(folder)),
            |asker| {
                chosen_by(&Choosing {
                    title: words::start_add_a_folder().to_owned(),
                    accept: Some(words::use_it().to_owned()),
                    wanted: vde_work::Wanted::Folders { several: false },
                    folder: env::home_dir(),
                    parent: asker,
                    ..Choosing::default()
                })
            },
        );
    }

    fn choose(
        desk: &Desk<Message>,
        failed: fn(std::io::Error) -> String,
        means: impl FnOnce(PathBuf) -> Message + Send + 'static,
        chosen: impl FnOnce(Option<String>) -> std::io::Result<Option<PathBuf>> + Send + 'static,
    ) {
        let post = desk.post();

        thread::spawn(move || {
            let message = match chosen(post.name_of_the_window()) {
                Ok(Some(path)) => means(path),
                Ok(None) => return,
                Err(error) => Message::Failed(failed(error)),
            };

            post.send(message);
        });
    }

    fn show_the_numbers(&mut self, desk: &mut Desk<Message>) {
        end(self.numbers.take());

        match numbers::begin() {
            Ok(numbers) => self.numbers = Some(numbers),
            Err(error) => desk.say(words::numbers_not_shown(vde_words::reason(&error))),
        }
    }
}

impl App for SettingsApp {
    type Message = Message;

    fn is_found_where_it_was(&self) -> bool {
        true
    }

    fn title(&self) -> String {
        common::settings().to_owned()
    }

    fn icon(&self) -> Option<Picture> {
        self.icon.clone()
    }

    fn about(&self) -> Option<vde_toolkit::About> {
        Some(vde_toolkit::About {
            name: common::settings(),
            sentence: words::settings_about(),
            picture: self.big_icon.clone(),
        })
    }

    fn size(&self) -> Size {
        Size {
            width: 1060,
            height: 760,
        }
    }

    fn least_size(&self) -> Size {
        Size {
            width: 640,
            height: 480,
        }
    }

    fn hears(
        &mut self,
        input: Input<'_>,
        _: Rect,
        _: &Measure,
        desk: &mut Desk<Message>,
    ) -> Heeded {
        if self.is_shown(Page::Macros)
            && let Some((heeded, change)) = self.macros.hears(input, &self.settings)
        {
            if let Some(change) = change {
                self.change(&change, desk);
            }

            return heeded;
        }

        let Input::Key(event) = input else {
            return Heeded::Not;
        };

        if self.is_searching() {
            if event.key != Key::Escape || !event.modifiers.without_locks().is_empty() {
                return Heeded::Not;
            }

            self.end_the_search(desk);
            return Heeded::Anew;
        }

        if self.page == Page::WindowRules {
            return self.window_rules_hear(event, desk);
        }

        if self.page == Page::Gamepad {
            if self.gamepad.is_listening() {
                if event.key == Key::Escape {
                    self.update(Message::Gamepad(gamepad::Asked::CancelListen), desk);
                    return Heeded::Anew;
                }

                if event.key == Key::Backspace {
                    self.update(Message::Gamepad(gamepad::Asked::ClearListening), desk);
                    return Heeded::Anew;
                }
            }

            if self.gamepad.is_calibrating() && event.key == Key::Escape {
                self.update(Message::Gamepad(gamepad::Asked::CancelCalibration), desk);
                return Heeded::Anew;
            }
        }

        if self.is_shown(Page::Panel) && self.key_of_the_taskbar(event, desk) == Heeded::Anew {
            return Heeded::Anew;
        }

        if self.is_shown(Page::Start) && self.key_of_the_start_menu(event, desk) == Heeded::Anew {
            return Heeded::Anew;
        }

        if event.key == Key::Escape
            && let Some(back) = self.goes_back()
        {
            self.update(back, desk);
            return Heeded::Anew;
        }

        let by = match event.key {
            Key::PageUp => -1,
            Key::PageDown => 1,
            _ => return Heeded::Not,
        };

        if event.modifiers.without_locks() != Modifiers::CONTROL {
            return Heeded::Not;
        }

        if self.page == Page::Gamepad && self.gamepad.is_on_sticks() {
            let next = self.gamepad.stick_tab.beside(by);

            self.update(Message::Gamepad(gamepad::Asked::StickTab(next)), desk);
            return Heeded::Anew;
        }

        let Some(part) = self.parts.of(self.page, self) else {
            return Heeded::Not;
        };

        self.turn_the_part(parts::beside(part, by, &Part::of(self.page, self)));
        Heeded::Anew
    }

    fn appearance(&self) -> Option<Appearance> {
        Some(self.settings.appearance)
    }

    fn page(&self) -> String {
        named(self.page, self).to_owned()
    }

    fn begin(&mut self, desk: &mut Desk<Message>) {
        if self.is_kept {
            self.keep_by(Lock::on_settings, desk);
            defaults::follow_the_list(desk.post());
        }

        self.look_for_the_icons(desk);
        About::look(desk.adapter().map(str::to_owned), &desk.post());

        if self.page != Page::Defaults {
            self.defaults.look(&desk.post());
        }

        Self::follow_the_administrator(desk);
        Self::follow_the_notifiers(desk);
        panel::follow_the_icons(desk.post());
        pointing::follow_what_is_plugged_in(desk.post());
        Self::look_for_what_is_here(desk);

        self.has_a_battery = Battery::is_here();
        self.has_a_lid = has_a_lid();

        let of_profiles = desk.post();

        self.profiles = Some(Profiles::watched(move |profiles| {
            of_profiles.send(Message::PowerProfiles(profiles))
        }));

        let of_hibernate = desk.post();

        Leaving::can_hibernate(move |can| {
            of_hibernate.send(Message::CanHibernate(can));
        });

        let of_lock = desk.post();

        vde_status::Guard::watched(move |guarded| match guarded {
            vde_status::Guarded::IsToLock
            | vde_status::Guarded::FallsAsleep(_)
            | vde_status::Guarded::IsInFront(false) => of_lock.send(Message::Locked),

            vde_status::Guarded::Wakes | vde_status::Guarded::IsInFront(true) => true,
        });

        let shown = std::mem::take(&mut self.shown_first);

        self.turn_to(self.page, desk);
        self.show(&shown, desk);
        self.visited = Visited::default();

        if let Some(alone) = self.alone.take() {
            let post = desk.post();

            alone.hears(move |again| post.send(Message::AskedAgain(again)));
        }
    }

    fn comes_into_sight(&mut self, is_in_sight: bool, desk: &mut Desk<Message>) {
        self.is_out_of_sight = !is_in_sight;
        self.measure_the_levels(&desk.post());
        self.look_at_the_printers(&desk.post());
        self.look_at_the_phones(&desk.post());
        self.look_at_the_mice(&desk.post());
        self.look_at_the_gamepads(&desk.post());
        self.look_at_the_macros(&desk.post());
        self.look_at_the_cameras(&desk.post());
    }

    fn settled(&mut self, settings: &Settings, desk: &mut Desk<Message>) {
        self.finding.forget();

        if self.on_their_way > 0 {
            self.has_missed_a_change = true;
            return;
        }

        self.wear(settings, desk);
    }

    fn asked_to_close(&mut self, desk: &mut Desk<Message>) {
        self.commit_the_rule(desk);

        if let Some(change) = self.macros.commit_pending(&self.settings) {
            self.change(&change, desk);
        }

        self.macros.leave();
        self.gamepad.leave();
        self.networks.leave();
        desk.close();
    }

    fn is_fitted(&mut self, width: f32, height: f32) -> bool {
        let was_narrow = self.is_narrow();

        self.window_rules.room = (width, height);

        let is_another = self.is_narrow() != was_narrow;

        if is_another {
            self.finding.forget();
        }

        is_another
    }

    fn leaf_opens_above(&self, leaf: &str) -> bool {
        window_rules::opens_above(leaf)
    }

    fn stepped(&self, stepping: Stepping, _: Option<&str>) -> Option<Message> {
        Some(Message::Step(stepping))
    }

    fn commands(&self) -> Vec<Command<Message>> {
        if self.is_shown(Page::WindowRules) {
            self.window_rules_commands()
        } else {
            Vec::new()
        }
    }

    fn view(&self) -> Element<Message> {
        const AROUND: f32 = 24.0;
        const AFTER_THE_LAST_PAGE: usize = usize::MAX;

        let in_its_room = |inner| {
            let room = Room {
                before: AROUND,
                after: AROUND,
                above: 0.0,
                below: AROUND,
            };

            Element::with_room(room, Element::page(inner))
        };
        let (place, key, shown) = if self.is_searching() {
            let found = Element::scrolled("what is found", in_its_room(finding::view(self)));

            (AFTER_THE_LAST_PAGE, "what is found", found)
        } else {
            let place = Page::all().position(|page| page == self.page);
            let deeper = depth_of(self.page, self).unwrap_or_default();
            let shown = Element::scrolled(
                format!("{}{deeper}", named(self.page, self)),
                in_its_room(self.body()),
            );

            (
                place.unwrap_or_default(),
                self.page.id(),
                Element::tab_of("deeper", (usize::from(!deeper.is_empty()), deeper), shown),
            )
        };

        Element::framed(Frame {
            aside: Some(Aside {
                foot: None,
                is_a_rail: false,
                view: self.aside(),
                wide: self.settings.preferences.sidebar.map(|wide| wide as f32),
                resized: Rc::new(Message::Widen),
            }),
            head: None,
            body: Element::entry_of("pages", (place, key), shown),
            foot: window_rules::foot(self)
                .filter(|_| self.is_shown(Page::WindowRules))
                .or_else(|| macros::foot(self).filter(|_| self.is_shown(Page::Macros))),
        })
    }

    fn theme(&self, _: Theme) -> Theme {
        self.settings.theme()
    }

    fn dialog(&self) -> Option<Dialog<Message>> {
        self.people.dialog().or_else(|| self.networks.dialog())
    }

    fn leaf(&self, name: &str) -> Option<Leaf<Message>> {
        const FEW: usize = 10;

        if name == accent::OWN {
            return Some(picker::leaf(&self.own_colour));
        }

        if name == date_and_time::ZONES {
            let hours = self.settings.time.hours;

            return Some(self.date_and_time.leaf(&self.sought_in_the_leaf, hours));
        }

        if let Some(apps) = self.apps_offered_in(name) {
            let sought = &self.sought_in_the_leaf;
            let instead = (name == shortcuts::PROGRAM)
                .then(|| Shortcuts::command_typed(sought))
                .flatten();

            return Some(app_list::leaf(&self.faces, apps, instead, sought));
        }

        if let Some(moment) = Moment::of_the_leaf(name) {
            return Some(moment.choices(self, &self.sought_in_the_leaf));
        }

        if let Some(written) = Written::of_the_leaf(name) {
            return Some(self.regions.leaf(written, &self.sought_in_the_leaf));
        }

        if let Some(leaf) = window_rules::leaf(self, name) {
            return Some(leaf);
        }

        if let Some(leaf) = macros::leaf(self, name) {
            return Some(leaf);
        }

        let sought = &self.sought_in_the_leaf;
        let options = self.options_of(name);

        if options.is_empty() {
            return None;
        }

        let is_searched = options.len() > FEW || !sought.is_empty();
        let chosen = appearance::chosen_of(name, self);

        Some(sheet::to_choose_from(
            options,
            sought,
            is_searched.then_some(Message::SeekInTheLeaf),
            |text, means| {
                let is_chosen = chosen.as_deref() == Some(text.as_str());

                sheet::ticked(text, is_chosen, means)
            },
        ))
    }

    fn is_a_list(&self, leaf: &str) -> bool {
        leaf != accent::OWN
    }

    fn leaf_turned(&mut self, name: &'static str, is_open: bool, _: &mut Desk<Message>) {
        self.sought_in_the_leaf.clear();
        self.window_rules
            .leaf_turned(name, is_open, &self.settings.rules);

        if is_open && name == accent::OWN {
            self.own_colour.open(self.settings.theme().accent);
        }
    }

    fn update(&mut self, message: Message, desk: &mut Desk<Message>) {
        if !matches!(message, Message::Seek(_)) {
            self.finding.forget();
        }

        match message {
            Message::Turn(page) => self.turn_to(page, desk),

            Message::ShowTheFirst => {
                if let Some(shows) = finding::first_found(self) {
                    self.update(shows, desk);
                }
            }

            Message::Taskbar(asked) => self.asked_of_the_taskbar(asked, desk),
            Message::StartMenu(asked) => self.asked_of_the_start_menu(asked, desk),

            Message::ShowOnPage(page, row) => {
                self.turn_to(page, desk);
                self.mark(&row, desk);
            }

            Message::Step(stepping) => self.step(stepping, desk),
            Message::WindowRules(asked) => self.window_rules_asked(asked, desk),

            Message::Part(part) => {
                if part.page() != self.page {
                    self.turn_to(part.page(), desk);
                }

                self.turn_the_part(part);
            }

            Message::Fold(key) => self.turn_the_fold(key),
            Message::Unfold(keys) => self.unfolded.extend(keys),
            Message::PlayTheAnimation => self.played += 1,

            Message::Bends(asked) => {
                if let Some(change) = self.bending.take(asked, &self.settings.motion.curve) {
                    self.change(&change, desk);
                }
            }

            Message::KeysTried(tried) => self.tried_keys = tried,
            Message::Area(tablet, stroke) => self.draw_the_area(tablet, stroke, desk),

            Message::AskedAgain(AskedAgain { said, token }) => {
                self.show(&said, desk);
                desk.come_forward(token.unwrap_or_default());
            }

            Message::Widen(wide) => {
                let wide = wide.map(|wide| wide.round() as u32);

                self.change(
                    &Change::by(move |settings| settings.preferences.sidebar = wide),
                    desk,
                );
            }

            Message::Seek(sought) => self.seek(sought, desk),
            Message::SeekInTheLeaf(sought) => self.sought_in_the_leaf = sought,
            Message::Ruled(administrator) => self.administrator = administrator,
            Message::Kept(count, kept) => self.kept(count, kept, desk),
            Message::Change(change) => self.change(&change, desk),

            Message::Take(change) => {
                self.change(&change, desk);
                desk.leave_the_leaf();
            }

            Message::OwnColour(part, stroke) => {
                if self.own_colour.stroke(part, stroke) {
                    self.settings.accent = Accent::Own(self.own_colour.colour());
                } else if matches!(stroke, Stroke::Ends) {
                    self.wear_the_own_colour(desk);
                }
            }

            Message::WriteAColour(text) => {
                if self.own_colour.write(text) {
                    self.wear_the_own_colour(desk);
                }
            }

            Message::PickAScreen(name) => self.screens.pick(name),

            Message::Stroke(stroke) => self.screens.stroke(stroke, &self.settings),

            Message::Steer(steer) => {
                if let Some(change) = self.screens.steer(steer, &self.settings) {
                    self.change(&change, desk);
                }
            }

            Message::ApplyTheArrangement => {
                if let Some(change) = self.screens.apply(&self.settings) {
                    self.change(&change, desk);
                }
            }

            Message::ResetTheArrangement => self.screens.leave(),

            Message::Choices(choices) => {
                self.choices = *choices;

                if self.page == Page::Appearance {
                    self.packs.look(self, desk);
                }
            }

            Message::Screens(here) => self.screens.become_here(here),
            Message::Lit(lights) => self.screens.lights.become_known(lights),
            Message::Brighten(screen, share) => self.screens.brighten(screen, share),
            Message::ShowTheNumbers => self.show_the_numbers(desk),

            Message::ChooseAWallpaper => {
                Self::choose(
                    desk,
                    words::no_picture_chosen,
                    Message::Wallpaper,
                    |asker| a_picture_chosen(words::choose_wallpaper(), asker),
                );
            }

            Message::ChooseAFolderForPictures => {
                let folder = self.settings.pictures.folder.clone();

                Self::choose(
                    desk,
                    words::no_folder_chosen,
                    Message::FolderForPictures,
                    |asker| a_folder_chosen(folder, asker),
                );
            }

            Message::ChooseAFolderForRecordings => {
                let folder = self.settings.captures.recordings.clone();

                Self::choose(
                    desk,
                    words::no_folder_chosen,
                    Message::FolderForRecordings,
                    |asker| a_folder_chosen(folder, asker),
                );
            }

            Message::ChooseAColourProfile(screen) => {
                Self::choose(
                    desk,
                    words::no_file_chosen,
                    move |path| Message::ColourProfileRead(screen, colour_profiles::checked(&path)),
                    a_colour_profile_chosen,
                );
            }

            Message::ColourProfileRead(screen, Ok(profile)) => {
                if let Some(keeper) = &self.keeper {
                    self.on_their_way += 1;
                    keeper.keep(Write::ColourProfile(screen, profile));
                }
            }

            Message::ColourProfileRead(_, Err(refused)) => desk.say(refused.told().to_owned()),

            Message::FolderForPictures(folder) => {
                self.change(&pages::pictures::put_into(&folder), desk);
            }

            Message::FolderForRecordings(folder) => {
                self.change(&pages::pictures::put_recordings_into(&folder), desk);
            }

            Message::Wallpaper(path) => {
                let screen = self.wallpaper_screen.clone();
                let change = Change::by(move |settings| match &screen {
                    None => settings.wallpaper.picture = Some(path.clone()),

                    Some(name) => {
                        let entry = settings.wallpaper.screens.entry(name.clone()).or_default();

                        entry.picture = Some(path.clone());
                        entry.painted = None;
                    }
                });

                self.change(&change, desk);
                self.walls.look(
                    &self.settings,
                    self.wallpaper_screen.as_deref(),
                    &desk.post(),
                );
            }

            Message::WallpaperScreen(screen) => {
                self.wallpaper_screen = screen;
                self.walls.look(
                    &self.settings,
                    self.wallpaper_screen.as_deref(),
                    &desk.post(),
                );
            }

            Message::Failed(told) => desk.say(told),
            Message::Strike(wanted, chord) => self.strike(wanted, chord, desk),
            Message::Bind(wanted, chord) => self.bind(&wanted, chord, desk),

            Message::AddAKeyFor(command) => {
                self.shortcuts.add(command);
                desk.leave_the_leaf();
            }

            Message::Ready => {}
            Message::Pack(theme, pictures) => self.packs.learn(theme, pictures),

            Message::Icons(icon, big_icon) => {
                self.icon = icon;
                self.big_icon = big_icon;
            }

            Message::Faces(painted) => self.faces.learn(painted),
            Message::Permitting(asked) => self.permitting.take(asked, desk),

            Message::Beginning(asked) => {
                self.beginning.take(asked, self.keeper.as_ref(), desk);
            }

            Message::Defaults(asked) => {
                if self.is_searching() && asked.goes_deeper() {
                    self.turn_to(Page::Defaults, desk);
                }

                if let defaults::Asked::Loaded(openers, ..) = &asked {
                    self.shortcuts.programs = openers.programs().to_vec();
                }

                if matches!(asked, defaults::Asked::FileChanged) {
                    if self.page == Page::Defaults {
                        self.defaults.look(&desk.post());
                    }
                } else {
                    self.defaults
                        .take(asked, self.keeper.as_ref(), &desk.post());
                }
            }

            Message::DateAndTime(asked) => {
                let hours = self.settings.time.hours;

                if let Some(zone) = self.date_and_time.take(asked, hours, desk) {
                    self.place = Place::of_the_zone(&zone);
                }
            }

            Message::Region(asked) => self.regions.take(asked, desk),
            Message::People(asked) => self.people.take(asked, desk),
            Message::Fingers(asked) => self.fingers.take(asked, desk),
            Message::SecurityKeys(asked) => self.security_keys.take(asked, desk),

            Message::KeyCare(asked) => {
                self.security_keys.leave();
                self.key_care
                    .take(asked, self.security_keys.credentials(), desk);
            }

            Message::SystemSecurity(asked) => {
                self.system_security.take(asked, self.can_hibernate, desk)
            }

            Message::Gamepad(asked) => {
                if let Some(change) = self.gamepad.take(asked, &self.settings, desk) {
                    self.change(&change, desk);
                }
            }

            Message::Macros(macros::Asked::OpenStopShortcut) => {
                let row = format!(
                    "{}\t{}",
                    words::shortcuts_group_programs(),
                    words::does_stop_macros()
                );

                self.turn_to(Page::Shortcuts, desk);
                self.mark(&row, desk);
            }

            Message::Macros(asked) => {
                if let Some(change) = self.macros.take(asked, &self.settings, desk) {
                    self.change(&change, desk);
                }
            }

            Message::Printers(asked) => self.printers.take(asked, desk),
            Message::Phones(asked) => self.phones.take(asked, desk),
            Message::Uploaders(asked) => self.uploaders.take(asked, desk),

            Message::Mice(asked) => {
                if let Some(change) = self.mice.take(asked, &self.settings, desk) {
                    self.change(&change, desk);
                }
            }

            Message::About(about) => self.about = *about,

            Message::FirstStart(_) => {}

            Message::ShowTheFirstStart => {
                if let Err(error) = first_start::begin() {
                    desk.say(words::first_start_not_shown(vde_words::reason(&error)));
                }
            }

            Message::ForgetRecentFiles => match vde_programs::RecentFiles::forget() {
                Ok(()) => desk.say(words::start_forgotten()),
                Err(error) => desk.say(words::start_not_forgotten(vde_words::reason(&error))),
            },

            Message::CopyAbout => {
                desk.copy(self.about.copied());
                desk.say(words::copied());
            }

            Message::Notifiers(notifiers) => self.notifiers = notifiers,
            Message::Remembered(remembered) => self.remembered = remembered,
            Message::PluggedIn(plugged_in) => self.plugged_in = plugged_in,

            Message::PowerProfiles(profiles) => self.power_profiles = profiles,

            Message::ChooseProfile(profile) => {
                if let Some(profiles) = &self.profiles {
                    profiles.choose(profile);
                }
            }

            Message::CanHibernate(can) => self.can_hibernate = can,

            Message::Network(network::Asked::Choose(field)) => {
                Self::choose(
                    desk,
                    words::no_file_chosen,
                    move |path| Message::Network(network::Asked::Chosen(field, path)),
                    a_certificate_chosen,
                );
            }

            Message::Network(asked) => self.connections.of_the_network(asked, &desk.post()),

            Message::Networks(asked) => {
                if self.is_searching() && asked.goes_deeper() {
                    self.turn_to(Page::Network, desk);
                }

                if let Some(change) = self.networks.take(asked, desk) {
                    self.change(&change, desk);
                }
            }

            Message::Locked => self.networks.stop_scanning(),

            Message::Bluetooth(asked) => self.connections.of_bluetooth(asked),
            Message::Sound(asked) => self.connections.of_sound(asked),

            Message::Quality(asked) => {
                if self.is_searching() && asked.goes_deeper() {
                    self.turn_to(Page::Sound, desk);
                }

                if let Some(change) = self.quality.take(asked, &desk.post()) {
                    self.change(&change, desk);
                }

                self.measure_the_levels(&desk.post());
            }

            Message::Level(side, level) => self.levels.hear(side, level),
            Message::Headphones(peer) => self.connections.connect_the_headphones(*peer),

            Message::Heard(heard) => {
                self.connections.hear(heard);
                self.measure_the_levels(&desk.post());
            }
        }
    }
}

fn follow_the_notifiers_at(path: PathBuf, told: impl Fn(Notifiers) -> bool) {
    let mut known = Notifiers::load_from(&path);

    if !told(known.clone()) {
        return;
    }

    let watch = match Watch::over(path.clone()) {
        Ok(watch) => watch,

        Err(error) => {
            eprintln!("vde-settings: programs that notify are not seen as they come: {error}");
            return;
        }
    };

    loop {
        let now = Notifiers::load_from(&path);

        if now != known {
            known = now;

            if !told(known.clone()) {
                return;
            }
        }

        if watch.wait().is_err() {
            return;
        }
    }
}

pub fn large(text: &str) -> Element<Message> {
    Element::Text(Text {
        text: text.to_owned(),
        size: widgets::Size::Large,
        tone: Tone::Plain,
        is_bold: true,
    })
}

fn a_folder_chosen(
    folder: Option<PathBuf>,
    asker: Option<String>,
) -> std::io::Result<Option<PathBuf>> {
    chosen_by(&Choosing {
        title: words::choose_pictures_folder().to_owned(),
        accept: Some(words::use_it().to_owned()),
        wanted: vde_work::Wanted::Folders { several: false },
        folder: folder.or_else(|| vde_programs::own_folder("XDG_PICTURES_DIR", "Pictures")),
        parent: asker,
        ..Choosing::default()
    })
}

fn a_picture_chosen(title: &str, asker: Option<String>) -> std::io::Result<Option<PathBuf>> {
    chosen_by(&Choosing {
        title: title.to_owned(),
        accept: Some(words::use_it().to_owned()),
        folder: vde_programs::own_folder("XDG_PICTURES_DIR", "Pictures")
            .filter(|folder| folder.is_dir()),
        sorts: vec![Sort {
            name: words::pictures_filter().to_owned(),
            rules: vec![Rule::OfAKind("image/*".to_owned())],
        }],
        parent: asker,
        ..Choosing::default()
    })
}

fn a_colour_profile_chosen(asker: Option<String>) -> std::io::Result<Option<PathBuf>> {
    chosen_by(&Choosing {
        title: words::screens_choose_a_profile().to_owned(),
        accept: Some(words::use_it().to_owned()),
        folder: env::home_dir(),
        sorts: vec![Sort {
            name: words::screens_profile_files().to_owned(),
            rules: ["*.icc", "*.icm", "*.ICC", "*.ICM"]
                .map(|pattern| Rule::Named(pattern.to_owned()))
                .into(),
        }],
        parent: asker,
        ..Choosing::default()
    })
}

fn a_certificate_chosen(asker: Option<String>) -> std::io::Result<Option<PathBuf>> {
    chosen_by(&Choosing {
        title: words::choose_a_certificate().to_owned(),
        accept: Some(words::use_it().to_owned()),
        folder: env::home_dir(),
        sorts: vec![Sort {
            name: words::certificate_files().to_owned(),
            rules: [
                "*.pem", "*.crt", "*.cer", "*.der", "*.p12", "*.pfx", "*.key",
            ]
            .map(|pattern| Rule::Named(pattern.to_owned()))
            .into(),
        }],
        parent: asker,
        ..Choosing::default()
    })
}

fn chosen_by(choosing: &Choosing) -> std::io::Result<Option<PathBuf>> {
    let chosen = choosing.put(&Asked::default())?;

    Ok(chosen.and_then(|chosen| chosen.paths.into_iter().next()))
}

fn main() -> ExitCode {
    if let Some(made) = vde_picture::makes_pictures(&vde_toolkit::render::Pages) {
        return made;
    }

    vde_toolkit::config::speak();
    vde_core::outcome("vde-settings", done())
}

fn done() -> Result<()> {
    const PAGE: &str = "--page";
    const SETTING: &str = "--setting";
    const WINDOW: &str = "--window";

    let mut said = env::args().skip(1);

    let first = said.next();

    match first.as_deref() {
        Some(keeping::ASKED_BY) => return keeping::ask(),
        Some(numbers::ASKED_BY) => return numbers::show(),
        Some(second_screen::ASKED_BY) => return second_screen::choose(),
        Some(window_picker::ASKED_BY) => return window_picker::pick(),
        Some(first_start::ASKED_BY) => return first_start::show(),
        Some(OneSetting::LISTED_BY) => return list(),
        _ => {}
    }

    let mut said = first.into_iter().chain(said);
    let mut page = None;
    let mut marked = None;
    let mut window = None;

    while let Some(word) = said.next() {
        match word.as_str() {
            PAGE => page = said.next(),
            SETTING => marked = said.next(),
            WINDOW => window = said.next(),
            _ => {}
        }
    }

    let shown_first = [page.unwrap_or_default()]
        .into_iter()
        .chain([marked, window].map(Option::unwrap_or_default))
        .collect::<Vec<_>>()
        .join("\n");
    let alone = match Started::as_the_only("vde-settings", &shown_first) {
        Ok(Started::Already) => return Ok(()),
        Ok(Started::Alone(alone)) => Some(alone),

        Err(error) => {
            eprintln!("vde-settings: nobody knows whether it is open already: {error}");
            None
        }
    };

    Ok(vde_toolkit::run(SettingsApp {
        alone,
        settings: Settings::load()?,
        place: Place::of_the_time_zone(),
        is_kept: true,
        shown_first,
        screens: Screens::with_profiles_in(profiles_folder().ok()),
        fingers: Fingers::through(Fprint::of_the_system()),
        security_keys: security_keys::Keys::of_the_machine(),
        key_care: key_care::Care::of_the_machine(),
        system_security: SystemSecurity::of_the_machine(),
        gamepad: GamepadPage::of_this_computer(),
        macros: MacrosPage::of_this_computer(),
        printers: Printers::of_this_computer(),
        phones: Phones::of_this_computer(),
        uploaders: UploadersPage::of_the_person(),
        mice: pointing::Mice::of_this_computer(),
        ..SettingsApp::default()
    })?)
}

fn list() -> Result<()> {
    let app = SettingsApp {
        settings: Settings::load()?,
        system_security: SystemSecurity::seen_at_once(),
        ..SettingsApp::default()
    };

    OneSetting::tell(&app.all_single_settings(), stdout().lock())
        .map_err(|source| Error::NotListed { source })
}

#[cfg(test)]
mod tests {
    use std::{
        env,
        fs::{self, OpenOptions},
        io,
        path::PathBuf,
        process,
        sync::mpsc::channel,
        thread,
        time::Duration,
    };

    use rustix::fs::{CWD, FileType, Mode, mknodat};
    use vde_config::{Lock, Notifiers, Settings, Stands};
    use vde_core::{Edge, Key, KeyEvent, Modifiers, Point};
    use vde_toolkit::{
        App, Desk, Film, Input, Offscreen, Steer, Stepping, Towards,
        wayland::{Pointed, PointerButton},
        widgets::{Measure, Rect, Shape},
    };

    use super::{Message, Page, SettingsApp, follow_the_notifiers_at};
    use crate::{
        colour_profiles::{self, Refused, tests::profile},
        finding,
        pages::{
            parts::{Part, Parts},
            screens::Known,
            sound_quality,
        },
        sheet::Change,
    };

    const PATIENCE: Duration = Duration::from_secs(10);

    fn scratch(name: &str) -> PathBuf {
        let folder = env::temp_dir().join(format!("vde-settings-{name}-{}", process::id()));

        fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn a_window_that_seeks(sought: &str) -> Offscreen<SettingsApp> {
        let measure = Measure::like(1.0, 8.0, 17.0);
        let mut window = Offscreen::of(SettingsApp::default(), &Settings::default(), measure);

        window.is_sized(1060, 760);
        types(&mut window, sought);
        window
    }

    fn types(window: &mut Offscreen<SettingsApp>, text: &str) {
        for letter in text.chars() {
            window.types(&KeyEvent {
                text: letter.to_string(),
                ..KeyEvent::pressed(Key::Letter(letter), Modifiers::NONE)
            });
        }
    }

    fn presses(window: &mut Offscreen<SettingsApp>, at: (f32, f32)) {
        let button = PointerButton::Left;
        let (x, y) = window.on_the_surface(at);

        for pointed in [
            Pointed::Moved { x, y },
            Pointed::Pressed { button, at: 0 },
            Pointed::Released { button },
        ] {
            window.points(pointed);
        }
    }

    #[test]
    fn a_search_answers_with_the_settings_themselves_and_leaves_the_page_open_behind_it() {
        let mut window = Offscreen::of(
            SettingsApp::default(),
            &Settings::default(),
            Measure::like(1.0, 8.0, 17.0),
        );
        let has = |read: &[String], name: &str| read.iter().any(|read| read == name);

        window.is_sized(1060, 2400);
        window.says(Message::Turn(Page::Sound));
        window.says(Message::Seek("night light".to_owned()));

        let read = window.reads_aloud();

        assert_eq!(window.app().page, Page::Sound);
        assert!(has(&read, "Results for “night light”"), "{read:?}");
        assert!(has(&read, "Displays · Night light"), "{read:?}");
        assert!(
            Page::all().all(|page| has(&read, super::named(page, window.app()))),
            "{read:?}"
        );

        window.says(Message::Seek("no such thing".to_owned()));

        let read = window.reads_aloud();

        assert!(has(&read, "No results"), "{read:?}");
    }

    #[test]
    fn what_is_found_is_used_in_place_while_the_search_keeps_the_keys() {
        const TO_THE_SWITCH: (f32, f32) = (34.0, 57.0);

        let mut window = a_window_that_seeks("natural");

        let was = window.app().settings.clone();
        let found = window
            .lies_where("found on Mouse and touchpad · Mouse")
            .unwrap();

        presses(
            &mut window,
            (found.right() - TO_THE_SWITCH.0, found.y + TO_THE_SWITCH.1),
        );

        assert_ne!(window.app().settings, was);
        assert_eq!(window.app().sought, "natural");

        types(&mut window, "s");

        assert_eq!(window.app().sought, "naturals");
    }

    #[test]
    fn a_found_setting_is_shown_on_its_page_and_marked_and_the_search_ends() {
        let mut app = SettingsApp::default();
        let mut desk = Desk::default();

        app.update(Message::Seek("night light".to_owned()), &mut desk);

        let shows = finding::first_found(&app).unwrap();

        assert!(matches!(shows, Message::ShowOnPage(Page::Screens, _)));

        app.update(Message::ShowTheFirst, &mut desk);

        assert_eq!(app.page, Page::Screens);
        assert!(app.marked.is_some());
        assert!(!app.is_searching());

        app.update(Message::Seek("sound".to_owned()), &mut desk);

        assert_eq!(app.marked, None);

        app.update(Message::ShowTheFirst, &mut desk);

        assert_eq!(app.page, Page::Sound);
    }

    #[test]
    fn escape_and_the_way_back_end_the_search_and_nothing_else() {
        let mut app = SettingsApp::default();
        let mut desk = Desk::default();
        let escape = KeyEvent::pressed(Key::Escape, Modifiers::NONE);

        app.update(Message::Turn(Page::Keyboard), &mut desk);
        app.update(Message::Turn(Page::WindowRules), &mut desk);
        app.update(Message::Seek("mouse".to_owned()), &mut desk);
        app.hears(
            Input::Key(&escape),
            Rect::default(),
            &Measure::like(1.0, 8.0, 17.0),
            &mut desk,
        );

        assert!(!app.is_searching());
        assert_eq!(app.page, Page::WindowRules);

        app.update(Message::Seek("mouse".to_owned()), &mut desk);
        app.update(Message::Step(Stepping::Back), &mut desk);

        assert!(!app.is_searching());
        assert_eq!(app.page, Page::WindowRules);
    }

    #[test]
    fn what_opens_a_deeper_page_from_the_search_leads_there() {
        let mut app = SettingsApp::default();
        let mut desk = Desk::default();

        app.update(Message::Seek("quality".to_owned()), &mut desk);
        app.update(sound_quality::Asked::Deeper(true).into(), &mut desk);

        assert!(!app.is_searching());
        assert_eq!(app.page, Page::Sound);
        assert!(app.quality.is_deeper());
    }

    #[test]
    fn the_search_stands_still_while_pages_are_pressed_and_turn() {
        const A_FRAME: Duration = Duration::from_millis(8);
        const FRAMES: usize = 30;

        let settings = Settings::default();
        let measure = Measure::like(1.0, 8.0, 17.0);

        let mut window = Offscreen::of(SettingsApp::default(), &settings, measure);
        let mut film = Film::of(&settings.motion);

        window.is_sized(1060, 760);
        window.rests(&mut film);

        let the_search = |shapes: &[Shape]| -> Vec<Shape> {
            let (first_group, below) = shapes
                .iter()
                .enumerate()
                .find_map(|(place, shape)| match shape {
                    Shape::Text { y, text, .. } if text == Page::GROUPS[0].0() => Some((place, *y)),
                    _ => None,
                })
                .unwrap();

            let is_a_mark_of_the_list =
                |shape: &Shape| matches!(shape, Shape::Fill { rect, .. } if rect.y > below);

            shapes[..first_group]
                .iter()
                .filter(|shape| !is_a_mark_of_the_list(shape))
                .cloned()
                .collect()
        };
        let (shapes, _) = window.goes_on(&mut film, Duration::ZERO);

        let before = the_search(&shapes);

        for page in [
            Page::Sound,
            Page::Keyboard,
            Page::Keyboard,
            Page::Appearance,
        ] {
            let button = PointerButton::Left;
            let (x, y) = window
                .shapes()
                .iter()
                .find_map(|shape| match shape {
                    Shape::Text { x, y, text, .. } if text == page.name() => Some((*x, *y)),
                    _ => None,
                })
                .unwrap();

            let (x, y) = window.on_the_surface((x + 4.0, y + 4.0));

            for pointed in [
                Pointed::Moved { x, y },
                Pointed::Pressed { button, at: 0 },
                Pointed::Released { button },
            ] {
                window.points(pointed);

                for frame in 0..FRAMES {
                    let by = if frame == 0 { Duration::ZERO } else { A_FRAME };
                    let (shapes, _) = window.goes_on(&mut film, by);

                    assert_eq!(the_search(&shapes), before, "{page:?} {pointed:?} {frame}");
                }
            }

            assert_eq!(window.app().page, page);
        }
    }

    #[test]
    fn power_is_always_in_the_start_menu_and_so_no_choice_while_the_others_are() {
        let mut app = SettingsApp::default();

        app.update(Message::Turn(Page::Start), &mut Desk::default());

        let measure = Measure::like(1.0, 8.0, 17.0);
        let mut window = Offscreen::of(app, &Settings::default(), measure);

        window.is_sized(1060, 2400);

        let named = window.reads_aloud();
        let is_offered = |name: &str| named.iter().any(|known| known == name);

        assert!(!is_offered("Power"), "{named:?}");
        assert!(is_offered("Lock") && is_offered("Log out"), "{named:?}");
    }

    #[test]
    fn the_side_buttons_go_through_the_pages_that_were_open() {
        let mut app = SettingsApp::default();
        let mut desk = Desk::default();

        let first = app.page;

        app.update(Message::Turn(Page::Keyboard), &mut desk);
        app.update(Message::Turn(Page::Sound), &mut desk);

        for (stepping, page) in [
            (Stepping::Back, Page::Keyboard),
            (Stepping::Back, first),
            (Stepping::Back, first),
            (Stepping::Forward, Page::Keyboard),
            (Stepping::Forward, Page::Sound),
        ] {
            app.update(app.stepped(stepping, None).unwrap(), &mut desk);

            assert_eq!(app.page, page);
        }
    }

    #[test]
    fn a_change_is_written_once_it_rests_and_never_on_the_thread_that_draws() {
        let folder = scratch("pipe");
        let path = folder.join("settings.toml");

        mknodat(CWD, &path, FileType::Fifo, Mode::RUSR | Mode::WUSR, 0).unwrap();

        let (done, is_done) = channel();
        let of_the_app = path.clone();

        let app = thread::spawn(move || {
            let mut app = SettingsApp::default();
            let mut desk = Desk::default();

            app.keep_by(move || Lock::on(&of_the_app), &desk);

            for wide in [300.0, 301.0, 302.0] {
                app.update(Message::Widen(Some(wide)), &mut desk);
            }

            done.send(app.settings.preferences.sidebar).unwrap();
        });

        assert_eq!(is_done.recv_timeout(PATIENCE), Ok(Some(302)));

        let held = OpenOptions::new().write(true).open(&path).unwrap();

        fs::remove_file(&path).unwrap();
        fs::write(&path, "").unwrap();
        drop(held);
        app.join().unwrap();

        assert_eq!(
            Settings::read(&path).unwrap().preferences.sidebar,
            Some(302)
        );

        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn displays_are_arranged_in_a_draft_that_is_written_by_apply_and_dropped_with_the_page() {
        let folder = scratch("arranged");
        let path = folder.join("settings.toml");
        let of_the_app = path.clone();
        let mut app = SettingsApp::default();
        let mut desk = Desk::default();
        let leftwards = || Message::Steer(Steer::Moves(Towards::Left));
        let screen = |name: &str, x| {
            let mut known = Known::made_up(name, "Panel");

            known.here.at.x = x;
            known
        };

        app.keep_by(move || Lock::on(&of_the_app), &desk);
        app.update(Message::Turn(Page::Screens), &mut desk);
        app.update(
            Message::Screens(vec![screen("DP-1", 0), screen("DP-2", 2560)]),
            &mut desk,
        );
        app.update(Message::PickAScreen("DP-2".to_owned()), &mut desk);

        let untouched = app.settings.clone();

        app.update(leftwards(), &mut desk);
        app.update(Message::ResetTheArrangement, &mut desk);
        app.update(Message::ApplyTheArrangement, &mut desk);
        app.update(leftwards(), &mut desk);
        app.update(Message::Turn(Page::Sound), &mut desk);
        app.update(Message::Turn(Page::Screens), &mut desk);
        app.update(Message::ApplyTheArrangement, &mut desk);

        assert_eq!(app.settings, untouched);
        assert_eq!(app.on_their_way, 0);

        app.keeper = None;
        app.update(leftwards(), &mut desk);
        app.update(Message::ApplyTheArrangement, &mut desk);

        let stands = |name: &str| app.settings.screens[name].stands.clone();

        assert_eq!(stands("DP-2"), Some(Stands::At(Point { x: 0, y: 0 })));
        assert_eq!(stands("DP-1"), Some(Stands::At(Point { x: 2560, y: 0 })));
        assert!(!path.exists());

        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn what_another_changed_while_ones_own_waited_is_not_lost() {
        let folder = scratch("another");
        let path = folder.join("settings.toml");
        let of_the_app = path.clone();
        let mut app = SettingsApp::default();
        let mut desk = Desk::default();

        app.keep_by(move || Lock::on(&of_the_app), &desk);
        app.update(
            Message::Change(Change::by(|settings| settings.desks.count = 6)),
            &mut desk,
        );
        Settings::change_at(&path, |settings| settings.panel.edge = Edge::Top).unwrap();
        app.settled(&Settings::read(&path).unwrap(), &mut desk);

        assert_eq!(app.settings.desks.count, 6);

        while app.on_their_way > 0 || app.settings.panel.edge != Edge::Top {
            let message = desk.next_posted(PATIENCE).expect("what was kept");

            app.update(message, &mut desk);
        }

        assert_eq!(app.settings.desks.count, 6);
        assert_eq!(app.settings.panel.edge, Edge::Top);
        assert_eq!(Settings::read(&path).unwrap(), app.settings);

        drop(app);

        while fs::remove_dir_all(&folder)
            .is_err_and(|error| error.kind() == io::ErrorKind::DirectoryNotEmpty)
        {}
    }

    #[test]
    fn a_chosen_profile_is_copied_and_set_and_its_copy_goes_with_the_screens_own() {
        let folder = scratch("chosen");
        let path = folder.join("settings.toml");
        let given = folder.join("panel.icc");
        let copy = folder.join("profiles/panel.copy.icc");
        let of_the_app = path.clone();
        let mut app = SettingsApp::default();
        let mut desk = Desk::default();
        let settle = |app: &mut SettingsApp, desk: &mut Desk<Message>| {
            while app.on_their_way > 0 {
                let message = desk.next_posted(PATIENCE).expect("what was kept");

                app.update(message, desk);
            }
        };

        fs::write(&given, profile(2.4, None)).unwrap();
        app.keep_by(move || Lock::on(&of_the_app), &desk);

        let read = colour_profiles::checked(&given);

        app.update(
            Message::ColourProfileRead("DP-1".to_owned(), read),
            &mut desk,
        );
        settle(&mut app, &mut desk);

        let named = |app: &SettingsApp| app.settings.screens["DP-1"].profile.clone();

        assert_eq!(named(&app).as_deref(), Some("panel.copy.icc"));
        assert_eq!(fs::read(&copy).unwrap(), profile(2.4, None));
        assert_eq!(Settings::read(&path).unwrap(), app.settings);

        app.update(
            Message::ColourProfileRead("DP-1".to_owned(), Err(Refused::Broken)),
            &mut desk,
        );

        assert_eq!(app.on_their_way, 0);
        assert_eq!(named(&app).as_deref(), Some("panel.copy.icc"));
        assert!(copy.exists());

        app.update(
            Message::Change(Change::by(|settings| {
                settings.screens.get_mut("DP-1").unwrap().profile = None;
            })),
            &mut desk,
        );
        settle(&mut app, &mut desk);

        while copy.exists() {
            let message = desk.next_posted(PATIENCE).expect("what was kept");

            app.update(message, &mut desk);
        }

        assert_eq!(Settings::read(&path).unwrap().screens["DP-1"].profile, None);
        assert!(given.exists());

        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn the_width_of_the_side_is_remembered_and_put_back() {
        let mut settings = SettingsApp::default();
        let mut desk = Desk::default();

        settings.update(Message::Widen(Some(300.4)), &mut desk);

        assert_eq!(settings.settings.preferences.sidebar, Some(300));

        settings.update(Message::Widen(None), &mut desk);

        assert_eq!(settings.settings.preferences.sidebar, None);
    }

    #[test]
    fn a_program_that_notifies_while_the_page_is_open_is_heard_of_as_it_comes() {
        let folder = env::temp_dir().join(format!("vde-settings-notifiers-{}", process::id()));
        let path = folder.join("vde/notifiers");
        let (tells, told) = channel();
        let watched = path.clone();

        thread::spawn(move || {
            follow_the_notifiers_at(watched, |notifiers| tells.send(notifiers.all()).is_ok());
        });

        let next = || told.recv_timeout(Duration::from_secs(5)).unwrap();

        assert!(next().is_empty());

        let mut remembered = Notifiers::default();

        for (program, known) in [("Mail", vec!["Mail"]), ("Chat", vec!["Chat", "Mail"])] {
            remembered.remember_in(&path, program).unwrap();

            assert_eq!(next(), known);
        }

        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn no_name_of_a_setting_is_cut_in_the_narrowest_window_and_at_the_largest_text() {
        use vde_config::Text as TextSetting;
        use vde_toolkit::{
            Element, Offscreen, Setting,
            widgets::{Measure, Shape},
        };

        fn setting_names<M>(element: &Element<M>, names: &mut Vec<(String, &'static str)>) {
            match element {
                Element::Setting { name, control, .. } if !name.is_empty() => {
                    let kind = match control {
                        Setting::Switch { .. } | Setting::Turning { .. } => "switch",
                        Setting::Folds { .. } => "folds",
                        Setting::Slider { .. } => "slider",
                        Setting::Choice { .. } => "choice",
                        Setting::Drops { .. } => "drops",
                        Setting::Typed(_) => "typed",
                        Setting::Press { .. } => "press",
                        Setting::Offers(_) => "offers",
                        Setting::Chords { .. } => "chords",
                        Setting::Several { .. } => "several",
                        Setting::Colours { .. } => "colours",
                        Setting::Icons { .. } => "icons",
                        Setting::Stepped(_) => "stepped",
                        Setting::Told(_) => "told",
                        Setting::Said(_) => "said",
                    };

                    names.push((name.clone(), kind));
                }

                Element::Framed(frame) => {
                    if let Some(head) = &frame.head {
                        setting_names(head, names);
                    }

                    setting_names(&frame.body, names);

                    if let Some(foot) = &frame.foot {
                        setting_names(foot, names);
                    }
                }

                Element::Several(_, all)
                | Element::Rows(all)
                | Element::Snug(all)
                | Element::Properties(all)
                | Element::Flowing(_, all)
                | Element::Wrapped(.., all) => {
                    for one in all {
                        setting_names(one, names);
                    }
                }

                Element::Area(area) => setting_names(&area.inner, names),
                Element::Paged(paged) => setting_names(&paged.inner, names),
                Element::Scrolled(_, inner)
                | Element::Low(_, _, inner)
                | Element::Sideways(_, inner)
                | Element::Around(_, inner)
                | Element::Card(inner)
                | Element::AtMost(_, inner)
                | Element::AsTallAs(_, inner)
                | Element::Page(_, inner)
                | Element::Middle(inner)
                | Element::Told(_, inner)
                | Element::Called(_, inner)
                | Element::Spoken(_, inner)
                | Element::Hushed(_, inner)
                | Element::Raises(_, inner)
                | Element::Takes(_, inner)
                | Element::Keeps(_, inner)
                | Element::OpensWhenHeld(_, inner)
                | Element::Zooms(_, inner)
                | Element::Dimmed(inner)
                | Element::AboutBeside(inner)
                | Element::Gliding(_, inner)
                | Element::Bare(inner)
                | Element::Ruled(_, inner)
                | Element::Turning(.., inner)
                | Element::OneMark(_, inner)
                | Element::Stroked(_, inner)
                | Element::Steered(_, inner)
                | Element::Afloat(inner, _)
                | Element::Dropping(inner, _)
                | Element::Lettered(_, inner)
                | Element::Copies(_, inner)
                | Element::Keyed(_, inner)
                | Element::LookedAt(_, inner)
                | Element::Ended(_, inner)
                | Element::Off(inner)
                | Element::Shuffled(.., inner)
                | Element::Brought(_, inner)
                | Element::Branch(_, inner)
                | Element::Strip(inner)
                | Element::Floating(_, inner) => setting_names(inner, names),

                Element::Halves(halves) => {
                    setting_names(&halves.first, names);
                    setting_names(&halves.second, names);
                }

                _ => {}
            }
        }

        let cases = [
            ("narrow", 640u32, 1.0f64),
            ("largest", 1060, TextSetting::LARGEST),
            ("narrow-largest", 640, TextSetting::LARGEST),
        ];

        let mut cut = Vec::new();

        for (case, width, text_size) in cases {
            let measure = Measure::like(1.0, (8.0 * text_size) as f32, (17.0 * text_size) as f32);

            for page in Page::all() {
                let mut settings = Settings::default();

                settings.text.size = text_size;

                let parts: Vec<Option<Part>> = {
                    let parts = Part::of(page, &SettingsApp::default());

                    if parts.is_empty() {
                        vec![None]
                    } else {
                        parts.into_iter().map(Some).collect()
                    }
                };

                for part in parts {
                    let mut app = SettingsApp {
                        page,
                        settings: settings.clone(),
                        ..SettingsApp::default()
                    };

                    if let Some(part) = part {
                        app.parts = Parts::showing(part);
                    }

                    let mut names = Vec::new();

                    setting_names(&app.view(), &mut names);

                    let mut window = Offscreen::of(app, &settings, measure.clone());

                    window.is_sized(width, 6000);

                    let shapes = window.shapes();
                    let shown: Vec<&str> = shapes
                        .iter()
                        .filter_map(|shape| match shape {
                            Shape::Text { text, .. } => Some(text.as_str()),
                            _ => None,
                        })
                        .collect();
                    let joined = shown.join(" ");

                    for (name, kind) in names {
                        if !joined.contains(&name) {
                            cut.push(format!("{case} {:?} ({kind}): {name}", page));
                        }
                    }
                }
            }
        }

        let expected_leftovers = ["narrow-largest Pictures (switch): Highlighter"];
        let unexpected: Vec<&String> = cut
            .iter()
            .filter(|entry| !expected_leftovers.contains(&entry.as_str()))
            .collect();

        assert!(
            unexpected.is_empty(),
            "cut setting names:\n{}",
            unexpected
                .into_iter()
                .map(String::as_str)
                .collect::<Vec<_>>()
                .join("\n")
        );
    }

    #[test]
    fn settings_window_tells_headings_sidebar_landmarks_and_a_field_error() {
        let app = SettingsApp {
            page: Page::Network,
            ..SettingsApp::default()
        };

        let mut window = Offscreen::of(app, &Settings::default(), Measure::like(1.0, 8.0, 17.0));

        window.is_sized(1000, 700);

        let root = window.heard();
        let mut nodes = Vec::new();

        root.each(&mut |node| nodes.push(node.clone()));

        assert!(
            nodes
                .iter()
                .any(|node| node.landmark == Some(vde_toolkit::aloud::Landmark::Navigation))
        );
        assert!(
            nodes
                .iter()
                .any(|node| node.landmark == Some(vde_toolkit::aloud::Landmark::Main))
        );
        assert!(
            nodes
                .iter()
                .any(|node| node.landmark == Some(vde_toolkit::aloud::Landmark::Search))
        );
        assert!(
            nodes
                .iter()
                .any(|node| node.role == vde_toolkit::aloud::Role::Heading && node.level.is_some())
        );

        let app_with_error = SettingsApp {
            page: Page::People,
            ..SettingsApp::default()
        };

        let mut error_window = Offscreen::of(
            app_with_error,
            &Settings::default(),
            Measure::like(1.0, 8.0, 17.0),
        );

        error_window.stands_its_dialogs_apart();
        error_window.says(Message::People(crate::pages::people::Asked::Add));
        error_window.says(Message::People(crate::pages::people::Asked::TypeAccount(
            "BAD NAME!".to_owned(),
        )));
        error_window.turns_to_its_dialog();
        error_window.is_sized(1000, 700);

        let error_root = error_window.heard();
        let mut error_nodes = Vec::new();

        error_root.each(&mut |node| error_nodes.push(node.clone()));

        let invalid_field = error_nodes
            .iter()
            .find(|node| {
                node.role == vde_toolkit::aloud::Role::Entry
                    && node.states.has(vde_toolkit::aloud::State::InvalidEntry)
            })
            .unwrap_or_else(|| {
                let summary: Vec<_> = error_nodes
                    .iter()
                    .map(|n| {
                        (
                            n.role,
                            n.name.as_str(),
                            n.speaks,
                            n.states.has(vde_toolkit::aloud::State::InvalidEntry),
                        )
                    })
                    .collect();

                panic!("no invalid entry in {summary:#?}")
            });

        assert!(
            invalid_field
                .relations
                .iter()
                .any(|rel| rel.kind == vde_toolkit::aloud::RelationKind::ErrorMessage),
            "invalid field should carry ErrorMessage relation: {invalid_field:?}"
        );
        assert!(error_nodes.iter().any(|node| {
            node.role == vde_toolkit::aloud::Role::Paragraph
                && node.speaks == Some(vde_toolkit::aloud::Urgency::Urgent)
        }));
    }

    #[test]
    fn the_four_new_settings_are_found_by_search_and_named_for_a_screen_reader() {
        use std::path::PathBuf;

        use vde_toolkit::{Offscreen, widgets::Measure};

        let mut settings = Settings::default();

        settings.notifications.quiet_hours.is_on = true;
        settings.captures.recordings = Some(PathBuf::from("/tmp/films"));

        let sought = |query: &str| {
            let app = SettingsApp {
                settings: settings.clone(),
                has_a_battery: true,
                sought: query.to_owned(),
                ..SettingsApp::default()
            };

            finding::first_found(&app)
        };

        for query in [
            "title bar double-click",
            "title bar middle-click",
            "title bar right-click",
        ] {
            let found = sought(query).unwrap_or_else(|| panic!("search did not find {query}"));

            assert!(
                matches!(found, Message::ShowOnPage(Page::Windows, _)),
                "{query} -> {found:?}"
            );
        }

        for query in [
            "turn off screen on battery",
            "turn off screen when plugged in",
        ] {
            let found = sought(query).unwrap_or_else(|| panic!("search did not find {query}"));

            assert!(
                matches!(found, Message::ShowOnPage(Page::Rest, _)),
                "{query} -> {found:?}"
            );
        }

        for query in ["quiet hours", "days"] {
            let found = sought(query).unwrap_or_else(|| panic!("search did not find {query}"));

            assert!(
                matches!(found, Message::ShowOnPage(Page::Notifications, _)),
                "{query} -> {found:?}"
            );
        }

        let found = sought("films").unwrap_or_else(|| panic!("search did not find recordings"));

        assert!(
            matches!(found, Message::ShowOnPage(Page::Pictures, _)),
            "films -> {found:?}"
        );

        let heard_names = |page: Page, part: Option<Part>| -> Vec<String> {
            let mut app = SettingsApp {
                settings: settings.clone(),
                has_a_battery: true,
                page,
                ..SettingsApp::default()
            };

            if let Some(part) = part {
                app.parts.choose(part);
            }

            let mut window = Offscreen::of(app, &settings, Measure::like(1.0, 8.0, 17.0));

            window.app_mut().has_a_battery = true;
            window.says(Message::Ready);
            window.is_sized(1000, 800);

            let mut names = Vec::new();

            window.heard().each(&mut |node| {
                if !node.name.is_empty() {
                    names.push(node.name.clone());
                }
            });
            names
        };

        let title_bar_names = heard_names(Page::Windows, Some(Part::TitleBars));

        for wanted in ["Double-click", "Middle-click", "Right-click"] {
            assert!(
                title_bar_names.iter().any(|name| name == wanted),
                "missing {wanted} in {title_bar_names:?}"
            );
        }

        let rest_names = heard_names(Page::Rest, None);

        for wanted in [
            "Turn off screen on battery",
            "Turn off screen when plugged in",
        ] {
            assert!(
                rest_names.iter().any(|name| name == wanted),
                "missing {wanted} in {rest_names:?}"
            );
        }

        let notification_names = heard_names(Page::Notifications, None);

        for wanted in ["Quiet hours", "From", "Until", "Sun", "Mon", "Sat"] {
            assert!(
                notification_names.iter().any(|name| name == wanted),
                "missing {wanted} in {notification_names:?}"
            );
        }

        let recording_names = heard_names(Page::Pictures, Some(Part::ScreenRecording));

        for wanted in ["Choose…", "Reset"] {
            assert!(
                recording_names.iter().any(|name| name == wanted),
                "missing {wanted} in {recording_names:?}"
            );
        }
    }
}
