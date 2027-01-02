use std::{
    fs::{self, File},
    path::Path,
    time::{Duration, Instant},
};

use jiff::{
    Timestamp, ToSpan,
    civil::{DateTime, date},
    tz::{Offset, TimeZone},
};
use vde_dates::Dates;
use vde_picture::write_a_png;
use vde_programs::own_icons;
use vde_sky::{
    Coords, Units, Warning, WarningCertainty, WarningSeverity, WarningSource, WarningUrgency,
    parse_air_quality, parse_forecast, parse_geocoding,
};
use vde_toolkit::{
    Offscreen, OwnAsked, Steer, Towards,
    config::{Deep, Degrees, Fast, Settings, Tenths, WeatherPlace},
    render::Renderer,
    theme::Appearance,
    wayland::{Pointed, PointerButton},
};

use crate::{
    app::{Message, Weather, key_of_a_place, spot_of},
    asking::Failure,
};

const INTO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/look/weather");
const WIDE: (u32, u32) = (1060, 760);
const NARROW: (u32, u32) = (560, 760);

#[derive(Clone, Copy)]
enum Kind {
    Rest,
    Snow,
    Storm,
}

struct Shown {
    place: WeatherPlace,
    kind: Kind,
    current_temp: f32,
    current_code: u8,
    seed: f32,
}

fn here() -> TimeZone {
    TimeZone::fixed(Offset::constant(1))
}

fn now() -> Timestamp {
    here()
        .to_timestamp(date(2027, 1, 2).at(14, 20, 0, 0))
        .unwrap()
}

fn place(name: &str, region: &str, latitude: f64, longitude: f64) -> WeatherPlace {
    WeatherPlace {
        name: name.to_owned(),
        region: region.to_owned(),
        country_code: "US".to_owned(),
        latitude: Tenths::of(latitude),
        longitude: Tenths::of(longitude),
    }
}

fn place_in(
    name: &str,
    region: &str,
    country_code: &str,
    latitude: f64,
    longitude: f64,
) -> WeatherPlace {
    WeatherPlace {
        name: name.to_owned(),
        region: region.to_owned(),
        country_code: country_code.to_owned(),
        latitude: Tenths::of(latitude),
        longitude: Tenths::of(longitude),
    }
}

fn written(at: DateTime) -> String {
    format!("\"{}\"", at.strftime("%Y-%m-%dT%H:%M"))
}

fn list<T: ToString>(all: impl IntoIterator<Item = T>) -> String {
    let all: Vec<String> = all.into_iter().map(|one| one.to_string()).collect();

    format!("[{}]", all.join(","))
}

fn smoothed(raw: &[f32; 25]) -> [f32; 25] {
    let get = |i: isize| raw[i.clamp(0, 24) as usize];
    let mut out = [0.0; 25];

    for i in 0..25_isize {
        out[i as usize] =
            (get(i - 2) + 2.0 * get(i - 1) + 3.0 * get(i) + 2.0 * get(i + 1) + get(i + 2)) / 9.0;
    }

    out
}

fn wave_temps(base: f32, seed: f32) -> [f32; 25] {
    let mut out = [0.0; 25];

    for (i, slot) in out.iter_mut().enumerate() {
        let f = i as f32;

        *slot = base + (f / 3.1 + seed).sin() * 3.0 + (f / 1.7 + seed * 2.0).sin() * 0.75;
    }

    out
}

