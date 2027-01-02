mod beside;
mod folded;
mod titled;

pub(crate) use beside::draw_name;
pub use folded::Folds;
use vde_core::{Picture, Rgb};

use crate::{
    Coming, Entrance, Host, Icon, Ink, Joint, Measure, Moving, Rect, Size, Sketch, State, Tab,
    TabId, Tabs, Tint, Touch, Wear, mixed, named,
};

const ICON: f32 = 14.0;
const WIDE_BUTTON: f32 = 42.0;
const STATE: f32 = 16.0;
const CHIP: f32 = 18.0;
const CHIP_ASIDE: f32 = 6.0;
const WIDEST_CHIP: f32 = 120.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TabStyle {
    #[default]
    Filled,
    Lines,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Thickness {
    Small,
    #[default]
    Usual,
    Large,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Part {
    Tab(TabId),
    CloseTab(TabId),
    OpenTab,
    AllTabs,
    Settings,
    SettingsTab,
    LeaveSettings,
    Minimize,
    Maximize,
    Close,
    Icon,
    Empty,
    Own(usize),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ChromeLook {
    pub can_minimize: bool,
    pub can_maximize: bool,
    pub is_maximized: bool,
    pub is_active: bool,
    pub has_the_settings: bool,
    pub is_in_the_settings: bool,
    pub has_cards: bool,
    pub tells_hosts: bool,
    pub style: TabStyle,
    pub thickness: Thickness,
    pub has_an_icon: bool,
    pub has_plain_tabs: bool,
    pub own_buttons: usize,
    pub hides_the_tabs: bool,
    pub is_a_strip: bool,
    pub is_tinted: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Placed {
    id: TabId,
    rect: Rect,
    closing: Option<Rect>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct SettingsPlaced {
    rect: Rect,
    closing: Option<Rect>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TabSign {
    Picture(Picture),
    Icon(Icon),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Chrome {
    pub whole: Rect,
    pub body: Rect,
    strip: Rect,
    tabs: Vec<Placed>,
    parts: Vec<(Part, Rect)>,
    settings: Option<SettingsPlaced>,
    held: Option<TabId>,
    awaited: Option<TabId>,
    divider: Option<Rect>,
    is_leftward: bool,
    is_cut: (bool, bool),
    signs: Vec<(TabId, TabSign)>,
    pressed: Option<Part>,
    corner_of_the_page: Rect,
    has_a_side: bool,
    name_begins: Option<(f32, f32)>,
}

#[derive(Clone, Copy, Debug)]
struct Seen<'a> {
    tabs: &'a Tabs,
    pointed: Option<Part>,
    look: ChromeLook,
    held: Option<TabId>,
}

impl Thickness {
    pub(super) const fn more(self) -> f32 {
        match self {
            Self::Small => -4.0,
            Self::Usual => 0.0,
            Self::Large => 8.0,
        }
    }

    const fn more_of_a_button(self) -> f32 {
        match self {
            Self::Small => -2.0,
            Self::Usual => 0.0,
            Self::Large => 6.0,
        }
    }

    pub fn side_of_an_icon(self, scale: f32) -> f32 {
        let side = match self {
            Self::Small | Self::Usual => 16.0,
            Self::Large => 24.0,
        };

        (side * scale).round()
    }

    fn icon(self, height: f32, measure: &Measure) -> Rect {
        let side = self.side_of_an_icon(measure.scale);

        let aside = ((height - side) / 2.0).round().min(measure.of(10.0));

        Rect::new(aside, 0.0, side, height).centered(side, side)
    }
}

impl ChromeLook {
    pub fn side_of_an_icon(&self, scale: f32) -> f32 {
        if self.is_a_strip {
            (titled::ICON_OF_A_STRIP * scale).round()
        } else {
            self.thickness.side_of_an_icon(scale)
        }
    }
}

impl Seen<'_> {
    fn is_focused(&self, tab: &Tab) -> bool {
        !self.look.is_in_the_settings && self.held.unwrap_or(self.tabs.focused().id) == tab.id
    }

    fn ground(&self, wear: &Wear) -> Rgb {
        if self.look.has_cards {
            wear.floor
        } else {
            wear.ground
        }
    }

    fn ground_at_rest(&self, is_pointed: bool, wear: &Wear) -> Rgb {
        match (self.look.style, is_pointed) {
            (TabStyle::Filled, false) | (TabStyle::Lines, true) => wear.raised,
            (TabStyle::Filled, true) => wear.lifted,
            (TabStyle::Lines, false) => wear.bar,
        }
    }

    fn has_a_ground(&self, is_pointed: bool) -> bool {
        is_pointed || self.look.style == TabStyle::Filled
    }

    fn is_at_the_settings(&self) -> bool {
        matches!(self.pointed, Some(Part::SettingsTab | Part::LeaveSettings))
    }

    fn is_pointed(&self, tab: &Tab) -> bool {
        matches!(self.pointed, Some(Part::Tab(id) | Part::CloseTab(id)) if id == tab.id)
    }
}

impl Chrome {
    pub fn laid_out(tabs: &Tabs, window: Rect, measure: &Measure, look: ChromeLook) -> Self {
        beside::laid_out(tabs, window, measure, look)
    }

    pub fn folded(
        tabs: &Tabs,
        window: Rect,
        measure: &Measure,
        look: ChromeLook,
        folds: &mut Folds,
    ) -> Self {
        folded::laid_out(tabs, window, measure, look, folds)
    }

    pub fn room_of_the_window_buttons(window: Rect, measure: &Measure, look: ChromeLook) -> f32 {
        let farthest = beside::before_its_tabs(window, measure, look)
            .parts
            .iter()
            .filter(|(part, _)| matches!(part, Part::Close | Part::Maximize | Part::Minimize))
            .map(|(_, rect)| rect.x)
            .min_by(f32::total_cmp);

        farthest.map_or(0.0, |farthest| window.right() - farthest)
    }

    #[must_use]
    pub fn over_a_side(mut self, ends: f32, measure: &Measure) -> Self {
        const WIDEST_RAIL: f32 = 100.0;
        const MIDDLE_OF_ITS_ICONS: f32 = 30.0;
        const ITS_NAMES: f32 = 49.0;
        const ITS_HEADINGS: f32 = 21.0;
        const NAME_OF_THE_PAGE: f32 = 16.0;
        const ABOVE_ITS_ROWS: f32 = 10.0;

        let begins_beside_it = self.tabs.is_empty() || self.strip.x >= ends - measure.of(2.0);
        let is_a_rail = ends < measure.of(WIDEST_RAIL);
        let icon = self
            .parts
            .iter_mut()
            .find(|(part, _)| *part == Part::Icon)
            .map(|(_, icon)| icon);

        if !begins_beside_it || icon.is_none() && is_a_rail {
            return self;
        }

        let name = match icon {
            _ if is_a_rail => ends + measure.of(NAME_OF_THE_PAGE),
            Some(_) => measure.of(ITS_NAMES),
            None => measure.of(ITS_HEADINGS),
        };
        let lower = if is_a_rail {
            0.0
        } else {
            (measure.of(ABOVE_ITS_ROWS) / 2.0).round()
        };

        if let Some(icon) = icon {
            let middle = if is_a_rail {
                ends / 2.0
            } else {
                measure.of(MIDDLE_OF_ITS_ICONS)
            };

            icon.x = (middle - icon.width / 2.0).round();
            icon.y += lower;
        }

        if self.tabs.is_empty() {
            let right = self.strip.right();
            let left = name.round().min(right);

            self.strip = Rect {
                x: left,
                y: self.strip.y + lower,
                width: right - left,
                ..self.strip
            };
        } else {
            self.name_begins = (!is_a_rail).then(|| (name.round(), lower));
        }

        self
    }

    pub fn room_of_the_name(&self) -> Option<Rect> {
        const BESIDE: f32 = 9.0;

        let icon = self.part_rect(Part::Icon).filter(|_| self.has_a_side)?;
        let (left, lower) = self
            .name_begins
            .unwrap_or_else(|| (icon.right() + BESIDE, 0.0));

        let room = Rect::new(
            left,
            self.whole.y + lower,
            self.corner_of_the_page.x.min(self.strip.x) - left - BESIDE,
            self.whole.height,
        );

        (room.width > 0.0).then_some(room)
    }

    pub fn wears(&mut self, signs: Vec<(TabId, TabSign)>) {
        self.signs = signs;
    }

    pub fn names_cut_short<'a>(
        &'a self,
        tabs: &'a Tabs,
        measure: &'a Measure,
    ) -> impl Iterator<Item = (&'a Tab, Rect)> {
        self.placed(tabs)
            .filter(|(tab, placed)| {
                self.awaited != Some(tab.id) && folded::is_cut(tab, placed.rect, measure)
            })
            .map(|(tab, placed)| (tab, placed.rect.shared_with(&self.strip)))
            .filter(|(_, seen)| seen.width > 0.0)
    }

    fn sign_of(&self, tab: TabId) -> Option<&TabSign> {
        self.signs
            .iter()
            .find(|(known, _)| *known == tab)
            .map(|(_, sign)| sign)
    }

    fn puts_the_plus(&mut self, at: Rect) {
        if let Some((_, plus)) = self
            .parts
            .iter_mut()
            .find(|(part, _)| *part == Part::OpenTab)
        {
            *plus = at;
        }
    }

    #[must_use]
    pub fn without_settings(mut self) -> Self {
        let freed = self.part_rect(Part::Settings).and_then(|settings| {
            self.parts
                .iter()
                .filter(|(part, _)| matches!(part, Part::Close | Part::Maximize | Part::Minimize))
                .map(|(_, rect)| rect.x - settings.x)
                .min_by(f32::total_cmp)
        });

        self.parts.retain(|(part, _)| *part != Part::Settings);

        if let Some(freed) = freed {
            for (part, rect) in &mut self.parts {
                if matches!(part, Part::Own(_)) {
                    rect.x += freed;
                }
            }

            if let Some(divider) = &mut self.divider {
                divider.x += freed;
            }
        }

        self
    }

    #[must_use]
    pub fn with_its_buttons_first(mut self) -> Self {
        const LEFTMOST_FIRST: [Part; 3] = [Part::Close, Part::Minimize, Part::Maximize];

        let slots: Vec<Rect> = self
            .parts
            .iter()
            .filter(|(part, _)| LEFTMOST_FIRST.contains(part))
            .map(|(_, rect)| *rect)
            .collect();
        let Some(farthest) = slots.iter().map(|rect| rect.x).min_by(f32::total_cmp) else {
            return self;
        };

        let taken = self.whole.right() - farthest;
        let from_the_left = |rect: Rect| Rect {
            x: self.whole.x + self.whole.right() - rect.right(),
            ..rect
        };
        let mut free = slots.into_iter().map(from_the_left);

        for wanted in LEFTMOST_FIRST {
            if let Some((_, rect)) = self.parts.iter_mut().find(|(part, _)| *part == wanted)
                && let Some(slot) = free.next()
            {
                *rect = slot;
            }
        }

        let others = self
            .parts
            .iter_mut()
            .filter(|(part, _)| !LEFTMOST_FIRST.contains(part))
            .map(|(_, rect)| rect);
        let tabs = self
            .tabs
            .iter_mut()
            .flat_map(|tab| [Some(&mut tab.rect), tab.closing.as_mut()])
            .flatten();
        let settings = self
            .settings
            .iter_mut()
            .flat_map(|settings| [Some(&mut settings.rect), settings.closing.as_mut()])
            .flatten();

        for rect in others
            .chain(tabs)
            .chain(settings)
            .chain(self.divider.as_mut())
            .chain([&mut self.strip])
            .chain(self.has_a_side.then_some(&mut self.corner_of_the_page))
        {
            rect.x += taken;
        }

        self
    }

    #[must_use]
    pub fn read_leftward(mut self) -> Self {
        let whole = self.whole;
        let turn = |rect: &mut Rect| rect.x = whole.x + whole.right() - rect.right();

        self.parts.iter_mut().for_each(|(_, rect)| turn(rect));
        self.divider.iter_mut().for_each(turn);
        turn(&mut self.strip);
        self.is_leftward = true;
        self
    }

    pub fn height(measure: &Measure) -> f32 {
        beside::height(measure, Thickness::Usual)
    }

    pub fn draw_the_icon(&self, picture: &Picture, on: &mut Sketch<'_>) {
        if let Some(rect) = self.part_rect(Part::Icon) {
            on.picture(rect, picture);
        }
    }

    pub fn part_at(&self, x: f32, y: f32) -> Option<Part> {
        if let Some((part, _)) = self.parts.iter().find(|(_, rect)| rect.holds(x, y)) {
            return Some(*part);
        }

        if !self.whole.holds(x, y) {
            return None;
        }

        if !self.strip.holds(x, y) {
            return Some(Part::Empty);
        }

        if let Some(settings) = self.settings.filter(|settings| settings.rect.holds(x, y)) {
            let is_closing = settings.closing.is_some_and(|closing| closing.holds(x, y));

            return Some(if is_closing {
                Part::LeaveSettings
            } else {
                Part::SettingsTab
            });
        }

        let tab = self.tabs.iter().find(|placed| placed.rect.holds(x, y));

        Some(match tab {
            Some(placed) if placed.closing.is_some_and(|closing| closing.holds(x, y)) => {
                Part::CloseTab(placed.id)
            }

            Some(placed) => Part::Tab(placed.id),
            None => Part::Empty,
        })
    }

    pub fn place_for(&self, tab: TabId, x: f32) -> usize {
        let others = || self.tabs.iter().filter(|placed| placed.id != tab);

        others()
            .position(|Placed { rect, .. }| x < rect.x + rect.width / 2.0)
            .unwrap_or_else(|| others().count())
    }

    pub fn place_when_held(&self, tab: TabId, left: f32) -> usize {
        let Some(held) = self.tabs.iter().position(|placed| placed.id == tab) else {
            return self.place_for(tab, left);
        };
        let right = left + self.tabs[held].rect.width;
        let middle = |placed: &Placed| placed.rect.x + placed.rect.width / 2.0;

        let before = self.tabs[..held]
            .iter()
            .filter(|placed| middle(placed) <= left);
        let passed = self.tabs[held + 1..]
            .iter()
            .filter(|placed| middle(placed) < right);

        before.count() + passed.count()
    }

    pub fn hold(&mut self, tab: TabId, left: f32) {
        let strip = self.strip;
        let end = self
            .settings
            .map_or(strip.right(), |settings| settings.rect.x.min(strip.right()));

        let Some(placed) = self.tabs.iter_mut().find(|placed| placed.id == tab) else {
            return;
        };
        let rect = placed.rect;
        let farthest = (end - rect.width).max(strip.x);

        let x = left.clamp(strip.x, farthest).round();

        placed.rect = Rect { x, ..rect };
        placed.closing = placed.closing.map(|closing| closing.moved(x - rect.x, 0.0));
        self.held = Some(tab);
    }

    pub const fn presses(&mut self, part: Option<Part>) {
        self.pressed = part;
    }

    pub fn awaits(&mut self, tab: TabId) {
        self.awaited = Some(tab);
    }

    fn draw_the_gap(placed: &Placed, on: &mut Sketch<'_>) {
        let slot = placed.rect.inset(on.of(2.0));
        let corner = on.of(7.0);
        let thin = on.thin();
        let ground = mixed(on.wear.bar, on.wear.accent, 0.18);

        on.fill(slot, ground, corner);
        on.border(slot, on.wear.accent_ink, corner, thin);
    }

    fn is_held(&self, placed: &Placed) -> bool {
        self.held == Some(placed.id)
    }

    fn draw_tabs(
        &self,
        seen: &Seen<'_>,
        on: &mut Sketch<'_>,
        lens: impl Fn(Rect, bool, Joint, &mut Sketch<'_>),
        lay_the_ground: impl Fn(usize, &Tab, &Placed, &mut Sketch<'_>),
        draw: impl Fn(&Tab, &Placed, &mut Sketch<'_>),
    ) {
        let focused = self
            .placed(seen.tabs)
            .find(|(tab, _)| seen.is_focused(tab))
            .map(|(_, placed)| (placed.rect, self.is_held(placed)))
            .or(self.settings.map(|settings| (settings.rect, false)));
        let lay_the_grounds = |on: &mut Sketch<'_>| {
            for (place, (tab, placed)) in self.placed(seen.tabs).enumerate() {
                self.carry(Entrance::GroundOfATab(placed.id), placed, on);

                if self.awaited != Some(placed.id) {
                    lay_the_ground(place, tab, placed, on);
                }

                on.entered();
            }
        };
        let draw_all = |is_held: bool, on: &mut Sketch<'_>| {
            for (tab, placed) in self.placed(seen.tabs) {
                if self.is_held(placed) == is_held {
                    self.carry(Entrance::Tab(placed.id), placed, on);

                    if self.awaited == Some(placed.id) {
                        Self::draw_the_gap(placed, on);
                    } else {
                        draw(tab, placed, on);
                    }

                    on.entered();
                }
            }
        };

        let lay = |joint: Joint, on: &mut Sketch<'_>| {
            if let Some((rect, is_held)) = focused {
                lens(rect, is_held, joint, on);
            }
        };

        lay(Joint::Feet, on);
        lay_the_grounds(on);

        if self.held.is_some() {
            draw_all(false, on);
            lay(Joint::Body, on);
            draw_all(true, on);
        } else {
            lay(Joint::Body, on);
            draw_all(false, on);
        }
    }

    fn lay_the_strip(&self, of: &str, on: &mut Sketch<'_>) {
        on.come(Coming {
            is_held: true,
            is_there: true,
            ..Coming::from(Entrance::Of(named(("strip", of))), (0.0, 0.0))
                .at((self.strip.x, self.strip.y))
        });
    }

    fn carry(&self, who: Entrance, placed: &Placed, on: &mut Sketch<'_>) {
        let is_held = self.is_held(placed);
        let at = (placed.rect.x, placed.rect.y);

        on.come(Coming {
            is_held,
            is_at_in_the_window: true,
            ..Coming::from(who, (0.0, 0.0))
                .at(at)
                .unfolding(placed.rect.width)
        });
    }

    pub fn tab_rect(&self, id: TabId) -> Option<Rect> {
        self.tabs
            .iter()
            .find(|placed| placed.id == id)
            .map(|placed| placed.rect.shared_with(&self.strip))
    }

    pub const fn room_of_the_title(&self) -> f32 {
        self.strip.width
    }

    pub fn part_rect(&self, wanted: Part) -> Option<Rect> {
        self.parts
            .iter()
            .find(|(part, _)| *part == wanted)
            .map(|(_, rect)| *rect)
    }

    pub fn draw(&self, tabs: &Tabs, pointed: Option<Part>, look: ChromeLook, on: &mut Sketch<'_>) {
        let seen = Seen {
            tabs,
            pointed,
            look,
            held: self.held,
        };

        if look.has_plain_tabs {
            folded::draw(self, &seen, on);
        } else {
            beside::draw(self, &seen, on);
        }
    }

    fn placed<'a>(&'a self, tabs: &'a Tabs) -> impl Iterator<Item = (&'a Tab, &'a Placed)> {
        self.tabs.iter().filter_map(|placed| {
            tabs.open()
                .iter()
                .find(|tab| tab.id == placed.id)
                .map(|tab| (tab, placed))
        })
    }

    fn buttons(&self) -> impl Iterator<Item = &(Part, Rect)> {
        self.parts
            .iter()
            .filter(|(part, _)| !matches!(part, Part::Icon | Part::Own(_)))
    }

    fn touch_of(&self, part: Part, pointed: Option<Part>) -> Touch {
        if pointed != Some(part) {
            Touch::Rest
        } else if self.pressed == Some(part) {
            Touch::Held
        } else {
            Touch::Pointed
        }
    }

    fn draw_the_divider(&self, on: &mut Sketch<'_>) {
        if let Some(divider) = self.divider {
            on.fill(divider, on.wear.line, 0.0);
        }
    }

    fn draw_buttons(&self, radius: f32, ground: Rgb, seen: &Seen<'_>, on: &mut Sketch<'_>) {
        for (part, rect) in self.buttons() {
            let entrance = match part {
                Part::OpenTab => Some(Entrance::OpenTab),
                Part::AllTabs => Some(Entrance::Of(named("all the tabs"))),
                _ => None,
            };

            if let Some(entrance) = entrance {
                let at = (rect.x, rect.y);

                self.lay_the_strip("its buttons", on);
                on.come(Coming::from(entrance, (0.0, 0.0)).at_in_the_window(at));
            }

            draw_button(
                *part,
                *rect,
                radius,
                ground,
                self.touch_of(*part, seen.pointed),
                seen.look.is_maximized,
                on,
            );

            if entrance.is_some() {
                on.entered();
                on.entered();
            }
        }

        self.draw_the_divider(on);
    }
}

fn window_parts(look: ChromeLook) -> impl Iterator<Item = Part> {
    [
        (Part::Close, true),
        (Part::Maximize, look.can_maximize),
        (Part::Minimize, look.can_minimize),
    ]
    .into_iter()
    .filter(|(_, is_there)| *is_there)
    .map(|(part, _)| part)
}

fn window_buttons(
    look: ChromeLook,
    measure: &Measure,
    (width, height): (f32, f32),
) -> (Vec<(Part, Rect)>, f32) {
    const BEFORE_THEM: f32 = 2.0;

    let wide = measure
        .of(WIDE_BUTTON + look.thickness.more_of_a_button())
        .round();
    let (parts, left) = parts_from_the_right(window_parts(look), width, 0.0, (wide, height), 0.0);

    (parts, left - measure.of(BEFORE_THEM))
}

fn parts_from_the_right(
    parts: impl Iterator<Item = Part>,
    right: f32,
    top: f32,
    size: (f32, f32),
    gap: f32,
) -> (Vec<(Part, Rect)>, f32) {
    let mut left = right;

    let placed = parts
        .map(|part| {
            let rect = Rect::new(left - size.0, top, size.0, size.1);

            left = rect.x - gap;
            (part, rect)
        })
        .collect();

    (placed, left)
}

fn own_buttons(
    look: ChromeLook,
    measure: &Measure,
    height: f32,
    right: f32,
) -> (Vec<(Part, Rect)>, Option<Rect>, f32) {
    const SIDE: f32 = 30.0;
    const BETWEEN_THEM: f32 = 2.0;
    const BESIDE_THE_DIVIDER: f32 = 6.0;
    const DIVIDER_TALL: f32 = 18.0;

    if look.own_buttons == 0 {
        return (Vec::new(), None, right);
    }

    let side = measure
        .of(SIDE + look.thickness.more_of_a_button())
        .min(height - measure.of(4.0))
        .round();
    let thin = measure.of(1.0).round().max(1.0);
    let beside = measure.of(BESIDE_THE_DIVIDER);
    let tall = measure.of(DIVIDER_TALL);

    let divider = Rect::new(
        (right + measure.of(BETWEEN_THEM) - beside - thin).round(),
        ((height - tall) / 2.0).round(),
        thin,
        tall,
    );

    let (parts, left) = parts_from_the_right(
        (0..look.own_buttons).rev().map(Part::Own),
        divider.x - beside,
        ((height - side) / 2.0).round(),
        (side, side),
        measure.of(BETWEEN_THEM),
    );

    (parts, Some(divider), left)
}

fn draw_button(
    part: Part,
    rect: Rect,
    radius: f32,
    ground: Rgb,
    touch: Touch,
    is_maximized: bool,
    on: &mut Sketch<'_>,
) {
    let wear = *on.wear;
    let is_of_the_window = matches!(part, Part::Close | Part::Maximize | Part::Minimize);

    let (behind, colour) = match (touch, part) {
        (Touch::Rest, _) => (ground, wear.faint),
        (_, Part::Close) => colours_of_the_closer(ground, touch, &wear),
        (Touch::Pointed, _) if is_of_the_window => (mixed(ground, wear.text, 0.08), wear.text),
        (Touch::Held, _) => (mixed(ground, wear.text, 0.2), wear.text),
        (Touch::Pointed, _) => (wear.lifted, wear.text),
    };
    let radius = if is_of_the_window { 0.0 } else { radius };
    let icon = match part {
        Part::OpenTab => Icon::Plus,
        Part::AllTabs => Icon::Down,
        Part::Settings => Icon::Settings,
        Part::Minimize => Icon::Minimize,
        Part::Maximize if is_maximized => Icon::Restore,
        Part::Maximize => Icon::Maximize,
        _ => Icon::Close,
    };

    on.glow(part, rect, behind, radius, behind != ground);
    on.icon_within(rect, ICON, icon, colour, behind);
}

fn colours_of_the_closer(ground: Rgb, touch: Touch, wear: &Wear) -> (Rgb, Rgb) {
    match touch {
        Touch::Rest => (ground, wear.faint),
        Touch::Pointed => (mixed(ground, wear.danger, 0.2), wear.danger),
        Touch::Held => (mixed(ground, wear.danger, 0.32), wear.danger),
    }
}

pub fn draw_the_closer_of(
    bar: Rect,
    corner: f32,
    (who, touch): (u64, impl FnOnce(Rect) -> Touch),
    on: &mut Sketch<'_>,
) -> Rect {
    let wear = *on.wear;
    let wide = on.of(WIDE_BUTTON).round().min(bar.width);
    let button = Rect {
        x: bar.right() - wide,
        width: wide,
        ..bar
    };

    let (behind, colour) = colours_of_the_closer(wear.bar, touch(button), &wear);
    let outer = on.clip_within(button);

    on.glow(
        who,
        Rect {
            x: button.x - corner,
            width: button.width + corner,
            height: button.height + corner,
            ..button
        },
        behind,
        corner,
        behind != wear.bar,
    );
    on.clip_to(outer);
    on.icon_within(button, ICON, Icon::Close, colour, behind);
    button
}

pub(crate) fn draw_state(state: State, at: Rect, behind: Rgb, on: &mut Sketch<'_>) {
    let wear = *on.wear;
    let rect = at.centered(on.of(STATE), on.of(STATE));

    match state {
        State::Working | State::Running(_) => {
            let side = on.of(14.0);

            on.moving(Moving::Orbit {
                rect: rect.centered(side, side),
                tint: Tint::solid(wear.accent_ink),
            });
        }

        State::Waiting => {
            on.fill(rect, wear.warning, on.of(4.0));
            on.middle(rect, "?", Ink::of(wear.ground, wear.warning).small().bold());
        }

        State::Done => on.icon_within(rect, 14.0, Icon::Check, wear.success, behind),
        State::Failed => on.icon_within(rect, 14.0, Icon::Close, wear.danger, behind),
        State::Called => on.dot(rect, 7.0, wear.accent),
        State::Idle => on.dot(rect, 5.0, mixed(behind, wear.faint, 0.6)),
    }
}

pub(crate) fn width_of_a_host(host: &Host, measure: &Measure) -> f32 {
    let width = measure.width_as(Size::Small, true, &host.name) + 2.0 * measure.of(CHIP_ASIDE);

    width.min(measure.of(WIDEST_CHIP)).ceil()
}

pub(crate) fn draw_host(host: &Host, within: Rect, on: &mut Sketch<'_>) -> f32 {
    let colour = on.wear.colour_of(host.colour);
    let aside = on.of(CHIP_ASIDE);
    let width = width_of_a_host(host, on.measure);

    let chip = Rect { width, ..within }.centered(width, on.of(CHIP).max(on.measure.small.height));
    let text = Rect {
        x: chip.x + aside,
        width: chip.width - 2.0 * aside,
        ..chip
    };

    on.fill(chip, colour, on.of(5.0));
    on.left(
        text,
        &host.name,
        Ink::of(on.wear.ground, colour).small().bold(),
    );
    width
}

fn draw_closing(part: Part, closing: Rect, behind: Rgb, seen: &Seen<'_>, on: &mut Sketch<'_>) {
    let is_pointed = seen.pointed == Some(part);
    let behind = if is_pointed { on.wear.off } else { behind };

    on.glow(part, closing, behind, on.of(5.0), is_pointed);
    on.icon_within(closing, 11.0, Icon::Close, on.wear.text, behind);
}

fn colour_of(state: State, wear: &Wear) -> Rgb {
    match state {
        State::Idle => wear.off,
        State::Working | State::Running(_) => wear.accent_ink,
        State::Called => wear.accent,
        State::Waiting => wear.warning,
        State::Done => wear.success,
        State::Failed => wear.danger,
    }
}

fn scrolled_to_show(focused: (f32, f32), shown: f32, whole: f32) -> f32 {
    let (start, end) = focused;

    (end - shown)
        .max(0.0)
        .min(start)
        .clamp(0.0, (whole - shown).max(0.0))
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use vde_theme::{Appearance, Hue, Theme};

    use super::{Chrome, ChromeLook, Folds, Part, TabStyle, Thickness};
    use crate::{
        Host, Icon, Measure, Moment, Mover, Moving, Name, Pane, Rect, Shape, Sketch, Stand, Tab,
        TabId, Tabs, Tiles, Tint, Wear, Working,
    };

    const WINDOW: Rect = Rect::new(0.0, 0.0, 1140.0, 680.0);
    const LOOK: ChromeLook = ChromeLook {
        can_minimize: true,
        can_maximize: true,
        is_maximized: false,
        is_active: true,
        has_the_settings: false,
        is_in_the_settings: false,
        has_cards: false,
        tells_hosts: true,
        style: TabStyle::Filled,
        thickness: Thickness::Usual,
        has_an_icon: false,
        has_plain_tabs: false,
        own_buttons: 0,
        hides_the_tabs: false,
        is_a_strip: false,
        is_tinted: false,
    };

    fn measure() -> Measure {
        Measure::like(1.0, 8.0, 17.0)
    }

    fn tab(title: &str) -> Tab {
        Tab::of(Pane::new(title.to_owned()))
    }

    fn pane_of(tabs: &mut Tabs, id: TabId) -> &mut Pane {
        let tab = tabs.tab_mut(id).unwrap();

        tab.pane_mut(tab.focused()).unwrap()
    }

    fn many(count: usize) -> Tabs {
        let mut tabs = Tabs::with_one("one".to_owned());

        for number in 1..count {
            tabs.open_beside_the_focused(tab(&format!("another tab, number {number}")));
        }

        tabs
    }

    fn chrome(tabs: &Tabs, window: Rect, look: ChromeLook) -> Chrome {
        Chrome::laid_out(tabs, window, &measure(), look)
    }

    fn middle_of(rect: Rect) -> (f32, f32) {
        (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0)
    }

    #[test]
    fn each_part_is_found_where_it_is() {
        let tabs = many(3);
        let chrome = chrome(&tabs, WINDOW, LOOK);

        for wanted in [
            Part::OpenTab,
            Part::Settings,
            Part::Minimize,
            Part::Maximize,
            Part::Close,
        ] {
            let (x, y) = middle_of(chrome.part_rect(wanted).unwrap());

            assert_eq!(chrome.part_at(x, y), Some(wanted));
        }

        for tab in tabs.open() {
            let rect = chrome.tab_rect(tab.id).unwrap();

            assert_eq!(
                chrome.part_at(rect.x + 3.0, rect.y + rect.height / 2.0),
                Some(Part::Tab(tab.id))
            );
        }

        assert_eq!(chrome.part_at(400.0, 300.0), None);
    }

    #[test]
    fn the_settings_are_a_tab_after_the_last_that_is_left_by_its_end() {
        let tabs = many(3);
        let last = tabs.open()[2].id;
        let look = ChromeLook {
            has_the_settings: true,
            is_in_the_settings: true,
            ..LOOK
        };

        for width in [320.0, 700.0, 1140.0] {
            let chrome = chrome(&tabs, Rect { width, ..WINDOW }, look);
            let settings = chrome.settings.unwrap();
            let (x, y) = middle_of(settings.closing.unwrap());
            let before = chrome.tabs.iter().find(|tab| tab.id == last).unwrap().rect;
            let opens = chrome.part_rect(Part::OpenTab).unwrap();

            assert_eq!(chrome.part_at(x, y), Some(Part::LeaveSettings));
            assert_eq!(
                chrome.part_at(settings.rect.x + 3.0, y),
                Some(Part::SettingsTab)
            );
            assert!((settings.rect.x - before.right()).abs() < 4.0, "{width}");
            assert!((settings.rect.y, settings.rect.height) == (before.y, before.height));
            assert!((0.0..16.0).contains(&(opens.x - settings.rect.right())));
        }

        assert_eq!(chrome(&tabs, WINDOW, LOOK).settings, None);
    }

    #[test]
    fn the_settings_are_in_sight_while_open_and_make_way_like_a_tab_otherwise() {
        let tabs = many(40);
        let look = ChromeLook {
            has_the_settings: true,
            is_in_the_settings: true,
            ..LOOK
        };
        let aside = ChromeLook {
            is_in_the_settings: false,
            ..look
        };

        let open = chrome(&tabs, WINDOW, look);
        let settings = open.settings.unwrap().rect;
        let narrow = chrome(&tabs, WINDOW, aside).settings.unwrap();

        assert!(settings.x >= open.strip.x && settings.right() <= open.strip.right() + 0.5);
        assert!(narrow.rect.width < settings.width);
        assert_eq!(narrow.closing, None);
    }

    #[test]
    fn a_tab_held_never_covers_the_settings() {
        let tabs = many(3);
        let look = ChromeLook {
            has_the_settings: true,
            ..LOOK
        };

        let mut chrome = chrome(&tabs, WINDOW, look);

        chrome.hold(tabs.open()[0].id, 9000.0);

        assert!(chrome.tabs[0].rect.right() <= chrome.settings.unwrap().rect.x);
    }

    #[test]
    fn a_line_parts_tabs_that_are_not_open_and_is_drawn_within_its_tab() {
        let wear = Wear::of(Theme::of(Appearance::Dark));
        let measure = measure();
        let mut tabs = many(4);

        tabs.focus(tabs.open()[0].id);

        let lines = |look: ChromeLook| -> Vec<f32> {
            let chrome = chrome(&tabs, WINDOW, look);
            let mut sketch = Sketch::new(&wear, &measure);

            chrome.draw(&tabs, None, look, &mut sketch);

            let mut within = None;
            let mut lines = Vec::new();

            for shape in &sketch.shapes {
                match shape {
                    Shape::Moving(Moving::Enter(coming)) => {
                        within = coming.width.map(|width| (coming.at.0, coming.at.0 + width));
                    }

                    Shape::Fill { rect, .. } if rect.width <= 1.0 => {
                        let (left, right) = within.unwrap();

                        assert!(rect.x >= left && rect.right() <= right, "{rect:?}");

                        lines.push(rect.x);
                    }

                    _ => {}
                }
            }

            lines
        };
        let alone = ChromeLook {
            style: TabStyle::Lines,
            ..LOOK
        };
        let aside = ChromeLook {
            has_the_settings: true,
            ..alone
        };
        let open = ChromeLook {
            is_in_the_settings: true,
            ..aside
        };

        assert_eq!(lines(LOOK), [0.0; 0]);
        assert_eq!(lines(alone).len(), 2);
        assert_eq!(lines(aside).len(), 3);
        assert_eq!(lines(open).len(), 3);
    }

    #[test]
    fn a_programs_own_buttons_stay_beside_the_window_buttons_however_little_room_there_is() {
        let look = ChromeLook {
            own_buttons: 4,
            has_an_icon: true,
            ..LOOK
        };

        for thickness in [Thickness::Small, Thickness::Usual, Thickness::Large] {
            for scale in [1.0, 1.5, 2.0] {
                for (count, width) in [(1, 1140.0), (40, 1140.0), (6, 600.0)] {
                    let measure = Measure::like(scale, 8.0 * scale, 17.0 * scale);
                    let window = Rect::new(0.0, 0.0, width * scale, 400.0 * scale);
                    let look = ChromeLook { thickness, ..look };

                    let chrome = Chrome::laid_out(&many(count), window, &measure, look);

                    let own: Vec<Rect> = (0..4)
                        .map(|place| chrome.part_rect(Part::Own(place)).unwrap())
                        .collect();
                    let minimize = chrome.part_rect(Part::Minimize).unwrap();

                    for (place, rect) in own.iter().enumerate() {
                        let (x, y) = middle_of(*rect);

                        assert_eq!(chrome.part_at(x, y), Some(Part::Own(place)));
                        assert_eq!(rect.width, rect.height);
                        assert!(rect.y >= 0.0 && rect.bottom() <= chrome.whole.height);
                    }

                    assert!(own.windows(2).all(|two| two[0].right() <= two[1].x));
                    assert!(own[3].right() < chrome.divider.unwrap().x);
                    assert!(chrome.divider.unwrap().right() < minimize.x);
                    assert!(chrome.strip.right() < own[0].x, "{count} {width} {scale}");
                    assert!(chrome.part_rect(Part::OpenTab).unwrap().right() <= own[0].x);
                }
            }
        }
    }

    #[test]
    fn a_program_without_settings_has_its_own_buttons_right_beside_the_window_buttons() {
        let look = ChromeLook {
            own_buttons: 3,
            ..LOOK
        };

        for thickness in [Thickness::Small, Thickness::Usual, Thickness::Large] {
            let look = ChromeLook { thickness, ..look };
            let tabbed = chrome(&many(2), WINDOW, look).without_settings();
            let titled = Chrome::titled(WINDOW, &measure(), look);
            let gap_of = |chrome: &Chrome| {
                chrome.part_rect(Part::Minimize).unwrap().x - chrome.divider.unwrap().right()
            };

            assert!(
                (gap_of(&tabbed) - gap_of(&titled)).abs() <= 1.0,
                "{thickness:?}"
            );
        }
    }

    #[test]
    fn a_window_that_shows_no_tabs_keeps_its_buttons_and_is_moved_by_the_room_between() {
        let look = ChromeLook {
            own_buttons: 2,
            has_an_icon: true,
            has_the_settings: false,
            hides_the_tabs: true,
            ..LOOK
        };

        let chrome = chrome(&many(1), WINDOW, look);
        let opens = chrome.part_rect(Part::OpenTab).unwrap();
        let first = chrome.part_rect(Part::Own(0)).unwrap();

        assert!(chrome.tabs.is_empty());
        assert!(opens.x > chrome.part_rect(Part::Icon).unwrap().right());
        assert_eq!(chrome.part_rect(Part::Settings), None);
        assert_eq!(
            chrome.part_at((opens.right() + first.x) / 2.0, 20.0),
            Some(Part::Empty)
        );
    }

    #[test]
    fn a_tab_not_saved_wears_a_dot_where_it_is_closed_until_it_is_pointed_at() {
        let wear = Wear::of(Theme::of(Appearance::Dark));
        let measure = measure();
        let mut tabs = many(3);

        let marked = tabs.focused().id;

        tabs.tab_mut(marked).unwrap().is_unsaved = true;

        let chrome = Chrome::laid_out(&tabs, WINDOW, &measure, LOOK);
        let dots = |pointed| {
            let mut sketch = Sketch::new(&wear, &measure);

            chrome.draw(&tabs, pointed, LOOK, &mut sketch);

            sketch
                .shapes
                .iter()
                .filter(|shape| {
                    matches!(
                        shape,
                        Shape::Fill { rect, tint, .. }
                            if rect.width == 8.0 && tint.colour == wear.accent
                    )
                })
                .count()
        };

        assert_eq!(dots(None), 1);
        assert_eq!(dots(Some(Part::Tab(marked))), 0);
    }

    #[test]
    fn there_is_room_to_move_the_window_by() {
        for count in [1, 6, 40] {
            let chrome = chrome(&many(count), WINDOW, LOOK);

            let empty = (0..1140)
                .flat_map(|x| (0..680).step_by(3).map(move |y| (x as f32, y as f32)))
                .filter(|(x, y)| chrome.part_at(*x, *y) == Some(Part::Empty))
                .count();

            assert!(empty > 150, "{count}: {empty}");
        }
    }

    #[test]
    fn the_focused_tab_is_in_sight_however_many_there_are() {
        for count in [1, 6, 40] {
            let mut tabs = many(count);

            for _ in 0..count {
                tabs.focus_the_next();

                let chrome = chrome(&tabs, WINDOW, LOOK);
                let rect = chrome
                    .tabs
                    .iter()
                    .find(|placed| placed.id == tabs.focused().id)
                    .unwrap()
                    .rect;

                assert!(rect.x >= chrome.strip.x - 0.5, "{count} {rect:?}");
                assert!(rect.y >= chrome.strip.y - 0.5, "{count} {rect:?}");
                assert!(
                    rect.right() <= chrome.strip.right() + 0.5,
                    "{count} {rect:?} {:?}",
                    chrome.strip
                );
                assert!(
                    rect.bottom() <= chrome.strip.bottom() + 0.5,
                    "{count} {rect:?} {:?}",
                    chrome.strip
                );
            }
        }
    }

    #[test]
    fn the_focused_tab_can_always_be_closed_by_its_end() {
        for (count, width) in [(1, 1140.0), (3, 1140.0), (40, 1140.0), (6, 320.0)] {
            let mut tabs = Tabs::with_one("~".to_owned());

            for _ in 1..count {
                tabs.open_beside_the_focused(tab("~"));
            }

            let chrome = chrome(&tabs, Rect { width, ..WINDOW }, LOOK);
            let focused = tabs.focused().id;

            let placed = chrome
                .tabs
                .iter()
                .find(|placed| placed.id == focused)
                .unwrap();
            let closing = placed.closing.unwrap();
            let (x, y) = middle_of(closing);

            assert!(closing.x > placed.rect.x + 24.0, "{count} {width}");
            assert_eq!(chrome.part_at(x, y), Some(Part::CloseTab(focused)));
        }
    }

    #[test]
    fn a_tab_with_a_short_name_is_as_wide_focused_or_not() {
        let mut tabs = Tabs::with_one("~".to_owned());

        let first = tabs.focused().id;

        tabs.open_beside_the_focused(tab("~"));

        let width_of_the_first =
            |tabs: &Tabs| chrome(tabs, WINDOW, LOOK).tab_rect(first).unwrap().width;
        let behind = width_of_the_first(&tabs);

        tabs.focus(first);

        assert_eq!(width_of_the_first(&tabs), behind);
    }

    #[test]
    fn a_tab_held_stays_in_the_strip_and_takes_the_place_it_is_over() {
        let mut tabs = many(3);

        let ids: Vec<_> = tabs.open().iter().map(|tab| tab.id).collect();

        tabs.focus(ids[0]);

        let mut chrome = chrome(&tabs, WINDOW, LOOK);

        let (first, _) = middle_of(chrome.tab_rect(ids[0]).unwrap());
        let last = chrome.tab_rect(ids[2]).unwrap().right() - 1.0;

        assert_eq!(chrome.place_for(ids[0], first), 0);
        assert_eq!(chrome.place_for(ids[0], last), 2);

        chrome.hold(ids[0], 9000.0);

        let held = chrome.tabs[0].rect;

        assert!(held.right() <= chrome.strip.right() + 1.0);
        assert!(held.bottom() <= chrome.strip.bottom() + 1.0);
    }

    #[test]
    fn a_compositor_that_cannot_minimize_is_not_asked_to() {
        let look = ChromeLook {
            can_minimize: false,
            ..LOOK
        };

        let chrome = chrome(&many(1), WINDOW, look);

        assert_eq!(chrome.part_rect(Part::Minimize), None);
    }

    #[test]
    fn the_terminal_never_lies_under_what_is_always_there() {
        for width in [320.0, 700.0, 1140.0, 2400.0] {
            let window = Rect { width, ..WINDOW };
            let chrome = chrome(&many(4), window, LOOK);
            let shared = chrome.body.shared_with(&chrome.whole);

            assert!(shared.width * shared.height < 1.0, "{width}");
            assert!(chrome.body.width > 150.0, "{width}");
            assert!(chrome.body.right() <= width);
        }
    }

    #[test]
    fn letters_of_uneven_widths_are_never_cut_where_there_is_room() {
        let wear = Wear::of(Theme::of(Appearance::Dark));
        let measure = crate::geometry::tests::uneven();
        let mut tabs = Tabs::with_one("claude · api".to_owned());

        let building = tabs.open_beside_the_focused(tab("npm run build"));
        let focused = tabs.open_beside_the_focused(tab("will it fit"));
        let waiting = tabs.open()[0].id;

        pane_of(&mut tabs, building).working = Working::Somewhat(62);
        pane_of(&mut tabs, waiting).working = Working::Waiting;
        tabs.focus(focused);

        let chrome = Chrome::laid_out(&tabs, WINDOW, &measure, LOOK);
        let mut sketch = Sketch::new(&wear, &measure);

        chrome.draw(&tabs, None, LOOK, &mut sketch);

        let written: Vec<&str> = sketch
            .shapes
            .iter()
            .filter_map(|shape| match shape {
                Shape::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect();

        assert!(
            written.iter().all(|text| !text.contains('…')),
            "{written:?}"
        );

        assert!(written.contains(&"?"), "{written:?}");
    }

    #[test]
    fn every_state_is_drawn_within_the_window() {
        let wear = Wear::of(Theme::of(Appearance::Dark));
        let measure = measure();
        let mut tabs = many(6);

        let ids: Vec<_> = tabs.open().iter().map(|tab| tab.id).collect();
        let states = [
            Working::Going,
            Working::Somewhat(64),
            Working::Failed,
            Working::Waiting,
            Working::Paused(3),
        ];

        for (id, working) in ids.iter().zip(states) {
            pane_of(&mut tabs, *id).working = working;
        }

        for width in [320.0, 700.0, 1140.0] {
            for has_the_settings in [false, true] {
                let look = ChromeLook {
                    has_the_settings,
                    is_in_the_settings: has_the_settings,
                    ..LOOK
                };
                let window = Rect { width, ..WINDOW };

                let chrome = chrome(&tabs, window, look);

                let mut sketch = Sketch::new(&wear, &measure);

                chrome.draw(&tabs, Some(Part::Tab(ids[1])), look, &mut sketch);

                assert!(!sketch.shapes.is_empty());

                for shape in &sketch.shapes {
                    if let Shape::Text { x, text, .. } = shape {
                        assert!(*x < width && !text.contains('\n'), "{width} {text}");
                    }
                }
            }
        }
    }

    #[test]
    fn every_tab_without_the_focus_lies_on_a_ground_where_they_are_filled() {
        let wear = Wear::of(Theme::of(Appearance::Dark));
        let measure = measure();
        let tabs = many(3);

        for (style, is_in_the_settings, expected) in [
            (TabStyle::Filled, false, 3),
            (TabStyle::Filled, true, 3),
            (TabStyle::Lines, false, 0),
            (TabStyle::Lines, true, 0),
        ] {
            let look = ChromeLook {
                has_the_settings: true,
                is_in_the_settings,
                style,
                ..LOOK
            };
            let chrome = chrome(&tabs, WINDOW, look);
            let mut sketch = Sketch::new(&wear, &measure);

            chrome.draw(&tabs, None, look, &mut sketch);

            let grounds = sketch
                .shapes
                .iter()
                .filter(|shape| {
                    matches!(
                        shape,
                        Shape::Moving(Moving::Glow { tint, is_on: true, .. })
                            if tint.colour == wear.raised
                    )
                })
                .count();

            assert_eq!(grounds, expected, "{style:?} {is_in_the_settings}");
        }

        assert_ne!(wear.raised, wear.bar);
    }

    #[test]
    fn a_tab_on_a_host_says_which_in_its_colour_unless_told_not_to() {
        let wear = Wear::of(Theme::of(Appearance::Dark));
        let measure = measure();
        let mut tabs = many(2);

        let away = tabs.open()[0].id;
        let pane = pane_of(&mut tabs, away);

        pane.host = Host::of("box", "me@box");
        pane.name = Name::of("ssh me@box", "fish", "here");

        let written = |look: ChromeLook| -> Vec<String> {
            let chrome = Chrome::laid_out(&tabs, WINDOW, &measure, look);
            let mut sketch = Sketch::new(&wear, &measure);

            chrome.draw(&tabs, None, look, &mut sketch);

            sketch
                .shapes
                .iter()
                .filter_map(|shape| match shape {
                    Shape::Text { text, behind, .. } if text == "box" => {
                        assert_eq!(*behind, wear.colour_of(Hue::of_a_name("box")));
                        Some(text.to_string())
                    }

                    Shape::Text { text, .. } if text.contains("ssh") => Some(text.to_string()),
                    _ => None,
                })
                .collect()
        };

        assert_eq!(written(LOOK), ["box", "ssh"]);
        assert_eq!(
            written(ChromeLook {
                tells_hosts: false,
                ..LOOK
            }),
            ["ssh me@box"]
        );
    }

    #[test]
    fn a_tab_typing_in_all_shows_its_sign_only_while_panes_are_seen() {
        let wear = Wear::of(Theme::of(Appearance::Dark));
        let measure = measure();
        let mut first = tab("left");

        first.join(tab("right"), first.focused(), crate::Side::Right);

        let mut tabs = Tabs::with(first);
        let signs = |tabs: &Tabs| -> usize {
            let chrome = Chrome::laid_out(tabs, WINDOW, &measure, LOOK);
            let mut sketch = Sketch::new(&wear, &measure);

            chrome.draw(tabs, None, LOOK, &mut sketch);

            sketch
                .shapes
                .iter()
                .filter(|shape| {
                    matches!(
                        shape,
                        Shape::Icon {
                            icon: crate::Icon::Together,
                            ..
                        }
                    )
                })
                .count()
        };

        assert_eq!(signs(&tabs), 0);

        tabs.focused_mut().types_in_all = true;

        assert_eq!(signs(&tabs), 1);

        tabs.focused_mut().is_filled_by_one = true;

        assert_eq!(signs(&tabs), 0);
    }

    const OF_A_PROGRAM: ChromeLook = ChromeLook {
        has_an_icon: true,
        has_plain_tabs: true,
        ..LOOK
    };

    fn folded(tabs: &Tabs, window: Rect, folds: &mut Folds) -> Chrome {
        Chrome::folded(tabs, window, &measure(), OF_A_PROGRAM, folds)
    }

    fn widths_of(chrome: &Chrome) -> Vec<f32> {
        chrome.tabs.iter().map(|tab| tab.rect.width).collect()
    }

    #[test]
    fn the_tab_that_is_shown_is_open_and_all_others_are_folded_alike() {
        let mut tabs = many(4);

        let chrome = folded(&tabs, WINDOW, &mut Folds::default());
        let shown = tabs.focused_place();
        let widths = widths_of(&chrome);

        assert_eq!(widths[shown], 220.0);
        assert!(
            widths
                .iter()
                .enumerate()
                .all(|(place, width)| place == shown || *width == 168.0)
        );

        tabs.focus(tabs.open()[0].id);

        let other = folded(&tabs, WINDOW, &mut Folds::default());

        assert_eq!(widths_of(&other)[0], 220.0);
        assert_eq!(
            other.part_rect(Part::OpenTab),
            chrome.part_rect(Part::OpenTab)
        );
    }

    #[test]
    fn names_of_quiet_tabs_stay_above_the_open_one_while_it_glides_past() {
        let wear = Wear::of(Theme::of(Appearance::Dark));
        let measure = measure();
        let tabs = many(3);

        let window = Rect::new(0.0, 0.0, 960.0, 600.0);
        let chrome = folded(&tabs, window, &mut Folds::default());
        let mut sketch = Sketch::new(&wear, &measure);

        chrome.draw(&tabs, None, OF_A_PROGRAM, &mut sketch);

        let place_of = |is_it: &dyn Fn(&Shape) -> bool| sketch.shapes.iter().position(is_it);
        let open = place_of(&|shape| matches!(shape, Shape::Moving(Moving::OpenTab { .. })));
        let quiet = place_of(&|shape| matches!(shape, Shape::Text { text, .. } if text == "one"));

        assert!(quiet.unwrap() > open.unwrap());
    }

    #[test]
    fn tabs_stay_with_the_edge_of_the_page_while_the_sidebar_is_resized() {
        let wear = Wear::of(Theme::of(Appearance::Dark));
        let measure = measure();
        let tabs = many(3);

        let window = Rect::new(0.0, 0.0, 1600.0, 600.0);
        let began = Instant::now();
        let mut mover = Mover::default();
        let mut folds = Folds::default();

        let mut seen_at = |frame: u32, edge: f32| {
            let moment = Moment {
                now: began + frame * Duration::from_millis(16),
                is_still: false,
                stand: Stand {
                    size: (1600, 600),
                    scale: 1.0,
                },
            };
            let mut sketch = Sketch::new(&wear, &measure);

            folds.begin_with_the_page(Some(edge));
            folded(&tabs, window, &mut folds).draw(&tabs, None, OF_A_PROGRAM, &mut sketch);
            mover.begin(&Tiles::NONE, moment);
            mover.place(sketch.shapes.iter(), moment);

            let outline = mover
                .placed()
                .iter()
                .find_map(|shape| match shape {
                    Shape::Fill { rect, tint, radius }
                        if tint.colour == wear.line && *radius > 0.0 =>
                    {
                        Some(*rect)
                    }

                    _ => None,
                })
                .unwrap();
            let mut names = Vec::new();
            let mut clip = None;

            for shape in mover.placed() {
                match shape {
                    Shape::ClipTo(rect) => clip = *rect,

                    Shape::Text { text, x, .. }
                        if text.starts_with("one") || text.starts_with("another") =>
                    {
                        assert!(clip.is_none_or(|clip| clip.x <= *x && *x < clip.right()));

                        names.push(*x);
                    }

                    _ => {}
                }
            }

            let plus = mover.placed().iter().find_map(|shape| match shape {
                Shape::Icon {
                    rect,
                    icon: Icon::Plus,
                    ..
                } => Some(rect.x),
                _ => None,
            });

            names.extend([outline.x, outline.right(), plus.unwrap()]);
            names
        };

        let before = seen_at(0, 200.0);

        let moved_by = |across: f32| before.iter().map(|x| x + across).collect::<Vec<f32>>();

        assert_eq!(before.len(), 6);
        assert_eq!(seen_at(1, 240.0), moved_by(40.0));
        assert_eq!(seen_at(2, 217.0), moved_by(17.0));
    }

    #[test]
    fn a_tab_says_how_far_its_work_is_beside_its_name_and_keeps_its_icon() {
        let wear = Wear::of(Theme::of(Appearance::Dark));
        let measure = measure();

        let mut tabs = many(3);

        let busy = tabs.open()[0].id;

        pane_of(&mut tabs, busy).working = Working::Somewhat(62);

        for (window, pointed, is_told) in [
            (960.0, None, true),
            (960.0, Some(Part::Tab(busy)), true),
            (330.0, None, false),
        ] {
            let window = Rect::new(0.0, 0.0, window, 600.0);
            let chrome = folded(&tabs, window, &mut Folds::default());
            let lies = chrome.tab_rect(busy).unwrap();

            let mut sketch = Sketch::new(&wear, &measure);

            chrome.draw(&tabs, pointed, OF_A_PROGRAM, &mut sketch);

            let told: Vec<f32> = sketch
                .shapes
                .iter()
                .filter_map(|shape| match shape {
                    Shape::Text { text, x, .. } if text.contains("62") => Some(*x),
                    _ => None,
                })
                .collect();

            assert_eq!(told.len(), usize::from(is_told), "{window:?} {pointed:?}");
            assert!(told.iter().all(|x| *x > lies.x && *x < lies.right()));
            assert!(
                !sketch
                    .shapes
                    .iter()
                    .any(|shape| matches!(shape, Shape::Moving(Moving::Orbit { .. })))
            );
        }
    }

    #[test]
    fn many_tabs_fold_as_far_as_their_icon_and_are_scrolled_only_then() {
        let window = Rect::new(0.0, 0.0, 960.0, 600.0);
        let few = folded(&many(15), window, &mut Folds::default());

        assert_eq!(few.is_cut, (false, false));
        assert!(widths_of(&few).iter().all(|width| *width >= 28.0));

        assert_eq!(few.part_rect(Part::AllTabs), None);

        let mut folds = Folds::default();
        let mut tabs = many(60);

        tabs.focus(tabs.open()[0].id);

        let chrome = folded(&tabs, window, &mut folds);
        let shown = tabs.focused().id;

        assert!(chrome.is_cut.1);
        assert!(chrome.tab_rect(shown).unwrap().width > 140.0);
        assert!(folds.scroll(400.0));
        assert!(folded(&tabs, window, &mut folds).is_cut.0);

        let last = tabs.open()[59].id;

        tabs.focus(last);

        let chrome = folded(&tabs, window, &mut folds);

        let (plus, all) = (
            chrome.part_rect(Part::OpenTab).unwrap(),
            chrome.part_rect(Part::AllTabs).unwrap(),
        );

        assert_eq!(chrome.is_cut, (true, false));
        assert!(chrome.tab_rect(last).unwrap().width > 140.0);
        assert!(plus.right() < all.x && all.right() < chrome.part_rect(Part::Minimize).unwrap().x);
        assert!(!folds.scroll(50.0));
    }

    #[test]
    fn the_next_tab_can_be_closed_where_the_last_one_was_until_the_pointer_leaves() {
        let window = Rect::new(0.0, 0.0, 700.0, 600.0);
        let mut folds = Folds::default();
        let mut tabs = many(8);

        tabs.focus(tabs.open()[2].id);

        let before = folded(&tabs, window, &mut folds);
        let first = tabs.focused().id;
        let closed_at = |chrome: &Chrome, tab: TabId| {
            chrome
                .tabs
                .iter()
                .find(|placed| placed.id == tab)
                .and_then(|placed| placed.closing)
                .unwrap()
        };

        folds.keeps(&before, first);

        let next = tabs.open()[3].id;

        tabs.close(first);
        tabs.focus(next);

        let after = folded(&tabs, window, &mut folds);

        assert_eq!(closed_at(&after, next), closed_at(&before, first));

        assert!(folds.lets_go());
        assert!(!folds.lets_go());
    }

    #[test]
    fn no_tab_changes_its_width_once_the_pointer_leaves_after_the_last_one_was_closed() {
        let window = Rect::new(0.0, 0.0, 1140.0, 600.0);

        for count in [2, 3, 12] {
            let mut folds = Folds::default();
            let mut tabs = many(count);

            let last = tabs.open()[count - 1].id;

            tabs.focus(last);

            let before = folded(&tabs, window, &mut folds);

            folds.keeps(&before, last);
            tabs.close(last);

            let at_once = folded(&tabs, window, &mut folds);

            assert!(!folds.lets_go());

            let after = folded(&tabs, window, &mut folds);
            let widths = |chrome: &Chrome| -> Vec<f32> {
                chrome.tabs.iter().map(|placed| placed.rect.width).collect()
            };

            assert_eq!(widths(&at_once), widths(&after));
        }
    }

    #[test]
    fn the_first_tab_begins_where_the_page_beside_a_side_bar_does() {
        const SIDE: f32 = 236.0;

        let tabs = many(3);
        let mut folds = Folds::default();

        let alone = folded(&tabs, WINDOW, &mut folds);

        assert!(folds.begin_with_the_page(Some(SIDE)));
        assert!(!folds.begin_with_the_page(Some(SIDE)));

        let beside = folded(&tabs, WINDOW, &mut folds);
        let first = beside.tab_rect(tabs.open()[0].id).unwrap();

        assert!(alone.tab_rect(tabs.open()[0].id).unwrap().x < SIDE / 2.0);
        assert_eq!(first.x, SIDE - 1.0);
        assert_eq!(first.bottom(), beside.whole.bottom());
        assert_eq!(beside.corner_of_the_page.x, first.x);
    }

    #[test]
    fn the_icon_and_the_name_stand_over_those_of_the_side_bar() {
        const SIDE: f32 = 236.0;
        const RAIL: f32 = 52.0;

        let look = ChromeLook {
            has_an_icon: true,
            ..OF_A_PROGRAM
        };
        let middle = |chrome: &Chrome| {
            let icon = chrome.part_rect(Part::Icon).unwrap();

            icon.x + icon.width / 2.0
        };
        let mut folds = Folds::default();

        folds.begin_with_the_page(Some(SIDE));

        let tabbed = Chrome::folded(&many(2), WINDOW, &measure(), look, &mut folds)
            .over_a_side(SIDE, &measure());
        let titled = Chrome::titled(WINDOW, &measure(), look);
        let over = |ends| titled.clone().over_a_side(ends, &measure());

        let first_row = tabbed.body.y + 10.0;
        let above_and_below = |chrome: &Chrome| {
            let icon = chrome.part_rect(Part::Icon).unwrap();

            (icon.y, first_row - icon.bottom())
        };

        for chrome in [&tabbed, &over(SIDE)] {
            let (above, below) = above_and_below(chrome);

            assert_eq!(above, below);
        }

        assert_eq!(middle(&tabbed), 30.0);
        assert_eq!(tabbed.room_of_the_name().unwrap().x, 49.0);
        assert_eq!(middle(&over(SIDE)), 30.0);
        assert_eq!(over(SIDE).strip_of_the_title().x, 49.0);
        assert_eq!(
            Chrome::titled(
                WINDOW,
                &measure(),
                ChromeLook {
                    has_an_icon: false,
                    ..OF_A_PROGRAM
                },
            )
            .over_a_side(SIDE, &measure())
            .strip_of_the_title()
            .x,
            21.0
        );
        assert_eq!(middle(&over(RAIL)), RAIL / 2.0);
        assert!(over(RAIL).strip_of_the_title().x > RAIL);
        assert_eq!(
            over(RAIL).strip_of_the_title().right(),
            titled.strip_of_the_title().right()
        );
    }

    #[test]
    fn a_side_bar_that_leaves_no_room_for_tabs_lets_them_begin_beside_the_icon() {
        let tabs = many(3);
        let mut folds = Folds::default();

        folds.begin_with_the_page(Some(WINDOW.width - 180.0));

        let chrome = folded(&tabs, WINDOW, &mut folds);

        assert!(chrome.tab_rect(tabs.open()[0].id).unwrap().x < 60.0);
        assert!(
            chrome
                .room_of_the_name()
                .is_none_or(|room| room.right() < 60.0)
        );
    }

    #[test]
    fn the_line_around_the_page_runs_on_around_the_tab_that_is_open_and_stays_below_the_others() {
        let tabs = many(3);
        let wear = Wear::of(Theme::of(Appearance::Dark));
        let measure = measure();

        let chrome = folded(&tabs, WINDOW, &mut Folds::default());
        let mut on = Sketch::new(&wear, &measure);

        chrome.draw(&tabs, None, OF_A_PROGRAM, &mut on);

        let open: Vec<Rect> = on
            .shapes
            .iter()
            .filter_map(|shape| match shape {
                Shape::Moving(Moving::OpenTab { rect, line, .. }) => {
                    assert_eq!(*line, Tint::solid(wear.line));
                    Some(*rect)
                }

                _ => None,
            })
            .collect();

        assert_eq!(open, [chrome.tab_rect(tabs.focused().id).unwrap()]);
    }

    #[test]
    fn a_neighbour_makes_way_once_the_edge_of_the_held_tab_is_past_its_middle() {
        let mut tabs = many(4);

        tabs.focus(tabs.open()[1].id);

        let chrome = folded(&tabs, WINDOW, &mut Folds::default());
        let held = tabs.focused().id;

        let left = chrome.tab_rect(held).unwrap().x;
        let place = |by: f32| chrome.place_when_held(held, left + by);

        assert_eq!(place(0.0), 1);
        assert_eq!(place(83.0), 1);
        assert_eq!(place(86.0), 2);
        assert_eq!(place(254.0), 3);
        assert_eq!(place(-83.0), 1);
        assert_eq!(place(-86.0), 0);
    }

    #[test]
    fn a_name_without_room_is_known_and_so_is_the_place_that_awaits_a_tab() {
        let mut tabs = many(20);
        let mut folds = Folds::default();
        let window = Rect::new(0.0, 0.0, 700.0, 600.0);

        tabs.focus(tabs.open()[0].id);

        let measure = measure();
        let chrome = folded(&tabs, window, &mut folds);

        assert!(
            chrome
                .names_cut_short(&tabs, &measure)
                .all(|(tab, _)| tab.id != tabs.focused().id)
        );
        assert!(chrome.names_cut_short(&tabs, &measure).count() > 8);

        let awaited = tabs.open()[3].id;

        folds.awaits(Some(awaited));

        let chrome = folded(&tabs, window, &mut folds);

        assert!(chrome.tab_rect(awaited).unwrap().width > 140.0);
        assert!(chrome.tab_rect(tabs.focused().id).unwrap().width < 60.0);
    }

    #[test]
    fn the_icon_lies_as_far_from_the_side_as_from_the_top_and_the_page_in_bars_of_every_thickness()
    {
        let measure = measure();

        for thickness in [Thickness::Small, Thickness::Usual, Thickness::Large] {
            let height = super::beside::height(&measure, thickness);
            let icon = thickness.icon(height, &measure);

            assert_eq!(icon.y, height - icon.bottom(), "{thickness:?}");
            assert_eq!(icon.y, icon.x, "{thickness:?}");
        }
    }
}
