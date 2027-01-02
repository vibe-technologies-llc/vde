use std::{mem, time::Duration};

use evdev::KeyCode;

use crate::{device::Input, steady::Struck};

const LEFT: u16 = KeyCode::BTN_LEFT.0;
const MIDDLE: u16 = KeyCode::BTN_MIDDLE.0;
const RIGHT: u16 = KeyCode::BTN_RIGHT.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Steer {
    Goes { right: i8, down: i8 },
    Presses,
    PressesRight,
    PressesTwice,
    Holds,
    LetsGo,
    Uses(Button),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Button {
    #[default]
    Left,
    Middle,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum By {
    Key(u16),
    Chord(Steer),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Held {
    by: By,
    steer: Steer,
    button: Option<u16>,
}

#[derive(Debug)]
pub struct Steering {
    is_on: bool,
    fastest: f64,
    held: Vec<Held>,
    button: Button,
    is_holding: Option<u16>,
    began: Duration,
    moved_at: Duration,
}

impl Default for Steering {
    fn default() -> Self {
        Self {
            is_on: false,
            fastest: Self::USUAL_SPEED,
            held: Vec::new(),
            button: Button::Left,
            is_holding: None,
            began: Duration::ZERO,
            moved_at: Duration::ZERO,
        }
    }
}

impl Button {
    const fn code(self) -> u16 {
        match self {
            Self::Left => LEFT,
            Self::Middle => MIDDLE,
            Self::Right => RIGHT,
        }
    }
}

impl Steer {
    const fn of_the_number_pad(code: u16) -> Option<Self> {
        Some(match KeyCode(code) {
            KeyCode::KEY_KP7 => Self::Goes {
                right: -1,
                down: -1,
            },
            KeyCode::KEY_KP8 => Self::Goes { right: 0, down: -1 },
            KeyCode::KEY_KP9 => Self::Goes { right: 1, down: -1 },
            KeyCode::KEY_KP4 => Self::Goes { right: -1, down: 0 },
            KeyCode::KEY_KP6 => Self::Goes { right: 1, down: 0 },
            KeyCode::KEY_KP1 => Self::Goes { right: -1, down: 1 },
            KeyCode::KEY_KP2 => Self::Goes { right: 0, down: 1 },
            KeyCode::KEY_KP3 => Self::Goes { right: 1, down: 1 },
            KeyCode::KEY_KP5 => Self::Presses,
            KeyCode::KEY_KPPLUS => Self::PressesTwice,
            KeyCode::KEY_KP0 => Self::Holds,
            KeyCode::KEY_KPDOT => Self::LetsGo,
            KeyCode::KEY_KPSLASH => Self::Uses(Button::Left),
            KeyCode::KEY_KPASTERISK => Self::Uses(Button::Middle),
            KeyCode::KEY_KPMINUS => Self::Uses(Button::Right),
            _ => return None,
        })
    }

    const fn goes(self) -> bool {
        matches!(self, Self::Goes { .. })
    }
}

impl Steering {
    pub const USUAL_SPEED: f64 = 1200.0;

    const FIRST_STEP: f64 = 2.0;
    const BEFORE_IT_GOES_ON: Duration = Duration::from_millis(160);
    const BETWEEN_STEPS: Duration = Duration::from_millis(8);

    pub fn behaves(&mut self, is_on: bool, fastest: f64) -> Vec<Input> {
        self.fastest = if fastest.is_finite() {
            fastest.max(1.0)
        } else {
            Self::USUAL_SPEED
        };

        if mem::replace(&mut self.is_on, is_on) && !is_on {
            self.let_go()
        } else {
            Vec::new()
        }
    }

    pub fn let_go(&mut self) -> Vec<Input> {
        let pressed: Vec<u16> = mem::take(&mut self.held)
            .into_iter()
            .filter_map(|held| held.button)
            .chain(self.is_holding.take())
            .collect();

        self.button = Button::Left;
        pressed.into_iter().map(released).collect()
    }

    pub fn heard(
        &mut self,
        struck: Struck,
        are_numbers_typed: bool,
        now: Duration,
    ) -> Option<Vec<Input>> {
        let Struck { code, is_pressed } = struck;
        let by = By::Key(code);

        if !is_pressed {
            return self.is_let_go(by);
        }

        let steer = Steer::of_the_number_pad(code).filter(|_| self.is_on && !are_numbers_typed)?;

        Some(self.is_struck(by, steer, now))
    }

    pub fn steered(&mut self, steer: Steer, is_pressed: bool, now: Duration) -> Vec<Input> {
        let by = By::Chord(steer);

        if is_pressed {
            self.is_struck(by, steer, now)
        } else {
            self.is_let_go(by).unwrap_or_default()
        }
    }

    pub fn due(&self) -> Option<Duration> {
        self.held.iter().any(|held| held.steer.goes()).then(|| {
            (self.moved_at + Self::BETWEEN_STEPS).max(self.began + Self::BEFORE_IT_GOES_ON)
        })
    }

    pub fn moves(&mut self, now: Duration) -> Vec<Input> {
        const LONGEST_STEP: Duration = Duration::from_millis(50);

        if self.due().is_none_or(|due| due > now) {
            return Vec::new();
        }

        let goes_since = self.began + Self::BEFORE_IT_GOES_ON;
        let gone = now.saturating_sub(self.moved_at.max(goes_since).min(now));
        let gone = gone.clamp(Self::BETWEEN_STEPS, LONGEST_STEP).as_secs_f64();

        let by = self.speed_after(now.saturating_sub(goes_since)) * gone;

        self.moved_at = now;
        self.moved_by(by).into_iter().collect()
    }

    fn speed_after(&self, gone: Duration) -> f64 {
        const SLOWEST: f64 = 60.0;
        const UNTIL_THE_FASTEST: Duration = Duration::from_millis(1400);

        let share = (gone.as_secs_f64() / UNTIL_THE_FASTEST.as_secs_f64()).min(1.0);
        let slowest = SLOWEST.min(self.fastest);

        slowest + (self.fastest - slowest) * share * share
    }

    fn moved_by(&self, by: f64) -> Option<Input> {
        let (right, down) = self
            .held
            .iter()
            .filter_map(|held| match held.steer {
                Steer::Goes { right, down } => Some((f64::from(right), f64::from(down))),
                _ => None,
            })
            .fold((0.0, 0.0), |(across, along), (right, down)| {
                (across + right, along + down)
            });

        let length = f64::hypot(right, down);

        (length > 0.0).then(|| {
            let (right, down) = (right / length * by, down / length * by);

            Input::Moved {
                right,
                down,
                bare: (right, down),
            }
        })
    }

    fn is_struck(&mut self, by: By, steer: Steer, now: Duration) -> Vec<Input> {
        if self.held.iter().any(|held| held.by == by) {
            return Vec::new();
        }

        let code = self.button.code();
        let button = match steer {
            Steer::Presses => Some(code),
            Steer::PressesRight => Some(RIGHT),
            _ => None,
        };
        let button = button.filter(|button| self.is_holding != Some(*button));
        let stood = !self.held.iter().any(|held| held.steer.goes());

        self.held.push(Held { by, steer, button });

        match steer {
            Steer::Goes { .. } => {
                if stood {
                    self.began = now;
                    self.moved_at = now;
                }

                self.moved_by(if stood { Self::FIRST_STEP } else { 0.0 })
                    .filter(|_| stood)
                    .into_iter()
                    .collect()
            }

            Steer::Presses | Steer::PressesRight => button.map(pressed).into_iter().collect(),

            Steer::PressesTwice => [pressed(code), released(code)].repeat(2),

            Steer::Holds => {
                let is_new = self.is_holding.is_none();

                self.is_holding.get_or_insert(code);
                is_new.then(|| pressed(code)).into_iter().collect()
            }

            Steer::LetsGo => self.is_holding.take().map(released).into_iter().collect(),

            Steer::Uses(button) => {
                self.button = button;
                Vec::new()
            }
        }
    }

    fn is_let_go(&mut self, by: By) -> Option<Vec<Input>> {
        let at = self.held.iter().position(|held| held.by == by)?;
        let held = self.held.remove(at);

        Some(held.button.map(released).into_iter().collect())
    }
}

const fn pressed(code: u16) -> Input {
    Input::Button {
        code,
        is_pressed: true,
    }
}

const fn released(code: u16) -> Input {
    Input::Button {
        code,
        is_pressed: false,
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use evdev::KeyCode;

    use super::{LEFT, RIGHT, Steer, Steering, pressed, released};
    use crate::{device::Input, steady::Struck};

    const fn ms(count: u64) -> Duration {
        Duration::from_millis(count)
    }

    const fn struck(key: KeyCode, is_pressed: bool) -> Struck {
        Struck {
            code: key.0,
            is_pressed,
        }
    }

    fn steering() -> Steering {
        let mut steering = Steering::default();

        steering.behaves(true, Steering::USUAL_SPEED);
        steering
    }

    fn way(inputs: &[Input]) -> (f64, f64) {
        inputs.iter().fold((0.0, 0.0), |(x, y), input| match input {
            Input::Moved { right, down, .. } => (x + right, y + down),
            _ => (x, y),
        })
    }

    #[test]
    fn a_tap_moves_the_pointer_a_little_and_a_held_key_ever_faster() {
        let mut steering = steering();

        let first = steering
            .heard(struck(KeyCode::KEY_KP6, true), false, ms(0))
            .unwrap();

        assert_eq!(way(&first), (2.0, 0.0));
        assert_eq!(steering.due(), Some(ms(160)));
        assert!(steering.moves(ms(100)).is_empty());

        let gone = |steering: &mut Steering, from: u64, to: u64| {
            (from..to)
                .step_by(8)
                .map(|at| way(&steering.moves(ms(at))).0)
                .sum::<f64>()
        };
        let slow = gone(&mut steering, 160, 560);
        let after_a_hitch = way(&steering.moves(ms(1600))).0;
        let fast = gone(&mut steering, 1608, 2008);

        assert!(slow > 10.0 && slow < 80.0, "{slow}");
        assert!(after_a_hitch <= 60.0, "{after_a_hitch}");
        assert!((fast - 480.0).abs() < 24.0, "{fast}");

        steering.heard(struck(KeyCode::KEY_KP6, false), false, ms(2008));

        assert_eq!(steering.due(), None);
    }

    #[test]
    fn two_keys_together_go_across_no_faster_than_one() {
        let mut steering = steering();

        steering.heard(struck(KeyCode::KEY_KP6, true), false, ms(0));
        steering.heard(struck(KeyCode::KEY_KP2, true), false, ms(10));

        let (right, down) = way(&steering.moves(ms(2000)));

        assert!((right - down).abs() < 1e-9);
        assert!((right.hypot(down) - 1200.0 * 0.05).abs() < 1e-6);
    }

    #[test]
    fn the_number_pad_types_numbers_while_they_are_locked_or_nobody_asked_for_it() {
        let mut steering = steering();

        assert_eq!(
            steering.heard(struck(KeyCode::KEY_KP5, true), true, ms(0)),
            None
        );
        assert_eq!(
            steering.heard(struck(KeyCode::KEY_A, true), false, ms(0)),
            None
        );

        steering.behaves(false, Steering::USUAL_SPEED);

        assert_eq!(
            steering.heard(struck(KeyCode::KEY_KP5, true), false, ms(0)),
            None
        );
    }

    #[test]
    fn a_key_let_go_of_after_numbers_were_locked_lets_go_of_the_button() {
        let mut steering = steering();

        assert_eq!(
            steering.heard(struck(KeyCode::KEY_KP5, true), false, ms(0)),
            Some(vec![pressed(LEFT)])
        );
        assert_eq!(
            steering.heard(struck(KeyCode::KEY_KP5, false), true, ms(0)),
            Some(vec![released(LEFT)])
        );
    }

    #[test]
    fn minus_takes_the_right_button_and_zero_holds_it_until_the_point() {
        let mut steering = steering();

        let mut strikes = |key| {
            let heard = steering.heard(struck(key, true), false, ms(0)).unwrap();

            steering.heard(struck(key, false), false, ms(0));
            heard
        };

        assert!(strikes(KeyCode::KEY_KPMINUS).is_empty());
        assert_eq!(strikes(KeyCode::KEY_KP0), [pressed(RIGHT)]);
        assert!(strikes(KeyCode::KEY_KP0).is_empty());
        assert_eq!(strikes(KeyCode::KEY_KPDOT), [released(RIGHT)]);
    }

    #[test]
    fn any_keys_steer_it_and_what_is_held_is_let_go_of_with_everything_else() {
        const LEFTWARD: Steer = Steer::Goes { right: -1, down: 0 };

        let mut steering = Steering::default();

        assert_eq!(way(&steering.steered(LEFTWARD, true, ms(0))), (-2.0, 0.0));
        assert_eq!(
            steering.steered(Steer::Presses, true, ms(0)),
            [pressed(LEFT)]
        );
        assert_eq!(steering.let_go(), [released(LEFT)]);
        assert_eq!(steering.due(), None);
    }
}
