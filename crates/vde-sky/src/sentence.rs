use jiff::{
    Timestamp,
    civil::{Date, Time},
    tz::TimeZone,
};
use serde::{Deserialize, Serialize};

use crate::{
    DayForecast, Forecast, HOUR_SECONDS, HourPoint, QuarterHour, Sky, Span,
    parse::resolve_timezone, words,
};

pub const PRECIPITATION_TRACE_MM: f32 = 0.1;
pub const RAIN_LIGHT_MM_H: f32 = 1.0;
pub const RAIN_HEAVY_MM_H: f32 = 4.0;
pub const SNOW_TRACE_CM: f32 = 0.1;
pub const DAY_PRECIP_MIN_MM: f32 = 0.5;
pub const DAY_SNOW_MIN_CM: f32 = 0.3;
pub const HOUR_WET_MIN_MM: f32 = 0.2;
pub const HOUR_WET_PROBABILITY_PCT: u8 = 30;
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
    Sleet,
    Storm,
}

impl PrecipKind {
    fn lower(self) -> &'static str {
        match self {
            Self::Rain => words::precip_rain(),
            Self::Snow => words::precip_snow(),
            Self::Sleet => words::precip_sleet(),
            Self::Storm => words::precip_storms(),
            Self::None => "",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Rain => words::precip_title_rain(),
            Self::Snow => words::precip_title_snow(),
            Self::Sleet => words::precip_title_sleet(),
            Self::Storm => words::precip_title_storms(),
            Self::None => "",
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Slot {
    span: Span,
    precip: PrecipKind,
    rate_mm_h: f32,
    gust_kmh: f32,
    wind_kmh: f32,
    sky: Sky,
    is_day: bool,
}

pub fn describe_now(forecast: &Forecast, now: Timestamp, clock: ClockFormat) -> String {
    let tz = timezone_of(forecast);
    let end =
        Timestamp::from_second(now.as_second().saturating_add(NOW_HORIZON_SECONDS)).unwrap_or(now);

    let slots = collect_slots(forecast, now, end, &tz);

    if slots.is_empty() {
        return describe_current_alone(forecast);
    }

    describe_window(&slots, &tz, clock, true)
}

pub fn describe_part(
    forecast: &Forecast,
    start: Timestamp,
    end: Timestamp,
    clock: ClockFormat,
) -> String {
    let tz = timezone_of(forecast);
    let slots = collect_slots(forecast, start, end, &tz);

    if slots.is_empty() {
        return describe_current_alone(forecast);
    }

    describe_window(&slots, &tz, clock, false)
}

fn describe_window(
    slots: &[Slot],
    tz: &TimeZone,
    clock: ClockFormat,
    say_dry_until: bool,
) -> String {
    let first_precip = slots[0].precip;
    let first_wet = slots.iter().find(|slot| slot.precip != PrecipKind::None);
    let gale_active = slots[0].gust_kmh >= GALE_GUST_KMH;
    let first_gale = slots.iter().find(|slot| slot.gust_kmh >= GALE_GUST_KMH);

    if gale_active {
        if let Some(gale_ends_idx) = slots.iter().position(|slot| slot.gust_kmh < GALE_GUST_KMH) {
            let gale_end_time = format_at(slots[gale_ends_idx].span.start, tz, clock);
            let wet_during = dominant_precip(&slots[..gale_ends_idx]);
            let wet_after = dominant_precip(&slots[gale_ends_idx..]);

            return match (wet_during, wet_after) {
                (PrecipKind::None, PrecipKind::None) => words::sentence_gale_until(gale_end_time),

                (PrecipKind::None, _) => {
                    describe_what_follows_a_gale(&slots[gale_ends_idx..], tz, clock)
                }

                (during, PrecipKind::None) => {
                    words::sentence_and_gale_until_dry(during.title(), gale_end_time)
                }

                (during, _) => words::sentence_with_gale_until(
                    describe_steady_precip(during, max_rate(slots)),
                    gale_end_time,
                ),
            };
        }

        if first_precip == PrecipKind::None {
            if let Some(starts) = first_wet {
                let at = format_at(starts.span.start, tz, clock);

                return if say_dry_until {
                    words::sentence_dry_until_and_gale(starts.precip.lower(), at)
                } else {
                    words::sentence_and_gale_from(starts.precip.title(), at)
                };
            }

            return words::sentence_gale().to_owned();
        }

        if let Some(dry_at) = precipitation_end(slots) {
            return words::sentence_with_gale(words::sentence_until_dry(
                first_precip.title(),
                format_at(dry_at, tz, clock),
            ));
        }

        return words::sentence_and_gale(dominant_precip(slots).title());
    }

    if first_precip == PrecipKind::None {
        if let Some(starts) = first_wet {
            let start_time = format_at(starts.span.start, tz, clock);

            if let Some(gale) = first_gale {
                let gale_time = format_at(gale.span.start, tz, clock);

                if gale.span.start == starts.span.start {
                    return if say_dry_until {
                        words::sentence_dry_until_and_gale(starts.precip.lower(), start_time)
                    } else {
                        words::sentence_and_gale_from(starts.precip.title(), start_time)
                    };
                }

                let base = if say_dry_until {
                    words::sentence_dry_until(starts.precip.lower(), start_time)
                } else {
                    words::sentence_from(starts.precip.title(), start_time)
                };

                return words::sentence_with_gale_from(base, gale_time);
            }

            return if say_dry_until {
                words::sentence_dry_until(starts.precip.lower(), start_time)
            } else {
                words::sentence_from(starts.precip.title(), start_time)
            };
        }

        if let Some(gale) = first_gale {
            return words::sentence_gale_from(format_at(gale.span.start, tz, clock));
        }

        let max_wind = slots
            .iter()
            .map(|slot| slot.wind_kmh)
            .fold(0.0_f32, f32::max);
        let dominant_sky = representative_sky(slots);
        let lit = slots.iter().filter(|slot| slot.is_day).count();
        let is_day = if say_dry_until {
            slots[0].is_day
        } else {
            2 * lit >= slots.len()
        };

        return describe_dry_sky(dominant_sky, is_day, max_wind);
    }

    let base = if is_intermittent(slots) {
        words::sentence_on_and_off(dominant_precip(slots).title())
    } else if let Some(dry_at) = precipitation_end(slots) {
        words::sentence_until_dry(first_precip.title(), format_at(dry_at, tz, clock))
    } else {
        describe_steady_precip(dominant_precip(slots), max_rate(slots))
    };

    if let Some(gale) = first_gale {
        return words::sentence_with_gale_from(base, format_at(gale.span.start, tz, clock));
    }

    base
}

fn describe_what_follows_a_gale(after: &[Slot], tz: &TimeZone, clock: ClockFormat) -> String {
    let calm = after[0].span.start;
    let until = format_at(calm, tz, clock);

    let Some(wet) = after.iter().find(|slot| slot.precip != PrecipKind::None) else {
        return words::sentence_gale_until(until);
    };

    if wet.span.start.as_second() - calm.as_second() < HOUR_SECONDS {
        words::sentence_gale_until_then(wet.precip.lower(), until)
    } else {
        words::sentence_gale_until_and_from(
            format_at(wet.span.start, tz, clock),
            wet.precip.lower(),
            until,
        )
    }
}

pub fn describe_day(forecast: &Forecast, day: &DayForecast, _clock: ClockFormat) -> String {
    let tz = timezone_of(forecast);
    let hours: Vec<_> = forecast
        .hourly
        .iter()
        .filter(|point| tz.to_datetime(point.span.start).date() == day.date)
        .collect();
    let has_daylight = day.daylight_seconds.is_none_or(|secs| secs > 0.0)
        && (hours.is_empty() || hours.iter().any(|point| point.is_day));

    let max_gust = hours
        .iter()
        .map(|point| point.wind_gusts_kmh)
        .fold(day.wind_gusts_max_kmh, f32::max);
    let has_gale = max_gust >= GALE_GUST_KMH;

    let base = if !hours.is_empty() {
        describe_day_from_hours(&hours, day, &tz, has_daylight)
    } else {
        describe_day_from_aggregates(day, has_daylight)
    };

    if has_gale && base != words::sentence_gale() {
        words::sentence_with_gale(base)
    } else {
        base
    }
}

fn describe_day_from_hours(
    hours: &[&HourPoint],
    day: &DayForecast,
    tz: &TimeZone,
    has_daylight: bool,
) -> String {
    let slots: Vec<Slot> = hours
        .iter()
        .map(|point| slot_from_hour_for_day(point))
        .collect();
    let total_precip: f32 = hours.iter().map(|point| point.precipitation_mm).sum();
    let total_snow: f32 = hours.iter().map(|point| point.snowfall_cm).sum();
    let has_storm = slots.iter().any(|slot| slot.precip == PrecipKind::Storm);
    let wet_count = slots
        .iter()
        .filter(|slot| slot.precip != PrecipKind::None)
        .count();

    let is_significant = has_storm
        || total_precip >= DAY_PRECIP_MIN_MM
        || total_snow >= DAY_SNOW_MIN_CM
        || day.precipitation_sum_mm >= DAY_PRECIP_MIN_MM
        || day.snowfall_sum_cm >= DAY_SNOW_MIN_CM;

    if wet_count > 0 && is_significant {
        let kind = dominant_precip_day(&slots, hours);
        let night_wet = bucket_wet(hours, tz, 0, 6);
        let morning_wet = bucket_wet(hours, tz, 6, 12);
        let afternoon_wet = bucket_wet(hours, tz, 12, 18);
        let evening_wet = bucket_wet(hours, tz, 18, 24);

        return match (night_wet, morning_wet, afternoon_wet, evening_wet) {
            (true, false, false, false) => words::sentence_in_the_night(kind.title()),
            (false, true, false, false) => words::sentence_in_the_morning(kind.title()),
            (false, false, true, false) => words::sentence_in_the_afternoon(kind.title()),
            (_, false, false, true) => words::sentence_in_the_evening(kind.title()),
            (true, true, false, false) => words::sentence_until_noon(kind.title()),
            (_, true, true, false) => words::sentence_until_the_evening(kind.title()),
            (false, false, true, true) => words::sentence_from_noon(kind.title()),

            _ => {
                if wet_count * 2 >= slots.len() && !is_intermittent(&slots) {
                    if kind == PrecipKind::Storm {
                        kind.title().to_owned()
                    } else {
                        words::sentence_all_day(kind.title())
                    }
                } else {
                    words::sentence_on_and_off_all_day(kind.title())
                }
            }
        };
    }

    let morning_frost = hours_in_range(hours, tz, 5, 10)
        .iter()
        .any(|point| point.temperature_c <= FROST_TEMP_C);

    if morning_frost && day.sky.is_clear() {
        return if has_daylight {
            words::sentence_sunny_frost_morning().to_owned()
        } else {
            words::sentence_clear_frost_morning().to_owned()
        };
    }

    describe_dry_day(day, has_daylight)
}

fn describe_day_from_aggregates(day: &DayForecast, has_daylight: bool) -> String {
    if day.sky.is_storm() {
        return PrecipKind::Storm.title().to_owned();
    }

    let has_snow = day.snowfall_sum_cm >= DAY_SNOW_MIN_CM;
    let has_rain = day.precipitation_sum_mm >= DAY_PRECIP_MIN_MM;

    if has_snow && has_rain && day.precipitation_sum_mm > day.snowfall_sum_cm * 2.0 {
        return words::sentence_all_day(PrecipKind::Sleet.title());
    }

    if has_snow {
        return words::sentence_all_day(PrecipKind::Snow.title());
    }

    if has_rain {
        return words::sentence_on_and_off_all_day(PrecipKind::Rain.title());
    }

    if day.temp_min_c <= FROST_TEMP_C && day.sky.is_clear() {
        return if has_daylight {
            words::sentence_sunny_frost_morning().to_owned()
        } else {
            words::sentence_clear_frost_morning().to_owned()
        };
    }

    describe_dry_day(day, has_daylight)
}

fn describe_dry_day(day: &DayForecast, has_daylight: bool) -> String {
    if day.wind_gusts_max_kmh >= GALE_GUST_KMH {
        return words::sentence_gale().to_owned();
    }

    if matches!(day.sky, Sky::PartlyCloudy | Sky::MainlyClear) && has_daylight {
        return words::sentence_dry_some_sun().to_owned();
    }

    describe_dry_sky(day.sky, has_daylight, day.wind_speed_max_kmh)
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
        let slots = collect_slots(forecast, start, end, &tz);

        if slots.is_empty() {
            continue;
        }

        let temperature_c = forecast
            .hourly
            .iter()
            .filter(|point| point.span.overlaps(start, end))
            .map(|point| point.temperature_c)
            .next()
            .unwrap_or(forecast.current.temperature_c);
        let sky = representative_sky(&slots);
        let sentence = describe_window(&slots, &tz, clock, false);
        let quarter_hours = forecast
            .quarter_hours
            .iter()
            .filter(|slot| slot.span.overlaps(start, end))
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

fn collect_slots(
    forecast: &Forecast,
    start: Timestamp,
    end: Timestamp,
    tz: &TimeZone,
) -> Vec<Slot> {
    let mut slots: Vec<Slot> = forecast
        .quarter_hours
        .iter()
        .filter(|slot| slot.span.overlaps(start, end))
        .map(|slot| {
            let clamped = Span {
                start: slot.span.start.max(start),
                end: slot.span.end.min(end),
            };
            let enclosing = enclosing_hour(forecast, slot.span);

            let is_day = slot
                .is_day
                .or_else(|| enclosing.map(|hour| hour.is_day))
                .or_else(|| infer_is_day_from_sun(forecast, clamped.start, tz))
                .unwrap_or(false);
            let wind_kmh = slot
                .wind_speed_kmh
                .or_else(|| enclosing.map(|hour| hour.wind_speed_kmh))
                .unwrap_or(0.0);
            let gust_kmh = slot
                .wind_gusts_kmh
                .or_else(|| enclosing.map(|hour| hour.wind_gusts_kmh))
                .unwrap_or(0.0);
            let sky = slot
                .sky
                .or_else(|| enclosing.map(|hour| hour.sky))
                .unwrap_or(forecast.current.sky);

            Slot {
                span: clamped,
                precip: precip_of_quarter(slot),
                rate_mm_h: slot.precipitation_mm * 4.0,
                gust_kmh,
                wind_kmh,
                sky,
                is_day,
            }
        })
        .collect();

    let covered_until = slots.last().map_or(start, |slot| slot.span.end);

    for point in &forecast.hourly {
        if point.span.end > covered_until && point.span.start < end {
            let clamped = Span {
                start: point.span.start.max(covered_until),
                end: point.span.end.min(end),
            };

            if clamped.start < clamped.end {
                slots.push(Slot {
                    span: clamped,
                    precip: precip_of_hour(point),
                    rate_mm_h: point.precipitation_mm,
                    gust_kmh: point.wind_gusts_kmh,
                    wind_kmh: point.wind_speed_kmh,
                    sky: point.sky,
                    is_day: point.is_day,
                });
            }
        }
    }

    slots
}

fn enclosing_hour(forecast: &Forecast, span: Span) -> Option<&HourPoint> {
    forecast
        .hourly
        .iter()
        .find(|hour| hour.span.overlaps(span.start, span.end))
}

fn infer_is_day_from_sun(forecast: &Forecast, at: Timestamp, tz: &TimeZone) -> Option<bool> {
    let date = tz.to_datetime(at).date();
    let day = forecast.daily.iter().find(|day| day.date == date)?;

    if let (Some(sunrise), Some(sunset)) = (day.sunrise, day.sunset) {
        return Some(at >= sunrise && at < sunset);
    }

    day.daylight_seconds.map(|secs| secs >= 43_200.0)
}

fn slot_from_hour_for_day(point: &HourPoint) -> Slot {
    let precip = precip_of_hour_for_day(point);

    Slot {
        span: point.span,
        precip,
        rate_mm_h: point.precipitation_mm,
        gust_kmh: point.wind_gusts_kmh,
        wind_kmh: point.wind_speed_kmh,
        sky: point.sky,
        is_day: point.is_day,
    }
}

fn precip_of_quarter(slot: &QuarterHour) -> PrecipKind {
    if slot.sky.is_some_and(Sky::is_storm) {
        return PrecipKind::Storm;
    }

    let snow = slot.snowfall_cm >= SNOW_TRACE_CM || slot.sky.is_some_and(Sky::is_snow);
    let rain = slot.rain_mm >= PRECIPITATION_TRACE_MM
        || (slot.precipitation_mm >= PRECIPITATION_TRACE_MM && !snow)
        || slot.sky.is_some_and(Sky::is_rain);

    match (rain, snow) {
        (true, true) => PrecipKind::Sleet,
        (false, true) => PrecipKind::Snow,
        (true, false) => PrecipKind::Rain,
        (false, false) => PrecipKind::None,
    }
}

fn precip_of_hour(point: &HourPoint) -> PrecipKind {
    if point.sky.is_storm() {
        return PrecipKind::Storm;
    }

    let snow = point.snowfall_cm >= SNOW_TRACE_CM || point.sky.is_snow();
    let rain = point.rain_mm >= PRECIPITATION_TRACE_MM
        || (point.precipitation_mm >= PRECIPITATION_TRACE_MM && !snow)
        || point.sky.is_rain();

    match (rain, snow) {
        (true, true) => PrecipKind::Sleet,
        (false, true) => PrecipKind::Snow,
        (true, false) => PrecipKind::Rain,
        (false, false) => PrecipKind::None,
    }
}

fn precip_of_hour_for_day(point: &HourPoint) -> PrecipKind {
    if point.sky.is_storm() {
        return PrecipKind::Storm;
    }

    let probable = point
        .precipitation_probability_pct
        .is_none_or(|pct| pct >= HOUR_WET_PROBABILITY_PCT);
    let strong_amount =
        point.precipitation_mm >= DAY_PRECIP_MIN_MM || point.snowfall_cm >= DAY_SNOW_MIN_CM;

    if !probable && !strong_amount {
        return PrecipKind::None;
    }

    let snow = point.snowfall_cm >= SNOW_TRACE_CM || point.sky.is_snow();
    let rain = point.rain_mm >= HOUR_WET_MIN_MM
        || (point.precipitation_mm >= HOUR_WET_MIN_MM && !snow)
        || point.sky.is_rain();

    match (rain, snow) {
        (true, true) => PrecipKind::Sleet,
        (false, true) => PrecipKind::Snow,
        (true, false) => PrecipKind::Rain,
        (false, false) => PrecipKind::None,
    }
}

fn bucket_wet(hours: &[&HourPoint], tz: &TimeZone, start_hour: i8, end_hour: i8) -> bool {
    hours_in_range(hours, tz, start_hour, end_hour)
        .iter()
        .any(|point| precip_of_hour_for_day(point) != PrecipKind::None)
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
                dry_start = Some(slot.span.start);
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

fn dominant_precip(slots: &[Slot]) -> PrecipKind {
    let mut storm = 0_usize;
    let mut sleet = 0_usize;
    let mut snow = 0_usize;
    let mut rain = 0_usize;

    for slot in slots {
        match slot.precip {
            PrecipKind::Storm => storm += 1,
            PrecipKind::Sleet => sleet += 1,
            PrecipKind::Snow => snow += 1,
            PrecipKind::Rain => rain += 1,
            PrecipKind::None => {}
        }
    }

    if storm > 0 {
        PrecipKind::Storm
    } else if sleet > 0 || (rain > 0 && snow > 0) {
        PrecipKind::Sleet
    } else if snow > 0 {
        PrecipKind::Snow
    } else if rain > 0 {
        PrecipKind::Rain
    } else {
        PrecipKind::None
    }
}

fn dominant_precip_day(slots: &[Slot], hours: &[&HourPoint]) -> PrecipKind {
    if slots.iter().any(|slot| slot.precip == PrecipKind::Storm) {
        return PrecipKind::Storm;
    }

    let rain_sum: f32 = hours.iter().map(|point| point.rain_mm).sum();
    let snow_sum: f32 = hours.iter().map(|point| point.snowfall_cm).sum();

    if rain_sum >= DAY_PRECIP_MIN_MM && snow_sum >= DAY_SNOW_MIN_CM {
        return PrecipKind::Sleet;
    }

    dominant_precip(slots)
}

fn max_rate(slots: &[Slot]) -> f32 {
    slots
        .iter()
        .map(|slot| slot.rate_mm_h)
        .fold(0.0_f32, f32::max)
}

fn describe_steady_precip(kind: PrecipKind, rate_mm_h: f32) -> String {
    match kind {
        PrecipKind::Storm => words::precip_title_storms().to_owned(),
        PrecipKind::Sleet => words::precip_title_sleet().to_owned(),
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
    hours: &[&'a HourPoint],
    tz: &TimeZone,
    start_hour: i8,
    end_hour: i8,
) -> Vec<&'a HourPoint> {
    hours
        .iter()
        .copied()
        .filter(|point| {
            let hour = tz.to_datetime(point.span.start).hour();

            hour >= start_hour && hour < end_hour
        })
        .collect()
}
