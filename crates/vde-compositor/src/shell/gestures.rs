use vde_input::Gesture;
use wayland_protocols::wp::pointer_gestures::zv1::server::{
    zwp_pointer_gesture_hold_v1::{self, ZwpPointerGestureHoldV1},
    zwp_pointer_gesture_pinch_v1::{self, ZwpPointerGesturePinchV1},
    zwp_pointer_gesture_swipe_v1::{self, ZwpPointerGestureSwipeV1},
    zwp_pointer_gestures_v1::{self, ZwpPointerGesturesV1},
};
use wayland_server::{
    Client, DataInit, Dispatch, DisplayHandle, Resource, backend::ClientId,
    protocol::wl_surface::WlSurface,
};

use super::{Shell, surface::SurfaceId};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Made {
    Swipe {
        surface: SurfaceId,
    },
    Pinch {
        surface: SurfaceId,
    },
    Hold {
        surface: SurfaceId,
    },
    OfTheDesktop {
        right: f64,
        down: f64,
        is_done: bool,
    },
}

#[derive(Debug, Default)]
pub struct Gestures {
    swipes: Vec<ZwpPointerGestureSwipeV1>,
    pinches: Vec<ZwpPointerGesturePinchV1>,
    holds: Vec<ZwpPointerGestureHoldV1>,
    made: Option<Made>,
}

impl Shell {
    pub(super) fn gestured(&mut self, gesture: Gesture, time: u32) {
        const TAKEN_BY_THE_DESKTOP: u32 = 4;

        match gesture {
            Gesture::SwipeBegins { fingers } if fingers >= TAKEN_BY_THE_DESKTOP => {
                self.gestures.made = Some(Made::OfTheDesktop {
                    right: 0.0,
                    down: 0.0,
                    is_done: false,
                });
            }

            Gesture::SwipeBegins { fingers } => {
                self.gestures.made = self.seat.pointed_at.map(|surface| Made::Swipe { surface });

                let serial = self.next_serial();

                self.tell_the_swiped(|swipe, surface| swipe.begin(serial, time, surface, fingers));
            }

            Gesture::Swiped { right, down } => {
                self.swipe_the_desktop(right, down);

                let (right, down) = self.as_the_gestured_counts((right, down));

                self.tell_the_swiped(|swipe, _| swipe.update(time, right, down));
            }

            Gesture::PinchBegins { fingers } => {
                self.gestures.made = self.seat.pointed_at.map(|surface| Made::Pinch { surface });

                let serial = self.next_serial();

                self.tell_the_pinched(|pinch, surface| pinch.begin(serial, time, surface, fingers));
            }

            Gesture::Pinched {
                right,
                down,
                scale,
                turned,
            } => {
                let (right, down) = self.as_the_gestured_counts((right, down));

                self.tell_the_pinched(|pinch, _| pinch.update(time, right, down, scale, turned));
            }

            Gesture::HoldBegins { fingers } => {
                self.gestures.made = self.seat.pointed_at.map(|surface| Made::Hold { surface });

                let serial = self.next_serial();

                self.tell_the_held(|hold, surface| hold.begin(serial, time, surface, fingers));
            }

            Gesture::SwipeEnds { is_cancelled }
            | Gesture::PinchEnds { is_cancelled }
            | Gesture::HoldEnds { is_cancelled } => {
                self.end_the_gesture(is_cancelled, time);
            }
        }
    }

    fn as_the_gestured_counts(&self, by: (f64, f64)) -> (f64, f64) {
        let surface = match self.gestures.made {
            Some(Made::Swipe { surface } | Made::Pinch { surface }) => Some(surface),
            _ => None,
        };

        self.density_of(surface).exactly_in_pixels(by)
    }

    fn end_the_gesture(&mut self, is_cancelled: bool, time: u32) {
        let serial = self.next_serial();

        if let Some(Made::OfTheDesktop { .. }) = self.gestures.made {
            self.stop_switching(!is_cancelled);
        }

        self.tell_the_swiped(|swipe, _| swipe.end(serial, time, is_cancelled.into()));
        self.tell_the_pinched(|pinch, _| pinch.end(serial, time, is_cancelled.into()));
        self.tell_the_held(|hold, _| hold.end(serial, time, is_cancelled.into()));
        self.gestures.made = None;
    }