fn forecast_json(shown: &Shown) -> String {
    let midnight = date(2027, 1, 2).at(0, 0, 0, 0);
    let hours: Vec<DateTime> = (0..168).map(|hour| midnight + hour.hours()).collect();

    let rest_raw: [f32; 25] = [
        7.0, 7.0, 6.0, 6.0, 5.0, 5.0, 5.0, 5.0, 4.0, 4.0, 4.0, 3.0, 3.0, 2.0, 2.0, 2.0, 2.0, 2.0,
        2.0, 3.0, 3.0, 4.0, 5.0, 6.0, 6.0,
    ];
    let snow_raw: [f32; 25] = [
        -3.0, -3.0, -4.0, -4.0, -5.0, -5.0, -4.0, -4.0, -4.0, -5.0, -5.0, -6.0, -7.0, -8.0, -9.0,
        -9.0, -9.0, -9.0, -8.0, -8.0, -7.0, -5.0, -4.0, -3.0, -3.0,
    ];
    let tuesday_raw: [f32; 25] = [
        1.0, 1.0, 0.0, 0.0, -1.0, -1.0, -1.0, 0.0, 0.0, 1.0, 2.0, 4.0, 5.0, 6.0, 6.0, 6.0, 5.0,
        4.0, 3.0, 3.0, 2.0, 2.0, 1.0, 1.0, 1.0,
    ];
    let rest_temps = smoothed(&rest_raw);
    let snow_temps = smoothed(&snow_raw);
    let tuesday_temps = smoothed(&tuesday_raw);

    let rest_rain: [f32; 24] = [
        0.0, 0.3, 0.9, 1.6, 2.1, 1.7, 1.1, 0.6, 0.3, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
        0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
    ];
    let snow_fall: [f32; 24] = [
        0.0, 0.0, 0.3, 0.8, 1.2, 1.6, 1.4, 1.1, 0.9, 0.5, 0.2, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
        0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
    ];
    let storm_rain: [f32; 24] = [
        1.2, 2.8, 5.5, 8.0, 7.4, 6.0, 4.5, 3.8, 2.2, 1.4, 0.8, 0.4, 0.2, 0.0, 0.0, 0.0, 0.0, 0.0,
        0.3, 0.6, 0.4, 0.0, 0.0, 0.0,
    ];

    let rest_codes: [u8; 25] = [
        3, 3, 61, 61, 63, 61, 61, 61, 61, 3, 3, 2, 2, 0, 0, 0, 0, 0, 2, 2, 2, 0, 0, 2, 2,
    ];
    let snow_codes: [u8; 25] = [
        3, 3, 73, 73, 73, 73, 73, 73, 73, 73, 3, 3, 2, 0, 0, 0, 0, 0, 0, 2, 2, 0, 0, 2, 2,
    ];
    let storm_codes: [u8; 25] = [
        61, 61, 95, 95, 95, 95, 61, 61, 61, 61, 61, 61, 3, 3, 2, 2, 2, 3, 61, 61, 61, 3, 2, 2, 2,
    ];
    let tuesday_codes: [u8; 25] = [
        0, 0, 0, 0, 2, 2, 2, 2, 2, 2, 0, 0, 0, 0, 2, 2, 2, 0, 0, 0, 0, 0, 0, 0, 0,
    ];

    let rest_wind: [f32; 25] = [
        18.0, 20.0, 23.0, 26.0, 28.0, 27.0, 24.0, 21.0, 18.0, 16.0, 14.0, 12.0, 11.0, 10.0, 9.0,
        9.0, 8.0, 8.0, 9.0, 10.0, 11.0, 12.0, 12.0, 12.0, 12.0,
    ];
    let snow_wind: [f32; 25] = [
        14.0, 15.0, 17.0, 18.0, 18.0, 16.0, 15.0, 13.0, 12.0, 11.0, 10.0, 9.0, 8.0, 8.0, 7.0, 7.0,
        7.0, 8.0, 8.0, 9.0, 9.0, 10.0, 10.0, 10.0, 10.0,
    ];
    let storm_wind: [f32; 25] = [
        38.0, 42.0, 51.0, 58.0, 55.0, 49.0, 44.0, 40.0, 36.0, 31.0, 28.0, 25.0, 22.0, 20.0, 18.0,
        17.0, 16.0, 16.0, 18.0, 20.0, 20.0, 19.0, 18.0, 17.0, 17.0,
    ];
    let tuesday_wind: [f32; 25] = [
        9.0, 8.0, 8.0, 7.0, 7.0, 8.0, 9.0, 10.0, 11.0, 11.0, 12.0, 12.0, 13.0, 13.0, 12.0, 11.0,
        10.0, 9.0, 8.0, 8.0, 8.0, 7.0, 7.0, 7.0, 7.0,
    ];

    let is_primary = shown.seed < 0.0;
    let custom_wave = wave_temps(shown.current_temp, shown.seed);

    let temp_at = |hour: usize| -> f32 {
        if (72..=96).contains(&hour) && is_primary {
            return tuesday_temps[hour - 72];
        }

        if let Some(at) = hour.checked_sub(14).filter(|at| *at < 25) {
            if !is_primary {
                return custom_wave[at];
            }

            return match shown.kind {
                Kind::Snow => snow_temps[at],
                Kind::Rest | Kind::Storm => rest_temps[at],
            };
        }

        shown.current_temp
    };

    let felt_at = |hour: usize| -> f32 {
        if hour == 18 && is_primary && matches!(shown.kind, Kind::Rest) {
            return 2.0;
        }

        temp_at(hour) - 3.0
    };

    let rain_at = |hour: usize| -> f32 {
        if !is_primary {
            return 0.0;
        }

        let Some(at) = hour.checked_sub(14).filter(|at| *at < 24) else {
            return 0.0;
        };

        match shown.kind {
            Kind::Rest => rest_rain[at],
            Kind::Storm => storm_rain[at],
            Kind::Snow => 0.0,
        }
    };

    let snow_at = |hour: usize| -> f32 {
        if !is_primary || !matches!(shown.kind, Kind::Snow) {
            return 0.0;
        }

        hour.checked_sub(14)
            .filter(|at| *at < 24)
            .map_or(0.0, |at| snow_fall[at])
    };

    let code_at = |hour: usize| -> u8 {
        if (72..=96).contains(&hour) && is_primary {
            return tuesday_codes[hour - 72];
        }

        if let Some(at) = hour.checked_sub(14).filter(|at| *at < 25) {
            if !is_primary {
                return shown.current_code;
            }

            return match shown.kind {
                Kind::Rest => rest_codes[at],
                Kind::Snow => snow_codes[at],
                Kind::Storm => storm_codes[at],
            };
        }

        shown.current_code
    };

    let wind_at = |hour: usize| -> f32 {
        if (72..=96).contains(&hour) && is_primary {
            return tuesday_wind[hour - 72];
        }

        if let Some(at) = hour.checked_sub(14).filter(|at| *at < 25) {
            return match shown.kind {
                Kind::Rest => rest_wind[at],
                Kind::Snow => snow_wind[at],
                Kind::Storm => storm_wind[at],
            };
        }

        14.0
    };

    let gust_at = |hour: usize| -> f32 {
        if hour == 18 && is_primary && matches!(shown.kind, Kind::Rest) {
            return 47.0;
        }

        if matches!(shown.kind, Kind::Storm) && (14..20).contains(&hour) {
            return 71.0;
        }

        (wind_at(hour) * 1.65).round()
    };

    let chance_at = |hour: usize| -> u8 {
        if (72..=96).contains(&hour) {
            return 5;
        }

        if hour == 18 { 90 } else { 40 }
    };

    let is_day_at = |at: &DateTime| u8::from((9..16).contains(&at.hour()));

    let quarters: Vec<DateTime> = (1..=96)
        .map(|at| midnight + 14.hours() + (at * 15).minutes())
        .collect();
    let quarter_rain = |at: usize| -> f32 {
        match shown.kind {
            Kind::Rest => {
                if (4..36).contains(&at) {
                    0.4
                } else {
                    0.0
                }
            }

            Kind::Storm => {
                if at < 36 {
                    1.2
                } else {
                    0.0
                }
            }

            Kind::Snow => 0.0,
        }
    };
    let quarter_snow = |at: usize| -> f32 {
        if matches!(shown.kind, Kind::Snow) && at < 40 {
            0.3
        } else {
            0.0
        }
    };
    let quarter_code = |at: usize| -> u8 {
        match shown.kind {
            Kind::Rest => {
                if (4..36).contains(&at) {
                    61
                } else {
                    3
                }
            }

            Kind::Snow => {
                if at < 40 {
                    73
                } else {
                    3
                }
            }

            Kind::Storm => {
                if at < 24 {
                    95
                } else if at < 40 {
                    61
                } else {
                    3
                }
            }
        }
    };

    type DailyRow = (u8, i8, i8, f32, f32, u8, f32, f32, u16);

    let days: Vec<_> = (0..7).map(|day| midnight + day.days()).collect();
    let daily: [DailyRow; 7] = match shown.kind {
        Kind::Snow => [
            (73, -3, -9, 0.0, 1.1, 90, 14.0, 34.0, 0),
            (2, -3, -9, 0.0, 0.0, 5, 10.0, 18.0, 180),
            (0, -4, -11, 0.0, 0.0, 0, 9.0, 16.0, 135),
            (2, -2, -8, 0.0, 0.0, 10, 13.0, 22.0, 135),
            (73, 0, -5, 0.0, 4.2, 85, 16.0, 28.0, 225),
            (73, 1, -4, 0.0, 2.0, 70, 15.0, 26.0, 225),
            (3, 0, -5, 0.0, 0.0, 20, 11.0, 19.0, 225),
        ],

        Kind::Storm => [
            (95, 7, 2, 38.0, 0.0, 95, 38.0, 71.0, 225),
            (61, 6, 2, 4.1, 0.0, 70, 24.0, 42.0, 225),
            (61, 8, 3, 12.0, 0.0, 85, 28.0, 48.0, 225),
            (3, 6, -1, 0.0, 0.0, 10, 13.0, 22.0, 135),
            (61, 7, 2, 6.0, 0.0, 80, 22.0, 38.0, 225),
            (73, 2, -2, 0.0, 1.2, 60, 16.0, 28.0, 225),
            (45, 0, -4, 0.0, 0.0, 10, 10.0, 18.0, 225),
        ],

        Kind::Rest => [
            (61, 8, 3, 8.6, 0.0, 85, 18.0, 34.0, 225),
            (2, 7, 2, 0.0, 0.0, 10, 14.0, 24.0, 225),
            (3, 6, 1, 0.6, 0.0, 35, 16.0, 26.0, 225),
            (0, 6, -1, 0.0, 0.0, 5, 13.0, 22.0, 135),
            (61, 7, 2, 6.0, 0.0, 80, 20.0, 34.0, 225),
            (73, 2, -2, 0.0, 1.2, 60, 16.0, 28.0, 225),
            (45, 0, -4, 0.0, 0.0, 10, 10.0, 18.0, 225),
        ],
    };

    let (cur_felt, cur_wind, cur_dir, cur_gust) = match shown.kind {
        Kind::Rest => (4.0, 18.0, 225, 34.0),
        Kind::Snow => (-8.0, 14.0, 0, 34.0),
        Kind::Storm => (2.0, 38.0, 225, 71.0),
    };

    let sun = |hour: i8, minute: i8| {
        list(
            days.iter()
                .map(|day| written(day.date().at(hour, minute, 0, 0))),
        )
    };

    format!(
        concat!(
            "{{\"latitude\":{lat},\"longitude\":{lon},\"elevation\":10.0,",
            "\"utc_offset_seconds\":3600,\"timezone\":\"Europe/Warsaw\",",
            "\"current\":{{\"time\":\"2027-01-02T14:20\",\"temperature_2m\":{cur_t},",
            "\"relative_humidity_2m\":84,\"apparent_temperature\":{cur_felt},\"is_day\":1,",
            "\"precipitation\":0.0,\"rain\":0.0,\"snowfall\":0.0,\"weather_code\":{cur_code},",
            "\"cloud_cover\":90,\"pressure_msl\":1006.0,\"wind_speed_10m\":{cur_wind},",
            "\"wind_direction_10m\":{cur_dir},\"wind_gusts_10m\":{cur_gust}}},",
            "\"minutely_15\":{{\"time\":{q_times},\"precipitation\":{q_rain},",
            "\"rain\":{q_rain},\"snowfall\":{q_snow},\"weather_code\":{q_codes}}},",
            "\"hourly\":{{\"time\":{times},\"temperature_2m\":{temps},",
            "\"apparent_temperature\":{felts},\"precipitation\":{rains},",
            "\"precipitation_probability\":{chances},\"rain\":{rains},\"snowfall\":{snows},",
            "\"weather_code\":{codes},\"wind_speed_10m\":{winds},\"wind_gusts_10m\":{gusts},",
            "\"wind_direction_10m\":{dirs},\"is_day\":{is_day}}},",
            "\"daily\":{{\"time\":{d_times},\"weather_code\":{d_codes},",
            "\"temperature_2m_max\":{d_highs},\"temperature_2m_min\":{d_lows},",
            "\"sunrise\":{sunrise},\"sunset\":{sunset},\"daylight_duration\":{light},",
            "\"precipitation_sum\":{d_sums},\"snowfall_sum\":{d_snows},",
            "\"precipitation_probability_max\":{d_chances},\"wind_speed_10m_max\":{d_winds},",
            "\"wind_gusts_10m_max\":{d_gusts},\"wind_direction_10m_dominant\":{d_dirs}}}}}"
        ),
        lat = shown.place.latitude.degrees(),
        lon = shown.place.longitude.degrees(),
        cur_t = shown.current_temp,
        cur_felt = cur_felt,
        cur_code = shown.current_code,
        cur_wind = cur_wind,
        cur_dir = cur_dir,
        cur_gust = cur_gust,
        q_times = list(quarters.iter().map(|at| written(*at))),
        q_rain = list((0..96).map(quarter_rain)),
        q_snow = list((0..96).map(quarter_snow)),
        q_codes = list((0..96).map(quarter_code)),
        times = list(hours.iter().map(|at| written(*at))),
        temps = list((0..168).map(temp_at)),
        felts = list((0..168).map(felt_at)),
        rains = list((0..168).map(rain_at)),
        chances = list((0..168).map(chance_at)),
        snows = list((0..168).map(snow_at)),
        codes = list((0..168).map(code_at)),
        winds = list((0..168).map(wind_at)),
        gusts = list((0..168).map(gust_at)),
        dirs = list((0..168).map(|_| 225)),
        is_day = list(hours.iter().map(is_day_at)),
        d_times = list(days.iter().map(|day| format!("\"{}\"", day.date()))),
        d_codes = list(daily.iter().map(|d| d.0)),
        d_highs = list(daily.iter().map(|d| d.1)),
        d_lows = list(daily.iter().map(|d| d.2)),
        sunrise = sun(8, 57),
        sunset = sun(15, 38),
        light = list((0..7).map(|_| 24_060)),
        d_sums = list(daily.iter().map(|d| d.3)),
        d_snows = list(daily.iter().map(|d| d.4)),
        d_chances = list(daily.iter().map(|d| d.5)),
        d_winds = list(daily.iter().map(|d| d.6)),
        d_gusts = list(daily.iter().map(|d| d.7)),
        d_dirs = list(daily.iter().map(|d| d.8)),
    )
}

