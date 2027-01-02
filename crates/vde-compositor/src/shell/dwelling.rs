use std::{mem, time::Duration};

use vde_input::Input;
use vde_protocol::server::vde_hands_v1::Click;

use super::{Shell, seat::LEFT};

type Place = (f64, f64);

#[derive(Clone, Copy, Debug, PartialEq)]
struct Rest {
    from: Place,
    since: Duration,
}

#[derive(Debug)]
pub struct Dwelling {
    lasts: Option<Duration>,
    next: Click,
    is_holding: bool,
    rest: Option<Rest>,
    clicked_at: Option<Place>,
}

impl Default for Dwelling {
    fn default() -> Self {
        Self {
            lasts: None,
            next: Click::Left,
            is_holding: false,
            rest: None,
            clicked_at: None,
        }
    }
}

impl Dwelling {
    const BEFORE_THE_RING: Duration = Duration::from_millis(120);

    fn goes_to(&mut self, place: Place, now: Duration) {
        const TREMBLES_BY: f64 = 6.0;
        const LEAVES_BY: f64 = 10.0;

        if let Some(clicked_at) = self.clicked_at {
            if is_near(clicked_at, place, LEAVES_BY) {
                return;
            }

            self.clicked_at = None;
        }

        let stays = self
            .rest
            .is_some_and(|rest| is_near(rest.from, place, TREMBLES_BY));

        if !stays {
            self.rest = Some(Rest {
                from: place,
                since: now,
            });
        }
    }

    fn is_over(&self, now: Duration) -> bool {
        self.rest
            .zip(self.lasts)
            .is_some_and(|(rest, lasts)| now >= rest.since + lasts)
    }

    fn share(&self, now: Duration) -> Option<f32> {
        let (rest, lasts) = self.rest.zip(self.lasts)?;
        let filling = now.checked_sub(rest.since + Self::BEFORE_THE_RING)?;
        let whole = lasts.saturating_sub(Self::BEFORE_THE_RING);

        Some((filling.as_secs_f32() / whole.as_secs_f32().max(f32::EPSILON)).min(1.0))
    }

    fn steps_at(&self, now: Duration) -> Option<Duration> {
        const BETWEEN_STEPS: Duration = Duration::from_millis(16);

        let (rest, lasts) = self.rest.zip(self.lasts)?;
        let begins = rest.since + Self::BEFORE_THE_RING;
        let next = if now < begins {
            begins
        } else {
            now + BETWEEN_STEPS
        };

        Some(next.min(rest.since + lasts))
    }
}

impl Shell {
    pub fn clicks_by_resting(&mut self, lasts: Option<Duration>) {
        if self.dwelling.lasts == lasts {
            return;
        }

        let was_holding = mem::take(&mut self.dwelling.is_holding);

        self.dwelling = Dwelling {
            lasts,
            ..Dwelling::default()
        };
        self.has_the_pointer_moved = true;

        if was_holding {
            self.presses(LEFT, false);
        }

        self.tell_the_hands_what_is_clicked_next();
    }

    pub(super) const fn clicks_next(&self) -> (Click, bool) {
        (self.dwelling.next, self.dwelling.is_holding)
    }

    pub(super) fn does_next(&mut self, click: Click) {
        if self.dwelling.lasts.is_none() || self.dwelling.is_holding {
            return;
        }

        self.dwelling.next = click;
        self.tell_the_hands_what_is_clicked_next();
    }

    pub(super) fn share_of_the_rest(&self) -> Option<f32> {
        self.dwelling.share(self.now)
    }

    pub(super) fn look_whether_the_pointer_rests(&mut self, input: Input) {
        if self.dwelling.lasts.is_none() {
            return;
        }

        match input {
            Input::Moved { .. }
            | Input::PointedAt { .. }
            | Input::PointedInAWindow(_)
            | Input::MovedInAWindow(_) => {
                if let Some(place) = self.seat.place().filter(|_| self.may_click_by_resting()) {
                    let had_a_ring = self.share_of_the_rest().is_some();

                    self.dwelling.goes_to(place, self.now);
                    self.has_the_pointer_moved |= had_a_ring;
                }
            }

            Input::Button { .. }
            | Input::Scrolled { .. }
            | Input::Glided { .. }
            | Input::Gesture(_)
            | Input::Touch(_)
            | Input::Pen(_) => self.stops_resting(),

            Input::Key { .. } | Input::GlideEnds(_) | Input::Pad(_) => {}
        }
    }

