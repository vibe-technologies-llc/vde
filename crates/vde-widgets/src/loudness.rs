use vde_core::Rgb;

use crate::{Rect, Sketch};

const HEARD: usize = 12;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Loudness {
    levels: [f32; HEARD],
    is_turned: bool,
}

impl Loudness {
    pub const fn of(levels: [f32; HEARD]) -> Self {
        Self {
            levels,
            is_turned: false,
        }
    }

    pub fn hears(&mut self, peak: f32) {
        self.levels.rotate_left(1);
        self.levels[HEARD - 1] = peak.clamp(0.0, 1.0).sqrt();
        self.is_turned = !self.is_turned;
    }

    pub fn falls_silent(&mut self) {
        self.levels = [0.0; HEARD];
    }

    pub fn draw(&self, within: Rect, colour: Rgb, on: &mut Sketch<'_>) {
        const THICK: f32 = 1.25;

        let thick = on.of(THICK);
        let middle = within.y + within.height / 2.0;
        let highest = (within.height - thick) / 2.0;

        on.curve(within, thick, colour, 0.0, |across| {
            Some(middle - highest * self.swing_at(across / within.width))
        });
    }

    fn swing_at(&self, share: f32) -> f32 {
        let at = share.clamp(0.0, 1.0) * (HEARD - 1) as f32;
        let before = (at as usize).min(HEARD - 2);

        let eased = (1.0 - ((at - before as f32) * std::f32::consts::PI).cos()) / 2.0;
        let swing = |at: usize| {
            if at.is_multiple_of(2) == self.is_turned {
                -self.levels[at]
            } else {
                self.levels[at]
            }
        };

        swing(before) * (1.0 - eased) + swing(before + 1) * eased
    }
}

#[cfg(test)]
mod tests {
    use super::{HEARD, Loudness};

    #[test]
    fn the_wave_runs_on_by_one_step_as_something_is_heard_and_lies_still_in_silence() {
        let mut loudness = Loudness::default();

        assert!((0..=20_u8).all(|at| loudness.swing_at(f32::from(at) / 20.0) == 0.0));

        loudness.hears(0.25);

        let last = 1.0;
        let one_before = (HEARD - 2) as f32 / (HEARD - 1) as f32;
        let swung = loudness.swing_at(last);

        assert_eq!(swung.abs(), 0.5);

        loudness.hears(1.0);

        assert!((loudness.swing_at(one_before) - swung).abs() < 0.001);
        assert!((loudness.swing_at(last) + swung.signum()).abs() < 0.001);

        loudness.falls_silent();

        assert_eq!(loudness.swing_at(last), 0.0);
    }
}