const AIR_JSON: &str = r#"{"current":{"european_aqi":31,"pm2_5":6.0,"pm10":11.0,"ozone":58.0,"nitrogen_dioxide":14.0,"alder_pollen":35.0,"birch_pollen":0.0,"grass_pollen":0.0,"mugwort_pollen":0.0,"olive_pollen":0.0,"ragweed_pollen":0.0}}"#;

const NORTH_FOUND: &str = r#"{"results":[
    {"id":1,"name":"Northport","latitude":45.1,"longitude":-85.6,"admin1":"Michigan","country":"United States"},
    {"id":2,"name":"Northwick","latitude":51.9,"longitude":-2.1,"admin1":"Gloucestershire","country":"United Kingdom"},
    {"id":3,"name":"North Berwick","latitude":56.1,"longitude":-2.7,"admin1":"East Lothian","country":"United Kingdom"},
    {"id":4,"name":"Northeim","latitude":51.7,"longitude":10.0,"admin1":"Lower Saxony","country":"Germany"},
    {"id":5,"name":"North Platte","latitude":41.1,"longitude":-100.8,"admin1":"Nebraska","country":"United States"},
    {"id":6,"name":"Northam","latitude":-31.7,"longitude":116.7,"admin1":"Western Australia","country":"Australia"},
    {"id":7,"name":"Northallerton","latitude":54.3,"longitude":-1.4,"admin1":"North Yorkshire","country":"United Kingdom"},
    {"id":8,"name":"Northwest Harbour","latitude":58.2,"longitude":-5.1,"admin1":"Skerry Coast"}
]}"#;

