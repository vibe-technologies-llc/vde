use std::{os::fd::AsFd, time::Duration};

use vde_core::{Point, Rect};
use vde_protocol::x11::server::vde_x11_drag_v1::VdeX11DragV1;
use vde_wm::{Order, WindowId};
use wayland_protocols::xdg::toplevel_drag::v1::server::{
    xdg_toplevel_drag_manager_v1::{self, XdgToplevelDragManagerV1},
    xdg_toplevel_drag_v1::{self, XdgToplevelDragV1},
};
use wayland_server::{
    Client, DataInit, Dispatch, DisplayHandle, Resource,
    backend::ClientId,
    protocol::{
        wl_data_device_manager::DndAction,
        wl_data_offer::{self, WlDataOffer},
        wl_data_source::WlDataSource,
        wl_surface::WlSurface,
    },
};

use super::{
    Placed, Shape, Shell,
    carried::{Fading, Lingering},
    clipboard::Source,
    seat::Look,
    surface::{Role, SurfaceId},
};

const ACTS_SINCE: u32 = 3;
const COMES_FORWARD_AFTER: Duration = Duration::from_millis(700);
const SHIFT: u32 = 1;
const CONTROL: u32 = 1 << 2;

#[derive(Clone, Debug)]
pub struct Offered {
    pub source: Source,
    is_dragged: bool,
}

#[derive(Debug)]
pub struct Over {
    pub surface: SurfaceId,
    offers: Vec<WlDataOffer>,
    pub x11: Option<VdeX11DragV1>,
    pub is_accepted: bool,
    pub takes: DndAction,
    pub prefers: DndAction,
    action: DndAction,
}

#[derive(Debug)]
pub struct Drag {
    pub source: Option<WlDataSource>,
    origin: WlSurface,
    pub picture: Option<SurfaceId>,
    pub over: Option<Over>,
    held: Option<Held>,
    pub is_of_x11: bool,
}

#[derive(Clone, Copy, Debug)]
struct Held {
    window: WindowId,
    due: Option<Duration>,
}

#[derive(Clone, Debug)]
struct Attached {
    source: WlDataSource,
    window: WindowId,
    at: Point,
    was: Option<Point>,
}

#[derive(Debug, Default)]
pub struct Dragging {
    attached: Vec<Attached>,
    pub now: Option<Drag>,
    pub order_before_the_press: Option<Order>,
    dropped: Option<(WlDataSource, Over)>,
    carrying: Vec<WlDataSource>,
    let_go: Option<(WlDataSource, Point)>,
    lands: Option<(WindowId, Point)>,
    pub fading: Option<Fading>,
    pub lingering: Option<Lingering>,
}

impl Offered {
    pub const fn copied(source: Source) -> Self {
        Self {
            source,
            is_dragged: false,
        }
    }
}

impl Drag {
    pub const fn for_x11(source: WlDataSource, origin: WlSurface) -> Self {
        Self {
            source: Some(source),
            origin,
            picture: None,
            over: None,
            held: None,
            is_of_x11: true,
        }
    }
}

impl Over {
    const fn on(surface: SurfaceId, offers: Vec<WlDataOffer>) -> Self {
        Self {
            surface,
            offers,
            x11: None,
            is_accepted: false,
            takes: DndAction::None,
            prefers: DndAction::None,
            action: DndAction::None,
        }
    }

    fn may_be_dropped(&self, source: &WlDataSource) -> bool {
        let agrees = |offer: &WlDataOffer| offer.version() >= ACTS_SINCE;
        let is_agreed_on = source.version() >= ACTS_SINCE && self.offers.iter().all(agrees);

        self.is_accepted && (!is_agreed_on || self.action != DndAction::None)
    }
}

impl Shell {
    pub(super) const fn is_dragging(&self) -> bool {
        self.dragging.now.is_some()
    }

    fn dragged_window(&self) -> Option<&Attached> {
        let source = self.dragging.now.as_ref()?.source.as_ref()?;

        self.dragging
            .attached
            .iter()
            .find(|attached| attached.source == *source)
    }

