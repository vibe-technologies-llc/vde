use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use smol::Timer;

const WITHOUT: u64 = u64::MAX;
const SMALLEST_BITE: u64 = 1024;

pub(crate) struct Throttle {
    rate: AtomicU64,
    free_from: Mutex<Option<Instant>>,
}

impl Throttle {
    pub(crate) fn new(rate: Option<u64>) -> Self {
        Self {
            rate: AtomicU64::new(rate.unwrap_or(WITHOUT)),
            free_from: Mutex::new(None),
        }
    }

    pub(crate) fn set(&self, rate: Option<u64>) {
        self.rate.store(rate.unwrap_or(WITHOUT), Ordering::Relaxed);
    }

    pub(crate) fn bite(&self, most: usize) -> usize {
        let rate = self.rate.load(Ordering::Relaxed);

        if rate == WITHOUT {
            return most;
        }

        most.min(usize::try_from((rate / 20).max(SMALLEST_BITE)).unwrap_or(usize::MAX))
    }

    pub(crate) async fn take(&self, bytes: usize) {
        if let Some(wait) = self.booked(bytes, Instant::now()) {
            Timer::after(wait).await;
        }
    }

    fn booked(&self, bytes: usize, now: Instant) -> Option<Duration> {
        const LONGEST: Duration = Duration::from_secs(2);

        let rate = self.rate.load(Ordering::Relaxed);

        if rate == WITHOUT {
            return None;
        }

        let cost = Duration::from_secs_f64(bytes as f64 / rate.max(1) as f64);
        let mut free_from = self.free_from.lock();

        let begin = free_from.unwrap_or(now).clamp(
            now.checked_sub(Duration::from_millis(50)).unwrap_or(now),
            now + LONGEST,
        );
        let end = begin + cost.min(LONGEST);

        *free_from = Some(end);

        Some(end.saturating_duration_since(now)).filter(|wait| !wait.is_zero())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_taken_together_keeps_to_the_rate() {
        let throttle = Throttle::new(Some(1000));
        let now = Instant::now();

        let waits: Vec<Duration> = (0..5).filter_map(|_| throttle.booked(100, now)).collect();

        assert_eq!(waits.last(), Some(&Duration::from_millis(500)));
        assert_eq!(throttle.bite(1 << 20), 1024);

        throttle.set(None);

        assert_eq!(throttle.booked(1 << 30, now), None);
        assert_eq!(throttle.bite(1 << 20), 1 << 20);
    }
}
