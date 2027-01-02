use std::{
    collections::{HashMap, HashSet},
    time::Duration,
};

use jiff::Timestamp;
use parking_lot::Mutex;
use vde_fetching::{Address, Answer, Proxies, Request, Requests, Stop, Trust};

use crate::{
    AtomWarningRef, Coords, Error, Forecast, ForecastCache, MAX_CAP_FETCHES,
    MAX_WARNINGS_RESPONSE_BYTES, Malformed, Place, REFRESH_INTERVAL, WarningFetch, WarningSource,
    WarningTarget, emma_regions_for, merge_warnings, meteoalarm_slug_for_country,
    parse::{parse_air_quality, parse_forecast, parse_geocoding, parse_service_error},
    parse_eccc_geojson, parse_meteoalarm_atom, parse_nws_geojson, warning_source_for_country,
    warnings::{parse_cap_xml_records, reconcile_warnings, select_atom_cap_urls_with_status},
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
    pub nws_alerts: String,
    pub meteoalarm_atom: String,
    pub eccc_alerts: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            forecast: "https://api.open-meteo.com/v1/forecast".to_owned(),
            air_quality: "https://air-quality-api.open-meteo.com/v1/air-quality".to_owned(),
            geocoding: "https://geocoding-api.open-meteo.com/v1/search".to_owned(),
            nws_alerts: "https://api.weather.gov/alerts/active".to_owned(),
            meteoalarm_atom: "https://feeds.meteoalarm.org/feeds/meteoalarm-legacy-atom-"
                .to_owned(),
            eccc_alerts: "https://api.weather.gc.ca/collections/weather-alerts/items".to_owned(),
        }
    }
}

struct CachedCountryFeed {
    fetched_at: Timestamp,
    entries: Vec<AtomWarningRef>,
}

pub struct SkyClient {
    requests: Requests,
    endpoints: Endpoints,
    timeout: Duration,
    max_bytes: usize,
    max_warnings_bytes: usize,
    cache: Option<ForecastCache>,
    country_feeds: Mutex<HashMap<String, CachedCountryFeed>>,
}