    pub(super) fn is_dragged_itself(&self, surface: SurfaceId) -> bool {
        let drag = self.dragging.now.as_ref();
        let window = self.dragged_window().map(|attached| attached.window);

        drag.is_some_and(|drag| drag.picture == Some(surface))
            || (window.is_some() && self.window_of(surface) == window)
    }

    pub(super) fn move_the_dragged_window(&mut self) {
        let (Some(Attached { window, at, .. }), Some(pointer)) =
            (self.dragged_window().cloned(), self.pointer())
        else {
            return;
        };

        self.put_by_the_pointer(window, pointer.at, at);
    }

    fn put_by_the_pointer(&mut self, window: WindowId, pointer: Point, at: Point) -> bool {
        let inset = self
            .toplevels
            .get(&window)
            .and_then(|toplevel| toplevel.geometry)
            .unwrap_or_default()
            .origin;

        let origin = Point {
            x: pointer.x.saturating_sub(at.x).saturating_add(inset.x),
            y: pointer.y.saturating_sub(at.y).saturating_add(inset.y),
        };

        self.put_at_the_point(window, origin)
    }

    fn put_at_the_point(&mut self, window: WindowId, origin: Point) -> bool {
        let Some(known) = self.desktop.window(window).copied() else {
            return false;
        };

        self.desktop.lies_at(
            window,
            Rect {
                origin,
                ..known.floating
            },
        );
        self.is_stale = true;
        self.tell(window);
        self.look_who_is_seen();
        true
    }

    pub(super) fn lands_where_it_was_let_go(&mut self, window: WindowId) {
        let Some((_, at)) = self.dragging.lands.take_if(|(lands, _)| *lands == window) else {
            return;
        };

        self.dragging.lingering = None;

        let inset = self
            .toplevels
            .get(&window)
            .and_then(|toplevel| toplevel.geometry)
            .unwrap_or_default()
            .origin;

        if self.put_at_the_point(
            window,
            Point {
                x: at.x.saturating_add(inset.x),
                y: at.y.saturating_add(inset.y),
            },
        ) {
            self.keeps_its_bar_in_reach(window);
        }
    }

    fn open_where_it_was_let_go(&mut self, window: WindowId, pointer: Point, at: Point) {
        if self.put_by_the_pointer(window, pointer, at) {
            self.keeps_its_bar_in_reach(window);
        } else {
            let origin = Point {
                x: pointer.x.saturating_sub(at.x),
                y: pointer.y.saturating_sub(at.y),
            };

            self.dragging.lands = Some((window, origin));
        }
    }

    pub(super) fn window_carried(&self) -> Option<WindowId> {
        self.dragged_window().map(|attached| attached.window)
    }

    pub(super) fn is_a_tab_carried(&self) -> bool {
        self.dragging
            .now
            .as_ref()
            .and_then(|drag| drag.source.as_ref())
            .is_some_and(|source| self.dragging.carrying.contains(source))
    }

    fn attach(&mut self, source: &WlDataSource, window: WindowId, at: Point) {
        if let Some((_, pointer)) = self.dragging.let_go.take_if(|(let_go, _)| let_go == source) {
            self.open_where_it_was_let_go(window, pointer, at);
            return;
        }

        let was = self
            .desktop
            .window(window)
            .map(|window| window.floating.origin);

        self.dragging
            .attached
            .retain(|attached| attached.source != *source);
        self.dragging.attached.push(Attached {
            source: source.clone(),
            window,
            at,
            was,
        });

        if self.dragged_window().is_some() {
            self.bring(window);
            self.move_the_dragged_window();
            self.drag_over(0);
        }
    }

    pub(super) fn is_a_dragged_picture(&self, surface: SurfaceId) -> bool {
        self.surfaces.get(&surface).is_some_and(|surface| {
            matches!(surface.role, None | Some(Role::Dragged)) && surface.shell.is_none()
        })
    }