fn four(kind: Kind) -> Vec<Shown> {
    let (first_t, first_code) = match kind {
        Kind::Rest => (7.0, 3),
        Kind::Snow => (-3.0, 3),
        Kind::Storm => (7.0, 95),
    };

    vec![
        Shown {
            place: place("Northport", "Skerry Coast", 58.4, -5.2),
            kind,
            current_temp: first_t,
            current_code: first_code,
            seed: -1.0,
        },
        Shown {
            place: place("Skagen", "North Jutland", 57.7, 10.6),
            kind: Kind::Rest,
            current_temp: 5.0,
            current_code: 61,
            seed: 5.0,
        },
        Shown {
            place: place("Lakeside Cabin", "Nordland", 67.2, 14.4),
            kind: Kind::Rest,
            current_temp: -3.0,
            current_code: 73,
            seed: 7.0,
        },
        Shown {
            place: place("Valparaíso", "Chile", -33.0, -71.6),
            kind: Kind::Rest,
            current_temp: 19.0,
            current_code: 2,
            seed: 17.0,
        },
    ]
}

fn many() -> Vec<Shown> {
    vec![
        Shown {
            place: place(
                "Northport Harbour and the Outer Skerries",
                "Skerry Coast",
                58.4,
                -5.2,
            ),
            kind: Kind::Storm,
            current_temp: 7.0,
            current_code: 95,
            seed: -1.0,
        },
        Shown {
            place: place("Llanfairpwllgwyngyll", "Wales", 53.2, -4.2),
            kind: Kind::Rest,
            current_temp: 9.0,
            current_code: 61,
            seed: 5.0,
        },
        Shown {
            place: place("Þingeyjarsveit", "Iceland", 65.7, -17.3),
            kind: Kind::Rest,
            current_temp: -2.0,
            current_code: 73,
            seed: 7.0,
        },
        Shown {
            place: place("東かがわ市", "Japan", 34.2, 134.4),
            kind: Kind::Rest,
            current_temp: 11.0,
            current_code: 0,
            seed: 9.0,
        },
        Shown {
            place: place("Санкт\u{2011}Петербург", "Russia", 59.9, 30.3),
            kind: Kind::Rest,
            current_temp: -6.0,
            current_code: 73,
            seed: 11.0,
        },
        Shown {
            place: place("Port Elizabeth Bay", "South Africa", -33.9, 25.6),
            kind: Kind::Rest,
            current_temp: 24.0,
            current_code: 0,
            seed: 13.0,
        },
        Shown {
            place: place("Lakeside Cabin", "Nordland", 67.2, 14.4),
            kind: Kind::Rest,
            current_temp: -3.0,
            current_code: 3,
            seed: 15.0,
        },
        Shown {
            place: place("Valparaíso", "Chile", -33.0, -71.6),
            kind: Kind::Rest,
            current_temp: 19.0,
            current_code: 2,
            seed: 17.0,
        },
        Shown {
            place: place("Skagen", "North Jutland", 57.7, 10.6),
            kind: Kind::Rest,
            current_temp: 5.0,
            current_code: 61,
            seed: 19.0,
        },
        Shown {
            place: place("Reykjahlíð", "Iceland", 65.6, -16.9),
            kind: Kind::Rest,
            current_temp: -4.0,
            current_code: 73,
            seed: 21.0,
        },
        Shown {
            place: place("Queenstown Lakes District", "New Zealand", -45.0, 168.7),
            kind: Kind::Rest,
            current_temp: 17.0,
            current_code: 2,
            seed: 23.0,
        },
        Shown {
            place: place("Old Harbour", "Coast", 35.1, 25.1),
            kind: Kind::Rest,
            current_temp: 28.0,
            current_code: 95,
            seed: 25.0,
        },
        Shown {
            place: place("Birchfield", "Highlands", 57.1, -3.5),
            kind: Kind::Rest,
            current_temp: 4.0,
            current_code: 45,
            seed: 27.0,
        },
    ]
}

