use std::time::Duration;

use vde_core::{Point, Rect};
use wayland_protocols::wp::{
    pointer_constraints::zv1::server::{
        zwp_confined_pointer_v1::{self, ZwpConfinedPointerV1},
        zwp_locked_pointer_v1::{self, ZwpLockedPointerV1},
        zwp_pointer_constraints_v1::{self, Lifetime, ZwpPointerConstraintsV1},
    },
    pointer_warp::v1::server::wp_pointer_warp_v1::{self, WpPointerWarpV1},
    relative_pointer::zv1::server::{
        zwp_relative_pointer_manager_v1::{self, ZwpRelativePointerManagerV1},
        zwp_relative_pointer_v1::{self, ZwpRelativePointerV1},
    },
};
use wayland_protocols_wlr::virtual_pointer::v1::server::{
    zwlr_virtual_pointer_manager_v1::{self, ZwlrVirtualPointerManagerV1},
    zwlr_virtual_pointer_v1::{self, ZwlrVirtualPointerV1},
};
use wayland_server::{
    Client, DataInit, Dispatch, DisplayHandle, Resource, WEnum,
    backend::ClientId,
    protocol::{
        wl_pointer::{Axis, AxisSource, ButtonState},
        wl_region::WlRegion,
        wl_surface::WlSurface,
    },
};

use super::{
    Shell,
    seat::{FINE_SINCE, FRAMED_SINCE, Look, finish, tell_the_direction},
    surface::{Region, SurfaceId},
};

const MOST_BUTTONS: usize = 16;
const MOST_AXES: usize = 32;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Holder {
    Locks(ZwpLockedPointerV1),
    Confines(ZwpConfinedPointerV1),
}

#[derive(Debug)]
struct Hold {
    by: Holder,
    surface: SurfaceId,
    within: Option<Region>,
    returns: bool,
    is_active: bool,
    is_over: bool,
    left_at: Option<(f64, f64)>,
}

#[derive(Clone, Copy, Debug)]
struct Asked {
    surface: SurfaceId,
    at: (f64, f64),
    until: Duration,
}

#[derive(Clone, Copy, Debug)]
struct AxisStep {
    time: u32,
    axis: Axis,
    value: f64,
    discrete: Option<i32>,
}

#[derive(Debug)]
struct VirtualPointer {
    raw: ZwlrVirtualPointerV1,
    output: Option<String>,
    pressed: Vec<u16>,
    axis_source: Option<AxisSource>,
    axes: Vec<AxisStep>,
    stops: Vec<(u32, Axis)>,
}

#[derive(Debug, Default)]
pub struct Pointers {
    relatives: Vec<ZwpRelativePointerV1>,
    holds: Vec<Hold>,
    asked: Option<Asked>,
    virtuals: Vec<VirtualPointer>,
}

impl Holder {
    fn begins(&self) {
        match self {
            Self::Locks(raw) => raw.locked(),
            Self::Confines(raw) => raw.confined(),
        }
    }

    fn ends(&self) {
        match self {
            Self::Locks(raw) => raw.unlocked(),
            Self::Confines(raw) => raw.unconfined(),
        }
    }

    fn client(&self) -> Option<Client> {
        match self {
            Self::Locks(raw) => raw.client(),
            Self::Confines(raw) => raw.client(),
        }
    }
}

impl Hold {
    const fn locks(&self) -> bool {
        matches!(self.by, Holder::Locks(_))
    }

    const fn may_begin(&self) -> bool {
        !self.is_active && !self.is_over
    }

    fn holds(&self, (x, y): (f64, f64)) -> bool {
        self.within.as_ref().is_none_or(|region| {
            region.holds(Point {
                x: x.floor() as i32,
                y: y.floor() as i32,
            })
        })
    }
}

impl Shell {
    pub(super) fn moves_by(&self, (right, down): (f64, f64), bare: (f64, f64), at: Duration) {
        let pointed_at = self
            .seat
            .pointed_at
            .filter(|_| self.pointers.asked.is_none())
            .filter(|surface| !self.is_slow_to_answer(*surface));
        let Some(surface) = pointed_at.and_then(|id| self.surfaces.get(&id)) else {
            return;
        };
        let at = at.as_micros() as u64;
        let (right, down) = surface.density.exactly_in_pixels((right, down));

        for relative in &self.pointers.relatives {
            if relative.id().same_client_as(&surface.raw.id()) {
                relative.relative_motion((at >> 32) as u32, at as u32, right, down, bare.0, bare.1);
            }
        }
    }

