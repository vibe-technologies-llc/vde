use std::time::Duration;

use crate::{
    device::{Drives, Gesture, Input},
    motion::{Haste, Manner, Pace, touchpad_factor},
};

pub const MOST_FINGERS: usize = 10;

const LEFT: u16 = 0x110;
const RIGHT: u16 = 0x111;
const MIDDLE: u16 = 0x112;
const PIXELS_OF_A_MM: f64 = 11.7;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Clicks {
    #[default]
    ByFingers,
    ByPlace,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TouchManner {
    pub is_on: bool,
    pub moves: Manner,
    pub taps: bool,
    pub drags_after_a_tap: bool,
    pub clicks: Clicks,
    pub rests_while_typing: bool,
}

impl Default for TouchManner {
    fn default() -> Self {
        Self {
            is_on: true,
            moves: Manner {
                pace: Pace::Grows,
                scrolls_naturally: true,
                ..Manner::default()
            },
            taps: true,
            drags_after_a_tap: true,
            clicks: Clicks::ByFingers,
            rests_while_typing: true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sheet {
    pub least: (f64, f64),
    pub size: (f64, f64),
    pub per_mm: (f64, f64),
    pub is_one_button: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Finger {
    is_down: bool,
    is_new: bool,
    is_a_palm: bool,
    came_with_typing: bool,
    at: (f64, f64),
    before: (f64, f64),
    began: (f64, f64),
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Does {
    #[default]
    Nothing,
    Undecided,
    Moves,
    Scrolls,
    Swipes {
        fingers: u32,
    },
    Pinches {
        fingers: u32,
        apart: f64,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Tapped {
    #[default]
    Not,
    Holds {
        until: Duration,
    },
    Drags,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Rest {
    fingers: u32,
    since: Duration,
    is_told: bool,
}

#[derive(Clone, Debug)]
pub struct Touchpad {
    pub manner: TouchManner,
    sheet: Sheet,
    fingers: [Finger; MOST_FINGERS],
    slot: usize,
    does: Does,
    down: usize,
    rests: Option<Rest>,
    since: Duration,
    most: usize,
    has_moved: bool,
    tapped: Tapped,
    clicked: Option<u16>,
    has_clicked: bool,
    typed_until: Duration,
    haste: Haste,
}

impl Touchpad {
    pub fn of(sheet: Sheet) -> Self {
        Self {
            manner: TouchManner::default(),
            sheet,
            fingers: [Finger::default(); MOST_FINGERS],
            slot: 0,
            does: Does::Nothing,
            down: 0,
            rests: None,
            since: Duration::ZERO,
            most: 0,
            has_moved: false,
            tapped: Tapped::Not,
            clicked: None,
            has_clicked: false,
            typed_until: Duration::ZERO,
            haste: Haste::default(),
        }
    }

    pub const fn turns_to(&mut self, slot: usize) {
        self.slot = slot;
    }

    pub fn touches(&mut self, is_down: bool) {
        if let Some(finger) = self.fingers.get_mut(self.slot) {
            finger.is_new |= is_down && !finger.is_down;
            finger.is_down = is_down;
        }
    }

    pub fn is_across(&mut self, x: i32) {
        let x = (f64::from(x) - self.sheet.least.0) / self.sheet.per_mm.0;

        if let Some(finger) = self.fingers.get_mut(self.slot) {
            finger.at.0 = x;
        }
    }

    pub fn is_down(&mut self, y: i32) {
        let y = (f64::from(y) - self.sheet.least.1) / self.sheet.per_mm.1;

        if let Some(finger) = self.fingers.get_mut(self.slot) {
            finger.at.1 = y;
        }
    }

    pub const fn is_a_palm(&mut self) {
        if self.slot < MOST_FINGERS {
            self.fingers[self.slot].is_a_palm = true;
        }
    }

    pub fn a_key_was_pressed(&mut self, now: Duration) {
        const UNTIL_HANDS_REST: Duration = Duration::from_millis(350);

        if self.manner.rests_while_typing {
            self.typed_until = now + UNTIL_HANDS_REST;
        }
    }

    pub fn due(&self) -> Option<Duration> {
        let tap = match self.tapped {
            Tapped::Holds { until } => Some(until),
            _ => None,
        };

        tap.into_iter().chain(self.rest_due()).min()
    }

    fn rest_due(&self) -> Option<Duration> {
        const RESTS_AFTER: Duration = Duration::from_millis(40);

        self.rests
            .filter(|rest| !rest.is_told && self.does == Does::Undecided)
            .map(|rest| rest.since + RESTS_AFTER)
    }

    pub fn is_due(&mut self, now: Duration, inputs: &mut Vec<Input>) {
        if let Tapped::Holds { until } = self.tapped
            && until <= now
        {
            self.tapped = Tapped::Not;
            inputs.push(button(LEFT, false));
        }

        if self.rest_due().is_some_and(|due| due <= now)
            && let Some(rest) = &mut self.rests
        {
            rest.is_told = true;
            inputs.push(Input::Gesture(Gesture::HoldBegins {
                fingers: rest.fingers,
            }));
        }
    }

    pub fn is_pressed(&mut self, is_pressed: bool, inputs: &mut Vec<Input>) {
        if !self.manner.is_on {
            return;
        }

        if is_pressed {
            let code = self.button_below();

            self.rests_no_more(true, inputs);
            self.leave_what_it_does(inputs, true);
            self.let_go_of_a_tap(inputs);
            self.clicked = Some(code);
            self.has_clicked = true;
            inputs.push(button(code, true));
        } else if let Some(code) = self.clicked.take() {
            inputs.push(button(code, false));
        }
    }

    pub fn finish(&mut self, now: Duration, inputs: &mut Vec<Input>) {
        self.greet_the_new(now);

        if self.manner.is_on {
            self.follow(now, inputs);
        }

        for finger in &mut self.fingers {
            finger.before = finger.at;
            finger.is_a_palm &= finger.is_down;
        }
    }

    fn greet_the_new(&mut self, now: Duration) {
        const EDGE: f64 = 0.05;

        let width = self.sheet.size.0 / self.sheet.per_mm.0;
        let is_typing = now < self.typed_until;

        for finger in self.fingers.iter_mut().filter(|finger| finger.is_new) {
            let share = finger.at.0 / width;

            finger.is_new = false;
            finger.before = finger.at;
            finger.began = finger.at;

            let is_at_the_edge = !(EDGE..=1.0 - EDGE).contains(&share);

            finger.came_with_typing = is_typing && !finger.is_a_palm && !is_at_the_edge;
            finger.is_a_palm |= is_typing || is_at_the_edge;
        }

        for finger in &mut self.fingers {
            const LEAVES_THE_EDGE: f64 = 12.0;
            const POINTS_WHILE_TYPING: f64 = 8.0;
            const POINTS: f64 = 2.0;

            let went = (finger.at.0 - finger.began.0, finger.at.1 - finger.began.1);
            let is_meant = match (finger.came_with_typing, is_typing) {
                (true, true) => length(went) > POINTS_WHILE_TYPING,
                (true, false) => length(went) > POINTS,
                (false, _) => !is_typing && went.0.abs() > LEAVES_THE_EDGE,
            };

            if finger.is_a_palm && is_meant {
                finger.is_a_palm = false;
                finger.before = finger.at;
            }
        }
    }

    fn follow(&mut self, now: Duration, inputs: &mut Vec<Input>) {
        const TAKES_AS_ONE: Duration = Duration::from_millis(60);

        let mut down: Vec<Finger> = self
            .fingers
            .iter()
            .filter(|finger| finger.is_down && !finger.is_a_palm)
            .copied()
            .collect();

        let count = down.len();

        if count != self.down {
            self.others_rest(count, now, inputs);
        }

        if count == 0 {
            if self.does != Does::Nothing {
                self.lift(now, inputs);
            }

            return;
        }

        if self.does == Does::Nothing {
            self.does = Does::Undecided;
            self.since = now;
            self.most = 0;
            self.has_moved = false;
            self.has_clicked = self.clicked.is_some();
            self.haste.forget();

            if let Tapped::Holds { .. } = self.tapped {
                self.tapped = Tapped::Drags;
            }
        }

        if count != self.most_now() && !matches!(self.does, Does::Undecided) {
            let is_early = now.saturating_sub(self.since) < TAKES_AS_ONE;
            let was_moving = self.does == Does::Moves;

            if count > self.most || !was_moving || is_early {
                self.leave_what_it_does(inputs, false);
                self.does = Does::Undecided;
                self.haste.forget();

                for finger in &mut self.fingers {
                    finger.began = finger.at;
                }

                for finger in &mut down {
                    finger.began = finger.at;
                }
            }
        }

        self.most = self.most.max(count);

        if self.does == Does::Undecided {
            self.decide(&down, inputs);
        }

        self.do_it(&down, now, inputs);
    }

    fn others_rest(&mut self, count: usize, now: Duration, inputs: &mut Vec<Input>) {
        let has_landed = count > std::mem::replace(&mut self.down, count);

        self.rests_no_more(has_landed, inputs);

        if has_landed && self.clicked.is_none() && self.tapped == Tapped::Not {
            self.rests = Some(Rest {
                fingers: count as u32,
                since: now,
                is_told: false,
            });
        }
    }

    fn rests_no_more(&mut self, is_cancelled: bool, inputs: &mut Vec<Input>) {
        if self.rests.take().is_some_and(|rest| rest.is_told) {
            inputs.push(Input::Gesture(Gesture::HoldEnds { is_cancelled }));
        }
    }

    fn most_now(&self) -> usize {
        match self.does {
            Does::Nothing | Does::Undecided => 0,
            Does::Moves => 1,
            Does::Scrolls => 2,
            Does::Swipes { fingers } | Does::Pinches { fingers, .. } => fingers as usize,
        }
    }

    fn decide(&mut self, down: &[Finger], inputs: &mut Vec<Input>) {
        const STARTS_TO_MOVE: f64 = 0.6;
        const STARTS_TO_SCROLL: f64 = 1.2;
        const STARTS_TO_PINCH: f64 = 2.5;
        const PARTS_WAYS: f64 = 0.0;

        let went = |finger: &Finger| (finger.at.0 - finger.began.0, finger.at.1 - finger.began.1);
        let farthest = down
            .iter()
            .map(|finger| length(went(finger)))
            .fold(0.0, f64::max);

        if self.clicked.is_some() || down.len() == 1 {
            if farthest > STARTS_TO_MOVE {
                self.rests_no_more(true, inputs);
                self.does = Does::Moves;
                self.has_moved = true;
            }

            return;
        }

        if farthest < STARTS_TO_SCROLL {
            return;
        }

        self.rests_no_more(true, inputs);

        let (first, last) = (went(&down[0]), went(&down[down.len() - 1]));

        let agree = first.0 * last.0 + first.1 * last.1;
        let fingers = down.len() as u32;
        let (apart, _) = spread(down, |finger| finger.at);
        let (was_apart, _) = spread(down, |finger| finger.began);

        self.has_moved = true;

        if agree <= PARTS_WAYS && (apart - was_apart).abs() > STARTS_TO_PINCH {
            self.does = Does::Pinches { fingers, apart };
            inputs.push(Input::Gesture(Gesture::PinchBegins { fingers }));
        } else if fingers == 2 && agree > PARTS_WAYS {
            self.does = Does::Scrolls;
        } else if fingers > 2 {
            self.does = Does::Swipes { fingers };
            inputs.push(Input::Gesture(Gesture::SwipeBegins { fingers }));
        }
    }

    fn do_it(&mut self, down: &[Finger], now: Duration, inputs: &mut Vec<Input>) {
        const MM_PER_S: f64 = 1000.0;

        let steps = || {
            down.iter()
                .map(|finger| (finger.at.0 - finger.before.0, finger.at.1 - finger.before.1))
        };
        let together = steps().fold((0.0, 0.0), |sum, step| (sum.0 + step.0, sum.1 + step.1));
        let share = down.len() as f64;

        let mean = (together.0 / share, together.1 / share);

        match self.does {
            Does::Nothing | Does::Undecided => {}

            Does::Moves => {
                let step = steps()
                    .max_by(|first, second| length(*first).total_cmp(&length(*second)))
                    .unwrap_or_default();
                let haste = self.haste.after(length(step), now) * MM_PER_S;

                if step != (0.0, 0.0) {
                    let factor = touchpad_factor(&self.manner.moves, haste) * PIXELS_OF_A_MM;

                    inputs.push(Input::Moved {
                        right: step.0 * factor,
                        down: step.1 * factor,
                        bare: (step.0 * PIXELS_OF_A_MM, step.1 * PIXELS_OF_A_MM),
                    });
                }
            }

            Does::Scrolls => {
                if mean != (0.0, 0.0) {
                    let scrolled = |by: f64| self.manner.moves.scrolled(by) * PIXELS_OF_A_MM;

                    inputs.push(Input::Glided {
                        right: scrolled(mean.0),
                        down: scrolled(mean.1),
                        by: Drives::Fingers,
                        is_inverted: self.manner.moves.scrolls_naturally,
                    });
                }
            }

            Does::Swipes { .. } => {
                if mean != (0.0, 0.0) {
                    inputs.push(Input::Gesture(Gesture::Swiped {
                        right: mean.0 * PIXELS_OF_A_MM,
                        down: mean.1 * PIXELS_OF_A_MM,
                    }));
                }
            }

            Does::Pinches { apart, .. } => {
                let (now_apart, now_angle) = spread(down, |finger| finger.at);
                let (_, before) = spread(down, |finger| finger.before);

                if steps().any(|step| step != (0.0, 0.0)) {
                    inputs.push(Input::Gesture(Gesture::Pinched {
                        right: mean.0 * PIXELS_OF_A_MM,
                        down: mean.1 * PIXELS_OF_A_MM,
                        scale: now_apart / apart.max(1.0),
                        turned: turned_by(before, now_angle),
                    }));
                }
            }
        }
    }

    fn lift(&mut self, now: Duration, inputs: &mut Vec<Input>) {
        const LONGEST_TAP: Duration = Duration::from_millis(180);
        const NEXT_TOUCH_DRAGS: Duration = Duration::from_millis(150);

        let was_short = now.saturating_sub(self.since) < LONGEST_TAP;
        let was_a_tap = self.manner.taps && was_short && !self.has_moved && !self.has_clicked;

        self.leave_what_it_does(inputs, false);
        self.does = Does::Nothing;

        if self.tapped == Tapped::Drags {
            self.tapped = Tapped::Not;
            inputs.push(button(LEFT, false));

            if was_a_tap && self.most == 1 {
                inputs.push(button(LEFT, true));
                inputs.push(button(LEFT, false));
            }

            return;
        }

        if !was_a_tap {
            return;
        }

        let code = match self.most {
            1 => LEFT,
            2 => RIGHT,
            3 => MIDDLE,
            _ => return,
        };

        inputs.push(button(code, true));

        if code == LEFT && self.manner.drags_after_a_tap {
            self.tapped = Tapped::Holds {
                until: now + NEXT_TOUCH_DRAGS,
            };
        } else {
            inputs.push(button(code, false));
        }
    }

    fn leave_what_it_does(&mut self, inputs: &mut Vec<Input>, is_cancelled: bool) {
        match std::mem::take(&mut self.does) {
            Does::Nothing => return,
            Does::Undecided | Does::Moves => {}
            Does::Scrolls => inputs.push(Input::GlideEnds(Drives::Fingers)),

            Does::Swipes { .. } => {
                inputs.push(Input::Gesture(Gesture::SwipeEnds { is_cancelled }));
            }

            Does::Pinches { .. } => {
                inputs.push(Input::Gesture(Gesture::PinchEnds { is_cancelled }));
            }
        }

        self.does = Does::Undecided;
    }

    fn let_go_of_a_tap(&mut self, inputs: &mut Vec<Input>) {
        if self.tapped != Tapped::Not {
            self.tapped = Tapped::Not;
            inputs.push(button(LEFT, false));
        }
    }

    fn button_below(&self) -> u16 {
        const LOWER: f64 = 0.8;

        if !self.sheet.is_one_button {
            return LEFT;
        }

        let down = || {
            self.fingers
                .iter()
                .filter(|finger| finger.is_down && !finger.is_a_palm)
        };

        if self.manner.clicks == Clicks::ByFingers {
            return match down().count() {
                2 => RIGHT,
                3 => MIDDLE,
                _ => LEFT,
            };
        }

        let (width, height) = (
            self.sheet.size.0 / self.sheet.per_mm.0,
            self.sheet.size.1 / self.sheet.per_mm.1,
        );

        let lowest = down()
            .max_by(|first, second| first.at.1.total_cmp(&second.at.1))
            .map(|finger| (finger.at.0 / width, finger.at.1 / height));

        match lowest {
            Some((across, down)) if down > LOWER && across > 0.5 => RIGHT,
            _ => LEFT,
        }
    }
}

const fn button(code: u16, is_pressed: bool) -> Input {
    Input::Button { code, is_pressed }
}

fn length((x, y): (f64, f64)) -> f64 {
    x.hypot(y)
}

fn spread(fingers: &[Finger], place: impl Fn(&Finger) -> (f64, f64)) -> (f64, f64) {
    let (first, last) = (place(&fingers[0]), place(&fingers[fingers.len() - 1]));

    let between = (last.0 - first.0, last.1 - first.1);

    (length(between), between.1.atan2(between.0).to_degrees())
}

fn turned_by(before: f64, now: f64) -> f64 {
    let by = now - before;

    if by > 180.0 {
        by - 360.0
    } else if by < -180.0 {
        by + 360.0
    } else {
        by
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{Clicks, LEFT, MIDDLE, RIGHT, Sheet, Touchpad};
    use crate::device::{Drives, Gesture, Input};

    struct Stand {
        pad: Touchpad,
        now: u64,
        heard: Vec<Input>,
    }

    impl Stand {
        fn new() -> Self {
            Self {
                pad: Touchpad::of(Sheet {
                    least: (0.0, 0.0),
                    size: (1000.0, 600.0),
                    per_mm: (10.0, 10.0),
                    is_one_button: true,
                }),
                now: 1000,
                heard: Vec::new(),
            }
        }

        fn at(&self) -> Duration {
            Duration::from_millis(self.now)
        }

        fn put(&mut self, places: &[(usize, Option<(i32, i32)>)]) -> &mut Self {
            for (slot, place) in places {
                self.pad.turns_to(*slot);
                self.pad.touches(place.is_some());

                if let Some((x, y)) = place {
                    self.pad.is_across(*x);
                    self.pad.is_down(*y);
                }
            }

            let now = self.at();

            self.pad.finish(now, &mut self.heard);
            self.now += 10;
            self
        }

        fn slide(&mut self, fingers: &[(i32, i32)], by: (i32, i32), steps: i32) -> &mut Self {
            for step in 0..=steps {
                let places: Vec<(usize, Option<(i32, i32)>)> = fingers
                    .iter()
                    .enumerate()
                    .map(|(slot, (x, y))| (slot, Some((x + by.0 * step, y + by.1 * step))))
                    .collect();

                self.put(&places);
            }

            self
        }

        fn lift(&mut self, count: usize) -> &mut Self {
            let places: Vec<(usize, Option<(i32, i32)>)> =
                (0..count).map(|slot| (slot, None)).collect();

            self.put(&places)
        }

        fn waits(&mut self, ms: u64) -> &mut Self {
            self.now += ms;

            let now = self.at();

            self.pad.is_due(now, &mut self.heard);
            self
        }

        fn buttons(&self) -> Vec<(u16, bool)> {
            self.heard
                .iter()
                .filter_map(|input| match input {
                    Input::Button { code, is_pressed } => Some((*code, *is_pressed)),
                    _ => None,
                })
                .collect()
        }

        fn moved(&self) -> (f64, f64) {
            self.heard
                .iter()
                .fold((0.0, 0.0), |sum, input| match input {
                    Input::Moved { right, down, .. } => (sum.0 + right, sum.1 + down),
                    _ => sum,
                })
        }

        fn glides_as_inverted(&self, expected: bool) -> bool {
            self.heard.iter().all(|input| {
                !matches!(input, Input::Glided { is_inverted, .. } if *is_inverted != expected)
            })
        }

        fn glided(&self) -> (f64, f64) {
            self.heard
                .iter()
                .fold((0.0, 0.0), |sum, input| match input {
                    Input::Glided { right, down, .. } => (sum.0 + right, sum.1 + down),
                    _ => sum,
                })
        }
    }

    #[test]
    fn one_finger_moves_the_pointer_and_clicks_nothing() {
        let mut stand = Stand::new();

        stand.slide(&[(400, 300)], (20, -10), 10).lift(1).waits(500);

        let (right, down) = stand.moved();

        assert!(right > 100.0 && down < -50.0);
        assert!((right / down + 2.0).abs() < 0.01);
        assert_eq!(stand.buttons(), []);
    }

    #[test]
    fn a_finger_that_only_rests_moves_nothing() {
        let mut stand = Stand::new();

        stand
            .slide(&[(400, 300)], (0, 0), 50)
            .put(&[(0, Some((402, 301)))]);

        assert_eq!(stand.heard, []);
    }

    #[test]
    fn a_tap_clicks_by_how_many_fingers_there_were() {
        for (count, code) in [(1, LEFT), (2, RIGHT), (3, MIDDLE)] {
            let mut stand = Stand::new();
            let fingers: Vec<(i32, i32)> = (0..count).map(|at| (300 + at * 100, 300)).collect();

            stand.slide(&fingers, (0, 0), 3).lift(3).waits(200);

            assert_eq!(stand.buttons(), [(code, true), (code, false)]);
            assert_eq!(stand.pad.due(), None);
        }
    }

    #[test]
    fn a_touch_that_lasts_is_no_tap() {
        let mut stand = Stand::new();

        stand.slide(&[(400, 300)], (0, 0), 30).lift(1);

        assert_eq!(stand.heard, []);
    }

    #[test]
    fn a_tap_and_a_touch_right_after_it_drag() {
        let mut stand = Stand::new();

        stand.slide(&[(400, 300)], (0, 0), 3).lift(1);

        assert_eq!(stand.buttons(), [(LEFT, true)]);

        stand.slide(&[(400, 300)], (20, 0), 10);

        assert_eq!(stand.buttons(), [(LEFT, true)]);
        assert!(stand.moved().0 > 50.0);

        stand.lift(1);

        assert_eq!(stand.buttons(), [(LEFT, true), (LEFT, false)]);
    }

    #[test]
    fn two_taps_are_two_clicks() {
        let mut stand = Stand::new();

        for _ in 0..2 {
            stand.slide(&[(400, 300)], (0, 0), 3).lift(1);
        }

        stand.waits(500);

        assert_eq!(
            stand.buttons(),
            [(LEFT, true), (LEFT, false), (LEFT, true), (LEFT, false)]
        );
    }

    #[test]
    fn two_fingers_scroll_with_what_is_below_them() {
        let mut stand = Stand::new();

        stand.slide(&[(300, 200), (500, 200)], (0, 15), 10).lift(2);

        assert!(stand.glided().1 < -100.0, "{:?}", stand.glided());
        assert!(stand.glides_as_inverted(true));
        assert_eq!(stand.heard.last(), Some(&Input::GlideEnds(Drives::Fingers)));
        assert_eq!(stand.moved(), (0.0, 0.0));
        assert_eq!(stand.buttons(), []);

        stand.heard.clear();
        stand.pad.manner.moves.scrolls_naturally = false;
        stand.slide(&[(300, 200), (500, 200)], (0, 15), 10).lift(2);

        assert!(stand.glided().1 > 100.0);
        assert!(stand.glides_as_inverted(false));
    }

    #[test]
    fn a_finger_left_behind_after_scrolling_does_not_jump() {
        let mut stand = Stand::new();

        stand.slide(&[(300, 200), (500, 200)], (0, 15), 10);
        stand.heard.clear();
        stand.put(&[(1, None)]).put(&[(0, Some((301, 351)))]);

        assert_eq!(stand.heard, [Input::GlideEnds(Drives::Fingers)]);
    }

    #[test]
    fn fingers_that_part_pinch() {
        let mut stand = Stand::new();

        for step in 0..12 {
            stand.put(&[
                (0, Some((400 - step * 10, 300))),
                (1, Some((500 + step * 10, 300))),
            ]);
        }

        stand.lift(2);

        assert_eq!(
            stand.heard.first(),
            Some(&Input::Gesture(Gesture::PinchBegins { fingers: 2 }))
        );
        assert!(stand.heard.iter().any(|input| matches!(
            input,
            Input::Gesture(Gesture::Pinched { scale, .. }) if *scale > 1.5
        )));
        assert_eq!(
            stand.heard.last(),
            Some(&Input::Gesture(Gesture::PinchEnds {
                is_cancelled: false
            }))
        );
    }

    #[test]
    fn three_fingers_swipe() {
        let mut stand = Stand::new();

        stand
            .slide(&[(300, 200), (400, 200), (500, 200)], (20, 0), 8)
            .lift(3);

        assert_eq!(
            stand.heard.first(),
            Some(&Input::Gesture(Gesture::SwipeBegins { fingers: 3 }))
        );
        assert_eq!(
            stand.heard.last(),
            Some(&Input::Gesture(Gesture::SwipeEnds {
                is_cancelled: false
            }))
        );
        assert_eq!(stand.buttons(), []);
    }

    #[test]
    fn a_click_is_told_by_the_fingers_or_by_its_place() {
        let clicked = |clicks: Clicks, fingers: &[(i32, i32)]| {
            let mut stand = Stand::new();

            stand.pad.manner.clicks = clicks;
            stand.slide(fingers, (0, 0), 1);
            stand.pad.is_pressed(true, &mut stand.heard);
            stand.pad.is_pressed(false, &mut stand.heard);
            stand.lift(fingers.len()).waits(500);
            stand.buttons()
        };
        let corner = [(900, 580)];

        assert_eq!(
            clicked(Clicks::ByFingers, &corner),
            [(LEFT, true), (LEFT, false)]
        );
        assert_eq!(
            clicked(Clicks::ByPlace, &corner),
            [(RIGHT, true), (RIGHT, false)]
        );
        assert_eq!(
            clicked(Clicks::ByFingers, &[(300, 300), (400, 300)]),
            [(RIGHT, true), (RIGHT, false)]
        );
    }

    #[test]
    fn what_is_held_by_one_finger_is_dragged_by_another() {
        let mut stand = Stand::new();

        stand.put(&[(0, Some((300, 500)))]);
        stand.pad.is_pressed(true, &mut stand.heard);

        for step in 0..10 {
            stand.put(&[(0, Some((300, 500))), (1, Some((500 + step * 20, 300)))]);
        }

        assert!(stand.moved().0 > 50.0);
        assert_eq!(stand.glided(), (0.0, 0.0));
    }

    #[test]
    fn a_finger_that_goes_somewhere_is_heard_although_keys_are_struck() {
        for by in [(5, 0), (0, 5)] {
            let mut stand = Stand::new();

            for _ in 0..3 {
                let now = stand.at();

                stand.pad.a_key_was_pressed(now);
                stand.slide(&[(400, 300)], (0, 0), 3).lift(1).waits(100);
            }

            assert_eq!(stand.heard, []);

            let now = stand.at();

            stand.pad.a_key_was_pressed(now);
            stand.slide(&[(400, 300)], by, 30);

            let (right, down) = stand.moved();

            assert!(right.max(down) > 50.0);
        }
    }

    #[test]
    fn a_finger_that_came_with_the_last_key_is_heard_once_the_hands_rest() {
        let mut stand = Stand::new();

        let now = stand.at();

        stand.pad.a_key_was_pressed(now);
        stand.slide(&[(400, 300)], (0, 0), 3).waits(500);
        stand.slide(&[(400, 300)], (0, 4), 10);

        assert!(stand.moved().1 > 10.0);
    }

    fn held(stand: &mut Stand) -> Vec<Input> {
        std::mem::take(&mut stand.heard)
            .into_iter()
            .filter(|input| {
                matches!(
                    input,
                    Input::Gesture(Gesture::HoldBegins { .. } | Gesture::HoldEnds { .. })
                )
            })
            .collect()
    }

    const fn begins(fingers: u32) -> Input {
        Input::Gesture(Gesture::HoldBegins { fingers })
    }

    const fn ends(is_cancelled: bool) -> Input {
        Input::Gesture(Gesture::HoldEnds { is_cancelled })
    }

    #[test]
    fn fingers_that_rest_are_told_once_and_again_as_they_are_lifted() {
        let mut stand = Stand::new();

        stand.slide(&[(300, 200), (500, 200)], (0, 0), 0).waits(10);

        assert_eq!(held(&mut stand), []);
        assert!(stand.pad.due().is_some());

        stand.waits(30).waits(300);

        assert_eq!(held(&mut stand), [begins(2)]);
        assert_eq!(stand.pad.due(), None);

        stand.lift(2);

        assert_eq!(held(&mut stand), [ends(false)]);
    }

    #[test]
    fn fingers_that_rest_and_then_move_click_or_are_joined_rest_no_more() {
        let rested = || {
            let mut stand = Stand::new();

            stand.put(&[(0, Some((400, 300)))]).waits(50);
            stand
        };
        let mut moved = rested();
        let mut clicked = rested();
        let mut joined = rested();

        moved.slide(&[(400, 300)], (20, 0), 3).waits(500);
        clicked.pad.is_pressed(true, &mut clicked.heard);
        clicked.waits(500);
        joined.put(&[(1, Some((600, 300)))]).waits(50);

        assert_eq!(held(&mut moved), [begins(1), ends(true)]);
        assert_eq!(held(&mut clicked), [begins(1), ends(true)]);
        assert_eq!(held(&mut joined), [begins(1), ends(true), begins(2)]);
    }

    #[test]
    fn a_finger_left_behind_after_scrolling_does_not_stop_the_page_that_coasts() {
        let mut stand = Stand::new();

        stand.slide(&[(300, 200), (500, 200)], (0, 15), 10);
        stand.put(&[(1, None)]).waits(500);

        assert_eq!(held(&mut stand), []);
    }

    #[test]
    fn a_hand_that_types_or_lies_on_the_edge_is_not_heard() {
        let mut stand = Stand::new();

        stand.pad.a_key_was_pressed(Duration::from_millis(990));
        stand.slide(&[(400, 300)], (0, 0), 3).lift(1).waits(500);

        assert_eq!(stand.heard, []);

        stand.slide(&[(10, 300)], (0, 10), 10).lift(1);

        assert_eq!(stand.heard, []);

        stand.slide(&[(10, 300)], (30, 0), 20).lift(1);

        assert!(stand.moved().0 > 50.0);
    }
}
