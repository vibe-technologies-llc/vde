mod afloat;
mod apart;
mod aside;
mod branching;
mod dialog;
mod editor;
mod fields;
mod flying;
mod grid;
mod hanging;
mod heard;
mod nearing;
mod peeking;
mod picking;
mod pointing;
mod rising;
mod stretching;
mod tearing;
mod title_word;
mod titlebar;
mod typing;

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use parking_lot::Once;
use rustix::process::{DumpableBehavior, set_dumpable_behavior};
use vde_config::{FocusRing, Motion, Pane, Settings, TitleBars, TitleButtons, Windows};
use vde_core::{Chord, Edge, Key, KeyEvent, Modifiers, Picture, Rgb, Secret};
use vde_render::PlacedCells;
use vde_theme::{Appearance, Theme, Wear};
use vde_wayland::{Can, Gift, PointerButton, SCALE_ONE, Sides, States};
use vde_widgets::{
    Around, Asked, Beside, Chrome, ChromeLook, Entry, Folds, GrowsFrom, Icon, Ink, Measure, Menu,
    Message, Palette, Panel, Part, Question, Rect, Room, SecretField, Seen, Shape, Size, Sketch,
    Standing, TabId, TextField, Thickness, Tiles, mixed,
};

use self::{
    afloat::Afloat,
    apart::Behind,
    branching::Branching,
    dialog::Front,
    editor::{CarriedText, Clicked, Unit, is_for_an_editor},
    flying::Flight,
    grid::Zooming,
    hanging::{HeldOver, Pulled},
    nearing::Nearing,
    peeking::Peeking,
    picking::{Laid, NamesNext},
    rising::{Hint, Open},
    stretching::Stretching,
    tearing::{Gap, Loose},
};
pub use self::{
    aside::key_of_a_tab_at_the_side,
    picking::Band,
    rising::Rise,
    tearing::{Lifted, Views},
};
pub(crate) use self::{rising::lay_a_joined_card, tearing::Departure};
use crate::{
    about::About,
    app::{App, Asking, Command, Heeded, Input, Place, SettingsTab, TabAsked, TitleButton},
    desk::{Desk, Fitted, Keys, Put, Wish},
    editor::{KeptRows, Viewports},
    element::{Element, ShownField, Shuffle, Turned},
    extent::Extent,
    grid::GridFit,
    house::{Lodger, RoomKey},
    mirror::{is_leftward_now, mirror_rect},
    news::{Lies, Lift},
    page::{
        AROUND, AROUND_A_DOCK, Among, BarOf, Canvases, Deed, Easel, Field, Fields, Hero, Look,
        Marked, Page, Regions, Turns, Widened, who_answers, who_of_an_area,
    },
    plane::PlaneFit,
    words,
};

#[derive(Clone, Debug, PartialEq)]
enum Meant<M> {
    ByTheApp(M),
    TheAbout,
    MoveOut(TabId),
    ChooseAWindow(TabId),
    MoveTo(TabId, RoomKey),
    ShowTheTab(TabId),
    ByKeysInTheField(Chord),
}