fn build_window(
    renderer: &Renderer,
    appearance: Appearance,
    text_size: f64,
    (width, height): (u32, u32),
    all: &[Shown],
    fetched_at: Timestamp,
) -> Offscreen<Weather> {
    let mut settings = Settings {
        appearance,
        ..Settings::default()
    };

    settings.text.size = text_size;
    settings.weather.temperature = Some(Degrees::Celsius);
    settings.weather.wind = Some(Fast::KilometresAnHour);
    settings.weather.precipitation = Some(Deep::Millimetres);
    settings.weather.places = all.iter().map(|shown| shown.place.clone()).collect();

    let mut app = Weather::default();

    app.frozen = Some(now());
    app.here = here();

    let measure = Offscreen::<Weather>::measure_of(renderer, &settings);
    let mut window = Offscreen::of(app, &settings, measure);

    window.is_sized(width, height);
    window.says(Message::OwnIcons(
        own_icons::drawn(own_icons::WEATHER, 18, None),
        None,
    ));
    window.app_mut().telling.dates = Dates::default();
    window.app_mut().telling.units = Units::default();

    for shown in all {
        let (latitude, longitude) = spot_of(&shown.place);

        let coords = Coords::new(f64::from(latitude) / 10.0, f64::from(longitude) / 10.0).unwrap();
        let mut forecast = parse_forecast(forecast_json(shown).as_bytes(), fetched_at).unwrap();

        forecast.coords = coords;
        forecast.air = Some(parse_air_quality(AIR_JSON.as_bytes()).unwrap());
        forecast.warnings_fetched_at = Some(fetched_at);
        window.says(Message::Answered(coords, Ok(Box::new(forecast))));
    }

    window
}

