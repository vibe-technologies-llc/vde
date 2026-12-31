use std::{array, iter};

use vde_color::{
    Colours, Matrix, Primaries, RollOff, Signal, Transfer,
    icc::{Curve, Profile, Space},
    is_past_srgb,
};

use crate::{deep::most_light_in, read::Letters};

const STEPS_TO_FULL_LIGHT: usize = 1 << 12;
const WHITE_OF_A_SCREEN: f64 = 1.0;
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
    said: Option<Colours>,
    bent: Option<Bent>,
    glare: Option<Glare>,
    light: Box<[[f32; 256]; 3]>,
    matrix: [[f32; 3]; 3],
    signal: Box<[u8; STEPS_TO_FULL_LIGHT]>,
}

pub(crate) struct Bent {
    pub(crate) primaries: Primaries,
    curves: [Curve; 3],
    is_for_a_reference_display: bool,
}

struct Glare {
    signal: Signal,
    most_light: f64,
    shares: Option<Box<[f32]>>,
    into_srgb: [[f32; 3]; 3],
}

impl Bent {
    fn of(profile: &Profile, is_for_a_reference_display: bool) -> Option<Self> {
        let (primaries, curves) = match &profile.space {
            Space::Grey(curve) => (
                Primaries::BT709,
                [curve.clone(), curve.clone(), curve.clone()],
            ),

            Space::Rgb(rgb) => (profile.primaries().ok()?, rgb.curves.clone()),
        };

        Some(Self {
            primaries,
            curves,
            is_for_a_reference_display,
        })
    }

    pub(crate) fn light(&self, channel: usize, signal: f64) -> f64 {
        if self.is_for_a_reference_display {
            Transfer::REFERENCE.decoded(signal)
        } else {
            self.curves[channel].light(signal)
        }
    }
}

impl Glare {
    const STEPS: usize = 1 << 12;

    fn up_to(signal: Signal, most_light: f64) -> Option<Self> {
        let into_srgb = Primaries::WORKING.conversion_to(&Primaries::BT709)?;
        let shares = RollOff::between(most_light, WHITE_OF_A_SCREEN).map(|rolls| {
            (0..Self::STEPS)
                .map(|step| {
                    let root = step.max(1) as f64 / (Self::STEPS - 1) as f64;
                    let light = root * root * most_light;

                    (rolls.rolled(light) / light) as f32
                })
                .collect()
        });

        Some(Self {
            signal,
            most_light,
            shares,
            into_srgb: narrowed(&into_srgb),
        })
    }

    fn dimmed(&self, light: [f32; 3]) -> [f32; 3] {
        if self.signal == Signal::Hlg {
            self.signal
                .seen_together(light.map(f64::from))
                .map(|light| light as f32)
        } else {
            light
        }
    }

    fn brought_in(&self, working: [f32; 3]) -> [f32; 3] {
        let share = self.shares.as_ref().map_or(1.0, |shares| {
            let brightest = working.into_iter().fold(0.0, f32::max);
            let at = (brightest / self.most_light as f32).sqrt() * (Self::STEPS - 1) as f32;

            let below = (at as usize).min(Self::STEPS - 2);
            let along = (at - below as f32).min(1.0);

            let within = shares[below] + (shares[below + 1] - shares[below]) * along;

            within.min(brightest.max(f32::MIN_POSITIVE).recip())
        });

        applied(&self.into_srgb, working.map(|light| light * share))
    }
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
        let bent = said
            .is_none()
            .then(|| Bent::of(&profile, is_for_a_reference_display))
            .flatten();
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

        correction.map(|correction| Self {
            bent,
            ..correction.said_to_be_in(said)
        })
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

        if let Some(signal) = hdr_signal_of(transfer) {
            return Self::of_a_bright_signal(Colours { primaries, signal });
        }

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

    fn of_a_bright_signal(colours: Colours) -> Option<Self> {
        let described = colours.described();

        let into_light = described.into_light()?;
        let light = array::from_fn(|channel| {
            lit(|signal| colours.signal.light_of_each([signal; 3])[channel])
        });

        Some(Self {
            suits: Suits::Both,
            wider: None,
            said: Some(colours),
            bent: None,
            glare: Some(Glare::up_to(colours.signal, described.most_light())?),
            light: Box::new(light),
            matrix: narrowed(&into_light),
            signal: signals_of_light()?,
        })
    }

