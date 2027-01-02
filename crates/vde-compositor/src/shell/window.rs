use std::time::Duration;

use vde_config::Ruled;
use vde_core::{Edge, Point, Rect, Size};
use vde_protocol::x11::server::vde_x11_window_v1::VdeX11WindowV1;
use vde_wm::{Desktop, Placement, Window, WindowId};
use wayland_protocols::xdg::{
    decoration::zv1::server::zxdg_toplevel_decoration_v1::ZxdgToplevelDecorationV1,
    shell::server::{
        xdg_surface::{self, XdgSurface},
        xdg_toplevel::{self, State, WmCapabilities, XdgToplevel},
        xdg_wm_base::{self, XdgWmBase},
    },
};
use wayland_server::{Client, DataInit, Dispatch, DisplayHandle, Resource, backend::ClientId};

use super::{
    Shell,
    answering::Whose,
    icons::WindowIcon,
    returning::Found,
    ruling::is_named_like_a_game,
    screens::Screen,
    seat::Edges,
    sight::Sight,
    surface::{Role, SurfaceId},
    x11::Margins,
};

const BOUNDS_SINCE: u32 = 4;
const CAPABILITIES_SINCE: u32 = 5;
const TILED_SINCE: u32 = 2;
const SUSPENDED_SINCE: u32 = 6;
const DRAWS_ITSELF_SMALLER_WITHIN: Duration = Duration::from_secs(1);
const DRAWS_ITSELF_TO_FILL_WITHIN: Duration = Duration::from_millis(100);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Told {
    serial: u32,
    placement: Placement,
    size: Option<Size>,
    bar: i32,
    bounds: Option<Size>,
    is_focused: bool,
    is_resized: bool,
    is_suspended: bool,
}

#[derive(Debug)]
pub enum Voice {
    Wayland { raw: XdgToplevel, shell: XdgSurface },
    X11(VdeX11WindowV1),
}

#[derive(Debug)]
pub struct Toplevel {
    pub surface: SurfaceId,
    pub frame: SurfaceId,
    pub decoration: Option<ZxdgToplevelDecorationV1>,
    pub wants_a_bar: bool,
    pub asks_for_a_bar: bool,
    pub ruled: Ruled,
    pub is_named_like_a_game: bool,
    pub was_begun_as_a_game: Option<bool>,
    pub has_filled_and_locked: bool,
    pub is_bare: bool,
    pub shown: Option<Rect>,
    pub geometry: Option<Rect>,
    pub asked: Option<Size>,
    pub held: Option<(Edges, Rect)>,
    pub is_resized: bool,
    owes_a_picture_until: Option<Duration>,
    pub rests_at: Size,
    pub sight: Sight,
    pub found: Option<Found>,
    pub has_hung: bool,
    pub is_tried: bool,
    pub is_asked_to_close: bool,
    pub title: String,
    pub app_id: String,
    pub icon: Option<WindowIcon>,
    least: Size,
    most: Size,
    pub margins: Option<Margins>,
    voice: Voice,
    pub parent: Option<WindowId>,
    pub is_modal: bool,
    pub asks_to_be_seen: bool,
    pub wanted: Placement,
    pub wanted_on: Option<String>,
    pub stays_loose: bool,
    before_it_filled: Placement,
    began_filling: Option<Duration>,
    stopped_filling: Option<Duration>,
    drawn_as: Placement,
    has_no_size_of_its_own: bool,
    told: Vec<Told>,
    accepted: Option<Told>,
    fills_its_place: bool,
    is_to_be_told_again: bool,
    left_its_place: Vec<Duration>,
    stands_about: Option<StandsAbout>,
}

#[derive(Clone, Copy, Debug)]
struct StandsAbout {
    floating: Rect,
    twice_its_middle: i32,
    top: i32,
}

impl Told {
    fn is_met_by(&self, drawn: Option<Size>) -> bool {
        let (Some(told), Some(drawn)) = (self.size, drawn) else {
            return true;
        };

        told.width == drawn.width && told.height - self.bar == drawn.height
    }
}

impl StandsAbout {
    const fn of(floating: Rect) -> Self {
        Self {
            floating,
            twice_its_middle: 2 * floating.origin.x + floating.size.width,
            top: floating.origin.y,
        }
    }

    const fn origin_of(&self, size: Size) -> Point {
        Point {
            x: (self.twice_its_middle - size.width).div_euclid(2),
            y: self.top,
        }
    }
}

impl Toplevel {
    pub fn new(surface: SurfaceId, frame: SurfaceId, wanted: Placement, voice: Voice) -> Self {
        Self {
            surface,
            frame,
            decoration: None,
            wants_a_bar: false,
            asks_for_a_bar: false,
            ruled: Ruled::default(),
            is_named_like_a_game: false,
            was_begun_as_a_game: None,
            has_filled_and_locked: false,
            is_bare: false,
            shown: None,
            geometry: None,
            asked: None,
            held: None,
            is_resized: false,
            owes_a_picture_until: None,
            rests_at: Size {
                width: 0,
                height: 0,
            },
            sight: Sight::Seen,
            found: None,
            has_hung: false,
            is_tried: false,
            is_asked_to_close: false,
            title: String::new(),
            app_id: String::new(),
            icon: None,
            least: Size {
                width: 0,
                height: 0,
            },
            most: Size {
                width: 0,
                height: 0,
            },
            margins: None,
            voice,
            parent: None,
            is_modal: false,
            asks_to_be_seen: false,
            wanted,
            wanted_on: None,
            stays_loose: false,
            before_it_filled: Placement::Floating,
            began_filling: None,
            stopped_filling: None,
            drawn_as: Placement::Floating,
            has_no_size_of_its_own: false,
            told: Vec::new(),
            accepted: None,
            fills_its_place: false,
            is_to_be_told_again: false,
            left_its_place: Vec::new(),
            stands_about: None,
        }
    }

