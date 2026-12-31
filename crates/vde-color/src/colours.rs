use crate::{
    described::{Described, Parametric, Signal, TABLE_POINTS},
    primaries::Primaries,
};

const PAST_SRGB: f64 = 0.01;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Colours {
    pub primaries: Primaries,
    pub signal: Signal,
}

impl Colours {
    pub fn are_plausible(&self) -> bool {
        self.have_plausible_corners() && is_a_curve_of_a_picture(self.signal)
    }

    pub fn are_plausible_in_ten_bits(&self) -> bool {
        self.have_plausible_corners()
            && (self.signal.is_hdr() || is_a_curve_of_a_picture(self.signal))
    }

    fn have_plausible_corners(&self) -> bool {
        self.primaries.are_plausible()
            && self.primaries.conversion_to(&Primaries::WORKING).is_some()
    }

    pub fn described(&self) -> Described {
        Described {
            primaries: self.primaries,
            signal: self.signal,
            nits: self.signal.usual_nits(),
            brightest: None,
            target: None,
        }
    }
}

impl Primaries {
    pub fn reaches_past_srgb(&self) -> bool {
        self.conversion_to(&Self::BT709)
            .is_some_and(|matrix| matrix.0.iter().flatten().any(|share| *share < -PAST_SRGB))
    }
}

pub fn is_past_srgb(light: [f64; 3]) -> bool {
    light
        .into_iter()
        .any(|light| !(-PAST_SRGB..=1.0 + PAST_SRGB).contains(&light))
}

fn is_a_curve_of_a_picture(signal: Signal) -> bool {
    const STEEPEST: f64 = 10.0;

    match signal {
        Signal::Srgb | Signal::Linear => true,
        Signal::Gamma(gamma) => (1.0..=STEEPEST).contains(&gamma),
        Signal::Parametric(curves) => curves.iter().all(is_a_parametric_curve),
        Signal::Table(tables) => tables.iter().all(rises),
        Signal::Pq | Signal::Hlg => false,
    }
}

fn is_a_parametric_curve(curve: &Parametric) -> bool {
    const FARTHEST: f32 = 64.0;

    let Parametric {
        gamma,
        scale,
        offset,
        slope,
        from,
        above,
        below,
    } = *curve;

    let are_within = [gamma, scale, offset, slope, from, above, below]
        .into_iter()
        .all(|number| number.abs() <= FARTHEST);

    are_within && gamma > 0.0
}

fn rises(table: &[u16; TABLE_POINTS]) -> bool {
    const NOT_SEEN: u16 = 7;

    let mut highest = 0_u16;

    table.iter().all(|&point| {
        let holds = point >= highest.saturating_sub(NOT_SEEN);

        highest = highest.max(point);
        holds
    }) && highest > table[0]
}

#[cfg(test)]
mod tests {
    use super::{Colours, is_past_srgb};
    use crate::{
        described::{Parametric, Signal, TABLE_POINTS},
        primaries::{Chromaticity, Primaries},
    };

    fn of(signal: Signal) -> Colours {
        Colours {
            primaries: Primaries::DISPLAY_P3,
            signal,
        }
    }

    #[test]
    fn the_wider_corners_reach_past_srgb_and_its_own_do_not() {
        for wider in [
            Primaries::DISPLAY_P3,
            Primaries::DCI_P3,
            Primaries::ADOBE_RGB,
            Primaries::BT2020,
        ] {
            assert!(wider.reaches_past_srgb(), "{wider:?}");
        }

        assert!(!Primaries::BT709.reaches_past_srgb());

        assert!(is_past_srgb([1.1, 0.0, 0.0]));
        assert!(is_past_srgb([0.5, -0.02, 0.5]));
        assert!(is_past_srgb([f64::NAN, 0.0, 0.0]));
        assert!(!is_past_srgb([1.005, -0.005, 1.0]));
    }

    #[test]
    fn only_colours_a_picture_can_have_are_plausible() {
        let fine = Parametric {
            gamma: 2.4,
            scale: 0.95,
            offset: 0.05,
            slope: 0.08,
            from: 0.04,
            above: 0.0,
            below: 0.0,
        };
        let rising: [u16; TABLE_POINTS] = std::array::from_fn(|at| at as u16 * 1000);
        let mut falling = rising;

        falling[20] = 0;

        for plausible in [
            Signal::Srgb,
            Signal::Linear,
            Signal::Gamma(2.2),
            Signal::Parametric([fine; 3]),
            Signal::Table([rising; 3]),
        ] {
            assert!(of(plausible).are_plausible(), "{plausible:?}");
        }

        for hostile in [
            Signal::Pq,
            Signal::Hlg,
            Signal::Gamma(0.0),
            Signal::Gamma(f64::NAN),
            Signal::Gamma(1e9),
            Signal::Parametric(
                [Parametric {
                    offset: f32::INFINITY,
                    ..fine
                }; 3],
            ),
            Signal::Parametric(
                [Parametric {
                    gamma: -1.0,
                    ..fine
                }; 3],
            ),
            Signal::Table([falling; 3]),
            Signal::Table([[0; TABLE_POINTS]; 3]),
        ] {
            assert!(!of(hostile).are_plausible(), "{hostile:?}");
            assert_eq!(of(hostile).are_plausible_in_ten_bits(), hostile.is_hdr());
        }

        let nowhere = Colours {
            primaries: Primaries {
                red: Chromaticity {
                    x: f64::NAN,
                    y: 1.0,
                },
                ..Primaries::DISPLAY_P3
            },
            signal: Signal::Srgb,
        };

        assert!(!nowhere.are_plausible());
        assert!(!nowhere.are_plausible_in_ten_bits());
    }
}
