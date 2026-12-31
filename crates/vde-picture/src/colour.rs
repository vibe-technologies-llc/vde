use std::{array, iter};

use vde_color::{
    Colours, Matrix, Primaries, Signal, Transfer,
    icc::{Curve, Profile, Space},
    is_past_srgb,
};

const STEPS_TO_FULL_LIGHT: usize = 1 << 12;
const SRGB_UNDER_D50: Matrix = Matrix([
    [0.436_066, 0.385_147, 0.143_066],
    [0.222_488, 0.716_873, 0.060_608],
    [0.013_916, 0.097_076, 0.714_096],
]);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Suits {
    Grey,
    Colour,
    Both,
}

pub(crate) struct Correction {
    suits: Suits,
    wider: Option<Colours>,
    light: Box<[[f32; 256]; 3]>,
    matrix: [[f32; 3]; 3],
    signal: Box<[u8; STEPS_TO_FULL_LIGHT]>,
}

impl Correction {
    pub(crate) fn of_a_profile(profile: &[u8]) -> Option<Self> {
        let profile = Profile::from_bytes(profile).ok()?;
        let is_for_a_reference_display = profile.space.is_in_the_two_pieces_of_srgb();

        let said = profile.described().ok().map(|described| Colours {
            primaries: described.primaries,
            signal: if is_for_a_reference_display {
                Signal::REFERENCE
            } else {
                described.signal
            },
        });
        let lit_by = |curve: Curve| {
            lit(|signal| {
                if is_for_a_reference_display {
                    Transfer::REFERENCE.decoded(signal)
                } else {
                    curve.light(signal)
                }
            })
        };

        let correction = match profile.space {
            Space::Grey(curve) => {
                let light = lit_by(curve);

                Self::new([light; 3], Matrix::diagonal([1.0; 3]), Suits::Grey)
            }

            Space::Rgb(rgb) => {
                let [red, green, blue] = rgb.colorants;

                let to_connection = Matrix([0, 1, 2].map(|row| [red[row], green[row], blue[row]]));

                Self::new(
                    rgb.curves.map(lit_by),
                    SRGB_UNDER_D50.inverse()? * to_connection,
                    Suits::Colour,
                )
            }
        };

        correction.map(|correction| correction.said_to_be_in(said))
    }

    pub(crate) fn of_code_points(primaries: u8, transfer: u8) -> Option<Self> {
        const DCI_P3: u8 = 11;

        let primaries = match primaries {
            1 => Primaries::BT709,
            5 => Primaries::PAL,
            6 | 7 => Primaries::NTSC,
            9 => Primaries::BT2020,
            DCI_P3 => Primaries::DCI_P3,
            12 => Primaries::DISPLAY_P3,
            _ => return None,
        };
        let curve = match transfer {
            1 | 4 | 6 | 13 | 14 | 15 => Transfer::REFERENCE,
            5 => Transfer::Gamma(2.8),
            8 => Transfer::Gamma(1.0),
            _ => return None,
        };

        Self::of_primaries(curve, primaries)
    }

    pub(crate) fn of_gamma_and_primaries(
        encoding_gamma: Option<f64>,
        primaries: Option<Primaries>,
    ) -> Option<Self> {
        const USUAL: f64 = 1.0 / 2.2;
        const NEARLY: f64 = 0.01;

        let curve = match encoding_gamma {
            Some(gamma) if (gamma - USUAL).abs() > NEARLY && gamma > 0.0 => {
                Transfer::Gamma(1.0 / gamma)
            }

            _ => Transfer::REFERENCE,
        };
        let primaries = primaries
            .filter(Primaries::are_plausible)
            .unwrap_or(Primaries::BT709);

        Self::of_primaries(curve, primaries)
    }

    fn of_colours(colours: &Colours) -> Option<Self> {
        let matrix = colours.primaries.conversion_to(&Primaries::BT709)?;
        let light =
            array::from_fn(|channel| lit(|signal| colours.signal.decoded([signal; 3])[channel]));

        Self::new(light, matrix, Suits::Both)
    }

    fn of_primaries(curve: Transfer, primaries: Primaries) -> Option<Self> {
        let matrix = primaries.conversion_to(&Primaries::BT709)?;
        let light = lit(|signal| curve.decoded(signal));
        let said = signal_of(&curve).map(|signal| Colours { primaries, signal });

        Self::new([light; 3], matrix, Suits::Both).map(|correction| correction.said_to_be_in(said))
    }

    fn said_to_be_in(self, colours: Option<Colours>) -> Self {
        let wider = colours
            .filter(|colours| colours.are_plausible() && colours.primaries.reaches_past_srgb());

        Self { wider, ..self }
    }

    pub(crate) const fn wider_colours(&self) -> Option<Colours> {
        self.wider
    }

