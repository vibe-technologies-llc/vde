use std::{ops::Range, time::Duration};

use vde_config::{Bend, Easing};
use vde_core::{Point, Rect, Size};

const NUMBERS: usize = 9;
const LEFT: usize = 0;
const TOP: usize = 1;
const RIGHT: usize = 2;
const BOTTOM: usize = 3;
const CUT_RIGHT: usize = 7;
const CUT_BOTTOM: usize = 8;
const CUTS: Range<usize> = 5..NUMBERS;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cut {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub area: Rect,
    pub opacity: f32,
    pub cut: Cut,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Curve {
    Chosen(Easing, Bend),
    Settles,
    Leaves,
    Evenly,
    IntoTheButton,
    OutOfTheButton,
    FadesLate,
    ShowsEarly,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum By {
    Spring {
        quickness: f64,
        damping: f64,
        lead: f64,
        after: f64,
    },
    Curve {
        lasts: Duration,
        curve: Curve,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moves {
    pub left: By,
    pub top: By,
    pub right: By,
    pub bottom: By,
    pub opacity: By,
    pub cut: By,
}

#[derive(Clone, Copy, Debug)]
struct Track {
    from: f64,
    speed: Option<f64>,
    by: By,
}

#[derive(Clone, Copy, Debug)]
pub struct Start {
    at: [f64; NUMBERS],
    speed: Option<[f64; NUMBERS]>,
}

#[derive(Clone, Copy, Debug)]
pub struct Course {
    tracks: [Track; NUMBERS],
    began: Duration,
    until: Duration,
    pace: f64,
    pub within: Option<Rect>,
    rests_cut: Cut,
}

#[derive(Clone, Copy, Debug)]
pub struct Run {
    track: Track,
    to: f64,
    began: Duration,
    until: Duration,
    pace: f64,
}

impl Cut {
    pub const NONE: Self = Self {
        left: 0.0,
        top: 0.0,
        right: 0.0,
        bottom: 0.0,
    };

    pub const AROUND: f64 = 48.0;

    pub fn showing(shown: Rect, of: Rect) -> Self {
        let beyond = |length: i32| f64::from(length) + Self::AROUND;

        Self {
            left: beyond(shown.origin.x - of.origin.x),
            top: beyond(shown.origin.y - of.origin.y),
            right: beyond(of.right() - shown.right()),
            bottom: beyond(of.bottom() - shown.bottom()),
        }
    }

    pub fn shows_of(self, area: Rect) -> Option<Rect> {
        const FAR: f64 = 8192.0;
        const HARDLY: f64 = 0.5;

        let is_cut = |length: f64| length > HARDLY;
        let outside = |length: f64| {
            if is_cut(length) {
                Self::AROUND - length
            } else {
                FAR
            }
        };

        [self.left, self.top, self.right, self.bottom]
            .into_iter()
            .any(is_cut)
            .then(|| {
                let left = (f64::from(area.origin.x) - outside(self.left)).round() as i32;
                let top = (f64::from(area.origin.y) - outside(self.top)).round() as i32;
                let right = (f64::from(area.right()) + outside(self.right)).round() as i32;
                let bottom = (f64::from(area.bottom()) + outside(self.bottom)).round() as i32;

                Rect::new(left, top, (right - left).max(0), (bottom - top).max(0))
            })
    }
}

impl Look {
    pub const fn whole(area: Rect) -> Self {
        Self {
            area,
            opacity: 1.0,
            cut: Cut::NONE,
        }
    }

    #[must_use]
    pub const fn unseen(self) -> Self {
        Self {
            opacity: 0.0,
            ..self
        }
    }

    pub fn is_seen_by(self) -> f32 {
        const HARDLY: f32 = 0.12;

        ((self.opacity - HARDLY) / (1.0 - 2.0 * HARDLY)).clamp(0.0, 1.0)
    }

    fn numbers(self) -> [f64; NUMBERS] {
        let Cut {
            left,
            top,
            right,
            bottom,
        } = self.cut;

        [
            self.area.origin.x.into(),
            self.area.origin.y.into(),
            self.area.right().into(),
            self.area.bottom().into(),
            self.opacity.into(),
            left,
            top,
            right,
            bottom,
        ]
    }

    fn of_numbers(numbers: [f64; NUMBERS]) -> Self {
        let [left, top, right, bottom, opacity, ..] = numbers;
        let [.., cut_left, cut_top, cut_right, cut_bottom] = numbers;

        let (x, y) = (left.round() as i32, top.round() as i32);

        Self {
            area: Rect::new(
                x,
                y,
                (right.round() as i32 - x).max(0),
                (bottom.round() as i32 - y).max(0),
            ),
            opacity: opacity.clamp(0.0, 1.0) as f32,
            cut: Cut {
                left: cut_left,
                top: cut_top,
                right: cut_right,
                bottom: cut_bottom,
            },
        }
    }
}

impl From<Look> for Start {
    fn from(look: Look) -> Self {
        Self {
            at: look.numbers(),
            speed: None,
        }
    }
}

impl Start {
    pub fn look(&self) -> Look {
        Look::of_numbers(self.at)
    }

    #[must_use]
    pub fn cut_at_least(mut self, cut: Cut) -> Self {
        let Cut {
            left,
            top,
            right,
            bottom,
        } = cut;

        for (at, least) in self.at[CUTS].iter_mut().zip([left, top, right, bottom]) {
            *at = at.max(least);
        }

        self
    }

    #[must_use]
    pub fn sized(mut self, size: Size) -> Self {
        self.at[RIGHT] = self.at[LEFT] + f64::from(size.width);
        self.at[BOTTOM] = self.at[TOP] + f64::from(size.height);
        self.at[CUTS].fill(0.0);

        if let Some(speed) = &mut self.speed {
            speed[RIGHT] = speed[LEFT];
            speed[BOTTOM] = speed[TOP];
            speed[CUTS].fill(0.0);
        }

        self
    }

    #[must_use]
    pub fn sized_about_the_middle(mut self, size: Size) -> Self {
        let halves = [f64::from(size.width) / 2.0, f64::from(size.height) / 2.0];

        for ((first, last), half) in [(LEFT, RIGHT), (TOP, BOTTOM)].into_iter().zip(halves) {
            let middle = f64::midpoint(self.at[first], self.at[last]);

            self.at[first] = middle - half;
            self.at[last] = middle + half;

            if let Some(speed) = &mut self.speed {
                let both = f64::midpoint(speed[first], speed[last]);

                speed[first] = both;
                speed[last] = both;
            }
        }

        self
    }

    #[must_use]
    pub fn uncovering(mut self, size: Size) -> Self {
        let lengths = [f64::from(size.width), f64::from(size.height)];

        for ((first, last, cut), length) in [(LEFT, RIGHT, CUT_RIGHT), (TOP, BOTTOM, CUT_BOTTOM)]
            .into_iter()
            .zip(lengths)
        {
            let hidden = (self.at[cut] - Cut::AROUND).max(0.0);
            let seen = self.at[last] - hidden - self.at[first];
            let is_hidden = hidden > 0.0;

            self.at[cut] = 0.0;
            self.at[last] = self.at[first] + seen;

            if let Some(speed) = &mut self.speed {
                if is_hidden {
                    speed[last] -= speed[cut];
                }

                speed[cut] = 0.0;
            }

            self.at[last] = self.at[first] + length;

            if length > seen {
                self.at[cut] = length - seen + Cut::AROUND;

                if let Some(speed) = &mut self.speed {
                    speed[cut] = speed[first] - speed[last];
                }
            }

            if let Some(speed) = &mut self.speed {
                speed[last] = speed[first];
            }
        }

        self
    }
}

impl By {
    pub const fn spring(quickness: f64) -> Self {
        Self::Spring {
            quickness,
            damping: 1.0,
            lead: 0.0,
            after: 0.0,
        }
    }

    #[must_use]
    pub const fn led(self, by: f64) -> Self {
        match self {
            Self::Spring {
                quickness,
                damping,
                after,
                ..
            } => Self::Spring {
                quickness,
                damping,
                lead: by,
                after,
            },
            curve @ Self::Curve { .. } => curve,
        }
    }

    #[must_use]
    pub const fn damped(self, by: f64) -> Self {
        match self {
            Self::Spring {
                quickness,
                lead,
                after,
                ..
            } => Self::Spring {
                quickness,
                damping: by,
                lead,
                after,
            },
            curve @ Self::Curve { .. } => curve,
        }
    }

    #[must_use]
    pub const fn after(self, seconds: f64) -> Self {
        match self {
            Self::Spring {
                quickness,
                damping,
                lead,
                ..
            } => Self::Spring {
                quickness,
                damping,
                lead,
                after: seconds,
            },
            curve @ Self::Curve { .. } => curve,
        }
    }
}

impl Moves {
    pub const fn by(all: By) -> Self {
        Self {
            left: all,
            top: all,
            right: all,
            bottom: all,
            opacity: all,
            cut: all,
        }
    }

    #[must_use]
    pub const fn fading(self, opacity: By) -> Self {
        Self { opacity, ..self }
    }

    #[must_use]
    pub const fn unrolling(self, cut: By) -> Self {
        Self { cut, ..self }
    }

    const fn all(&self) -> [By; NUMBERS] {
        [
            self.left,
            self.top,
            self.right,
            self.bottom,
            self.opacity,
            self.cut,
            self.cut,
            self.cut,
            self.cut,
        ]
    }
}

impl Track {
    fn at(&self, to: f64, gone: f64, pace: f64) -> f64 {
        match self.by {
            By::Spring {
                quickness,
                damping,
                lead,
                after,
            } => {
                let time = gone * pace - after;

                if time <= 0.0 {
                    return self.from;
                }

                let away = self.from - to;
                let speed = self.speed.unwrap_or(-lead * quickness * away);

                if damping >= 1.0 {
                    to + (away + (speed + quickness * away) * time) * (-quickness * time).exp()
                } else {
                    let turns = quickness * (1.0 - damping * damping).sqrt();
                    let (sine, cosine) = (turns * time).sin_cos();

                    to + (-damping * quickness * time).exp()
                        * (away * cosine + (speed + damping * quickness * away) / turns * sine)
                }
            }

            By::Curve { lasts, curve } => {
                let share = (gone / lasts.as_secs_f64().max(f64::EPSILON)).min(1.0);

                self.from + (to - self.from) * curve.of(share)
            }
        }
    }

    fn speed_at(&self, to: f64, gone: f64, pace: f64) -> f64 {
        const SOON: f64 = 0.0005;

        (self.at(to, gone + SOON / pace, pace) - self.at(to, gone, pace)) / SOON
    }

    fn rests_after(&self, to: f64, near: f64, pace: f64) -> Duration {
        const EACH: f64 = 0.004;
        const AT_MOST: f64 = 2.0;

        match self.by {
            By::Curve { lasts, .. } => lasts,

            By::Spring {
                quickness,
                damping,
                lead,
                after,
            } => {
                let away = self.from - to;
                let speed = self.speed.unwrap_or(-lead * quickness * away);

                let pushed = (speed + damping * quickness * away).abs();
                let left = |time: f64| {
                    let swing = if damping >= 1.0 {
                        pushed * time
                    } else {
                        pushed / (quickness * (1.0 - damping * damping).sqrt())
                    };

                    (away.abs() + swing) * (-damping * quickness * time).exp()
                };
                let mut time = 0.0;

                while time < AT_MOST && left(time) > near {
                    time += EACH;
                }

                if time == 0.0 {
                    Duration::ZERO
                } else {
                    Duration::from_secs_f64((after + time) / pace)
                }
            }
        }
    }
}

impl Curve {
    fn of(self, gone: f64) -> f64 {
        const STAYS_SEEN_FOR: f64 = 0.45;
        const IS_SEEN_AFTER: f64 = 0.35;

        match self {
            Self::Chosen(easing, own) => easing.of(gone, &own),
            Self::Settles => 1.0 - (1.0 - gone).powi(3),
            Self::Leaves => 1.0 - (1.0 - gone).powi(2),
            Self::Evenly => gone * gone * (3.0 - 2.0 * gone),
            Self::OutOfTheButton => 1.0 - (1.0 - gone).powi(4),

            Self::IntoTheButton => {
                let begun = gone * gone * (3.0 - 2.0 * gone);

                1.0 - (1.0 - begun).powf(1.5)
            }

            Self::FadesLate => ((gone - STAYS_SEEN_FOR) / (1.0 - STAYS_SEEN_FOR))
                .max(0.0)
                .powi(2),
            Self::ShowsEarly => (gone / IS_SEEN_AFTER).min(1.0),
        }
    }
}

impl Course {
    pub fn begun(start: Start, to: Look, moves: &Moves, (now, pace): (Duration, f64)) -> Self {
        const HEAD_START: Duration = Duration::from_millis(6);

        let began = if start.speed.is_some() {
            now
        } else {
            now.saturating_sub(HEAD_START)
        };

        const NEAR: [f64; NUMBERS] = [0.4, 0.4, 0.4, 0.4, 0.004, 0.4, 0.4, 0.4, 0.4];

        let by = moves.all();
        let tracks: [Track; NUMBERS] = std::array::from_fn(|place| Track {
            from: start.at[place],
            speed: start.speed.map(|speed| speed[place]),
            by: by[place],
        });

        let lasts = tracks
            .iter()
            .zip(to.numbers())
            .zip(NEAR)
            .map(|((track, to), near)| track.rests_after(to, near, pace))
            .max()
            .unwrap_or_default();

        Self {
            tracks,
            began,
            until: began.saturating_add(lasts),
            pace,
            within: None,
            rests_cut: to.cut,
        }
    }

    pub fn carried_by(&mut self, by: Point) {
        for (sides, by) in [([LEFT, RIGHT], by.x), ([TOP, BOTTOM], by.y)] {
            for side in sides {
                self.tracks[side].from += f64::from(by);
            }
        }

        self.within = None;
    }

    pub fn leads_to_another(&mut self, before: Rect, now: Rect) {
        let (before, now) = (Look::whole(before).numbers(), Look::whole(now).numbers());

        for side in [LEFT, TOP, RIGHT, BOTTOM] {
            self.tracks[side].from += now[side] - before[side];
        }
    }

    #[must_use]
    pub const fn seen_within(self, within: Option<Rect>) -> Self {
        Self { within, ..self }
    }

    pub const fn is_over(&self, now: Duration) -> bool {
        now.as_nanos() >= self.until.as_nanos()
    }

    pub fn look(&self, to: Look, now: Duration) -> Look {
        if self.is_over(now) {
            to
        } else {
            let gone = now.saturating_sub(self.began).as_secs_f64();

            Look::of_numbers(self.numbers(self.goal(to), gone))
        }
    }

    pub fn turned(&self, to: Look, now: Duration) -> Start {
        if self.is_over(now) {
            return Start::from(to);
        }

        let gone = now.saturating_sub(self.began).as_secs_f64();
        let to = self.goal(to);

        let at = self.numbers(to, gone);
        let to = to.numbers();

        Start {
            at,
            speed: Some(std::array::from_fn(|place| {
                self.tracks[place].speed_at(to[place], gone, self.pace)
            })),
        }
    }

    const fn goal(&self, to: Look) -> Look {
        Look {
            cut: self.rests_cut,
            ..to
        }
    }

    fn numbers(&self, to: Look, gone: f64) -> [f64; NUMBERS] {
        let to = to.numbers();

        std::array::from_fn(|place| self.tracks[place].at(to[place], gone, self.pace))
    }
}

impl Run {
    pub fn begun(from: f64, to: f64, by: By, (now, pace): (Duration, f64)) -> Self {
        Self::of(
            Track {
                from,
                speed: None,
                by,
            },
            to,
            (now, pace),
        )
    }

    fn of(track: Track, to: f64, (now, pace): (Duration, f64)) -> Self {
        const NEAR: f64 = 0.001;

        Self {
            track,
            to,
            began: now,
            until: now.saturating_add(track.rests_after(to, NEAR, pace)),
            pace,
        }
    }

    pub fn is_over(&self, now: Duration) -> bool {
        now >= self.until
    }

    pub fn at(&self, now: Duration) -> f64 {
        if self.is_over(now) {
            self.to
        } else {
            self.track.at(self.to, self.gone(now), self.pace)
        }
    }

    #[must_use]
    pub fn turned(&self, to: f64, by: By, now: Duration) -> Self {
        let speed =
            (!self.is_over(now)).then(|| self.track.speed_at(self.to, self.gone(now), self.pace));

        Self::of(
            Track {
                from: self.at(now),
                speed,
                by,
            },
            to,
            (now, self.pace),
        )
    }

    fn gone(&self, now: Duration) -> f64 {
        now.saturating_sub(self.began).as_secs_f64()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use vde_core::{Rect, Size};

    use super::{By, Course, Cut, Look, Moves, Run, Start};

    const HERE: Look = Look::whole(Rect::new(0, 0, 100, 100));
    const THERE: Look = Look::whole(Rect::new(1000, 0, 100, 100));
    const FLOW: By = By::spring(24.0).damped(0.84).led(0.45);

    fn millis(millis: u64) -> Duration {
        Duration::from_millis(millis)
    }

    #[test]
    fn what_is_hardly_there_is_not_seen_and_what_is_hardly_gone_is_seen_whole() {
        let seen = |opacity: f32| Look { opacity, ..THERE }.is_seen_by();

        assert_eq!([0.0, 0.1, 0.9, 1.0].map(seen), [0.0, 0.0, 1.0, 1.0]);
        assert!((seen(0.5) - 0.5).abs() < 0.001);
        assert!(seen(0.3) < seen(0.7));
    }

    #[test]
    fn a_spring_arrives_and_only_a_soft_one_goes_past_its_goal_by_a_hair() {
        let farthest = |by: By| {
            let course = Course::begun(Start::from(HERE), THERE, &Moves::by(by), (millis(0), 1.0));

            assert!(!course.is_over(millis(100)));
            assert!(course.is_over(millis(600)));
            assert_eq!(course.look(THERE, millis(600)), THERE);

            (0..600)
                .map(|at| course.look(THERE, millis(at)).area.origin.x)
                .max()
                .unwrap()
        };

        assert_eq!(farthest(By::spring(28.0).led(0.3)), 1000);
        assert!((1003..1020).contains(&farthest(FLOW)), "{}", farthest(FLOW));
    }

    #[test]
    fn what_turns_back_half_way_keeps_its_place_and_its_speed() {
        let moves = Moves::by(By::spring(28.0));
        let course = Course::begun(Start::from(HERE), THERE, &moves, (millis(0), 1.0));
        let at = |course: &Course, to: Look, now: u64| course.look(to, millis(now)).area.origin.x;

        let turned = Course::begun(
            course.turned(THERE, millis(60)),
            HERE,
            &moves,
            (millis(60), 1.0),
        );

        assert_eq!(at(&turned, HERE, 60), at(&course, THERE, 60));
        assert!(at(&turned, HERE, 64) > at(&course, THERE, 60));
        assert_eq!(at(&turned, HERE, 700), 0);
    }

    #[test]
    fn a_delay_and_the_pace_count_for_all_of_a_course() {
        let moves = Moves::by(By::spring(40.0)).fading(By::spring(40.0).after(0.1));
        let slow = Course::begun(Start::from(HERE), THERE.unseen(), &moves, (millis(0), 0.5));

        assert_eq!(slow.look(THERE.unseen(), millis(190)).opacity, 1.0);
        assert!(slow.look(THERE.unseen(), millis(260)).opacity < 1.0);
        assert!(slow.look(THERE.unseen(), millis(190)).area.origin.x > 850);
    }

    #[test]
    fn what_is_cut_shows_the_rest_and_what_is_not_shows_its_shadow_too() {
        let area = Rect::new(10, 20, 100, 50);
        let cut = |top: f64, bottom: f64| Cut {
            top,
            bottom,
            ..Cut::NONE
        };
        let shown = |cut: Cut| cut.shows_of(area).unwrap();

        assert_eq!(Cut::NONE.shows_of(area), None);
        assert_eq!(cut(-9.0, 0.0).shows_of(area), None);
        assert_eq!(shown(cut(0.0, Cut::AROUND + 20.0)).bottom(), 50);
        assert_eq!(shown(cut(Cut::AROUND, 0.0)).origin.y, 20);
        assert!(shown(cut(Cut::AROUND, 0.0)).bottom() > 1000);
        assert_eq!(shown(cut(0.0, 8.0)).bottom(), 110);
    }

    #[test]
    fn a_bigger_picture_is_uncovered_and_a_smaller_one_is_there_at_its_own_size() {
        let start = Start::from(HERE).uncovering(Size {
            width: 300,
            height: 60,
        });
        let look = start.look();

        assert_eq!(look.area, Rect::new(0, 0, 300, 60));
        assert_eq!(look.cut.shows_of(look.area).unwrap().right(), 100);

        let again = start.uncovering(Size {
            width: 80,
            height: 60,
        });

        assert_eq!(again.look(), Look::whole(Rect::new(0, 0, 80, 60)));
    }

    #[test]
    fn one_number_turns_back_without_a_jump() {
        let run = Run::begun(0.0, 1.0, FLOW, (millis(0), 1.0));
        let turned = run.turned(0.0, FLOW, millis(40));

        assert!((run.at(millis(40)) - turned.at(millis(40))).abs() < 1e-9);
        assert!(turned.at(millis(43)) > run.at(millis(40)));
        assert_eq!(turned.at(millis(900)), 0.0);
        assert!(turned.is_over(millis(900)));
    }
}
