use jiff::{
    Timestamp,
    civil::{Date, DateTime},
    tz::{Offset, TimeZone},
};
use serde::Deserialize;

use crate::{
    AirQuality, Coords, Current, DayForecast, Error, Forecast, HOUR_SECONDS, HourPoint, Malformed,
    Place, PollenKind, PollenLevel, PollenReading, QUARTER_HOUR_SECONDS, QuarterHour, Sky, Span,
    warnings::validate_warnings,
};

const MAX_QUARTER_HOURS: usize = 1024;
const MAX_HOURS: usize = 512;
const MAX_DAYS: usize = 32;
const MAX_PLACES: usize = 100;
const MAX_POLLEN: usize = 16;
const MAX_TIMEZONE_LEN: usize = 64;
const MAX_LABEL_LEN: usize = 256;
const MAX_OFFSET_SECONDS: i32 = 18 * 3600;
const MIN_VALID_YEAR: i16 = 1980;
const MIN_ELEVATION_M: f32 = -1_000.0;
const MAX_ELEVATION_M: f32 = 10_000.0;

#[derive(Deserialize)]
struct ErrorEnvelope {
    error: Option<bool>,
    reason: Option<String>,
}

#[derive(Deserialize)]
struct RawForecast {
    error: Option<bool>,
    reason: Option<String>,
    latitude: Option<f64>,
    longitude: Option<f64>,
    elevation: Option<f32>,
    utc_offset_seconds: Option<i32>,
    timezone: Option<String>,
    current: Option<RawCurrent>,
    minutely_15: Option<RawMinutely15>,
    hourly: Option<RawHourly>,
    daily: Option<RawDaily>,
}

#[derive(Deserialize)]
struct RawCurrent {
    time: Option<String>,
    temperature_2m: Option<f32>,
    apparent_temperature: Option<f32>,
    relative_humidity_2m: Option<f32>,
    is_day: Option<i32>,
    precipitation: Option<f32>,
    rain: Option<f32>,
    snowfall: Option<f32>,
    weather_code: Option<i32>,
    cloud_cover: Option<f32>,
    pressure_msl: Option<f32>,
    wind_speed_10m: Option<f32>,
    wind_direction_10m: Option<f32>,
    wind_gusts_10m: Option<f32>,
}

#[derive(Deserialize)]
struct RawMinutely15 {
    time: Vec<String>,
    #[serde(default)]
    temperature_2m: Option<Vec<Option<f32>>>,
    #[serde(default)]
    precipitation: Option<Vec<Option<f32>>>,
    #[serde(default)]
    rain: Option<Vec<Option<f32>>>,
    #[serde(default)]
    snowfall: Option<Vec<Option<f32>>>,
    #[serde(default)]
    weather_code: Option<Vec<Option<i32>>>,
    #[serde(default)]
    wind_speed_10m: Option<Vec<Option<f32>>>,
    #[serde(default)]
    wind_gusts_10m: Option<Vec<Option<f32>>>,
    #[serde(default)]
    is_day: Option<Vec<Option<i32>>>,
}

#[derive(Deserialize)]
struct RawHourly {
    time: Vec<String>,
    #[serde(default)]
    temperature_2m: Option<Vec<Option<f32>>>,
    #[serde(default)]
    apparent_temperature: Option<Vec<Option<f32>>>,
    #[serde(default)]
    precipitation: Option<Vec<Option<f32>>>,
    #[serde(default)]
    precipitation_probability: Option<Vec<Option<f32>>>,
    #[serde(default)]
    rain: Option<Vec<Option<f32>>>,
    #[serde(default)]
    snowfall: Option<Vec<Option<f32>>>,
    #[serde(default)]
    weather_code: Option<Vec<Option<i32>>>,
    #[serde(default)]
    wind_speed_10m: Option<Vec<Option<f32>>>,
    #[serde(default)]
    wind_gusts_10m: Option<Vec<Option<f32>>>,
    #[serde(default)]
    wind_direction_10m: Option<Vec<Option<f32>>>,
    #[serde(default)]
    is_day: Option<Vec<Option<i32>>>,
}