    fn new(light: [[f32; 256]; 3], matrix: Matrix, suits: Suits) -> Option<Self> {
        let signal: Box<[u8]> = (0..STEPS_TO_FULL_LIGHT)
            .map(|step| {
                let root = step as f64 / (STEPS_TO_FULL_LIGHT - 1) as f64;

                (Transfer::REFERENCE.encoded(root * root) * 255.0).round() as u8
            })
            .collect();
        let correction = Self {
            suits,
            wider: None,
            light: Box::new(light),
            matrix: matrix.0.map(|row| row.map(|part| part as f32)),
            signal: signal.try_into().ok()?,
        };

        (!correction.changes_nothing()).then_some(correction)
    }

    pub(crate) fn suits(&self, grey_samples: bool) -> bool {
        match self.suits {
            Suits::Grey => grey_samples,
            Suits::Colour => !grey_samples,
            Suits::Both => true,
        }
    }

    fn changes_nothing(&self) -> bool {
        const SAMPLED: [u8; 9] = [0, 8, 32, 64, 96, 128, 176, 224, 255];
        const LEFT_BY_ROUNDED_CORNERS: f32 = 4.5e-4;

        let plain = lit(|signal| Transfer::REFERENCE.decoded(signal));

        let greys = (0..=u8::MAX).map(|grey| [grey; 3]);
        let colours = SAMPLED.into_iter().flat_map(|red| {
            SAMPLED
                .into_iter()
                .flat_map(move |green| SAMPLED.map(|blue| [red, green, blue]))
        });
        let colours = colours.filter(|_| self.suits(false));

        greys.chain(colours).all(|colour| {
            let seen = iter::zip(self.corrected(colour), self.in_srgb_light(colour));

            iter::zip(seen, colour).all(|((new, light), old)| {
                new.abs_diff(old) <= 1
                    || (light - plain[usize::from(old)]).abs() <= LEFT_BY_ROUNDED_CORNERS
            })
        })
    }

    #[inline]
    fn in_srgb_light(&self, [red, green, blue]: [u8; 3]) -> [f32; 3] {
        let [red, green, blue] = [
            self.light[0][usize::from(red)],
            self.light[1][usize::from(green)],
            self.light[2][usize::from(blue)],
        ];

        self.matrix.map(|[a, b, c]| a * red + b * green + c * blue)
    }

    #[inline]
    pub(crate) fn is_past_srgb(&self, colour: [u8; 3]) -> bool {
        is_past_srgb(self.in_srgb_light(colour).map(f64::from))
    }

    #[inline]
    pub(crate) fn corrected(&self, [red, green, blue]: [u8; 3]) -> [u8; 3] {
        const LAST: f32 = (STEPS_TO_FULL_LIGHT - 1) as f32;

        self.in_srgb_light([red, green, blue]).map(|light| {
            let step = (light.max(0.0).sqrt() * LAST + 0.5).min(LAST) as usize;

            self.signal[step % STEPS_TO_FULL_LIGHT]
        })
    }
}

pub fn shown_in_srgb(colours: Option<Colours>) -> impl Fn([u8; 3]) -> [u8; 3] {
    let correction = colours.as_ref().and_then(Correction::of_colours);

    move |colour| {
        correction
            .as_ref()
            .map_or(colour, |correction| correction.corrected(colour))
    }
}

fn signal_of(curve: &Transfer) -> Option<Signal> {
    match curve {
        Transfer::Srgb => Some(Signal::Srgb),
        Transfer::Linear => Some(Signal::Linear),
        Transfer::Gamma(gamma) if *gamma == 1.0 => Some(Signal::Linear),
        Transfer::Gamma(gamma) => Some(Signal::Gamma(*gamma)),
        Transfer::Pq { .. } | Transfer::Table(_) => None,
    }
}

fn lit(light: impl Fn(f64) -> f64) -> [f32; 256] {
    array::from_fn(|signal| light(signal as f64 / 255.0) as f32)
}

#[cfg(test)]
pub(crate) mod tests {
    use vde_color::{Primaries, Signal, Transfer};

    use super::Correction;

    pub(crate) const DISPLAY_P3_UNDER_D50: [[f64; 3]; 3] = [
        [0.515_12, 0.241_2, -0.001_05],
        [0.291_98, 0.692_25, 0.041_89],
        [0.157_1, 0.066_57, 0.784_07],
    ];
    pub(crate) const SRGB_COLORANTS: [[f64; 3]; 3] = [
        [0.436_07, 0.222_49, 0.013_92],
        [0.385_15, 0.716_87, 0.097_10],
        [0.143_07, 0.060_61, 0.714_10],
    ];

    fn fixed(value: f64) -> [u8; 4] {
        ((value * 65536.0).round() as i32).to_be_bytes()
    }