    pub fn is_the_pointer_held(&self) -> bool {
        self.pointers.holds.iter().any(|hold| hold.is_active)
    }

    pub(super) fn is_the_pointer_locked(&self) -> bool {
        self.pointers
            .holds
            .iter()
            .any(|hold| hold.is_active && hold.locks())
    }

    pub(super) fn what_locks_the_pointer(&self) -> Option<SurfaceId> {
        self.locks_of_who_has_the_keys()
            .find(|hold| {
                self.where_is(hold.surface).is_some_and(|area| {
                    hold.is_active
                        || self.is_the_pointer_in(area)
                            && hold.holds(self.place_within(Some(hold.surface)))
                })
            })
            .map(|hold| hold.surface)
            .or_else(|| self.pointers.asked.map(|asked| asked.surface))
    }

    fn locks_of_who_has_the_keys(&self) -> impl Iterator<Item = &Hold> {
        self.pointers
            .holds
            .iter()
            .filter(|hold| hold.locks() && !hold.is_over && self.is_typed_into_beside(hold.surface))
    }

    fn is_the_pointer_in(&self, area: Rect) -> bool {
        self.pointer().is_some_and(|pointer| area.holds(pointer.at))
    }

    pub(super) fn is_hidden_by_who_may_not_lock_it(&self) -> bool {
        self.seat.look == Look::Nothing
            && self.pointers.holds.iter().any(|hold| {
                hold.locks()
                    && self.seat.pointed_at == Some(hold.surface)
                    && !self.is_typed_into_beside(hold.surface)
            })
    }

    fn is_typed_into_beside(&self, surface: SurfaceId) -> bool {
        self.seat
            .typed_into
            .is_some_and(|typed_into| self.root_of(typed_into) == self.root_of(surface))
    }

    pub(super) fn give_the_pointer_to_who_has_the_keys(&mut self) {
        self.ask_the_x_server_whether_it_locks();
        self.give_the_pointer_to_who_locks_it();
    }

    pub(super) fn give_the_pointer_to_who_locks_it(&mut self) {
        self.bring_the_pointer_to_who_locks_it();

        if self
            .what_locks_the_pointer()
            .is_some_and(|locker| self.seat.pointed_at != Some(locker))
        {
            self.look_below_the_pointer(0);
        }

        self.hold_the_pointer();
    }

    fn bring_the_pointer_to_who_locks_it(&mut self) {
        let area = self
            .locks_of_who_has_the_keys()
            .find_map(|hold| self.where_is(hold.surface))
            .filter(|_| !self.seat.is_pressed() && self.pointer().is_some());
        let Some(area) = area.filter(|area| !self.is_the_pointer_in(*area)) else {
            return;
        };

        self.seat.put(middle_of(area));
        self.has_the_pointer_moved = true;
        self.is_stale = true;
    }

    fn ask_the_x_server_whether_it_locks(&mut self) {
        const PATIENCE: Duration = Duration::from_millis(50);

        let until = self.now + PATIENCE;

        self.pointers.asked = self
            .pointers
            .holds
            .iter()
            .filter(|hold| !hold.locks() && hold.may_begin() && !self.seat.is_pressed())
            .filter(|hold| self.seat.pointed_at != Some(hold.surface))
            .filter(|hold| self.is_typed_into_beside(hold.surface))
            .filter(|hold| {
                self.surfaces
                    .get(&hold.surface)
                    .is_some_and(|surface| self.x11.is_of_the_server(&surface.raw))
            })
            .find_map(|hold| {
                let area = self.where_is(hold.surface)?;

                Some(Asked {
                    surface: hold.surface,
                    at: self
                        .seat
                        .place()
                        .filter(|_| self.is_the_pointer_in(area))
                        .unwrap_or_else(|| middle_of(area)),
                    until,
                })
            });
    }

