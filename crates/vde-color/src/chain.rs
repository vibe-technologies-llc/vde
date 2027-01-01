use std::{error, fmt};

use crate::{
    described::{Described, RollOff, Signal},
    display::Display,
    matrix::Matrix,
    transfer::{Transfer, pq_decoded, pq_encoded},
};

const MOST_OF_A_PQ_CURVE: f64 = 125.0;
const NITS_ON_A_WHOLE_PQ_CURVE: f64 = 10_000.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FixedCurve {
    SrgbToLight,
    LightToSrgb,
    Gamma22ToLight,
    LightToGamma22,
    PqToLight,
    LightToPq,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ability {
    Curve(Vec<FixedCurve>),
    Table { points: usize },
    Matrix,
    Multiplier,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub ability: Ability,
    pub may_be_passed: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Setting {
    Passed,
    Curve(FixedCurve),
    Table(Vec<[u32; 3]>),
    Matrix(Matrix),
    Multiplier(f64),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub settings: Vec<Setting>,
    pub off_by: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NoPlan {
    BrighterThanTheScreen,
    WrittenInLight,
    SeenTogether,
    NoCorrection,
    NoWayIntoLight,
    NoMatrix,
    NoWayOutOfLight,
    CannotBePassed { link: usize },
    LeavesTheCurve { light: f64 },
    TooFar { off_by: f64 },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Conversion {
    signal: Signal,
    into_the_screens: Matrix,
    transfer: Transfer,
}

struct WayIn {
    link: usize,
    setting: Setting,
    brightest: f64,
}

struct WayOut {
    links: Vec<(usize, Setting)>,
    brightest: f64,
}

impl FixedCurve {
    pub fn applied_to(self, value: f64) -> f64 {
        match self {
            Self::SrgbToLight => Transfer::Srgb.decoded(value),
            Self::LightToSrgb => Transfer::Srgb.encoded(value),
            Self::Gamma22ToLight => Transfer::REFERENCE.decoded(value),
            Self::LightToGamma22 => Transfer::REFERENCE.encoded(value),
            Self::PqToLight => pq_decoded(value) * MOST_OF_A_PQ_CURVE,
            Self::LightToPq => pq_encoded(value / MOST_OF_A_PQ_CURVE),
        }
    }

    const fn inverse(self) -> Self {
        match self {
            Self::SrgbToLight => Self::LightToSrgb,
            Self::LightToSrgb => Self::SrgbToLight,
            Self::Gamma22ToLight => Self::LightToGamma22,
            Self::LightToGamma22 => Self::Gamma22ToLight,
            Self::PqToLight => Self::LightToPq,
            Self::LightToPq => Self::PqToLight,
        }
    }

    const fn most(self) -> f64 {
        match self {
            Self::LightToPq => MOST_OF_A_PQ_CURVE,

            Self::SrgbToLight
            | Self::LightToSrgb
            | Self::Gamma22ToLight
            | Self::LightToGamma22
            | Self::PqToLight => 1.0,
        }
    }

    fn into_the_light_of(signal: Signal) -> Option<Self> {
        match signal {
            Signal::Srgb => Some(Self::SrgbToLight),
            Signal::REFERENCE => Some(Self::Gamma22ToLight),
            Signal::Pq => Some(Self::PqToLight),
            _ => None,
        }
    }

    fn out_of_light_for(transfer: &Transfer) -> Option<Self> {
        match transfer {
            Transfer::Srgb => Some(Self::LightToSrgb),
            Transfer::Pq { .. } => Some(Self::LightToPq),
            transfer if *transfer == Transfer::REFERENCE => Some(Self::LightToGamma22),
            _ => None,
        }
    }
}

impl Ability {
    fn has(&self, curve: FixedCurve) -> bool {
        matches!(self, Self::Curve(curves) if curves.contains(&curve))
    }
}

impl Setting {
    fn applied_to(&self, value: [f64; 3]) -> Result<[f64; 3], NoPlan> {
        match self {
            Self::Passed => Ok(value),
            Self::Curve(curve) => Ok(held(value, curve.most())?.map(|one| curve.applied_to(one))),
            Self::Matrix(matrix) => Ok(matrix.applied_to(value)),
            Self::Multiplier(by) => Ok(value.map(|one| one * by)),

            Self::Table(points) => {
                let [red, green, blue] = held(value, 1.0)?;

                Ok([
                    between(points, 0, red),
                    between(points, 1, green),
                    between(points, 2, blue),
                ])
            }
        }
    }
}

impl Conversion {
    pub fn between(described: &Described, display: &Display) -> Result<Self, NoPlan> {
        let room = display.room();

        if described.has_to_be_measured_for(room)
            || RollOff::between(described.most_light(), room).is_some()
        {
            return Err(NoPlan::BrighterThanTheScreen);
        }

        if described.signal == Signal::Linear || display.transfer == Transfer::Linear {
            return Err(NoPlan::WrittenInLight);
        }

        if described.signal == Signal::Hlg {
            return Err(NoPlan::SeenTogether);
        }

        let (into_light, correction) = described
            .into_light()
            .zip(display.correction())
            .ok_or(NoPlan::NoCorrection)?;

        Ok(Self {
            signal: described.signal,
            into_the_screens: correction * into_light,
            transfer: display.transfer.clone(),
        })
    }

    pub fn shown(&self, signal: [f64; 3]) -> [f64; 3] {
        let [red, green, blue] = self
            .into_the_screens
            .applied_to(self.signal.decoded(signal));

        [
            self.encoded(0, red),
            self.encoded(1, green),
            self.encoded(2, blue),
        ]
    }

    pub fn planned_on(&self, chain: &[Link], within: f64) -> Result<Plan, NoPlan> {
        let way_in = self.way_in(chain).ok_or(NoPlan::NoWayIntoLight)?;
        let matrix = chain
            .iter()
            .enumerate()
            .skip(way_in.link + 1)
            .find(|(_, link)| link.ability == Ability::Matrix)
            .map(|(place, _)| place)
            .ok_or(NoPlan::NoMatrix)?;

        let mut refused = NoPlan::NoWayOutOfLight;

        for way_out in self.ways_out(chain, matrix + 1) {
            match self.along(chain, &way_in, matrix, &way_out, within) {
                Ok(plan) => return Ok(plan),
                Err(why) => refused = why,
            }
        }

        Err(refused)
    }

    fn encoded(&self, channel: usize, light: f64) -> f64 {
        self.transfer.encoded_in(channel, light).clamp(0.0, 1.0)
    }

    const fn light_on_a_whole_curve(&self) -> f64 {
        match self.transfer {
            Transfer::Pq { white_nits } => NITS_ON_A_WHOLE_PQ_CURVE / white_nits,
            _ => 1.0,
        }
    }

    fn way_in(&self, chain: &[Link]) -> Option<WayIn> {
        let wanted = FixedCurve::into_the_light_of(self.signal);
        let by_a_curve = wanted.and_then(|curve| {
            Some(WayIn {
                link: chain.iter().position(|link| link.ability.has(curve))?,
                setting: Setting::Curve(curve),
                brightest: curve.applied_to(1.0),
            })
        });

        by_a_curve.or_else(|| {
            let (link, points) =
                chain
                    .iter()
                    .enumerate()
                    .find_map(|(place, link)| match link.ability {
                        Ability::Table { points } => Some((place, points)),
                        _ => None,
                    })?;

            Some(WayIn {
                link,
                setting: table(points, |channel, at| {
                    self.signal.light_of_each([at; 3])[channel]
                }),
                brightest: 1.0,
            })
        })
    }

    fn ways_out(&self, chain: &[Link], from: usize) -> Vec<WayOut> {
        let after = |from: usize| chain.iter().enumerate().skip(from);
        let curve_at = |curve: FixedCurve| {
            after(from)
                .find(|(_, link)| link.ability.has(curve))
                .map(|(place, _)| place)
        };
        let table_at = |from: usize| {
            after(from).find_map(|(place, link)| match link.ability {
                Ability::Table { points } => Some((place, points)),
                _ => None,
            })
        };
        let exactly = FixedCurve::out_of_light_for(&self.transfer);
        let whole = self.light_on_a_whole_curve();

        let by_the_curve = exactly.and_then(|curve| {
            Some(WayOut {
                links: vec![(curve_at(curve)?, Setting::Curve(curve))],
                brightest: curve.most(),
            })
        });
        let by_a_curve_put_right = [
            FixedCurve::LightToGamma22,
            FixedCurve::LightToSrgb,
            FixedCurve::LightToPq,
        ]
        .into_iter()
        .filter_map(|curve| {
            let place = curve_at(curve)?;

            let (put_right, points) = table_at(place + 1)?;
            let setting = table(points, |channel, at| {
                let light = curve.inverse().applied_to(at) / curve.most();

                self.encoded(channel, light * whole)
            });

            Some(WayOut {
                links: vec![(place, Setting::Curve(curve)), (put_right, setting)],
                brightest: curve.most(),
            })
        });
        let by_a_table = table_at(from).map(|(place, points)| WayOut {
            links: vec![(
                place,
                table(points, |channel, at| self.encoded(channel, at * whole)),
            )],
            brightest: 1.0,
        });

        by_the_curve
            .into_iter()
            .chain(by_a_curve_put_right)
            .chain(by_a_table)
            .collect()
    }

    fn along(
        &self,
        chain: &[Link],
        way_in: &WayIn,
        matrix: usize,
        way_out: &WayOut,
        within: f64,
    ) -> Result<Plan, NoPlan> {
        let scale = way_out.brightest / self.light_on_a_whole_curve() / way_in.brightest;
        let multiplier = (scale > 1.0)
            .then(|| {
                (way_in.link + 1..matrix)
                    .find(|place| chain[*place].ability == Ability::Multiplier)
                    .map(|place| (place, Setting::Multiplier(rounded(scale))))
            })
            .flatten();

        let left = if multiplier.is_some() { 1.0 } else { scale };
        let set = Matrix(
            (Matrix::diagonal([left; 3]) * self.into_the_screens)
                .0
                .map(|row| row.map(rounded)),
        );

        let mut settings = vec![Setting::Passed; chain.len()];

        settings[way_in.link] = way_in.setting.clone();
        settings[matrix] = Setting::Matrix(set);

        for (place, setting) in way_out.links.iter().cloned().chain(multiplier) {
            settings[place] = setting;
        }

        if let Some(link) = settings
            .iter()
            .zip(chain)
            .position(|(setting, link)| *setting == Setting::Passed && !link.may_be_passed)
        {
            return Err(NoPlan::CannotBePassed { link });
        }

        let off_by = self.furthest_from(&settings)?;

        if off_by > within {
            return Err(NoPlan::TooFar { off_by });
        }

        Ok(Plan { settings, off_by })
    }

    fn furthest_from(&self, settings: &[Setting]) -> Result<f64, NoPlan> {
        let mut furthest = 0.0_f64;

        for signal in looked_at() {
            let told = self.shown(signal);
            let held = shown_by(settings, signal)?;

            for (told, held) in told.into_iter().zip(held) {
                furthest = furthest.max((told - held).abs());
            }
        }

        Ok(furthest)
    }
}

impl Plan {
    pub fn shown(&self, signal: [f64; 3]) -> Result<[f64; 3], NoPlan> {
        shown_by(&self.settings, signal)
    }
}

impl fmt::Display for NoPlan {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BrighterThanTheScreen => {
                f.write_str("the picture is brighter than the screen and has to be rolled off")
            }

            Self::WrittenInLight => f.write_str("light itself goes past the ends of every curve"),

            Self::SeenTogether => {
                f.write_str("the light of each channel depends on that of the others")
            }

            Self::NoCorrection => f.write_str("the colours have no way into those of the screen"),
            Self::NoWayIntoLight => f.write_str("the plane cannot turn the picture into light"),
            Self::NoMatrix => f.write_str("the plane has no matrix for light"),
            Self::NoWayOutOfLight => f.write_str("the plane cannot write light for the screen"),

            Self::CannotBePassed { link } => {
                write!(f, "step {link} of the plane cannot be passed by")
            }

            Self::LeavesTheCurve { light } => {
                write!(
                    f,
                    "light of {light} is beyond what a step of the plane takes"
                )
            }

            Self::TooFar { off_by } => {
                write!(f, "the plane would be off by {off_by} of the whole signal")
            }
        }
    }
}

impl error::Error for NoPlan {}

pub const fn half_a_step_of(bits: u32) -> f64 {
    0.5 / ((1_u64 << bits) - 1) as f64
}

fn shown_by(settings: &[Setting], signal: [f64; 3]) -> Result<[f64; 3], NoPlan> {
    let shown = settings
        .iter()
        .try_fold(signal, |value, setting| setting.applied_to(value))?;

    Ok(shown.map(|one| one.clamp(0.0, 1.0)))
}

fn looked_at() -> impl Iterator<Item = [f64; 3]> {
    const LEVELS: [u8; 16] = [
        0, 1, 2, 3, 5, 8, 13, 20, 32, 50, 80, 115, 150, 190, 225, 255,
    ];
    const STEPS: u32 = 1024;

    let levels = || LEVELS.into_iter().map(|level| f64::from(level) / 255.0);
    let mixed = levels().flat_map(move |red| {
        levels().flat_map(move |green| levels().map(move |blue| [red, green, blue]))
    });
    let ramps = (1..8_u8).flat_map(|lit| {
        (0..STEPS).map(move |step| {
            let signal = f64::from(step) / f64::from(STEPS - 1);

            [1, 2, 4].map(|channel| if lit & channel == 0 { 0.0 } else { signal })
        })
    });

    mixed.chain(ramps)
}

fn held(value: [f64; 3], most: f64) -> Result<[f64; 3], NoPlan> {
    const OF_ROUNDING: f64 = 1e-6;

    let beyond = value
        .into_iter()
        .map(|one| one / most)
        .find(|share| !(-OF_ROUNDING..=1.0 + OF_ROUNDING).contains(share));

    match beyond {
        Some(light) => Err(NoPlan::LeavesTheCurve { light }),
        None => Ok(value.map(|one| one.clamp(0.0, most))),
    }
}

fn rounded(value: f64) -> f64 {
    const STEPS_OF_ONE: f64 = (1_u64 << 32) as f64;

    (value * STEPS_OF_ONE).round() / STEPS_OF_ONE
}

fn table(points: usize, curve: impl Fn(usize, f64) -> f64) -> Setting {
    let last = points.saturating_sub(1).max(1) as f64;

    Setting::Table(
        (0..points)
            .map(|point| {
                [0, 1, 2].map(|channel| {
                    let value = curve(channel, point as f64 / last).clamp(0.0, 1.0);

                    (value * f64::from(u32::MAX)).round() as u32
                })
            })
            .collect(),
    )
}

fn between(points: &[[u32; 3]], channel: usize, at: f64) -> f64 {
    let Some(last) = points.len().checked_sub(1) else {
        return at;
    };
    let at = at * last as f64;

    let below = (at.floor() as usize).min(last);
    let [low, high] = [below, (below + 1).min(last)]
        .map(|point| f64::from(points[point][channel]) / f64::from(u32::MAX));

    low + (high - low) * (at - below as f64)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::{Ability, Conversion, FixedCurve, Link, NoPlan, Plan, Setting, half_a_step_of};
    use crate::{
        Calibration, Described, Display, Encoding, Nits, Parametric, Primaries, Signal, Transfer,
    };

    const INTO_LIGHT_ON_AMD: [FixedCurve; 3] = [
        FixedCurve::SrgbToLight,
        FixedCurve::PqToLight,
        FixedCurve::Gamma22ToLight,
    ];
    const OUT_OF_LIGHT_ON_AMD: [FixedCurve; 3] = [
        FixedCurve::LightToSrgb,
        FixedCurve::LightToPq,
        FixedCurve::LightToGamma22,
    ];

    fn linked(abilities: impl IntoIterator<Item = Ability>) -> Vec<Link> {
        abilities
            .into_iter()
            .map(|ability| Link {
                ability,
                may_be_passed: true,
            })
            .collect()
    }

    fn vkms() -> Vec<Link> {
        let both = || Ability::Curve(vec![FixedCurve::SrgbToLight, FixedCurve::LightToSrgb]);

        linked([
            Ability::Other,
            both(),
            Ability::Matrix,
            Ability::Matrix,
            both(),
        ])
    }

    fn amd() -> Vec<Link> {
        linked([
            Ability::Other,
            Ability::Curve(INTO_LIGHT_ON_AMD.to_vec()),
            Ability::Multiplier,
            Ability::Matrix,
            Ability::Curve(OUT_OF_LIGHT_ON_AMD.to_vec()),
            Ability::Table { points: 4096 },
            Ability::Other,
            Ability::Curve(INTO_LIGHT_ON_AMD.to_vec()),
            Ability::Table { points: 4096 },
        ])
    }

    fn amd_without_a_cube() -> Vec<Link> {
        linked([
            Ability::Other,
            Ability::Curve(INTO_LIGHT_ON_AMD.to_vec()),
            Ability::Multiplier,
            Ability::Matrix,
            Ability::Curve(INTO_LIGHT_ON_AMD.to_vec()),
            Ability::Table { points: 4096 },
        ])
    }

    fn intel() -> Vec<Link> {
        linked([
            Ability::Other,
            Ability::Table { points: 128 },
            Ability::Matrix,
            Ability::Table { points: 32 },
        ])
    }

    fn two_pieces() -> Described {
        Described {
            signal: Signal::Srgb,
            ..Described::SRGB
        }
    }

    fn film(brightest: f64) -> Described {
        Described {
            primaries: Primaries::BT2020,
            signal: Signal::Pq,
            nits: Signal::Pq.usual_nits(),
            brightest: Some(brightest),
            target: None,
        }
    }

    fn wide(transfer: Transfer) -> Display {
        Display {
            transfer,
            ..Display::srgb(Primaries::DISPLAY_P3)
        }
    }

    fn hdr() -> Display {
        Display::hdr(Primaries::DISPLAY_P3, 203.0, 0.0, 600.0)
    }

    fn calibration_up_to(most: [f64; 3]) -> Calibration {
        const FORMULAS: u32 = 1;

        let fixed = |value: f64| ((value * 65_536.0) as i32).to_be_bytes();
        let formulas = most
            .into_iter()
            .flat_map(|most| [1.0, 0.0, most])
            .flat_map(fixed);

        let tag: Vec<u8> = b"vcgt\0\0\0\0"
            .iter()
            .copied()
            .chain(FORMULAS.to_be_bytes())
            .chain(formulas)
            .collect();

        Calibration::parsed(&tag).unwrap()
    }

    fn planned(
        described: &Described,
        display: &Display,
        chain: &[Link],
        bits: u32,
    ) -> Result<Plan, NoPlan> {
        Conversion::between(described, display)?.planned_on(chain, half_a_step_of(bits))
    }

    fn furthest_over_all_levels(described: &Described, display: &Display, plan: &Plan) -> f64 {
        const APART: usize = 7;

        let conversion = Conversion::between(described, display).unwrap();
        let levels = || {
            (0..=255_u8)
                .step_by(APART)
                .map(|one| f64::from(one) / 255.0)
        };

        levels()
            .flat_map(|red| {
                levels().flat_map(move |green| levels().map(move |blue| [red, green, blue]))
            })
            .map(|signal| {
                conversion
                    .shown(signal)
                    .into_iter()
                    .zip(plan.shown(signal).unwrap())
                    .map(|(told, held)| (told - held).abs())
                    .fold(0.0, f64::max)
            })
            .fold(0.0, f64::max)
    }

    #[test]
    fn a_picture_in_two_pieces_is_held_by_the_curves_of_vkms_on_a_screen_with_other_corners() {
        let plan = planned(&two_pieces(), &wide(Transfer::Srgb), &vkms(), 10).unwrap();

        assert!(matches!(
            plan.settings[..],
            [
                Setting::Passed,
                Setting::Curve(FixedCurve::SrgbToLight),
                Setting::Matrix(_),
                Setting::Passed,
                Setting::Curve(FixedCurve::LightToSrgb),
            ]
        ));
        assert!(plan.off_by < 1e-6, "{}", plan.off_by);
    }

    #[test]
    fn a_card_with_curves_in_two_pieces_alone_holds_no_picture_for_a_reference_display() {
        assert_eq!(
            planned(&Described::SRGB, &wide(Transfer::REFERENCE), &vkms(), 8),
            Err(NoPlan::NoWayIntoLight)
        );
        assert_eq!(
            planned(&two_pieces(), &wide(Transfer::REFERENCE), &vkms(), 8),
            Err(NoPlan::NoWayOutOfLight)
        );
    }

    #[test]
    fn a_usual_picture_is_held_by_the_curves_of_amd_on_a_wide_screen_and_on_an_hdr_one() {
        let on_a_wide_one =
            planned(&Described::SRGB, &wide(Transfer::REFERENCE), &amd(), 10).unwrap();
        let on_an_hdr_one = planned(&Described::SRGB, &hdr(), &amd(), 10).unwrap();

        assert!(matches!(
            on_a_wide_one.settings[..],
            [
                Setting::Passed,
                Setting::Curve(FixedCurve::Gamma22ToLight),
                Setting::Passed,
                Setting::Matrix(_),
                Setting::Curve(FixedCurve::LightToGamma22),
                Setting::Passed,
                Setting::Passed,
                Setting::Passed,
                Setting::Passed,
            ]
        ));
        assert_eq!(
            on_an_hdr_one.settings[4],
            Setting::Curve(FixedCurve::LightToPq)
        );
        assert!(matches!(
            on_an_hdr_one.settings[2],
            Setting::Multiplier(by) if (by - 203.0 / 80.0).abs() < 1e-6
        ));
        assert!(on_a_wide_one.off_by < 1e-6 && on_an_hdr_one.off_by < 1e-6);
    }

    #[test]
    fn a_film_for_another_white_is_held_on_an_hdr_screen_and_a_brighter_one_is_rolled_off() {
        let dimmer = Display::hdr(Primaries::DISPLAY_P3, 150.0, 0.0, 600.0);
        let brighter = Display::hdr(Primaries::DISPLAY_P3, 400.0, 0.0, 600.0);

        let plan = planned(&film(600.0), &dimmer, &amd(), 10).unwrap();

        assert!(plan.off_by < half_a_step_of(10));
        assert_eq!(
            planned(&film(4000.0), &dimmer, &amd(), 10),
            Err(NoPlan::BrighterThanTheScreen)
        );
        assert_eq!(
            planned(
                &Described {
                    brightest: None,
                    ..film(600.0)
                },
                &dimmer,
                &amd(),
                10
            ),
            Err(NoPlan::BrighterThanTheScreen)
        );
        assert!(matches!(
            planned(&film(200.0), &brighter, &amd(), 10),
            Err(NoPlan::LeavesTheCurve { .. })
        ));
    }

    #[test]
    fn a_screen_with_a_curve_of_its_own_is_held_by_a_curve_and_the_table_after_it() {
        let measured = Transfer::Table(Arc::new(Encoding::of(
            |channel, signal| signal.powf([2.1, 2.2, 2.4][channel]),
            Signal::REFERENCE,
        )));
        let calibrated = wide(Transfer::REFERENCE).calibrated(&calibration_up_to([1.0, 0.95, 0.9]));

        for display in [wide(Transfer::Gamma(2.4)), wide(measured), calibrated] {
            let plan = planned(&Described::SRGB, &display, &amd(), 8).unwrap();

            assert!(
                matches!(
                    plan.settings[4..6],
                    [Setting::Curve(_), Setting::Table(ref points)] if points.len() == 4096
                ),
                "{display:?}"
            );
            assert!(matches!(
                planned(&Described::SRGB, &display, &vkms(), 8),
                Err(NoPlan::NoWayIntoLight)
            ));
        }
    }

    #[test]
    fn a_table_over_light_alone_is_too_coarse_near_black() {
        let wide = wide(Transfer::REFERENCE);

        let on_amd = planned(&Described::SRGB, &wide, &amd_without_a_cube(), 8);
        let on_intel = planned(&Described::SRGB, &wide, &intel(), 8);

        assert!(
            matches!(on_amd, Err(NoPlan::TooFar { off_by }) if off_by > 1.0 / 255.0),
            "{on_amd:?}"
        );
        assert!(
            matches!(on_intel, Err(NoPlan::TooFar { off_by }) if off_by > 10.0 / 255.0),
            "{on_intel:?}"
        );
    }

    #[test]
    fn a_picture_with_colours_past_the_corners_of_the_screen_is_not_left_to_the_card() {
        let wide = Described {
            primaries: Primaries::DISPLAY_P3,
            ..Described::SRGB
        };

        assert!(matches!(
            planned(&wide, &Display::SRGB, &amd(), 8),
            Err(NoPlan::LeavesTheCurve { light }) if !(0.0..=1.0).contains(&light)
        ));
    }

    #[test]
    fn a_step_that_cannot_be_passed_by_stands_in_the_way_unless_it_is_used() {
        let mut in_the_way = amd();
        let mut used = amd();

        in_the_way[6].may_be_passed = false;
        used[1].may_be_passed = false;

        assert_eq!(
            planned(&Described::SRGB, &wide(Transfer::REFERENCE), &in_the_way, 8),
            Err(NoPlan::CannotBePassed { link: 6 })
        );
        assert!(planned(&Described::SRGB, &wide(Transfer::REFERENCE), &used, 8).is_ok());
    }

    #[test]
    fn what_no_curve_of_a_card_means_is_not_planned() {
        let hlg = Described {
            signal: Signal::Hlg,
            nits: Nits {
                most: 203.0,
                ..Signal::Hlg.usual_nits()
            },
            ..film(203.0)
        };
        let light = Described {
            signal: Signal::Linear,
            brightest: Some(80.0),
            ..Described::SRGB
        };
        let straight = Parametric {
            gamma: 1.0,
            scale: 1.0,
            offset: 0.0,
            slope: 0.0,
            from: 0.0,
            above: 0.0,
            below: 0.0,
        };
        let of_its_own = Described {
            signal: Signal::Parametric([straight; 3]),
            ..Described::SRGB
        };

        assert_eq!(planned(&hlg, &hdr(), &amd(), 8), Err(NoPlan::SeenTogether));
        assert_eq!(
            planned(&light, &hdr(), &amd(), 8),
            Err(NoPlan::WrittenInLight)
        );
        assert_eq!(
            planned(&of_its_own, &hdr(), &amd(), 8),
            Err(NoPlan::NoMatrix)
        );
        assert_eq!(
            planned(&Described::SRGB, &hdr(), &[], 8),
            Err(NoPlan::NoWayIntoLight)
        );
    }

    #[test]
    fn what_a_plan_says_it_is_off_by_holds_for_colours_it_was_not_made_with() {
        const HARDLY_MORE: f64 = 1e-4;

        let measured = wide(Transfer::Gamma(2.4));

        for (described, display) in [
            (Described::SRGB, &measured),
            (Described::SRGB, &hdr()),
            (two_pieces(), &measured),
        ] {
            let plan = planned(&described, display, &amd(), 8).unwrap();
            let furthest = furthest_over_all_levels(&described, display, &plan);

            assert!(furthest <= plan.off_by + HARDLY_MORE, "{furthest} {plan:?}");
        }
    }
}