    pub(super) fn begin_to_drag(
        &mut self,
        source: Option<WlDataSource>,
        origin: SurfaceId,
        picture: Option<SurfaceId>,
    ) {
        let origin = self
            .surfaces
            .get(&origin)
            .map(|surface| surface.raw.clone());

        let touched = origin.as_ref().and_then(|origin| {
            let is_of_its_program = |shell: &Self, surface| {
                shell
                    .surfaces
                    .get(&surface)
                    .is_some_and(|surface| surface.raw.id().same_client_as(&origin.id()))
            };

            let touched = self.steer_with_the_finger_on(is_of_its_program);

            self.steer_with_the_pen_on(is_of_its_program);
            touched
        });

        let pressed = touched
            .or(self.seat.pointed_at)
            .and_then(|id| self.surfaces.get(&id));
        let is_held = self.seat.is_pressed()
            && !self.is_dragging()
            && pressed
                .zip(origin.as_ref())
                .is_some_and(|(at, origin)| at.raw.id().same_client_as(&origin.id()));
        let Some(origin) = origin.filter(|_| is_held) else {
            if let Some(source) = source {
                source.cancelled();
            }

            return;
        };

        if let Some(surface) = picture.and_then(|id| self.surfaces.get_mut(&id)) {
            surface.role = Some(Role::Dragged);
        }

        self.dragging.let_go = None;
        self.dragging.lands = None;
        self.dragging.fading = None;
        self.dragging.lingering = None;
        self.dragging.now = Some(Drag {
            source,
            origin,
            picture,
            over: None,
            held: None,
            is_of_x11: false,
        });
        self.slip_back_to_where_it_was();
        self.look_below_the_pointer(0);
        self.seat.look = Look::Shape(Shape::Default);
        self.drag_over(0);
    }

    fn slip_back_to_where_it_was(&mut self) {
        if let Some(order) = self
            .dragging
            .order_before_the_press
            .take()
            .filter(|order| *order != self.desktop.order() && self.window_carried().is_none())
        {
            self.desktop.put_in_order(&order);
            self.is_stale = true;
            self.tell_windows();
        }
    }

    pub(super) fn drag_over(&mut self, time: u32) {
        self.move_the_dragged_window();

        let below = self
            .seat
            .place()
            .and_then(|place| self.below(place))
            .map(|placed| placed.surface)
            .filter(|surface| !self.is_a_tab_of_another_program(*surface));
        let Some(drag) = &self.dragging.now else {
            return;
        };

        self.is_stale |= drag.picture.is_some();

        self.hold_over(below);

        let Some(drag) = &self.dragging.now else {
            return;
        };

        let below = below.filter(|id| {
            drag.source.is_some()
                || self
                    .surfaces
                    .get(id)
                    .is_some_and(|surface| surface.raw.id().same_client_as(&drag.origin.id()))
        });

        if drag.over.as_ref().map(|over| over.surface) != below {
            self.leave_what_is_dragged_over();
            self.enter_what_is_dragged_over(below);
            self.fade_what_is_carried();
        } else if let Some(surface) = below.and_then(|id| self.surfaces.get(&id)) {
            let (x, y) = self.place_within(below);

            for device in self.clipboard.devices_of(&surface.raw) {
                device.motion(time, x, y);
            }

            if let Some(x11) = drag.over.as_ref().and_then(|over| over.x11.as_ref()) {
                self.move_over_an_x11_window(x11, time);
            }
        }
    }

    fn is_a_tab_of_another_program(&self, below: SurfaceId) -> bool {
        const A_TAB: &str = "application/x-vde-tab-";

        let owner = self
            .dragging
            .now
            .as_ref()
            .and_then(|drag| self.clipboard.given(&Source::Data(drag.source.clone()?)))
            .and_then(|given| given.kinds.iter().find_map(|kind| kind.strip_prefix(A_TAB)));

        owner.is_some_and(|owner| {
            self.process_of(below)
                .is_none_or(|process| process.to_string() != owner)
        })
    }