#[derive(Clone, Debug)]
enum Over<M> {
    Menu(Menu<Meant<M>>),
    Question(Question<M>),
    Palette(Box<Palette<Meant<M>>>),
    Leaf(Box<Open<M>>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Holding {
    Target(u64),
    Slider {
        who: u64,
        tried: Option<f64>,
    },
    Repeat(u64),
    Stroke(u64),
    Letters(u64),
    PanelSlider,
    Canvas {
        who: u64,
        from: (f32, f32),
    },
    Part(Part),
    Item {
        list: u64,
        at: usize,
        from: (f32, f32),
    },
    Band(Band),
    Cells {
        who: u64,
        button: PointerButton,
    },
    Widen {
        who: u64,
        of: Widened,
        is_stacked: bool,
        from: f32,
        faces: f32,
        aside: f32,
        least: f32,
        most: f32,
        began: f32,
        wide: f32,
    },
    Stretched(Stretching),
    Dialog {
        from: (f32, f32),
        began: (f32, f32),
    },
    Bar {
        of: BarOf,
        aside: f32,
    },
    Picture {
        who: u64,
        from: (f32, f32),
    },
    Chosen {
        who: u64,
        from: (f32, f32),
        place: usize,
    },
    Lifted {
        who: u64,
        from: (f32, f32),
    },
    Sought,
    Text {
        who: u64,
        from: (usize, usize),
        unit: Unit,
    },
    Down {
        who: u64,
        grab: f32,
    },
    Across {
        who: u64,
        grab: f32,
    },
    Shuffled {
        who: u64,
        from: (f32, f32),
        aside: (f32, f32),
        place: Option<Shuffle>,
        has_moved: bool,
    },
    Tab {
        tab: TabId,
        from: f32,
        aside: f32,
        has_moved: bool,
    },
    Swiped {
        who: u64,
        from: f32,
        aside: f32,
        has_moved: bool,
        card: Rect,
    },
}

struct Removable<M> {
    among: Among,
    carried: Turned<M, Shuffle>,
}

#[derive(Clone, Copy, Debug)]
struct Press {
    at: u32,
    x: f32,
    y: f32,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Settled {
    appearance: Appearance,
    dark: Theme,
    light: Theme,
    changes_in: Duration,
    glides_in: Duration,
    drifts_in: Duration,
    has_heavy_ring: bool,
}

#[derive(Clone, Copy, Debug)]
struct Changing {
    from: Wear,
    began: Instant,
}

#[derive(Clone, Debug)]
struct Glide {
    across: f32,
    down: f32,
    last: Instant,
    region: Option<String>,
    strip: Option<String>,
}

pub struct Face<A: App> {
    pub app: A,
    pub extent: Extent,
    pub measure: Measure,
    pub is_still: bool,
    pub only_fades: bool,
    pub pace: f32,
    cards_come_from: f32,
    pages_come_from: f32,
    pub shapes: Vec<Shape>,
    pub risen: Vec<Shape>,
    pub raises_menus: bool,
    pub shows_live_windows: bool,
    pub(crate) is_heard: bool,
    pub(crate) is_untold: bool,
    pub risen_miniatures: Vec<(String, Rect)>,
    peeking: Peeking,
    pub typed_at: Option<Rect>,
    pub risen_typed_at: Option<Rect>,
    pub composing: Secret,
    pub desk: Desk<A::Message>,
    view: Element<A::Message>,
    dialog: Option<Front<A::Message>>,
    about: Option<About>,
    title_buttons: Vec<TitleButton<A::Message>>,
    pub(crate) dialog_card: Option<Rect>,
    stands_dialogs_apart: bool,
    asked_apart: Option<Question<A::Message>>,
    leaf_apart: Option<&'static str>,
    behind: Option<Behind>,
    dialog_moved: (f32, f32),
    scrolled_behind: f32,
    pub(crate) focused_behind: Option<u64>,
    pub(crate) was_led_by_keys_behind: bool,
    pub(crate) dialog_just_closed: bool,
    pub(crate) focus_lost_after_dialog: Option<String>,
    pub(crate) checked_theme: Option<Theme>,
    pub(crate) page: Page<A::Message>,
    easels: Vec<(u64, Easel)>,
    copied: Option<(u64, Instant)>,
    below: Option<Page<A::Message>>,
    spots_of_the_bar: Vec<Rect>,
    chrome: Option<Chrome>,
    pub(crate) room: Room,
    panel: Option<Panel>,
    section: Option<usize>,
    chapter: Option<Rect>,
    over: Option<Over<A::Message>>,
    menus: u64,
    menu_of: Option<u64>,
    menu_on_the_leaf_of: Option<Marked>,
    menu_of_the_tab: Option<TabId>,
    menu_beside: Option<Rect>,
    menu_at: Option<(f32, f32)>,
    menu_owner_at: Option<(f32, f32)>,
    menu_takes_the_keys: bool,
    is_taking_posted: bool,
    branching: Branching<A::Message>,
    put: Option<Rect>,
    risen_scale: Option<u32>,
    risen_measure: Option<Measure>,
    has_closed: Option<(u64, Instant)>,
    hint: Option<Hint>,
    shows_the_focused: bool,
    brings_into_view: Option<u64>,
    chosen_spots: Vec<u64>,
    afloat: Afloat,
    rests_at: Option<Instant>,
    rests_on: Option<(u64, Turned<A::Message, bool>)>,
    came_under: Option<(f64, f64)>,
    takes: Vec<vde_core::Rect>,
    message: Option<Message>,
    fields: Fields,
    spun: HashMap<String, (f64, bool)>,
    editors: Viewports,
    rows: KeptRows,
    fits_told: HashMap<u64, GridFit>,
    planes_told: HashMap<u64, PlaneFit>,
    zooming: Option<Zooming>,
    pub awaits_its_size: bool,
    pointed_cells: Option<u64>,
    pub cells: Vec<PlacedCells>,
    cells_here: usize,
    clicked: Option<Clicked>,
    drags_at: Option<Instant>,
    holds_at: Option<(Instant, u64)>,
    regions: Regions,
    regions_of_the_leaf: Vec<String>,
    turned: Turns,
    ends: Regions,
    canvases: Canvases,
    marks: Vec<(String, vde_core::Rect)>,
    was_there: Vec<u64>,
    stood: HashMap<u64, Option<usize>>,
    keys_held: Modifiers,
    said: Option<Appearance>,
    pub(crate) settled: Settled,
    windows: Windows,
    pub(crate) wear: Wear,
    ground_of_a_page: Rgb,
    changing: Option<Changing>,
    surface: Option<(f64, f64)>,
    pointed: Option<(f32, f32)>,
    pub(crate) focused: Option<u64>,
    goes_on_from: Option<u64>,
    pub(crate) is_led_by_keys: bool,
    is_telling_of_a_key: bool,
    holding: Option<Holding>,
    removable: Option<Removable<A::Message>>,
    hung: Option<u64>,
    lifted: Option<(u64, Lift<A::Message>)>,
    takes_a_card_at: Option<&'static str>,
    is_brought_files: bool,
    is_brought_something_to_keep: bool,
    given: Option<Gift>,
    carried_text: Option<CarriedText>,
    lands_in_a_field: Option<(u64, usize)>,
    held_over: Option<(HeldOver, Option<Instant>)>,
    pulled: Option<Pulled>,
    tab_before_carrying: Option<TabId>,
    pub(crate) lodger: Option<Lodger>,
    pub(crate) carries_windows: bool,
    loose: Option<Loose>,
    folds: Folds,
    side_ends: Option<f32>,
    gap: Option<Gap>,
    lands: Option<(TabId, f32)>,
    departing: Vec<Departure>,
    striking: Option<u64>,
    pressed: Option<Press>,
    pub(crate) scrolled: f32,
    left_at: HashMap<String, f32>,
    shown: String,
    unscrolled: f32,
    unscrolled_across: f32,
    speed: Option<((f32, f32), Instant)>,
    glide: Option<Glide>,
    nearing: Option<Nearing>,
    flight: Option<Flight>,
    heroes: Vec<Hero>,
    zoomed_out_at: Option<Instant>,
    is_let_go: bool,
    moves: Vec<(Instant, (f32, f32))>,
    steps_at: Option<Instant>,
    edge_due: Option<Instant>,
    names_next: Option<NamesNext>,
    kept_from_the_cells: Vec<Key>,
    active_since: Option<Instant>,
    zoomed_by: f64,
    laid: HashMap<String, Laid>,
    pub(crate) is_stale: bool,
    is_unseen: bool,
    is_risen_unseen: bool,
}

impl Settled {
    fn by(settings: &Settings) -> Self {
        const CHANGES_LAST: u32 = 180;
        const GLIDES_FOR: u32 = 55;
        const DRIFTS_FOR: u32 = 200;

        Self {
            appearance: settings.appearance,
            dark: settings.theme_in(Appearance::Dark),
            light: settings.theme_in(Appearance::Light),
            changes_in: settings.motion.lasts(CHANGES_LAST),
            glides_in: settings.motion.lasts(GLIDES_FOR),
            drifts_in: settings.motion.lasts(DRIFTS_FOR),
            has_heavy_ring: settings.ease.focus_ring == FocusRing::Heavier,
        }
    }

    fn theme_in(&self, appearance: Option<Appearance>) -> Theme {
        match appearance.unwrap_or(self.appearance) {
            Appearance::Dark => self.dark,
            Appearance::Light => self.light,
        }
    }
}

impl<A: App> Face<A> {
    pub fn new(app: A, settings: &Settings, desk: Desk<A::Message>, measure: Measure) -> Self {
        let size = app.size();
        let extent = Extent {
            width: size.width.unsigned_abs(),
            height: size.height.unsigned_abs(),
            scale: SCALE_ONE,
            states: States::default(),
            can: Can::default(),
            is_see_through: true,
        };
        let window = extent.window();

        let settled = Settled::by(settings);
        let mut face = Self {
            view: view_of(&app),
            dialog: None,
            about: None,
            title_buttons: app.title_buttons(),
            dialog_card: None,
            stands_dialogs_apart: false,
            asked_apart: None,
            leaf_apart: None,
            behind: None,
            dialog_moved: (0.0, 0.0),
            scrolled_behind: 0.0,
            focused_behind: None,
            was_led_by_keys_behind: false,
            dialog_just_closed: false,
            focus_lost_after_dialog: None,
            checked_theme: None,
            wear: worn_at(app.place(), app.theme(settled.theme_in(app.appearance()))),
            ground_of_a_page: Wear::of(app.theme(settled.theme_in(app.appearance()))).ground,
            app,
            measure,
            is_still: false,
            only_fades: settings.motion.only_fades(),
            pace: 1.0,
            cards_come_from: settings.motion.cards_come_from(),
            pages_come_from: settings.motion.pages_come_from(),
            shapes: Vec::new(),
            risen: Vec::new(),
            raises_menus: false,
            shows_live_windows: false,
            is_heard: false,
            is_untold: false,
            risen_miniatures: Vec::new(),
            peeking: Peeking::default(),
            typed_at: None,
            risen_typed_at: None,
            composing: Secret::default(),
            desk,
            page: Page::default(),
            easels: Vec::new(),
            copied: None,
            below: None,
            spots_of_the_bar: Vec::new(),
            chrome: None,
            room: Room::within(None, window, window),
            panel: None,
            section: None,
            chapter: None,
            over: None,
            menus: 0,
            menu_of: None,
            menu_on_the_leaf_of: None,
            menu_of_the_tab: None,
            menu_beside: None,
            menu_at: None,
            menu_owner_at: None,
            menu_takes_the_keys: true,
            is_taking_posted: false,
            branching: Branching::default(),
            put: None,
            risen_scale: None,
            risen_measure: None,
            has_closed: None,
            hint: None,
            shows_the_focused: false,
            brings_into_view: None,
            chosen_spots: Vec::new(),
            afloat: Afloat::default(),
            rests_at: None,
            rests_on: None,
            came_under: None,
            takes: Vec::new(),
            message: None,
            fields: Fields::new(),
            spun: HashMap::new(),
            editors: Viewports::new(),
            rows: KeptRows::default(),
            fits_told: HashMap::new(),
            planes_told: HashMap::new(),
            zooming: None,
            awaits_its_size: false,
            pointed_cells: None,
            cells: Vec::new(),
            cells_here: 0,
            clicked: None,
            drags_at: None,
            holds_at: None,
            regions: Regions::new(),
            regions_of_the_leaf: Vec::new(),
            turned: Turns::new(),
            ends: Regions::new(),
            canvases: Canvases::new(),
            marks: Vec::new(),
            was_there: Vec::new(),
            stood: HashMap::new(),
            keys_held: Modifiers::NONE,
            said: None,
            settled,
            windows: settings.windows,
            changing: None,
            surface: None,
            pointed: None,
            focused: None,
            goes_on_from: None,
            is_led_by_keys: false,
            is_telling_of_a_key: false,
            holding: None,
            removable: None,
            hung: None,
            lifted: None,
            takes_a_card_at: None,
            is_brought_files: true,
            is_brought_something_to_keep: false,
            given: None,
            carried_text: None,
            lands_in_a_field: None,
            held_over: None,
            pulled: None,
            tab_before_carrying: None,
            lodger: None,
            carries_windows: false,
            loose: None,
            folds: Folds::default(),
            side_ends: None,
            gap: None,
            lands: None,
            departing: Vec::new(),
            striking: None,
            pressed: None,
            scrolled: 0.0,
            left_at: HashMap::new(),
            shown: String::new(),
            unscrolled: 0.0,
            unscrolled_across: 0.0,
            speed: None,
            glide: None,
            nearing: None,
            flight: None,
            heroes: Vec::new(),
            zoomed_out_at: None,
            is_let_go: false,
            moves: Vec::new(),
            steps_at: None,
            edge_due: None,
            names_next: None,
            kept_from_the_cells: Vec::new(),
            active_since: None,
            zoomed_by: 0.0,
            laid: HashMap::new(),
            is_stale: true,
            is_unseen: true,
            is_risen_unseen: false,
            extent,
        };

        face.app.begin(&mut face.desk);
        face.take_back(Instant::now());
        face
    }

    pub const fn has_news(&self) -> bool {
        self.is_stale || self.is_unseen
    }

    pub const fn has_news_of_what_is_raised(&self) -> bool {
        self.is_stale || self.is_risen_unseen
    }

    pub const fn what_is_raised_is_seen(&mut self) {
        self.is_risen_unseen = false;
    }

    pub const fn needs_a_frame(&mut self) {
        self.is_unseen = true;
    }

    pub const fn what_is_raised_needs_a_frame(&mut self) {
        self.is_risen_unseen = true;
    }

    pub fn risen_scaled(&mut self, scale: u32, measure: Measure) {
        self.risen_scale = Some(scale);
        self.risen_measure = Some(measure);
        self.pointed = self.surface.map(|(x, y)| self.within_surface(x, y));
        self.is_stale = true;
        self.is_risen_unseen = true;
    }

    pub fn risen_scale(&self) -> u32 {
        self.risen_scale.unwrap_or(self.extent.scale)
    }

    pub fn risen_factor(&self) -> f32 {
        self.risen_scale() as f32 / SCALE_ONE as f32
    }

    pub(super) fn measure_for_what_is_raised(&self) -> &Measure {
        self.risen_measure.as_ref().unwrap_or(&self.measure)
    }

    pub(super) fn measure_for_the_page(&self) -> &Measure {
        if self.has_a_leaf() {
            self.measure_for_what_is_raised()
        } else {
            &self.measure
        }
    }

    pub(super) const fn is_using_risen_scale(&self) -> bool {
        self.raises_menus && matches!(self.over, Some(Over::Menu(_) | Over::Leaf(_)))
    }

    pub(super) fn factor_in_use(&self) -> f32 {
        if self.is_using_risen_scale() {
            self.risen_factor()
        } else {
            self.extent.factor()
        }
    }

    pub(super) fn factor_of_the_page(&self) -> f32 {
        if self.has_a_leaf() {
            self.risen_factor()
        } else {
            self.extent.factor()
        }
    }

    pub(super) fn within_surface(&self, x: f64, y: f64) -> (f32, f32) {
        let margins = self.extent.margins();
        let factor = f64::from(self.factor_in_use());

        (
            ((x - f64::from(margins.left)) * factor) as f32,
            ((y - f64::from(margins.top)) * factor) as f32,
        )
    }

    pub(super) fn clear_risen_scale(&mut self) {
        self.risen_scale = None;
        self.risen_measure = None;
        self.put = None;
        self.pointed = self.surface.map(|(x, y)| self.within_surface(x, y));
    }

    const fn band(&self) -> Option<Band> {
        match self.holding {
            Some(Holding::Band(band)) => Some(band),
            _ => None,
        }
    }

    const fn widened(&self) -> Option<(Widened, f32)> {
        match self.holding {
            Some(Holding::Widen { of, wide, .. }) => Some((of, wide)),
            _ => None,
        }
    }

    const fn held(&self) -> Option<u64> {
        match self.holding {
            Some(
                Holding::Target(who)
                | Holding::Slider { who, .. }
                | Holding::Repeat(who)
                | Holding::Shuffled { who, .. },
            ) => Some(who),

            _ => None,
        }
    }

    const fn slid(&self) -> Option<(u64, f64)> {
        match self.holding {
            Some(Holding::Slider {
                who,
                tried: Some(value),
            }) => Some((who, value)),

            _ => None,
        }
    }

    pub const fn is_seen(&mut self) {
        self.is_unseen = false;

        if self.lands.take().is_some() {
            self.is_stale = true;
        }
    }

    pub fn lets_the_app_catch_up(&mut self, now: Instant) {
        if self.app.catches_up() {
            self.take_back(now);
        }
    }

    pub fn settle(&mut self, now: Instant) {
        if self.is_stale {
            self.sketch(now);
            self.tell_the_grids_how_they_fit(now);
        }

        if self.is_stale {
            self.sketch(now);
        }

        if std::mem::take(&mut self.dialog_just_closed) {
            let has_focus = self
                .focused
                .is_some_and(|who| self.page.targets.iter().any(|target| target.who == who));
            let has_stops = self
                .page
                .targets
                .iter()
                .any(|target| !target.is_passed_by_keys);

            if !has_focus && has_stops {
                self.focus_lost_after_dialog = Some(self.app.title());
            } else {
                self.focus_lost_after_dialog = None;
            }
        }
    }

    pub fn stands_in(&self, told: States) -> States {
        if !self.app.place().shows_cards() {
            return told;
        }

        States {
            tiled: Sides {
                left: true,
                right: true,
                top: true,
                bottom: true,
            },
            ..told
        }
    }

    pub fn fits(&mut self, mut extent: Extent, measure: Option<Measure>) {
        if self.is_apart() {
            self.extent = extent;
            self.measure = measure.unwrap_or_else(|| self.measure.clone());
            self.is_stale = true;
            self.is_unseen = true;
            return;
        }

        extent.states = self.stands_in(extent.states);

        if (extent.width, extent.height) != (self.extent.width, self.extent.height) {
            self.came_under = None;
        }

        let is_seen = !extent.states.is_suspended;
        let is_seen_anew = is_seen == self.extent.states.is_suspended;

        if extent.states.is_active && !self.extent.states.is_active {
            self.active_since = Some(Instant::now());
        }

        self.extent = extent;
        self.measure = measure.unwrap_or_else(|| self.measure.clone());
        self.is_stale = true;
        self.is_unseen = true;

        let (window, one) = (extent.window(), self.measure.scale);

        if is_seen_anew {
            self.app.comes_into_sight(is_seen, &mut self.desk);
        }

        if self.app.is_fitted(window.width / one, window.height / one) || is_seen_anew {
            self.take_back(Instant::now());
        }
    }

    pub fn is_settled(&mut self, settings: &Settings, now: Instant) {
        let was_heavy = self.settled.has_heavy_ring;

        self.settled = Settled::by(settings);
        self.windows = settings.windows;

        if self.settled.has_heavy_ring != was_heavy {
            self.is_stale = true;
            self.needs_a_frame();
            self.what_is_raised_needs_a_frame();
        }

        self.app.settled(settings, &mut self.desk);
        self.take_back(now);
    }

    pub(super) fn new_sketch<'a>(&self, wear: &'a Wear, measure: &'a Measure) -> Sketch<'a> {
        let mut on = Sketch::new(wear, measure);

        on.has_heavy_ring = self.settled.has_heavy_ring;
        on
    }

    pub fn looks(&mut self, said: Option<Appearance>, now: Instant) {
        self.said = said;
        self.dress(now);
    }

    fn dress(&mut self, now: Instant) {
        let theme = self.checked_theme.unwrap_or_else(|| {
            let desktop = self.settled.theme_in(self.app.appearance().or(self.said));

            self.app.theme(desktop)
        });
        let wear = worn_at(self.app.place(), theme);

        self.ground_of_a_page = Wear::of(theme).ground;

        if wear == self.wear {
            return;
        }

        let is_led = matches!(self.holding, Some(Holding::Stroke(_)));

        self.changing = (!self.is_still && !is_led).then(|| Changing {
            from: self.worn(now),
            began: now,
        });
        self.wear = wear;
        self.is_stale = true;
    }

    fn worn(&self, now: Instant) -> Wear {
        self.changing.map_or(self.wear, |changing| {
            let gone = now.saturating_duration_since(changing.began);
            let share = gone.as_secs_f32() / self.settled.changes_in.as_secs_f32();

            changing.from.on_the_way_to(&self.wear, share.min(1.0))
        })
    }

    pub fn until(&self, now: Instant) -> Option<Instant> {
        let moving = (self.changing.is_some()
            || self.speed.is_some()
            || self.glide.is_some()
            || self.zooming.is_some()
            || self.is_nearing()
            || self.is_flying()
            || self.afloat.is_gliding())
        .then_some(now);
        let said = self.message.as_ref().map(|message| message.until);

        let held = self.holds_at.map(|(due, _)| due);
        let copied = self.copied.map(|(_, until)| until);

        [
            moving,
            said,
            self.steps_at,
            self.drags_at,
            self.edge_due,
            self.names_next.and_then(|next| next.due),
            held,
            copied,
            self.hint_due(),
            self.rests_at,
            self.held_due(),
            self.pulled_due(now),
            self.peeking.due(),
            self.branching.due(),
            self.app.catches_up_at(),
        ]
        .into_iter()
        .flatten()
        .min()
    }

    pub fn go_on(&mut self, now: Instant) {
        if let Some(changing) = self.changing {
            self.is_stale = true;

            if now.saturating_duration_since(changing.began) >= self.settled.changes_in {
                self.changing = None;
            }
        }

        if self
            .message
            .take_if(|message| message.until <= now)
            .is_some()
        {
            self.is_stale = true;
        }

        if self.copied.take_if(|(_, until)| *until <= now).is_some() {
            self.is_stale = true;
        }

        self.drift(now);
        self.show_the_hint(now);
        self.peek_when_due(now);
        self.arrange_the_windows(now);
        self.turns_when_due(now);
        self.tell_of_the_rest(now);
        self.lets_go_of_what_is_rested_on(now);
        self.coast(now);
        self.glide_on(now);
        self.zoom_on(now);
        self.near(now);
        self.fly(now);
        self.step_on(now);
        self.drag_on(now);
        self.scroll_at_the_edge(now);
        self.name_what_was_pressed_slowly(now);
        self.open_what_is_held(now);
        self.follow_what_hangs(now);
        self.open_what_is_held_over(now);
    }

    pub fn take_what_is_posted(&mut self, now: Instant) {
        self.is_taking_posted = true;

        while let Ok(message) = self.desk.posted.try_recv() {
            self.say(message, now);
            self.desk.answers_a_press = false;
        }

        self.is_taking_posted = false;
    }

    pub(super) fn tell_the_app(&mut self, input: Input<'_>, now: Instant) -> bool {
        self.tell_the_desk_who_has_the_keys();

        let heeded = self
            .app
            .hears(input, self.room.window, &self.measure, &mut self.desk);

        if heeded == Heeded::Anew {
            self.take_back(now);
        }

        heeded != Heeded::Not
    }

    fn tell_of_the_rest(&mut self, now: Instant) {
        if self.rests_at.take_if(|due| *due <= now).is_none() {
            return;
        }

        if let Some(at) = self.pointed.filter(|_| self.over.is_none()) {
            self.tell_the_app(Input::Rested(at), now);
        }
    }

    fn who_has_the_keys(&self) -> Keys {
        let Some(who) = self.focused else {
            return Keys::Nowhere;
        };

        if let Some(placed) = self.page.areas.iter().find(|placed| placed.who == who) {
            return Keys::Area(placed.key.clone());
        }

        match self.page.of(who).map(|target| &target.deed) {
            Some(Deed::Type { key, .. }) => Keys::Field(key.clone()),
            Some(_) => Keys::Elsewhere,
            None => Keys::Nowhere,
        }
    }

    fn hand_the_keys_over(&mut self) {
        if let Some(key) = self.desk.brings_into_view.take() {
            self.brings_into_view = Some(who_of_an_area(&key));
        }

        match self.desk.wanted.take() {
            Some(Keys::Area(key)) => {
                self.focused = Some(who_of_an_area(&key));
                self.is_led_by_keys |= self.is_telling_of_a_key;
                self.shows_the_focused = true;
            }

            Some(Keys::Field(key)) => {
                self.focused = Some(vde_widgets::named(("typing", &key)));
            }

            Some(Keys::Nowhere) => {
                self.focused = None;
                self.is_led_by_keys = false;
            }

            Some(Keys::Elsewhere) | None => {}
        }
    }

    fn shows_who_has_the_keys(&mut self) -> bool {
        let shows_the_focused = std::mem::take(&mut self.shows_the_focused);
        let brought = self.brings_into_view.take();

        let brought = brought.or(self.focused.filter(|_| shows_the_focused));

        let before = std::mem::replace(&mut self.chosen_spots, self.page.chosen_spots.clone());
        let newly_chosen: Vec<u64> = self
            .chosen_spots
            .iter()
            .copied()
            .filter(|who| !before.contains(who))
            .collect();

        brought
            .into_iter()
            .chain(newly_chosen)
            .filter(|who| self.brings_to(*who))
            .count()
            > 0
    }

    pub(super) fn brings_to(&mut self, who: u64) -> bool {
        const AROUND_WHAT_IS_SHOWN: f32 = 16.0;

        let margin = self.measure_for_the_page().of(AROUND_WHAT_IS_SHOWN);
        let wanted = self.page.scrolled_to_show(who, margin);
        let is_shifted = self.shift_to_show(who, margin);

        match self.page.region_of(who) {
            Some(region) if region.scrolled != wanted => {
                self.regions.insert(region.key.clone(), wanted);
                true
            }

            None if self.scrolled != wanted => {
                self.scrolled = wanted;
                true
            }

            _ => is_shifted,
        }
    }

    fn shift_to_show(&mut self, who: u64, margin: f32) -> bool {
        match self.page.shifted_to_show(who, margin) {
            Some((region, wanted)) if region.scrolled != wanted => {
                self.regions.insert(region.key.clone(), wanted);
                true
            }

            _ => false,
        }
    }

    pub fn say(&mut self, message: A::Message, now: Instant) {
        self.tell_the_desk_who_has_the_keys();
        self.app.update(message, &mut self.desk);
        self.take_back(now);
    }

    fn tell_the_desk_who_has_the_keys(&mut self) {
        self.desk.keys = self.who_has_the_keys();
        self.desk.is_marked = match &self.desk.keys {
            Keys::Field(key) => match self.fields.get(key) {
                Some(Field::Plain(field)) => field.selected_text().is_some(),
                _ => false,
            },
            _ => false,
        };
        self.desk.is_covered = self.dialog.is_some();
        self.desk.is_full_screen = self.states_of_the_window().is_full_screen;
    }

    fn write_what_is_wished(&mut self, now: Instant) {
        let Some((key, put)) = self.desk.put_into.take() else {
            return;
        };
        let mut shown = None;

        self.view_in_use().each_field(&mut |field| {
            if let ShownField::Plain(typing) = field
                && typing.key == key
            {
                shown = Some((typing.text.clone(), typing.typed.clone()));
            }
        });

        let Some((shown, typed)) = shown else {
            return;
        };
        let field = self
            .fields
            .entry(key)
            .or_insert_with(|| Field::Plain(TextField::default()));

        let Field::Plain(written) = field else {
            return;
        };

        if written.text != shown {
            *written = TextField::with(&shown);
        }

        match put {
            Put::Text(text) => written.insert(&text),

            Put::Fitted(fits) => {
                let chosen = written
                    .selected()
                    .unwrap_or_else(|| written.cursor()..written.cursor());

                let Fitted { skips, text } =
                    fits(&written.text[..chosen.start], &written.text[chosen.end..]);

                if skips > 0 {
                    written.delete_selected();
                    written.put_the_cursor(chosen.start + skips, false);
                }

                written.insert(&text);
            }

            Put::Erasure => {
                if !written.delete_selected() {
                    written.typed(&KeyEvent::pressed(Key::Backspace, Modifiers::NONE));
                }
            }
        }

        let message = typed(written.text.clone());

        self.say(message, now);
    }

    fn ask_for_a_tab(&mut self, asked: TabAsked, now: Instant) {
        self.app.tab_asked(asked, &mut self.desk);
        self.take_back(now);
    }

    fn room_for_messages(&self) -> Room {
        let body = self.room.body;

        self.easels
            .first()
            .map(|(_, easel)| easel.view.shared_with(&body))
            .filter(|view| 2.0 * view.height >= body.height)
            .map_or(self.room, |view| self.room.over(view))
    }

    pub(crate) fn take_back(&mut self, now: Instant) {
        for event in std::mem::take(&mut self.desk.struck) {
            self.typed(&event, now);
            drop(Secret::new(event.text));
        }

        if let Some(text) = self.desk.said.take() {
            self.message = Some(Message::new(&text, now));
        }

        if let Some(question) = self.desk.asked.take() {
            if self.stands_dialogs_apart {
                self.asks_apart(question);
            } else {
                self.over = Some(Over::Question(question));
            }
        }

        if let Some(offered) = self.desk.offered.take() {
            self.open_what_is_offered(offered);
        }

        if std::mem::take(&mut self.desk.shows_the_commands) {
            self.show_the_commands();
        }

        self.turn_the_leaf_over(now);

        if std::mem::take(&mut self.desk.leaves_the_leaf) {
            self.leave_what_is_raised();
            self.leave_the_leaf_apart();
        }

        self.raise_what_is_wished();

        if std::mem::take(&mut self.desk.has_new_pictures) {
            let pictures = self.commanded().1;

            if let Some(Over::Palette(palette)) = &mut self.over {
                palette.picture(pictures);
            }
        }

        if std::mem::take(&mut self.desk.has_other_commands) {
            self.renew_the_commands();
        }

        if std::mem::take(&mut self.desk.shows_the_about) {
            self.open_the_about();
        }

        self.dress(now);
        self.turn_to(self.app.page());
        self.view = view_of(&self.app);
        self.title_buttons = self.app.title_buttons();
        self.take_the_dialog();
        self.hand_the_keys_over();
        self.is_stale = true;
        self.do_the_looks(now);
        self.write_what_is_wished(now);
    }

    fn forgets_what_was_there(&mut self) {
        self.was_there.clear();
        self.goes_on_from = None;
    }

    fn turn_to(&mut self, page: String) {
        if page == self.shown {
            return;
        }

        let left = std::mem::replace(&mut self.shown, page);
        let scrolled = if self.dialog.is_some() {
            &mut self.scrolled_behind
        } else {
            &mut self.scrolled
        };

        self.left_at.insert(left, *scrolled);
        *scrolled = self.left_at.get(&self.shown).copied().unwrap_or(0.0);
        self.rests();
        self.focused = None;
        self.laid.clear();
        self.forgets_what_was_there();
    }

    pub fn card(&self) -> Option<vde_core::Rect> {
        match &self.over {
            Some(Over::Palette(palette)) if self.app.place() == Place::Overlay => {
                let card = palette.card(&self.room, &self.measure);

                Some(self.extent.on_the_surface(card))
            }

            None => self
                .app
                .card(self.room.window, &self.measure)
                .map(|card| self.extent.on_the_surface(card)),

            _ => None,
        }
    }

    fn tell_what_was_marked(&mut self) {
        let is_leftward = is_leftward_now();
        let seen_at = |rect: Rect| {
            if is_leftward {
                mirror_rect(rect, self.room.window.width)
            } else {
                rect
            }
        };

        let marks: Vec<(String, vde_core::Rect)> = self
            .page
            .marks
            .iter()
            .map(|(key, rect)| (key.clone(), self.extent.on_the_surface(seen_at(*rect))))
            .collect();

        if marks != self.marks {
            self.app.lies(&marks);
            self.marks = marks;
        }
    }

    fn keep_the_regions(&mut self) {
        for region in &self.page.regions {
            self.regions.insert(region.key.clone(), region.scrolled);
        }

        self.turned.extend(&self.page.turned);
    }

    fn follows_the_ends(&mut self) -> bool {
        const AS_GOOD_AS_THERE: f32 = 0.5;

        let mut has_moved = false;

        for region in &self.page.regions {
            if !self.app.stays_at_the_end(&region.key) {
                continue;
            }

            let was_at_the_end = self
                .ends
                .insert(region.key.clone(), region.most)
                .is_none_or(|end| region.scrolled >= end - AS_GOOD_AS_THERE);

            if was_at_the_end && region.scrolled < region.most {
                self.regions.insert(region.key.clone(), region.most);
                has_moved = true;
            }
        }

        has_moved
    }

    pub fn asks_to_close(&mut self, now: Instant) {
        self.app.asked_to_close(&mut self.desk);
        self.take_back(now);
    }

    pub fn takes_all_keys(&self) -> bool {
        self.striking.is_some()
            || self.is_a_book() && self.panel.as_ref().is_some_and(Panel::is_typing)
    }

    pub fn place(&self) -> Place {
        self.app.place()
    }

    pub fn is_a_window(&self) -> bool {
        self.app.place() == Place::Window
    }

    pub fn title(&self) -> String {
        self.app.title()
    }

    pub(crate) fn wears(&self) -> Wear {
        self.wear
    }

    pub fn wishes(&mut self) -> Vec<Wish> {
        std::mem::take(&mut self.desk.wishes)
    }

    fn wish(&mut self, wish: Wish) {
        self.desk.wishes.push(wish);
    }

    fn with_the_panel<R>(&mut self, done: impl FnOnce(&mut Panel, &Around<'_>) -> R) -> Option<R> {
        let book = self.app.book()?;
        let panel = self.panel.get_or_insert_default();

        Some(done(
            panel,
            &Around {
                room: self.room,
                book,
                measure: &self.measure,
            },
        ))
    }

    fn do_what_is_asked(&mut self, asked: Option<Vec<Asked>>, now: Instant) {
        self.is_stale = true;

        for asked in asked.into_iter().flatten() {
            self.app.book_asked(asked, &mut self.desk);
            self.take_back(now);
        }
    }

    fn commanded(&self) -> Commanded<A::Message> {
        let mut all = entries_of(self.app.commands(), self.app.about());
        let tabs = self
            .app
            .tabs()
            .map(|tabs| self.tab_entries(tabs.focused().id))
            .unwrap_or_default();

        for entry in tabs {
            all.0.push(entry);
            all.1.push(None);
            all.2.push(Vec::new());
            all.3.push(Standing::AsSought);
        }

        all
    }

    fn renew_the_commands(&mut self) {
        let commanded = self.commanded();
        let Some(Over::Palette(palette)) = &mut self.over else {
            return;
        };
        let (entries, pictures, beside, standings) = commanded;

        palette.picture(pictures);
        palette.put_beside(beside);
        palette.stand(standings);
        palette.put_on_the_head(swept(self.app.asks_to_sweep()));
        palette.renew(entries);
        self.is_stale = true;
    }

    fn what_is_asked_for(&self) -> Option<&str> {
        match &self.over {
            Some(Over::Palette(palette)) => Some(&palette.field.text),
            _ => None,
        }
    }

    fn tell_what_is_asked_for(&mut self, before: Option<&str>, now: Instant) {
        let Some(asked) = self
            .what_is_asked_for()
            .filter(|asked| before.is_some_and(|before| before != *asked))
            .map(str::to_owned)
        else {
            return;
        };

        self.app.is_asked_for_a_command(&asked, &mut self.desk);
        self.take_back(now);
    }

    fn show_the_commands(&mut self) {
        let (entries, pictures, beside, standings) = self.commanded();

        let asking = self.app.asks_for_a_command_by();

        if !entries.is_empty() || asking.is_some() {
            let mut palette = Palette::of(entries);

            if let Some(Asking {
                unless_typed,
                nothing,
                is_in_two_lines,
                hangs_at,
            }) = asking
            {
                palette = palette.saying(unless_typed, nothing);

                if is_in_two_lines {
                    palette = palette.in_two_lines();
                }

                if let Some((x, y)) = hangs_at {
                    palette = palette.hung_at((x as f32, y as f32));
                }
            }

            palette.picture(pictures);
            palette.put_beside(beside);
            palette.stand(standings);
            palette.put_on_the_head(swept(self.app.asks_to_sweep()));

            if self.app.place() == Place::Overlay {
                palette = palette.brought_by_the_desktop();
            }

            palette.fit(&self.room, &self.measure);
            self.leave_what_is_raised();
            self.over = Some(Over::Palette(Box::new(palette)));
            self.is_stale = true;
        }
    }

    pub fn tiles(&self) -> Tiles {
        let seen = match self.app.tabs() {
            Some(tabs) if self.app.settings_tab() != SettingsTab::InFront => {
                Seen::Tab(tabs.focused().id, tabs.focused_place())
            }

            _ => Seen::Settings,
        };

        Tiles {
            seen,
            panes: Vec::new(),
            filler: None,
            pulled: None,
            has_cards: false,
            is_held: false,
        }
    }

    fn look(&self) -> ChromeLook {
        let is_a_book = self.is_a_book();
        let settings = self.app.settings_tab();

        let has_the_settings = is_a_book || settings != SettingsTab::Closed;
        let told = self.extent.chrome_look();
        let stands_alone = self.app.parent().is_none();

        ChromeLook {
            has_the_settings,
            is_in_the_settings: is_a_book || settings == SettingsTab::InFront,
            thickness: match self.windows.title_bars {
                TitleBars::Small => Thickness::Small,
                TitleBars::Usual => Thickness::Usual,
                TitleBars::Large => Thickness::Large,
            },
            has_an_icon: self.icon().is_some(),
            has_plain_tabs: true,
            own_buttons: self
                .title_buttons
                .iter()
                .map(|button| titlebar::slots_of(button, &self.measure))
                .sum(),
            hides_the_tabs: self.app.hides_the_tabs() && !has_the_settings,
            can_minimize: told.can_minimize && stands_alone,
            can_maximize: told.can_maximize && stands_alone,
            ..told
        }
    }

    fn icon(&self) -> Option<Picture> {
        self.app.icon().filter(|_| self.windows.shows_icons)
    }

    fn before_the_icon(&self, look: ChromeLook) -> f32 {
        if self.windows.buttons == TitleButtons::Left {
            let Rect { width, height, .. } = self.extent.window();

            Chrome::room_of_the_window_buttons(
                Rect::new(0.0, 0.0, width, height),
                &self.measure,
                look,
            )
        } else {
            0.0
        }
    }

    fn over_its_side(&self, chrome: Chrome) -> Chrome {
        match self.side_ends {
            Some(ends) if self.windows.buttons != TitleButtons::Left => {
                chrome.over_a_side(ends, &self.measure)
            }

            _ => chrome,
        }
    }

    fn lay_out(&mut self) {
        let Rect { width, height, .. } = self.extent.window();

        let window = Rect::new(0.0, 0.0, width, height);
        let look = self.look();

        let mut folds = std::mem::take(&mut self.folds);

        folds.awaits(self.gap.as_ref().map(Gap::tab));
        folds.begin_with_the_page(self.side_ends.map(|ends| ends - self.before_the_icon(look)));

        let mut chrome = match self.tabs_on_the_bar() {
            Some(tabs) if !self.extent.states.is_full_screen || tabs.open().len() > 1 => {
                let mut chrome = Chrome::folded(&tabs, window, &self.measure, look, &mut folds);

                chrome.wears(
                    tabs.open()
                        .iter()
                        .filter_map(|tab| Some((tab.id, self.app.sign_of_tab(tab.id)?)))
                        .collect(),
                );

                Some(if self.app.has_settings() {
                    chrome
                } else {
                    chrome.without_settings()
                })
            }

            None if !self.extent.states.is_full_screen => {
                Some(Chrome::titled(window, &self.measure, look))
            }

            _ => None,
        };

        self.folds = folds;

        if self.windows.buttons == TitleButtons::Left {
            chrome = chrome.map(Chrome::with_its_buttons_first);
        }

        chrome = chrome.map(|chrome| self.over_its_side(chrome));

        if let Some(chrome) = &mut chrome {
            self.mark_the_gap(chrome);
        }

        self.chrome = chrome;

        if let (
            Some(chrome),
            Some(Holding::Tab {
                tab,
                aside,
                has_moved: true,
                ..
            }),
            Some((x, _)),
        ) = (&mut self.chrome, self.holding, self.pointed)
        {
            chrome.hold(tab, x - aside);
        }

        let body = self.chrome.as_ref().map_or(window, |chrome| chrome.body);

        self.room = match self.where_it_floats(window) {
            Some(strip) => Room::within(None, strip, strip),
            None => Room::within(self.chrome.as_ref(), window, body),
        };

        if self.is_see_through() && !self.is_afloat() {
            const ABOVE: f32 = 0.16;

            self.room = self.room.lowered((height * ABOVE).round());
        }
    }

    fn take_the_fields(&mut self) {
        let mut there = Vec::new();
        let mut seen = Vec::new();
        let mut taking = None;
        let view = match (&self.over, &self.dialog) {
            (Some(Over::Leaf(open)), _) => &open.leaf.view,
            (_, Some(dialog)) => &dialog.view,
            _ => &self.view,
        };

        view.each_field(&mut |shown| match shown {
            ShownField::Plain(typing) => {
                let field = self
                    .fields
                    .entry(typing.key.clone())
                    .or_insert_with(|| Field::Plain(TextField::default()));

                match field {
                    Field::Plain(written) if written.text == typing.text => {}
                    _ => *field = Field::Plain(TextField::with(&typing.text)),
                }

                let who = vde_widgets::named(("typing", &typing.key));

                if typing.takes_the_keys && !self.was_there.contains(&who) {
                    taking = Some(who);

                    if let (Some(end), Field::Plain(written)) = (typing.selects, field) {
                        written.put_the_cursor(0, false);
                        written.put_the_cursor(end, true);
                    }
                }

                there.push(who);
                seen.push(typing.key.clone());
            }

            ShownField::Secret(typing) => {
                nobody_looks_into_this_process();

                let field = self
                    .fields
                    .entry(typing.key.clone())
                    .or_insert_with(|| Field::Secret(SecretField::default()));

                match field {
                    Field::Secret(written) if written.text() == &typing.text => {}
                    _ => *field = Field::Secret(SecretField::with(&typing.text)),
                }

                let who = vde_widgets::named(("typing", &typing.key));

                if typing.takes_the_keys && !self.was_there.contains(&who) {
                    taking = Some(who);
                }

                there.push(who);
                seen.push(typing.key.clone());
            }

            ShownField::Number { key, number } => {
                let who = vde_widgets::named(("typing", &key));
                let value = number.value;
                let is_focused = self.focused == Some(who);

                let last = self.spun.insert(key.clone(), (value, is_focused));

                let is_the_same = last.is_some_and(|(of, _)| of.to_bits() == value.to_bits());
                let has_just_come = last.is_none_or(|(_, was_focused)| !was_focused);

                if !(is_focused && is_the_same && self.fields.contains_key(&key)) {
                    let mut written = TextField::with(&number.written());

                    if is_focused && self.is_led_by_keys {
                        written.select_all();
                    }

                    self.fields.insert(key.clone(), Field::Plain(written));
                } else if has_just_come
                    && self.is_led_by_keys
                    && let Some(Field::Plain(written)) = self.fields.get_mut(&key)
                {
                    written.select_all();
                }

                there.push(who);
                seen.push(key.clone());
            }
        });

        self.fields
            .retain(|key, field| !field.is_secret() || seen.contains(key));

        let mut keeper = None;

        view.each_editor(&mut |editor| {
            let who = vde_widgets::named(("editor", &editor.key));

            if editor.takes_the_keys {
                keeper = Some(who);

                if !self.was_there.contains(&who) {
                    taking = taking.or(Some(who));
                }
            }

            there.push(who);
        });

        let mut grids_without_them = Vec::new();

        view.each_grid(&mut |grid| {
            let who = vde_widgets::named(("grid", grid.key));

            if grid.takes_the_keys {
                keeper = Some(who);

                if !self.was_there.contains(&who) {
                    taking = taking.or(Some(who));
                }
            } else {
                grids_without_them.push(who);
            }

            there.push(who);
        });

        let mut rests_on_an_answer = false;

        view.each_part(&mut |part| {
            if let Element::Answered(answered) = part
                && let Some(place) = answered.rests_on()
            {
                let who = who_answers(place);

                if !self.was_there.contains(&who) {
                    taking = taking.or(Some(who));
                    rests_on_an_answer = taking == Some(who);
                }

                there.push(who);
            }

            if let Element::Lettered(lettered, _) = part {
                let who = vde_widgets::named(("letters", &lettered.key));

                if !self.was_there.contains(&who) {
                    taking = Some(who);
                }

                there.push(who);
            }
        });

        self.focused = taking.or(self.focused);
        self.is_led_by_keys |= rests_on_an_answer;

        if self
            .focused
            .is_some_and(|who| grids_without_them.contains(&who))
        {
            self.focused = keeper.or(self.focused);
        }

        let is_lost = self.focused.is_none_or(|who| !there.contains(&who));

        if is_lost && !self.is_led_by_keys {
            self.focused = keeper.or(self.focused);
        }

        self.was_there = there;
    }

    fn turn_to_the_section(&mut self, now: Instant) {
        let open = self.with_the_panel(|panel, around| panel.room_of_the_section(around));

        let Some(open) = open else {
            return;
        };
        let section = open.map(|(section, _)| section);

        if section != self.section {
            self.section = section;
            self.scrolled = 0.0;
            self.focused = None;
            self.rests();
            self.app.section_turned(section, &mut self.desk);
            self.take_back(now);
        }

        let view = section.and_then(|section| self.app.view_of_the_section(section));

        self.chapter = open.map(|(_, room)| room).filter(|_| view.is_some());
        self.view = view.unwrap_or(Element::Spread);
    }

    pub(super) fn is_on_the_panel(&self) -> bool {
        let is_in_the_chapter = || {
            self.pointed
                .zip(self.chapter)
                .is_some_and(|((x, y), chapter)| chapter.holds(x, y))
        };

        self.is_a_book()
            && self.dialog.is_none()
            && !is_in_the_chapter()
            && !self.is_on_the_title_bar()
    }

    pub(super) const fn is_typing_into_the_panel(&self) -> bool {
        self.chapter.is_none() || self.focused.is_none()
    }

    fn sketch(&mut self, now: Instant) {
        if self.is_apart() {
            self.sketch_apart(now);
            return;
        }

        self.lay_out();
        self.turn_to_the_section(now);
        self.take_the_fields();
        self.drops_submenus_without_a_menu();
        self.is_stale = false;

        let wear = self.worn(now);
        let is_covered = self.over.is_some() && !self.keeps_what_is_below();
        let has_a_dialog = self.dialog.is_some();

        let is_behind = is_covered || has_a_dialog;
        let window = self.room.window;
        let scrolled = match &self.over {
            _ if has_a_dialog => self.scrolled_behind,
            Some(Over::Leaf(open)) => open.scrolled_below(),
            _ => self.scrolled,
        };
        let is_on_a_bar = !has_a_dialog && self.has_a_leaf() && self.is_a_bar();

        let pointed = self
            .pointed
            .filter(|(x, y)| !is_behind || is_on_a_bar && window.holds(*x, *y));
        let part = self
            .tab_with_its_menu()
            .map(Part::Tab)
            .or_else(|| self.part_shown().filter(|_| !is_covered));

        let (measure, composing) = (self.measure.clone(), self.composing.clone());
        let mut on = self.new_sketch(&wear, &measure);

        on.composing = composing.reveal();

        let mut shown = self.draw_what_the_window_holds((scrolled, pointed, is_behind), &mut on);

        let cells = shown.as_ref().map_or_else(Vec::new, Page::cells);

        if let Some(page) = &shown
            && std::mem::replace(&mut self.side_ends, page.side_ends) != page.side_ends
        {
            if page.side_ends.is_none() || self.app.tabs().is_some() {
                self.sketch(now);
                return;
            }

            self.chrome = self.chrome.take().map(|chrome| self.over_its_side(chrome));
        }

        if let Some(dialog) = &self.dialog {
            on.mainland(window);

            let (page, card) = self.draw_the_dialog(dialog, &mut on);

            shown = Some(page);
            self.dialog_card = Some(card);
        } else if self.chrome.is_some() {
            self.take_the_title_bar(shown.get_or_insert_default());
        }

        if self.takes_up_the_page(shown, is_on_a_bar, now) {
            self.sketch(now);
            return;
        }

        if let Place::Panel { edge, .. } = self.app.place()
            && !self.is_afloat()
        {
            const OF_THE_LINE: f32 = 0.5;

            let thin = on.thin();
            let quiet = mixed(wear.bar, wear.line, OF_THE_LINE);

            let line = inner_side(edge, window, thin);

            for part in self.left_of_the_line(line) {
                on.fill(part, quiet, 0.0);
            }
        }

        self.presses_the_title_bar();
        self.draw_the_title_bar(part, &mut on);
        self.draw_what_lies_over(&mut on);

        if !self.raises_menus {
            self.draw_what_is_raised(&mut on);
            self.draws_the_submenus(&mut on);
        }

        if let Some(message) = &self.message {
            message.draw_above_the_foot(&self.room_for_messages(), &mut on);
        }

        if self.look().is_active || !self.extent.is_floating() {
            self.typed_at = on.typed_at;
        } else {
            self.typed_at = None;
        }

        self.shows(on, cells);
        self.sketch_what_is_raised(&wear);

        self.is_untold |= self.is_heard;
    }

    fn draw_what_the_window_holds(
        &mut self,
        (scrolled, pointed, is_behind): (f32, Option<(f32, f32)>, bool),
        on: &mut Sketch<'_>,
    ) -> Option<Page<A::Message>> {
        let window = self.room.window;

        if self.is_afloat() {
            self.draw_the_strip(on);
        } else if !self.is_see_through() {
            on.fill(window, on.wear.ground, 0.0);
        }

        self.app.draw_what_is_behind(window, on);

        if let Some(book) = self.app.book() {
            self.panel.get_or_insert_default().draw(
                &Around {
                    room: self.room,
                    book,
                    measure: &self.measure,
                },
                on,
            );
        }

        let (sheet, around) = if self.is_a_book() {
            (self.chapter?, (0.0, 0.0))
        } else {
            (self.room.body, around(self.app.place()))
        };

        Some(Page::drawn(
            &self.view,
            sheet,
            scrolled,
            &Look {
                around,
                is_in_the_middle: matches!(
                    self.app.place(),
                    Place::Panel {
                        edge: Edge::Top | Edge::Bottom,
                        ..
                    }
                ),
                is_a_list: false,
                pointed,
                focused: self.focused.filter(|_| !is_behind),
                is_led_by_keys: self.is_led_by_keys,
                held: self.held().filter(|_| !is_behind),
                slid: self.slid().filter(|_| !is_behind),
                copied: self.copied.map(|(who, _)| who),
                fields: &self.fields,
                editors: &self.editors,
                rows: &self.rows,
                regions: &self.regions,
                turned: &self.turned,
                canvases: &self.canvases,
                flight: self.flight(),
                band: self.band(),
                hung: self.hung_in_light(),
                landing: self.lands_in_a_field,
                striking: self.striking,
                shuffled: self.shuffled(),
                bar_held: self.bar_held(),
                hovered: self.rests_on.as_ref().map(|(who, _)| *who),
                swiped: self.swiped(),
                lifted: self.lifted(),
                takes_a_card: self.takes_a_card_at,
                slides: self.slides(),
                pages_come_from: self.pages_come_from,
                is_adrift: self.afloat.is_gliding(),
                shows_live_windows: false,
                peeked: self.peeked_tile(),
                previewed: self.peeking.shown(),
                marked: self.marked(),
                is_heard: self.is_heard,
                widened: self.widened(),
                lower_edge: None,
                joined: None,
                is_of_the_bar: false,
                raised: match &self.over {
                    Some(Over::Leaf(open)) => Some(open.name),
                    _ => None,
                },
            },
            on,
        ))
    }

    fn takes_up_the_page(
        &mut self,
        shown: Option<Page<A::Message>>,
        is_on_a_bar: bool,
        now: Instant,
    ) -> bool {
        self.below = None;

        let Some(page) = shown else {
            if self.follow_raised_owner(None) {
                return true;
            }

            if !self.has_a_leaf() {
                self.page = Page::default();
            }

            return false;
        };

        self.easels.clone_from(&page.easels);
        self.spots_of_the_bar = if is_on_a_bar {
            page.targets.iter().map(|target| target.rect).collect()
        } else {
            Vec::new()
        };

        if self.follow_raised_owner(Some(&page)) {
            return true;
        }

        if !self.has_a_leaf() {
            self.scrolled = page.scrolled;
            self.page = page;
            self.keep_the_regions();
            self.tell_what_was_marked();
            self.keep_where_input_is_taken();

            let has_been_followed =
                self.follow_the_cursor() | self.shows_who_has_the_keys() | self.follows_the_ends();
            let has_been_kept = self.keeps_what_is_under_the_pointer();

            return has_been_kept
                || self.shows_where_it_stands()
                || has_been_followed
                || self.sets_off(now)
                || self.looks_at_what_has_just_come(now);
        }

        if self.keeps_what_is_below() {
            self.below = Some(page);
        }

        false
    }

    fn presses_the_title_bar(&mut self) {
        let pressed = match self.holding {
            Some(Holding::Part(part)) if self.part_at() == Some(part) => Some(part),
            _ => None,
        };

        if let Some(chrome) = &mut self.chrome {
            chrome.presses(pressed);
        }
    }

    fn draw_the_title_bar(&self, part: Option<Part>, on: &mut Sketch<'_>) {
        let Some(chrome) = &self.chrome else {
            return;
        };
        let look = self.look();

        match self.tabs_on_the_bar() {
            Some(tabs) => {
                chrome.draw(&tabs, part, look, on);

                if let Some((room, about)) = chrome.room_of_the_name().zip(self.app.about()) {
                    let colour = if look.is_active {
                        on.wear.text
                    } else {
                        on.wear.faint
                    };
                    let ink = Ink::of(colour, on.wear.bar).bold();
                    let wide = on.measure.width_as(Size::Plain, true, about.name);

                    if wide <= room.width {
                        on.left(room, about.name, ink);
                    }
                }
            }

            None => {
                let title = self.app.title_over_the_side();
                let word = self.word_of_the_title();
                let look = ChromeLook {
                    is_active: look.is_active && word.is_none(),
                    ..look
                };

                if let Some(way) = self.way_to_the_title() {
                    chrome.draw_titled("", part, look, on);
                    self.draw_the_way_to_the_title(&way, &title, look.is_active, on);
                } else {
                    chrome.draw_titled(&title, part, look, on);

                    if let Some(word) = word {
                        self.draw_the_word_of_the_title(&word, on);
                    }

                    if let Some(beside) = self.app.title_beside() {
                        chrome.draw_beside_the_title(&title, &beside, on);
                    }
                }
            }
        }

        self.draw_what_lies_behind_the_icon(on);

        if let Some(icon) = self.icon() {
            chrome.draw_the_icon(&icon, on);
        }

        self.draw_the_title_buttons(on);
    }

    fn draw_what_lies_over(&self, on: &mut Sketch<'_>) {
        let window = self.room.window;

        match &self.over {
            Some(Over::Menu(_) | Over::Leaf(_)) | None => {}

            Some(Over::Question(question)) => {
                on.mainland(window);
                question.draw(&self.room, on);
            }

            Some(Over::Palette(palette)) => {
                on.mainland(window);
                palette.draw(&self.room, on);
            }
        }
    }

    fn shows(&mut self, mut on: Sketch<'_>, mut cells: Vec<PlacedCells>) {
        if self.extent.has_an_edge() {
            let thin = on.thin();

            on.border(self.room.window, on.wear.line, self.extent.radius(), thin);
        }

        let here = cells.len();

        cells.extend(self.cells_of_the_page_before(&cells));
        self.cells_here = here;

        let shapes = on.finished();

        self.is_unseen |= shapes != self.shapes || cells != self.cells;
        self.shapes = shapes;
        self.cells = cells;
    }

    fn cells_of_the_page_before(&self, now: &[PlacedCells]) -> Vec<PlacedCells> {
        let number = |placed: &PlacedCells| placed.place.picture().number();
        let (here, before) = self.cells.split_at(self.cells_here.min(self.cells.len()));

        let is_the_same_page = here.iter().map(number).eq(now.iter().map(number));

        if is_the_same_page { before } else { here }
            .iter()
            .filter(|placed| now.iter().all(|now| number(now) != number(placed)))
            .cloned()
            .collect()
    }

    fn sketch_what_is_raised(&mut self, wear: &Wear) {
        let of_the_page = Wear {
            ground: self.ground_of_a_page,
            ..*wear
        };
        let wear = if self.raises_out_of_the_bar() {
            &of_the_page
        } else {
            wear
        };

        if self.to_raise().is_some() {
            let measure = self.measure_for_what_is_raised().clone();
            let composing = std::mem::take(&mut self.composing);
            let mut on = self.new_sketch(wear, &measure);

            on.composing = composing.reveal();
            self.draw_what_is_raised(&mut on);
            self.risen_typed_at = on.typed_at;

            let shapes = on.finished();

            self.is_risen_unseen |= shapes != self.risen;
            self.risen = shapes;
            self.composing = composing;
            self.keep_where_windows_are_seen();
            self.sketches_the_submenus(wear);
        } else {
            self.risen_typed_at = None;
        }
    }

    pub fn moves_as(&mut self, motion: &Motion) {
        self.only_fades = motion.only_fades();
        self.pace = motion.pace_inside() as f32;
        self.cards_come_from = motion.cards_come_from();
        self.pages_come_from = motion.pages_come_from();
    }

    fn slides(&self) -> f32 {
        match &self.view {
            Element::Pile(pile) if pile.lies == Lies::Start => -self.cards_come_from,
            Element::Pile(pile) if pile.lies == Lies::End => self.cards_come_from,
            _ => 0.0,
        }
    }

    pub fn grows_from(&self) -> Option<GrowsFrom> {
        match &self.view {
            Element::Pile(pile) => Some(pile.grows_from),
            _ => None,
        }
    }

    fn keep_where_input_is_taken(&mut self) {
        if let Some(strip) = self.where_its_strip_takes_input() {
            self.takes = vec![self.extent.on_the_surface(strip)];
            return;
        }

        if let Some(card) = self.card_of_a_prompt_that_waits() {
            self.takes = vec![self.extent.on_the_surface(card)];
            return;
        }

        if self.app.lets_presses_through() {
            self.takes = self
                .page
                .afloat
                .iter()
                .map(|card| self.extent.on_the_surface(*card))
                .collect();
            return;
        }

        if matches!(self.app.place(), Place::Keyboard { .. }) {
            let window = self.extent.window();
            let card = self.app.card(window, &self.measure).unwrap_or(window);

            self.takes = vec![self.extent.on_the_surface(card)];
            return;
        }

        if !self.app.place().shows_cards() {
            return;
        }

        self.takes = self
            .page
            .cards
            .iter()
            .map(|(_, rect, _)| {
                self.extent
                    .on_the_surface(rect.shared_with(&self.page.view))
            })
            .collect();
    }

    fn card_of_a_prompt_that_waits(&self) -> Option<Rect> {
        self.page
            .prompt
            .filter(|_| self.app.waits_for_an_answer() && self.over.is_none())
    }

    pub fn takes_input_at(&self) -> Option<&[vde_core::Rect]> {
        let is_taken_in_parts = self.app.place().shows_cards()
            || matches!(self.app.place(), Place::Keyboard { .. })
            || self.is_afloat()
            || self.app.lets_presses_through()
            || self.card_of_a_prompt_that_waits().is_some();

        is_taken_in_parts.then_some(&self.takes)
    }

    pub fn took_the_keys(&mut self, now: Instant) {
        if self.app.place() == Place::Window {
            self.app.keys_came(&mut self.desk);
            self.take_back(now);
        }
    }

    pub fn left_the_keys(&mut self, now: Instant) {
        match self.app.place() {
            Place::Notices => self.focused = None,
            Place::Window => {}
            _ => return,
        }

        self.app.keys_left(&mut self.desk);
        self.take_back(now);
    }

    fn part_shown(&self) -> Option<Part> {
        match self.holding {
            Some(Holding::Part(part)) => Some(part),
            Some(_) => None,
            None => self.part_at(),
        }
    }

    fn part_at(&self) -> Option<Part> {
        let (x, y) = self.pointed?;

        self.chrome
            .as_ref()?
            .part_at(x, y)
            .filter(|part| !matches!(part, Part::Own(_)))
            .filter(|part| {
                *part != Part::Empty
                    || !(self.is_on_the_way_to_the_title((x, y))
                        || self.is_on_the_word_of_the_title((x, y)))
            })
    }

    fn deed(&self, who: u64) -> Option<Deed<A::Message>> {
        self.page.of(who).map(|target| target.deed.clone())
    }

    pub fn pane(&self) -> Option<Pane> {
        self.app.pane()
    }

    pub fn pane_of_what_is_raised(&self) -> Option<Pane> {
        match (&self.over, self.app.place()) {
            (Some(Over::Leaf(_)), Place::Panel { .. }) => Some(Pane::Card),
            _ => Some(Pane::Menu),
        }
    }

    pub fn is_see_through(&self) -> bool {
        matches!(
            self.app.place(),
            Place::Overlay | Place::Notices | Place::Level | Place::List | Place::Keyboard { .. }
        ) || self.is_afloat()
    }

    pub fn height_of_the_page(&self) -> Option<u32> {
        let place = self.app.place();

        matches!(
            place,
            Place::Notices | Place::Level | Place::List | Place::Keyboard { .. }
        )
        .then(|| {
            let width = self.extent.window().width;
            let height = Page::height_of(&self.view, width, around(place), &self.measure);

            (height / self.extent.factor()).ceil() as u32
        })
    }

    pub fn is_a_book(&self) -> bool {
        self.app.book().is_some()
    }
}

fn view_of<A: App>(app: &A) -> Element<A::Message> {
    let view = app.view();

    if app.place() != Place::Window || !app.has_settings() {
        return view;
    }

    let shown = match app.settings_tab() {
        SettingsTab::InFront => (1, "settings"),
        SettingsTab::Behind | SettingsTab::Closed => (0, "app"),
    };

    Element::tab_of("the app and its settings", shown, view)
}

fn nobody_looks_into_this_process() {
    static IS_DONE: Once = Once::new();

    IS_DONE.call_once(|| {
        if let Err(errno) = set_dumpable_behavior(DumpableBehavior::NotDumpable) {
            eprintln!("other programs may look at the secret that is typed: {errno}");
        }
    });
}

fn worn_at(place: Place, theme: Theme) -> Wear {
    let wear = Wear::of(theme);

    match place {
        Place::Panel { .. } => Wear {
            ground: wear.bar,
            ..wear
        },
        Place::Wallpaper | Place::Lock | Place::Cover => Wear {
            ground: wear.floor,
            ..wear
        },
        Place::Window
        | Place::Overlay
        | Place::Notices
        | Place::Level
        | Place::List
        | Place::Keyboard { .. }
        | Place::NoneYet => wear,
    }
}

const fn around(place: Place) -> (f32, f32) {
    match place {
        Place::Window | Place::Overlay | Place::Lock | Place::NoneYet => (AROUND, AROUND),
        Place::Wallpaper | Place::Cover | Place::Keyboard { .. } => (0.0, 0.0),
        Place::Notices => (8.0, 8.0),
        Place::Level | Place::List => (12.0, 12.0),

        Place::Panel { .. } => (AROUND_A_DOCK, AROUND_A_DOCK),
    }
}

fn inner_side(edge: Edge, panel: Rect, thin: f32) -> Rect {
    match edge {
        Edge::Top => Rect::new(panel.x, panel.bottom() - thin, panel.width, thin),
        Edge::Bottom => Rect::new(panel.x, panel.y, panel.width, thin),
        Edge::Left => Rect::new(panel.right() - thin, panel.y, thin, panel.height),
        Edge::Right => Rect::new(panel.x, panel.y, thin, panel.height),
    }
}

type Commanded<M> = (
    Vec<Entry<Meant<M>>>,
    Vec<Option<Picture>>,
    Vec<Vec<Beside<Meant<M>>>>,
    Vec<Standing>,
);

fn entries_of<M>(commands: Vec<Command<M>>, about: Option<About>) -> Commanded<M> {
    let mut all: Commanded<M> = (Vec::new(), Vec::new(), Vec::new(), Vec::new());

    for mut command in commands {
        let beside = std::mem::take(&mut command.beside)
            .into_iter()
            .map(|beside| Beside {
                icon: beside.icon,
                is_on: beside.is_on,
                means: Meant::ByTheApp(beside.means),
            })
            .collect();

        all.1.push(command.picture.take());
        all.2.push(beside);
        all.3.push(command.standing);
        all.0.push(by_the_app(Entry::from(command)));
    }

    if let Some(about) = about {
        all.1.push(None);
        all.2.push(Vec::new());
        all.3.push(Standing::AsSought);
        all.0.push(Entry {
            means: Meant::TheAbout,
            icon: Icon::Info,
            text: words::about_name(about.name),
            about: String::new(),
            chords: Vec::new(),
            marked: None,
        });
    }

    all
}

fn by_the_app<M>(entry: Entry<M>) -> Entry<Meant<M>> {
    Entry {
        means: Meant::ByTheApp(entry.means),
        icon: entry.icon,
        text: entry.text,
        about: entry.about,
        chords: entry.chords,
        marked: entry.marked,
    }
}

fn all_by_the_app<M>(groups: Vec<Vec<Entry<M>>>) -> Vec<Vec<Entry<Meant<M>>>> {
    groups
        .into_iter()
        .map(|group| group.into_iter().map(by_the_app).collect())
        .collect()
}

fn swept<M>(sweep: Option<(&'static str, M)>) -> Option<(&'static str, Meant<M>)> {
    sweep.map(|(text, means)| (text, Meant::ByTheApp(means)))
}

#[cfg(test)]
mod tests;
