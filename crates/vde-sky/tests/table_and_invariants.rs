use jiff::{Timestamp, civil::date};
use vde_sky::{
    ClockFormat, Coords, Current, DayForecast, Forecast, HOUR_SECONDS, HourPoint,
    PRECIPITATION_TRACE_MM, QUARTER_HOUR_SECONDS, QuarterHour, Sky, Span, describe_day,
    describe_now, describe_part, resolve_timezone,
};

fn utc(iso: &str) -> Timestamp {
    iso.parse().expect("valid timestamp")
}

#[derive(Clone, Copy)]
struct HourSpec {
    temp_c: f32,
    rain_mm: f32,
    snow_cm: f32,
    prob_pct: u8,
    wind_kmh: f32,
    gust_kmh: f32,
    sky: Sky,
    is_day: bool,
}

impl HourSpec {
    const fn clear_day() -> Self {
        Self {
            temp_c: 14.0,
            rain_mm: 0.0,
            snow_cm: 0.0,
            prob_pct: 0,
            wind_kmh: 12.0,
            gust_kmh: 18.0,
            sky: Sky::Clear,
            is_day: true,
        }
    }

    const fn clear_night() -> Self {
        Self {
            is_day: false,
            ..Self::clear_day()
        }
    }

    const fn cloudy(is_day: bool) -> Self {
        Self {
            sky: Sky::Overcast,
            is_day,
            ..Self::clear_day()
        }
    }

    const fn rain(mm: f32, is_day: bool) -> Self {
        Self {
            rain_mm: mm,
            prob_pct: 80,
            sky: if mm >= 4.0 {
                Sky::HeavyRain
            } else if mm < 1.0 {
                Sky::LightRain
            } else {
                Sky::Rain
            },
            is_day,
            ..Self::clear_day()
        }
    }

    const fn snow(cm: f32, is_day: bool) -> Self {
        Self {
            temp_c: -2.0,
            snow_cm: cm,
            prob_pct: 80,
            sky: Sky::Snow,
            is_day,
            ..Self::clear_day()
        }
    }

    const fn sleet(is_day: bool) -> Self {
        Self {
            temp_c: 0.5,
            rain_mm: 1.0,
            snow_cm: 0.5,
            prob_pct: 80,
            sky: Sky::Rain,
            is_day,
            ..Self::clear_day()
        }
    }

    const fn storm(is_day: bool) -> Self {
        Self {
            rain_mm: 3.0,
            prob_pct: 90,
            sky: Sky::Thunderstorm,
            is_day,
            ..Self::clear_day()
        }
    }

    const fn with_gale(mut self) -> Self {
        self.wind_kmh = 48.0;
        self.gust_kmh = 78.0;
        self
    }

    const fn with_windy(mut self) -> Self {
        self.wind_kmh = 44.0;
        self.gust_kmh = 54.0;
        self
    }

    const fn with_frost(mut self) -> Self {
        self.temp_c = -3.0;
        self
    }

    const fn with_fog(mut self) -> Self {
        self.sky = Sky::Fog;
        self
    }
}

