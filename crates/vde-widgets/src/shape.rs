use std::{
    fmt,
    ops::{Deref, Range},
    sync::Arc,
    time::Instant,
};

use vde_core::{Columns, FontFile, Picture, Rgb};
use vde_theme::{Finish, Wear};

use crate::{PaneId, Rect, RowFont, Size, TabId};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tint {
    pub colour: Rgb,
    pub opacity: f32,
    pub finish: Finish,
}

impl Tint {
    pub const fn solid(colour: Rgb) -> Self {
        Self {
            colour,
            opacity: 1.0,
            finish: Finish::Flat,
        }
    }

    pub const fn finished(self, finish: Finish) -> Self {
        Self { finish, ..self }
    }

    pub const fn faded(self, opacity: f32) -> Self {
        Self {
            opacity: self.opacity * opacity,
            ..self
        }
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Icon {
    Film,
    Close,
    Plus,
    Minus,
    Minimize,
    Maximize,
    Restore,
    Settings,
    Search,
    Up,
    Down,
    Left,
    Right,
    Check,
    Undo,
    Copy,
    Look,
    Font,
    Cursor,
    Window,
    Terminal,
    Keys,
    Called,
    NotEqual,
    Equals,
    Arrow,
    Lock,
    SignOut,
    Together,
    Grid,
    Rows,
    Drive,
    Network,
    Eject,
    Heart,
    Paste,
    Open,
    Folder,
    File,
    SplitRight,
    SplitDown,
    Globe,
    Pencil,
    Trash,
    TrashFull,
    Pointer,
    Scroll,
    Restart,
    TurnBack,
    Silent,
    Quiet,
    Loud,
    Cable,
    Cut,
    Faint,
    Fair,
    Strong,
    Charging,
    Empty,
    Low,
    Half,
    Full,
    Fetch,
    Start,
    Bell,
    Hushed,
    Microphone,
    Sun,
    Power,
    Bluetooth,
    Phone,
    Pin,
    Blank,
    Play,
    Pause,
    Next,
    Previous,
    Fill,
    Camera,
    Scissors,
    Palette,
    Screen,
    Windows,
    Moon,
    Command,
    Mouse,
    Person,
    Reaching,
    Back,
    Above,
    Games,
    Headphones,
    Speaker,
    House,
    Image,
    Music,
    Strip,
    Usb,
    Sliders,
    Sort,
    Shield,
    Code,
    Page,
    Halves,
    List,
    Clock,
    Crop,
    Marker,
    Segment,
    Ellipse,
    Numbered,
    Redo,
    Save,
    SaveAs,
    Info,
    Aimed,
    Letters,
    Checkers,
    Drop,
    More,
    Timer,
    Filled,
    HalfFilled,
    LeftHalf,
    RightHalf,
    UpperHalf,
    LowerHalf,
    UpperLeft,
    UpperRight,
    LowerLeft,
    LowerRight,
    Bold,
    Backed,
    Edit,
    Dashes,
    SharpCorner,
    RoundCorner,
    SmallDot,
    MiddleDot,
    BigDot,
    CornerMark,
    FolderOpen,
    Bend,
    Warning,
    Below,
    Broom,
    Link,
    Paragraph,
    BatteryWarning,
    Send,
    MicrophoneOff,
    Airplane,
    NoBluetooth,
    Eye,
    EyeShut,
    Leaf,
    Scales,
    Gauge,
    Trouble,
    Unshielded,
    Playing,
    Paused,
    Backward,
    Forward,
    Key,
    Hourglass,
    Unlocked,
    History,
    Prohibited,
    Upload,
    Exchange,
    Smiley,
    Hand,
    Paw,
    Meal,
    Ball,
    Bulb,
    Flag,
    Crosshair,
    Grip,
    Function,
    Backspace,
    UpAndDown,
    Fingerprint,
    Cloud,
    Rain,
    Snowfall,
    SunThroughCloud,
    MoonThroughCloud,
    Fog,
    Lightning,
    Wind,
    Place,
    Horizon,
    Flower,
    Printer,
    Star,
    Processor,
    Package,
    Memory,
    Envelope,
    ZipFile,
    PdfFile,
    QrCode,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gaps {
    pub shown: f32,
    pub step: f32,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Glider {
    Lens,
    Section,
    Scrollbar(PaneId),
    Landing,
    LandingEdge,
    Picked,
    Palette,
    Ring,
    Answer,
    Of(u64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Along {
    Across,
    Down,
    Both,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Entrance {
    Settings,
    SettingsTab,
    Page(u64),
    Question,
    Rename,
    Search,
    Palette,
    Menu,
    Message,
    Address,
    Tab(TabId),
    GroundOfATab(TabId),
    OpenTab,
    Pane(PaneId),
    PaneEdge(PaneId),
    Scrollbar(PaneId),
    Of(u64),
    Row(u64),
    List,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Coming {
    pub who: Entrance,
    pub from: (f32, f32),
    pub at: (f32, f32),
    pub is_at_in_the_window: bool,
    pub width: Option<f32>,
    pub waits: f32,
    pub reach: f32,
    pub fades: bool,
    pub is_held: bool,
    pub is_there: bool,
    pub is_there_with_what_holds_it: bool,
    pub hangs_from_its_end: bool,
    pub takes_the_place_of_another: bool,
}

impl Coming {
    pub const fn from(who: Entrance, from: (f32, f32)) -> Self {
        Self {
            who,
            from,
            at: (0.0, 0.0),
            is_at_in_the_window: false,
            width: None,
            waits: 0.0,
            reach: f32::MAX,
            fades: true,
            is_held: false,
            is_there: false,
            is_there_with_what_holds_it: false,
            hangs_from_its_end: false,
            takes_the_place_of_another: false,
        }
    }

    pub const fn at(self, at: (f32, f32)) -> Self {
        Self { at, ..self }
    }

    pub const fn at_in_the_window(self, at: (f32, f32)) -> Self {
        Self {
            at,
            is_at_in_the_window: true,
            ..self
        }
    }

    pub const fn unfolding(self, width: f32) -> Self {
        Self {
            width: Some(width),
            ..self
        }
    }

    pub const fn after(self, waits: f32) -> Self {
        Self { waits, ..self }
    }

    pub const fn is_one_of_a_list(&self) -> bool {
        self.is_there && self.reach < f32::MAX
    }
}

#[derive(Clone, Eq)]
pub struct SharedText(Arc<str>);

#[derive(Clone, Debug, PartialEq)]
pub struct Lettered {
    pub family: Arc<str>,
    pub points: f32,
    pub weight: u16,
    pub bold_weight: u16,
    pub bold: Option<Arc<str>>,
    pub features: Arc<[([u8; 4], u16)]>,
    pub letter_spacing: f32,
    pub line_spacing: f32,
    pub joins: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SetLine {
    pub text: Arc<str>,
    pub font: RowFont,
    pub columns: Columns,
    pub colour: Rgb,
    pub inks: Vec<(Range<usize>, Rgb)>,
    pub is_bold: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Word {
    pub row: usize,
    pub column: usize,
    pub text: String,
    pub colour: Rgb,
    pub is_bold: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Hop {
    AtOnce,
    #[default]
    Glide,
    Trail,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Joint {
    Feet,
    Body,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Moving {
    Gliding {
        who: Glider,
        along: Along,
        rect: Rect,
        tint: Tint,
        radius: f32,
        is_held: bool,
    },
    Growing {
        who: Glider,
        rect: Rect,
        tint: Tint,
        line: Tint,
        radius: f32,
        thin: f32,
    },
    Joined {
        who: Glider,
        joint: Joint,
        rect: Rect,
        tint: Tint,
        behind: Rgb,
        radius: f32,
        is_held: bool,
    },
    OpenTab {
        who: Glider,
        rect: Rect,
        ground: Tint,
        behind: Tint,
        line: Tint,
        corner: f32,
        foot: f32,
        thin: f32,
        corner_of_the_page: Rect,
        is_held: bool,
    },
    Swelling {
        who: Glider,
        rests: Rect,
        swells: Rect,
        tint: Tint,
        lit: Tint,
        radius: f32,
        is_on: bool,
    },
    Ring {
        who: Glider,
        rect: Rect,
        tint: Tint,
        radius: f32,
        width: f32,
    },
    Glow {
        who: u64,
        rect: Rect,
        tint: Tint,
        radius: f32,
        is_on: bool,
    },
    Unfolding {
        who: Option<u64>,
        rect: Rect,
        tint: Tint,
        radius: f32,
        is_on: bool,
    },
    Orbit {
        rect: Rect,
        tint: Tint,
    },
    Card {
        who: Glider,
        along: Along,
        rect: Rect,
        tint: Tint,
        edge: Rgb,
        radius: f32,
        width: f32,
        reach: f32,
    },
    ClipTo(Glider),
    CutWhileItGrows(Glider),
    ShownOn(Option<Glider>),
    Drain {
        rect: Rect,
        tint: Tint,
        from: Instant,
        until: Instant,
    },
    Hop {
        stops: Vec<Rect>,
        tint: Tint,
        motion: Hop,
        speed: f32,
    },
    Enter(Coming),
    Entered,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Sample {
    pub rect: Rect,
    pub text: SharedText,
    pub family: Arc<str>,
    pub pixels: f32,
    pub weight: u16,
    pub is_slanted: bool,
    pub axes: Arc<[([u8; 4], f32)]>,
    pub features: Arc<[([u8; 4], u16)]>,
    pub file: Option<FontFile>,
    pub tint: Tint,
    pub behind: Rgb,
    pub centred: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    Picture {
        rect: Rect,
        picture: Picture,
        opacity: f32,
    },
    Fill {
        rect: Rect,
        tint: Tint,
        radius: f32,
    },
    Light {
        rect: Rect,
        tint: Tint,
        radius: f32,
        middle: f32,
        reach: f32,
        gaps: Option<Gaps>,
    },
    Border {
        rect: Rect,
        tint: Tint,
        radius: f32,
        width: f32,
    },
    Wedge {
        rect: Rect,
        inner: f32,
        outer: f32,
        start: f32,
        sweep: f32,
        edge: f32,
        dash: f32,
        tint: Tint,
    },
    Shadow {
        rect: Rect,
        reach: f32,
        tint: Tint,
    },
    Text {
        x: f32,
        y: f32,
        text: SharedText,
        size: Size,
        tint: Tint,
        behind: Rgb,
        is_bold: bool,
    },
    Icon {
        rect: Rect,
        icon: Icon,
        tint: Tint,
        behind: Rgb,
    },
    Named {
        rect: Rect,
        family: Arc<str>,
        tint: Tint,
        behind: Rgb,
    },
    Sample(Box<Sample>),
    Specimen {
        rect: Rect,
        words: Vec<Word>,
        lettered: Lettered,
        behind: Rgb,
        opacity: f32,
    },
    Line {
        rect: Rect,
        line: SetLine,
        behind: Rgb,
        opacity: f32,
    },
    ClipTo(Option<Rect>),
    Island(Option<Rect>),
    Mainland(Rect),
    Moving(Moving),
}

impl Shape {
    pub(crate) fn is_finished_as(&mut self, wear: &Wear) {
        const THICKEST_LINE: f32 = 5.0;

        let ground = |tint: &mut Tint| {
            if tint.finish == Finish::Flat {
                tint.finish = wear.finish_of(tint.colour);
            }
        };
        let edge = |tint: &mut Tint| {
            if tint.finish == Finish::Flat {
                tint.finish = Finish::Line;
            }
        };

        match self {
            Self::Fill { tint, .. } => ground(tint),
            Self::Border { tint, width, .. } if *width > THICKEST_LINE => ground(tint),
            Self::Border { tint, .. } => edge(tint),

            Self::Moving(moving) => match moving {
                Moving::Gliding { tint, .. }
                | Moving::Joined { tint, .. }
                | Moving::Unfolding { tint, .. }
                | Moving::Glow { tint, .. }
                | Moving::Card { tint, .. } => ground(tint),

                Moving::Growing { tint, line, .. } => {
                    ground(tint);
                    edge(line);
                }

                Moving::Swelling { tint, lit, .. } => {
                    ground(tint);
                    ground(lit);
                }

                Moving::OpenTab {
                    ground: page,
                    behind,
                    line,
                    ..
                } => {
                    ground(page);
                    ground(behind);
                    edge(line);
                }

                _ => {}
            },

            _ => {}
        }
    }
}

impl SharedText {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl<T: Into<Arc<str>>> From<T> for SharedText {
    fn from(text: T) -> Self {
        Self(text.into())
    }
}

impl Deref for SharedText {
    type Target = str;

    fn deref(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for SharedText {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.0, formatter)
    }
}

impl PartialEq for SharedText {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || self.0 == other.0
    }
}

impl fmt::Display for SharedText {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.pad(&self.0)
    }
}

impl PartialEq<&str> for SharedText {
    fn eq(&self, other: &&str) -> bool {
        *self.0 == **other
    }
}

impl PartialEq<str> for SharedText {
    fn eq(&self, other: &str) -> bool {
        &*self.0 == other
    }
}

impl PartialEq<String> for SharedText {
    fn eq(&self, other: &String) -> bool {
        *self.0 == **other
    }
}

impl Shape {
    pub fn fade(&mut self, by: f32) {
        match self {
            Self::Picture { opacity, .. }
            | Self::Specimen { opacity, .. }
            | Self::Line { opacity, .. } => *opacity *= by,

            Self::Fill { tint, .. }
            | Self::Light { tint, .. }
            | Self::Border { tint, .. }
            | Self::Wedge { tint, .. }
            | Self::Shadow { tint, .. }
            | Self::Text { tint, .. }
            | Self::Icon { tint, .. }
            | Self::Named { tint, .. }
            | Self::Moving(Moving::Drain { tint, .. } | Moving::Glow { tint, .. }) => {
                *tint = tint.faded(by);
            }

            Self::Sample(sample) => {
                sample.tint = sample.tint.faded(by);
            }

            Self::Moving(_) | Self::ClipTo(_) | Self::Island(_) | Self::Mainland(_) => {}
        }
    }
}
