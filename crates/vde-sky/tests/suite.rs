use std::{
    fs,
    io::{Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    time::Duration,
};

use jiff::Timestamp;
use parking_lot::Mutex;
use vde_fetching::{Proxies, Stop, Trust};
use vde_sky::{
    AirRating, CACHE_FORMAT_VERSION, CACHE_MAGIC, CacheFault, ClockFormat, Coords, Endpoints,
    Error, ForecastCache, MAX_CACHE_FILE_BYTES, Malformed, PollenKind, PollenLevel, Sky, SkyClient,
    USER_AGENT, decode_cached, describe_now, parse_forecast,
};

#[derive(Clone, Debug)]
struct CapturedRequest {
    path: String,
    user_agent: Option<String>,
}

struct MockReply {
    status: u16,
    body: Vec<u8>,
    retry_after: Option<u64>,
    delay: Duration,
    cut_mid_body: bool,
}

impl MockReply {
    fn ok(body: impl Into<Vec<u8>>) -> Self {
        Self {
            status: 200,
            body: body.into(),
            retry_after: None,
            delay: Duration::ZERO,
            cut_mid_body: false,
        }
    }

    fn status(status: u16, body: impl Into<Vec<u8>>) -> Self {
        Self {
            status,
            body: body.into(),
            retry_after: None,
            delay: Duration::ZERO,
            cut_mid_body: false,
        }
    }
}

struct MockServer {
    addr: SocketAddr,
    requests: Arc<Mutex<Vec<CapturedRequest>>>,
    stop: Arc<AtomicBool>,
}

impl MockServer {
    fn start(handler: impl Fn(&str) -> MockReply + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let addr = listener.local_addr().expect("local addr");
        let requests = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let handler = Arc::new(handler);

        let (req_log, stop_flag) = (requests.clone(), stop.clone());

        std::thread::spawn(move || {
            for stream in listener.incoming() {
                if stop_flag.load(Ordering::Relaxed) {
                    break;
                }

                let Ok(stream) = stream else { continue };
                let (handler, req_log) = (handler.clone(), req_log.clone());

                std::thread::spawn(move || {
                    let _ = handle_connection(stream, &*handler, &req_log);
                });
            }
        });

        Self {
            addr,
            requests,
            stop,
        }
    }

    fn endpoints(&self) -> Endpoints {
        Endpoints {
            forecast: format!("http://{}/v1/forecast", self.addr),
            air_quality: format!("http://{}/v1/air-quality", self.addr),
            geocoding: format!("http://{}/v1/search", self.addr),
            ..Endpoints::default()
        }
    }

    fn requests(&self) -> Vec<CapturedRequest> {
        self.requests.lock().clone()
    }
}

impl Drop for MockServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);

        let _ = TcpStream::connect(self.addr);
    }
}

fn handle_connection(
    mut stream: TcpStream,
    handler: &(impl Fn(&str) -> MockReply + ?Sized),
    req_log: &Mutex<Vec<CapturedRequest>>,
) -> std::io::Result<()> {
    let mut buf = Vec::new();
    let mut chunk = [0_u8; 1024];

    while !buf.ends_with(b"\r\n\r\n") {
        let read = stream.read(&mut chunk)?;

        if read == 0 {
            return Ok(());
        }

        buf.extend_from_slice(&chunk[..read]);
    }

    let head = String::from_utf8_lossy(&buf);
    let mut lines = head.split("\r\n");

    let first = lines.next().unwrap_or_default();
    let path = first.split(' ').nth(1).unwrap_or("/").to_owned();
    let user_agent = lines
        .filter_map(|line| line.split_once(": "))
        .find(|(name, _)| name.eq_ignore_ascii_case("user-agent"))
        .map(|(_, value)| value.to_owned());

    req_log.lock().push(CapturedRequest {
        path: path.clone(),
        user_agent,
    });

    let reply = handler(&path);

    if !reply.delay.is_zero() {
        std::thread::sleep(reply.delay);
    }

    let announced_len = if reply.cut_mid_body {
        reply.body.len() + 256
    } else {
        reply.body.len()
    };
    let mut header = format!(
        "HTTP/1.1 {} Reply\r\ncontent-length: {announced_len}\r\nconnection: close\r\n",
        reply.status
    );

    if let Some(seconds) = reply.retry_after {
        header.push_str(&format!("retry-after: {seconds}\r\n"));
    }

    header.push_str("\r\n");

    stream.write_all(header.as_bytes())?;
    stream.write_all(&reply.body)?;
    stream.flush()?;

    Ok(())
}