fn build_day_forecast(
    tz: &str,
    offset_s: i32,
    day_date: jiff::civil::Date,
    specs: &[HourSpec],
    daylight_seconds: Option<f32>,
) -> (Forecast, DayForecast) {
    let zone = resolve_timezone(tz, offset_s).expect("tz");
    let start_ts = zone
        .to_ambiguous_timestamp(day_date.at(0, 0, 0, 0))
        .compatible()
        .expect("start");
    let mut hourly = Vec::with_capacity(specs.len());

    for (idx, spec) in specs.iter().enumerate() {
        let start =
            Timestamp::from_second(start_ts.as_second() + idx as i64 * HOUR_SECONDS).expect("ts");
        let end = Timestamp::from_second(start.as_second() + HOUR_SECONDS).expect("ts");

        hourly.push(HourPoint {
            span: Span { start, end },
            temperature_c: spec.temp_c,
            apparent_temperature_c: Some(spec.temp_c - 1.0),
            precipitation_mm: spec.rain_mm + spec.snow_cm,
            precipitation_probability_pct: Some(spec.prob_pct),
            rain_mm: spec.rain_mm,
            snowfall_cm: spec.snow_cm,
            sky: spec.sky,
            wind_speed_kmh: spec.wind_kmh,
            wind_gusts_kmh: spec.gust_kmh,
            wind_direction_deg: Some(210),
            is_day: spec.is_day,
        });
    }

    let temp_max_c = specs
        .iter()
        .map(|s| s.temp_c)
        .fold(f32::NEG_INFINITY, f32::max);
    let temp_min_c = specs.iter().map(|s| s.temp_c).fold(f32::INFINITY, f32::min);
    let precip_sum: f32 = specs.iter().map(|s| s.rain_mm + s.snow_cm).sum();
    let snow_sum: f32 = specs.iter().map(|s| s.snow_cm).sum();
    let wind_max = specs.iter().map(|s| s.wind_kmh).fold(0.0_f32, f32::max);
    let gust_max = specs.iter().map(|s| s.gust_kmh).fold(0.0_f32, f32::max);
    let sky = specs
        .iter()
        .find(|s| s.sky.is_storm())
        .or_else(|| specs.iter().find(|s| s.sky.is_snow()))
        .or_else(|| specs.iter().find(|s| s.sky.is_rain()))
        .or_else(|| specs.iter().find(|s| s.sky.is_fog()))
        .map_or(specs[12.min(specs.len() - 1)].sky, |s| s.sky);

    let day = DayForecast {
        date: day_date,
        sky,
        temp_max_c,
        temp_min_c,
        precipitation_sum_mm: precip_sum,
        snowfall_sum_cm: snow_sum,
        precipitation_probability_max_pct: specs.iter().map(|s| s.prob_pct).max(),
        wind_speed_max_kmh: wind_max,
        wind_gusts_max_kmh: gust_max,
        wind_direction_dominant_deg: Some(210),
        sunrise: None,
        sunset: None,
        daylight_seconds,
    };
    let forecast = Forecast {
        coords: Coords::new(52.5, 13.4).expect("coords"),
        timezone: tz.to_owned(),
        utc_offset_seconds: offset_s,
        elevation_m: Some(30.0),
        fetched_at: start_ts,
        current: Current {
            time: start_ts,
            temperature_c: specs[0].temp_c,
            apparent_temperature_c: specs[0].temp_c,
            relative_humidity_pct: Some(70),
            is_day: specs[0].is_day,
            precipitation_mm: specs[0].rain_mm + specs[0].snow_cm,
            rain_mm: specs[0].rain_mm,
            snowfall_cm: specs[0].snow_cm,
            sky: specs[0].sky,
            cloud_cover_pct: Some(50),
            pressure_hpa: Some(1010.0),
            wind_speed_kmh: specs[0].wind_kmh,
            wind_direction_deg: Some(210),
            wind_gusts_kmh: specs[0].gust_kmh,
        },
        quarter_hours: Vec::new(),
        hourly,
        daily: vec![day.clone()],
        air: None,
        warnings: Vec::new(),
        warnings_fetched_at: None,
        warnings_incomplete: false,
    };

    (forecast, day)
}

fn day_hours(make: impl Fn(usize) -> HourSpec) -> Vec<HourSpec> {
    (0..24).map(make).collect()
}

