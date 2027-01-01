use std::time::Duration;

use vde_pace::{Clock, Frame, Refresh, Underway};

use crate::shell::Haste;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Begun {
    shown: Duration,
    frame: Underway,
    cost: Option<Duration>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Stale {
        can_wait: bool,
    },
    Planned {
        frame: Frame,
        can_wait: bool,
    },
    Awaited {
        begun: Begun,
        haste: Haste,
        counted_from: Duration,
        is_done: bool,
    },
    Drawn(Begun),
    Fresh,
}

pub struct Rhythm {
    refresh: Refresh,
    haste: Haste,
    clock: Clock,
    step: Step,
    began: Option<Duration>,
    ahead: Option<Begun>,
    may_go_ahead: bool,
    missed: Option<Step>,
}

impl Begun {
    fn follows(self, before: Duration, period: Duration) -> Self {
        let first = before + period;

        Self {
            shown: self.shown.max(first),
            frame: Underway {
                beat: self.frame.beat.map(|beat| beat.max(first)),
                ..self.frame
            },
            ..self
        }
    }
}

impl Rhythm {
    pub fn new(refresh: Refresh, blank: Duration) -> Self {
        Self {
            refresh,
            haste: Haste::AtTheBeat,
            clock: Clock::new(refresh, blank),
            step: Step::Stale { can_wait: false },
            began: None,
            ahead: None,
            may_go_ahead: false,
            missed: None,
        }
    }

    pub fn is_at_rest(&self) -> bool {
        self.step == Step::Fresh
    }

    pub fn is_in_haste(&self) -> bool {
        self.haste == Haste::AtOnce
    }

    pub const fn varies(&self) -> bool {
        self.refresh.varies()
    }

    pub fn turns_to(&mut self, refresh: Refresh) {
        if self.refresh == refresh {
            return;
        }

        self.refresh = refresh;
        self.clock.turns_to(refresh);

        if let Step::Planned { can_wait, .. } = self.step {
            self.step = Step::Stale { can_wait };
        }
    }

    pub fn hurries(&mut self, haste: Haste) {
        if self.haste == haste {
            return;
        }

        self.haste = haste;

        if let Step::Planned { can_wait, .. } = self.step {
            self.step = Step::Stale { can_wait };
        }
    }

    pub fn draws(&mut self) {
        if self.clock.expects_to_draw() {
            return;
        }

        self.clock.draws();

        if let Step::Planned { can_wait, .. } = self.step {
            self.step = Step::Stale { can_wait };
        }
    }

    pub const fn has_changed(&mut self) {
        const NOW: Step = Step::Stale { can_wait: false };

        match self.step {
            Step::Fresh | Step::Stale { can_wait: true } | Step::Planned { can_wait: true, .. } => {
                self.step = NOW
            }

            Step::Awaited { .. } | Step::Drawn(_) => self.missed = Some(NOW),
            Step::Stale { .. } | Step::Planned { .. } => {}
        }
    }

    pub fn has_changed_a_little(&mut self) {
        const AT_LEISURE: Step = Step::Stale { can_wait: true };

        match self.step {
            Step::Fresh => self.step = AT_LEISURE,

            Step::Awaited { .. } | Step::Drawn(_) => {
                self.missed.get_or_insert(AT_LEISURE);
            }

            Step::Stale { .. } | Step::Planned { .. } => {}
        }
    }

    pub fn starts(&mut self, now: Duration) -> Option<Duration> {
        if let Step::Stale { can_wait } = self.step {
            let frame = match (can_wait, self.haste) {
                (true, _) => self.clock.next_at_leisure(now),
                (false, Haste::AtTheBeat) => self.clock.next(now),

                (false, Haste::AtOnce) => Frame {
                    starts: now,
                    shown: now,
                },
            };

            self.step = Step::Planned { frame, can_wait };
        }

        match self.step {
            Step::Planned { frame, .. } => Some(frame.starts),
            Step::Drawn(begun) => Some(begun.frame.began),
            _ => None,
        }
    }

    pub const fn may_go_ahead(&mut self, may: bool) {
        self.may_go_ahead = may;
    }

    pub fn goes_ahead(&self) -> bool {
        self.may_go_ahead && self.haste == Haste::AtTheBeat && self.clock.is_behind()
    }

    pub fn starts_ahead(&self, now: Duration) -> Option<Duration> {
        let is_free = matches!(
            self.step,
            Step::Awaited {
                haste: Haste::AtTheBeat,
                is_done: true,
                ..
            }
        ) && self.ahead.is_none();
        let is_wanted = self.missed == Some(Step::Stale { can_wait: false });

        (is_free && is_wanted && self.goes_ahead()).then_some(now)
    }

    pub fn begins_ahead(&mut self, now: Duration) {
        let shown = self.next_beat(now);

        self.began = Some(now);
        self.missed = None;
        self.ahead = Some(Begun {
            shown,
            frame: Underway {
                began: now,
                beat: Some(shown),
                refresh: self.refresh,
            },
            cost: None,
        });
    }

