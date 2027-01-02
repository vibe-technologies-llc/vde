use jiff::{Timestamp, civil::Date};
use serde::{Deserialize, Serialize};

use crate::{Coords, Moon, Warning, active_warnings, moon_at, words};

pub const QUARTER_HOUR_SECONDS: i64 = 15 * 60;
pub const HOUR_SECONDS: i64 = 60 * 60;
pub const POLLEN_LOW_GRAINS: f32 = 1.0;
pub const POLLEN_MODERATE_GRAINS: f32 = 20.0;
pub const POLLEN_HIGH_GRAINS: f32 = 80.0;
pub const POLLEN_VERY_HIGH_GRAINS: f32 = 200.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Span {
    #[serde(with = "serde_timestamp")]
    pub start: Timestamp,
    #[serde(with = "serde_timestamp")]
    pub end: Timestamp,
}

impl Span {
    pub fn preceding(end: Timestamp, duration_seconds: i64) -> Self {
        let start =
            Timestamp::from_second(end.as_second().saturating_sub(duration_seconds)).unwrap_or(end);

        Self { start, end }
    }

    pub fn overlaps(self, start: Timestamp, end: Timestamp) -> bool {
        self.end > start && self.start < end
    }

    pub fn contains(self, at: Timestamp) -> bool {
        self.start <= at && at < self.end
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum Sky {
    Clear,
    MainlyClear,
    PartlyCloudy,
    Overcast,
    Fog,
    RimeFog,
    LightDrizzle,
    Drizzle,
    HeavyDrizzle,
    FreezingDrizzle,
    HeavyFreezingDrizzle,
    LightRain,
    Rain,
    HeavyRain,
    FreezingRain,
    HeavyFreezingRain,
    LightSnow,
    Snow,
    HeavySnow,
    SnowGrains,
    LightShowers,
    Showers,
    HeavyShowers,
    LightSnowShowers,
    SnowShowers,
    Thunderstorm,
    ThunderstormWithHail,
    HeavyThunderstormWithHail,
    Unknown(u8),
}

impl Sky {
    pub const fn from_wmo(code: u8) -> Self {
        match code {
            0 => Self::Clear,
            1 => Self::MainlyClear,
            2 => Self::PartlyCloudy,
            3 => Self::Overcast,
            45 => Self::Fog,
            48 => Self::RimeFog,
            51 => Self::LightDrizzle,
            53 => Self::Drizzle,
            55 => Self::HeavyDrizzle,
            56 => Self::FreezingDrizzle,
            57 => Self::HeavyFreezingDrizzle,
            61 => Self::LightRain,
            63 => Self::Rain,
            65 => Self::HeavyRain,
            66 => Self::FreezingRain,
            67 => Self::HeavyFreezingRain,
            71 => Self::LightSnow,
            73 => Self::Snow,
            75 => Self::HeavySnow,
            77 => Self::SnowGrains,
            80 => Self::LightShowers,
            81 => Self::Showers,
            82 => Self::HeavyShowers,
            85 => Self::LightSnowShowers,
            86 => Self::SnowShowers,
            95 => Self::Thunderstorm,
            96 => Self::ThunderstormWithHail,
            99 => Self::HeavyThunderstormWithHail,
            other => Self::Unknown(other),
        }
    }

    pub const fn is_storm(self) -> bool {
        matches!(
            self,
            Self::Thunderstorm | Self::ThunderstormWithHail | Self::HeavyThunderstormWithHail
        )
    }

    pub const fn is_snow(self) -> bool {
        matches!(
            self,
            Self::LightSnow
                | Self::Snow
                | Self::HeavySnow
                | Self::SnowGrains
                | Self::LightSnowShowers
                | Self::SnowShowers
        )
    }

    pub const fn is_rain(self) -> bool {
        matches!(
            self,
            Self::LightDrizzle
                | Self::Drizzle
                | Self::HeavyDrizzle
                | Self::FreezingDrizzle
                | Self::HeavyFreezingDrizzle
                | Self::LightRain
                | Self::Rain
                | Self::HeavyRain
                | Self::FreezingRain
                | Self::HeavyFreezingRain
                | Self::LightShowers
                | Self::Showers
                | Self::HeavyShowers
        )
    }

    pub const fn is_precipitation(self) -> bool {
        self.is_rain() || self.is_snow() || self.is_storm()
    }

    pub const fn is_clear(self) -> bool {
        matches!(self, Self::Clear | Self::MainlyClear)
    }

    pub const fn is_fog(self) -> bool {
        matches!(self, Self::Fog | Self::RimeFog)
    }

    pub fn name(self, is_day: bool) -> &'static str {
        match self {
            Self::Clear if is_day => words::sky_sunny(),
            Self::Clear => words::sky_clear(),
            Self::MainlyClear => words::sky_mainly_clear(),
            Self::PartlyCloudy => words::sky_partly_cloudy(),
            Self::Overcast => words::sky_cloudy(),
            Self::Fog => words::sky_fog(),
            Self::RimeFog => words::sky_rime_fog(),
            Self::LightDrizzle => words::sky_light_drizzle(),
            Self::Drizzle => words::sky_drizzle(),
            Self::HeavyDrizzle => words::sky_heavy_drizzle(),
            Self::FreezingDrizzle | Self::HeavyFreezingDrizzle => words::sky_freezing_drizzle(),
            Self::LightRain => words::sky_light_rain(),
            Self::Rain => words::sky_rain(),
            Self::HeavyRain => words::sky_heavy_rain(),
            Self::FreezingRain | Self::HeavyFreezingRain => words::sky_freezing_rain(),
            Self::LightSnow => words::sky_light_snow(),
            Self::Snow => words::sky_snow(),
            Self::HeavySnow => words::sky_heavy_snow(),
            Self::SnowGrains => words::sky_snow_grains(),
            Self::LightShowers => words::sky_light_showers(),
            Self::Showers => words::sky_showers(),
            Self::HeavyShowers => words::sky_heavy_showers(),
            Self::LightSnowShowers | Self::SnowShowers => words::sky_snow_showers(),
            Self::Thunderstorm => words::sky_thunderstorm(),

            Self::ThunderstormWithHail | Self::HeavyThunderstormWithHail => {
                words::sky_thunderstorm_hail()
            }

            Self::Unknown(_) => words::sky_unknown(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum Compass {
    North,
    Northeast,
    East,
    Southeast,
    South,
    Southwest,
    West,
    Northwest,
}

impl Compass {
    pub fn from_degrees(degrees: u16) -> Self {
        let sector = ((u32::from(degrees % 360) + 22) / 45) % 8;

        match sector {
            0 => Self::North,
            1 => Self::Northeast,
            2 => Self::East,
            3 => Self::Southeast,
            4 => Self::South,
            5 => Self::Southwest,
            6 => Self::West,
            _ => Self::Northwest,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::North => words::compass_north(),
            Self::Northeast => words::compass_northeast(),
            Self::East => words::compass_east(),
            Self::Southeast => words::compass_southeast(),
            Self::South => words::compass_south(),
            Self::Southwest => words::compass_southwest(),
            Self::West => words::compass_west(),
            Self::Northwest => words::compass_northwest(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
pub enum AirRating {
    Good,
    Fair,
    Moderate,
    Poor,
    VeryPoor,
    ExtremelyPoor,
}

impl AirRating {
    pub const fn from_european_aqi(aqi: u16) -> Self {
        match aqi {
            0..=20 => Self::Good,
            21..=40 => Self::Fair,
            41..=60 => Self::Moderate,
            61..=80 => Self::Poor,
            81..=100 => Self::VeryPoor,
            _ => Self::ExtremelyPoor,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Good => words::air_good(),
            Self::Fair => words::air_fair(),
            Self::Moderate => words::air_moderate(),
            Self::Poor => words::air_poor(),
            Self::VeryPoor => words::air_very_poor(),
            Self::ExtremelyPoor => words::air_extremely_poor(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum PollenKind {
    Alder,
    Birch,
    Grass,
    Mugwort,
    Olive,
    Ragweed,
}

impl PollenKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Alder => words::pollen_alder(),
            Self::Birch => words::pollen_birch(),
            Self::Grass => words::pollen_grass(),
            Self::Mugwort => words::pollen_mugwort(),
            Self::Olive => words::pollen_olive(),
            Self::Ragweed => words::pollen_ragweed(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
pub enum PollenLevel {
    None,
    Low,
    Moderate,
    High,
    VeryHigh,
}

impl PollenLevel {
    pub fn from_grains(grains: f32) -> Self {
        if grains < POLLEN_LOW_GRAINS {
            Self::None
        } else if grains < POLLEN_MODERATE_GRAINS {
            Self::Low
        } else if grains < POLLEN_HIGH_GRAINS {
            Self::Moderate
        } else if grains < POLLEN_VERY_HIGH_GRAINS {
            Self::High
        } else {
            Self::VeryHigh
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::None => words::pollen_none(),
            Self::Low => words::pollen_low(),
            Self::Moderate => words::pollen_moderate(),
            Self::High => words::pollen_high(),
            Self::VeryHigh => words::pollen_very_high(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
pub struct PollenReading {
    pub kind: PollenKind,
    pub grains_per_m3: f32,
    pub level: PollenLevel,
}

impl PollenReading {
    pub fn label(self) -> String {
        words::pollen_reading(self.kind.name(), self.level.name())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct AirQuality {
    pub european_aqi: Option<u16>,
    pub us_aqi: Option<u16>,
    pub pm2_5: Option<f32>,
    pub pm10: Option<f32>,
    pub ozone: Option<f32>,
    pub nitrogen_dioxide: Option<f32>,
    pub pollen: Vec<PollenReading>,
}

impl AirQuality {
    pub fn rating(&self) -> Option<AirRating> {
        self.european_aqi.map(AirRating::from_european_aqi)
    }

    pub fn dominant_pollen(&self) -> Option<PollenReading> {
        self.pollen
            .iter()
            .copied()
            .filter(|reading| reading.level > PollenLevel::None)
            .max_by(|left, right| left.grains_per_m3.total_cmp(&right.grains_per_m3))
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct Current {
    #[serde(with = "serde_timestamp")]
    pub time: Timestamp,
    pub temperature_c: f32,
    pub apparent_temperature_c: f32,
    pub relative_humidity_pct: Option<u8>,
    pub is_day: bool,
    pub precipitation_mm: f32,
    pub rain_mm: f32,
    pub snowfall_cm: f32,
    pub sky: Sky,
    pub cloud_cover_pct: Option<u8>,
    pub pressure_hpa: Option<f32>,
    pub wind_speed_kmh: f32,
    pub wind_direction_deg: Option<u16>,
    pub wind_gusts_kmh: f32,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct QuarterHour {
    pub span: Span,
    pub temperature_c: Option<f32>,
    pub precipitation_mm: f32,
    pub rain_mm: f32,
    pub snowfall_cm: f32,
    pub sky: Option<Sky>,
    pub wind_speed_kmh: Option<f32>,
    pub wind_gusts_kmh: Option<f32>,
    pub is_day: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct HourPoint {
    pub span: Span,
    pub temperature_c: f32,
    pub apparent_temperature_c: Option<f32>,
    pub precipitation_mm: f32,
    pub precipitation_probability_pct: Option<u8>,
    pub rain_mm: f32,
    pub snowfall_cm: f32,
    pub sky: Sky,
    pub wind_speed_kmh: f32,
    pub wind_gusts_kmh: f32,
    pub wind_direction_deg: Option<u16>,
    pub is_day: bool,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct DayForecast {
    #[serde(with = "serde_date")]
    pub date: Date,
    pub sky: Sky,
    pub temp_max_c: f32,
    pub temp_min_c: f32,
    pub precipitation_sum_mm: f32,
    pub snowfall_sum_cm: f32,
    pub precipitation_probability_max_pct: Option<u8>,
    pub wind_speed_max_kmh: f32,
    pub wind_gusts_max_kmh: f32,
    pub wind_direction_dominant_deg: Option<u16>,
    #[serde(with = "serde_opt_timestamp")]
    pub sunrise: Option<Timestamp>,
    #[serde(with = "serde_opt_timestamp")]
    pub sunset: Option<Timestamp>,
    pub daylight_seconds: Option<f32>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct Forecast {
    pub coords: Coords,
    pub timezone: String,
    pub utc_offset_seconds: i32,
    pub elevation_m: Option<f32>,
    #[serde(with = "serde_timestamp")]
    pub fetched_at: Timestamp,
    pub current: Current,
    pub quarter_hours: Vec<QuarterHour>,
    pub hourly: Vec<HourPoint>,
    pub daily: Vec<DayForecast>,
    pub air: Option<AirQuality>,
    pub warnings: Vec<Warning>,
    #[serde(with = "serde_opt_timestamp")]
    pub warnings_fetched_at: Option<Timestamp>,
    pub warnings_incomplete: bool,
}

impl Forecast {
    pub fn active_warnings(&self, now: Timestamp) -> Vec<&Warning> {
        active_warnings(&self.warnings, now)
    }

    pub fn next_24_hours(&self, now: Timestamp) -> Vec<&HourPoint> {
        let end = Timestamp::from_second(now.as_second().saturating_add(24 * HOUR_SECONDS))
            .unwrap_or(now);

        self.hourly
            .iter()
            .filter(|point| point.span.overlaps(now, end))
            .take(24)
            .collect()
    }

    pub fn peak_gust_next_24h(&self, now: Timestamp) -> Option<(f32, Span)> {
        self.next_24_hours(now)
            .into_iter()
            .max_by(|left, right| left.wind_gusts_kmh.total_cmp(&right.wind_gusts_kmh))
            .map(|point| (point.wind_gusts_kmh, point.span))
    }

    pub fn upcoming_quarter_hours(&self, now: Timestamp, count: usize) -> Vec<&QuarterHour> {
        self.quarter_hours
            .iter()
            .filter(|slot| slot.span.end > now)
            .take(count)
            .collect()
    }

    pub fn moon_at(&self, now: Timestamp) -> Moon {
        moon_at(now)
    }
}

pub(crate) mod serde_timestamp {
    use jiff::Timestamp;
    use serde::{Deserialize, Deserializer, Serializer, de};

    pub(crate) fn serialize<S: Serializer>(
        value: &Timestamp,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.serialize_i64(value.as_second())
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Timestamp, D::Error> {
        let seconds = i64::deserialize(deserializer)?;

        Timestamp::from_second(seconds).map_err(de::Error::custom)
    }
}

pub(crate) mod serde_opt_timestamp {
    use jiff::Timestamp;
    use serde::{Deserialize, Deserializer, Serializer, de};

    pub(crate) fn serialize<S: Serializer>(
        value: &Option<Timestamp>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        match value {
            Some(ts) => serializer.serialize_some(&ts.as_second()),
            None => serializer.serialize_none(),
        }
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<Timestamp>, D::Error> {
        let seconds = Option::<i64>::deserialize(deserializer)?;

        seconds
            .map(|sec| Timestamp::from_second(sec).map_err(de::Error::custom))
            .transpose()
    }
}

pub(crate) mod serde_date {
    use jiff::civil::Date;
    use serde::{Deserialize, Deserializer, Serializer, de};

    pub(crate) fn serialize<S: Serializer>(value: &Date, serializer: S) -> Result<S::Ok, S::Error> {
        serde::Serialize::serialize(&(value.year(), value.month(), value.day()), serializer)
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Date, D::Error> {
        let (year, month, day) = <(i16, i8, i8)>::deserialize(deserializer)?;

        Date::new(year, month, day).map_err(de::Error::custom)
    }
}
