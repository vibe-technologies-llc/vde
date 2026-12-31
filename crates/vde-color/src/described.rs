use crate::{
    matrix::Matrix,
    primaries::Primaries,
    transfer::{GAMMA_OF_A_REFERENCE_DISPLAY, Transfer, pq_decoded, pq_encoded},
};

pub(crate) const PQ_PEAK_NITS: f64 = 10_000.0;
pub(crate) const NITS_OF_A_WHITE: f64 = 203.0;
pub const TABLE_POINTS: usize = 33;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Parametric {
    pub gamma: f32,
    pub scale: f32,
    pub offset: f32,
    pub slope: f32,
    pub from: f32,
    pub above: f32,
    pub below: f32,
}

impl Parametric {
    pub fn decoded(self, signal: f64) -> f64 {
        let signal = signal.clamp(0.0, 1.0);
        let light = if signal >= f64::from(self.from) {
            let base = (f64::from(self.scale) * signal + f64::from(self.offset)).max(0.0);

            if base > 0.0 {
                base.powf(f64::from(self.gamma)) + f64::from(self.above)
            } else {
                f64::from(self.above)
            }
        } else {
            f64::from(self.slope) * signal + f64::from(self.below)
        };

        light.clamp(0.0, 1.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Signal {
    Srgb,
    Gamma(f64),
    Linear,
    Pq,
    Hlg,
    Parametric([Parametric; 3]),
    Table([[u16; TABLE_POINTS]; 3]),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Nits {
    pub least: f64,
    pub most: f64,
    pub white: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Described {
    pub primaries: Primaries,
    pub signal: Signal,
    pub nits: Nits,
    pub brightest: Option<f64>,
    pub target: Option<Primaries>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RollOff {
    pub from: f64,
    pub to: f64,
}

impl Signal {
    pub const REFERENCE: Self = Self::Gamma(GAMMA_OF_A_REFERENCE_DISPLAY);

    pub const fn usual_nits(self) -> Nits {
        let (least, most, white) = match self {
            Self::Srgb | Self::Gamma(_) | Self::Linear | Self::Parametric(_) | Self::Table(_) => {
                (0.2, 80.0, 80.0)
            }

            Self::Pq => (0.005, PQ_PEAK_NITS, NITS_OF_A_WHITE),
            Self::Hlg => (0.005, 1000.0, NITS_OF_A_WHITE),
        };

        Nits { least, most, white }
    }

    pub fn decoded(self, signal: [f64; 3]) -> [f64; 3] {
        self.seen_together(self.light_of_each(signal))
    }

    pub const fn is_hdr(self) -> bool {
        matches!(self, Self::Pq | Self::Hlg)
    }

    pub fn light_of_each(self, [red, green, blue]: [f64; 3]) -> [f64; 3] {
        let each = |decoded: fn(f64) -> f64| [red, green, blue].map(decoded);

        match self {
            Self::Linear => [red, green, blue],
            Self::Srgb => each(|signal| mirrored(signal, |signal| Transfer::Srgb.decoded(signal))),
            Self::Pq => each(pq_decoded),
            Self::Hlg => each(hlg_scene_light),

            Self::Gamma(gamma) => {
                [red, green, blue].map(|signal| mirrored(signal, |signal| signal.powf(gamma)))
            }

            Self::Parametric([r, g, b]) => [r.decoded(red), g.decoded(green), b.decoded(blue)],

            Self::Table([r, g, b]) => [
                table_decoded(&r, red),
                table_decoded(&g, green),
                table_decoded(&b, blue),
            ],
        }
    }

    pub fn seen_together(self, light: [f64; 3]) -> [f64; 3] {
        const OOTF_GAMMA: f64 = 1.2;
        const BRIGHTNESS: [f64; 3] = [0.2627, 0.6780, 0.0593];

        if self != Self::Hlg {
            return light;
        }

        let brightness: f64 = light.iter().zip(BRIGHTNESS).map(|(a, b)| a * b).sum();

        light.map(|light| light * brightness.powf(OOTF_GAMMA - 1.0))
    }
}

impl Described {
    pub const SRGB: Self = Self {
        primaries: Primaries::BT709,
        signal: Signal::REFERENCE,
        nits: Signal::REFERENCE.usual_nits(),
        brightest: None,
        target: None,
    };

    pub fn into_light(&self) -> Option<Matrix> {
        let whole = match self.signal {
            Signal::Pq => PQ_PEAK_NITS,
            _ => self.nits.most,
        };
        let brighter = Matrix::diagonal([whole / self.nits.white; 3]);

        Some(brighter * self.primaries.conversion_to(&Primaries::WORKING)?)
    }

    pub fn most_light(&self) -> f64 {
        const GUESSED_WHERE_UNSAID: f64 = 1000.0;

        let brightest = self.brightest.unwrap_or(match self.signal {
            Signal::Linear if self.nits.white > self.nits.most => GUESSED_WHERE_UNSAID,
            Signal::Pq | Signal::Linear => self.nits.most.min(GUESSED_WHERE_UNSAID),
            _ => self.nits.most,
        });

        brightest / self.nits.white
    }

    #[must_use]
    pub fn reaching(self, light: f64) -> Self {
        Self {
            brightest: Some(light * self.nits.white),
            ..self
        }
    }

    pub fn has_to_be_measured_for(&self, room: f64) -> bool {
        let could_reach = match self.signal {
            Signal::Pq => PQ_PEAK_NITS / self.nits.white,
            Signal::Linear => f64::INFINITY,
            _ => return false,
        };

        self.brightest.is_none() && could_reach > room
    }

    pub fn is_said_to_be_brighter_than(&self, screen: &Self) -> bool {
        const HARDLY_SEEN: f64 = 1.05;

        self.brightest.is_some() && self.most_light() > screen.most_light() * HARDLY_SEEN
    }

    pub fn is_written_like(&self, other: &Self) -> bool {
        self.primaries.are_near(&other.primaries)
            && self.signal == other.signal
            && self.nits.white == other.nits.white
            && (self.signal == Signal::Pq || self.nits.most == other.nits.most)
    }
}

impl RollOff {
    pub fn between(brightest: f64, room: f64) -> Option<Self> {
        let in_pq = |light: f64| pq_encoded(light * NITS_OF_A_WHITE / PQ_PEAK_NITS);

        (brightest > room).then(|| Self {
            from: in_pq(brightest),
            to: in_pq(room),
        })
    }

    pub fn rolled(&self, light: f64) -> f64 {
        const TO_FRACTIONS: f64 = NITS_OF_A_WHITE / PQ_PEAK_NITS;

        let most = self.to / self.from;
        let knee = (1.5 * most - 0.5).max(0.0);
        let signal = (pq_encoded(light * TO_FRACTIONS) / self.from).min(1.0);

        if signal <= knee {
            return light;
        }

        let along = (signal - knee) / (1.0 - knee);
        let (squared, cubed) = (along * along, along * along * along);

        let rolled = (2.0 * cubed - 3.0 * squared + 1.0) * knee
            + (cubed - 2.0 * squared + along) * (1.0 - knee)
            + (3.0 * squared - 2.0 * cubed) * most;

        pq_decoded(rolled * self.from) / TO_FRACTIONS
    }
}

fn mirrored(signal: f64, decoded: impl Fn(f64) -> f64) -> f64 {
    decoded(signal.abs()).copysign(signal)
}

pub(crate) fn table_decoded(table: &[u16; TABLE_POINTS], signal: f64) -> f64 {
    let last = TABLE_POINTS - 1;
    let at = signal.clamp(0.0, 1.0) * last as f64;

    let index = (at.floor() as usize).min(last - 1);
    let share = at - index as f64;
    let y0 = point_of(table, index);
    let y1 = point_of(table, index + 1);
    let m0 = tangent_of(table, index);
    let m1 = tangent_of(table, index + 1);
    let squared = share * share;

    let cubed = squared * share;

    ((2.0 * cubed - 3.0 * squared + 1.0) * y0
        + (cubed - 2.0 * squared + share) * m0
        + (-2.0 * cubed + 3.0 * squared) * y1
        + (cubed - squared) * m1)
        .clamp(0.0, 1.0)
}

fn point_of(table: &[u16; TABLE_POINTS], index: usize) -> f64 {
    f64::from(table[index]) / f64::from(u16::MAX)
}

fn tangent_of(table: &[u16; TABLE_POINTS], index: usize) -> f64 {
    let last = TABLE_POINTS - 1;

    if index == 0 {
        let step = point_of(table, 1) - point_of(table, 0);
        let guess = -1.5 * point_of(table, 0) + 2.0 * point_of(table, 1) - 0.5 * point_of(table, 2);

        return if guess * step <= 0.0 {
            0.0
        } else {
            guess.abs().min(2.0 * step.abs()).copysign(step)
        };
    }

    if index == last {
        let step = point_of(table, last) - point_of(table, last - 1);
        let guess = 1.5 * point_of(table, last) - 2.0 * point_of(table, last - 1)
            + 0.5 * point_of(table, last - 2);

        return if guess * step <= 0.0 {
            0.0
        } else {
            guess.abs().min(2.0 * step.abs()).copysign(step)
        };
    }

    let left = point_of(table, index) - point_of(table, index - 1);
    let right = point_of(table, index + 1) - point_of(table, index);

    if left * right <= 0.0 {
        return 0.0;
    }

    (0.5 * (left + right))
        .abs()
        .min(2.0 * left.abs().min(right.abs()))
        .copysign(left)
}

fn hlg_scene_light(signal: f64) -> f64 {
    const A: f64 = 0.178_832_77;
    const B: f64 = 0.284_668_92;
    const C: f64 = 0.559_910_73;

    let signal = signal.clamp(0.0, 1.0);

    if signal <= 0.5 {
        signal * signal / 3.0
    } else {
        (((signal - C) / A).exp() + B) / 12.0
    }
}

#[cfg(test)]
mod tests {
    use super::{Described, Nits, RollOff, Signal};
    use crate::Primaries;

    fn described(primaries: Primaries, signal: Signal) -> Described {
        Described {
            primaries,
            signal,
            nits: signal.usual_nits(),
            brightest: None,
            target: None,
        }
    }

    fn light_of(described: &Described, signal: [f64; 3]) -> [f64; 3] {
        described
            .into_light()
            .unwrap()
            .applied_to(described.signal.decoded(signal))
    }

    fn is_near(found: [f64; 3], wanted: f64) {
        for found in found {
            assert!((found - wanted).abs() < 2e-3, "{found} is not {wanted}");
        }
    }

    #[test]
    fn every_way_to_write_white_is_the_same_light() {
        let ways = [
            (Described::SRGB, 1.0),
            (described(Primaries::DISPLAY_P3, Signal::Gamma(2.2)), 1.0),
            (described(Primaries::BT2020, Signal::Pq), 0.580_69),
            (described(Primaries::BT2020, Signal::Hlg), 0.749_88),
        ];

        for (way, white) in ways {
            is_near(light_of(&way, [white; 3]), 1.0);
        }
    }

    #[test]
    fn light_past_white_and_past_the_corners_is_kept() {
        let windows = Described {
            nits: Nits {
                white: 203.0,
                ..Signal::Linear.usual_nits()
            },
            ..described(Primaries::BT709, Signal::Linear)
        };

        is_near(light_of(&windows, [2.5375; 3]), 1.0);
        is_near(light_of(&windows, [25.375; 3]), 10.0);

        assert!(light_of(&windows, [-0.5, 1.0, 0.0])[0] < 0.1);
        assert!(Signal::Srgb.decoded([-1.0, 0.0, 0.0])[0] < -0.99);
    }

    #[test]
    fn what_is_brighter_than_the_screen_is_rolled_off_and_the_dark_is_left_alone() {
        let rolls = RollOff::between(1000.0 / 203.0, 1.0).unwrap();
        let mut before = 0.0;

        for step in 1..=100 {
            let rolled = rolls.rolled(f64::from(step) / 100.0 * 1000.0 / 203.0);

            assert!(rolled > before && rolled <= 1.0 + 1e-9, "{step} {rolled}");

            before = rolled;
        }

        assert!((before - 1.0).abs() < 1e-9);
        assert_eq!(rolls.rolled(0.1), 0.1);
        assert_eq!(RollOff::between(1.0, 1.0), None);
    }

    #[test]
    fn a_picture_says_how_bright_it_gets() {
        let film = described(Primaries::BT2020, Signal::Pq);
        let graded = Described {
            brightest: Some(406.0),
            ..film
        };

        assert!((film.most_light() - 1000.0 / 203.0).abs() < 1e-9);
        assert_eq!(
            described(Primaries::BT709, Signal::Linear).most_light(),
            1.0
        );
        assert_eq!(graded.most_light(), 2.0);
        assert_eq!(Described::SRGB.most_light(), 1.0);
        assert!(graded.is_written_like(&film));
        assert!(!film.is_written_like(&Described::SRGB));
        assert!(!film.is_said_to_be_brighter_than(&graded));
        assert!(!graded.is_said_to_be_brighter_than(&graded));

        let brighter = Described {
            brightest: Some(1000.0),
            ..film
        };

        assert!(brighter.is_said_to_be_brighter_than(&graded));
    }
}