    pub(super) fn asks_the_x_server_until(&self) -> Option<Duration> {
        self.pointers.asked.map(|asked| asked.until)
    }

    pub(super) fn ask_the_x_server_no_longer_when_due(&mut self) {
        let now = self.now;

        if self
            .pointers
            .asked
            .take_if(|asked| asked.until <= now)
            .is_some()
        {
            self.look_below_the_pointer(0);
        }
    }

    pub(super) const fn ask_the_x_server_no_longer(&mut self) {
        self.pointers.asked = None;
    }

    pub(super) fn place_told_to(&self, surface: Option<SurfaceId>) -> (f64, f64) {
        self.pointers
            .asked
            .filter(|asked| surface == Some(asked.surface))
            .map(|asked| asked.at)
            .or_else(|| self.seat.place())
            .unwrap_or_default()
    }

    pub(super) fn frame_the_pointers(&self) {
        if let Some(surface) = self.seat.pointed_at.and_then(|id| self.surfaces.get(&id)) {
            self.pointers_of(&surface.raw).for_each(finish);
        }
    }

    pub(super) fn confined(&self, from: (f64, f64), to: (f64, f64)) -> (f64, f64) {
        let hold = self
            .pointers
            .holds
            .iter()
            .find(|hold| hold.is_active && !hold.locks());
        let Some((hold, area)) = hold.and_then(|hold| Some((hold, self.where_is(hold.surface)?)))
        else {
            return to;
        };
        let origin = (f64::from(area.origin.x), f64::from(area.origin.y));
        let inside = kept_within(area, to);
        let density = self.density_of(Some(hold.surface));

        [inside, (inside.0, from.1), (from.0, inside.1)]
            .into_iter()
            .find(|(x, y)| hold.holds(density.exactly_in_pixels((x - origin.0, y - origin.1))))
            .unwrap_or(from)
    }

    pub(super) fn hold_the_pointer(&mut self) {
        if self.pointers.holds.is_empty() {
            return;
        }

        let mut holds = std::mem::take(&mut self.pointers.holds);
        let pointed_at = self.seat.pointed_at;
        let place = self.place_within(pointed_at);
        let asked = self.pointers.asked.map(|asked| asked.surface);
        let mut left_at = None;

        for hold in &mut holds {
            let is_only_asked = !hold.locks() && asked == Some(hold.surface);
            let is_wanted = pointed_at == Some(hold.surface)
                && !is_only_asked
                && self.is_typed_into_beside(hold.surface);

            if hold.is_active && !is_wanted {
                hold.is_active = false;
                hold.is_over = !hold.returns;
                hold.by.ends();
                left_at = hold.left_at.map(|at| (hold.surface, at));
            } else if is_wanted && hold.may_begin() && hold.holds(place) {
                hold.is_active = true;
                hold.by.begins();

                if hold.locks() {
                    self.pointers.asked = None;
                    self.has_locked_the_pointer(hold.surface);
                }
            }
        }

        self.pointers.holds = holds;

        if let Some((surface, at)) = left_at {
            self.put_the_pointer(surface, at);
        }
    }

    pub(super) fn take_back_the_pointer(&mut self) {
        let holds = std::mem::take(&mut self.pointers.holds);
        let (kept, refused): (Vec<Hold>, Vec<Hold>) = holds.into_iter().partition(|hold| {
            hold.by
                .client()
                .is_some_and(|client| self.lets::<ZwpPointerConstraintsV1>(&client))
        });

        self.pointers.holds = kept;

        for gone in refused {
            if gone.is_active {
                gone.by.ends();
            }
        }
    }

    pub(super) fn take_back_the_virtual_pointers(&mut self) {
        let virtuals = std::mem::take(&mut self.pointers.virtuals);
        let (kept, refused): (Vec<VirtualPointer>, Vec<VirtualPointer>) = virtuals
            .into_iter()
            .partition(|known| self.still_lets::<ZwlrVirtualPointerManagerV1>(&known.raw));

        self.pointers.virtuals = kept;

        for gone in refused {
            self.let_go_of_the_buttons(gone.pressed);
        }
    }

    fn let_go_of_the_buttons(&mut self, pressed: Vec<u16>) {
        if !self.is_locked() {
            for code in pressed {
                self.click(code, false, 0);
            }
        }
    }

