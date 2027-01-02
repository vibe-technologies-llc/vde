use crate::{matrix::Matrix, primaries::Primaries};

const LIGHT_OF_BT709: [f64; 3] = [0.2126, 0.7152, 0.0722];
const GAMMA_LIGHTNESS_IS_TURNED_IN: f64 = 2.2;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sight {
    #[default]
    Full,
    Grey,
    WeakInRed,
    WeakInGreen,
    WeakInBlue,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Filter {
    pub warmth: Option<f64>,
    pub sight: Sight,
}

impl Filter {
    pub const fn warmed(kelvin: f64) -> Self {
        Self {
            warmth: Some(kelvin),
            sight: Sight::Full,
        }
    }

    pub fn is_none(&self) -> bool {
        *self == Self::default()
    }
}

pub fn turned_to_dark(light: [f64; 3]) -> [f64; 3] {
    let seen = light.map(|light| light.max(0.0).powf(GAMMA_LIGHTNESS_IS_TURNED_IN.recip()));
    let brightest = seen.into_iter().fold(1.0, f64::max);
    let within = seen.map(|seen| seen / brightest);

    let most = within.into_iter().fold(0.0, f64::max);
    let least = within.into_iter().fold(1.0, f64::min);

    within.map(|seen| {
        (seen + 1.0 - most - least)
            .clamp(0.0, 1.0)
            .powf(GAMMA_LIGHTNESS_IS_TURNED_IN)
    })
}

impl Sight {
    pub fn helped(self) -> Option<Matrix> {
        let within = match self {
            Self::Full => return None,
            Self::Grey => Matrix([LIGHT_OF_BT709; 3]),
            Self::WeakInRed | Self::WeakInGreen | Self::WeakInBlue => self.told_apart(),
        };

        let to = Primaries::WORKING.conversion_to(&Primaries::BT709)?;
        let back = Primaries::BT709.conversion_to(&Primaries::WORKING)?;

        Some(back * within * to)
    }

    fn told_apart(self) -> Matrix {
        const ONTO_GREEN_AND_BLUE: Matrix =
            Matrix([[0.0, 0.0, 0.0], [0.7, 1.0, 0.0], [0.7, 0.0, 1.0]]);
        const ONTO_RED_AND_GREEN: Matrix =
            Matrix([[1.0, 0.0, 0.7], [0.0, 1.0, 0.7], [0.0, 0.0, 0.0]]);

        let moved = match self {
            Self::WeakInBlue => ONTO_RED_AND_GREEN,
            _ => ONTO_GREEN_AND_BLUE,
        };
        let lost = Matrix::diagonal([1.0; 3]) - self.as_it_is_seen();

        Matrix::diagonal([1.0; 3]) + moved * lost
    }

    const fn as_it_is_seen(self) -> Matrix {
        match self {
            Self::Full => Matrix::diagonal([1.0; 3]),
            Self::Grey => Matrix([LIGHT_OF_BT709; 3]),

            Self::WeakInRed => Matrix([
                [0.152_286, 1.052_583, -0.204_868],
                [0.114_503, 0.786_281, 0.099_216],
                [-0.003_882, -0.048_116, 1.051_998],
            ]),

            Self::WeakInGreen => Matrix([
                [0.367_322, 0.860_646, -0.227_968],
                [0.280_085, 0.672_501, 0.047_413],
                [-0.011_820, 0.042_940, 0.968_881],
            ]),

            Self::WeakInBlue => Matrix([
                [1.255_528, -0.076_749, -0.178_779],
                [-0.078_411, 0.930_809, 0.147_602],
                [0.004_733, 0.691_367, 0.303_900],
            ]),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Sight, turned_to_dark};
    use crate::{Matrix, Primaries};

    const ALL: [Sight; 3] = [Sight::WeakInRed, Sight::WeakInGreen, Sight::WeakInBlue];

    fn helped(sight: Sight, colour: [f64; 3]) -> [f64; 3] {
        let to = Primaries::BT709.conversion_to(&Primaries::WORKING).unwrap();
        let back = Primaries::WORKING.conversion_to(&Primaries::BT709).unwrap();

        (back * sight.helped().unwrap() * to).applied_to(colour)
    }

    fn seen_apart(sight: Sight, one: [f64; 3], other: [f64; 3]) -> f64 {
        let seen: Matrix = sight.as_it_is_seen();
        let (one, other) = (seen.applied_to(one), seen.applied_to(other));

        one.into_iter()
            .zip(other)
            .map(|(one, other)| (one - other).powi(2))
            .sum::<f64>()
            .sqrt()
    }

    fn is_about(found: [f64; 3], wanted: [f64; 3]) -> bool {
        found
            .into_iter()
            .zip(wanted)
            .all(|(found, wanted)| (found - wanted).abs() < 1e-9)
    }

    #[test]
    fn white_turns_black_black_turns_white_and_a_grey_is_as_far_from_the_other_end() {
        let dim = 0.2_f64.powf(2.2);
        let bright = 0.8_f64.powf(2.2);

        assert!(is_about(turned_to_dark([1.0; 3]), [0.0; 3]));
        assert!(is_about(turned_to_dark([0.0; 3]), [1.0; 3]));
        assert!(is_about(turned_to_dark([dim; 3]), [bright; 3]));
        assert!(is_about(turned_to_dark([bright; 3]), [dim; 3]));
    }

    #[test]
    fn a_colour_keeps_its_hue_as_its_lightness_turns() {
        assert!(is_about(turned_to_dark([1.0, 0.0, 0.0]), [1.0, 0.0, 0.0]));
        assert!(is_about(turned_to_dark([0.0, 0.0, 1.0]), [0.0, 0.0, 1.0]));

        let [red, green, blue] = turned_to_dark([1.0, 0.5, 0.5]);

        assert!(red > green && green == blue, "{red} {green} {blue}");
        assert!(red < 1.0 && green < 0.5);
    }

    #[test]
    fn what_is_brighter_than_white_or_past_the_gamut_never_ends_brighter_than_white() {
        assert!(is_about(turned_to_dark([4.0; 3]), [0.0; 3]));
        assert!(is_about(turned_to_dark([4.0, 0.0, 0.0]), [1.0, 0.0, 0.0]));

        for light in [[4.0, 1.0, 0.0], [-0.1, 0.5, 2.0], [0.0, -1.0, -1.0]] {
            for turned in turned_to_dark(light) {
                assert!((0.0..=1.0).contains(&turned), "{light:?} {turned}");
            }
        }
    }

    #[test]
    fn greys_stay_as_they_are_whatever_helps_the_eyes() {
        for sight in ALL.into_iter().chain([Sight::Grey]) {
            for light in [0.0, 0.2, 1.0] {
                for part in helped(sight, [light; 3]) {
                    assert!((part - light).abs() < 1e-4, "{sight:?} {light} {part}");
                }
            }
        }
    }

    #[test]
    fn a_grey_screen_keeps_the_light_of_every_colour_and_nothing_else() {
        let [red, green, blue] = helped(Sight::Grey, [0.0, 1.0, 0.0]);

        assert!((red - 0.7152).abs() < 1e-6);
        assert!((red - green).abs() < 1e-9 && (green - blue).abs() < 1e-9);
    }

    #[test]
    fn colours_that_look_alike_to_weak_eyes_are_seen_further_apart() {
        let pairs = [
            (Sight::WeakInRed, [0.6, 0.2, 0.1], [0.1, 0.27, 0.1]),
            (Sight::WeakInGreen, [0.6, 0.2, 0.1], [0.25, 0.35, 0.1]),
            (Sight::WeakInBlue, [0.2, 0.4, 0.7], [0.15, 0.6, 0.25]),
        ];

        for (sight, one, other) in pairs {
            let before = seen_apart(sight, one, other);
            let after = seen_apart(sight, helped(sight, one), helped(sight, other));

            assert!(after > 1.5 * before, "{sight:?} {before} {after}");
        }
    }
}
