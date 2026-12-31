use std::{collections::VecDeque, time::Duration};

use super::Shell;

type Place = (f64, f64);

#[derive(Debug, Default)]
pub struct Shaken {
    is_heeded: bool,
    trail: VecDeque<(Place, Duration)>,
    last_at: Option<Duration>,
    grown: f64,
    stepped_at: Duration,
}

impl Shaken {
    pub const LARGEST: f64 = 4.0;

    const GROWS_FOR: Duration = Duration::from_millis(160);
    const STAYS_FOR: Duration = Duration::from_millis(600);

    fn larger(&self) -> f64 {
        let eased = self.grown * self.grown * (3.0 - 2.0 * self.grown);

        1.0 + (Self::LARGEST - 1.0) * eased
    }

    fn goes_to(&mut self, place: Place, now: Duration) {
        const REMEMBERED_FOR: Duration = Duration::from_secs(1);

        while self
            .trail
            .front()
            .is_some_and(|(_, at)| *at + REMEMBERED_FOR < now)
        {
            self.trail.pop_front();
        }

        if goes_straight_on(&self.trail, place) {
            self.trail.pop_back();
        }

        self.trail.push_back((place, now));

        if is_a_shake(&self.trail) {
            if self.grown == 0.0 {
                self.stepped_at = now;
            }

            self.last_at = Some(now);
        }
    }

    fn is_large_at(&self, now: Duration) -> bool {
        self.last_at.is_some_and(|at| now < at + Self::STAYS_FOR)
    }

    fn step(&mut self, now: Duration, moves: bool) -> bool {
        let before = self.grown;
        let turned_back_at = self
            .last_at
            .map(|at| at + Self::STAYS_FOR)
            .filter(|at| *at <= now)
            .unwrap_or_default();
        let gone = now
            .saturating_sub(self.stepped_at.max(turned_back_at))
            .as_secs_f64();
        let by = if moves {
            gone / Self::GROWS_FOR.as_secs_f64()
        } else {
            1.0
        };

        self.stepped_at = now;
        self.grown = if self.is_large_at(now) {
            (before + by).min(1.0)
        } else {
            (before - by).max(0.0)
        };

        if self.grown == 0.0 && !self.is_large_at(now) {
            self.last_at = None;
        }

        self.grown != before
    }

    fn steps_at(&self, now: Duration) -> Option<Duration> {
        const BETWEEN_STEPS: Duration = Duration::from_millis(7);

        let last_at = self.last_at?;

        Some(if self.grown == 1.0 && self.is_large_at(now) {
            last_at + Self::STAYS_FOR
        } else {
            now + BETWEEN_STEPS
        })
    }
}

impl Shell {
    pub fn enlarges_a_shaken_pointer(&mut self, is_heeded: bool) {
        if self.shaken.is_heeded != is_heeded {
            self.shaken = Shaken {
                is_heeded,
                ..Shaken::default()
            };
            self.has_the_pointer_moved = true;
        }
    }

    pub(super) fn pointer_is_larger_by(&self) -> f64 {
        self.shaken.larger()
    }

    pub(super) fn look_whether_the_pointer_is_shaken(&mut self) {
        if !self.shaken.is_heeded {
            return;
        }

        if self.seat.is_pressed() || self.is_dragging() {
            self.shaken.trail.clear();
        } else if let Some(place) = self.seat.place() {
            self.shaken.goes_to(place, self.now);
        }
    }

    pub(super) fn enlarge_the_pointer(&mut self) {
        if self.shaken.last_at.is_some() && self.shaken.step(self.now, self.moving.is_on()) {
            self.has_the_pointer_moved = true;
        }
    }

    pub(super) fn enlarges_the_pointer_next(&self) -> Option<Duration> {
        self.shaken.steps_at(self.now)
    }
}