    pub(super) fn draws_its_own_bar(&self) -> bool {
        let can_be_resized = self.least != self.most
            || self.most
                == Size {
                    width: 0,
                    height: 0,
                };

        self.decoration.is_some() && can_be_resized
    }

    fn still_fills(&self, now: Duration) -> bool {
        self.stopped_filling
            .is_some_and(|since| now < since + DRAWS_ITSELF_SMALLER_WITHIN)
            && self.drawn_as == Placement::Fullscreen
    }

    fn does_not_fill_yet(&self, now: Duration) -> bool {
        self.began_filling
            .is_some_and(|since| now < since + DRAWS_ITSELF_TO_FILL_WITHIN)
            && self.drawn_as != Placement::Fullscreen
    }

    fn shown_as(&self, now: Duration) -> Option<Placement> {
        (self.still_fills(now) || self.does_not_fill_yet(now)).then_some(self.drawn_as)
    }

    pub fn ask_to_close(&self) {
        match &self.voice {
            Voice::Wayland { raw, .. } => raw.close(),
            Voice::X11(raw) => raw.close(),
        }
    }

    pub const fn is_of_x11(&self) -> bool {
        matches!(self.voice, Voice::X11(_))
    }

    pub const fn of_x11(&self) -> Option<&VdeX11WindowV1> {
        match &self.voice {
            Voice::Wayland { .. } => None,
            Voice::X11(raw) => Some(raw),
        }
    }

    pub fn hears_its_bounds(&self) -> bool {
        matches!(&self.voice, Voice::Wayland { raw, .. } if raw.version() >= BOUNDS_SINCE)
    }

    pub fn hears_when_unseen(&self) -> bool {
        matches!(&self.voice, Voice::Wayland { raw, .. } if raw.version() >= SUSPENDED_SINCE)
    }

    pub const fn is_bounded(&mut self, least: Size, most: Size) {
        self.least = least;
        self.most = most;
    }

    pub fn size_told(&self) -> Option<Size> {
        self.told.last()?.size
    }

    pub fn bar(&self) -> i32 {
        self.accepted.map_or(0, |accepted| accepted.bar)
    }

    pub const fn was_told(&self) -> bool {
        !self.told.is_empty()
    }

    pub const fn can_be_resized(&self) -> bool {
        let is_fixed = self.least.width > 0
            && self.least.height > 0
            && self.least.width == self.most.width
            && self.least.height == self.most.height;

        !is_fixed
    }

    pub fn bounded(&self, size: Size) -> Size {
        const SMALLEST: i32 = 32;

        let within = |length: i32, least: i32, most: i32| {
            let least = least.max(SMALLEST);
            let most = if most > 0 { most.max(least) } else { i32::MAX };

            length.clamp(least, most)
        };

        let bar = self.told.last().map_or(0, |told| told.bar);

        Size {
            width: within(size.width, self.least.width, self.most.width),
            height: within(size.height - bar, self.least.height, self.most.height)
                .saturating_add(bar),
        }
    }

    fn accept(&mut self, serial: u32) -> bool {
        let Some(at) = self.told.iter().position(|told| told.serial == serial) else {
            return false;
        };

        self.accepted = Some(self.told[at]);
        self.told.drain(..at);
        true
    }

    fn is_shown_at_any_size(&mut self) {
        let has_a_size = self.wanted == Placement::Arranged;
        let is_waited_for = self.is_of_x11() && self.accepted.is_none() && has_a_size;

        if is_waited_for && let Some(told) = self.told.last() {
            self.accept(told.serial);
        }
    }

    pub fn bar_told(&self) -> i32 {
        self.told.last().map_or(0, |told| told.bar)
    }

    pub fn is_drawn(&mut self, drawn: Option<Size>) {
        let followed = self
            .told
            .iter()
            .rev()
            .find(|told| told.is_met_by(drawn))
            .map(|told| told.serial);

        if let Some(serial) = followed {
            self.accept(serial);
        }
    }

    fn has_drawn_the_size_it_owed(&mut self) -> bool {
        let is_told_nothing_newer = self.told.len() == 1;

        self.owes_a_picture_until
            .take_if(|_| is_told_nothing_newer)
            .is_some()
    }

    fn has_followed(&self) -> bool {
        !self.is_resized && self.told.len() == 1
    }

    fn start_over(&mut self) {
        self.told.clear();
        self.accepted = None;
        self.owes_a_picture_until = None;
        self.asked = None;
        self.held = None;
        self.sight = Sight::Seen;
        self.found = None;
        self.stays_loose = false;
        self.fills_its_place = false;
    }

    fn leaves_its_place(&mut self, size: Size) -> bool {
        let Some(accepted) = self.accepted.filter(|_| self.has_followed()) else {
            return false;
        };

        if accepted.placement == Placement::Floating {
            self.fills_its_place = false;
            return false;
        }

        let filled = std::mem::replace(
            &mut self.fills_its_place,
            accepted.size.is_none_or(|told| told == size),
        );

        filled && !self.fills_its_place
    }
}