#[derive(Deserialize)]
struct RawDaily {
    time: Vec<String>,
    #[serde(default)]
    weather_code: Option<Vec<Option<i32>>>,
    #[serde(default)]
    temperature_2m_max: Option<Vec<Option<f32>>>,
    #[serde(default)]
    temperature_2m_min: Option<Vec<Option<f32>>>,
    #[serde(default)]
    precipitation_sum: Option<Vec<Option<f32>>>,
    #[serde(default)]
    snowfall_sum: Option<Vec<Option<f32>>>,
    #[serde(default)]
    precipitation_probability_max: Option<Vec<Option<f32>>>,
    #[serde(default)]
    wind_speed_10m_max: Option<Vec<Option<f32>>>,
    #[serde(default)]
    wind_gusts_10m_max: Option<Vec<Option<f32>>>,
    #[serde(default)]
    wind_direction_10m_dominant: Option<Vec<Option<f32>>>,
    #[serde(default)]
    sunrise: Option<Vec<Option<String>>>,
    #[serde(default)]
    sunset: Option<Vec<Option<String>>>,
    #[serde(default)]
    daylight_duration: Option<Vec<Option<f32>>>,
}

#[derive(Deserialize)]
struct RawAirQuality {
    error: Option<bool>,
    reason: Option<String>,
    current: Option<RawAirCurrent>,
}

#[derive(Deserialize)]
struct RawAirCurrent {
    european_aqi: Option<f32>,
    us_aqi: Option<f32>,
    pm2_5: Option<f32>,
    pm10: Option<f32>,
    ozone: Option<f32>,
    nitrogen_dioxide: Option<f32>,
    alder_pollen: Option<f32>,
    birch_pollen: Option<f32>,
    grass_pollen: Option<f32>,
    mugwort_pollen: Option<f32>,
    olive_pollen: Option<f32>,
    ragweed_pollen: Option<f32>,
}

#[derive(Deserialize)]
struct RawGeocoding {
    error: Option<bool>,
    reason: Option<String>,
    #[serde(default)]
    results: Vec<RawPlace>,
}

#[derive(Deserialize)]
struct RawPlace {
    id: Option<u64>,
    name: Option<String>,
    latitude: Option<f64>,
    longitude: Option<f64>,
    elevation: Option<f32>,
    country: Option<String>,
    country_code: Option<String>,
    admin1: Option<String>,
    timezone: Option<String>,
    population: Option<u64>,
}

pub fn parse_forecast(bytes: &[u8], fetched_at: Timestamp) -> Result<Forecast, Error> {
    let raw: RawForecast = serde_json::from_slice(bytes).map_err(|_| Error::NotUnderstood {
        what: Malformed::Json,
    })?;

    check_service_error(raw.error, raw.reason)?;

    let latitude = raw.latitude.ok_or(Error::NotUnderstood {
        what: Malformed::MissingField { field: "latitude" },
    })?;
    let longitude = raw.longitude.ok_or(Error::NotUnderstood {
        what: Malformed::MissingField { field: "longitude" },
    })?;

    let coords = Coords::new(latitude, longitude)?;
    let timezone_name = raw.timezone.unwrap_or_else(|| "UTC".to_owned());
    let utc_offset_seconds = raw.utc_offset_seconds.unwrap_or(0);

    let tz = resolve_timezone(&timezone_name, utc_offset_seconds)?;
    let elevation_m = raw.elevation.filter(|value| value.is_finite());

    let raw_current = raw.current.ok_or(Error::NotUnderstood {
        what: Malformed::MissingField { field: "current" },
    })?;
    let current = parse_current(raw_current, &tz)?;
    let quarter_hours = raw
        .minutely_15
        .map(|series| parse_quarter_hours(series, &tz))
        .transpose()?
        .unwrap_or_default();
    let hourly = raw
        .hourly
        .map(|series| parse_hourly(series, &tz))
        .transpose()?
        .unwrap_or_default();
    let daily = raw
        .daily
        .map(|series| parse_daily(series, &tz))
        .transpose()?
        .unwrap_or_default();

    let forecast = Forecast {
        coords,
        timezone: timezone_name,
        utc_offset_seconds,
        elevation_m,
        fetched_at,
        current,
        quarter_hours,
        hourly,
        daily,
        air: None,
        warnings: Vec::new(),
        warnings_fetched_at: None,
        warnings_incomplete: false,
    };

    validate_forecast(&forecast).map_err(|what| Error::NotUnderstood { what })?;
    Ok(forecast)
}