fn goes_straight_on(trail: &VecDeque<(Place, Duration)>, to: Place) -> bool {
    let mut latest = trail.iter().rev().map(|(place, _)| *place);

    let Some((last, before)) = latest.next().zip(latest.next()) else {
        return false;
    };
    let goes_on = |before: f64, last: f64, to: f64| (last - before) * (to - last) >= 0.0;

    goes_on(before.0, last.0, to.0) && goes_on(before.1, last.1, to.1)
}

fn is_a_shake(trail: &VecDeque<(Place, Duration)>) -> bool {
    const LEAST_ACROSS: f64 = 100.0;
    const TIMES_ITS_ROOM: f64 = 4.0;

    let places = || trail.iter().map(|((x, y), _)| (*x, *y));
    let reach = |of: fn(Place) -> f64| {
        let (least, most) = places()
            .map(of)
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(least, most), at| {
                (least.min(at), most.max(at))
            });

        most - least
    };
    let across = reach(|(x, _)| x).hypot(reach(|(_, y)| y));
    let way: f64 = places()
        .zip(places().skip(1))
        .map(|((from_x, from_y), (x, y))| (x - from_x).hypot(y - from_y))
        .sum();

    across >= LEAST_ACROSS && way > across * TIMES_ITS_ROOM
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::Shaken;

    const fn ms(count: u64) -> Duration {
        Duration::from_millis(count)
    }

    fn moved_through(places: impl IntoIterator<Item = f64>, apart: u64) -> Shaken {
        let mut shaken = Shaken::default();

        for (at, x) in places.into_iter().enumerate() {
            shaken.goes_to((x, 300.0), ms(at as u64 * apart));
        }

        shaken
    }

    fn to_and_fro(times: usize) -> impl Iterator<Item = f64> {
        [100.0, 200.0, 300.0, 200.0].into_iter().cycle().take(times)
    }

    #[test]
    fn a_pointer_going_to_and_fro_quickly_is_shaken_and_a_long_or_slow_way_is_not() {
        let straight = (0..200).map(|step| f64::from(step) * 20.0);

        assert!(moved_through(to_and_fro(14), 30).last_at.is_some());
        assert!(moved_through(to_and_fro(14), 300).last_at.is_none());
        assert!(moved_through(straight, 5).last_at.is_none());
    }

    #[test]
    fn a_hand_that_trembles_does_not_shake() {
        let trembles = [100.0, 108.0].into_iter().cycle().take(100);

        assert!(moved_through(trembles, 8).last_at.is_none());
    }

    #[test]
    fn it_grows_stays_a_while_and_goes_back_to_rest() {
        let mut shaken = moved_through(to_and_fro(14), 30);

        let began = shaken.last_at.unwrap();

        shaken.stepped_at = began;

        assert!(shaken.step(began + ms(80), true));
        assert!(shaken.larger() > 1.0 && shaken.larger() < Shaken::LARGEST);

        shaken.step(began + ms(200), true);

        assert_eq!(shaken.larger(), Shaken::LARGEST);
        assert_eq!(shaken.steps_at(began + ms(200)), Some(began + ms(600)));

        shaken.step(began + ms(600), true);
        shaken.step(began + ms(900), true);

        assert_eq!(shaken.larger(), 1.0);
        assert_eq!(shaken.steps_at(began + ms(900)), None);
    }

    #[test]
    fn it_glides_back_although_nothing_moved_while_it_was_large() {
        let mut shaken = moved_through(to_and_fro(14), 30);

        let began = shaken.last_at.unwrap();

        shaken.stepped_at = began;
        shaken.step(began + ms(200), true);

        for after in [600, 640, 680] {
            shaken.step(began + ms(after), true);
        }

        assert!(shaken.larger() > 1.0 && shaken.larger() < Shaken::LARGEST);
        assert_eq!(shaken.steps_at(began + ms(680)), Some(began + ms(687)));
    }

    #[test]
    fn without_animations_it_is_large_and_small_at_once() {
        let mut shaken = moved_through(to_and_fro(14), 30);

        let began = shaken.last_at.unwrap();

        shaken.step(began, false);

        assert_eq!(shaken.larger(), Shaken::LARGEST);
    }
}