    fn hold_over(&mut self, below: Option<SurfaceId>) {
        let window = below.and_then(|surface| self.window_of(surface));
        let due = self.now.saturating_add(COMES_FORWARD_AFTER);
        let Some(drag) = &mut self.dragging.now else {
            return;
        };

        if drag.held.map(|held| held.window) != window {
            drag.held = window.map(|window| Held {
                window,
                due: Some(due),
            });
        }
    }

    pub(super) fn brings_what_is_held_over_at(&self) -> Option<Duration> {
        self.dragging.now.as_ref()?.held?.due
    }

    pub(super) fn bring_what_is_held_over(&mut self) {
        let now = self.now;
        let held = self
            .dragging
            .now
            .as_mut()
            .and_then(|drag| drag.held.as_mut())
            .filter(|held| held.due.is_some_and(|due| due <= now));

        if let Some(held) = held {
            held.due = None;

            let window = held.window;
            let carried = self.window_carried();

            self.bring(window);

            if let Some(carried) = carried {
                self.bring(carried);
            }
        }
    }

    fn enter_what_is_dragged_over(&mut self, below: Option<SurfaceId>) {
        let serial = self.next_serial();
        let (Some(drag), Some((id, surface))) = (
            &self.dragging.now,
            below.and_then(|id| Some((id, self.surfaces.get(&id)?))),
        ) else {
            return;
        };
        let (x, y) = self.place_within(below);
        let mut offers = Vec::new();

        for device in self.clipboard.devices_of(&surface.raw) {
            let offered = drag.source.clone().map(|source| Offered {
                source: Source::Data(source),
                is_dragged: true,
            });
            let actions = offered
                .as_ref()
                .and_then(|offered| self.clipboard.given(&offered.source))
                .map_or(DndAction::None, |given| given.actions);
            let offer = offered.and_then(|offered| self.data_offer(device, offered));

            if let Some(offer) = offer.as_ref().filter(|offer| offer.version() >= ACTS_SINCE) {
                offer.source_actions(actions);
            }

            device.enter(serial, &surface.raw, x, y, offer.as_ref());
            offers.extend(offer);
        }

        let x11 = drag
            .source
            .as_ref()
            .filter(|_| !drag.is_of_x11)
            .and_then(|source| self.enter_an_x11_window(id, source));

        if let Some(x11) = &x11 {
            self.move_over_an_x11_window(x11, 0);
        }

        if let Some(drag) = &mut self.dragging.now {
            drag.over = Some(Over {
                x11,
                ..Over::on(id, offers)
            });
        }
    }

    fn leave_what_is_dragged_over(&mut self) {
        let Some(drag) = &mut self.dragging.now else {
            return;
        };
        let (Some(over), source) = (drag.over.take(), &drag.source) else {
            return;
        };

        if let Some(surface) = self.surfaces.get(&over.surface) {
            for device in self.clipboard.devices_of(&surface.raw) {
                device.leave();
            }
        }

        if let Some(x11) = &over.x11 {
            x11.leaves();
        }

        if let Some(source) = source {
            source.target(None);

            if source.version() >= ACTS_SINCE {
                source.action(DndAction::None);
            }
        }
    }

