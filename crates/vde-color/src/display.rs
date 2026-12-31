use std::{array, sync::Arc};

use crate::{
    calibration::Calibration,
    described::{Described, Nits, Signal},
    matrix::Matrix,
    primaries::{Chromaticity, Primaries, UNTINTED_KELVIN},
    sight::Filter,
    transfer::{Encoding, GAMMA_OF_A_REFERENCE_DISPLAY, Transfer},
};

#[derive(Clone, Debug, PartialEq)]
pub struct Display {
    pub primaries: Primaries,
    pub transfer: Transfer,
    pub most_nits: f64,
    pub least_nits: f64,
    pub panel: Primaries,
    pub white: Option<Chromaticity>,
}

impl Display {
    pub const SRGB: Self = Self {
        primaries: Primaries::BT709,
        transfer: Transfer::REFERENCE,
        most_nits: Self::NITS_WITHOUT_HDR,
        least_nits: Self::DARKEST_WITHOUT_HDR,
        panel: Primaries::BT709,
        white: None,
    };
    const NITS_WITHOUT_HDR: f64 = 80.0;
    const DARKEST_WITHOUT_HDR: f64 = 0.2;

    pub const fn hdr(panel: Primaries, white_nits: f64, least_nits: f64, most_nits: f64) -> Self {
        Self {
            primaries: Primaries::BT2020,
            transfer: Transfer::Pq { white_nits },
            most_nits,
            least_nits,
            panel,
            white: None,
        }
    }

    pub const fn srgb(primaries: Primaries) -> Self {
        Self {
            primaries,
            panel: primaries,
            ..Self::SRGB
        }
    }

    pub const fn linear(primaries: Primaries) -> Self {
        Self::linear_up_to(primaries, f64::INFINITY)
    }

    pub const fn linear_up_to(primaries: Primaries, most_light: f64) -> Self {
        Self {
            primaries,
            transfer: Transfer::Linear,
            most_nits: Self::NITS_WITHOUT_HDR * most_light,
            least_nits: Self::DARKEST_WITHOUT_HDR,
            panel: primaries,
            white: None,
        }
    }

    pub const fn pq(primaries: Primaries, white_nits: f64, most_nits: f64) -> Self {
        Self {
            primaries,
            transfer: Transfer::Pq { white_nits },
            most_nits,
            least_nits: 0.0,
            panel: primaries,
            white: None,
        }
    }

    pub fn told([red, green, blue, white]: [Chromaticity; 4], gamma: Option<f64>) -> Option<Self> {
        let primaries = Primaries {
            red,
            green,
            blue,
            white,
        };

        let transfer = gamma
            .filter(|gamma| !is_that_of_a_reference_display(*gamma))
            .map_or(Transfer::REFERENCE, Transfer::Gamma);

        primaries
            .are_plausible()
            .then(|| Self::sdr(primaries, transfer))
    }

    pub(crate) fn sdr(primaries: Primaries, transfer: Transfer) -> Self {
        if transfer == Transfer::REFERENCE && primaries.are_near(&Primaries::BT709) {
            return Self::SRGB;
        }

        Self {
            primaries,
            transfer,
            most_nits: Self::NITS_WITHOUT_HDR,
            least_nits: Self::DARKEST_WITHOUT_HDR,
            panel: primaries,
            white: None,
        }
    }

    pub fn whitened(self, kelvin: u32) -> Self {
        Self {
            white: Some(Chromaticity::daylight(f64::from(kelvin))),
            ..self
        }
    }

    pub fn calibrated(&self, calibration: &Calibration) -> Self {
        let transfer = match self.transfer {
            Transfer::Pq { .. } | Transfer::Linear => self.transfer.clone(),

            Transfer::Srgb | Transfer::Gamma(_) | Transfer::Table(_) => Transfer::Table(Arc::new(
                Encoding::onto(&self.transfer, self.described().signal, calibration),
            )),
        };

        Self {
            transfer,
            ..self.clone()
        }
    }

    pub fn correction(&self) -> Option<Matrix> {
        let Some(white) = self.white else {
            return Primaries::WORKING.conversion_to(&self.primaries);
        };

        let shown = Primaries::WORKING.conversion_adapted_to(&self.primaries, white)?;
        let brightest = shown
            .applied_to([1.0; 3])
            .into_iter()
            .fold(f64::MIN_POSITIVE, f64::max);

        Some(Matrix::diagonal([brightest.recip(); 3]) * shown)
    }