impl Shell {
    pub(super) fn settle(&mut self, window: WindowId) {
        let is_told_already = self
            .toplevels
            .get(&window)
            .is_some_and(|toplevel| !toplevel.is_of_x11() || toplevel.was_told());

        if !is_told_already {
            self.opens_by_its_rule(window);
            self.decide_whether_it_is_arranged(window);
            self.tell(window);
            self.frame_the_window(window);
        }

        let Some(toplevel) = self.toplevels.get_mut(&window) else {
            return;
        };
        let Some(surface) = self.surfaces.get(&toplevel.surface) else {
            return;
        };

        let Some(whole) = surface.size() else {
            let has_not_been_told = toplevel.told.is_empty();

            if self.desktop.window(window).is_some() {
                self.keep_where_it_was(window);
                self.desktop.close(window);

                if let Some(toplevel) = self.toplevels.get_mut(&window) {
                    toplevel.start_over();
                }

                self.tell_windows();
            } else if has_not_been_told {
                self.restore_from_its_session(window);
                self.opens_by_its_rule(window);
                self.decide_whether_it_is_arranged(window);
                self.tell(window);
            }

            return;
        };

        let is_veiled = self.is_veiled(window);

        let Some(toplevel) = self.toplevels.get_mut(&window) else {
            return;
        };

        toplevel.is_shown_at_any_size();

        let Some(accepted) = toplevel.accepted else {
            if let Voice::Wayland { shell, .. } = &toplevel.voice {
                shell.post_error(
                    xdg_surface::Error::UnconfiguredBuffer,
                    "a window has a picture only after it was told its size",
                );
            }

            return;
        };

        toplevel.drawn_as = accepted.placement;

        if is_veiled {
            return;
        }

        let size = toplevel.geometry.map_or(whole, |geometry| geometry.size);
        let wanted = toplevel.wanted;
        let held = toplevel.held;

        if let Some(known) = self.desktop.window(window).copied() {
            if accepted.placement == Placement::Floating {
                let has_chosen_its_size = std::mem::take(&mut toplevel.has_no_size_of_its_own)
                    && size != known.floating.size;

                let origin = self
                    .screen_below(known.floating)
                    .filter(|_| has_chosen_its_size)
                    .map_or(known.floating.origin, |screen| {
                        self.desktop.place_for(size, self.free_on(screen)).origin
                    });
                let origin = held.map_or_else(
                    || {
                        self.stays_below_the_hand(window, size)
                            .or_else(|| {
                                self.stays_about_its_middle(window, size)
                                    .filter(|_| !has_chosen_its_size)
                            })
                            .unwrap_or(origin)
                    },
                    |(edges, from)| edges.origin(from, size),
                );
                let floating = Rect { origin, size };

                self.desktop.lies_at(window, floating);
            }

            let Some(toplevel) = self.toplevels.get_mut(&window) else {
                return;
            };

            if toplevel.has_followed() {
                toplevel.asked = None;
                toplevel.held = None;
            }

            let may_hear_the_next_size = toplevel.has_drawn_the_size_it_owed();

            if toplevel.leaves_its_place(size) {
                self.call_back_to_its_place(window);
            } else if may_hear_the_next_size {
                self.tell(window);
            }

            return;
        }

        let free = self
            .wanted_on(window)
            .map_or_else(|| self.free_in_use(), |screen| self.free_on(screen));
        let placement = self.placement_instead_of(window, wanted);

        let size = if placement == Placement::Arranged {
            self.size_once_it_floats(window, size, free)
        } else {
            size
        };

        if let Some(toplevel) = self.toplevels.get_mut(&window) {
            toplevel.wanted = placement;
        }

        let over = self.area_of_the_parent(window);
        let floating = over.map_or_else(
            || self.desktop.place_for(size, free),
            |parent| {
                let free = self
                    .screen_below(parent)
                    .map_or(free, |screen| self.free_on(screen));

                self.desktop.place_over(size, parent, free)
            },
        );
        let stood = self.comes_back(window);
        let restored = self
            .toplevels
            .get_mut(&window)
            .and_then(|toplevel| toplevel.found.take().inspect(|_| toplevel.asked = None));

        let stood = restored.or(stood);
        let ruled = self.place_by_its_rule(window, size, free);
        let desk = self.desk_by_its_rule(window);
        let had_the_keys = self.desktop.focused().map(|focused| focused.id);
        let typed_into = self.window_it_would_interrupt(window);
        let mut opened = Window {
            id: window,
            floating: stood.as_ref().map_or(floating, |stood| Rect {
                origin: stood.floating.origin,
                size: if placement == Placement::Floating {
                    size
                } else {
                    stood.floating.size
                },
            }),
            placement,
            ..Window::default()
        };

        if let Some(place) = ruled {
            opened.floating = place;
        }

        if let Some(toplevel) = self.toplevels.get_mut(&window) {
            toplevel.wanted_on = None;
            toplevel.has_no_size_of_its_own =
                matches!(placement, Placement::Fullscreen | Placement::Maximized)
                    && stood.is_none()
                    && ruled.is_none();
            opened.parent = toplevel
                .parent
                .filter(|parent| self.desktop.window(*parent).is_some());
            opened.is_modal = toplevel.is_modal;
            opened.desk = Some(stood.as_ref().and_then(|stood| stood.desk).map_or_else(
                || self.desktop.shown_at(opened.floating),
                |desk| desk.min(self.desktop.desks() - 1),
            ));

            if let Some(desk) = desk {
                opened.desk = desk;
            }
        }

        self.desktop.open(opened);
        self.takes_root(window);

        if opened.is_modal && self.desktop.is_here(window) {
            self.desktop.raise(self.desktop.head_of(window));
        }

        self.lies_below_those_it_lay_below(window);
        self.lies_as_it_did();

        if let Some(typed_into) = typed_into.filter(|_| opened.parent.is_none()) {
            self.desktop.goes_below(window, &[typed_into]);
            self.asks_for_a_look(window);
        }

        self.move_the_dragged_window();
        self.lands_where_it_was_let_go(window);

        match stood {
            Some(stood)
                if stood.placement != placement
                    && matches!(placement, Placement::Floating | Placement::Arranged) =>
            {
                self.put(window, stood.placement);
            }

            _ => self.tell_windows(),
        }

        if stood.is_some_and(|stood| stood.is_put_away) && opened.parent.is_none() {
            self.minimize(window);
        }

        self.has_opened_by_its_rule(window, had_the_keys);
    }

