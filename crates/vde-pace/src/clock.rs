use std::{collections::VecDeque, time::Duration};

use crate::{refresh::Refresh, strain::Strain};

const REMEMBERED: usize = 32;
const MARGIN: Duration = Duration::from_micros(500);
const WIDENS_BY: Duration = Duration::from_micros(500);
const NARROWS_BY: Duration = Duration::from_micros(100);
const CALM: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame {
    pub starts: Duration,
    pub shown: Duration,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Work {
    #[default]
    Drawing,
    Passing,
}

#[derive(Clone, Debug, Default)]
struct Costs(VecDeque<Duration>);

impl Costs {
    fn take(&mut self, cost: Duration) {
        if self.0.len() == REMEMBERED {
            self.0.pop_front();
        }

        self.0.push_back(cost);
    }

    fn usual_by_now(&self) -> Duration {
        const LATELY: usize = 3;

        let mut lately: Vec<Duration> = self.0.iter().rev().take(LATELY).copied().collect();

        lately.sort_unstable();
        lately.get(lately.len() / 2).copied().unwrap_or_default()
    }

    fn slowest(&self) -> Duration {
        self.0.iter().max().copied().unwrap_or_default()
    }
}

#[derive(Clone, Debug)]
pub struct Clock {
    refresh: Refresh,
    blank: Duration,
    margin: Duration,
    calm_since: Option<Duration>,
    last_shown: Option<Duration>,
    expects: Work,
    drawn: Costs,
    passed: Costs,
    strain: Strain,
}

impl Clock {
    pub fn new(refresh: Refresh, blank: Duration) -> Self {
        Self {
            refresh,
            blank,
            margin: MARGIN,
            calm_since: None,
            last_shown: None,
            expects: Work::Drawing,
            drawn: Costs::default(),
            passed: Costs::default(),
            strain: Strain::default(),
        }
    }

    pub const fn blank(&self) -> Duration {
        self.blank
    }

    pub fn turns_to(&mut self, refresh: Refresh) {
        self.refresh = refresh;
        self.margin = self.margin.min(self.widest_margin());
        self.strain = Strain::default();
    }

    pub fn next_at_leisure(&self, now: Duration) -> Frame {
        let next = self.next(now);

        match (self.refresh, self.last_shown) {
            (Refresh::Variable { longest, .. }, Some(last)) => {
                let waits = (last + longest).saturating_sub(next.shown);

                Frame {
                    starts: next.starts + waits,
                    shown: next.shown + waits,
                }
            }

            _ => next,
        }
    }

    pub fn was_shown(&mut self, at: Duration) {
        self.last_shown = Some(at);
        self.narrows(at);
    }

    pub fn was_aimed_at(&mut self, beat: Duration, done: Duration, shown: Duration) {
        let is_late = shown.saturating_sub(beat) > self.refresh.shortest() / 2;
        let was_quick = done + self.blank <= beat;

        if is_late && was_quick {
            self.margin = (self.margin + WIDENS_BY).min(self.widest_margin());
            self.calm_since = Some(shown);
        }
    }

    pub const fn has_been_shown(&self) -> bool {
        self.last_shown.is_some()
    }

    pub fn draws(&mut self) {
        self.expects = Work::Drawing;
    }

    pub fn expects_to_draw(&self) -> bool {
        self.expects == Work::Drawing
    }

    pub fn was_drawn_in(&mut self, cost: Duration) {
        let fits_a_beat = self.lead_of(cost) <= self.refresh.shortest();

        self.draws();
        self.drawn.take(cost);
        self.strain.had_a_frame(fits_a_beat);
    }

    pub fn is_behind(&self) -> bool {
        self.strain.is_behind() && !self.refresh.varies()
    }

    pub fn was_passed_in(&mut self, cost: Duration) {
        self.expects = Work::Passing;
        self.passed.take(cost);
    }

    pub fn next(&self, now: Duration) -> Frame {
        let costs = self.expected();
        let period = self.refresh.shortest();
        let slowest = self.lead_of(costs.slowest());
        let usual = self.lead_of(costs.usual_by_now());

        let ready = now + if slowest <= period { slowest } else { usual };
        let shown = match (self.refresh, self.last_shown) {
            (_, None) => ready,
            (Refresh::Fixed { period }, Some(last)) => next_beat(last, period, ready),
            (Refresh::Variable { shortest, .. }, Some(last)) => ready.max(last + shortest),
        };

        Frame {
            starts: shown
                .saturating_sub(slowest.min(usual.max(period)))
                .max(now),
            shown,
        }
    }

    pub fn still_shown_at(&self, planned: Duration, now: Duration) -> Duration {
        let ready = now + self.expected().usual_by_now() + self.blank;

        match self.refresh {
            Refresh::Fixed { period } => next_beat(planned.saturating_sub(period), period, ready),

            Refresh::Variable { .. } => planned.max(ready),
        }
    }

    pub fn next_after(&self, shown: Duration, now: Duration) -> Frame {
        let period = self.refresh.shortest();
        let ready = now + self.lead_of(self.drawn.usual_by_now());

        Frame {
            starts: now,
            shown: next_beat(shown, period, ready),
        }
    }

    const fn expected(&self) -> &Costs {
        match self.expects {
            Work::Drawing => &self.drawn,
            Work::Passing => &self.passed,
        }
    }

    fn lead_of(&self, cost: Duration) -> Duration {
        cost + self.margin + self.blank
    }

    fn narrows(&mut self, now: Duration) {
        let since = *self.calm_since.get_or_insert(now);
        let calms = now.saturating_sub(since).as_nanos() / CALM.as_nanos();
        let calms = u32::try_from(calms).unwrap_or(u32::MAX);
        let narrower = self.margin.saturating_sub(NARROWS_BY.saturating_mul(calms));

        self.margin = narrower.max(MARGIN);
        self.calm_since = Some(since + CALM.saturating_mul(calms));
    }

    fn widest_margin(&self) -> Duration {
        (self.refresh.shortest() / 4).max(MARGIN)
    }
}

fn next_beat(last: Duration, period: Duration, ready: Duration) -> Duration {
    let beats = ready
        .saturating_sub(last)
        .as_nanos()
        .div_ceil(period.as_nanos())
        .max(1);

    last + period.saturating_mul(u32::try_from(beats).unwrap_or(u32::MAX))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{Clock, Frame, MARGIN};
    use crate::refresh::Refresh;

    const fn ms(count: u64) -> Duration {
        Duration::from_millis(count)
    }

    fn clock(refresh: Refresh) -> Clock {
        let mut clock = Clock::new(refresh, Duration::ZERO);

        clock.was_shown(ms(1000));
        clock.was_drawn_in(ms(2));
        clock
    }

    #[test]
    fn a_frame_starts_as_late_as_it_can_and_still_makes_the_next_beat() {
        let clock = clock(Refresh::Fixed { period: ms(10) });

        assert_eq!(
            clock.next(ms(1001)),
            Frame {
                starts: ms(1008) - MARGIN,
                shown: ms(1010),
            }
        );
    }

    #[test]
    fn one_frame_that_took_long_does_not_have_the_next_ones_expected_late() {
        for period in [Duration::from_micros(16_667), Duration::from_micros(6_061)] {
            let mut clock = Clock::new(Refresh::Fixed { period }, Duration::ZERO);
            let mut shown = ms(1000);

            clock.was_shown(shown);
            clock.was_drawn_in(ms(1));
            clock.was_drawn_in(ms(95));

            for _ in 0..40 {
                clock.was_drawn_in(ms(1));

                let frame = clock.next(shown + Duration::from_micros(200));

                assert_eq!(frame.shown, shown + period);

                shown = frame.shown;
                clock.was_shown(shown);
            }
        }
    }

    #[test]
    fn a_frame_is_never_begun_so_early_that_it_is_shown_before_it_is_expected() {
        let mut clock = Clock::new(Refresh::Fixed { period: ms(10) }, Duration::ZERO);

        clock.was_shown(ms(1000));
        clock.was_drawn_in(ms(95));
        clock.was_drawn_in(ms(1));
        clock.was_drawn_in(ms(1));

        let frame = clock.next(ms(1009));

        assert_eq!(frame.shown, ms(1020));
        assert_eq!(frame.starts, ms(1010));
    }

    #[test]
    fn a_frame_begun_too_late_for_its_beat_is_expected_at_the_one_it_can_still_reach() {
        let clock = clock(Refresh::Fixed { period: ms(10) });
        let planned = clock.next(ms(1000));

        assert_eq!(
            clock.still_shown_at(planned.shown, planned.starts),
            planned.shown
        );
        assert_eq!(
            clock.still_shown_at(planned.shown, planned.shown + ms(1)),
            planned.shown + ms(10)
        );
        assert_eq!(
            clock.still_shown_at(planned.shown, planned.shown + ms(11)),
            planned.shown + ms(20)
        );
    }

    #[test]
    fn a_frame_too_late_for_a_beat_waits_for_the_one_after() {
        let clock = clock(Refresh::Fixed { period: ms(10) });

        assert_eq!(clock.next(ms(1009)).shown, ms(1020));
        assert_eq!(clock.next(ms(1055)).shown, ms(1060));
    }

    #[test]
    fn a_variable_refresh_shows_a_frame_once_it_is_ready_and_never_too_soon() {
        let clock = clock(Refresh::Variable {
            shortest: ms(5),
            longest: ms(20),
        });

        assert_eq!(clock.next(ms(1001)).shown, ms(1005));
        assert_eq!(clock.next(ms(1009)).shown, ms(1011) + MARGIN);
    }

    #[test]
    fn what_can_wait_is_shown_with_a_frame_or_once_the_panel_wants_one() {
        let variable = clock(Refresh::Variable {
            shortest: ms(5),
            longest: ms(20),
        });
        let fixed = clock(Refresh::Fixed { period: ms(10) });

        assert_eq!(variable.next_at_leisure(ms(1001)).shown, ms(1020));
        assert_eq!(variable.next_at_leisure(ms(1100)), variable.next(ms(1100)));
        assert_eq!(fixed.next_at_leisure(ms(1001)), fixed.next(ms(1001)));
    }

    #[test]
    fn a_clock_goes_on_from_what_was_shown_last_once_it_varies() {
        let mut clock = clock(Refresh::Fixed { period: ms(10) });

        clock.turns_to(Refresh::Variable {
            shortest: ms(5),
            longest: ms(20),
        });

        assert_eq!(clock.next(ms(1001)).shown, ms(1005));
    }

    #[test]
    fn one_slow_frame_makes_the_next_ones_start_sooner() {
        let mut clock = clock(Refresh::Fixed { period: ms(10) });

        clock.was_drawn_in(ms(6));
        clock.was_drawn_in(ms(1));

        assert_eq!(clock.next(ms(1001)).starts, ms(1004) - MARGIN);
    }

    #[test]
    fn frames_that_draw_and_frames_that_do_not_are_each_planned_by_their_own_costs() {
        let mut clock = clock(Refresh::Fixed { period: ms(10) });

        clock.was_drawn_in(ms(6));
        clock.was_passed_in(ms(1));

        assert_eq!(clock.next(ms(1001)).starts, ms(1009) - MARGIN);

        clock.draws();

        assert_eq!(clock.next(ms(1001)).starts, ms(1004) - MARGIN);
    }

    #[test]
    fn a_frame_drawn_after_another_starts_at_once_and_is_shown_a_beat_after_it_or_later() {
        let mut clock = clock(Refresh::Fixed { period: ms(10) });

        clock.was_drawn_in(ms(11));

        let after = |now| clock.next_after(ms(1020), ms(now));

        assert_eq!(after(1011).starts, ms(1011));
        assert_eq!(after(1011).shown, ms(1030));
        assert_eq!(after(1000).shown, ms(1030));
        assert_eq!(after(1019).shown, ms(1040));
    }

    #[test]
    fn a_card_is_behind_only_while_its_frames_do_not_fit_a_beat_that_stands_still() {
        let behind_after = |refresh, cost| {
            let mut clock = clock(refresh);

            for _ in 0..100 {
                clock.was_drawn_in(ms(cost));
            }

            clock.is_behind()
        };
        let fixed = Refresh::Fixed { period: ms(10) };
        let variable = Refresh::Variable {
            shortest: ms(10),
            longest: ms(40),
        };

        assert!(!behind_after(fixed, 8));
        assert!(!behind_after(fixed, 9));
        assert!(behind_after(fixed, 10));
        assert!(!behind_after(variable, 15));
    }

    const BLANK: Duration = Duration::from_nanos(666_666);
    const BEAT: Duration = Duration::from_nanos(16_666_666);
    const WIDE: Duration = Duration::from_micros(1000);

    fn blanked(refresh: Refresh) -> Clock {
        let mut clock = Clock::new(refresh, BLANK);

        clock.was_shown(ms(1000));
        clock.was_drawn_in(ms(2));
        clock
    }

    fn margin_of(clock: &Clock) -> Duration {
        margin_of_after(clock, 1001)
    }

    fn misses(clock: &mut Clock, beat: u64) {
        clock.was_aimed_at(ms(beat), ms(beat - 2), ms(beat + 17));
    }

    #[test]
    fn a_frame_starts_early_enough_to_leave_the_blank_free() {
        let clock = blanked(Refresh::Fixed { period: BEAT });

        let next = clock.next(ms(1001));

        assert_eq!(next.shown, ms(1000) + BEAT);
        assert_eq!(next.starts, next.shown - ms(2) - MARGIN - BLANK);
    }

    #[test]
    fn a_quick_frame_shown_a_beat_late_makes_the_next_ones_start_sooner() {
        let mut clock = blanked(Refresh::Fixed { period: BEAT });

        let before = clock.next(ms(1001)).starts;

        misses(&mut clock, 1000);

        assert_eq!(margin_of(&clock), WIDE);
        assert_eq!(clock.next(ms(1001)).starts, before - MARGIN);
    }

    #[test]
    fn neither_a_slow_frame_nor_one_hardly_late_widens_the_margin() {
        let mut clock = blanked(Refresh::Fixed { period: BEAT });

        clock.was_aimed_at(ms(1000), ms(1000) - BLANK + ms(1), ms(1017));
        clock.was_aimed_at(ms(1000), ms(998), ms(1000) + BEAT / 2);

        assert_eq!(margin_of(&clock), MARGIN);
    }

    #[test]
    fn a_margin_is_never_over_a_quarter_of_the_shortest_period() {
        let mut clock = blanked(Refresh::Fixed { period: BEAT });

        for _ in 0..20 {
            misses(&mut clock, 1000);
        }

        assert_eq!(margin_of(&clock), BEAT / 4);

        clock.turns_to(Refresh::Variable {
            shortest: ms(8),
            longest: ms(20),
        });

        assert_eq!(margin_of(&clock), ms(2));
    }

    #[test]
    fn a_margin_narrows_again_for_every_calm_ten_seconds_and_no_further() {
        let mut clock = blanked(Refresh::Fixed { period: BEAT });

        misses(&mut clock, 2000);
        clock.was_shown(ms(12_016));

        assert_eq!(margin_of_after(&clock, 12_016), WIDE);

        clock.was_shown(ms(12_017));

        assert_eq!(margin_of_after(&clock, 12_017), WIDE - MARGIN / 5);

        clock.was_shown(ms(32_017));

        assert_eq!(margin_of_after(&clock, 32_017), WIDE - MARGIN / 5 * 3);

        clock.was_shown(ms(500_000));

        assert_eq!(margin_of_after(&clock, 500_000), MARGIN);
    }

    fn margin_of_after(clock: &Clock, now: u64) -> Duration {
        let next = clock.next(ms(now));

        next.shown - next.starts - ms(2) - BLANK
    }

    #[test]
    fn where_the_refresh_varies_the_blank_is_left_free_too() {
        let clock = blanked(Refresh::Variable {
            shortest: ms(5),
            longest: ms(20),
        });
        let lead = ms(2) + MARGIN + BLANK;

        let due = clock.next(ms(1009));
        let early = clock.next(ms(1001));
        let leisurely = clock.next_at_leisure(ms(1001));

        assert_eq!(due.starts, ms(1009));
        assert_eq!(due.shown, ms(1009) + lead);
        assert_eq!(early.shown, ms(1005));
        assert_eq!(early.starts, ms(1005) - lead);
        assert_eq!(leisurely.shown, ms(1020));
        assert_eq!(leisurely.starts, ms(1020) - lead);
    }
}
