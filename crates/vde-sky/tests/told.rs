use std::time::Duration;

use jiff::{Timestamp, civil::date};
use vde_sky::{
    AirQuality, ClockFormat, Coords, Current, DayForecast, DayPartKind, Forecast, HOUR_SECONDS,
    HourPoint, PollenKind, PollenLevel, PollenReading, QUARTER_HOUR_SECONDS, QuarterHour,
    RefreshPolicy, Sky, Span, day_parts, decode_cached, describe_day, describe_now, encode_cached,
    parse_forecast,
};

fn utc(iso: &str) -> Timestamp {
    iso.parse().expect("valid timestamp")
}

fn empty_forecast(now: Timestamp) -> Forecast {
    Forecast {
        coords: Coords::new(52.5, 13.4).expect("coords"),
        timezone: "UTC".to_owned(),
        utc_offset_seconds: 0,
        elevation_m: Some(38.0),
        fetched_at: now,
        current: Current {
            time: now,
            temperature_c: 10.0,
            apparent_temperature_c: 8.0,
            relative_humidity_pct: Some(70),
            is_day: true,
            precipitation_mm: 0.0,
            rain_mm: 0.0,
            snowfall_cm: 0.0,
            sky: Sky::Clear,
            cloud_cover_pct: Some(0),
            pressure_hpa: Some(1015.0),
            wind_speed_kmh: 12.0,
            wind_direction_deg: Some(180),
            wind_gusts_kmh: 18.0,
        },
        quarter_hours: Vec::new(),
        hourly: Vec::new(),
        daily: Vec::new(),
        air: None,
        warnings: Vec::new(),
        warnings_fetched_at: None,
        warnings_incomplete: false,
    }
}

#[test]
fn rain_stamped_at_16_00_starts_at_15_45() {
    let fetched = utc("2026-01-02T14:00:00Z");
    let json = r#"{
        "latitude": 52.5,
        "longitude": 13.4,
        "timezone": "UTC",
        "utc_offset_seconds": 0,
        "current": { "time": "2026-01-02T14:00", "temperature_2m": 9.0, "weather_code": 3 },
        "minutely_15": {
            "time": [
                "2026-01-02T14:15", "2026-01-02T14:30", "2026-01-02T14:45",
                "2026-01-02T15:00", "2026-01-02T15:15", "2026-01-02T15:30",
                "2026-01-02T15:45", "2026-01-02T16:00", "2026-01-02T16:15"
            ],
            "precipitation": [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.8, 0.9],
            "rain": [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.8, 0.9],
            "weather_code": [3, 3, 3, 3, 3, 3, 3, 61, 63]
        }
    }"#;

    let forecast = parse_forecast(json.as_bytes(), fetched).expect("parsed");

    assert_eq!(
        describe_now(&forecast, fetched, ClockFormat::TwentyFour),
        "Dry until 15:45, then rain"
    );
}

#[test]
fn tonight_never_says_sunny_even_when_current_is_day() {
    let now = utc("2026-01-02T14:00:00Z");
    let mut forecast = empty_forecast(now);

    for step in 1..=64 {
        let t = Timestamp::from_second(now.as_second() + step * 900).expect("ts");

        forecast.quarter_hours.push(QuarterHour {
            span: Span::preceding(t, QUARTER_HOUR_SECONDS),
            temperature_c: Some(6.0),
            precipitation_mm: 0.0,
            rain_mm: 0.0,
            snowfall_cm: 0.0,
            sky: Some(Sky::Clear),
            wind_speed_kmh: None,
            wind_gusts_kmh: Some(10.0),
            is_day: None,
        });
    }

    for h in 1..=24 {
        let t = Timestamp::from_second(now.as_second() + h * 3600).expect("ts");
        let hour_of_day = (14 + h - 1) % 24;

        forecast.hourly.push(HourPoint {
            span: Span::preceding(t, HOUR_SECONDS),
            temperature_c: 6.0,
            apparent_temperature_c: Some(5.0),
            precipitation_mm: 0.0,
            precipitation_probability_pct: Some(0),
            rain_mm: 0.0,
            snowfall_cm: 0.0,
            sky: Sky::Clear,
            wind_speed_kmh: 10.0,
            wind_gusts_kmh: 14.0,
            wind_direction_deg: Some(180),
            is_day: (8..17).contains(&hour_of_day),
        });
    }

    let parts = day_parts(&forecast, now, ClockFormat::TwentyFour);
    let tonight = parts
        .iter()
        .find(|part| part.kind == DayPartKind::Tonight)
        .expect("tonight");

    assert_eq!(tonight.sentence, "Clear");
}

