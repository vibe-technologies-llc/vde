use std::time::{Duration, Instant};

const HALF: Duration = Duration::from_millis(530);
const HALVES: u32 = 20;

#[derive(Clone, Copy, Debug)]
pub struct Blinking {
    began: Instant,
}

impl Blinking {
    pub const fn since(began: Instant) -> Self {
        Self { began }
    }

    fn halves_gone(self, now: Instant) -> u32 {
        let gone = now.saturating_duration_since(self.began).as_nanos() / HALF.as_nanos();

        u32::try_from(gone).map_or(HALVES, |gone| gone.min(HALVES))
    }

    pub fn is_out_at(self, now: Instant) -> bool {
        self.halves_gone(now) % 2 == 1
    }

    pub fn turns_at(self, now: Instant) -> Option<Instant> {
        let gone = self.halves_gone(now);

        (gone < HALVES).then(|| self.began + HALF * (gone + 1))
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::{Blinking, HALF, HALVES};

    #[test]
    fn a_cursor_goes_out_and_comes_back_by_turns() {
        let began = Instant::now();
        let blinking = Blinking::since(began);

        assert!(!blinking.is_out_at(began + HALF / 2));
        assert!(blinking.is_out_at(began + HALF));
        assert!(!blinking.is_out_at(began + HALF * 2));
        assert_eq!(blinking.turns_at(began + HALF / 2), Some(began + HALF));
    }

    #[test]
    fn a_cursor_nobody_moves_stays_lit_in_the_end_and_wakes_nobody() {
        let began = Instant::now();
        let blinking = Blinking::since(began);

        let later = began + HALF * (HALVES + 7);

        assert!(!blinking.is_out_at(later));
        assert_eq!(blinking.turns_at(later), None);
    }
}
