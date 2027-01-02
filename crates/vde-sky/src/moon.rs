use std::f64::consts::TAU;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::words;

const SYNODIC_MONTH_DAYS: f64 = 29.530_588_853;
const SECONDS_PER_DAY: f64 = 86_400.0;
const J2000_UNIX_SECONDS: f64 = 946_728_000.0;
const PHASE_WINDOW: f64 = 0.03;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum MoonPhase {
    New,
    WaxingCrescent,
    FirstQuarter,
    WaxingGibbous,
    Full,
    WaningGibbous,
    LastQuarter,
    WaningCrescent,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moon {
    pub phase: MoonPhase,
    pub fraction: f64,
    pub age_days: f64,
    pub illumination: f64,
}

impl MoonPhase {
    pub fn name(self) -> &'static str {
        match self {
            Self::New => words::moon_new(),
            Self::WaxingCrescent => words::moon_waxing_crescent(),
            Self::FirstQuarter => words::moon_first_quarter(),
            Self::WaxingGibbous => words::moon_waxing_gibbous(),
            Self::Full => words::moon_full(),
            Self::WaningGibbous => words::moon_waning_gibbous(),
            Self::LastQuarter => words::moon_last_quarter(),
            Self::WaningCrescent => words::moon_waning_crescent(),
        }
    }
}

pub fn moon_at(time: Timestamp) -> Moon {
    let days_since_j2000 = (time.as_second() as f64 - J2000_UNIX_SECONDS) / SECONDS_PER_DAY;
    let sun_mean_anomaly = (357.5291 + 0.985_600_28 * days_since_j2000).to_radians();
    let moon_mean_anomaly = (134.963 + 13.064_993 * days_since_j2000).to_radians();
    let mean_elongation = (297.8502 + 12.190_749_12 * days_since_j2000).to_radians();

    let true_elongation = mean_elongation + 6.289_f64.to_radians() * moon_mean_anomaly.sin()
        - 2.100_f64.to_radians() * sun_mean_anomaly.sin()
        + 1.274_f64.to_radians() * (2.0 * mean_elongation - moon_mean_anomaly).sin()
        + 0.658_f64.to_radians() * (2.0 * mean_elongation).sin()
        - 0.186_f64.to_radians() * sun_mean_anomaly.sin();

    let fraction = (true_elongation.rem_euclid(TAU)) / TAU;
    let age_days = fraction * SYNODIC_MONTH_DAYS;
    let illumination = 0.5 * (1.0 - (fraction * TAU).cos());
    let phase = phase_of(fraction);

    Moon {
        phase,
        fraction,
        age_days,
        illumination,
    }
}

fn phase_of(fraction: f64) -> MoonPhase {
    if !(PHASE_WINDOW..=(1.0 - PHASE_WINDOW)).contains(&fraction) {
        MoonPhase::New
    } else if fraction < 0.25 - PHASE_WINDOW {
        MoonPhase::WaxingCrescent
    } else if fraction <= 0.25 + PHASE_WINDOW {
        MoonPhase::FirstQuarter
    } else if fraction < 0.5 - PHASE_WINDOW {
        MoonPhase::WaxingGibbous
    } else if fraction <= 0.5 + PHASE_WINDOW {
        MoonPhase::Full
    } else if fraction < 0.75 - PHASE_WINDOW {
        MoonPhase::WaningGibbous
    } else if fraction <= 0.75 + PHASE_WINDOW {
        MoonPhase::LastQuarter
    } else {
        MoonPhase::WaningCrescent
    }
}

#[cfg(test)]
mod tests {
    use jiff::Timestamp;

    use super::{MoonPhase, moon_at};

    fn utc(iso: &str) -> Timestamp {
        iso.parse().expect("valid UTC timestamp")
    }

    #[test]
    fn moon_phases_match_published_dates() {
        let cases = [
            ("2024-01-11T11:57:00Z", MoonPhase::New),
            ("2024-01-18T03:52:00Z", MoonPhase::FirstQuarter),
            ("2024-01-25T17:54:00Z", MoonPhase::Full),
            ("2024-02-02T23:18:00Z", MoonPhase::LastQuarter),
            ("2025-01-13T22:27:00Z", MoonPhase::Full),
            ("2025-01-29T12:36:00Z", MoonPhase::New),
            ("2026-01-03T10:03:00Z", MoonPhase::Full),
            ("2026-01-18T19:52:00Z", MoonPhase::New),
            ("2026-07-14T09:43:00Z", MoonPhase::New),
            ("2026-07-29T14:36:00Z", MoonPhase::Full),
        ];

        for (iso, expected) in cases {
            let moon = moon_at(utc(iso));

            assert_eq!(moon.phase, expected, "{iso}: {moon:?}");
        }
    }

    #[test]
    fn moon_illumination_and_crescents_follow_the_cycle() {
        let new_moon = moon_at(utc("2026-01-18T19:52:00Z"));
        let waxing = moon_at(utc("2026-01-22T12:00:00Z"));
        let full_moon = moon_at(utc("2026-02-01T22:09:00Z"));
        let waning = moon_at(utc("2026-02-14T12:00:00Z"));

        assert!(new_moon.illumination < 0.01);
        assert_eq!(waxing.phase, MoonPhase::WaxingCrescent);
        assert!(full_moon.illumination > 0.99);
        assert_eq!(waning.phase, MoonPhase::WaningCrescent);
        assert_eq!(waning.phase.name(), "Waning crescent");
    }
}