    pub(super) fn drop_what_is_dragged(&mut self) {
        let is_taken = self.dragging.now.as_ref().is_some_and(|drag| {
            drag.over.as_ref().is_some_and(|over| {
                drag.source
                    .as_ref()
                    .is_none_or(|source| over.may_be_dropped(source))
            })
        });

        let carrying = self
            .dragging
            .now
            .as_ref()
            .and_then(|drag| drag.source.as_ref())
            .filter(|source| self.dragging.carrying.contains(source))
            .cloned();

        if let Some(source) = &carrying {
            self.dragging.let_go = self.pointer().map(|pointer| (source.clone(), pointer.at));
        }

        if !is_taken {
            let carried = self.window_carried();

            if let Some(source) = &carrying {
                let picture = self.dragging.now.as_ref().and_then(|drag| drag.picture);

                if let Some((picture, pointer)) = picture.zip(self.pointer()) {
                    self.stays_until_its_window_is_there(picture, pointer.at);
                }

                if source.version() >= ACTS_SINCE {
                    source.dnd_drop_performed();
                }
            }

            self.stop_dragging();

            if let Some(window) = carried {
                self.keeps_its_bar_in_reach(window);
            }

            return;
        }

        let carried = self.window_carried();

        let Some(Drag {
            source,
            over: Some(over),
            is_of_x11,
            ..
        }) = self.dragging.now.take()
        else {
            return;
        };

        if let Some(surface) = self.surfaces.get(&over.surface) {
            for device in self.clipboard.devices_of(&surface.raw) {
                device.drop();
            }
        }

        if let Some(x11) = &over.x11 {
            x11.let_go(0);
        }

        let dropped_into = self.window_of(over.surface);

        if let Some(source) = source {
            if source.version() >= ACTS_SINCE {
                source.dnd_drop_performed();
            }

            self.dragging.dropped = Some((source, over));
        }

        if !is_of_x11 {
            self.seat.look = Look::ARROW;
        }

        self.is_stale = true;

        if let Some(window) = dropped_into {
            self.bring(window);
        }

        if let Some(window) = carried {
            self.bring(window);
            self.is_whole_again_unless_it_goes(window);
        }
    }

    pub(super) fn give_up_dragging(&mut self) {
        let carried = self
            .dragged_window()
            .and_then(|attached| Some((attached.window, attached.was?)));

        self.stop_dragging();
        self.dragging.fading = None;

        if let Some((window, was)) = carried {
            self.put_at_the_point(window, was);
        }
    }

    pub(super) fn give_up_what_is_dragged_from(&mut self, surface: SurfaceId) {
        let is_from_it = self.dragging.now.as_ref().is_some_and(|drag| {
            !drag.is_of_x11
                && self
                    .surfaces
                    .get(&surface)
                    .is_some_and(|surface| surface.raw.id().same_client_as(&drag.origin.id()))
        });

        if is_from_it {
            self.give_up_dragging();
        }
    }

    pub(super) fn stop_dragging(&mut self) {
        self.leave_what_is_dragged_over();

        if let Some(drag) = self.dragging.now.take() {
            if let Some(source) = drag.source {
                source.cancelled();
            }

            if !drag.is_of_x11 {
                self.seat.look = Look::ARROW;
            }

            self.is_stale = true;
            self.look_below_the_pointer(0);
        }
    }

    pub(super) fn is_dragged_no_more(&mut self, gone: &Source) {
        let is_gone = |source: &WlDataSource| Source::Data(source.clone()) == *gone;

        self.dragging.dropped.take_if(|(source, _)| is_gone(source));
        self.dragging.let_go.take_if(|(source, _)| is_gone(source));
        self.dragging.carrying.retain(|source| !is_gone(source));
        self.dragging
            .attached
            .retain(|attached| !is_gone(&attached.source));

        let is_dragged = self
            .dragging
            .now
            .as_ref()
            .and_then(|drag| drag.source.as_ref())
            .is_some_and(is_gone);

        if is_dragged {
            self.stop_dragging();
        }
    }

    pub(super) fn drags_without(&mut self, gone: SurfaceId) {
        self.dragging
            .lingering
            .take_if(|lingering| lingering.picture == gone);

        if let Some(drag) = &mut self.dragging.now {
            drag.over.take_if(|over| over.surface == gone);
            drag.picture.take_if(|picture| *picture == gone);

            if drag.source.is_none() && !drag.origin.is_alive() {
                self.stop_dragging();
            }
        }
    }

    pub(super) fn what_is_dragged(&self) -> Option<SurfaceId> {
        self.picture_that_hangs().map(|(picture, _)| picture)
    }

    fn picture_that_hangs(&self) -> Option<(SurfaceId, Point)> {
        if let Some(drag) = &self.dragging.now {
            return drag.picture.zip(self.pointer().map(|pointer| pointer.at));
        }

        self.dragging
            .lingering
            .map(|lingering| (lingering.picture, lingering.at))
    }

