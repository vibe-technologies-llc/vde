use std::{
    collections::{HashMap, HashSet},
    os::unix::net::UnixStream,
    sync::Arc,
    time::Duration,
};

use vde_core::{Point, Rect, Scale, Size};
use vde_protocol::x11::server::{
    vde_x11_v1::{self, VdeX11V1},
    vde_x11_window_v1::{self, Edge, Manner, State, VdeX11WindowV1},
};
use vde_wm::{Placement, WindowId};
use wayland_protocols::xwayland::shell::v1::server::{
    xwayland_shell_v1::{self, XwaylandShellV1},
    xwayland_surface_v1::{self, XwaylandSurfaceV1},
};
use wayland_server::{
    Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource, WEnum,
    backend::{ClientId, DisconnectReason},
};

use super::{
    Shell,
    answering::Whose,
    density::Density,
    icons::WindowIcon,
    moving::{Cast, Kind, Who},
    offering::Audience,
    overview::clipped,
    sandbox::{Guest, Visitor},
    seat::Edges,
    surface::{Role, Surface, SurfaceId},
    window::{Toplevel, Voice},
    x11_drags::X11Drags,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Margins {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Described {
    title: String,
    app_id: String,
    icon: Option<WindowIcon>,
    least: Size,
    most: Size,
    parent: Option<WindowId>,
    manners: Manner,
    margins: Margins,
    lies: Rect,
}

#[derive(Debug)]
struct Known {
    raw: VdeX11WindowV1,
    is_loose: bool,
    serial: Option<u64>,
    surface: Option<SurfaceId>,
    now: Described,
    next: Described,
    wanted: Placement,
    kept_within: Option<Rect>,
    told_at: Option<Point>,
    told_states: State,
    process: Option<i32>,
}

#[derive(Debug, Default)]
pub struct X11 {
    managers: Vec<VdeX11V1>,
    server: Option<Client>,
    pub density: Density,
    pub drags: X11Drags,
    is_stretched: bool,
    free: Rect,
    drawn: HashMap<u64, SurfaceId>,
    windows: Vec<(WindowId, Known)>,
    pub placed_by_their_programs: HashSet<WindowId>,
    pub pressed_on_a_panel: Option<(Duration, Point)>,
}

impl Margins {
    pub fn within(self, whole: Rect) -> Rect {
        Rect::new(
            whole.origin.x + self.left,
            whole.origin.y + self.top,
            (whole.size.width - self.left - self.right).max(1),
            (whole.size.height - self.top - self.bottom).max(1),
        )
    }

    const fn around(self, size: Size) -> Size {
        Size {
            width: size.width + self.left + self.right,
            height: size.height + self.top + self.bottom,
        }
    }

    const fn is_none(self) -> bool {
        self.left == 0 && self.top == 0 && self.right == 0 && self.bottom == 0
    }
}

impl Described {
    fn lies_on_the_desk(&self, density: Density) -> Rect {
        Rect {
            origin: density.nearest_point(self.lies.origin),
            size: density.covering_size(self.lies.size),
        }
    }

    fn on_the_desk(&self, density: Density) -> Self {
        Self {
            least: density.covering_size(self.least),
            most: density.fitting_size(self.most),
            margins: Margins {
                left: density.nearest(self.margins.left),
                top: density.nearest(self.margins.top),
                right: density.nearest(self.margins.right),
                bottom: density.nearest(self.margins.bottom),
            },
            lies: self.lies_on_the_desk(density),
            ..self.clone()
        }
    }

    fn nothing_yet() -> Self {
        Self {
            title: String::new(),
            app_id: String::new(),
            icon: None,
            least: Size::default(),
            most: Size::default(),
            parent: None,
            manners: Manner::empty(),
            margins: Margins::default(),
            lies: Rect::default(),
        }
    }
}

impl X11 {
    pub(super) fn is_of_the_server(&self, object: &impl Resource) -> bool {
        self.server.as_ref().is_some_and(|server| {
            object
                .client()
                .is_some_and(|client| server.id() == client.id())
        })
    }

    pub(super) fn density_for(&self, object: &impl Resource) -> Density {
        if self.is_of_the_server(object) {
            self.density
        } else {
            Density::ONE
        }
    }

    fn window(&self, window: WindowId) -> Option<&Known> {
        self.windows
            .iter()
            .find(|(known, _)| *known == window)
            .map(|(_, known)| known)
    }

    pub(super) fn process_of(&self, window: WindowId) -> Option<i32> {
        self.window(window)?.process
    }

    fn window_mut(&mut self, window: WindowId) -> Option<&mut Known> {
        self.windows
            .iter_mut()
            .find(|(known, _)| *known == window)
            .map(|(_, known)| known)
    }

    pub(super) fn raw_of(&self, surface: SurfaceId) -> Option<VdeX11WindowV1> {
        self.windows
            .iter()
            .find(|(_, known)| known.surface == Some(surface))
            .map(|(_, known)| known.raw.clone())
    }

    pub(super) fn manager_of(&self, window: &VdeX11WindowV1) -> Option<&VdeX11V1> {
        self.managers
            .iter()
            .find(|manager| manager.id().same_client_as(&window.id()))
    }

    pub(super) fn tells_whether_it_is_outside(&self, is_outside: bool) {
        for manager in &self.managers {
            manager.outside(is_outside.into());
        }
    }

    pub(super) fn is_carried(&self, surface: SurfaceId) -> bool {
        self.loose().any(|(known, carried)| {
            carried == surface && known.now.manners.contains(Manner::Carried)
        })
    }

    fn loose(&self) -> impl Iterator<Item = (&Known, SurfaceId)> {
        self.windows
            .iter()
            .filter(|(_, known)| known.is_loose)
            .filter_map(|(_, known)| Some((known, known.surface?)))
    }
}

impl Shell {
    pub fn sharpens_x11(&mut self, is_sharp: bool) {
        self.x11.is_stretched = !is_sharp;

        let scales: Vec<Scale> = self
            .screens
            .iter()
            .map(|screen| screen.shown.scale)
            .collect();

        if !scales.is_empty() && self.takes_the_density(scales) {
            self.tell_the_server_its_screens();
            self.x11_follows_the_density();
        }
    }

    pub(super) fn takes_the_density(&mut self, scales: impl IntoIterator<Item = Scale>) -> bool {
        let density = if self.x11.is_stretched {
            Density::ONE
        } else {
            Density::of_the_densest(scales)
        };

        if std::mem::replace(&mut self.x11.density, density) == density {
            return false;
        }

        for surface in self.surfaces.values_mut() {
            if self.x11.is_of_the_server(&surface.raw) {
                surface.density = density;
            }
        }

        true
    }

    pub(super) fn x11_follows_the_density(&mut self) {
        let height = self.height_of_a_bar();

        for manager in &self.x11.managers {
            manager.density(self.x11.density.parts());
            manager.bar(self.x11.density.pixels(height).unsigned_abs());
            tell_what_is_free(manager, self.x11.density.area_in_pixels(self.x11.free));
        }

        let windows: Vec<WindowId> = self.x11.windows.iter().map(|(window, _)| *window).collect();

        for window in windows {
            self.keeps_its_size(window);
            self.measures_anew(window);
            self.frame_the_window(window);
            self.configure(window, true);
        }

        self.is_stale = true;
    }

    fn measures_anew(&mut self, window: WindowId) {
        let density = self.x11.density;

        if let Some(known) = self.x11.window_mut(window) {
            known.now.lies = known.next.lies_on_the_desk(density);
        }

        self.describe(window, false);
    }

    fn keeps_its_size(&mut self, window: WindowId) {
        if let Some(known) = self.desktop.window(window)
            && let Some(toplevel) = self.toplevels.get_mut(&window)
        {
            toplevel.asked = Some(known.floating.size);
        }
    }

    pub(super) fn density_of(&self, surface: Option<SurfaceId>) -> Density {
        surface
            .and_then(|surface| self.surfaces.get(&surface))
            .map_or(Density::ONE, |surface| surface.density)
    }

    pub fn size_as_drawn(&self, surface: SurfaceId, screen: Scale) -> Option<Size> {
        let known = self.surfaces.get(&surface)?;
        let drawn = known.drawn()?;

        Some(Size {
            width: known.density.shown_on(screen, drawn.width),
            height: known.density.shown_on(screen, drawn.height),
        })
    }

    pub fn tip_as_drawn(&self, surface: SurfaceId, tip: Point, screen: Scale) -> Point {
        let density = self.density_of(Some(surface));

        Point {
            x: density.shown_on(screen, tip.x),
            y: density.shown_on(screen, tip.y),
        }
    }

    pub fn pixels_as_drawn(&self, surface: SurfaceId, placed: Size, screen: Scale) -> Option<Size> {
        let known = self.surfaces.get(&surface)?;

        if known.density == Density::ONE || known.size() != Some(placed) {
            return None;
        }

        self.size_as_drawn(surface, screen)
    }

    pub(super) fn tell_x11_how_high_a_bar_is(&self) {
        let height = self
            .x11
            .density
            .pixels(self.height_of_a_bar())
            .unsigned_abs();

        for manager in &self.x11.managers {
            manager.bar(height);
        }
    }

    pub(super) fn cast_the_loose(&self, cast: &mut Cast) {
        if self.is_seen_from_above() {
            return;
        }

        for (known, surface) in self.x11.loose() {
            let Some(size) = self.size_of(surface) else {
                continue;
            };
            let area = Rect {
                origin: known.now.lies.origin,
                size,
            };
            let screen = self.screen_area_below(area);

            let kind = if known.now.manners.contains(Manner::Carried) {
                Kind::Carried
            } else if area.contains(&screen) {
                Kind::Cover
            } else {
                Kind::Menu {
                    grows_from: Some(self.where_it_grows_from(area, screen)),
                    shows_windows: false,
                    card: None,
                    hinge: None,
                }
            };

            cast.enters((Who::Of(surface), kind), (area, area), screen, |placed| {
                let mut whole = Vec::new();

                self.place(surface, area.origin, &mut whole);

                match known.kept_within {
                    Some(screen) => {
                        placed.extend(whole.into_iter().filter_map(|all| clipped(all, screen)));
                    }

                    None => placed.append(&mut whole),
                }
            });
        }
    }

    pub(super) fn covers_a_screen_loosely(&self, id: SurfaceId) -> bool {
        self.x11.loose().any(|(known, surface)| {
            surface == id
                && self
                    .screens
                    .iter()
                    .any(|screen| known.now.lies.contains(&screen.area))
        })
    }

    pub(super) fn origin_of_the_loose(&self, id: SurfaceId) -> Option<Point> {
        self.x11
            .loose()
            .find(|(_, surface)| *surface == id)
            .map(|(known, _)| known.now.lies.origin)
    }

    pub(super) fn is_drawn_with(&mut self, surface: SurfaceId, serial: u64) {
        self.x11.drawn.insert(serial, surface);
        self.meet(serial);
    }

    pub(super) fn x11_without(&mut self, surface: SurfaceId) {
        self.x11.drawn.retain(|_, known| *known != surface);

        for (_, known) in &mut self.x11.windows {
            known.surface.take_if(|known| *known == surface);
        }

        self.heed_the_covers();
    }

    fn meet(&mut self, serial: u64) {
        let Some(&surface) = self.x11.drawn.get(&serial) else {
            return;
        };
        let Some((window, known)) = self
            .x11
            .windows
            .iter_mut()
            .find(|(_, known)| known.serial == Some(serial))
        else {
            return;
        };
        let window = *window;
        let lies = known.next.lies_on_the_desk(self.x11.density);

        known.surface = Some(surface);
        self.x11.drawn.remove(&serial);

        let (raw, is_loose) = (known.raw.clone(), known.is_loose);
        let fills_a_screen = known.next.manners.contains(Manner::Bare)
            && self
                .screens
                .iter()
                .any(|screen| lies.contains(&screen.area));

        if fills_a_screen {
            known.wanted = Placement::Fullscreen;
        }

        let wanted = known.wanted;

        let Some(drawn) = self.surfaces.get_mut(&surface) else {
            return;
        };

        if is_loose {
            drawn.role = Some(Role::Loose);
            self.opens_where_its_sign_was_pressed(window);
            self.is_stale = true;
            self.heed_the_covers();
            return;
        }

        drawn.role = Some(Role::Toplevel { window });

        let frame = SurfaceId(self.next_number());

        self.toplevels.insert(
            window,
            Toplevel::new(surface, frame, wanted, Voice::X11(raw)),
        );
        self.describe(window, true);
        self.opens_by_its_rule(window);
        self.decide_whether_it_is_arranged(window);
        self.tell(window);
        self.frame_the_window(window);
        self.settle(window);
        self.is_stale = true;
    }

    fn opens_where_its_sign_was_pressed(&mut self, window: WindowId) {
        const ANSWERED_WITHIN: Duration = Duration::from_millis(1500);

        let density = self.x11.density;
        let is_a_menu = |known: &Known| known.next.manners.contains(Manner::Menu);

        let Some((_, pressed_at)) = self
            .x11
            .pressed_on_a_panel
            .filter(|(at, _)| self.now.saturating_sub(*at) <= ANSWERED_WITHIN)
        else {
            return;
        };
        let Some(screen) = self
            .screens
            .iter()
            .find(|screen| screen.area.holds(pressed_at))
        else {
            return;
        };
        let free = self.free_on(screen);

        let has_another = self.x11.windows.iter().any(|(other, known)| {
            *other != window && known.is_loose && known.surface.is_some() && is_a_menu(known)
        });
        let Some(known) = self.x11.window_mut(window) else {
            return;
        };

        if has_another || !is_a_menu(known) {
            return;
        }

        let size = density.covering_size(known.next.lies.size);
        let within = |place: i32, length: i32, from: i32, to: i32| place.min(to - length).max(from);

        let origin = Point {
            x: within(pressed_at.x, size.width, free.origin.x, free.right()),
            y: within(pressed_at.y, size.height, free.origin.y, free.bottom()),
        };

        known.next.lies.origin = density.point_in_pixels(origin);

        let Rect { origin, size } = known.next.lies;

        known
            .raw
            .configure(origin.x, origin.y, size.width, size.height);
        self.describe(window, false);
    }

    fn describe(&mut self, window: WindowId, is_new: bool) {
        let density = self.x11.density;
        let is_led_by_hand = !self.seat.buttons().is_empty();
        let screens: Vec<Rect> = self.screens.iter().map(|screen| screen.area).collect();

        let Some(known) = self.x11.window_mut(window) else {
            return;
        };

        let before = std::mem::replace(&mut known.now, known.next.on_the_desk(density));
        let now = known.now.clone();

        if known.is_loose {
            known.kept_within = screens
                .into_iter()
                .find(|screen| screen.shared_with(&now.lies) == Some(now.lies))
                .or_else(|| known.kept_within.filter(|_| !is_led_by_hand));
            self.is_stale |= before.lies.origin != now.lies.origin;

            if before.lies != now.lies {
                self.heed_the_covers();
            }

            return;
        }

        let is_bare = now.manners.contains(Manner::Bare);

        self.wears_a_bar(window, !is_bare);

        let Some(toplevel) = self.toplevels.get_mut(&window) else {
            return;
        };
        let is_named_anew = is_new || before.app_id != now.app_id || before.icon != now.icon;
        let changes_shape = is_new
            || before.manners != now.manners
            || before.margins != now.margins
            || before.least != now.least
            || before.most != now.most;

        toplevel.title.clone_from(&now.title);
        toplevel.app_id.clone_from(&now.app_id);
        toplevel.icon.clone_from(&now.icon);
        toplevel.was_begun_as_a_game = Some(now.manners.contains(Manner::Game));
        toplevel.margins = (!now.margins.is_none()).then_some(now.margins);
        toplevel.is_bounded(now.least, now.most);
        self.is_stale |= !is_bare;
        self.rule(window);

        if is_new || before.parent != now.parent {
            self.belongs_to(window, now.parent);
        }

        self.is_modal(window, now.manners.contains(Manner::Modal));

        if is_named_anew {
            self.ask_for_icons();
        }

        if is_new {
            return;
        }

        if changes_shape {
            self.tell(window);
            self.frame_the_window(window);
            self.is_stale = true;
            self.look_who_is_seen();
        }

        if before.lies != now.lies {
            self.wants_to_lie(window, now.lies);
        }

        if before.icon != now.icon {
            self.is_stale = true;
        }

        self.tell_the_watchers();
    }

    fn wants_to_lie(&mut self, window: WindowId, lies: Rect) {
        let Some(toplevel) = self.toplevels.get_mut(&window) else {
            return;
        };
        let margins = toplevel.margins.unwrap_or_default();
        let bar = toplevel.bar_told();
        let inner = margins.within(lies);

        let wanted = Rect::new(
            inner.origin.x,
            inner.origin.y - bar,
            inner.size.width,
            inner.size.height + bar,
        );
        let is_in_hand = toplevel.is_resized || self.is_led_by_hand(window);
        let can_be_seen = self.screens.iter().any(|screen| screen.area.meets(&wanted));

        if let Some(known) = self.desktop.window(window).copied()
            && known.placement == Placement::Floating
            && !known.is_minimized
            && can_be_seen
            && !is_in_hand
        {
            self.desktop.lies_at(
                window,
                Rect {
                    origin: wanted.origin,
                    ..known.floating
                },
            );
            self.is_stale = true;
            self.x11.placed_by_their_programs.insert(window);

            if let Some(toplevel) = self.toplevels.get_mut(&window) {
                toplevel.asked = Some(toplevel.bounded(wanted.size));
            }
        }

        self.tell(window);
        self.configure(window, true);
        self.look_who_is_seen();
    }

    pub(super) fn x11_is_drawn(&mut self, window: WindowId) {
        let Some(toplevel) = self
            .toplevels
            .get_mut(&window)
            .filter(|toplevel| toplevel.is_of_x11())
        else {
            return;
        };
        let margins = toplevel.margins.unwrap_or_default();

        let drawn = self
            .surfaces
            .get(&toplevel.surface)
            .and_then(Surface::size)
            .map(|size| {
                let whole = Rect {
                    size,
                    ..Rect::default()
                };

                margins.within(whole).size
            });

        toplevel.is_drawn(drawn);
    }

    fn free_of_all_screens(&self) -> Rect {
        let screens: Vec<(Rect, Rect)> = self
            .screens
            .iter()
            .map(|screen| (screen.area, self.free_on(screen)))
            .collect();

        free_within_the_rim(&screens)
    }

    fn tell_x11_what_is_free(&mut self) {
        let free = self.free_of_all_screens();

        if std::mem::replace(&mut self.x11.free, free) != free {
            for manager in &self.x11.managers {
                tell_what_is_free(manager, self.x11.density.area_in_pixels(free));
            }
        }
    }

    pub(super) fn tell_x11_where_windows_lie(&mut self) {
        self.tell_x11_what_is_free();

        let moved: Vec<WindowId> = self
            .x11
            .windows
            .iter()
            .filter(|(_, known)| !known.is_loose && known.surface.is_some())
            .map(|(window, _)| *window)
            .collect();

        for window in moved {
            self.configure(window, false);
        }
    }

    pub(super) fn configure(&mut self, window: WindowId, is_told_anyway: bool) {
        if self.is_veiled(window) {
            return;
        }

        let Some(toplevel) = self.toplevels.get(&window) else {
            return;
        };
        let margins = toplevel.margins.unwrap_or_default();
        let bar = toplevel.bar_told();

        let size = toplevel.size_told().map_or_else(Size::default, |size| {
            margins.around(Size {
                height: (size.height - bar).max(1),
                ..size
            })
        });
        let lies = self
            .desktop
            .window(window)
            .map(|known| self.area_of_window(known));
        let density = self.x11.density;
        let Some(known) = self.x11.window_mut(window) else {
            return;
        };

        let origin = lies.map_or(known.now.lies.origin, |lies| Point {
            x: lies.origin.x - margins.left,
            y: lies.origin.y + bar - margins.top,
        });

        if is_told_anyway || known.told_at != Some(origin) {
            known.told_at = Some(origin);

            let origin = density.point_in_pixels(origin);
            let size = density.size_in_pixels(size);

            known
                .raw
                .configure(origin.x, origin.y, size.width, size.height);
        }
    }

    pub(super) fn tell_x11_the_states(&mut self, window: WindowId) {
        let head = self.desktop.head_of(window);
        let is_focused = self
            .desktop
            .focused()
            .is_some_and(|focused| focused.id == window);
        let is_minimized = self
            .desktop
            .window(head)
            .is_some_and(|head| head.is_minimized);
        let is_on_top = self
            .desktop
            .window(head)
            .is_some_and(|head| head.stays_on_top);
        let Some(known) = self.x11.window_mut(window) else {
            return;
        };

        let states = [
            (is_focused, State::Focused),
            (known.wanted == Placement::Maximized, State::Maximized),
            (known.wanted == Placement::Fullscreen, State::Fullscreen),
            (is_minimized, State::Minimized),
            (is_on_top, State::OnTop),
        ]
        .into_iter()
        .filter(|(holds, _)| *holds)
        .fold(State::empty(), |states, (_, state)| states | state);

        if known.told_states != states {
            known.told_states = states;
            known.raw.states(states);
        }
    }

    pub(super) fn x11_takes_the_keys_from_a_menu(&self, clicked: WindowId) {
        if let Some(known) = self.x11.window(clicked)
            && known.told_states.contains(State::Focused)
        {
            known.raw.states(known.told_states);
        }
    }

    pub(super) fn x11_is_put(&mut self, window: WindowId, placement: Placement) {
        if let Some(known) = self.x11.window_mut(window) {
            known.wanted = placement;
        }
    }

    fn wants(&mut self, window: WindowId, state: State, is_wanted: bool) {
        let Some(known) = self.x11.window_mut(window) else {
            return;
        };
        let placement = match state {
            State::Maximized => Placement::Maximized,
            State::Fullscreen => Placement::Fullscreen,

            State::Minimized if is_wanted => {
                self.minimize(window);
                return;
            }

            State::OnTop => {
                self.stays_on_top(window, is_wanted);
                return;
            }

            _ => return,
        };

        if known.surface.is_none() {
            known.wanted = if is_wanted {
                placement
            } else {
                Placement::Floating
            };
        } else if is_wanted {
            self.put(window, placement);
        } else if known.wanted == placement {
            if placement == Placement::Fullscreen {
                self.stop_filling(window);
            } else {
                self.put(window, Placement::Floating);
            }
        }
    }

    fn x11_asks_to_be_seen(&mut self, window: WindowId) {
        let is_of_the_same_kind = self
            .desktop
            .focused()
            .is_none_or(|focused| self.x11.window(focused.id).is_some());

        let may_ask = is_of_the_same_kind || self.has_just_begun_a_program();

        if may_ask && self.may_come_forward(window) {
            self.bring(window);
        } else if let Some(raw) = self
            .toplevels
            .get(&window)
            .and_then(|toplevel| self.surfaces.get(&toplevel.surface))
            .map(|surface| surface.raw.clone())
        {
            self.wants_to_be_seen(&raw);
        }
    }

    fn is_gone(&mut self, window: WindowId) {
        let Some(at) = self
            .x11
            .windows
            .iter()
            .position(|(known, _)| *known == window)
        else {
            return;
        };
        let (_, known) = self.x11.windows.remove(at);

        if let Some(surface) = known
            .surface
            .and_then(|surface| self.surfaces.get_mut(&surface))
        {
            surface.role = Some(Role::X11);
        }

        self.pulses.forget(window);

        if known.is_loose {
            self.is_stale = true;
            self.heed_the_covers();
        } else {
            self.close(window);
        }
    }

    fn turn_the_server_out(&mut self) {
        let Some(server) = self.x11.server.take() else {
            return;
        };

        self.handle
            .backend_handle()
            .kill_client(server.id(), DisconnectReason::ConnectionClosed);
    }
}

pub fn free_within_the_rim(screens: &[(Rect, Rect)]) -> Rect {
    let first = screens.first().map(|(area, _)| *area).unwrap_or_default();

    let desk = screens.iter().fold(first, |all, (one, _)| {
        between(
            all.origin.x.min(one.origin.x),
            all.origin.y.min(one.origin.y),
            all.right().max(one.right()),
            all.bottom().max(one.bottom()),
        )
    });
    let at_the_rim = |edge: i32, rim: i32, free: i32| if edge == rim { free } else { rim };

    screens.iter().fold(desk, |free, (area, left)| {
        let first = |edge, rim, left, free: i32| free.max(at_the_rim(edge, rim, left));
        let last = |edge, rim, left, free: i32| free.min(at_the_rim(edge, rim, left));

        between(
            first(area.origin.x, desk.origin.x, left.origin.x, free.origin.x),
            first(area.origin.y, desk.origin.y, left.origin.y, free.origin.y),
            last(area.right(), desk.right(), left.right(), free.right()),
            last(area.bottom(), desk.bottom(), left.bottom(), free.bottom()),
        )
    })
}

const fn between(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
    Rect::new(left, top, right - left, bottom - top)
}

fn tell_what_is_free(manager: &VdeX11V1, free: Rect) {
    manager.free(
        free.origin.x,
        free.origin.y,
        free.size.width,
        free.size.height,
    );
}

impl GlobalDispatch<VdeX11V1, Audience> for Shell {
    fn bind(
        shell: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        new: New<VdeX11V1>,
        _: &Audience,
        data: &mut DataInit<'_, Self>,
    ) {
        let manager = data.init(new, ());
        let density = shell.x11.density;

        manager.density(density.parts());
        manager.bar(density.pixels(shell.height_of_a_bar()).unsigned_abs());
        tell_what_is_free(&manager, density.area_in_pixels(shell.x11.free));
        shell.x11.managers.push(manager);
    }

    fn can_view(client: Client, audience: &Audience) -> bool {
        audience.holds(&client)
    }
}

impl Dispatch<VdeX11V1, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        _: &VdeX11V1,
        request: vde_x11_v1::Request,
        (): &(),
        handle: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        let (id, is_loose) = match request {
            vde_x11_v1::Request::BeginsToDrag => {
                shell.x11_begins_to_drag();
                return;
            }

            vde_x11_v1::Request::Carry { source } => {
                shell.drags_for_x11(source);
                return;
            }

            vde_x11_v1::Request::LetIn { socket } => {
                shell.turn_the_server_out();

                match handle.clone().insert_client(
                    UnixStream::from(socket),
                    Arc::new(Visitor::from(Guest::X11)),
                ) {
                    Ok(server) => shell.x11.server = Some(server),

                    Err(error) => tracing::warn!(
                        error = &error as &dyn std::error::Error,
                        "the X server was not let in"
                    ),
                }

                return;
            }

            vde_x11_v1::Request::GetWindow { id } => (id, false),
            vde_x11_v1::Request::GetLoose { id } => (id, true),
            _ => return,
        };
        let window = WindowId(shell.next_number());

        let raw = data.init(id, window);
        let known = Known {
            raw,
            is_loose,
            serial: None,
            surface: None,
            now: Described::nothing_yet(),
            next: Described::nothing_yet(),
            wanted: Placement::Floating,
            kept_within: None,
            told_at: None,
            told_states: State::empty(),
            process: None,
        };

        shell.x11.windows.push((window, known));
    }

    fn destroyed(shell: &mut Self, _: ClientId, manager: &VdeX11V1, (): &()) {
        shell.x11.managers.retain(|known| known != manager);

        if shell.x11.managers.is_empty() {
            shell.turn_the_server_out();
        }
    }
}