fn save(renderer: &Renderer, name: &str, window: &mut Offscreen<Weather>) {
    window.waits(Duration::from_secs(1));

    let pixels = window.pictured(renderer).unwrap();
    let path = Path::new(INTO).join(format!("{name}.png"));

    write_a_png(&pixels, File::create(path).unwrap()).unwrap();
}

#[test]
#[ignore = "needs a GPU"]
fn the_window_in_all_its_states() {
    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();
    let at = now();
    let eleven_twenty = Timestamp::from_second(at.as_second() - 3 * 3600).unwrap();

    let mut rest_dark = build_window(
        &renderer,
        Appearance::Dark,
        1.0,
        WIDE,
        &four(Kind::Rest),
        at,
    );

    save(&renderer, "a-at-rest-dark", &mut rest_dark);

    let mut rest_light = build_window(
        &renderer,
        Appearance::Light,
        1.0,
        WIDE,
        &four(Kind::Rest),
        at,
    );

    save(&renderer, "a-at-rest-light", &mut rest_light);

    let mut rest_narrow = build_window(
        &renderer,
        Appearance::Dark,
        1.0,
        NARROW,
        &four(Kind::Rest),
        at,
    );

    save(&renderer, "a-at-rest-narrow-dark", &mut rest_narrow);

    let chart = rest_dark.app().chart.get();
    let (px, py) = rest_dark.on_the_surface((chart.x + chart.width * 4.0 / 24.0, chart.y + 120.0));

    rest_dark.points(Pointed::Moved { x: px - 1.0, y: py });
    rest_dark.points(Pointed::Moved { x: px, y: py });

    assert_eq!(rest_dark.app().pointed, Some(4));

    save(&renderer, "a-pointed-at-dark", &mut rest_dark);

    let mut day_dark = build_window(
        &renderer,
        Appearance::Dark,
        1.0,
        WIDE,
        &four(Kind::Rest),
        at,
    );

    day_dark.says(Message::PicksDay(3));
    save(&renderer, "a-another-day-dark", &mut day_dark);

    let mut day_light = build_window(
        &renderer,
        Appearance::Light,
        1.0,
        WIDE,
        &four(Kind::Rest),
        at,
    );

    day_light.says(Message::PicksDay(3));
    save(&renderer, "a-another-day-light", &mut day_light);

    let mut menu_light = build_window(
        &renderer,
        Appearance::Light,
        1.0,
        WIDE,
        &four(Kind::Rest),
        at,
    );

    menu_light.waits(Duration::from_secs(1));

    let first_key = key_of_a_place(&menu_light.app().places[0]);
    let row_rect = menu_light.lies_where(&first_key).unwrap();
    let (mx, my) = menu_light.on_the_surface((row_rect.x + 120.0, row_rect.y + 22.0));

    menu_light.points(Pointed::Moved { x: mx - 1.0, y: my });
    menu_light.points(Pointed::Moved { x: mx, y: my });
    menu_light.points(Pointed::Pressed {
        button: PointerButton::Right,
        at: 1,
    });
    save(&renderer, "a-right-click-light", &mut menu_light);

    let mut search_dark = build_window(
        &renderer,
        Appearance::Dark,
        1.0,
        WIDE,
        &four(Kind::Rest),
        at,
    );

    search_dark.says(Message::Seeks);
    search_dark.says(Message::Typed("north".to_owned()));
    search_dark.says(Message::Found(
        1,
        Ok(parse_geocoding(NORTH_FOUND.as_bytes()).unwrap()),
    ));
    search_dark.says(Message::Previews(1));

    let northwick_shown = Shown {
        place: place("Northwick", "Gloucestershire, United Kingdom", 51.9, -2.1),
        kind: Kind::Rest,
        current_temp: 7.0,
        current_code: 3,
        seed: -1.0,
    };
    let nw_coords = Coords::new(51.9, -2.1).unwrap();
    let mut nw_forecast = parse_forecast(forecast_json(&northwick_shown).as_bytes(), at).unwrap();

    nw_forecast.coords = nw_coords;
    nw_forecast.air = Some(parse_air_quality(AIR_JSON.as_bytes()).unwrap());
    search_dark.says(Message::Answered(nw_coords, Ok(Box::new(nw_forecast))));
    save(&renderer, "a-search-dark", &mut search_dark);

    let mut air_dark = build_window(
        &renderer,
        Appearance::Dark,
        1.0,
        WIDE,
        &four(Kind::Rest),
        at,
    );

    air_dark.says(Message::OpensAir);
    save(&renderer, "a-air-and-pollen-dark", &mut air_dark);

    let mut air_narrow = build_window(
        &renderer,
        Appearance::Dark,
        1.0,
        NARROW,
        &four(Kind::Rest),
        at,
    );

    air_narrow.says(Message::OpensAir);
    save(&renderer, "a-air-and-pollen-narrow-dark", &mut air_narrow);

    let mut snow_light = build_window(
        &renderer,
        Appearance::Light,
        1.0,
        WIDE,
        &four(Kind::Snow),
        at,
    );

    save(&renderer, "a-snow-light", &mut snow_light);

    let mut offline_dark = build_window(
        &renderer,
        Appearance::Dark,
        1.0,
        WIDE,
        &four(Kind::Rest),
        eleven_twenty,
    );
    let coords = Coords::new(58.4, -5.2).unwrap();

    offline_dark.says(Message::Answered(coords, Err(Failure::NoNetwork)));
    save(&renderer, "a-offline-dark", &mut offline_dark);

    let mut full_dark = build_window(&renderer, Appearance::Dark, 1.0, WIDE, &many(), at);

    save(&renderer, "a-very-full-dark", &mut full_dark);

    let mut settings_dark = build_window(
        &renderer,
        Appearance::Dark,
        1.0,
        WIDE,
        &four(Kind::Rest),
        at,
    );

    settings_dark.says(Message::Own(OwnAsked::Open));
    save(&renderer, "a-settings-dark", &mut settings_dark);

    let mut empty_dark = build_window(&renderer, Appearance::Dark, 1.0, WIDE, &[], at);

    save(&renderer, "a-empty-dark", &mut empty_dark);

    let mut large_dark = build_window(
        &renderer,
        Appearance::Dark,
        1.5,
        WIDE,
        &four(Kind::Rest),
        at,
    );

    save(&renderer, "a-large-dark", &mut large_dark);
}