pub fn parse_air_quality(bytes: &[u8]) -> Result<AirQuality, Error> {
    let raw: RawAirQuality = serde_json::from_slice(bytes).map_err(|_| Error::NotUnderstood {
        what: Malformed::Json,
    })?;

    check_service_error(raw.error, raw.reason)?;

    let Some(current) = raw.current else {
        return Ok(AirQuality::default());
    };

    let pollen_pairs = [
        (PollenKind::Alder, current.alder_pollen),
        (PollenKind::Birch, current.birch_pollen),
        (PollenKind::Grass, current.grass_pollen),
        (PollenKind::Mugwort, current.mugwort_pollen),
        (PollenKind::Olive, current.olive_pollen),
        (PollenKind::Ragweed, current.ragweed_pollen),
    ];
    let mut pollen = Vec::new();

    for (kind, value) in pollen_pairs {
        if let Some(grains) = value.filter(|value| value.is_finite() && *value >= 0.0) {
            pollen.push(PollenReading {
                kind,
                grains_per_m3: grains,
                level: PollenLevel::from_grains(grains),
            });
        }
    }

    Ok(AirQuality {
        european_aqi: finite_u16(current.european_aqi),
        us_aqi: finite_u16(current.us_aqi),
        pm2_5: finite_non_negative(current.pm2_5),
        pm10: finite_non_negative(current.pm10),
        ozone: finite_non_negative(current.ozone),
        nitrogen_dioxide: finite_non_negative(current.nitrogen_dioxide),
        pollen,
    })
}

pub fn parse_geocoding(bytes: &[u8]) -> Result<Vec<Place>, Error> {
    let raw: RawGeocoding = serde_json::from_slice(bytes).map_err(|_| Error::NotUnderstood {
        what: Malformed::Json,
    })?;

    check_service_error(raw.error, raw.reason)?;

    let mut places = Vec::new();

    for entry in raw.results.into_iter().take(MAX_PLACES) {
        let Some(name) = entry
            .name
            .map(|name| sanitize_label(&name))
            .filter(|name| !name.is_empty())
        else {
            continue;
        };
        let (Some(latitude), Some(longitude)) = (entry.latitude, entry.longitude) else {
            continue;
        };

        let Ok(coords) = Coords::new(latitude, longitude) else {
            continue;
        };

        places.push(Place {
            id: entry.id,
            name,
            region: entry
                .admin1
                .map(|text| sanitize_label(&text))
                .filter(|text| !text.is_empty()),
            country: entry
                .country
                .map(|text| sanitize_label(&text))
                .filter(|text| !text.is_empty()),
            country_code: entry
                .country_code
                .map(|text| sanitize_label(&text))
                .filter(|text| !text.is_empty()),
            coords,
            elevation_m: entry.elevation.filter(|value| value.is_finite()),
            timezone: entry
                .timezone
                .map(|text| sanitize_label(&text))
                .filter(|text| !text.is_empty()),
            population: entry.population,
        });
    }

    Ok(places)
}