    pub(super) fn place_what_is_dragged(&self, placed: &mut Vec<Placed>) {
        let Some((picture, at)) = self.picture_that_hangs() else {
            return;
        };
        let from = self
            .surfaces
            .get(&picture)
            .map_or_else(Point::default, |surface| surface.moved);
        let before = placed.len();

        self.place(
            picture,
            Point {
                x: at.x.saturating_add(from.x),
                y: at.y.saturating_add(from.y),
            },
            placed,
        );

        let seen_through = self.seen_through(None);

        for placed in &mut placed[before..] {
            placed.opacity *= seen_through;
        }
    }

    pub(super) fn agree_on_an_action(&mut self) {
        let pressed = self.seat.modifiers();
        let Some(Drag {
            source: Some(source),
            over: Some(over),
            is_of_x11,
            ..
        }) = &mut self.dragging.now
        else {
            return;
        };
        let given = self
            .clipboard
            .given(&Source::Data(source.clone()))
            .map_or(DndAction::None, |given| given.actions);

        let common = given & over.takes;

        let action = chosen(common, over.prefers, pressed);

        if action == over.action {
            return;
        }

        over.action = action;

        if !*is_of_x11 {
            self.seat.look = Look::Shape(if action == DndAction::Copy {
                Shape::Copy
            } else {
                Shape::Default
            });
        }

        self.has_the_pointer_moved = true;

        for offer in &over.offers {
            if offer.version() >= ACTS_SINCE {
                offer.action(action);
            }
        }

        if source.version() >= ACTS_SINCE {
            source.action(action);
        }
    }

    pub(super) fn suggest_an_action_to_x11(&self) {
        let x11 = self.dragging.now.as_ref().and_then(|drag| {
            let given = self
                .clipboard
                .given(&Source::Data(drag.source.clone()?))?
                .actions;

            Some((drag.over.as_ref()?.x11.as_ref()?, given))
        });

        if let Some((x11, given)) = x11 {
            x11.suggests(self.suggested(given).bits());
            self.move_over_an_x11_window(x11, 0);
        }
    }

    pub(super) fn x11_is_done_with(&mut self, x11: &VdeX11DragV1, action: Option<DndAction>) {
        let dropped = self
            .dragging
            .dropped
            .take_if(|(_, over)| over.x11.as_ref() == Some(x11));

        let Some((source, over)) = dropped.filter(|(source, _)| source.version() >= ACTS_SINCE)
        else {
            return;
        };

        match action.filter(|action| !action.is_empty()) {
            Some(action) => {
                if action != over.action {
                    source.action(action);
                }

                source.dnd_finished();
            }

            None => source.cancelled(),
        }
    }

    fn over_of(&mut self, offer: &WlDataOffer) -> Option<(&WlDataSource, &mut Over)> {
        let drag = self.dragging.now.as_mut()?;
        let over = drag.over.as_mut()?;

        over.offers
            .contains(offer)
            .then_some((drag.source.as_ref()?, over))
    }
}

pub(super) fn chosen(common: DndAction, prefers: DndAction, pressed: u32) -> DndAction {
    let wanted = match pressed & (SHIFT | CONTROL) {
        SHIFT => DndAction::Move,
        CONTROL => DndAction::Copy,
        _ => prefers,
    };

    [
        wanted,
        prefers,
        DndAction::Copy,
        DndAction::Move,
        DndAction::Ask,
    ]
    .into_iter()
    .find(|action| *action != DndAction::None && common.contains(*action))
    .unwrap_or(DndAction::None)
}

