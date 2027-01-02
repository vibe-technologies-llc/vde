use jiff::{
    Timestamp,
    civil::{Date, Time},
    tz::TimeZone,
};
use serde::{Deserialize, Serialize};

use crate::{DayForecast, Forecast, QuarterHour, Sky, parse::resolve_timezone, words};

pub const PRECIPITATION_TRACE_MM: f32 = 0.1;
pub const RAIN_LIGHT_MM_H: f32 = 1.0;
pub const RAIN_HEAVY_MM_H: f32 = 4.0;
pub const SNOW_TRACE_CM: f32 = 0.1;
pub const GALE_GUST_KMH: f32 = 62.0;
pub const WINDY_SPEED_KMH: f32 = 39.0;
pub const FROST_TEMP_C: f32 = 0.0;
pub const NOW_HORIZON_SECONDS: i64 = 12 * 3600;
pub const MORNING_START_HOUR: i8 = 6;
pub const AFTERNOON_START_HOUR: i8 = 12;
pub const EVENING_START_HOUR: i8 = 18;
pub const NIGHT_START_HOUR: i8 = 22;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum ClockFormat {
    #[default]
    TwentyFour,
    Twelve,
}

impl ClockFormat {
    pub fn format_time(self, time: Time) -> String {
        match self {
            Self::TwentyFour => format!("{:02}:{:02}", time.hour(), time.minute()),

            Self::Twelve => {
                let hour = time.hour();
                let shown = if hour % 12 == 0 { 12 } else { hour % 12 };
                let half = if hour >= 12 { "PM" } else { "AM" };

                format!("{shown}:{:02} {half}", time.minute())
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DayPartKind {
    ThisMorning,
    ThisAfternoon,
    ThisEvening,
    Tonight,
    TomorrowMorning,
    TomorrowAfternoon,
}

impl DayPartKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::ThisMorning => words::part_this_morning(),
            Self::ThisAfternoon => words::part_this_afternoon(),
            Self::ThisEvening => words::part_this_evening(),
            Self::Tonight => words::part_tonight(),
            Self::TomorrowMorning => words::part_tomorrow_morning(),
            Self::TomorrowAfternoon => words::part_tomorrow_afternoon(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct DayPartSummary {
    pub kind: DayPartKind,
    pub start: Timestamp,
    pub end: Timestamp,
    pub temperature_c: f32,
    pub sky: Sky,
    pub sentence: String,
    pub quarter_hours: Vec<QuarterHour>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PrecipKind {
    None,
    Rain,
    Snow,
    Storm,
}

#[derive(Clone, Copy, Debug)]
struct Slot {
    time: Timestamp,
    precip: PrecipKind,
    rate_mm_h: f32,
    gust_kmh: f32,
    wind_kmh: f32,
    sky: Sky,
    is_day: bool,
}

pub fn describe_now(forecast: &Forecast, now: Timestamp, clock: ClockFormat) -> String {
    let tz = timezone_of(forecast);
    let end = Timestamp::from_second(now.as_second() + NOW_HORIZON_SECONDS).unwrap_or(now);
    let slots = collect_slots(forecast, now, end);

    if slots.is_empty() {
        return describe_current_alone(forecast);
    }

    let first_precip = slots.first().map_or(PrecipKind::None, |slot| slot.precip);
    let any_precip = slots.iter().find(|slot| slot.precip != PrecipKind::None);
    let first_gale = slots.iter().find(|slot| slot.gust_kmh >= GALE_GUST_KMH);

    if first_precip == PrecipKind::None {
        if let Some(starts) = any_precip {
            let at = format_at(starts.time, &tz, clock);

            return match starts.precip {
                PrecipKind::Rain => words::sentence_dry_until_rain(&at),
                PrecipKind::Snow => words::sentence_dry_until_snow(&at),
                PrecipKind::Storm => words::sentence_dry_until_storm(&at),
                PrecipKind::None => unreachable!(),
            };
        }

        if let Some(gale) = first_gale {
            if gale.time.as_second() <= now.as_second() + 900 {
                if let Some(ends) = gale_end(&slots) {
                    return words::sentence_gale_until_dry(format_at(ends, &tz, clock));
                }

                return words::sentence_gale().to_owned();
            }

            return words::sentence_gale_from(format_at(gale.time, &tz, clock));
        }

        return describe_dry_sky(
            forecast.current.sky,
            forecast.current.is_day,
            forecast.current.wind_speed_kmh,
        );
    }

    if is_intermittent(&slots) {
        return match dominant_precip(&slots) {
            PrecipKind::Snow => words::sentence_snow_on_and_off().to_owned(),
            _ => words::sentence_rain_on_and_off().to_owned(),
        };
    }

    if let Some(dry_at) = precipitation_end(&slots) {
        let at = format_at(dry_at, &tz, clock);

        return match first_precip {
            PrecipKind::Snow => words::sentence_snow_until_dry(&at),
            PrecipKind::Storm => words::sentence_storm_until_dry(&at),
            _ => words::sentence_rain_until_dry(&at),
        };
    }

    if let Some(gale) = first_gale {
        let at = format_at(gale.time, &tz, clock);

        return match first_precip {
            PrecipKind::Snow => words::sentence_snow_gale_from(&at),
            _ => words::sentence_rain_gale_from(&at),
        };
    }

    describe_steady_precip(first_precip, max_rate(&slots))
}

pub fn describe_part(
    forecast: &Forecast,
    start: Timestamp,
    end: Timestamp,
    clock: ClockFormat,
) -> String {
    let tz = timezone_of(forecast);
    let slots = collect_slots(forecast, start, end);

    if slots.is_empty() {
        return describe_current_alone(forecast);
    }

    let first_precip = slots[0].precip;
    let first_wet = slots.iter().find(|slot| slot.precip != PrecipKind::None);
    let first_gale = slots.iter().find(|slot| slot.gust_kmh >= GALE_GUST_KMH);

    if let Some(gale) = first_gale {
        let gale_starts_here = gale.time.as_second() > start.as_second() + 900;

        if first_precip != PrecipKind::None && gale_starts_here {
            let at = format_at(gale.time, &tz, clock);

            return match first_precip {
                PrecipKind::Snow => words::sentence_snow_gale_from(&at),
                _ => words::sentence_rain_gale_from(&at),
            };
        }

        if !gale_starts_here && let Some(ends) = gale_end(&slots) {
            return words::sentence_gale_until_dry(format_at(ends, &tz, clock));
        }

        if first_wet.is_none() {
            return if gale_starts_here {
                words::sentence_gale_from(format_at(gale.time, &tz, clock))
            } else {
                words::sentence_gale().to_owned()
            };
        }
    }

    if first_precip == PrecipKind::None {
        if let Some(starts) = first_wet {
            let at = format_at(starts.time, &tz, clock);

            return match starts.precip {
                PrecipKind::Rain => words::sentence_rain_from(&at),
                PrecipKind::Snow => words::sentence_snow_from(&at),
                PrecipKind::Storm => words::sentence_storm_from(&at),
                PrecipKind::None => unreachable!(),
            };
        }

        let max_wind = slots
            .iter()
            .map(|slot| slot.wind_kmh)
            .fold(0.0_f32, f32::max);
        let dominant_sky = representative_sky(&slots);
        let is_day = slots.iter().any(|slot| slot.is_day);

        return describe_dry_sky(dominant_sky, is_day, max_wind);
    }

    if is_intermittent(&slots) {
        return match dominant_precip(&slots) {
            PrecipKind::Snow => words::sentence_snow_on_and_off().to_owned(),
            _ => words::sentence_rain_on_and_off().to_owned(),
        };
    }

    if let Some(dry_at) = precipitation_end(&slots) {
        let at = format_at(dry_at, &tz, clock);

        return match first_precip {
            PrecipKind::Snow => words::sentence_snow_until_dry(&at),
            PrecipKind::Storm => words::sentence_storm_until_dry(&at),
            _ => words::sentence_rain_until_dry(&at),
        };
    }

    describe_steady_precip(first_precip, max_rate(&slots))
}

pub fn describe_day(forecast: &Forecast, day: &DayForecast, _clock: ClockFormat) -> String {
    let tz = timezone_of(forecast);
    let hours: Vec<_> = forecast
        .hourly
        .iter()
        .filter(|point| tz.to_datetime(point.time).date() == day.date)
        .collect();

    if !hours.is_empty() {
        let slots: Vec<Slot> = hours.iter().map(|point| slot_from_hour(point)).collect();
        let wet_count = slots
            .iter()
            .filter(|slot| slot.precip != PrecipKind::None)
            .count();

        if wet_count > 0 {
            let kind = dominant_precip(&slots);
            let morning_wet = hours_in_range(&hours, &tz, 6, 12)
                .iter()
                .any(|point| precip_of_hour(point) != PrecipKind::None);
            let afternoon_wet = hours_in_range(&hours, &tz, 12, 18)
                .iter()
                .any(|point| precip_of_hour(point) != PrecipKind::None);
            let evening_wet = hours_in_range(&hours, &tz, 18, 24)
                .iter()
                .any(|point| precip_of_hour(point) != PrecipKind::None);

            if !morning_wet && afternoon_wet && evening_wet {
                return match kind {
                    PrecipKind::Snow => words::sentence_snow_from_noon().to_owned(),
                    _ => words::sentence_rain_from_noon().to_owned(),
                };
            }

            if wet_count * 2 >= slots.len() {
                if is_intermittent(&slots) {
                    return match kind {
                        PrecipKind::Snow => words::sentence_snow_on_and_off_all_day().to_owned(),
                        _ => words::sentence_rain_on_and_off_all_day().to_owned(),
                    };
                }

                return match kind {
                    PrecipKind::Snow => words::sentence_snow_all_day().to_owned(),
                    _ => words::sentence_rain_all_day().to_owned(),
                };
            }

            if morning_wet && !afternoon_wet && !evening_wet {
                return match kind {
                    PrecipKind::Snow => words::sentence_snow_in_the_morning().to_owned(),
                    _ => words::sentence_rain_in_the_morning().to_owned(),
                };
            }

            if !morning_wet && afternoon_wet && !evening_wet {
                return match kind {
                    PrecipKind::Snow => words::sentence_snow_in_the_afternoon().to_owned(),
                    _ => words::sentence_rain_in_the_afternoon().to_owned(),
                };
            }

            if !morning_wet && !afternoon_wet && evening_wet {
                return match kind {
                    PrecipKind::Snow => words::sentence_snow_in_the_evening().to_owned(),
                    _ => words::sentence_rain_in_the_evening().to_owned(),
                };
            }

            return match kind {
                PrecipKind::Snow => words::sentence_snow_on_and_off_all_day().to_owned(),
                _ => words::sentence_rain_on_and_off_all_day().to_owned(),
            };
        }

        let morning_frost = hours_in_range(&hours, &tz, 5, 10)
            .iter()
            .any(|point| point.temperature_c <= FROST_TEMP_C);

        if morning_frost && day.sky.is_clear() {
            return words::sentence_sunny_frost_morning().to_owned();
        }
    }

    if day.snowfall_sum_cm >= SNOW_TRACE_CM {
        return words::sentence_snow_all_day().to_owned();
    }

    if day.precipitation_sum_mm >= PRECIPITATION_TRACE_MM {
        return words::sentence_rain_on_and_off_all_day().to_owned();
    }

    if day.wind_gusts_max_kmh >= GALE_GUST_KMH {
        return words::sentence_gale().to_owned();
    }

    if day.temp_min_c <= FROST_TEMP_C && day.sky.is_clear() {
        return words::sentence_sunny_frost_morning().to_owned();
    }

    if matches!(day.sky, Sky::PartlyCloudy | Sky::MainlyClear) {
        return words::sentence_dry_some_sun().to_owned();
    }

    describe_dry_sky(day.sky, true, day.wind_speed_max_kmh)
}

pub fn day_parts(forecast: &Forecast, now: Timestamp, clock: ClockFormat) -> Vec<DayPartSummary> {
    let tz = timezone_of(forecast);
    let local = tz.to_datetime(now);
    let today = local.date();
    let Ok(tomorrow) = today.tomorrow() else {
        return Vec::new();
    };
    let hour = local.hour();

    let windows: Vec<(DayPartKind, Date, i8, Date, i8)> = if hour < AFTERNOON_START_HOUR {
        vec![
            (
                DayPartKind::ThisMorning,
                today,
                hour.max(MORNING_START_HOUR),
                today,
                AFTERNOON_START_HOUR,
            ),
            (
                DayPartKind::ThisAfternoon,
                today,
                AFTERNOON_START_HOUR,
                today,
                EVENING_START_HOUR,
            ),
            (
                DayPartKind::ThisEvening,
                today,
                EVENING_START_HOUR,
                today,
                NIGHT_START_HOUR,
            ),
            (
                DayPartKind::Tonight,
                today,
                NIGHT_START_HOUR,
                tomorrow,
                MORNING_START_HOUR,
            ),
        ]
    } else if hour < EVENING_START_HOUR {
        vec![
            (
                DayPartKind::ThisAfternoon,
                today,
                hour,
                today,
                EVENING_START_HOUR,
            ),
            (
                DayPartKind::ThisEvening,
                today,
                EVENING_START_HOUR,
                today,
                NIGHT_START_HOUR,
            ),
            (
                DayPartKind::Tonight,
                today,
                NIGHT_START_HOUR,
                tomorrow,
                MORNING_START_HOUR,
            ),
            (
                DayPartKind::TomorrowMorning,
                tomorrow,
                MORNING_START_HOUR,
                tomorrow,
                AFTERNOON_START_HOUR,
            ),
        ]
    } else if hour < NIGHT_START_HOUR {
        vec![
            (
                DayPartKind::ThisEvening,
                today,
                hour,
                today,
                NIGHT_START_HOUR,
            ),
            (
                DayPartKind::Tonight,
                today,
                NIGHT_START_HOUR,
                tomorrow,
                MORNING_START_HOUR,
            ),
            (
                DayPartKind::TomorrowMorning,
                tomorrow,
                MORNING_START_HOUR,
                tomorrow,
                AFTERNOON_START_HOUR,
            ),
            (
                DayPartKind::TomorrowAfternoon,
                tomorrow,
                AFTERNOON_START_HOUR,
                tomorrow,
                EVENING_START_HOUR,
            ),
        ]
    } else {
        vec![
            (
                DayPartKind::Tonight,
                today,
                hour,
                tomorrow,
                MORNING_START_HOUR,
            ),
            (
                DayPartKind::TomorrowMorning,
                tomorrow,
                MORNING_START_HOUR,
                tomorrow,
                AFTERNOON_START_HOUR,
            ),
            (
                DayPartKind::TomorrowAfternoon,
                tomorrow,
                AFTERNOON_START_HOUR,
                tomorrow,
                EVENING_START_HOUR,
            ),
        ]
    };

    let mut summaries = Vec::new();

    for (kind, start_date, start_hour, end_date, end_hour) in windows {
        let Some(start) = local_hour(start_date, start_hour, &tz) else {
            continue;
        };
        let Some(end) = local_hour(end_date, end_hour, &tz) else {
            continue;
        };

        if end <= start {
            continue;
        }

        let start = if start < now { now } else { start };
        let slots = collect_slots(forecast, start, end);

        if slots.is_empty() {
            continue;
        }

        let temperature_c = forecast
            .hourly
            .iter()
            .filter(|point| point.time >= start && point.time < end)
            .map(|point| point.temperature_c)
            .next()
            .unwrap_or(forecast.current.temperature_c);
        let sky = representative_sky(&slots);
        let sentence = describe_part(forecast, start, end, clock);
        let quarter_hours = forecast
            .quarter_hours
            .iter()
            .filter(|slot| slot.time >= start && slot.time < end)
            .cloned()
            .collect();

        summaries.push(DayPartSummary {
            kind,
            start,
            end,
            temperature_c,
            sky,
            sentence,
            quarter_hours,
        });
    }

    summaries
}

fn timezone_of(forecast: &Forecast) -> TimeZone {
    resolve_timezone(&forecast.timezone, forecast.utc_offset_seconds).unwrap_or(TimeZone::UTC)
}

fn local_hour(date: Date, hour: i8, tz: &TimeZone) -> Option<Timestamp> {
    let dt = date.at(hour, 0, 0, 0);

    tz.to_ambiguous_timestamp(dt).compatible().ok()
}

fn format_at(timestamp: Timestamp, tz: &TimeZone, clock: ClockFormat) -> String {
    let time = tz.to_datetime(timestamp).time();

    clock.format_time(time)
}

fn collect_slots(forecast: &Forecast, start: Timestamp, end: Timestamp) -> Vec<Slot> {
    let start_sec = start.as_second() - 899;
    let end_sec = end.as_second();

    let mut slots: Vec<Slot> = forecast
        .quarter_hours
        .iter()
        .filter(|slot| {
            let sec = slot.time.as_second();

            sec >= start_sec && sec < end_sec
        })
        .map(|slot| Slot {
            time: slot.time,
            precip: precip_of_quarter(slot),
            rate_mm_h: slot.precipitation_mm * 4.0,
            gust_kmh: slot.wind_gusts_kmh.unwrap_or(0.0),
            wind_kmh: 0.0,
            sky: slot.sky.unwrap_or(forecast.current.sky),
            is_day: forecast.current.is_day,
        })
        .collect();

    let covered_until = slots.last().map_or(start_sec, |slot| slot.time.as_second());

    for point in &forecast.hourly {
        let sec = point.time.as_second();

        if sec > covered_until && sec < end_sec && sec >= start.as_second() - 3599 {
            slots.push(slot_from_hour(point));
        }
    }

    slots
}

fn slot_from_hour(point: &crate::HourPoint) -> Slot {
    Slot {
        time: point.time,
        precip: precip_of_hour(point),
        rate_mm_h: point.precipitation_mm,
        gust_kmh: point.wind_gusts_kmh,
        wind_kmh: point.wind_speed_kmh,
        sky: point.sky,
        is_day: point.is_day,
    }
}

fn precip_of_quarter(slot: &QuarterHour) -> PrecipKind {
    if slot.sky.is_some_and(Sky::is_storm) {
        PrecipKind::Storm
    } else if slot.snowfall_cm >= SNOW_TRACE_CM || slot.sky.is_some_and(Sky::is_snow) {
        PrecipKind::Snow
    } else if slot.precipitation_mm >= PRECIPITATION_TRACE_MM
        || slot.rain_mm >= PRECIPITATION_TRACE_MM
        || slot.sky.is_some_and(Sky::is_rain)
    {
        PrecipKind::Rain
    } else {
        PrecipKind::None
    }
}

fn precip_of_hour(point: &crate::HourPoint) -> PrecipKind {
    if point.sky.is_storm() {
        PrecipKind::Storm
    } else if point.snowfall_cm >= SNOW_TRACE_CM || point.sky.is_snow() {
        PrecipKind::Snow
    } else if point.precipitation_mm >= PRECIPITATION_TRACE_MM
        || point.rain_mm >= PRECIPITATION_TRACE_MM
        || point.sky.is_rain()
    {
        PrecipKind::Rain
    } else {
        PrecipKind::None
    }
}

fn is_intermittent(slots: &[Slot]) -> bool {
    let mut transitions = 0;
    let mut was_wet = slots
        .first()
        .is_some_and(|slot| slot.precip != PrecipKind::None);

    for slot in slots.iter().skip(1) {
        let wet = slot.precip != PrecipKind::None;

        if wet != was_wet {
            transitions += 1;
            was_wet = wet;
        }
    }

    transitions >= 3
}

fn precipitation_end(slots: &[Slot]) -> Option<Timestamp> {
    let mut dry_run = 0_usize;
    let mut dry_start = None;

    for slot in slots.iter().skip(1) {
        if slot.precip == PrecipKind::None {
            if dry_start.is_none() {
                dry_start = Some(slot.time);
            }

            dry_run += 1;

            if dry_run >= 2 {
                return dry_start;
            }
        } else {
            dry_run = 0;
            dry_start = None;
        }
    }

    dry_start
}

fn gale_end(slots: &[Slot]) -> Option<Timestamp> {
    slots
        .iter()
        .skip(1)
        .find(|slot| slot.gust_kmh < GALE_GUST_KMH)
        .map(|slot| slot.time)
}

fn dominant_precip(slots: &[Slot]) -> PrecipKind {
    let mut snow = 0_usize;
    let mut storm = 0_usize;
    let mut rain = 0_usize;

    for slot in slots {
        match slot.precip {
            PrecipKind::Storm => storm += 1,
            PrecipKind::Snow => snow += 1,
            PrecipKind::Rain => rain += 1,
            PrecipKind::None => {}
        }
    }

    if storm > 0 {
        PrecipKind::Storm
    } else if snow >= rain && snow > 0 {
        PrecipKind::Snow
    } else if rain > 0 {
        PrecipKind::Rain
    } else {
        PrecipKind::None
    }
}

fn max_rate(slots: &[Slot]) -> f32 {
    slots
        .iter()
        .map(|slot| slot.rate_mm_h)
        .fold(0.0_f32, f32::max)
}

fn describe_steady_precip(kind: PrecipKind, rate_mm_h: f32) -> String {
    match kind {
        PrecipKind::Storm => words::sky_thunderstorm().to_owned(),
        PrecipKind::Snow => words::sky_snow().to_owned(),
        PrecipKind::Rain if rate_mm_h >= RAIN_HEAVY_MM_H => words::sky_heavy_rain().to_owned(),

        PrecipKind::Rain if rate_mm_h > 0.0 && rate_mm_h < RAIN_LIGHT_MM_H => {
            words::sky_light_rain().to_owned()
        }

        PrecipKind::Rain => words::sky_rain().to_owned(),
        PrecipKind::None => words::sky_clear().to_owned(),
    }
}

fn describe_dry_sky(sky: Sky, is_day: bool, wind_speed_kmh: f32) -> String {
    if wind_speed_kmh >= GALE_GUST_KMH {
        return words::sentence_gale().to_owned();
    }

    if wind_speed_kmh >= WINDY_SPEED_KMH {
        return words::sentence_windy().to_owned();
    }

    if sky.is_fog() {
        return words::sky_fog().to_owned();
    }

    sky.name(is_day).to_owned()
}

fn describe_current_alone(forecast: &Forecast) -> String {
    if forecast.current.wind_gusts_kmh >= GALE_GUST_KMH {
        return words::sentence_gale().to_owned();
    }

    describe_dry_sky(
        forecast.current.sky,
        forecast.current.is_day,
        forecast.current.wind_speed_kmh,
    )
}

fn representative_sky(slots: &[Slot]) -> Sky {
    if let Some(storm) = slots.iter().find(|slot| slot.sky.is_storm()) {
        return storm.sky;
    }

    if let Some(snow) = slots.iter().find(|slot| slot.sky.is_snow()) {
        return snow.sky;
    }

    if let Some(rain) = slots.iter().find(|slot| slot.sky.is_rain()) {
        return rain.sky;
    }

    if let Some(fog) = slots.iter().find(|slot| slot.sky.is_fog()) {
        return fog.sky;
    }

    slots
        .get(slots.len() / 2)
        .map_or(Sky::Clear, |slot| slot.sky)
}

fn hours_in_range<'a>(
    hours: &[&'a crate::HourPoint],
    tz: &TimeZone,
    start_hour: i8,
    end_hour: i8,
) -> Vec<&'a crate::HourPoint> {
    hours
        .iter()
        .copied()
        .filter(|point| {
            let hour = tz.to_datetime(point.time).hour();

            hour >= start_hour && hour < end_hour
        })
        .collect()
}
