use jiff::{
    Timestamp, ToSpan,
    civil::{DateTime, date},
    tz::{Offset, TimeZone},
};
use vde_toolkit::config::{Tenths, WeatherPlace};

pub const TEMPERATURES: [i8; 24] = [
    9, 9, 8, 7, 6, 6, 6, 5, 5, 4, 4, 4, 4, 4, 5, 5, 5, 5, 6, 6, 7, 7, 7, 6,
];
const RAIN: [f32; 24] = [
    0.0, 0.2, 0.9, 1.8, 3.2, 2.6, 2.1, 1.4, 0.6, 0.3, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.4, 0.8, 1.2,
    1.5, 1.1, 0.8, 0.5, 0.3,
];
const GUSTS: [u8; 24] = [
    38, 42, 48, 56, 66, 70, 72, 74, 72, 70, 68, 66, 58, 50, 44, 40, 38, 36, 38, 40, 42, 40, 36, 34,
];
const DAYS: [(u8, i8, i8, f32, f32); 7] = [
    (61, 10, 3, 14.0, 0.0),
    (63, 7, 3, 11.0, 0.0),
    (2, 5, 0, 0.0, 0.0),
    (0, 3, -2, 0.0, 0.0),
    (73, 1, -3, 3.0, 4.0),
    (3, 4, 0, 0.0, 0.0),
    (61, 8, 3, 6.0, 0.0),
];

#[derive(Clone, Copy, Debug)]
pub struct Weather {
    pub zone: &'static str,
    pub offset: i32,
    pub warmer: i8,
    pub code: u8,
    pub is_wet_soon: bool,
    pub has_a_sunrise: bool,
}

impl Default for Weather {
    fn default() -> Self {
        Self {
            zone: "Europe/Warsaw",
            offset: 3600,
            warmer: 0,
            code: 3,
            is_wet_soon: false,
            has_a_sunrise: true,
        }
    }
}

pub fn here() -> TimeZone {
    TimeZone::fixed(Offset::constant(1))
}

pub fn now() -> Timestamp {
    here()
        .to_timestamp(date(2027, 1, 2).at(14, 0, 0, 0))
        .unwrap()
}

pub fn place(name: &str, latitude: f64, longitude: f64) -> WeatherPlace {
    WeatherPlace {
        name: name.to_owned(),
        region: "Northshire".to_owned(),
        country_code: String::new(),
        latitude: Tenths::of(latitude),
        longitude: Tenths::of(longitude),
    }
}