impl Dispatch<VdeX11WindowV1, WindowId> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        _: &VdeX11WindowV1,
        request: vde_x11_window_v1::Request,
        window: &WindowId,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        const FARTHEST: i32 = 1 << 16;

        let Some(known) = shell.x11.window_mut(*window) else {
            return;
        };
        let next = &mut known.next;
        let length = |length: i32| length.clamp(0, FARTHEST);
        let place = |place: i32| place.clamp(-FARTHEST, FARTHEST);

        match request {
            vde_x11_window_v1::Request::DrawnOn {
                serial_lo,
                serial_hi,
            } => {
                let serial = u64::from(serial_hi) << 32 | u64::from(serial_lo);

                known.serial = Some(serial);
                shell.meet(serial);
            }

            vde_x11_window_v1::Request::Process { number } => {
                known.process = i32::try_from(number).ok().filter(|number| *number > 0);
            }

            vde_x11_window_v1::Request::Title { title } => next.title = title,
            vde_x11_window_v1::Request::App { id } => next.app_id = id,

            vde_x11_window_v1::Request::Icon { side, pixels } => {
                next.icon = WindowIcon::for_want_of_another(side, pixels);
            }

            vde_x11_window_v1::Request::Bounds {
                least_width,
                least_height,
                most_width,
                most_height,
            } => {
                next.least = Size {
                    width: length(least_width),
                    height: length(least_height),
                };
                next.most = Size {
                    width: length(most_width),
                    height: length(most_height),
                };
            }

            vde_x11_window_v1::Request::BelongsTo { parent } => {
                next.parent = parent
                    .and_then(|parent| parent.data::<WindowId>().copied())
                    .filter(|parent| parent != window);
            }

            vde_x11_window_v1::Request::Manners { manners } => {
                next.manners = manners.into_result().unwrap_or(Manner::empty());
            }

            vde_x11_window_v1::Request::Margins {
                left,
                top,
                right,
                bottom,
            } => {
                next.margins = Margins {
                    left: length(left),
                    top: length(top),
                    right: length(right),
                    bottom: length(bottom),
                };
            }

            vde_x11_window_v1::Request::Lies {
                x,
                y,
                width,
                height,
            } => next.lies = Rect::new(place(x), place(y), length(width), length(height)),

            vde_x11_window_v1::Request::Done => shell.describe(*window, false),

            vde_x11_window_v1::Request::Pong { serial } => {
                shell.has_answered(&Whose::Window(*window), serial);
            }

            vde_x11_window_v1::Request::Wants {
                state: WEnum::Value(state),
                is_wanted,
            } => shell.wants(*window, state, is_wanted != 0),

            vde_x11_window_v1::Request::AsksToBeSeen => shell.x11_asks_to_be_seen(*window),
            vde_x11_window_v1::Request::Move => shell.begin_to_move(*window),

            vde_x11_window_v1::Request::Resize {
                edges: WEnum::Value(edges),
            } => shell.resize_by(
                *window,
                Edges {
                    top: edges.contains(Edge::Top),
                    bottom: edges.contains(Edge::Bottom),
                    left: edges.contains(Edge::Left),
                    right: edges.contains(Edge::Right),
                },
            ),

            _ => {}
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, _: &VdeX11WindowV1, window: &WindowId) {
        shell.is_gone(*window);
    }
}

