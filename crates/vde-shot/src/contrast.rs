use vde_core::Rgb;
use vde_toolkit::theme;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Fails,
    Aa,
    Aaa,
}

#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub struct Contrast(f32);

impl Contrast {
    const FOR_SHAPES: f32 = 3.0;
    const FOR_TEXT: f32 = 4.5;
    const AT_ITS_BEST: f32 = 7.0;

    pub fn between(one: [u8; 3], other: [u8; 3]) -> Self {
        let [one, other] = [one, other].map(|[red, green, blue]| Rgb::new(red, green, blue));

        Self(theme::contrast(one, other))
    }

    pub fn written(self) -> String {
        const LOST_IN_RECKONING: f32 = 0.001;

        let hundredths = (self.0 * 100.0 + LOST_IN_RECKONING).floor();

        format!("{:.2} : 1", f64::from(hundredths) / 100.0)
    }

    pub const fn of_text(self) -> Level {
        self.held_to(Self::FOR_TEXT, Self::AT_ITS_BEST)
    }

    pub const fn of_large_text(self) -> Level {
        self.held_to(Self::FOR_SHAPES, Self::FOR_TEXT)
    }

    pub const fn of_shapes(self) -> Level {
        self.held_to(Self::FOR_SHAPES, f32::INFINITY)
    }

    const fn held_to(self, least: f32, best: f32) -> Level {
        if self.0 >= best {
            Level::Aaa
        } else if self.0 >= least {
            Level::Aa
        } else {
            Level::Fails
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Contrast, Level};

    const WHITE: [u8; 3] = [255; 3];

    #[test]
    fn two_colours_are_held_to_what_wcag_asks_for() {
        let black = Contrast::between([0; 3], WHITE);
        let just_too_pale = Contrast::between([0x77; 3], WHITE);
        let just_enough = Contrast::between([0x76; 3], WHITE);

        assert_eq!(black.written(), "21.00 : 1");
        assert_eq!(black.of_text(), Level::Aaa);
        assert_eq!(black.of_shapes(), Level::Aa);
        assert_eq!(just_too_pale.of_text(), Level::Fails);
        assert_eq!(just_too_pale.of_large_text(), Level::Aa);
        assert_eq!(just_enough.of_text(), Level::Aa);
        assert_eq!(just_enough.of_large_text(), Level::Aaa);
    }

    #[test]
    fn a_contrast_that_fails_is_never_rounded_up_to_one_that_passes() {
        assert_eq!(Contrast::between([0x77; 3], WHITE).written(), "4.47 : 1");
        assert_eq!(Contrast(4.499).written(), "4.49 : 1");
        assert_eq!(Contrast(4.499).of_text(), Level::Fails);
    }
}