    pub(super) fn clear_virtual_pointers(&mut self) {
        for virtual_pointer in &mut self.pointers.virtuals {
            virtual_pointer.pressed.clear();
            virtual_pointer.axis_source = None;
            virtual_pointer.axes.clear();
            virtual_pointer.stops.clear();
        }
    }

    pub(super) fn whole_desk(&self) -> Option<Rect> {
        let first = self.screens.first()?.area;

        let (left, top, right, bottom) = self.screens.iter().fold(
            (
                first.origin.x,
                first.origin.y,
                first.right(),
                first.bottom(),
            ),
            |(left, top, right, bottom), screen| {
                (
                    left.min(screen.area.origin.x),
                    top.min(screen.area.origin.y),
                    right.max(screen.area.right()),
                    bottom.max(screen.area.bottom()),
                )
            },
        );

        Some(Rect::new(
            left,
            top,
            right.saturating_sub(left),
            bottom.saturating_sub(top),
        ))
    }

    fn send_virtual_axes(
        &self,
        source: Option<AxisSource>,
        axes: &[AxisStep],
        stops: &[(u32, Axis)],
    ) {
        const A_NOTCH: i32 = 120;

        let Some(surface) = self.seat.pointed_at.and_then(|id| self.surfaces.get(&id)) else {
            return;
        };

        for pointer in self.pointers_of(&surface.raw) {
            if let Some(source) = source
                && pointer.version() >= FRAMED_SINCE
            {
                pointer.axis_source(source);
            }

            for step in axes {
                if let Some(discrete) = step.discrete
                    && discrete != 0
                {
                    if pointer.version() >= FINE_SINCE {
                        pointer.axis_value120(step.axis, discrete.saturating_mul(A_NOTCH));
                    } else if pointer.version() >= FRAMED_SINCE {
                        pointer.axis_discrete(step.axis, discrete);
                    }
                }

                tell_the_direction(pointer, step.axis, false);
                pointer.axis(step.time, step.axis, step.value);
            }

            if pointer.version() >= FRAMED_SINCE {
                for &(time, axis) in stops {
                    pointer.axis_stop(time, axis);
                }
            }

            finish(pointer);
        }
    }

    fn put_the_pointer(&mut self, surface: SurfaceId, at: (f64, f64)) {
        let Some(area) = self.where_is(surface) else {
            return;
        };
        let (x, y) = self.density_of(Some(surface)).exactly_in_lengths(at);

        let is_on_it = x >= 0.0
            && y >= 0.0
            && x < f64::from(area.size.width)
            && y < f64::from(area.size.height);

        if is_on_it {
            self.seat
                .put((f64::from(area.origin.x) + x, f64::from(area.origin.y) + y));
            self.has_the_pointer_moved = true;
            self.is_stale = true;
        }
    }

    fn where_is(&self, surface: SurfaceId) -> Option<Rect> {
        self.placed_as(surface).map(|placed| placed.area)
    }

    pub(super) fn holds_without(&mut self, gone: SurfaceId) {
        self.pointers.holds.retain(|hold| hold.surface != gone);
        self.pointers.asked.take_if(|asked| asked.surface == gone);
    }

    fn region_of(&self, region: Option<&WlRegion>) -> Option<Region> {
        region.map(|region| self.regions.get(region).cloned().unwrap_or_default())
    }

    fn is_held_already(&self, surface: SurfaceId) -> bool {
        self.pointers
            .holds
            .iter()
            .any(|hold| hold.surface == surface && !hold.is_over)
    }

    fn hold_by(
        &mut self,
        by: Holder,
        surface: Option<SurfaceId>,
        region: Option<&WlRegion>,
        lifetime: WEnum<Lifetime>,
    ) {
        let Some(surface) = surface else {
            return;
        };

        self.pointers.holds.push(Hold {
            by,
            surface,
            within: self.region_of(region),
            returns: lifetime == WEnum::Value(Lifetime::Persistent),
            is_active: false,
            is_over: false,
            left_at: None,
        });
        self.give_the_pointer_to_who_has_the_keys();
    }

    fn held_by(&mut self, by: &Holder) -> Option<&mut Hold> {
        self.pointers.holds.iter_mut().find(|hold| hold.by == *by)
    }