    pub const fn has_one_ahead(&self) -> bool {
        self.ahead.is_some()
    }

    pub const fn was_taken(&mut self, now: Duration, haste: Haste) {
        if let Step::Drawn(begun) = self.step {
            self.step = Step::Awaited {
                begun,
                haste,
                counted_from: now,
                is_done: false,
            };
        }
    }

    fn latest(&self) -> Option<&Begun> {
        self.ahead.as_ref().or(match &self.step {
            Step::Awaited { begun, .. } | Step::Drawn(begun) => Some(begun),
            Step::Stale { .. } | Step::Planned { .. } | Step::Fresh => None,
        })
    }

    fn is_known_to_cost(&mut self, cost: Duration) {
        let latest = self.ahead.as_mut().or(match &mut self.step {
            Step::Awaited { begun, .. } | Step::Drawn(begun) => Some(begun),
            Step::Stale { .. } | Step::Planned { .. } | Step::Fresh => None,
        });

        if let Some(latest) = latest {
            latest.cost = Some(cost);
        }
    }

    pub fn next_beat(&self, now: Duration) -> Duration {
        match (self.latest(), self.step) {
            (Some(latest), _) if self.goes_ahead() => {
                self.clock.next_after(latest.shown, now).shown
            }

            (Some(latest), _) => self.clock.next(now.max(latest.shown)).shown,

            (
                None,
                Step::Planned {
                    frame,
                    can_wait: false,
                },
            ) => self.clock.still_shown_at(frame.shown, now),

            (None, _) => self.clock.next(now).shown,
        }
    }

    pub fn shows_at(&self, now: Duration) -> Duration {
        self.latest().map_or(now, |latest| latest.shown)
    }

    pub fn begins(&mut self, now: Duration, haste: Haste) {
        let beat = match self.step {
            Step::Planned {
                frame,
                can_wait: false,
            } if self.haste == Haste::AtTheBeat
                && haste == Haste::AtTheBeat
                && self.clock.has_been_shown() =>
            {
                Some(frame.shown)
            }

            _ => None,
        };

        self.began = Some(now);
        self.step = Step::Awaited {
            begun: Begun {
                shown: self.next_beat(now),
                frame: Underway {
                    began: now,
                    beat,
                    refresh: self.refresh,
                },
                cost: None,
            },
            haste,
            counted_from: now,
            is_done: false,
        };
    }

    pub const fn was_done(&mut self, now: Duration) {
        if let Step::Awaited {
            counted_from,
            is_done: is_done @ false,
            ..
        } = &mut self.step
        {
            *counted_from = now;
            *is_done = true;
        }
    }

    pub fn is_overdue_at(&self, comes_within: Option<Duration>) -> Option<Duration> {
        match self.step {
            Step::Awaited { counted_from, .. } => comes_within.map(|within| counted_from + within),
            Step::Fresh | Step::Stale { .. } | Step::Planned { .. } | Step::Drawn(_) => None,
        }
    }

    pub fn was_never_shown(
        &mut self,
        comes_within: Option<Duration>,
        now: Duration,
        is_done_by_now: impl FnOnce() -> bool,
    ) -> bool {
        let is_overdue = self.is_overdue_at(comes_within).is_some_and(|at| at <= now);

        let Step::Awaited {
            counted_from,
            is_done,
            ..
        } = &mut self.step
        else {
            return false;
        };

        if !is_overdue {
            return false;
        }

        let was_done = *is_done;

        *counted_from = now;
        *is_done = was_done || is_done_by_now();
        was_done
    }

    pub const fn under_way(&self) -> Option<Underway> {
        match self.step {
            Step::Awaited { begun, .. } => Some(begun.frame),
            Step::Fresh | Step::Stale { .. } | Step::Planned { .. } | Step::Drawn(_) => None,
        }
    }

    pub const fn had_nothing_to_show(&mut self) {
        self.step = Step::Fresh;
    }

    pub const fn had_a_failed_frame(&mut self) {
        if let Step::Planned { .. } | Step::Drawn(_) = self.step {
            self.step = Step::Stale { can_wait: false };
            self.missed = None;
        }
    }

    pub fn was_drawn(&mut self, now: Duration) -> Option<Duration> {
        let cost = now.saturating_sub(self.began.take()?);

        self.clock.was_drawn_in(cost);
        self.is_known_to_cost(cost);
        Some(cost)
    }

    pub fn was_passed(&mut self, now: Duration) {
        if let Some(began) = self.began.take() {
            let cost = now.saturating_sub(began);

            self.clock.was_passed_in(cost);
            self.is_known_to_cost(cost);
        }
    }

