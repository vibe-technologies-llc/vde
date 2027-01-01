#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Share(u32);

impl Share {
    const WHOLE: u32 = 100_000;

    pub const HALF: Self = Self(Self::WHOLE / 2);

    pub const fn of_the_whole(parts: u32) -> Option<Self> {
        if parts <= Self::WHOLE {
            Some(Self(parts))
        } else {
            None
        }
    }

    pub const fn parts(self) -> u32 {
        self.0
    }

    pub fn with_a_line_at(line: i32, length: i32) -> Self {
        let line = u64::from(line.clamp(0, length.max(0)).unsigned_abs());
        let length = u64::from(length.max(1).unsigned_abs());

        Self((line * u64::from(Self::WHOLE)).div_ceil(length) as u32)
    }

    pub fn least_whole_of(self, first: i32, second: i32) -> i32 {
        let whole = |part: i32, share: u32| {
            let part = u64::from(part.max(0).unsigned_abs());

            (part * u64::from(Self::WHOLE)).div_ceil(u64::from(share.max(1)))
        };
        let is_enough = |length: i32| {
            let taken = self.of(length);

            taken >= first && length - taken >= second
        };
        let enough = whole(first, self.0).max(whole(second, Self::WHOLE - self.0));

        let mut least = i32::try_from(enough).unwrap_or(i32::MAX);

        while least > 0 && is_enough(least - 1) {
            least -= 1;
        }

        least
    }

    pub const fn of(self, length: i32) -> i32 {
        (length as i64 * self.0 as i64 / Self::WHOLE as i64) as i32
    }
}

#[cfg(test)]
mod tests {
    use super::Share;

    #[test]
    fn the_least_whole_gives_both_parts_what_they_need_and_one_less_does_not() {
        for line in [1, 160, 999, 1720, 2340, 3039] {
            let share = Share::with_a_line_at(line, 3040);

            for (first, second) in [(0, 700), (400, 700), (1, 1), (900, 0)] {
                let whole = share.least_whole_of(first, second);
                let is_enough =
                    |length: i32| share.of(length) >= first && length - share.of(length) >= second;

                assert!(is_enough(whole), "{line} {first} {second}");
                assert!(!is_enough(whole - 1), "{line} {first} {second}");
            }

            assert!(share.least_whole_of(line, 3040 - line) <= 3040);
        }
    }
}