    pub(crate) fn srgb_curve() -> Vec<u8> {
        let numbers = [2.4, 1.0 / 1.055, 0.055 / 1.055, 1.0 / 12.92, 0.040_45];

        [&b"para\0\0\0\0\0\x03\0\0"[..], &numbers.map(fixed).concat()].concat()
    }

    pub(crate) fn gamma_curve(gamma: f64) -> Vec<u8> {
        let gamma = ((gamma * 256.0).round() as u16).to_be_bytes();

        [&b"curv\0\0\0\0\0\0\0\x01"[..], &gamma].concat()
    }

    fn table_curve(light: impl Fn(f64) -> f64) -> Vec<u8> {
        let values: Vec<u8> = (0..1024)
            .flat_map(|step| {
                let value = (light(f64::from(step) / 1023.0) * 65535.0).round() as u16;

                value.to_be_bytes()
            })
            .collect();

        [&b"curv\0\0\0\0\0\0\x04\0"[..], &values].concat()
    }

    fn profile_of(space: &[u8; 4], tags: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
        let mut header = vec![0; 128];

        header[16..20].copy_from_slice(space);
        header[20..24].copy_from_slice(b"XYZ ");
        header[36..40].copy_from_slice(b"acsp");

        let mut table = (tags.len() as u32).to_be_bytes().to_vec();
        let mut data = Vec::new();
        let data_at = 128 + 4 + tags.len() * 12;

        for (name, value) in tags {
            table.extend(*name);
            table.extend(((data_at + data.len()) as u32).to_be_bytes());
            table.extend((value.len() as u32).to_be_bytes());
            data.extend(value);
        }

        [header, table, data].concat()
    }

    pub(crate) fn matrix_profile(colorants: [[f64; 3]; 3], curve: Vec<u8>) -> Vec<u8> {
        let colorant =
            |values: [f64; 3]| [&b"XYZ \0\0\0\0"[..], &values.map(fixed).concat()].concat();
        let [red, green, blue] = colorants;

        profile_of(
            b"RGB ",
            &[
                (b"rXYZ", colorant(red)),
                (b"gXYZ", colorant(green)),
                (b"bXYZ", colorant(blue)),
                (b"rTRC", curve.clone()),
                (b"gTRC", curve.clone()),
                (b"bTRC", curve),
            ],
        )
    }

    pub(crate) fn p3_profile_that_says_what_it_is() -> Vec<u8> {
        let white = [
            &b"XYZ \0\0\0\0"[..],
            &[0.950_5, 1.0, 1.089_1].map(fixed).concat(),
        ]
        .concat();
        let [red, green, blue] = DISPLAY_P3_UNDER_D50
            .map(|colorant| [&b"XYZ \0\0\0\0"[..], &colorant.map(fixed).concat()].concat());
        let curve = srgb_curve();

        let mut profile = profile_of(
            b"RGB ",
            &[
                (b"wtpt", white),
                (b"rXYZ", red),
                (b"gXYZ", green),
                (b"bXYZ", blue),
                (b"rTRC", curve.clone()),
                (b"gTRC", curve.clone()),
                (b"bTRC", curve),
            ],
        );

        profile[8] = 4;
        profile[12..16].copy_from_slice(b"mntr");
        profile
    }

    pub(crate) fn grey_profile(curve: Vec<u8>) -> Vec<u8> {
        profile_of(b"GRAY", &[(b"kTRC", curve)])
    }

    #[test]
    fn a_picture_for_a_reference_display_costs_nothing_however_it_says_so() {
        for profile in [
            matrix_profile(SRGB_COLORANTS, gamma_curve(2.2)),
            grey_profile(gamma_curve(2.2)),
        ] {
            assert!(Correction::of_a_profile(&profile).is_none());
        }

        assert!(Correction::of_code_points(1, 13).is_none());
        assert!(Correction::of_gamma_and_primaries(Some(0.454_55), None).is_none());
        assert!(
            Correction::of_gamma_and_primaries(Some(0.454_55), Some(Primaries::BT709)).is_none()
        );
    }

    #[test]
    fn a_profile_that_holds_the_two_pieces_is_for_a_reference_display_too() {
        let sampled = table_curve(|signal| Transfer::Srgb.decoded(signal));

        for curve in [srgb_curve(), sampled] {
            let plain = matrix_profile(SRGB_COLORANTS, curve.clone());

            assert!(Correction::of_a_profile(&plain).is_none());
            assert!(Correction::of_a_profile(&grey_profile(curve)).is_none());
        }

        let said = Correction::of_a_profile(&p3_profile_that_says_what_it_is()).unwrap();
        let by_points = Correction::of_code_points(12, 13).unwrap();

        for correction in [&said, &by_points] {
            assert_eq!(
                correction.wider_colours().unwrap().signal,
                Signal::REFERENCE
            );
        }

        for colour in [[5; 3], [20; 3], [128; 3], [200, 100, 50], [40, 60, 30]] {
            assert_eq!(said.corrected(colour), by_points.corrected(colour));
        }
    }