pub fn parse_service_error(bytes: &[u8]) -> Option<String> {
    let envelope: ErrorEnvelope = serde_json::from_slice(bytes).ok()?;

    envelope.error.filter(|is_error| *is_error).map(|_| {
        envelope
            .reason
            .unwrap_or_else(|| "unknown error".to_owned())
    })
}

pub fn resolve_timezone(name: &str, utc_offset_seconds: i32) -> Result<TimeZone, Error> {
    if name.is_empty() {
        return Err(Error::NotUnderstood {
            what: Malformed::TimeZone {
                name: name.to_owned(),
            },
        });
    }

    if let Ok(tz) = TimeZone::get(name) {
        return Ok(tz);
    }

    if !(-MAX_OFFSET_SECONDS..=MAX_OFFSET_SECONDS).contains(&utc_offset_seconds) {
        return Err(Error::NotUnderstood {
            what: Malformed::TimeZone {
                name: name.to_owned(),
            },
        });
    }

    if matches!(name, "UTC" | "GMT" | "Etc/UTC" | "Etc/GMT") {
        return Ok(TimeZone::UTC);
    }

    let offset = Offset::from_seconds(utc_offset_seconds).map_err(|_| Error::NotUnderstood {
        what: Malformed::TimeZone {
            name: name.to_owned(),
        },
    })?;

    Ok(TimeZone::fixed(offset))
}

fn check_service_error(error: Option<bool>, reason: Option<String>) -> Result<(), Error> {
    if error == Some(true) {
        return Err(Error::NotUnderstood {
            what: Malformed::ServiceError {
                reason: reason.unwrap_or_else(|| "unknown error".to_owned()),
            },
        });
    }

    Ok(())
}

fn parse_current(raw: RawCurrent, tz: &TimeZone) -> Result<Current, Error> {
    let time_text = raw.time.ok_or(Error::NotUnderstood {
        what: Malformed::MissingField {
            field: "current.time",
        },
    })?;
    let time = parse_local_timestamp(&time_text, tz, None)?;
    let temperature_c = finite_required(raw.temperature_2m, "current.temperature_2m")?;
    let apparent_temperature_c = raw
        .apparent_temperature
        .filter(|value| value.is_finite())
        .unwrap_or(temperature_c);

    Ok(Current {
        time,
        temperature_c,
        apparent_temperature_c,
        relative_humidity_pct: finite_pct(raw.relative_humidity_2m),
        is_day: raw.is_day.unwrap_or(1) != 0,
        precipitation_mm: finite_non_negative(raw.precipitation).unwrap_or(0.0),
        rain_mm: finite_non_negative(raw.rain).unwrap_or(0.0),
        snowfall_cm: finite_non_negative(raw.snowfall).unwrap_or(0.0),
        sky: parse_sky(raw.weather_code),
        cloud_cover_pct: finite_pct(raw.cloud_cover),
        pressure_hpa: finite_non_negative(raw.pressure_msl),
        wind_speed_kmh: finite_non_negative(raw.wind_speed_10m).unwrap_or(0.0),
        wind_direction_deg: finite_degrees(raw.wind_direction_10m),
        wind_gusts_kmh: finite_non_negative(raw.wind_gusts_10m).unwrap_or(0.0),
    })
}

