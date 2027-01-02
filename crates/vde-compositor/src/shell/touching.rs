use std::collections::BTreeMap;

use vde_config::Touchscreen;
use vde_input::Touch;
use wayland_server::{
    Client, DataInit, Dispatch, DisplayHandle, Resource,
    backend::ClientId,
    protocol::{
        wl_seat::{Capability, WlSeat},
        wl_touch::{self, WlTouch},
    },
};

use super::{Shell, seat::LEFT, surface::SurfaceId};

pub(super) const FIRST_FINGER_FROM_AFAR: i32 = 1 << 16;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Finger {
    number: i32,
    surface: SurfaceId,
    at: (f64, f64),
}

#[derive(Debug, Default)]
pub struct Touches {
    pub is_possible: bool,
    is_possible_from_afar: bool,
    seats: Vec<WlSeat>,
    raws: Vec<WlTouch>,
    fingers: Vec<Finger>,
    steers: Option<i32>,
    unframed: Vec<WlTouch>,
    through: String,
    wished: BTreeMap<String, Touchscreen>,
}

impl Touches {
    pub fn is_offered_to(&mut self, seat: WlSeat) {
        seat.capabilities(self.capabilities());
        self.seats.push(seat);
    }

    pub fn is_heard_by(&mut self, touch: WlTouch) {
        self.raws.push(touch);
    }

    pub const fn is_steering(&self) -> bool {
        self.steers.is_some()
    }

    pub fn is_steered_from_afar(&self) -> bool {
        self.steers
            .is_some_and(|finger| finger >= FIRST_FINGER_FROM_AFAR)
    }

    pub fn is_down(&self, number: i32) -> bool {
        self.steers == Some(number) || self.fingers.iter().any(|finger| finger.number == number)
    }

    pub fn wished_screen(&self) -> Option<&str> {
        self.wished.get(&self.through)?.screen.as_deref()
    }

    fn capabilities(&self) -> Capability {
        let always = Capability::Pointer | Capability::Keyboard;

        if self.is_possible || self.is_possible_from_afar {
            always | Capability::Touch
        } else {
            always
        }
    }

    fn of<'a>(&'a self, of: &'a impl Resource) -> impl Iterator<Item = &'a WlTouch> {
        self.raws
            .iter()
            .filter(|touch| touch.id().same_client_as(&of.id()))
    }
}

impl Shell {
    pub fn can_be_touched(&mut self, is_possible: bool) {
        if self.touches.is_possible == is_possible {
            return;
        }

        self.touches.is_possible = is_possible;
        self.tell_the_seats_of_touch();

        if !is_possible {
            self.lift_every_finger();
        }
    }

    pub fn has_touchscreens(&mut self, wished: &BTreeMap<String, Touchscreen>) {
        self.touches.wished.clone_from(wished);
    }

    pub fn is_touched_through(&mut self, touchscreen: &str) {
        if self.touches.through != touchscreen {
            touchscreen.clone_into(&mut self.touches.through);
        }
    }

    pub(super) fn can_be_touched_from_afar(&mut self, is_possible: bool) {
        if self.touches.is_possible_from_afar == is_possible {
            return;
        }

        self.touches.is_possible_from_afar = is_possible;
        self.tell_the_seats_of_touch();
    }

    fn tell_the_seats_of_touch(&self) {
        for seat in &self.touches.seats {
            seat.capabilities(self.touches.capabilities());
        }
    }

    pub(super) fn touched(&mut self, touch: Touch, time: u32) {
        match touch {
            Touch::Lands {
                finger,
                across,
                down,
            } => {
                let at = self.touched_place([across, down]);

                self.a_finger_lands(finger, at, time);
            }

            Touch::Moves {
                finger,
                across,
                down,
            } => {
                let at = self.touched_place([across, down]);

                self.a_finger_moves(finger, at, time);
            }

            Touch::Lifts { finger } => self.a_finger_lifts(finger, time),

            Touch::AllTold => {
                for touch in self.touches.unframed.drain(..) {
                    touch.frame();
                }
            }
        }
    }

    fn touched_place(&self, share: [f64; 2]) -> (f64, f64) {
        self.placed_on_the_screen(self.screen_touched(), share)
    }

    pub(super) fn a_finger_lands(&mut self, number: i32, at: (f64, f64), time: u32) {
        self.hide_the_pointer();

        if self.is_dragging() || self.touches.is_steering() {
            return;
        }

        if self.touches.fingers.is_empty() && self.is_a_control_at(at) {
            self.steer_with_the_finger(number, at, time);
            return;
        }

        self.stop_switching(true);

        if self.dismiss_menus_away_from(at) {
            return;
        }

        let touched = self.below(at).map(|placed| placed.surface);

        if touched.is_some_and(|touched| self.holds_off_a_press(touched)) {
            return;
        }

        let understands = touched
            .and_then(|id| self.surfaces.get(&id))
            .is_some_and(|surface| self.touches.of(&surface.raw).next().is_some());

        let Some(surface) = touched.filter(|_| understands) else {
            if self.touches.fingers.is_empty() {
                self.steer_with_the_finger(number, at, time);
            }

            return;
        };

        self.click_a_part(touched);

        if let Some(window) = self.window_of(surface) {
            self.bring(window);
        }

        self.feel_the_pulse_of(surface);

        let serial = self.next_serial();
        let (x, y) = self.place_on(touched, at);

        self.touches.fingers.push(Finger {
            number,
            surface,
            at,
        });
        self.tell_the_touched(surface, |touch, raw| {
            touch.down(serial, time, raw, number, x, y);
        });
    }