    fn stops_resting(&mut self) {
        if self.dwelling.rest.take().is_some() {
            self.has_the_pointer_moved = true;
        }

        self.dwelling.clicked_at = self.seat.place();
    }

    fn may_click_by_resting(&self) -> bool {
        let is_pressed_by_hand = self.seat.is_pressed() && !self.dwelling.is_holding;

        !is_pressed_by_hand
            && !self.is_asleep()
            && !self.is_the_pointer_locked()
            && !self.is_sent_elsewhere()
    }

    pub(super) fn clicks_once_it_rested(&mut self) {
        if self.dwelling.rest.is_none() {
            return;
        }

        if !self.may_click_by_resting() {
            self.stops_resting();
            return;
        }

        self.has_the_pointer_moved = true;

        if !self.dwelling.is_over(self.now) {
            return;
        }

        self.stops_resting();
        self.clicks_what_is_below();
    }

    fn clicks_what_is_below(&mut self) {
        const RIGHT: u16 = 0x111;

        if mem::take(&mut self.dwelling.is_holding) {
            self.presses(LEFT, false);
            self.dwelling.next = Click::Left;
            self.tell_the_hands_what_is_clicked_next();
            return;
        }

        let chooses_the_next = self.is_pointed_at_a_keyboard();
        let click = if chooses_the_next {
            Click::Left
        } else {
            self.dwelling.next
        };

        match click {
            Click::Right => self.taps(RIGHT),

            Click::Double => {
                self.taps(LEFT);
                self.taps(LEFT);
            }

            Click::Drag => {
                self.presses(LEFT, true);
                self.dwelling.is_holding = true;
            }

            _ => self.taps(LEFT),
        }

        if !chooses_the_next && self.dwelling.next != Click::Left {
            if !self.dwelling.is_holding {
                self.dwelling.next = Click::Left;
            }

            self.tell_the_hands_what_is_clicked_next();
        }
    }

    fn taps(&mut self, code: u16) {
        self.presses(code, true);
        self.presses(code, false);
    }

    fn presses(&mut self, code: u16, is_pressed: bool) {
        self.is_to_be_heard(Input::Button { code, is_pressed });
    }

    pub(super) fn rests_the_pointer_until(&self) -> Option<Duration> {
        self.dwelling.steps_at(self.now)
    }
}

fn is_near(one: Place, other: Place, by: f64) -> bool {
    (one.0 - other.0).hypot(one.1 - other.1) <= by
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::Dwelling;

    const fn ms(count: u64) -> Duration {
        Duration::from_millis(count)
    }

    fn resting() -> Dwelling {
        Dwelling {
            lasts: Some(ms(800)),
            ..Dwelling::default()
        }
    }

    #[test]
    fn a_hand_that_trembles_rests_and_one_that_goes_on_does_not() {
        let mut dwelling = resting();

        dwelling.goes_to((100.0, 100.0), ms(0));
        dwelling.goes_to((104.0, 102.0), ms(500));

        assert!(dwelling.is_over(ms(800)));

        dwelling.goes_to((140.0, 100.0), ms(700));

        assert!(!dwelling.is_over(ms(800)));
        assert!(dwelling.is_over(ms(1500)));
    }

    #[test]
    fn where_it_clicked_it_clicks_again_only_after_it_went_away() {
        let mut dwelling = resting();

        dwelling.clicked_at = Some((100.0, 100.0));
        dwelling.goes_to((103.0, 100.0), ms(0));

        assert_eq!(dwelling.rest, None);

        dwelling.goes_to((120.0, 100.0), ms(10));
        dwelling.goes_to((103.0, 100.0), ms(20));

        assert!(dwelling.is_over(ms(820)));
    }

    #[test]
    fn the_ring_fills_while_it_rests_and_nothing_wakes_up_otherwise() {
        let mut dwelling = resting();

        assert_eq!(dwelling.steps_at(ms(0)), None);

        dwelling.goes_to((100.0, 100.0), ms(0));

        assert_eq!(dwelling.share(ms(100)), None);
        assert_eq!(dwelling.steps_at(ms(0)), Some(ms(120)));
        assert_eq!(dwelling.share(ms(460)), Some(0.5));
        assert_eq!(dwelling.steps_at(ms(795)), Some(ms(800)));
        assert_eq!(dwelling.share(ms(900)), Some(1.0));
    }
}
