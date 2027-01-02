use std::mem;

use vde_config::Corner;
use vde_core::{Edge, Point, Rect, Scale, Size};
use vde_protocol::server::{
    vde_shell_surface_v1::{self, VdeShellSurfaceV1},
    vde_shell_v1::{self, Pasting, VdeShellV1, Way},
    vde_window_actions_v1::{self, VdeWindowActionsV1},
};
use vde_wm::{Placement, WindowId};
use wayland_protocols::ext::session_lock::v1::server::{
    ext_session_lock_surface_v1::{self, ExtSessionLockSurfaceV1},
    ext_session_lock_v1::ExtSessionLockV1,
};
use wayland_protocols_wlr::layer_shell::v1::server::{
    zwlr_layer_shell_v1::ZwlrLayerShellV1,
    zwlr_layer_surface_v1::{self, ZwlrLayerSurfaceV1},
};
use wayland_server::{
    Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource, WEnum,
    backend::{ClientId, ObjectId},
    protocol::{wl_output::WlOutput, wl_surface::WlSurface},
};

use super::{
    Placed, Shell,
    asked_keys::AskedKeys,
    hands::Lying,
    layer::{Layered, Wants},
    moving::{Cast, Goal, Kind, Who},
    offering::Audience,
    panels::Bearing,
    screens::Screen,
    styles::Hinge,
    surface::{Role, Surface, SurfaceId},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layer {
    Ground,
    Below,
    Edge,
    Corner,
    Above,
    Lock,
    Question,
    Keyboard,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Depth {
    BelowTheWindows,
    AboveTheWindows,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Station {
    Wallpaper,
    Panel { edge: Edge, thickness: i32 },
    Notices,
    Level,
    List,
    Overlay,
    Lock,
    Keyboard(Lying),
    Layered(Layered),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hold {
    Free,
    Held,
    Asking,
}

#[derive(Debug)]
pub enum Raw {
    Own(VdeShellSurfaceV1),
    Layered(ZwlrLayerSurfaceV1),
    Locking(ExtSessionLockSurfaceV1, ExtSessionLockV1),
}

#[derive(Debug)]
pub struct ShellPart {
    pub(super) surface: SurfaceId,
    pub(super) screen: String,
    is_bound: bool,
    pub(super) station: Station,
    pub(super) bearing: Bearing,
    next: Option<Layered>,
    pub(super) raw: Raw,
    told: Vec<(u32, Size)>,
    is_accepted: bool,
    pub(super) is_shown: bool,
    card: Option<Rect>,
    wants_keys: bool,
    pub(super) hides_its_keys: bool,
    hold: Hold,
}

impl Station {
    const fn layer(self) -> Layer {
        match self {
            Self::Wallpaper => Layer::Ground,
            Self::Panel { .. } => Layer::Edge,
            Self::Notices | Self::Level => Layer::Corner,
            Self::Overlay | Self::List => Layer::Above,
            Self::Lock => Layer::Lock,
            Self::Keyboard(_) => Layer::Keyboard,
            Self::Layered(layered) => layered.layer,
        }
    }

    const fn stays_at_home(self) -> bool {
        matches!(self, Self::Panel { .. } | Self::Notices | Self::Level)
    }

    const fn keeps_a_place_free(self) -> bool {
        match self {
            Self::Panel { .. } => true,
            Self::Keyboard(lying) => !lying.floats(),
            Self::Layered(layered) => layered.keeps_a_place_free(),
            Self::Wallpaper
            | Self::Notices
            | Self::Level
            | Self::Overlay
            | Self::List
            | Self::Lock => false,
        }
    }
}

impl Raw {
    pub fn id(&self) -> ObjectId {
        match self {
            Self::Own(raw) => raw.id(),
            Self::Layered(raw) => raw.id(),
            Self::Locking(raw, _) => raw.id(),
        }
    }

    fn is_of_the_program_of(&self, other: &Self) -> bool {
        self.id().same_client_as(&other.id())
    }

    fn close(&self) {
        match self {
            Self::Own(raw) => raw.closed(),
            Self::Layered(raw) => raw.closed(),
            Self::Locking(..) => {}
        }
    }

    fn configure(&self, serial: u32, size: Size) {
        let (width, height) = (size.width.unsigned_abs(), size.height.unsigned_abs());

        match self {
            Self::Own(raw) => raw.configure(serial, width, height),
            Self::Layered(raw) => raw.configure(serial, width, height),
            Self::Locking(raw, _) => raw.configure(serial, width, height),
        }
    }

    fn came_too_soon(&self) {
        const WHY: &str = "a part has a picture only after it was told its size";

        match self {
            Self::Own(raw) => raw.post_error(vde_shell_surface_v1::Error::Unconfigured, WHY),

            Self::Layered(raw) => {
                raw.post_error(zwlr_layer_surface_v1::Error::InvalidSurfaceState, WHY);
            }

            Self::Locking(raw, _) => {
                raw.post_error(
                    ext_session_lock_surface_v1::Error::CommitBeforeFirstAck,
                    WHY,
                );
            }
        }
    }

    fn was_never_told(&self) {
        const WHY: &str = "the part was never told that";

        match self {
            Self::Own(raw) => raw.post_error(vde_shell_surface_v1::Error::Serial, WHY),

            Self::Layered(raw) => {
                raw.post_error(zwlr_layer_surface_v1::Error::InvalidSurfaceState, WHY);
            }

            Self::Locking(raw, _) => {
                raw.post_error(ext_session_lock_surface_v1::Error::InvalidSerial, WHY);
            }
        }
    }
}

impl From<VdeShellSurfaceV1> for Raw {
    fn from(raw: VdeShellSurfaceV1) -> Self {
        Self::Own(raw)
    }
}

impl From<ZwlrLayerSurfaceV1> for Raw {
    fn from(raw: ZwlrLayerSurfaceV1) -> Self {
        Self::Layered(raw)
    }
}

impl ShellPart {
    pub(super) const fn card(&self) -> Option<Rect> {
        self.card
    }

    const fn takes_all_keys(&self) -> bool {
        matches!(
            self.station,
            Station::Layered(Layered {
                wants: Wants::AllKeys,
                ..
            })
        )
    }

    fn accept(&mut self, serial: u32) -> bool {
        let Some(at) = self.told.iter().position(|(told, _)| *told == serial) else {
            return false;
        };

        self.told.drain(..at);
        self.is_accepted = true;
        true
    }

    fn leaves_free(&self, free: Rect) -> Rect {
        match self.station {
            Station::Panel { .. } if self.bearing.takes_no_place() => free,

            Station::Panel { edge, thickness } => {
                free.without(edge, thickness.saturating_add(self.bearing.clears))
            }

            Station::Wallpaper
            | Station::Notices
            | Station::Level
            | Station::Overlay
            | Station::List
            | Station::Lock => free,
            Station::Keyboard(lying) => free.without(Edge::Bottom, lying.kept_free),
            Station::Layered(layered) => layered.leaves_free(free),
        }
    }

    fn area(&self, whole: Rect, free: Rect) -> Rect {
        match self.station {
            Station::Wallpaper | Station::Lock => whole,
            Station::Notices | Station::Level | Station::Overlay | Station::List => free,
            Station::Keyboard(lying) if lying.floats() => free,
            Station::Keyboard(lying) => along(free, Edge::Bottom, lying.kept_free),

            Station::Panel { edge, thickness } => {
                let Bearing { floats, shades, .. } = self.bearing;

                along(
                    free,
                    edge,
                    thickness.saturating_add(floats).saturating_add(shades),
                )
            }

            Station::Layered(layered) => layered.area(layered.room(whole, free), None),
        }
    }
}

impl Shell {
    pub fn put_notices_in(&mut self, corner: Corner) {
        self.is_stale |= corner != self.corner;
        self.corner = corner;
    }

    pub(super) fn free_on(&self, screen: &Screen) -> Rect {
        self.parts
            .iter()
            .filter(|part| part.is_shown && part.screen == screen.shown.name)
            .fold(screen.area, |free, part| part.leaves_free(free))
    }

    pub(super) fn free_at_home(&self) -> Rect {
        self.screens
            .first()
            .map_or_else(Rect::default, |screen| self.free_on(screen))
    }

    pub(super) fn free_in_use(&self) -> Rect {
        self.screen_in_use()
            .map_or_else(Rect::default, |screen| self.free_on(screen))
    }

    pub(super) fn are_panels_covered_on(&self, screen: &str) -> bool {
        self.remotes() == 0
            && !self.is_sent_elsewhere()
            && self.is_filled_on(screen)
            && !self.is_something_of_the_edge_used_on(screen)
    }

    fn is_filled_on(&self, screen: &str) -> bool {
        self.desktop
            .lowest_first()
            .rev()
            .filter_map(|window| self.desktop.window(self.desktop.head_of(window.id)))
            .filter(|head| {
                self.screen_below(head.floating)
                    .is_some_and(|on| on.shown.name == screen)
            })
            .map(|head| self.as_it_is_shown(head))
            .find(|head| head.placement == Placement::Fullscreen || !head.stays_on_top)
            .is_some_and(|head| head.placement == Placement::Fullscreen)
    }

    fn is_something_of_the_edge_used_on(&self, screen: &str) -> bool {
        self.parts
            .iter()
            .filter(|part| {
                part.is_shown && part.screen == screen && part.station.layer() == Layer::Edge
            })
            .any(|part| {
                self.gets_the_keys(part)
                    || self.has_a_menu(part)
                    || self.is_pressed(part)
                    || self.seat.lingers_at == Some(part.surface)
            })
    }

    pub(super) fn edge_in_use_below(&self, surface: SurfaceId) -> Option<SurfaceId> {
        let root = self.root_of(surface);

        self.parts
            .iter()
            .find(|part| part.surface == root && part.station.layer() == Layer::Edge)
            .filter(|part| self.has_a_menu(part) || self.seat.lingers_at == Some(root))
            .map(|part| part.surface)
    }

    fn is_pressed(&self, part: &ShellPart) -> bool {
        self.seat.is_pressed()
            && self
                .seat
                .pointed_at
                .is_some_and(|below| self.root_of(below) == part.surface)
    }

    pub(super) fn has_a_menu(&self, part: &ShellPart) -> bool {
        self.popups
            .iter()
            .any(|popup| popup.is_shown && self.root_of(popup.surface) == part.surface)
    }

    pub(super) fn overlay(&self) -> Option<SurfaceId> {
        if self.is_locked() {
            return self.lock_that_is_typed_into();
        }

        let question = self
            .a_question_is_shown()
            .filter(|question| !self.is_turned_away_from(*question));

        question.or_else(|| {
            self.parts
                .iter()
                .rfind(|part| part.is_shown && self.gets_the_keys(part))
                .map(|part| self.one_in_use_beside(part).surface)
        })
    }

    pub(super) fn a_question_is_shown(&self) -> Option<SurfaceId> {
        self.parts
            .iter()
            .rfind(|part| part.is_shown && self.asking.is_a_question(part.surface))
            .map(|part| part.surface)
    }

    fn layer_of(&self, part: &ShellPart) -> Layer {
        if self.asking.is_a_question(part.surface) {
            Layer::Question
        } else {
            part.station.layer()
        }
    }

    fn one_in_use_beside<'a>(&'a self, part: &'a ShellPart) -> &'a ShellPart {
        if !part.takes_all_keys() {
            return part;
        }

        let beside = || {
            self.parts.iter().filter(|other| {
                other.is_shown
                    && other.takes_all_keys()
                    && other.station.layer() == part.station.layer()
                    && other.raw.is_of_the_program_of(&part.raw)
            })
        };
        let in_use = self.screen_in_use().map(|screen| &screen.shown.name);

        beside()
            .find(|other| self.clicked == Some(other.surface))
            .or_else(|| beside().find(|other| Some(&other.screen) == in_use))
            .unwrap_or(part)
    }

    pub(super) fn keys_follow_to_the_part_in_use(&mut self) {
        let is_elsewhere = !self.is_locked()
            && self
                .overlay()
                .is_some_and(|overlay| self.seat.typed_into != Some(overlay));

        if is_elsewhere {
            self.focus();
        }
    }

    fn lock_that_is_typed_into(&self) -> Option<SurfaceId> {
        let locks = || {
            self.parts
                .iter()
                .filter(|part| part.is_shown && part.station == Station::Lock)
        };
        let pointed_at = self.pointer().map(|pointer| pointer.at);

        locks()
            .find(|part| {
                pointed_at.is_some_and(|at| {
                    self.screen_named(&part.screen)
                        .is_some_and(|screen| screen.area.holds(at))
                })
            })
            .or_else(|| locks().next())
            .map(|part| part.surface)
    }

    pub(super) fn is_locked_on(&self, screen: &str, by: &ExtSessionLockV1) -> bool {
        self.parts.iter().any(|part| {
            part.screen == screen && matches!(&part.raw, Raw::Locking(_, lock) if lock == by)
        })
    }

    pub(super) fn is_a_lock(&self, id: SurfaceId) -> bool {
        self.parts
            .iter()
            .any(|part| part.surface == id && part.station == Station::Lock)
    }

    pub(super) fn close_the_locks(&mut self) {
        let locks = self
            .parts
            .extract_if(.., |part| part.station == Station::Lock);

        for lock in locks {
            lock.raw.close();
        }
    }

    fn gets_the_keys(&self, part: &ShellPart) -> bool {
        if self.is_turned_away_from(part.surface) {
            return false;
        }

        match part.station {
            Station::Overlay => !self.hangs_at_a_window_without_the_keys(part.surface),
            Station::Wallpaper
            | Station::Panel { .. }
            | Station::Level
            | Station::List
            | Station::Keyboard(_)
            | Station::Lock => false,
            Station::Notices => part.wants_keys && self.clicked == Some(part.surface),

            Station::Layered(layered) => match layered.wants {
                Wants::NoKeys => false,
                Wants::AllKeys => matches!(layered.layer, Layer::Edge | Layer::Above),
                Wants::KeysOnceClicked => self.clicked == Some(part.surface),
            },
        }
    }

    pub(super) fn is_a_part_without_keys(&self, root: SurfaceId) -> bool {
        self.parts.iter().any(|part| {
            part.surface == root
                && matches!(
                    part.station,
                    Station::Layered(Layered {
                        wants: Wants::NoKeys,
                        ..
                    })
                )
        })
    }

    pub(super) fn click_a_part(&mut self, below: Option<SurfaceId>) {
        if below.is_some_and(|below| self.is_typed_with(below)) {
            return;
        }

        let clicked = below.map(|id| self.root_of(id)).filter(|root| {
            self.parts.iter().any(|part| {
                part.surface == *root
                    && (part.wants_keys
                        || part.takes_all_keys()
                        || matches!(
                            part.station,
                            Station::Layered(Layered {
                                wants: Wants::KeysOnceClicked,
                                ..
                            })
                        ))
            })
        });

        if clicked != self.clicked {
            self.clicked = clicked;
            self.focus();
        }
    }

    fn give_keys_to_notices(&mut self, id: SurfaceId, wanted: bool) {
        let Some(part) = self
            .parts
            .iter_mut()
            .find(|part| part.surface == id && part.station == Station::Notices)
        else {
            return;
        };

        part.wants_keys = wanted;

        if wanted {
            self.clicked = Some(id);
        } else if self.clicked == Some(id) {
            self.clicked = None;
        }

        self.focus();
    }

    pub(super) fn next_of_a_layer(&mut self, id: SurfaceId) -> Option<&mut Layered> {
        self.parts
            .iter_mut()
            .find(|part| part.surface == id)?
            .next
            .as_mut()
    }

    pub(super) fn heed_a_part(&mut self, id: SurfaceId, serial: u32) {
        if let Some(part) = self.parts.iter_mut().find(|part| part.surface == id)
            && !part.accept(serial)
        {
            part.raw.was_never_told();
        }
    }

    pub(super) fn leave_a_part_of(&mut self, id: SurfaceId, raw: &ObjectId) {
        if self.parts.iter().any(|part| part.raw.id() == *raw) {
            self.leave_a_part(id);
        }
    }

    pub(super) fn scale_of_a_part(&self, id: SurfaceId) -> Option<Scale> {
        let part = self.parts.iter().find(|part| part.surface == id)?;

        self.screen_named(&part.screen)
            .map(|screen| screen.shown.scale)
    }

    pub(super) fn place_parts(&self, layer: Layer, placed: &mut Vec<Placed>) {
        let mut cast = Cast::default();

        self.cast_parts(layer, &mut cast);

        if layer == Layer::Edge {
            self.cast_what_the_panels_opened(&mut cast);
        }

        placed.append(&mut cast.placed);
    }

    pub(super) fn cast_parts(&self, layer: Layer, cast: &mut Cast) {
        self.cast_those(layer, |_| true, cast);
    }

    pub(super) fn cast_the_edge(&self, depth: Depth, cast: &mut Cast) {
        self.cast_those(
            Layer::Edge,
            |part| self.are_panels_covered_on(&part.screen) == (depth == Depth::BelowTheWindows),
            cast,
        );
    }

    fn cast_those(&self, layer: Layer, is_meant: impl Fn(&ShellPart) -> bool, cast: &mut Cast) {
        for part in &self.parts {
            let is_cast = part.is_shown
                && !part.bearing.is_away
                && !self.asking.hangs_at_any(part.surface)
                && self.layer_of(part) == layer;

            if !is_cast || !is_meant(part) {
                continue;
            }

            let screen = self.area_of(&part.screen).unwrap_or_default();

            if let Some(origin) = self.origin_of_a_part(part.surface) {
                let area = Rect {
                    origin,
                    size: self.size_of(part.surface).unwrap_or_default(),
                };

                cast.enters(
                    (Who::Of(part.surface), self.kind_of(part, area, screen)),
                    (area, area),
                    screen,
                    |placed| {
                        self.place(part.surface, origin, placed);
                        self.place_the_miniatures(part.surface, origin, placed);
                    },
                );
            }

            if layer != Layer::Edge {
                self.cast_the_popups_of(part, screen, cast);
            }
        }
    }

    pub(super) fn cast_what_hangs_at(&self, window: WindowId, cast: &mut Cast) {
        if self.is_seen_from_above() {
            return;
        }

        for part in self.parts.iter().filter(|part| part.is_shown) {
            let screen = self.area_of(&part.screen).unwrap_or_default();
            let size = self.size_of(part.surface).unwrap_or_default();
            let origin = self
                .origin_of_a_part(part.surface)
                .filter(|_| self.asking.hangs_from(part.surface) == Some(window));

            if let Some(origin) = origin {
                let area = Rect { origin, size };

                cast.enters(
                    (Who::Of(part.surface), self.kind_of(part, area, screen)),
                    (area, area),
                    screen,
                    |placed| self.place(part.surface, origin, placed),
                );
            }
        }
    }

    pub(super) fn is_on_the_screen(&mut self, surface: SurfaceId, screen: &str) {
        let Some(part) = self
            .parts
            .iter_mut()
            .find(|part| part.surface == surface && part.screen != screen)
        else {
            return;
        };

        screen.clone_into(&mut part.screen);
        self.tell_a_part(surface);
        self.tell_likely_scale(surface);
    }

    pub(super) fn cast_what_the_panels_opened(&self, cast: &mut Cast) {
        for part in &self.parts {
            if part.is_shown && !part.bearing.is_away && part.station.layer() == Layer::Edge {
                let screen = self.area_of(&part.screen).unwrap_or_default();

                self.cast_the_popups_of(part, screen, cast);
            }
        }
    }

    fn cast_the_popups_of(&self, part: &ShellPart, screen: Rect, cast: &mut Cast) {
        for popup in self.popups.iter().filter(|popup| popup.is_shown) {
            if self.root_of(popup.surface) == part.surface {
                self.cast_a_popup(popup, screen, cast);
            }
        }
    }

    fn kind_of(&self, part: &ShellPart, area: Rect, screen: Rect) -> Kind {
        match (part.station, part.station.layer()) {
            (Station::Panel { edge, .. }, _) => Kind::At(edge),
            (Station::Notices, _) => Kind::in_the(self.corner),
            (Station::Keyboard(lying), _) if !lying.floats() => Kind::At(Edge::Bottom),
            (Station::Level | Station::Keyboard(_), _) => Kind::Level,
            (_, Layer::Lock) => Kind::Lock,
            (_, Layer::Ground | Layer::Below) => Kind::Ground,
            (Station::Layered(_), _) if area == screen => Kind::Cover,
            (Station::Overlay, _) if part.card.is_none() => Kind::Question,

            _ => {
                let card = part.card.map(|card| moved_by(card, area.origin));
                let grows_from = card.map(|card| self.where_it_grows_from(card, screen));

                Kind::Menu {
                    grows_from,
                    shows_windows: false,
                    card,
                    hinge: card.zip(grows_from).and_then(|(card, from)| {
                        self.hinge_at(card, Rect::new(from.x, from.y, 0, 0), screen)
                    }),
                }
            }
        }
    }

    pub(super) fn is_a_panel(&self, surface: SurfaceId) -> bool {
        self.parts
            .iter()
            .any(|part| part.surface == surface && matches!(part.station, Station::Panel { .. }))
    }

    pub(super) fn hinge_at(&self, card: Rect, beside: Rect, screen: Rect) -> Option<Hinge> {
        const NEAR: i32 = 24;
        const SIDE: i32 = 40;

        let (edge, panel) = self
            .parts
            .iter()
            .filter(|part| !part.bearing.is_away && self.area_of(&part.screen) == Some(screen))
            .find_map(|part| self.bar_of_a_panel(part, screen))?;

        let (line, away) = match edge {
            Edge::Left => (panel.right(), card.origin.x - panel.right()),
            Edge::Right => (panel.origin.x, panel.origin.x - card.right()),
            Edge::Top => (panel.bottom(), card.origin.y - panel.bottom()),
            Edge::Bottom => (panel.origin.y, panel.origin.y - card.bottom()),
        };

        let button = if beside.is_empty() {
            let Point { x, y } = beside.origin;

            match edge {
                Edge::Left | Edge::Right => {
                    Rect::new(panel.origin.x, y - SIDE / 2, panel.size.width, SIDE)
                }

                Edge::Top | Edge::Bottom => {
                    Rect::new(x - SIDE / 2, panel.origin.y, SIDE, panel.size.height)
                }
            }
        } else {
            beside
        };

        (away.abs() <= NEAR).then_some(Hinge { edge, line, button })
    }

    fn bar_of_a_panel(&self, part: &ShellPart, screen: Rect) -> Option<(Edge, Rect)> {
        let Station::Panel { edge, thickness } = part.station else {
            return None;
        };
        let size = self.size_of(part.surface)?;

        let bar = match edge {
            Edge::Left | Edge::Right => Size {
                width: thickness,
                ..size
            },
            Edge::Top | Edge::Bottom => Size {
                height: thickness,
                ..size
            },
        };

        Some((
            edge,
            Rect {
                origin: along_the(edge, bar, screen),
                size: bar,
            },
        ))
    }

    pub(super) fn goal_of(&self, window: WindowId) -> Option<Goal> {
        let listed = self.desktop.head_of(window);
        let screens: Vec<&Screen> = [window, listed]
            .into_iter()
            .filter_map(|known| self.screen_below(self.desktop.window(known)?.floating))
            .collect();
        let has_a_panel_beside_it = screens
            .first()
            .is_some_and(|screen| self.panels_on(screen).next().is_some());

        screens
            .into_iter()
            .chain(self.screens.iter().filter(|_| !has_a_panel_beside_it))
            .find_map(|screen| self.goal_on(screen, listed))
    }

    fn panels_on(&self, screen: &Screen) -> impl Iterator<Item = (&ShellPart, Edge)> {
        self.parts
            .iter()
            .filter(|part| part.is_shown && part.screen == screen.shown.name)
            .filter_map(|part| match part.station {
                Station::Panel { edge, .. } => Some((part, edge)),
                _ => None,
            })
    }

    fn goal_on(&self, screen: &Screen, listed: WindowId) -> Option<Goal> {
        let on_ours = || {
            let told = [screen.shown.name.clone(), String::new()];
            let button = told
                .into_iter()
                .find_map(|told| self.buttons.get(&(listed, told)))?;

            self.panels_on(screen).find_map(|(panel, edge)| {
                Some(Goal {
                    button: self.button_on(panel.surface, *button, screen.area)?,
                    edge: Some(edge),
                })
            })
        };
        let on_another = || {
            self.buttons_elsewhere
                .iter()
                .filter(|((window, _), _)| *window == listed)
                .filter_map(|((_, panel), button)| {
                    Some((panel.0, self.button_on(*panel, *button, screen.area)?))
                })
                .max_by_key(|(panel, _)| *panel)
                .map(|(_, button)| Goal { button, edge: None })
        };

        on_ours().or_else(on_another)
    }

    fn button_on(&self, panel: SurfaceId, button: Rect, screen: Rect) -> Option<Rect> {
        let whole = Rect {
            size: self.size_of(panel)?,
            ..Rect::default()
        };
        let placed = moved_by(button, self.origin_of(panel)?);

        (whole.meets(&button) && screen.meets(&placed)).then_some(placed)
    }

    pub(super) fn has_its_button_at(&mut self, window: WindowId, screen: String, at: Rect) {
        self.buttons.retain(|(known, told), _| {
            let is_told_anew =
                *known == window && (*told == screen || told.is_empty() != screen.is_empty());

            self.toplevels.contains_key(known) && !is_told_anew
        });

        if !at.is_empty() && self.toplevels.contains_key(&window) {
            self.buttons.insert((window, screen), at);
        }
    }

    pub(super) fn has_its_button_elsewhere(
        &mut self,
        window: WindowId,
        panel: SurfaceId,
        at: Rect,
    ) {
        self.buttons_elsewhere.retain(|(known, panel), _| {
            self.toplevels.contains_key(known) && self.surfaces.contains_key(panel)
        });

        if at.is_empty() {
            self.buttons_elsewhere.remove(&(window, panel));
        } else if self.toplevels.contains_key(&window) {
            self.buttons_elsewhere.insert((window, panel), at);
        }
    }

    pub(super) fn lies_above_the_windows(&self, surface: SurfaceId) -> bool {
        let root = self.root_of(surface);

        self.parts.iter().any(|part| {
            part.surface == root && !matches!(part.station.layer(), Layer::Ground | Layer::Below)
        })
    }

    pub(super) fn lies_on_the_ground(&self, surface: SurfaceId) -> bool {
        let root = self.root_of(surface);

        self.parts.iter().any(|part| {
            part.surface == root && matches!(part.station.layer(), Layer::Ground | Layer::Below)
        })
    }

    pub(super) fn is_our_wallpaper(&self, surface: SurfaceId) -> bool {
        self.parts
            .iter()
            .any(|part| part.surface == surface && part.station == Station::Wallpaper)
    }

    pub(super) fn panel_for(&self, screen: &str) -> Option<(Point, String)> {
        let panels = || {
            self.parts
                .iter()
                .filter(|part| part.is_shown && matches!(part.station, Station::Panel { .. }))
        };
        let part = panels()
            .find(|part| part.screen == screen)
            .or_else(|| panels().next())?;

        Some((self.origin_of_a_part(part.surface)?, part.screen.clone()))
    }

    pub(super) fn origin_of_a_part(&self, id: SurfaceId) -> Option<Point> {
        let part = self
            .parts
            .iter()
            .find(|part| part.surface == id && part.is_shown)?;
        let (area, size) = (self.area_of_a_part(part)?, self.size_of(id)?);

        Some(match part.station {
            Station::Overlay => self.where_a_prompt_lies(id, size, area),
            Station::List => centred(size, area),
            Station::Notices => in_the_corner(self.corner, size, area),
            Station::Level => in_the_lower_third(size, area),
            Station::Keyboard(lying) => self.where_a_keyboard_lies(part, lying, size, area),
            Station::Wallpaper | Station::Lock => area.origin,
            Station::Panel { edge, .. } => along_the(edge, size, area),

            Station::Layered(layered) => {
                let screen = self.screen_named(&part.screen)?.area;
                let room = layered.room(screen, self.free_for(part)?);

                if self.asking.waits(id) {
                    self.where_a_prompt_lies(id, size, room)
                } else {
                    layered.area(room, Some(size)).origin
                }
            }
        })
    }

    pub(super) fn settle_part(&mut self, id: SurfaceId) {
        let has_a_picture = self.size_of(id).is_some();
        let Some(part) = self.parts.iter_mut().find(|part| part.surface == id) else {
            return;
        };

        if has_a_picture && !part.is_accepted {
            part.raw.came_too_soon();
            return;
        }

        if let Raw::Locking(raw, _) = &part.raw {
            let size = self.surfaces.get(&id).and_then(Surface::size);
            let is_as_told = part
                .told
                .first()
                .is_some_and(|(_, told)| size == Some(*told));

            if !has_a_picture {
                raw.post_error(
                    ext_session_lock_surface_v1::Error::NullBuffer,
                    "a lock always has a picture",
                );
                return;
            }

            if !is_as_told {
                raw.post_error(
                    ext_session_lock_surface_v1::Error::DimensionsMismatch,
                    "a lock is as large as its screen",
                );
                return;
            }
        }

        let mut has_moved = false;

        if let (Some(next), Raw::Layered(raw)) = (part.next, &part.raw) {
            if let Some((fault, why)) = next.fault() {
                raw.post_error(fault, why);
                return;
            }

            let station = if self.asking.waits(id) && next.is_a_prompt_over_all() {
                Station::Overlay
            } else {
                Station::Layered(next)
            };

            has_moved = part.station != station;
            part.station = station;
        }

        let was_shown = std::mem::replace(&mut part.is_shown, has_a_picture);

        if !was_shown && has_a_picture && matches!(part.station, Station::Panel { .. }) {
            part.bearing.comes_back = self.moving.is_on() && !part.bearing.takes_no_place();
        }

        let has_appeared = !was_shown && has_a_picture;
        let has_come =
            has_appeared && part.station == Station::Overlay && matches!(part.raw, Raw::Own(_));

        if was_shown && !has_a_picture {
            part.told.clear();
            part.is_accepted = false;
        } else if part.told.is_empty() {
            self.tell_a_part(id);
        }

        if was_shown != has_a_picture || has_moved {
            self.settle_the_parts();
            self.tell_windows();
            self.focus();
        }

        if has_appeared {
            self.a_question_appears(id);
        }

        if has_come && !self.asking.is_a_question(id) {
            self.has_come(id);
        }
    }

    pub(super) fn take_back_the_layers(&mut self) {
        let refused: Vec<SurfaceId> = self
            .parts
            .iter()
            .filter(|part| {
                part.hold == Hold::Free
                    && matches!(&part.raw, Raw::Layered(raw) if !self.still_lets::<ZwlrLayerShellV1>(raw))
            })
            .map(|part| part.surface)
            .collect();

        for id in refused {
            if let Some(part) = self.parts.iter().find(|part| part.surface == id) {
                part.raw.close();
            }

            self.leave_a_part(id);
        }
    }

    pub(super) fn settle_the_parts(&mut self) {
        let screens = &self.screens;

        if let Some(home) = screens.first() {
            for part in &mut self.parts {
                let is_lost = || {
                    !screens
                        .iter()
                        .any(|screen| screen.shown.name == part.screen)
                };

                if !part.is_bound && (part.station.stays_at_home() || is_lost()) {
                    part.screen.clone_from(&home.shown.name);
                }
            }
        }

        let gone = self.parts.extract_if(.., |part| {
            !screens
                .iter()
                .any(|screen| screen.shown.name == part.screen)
        });

        for part in gone {
            part.raw.close();
        }

        let known: Vec<SurfaceId> = self
            .parts
            .iter()
            .filter(|part| !part.told.is_empty())
            .map(|part| part.surface)
            .collect();

        for part in known {
            self.tell_a_part(part);
        }

        self.is_stale = true;
    }

    pub(super) fn holds_a_part(&mut self, id: SurfaceId) {
        if let Some(part) = self.parts.iter_mut().find(|part| part.surface == id) {
            part.hold = Hold::Held;
        }
    }

    pub(super) fn lets_a_part_go(&mut self, id: SurfaceId) {
        let Some(part) = self.parts.iter_mut().find(|part| part.surface == id) else {
            return;
        };

        if mem::replace(&mut part.hold, Hold::Free) == Hold::Asking {
            self.tell_a_part(id);
        }
    }

    pub(super) fn leave_a_part(&mut self, id: SurfaceId) {
        let Some(at) = self.parts.iter().position(|part| part.surface == id) else {
            return;
        };

        self.dismiss_those_of(id);
        self.forget_the_keyboard_on(id);

        if let Some(window) = self.asking.hangs_no_more(id) {
            self.is_answered_about(window);
        }

        let left = self.parts.remove(at);

        if left.station == Station::Overlay {
            self.forget_what_was_typed_ahead();
        }

        if left.is_shown {
            self.settle_the_parts();
            self.tell_windows();
            self.focus();
        }
    }

    pub(super) fn what_is_open_of_parts(&self) -> Option<SurfaceId> {
        let overlay = self
            .parts
            .iter()
            .rfind(|part| part.station == Station::Overlay && !self.asking.waits(part.surface))
            .map(|part| part.surface);

        overlay.or_else(|| {
            self.menu()
                .map(|menu| menu.surface)
                .filter(|menu| self.is_of_a_part(*menu))
        })
    }

    pub(super) fn close_the_overlay(&mut self) -> bool {
        let Some(at) = self.parts.iter().rposition(|part| {
            part.station == Station::Overlay
                && (self.is_locked() || !self.asking.waits(part.surface))
        }) else {
            return false;
        };

        self.close_the_part(self.parts[at].surface);
        self.forget_what_was_typed_ahead();
        true
    }

    pub(super) fn close_an_overlay_pressed_through(&mut self, below: Option<SurfaceId>) {
        let is_something_behind = below.is_some_and(|below| {
            let root = self.root_of(below);

            self.window_of(below).is_some()
                || self
                    .parts
                    .iter()
                    .any(|part| part.surface == root && part.station == Station::Wallpaper)
        });
        let is_one_seen = self.parts.iter().any(|part| {
            part.station == Station::Overlay && part.is_shown && !self.asking.waits(part.surface)
        });

        if is_something_behind && is_one_seen {
            self.close_the_overlay();
        }
    }

    pub(super) fn close_the_part(&mut self, surface: SurfaceId) {
        self.dismiss_those_of(surface);

        for closed in self.parts.extract_if(.., |part| part.surface == surface) {
            closed.raw.close();
        }

        self.is_stale = true;
        self.focus();
    }

    pub(super) fn screen_named(&self, name: &str) -> Option<&Screen> {
        self.screens.iter().find(|screen| screen.shown.name == name)
    }

    pub(super) fn area_of_a_part(&self, wanted: &ShellPart) -> Option<Rect> {
        let screen = self.screen_named(&wanted.screen)?;

        Some(wanted.area(screen.area, self.free_for(wanted)?))
    }

    pub(super) fn free_for(&self, wanted: &ShellPart) -> Option<Rect> {
        let screen = self.screen_named(&wanted.screen)?;
        let comes_in_turn = wanted.station.keeps_a_place_free();

        Some(
            self.parts
                .iter()
                .take_while(|part| !comes_in_turn || part.surface != wanted.surface)
                .filter(|part| part.is_shown && part.screen == wanted.screen)
                .fold(screen.area, |free, part| match part.station {
                    Station::Panel { edge, .. }
                        if matches!(wanted.station, Station::Notices | Station::Level) =>
                    {
                        part.leaves_free(free).without(edge, part.bearing.floats)
                    }

                    _ => part.leaves_free(free),
                }),
        )
    }

    pub(super) fn tell_a_part(&mut self, id: SurfaceId) {
        let serial = self.next_serial();
        let Some(at) = self.parts.iter().position(|part| part.surface == id) else {
            return;
        };
        let Some(area) = self.area_of_a_part(&self.parts[at]) else {
            return;
        };
        let part = &mut self.parts[at];

        if part.hold != Hold::Free {
            part.hold = Hold::Asking;
            return;
        }

        if part.told.last().is_some_and(|(_, told)| *told == area.size) {
            return;
        }

        part.raw.configure(serial, area.size);
        part.told.push((serial, area.size));
        self.tell_likely_scale(id);
    }

    pub(super) fn take_a_part(
        &mut self,
        raw: Raw,
        surface: &WlSurface,
        on: Option<String>,
        station: Station,
    ) -> bool {
        let Some(&id) = surface.data::<SurfaceId>() else {
            return true;
        };
        let Some(known) = self.surfaces.get_mut(&id) else {
            return true;
        };

        let is_free = matches!(known.role, None | Some(Role::ShellPart))
            && known.shell.is_none()
            && !self.parts.iter().any(|part| part.surface == id);

        if !is_free {
            return false;
        }

        known.role = Some(Role::ShellPart);

        let is_bound = on.is_some();
        let usual = || {
            if station.stays_at_home() {
                self.screens.first()
            } else {
                self.screen_in_use()
            }
        };
        let screen = on.as_deref().map_or_else(usual, |on| self.screen_named(on));
        let Some(screen) = screen.map(|screen| screen.shown.name.clone()) else {
            raw.close();
            return true;
        };

        self.parts.push(ShellPart {
            surface: id,
            screen,
            is_bound,
            station,
            bearing: Bearing::default(),
            next: match station {
                Station::Layered(layered) => Some(layered),
                _ => None,
            },
            raw,
            told: Vec::new(),
            hold: Hold::Free,
            is_accepted: false,
            is_shown: false,
            card: None,
            wants_keys: false,
            hides_its_keys: false,
        });
        true
    }
}

pub(super) fn along(free: Rect, edge: Edge, thickness: i32) -> Rect {
    let left = free.without(edge, thickness);
    let origin = Point {
        x: if edge == Edge::Right {
            left.right()
        } else {
            free.origin.x
        },
        y: if edge == Edge::Bottom {
            left.bottom()
        } else {
            free.origin.y
        },
    };
    let size = match edge {
        Edge::Top | Edge::Bottom => Size {
            height: free.size.height - left.size.height,
            ..free.size
        },
        Edge::Left | Edge::Right => Size {
            width: free.size.width - left.size.width,
            ..free.size
        },
    };

    Rect { origin, size }
}

fn in_the_corner(corner: Corner, size: Size, area: Rect) -> Point {
    let middle = centred(size, area);
    let (right, bottom) = (area.right() - size.width, area.bottom() - size.height);

    Point {
        x: match corner {
            Corner::TopLeft | Corner::BottomLeft => area.origin.x,
            Corner::Top | Corner::Bottom => middle.x,
            Corner::TopRight | Corner::BottomRight => right,
        },
        y: match corner {
            Corner::TopLeft | Corner::Top | Corner::TopRight => area.origin.y,
            Corner::BottomLeft | Corner::Bottom | Corner::BottomRight => bottom.max(area.origin.y),
        },
    }
}

fn in_the_lower_third(size: Size, area: Rect) -> Point {
    let line = area.origin.y + area.size.height * 2 / 3;

    Point {
        y: (line - size.height / 2).clamp(
            area.origin.y,
            (area.bottom() - size.height).max(area.origin.y),
        ),
        ..centred(size, area)
    }
}

const fn along_the(edge: Edge, size: Size, area: Rect) -> Point {
    match edge {
        Edge::Top | Edge::Left => area.origin,
        Edge::Right => Point {
            x: area.right() - size.width,
            ..area.origin
        },
        Edge::Bottom => Point {
            y: area.bottom() - size.height,
            ..area.origin
        },
    }
}

pub(super) fn moved_by(area: Rect, by: Point) -> Rect {
    Rect {
        origin: Point {
            x: area.origin.x.saturating_add(by.x),
            y: area.origin.y.saturating_add(by.y),
        },
        ..area
    }
}

pub(super) const fn centred(size: Size, within: Rect) -> Point {
    Point {
        x: within.origin.x + (within.size.width - size.width) / 2,
        y: within.origin.y + (within.size.height - size.height) / 2,
    }
}

const fn edge_of(edge: vde_shell_v1::Edge) -> Option<Edge> {
    match edge {
        vde_shell_v1::Edge::Top => Some(Edge::Top),
        vde_shell_v1::Edge::Bottom => Some(Edge::Bottom),
        vde_shell_v1::Edge::Left => Some(Edge::Left),
        vde_shell_v1::Edge::Right => Some(Edge::Right),
        _ => None,
    }
}

impl GlobalDispatch<VdeWindowActionsV1, Audience> for Shell {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        new: New<VdeWindowActionsV1>,
        _: &Audience,
        data: &mut DataInit<'_, Self>,
    ) {
        data.init(new, ());
    }

    fn can_view(client: Client, audience: &Audience) -> bool {
        audience.holds(&client)
    }
}

impl Dispatch<VdeWindowActionsV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        client: &Client,
        _: &VdeWindowActionsV1,
        request: vde_window_actions_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let own_window = |surface: &WlSurface| {
            let is_own = surface.client().is_some_and(|owner| owner == *client);
            let surface = is_own
                .then(|| surface.data::<SurfaceId>().copied())
                .flatten()?;

            shell.window_of(surface)
        };

        match request {
            vde_window_actions_v1::Request::SendBehind { surface } => {
                if let Some(window) = own_window(&surface) {
                    shell.send_behind(window);
                }
            }

            vde_window_actions_v1::Request::ToggleOnTop { surface } => {
                if let Some(window) = own_window(&surface) {
                    shell.toggle_on_top(window);
                }
            }

            _ => {}
        }
    }
}

impl GlobalDispatch<VdeShellV1, Audience> for Shell {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        new: New<VdeShellV1>,
        _: &Audience,
        data: &mut DataInit<'_, Self>,
    ) {
        data.init(new, ());
    }

    fn can_view(client: Client, audience: &Audience) -> bool {
        audience.holds(&client)
    }
}