fn parse_quarter_hours(raw: RawMinutely15, tz: &TimeZone) -> Result<Vec<QuarterHour>, Error> {
    let len = raw.time.len();

    if len > MAX_QUARTER_HOURS {
        return Err(Error::NotUnderstood {
            what: Malformed::SeriesLength,
        });
    }

    check_opt_len(&raw.temperature_2m, len)?;
    check_opt_len(&raw.precipitation, len)?;
    check_opt_len(&raw.rain, len)?;
    check_opt_len(&raw.snowfall, len)?;
    check_opt_len(&raw.weather_code, len)?;
    check_opt_len(&raw.wind_speed_10m, len)?;
    check_opt_len(&raw.wind_gusts_10m, len)?;
    check_opt_len(&raw.is_day, len)?;

    let mut out = Vec::with_capacity(len);
    let mut previous = None;

    for idx in 0..len {
        let end = parse_local_timestamp(&raw.time[idx], tz, previous)?;

        previous = Some(end);

        out.push(QuarterHour {
            span: Span::preceding(end, QUARTER_HOUR_SECONDS),
            temperature_c: get_opt(&raw.temperature_2m, idx).filter(|value| value.is_finite()),
            precipitation_mm: finite_non_negative(get_opt(&raw.precipitation, idx)).unwrap_or(0.0),
            rain_mm: finite_non_negative(get_opt(&raw.rain, idx)).unwrap_or(0.0),
            snowfall_cm: finite_non_negative(get_opt(&raw.snowfall, idx)).unwrap_or(0.0),
            sky: get_opt(&raw.weather_code, idx).map(|code| parse_sky(Some(code))),
            wind_speed_kmh: finite_non_negative(get_opt(&raw.wind_speed_10m, idx)),
            wind_gusts_kmh: finite_non_negative(get_opt(&raw.wind_gusts_10m, idx)),
            is_day: get_opt(&raw.is_day, idx).map(|flag| flag != 0),
        });
    }

    Ok(out)
}

fn parse_hourly(raw: RawHourly, tz: &TimeZone) -> Result<Vec<HourPoint>, Error> {
    let len = raw.time.len();

    if len > MAX_HOURS {
        return Err(Error::NotUnderstood {
            what: Malformed::SeriesLength,
        });
    }

    check_opt_len(&raw.temperature_2m, len)?;
    check_opt_len(&raw.apparent_temperature, len)?;
    check_opt_len(&raw.precipitation, len)?;
    check_opt_len(&raw.precipitation_probability, len)?;
    check_opt_len(&raw.rain, len)?;
    check_opt_len(&raw.snowfall, len)?;
    check_opt_len(&raw.weather_code, len)?;
    check_opt_len(&raw.wind_speed_10m, len)?;
    check_opt_len(&raw.wind_gusts_10m, len)?;
    check_opt_len(&raw.wind_direction_10m, len)?;
    check_opt_len(&raw.is_day, len)?;

    let mut out = Vec::with_capacity(len);
    let mut previous = None;

    for idx in 0..len {
        let end = parse_local_timestamp(&raw.time[idx], tz, previous)?;

        previous = Some(end);

        let Some(temperature_c) =
            get_opt(&raw.temperature_2m, idx).filter(|value| value.is_finite())
        else {
            continue;
        };

        out.push(HourPoint {
            span: Span::preceding(end, HOUR_SECONDS),
            temperature_c,
            apparent_temperature_c: get_opt(&raw.apparent_temperature, idx)
                .filter(|value| value.is_finite()),
            precipitation_mm: finite_non_negative(get_opt(&raw.precipitation, idx)).unwrap_or(0.0),
            precipitation_probability_pct: finite_pct(get_opt(&raw.precipitation_probability, idx)),
            rain_mm: finite_non_negative(get_opt(&raw.rain, idx)).unwrap_or(0.0),
            snowfall_cm: finite_non_negative(get_opt(&raw.snowfall, idx)).unwrap_or(0.0),
            sky: parse_sky(get_opt(&raw.weather_code, idx)),
            wind_speed_kmh: finite_non_negative(get_opt(&raw.wind_speed_10m, idx)).unwrap_or(0.0),
            wind_gusts_kmh: finite_non_negative(get_opt(&raw.wind_gusts_10m, idx)).unwrap_or(0.0),
            wind_direction_deg: finite_degrees(get_opt(&raw.wind_direction_10m, idx)),
            is_day: get_opt(&raw.is_day, idx).unwrap_or(1) != 0,
        });
    }

    Ok(out)
}