    fn swipe_the_desktop(&mut self, by_right: f64, by_down: f64) {
        const UP_OR_DOWN: f64 = 150.0;
        const TO_THE_NEXT: f64 = 200.0;

        let Some(Made::OfTheDesktop {
            right,
            down,
            is_done,
        }) = &mut self.gestures.made
        else {
            return;
        };

        if *is_done {
            return;
        }

        *right += by_right;
        *down += by_down;

        if self.switching.is_none() && down.abs() > UP_OR_DOWN && right.abs() < down.abs() {
            let is_up = *down < 0.0;

            *is_done = true;

            match (is_up, self.is_seen_from_above()) {
                _ if self.is_locked() => {}
                (true, false) => self.open_the_overview(),
                (true, true) => self.open_the_launcher(),
                (false, _) => self.leave_the_overview(),
            }
        } else if right.abs() > TO_THE_NEXT {
            let is_backwards = *right < 0.0;

            *right = 0.0;
            *down = 0.0;

            if self.is_locked() {
                return;
            }

            if self.desktop.desks() > 1 {
                self.step_the_desk(!is_backwards, false);
            } else {
                self.switch_windows(is_backwards);
            }
        }
    }

    fn tell_the_swiped(&self, tell: impl Fn(&ZwpPointerGestureSwipeV1, &WlSurface)) {
        if let Some(Made::Swipe { surface }) = self.gestures.made
            && let Some(surface) = self.surfaces.get(&surface)
        {
            self.gestures
                .swipes
                .iter()
                .filter(|swipe| swipe.id().same_client_as(&surface.raw.id()))
                .for_each(|swipe| tell(swipe, &surface.raw));
        }
    }

    fn tell_the_pinched(&self, tell: impl Fn(&ZwpPointerGesturePinchV1, &WlSurface)) {
        if let Some(Made::Pinch { surface }) = self.gestures.made
            && let Some(surface) = self.surfaces.get(&surface)
        {
            self.gestures
                .pinches
                .iter()
                .filter(|pinch| pinch.id().same_client_as(&surface.raw.id()))
                .for_each(|pinch| tell(pinch, &surface.raw));
        }
    }

    fn tell_the_held(&self, tell: impl Fn(&ZwpPointerGestureHoldV1, &WlSurface)) {
        if let Some(Made::Hold { surface }) = self.gestures.made
            && let Some(surface) = self.surfaces.get(&surface)
        {
            self.gestures
                .holds
                .iter()
                .filter(|hold| hold.id().same_client_as(&surface.raw.id()))
                .for_each(|hold| tell(hold, &surface.raw));
        }
    }

    pub(super) fn stop_gesturing(&mut self) {
        if self.gestures.made.is_some() {
            self.end_the_gesture(true, 0);
        }
    }
}

impl Dispatch<ZwpPointerGesturesV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        _: &ZwpPointerGesturesV1,
        request: zwp_pointer_gestures_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        match request {
            zwp_pointer_gestures_v1::Request::GetSwipeGesture { id, .. } => {
                shell.gestures.swipes.push(data.init(id, ()));
            }

            zwp_pointer_gestures_v1::Request::GetPinchGesture { id, .. } => {
                shell.gestures.pinches.push(data.init(id, ()));
            }

            zwp_pointer_gestures_v1::Request::GetHoldGesture { id, .. } => {
                shell.gestures.holds.push(data.init(id, ()));
            }

            _ => {}
        }
    }
}

impl Dispatch<ZwpPointerGestureSwipeV1, ()> for Shell {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ZwpPointerGestureSwipeV1,
        _: zwp_pointer_gesture_swipe_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &ZwpPointerGestureSwipeV1, (): &()) {
        shell.gestures.swipes.retain(|known| known != raw);
    }
}

impl Dispatch<ZwpPointerGesturePinchV1, ()> for Shell {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ZwpPointerGesturePinchV1,
        _: zwp_pointer_gesture_pinch_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &ZwpPointerGesturePinchV1, (): &()) {
        shell.gestures.pinches.retain(|known| known != raw);
    }
}

impl Dispatch<ZwpPointerGestureHoldV1, ()> for Shell {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ZwpPointerGestureHoldV1,
        _: zwp_pointer_gesture_hold_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &ZwpPointerGestureHoldV1, (): &()) {
        shell.gestures.holds.retain(|known| known != raw);
    }
}