    fn let_go_by(&mut self, by: &Holder) {
        let Some(at) = self.pointers.holds.iter().position(|hold| hold.by == *by) else {
            return;
        };
        let hold = self.pointers.holds.remove(at);

        if let Some(at) = hold.left_at.filter(|_| hold.is_active) {
            self.put_the_pointer(hold.surface, at);
        }
    }
}

impl Dispatch<ZwpPointerConstraintsV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        client: &Client,
        constraints: &ZwpPointerConstraintsV1,
        request: zwp_pointer_constraints_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        let (by, surface, region, lifetime) = match request {
            zwp_pointer_constraints_v1::Request::LockPointer {
                id,
                surface,
                region,
                lifetime,
                ..
            } => (
                Holder::Locks(data.init(id, ())),
                id_of(&surface),
                region,
                lifetime,
            ),

            zwp_pointer_constraints_v1::Request::ConfinePointer {
                id,
                surface,
                region,
                lifetime,
                ..
            } => (
                Holder::Confines(data.init(id, ())),
                id_of(&surface),
                region,
                lifetime,
            ),

            _ => return,
        };

        if surface.is_some_and(|surface| shell.is_held_already(surface)) {
            constraints.post_error(
                zwp_pointer_constraints_v1::Error::AlreadyConstrained,
                "the pointer is held there already",
            );
        } else if shell.lets::<ZwpPointerConstraintsV1>(client) {
            shell.hold_by(by, surface, region.as_ref(), lifetime);
        }
    }
}

impl Dispatch<ZwpLockedPointerV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        raw: &ZwpLockedPointerV1,
        request: zwp_locked_pointer_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let by = Holder::Locks(raw.clone());

        match request {
            zwp_locked_pointer_v1::Request::SetCursorPositionHint {
                surface_x,
                surface_y,
            } => {
                if let Some(hold) = shell.held_by(&by) {
                    hold.left_at = Some((surface_x, surface_y));
                }
            }

            zwp_locked_pointer_v1::Request::SetRegion { region } => {
                let within = shell.region_of(region.as_ref());

                if let Some(hold) = shell.held_by(&by) {
                    hold.within = within;
                    shell.hold_the_pointer();
                }
            }

            _ => {}
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &ZwpLockedPointerV1, (): &()) {
        shell.let_go_by(&Holder::Locks(raw.clone()));
    }
}

impl Dispatch<ZwpConfinedPointerV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        raw: &ZwpConfinedPointerV1,
        request: zwp_confined_pointer_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if let zwp_confined_pointer_v1::Request::SetRegion { region } = request {
            let within = shell.region_of(region.as_ref());

            if let Some(hold) = shell.held_by(&Holder::Confines(raw.clone())) {
                hold.within = within;
                shell.hold_the_pointer();
            }
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &ZwpConfinedPointerV1, (): &()) {
        shell.let_go_by(&Holder::Confines(raw.clone()));
    }
}

impl Dispatch<ZwpRelativePointerManagerV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        _: &ZwpRelativePointerManagerV1,
        request: zwp_relative_pointer_manager_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        if let zwp_relative_pointer_manager_v1::Request::GetRelativePointer { id, .. } = request {
            shell.pointers.relatives.push(data.init(id, ()));
        }
    }
}

impl Dispatch<ZwpRelativePointerV1, ()> for Shell {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ZwpRelativePointerV1,
        _: zwp_relative_pointer_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &ZwpRelativePointerV1, (): &()) {
        shell.pointers.relatives.retain(|known| known != raw);
    }
}

impl Dispatch<WpPointerWarpV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        _: &WpPointerWarpV1,
        request: wp_pointer_warp_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if let wp_pointer_warp_v1::Request::WarpPointer { surface, x, y, .. } = request
            && let Some(id) = id_of(&surface)
            && shell.seat.pointed_at == Some(id)
            && !shell.is_the_pointer_locked()
        {
            shell.put_the_pointer(id, (x, y));
            shell.point_where_it_is();
        }
    }
}