    pub fn correction_filtered(&self, filter: Filter) -> Option<Matrix> {
        let correction = match filter.sight.helped() {
            Some(helped) => self.correction()? * helped,
            None => self.correction()?,
        };
        let Some(kelvin) = filter.warmth.filter(|kelvin| *kelvin < UNTINTED_KELVIN) else {
            return Some(correction);
        };

        let warmed = correction * Primaries::WORKING.warming(kelvin)?;
        let brightest = warmed
            .applied_to([1.0; 3])
            .into_iter()
            .zip(correction.applied_to([1.0; 3]))
            .map(|(warmed, unwarmed)| warmed / unwarmed)
            .fold(f64::MIN_POSITIVE, f64::max);

        Some(Matrix::diagonal([brightest.recip(); 3]) * warmed)
    }

    pub fn warm_table(&self, kelvin: f64, length: usize) -> Option<Vec<[u16; 3]>> {
        const FULL: f64 = u16::MAX as f64;

        let [warmed, unwarmed] = [Filter::warmed(kelvin), Filter::default()].map(|filter| {
            self.correction_filtered(filter)
                .map(|correction| correction.applied_to([1.0; 3]))
        });

        let (warmed, unwarmed) = (warmed?, unwarmed?);

        let gains: [f64; 3] =
            array::from_fn(|channel| (warmed[channel] / unwarmed[channel]).clamp(0.0, 1.0));
        let last = length.saturating_sub(1).max(1) as f64;

        Some(
            (0..length)
                .map(|step| {
                    let signal = step as f64 / last;

                    array::from_fn(|channel| {
                        let light = self.transfer.decoded_in(channel, signal) * gains[channel];

                        (self.transfer.encoded_in(channel, light) * FULL).round() as u16
                    })
                })
                .collect(),
        )
    }

    pub fn table(
        &self,
        warmth: Option<f64>,
        calibration: Option<&Calibration>,
        length: usize,
    ) -> Option<Vec<[u16; 3]>> {
        let warmed = match warmth {
            Some(kelvin) => Some(self.warm_table(kelvin, length)?),
            None => None,
        };
        let Some(calibration) = calibration else {
            return warmed;
        };
        let mut table = warmed.unwrap_or_else(|| untouched(length));

        calibration.laid_over(&mut table);
        Some(table)
    }

    pub const fn is_hdr(&self) -> bool {
        matches!(self.transfer, Transfer::Pq { .. })
    }

    pub fn room(&self) -> f64 {
        match self.transfer {
            Transfer::Pq { white_nits } => (self.most_nits / white_nits).max(1.0),
            Transfer::Linear => (self.most_nits / Self::NITS_WITHOUT_HDR).max(1.0),
            Transfer::Srgb | Transfer::Gamma(_) | Transfer::Table(_) => 1.0,
        }
    }

    pub fn described(&self) -> Described {
        let signal = match self.transfer {
            Transfer::Srgb => Signal::Srgb,
            Transfer::Gamma(gamma) => Signal::Gamma(gamma),
            Transfer::Pq { .. } => Signal::Pq,
            Transfer::Linear => Signal::Linear,
            Transfer::Table(ref encoding) => encoding.said(),
        };
        let usual = signal.usual_nits();

        Described {
            primaries: self.primaries,
            signal,
            nits: match self.transfer {
                Transfer::Pq { white_nits } => Nits {
                    white: white_nits,
                    least: self.least_nits,
                    ..usual
                },

                Transfer::Srgb | Transfer::Gamma(_) | Transfer::Linear | Transfer::Table(_) => {
                    usual
                }
            },
            brightest: self.is_hdr().then_some(self.most_nits),
            target: self.is_hdr().then_some(self.panel),
        }
    }
}

fn untouched(length: usize) -> Vec<[u16; 3]> {
    let last = length.saturating_sub(1).max(1) as f64;

    (0..length)
        .map(|step| [(step as f64 / last * f64::from(u16::MAX)).round() as u16; 3])
        .collect()
}

