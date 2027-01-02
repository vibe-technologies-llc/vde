use std::time::Duration;

use jiff::Timestamp;

pub const REFRESH_INTERVAL: Duration = Duration::from_secs(30 * 60);
pub const INITIAL_BACKOFF: Duration = Duration::from_secs(60);
pub const MAX_BACKOFF: Duration = Duration::from_secs(30 * 60);
pub const MAX_RETRY_AFTER: Duration = Duration::from_secs(24 * 3600);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RefreshPolicy {
    last_success: Option<Timestamp>,
    consecutive_failures: u32,
    next_allowed: Option<Timestamp>,
    server_hold_until: Option<Timestamp>,
    network_online: bool,
}

impl Default for RefreshPolicy {
    fn default() -> Self {
        Self::new(true)
    }
}

impl RefreshPolicy {
    pub const fn new(network_online: bool) -> Self {
        Self {
            last_success: None,
            consecutive_failures: 0,
            next_allowed: None,
            server_hold_until: None,
            network_online,
        }
    }

    pub fn set_network_online(&mut self, online: bool) {
        self.network_online = online;
    }

    pub const fn is_network_online(&self) -> bool {
        self.network_online
    }

    pub const fn last_success(&self) -> Option<Timestamp> {
        self.last_success
    }

    pub const fn consecutive_failures(&self) -> u32 {
        self.consecutive_failures
    }

    pub const fn next_allowed(&self) -> Option<Timestamp> {
        self.next_allowed
    }

    pub fn held_until(&self, now: Timestamp) -> Option<Timestamp> {
        self.server_hold_until.filter(|until| now < *until)
    }

    pub fn should_fetch(&self, now: Timestamp, forced: bool) -> bool {
        if !self.network_online {
            return false;
        }

        if self.held_until(now).is_some() {
            return false;
        }

        if forced {
            return true;
        }

        self.next_allowed.is_none_or(|due| now >= due)
    }

    pub fn record_success(&mut self, at: Timestamp) {
        self.last_success = Some(at);
        self.consecutive_failures = 0;
        self.server_hold_until = None;
        self.next_allowed = add_duration(at, REFRESH_INTERVAL);
    }

    pub fn record_failure(&mut self, at: Timestamp, retry_after: Option<Duration>) {
        self.consecutive_failures = self.consecutive_failures.saturating_add(1);

        let shift = self.consecutive_failures.saturating_sub(1).min(10);
        let exponential = INITIAL_BACKOFF
            .saturating_mul(1_u32 << shift)
            .min(MAX_BACKOFF);

        if let Some(hint) = retry_after {
            let clamped = hint.min(MAX_RETRY_AFTER);
            let hold = add_duration(at, clamped);

            self.server_hold_until = hold;
            self.next_allowed = add_duration(at, clamped.max(exponential));
        } else {
            self.next_allowed = add_duration(at, exponential);
        }
    }
}

fn add_duration(base: Timestamp, delta: Duration) -> Option<Timestamp> {
    let seconds = i64::try_from(delta.as_secs()).ok()?;

    Timestamp::from_second(base.as_second().saturating_add(seconds)).ok()
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use jiff::Timestamp;

    use super::{INITIAL_BACKOFF, MAX_BACKOFF, MAX_RETRY_AFTER, REFRESH_INTERVAL, RefreshPolicy};

    fn at(seconds: i64) -> Timestamp {
        Timestamp::from_second(seconds).expect("timestamp")
    }

    #[test]
    fn refresh_waits_half_an_hour_unless_forced() {
        let mut policy = RefreshPolicy::new(true);
        let t0 = at(1_700_000_000);

        assert!(policy.should_fetch(t0, false));

        policy.record_success(t0);

        assert!(!policy.should_fetch(at(t0.as_second() + 1799), false));
        assert!(policy.should_fetch(at(t0.as_second() + 1799), true));
        assert!(policy.should_fetch(
            at(t0.as_second() + REFRESH_INTERVAL.as_secs() as i64),
            false
        ));
    }

    #[test]
    fn failures_back_off_exponentially_and_reset_on_success() {
        let mut policy = RefreshPolicy::new(true);
        let t0 = at(1_700_000_000);

        policy.record_failure(t0, None);

        assert_eq!(
            policy.next_allowed(),
            Some(at(t0.as_second() + INITIAL_BACKOFF.as_secs() as i64))
        );

        policy.record_failure(t0, None);

        assert_eq!(
            policy.next_allowed(),
            Some(at(t0.as_second() + 2 * INITIAL_BACKOFF.as_secs() as i64))
        );

        for _ in 0..10 {
            policy.record_failure(t0, None);
        }

        assert_eq!(
            policy.next_allowed(),
            Some(at(t0.as_second() + MAX_BACKOFF.as_secs() as i64))
        );

        policy.record_success(t0);

        assert_eq!(policy.consecutive_failures(), 0);
    }

    #[test]
    fn nothing_is_fetched_while_there_is_no_network() {
        let mut policy = RefreshPolicy::new(false);
        let t0 = at(1_700_000_000);

        assert!(!policy.should_fetch(t0, false));
        assert!(!policy.should_fetch(t0, true));

        policy.set_network_online(true);

        assert!(policy.should_fetch(t0, false));
    }

    #[test]
    fn retry_after_is_honoured_up_to_one_day_and_blocks_forced_fetches() {
        let mut policy = RefreshPolicy::new(true);
        let t0 = at(1_700_000_000);

        policy.record_failure(t0, Some(Duration::from_secs(6 * 3600)));

        assert_eq!(policy.held_until(t0), Some(at(t0.as_second() + 6 * 3600)));
        assert!(!policy.should_fetch(at(t0.as_second() + 3 * 3600), true));
        assert!(policy.should_fetch(at(t0.as_second() + 6 * 3600), false));

        policy.record_failure(t0, Some(Duration::from_secs(48 * 3600)));

        assert_eq!(
            policy.held_until(t0),
            Some(at(t0.as_second() + MAX_RETRY_AFTER.as_secs() as i64))
        );
    }
}