    fn steer_with_the_finger(&mut self, number: i32, at: (f64, f64), time: u32) {
        self.touches.steers = Some(number);
        self.take_the_pointer_from_the_pen();
        self.point_at(at, time);
        self.click(LEFT, true, time);
    }

    pub(super) fn a_finger_moves(&mut self, number: i32, at: (f64, f64), time: u32) {
        if self.touches.steers == Some(number) {
            self.point_at(at, time);
            return;
        }

        let Some(finger) = self
            .touches
            .fingers
            .iter_mut()
            .find(|finger| finger.number == number)
        else {
            return;
        };

        finger.at = at;

        let surface = finger.surface;
        let (x, y) = self.place_on(Some(surface), at);

        self.tell_the_touched(surface, |touch, _| touch.motion(time, number, x, y));
    }

    pub(super) fn a_finger_lifts(&mut self, number: i32, time: u32) {
        if self.touches.steers == Some(number) {
            self.click(LEFT, false, time);
            self.touches.steers = None;
            self.look_below_the_pointer(time);
            return;
        }

        let Some(place) = self
            .touches
            .fingers
            .iter()
            .position(|finger| finger.number == number)
        else {
            return;
        };
        let finger = self.touches.fingers.remove(place);
        let serial = self.next_serial();

        self.tell_the_touched(finger.surface, |touch, _| touch.up(serial, time, number));
    }

    pub(super) fn cancel_a_finger(&mut self, number: i32) {
        let surface = self
            .touches
            .fingers
            .iter()
            .find(|finger| finger.number == number)
            .map(|finger| finger.surface);

        match surface {
            Some(surface) => self.take_the_fingers_from(surface),
            None => self.a_finger_lifts(number, self.now.as_millis() as u32),
        }
    }

    fn tell_the_touched(
        &mut self,
        surface: SurfaceId,
        tell: impl Fn(&WlTouch, &wayland_server::protocol::wl_surface::WlSurface),
    ) {
        let Some(surface) = self.surfaces.get(&surface) else {
            return;
        };
        let told: Vec<WlTouch> = self.touches.of(&surface.raw).cloned().collect();

        for touch in told {
            tell(&touch, &surface.raw);

            if !self.touches.unframed.contains(&touch) {
                self.touches.unframed.push(touch);
            }
        }
    }

    pub(super) fn steer_with_the_finger_on(
        &mut self,
        is_on: impl Fn(&Self, SurfaceId) -> bool,
    ) -> Option<SurfaceId> {
        if self.seat.is_pressed() || self.touches.is_steering() {
            return None;
        }

        let finger = self
            .touches
            .fingers
            .iter()
            .find(|finger| is_on(self, finger.surface))
            .copied()?;

        self.take_the_fingers_from(finger.surface);
        self.touches.steers = Some(finger.number);
        self.point_at(finger.at, 0);
        self.seat.is_held_by_hand();
        Some(finger.surface)
    }

    fn take_the_fingers_from(&mut self, surface: SurfaceId) {
        let Some(program) = self
            .surfaces
            .get(&surface)
            .map(|surface| surface.raw.clone())
        else {
            return;
        };

        for touch in self.touches.of(&program) {
            touch.cancel();
        }

        self.touches
            .unframed
            .retain(|touch| !touch.id().same_client_as(&program.id()));

        let surfaces = &self.surfaces;

        self.touches.fingers.retain(|finger| {
            surfaces
                .get(&finger.surface)
                .is_some_and(|surface| !surface.raw.id().same_client_as(&program.id()))
        });
    }

    pub(super) fn lift_every_finger(&mut self) {
        while let Some(finger) = self.touches.fingers.first().copied() {
            self.take_the_fingers_from(finger.surface);
            self.touches
                .fingers
                .retain(|left| left.number != finger.number);
        }

        if let Some(finger) = self.touches.steers {
            self.a_finger_lifts(finger, 0);
        }
    }

    pub(super) fn is_touched_without(&mut self, gone: SurfaceId) {
        self.touches.fingers.retain(|finger| finger.surface != gone);
    }

    pub(super) fn forget_the_seat(&mut self, seat: &WlSeat) {
        self.touches.seats.retain(|known| known != seat);
    }
}

impl Dispatch<WlTouch, ()> for Shell {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &WlTouch,
        _: wl_touch::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &WlTouch, (): &()) {
        shell.touches.raws.retain(|known| known != raw);
        shell.touches.unframed.retain(|known| known != raw);
    }
}
