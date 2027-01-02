use std::{
    fmt,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use crate::keys::PublicKey;

pub const SERVICE: &str = "_vde-phone._tcp";

const DAY: Duration = Duration::from_hours(24);
const LENGTH: usize = 10;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Day(u64);

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
pub struct Sign([u8; LENGTH]);

impl Day {
    pub fn of(time: SystemTime) -> Self {
        let since = time.duration_since(UNIX_EPOCH).unwrap_or_default();

        Self(since.as_secs() / DAY.as_secs())
    }

    pub fn ends_in(time: SystemTime) -> Duration {
        let since = time.duration_since(UNIX_EPOCH).unwrap_or_default();

        DAY - Duration::from_secs(since.as_secs() % DAY.as_secs())
    }

    fn around(self) -> [Self; 3] {
        [
            self,
            Self(self.0.saturating_sub(1)),
            Self(self.0.saturating_add(1)),
        ]
    }
}

impl Sign {
    pub fn of(computer: &PublicKey, day: Day) -> Self {
        const MEANT_FOR: &str = "vde-tether 2027-01 sign of a computer for one day";

        let mut hasher = blake3::Hasher::new_derive_key(MEANT_FOR);
        let mut sign = [0; LENGTH];

        hasher.update(computer.bytes());
        hasher.update(&day.0.to_be_bytes());
        hasher.finalize_xof().fill(&mut sign);
        Self(sign)
    }

    pub fn is_of(name: &str, computer: &PublicKey, today: Day) -> bool {
        today
            .around()
            .into_iter()
            .any(|day| name.eq_ignore_ascii_case(&Self::of(computer, day).to_string()))
    }
}

impl fmt::Display for Sign {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0
            .iter()
            .try_for_each(|byte| write!(formatter, "{byte:02x}"))
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, UNIX_EPOCH};

    use super::{Day, Sign};
    use crate::PublicKey;

    #[test]
    fn a_sign_changes_with_the_day_and_is_known_a_day_early_and_late() {
        let computer = PublicKey::new([8; 32]);
        let other = PublicKey::new([9; 32]);
        let sign = Sign::of(&computer, Day(20_000)).to_string();

        assert_ne!(sign, Sign::of(&computer, Day(20_001)).to_string());

        for (day, is_known) in [
            (19_998, false),
            (19_999, true),
            (20_000, true),
            (20_001, true),
            (20_002, false),
        ] {
            assert_eq!(Sign::is_of(&sign, &computer, Day(day)), is_known, "{day}");
            assert!(!Sign::is_of(&sign, &other, Day(day)));
        }
    }

    #[test]
    fn a_day_ends_at_midnight() {
        let time = UNIX_EPOCH + Duration::from_hours(24 * 3 + 23);

        assert!(Day::of(time) == Day(3));
        assert_eq!(Day::ends_in(time), Duration::from_hours(1));
    }
}