fn temp_cache_dir(tag: &str) -> PathBuf {
    static SEQ: AtomicU32 = AtomicU32::new(0);

    let dir = std::env::temp_dir().join(format!(
        "vde-sky-{tag}-{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&dir);

    dir
}

fn synthetic_forecast_json() -> &'static str {
    r#"{
        "latitude": 52.5,
        "longitude": 13.4,
        "elevation": 38.0,
        "utc_offset_seconds": 3600,
        "timezone": "Europe/Berlin",
        "current": {
            "time": "2026-01-02T14:00",
            "temperature_2m": 9.2,
            "relative_humidity_2m": 78,
            "apparent_temperature": 5.4,
            "is_day": 1,
            "precipitation": 0.0,
            "rain": 0.0,
            "snowfall": 0.0,
            "weather_code": 3,
            "cloud_cover": 92,
            "pressure_msl": 1004.5,
            "wind_speed_10m": 38.0,
            "wind_direction_10m": 225,
            "wind_gusts_10m": 54.0
        },
        "minutely_15": {
            "time": [
                "2026-01-02T14:15", "2026-01-02T14:30", "2026-01-02T14:45", "2026-01-02T15:00",
                "2026-01-02T15:15", "2026-01-02T15:30", "2026-01-02T15:45", "2026-01-02T16:00",
                "2026-01-02T16:15", "2026-01-02T16:30"
            ],
            "temperature_2m": [9.2, 9.1, 9.0, 8.9, 8.8, 8.6, 8.4, 8.0, 7.8, 7.6],
            "precipitation": [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.6, 0.9, 1.1],
            "rain": [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.6, 0.9, 1.1],
            "snowfall": [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            "weather_code": [3, 3, 3, 3, 3, 3, 3, 61, 63, 63],
            "wind_speed_10m": [32.0, 32.0, 34.0, 34.0, 36.0, 36.0, 38.0, 38.0, 40.0, 40.0],
            "wind_gusts_10m": [48.0, 48.0, 50.0, 50.0, 52.0, 52.0, 54.0, 58.0, 60.0, 60.0],
            "is_day": [1, 1, 1, 1, 1, 1, 1, 1, 0, 0]
        },
        "hourly": {
            "time": [
                "2026-01-02T14:00", "2026-01-02T15:00", "2026-01-02T16:00",
                "2026-01-02T17:00", "2026-01-02T18:00", "2026-01-02T21:00"
            ],
            "temperature_2m": [9.2, 8.8, 7.8, 7.1, 6.2, 5.0],
            "apparent_temperature": [5.4, 4.9, 3.8, 2.5, 1.0, -2.0],
            "precipitation": [0.0, 0.6, 2.4, 3.2, 1.8, 1.4],
            "precipitation_probability": [10, 40, 80, 90, 85, 80],
            "rain": [0.0, 0.6, 2.4, 3.2, 1.8, 1.4],
            "snowfall": [0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            "weather_code": [3, 61, 63, 63, 63, 61],
            "wind_speed_10m": [38.0, 40.0, 42.0, 45.0, 52.0, 56.0],
            "wind_gusts_10m": [54.0, 58.0, 60.0, 64.0, 75.0, 85.0],
            "wind_direction_10m": [225, 230, 230, 235, 240, 240],
            "is_day": [1, 1, 1, 0, 0, 0]
        },
        "daily": {
            "time": ["2026-01-02", "2026-01-03"],
            "weather_code": [63, 73],
            "temperature_2m_max": [10.0, 1.0],
            "temperature_2m_min": [3.0, -3.0],
            "sunrise": ["2026-01-02T08:14", "2026-01-03T08:14"],
            "sunset": ["2026-01-02T16:02", "2026-01-03T16:03"],
            "daylight_duration": [28080.0, 28140.0],
            "precipitation_sum": [14.0, 4.0],
            "snowfall_sum": [0.0, 4.0],
            "precipitation_probability_max": [90, 70],
            "wind_speed_10m_max": [56.0, 30.0],
            "wind_gusts_10m_max": [85.0, 45.0],
            "wind_direction_10m_dominant": [230, 315]
        }
    }"#
}

fn synthetic_air_json() -> &'static str {
    r#"{
        "current": {
            "european_aqi": 18,
            "us_aqi": 22,
            "pm2_5": 6.4,
            "pm10": 11.2,
            "ozone": 48.0,
            "nitrogen_dioxide": 9.5,
            "alder_pollen": 0.0,
            "birch_pollen": 12.0,
            "grass_pollen": null,
            "mugwort_pollen": 0.0,
            "olive_pollen": null,
            "ragweed_pollen": 0.0
        }
    }"#
}