#[test]
fn table_of_thirty_plus_weather_days_reads_true() {
    let normal_date = date(2026, 4, 15);
    let polar_date = date(2026, 12, 21);
    let spring_dst = date(2026, 3, 29);
    let autumn_dst = date(2026, 10, 25);

    type DayRow<'a> = (
        &'a str,
        &'a str,
        i32,
        jiff::civil::Date,
        Vec<HourSpec>,
        Option<f32>,
        &'a str,
    );

    let rows: Vec<DayRow<'_>> = vec![
        (
            "clear sunny day",
            "UTC",
            0,
            normal_date,
            day_hours(|h| {
                if (7..19).contains(&h) {
                    HourSpec::clear_day()
                } else {
                    HourSpec::clear_night()
                }
            }),
            Some(43_200.0),
            "Sunny",
        ),
        (
            "partly cloudy dry day",
            "UTC",
            0,
            normal_date,
            day_hours(|h| HourSpec {
                sky: Sky::PartlyCloudy,
                is_day: (7..19).contains(&h),
                ..HourSpec::clear_day()
            }),
            Some(43_200.0),
            "Dry, some sun",
        ),
        (
            "overcast dry day",
            "UTC",
            0,
            normal_date,
            day_hours(|h| HourSpec::cloudy((7..19).contains(&h))),
            Some(43_200.0),
            "Cloudy",
        ),
        (
            "foggy day",
            "UTC",
            0,
            normal_date,
            day_hours(|h| HourSpec::cloudy((7..19).contains(&h)).with_fog()),
            Some(43_200.0),
            "Fog",
        ),
        (
            "windy dry day",
            "UTC",
            0,
            normal_date,
            day_hours(|h| HourSpec::cloudy((7..19).contains(&h)).with_windy()),
            Some(43_200.0),
            "Windy",
        ),
        (
            "gale dry day",
            "UTC",
            0,
            normal_date,
            day_hours(|h| HourSpec::cloudy((7..19).contains(&h)).with_gale()),
            Some(43_200.0),
            "Gale",
        ),
        (
            "sunny with morning frost",
            "UTC",
            0,
            normal_date,
            day_hours(|h| {
                let base = if (7..19).contains(&h) {
                    HourSpec::clear_day()
                } else {
                    HourSpec::clear_night()
                };
                if (5..9).contains(&h) {
                    base.with_frost()
                } else {
                    base
                }
            }),
            Some(43_200.0),
            "Sunny, frost in the morning",
        ),
        (
            "polar night clear with frost",
            "Arctic/Longyearbyen",
            3600,
            polar_date,
            day_hours(|_| HourSpec::clear_night().with_frost()),
            Some(0.0),
            "Clear, frost in the morning",
        ),
        (
            "polar night clear mild",
            "Arctic/Longyearbyen",
            3600,
            polar_date,
            day_hours(|_| HourSpec {
                temp_c: 2.0,
                ..HourSpec::clear_night()
            }),
            Some(0.0),
            "Clear",
        ),
        (
            "polar night cloudy",
            "Arctic/Longyearbyen",
            3600,
            polar_date,
            day_hours(|_| HourSpec::cloudy(false)),
            Some(0.0),
            "Cloudy",
        ),
        (
            "rain only in the night",
            "UTC",
            0,
            normal_date,
            day_hours(|h| {
                if (1..5).contains(&h) {
                    HourSpec::rain(1.5, false)
                } else {
                    HourSpec::cloudy((7..19).contains(&h))
                }
            }),
            Some(43_200.0),
            "Rain in the night",
        ),
        (
            "rain in the first night and the evening",
            "UTC",
            0,
            normal_date,
            day_hours(|h| {
                if !(2..21).contains(&h) {
                    HourSpec::rain(1.5, false)
                } else {
                    HourSpec::cloudy((7..19).contains(&h))
                }
            }),
            Some(43_200.0),
            "Rain in the evening",
        ),
        (
            "rain only in the morning",
            "UTC",
            0,
            normal_date,
            day_hours(|h| {
                if (7..11).contains(&h) {
                    HourSpec::rain(1.5, true)
                } else {
                    HourSpec::cloudy((7..19).contains(&h))
                }
            }),
            Some(43_200.0),
            "Rain in the morning",
        ),
        (
            "rain only in the afternoon",
            "UTC",
            0,
            normal_date,
            day_hours(|h| {
                if (13..17).contains(&h) {
                    HourSpec::rain(2.0, true)
                } else {
                    HourSpec::cloudy((7..19).contains(&h))
                }
            }),
            Some(43_200.0),
            "Rain in the afternoon",
        ),
        (
            "rain only in the evening",
            "UTC",
            0,
            normal_date,
            day_hours(|h| {
                if (19..23).contains(&h) {
                    HourSpec::rain(1.5, false)
                } else {
                    HourSpec::cloudy((7..19).contains(&h))
                }
            }),
            Some(43_200.0),
            "Rain in the evening",
        ),
        (
            "rain night and morning until noon",
            "UTC",
            0,
            normal_date,
            day_hours(|h| {
                if h < 11 {
                    HourSpec::rain(1.2, (7..19).contains(&h))
                } else {
                    HourSpec::cloudy((7..19).contains(&h))
                }
            }),
            Some(43_200.0),
            "Rain until noon",
        ),
        (
            "rain morning and afternoon dry by evening",
            "UTC",
            0,
            normal_date,
            day_hours(|h| {
                if (8..17).contains(&h) {
                    HourSpec::rain(1.4, true)
                } else {
                    HourSpec::cloudy((7..19).contains(&h))
                }
            }),
            Some(43_200.0),
            "Rain until the evening",
        ),
        (
            "rain from noon",
            "UTC",
            0,
            normal_date,
            day_hours(|h| {
                if h >= 12 {
                    HourSpec::rain(1.8, (7..19).contains(&h))
                } else {
                    HourSpec::cloudy((7..19).contains(&h))
                }
            }),
            Some(43_200.0),
            "Rain from noon",
        ),
        (
            "steady rain all day",
            "UTC",
            0,
            normal_date,
            day_hours(|h| HourSpec::rain(2.0, (7..19).contains(&h))),
            Some(43_200.0),
            "Rain all day",
        ),
        (
            "intermittent showers all day",
            "UTC",
            0,
            normal_date,
            day_hours(|h| {
                if h % 3 == 0 {
                    HourSpec::rain(1.2, (7..19).contains(&h))
                } else {
                    HourSpec::cloudy((7..19).contains(&h))
                }
            }),
            Some(43_200.0),
            "Rain on and off all day",
        ),
        (
            "steady rain all day with gale",
            "UTC",
            0,
            normal_date,
            day_hours(|h| HourSpec::rain(2.5, (7..19).contains(&h)).with_gale()),
            Some(43_200.0),
            "Rain all day, gale",
        ),
        (
            "trace drizzle low probability stays dry",
            "UTC",
            0,
            normal_date,
            day_hours(|h| {
                let mut s = HourSpec::cloudy((7..19).contains(&h));
                if h == 10 || h == 14 {
                    s.rain_mm = 0.1;
                    s.prob_pct = 10;
                }
                s
            }),
            Some(43_200.0),
            "Cloudy",
        ),
        (
            "snow in the night",
            "UTC",
            0,
            normal_date,
            day_hours(|h| {
                if (1..5).contains(&h) {
                    HourSpec::snow(0.5, false)
                } else {
                    HourSpec::cloudy((7..19).contains(&h))
                }
            }),
            Some(43_200.0),
            "Snow in the night",
        ),
        (
            "snow in the morning",
            "UTC",
            0,
            normal_date,
            day_hours(|h| {
                if (7..11).contains(&h) {
                    HourSpec::snow(0.6, true)
                } else {
                    HourSpec::cloudy((7..19).contains(&h))
                }
            }),
            Some(43_200.0),
            "Snow in the morning",
        ),
        (
            "snow from noon",
            "UTC",
            0,
            normal_date,
            day_hours(|h| {
                if h >= 12 {
                    HourSpec::snow(0.8, (7..19).contains(&h))
                } else {
                    HourSpec::cloudy((7..19).contains(&h))
                }
            }),
            Some(43_200.0),
            "Snow from noon",
        ),
        (
            "snow all day",
            "UTC",
            0,
            normal_date,
            day_hours(|h| HourSpec::snow(0.7, (7..19).contains(&h))),
            Some(43_200.0),
            "Snow all day",
        ),
        (
            "snow on and off all day",
            "UTC",
            0,
            normal_date,
            day_hours(|h| {
                if h % 3 == 0 {
                    HourSpec::snow(0.6, (7..19).contains(&h))
                } else {
                    HourSpec::cloudy((7..19).contains(&h))
                }
            }),
            Some(43_200.0),
            "Snow on and off all day",
        ),
        (
            "sleet all day",
            "UTC",
            0,
            normal_date,
            day_hours(|h| HourSpec::sleet((7..19).contains(&h))),
            Some(43_200.0),
            "Sleet all day",
        ),
        (
            "sleet in the afternoon",
            "UTC",
            0,
            normal_date,
            day_hours(|h| {
                if (13..17).contains(&h) {
                    HourSpec::sleet(true)
                } else {
                    HourSpec::cloudy((7..19).contains(&h))
                }
            }),
            Some(43_200.0),
            "Sleet in the afternoon",
        ),
        (
            "thunderstorms in the afternoon",
            "UTC",
            0,
            normal_date,
            day_hours(|h| {
                if (14..17).contains(&h) {
                    HourSpec::storm(true)
                } else {
                    HourSpec::cloudy((7..19).contains(&h))
                }
            }),
            Some(43_200.0),
            "Thunderstorms in the afternoon",
        ),
        (
            "thunderstorms in the evening with gale",
            "UTC",
            0,
            normal_date,
            day_hours(|h| {
                if (19..22).contains(&h) {
                    HourSpec::storm(false).with_gale()
                } else {
                    HourSpec::cloudy((7..19).contains(&h))
                }
            }),
            Some(43_200.0),
            "Thunderstorms in the evening, gale",
        ),
        (
            "spring forward DST night with rain",
            "Europe/Berlin",
            7200,
            spring_dst,
            (0..23)
                .map(|h| {
                    if h < 4 {
                        HourSpec::rain(1.5, false)
                    } else {
                        HourSpec::cloudy((7..18).contains(&h))
                    }
                })
                .collect(),
            Some(45_000.0),
            "Rain in the night",
        ),
        (
            "fall back DST night with snow",
            "Europe/Berlin",
            3600,
            autumn_dst,
            (0..25)
                .map(|h| {
                    if h < 5 {
                        HourSpec::snow(0.7, false)
                    } else {
                        HourSpec::cloudy((8..17).contains(&h))
                    }
                })
                .collect(),
            Some(36_000.0),
            "Snow in the night",
        ),
    ];

    assert!(rows.len() >= 30);

    for (name, tz, offset_s, day_date, specs, daylight, expected) in rows {
        let (forecast, day) = build_day_forecast(tz, offset_s, day_date, &specs, daylight);

        let got = describe_day(&forecast, &day, ClockFormat::TwentyFour);

        assert_eq!(got, expected, "row {name:?}");
    }
}

