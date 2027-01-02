use jiff::{
    Timestamp,
    civil::{Date, Time},
    tz::TimeZone,
};
use vde_dates::Dates;
use vde_sky::{
    AirQuality, ClockFormat, DayForecast, Forecast, HourPoint, PollenLevel, Sky, Units, WindUnit,
    describe_day, describe_now,
};

use crate::words;

const HOUR: i64 = 60 * 60;
const SOME_RAIN_MM: f32 = 0.05;
const SOME_SNOW_CM: f32 = 0.05;
const A_DAY_OF_RAIN_MM: f32 = 0.5;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fallen {
    Rain(f32),
    Snow(f32),
}

impl Fallen {
    pub fn of_an_hour(hour: &HourPoint) -> Option<Self> {
        if hour.snowfall_cm >= SOME_SNOW_CM {
            Some(Self::Snow(hour.snowfall_cm))
        } else {
            (hour.precipitation_mm >= SOME_RAIN_MM).then_some(Self::Rain(hour.precipitation_mm))
        }
    }

    pub fn of_a_day(day: &DayForecast) -> Option<Self> {
        if day.snowfall_sum_cm >= SOME_SNOW_CM {
            Some(Self::Snow(day.snowfall_sum_cm))
        } else {
            (day.precipitation_sum_mm >= A_DAY_OF_RAIN_MM)
                .then_some(Self::Rain(day.precipitation_sum_mm))
        }
    }

    pub fn amount(self, units: Units) -> String {
        match self {
            Self::Rain(mm) => units.format_rain(f64::from(mm)),
            Self::Snow(cm) => units.format_snow(f64::from(cm)),
        }
    }

    pub fn in_words(self, units: Units) -> String {
        let kind = match self {
            Self::Rain(_) => words::rain(),
            Self::Snow(_) => words::snow(),
        };

        words::wet_amount(self.amount(units), kind)
    }