    pub fn was_shown(&mut self, at: Duration) -> Option<Haste> {
        let Step::Awaited { haste, begun, .. } = self.step else {
            return None;
        };
        let Begun { frame, cost, .. } = begun;

        if haste == Haste::AtTheBeat || self.refresh.varies() {
            self.clock.was_shown(at);
        }

        if let (Some(beat), Some(cost)) = (frame.beat, cost) {
            self.clock.was_aimed_at(beat, frame.began + cost, at);
        }

        self.step = match self.ahead.take() {
            Some(ahead) => Step::Drawn(ahead.follows(at, self.refresh.shortest())),
            None => self.missed.take().unwrap_or(Step::Fresh),
        };
        Some(haste)
    }

    pub fn was_taken_away(&mut self) {
        *self = Self {
            haste: self.haste,
            ..Self::new(self.refresh, self.clock.blank())
        };
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use vde_pace::{Refresh, Summary, Tally};

    use super::Rhythm;
    use crate::shell::Haste;

    const fn ms(count: u64) -> Duration {
        Duration::from_millis(count)
    }

    fn rhythm() -> Rhythm {
        Rhythm::new(Refresh::Fixed { period: ms(10) }, Duration::ZERO)
    }

    #[test]
    fn the_first_frame_is_drawn_at_once_and_nothing_after_it() {
        let mut rhythm = rhythm();

        assert_eq!(rhythm.starts(ms(100)), Some(ms(100)));

        rhythm.begins(ms(100), Haste::AtTheBeat);

        assert_eq!(rhythm.starts(ms(101)), None);

        rhythm.was_drawn(ms(102));

        assert_eq!(rhythm.was_shown(ms(110)), Some(Haste::AtTheBeat));
        assert_eq!(rhythm.starts(ms(500)), None);
    }

    #[test]
    fn a_frame_that_failed_is_planned_anew_when_it_is_tried_again() {
        let mut rhythm = rhythm();

        assert_eq!(rhythm.starts(ms(100)), Some(ms(100)));

        rhythm.had_a_failed_frame();

        assert!(!rhythm.is_at_rest());
        assert_eq!(rhythm.starts(ms(700)), Some(ms(700)));
    }

    #[test]
    fn a_change_is_drawn_once_and_after_the_frame_it_came_too_late_for() {
        let mut rhythm = rhythm();

        rhythm.starts(ms(100));
        rhythm.has_changed();
        rhythm.begins(ms(100), Haste::AtTheBeat);
        rhythm.has_changed();
        rhythm.has_changed();

        assert_eq!(rhythm.starts(ms(101)), None);

        rhythm.was_shown(ms(110));

        assert!(rhythm.starts(ms(111)).is_some());

        rhythm.begins(ms(112), Haste::AtTheBeat);
        rhythm.was_shown(ms(120));

        assert_eq!(rhythm.starts(ms(121)), None);

        rhythm.has_changed();

        assert!(rhythm.starts(ms(122)).is_some());
    }

    #[test]
    fn a_frame_with_nothing_new_is_left_out_and_the_next_change_is_drawn() {
        let mut rhythm = rhythm();

        rhythm.starts(ms(100));
        rhythm.had_nothing_to_show();

        assert_eq!(rhythm.starts(ms(200)), None);

        rhythm.has_changed();

        assert_eq!(rhythm.starts(ms(300)), Some(ms(300)));
    }

    #[test]
    fn a_little_change_waits_for_a_large_one_where_the_refresh_varies() {
        let variable = Refresh::Variable {
            shortest: ms(5),
            longest: ms(40),
        };
        let mut rhythm = rhythm();

        rhythm.starts(ms(100));
        rhythm.begins(ms(100), Haste::AtTheBeat);
        rhythm.turns_to(variable);
        rhythm.has_changed_a_little();

        assert_eq!(rhythm.was_shown(ms(110)), Some(Haste::AtTheBeat));

        let at_leisure = rhythm.starts(ms(111)).unwrap();

        assert!(at_leisure > ms(140), "{at_leisure:?}");

        rhythm.has_changed();

        let now = rhythm.starts(ms(116)).unwrap();

        assert!(now <= ms(117), "{now:?}");
    }

    #[test]
    fn a_picture_in_haste_starts_at_once_and_does_not_move_the_beat() {
        let mut rhythm = rhythm();

        rhythm.starts(ms(100));
        rhythm.begins(ms(100), Haste::AtTheBeat);
        rhythm.was_shown(ms(110));
        rhythm.has_changed();

        assert!(rhythm.starts(ms(111)).unwrap() > ms(118));

        rhythm.hurries(Haste::AtOnce);

        assert_eq!(rhythm.starts(ms(112)), Some(ms(112)));

        rhythm.begins(ms(112), Haste::AtOnce);

        assert_eq!(rhythm.was_shown(ms(113)), Some(Haste::AtOnce));

        rhythm.hurries(Haste::AtTheBeat);

        assert_eq!(rhythm.next_beat(ms(114)), ms(120));
    }

    #[test]
    fn what_can_wait_does_so_even_beside_a_picture_in_haste() {
        let mut rhythm = rhythm();

        rhythm.hurries(Haste::AtOnce);
        rhythm.starts(ms(100));
        rhythm.begins(ms(100), Haste::AtTheBeat);
        rhythm.was_shown(ms(110));
        rhythm.has_changed_a_little();

        assert!(rhythm.starts(ms(111)).unwrap() > ms(118));

        rhythm.has_changed();

        assert_eq!(rhythm.starts(ms(112)), Some(ms(112)));
    }

    #[test]
    fn a_planned_start_stays_where_it_was_however_often_it_is_asked_for() {
        let mut rhythm = rhythm();

        let planned = rhythm.starts(ms(100));

        assert_eq!(rhythm.starts(ms(104)), planned);
    }

    #[test]
    fn a_screen_taken_away_is_drawn_anew_and_what_it_still_says_is_not_heard() {
        let mut rhythm = rhythm();

        rhythm.starts(ms(100));
        rhythm.begins(ms(100), Haste::AtTheBeat);
        rhythm.was_taken_away();

        assert_eq!(rhythm.was_shown(ms(110)), None);
        assert_eq!(rhythm.starts(ms(200)), Some(ms(200)));
    }

    const WITHIN: Option<Duration> = Some(ms(5000));

    fn begun_at(now: u64) -> Rhythm {
        let mut rhythm = rhythm();

        rhythm.starts(ms(now));
        rhythm.begins(ms(now), Haste::AtTheBeat);
        rhythm
    }

    #[test]
    fn a_flip_is_given_up_only_some_seconds_after_its_frame_was_done() {
        let mut rhythm = begun_at(100);

        rhythm.was_done(ms(103));
        rhythm.was_done(ms(900));

        assert_eq!(rhythm.is_overdue_at(WITHIN), Some(ms(5103)));
        assert!(!rhythm.was_never_shown(WITHIN, ms(5102), || true));
        assert!(rhythm.was_never_shown(WITHIN, ms(5103), || true));
    }

    #[test]
    fn a_slow_gpu_is_not_blamed_for_a_flip_that_cannot_come_yet() {
        let mut told = begun_at(100);

        for now in [5100, 10_100, 15_100] {
            assert!(!told.was_never_shown(WITHIN, ms(now), || false));
        }

        told.was_done(ms(18_000));

        assert!(!told.was_never_shown(WITHIN, ms(22_999), || true));
        assert!(told.was_never_shown(WITHIN, ms(23_000), || true));

        let mut looked_at = begun_at(100);

        assert!(!looked_at.was_never_shown(WITHIN, ms(5100), || true));
        assert!(!looked_at.was_never_shown(WITHIN, ms(10_099), || true));
        assert!(looked_at.was_never_shown(WITHIN, ms(10_100), || true));
    }

    #[test]
    fn a_flip_that_came_or_that_nobody_waits_for_is_never_overdue() {
        let mut rhythm = begun_at(100);

        rhythm.was_done(ms(100));
        rhythm.was_shown(ms(4000));

        assert_eq!(rhythm.is_overdue_at(WITHIN), None);
        assert!(!rhythm.was_never_shown(WITHIN, ms(9000), || true));
    }

    #[test]
    fn a_window_that_is_hidden_may_wait_for_its_flip_without_end() {
        let mut rhythm = begun_at(100);

        rhythm.was_done(ms(100));

        assert_eq!(rhythm.is_overdue_at(None), None);
        assert!(!rhythm.was_never_shown(None, ms(3_600_000), || true));
        assert_eq!(rhythm.was_shown(ms(3_600_001)), Some(Haste::AtTheBeat));
    }

    #[test]
    fn a_screen_that_does_not_go_dark_is_looked_at_again_after_as_long() {
        let mut rhythm = begun_at(100);

        rhythm.was_done(ms(100));

        assert!(rhythm.was_never_shown(WITHIN, ms(5100), || true));
        assert_eq!(rhythm.is_overdue_at(WITHIN), Some(ms(10_100)));
        assert!(rhythm.was_never_shown(WITHIN, ms(10_100), || true));
    }

    #[test]
    fn a_late_word_of_a_lost_flip_leaves_the_next_frame_alone() {
        let mut rhythm = begun_at(100);

        rhythm.was_done(ms(100));

        assert!(rhythm.was_never_shown(WITHIN, ms(5100), || true));

        rhythm.was_taken_away();

        assert_eq!(rhythm.was_shown(ms(5101)), None);
        assert_eq!(rhythm.starts(ms(5102)), Some(ms(5102)));

        rhythm.begins(ms(5102), Haste::AtTheBeat);

        assert_eq!(rhythm.was_shown(ms(5110)), Some(Haste::AtTheBeat));
        assert_eq!(rhythm.was_shown(ms(5120)), None);
    }

    fn lit(mut rhythm: Rhythm) -> Rhythm {
        rhythm.starts(ms(100));
        rhythm.begins(ms(100), Haste::AtTheBeat);
        rhythm.was_shown(ms(110));
        rhythm
    }

    fn shown_at(rhythm: &mut Rhythm, begins: u64, haste: Haste, at: u64) -> Summary {
        let mut tally = Tally::default();

        rhythm.begins(ms(begins), haste);

        let frame = rhythm.under_way().unwrap();

        rhythm.was_shown(ms(at));
        tally.was_shown(frame, ms(at));
        tally.summed().unwrap()
    }

    fn missed_by_a_change_at(rhythm: &mut Rhythm, changed: u64, late: u64) -> u64 {
        rhythm.has_changed();

        let starts = rhythm.starts(ms(changed)).unwrap();
        let beat = rhythm.next_beat(starts);
        let begins = u64::try_from(starts.as_millis()).unwrap();
        let shown = u64::try_from(beat.as_millis()).unwrap() + late;

        shown_at(rhythm, begins, Haste::AtTheBeat, shown).missed
    }

    #[test]
    fn a_frame_on_time_misses_nothing_and_a_late_one_what_it_is_late() {
        for (late, missed) in [(0, 0), (10, 1), (30, 3)] {
            let mut rhythm = lit(rhythm());

            assert_eq!(missed_by_a_change_at(&mut rhythm, 111, late), missed);
        }
    }

    #[test]
    fn the_first_frame_of_a_screen_misses_nothing_however_late_it_is() {
        let mut rhythm = rhythm();

        rhythm.starts(ms(100));

        assert_eq!(shown_at(&mut rhythm, 100, Haste::AtTheBeat, 500).missed, 0);

        rhythm.was_taken_away();
        rhythm.starts(ms(600));

        assert_eq!(shown_at(&mut rhythm, 600, Haste::AtTheBeat, 900).missed, 0);
    }

    #[test]
    fn the_time_in_which_nothing_was_to_be_drawn_is_missed_by_nothing() {
        let mut rhythm = lit(rhythm());

        assert_eq!(missed_by_a_change_at(&mut rhythm, 9_003, 0), 0);
    }

    #[test]
    fn a_frame_that_could_wait_misses_nothing() {
        let mut rhythm = lit(rhythm());

        rhythm.has_changed_a_little();
        rhythm.starts(ms(111));

        assert_eq!(shown_at(&mut rhythm, 118, Haste::AtTheBeat, 400).missed, 0);
    }

    #[test]
    fn a_frame_shown_at_once_misses_nothing() {
        for haste in [Haste::AtOnce, Haste::AtTheBeat] {
            let mut rhythm = lit(rhythm());

            rhythm.hurries(Haste::AtOnce);
            rhythm.has_changed();
            rhythm.starts(ms(111));

            assert_eq!(shown_at(&mut rhythm, 111, haste, 150).missed, 0);
        }
    }

    #[test]
    fn where_the_refresh_varies_beats_are_missed_by_the_shortest_period() {
        let variable = Refresh::Variable {
            shortest: ms(5),
            longest: ms(40),
        };
        let mut rhythm = lit(Rhythm::new(variable, Duration::ZERO));

        assert_eq!(missed_by_a_change_at(&mut rhythm, 300, 15), 3);
    }

    #[test]
    fn a_frame_in_which_only_the_pointer_moved_counts_and_costs_nothing() {
        let mut rhythm = lit(rhythm());
        let mut tally = Tally::default();

        tally.heard(ms(111), ms(112));
        rhythm.has_changed_a_little();
        rhythm.starts(ms(112));
        rhythm.begins(ms(118), Haste::AtTheBeat);

        let frame = rhythm.under_way().unwrap();

        rhythm.was_shown(ms(120));
        tally.was_shown(frame, ms(120));

        let summary = tally.summed().unwrap();

        assert_eq!(
            (summary.frames, summary.answered, summary.cost),
            (1, 1, None)
        );
        assert_eq!(summary.latency.unwrap().most, ms(9));
    }

    #[test]
    fn what_a_frame_cost_is_told_once_the_card_is_done_with_it() {
        let mut rhythm = rhythm();

        rhythm.starts(ms(100));
        rhythm.begins(ms(100), Haste::AtTheBeat);

        assert_eq!(rhythm.was_drawn(ms(103)), Some(ms(3)));
        assert_eq!(rhythm.was_drawn(ms(104)), None);
    }

    fn drawn_and_shown(rhythm: &mut Rhythm, late: u64, cost: Option<u64>) -> Duration {
        let starts = rhythm.starts(ms(111)).unwrap();
        let beat = rhythm.next_beat(starts);

        rhythm.begins(starts, Haste::AtTheBeat);

        if let Some(cost) = cost {
            rhythm.was_drawn(starts + ms(cost));
        }

        rhythm.was_shown(beat + ms(late));
        rhythm.has_changed();

        let next = rhythm.starts(beat + ms(late + 1)).unwrap();

        rhythm.next_beat(next) - next
    }

    fn blanked() -> Rhythm {
        lit(Rhythm::new(Refresh::Fixed { period: ms(10) }, ms(1)))
    }

    #[test]
    fn only_a_frame_that_was_drawn_in_time_and_shown_late_widens_the_margin() {
        const AT_FIRST: Duration = Duration::from_micros(1500);
        const WIDENED: Duration = Duration::from_micros(2000);

        for (late, cost, lead) in [
            (0, Some(0), AT_FIRST),
            (10, Some(0), WIDENED),
            (10, None, AT_FIRST),
        ] {
            let mut rhythm = blanked();

            rhythm.has_changed();

            assert_eq!(drawn_and_shown(&mut rhythm, late, cost), lead);
        }
    }

    #[test]
    fn neither_a_frame_that_could_wait_nor_one_in_haste_widens_the_margin() {
        let mut could_wait = blanked();

        could_wait.has_changed_a_little();

        assert_eq!(
            drawn_and_shown(&mut could_wait, 10, Some(0)),
            Duration::from_micros(1500)
        );

        let mut hurried = blanked();

        hurried.hurries(Haste::AtOnce);
        hurried.has_changed();
        hurried.starts(ms(111));
        hurried.begins(ms(111), Haste::AtOnce);
        hurried.was_drawn(ms(111));
        hurried.was_shown(ms(150));
        hurried.hurries(Haste::AtTheBeat);
        hurried.has_changed();

        let next = hurried.starts(ms(151)).unwrap();

        assert_eq!(hurried.next_beat(next) - next, Duration::from_micros(1500));
    }

    fn frame(rhythm: &mut Rhythm, changed: u64, drawing: Option<u64>) -> Duration {
        rhythm.has_changed();

        let starts = rhythm.starts(ms(changed)).unwrap();
        let beat = rhythm.next_beat(starts);

        let lead = beat - starts;

        rhythm.begins(starts, Haste::AtTheBeat);

        match drawing {
            Some(cost) => {
                rhythm.draws();
                rhythm.was_drawn(starts + ms(cost));
            }

            None => rhythm.was_passed(starts),
        }

        rhythm.was_shown(beat);
        lead
    }

    const DRAWN_LEAD: Duration = Duration::from_micros(7500);
    const PASSED_LEAD: Duration = Duration::from_micros(1500);

    #[test]
    fn a_picture_shown_as_it_is_begins_late_however_slow_the_drawn_frames_before_it_were() {
        let mut rhythm = blanked();

        frame(&mut rhythm, 111, Some(6));
        frame(&mut rhythm, 131, None);

        assert_eq!(frame(&mut rhythm, 151, None), PASSED_LEAD);
    }

    #[test]
    fn a_screen_known_to_need_drawing_again_is_planned_with_what_drawing_costs() {
        let mut rhythm = blanked();

        frame(&mut rhythm, 111, Some(6));
        frame(&mut rhythm, 131, None);
        rhythm.has_changed();

        let passed = rhythm.starts(ms(151)).unwrap();

        rhythm.draws();

        let drawn = rhythm.starts(ms(151)).unwrap();

        assert_eq!(rhythm.next_beat(drawn) - drawn, DRAWN_LEAD);
        assert!(drawn < passed, "{drawn:?} {passed:?}");
    }

    #[test]
    fn the_one_late_beat_of_a_change_to_drawing_widens_no_margin() {
        let mut rhythm = blanked();

        frame(&mut rhythm, 111, Some(6));
        frame(&mut rhythm, 131, None);
        rhythm.has_changed();

        let starts = rhythm.starts(ms(151)).unwrap();
        let beat = rhythm.next_beat(starts);

        rhythm.begins(starts, Haste::AtTheBeat);
        rhythm.draws();
        rhythm.was_drawn(starts + ms(6));
        rhythm.was_shown(beat + ms(10));

        assert_eq!(frame(&mut rhythm, 181, Some(6)), DRAWN_LEAD);
    }

    #[test]
    fn a_frame_without_drawing_that_was_ready_in_time_and_shown_late_widens_the_margin() {
        let mut rhythm = blanked();

        rhythm.has_changed();

        let starts = rhythm.starts(ms(111)).unwrap();
        let beat = rhythm.next_beat(starts);

        rhythm.begins(starts, Haste::AtTheBeat);
        rhythm.was_passed(starts);
        rhythm.was_shown(beat + ms(10));

        assert_eq!(
            frame(&mut rhythm, 141, None),
            PASSED_LEAD + Duration::from_micros(500)
        );
    }

    const PERIOD: Duration = ms(10);
    const TICK: Duration = Duration::from_micros(50);
    const BEATS: u32 = 1000;

    #[derive(Clone, Copy, Debug, PartialEq)]
    struct ShownOnce {
        began: Duration,
        at: Duration,
        missed: u64,
    }

    struct StandIn {
        rhythm: Rhythm,
        has_a_third: bool,
        drawn_at: Option<Duration>,
        comes: Option<Duration>,
        ahead: Option<Duration>,
        shown: Vec<ShownOnce>,
        turns: usize,
    }

    impl StandIn {
        fn new(has_a_third: bool) -> Self {
            Self {
                rhythm: Rhythm::new(
                    Refresh::Fixed { period: PERIOD },
                    Duration::from_micros(400),
                ),
                has_a_third,
                drawn_at: None,
                comes: None,
                ahead: None,
                shown: Vec::new(),
                turns: 0,
            }
        }

        fn is_told_what_was_drawn(&mut self, now: Duration) {
            if self.drawn_at.take_if(|at| *at <= now).is_some() {
                if self.ahead.is_none() {
                    self.rhythm.was_done(now);
                }

                self.rhythm.was_drawn(now);
            }
        }

        fn flips(&mut self, now: Duration) {
            const BLANK: Duration = Duration::from_micros(400);

            let is_a_beat = now.as_nanos().is_multiple_of(PERIOD.as_nanos());

            if is_a_beat && self.comes.take_if(|done| *done + BLANK <= now).is_some() {
                let frame = self.rhythm.under_way().unwrap();
                let mut tally = Tally::default();

                self.rhythm.was_shown(now);
                tally.was_shown(frame, now);
                self.shown.push(ShownOnce {
                    began: frame.began,
                    at: now,
                    missed: tally.summed().unwrap().missed,
                });
            }
        }

        fn draws(&mut self, now: Duration, cost: Duration) {
            if self.rhythm.starts(now).is_some_and(|starts| starts <= now) {
                if let Some(done) = self.ahead.take() {
                    self.rhythm.was_taken(now, Haste::AtTheBeat);
                    self.comes = Some(done);

                    if self.drawn_at.is_none() {
                        self.rhythm.was_done(now);
                    }
                } else {
                    self.rhythm.begins(now, Haste::AtTheBeat);
                    self.drawn_at = Some(now + cost);
                    self.comes = self.drawn_at;
                }
            }

            if self.rhythm.starts_ahead(now).is_some() {
                assert_eq!((self.drawn_at, self.ahead), (None, None));

                self.rhythm.begins_ahead(now);
                self.drawn_at = Some(now + cost);
                self.ahead = self.drawn_at;
            }
        }

        fn goes_on(&mut self, from: u32, cost: impl Fn(usize) -> Duration) {
            let mut now = PERIOD * from;
            let mut begun = 0;

            while now < PERIOD * (from + BEATS) {
                let went_ahead = self.rhythm.goes_ahead();

                self.rhythm.may_go_ahead(self.has_a_third);
                self.flips(now);
                self.is_told_what_was_drawn(now);
                self.turns += usize::from(self.rhythm.goes_ahead() != went_ahead);
                self.rhythm.has_changed();

                let was_drawing = self.drawn_at.is_some();

                self.draws(now, cost(begun));
                begun += usize::from(!was_drawing && self.drawn_at.is_some());
                now += TICK;
            }
        }

        fn over(has_a_third: bool, cost: Duration) -> Self {
            let mut card = Self::new(has_a_third);

            card.goes_on(1, |_| cost);
            card
        }

        fn lag(&self) -> Duration {
            let last = self.shown.last().unwrap();

            last.at - last.began
        }
    }

    #[test]
    fn with_a_third_image_frames_come_as_fast_as_the_card_draws_them() {
        for (tenths, with_two, with_three) in [(11, 500, 890), (15, 500, 660), (19, 500, 515)] {
            let cost = ms(tenths);

            let two = StandIn::over(false, cost).shown.len();
            let three = StandIn::over(true, cost).shown.len();

            assert!(two <= with_two, "{tenths}: {two}");
            assert!(three >= with_three, "{tenths}: {three}");
        }
    }

    #[test]
    fn frames_drawn_ahead_miss_no_beat_they_were_planned_for() {
        for tenths in [11, 15] {
            let card = StandIn::over(true, ms(tenths));

            assert!(card.shown.iter().all(|shown| shown.missed == 0), "{tenths}");
            assert!(card.lag() <= PERIOD * 3, "{tenths}: {:?}", card.lag());
        }
    }

    #[test]
    fn where_frames_fit_a_beat_a_third_image_changes_nothing() {
        for cost in [ms(1), ms(5), ms(8), ms(9)] {
            let card = StandIn::over(true, cost);

            assert_eq!(card.shown, StandIn::over(false, cost).shown, "{cost:?}");
            assert!(card.shown.len() > 990);
        }
    }

    #[test]
    fn once_frames_fit_again_they_are_shown_as_soon_as_ever() {
        let mut card = StandIn::over(true, ms(11));

        assert!(card.rhythm.goes_ahead());

        card.goes_on(1 + BEATS, |_| ms(8));

        assert!(!card.rhythm.goes_ahead());
        assert_eq!(card.lag(), StandIn::over(true, ms(8)).lag());
        assert_eq!(card.turns, 2);
    }

    #[test]
    fn frames_that_are_slow_by_turns_do_not_have_the_images_come_and_go() {
        for every in 2..=8 {
            let mut card = StandIn::new(true);

            card.goes_on(1, |at| {
                if at.is_multiple_of(every) {
                    ms(11)
                } else {
                    ms(8)
                }
            });

            assert!(card.turns <= 1, "{every}: {}", card.turns);
        }
    }

    fn behind() -> Rhythm {
        let mut rhythm = rhythm();

        rhythm.may_go_ahead(true);

        for at in 0..10 {
            begins_slowly(&mut rhythm, 100 + 20 * at);
            rhythm.was_shown(ms(120 + 20 * at));
        }

        begins_slowly(&mut rhythm, 300);
        rhythm
    }

    fn begins_slowly(rhythm: &mut Rhythm, now: u64) {
        rhythm.begins(ms(now), Haste::AtTheBeat);
        rhythm.was_done(ms(now + 11));
        rhythm.was_drawn(ms(now + 11));
    }

    #[test]
    fn a_frame_is_drawn_ahead_only_once_the_card_is_free_and_only_for_what_cannot_wait() {
        let mut rhythm = behind();

        assert_eq!(rhythm.starts_ahead(ms(311)), None);

        rhythm.has_changed_a_little();

        assert_eq!(rhythm.starts_ahead(ms(311)), None);

        rhythm.has_changed();

        assert_eq!(rhythm.starts(ms(311)), None);
        assert_eq!(rhythm.starts_ahead(ms(311)), Some(ms(311)));

        rhythm.begins_ahead(ms(311));
        rhythm.has_changed();

        assert_eq!(rhythm.starts_ahead(ms(312)), None);

        rhythm.was_shown(ms(320));

        assert_eq!(rhythm.starts_ahead(ms(320)), None);

        rhythm.was_taken(ms(320), Haste::AtTheBeat);

        assert_eq!(rhythm.starts_ahead(ms(321)), None);

        rhythm.was_done(ms(322));

        assert_eq!(rhythm.starts_ahead(ms(322)), Some(ms(322)));
    }

    #[test]
    fn nothing_is_drawn_ahead_in_haste_or_where_the_refresh_varies_or_where_it_may_not_be() {
        let ways: [fn(&mut Rhythm); 3] = [
            |rhythm| rhythm.may_go_ahead(false),
            |rhythm| rhythm.hurries(Haste::AtOnce),
            |rhythm| {
                rhythm.turns_to(Refresh::Variable {
                    shortest: ms(10),
                    longest: ms(40),
                });
            },
        ];

        for falls_back in ways {
            let mut rhythm = behind();

            rhythm.has_changed();
            falls_back(&mut rhythm);

            assert_eq!(rhythm.starts_ahead(ms(311)), None);

            rhythm.was_shown(ms(320));

            assert!(rhythm.starts(ms(320)).is_some());
        }
    }

    #[test]
    fn a_change_after_a_frame_was_drawn_ahead_is_drawn_once_after_it() {
        let mut rhythm = behind();

        rhythm.has_changed();
        rhythm.begins_ahead(ms(311));
        rhythm.was_drawn(ms(322));
        rhythm.was_shown(ms(320));
        rhythm.has_changed();

        assert!(
            rhythm
                .starts(ms(322))
                .is_some_and(|starts| starts <= ms(322))
        );

        rhythm.was_taken(ms(322), Haste::AtTheBeat);

        assert_eq!(rhythm.under_way().unwrap().began, ms(311));

        rhythm.was_shown(ms(330));

        assert!(!rhythm.is_at_rest());
        assert!(rhythm.starts(ms(330)).is_some());

        rhythm.begins(ms(331), Haste::AtTheBeat);
        rhythm.was_shown(ms(350));

        assert!(rhythm.is_at_rest());
    }

    #[test]
    fn a_waiting_picture_that_was_refused_is_drawn_anew_once_and_as_any_other() {
        let mut rhythm = behind();

        rhythm.has_changed();
        rhythm.begins_ahead(ms(311));
        rhythm.was_shown(ms(320));
        rhythm.has_changed();
        rhythm.had_a_failed_frame();

        assert_eq!(rhythm.under_way(), None);
        assert!(!rhythm.is_at_rest());
        assert!(rhythm.starts(ms(322)).is_some());

        rhythm.begins(ms(330), Haste::AtTheBeat);

        assert_eq!(rhythm.under_way().unwrap().began, ms(330));

        rhythm.was_shown(ms(350));

        assert!(rhythm.is_at_rest());
    }

    #[test]
    fn a_screen_taken_away_forgets_what_was_drawn_ahead() {
        let mut rhythm = behind();

        rhythm.has_changed();
        rhythm.begins_ahead(ms(311));
        rhythm.was_taken_away();

        assert!(!rhythm.has_one_ahead());
        assert_eq!(rhythm.was_shown(ms(320)), None);
        assert_eq!(rhythm.starts(ms(400)), Some(ms(400)));
    }

    #[test]
    fn a_lost_flip_is_given_up_while_another_picture_is_drawn_ahead() {
        let mut rhythm = behind();

        rhythm.has_changed();
        rhythm.begins_ahead(ms(312));

        assert_eq!(rhythm.is_overdue_at(WITHIN), Some(ms(5311)));
        assert!(rhythm.was_never_shown(WITHIN, ms(5311), || false));
    }
}