fn is_that_of_a_reference_display(gamma: f64) -> bool {
    const AS_TOLD: f64 = 0.005;

    (gamma - GAMMA_OF_A_REFERENCE_DISPLAY).abs() < AS_TOLD
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::Display;
    use crate::{
        Calibration, Chromaticity, Described, Encoding, Filter, Matrix, Primaries, Signal, Transfer,
    };

    const WHITE_NITS: f64 = 203.0;
    const LENGTH: usize = 1024;

    fn displays() -> [Display; 3] {
        [
            Display::SRGB,
            Display {
                primaries: Primaries::DISPLAY_P3,
                transfer: Transfer::Gamma(2.4),
                ..Display::SRGB
            },
            Display::hdr(Primaries::DISPLAY_P3, WHITE_NITS, 0.0, 600.0),
        ]
    }

    fn white_on(display: &Display, warmth: Option<f64>) -> [f64; 3] {
        display
            .correction_filtered(Filter {
                warmth,
                ..Filter::default()
            })
            .unwrap()
            .applied_to([1.0; 3])
    }

    #[test]
    fn a_warm_white_keeps_its_red_and_loses_more_blue_than_green_the_warmer_it_is() {
        for display in displays() {
            let [red, green, blue] = white_on(&display, Some(3400.0));
            let [_, warmer_green, warmer_blue] = white_on(&display, Some(2500.0));

            assert!((red - 1.0).abs() < 1e-9, "{display:?} {red}");
            assert!(blue < green && green < 1.0, "{display:?} {green} {blue}");
            assert!(warmer_green < green && warmer_blue < blue);
        }
    }

    #[test]
    fn a_warm_white_has_the_colour_of_a_black_body_of_that_heat_beside_the_usual_white() {
        let [red, green, blue] = white_on(&Display::SRGB, Some(3400.0));

        assert!((red - 1.0).abs() < 1e-9);
        assert!((green - 0.54).abs() < 0.04, "{green}");
        assert!((blue - 0.23).abs() < 0.04, "{blue}");
    }

    #[test]
    fn the_coolest_warmth_changes_nothing() {
        for display in displays() {
            assert_eq!(
                display.correction_filtered(Filter::warmed(6500.0)),
                display.correction()
            );
            assert_eq!(
                display.correction_filtered(Filter::default()),
                display.correction()
            );
        }
    }

    #[test]
    fn a_table_keeps_black_black_and_takes_white_where_the_matrix_takes_it() {
        for display in displays() {
            let table = display.warm_table(3400.0, LENGTH).unwrap();
            let white = match display.transfer {
                Transfer::Pq { .. } => display.transfer.encoded(1.0),
                Transfer::Srgb | Transfer::Gamma(_) | Transfer::Linear | Transfer::Table(_) => 1.0,
            };
            let at = (white * (LENGTH - 1) as f64).round() as usize;
            let gains = white_on(&display, Some(3400.0));

            assert_eq!(table.len(), LENGTH);
            assert_eq!(table[0], [0; 3], "{display:?}");

            for (found, gain) in table[at].into_iter().zip(gains) {
                let light = display
                    .transfer
                    .decoded(f64::from(found) / f64::from(u16::MAX));
                let as_shown = display.transfer.decoded(at as f64 / (LENGTH - 1) as f64);

                assert!(
                    (light / as_shown - gain).abs() < 2e-3,
                    "{display:?} {light} {as_shown} {gain}"
                );
            }

            assert!(table.is_sorted_by(|before, after| {
                before
                    .iter()
                    .zip(after)
                    .all(|(before, after)| before <= after)
            }));
        }
    }

    #[test]
    fn a_screen_that_says_srgb_in_the_steps_of_an_edid_is_one() {
        let rounded = |Chromaticity { x, y }| Chromaticity {
            x: (x * 1024.0_f64).round() / 1024.0,
            y: (y * 1024.0_f64).round() / 1024.0,
        };
        let told = |primaries: Primaries| {
            [
                primaries.red,
                primaries.green,
                primaries.blue,
                primaries.white,
            ]
            .map(rounded)
        };

        assert_eq!(
            Display::told(told(Primaries::BT709), Some(2.2)),
            Some(Display::SRGB)
        );

        let steeper = Display::told(told(Primaries::BT709), Some(2.4)).unwrap();
        let wider = Display::told(told(Primaries::DISPLAY_P3), Some(2.2)).unwrap();

        assert_eq!(
            Display::told(told(Primaries::BT709), None),
            Some(Display::SRGB)
        );
        assert_eq!(steeper.transfer, Transfer::Gamma(2.4));
        assert_eq!(wider.transfer, Transfer::REFERENCE);
        assert_eq!(
            Display::told(told(Primaries::DISPLAY_P3), None),
            Some(wider.clone())
        );
        assert_ne!(wider.primaries, Primaries::BT709);
    }

    #[test]
    fn a_dark_grey_that_says_nothing_is_the_same_light_on_every_screen() {
        let told = |primaries: Primaries| {
            let corners = [
                primaries.red,
                primaries.green,
                primaries.blue,
                primaries.white,
            ];

            Display::told(corners, Some(2.2)).unwrap()
        };
        let by_its_gamma = |signal: f64| signal.powf(2.2);
        let by_pq = |signal: f64| Transfer::Pq { white_nits: 1.0 }.decoded(signal) / WHITE_NITS;

        let screens: [(Display, &dyn Fn(f64) -> f64); 3] = [
            (told(Primaries::BT709), &by_its_gamma),
            (told(Primaries::DISPLAY_P3), &by_its_gamma),
            (displays()[2].clone(), &by_pq),
        ];

        for grey in [5, 20, 128] {
            let signal = f64::from(grey) / 255.0;
            let working = Described::SRGB
                .into_light()
                .unwrap()
                .applied_to(Described::SRGB.signal.decoded([signal; 3]));

            for (screen, shows) in &screens {
                for light in screen.correction().unwrap().applied_to(working) {
                    let shown = shows(screen.transfer.encoded(light));

                    assert!(
                        (shown / signal.powf(2.2) - 1.0).abs() < 1e-6,
                        "{grey} on {screen:?}: {shown}"
                    );
                }
            }
        }
    }

    fn chromaticity_on(display: &Display, [red, green, blue]: [f64; 3]) -> Chromaticity {
        let [x, y, z] = to_xyz_of(display.primaries).applied_to([red, green, blue]);

        Chromaticity {
            x: x / (x + y + z),
            y: y / (x + y + z),
        }
    }

    fn to_xyz_of(primaries: Primaries) -> Matrix {
        let full = [primaries.red, primaries.green, primaries.blue].map(|corner| {
            [
                corner.x / corner.y,
                1.0,
                (1.0 - corner.x - corner.y) / corner.y,
            ]
        });
        let columns = Matrix([0, 1, 2].map(|row| [full[0][row], full[1][row], full[2][row]]));
        let white = [
            primaries.white.x / primaries.white.y,
            1.0,
            (1.0 - primaries.white.x - primaries.white.y) / primaries.white.y,
        ];

        let light = columns.inverse().unwrap().applied_to(white);

        columns * Matrix::diagonal(light)
    }

    fn panel() -> Display {
        Display::srgb(Primaries {
            red: Chromaticity { x: 0.664, y: 0.329 },
            green: Chromaticity { x: 0.279, y: 0.672 },
            blue: Chromaticity { x: 0.152, y: 0.044 },
            white: Chromaticity { x: 0.33, y: 0.345 },
        })
    }

    #[test]
    fn a_chosen_white_is_what_white_is_shown_as_and_no_channel_passes_one() {
        for display in [panel(), Display::SRGB, displays()[2].clone()] {
            for kelvin in [5000, 9300] {
                let whitened = display.clone().whitened(kelvin);
                let white = white_on(&whitened, None);

                let shown = chromaticity_on(&whitened, white);
                let wanted = Chromaticity::daylight(f64::from(kelvin));
                let brightest = white.into_iter().fold(0.0, f64::max);

                assert!(
                    (shown.x - wanted.x).abs() < 1e-9 && (shown.y - wanted.y).abs() < 1e-9,
                    "{kelvin} on {display:?}: {shown:?}"
                );
                assert!((brightest - 1.0).abs() < 1e-9, "{kelvin}: {white:?}");
                assert!(white.into_iter().all(|channel| channel > 0.0));
            }
        }
    }

    #[test]
    fn warm_colours_go_on_from_the_chosen_white_by_table_and_by_matrix_alike() {
        for kelvin in [5000, 9300] {
            let display = panel().whitened(kelvin);
            let chosen = white_on(&display, None);
            let warmed = white_on(&display, Some(3400.0));
            let table = display.warm_table(3400.0, LENGTH).unwrap();

            for channel in 0..3 {
                let at = (display.transfer.encoded(chosen[channel]) * (LENGTH - 1) as f64).round();
                let found = f64::from(table[at as usize][channel]) / f64::from(u16::MAX);
                let light = display.transfer.decoded(found);

                assert!(warmed[channel] <= chosen[channel] + 1e-9, "{kelvin}");
                assert!(
                    (light - warmed[channel]).abs() < 3e-3,
                    "{kelvin} {channel}: {light} {warmed:?}"
                );
            }

            assert!(warmed[2] < chosen[2] * 0.6);
        }
    }

    fn curved() -> Display {
        let transfer = Transfer::Table(Arc::new(Encoding::of(
            |channel, signal| signal.powf([1.8, 2.2, 2.6][channel]),
            Signal::Srgb,
        )));

        Display {
            transfer,
            ..panel()
        }
    }

    #[test]
    fn a_warm_table_of_a_screen_with_a_table_of_its_own_dims_each_channel_in_its_own_light() {
        let display = curved();
        let gains = white_on(&display, Some(3400.0));
        let table = display.warm_table(3400.0, LENGTH).unwrap();

        for (channel, gamma) in [1.8, 2.2, 2.6].into_iter().enumerate() {
            let found = f64::from(table[LENGTH - 1][channel]) / f64::from(u16::MAX);

            assert!(
                (found.powf(gamma) - gains[channel]).abs() < 3e-3,
                "{channel}: {found}"
            );
        }
    }

    fn calibration() -> Calibration {
        let numbers: Vec<u8> = [[1.0, 0.0, 1.0], [1.0, 0.0, 0.9], [2.0, 0.0, 0.8]]
            .into_iter()
            .flatten()
            .flat_map(|number: f64| ((number * 65_536.0).round() as i32).to_be_bytes())
            .collect();

        Calibration::parsed(&[&b"vcgt\0\0\0\0\0\0\0\x01"[..], &numbers].concat()).unwrap()
    }

    #[test]
    fn a_calibration_is_laid_on_what_the_warm_table_says_and_on_nothing_when_not_warm() {
        let calibration = calibration();
        let display = Display::SRGB;
        let step = |value: u16| f64::from(value) / f64::from(u16::MAX);

        let warm = display.warm_table(3400.0, LENGTH).unwrap();
        let both = display
            .table(Some(3400.0), Some(&calibration), LENGTH)
            .unwrap();
        let calibrated = display.table(None, Some(&calibration), LENGTH).unwrap();

        assert_eq!(display.table(None, None, LENGTH), None);
        assert_eq!(
            display.table(Some(3400.0), None, LENGTH),
            Some(warm.clone())
        );

        for at in [0, 1, 300, 700, LENGTH - 1] {
            let signal = at as f64 / (LENGTH - 1) as f64;

            for channel in 0..3 {
                let over_warm = calibration.applied(channel, step(warm[at][channel]));
                let over_nothing = calibration.applied(channel, signal);

                assert!((step(both[at][channel]) - over_warm).abs() < 1e-4);
                assert!((step(calibrated[at][channel]) - over_nothing).abs() < 1e-4);
            }
        }

        assert!((step(calibrated[LENGTH - 1][2]) - 0.8).abs() < 1e-4);
        assert!(both[LENGTH - 1][2] < calibrated[LENGTH - 1][2]);
    }

    #[test]
    fn a_calibration_in_the_last_pass_follows_the_encoding() {
        let calibration = calibration();

        for display in [Display::SRGB, curved()] {
            let calibrated = display.calibrated(&calibration);

            assert!(matches!(calibrated.transfer, Transfer::Table(_)));
            assert_eq!(calibrated.primaries, display.primaries);
            assert_eq!(calibrated.described(), display.described());

            for channel in 0..3 {
                for light in [0.0, 0.002, 0.2, 0.6, 1.0] {
                    let encoded = display.transfer.encoded_in(channel, light);
                    let wanted = calibration.applied(channel, encoded);
                    let found = calibrated.transfer.encoded_in(channel, light);

                    assert!((found - wanted).abs() < 1e-3, "{channel} {light}: {found}");
                }
            }
        }

        let hdr = displays()[2].clone();

        assert_eq!(hdr.calibrated(&calibration), hdr);
    }

    #[test]
    fn each_way_to_write_a_film_has_its_room_and_corners() {
        let p3 = Display::srgb(Primaries::DISPLAY_P3);
        let linear = Display::linear(Primaries::BT2020);
        let pq = Display::pq(Primaries::BT2020, 203.0, 1000.0);

        assert_eq!(p3.primaries, Primaries::DISPLAY_P3);
        assert_eq!(p3.room(), 1.0);
        assert!(!p3.is_hdr());

        assert_eq!(linear.transfer, Transfer::Linear);
        assert_eq!(linear.room(), f64::INFINITY);
        assert!(!linear.is_hdr());

        assert!(pq.is_hdr());
        assert!((pq.room() - 1000.0 / 203.0).abs() < 1e-9);
    }
}