pub fn place_in(name: &str, country_code: &str, latitude: f64, longitude: f64) -> WeatherPlace {
    WeatherPlace {
        name: name.to_owned(),
        region: "Northshire".to_owned(),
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

impl Weather {
    pub fn forecast(self) -> String {
        let midnight = date(2027, 1, 2).at(0, 0, 0, 0);
        let hours: Vec<DateTime> = (0..168).map(|hour| midnight + hour.hours()).collect();
        let since_now = |hour: usize| hour.checked_sub(14).filter(|at| *at < 24);
        let temperature = |hour: usize| {
            since_now(hour).map_or(4, |at| i32::from(TEMPERATURES[at])) + i32::from(self.warmer)
        };
        let rain = |hour: usize| since_now(hour).map_or(0.0, |at| RAIN[at]);
        let gust = |hour: usize| since_now(hour).map_or(30, |at| GUSTS[at]);
        let is_day = |at: &DateTime| u8::from((9..16).contains(&at.hour()));
        let quarters: Vec<DateTime> = (1..=96)
            .map(|at| midnight + 14.hours() + (at * 15).minutes())
            .collect();
        let quarter_rain = |at: usize| {
            if self.is_wet_soon && at >= 6 {
                0.4 + 0.2 * (at % 5) as f32
            } else {
                0.0
            }
        };
        let days: Vec<_> = (0..7).map(|day| midnight + day.days()).collect();
        let sun = |hour: i8, minute: i8| {
            list(days.iter().map(|day| {
                if self.has_a_sunrise {
                    written(day.date().at(hour, minute, 0, 0))
                } else {
                    "null".to_owned()
                }
            }))
        };

        format!(
            concat!(
                "{{\"latitude\":56.4,\"longitude\":-5.5,\"elevation\":10.0,",
                "\"utc_offset_seconds\":{offset},\"timezone\":\"{zone}\",",
                "\"current\":{{\"time\":\"2027-01-02T14:00\",\"temperature_2m\":{now},",
                "\"relative_humidity_2m\":78,\"apparent_temperature\":{felt},\"is_day\":1,",
                "\"precipitation\":0.0,\"rain\":0.0,\"snowfall\":0.0,\"weather_code\":{code},",
                "\"cloud_cover\":90,\"pressure_msl\":1004.0,\"wind_speed_10m\":38.0,",
                "\"wind_direction_10m\":225,\"wind_gusts_10m\":38.0}},",
                "\"minutely_15\":{{\"time\":{quarter_times},\"precipitation\":{quarter_rain},",
                "\"rain\":{quarter_rain},\"snowfall\":{quarter_snow},\"weather_code\":{quarter_codes}}},",
                "\"hourly\":{{\"time\":{times},\"temperature_2m\":{temperatures},",
                "\"apparent_temperature\":{felts},\"precipitation\":{rains},",
                "\"precipitation_probability\":{chances},\"rain\":{rains},\"snowfall\":{snows},",
                "\"weather_code\":{codes},\"wind_speed_10m\":{winds},\"wind_gusts_10m\":{gusts},",
                "\"wind_direction_10m\":{directions},\"is_day\":{is_day}}},",
                "\"daily\":{{\"time\":{day_times},\"weather_code\":{day_codes},",
                "\"temperature_2m_max\":{highs},\"temperature_2m_min\":{lows},",
                "\"sunrise\":{sunrise},\"sunset\":{sunset},\"daylight_duration\":{light},",
                "\"precipitation_sum\":{sums},\"snowfall_sum\":{snow_sums},",
                "\"precipitation_probability_max\":{day_chances},\"wind_speed_10m_max\":{day_winds},",
                "\"wind_gusts_10m_max\":{day_gusts},\"wind_direction_10m_dominant\":{day_directions}}}}}"
            ),
            offset = self.offset,
            zone = self.zone,
            now = temperature(14),
            felt = temperature(14) - 4,
            code = self.code,
            quarter_times = list(quarters.iter().map(|at| written(*at))),
            quarter_rain = list((0..96).map(quarter_rain)),
            quarter_snow = list((0..96).map(|_| 0.0)),
            quarter_codes = list((0..96).map(|_| 3)),
            times = list(hours.iter().map(|at| written(*at))),
            temperatures = list((0..168).map(temperature)),
            felts =
                list((0..168).map(|hour| { temperature(hour) - if hour == 21 { 7 } else { 4 } })),
            rains = list((0..168).map(rain)),
            chances = list((0..168).map(|_| 80)),
            snows = list((0..168).map(|_| 0.0)),
            codes = list((0..168).map(|hour| if rain(hour) > 0.0 { 63 } else { 3 })),
            winds = list((0..168).map(|_| 38)),
            gusts = list((0..168).map(gust)),
            directions = list((0..168).map(|_| 225)),
            is_day = list(hours.iter().map(is_day)),
            day_times = list(days.iter().map(|day| format!("\"{}\"", day.date()))),
            day_codes = list(DAYS.iter().map(|day| day.0)),
            highs = list(DAYS.iter().map(|day| day.1 + self.warmer)),
            lows = list(DAYS.iter().map(|day| day.2 + self.warmer)),
            sunrise = sun(8, 14),
            sunset = sun(16, 2),
            light = list((0..7).map(|_| if self.has_a_sunrise { 28_000 } else { 0 })),
            sums = list(DAYS.iter().map(|day| day.3)),
            snow_sums = list(DAYS.iter().map(|day| day.4)),
            day_chances = list((0..7).map(|_| 80)),
            day_winds = list((0..7).map(|_| 38)),
            day_gusts = list((0..7).map(|_| 50)),
            day_directions = list((0..7).map(|_| 225)),
        )
    }
}

pub const AIR: &str = r#"{"current":{"european_aqi":14,"alder_pollen":8.0,"birch_pollen":0.0}}"#;

pub const FOUND: &str = r#"{"results":[
    {"id":1,"name":"Elmsby","latitude":55.12,"longitude":-2.04,"admin1":"Northshire"},
    {"id":2,"name":"Elmshaven","latitude":61.2,"longitude":6.4,"admin1":"Lake District of Aurland"},
    {"id":3,"name":"Elmstead Market","latitude":51.9,"longitude":1.0,"admin1":"Kingsford"}
]}"#;
