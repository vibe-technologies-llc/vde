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

    pub const fn of(self, length: i32) -> i32 {
        (length as i64 * self.0 as i64 / Self::WHOLE as i64) as i32
    }
}