fn sample_warnings(at: Timestamp, count: usize) -> Vec<Warning> {
    let onset = Timestamp::from_second(at.as_second() - 2 * 3600).unwrap();
    let all = vec![
        Warning {
            id: "w-extreme".to_owned(),
            source: WarningSource::Nws,
            event: "Storm Warning".to_owned(),
            severity: WarningSeverity::Extreme,
            certainty: WarningCertainty::Observed,
            urgency: WarningUrgency::Immediate,
            area: "Northport and Outer Skerries".to_owned(),
            sent: onset,
            onset: Some(onset),
            expires: Timestamp::from_second(at.as_second() + 4 * 3600).unwrap(),
            headline: Some("Severe coastal storm with gusts over 110 km/h".to_owned()),
            description: "Damaging southwest gales with gusts over 110 km/h and heavy rain are moving across the coast.".to_owned(),
            instruction: Some("Stay indoors and keep away from exposed headlands and harbour walls.".to_owned()),
            sender: "National Weather Service".to_owned(),
            link: Some("https://www.weather.gov/alerts/example".to_owned()),
            language: Some("en-US".to_owned()),
        },
        Warning {
            id: "w-severe".to_owned(),
            source: WarningSource::Nws,
            event: "Gale Warning".to_owned(),
            severity: WarningSeverity::Severe,
            certainty: WarningCertainty::Likely,
            urgency: WarningUrgency::Expected,
            area: "Skerry Coast".to_owned(),
            sent: onset,
            onset: Some(onset),
            expires: Timestamp::from_second(at.as_second() + 6 * 3600).unwrap(),
            headline: Some("Southwest gales with gusts up to 95 km/h".to_owned()),
            description: "Strong southwest winds of 65 to 75 km/h with gusts up to 95 km/h are expected along exposed coasts through the evening.".to_owned(),
            instruction: Some("Secure loose outdoor objects and avoid coastal paths.".to_owned()),
            sender: "National Weather Service".to_owned(),
            link: Some("https://www.weather.gov/alerts/example-2".to_owned()),
            language: Some("en-US".to_owned()),
        },
        Warning {
            id: "w-severe-rain".to_owned(),
            source: WarningSource::Nws,
            event: "Heavy Rain Warning".to_owned(),
            severity: WarningSeverity::Severe,
            certainty: WarningCertainty::Likely,
            urgency: WarningUrgency::Expected,
            area: "Skerry Coast".to_owned(),
            sent: onset,
            onset: Some(Timestamp::from_second(at.as_second() + 3600).unwrap()),
            expires: Timestamp::from_second(at.as_second() + 9 * 3600).unwrap(),
            headline: None,
            description: "40 to 60 mm of rain expected within 6 hours.".to_owned(),
            instruction: None,
            sender: "National Weather Service".to_owned(),
            link: None,
            language: Some("en-US".to_owned()),
        },
        Warning {
            id: "w-moderate".to_owned(),
            source: WarningSource::Nws,
            event: "Coastal Flood Advisory".to_owned(),
            severity: WarningSeverity::Moderate,
            certainty: WarningCertainty::Possible,
            urgency: WarningUrgency::Future,
            area: "Low-lying Harbour Roads".to_owned(),
            sent: onset,
            onset: Some(onset),
            expires: Timestamp::from_second(at.as_second() + 10 * 3600).unwrap(),
            headline: None,
            description: "Minor flooding around high tide in low-lying shoreline roads.".to_owned(),
            instruction: None,
            sender: "National Weather Service".to_owned(),
            link: None,
            language: Some("en-US".to_owned()),
        },
        Warning {
            id: "w-minor".to_owned(),
            source: WarningSource::Nws,
            event: "Frost Advisory".to_owned(),
            severity: WarningSeverity::Minor,
            certainty: WarningCertainty::Possible,
            urgency: WarningUrgency::Future,
            area: "Inland Valleys".to_owned(),
            sent: onset,
            onset: Some(Timestamp::from_second(at.as_second() + 8 * 3600).unwrap()),
            expires: Timestamp::from_second(at.as_second() + 16 * 3600).unwrap(),
            headline: None,
            description: "Patchy frost overnight in sheltered valleys.".to_owned(),
            instruction: None,
            sender: "National Weather Service".to_owned(),
            link: None,
            language: Some("en-US".to_owned()),
        },
    ];

    all.into_iter().take(count).collect()
}