fn parse_daily(raw: RawDaily, tz: &TimeZone) -> Result<Vec<DayForecast>, Error> {
    let len = raw.time.len();

    if len > MAX_DAYS {
        return Err(Error::NotUnderstood {
            what: Malformed::SeriesLength,
        });
    }

    check_opt_len(&raw.weather_code, len)?;
    check_opt_len(&raw.temperature_2m_max, len)?;
    check_opt_len(&raw.temperature_2m_min, len)?;
    check_opt_len(&raw.precipitation_sum, len)?;
    check_opt_len(&raw.snowfall_sum, len)?;
    check_opt_len(&raw.precipitation_probability_max, len)?;
    check_opt_len(&raw.wind_speed_10m_max, len)?;
    check_opt_len(&raw.wind_gusts_10m_max, len)?;
    check_opt_len(&raw.wind_direction_10m_dominant, len)?;
    check_opt_len(&raw.sunrise, len)?;
    check_opt_len(&raw.sunset, len)?;
    check_opt_len(&raw.daylight_duration, len)?;

    let mut out = Vec::with_capacity(len);

    for idx in 0..len {
        let date: Date = raw.time[idx].parse().map_err(|_| Error::NotUnderstood {
            what: Malformed::DateTime,
        })?;
        let (Some(temp_max_c), Some(temp_min_c)) = (
            get_opt(&raw.temperature_2m_max, idx).filter(|value| value.is_finite()),
            get_opt(&raw.temperature_2m_min, idx).filter(|value| value.is_finite()),
        ) else {
            continue;
        };
        let sunrise = raw
            .sunrise
            .as_ref()
            .and_then(|series| series[idx].as_deref())
            .and_then(|text| parse_sun_event(text, tz));
        let sunset = raw
            .sunset
            .as_ref()
            .and_then(|series| series[idx].as_deref())
            .and_then(|text| parse_sun_event(text, tz));

        out.push(DayForecast {
            date,
            sky: parse_sky(get_opt(&raw.weather_code, idx)),
            temp_max_c,
            temp_min_c,
            precipitation_sum_mm: finite_non_negative(get_opt(&raw.precipitation_sum, idx))
                .unwrap_or(0.0),
            snowfall_sum_cm: finite_non_negative(get_opt(&raw.snowfall_sum, idx)).unwrap_or(0.0),
            precipitation_probability_max_pct: finite_pct(get_opt(
                &raw.precipitation_probability_max,
                idx,
            )),
            wind_speed_max_kmh: finite_non_negative(get_opt(&raw.wind_speed_10m_max, idx))
                .unwrap_or(0.0),
            wind_gusts_max_kmh: finite_non_negative(get_opt(&raw.wind_gusts_10m_max, idx))
                .unwrap_or(0.0),
            wind_direction_dominant_deg: finite_degrees(get_opt(
                &raw.wind_direction_10m_dominant,
                idx,
            )),
            sunrise,
            sunset,
            daylight_seconds: finite_non_negative(get_opt(&raw.daylight_duration, idx)),
        });
    }

    Ok(out)
}

fn parse_local_timestamp(
    text: &str,
    tz: &TimeZone,
    previous: Option<Timestamp>,
) -> Result<Timestamp, Error> {
    if let Ok(timestamp) = text.parse::<Timestamp>() {
        return Ok(timestamp);
    }

    let dt: DateTime = text.parse().map_err(|_| Error::NotUnderstood {
        what: Malformed::DateTime,
    })?;
    let ambiguous = tz.to_ambiguous_timestamp(dt);
    let earlier = ambiguous.earlier().map_err(|_| Error::NotUnderstood {
        what: Malformed::DateTime,
    })?;

    if let Some(prev) = previous
        && earlier <= prev
    {
        return ambiguous.later().map_err(|_| Error::NotUnderstood {
            what: Malformed::DateTime,
        });
    }

    if ambiguous.is_ambiguous() {
        Ok(earlier)
    } else {
        ambiguous.compatible().map_err(|_| Error::NotUnderstood {
            what: Malformed::DateTime,
        })
    }
}