impl SkyClient {
    pub fn new(proxies: Proxies, trust: Trust, cache: Option<ForecastCache>) -> Self {
        Self {
            requests: Requests::new(proxies, trust),
            endpoints: Endpoints::default(),
            timeout: DEFAULT_TIMEOUT,
            max_bytes: MAX_RESPONSE_BYTES,
            max_warnings_bytes: MAX_WARNINGS_RESPONSE_BYTES,
            cache,
            country_feeds: Mutex::new(HashMap::new()),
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

    pub fn with_max_warnings_bytes(mut self, max_bytes: usize) -> Self {
        self.max_warnings_bytes = max_bytes;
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
        self.fetch_forecast_for_place(coords, None, "en", stop)
    }

    pub fn fetch_forecast_for_place(
        &self,
        coords: Coords,
        country_code: Option<&str>,
        language: &str,
        stop: &Stop,
    ) -> Result<Forecast, Error> {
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

        if let Some(code) = country_code
            && warning_source_for_country(code).is_some()
        {
            let target = WarningTarget::new(rounded, Some(code.to_owned()), language);
            let now = Timestamp::now();

            match self.fetch_warnings(&target, stop) {
                Ok(fetch) if fetch.complete => {
                    forecast.warnings = fetch.warnings;
                    forecast.warnings_fetched_at = Some(now);
                    forecast.warnings_incomplete = false;
                }

                Ok(fetch) => {
                    let previous = self
                        .cache
                        .as_ref()
                        .and_then(|cache| cache.load(rounded).ok().flatten());
                    let merged = match &previous {
                        Some(prev) => merge_warnings(fetch.warnings, &prev.warnings, now),
                        None => fetch.warnings,
                    };

                    forecast.warnings = merged;
                    forecast.warnings_fetched_at = if !forecast.warnings.is_empty() {
                        Some(
                            previous
                                .as_ref()
                                .and_then(|prev| prev.warnings_fetched_at)
                                .unwrap_or(now),
                        )
                    } else {
                        previous.and_then(|prev| prev.warnings_fetched_at)
                    };
                    forecast.warnings_incomplete = true;
                }

                Err(Error::Stopped) => return Err(Error::Stopped),

                Err(_) => {
                    if let Some(cache) = &self.cache
                        && let Ok(Some(previous)) = cache.load(rounded)
                    {
                        let kept = merge_warnings(Vec::new(), &previous.warnings, now);

                        if !kept.is_empty() {
                            forecast.warnings = kept;
                            forecast.warnings_fetched_at = previous.warnings_fetched_at;
                        }
                    }

                    forecast.warnings_incomplete = true;
                }
            }
        }

        if let Some(cache) = &self.cache {
            let _ = cache.save(&forecast);
        }

        Ok(forecast)
    }

    pub fn fetch_warnings(
        &self,
        target: &WarningTarget,
        stop: &Stop,
    ) -> Result<WarningFetch, Error> {
        let Some(code) = target.country_code.as_deref() else {
            return Ok(WarningFetch {
                warnings: Vec::new(),
                complete: true,
            });
        };
        let Some(source) = warning_source_for_country(code) else {
            return Ok(WarningFetch {
                warnings: Vec::new(),
                complete: true,
            });
        };

        let rounded = target.coords.rounded();
        let now = Timestamp::now();

        match source {
            WarningSource::Nws => {
                let url = format!(
                    "{}?point={:.1},{:.1}&status=actual",
                    self.endpoints.nws_alerts, rounded.latitude, rounded.longitude
                );
                let answer = self.get_checked_with_limit(&url, self.max_warnings_bytes, stop)?;
                let warnings = parse_nws_geojson(&answer.body, target, now)?;

                Ok(WarningFetch {
                    warnings,
                    complete: true,
                })
            }

            WarningSource::Eccc => {
                let url = format!(
                    "{}?f=json&bbox={:.1},{:.1},{:.1},{:.1}&limit=20",
                    self.endpoints.eccc_alerts,
                    rounded.longitude,
                    rounded.latitude,
                    rounded.longitude,
                    rounded.latitude,
                );
                let answer = self.get_checked_with_limit(&url, self.max_warnings_bytes, stop)?;
                let warnings = parse_eccc_geojson(&answer.body, target, now)?;

                Ok(WarningFetch {
                    warnings,
                    complete: true,
                })
            }

            WarningSource::MeteoAlarm => {
                let Some(slug) = meteoalarm_slug_for_country(code) else {
                    return Ok(WarningFetch {
                        warnings: Vec::new(),
                        complete: true,
                    });
                };
                let url = format!("{}{slug}", self.endpoints.meteoalarm_atom);
                let refs = self.fetch_country_atom_feed(&url, now, stop)?;

                let effective_target = if target.region_codes.is_empty() {
                    let codes = emma_regions_for(code, rounded);

                    target.clone().with_region_codes(codes)
                } else {
                    target.clone()
                };

                let code_only_unknown_place = effective_target.region_codes.is_empty()
                    && !refs.is_empty()
                    && refs
                        .iter()
                        .all(|entry| entry.polygons.is_empty() && !entry.geocodes.is_empty());

                let (cap_urls, truncated) =
                    select_atom_cap_urls_with_status(&refs, &effective_target, MAX_CAP_FETCHES);
                let mut complete = !code_only_unknown_place && !truncated;
                let mut seen_urls = HashSet::new();
                let mut records = Vec::new();

                for cap_url in cap_urls {
                    if !seen_urls.insert(cap_url.clone()) {
                        continue;
                    }

                    if !self.is_allowed_cap_url(&cap_url) {
                        complete = false;
                        continue;
                    }

                    match self.get_checked_with_limit(&cap_url, self.max_warnings_bytes, stop) {
                        Ok(cap_answer) => match parse_cap_xml_records(
                            &cap_answer.body,
                            WarningSource::MeteoAlarm,
                            &effective_target,
                        ) {
                            Ok(parsed) => records.extend(parsed),
                            Err(_) => complete = false,
                        },

                        Err(Error::Stopped) => return Err(Error::Stopped),
                        Err(Error::ServiceTrouble { status: 404 | 410 }) => {}
                        Err(_) => complete = false,
                    }
                }

                Ok(WarningFetch {
                    warnings: reconcile_warnings(records, now, &effective_target.language),
                    complete,
                })
            }
        }
    }

    fn fetch_country_atom_feed(
        &self,
        url: &str,
        now: Timestamp,
        stop: &Stop,
    ) -> Result<Vec<AtomWarningRef>, Error> {
        let ttl = REFRESH_INTERVAL.as_secs() as i64;

        if let Some(cached) = self.country_feeds.lock().get(url)
            && (0..ttl).contains(&(now.as_second() - cached.fetched_at.as_second()))
        {
            return Ok(cached.entries.clone());
        }

        let answer = self.get_checked_with_limit(url, self.max_warnings_bytes, stop)?;
        let entries = parse_meteoalarm_atom(&answer.body, now)?;

        self.country_feeds.lock().insert(
            url.to_owned(),
            CachedCountryFeed {
                fetched_at: now,
                entries: entries.clone(),
            },
        );
        Ok(entries)
    }

    fn is_allowed_cap_url(&self, url: &str) -> bool {
        let Some(base_origin) = url_origin(&self.endpoints.meteoalarm_atom) else {
            return false;
        };
        let Some(candidate_origin) = url_origin(url) else {
            return false;
        };

        base_origin.eq_ignore_ascii_case(candidate_origin) && Address::read(url).is_ok()
    }

    pub fn cached_forecast(&self, coords: Coords) -> Result<Option<Forecast>, Error> {
        let Some(cache) = &self.cache else {
            return Ok(None);
        };

        cache.load(coords.rounded())
    }

    fn get_checked(&self, url: &str, stop: &Stop) -> Result<Answer, Error> {
        self.get_checked_with_limit(url, self.max_bytes, stop)
    }

    fn get_checked_with_limit(
        &self,
        url: &str,
        limit: usize,
        stop: &Stop,
    ) -> Result<Answer, Error> {
        let address = Address::read(url)?;
        let answer = self.requests.get(
            &Request {
                address,
                agent: Some(USER_AGENT.to_owned()),
                max_bytes: limit,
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

fn url_origin(url: &str) -> Option<&str> {
    let scheme_end = url.find("://")?;
    let rest = &url[scheme_end + 3..];
    let host_end = rest.find('/').unwrap_or(rest.len());

    Some(&url[..scheme_end + 3 + host_end])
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
