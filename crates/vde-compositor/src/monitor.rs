use std::{
    borrow::Cow,
    cell::RefCell,
    collections::BTreeMap,
    mem,
    os::fd::{AsFd, BorrowedFd, OwnedFd},
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use vde_color::{
    Calibration, Conversion, Described, Display, Filter, Measured, Primaries, half_a_step_of,
};
use vde_config::{Allowed, ColourRange, Screen as Wished, Stands, Varies};
use vde_core::{Rect, Rgba, Scale, Size, Turn};
use vde_edid::HdrLight;
use vde_pace::{Refresh, Underway};
use vde_render::{Canvas, Depth, Glass, Half, Onto, Place, Quad, Renderer, Scene};

use crate::{
    above::{Above, Next, Pointed},
    error::{Error, Result},
    fineness::{Fineness, Offered},
    images::Images,
    outside::kms::{self, Crtc, Glow, Laid, Layers, Level, Output, Picture, Pointing, Raised},
    planned::{Planned, Plans, Way},
    raised::{Pace, Raise, Raising, Refusals, Spot, Up},
    rhythm::Rhythm,
    screen::Screen,
    serve::{self, now},
    shapes::{Pointers, Shapes},
    shell::{Attached, Due, Fence, Filling, Haste, HeadShown, Shown, SurfaceId, Table},
    stage::Stage,
    titles::Letterhead,
    trouble::Trouble,
};

pub struct Wishes {
    pub head: Letterhead,
    pub ground: Rgba,
    pub accent: Rgba,
    pub pointer: Pointers,
    pub screens: BTreeMap<String, Wished>,
    pub measured: BTreeMap<String, Arc<Measured>>,
    pub lights_all: bool,
}

#[derive(Clone, Debug, PartialEq)]
struct Colouring {
    display: Display,
    calibration: Option<Calibration>,
}

impl Colouring {
    fn drawn(&self, has_table: bool) -> Display {
        match &self.calibration {
            Some(calibration) if !has_table => self.display.calibrated(calibration),
            _ => self.display.clone(),
        }
    }

    fn table(&self, warmth: Option<f64>, length: usize) -> Option<Vec<[u16; 3]>> {
        self.display
            .table(warmth, self.calibration.as_ref(), length)
    }

    fn takes_pictures_as_written(&self, has_table: bool) -> bool {
        let is_calibrated_by_the_pass = self.calibration.is_some() && !has_table;

        self.display == Display::SRGB && !is_calibrated_by_the_pass
            || self.display.is_hdr() && self.display.white.is_none()
    }
}

impl Wishes {
    fn colouring_on(&self, screen: &str, told: &Display, hdr: Option<HdrLight>) -> Colouring {
        const USUAL_MOST_NITS: f64 = 400.0;

        let wished = self.on(screen);
        let measured = self.measured.get(screen).filter(|_| wished.is_corrected);

        let (display, calibration) = if let Some(hdr) = hdr.filter(|_| wished.is_hdr) {
            let display = Display::hdr(
                told.primaries,
                f64::from(wished.white_nits.max(1)),
                hdr.least_nits.unwrap_or_default(),
                hdr.most_nits.unwrap_or(USUAL_MOST_NITS),
            );

            (display, None)
        } else if let Some(measured) = measured {
            (measured.display.clone(), measured.calibration.clone())
        } else if !wished.is_corrected {
            (Display::SRGB, None)
        } else {
            (told.clone(), None)
        };

        Colouring {
            display: match wished.white_kelvin() {
                Some(kelvin) => display.whitened(kelvin),
                None => display,
            },
            calibration,
        }
    }

    fn scale_on(&self, screen: &str, fitting: Scale) -> Scale {
        self.on(screen)
            .scale
            .and_then(Scale::nearest)
            .unwrap_or(fitting)
    }

    pub fn on(&self, screen: &str) -> Wished {
        self.screens.get(screen).cloned().unwrap_or_default()
    }
}

const THIRD_IS_KEPT_FOR: Duration = Duration::from_secs(10);
const THIRD_IS_TRIED_AGAIN_AFTER: Duration = Duration::from_secs(60);

struct Easel {
    canvas: Canvas,
    first: Picture,
    second: Picture,
    third: Option<Picture>,
}

impl Easel {
    fn on(
        output: &Output,
        renderer: &Renderer,
        display: &Display,
        turn: Turn,
        fineness: Fineness,
    ) -> Result<Self> {
        let depth = fineness.depth(display.is_hdr());
        let modifiers = match depth {
            Depth::Ten => &output.deep_modifiers,
            Depth::Eight | Depth::Half => &output.modifiers,
        };
        let onto = Onto {
            size: output.size(),
            depth,
            turn,
        };

        let canvas = renderer.canvas_onto(onto, modifiers, display)?;
        let picture = |half| Ok::<_, Error>(output.picture(&canvas.exported(half)?)?);

        Ok(Self {
            first: picture(Half::First)?,
            second: picture(Half::Second)?,
            third: None,
            canvas,
        })
    }

    fn as_fine_as_it_gets(
        output: &Output,
        renderer: &Renderer,
        display: &Display,
        turn: Turn,
        fineness: Fineness,
    ) -> Result<(Self, Fineness)> {
        match Self::on(output, renderer, display, turn, fineness) {
            Ok(easel) => Ok((easel, fineness)),

            Err(error) if !display.is_hdr() && fineness == Fineness::Ten => {
                tracing::warn!(
                    screen = output.connector.name,
                    error = &error as &dyn std::error::Error,
                    "the screen is not drawn in ten bits a colour"
                );

                let easel = Self::on(output, renderer, display, turn, Fineness::Eight)?;

                Ok((easel, Fineness::Eight))
            }

            Err(error) => Err(error),
        }
    }

    fn picture(&self, place: Place) -> Result<&Picture> {
        match place {
            Place::First => Ok(&self.first),
            Place::Second => Ok(&self.second),
            Place::Third => self
                .third
                .as_ref()
                .ok_or_else(|| vde_render::Error::from(vde_vk::Error::NoThird).into()),
        }
    }

    fn gets_a_third(&mut self, output: &Output) -> Result<()> {
        self.canvas.gets_a_third()?;
        self.third = Some(output.picture(&self.canvas.exported(Place::Third)?)?);
        Ok(())
    }

    fn lets_go_of_the_third(&mut self) -> Result<()> {
        self.third = None;
        Ok(self.canvas.lets_go_of_the_third()?)
    }
}

enum Comes {
    Drawn,
    AsItIs(AsItIs),
}

#[derive(Clone)]
pub struct AsItIs {
    pub surface: SurfaceId,
    pub picture: Rc<Picture>,
    pub lender: Rc<Attached>,
    pub recoloured: Option<Planned>,
}

impl AsItIs {
    fn laid(&self) -> Laid<'_> {
        Laid {
            picture: &self.picture,
            pipeline: self
                .recoloured
                .as_ref()
                .map(|recoloured| &recoloured.through),
            ready: None,
            changed: &[],
        }
    }
}

