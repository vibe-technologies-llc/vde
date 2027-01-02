use std::{fmt, path::PathBuf, rc::Rc, sync::Arc};

use jiff::civil::Date;
use vde_core::{Chord, KeyEvent, Picture, Rgb, Secret};
use vde_dates::Dates;
use vde_document::{Action, Needle, Snapshot};
use vde_syntax::Colouring;
use vde_wayland::Gift;
use vde_widgets::{Entry, Icon, Measure, Number, Rect, Size, Sketch, TextField};
use vde_words::common;

use crate::{
    album::Album,
    calendar::months_between,
    dock::{Dock, Model},
    editor::Margin,
    greeting::Greeting,
    grid::{Celled, Grid},
    launched::Launched,
    news::{Caption, Level, News, Pile},
    picking::{Gives, Picks},
    plane::Plane,
    previews::Arranged,
    prompt::{Answer, Answered, OnTheFoot, Prompt},
    quick::{Quick, Square},
    words,
};

pub(crate) const READ_WITH_EASE: f32 = 840.0;

pub type Menus<M> = Rc<dyn Fn() -> Vec<Vec<Entry<M>>>>;
pub type Turned<M, T> = Rc<dyn Fn(T) -> M>;
pub type Takes<M> = Turned<M, Vec<PathBuf>>;
pub type Keeps<M> = Turned<M, Gift>;
pub type NearnessTold<M> = Rc<dyn Fn(Nearness) -> (String, Menus<M>)>;
pub type Placing = Rc<dyn Fn(Rect, (f32, f32), &Measure) -> (f32, f32)>;
pub type Pen = Rc<dyn Fn(Rect, &mut Sketch<'_>)>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tone {
    #[default]
    Plain,
    Faint,
    Accent,
    Danger,
    Warning,
    Success,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Ticked {
    #[default]
    No,
    Partly,
    Yes,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tick<M> {
    pub ticked: Ticked,
    pub text: String,
    pub means: Option<M>,
}

#[derive(Clone)]
pub struct Branch<M> {
    pub name: String,
    pub depth: usize,
    pub parent: Option<usize>,
    pub unfolds: Option<(bool, M)>,
    pub tick: Option<(Ticked, M)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Towards {
    Left,
    Right,
    Up,
    Down,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Steer {
    Moves(Towards),
    Sizes(Towards),
    Takes,
    Back,
}

#[derive(Clone)]
pub struct Steered<M> {
    pub key: String,
    pub name: String,
    pub told: String,
    pub is_holding: bool,
    pub said: Turned<M, Steer>,
}

#[derive(Clone)]
pub struct Calendar<M> {
    pub key: String,
    pub month: Date,
    pub today: Date,
    pub chosen: Option<Date>,
    pub dates: Dates,
    pub turned: Turned<M, i32>,
    pub picked: Option<Turned<M, Date>>,
    pub entered: Option<M>,
}

#[derive(Clone)]
pub struct Pad<M> {
    pub name: String,
    pub told: String,
    pub at: (f32, f32),
    pub is_a_line: bool,
    pub tall: f32,
    pub radius: f32,
    pub draw: Pen,
    pub said: Turned<M, Stroke>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Text {
    pub text: String,
    pub size: Size,
    pub tone: Tone,
    pub is_bold: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Words {
    pub name: String,
    pub beside: String,
    pub about: String,
    pub tone: Tone,
    pub is_bold: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Button<M> {
    pub text: String,
    pub icon: Option<Icon>,
    pub is_main: bool,
    pub means: Option<M>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Leads {
    #[default]
    Nowhere,
    ToOthers,
    ToAList,
}

#[derive(Clone)]
pub struct BarButton<M> {
    pub icon: Option<Icon>,
    pub swatch: Option<Rgb>,
    pub text: String,
    pub is_chosen: bool,
    pub is_main: bool,
    pub is_small: bool,
    pub leads: Leads,
    pub means: Option<M>,
    pub menu: Option<Menus<M>>,
}

#[derive(Clone)]
pub struct Item<M> {
    pub icon: Option<Icon>,
    pub picture: Option<Picture>,
    pub text: String,
    pub tone: Tone,
    pub about: String,
    pub is_chosen: bool,
    pub means: Option<M>,
    pub menu: Option<Menus<M>>,
}

#[derive(Clone)]
pub struct Cell<M> {
    pub name: String,
    pub icon: Icon,
    pub picture: Option<Picture>,
    pub side: f32,
    pub tone: Tone,
    pub is_chosen: bool,
    pub means: Option<M>,
    pub menu: Option<Menus<M>>,
}

#[derive(Clone)]
pub struct Photo<M> {
    pub name: String,
    pub about: String,
    pub picture: Option<Picture>,
    pub stands_for: Option<Picture>,
    pub icon: Icon,
    pub tone: Tone,
    pub is_chosen: bool,
    pub is_always_named: bool,
    pub menu: Option<Menus<M>>,
    pub flies: Option<Flies>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Flies {
    pub key: String,
    pub halvings: Arc<[Picture]>,
}

pub trait TableCells: Send + Sync + fmt::Debug {
    fn cell_text(&self, row: usize, column: usize) -> Option<String>;

    fn cell_description(&self, _row: usize, _column: usize) -> Option<String> {
        None
    }

    fn row_is_expandable(&self, _row: usize) -> bool {
        false
    }

    fn row_is_expanded(&self, _row: usize) -> bool {
        false
    }

    fn row_level(&self, _row: usize) -> Option<u8> {
        None
    }
}

#[derive(Clone)]
pub struct Many<M> {
    pub count: usize,
    pub wide: Option<f32>,
    pub tall: f32,
    pub is_a_table: bool,
    pub made: Rc<dyn Fn(usize) -> Element<M>>,
    pub picks: Option<Picks<M>>,
    pub naming: Option<(usize, Typing<M>)>,
    pub named: Option<Rc<dyn Fn(usize) -> u64>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Column {
    pub text: String,
    pub tone: Tone,
    pub wide: f32,
    pub is_at_the_end: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LineEnd {
    Sign(Icon, Tone),
    Share(f32),
}

#[derive(Clone)]
pub struct Line<M> {
    pub icon: Icon,
    pub picture: Option<Picture>,
    pub side: f32,
    pub text: String,
    pub tone: Tone,
    pub after: Option<Icon>,
    pub ends_with: Option<LineEnd>,
    pub columns: Vec<Column>,
    pub is_chosen: bool,
    pub means: Option<M>,
    pub menu: Option<Menus<M>>,
}

#[derive(Clone)]
pub struct Head<M> {
    pub text: String,
    pub wide: Option<f32>,
    pub is_at_the_end: bool,
    pub is_falling: Option<bool>,
    pub inset: f32,
    pub total: Option<String>,
    pub total_tone: Tone,
    pub means: M,
    pub resized: Option<Turned<M, Option<f32>>>,
    pub menu: Option<Menus<M>>,
}

#[derive(Clone)]
pub struct Trail<M> {
    pub parents: Vec<Crumb<M>>,
    pub parents_as: Size,
    pub leads_to_others: bool,
    pub name: String,
    pub about: String,
    pub about_tone: Tone,
    pub means: Option<M>,
    pub menu: Option<Menus<M>>,
}

#[derive(Clone)]
pub struct Crumb<M> {
    pub picture: Option<Picture>,
    pub text: String,
    pub means: M,
    pub menu: Option<Menus<M>>,
}

#[derive(Clone)]
pub struct Tool<M> {
    pub icon: Icon,
    pub text: String,
    pub told: String,
    pub means: Option<M>,
    pub menu: Option<Menus<M>>,
}

#[derive(Clone)]
pub struct Tools<M> {
    pub main: Option<Tool<M>>,
    pub groups: Vec<Vec<Tool<M>>>,
    pub at_the_end: Vec<Tool<M>>,
}

#[derive(Clone, Debug)]
pub struct Leaf<M> {
    pub view: Element<M>,
    pub wide: f32,
    pub tallest: f32,
}

#[derive(Clone)]
pub struct Stretches<M> {
    pub least: f32,
    pub most: f32,
    pub told: Turned<M, Option<(f32, f32)>>,
}

#[derive(Clone)]
pub struct Dialog<M> {
    pub title: String,
    pub icon: Icon,
    pub view: Element<M>,
    pub wide: f32,
    pub tall: f32,
    pub closed: M,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Heading {
    pub picture: Option<Picture>,
    pub about: String,
}

#[derive(Clone, Debug)]
pub struct Offer<M> {
    pub text: String,
    pub picture: Option<Picture>,
    pub means: M,
}

#[derive(Clone, Debug)]
pub struct Offers<M> {
    pub all: Vec<Offer<M>>,
    pub chosen: Option<usize>,
    pub unless_chosen: String,
}

#[derive(Clone, Debug)]
pub struct DropDown<M> {
    pub name: String,
    pub wide: f32,
    pub offers: Offers<M>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FieldEnd<M> {
    Told(String),
    Shows(M),
    Clears(M),
    Right,
    Wrong,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Keyword<M> {
    pub text: String,
    pub before: Option<Icon>,
    pub after: Option<Icon>,
    pub is_hollow: bool,
    pub told: String,
    pub means: M,
}

#[derive(Clone, Debug)]
pub struct Said<M> {
    pub text: String,
    pub is_code: bool,
    pub is_working: bool,
    pub beside: Option<(Icon, M)>,
}

#[derive(Clone)]
pub struct Sign<M> {
    pub icon: Icon,
    pub picture: Option<Picture>,
    pub text: String,
    pub tone: Tone,
    pub means: Option<M>,
    pub menu: Option<Menus<M>>,
    pub wheeled: Option<Turned<M, i32>>,
}

impl<M> Tool<M> {
    pub fn of(icon: Icon, text: impl Into<String>, means: Option<M>) -> Self {
        Self {
            icon,
            text: text.into(),
            told: String::new(),
            means,
            menu: None,
        }
    }

    #[must_use]
    pub fn told(self, told: impl Into<String>) -> Self {
        Self {
            told: told.into(),
            ..self
        }
    }

    #[must_use]
    pub fn opening(self, menu: Menus<M>) -> Self {
        Self {
            menu: Some(menu),
            ..self
        }
    }
}

impl<M> Offers<M> {
    pub fn text(&self) -> &str {
        self.chosen()
            .map_or(&self.unless_chosen, |offer| &offer.text)
    }

    pub fn chosen(&self) -> Option<&Offer<M>> {
        self.all.get(self.chosen?)
    }
}

impl<M> Said<M> {
    pub fn of(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            is_code: false,
            is_working: false,
            beside: None,
        }
    }
}

impl<M> Sign<M> {
    pub const fn of(icon: Icon) -> Self {
        Self {
            icon,
            picture: None,
            text: String::new(),
            tone: Tone::Plain,
            means: None,
            menu: None,
            wheeled: None,
        }
    }
}

#[derive(Clone)]
pub struct Aside<M> {
    pub view: Element<M>,
    pub foot: Option<Element<M>>,
    pub wide: Option<f32>,
    pub is_a_rail: bool,
    pub resized: Turned<M, Option<f32>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zoom {
    By(i32),
    Usual,
}

#[derive(Clone)]
pub struct Frame<M> {
    pub aside: Option<Aside<M>>,
    pub head: Option<Element<M>>,
    pub body: Element<M>,
    pub foot: Option<Element<M>>,
}

#[derive(Clone)]
pub struct Halves<M> {
    pub first: Element<M>,
    pub second: Element<M>,
    pub share: Option<f32>,
    pub is_stacked: bool,
    pub shared: Turned<M, Option<f32>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Room {
    pub before: f32,
    pub after: f32,
    pub above: f32,
    pub below: f32,
}

#[derive(Clone)]
pub struct Parted<M> {
    pub head: Element<M>,
    pub body: Element<M>,
    pub beside: Option<Element<M>>,
    pub foot: Element<M>,
}

#[derive(Clone)]
pub struct Spot<M> {
    pub icon: Icon,
    pub text: String,
    pub tone: Tone,
    pub is_chosen: bool,
    pub told: String,
    pub full: Option<f32>,
    pub soon: Option<f32>,
    pub end: Option<(Icon, M)>,
    pub means: Option<M>,
    pub menu: Option<Menus<M>>,
}

#[derive(Clone)]
pub enum End<M> {
    Nothing,
    Told(String),
    Icon(Icon),
    Press(String, M),
    Switch(bool, M),
    Turning(bool, M),
}

#[derive(Clone)]
pub struct Plate<M> {
    pub icon: Icon,
    pub picture: Option<Picture>,
    pub text: String,
    pub tone: Tone,
    pub about: String,
    pub end: End<M>,
    pub is_chosen: bool,
    pub means: Option<M>,
    pub menu: Option<Menus<M>>,
}

#[derive(Clone)]
pub struct Shown<M> {
    pub name: String,
    pub tall: f32,
    pub draw: Pen,
    pub is_chosen: bool,
    pub is_open: bool,
    pub means: Option<M>,
    pub menu: Option<Menus<M>>,
}

#[derive(Clone)]
pub struct Sample<M> {
    pub name: String,
    pub sign: Option<Icon>,
    pub tall: f32,
    pub caption: f32,
    pub below: f32,
    pub draw: Pen,
    pub is_chosen: bool,
    pub means: Option<M>,
}

#[derive(Clone, Debug)]
pub struct Sight<M> {
    pub picture: Option<Picture>,
    pub icon: Icon,
    pub sign: Option<Picture>,
    pub name: String,
    pub about: String,
    pub is_chosen: bool,
    pub means: Option<M>,
}

#[derive(Clone)]
pub enum Drops<M> {
    Menu(Menus<M>),
    Dotted(Rgb, Menus<M>),
    Leaf(&'static str),
    Led(Pen, Box<Self>),
    Word(Menus<M>),
}

impl<M> Plate<M> {
    pub fn of(icon: Icon, text: impl Into<String>) -> Self {
        Self {
            icon,
            picture: None,
            text: text.into(),
            tone: Tone::Plain,
            about: String::new(),
            end: End::Nothing,
            is_chosen: false,
            means: None,
            menu: None,
        }
    }
}

impl<M> Spot<M> {
    pub fn of(icon: Icon, text: impl Into<String>, means: M) -> Self {
        Self {
            icon,
            text: text.into(),
            tone: Tone::Plain,
            is_chosen: false,
            told: String::new(),
            full: None,
            soon: None,
            end: None,
            means: Some(means),
            menu: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Across,
    Fitted,
    Beside,
    Down,
    Close,
    Flush,
    Joined,
    Apart(u16),
    Titled(u16),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ruled {
    Page,
    Rail,
    Written,
    Wrong,
    BesideTheWrong,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Ground {
    #[default]
    Clear,
    Backdrop,
    Bar,
    Card,
    Stage,
    Opened,
    Folded,
    Unfolded,
    Well,
    Strip,
    Foot,
    Band,
    WarningBand,
    Warning,
    Button,
    Ruled(Ruled),
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Wide {
    #[default]
    Stretched,
    Snug,
    Fixed(f32),
}

#[derive(Clone)]
pub struct Paged<M> {
    pub strip: String,
    pub page: String,
    pub place: usize,
    pub lie: PagesLie,
    pub inner: Element<M>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PagesLie {
    BesideOneAnother,
    BelowOneAnother,
}

#[derive(Clone)]
pub struct Area<M> {
    pub key: String,
    pub ground: Ground,
    pub wide: Wide,
    pub least: f32,
    pub around: (f32, f32),
    pub is_chosen: bool,
    pub is_from_the_top: bool,
    pub means: Option<M>,
    pub menu: Option<Menus<M>>,
    pub told: Option<String>,
    pub inner: Element<M>,
}

#[derive(Clone)]
pub struct Stepper<M> {
    pub name: String,
    pub text: String,
    pub leaf: &'static str,
    pub wheeled: Turned<M, i32>,
}

#[derive(Clone)]
pub struct Spinner<M> {
    pub key: String,
    pub name: String,
    pub number: Number,
    pub said: Turned<M, f64>,
    pub wheeled: Turned<M, i32>,
}

#[derive(Clone)]
pub struct Swatch<M> {
    pub name: String,
    pub picture: Picture,
    pub sign: Option<Icon>,
    pub is_chosen: bool,
    pub means: Option<M>,
    pub raises: Option<&'static str>,
}

#[derive(Clone)]
pub struct Footed<M> {
    pub picture: Pen,
    pub tall: f32,
    pub icon: Icon,
    pub name: String,
    pub is_lit: bool,
    pub chip: Option<String>,
    pub word: Option<String>,
    pub means: M,
    pub foot: Option<Element<M>>,
}

#[derive(Clone, Debug)]
pub struct Before<M> {
    pub icon: Icon,
    pub told: String,
    pub means: M,
}

#[derive(Clone)]
pub enum Setting<M> {
    Switch {
        is_on: bool,
        turned: M,
    },
    Turning {
        is_on: bool,
        turned: M,
    },
    Choice {
        options: Vec<(String, M)>,
        chosen: Option<usize>,
    },
    Slider {
        of: String,
        number: Number,
        slid: Turned<M, f64>,
    },
    Icons {
        options: Vec<(Icon, M)>,
        chosen: Option<usize>,
    },
    Several {
        options: Vec<(String, bool, M)>,
    },
    Colours {
        options: Vec<(Rgb, M)>,
        chosen: Option<usize>,
        more: Vec<Swatch<M>>,
    },
    Stepped(Stepper<M>),
    Drops {
        text: String,
        drops: Drops<M>,
    },
    Press {
        text: String,
        means: Option<M>,
    },
    Typed(Typing<M>),
    Chords {
        chords: Vec<Chord>,
        struck: Turned<M, Option<Chord>>,
    },
    Told(String),
    Said(Said<M>),
    Offers(Offers<M>),
    Folds {
        is_open: bool,
        turned: M,
    },
}

#[derive(Clone)]
pub struct Typing<M> {
    pub key: String,
    pub text: String,
    pub unless_typed: String,
    pub icon: Option<Icon>,
    pub takes_the_keys: bool,
    pub is_wide: bool,
    pub selects: Option<usize>,
    pub typed: Turned<M, String>,
    pub entered: Option<M>,
}

#[derive(Clone)]
pub struct TypedLine<M> {
    pub typing: Typing<M>,
    pub size: Size,
    pub is_bold: bool,
    pub tone: Tone,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Toggle<M> {
    pub text: String,
    pub is_underlined: bool,
    pub is_on: bool,
    pub told: String,
    pub means: M,
}

#[derive(Clone)]
pub struct SecretTyping<M> {
    pub key: String,
    pub text: Secret,
    pub unless_typed: String,
    pub icon: Option<Icon>,
    pub takes_the_keys: bool,
    pub is_wide: bool,
    pub is_hidden: bool,
    pub typed: Turned<M, Secret>,
    pub entered: Option<M>,
}

pub(crate) enum ShownField<'a, M> {
    Plain(&'a Typing<M>),
    Secret(&'a SecretTyping<M>),
    Number { key: String, number: Number },
}

pub(crate) fn key_of_a_value((of, name): (&str, &str), number: &Number) -> String {
    let Number {
        least, most, unit, ..
    } = number;

    format!("value of {name} in {of} {least} {most} {unit}")
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stroke {
    Over { across: f32, down: f32 },
    Begins { across: f32, down: f32 },
    Goes { across: f32, down: f32 },
    Ends,
}

#[derive(Clone)]
pub struct Fold<M> {
    pub key: String,
    pub icon: Icon,
    pub picture: Option<Picture>,
    pub name: String,
    pub aside: String,
    pub warning: String,
    pub about: String,
    pub switch: String,
    pub is_on: bool,
    pub means: M,
    pub turned: M,
    pub carried: Turned<M, Shuffle>,
    pub menu: Option<Menus<M>>,
    pub shows: Option<Vec<Folded<M>>>,
}

#[derive(Clone)]
pub enum Folded<M> {
    Row {
        name: String,
        control: Box<Element<M>>,
        end: Option<Box<Element<M>>>,
    },
    Band(String),
    Whole(Element<M>),
}

#[derive(Clone)]
pub struct Gathered<M> {
    pub key: String,
    pub head: Element<M>,
    pub below: Option<Vec<(String, Element<M>)>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shuffle {
    To(usize),
    Away,
    LetGo,
}

#[derive(Clone)]
pub struct Brought<M> {
    pub told: String,
    pub carried: Turned<M, Shuffle>,
}

#[derive(Clone)]
pub struct Editor<M> {
    pub key: String,
    pub shown: Snapshot,
    pub wraps: bool,
    pub is_numbered: bool,
    pub share: f32,
    pub marked: Option<Needle>,
    pub colouring: Option<Colouring>,
    pub takes_the_keys: bool,
    pub tall: Option<f32>,
    pub is_written_as_the_interface: bool,
    pub done: Turned<M, Action>,
    pub zoomed: Option<Turned<M, i32>>,
    pub menu: Option<Menus<M>>,
    pub margin: Rc<Margin<M>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice<M> {
    pub text: String,
    pub tone: Tone,
    pub means: M,
}

#[derive(Clone)]
pub struct Drawn {
    pub wide: Option<f32>,
    pub tall: f32,
    pub draw: Pen,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Piece {
    pub at: vde_core::Rect,
    pub halvings: Arc<[Picture]>,
}

#[derive(Clone)]
pub struct Canvas<M> {
    pub key: String,
    pub size: vde_core::Size,
    pub tall: f32,
    pub pieces: Rc<[Piece]>,
    pub closer: Option<Closer>,
    pub under: Option<Pen>,
    pub over: Option<Pen>,
    pub hand: Hand<M>,
    pub gives: Option<Gives>,
    pub lies_in: Option<Rc<LiesIn<M>>>,
}

#[derive(Clone)]
pub struct LiesIn<M> {
    pub key: String,
    pub leaves: M,
    pub seen: Element<M>,
}

#[derive(Clone)]
pub struct Closeness<M> {
    pub canvas: String,
    pub is_out: bool,
    pub is_small: bool,
    pub leaves: M,
    pub slid: Turned<M, f64>,
    pub out_told: String,
    pub whole_told: String,
    pub told: NearnessTold<M>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Nearness {
    Out,
    Fitted,
    Percent(u32),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Closer {
    pub than: f32,
    pub pieces: Rc<[Piece]>,
}

#[derive(Clone)]
pub enum Hand<M> {
    Draws(Turned<M, Stroke>),
    Looks(Turned<M, i32>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Look {
    Closer(f32),
    Fitted,
    PixelByPixel,
    Along(f32),
    Scaled(f32),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Written {
    pub field: TextField,
    pub composing: String,
}

pub type TypedBy = Rc<dyn Fn(&mut TextField, &KeyEvent) -> bool>;

#[derive(Clone)]
pub struct Lettered<M> {
    pub key: String,
    pub field: TextField,
    pub caret: Rc<dyn Fn(Rect) -> Rect>,
    pub typed: TypedBy,
    pub written: Turned<M, Written>,
    pub entered: M,
}

#[derive(Clone)]
pub struct Afloat<M> {
    pub place: Placing,
    pub inner: Element<M>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SlabGround {
    #[default]
    Bar,
    Page,
    Raised,
}

#[derive(Clone)]
pub struct Slab<M> {
    pub ground: SlabGround,
    pub corner: f32,
    pub around: Room,
    pub inner: Element<M>,
}

#[derive(Clone)]
pub enum Element<M> {
    Text(Text),
    Prose(Text),
    CloseProse(Text),
    Centred(Text),
    Words(Words),
    Picture(Picture, f32),
    Button(Button<M>),
    Bar(Vec<Self>),
    BarButton(BarButton<M>),
    Zoom(String),
    Closeness(Box<Closeness<M>>),
    Item(Item<M>),
    Entry(Entry<M>),
    Cell(Cell<M>),
    Many(Many<M>),
    Album(Rc<Album>, Many<M>),
    Photo(Box<Photo<M>>),
    Line(Line<M>),
    Heads(Vec<Head<M>>),
    Crumbs(Vec<Crumb<M>>, Option<M>),
    Trail(Box<Trail<M>>),
    Tools(Box<Tools<M>>),
    Scrolled(String, Box<Self>),
    Low(f32, String, Box<Self>),
    Sideways(String, Box<Self>),
    Sign(Sign<M>),
    Setting {
        name: String,
        about: String,
        control: Setting<M>,
        before: Option<Before<M>>,
    },
    Framed(Box<Frame<M>>),
    Parted(Box<Parted<M>>),
    Prompt(Box<Prompt<M>>),
    Answered(Box<Answered<M>>),
    Answer(Answer<M>),
    Halves(Box<Halves<M>>),
    Around(Room, Box<Self>),
    Rows(Vec<Self>),
    Snug(Vec<Self>),
    Properties(Vec<Self>),
    Offering {
        name: String,
        about: Offers<M>,
        control: Setting<M>,
    },
    Switcher(Vec<Choice<M>>, Option<usize>),
    Spot(Spot<M>),
    Shown(Shown<M>),
    Sample(Sample<M>),
    Sight(Sight<M>),
    Plate(Plate<M>),
    Link(String, M),
    Rule,
    Fence(f32),
    Slider(Number, Turned<M, f64>),
    Track(Number, Turned<M, f64>),
    MutedTrack(Number, Turned<M, f64>),
    Choices(Vec<Choice<M>>, Option<usize>),
    Typing(Typing<M>),
    TypedLine(Box<TypedLine<M>>),
    Secret(SecretTyping<M>),
    Pill(SecretTyping<M>),
    Spinner(Spinner<M>),
    Drawn(Drawn),
    Filling(Pen),
    Canvas(Canvas<M>),
    Several(Way, Vec<Self>),
    Card(Box<Self>),
    News(Box<News<M>>),
    Level(Level<M>),
    Caption(Box<Caption<M>>),
    Waiting(u64, String),
    Hollow(Icon, String, String),
    Pile(Pile<M>),
    AtMost(f32, Box<Self>),
    AsTallAs(f32, Box<Self>),
    Page(f32, Box<Self>),
    Middle(Box<Self>),
    Told(String, Box<Self>),
    Called(String, Box<Self>),
    Spoken(String, Box<Self>),
    Hushed(String, Box<Self>),
    Address(String, Box<Self>),
    Cells(Arc<dyn TableCells>, Box<Self>),
    Raises(&'static str, Box<Self>),
    Takes(Takes<M>, Box<Self>),
    Keeps(Keeps<M>, Box<Self>),
    OpensWhenHeld(M, Box<Self>),
    ChosenByItsMenu(M, Box<Self>),
    Zooms(Turned<M, Zoom>, Box<Self>),
    Dimmed(Box<Self>),
    Sought(Rc<[String]>, Box<Self>),
    AboutBeside(Box<Self>),
    Gliding(String, Box<Self>),
    Turning(String, (f32, f32), f32, Box<Self>),
    Paged(Box<Paged<M>>),
    OneMark(String, Box<Self>),
    Stroked(Turned<M, Stroke>, Box<Self>),
    Steered(Steered<M>, Box<Self>),
    Shuffled(String, Turned<M, Shuffle>, Box<Self>),
    Afloat(Box<Self>, Vec<Afloat<M>>),
    Dropping(Box<Self>, Box<Self>),
    Lettered(Lettered<M>, Box<Self>),
    Editor(Editor<M>),
    Grid(Box<Grid<M>>),
    Plane(Box<Plane<M>>),
    Quick(Box<Quick<M>>),
    Dock(Box<Dock<M>>),
    Model(Box<Model<M>>),
    Previews(Box<Arranged<M>>),
    Greeting(Box<Greeting<M>>),
    Progress(f32),
    Facts(Vec<(String, String)>),
    Copies(String, Box<Self>),
    Floating(f32, Box<Self>),
    Slab(Box<Slab<M>>),
    Toggled(Typing<M>, Vec<Toggle<M>>),
    Strip(Box<Self>),
    Quiet {
        text: String,
        means: Option<M>,
        is_small: bool,
    },
    Keyed(String, Box<Self>),
    Bare(Box<Self>),
    Ruled(f32, Box<Self>),
    Area(Box<Area<M>>),
    Brought(Brought<M>, Box<Self>),
    Segmented(Vec<Choice<M>>, Option<usize>),
    Footed(Vec<Footed<M>>),
    Wrapped(usize, f32, Vec<Self>),
    Folding(Vec<Fold<M>>),
    Gathering(Vec<Gathered<M>>),
    LookedAt(Turned<M, bool>, Box<Self>),
    Flowing(f32, Vec<Self>),
    Tick(Tick<M>),
    Ended(FieldEnd<M>, Box<Self>),
    Tiles(Vec<Choice<M>>, Option<usize>),
    DropDown(DropDown<M>),
    Off(Box<Self>),
    Keyword(Keyword<M>),
    Alone(Icon, f32),
    Unfolds(bool, M),
    Branch(Box<Branch<M>>, Box<Self>),
    Month(Box<Calendar<M>>),
    Pad(Pad<M>),
    Spread,
    Parting,
    Edge,
    HeadingOfASide(String),
    Launched(Box<Launched<M>>),
}

impl<M> Area<M> {
    pub fn of(key: impl Into<String>, inner: Element<M>) -> Self {
        Self {
            key: key.into(),
            ground: Ground::Clear,
            wide: Wide::Stretched,
            least: 0.0,
            around: (0.0, 0.0),
            is_chosen: false,
            is_from_the_top: false,
            means: None,
            menu: None,
            told: None,
            inner,
        }
    }
}

impl<M> From<Area<M>> for Element<M> {
    fn from(area: Area<M>) -> Self {
        Self::Area(Box::new(area))
    }
}

impl<M> From<Slab<M>> for Element<M> {
    fn from(slab: Slab<M>) -> Self {
        Self::Slab(Box::new(slab))
    }
}

impl<M> fmt::Debug for Element<M> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut named = |name: &str, text: &str| formatter.debug_tuple(name).field(&text).finish();

        match self {
            Self::Text(text) => named("Text", &text.text),
            Self::Prose(text) => named("Prose", &text.text),
            Self::CloseProse(text) => named("CloseProse", &text.text),
            Self::Centred(text) => named("Centred", &text.text),
            Self::Words(words) => named("Words", &words.name),
            Self::Picture(picture, side) => formatter
                .debug_tuple("Picture")
                .field(picture)
                .field(side)
                .finish(),
            Self::Button(button) => named("Button", &button.text),
            Self::Bar(all) => formatter.debug_tuple("Bar").field(all).finish(),
            Self::BarButton(button) => named("BarButton", &button.text),
            Self::Zoom(key) => named("Zoom", key),
            Self::Closeness(closeness) => named("Closeness", &closeness.canvas),
            Self::Item(item) => named("Item", &item.text),
            Self::Entry(entry) => named("Entry", &entry.text),
            Self::Cell(cell) => named("Cell", &cell.name),
            Self::Line(line) => named("Line", &line.text),
            Self::Heads(heads) => formatter.debug_tuple("Heads").field(&heads.len()).finish(),
            Self::Crumbs(crumbs, _) => formatter
                .debug_tuple("Crumbs")
                .field(&crumbs.len())
                .finish(),
            Self::Trail(trail) => named("Trail", &trail.name),
            Self::Tools(tools) => formatter
                .debug_list()
                .entries(tools.groups.iter().flatten().map(|tool| &tool.text))
                .finish(),
            Self::Many(many) => formatter.debug_tuple("Many").field(&many.count).finish(),
            Self::Album(_, many) => formatter.debug_tuple("Album").field(&many.count).finish(),
            Self::Photo(photo) => formatter.debug_tuple("Photo").field(&photo.name).finish(),
            Self::Scrolled(key, inner) => formatter
                .debug_tuple("Scrolled")
                .field(key)
                .field(inner)
                .finish(),
            Self::Sideways(key, inner) => formatter
                .debug_tuple("Sideways")
                .field(key)
                .field(inner)
                .finish(),
            Self::Low(_, key, inner) => formatter
                .debug_tuple("Low")
                .field(key)
                .field(inner)
                .finish(),
            Self::Sign(sign) => named("Sign", &sign.text),
            Self::Setting { name, .. } => named("Setting", name),
            Self::Framed(frame) => formatter.debug_tuple("Framed").field(&frame.body).finish(),
            Self::Parted(parted) => formatter.debug_tuple("Parted").field(&parted.body).finish(),

            Self::Prompt(prompt) => formatter.debug_tuple("Prompt").field(&prompt.view).finish(),

            Self::Answered(answered) => formatter
                .debug_tuple("Answered")
                .field(&answered.body)
                .field(&answered.aside.as_ref().map(OnTheFoot::text))
                .field(
                    &answered
                        .answers
                        .iter()
                        .map(|answer| answer.text.as_str())
                        .collect::<Vec<_>>(),
                )
                .finish(),

            Self::Answer(answer) => named("Answer", &answer.text),

            Self::Halves(halves) => formatter
                .debug_tuple("Halves")
                .field(&halves.first)
                .field(&halves.second)
                .finish(),
            Self::Page(_, inner) => formatter.debug_tuple("Page").field(inner).finish(),
            Self::Around(_, inner) => formatter.debug_tuple("Around").field(inner).finish(),
            Self::Rows(all) => formatter.debug_tuple("Rows").field(all).finish(),
            Self::Snug(all) => formatter.debug_tuple("Snug").field(all).finish(),
            Self::Properties(all) => formatter.debug_tuple("Properties").field(all).finish(),
            Self::Offering { name, .. } => named("Offering", name),
            Self::Switcher(choices, _) => formatter
                .debug_tuple("Switcher")
                .field(&choices.len())
                .finish(),
            Self::Spot(spot) => named("Spot", &spot.text),
            Self::Shown(shown) => named("Shown", &shown.name),
            Self::Sample(sample) => named("Sample", &sample.name),
            Self::Sight(sight) => named("Sight", &sight.name),
            Self::Plate(plate) => named("Plate", &plate.text),
            Self::Link(text, _) => named("Link", text),
            Self::Rule => formatter.write_str("Rule"),
            Self::Fence(_) => formatter.write_str("Fence"),
            Self::Slider(number, _) => formatter.debug_tuple("Slider").field(number).finish(),
            Self::Spinner(spinner) => named("Spinner", &spinner.name),
            Self::Track(number, _) => formatter.debug_tuple("Track").field(number).finish(),

            Self::MutedTrack(number, _) => {
                formatter.debug_tuple("MutedTrack").field(number).finish()
            }

            Self::Choices(choices, _) => formatter
                .debug_tuple("Choices")
                .field(&choices.len())
                .finish(),
            Self::Typing(typing) => named("Typing", &typing.key),
            Self::TypedLine(line) => named("TypedLine", &line.typing.key),
            Self::Secret(typing) => named("Secret", &typing.key),
            Self::Pill(typing) => named("Pill", &typing.key),
            Self::Drawn(_) => formatter.write_str("Drawn"),
            Self::Filling(_) => formatter.write_str("Filling"),
            Self::Canvas(canvas) => named("Canvas", &canvas.key),
            Self::Several(way, all) => formatter
                .debug_tuple("Several")
                .field(way)
                .field(all)
                .finish(),
            Self::Card(inner) => formatter.debug_tuple("Card").field(inner).finish(),
            Self::News(news) => named("News", &news.title),
            Self::Level(level) => named("Level", &level.told),
            Self::Caption(caption) => named("Caption", &caption.name),
            Self::Waiting(_, text) => named("Waiting", text),
            Self::Hollow(_, title, _) => named("Hollow", title),
            Self::Pile(pile) => formatter
                .debug_tuple("Pile")
                .field(&pile.lies)
                .field(&pile.all)
                .finish(),
            Self::AtMost(wide, inner) => formatter
                .debug_tuple("AtMost")
                .field(wide)
                .field(inner)
                .finish(),
            Self::AsTallAs(tall, inner) => formatter
                .debug_tuple("AsTallAs")
                .field(tall)
                .field(inner)
                .finish(),
            Self::Middle(inner) => formatter.debug_tuple("Middle").field(inner).finish(),
            Self::Told(told, inner) => formatter
                .debug_tuple("Told")
                .field(told)
                .field(inner)
                .finish(),
            Self::Called(name, inner) => formatter
                .debug_tuple("Called")
                .field(name)
                .field(inner)
                .finish(),
            Self::Spoken(words, inner) => formatter
                .debug_tuple("Spoken")
                .field(words)
                .field(inner)
                .finish(),
            Self::Hushed(instead, inner) => formatter
                .debug_tuple("Hushed")
                .field(instead)
                .field(inner)
                .finish(),
            Self::Address(address, inner) => formatter
                .debug_tuple("Address")
                .field(address)
                .field(inner)
                .finish(),
            Self::Cells(_, inner) => formatter.debug_tuple("Cells").field(inner).finish(),
            Self::Raises(name, inner) => formatter
                .debug_tuple("Raises")
                .field(name)
                .field(inner)
                .finish(),
            Self::Takes(_, inner) => formatter.debug_tuple("Takes").field(inner).finish(),
            Self::Keeps(_, inner) => formatter.debug_tuple("Keeps").field(inner).finish(),

            Self::OpensWhenHeld(_, inner) => {
                formatter.debug_tuple("OpensWhenHeld").field(inner).finish()
            }

            Self::ChosenByItsMenu(_, inner) => formatter
                .debug_tuple("ChosenByItsMenu")
                .field(inner)
                .finish(),

            Self::Lettered(lettered, inner) => formatter
                .debug_tuple("Lettered")
                .field(&lettered.key)
                .field(inner)
                .finish(),
            Self::Dropping(inner, below) => formatter
                .debug_tuple("Dropping")
                .field(inner)
                .field(below)
                .finish(),
            Self::Afloat(below, afloat) => formatter
                .debug_tuple("Afloat")
                .field(below)
                .field(&afloat.len())
                .finish(),
            Self::Zooms(_, inner) => formatter.debug_tuple("Zooms").field(inner).finish(),
            Self::Dimmed(inner) => formatter.debug_tuple("Dimmed").field(inner).finish(),
            Self::Sought(words, inner) => formatter
                .debug_tuple("Sought")
                .field(words)
                .field(inner)
                .finish(),
            Self::AboutBeside(inner) => formatter.debug_tuple("AboutBeside").field(inner).finish(),
            Self::Gliding(key, inner) => formatter
                .debug_tuple("Gliding")
                .field(key)
                .field(inner)
                .finish(),
            Self::Paged(paged) => formatter
                .debug_struct("Paged")
                .field("strip", &paged.strip)
                .field("page", &paged.page)
                .field("place", &paged.place)
                .field("lie", &paged.lie)
                .field("inner", &paged.inner)
                .finish(),
            Self::OneMark(list, inner) => formatter
                .debug_tuple("OneMark")
                .field(list)
                .field(inner)
                .finish(),
            Self::Turning(key, from, _, inner) => formatter
                .debug_tuple("Turning")
                .field(key)
                .field(from)
                .field(inner)
                .finish(),
            Self::Stroked(_, inner) => formatter.debug_tuple("Stroked").field(inner).finish(),
            Self::Steered(steered, inner) => formatter
                .debug_tuple("Steered")
                .field(&steered.key)
                .field(inner)
                .finish(),
            Self::Shuffled(key, _, inner) => formatter
                .debug_tuple("Shuffled")
                .field(key)
                .field(inner)
                .finish(),
            Self::Editor(editor) => named("Editor", &editor.key),
            Self::Grid(grid) => named("Grid", &grid.key),
            Self::Plane(plane) => named("Plane", &plane.key),
            Self::Quick(quick) => match quick.page() {
                Some(page) => formatter.debug_tuple("Arriving").field(page).finish(),
                None => named("Quick", quick.name()),
            },
            Self::Model(model) => formatter
                .debug_tuple("Model")
                .field(&model.dock.parts.len())
                .finish(),
            Self::Dock(dock) => formatter
                .debug_tuple("Dock")
                .field(&dock.parts.len())
                .finish(),
            Self::Previews(arranged) => formatter
                .debug_tuple("Previews")
                .field(&arranged.previews.windows.len())
                .finish(),
            Self::Greeting(greeting) => named("Greeting", greeting.name()),
            Self::Progress(share) => formatter.debug_tuple("Progress").field(share).finish(),
            Self::Facts(facts) => formatter.debug_tuple("Facts").field(facts).finish(),
            Self::Copies(_, inner) => formatter.debug_tuple("Copies").field(inner).finish(),
            Self::Slab(slab) => formatter.debug_tuple("Slab").field(&slab.inner).finish(),

            Self::Floating(wide, inner) => formatter
                .debug_tuple("Floating")
                .field(wide)
                .field(inner)
                .finish(),
            Self::Toggled(typing, _) => named("Toggled", &typing.key),
            Self::Strip(inner) => formatter.debug_tuple("Strip").field(inner).finish(),
            Self::Quiet { text, .. } => named("Quiet", text),
            Self::Keyed(key, inner) => formatter
                .debug_tuple("Keyed")
                .field(key)
                .field(inner)
                .finish(),
            Self::Bare(inner) => formatter.debug_tuple("Bare").field(inner).finish(),
            Self::Ruled(_, inner) => formatter.debug_tuple("Ruled").field(inner).finish(),
            Self::Area(area) => formatter
                .debug_tuple("Area")
                .field(&area.key)
                .field(&area.inner)
                .finish(),
            Self::Brought(_, inner) => formatter.debug_tuple("Brought").field(inner).finish(),
            Self::Segmented(choices, _) => formatter
                .debug_tuple("Segmented")
                .field(&choices.len())
                .finish(),
            Self::Footed(all) => formatter.debug_tuple("Footed").field(&all.len()).finish(),
            Self::Wrapped(.., all) => formatter.debug_tuple("Wrapped").field(all).finish(),
            Self::Folding(all) => formatter
                .debug_list()
                .entries(all.iter().map(|fold| &fold.key))
                .finish(),
            Self::Gathering(all) => formatter
                .debug_list()
                .entries(all.iter().map(|one| (&one.key, &one.head, &one.below)))
                .finish(),
            Self::Flowing(_, all) => formatter.debug_tuple("Flowing").field(all).finish(),
            Self::LookedAt(_, inner) => formatter.debug_tuple("LookedAt").field(inner).finish(),
            Self::Tick(tick) => named("Tick", &tick.text),
            Self::Ended(_, inner) => formatter.debug_tuple("Ended").field(inner).finish(),
            Self::Tiles(choices, _) => formatter
                .debug_tuple("Tiles")
                .field(&choices.len())
                .finish(),
            Self::DropDown(drop) => named("DropDown", &drop.name),
            Self::Off(inner) => formatter.debug_tuple("Off").field(inner).finish(),
            Self::Keyword(word) => named("Keyword", &word.text),
            Self::Alone(..) => formatter.write_str("Alone"),

            Self::Unfolds(is_unfolded, _) => {
                formatter.debug_tuple("Unfolds").field(is_unfolded).finish()
            }

            Self::Pad(pad) => named("Pad", &pad.name),
            Self::Month(calendar) => formatter.debug_tuple("Month").field(&calendar.key).finish(),
            Self::Branch(branch, row) => formatter
                .debug_tuple("Branch")
                .field(&branch.name)
                .field(row)
                .finish(),
            Self::Spread => formatter.write_str("Spread"),
            Self::Parting => formatter.write_str("Parting"),
            Self::Edge => formatter.write_str("Edge"),

            Self::HeadingOfASide(text) => {
                formatter.debug_tuple("HeadingOfASide").field(text).finish()
            }

            Self::Launched(launched) => {
                let mut told = formatter.debug_tuple("Launched");

                told.field(&launched.name());
                launched.each_inner(&mut |inner| {
                    told.field(inner);
                });
                told.finish()
            }
        }
    }
}

impl<M> Element<M> {
    pub fn text(text: impl Into<String>) -> Self {
        Self::toned(text, Tone::Plain)
    }

    pub fn toned(text: impl Into<String>, tone: Tone) -> Self {
        Self::Text(Text {
            text: text.into(),
            tone,
            ..Text::default()
        })
    }

    pub fn title(text: impl Into<String>) -> Self {
        Self::Text(Text {
            text: text.into(),
            size: Size::Large,
            ..Text::default()
        })
    }

    pub fn wrapped_title(text: impl Into<String>) -> Self {
        Self::Prose(Text {
            text: text.into(),
            size: Size::Large,
            tone: Tone::Plain,
            is_bold: true,
        })
    }

    pub fn heading(text: impl Into<String>) -> Self {
        Self::Text(Text {
            text: text.into(),
            is_bold: true,
            ..Text::default()
        })
    }

    pub fn prose(text: impl Into<String>, tone: Tone) -> Self {
        Self::Prose(Text {
            text: text.into(),
            tone,
            ..Text::default()
        })
    }

    #[must_use]
    pub fn stroked(self, said: impl Fn(Stroke) -> M + 'static) -> Self {
        Self::Stroked(Rc::new(said), Box::new(self))
    }

    #[must_use]
    pub fn steered(self, steered: Steered<M>) -> Self {
        Self::Steered(steered, Box::new(self))
    }

    #[must_use]
    pub fn drops(self, below: Self) -> Self {
        Self::Dropping(Box::new(self), Box::new(below))
    }

    pub fn under(self, afloat: Vec<Afloat<M>>) -> Self {
        Self::Afloat(Box::new(self), afloat)
    }

    #[must_use]
    pub fn shuffled(self, key: impl Into<String>, said: impl Fn(Shuffle) -> M + 'static) -> Self {
        Self::Shuffled(key.into(), Rc::new(said), Box::new(self))
    }

    pub fn button(text: impl Into<String>, means: M) -> Self {
        Self::Button(Button {
            text: text.into(),
            icon: None,
            is_main: false,
            means: Some(means),
        })
    }

    pub fn main_button(text: impl Into<String>, means: M) -> Self {
        Self::Button(Button {
            text: text.into(),
            icon: None,
            is_main: true,
            means: Some(means),
        })
    }

    pub fn answers(buttons: Vec<Self>) -> Self {
        Self::row([Self::Spread].into_iter().chain(buttons).collect())
    }

    pub fn icon(icon: Icon, means: Option<M>) -> Self {
        Self::Button(Button {
            text: String::new(),
            icon: Some(icon),
            is_main: false,
            means,
        })
    }

    pub fn bar_button(icon: Icon, means: Option<M>) -> Self {
        Self::BarButton(BarButton {
            icon: Some(icon),
            swatch: None,
            text: String::new(),
            is_chosen: false,
            is_main: false,
            is_small: false,
            leads: Leads::Nowhere,
            means,
            menu: None,
        })
    }

    pub fn tick(text: impl Into<String>, ticked: Ticked, means: M) -> Self {
        Self::Tick(Tick {
            ticked,
            text: text.into(),
            means: Some(means),
        })
    }

    pub fn branch(branch: Branch<M>, parts: Vec<Self>) -> Self
    where
        M: Clone,
    {
        const STEP: f32 = 22.0;
        const UNFOLDS: f32 = 12.0;
        const AROUND: (f32, f32) = (8.0, 4.0);

        let tick = branch.tick.clone().map(|(ticked, ticks)| {
            Self::Tick(Tick {
                ticked,
                text: String::new(),
                means: Some(ticks),
            })
            .called(branch.name.clone())
        });
        let unfolding = branch.unfolds.clone().map_or_else(
            || Self::blank(UNFOLDS, 1.0),
            |(is_unfolded, unfolds)| Self::Unfolds(is_unfolded, unfolds),
        );
        let lead = if branch.depth == 0 {
            unfolding
        } else {
            let indented = branch.depth as f32 * STEP;

            Self::apart(0, vec![Self::blank(indented, 1.0), unfolding])
        };

        let row = tick.into_iter().chain([lead]).chain(parts).collect();
        let row = Self::around(AROUND.0, AROUND.1, Self::Several(Way::Fitted, row));

        Self::Branch(Box::new(branch), Box::new(row))
    }

    pub fn branching(branch: Branch<M>, row: Self) -> Self {
        Self::Branch(Box::new(branch), Box::new(row))
    }

    pub fn blank(wide: f32, tall: f32) -> Self {
        Self::Drawn(Drawn {
            wide: Some(wide),
            tall,
            draw: Rc::new(|_, _| {}),
        })
    }

    pub fn calendar(calendar: Calendar<M>) -> Self
    where
        M: Clone,
    {
        const IN_LINE_WITH_THE_ROWS: f32 = 10.0;
        const AROUND_THE_NAME: f32 = 3.0;

        let month = calendar.month.first_of_month();
        let from_today = months_between(calendar.today.first_of_month(), month);
        let turns = |months| (calendar.turned)(months);
        let turn = |icon, months, told: &str| Square {
            icon,
            means: Some(turns(months)),
            told: told.to_owned(),
        };

        let back = (from_today != 0).then(|| Self::link(common::today(), turns(-from_today)));
        let arrows = Quick::Signs(vec![
            turn(Icon::Left, -1, words::month_before()),
            turn(Icon::Right, 1, words::month_after()),
        ]);

        let head = [Self::heading(calendar.dates.month(month)), Self::Spread]
            .into_iter()
            .chain(back)
            .chain([arrows.into()])
            .collect();

        let before_the_name = Room {
            before: IN_LINE_WITH_THE_ROWS,
            above: AROUND_THE_NAME,
            below: AROUND_THE_NAME,
            ..Room::default()
        };

        Self::stacked(vec![
            Self::with_room(before_the_name, Self::row(head)),
            Self::Month(Box::new(calendar)),
        ])
    }

    pub fn switch(name: impl Into<String>, is_on: bool, turned: M) -> Self {
        Self::Setting {
            name: name.into(),
            about: String::new(),
            control: Setting::Switch { is_on, turned },
            before: None,
        }
    }

    pub fn typing(
        key: impl Into<String>,
        text: impl Into<String>,
        typed: impl Fn(String) -> M + 'static,
    ) -> Self {
        Self::Typing(Typing {
            key: key.into(),
            text: text.into(),
            unless_typed: String::new(),
            icon: None,
            takes_the_keys: false,
            is_wide: false,
            selects: None,
            typed: Rc::new(typed),
            entered: None,
        })
    }

    pub fn spinner(
        key: impl Into<String>,
        name: impl Into<String>,
        number: Number,
        said: impl Fn(f64) -> M + 'static,
    ) -> Self
    where
        M: 'static,
    {
        let said: Turned<M, f64> = Rc::new(said);
        let turned = Rc::clone(&said);

        Self::Spinner(Spinner {
            key: key.into(),
            name: name.into(),
            number,
            said,
            wheeled: Rc::new(move |notches| turned(number.stepped(-f64::from(notches)).value)),
        })
    }

    pub fn label(text: impl Into<String>) -> Self {
        Self::Text(Text {
            text: text.into(),
            size: Size::Small,
            tone: Tone::Faint,
            is_bold: true,
        })
    }

    pub fn heading_of_a_side(text: impl Into<String>) -> Self {
        Self::HeadingOfASide(text.into())
    }

    pub fn gap(tall: f32) -> Self {
        Self::Drawn(Drawn {
            wide: None,
            tall,
            draw: Rc::new(|_, _| {}),
        })
    }

    #[must_use]
    pub fn told_apart_by(mut self, group: &str) -> Self {
        if let Self::Setting {
            control: Setting::Slider { of, .. },
            ..
        } = &mut self
        {
            group.clone_into(of);
        }

        self
    }

    #[must_use]
    pub fn with_its_setting(
        mut self,
        change: impl FnOnce(&mut String, &mut String, &mut Setting<M>),
    ) -> Self {
        fn within<M>(element: &mut Element<M>) -> Option<&mut Element<M>> {
            match element {
                Element::Setting { .. } => Some(element),
                Element::Several(_, all) => all.iter_mut().find_map(within),
                Element::Told(_, inner) | Element::Called(_, inner) => within(inner),
                _ => None,
            }
        }

        if let Some(Self::Setting {
            name,
            about,
            control,
            ..
        }) = within(&mut self)
        {
            change(name, about, control);
        }

        self
    }

    pub fn setting(
        name: impl Into<String>,
        about: impl Into<String>,
        control: Setting<M>,
        undo: Option<M>,
    ) -> Self {
        Self::Setting {
            name: name.into(),
            about: about.into(),
            control,
            before: undo.map(|means| Before {
                icon: Icon::Undo,
                told: common::undo().to_owned(),
                means,
            }),
        }
    }

    pub fn setting_after(
        before: Before<M>,
        name: impl Into<String>,
        about: impl Into<String>,
        control: Setting<M>,
    ) -> Self {
        Self::Setting {
            name: name.into(),
            about: about.into(),
            control,
            before: Some(before),
        }
    }

    pub fn editor(
        key: impl Into<String>,
        shown: Snapshot,
        done: impl Fn(Action) -> M + 'static,
    ) -> Self {
        Self::Editor(Editor {
            key: key.into(),
            shown,
            wraps: true,
            is_numbered: false,
            share: 1.0,
            marked: None,
            colouring: None,
            takes_the_keys: true,
            tall: None,
            is_written_as_the_interface: false,
            done: Rc::new(done),
            zoomed: None,
            menu: None,
            margin: Rc::default(),
        })
    }

    pub fn lines(
        key: impl Into<String>,
        shown: Snapshot,
        tall: f32,
        done: impl Fn(Action) -> M + 'static,
    ) -> Self {
        match Self::editor(key, shown, done) {
            Self::Editor(editor) => Self::Editor(Editor {
                tall: Some(tall),
                takes_the_keys: false,
                ..editor
            }),
            element => element,
        }
    }

    pub const fn stacked(all: Vec<Self>) -> Self {
        Self::Several(Way::Flush, all)
    }

    pub fn link(text: impl Into<String>, means: M) -> Self {
        Self::Link(text.into(), means)
    }

    pub fn framed(frame: Frame<M>) -> Self {
        Self::Framed(Box::new(frame))
    }

    pub fn halves(halves: Halves<M>) -> Self {
        Self::Halves(Box::new(halves))
    }

    pub fn parted(parted: Parted<M>) -> Self {
        Self::Parted(Box::new(parted))
    }

    pub fn around(across: f32, down: f32, inner: Self) -> Self {
        let room = Room {
            before: across,
            after: across,
            above: down,
            below: down,
        };

        Self::with_room(room, inner)
    }

    pub fn with_room(room: Room, inner: Self) -> Self {
        Self::Around(room, Box::new(inner))
    }

    pub const fn row(all: Vec<Self>) -> Self {
        Self::Several(Way::Across, all)
    }

    pub const fn apart(gap: u16, all: Vec<Self>) -> Self {
        Self::Several(Way::Apart(gap), all)
    }

    pub const fn beside(all: Vec<Self>) -> Self {
        Self::Several(Way::Beside, all)
    }

    pub const fn joined(all: Vec<Self>) -> Self {
        Self::Several(Way::Joined, all)
    }

    pub const fn close(all: Vec<Self>) -> Self {
        Self::Several(Way::Close, all)
    }

    pub const fn column(all: Vec<Self>) -> Self {
        Self::Several(Way::Down, all)
    }

    pub fn card(inner: Self) -> Self {
        Self::Card(Box::new(inner))
    }

    pub fn at_most(wide: f32, inner: Self) -> Self {
        Self::AtMost(wide, Box::new(inner))
    }

    pub fn as_tall_as(tall: f32, inner: Self) -> Self {
        Self::AsTallAs(tall, Box::new(inner))
    }

    pub fn page(inner: Self) -> Self {
        Self::page_as_wide_as(READ_WITH_EASE, inner)
    }

    pub fn page_as_wide_as(most: f32, inner: Self) -> Self {
        Self::Page(most, Box::new(inner))
    }

    pub fn in_the_middle_of_the_page(parts: impl IntoIterator<Item = Self>) -> Self {
        Self::in_the_middle_below([], parts)
    }

    pub fn in_the_middle_below(
        above: impl IntoIterator<Item = Self>,
        parts: impl IntoIterator<Item = Self>,
    ) -> Self {
        const ABOVE_THE_MIDDLE: f32 = 40.0;

        let parts = above
            .into_iter()
            .chain([Self::Spread])
            .chain(parts)
            .chain([Self::gap(ABOVE_THE_MIDDLE), Self::Spread])
            .collect();

        Self::stacked(parts)
    }

    pub fn middle(inner: Self) -> Self {
        Self::Middle(Box::new(inner))
    }

    pub fn scrolled(key: impl Into<String>, inner: Self) -> Self {
        Self::Scrolled(key.into(), Box::new(inner))
    }

    pub fn no_taller_than(most: f32, key: impl Into<String>, inner: Self) -> Self {
        Self::Low(most, key.into(), Box::new(inner))
    }

    pub fn gliding(key: impl Into<String>, inner: Self) -> Self {
        Self::Gliding(key.into(), Box::new(inner))
    }

    pub fn turning(key: impl Into<String>, inner: Self) -> Self {
        Self::arriving(key, (0.0, 0.0), inner)
    }

    pub fn tab_of(
        strip: impl Into<String>,
        (place, page): (usize, impl Into<String>),
        inner: Self,
    ) -> Self {
        Self::paged(
            strip.into(),
            (place, page.into()),
            PagesLie::BesideOneAnother,
            inner,
        )
    }

    pub fn entry_of(
        list: impl Into<String>,
        (place, page): (usize, impl Into<String>),
        inner: Self,
    ) -> Self {
        Self::paged(
            list.into(),
            (place, page.into()),
            PagesLie::BelowOneAnother,
            inner,
        )
    }

    fn paged(strip: String, (place, page): (usize, String), lie: PagesLie, inner: Self) -> Self {
        Self::Paged(Box::new(Paged {
            strip,
            page,
            place,
            lie,
            inner,
        }))
    }

    pub fn with_one_mark(list: impl Into<String>, inner: Self) -> Self {
        Self::OneMark(list.into(), Box::new(inner))
    }

    pub fn arriving(key: impl Into<String>, from: (f32, f32), inner: Self) -> Self {
        Self::Turning(key.into(), from, 0.0, Box::new(inner))
    }

    pub fn uncovered(key: impl Into<String>, inner: Self) -> Self {
        const FALLS_BY: f32 = 4.0;
        const ONCE_THE_OTHERS_GAVE_WAY: f32 = 0.12;

        Self::Turning(
            key.into(),
            (0.0, -FALLS_BY),
            ONCE_THE_OTHERS_GAVE_WAY,
            Box::new(inner),
        )
    }

    pub fn sideways(key: impl Into<String>, inner: Self) -> Self {
        Self::Sideways(key.into(), Box::new(inner))
    }

    #[must_use]
    pub fn framed_by_what_holds_it(self) -> Self {
        Self::Bare(Box::new(self))
    }

    pub fn ruled(rail: f32, inner: Self) -> Self {
        Self::Ruled(rail, Box::new(inner))
    }

    pub fn told(self, about: impl Into<String>) -> Self {
        Self::Told(about.into(), Box::new(self))
    }

    #[must_use]
    pub fn called(self, name: impl Into<String>) -> Self {
        Self::Called(name.into(), Box::new(self))
    }

    #[must_use]
    pub fn spoken(self, words: impl Into<String>) -> Self {
        Self::Spoken(words.into(), Box::new(self))
    }

    #[must_use]
    pub fn hushed(self, instead: impl Into<String>) -> Self {
        Self::Hushed(instead.into(), Box::new(self))
    }

    #[must_use]
    pub fn linked_to(self, address: impl Into<String>) -> Self {
        Self::Address(address.into(), Box::new(self))
    }

    #[must_use]
    pub fn with_cells(self, cells: Arc<dyn TableCells>) -> Self {
        Self::Cells(cells, Box::new(self))
    }

    pub fn raises(self, leaf: &'static str) -> Self {
        Self::Raises(leaf, Box::new(self))
    }

    pub fn takes(self, files: impl Fn(Vec<PathBuf>) -> M + 'static) -> Self {
        Self::Takes(Rc::new(files), Box::new(self))
    }

    #[must_use]
    pub fn keeps(self, gift: impl Fn(Gift) -> M + 'static) -> Self {
        Self::Keeps(Rc::new(gift), Box::new(self))
    }

    #[must_use]
    pub fn opens_when_held(self, means: M) -> Self {
        Self::OpensWhenHeld(means, Box::new(self))
    }

    #[must_use]
    pub fn chosen_by_its_menu(self, means: M) -> Self {
        Self::ChosenByItsMenu(means, Box::new(self))
    }

    #[must_use]
    pub fn zooms(self, zoomed: impl Fn(Zoom) -> M + 'static) -> Self {
        Self::Zooms(Rc::new(zoomed), Box::new(self))
    }

    #[must_use]
    pub fn dimmed(self) -> Self {
        Self::Dimmed(Box::new(self))
    }

    #[must_use]
    pub fn sought(self, words: Rc<[String]>) -> Self {
        Self::Sought(words, Box::new(self))
    }

    #[must_use]
    pub fn as_tall(self, tall: f32) -> Self {
        Self::as_tall_as(tall, self)
    }

    #[must_use]
    pub fn ended(self, end: FieldEnd<M>) -> Self {
        Self::Ended(end, Box::new(self))
    }

    #[must_use]
    pub fn off(self) -> Self {
        Self::Off(Box::new(self))
    }

    #[must_use]
    pub fn about_beside(self) -> Self {
        Self::AboutBeside(Box::new(self))
    }

    pub(crate) fn within_its_strip(&self) -> &Self {
        match self {
            Self::Paged(paged) => paged.inner.within_its_strip(),
            _ => self,
        }
    }

    pub(crate) fn bare(&self) -> &Self {
        match self {
            Self::Told(_, inner)
            | Self::Called(_, inner)
            | Self::Spoken(_, inner)
            | Self::Hushed(_, inner)
            | Self::Address(_, inner)
            | Self::Cells(_, inner)
            | Self::Raises(_, inner)
            | Self::Takes(_, inner)
            | Self::Keeps(_, inner)
            | Self::OpensWhenHeld(_, inner)
            | Self::ChosenByItsMenu(_, inner)
            | Self::Afloat(inner, _)
            | Self::Dropping(inner, _)
            | Self::Lettered(_, inner)
            | Self::Zooms(_, inner)
            | Self::Dimmed(inner)
            | Self::Sought(_, inner)
            | Self::AboutBeside(inner)
            | Self::Gliding(_, inner)
            | Self::Turning(.., inner)
            | Self::OneMark(_, inner)
            | Self::Copies(_, inner)
            | Self::Keyed(_, inner)
            | Self::Bare(inner)
            | Self::Steered(_, inner)
            | Self::LookedAt(_, inner)
            | Self::Shuffled(.., inner) => inner.bare(),
            Self::Paged(paged) => paged.inner.bare(),

            Self::Launched(launched) => match &**launched {
                Launched::Placed(placed) => placed.inner.bare(),
                _ => self,
            },

            _ => self,
        }
    }

    pub(crate) fn each_part(&self, done: &mut impl FnMut(&Self)) {
        done(self);

        match self {
            Self::Framed(frame) => {
                let Frame {
                    aside,
                    head,
                    body,
                    foot,
                } = &**frame;

                let aside = aside.as_ref().map(|aside| &aside.view);

                for part in [aside, head.as_ref(), Some(body), foot.as_ref()]
                    .into_iter()
                    .flatten()
                {
                    part.each_part(done);
                }
            }

            Self::Parted(parted) => {
                let Parted {
                    head,
                    body,
                    beside,
                    foot,
                } = &**parted;

                for part in [head, body].into_iter().chain(beside).chain([foot]) {
                    part.each_part(done);
                }
            }

            Self::Halves(halves) => {
                halves.first.each_part(done);
                halves.second.each_part(done);
            }

            Self::Several(_, all)
            | Self::Pile(Pile { all, .. })
            | Self::Rows(all)
            | Self::Snug(all)
            | Self::Properties(all)
            | Self::Wrapped(.., all)
            | Self::Flowing(_, all)
            | Self::Bar(all) => all.iter().for_each(|element| element.each_part(done)),

            Self::Folding(all) => {
                for part in all.iter().filter_map(|fold| fold.shows.as_ref()).flatten() {
                    match part {
                        Folded::Row { control, end, .. } => {
                            control.each_part(done);

                            if let Some(end) = end {
                                end.each_part(done);
                            }
                        }

                        Folded::Whole(element) => element.each_part(done),
                        Folded::Band(_) => {}
                    }
                }
            }

            Self::Gathering(all) => {
                for one in all {
                    one.head.each_part(done);

                    for (_, part) in one.below.iter().flatten() {
                        part.each_part(done);
                    }
                }
            }

            Self::Footed(all) => all
                .iter()
                .filter_map(|one| one.foot.as_ref())
                .for_each(|element| element.each_part(done)),

            Self::Dropping(inner, below) => {
                inner.each_part(done);
                below.each_part(done);
            }

            Self::Afloat(below, afloat) => {
                below.each_part(done);
                afloat.iter().for_each(|one| one.inner.each_part(done));
            }

            Self::Card(inner)
            | Self::AtMost(_, inner)
            | Self::AsTallAs(_, inner)
            | Self::Page(_, inner)
            | Self::Middle(inner)
            | Self::Around(_, inner)
            | Self::Scrolled(_, inner)
            | Self::Sideways(_, inner)
            | Self::Low(.., inner)
            | Self::Told(_, inner)
            | Self::Called(_, inner)
            | Self::Spoken(_, inner)
            | Self::Hushed(_, inner)
            | Self::Address(_, inner)
            | Self::Cells(_, inner)
            | Self::Raises(_, inner)
            | Self::Takes(_, inner)
            | Self::Keeps(_, inner)
            | Self::OpensWhenHeld(_, inner)
            | Self::ChosenByItsMenu(_, inner)
            | Self::Lettered(_, inner)
            | Self::Zooms(_, inner)
            | Self::Dimmed(inner)
            | Self::Sought(_, inner)
            | Self::AboutBeside(inner)
            | Self::Gliding(_, inner)
            | Self::Turning(.., inner)
            | Self::OneMark(_, inner)
            | Self::Copies(_, inner)
            | Self::Floating(_, inner)
            | Self::Strip(inner)
            | Self::Keyed(_, inner)
            | Self::Bare(inner)
            | Self::Ruled(_, inner)
            | Self::LookedAt(_, inner)
            | Self::Ended(_, inner)
            | Self::Shuffled(.., inner)
            | Self::Branch(_, inner) => inner.each_part(done),
            Self::Quick(quick) => quick.each_inner(&mut |element| element.each_part(done)),
            Self::Area(area) => area.inner.each_part(done),
            Self::Slab(slab) => slab.inner.each_part(done),
            Self::Paged(paged) => paged.inner.each_part(done),

            Self::Launched(launched) => {
                launched.each_inner(&mut |element| element.each_part(done));
            }

            Self::Editor(editor) => {
                if let Some(hung) = &editor.margin.hung {
                    hung.head.each_part(done);
                    hung.body.each_part(done);
                }
            }

            Self::Prompt(prompt) => prompt.view.each_part(done),
            Self::Answered(answered) => answered.body.each_part(done),

            Self::Greeting(greeting) => {
                greeting.each_inner(&mut |element| element.each_part(done));
            }

            _ => {}
        }
    }

    pub(crate) fn each_field(&self, done: &mut impl FnMut(ShownField<'_, M>)) {
        self.each_part(&mut |part| match part {
            Self::Typing(typing)
            | Self::Toggled(typing, _)
            | Self::Setting {
                control: Setting::Typed(typing),
                ..
            } => done(ShownField::Plain(typing)),

            Self::TypedLine(line) => done(ShownField::Plain(&line.typing)),

            Self::Secret(typing) | Self::Pill(typing) => done(ShownField::Secret(typing)),
            Self::Spinner(spinner) => done(ShownField::Number {
                key: spinner.key.clone(),
                number: spinner.number,
            }),

            Self::Setting {
                name,
                control: Setting::Slider { of, number, .. },
                ..
            } => done(ShownField::Number {
                key: key_of_a_value((of, name), number),
                number: *number,
            }),

            Self::Many(many) | Self::Album(_, many) => {
                if let Some((_, typing)) = &many.naming {
                    done(ShownField::Plain(typing));
                }
            }

            Self::News(news) => {
                if let Some(reply) = &news.reply {
                    done(ShownField::Plain(&reply.typing));
                }
            }

            Self::Quick(quick) => match &**quick {
                Quick::Password(password) => done(ShownField::Secret(&password.typing)),
                Quick::Unlock(unlock) => done(ShownField::Secret(&unlock.typing)),
                _ => {}
            },

            Self::Greeting(greeting) => {
                if let Greeting::Password(password) = &**greeting {
                    done(ShownField::Secret(&password.typing));
                }
            }

            _ => {}
        });
    }

    pub(crate) fn each_editor(&self, done: &mut impl FnMut(&Editor<M>)) {
        self.each_part(&mut |part| {
            if let Self::Editor(editor) = part {
                done(editor);
            }
        });
    }

    pub(crate) fn each_grid(&self, done: &mut impl FnMut(Celled<'_, M>)) {
        self.each_part(&mut |part| match part {
            Self::Grid(grid) => done(Celled {
                key: &grid.key,
                takes_the_keys: grid.takes_the_keys,
                takes_the_pointer: grid.takes_the_pointer,
                follows_the_pointer: grid.follows_the_pointer,
                glides: grid.glides,
                pointer: grid.pointer,
                said: &grid.said,
                moved: None,
            }),

            Self::Plane(plane) => done(Celled {
                key: &plane.key,
                takes_the_keys: plane.takes_the_keys,
                takes_the_pointer: false,
                follows_the_pointer: true,
                glides: true,
                pointer: plane.pointer,
                said: &plane.said,
                moved: Some(&plane.moved),
            }),

            _ => {}
        });
    }
}