fn synthetic_geocoding_json() -> &'static str {
    r#"{
        "generationtime_ms": 0.42,
        "results": [
            {
                "id": 2950159,
                "name": "Berlin",
                "latitude": 52.52437,
                "longitude": 13.41053,
                "elevation": 74.0,
                "country_code": "DE",
                "country": "Germany",
                "admin1": "Land Berlin",
                "timezone": "Europe/Berlin",
                "population": 3426354
            }
        ]
    }"#
}

#[test]
fn whole_answer_rounds_coordinates_sends_agent_and_caches_forecast() {
    let server = MockServer::start(|path| {
        if path.starts_with("/v1/forecast") {
            MockReply::ok(synthetic_forecast_json())
        } else if path.starts_with("/v1/air-quality") {
            MockReply::ok(synthetic_air_json())
        } else {
            MockReply::ok(synthetic_geocoding_json())
        }
    });
    let cache_dir = temp_cache_dir("whole");

    let client = SkyClient::new(
        Proxies::None,
        Trust::System,
        Some(ForecastCache::new(&cache_dir)),
    )
    .with_endpoints(server.endpoints());
    let stop = Stop::new();

    let places = client
        .search_places("Berlin", "en", &stop)
        .expect("places found");

    assert_eq!(places.len(), 1);
    assert_eq!(places[0].name, "Berlin");
    assert_eq!(
        places[0].subtitle().as_deref(),
        Some("Land Berlin, Germany")
    );

    let forecast = client
        .fetch_forecast(places[0].coords, &stop)
        .expect("forecast fetched");

    assert_eq!(forecast.current.sky, Sky::Overcast);
    assert_eq!(forecast.daily.len(), 2);
    assert_eq!(forecast.quarter_hours.len(), 10);

    let air = forecast.air.as_ref().expect("air quality present");

    assert_eq!(air.rating(), Some(AirRating::Good));

    let pollen = air.dominant_pollen().expect("dominant pollen");

    assert_eq!(pollen.kind, PollenKind::Birch);
    assert_eq!(pollen.level, PollenLevel::Low);
    assert_eq!(pollen.label(), "Birch, low");

    let requests = server.requests();

    assert_eq!(requests.len(), 3);

    for req in &requests {
        assert_eq!(req.user_agent.as_deref(), Some(USER_AGENT));
    }

    assert!(requests[0].path.contains("name=Berlin"));
    assert!(requests[0].path.contains("language=en"));
    assert!(requests[1].path.contains("latitude=52.5&longitude=13.4"));
    assert!(!requests[1].path.contains("52.52"));
    assert!(requests[2].path.contains("latitude=52.5&longitude=13.4"));

    let now: Timestamp = "2026-01-02T13:00:00Z".parse().expect("ts");

    assert_eq!(
        describe_now(&forecast, now, ClockFormat::TwentyFour),
        "Dry until 15:45, then rain; gale from 16:30"
    );

    let cached = client
        .cached_forecast(places[0].coords)
        .expect("cache readable")
        .expect("cache hit");

    assert_eq!(cached.current.temperature_c, forecast.current.temperature_c);
    assert_eq!(cached.daily.len(), forecast.daily.len());

    let _ = fs::remove_dir_all(&cache_dir);
}

#[test]
fn missing_fields_nulls_and_nonsense_are_handled_safely() {
    let fetched_at: Timestamp = "2026-01-02T12:00:00Z".parse().expect("ts");

    let partial = r#"{
        "latitude": 50.0,
        "longitude": 10.0,
        "timezone": "UTC",
        "utc_offset_seconds": 0,
        "current": {
            "time": "2026-01-02T12:00",
            "temperature_2m": 4.0
        },
        "hourly": {
            "time": ["2026-01-02T12:00", "2026-01-02T13:00"],
            "temperature_2m": [4.0, null],
            "precipitation": [null, null],
            "weather_code": [null, 3]
        }
    }"#;
    let parsed = parse_forecast(partial.as_bytes(), fetched_at).expect("partial parses");

    assert_eq!(parsed.hourly.len(), 1);
    assert_eq!(parsed.current.apparent_temperature_c, 4.0);

    let bad_json = b"{not json";

    assert!(matches!(
        parse_forecast(bad_json, fetched_at),
        Err(Error::NotUnderstood {
            what: Malformed::Json
        })
    ));

    let service_error = br#"{"error":true,"reason":"Invalid latitude"}"#;

    assert!(matches!(
        parse_forecast(service_error, fetched_at),
        Err(Error::NotUnderstood {
            what: Malformed::ServiceError { .. }
        })
    ));

    let mismatched = r#"{
        "latitude": 50.0,
        "longitude": 10.0,
        "timezone": "UTC",
        "current": { "time": "2026-01-02T12:00", "temperature_2m": 4.0 },
        "hourly": {
            "time": ["2026-01-02T12:00", "2026-01-02T13:00"],
            "temperature_2m": [4.0]
        }
    }"#;

    assert!(matches!(
        parse_forecast(mismatched.as_bytes(), fetched_at),
        Err(Error::NotUnderstood {
            what: Malformed::SeriesLength
        })
    ));
}

