use std::time::Duration;

use jiff::Timestamp;
use vde_fetching::{Address, Answer, Proxies, Request, Requests, Stop, Trust};

use crate::{
    Coords, Error, Forecast, ForecastCache, Malformed, Place,
    parse::{parse_air_quality, parse_forecast, parse_geocoding, parse_service_error},
};

pub const USER_AGENT: &str = concat!("vde-sky/", env!("CARGO_PKG_VERSION"));
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(15);
pub const MAX_RESPONSE_BYTES: usize = 512 * 1024;
pub const FORECAST_DAYS: u8 = 7;
pub const FORECAST_QUARTER_HOURS: u16 = 96;
pub const GEOCODING_COUNT: u8 = 10;

const CURRENT_FIELDS: &str = "temperature_2m,relative_humidity_2m,apparent_temperature,is_day,precipitation,rain,snowfall,weather_code,cloud_cover,pressure_msl,wind_speed_10m,wind_direction_10m,wind_gusts_10m";
const MINUTELY_15_FIELDS: &str =
    "temperature_2m,precipitation,rain,snowfall,weather_code,wind_speed_10m,wind_gusts_10m,is_day";
const HOURLY_FIELDS: &str = "temperature_2m,apparent_temperature,precipitation,precipitation_probability,rain,snowfall,weather_code,wind_speed_10m,wind_gusts_10m,wind_direction_10m,is_day";
const DAILY_FIELDS: &str = "weather_code,temperature_2m_max,temperature_2m_min,sunrise,sunset,daylight_duration,precipitation_sum,snowfall_sum,precipitation_probability_max,wind_speed_10m_max,wind_gusts_10m_max,wind_direction_10m_dominant";
const AIR_QUALITY_FIELDS: &str = "european_aqi,us_aqi,pm2_5,pm10,ozone,nitrogen_dioxide,alder_pollen,birch_pollen,grass_pollen,mugwort_pollen,olive_pollen,ragweed_pollen";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoints {
    pub forecast: String,
    pub air_quality: String,
    pub geocoding: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            forecast: "https://api.open-meteo.com/v1/forecast".to_owned(),
            air_quality: "https://air-quality-api.open-meteo.com/v1/air-quality".to_owned(),
            geocoding: "https://geocoding-api.open-meteo.com/v1/search".to_owned(),
        }
    }
}

pub struct SkyClient {
    requests: Requests,
    endpoints: Endpoints,
    timeout: Duration,
    max_bytes: usize,
    cache: Option<ForecastCache>,
}

impl SkyClient {
    pub fn new(proxies: Proxies, trust: Trust, cache: Option<ForecastCache>) -> Self {
        Self {
            requests: Requests::new(proxies, trust),
            endpoints: Endpoints::default(),
            timeout: DEFAULT_TIMEOUT,
            max_bytes: MAX_RESPONSE_BYTES,
            cache,
        }
    }

    pub fn with_endpoints(mut self, endpoints: Endpoints) -> Self {
        self.endpoints = endpoints;
        self
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    pub fn with_max_bytes(mut self, max_bytes: usize) -> Self {
        self.max_bytes = max_bytes;
        self
    }

    pub fn cache(&self) -> Option<&ForecastCache> {
        self.cache.as_ref()
    }

    pub fn search_places(
        &self,
        query: &str,
        language: &str,
        stop: &Stop,
    ) -> Result<Vec<Place>, Error> {
        let trimmed = query.trim();

        if trimmed.is_empty() {
            return Err(Error::NoSuchPlace {
                query: trimmed.to_owned(),
            });
        }

        let url = format!(
            "{}?name={}&count={GEOCODING_COUNT}&language={}&format=json",
            self.endpoints.geocoding,
            encode_query_value(trimmed),
            encode_query_value(language.trim()),
        );
        let answer = self.get_checked(&url, stop)?;
        let places = parse_geocoding(&answer.body)?;

        if places.is_empty() {
            return Err(Error::NoSuchPlace {
                query: trimmed.to_owned(),
            });
        }

        Ok(places)
    }

    pub fn fetch_forecast(&self, coords: Coords, stop: &Stop) -> Result<Forecast, Error> {
        let rounded = coords.rounded();
        let forecast_url = format!(
            "{}?latitude={:.1}&longitude={:.1}&current={CURRENT_FIELDS}&minutely_15={MINUTELY_15_FIELDS}&hourly={HOURLY_FIELDS}&daily={DAILY_FIELDS}&temperature_unit=celsius&wind_speed_unit=kmh&precipitation_unit=mm&timezone=auto&forecast_days={FORECAST_DAYS}&forecast_minutely_15={FORECAST_QUARTER_HOURS}",
            self.endpoints.forecast, rounded.latitude, rounded.longitude,
        );
        let forecast_answer = self.get_checked(&forecast_url, stop)?;
        let fetched_at = Timestamp::now();

        let mut forecast = parse_forecast(&forecast_answer.body, fetched_at)?;

        forecast.coords = rounded;

        let air_url = format!(
            "{}?latitude={:.1}&longitude={:.1}&current={AIR_QUALITY_FIELDS}&timezone=auto",
            self.endpoints.air_quality, rounded.latitude, rounded.longitude,
        );

        match self.get_checked(&air_url, stop) {
            Ok(air_answer) => {
                if let Ok(air) = parse_air_quality(&air_answer.body) {
                    forecast.air = Some(air);
                }
            }

            Err(Error::Stopped) => return Err(Error::Stopped),
            Err(_) => {}
        }

        if let Some(cache) = &self.cache {
            let _ = cache.save(&forecast);
        }

        Ok(forecast)
    }

    pub fn cached_forecast(&self, coords: Coords) -> Result<Option<Forecast>, Error> {
        let Some(cache) = &self.cache else {
            return Ok(None);
        };

        cache.load(coords.rounded())
    }

    fn get_checked(&self, url: &str, stop: &Stop) -> Result<Answer, Error> {
        let address = Address::read(url)?;
        let answer = self.requests.get(
            &Request {
                address,
                agent: Some(USER_AGENT.to_owned()),
                max_bytes: self.max_bytes,
                timeout: self.timeout,
            },
            stop,
        )?;

        match answer.status {
            200 => Ok(answer),
            401 | 403 => Err(Error::Refused {
                status: answer.status,
            }),
            429 => Err(Error::TooManyQuestions {
                retry_after: answer.retry_after,
            }),

            400 => {
                if let Some(reason) = parse_service_error(&answer.body) {
                    Err(Error::NotUnderstood {
                        what: Malformed::ServiceError { reason },
                    })
                } else {
                    Err(Error::ServiceTrouble { status: 400 })
                }
            }

            status => Err(Error::ServiceTrouble { status }),
        }
    }
}

fn encode_query_value(text: &str) -> String {
    let mut out = String::with_capacity(text.len());

    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }

    out
}
