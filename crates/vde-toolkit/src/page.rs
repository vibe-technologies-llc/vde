mod acts;
mod afloat;
mod album;
mod areas;
mod bars;
mod canvas;
mod cards;
mod closeness;
mod docked;
mod editor;
mod flight;
mod folding;
mod footed;
mod forms;
mod framed;
mod gathering;
mod greeting;
mod grid;
mod halves;
mod heard;
mod launched;
mod months;
mod news;
mod offers;
mod pads;
mod parted;
mod plane;
mod plates;
mod previews;
mod prompts;
mod quick;
mod samples;
mod sights;
mod sought;
mod stepped;
mod strips;
mod swatches;
mod switches;
mod table;
mod ticks;
mod tools;
mod trail;
mod trees;

use std::{
    cell::OnceCell,
    collections::{HashMap, HashSet},
    rc::Rc,
    sync::Arc,
};

use jiff::civil::Date;
use vde_aloud::{Landmark, Node, Role, TableInfo};
use vde_core::{Chord, Rgb, Secret};
use vde_render::PlacedCells;
use vde_theme::Wear;
use vde_widgets::{
    Answer, Coming, Entrance, Entry, Glider, GrowsFrom, Icon, Ink, Measure, Moving, Number, Rect,
    SecretField, Size, Sketch, Style, TextField, Tint, Touch, Wrapping, draw_a_switch_on,
    draw_a_touched_sign_before, draw_a_touched_slider, draw_bound, draw_field, draw_field_as,
    draw_secret_field, is_long_line, mixed, named, track_of, wide_while_waiting, width_of_keys,
};
use vde_words::common;

use self::{
    afloat::Dropped,
    bars::{LANE, room_left_for_a_bar},
    framed::{FACTS, Lead, ROOMY, SNUG, Sides},
    prompts::keeps_within_its_view,
    switches::{offers_of_a_choice, wide_of_pages},
    table::tall_of_the_heads,
    trees::Leading,
};
pub use self::{
    areas::{ground_of_what_is_opened, who_of_an_area},
    bars::{Bar, BarOf},
    canvas::{Canvases, Easel, Seeing},
    docked::{AROUND as AROUND_A_DOCK, round_of_a_bar},
    flight::{Flying, Hero},
    news::ground_of_cards,
    previews::who_of_a_preview,
    prompts::{
        BAR as BAR_OF_A_PROMPT, ROUND as ROUND_OF_A_PROMPT, draw_the_bar, touch_of_a_closer,
        who_answers,
    },
    tools::said_of,
};
use crate::{
    album::Album,
    dock::THE_PARTS,
    editor::{Board, KeptRows, Viewports},
    element::{
        Before, Brought, Button, Cell, Crumb, Drawn, Drops, Element, Item, Keeps, Many, Menus,
        Offers, SecretTyping, Setting, Shuffle, Sign, Steer, Stroke, TableCells, Takes, Text, Tone,
        Turned, TypedBy, TypedLine, Typing, Way, Words, Written, Zoom,
    },
    face::Band,
    grid::LaidGrid,
    heard::{Hearing, Label, TableSnapshot, said_and_chord},
    launched::{Joined, Launched},
    news::{Lift, Pile},
    picking::{Gives, Listed},
    plane::LaidPlane,
    previews::Peek,
    words,
};

pub const AROUND: f32 = 16.0;
const BETWEEN: f32 = 10.0;
const PROGRESS: f32 = 6.0;
const KEYS: f32 = 2.0;
const BETWEEN_ITEMS: f32 = 2.0;
const ROW: f32 = 34.0;
const SEARCH: f32 = 34.0;
const LINE: f32 = 30.0;
const ENTRY: f32 = 30.0;
const TOLD_ROW: f32 = 50.0;
const CONTROL: f32 = 28.0;
const ICON: f32 = 14.0;
const PICTURE: f32 = 20.0;
const ASIDE: f32 = 11.0;
const ASIDE_IN_A_SIGN: f32 = 7.0;
const BEFORE_THE_TEXT: f32 = 6.0;
const RADIUS: f32 = 7.0;
const GIVES_WAY_FOR: f32 = 0.06;
const UNDO: f32 = 24.0;
const SWITCH: (f32, f32) = (34.0, 20.0);
const WORKING: f32 = 14.0;
const BEFORE_THE_SWITCH: f32 = 10.0;
const ICON_OPTION: f32 = 42.0;
const NARROWEST_DROP: f32 = 150.0;
const WIDE_SLIDER: f32 = 230.0;
const LEAD: f32 = 16.0;
const AFTER_THE_LEAD: f32 = 8.0;
const WIDEST_DROP: f32 = 300.0;
const NARROWEST_CHORDS: f32 = 60.0;
const AROUND_THE_KEYS: f32 = 4.0;
const MOST_LINES: usize = 400;
const CHOSEN_SHARE: f32 = 0.2;
const OVER_THE_MAIN_ONE: f32 = 0.12;
const OFF: f32 = 0.55;

#[derive(Clone, Debug)]
pub enum Field {
    Plain(TextField),
    Secret(SecretField),
}

impl Field {
    pub const fn is_secret(&self) -> bool {
        matches!(self, Self::Secret(_))
    }

    pub fn insert(&mut self, text: &str) {
        match self {
            Self::Plain(field) => field.insert(text),
            Self::Secret(field) => field.insert(text),
        }
    }

    pub fn paste(&mut self, text: &str) {
        match self {
            Self::Plain(field) => field.paste(text),
            Self::Secret(field) => field.insert(text),
        }
    }
}

pub type Fields = HashMap<String, Field>;
pub type Regions = HashMap<String, f32>;
pub type Turns = HashMap<u64, Turn>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Turn {
    pub page: u64,
    pub place: usize,
    pub side: Side,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Before,
    There,
    After,
}