#[test]
fn dst_ambiguous_hour_and_nonexistent_hour_both_parse_cleanly() {
    let fetched_at: Timestamp = "2026-10-25T00:00:00Z".parse().expect("ts");

    let fallback = r#"{
        "latitude": 52.5,
        "longitude": 13.4,
        "timezone": "Europe/Berlin",
        "utc_offset_seconds": 3600,
        "current": { "time": "2026-10-25T01:00", "temperature_2m": 8.0 },
        "hourly": {
            "time": [
                "2026-10-25T01:00",
                "2026-10-25T02:00",
                "2026-10-25T02:00",
                "2026-10-25T03:00"
            ],
            "temperature_2m": [8.0, 7.5, 7.0, 6.5]
        }
    }"#;
    let parsed_fallback = parse_forecast(fallback.as_bytes(), fetched_at).expect("fallback parses");

    assert_eq!(parsed_fallback.hourly.len(), 4);
    assert_eq!(
        parsed_fallback.hourly[2].span.end.as_second()
            - parsed_fallback.hourly[1].span.end.as_second(),
        3600
    );
    assert_eq!(
        parsed_fallback.hourly[3].span.end.as_second()
            - parsed_fallback.hourly[2].span.end.as_second(),
        3600
    );

    let spring_forward = r#"{
        "latitude": 52.5,
        "longitude": 13.4,
        "timezone": "Europe/Berlin",
        "utc_offset_seconds": 7200,
        "current": { "time": "2026-03-29T01:00", "temperature_2m": 6.0 },
        "hourly": {
            "time": [
                "2026-03-29T01:00",
                "2026-03-29T02:00",
                "2026-03-29T03:00"
            ],
            "temperature_2m": [6.0, 6.5, 7.0]
        }
    }"#;
    let parsed_gap = parse_forecast(spring_forward.as_bytes(), fetched_at).expect("gap parses");

    assert_eq!(parsed_gap.hourly.len(), 3);
}

#[test]
fn date_line_and_polar_days_without_sunrise_are_handled() {
    let fetched_at: Timestamp = "2026-06-21T00:00:00Z".parse().expect("ts");

    let svalbard = r#"{
        "latitude": 78.2,
        "longitude": 15.6,
        "timezone": "Arctic/Longyearbyen",
        "utc_offset_seconds": 7200,
        "current": { "time": "2026-06-21T12:00", "temperature_2m": 4.0 },
        "daily": {
            "time": ["2026-06-21", "2026-12-21"],
            "weather_code": [0, 3],
            "temperature_2m_max": [5.0, -8.0],
            "temperature_2m_min": [2.0, -14.0],
            "sunrise": [null, "1970-01-01T00:00"],
            "sunset": ["", null],
            "daylight_duration": [86400.0, 0.0]
        }
    }"#;
    let polar = parse_forecast(svalbard.as_bytes(), fetched_at).expect("polar parses");

    assert_eq!(polar.daily[0].sunrise, None);
    assert_eq!(polar.daily[0].sunset, None);
    assert_eq!(polar.daily[1].sunrise, None);
    assert_eq!(polar.daily[1].sunset, None);

    let dateline = r#"{
        "latitude": 1.9,
        "longitude": 180.0,
        "timezone": "Pacific/Kiritimati",
        "utc_offset_seconds": 50400,
        "current": { "time": "2026-06-21T23:30", "temperature_2m": 28.0 },
        "daily": {
            "time": ["2026-06-21"],
            "weather_code": [1],
            "temperature_2m_max": [30.0],
            "temperature_2m_min": [25.0],
            "sunrise": ["2026-06-21T06:20"],
            "sunset": ["2026-06-21T18:25"]
        }
    }"#;
    let kiritimati = parse_forecast(dateline.as_bytes(), fetched_at).expect("dateline parses");

    assert!(kiritimati.daily[0].sunrise.is_some());
    assert!(kiritimati.daily[0].sunset.is_some());
}

