use std::time::Duration;

const FIRST_PAUSE: Duration = Duration::from_millis(100);
const LONGEST_PAUSE: Duration = Duration::from_secs(2);
const BLUR_RETURNS_AFTER: Duration = Duration::from_secs(5);
const GIVEN_UP_AFTER: Duration = Duration::from_secs(30);
const MANY_IN_A_ROW: u32 = 10;

#[derive(Clone, Copy, Debug)]
struct Failing {
    since: Duration,
    many: u32,
    tries_at: Duration,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Trouble {
    failing: Option<Failing>,
    plain_until: Option<Duration>,
}

impl Trouble {
    pub fn failed(&mut self, now: Duration) -> bool {
        let before = self.failing;
        let many = before.map_or(1, |failing| failing.many.saturating_add(1));
        let doubled = 1_u32.checked_shl(many - 1).unwrap_or(u32::MAX);
        let pause = FIRST_PAUSE.saturating_mul(doubled).min(LONGEST_PAUSE);

        self.failing = Some(Failing {
            since: before.map_or(now, |failing| failing.since),
            many,
            tries_at: now + pause,
        });
        self.plain_until = None;
        before.is_none()
    }

    pub fn succeeded(&mut self, now: Duration) -> bool {
        let was_failing = self.failing.take().is_some();

        if was_failing {
            self.plain_until = Some(now + BLUR_RETURNS_AFTER);
        }

        was_failing
    }

    pub fn waits_until(&self, now: Duration) -> Option<Duration> {
        self.failing
            .map(|failing| failing.tries_at)
            .filter(|tries_at| *tries_at > now)
    }

    pub fn tries_again_at(&self) -> Option<Duration> {
        self.failing.map(|failing| failing.tries_at)
    }

    pub const fn is_failing(&self) -> bool {
        self.failing.is_some()
    }

    pub const fn is_without_blur(&self) -> bool {
        self.failing.is_some() || self.plain_until.is_some()
    }

    pub const fn blurs_again_at(&self) -> Option<Duration> {
        self.plain_until
    }

    pub fn blurs_again(&mut self, now: Duration) -> bool {
        self.plain_until.take_if(|until| *until <= now).is_some()
    }

    fn is_hopeless(&self, now: Duration) -> bool {
        self.failing.is_some_and(|failing| {
            failing.many >= MANY_IN_A_ROW && now.saturating_sub(failing.since) >= GIVEN_UP_AFTER
        })
    }
}

pub fn are_all_hopeless<'a>(screens: impl IntoIterator<Item = &'a Trouble>, now: Duration) -> bool {
    let mut screens = screens.into_iter().peekable();

    screens.peek().is_some() && screens.all(|screen| screen.is_hopeless(now))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{Trouble, are_all_hopeless};

    const fn ms(count: u64) -> Duration {
        Duration::from_millis(count)
    }

    fn failing_until(trouble: &mut Trouble, end: Duration) -> (Duration, usize) {
        let mut now = ms(0);
        let mut tries = 0;

        while now < end {
            trouble.failed(now);
            tries += 1;
            now = trouble.waits_until(now).expect("a next try");
        }

        (now, tries)
    }

    #[test]
    fn a_failed_frame_is_tried_again_after_a_pause_that_doubles_up_to_two_seconds() {
        let mut trouble = Trouble::default();
        let mut now = ms(1000);

        let pauses: Vec<u128> = (0..8)
            .map(|_| {
                trouble.failed(now);

                let tries_at = trouble.waits_until(now).unwrap();
                let pause = tries_at - now;

                now = tries_at;

                assert_eq!(trouble.waits_until(now), None);
                pause.as_millis()
            })
            .collect();

        assert_eq!(pauses, [100, 200, 400, 800, 1600, 2000, 2000, 2000]);
    }

    #[test]
    fn a_try_that_is_overdue_is_still_known_until_it_was_made() {
        let mut trouble = Trouble::default();

        assert_eq!(trouble.tries_again_at(), None);
        assert!(!trouble.is_failing());

        trouble.failed(ms(0));

        assert!(trouble.is_failing());
        assert_eq!(trouble.waits_until(ms(5000)), None);
        assert_eq!(trouble.tries_again_at(), Some(ms(100)));

        trouble.succeeded(ms(5000));

        assert_eq!(trouble.tries_again_at(), None);
    }

    #[test]
    fn a_screen_is_told_of_once_until_a_frame_succeeds_again() {
        let mut trouble = Trouble::default();

        assert!(trouble.failed(ms(0)));
        assert!(!trouble.failed(ms(100)));
        assert!(trouble.succeeded(ms(300)));
        assert!(!trouble.succeeded(ms(316)));
        assert!(trouble.failed(ms(400)));
        assert_eq!(trouble.waits_until(ms(400)), Some(ms(500)));
    }

    #[test]
    fn blur_stays_away_until_frames_have_succeeded_for_some_seconds() {
        let mut trouble = Trouble::default();

        assert!(!trouble.is_without_blur());

        trouble.failed(ms(0));

        assert!(trouble.is_without_blur());
        assert_eq!(trouble.blurs_again_at(), None);

        trouble.succeeded(ms(100));
        trouble.succeeded(ms(3000));

        assert!(!trouble.blurs_again(ms(5099)));
        assert!(trouble.is_without_blur());
        assert_eq!(trouble.blurs_again_at(), Some(ms(5100)));
        assert!(trouble.blurs_again(ms(5100)));
        assert!(!trouble.is_without_blur());
        assert!(!trouble.blurs_again(ms(9000)));
    }

    #[test]
    fn the_session_is_given_up_only_after_half_a_minute_of_failures_on_every_screen() {
        let mut broken = Trouble::default();
        let working = Trouble::default();

        let (almost, _) = failing_until(&mut broken, ms(28_000));

        assert!(!are_all_hopeless([&broken], almost));

        let (end, tries) = failing_until(&mut broken, ms(2000));

        assert!(tries < 40);
        assert!(!are_all_hopeless([&broken], end));
        assert!(are_all_hopeless([&broken], ms(30_000)));
        assert!(!are_all_hopeless([&broken, &working], ms(30_000)));
        assert!(!are_all_hopeless([], ms(30_000)));

        broken.succeeded(ms(30_000));

        assert!(!are_all_hopeless([&broken], ms(60_000)));
    }

    #[test]
    fn a_long_sleep_after_one_failure_is_not_many_failures() {
        let mut trouble = Trouble::default();

        trouble.failed(ms(0));

        assert!(!are_all_hopeless([&trouble], ms(3_600_000)));
    }
}
