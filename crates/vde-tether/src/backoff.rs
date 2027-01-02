use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Looked {
    At,
    Away,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Backoff {
    failed: u32,
}

impl Backoff {
    const FIRST: Duration = Duration::from_millis(50);
    const CEILING_LOOKED_AT: Duration = Duration::from_millis(500);
    const CEILING_LOOKED_AWAY: Duration = Duration::from_mins(5);

    pub const fn begin_anew(&mut self) {
        self.failed = 0;
    }

    pub fn next(&mut self, looked: Looked, chance: u8) -> Duration {
        let (grows_by, ceiling) = match looked {
            Looked::At => (2, Self::CEILING_LOOKED_AT),
            Looked::Away => (4, Self::CEILING_LOOKED_AWAY),
        };

        let wait = Self::FIRST
            .saturating_mul(u32::saturating_pow(grows_by, self.failed))
            .min(ceiling);

        self.failed = self.failed.saturating_add(1);
        wait - wait * u32::from(chance) / (4 * 256)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{Backoff, Looked};

    fn waits(looked: Looked, count: usize) -> Vec<Duration> {
        let mut backoff = Backoff::default();

        (0..count).map(|_| backoff.next(looked, 0)).collect()
    }

    #[test]
    fn while_somebody_looks_it_never_waits_longer_than_half_a_second() {
        let waits = waits(Looked::At, 100);

        assert_eq!(waits[0], Duration::from_millis(50));
        assert!(waits.is_sorted());
        assert_eq!(waits[99], Duration::from_millis(500));
    }

    #[test]
    fn from_behind_it_tries_a_few_times_at_once_and_then_every_few_minutes() {
        let waits = waits(Looked::Away, 50);

        assert!(waits[..3].iter().sum::<Duration>() < Duration::from_secs(2));
        assert_eq!(waits[49], Duration::from_mins(5));
    }

    #[test]
    fn chance_only_shortens_a_wait_and_by_a_quarter_at_most() {
        let usual = Backoff::default().next(Looked::At, 0);

        for chance in 0..=u8::MAX {
            let wait = Backoff::default().next(Looked::At, chance);

            assert!(wait <= usual && wait >= usual * 3 / 4);
        }
    }
}
