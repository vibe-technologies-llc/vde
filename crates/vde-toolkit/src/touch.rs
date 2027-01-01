use std::time::{Duration, Instant};

use vde_wayland::{PointerButton, Touched};

use crate::{app::App, face::Face};

const HELD_AFTER: Duration = Duration::from_millis(500);
const MOVES_AFTER: f64 = 8.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    Window,
    Popup,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Finger {
    Down {
        x: f64,
        y: f64,
        at: u32,
    },
    Moved {
        x: f64,
        y: f64,
        across: f64,
        down: f64,
    },
    Tapped {
        x: f64,
        y: f64,
        at: u32,
    },
    Held {
        x: f64,
        y: f64,
    },
    Lifted,
    Cancelled,
}

#[derive(Clone, Copy, Debug)]
struct Touching {
    on: Surface,
    id: i32,
    from: (f64, f64),
    last: (f64, f64),
    at: u32,
    holds_at: Option<Instant>,
    has_moved: bool,
}

#[derive(Debug, Default)]
pub struct Touch {
    touching: Option<Touching>,
    is_dragging: bool,
    is_scrolling: bool,
}

impl Touch {
    pub fn on(&self) -> Option<Surface> {
        self.touching.map(|touching| touching.on)
    }

    pub fn until(&self) -> Option<Instant> {
        self.touching?.holds_at
    }

    pub fn rested(&mut self, now: Instant) -> Option<(Surface, Finger)> {
        let touching = self.touching.as_mut()?;

        touching.holds_at.take_if(|at| *at <= now).map(|_| {
            let (x, y) = touching.last;

            touching.has_moved = true;
            (touching.on, Finger::Held { x, y })
        })
    }

    pub fn cancel(&mut self, on: Surface) -> Option<Finger> {
        self.touching
            .take_if(|finger| finger.on == on)
            .map(|_| Finger::Cancelled)
    }

    pub fn felt(&mut self, on: Surface, touched: Touched, now: Instant) -> Option<Finger> {
        match touched {
            Touched::Down { id, x, y, at } if self.touching.is_none() => {
                self.touching = Some(Touching {
                    on,
                    id,
                    from: (x, y),
                    last: (x, y),
                    at,
                    holds_at: Some(now + HELD_AFTER),
                    has_moved: false,
                });
                Some(Finger::Down { x, y, at })
            }

            Touched::Moved { id, x, y } => {
                let touching = self
                    .touching
                    .as_mut()
                    .filter(|finger| finger.on == on && finger.id == id)?;
                let (left, top) = touching.from;

                touching.has_moved |= (x - left).hypot(y - top) > MOVES_AFTER;

                if !touching.has_moved {
                    return None;
                }

                let (beside, before) = std::mem::replace(&mut touching.last, (x, y));

                touching.holds_at = None;
                Some(Finger::Moved {
                    x,
                    y,
                    across: x - beside,
                    down: y - before,
                })
            }

            Touched::Up { id } => {
                let touching = self
                    .touching
                    .take_if(|finger| finger.on == on && finger.id == id)?;
                let (x, y) = touching.last;

                Some(if touching.has_moved {
                    Finger::Lifted
                } else {
                    Finger::Tapped {
                        x,
                        y,
                        at: touching.at,
                    }
                })
            }

            Touched::Cancelled => self.cancel(on),
            Touched::Down { .. } => None,
        }
    }

    pub fn hear<A: App>(
        &mut self,
        on: Surface,
        touched: Touched,
        face: &mut Face<A>,
        to_window: impl FnOnce(f64, f64) -> (f64, f64),
        factor: f32,
        now: Instant,
    ) {
        if let Some(finger) = self.felt(on, touched, now) {
            self.feel(face, finger, to_window, factor, now);
        }
    }