    fn window_it_would_interrupt(&self, window: WindowId) -> Option<WindowId> {
        const AS_LONG_AS_A_THOUGHT: Duration = Duration::from_secs(1);

        let is_typing = self
            .seat
            .wrote_at
            .is_some_and(|wrote_at| self.now.saturating_sub(wrote_at) < AS_LONG_AS_A_THOUGHT);

        if !is_typing || self.has_just_begun_a_program() {
            return None;
        }

        let typed_into = self.desktop.focused()?.id;
        let (own, opened) = (
            self.toplevels.get(&typed_into)?,
            self.toplevels.get(&window)?,
        );
        let client = |surface| Some(self.surfaces.get(&surface)?.raw.client()?.id());

        let is_of_the_same_program =
            own.app_id == opened.app_id || client(own.surface) == client(opened.surface);

        (self.seat.typed_into == Some(own.surface) && !is_of_the_same_program).then_some(typed_into)
    }

    fn stays_about_its_middle(&mut self, window: WindowId, size: Size) -> Option<Point> {
        let before = self.desktop.window(window)?.floating;
        let free = self.screen_below(before).map(|screen| self.free_on(screen));
        let toplevel = self.toplevels.get_mut(&window)?;

        if before.size == size || toplevel.is_of_x11() {
            return None;
        }

        let stood = toplevel
            .stands_about
            .filter(|stood| stood.floating == before)
            .unwrap_or(StandsAbout::of(before));
        let origin = stood.origin_of(size);

        let origin = free
            .filter(|free| free.shared_with(&before) == Some(before))
            .map_or(origin, |free| Point {
                x: origin.x.min(free.right() - size.width).max(free.origin.x),
                y: origin.y.min(free.bottom() - size.height).max(free.origin.y),
            });

        toplevel.stands_about = Some(StandsAbout {
            floating: Rect { origin, size },
            ..stood
        });

        Some(origin)
    }

    pub(super) fn tell_windows(&mut self) {
        self.keep_the_trees();
        self.decide_who_is_seen();
        self.keep_the_switched_true();

        let known: Vec<WindowId> = self
            .toplevels
            .iter()
            .filter(|(_, toplevel)| !toplevel.told.is_empty())
            .map(|(window, _)| *window)
            .collect();

        for window in known {
            self.tell(window);
        }

        self.focus();
        self.tell_the_watchers();
    }

    pub(super) fn put_away_or_bring(&mut self, window: WindowId) {
        let has_the_keys = self.desktop.focused().map(|focused| focused.id) == Some(window)
            && self
                .prompt_that_has_the_keys()
                .is_none_or(|prompt| self.asking.hangs_at_any(prompt));

        if has_the_keys && !self.would_come_out_from_below_another(window) {
            self.minimize(window);
        } else {
            self.close_the_overlay();
            self.bring(window);
            self.turns_away_from_what_waits();
        }
    }

    fn would_come_out_from_below_another(&self, window: WindowId) -> bool {
        let above = |desktop: &Desktop| -> Vec<Window> {
            desktop
                .lowest_first()
                .skip_while(|other| other.id != window)
                .skip(1)
                .copied()
                .collect()
        };
        let mut raised = self.desktop.clone();

        raised.raise(window);

        let still_above = above(&raised);
        let area = self
            .desktop
            .window(window)
            .map(|window| self.area_of_window(window));

        above(&self.desktop).iter().any(|other| {
            self.desktop.is_seen(other)
                && still_above.iter().all(|still| still.id != other.id)
                && area.is_some_and(|area| area.meets(&self.area_of_window(other)))
        })
    }

    pub(super) fn bring(&mut self, window: WindowId) {
        self.leave_the_overview();

        let order = |shell: &Self| -> Vec<WindowId> {
            shell.desktop.lowest_first().map(|known| known.id).collect()
        };
        let had_the_keys = self.desktop.focused().map(|focused| focused.id) == Some(window);
        let before = order(self);

        self.desktop.raise(window);

        if !had_the_keys || order(self) != before {
            self.is_stale = true;
            self.tell_windows();
        }
    }

    pub(super) fn minimize(&mut self, window: WindowId) {
        let window = self.desktop.head_of(window);

        self.let_go_of(window);

        if let Some(known) = self.desktop.window_mut(window) {
            known.is_minimized = true;
            self.is_stale = true;
            self.tell_windows();
        }
    }

    pub fn minimize_the_focused(&mut self) {
        if let Some(window) = self.desktop.focused().map(|window| window.id) {
            self.minimize(window);
        }
    }