impl Dispatch<ZwlrVirtualPointerManagerV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        client: &Client,
        _: &ZwlrVirtualPointerManagerV1,
        request: zwlr_virtual_pointer_manager_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        let (id, output) = match request {
            zwlr_virtual_pointer_manager_v1::Request::CreateVirtualPointer { id, .. } => (id, None),

            zwlr_virtual_pointer_manager_v1::Request::CreateVirtualPointerWithOutput {
                output,
                id,
                ..
            } => (
                id,
                output.and_then(|output| output.data::<String>().cloned()),
            ),

            _ => return,
        };

        let raw = data.init(id, ());

        if !shell.gives::<ZwlrVirtualPointerManagerV1>(client) {
            return;
        }

        shell.pointers.virtuals.push(VirtualPointer {
            raw,
            output,
            pressed: Vec::new(),
            axis_source: None,
            axes: Vec::new(),
            stops: Vec::new(),
        });
    }
}

impl Dispatch<ZwlrVirtualPointerV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        client: &Client,
        raw: &ZwlrVirtualPointerV1,
        request: zwlr_virtual_pointer_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if !shell.lets::<ZwlrVirtualPointerManagerV1>(client) || shell.is_asking() {
            return;
        }

        match request {
            zwlr_virtual_pointer_v1::Request::Motion { time, dx, dy } => {
                if shell.is_locked() || !dx.is_finite() || !dy.is_finite() {
                    return;
                }

                shell.show_the_pointer();
                shell.someone_is_here(shell.now);
                shell.move_by((dx, dy), (dx, dy), Duration::from_millis(u64::from(time)));
            }

            zwlr_virtual_pointer_v1::Request::MotionAbsolute {
                time,
                x,
                y,
                x_extent,
                y_extent,
            } => {
                if shell.is_locked() || x_extent == 0 || y_extent == 0 {
                    return;
                }

                let output = shell
                    .pointers
                    .virtuals
                    .iter()
                    .find(|known| known.raw == *raw)
                    .and_then(|known| known.output.clone());
                let area = match output {
                    Some(name) => shell.area_of(&name),
                    None => shell.whole_desk(),
                };
                let Some(area) = area else {
                    return;
                };
                let across = f64::from(x.min(x_extent)) / f64::from(x_extent);
                let down = f64::from(y.min(y_extent)) / f64::from(y_extent);

                shell.show_the_pointer();
                shell.someone_is_here(shell.now);
                shell.point_at_absolute(area, (across, down), time);
            }

            zwlr_virtual_pointer_v1::Request::Button {
                time,
                button,
                state,
            } => {
                if shell.is_locked() {
                    return;
                }

                let Ok(code) = u16::try_from(button) else {
                    return;
                };
                let Ok(state) = state.into_result() else {
                    return;
                };
                let Some(pointer) = shell
                    .pointers
                    .virtuals
                    .iter_mut()
                    .find(|known| known.raw == *raw)
                else {
                    return;
                };

                match state {
                    ButtonState::Pressed => {
                        if pointer.pressed.contains(&code) || pointer.pressed.len() >= MOST_BUTTONS
                        {
                            return;
                        }

                        pointer.pressed.push(code);
                        shell.show_the_pointer();
                        shell.someone_is_here(shell.now);
                        shell.click(code, true, time);
                    }

                    ButtonState::Released => {
                        let Some(at) = pointer.pressed.iter().position(|held| *held == code) else {
                            return;
                        };

                        pointer.pressed.swap_remove(at);
                        shell.someone_is_here(shell.now);
                        shell.click(code, false, time);
                    }

                    _ => {}
                }
            }

            zwlr_virtual_pointer_v1::Request::AxisSource { axis_source } => {
                let Ok(source) = axis_source.into_result() else {
                    raw.post_error(
                        zwlr_virtual_pointer_v1::Error::InvalidAxisSource,
                        "the axis source is not known",
                    );
                    return;
                };

                if shell.is_locked() {
                    return;
                }

                if let Some(pointer) = shell
                    .pointers
                    .virtuals
                    .iter_mut()
                    .find(|known| known.raw == *raw)
                {
                    pointer.axis_source = Some(source);
                }
            }

            zwlr_virtual_pointer_v1::Request::Axis { time, axis, value } => {
                let Ok(axis) = axis.into_result() else {
                    raw.post_error(
                        zwlr_virtual_pointer_v1::Error::InvalidAxis,
                        "the axis is not known",
                    );
                    return;
                };

                if shell.is_locked() || !value.is_finite() {
                    return;
                }

                if let Some(pointer) = shell
                    .pointers
                    .virtuals
                    .iter_mut()
                    .find(|known| known.raw == *raw)
                    && pointer.axes.len() < MOST_AXES
                {
                    pointer.axes.push(AxisStep {
                        time,
                        axis,
                        value,
                        discrete: None,
                    });
                }
            }

            zwlr_virtual_pointer_v1::Request::AxisDiscrete {
                time,
                axis,
                value,
                discrete,
            } => {
                let Ok(axis) = axis.into_result() else {
                    raw.post_error(
                        zwlr_virtual_pointer_v1::Error::InvalidAxis,
                        "the axis is not known",
                    );
                    return;
                };

                if shell.is_locked() || !value.is_finite() {
                    return;
                }

                if let Some(pointer) = shell
                    .pointers
                    .virtuals
                    .iter_mut()
                    .find(|known| known.raw == *raw)
                    && pointer.axes.len() < MOST_AXES
                {
                    pointer.axes.push(AxisStep {
                        time,
                        axis,
                        value,
                        discrete: Some(discrete),
                    });
                }
            }

            zwlr_virtual_pointer_v1::Request::AxisStop { time, axis } => {
                let Ok(axis) = axis.into_result() else {
                    raw.post_error(
                        zwlr_virtual_pointer_v1::Error::InvalidAxis,
                        "the axis is not known",
                    );
                    return;
                };

                if shell.is_locked() {
                    return;
                }

                if let Some(pointer) = shell
                    .pointers
                    .virtuals
                    .iter_mut()
                    .find(|known| known.raw == *raw)
                    && pointer.stops.len() < MOST_AXES
                {
                    pointer.stops.push((time, axis));
                }
            }

            zwlr_virtual_pointer_v1::Request::Frame => {
                let Some(pointer) = shell
                    .pointers
                    .virtuals
                    .iter_mut()
                    .find(|known| known.raw == *raw)
                else {
                    return;
                };
                let source = pointer.axis_source.take();
                let axes = std::mem::take(&mut pointer.axes);
                let stops = std::mem::take(&mut pointer.stops);

                if shell.is_locked() || (axes.is_empty() && stops.is_empty()) {
                    return;
                }

                shell.someone_is_here(shell.now);
                shell.send_virtual_axes(source, &axes, &stops);
            }

            _ => {}
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &ZwlrVirtualPointerV1, (): &()) {
        let Some(at) = shell
            .pointers
            .virtuals
            .iter()
            .position(|known| known.raw == *raw)
        else {
            return;
        };
        let gone = shell.pointers.virtuals.swap_remove(at);

        shell.let_go_of_the_buttons(gone.pressed);
    }
}

