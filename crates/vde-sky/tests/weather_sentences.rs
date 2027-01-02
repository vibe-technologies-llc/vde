use jiff::{Timestamp, civil::date};
use vde_sky::{
    ClockFormat, Coords, Current, DayForecast, DayPartKind, Forecast, HOUR_SECONDS, HourPoint,
    QUARTER_HOUR_SECONDS, QuarterHour, Sky, Span, day_parts, describe_day, describe_now,
};

fn utc(iso: &str) -> Timestamp {
    iso.parse().expect("valid timestamp")
}

fn base_forecast(now: Timestamp) -> Forecast {
    Forecast {
        coords: Coords::new(52.5, 13.4).expect("coords"),
        timezone: "UTC".to_owned(),
        utc_offset_seconds: 0,
        elevation_m: None,
        fetched_at: now,
        current: Current {
            time: now,
            temperature_c: 9.0,
            apparent_temperature_c: 5.0,
            relative_humidity_pct: Some(75),
            is_day: true,
            precipitation_mm: 0.0,
            rain_mm: 0.0,
            snowfall_cm: 0.0,
            sky: Sky::Overcast,
            cloud_cover_pct: Some(90),
            pressure_hpa: Some(1008.0),
            wind_speed_kmh: 18.0,
            wind_direction_deg: Some(225),
            wind_gusts_kmh: 28.0,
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

fn quarter(
    start: Timestamp,
    rain_mm: f32,
    snow_cm: f32,
    gust_kmh: f32,
    sky: Sky,
    is_day: bool,
) -> QuarterHour {
    let end = Timestamp::from_second(start.as_second() + QUARTER_HOUR_SECONDS).expect("ts");

    QuarterHour {
        span: Span { start, end },
        temperature_c: Some(8.0),
        precipitation_mm: rain_mm + snow_cm,
        rain_mm,
        snowfall_cm: snow_cm,
        sky: Some(sky),
        wind_speed_kmh: Some(gust_kmh * 0.6),
        wind_gusts_kmh: Some(gust_kmh),
        is_day: Some(is_day),
    }
}

fn hour(
    start: Timestamp,
    temp_c: f32,
    rain_mm: f32,
    snow_cm: f32,
    gust_kmh: f32,
    sky: Sky,
    is_day: bool,
) -> HourPoint {
    let end = Timestamp::from_second(start.as_second() + HOUR_SECONDS).expect("ts");

    HourPoint {
        span: Span { start, end },
        temperature_c: temp_c,
        apparent_temperature_c: Some(temp_c - 2.0),
        precipitation_mm: rain_mm + snow_cm,
        precipitation_probability_pct: Some(if rain_mm > 0.0 || snow_cm > 0.0 {
            80
        } else {
            10
        }),
        rain_mm,
        snowfall_cm: snow_cm,
        sky,
        wind_speed_kmh: gust_kmh * 0.6,
        wind_gusts_kmh: gust_kmh,
        wind_direction_deg: Some(225),
        is_day,
    }
}

#[test]
fn dry_until_rain_at_quarter_hour_reads_like_weather() {
    let now = utc("2026-01-02T14:00:00Z");
    let mut forecast = base_forecast(now);

    for step in 0..10 {
        let start =
            Timestamp::from_second(now.as_second() + step * QUARTER_HOUR_SECONDS).expect("ts");
        let is_wet = step >= 7;

        forecast.quarter_hours.push(quarter(
            start,
            if is_wet { 0.8 } else { 0.0 },
            0.0,
            25.0,
            if is_wet { Sky::Rain } else { Sky::Overcast },
            true,
        ));
    }

    assert_eq!(
        describe_now(&forecast, now, ClockFormat::TwentyFour),
        "Dry until 15:45, then rain"
    );
    assert_eq!(
        describe_now(&forecast, now, ClockFormat::Twelve),
        "Dry until 3:45 PM, then rain"
    );
}

#[test]
fn gale_from_evening_and_rain_on_and_off_read_like_weather() {
    let now = utc("2026-01-02T14:00:00Z");
    let mut gale_forecast = base_forecast(now);

    for h in 0..8 {
        let start = Timestamp::from_second(now.as_second() + h * HOUR_SECONDS).expect("ts");
        let gust = if h >= 4 { 78.0 } else { 30.0 };

        gale_forecast
            .hourly
            .push(hour(start, 8.0, 0.0, 0.0, gust, Sky::Overcast, h < 3));
    }

    assert_eq!(
        describe_now(&gale_forecast, now, ClockFormat::TwentyFour),
        "Gale from 18:00"
    );

    let mut intermittent = base_forecast(now);

    for h in 0..8 {
        let start = Timestamp::from_second(now.as_second() + h * HOUR_SECONDS).expect("ts");
        let wet = h % 2 == 0;

        intermittent.hourly.push(hour(
            start,
            7.0,
            if wet { 1.2 } else { 0.0 },
            0.0,
            20.0,
            if wet { Sky::Showers } else { Sky::Overcast },
            h < 3,
        ));
    }

    assert_eq!(
        describe_now(&intermittent, now, ClockFormat::TwentyFour),
        "Rain on and off"
    );
}

#[test]
fn day_sentences_cover_snow_from_noon_frost_and_dry_sun() {
    let now = utc("2026-01-02T00:00:00Z");
    let mut forecast = base_forecast(now);
    let wednesday = date(2026, 1, 7);

    for h in 0..24 {
        let start =
            Timestamp::from_second(utc("2026-01-07T00:00:00Z").as_second() + h * HOUR_SECONDS)
                .expect("ts");
        let snow = if h >= 12 { 0.6 } else { 0.0 };

        forecast.hourly.push(hour(
            start,
            -1.0,
            0.0,
            snow,
            22.0,
            if snow > 0.0 { Sky::Snow } else { Sky::Overcast },
            (8..16).contains(&h),
        ));
    }

    let snowy_day = DayForecast {
        date: wednesday,
        sky: Sky::Snow,
        temp_max_c: 1.0,
        temp_min_c: -3.0,
        precipitation_sum_mm: 5.0,
        snowfall_sum_cm: 4.0,
        precipitation_probability_max_pct: Some(80),
        wind_speed_max_kmh: 22.0,
        wind_gusts_max_kmh: 35.0,
        wind_direction_dominant_deg: Some(10),
        sunrise: None,
        sunset: None,
        daylight_seconds: Some(28_000.0),
    };

    assert_eq!(
        describe_day(&forecast, &snowy_day, ClockFormat::TwentyFour),
        "Snow from noon"
    );

    let frosty_day = DayForecast {
        date: date(2026, 1, 6),
        sky: Sky::Clear,
        temp_max_c: 3.0,
        temp_min_c: -2.0,
        precipitation_sum_mm: 0.0,
        snowfall_sum_cm: 0.0,
        precipitation_probability_max_pct: Some(0),
        wind_speed_max_kmh: 12.0,
        wind_gusts_max_kmh: 18.0,
        wind_direction_dominant_deg: Some(90),
        sunrise: None,
        sunset: None,
        daylight_seconds: Some(28_000.0),
    };

    assert_eq!(
        describe_day(&forecast, &frosty_day, ClockFormat::TwentyFour),
        "Sunny, frost in the morning"
    );

    let dry_some_sun = DayForecast {
        date: date(2026, 1, 5),
        sky: Sky::PartlyCloudy,
        temp_max_c: 5.0,
        temp_min_c: 1.0,
        precipitation_sum_mm: 0.0,
        snowfall_sum_cm: 0.0,
        precipitation_probability_max_pct: Some(5),
        wind_speed_max_kmh: 15.0,
        wind_gusts_max_kmh: 24.0,
        wind_direction_dominant_deg: Some(180),
        sunrise: None,
        sunset: None,
        daylight_seconds: Some(28_000.0),
    };

    assert_eq!(
        describe_day(&forecast, &dry_some_sun, ClockFormat::TwentyFour),
        "Dry, some sun"
    );
}

#[test]
fn day_parts_describe_afternoon_evening_tonight_and_tomorrow_morning() {
    let now = utc("2026-01-02T14:00:00Z");
    let mut forecast = base_forecast(now);

    for step in 0..16 {
        let start =
            Timestamp::from_second(now.as_second() + step * QUARTER_HOUR_SECONDS).expect("ts");
        let rain = if step >= 7 { 0.8 } else { 0.0 };

        forecast.quarter_hours.push(quarter(
            start,
            rain,
            0.0,
            30.0,
            if rain > 0.0 { Sky::Rain } else { Sky::Overcast },
            step < 8,
        ));
    }

    for h in 0..24 {
        let start = Timestamp::from_second(now.as_second() + h * HOUR_SECONDS).expect("ts");
        let (rain, gust, sky, is_day) = match h {
            0..=3 => (0.0, 35.0, Sky::Overcast, h < 2),
            4..=7 => (1.5, 80.0, Sky::Rain, false),
            8..=11 => (0.0, 75.0, Sky::Overcast, false),
            12..=15 => (0.0, 25.0, Sky::PartlyCloudy, false),
            _ => (0.4, 20.0, Sky::LightRain, true),
        };

        forecast
            .hourly
            .push(hour(start, 6.0, rain, 0.0, gust, sky, is_day));
    }

    let parts = day_parts(&forecast, now, ClockFormat::TwentyFour);

    assert_eq!(parts.len(), 4);
    assert_eq!(parts[0].kind, DayPartKind::ThisAfternoon);
    assert_eq!(parts[0].sentence, "Rain from 15:45");
    assert_eq!(parts[1].kind, DayPartKind::ThisEvening);
    assert_eq!(parts[1].sentence, "Rain and gale");
    assert_eq!(parts[2].kind, DayPartKind::Tonight);
    assert_eq!(parts[2].sentence, "Gale until 02:00");
    assert_eq!(parts[3].kind, DayPartKind::TomorrowMorning);
}