pub enum Whole<'a> {
    Drawn(&'a Scene),
    DrawnBefore,
    AsItIs(AsItIs),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Course {
    Taken,
    Refused,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Blamed {
    Depth,
    Table,
    Hdr,
    Range,
    Pointer,
    Varying,
    Raised,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Tried {
    depth: bool,
    table: bool,
    hdr: bool,
    range: bool,
    pointer: bool,
    varying: bool,
    another_format: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Then {
    TryAgain,
    GoWithout(Blamed),
    GiveUp,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Patience {
    refused_in_a_row: u8,
}

pub struct Monitor {
    pub rhythm: Rhythm,
    pub stage: Stage,
    pub scale: Scale,
    pub shapes: Shapes,
    pub trouble: Trouble,
    easel: Easel,
    is_without_an_easel: bool,
    turn: Turn,
    was_ever_lit: bool,
    stands: Option<Stands>,
    is_main: bool,
    images: Images,
    third_drawn_at: Duration,
    has_no_third_until: Duration,
    is_left_to_the_flip: bool,
    ground: Rgba,
    accent: Rgba,
    fitting: Scale,
    model: Option<String>,
    period: Duration,
    fixed: Refresh,
    variable: Option<Refresh>,
    varies: Varies,
    filled: Option<Filling>,
    filled_in: Option<Described>,
    tears: bool,
    refused_at_once: u8,
    varies_now: Option<bool>,
    waiting: Due,
    waiting_ahead: Due,
    drawing: Option<OwnedFd>,
    unready: Vec<Fence>,
    above: Option<Above>,
    is_stale: bool,
    holds_the_pointer: bool,
    holds_it_ahead: bool,
    comes: Option<Comes>,
    follows_what_was_drawn: bool,
    shown: Option<AsItIs>,
    colours: Display,
    colouring: Colouring,
    without_hdr: Colouring,
    hdr: Option<HdrLight>,
    was_hdr_refused: bool,
    range: ColourRange,
    was_range_refused: bool,
    filter: Filter,
    glass: Option<Glass>,
    lent: Option<Table>,
    fineness: Fineness,
    was_depth_refused: bool,
    was_table_refused: bool,
    takes_otherwise: bool,
    was_varying_refused: bool,
    above_at_rest: Option<Above>,
    patience: Patience,
    raising: Raising<AsItIs>,
    refused_whole: Refusals,
    plans: RefCell<Plans>,
    is_the_raised_stale: bool,
    patience_with_the_raised: Patience,
    output: Output,
}

impl Blamed {
    const ALL: [Self; 6] = [
        Self::Depth,
        Self::Table,
        Self::Hdr,
        Self::Range,
        Self::Pointer,
        Self::Varying,
    ];

    const fn is_told(self) -> &'static str {
        match self {
            Self::Depth => "the screen goes without ten bits a colour from now on",

            Self::Table => {
                "the night light and a calibration are drawn with the pictures from now on"
            }

            Self::Hdr => "the screen goes without HDR from now on",
            Self::Range => "the screen goes without a chosen colour range from now on",
            Self::Pointer => "the pointer is drawn with the rest from now on",
            Self::Varying => "the refresh stays fixed from now on",
            Self::Raised => "every program's picture is drawn with the rest from now on",
        }
    }
}

impl Tried {
    fn blamed(self) -> Option<Blamed> {
        let is_to_blame = |blamed: &Blamed| match blamed {
            Blamed::Depth => self.depth,
            Blamed::Table => self.table,
            Blamed::Hdr => self.hdr,
            Blamed::Range => self.range,
            Blamed::Pointer => self.pointer,
            Blamed::Varying => self.varying,
            Blamed::Raised => false,
        };

        Blamed::ALL
            .into_iter()
            .find(is_to_blame)
            .or_else(|| self.another_format.then_some(Blamed::Depth))
    }
}

impl Patience {
    const fn after(&mut self, was_ever_lit: bool, blamed: Option<Blamed>) -> Then {
        const IN_A_ROW: u8 = 3;

        self.refused_in_a_row += 1;

        if was_ever_lit && self.refused_in_a_row < IN_A_ROW {
            return Then::TryAgain;
        }

        self.refused_in_a_row = 0;

        match blamed {
            Some(blamed) => Then::GoWithout(blamed),
            None => Then::GiveUp,
        }
    }
}

impl Monitor {
    pub fn on(
        mut output: Output,
        renderer: &Renderer,
        wishes: &Wishes,
        may_be_deep: bool,
    ) -> Result<Self> {
        let mode = output.mode();
        let screen = Screen::on(&output.connector, mode).ok_or(Error::NoRefresh)?;
        let wished = wishes.on(&output.connector.name);
        let refresh = Refresh::fixed(screen.mode.period).ok_or(Error::NoRefresh)?;
        let colours = screen.colours.display();
        let hdr = screen
            .hdr
            .filter(|light| light.takes_pq && output.can_glow());

        let colouring = wishes.colouring_on(&output.connector.name, &colours, hdr);
        let without_hdr = wishes.colouring_on(&output.connector.name, &colours, None);

        output.glows(glow_of(&colouring.display, hdr).as_ref())?;
        output.ranges(Some(range_of(wished.range)));

        let turn = wished.turned;
        let scale = wishes.scale_on(&output.connector.name, screen.scale);
        let drawn = colouring.drawn(output.table_length().is_some());

        let above = Above::on(&output, renderer, &drawn, turn).unwrap_or_else(|error| {
            tracing::warn!(
                screen = output.connector.name,
                error = &error as &dyn std::error::Error,
                "the pointer is drawn with the rest"
            );
            None
        });

        let wanted = if may_be_deep {
            Fineness::of(Offered {
                bits_of_the_screen: screen.bits_of_a_colour,
                is_sent_by_the_card: output.takes_ten_bits(),
                is_drawn: is_drawn_in_ten_bits(&output, renderer),
                is_dithered_by_the_card: output.dithers_for_the_cable(),
            })
        } else {
            Fineness::Eight
        };
        let (easel, fineness) = Easel::as_fine_as_it_gets(&output, renderer, &drawn, turn, wanted)?;

        output.deepens(fineness.is_deep_over_the_cable());
        tracing::debug!(
            screen = output.connector.name,
            bits_of_the_screen = screen.bits_of_a_colour,
            ?fineness,
            "how finely colours go to a screen"
        );

        let stage = Stage::own(&output.connector.name, turn.size(output.size()), scale);

        let mut monitor = Self {
            rhythm: Rhythm::new(refresh, screen.mode.blank),
            scale,
            stage,
            shapes: Shapes::of(&wishes.pointer, scale),
            trouble: Trouble::default(),
            easel,
            is_without_an_easel: false,
            turn,
            was_ever_lit: false,
            stands: wished.stands,
            is_main: wished.is_main,
            images: Images::new(),
            third_drawn_at: Duration::ZERO,
            has_no_third_until: Duration::ZERO,
            is_left_to_the_flip: false,
            ground: wishes.ground,
            accent: wishes.accent,
            fitting: screen.scale,
            model: screen.model,
            period: screen.mode.period,
            fixed: refresh,
            variable: Some(screen.refresh).filter(|refresh| refresh.varies()),
            varies: wished.varies,
            filled: None,
            filled_in: None,
            tears: wished.tears,
            refused_at_once: 0,
            varies_now: None,
            waiting: Due::default(),
            waiting_ahead: Due::default(),
            drawing: None,
            unready: Vec::new(),
            above,
            is_stale: true,
            holds_the_pointer: false,
            holds_it_ahead: false,
            comes: None,
            follows_what_was_drawn: false,
            shown: None,
            colours,
            colouring,
            without_hdr,
            hdr,
            was_hdr_refused: false,
            range: wished.range,
            was_range_refused: false,
            filter: Filter::default(),
            glass: None,
            lent: None,
            fineness,
            was_depth_refused: false,
            was_table_refused: false,
            takes_otherwise: false,
            was_varying_refused: false,
            above_at_rest: None,
            patience: Patience::default(),
            raising: Raising::new(),
            refused_whole: Refusals::new(),
            plans: RefCell::default(),
            is_the_raised_stale: false,
            patience_with_the_raised: Patience::default(),
            output,
        };

        monitor.lay_the_table();
        Ok(monitor)
    }

    pub fn heed(&mut self, wishes: &Wishes, renderer: &Renderer) {
        let wished = wishes.on(self.name());
        let scale = wishes.scale_on(self.name(), self.fitting);

        if !self.is_repeating() {
            self.stage.scale = scale;
        }

        self.shapes.heed(&wishes.pointer, self.stage.scale);
        self.scale = scale;
        self.ground = wishes.ground;
        self.accent = wishes.accent;
        self.varies = wished.varies;
        self.tears = wished.tears;
        self.stands = wished.stands;
        self.is_main = wished.is_main;
        self.choose_a_refresh();
        self.was_hdr_refused = false;
        self.without_hdr = wishes.colouring_on(self.name(), &self.colours, None);
        self.correct_for(
            wishes.colouring_on(self.name(), &self.colours, self.hdr),
            renderer,
        );

        if self.range != wished.range {
            self.range = wished.range;
            self.was_range_refused = false;
            self.output.ranges(Some(range_of(self.range)));
        }

        self.has_changed();
    }

    pub fn is_drawn_by(&mut self, renderer: &Renderer) -> Result<()> {
        let filter = self.filter_to_draw();
        let display = self.drawn_display();

        let (easel, fineness) = self.easel_for(renderer, &display, filter)?;

        let above = match &self.above {
            Some(_) => Above::on(&self.output, renderer, &display, self.turn)?,
            None => None,
        };

        self.darken()?;
        self.is_drawn_on(easel, fineness);
        self.is_without_an_easel = false;
        self.above = above;
        self.above_at_rest = None;
        self.shapes.forget_what_is_drawn();

        if let Some(above) = &mut self.above {
            above.corrects_for(&display, filter)?;
        }

        self.has_changed();
        Ok(())
    }

    fn easel_for(
        &self,
        renderer: &Renderer,
        display: &Display,
        filter: Filter,
    ) -> Result<(Easel, Fineness)> {
        let (mut easel, fineness) =
            Easel::as_fine_as_it_gets(&self.output, renderer, display, self.turn, self.fineness)?;

        easel.canvas.corrects_for(display, filter)?;
        Ok((easel, fineness))
    }

    fn is_drawn_on(&mut self, easel: Easel, fineness: Fineness) {
        self.easel = easel;
        self.images = Images::new();
        self.fineness = fineness;
        self.output.deepens(fineness.is_deep_over_the_cable());
    }

    pub const fn is_without_an_easel(&self) -> bool {
        self.is_without_an_easel
    }

    pub fn waits_for_an_easel(&mut self) {
        self.is_without_an_easel = true;
        self.has_changed();
    }

    fn is_known_to_need_drawing(&self) -> bool {
        let may_show_what_fills = self
            .filled_in
            .is_some_and(|written| self.way_of(Level::Screen, &written).is_some());

        self.is_stale && !may_show_what_fills
    }

    pub fn starts(&mut self, now: Duration) -> Option<Duration> {
        if self.is_known_to_need_drawing() {
            self.rhythm.draws();
        }

        self.rhythm.may_go_ahead(self.may_go_ahead(now));

        match self.trouble.waits_until(now) {
            Some(tries_at) => (!self.rhythm.is_at_rest()).then_some(tries_at),
            None => self.rhythm.starts(now).or_else(|| self.starts_ahead(now)),
        }
    }

    fn may_go_ahead(&self, now: Duration) -> bool {
        matches!(self.comes, Some(Comes::Drawn))
            && self.raising.surface().is_none()
            && self.output.is_lit()
            && !self.is_without_an_easel
            && self.has_no_third_until <= now
    }

    fn starts_ahead(&self, now: Duration) -> Option<Duration> {
        let has_to_be_drawn = self.is_stale || self.holds_the_pointer || self.above.is_none();

        self.rhythm
            .starts_ahead(now)
            .filter(|_| has_to_be_drawn && !self.is_left_to_the_flip)
    }

    pub const fn is_left_to_the_flip(&self) -> bool {
        self.is_left_to_the_flip
    }

    pub const fn leaves_the_next_to_the_flip(&mut self) {
        self.is_left_to_the_flip = true;
    }

    pub const fn has_one_waiting(&self) -> bool {
        self.images.waits().is_some()
    }

    pub fn has_a_third_image(&mut self, now: Duration) -> bool {
        if self.easel.third.is_some() {
            return true;
        }

        match self.easel.gets_a_third(&self.output) {
            Ok(()) => {
                tracing::debug!(
                    screen = self.name(),
                    "frames take longer than a beat and are drawn into three images"
                );
                true
            }

            Err(error) => {
                tracing::warn!(
                    screen = self.name(),
                    error = &error as &dyn std::error::Error,
                    "frames that take longer than a beat are shown every second beat"
                );
                self.goes_without_a_third(now);
                false
            }
        }
    }

    fn goes_without_a_third(&mut self, now: Duration) {
        self.has_no_third_until = now + THIRD_IS_TRIED_AGAIN_AFTER;

        if let Err(error) = self.easel.lets_go_of_the_third() {
            tracing::debug!(
                screen = self.name(),
                error = &error as &dyn std::error::Error,
                "a third image is kept until the screen is drawn anew"
            );
        }
    }

    pub fn lets_go_of_the_third_at(&self) -> Option<Duration> {
        let is_free = self.easel.third.is_some()
            && self.output.is_lit()
            && self.rhythm.under_way().is_none()
            && !self.images.is_used(Place::Third);

        is_free.then(|| self.third_drawn_at + THIRD_IS_KEPT_FOR)
    }

    pub fn lets_go_of_what_it_can_spare(&mut self, now: Duration) {
        if self.lets_go_of_the_third_at().is_some() {
            self.goes_without_a_third(now);
        }
    }

    pub fn lets_go_of_the_third(&mut self, now: Duration) -> Result<()> {
        if self.lets_go_of_the_third_at().is_some_and(|at| at <= now) {
            self.easel.lets_go_of_the_third()?;
        }

        Ok(())
    }

    pub fn is_overdue_at(&self) -> Option<Duration> {
        self.rhythm.is_overdue_at(kms::A_FLIP_COMES_WITHIN)
    }

    pub fn was_never_shown(&mut self, now: Duration) -> bool {
        let Self {
            rhythm,
            drawing,
            unready,
            ..
        } = self;

        rhythm.was_never_shown(kms::A_FLIP_COMES_WITHIN, now, || {
            drawing.is_none() && are_reached(unready)
        })
    }

    pub fn all_lent(&self) -> Vec<AsItIs> {
        let comes = match &self.comes {
            Some(Comes::AsItIs(theirs)) => Some(theirs),
            Some(Comes::Drawn) | None => None,
        };
        let raised = self.raising.all_up().map(|up| &up.lent);

        self.shown
            .iter()
            .chain(comes)
            .chain(raised)
            .cloned()
            .collect()
    }

    pub fn missed_a_frame(&mut self, now: Duration) -> bool {
        self.follows_what_was_drawn = false;
        self.is_stale = true;
        self.images.was_refused();
        self.rhythm.had_a_failed_frame();
        self.trouble.failed(now)
    }

    pub fn goes_without_hdr(&mut self, renderer: &Renderer) -> bool {
        let gives_in = self.was_hdr_refused && self.colouring.display.is_hdr();

        if gives_in {
            self.correct_for(self.without_hdr.clone(), renderer);
            self.was_hdr_refused &= !self.colouring.display.is_hdr();
            self.has_changed();
        }

        gives_in
    }

    pub fn is_deep_without_being_asked(&self) -> bool {
        self.fineness.is_deep_over_the_cable() && !self.colouring.display.is_hdr()
    }

    pub fn goes_without_a_refused_depth(&mut self, renderer: &Renderer) {
        if mem::take(&mut self.was_depth_refused) {
            self.gives_up_ten_bits(renderer);
        }
    }

    pub fn gives_up_ten_bits(&mut self, renderer: &Renderer) {
        if !self.is_deep_without_being_asked() {
            return;
        }

        let was_drawn_in = mem::replace(&mut self.fineness, Fineness::Eight).depth(false);
        let shallower = (was_drawn_in != self.fineness.depth(false))
            .then(|| self.easel_for(renderer, &self.drawn_display(), self.filter_to_draw()))
            .transpose();

        match self.darken().and(shallower) {
            Ok(Some((easel, fineness))) => self.is_drawn_on(easel, fineness),
            Ok(None) => {}

            Err(error) => tracing::warn!(
                screen = self.name(),
                error = &error as &dyn std::error::Error,
                "the screen is drawn in ten bits a colour and sent in eight"
            ),
        }

        self.output.deepens(false);
        self.has_changed();
    }

    fn correct_for(&mut self, colouring: Colouring, renderer: &Renderer) {
        if self.colouring == colouring {
            return;
        }

        let has_table = self.table_length().is_some();
        let filter = self.filter_to_draw();
        let before = mem::replace(&mut self.colouring, colouring);

        let was = before.drawn(has_table);
        let is = self.drawn_display();
        let mut screen = Recolouring {
            monitor: self,
            renderer,
        };

        match recoloured(&mut screen, (&was, &is), filter) {
            Ok(()) => self.lay_the_table(),

            Err(error) => {
                self.colouring = before;
                tracing::warn!(
                    screen = self.name(),
                    error = &error as &dyn std::error::Error,
                    "the colours stay as they were"
                );
            }
        }
    }

    fn drawn_display(&self) -> Display {
        self.colouring.drawn(self.table_length().is_some())
    }

    pub fn described(&self) -> Described {
        self.colouring.display.described()
    }

    pub fn room(&self) -> f64 {
        self.drawn_display().room()
    }

    fn lets_pictures_through(&self) -> bool {
        self.turn == Turn::Upright && self.filter_to_draw().is_none() && self.glass.is_none()
    }

    fn takes_pictures_as_written(&self) -> bool {
        self.colouring
            .takes_pictures_as_written(self.table_length().is_some())
    }

    fn may_take_any(&self, level: Level) -> bool {
        self.lets_pictures_through()
            && (self.takes_pictures_as_written() || self.output.changes_colours(level))
    }

    pub fn way_of(&self, level: Level, written: &Described) -> Option<Way> {
        if !self.may_take_any(level) {
            return None;
        }

        if self.takes_pictures_as_written() && written.is_written_like(&self.described()) {
            return Some(Way::AsWritten);
        }

        if !self.output.changes_colours(level) {
            return None;
        }

        let bits = self.bits_it_is_drawn_in();
        let conversion = Conversion::between(written, &self.drawn_display()).ok()?;

        self.plans
            .borrow_mut()
            .for_the(level, conversion, bits, |conversion| {
                self.output
                    .pipeline(level, conversion, half_a_step_of(bits))
                    .inspect_err(|error| {
                        tracing::debug!(
                            screen = self.name(),
                            ?level,
                            error = error as &dyn std::error::Error,
                            "a program's picture is drawn for its colours"
                        );
                    })
                    .ok()
            })
            .map(Way::Recoloured)
    }

    fn bits_it_is_drawn_in(&self) -> u32 {
        match self.fineness.depth(self.colouring.display.is_hdr()) {
            Depth::Eight => 8,
            Depth::Ten | Depth::Half => 10,
        }
    }

    pub fn recolours(&self, pointed: Option<&Pointed>) -> bool {
        let Some(pointed) = pointed.filter(|_| self.output.recolours_the_pointer()) else {
            return false;
        };

        let is_recoloured_beneath = self
            .what_fills_the_plane()
            .is_some_and(|theirs| theirs.recoloured.is_some());
        let is_recoloured_above = self
            .raising
            .latest()
            .is_some_and(|up| up.lent.recoloured.is_some() && up.spot.area.meets(&pointed.area));

        is_recoloured_beneath || is_recoloured_above
    }

    pub fn is_seen_through(&mut self, glass: Option<Glass>) -> bool {
        if self.glass == glass {
            return false;
        }

        let let_them_through = self.lets_pictures_through();

        self.glass = glass;
        self.has_changed();
        let_them_through != self.lets_pictures_through()
    }

    pub fn filter(&mut self, filter: Filter) -> bool {
        if self.filter == filter {
            return false;
        }

        let let_them_through = self.lets_pictures_through();
        let drawn = self.filter_to_draw();

        self.filter = filter;
        self.lay_the_table();

        if self.filter_to_draw() != drawn {
            self.draw_it_filtered();
        } else if self.output.has_new_table() {
            self.has_changed_over_the_pictures();
        }

        let_them_through != self.lets_pictures_through()
    }

    pub fn takes_otherwise(&mut self) -> bool {
        std::mem::take(&mut self.takes_otherwise)
    }

    pub fn is_lent(&mut self, table: Option<&Table>) {
        let is_the_same = match (&self.lent, table) {
            (Some(before), Some(now)) => Arc::ptr_eq(before, now),
            (None, None) => true,
            _ => false,
        };

        if is_the_same {
            return;
        }

        self.lent = table.cloned();
        self.lay_the_table();

        if self.output.has_new_table() {
            self.has_changed_over_the_pictures();
        }
    }

    pub fn table_length(&self) -> Option<usize> {
        self.output
            .table_length()
            .filter(|_| !self.was_table_refused)
    }

    fn filter_to_draw(&self) -> Filter {
        Filter {
            warmth: self.filter.warmth.filter(|_| self.table_length().is_none()),
            sight: self.filter.sight,
        }
    }

    fn lay_the_table(&mut self) {
        let table = self.table_length().and_then(|length| {
            let lent = self.lent.as_ref().filter(|lent| lent.len() == length);

            match lent {
                Some(lent) => Some(Cow::from(&**lent)),

                None => self
                    .colouring
                    .table(self.filter.warmth, length)
                    .map(Cow::from),
            }
        });

        if let Err(error) = self.output.tints(table.as_deref()) {
            tracing::warn!(
                screen = self.name(),
                error = &error as &dyn std::error::Error,
                "{}",
                Blamed::Table.is_told()
            );
            self.was_table_refused = true;
            self.takes_otherwise = true;
            self.draw_it_filtered();
        }
    }

    fn draw_it_filtered(&mut self) {
        let filter = self.filter_to_draw();
        let display = self.drawn_display();

        let drawn = self
            .easel
            .canvas
            .corrects_for(&display, filter)
            .map_err(Error::from)
            .and_then(|()| match &mut self.above {
                Some(above) => above.corrects_for(&display, filter),
                None => Ok(()),
            });

        if let Err(error) = drawn {
            tracing::warn!(
                screen = self.name(),
                error = &error as &dyn std::error::Error,
                "the colours stay as they were"
            );
        }

        self.has_changed();
    }

    pub fn is_filled(&mut self, filled: Option<Filling>, written: Option<Described>) {
        if self.filled != filled {
            self.refused_at_once = 0;
        }

        self.filled = filled;
        self.filled_in = written;
        self.choose_a_refresh();
    }

    pub fn has_changed_over_the_pictures(&mut self) {
        if self.filled.is_some() {
            self.rhythm.has_changed_a_little();
        } else {
            self.rhythm.has_changed();
        }
    }

    fn choose_a_refresh(&mut self) {
        let by_a_rule = self.filled.and_then(|filled| filled.refresh);
        let variable = self.variable.filter(|_| match (by_a_rule, self.varies) {
            _ if self.was_varying_refused => false,
            (Some(refresh), _) => refresh == Allowed::Always,
            (None, Varies::Always) => true,
            (None, Varies::WhenFilled) => self.filled.is_some(),
            (None, Varies::ForGames) => self.filled.is_some_and(|filled| filled.is_a_game),
            (None, Varies::Never) => false,
        });

        self.rhythm.turns_to(variable.unwrap_or(self.fixed));
        self.choose_a_haste();

        if self.varies_now.replace(variable.is_some()) != Some(variable.is_some()) {
            self.output.varies(variable.is_some());
        }
    }

    fn choose_a_haste(&mut self) {
        const MOST_REFUSED: u8 = 8;

        let hurries = self.tears
            && self.refused_at_once < MOST_REFUSED
            && self.output.can_show_at_once()
            && self
                .filled
                .is_some_and(|filled| filled.haste == Haste::AtOnce);

        self.rhythm.hurries(if hurries {
            Haste::AtOnce
        } else {
            Haste::AtTheBeat
        });
    }

    pub fn has_changed(&mut self) {
        self.is_stale = true;
        self.rhythm.has_changed();
    }

    pub fn has_changed_only_in(&mut self, surface: SurfaceId) {
        if self.raising.surface() == Some(surface) {
            self.is_the_raised_stale = true;
            self.rhythm.has_changed();
        } else {
            self.has_changed();
        }
    }

    pub const fn is_the_raised_stale(&self) -> bool {
        self.is_the_raised_stale
    }

    pub fn can_raise(&self) -> bool {
        !self.output.taken_above.is_empty()
            && self.output.is_lit()
            && !self.raising.is_given_up()
            && !self.rhythm.is_in_haste()
            && self.may_take_any(Level::Above)
    }

    pub const fn raising(&self) -> &Raising<AsItIs> {
        &self.raising
    }

    pub fn may_raise(
        &mut self,
        spot: Spot,
        theirs: &AsItIs,
        (pace, now): (&Pace, Duration),
    ) -> bool {
        self.raising
            .may_raise(theirs.surface, spot, (pace, now), || {
                self.output.would_raise(theirs.laid(), spot.area)
            })
    }

    pub fn may_fill_with(&self, whole: &Spot) -> bool {
        self.refused_whole
            .may_fill_with(whole, self.output.is_lit())
    }

    pub fn spot_to_ask(&self, theirs: &AsItIs) -> Option<Spot> {
        let area = Rect {
            size: self.output.size(),
            ..Rect::default()
        };
        let drawn = theirs.lender.drawn()?;

        let spot = Spot::of(&drawn.memory, area).in_colours(theirs.recoloured.as_ref());

        (spot.pixels != area.size || spot.recoloured.is_some()).then_some(spot)
    }

    pub fn takes_whole(&mut self, theirs: &AsItIs) -> bool {
        let Some(spot) = self.spot_to_ask(theirs) else {
            return true;
        };

        if self.asked_for_on_the_plane() == Some(spot) {
            return true;
        }

        self.refused_whole
            .asks(spot, || self.output.would_fill(theirs.laid()))
    }

    const fn what_fills_the_plane(&self) -> Option<&AsItIs> {
        match &self.comes {
            Some(Comes::AsItIs(theirs)) => Some(theirs),
            Some(Comes::Drawn) => None,
            None => self.shown.as_ref(),
        }
    }

    fn asked_for_on_the_plane(&self) -> Option<Spot> {
        self.what_fills_the_plane()
            .and_then(|theirs| self.spot_to_ask(theirs))
    }

    pub const fn is_whole_without_the_pointer(&self, pointed: Option<&Pointed>) -> bool {
        match (&self.above, pointed) {
            _ if self.glass.is_some() => false,
            (Some(_), None) => true,
            (Some(above), Some(pointed)) => above.takes(pointed),
            (None, _) => false,
        }
    }

    pub fn needs_the_whole(&self, pointed: Option<&Pointed>) -> bool {
        self.is_stale
            || self.holds_the_pointer
            || !self.output.is_lit()
            || !self.is_whole_without_the_pointer(pointed)
            || self.recolours(pointed)
    }

    pub const fn output(&self) -> &Output {
        &self.output
    }

    pub const fn crtc(&self) -> Crtc {
        self.output.crtc()
    }

    pub fn drawing(&self) -> Option<BorrowedFd<'_>> {
        self.drawing.as_ref().map(AsFd::as_fd)
    }

    pub fn name(&self) -> &str {
        &self.output.connector.name
    }

    pub const fn period(&self) -> Duration {
        self.period
    }

    pub fn size(&self) -> Size {
        self.turn.size(self.output.size())
    }

    pub const fn was_ever_lit(&self) -> bool {
        self.was_ever_lit
    }

    pub fn is_as_wished(&self, wishes: &Wishes) -> bool {
        self.turn == wishes.on(self.name()).turned
    }

    pub fn own_stage(&self) -> Stage {
        Stage::own(self.name(), self.size(), self.scale)
    }

    pub fn shows(&mut self, stage: Stage) {
        if self.stage != stage {
            self.shapes.are_scaled(stage.scale);
            self.stage = stage;
            self.has_changed();
        }
    }

    pub fn is_repeating(&self) -> bool {
        self.stage.of != self.name()
    }

    pub fn head(&self) -> HeadShown {
        HeadShown {
            mode: self.output.place(),
            turned: self.turn,
            scale: self.scale,
            varies: self
                .variable
                .is_some()
                .then_some(self.varies != Varies::Never),
        }
    }

    pub fn shown(&self) -> Shown {
        Shown {
            name: self.name().to_owned(),
            model: self.model.clone(),
            size: self.size(),
            millimetres: self.output.connector.millimetres,
            scale: self.scale,
            period: self.period,
            turned: self.turn,
            stands: self.stands.clone(),
            is_main: self.is_main,
        }
    }

    pub fn ground(&self) -> Scene {
        let Size { width, height } = self.size();
        let mut scene = Scene::default();

        scene.quad(Quad {
            area: Rect::new(0, 0, width, height),
            colour: self.ground,
            corner: 0,
        });
        scene
    }

    pub fn wait_with(&mut self, due: Due) {
        self.waiting.join(due);
    }

    pub fn draw_ahead(
        &mut self,
        scene: &Scene,
        due: Due,
        holds_the_pointer: bool,
        now: Duration,
    ) -> Result<()> {
        self.waiting_ahead.join(due);

        let place = self.images.free();

        self.easel.canvas.is_seen_through(self.glass);
        self.drawing = self.easel.canvas.draw(scene, place)?;
        self.images.is_drawn_ahead(place);
        self.holds_it_ahead = holds_the_pointer;
        self.is_stale = false;
        self.third_drawn_at = now;
        self.rhythm.begins_ahead(now);
        Ok(())
    }

    pub fn answer_the_cursors(&mut self, mut due: Due, now: Duration) {
        if self.rhythm.under_way().is_some() {
            self.waiting.join(due);
        } else {
            due.was_never_shown(now);
        }
    }

    pub fn draw(
        &mut self,
        whole: Option<Whole<'_>>,
        raise: Raise<AsItIs>,
        pointed: Option<&Pointed>,
        now: Duration,
    ) -> Result<Course> {
        let raise = self.raising.step(raise);
        let was_drawn_before = matches!(whole, Some(Whole::DrawnBefore));
        let has_room_above = self.is_whole_without_the_pointer(pointed);

        let is_above = if was_drawn_before {
            !self.holds_it_ahead
        } else {
            has_room_above
        };
        let is_told_anew = !self.output.is_lit();

        let leaves_the_pointer =
            was_drawn_before && is_above && pointed.is_some() && !has_room_above && !is_told_anew;

        if is_told_anew {
            self.varies_now = None;
            self.choose_a_refresh();
            self.raising.is_lit_anew();
            self.refused_whole.clear();
            self.patience_with_the_raised = Patience::default();
        }

        let next = match &mut self.above {
            Some(above) if !leaves_the_pointer => {
                let pointed = pointed.filter(|_| is_above && has_room_above);

                Some(above.next(pointed, is_told_anew)?)
            }

            Some(_) | None => None,
        };
        let has_moved = next.as_ref().is_some_and(Next::has_changed);

        let keeps_the_raised = matches!(raise, Raise::AsBefore);

        if whole.is_none() && keeps_the_raised && !has_moved && !self.output.has_new_table() {
            self.rhythm.had_nothing_to_show();
            return Ok(Course::Taken);
        }

        let place = self.images.waits().unwrap_or_else(|| self.images.free());

        match &whole {
            Some(Whole::Drawn(scene)) => {
                self.easel.canvas.is_seen_through(self.glass);
                self.drawing = self.easel.canvas.draw(scene, place)?;
            }

            Some(Whole::DrawnBefore) => {}
            Some(Whole::AsItIs(_)) | None => self.drawing = None,
        }

        let follows = mem::take(&mut self.follows_what_was_drawn);
        let changed = match &whole {
            Some(Whole::Drawn(_) | Whole::DrawnBefore) if follows => self.easel.canvas.changed(),
            _ => &[],
        };

        let laid = match &whole {
            Some(Whole::AsItIs(theirs)) => Some(theirs.laid()),

            Some(Whole::Drawn(_) | Whole::DrawnBefore) => Some(Laid {
                picture: self.easel.picture(place)?,
                pipeline: None,
                ready: self.drawing.as_ref().map(AsFd::as_fd),
                changed,
            }),

            None => None,
        };
        let pointing = self
            .above
            .as_ref()
            .zip(next.as_ref())
            .map_or_else(Pointing::default, |(above, next)| above.pointing(next));

        let raised = match &raise {
            Raise::AsBefore => Raised::AsBefore,
            Raise::Nothing => Raised::Nowhere,

            Raise::Picture(Up { spot, lent, .. }) => Raised::At {
                laid: lent.laid(),
                area: spot.area,
            },
        };

        let is_written_otherwise =
            laid.is_some_and(|laid| self.output.is_written_otherwise(laid.picture));

        let tried_at_once = laid
            .filter(|laid| {
                self.rhythm.is_in_haste()
                    && self.output.has_only_the_picture_to_change(*laid)
                    && matches!(pointing, Pointing::AsBefore)
                    && matches!(raised, Raised::AsBefore)
            })
            .map(|laid| self.output.show_at_once(laid));
        let haste = match tried_at_once {
            Some(Ok(())) => Haste::AtOnce,
            Some(Err(_)) | None => Haste::AtTheBeat,
        };
        let taken = match haste {
            Haste::AtOnce => Ok(()),

            Haste::AtTheBeat => self.output.show(Layers {
                whole: laid,
                raised,
                pointing,
            }),
        };

        self.refused_at_once = match tried_at_once {
            Some(Ok(())) => 0,
            Some(Err(_)) => self.refused_at_once.saturating_add(1),
            None => self.refused_at_once,
        };
        self.choose_a_haste();

        match taken {
            Ok(()) => {}

            Err(error) if error.is_for_want_of_the_screen() => return Err(error.into()),

            Err(error) if error.is_for_want_of_memory() => {
                if was_drawn_before {
                    self.was_refused_what_waited(place, now);
                }

                return Err(error.into());
            }

            Err(_) if let Some(Whole::AsItIs(theirs)) = &whole => {
                if let Some(spot) = self.spot_to_ask(theirs) {
                    self.refused_whole.remembers(spot);
                }

                return Ok(Course::Refused);
            }

            Err(error)
                if whole.is_none()
                    && let Some(spot) = self.asked_for_on_the_plane() =>
            {
                tracing::debug!(
                    screen = self.name(),
                    error = &error as &dyn std::error::Error,
                    "a program's picture does not stay on the screen's plane"
                );
                self.refused_whole.remembers(spot);
                self.is_stale = true;
                return Ok(Course::Refused);
            }

            Err(error) if self.raising.is_up_with(&raise) => {
                self.lowers(&raise, &error);
                return Ok(Course::Refused);
            }

            Err(error) => {
                if was_drawn_before {
                    self.was_refused_what_waited(place, now);
                }

                let blamed = self.blamed(has_moved, is_written_otherwise);

                return match self.patience.after(self.was_ever_lit, blamed) {
                    Then::TryAgain => {
                        self.has_changed();
                        Ok(Course::Taken)
                    }

                    Then::GoWithout(blamed) => {
                        self.goes_without(blamed, &error);
                        Ok(Course::Taken)
                    }

                    Then::GiveUp => Err(error.into()),
                };
            }
        }

        self.patience = Patience::default();

        if matches!(raise, Raise::Picture(_)) {
            self.patience_with_the_raised = Patience::default();
        }

        if let (Some(above), Some(next)) = (&mut self.above, &next) {
            above.went_to(next);
        }

        let lent_whole = match &whole {
            Some(Whole::AsItIs(theirs)) => Some(theirs),
            Some(Whole::Drawn(_) | Whole::DrawnBefore) | None => None,
        };
        let lent_above = match &raise {
            Raise::Picture(up) => Some(&up.lent),
            Raise::AsBefore | Raise::Nothing => None,
        };

        self.unready = lent_whole
            .into_iter()
            .chain(lent_above)
            .flat_map(|theirs| theirs.lender.fences())
            .chain(next.and_then(Next::awaited).map(Fence))
            .collect();

        if let Some(whole) = &whole {
            self.holds_the_pointer = match whole {
                Whole::Drawn(_) => !is_above && pointed.is_some(),
                Whole::DrawnBefore => self.holds_it_ahead,
                Whole::AsItIs(_) => false,
            };
        }

        self.follows_what_was_drawn = match &whole {
            Some(whole) => matches!(whole, Whole::Drawn(_) | Whole::DrawnBefore),
            None => follows,
        };
        self.comes = whole.map(|whole| match whole {
            Whole::Drawn(_) | Whole::DrawnBefore => Comes::Drawn,
            Whole::AsItIs(theirs) => Comes::AsItIs(theirs),
        });
        self.was_ever_lit = true;
        self.is_stale &= self.comes.is_none() || was_drawn_before;
        self.is_the_raised_stale &= keeps_the_raised && self.comes.is_none();
        self.raising.was_taken(raise);

        if matches!(self.comes, Some(Comes::Drawn)) {
            self.images.was_taken(place);
        }

        if was_drawn_before {
            self.rhythm.was_taken(now, haste);
        } else {
            self.rhythm.begins(now, haste);
        }

        if matches!(self.comes, Some(Comes::Drawn)) {
            self.rhythm.draws();
        } else {
            self.rhythm.was_passed(serve::now());
        }

        self.may_be_done(serve::now());
        Ok(Course::Taken)
    }

    fn was_refused_what_waited(&mut self, place: Place, now: Duration) {
        self.images.was_refused();
        self.rhythm.had_a_failed_frame();
        self.is_stale = true;

        if place == Place::Third {
            self.goes_without_a_third(now);
        }
    }

    fn lowers(&mut self, raise: &Raise<AsItIs>, error: &kms::Error) {
        tracing::debug!(
            screen = self.name(),
            error = error as &dyn std::error::Error,
            "a program's picture is not shown above the rest"
        );
        self.raising.was_refused(raise);

        if let Then::GoWithout(blamed) = self
            .patience_with_the_raised
            .after(self.was_ever_lit, Some(Blamed::Raised))
        {
            self.goes_without(blamed, error);
        }
    }

    fn blamed(&self, has_moved: bool, is_written_otherwise: bool) -> Option<Blamed> {
        let is_deep = self.is_deep_without_being_asked();

        Tried {
            depth: is_deep && !self.output.is_lit(),
            another_format: is_deep && is_written_otherwise,
            table: self.output.has_new_table(),
            hdr: self.colouring.display.is_hdr(),
            range: !self.output.is_lit() && self.output.has_range(),
            pointer: has_moved,
            varying: self.varies_now == Some(true),
        }
        .blamed()
    }

    fn goes_without(&mut self, blamed: Blamed, error: &kms::Error) {
        tracing::warn!(
            screen = self.name(),
            error = error as &dyn std::error::Error,
            "{}",
            blamed.is_told()
        );

        match blamed {
            Blamed::Depth => {
                self.was_depth_refused = true;
                self.has_changed();
            }

            Blamed::Table => {
                self.was_table_refused = true;
                self.takes_otherwise = true;
                self.output.forgets_the_table();
                self.draw_it_filtered();
            }

            Blamed::Hdr => {
                self.was_hdr_refused = true;
                self.has_changed();
            }

            Blamed::Range => {
                self.was_range_refused = true;
                self.output.ranges(None);
                self.has_changed();
            }

            Blamed::Pointer => {
                self.above_at_rest = self.above.take();
                self.has_changed();
            }

            Blamed::Varying => {
                self.was_varying_refused = true;
                self.choose_a_refresh();
                self.has_changed();
            }

            Blamed::Raised => {
                self.raising.gives_up();
                self.has_changed();
            }
        }
    }

    fn gets_another_chance(&mut self) {
        self.has_no_third_until = Duration::ZERO;
        self.patience = Patience::default();
        self.patience_with_the_raised = Patience::default();
        self.above = self.above.take().or_else(|| self.above_at_rest.take());

        if std::mem::take(&mut self.was_varying_refused) {
            self.choose_a_refresh();
        }

        if std::mem::take(&mut self.was_range_refused) {
            self.output.ranges(Some(range_of(self.range)));
        }

        if std::mem::take(&mut self.was_table_refused) {
            self.takes_otherwise = true;
            self.lay_the_table();
            self.draw_it_filtered();
        }
    }

    pub fn was_drawn(&mut self, now: Duration) -> Option<Duration> {
        self.drawing = None;
        self.may_be_done(now);

        if self.rhythm.goes_ahead() {
            let due = if self.rhythm.has_one_ahead() {
                &mut self.waiting_ahead
            } else {
                &mut self.waiting
            };

            due.may_draw_again(now);
        }

        self.rhythm.was_drawn(now)
    }

    fn may_be_done(&mut self, now: Duration) {
        if self.drawing.is_none() && are_reached(&mut self.unready) {
            self.rhythm.was_done(now);
        }
    }

    pub fn was_shown(&mut self, at: Duration) -> Option<Underway> {
        let frame = self.rhythm.under_way();
        let haste = self.rhythm.was_shown(at)?;
        let had_one_raised = self.raising.shown().is_some();

        self.raising.was_shown();

        let has_one_raised = self.raising.shown().is_some();

        self.is_left_to_the_flip = false;

        if had_one_raised != has_one_raised {
            tracing::debug!(
                screen = self.name(),
                has_one_raised,
                "a program's picture goes above the rest or comes back"
            );
        }

        self.shown = match self.comes.take() {
            None => self.shown.take(),

            Some(Comes::Drawn) => {
                if self.shown.is_some() {
                    tracing::debug!(screen = self.name(), "pictures are drawn again");
                }

                if has_one_raised {
                    self.easel.canvas.gives_back_what_was_lent();
                }

                self.images.was_shown();
                None
            }

            Some(Comes::AsItIs(theirs)) => {
                if self.shown.is_none() {
                    tracing::debug!(
                        screen = self.name(),
                        "a program's picture is shown as it is"
                    );
                }

                self.easel.canvas.gives_back_what_was_lent();
                Some(theirs)
            }
        };

        let filling = self.shown.as_ref().map(|theirs| theirs.surface);
        let as_they_are: Vec<SurfaceId> = filling
            .into_iter()
            .chain(self.raising.shown().map(|up| up.surface))
            .collect();

        self.waiting.are_shown_as_they_are(as_they_are);
        self.waiting.was_shown(at, self.period, haste);
        self.waiting = mem::take(&mut self.waiting_ahead);
        frame
    }

    pub fn darken(&mut self) -> Result<()> {
        self.output.darken()?;
        self.was_taken_away();
        Ok(())
    }

    pub fn was_taken_away(&mut self) {
        self.gets_another_chance();
        self.waiting.join(mem::take(&mut self.waiting_ahead));
        self.images.was_taken_away();
        self.is_left_to_the_flip = false;
        self.drawing = None;
        self.unready.clear();
        self.is_stale = true;
        self.comes = None;
        self.follows_what_was_drawn = false;
        self.shown = None;
        self.raising.was_taken_away();
        self.is_the_raised_stale = false;
        self.rhythm.was_taken_away();

        if let Some(above) = &mut self.above {
            above.was_taken_away();
        }

        self.output.was_taken_away();
    }
}

fn are_reached(fences: &mut Vec<Fence>) -> bool {
    fences.retain(|fence| !fence.is_reached());
    fences.is_empty()
}

trait Recoloured {
    type Easel;

    fn easel_in(&mut self, display: &Display, filter: Filter) -> Result<Self::Easel>;
    fn darkens(&mut self) -> Result<()>;
    fn corrects_the_easel(&mut self, display: &Display, filter: Filter) -> Result<()>;
    fn corrects_the_pointer(&mut self, display: &Display, filter: Filter) -> Result<()>;
    fn glows(&mut self, display: &Display) -> Result<()>;
    fn takes(&mut self, easel: Self::Easel);
}

fn recoloured<S: Recoloured>(
    screen: &mut S,
    (was, is): (&Display, &Display),
    filter: Filter,
) -> Result<()> {
    let easel = (is.is_hdr() != was.is_hdr())
        .then(|| screen.easel_in(is, filter))
        .transpose()?;
    let keeps_its_easel = easel.is_none();

    if easel.is_some() {
        screen.darkens()?;
    }

    let done = corrected(screen, is, filter, keeps_its_easel).and_then(|()| {
        if is.is_hdr() || was.is_hdr() {
            screen.glows(is)
        } else {
            Ok(())
        }
    });

    match done {
        Ok(()) => {
            if let Some(easel) = easel {
                screen.takes(easel);
            }

            Ok(())
        }

        Err(error) => {
            if let Err(error) = corrected(screen, was, filter, keeps_its_easel) {
                tracing::warn!(
                    error = &error as &dyn std::error::Error,
                    "a screen does not get its old colours back"
                );
            }

            Err(error)
        }
    }
}

fn corrected<S: Recoloured>(
    screen: &mut S,
    display: &Display,
    filter: Filter,
    keeps_its_easel: bool,
) -> Result<()> {
    if keeps_its_easel {
        screen.corrects_the_easel(display, filter)?;
    }

    screen.corrects_the_pointer(display, filter)
}

struct Recolouring<'a> {
    monitor: &'a mut Monitor,
    renderer: &'a Renderer,
}

impl Recoloured for Recolouring<'_> {
    type Easel = (Easel, Fineness);

    fn easel_in(&mut self, display: &Display, filter: Filter) -> Result<Self::Easel> {
        self.monitor.easel_for(self.renderer, display, filter)
    }

    fn darkens(&mut self) -> Result<()> {
        self.monitor.darken()
    }

    fn corrects_the_easel(&mut self, display: &Display, filter: Filter) -> Result<()> {
        Ok(self.monitor.easel.canvas.corrects_for(display, filter)?)
    }

    fn corrects_the_pointer(&mut self, display: &Display, filter: Filter) -> Result<()> {
        match &mut self.monitor.above {
            Some(above) => above.corrects_for(display, filter),
            None => Ok(()),
        }
    }

    fn glows(&mut self, display: &Display) -> Result<()> {
        let glow = glow_of(display, self.monitor.hdr);

        Ok(self.monitor.output.glows(glow.as_ref())?)
    }

    fn takes(&mut self, (easel, fineness): Self::Easel) {
        self.monitor.is_drawn_on(easel, fineness);
    }
}

fn is_drawn_in_ten_bits(output: &Output, renderer: &Renderer) -> bool {
    renderer
        .modifiers_in(output.size(), Depth::Ten)
        .is_ok_and(|drawn| {
            drawn
                .iter()
                .any(|layout| output.deep_modifiers.contains(layout))
        })
}

const fn range_of(range: ColourRange) -> kms::ColourRange {
    match range {
        ColourRange::Automatic => kms::ColourRange::Automatic,
        ColourRange::Full => kms::ColourRange::Full,
        ColourRange::Limited => kms::ColourRange::Limited,
    }
}

fn glow_of(display: &Display, hdr: Option<HdrLight>) -> Option<Glow> {
    let Primaries {
        red,
        green,
        blue,
        white,
    } = display.panel;

    display.is_hdr().then(|| Glow {
        red_green_blue_white: [red, green, blue, white].map(|corner| (corner.x, corner.y)),
        most_nits: display.most_nits,
        least_nits: display.least_nits,
        average_nits: hdr.and_then(|light| light.average_nits),
    })
}

impl Drop for Monitor {
    fn drop(&mut self) {
        self.waiting.was_never_shown(now());
        self.waiting_ahead.was_never_shown(now());

        if let Err(error) = self.output.leaves_no_colours() {
            tracing::debug!(
                screen = self.name(),
                error = &error as &dyn std::error::Error,
                "the colours stay on a screen that is let go of"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{collections::BTreeMap, fs};

    use vde_color::{Display, Filter, Primaries, Transfer};
    use vde_config::{Screen as Wished, Settings};
    use vde_core::Rgba;
    use vde_edid::HdrLight;
    use vde_render::Writing;
    use vde_theme::Wear;

    use super::{
        Blamed, Colouring, Letterhead, Patience, Pointers, Recoloured, Then, Tried, Wishes,
        glow_of, recoloured,
    };
    use crate::{
        error::{Error, Result},
        measured::{
            Profiles,
            tests::{Folder, profile},
        },
        shell::Order,
    };

    const TOLD: Display = Display::srgb(Primaries::DISPLAY_P3);
    const HDR: Option<HdrLight> = Some(HdrLight {
        takes_pq: true,
        most_nits: Some(600.0),
        average_nits: Some(300.0),
        least_nits: Some(0.01),
    });

    fn wishes(screens: BTreeMap<String, Wished>, profiles: &mut Profiles) -> Wishes {
        Wishes {
            head: Letterhead {
                wear: Wear::of(Settings::default().theme()),
                writing: Writing {
                    font: None,
                    fixed_font: None,
                    share: 1.0,
                    fixed_share: 1.0,
                    ..Writing::default()
                },
                order: Order::default(),
            },
            ground: Rgba::opaque(0, 0, 0),
            accent: Rgba::opaque(0, 0, 0),
            pointer: Pointers::wished_for("default".to_owned(), None),
            measured: profiles.measured(&screens),
            screens,
            lights_all: false,
        }
    }

    fn colouring_of(folder: &Folder, wished: Wished, hdr: Option<HdrLight>) -> Colouring {
        let mut profiles = Profiles::over(Some(folder.0.clone()));
        let screens = BTreeMap::from([("DP-1".to_owned(), wished)]);

        wishes(screens, &mut profiles).colouring_on("DP-1", &TOLD, hdr)
    }

    fn naming(profile: &str) -> Wished {
        Wished {
            profile: Some(profile.to_owned()),
            ..Wished::default()
        }
    }

    #[test]
    fn a_measured_profile_wins_over_the_edid_while_the_screen_is_corrected() {
        let folder = Folder::new("wins");

        fs::write(folder.0.join("panel.icc"), profile(2.4, Some(0.8))).unwrap();

        let measured = colouring_of(&folder, naming("panel.icc"), None);

        assert!(matches!(measured.display.transfer, Transfer::Gamma(_)));
        assert_ne!(measured.display.primaries, TOLD.primaries);
        assert!(measured.calibration.is_some());

        let without = colouring_of(&folder, Wished::default(), None);

        assert_eq!(without.display, TOLD);
        assert_eq!(without.calibration, None);

        let uncorrected = Wished {
            is_corrected: false,
            ..naming("panel.icc")
        };
        let uncorrected = colouring_of(&folder, uncorrected, None);

        assert_eq!(uncorrected.display, Display::SRGB);
        assert_eq!(uncorrected.calibration, None);
    }

    #[test]
    fn a_profile_that_cannot_be_used_leaves_the_screen_to_its_edid() {
        let folder = Folder::new("falls-back");

        fs::write(folder.0.join("panel.icc"), "no profile at all").unwrap();

        for name in ["panel.icc", "absent.icc", "../panel.icc"] {
            let colouring = colouring_of(&folder, naming(name), None);

            assert_eq!(colouring.display, TOLD, "{name}");
            assert_eq!(colouring.calibration, None, "{name}");
        }
    }

    #[test]
    fn with_hdr_the_profile_and_its_calibration_are_left_out_but_the_chosen_white_holds() {
        let folder = Folder::new("hdr");

        fs::write(folder.0.join("panel.icc"), profile(2.4, Some(0.8))).unwrap();

        let wished = Wished {
            is_hdr: true,
            white: Some(5000),
            ..naming("panel.icc")
        };

        let hdr = colouring_of(&folder, wished.clone(), HDR);

        assert!(hdr.display.is_hdr());
        assert_eq!(hdr.display.panel, TOLD.primaries);
        assert_eq!(
            hdr.display.white,
            Some(vde_color::Chromaticity::daylight(5000.0))
        );
        assert_eq!(hdr.calibration, None);

        let gave_in = colouring_of(&folder, wished, None);

        assert!(!gave_in.display.is_hdr());
        assert!(gave_in.calibration.is_some());
        assert_eq!(gave_in.display.white, hdr.display.white);
    }

    #[test]
    fn a_screen_is_told_the_average_its_edid_says_and_not_its_brightest() {
        let folder = Folder::new("average");
        let wished = Wished {
            is_hdr: true,
            ..Wished::default()
        };

        let display = colouring_of(&folder, wished, HDR).display;
        let average = |hdr| glow_of(&display, hdr).and_then(|glow| glow.average_nits);

        assert_eq!(average(HDR), Some(300.0));
        assert_eq!(average(None), None);
        assert_eq!(
            glow_of(&display, HDR).map(|glow| glow.most_nits),
            Some(600.0)
        );
        assert_eq!(glow_of(&TOLD, HDR), None);
    }

    #[test]
    fn pictures_are_shown_as_written_only_where_nothing_has_to_be_done_to_them() {
        let folder = Folder::new("as-written");

        fs::write(folder.0.join("panel.icc"), profile(2.4, None)).unwrap();

        let as_written = |colouring: &Colouring| {
            [true, false].map(|has_table| colouring.takes_pictures_as_written(has_table))
        };
        let plain = Colouring {
            display: Display::SRGB,
            calibration: None,
        };
        let measured = colouring_of(&folder, naming("panel.icc"), None);
        let white = Wished {
            white: Some(5000),
            ..Wished::default()
        };
        let white = colouring_of(&folder, white, None);
        let hdr = Wished {
            is_hdr: true,
            ..Wished::default()
        };
        let whitened_hdr = Wished {
            white: Some(5000),
            ..hdr.clone()
        };

        fs::write(folder.0.join("calibrated.icc"), profile(2.4, Some(0.8))).unwrap();

        let calibration = colouring_of(&folder, naming("calibrated.icc"), None).calibration;
        let calibrated = Colouring {
            display: Display::SRGB,
            calibration,
        };

        assert_eq!(as_written(&plain), [true, true]);
        assert_eq!(as_written(&calibrated), [true, false]);
        assert_eq!(as_written(&measured), [false, false]);
        assert_eq!(as_written(&white), [false, false]);
        assert_eq!(as_written(&colouring_of(&folder, hdr, HDR)), [true, true]);
        assert_eq!(
            as_written(&colouring_of(&folder, whitened_hdr, HDR)),
            [false, false]
        );
    }

    #[test]
    fn a_calibration_lies_in_the_table_of_the_card_or_in_the_last_pass() {
        const LENGTH: usize = 256;

        let folder = Folder::new("laid");

        fs::write(folder.0.join("panel.icc"), profile(2.4, Some(0.8))).unwrap();

        let colouring = colouring_of(&folder, naming("panel.icc"), None);

        let calm = colouring.table(None, LENGTH).unwrap();
        let warm = colouring.table(Some(3400.0), LENGTH).unwrap();

        assert!((i32::from(calm[LENGTH - 1][0]) - 52_428).abs() < 70);
        assert!(warm[LENGTH - 1][2] < calm[LENGTH - 1][2]);
        assert_eq!(colouring.drawn(true), colouring.display);
        assert_ne!(colouring.drawn(false), colouring.display);
        assert!(matches!(
            colouring.drawn(false).transfer,
            Transfer::Table(_)
        ));
        assert_eq!(
            colouring_of(&folder, Wished::default(), None).table(None, LENGTH),
            None
        );
    }

    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Step {
        Easel,
        Dark,
        EaselCorrection,
        PointerCorrection,
        Glow,
    }

    #[derive(Clone, Debug, PartialEq)]
    struct Shows {
        easel: Display,
        pointer: Display,
        glow: Display,
    }

    struct Fails {
        at: Option<Step>,
        shows: Shows,
        steps: Vec<Step>,
    }

    impl Fails {
        fn at(&mut self, step: Step) -> Result<()> {
            self.steps.push(step);

            match self.at.take_if(|at| *at == step) {
                Some(_) => Err(Error::Render(vde_render::Error::NoCorrection)),
                None => Ok(()),
            }
        }
    }

    impl Recoloured for Fails {
        type Easel = Display;

        fn easel_in(&mut self, display: &Display, _: Filter) -> Result<Display> {
            self.at(Step::Easel)?;
            Ok(display.clone())
        }

        fn darkens(&mut self) -> Result<()> {
            self.at(Step::Dark)
        }

        fn corrects_the_easel(&mut self, display: &Display, _: Filter) -> Result<()> {
            self.at(Step::EaselCorrection)?;
            self.shows.easel = display.clone();
            Ok(())
        }

        fn corrects_the_pointer(&mut self, display: &Display, _: Filter) -> Result<()> {
            self.at(Step::PointerCorrection)?;
            self.shows.pointer = display.clone();
            Ok(())
        }

        fn glows(&mut self, display: &Display) -> Result<()> {
            self.at(Step::Glow)?;
            self.shows.glow = display.clone();
            Ok(())
        }

        fn takes(&mut self, easel: Display) {
            self.shows.easel = easel;
        }
    }

    fn shows_all(display: &Display) -> Shows {
        Shows {
            easel: display.clone(),
            pointer: display.clone(),
            glow: display.clone(),
        }
    }

    #[test]
    fn a_change_of_colours_that_fails_half_way_leaves_the_old_colours_whole() {
        let folder = Folder::new("half-way");
        let wished = Wished {
            is_hdr: true,
            ..Wished::default()
        };

        let hdr = colouring_of(&folder, wished.clone(), HDR).display;
        let white = Wished {
            white: Some(5000),
            ..wished
        };
        let whiter = colouring_of(&folder, white, HDR).display;

        for (was, is) in [(&TOLD, &hdr), (&hdr, &TOLD), (&hdr, &whiter)] {
            for step in [
                Step::Easel,
                Step::Dark,
                Step::EaselCorrection,
                Step::PointerCorrection,
                Step::Glow,
            ] {
                let mut screen = Fails {
                    at: Some(step),
                    shows: shows_all(was),
                    steps: Vec::new(),
                };

                let outcome = recoloured(&mut screen, (was, is), Filter::default());

                if outcome.is_ok() {
                    assert_eq!(screen.shows, shows_all(is), "{step:?} is never reached");
                } else {
                    assert_eq!(screen.shows, shows_all(was), "{step:?}");
                }
            }
        }
    }

    #[test]
    fn a_change_of_colours_that_goes_well_is_whole() {
        let folder = Folder::new("goes-well");
        let wished = Wished {
            is_hdr: true,
            ..Wished::default()
        };

        let hdr = colouring_of(&folder, wished, HDR).display;
        let mut screen = Fails {
            at: None,
            shows: shows_all(&TOLD),
            steps: Vec::new(),
        };

        recoloured(&mut screen, (&TOLD, &hdr), Filter::default()).unwrap();

        assert_eq!(screen.shows, shows_all(&hdr));

        recoloured(&mut screen, (&hdr, &TOLD), Filter::default()).unwrap();

        assert_eq!(screen.shows, shows_all(&TOLD));
    }

    #[test]
    fn a_profile_and_a_warm_light_come_and_go_without_another_lighting() {
        let folder = Folder::new("not-lit-anew");

        fs::write(folder.0.join("panel.icc"), profile(2.4, Some(0.8))).unwrap();

        let measured = colouring_of(&folder, naming("panel.icc"), None).display;
        let warm = Filter {
            warmth: Some(3400.0),
            ..Filter::default()
        };
        let mut screen = Fails {
            at: None,
            shows: shows_all(&TOLD),
            steps: Vec::new(),
        };

        for (was, is) in [(&TOLD, &measured), (&measured, &TOLD)] {
            for filter in [Filter::default(), warm] {
                recoloured(&mut screen, (was, is), filter).unwrap();
            }
        }

        for lights_anew in [Step::Easel, Step::Dark, Step::Glow] {
            assert!(!screen.steps.contains(&lights_anew), "{lights_anew:?}");
        }
    }

    #[test]
    fn ten_bits_are_given_up_before_anything_that_was_asked_for() {
        let asked_for = Tried {
            table: true,
            hdr: true,
            range: true,
            pointer: true,
            varying: true,
            ..Tried::default()
        };
        let all = Tried {
            depth: true,
            ..asked_for
        };

        assert_eq!(all.blamed(), Some(Blamed::Depth));
        assert_eq!(asked_for.blamed(), Some(Blamed::Table));

        let mut patience = Patience::default();

        assert_eq!(
            patience.after(false, all.blamed()),
            Then::GoWithout(Blamed::Depth)
        );
        assert_eq!(patience.after(true, all.blamed()), Then::TryAgain);
        assert_eq!(patience.after(true, all.blamed()), Then::TryAgain);
        assert_eq!(
            patience.after(true, all.blamed()),
            Then::GoWithout(Blamed::Depth)
        );
    }

    #[test]
    fn a_lit_screen_is_blamed_for_its_ten_bits_last_and_only_after_another_format() {
        let after_a_program = Tried {
            another_format: true,
            ..Tried::default()
        };
        let with_a_new_table = Tried {
            table: true,
            ..after_a_program
        };

        assert_eq!(after_a_program.blamed(), Some(Blamed::Depth));
        assert_eq!(with_a_new_table.blamed(), Some(Blamed::Table));
        assert_eq!(Tried::default().blamed(), None);
    }

    #[test]
    fn a_refused_colour_range_goes_on_without_it() {
        let mut patience = Patience::default();
        let with_range = Tried {
            range: true,
            ..Tried::default()
        };
        let without_range = Tried::default();

        assert_eq!(with_range.blamed(), Some(Blamed::Range));
        assert_eq!(
            patience.after(false, with_range.blamed()),
            Then::GoWithout(Blamed::Range)
        );
        assert_eq!(patience.after(true, with_range.blamed()), Then::TryAgain);
        assert_eq!(patience.after(true, with_range.blamed()), Then::TryAgain);
        assert_eq!(
            patience.after(true, with_range.blamed()),
            Then::GoWithout(Blamed::Range)
        );
        assert_eq!(without_range.blamed(), None);
        assert_eq!(patience.after(false, without_range.blamed()), Then::GiveUp);
    }

    #[test]
    fn a_screen_that_was_lit_costs_nothing_until_it_was_refused_three_times_in_a_row() {
        let mut patience = Patience::default();

        let mut after = |was_ever_lit, blamed| patience.after(was_ever_lit, blamed);
        let hdr = Some(Blamed::Hdr);

        assert_eq!(after(true, hdr), Then::TryAgain);
        assert_eq!(after(true, hdr), Then::TryAgain);
        assert_eq!(after(true, hdr), Then::GoWithout(Blamed::Hdr));
        assert_eq!(after(true, None), Then::TryAgain);
        assert_eq!(after(true, None), Then::TryAgain);
        assert_eq!(after(true, None), Then::GiveUp);
        assert_eq!(after(false, hdr), Then::GoWithout(Blamed::Hdr));
        assert_eq!(after(false, None), Then::GiveUp);
    }

    #[test]
    fn a_plane_above_the_rest_is_given_up_after_three_refusals_and_never_the_screen() {
        let mut patience = Patience::default();

        let raised = [(); 6].map(|()| patience.after(true, Some(Blamed::Raised)));
        let blamed_for_all_else = Tried {
            depth: true,
            another_format: true,
            table: true,
            hdr: true,
            range: true,
            pointer: true,
            varying: true,
        };

        assert_eq!(raised[..2], [Then::TryAgain; 2]);
        assert_eq!(raised[2], Then::GoWithout(Blamed::Raised));
        assert_eq!(raised[5], Then::GoWithout(Blamed::Raised));
        assert_ne!(blamed_for_all_else.blamed(), Some(Blamed::Raised));
        assert_eq!(Tried::default().blamed(), None);
    }

    #[cfg(not(feature = "nested"))]
    mod on_a_card {
        use std::collections::BTreeMap;

        use vde_kms::{Card, Connector, cards};
        use vde_render::Renderer;

        use super::{super::Monitor, wishes};
        use crate::{
            fineness::Fineness,
            measured::Profiles,
            screen::{Screen, best_mode},
        };

        #[test]
        #[ignore = "needs a GPU"]
        fn the_screens_here_take_the_pictures_drawn_for_them() {
            for path in cards().unwrap() {
                let card = Card::open(&path).unwrap();
                let renderer = Renderer::open(Some(card.number().unwrap())).unwrap();

                let fastest = |connector: &Connector| best_mode(&connector.modes, None, &[]);

                for output in card.outputs(&fastest).unwrap().outputs {
                    let name = output.connector.name.clone();
                    let wishes = wishes(BTreeMap::new(), &mut Profiles::over(None));
                    let screen = Screen::on(&output.connector, output.mode()).unwrap();
                    let is_deep = screen.bits_of_a_colour >= 10 && output.takes_ten_bits();
                    let is_drawn_deep = is_deep && output.dithers_for_the_cable();

                    let deep = Monitor::on(output, &renderer, &wishes, true);

                    assert!(deep.is_ok(), "{name}: {:?}", deep.err());

                    let fineness = deep.unwrap().fineness;

                    println!("{name}: {fineness:?}");

                    assert_eq!(fineness.is_deep_over_the_cable(), is_deep, "{name}");
                    assert_eq!(fineness == Fineness::Ten, is_drawn_deep, "{name}");
                }
            }
        }
    }
}