fn id_of(surface: &WlSurface) -> Option<SurfaceId> {
    surface.data::<SurfaceId>().copied()
}

fn middle_of(area: Rect) -> (f64, f64) {
    (
        f64::from(area.origin.x) + f64::from(area.size.width) / 2.0,
        f64::from(area.origin.y) + f64::from(area.size.height) / 2.0,
    )
}

fn kept_within(area: Rect, (x, y): (f64, f64)) -> (f64, f64) {
    let least = (f64::from(area.origin.x), f64::from(area.origin.y));
    let most = (
        f64::from(area.right()) - 1.0,
        f64::from(area.bottom()) - 1.0,
    );

    (x.min(most.0).max(least.0), y.min(most.1).max(least.1))
}

#[cfg(test)]
mod tests {
    use vde_core::{Point, Rect, Size};

    use super::kept_within;

    #[test]
    fn a_pointer_is_kept_even_within_what_is_less_than_a_pixel_large() {
        let area = |width, height| Rect {
            origin: Point { x: 10, y: 20 },
            size: Size { width, height },
        };

        assert_eq!(kept_within(area(5, 5), (99.0, 0.0)), (14.0, 20.0));
        assert_eq!(kept_within(area(0, 1), (99.0, 99.0)), (10.0, 20.0));
    }
}