    pub(crate) fn heeding_the_light_in(self, raw: &[u8], letters: Letters) -> Self {
        let (Some(said), Some(glare)) = (self.said, &self.glare) else {
            return self;
        };
        let each = letters.count();

        let most_light = most_light_in(&said, raw.len() / each, |at| {
            let pixel = &raw[at * each..][..each];

            let colour = match letters {
                Letters::Grey | Letters::GreyAlpha => [pixel[0]; 3],
                Letters::Rgb | Letters::Rgba => [pixel[0], pixel[1], pixel[2]],
            };
            let is_seen = !letters.have_alpha() || pixel[each - 1] > 0;

            is_seen.then(|| colour.map(|part| f64::from(part) / 255.0))
        });

        Self {
            glare: Glare::up_to(glare.signal, most_light),
            ..self
        }
    }

    fn said_to_be_in(self, colours: Option<Colours>) -> Self {
        let said = colours.filter(Colours::are_plausible);

        Self {
            wider: said.filter(|colours| colours.primaries.reaches_past_srgb()),
            said,
            ..self
        }
    }

    pub(crate) const fn bent(&self) -> Option<&Bent> {
        self.bent.as_ref()
    }

    pub(crate) const fn said(&self) -> Option<Colours> {
        self.said
    }

    pub(crate) const fn wider_colours(&self) -> Option<Colours> {
        self.wider
    }

    fn new(light: [[f32; 256]; 3], matrix: Matrix, suits: Suits) -> Option<Self> {
        let correction = Self {
            suits,
            wider: None,
            said: None,
            bent: None,
            glare: None,
            light: Box::new(light),
            matrix: narrowed(&matrix),
            signal: signals_of_light()?,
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
        let light = [
            self.light[0][usize::from(red)],
            self.light[1][usize::from(green)],
            self.light[2][usize::from(blue)],
        ];

        match &self.glare {
            None => applied(&self.matrix, light),
            Some(glare) => glare.brought_in(applied(&self.matrix, glare.dimmed(light))),
        }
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

const fn hdr_signal_of(transfer: u8) -> Option<Signal> {
    match transfer {
        16 => Some(Signal::Pq),
        18 => Some(Signal::Hlg),
        _ => None,
    }
}

fn narrowed(matrix: &Matrix) -> [[f32; 3]; 3] {
    matrix.0.map(|row| row.map(|part| part as f32))
}

#[inline]
fn applied(matrix: &[[f32; 3]; 3], [red, green, blue]: [f32; 3]) -> [f32; 3] {
    matrix.map(|[a, b, c]| a * red + b * green + c * blue)
}

fn signals_of_light() -> Option<Box<[u8; STEPS_TO_FULL_LIGHT]>> {
    let signals: Box<[u8]> = (0..STEPS_TO_FULL_LIGHT)
        .map(|step| {
            let root = step as f64 / (STEPS_TO_FULL_LIGHT - 1) as f64;

            (Transfer::REFERENCE.encoded(root * root) * 255.0).round() as u8
        })
        .collect();

    signals.try_into().ok()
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

    pub(crate) fn a_curve_with_a_knee(signal: f64) -> f64 {
        if signal < 0.51 {
            signal * 0.1
        } else {
            0.051 + (signal - 0.51) * (0.949 / 0.49)
        }
    }

    pub(crate) fn gamma_curve(gamma: f64) -> Vec<u8> {
        let gamma = ((gamma * 256.0).round() as u16).to_be_bytes();

        [&b"curv\0\0\0\0\0\0\0\x01"[..], &gamma].concat()
    }

    pub(crate) fn table_curve(light: impl Fn(f64) -> f64) -> Vec<u8> {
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
        p3_profile_with_the_curve(srgb_curve())
    }

    pub(crate) fn p3_profile_with_the_curve(curve: Vec<u8>) -> Vec<u8> {
        let white = [
            &b"XYZ \0\0\0\0"[..],
            &[0.950_5, 1.0, 1.089_1].map(fixed).concat(),
        ]
        .concat();
        let [red, green, blue] = DISPLAY_P3_UNDER_D50
            .map(|colorant| [&b"XYZ \0\0\0\0"[..], &colorant.map(fixed).concat()].concat());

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
        assert!(Correction::of_code_points(9, 17).is_none());
        assert!(Correction::of_code_points(3, 16).is_none());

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