fn set_warnings(
    window: &mut Offscreen<Weather>,
    shown: &Shown,
    at: Timestamp,
    warnings: Vec<Warning>,
    incomplete: bool,
) {
    let coords = Coords::new(
        shown.place.latitude.degrees(),
        shown.place.longitude.degrees(),
    )
    .unwrap();
    let mut forecast = parse_forecast(forecast_json(shown).as_bytes(), at).unwrap();

    forecast.coords = coords;
    forecast.air = Some(parse_air_quality(AIR_JSON.as_bytes()).unwrap());
    forecast.warnings = warnings;
    forecast.warnings_fetched_at = Some(at);
    forecast.warnings_incomplete = incomplete;
    window.says(Message::Answered(coords, Ok(Box::new(forecast))));
}

#[test]
#[ignore = "needs a GPU"]
fn the_window_with_warnings_in_all_looks() {
    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();
    let at = now();
    let places = four(Kind::Storm);

    for (tag, appearance) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
        let mut none = build_window(&renderer, appearance, 1.0, WIDE, &places, at);

        save(&renderer, &format!("a-warnings-none-{tag}"), &mut none);

        let mut one = build_window(&renderer, appearance, 1.0, WIDE, &places, at);

        set_warnings(&mut one, &places[0], at, sample_warnings(at, 1), false);
        save(&renderer, &format!("a-warnings-one-{tag}"), &mut one);

        one.says(Message::TogglesWarning("w-extreme".to_owned()));
        save(&renderer, &format!("a-warnings-unfolded-{tag}"), &mut one);

        let mut five = build_window(&renderer, appearance, 1.0, WIDE, &places, at);

        set_warnings(&mut five, &places[0], at, sample_warnings(at, 5), false);
        save(&renderer, &format!("a-warnings-five-{tag}"), &mut five);

        let mut narrow = build_window(&renderer, appearance, 1.0, NARROW, &places, at);

        set_warnings(&mut narrow, &places[0], at, sample_warnings(at, 2), false);
        narrow.says(Message::TogglesWarning("w-extreme".to_owned()));
        save(&renderer, &format!("a-warnings-narrow-{tag}"), &mut narrow);
    }

    let mut large = build_window(&renderer, Appearance::Light, 2.0, WIDE, &places, at);

    set_warnings(&mut large, &places[0], at, sample_warnings(at, 1), false);
    large.says(Message::TogglesWarning("w-extreme".to_owned()));
    save(&renderer, "a-warnings-large-light", &mut large);

    let mut quiet_places = four(Kind::Rest);

    quiet_places[0].place = place_in("Valparaíso", "Chile", "CL", -33.0, -71.6);

    let mut quiet = build_window(&renderer, Appearance::Dark, 1.0, WIDE, &quiet_places, at);

    save(&renderer, "a-warnings-quiet-dark", &mut quiet);
}

#[test]
#[ignore = "measures time, run it optimised"]
fn the_full_page_is_laid_out_and_drawn_within_its_budget() {
    const FRAMES: usize = 90;
    const WARMING: usize = 10;
    const BUDGET: Duration = Duration::from_micros(if cfg!(debug_assertions) { 3000 } else { 300 });

    let renderer = Renderer::open_to_draw().unwrap();
    let mut page = build_window(&renderer, Appearance::Dark, 1.0, WIDE, &many(), now());

    page.says(Message::Steps(Steer::Moves(Towards::Right)));

    let mut took: Vec<Duration> = (0..FRAMES + WARMING)
        .map(|_| {
            let began = Instant::now();

            page.says(Message::Unfolds(false));
            began.elapsed()
        })
        .skip(WARMING)
        .collect();

    took.sort_unstable();

    let median = took[FRAMES / 2];

    eprintln!("median {median:?}, worst {:?}", took[FRAMES - 1]);

    assert!(median < BUDGET, "{median:?}");
}
