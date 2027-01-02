use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pace {
    pub every: Duration,
    pub patience: Duration,
}

impl Pace {
    pub const QUICK: Self = Self {
        every: Duration::from_secs(5),
        patience: Duration::from_secs(2),
    };
    pub const SLOW: Self = Self {
        every: Duration::from_mins(9),
        patience: Duration::from_secs(10),
    };

    const SHORTEST: Duration = Duration::from_millis(50);
    const LONGEST: Duration = Duration::from_hours(1);

    #[must_use]
    pub fn within_reason(self) -> Self {
        Self {
            every: self.every.clamp(Self::SHORTEST, Self::LONGEST),
            patience: self.patience.clamp(Self::SHORTEST, Self::LONGEST),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Due {
    Beat(u64),
    Dead,
    Nothing { until: Instant },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Leads,
    Follows,
}

#[derive(Debug)]
pub struct Pulse {
    part: Part,
    pace: Pace,
    heard_at: Instant,
    owed_since: Option<Instant>,
    asked: Option<Asked>,
    asks_now: Option<Duration>,
    last: u64,
}

#[derive(Clone, Copy, Debug)]
struct Asked {
    beat: u64,
    dead_at: Instant,
}

impl Pulse {
    pub const fn new(part: Part, pace: Pace, now: Instant) -> Self {
        Self {
            part,
            pace,
            heard_at: now,
            owed_since: None,
            asked: None,
            asks_now: None,
            last: 0,
        }
    }

    pub const fn pace(&self) -> Pace {
        self.pace
    }

    pub const fn take_pace(&mut self, pace: Pace) {
        self.pace = pace;
    }

    pub const fn heard(&mut self, now: Instant) {
        self.heard_at = now;
    }

    pub const fn owes(&mut self, since: Option<Instant>) {
        self.owed_since = since;
    }

    pub fn answered(&mut self, beat: u64) {
        if self.asked.is_some_and(|asked| asked.beat == beat) {
            self.asked = None;
        }
    }

    pub const fn ask_now(&mut self, patience: Duration) {
        self.asks_now = Some(patience);
    }

    pub fn due(&mut self, now: Instant) -> Due {
        if let Some(patience) = self.asks_now.take() {
            return self.asks(now, patience);
        }

        if let Some(Asked { dead_at, .. }) = self.asked {
            return if now >= dead_at {
                Due::Dead
            } else {
                Due::Nothing { until: dead_at }
            };
        }

        let next = match self.part {
            Part::Leads => self.heard_at + self.pace.every,
            Part::Follows => self.heard_at + self.pace.every * 2 + self.pace.patience,
        };
        let next = self.owed_since.map_or(next, |since| {
            next.min(since.max(self.heard_at) + self.pace.patience / 2)
        });

        if now < next {
            return Due::Nothing { until: next };
        }

        self.asks(now, self.pace.patience)
    }

    fn asks(&mut self, now: Instant, patience: Duration) -> Due {
        self.last += 1;
        self.asked = Some(Asked {
            beat: self.last,
            dead_at: now + patience,
        });
        Due::Beat(self.last)
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{Due, Pace, Part, Pulse};

    const SECOND: Duration = Duration::from_secs(1);
    const PACE: Pace = Pace {
        every: Duration::from_secs(5),
        patience: Duration::from_secs(2),
    };

    #[test]
    fn a_line_that_is_silent_is_asked_and_given_up_when_it_does_not_answer() {
        let begun = Instant::now();
        let mut pulse = Pulse::new(Part::Leads, PACE, begun);

        assert_eq!(
            pulse.due(begun),
            Due::Nothing {
                until: begun + 5 * SECOND
            }
        );
        assert_eq!(pulse.due(begun + 5 * SECOND), Due::Beat(1));
        assert_eq!(
            pulse.due(begun + 6 * SECOND),
            Due::Nothing {
                until: begun + 7 * SECOND
            }
        );
        assert_eq!(pulse.due(begun + 7 * SECOND), Due::Dead);
    }

    #[test]
    fn an_answer_puts_the_next_question_off() {
        let begun = Instant::now();
        let mut pulse = Pulse::new(Part::Leads, PACE, begun);

        assert_eq!(pulse.due(begun + 5 * SECOND), Due::Beat(1));

        pulse.heard(begun + 6 * SECOND);
        pulse.answered(1);

        assert_eq!(
            pulse.due(begun + 7 * SECOND),
            Due::Nothing {
                until: begun + 11 * SECOND
            }
        );
    }

    #[test]
    fn an_old_answer_is_none_to_the_question_that_was_asked_last() {
        let begun = Instant::now();
        let mut pulse = Pulse::new(Part::Leads, PACE, begun);

        assert_eq!(pulse.due(begun + 5 * SECOND), Due::Beat(1));

        pulse.ask_now(SECOND / 2);

        assert_eq!(pulse.due(begun + 5 * SECOND), Due::Beat(2));

        pulse.answered(1);

        assert_eq!(pulse.due(begun + 6 * SECOND), Due::Dead);
    }

    #[test]
    fn a_word_that_is_not_confirmed_is_asked_after_long_before_the_next_beat() {
        let begun = Instant::now();
        let mut pulse = Pulse::new(Part::Follows, PACE, begun);

        pulse.owes(Some(begun + SECOND));

        assert_eq!(pulse.due(begun + 2 * SECOND), Due::Beat(1));
        assert_eq!(pulse.due(begun + 4 * SECOND), Due::Dead);
    }

    #[test]
    fn who_follows_waits_for_two_beats_before_it_asks() {
        let begun = Instant::now();
        let mut pulse = Pulse::new(Part::Follows, PACE, begun);

        assert_eq!(
            pulse.due(begun),
            Due::Nothing {
                until: begun + 12 * SECOND
            }
        );
    }
}