    pub fn height(self) -> f32 {
        match self {
            Self::Rain(amount) | Self::Snow(amount) => amount,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moment {
    pub temperature_c: f32,
    pub felt_c: f32,
    pub sky: Sky,
    pub is_day: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SunEvent {
    pub hours_in: f32,
    pub at: Timestamp,
    pub is_sunset: bool,
}

#[derive(Clone, Debug)]
pub struct Telling {
    pub dates: Dates,
    pub units: Units,
    pub zone: TimeZone,
}

pub fn minus(told: &str) -> String {
    told.replace('-', "\u{2212}")
}

impl Telling {
    pub fn temperature(&self, celsius: f32) -> String {
        minus(&self.units.format_temperature(f64::from(celsius)))
    }

    pub fn wind(&self, kmh: f32) -> String {
        self.units.format_wind(f64::from(kmh))
    }

    pub fn wind_value(&self, kmh: f32) -> String {
        let value = self.units.wind.convert(f64::from(kmh));
        let decimals = usize::from(self.units.wind == WindUnit::MetresPerSecond && value < 10.0);

        vde_words::numbers().decimal(value, decimals)
    }

    pub fn wind_with_direction(&self, kmh: f32, degrees: Option<u16>) -> String {
        let speed = self.wind(kmh);

        match degrees {
            Some(degrees) => {
                let direction = vde_sky::Compass::from_degrees(degrees)
                    .name()
                    .to_lowercase();

                words::wind_with_direction(direction, speed)
            }

            None => speed,
        }
    }

    pub fn clock(&self) -> ClockFormat {
        let one_in_the_afternoon = Time::constant(13, 0, 0, 0);

        if self.dates.time_in_parts(one_in_the_afternoon).2.is_some() {
            ClockFormat::Twelve
        } else {
            ClockFormat::TwentyFour
        }
    }

    pub fn time(&self, at: Timestamp) -> String {
        self.dates.time(self.zone.to_datetime(at).time())
    }

    pub fn date(&self, at: Timestamp) -> Date {
        self.zone.to_datetime(at).date()
    }

    pub fn since(&self, at: Timestamp, now: Timestamp) -> String {
        if self.date(at) == self.date(now) {
            self.time(at)
        } else {
            format!(
                "{} {}",
                self.dates.day_in_short(self.date(at)),
                self.time(at)
            )
        }
    }

    pub fn next(&self, forecast: &Forecast, now: Timestamp) -> String {
        describe_now(forecast, now, self.clock())
    }

    pub fn for_day(&self, forecast: &Forecast, day: &DayForecast) -> String {
        describe_day(forecast, day, self.clock())
    }

    pub fn sun_span(&self, day: &DayForecast) -> String {
        match (day.sunrise, day.sunset) {
            (Some(rise), Some(set))
                if day.daylight_seconds.is_none_or(|light| light < 86_000.0) =>
            {
                words::sun_from_to(self.time(rise), self.time(set))
            }

            _ if day.daylight_seconds.is_some_and(|light| light > 43_000.0) => {
                words::sun_up_all_day().to_owned()
            }

            (Some(rise), None) => words::sun_rises(self.time(rise)),
            (None, Some(set)) => words::sun_sets(self.time(set)),
            _ => words::sun_down_all_day().to_owned(),
        }
    }

    pub fn daylight(&self, seconds: f32) -> String {
        let total_minutes = (seconds / 60.0).round().max(0.0) as u64;
        let hours = total_minutes / 60;
        let minutes = total_minutes % 60;

        match (hours, minutes) {
            (0, minutes) => words::minutes_only(minutes),
            (hours, 0) => words::hours_only(hours),
            (hours, minutes) => words::hours_minutes(hours, minutes),
        }
    }

    pub fn hour_in_words(&self, hour: &HourPoint) -> String {
        words::hour_in_words(
            Fallen::of_an_hour(hour)
                .map_or_else(|| words::dry().to_owned(), |it| it.in_words(self.units)),
            self.wind(hour.wind_gusts_kmh),
            self.time(hour.span.end),
            hour.sky.name(hour.is_day),
            self.temperature(hour.temperature_c),
        )
    }

    pub fn name_of_the_day(&self, date: Date, today: Date) -> String {
        if date == today {
            vde_words::common::today().to_owned()
        } else {
            self.dates.name_of_the_day(date.weekday()).to_owned()
        }
    }
}

pub fn has_air_quality(air: &AirQuality) -> bool {
    air.european_aqi.is_some()
        || air.pm2_5.is_some()
        || air.pm10.is_some()
        || air.ozone.is_some()
        || air.nitrogen_dioxide.is_some()
        || !air.pollen.is_empty()
}

pub fn pollen_level_name(level: PollenLevel) -> &'static str {
    match level {
        PollenLevel::None => words::pollen_level_none(),
        PollenLevel::Low => words::pollen_level_low(),
        PollenLevel::Moderate => words::pollen_level_moderate(),
        PollenLevel::High => words::pollen_level_high(),
        PollenLevel::VeryHigh => words::pollen_level_very_high(),
    }
}

pub fn moment(forecast: &Forecast, now: Timestamp) -> Moment {
    let current = &forecast.current;
    let is_fresh = now.as_second() - forecast.fetched_at.as_second() < HOUR;
    let hour = forecast
        .hourly
        .iter()
        .find(|hour| hour.span.end >= now)
        .filter(|_| !is_fresh);

    match hour {
        Some(hour) => Moment {
            temperature_c: hour.temperature_c,
            felt_c: hour.apparent_temperature_c.unwrap_or(hour.temperature_c),
            sky: hour.sky,
            is_day: hour.is_day,
        },

        None => Moment {
            temperature_c: current.temperature_c,
            felt_c: current.apparent_temperature_c,
            sky: current.sky,
            is_day: current.is_day,
        },
    }
}

pub fn hours_from(forecast: &Forecast, now: Timestamp) -> &[HourPoint] {
    let from = now.as_second() - HOUR;
    let begins = forecast
        .hourly
        .iter()
        .position(|hour| hour.span.end.as_second() > from)
        .unwrap_or(forecast.hourly.len());
    let ends = (begins + 24).min(forecast.hourly.len());

    &forecast.hourly[begins..ends]
}

pub fn curve_hours_from(forecast: &Forecast, now: Timestamp) -> &[HourPoint] {
    let from = now.as_second() - HOUR;
    let begins = forecast
        .hourly
        .iter()
        .position(|hour| hour.span.end.as_second() > from)
        .unwrap_or(forecast.hourly.len());
    let ends = (begins + 25).min(forecast.hourly.len());

    &forecast.hourly[begins..ends]
}

pub fn hours_of_day<'a>(
    forecast: &'a Forecast,
    date: Date,
    zone: &TimeZone,
) -> (&'a [HourPoint], &'a [HourPoint]) {
    let begins = forecast
        .hourly
        .iter()
        .position(|hour| zone.to_datetime(hour.span.end).date() == date);

    let Some(begins) = begins else {
        return (&[], &[]);
    };

    let mut ends = begins;

    while ends < forecast.hourly.len()
        && zone.to_datetime(forecast.hourly[ends].span.end).date() == date
    {
        ends += 1;
    }

    let curve_end = (ends + 1).min(forecast.hourly.len());

    (
        &forecast.hourly[begins..ends],
        &forecast.hourly[begins..curve_end],
    )
}

pub fn days_from(forecast: &Forecast, today: Date) -> impl Iterator<Item = &DayForecast> {
    forecast
        .daily
        .iter()
        .filter(move |day| day.date >= today)
        .take(7)
}

pub fn day_of(forecast: &Forecast, date: Date) -> Option<&DayForecast> {
    forecast.daily.iter().find(|day| day.date == date)
}

pub fn sun_events(forecast: &Forecast, hours: &[HourPoint]) -> Vec<SunEvent> {
    let (Some(first), Some(last)) = (hours.first(), hours.last()) else {
        return Vec::new();
    };

    let from = first.span.end;
    let to = Timestamp::from_second(last.span.end.as_second() + HOUR).unwrap_or(last.span.end);

    let mut events: Vec<SunEvent> = forecast
        .daily
        .iter()
        .flat_map(|day| [(day.sunrise, false), (day.sunset, true)])
        .filter_map(|(at, is_sunset)| at.map(|at| (at, is_sunset)))
        .filter(|(at, _)| *at > from && *at < to)
        .map(|(at, is_sunset)| SunEvent {
            hours_in: (at.as_second() - from.as_second()) as f32 / HOUR as f32,
            at,
            is_sunset,
        })
        .collect();

    events.sort_by_key(|event| event.at);
    events
}

pub fn nights(hours: &[HourPoint], events: &[SunEvent]) -> Vec<(f32, f32)> {
    let Some(first) = hours.first() else {
        return Vec::new();
    };
    let end = hours.len() as f32;
    let begins_dark = events
        .first()
        .map_or(!first.is_day, |event| !event.is_sunset);

    let mut dark_since = begins_dark.then_some(0.0);
    let mut nights = Vec::new();

    for event in events {
        if event.is_sunset {
            dark_since.get_or_insert(event.hours_in);
        } else if let Some(since) = dark_since.take() {
            nights.push((since, event.hours_in));
        }
    }

    nights.extend(dark_since.map(|since| (since, end)));
    nights
}
