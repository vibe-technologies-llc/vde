use std::{
    collections::BTreeMap,
    env, fs, io,
    path::{Path, PathBuf},
    process,
    time::Duration,
};

use serde::{Deserialize, Serialize};
use vde_core::{Chord, Edge, Rgb};
use vde_theme::{Accent, Appearance, Theme, folders_like};
use vde_words::Language;

use crate::{
    bindings::Bindings,
    corners::Corners,
    ease::Ease,
    error::{Error, Result},
    films::Films,
    gamepads::Gamepad,
    glass::Glass,
    known,
    macros::{Macro, deserialize_macros},
    menus::QuickMenu,
    mice::MouseSettings,
    motion::Motion,
    night_light::NightLight,
    of_day::OfDay,
    pictures::Pictures,
    powers::Powers,
    protocols::Offered,
    rules::Rule,
    screens::Screen,
    session::Session,
    sound::Sound,
    start::Start,
    tablets::{DrawingTablet, Touchscreen},
    taskbar::{
        Apps, Clock, DesksLook, OwnItem, Part, Player, ProgressLook, Tray, usually_behind_the_arrow,
    },
    understood::{Skipped, understood},
    vpn::TunnelApps,
    weather::Weather,
};

pub const VERSION: u32 = 1;

const FILE: &str = "vde/settings.toml";

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Keyboard {
    pub layout: Option<String>,
    pub variant: String,
    pub options: Vec<String>,
    pub repeats_after: u32,
    pub repeats_a_second: u32,
    #[serde(rename = "numbers")]
    pub locks_numbers: bool,
}