    pub fn send_the_focused_behind(&mut self) {
        let Some(head) = self.head_that_is_used() else {
            return;
        };
        let (family, others): (Vec<WindowId>, Vec<WindowId>) = self
            .desktop
            .all_here()
            .map(|window| window.id)
            .partition(|window| self.desktop.head_of(*window) == head);

        for window in family {
            self.desktop.goes_below(window, &others);
        }

        self.is_stale = true;
        self.tell_windows();
    }

    pub fn turn_the_focused(&mut self, placement: Placement) {
        if let Some(window) = self.desktop.focused().map(|window| window.id) {
            self.turn(window, placement);
        }
    }

    pub(super) fn turn(&mut self, window: WindowId, placement: Placement) {
        let Some(known) = self.desktop.window(window) else {
            return;
        };

        if known.placement != placement {
            self.put(window, placement);
        } else if placement == Placement::Fullscreen {
            self.stop_filling(window);
        } else {
            self.put(window, Placement::Floating);
        }

        self.bring(window);
    }

    pub fn keep_the_focused_on_top_or_not(&mut self) {
        let Some(window) = self
            .desktop
            .focused()
            .map(|window| self.desktop.head_of(window.id))
        else {
            return;
        };
        let stays_on_top = self
            .desktop
            .window(window)
            .is_some_and(|window| window.stays_on_top);

        self.stays_on_top(window, !stays_on_top);
    }

    pub(super) fn stays_on_top(&mut self, window: WindowId, stays_on_top: bool) {
        self.desktop.stays_on_top(window, stays_on_top);
        self.is_stale = true;
        self.tell_windows();
    }

    pub(super) fn toggle_on_top(&mut self, window: WindowId) {
        let head = self.desktop.head_of(window);
        let stays_on_top = self
            .desktop
            .window(head)
            .is_some_and(|window| window.stays_on_top);

        self.stays_on_top(head, !stays_on_top);
    }

    pub(super) fn send_behind(&mut self, window: WindowId) {
        self.desktop.send_behind(window);
        self.is_stale = true;
        self.tell_windows();
    }

    pub fn show_the_desk_or_the_windows(&mut self) {
        let seen: Vec<WindowId> = self
            .desktop
            .lowest_first()
            .filter(|window| window.parent.is_none())
            .map(|window| window.id)
            .collect();
        let bared = std::mem::take(&mut self.bared);

        if seen.is_empty() {
            let comes_back = bared
                .into_iter()
                .filter(|window| self.desktop.is_here(*window));
            let order: Vec<(WindowId, bool)> = comes_back.map(|window| (window, false)).collect();

            self.desktop.arrange(order);
        } else {
            for window in &seen {
                self.let_go_of(*window);

                if let Some(known) = self.desktop.window_mut(*window) {
                    known.is_minimized = true;
                }
            }

            self.bared = seen;
        }

        self.is_stale = true;
        self.tell_windows();
    }

    fn call_back_to_its_place(&mut self, window: WindowId) {
        const SOON: Duration = Duration::from_secs(1);
        const OFTEN: usize = 8;

        let now = self.now;
        let Some(toplevel) = self.toplevels.get_mut(&window) else {
            return;
        };

        toplevel
            .left_its_place
            .retain(|at| now.saturating_sub(*at) < SOON);
        toplevel.left_its_place.push(now);

        if toplevel.left_its_place.len() > OFTEN {
            toplevel.left_its_place.clear();
            self.put(window, Placement::Floating);
        } else {
            toplevel.is_to_be_told_again = true;
            self.tell(window);
        }
    }

    pub(super) fn stop_filling(&mut self, window: WindowId) {
        let before = self
            .toplevels
            .get(&window)
            .map(|toplevel| toplevel.before_it_filled)
            .unwrap_or_default();

        self.put(window, before);
    }

    pub(super) fn waits_for_an_owed_picture_until(&self) -> Option<Duration> {
        self.toplevels
            .values()
            .filter_map(|toplevel| toplevel.owes_a_picture_until)
            .min()
    }

    pub(super) fn wait_no_longer_for_owed_pictures(&mut self) {
        let now = self.now;
        let late: Vec<WindowId> = self
            .toplevels
            .iter_mut()
            .filter_map(|(window, toplevel)| {
                toplevel
                    .owes_a_picture_until
                    .take_if(|until| *until <= now)
                    .map(|_| *window)
            })
            .collect();

        for window in late {
            self.tell(window);
        }
    }

