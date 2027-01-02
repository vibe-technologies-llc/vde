use std::{env, rc::Rc, sync::mpsc::channel, thread, time::Instant};

use vde_config::{Pane, Settings, state_file};
use vde_core::{Chord, DeviceNumber, Edge, KeyEvent, Modifiers, Picture, Size};
use vde_render::Renderer;
use vde_theme::{Appearance, Theme};
use vde_wayland::{
    Bearing, Files, Hung, KnownPlace, Opening, PointerButton, Screen, Station, Wire,
};
use vde_widgets::{
    Asked, Beside, Book, Entry, Icon, Measure, Rect, Sketch, Standing, TabId, TabSign, Tabs,
};

use crate::{
    about::About,
    desk::Desk,
    desktop::Desktop,
    element::{Dialog, Element, Heading, Leaf, Menus, Stretches, Tone},
    error::{Error, Result},
    face::Views,
    house::{House, Parcel},
    launched::StandsAt,
    stepping::Stepping,
    window::{Ended, Window},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Place {
    #[default]
    Window,
    Panel {
        edge: Edge,
        thickness: u32,
        bearing: Bearing,
        yields: bool,
    },
    Wallpaper,
    Overlay,
    Notices,
    Level,
    List,
    Lock,
    Cover,
    Keyboard {
        name: &'static str,
        kept_free: u32,
        lies: (u32, u32),
    },
    NoneYet,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabAsked {
    Open,
    Focus(TabId),
    Close(TabId),
    Move(TabId, usize),
    OpenTheSettings,
    LeaveTheSettings,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SettingsTab {
    #[default]
    Closed,
    Behind,
    InFront,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Input<'a> {
    Key(&'a KeyEvent),
    Text(&'a str),
    Held(Modifiers),
    Pointed(Option<(f32, f32)>),
    Pressed((f32, f32), PointerButton),
    Released((f32, f32), PointerButton),
    Wheeled((f32, f32), f32),
    Rested((f32, f32)),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Heeded {
    #[default]
    Not,
    AsBefore,
    Anew,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Asking {
    pub unless_typed: &'static str,
    pub nothing: &'static str,
    pub is_in_two_lines: bool,
    pub hangs_at: Option<(i32, i32)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command<M> {
    pub icon: Icon,
    pub name: String,
    pub about: String,
    pub sort: Option<&'static str>,
    pub chord: Option<Chord>,
    pub picture: Option<Picture>,
    pub beside: Vec<Beside<M>>,
    pub standing: Standing,
    pub means: M,
}

#[derive(Clone)]
pub struct TitleButton<M> {
    pub icon: Icon,
    pub name: &'static str,
    pub chord: Option<Chord>,
    pub tone: Tone,
    pub means: Option<M>,
    pub menu: Option<Menus<M>>,
    pub raises: Option<&'static str>,
    pub said: Option<&'static str>,
    pub is_on: bool,
    pub looks: Option<Looking>,
}

#[derive(Clone)]
pub struct TitleWord<M> {
    pub text: String,
    pub told: String,
    pub menu: Option<Menus<M>>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Looking {
    Closer(String, f32),
    HowClose(String),
}

impl Looking {
    pub(crate) fn canvas(&self) -> &str {
        match self {
            Self::Closer(canvas, _) | Self::HowClose(canvas) => canvas,
        }
    }
}

pub struct Ready {
    wire: Wire,
    renderer: Rc<Renderer>,
    desktop: Rc<Desktop>,
}

#[derive(Clone, Debug)]
pub enum Voiced<M> {
    Field {
        rect: Rect,
        name: String,
        text: String,
        anchor: usize,
        caret: usize,
    },

    Item {
        rect: Rect,
        name: String,
        about: String,
        place: (usize, usize),
        is_chosen: bool,
        means: M,
    },

    Words {
        rect: Rect,
        words: String,
    },
}

pub trait App {
    type Message: Clone + 'static;

    fn title(&self) -> String;

    fn icon(&self) -> Option<Picture> {
        None
    }

    fn screen(&self) -> Option<String> {
        None
    }

    fn is_found_where_it_was(&self) -> bool {
        false
    }

    fn view(&self) -> Element<Self::Message>;

    fn catches_up(&mut self) -> bool {
        false
    }

    fn catches_up_at(&self) -> Option<Instant> {
        None
    }

    fn draw_what_is_behind(&self, _whole: Rect, _on: &mut Sketch<'_>) {}

    fn hears(
        &mut self,
        _input: Input<'_>,
        _whole: Rect,
        _measure: &Measure,
        _desk: &mut Desk<Self::Message>,
    ) -> Heeded {
        Heeded::Not
    }

    fn card(&self, _whole: Rect, _measure: &Measure) -> Option<Rect> {
        None
    }

    fn update(&mut self, message: Self::Message, desk: &mut Desk<Self::Message>);

    fn leaf(&self, _name: &str) -> Option<Leaf<Self::Message>> {
        None
    }

    fn is_a_list(&self, _leaf: &str) -> bool {
        false
    }

    fn leaf_opens_above(&self, _leaf: &str) -> bool {
        false
    }

    fn opens_above(&self) -> Option<f32> {
        None
    }

    fn grows_out_of_the_bar(&self, _leaf: &str) -> bool {
        false
    }

    fn stands_at(&self, _leaf: &str) -> StandsAt {
        StandsAt::ItsButton
    }

    fn keys_came(&mut self, _desk: &mut Desk<Self::Message>) {}

    fn keys_left(&mut self, _desk: &mut Desk<Self::Message>) {}

    fn comes_into_sight(&mut self, _is_in_sight: bool, _desk: &mut Desk<Self::Message>) {}

    fn is_fitted(&mut self, _width: f32, _height: f32) -> bool {
        false
    }

    fn is_lit(&mut self, _times_white: f64) {}

    fn is_of_cards(&self, _leaf: &str) -> bool {
        false
    }

    fn stays_at_the_end(&self, _region: &str) -> bool {
        false
    }

    fn stretches(&self, _leaf: &str) -> Option<Stretches<Self::Message>> {
        None
    }

    fn backs_out(&self, _leaf: &str) -> Option<Self::Message> {
        None
    }

    fn stepped(&self, _stepping: Stepping, _region: Option<&str>) -> Option<Self::Message> {
        None
    }

    fn pointer(&self) -> &'static str {
        "crosshair"
    }

    fn strokes_past_its_edges(&self) -> bool {
        false
    }

    fn dialog(&self) -> Option<Dialog<Self::Message>> {
        None
    }

    fn heading_of_the_dialog(&self) -> Option<Heading> {
        None
    }

    fn lies(&mut self, _marked: &[(String, vde_core::Rect)]) {}

    fn leaf_turned(
        &mut self,
        _name: &'static str,
        _is_open: bool,
        _desk: &mut Desk<Self::Message>,
    ) {
    }

    fn asked_to_close(&mut self, desk: &mut Desk<Self::Message>) {
        desk.close();
    }

    fn pasted(&mut self, _files: Files, _desk: &mut Desk<Self::Message>) {}

    fn carrying_ends(&mut self, _is_dropped: bool, _desk: &mut Desk<Self::Message>) {}

    fn carry_deferred(&mut self, _desk: &mut Desk<Self::Message>) -> bool {
        false
    }

    fn takes_a_card(&self, _leaf: &str) -> bool {
        false
    }

    fn keeps_what_is_brought(&self) -> bool {
        false
    }

    fn page(&self) -> String {
        String::new()
    }

    fn settled(&mut self, _settings: &Settings, _desk: &mut Desk<Self::Message>) {}

    fn begin(&mut self, _desk: &mut Desk<Self::Message>) {}

    fn place(&self) -> Place {
        Place::Window
    }

    fn lets_presses_through(&self) -> bool {
        false
    }

    fn is_a_question(&self) -> bool {
        false
    }

    fn waits_for_an_answer(&self) -> bool {
        self.is_a_question()
    }

    fn hangs_at(&self) -> Option<String> {
        None
    }

    fn pane(&self) -> Option<Pane> {
        match self.place() {
            Place::Panel { .. } => Some(Pane::Taskbar),
            Place::Keyboard { kept_free, .. } if kept_free > 0 => Some(Pane::Taskbar),
            Place::Notices | Place::Level | Place::Keyboard { .. } => Some(Pane::Notice),
            Place::List => Some(Pane::Search),
            _ => None,
        }
    }

    fn is_worked_by_screen_readers(&self) -> bool {
        true
    }

    fn voiced(&self, _whole: Rect, _measure: &Measure) -> Vec<Voiced<Self::Message>> {
        Vec::new()
    }

    fn parent(&self) -> Option<String> {
        None
    }

    fn size(&self) -> Size {
        Size {
            width: 800,
            height: 560,
        }
    }

    fn size_within(&self, most: Size) -> Size {
        let Size { width, height } = self.size();

        Size {
            width: width.min(most.width),
            height: height.min(most.height),
        }
    }

    fn least_size(&self) -> Size {
        Size {
            width: 320,
            height: 200,
        }
    }

    fn appearance(&self) -> Option<Appearance> {
        None
    }

    fn theme(&self, desktop: Theme) -> Theme {
        desktop
    }

    fn commands(&self) -> Vec<Command<Self::Message>> {
        Vec::new()
    }

    fn asks_for_a_command_by(&self) -> Option<Asking> {
        None
    }

    fn is_asked_for_a_command(&mut self, _typed: &str, _desk: &mut Desk<Self::Message>) {}

    fn asks_to_sweep(&self) -> Option<(&'static str, Self::Message)> {
        None
    }

    fn menu(&self) -> Vec<Vec<Entry<Self::Message>>> {
        Vec::new()
    }

    fn has_settings(&self) -> bool {
        false
    }

    fn title_buttons(&self) -> Vec<TitleButton<Self::Message>> {
        Vec::new()
    }

    fn settings_tab(&self) -> SettingsTab {
        SettingsTab::Closed
    }

    fn opens_its_settings(&self) -> Option<Self::Message> {
        None
    }

    fn about(&self) -> Option<About> {
        None
    }

    fn title_before(&self) -> Option<(String, Self::Message)> {
        None
    }

    fn title_beside(&self) -> Option<String> {
        None
    }

    fn title_word(&self) -> Option<TitleWord<Self::Message>> {
        None
    }

    fn hides_the_tabs(&self) -> bool {
        false
    }

    fn has_its_tabs_at_the_side(&self) -> bool {
        false
    }

    fn title_over_the_side(&self) -> String {
        self.title()
    }

    fn tabs(&self) -> Option<&Tabs> {
        None
    }

    fn sign_of_tab(&self, _tab: TabId) -> Option<TabSign> {
        None
    }

    fn tab_asked(&mut self, _asked: TabAsked, _desk: &mut Desk<Self::Message>) {}

    fn menu_of_tab(&self, _tab: TabId) -> Vec<Vec<Entry<Self::Message>>> {
        Vec::new()
    }

    fn menu_of_new_tab(&self) -> Vec<Vec<Entry<Self::Message>>> {
        Vec::new()
    }

    fn can_give_away(&self, _tab: TabId) -> bool {
        false
    }

    fn tab_leaves(&mut self, _tab: TabId, _desk: &mut Desk<Self::Message>) -> Option<Parcel> {
        None
    }

    fn tab_arrives(&mut self, _parcel: Parcel, _place: usize, _desk: &mut Desk<Self::Message>) {}

    fn glimpse_of(&self, _tab: TabId) -> Vec<String> {
        Vec::new()
    }

    fn book(&self) -> Option<&dyn Book> {
        None
    }

    fn view_of_the_section(&self, _section: usize) -> Option<Element<Self::Message>> {
        None
    }

    fn section_turned(&mut self, _section: Option<usize>, _desk: &mut Desk<Self::Message>) {}

    fn book_asked(&mut self, _asked: Asked, _desk: &mut Desk<Self::Message>) {}
}

enum News {
    Screen(Screen),
    Ended(Result<()>),
    Lost,
}

impl Place {
    pub const fn shows_cards(self) -> bool {
        matches!(self, Self::Notices | Self::Level)
    }

    fn station<A: App>(self, app: &A) -> Result<Option<Station>> {
        match self {
            Self::Window => Ok(None),
            Self::Panel {
                edge,
                thickness,
                bearing,
                ..
            } => Ok(Some(Station::Panel {
                edge,
                thickness,
                bearing,
            })),
            Self::Wallpaper => Ok(Some(Station::Wallpaper)),
            Self::Overlay => Ok(Some(Station::Overlay)),
            Self::Notices | Self::Keyboard { .. } => Ok(Some(Station::Notices)),
            Self::Level => Ok(Some(Station::Level)),
            Self::List => Ok(Some(Station::List)),
            Self::Lock => Ok(Some(Station::Lock)),
            Self::Cover => Ok(Some(Station::Cover)),
            Self::NoneYet => Err(Error::NoPlaceYet { title: app.title() }),
        }
    }
}

impl<M> TitleButton<M> {
    pub const fn of(icon: Icon, name: &'static str) -> Self {
        Self {
            icon,
            name,
            chord: None,
            tone: Tone::Plain,
            means: None,
            menu: None,
            raises: None,
            said: None,
            is_on: false,
            looks: None,
        }
    }

    pub fn told(&self) -> String {
        match self.chord {
            Some(chord) => format!("{}\t{chord}", self.name),
            None => self.name.to_owned(),
        }
    }
}

impl<M> Command<M> {
    #[must_use]
    pub fn standing(self, standing: Standing) -> Self {
        Self { standing, ..self }
    }

    pub fn new(icon: Icon, name: impl Into<String>, means: M) -> Self {
        Self {
            icon,
            name: name.into(),
            about: String::new(),
            sort: None,
            chord: None,
            picture: None,
            beside: Vec::new(),
            standing: Standing::AsSought,
            means,
        }
    }

    #[must_use]
    pub fn on(self, chord: Chord) -> Self {
        Self {
            chord: Some(chord),
            ..self
        }
    }

    #[must_use]
    pub fn pictured(self, picture: Option<Picture>) -> Self {
        Self { picture, ..self }
    }

    #[must_use]
    pub fn beside(mut self, icon: Icon, is_on: bool, means: M) -> Self {
        self.beside.push(Beside { icon, is_on, means });
        self
    }

    #[must_use]
    pub fn sorted_as(self, sort: &'static str) -> Self {
        Self {
            sort: Some(sort),
            ..self
        }
    }

    #[must_use]
    pub fn about(self, about: impl Into<String>) -> Self {
        Self {
            about: about.into(),
            ..self
        }
    }
}

impl<M> From<Command<M>> for Entry<M> {
    fn from(command: Command<M>) -> Self {
        Self {
            means: command.means,
            icon: command.icon,
            text: command.name,
            about: command.about,
            chords: command
                .chord
                .iter()
                .map(ToString::to_string)
                .chain(command.sort.map(str::to_owned))
                .collect(),
            marked: None,
        }
    }
}

pub fn run<A: App>(app: A) -> Result<()> {
    let station = app.place().station(&app)?;

    Ready::new()?.show(app, station, None)
}

pub fn run_on_every_screen<A: App + 'static>(
    made: impl Fn() -> A + Clone + Send + 'static,
) -> Result<()> {
    run_on_each_screen(move |_| made())
}

pub fn run_on_each_screen<A: App + 'static>(
    made: impl Fn(Screen) -> A + Clone + Send + 'static,
) -> Result<()> {
    run_on_all(move |_, screen| made(screen))
}

pub fn run_on_each_named_screen<A: App + 'static>(
    made: impl Fn(Option<String>) -> A + Clone + Send + 'static,
) -> Result<()> {
    run_on_all(move |wire, screen| made(wire.name_of(screen)))
}

fn run_on_all<A: App + 'static>(
    made: impl Fn(&Wire, Screen) -> A + Clone + Send + 'static,
) -> Result<()> {
    let settings = Settings::load()?;
    let wire = reached()?;
    let (screens, _enough) = wire.screens_to_come()?;
    let (tells, told) = channel();
    let finds = tells.clone();
    let mut shown = 0_usize;

    thread::spawn(move || {
        for screen in screens {
            if finds.send(News::Screen(screen)).is_err() {
                return;
            }
        }

        let _ = finds.send(News::Lost);
    });

    loop {
        match told.recv() {
            Ok(News::Screen(screen)) => {
                let (wire, settings, ends) = (wire.clone(), settings.clone(), tells.clone());
                let made = made.clone();

                shown += 1;
                thread::spawn(move || {
                    let app = made(&wire, screen);
                    let done = app.place().station(&app).and_then(|station| {
                        Ready::over(wire, settings)?.show(app, station, Some(screen))
                    });

                    ends.send(News::Ended(done))
                });
            }

            Ok(News::Ended(Err(Error::ScreenGone { .. }) | Ok(()))) if shown > 1 => shown -= 1,
            Ok(News::Ended(done)) => return done,
            Ok(News::Lost) | Err(_) => return Err(Error::NoScreen),
        }
    }
}

impl Ready {
    pub fn new() -> Result<Self> {
        let settings = Settings::load()?;

        Self::over(reached()?, settings)
    }

    pub fn settings(&self) -> Rc<Settings> {
        self.desktop.has_news();
        self.desktop.settings()
    }

    pub fn wait_until_lost(&self) -> impl FnOnce() + Send + 'static {
        let wire = self.wire.clone();

        move || wire.wait_until_lost()
    }

    pub fn run<A: App>(&self, app: A) -> Result<()> {
        let station = app.place().station(&app)?;

        self.show(app, station, None)
    }

    pub fn has_screen(&self, name: &str) -> bool {
        self.wire.screen_named(name).is_some()
    }

    pub(crate) fn over(wire: Wire, settings: Settings) -> Result<Self> {
        let desktop = Desktop::heard(settings);
        let card = wire.main_device()?.map(DeviceNumber::of);
        let renderer = Renderer::open(card)?;

        renderer.letters().measure(1.0);

        Ok(Self {
            renderer: Rc::new(renderer),
            desktop: Rc::new(desktop),
            wire,
        })
    }

    fn wait_for_a_screen(&self) -> Result<()> {
        let (mut screens, _enough) = self.wire.screens_to_come()?;

        screens.next().map(|_| ()).ok_or(Error::NoScreen)
    }

    pub(crate) fn show_lodged<A: App>(
        &self,
        app: A,
        house: &House,
        (token, hung): (Option<String>, Option<Hung>),
        (size, views): (Option<(u32, u32)>, Option<Views>),
    ) -> Result<()> {
        let name = own_name();
        let title = app.title();

        let opening = Opening {
            app_id: &name,
            title: &title,
            token,
            hung,
        };
        let is_new_here = opening.hung.is_none() && size.is_none() && views.is_none();
        let place = known_place(&app).filter(|_| is_new_here);

        let window = vde_wayland::Window::open_where_it_was(&self.wire, opening, place)?;

        Window::new(
            app,
            window,
            Rc::clone(&self.renderer),
            Rc::clone(&self.desktop),
            Some(house.door()),
        )?
        .lodged(house, size, views)
        .run()?;

        Ok(())
    }

    fn show<A: App>(&self, app: A, station: Option<Station>, screen: Option<Screen>) -> Result<()> {
        let name = own_name();
        let title = app.title();
        let screen = screen.or_else(|| self.wire.screen_named(&app.screen()?));

        let opening = Opening {
            app_id: &name,
            title: &title,
            token: env::var("XDG_ACTIVATION_TOKEN").ok(),
            hung: None,
        };

        let window = if let Some(station) = station {
            if screen.is_none() {
                self.wait_for_a_screen()?;
            }

            vde_wayland::Window::station(&self.wire, opening, station, screen)?
        } else {
            let place = known_place(&app);

            vde_wayland::Window::open_where_it_was(&self.wire, opening, place)?
        };

        let ended = Window::new(
            app,
            window,
            Rc::clone(&self.renderer),
            Rc::clone(&self.desktop),
            None,
        )?
        .run()?;
        let is_a_fixture = matches!(station, Some(Station::Panel { .. } | Station::Wallpaper));

        if is_a_fixture && ended == Ended::ByTheCompositor {
            Err(Error::ScreenGone { title })
        } else {
            Ok(())
        }
    }
}

pub fn once_there_is_a_screen(name: String, told: impl FnOnce() + Send + 'static) -> Result<()> {
    let wire = reached()?;
    let (screens, enough) = wire.screens_to_come()?;

    thread::spawn(move || {
        let _enough = enough;

        for _ in screens {
            if wire.screen_named(&name).is_some() {
                told();
                return;
            }
        }
    });
    Ok(())
}

fn known_place(app: &impl App) -> Option<KnownPlace> {
    const FOLDER: &str = "vde/windows";

    app.is_found_where_it_was()
        .then(|| KnownPlace::free_in(&state_file(FOLDER)?, &own_name()))
        .flatten()
}

pub fn own_name() -> String {
    env::current_exe()
        .ok()
        .and_then(|path| Some(path.file_name()?.to_string_lossy().into_owned()))
        .unwrap_or_default()
}

pub fn reached() -> Result<Wire> {
    let wire = Wire::reached(|work| {
        thread::spawn(work);
    })?;

    Ok(wire)
}
