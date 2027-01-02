use serde::{Deserialize, Serialize};

use crate::words;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum TemperatureUnit {
    #[default]
    Celsius,
    Fahrenheit,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum WindUnit {
    #[default]
    KilometresPerHour,
    MilesPerHour,
    MetresPerSecond,
    Knots,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum PrecipitationUnit {
    #[default]
    Millimetres,
    Inches,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Units {
    pub temperature: TemperatureUnit,
    pub wind: WindUnit,
    pub precipitation: PrecipitationUnit,
}

impl TemperatureUnit {
    pub fn convert(self, celsius: f64) -> f64 {
        match self {
            Self::Celsius => celsius,
            Self::Fahrenheit => celsius * 9.0 / 5.0 + 32.0,
        }
    }

    pub fn symbol(self) -> &'static str {
        match self {
            Self::Celsius => words::unit_celsius(),
            Self::Fahrenheit => words::unit_fahrenheit(),
        }
    }
}

impl WindUnit {
    pub fn convert(self, kmh: f64) -> f64 {
        match self {
            Self::KilometresPerHour => kmh,
            Self::MilesPerHour => kmh / 1.609_344,
            Self::MetresPerSecond => kmh / 3.6,
            Self::Knots => kmh / 1.852,
        }
    }

    pub fn symbol(self) -> &'static str {
        match self {
            Self::KilometresPerHour => words::unit_kmh(),
            Self::MilesPerHour => words::unit_mph(),
            Self::MetresPerSecond => words::unit_ms(),
            Self::Knots => words::unit_kn(),
        }
    }
}

impl PrecipitationUnit {
    pub fn convert_rain(self, mm: f64) -> f64 {
        match self {
            Self::Millimetres => mm,
            Self::Inches => mm / 25.4,
        }
    }

    pub fn convert_snow(self, cm: f64) -> f64 {
        match self {
            Self::Millimetres => cm,
            Self::Inches => cm / 2.54,
        }
    }

    pub fn rain_symbol(self) -> &'static str {
        match self {
            Self::Millimetres => words::unit_mm(),
            Self::Inches => words::unit_in(),
        }
    }

    pub fn snow_symbol(self) -> &'static str {
        match self {
            Self::Millimetres => words::unit_cm(),
            Self::Inches => words::unit_in(),
        }
    }
}

impl Units {
    pub fn of_the_person() -> Self {
        Self::for_locale(&vde_words::locale_for("LC_MEASUREMENT"))
    }

    pub fn for_locale(locale: &str) -> Self {
        let base = locale
            .split(['.', '@'])
            .next()
            .unwrap_or_default()
            .replace('-', "_");
        let region = base
            .split('_')
            .nth(1)
            .map(str::to_ascii_uppercase)
            .unwrap_or_default();

        match region.as_str() {
            "US" | "LR" | "MM" | "BS" | "BZ" | "KY" | "PW" => Self {
                temperature: TemperatureUnit::Fahrenheit,
                wind: WindUnit::MilesPerHour,
                precipitation: PrecipitationUnit::Inches,
            },
            "GB" => Self {
                temperature: TemperatureUnit::Celsius,
                wind: WindUnit::MilesPerHour,
                precipitation: PrecipitationUnit::Millimetres,
            },
            _ => Self::default(),
        }
    }

    pub fn format_temperature(self, celsius: f64) -> String {
        let value = self.temperature.convert(celsius).round() as i64;

        format!("{value}°")
    }

    pub fn format_wind(self, kmh: f64) -> String {
        let value = self.wind.convert(kmh);
        let decimals = usize::from(self.wind == WindUnit::MetresPerSecond && value < 10.0);

        format!(
            "{} {}",
            vde_words::numbers().decimal(value, decimals),
            self.wind.symbol()
        )
    }

    pub fn format_rain(self, mm: f64) -> String {
        let value = self.precipitation.convert_rain(mm);
        let decimals = match self.precipitation {
            PrecipitationUnit::Millimetres => usize::from(value < 10.0 && value > 0.0),
            PrecipitationUnit::Inches => 2,
        };

        format!(
            "{} {}",
            vde_words::numbers().decimal(value, decimals),
            self.precipitation.rain_symbol()
        )
    }

    pub fn format_snow(self, cm: f64) -> String {
        let value = self.precipitation.convert_snow(cm);
        let decimals = usize::from(value < 10.0 && value > 0.0);

        format!(
            "{} {}",
            vde_words::numbers().decimal(value, decimals),
            self.precipitation.snow_symbol()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{PrecipitationUnit, TemperatureUnit, Units, WindUnit};

    #[test]
    fn units_follow_the_region() {
        assert_eq!(
            Units::for_locale("en_US.UTF-8"),
            Units {
                temperature: TemperatureUnit::Fahrenheit,
                wind: WindUnit::MilesPerHour,
                precipitation: PrecipitationUnit::Inches,
            }
        );
        assert_eq!(
            Units::for_locale("en_GB.UTF-8"),
            Units {
                temperature: TemperatureUnit::Celsius,
                wind: WindUnit::MilesPerHour,
                precipitation: PrecipitationUnit::Millimetres,
            }
        );
        assert_eq!(
            Units::for_locale("de_DE.UTF-8"),
            Units {
                temperature: TemperatureUnit::Celsius,
                wind: WindUnit::KilometresPerHour,
                precipitation: PrecipitationUnit::Millimetres,
            }
        );
        assert_eq!(Units::for_locale("C.UTF-8"), Units::default());
    }

    #[test]
    fn conversions_match_standard_factors() {
        assert!((TemperatureUnit::Fahrenheit.convert(0.0) - 32.0).abs() < 1e-9);
        assert!((TemperatureUnit::Fahrenheit.convert(100.0) - 212.0).abs() < 1e-9);
        assert!((WindUnit::MilesPerHour.convert(16.09344) - 10.0).abs() < 1e-6);
        assert!((WindUnit::MetresPerSecond.convert(36.0) - 10.0).abs() < 1e-9);
        assert!((WindUnit::Knots.convert(18.52) - 10.0).abs() < 1e-6);
        assert!((PrecipitationUnit::Inches.convert_rain(25.4) - 1.0).abs() < 1e-9);
        assert!((PrecipitationUnit::Inches.convert_snow(2.54) - 1.0).abs() < 1e-9);
    }
}