    #[test]
    fn colours_are_kept_beside_only_where_the_corners_reach_past_srgb() {
        let said = Correction::of_a_profile(&p3_profile_that_says_what_it_is()).unwrap();
        let by_points = Correction::of_code_points(12, 13).unwrap();
        let narrow = Correction::of_code_points(6, 13).unwrap();
        let curved = Correction::of_gamma_and_primaries(Some(1.0 / 1.8), None).unwrap();

        for correction in [&said, &by_points] {
            let colours = correction.wider_colours().unwrap();

            assert!(colours.are_plausible() && colours.primaries.reaches_past_srgb());
        }

        assert!(said.is_past_srgb([0, 0, 255]) && said.is_past_srgb([0, 255, 0]));
        assert!(!said.is_past_srgb([50, 100, 200]) && !said.is_past_srgb([255; 3]));
        assert!(narrow.wider_colours().is_none());
        assert!(curved.wider_colours().is_none());
    }

    #[test]
    fn no_colour_of_srgb_written_in_wider_corners_is_past_it() {
        let p3 = Correction::of_code_points(12, 13).unwrap();
        let into_p3 = Primaries::BT709
            .conversion_to(&Primaries::DISPLAY_P3)
            .unwrap();
        let levels = (0..=255_u8).step_by(15);

        for red in levels.clone() {
            for green in levels.clone() {
                for blue in levels.clone() {
                    let light = [red, green, blue]
                        .map(|level| Transfer::REFERENCE.decoded(f64::from(level) / 255.0));
                    let [red, green, blue] = into_p3.applied_to(light).map(|light| {
                        (Transfer::REFERENCE.encoded(light.clamp(0.0, 1.0)) * 255.0).round() as u8
                    });

                    assert!(!p3.is_past_srgb([red, green, blue]), "{red} {green} {blue}");
                }
            }
        }
    }

    #[test]
    fn the_colours_of_a_wider_screen_are_brought_into_srgb() {
        let profile = matrix_profile(DISPLAY_P3_UNDER_D50, srgb_curve());

        let p3 = Correction::of_a_profile(&profile).unwrap();

        assert!(p3.suits(false) && !p3.suits(true));
        assert_eq!(p3.corrected([255, 255, 255]), [255, 255, 255]);
        assert_eq!(p3.corrected([0, 0, 0]), [0, 0, 0]);
        assert_eq!(p3.corrected([128, 128, 128]), [128, 128, 128]);
        assert_eq!(p3.corrected([200, 100, 50]), [215, 93, 30]);
        assert_eq!(p3.corrected([255, 0, 0]), [255, 0, 0]);

        let by_code_points = Correction::of_code_points(12, 13).unwrap();

        assert_eq!(by_code_points.corrected([200, 100, 50]), [215, 93, 30]);
    }

    #[test]
    fn a_grey_profile_and_a_gamma_of_their_own_are_heeded() {
        let grey = Correction::of_a_profile(&grey_profile(gamma_curve(1.0))).unwrap();
        let linear = Correction::of_gamma_and_primaries(Some(1.0), None).unwrap();

        assert!(grey.suits(true) && !grey.suits(false));
        assert!(linear.suits(true) && linear.suits(false));
        assert_eq!(grey.corrected([128; 3]), [186; 3]);
        assert_eq!(linear.corrected([128, 0, 255]), [186, 0, 255]);
    }

    #[test]
    fn a_profile_of_another_kind_cut_off_or_spoilt_is_left_aside_without_a_fault() {
        let whole = matrix_profile(DISPLAY_P3_UNDER_D50, srgb_curve());
        let mut printed = whole.clone();

        printed[16..20].copy_from_slice(b"CMYK");

        assert!(Correction::of_a_profile(&printed).is_none());
        assert!(Correction::of_a_profile(&profile_of(b"RGB ", &[])).is_none());
        assert!(Correction::of_code_points(9, 16).is_none());

        for length in 0..whole.len() {
            assert!(Correction::of_a_profile(&whole[..length]).is_none());
        }

        for place in 0..whole.len() {
            for spoilt in [0x00, 0x7f, 0x80, 0xff] {
                let mut profile = whole.clone();

                profile[place] = spoilt;

                if let Some(correction) = Correction::of_a_profile(&profile) {
                    correction.corrected([13, 130, 255]);
                }
            }
        }

        let table = matrix_profile(DISPLAY_P3_UNDER_D50, table_curve(|signal| signal));

        for place in 128..220 {
            let mut profile = table.clone();

            profile[place..place + 4].copy_from_slice(&[0xff; 4]);
            Correction::of_a_profile(&profile);
        }
    }
}