fn parse_sun_event(text: &str, tz: &TimeZone) -> Option<Timestamp> {
    let trimmed = text.trim();

    if trimmed.is_empty() {
        return None;
    }

    let dt: DateTime = trimmed.parse().ok()?;

    if dt.year() < MIN_VALID_YEAR {
        return None;
    }

    tz.to_ambiguous_timestamp(dt).compatible().ok()
}

fn check_opt_len<T>(series: &Option<Vec<T>>, expected: usize) -> Result<(), Error> {
    if let Some(values) = series
        && values.len() != expected
    {
        return Err(Error::NotUnderstood {
            what: Malformed::SeriesLength,
        });
    }

    Ok(())
}

fn get_opt<T: Copy>(series: &Option<Vec<Option<T>>>, idx: usize) -> Option<T> {
    series.as_ref().and_then(|values| values[idx])
}

fn finite_required(value: Option<f32>, field: &'static str) -> Result<f32, Error> {
    match value {
        Some(number) if number.is_finite() => Ok(number),
        Some(_) => Err(Error::NotUnderstood {
            what: Malformed::NonFiniteNumber,
        }),
        None => Err(Error::NotUnderstood {
            what: Malformed::MissingField { field },
        }),
    }
}

fn finite_non_negative(value: Option<f32>) -> Option<f32> {
    value.filter(|number| number.is_finite() && *number >= 0.0)
}

fn finite_pct(value: Option<f32>) -> Option<u8> {
    value
        .filter(|number| number.is_finite())
        .map(|number| number.round().clamp(0.0, 100.0) as u8)
}

fn finite_degrees(value: Option<f32>) -> Option<u16> {
    value
        .filter(|number| number.is_finite())
        .map(|number| number.rem_euclid(360.0).round() as u16 % 360)
}

fn finite_u16(value: Option<f32>) -> Option<u16> {
    value
        .filter(|number| number.is_finite() && *number >= 0.0)
        .map(|number| number.round().clamp(0.0, f32::from(u16::MAX)) as u16)
}

fn parse_sky(code: Option<i32>) -> Sky {
    code.and_then(|value| u8::try_from(value).ok())
        .map_or(Sky::Unknown(255), Sky::from_wmo)
}

fn sanitize_label(text: &str) -> String {
    text.chars()
        .filter(|character| !character.is_control())
        .take(MAX_LABEL_LEN)
        .collect::<String>()
        .trim()
        .to_owned()
}