    pub(super) fn tell(&mut self, window: WindowId) {
        const PATIENCE: Duration = Duration::from_millis(250);

        if self.is_veiled(window) {
            return;
        }

        let now = self.now;
        let is_arranged = self
            .toplevels
            .get(&window)
            .is_some_and(|toplevel| toplevel.wanted == Placement::Arranged);
        let height_of_a_bar = if is_arranged {
            self.height_of_the_bar_while_arranged(window)
        } else {
            self.height_of_a_bar()
        };
        let known = self.desktop.window_mut(window).copied();
        let screen = match (&known, self.wanted_on(window)) {
            (_, Some(wanted)) => Some(wanted),
            (Some(known), None) => self.screen_below(known.floating),
            (None, None) => self.screen_in_use(),
        };
        let has_a_screen = screen.is_some();
        let (home, free) = screen.map_or_else(Default::default, |screen| {
            (screen.area, self.free_on(screen))
        });
        let split = known.map_or_else(Default::default, |known| self.desktop.split_around(&known));
        let is_focused = self.desktop.looks_used(window);
        let arranged = screen
            .filter(|_| is_arranged)
            .map(|screen| match &known {
                Some(known) => self.area_of_window(known),
                None => self.area_it_will_have(window, screen),
            })
            .map(|area| area.size);
        let serial = self.next_serial();

        self.tell_x11_the_states(window);

        let Some(toplevel) = self.toplevels.get_mut(&window) else {
            return;
        };

        let placement = toplevel.wanted;
        let placed = arranged.or_else(|| placement.area(home, free, split).map(|area| area.size));
        let before = toplevel.told.last().copied();
        let bar = if toplevel.wants_a_bar && placement != Placement::Fullscreen {
            height_of_a_bar
        } else {
            0
        };
        let bounds_before = before.and_then(|before| before.bounds);

        let bounds = (has_a_screen && toplevel.hears_its_bounds())
            .then(|| Size {
                width: free.size.width,
                height: (free.size.height - bar).max(1),
            })
            .or(bounds_before);

        let told = Told {
            serial,
            placement,
            size: placed.or(toplevel.asked).or_else(|| {
                known
                    .filter(|_| toplevel.is_of_x11())
                    .map(|known| known.floating.size)
            }),
            bar,
            bounds,
            is_focused,
            is_resized: toplevel.is_resized,
            is_suspended: toplevel.sight == Sight::Unseen,
        };

        let is_to_be_told_again = std::mem::take(&mut toplevel.is_to_be_told_again);

        if !is_to_be_told_again && before.is_some_and(|before| Told { serial, ..before } == told) {
            return;
        }

        let Voice::Wayland { raw, shell } = &toplevel.voice else {
            toplevel.told.push(told);
            self.x11_is_drawn(window);
            self.configure(window, true);
            return;
        };
        let differs_in_size_alone = before.is_some_and(|before| {
            before.is_resized
                && Told {
                    serial,
                    size: told.size,
                    ..before
                } == told
        });

        if differs_in_size_alone && !is_to_be_told_again && toplevel.owes_a_picture_until.is_some()
        {
            return;
        }

        let is_of_another_size = before.is_some_and(|before| before.size != told.size);

        toplevel.owes_a_picture_until =
            (told.is_resized && is_of_another_size).then(|| now.saturating_add(PATIENCE));

        let size = told
            .size
            .or_else(|| {
                known
                    .filter(|_| !toplevel.has_no_size_of_its_own)
                    .map(|known| known.floating.size)
            })
            .unwrap_or_default();

        if before.is_none() && raw.version() >= CAPABILITIES_SINCE {
            raw.wm_capabilities(packed(
                [
                    WmCapabilities::Maximize,
                    WmCapabilities::Fullscreen,
                    WmCapabilities::Minimize,
                ]
                .map(u32::from),
            ));
        }

        if let Some(bounds) = told.bounds.filter(|_| told.bounds != bounds_before) {
            raw.configure_bounds(bounds.width, bounds.height);
        }

        let touches = |edge| match placement {
            Placement::Tiled(tile) => raw.version() >= TILED_SINCE && tile.touches(edge),
            Placement::Arranged => raw.version() >= TILED_SINCE,
            _ => false,
        };
        let states = [
            (is_focused, State::Activated),
            (toplevel.is_resized, State::Resizing),
            (placement == Placement::Maximized, State::Maximized),
            (placement == Placement::Fullscreen, State::Fullscreen),
            (touches(Edge::Left), State::TiledLeft),
            (touches(Edge::Right), State::TiledRight),
            (touches(Edge::Top), State::TiledTop),
            (touches(Edge::Bottom), State::TiledBottom),
            (told.is_suspended, State::Suspended),
        ];

        let height = if size.height > 0 {
            (size.height - told.bar).max(1)
        } else {
            0
        };

        raw.configure(
            size.width,
            height,
            packed(
                states
                    .into_iter()
                    .filter(|(holds, _)| *holds)
                    .map(|(_, state)| u32::from(state)),
            ),
        );
        shell.configure(serial);
        toplevel.told.push(told);

        let surface = toplevel.surface;

        self.tell_likely_scale(surface);
    }

    pub(super) fn area_of_window(&self, window: &Window) -> Rect {
        self.screen_below(window.floating)
            .map_or(window.floating, |screen| {
                self.desktop
                    .area_of(window, screen.area, self.free_on(screen))
            })
    }

    pub(super) fn as_it_is_shown(&self, window: &Window) -> Window {
        let leaves_room_for_the_panels =
            window.placement == Placement::Fullscreen && self.is_or_was_veiled(window.id);

        let shown_as = self
            .toplevels
            .get(&window.id)
            .and_then(|toplevel| toplevel.shown_as(self.now))
            .or(leaves_room_for_the_panels.then_some(Placement::Maximized));

        Window {
            placement: shown_as.unwrap_or(window.placement),
            ..*window
        }
    }

    pub(super) fn stops_waiting_for_one_that_filled_at(&self) -> Option<Duration> {
        self.toplevels
            .values()
            .flat_map(|toplevel| {
                [
                    (toplevel.stopped_filling, DRAWS_ITSELF_SMALLER_WITHIN),
                    (toplevel.began_filling, DRAWS_ITSELF_TO_FILL_WITHIN),
                ]
            })
            .filter_map(|(since, within)| Some(since? + within))
            .min()
    }