#[derive(Deserialize)]
#[serde(remote = "Edge", rename_all = "kebab-case")]
enum EdgeName {
    Top,
    Bottom,
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Buttons {
    Names,
    Icons,
    #[default]
    OnlyTheActive,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Hours {
    #[default]
    Language,
    Twelve,
    TwentyFour,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum WeekBegins {
    #[default]
    Language,
    Monday,
    Tuesday,
    Wednesday,
    Thursday,
    Friday,
    Saturday,
    Sunday,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Time {
    pub hours: Hours,
    pub week_begins: WeekBegins,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Desks {
    pub count: u32,
    pub names: Vec<String>,
    #[serde(rename = "each-screen-its-own")]
    pub are_apart: bool,
    #[serde(rename = "follow-the-window")]
    pub follows_the_window: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Corner {
    TopLeft,
    Top,
    TopRight,
    BottomLeft,
    Bottom,
    #[default]
    BottomRight,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Hiding {
    #[default]
    Never,
    WhenTouched,
    Always,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shows {
    #[default]
    Always,
    BehindTheArrow,
    Never,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OwnSign {
    Music,
    Clipboard,
    Drives,
    Microphone,
    LitScreen,
    Bluetooth,
    Network,
    Sound,
    Power,
    Notifications,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Panel {
    pub screen: Option<String>,
    #[serde(rename = "everywhere")]
    pub is_everywhere: bool,
    #[serde(rename = "own-windows")]
    pub shows_only_its_windows: bool,
    #[serde(with = "EdgeName")]
    pub edge: Edge,
    pub thickness: u32,
    #[serde(rename = "floating")]
    pub floats: bool,
    #[serde(rename = "makes-way")]
    pub makes_way: bool,
    #[serde(rename = "hiding")]
    pub hides: Hiding,
    pub buttons: Buttons,
    #[serde(rename = "stacked")]
    pub is_stacked: bool,
    #[serde(rename = "previews")]
    pub shows_previews: bool,
    pub pinned: Vec<String>,
    pub put_away: Vec<String>,
    pub never_shown: Vec<String>,
    pub icon_order: Vec<String>,
    #[serde(deserialize_with = "known::each_once")]
    pub parts: Vec<Part>,
    pub removed: Option<Vec<Part>>,
    pub clock: Clock,
    pub apps: Apps,
    pub tray: Tray,
    pub player: Player,
    #[serde(rename = "desktops-as")]
    pub desks_look: DesksLook,
    #[serde(rename = "progress-as")]
    pub progress_look: ProgressLook,
    pub own: Vec<OwnItem>,
    #[serde(rename = "locked")]
    pub is_locked: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum TitleBars {
    #[default]
    Small,
    Usual,
    Large,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Switcher {
    #[default]
    Pictures,
    Icons,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum TitleBarClick {
    Maximize,
    Minimize,
    SendBehind,
    StayOnTop,
    Close,
    Menu,
    Nothing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Windows {
    pub title_bars: TitleBars,
    #[serde(rename = "icons")]
    pub shows_icons: bool,
    pub buttons: TitleButtons,
    pub double_click: TitleBarClick,
    pub middle_click: TitleBarClick,
    pub right_click: TitleBarClick,
    pub switcher: Switcher,
    pub x11_scale: X11Scale,
    pub typing: Typing,
    pub typing_after: u32,
    pub comes_forward: bool,
    pub come_back: bool,
    pub open_on_the_main_screen: bool,
    #[serde(rename = "arranged")]
    pub are_arranged: bool,
    pub darkens_unused: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Tiles {
    #[default]
    Cards,
    NoGaps,
    WithNames,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(from = "WishedSideBySide")]
pub struct SideBySide {
    pub look: Tiles,
    pub gap: u32,
    pub corners: u32,
    pub marks_the_used: bool,
    pub others_are_paler_by: u32,
    pub has_title_bars: bool,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
struct WishedSideBySide {
    look: Tiles,
    gap: Option<u32>,
    corners: Option<u32>,
    marked: Option<bool>,
    paler: Option<u32>,
    title_bars: Option<bool>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum TitleButtons {
    #[default]
    Right,
    Left,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Typing {
    #[default]
    Click,
    Follows,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum X11Scale {
    #[default]
    Sharp,
    Stretched,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Opens {
    #[default]
    Menu,
    Search,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Arranged {
    #[default]
    Grid,
    List,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum LetterSpacing {
    #[default]
    Usual,
    Wider,
    Widest,
}

impl LetterSpacing {
    pub const fn em(self) -> f32 {
        match self {
            Self::Usual => 0.0,
            Self::Wider => 0.06,
            Self::Widest => 0.12,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum LineSpacing {
    #[default]
    Usual,
    Wider,
    Widest,
}

impl LineSpacing {
    pub const fn times(self) -> f32 {
        match self {
            Self::Usual => 0.0,
            Self::Wider => 1.35,
            Self::Widest => 1.5,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Text {
    pub font: Option<String>,
    pub fixed_font: Option<String>,
    pub size: f64,
    pub fixed_size: Option<f64>,
    pub letter_spacing: LetterSpacing,
    pub line_spacing: LineSpacing,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct OwnText {
    pub font: Option<String>,
    pub fixed_font: Option<String>,
    pub text_size: Option<f64>,
    pub fixed_text_size: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Icons {
    pub theme: Option<String>,
    pub folders: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Pace {
    #[default]
    Even,
    Grows,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Pointer {
    pub theme: Option<String>,
    pub size: Option<u32>,
    pub speed: f64,
    pub pace: Pace,
    pub scroll_speed: f64,
    #[serde(rename = "natural-scrolling")]
    pub scrolls_naturally: bool,
    #[serde(rename = "left-handed")]
    pub is_left_handed: bool,
    #[serde(rename = "middle-button-scrolls")]
    pub scrolls_with_the_middle_held: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Clicks {
    #[default]
    ByFingers,
    ByPlace,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Touchpad {
    #[serde(rename = "on")]
    pub is_on: bool,
    pub speed: f64,
    pub pace: Pace,
    pub scroll_speed: f64,
    #[serde(rename = "natural-scrolling")]
    pub scrolls_naturally: bool,
    pub taps: bool,
    pub drags_after_a_tap: bool,
    pub clicks: Clicks,
    pub rests_while_typing: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Vpn {
    pub trusted: Vec<String>,
    pub tunnels: BTreeMap<String, TunnelApps>,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Weekday {
    Monday,
    Tuesday,
    Wednesday,
    Thursday,
    Friday,
    Saturday,
    Sunday,
}

impl Weekday {
    pub const ALL: [Self; 7] = [
        Self::Monday,
        Self::Tuesday,
        Self::Wednesday,
        Self::Thursday,
        Self::Friday,
        Self::Saturday,
        Self::Sunday,
    ];
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct QuietHours {
    #[serde(rename = "on")]
    pub is_on: bool,
    pub from: OfDay,
    pub until: OfDay,
    #[serde(deserialize_with = "known::each_once")]
    pub days: Vec<Weekday>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Notifications {
    pub corner: Corner,
    pub at_most: u32,
    pub seconds: u32,
    #[serde(rename = "quiet")]
    pub is_quiet: bool,
    pub quiet_hours: QuietHours,
    pub quiet_while_filmed: bool,
    pub quiet_in_full_screen: bool,
    pub silenced: Vec<String>,
    pub sounds: bool,
    pub sound_theme: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum WhenEmpty {
    #[default]
    Sleep,
    Hibernate,
    Nothing,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Lid {
    #[default]
    Sleep,
    Lock,
    ScreensOff,
    Nothing,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Rest {
    pub darkens_after: u32,
    pub darkens_after_on_battery: Option<u32>,
    pub locks: bool,
    pub locks_when_left: bool,
    pub finger_opens: bool,
    pub shows_what_plays: bool,
    pub sleeps_on_battery: u32,
    pub sleeps_on_power: u32,
    pub when_empty: WhenEmpty,
    pub lid: Lid,
    pub ignores_lid_with_screen: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Sorted {
    #[default]
    Name,
    Size,
    Kind,
    Changed,
    Created,
    Permissions,
    Owner,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Detail {
    Size,
    Kind,
    Changed,
    Created,
    Permissions,
    Owner,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum SidePart {
    Places,
    Favourites,
    Drives,
    Network,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum InTheMenu {
    NewFolder,
    NewFile,
    NewTab,
    OpenBeside,
    Terminal,
    WhatFillsIt,
    CopyThePath,
    Favourite,
    Pack,
    Sorting,
    Hidden,
    Look,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Files {
    pub arranged: Arranged,
    pub sorted: Sorted,
    #[serde(rename = "falling")]
    pub is_falling: bool,
    #[serde(rename = "folders-first")]
    pub puts_folders_first: bool,
    #[serde(rename = "hidden-last")]
    pub puts_hidden_last: bool,
    #[serde(rename = "hidden")]
    pub shows_hidden: bool,
    #[serde(rename = "previews")]
    pub shows_previews: bool,
    #[serde(rename = "photos-by-day")]
    pub groups_photos_by_day: bool,
    pub icon_size: u32,
    pub row_size: u32,
    pub sidebar: Option<u32>,
    #[serde(deserialize_with = "known::each_once")]
    pub columns: Vec<Detail>,
    pub column_widths: BTreeMap<Detail, u32>,
    #[serde(deserialize_with = "known::each_once")]
    pub side_parts: Vec<SidePart>,
    pub side_order: Vec<String>,
    pub side_hidden: Vec<String>,
    #[serde(deserialize_with = "known::each_once")]
    pub menu: Vec<InTheMenu>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Preferences {
    pub sidebar: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Editor {
    pub wraps: bool,
    #[serde(rename = "numbers")]
    pub is_numbered: bool,
    pub zoom: u32,
    pub tab_width: u32,
    #[serde(rename = "spaces")]
    pub uses_spaces: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum PageColours {
    #[default]
    Original,
    Dark,
    LikeTheDesktop,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum PageFit {
    #[default]
    Width,
    Page,
    ActualSize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum PageLayout {
    #[default]
    One,
    Two,
    TwoAfterTheCover,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Pdf {
    pub colours: PageColours,
    pub fit: PageFit,
    pub layout: PageLayout,
    #[serde(rename = "continues")]
    pub goes_on_where_it_was: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum TerminalCursor {
    #[default]
    Block,
    Bar,
    Underline,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum TerminalRightClick {
    #[default]
    Menu,
    Paste,
    Extend,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum TerminalTabs {
    #[default]
    Top,
    Side,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Terminal {
    pub zoom: u32,
    pub colours: Option<String>,
    pub cursor: TerminalCursor,
    #[serde(rename = "scrollback")]
    pub scrollback_lines: u32,
    pub restores: bool,
    pub cursor_blinks: bool,
    pub weight: u32,
    pub ligatures: bool,
    pub padding: u32,
    pub shell: Option<String>,
    #[serde(rename = "bell")]
    pub rings: bool,
    #[serde(rename = "copy-on-select")]
    pub copies_on_select: bool,
    #[serde(rename = "apps-can-copy")]
    pub lets_programs_copy: bool,
    pub right_click: TerminalRightClick,
    pub asks_before_closing: bool,
    pub tabs: TerminalTabs,
    pub sidebar: Option<u32>,
    pub keys: BTreeMap<String, Chord>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Tasks {
    #[serde(rename = "each-core")]
    pub shows_each_core: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Clipboard {
    pub keeps: u32,
    pub pastes: bool,
    pub offers_downloads: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Keyring {
    pub asks: bool,
    pub locks_with_the_screen: bool,
    pub locks_after: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Captures {
    pub asks: bool,
    pub programs: BTreeMap<String, bool>,
    pub recordings: Option<PathBuf>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct RemoteControl {
    pub programs: BTreeMap<String, bool>,
    pub clipboard: BTreeMap<String, bool>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct InputCapture {
    pub programs: BTreeMap<String, bool>,
    pub clipboard: BTreeMap<String, bool>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct GlobalShortcuts {
    pub programs: BTreeMap<String, bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Day {
    pub follows: bool,
    pub when: Turns,
    pub light_from: OfDay,
    pub dark_from: OfDay,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Turns {
    Sun,
    #[default]
    Times,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Painted {
    #[default]
    Hills,
    Dusk,
    Lagoon,
    Ember,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Fitting {
    #[default]
    Filled,
    Fitted,
    Centred,
    Tiled,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Wall {
    pub picture: Option<PathBuf>,
    pub painted: Painted,
    pub fitting: Fitting,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct ScreenWallpaper {
    pub picture: Option<PathBuf>,
    pub painted: Option<Painted>,
    pub fitting: Option<Fitting>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Wallpaper {
    pub picture: Option<PathBuf>,
    pub painted: Painted,
    pub fitting: Fitting,
    pub accent: Option<Rgb>,
    pub screens: BTreeMap<String, ScreenWallpaper>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Settings {
    pub version: u32,
    pub appearance: Appearance,
    pub accent: Accent,
    #[serde(rename = "satin")]
    pub is_satin: bool,
    pub language: Option<Language>,
    pub task_manager: Option<String>,
    #[serde(rename = "colours-for-all")]
    pub dresses_others: bool,
    pub day: Day,
    pub night_light: NightLight,
    pub keyboard: Keyboard,
    pub keys: Bindings,
    #[serde(deserialize_with = "deserialize_macros")]
    pub macros: Vec<Macro>,
    pub screens: BTreeMap<String, Screen>,
    pub protocols: BTreeMap<String, Offered>,
    pub text: Text,
    pub programs: BTreeMap<String, OwnText>,
    pub icons: Icons,
    pub pointer: Pointer,
    pub mice: BTreeMap<String, MouseSettings>,
    pub touchpad: Touchpad,
    pub tablets: BTreeMap<String, DrawingTablet>,
    pub touchscreens: BTreeMap<String, Touchscreen>,
    pub gamepads: BTreeMap<String, Gamepad>,
    pub windows: Windows,
    pub side_by_side: SideBySide,
    pub rules: Vec<Rule>,
    pub corners: Corners,
    pub motion: Motion,
    pub glass: Glass,
    pub panel: Panel,
    #[serde(rename = "desktops")]
    pub desks: Desks,
    pub start: Start,
    pub quick_menu: QuickMenu,
    pub wallpaper: Wallpaper,
    pub notifications: Notifications,
    pub rest: Rest,
    pub time: Time,
    pub clipboard: Clipboard,
    pub keyring: Keyring,
    pub captures: Captures,
    pub remote_control: RemoteControl,
    pub input_capture: InputCapture,
    pub global_shortcuts: GlobalShortcuts,
    pub powers: Powers,
    pub files: Files,
    pub editor: Editor,
    pub pdf: Pdf,
    pub terminal: Terminal,
    pub tasks: Tasks,
    pub pictures: Pictures,
    pub films: Films,
    pub sound: Sound,
    pub weather: Weather,
    pub vpn: Vpn,
    pub ease: Ease,
    pub session: Session,
    #[serde(rename = "settings")]
    pub preferences: Preferences,
}

impl Default for Day {
    fn default() -> Self {
        Self {
            follows: false,
            when: Turns::default(),
            light_from: OfDay::at(7, 0),
            dark_from: OfDay::at(19, 0),
        }
    }
}

impl ScreenWallpaper {
    pub const fn is_empty(&self) -> bool {
        self.picture.is_none() && self.painted.is_none() && self.fitting.is_none()
    }
}

impl Wallpaper {
    pub fn is_the_same_as(&self, other: &Self) -> bool {
        (&self.picture, self.painted, self.fitting, &self.screens)
            == (&other.picture, other.painted, other.fitting, &other.screens)
    }

    pub fn for_screen(&self, screen: Option<&str>) -> Wall {
        let Some(own) = screen.and_then(|name| self.screens.get(name)) else {
            return Wall {
                picture: self.picture.clone(),
                painted: self.painted,
                fitting: self.fitting,
            };
        };
        let (picture, painted) = if own.picture.is_some() {
            (own.picture.clone(), own.painted.unwrap_or(self.painted))
        } else if let Some(painted) = own.painted {
            (None, painted)
        } else {
            (self.picture.clone(), self.painted)
        };

        Wall {
            picture,
            painted,
            fitting: own.fitting.unwrap_or(self.fitting),
        }
    }
}

impl Settings {
    pub fn theme(&self) -> Theme {
        self.theme_in(self.appearance)
    }

    pub fn theme_in(&self, appearance: Appearance) -> Theme {
        let accent = self.accent.seen_in(appearance, self.wallpaper.accent);

        let theme = Theme::of(appearance);

        if self.ease.is_in_high_contrast {
            theme.in_high_contrast().with_accent(accent)
        } else {
            theme.with_accent(accent).in_satin(self.is_satin)
        }
    }

    pub fn text_of(&self, program: &str) -> Text {
        let Some(own) = self.programs.get(program) else {
            return self.text.clone();
        };

        Text {
            font: own.font.clone().or_else(|| self.text.font.clone()),
            fixed_font: own
                .fixed_font
                .clone()
                .or_else(|| self.text.fixed_font.clone()),
            size: own.text_size.unwrap_or(self.text.size),
            fixed_size: own.fixed_text_size.or(self.text.fixed_size),
            letter_spacing: self.text.letter_spacing,
            line_spacing: self.text.line_spacing,
        }
    }

    pub fn accent_on_dark(&self) -> Rgb {
        self.theme_in(Appearance::Dark).accent
    }

    pub fn folders(&self) -> Option<String> {
        match self.icons.folders.as_str() {
            Icons::AS_THE_ACCENT => Some(folders_like(self.theme().accent).to_lowercase()),
            "" => None,
            colour => Some(colour.to_owned()),
        }
    }

    pub fn worn_icons(&self) -> &str {
        self.icons
            .theme
            .as_deref()
            .filter(|theme| *theme != Icons::OWN)
            .unwrap_or_else(|| Icons::own(self.appearance == Appearance::Dark))
    }
}

impl Icons {
    pub const AS_THE_ACCENT: &str = "accent";
    pub const OWN: &str = "VDE";
    pub const OWN_ON_LIGHT: &str = "VDE-Light";

    pub const fn own(is_on_dark: bool) -> &'static str {
        if is_on_dark {
            Self::OWN
        } else {
            Self::OWN_ON_LIGHT
        }
    }
}

impl Default for Icons {
    fn default() -> Self {
        Self {
            theme: None,
            folders: Self::AS_THE_ACCENT.to_owned(),
        }
    }
}

impl Windows {
    pub const LONGEST_REST: u32 = 1000;

    pub fn rests_before_typing(&self) -> Duration {
        Duration::from_millis(self.typing_after.min(Self::LONGEST_REST).into())
    }
}

impl Default for Windows {
    fn default() -> Self {
        Self {
            title_bars: TitleBars::Small,
            shows_icons: true,
            buttons: TitleButtons::Right,
            double_click: TitleBarClick::Maximize,
            middle_click: TitleBarClick::Nothing,
            right_click: TitleBarClick::Menu,
            x11_scale: X11Scale::Sharp,
            switcher: Switcher::Pictures,
            typing: Typing::Click,
            typing_after: 120,
            comes_forward: false,
            come_back: false,
            open_on_the_main_screen: false,
            are_arranged: false,
            darkens_unused: false,
        }
    }
}

impl From<WishedSideBySide> for SideBySide {
    fn from(wished: WishedSideBySide) -> Self {
        let usual = Self::of(wished.look);

        Self {
            look: wished.look,
            gap: wished.gap.unwrap_or(usual.gap),
            corners: wished.corners.unwrap_or(usual.corners),
            marks_the_used: wished.marked.unwrap_or(usual.marks_the_used),
            others_are_paler_by: wished.paler.unwrap_or(usual.others_are_paler_by),
            has_title_bars: wished.title_bars.unwrap_or(usual.has_title_bars),
        }
    }
}

impl Default for SideBySide {
    fn default() -> Self {
        Self::of(Tiles::default())
    }
}

impl SideBySide {
    pub const WIDEST: u32 = 40;
    pub const ROUNDEST: u32 = 24;
    pub const PALEST: u32 = 60;

    pub const fn of(look: Tiles) -> Self {
        let (gap, corners, others_are_paler_by) = match look {
            Tiles::Cards => (8, 10, 14),
            Tiles::NoGaps => (0, 0, 20),
            Tiles::WithNames => (6, 10, 0),
        };

        Self {
            look,
            gap,
            corners,
            marks_the_used: true,
            others_are_paler_by,
            has_title_bars: false,
        }
    }

    pub fn has_strips(&self) -> bool {
        self.look == Tiles::WithNames && !self.has_title_bars
    }

    pub fn gap(&self) -> i32 {
        self.gap.min(Self::WIDEST) as i32
    }

    pub fn corner(&self) -> f32 {
        self.corners.min(Self::ROUNDEST) as f32
    }

    pub fn others_are_seen_by(&self) -> f32 {
        1.0 - self.others_are_paler_by.min(Self::PALEST) as f32 / 100.0
    }
}

impl Default for Keyboard {
    fn default() -> Self {
        Self {
            layout: None,
            variant: String::new(),
            options: Vec::new(),
            repeats_after: 600,
            repeats_a_second: 25,
            locks_numbers: false,
        }
    }
}

impl Keyboard {
    pub const LONGEST_WAIT: u32 = 2000;
    pub const SHORTEST_WAIT: u32 = 100;
    pub const FASTEST: u32 = 100;

    pub fn repeats(&self) -> (u32, u32) {
        (
            self.repeats_a_second.min(Self::FASTEST),
            self.repeats_after
                .clamp(Self::SHORTEST_WAIT, Self::LONGEST_WAIT),
        )
    }
}

impl Default for Pointer {
    fn default() -> Self {
        Self {
            theme: None,
            size: None,
            speed: 0.0,
            pace: Pace::Even,
            scroll_speed: 1.0,
            scrolls_naturally: false,
            is_left_handed: false,
            scrolls_with_the_middle_held: false,
        }
    }
}

impl Default for Touchpad {
    fn default() -> Self {
        Self {
            is_on: true,
            speed: 0.0,
            pace: Pace::Grows,
            scroll_speed: 1.0,
            scrolls_naturally: true,
            taps: true,
            drags_after_a_tap: true,
            clicks: Clicks::ByFingers,
            rests_while_typing: true,
        }
    }
}

impl Default for Pdf {
    fn default() -> Self {
        Self {
            colours: PageColours::default(),
            fit: PageFit::default(),
            layout: PageLayout::default(),
            goes_on_where_it_was: true,
        }
    }
}

impl Default for Editor {
    fn default() -> Self {
        Self {
            wraps: true,
            is_numbered: true,
            zoom: Self::USUAL,
            tab_width: Self::USUAL_TAB_WIDTH,
            uses_spaces: true,
        }
    }
}

impl Editor {
    pub const SMALLEST: u32 = 50;
    pub const USUAL: u32 = 100;
    pub const LARGEST: u32 = 300;
    pub const USUAL_TAB_WIDTH: u32 = 4;

    pub fn zoomed(&self) -> u32 {
        self.zoom.clamp(Self::SMALLEST, Self::LARGEST)
    }
}

impl Default for Terminal {
    fn default() -> Self {
        Self {
            zoom: Self::USUAL,
            colours: None,
            cursor: TerminalCursor::default(),
            scrollback_lines: Self::USUAL_SCROLLBACK,
            restores: false,
            cursor_blinks: false,
            weight: Self::USUAL_WEIGHT,
            ligatures: false,
            padding: Self::USUAL_PADDING,
            shell: None,
            rings: true,
            copies_on_select: false,
            lets_programs_copy: true,
            right_click: TerminalRightClick::default(),
            asks_before_closing: true,
            tabs: TerminalTabs::default(),
            sidebar: None,
            keys: BTreeMap::new(),
        }
    }
}

impl Terminal {
    pub const SMALLEST: u32 = 50;
    pub const USUAL: u32 = 100;
    pub const LARGEST: u32 = 300;
    pub const USUAL_SCROLLBACK: u32 = 10_000;
    pub const MOST_SCROLLBACK: u32 = 1_000_000;
    pub const LIGHTEST: u32 = 100;
    pub const USUAL_WEIGHT: u32 = 400;
    pub const HEAVIEST: u32 = 900;
    pub const USUAL_PADDING: u32 = 8;
    pub const MOST_PADDING: u32 = 48;

    pub fn zoomed(&self) -> u32 {
        self.zoom.clamp(Self::SMALLEST, Self::LARGEST)
    }

    pub fn lines_kept(&self) -> u32 {
        self.scrollback_lines.min(Self::MOST_SCROLLBACK)
    }

    pub fn weighed(&self) -> u32 {
        self.weight.clamp(Self::LIGHTEST, Self::HEAVIEST)
    }

    pub fn padded(&self) -> u32 {
        self.padding.min(Self::MOST_PADDING)
    }
}

impl Default for Files {
    fn default() -> Self {
        Self {
            arranged: Arranged::default(),
            sorted: Sorted::default(),
            is_falling: false,
            puts_folders_first: true,
            puts_hidden_last: false,
            shows_hidden: false,
            shows_previews: true,
            groups_photos_by_day: true,
            icon_size: 96,
            row_size: 20,
            sidebar: None,
            columns: vec![Detail::Size, Detail::Kind, Detail::Changed],
            column_widths: BTreeMap::new(),
            side_parts: SidePart::ALL.to_vec(),
            side_order: Vec::new(),
            side_hidden: Vec::new(),
            menu: InTheMenu::USUALLY.to_vec(),
        }
    }
}

impl SidePart {
    pub const ALL: [Self; 4] = [Self::Places, Self::Favourites, Self::Drives, Self::Network];
}

impl InTheMenu {
    pub const ALL: [Self; 12] = [
        Self::NewFolder,
        Self::NewFile,
        Self::NewTab,
        Self::OpenBeside,
        Self::Terminal,
        Self::WhatFillsIt,
        Self::CopyThePath,
        Self::Favourite,
        Self::Pack,
        Self::Sorting,
        Self::Hidden,
        Self::Look,
    ];
    const USUALLY: [Self; 7] = [
        Self::NewFolder,
        Self::NewFile,
        Self::OpenBeside,
        Self::Terminal,
        Self::CopyThePath,
        Self::Favourite,
        Self::Pack,
    ];
}

impl Files {
    pub const SMALLEST: u32 = 32;
    pub const LARGEST: u32 = 256;

    pub const SMALLEST_IN_A_ROW: u32 = 16;
    pub const LARGEST_IN_A_ROW: u32 = 64;

    pub fn icon(&self) -> u32 {
        self.icon_size.clamp(Self::SMALLEST, Self::LARGEST)
    }

    pub fn icon_in_a_row(&self) -> u32 {
        self.row_size
            .clamp(Self::SMALLEST_IN_A_ROW, Self::LARGEST_IN_A_ROW)
    }
}

impl Desks {
    pub const MOST: u32 = 10;

    pub fn there_are(&self) -> u32 {
        self.count.clamp(1, Self::MOST)
    }

    pub fn name(&mut self, place: usize, name: &str) {
        if self.names.len() <= place {
            self.names.resize(place + 1, String::new());
        }

        name.clone_into(&mut self.names[place]);

        while self.names.last().is_some_and(String::is_empty) {
            self.names.pop();
        }
    }
}

impl Default for Desks {
    fn default() -> Self {
        Self {
            count: 4,
            names: Vec::new(),
            are_apart: false,
            follows_the_window: true,
        }
    }
}

impl Default for Panel {
    fn default() -> Self {
        Self {
            edge: Edge::Bottom,
            thickness: 44,
            floats: true,
            makes_way: true,
            hides: Hiding::Never,
            screen: None,
            is_everywhere: false,
            shows_only_its_windows: false,
            buttons: Buttons::default(),
            is_stacked: true,
            shows_previews: true,
            pinned: Vec::new(),
            put_away: usually_behind_the_arrow(),
            never_shown: Vec::new(),
            icon_order: Vec::new(),
            parts: Part::USUALLY.to_vec(),
            removed: None,
            clock: Clock::default(),
            apps: Apps::default(),
            tray: Tray::default(),
            player: Player::default(),
            desks_look: DesksLook::default(),
            progress_look: ProgressLook::default(),
            own: Vec::new(),
            is_locked: false,
        }
    }
}

impl OwnSign {
    pub const ALL: [Self; 10] = [
        Self::Music,
        Self::Clipboard,
        Self::Drives,
        Self::Microphone,
        Self::LitScreen,
        Self::Bluetooth,
        Self::Network,
        Self::Sound,
        Self::Power,
        Self::Notifications,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Music => "vde:music",
            Self::Clipboard => "vde:clipboard",
            Self::Drives => "vde:drives",
            Self::Microphone => "vde:microphone",
            Self::LitScreen => "vde:lit-screen",
            Self::Bluetooth => "vde:bluetooth",
            Self::Network => "vde:network",
            Self::Sound => "vde:sound",
            Self::Power => "vde:power",
            Self::Notifications => "vde:notifications",
        }
    }
}

impl Panel {
    pub const THINNEST: u32 = 32;
    pub const THICKEST: u32 = 96;

    pub fn thick(&self) -> u32 {
        self.thickness.clamp(Self::THINNEST, Self::THICKEST)
    }

    pub fn shows(&self, id: &str) -> Shows {
        let holds = |kept: &[String]| kept.iter().any(|known| known == id);

        if holds(&self.never_shown) {
            Shows::Never
        } else if holds(&self.put_away) {
            Shows::BehindTheArrow
        } else {
            Shows::Always
        }
    }

    pub fn show(&mut self, id: &str, shows: Shows) {
        for (kept, holds) in [
            (&mut self.put_away, Shows::BehindTheArrow),
            (&mut self.never_shown, Shows::Never),
        ] {
            if shows != holds {
                kept.retain(|known| known != id);
            } else if !kept.iter().any(|known| known == id) {
                kept.push(id.to_owned());
            }
        }
    }
}

impl OwnText {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

impl Default for Text {
    fn default() -> Self {
        Self {
            font: None,
            fixed_font: None,
            size: 1.0,
            fixed_size: None,
            letter_spacing: LetterSpacing::Usual,
            line_spacing: LineSpacing::Usual,
        }
    }
}

impl Text {
    pub const SMALLEST: f64 = 0.7;
    pub const LARGEST: f64 = 2.0;

    pub fn share(&self) -> f64 {
        Self::within_reach(self.size)
    }

    pub fn fixed_share(&self) -> f64 {
        Self::within_reach(self.fixed_size.unwrap_or(self.size))
    }

    fn within_reach(size: f64) -> f64 {
        if size.is_finite() {
            size.clamp(Self::SMALLEST, Self::LARGEST)
        } else {
            1.0
        }
    }
}

impl Default for QuietHours {
    fn default() -> Self {
        Self {
            is_on: false,
            from: OfDay::at(22, 0),
            until: OfDay::at(7, 0),
            days: Weekday::ALL.to_vec(),
        }
    }
}

impl Default for Notifications {
    fn default() -> Self {
        Self {
            corner: Corner::default(),
            at_most: 5,
            seconds: 7,
            is_quiet: false,
            quiet_hours: QuietHours::default(),
            quiet_while_filmed: true,
            quiet_in_full_screen: true,
            silenced: Vec::new(),
            sounds: true,
            sound_theme: None,
        }
    }
}

impl Notifications {
    pub const fn keeps_quiet(&self, is_filmed: bool, is_filled: bool) -> bool {
        self.is_quiet
            || (self.quiet_while_filmed && is_filmed)
            || (self.quiet_in_full_screen && is_filled)
    }

    pub fn is_silenced(&self, program: &str) -> bool {
        let program = program.trim();

        !program.is_empty()
            && self
                .silenced
                .iter()
                .any(|silenced| silenced.eq_ignore_ascii_case(program))
    }

    pub fn silence(&mut self, program: &str, is_silenced: bool) {
        let program = program.trim();

        if program.is_empty() {
            return;
        }

        self.silenced
            .retain(|known| !known.eq_ignore_ascii_case(program));

        if is_silenced {
            self.silenced.push(program.to_owned());
            self.silenced.sort_by_cached_key(|name| name.to_lowercase());
        }
    }
}

impl Clipboard {
    pub const MOST: u32 = 100;
}

impl Default for Clipboard {
    fn default() -> Self {
        Self {
            keeps: 25,
            pastes: true,
            offers_downloads: false,
        }
    }
}

impl Default for Keyring {
    fn default() -> Self {
        Self {
            asks: true,
            locks_with_the_screen: true,
            locks_after: 0,
        }
    }
}

impl Default for Captures {
    fn default() -> Self {
        Self {
            asks: true,
            programs: BTreeMap::new(),
            recordings: None,
        }
    }
}

impl Default for Rest {
    fn default() -> Self {
        Self {
            darkens_after: 10,
            darkens_after_on_battery: None,
            locks: true,
            locks_when_left: false,
            finger_opens: true,
            shows_what_plays: true,
            sleeps_on_battery: 15,
            sleeps_on_power: 0,
            when_empty: WhenEmpty::default(),
            lid: Lid::default(),
            ignores_lid_with_screen: true,
        }
    }
}

impl Rest {
    pub fn darkens(&self) -> Option<Duration> {
        minutes(self.darkens_after)
    }

    pub fn darkens_on(&self, on_battery: bool) -> Option<Duration> {
        minutes(if on_battery {
            self.darkens_after_on_battery.unwrap_or(self.darkens_after)
        } else {
            self.darkens_after
        })
    }

    pub fn sleeps(&self, on_battery: bool) -> Option<Duration> {
        minutes(if on_battery {
            self.sleeps_on_battery
        } else {
            self.sleeps_on_power
        })
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: VERSION,
            appearance: Appearance::default(),
            accent: Accent::default(),
            is_satin: false,
            language: None,
            task_manager: None,
            dresses_others: true,
            day: Day::default(),
            night_light: NightLight::default(),
            keyboard: Keyboard::default(),
            keys: Bindings::default(),
            macros: Vec::new(),
            screens: BTreeMap::new(),
            protocols: BTreeMap::new(),
            text: Text::default(),
            programs: BTreeMap::new(),
            icons: Icons::default(),
            pointer: Pointer::default(),
            mice: BTreeMap::new(),
            touchpad: Touchpad::default(),
            tablets: BTreeMap::new(),
            touchscreens: BTreeMap::new(),
            gamepads: BTreeMap::new(),
            windows: Windows::default(),
            side_by_side: SideBySide::default(),
            rules: Vec::new(),
            corners: Corners::default(),
            motion: Motion::default(),
            glass: Glass::default(),
            panel: Panel::default(),
            desks: Desks::default(),
            start: Start::default(),
            quick_menu: QuickMenu::default(),
            wallpaper: Wallpaper::default(),
            notifications: Notifications::default(),
            rest: Rest::default(),
            time: Time::default(),
            clipboard: Clipboard::default(),
            keyring: Keyring::default(),
            captures: Captures::default(),
            remote_control: RemoteControl::default(),
            input_capture: InputCapture::default(),
            global_shortcuts: GlobalShortcuts::default(),
            powers: Powers::default(),
            files: Files::default(),
            editor: Editor::default(),
            pdf: Pdf::default(),
            terminal: Terminal::default(),
            tasks: Tasks::default(),
            pictures: Pictures::default(),
            films: Films::default(),
            weather: Weather::default(),
            sound: Sound::default(),
            vpn: Vpn::default(),
            ease: Ease::default(),
            session: Session::default(),
            preferences: Preferences::default(),
        }
    }
}

pub fn speak() {
    Settings::load().unwrap_or_default().speak();
}

impl Settings {
    pub fn speak(&self) {
        vde_words::settle(self.language.map(Language::or_english));
    }

    pub fn load() -> Result<Self> {
        Self::read(&place()?)
    }

    pub fn load_as_far_as_understood() -> Result<(Self, Vec<Skipped>)> {
        Self::read_as_far_as_understood(&place()?)
    }

    pub fn read(path: &Path) -> Result<Self> {
        Self::read_as_far_as_understood(path).map(|(settings, _)| settings)
    }

    fn read_as_far_as_understood(path: &Path) -> Result<(Self, Vec<Skipped>)> {
        match fs::read_to_string(path) {
            Ok(text) => Self::parsed(path, &text),
            Err(source) if source.kind() == io::ErrorKind::NotFound => Ok(Default::default()),
            Err(source) => Err(Error::Read {
                path: path.to_path_buf(),
                source,
            }),
        }
    }

    pub(crate) fn parsed(path: &Path, text: &str) -> Result<(Self, Vec<Skipped>)> {
        let (settings, skipped): (Self, _) = understood(text).map_err(|source| Error::Parse {
            path: path.to_path_buf(),
            source,
        })?;

        if settings.version > VERSION {
            return Err(Error::TooNew {
                path: path.to_path_buf(),
                found: settings.version,
                known: VERSION,
            });
        }

        Ok((settings, skipped))
    }
}

fn minutes(count: u32) -> Option<Duration> {
    const SECONDS_OF_A_MINUTE: u64 = 60;

    (count > 0).then(|| Duration::from_secs(u64::from(count) * SECONDS_OF_A_MINUTE))
}

pub(crate) fn place() -> Result<PathBuf> {
    let absolute = |name| {
        env::var_os(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };

    let of_a_test = || {
        env::var_os("NEXTEST")?;

        Some(env::temp_dir().join(format!("vde-tested-{}", process::id())))
    };

    absolute("XDG_CONFIG_HOME")
        .or_else(of_a_test)
        .or_else(|| absolute("HOME").map(|home| home.join(".config")))
        .map(|folder| folder.join(FILE))
        .ok_or(Error::NoHome)
}

#[cfg(test)]
mod tests {
    use std::{
        path::{Path, PathBuf},
        time::Duration,
    };

    use vde_core::Edge;
    use vde_theme::Appearance;
    use vde_words::Language;

    use super::{
        Buttons, Detail, Fitting, LetterSpacing, Lid, LineSpacing, OfDay, Painted, Panel, Part,
        QuietHours, Rest, Settings, Shows, SideBySide, SidePart, Text, Tiles, TitleBarClick,
        VERSION, Wall, Weekday, WhenEmpty,
    };
    use crate::{Error, FocusRing, QuickPart, QuickTile, StartButton, understood::understood};

    fn parsed(text: &str) -> crate::Result<Settings> {
        Settings::parsed(Path::new("settings.toml"), text).map(|(settings, _)| settings)
    }

    #[test]
    fn what_a_file_leaves_out_keeps_its_default() {
        assert_eq!(parsed("").unwrap(), Settings::default());
        assert_eq!(
            parsed("appearance = \"light\"").unwrap(),
            Settings {
                appearance: Appearance::Light,
                ..Settings::default()
            }
        );
    }

    #[test]
    fn a_language_that_is_not_offered_is_kept_and_english_is_spoken() {
        let settings = parsed("language = \"de\"").unwrap();

        settings.speak();

        assert_eq!(settings.language, Some(Language::German));
        assert_eq!(vde_words::spoken(), Language::English);
    }

    #[test]
    fn a_start_menu_kept_with_power_or_without_it_is_read_as_it_was_written() {
        for (kept, buttons) in [
            (
                r#"["power", "lock"]"#,
                &[StartButton::Power, StartButton::Lock][..],
            ),
            (
                r#"["lock", "log-out"]"#,
                &[StartButton::Lock, StartButton::LogOut],
            ),
        ] {
            let settings = parsed(&format!("[start]\nbuttons = {kept}")).unwrap();

            assert_eq!(settings.start.buttons, buttons);
        }
    }

    #[test]
    fn what_a_list_names_twice_or_nobody_knows_is_passed_over_and_an_empty_one_stays_empty() {
        let settings = parsed(
            "[panel]\nparts = [\"start\", \"weather\", \"time\", \"start\"]\n\
             [start]\nplaces = []\nbuttons = [\"lock\", \"explode\"]\n\
             [files]\nside-parts = [\"drives\", \"drives\"]\nmenu = [\"new\"]\n\
             columns = [\"size\", \"colour\"]\n\
             [quick-menu]\nparts = [\"tiles\", \"\"]\ntiles = [\"dark\", \"dark\"]",
        )
        .unwrap();

        assert_eq!(settings.panel.parts, [Part::Start, Part::Time]);
        assert_eq!(settings.start.places, []);
        assert_eq!(settings.start.buttons, [StartButton::Lock]);
        assert_eq!(settings.files.side_parts, [SidePart::Drives]);
        assert_eq!(settings.files.menu, []);
        assert_eq!(settings.files.columns, [Detail::Size]);
        assert_eq!(settings.quick_menu.parts, [QuickPart::Tiles]);
        assert_eq!(settings.quick_menu.tiles, [QuickTile::Dark]);
    }

    #[test]
    fn a_keyboard_has_the_layout_it_is_given() {
        let settings =
            parsed("[keyboard]\nlayout = \"us,it\"\noptions = [\"ctrl:nocaps\"]").unwrap();

        assert_eq!(settings.keyboard.layout.as_deref(), Some("us,it"));
        assert_eq!(settings.keyboard.variant, "");
        assert_eq!(settings.keyboard.options, ["ctrl:nocaps"]);
    }

    #[test]
    fn a_screen_has_the_scale_it_is_given_by_name() {
        let settings = parsed("[screens.DP-1]\nscale = 1.5\n[screens.eDP-1]\nscale = 2").unwrap();

        assert_eq!(settings.screens["DP-1"].scale, Some(1.5));
        assert_eq!(settings.screens["eDP-1"].scale, Some(2.0));
    }

    #[test]
    fn a_part_that_comes_back_to_the_panel_stands_where_it_stood() {
        let mut panel = Panel::default();

        let usual = panel.parts.clone();

        for part in usual.clone() {
            panel.turn(part);

            assert!(!panel.parts.contains(&part));

            panel.turn(part);

            assert_eq!(panel.parts, usual);
        }
    }

    #[test]
    fn an_icon_is_shown_always_behind_the_arrow_or_never_and_only_one_of_them() {
        let mut panel = Panel {
            put_away: Vec::new(),
            ..Panel::default()
        };

        for shows in [
            Shows::BehindTheArrow,
            Shows::Never,
            Shows::Never,
            Shows::BehindTheArrow,
            Shows::Always,
        ] {
            panel.show("chat", shows);

            assert_eq!(panel.shows("chat"), shows);
            assert_eq!(panel.shows("mail"), Shows::Always);
            assert!(panel.put_away.len() + panel.never_shown.len() <= 1);
        }
    }

    #[test]
    fn a_panel_lies_along_the_edge_it_is_given() {
        let settings = parsed("[panel]\nedge = \"left\"").unwrap();

        assert_eq!(settings.panel.edge, Edge::Left);
        assert_eq!(
            parsed("[panel]\nedge = \"middle\"").unwrap().panel.edge,
            Settings::default().panel.edge
        );
    }

    #[test]
    fn a_panel_holds_the_parts_it_is_given_in_their_order() {
        let settings = parsed(
            "[panel]\nparts = [\"time\", \"space\", \"windows\"]\nbuttons = \"names\"\nstacked = true\nthickness = 500",
        )
        .unwrap();

        assert_eq!(
            settings.panel.parts,
            [Part::Time, Part::Space, Part::Windows]
        );
        assert_eq!(settings.panel.buttons, Buttons::Names);
        assert!(settings.panel.is_stacked);
        assert_eq!(settings.panel.thick(), Panel::THICKEST);
    }

    #[test]
    fn windows_of_a_program_share_a_button_until_somebody_turns_that_off() {
        let untouched = parsed("[panel]").unwrap();
        let turned_off = parsed("[panel]\nstacked = false").unwrap();

        assert!(untouched.panel.is_stacked);
        assert!(!turned_off.panel.is_stacked);
    }

    #[test]
    fn pointing_at_a_button_shows_its_windows_until_somebody_turns_that_off() {
        let untouched = parsed("[panel]").unwrap();
        let turned_off = parsed("[panel]\npreviews = false").unwrap();

        assert!(untouched.panel.shows_previews);
        assert!(!turned_off.panel.shows_previews);
    }

    #[test]
    fn text_is_never_so_small_or_so_large_that_it_cannot_be_read() {
        let share = |size: &str| {
            parsed(&format!("[text]\nsize = {size}"))
                .unwrap()
                .text
                .share()
        };

        assert_eq!(share("1.25"), 1.25);
        assert_eq!(share("0"), Text::SMALLEST);
        assert_eq!(share("90"), Text::LARGEST);
        assert_eq!(share("nan"), 1.0);
    }

    #[test]
    fn room_to_read_settings_round_trip_default_when_missing_and_skip_unknown_values() {
        let old = parsed("[text]\nsize = 1.25\n[ease]\nhigh-contrast = true\n").unwrap();

        assert_eq!(old.text.letter_spacing, LetterSpacing::Usual);
        assert_eq!(old.text.line_spacing, LineSpacing::Usual);
        assert_eq!(old.ease.focus_ring, FocusRing::Usual);

        let chosen = parsed(
            "[text]\nletter-spacing = \"widest\"\nline-spacing = \"wider\"\n[ease]\nfocus-ring = \"heavier\"\n",
        )
        .unwrap();

        assert_eq!(chosen.text.letter_spacing, LetterSpacing::Widest);
        assert_eq!(chosen.text.line_spacing, LineSpacing::Wider);
        assert_eq!(chosen.ease.focus_ring, FocusRing::Heavier);
        assert_eq!(LetterSpacing::Widest.em(), 0.12);
        assert_eq!(LineSpacing::Widest.times(), 1.5);

        let (fallen_back, skipped) = understood::<Settings>(
            "[text]\nletter-spacing = \"huge\"\nline-spacing = \"giant\"\n[ease]\nfocus-ring = \"thickest\"\n",
        )
        .unwrap();
        let names: Vec<String> = skipped.iter().map(ToString::to_string).collect();

        assert_eq!(fallen_back.text.letter_spacing, LetterSpacing::Usual);
        assert_eq!(fallen_back.text.line_spacing, LineSpacing::Usual);
        assert_eq!(fallen_back.ease.focus_ring, FocusRing::Usual);
        assert_eq!(
            names,
            [
                "ease.focus-ring",
                "text.letter-spacing",
                "text.line-spacing"
            ]
        );
    }

    #[test]
    fn a_file_that_is_missing_reads_as_the_defaults() {
        let settings = Settings::read(Path::new("/nonexistent/settings.toml")).unwrap();

        assert_eq!(settings, Settings::default());
    }

    #[test]
    fn a_file_of_a_later_version_is_refused() {
        let refused = parsed(&format!("version = {}", VERSION + 1));

        assert!(matches!(refused, Err(Error::TooNew { found, .. }) if found == VERSION + 1));
    }

    #[test]
    fn rest_reads_its_battery_lid_and_sleep_choices() {
        let settings = parsed(
            "[rest]\nsleeps-on-battery = 20\nsleeps-on-power = 45\nwhen-empty = \"hibernate\"\nlid = \"screens-off\"\nignores-lid-with-screen = false\n",
        )
        .unwrap();

        assert_eq!(settings.rest.sleeps(true), Some(Duration::from_mins(20)));
        assert_eq!(settings.rest.sleeps(false), Some(Duration::from_mins(45)));
        assert_eq!(settings.rest.when_empty, WhenEmpty::Hibernate);
        assert_eq!(settings.rest.lid, Lid::ScreensOff);
        assert!(!settings.rest.ignores_lid_with_screen);

        let usual = Rest::default();

        assert_eq!(usual.sleeps(true), Some(Duration::from_mins(15)));
        assert_eq!(usual.sleeps(false), None);
        assert!(usual.ignores_lid_with_screen);
    }

    #[test]
    fn wallpaper_resolves_fitting_and_per_screen_overrides() {
        let settings = parsed(
            "[wallpaper]\npicture = \"/a.png\"\nfitting = \"fitted\"\n[wallpaper.screens.DP-1]\npicture = \"/b.png\"\nfitting = \"tiled\"\n[wallpaper.screens.HDMI-A-1]\npainted = \"lagoon\"\n[wallpaper.screens.DP-2]\nfitting = \"centred\"\n",
        )
        .unwrap();

        assert_eq!(
            settings.wallpaper.for_screen(None),
            Wall {
                picture: Some("/a.png".into()),
                painted: Painted::Hills,
                fitting: Fitting::Fitted,
            }
        );
        assert_eq!(
            settings.wallpaper.for_screen(Some("DP-1")),
            Wall {
                picture: Some("/b.png".into()),
                painted: Painted::Hills,
                fitting: Fitting::Tiled,
            }
        );
        assert_eq!(
            settings.wallpaper.for_screen(Some("HDMI-A-1")),
            Wall {
                picture: None,
                painted: Painted::Lagoon,
                fitting: Fitting::Fitted,
            }
        );
        assert_eq!(
            settings.wallpaper.for_screen(Some("DP-2")),
            Wall {
                picture: Some("/a.png".into()),
                painted: Painted::Hills,
                fitting: Fitting::Centred,
            }
        );
    }

    #[test]
    fn a_look_that_is_written_alone_brings_all_that_belongs_to_it() {
        let read = |text: &str| -> Settings { toml::from_str(text).unwrap() };

        assert_eq!(read("").side_by_side, SideBySide::of(Tiles::Cards));
        assert_eq!(
            read("[side-by-side]\nlook = \"no-gaps\"\npaler = 0").side_by_side,
            SideBySide {
                others_are_paler_by: 0,
                ..SideBySide::of(Tiles::NoGaps)
            }
        );
    }

    #[test]
    fn title_bar_clicks_read_write_fall_back_and_keep_older_files() {
        let usual = Settings::default();

        assert_eq!(usual.windows.double_click, TitleBarClick::Maximize);
        assert_eq!(usual.windows.middle_click, TitleBarClick::Nothing);
        assert_eq!(usual.windows.right_click, TitleBarClick::Menu);

        let older = parsed("[windows]\ntitle-bars = \"usual\"\n").unwrap();

        assert_eq!(older.windows.double_click, TitleBarClick::Maximize);
        assert_eq!(older.windows.middle_click, TitleBarClick::Nothing);
        assert_eq!(older.windows.right_click, TitleBarClick::Menu);

        let written_usual = usual.edited(Path::new("settings.toml"), "").unwrap();

        assert!(!written_usual.contains("double-click"));
        assert!(!written_usual.contains("middle-click"));
        assert!(!written_usual.contains("right-click"));

        let mut custom = Settings::default();

        custom.windows.double_click = TitleBarClick::StayOnTop;
        custom.windows.middle_click = TitleBarClick::SendBehind;
        custom.windows.right_click = TitleBarClick::Close;

        let text = custom.edited(Path::new("settings.toml"), "").unwrap();

        assert!(text.contains("double-click = \"stay-on-top\""));
        assert!(text.contains("middle-click = \"send-behind\""));
        assert!(text.contains("right-click = \"close\""));
        assert_eq!(parsed(&text).unwrap().windows, custom.windows);

        let (fallback, skipped) = understood::<Settings>(
            "[windows]\ndouble-click = \"spin\"\nmiddle-click = \"minimize\"\nright-click = 7\n",
        )
        .unwrap();
        let mut skipped: Vec<String> = skipped.iter().map(ToString::to_string).collect();

        skipped.sort();

        assert_eq!(fallback.windows.double_click, TitleBarClick::Maximize);
        assert_eq!(fallback.windows.middle_click, TitleBarClick::Minimize);
        assert_eq!(fallback.windows.right_click, TitleBarClick::Menu);
        assert_eq!(skipped, ["windows.double-click", "windows.right-click"]);
    }

    #[test]
    fn screen_darkening_on_battery_reads_writes_falls_back_and_keeps_older_files() {
        let usual = Settings::default();

        assert_eq!(usual.rest.darkens_after_on_battery, None);
        assert_eq!(usual.rest.darkens_on(false), Some(Duration::from_mins(10)));
        assert_eq!(usual.rest.darkens_on(true), Some(Duration::from_mins(10)));

        let older = parsed("[rest]\ndarkens-after = 15\n").unwrap();

        assert_eq!(older.rest.darkens_after_on_battery, None);
        assert_eq!(older.rest.darkens_on(false), Some(Duration::from_mins(15)));
        assert_eq!(older.rest.darkens_on(true), Some(Duration::from_mins(15)));

        let written_usual = usual.edited(Path::new("settings.toml"), "").unwrap();

        assert!(!written_usual.contains("darkens-after-on-battery"));

        let mut custom = Settings::default();

        custom.rest.darkens_after = 20;
        custom.rest.darkens_after_on_battery = Some(5);

        let text = custom.edited(Path::new("settings.toml"), "").unwrap();

        assert!(text.contains("darkens-after-on-battery = 5"));

        let reread = parsed(&text).unwrap();

        assert_eq!(reread.rest.darkens_after_on_battery, Some(5));
        assert_eq!(reread.rest.darkens_on(true), Some(Duration::from_mins(5)));
        assert_eq!(reread.rest.darkens_on(false), Some(Duration::from_mins(20)));

        let (fallback, skipped) = understood::<Settings>(
            "[rest]\ndarkens-after = 12\ndarkens-after-on-battery = \"soon\"\n",
        )
        .unwrap();

        assert_eq!(fallback.rest.darkens_after_on_battery, None);
        assert_eq!(
            fallback.rest.darkens_on(true),
            Some(Duration::from_mins(12))
        );
        assert_eq!(
            skipped.iter().map(ToString::to_string).collect::<Vec<_>>(),
            ["rest.darkens-after-on-battery"]
        );
    }

    #[test]
    fn quiet_hours_read_write_fall_back_and_keep_older_files() {
        let usual = Settings::default();

        assert!(!usual.notifications.quiet_hours.is_on);
        assert_eq!(usual.notifications.quiet_hours.from, OfDay::at(22, 0));
        assert_eq!(usual.notifications.quiet_hours.until, OfDay::at(7, 0));
        assert_eq!(usual.notifications.quiet_hours.days, Weekday::ALL);

        let older = parsed("[notifications]\nquiet = true\n").unwrap();

        assert!(older.notifications.is_quiet);
        assert_eq!(older.notifications.quiet_hours, QuietHours::default());

        let written_usual = usual.edited(Path::new("settings.toml"), "").unwrap();

        assert!(!written_usual.contains("quiet-hours"));

        let mut custom = Settings::default();

        custom.notifications.quiet_hours = QuietHours {
            is_on: true,
            from: OfDay::at(23, 30),
            until: OfDay::at(6, 15),
            days: vec![Weekday::Monday, Weekday::Friday],
        };

        let text = custom.edited(Path::new("settings.toml"), "").unwrap();

        assert!(text.contains("[notifications.quiet-hours]"));
        assert!(text.contains("on = true"));
        assert!(text.contains("from = \"23:30\""));
        assert!(text.contains("until = \"06:15\""));
        assert_eq!(
            parsed(&text).unwrap().notifications.quiet_hours,
            custom.notifications.quiet_hours
        );

        let (fallback, skipped) = understood::<Settings>(
            "[notifications.quiet-hours]\non = true\nfrom = \"25:00\"\nuntil = \"06:30\"\ndays = [\"monday\", \"funday\", \"monday\"]\n",
        )
        .unwrap();
        let mut skipped: Vec<String> = skipped.iter().map(ToString::to_string).collect();

        skipped.sort();

        assert!(fallback.notifications.quiet_hours.is_on);
        assert_eq!(fallback.notifications.quiet_hours.from, OfDay::at(22, 0));
        assert_eq!(fallback.notifications.quiet_hours.until, OfDay::at(6, 30));
        assert_eq!(fallback.notifications.quiet_hours.days, [Weekday::Monday]);
        assert_eq!(
            skipped,
            [
                "notifications.quiet-hours.days[1]",
                "notifications.quiet-hours.from",
            ]
        );
    }

    #[test]
    fn recordings_folder_reads_writes_falls_back_and_keeps_older_files() {
        let usual = Settings::default();

        assert_eq!(usual.captures.recordings, None);

        let older = parsed("[captures]\nasks = false\n").unwrap();

        assert!(!older.captures.asks);
        assert_eq!(older.captures.recordings, None);

        let written_usual = usual.edited(Path::new("settings.toml"), "").unwrap();

        assert!(!written_usual.contains("recordings"));

        let mut custom = Settings::default();

        custom.captures.recordings = Some(PathBuf::from("/tmp/films"));

        let text = custom.edited(Path::new("settings.toml"), "").unwrap();

        assert!(text.contains("recordings = \"/tmp/films\""));
        assert_eq!(
            parsed(&text).unwrap().captures.recordings,
            Some(PathBuf::from("/tmp/films"))
        );

        let (fallback, skipped) =
            understood::<Settings>("[captures]\nasks = false\nrecordings = 42\n").unwrap();

        assert!(!fallback.captures.asks);
        assert_eq!(fallback.captures.recordings, None);
        assert_eq!(
            skipped.iter().map(ToString::to_string).collect::<Vec<_>>(),
            ["captures.recordings"]
        );
    }
}
