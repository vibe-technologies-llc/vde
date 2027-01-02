use std::time::{Duration, Instant};

const FIRST_PAUSE: Duration = Duration::from_millis(100);
const LONGEST_PAUSE: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, Default)]
pub struct Want {
    failed: u32,
    tries_at: Option<Instant>,
}

impl Want {
    pub fn is_felt(&mut self, now: Instant) -> bool {
        let doubled = 1_u32.checked_shl(self.failed).unwrap_or(u32::MAX);

        self.tries_at = Some(now + FIRST_PAUSE.saturating_mul(doubled).min(LONGEST_PAUSE));
        self.failed = self.failed.saturating_add(1);
        self.failed == 1
    }

    pub fn is_met(&mut self) {
        *self = Self::default();
    }

    pub fn may_try_again(&mut self, now: Instant) {
        self.tries_at.take_if(|at| *at <= now);
    }

    pub const fn tries_at(&self) -> Option<Instant> {
        self.tries_at
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::Want;

    #[test]
    fn a_window_that_found_no_memory_waits_longer_each_time_and_two_seconds_at_most() {
        let mut want = Want::default();
        let mut now = Instant::now();

        let pauses: Vec<Duration> = (0..8)
            .map(|_| {
                want.is_felt(now);

                let at = want.tries_at().unwrap();
                let pause = at - now;

                want.may_try_again(now);

                assert_eq!(want.tries_at(), Some(at));

                want.may_try_again(at);

                assert_eq!(want.tries_at(), None);

                now = at;
                pause
            })
            .collect();

        assert_eq!(
            pauses,
            [100, 200, 400, 800, 1600, 2000, 2000, 2000].map(Duration::from_millis)
        );
    }

    #[test]
    fn the_want_of_memory_is_told_once_until_it_was_met() {
        let mut want = Want::default();
        let now = Instant::now();

        assert!(want.is_felt(now));
        assert!(!want.is_felt(now));

        want.is_met();

        assert_eq!(want.tries_at(), None);
        assert!(want.is_felt(now));
    }
}