    pub(super) fn stop_waiting_for_those_that_filled(&mut self) {
        for toplevel in self.toplevels.values_mut() {
            let is_over = toplevel.stopped_filling.is_some() && !toplevel.still_fills(self.now);

            let fills_now =
                toplevel.began_filling.is_some() && !toplevel.does_not_fill_yet(self.now);

            if is_over {
                toplevel.stopped_filling = None;
                self.is_stale = true;
            }

            if fills_now {
                toplevel.began_filling = None;
                self.is_stale = true;
            }
        }
    }

    pub const fn opens_windows_on_the_main_screen(&mut self, is_wanted: bool) {
        self.opens_on_the_main_screen = is_wanted;
    }

    pub(super) fn wanted_on(&self, window: WindowId) -> Option<&Screen> {
        let toplevel = self.toplevels.get(&window)?;

        match &toplevel.wanted_on {
            Some(wanted) => self
                .screens
                .iter()
                .find(|screen| screen.shown.name == *wanted),

            None => self.screens.first().filter(|_| {
                self.desktop.window(window).is_none()
                    && (self.opens_on_the_main_screen && toplevel.parent.is_none()
                        || toplevel.was_begun_as_a_game == Some(true)
                        || is_named_like_a_game(&toplevel.app_id))
            }),
        }
    }

    pub(super) fn bring_to_a_screen(&mut self, window: WindowId, screen: String) {
        let area = self.area_of(&screen);
        let Some(area) = area else {
            return;
        };

        match self.desktop.window(window).copied() {
            Some(known) if !area.meets(&known.floating) => self.desktop.lies_at(
                window,
                Rect {
                    origin: area.origin,
                    ..known.floating
                },
            ),

            Some(_) => {}

            None => {
                if let Some(toplevel) = self.toplevels.get_mut(&window) {
                    toplevel.wanted_on = Some(screen);
                }
            }
        }
    }

    pub(super) fn put(&mut self, window: WindowId, placement: Placement) {
        self.let_go_of(window);
        self.lies_now(window, placement);
    }

    pub(super) fn lies_now(&mut self, window: WindowId, placement: Placement) {
        self.lays(window, self.placement_instead_of(window, placement));
        self.tell_windows();
    }

    pub(super) fn lays(&mut self, window: WindowId, placement: Placement) {
        self.x11_is_put(window, placement);

        let Some(toplevel) = self.toplevels.get_mut(&window) else {
            return;
        };

        if placement == Placement::Fullscreen && toplevel.wanted != placement {
            toplevel.before_it_filled = toplevel.wanted;
        }

        if placement == Placement::Fullscreen {
            toplevel.stopped_filling = None;

            if toplevel.wanted != placement {
                toplevel.began_filling = Some(self.now);
            }
        } else if toplevel.wanted == Placement::Fullscreen {
            toplevel.began_filling = None;
            toplevel.stopped_filling = Some(self.now);
        }

        toplevel.wanted = placement;
        toplevel.stays_loose &= placement != Placement::Arranged;
        toplevel.asked = None;
        toplevel.held = None;

        if let Some(known) = self.desktop.window_mut(window) {
            known.placement = placement;
            self.is_stale = true;
        }
    }

    pub(super) fn close(&mut self, window: WindowId) {
        self.leave_the_sessions(window);
        self.family_without(window);

        if let Some(toplevel) = self.toplevels.remove(&window)
            && (toplevel.bar() > 0 || toplevel.has_hung)
        {
            self.forgotten.push(toplevel.frame);
        }

        if self.desktop.close(window).is_some() {
            self.is_stale = true;
            self.tell_windows();
        }
    }
}

fn packed(values: impl IntoIterator<Item = u32>) -> Vec<u8> {
    values.into_iter().flat_map(u32::to_ne_bytes).collect()
}

impl Dispatch<XdgWmBase, ()> for Shell {
    fn destroyed(shell: &mut Self, client: ClientId, raw: &XdgWmBase, (): &()) {
        shell.pulses.part_with(&client, raw);
    }

    fn request(
        shell: &mut Self,
        client: &Client,
        raw: &XdgWmBase,
        request: xdg_wm_base::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        match request {
            xdg_wm_base::Request::CreatePositioner { id } => {
                data.init(id, raw.clone());
            }

            xdg_wm_base::Request::Pong { serial } => {
                shell.has_answered(&Whose::Program(client.id()), serial);
            }

            xdg_wm_base::Request::GetXdgSurface { id, surface } => {
                shell.pulses.meet(client, raw);

                let Some(&known) = surface.data::<SurfaceId>() else {
                    return;
                };
                let made = data.init(id, known);
                let Some(surface) = shell.surfaces.get_mut(&known) else {
                    return;
                };

                if surface.part().is_some() || surface.shell.is_some() {
                    raw.post_error(
                        xdg_wm_base::Error::Role,
                        "the surface is something else already",
                    );
                } else if surface.size().is_some() || surface.pending.attached.is_some() {
                    made.post_error(
                        xdg_surface::Error::UnconfiguredBuffer,
                        "the surface has a picture already",
                    );
                } else {
                    surface.shell = Some(made);
                }
            }

            _ => {}
        }
    }
}