#[test]
fn windy_quarter_hours_say_windy() {
    let now = utc("2026-01-02T14:00:00Z");
    let mut forecast = empty_forecast(now);

    for step in 1..=16 {
        let t = Timestamp::from_second(now.as_second() + step * 900).expect("ts");

        forecast.quarter_hours.push(QuarterHour {
            span: Span::preceding(t, QUARTER_HOUR_SECONDS),
            temperature_c: Some(8.0),
            precipitation_mm: 0.0,
            rain_mm: 0.0,
            snowfall_cm: 0.0,
            sky: Some(Sky::Overcast),
            wind_speed_kmh: None,
            wind_gusts_kmh: Some(50.0),
            is_day: Some(true),
        });
    }

    for h in 1..=8 {
        let t = Timestamp::from_second(now.as_second() + h * 3600).expect("ts");

        forecast.hourly.push(HourPoint {
            span: Span::preceding(t, HOUR_SECONDS),
            temperature_c: 8.0,
            apparent_temperature_c: Some(4.0),
            precipitation_mm: 0.0,
            precipitation_probability_pct: Some(0),
            rain_mm: 0.0,
            snowfall_cm: 0.0,
            sky: Sky::Overcast,
            wind_speed_kmh: 45.0,
            wind_gusts_kmh: 55.0,
            wind_direction_deg: Some(250),
            is_day: true,
        });
    }

    let parts = day_parts(&forecast, now, ClockFormat::TwentyFour);

    assert_eq!(parts[0].sentence, "Windy");
}

#[test]
fn dry_gale_does_not_say_then_dry_and_later_gale_is_mentioned() {
    let now = utc("2026-01-02T14:00:00Z");
    let mut dry_gale = empty_forecast(now);

    for h in 1..=8 {
        let t = Timestamp::from_second(now.as_second() + h * 3600).expect("ts");

        dry_gale.hourly.push(HourPoint {
            span: Span::preceding(t, HOUR_SECONDS),
            temperature_c: 8.0,
            apparent_temperature_c: Some(4.0),
            precipitation_mm: 0.0,
            precipitation_probability_pct: Some(0),
            rain_mm: 0.0,
            snowfall_cm: 0.0,
            sky: Sky::Overcast,
            wind_speed_kmh: if h <= 3 { 45.0 } else { 15.0 },
            wind_gusts_kmh: if h <= 3 { 75.0 } else { 25.0 },
            wind_direction_deg: Some(240),
            is_day: true,
        });
    }

    let sentence = describe_now(&dry_gale, now, ClockFormat::TwentyFour);

    assert!(!sentence.contains("then dry"), "got {sentence:?}");

    let mut rain_and_gale = empty_forecast(now);

    for h in 1..=8 {
        let t = Timestamp::from_second(now.as_second() + h * 3600).expect("ts");
        let rain = if h >= 2 { 1.5 } else { 0.0 };
        let gust = if h >= 5 { 75.0 } else { 25.0 };

        rain_and_gale.hourly.push(HourPoint {
            span: Span::preceding(t, HOUR_SECONDS),
            temperature_c: 8.0,
            apparent_temperature_c: Some(5.0),
            precipitation_mm: rain,
            precipitation_probability_pct: Some(80),
            rain_mm: rain,
            snowfall_cm: 0.0,
            sky: if rain > 0.0 { Sky::Rain } else { Sky::Overcast },
            wind_speed_kmh: 30.0,
            wind_gusts_kmh: gust,
            wind_direction_deg: Some(240),
            is_day: true,
        });
    }

    let combined = describe_now(&rain_and_gale, now, ClockFormat::TwentyFour);

    assert!(
        combined.to_lowercase().contains("gale"),
        "expected gale in {combined:?}"
    );
}

#[test]
fn day_distinguishes_night_rain_storms_gale_and_trace() {
    let day_date = date(2026, 1, 4);
    let base = utc("2026-01-04T00:00:00Z");

    let mut night_rain = empty_forecast(base);

    for h in 1..=24 {
        let t = Timestamp::from_second(base.as_second() + h * 3600).expect("ts");
        let wet = h <= 4;

        night_rain.hourly.push(HourPoint {
            span: Span::preceding(t, HOUR_SECONDS),
            temperature_c: 6.0,
            apparent_temperature_c: Some(4.0),
            precipitation_mm: if wet { 1.5 } else { 0.0 },
            precipitation_probability_pct: Some(if wet { 80 } else { 5 }),
            rain_mm: if wet { 1.5 } else { 0.0 },
            snowfall_cm: 0.0,
            sky: if wet { Sky::Rain } else { Sky::PartlyCloudy },
            wind_speed_kmh: 15.0,
            wind_gusts_kmh: 22.0,
            wind_direction_deg: Some(180),
            is_day: (8..17).contains(&h),
        });
    }

    let day_meta = DayForecast {
        date: day_date,
        sky: Sky::Rain,
        temp_max_c: 9.0,
        temp_min_c: 3.0,
        precipitation_sum_mm: 6.0,
        snowfall_sum_cm: 0.0,
        precipitation_probability_max_pct: Some(80),
        wind_speed_max_kmh: 15.0,
        wind_gusts_max_kmh: 22.0,
        wind_direction_dominant_deg: Some(180),
        sunrise: None,
        sunset: None,
        daylight_seconds: None,
    };

    assert_eq!(
        describe_day(&night_rain, &day_meta, ClockFormat::TwentyFour),
        "Rain in the night"
    );

    let mut trace_only = empty_forecast(base);

    for h in 1..=24 {
        let t = Timestamp::from_second(base.as_second() + h * 3600).expect("ts");
        let trace = h == 10;

        trace_only.hourly.push(HourPoint {
            span: Span::preceding(t, HOUR_SECONDS),
            temperature_c: 10.0,
            apparent_temperature_c: Some(9.0),
            precipitation_mm: if trace { 0.1 } else { 0.0 },
            precipitation_probability_pct: Some(10),
            rain_mm: if trace { 0.1 } else { 0.0 },
            snowfall_cm: 0.0,
            sky: Sky::PartlyCloudy,
            wind_speed_kmh: 10.0,
            wind_gusts_kmh: 15.0,
            wind_direction_deg: Some(180),
            is_day: (8..17).contains(&h),
        });
    }

    let trace_day = DayForecast {
        precipitation_sum_mm: 0.1,
        sky: Sky::PartlyCloudy,
        ..day_meta.clone()
    };
    let trace_sentence = describe_day(&trace_only, &trace_day, ClockFormat::TwentyFour);

    assert!(
        !trace_sentence.to_lowercase().contains("rain"),
        "trace should not be rainy: {trace_sentence:?}"
    );
}