impl Dispatch<VdeShellV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        raw: &VdeShellV1,
        request: vde_shell_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        let mut take =
            |made: VdeShellSurfaceV1, surface: &WlSurface, output: Option<&WlOutput>, station| {
                let on = output.map(|output| output.data::<String>().cloned().unwrap_or_default());

                if !shell.take_a_part(made.into(), surface, on, station) {
                    raw.post_error(
                        vde_shell_v1::Error::Role,
                        "the surface is something else already",
                    );
                }
            };

        match request {
            vde_shell_v1::Request::GetPanel {
                id,
                surface,
                output,
                edge,
                thickness,
            } => {
                let made = data.init(id, surface.data::<SurfaceId>().copied());
                let known = match edge {
                    WEnum::Value(edge) => edge_of(edge),
                    WEnum::Unknown(_) => None,
                };
                let Some(edge) = known else {
                    raw.post_error(vde_shell_v1::Error::Edge, "there is no such edge");
                    return;
                };
                let thickness = i32::try_from(thickness).unwrap_or(i32::MAX);

                take(
                    made,
                    &surface,
                    output.as_ref(),
                    Station::Panel { edge, thickness },
                );
            }

            vde_shell_v1::Request::GetWallpaper {
                id,
                surface,
                output,
            } => {
                let made = data.init(id, surface.data::<SurfaceId>().copied());

                take(made, &surface, Some(&output), Station::Wallpaper);
            }

            vde_shell_v1::Request::GetOverlay {
                id,
                surface,
                output,
            } => {
                let made = data.init(id, surface.data::<SurfaceId>().copied());

                take(made, &surface, output.as_ref(), Station::Overlay);
            }

            vde_shell_v1::Request::GetLock {
                id,
                surface,
                output,
            } => {
                let made = data.init(id, surface.data::<SurfaceId>().copied());

                take(made, &surface, Some(&output), Station::Lock);
            }

            vde_shell_v1::Request::GetLocker { id } => {
                let locker = data.init(id, ());

                shell.let_lock(locker);
            }

            vde_shell_v1::Request::GetUnableLocker { id } => {
                let locker = data.init(id, ());

                shell.let_say_why_not(locker);
            }

            vde_shell_v1::Request::Lock => shell.ask_to_lock(),
            vde_shell_v1::Request::LockForAnother => shell.ask_to_lock_for_another(),

            vde_shell_v1::Request::GetNotices {
                id,
                surface,
                output,
            } => {
                let made = data.init(id, surface.data::<SurfaceId>().copied());

                take(made, &surface, output.as_ref(), Station::Notices);
            }

            vde_shell_v1::Request::GetLevel {
                id,
                surface,
                output,
            } => {
                let made = data.init(id, surface.data::<SurfaceId>().copied());

                take(made, &surface, output.as_ref(), Station::Level);
            }

            vde_shell_v1::Request::GetList {
                id,
                surface,
                output,
            } => {
                let made = data.init(id, surface.data::<SurfaceId>().copied());

                take(made, &surface, output.as_ref(), Station::List);
            }

            vde_shell_v1::Request::GetMiniatures { id, surface } => {
                let Some(&surface) = surface.data::<SurfaceId>() else {
                    return;
                };
                let made = data.init(id, surface);

                if !shell.draw_windows_small_on(made, surface) {
                    raw.post_error(
                        vde_shell_v1::Error::Miniatures,
                        "windows are drawn small on the surface already",
                    );
                }
            }

            vde_shell_v1::Request::GetSwitching { id } => {
                data.init(id, ());
            }

            vde_shell_v1::Request::GetIcons { id } => {
                shell.let_find_icons(data.init(id, ()));
            }

            vde_shell_v1::Request::GetLauncher { id, way } => {
                let made = data.init(id, ());

                shell.let_launch(made, way.into_result().unwrap_or(Way::Search));
            }

            vde_shell_v1::Request::OpenLauncher { way } => {
                shell.open_a_launcher(way.into_result().unwrap_or(Way::Search));
            }

            vde_shell_v1::Request::GetKnobs { id } => {
                shell.knobs = Some(data.init(id, ()));
            }

            vde_shell_v1::Request::GetAskedKeys { id } => {
                shell.asked_keys = Some(AskedKeys::told_to(data.init(id, ())));
            }

            vde_shell_v1::Request::GetRemote { id, devices } => {
                shell.lets_a_remote_in(data.init(id, ()), devices);
            }

            vde_shell_v1::Request::EndRemotes => shell.end_the_remotes(),

            vde_shell_v1::Request::GetElsewhere { id, devices } => {
                shell.lets_the_input_go(data.init(id, ()), devices);
            }

            vde_shell_v1::Request::GetReader { id } => {
                shell.reader.is_heard_by(data.init(id, ()));
            }

            vde_shell_v1::Request::GetFocus { id } => {
                shell.focus.is_heard_by(data.init(id, ()));
            }

            vde_shell_v1::Request::GetCaptures { id } => {
                let made = data.init(id, ());

                shell.is_answered_for_by(made);
            }

            vde_shell_v1::Request::GetCopies { id } => {
                shell.clipboard.hears_where_from(data.init(id, ()));
            }

            vde_shell_v1::Request::Leave => shell.is_left = true,

            vde_shell_v1::Request::GetWindows { id } => {
                let made = data.init(id, ());

                shell.let_watch(made);
            }

            vde_shell_v1::Request::GetWindowsSeen { id } => {
                let made = data.init(id, ());

                shell.tell_what_is_seen(&made);
            }

            vde_shell_v1::Request::GetStuckKeys { id } => {
                let made = data.init(id, ());

                shell.let_hear_what_sticks(made);
            }

            vde_shell_v1::Request::GetUnanswering { id } => {
                let made = data.init(id, ());

                shell.asks_about_those_that_hang(made);
            }

            vde_shell_v1::Request::GetFilms { id } => {
                let made = data.init(id, ());

                shell.let_watch_the_films(made);
            }

            vde_shell_v1::Request::GetMacroPads { id } => {
                let made = data.init(id, ());

                shell.lets_macro_pads_in(made);
            }

            vde_shell_v1::Request::GetGraphicsMemory { id } => {
                let made = data.init(id, ());

                shell.let_hear_of_graphics_memory(made);
            }

            vde_shell_v1::Request::GetPress { id } => {
                shell.press.is_heard_by(data.init(id, ()));
            }

            vde_shell_v1::Request::OnBattery { on_battery } => {
                shell.on_battery(on_battery != 0);
            }

            vde_shell_v1::Request::StopFilms => shell.stop_the_films(),
            vde_shell_v1::Request::UseLayout { layout } => shell.use_the_layout(layout),
            vde_shell_v1::Request::ShowDesktop => shell.show_the_desk_or_the_windows(),
            vde_shell_v1::Request::ShowAllWindows => shell.show_all_windows_or_not(),

            vde_shell_v1::Request::Paste { how } => {
                shell.pastes_once_it_is_typed_into(how.into_result().unwrap_or(Pasting::Usual));
            }

            vde_shell_v1::Request::Insert { text, how } => {
                shell.inserts_once_it_is_typed_into(
                    text.into(),
                    how.into_result().unwrap_or(Pasting::Usual),
                );
            }

            vde_shell_v1::Request::KeepAwake { id, program } => {
                shell.keep_awake(data.init(id, ()), program);
            }

            vde_shell_v1::Request::Rest => shell.rest_the_screens(),
            vde_shell_v1::Request::Wake => shell.wake_the_screens(),
            vde_shell_v1::Request::Flash { program } => shell.flash_program(&program),

            _ => {}
        }
    }
}