#[test]
fn random_forecasts_keep_time_dry_and_sunny_invariants() {
    let mut state: u64 = 0x5EED_CAFE_1234_5678;

    let mut next_u64 = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };

    let base = utc("2026-06-15T00:00:00Z");

    for case in 0..250 {
        let start_hour = (next_u64() % 24) as i64;
        let now = Timestamp::from_second(base.as_second() + start_hour * HOUR_SECONDS).expect("ts");
        let horizon_end = Timestamp::from_second(now.as_second() + 12 * HOUR_SECONDS).expect("ts");
        let all_night = case % 5 == 0;
        let mut quarter_hours = Vec::new();

        for step in 0..24 {
            let s =
                Timestamp::from_second(now.as_second() + step * QUARTER_HOUR_SECONDS).expect("ts");
            let e = Timestamp::from_second(s.as_second() + QUARTER_HOUR_SECONDS).expect("ts");
            let roll = next_u64() % 10;
            let rain = if roll < 3 {
                ((next_u64() % 30) as f32) / 10.0
            } else {
                0.0
            };
            let gust = 10.0 + (next_u64() % 80) as f32;
            let is_day = !all_night
                && ((start_hour + step / 4) % 24 >= 6 && (start_hour + step / 4) % 24 < 20);

            quarter_hours.push(QuarterHour {
                span: Span { start: s, end: e },
                temperature_c: Some(12.0),
                precipitation_mm: rain,
                rain_mm: rain,
                snowfall_cm: 0.0,
                sky: Some(if rain >= PRECIPITATION_TRACE_MM {
                    Sky::Rain
                } else {
                    Sky::Clear
                }),
                wind_speed_kmh: Some(gust * 0.6),
                wind_gusts_kmh: Some(gust),
                is_day: Some(is_day),
            });
        }

        let mut hourly = Vec::new();

        for h in 0..16 {
            let s = Timestamp::from_second(now.as_second() + h * HOUR_SECONDS).expect("ts");
            let e = Timestamp::from_second(s.as_second() + HOUR_SECONDS).expect("ts");
            let roll = next_u64() % 10;
            let rain = if roll < 3 {
                ((next_u64() % 40) as f32) / 10.0
            } else {
                0.0
            };
            let gust = 10.0 + (next_u64() % 80) as f32;
            let is_day = !all_night && ((start_hour + h) % 24 >= 6 && (start_hour + h) % 24 < 20);

            hourly.push(HourPoint {
                span: Span { start: s, end: e },
                temperature_c: 12.0,
                apparent_temperature_c: Some(10.0),
                precipitation_mm: rain,
                precipitation_probability_pct: Some(if rain > 0.0 { 80 } else { 0 }),
                rain_mm: rain,
                snowfall_cm: 0.0,
                sky: if rain >= PRECIPITATION_TRACE_MM {
                    Sky::Rain
                } else {
                    Sky::Clear
                },
                wind_speed_kmh: gust * 0.6,
                wind_gusts_kmh: gust,
                wind_direction_deg: Some(180),
                is_day,
            });
        }

        let forecast = Forecast {
            coords: Coords::new(52.5, 13.4).expect("coords"),
            timezone: "UTC".to_owned(),
            utc_offset_seconds: 0,
            elevation_m: None,
            fetched_at: now,
            current: Current {
                time: now,
                temperature_c: 12.0,
                apparent_temperature_c: 10.0,
                relative_humidity_pct: Some(60),
                is_day: !all_night,
                precipitation_mm: 0.0,
                rain_mm: 0.0,
                snowfall_cm: 0.0,
                sky: Sky::Clear,
                cloud_cover_pct: Some(0),
                pressure_hpa: Some(1012.0),
                wind_speed_kmh: 10.0,
                wind_direction_deg: Some(180),
                wind_gusts_kmh: 15.0,
            },
            quarter_hours,
            hourly,
            daily: Vec::new(),
            air: None,
            warnings: Vec::new(),
            warnings_fetched_at: None,
            warnings_incomplete: false,
        };

        let sentence = describe_now(&forecast, now, ClockFormat::TwentyFour);

        if all_night {
            assert!(
                !sentence.contains("Sunny"),
                "case {case} said Sunny at night: {sentence:?}"
            );
        }

        for mentioned in extract_hh_mm(&sentence) {
            let in_window = is_time_in_window(now, horizon_end, mentioned);

            assert!(
                in_window,
                "case {case} named time {mentioned:?} outside window in {sentence:?}"
            );
        }

        let part_end = Timestamp::from_second(now.as_second() + 4 * HOUR_SECONDS).expect("ts");
        let part_sentence = describe_part(&forecast, now, part_end, ClockFormat::TwentyFour);

        if all_night {
            assert!(
                !part_sentence.contains("Sunny"),
                "case {case} part said Sunny at night: {part_sentence:?}"
            );
        }

        for mentioned in extract_hh_mm(&part_sentence) {
            assert!(
                is_time_in_window(now, part_end, mentioned),
                "case {case} part named time {mentioned:?} outside window in {part_sentence:?}"
            );
        }

        let all_part_wet = forecast
            .quarter_hours
            .iter()
            .filter(|q| q.span.overlaps(now, part_end))
            .all(|q| q.precipitation_mm > PRECIPITATION_TRACE_MM);

        if all_part_wet {
            assert!(
                !part_sentence.to_lowercase().contains("dry"),
                "case {case} said dry while wet throughout: {part_sentence:?}"
            );
        }
    }
}

fn extract_hh_mm(text: &str) -> Vec<(u8, u8)> {
    let bytes = text.as_bytes();
    let mut found = Vec::new();

    if bytes.len() < 5 {
        return found;
    }

    for idx in 0..=bytes.len() - 5 {
        if bytes[idx].is_ascii_digit()
            && bytes[idx + 1].is_ascii_digit()
            && bytes[idx + 2] == b':'
            && bytes[idx + 3].is_ascii_digit()
            && bytes[idx + 4].is_ascii_digit()
        {
            let h = (bytes[idx] - b'0') * 10 + (bytes[idx + 1] - b'0');
            let m = (bytes[idx + 3] - b'0') * 10 + (bytes[idx + 4] - b'0');

            found.push((h, m));
        }
    }

    found
}

fn is_time_in_window(start: Timestamp, end: Timestamp, (h, m): (u8, u8)) -> bool {
    let mut sec = start.as_second();

    while sec <= end.as_second() {
        let rem = sec.rem_euclid(86_400);
        let cur_h = (rem / 3600) as u8;
        let cur_m = ((rem % 3600) / 60) as u8;

        if cur_h == h && cur_m == m {
            return true;
        }

        sec += 60;
    }

    false
}
