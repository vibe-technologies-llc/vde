use std::time::Duration;

use vde_color::{Described, Stored};
use vde_config::TitleBarClick;
use vde_core::{Point, Rect, Seen, Size};
use vde_widgets::{Chrome, ChromeLook, Measure, Part, Thickness};
use vde_wm::{Placement, Window, WindowId};
use wayland_protocols::xdg::decoration::zv1::server::{
    zxdg_decoration_manager_v1::{self, ZxdgDecorationManagerV1},
    zxdg_toplevel_decoration_v1::{self, Mode, ZxdgToplevelDecorationV1},
};
use wayland_server::{
    Client, DataInit, Dispatch, DisplayHandle, Resource, WEnum, backend::ClientId,
};

use super::{
    Look, Placed, Shape, Shell, Stands,
    arranging::cut_to,
    overview::{clipped, moved},
    seat::Edges,
    shifted,
    surface::SurfaceId,
    window::Toplevel,
};

pub const REACH_OF_A_SHADOW: i32 = 24;

const CORNER: f32 = 12.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Piece {
    #[default]
    Picture,
    Shadow,
    Bar,
    Shade,
    Empty,
    Veil,
    Line,
    Seam,
    Ring,
    Crown,
    Handle,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Round {
    pub area: Rect,
    pub corner: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Order {
    pub are_buttons_first: bool,
    pub is_leftward: bool,
}

#[derive(Clone, Debug)]
pub struct Bars {
    pub measure: Measure,
    pub thickness: Thickness,
    pub shows_icons: bool,
    pub order: Order,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub title: String,
    pub stands: Stands,
    pub app_id: String,
    pub size: Size,
    pub look: ChromeLook,
    pub pointed: Option<Part>,
    pub pressed: Option<Part>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Spot {
    Part(Part),
    Edge(Edges),
}

#[derive(Clone, Copy, Debug)]
struct Click {
    window: WindowId,
    at: Duration,
    place: Point,
}

#[derive(Debug)]
pub struct BarOfAWindow {
    pub area: Rect,
    pub parts: Vec<(Part, Rect)>,
    pub is_maximized: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BarClicks {
    pub double_click: TitleBarClick,
    pub middle_click: TitleBarClick,
    pub right_click: TitleBarClick,
}

impl Default for BarClicks {
    fn default() -> Self {
        Self {
            double_click: TitleBarClick::Maximize,
            middle_click: TitleBarClick::Nothing,
            right_click: TitleBarClick::Menu,
        }
    }
}

#[derive(Debug, Default)]
pub struct Frames {
    bars: Option<Bars>,
    clicks: BarClicks,
    pointed: Option<(WindowId, Spot)>,
    pressed: Option<(WindowId, Part)>,
    clicked: Option<Click>,
}

impl Placed {
    pub(super) fn carried(self, from: Rect, to: Rect) -> Self {
        let share = |now: i32, before: i32| now as f32 / before.max(1) as f32;
        let smaller =
            share(to.size.width, from.size.width).min(share(to.size.height, from.size.height));

        Self {
            area: moved(self.area, from, to),
            round: self.round.map(|round| Round {
                area: moved(round.area, from, to),
                corner: round.corner * smaller,
            }),
            ..self
        }
    }

    pub(super) const fn of_a_frame(
        frame: SurfaceId,
        piece: Piece,
        area: Rect,
        round: Round,
    ) -> Self {
        Self {
            surface: frame,
            piece,
            area,
            uncut: None,
            seen: Seen::WHOLE,
            opacity: 1.0,
            colours: Described::SRGB,
            stored: Stored::AS_USUAL,
            round: Some(round),
            is_a_miniature: false,
            is_former: false,
        }
    }
}

impl Order {
    pub fn of_the_parts(self, chrome: Chrome) -> Chrome {
        let chrome = if self.are_buttons_first {
            chrome.with_its_buttons_first()
        } else {
            chrome
        };

        if self.is_leftward {
            chrome.read_leftward()
        } else {
            chrome
        }
    }
}

impl Bars {
    fn chrome(&self, frame: &Frame) -> Chrome {
        let Size { width, height } = frame.size;

        self.order.of_the_parts(Chrome::titled(
            vde_widgets::Rect::new(0.0, 0.0, width as f32, height as f32),
            &self.measure,
            frame.look,
        ))
    }

    pub fn height(&self) -> i32 {
        self.height_of(ChromeLook {
            thickness: self.thickness,
            ..ChromeLook::default()
        })
    }

    pub fn height_of_a_strip(&self) -> i32 {
        self.height_of(ChromeLook {
            is_a_strip: true,
            ..ChromeLook::default()
        })
    }

    fn height_of(&self, look: ChromeLook) -> i32 {
        let nowhere = vde_widgets::Rect::new(0.0, 0.0, 0.0, 0.0);

        Chrome::titled(nowhere, &self.measure, look)
            .whole
            .height
            .ceil() as i32
    }
}

impl Edges {
    const fn is_none(self) -> bool {
        !(self.top || self.bottom || self.left || self.right)
    }

    pub const fn shape(self) -> Shape {
        match (self.top, self.bottom, self.left, self.right) {
            (true, _, true, _) => Shape::NwResize,
            (true, _, _, true) => Shape::NeResize,
            (_, true, true, _) => Shape::SwResize,
            (_, true, _, true) => Shape::SeResize,
            (true, ..) => Shape::NResize,
            (_, true, ..) => Shape::SResize,
            (_, _, true, _) => Shape::WResize,
            (_, _, _, true) => Shape::EResize,
            _ => Shape::Default,
        }
    }
}

fn edges_around(area: Rect, at: Point) -> Option<Edges> {
    const GRIP: i32 = 8;
    const FROM_A_CORNER: i32 = 18;

    if area.holds(at) || !area.inset(-GRIP).holds(at) {
        return None;
    }

    Some(Edges {
        top: at.y < area.origin.y + FROM_A_CORNER,
        bottom: at.y >= area.bottom() - FROM_A_CORNER,
        left: at.x < area.origin.x + FROM_A_CORNER,
        right: at.x >= area.right() - FROM_A_CORNER,
    })
}

impl Shell {
    pub fn has_bars(&mut self, bars: Bars) {
        let is_first = self.frames.bars.is_none();
        let height = bars.height();
        let is_as_high = self
            .frames
            .bars
            .as_ref()
            .is_some_and(|before| before.height() == height);

        self.frames.bars = Some(bars);
        self.is_stale = true;
        self.tell_x11_how_high_a_bar_is();
        self.ask_for_icons();

        if !is_as_high && !is_first {
            self.tell_windows();
        }
    }

    pub const fn bar_clicks(&mut self, clicks: BarClicks) {
        self.frames.clicks = clicks;
    }

    pub(super) fn height_of_a_bar(&self) -> i32 {
        self.frames.bars.as_ref().map_or(0, Bars::height)
    }

    pub(super) const fn bars(&self) -> Option<&Bars> {
        self.frames.bars.as_ref()
    }

    pub(super) fn looks_with_an_icon(&self) -> Vec<ChromeLook> {
        let Some(bars) = self.bars().filter(|bars| bars.shows_icons) else {
            return Vec::new();
        };
        let with = |is_a_strip| ChromeLook {
            thickness: bars.thickness,
            is_a_strip,
            ..ChromeLook::default()
        };

        if self.dress.by.has_strips() {
            vec![with(false), with(true)]
        } else {
            vec![with(false)]
        }
    }

    pub(super) fn frame_the_window(&mut self, window: WindowId) {
        let Some(toplevel) = self.toplevels.get_mut(&window) else {
            return;
        };
        let Some(surface) = self.surfaces.get(&toplevel.surface) else {
            return;
        };
        let Some(size) = surface.size() else {
            return;
        };

        let whole = Rect {
            size,
            ..Rect::default()
        };
        let bar = toplevel.bar();
        let within_its_margins = toplevel.margins.map(|margins| margins.within(whole));
        let told = within_its_margins.or(toplevel.shown);

        let shown = told.unwrap_or(whole);

        let is_bare =
            shown == whole && (bar > 0 || surface.is_opaque() || toplevel.draws_its_own_bar());

        toplevel.is_bare = is_bare;
        toplevel.geometry = if bar > 0 {
            Some(Rect::new(
                shown.origin.x,
                shown.origin.y - bar,
                shown.size.width,
                shown.size.height + bar,
            ))
        } else {
            told
        };

        let rests_at = toplevel.geometry.map_or(size, |geometry| geometry.size);

        if !toplevel.is_resized && toplevel.rests_at != rests_at {
            toplevel.rests_at = rests_at;
            self.tell_the_watchers();
        }
    }

    pub(super) fn where_a_window_lies(&self, window: &Window) -> Option<Rect> {
        let toplevel = self.toplevels.get(&window.id)?;
        let area = self.area_of_window(window);

        let size = self
            .size_while_veiled(window)
            .or_else(|| toplevel.geometry.map(|geometry| geometry.size))
            .or_else(|| self.size_of(toplevel.surface))
            .unwrap_or(area.size);

        Some(Rect {
            origin: self.pinned_while_shared(window, area, size),
            size,
        })
    }

    fn bar_shown(&self, window: &Window, toplevel: &Toplevel) -> i32 {
        match toplevel.bar() {
            0 if !self.is_or_was_veiled(window.id) => 0,

            0 if window.placement == Placement::Arranged => {
                self.bars().map_or(0, Bars::height_of_a_strip)
            }

            0 => self.height_of_a_bar(),
            bar => bar,
        }
    }

    pub(super) fn size_drawn(&self, toplevel: &Toplevel) -> Option<Size> {
        toplevel
            .geometry
            .map(|geometry| geometry.size)
            .or_else(|| self.size_of(toplevel.surface))
    }

    pub(super) fn place_a_window(&self, window: &Window, placed: &mut Vec<Placed>) {
        let Some(toplevel) = self.toplevels.get(&window.id) else {
            return;
        };
        let Some(lies) = self.where_a_window_lies(window) else {
            return;
        };
        let place = (window.placement == Placement::Arranged)
            .then(|| self.area_of_window(window))
            .filter(|place| !place.contains(&lies));
        let whole = lies;
        let lies = place
            .and_then(|place| lies.shared_with(&place))
            .unwrap_or(lies);
        let bar = self.bar_shown(window, toplevel);
        let is_arranged = window.placement == Placement::Arranged;
        let is_veiled = self.is_or_was_veiled(window.id);

        let picture = Rect {
            origin: self.picture_stays_at(window, whole),
            size: self.size_drawn(toplevel).unwrap_or(whole.size),
        };
        let is_sized_otherwise = is_veiled && picture != whole;

        let is_floating = window.placement == Placement::Floating;
        let is_round = self.is_round(window, toplevel) || is_sized_otherwise && is_floating;

        let can_only_be_grasped = is_veiled && is_floating && !is_round;

        let round = self.round_at(window, lies, is_round);
        let of_the_frame = |piece, area| Placed::of_a_frame(toplevel.frame, piece, area, round);
        let before = placed.len();

        if is_round && !is_arranged {
            placed.push(of_the_frame(
                Piece::Shadow,
                lies.inset(-2 * REACH_OF_A_SHADOW),
            ));
        } else if can_only_be_grasped {
            placed.push(Placed {
                opacity: 0.0,
                ..of_the_frame(Piece::Shadow, lies.inset(-2 * REACH_OF_A_SHADOW))
            });
        }

        if is_sized_otherwise {
            placed.push(of_the_frame(Piece::Empty, lies));
        }

        let first = placed.len();

        self.place(
            toplevel.surface,
            shifted(picture.origin, toplevel.geometry),
            placed,
        );

        if is_sized_otherwise {
            let seen = picture.shared_with(&lies).unwrap_or_default();
            let cut: Vec<Placed> = placed
                .drain(first..)
                .filter_map(|placed| clipped(placed, seen))
                .collect();

            placed.extend(cut);
        }

        if let Some(place) = place {
            let cut: Vec<Placed> = placed
                .drain(first..)
                .filter_map(|placed| cut_to(placed, place, whole))
                .collect();

            placed.extend(cut);
        }

        if is_round {
            for placed in &mut placed[first..] {
                placed.round = Some(round);
            }
        }

        self.place_the_veil(window, (lies, self.round_of_a_veil(window, round)), placed);

        if bar > 0 {
            let size = Size {
                height: bar,
                ..lies.size
            };
            let is_their_own = toplevel.bar() == 0;

            placed.push(Placed {
                opacity: if is_their_own {
                    self.clearness_of_what_says_that_it_hangs(window.id)
                } else {
                    1.0
                },
                round: Some(if is_their_own {
                    self.round_of_a_veil(window, round)
                } else {
                    round
                }),
                ..of_the_frame(Piece::Bar, Rect { size, ..lies })
            });
        }

        if is_round {
            placed.push(of_the_frame(Piece::Line, lies));
        }

        let is_used = self
            .desktop
            .focused()
            .is_some_and(|focused| focused.id == window.id);
        let seen_through =
            self.seen_through(Some(window.id)) * toplevel.ruled.is_seen_through(is_used);

        for placed in &mut placed[before..] {
            placed.opacity *= seen_through;
        }
    }

    fn round_of_a_veil(&self, window: &Window, round: Round) -> Round {
        if window.placement == Placement::Floating {
            self.round_at(window, round.area, true)
        } else {
            round
        }
    }

    fn is_round(&self, window: &Window, toplevel: &Toplevel) -> bool {
        match window.placement {
            Placement::Arranged => self.is_dressed(window),
            Placement::Floating | Placement::Tiled(_) => toplevel.is_bare,
            _ => false,
        }
    }

    fn round_at(&self, window: &Window, area: Rect, is_round: bool) -> Round {
        let corner = match (is_round, window.placement) {
            (true, Placement::Arranged) => self.dress.by.corner(),
            (true, _) => CORNER,
            (false, _) => 0.0,
        };

        Round { area, corner }
    }

    pub(super) fn round_of_a_window(&self, window: &Window) -> Option<Round> {
        let toplevel = self.toplevels.get(&window.id)?;
        let lies = self.where_a_window_lies(window)?;

        Some(self.round_at(window, lies, self.is_round(window, toplevel)))
    }

    pub(super) fn window_framed_by(&self, frame: SurfaceId) -> Option<WindowId> {
        self.toplevels
            .iter()
            .find(|(_, toplevel)| toplevel.frame == frame)
            .map(|(window, _)| *window)
    }

    pub fn content_framed_by(&self, frame: SurfaceId) -> Option<SurfaceId> {
        self.toplevels
            .values()
            .find(|toplevel| toplevel.frame == frame)
            .map(|toplevel| toplevel.surface)
    }

    pub fn frame_of(&self, frame: SurfaceId) -> Option<Frame> {
        self.frame_around(self.window_framed_by(frame)?)
    }

    fn frame_around(&self, window: WindowId) -> Option<Frame> {
        let toplevel = self.toplevels.get(&window)?;
        let known = &self.as_it_is_shown(self.desktop.window(window)?);
        let bars = self.frames.bars.as_ref()?;
        let says_only_that_it_hangs = self.is_or_was_veiled(window) && toplevel.bar() == 0;

        let drawn = match (self.size_while_veiled(known), toplevel.geometry) {
            (Some(size), _) => size,
            (None, Some(geometry)) => geometry.size,
            (None, None) => return None,
        };

        let size = if known.placement == Placement::Arranged {
            let place = self.area_of_window(known).size;

            Size {
                width: drawn.width.min(place.width),
                height: drawn.height.min(place.height),
            }
        } else {
            drawn
        };

        Some(Frame {
            title: toplevel.title.clone(),
            stands: self.stands(window),
            app_id: toplevel.app_id.clone(),
            size,
            look: ChromeLook {
                can_minimize: toplevel.parent.is_none(),
                can_maximize: toplevel.can_be_resized(),
                is_maximized: known.placement == Placement::Maximized,
                is_active: self.desktop.looks_used(window),
                thickness: bars.thickness,
                has_an_icon: bars.shows_icons && self.may_have_an_icon(toplevel),
                is_a_strip: says_only_that_it_hangs && known.placement == Placement::Arranged
                    || self.wears_a_strip(known),
                is_tinted: self.is_tinted(known),
                ..ChromeLook::default()
            },
            pointed: self.frames.pointed.and_then(|(pointed, spot)| match spot {
                Spot::Part(part) if pointed == window => Some(part),
                _ => None,
            }),
            pressed: self
                .frames
                .pressed
                .and_then(|(pressed, part)| (pressed == window).then_some(part)),
        })
    }

    pub(super) fn is_hit(&self, placed: &Placed, at: Point) -> bool {
        match (placed.piece, placed.round) {
            (Piece::Picture, _) => {
                let within = Point {
                    x: at.x.saturating_sub(placed.area.origin.x),
                    y: at.y.saturating_sub(placed.area.origin.y),
                };

                placed.area.holds(at)
                    && !self.is_of_a_veiled_window(placed.surface)
                    && self
                        .surfaces
                        .get(&placed.surface)
                        .is_some_and(|surface| surface.is_touched_at(within))
            }

            (Piece::Bar, _) => placed.area.holds(at),
            (Piece::Veil, _) => placed.area.holds(at) && self.is_a_veil_below(placed.surface),

            (Piece::Shadow, Some(round)) => {
                edges_around(round.area, at).is_some()
                    && self
                        .window_framed_by(placed.surface)
                        .is_some_and(|window| self.is_resized_from_around(window))
            }

            (
                Piece::Shadow
                | Piece::Shade
                | Piece::Empty
                | Piece::Line
                | Piece::Seam
                | Piece::Ring
                | Piece::Crown
                | Piece::Handle,
                _,
            ) => false,
        }
    }

    fn is_resized_from_around(&self, window: WindowId) -> bool {
        self.toplevels
            .get(&window)
            .is_some_and(Toplevel::can_be_resized)
            && self
                .desktop
                .window(window)
                .is_some_and(|known| known.placement == Placement::Floating)
    }

    fn spot_below(&self) -> Option<(WindowId, Spot)> {
        let window = self.window_framed_by(self.seat.pointed_at?)?;
        let at = self.pointer()?.at;
        let known = self.as_it_is_shown(self.desktop.window(window)?);
        let area = self.area_of_window(&known);
        let frame = self.frame_around(window);

        let area = Rect {
            size: self
                .size_while_veiled(&known)
                .or_else(|| self.size_drawn(self.toplevels.get(&window)?))?,
            ..area
        };

        if let Some(edges) = edges_around(area, at).filter(|edges| !edges.is_none()) {
            return Some((window, Spot::Edge(edges)));
        }

        let part = self
            .frames
            .bars
            .as_ref()?
            .chrome(&frame?)
            .part_at((at.x - area.origin.x) as f32, (at.y - area.origin.y) as f32)?;

        Some((window, Spot::Part(part)))
    }

    pub(super) fn look_at_the_frame(&mut self) {
        let now = self.spot_below();
        let is_a_part = |spot: Option<(WindowId, Spot)>| matches!(spot, Some((_, Spot::Part(_))));

        let veiled = self
            .seat
            .pointed_at
            .filter(|pointed| now.is_none() && self.is_a_veil_below(*pointed))
            .and_then(|pointed| self.window_framed_by(pointed));

        if let Some(window) = veiled {
            let look = if self.is_unanswering(window) {
                Look::Shape(Shape::Wait)
            } else {
                Look::ARROW
            };

            self.has_the_pointer_moved |= self.seat.look != look;
            self.seat.look = look;
        }

        if self.frames.pointed == now {
            return;
        }

        self.is_stale |= is_a_part(now) || is_a_part(self.frames.pointed);
        self.frames.pointed = now;

        if let Some((_, spot)) = now {
            self.has_the_pointer_moved = true;
            self.seat.look = match spot {
                Spot::Edge(edges) => Look::Shape(edges.shape()),
                Spot::Part(_) => Look::ARROW,
            };
        }
    }

    pub(super) fn press_the_frame(&mut self, code: u16) -> bool {
        const LEFT: u16 = 0x110;
        const RIGHT: u16 = 0x111;
        const MIDDLE: u16 = 0x112;

        self.look_at_the_frame();

        let Some((window, spot)) = self.frames.pointed else {
            return false;
        };

        match (code, spot) {
            (LEFT, Spot::Edge(edges)) => self.resize_by(window, edges),
            (LEFT, Spot::Part(Part::Empty)) => self.press_the_bar_of(window),
            (LEFT, Spot::Part(Part::Icon)) => self.press_the_icon_of(window),

            (LEFT, Spot::Part(part)) => {
                self.frames.pressed = Some((window, part));
                self.is_stale = true;
            }

            (MIDDLE, Spot::Part(Part::Empty)) => {
                self.on_bar_click(window, self.frames.clicks.middle_click);
            }

            (RIGHT, Spot::Part(Part::Empty)) => {
                self.on_bar_click(window, self.frames.clicks.right_click);
            }

            (RIGHT, Spot::Part(_)) => self.show_the_menu_where_it_is_pointed(window),
            _ => {}
        }

        true
    }

    pub(super) fn is_clicked_again(&mut self, window: WindowId) -> bool {
        const AGAIN_WITHIN: Duration = Duration::from_millis(400);
        const AS_NEAR_AS: i32 = 5;

        let Some(place) = self.pointer().map(|pointer| pointer.at) else {
            return false;
        };
        let now = self.now;

        let is_again = self.frames.clicked.take().is_some_and(|last| {
            last.window == window
                && now.saturating_sub(last.at) < AGAIN_WITHIN
                && (last.place.x - place.x).abs() + (last.place.y - place.y).abs() < AS_NEAR_AS
        });

        if !is_again {
            self.frames.clicked = Some(Click {
                window,
                at: now,
                place,
            });
        }

        is_again
    }

    fn press_the_bar_of(&mut self, window: WindowId) {
        if self.is_clicked_again(window) {
            self.on_bar_click(window, self.frames.clicks.double_click);
        } else {
            self.begin_to_move(window);
        }
    }

    fn on_bar_click(&mut self, window: WindowId, action: TitleBarClick) {
        match action {
            TitleBarClick::Maximize => self.turn_if_it_can(window),
            TitleBarClick::Minimize => self.minimize(window),
            TitleBarClick::SendBehind => self.send_behind(window),
            TitleBarClick::StayOnTop => self.toggle_on_top(window),
            TitleBarClick::Close => self.ask_to_close(window),
            TitleBarClick::Menu => self.show_the_menu_where_it_is_pointed(window),
            TitleBarClick::Nothing => {}
        }
    }

    fn press_the_icon_of(&mut self, window: WindowId) {
        if self.is_clicked_again(window) {
            self.ask_to_close(window);
        } else {
            self.show_the_menu_where_it_is_pointed(window);
        }
    }

    fn turn_if_it_can(&mut self, window: WindowId) {
        if self
            .toplevels
            .get(&window)
            .is_some_and(Toplevel::can_be_resized)
        {
            self.turn(window, Placement::Maximized);
        }
    }

    pub(super) fn release_the_frame(&mut self) {
        let Some(pressed) = self.frames.pressed.take() else {
            return;
        };

        self.is_stale = true;

        self.look_at_the_frame();

        let (window, part) = pressed;

        if self.frames.pointed != Some((window, Spot::Part(part))) {
            return;
        }

        self.presses_on_the_bar(window, part);
    }

    pub(super) fn presses_on_the_bar(&mut self, window: WindowId, part: Part) {
        match part {
            Part::Minimize => self.minimize(window),
            Part::Maximize => self.turn_if_it_can(window),

            Part::Close => self.ask_to_close(window),

            Part::Icon => {
                if let Some(bar) = self.bar_of_a_window(window)
                    && let Some((_, icon)) = bar.parts.iter().find(|(part, _)| *part == Part::Icon)
                {
                    let within = Point {
                        x: icon.origin.x - bar.area.origin.x,
                        y: icon.bottom() - bar.area.origin.y,
                    };

                    self.show_the_menu_of(window, within);
                }
            }

            _ => {}
        }
    }

    pub(super) fn bar_of_a_window(&self, window: WindowId) -> Option<BarOfAWindow> {
        let known = self.as_it_is_shown(self.desktop.window(window)?);
        let toplevel = self.toplevels.get(&window)?;

        let bar = Some(self.bar_shown(&known, toplevel)).filter(|bar| *bar > 0)?;
        let origin = self.area_of_window(&known).origin;
        let frame = self.frame_around(window)?;
        let chrome = self.bars()?.chrome(&frame);
        let placed = |rect: vde_widgets::Rect| {
            Rect::new(
                origin.x + rect.x.round() as i32,
                origin.y + rect.y.round() as i32,
                rect.width.round() as i32,
                rect.height.round() as i32,
            )
        };

        let parts = [Part::Icon, Part::Minimize, Part::Maximize, Part::Close]
            .into_iter()
            .filter_map(|part| Some((part, placed(chrome.part_rect(part)?))))
            .collect();

        Some(BarOfAWindow {
            area: Rect::new(origin.x, origin.y, frame.size.width, bar),
            parts,
            is_maximized: frame.look.is_maximized,
        })
    }

    fn show_the_menu_where_it_is_pointed(&self, window: WindowId) {
        let area = self
            .desktop
            .window(window)
            .map(|known| self.area_of_window(known));

        if let (Some(area), Some(pointer)) = (area, self.pointer()) {
            self.show_the_menu_of(
                window,
                Point {
                    x: pointer.at.x - area.origin.x,
                    y: pointer.at.y - area.origin.y,
                },
            );
        }
    }

    pub(super) fn wears_a_bar(&mut self, window: WindowId, asks_for_a_bar: bool) {
        let height = self.height_of_a_bar();
        let Some(toplevel) = self.toplevels.get_mut(&window) else {
            return;
        };

        toplevel.asks_for_a_bar = asks_for_a_bar;

        let wants_a_bar = toplevel.wears();

        if std::mem::replace(&mut toplevel.wants_a_bar, wants_a_bar) == wants_a_bar {
            return;
        }

        let Some(known) = self.desktop.window_mut(window) else {
            return;
        };
        let taller = |size: Size, by: i32| Size {
            height: size.height.saturating_add(by).max(1),
            ..size
        };

        if toplevel.wanted == Placement::Floating {
            let by = if wants_a_bar { height } else { 0 } - toplevel.bar_told();

            toplevel.asked = Some(taller(toplevel.asked.unwrap_or(known.floating.size), by));
        } else {
            known.floating.size = taller(
                known.floating.size,
                if wants_a_bar { height } else { -height },
            );
        }
    }

    pub(super) fn wears_what_it_should(&mut self, window: WindowId) {
        let Some(toplevel) = self.toplevels.get(&window) else {
            return;
        };
        let asks = toplevel.asks_for_a_bar;

        if toplevel.decoration.is_some() {
            self.is_decorated_by_us(window, asks);
        } else if toplevel.is_of_x11() {
            self.wears_a_bar(window, asks);

            if self.toplevels.get(&window).is_some_and(Toplevel::was_told) {
                self.tell(window);
            }
        }
    }

    fn is_decorated_by_us(&mut self, window: WindowId, wishes: bool) {
        let is_ruled = self
            .toplevels
            .get(&window)
            .is_some_and(|toplevel| toplevel.ruled.title_bar.is_some());
        let mode = if (wishes || is_ruled) && self.frames.bars.is_some() {
            Mode::ServerSide
        } else {
            Mode::ClientSide
        };

        self.wears_a_bar(window, wishes && mode == Mode::ServerSide);

        let Some(toplevel) = self.toplevels.get_mut(&window) else {
            return;
        };
        let was_told = toplevel.was_told();

        if let Some(decoration) = &toplevel.decoration {
            decoration.configure(mode);
        }

        if was_told {
            self.tell(window);
        }

        self.ask_for_icons();
    }
}

impl Dispatch<ZxdgDecorationManagerV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        _: &ZxdgDecorationManagerV1,
        request: zxdg_decoration_manager_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        let zxdg_decoration_manager_v1::Request::GetToplevelDecoration { id, toplevel } = request
        else {
            return;
        };
        let Some(&window) = toplevel.data::<WindowId>() else {
            return;
        };

        let decoration = data.init(id, window);
        let Some(toplevel) = shell.toplevels.get_mut(&window) else {
            return;
        };

        if toplevel.decoration.is_some() {
            decoration.post_error(
                zxdg_toplevel_decoration_v1::Error::AlreadyConstructed,
                "the window has its decoration already",
            );
            return;
        }

        toplevel.decoration = Some(decoration);
        shell.is_decorated_by_us(window, true);
    }
}

impl Dispatch<ZxdgToplevelDecorationV1, WindowId> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        _: &ZxdgToplevelDecorationV1,
        request: zxdg_toplevel_decoration_v1::Request,
        window: &WindowId,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        match request {
            zxdg_toplevel_decoration_v1::Request::SetMode { mode } => {
                shell.is_decorated_by_us(*window, mode == WEnum::Value(Mode::ServerSide));
            }

            zxdg_toplevel_decoration_v1::Request::UnsetMode => {
                shell.is_decorated_by_us(*window, true);
            }

            _ => {}
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &ZxdgToplevelDecorationV1, window: &WindowId) {
        let is_known = shell
            .toplevels
            .get_mut(window)
            .is_some_and(|toplevel| toplevel.decoration.take_if(|known| known == raw).is_some());

        if is_known {
            shell.is_decorated_by_us(*window, false);
        }
    }
}