impl Dispatch<WlDataOffer, Offered> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        offer: &WlDataOffer,
        request: wl_data_offer::Request,
        offered: &Offered,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        match request {
            wl_data_offer::Request::Receive { mime_type, fd } => {
                shell.is_asked_for(&offered.source);
                offered.source.send(mime_type, fd.as_fd());
            }

            wl_data_offer::Request::Accept { mime_type, .. } => {
                if let Some((source, over)) = shell.over_of(offer) {
                    over.is_accepted = mime_type.is_some();
                    source.target(mime_type);
                    shell.fade_what_is_carried();
                }
            }

            wl_data_offer::Request::SetActions {
                dnd_actions,
                preferred_action,
            } => {
                let (Ok(takes), Ok(prefers)) =
                    (dnd_actions.into_result(), preferred_action.into_result())
                else {
                    offer.post_error(
                        wl_data_offer::Error::InvalidActionMask,
                        "there is no such action",
                    );
                    return;
                };

                if let Some((_, over)) = shell.over_of(offer) {
                    over.takes = takes;
                    over.prefers = prefers;
                    shell.agree_on_an_action();
                }
            }

            wl_data_offer::Request::Finish => {
                let dropped = shell
                    .dragging
                    .dropped
                    .take_if(|(_, over)| over.offers.contains(offer));

                match dropped {
                    Some((source, _)) if source.version() >= ACTS_SINCE => source.dnd_finished(),
                    Some(_) => {}

                    None if !offered.source.is_there() => {}

                    None => {
                        offer.post_error(wl_data_offer::Error::InvalidFinish, "nothing was dropped")
                    }
                }
            }

            _ => {}
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, offer: &WlDataOffer, offered: &Offered) {
        if !offered.is_dragged {
            return;
        }

        let dropped = shell
            .dragging
            .dropped
            .take_if(|(_, over)| over.offers.contains(offer));

        match dropped {
            Some((source, _)) if source.version() < ACTS_SINCE => {}
            Some((source, _)) if offer.version() < ACTS_SINCE => source.dnd_finished(),
            Some((source, _)) => source.cancelled(),
            None => {}
        }
    }
}

impl Dispatch<XdgToplevelDragManagerV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        _: &XdgToplevelDragManagerV1,
        request: xdg_toplevel_drag_manager_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        if let xdg_toplevel_drag_manager_v1::Request::GetXdgToplevelDrag { id, data_source } =
            request
        {
            shell.dragging.carrying.push(data_source.clone());
            data.init(id, data_source);
        }
    }
}

impl Dispatch<XdgToplevelDragV1, WlDataSource> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        raw: &XdgToplevelDragV1,
        request: xdg_toplevel_drag_v1::Request,
        source: &WlDataSource,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        match request {
            xdg_toplevel_drag_v1::Request::Attach {
                toplevel,
                x_offset: x,
                y_offset: y,
            } => {
                if let Some(window) = toplevel.data::<WindowId>() {
                    shell.attach(source, *window, Point { x, y });
                }
            }

            xdg_toplevel_drag_v1::Request::Destroy => {
                let is_ongoing = shell
                    .dragging
                    .now
                    .as_ref()
                    .is_some_and(|drag| drag.source.as_ref() == Some(source));

                if is_ongoing {
                    raw.post_error(
                        xdg_toplevel_drag_v1::Error::OngoingDrag,
                        "the window is dragged still",
                    );
                }
            }

            _ => {}
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, _: &XdgToplevelDragV1, source: &WlDataSource) {
        shell
            .dragging
            .carrying
            .retain(|carrying| carrying != source);
        shell
            .dragging
            .let_go
            .take_if(|(let_go, _)| let_go == source);
        shell
            .dragging
            .attached
            .retain(|attached| attached.source != *source);
    }
}

#[cfg(test)]
mod tests {
    use wayland_server::protocol::wl_data_device_manager::DndAction;

    use super::{CONTROL, SHIFT, chosen};

    #[test]
    fn the_keys_choose_what_becomes_of_what_is_dragged_if_both_sides_can_do_it() {
        let both = DndAction::Copy | DndAction::Move;

        assert_eq!(chosen(both, DndAction::Move, 0), DndAction::Move);
        assert_eq!(chosen(both, DndAction::Move, CONTROL), DndAction::Copy);
        assert_eq!(chosen(both, DndAction::Copy, SHIFT), DndAction::Move);
        assert_eq!(
            chosen(DndAction::Copy, DndAction::Move, SHIFT),
            DndAction::Copy
        );
        assert_eq!(
            chosen(DndAction::None, DndAction::Move, SHIFT),
            DndAction::None
        );
    }
}