impl Dispatch<XdgSurface, SurfaceId> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        raw: &XdgSurface,
        request: xdg_surface::Request,
        id: &SurfaceId,
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        let role = shell.surfaces.get(id).and_then(|surface| surface.role);

        match request {
            xdg_surface::Request::GetToplevel { id: new } => {
                let window = match role {
                    Some(Role::Toplevel { window }) => window,
                    _ => WindowId(shell.next_number()),
                };
                let made = data.init(new, window);
                let is_free = matches!(role, None | Some(Role::Toplevel { .. }))
                    && !shell.toplevels.contains_key(&window);

                if !is_free {
                    raw.post_error(
                        xdg_surface::Error::AlreadyConstructed,
                        "the surface is something already",
                    );
                    return;
                }

                if let Some(surface) = shell.surfaces.get_mut(id) {
                    surface.role = Some(Role::Toplevel { window });
                }

                let frame = SurfaceId(shell.next_number());

                let voice = Voice::Wayland {
                    raw: made,
                    shell: raw.clone(),
                };

                shell.toplevels.insert(
                    window,
                    Toplevel::new(*id, frame, Placement::Floating, voice),
                );
            }

            xdg_surface::Request::GetPopup {
                id: new,
                parent,
                positioner,
            } => {
                let popup = data.init(new, *id);

                if !matches!(role, None | Some(Role::Popup)) || shell.popup_mut(*id).is_some() {
                    raw.post_error(
                        xdg_surface::Error::AlreadyConstructed,
                        "the surface is something already",
                    );
                    return;
                }

                if let Some(surface) = shell.surfaces.get_mut(id) {
                    surface.role = Some(Role::Popup);
                }

                shell.open_popup(*id, popup, raw.clone(), parent.as_ref(), &positioner);
            }

            xdg_surface::Request::SetWindowGeometry {
                x,
                y,
                width,
                height,
            } => {
                if width <= 0 || height <= 0 {
                    raw.post_error(
                        xdg_surface::Error::InvalidSize,
                        "a window is not without a size",
                    );
                } else if let Some(surface) = shell.surfaces.get_mut(id) {
                    surface.pending.geometry = Some(Rect::new(x, y, width, height));
                }
            }

            xdg_surface::Request::AckConfigure { serial } => {
                let was_told = match role {
                    Some(Role::Toplevel { window }) => shell
                        .toplevels
                        .get_mut(&window)
                        .is_none_or(|toplevel| toplevel.accept(serial)),
                    Some(Role::Popup) => shell
                        .popup_mut(*id)
                        .is_none_or(|popup| popup.accept(serial)),
                    _ => return,
                };

                if !was_told {
                    raw.post_error(
                        xdg_surface::Error::InvalidSerial,
                        "the window was never told that",
                    );
                }
            }

            xdg_surface::Request::Destroy => {
                let is_used = shell.popup_mut(*id).is_some()
                    || matches!(role, Some(Role::Toplevel { window })
                        if shell.toplevels.contains_key(&window));

                if is_used {
                    raw.post_error(
                        xdg_surface::Error::DefunctRoleObject,
                        "what the surface is goes before it",
                    );
                }
            }

            _ => {}
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, _: &XdgSurface, id: &SurfaceId) {
        if let Some(surface) = shell.surfaces.get_mut(id) {
            surface.shell = None;
        }
    }
}

impl Dispatch<XdgToplevel, WindowId> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        _: &XdgToplevel,
        request: xdg_toplevel::Request,
        window: &WindowId,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        match request {
            xdg_toplevel::Request::Move { .. } => shell.begin_to_move(*window),
            xdg_toplevel::Request::Resize { edges, .. } => shell.begin_to_resize(*window, edges),

            xdg_toplevel::Request::SetMinSize { width, height } => {
                if let Some(toplevel) = shell.toplevels.get_mut(window) {
                    toplevel.least = Size { width, height };
                }
            }

            xdg_toplevel::Request::SetMaxSize { width, height } => {
                if let Some(toplevel) = shell.toplevels.get_mut(window) {
                    toplevel.most = Size { width, height };
                }
            }

            xdg_toplevel::Request::SetParent { parent } => {
                let parent = parent.and_then(|parent| parent.data::<WindowId>().copied());

                shell.belongs_to(*window, parent);
            }

            xdg_toplevel::Request::SetTitle { title } => {
                if let Some(toplevel) = shell.toplevels.get_mut(window) {
                    toplevel.title = title;
                    shell.is_stale |= toplevel.wants_a_bar;
                    shell.is_stale |= shell.has_a_switcher();
                    shell.rule(*window);
                    shell.tell_the_watchers();
                }
            }

            xdg_toplevel::Request::SetAppId { app_id } => {
                if let Some(toplevel) = shell.toplevels.get_mut(window) {
                    toplevel.app_id = app_id;
                    shell.is_stale |= toplevel.wants_a_bar;
                    shell.rule(*window);
                    shell.ask_for_icons();
                    shell.tell_the_watchers();
                }
            }

            xdg_toplevel::Request::ShowWindowMenu { x, y, .. } if shell.is_in_use(*window) => {
                let bar = shell.toplevels.get(window).map_or(0, Toplevel::bar);

                shell.show_the_menu_of(
                    *window,
                    Point {
                        x,
                        y: y.saturating_add(bar),
                    },
                );
            }

            xdg_toplevel::Request::SetMinimized => shell.minimize(*window),
            xdg_toplevel::Request::SetMaximized => shell.put(*window, Placement::Maximized),

            xdg_toplevel::Request::SetFullscreen { output } => {
                if let Some(screen) = output.and_then(|output| output.data::<String>().cloned()) {
                    shell.bring_to_a_screen(*window, screen);
                }

                shell.put(*window, Placement::Fullscreen);
            }

            xdg_toplevel::Request::UnsetMaximized => shell.put(*window, Placement::Floating),

            xdg_toplevel::Request::UnsetFullscreen => shell.stop_filling(*window),

            _ => {}
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, _: &XdgToplevel, window: &WindowId) {
        shell.close(*window);
    }
}