impl Side {
    const fn share(self) -> f32 {
        match self {
            Self::Before => -1.0,
            Self::There => 0.0,
            Self::After => 1.0,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Look<'a> {
    pub around: (f32, f32),
    pub is_in_the_middle: bool,
    pub is_a_list: bool,
    pub pointed: Option<(f32, f32)>,
    pub focused: Option<u64>,
    pub is_led_by_keys: bool,
    pub held: Option<u64>,
    pub slid: Option<(u64, f64)>,
    pub copied: Option<u64>,
    pub striking: Option<u64>,
    pub fields: &'a Fields,
    pub editors: &'a Viewports,
    pub rows: &'a KeptRows,
    pub regions: &'a Regions,
    pub turned: &'a Turns,
    pub band: Option<Band>,
    pub hung: Option<u64>,
    pub landing: Option<(u64, usize)>,
    pub shuffled: Option<(u64, (f32, f32))>,
    pub raised: Option<&'static str>,
    pub canvases: &'a Canvases,
    pub flight: Option<Flying<'a>>,
    pub bar_held: Option<BarOf>,
    pub widened: Option<(Widened, f32)>,
    pub hovered: Option<u64>,
    pub swiped: Option<(u64, f32)>,
    pub lifted: Option<u64>,
    pub takes_a_card: Option<&'static str>,
    pub slides: f32,
    pub pages_come_from: f32,
    pub is_adrift: bool,
    pub shows_live_windows: bool,
    pub peeked: Option<u64>,
    pub previewed: Option<u64>,
    pub marked: Option<Marked>,
    pub is_heard: bool,
    pub lower_edge: Option<f32>,
    pub joined: Option<Joined>,
    pub is_of_the_bar: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Marked {
    pub who: u64,
    pub is_outlined: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Widened {
    Aside,
    Half(u64),
    Column(usize),
}

#[derive(Clone)]
pub struct Widening<M> {
    pub of: Widened,
    pub from: f32,
    pub faces: f32,
    pub wide: f32,
    pub least: f32,
    pub most: f32,
    pub whole: Option<f32>,
    pub is_stacked: bool,
    pub resized: Turned<M, Option<f32>>,
}

#[derive(Clone)]
pub enum Typed<M> {
    Plain(Turned<M, String>),
    Secret {
        is_hidden: bool,
        typed: Turned<M, Secret>,
    },
    Number {
        number: Number,
        said: Turned<M, f64>,
    },
}

#[derive(Clone)]
pub enum Deed<M> {
    Say(M),
    Within {
        means: M,
        list: u64,
        at: usize,
    },
    Peek,
    Preview {
        brought: M,
        closed: M,
    },
    Choose {
        means: Vec<M>,
        chosen: Option<usize>,
        parts: Vec<Rect>,
    },
    Slide {
        number: Number,
        track: Rect,
        slid: Turned<M, f64>,
    },
    Type {
        key: String,
        field: Rect,
        size: Size,
        is_bold: bool,
        typed: Typed<M>,
        entered: Option<M>,
    },
    Letters {
        field: TextField,
        typed: TypedBy,
        written: Turned<M, Written>,
        entered: M,
    },
    Stroke {
        area: Rect,
        said: Turned<M, Stroke>,
        pad: Option<PadAt>,
    },
    Strike(Turned<M, Option<Chord>>),
    Steer {
        said: Turned<M, Steer>,
        is_holding: bool,
    },
    Edit {
        key: String,
        board: Board,
    },
    Cells,
    Picks(Listed<M>),
    Pick {
        list: u64,
        at: usize,
        grabs: Option<Rect>,
        name: Option<Rect>,
    },
    Widen(Widening<M>),
    Card {
        pressed: Option<M>,
        dismissed: M,
        width: f32,
        lift: Option<Lift<M>>,
    },
    OpenTheMenu,
    Offer(Offers<M>),
    Raise(&'static str),
    Repeat(M),
    Spin {
        leaf: &'static str,
        wheeled: Turned<M, i32>,
    },
    Zoom {
        key: String,
        notches: Option<f32>,
    },
    Look(Option<Gives>),
    Copy(String),
    LeaveTheAbout,
    LeaveTheLeaf,
    Answer(Answer),
    Days {
        days: Vec<Date>,
        parts: Vec<Rect>,
        chosen: Option<Date>,
        today: Date,
        picked: Turned<M, Date>,
        entered: Option<M>,
    },
    Nothing,
    GoAlongTheTabs,
    OpenATab,
}

impl<M> Deed<M> {
    fn named_at(self, place: Rect) -> Self {
        match self {
            Self::Pick {
                list, at, grabs, ..
            } => Self::Pick {
                list,
                at,
                grabs,
                name: Some(place),
            },
            deed => deed,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Among {
    pub group: u64,
    pub is_upright: bool,
    pub is_in_a_grid: bool,
    pub is_brought: bool,
    pub stands_among: Option<u64>,
    pub leaves: Option<Rect>,
}

#[derive(Clone)]
pub struct Target<M> {
    pub who: u64,
    pub rect: Rect,
    pub deed: Deed<M>,
    pub menu: Option<Menus<M>>,
    pub wheeled: Option<Turned<M, i32>>,
    pub told: Option<String>,
    pub takes: Option<Takes<M>>,
    pub keeps: Option<Keeps<M>>,
    pub opens: Option<M>,
    pub chosen_by_its_menu: Option<M>,
    pub another: Option<M>,
    pub shuffled: Option<Turned<M, Shuffle>>,
    pub among: Option<Among>,
    pub is_a_link: bool,
    pub is_passed_by_keys: bool,
    pub peek: Option<Peek<M>>,
    pub region: Option<usize>,
    pub widens: Option<Widening<M>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Across {
    InTheMiddle,
    AtTheTop,
    WordsGiveWay,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PadAt {
    pub at: (f32, f32),
    pub is_a_line: bool,
    pub told: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub who: u64,
    pub key: String,
    pub rect: Rect,
    pub region: Option<usize>,
}

pub struct Region {
    pub key: String,
    pub view: Rect,
    pub scrolled: f32,
    pub most: f32,
    pub bar: Option<Bar>,
    pub is_beside_the_page: bool,
    pub is_sideways: bool,
    pub within: Option<usize>,
}

pub type Carded<M> = (u64, Rect, Option<Turned<M, bool>>);

pub struct Hint {
    pub who: u64,
    pub place: Rect,
    pub region: Option<usize>,
    pub words: String,
}

pub struct Page<M> {
    pub view: Rect,
    pub cards: Vec<Carded<M>>,
    pub begins: Vec<(u64, M)>,
    pub targets: Vec<Target<M>>,
    pub hints: Vec<Hint>,
    pub brought: Vec<(String, Rect)>,
    pub regions: Vec<Region>,
    pub easels: Vec<(u64, Easel)>,
    pub leaves: Vec<(String, M)>,
    pub heroes: Vec<Hero>,
    pub marks: Vec<(String, Rect)>,
    pub miniatures: Vec<(String, Rect)>,
    pub zooms: Vec<(Rect, Turned<M, Zoom>)>,
    pub holds: Vec<u64>,
    pub ticks: Vec<u64>,
    pub chosen_spots: Vec<u64>,
    pub areas: Vec<Placed>,
    pub grids: Vec<LaidGrid>,
    pub planes: Vec<LaidPlane>,
    pub turned: Turns,
    pub scrolled: f32,
    pub most: f32,
    pub bar: Option<Bar>,
    pub heard: Option<Hearing>,
    pub main: Option<u64>,
    pub prompt: Option<Rect>,
    pub afloat: Vec<Rect>,
    pub side_ends: Option<f32>,
    pub beside_the_side: Option<Rect>,
}

#[derive(Clone, Copy)]
enum LiesOn {
    Anything,
    Card,
    WhatIsOpened,
    Band,
    WarningBand,
}

#[derive(Default)]
struct SettingWords {
    is_below: bool,
    name: Arc<[String]>,
    about: Arc<[String]>,
}

struct Pen<'a, 'b, M> {
    on: &'a mut Sketch<'b>,
    small: &'b OnceCell<Measure>,
    look: &'a Look<'a>,
    view: Rect,
    behind: Rgb,
    raises: Option<&'static str>,
    next_area_raises: bool,
    copies: Option<String>,
    keyed: Option<String>,
    picks: Option<(u64, usize)>,
    opened: Option<u64>,
    region: Option<usize>,
    lies_from: f32,
    ground_ends_at: Option<f32>,
    grows_from: GrowsFrom,
    known: HashSet<u64>,
    free_beside: f32,
    free_below: f32,
    regions: Vec<Region>,
    easels: Vec<(u64, Easel)>,
    leaves: Vec<(String, M)>,
    heroes: Vec<Hero>,
    landing: Option<flight::Landing>,
    is_below_a_flight: bool,
    marks: Vec<(String, Rect)>,
    miniatures: Vec<(String, Rect)>,
    zooms: Vec<(Rect, Turned<M, Zoom>)>,
    areas: Vec<Placed>,
    grids: Vec<LaidGrid>,
    planes: Vec<LaidPlane>,
    turned: Turns,
    is_in_a_table: bool,
    last_heads: Option<Vec<(u64, String)>>,
    table_cells: Option<Arc<dyn TableCells>>,
    table_row: Option<(u64, usize)>,
    link_address: Option<String>,
    leads: Option<Leading<M>>,
    is_dimmed: bool,
    sought: Option<Rc<[String]>>,
    is_bare: bool,
    is_told_beside: bool,
    tells_facts: bool,
    is_in_a_block: bool,
    lies_on: LiesOn,
    is_in_the_side_bar: bool,
    side_ends: Option<f32>,
    is_chosen_by_its_menu: bool,
    sides: Sides,
    beside_the_side: Option<Rect>,
    holds: Vec<u64>,
    ticks: Vec<u64>,
    chosen_spots: Vec<u64>,
    cards: Vec<Carded<M>>,
    begins: Vec<(u64, M)>,
    targets: Vec<Target<M>>,
    hints: Vec<Hint>,
    brought: Vec<(String, Rect)>,
    hearing: Option<Hearing>,
    dropped: Option<Dropped<M>>,
    is_one_with: Option<Rect>,
    main: Option<u64>,
    prompt: Option<Rect>,
    afloat: Vec<Rect>,
    mark: Option<u64>,
    card: Option<Rect>,
    joined: Option<Joined>,
    model: Option<Rect>,
}

pub fn pressed(over: Rgb, wear: &Wear) -> Rgb {
    const PRESSED: f32 = 0.14;

    let towards = if over == mixed(wear.accent, wear.on_accent, OVER_THE_MAIN_ONE) {
        wear.on_accent
    } else {
        wear.text
    };

    mixed(over, towards, PRESSED)
}

pub fn seen_over(rest: Rgb, over: Rgb, wear: &Wear) -> Rgb {
    const LEAST: f32 = 0.055;
    const POINTED: f32 = 0.07;

    let away = |colour: Rgb| {
        u16::from(rest.red.abs_diff(colour.red))
            + u16::from(rest.green.abs_diff(colour.green))
            + u16::from(rest.blue.abs_diff(colour.blue))
    };

    if away(over) < away(mixed(rest, wear.text, LEAST)) {
        mixed(rest, wear.text, POINTED)
    } else {
        over
    }
}

pub fn draw_a_sign_that_answers(
    on: &mut Sketch<'_>,
    (who, within): (u64, Rect),
    (icon, side): (Icon, f32),
    (ink, behind): (Rgb, Rgb),
    (is_held, is_copied): (bool, bool),
) {
    const DIPS_BY: f32 = 2.0;
    const RISES_BY: f32 = 4.0;

    let side = if is_held { side - DIPS_BY } else { side };

    if icon != Icon::Copy {
        on.icon_within(within, side, icon, ink, behind);
        return;
    }

    let rises = if is_copied { RISES_BY } else { 0.0 };
    let (icon, ink) = if is_copied {
        (Icon::Check, on.wear.success)
    } else {
        (icon, ink)
    };

    on.come(Coming {
        is_there_with_what_holds_it: true,
        takes_the_place_of_another: true,
        ..Coming::from(
            Entrance::Of(named(("copies", who, is_copied))),
            (0.0, on.of(rises)),
        )
    });
    on.icon_within(within, side, icon, ink, behind);
    on.entered();
}

impl SettingWords {
    fn of<M>(
        (name, about): (&str, &str),
        control: &Setting<M>,
        has_a_sign_before: bool,
        width: f32,
        measure: &Measure,
    ) -> Self {
        let beside = words_room_beside(control, has_a_sign_before, width, measure);
        let wide_as = measure.width_of(name);

        let is_below = is_below_its_name((name, wide_as), about, control, (beside, width), measure);
        let room = if is_below {
            let before = if has_a_sign_before {
                measure.of(UNDO)
            } else {
                0.0
            };

            width - before - measure.of(ASIDE)
        } else {
            beside
        };

        let wraps_its_name = !name.is_empty() && wide_as > room;
        let keeps_its_size = is_below
            || matches!(
                control,
                Setting::Switch { .. }
                    | Setting::Turning { .. }
                    | Setting::Told(_)
                    | Setting::Slider { .. }
                    | Setting::Drops { .. }
                    | Setting::Choice { .. }
                    | Setting::Offers(_)
                    | Setting::Press { .. }
                    | Setting::Typed(_)
            );
        let wraps_its_about =
            keeps_its_size && !about.is_empty() && measure.width_in(Size::Small, about) > room;

        let wrapped = |size, text, wraps: bool| {
            if wraps {
                measure.wrapped(size, text, room.max(1.0), MOST_LINES)
            } else {
                Arc::default()
            }
        };

        Self {
            is_below,
            name: wrapped(Size::Plain, name, wraps_its_name),
            about: wrapped(Size::Small, about, wraps_its_about),
        }
    }

    fn of_a_row<M>(element: &Element<M>, width: f32, measure: &Measure) -> Self {
        match element.bare() {
            Element::Setting {
                name,
                about,
                control,
                before,
            } => Self::of((name, about), control, before.is_some(), width, measure),
            _ => Self::default(),
        }
    }

    fn taller_for_the_name(&self, measure: &Measure) -> f32 {
        self.name.len().saturating_sub(1) as f32 * line_height(Size::Plain, measure).round()
    }

    fn taller_for_the_about(&self, measure: &Measure) -> f32 {
        self.about.len().saturating_sub(1) as f32 * tall_of_a_further_line(measure)
    }
}

impl<M> Widening<M> {
    pub(crate) fn told(&self, wide: f32, scale: f32) -> f32 {
        self.whole
            .map_or_else(|| (wide / scale).round(), |whole| wide / whole)
    }

    pub(crate) fn as_a_share(&self) -> Number {
        const STEP: f64 = 0.01;

        let share = |wide: f32| {
            let (from, over) = self.range_of_a_share();

            f64::from((wide - from) / over)
        };

        Number {
            value: share(self.wide),
            least: share(self.least),
            most: share(self.most),
            step: STEP,
            unit: "%",
            is_whole: false,
            is_slid: false,
            is_said_at_the_end: false,
        }
    }

    pub(crate) fn at_a_share(&self, share: f32) -> f32 {
        let (from, over) = self.range_of_a_share();

        from + share * over
    }

    fn range_of_a_share(&self) -> (f32, f32) {
        self.whole.map_or_else(
            || (self.least, (self.most - self.least).max(1.0)),
            |whole| (0.0, whole.max(1.0)),
        )
    }
}

impl<M> Default for Page<M> {
    fn default() -> Self {
        Self {
            view: Rect::default(),
            cards: Vec::new(),
            begins: Vec::new(),
            targets: Vec::new(),
            hints: Vec::new(),
            brought: Vec::new(),
            regions: Vec::new(),
            easels: Vec::new(),
            leaves: Vec::new(),
            heroes: Vec::new(),
            marks: Vec::new(),
            miniatures: Vec::new(),
            zooms: Vec::new(),
            holds: Vec::new(),
            ticks: Vec::new(),
            chosen_spots: Vec::new(),
            areas: Vec::new(),
            grids: Vec::new(),
            planes: Vec::new(),
            turned: Turns::new(),
            scrolled: 0.0,
            most: 0.0,
            bar: None,
            heard: None,
            main: None,
            prompt: None,
            afloat: Vec::new(),
            side_ends: None,
            beside_the_side: None,
        }
    }
}

impl<M> Target<M> {
    pub const fn takes_text(&self) -> bool {
        matches!(
            self.deed,
            Deed::Type { .. } | Deed::Edit { .. } | Deed::Cells
        )
    }
}

impl<M: Clone + 'static> Page<M> {
    pub fn drawn(
        root: &Element<M>,
        view: Rect,
        scrolled: f32,
        look: &Look<'_>,
        on: &mut Sketch<'_>,
    ) -> Self {
        Self::drawn_by(root, view, scrolled, (None, 0.0), look, on)
    }

    pub fn drawn_in_a_dialog(
        root: &Element<M>,
        view: Rect,
        scrolled: f32,
        opened: Option<u64>,
        look: &Look<'_>,
        on: &mut Sketch<'_>,
    ) -> Self {
        let free_beside = on.of(look.around.0);

        Self::drawn_by(root, view, scrolled, (opened, free_beside), look, on)
    }

    fn drawn_by(
        root: &Element<M>,
        view: Rect,
        scrolled: f32,
        (opened, free_beside): (Option<u64>, f32),
        look: &Look<'_>,
        on: &mut Sketch<'_>,
    ) -> Self {
        let around = around_of(root, look.around);
        let (beside, above) = (on.of(around.0), on.of(around.1));
        let width = (view.width - 2.0 * beside).max(1.0);

        let tall = if keeps_within_its_view(root) {
            view.height
        } else {
            tall(root, width, on.measure)
        };
        let most = (tall + 2.0 * above - view.height).max(0.0).round();
        let scrolled = scrolled.clamp(0.0, most);

        let whole = if look.is_in_the_middle {
            view.inset(beside).centered(width, tall.min(view.height))
        } else {
            Rect::new(
                view.x + beside,
                view.y + above - scrolled.round(),
                width,
                tall.max(view.height - 2.0 * above),
            )
        };
        let outer = on.clip_within(if look.is_a_list && most > 0.0 {
            Rect {
                y: view.y + above,
                height: (view.height - 2.0 * above).max(0.0),
                ..view
            }
        } else {
            view
        });
        let behind = if look.is_a_list {
            on.wear.raised
        } else if look.is_of_the_bar {
            on.wear.bar
        } else {
            on.wear.ground
        };

        let small = OnceCell::new();
        let mut sketch = Sketch {
            shapes: std::mem::take(&mut on.shapes),
            cut: std::mem::take(&mut on.cut),
            ..*on
        };

        let mut pen = Pen {
            on: &mut sketch,
            small: &small,
            look,
            view,
            behind,
            raises: None,
            next_area_raises: false,
            copies: None,
            keyed: None,
            picks: None,
            opened,
            region: None,
            lies_from: whole.y,
            ground_ends_at: None,
            grows_from: GrowsFrom::Above,
            known: HashSet::new(),
            free_beside,
            free_below: 0.0,
            regions: Vec::new(),
            easels: Vec::new(),
            leaves: Vec::new(),
            heroes: Vec::new(),
            landing: None,
            is_below_a_flight: false,
            marks: Vec::new(),
            miniatures: Vec::new(),
            zooms: Vec::new(),
            areas: Vec::new(),
            grids: Vec::new(),
            planes: Vec::new(),
            turned: Turns::new(),
            is_in_a_table: false,
            last_heads: None,
            table_cells: None,
            table_row: None,
            link_address: None,
            leads: None,
            is_dimmed: false,
            sought: None,
            is_bare: false,
            is_told_beside: false,
            tells_facts: false,
            is_in_a_block: false,
            lies_on: LiesOn::Anything,
            is_in_the_side_bar: false,
            afloat: Vec::new(),
            side_ends: None,
            is_chosen_by_its_menu: false,
            sides: Sides::default(),
            beside_the_side: None,
            holds: Vec::new(),
            ticks: Vec::new(),
            chosen_spots: Vec::new(),
            cards: Vec::new(),
            begins: Vec::new(),
            targets: Vec::new(),
            hints: Vec::new(),
            brought: Vec::new(),
            hearing: look.is_heard.then(Hearing::default),
            dropped: None,
            is_one_with: None,
            main: None,
            prompt: None,
            mark: None,
            card: None,
            joined: look.joined,
            model: None,
        };

        pen.draw(root, whole, 0);

        pen.draw_the_edges_of_the_sides(view);

        let (side_ends, beside_the_side) = (pen.side_ends, pen.beside_the_side);

        pen.draw_what_is_dropped();

        let mut heard = pen.hearing.take();

        if let Some(hearing) = &mut heard {
            hearing.catch_up(pen.targets.len());
        }

        let (targets, hints, brought, regions) = (pen.targets, pen.hints, pen.brought, pen.regions);
        let (easels, marks, zooms, holds) = (pen.easels, pen.marks, pen.zooms, pen.holds);
        let (cards, begins, ticks) = (pen.cards, pen.begins, pen.ticks);
        let (areas, miniatures, turned) = (pen.areas, pen.miniatures, pen.turned);
        let (chosen_spots, grids, planes) = (pen.chosen_spots, pen.grids, pen.planes);
        let (main, prompt, afloat) = (pen.main, pen.prompt, pen.afloat);
        let (leaves, heroes) = (pen.leaves, pen.heroes);

        on.shapes = sketch.shapes;
        on.island = sketch.island;
        on.typed_at = sketch.typed_at;
        on.clip_to(outer);

        let wide = on.of(LANE);
        let lane = Rect {
            x: view.right() - wide,
            width: wide,
            ..view
        };
        let bar = Bar::drawn(BarOf::Page, view, lane, (scrolled, most), look, on);

        Self {
            view,
            cards,
            begins,
            targets,
            hints,
            brought,
            regions,
            easels,
            leaves,
            heroes,
            marks,
            miniatures,
            zooms,
            holds,
            ticks,
            chosen_spots,
            areas,
            grids,
            planes,
            turned,
            scrolled,
            most,
            bar,
            heard,
            main,
            prompt,
            afloat,
            side_ends,
            beside_the_side,
        }
    }

    pub fn height_of(
        root: &Element<M>,
        width: f32,
        (beside, above): (f32, f32),
        measure: &Measure,
    ) -> f32 {
        let within = (width - 2.0 * measure.of(beside)).max(1.0);

        tall(root, within, measure) + 2.0 * measure.of(above)
    }

    pub fn height_unscrolled(
        root: &Element<M>,
        width: f32,
        (beside, above): (f32, f32),
        measure: &Measure,
    ) -> Option<f32> {
        let within = (width - 2.0 * measure.of(beside)).max(1.0);

        Some(tall_unscrolled(root, within, measure)? + 2.0 * measure.of(above))
    }

    pub fn cells(&self) -> Vec<PlacedCells> {
        self.grids.iter().map(|laid| laid.placed.clone()).collect()
    }

    pub fn at(&self, x: f32, y: f32) -> Option<&Target<M>> {
        self.targets
            .iter()
            .rfind(|target| self.is_at(target, (x, y)))
    }

    pub fn count_at(&self, x: f32, y: f32) -> usize {
        self.targets
            .iter()
            .filter(|target| self.is_at(target, (x, y)))
            .count()
    }

    fn is_at(&self, target: &Target<M>, (x, y): (f32, f32)) -> bool {
        target.rect.holds(x, y) && self.view_of(target).holds(x, y)
    }

    pub fn hint_at(&self, x: f32, y: f32) -> Option<&Hint> {
        self.hints
            .iter()
            .rfind(|hint| self.view_of_region(hint.region).holds(x, y) && hint.place.holds(x, y))
    }

    pub fn region_at(&self, x: f32, y: f32) -> Option<&Region> {
        self.scrolled_at((x, y), false)
    }

    pub fn sideways_at(&self, x: f32, y: f32) -> Option<&Region> {
        self.scrolled_at((x, y), true)
    }

    fn scrolled_at(&self, (x, y): (f32, f32), is_sideways: bool) -> Option<&Region> {
        self.regions.iter().rfind(|region| {
            region.is_sideways == is_sideways && region.most > 0.0 && region.view.holds(x, y)
        })
    }

    pub fn easel_at(&self, x: f32, y: f32) -> Option<(u64, &Easel)> {
        self.easels
            .iter()
            .rfind(|(_, easel)| easel.view.holds(x, y))
            .map(|(who, easel)| (*who, easel))
    }

    pub fn zoom_at(&self, x: f32, y: f32) -> Option<&Turned<M, Zoom>> {
        self.zooms
            .iter()
            .rfind(|(area, _)| area.holds(x, y))
            .map(|(_, zoomed)| zoomed)
    }

    pub fn left_from(&self, canvas: &str) -> Option<&M> {
        self.leaves
            .iter()
            .find(|(key, _)| key == canvas)
            .map(|(_, leaves)| leaves)
    }

    pub fn easel_of(&self, who: u64) -> Option<&Easel> {
        self.easels
            .iter()
            .find(|(known, _)| *known == who)
            .map(|(_, easel)| easel)
    }

    pub fn region_of(&self, who: u64) -> Option<&Region> {
        self.scrolled_around(who, false)
    }

    pub fn shifted_to_show(&self, who: u64, margin: f32) -> Option<(&Region, f32)> {
        let region = self.scrolled_around(who, true)?;
        let (rect, _) = self.lies(who)?;

        let before = region.view.x + margin - rect.x;
        let after = rect.right() + margin - region.view.right();

        let wanted = if before > 0.0 {
            region.scrolled - before
        } else {
            region.scrolled + after.max(0.0)
        };

        Some((region, wanted.clamp(0.0, region.most)))
    }

    fn lies(&self, who: u64) -> Option<(Rect, Option<usize>)> {
        let target = self.of(who).map(|target| (target.rect, target.region));

        target.or_else(|| {
            let placed = self.areas.iter().find(|placed| placed.who == who)?;

            Some((placed.rect, placed.region))
        })
    }

    fn scrolled_around(&self, who: u64, is_sideways: bool) -> Option<&Region> {
        let (_, innermost) = self.lies(who)?;

        std::iter::successors(
            innermost.and_then(|place| self.regions.get(place)),
            |region| self.regions.get(region.within?),
        )
        .find(|region| region.is_sideways == is_sideways)
    }

    fn view_of(&self, target: &Target<M>) -> Rect {
        self.view_of_region(target.region)
    }

    pub(crate) fn view_of_region(&self, region: Option<usize>) -> Rect {
        region
            .and_then(|region| self.regions.get(region))
            .map_or(self.view, |region| region.view)
    }

    pub fn take_a_button(&mut self, within: Rect, rect: Rect, who: u64, deed: Deed<M>) {
        self.regions.push(Region {
            key: format!("button {who}"),
            view: within,
            scrolled: 0.0,
            most: 0.0,
            bar: None,
            is_beside_the_page: true,
            is_sideways: false,
            within: None,
        });
        self.targets.push(Target {
            who,
            rect,
            deed,
            menu: None,
            wheeled: None,
            told: None,
            takes: None,
            keeps: None,
            opens: None,
            chosen_by_its_menu: None,
            another: None,
            shuffled: None,
            among: None,
            is_a_link: false,
            is_passed_by_keys: false,
            peek: None,
            region: Some(self.regions.len() - 1),
            widens: None,
        });
    }

    pub fn tell_of_the_last(&mut self, told: String) {
        if let Some(target) = self.targets.last_mut() {
            target.told = Some(told);
        }
    }

    pub fn name_the_last(&mut self, name: &str) {
        if let Some((target, hearing)) = self.targets.last().zip(self.heard.as_mut()) {
            hearing.labels.insert(target.who, Label::named(name));
        }
    }

    pub fn first_choice(&self) -> Option<u64> {
        self.targets
            .iter()
            .find(|target| matches!(target.deed, Deed::Choose { .. }))
            .map(|target| target.who)
    }

    pub fn taking_at(&self, x: f32, y: f32) -> Option<&Target<M>> {
        let target = self.at(x, y)?;

        match target.deed {
            Deed::Type { .. } | Deed::Edit { .. } | Deed::Cells => Some(target),
            _ if target.takes.is_some() => Some(target),
            Deed::Pick { list, .. } => self.of(list).filter(|list| list.takes.is_some()),
            _ => None,
        }
    }

    pub fn of(&self, who: u64) -> Option<&Target<M>> {
        self.targets.iter().find(|target| target.who == who)
    }

    pub fn spoken_name_of(&self, who: u64) -> Option<String> {
        let heard = self.heard.as_ref()?;
        let label = heard.labels.get(&who).map(|label| label.name.clone());

        label.filter(|name| !name.is_empty()).or_else(|| {
            let told = self.of(who)?.told.as_deref()?;

            Some(said_and_chord(told).0.to_owned())
        })
    }

    pub fn visible_of(&self, who: u64) -> Option<Rect> {
        let target = self.of(who)?;
        let is_beside_the_page = target
            .region
            .and_then(|region| self.regions.get(region))
            .is_some_and(|region| region.is_beside_the_page);

        let view = if is_beside_the_page {
            self.view_of(target)
        } else {
            self.view_of(target).shared_with(&self.view)
        };

        let seen = target.rect.shared_with(&view);

        (seen.width > 0.0 && seen.height > 0.0).then_some(target.rect)
    }

    pub fn looked_at_of(&self, who: u64) -> Option<Turned<M, bool>> {
        self.cards
            .iter()
            .find(|(card, _, _)| *card == who)
            .and_then(|(_, _, looked_at)| looked_at.clone())
    }

    pub fn lies_over(&mut self, below: Self) {
        let place = self.regions.len();

        self.regions.push(Region {
            key: "what lies below".to_owned(),
            view: below.view,
            scrolled: 0.0,
            most: 0.0,
            bar: None,
            is_beside_the_page: true,
            is_sideways: false,
            within: None,
        });

        if let (Some(heard), Some(under)) = (&mut self.heard, below.heard) {
            heard.lies_over(under, below.targets.len());
        }

        let targets = below.targets.into_iter().map(|target| Target {
            region: Some(place),
            ..target
        });

        let areas = below.areas.into_iter().map(|placed| Placed {
            region: Some(place),
            ..placed
        });

        self.targets.splice(0..0, targets);
        self.cards.splice(0..0, below.cards);
        self.areas.splice(0..0, areas);
    }

    pub fn visible_raising(&self, name: &'static str) -> Option<(u64, Rect)> {
        let target = self.targets.iter().find(|target| {
            matches!(
                target.deed,
                Deed::Raise(raised) | Deed::Spin { leaf: raised, .. } if raised == name
            )
        })?;
        let rect = self.visible_of(target.who)?;

        Some((target.who, rect))
    }

    pub fn place_in_the_order(&self, who: u64, among: Option<Among>, (x, y): (f32, f32)) -> usize {
        let group = among.map(|among| among.group);
        let beside: Vec<&Target<M>> = self
            .targets
            .iter()
            .filter(|target| {
                target.who != who
                    && target.among.map_or(group.is_none(), |among| {
                        Some(among.group) == group || group.is_some() && among.stands_among == group
                    })
                    && !target.among.is_some_and(|among| among.is_brought)
                    && (target.shuffled.is_some() || group.is_some())
            })
            .collect();
        let among = beside.first().and_then(|target| target.among);

        if among.is_some_and(|among| among.is_in_a_grid) {
            return beside
                .iter()
                .filter(|target| comes_before(target.rect, (x, y)))
                .count();
        }

        let others: Vec<(f32, f32)> = beside
            .into_iter()
            .map(|Target { rect, shuffled, .. }| {
                if shuffled.is_some() {
                    (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0)
                } else {
                    (rect.right(), rect.bottom())
                }
            })
            .collect();
        let reach = |of: fn(&(f32, f32)) -> f32| {
            let all = || others.iter().map(of);

            all().fold(f32::MIN, f32::max) - all().fold(f32::MAX, f32::min)
        };

        let is_across = match (among, &others[..]) {
            (Some(among), _) => !among.is_upright,
            (None, [(other_x, other_y)]) => (other_x - x).abs() > (other_y - y).abs(),
            (None, _) => reach(|at| at.0) > reach(|at| at.1),
        };

        if let Some(line) = height_of_a_line(among, &self.targets, &others) {
            return others
                .iter()
                .filter(|(other_x, other_y)| {
                    other_y + line / 2.0 < y || (other_y - y).abs() <= line / 2.0 && *other_x < x
                })
                .count();
        }

        others
            .iter()
            .filter(|(other_x, other_y)| {
                if is_across {
                    *other_x < x
                } else {
                    *other_y < y
                }
            })
            .count()
    }

    pub fn bar_of(&self, group: u64) -> Option<Rect> {
        self.targets
            .iter()
            .filter_map(|target| target.among)
            .find(|among| among.group == group && !among.is_brought)
            .and_then(|among| among.leaves)
    }

    fn reached_by_keys(&self) -> impl Iterator<Item = &Target<M>> {
        self.targets.iter().filter(|target| {
            !target.is_passed_by_keys
                && !matches!(
                    target.deed,
                    Deed::Nothing
                        | Deed::Pick { .. }
                        | Deed::Widen(Widening {
                            of: Widened::Column(_),
                            ..
                        })
                )
        })
    }

    pub fn across(&self, who: u64, by: isize) -> Option<u64> {
        let from = self.of(who)?.rect;

        self.reached_by_keys()
            .filter(|target| target.who != who && is_in_one_row(target.rect, from))
            .map(|target| (target, (target.rect.x - from.x) * by as f32))
            .filter(|(_, ahead)| *ahead > 0.0)
            .min_by(|(_, one), (_, other)| one.total_cmp(other))
            .map(|(target, _)| target.who)
    }

    fn first_beside_the_side(&self, who: u64) -> Option<u64> {
        let within = self.beside_the_side?;
        let is_typed_into = matches!(self.of(who)?.deed, Deed::Type { .. });

        self.reached_by_keys()
            .filter(|target| is_typed_into && lies_within(target.rect, within))
            .min_by(|one, other| {
                let (one, other) = (one.rect, other.rect);

                one.y.total_cmp(&other.y).then(one.x.total_cmp(&other.x))
            })
            .map(|target| target.who)
    }

    fn back_to_the_search(&self) -> Option<u64> {
        self.reached_by_keys()
            .find(|target| matches!(target.deed, Deed::Type { .. }))
            .map(|target| target.who)
    }

    pub fn up_or_down(&self, who: Option<u64>, by: isize) -> Option<u64> {
        if let Some(into) = who
            .filter(|_| by > 0)
            .and_then(|who| self.first_beside_the_side(who))
        {
            return Some(into);
        }

        let from = who.and_then(|who| self.of(who)).map(|target| target.rect);

        if let (Some(within), Some(from)) = (self.beside_the_side, from) {
            let is_beside = lies_within(from, within);
            let next =
                self.next_up_or_down(from, by, |rect| lies_within(rect, within) == is_beside);
            let back = || self.back_to_the_search().filter(|_| is_beside && by < 0);

            return next.or_else(back).or(who);
        }

        let from = who.and_then(|who| self.of(who)).map(|target| target.rect);
        let from = from.filter(|_| {
            who.is_some_and(|who| self.across(who, 1).or(self.across(who, -1)).is_some())
        });
        let Some(from) = from else {
            return self.beside(who, by);
        };
        self.next_up_or_down(from, by, |_| true).or(who)
    }

    fn next_up_or_down(&self, from: Rect, by: isize, may_be: impl Fn(Rect) -> bool) -> Option<u64> {
        let away = |rect: Rect| {
            let below = if by > 0 {
                rect.y - from.bottom()
            } else {
                from.y - rect.bottom()
            };
            let aside = (rect.x - from.right()).max(from.x - rect.right()).max(0.0);

            (below + 2.0 * aside, (rect.x - from.x).abs())
        };
        let is_beyond =
            |rect: Rect| (rect.y - from.y) * by as f32 > 0.0 && !is_in_one_row(rect, from);

        self.reached_by_keys()
            .filter(|target| is_beyond(target.rect) && may_be(target.rect))
            .map(|target| (target.who, away(target.rect)))
            .min_by(|(_, one), (_, other)| {
                one.0.total_cmp(&other.0).then(one.1.total_cmp(&other.1))
            })
            .map(|(who, _)| who)
    }

    pub fn beside(&self, who: Option<u64>, by: isize) -> Option<u64> {
        let reached: Vec<u64> = self.reached_by_keys().map(|target| target.who).collect();
        let last = reached.len().checked_sub(1)?;

        let at = who.and_then(|who| reached.iter().position(|other| *other == who));
        let next = match at {
            Some(at) => at.saturating_add_signed(by).min(last),
            None if by < 0 => last,
            None => 0,
        };

        Some(reached[next])
    }

    pub fn lists(&self) -> Vec<(u64, Listed<M>)> {
        self.targets
            .iter()
            .filter_map(|target| match &target.deed {
                Deed::Picks(listed) => Some((target.who, listed.clone())),
                _ => None,
            })
            .collect()
    }

    pub fn list_with_the_keys(&self) -> Option<u64> {
        let mut led = self
            .lists()
            .into_iter()
            .filter(|(_, listed)| listed.picks.has_the_keys)
            .map(|(who, _)| who);

        led.next().filter(|_| led.next().is_none())
    }

    pub fn item_of(&self, list: u64, at: usize) -> Option<u64> {
        self.targets
            .iter()
            .find(|target| {
                matches!(target.deed, Deed::Pick { list: of, at: place, .. } if of == list && place == at)
            })
            .map(|target| target.who)
    }

    pub fn scrolled_to_show(&self, who: u64, margin: f32) -> f32 {
        self.lies(who).map_or(self.scrolled, |(rect, _)| {
            self.scrolled_to(who, rect, margin)
        })
    }

    pub fn scrolled_to(&self, who: u64, rect: Rect, margin: f32) -> f32 {
        let (view, scrolled, most) = match self.region_of(who) {
            Some(region) => (region.view, region.scrolled, region.most),
            None => (self.view, self.scrolled, self.most),
        };
        let margin = margin.min(((view.height - rect.height) / 2.0).max(0.0));

        let above = view.y + margin - rect.y;
        let below = rect.bottom() + margin - view.bottom();

        let wanted = if above > 0.0 {
            scrolled - above
        } else {
            scrolled + below.min(-above).max(0.0)
        };

        wanted.clamp(0.0, most)
    }
}

impl<M: Clone + 'static> Pen<'_, '_, M> {
    fn draw(&mut self, element: &Element<M>, rect: Rect, who: u64) {
        let is_grouped = self.hearing.is_some() && self.hears_what_is_drawn(element, rect, who);

        match element {
            Element::Text(text) => {
                let ink = self.ink_of(text);

                self.on.left(rect, &text.text, ink);
                self.tells_if_cut(
                    named((who, "hint")),
                    rect,
                    ink.size,
                    ink.is_bold,
                    &text.text,
                );
            }

            Element::Prose(text) => {
                self.draw_prose(text, line_height(text.size, self.on.measure), rect);
            }

            Element::CloseProse(text) => {
                self.draw_prose(text, close_line_height(text.size, self.on.measure), rect);
            }

            Element::Centred(text) => self.draw_centred_prose(text, rect),
            Element::Words(words) => self.draw_name_and_about(words, rect),
            Element::Picture(picture, _) => self.on.picture(rect, picture),
            Element::Button(button) => self.draw_button(button, rect, who),
            Element::Bar(all) => self.draw_a_bar_of_buttons(all, rect, who),
            Element::BarButton(button) => self.draw_a_bar_button(button, rect, who),
            Element::Zoom(key) => self.draw_a_zoom(key, rect, who),
            Element::Closeness(closeness) => self.draw_a_closeness(closeness, rect, who),
            Element::Item(item) => self.draw_item(item, rect, who),
            Element::Entry(entry) => self.draw_an_entry(entry, rect, who),
            Element::Sign(sign) => self.draw_sign(sign, rect, who),
            Element::Cell(cell) => self.draw_cell(cell, rect, who),
            Element::Many(many) => self.draw_many(many, None, rect, who),
            Element::Album(album, many) => self.draw_many(many, Some(album), rect, who),
            Element::Photo(photo) => self.draw_a_photo(photo, rect, who),
            Element::Line(line) => self.draw_line(line, rect, who),
            Element::Heads(heads) => self.draw_the_heads(heads, rect, who),

            Element::Crumbs(crumbs, rest) => {
                self.draw_the_crumbs(crumbs, rest.as_ref(), rect, who);
            }

            Element::Trail(trail) => self.draw_a_trail(trail, rect, who),
            Element::Tools(tools) => self.draw_the_tools(tools, rect, who),

            Element::Scrolled(key, inner) | Element::Low(_, key, inner) => {
                self.draw_scrolled(key, inner, rect, who);
            }

            Element::Sideways(key, inner) => {
                self.draw_scrolled_sideways(key, inner, rect, who);
            }

            Element::Setting {
                name,
                about,
                control,
                before,
            } => self.draw_setting((name, about), control, before.as_ref(), rect, who),

            Element::Framed(frame) => self.draw_the_frame(frame, rect, who),
            Element::Parted(parted) => self.draw_the_parted(parted, rect, who),
            Element::Launched(launched) => self.draw_what_is_launched(launched, rect, who),
            Element::Prompt(prompt) => self.draw_the_prompt(prompt, rect, who),
            Element::Answered(answered) => self.draw_the_answered(answered, rect, who),
            Element::Answer(answer) => self.draw_an_answer(answer, rect, who),
            Element::Halves(halves) => self.draw_two_halves(halves, rect, who),
            Element::Rows(all) => self.draw_the_rows(all, ROOMY, rect, who),
            Element::Snug(all) => self.draw_the_rows(all, SNUG, rect, who),
            Element::Properties(all) => self.draw_the_rows(all, FACTS, rect, who),
            Element::Offering {
                name,
                about,
                control,
            } => self.draw_offering(name, about, control, rect, who),

            Element::Switcher(choices, chosen) => {
                self.draw_the_pages(choices, *chosen, rect, who);
            }

            Element::Spot(spot) => self.draw_a_spot(spot, rect, who),
            Element::Shown(shown) => self.draw_what_is_shown(shown, rect, who),
            Element::Sample(sample) => self.draw_a_sample(sample, rect, who),
            Element::Sight(sight) => self.draw_a_sight(sight, rect, who),
            Element::Plate(plate) => self.draw_a_plate(plate, rect, who),
            Element::Link(text, means) => self.draw_a_link(text, means, rect, who),
            Element::Rule => self.draw_a_rule(rect),
            Element::Fence(share) => self.draw_a_fence(*share, rect),

            Element::Around(room, inner) => {
                let [before, after, above, below] =
                    [room.before, room.after, room.above, room.below]
                        .map(|length| self.on.of(length));

                self.draw(
                    inner,
                    Rect::new(
                        rect.x + before,
                        rect.y + above,
                        (rect.width - before - after).max(1.0),
                        (rect.height - above - below).max(0.0),
                    ),
                    who,
                );
            }

            Element::Edge => self.on.fill(rect, self.on.wear.line, 0.0),
            Element::HeadingOfASide(text) => self.draw_the_heading_of_a_side(text, rect, who),

            Element::Slider(number, slid) => {
                let accent = self.on.wear.accent;

                self.draw_slider(number, slid, (rect, true), accent, who);
            }

            Element::Track(number, slid) => {
                let accent = self.on.wear.accent;

                self.draw_slider(number, slid, (rect, false), accent, who);
            }

            Element::MutedTrack(number, slid) => {
                let dim = self.on.wear.dim;

                self.draw_slider(number, slid, (rect, false), dim, who);
            }

            Element::Choices(choices, chosen) => {
                self.draw_the_pages(choices, *chosen, rect, who);
            }

            Element::Typing(typing) => self.draw_typing(typing, rect),
            Element::TypedLine(line) => self.draw_typed_line(line, rect),
            Element::Secret(typing) => self.draw_secret(typing, rect),
            Element::Pill(typing) => self.draw_a_pill(typing, rect, who),
            Element::Spinner(spinner) => self.draw_the_spinner(spinner, rect),

            Element::Stroked(said, inner) => {
                let island = self.on.island_within(rect);

                self.draw(inner, rect, named((who, "stroked")));
                self.on.island_to(island);
                self.target(
                    who,
                    rect,
                    Deed::Stroke {
                        area: rect,
                        said: said.clone(),
                        pad: None,
                    },
                    None,
                );
                self.ring(who, rect);
            }

            Element::Steered(steered, inner) => {
                let who = named(("steered", &steered.key));

                self.call(who, || {
                    Label::named(steered.name.as_str()).about(steered.told.as_str())
                });
                self.target(
                    who,
                    rect,
                    Deed::Steer {
                        said: steered.said.clone(),
                        is_holding: steered.is_holding,
                    },
                    None,
                );
                self.draw(inner, rect, named((who, "within")));
                self.ring(who, rect);
            }

            Element::Drawn(drawn) => {
                let outer = self.on.clip_within(rect);
                let cut_before = self.on.cut.len();

                (drawn.draw)(rect, self.on);
                self.on.clip_to(outer);

                let cut: Vec<_> = self.on.cut.drain(cut_before..).collect();

                for (place, (at, words)) in cut.into_iter().enumerate() {
                    self.tell_at(named((who, "cut", place)), at, words);
                }
            }

            Element::Filling(draw) => {
                let outer = self.on.clip_within(rect);
                let cut_before = self.on.cut.len();

                draw(rect, self.on);
                self.on.clip_to(outer);

                let cut: Vec<_> = self.on.cut.drain(cut_before..).collect();

                for (place, (at, words)) in cut.into_iter().enumerate() {
                    self.tell_at(named((who, "cut", place)), at, words);
                }
            }

            Element::Canvas(canvas) => self.draw_a_canvas(canvas, rect, who),

            Element::Several(way, all) => {
                let laid = all.iter().zip(laid_out(*way, all, rect, self.on.measure));
                let mut in_the_hand = None;

                for (place, (element, rect)) in laid.enumerate() {
                    if self.is_in_the_hand(element) {
                        in_the_hand = Some((place, element, rect));
                    } else {
                        self.draw(element, rect, named((who, place)));
                    }
                }

                if let Some((place, element, rect)) = in_the_hand {
                    self.draw(element, rect, named((who, place)));
                }
            }

            Element::News(news) => self.draw_news(news, rect),
            Element::Level(level) => self.draw_a_level(level, rect),
            Element::Caption(caption) => self.draw_a_caption(caption, rect),
            Element::Waiting(key, text) => self.draw_what_waits(*key, text, rect),
            Element::Hollow(icon, title, about) => self.draw_nothing(*icon, title, about, rect),
            Element::Pile(pile) => self.draw_a_pile(pile, rect, who),

            Element::Card(inner) => {
                let radius = self.on.of(RADIUS + 3.0);
                let thin = self.on.thin();
                let line = self.on.wear.line;
                let raised = ground_of_a_card(self.on.wear);
                let behind = std::mem::replace(&mut self.behind, raised);

                self.on.fill(rect, raised, radius);
                self.on.border(rect, line, radius, thin);

                let outer = self.card.replace(rect.inset(thin));

                self.draw(inner, rect.inset(self.on.of(AROUND)), named((who, "card")));
                self.card = outer;
                self.behind = behind;
            }

            Element::AtMost(_, inner) | Element::AsTallAs(_, inner) => self.draw(inner, rect, who),

            Element::Page(most, inner) => {
                let wide = self.on.of(*most).min(rect.width).round();

                self.draw(inner, rect.centered(wide, rect.height), who);
            }

            Element::Middle(inner) => {
                let wide = wide(inner, self.on.measure).min(rect.width).round();

                self.draw(inner, rect.centered(wide, rect.height), who);
            }

            Element::Told(told, inner) => {
                let before = self.targets.len();

                self.draw(inner, rect, who);

                if let Some(target) = self.targets.iter_mut().rfind(|target| target.who == who) {
                    target.told = Some(told.clone());
                } else if self.targets.len() == before {
                    let said = told.split('\t').next().unwrap_or_default();

                    self.tell_at(named((who, "told")), rect, told.clone());
                    self.note_words(rect, named((who, "told")), Role::Image, said);
                }
            }

            Element::Called(name, inner) => {
                let before = self.targets.len();

                self.draw(inner, rect, who);

                if let Some(first) = self.targets.get(before) {
                    let is_its_own = self.targets[before..]
                        .iter()
                        .any(|target| target.who == who);
                    let named = if is_its_own { who } else { first.who };

                    self.rename(named, name);
                } else {
                    self.note_words(rect, named((who, "called")), Role::Image, name);
                }
            }

            Element::Spoken(words, inner) => {
                self.draw(inner, rect, who);
                self.speaks(rect, who, words);
            }

            Element::Hushed(instead, inner) => {
                let hearing = self.hearing.take();

                self.draw(inner, rect, who);
                self.hearing = hearing;
                self.note_words(rect, named((who, "instead")), Role::Label, instead);
            }

            Element::Address(address, inner) => {
                let previous = self.link_address.replace(address.clone());

                self.draw(inner, rect, who);
                self.link_address = previous;
            }

            Element::Cells(cells, inner) => {
                let previous = self.table_cells.replace(Arc::clone(cells));

                self.draw(inner, rect, who);
                self.table_cells = previous;
            }

            Element::Shuffled(key, said, inner) => {
                let who = who_is_shuffled(key, inner);
                let rect = match self.look.shuffled {
                    Some((held, at)) if held == who => Rect {
                        x: if self.picks.is_some() {
                            rect.x
                        } else {
                            at.0.clamp(
                                self.view.x,
                                (self.view.right() - rect.width).max(self.view.x),
                            )
                        },
                        y: at.1.clamp(
                            self.view.y,
                            (self.view.bottom() - rect.height).max(self.view.y),
                        ),
                        ..rect
                    },
                    _ => rect,
                };

                self.draw(inner, rect, who);

                if let Some(target) = self
                    .targets
                    .iter_mut()
                    .rev()
                    .find(|target| target.who == who)
                {
                    target.shuffled = Some(said.clone());
                }
            }

            Element::Takes(takes, inner) => {
                if matches!(inner.bare(), Element::Several(..)) {
                    self.target(who, rect, Deed::Nothing, None);
                }

                self.draw(inner, rect, who);
                self.draw_what_takes(takes, who);
            }

            Element::Keeps(keeps, inner) => {
                self.draw(inner, rect, who);

                if let Some(target) = self
                    .targets
                    .iter_mut()
                    .rev()
                    .find(|target| target.who == who)
                {
                    target.keeps = Some(keeps.clone());
                }
            }

            Element::OpensWhenHeld(means, inner) => {
                self.draw(inner, rect, who);

                if let Some(target) = self
                    .targets
                    .iter_mut()
                    .rev()
                    .find(|target| target.who == who)
                {
                    target.opens = Some(means.clone());
                }
            }

            Element::ChosenByItsMenu(means, inner) => {
                let outer = std::mem::replace(&mut self.is_chosen_by_its_menu, true);
                let from = self.targets.len();

                self.draw(inner, rect, who);
                self.is_chosen_by_its_menu = outer;

                if let Some(target) = self.targets.get_mut(from) {
                    target.chosen_by_its_menu = Some(means.clone());
                }
            }

            Element::Raises(leaf, inner) => {
                let outer = self.raises.replace(*leaf);

                let is_text = matches!(inner.bare(), Element::Text(_));
                let behind = self.behind;

                let lights_itself =
                    matches!(inner.bare(), Element::Greeting(_) | Element::Trail(_));

                if self.look.raised == Some(*leaf) && !lights_itself {
                    let around = if is_text {
                        self.around_text(rect)
                    } else {
                        rect
                    };
                    let is_a_value = matches!(inner.bare(), Element::Area(area)
                        if area.ground == crate::element::Ground::Clear && area.menu.is_some());
                    let lit = if is_a_value {
                        mixed(behind, self.on.wear.text, 0.07)
                    } else {
                        mixed(behind, self.on.wear.accent, 0.2)
                    };
                    let radius = self.on.of(RADIUS);

                    self.on.fill(around, lit, radius);
                    self.behind = lit;
                }

                if is_text {
                    self.draw_what_text_raises(leaf, rect, who);
                }

                self.next_area_raises = matches!(inner.bare(), Element::Area(_));
                self.draw(inner, rect, who);
                self.next_area_raises = false;
                self.behind = behind;
                self.raises = outer;
            }

            Element::Editor(editor) => self.draw_editor(editor, rect),
            Element::Grid(grid) => self.draw_grid(grid, rect),
            Element::Plane(plane) => self.draw_a_plane(plane, rect),
            Element::Quick(quick) => self.draw_quick(quick, rect, who),
            Element::Dock(dock) => self.draw_a_dock(dock, rect),
            Element::Model(model) => self.draw_a_model(model, rect),
            Element::Previews(previews) => self.draw_the_previews(previews, rect),
            Element::Greeting(greeting) => self.draw_a_greeting(greeting, rect, who),

            Element::Lettered(lettered, inner) => {
                self.target(
                    named(("letters", &lettered.key)),
                    (lettered.caret)(rect),
                    Deed::Letters {
                        field: lettered.field.clone(),
                        typed: Rc::clone(&lettered.typed),
                        written: lettered.written.clone(),
                        entered: lettered.entered.clone(),
                    },
                    None,
                );
                self.draw(inner, rect, who);
            }

            Element::Dropping(inner, below) => {
                self.draw_a_field_that_drops(inner, below, rect, who)
            }

            Element::Afloat(below, afloat) => {
                let easels = self.easels.len();

                self.draw(below, rect, who);

                let island = match self.easels.get(easels) {
                    Some((_, easel)) => Some(easel.view),
                    None => matches!(
                        below.bare(),
                        Element::Editor(_)
                            | Element::Grid(_)
                            | Element::Plane(_)
                            | Element::Stroked(..)
                    )
                    .then_some(rect),
                };

                for (place, one) in afloat.iter().enumerate() {
                    let who = named((who, "afloat", place));

                    self.draw_what_is_afloat(one, rect, island, who);
                }
            }

            Element::Progress(share) => {
                let tall = self.on.of(PROGRESS).min(rect.height);
                let track = rect.centered(rect.width, tall);

                let full = Rect {
                    width: (track.width * share.clamp(0.0, 1.0)).max(tall),
                    ..track
                };
                let (off, accent) = (self.on.wear.off, self.on.wear.accent);

                self.on.rail(track, off);

                if *share > 0.0 {
                    self.on.fill(full, accent, tall / 2.0);
                }
            }

            Element::Parting => {
                let thin = self.on.thin();
                let line = self.on.wear.line;

                self.on.fill(rect.centered(rect.width, thin), line, 0.0);
            }

            Element::Zooms(zoomed, inner) => {
                self.draw(inner, rect, who);
                self.zooms
                    .push((rect.shared_with(&self.view), zoomed.clone()));
            }

            Element::Dimmed(inner) => {
                let outer = std::mem::replace(&mut self.is_dimmed, true);

                self.draw(inner, rect, who);
                self.is_dimmed = outer;
            }

            Element::Sought(words, inner) => {
                let outer = self.sought.replace(Rc::clone(words));

                self.draw(inner, rect, who);
                self.sought = outer;
            }

            Element::Gliding(key, inner) => {
                let who = self.alone(named(("gliding", key)));

                self.glides(who, rect);

                let lies_from = std::mem::replace(&mut self.lies_from, rect.y);

                self.draw(inner, rect, who);
                self.lies_from = lies_from;
                self.on.entered();
            }

            Element::Turning(key, from, waits, inner) => {
                let who = self.alone(named(("turning", key)));
                let (across, down) = *from;

                self.on.come(Coming {
                    is_there: *from == (0.0, 0.0),
                    takes_the_place_of_another: *waits <= 0.0,
                    waits: *waits,
                    ..Coming::from(Entrance::Of(who), (self.on.of(across), self.on.of(down)))
                });
                self.draw(inner, rect, who);
                self.on.entered();
            }

            Element::Paged(paged) => self.draw_a_page_of_a_strip(paged, rect, who),
            Element::OneMark(list, inner) => self.draw_with_one_mark(list, inner, rect, who),

            Element::AboutBeside(inner) => {
                let outer = std::mem::replace(&mut self.is_told_beside, true);

                self.draw(inner, rect, who);
                self.is_told_beside = outer;
            }

            Element::Facts(facts) => self.draw_the_facts(facts, rect),
            Element::Floating(_, inner) => self.draw_a_floating_card(inner, rect, who),
            Element::Slab(slab) => self.draw_a_slab(slab, rect, who),
            Element::Toggled(typing, toggles) => self.draw_toggled(typing, toggles, rect),

            Element::Strip(inner) => self.draw_a_strip(inner, rect, who),
            Element::Quiet {
                text,
                means,
                is_small,
            } => self.draw_quiet(text, means.as_ref(), *is_small, rect, who),

            Element::Keyed(key, inner) => {
                let outer = self.keyed.replace(key.clone());

                self.draw(inner, rect, who);
                self.keyed = outer;
            }

            Element::Copies(text, inner) => {
                let outer = self.copies.replace(text.clone());

                self.draw(inner, rect, who);
                self.copies = outer;
            }

            Element::Area(area) => self.draw_an_area(area, rect),

            Element::Bare(inner) => {
                let outer = std::mem::replace(&mut self.is_bare, true);

                self.draw(inner, rect, who);
                self.is_bare = outer;
            }

            Element::Ruled(rail, inner) => self.draw_a_ruled_sheet(*rail, inner, rect, who),

            Element::Brought(brought, inner) => {
                self.draw_what_is_brought(brought, inner, rect, who);
            }

            Element::Segmented(choices, chosen) => {
                self.draw_the_pages(choices, *chosen, rect, who);
            }

            Element::Footed(all) => self.draw_the_footed(all, rect, who),

            Element::Wrapped(most, least, all) => {
                let places = places_of_wrapped((*most, *least), all, rect, self.on.measure);

                for (place, (element, rect)) in all.iter().zip(places).enumerate() {
                    self.draw(element, rect, named((who, place)));
                }
            }

            Element::Folding(all) => self.draw_the_folding(all, rect, who),
            Element::Gathering(all) => self.draw_the_gathering(all, rect, who),

            Element::LookedAt(said, inner) => {
                let place = self.targets.len();

                self.draw(inner, rect, who);

                let who = self.targets.get(place).map_or(who, |target| target.who);

                self.cards.push((who, rect, Some(said.clone())));
            }

            Element::Flowing(gap, all) => {
                let places = places_of_flowing(*gap, all, rect, self.on.measure);

                for (place, (element, rect)) in all.iter().zip(places).enumerate() {
                    self.draw(element, rect, named((who, place)));
                }
            }

            Element::Tick(tick) => self.draw_a_tick(tick, rect, who),
            Element::Ended(end, inner) => self.draw_a_field_with_an_end(end, inner, rect, who),
            Element::Tiles(choices, chosen) => self.draw_the_tiles(choices, *chosen, rect, who),
            Element::DropDown(drop) => self.draw_a_named_drop_down(drop, rect, who),
            Element::Off(inner) => self.draw_what_is_off(inner, rect, who),
            Element::Keyword(word) => self.draw_a_keyword(word, rect, who),
            Element::Alone(icon, side) => self.draw_a_sign_alone(*icon, *side, rect),

            Element::Unfolds(is_unfolded, means) => {
                self.draw_what_unfolds(*is_unfolded, means, rect, who);
            }

            Element::Branch(branch, row) => self.draw_a_branch(branch, row, rect, who),
            Element::Month(calendar) => self.draw_a_month(calendar, rect, who),
            Element::Pad(pad) => self.draw_a_pad(pad, rect, who),
            Element::Spread => {}
        }

        if is_grouped {
            self.close_group();
        }
    }

    fn draw_what_is_brought(
        &mut self,
        brought: &Brought<M>,
        inner: &Element<M>,
        rect: Rect,
        who: u64,
    ) {
        let first = self.targets.len();

        self.draw(inner, rect, who);

        let Some(target) = self.targets.get_mut(first) else {
            return;
        };

        let target_who = target.who;
        let target_rect = target.rect;

        target.shuffled = Some(brought.carried.clone());
        target.among = Some(Among {
            group: named(THE_PARTS),
            is_upright: false,
            is_in_a_grid: false,
            is_brought: true,
            stands_among: None,
            leaves: Some(rect),
        });
        self.brought.push((brought.told.clone(), target_rect));
        self.call(target_who, || Label::named(brought.told.clone()));
    }

    fn draw_what_takes(&mut self, takes: &Takes<M>, who: u64) {
        let target = self
            .targets
            .iter_mut()
            .rev()
            .find(|target| target.who == who);

        if let Some(target) = target {
            let rect = target.rect;
            let is_a_list = matches!(target.deed, Deed::Picks(_));

            target.takes = Some(takes.clone());

            if self.look.hung == Some(who) {
                let accent = self.on.wear.accent;
                let (radius, thin) = (self.on.of(RADIUS), self.on.of(2.0));

                if !is_a_list {
                    self.on.faded(rect, accent, 0.12, radius);
                }

                self.on.border(rect, accent, radius, thin);
            }
        }
    }

    fn around_text(&self, rect: Rect) -> Rect {
        let beside = self.on.of(BETWEEN) / 2.0;

        Rect {
            x: rect.x - beside,
            width: rect.width + 2.0 * beside,
            ..rect
        }
    }

    fn draw_what_text_raises(&mut self, leaf: &'static str, rect: Rect, who: u64) {
        let around = self.around_text(rect);
        let (over, radius) = (self.on.wear.raised, self.on.of(RADIUS));

        self.light(
            who,
            around,
            (self.behind, over),
            radius,
            self.look.raised != Some(leaf),
        );
        self.target(who, around, Deed::Raise(leaf), None);
        self.ring(who, around);
    }

    fn is_in_the_hand(&self, element: &Element<M>) -> bool {
        match element {
            Element::Shuffled(key, _, inner) => self
                .look
                .shuffled
                .is_some_and(|(held, _)| held == who_is_shuffled(key, inner)),
            Element::Launched(launched) => match &**launched {
                Launched::Placed(placed) => self
                    .look
                    .shuffled
                    .is_some_and(|(held, _)| held == launched::who_is_placed(&placed.key)),
                _ => false,
            },

            _ => false,
        }
    }

    fn is_seen(&self, rect: Rect) -> bool {
        rect.bottom() > self.view.y && rect.y < self.view.bottom()
    }

    fn is_pointed(&self, rect: Rect) -> bool {
        !self.is_in_a_block
            && self
                .look
                .pointed
                .is_some_and(|(x, y)| self.view.holds(x, y) && rect.holds(x, y))
    }

    fn is_marked(&self, who: u64) -> bool {
        self.look.marked.is_some_and(|marked| marked.who == who)
    }

    fn touch_of(&self, who: u64, rect: Rect) -> Touch {
        let is_held = self.look.held == Some(who);

        if is_held && self.is_pointed(rect) {
            Touch::Held
        } else if self.is_pointed(rect) || self.is_marked(who) {
            Touch::Pointed
        } else {
            Touch::Rest
        }
    }

    fn touch_while_slid(&self, who: u64, rect: Rect) -> Touch {
        if self.look.held == Some(who) {
            Touch::Held
        } else {
            self.touch_of(who, rect)
        }
    }

    fn light(
        &mut self,
        who: u64,
        rect: Rect,
        (rest, over): (Rgb, Rgb),
        radius: f32,
        can_be_pressed: bool,
    ) -> Rgb {
        let wear = *self.on.wear;
        let over = seen_over(rest, over, &wear);

        let pushed = self.pushed(over);

        let touch = if can_be_pressed {
            self.touch_of(who, rect)
        } else {
            Touch::Rest
        };

        self.on
            .glow(("lit", who), rect, over, radius, touch != Touch::Rest);
        self.press(who, rect, (rest, over), radius, touch == Touch::Held);
        self.outline_if_marked(who, rect, radius);

        match touch {
            Touch::Rest => rest,
            Touch::Pointed => over,
            Touch::Held => pushed,
        }
    }

    fn outline_if_marked(&mut self, who: u64, rect: Rect, radius: f32) {
        const SEEN_BY: f32 = 0.7;

        let is_outlined = self
            .look
            .marked
            .is_some_and(|marked| marked.is_outlined && marked.who == who);

        if is_outlined && self.picks.is_none() && !self.is_chosen_by_its_menu {
            let edge = mixed(self.behind, self.on.wear.accent_ink, SEEN_BY);
            let thick = self.on.of(1.5).max(1.0);

            self.on.border(rect, edge, radius, thick);
        }
    }

    const fn colour_of(&self, tone: Tone) -> Rgb {
        let wear = self.on.wear;

        match tone {
            Tone::Plain => wear.text,
            Tone::Faint => wear.faint,
            Tone::Accent => wear.accent_ink,
            Tone::Danger => wear.danger,
            Tone::Warning => wear.warning,
            Tone::Success => wear.success,
        }
    }

    fn ink_of(&self, text: &Text) -> Ink {
        Ink::of(self.colour_of(text.tone), self.behind)
            .sized(text.size)
            .bold_if(text.is_bold)
    }

    fn note_the_area(&mut self, who: u64, key: &str, rect: Rect) {
        self.areas.push(Placed {
            who,
            key: key.to_owned(),
            rect,
            region: self.region,
        });
    }

    pub(super) fn tell_at(&mut self, who: u64, place: Rect, words: impl Into<String>) {
        let words = words.into();

        if !words.is_empty() {
            self.hints.push(Hint {
                who,
                place,
                region: self.region,
                words,
            });
        }
    }

    pub(super) fn tells_if_cut(
        &mut self,
        who: u64,
        place: Rect,
        size: Size,
        is_bold: bool,
        words: &str,
    ) {
        if self.on.measure.is_cut(size, is_bold, words, place.width) {
            self.tell_at(who, place, words);
        }
    }

    fn target(&mut self, who: u64, rect: Rect, deed: Deed<M>, menu: Option<Menus<M>>) {
        self.targets.push(Target {
            who,
            rect,
            deed,
            menu,
            wheeled: None,
            told: None,
            takes: None,
            keeps: None,
            opens: None,
            chosen_by_its_menu: None,
            another: None,
            shuffled: None,
            among: None,
            is_a_link: false,
            is_passed_by_keys: false,
            peek: None,
            region: self.region,
            widens: None,
        });
    }

    fn deed_of(&self, means: Option<&M>, menu: Option<&Menus<M>>) -> Deed<M> {
        if let Some((list, at)) = self.picks {
            return Deed::Pick {
                list,
                at,
                grabs: None,
                name: None,
            };
        }

        if let Some(text) = &self.copies {
            return Deed::Copy(text.clone());
        }

        match (self.raises, means, menu) {
            (Some(leaf), ..) => Deed::Raise(leaf),
            (None, Some(means), _) => Deed::Say(means.clone()),
            (None, None, Some(_)) => Deed::OpenTheMenu,
            (None, None, None) => Deed::Nothing,
        }
    }

    fn alone(&mut self, who: u64) -> u64 {
        let mut alone = who;

        while !self.known.insert(alone) {
            alone = named((alone, "again"));
        }

        alone
    }

    fn glides(&mut self, who: u64, rect: Rect) {
        const FALLS_BY: f32 = 6.0;

        self.on.come(Coming {
            is_there_with_what_holds_it: true,
            waits: GIVES_WAY_FOR,
            ..Coming::from(Entrance::Of(who), (0.0, -FALLS_BY)).at((0.0, rect.y - self.lies_from))
        });
    }

    fn cut_while_it_grows(&mut self, card: u64) {
        self.on.come(Coming {
            fades: false,
            is_there: true,
            is_held: true,
            ..Coming::from(Entrance::Of(named((card, "what it holds"))), (0.0, 0.0))
        });
        self.on.moving(Moving::CutWhileItGrows(Glider::Of(card)));
    }

    fn draw_scrolled(&mut self, key: &str, inner: &Element<M>, rect: Rect, who: u64) {
        let left = room_left_for_a_bar(inner);
        let wide = self.on.of(left.unwrap_or(LANE));
        let free_beside = std::mem::take(&mut self.free_beside);
        let free_below = std::mem::take(&mut self.free_below);
        let is_too_tall = tall(inner, rect.width, self.on.measure) + free_below > rect.height;

        let has_no_room = is_too_tall && free_beside <= 0.0 && left.is_none();
        let width = if has_no_room {
            (rect.width - wide).max(1.0)
        } else {
            rect.width
        };
        let lane = if free_beside > 0.0 {
            Rect {
                x: rect.right(),
                width: free_beside,
                ..rect
            }
        } else {
            Rect {
                x: rect.right() - wide,
                width: wide,
                ..rect
            }
        };

        let height = tall(inner, width, self.on.measure) + free_below;
        let most = (height - rect.height).max(0.0).round();
        let scrolled = self
            .look
            .regions
            .get(key)
            .map_or(0.0, |scrolled| scrolled.clamp(0.0, most));

        let whole = Rect {
            y: rect.y - scrolled.round(),
            width,
            height: height.max(rect.height),
            ..rect
        };

        self.regions.push(Region {
            key: key.to_owned(),
            view: rect,
            scrolled,
            most,
            bar: None,
            is_beside_the_page: false,
            is_sideways: false,
            within: self.region,
        });

        let place = self.regions.len() - 1;
        let region = self.region.replace(place);
        let view = std::mem::replace(&mut self.view, rect);
        let card = self.card.take();
        let outer = self.on.clip_within(rect);

        let lies_from = std::mem::replace(&mut self.lies_from, whole.y);

        self.on.come(Coming {
            fades: false,
            is_there: true,
            is_held: true,
            ..Coming::from(Entrance::Of(named(("region", key))), (0.0, 0.0))
                .at((0.0, whole.y - lies_from))
        });
        self.draw(inner, whole, named((who, key)));
        self.on.entered();
        self.lies_from = lies_from;
        self.on.clip_to(outer);
        self.card = card;
        self.regions[place].bar = Bar::drawn(
            BarOf::Region(place),
            rect,
            lane,
            (scrolled, most),
            self.look,
            self.on,
        );
        self.view = view;
        self.region = region;
    }

    fn draw_scrolled_sideways(&mut self, key: &str, inner: &Element<M>, rect: Rect, who: u64) {
        let width = natural_width(inner, rect.width, self.on.measure);
        let has_a_bar = width > rect.width;
        let view = Rect {
            height: if has_a_bar {
                (rect.height - self.on.of(LANE)).max(0.0)
            } else {
                rect.height
            },
            ..rect
        };
        let lane = Rect {
            y: view.bottom(),
            height: self.on.of(LANE),
            ..rect
        };

        self.draw_sideways(key, (width, view, lane), |pen, whole| {
            pen.draw(inner, whole, named((who, key)));
        });
    }

    pub(super) fn draw_sideways(
        &mut self,
        key: &str,
        (width, view, lane): (f32, Rect, Rect),
        draw: impl FnOnce(&mut Self, Rect),
    ) {
        let most = (width - view.width).max(0.0).round();
        let scrolled = self
            .look
            .regions
            .get(key)
            .map_or(0.0, |scrolled| scrolled.clamp(0.0, most));
        let whole = Rect {
            x: view.x - scrolled.round(),
            width: width.max(view.width),
            ..view
        };
        let seen = view.shared_with(&self.view);

        self.regions.push(Region {
            key: key.to_owned(),
            view: seen,
            scrolled,
            most,
            bar: None,
            is_beside_the_page: false,
            is_sideways: true,
            within: self.region,
        });

        let place = self.regions.len() - 1;
        let region = self.region.replace(place);
        let outer_view = std::mem::replace(&mut self.view, seen);
        let with_the_bar = Rect {
            height: lane.bottom() - view.y,
            ..view
        };
        let island = self.on.island_within(with_the_bar);
        let clip = self.on.clip_within(view);

        draw(self, whole);
        self.on.clip_to(clip);

        if outer_view.holds(lane.x, lane.y + lane.height / 2.0) {
            self.regions[place].bar = Bar::drawn_across(
                BarOf::Region(place),
                view,
                lane,
                (scrolled, most),
                self.look,
                self.on,
            );
        }

        self.on.island_to(island);
        self.view = outer_view;
        self.region = region;
    }

    fn draw_many(&mut self, many: &Many<M>, album: Option<&Album>, rect: Rect, who: u64) {
        let between = self.on.of(BETWEEN_ITEMS);
        let below = if many.is_a_table { 0.0 } else { between };
        let (columns, wide) = columns_of(many, rect.width, self.on.measure);
        let tall = tall_of_a_many_row(many.tall, self.on.measure);

        let step = tall + below;
        let first = ((self.view.y - rect.y) / step).floor().max(1.0) as usize - 1;
        let last = ((self.view.bottom() - rect.y) / step).ceil().max(0.0) as usize + 1;
        let laid = album.map(|album| album.laid(rect.width, self.on.measure));

        let table_heads = if many.is_a_table {
            self.last_heads.take()
        } else {
            None
        };
        let table_cells = if many.is_a_table {
            self.table_cells.take()
        } else {
            None
        };

        if self.hearing.is_some() {
            let first_made = (many.count > 0).then(|| (many.made)(0));
            let is_a_tree = matches!(first_made, Some(Element::Branch(..)));

            self.open_group(rect.shared_with(&self.view), || {
                let role = if is_a_tree {
                    Role::Tree
                } else if many.is_a_table {
                    Role::Table
                } else {
                    Role::List
                };
                let mut node = Node::of(who, role);

                if many.is_a_table {
                    let (headers, header_names): (Vec<u64>, Vec<String>) =
                        table_heads.unwrap_or_default().into_iter().unzip();
                    let sample_cols = first_made.as_ref().map_or(0, |element| {
                        let inner = match element.bare() {
                            Element::Branch(_, row) => row.bare(),
                            other => other,
                        };

                        match inner {
                            Element::Line(line) => line.columns.len() + 1,
                            _ => 1,
                        }
                    });

                    let cols = headers.len().max(sample_cols).max(1);
                    let chosen = many
                        .picks
                        .as_ref()
                        .map(|picks| (*picks.chosen).clone())
                        .unwrap_or_default();

                    node.table = Some(TableInfo {
                        rows: many.count,
                        columns: cols,
                        headers,
                        header_names,
                        selected_rows: Vec::new(),
                        sheet: Some(Arc::new(TableSnapshot {
                            rows: many.count,
                            columns: cols,
                            chosen,
                            cells: table_cells,
                        })),
                    });
                } else {
                    node.set_size = Some(many.count);
                }

                node
            });
        }

        if let Some(picks) = &many.picks {
            let listed = Listed {
                made: Rc::clone(&many.made),
                rect,
                count: many.count,
                columns,
                step: (
                    wide + between,
                    laid.as_ref().map_or(step, |laid| laid.usual_step()),
                ),
                size: (wide.floor(), tall),
                album: laid.clone(),
                picks: picks.clone(),
            };
            let top = rect.y.max(self.view.y);
            let whole = Rect {
                y: top,
                height: (self.view.bottom() - top).max(0.0),
                ..self.view
            };

            self.target(who, whole, Deed::Picks(listed), picks.menu.clone());
        }

        let shown = match &laid {
            Some(laid) => {
                let beyond = laid.usual_step();
                let (top, bottom) = (self.view.y - rect.y, self.view.bottom() - rect.y);

                laid.between(top - beyond, bottom + beyond)
            }

            None => first * columns..many.count.min(last * columns),
        };
        let chosen = many.picks.as_ref().map(|picks| &picks.chosen);
        let standing = chosen.and_then(|chosen| {
            let is_led_to =
                self.look.is_led_by_keys && self.look.focused == Some(who) && !shown.is_empty();

            chosen.stands_at().filter(|_| is_led_to)
        });

        if standing.is_none() {
            self.ring(who, rect);
        }

        if many.is_a_table
            && let Some(chosen) = chosen
        {
            let runs = chosen.runs_within(shown.clone());

            self.draw_the_bands(runs, rect, step, (shown.start, shown.end));
        }

        let stretched = self
            .look
            .band
            .filter(|band| band.list == who)
            .and_then(|band| band.shown())
            .map(|band| band.moved(rect.x, rect.y));
        let (accent, rounded) = (self.on.wear.accent, self.on.of(3.0));

        if let Some(band) = stretched {
            self.on.faded(band, accent, 0.03, rounded);
        }

        let outer = self.picks;
        let was_in_a_table = std::mem::replace(&mut self.is_in_a_table, many.is_a_table);

        if let Some((album, laid)) = album.zip(laid.as_ref()) {
            self.draw_the_days(album, laid, rect);
        }

        let cell_at = |place: usize| {
            if let Some(laid) = &laid {
                let lies = laid.rect_of(place).moved(rect.x, rect.y);

                return Rect {
                    x: lies.x.round(),
                    y: lies.y.round(),
                    ..lies
                };
            }

            Rect::new(
                (rect.x + (place % columns) as f32 * (wide + between)).round(),
                (rect.y + (place / columns) as f32 * step).round(),
                wide.floor(),
                tall,
            )
        };

        let held = self.look.shuffled.and_then(|_| {
            shown
                .clone()
                .find(|place| self.is_in_the_hand(&(many.made)(*place)))
        });
        let others = shown.clone().filter(|place| held != Some(*place));

        for place in others.chain(held) {
            let cell = cell_at(place);
            let glides = held != Some(place) && laid.is_none();

            if let Some(name_of) = many.named.as_ref().filter(|_| glides) {
                let key = (who, name_of(place), columns, cell.width.to_bits());
                let far = if many.is_a_table {
                    step
                } else {
                    wide + between
                };

                let item = self.alone(named(("item", key)));

                self.on.come(Coming {
                    is_there: true,
                    fades: false,
                    reach: far,
                    ..Coming::from(Entrance::Of(item), (0.0, 0.0))
                        .at((cell.x - rect.x, cell.y - rect.y))
                });
            }

            self.picks = many.picks.as_ref().map(|_| (who, place)).or(outer);

            let made = (many.made)(place);
            let row = match &many.named {
                Some(name_of) if matches!(made, Element::Branch(..)) => {
                    named((who, "row", name_of(place)))
                }

                _ => named((who, place)),
            };

            if self.hearing.is_some() {
                let prev_row = if many.is_a_table {
                    self.table_row.replace((who, place))
                } else {
                    None
                };

                self.open_an_item(many, (who, place), (&made, cell));
                self.draw(&made, cell, row);
                self.close_group();

                if many.is_a_table {
                    self.table_row = prev_row;
                }
            } else {
                self.draw(&made, cell, row);
            }

            if standing == Some(place) {
                self.draw_standing_ring(cell);
            }

            if many.named.is_some() && glides {
                self.on.entered();
            }
        }

        self.picks = outer;

        if let Some((place, typing)) = &many.naming
            && shown.contains(place)
            && let Some(name) =
                self.name_in(&(many.made)(*place), &typing.text, cell_at(*place), rect)
        {
            self.draw_typing(typing, name);
        }

        self.is_in_a_table = was_in_a_table;

        if let Some(band) = stretched {
            let thin = self.on.thin();

            self.on.border(band, accent, rounded, thin);
        }

        self.draw_what_lands();

        if self.hearing.is_some() {
            self.close_group();
        }
    }

    fn name_in(&self, element: &Element<M>, name: &str, cell: Rect, within: Rect) -> Option<Rect> {
        const FROM_THE_PICTURE: f32 = 6.0;
        const WIDEST_BELOW: f32 = 220.0;
        const WIDEST_BESIDE: f32 = 460.0;

        let measure = self.on.measure;
        let tall = measure.of(CONTROL).max(measure.plain.height);

        match element.bare() {
            Element::Branch(branch, row) => {
                let indent = self.indent_of(branch.depth);

                self.name_in(
                    row,
                    name,
                    Rect {
                        x: cell.x + indent,
                        width: cell.width - indent,
                        ..cell
                    },
                    within,
                )
            }

            Element::Photo(_) => Some(Rect::new(
                cell.x,
                (cell.bottom() - tall).round(),
                cell.width.min(measure.of(WIDEST_BELOW)).round(),
                tall,
            )),

            Element::Cell(drawn) => {
                let wide = (measure.width_of(name) + measure.of(3.0 * ASIDE))
                    .clamp(cell.width, measure.of(WIDEST_BELOW).max(cell.width))
                    .min(within.width);
                let left = cell.x + (cell.width - wide) / 2.0;

                Some(Rect::new(
                    left.clamp(within.x, within.right() - wide).round(),
                    (cell.y + measure.of(BETWEEN + drawn.side)).round(),
                    wide.round(),
                    tall,
                ))
            }

            Element::Line(line) => {
                let name = self.name_of_a_line(line, cell);
                let aside = measure.of(FROM_THE_PICTURE);

                Some(Rect::new(
                    (name.x - aside).round(),
                    (cell.y + (cell.height - tall) / 2.0).round(),
                    (name.width + aside).min(measure.of(WIDEST_BESIDE)).round(),
                    tall,
                ))
            }

            _ => None,
        }
    }

    fn draw_the_crumbs(&mut self, crumbs: &[Crumb<M>], rest: Option<&M>, rect: Rect, who: u64) {
        const APART: f32 = 12.0;
        const PICTURE: f32 = 16.0;
        const AFTER_THE_PICTURE: f32 = 8.0;

        let wear = *self.on.wear;
        let radius = self.on.of(RADIUS);
        let (aside, apart) = (self.on.of(ASIDE_IN_A_SIGN), self.on.of(APART));
        let edge = self.on.of(2.0);
        let room = rect.width - 2.0 * edge;
        let last = crumbs.len().saturating_sub(1);
        let side = self.on.of(PICTURE).round();
        let pictured = side + self.on.of(AFTER_THE_PICTURE);
        let before_the_text = |crumb: &Crumb<M>| crumb.picture.as_ref().map_or(0.0, |_| pictured);

        let wides: Vec<f32> = crumbs
            .iter()
            .enumerate()
            .map(|(place, crumb)| {
                let is_bold = place == last;
                let written = self
                    .on
                    .measure
                    .width_as(Size::default(), is_bold, &crumb.text);

                written.ceil() + 2.0 * aside + before_the_text(crumb)
            })
            .collect();
        let mut first = last;
        let mut wide = wides.last().copied().unwrap_or_default();

        while first > 0 && wide + wides[first - 1] + apart <= room - apart {
            first -= 1;
            wide += wides[first] + apart;
        }

        self.on.fill(rect, wear.raised, radius);

        if let Some(rest) = rest {
            self.call(who, || {
                Label::named(crumbs.last().map_or("", |crumb| crumb.text.as_str()))
            });
            self.target(who, rect, Deed::Say(rest.clone()), None);
        }

        let mut left = rect.x + edge;

        for (place, crumb) in crumbs.iter().enumerate().skip(first) {
            if place > 0 {
                let between = Rect {
                    x: left,
                    width: apart,
                    ..rect
                };

                self.on
                    .icon_within(between, 8.0, Icon::Right, wear.dim, wear.raised);
                left += apart;
            }

            let who = named((who, "crumb", place));
            let around = Rect::new(
                left,
                rect.y + edge,
                wides[place].min(rect.right() - edge - left).max(0.0),
                rect.height - 2.0 * edge,
            );
            let before = before_the_text(crumb);

            let text = Rect {
                x: around.x + aside + before,
                width: (around.width - 2.0 * aside - before).max(0.0),
                ..around
            };
            let ink = if place == last { wear.text } else { wear.faint };

            let behind = self.light(
                who,
                around,
                (wear.raised, wear.lifted),
                radius - edge / 2.0,
                true,
            );

            if let Some(picture) = &crumb.picture {
                let at = Rect {
                    x: around.x + aside,
                    width: side,
                    ..around
                };

                self.on.picture_amid(at, side, picture);
            }

            self.on.left(
                text,
                &crumb.text,
                Ink::of(ink, behind).bold_if(place == last),
            );
            self.call(who, || Label::named(crumb.text.clone()));
            self.target(
                who,
                around,
                Deed::Say(crumb.means.clone()),
                crumb.menu.clone(),
            );
            self.ring(who, around);
            left = around.right();
        }
    }

    fn draw_cell(&mut self, cell: &Cell<M>, rect: Rect, who: u64) {
        let wear = *self.on.wear;
        let radius = self.on.of(RADIUS + 3.0);
        let from_the_top = self.on.of(BETWEEN) + self.on.of(cell.side);
        let name = Rect {
            y: rect.y + from_the_top,
            height: (rect.height - from_the_top).max(0.0),
            ..rect
        };
        let deed = self
            .deed_of(cell.means.as_ref(), cell.menu.as_ref())
            .named_at(name);

        if self.is_seen(rect) {
            let can_be_pressed = !matches!(deed, Deed::Nothing);
            let chosen = mixed(self.behind, wear.accent, 0.18);

            let rest = if cell.is_chosen { chosen } else { self.behind };

            if cell.is_chosen {
                self.on.fill(rect, chosen, radius);
            }

            let behind = self.light(who, rect, (rest, rest), radius, can_be_pressed);

            if cell.is_chosen {
                let (edge, thin) = (mixed(chosen, wear.accent, 0.45), self.on.thin());

                self.on.border(rect, edge, radius, thin);
            }

            let (side, above) = (self.on.of(cell.side), self.on.of(BETWEEN));

            let picture = Rect::new(rect.x, rect.y + above, rect.width, side);
            let strength = self.strength(cell.is_chosen);

            if let Some(drawn) = &cell.picture {
                self.draw_faded(picture, side, drawn, strength);
            } else {
                let ink = mixed(behind, wear.accent_ink, strength);

                self.on
                    .icon_within(picture, cell.side * 0.7, cell.icon, ink, behind);
            }

            let height = line_height(Size::Small, self.on.measure);
            let aside = self.on.of(BEFORE_THE_TEXT);
            let ink = Ink::of(mixed(behind, self.colour_of(cell.tone), strength), behind).small();
            let (first, second) = in_two_lines(
                &cell.name,
                (rect.width - 2.0 * aside).max(1.0),
                self.on.measure,
            );

            for (place, line) in [first, second].into_iter().enumerate() {
                let row = Rect::new(
                    rect.x + aside,
                    picture.bottom() + self.on.of(BEFORE_THE_TEXT) + height * place as f32,
                    rect.width - 2.0 * aside,
                    height,
                );

                self.on.middle(row, line, ink);
            }

            self.ring(who, rect);
        }

        self.call(who, || {
            Label::named(cell.name.clone()).chosen(cell.is_chosen)
        });
        self.target(who, rect, deed, cell.menu.clone());

        if !cell.name.is_empty()
            && self.on.measure.width_in(Size::Small, &cell.name) > rect.width
            && let Some(target) = self.targets.last_mut()
            && target.told.is_none()
        {
            target.told = Some(cell.name.clone());
        }
    }

    fn ring(&mut self, who: u64, rect: Rect) {
        if self.look.is_led_by_keys && self.look.focused == Some(who) {
            let radius = self.on.of(RADIUS);

            self.on.ring(Glider::Ring, rect, radius);
        }
    }

    fn draw_prose(&mut self, text: &Text, height: f32, rect: Rect) {
        let ink = self.ink_of(text);

        for (place, line) in lines_of_prose(text, rect.width, self.on.measure)
            .iter()
            .enumerate()
        {
            let row = Rect {
                y: rect.y + height * place as f32,
                height,
                ..rect
            };

            if self.is_seen(row) {
                self.on.left(row, line, ink);
            }
        }
    }

    fn draw_centred_prose(&mut self, text: &Text, rect: Rect) {
        let ink = self.ink_of(text);
        let height = line_height(text.size, self.on.measure);
        let lines = lines_of_prose(text, rect.width, self.on.measure);

        for (place, line) in lines.iter().enumerate() {
            let row = Rect {
                y: rect.y + height * place as f32,
                height,
                ..rect
            };

            if self.is_seen(row) {
                self.on.middle(row, line, ink);
            }
        }
    }

    fn draw_sign(&mut self, sign: &Sign<M>, rect: Rect, who: u64) {
        let ink = self.colour_of(sign.tone);
        let radius = self.on.of(RADIUS);
        let deed = if sign.means.is_none() && sign.menu.is_none() {
            Deed::Nothing
        } else {
            self.deed_of(sign.means.as_ref(), sign.menu.as_ref())
        };
        let can_be_pressed = !matches!(deed, Deed::Nothing);
        let over = self.on.wear.raised;

        let behind = self.light(who, rect, (self.behind, over), radius, can_be_pressed);

        let (aside, side) = (self.on.of(ASIDE_IN_A_SIGN), self.on.of(side_of(sign)));

        let icon = Rect {
            x: rect.x + aside,
            width: side,
            ..rect
        };
        let left = icon.right() + self.on.of(BEFORE_THE_TEXT);

        if let Some(drawn) = &sign.picture {
            self.on.picture_amid(icon, side, drawn);
        } else {
            self.on.icon_within(icon, ICON, sign.icon, ink, behind);
        }

        if !sign.text.is_empty() {
            let text = Rect {
                x: left,
                width: (rect.right() - aside - left).max(0.0),
                ..rect
            };

            self.on.left(text, &sign.text, Ink::of(ink, behind));
        }

        self.call(who, || Label::named(sign.text.clone()));
        self.targets.push(Target {
            who,
            rect,
            deed,
            menu: sign.menu.clone(),
            wheeled: sign.wheeled.clone(),
            told: None,
            takes: None,
            keeps: None,
            opens: None,
            chosen_by_its_menu: None,
            another: None,
            shuffled: None,
            among: None,
            is_a_link: false,
            is_passed_by_keys: false,
            peek: None,
            region: self.region,
            widens: None,
        });
        self.ring(who, rect);
    }

    fn pushed(&self, over: Rgb) -> Rgb {
        const TOWARDS_THE_MARK: f32 = 0.12;

        if self.has_one_mark() {
            mixed(over, self.on.wear.accent, TOWARDS_THE_MARK)
        } else {
            pressed(over, self.on.wear)
        }
    }

    fn press(
        &mut self,
        who: u64,
        rect: Rect,
        (rest, over): (Rgb, Rgb),
        radius: f32,
        is_held: bool,
    ) {
        let tint = self.on.tint_held(rest, self.pushed(over));

        self.on.moving(Moving::Glow {
            who: named(("pressed", who)),
            rect,
            tint,
            radius,
            is_on: is_held,
        });
    }

    fn draw_a_sign_that_answers(
        &mut self,
        who: u64,
        within: Rect,
        (icon, side): (Icon, f32),
        (ink, behind): (Rgb, Rgb),
        is_held: bool,
    ) {
        if icon == Icon::Copy {
            self.ticks.push(who);
        }

        let is_copied = self.look.copied == Some(who);

        draw_a_sign_that_answers(
            self.on,
            (who, within),
            (icon, side),
            (ink, behind),
            (is_held, is_copied),
        );
    }

    fn draw_button(&mut self, button: &Button<M>, rect: Rect, who: u64) {
        let wear = *self.on.wear;
        let radius = self.on.of(RADIUS);
        let deed = self.deed_of(button.means.as_ref(), None);
        let can_be_pressed = !matches!(deed, Deed::Nothing);

        if button.is_main && can_be_pressed {
            self.main = Some(who);
        }

        let is_held = can_be_pressed && self.touch_of(who, rect) == Touch::Held;

        let is_an_icon = button.text.is_empty();
        let is_opened = self.lies_on_what_is_opened();
        let is_on_what_is_raised = self.behind == wear.raised || is_opened;
        let stands_out = is_on_what_is_raised
            || self.behind == ground_of_a_card(&wear)
            || matches!(self.lies_on, LiesOn::Band);

        let (rest, over, ink) = match (button.is_main, is_an_icon) {
            (true, _) if !can_be_pressed => {
                let gone = mixed(wear.accent, self.behind, OFF);

                (gone, gone, wear.on_accent)
            }

            (true, _) => (
                wear.accent,
                mixed(wear.accent, wear.on_accent, OVER_THE_MAIN_ONE),
                wear.on_accent,
            ),
            (false, true) if is_on_what_is_raised => (self.behind, wear.lifted, wear.text),
            (false, true) => (self.behind, wear.raised, wear.text),

            (false, false) if is_opened => {
                let lifted = areas::ground_of_a_button_on_what_is_opened(&wear);

                (lifted, mixed(lifted, wear.text, 0.07), wear.text)
            }

            (false, false) if matches!(self.lies_on, LiesOn::WarningBand) => {
                let tinted = mixed(self.behind, wear.warning, 0.2);

                (tinted, mixed(tinted, wear.text, 0.07), wear.text)
            }

            (false, false) if stands_out => {
                (wear.lifted, mixed(wear.lifted, wear.text, 0.07), wear.text)
            }

            (false, false) => (wear.raised, wear.lifted, wear.text),
        };

        let ink = if can_be_pressed || button.is_main {
            ink
        } else {
            wear.off
        };

        if rest != self.behind {
            self.on.fill(rect, rest, radius);
        }

        let behind = self.light(who, rect, (rest, over), radius, can_be_pressed);

        if is_an_icon {
            if let Some(icon) = button.icon {
                self.draw_a_sign_that_answers(who, rect, (icon, ICON), (ink, behind), is_held);
            }
        } else {
            let gap = self.on.of(ASIDE_IN_A_SIGN);
            let side = self.on.of(ICON);
            let words = self.on.measure.width_of(&button.text).ceil();

            let before = button.icon.map_or(0.0, |_| side + gap);
            let keys = self.keyed.as_deref().map_or(0.0, |key| {
                gap + self.on.measure.width_in(Size::Small, key).ceil()
            });

            let whole = rect.centered((before + words + keys).min(rect.width), rect.height);
            let whole = Rect {
                x: whole.x.round(),
                ..whole
            };
            let text = Rect {
                x: whole.x + before,
                width: whole.width - before,
                ..whole
            };

            if let Some(icon) = button.icon {
                let at = Rect {
                    width: side,
                    ..whole
                };

                self.draw_a_sign_that_answers(who, at, (icon, ICON), (ink, behind), is_held);
            }

            match self.keyed.clone() {
                Some(key) => {
                    let faded = mixed(ink, behind, 0.25);
                    let key_ink = if vde_theme::contrast(faded, behind) >= 4.6 {
                        faded
                    } else {
                        ink
                    };

                    self.on.left(text, &button.text, Ink::of(ink, behind));
                    self.on.right(text, &key, Ink::of(key_ink, behind).small());
                }

                None if button.icon.is_some() => {
                    self.on.left(text, &button.text, Ink::of(ink, behind));
                }

                None => self.on.middle(rect, &button.text, Ink::of(ink, behind)),
            }
        }

        self.ring(who, rect);

        if can_be_pressed {
            self.call(who, || Label::named(button.text.clone()));
            self.target(who, rect, deed, None);

            if !button.text.is_empty()
                && self.on.measure.width_of(&button.text) > rect.width
                && let Some(target) = self.targets.last_mut()
                && target.told.is_none()
            {
                target.told = Some(button.text.clone());
            }
        } else if !button.text.is_empty() {
            self.note(rect, || {
                let mut node = Node::of(who, Role::Button).named(button.text.as_str());

                node.states = node
                    .states
                    .without(vde_aloud::State::Enabled)
                    .without(vde_aloud::State::Sensitive);
                node
            });
            self.tells_if_cut(named((who, "hint")), rect, Size::Plain, false, &button.text);
        }
    }

    fn draw_an_entry(&mut self, entry: &Entry<M>, rect: Rect, who: u64) {
        if self.is_seen(rect) {
            let is_chosen =
                self.is_pointed(rect) || self.look.is_led_by_keys && self.look.focused == Some(who);

            entry.draw_in_a_menu(who, rect, is_chosen, self.on);
        }

        self.call(who, || {
            Label::of(Role::MenuItem, entry.text.clone()).about(entry.about.clone())
        });
        self.target(who, rect, Deed::Say(entry.means.clone()), None);
    }

    fn draw_item(&mut self, item: &Item<M>, rect: Rect, who: u64) {
        const CHEVRON: f32 = 12.0;

        let deed = self.deed_of(item.means.as_ref(), item.menu.as_ref());

        let mut is_cut = false;

        if self.is_seen(rect) {
            let wear = *self.on.wear;
            let radius = self.on.of(RADIUS);
            let can_be_pressed = !matches!(deed, Deed::Nothing);

            let chosen = mixed(self.behind, wear.accent, 0.18);
            let (rest, over) = if item.is_chosen {
                (chosen, chosen)
            } else {
                (self.behind, wear.raised)
            };

            if item.is_chosen {
                self.on.fill(rect, chosen, radius);
            }

            let behind = self.light(who, rect, (rest, over), radius, can_be_pressed);

            let aside = self.on.of(ASIDE);
            let mut left = rect.x + aside;

            if let Some(picture) = &item.picture {
                let side = self.on.of(PICTURE);

                self.on.picture_amid(
                    Rect {
                        x: left,
                        width: side,
                        ..rect
                    },
                    side,
                    picture,
                );
                left += side + aside * 0.7;
            } else if let Some(icon) = item.icon {
                let side = self.on.of(ICON);
                let ink = if can_be_pressed {
                    wear.accent_ink
                } else {
                    wear.faint
                };

                self.on.icon_within(
                    Rect {
                        x: left,
                        width: side,
                        ..rect
                    },
                    ICON,
                    icon,
                    ink,
                    behind,
                );
                left += side + aside;
            }

            let mut right = rect.right() - aside;

            if matches!(deed, Deed::OpenTheMenu) {
                let side = self.on.of(CHEVRON);

                right -= side;
                self.on.icon_within(
                    Rect {
                        x: right,
                        width: side,
                        ..rect
                    },
                    CHEVRON,
                    Icon::Down,
                    wear.faint,
                    behind,
                );
                right -= aside * 0.7;
            }

            let about_colour = if item.is_chosen {
                wear.text
            } else {
                wear.faint
            };

            if !item.about.is_empty() && self.is_told_beside {
                let after = self.on.measure.width_of(&item.text).ceil() + aside;
                let told = Rect {
                    x: left + after,
                    width: (right - left - after).max(0.0),
                    ..rect
                };

                self.on
                    .left(told, &item.about, Ink::of(about_colour, behind).small());
            } else if !item.about.is_empty() {
                let told = Rect {
                    x: left,
                    width: ((right - left) * 0.6).max(0.0),
                    ..rect
                }
                .moved((right - left) * 0.4, 0.0);

                right -= self
                    .on
                    .right(told, &item.about, Ink::of(about_colour, behind).small())
                    + aside;
            }

            let text_room = (right - left).max(0.0);

            self.on.left(
                Rect {
                    x: left,
                    width: text_room,
                    ..rect
                },
                &item.text,
                Ink::of(self.colour_of(item.tone), behind),
            );
            is_cut = !item.text.is_empty() && self.on.measure.width_of(&item.text) > text_room;
            self.ring(who, rect.inset(self.on.of(3.0)));
        }

        self.call(who, || {
            Label::named(item.text.clone())
                .about(item.about.clone())
                .chosen(item.is_chosen)
        });
        self.target(who, rect, deed, item.menu.clone());

        if is_cut
            && let Some(target) = self.targets.last_mut()
            && target.told.is_none()
        {
            target.told = Some(item.text.clone());
        }
    }

    fn draw_setting(
        &mut self,
        (name, about): (&str, &str),
        control: &Setting<M>,
        before: Option<&Before<M>>,
        rect: Rect,
        who: u64,
    ) {
        let SettingWords {
            is_below,
            name: name_lines,
            about: lines,
        } = SettingWords::of(
            (name, about),
            control,
            before.is_some(),
            rect.width,
            self.on.measure,
        );
        let (told, at, ends) = if is_below {
            let (wide, tall) = size_below(control, rect.width, self.on.measure);
            let top = rect.bottom() - tall - self.on.of(BEFORE_THE_TEXT);
            let told = Rect {
                height: top - rect.y,
                ..rect
            };

            let before = if is_told_as_a_word(control) {
                self.on.of(ASIDE)
            } else {
                0.0
            };

            let at = Rect::new(
                rect.x - before,
                top.round(),
                wide.min(rect.width + 2.0 * before),
                tall,
            );

            (told, at, rect.right())
        } else {
            let at = self.room_of_the_control((who, control), (name, before.is_some()), rect);

            (rect, at, at.x)
        };

        let before_at = before.map(|sign| {
            let side = self.on.of(UNDO);
            let before = if is_below {
                0.0
            } else {
                self.on.of(BEFORE_THE_TEXT)
            };

            let pressed = Rect {
                x: ends - side - before,
                width: side,
                ..told
            }
            .centered(side, side);

            (sign, pressed)
        });

        self.draw_told(
            (name, &name_lines, about, &lines),
            told,
            before_at.map_or(ends, |(_, pressed)| pressed.x),
        );
        self.draw_the_control((name, control, is_below), at, rect, who);
        self.call_the_control((name, about), control, rect, who);

        if let Some((sign, pressed)) = before_at {
            let who = named((who, "before"));

            draw_a_touched_sign_before(
                (&who.to_string(), sign.icon),
                pressed,
                self.behind,
                self.touch_of(who, pressed),
                self.on,
            );
            self.call(who, || Label::named(sign.told.as_str()).about(name));
            self.target(who, pressed, Deed::Say(sign.means.clone()), None);
            self.told(&sign.told);
        }
    }

    fn room_of_the_control(
        &self,
        (who, control): (u64, &Setting<M>),
        (name, has_a_sign_before): (&str, bool),
        rect: Rect,
    ) -> Rect {
        let measure = self.on.measure;
        let (mut wanted, tall) = match control {
            Setting::Offers(offers) if !name.is_empty() => size_of_a_word(offers, measure),
            _ => size_of(control, measure),
        };

        if matches!(control, Setting::Chords { .. }) && self.look.striking == Some(who) {
            wanted = wanted.max(wide_while_waiting(measure));
        }

        let is_a_word = is_told_as_a_word(control);
        let beyond = if is_a_word && !name.is_empty() {
            self.on.of(ASIDE)
        } else {
            0.0
        };

        let room = match control {
            Setting::Slider { .. } => wide_of_a_slider(rect.width, measure),

            Setting::Said(_) | Setting::Typed(_) if !name.is_empty() => {
                let taken = self.on.measure.width_of(name).ceil() + self.on.of(ASIDE);

                (rect.width - taken).max(0.0)
            }

            Setting::Drops { .. } | Setting::Choice { .. } | Setting::Offers(_)
                if !name.is_empty() =>
            {
                let before = if has_a_sign_before {
                    self.on.of(UNDO + BEFORE_THE_TEXT)
                } else {
                    0.0
                };
                let taken = self.on.measure.width_of(name).ceil() + before;

                (rect.width - taken).max(self.on.of(NARROWEST_DROP).min(rect.width))
            }

            _ => rect.width,
        };

        let is_filled = name.is_empty()
            && matches!(control, Setting::Drops { drops, .. } if !matches!(drops, Drops::Word(_)));
        let wide = if is_filled { room } else { wanted.min(room) };
        let tall = if is_filled && self.lies_in_a_card() {
            rect.height
        } else {
            tall
        };

        Rect::new(
            (rect.right() + beyond - wide).round(),
            (rect.y + (rect.height - tall) / 2.0).round(),
            wide,
            tall,
        )
    }

    fn draw_the_control(
        &mut self,
        (name, control, is_below): (&str, &Setting<M>, bool),
        at: Rect,
        rect: Rect,
        who: u64,
    ) {
        let wear = *self.on.wear;
        let style = Style {
            ground: self.behind,
            inset: if self.lies_in_a_card() {
                wear.ground
            } else {
                wear.lifted
            },
            ..Style::of(&wear, self.on.measure)
        };
        let key = who.to_string();

        let (reached, deed) = match control {
            Setting::Switch { is_on, turned } => {
                self.draw_the_switch(who, *is_on, at, rect);
                (rect, Deed::Say(turned.clone()))
            }

            Setting::Turning { is_on, turned } => {
                let switch = Rect {
                    x: at.right() - self.on.of(SWITCH.0),
                    width: self.on.of(SWITCH.0),
                    ..at
                };

                self.draw_the_switch(who, *is_on, switch, rect);
                self.draw_what_works_before(switch);
                (rect, Deed::Say(turned.clone()))
            }

            Setting::Choice { options, chosen } => {
                self.draw_what_drops((Lead::Nothing, chosen_of(options, *chosen)), true, at, who);
                (at, Deed::Offer(offers_of_a_choice(options, *chosen)))
            }

            Setting::Slider { number, slid, .. } => {
                let style = Style {
                    is_slid: self.look.held == Some(who),
                    ..style
                };
                let shown = self
                    .look
                    .slid
                    .filter(|(held, _)| *held == who)
                    .map_or(*number, |(_, value)| number.at(value));

                draw_a_touched_slider(
                    (&key, &shown),
                    at,
                    false,
                    &style,
                    (self.on.wear.accent, self.touch_while_slid(who, at)),
                    self.on,
                );

                let deed = Deed::Slide {
                    number: *number,
                    track: track_of(at, number, self.on.measure),
                    slid: slid.clone(),
                };

                (at, deed)
            }

            Setting::Icons { options, chosen } => (at, self.draw_icons(who, options, *chosen, at)),

            Setting::Colours {
                options,
                chosen,
                more,
            } => {
                self.draw_colours(options, *chosen, more, at, who);
                return;
            }

            Setting::Stepped(stepper) => {
                self.draw_the_stepper(stepper, at, who);
                return;
            }

            Setting::Drops { text, drops } => {
                let (lead, drops) = match drops {
                    Drops::Led(pen, drops) => (Lead::Drawn(pen), &**drops),
                    Drops::Dotted(dot, _) => (Lead::Dot(*dot), drops),
                    Drops::Menu(_) | Drops::Leaf(_) | Drops::Word(_) => (Lead::Nothing, drops),
                };
                let is_a_word = matches!(drops, Drops::Word(_));
                let at = if is_a_word {
                    let around = self.on.of(ASIDE);

                    Rect {
                        x: at.x - around,
                        width: at.width + 2.0 * around,
                        ..at
                    }
                } else {
                    at
                };

                self.draw_what_drops((lead, text), is_a_word || !name.is_empty(), at, who);

                if let Drops::Menu(menu) | Drops::Dotted(_, menu) | Drops::Word(menu) = drops {
                    self.target(who, at, Deed::OpenTheMenu, Some(menu.clone()));
                }

                match drops {
                    Drops::Menu(_) | Drops::Dotted(..) | Drops::Led(..) | Drops::Word(_) => {
                        (Rect::default(), Deed::Nothing)
                    }

                    Drops::Leaf(leaf) => (at, Deed::Raise(leaf)),
                }
            }

            Setting::Press { text, means } => {
                self.draw_button(
                    &Button {
                        text: text.clone(),
                        icon: None,
                        is_main: false,
                        means: means.clone(),
                    },
                    at,
                    who,
                );
                (Rect::default(), Deed::Nothing)
            }

            Setting::Typed(typing) => {
                self.draw_typing(typing, at);
                (Rect::default(), Deed::Nothing)
            }

            Setting::Chords { chords, struck } => {
                let chords: Vec<String> = chords.iter().map(ToString::to_string).collect();
                let is_waiting = self.look.striking == Some(who);
                let at = if is_waiting {
                    at
                } else {
                    at.moved(self.on.of(AROUND_THE_KEYS), 0.0)
                };
                let radius = self.on.of(RADIUS);

                let behind = self.light(who, at, (self.behind, self.behind), radius, !is_waiting);
                let style = Style {
                    inset: behind,
                    ..style
                };

                let cut_before = self.on.cut.len();

                draw_bound(
                    &chords,
                    is_waiting,
                    at,
                    self.is_pointed(at),
                    &style,
                    self.on,
                );

                let cut: Vec<_> = self.on.cut.drain(cut_before..).collect();

                for (place, (rect, words)) in cut.into_iter().enumerate() {
                    self.tell_at(named((who, "bound", place)), rect, words);
                }
                (at, Deed::Strike(struck.clone()))
            }

            Setting::Told(text) => {
                let ink = Ink::of(wear.faint, self.behind).small();

                if is_below {
                    self.on.left(at, text, ink);
                } else {
                    self.on.right(at, text, ink);
                }

                let name_cut =
                    !name.is_empty() && self.on.measure.width_of(name) > rect.width - at.width;
                let text_cut =
                    !text.is_empty() && self.on.measure.width_in(Size::Small, text) > at.width;

                if name_cut || text_cut {
                    let hint = if name.is_empty() {
                        text.clone()
                    } else if text.is_empty() {
                        name.to_owned()
                    } else {
                        format!("{name}: {text}")
                    };

                    self.tell_at(named((who, "told-hint")), rect, hint);
                }

                (Rect::default(), Deed::Nothing)
            }

            Setting::Said(said) => {
                self.draw_what_is_said(said, at, who);

                let name_cut =
                    !name.is_empty() && self.on.measure.width_of(name) > rect.width - at.width;
                let said_cut =
                    !said.text.is_empty() && self.on.measure.width_of(&said.text) > at.width;

                if name_cut || said_cut {
                    let hint = if name.is_empty() {
                        said.text.clone()
                    } else if said.text.is_empty() {
                        name.to_owned()
                    } else {
                        format!("{name}: {}", said.text)
                    };

                    self.tell_at(named((who, "said-hint")), rect, hint);
                }

                return;
            }

            Setting::Several { options } => {
                self.draw_several(options, at, who);
                return;
            }

            Setting::Offers(offers) if !name.is_empty() => {
                let pen = pen_of_what_is_chosen(offers);
                let lead = pen.as_ref().map_or(Lead::Nothing, Lead::Drawn);

                self.draw_what_drops((lead, offers.text()), true, at, who);
                (at, Deed::Offer(offers.clone()))
            }

            Setting::Offers(offers) => {
                self.draw_the_drop_down(offers, at, who);
                (at, Deed::Offer(offers.clone()))
            }

            Setting::Folds { is_open, turned } => {
                let icon = if *is_open { Icon::Down } else { Icon::Right };
                let ink = if self.touch_of(who, rect) == Touch::Rest {
                    wear.faint
                } else {
                    wear.text
                };
                let around = at.centered(self.on.of(UNDO), self.on.of(UNDO));

                self.light_within(who, around, rect);
                self.on.icon_within(at, ICON, icon, ink, self.behind);
                (rect, Deed::Say(turned.clone()))
            }
        };

        self.ring(who, at);

        if reached.width > 0.0 {
            self.target(who, reached, deed, None);

            if let Some(target) = self.targets.last_mut()
                && target.told.is_none()
                && let Setting::Chords { chords, .. } = control
                && !chords.is_empty()
            {
                let shown: Vec<String> = chords.iter().map(ToString::to_string).collect();
                let joined = shown.join(", ");

                if self.on.measure.width_of(&joined) > at.width {
                    target.told = Some(joined);
                }
            }
        }

        if let Setting::Slider { of, number, slid } = control {
            self.draw_the_value_of_a_slider((of, name), number, slid, at);
        }
    }

    fn touch_of_a_part(&self, who: u64, part: Rect) -> Touch {
        match (self.is_pointed(part), self.look.held == Some(who)) {
            (true, true) => Touch::Held,
            (true, false) => Touch::Pointed,
            (false, _) => Touch::Rest,
        }
    }

    fn light_a_part(
        &mut self,
        (who, place): (u64, usize),
        part: Rect,
        (rest, over): (Rgb, Rgb),
        radius: f32,
        touch: Touch,
    ) -> Rgb {
        let wear = *self.on.wear;
        let over = seen_over(rest, over, &wear);

        let pushed = pressed(over, &wear);

        self.on.glow(
            ("lit part", who, place),
            part,
            over,
            radius,
            touch != Touch::Rest,
        );

        let tint = self.on.tint_held(rest, pushed);

        self.on.moving(Moving::Glow {
            who: named(("pressed part", who, place)),
            rect: part,
            tint,
            radius,
            is_on: touch == Touch::Held,
        });

        match touch {
            Touch::Rest => rest,
            Touch::Pointed => over,
            Touch::Held => pushed,
        }
    }

    fn light_within(&mut self, who: u64, shown: Rect, reached: Rect) {
        const POINTED: f32 = 0.08;

        let touch = self.touch_of(who, reached);
        let over = mixed(self.behind, self.on.wear.text, POINTED);
        let radius = self.on.of(RADIUS);

        self.light_a_part((who, 0), shown, (self.behind, over), radius, touch);
    }

    fn draw_the_switch(&mut self, who: u64, is_on: bool, at: Rect, reached: Rect) {
        let touch = self.touch_of(who, reached);

        draw_a_switch_on(self.behind, (&who.to_string(), is_on), at, touch, self.on);
    }

    fn draw_what_works_before(&mut self, at: Rect) -> f32 {
        let side = self.on.of(WORKING);
        let sign = Rect {
            x: at.x - self.on.of(BEFORE_THE_SWITCH) - side,
            width: side,
            ..at
        }
        .centered(side, side);

        self.on.moving(Moving::Orbit {
            rect: sign,
            tint: Tint::solid(self.on.wear.accent),
        });
        sign.x
    }

    fn draw_slider(
        &mut self,
        number: &Number,
        slid: &Turned<M, f64>,
        (rect, has_its_value): (Rect, bool),
        colour: Rgb,
        who: u64,
    ) {
        let beside = rect.width - track_of(rect, number, self.on.measure).width;
        let along = Rect {
            width: rect.width + if has_its_value { 0.0 } else { beside },
            ..rect
        };

        let wear = *self.on.wear;
        let style = Style {
            ground: self.behind,
            is_slid: self.look.held == Some(who),
            ..Style::of(&wear, self.on.measure)
        };
        let deed = Deed::Slide {
            number: *number,
            track: track_of(along, number, self.on.measure),
            slid: slid.clone(),
        };
        let shown = self
            .look
            .slid
            .filter(|(held, _)| *held == who)
            .map_or(*number, |(_, value)| number.at(value));

        draw_a_touched_slider(
            (&who.to_string(), &shown),
            along,
            has_its_value,
            &style,
            (colour, self.touch_while_slid(who, rect)),
            self.on,
        );
        self.ring(who, rect);
        self.target(who, rect, deed, None);
    }

    fn draw_told(
        &mut self,
        (name, name_lines, about, lines): (&str, &[String], &str, &[String]),
        rect: Rect,
        until: f32,
    ) {
        let wear = *self.on.wear;
        let width = (until - rect.x - self.on.of(ASIDE)).max(0.0);
        let row = Rect { width, ..rect };
        let name_step = line_height(Size::Plain, self.on.measure).round();
        let more_name = name_lines.len().saturating_sub(1) as f32 * name_step;

        if about.is_empty() {
            let ink = Ink::of(
                if self.tells_facts {
                    wear.faint
                } else {
                    wear.text
                },
                self.behind,
            );

            if name_lines.is_empty() {
                self.write_a_name(row, name, ink);
                return;
            }

            let total = name_lines.len() as f32 * name_step;
            let top = (row.y + (row.height - total) / 2.0).round();

            for (place, line) in name_lines.iter().enumerate() {
                let at = Rect {
                    y: top + place as f32 * name_step,
                    height: name_step,
                    ..row
                };

                self.write_a_name(at, line, ink);
            }

            return;
        }

        let further = tall_of_a_further_line(self.on.measure);
        let more = lines.len().saturating_sub(1) as f32 * further;
        let half = ((rect.height - more_name - more) / 2.0).round();
        let letters = (self.on.measure.plain.height + self.on.measure.small.height) / 2.0;

        let nearer = self
            .on
            .of(if self.lies_in_a_card() { 4.0 } else { 3.0 })
            .min(((half - letters) / 2.0).max(0.0).round());
        let name_ink = Ink::of(wear.text, self.behind);

        if name_lines.is_empty() {
            self.write_a_name(
                Rect {
                    y: row.y + nearer,
                    height: half,
                    ..row
                },
                name,
                name_ink,
            );
        } else {
            for (place, line) in name_lines.iter().enumerate() {
                let at = Rect {
                    y: row.y + nearer + place as f32 * name_step,
                    height: half,
                    ..row
                };

                self.write_a_name(at, line, name_ink);
            }
        }

        let first = Rect {
            y: row.y + half - nearer + more_name,
            height: half,
            ..row
        };
        let ink = Ink::of(wear.faint, self.behind).small();

        if lines.is_empty() {
            self.on.left(first, about, ink);
        }

        for (place, line) in lines.iter().enumerate() {
            let at = Rect {
                y: first.y + place as f32 * further,
                ..first
            };

            self.write_a_name(at, line, ink);
        }
    }

    fn draw_typing(&mut self, typing: &Typing<M>, rect: Rect) {
        let who = named(("typing", &typing.key));
        let is_focused = self.look.focused == Some(who);
        let is_search = typing.icon == Some(Icon::Search);

        if is_search && self.hearing.is_some() {
            self.open_group(rect, || {
                Node::of(named(("search landmark", &typing.key)), Role::Landmark)
                    .named(common::search())
                    .with_landmark(Landmark::Search)
            });
        }

        let field = self.draw_field_frame((who, rect), typing.icon, is_focused);
        let island = self.on.island_within(field);

        self.write_in(typing, field, is_focused);
        self.on.island_to(island);
        self.take_what_is_typed(typing, rect, field);

        if typing.text.is_empty()
            && !typing.unless_typed.is_empty()
            && self.on.measure.width_of(&typing.unless_typed) > field.width
            && let Some(target) = self.targets.last_mut()
            && target.told.is_none()
        {
            target.told = Some(typing.unless_typed.clone());
        }

        if is_search && self.hearing.is_some() {
            self.close_group();
        }
    }

    fn draw_typed_line(&mut self, line: &TypedLine<M>, rect: Rect) {
        let who = named(("typing", &line.typing.key));
        let is_focused = self.look.focused == Some(who);
        let sized = self.on.measure.as_plain(line.size, line.is_bold);

        let fallback;
        let written = match self.look.fields.get(&line.typing.key) {
            Some(Field::Plain(written)) => written,

            _ => {
                fallback = TextField::with(&line.typing.text);
                &fallback
            }
        };

        let mut at = where_the_line_lies(written, rect, &sized);

        if is_focused && !self.on.composing.is_empty() {
            let extra = sized.width_of(self.on.composing);
            let left = (at.x - extra).max(rect.x);

            at = Rect {
                x: left,
                width: (rect.right() - left).min(rect.width),
                ..at
            };
        }

        let wear = *self.on.wear;

        if written.text.is_empty()
            && (!is_focused || self.on.composing.is_empty())
            && !line.typing.unless_typed.is_empty()
        {
            self.on.right(
                rect,
                &line.typing.unless_typed,
                Ink::of(wear.faint, self.behind).sized(line.size),
            );
        }

        let ink = Ink::of(self.colour_of(line.tone), self.behind)
            .sized(line.size)
            .bold_if(line.is_bold);

        draw_field_as(written, at, "", is_focused, ink, self.on);

        if let Some((_, place)) = self.look.landing.filter(|(landing, _)| *landing == who) {
            self.mark_the_landing(written.x_of(place, at, &sized), at);
        }

        self.take_what_is_typed_as(&line.typing, rect, at, line.size, line.is_bold);
    }

    fn draw_secret(&mut self, typing: &SecretTyping<M>, rect: Rect) {
        let who = named(("typing", &typing.key));
        let is_focused = self.look.focused == Some(who);

        let field = self.draw_field_frame((who, rect), typing.icon, is_focused);
        let island = self.on.island_within(field);

        self.write_secret_in(typing, field, is_focused);
        self.on.island_to(island);
        self.take_what_is_secret(typing, rect, field);
    }

    fn draw_a_ruled_sheet(&mut self, rail: f32, inner: &Element<M>, rect: Rect, who: u64) {
        let (thin, line, bar) = (self.on.thin(), self.on.wear.line, self.on.wear.bar);
        let width = self.on.of(rail).min(rect.width).round();

        let beside = Rect {
            x: rect.right() - width,
            width,
            ..rect
        };

        self.on.fill(beside, bar, 0.0);
        self.on.fill(
            Rect {
                width: thin,
                ..beside
            },
            line,
            0.0,
        );
        self.draw(inner, rect, who);
    }

    fn draw_name_and_about(&mut self, words: &Words, rect: Rect) {
        let behind = self.behind;
        let (first, second) = lines_of_words(words, self.on.measure);

        let top = (rect.y + (rect.height - first - second) / 2.0).round();
        let line = Rect {
            y: top,
            height: first,
            ..rect
        };
        let ink = Ink::of(self.colour_of(words.tone), behind).bold_if(words.is_bold);
        let faint = Ink::of(self.on.wear.faint, behind).small();

        let taken = self.write_a_name(line, &words.name, ink);
        let left = taken + self.on.of(BETWEEN);

        if !words.beside.is_empty() && left < rect.width {
            let beside = Rect {
                x: line.x + left,
                width: line.width - left,
                ..line
            };

            self.on.left(beside, &words.beside, faint);
        }

        if !words.about.is_empty() {
            let below = Rect {
                y: top + first,
                height: second,
                ..rect
            };

            self.on.left(below, &words.about, faint);
        }

        let name_cut = self
            .on
            .measure
            .width_as(Size::Plain, words.is_bold, &words.name)
            > rect.width;
        let about_cut = !words.about.is_empty()
            && self.on.measure.width_in(Size::Small, &words.about) > rect.width;

        if name_cut || about_cut {
            let hint = if words.about.is_empty() {
                words.name.clone()
            } else {
                format!("{} — {}", words.name, words.about)
            };

            self.tell_at(named(("words", &words.name, &words.about)), rect, hint);
        }
    }

    const fn lies_on_what_is_opened(&self) -> bool {
        matches!(self.lies_on, LiesOn::WhatIsOpened)
    }

    const fn lies_in_a_card(&self) -> bool {
        matches!(self.lies_on, LiesOn::Card | LiesOn::WhatIsOpened)
    }

    fn ground_of_a_field(&self) -> Rgb {
        if self.is_bare {
            self.behind
        } else if self.behind == self.on.wear.raised || self.lies_in_a_card() {
            self.on.wear.ground
        } else {
            self.on.wear.raised
        }
    }

    fn light_a_field(&mut self, who: u64, rect: Rect, ground: Rgb, radius: f32) {
        const POINTED: f32 = 0.05;

        let is_pointed = self.is_pointed(rect) && self.look.focused != Some(who);
        let tint = if self.on.wear.is_satin {
            Tint::solid(self.on.wear.text).faded(POINTED)
        } else {
            Tint::solid(mixed(ground, self.on.wear.text, POINTED))
        };

        self.on.moving(Moving::Glow {
            who: named(("field", who)),
            rect,
            tint,
            radius,
            is_on: is_pointed,
        });
    }

    fn draw_field_frame(
        &mut self,
        (who, rect): (u64, Rect),
        icon: Option<Icon>,
        is_focused: bool,
    ) -> Rect {
        const AFTER_A_SIGN: f32 = 8.0;

        let wear = *self.on.wear;
        let ground = self.ground_of_a_field();
        let radius = self.on.of(RADIUS);
        let aside = self.on.of(ASIDE);

        if self.is_bare {
            return rect;
        }

        let mut field = Rect {
            x: rect.x + aside,
            width: (rect.width - 2.0 * aside).max(0.0),
            ..rect
        };

        let whole = self.is_one_with.take();
        let outer = whole.map(|_| self.on.clip_within(rect));

        self.on.sunk(whole.unwrap_or(rect), ground, radius);

        if whole.is_none() {
            self.light_a_field(who, rect, ground, radius);
        }

        let is_on_what_is_raised = self.behind == wear.raised;
        let edge = if is_focused || whole.is_some() {
            Some(wear.accent_ink)
        } else if wear.is_satin {
            None
        } else {
            (is_on_what_is_raised
                || self.behind == ground_of_a_card(&wear)
                || self.behind == wear.bar
                || self.lies_in_a_card())
            .then_some(wear.line)
        };

        if let Some(edge) = edge {
            let thin = if is_focused && self.on.has_heavy_ring {
                self.on.ring_width()
            } else if is_focused && is_on_what_is_raised {
                self.on.of(KEYS).round().max(self.on.thin())
            } else {
                self.on.thin()
            };

            self.on.border(whole.unwrap_or(rect), edge, radius, thin);
        }

        if let Some(outer) = outer {
            self.on.clip_to(outer);
        }

        if let Some(icon) = icon {
            let side = self.on.of(ICON);
            let at = Rect {
                width: side,
                ..field
            };

            self.on.icon_within(at, ICON, icon, wear.faint, ground);

            let taken = side + self.on.of(AFTER_A_SIGN);

            field.x += taken;
            field.width = (field.width - taken).max(0.0);
        }

        field
    }

    fn write_in(&mut self, typing: &Typing<M>, field: Rect, is_focused: bool) {
        let behind = self.ground_of_a_field();
        let fallback;
        let written = match self.look.fields.get(&typing.key) {
            Some(Field::Plain(written)) => written,

            _ => {
                fallback = TextField::with(&typing.text);
                &fallback
            }
        };

        draw_field(
            written,
            field,
            &typing.unless_typed,
            is_focused,
            behind,
            self.on,
        );

        if let Some((_, place)) = self
            .look
            .landing
            .filter(|(landing, _)| *landing == named(("typing", &typing.key)))
        {
            self.mark_the_landing(written.x_of(place, field, self.on.measure), field);
        }
    }

    fn mark_the_landing(&mut self, x: f32, field: Rect) {
        const TALL: f32 = 18.0;

        let wide = self.on.of(2.0).max(1.0);
        let line = field.centered(wide, self.on.of(TALL).min(field.height));

        self.on.fill(
            Rect {
                x: x.clamp(field.x, field.right() - wide).round(),
                ..line
            },
            self.on.wear.text,
            0.0,
        );
    }

    pub(super) fn write_secret_in(
        &mut self,
        typing: &SecretTyping<M>,
        field: Rect,
        is_focused: bool,
    ) {
        let behind = self.ground_of_a_field();
        let fallback;
        let written = match self.look.fields.get(&typing.key) {
            Some(Field::Secret(written)) => written,

            _ => {
                fallback = SecretField::with(&typing.text);
                &fallback
            }
        };

        draw_secret_field(
            written,
            typing.is_hidden,
            field,
            &typing.unless_typed,
            is_focused,
            behind,
            self.on,
        );
    }

    fn take_what_is_typed(&mut self, typing: &Typing<M>, rect: Rect, field: Rect) {
        self.take_what_is_typed_as(typing, rect, field, Size::Plain, false);
    }

    fn take_what_is_typed_as(
        &mut self,
        typing: &Typing<M>,
        rect: Rect,
        field: Rect,
        size: Size,
        is_bold: bool,
    ) {
        let who = named(("typing", &typing.key));
        let deed = Deed::Type {
            key: typing.key.clone(),
            field,
            size,
            is_bold,
            typed: Typed::Plain(typing.typed.clone()),
            entered: typing.entered.clone(),
        };

        self.call(who, || Label::named(typing.unless_typed.clone()));
        self.target(who, rect, deed, None);
    }

    pub(super) fn take_what_is_secret(
        &mut self,
        typing: &SecretTyping<M>,
        rect: Rect,
        field: Rect,
    ) {
        let who = named(("typing", &typing.key));
        let deed = Deed::Type {
            key: typing.key.clone(),
            field,
            size: Size::Plain,
            is_bold: false,
            typed: Typed::Secret {
                is_hidden: typing.is_hidden,
                typed: typing.typed.clone(),
            },
            entered: typing.entered.clone(),
        };

        self.call(who, || Label::named(typing.unless_typed.clone()));
        self.target(who, rect, deed, None);
    }
}

fn where_the_line_lies(written: &TextField, field: Rect, measure: &Measure) -> Rect {
    if is_long_line(&written.text, measure) {
        return field;
    }

    let caret = measure.of(2.0).max(1.0);
    let width = if written.text.is_empty() {
        0.0
    } else {
        measure
            .letter_spans(&written.text)
            .iter()
            .map(|span| span.right)
            .fold(0.0, f32::max)
    };

    let needed = width + caret;

    if needed < field.width {
        Rect {
            x: field.right() - needed,
            width: needed,
            ..field
        }
    } else {
        field
    }
}

pub fn around_of<M>(root: &Element<M>, around: (f32, f32)) -> (f32, f32) {
    if matches!(
        root.within_its_strip(),
        Element::Framed(_)
            | Element::Previews(_)
            | Element::Parted(_)
            | Element::Launched(_)
            | Element::Prompt(_)
            | Element::Answered(_)
            | Element::Halves(_)
            | Element::Greeting(_)
            | Element::Several(Way::Flush | Way::Joined, _)
    ) {
        (0.0, 0.0)
    } else {
        around
    }
}

fn in_two_lines<'a>(name: &'a str, width: f32, measure: &Measure) -> (&'a str, &'a str) {
    const PARTS: [char; 5] = [' ', '-', '_', '.', ','];
    const FEWEST_ALONE: usize = 4;

    if measure.width_in(Size::Small, name) <= width {
        return (name, "");
    }

    let most = measure
        .start_that_fits(Size::Small, false, name, width)
        .len();
    let parts = || {
        name.char_indices()
            .filter(|(at, letter)| *at > 0 && PARTS.contains(letter))
            .map(|(at, letter)| {
                if letter == '.' {
                    at
                } else {
                    at + letter.len_utf8()
                }
            })
            .take_while(|at| *at <= most)
    };
    let left_over = name.get(most..).unwrap_or_default().chars().count();
    let fits_below = |at: &usize| measure.width_in(Size::Small, &name[*at..]) <= width;
    let with_company = || {
        let letters = name.chars().count();
        let first = letters - FEWEST_ALONE.min(letters / 2);

        name.char_indices().nth(first).map(|(at, _)| at)
    };

    let broken_at = parts()
        .last()
        .filter(|at| *at * 5 >= most * 2)
        .or_else(|| {
            if left_over >= FEWEST_ALONE {
                return None;
            }

            parts().last().filter(fits_below).or_else(with_company)
        })
        .unwrap_or(most);

    let (first, second) = name.split_at(broken_at);

    (first.trim_end(), second.trim_start())
}

fn shuffled(key: &str) -> u64 {
    named(("shuffled", key))
}

fn who_is_shuffled<M>(key: &str, inner: &Element<M>) -> u64 {
    match inner.bare() {
        Element::Area(area) => who_of_an_area(&area.key),
        _ => shuffled(key),
    }
}

fn places_of_flowing<M>(
    gap: f32,
    all: &[Element<M>],
    within: Rect,
    measure: &Measure,
) -> Vec<Rect> {
    let gap = measure.of(gap);
    let mut places: Vec<Rect> = Vec::new();
    let mut line = 0;
    let mut left = within.x;
    let mut top = within.y;
    let mut height: f32 = 0.0;
    let mut spread = None;

    for element in all {
        if matches!(element, Element::Spread) {
            spread = Some(places.len() + 1);
            places.push(Rect::new(left, top, 0.0, 0.0));
            continue;
        }

        let wide = wide(element, measure).ceil().min(within.width);

        if left > within.x && left + wide > within.right() {
            push_to_the_end(&mut places[line..], spread.map(|at| at - line), within);
            stand_in_the_middle(&mut places[line..], height);
            line = places.len();
            left = within.x;
            top += height + gap;
            height = 0.0;
            spread = None;
        }

        let tall = tall(element, wide, measure);

        places.push(Rect::new(left, top, wide, tall));
        left += wide + gap;
        height = height.max(tall);
    }

    push_to_the_end(&mut places[line..], spread.map(|at| at - line), within);
    stand_in_the_middle(&mut places[line..], height);
    places
}

fn stand_in_the_middle(line: &mut [Rect], height: f32) {
    for place in line {
        place.y += ((height - place.height) / 2.0).round();
    }
}

fn push_to_the_end(line: &mut [Rect], from: Option<usize>, within: Rect) {
    let Some(from) = from else {
        return;
    };
    let Some(last) = line.last().map(Rect::right) else {
        return;
    };

    for place in &mut line[from..] {
        place.x += within.right() - last;
    }
}

fn lines_of_prose(text: &Text, width: f32, measure: &Measure) -> Arc<[String]> {
    measure.wrapped_as(Wrapping {
        text: &text.text,
        size: text.size,
        is_bold: text.is_bold,
        across: width,
        most: MOST_LINES,
    })
}

fn tall_of_a_many_row(tall: f32, measure: &Measure) -> f32 {
    if tall > 0.0 {
        measure.of(tall).max(line_height(Size::Plain, measure))
    } else {
        0.0
    }
}

fn tall_of_a_told_row(usual: f32, measure: &Measure) -> f32 {
    usual.max((measure.plain.height + measure.small.height + measure.of(4.0)).ceil())
}

fn line_height(size: Size, measure: &Measure) -> f32 {
    measure.letters(size).height + measure.of(4.0)
}

fn tall_of_its_letters<M>(element: &Element<M>, measure: &Measure) -> f32 {
    match element.bare() {
        Element::Text(text) => measure.letters(text.size).height,
        Element::TypedLine(line) => measure.letters(line.size).height,

        Element::Setting { about, .. } if !about.is_empty() => {
            measure.plain.height + measure.small.height
        }

        Element::Several(
            Way::Across | Way::Fitted | Way::Beside | Way::Apart(_) | Way::Titled(_),
            all,
        ) => all
            .iter()
            .map(|one| tall_of_its_letters(one, measure))
            .fold(0.0, f32::max),

        Element::Words(words) => {
            let (first, second) = lines_of_words(words, measure);

            first + second
        }

        _ => 0.0,
    }
}

fn close_line_height(size: Size, measure: &Measure) -> f32 {
    const CLOSE: f32 = 1.0;

    measure.letters(size).height + measure.of(CLOSE)
}

fn lines_of_words(words: &Words, measure: &Measure) -> (f32, f32) {
    const CLOSE: f32 = 1.5;

    if words.about.is_empty() {
        return (line_height(Size::Plain, measure), 0.0);
    }

    let line = |size| measure.letters(size).height + measure.of(CLOSE);

    (line(Size::Plain), line(Size::Small))
}

fn widths_of_options<'a>(names: impl Iterator<Item = &'a str>, measure: &Measure) -> Vec<f32> {
    names
        .map(|name| (measure.width_in(Size::Small, name) + 2.0 * measure.of(ASIDE)).ceil())
        .collect()
}

fn evenly<'a>(names: impl Iterator<Item = &'a str>, measure: &Measure) -> (usize, f32) {
    let widths = widths_of_options(names, measure);
    let widest = widths.iter().copied().fold(1.0, f32::max);

    (widths.len().max(1), widest)
}

fn lines_of_several<M>(
    options: &[(String, bool, M)],
    width: f32,
    measure: &Measure,
) -> (usize, f32) {
    let names = options.iter().map(|(name, ..)| name.as_str());
    let (count, widest) = evenly(names, measure);

    let in_one = count as f32 * widest;

    if in_one <= width {
        return (count, in_one);
    }

    let lines = count.div_ceil(((width / widest) as usize).max(1));
    let per_line = count.div_ceil(lines);

    (per_line, per_line as f32 * widest)
}

fn pen_of_what_is_chosen<M>(offers: &Offers<M>) -> Option<crate::element::Pen> {
    let picture = offers.chosen()?.picture.clone()?;

    Some(Rc::new(move |at, on| {
        on.picture_amid(at, at.width, &picture);
    }))
}

fn size_of_a_word<M>(offers: &Offers<M>, measure: &Measure) -> (f32, f32) {
    let lead = offers
        .chosen()
        .and_then(|offer| offer.picture.as_ref())
        .map_or(0.0, |_| measure.of(LEAD + AFTER_THE_LEAD));

    (
        framed::wide_of_what_drops(offers.text(), lead, measure),
        measure.of(CONTROL).max(measure.plain.height),
    )
}

fn wide_of_a_slider(width: f32, measure: &Measure) -> f32 {
    const LEAST: f32 = 150.0;

    (width / 2.0)
        .round()
        .clamp(measure.of(LEAST), measure.of(WIDE_SLIDER))
}

fn words_room_beside<M>(
    control: &Setting<M>,
    has_a_sign_before: bool,
    width: f32,
    measure: &Measure,
) -> f32 {
    let wanted = match control {
        Setting::Slider { .. } => wide_of_a_slider(width, measure),
        Setting::Offers(offers) => size_of_a_word(offers, measure).0,
        _ => size_of(control, measure).0,
    };
    let beyond = if is_told_as_a_word(control) {
        measure.of(ASIDE)
    } else {
        0.0
    };
    let before = if has_a_sign_before {
        measure.of(UNDO + BEFORE_THE_TEXT)
    } else {
        0.0
    };

    width - wanted + beyond - before - measure.of(ASIDE)
}

fn is_below_its_name<M>(
    (name, wide_as): (&str, f32),
    about: &str,
    control: &Setting<M>,
    (room, width): (f32, f32),
    measure: &Measure,
) -> bool {
    if name.is_empty()
        || matches!(
            control,
            Setting::Switch { .. } | Setting::Turning { .. } | Setting::Folds { .. }
        )
    {
        return false;
    }

    if matches!(control, Setting::Several { .. } | Setting::Colours { .. }) {
        let least = size_of(control, measure).0;
        let told = wide_as.max(measure.width_in(Size::Small, about));
        let beside = told.ceil() + measure.of(ASIDE + UNDO + BEFORE_THE_TEXT);

        return least + beside > width;
    }

    if wide_as.ceil() > room {
        return true;
    }

    !about.is_empty() && measure.wrapped(Size::Small, about, room.max(1.0), 3).len() > 2
}

fn tall_of_a_further_line(measure: &Measure) -> f32 {
    line_height(Size::Small, measure).round()
}

fn height_of_a_line<M>(
    among: Option<Among>,
    targets: &[Target<M>],
    middles: &[(f32, f32)],
) -> Option<f32> {
    let line = targets
        .iter()
        .filter(|target| target.shuffled.is_some())
        .map(|target| target.rect.height)
        .fold(0.0, f32::max);
    let shares_a_line =
        |one: &(f32, f32), other: &(f32, f32)| (one.1 - other.1).abs() <= line / 2.0;
    let pairs = || middles.iter().zip(middles.iter().skip(1));

    let flows = among.is_none()
        && pairs().any(|(one, other)| shares_a_line(one, other))
        && pairs().any(|(one, other)| !shares_a_line(one, other));

    flows.then_some(line)
}

fn size_below<M>(control: &Setting<M>, width: f32, measure: &Measure) -> (f32, f32) {
    match control {
        Setting::Colours { options, more, .. } => {
            swatches::size_of_swatches_below((options.len(), more.len()), width, measure)
        }

        Setting::Several { options } => {
            let (per_line, wide) = lines_of_several(options, width, measure);
            let lines = options.len().div_ceil(per_line).max(1);

            (wide, lines as f32 * size_of(control, measure).1)
        }

        Setting::Offers(offers) => size_of_a_word(offers, measure),
        _ if is_told_as_a_word(control) => size_of(control, measure),
        _ => (width, size_of(control, measure).1),
    }
}

const fn is_told_as_a_word<M>(control: &Setting<M>) -> bool {
    matches!(
        control,
        Setting::Drops { .. } | Setting::Choice { .. } | Setting::Offers(_)
    )
}

fn chosen_of<M>(options: &[(String, M)], chosen: Option<usize>) -> &str {
    chosen
        .and_then(|chosen| options.get(chosen))
        .map_or(words::custom_value(), |(name, _)| name.as_str())
}

fn size_of<M>(control: &Setting<M>, measure: &Measure) -> (f32, f32) {
    let tall = measure.of(CONTROL).max(line_height(Size::Plain, measure));

    match control {
        Setting::Switch { .. } => (measure.of(SWITCH.0), measure.of(SWITCH.1)),

        Setting::Turning { .. } => (
            measure.of(SWITCH.0 + BEFORE_THE_SWITCH + WORKING),
            measure.of(SWITCH.1),
        ),

        Setting::Slider { .. } => (measure.of(WIDE_SLIDER), tall),

        Setting::Choice { options, chosen } => {
            let text = chosen_of(options, *chosen);

            (framed::wide_of_what_drops(text, 0.0, measure), tall)
        }

        Setting::Several { options } => {
            let names = options.iter().map(|(name, ..)| name.as_str());
            let (count, widest) = evenly(names, measure);

            (count as f32 * widest, tall)
        }

        Setting::Icons { options, .. } => (measure.of(ICON_OPTION) * options.len() as f32, tall),

        Setting::Colours { options, more, .. } => {
            swatches::size_of_swatches((options.len(), more.len()), measure)
        }

        Setting::Stepped(stepper) => (stepped::wide_of_a_stepper(stepper, measure), tall),

        Setting::Drops { text, drops } => {
            let lead = match drops {
                Drops::Led(..) => measure.of(LEAD + AFTER_THE_LEAD),
                Drops::Dotted(..) => measure.of(framed::DOT + framed::AFTER_THE_DOT),
                Drops::Menu(_) | Drops::Leaf(_) => 0.0,
                Drops::Word(_) => -measure.of(2.0 * ASIDE),
            };

            (framed::wide_of_what_drops(text, lead, measure), tall)
        }

        Setting::Press { text, .. } => (measure.width_of(text) + 2.0 * measure.of(12.0), tall),
        Setting::Typed(_) => (measure.of(WIDEST_DROP), tall),

        Setting::Chords { chords, .. } => {
            let chords: Vec<String> = chords.iter().map(ToString::to_string).collect();
            let wanted = width_of_keys(&chords, measure) + measure.of(2.0 * AROUND_THE_KEYS);

            (wanted.max(measure.of(NARROWEST_CHORDS)), tall)
        }

        Setting::Told(text) => (measure.width_in(Size::Small, text).ceil(), tall),
        Setting::Said(said) => (offers::wide_of_said(said, measure), tall),
        Setting::Offers(_) => (
            measure.of(offers::DROP_DOWN),
            measure
                .of(offers::TALL_DROP_DOWN)
                .max(line_height(Size::Plain, measure)),
        ),
        Setting::Folds { .. } => (measure.of(ICON), tall),
    }
}

fn wide<M>(element: &Element<M>, measure: &Measure) -> f32 {
    match element {
        Element::Told(_, inner)
        | Element::Called(_, inner)
        | Element::Spoken(_, inner)
        | Element::Hushed(_, inner)
        | Element::Address(_, inner)
        | Element::Cells(_, inner)
        | Element::Raises(_, inner)
        | Element::Takes(_, inner)
        | Element::Keeps(_, inner)
        | Element::OpensWhenHeld(_, inner)
        | Element::ChosenByItsMenu(_, inner)
        | Element::Zooms(_, inner)
        | Element::Dimmed(inner)
        | Element::Sought(_, inner)
        | Element::AboutBeside(inner)
        | Element::Gliding(_, inner)
        | Element::Bare(inner)
        | Element::Turning(.., inner)
        | Element::OneMark(_, inner)
        | Element::Stroked(_, inner)
        | Element::Steered(_, inner)
        | Element::Afloat(inner, _)
        | Element::Dropping(inner, _)
        | Element::Lettered(_, inner)
        | Element::Copies(_, inner)
        | Element::LookedAt(_, inner)
        | Element::AsTallAs(_, inner)
        | Element::Ended(_, inner)
        | Element::Off(inner)
        | Element::Shuffled(.., inner) => wide(inner, measure),
        Element::Paged(_) => f32::MAX,

        Element::Keyed(key, inner) => {
            let inner = wide(inner, measure);

            if inner < f32::MAX {
                inner + measure.width_in(Size::Small, key).ceil() + measure.of(ASIDE)
            } else {
                inner
            }
        }

        Element::Quiet { text, is_small, .. } => {
            let size = if *is_small { Size::Small } else { Size::Plain };

            measure.width_in(size, text).ceil() + 2.0 * measure.of(cards::BESIDE_QUIET)
        }

        Element::Floating(wide, _) => measure.of(*wide),
        Element::Slab(slab) => afloat::wide_of_a_slab(slab, measure),
        Element::Toggled(typing, _) if !typing.is_wide => measure.of(220.0),
        Element::Setting { name, control, .. } if name.is_empty() => size_of(control, measure).0,
        Element::Setting { .. } => f32::MAX,

        Element::Around(room, inner) => {
            let inner = wide(inner, measure);

            if inner < f32::MAX {
                inner + measure.of(room.before) + measure.of(room.after)
            } else {
                inner
            }
        }

        Element::Cell(cell) => measure.of(cell.side * 2.0),
        Element::Tick(tick) => ticks::wide_of_a_tick(tick, measure),
        Element::Keyword(word) => forms::wide_of_a_keyword(word, measure),
        Element::DropDown(drop) => offers::wide_of_a_named_one(drop, measure),
        Element::Alone(_, side) => measure.of(*side),
        Element::Unfolds(..) => trees::wide_of_what_unfolds(measure),
        Element::Branch(..) | Element::Month(_) | Element::Pad(_) => f32::MAX,

        Element::Choices(choices, _) => {
            wide_of_pages(choices.iter().map(|choice| choice.text.as_str()), measure)
        }

        Element::Scrolled(_, inner) | Element::Low(.., inner) => wide(inner, measure),

        Element::Text(text) => measure.width_as(text.size, text.is_bold, &text.text),

        Element::Bar(all) => tools::wide_of_a_bar(all, measure),
        Element::BarButton(button) => tools::wide_of_a_button(button, measure),
        Element::Zoom(_) => tools::wide_of_a_zoom(measure),
        Element::Closeness(closeness) => closeness::wide_of_a_closeness(closeness, measure),

        Element::Button(button) => {
            let tall = tall(element, 0.0, measure);

            if button.text.is_empty() {
                return tall;
            }

            let icon = button
                .icon
                .map_or(0.0, |_| measure.of(ICON + ASIDE_IN_A_SIGN));

            icon + measure.width_of(&button.text) + 2.0 * measure.of(16.0)
        }

        Element::Sign(sign) => {
            let icon = 2.0 * measure.of(ASIDE_IN_A_SIGN) + measure.of(side_of(sign));

            if sign.text.is_empty() {
                icon
            } else {
                icon + measure.of(BEFORE_THE_TEXT) + measure.width_of(&sign.text).ceil()
            }
        }

        Element::Link(text, _) => plates::wide_of_a_link(text, measure),
        Element::Fence(_) => measure.of(BETWEEN),
        Element::Picture(_, side) => measure.of(*side),
        Element::Typing(typing) if typing.is_wide => f32::MAX,
        Element::TypedLine(line) if line.typing.is_wide => f32::MAX,
        Element::Secret(typing) if typing.is_wide => f32::MAX,
        Element::Pill(_) => measure.of(plates::PILL_WIDE),
        Element::Typing(_) | Element::TypedLine(_) | Element::Secret(_) => measure.of(220.0),
        Element::Spinner(spinner) => stepped::wide_of_a_spinner(spinner, measure),
        Element::Filling(_) => f32::MAX,
        Element::Drawn(drawn) => drawn.wide.map_or(f32::MAX, |wide| measure.of(wide)),

        Element::Several(Way::Apart(gap) | Way::Titled(gap), all) => all
            .iter()
            .map(|element| wide(element, measure))
            .chain([measure.of(f32::from(*gap)) * all.len().saturating_sub(1) as f32])
            .sum(),

        Element::Several(Way::Across | Way::Fitted | Way::Beside, all) => all
            .iter()
            .map(|element| wide(element, measure))
            .chain(gaps(all, measure))
            .sum(),

        Element::Several(Way::Joined, all) => {
            all.iter().map(|element| wide(element, measure)).sum()
        }

        Element::Several(Way::Down | Way::Close | Way::Flush, all) => all
            .iter()
            .map(|element| wide(element, measure))
            .fold(0.0, f32::max),

        Element::Card(inner) => wide(inner, measure) + 2.0 * measure.of(AROUND),

        Element::News(_) | Element::Level(_) | Element::Caption(_) | Element::Waiting(..) => {
            news::width_of_a_card(element, measure).unwrap_or(f32::MAX)
        }

        Element::AtMost(most, inner) | Element::Page(most, inner) => {
            let wanted = wide(inner, measure);

            if wanted < f32::MAX {
                wanted.min(measure.of(*most))
            } else {
                wanted
            }
        }

        Element::Prose(_)
        | Element::CloseProse(_)
        | Element::Centred(_)
        | Element::Words(_)
        | Element::Item(_)
        | Element::Entry(_)
        | Element::Line(_)
        | Element::Heads(_)
        | Element::Crumbs(..)
        | Element::Trail(_)
        | Element::Tools(_)
        | Element::Many(_)
        | Element::Album(..)
        | Element::Photo(_)
        | Element::Middle(_)
        | Element::Framed(_)
        | Element::Parted(_)
        | Element::Prompt(_)
        | Element::Answered(_)
        | Element::Halves(_)
        | Element::Rows(_)
        | Element::Snug(_)
        | Element::Properties(_)
        | Element::Offering { .. }
        | Element::Switcher(..)
        | Element::Spot(_)
        | Element::Shown(_)
        | Element::Sample(_)
        | Element::Sight(_)
        | Element::Plate(_)
        | Element::Canvas(_)
        | Element::Rule
        | Element::Slider(..)
        | Element::Track(..)
        | Element::MutedTrack(..)
        | Element::Editor(_)
        | Element::Grid(_)
        | Element::Plane(_)
        | Element::Spread
        | Element::Ruled(..)
        | Element::Progress(_)
        | Element::Facts(_)
        | Element::Toggled(..)
        | Element::Strip(_)
        | Element::Sideways(..)
        | Element::Hollow(..)
        | Element::Pile(..)
        | Element::Dock(_)
        | Element::Model(_)
        | Element::Edge
        | Element::HeadingOfASide(_)
        | Element::Parting
        | Element::Segmented(..)
        | Element::Tiles(..)
        | Element::Footed(_)
        | Element::Folding(_)
        | Element::Gathering(_)
        | Element::Wrapped(..) => f32::MAX,

        Element::Flowing(_, all) if all.iter().any(|one| matches!(one, Element::Spread)) => {
            f32::MAX
        }

        Element::Flowing(gap, all) => {
            let gaps = measure.of(*gap) * all.len().saturating_sub(1) as f32;

            all.iter()
                .map(|element| wide(element, measure).ceil())
                .fold(gaps, |whole, one| (whole + one).min(f32::MAX))
        }

        Element::Answer(answer) => prompts::wide_of_an_answer(answer, measure),
        Element::Quick(quick) => quick::wide_of(quick, measure),
        Element::Previews(previews) => previews::wide_of(previews, measure),
        Element::Greeting(greeting) => greeting::wide_of(greeting, measure),
        Element::Area(area) => areas::wide_of_an_area(area, measure),
        Element::Brought(_, inner) => wide(inner, measure),
        Element::Launched(launched) => launched::wide_of(launched, measure),
    }
}

fn natural_width<M>(element: &Element<M>, room: f32, measure: &Measure) -> f32 {
    let wanted = wide(element, measure);

    if wanted < f32::MAX {
        wanted.ceil().max(room)
    } else {
        room
    }
}

fn tall<M>(element: &Element<M>, width: f32, measure: &Measure) -> f32 {
    let row = |least: f32| measure.of(least).max(line_height(Size::Plain, measure));

    match element {
        Element::Told(_, inner)
        | Element::Called(_, inner)
        | Element::Spoken(_, inner)
        | Element::Hushed(_, inner)
        | Element::Address(_, inner)
        | Element::Cells(_, inner)
        | Element::Raises(_, inner)
        | Element::Takes(_, inner)
        | Element::Keeps(_, inner)
        | Element::OpensWhenHeld(_, inner)
        | Element::ChosenByItsMenu(_, inner)
        | Element::Zooms(_, inner)
        | Element::Dimmed(inner)
        | Element::Sought(_, inner)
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
        | Element::Off(inner)
        | Element::Shuffled(.., inner) => tall(inner, width, measure),
        Element::Paged(paged) => tall(&paged.inner, width, measure),

        Element::Ended(..) => row(forms::FIELD),
        Element::Tiles(..) => row(forms::TILE),
        Element::DropDown(_) => row(forms::DROP_DOWN),
        Element::Keyword(_) => row(forms::KEYWORD),
        Element::Alone(_, side) => measure.of(*side),
        Element::Strip(_) => row(cards::STRIP),
        Element::Quiet { is_small, .. } => row(if *is_small { cards::QUIET } else { cards::BARE }),
        Element::Facts(facts) => cards::tall_of_a_fact(measure) * facts.len() as f32,
        Element::Toggled(..) => row(cards::TOGGLED),

        Element::Slab(slab) => afloat::tall_of_a_slab(slab, width, measure),

        Element::Floating(wide, inner) => {
            let around = 2.0 * measure.of(cards::AROUND_A_CARD);
            let within = (measure.of(*wide).min(width) - around).max(1.0);

            tall(inner, within, measure) + around
        }

        Element::Choices(..) => row(switches::TALL),
        Element::Folding(all) => folding::tall_of_the_folding(all, width, measure),
        Element::Gathering(all) => gathering::tall_of_the_gathering(all, width, measure),

        Element::Flowing(gap, all) => {
            let whole = Rect::new(0.0, 0.0, width, 0.0);

            places_of_flowing(*gap, all, whole, measure)
                .iter()
                .map(Rect::bottom)
                .fold(0.0, f32::max)
        }

        Element::Scrolled(..)
        | Element::Framed(_)
        | Element::Parted(_)
        | Element::Halves(_)
        | Element::Prompt(_) => 0.0,

        Element::Answered(answered) => prompts::tall_of_the_answered(answered, width, measure),
        Element::Answer(_) => row(prompts::ANSWER),
        Element::Plane(_) => 0.0,
        Element::Grid(grid) => grid.tall.map_or(0.0, |tall| measure.of(tall)),
        Element::Editor(editor) => match editor.margin.shows_at_most {
            Some(most) => editor::tall_with_a_few_rows(editor, most, width, measure),
            None => editor.tall.map_or(0.0, |tall| measure.of(tall)),
        },
        Element::Low(most, _, inner) => tall(inner, width, measure).min(measure.of(*most)),

        Element::Sideways(_, inner) => {
            let wide = natural_width(inner, width, measure);
            let bar = if wide > width { measure.of(LANE) } else { 0.0 };

            tall(inner, wide, measure) + bar
        }

        Element::Around(room, inner) => {
            let within = (width - measure.of(room.before) - measure.of(room.after)).max(1.0);

            tall(inner, within, measure) + measure.of(room.above) + measure.of(room.below)
        }

        Element::Rows(all) => framed::tall_of_rows(all, ROOMY, width, measure),
        Element::Snug(all) => framed::tall_of_rows(all, SNUG, width, measure),
        Element::Properties(all) => framed::tall_of_rows(all, FACTS, width, measure),
        Element::Offering { .. } => tall_of_a_told_row(row(TOLD_ROW), measure),
        Element::Spot(spot) => framed::tall_of_a_spot(spot, measure),
        Element::Shown(shown) => framed::tall_of_what_is_shown(shown, measure),
        Element::Sample(sample) => samples::tall_of_a_sample(sample, measure),
        Element::Sight(_) => sights::tall_of_a_sight(width, measure),
        Element::Plate(_) => plates::tall_of_a_plate(measure),
        Element::Link(..) => plates::tall_of_a_link(measure),

        Element::Cell(cell) => {
            measure.of(cell.side + BETWEEN + 2.0 * BEFORE_THE_TEXT)
                + 2.0 * line_height(Size::Small, measure)
        }

        Element::Album(album, _) => album.laid(width, measure).tall,
        Element::Photo(_) => measure.of(ROW),

        Element::Many(many) => {
            let (columns, _) = columns_of(many, width, measure);
            let rows = many.count.div_ceil(columns) as f32;
            let between = if many.is_a_table {
                0.0
            } else {
                measure.of(BETWEEN_ITEMS)
            };

            (rows * (tall_of_a_many_row(many.tall, measure) + between) - between).max(0.0)
        }

        Element::Text(text) => line_height(text.size, measure),

        Element::AsTallAs(as_tall, inner) => {
            let usual = measure.of(*as_tall);
            let letters = tall_of_its_letters(inner, measure);

            let base = if letters > usual {
                letters + measure.of(4.0)
            } else {
                usual
            };

            let words = SettingWords::of_a_row(inner, width, measure);
            let beside =
                base + words.taller_for_the_name(measure) + words.taller_for_the_about(measure);

            if words.is_below {
                beside.max(tall(inner, width, measure))
            } else {
                beside
            }
        }

        Element::Words(words) => {
            let (first, second) = lines_of_words(words, measure);

            first + second
        }

        Element::Prose(text) | Element::Centred(text) => {
            let lines = lines_of_prose(text, width, measure);

            line_height(text.size, measure) * lines.len() as f32
        }

        Element::CloseProse(text) => {
            let lines = lines_of_prose(text, width, measure);

            close_line_height(text.size, measure) * lines.len() as f32
        }

        Element::Typing(typing) if typing.icon == Some(Icon::Search) => row(SEARCH),

        Element::Button(_)
        | Element::Sign(_)
        | Element::Slider(..)
        | Element::Track(..)
        | Element::MutedTrack(..)
        | Element::Typing(_)
        | Element::Secret(_)
        | Element::Spinner(_) => row(CONTROL),

        Element::TypedLine(line) => line_height(line.size, measure),
        Element::Pill(_) => row(plates::PILL),
        Element::Item(_) => row(ROW),
        Element::Entry(_) => row(ENTRY),
        Element::Line(_) => row(LINE),
        Element::Heads(heads) => tall_of_the_heads(heads, measure),
        Element::Crumbs(..) | Element::Tools(_) => row(CONTROL),
        Element::Trail(_) => row(ROW),

        Element::Setting {
            name,
            about,
            control,
            ..
        } => {
            let words = SettingWords::of_a_row(element, width, measure);
            let taller = words.taller_for_the_name(measure);

            let told = || {
                tall_of_a_told_row(row(TOLD_ROW), measure)
                    + taller
                    + words.taller_for_the_about(measure)
            };

            if words.is_below {
                let is_plain = about.is_empty()
                    && !matches!(control, Setting::Several { .. } | Setting::Colours { .. });
                let above = if is_plain { row(ROW) + taller } else { told() };

                above + size_below(control, width, measure).1 + measure.of(BEFORE_THE_TEXT)
            } else if about.is_empty()
                && !(name.is_empty() && matches!(control, Setting::Offers(_)))
            {
                row(ROW) + taller
            } else {
                told()
            }
        }

        Element::Filling(_) => 0.0,
        Element::Drawn(Drawn { tall, .. }) => measure.of(*tall),
        Element::Picture(_, side) => measure.of(*side),

        Element::Several(Way::Joined, all) => all
            .iter()
            .zip(laid_joined(all, Rect::new(0.0, 0.0, width, 0.0), measure))
            .map(|(element, rect)| tall(element, rect.width, measure))
            .fold(0.0, f32::max),

        Element::Several(way, all) => {
            let whole = Rect::new(0.0, 0.0, width, 0.0);
            let rects = laid_out(*way, all, whole, measure);

            rects.iter().map(Rect::bottom).fold(0.0, f32::max)
        }

        Element::Card(inner) => {
            let around = 2.0 * measure.of(AROUND);

            tall(inner, (width - around).max(1.0), measure) + around
        }

        Element::AtMost(_, inner) | Element::Middle(inner) => tall(inner, width, measure),
        Element::Page(most, inner) => tall(inner, width.min(measure.of(*most)).round(), measure),
        Element::News(news) => news::tall_of_news(news, width, measure),
        Element::Level(level) => news::tall_of_a_level(level, measure),
        Element::Caption(caption) => news::tall_of_a_caption(caption, measure),
        Element::Waiting(..) => news::tall_of_what_waits(measure),
        Element::Hollow(..) => news::tall_of_nothing(measure),

        Element::Pile(Pile { all, .. }) => {
            let within = |element| {
                news::width_of_a_card(element, measure)
                    .unwrap_or(width)
                    .min(width)
            };
            let between = measure.of(BETWEEN) * all.len().saturating_sub(1) as f32;

            all.iter()
                .map(|element| tall(element, within(element), measure))
                .sum::<f32>()
                + between
        }

        Element::Spread => 0.0,
        Element::Tick(tick) => ticks::tall_of_a_tick(tick, measure),
        Element::Unfolds(..) => row(CONTROL),
        Element::Branch(_, inner) => tall(inner, width, measure),
        Element::Month(_) => measure.of(months::TALL),
        Element::Pad(pad) => measure.of(pad.tall),
        Element::Canvas(canvas) => measure.of(canvas.tall),
        Element::Parting | Element::Rule => measure.of(BETWEEN),
        Element::Edge => measure.of(1.0).max(1.0),
        Element::HeadingOfASide(_) => framed::tall_of_a_heading_of_a_side(measure),
        Element::Fence(_) => row(ROW),
        Element::Bar(all) => tools::tall_of_a_bar(all, width, measure),
        Element::BarButton(button) => tools::side_of_a_button(button, measure),
        Element::Zoom(_) | Element::Closeness(_) => row(CONTROL),
        Element::Progress(_) => measure.of(2.0 * PROGRESS),
        Element::Quick(quick) => quick::tall_of(quick, width, measure),
        Element::Dock(dock) => docked::tall_of(dock, measure),
        Element::Model(model) => docked::tall_of_a_model(model, measure),
        Element::Previews(previews) => previews::tall_of(previews, measure),
        Element::Greeting(greeting) => greeting::tall_of(greeting, width, measure),
        Element::Area(area) => areas::tall_of_an_area(area, width, measure),
        Element::Brought(_, inner) => tall(inner, width, measure),
        Element::Launched(launched) => launched::tall_of(launched, width, measure),
        Element::Segmented(..) | Element::Switcher(..) => row(switches::TALL),
        Element::Footed(all) => footed::tall_of_the_footed(all, width, measure),

        Element::Wrapped(most, least, all) => {
            let whole = Rect::new(0.0, 0.0, width, 0.0);
            let places = places_of_wrapped((*most, *least), all, whole, measure);

            places.iter().map(Rect::bottom).fold(0.0, f32::max)
        }
    }
}

fn places_of_wrapped<M>(
    (most, least): (usize, f32),
    all: &[Element<M>],
    within: Rect,
    measure: &Measure,
) -> Vec<Rect> {
    let between = measure.of(BETWEEN);
    let fit = ((within.width + between) / (measure.of(least) + between)).floor() as usize;
    let columns = fit.clamp(1, most.max(1));

    let wide = ((within.width - between * (columns - 1) as f32) / columns as f32).floor();

    let taken = (wide + between) * columns as f32 - between;
    let spare = (within.width - taken).clamp(0.0, columns as f32);

    let mut top = within.y;

    all.chunks(columns)
        .flat_map(|row| {
            let tallest = row
                .iter()
                .map(|element| tall(element, wide, measure))
                .fold(0.0, f32::max);
            let above = top;

            top += tallest + between;

            row.iter().enumerate().map(move |(column, _)| {
                let before = (spare * column as f32 / (columns - 1).max(1) as f32).round();

                Rect::new(
                    within.x + (wide + between) * column as f32 + before,
                    above,
                    wide,
                    tallest,
                )
            })
        })
        .collect()
}

fn laid_out<M>(way: Way, all: &[Element<M>], within: Rect, measure: &Measure) -> Vec<Rect> {
    match way {
        Way::Across => laid_across(
            all,
            within,
            measure,
            (Across::InTheMiddle, gaps(all, measure)),
        ),
        Way::Beside => laid_across(all, within, measure, (Across::AtTheTop, gaps(all, measure))),
        Way::Fitted => laid_across(
            all,
            within,
            measure,
            (Across::WordsGiveWay, gaps(all, measure)),
        ),

        Way::Apart(gap) => {
            let gaps = (0..all.len())
                .map(|place| measure.of(if place == 0 { 0.0 } else { f32::from(gap) }))
                .collect();

            laid_across(all, within, measure, (Across::InTheMiddle, gaps))
        }

        Way::Titled(gap) => laid_as_a_title(all, within, gap, measure),

        Way::Down => laid_down(all, within, measure, gaps(all, measure)),
        Way::Flush => laid_down(all, within, measure, vec![0.0; all.len()]),
        Way::Joined => laid_joined(all, within, measure),

        Way::Close => {
            let gaps = (0..all.len())
                .map(|place| measure.of(if place == 0 { 0.0 } else { BETWEEN_ITEMS }))
                .collect();

            laid_down(all, within, measure, gaps)
        }
    }
}

fn gaps<M>(all: &[Element<M>], measure: &Measure) -> Vec<f32> {
    let before = std::iter::once(None).chain(all.iter().map(Some));

    before
        .zip(all)
        .map(|(before, element)| match before {
            None => 0.0,
            Some(before) if is_an_entry(before) && is_an_entry(element) => 0.0,
            Some(before) if is_a_spot(before) && is_a_spot(element) => 0.0,
            Some(before) if is_the_heading_of_a_side(before) => 0.0,
            Some(_) if is_the_heading_of_a_side(element) => 0.0,

            Some(before)
                if (is_an_item(before) && is_an_item(element))
                    || (is_a_sign(before) && is_a_sign(element)) =>
            {
                measure.of(BETWEEN_ITEMS)
            }

            Some(_) => measure.of(BETWEEN),
        })
        .collect()
}

pub fn columns_within(width: f32, wide: f32, measure: &Measure) -> usize {
    let between = measure.of(BETWEEN_ITEMS);

    ((width + between) / (measure.of(wide) + between))
        .floor()
        .max(1.0) as usize
}

fn columns_of<M>(many: &Many<M>, width: f32, measure: &Measure) -> (usize, f32) {
    let between = measure.of(BETWEEN_ITEMS);
    let count = many
        .wide
        .map_or(1, |wide| columns_within(width, wide, measure));
    let columns = count as f32;

    (
        count,
        ((width - between * (columns - 1.0)) / columns).max(1.0),
    )
}

fn is_the_heading_of_a_side<M>(element: &Element<M>) -> bool {
    matches!(element.bare(), Element::HeadingOfASide(_))
}

const fn side_of<M>(sign: &Sign<M>) -> f32 {
    const OF_A_PICTURE: f32 = 18.0;

    if sign.picture.is_some() {
        OF_A_PICTURE
    } else {
        ICON
    }
}

fn tall_unscrolled<M>(element: &Element<M>, width: f32, measure: &Measure) -> Option<f32> {
    match element.bare() {
        Element::Framed(_)
        | Element::Parted(_)
        | Element::Halves(_)
        | Element::Prompt(_)
        | Element::Canvas(_) => None,

        Element::Launched(launched) if launched::is_laid_by_its_leaf(launched) => None,

        Element::Answered(answered) => {
            let within = (width - 2.0 * measure.of(prompts::AROUND_THE_BODY)).max(1.0);
            let body = tall_unscrolled(&answered.body, within, measure)?;

            Some(body.ceil() + prompts::tall_around_the_body(answered, width, measure))
        }

        Element::Scrolled(_, inner) => tall_unscrolled(inner, width, measure),

        Element::Launched(launched) if let Launched::Single(inner) = &**launched => {
            tall_unscrolled(inner, width, measure)
        }

        Element::Launched(launched) if matches!(**launched, Launched::Nothing(..)) => {
            Some(tall(element, width, measure))
        }

        Element::Quick(quick) => match quick.page() {
            Some(page) => tall_unscrolled(page, width, measure),
            None => Some(quick::tall_of(quick, width, measure)),
        },

        Element::Several(way @ (Way::Down | Way::Close), all) if all.iter().any(stretches) => {
            let between: f32 = match way {
                Way::Down => gaps(all, measure).iter().sum(),
                _ => measure.of(BETWEEN_ITEMS) * all.len().saturating_sub(1) as f32,
            };

            all.iter()
                .map(|element| tall_unscrolled(element, width, measure))
                .sum::<Option<f32>>()
                .map(|tall| tall + between)
        }

        bare if stretches(bare) => None,
        bare => Some(tall(bare, width, measure)),
    }
}

pub fn stretches<M>(element: &Element<M>) -> bool {
    if let Element::Paged(paged) = element {
        return stretches(&paged.inner) || ends_with_free_room(&paged.inner);
    }

    match element.bare() {
        Element::Scrolled(..)
        | Element::Framed(_)
        | Element::Parted(_)
        | Element::Prompt(_)
        | Element::Halves(_)
        | Element::Filling(_)
        | Element::Canvas(_)
        | Element::Plane(_) => true,

        Element::Answered(answered) => stretches(&answered.body),

        Element::Grid(grid) => grid.tall.is_none(),
        Element::Editor(editor) => editor.tall.is_none() && editor.margin.shows_at_most.is_none(),
        Element::Several(_, all) => all.iter().any(stretches),

        Element::AtMost(_, inner)
        | Element::AsTallAs(_, inner)
        | Element::Page(_, inner)
        | Element::Middle(inner)
        | Element::Ruled(_, inner)
        | Element::Around(_, inner) => stretches(inner),

        Element::Area(area) => stretches(&area.inner),
        Element::Launched(launched) => launched::reaches_to_the_foot(launched),
        Element::Quick(quick) => quick.page().is_some_and(stretches),

        _ => false,
    }
}

fn ends_with_free_room<M>(element: &Element<M>) -> bool {
    matches!(element.bare(), Element::Several(_, all) if matches!(all.last(), Some(Element::Spread)))
}

fn takes_what_is_left<M>(element: &Element<M>) -> bool {
    matches!(element.bare(), Element::Spread) || stretches(element)
}

fn is_an_item<M>(element: &Element<M>) -> bool {
    match element.bare() {
        Element::Middle(inner) => is_an_item(inner),
        Element::Item(_) | Element::Entry(_) | Element::Spot(_) | Element::Plate(_) => true,
        Element::AtMost(_, inner) => is_an_item(inner),
        _ => false,
    }
}

fn ground_of_a_card(wear: &Wear) -> Rgb {
    mixed(wear.ground, wear.raised, 0.6)
}

fn comes_before(tile: Rect, (x, y): (f32, f32)) -> bool {
    tile.bottom() <= y || tile.y <= y && tile.x + tile.width / 2.0 < x
}

fn lies_within(rect: Rect, within: Rect) -> bool {
    let middle = rect.x + rect.width / 2.0;

    middle >= within.x && middle <= within.right()
}

fn is_in_one_row(one: Rect, other: Rect) -> bool {
    let shared = one.bottom().min(other.bottom()) - one.y.max(other.y);

    shared > one.height.min(other.height) / 2.0
}

fn is_an_entry<M>(element: &Element<M>) -> bool {
    matches!(element.bare(), Element::Entry(_))
}

fn is_a_spot<M>(element: &Element<M>) -> bool {
    matches!(element.bare(), Element::Spot(_))
}

fn is_a_sign<M>(element: &Element<M>) -> bool {
    match element.bare() {
        Element::Middle(inner) => is_a_sign(inner),
        bare => matches!(bare, Element::Sign(_) | Element::Quiet { .. }),
    }
}

fn most_of<M>(element: &Element<M>, measure: &Measure) -> Option<f32> {
    match element.bare() {
        Element::AtMost(most, inner) => {
            let most = measure.of(*most);

            Some(match inner.bare() {
                Element::Segmented(choices, _) => most.min(wide_of_pages(
                    choices.iter().map(|choice| choice.text.as_str()),
                    measure,
                )),

                _ => most,
            })
        }

        _ => None,
    }
}

fn laid_joined<M>(all: &[Element<M>], within: Rect, measure: &Measure) -> Vec<Rect> {
    let wanted: Vec<f32> = all.iter().map(|element| wide(element, measure)).collect();
    let known: f32 = wanted.iter().filter(|wide| **wide < f32::MAX).sum();
    let stretched = wanted.iter().filter(|wide| **wide >= f32::MAX).count();

    let share = (within.width - known).max(0.0) / stretched.max(1) as f32;
    let mut left = within.x;

    wanted
        .into_iter()
        .map(|wide| {
            let begins = left.round();

            left += if wide >= f32::MAX { share } else { wide };
            Rect::new(begins, within.y, left.round() - begins, within.height)
        })
        .collect()
}

fn is_words<M>(element: &Element<M>) -> bool {
    matches!(element.bare(), Element::Text(_))
}

fn widest_words_where_they_give_way<M>(
    all: &[Element<M>],
    wanted: &[f32],
    over: f32,
) -> Option<f32> {
    let mut words: Vec<f32> = all
        .iter()
        .zip(wanted)
        .filter(|(element, wide)| is_words(element) && **wide < f32::MAX)
        .map(|(_, wide)| *wide)
        .collect();

    let left: f32 = words.iter().sum::<f32>() - over;

    if over <= 0.0 || left <= 0.0 {
        return None;
    }

    words.sort_by(f32::total_cmp);

    let mut narrower = 0.0;

    for (place, wide) in words.iter().enumerate() {
        let sharing = (words.len() - place) as f32;

        if narrower + wide * sharing >= left {
            return Some((left - narrower) / sharing);
        }

        narrower += wide;
    }

    None
}

fn laid_across<M>(
    all: &[Element<M>],
    within: Rect,
    measure: &Measure,
    (placed, gaps): (Across, Vec<f32>),
) -> Vec<Rect> {
    let room = (within.width - gaps.iter().sum::<f32>()).max(0.0);

    let wanted: Vec<f32> = all.iter().map(|element| wide(element, measure)).collect();
    let known: f32 = wanted.iter().filter(|wide| **wide < f32::MAX).sum();
    let most: Vec<Option<f32>> = all
        .iter()
        .zip(&wanted)
        .map(|(element, wide)| most_of(element, measure).filter(|_| *wide >= f32::MAX))
        .collect();
    let stretched = wanted.iter().filter(|wide| **wide >= f32::MAX).count();
    let bounded = most.iter().flatten().count();

    let spare = (room - known).max(0.0);
    let of_the_bounded = spare / bounded.max(1) as f32;
    let taken: f32 = most
        .iter()
        .flatten()
        .map(|most| most.min(of_the_bounded))
        .sum();

    let share = (spare - taken) / (stretched - bounded).max(1) as f32;
    let shrunk = (room / known.max(1.0)).min(1.0);
    let widest_words = (placed == Across::WordsGiveWay)
        .then(|| widest_words_where_they_give_way(all, &wanted, known - room))
        .flatten();

    let widths: Vec<f32> = all
        .iter()
        .zip(wanted)
        .zip(most)
        .map(|((element, wide), most)| {
            if let Some(most) = most {
                most.min(of_the_bounded)
            } else if wide >= f32::MAX {
                share
            } else {
                match widest_words {
                    Some(widest) if is_words(element) => wide.min(widest),
                    Some(_) => wide,
                    None => wide * shrunk,
                }
            }
        })
        .collect();
    let talls: Vec<f32> = all
        .iter()
        .zip(&widths)
        .map(|(element, width)| tall(element, *width, measure))
        .collect();
    let is_stretched = all.iter().any(stretches);

    let tallest = if is_stretched {
        within.height
    } else {
        talls.iter().copied().fold(0.0, f32::max)
    };

    let mut left = within.x;

    widths
        .into_iter()
        .zip(talls)
        .zip(gaps)
        .map(|((width, tall), gap)| {
            let tall = if is_stretched { tallest } else { tall };

            left += gap;

            let above = if placed == Across::AtTheTop {
                0.0
            } else {
                (tallest - tall) / 2.0
            };
            let rect = Rect::new(
                left.round(),
                (within.y + above).round(),
                width.round(),
                tall,
            );

            left += width;
            rect
        })
        .collect()
}

fn laid_as_a_title<M>(all: &[Element<M>], within: Rect, gap: u16, measure: &Measure) -> Vec<Rect> {
    const BELOW_A_TITLE: f32 = 6.0;

    let title = |element: &Element<M>| match element.bare() {
        Element::Prose(text) => Some(text.clone()),
        _ => None,
    };
    let in_one_line: f32 = all
        .iter()
        .map(|element| match title(element) {
            Some(text) => measure.width_as(text.size, text.is_bold, &text.text).ceil(),
            None => wide(element, measure),
        })
        .chain([measure.of(f32::from(gap)) * all.len().saturating_sub(1) as f32])
        .sum();

    let (beside, below) = match all.split_last() {
        Some((last, before)) if in_one_line > within.width && title(last).is_none() => {
            (before, Some(last))
        }

        _ => (all, None),
    };

    let mut rects = laid_out(Way::Apart(gap), beside, within, measure);

    let titled = beside
        .iter()
        .zip(&rects)
        .find_map(|(element, rect)| title(element).map(|text| (*rect, text)));
    let Some((title_at, text)) = titled else {
        return rects;
    };

    let middle = title_at.y + line_height(text.size, measure) / 2.0;

    for (element, rect) in beside.iter().zip(&mut rects) {
        if title(element).is_none() {
            rect.y = (middle - rect.height / 2.0).round().max(within.y);
        }
    }

    if let Some(last) = below {
        let bottom = rects.iter().map(Rect::bottom).fold(within.y, f32::max);
        let width = wide(last, measure).min(within.right() - title_at.x);

        rects.push(Rect::new(
            title_at.x,
            (bottom + measure.of(BELOW_A_TITLE)).round(),
            width,
            tall(last, width, measure),
        ));
    }

    rects
}

fn laid_down<M>(all: &[Element<M>], within: Rect, measure: &Measure, gaps: Vec<f32>) -> Vec<Rect> {
    let sizes: Vec<(f32, f32)> = all
        .iter()
        .map(|element| {
            let wanted = wide(element, measure);
            let most = most_of(element, measure).unwrap_or(f32::MAX);

            let width = wanted.min(within.width).min(most);

            (width, tall(element, width, measure))
        })
        .collect();
    let taken: f32 = sizes.iter().map(|(_, tall)| tall).chain(&gaps).sum();
    let spreads = all
        .iter()
        .filter(|element| takes_what_is_left(element))
        .count();

    let share = (within.height - taken).max(0.0) / spreads.max(1) as f32;
    let mut top = within.y;

    all.iter()
        .zip(sizes)
        .zip(gaps)
        .map(|((element, (width, tall)), between)| {
            let height = if takes_what_is_left(element) {
                share.floor() + tall
            } else {
                tall
            };
            let rect = Rect::new(within.x, top + between, width, height);

            top = rect.bottom();
            rect
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::{collections::HashMap, rc::Rc};

    use vde_theme::{Appearance, Theme, Wear};
    use vde_widgets::{Icon, Measure, Moving, Rect, Ruler, Shape, Size, Sketch, Tint};

    use super::{Deed, Look, Page, Target, in_two_lines, laid_out, lines_of_prose, who_of_an_area};
    use crate::{
        element::{
            Afloat, Area, Choice, Drawn, Element, Fold, Folded, Gathered, Ground, Item, Parted,
            Setting, Text, Tone, Typing, Way,
        },
        in_a_card::{self, CardRow},
        launched::{AppTile, Evenly, Launched, Leafed},
    };

    const VIEW: Rect = Rect::new(0.0, 40.0, 400.0, 200.0);

    fn page(root: &Element<u8>, scrolled: f32) -> Page<u8> {
        page_within(root, VIEW, scrolled)
    }

    fn page_as_wide_as(root: &Element<u8>, width: f32) -> Page<u8> {
        page_within(root, Rect { width, ..VIEW }, 0.0)
    }

    pub(super) fn page_within(root: &Element<u8>, view: Rect, scrolled: f32) -> Page<u8> {
        drawn_within(root, view, scrolled).0
    }

    fn button_of(root: &Element<u8>) -> Rect {
        let page = page(root, 0.0);

        page.targets
            .iter()
            .find(|target| matches!(target.deed, Deed::Say(7)))
            .map(|target| target.rect)
            .unwrap()
    }

    fn title_laid_within(width: f32, name: &str, has_a_button: bool) -> Vec<Rect> {
        let measure = Measure::like(1.0, 8.0, 17.0);
        let parts = [
            Element::icon(Icon::Back, Some(1)),
            Element::wrapped_title(name),
        ]
        .into_iter()
        .chain(has_a_button.then(|| Element::button("Show", 7)))
        .collect::<Vec<_>>();

        laid_out(
            Way::Titled(8),
            &parts,
            Rect::new(0.0, 0.0, width, 0.0),
            &measure,
        )
    }

    #[test]
    fn a_title_with_room_stands_in_one_line_with_its_button_at_the_end() {
        let laid = title_laid_within(400.0, "Sticks and triggers", true);

        assert_eq!(laid[2].right(), 400.0);
        assert!(laid[2].y < laid[1].bottom());
        assert!(laid[1].right() <= laid[2].x);
    }

    #[test]
    fn a_button_that_leaves_no_room_for_the_title_goes_below_it() {
        let alone = title_laid_within(220.0, "Sticks and triggers", false);
        let laid = title_laid_within(220.0, "Sticks and triggers", true);

        assert_eq!(laid[1], alone[1]);
        assert_eq!(laid[2].x, laid[1].x);
        assert!(laid[2].y >= laid[1].bottom());
        assert!(laid[2].right() <= 220.0);
    }

    #[test]
    fn a_title_longer_than_its_line_wraps_and_the_way_back_stays_at_its_first_line() {
        let short = title_laid_within(140.0, "Sticks", false);
        let long = title_laid_within(140.0, "Sticks and triggers", false);

        assert!(long[1].height > short[1].height);
        assert_eq!(long[0], short[0]);
        assert!(long[1].right() <= 140.0);
    }

    fn row_with_a_button(words: Vec<Element<u8>>) -> Element<u8> {
        let words = Area::of("words", Element::Several(Way::Flush, words)).into();

        Element::row(vec![words, Element::button("Show", 7)])
    }

    #[test]
    fn a_button_at_the_end_of_a_card_has_the_same_gap_at_its_side_above_and_below() {
        let one_line = || vec![Element::text("Window")];
        let two_lines = || vec![Element::text("Window"), Element::text("Desktop 1")];

        for (ground, across, down, words) in [
            (Ground::Card, 14.0, 4.0, one_line()),
            (Ground::Strip, 12.0, 4.0, one_line()),
            (Ground::Warning, 14.0, 8.0, two_lines()),
            (Ground::Well, 6.0, 8.0, two_lines()),
        ] {
            let card: Element<u8> = Area {
                ground,
                around: (across, down),
                ..Area::of("card", row_with_a_button(words))
            }
            .into();

            let height = super::tall(&card, VIEW.width, &Measure::like(1.0, 8.0, 17.0));
            let button = button_of(&Element::stacked(vec![card]));

            let above = button.y - VIEW.y;
            let below = VIEW.y + height - button.bottom();
            let beside = VIEW.right() - button.right();

            assert_eq!((above, below), (beside, beside), "{ground:?}");
        }
    }

    #[test]
    fn a_row_that_fills_a_card_gives_its_button_the_same_gaps_as_a_card_of_its_own() {
        let row = Area {
            around: (14.0, 3.0),
            least: 36.0,
            ..Area::of("row", row_with_a_button(vec![Element::text("Window")]))
        };
        let card = |around| {
            let card = Area {
                ground: Ground::Card,
                around,
                ..Area::of("card", Element::stacked(vec![row.clone().into()]))
            };

            Element::stacked(vec![card.into()])
        };

        assert_eq!(
            VIEW.right() - button_of(&card((0.0, 0.0))).right(),
            button_of(&card((0.0, 0.0))).y - VIEW.y
        );
        assert_eq!(
            VIEW.right() - button_of(&card((5.0, 0.0))).right(),
            5.0 + 14.0
        );
    }

    #[test]
    fn a_sign_lies_in_the_middle_of_its_row_whatever_the_height_of_the_words_beside_it() {
        let sign = Element::Drawn(Drawn {
            wide: Some(16.0),
            tall: 16.0,
            draw: Rc::new(|rect, on| on.fill(rect, on.wear.danger, 0.0)),
        });
        let row: Element<u8> = Area {
            least: 34.0,
            ..Area::of("row", Element::row(vec![sign, Element::text("Services")]))
        }
        .into();

        let drawn = shapes_of(&Element::stacked(vec![row]))
            .into_iter()
            .find_map(|shape| match shape {
                Shape::Fill { rect, .. } if rect.height == 16.0 => Some(rect),
                _ => None,
            })
            .unwrap();

        assert_eq!(drawn.y - VIEW.y, 9.0);
    }

    #[test]
    fn tiles_beside_one_another_end_where_everything_else_on_their_page_does() {
        let measure = Measure::like(1.0, 8.0, 17.0);
        let all: Vec<Element<u8>> = (0..4).map(|_| Element::text("Tile")).collect();

        for width in 600..640 {
            let within = Rect::new(16.0, 0.0, width as f32, 0.0);
            let places = super::places_of_wrapped((4, 100.0), &all, within, &measure);
            let apart = |place: usize| places[place + 1].x - places[place].right();

            assert_eq!(places[3].right(), within.right());
            assert!((0..3).all(|place| (10.0..=11.0).contains(&apart(place))));
        }
    }

    #[test]
    fn options_side_by_side_end_with_their_row() {
        let choice = |text: &str| Choice {
            text: text.to_owned(),
            tone: Tone::Plain,
            means: 7,
        };
        let options = Element::Segmented(vec![choice("User"), choice("System")], Some(0));
        let title = Area::of("title", Element::title("Services")).into();

        let root = Element::row(vec![title, Element::at_most(300.0, options)]);

        let page = page(&root, 0.0);
        let options = page
            .targets
            .iter()
            .find(|target| matches!(target.deed, Deed::Choose { .. }))
            .unwrap();

        assert!(options.rect.width < 300.0);
        assert_eq!(options.rect.right(), VIEW.right());
    }

    #[test]
    fn a_card_afloat_that_is_too_wide_keeps_the_same_gap_on_both_sides() {
        let card = Element::Floating(900.0, Box::new(Element::button("Find", 7)));
        let root = Element::Spread.under(vec![Afloat {
            place: Rc::new(|over, (width, _), _| (over.right() - width - 16.0, over.y)),
            inner: card,
        }]);

        let card = shapes_of(&root)
            .into_iter()
            .find_map(|shape| match shape {
                Shape::Mainland(rect) => Some(rect),
                _ => None,
            })
            .unwrap();

        assert_eq!((card.x - VIEW.x, VIEW.right() - card.right()), (8.0, 8.0));
    }

    #[test]
    fn a_shortcut_that_is_waited_for_leaves_the_sign_before_it_alone() {
        let root = Element::setting(
            "Copy",
            "",
            Setting::Chords {
                chords: Vec::new(),
                struck: Rc::new(|_| 1),
            },
            Some(2),
        );
        let (page, _) = drawn_within(&root, VIEW, 0.0);
        let strikes = |target: &&Target<u8>| matches!(target.deed, Deed::Strike(_));

        let who = page.targets.iter().find(strikes).unwrap().who;

        let (page, shapes) = drawn_while((&root, VIEW, 0.0), Some(who));
        let undo = page.targets.iter().find(|target| !strikes(target)).unwrap();
        let accent = Tint::solid(Wear::of(Theme::of(Appearance::Dark)).accent);

        let waited = shapes.iter().find_map(|shape| match shape {
            Shape::Fill { rect, tint, .. } if *tint == accent => Some(*rect),
            _ => None,
        });

        assert!(undo.rect.right() <= waited.unwrap().x);
    }

    #[test]
    fn a_head_rises_only_above_a_number_that_is_told() {
        let head = |text: &str, total: Option<&str>| crate::Head {
            text: text.to_owned(),
            wide: total.map(|_| 90.0),
            is_at_the_end: total.is_some(),
            is_falling: None,
            total: total.map(str::to_owned),
            total_tone: Tone::Plain,
            inset: 0.0,
            means: 1,
            resized: None,
            menu: None,
        };
        let tops = |total| {
            let heads = Element::Heads(vec![head("Name", None), head("Size", Some(total))]);
            let shapes = shapes_of(&heads);

            ["Name", "Size"].map(|name| {
                shapes.iter().find_map(|shape| match shape {
                    Shape::Text { y, text, .. } if text.as_str() == name => Some(*y),
                    _ => None,
                })
            })
        };

        let [name, size] = tops("834 B");

        assert!(size < name);

        let [name_alone, size_alone] = tops("");

        assert_eq!(name_alone, name);
        assert_eq!(size_alone, name);
    }

    fn shapes_of(root: &Element<u8>) -> Vec<Shape> {
        drawn_within(root, VIEW, 0.0).1
    }

    fn drawn_within(root: &Element<u8>, view: Rect, scrolled: f32) -> (Page<u8>, Vec<Shape>) {
        drawn_while((root, view, scrolled), None)
    }

    fn drawn_while(
        (root, view, scrolled): (&Element<u8>, Rect, f32),
        striking: Option<u64>,
    ) -> (Page<u8>, Vec<Shape>) {
        let measure = Measure::like(1.0, 8.0, 17.0);

        drawn_at_measure((root, view, scrolled), striking, &measure)
    }

    fn drawn_at_measure(
        (root, view, scrolled): (&Element<u8>, Rect, f32),
        striking: Option<u64>,
        measure: &Measure,
    ) -> (Page<u8>, Vec<Shape>) {
        let wear = Wear::of(Theme::of(Appearance::Dark));

        let mut sketch = Sketch::new(&wear, measure);

        let page = Page::drawn(
            root,
            view,
            scrolled,
            &Look {
                around: (0.0, 0.0),
                is_in_the_middle: false,
                is_a_list: false,
                pointed: None,
                focused: None,
                is_led_by_keys: false,
                held: None,
                slid: None,
                striking,
                fields: &HashMap::new(),
                editors: &HashMap::new(),
                rows: &crate::editor::KeptRows::default(),
                regions: &HashMap::new(),
                turned: &HashMap::new(),
                canvases: &HashMap::new(),
                flight: None,
                band: None,
                widened: None,
                lower_edge: None,
                joined: None,
                is_of_the_bar: false,
                hung: None,
                landing: None,
                shuffled: None,
                raised: None,
                bar_held: None,
                hovered: None,
                copied: None,
                swiped: None,
                lifted: None,
                takes_a_card: None,
                slides: 0.0,
                pages_come_from: 0.0,
                is_adrift: false,
                shows_live_windows: false,
                peeked: None,
                previewed: None,
                marked: None,
                is_heard: false,
            },
            &mut sketch,
        );

        (page, sketch.shapes)
    }

    #[test]
    fn a_page_is_as_wide_as_can_be_read_and_lies_in_the_middle_of_what_is_wider() {
        let root = Element::page_as_wide_as(300.0, Element::button("Save", 1));
        let within = |width| page_as_wide_as(&root, width).targets[0].rect;
        let (narrow, wide) = (within(260.0), within(1000.0));

        assert_eq!(narrow.x, 0.0);
        assert_eq!(wide.x, 350.0);
        assert_eq!(wide.y, narrow.y);
    }

    fn fold(key: &str, place: u8, shows: Option<Vec<Folded<u8>>>) -> Fold<u8> {
        Fold {
            key: key.to_owned(),
            icon: Icon::Window,
            picture: None,
            name: key.to_owned(),
            aside: String::new(),
            warning: String::new(),
            about: "Desktop 2".to_owned(),
            switch: format!("Use the rule for {key}"),
            is_on: true,
            means: place,
            turned: 100 + place,
            carried: Rc::new(move |_| 200 + place),
            menu: None,
            shows,
        }
    }

    fn said_by(page: &Page<u8>) -> Vec<(u8, Rect)> {
        page.targets
            .iter()
            .filter_map(|target| match target.deed {
                Deed::Say(means) => Some((means, target.rect)),
                _ => None,
            })
            .collect()
    }

    fn gathering(open: Option<usize>) -> Element<u8> {
        let row = |key: String, means: u8| {
            Element::from(Area {
                least: 40.0,
                means: Some(means),
                ..Area::of(key, Element::text("row"))
            })
        };

        Element::Gathering(
            (0..3_usize)
                .map(|place| Gathered {
                    key: place.to_string(),
                    head: row(place.to_string(), place as u8),
                    below: (open == Some(place))
                        .then(|| vec![("below".to_owned(), row("below".to_owned(), 9))]),
                })
                .collect(),
        )
    }

    #[test]
    fn gathered_rows_lie_in_one_card_and_the_open_one_holds_what_lies_below_it() {
        let tops = |open| {
            said_by(&page(&gathering(open), 0.0))
                .into_iter()
                .map(|(means, rect)| (means, rect.y - VIEW.y))
                .collect::<Vec<_>>()
        };

        assert_eq!(tops(None), [(0, 0.0), (1, 40.0), (2, 80.0)]);
        assert_eq!(tops(Some(1)), [(0, 0.0), (1, 48.0), (9, 88.0), (2, 136.0)]);
    }

    #[test]
    fn what_opens_or_leaves_among_gathered_rows_moves_the_others_by_springs() {
        let lies_at = |element: &Element<u8>| {
            shapes_of(element)
                .into_iter()
                .filter_map(|shape| match shape {
                    Shape::Moving(Moving::Enter(coming)) => Some((coming.who, coming.at)),
                    _ => None,
                })
                .collect::<HashMap<_, _>>()
        };
        let Element::Gathering(mut left) = gathering(None) else {
            unreachable!()
        };

        left.remove(0);

        let all = lies_at(&gathering(None));
        let without = lies_at(&Element::Gathering(left));

        let moved = without
            .iter()
            .filter(|(who, at)| all.get(who).is_some_and(|before| before != *at))
            .count();

        assert_eq!(moved, 2);
    }

    fn folding(open: Option<usize>) -> Element<u8> {
        let parts = || {
            vec![
                Folded::Band("What they get".to_owned()),
                Folded::Row {
                    name: "Stays on top".to_owned(),
                    control: Box::new(Element::Setting {
                        name: String::new(),
                        about: String::new(),
                        control: Setting::Switch {
                            is_on: true,
                            turned: 9,
                        },
                        before: None,
                    }),
                    end: None,
                },
            ]
        };

        Element::Folding(
            ["One", "Two", "Three"]
                .into_iter()
                .enumerate()
                .map(|(place, key)| fold(key, place as u8, (open == Some(place)).then(parts)))
                .collect(),
        )
    }

    fn row_in_a_card(key: &str, means: u8, end: Option<u8>) -> Element<u8> {
        let end = end.map(|means| Element::icon(Icon::Trash, Some(means)));
        let parts = [in_a_card::words(key, "")].into_iter().chain(end).collect();

        CardRow {
            means: Some(means),
            ..CardRow::of(key, parts)
        }
        .view()
    }

    #[test]
    fn rows_in_a_card_lie_one_below_another_and_what_stands_at_their_end_is_pressed_alone() {
        let card = in_a_card::card(
            "devices",
            vec![
                row_in_a_card("One", 1, Some(9)),
                row_in_a_card("Two", 2, None),
            ],
        );
        let said = said_by(&page(&card, 0.0));
        let of = |means: u8| said.iter().find(|(said, _)| *said == means).unwrap().1;
        let (first, second, end) = (of(1), of(2), of(9));

        assert!((first.height - 38.0).abs() < 0.5 && (second.height - 38.0).abs() < 0.5);
        assert!((second.y - first.bottom()).abs() < 0.5);
        assert!(first.x > VIEW.x && first.right() < VIEW.right());
        assert!(end.x > first.x && end.right() < first.right());
    }

    #[test]
    fn folded_rows_lie_in_one_card_and_the_open_one_keeps_its_place_in_it() {
        let closed = said_by(&page(&folding(None), 0.0));
        let open = said_by(&page(&folding(Some(1)), 0.0));
        let tops = |said: &[(u8, Rect)]| {
            said.iter()
                .filter(|(means, _)| *means < 9)
                .map(|(means, rect)| (*means, rect.y - VIEW.y))
                .collect::<Vec<_>>()
        };
        let row = closed[0].1.height;

        let around = 5.0;

        assert_eq!(
            tops(&closed),
            [(0, around), (1, around + row), (2, around + 2.0 * row)]
        );

        let foot = 8.0;
        let below = open.iter().find(|(means, _)| *means == 2).unwrap().1.y;
        let switch = open.iter().find(|(means, _)| *means == 9).unwrap().1;

        assert_eq!(tops(&open)[1], (1, around + row));
        assert!(switch.y > VIEW.y + 2.0 * row + around);
        assert!(below >= switch.bottom() + foot);
    }

    #[test]
    fn a_folded_row_opens_at_a_press_and_its_switch_is_passed_by_keys() {
        let page = page(&folding(None), 0.0);
        let switches: Vec<u8> = page
            .targets
            .iter()
            .filter(|target| target.is_passed_by_keys)
            .filter_map(|target| match target.deed {
                Deed::Say(means) => Some(means),
                _ => None,
            })
            .collect();
        let rows: Vec<u64> = page
            .targets
            .iter()
            .filter(|target| target.shuffled.is_some())
            .map(|target| target.who)
            .collect();

        assert_eq!(switches, [100, 101, 102]);
        assert_eq!(rows, ["One", "Two", "Three"].map(who_of_an_area));
    }

    #[test]
    fn a_folded_row_that_is_dragged_takes_the_place_of_the_row_it_passes() {
        let page = page(&folding(None), 0.0);
        let row = said_by(&page)[0].1;
        let first = who_of_an_area("One");

        let at = |rows: f32| (row.x + 1.0, row.y + rows * row.height);
        let among = page.of(first).unwrap().among;

        assert_eq!(page.place_in_the_order(first, among, at(0.4)), 0);
        assert_eq!(page.place_in_the_order(first, among, at(1.6)), 1);
        assert_eq!(page.place_in_the_order(first, among, at(2.6)), 2);
    }

    #[test]
    fn what_flows_goes_on_the_next_line_and_what_follows_a_spread_ends_it() {
        let chip = |text: &str| Element::button(text, 1);
        let flowing = Element::Flowing(
            6.0,
            vec![
                chip("Desktop"),
                chip("Stays on top"),
                Element::Spread,
                chip("Bin"),
            ],
        );
        let wide = page_as_wide_as(&flowing, 800.0);
        let narrow = page_as_wide_as(&flowing, 180.0);
        let at = |page: &Page<u8>| {
            page.targets
                .iter()
                .map(|target| target.rect)
                .collect::<Vec<_>>()
        };

        let (wide, narrow) = (at(&wide), at(&narrow));

        assert_eq!(wide[2].right(), 800.0);
        assert_eq!(wide[0].y, wide[1].y);
        assert!(narrow[1].y > narrow[0].bottom());
        assert!(narrow.iter().all(|rect| rect.right() <= 180.0));
    }

    #[test]
    fn what_a_switch_does_is_told_in_full_on_as_many_lines_as_it_needs() {
        let about = "Takes longer, but old files cannot be recovered afterwards by anybody";
        let root = Element::column(vec![
            Element::setting(
                "Overwrite existing data",
                about,
                Setting::Switch {
                    is_on: false,
                    turned: 1,
                },
                None,
            ),
            Element::button("Next", 2),
        ]);
        let next_at = |width| page_as_wide_as(&root, width).targets[1].rect.y;
        let (wide, narrow) = (next_at(900.0), next_at(300.0));

        assert!(narrow > wide, "{narrow} {wide}");
        assert_eq!(wide, next_at(700.0));
    }

    #[test]
    fn a_long_choice_among_short_ones_is_as_wide_as_its_name_needs() {
        let names = ["Off", "Noise cancellation", "Transparency", "Adaptive"];
        let options = names.map(|name| (name.to_owned(), false, 1)).to_vec();
        let root = Element::column(vec![Element::setting(
            "Press and hold",
            "",
            Setting::Several { options },
            None,
        )]);
        let one = |name: &str| {
            let options = vec![(name.to_owned(), false, 1)];
            let alone = Element::column(vec![Element::setting(
                "Press and hold",
                "",
                Setting::Several { options },
                None,
            )]);

            page_as_wide_as(&alone, 900.0).targets[0].rect.width
        };
        let widest = one("Noise cancellation");

        for width in [900.0, 640.0, 300.0] {
            let page = page_as_wide_as(&root, width);

            assert!(
                page.targets
                    .iter()
                    .all(|target| target.rect.width + 1.0 >= widest),
                "{width}"
            );
        }
    }

    #[test]
    fn choices_too_many_for_one_line_stand_in_even_lines_with_nothing_cut_off() {
        let rates = [
            "44.1", "48", "88.2", "96", "176.4", "192", "352.8", "384", "705.6", "768",
        ];
        let options = rates.map(|rate| (rate.to_owned(), false, 1)).to_vec();
        let root = Element::column(vec![
            Element::setting("Rates", "", Setting::Several { options }, None),
            Element::button("Next", 2),
        ]);
        let at = |width| {
            page_as_wide_as(&root, width)
                .targets
                .iter()
                .map(|target| target.rect)
                .collect::<Vec<_>>()
        };
        let (wide, narrow) = (at(900.0), at(300.0));

        assert!(wide[..10].iter().all(|rect| rect.y == wide[0].y));
        assert!(narrow[..5].iter().all(|rect| rect.y == narrow[0].y));
        assert!(narrow[5..10].iter().all(|rect| rect.y == narrow[5].y));
        assert!(narrow[5].y >= narrow[0].bottom());
        assert!(narrow[..10].iter().all(|rect| rect.right() <= 300.0));
        assert!(narrow[10].y >= narrow[9].bottom());
    }

    #[test]
    fn a_tall_target_is_scrolled_into_view_without_losing_its_top() {
        let list = Element::column((0..40).map(item).collect());
        let page = page(&list, 0.0);
        let who = page.targets[3].who;
        let tall = Rect {
            height: 3.0 * VIEW.height,
            ..page.targets[3].rect
        };

        assert_eq!(page.scrolled_to(who, tall, 0.0), tall.y - VIEW.y);
    }

    #[test]
    fn a_target_nearly_as_tall_as_its_view_is_shown_whole_with_less_room_around_it() {
        let list = Element::column((0..40).map(item).collect());
        let page = page(&list, 0.0);
        let target = &page.targets[30];
        let nearly = Rect {
            height: VIEW.height - 6.0,
            ..target.rect
        };

        let scrolled = page.scrolled_to(target.who, nearly, 16.0);

        assert!(nearly.y - scrolled >= VIEW.y);
        assert!(nearly.bottom() - scrolled <= VIEW.bottom());
    }

    #[test]
    fn a_bar_lies_beside_what_is_scrolled_and_never_over_it() {
        let list =
            |count| Element::scrolled("list", Element::column((0..count).map(item).collect()));
        let short = page(&list(2), 0.0);
        let long = page(&list(40), 0.0);
        let bar = long.regions[0].bar.unwrap();

        assert_eq!(short.regions[0].bar, None);
        assert!(short.targets[0].rect.right() > bar.lane.x);
        assert!(
            long.targets
                .iter()
                .all(|target| target.rect.right() <= bar.lane.x)
        );
        assert!((bar.scrolled_to(bar.lane.bottom()) - long.regions[0].most).abs() < 0.1);
        assert!(bar.scrolled_to(bar.thumb.y).abs() < 0.1);
    }

    fn said(page: &Page<u8>, x: f32, y: f32) -> Option<u8> {
        match page.at(x, y)?.deed {
            Deed::Say(means) => Some(means),
            _ => None,
        }
    }

    fn item(place: u8) -> Element<u8> {
        Element::Item(Item {
            icon: Some(Icon::Folder),
            picture: None,
            text: place.to_string(),
            tone: Tone::Plain,
            about: String::new(),
            is_chosen: false,
            means: Some(place),
            menu: None,
        })
    }

    fn items(count: u8) -> Element<u8> {
        Element::column((0..count).map(item).collect())
    }

    #[test]
    fn what_is_beside_the_body_has_a_foot_and_without_it_the_body_has() {
        let parted = |beside| {
            Element::parted(Parted {
                head: Element::button("head", 0),
                body: Element::column(vec![Element::button("a", 1), Element::Spread]),
                beside,
                foot: Element::button("foot", 4),
            })
        };
        let beside = Element::column(vec![Element::button("b", 2), Element::Spread]);
        let meant = |page: &Page<u8>| -> Vec<u8> {
            let mut met = Vec::new();
            let mut who = None;

            while let Some(next) = page.beside(who, 1).filter(|_| met.len() < 5) {
                if let Some(Deed::Say(means)) = page.of(next).map(|target| target.deed.clone()) {
                    if met.contains(&means) {
                        break;
                    }

                    met.push(means);
                }

                who = Some(next);
            }

            met
        };

        assert_eq!(meant(&page(&parted(Some(beside)), 0.0)), [0, 1, 2, 4]);
        assert_eq!(meant(&page(&parted(None), 0.0)), [0, 1, 4]);
    }

    #[test]
    fn a_row_gives_what_is_left_to_what_spreads() {
        let page = page(
            &Element::row(vec![
                Element::button("a", 1),
                Element::Spread,
                Element::button("b", 2),
            ]),
            0.0,
        );

        assert_eq!(said(&page, 20.0, 60.0), Some(1));
        assert_eq!(said(&page, 200.0, 60.0), None);
        assert_eq!(said(&page, 380.0, 60.0), Some(2));
    }

    #[test]
    fn bounded_items_of_a_row_take_no_more_than_they_may_and_shrink_alike_where_there_is_no_room() {
        let widths = |count: u8| -> Vec<f32> {
            let items = (0..count).map(|place| Element::at_most(100.0, item(place)));
            let end = [Element::Spread, Element::button("a", 1)];

            page(&Element::row(items.chain(end).collect()), 0.0)
                .targets
                .iter()
                .map(|target| target.rect.width)
                .collect()
        };

        assert_eq!(widths(2), [100.0, 100.0, 40.0]);
        assert_eq!(widths(5), [66.0, 66.0, 66.0, 66.0, 66.0, 40.0]);
    }

    #[test]
    fn what_is_scrolled_is_pressed_where_it_went_and_never_past_the_end() {
        let start = page(&items(20), 0.0);
        let later = page(&items(20), 36.0);
        let end = page(&items(20), 1e6);

        assert_eq!(said(&start, 200.0, 60.0), Some(0));
        assert_eq!(said(&later, 200.0, 60.0), Some(1));
        assert_eq!(end.scrolled, end.most);
        assert_eq!(said(&end, 200.0, 220.0), Some(19));
        assert_eq!(said(&start, 200.0, 20.0), None);
    }

    #[test]
    fn what_the_keys_reach_is_brought_into_view() {
        let page = page(&items(20), 0.0);
        let first = page.beside(None, 1);
        let last = page.beside(None, -1).unwrap();

        assert_eq!(first, Some(page.targets[0].who));
        assert_eq!(page.beside(first, -1), first);
        assert_eq!(page.beside(first, 1), Some(page.targets[1].who));
        assert_eq!(page.scrolled_to_show(last, 16.0), page.most);
        assert_eq!(page.scrolled_to_show(page.targets[1].who, 16.0), 0.0);
    }

    #[test]
    fn a_choice_is_one_word_that_ends_with_its_row_and_opens_a_list() {
        let wide = |chosen: usize| {
            let options = [("No", 0), ("When a window is near", 1), ("Yes", 2)]
                .map(|(name, means)| (name.to_owned(), means));
            let row = Element::setting(
                "Hide",
                "",
                Setting::Choice {
                    options: options.to_vec(),
                    chosen: Some(chosen),
                },
                None,
            );
            let page = page_as_wide_as(&row, 760.0);
            let target = &page.targets[0];

            assert!(matches!(
                &target.deed,
                Deed::Offer(offers) if offers.all.len() == 3 && offers.chosen == Some(chosen)
            ));
            target.rect.width
        };

        assert!(wide(1) > 2.0 * wide(0));
        assert!((wide(0) - wide(2)).abs() < 20.0);
    }

    #[test]
    fn arrows_go_to_what_is_seen_beside_and_below_and_down_a_plain_list() {
        let grid = Element::stacked(
            (0..3)
                .map(|row| {
                    Element::row(
                        (0..3)
                            .map(|column| Element::button("cell", row * 3 + column))
                            .collect(),
                    )
                })
                .collect(),
        );
        let page = page(&grid, 0.0);
        let cell = |at: usize| Some(page.targets[at].who);

        assert_eq!(page.targets.len(), 9);
        assert_eq!(page.across(page.targets[3].who, 1), cell(4));
        assert_eq!(page.across(page.targets[4].who, -1), cell(3));
        assert_eq!(page.across(page.targets[5].who, 1), None);
        assert_eq!(page.up_or_down(cell(1), 1), cell(4));
        assert_eq!(page.up_or_down(cell(4), 1), cell(7));
        assert_eq!(page.up_or_down(cell(7), 1), cell(7));
        assert_eq!(page.up_or_down(cell(7), -1), cell(4));
        assert_eq!(page.up_or_down(None, 1), cell(0));
    }

    #[test]
    fn down_goes_from_the_search_to_what_is_found_and_not_through_the_side_beside_it() {
        let field = Element::Typing(Typing {
            entered: None,
            ..crate::sheet::field("sought", "fi", "", |_| 0)
        });
        let tiles = (10..16)
            .map(|at| {
                Launched::Tile(AppTile {
                    name: at.to_string(),
                    icon: Icon::Window,
                    picture: None,
                    means: Some(at),
                    menu: None,
                })
                .into()
            })
            .collect();
        let evenly = Launched::Evenly(Evenly {
            most: 3,
            least: 40.0,
            gap: 2.0,
            all: tiles,
        });
        let side = Element::stacked(vec![
            field,
            Element::button("All", 1),
            Element::button("Apps", 2),
        ]);

        let leaf = Launched::Leafed(Leafed {
            side,
            page: evenly.into(),
            menu: None,
        })
        .into();

        let page = page(&leaf, 0.0);
        let who_says = |said: u8| {
            page.targets
                .iter()
                .find(|target| matches!(target.deed, Deed::Say(means) if means == said))
                .map(|target| target.who)
        };
        let search = page
            .targets
            .iter()
            .find(|target| matches!(target.deed, Deed::Type { .. }))
            .map(|target| target.who);

        assert_eq!(page.up_or_down(search, 1), who_says(10));
        assert_eq!(page.up_or_down(who_says(10), 1), who_says(13));
        assert_eq!(page.up_or_down(who_says(13), 1), who_says(13));
        assert_eq!(page.up_or_down(who_says(13), -1), who_says(10));
        assert_eq!(page.up_or_down(who_says(10), -1), search);
        assert_eq!(page.across(who_says(10).unwrap(), 1), who_says(11));
        assert_eq!(page.up_or_down(who_says(1), 1), who_says(2));
        assert_eq!(page.up_or_down(who_says(2), 1), who_says(2));
    }

    #[test]
    fn a_long_name_is_broken_after_one_of_its_parts() {
        let measure = Measure::like(1.0, 8.0, 17.0);
        let width = measure.width_in(Size::Small, "0123456789");

        let broken = |name| in_two_lines(name, width, &measure);

        assert_eq!(broken("short"), ("short", ""));
        assert_eq!(broken("a picture.png"), ("a picture", ".png"));
        assert_eq!(broken("holiday-2026.jpg"), ("holiday-", "2026.jpg"));
        assert_eq!(broken("a-verylongnamehere"), ("a-verylong", "namehere"));
        assert_eq!(broken("my-documents"), ("my-", "documents"));
        assert_eq!(broken("Einstellungen"), ("Einstellu", "ngen"));
    }

    #[test]
    fn bold_prose_is_broken_by_the_width_of_bold_letters() {
        #[derive(Debug)]
        struct Wider;

        impl Ruler for Wider {
            fn width_of(&self, text: &str, _: Size, is_bold: bool) -> f32 {
                text.chars().count() as f32 * if is_bold { 12.0 } else { 8.0 }
            }
        }

        let measure = Measure {
            ruler: Some(std::sync::Arc::new(Wider)),
            ..Measure::like(1.0, 8.0, 17.0)
        };
        let lines = |is_bold| {
            let text = Text {
                text: "the password for git.example".to_owned(),
                is_bold,
                ..Text::default()
            };

            lines_of_prose(&text, 240.0, &measure)
        };

        assert_eq!(*lines(false), ["the password for git.example"]);
        assert_eq!(*lines(true), ["the password for", "git.example"]);
    }

    #[test]
    fn prose_takes_as_many_lines_as_it_needs() {
        let long = "word ".repeat(100);

        assert!(page(&Element::prose(long, Tone::Plain), 0.0).most > 0.0);
        assert_eq!(page(&Element::prose("word", Tone::Plain), 0.0).most, 0.0);
    }

    #[test]
    fn close_prose_has_the_lines_of_prose_with_less_between_them() {
        let measure = Measure::like(1.0, 8.0, 17.0);
        let text = Text {
            text: "word ".repeat(20),
            ..Text::default()
        };

        let tall = |element: &Element<u8>| super::tall(element, 200.0, &measure);
        let (wide, close) = (
            tall(&Element::Prose(text.clone())),
            tall(&Element::CloseProse(text)),
        );

        assert!(close < wide && close > 17.0);
        assert_eq!(wide / 21.0, close / 18.0);
    }

    #[test]
    fn a_row_of_a_set_height_grows_when_its_control_goes_below_its_words() {
        let measure = Measure::like(1.0, 8.0, 17.0);

        let row = || Element::<u8>::Setting {
            name: "Pointer speed of the mouse".to_owned(),
            about: String::new(),
            control: Setting::Press {
                text: "Choose another one".to_owned(),
                means: Some(1),
            },
            before: None,
        };
        let held = Element::as_tall_as(36.0, row());

        assert_eq!(super::tall(&held, 760.0, &measure), 36.0);
        assert_eq!(
            super::tall(&held, 260.0, &measure),
            super::tall(&row(), 260.0, &measure)
        );
        assert!(super::tall(&held, 260.0, &measure) > 60.0);
    }

    #[test]
    fn every_part_that_holds_words_keeps_every_letter_clear_of_its_edges_at_every_text_size() {
        use vde_config::Text as TextSetting;

        use crate::{
            element::{BarButton, Head, Leads, Line, Spot},
            page_head::{PageHead, Quiet},
            sheet,
        };

        let sizes = [1.0, 1.25, 1.5, TextSetting::LARGEST];

        for text_size in sizes {
            let measure = Measure::like(1.0, (8.0 * text_size) as f32, (17.0 * text_size) as f32);
            let parts: Vec<(&str, Element<u8>)> = vec![
                (
                    "back_head",
                    in_a_card::back_head(
                        1,
                        "Back",
                        "Study",
                        Some(in_a_card::button(
                            "rm",
                            "Remove",
                            (Tone::Danger, None),
                            Some(2),
                        )),
                    ),
                ),
                (
                    "page_head",
                    PageHead::of(
                        "Printers",
                        vec![Quiet::of("add", Icon::Plus, "Add", Some(1)).element()],
                    )
                    .element(),
                ),
                (
                    "search_field",
                    sheet::search("search", "Search settings", "Search", |_| 1),
                ),
                (
                    "bar_button",
                    Element::BarButton(BarButton {
                        icon: Some(Icon::Plus),
                        swatch: None,
                        text: "Add".to_owned(),
                        is_chosen: false,
                        is_main: false,
                        is_small: false,
                        leads: Leads::Nowhere,
                        means: Some(1),
                        menu: None,
                    }),
                ),
                ("button", Element::button("Apply", 1)),
                (
                    "one_line_setting",
                    Element::switch("Natural scrolling", true, 1),
                ),
                (
                    "spot",
                    Element::Spot(Spot {
                        icon: Icon::Settings,
                        text: "Printers".to_owned(),
                        tone: Tone::Plain,
                        told: String::new(),
                        is_chosen: true,
                        full: None,
                        soon: None,
                        end: None,
                        means: Some(1),
                        menu: None,
                    }),
                ),
                (
                    "item",
                    Element::Item(Item {
                        icon: Some(Icon::File),
                        picture: None,
                        text: "Holiday plans".to_owned(),
                        about: String::new(),
                        tone: Tone::Plain,
                        is_chosen: false,
                        means: Some(1),
                        menu: None,
                    }),
                ),
                ("entry", sheet::ticked("Normal".to_owned(), true, 1)),
                (
                    "line",
                    Element::Line(Line {
                        icon: Icon::File,
                        picture: None,
                        side: 20.0,
                        text: "Holiday plans".to_owned(),
                        tone: Tone::Plain,
                        columns: Vec::new(),
                        is_chosen: false,
                        after: None,
                        means: Some(1),
                        menu: None,
                        ends_with: None,
                    }),
                ),
                (
                    "heads",
                    Element::Heads(vec![Head {
                        text: "Name".to_owned(),
                        wide: None,
                        is_at_the_end: false,
                        is_falling: None,
                        total: None,
                        total_tone: Tone::Plain,
                        inset: 0.0,
                        means: 1,
                        resized: None,
                        menu: None,
                    }]),
                ),
                ("link", Element::Link("Open folder".to_owned(), 1)),
            ];

            for (name, element) in parts {
                let height = super::tall(&element, 500.0, &measure);
                let (_, shapes) = drawn_at_measure(
                    (&element, Rect::new(0.0, 0.0, 500.0, height), 0.0),
                    None,
                    &measure,
                );

                let mut seen = false;

                for shape in shapes {
                    if let Shape::Text { y, size, text, .. } = shape {
                        seen = true;

                        let bottom = y + measure.letters(size).height;
                        let margin = if name == "back_head" && text_size == 1.0 {
                            0.0
                        } else {
                            1.0
                        };

                        assert!(
                            y >= margin && bottom <= height - margin,
                            "{name} at text size {text_size}: {text:?} occupies {y}..{bottom} inside 0..{height}"
                        );
                    }
                }

                assert!(seen, "{name} at text size {text_size} drew no text");
            }
        }
    }

    #[test]
    fn a_setting_row_puts_its_control_below_as_soon_as_its_words_do_not_fit() {
        use vde_widgets::Number;

        let measure = Measure::like(1.0, 8.0, 17.0);

        let slider_row: Element<u8> = Element::setting(
            "Outer range",
            "Scales stick movement so full deflection reaches the edge cleanly.",
            Setting::Slider {
                of: String::new(),
                number: Number {
                    value: 0.95,
                    least: 0.5,
                    most: 1.0,
                    step: 0.01,
                    unit: "%",
                    is_whole: false,
                    is_slid: true,
                    is_said_at_the_end: false,
                },
                slid: Rc::new(|_| 1),
            },
            None,
        );
        let drops_row: Element<u8> = Element::setting(
            "Magnifier view",
            "A lens follows the pointer. A part of the screen stays at the top or bottom.",
            Setting::Choice {
                chosen: Some(0),
                options: vec![("Part of the screen".to_owned(), 1)],
            },
            None,
        );
        let field_row: Element<u8> = Element::setting(
            "Custom server address",
            "Used whenever the default server cannot be reached.",
            Setting::Typed(crate::sheet::field("addr", "example.org", "Host", |_| 1)),
            None,
        );
        let button_row: Element<u8> = Element::setting(
            "Reset calibration",
            "Clears every saved stick and trigger range for this controller.",
            Setting::Press {
                text: "Reset now".to_owned(),
                means: Some(1),
            },
            None,
        );
        let switch_row: Element<u8> = Element::setting(
            "Scroll with the middle button",
            "Hold the middle button and move the mouse to scroll. Always on for laptop trackpoints.",
            Setting::Switch {
                is_on: false,
                turned: 1,
            },
            None,
        );

        let render = |element: &Element<u8>, width: f32| {
            let height = super::tall(element, width, &measure);
            let (laid, shapes) = drawn_at_measure(
                (element, Rect::new(0.0, 0.0, width, height), 0.0),
                None,
                &measure,
            );

            (laid, shapes, height)
        };

        for (label, row, expected_name) in [
            ("slider", &slider_row, "Outer range"),
            ("choice", &drops_row, "Magnifier view"),
            ("field", &field_row, "Custom server address"),
            ("button", &button_row, "Reset calibration"),
        ] {
            for width in [260.0, 360.0, 420.0, 500.0, 620.0, 760.0] {
                let (laid, shapes, _) = render(row, width);
                let texts: Vec<&str> = shapes
                    .iter()
                    .filter_map(|shape| match shape {
                        Shape::Text { text, .. } => Some(text.as_str()),
                        _ => None,
                    })
                    .collect();

                assert!(
                    texts.contains(&expected_name),
                    "{label} at width {width}: name cut in {texts:?}"
                );
                assert!(
                    !texts.iter().any(|text| text.contains('…')),
                    "{label} at width {width}: text cut in {texts:?}"
                );

                if width <= 260.0 {
                    let control = laid.targets[0].rect;

                    assert!(
                        control.y > measure.plain.height,
                        "{label} at narrow width {width}: expected control below words, got {control:?}"
                    );

                    if label == "choice" {
                        assert!(
                            control.x <= 0.0 && control.width < width,
                            "{label} at narrow width {width}: expected a word below the name, got {control:?}"
                        );
                    } else {
                        assert!(
                            (control.width - width).abs() <= 1.0,
                            "{label} at narrow width {width}: expected full width {width}, got {}",
                            control.width
                        );
                    }
                }

                if width >= 760.0 {
                    let control = laid.targets[0].rect;

                    assert!(
                        control.x > 100.0,
                        "{label} at usual width {width}: expected control beside words, got {control:?}"
                    );
                }
            }
        }

        let (laid, shapes, _) = render(&switch_row, 360.0);
        let texts: Vec<&str> = shapes
            .iter()
            .filter_map(|shape| match shape {
                Shape::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect();

        assert!(
            !texts.iter().any(|text| text.contains('…')),
            "switch at 360: description cut in {texts:?}"
        );
        assert!(
            laid.targets[0].rect.y < 1.0,
            "switch row stays beside its words"
        );
    }
}