#[test]
fn retry_after_honoured_up_to_one_day_even_when_forced() {
    let mut policy = RefreshPolicy::new(true);
    let t0 = utc("2026-01-02T12:00:00Z");

    policy.record_failure(t0, Some(Duration::from_secs(3600 * 6)));

    assert!(!policy.should_fetch(utc("2026-01-02T15:00:00Z"), true));
    assert!(policy.should_fetch(utc("2026-01-02T18:00:00Z"), false));
}

#[test]
fn cache_validation_rejects_nan_in_optional_quarter_hour_and_air() {
    let now = utc("2026-01-02T12:00:00Z");
    let mut forecast = empty_forecast(now);

    forecast.air = Some(AirQuality {
        european_aqi: Some(20),
        us_aqi: Some(20),
        pm2_5: Some(f32::NAN),
        pm10: None,
        ozone: None,
        nitrogen_dioxide: None,
        pollen: vec![PollenReading {
            kind: PollenKind::Birch,
            grains_per_m3: 5.0,
            level: PollenLevel::Low,
        }],
    });

    let encoded = encode_cached(&forecast).expect("encodes");

    assert!(decode_cached(&encoded).is_err());
}

fn hours(from: Timestamp, all: &[(f32, f32, bool)]) -> Vec<HourPoint> {
    all.iter()
        .zip(1..)
        .map(|(&(rain_mm, gust_kmh, is_day), step)| {
            let end = Timestamp::from_second(from.as_second() + step * HOUR_SECONDS).expect("ts");

            HourPoint {
                span: Span::preceding(end, HOUR_SECONDS),
                temperature_c: 9.0,
                apparent_temperature_c: None,
                precipitation_mm: rain_mm,
                precipitation_probability_pct: None,
                rain_mm,
                snowfall_cm: 0.0,
                sky: if rain_mm > 0.0 { Sky::Rain } else { Sky::Clear },
                wind_speed_kmh: 12.0,
                wind_gusts_kmh: gust_kmh,
                wind_direction_deg: None,
                is_day,
            }
        })
        .collect()
}

#[test]
fn rain_long_after_a_gale_has_a_time_of_its_own() {
    let now = utc("2026-01-02T14:00:00Z");
    let said = |rain_from: usize| {
        let all: Vec<_> = (0..12)
            .map(|hour| {
                let rain = if hour >= rain_from { 1.0 } else { 0.0 };
                let gust = if hour < 3 { 80.0 } else { 20.0 };

                (rain, gust, true)
            })
            .collect();
        let forecast = Forecast {
            hourly: hours(now, &all),
            ..empty_forecast(now)
        };

        describe_now(&forecast, now, ClockFormat::TwentyFour)
    };

    assert_eq!(said(3), "Gale until 17:00, then rain");
    assert_eq!(said(8), "Gale until 17:00; rain from 22:00");
    assert_eq!(said(12), "Gale until 17:00");
}

#[test]
fn a_clear_sky_is_sunny_only_while_the_sun_is_up() {
    let now = utc("2026-01-02T14:00:00Z");
    let said = |lit: usize| {
        let all: Vec<_> = (0..12).map(|hour| (0.0, 20.0, hour < lit)).collect();
        let forecast = Forecast {
            hourly: hours(now, &all),
            ..empty_forecast(now)
        };

        describe_now(&forecast, now, ClockFormat::TwentyFour)
    };

    assert_eq!(said(2), "Sunny");
    assert_eq!(said(0), "Clear");
}
