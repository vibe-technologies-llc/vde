const FULL: u8 = 32;
const ADDED_BY_ONE_TOO_SLOW: u8 = 4;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Strain {
    weight: u8,
    is_behind: bool,
}

impl Strain {
    pub fn had_a_frame(&mut self, fits_a_beat: bool) {
        self.weight = if fits_a_beat {
            self.weight.saturating_sub(1)
        } else {
            (self.weight + ADDED_BY_ONE_TOO_SLOW).min(FULL)
        };
        self.is_behind = match self.weight {
            0 => false,
            FULL => true,
            _ => self.is_behind,
        };
    }

    pub const fn is_behind(self) -> bool {
        self.is_behind
    }
}

#[cfg(test)]
mod tests {
    use super::Strain;

    fn turns(strain: &mut Strain, frames: impl IntoIterator<Item = bool>) -> usize {
        let mut turns = 0;

        for fits_a_beat in frames {
            let before = strain.is_behind();

            strain.had_a_frame(fits_a_beat);
            turns += usize::from(strain.is_behind() != before);
        }

        turns
    }

    #[test]
    fn eight_slow_frames_put_a_card_behind_and_32_quick_ones_bring_it_back() {
        let mut strain = Strain::default();

        turns(&mut strain, [false; 7]);

        assert!(!strain.is_behind());

        turns(&mut strain, [false]);

        assert!(strain.is_behind());

        turns(&mut strain, [true; 31]);

        assert!(strain.is_behind());

        turns(&mut strain, [true]);

        assert!(!strain.is_behind());
    }

    #[test]
    fn a_slow_frame_now_and_then_never_puts_a_card_behind() {
        let mut strain = Strain::default();

        assert_eq!(turns(&mut strain, (0..10_000).map(|at| at % 6 != 0)), 0);
        assert!(!strain.is_behind());
    }

    #[test]
    fn frames_that_are_slow_by_turns_change_it_once_and_not_back() {
        for every in 2..=4 {
            let mut strain = Strain::default();

            let slow_by_turns = (0..10_000).map(|at| at % every != 0);

            assert_eq!(turns(&mut strain, slow_by_turns), 1, "{every}");
            assert!(strain.is_behind(), "{every}");
        }
    }
}
