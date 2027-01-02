use std::fmt;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Easing {
    #[default]
    EaseOut,
    EaseInAndOut,
    Linear,
    Bounce,
    Custom,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(from = "[f64; 4]", into = "[f64; 4]")]
pub struct Bend {
    pub first: (f64, f64),
    pub second: (f64, f64),
}

impl Easing {
    pub fn of(self, gone: f64, own: &Bend) -> f64 {
        const PAST: f64 = 1.2;

        let gone = gone.clamp(0.0, 1.0);
        let left = 1.0 - gone;

        match self {
            Self::EaseOut => 1.0 - left.powi(3),
            Self::EaseInAndOut if gone < 0.5 => 4.0 * gone.powi(3),
            Self::EaseInAndOut => 1.0 - 4.0 * left.powi(3),
            Self::Linear => gone,
            Self::Bounce => 1.0 - (PAST + 1.0) * left.powi(3) + PAST * left.powi(2),
            Self::Custom => own.of(gone),
        }
    }
}

impl Default for Bend {
    fn default() -> Self {
        Self {
            first: (0.25, 0.1),
            second: (0.25, 1.0),
        }
    }
}

impl From<[f64; 4]> for Bend {
    fn from([first_across, first_up, second_across, second_up]: [f64; 4]) -> Self {
        Self {
            first: (first_across, first_up),
            second: (second_across, second_up),
        }
        .within_bounds()
    }
}

impl From<Bend> for [f64; 4] {
    fn from(bend: Bend) -> Self {
        [bend.first.0, bend.first.1, bend.second.0, bend.second.1]
    }
}

impl fmt::Display for Bend {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [first_across, first_up, second_across, second_up] = (*self).into();

        write!(
            f,
            "{first_across:.2}, {first_up:.2}, {second_across:.2}, {second_up:.2}"
        )
    }
}

impl Bend {
    pub const LOWEST: f64 = -0.5;
    pub const HIGHEST: f64 = 1.5;

    #[must_use]
    pub fn within_bounds(self) -> Self {
        let within = |(across, up): (f64, f64), otherwise: (f64, f64)| {
            if across.is_finite() && up.is_finite() {
                (
                    across.clamp(0.0, 1.0),
                    up.clamp(Self::LOWEST, Self::HIGHEST),
                )
            } else {
                otherwise
            }
        };
        let usual = Self::default();

        Self {
            first: within(self.first, usual.first),
            second: within(self.second, usual.second),
        }
    }

    pub fn read(written: &str) -> Option<Self> {
        let bare = written.trim();
        let bare = bare
            .strip_prefix("cubic-bezier")
            .unwrap_or(bare)
            .trim_matches(|sign: char| sign.is_whitespace() || matches!(sign, '(' | ')' | ';'));
        let numbers = bare
            .split(|sign: char| sign == ',' || sign.is_whitespace())
            .filter(|part| !part.is_empty())
            .map(|part| part.parse().ok().filter(|number: &f64| number.is_finite()))
            .collect::<Option<Vec<f64>>>()?;

        <[f64; 4]>::try_from(numbers).ok().map(Self::from)
    }

    pub fn of(&self, gone: f64) -> f64 {
        const TURNS: usize = 30;
        const NEAR: f64 = 1e-6;

        if gone <= 0.0 {
            return 0.0;
        }

        if gone >= 1.0 {
            return 1.0;
        }

        let (mut least, mut most) = (0.0, 1.0);
        let mut at = gone;

        for _ in 0..TURNS {
            let away = along(self.first.0, self.second.0, at) - gone;

            if away.abs() < NEAR {
                break;
            }

            if away > 0.0 {
                most = at;
            } else {
                least = at;
            }

            let next = at - away / steepness(self.first.0, self.second.0, at);

            at = if next > least && next < most {
                next
            } else {
                f64::midpoint(least, most)
            };
        }

        along(self.first.1, self.second.1, at)
    }
}

fn along(first: f64, second: f64, at: f64) -> f64 {
    let left = 1.0 - at;

    3.0 * left * left * at * first + 3.0 * left * at * at * second + at.powi(3)
}

fn steepness(first: f64, second: f64, at: f64) -> f64 {
    let left = 1.0 - at;

    3.0 * left * left * first + 6.0 * left * at * (second - first) + 3.0 * at * at * (1.0 - second)
}

#[cfg(test)]
mod tests {
    use super::{Bend, Easing};

    const ALL: [Easing; 5] = [
        Easing::EaseOut,
        Easing::EaseInAndOut,
        Easing::Linear,
        Easing::Bounce,
        Easing::Custom,
    ];

    #[test]
    fn every_curve_begins_where_it_was_and_ends_where_it_goes() {
        let own = Bend::default();

        for curve in ALL {
            assert!(curve.of(0.0, &own).abs() < 1e-9, "{curve:?}");
            assert!((curve.of(1.0, &own) - 1.0).abs() < 1e-9, "{curve:?}");
        }
    }

    #[test]
    fn only_a_bounce_goes_past_where_it_ends() {
        let own = Bend::default();
        let highest = |curve: Easing| {
            (0..=100)
                .map(|at| curve.of(f64::from(at) / 100.0, &own))
                .fold(0.0, f64::max)
        };

        for curve in ALL {
            assert_eq!(highest(curve) > 1.0 + 1e-9, curve == Easing::Bounce);
        }
    }

    #[test]
    fn a_curve_of_ones_own_is_the_one_style_sheets_know() {
        let ease = Bend::from([0.25, 0.1, 0.25, 1.0]);

        assert!((ease.of(0.5) - 0.8024).abs() < 1e-3);
        assert!((ease.of(0.25) - 0.4085).abs() < 1e-3);
    }

    #[test]
    fn a_steep_curve_of_ones_own_is_followed_to_every_point() {
        for bend in [
            Bend::from([1.0, 0.0, 0.0, 1.0]),
            Bend::from([0.0, 1.0, 1.0, 0.0]),
            Bend::from([0.0, 0.0, 0.0, 1.0]),
            Bend::from([1.0, 0.0, 1.0, 1.0]),
        ] {
            let mut before = 0.0;

            for at in 0..=1000 {
                let now = bend.of(f64::from(at) / 1000.0);

                assert!(
                    (now - before).abs() < 0.25,
                    "{bend} at {at}: {before} {now}"
                );
                assert!(now >= before - 1e-4, "{bend} at {at}: {before} {now}");

                before = now;
            }
        }
    }

    #[test]
    fn a_bend_is_read_as_it_is_written_and_as_style_sheets_write_it() {
        let bend = Bend::from([0.2, -0.1, 0.35, 1.2]);

        assert_eq!(Bend::read(&bend.to_string()), Some(bend));
        assert_eq!(Bend::read("cubic-bezier(0.2, -0.1, .35, 1.2);"), Some(bend));
        assert_eq!(Bend::read("0.2 -0.1 0.35 1.2"), Some(bend));

        for wrong in [
            "",
            "0.2, 0.1",
            "a, b, c, d",
            "1, 2, 3, 4, 5",
            "nan, 0, 0, 1",
        ] {
            assert_eq!(Bend::read(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn a_bend_out_of_bounds_is_brought_back() {
        let bend = Bend::from([-3.0, 9.0, 7.0, f64::NAN]);

        assert_eq!(bend.first, (0.0, Bend::HIGHEST));
        assert_eq!(bend.second, Bend::default().second);
    }
}