impl GlobalDispatch<XwaylandShellV1, Audience> for Shell {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        new: New<XwaylandShellV1>,
        _: &Audience,
        data: &mut DataInit<'_, Self>,
    ) {
        data.init(new, ());
    }

    fn can_view(client: Client, audience: &Audience) -> bool {
        audience.holds(&client)
    }
}

impl Dispatch<XwaylandShellV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        raw: &XwaylandShellV1,
        request: xwayland_shell_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        let xwayland_shell_v1::Request::GetXwaylandSurface { id, surface } = request else {
            return;
        };
        let Some(&known) = surface.data::<SurfaceId>() else {
            return;
        };

        data.init(id, known);

        let is_the_server = shell.x11.is_of_the_server(&surface);
        let free = shell
            .surfaces
            .get_mut(&known)
            .filter(|surface| surface.role.is_none() && surface.shell.is_none());

        match free {
            Some(surface) if is_the_server => surface.role = Some(Role::X11),
            _ => raw.post_error(
                xwayland_shell_v1::Error::Role,
                "the surface is something else already",
            ),
        }
    }
}

impl Dispatch<XwaylandSurfaceV1, SurfaceId> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        raw: &XwaylandSurfaceV1,
        request: xwayland_surface_v1::Request,
        id: &SurfaceId,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let xwayland_surface_v1::Request::SetSerial {
            serial_lo,
            serial_hi,
        } = request
        else {
            return;
        };

        let serial = u64::from(serial_hi) << 32 | u64::from(serial_lo);

        if serial == 0 {
            raw.post_error(
                xwayland_surface_v1::Error::InvalidSerial,
                "a serial is never nothing",
            );
        } else if let Some(surface) = shell.surfaces.get_mut(id) {
            surface.pending.serial = Some(serial);
        }
    }
}
