use vde_drives::{Disk, Readings};
use vde_toolkit::Tone;
use vde_words::sized;

use crate::{history::Sample, naming::warmth_told, words};

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Value {
    BadSectors,
    Errors,
    Warmth,
    LifeUsed,
    Spare,
    Written,
    Read,
    Worked,
    Begun,
    CutOff,
}

impl Value {
    const ALL: [Self; 10] = [
        Self::BadSectors,
        Self::Errors,
        Self::Warmth,
        Self::LifeUsed,
        Self::Spare,
        Self::Written,
        Self::Read,
        Self::Worked,
        Self::Begun,
        Self::CutOff,
    ];

    pub fn known_of(disk: &Disk, readings: Option<&Readings>) -> Vec<(Self, f64)> {
        Self::ALL
            .into_iter()
            .filter_map(|value| Some((value, value.now(disk, readings)?)))
            .collect()
    }

    pub fn first_to_look_at(known: &[(Self, f64)]) -> Option<Self> {
        known
            .iter()
            .find(|(value, now)| value.is_a_flaw() && *now > 0.0)
            .or_else(|| known.iter().find(|(value, _)| *value == Self::Warmth))
            .or_else(|| known.first())
            .map(|(value, _)| *value)
    }

    fn now(self, disk: &Disk, readings: Option<&Readings>) -> Option<f64> {
        const AN_HOUR: u64 = 60 * 60;

        let health = disk.health.as_ref()?;
        let whole = |number: u64| number as f64;
        let share = |share: u8| f64::from(share);

        match self {
            Self::BadSectors => Some(whole(health.bad_sectors)),
            Self::Warmth => health.warmth,
            Self::Worked => health
                .worked
                .map(|worked| whole(worked.as_secs() / AN_HOUR)),
            Self::Errors => readings?.errors.map(whole),
            Self::LifeUsed => readings?.life_used.map(share),
            Self::Spare => readings?.spare.map(share),
            Self::Written => readings?.was_written.map(whole),
            Self::Read => readings?.was_read.map(whole),
            Self::Begun => readings?.begun.map(whole),
            Self::CutOff => readings?.cut_off.map(whole),
        }
    }

    pub fn on(self, sample: &Sample) -> Option<f64> {
        let whole = |number: u64| number as f64;

        match self {
            Self::BadSectors => Some(whole(sample.bad_sectors)),
            Self::Errors => sample.errors.map(whole),
            Self::Warmth => sample.warmth.map(f64::from),
            Self::LifeUsed => sample.life_used.map(f64::from),
            Self::Spare => None,
            Self::Written => sample.was_written.map(whole),
            Self::Read => sample.was_read.map(whole),
            Self::Worked => sample.worked.map(whole),
            Self::Begun => sample.begun.map(whole),
            Self::CutOff => sample.cut_off.map(whole),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::BadSectors => words::bad_sectors(),
            Self::Errors => words::errors(),
            Self::Warmth => words::warmth(),
            Self::LifeUsed => words::life_used(),
            Self::Spare => words::spare(),
            Self::Written => words::was_written(),
            Self::Read => words::was_read(),
            Self::Worked => words::has_run(),
            Self::Begun => words::was_begun(),
            Self::CutOff => words::was_cut_off(),
        }
    }

    pub fn told(self, amount: f64) -> String {
        let whole = amount.max(0.0) as u64;

        match self {
            Self::Warmth => warmth_told(amount),
            Self::LifeUsed | Self::Spare => words::percent(whole as u32),
            Self::Written | Self::Read => sized(whole),
            Self::Worked => words::hours(vde_words::numbers().whole(whole)),

            Self::BadSectors | Self::Errors | Self::Begun | Self::CutOff => {
                vde_words::numbers().whole(whole)
            }
        }
    }

    pub const fn is_a_flaw(self) -> bool {
        matches!(self, Self::BadSectors | Self::Errors)
    }

    const fn only_grows(self) -> bool {
        !matches!(self, Self::Warmth | Self::Spare)
    }

    pub fn grown_by(self, samples: &[Sample]) -> Option<f64> {
        let first = samples.iter().find_map(|sample| self.on(sample))?;
        let last = samples.iter().rev().find_map(|sample| self.on(sample))?;

        Some(last - first).filter(|grown| self.only_grows() && *grown > 0.0)
    }

    pub fn tone(self, now: f64) -> Tone {
        match self {
            Self::BadSectors | Self::Errors if now > 0.0 => Tone::Danger,
            Self::LifeUsed if now >= 100.0 => Tone::Danger,
            Self::LifeUsed if now >= 80.0 => Tone::Warning,
            Self::Spare if now < 20.0 => Tone::Danger,
            _ => Tone::Plain,
        }
    }

    pub const fn begins_at_nothing(self) -> bool {
        self.is_a_flaw() || matches!(self, Self::Warmth)
    }
}

pub fn rounded_up(highest: f64) -> f64 {
    const STEPS: [f64; 6] = [1.0, 2.0, 2.5, 4.0, 5.0, 10.0];

    if highest <= 0.0 {
        return 1.0;
    }

    let tens = 10_f64.powf(highest.log10().floor());

    STEPS
        .into_iter()
        .map(|step| step * tens)
        .find(|rounded| *rounded >= highest)
        .unwrap_or(highest)
}

#[cfg(test)]
mod tests {
    use super::{Value, rounded_up};
    use crate::{
        history::Sample,
        tests::{disk, readings},
    };

    #[test]
    fn the_top_of_a_graph_is_a_round_number_that_is_just_high_enough() {
        for (highest, rounded) in [
            (214.0, 250.0),
            (168e6, 200e6),
            (3.42e9, 4e9),
            (1000.0, 1000.0),
            (0.0, 1.0),
        ] {
            assert!((rounded_up(highest) - rounded).abs() < rounded * 1e-9);
        }
    }

    #[test]
    fn what_is_wrong_is_looked_at_first_and_the_warmth_when_nothing_is() {
        let known = Value::known_of(&disk("Norden"), Some(&readings()));
        let mut flawed = known.clone();

        flawed[1].1 = 3.0;

        assert_eq!(Value::first_to_look_at(&known), Some(Value::Warmth));
        assert_eq!(Value::first_to_look_at(&flawed), Some(Value::Errors));
        assert_eq!(Value::first_to_look_at(&[]), None);
    }

    #[test]
    fn what_only_grows_tells_by_how_much_and_the_warmth_does_not() {
        let sample = |day, begun, warmth| Sample {
            day,
            begun: Some(begun),
            warmth: Some(warmth),
            ..Sample::default()
        };
        let samples = [sample(1, 4, 30), sample(9, 7, 41)];

        assert_eq!(Value::Begun.grown_by(&samples), Some(3.0));
        assert_eq!(Value::Warmth.grown_by(&samples), None);
        assert_eq!(Value::Errors.grown_by(&samples), None);
    }
}