    pub fn feel<A: App>(
        &mut self,
        face: &mut Face<A>,
        finger: Finger,
        to_window: impl FnOnce(f64, f64) -> (f64, f64),
        factor: f32,
        now: Instant,
    ) {
        match finger {
            Finger::Down { x, y, at } => {
                face.move_to(Some(to_window(x, y)), now);
                self.is_dragging = face.is_dragged_by_a_finger();
                self.is_scrolling = false;

                if self.is_dragging {
                    face.press(PointerButton::Left, at, now);
                }
            }

            Finger::Moved { x, y, .. } if self.is_dragging => {
                face.move_to(Some(to_window(x, y)), now);
            }

            Finger::Moved { x, y, across, down }
                if !self.is_scrolling
                    && (face.is_carried_by_a_finger()
                        || across.abs() > down.abs() && face.is_swiped_by_a_finger()) =>
            {
                let at = self.touching.map_or(0, |touching| touching.at);

                self.is_dragging = true;
                face.press(PointerButton::Left, at, now);
                face.move_to(Some(to_window(x, y)), now);
            }

            Finger::Moved { across, down, .. } => {
                self.is_scrolling = true;

                let by = (-down * f64::from(factor)) as f32;
                let aside = (-across * f64::from(factor)) as f32;

                face.scroll_across(aside, now);
                face.scroll(by, true, now);
                face.remember((aside, by), now);
            }

            Finger::Tapped { x, y, at } => {
                face.move_to(Some(to_window(x, y)), now);

                if !std::mem::take(&mut self.is_dragging) {
                    face.press(PointerButton::Left, at, now);
                }

                face.release(PointerButton::Left, now);
                face.move_to(None, now);
            }

            Finger::Held { .. } if self.is_dragging => {}
            Finger::Held { .. } => face.press(PointerButton::Right, 0, now),

            Finger::Lifted | Finger::Cancelled => {
                if std::mem::take(&mut self.is_dragging) {
                    face.release(PointerButton::Left, now);
                    face.move_to(None, now);
                } else {
                    face.is_let_go_by_the_finger(now);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use vde_wayland::Touched;

    use super::{Finger, HELD_AFTER, Surface, Touch};

    const DOWN: Touched = Touched::Down {
        id: 1,
        x: 10.0,
        y: 10.0,
        at: 5,
    };

    #[test]
    fn a_finger_that_barely_moves_taps_and_one_that_moves_scrolls() {
        let mut touch = Touch::default();
        let now = Instant::now();
        let moved = |y| Touched::Moved { id: 1, x: 10.0, y };

        touch.felt(Surface::Window, DOWN, now);

        assert_eq!(touch.felt(Surface::Window, moved(12.0), now), None);
        assert_eq!(
            touch.felt(Surface::Window, Touched::Up { id: 1 }, now),
            Some(Finger::Tapped {
                x: 10.0,
                y: 10.0,
                at: 5
            })
        );

        touch.felt(Surface::Window, DOWN, now);

        assert_eq!(
            touch.felt(Surface::Window, moved(30.0), now),
            Some(Finger::Moved {
                x: 10.0,
                y: 30.0,
                across: 0.0,
                down: 20.0
            })
        );
        assert_eq!(
            touch.felt(Surface::Window, Touched::Up { id: 1 }, now),
            Some(Finger::Lifted)
        );
    }

    #[test]
    fn a_finger_that_rests_asks_for_the_menu_and_then_does_not_tap() {
        let mut touch = Touch::default();
        let now = Instant::now();

        touch.felt(Surface::Window, DOWN, now);

        assert_eq!(touch.rested(now + Duration::from_millis(100)), None);
        assert_eq!(
            touch.rested(now + HELD_AFTER),
            Some((Surface::Window, Finger::Held { x: 10.0, y: 10.0 }))
        );
        assert_eq!(
            touch.felt(Surface::Window, Touched::Up { id: 1 }, now),
            Some(Finger::Lifted)
        );
    }

    #[test]
    fn a_finger_on_one_surface_is_never_mixed_up_with_the_same_id_on_another() {
        let mut touch = Touch::default();
        let now = Instant::now();

        touch.felt(Surface::Window, DOWN, now);

        assert_eq!(
            touch.felt(
                Surface::Popup,
                Touched::Moved {
                    id: 1,
                    x: 10.0,
                    y: 40.0
                },
                now,
            ),
            None
        );
        assert_eq!(touch.felt(Surface::Popup, Touched::Up { id: 1 }, now), None);
        assert_eq!(touch.felt(Surface::Popup, Touched::Cancelled, now), None);
        assert_eq!(touch.on(), Some(Surface::Window));
        assert_eq!(
            touch.felt(Surface::Window, Touched::Up { id: 1 }, now),
            Some(Finger::Tapped {
                x: 10.0,
                y: 10.0,
                at: 5
            })
        );

        touch.felt(Surface::Popup, DOWN, now);

        assert_eq!(
            touch.felt(Surface::Window, Touched::Up { id: 1 }, now),
            None
        );
        assert_eq!(touch.felt(Surface::Window, Touched::Cancelled, now), None);
        assert_eq!(
            touch.felt(Surface::Popup, Touched::Cancelled, now),
            Some(Finger::Cancelled)
        );
        assert_eq!(touch.on(), None);
    }
}