pub(crate) fn validate_forecast(forecast: &Forecast) -> Result<(), Malformed> {
    Coords::new(forecast.coords.latitude, forecast.coords.longitude)
        .map_err(|_| Malformed::Coordinate)?;

    if forecast.timezone.is_empty()
        || forecast.timezone.len() > MAX_TIMEZONE_LEN
        || forecast.timezone.chars().any(char::is_control)
        || !(-MAX_OFFSET_SECONDS..=MAX_OFFSET_SECONDS).contains(&forecast.utc_offset_seconds)
    {
        return Err(Malformed::TimeZone {
            name: forecast.timezone.clone(),
        });
    }

    resolve_timezone(&forecast.timezone, forecast.utc_offset_seconds).map_err(|_| {
        Malformed::TimeZone {
            name: forecast.timezone.clone(),
        }
    })?;

    if let Some(elevation) = forecast.elevation_m
        && (!elevation.is_finite() || !(MIN_ELEVATION_M..=MAX_ELEVATION_M).contains(&elevation))
    {
        return Err(Malformed::NonFiniteNumber);
    }

    if forecast.quarter_hours.len() > MAX_QUARTER_HOURS
        || forecast.hourly.len() > MAX_HOURS
        || forecast.daily.len() > MAX_DAYS
    {
        return Err(Malformed::SeriesLength);
    }

    validate_current(&forecast.current)?;

    for slot in &forecast.quarter_hours {
        if slot.span.start >= slot.span.end
            || !opt_finite(slot.temperature_c)
            || !non_neg(slot.precipitation_mm)
            || !non_neg(slot.rain_mm)
            || !non_neg(slot.snowfall_cm)
            || !opt_non_neg(slot.wind_speed_kmh)
            || !opt_non_neg(slot.wind_gusts_kmh)
        {
            return Err(Malformed::NonFiniteNumber);
        }
    }

    for point in &forecast.hourly {
        if point.span.start >= point.span.end
            || !point.temperature_c.is_finite()
            || !opt_finite(point.apparent_temperature_c)
            || !non_neg(point.precipitation_mm)
            || !non_neg(point.rain_mm)
            || !non_neg(point.snowfall_cm)
            || !non_neg(point.wind_speed_kmh)
            || !non_neg(point.wind_gusts_kmh)
            || point
                .precipitation_probability_pct
                .is_some_and(|pct| pct > 100)
            || point.wind_direction_deg.is_some_and(|deg| deg >= 360)
        {
            return Err(Malformed::NonFiniteNumber);
        }
    }

    for day in &forecast.daily {
        if !day.temp_max_c.is_finite()
            || !day.temp_min_c.is_finite()
            || !non_neg(day.precipitation_sum_mm)
            || !non_neg(day.snowfall_sum_cm)
            || !non_neg(day.wind_speed_max_kmh)
            || !non_neg(day.wind_gusts_max_kmh)
            || !opt_non_neg(day.daylight_seconds)
            || day
                .precipitation_probability_max_pct
                .is_some_and(|pct| pct > 100)
            || day
                .wind_direction_dominant_deg
                .is_some_and(|deg| deg >= 360)
        {
            return Err(Malformed::NonFiniteNumber);
        }
    }

    if let Some(air) = &forecast.air {
        validate_air(air)?;
    }

    validate_warnings(&forecast.warnings)?;

    Ok(())
}

fn validate_current(current: &Current) -> Result<(), Malformed> {
    if !current.temperature_c.is_finite()
        || !current.apparent_temperature_c.is_finite()
        || !non_neg(current.precipitation_mm)
        || !non_neg(current.rain_mm)
        || !non_neg(current.snowfall_cm)
        || !opt_non_neg(current.pressure_hpa)
        || !non_neg(current.wind_speed_kmh)
        || !non_neg(current.wind_gusts_kmh)
        || current.relative_humidity_pct.is_some_and(|pct| pct > 100)
        || current.cloud_cover_pct.is_some_and(|pct| pct > 100)
        || current.wind_direction_deg.is_some_and(|deg| deg >= 360)
    {
        return Err(Malformed::NonFiniteNumber);
    }

    Ok(())
}

fn validate_air(air: &AirQuality) -> Result<(), Malformed> {
    if air.pollen.len() > MAX_POLLEN {
        return Err(Malformed::SeriesLength);
    }

    if !opt_non_neg(air.pm2_5)
        || !opt_non_neg(air.pm10)
        || !opt_non_neg(air.ozone)
        || !opt_non_neg(air.nitrogen_dioxide)
    {
        return Err(Malformed::NonFiniteNumber);
    }

    for reading in &air.pollen {
        if !non_neg(reading.grains_per_m3) {
            return Err(Malformed::NonFiniteNumber);
        }
    }

    Ok(())
}

fn non_neg(value: f32) -> bool {
    value.is_finite() && value >= 0.0
}

fn opt_finite(value: Option<f32>) -> bool {
    value.is_none_or(f32::is_finite)
}

fn opt_non_neg(value: Option<f32>) -> bool {
    value.is_none_or(non_neg)
}