impl Dispatch<VdeShellSurfaceV1, Option<SurfaceId>> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        _: &VdeShellSurfaceV1,
        request: vde_shell_surface_v1::Request,
        id: &Option<SurfaceId>,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let Some(id) = *id else {
            return;
        };

        match request {
            vde_shell_surface_v1::Request::AckConfigure { serial } => {
                shell.heed_a_part(id, serial);
            }

            vde_shell_surface_v1::Request::GetPopup { popup } => {
                shell.give_to_a_part(&popup, id);
            }

            vde_shell_surface_v1::Request::TakeKeys { wanted } => {
                shell.give_keys_to_notices(id, wanted != 0);
            }

            vde_shell_surface_v1::Request::HidesItsKeys => {
                if let Some(part) = shell.parts.iter_mut().find(|part| part.surface == id) {
                    part.hides_its_keys = true;
                }

                shell.heed_the_gates_of_remotes();
                shell.heed_the_gates_of_macros();
            }

            vde_shell_surface_v1::Request::Card {
                x,
                y,
                width,
                height,
            } => {
                if let Some(part) = shell.parts.iter_mut().find(|part| part.surface == id) {
                    part.card = Some(Rect::new(x, y, width.max(0), height.max(0)));
                }
            }

            vde_shell_surface_v1::Request::Thicken { thickness } => {
                shell.is_as_thick_as(id, i32::try_from(thickness).unwrap_or(i32::MAX));
            }

            vde_shell_surface_v1::Request::Float { by, shade } => {
                let length = |told: u32| i32::try_from(told).unwrap_or(i32::MAX);

                shell.bears_itself(id, |bearing| {
                    bearing.floats = length(by);
                    bearing.shades = length(shade);
                });
            }

            vde_shell_surface_v1::Request::Clear { by } => {
                shell.bears_itself(id, |bearing| {
                    bearing.clears = i32::try_from(by).unwrap_or(i32::MAX);
                });
            }

            vde_shell_surface_v1::Request::Hide {
                when: WEnum::Value(when),
            } => {
                shell.bears_itself(id, |bearing| bearing.hides = when.into());
            }

            vde_shell_surface_v1::Request::Stay { wanted } => {
                shell.bears_itself(id, |bearing| bearing.stays = wanted != 0);
            }

            _ => {}
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &VdeShellSurfaceV1, id: &Option<SurfaceId>) {
        if let Some(id) = *id {
            shell.leave_a_part_of(id, &raw.id());
        }
    }
}