#[test]
fn server_errors_slow_broken_and_stopped_requests_map_to_specific_errors() {
    let server = MockServer::start(|path| {
        if path.contains("name=Nowhere") {
            MockReply::ok(r#"{"generationtime_ms":0.2}"#)
        } else if path.contains("name=Forbidden") {
            MockReply::status(403, b"forbidden")
        } else if path.contains("name=TooMany") {
            MockReply {
                retry_after: Some(90),
                ..MockReply::status(429, b"slow down")
            }
        } else if path.contains("name=Slow") {
            MockReply {
                delay: Duration::from_secs(2),
                ..MockReply::ok(synthetic_geocoding_json())
            }
        } else if path.contains("name=Broken") {
            MockReply {
                cut_mid_body: true,
                ..MockReply::ok(b"{\"results\":[")
            }
        } else {
            MockReply::status(503, b"unavailable")
        }
    });
    let client = SkyClient::new(Proxies::None, Trust::System, None)
        .with_endpoints(server.endpoints())
        .with_timeout(Duration::from_millis(150));
    let stop = Stop::new();

    assert!(matches!(
        client.search_places("Nowhere", "en", &stop),
        Err(Error::NoSuchPlace { .. })
    ));
    assert!(matches!(
        client.search_places("Forbidden", "en", &stop),
        Err(Error::Refused { status: 403 })
    ));
    assert!(matches!(
        client.search_places("TooMany", "en", &stop),
        Err(Error::TooManyQuestions {
            retry_after: Some(wait)
        }) if wait == Duration::from_secs(90)
    ));
    assert!(matches!(
        client.search_places("Slow", "en", &stop),
        Err(Error::TimedOut { .. })
    ));
    assert!(matches!(
        client.search_places("Broken", "en", &stop),
        Err(Error::NoNetwork | Error::NotUnderstood { .. })
    ));
    assert!(matches!(
        client.search_places("Down", "en", &stop),
        Err(Error::ServiceTrouble { status: 503 })
    ));
}

#[test]
fn cache_rejects_corrupt_wrong_version_bad_checksum_and_oversized_files() {
    assert!(matches!(
        decode_cached(b"short"),
        Err(CacheFault::Truncated)
    ));

    let mut wrong_magic = vec![0_u8; 32];

    wrong_magic[..8].copy_from_slice(b"NOTMAGIC");

    assert!(matches!(
        decode_cached(&wrong_magic),
        Err(CacheFault::BadMagic)
    ));

    let mut wrong_version = vec![0_u8; 32];

    wrong_version[..8].copy_from_slice(&CACHE_MAGIC);
    wrong_version[8..12].copy_from_slice(&(CACHE_FORMAT_VERSION + 1).to_le_bytes());

    assert!(matches!(
        decode_cached(&wrong_version),
        Err(CacheFault::UnsupportedVersion { found }) if found == CACHE_FORMAT_VERSION + 1
    ));

    let mut bad_crc = vec![0_u8; 32];

    bad_crc[..8].copy_from_slice(&CACHE_MAGIC);
    bad_crc[8..12].copy_from_slice(&CACHE_FORMAT_VERSION.to_le_bytes());
    bad_crc[12..16].copy_from_slice(&0xDEAD_BEEF_u32.to_le_bytes());

    assert!(matches!(
        decode_cached(&bad_crc),
        Err(CacheFault::BadChecksum)
    ));

    let oversized = vec![0_u8; MAX_CACHE_FILE_BYTES + 1];

    assert!(matches!(
        decode_cached(&oversized),
        Err(CacheFault::TooLarge { .. })
    ));

    let dir = temp_cache_dir("corrupt");
    let cache = ForecastCache::new(&dir);
    let coords = Coords::new(52.5, 13.4).expect("coords");

    fs::create_dir_all(&dir).expect("mkdir");
    fs::write(cache.path_for(coords), b"corrupt garbage").expect("write");

    assert!(matches!(
        cache.load(coords),
        Err(Error::CacheUnreadable {
            why: CacheFault::Truncated,
            ..
        })
    ));

    let _ = fs::remove_dir_all(&dir);
}
