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
use serde::Serialize;
use vde_fetching::{Proxies, Stop, Trust};
use vde_sky::{
    AirQuality, CACHE_MAGIC, Coords, Current, DayForecast, Endpoints, Error, ForecastCache,
    HourPoint, MAX_ATOM_ENTRIES, MAX_CACHE_FILE_BYTES, MAX_CAP_FETCHES, MAX_FEATURES,
    MAX_WARNINGS_TOTAL_BYTES, Malformed, QuarterHour, SkyClient, USER_AGENT, Warning,
    WarningCertainty, WarningSeverity, WarningSource, WarningTarget, WarningUrgency,
    active_warnings, decode_cached, emma_has_country, emma_regions_for, encode_cached,
    meteoalarm_countries, meteoalarm_slug_for_country, parse_cap_xml, parse_eccc_geojson,
    parse_forecast, parse_meteoalarm_atom, parse_nws_geojson, point_in_circle, point_in_polygon,
    sanitize_https_url, select_atom_cap_urls, warning_source_for_country,
};

const REAL_NWS_GEOJSON: &str = r#"{
  "type": "FeatureCollection",
  "features": [
    {
      "id": "https://api.weather.gov/alerts/urn:oid:2.49.0.1.840.0.a14bdb453181822a4e39cbdc9cbedee3e54e8e01.005.1",
      "type": "Feature",
      "geometry": null,
      "properties": {
        "@id": "https://api.weather.gov/alerts/urn:oid:2.49.0.1.840.0.a14bdb453181822a4e39cbdc9cbedee3e54e8e01.005.1",
        "id": "urn:oid:2.49.0.1.840.0.a14bdb453181822a4e39cbdc9cbedee3e54e8e01.005.1",
        "areaDesc": "Imperial County Southwest",
        "geocode": { "SAME": ["006025"], "UGC": ["CAZ562"] },
        "references": [
          {
            "identifier": "urn:oid:2.49.0.1.840.0.619d679248c813f32c7f90314d3e4ba389d3fbc0.005.1",
            "sender": "w-nws.webmaster@noaa.gov",
            "sent": "2027-01-01T11:59:00-07:00"
          }
        ],
        "sent": "2027-01-01T22:42:00-07:00",
        "effective": "2027-01-01T22:42:00-07:00",
        "onset": "2027-01-01T22:42:00-07:00",
        "expires": "2027-01-02T02:00:00-07:00",
        "ends": "2027-01-03T03:00:00-07:00",
        "status": "Actual",
        "messageType": "Update",
        "category": "Met",
        "severity": "Moderate",
        "certainty": "Likely",
        "urgency": "Expected",
        "event": "Wind Advisory",
        "senderName": "NWS Phoenix AZ",
        "headline": "Wind Advisory issued January 1 at 10:42PM MST until January 3 at 3:00AM MST by NWS Phoenix AZ",
        "description": "* WHAT...Southwest winds 20 to 30 mph with gusts up to 55 mph.\n\n* WHERE...Imperial County Southwest.",
        "instruction": "Winds this strong can make driving difficult, especially for high profile vehicles.",
        "scope": "Public",
        "language": "en-US",
        "web": "http://www.weather.gov"
      }
    }
  ]
}"#;

const REAL_METEOALARM_CAP_XML: &str = r#"<?xml version="1.0" encoding="utf-8" standalone="yes" ?>
<alert xmlns="urn:oasis:names:tc:emergency:cap:1.2">
  <identifier>2.49.0.0.40.0.AT.20270102064038.4911_6_503</identifier>
  <sender>cap@zamg.ac.at</sender>
  <sent>2027-01-02T06:40:38+01:00</sent>
  <status>Actual</status>
  <msgType>Update</msgType>
  <scope>Public</scope>
  <references>cap@zamg.ac.at,2.49.0.0.40.0.AT.20270101094609.4911_5_503,2027-01-01T09:46:09+01:00</references>
  <info>
    <language>de-DE</language>
    <category>Met</category>
    <event>Windwarnung</event>
    <urgency>Future</urgency>
    <severity>Moderate</severity>
    <certainty>Likely</certainty>
    <effective>2027-01-02T06:40:38+01:00</effective>
    <onset>2027-01-02T03:00:00+01:00</onset>
    <expires>2027-01-02T13:00:00+01:00</expires>
    <senderName>GeoSphere Austria</senderName>
    <headline>Windwarnung</headline>
    <description>Starker Wind mit Spitzen bis 70 km/h ist zu erwarten.</description>
    <instruction>VORSICHT, durch den starken Wind können lose Gegenstände herumfliegen.</instruction>
    <web>https://warnungen.zamg.at/html/de/heute/wind/at/salzburg/</web>
    <area>
      <areaDesc>Salzburg-Umgebung</areaDesc>
      <geocode>
        <valueName>EMMA_ID</valueName>
        <value>AT503</value>
      </geocode>
    </area>
  </info>
  <info>
    <language>en-GB</language>
    <category>Met</category>
    <event>Stormwarning</event>
    <urgency>Future</urgency>
    <severity>Moderate</severity>
    <certainty>Likely</certainty>
    <effective>2027-01-02T06:40:38+01:00</effective>
    <onset>2027-01-02T03:00:00+01:00</onset>
    <expires>2027-01-02T13:00:00+01:00</expires>
    <senderName>GeoSphere Austria</senderName>
    <headline>Stormwarning</headline>
    <description>Strong wind gusts up to 70 km/h expected.</description>
    <instruction>Secure loose outdoor objects.</instruction>
    <web>https://warnungen.zamg.at/html/en/today/wind/at/salzburg/</web>
    <area>
      <areaDesc>Salzburg-Umgebung</areaDesc>
      <geocode>
        <valueName>EMMA_ID</valueName>
        <value>AT503</value>
      </geocode>
    </area>
  </info>
</alert>"#;

const REAL_ECCC_GEOJSON: &str = r#"{
  "type": "FeatureCollection",
  "features": [
    {
      "id": "2035530941933191609202612310519_fea1-2186",
      "type": "Feature",
      "geometry": {
        "type": "Polygon",
        "coordinates": [[
          [-113.0, 55.0],
          [-112.0, 55.0],
          [-112.0, 55.6],
          [-113.0, 55.6],
          [-113.0, 55.0]
        ]]
      },
      "properties": {
        "alert_code": "SFW",
        "alert_type": "warning",
        "alert_name_en": "snowfall warning",
        "alert_name_fr": "avertissement de neige",
        "alert_short_name_en": "Snowfall",
        "alert_short_name_fr": "Neige",
        "publication_datetime": "2027-01-01T16:42:00.875Z",
        "expiration_datetime": "2027-01-02T08:42:00.875Z",
        "validity_datetime": "2027-01-01T16:38:00.000Z",
        "event_end_datetime": "2027-01-02T09:00:00.000Z",
        "alert_text_en": "Snowfall, with total amounts of 10 to 20 cm is expected.",
        "alert_text_fr": "De la neige, laissant une accumulation totale de 10 à 20 cm est prévue.",
        "risk_colour_en": "yellow",
        "confidence_en": "high",
        "feature_name_en": "Athabasca Co. near Wandering River",
        "feature_name_fr": "cté d'Athabasca près de la rivière Wandering",
        "province": "AB",
        "status_en": "active"
      }
    }
  ]
}"#;

#[derive(Clone, Debug)]
struct CapturedRequest {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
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
            nws_alerts: format!("http://{}/nws/alerts/active", self.addr),
            meteoalarm_atom: format!("http://{}/meteoalarm/atom-", self.addr),
            eccc_alerts: format!("http://{}/eccc/weather-alerts/items", self.addr),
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
    let mut first_parts = first.split(' ');

    let method = first_parts.next().unwrap_or_default().to_owned();
    let path = first_parts.next().unwrap_or("/").to_owned();
    let headers: Vec<(String, String)> = lines
        .filter_map(|line| line.split_once(": "))
        .map(|(name, value)| (name.to_ascii_lowercase(), value.to_owned()))
        .collect();

    req_log.lock().push(CapturedRequest {
        method,
        path: path.clone(),
        headers,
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

fn minimal_forecast_json() -> &'static str {
    r#"{
        "latitude": 33.0,
        "longitude": -115.5,
        "timezone": "America/Phoenix",
        "utc_offset_seconds": -25200,
        "current": { "time": "2027-01-02T00:00", "temperature_2m": 14.0 }
    }"#
}

fn temp_cache_dir(tag: &str) -> PathBuf {
    static SEQ: AtomicU32 = AtomicU32::new(0);

    let dir = std::env::temp_dir().join(format!(
        "vde-sky-warn-{tag}-{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&dir);

    dir
}

#[test]
fn real_fixtures_from_nws_meteoalarm_and_eccc_parse_with_exact_fields() {
    let now: Timestamp = "2027-01-02T06:00:00Z".parse().unwrap();

    let nws_target = WarningTarget::new(
        Coords::new(33.0, -115.5).unwrap(),
        Some("US".to_owned()),
        "en",
    );
    let nws = parse_nws_geojson(REAL_NWS_GEOJSON.as_bytes(), &nws_target, now).unwrap();

    assert_eq!(nws.len(), 1);
    assert_eq!(nws[0].source, WarningSource::Nws);
    assert_eq!(nws[0].event, "Wind Advisory");
    assert_eq!(nws[0].severity, WarningSeverity::Moderate);
    assert_eq!(nws[0].certainty, WarningCertainty::Likely);
    assert_eq!(nws[0].urgency, WarningUrgency::Expected);
    assert_eq!(nws[0].area, "Imperial County Southwest");
    assert_eq!(nws[0].sender, "NWS Phoenix AZ");
    assert_eq!(
        nws[0].link.as_deref(),
        Some(
            "https://api.weather.gov/alerts/urn:oid:2.49.0.1.840.0.a14bdb453181822a4e39cbdc9cbedee3e54e8e01.005.1"
        )
    );
    assert!(nws[0].instruction.as_deref().unwrap().contains("driving"));

    let ma_target_de = WarningTarget::new(
        Coords::new(47.8, 13.0).unwrap(),
        Some("AT".to_owned()),
        "de",
    )
    .with_region_codes(vec!["AT503".to_owned()]);
    let ma_de = parse_cap_xml(
        REAL_METEOALARM_CAP_XML.as_bytes(),
        WarningSource::MeteoAlarm,
        &ma_target_de,
        now,
    )
    .unwrap();

    assert_eq!(ma_de.len(), 1);
    assert_eq!(ma_de[0].event, "Windwarnung");
    assert_eq!(ma_de[0].sender, "GeoSphere Austria");
    assert_eq!(ma_de[0].language.as_deref(), Some("de-DE"));

    let ma_target_fr = WarningTarget::new(
        Coords::new(47.8, 13.0).unwrap(),
        Some("AT".to_owned()),
        "fr",
    )
    .with_region_codes(vec!["AT503".to_owned()]);
    let ma_fallback = parse_cap_xml(
        REAL_METEOALARM_CAP_XML.as_bytes(),
        WarningSource::MeteoAlarm,
        &ma_target_fr,
        now,
    )
    .unwrap();

    assert_eq!(ma_fallback.len(), 1);
    assert_eq!(ma_fallback[0].event, "Stormwarning");
    assert_eq!(ma_fallback[0].language.as_deref(), Some("en-GB"));

    let ma_no_code = WarningTarget::new(
        Coords::new(47.8, 13.0).unwrap(),
        Some("AT".to_owned()),
        "en",
    );
    let ma_unmatched = parse_cap_xml(
        REAL_METEOALARM_CAP_XML.as_bytes(),
        WarningSource::MeteoAlarm,
        &ma_no_code,
        now,
    )
    .unwrap();

    assert!(ma_unmatched.is_empty());

    let eccc_en_target = WarningTarget::new(
        Coords::new(55.3, -112.5).unwrap(),
        Some("CA".to_owned()),
        "en",
    );
    let eccc_en = parse_eccc_geojson(REAL_ECCC_GEOJSON.as_bytes(), &eccc_en_target, now).unwrap();

    assert_eq!(eccc_en.len(), 1);
    assert_eq!(eccc_en[0].source, WarningSource::Eccc);
    assert_eq!(eccc_en[0].event, "snowfall warning");
    assert_eq!(eccc_en[0].severity, WarningSeverity::Moderate);
    assert_eq!(eccc_en[0].area, "Athabasca Co. near Wandering River");

    let eccc_fr_target = WarningTarget::new(
        Coords::new(55.3, -112.5).unwrap(),
        Some("CA".to_owned()),
        "fr",
    );
    let eccc_fr = parse_eccc_geojson(REAL_ECCC_GEOJSON.as_bytes(), &eccc_fr_target, now).unwrap();

    assert_eq!(eccc_fr.len(), 1);
    assert_eq!(eccc_fr[0].event, "avertissement de neige");
    assert_eq!(eccc_fr[0].language.as_deref(), Some("fr-CA"));

    let eccc_outside = WarningTarget::new(
        Coords::new(45.5, -73.6).unwrap(),
        Some("CA".to_owned()),
        "en",
    );

    assert!(
        parse_eccc_geojson(REAL_ECCC_GEOJSON.as_bytes(), &eccc_outside, now)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn hostile_inputs_are_refused_or_sanitized_safely() {
    let now: Timestamp = "2027-01-02T06:00:00Z".parse().unwrap();
    let target = WarningTarget::new(
        Coords::new(50.0, 10.0).unwrap(),
        Some("US".to_owned()),
        "en",
    );

    let xxe = br#"<?xml version="1.0"?>
<!DOCTYPE foo [ <!ENTITY lol "lol"><!ENTITY lol2 "&lol;&lol;"> ]>
<alert xmlns="urn:oasis:names:tc:emergency:cap:1.2"><identifier>&lol2;</identifier></alert>"#;

    assert!(matches!(
        parse_cap_xml(xxe, WarningSource::MeteoAlarm, &target, now),
        Err(Error::NotUnderstood {
            what: Malformed::Xml
        })
    ));

    let mut deep_xml = String::from("<alert>");

    for _ in 0..40 {
        deep_xml.push_str("<a>");
    }

    for _ in 0..40 {
        deep_xml.push_str("</a>");
    }

    deep_xml.push_str("</alert>");

    assert!(matches!(
        parse_cap_xml(deep_xml.as_bytes(), WarningSource::MeteoAlarm, &target, now),
        Err(Error::NotUnderstood {
            what: Malformed::TooDeep
        })
    ));

    let deep_json = format!("{{\"features\":{}{}}}", "[".repeat(40), "]".repeat(40));

    assert!(matches!(
        parse_nws_geojson(deep_json.as_bytes(), &target, now),
        Err(Error::NotUnderstood {
            what: Malformed::TooDeep
        })
    ));

    let mut endless_features = String::from("{\"features\":[");

    for idx in 0..=MAX_FEATURES {
        if idx > 0 {
            endless_features.push(',');
        }

        endless_features.push_str("{}");
    }

    endless_features.push_str("]}");

    assert!(matches!(
        parse_nws_geojson(endless_features.as_bytes(), &target, now),
        Err(Error::NotUnderstood {
            what: Malformed::TooManyItems
        })
    ));

    let mut endless_atom = String::from(r#"<feed xmlns="http://www.w3.org/2005/Atom">"#);

    for _ in 0..=MAX_ATOM_ENTRIES {
        endless_atom.push_str("<entry/>");
    }

    endless_atom.push_str("</feed>");

    assert!(matches!(
        parse_meteoalarm_atom(endless_atom.as_bytes(), now),
        Err(Error::NotUnderstood {
            what: Malformed::TooManyItems
        })
    ));

    let broken_times = r#"{
        "features": [{
            "properties": {
                "id": "bad-time",
                "status": "Actual",
                "messageType": "Alert",
                "event": "Storm",
                "sent": "not-a-date",
                "expires": "2027-01-03T00:00:00Z"
            }
        }]
    }"#;

    assert!(
        parse_nws_geojson(broken_times.as_bytes(), &target, now)
            .unwrap()
            .is_empty()
    );

    let html_and_unsafe_links = r#"{
        "features": [
            {
                "properties": {
                    "id": "test-alert",
                    "status": "Test",
                    "messageType": "Alert",
                    "event": "Test Warning",
                    "sent": "2027-01-02T05:00:00Z",
                    "expires": "2027-01-03T00:00:00Z"
                }
            },
            {
                "properties": {
                    "id": "exercise-alert",
                    "status": "Exercise",
                    "messageType": "Alert",
                    "event": "Drill",
                    "sent": "2027-01-02T05:00:00Z",
                    "expires": "2027-01-03T00:00:00Z"
                }
            },
            {
                "properties": {
                    "id": "draft-alert",
                    "status": "Draft",
                    "messageType": "Alert",
                    "event": "Draft",
                    "sent": "2027-01-02T05:00:00Z",
                    "expires": "2027-01-03T00:00:00Z"
                }
            },
            {
                "properties": {
                    "id": "real-html",
                    "status": "Actual",
                    "messageType": "Alert",
                    "severity": "Severe",
                    "event": "<b>Flood</b> Warning",
                    "sent": "2027-01-02T05:00:00Z",
                    "expires": "2027-01-03T00:00:00Z",
                    "description": "<script>alert(1)</script>Heavy rain &amp; rising water.",
                    "web": "javascript:alert(1)"
                }
            }
        ]
    }"#;
    let cleaned = parse_nws_geojson(html_and_unsafe_links.as_bytes(), &target, now).unwrap();

    assert_eq!(cleaned.len(), 1);
    assert_eq!(cleaned[0].event, "Flood Warning");
    assert!(!cleaned[0].description.contains('<'));
    assert!(
        cleaned[0]
            .description
            .contains("Heavy rain & rising water.")
    );
    assert_eq!(cleaned[0].link, None);

    assert_eq!(sanitize_https_url("http://example.com/a"), None);
    assert_eq!(sanitize_https_url("javascript:alert(1)"), None);
    assert_eq!(sanitize_https_url("file:///etc/passwd"), None);
    assert_eq!(
        sanitize_https_url("https://weather.gov/alert"),
        Some("https://weather.gov/alert".to_owned())
    );
}

#[test]
fn polygons_with_one_point_and_polygons_across_the_date_line_work_accurately() {
    let one_point = [(50.0, 10.0)];

    assert!(!point_in_polygon(
        Coords::new(50.0, 10.0).unwrap(),
        &one_point
    ));

    let two_points = [(50.0, 10.0), (51.0, 11.0)];

    assert!(!point_in_polygon(
        Coords::new(50.5, 10.5).unwrap(),
        &two_points
    ));

    let dateline_box = [
        (-16.0, 178.0),
        (-16.0, -178.0),
        (-19.0, -178.0),
        (-19.0, 178.0),
        (-16.0, 178.0),
    ];

    assert!(point_in_polygon(
        Coords::new(-17.5, 179.5).unwrap(),
        &dateline_box
    ));
    assert!(point_in_polygon(
        Coords::new(-17.5, -179.5).unwrap(),
        &dateline_box
    ));
    assert!(point_in_polygon(
        Coords::new(-17.5, 180.0).unwrap(),
        &dateline_box
    ));
    assert!(!point_in_polygon(
        Coords::new(-17.5, 175.0).unwrap(),
        &dateline_box
    ));
    assert!(!point_in_polygon(
        Coords::new(-17.5, -175.0).unwrap(),
        &dateline_box
    ));

    let center = Coords::new(60.0, 10.0).unwrap();

    assert!(point_in_circle(
        Coords::new(60.1, 10.0).unwrap(),
        center,
        20.0
    ));
    assert!(!point_in_circle(
        Coords::new(61.0, 10.0).unwrap(),
        center,
        20.0
    ));
}

#[test]
fn updates_replace_cancellations_remove_duplicates_collapse_and_expiry_hides_without_network() {
    let now: Timestamp = "2027-01-02T06:00:00Z".parse().unwrap();
    let target = WarningTarget::new(
        Coords::new(33.0, -115.5).unwrap(),
        Some("US".to_owned()),
        "en",
    );

    let json = r#"{
        "features": [
            {
                "properties": {
                    "id": "warn-1",
                    "status": "Actual",
                    "messageType": "Alert",
                    "severity": "Moderate",
                    "event": "Gale Warning",
                    "sent": "2027-01-02T04:00:00Z",
                    "onset": "2027-01-02T05:00:00Z",
                    "expires": "2027-01-02T12:00:00Z",
                    "description": "Original text"
                }
            },
            {
                "properties": {
                    "id": "warn-1-update",
                    "status": "Actual",
                    "messageType": "Update",
                    "severity": "Severe",
                    "event": "Gale Warning",
                    "sent": "2027-01-02T05:30:00Z",
                    "onset": "2027-01-02T05:00:00Z",
                    "expires": "2027-01-02T14:00:00Z",
                    "description": "Updated text",
                    "references": [{ "identifier": "warn-1" }]
                }
            },
            {
                "properties": {
                    "id": "warn-2",
                    "status": "Actual",
                    "messageType": "Alert",
                    "severity": "Extreme",
                    "event": "Tornado Warning",
                    "sent": "2027-01-02T05:00:00Z",
                    "expires": "2027-01-02T10:00:00Z"
                }
            },
            {
                "properties": {
                    "id": "warn-2-cancel",
                    "status": "Actual",
                    "messageType": "Cancel",
                    "sent": "2027-01-02T05:45:00Z",
                    "expires": "2027-01-02T10:00:00Z",
                    "references": [{ "identifier": "warn-2" }]
                }
            },
            {
                "properties": {
                    "id": "warn-dup-other",
                    "status": "Actual",
                    "messageType": "Alert",
                    "severity": "Severe",
                    "event": "Gale Warning",
                    "sent": "2027-01-02T05:15:00Z",
                    "onset": "2027-01-02T05:00:00Z",
                    "expires": "2027-01-02T14:00:00Z",
                    "description": "Duplicate from another feed"
                }
            }
        ]
    }"#;

    let parsed = parse_nws_geojson(json.as_bytes(), &target, now).unwrap();

    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].id, "warn-1-update");
    assert_eq!(parsed[0].severity, WarningSeverity::Severe);
    assert_eq!(parsed[0].description, "Updated text");

    let later: Timestamp = "2027-01-02T15:00:00Z".parse().unwrap();

    assert_eq!(active_warnings(&parsed, now).len(), 1);
    assert!(active_warnings(&parsed, later).is_empty());
}

#[test]
fn server_checks_exact_requests_user_agent_routing_and_error_cases() {
    let server = MockServer::start(|path| {
        if path.starts_with("/nws/alerts/active") {
            MockReply::ok(REAL_NWS_GEOJSON)
        } else if path.starts_with("/eccc/weather-alerts/items") {
            MockReply::ok(REAL_ECCC_GEOJSON)
        } else if path == "/meteoalarm/atom-norway" {
            let atom = format!(
                r#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns="http://www.w3.org/2005/Atom" xmlns:cap="urn:oasis:names:tc:emergency:cap:1.2">
  <entry>
    <cap:status>Actual</cap:status>
    <cap:scope>Public</cap:scope>
    <cap:expires>2030-01-02T13:00:00Z</cap:expires>
    <cap:identifier>no-1</cap:identifier>
    <link type="application/cap+xml" href="http://127.0.0.1:{}/cap/no-1.xml"/>
  </entry>
</feed>"#,
                0
            );

            MockReply::ok(atom)
        } else if path.starts_with("/v1/forecast") {
            MockReply::ok(minimal_forecast_json())
        } else if path.starts_with("/v1/air-quality") {
            MockReply::ok(r#"{"current":{}}"#)
        } else {
            MockReply::status(404, b"missing")
        }
    });

    let client =
        SkyClient::new(Proxies::None, Trust::System, None).with_endpoints(server.endpoints());
    let stop = Stop::new();

    let us_target = WarningTarget::new(
        Coords::new(33.04, -115.49).unwrap(),
        Some("US".to_owned()),
        "en",
    );
    let _ = client.fetch_warnings(&us_target, &stop).unwrap();

    let ca_target = WarningTarget::new(
        Coords::new(55.34, -112.48).unwrap(),
        Some("CA".to_owned()),
        "fr",
    );
    let _ = client.fetch_warnings(&ca_target, &stop).unwrap();

    let jp_target = WarningTarget::new(
        Coords::new(35.7, 139.7).unwrap(),
        Some("JP".to_owned()),
        "en",
    );

    assert!(
        client
            .fetch_warnings(&jp_target, &stop)
            .unwrap()
            .warnings
            .is_empty()
    );

    let none_target = WarningTarget::new(Coords::new(35.7, 139.7).unwrap(), None, "en");

    assert!(
        client
            .fetch_warnings(&none_target, &stop)
            .unwrap()
            .warnings
            .is_empty()
    );

    let requests = server.requests();

    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0].method, "GET");
    assert_eq!(
        requests[0].path,
        "/nws/alerts/active?point=33.0,-115.5&status=actual"
    );
    assert_eq!(
        requests[1].path,
        "/eccc/weather-alerts/items?f=json&bbox=-112.5,55.3,-112.5,55.3&limit=20"
    );

    for req in &requests {
        let ua = req
            .headers
            .iter()
            .find(|(name, _)| name == "user-agent")
            .map(|(_, value)| value.as_str());

        assert_eq!(ua, Some(USER_AGENT));
        assert!(!ua.unwrap().contains('@'));
        assert!(!ua.unwrap().contains("http"));
    }

    assert_eq!(warning_source_for_country("us"), Some(WarningSource::Nws));
    assert_eq!(warning_source_for_country("CA"), Some(WarningSource::Eccc));
    assert_eq!(
        warning_source_for_country("NO"),
        Some(WarningSource::MeteoAlarm)
    );
    assert_eq!(meteoalarm_slug_for_country("GB"), Some("united-kingdom"));
    assert_eq!(warning_source_for_country("JP"), None);
}

#[test]
fn meteoalarm_atom_fetches_cap_and_handles_slow_429_500_half_answer_and_too_large() {
    let cap_body = r#"<?xml version="1.0" encoding="utf-8"?>
<alert xmlns="urn:oasis:names:tc:emergency:cap:1.2">
  <identifier>no-poly-1</identifier>
  <sender>met@met.no</sender>
  <sent>2027-01-01T12:00:00Z</sent>
  <status>Actual</status>
  <msgType>Alert</msgType>
  <scope>Public</scope>
  <info>
    <language>en</language>
    <event>Gale Warning</event>
    <urgency>Expected</urgency>
    <severity>Severe</severity>
    <certainty>Likely</certainty>
    <onset>2027-01-01T12:00:00Z</onset>
    <expires>2035-01-01T12:00:00Z</expires>
    <senderName>MET Norway</senderName>
    <description>Strong gale along the coast.</description>
    <instruction>Secure boats and loose objects.</instruction>
    <web>https://meteoalarm.org/en/live/region/NO</web>
    <area>
      <areaDesc>West Coast</areaDesc>
      <polygon>59.0,5.0 59.0,7.0 61.0,7.0 61.0,5.0 59.0,5.0</polygon>
    </area>
  </info>
</alert>"#;

    let addr_cell: Arc<Mutex<Option<SocketAddr>>> = Arc::new(Mutex::new(None));
    let addr_for_handler = Arc::clone(&addr_cell);

    let server = MockServer::start(move |path| {
        let addr = addr_for_handler.lock().unwrap();

        if path == "/meteoalarm/atom-norway" {
            let atom = format!(
                r#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns="http://www.w3.org/2005/Atom" xmlns:cap="urn:oasis:names:tc:emergency:cap:1.2">
  <entry>
    <cap:status>Actual</cap:status>
    <cap:scope>Public</cap:scope>
    <cap:expires>2035-01-01T12:00:00Z</cap:expires>
    <cap:identifier>no-poly-1</cap:identifier>
    <link type="application/cap+xml" href="http://{addr}/cap/no-poly-1.xml"/>
  </entry>
</feed>"#
            );

            MockReply::ok(atom)
        } else if path == "/cap/no-poly-1.xml" {
            MockReply::ok(cap_body)
        } else if path == "/meteoalarm/atom-germany" {
            MockReply {
                retry_after: Some(120),
                ..MockReply::status(429, b"slow down")
            }
        } else if path == "/meteoalarm/atom-france" {
            MockReply::status(500, b"boom")
        } else if path == "/meteoalarm/atom-spain" {
            MockReply {
                delay: Duration::from_secs(2),
                ..MockReply::ok(b"<feed/>")
            }
        } else if path == "/meteoalarm/atom-italy" {
            MockReply {
                cut_mid_body: true,
                ..MockReply::ok(b"<feed><entry>")
            }
        } else if path.starts_with("/v1/forecast") {
            MockReply::ok(minimal_forecast_json())
        } else if path.starts_with("/v1/air-quality") {
            MockReply::ok(r#"{"current":{}}"#)
        } else {
            MockReply::status(500, b"bad")
        }
    });

    *addr_cell.lock() = Some(server.addr);

    let client = SkyClient::new(Proxies::None, Trust::System, None)
        .with_endpoints(server.endpoints())
        .with_timeout(Duration::from_millis(200));
    let stop = Stop::new();

    let no_target =
        WarningTarget::new(Coords::new(60.4, 5.3).unwrap(), Some("NO".to_owned()), "en");
    let fetched = client.fetch_warnings(&no_target, &stop).unwrap();

    assert!(fetched.complete);
    assert_eq!(fetched.warnings.len(), 1);
    assert_eq!(fetched.warnings[0].event, "Gale Warning");
    assert_eq!(fetched.warnings[0].severity, WarningSeverity::Severe);
    assert_eq!(fetched.warnings[0].sender, "MET Norway");

    let de_target = WarningTarget::new(
        Coords::new(52.5, 13.4).unwrap(),
        Some("DE".to_owned()),
        "en",
    );

    assert!(matches!(
        client.fetch_warnings(&de_target, &stop),
        Err(Error::TooManyQuestions {
            retry_after: Some(wait)
        }) if wait == Duration::from_secs(120)
    ));

    let fr_target =
        WarningTarget::new(Coords::new(48.9, 2.3).unwrap(), Some("FR".to_owned()), "en");

    assert!(matches!(
        client.fetch_warnings(&fr_target, &stop),
        Err(Error::ServiceTrouble { status: 500 })
    ));

    let es_target = WarningTarget::new(
        Coords::new(40.4, -3.7).unwrap(),
        Some("ES".to_owned()),
        "en",
    );

    assert!(matches!(
        client.fetch_warnings(&es_target, &stop),
        Err(Error::TimedOut { .. })
    ));

    let it_target = WarningTarget::new(
        Coords::new(41.9, 12.5).unwrap(),
        Some("IT".to_owned()),
        "en",
    );

    assert!(matches!(
        client.fetch_warnings(&it_target, &stop),
        Err(Error::NoNetwork | Error::NotUnderstood { .. })
    ));

    let tight_client = SkyClient::new(Proxies::None, Trust::System, None)
        .with_endpoints(server.endpoints())
        .with_max_warnings_bytes(64);

    assert!(matches!(
        tight_client.fetch_warnings(&no_target, &stop),
        Err(Error::TooLarge { .. })
    ));

    let forecast = client
        .fetch_forecast_for_place(Coords::new(48.9, 2.3).unwrap(), Some("FR"), "en", &stop)
        .expect("broken warnings must never lose the forecast");

    assert!(forecast.warnings.is_empty());
    assert_eq!(forecast.warnings_fetched_at, None);
}

#[derive(Serialize)]
struct LegacyForecastV1 {
    coords: Coords,
    timezone: String,
    utc_offset_seconds: i32,
    elevation_m: Option<f32>,
    fetched_at_secs: i64,
    current: Current,
    quarter_hours: Vec<QuarterHour>,
    hourly: Vec<HourPoint>,
    daily: Vec<DayForecast>,
    air: Option<AirQuality>,
}

#[test]
fn old_v1_cache_loads_unchanged_and_v2_cache_round_trips_warnings() {
    let fetched_at: Timestamp = "2027-01-02T06:00:00Z".parse().unwrap();
    let forecast = parse_forecast(minimal_forecast_json().as_bytes(), fetched_at).unwrap();

    let v1 = LegacyForecastV1 {
        coords: forecast.coords,
        timezone: forecast.timezone.clone(),
        utc_offset_seconds: forecast.utc_offset_seconds,
        elevation_m: forecast.elevation_m,
        fetched_at_secs: forecast.fetched_at.as_second(),
        current: forecast.current.clone(),
        quarter_hours: forecast.quarter_hours.clone(),
        hourly: forecast.hourly.clone(),
        daily: forecast.daily.clone(),
        air: forecast.air.clone(),
    };
    let payload = postcard::to_stdvec(&v1).unwrap();
    let checksum = crc32fast::hash(&payload);

    let mut v1_bytes = Vec::new();

    v1_bytes.extend_from_slice(&CACHE_MAGIC);
    v1_bytes.extend_from_slice(&1_u32.to_le_bytes());
    v1_bytes.extend_from_slice(&checksum.to_le_bytes());
    v1_bytes.extend_from_slice(&payload);

    let loaded_v1 = decode_cached(&v1_bytes).expect("v1 cache must load unchanged");

    assert_eq!(
        loaded_v1.current.temperature_c,
        forecast.current.temperature_c
    );
    assert!(loaded_v1.warnings.is_empty());
    assert_eq!(loaded_v1.warnings_fetched_at, None);

    let dir = temp_cache_dir("roundtrip");
    let cache = ForecastCache::new(&dir);
    let target = WarningTarget::new(
        Coords::new(33.0, -115.5).unwrap(),
        Some("US".to_owned()),
        "en",
    );
    let mut with_warnings = forecast;

    with_warnings.warnings =
        parse_nws_geojson(REAL_NWS_GEOJSON.as_bytes(), &target, fetched_at).unwrap();
    with_warnings.warnings_fetched_at = Some(fetched_at);

    cache.save(&with_warnings).unwrap();

    let loaded_v2 = cache
        .load(with_warnings.coords)
        .unwrap()
        .expect("v2 cached");

    assert_eq!(loaded_v2.warnings.len(), 1);
    assert_eq!(loaded_v2.warnings[0].event, "Wind Advisory");
    assert_eq!(loaded_v2.warnings_fetched_at, Some(fetched_at));

    let _ = fs::remove_dir_all(&dir);
}

const REAL_GERMANY_CAP_XML: &str = r#"<?xml version="1.0" encoding="utf-8" standalone="yes" ?>
<alert xmlns="urn:oasis:names:tc:emergency:cap:1.2">
  <identifier>2.49.0.0.276.0.DWD.PVW.1798842180000.899f121f-1828-4f4d-8e18-660c7494b0b9.MUL</identifier>
  <sender>opendata@dwd.de</sender>
  <sent>2027-01-01T23:23:00+01:00</sent>
  <status>Actual</status>
  <msgType>Update</msgType>
  <scope>Public</scope>
  <info>
    <language>de-DE</language>
    <category>Met</category>
    <event>SCHWERES GEWITTER mit ORKANBÖEN</event>
    <urgency>Immediate</urgency>
    <severity>Severe</severity>
    <certainty>Likely</certainty>
    <onset>2027-01-01T23:23:00+01:00</onset>
    <expires>2027-01-02T12:00:00+01:00</expires>
    <senderName>Deutscher Wetterdienst</senderName>
    <description>Schwere Gewitter mit Orkanböen.</description>
    <web>https://www.dwd.de/DE/wetter/warnungen_gemeinden/warnWetter_node.html</web>
    <area>
      <areaDesc>Kreis Weißenburg-Gunzenhausen</areaDesc>
      <geocode>
        <valueName>EMMA_ID</valueName>
        <value>DE410</value>
      </geocode>
    </area>
  </info>
</alert>"#;

const REAL_SPAIN_CAP_XML: &str = r#"<?xml version="1.0" encoding="utf-8" standalone="yes" ?>
<alert xmlns="urn:oasis:names:tc:emergency:cap:1.2">
  <identifier>2.49.0.0.724.0.ES.270101102610.713603PRP2021499170</identifier>
  <sender>http://www.aemet.es</sender>
  <sent>2027-01-01T10:26:10+00:00</sent>
  <status>Actual</status>
  <msgType>Update</msgType>
  <scope>Public</scope>
  <info>
    <language>es-ES</language>
    <category>Met</category>
    <event>Aviso de lluvias de nivel amarillo</event>
    <urgency>Future</urgency>
    <severity>Moderate</severity>
    <certainty>Likely</certainty>
    <onset>2027-01-01T21:00:00+01:00</onset>
    <expires>2027-01-02T14:59:59+01:00</expires>
    <senderName>AEMET. Agencia Estatal de Meteorología</senderName>
    <headline>Aviso de lluvias de nivel amarillo. Miño de Pontevedra</headline>
    <description>Precipitación acumulada en 12 horas: 40 mm.</description>
    <instruction>Esté atento. Manténgase informado de la predicción meteorológica.</instruction>
    <web>https://www.aemet.es/es/eltiempo/prediccion/avisos</web>
    <area>
      <areaDesc>Miño de Pontevedra</areaDesc>
      <geocode>
        <valueName>EMMA_ID</valueName>
        <value>ES217</value>
      </geocode>
    </area>
  </info>
  <info>
    <language>en-GB</language>
    <category>Met</category>
    <event>Yellow Rain Warning</event>
    <urgency>Future</urgency>
    <severity>Moderate</severity>
    <certainty>Likely</certainty>
    <onset>2027-01-01T21:00:00+01:00</onset>
    <expires>2027-01-02T14:59:59+01:00</expires>
    <senderName>AEMET. State Meteorological Agency</senderName>
    <description>Accumulated rainfall in 12 hours: 40 mm.</description>
    <web>https://www.aemet.es/en/eltiempo/prediccion/avisos</web>
    <area>
      <areaDesc>Miño de Pontevedra</areaDesc>
      <geocode>
        <valueName>EMMA_ID</valueName>
        <value>ES217</value>
      </geocode>
    </area>
  </info>
</alert>"#;

const REAL_NORWAY_CAP_XML: &str = r#"<?xml version="1.0" encoding="utf-8" standalone="yes" ?>
<alert xmlns="urn:oasis:names:tc:emergency:cap:1.2">
  <identifier>2.49.0.1.578.0.20261231104637.053</identifier>
  <sender>meteorologi@met.no</sender>
  <sent>2026-12-31T12:49:02+00:00</sent>
  <status>Actual</status>
  <msgType>Alert</msgType>
  <scope>Public</scope>
  <info>
    <language>no</language>
    <category>Met</category>
    <event>Kuling</event>
    <urgency>Future</urgency>
    <severity>Moderate</severity>
    <certainty>Likely</certainty>
    <onset>2027-01-01T00:00:00+00:00</onset>
    <expires>2027-01-02T15:00:00+00:00</expires>
    <senderName>Meteorologisk Institutt</senderName>
    <headline>Kuling, gult nivå, Torsvåg - Fruholmen</headline>
    <description>Fra natt til fredag sørøstlig stiv kuling 15 m/s.</description>
    <web>https://www.met.no/vaer-og-klima/ekstremvaervarsler-og-andre-farevarsler</web>
    <area>
      <areaDesc>Torsvåg - Fruholmen</areaDesc>
      <polygon>70.1832,21.6 70.462684,21.334715 70.4112,20.8072 70.342,20.1677 70.3127,19.2152 70.039,19.9602 70.1832,21.6</polygon>
    </area>
  </info>
</alert>"#;

#[test]
fn emma_regions_resolve_european_cities_and_border_points_match_both_sides() {
    let cities = [
        ("DE", 52.5, 13.4),
        ("AT", 48.2, 16.4),
        ("ES", 40.4, -3.7),
        ("PL", 52.2, 21.0),
        ("FI", 60.2, 24.9),
        ("GR", 38.0, 23.7),
        ("IT", 41.9, 12.5),
        ("PT", 38.7, -9.1),
        ("FR", 48.9, 2.3),
    ];

    for (country, lat, lon) in cities {
        let codes = emma_regions_for(country, Coords::new(lat, lon).unwrap());

        assert!(
            !codes.is_empty(),
            "expected EMMA_ID for {country} at ({lat}, {lon})"
        );
    }

    let border_codes = emma_regions_for("DE", Coords::new(49.0, 11.0).unwrap());

    assert!(
        border_codes.len() >= 2,
        "border point should match adjacent regions: {border_codes:?}"
    );
    assert!(emma_regions_for("JP", Coords::new(35.7, 139.7).unwrap()).is_empty());
}

#[test]
fn real_germany_spain_and_norway_cap_fixtures_match_by_emma_id_and_polygon() {
    let now: Timestamp = "2027-01-02T06:00:00Z".parse().unwrap();

    let de_coords = Coords::new(49.0, 11.0).unwrap();
    let de_codes = emma_regions_for("DE", de_coords);

    let de_target =
        WarningTarget::new(de_coords, Some("DE".to_owned()), "de").with_region_codes(de_codes);
    let de = parse_cap_xml(
        REAL_GERMANY_CAP_XML.as_bytes(),
        WarningSource::MeteoAlarm,
        &de_target,
        now,
    )
    .unwrap();

    assert_eq!(de.len(), 1);
    assert_eq!(de[0].event, "SCHWERES GEWITTER mit ORKANBÖEN");
    assert_eq!(de[0].severity, WarningSeverity::Severe);

    let es_coords = Coords::new(42.1, -8.5).unwrap();
    let es_codes = emma_regions_for("ES", es_coords);

    let es_target =
        WarningTarget::new(es_coords, Some("ES".to_owned()), "en").with_region_codes(es_codes);
    let es = parse_cap_xml(
        REAL_SPAIN_CAP_XML.as_bytes(),
        WarningSource::MeteoAlarm,
        &es_target,
        now,
    )
    .unwrap();

    assert_eq!(es.len(), 1);
    assert_eq!(es[0].event, "Yellow Rain Warning");
    assert_eq!(es[0].language.as_deref(), Some("en-GB"));

    let no_target = WarningTarget::new(
        Coords::new(70.3, 20.5).unwrap(),
        Some("NO".to_owned()),
        "no",
    );
    let no = parse_cap_xml(
        REAL_NORWAY_CAP_XML.as_bytes(),
        WarningSource::MeteoAlarm,
        &no_target,
        now,
    )
    .unwrap();

    assert_eq!(no.len(), 1);
    assert_eq!(no[0].event, "Kuling");
}

#[test]
fn streaming_atom_parser_handles_a_feed_several_times_larger_than_germany() {
    let now: Timestamp = "2027-01-02T06:00:00Z".parse().unwrap();
    let entry_count = 10_000usize;
    let mut xml = String::with_capacity(entry_count * 500);

    xml.push_str(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns="http://www.w3.org/2005/Atom" xmlns:cap="urn:oasis:names:tc:emergency:cap:1.2">"#,
    );

    for idx in 0..entry_count {
        xml.push_str(&format!(
            r#"<entry>
  <cap:geocode><valueName>EMMA_ID</valueName><value>DE{:03}</value></cap:geocode>
  <cap:severity>Moderate</cap:severity>
  <cap:status>Actual</cap:status>
  <cap:scope>Public</cap:scope>
  <cap:expires>2030-01-02T12:00:00Z</cap:expires>
  <cap:identifier>storm-{idx}</cap:identifier>
  <link type="application/cap+xml" href="https://feeds.meteoalarm.org/api/v1/warnings/feeds-germany/storm-{idx}"/>
</entry>"#,
            idx % 400
        ));
    }

    xml.push_str("</feed>");

    assert!(xml.len() > 3_500_000);

    let entries = parse_meteoalarm_atom(xml.as_bytes(), now).unwrap();

    assert_eq!(entries.len(), entry_count);
}

#[test]
fn meteoalarm_prefilters_by_geocode_sorts_by_severity_and_rejects_foreign_cap_origins() {
    let addr_cell: Arc<Mutex<Option<SocketAddr>>> = Arc::new(Mutex::new(None));
    let addr_for_handler = Arc::clone(&addr_cell);

    let server = MockServer::start(move |path| {
        let addr = addr_for_handler.lock().unwrap();

        if path == "/meteoalarm/atom-germany" {
            let mut xml = String::from(
                r#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns="http://www.w3.org/2005/Atom" xmlns:cap="urn:oasis:names:tc:emergency:cap:1.2">"#,
            );

            for idx in 0..200 {
                xml.push_str(&format!(
                    r#"<entry>
  <cap:geocode><valueName>EMMA_ID</valueName><value>DE999</value></cap:geocode>
  <cap:severity>Extreme</cap:severity>
  <cap:status>Actual</cap:status>
  <cap:scope>Public</cap:scope>
  <cap:expires>2035-01-01T12:00:00Z</cap:expires>
  <cap:identifier>other-{idx}</cap:identifier>
  <link type="application/cap+xml" href="http://{addr}/cap/other-{idx}.xml"/>
</entry>"#
                ));
            }

            xml.push_str(&format!(
                r#"<entry>
  <cap:geocode><valueName>EMMA_ID</valueName><value>DE410</value></cap:geocode>
  <cap:severity>Minor</cap:severity>
  <cap:status>Actual</cap:status>
  <cap:scope>Public</cap:scope>
  <cap:expires>2035-01-01T12:00:00Z</cap:expires>
  <cap:identifier>hit-minor</cap:identifier>
  <link type="application/cap+xml" href="http://{addr}/cap/hit-minor.xml"/>
</entry>
<entry>
  <cap:geocode><valueName>EMMA_ID</valueName><value>DE410</value></cap:geocode>
  <cap:severity>Extreme</cap:severity>
  <cap:status>Actual</cap:status>
  <cap:scope>Public</cap:scope>
  <cap:expires>2035-01-01T12:00:00Z</cap:expires>
  <cap:identifier>hit-extreme</cap:identifier>
  <link type="application/cap+xml" href="http://{addr}/cap/hit-extreme.xml"/>
</entry>
<entry>
  <cap:geocode><valueName>EMMA_ID</valueName><value>DE410</value></cap:geocode>
  <cap:severity>Extreme</cap:severity>
  <cap:status>Actual</cap:status>
  <cap:scope>Public</cap:scope>
  <cap:expires>2035-01-01T12:00:00Z</cap:expires>
  <cap:identifier>foreign-host</cap:identifier>
  <link type="application/cap+xml" href="https://evil.example/cap/foreign.xml"/>
</entry>
</feed>"#
            ));

            MockReply::ok(xml)
        } else if path == "/cap/hit-extreme.xml" {
            MockReply::ok(
                REAL_GERMANY_CAP_XML
                    .replace("2027-01-02T12:00:00+01:00", "2035-01-01T12:00:00+01:00"),
            )
        } else if path == "/cap/hit-minor.xml" {
            MockReply::ok(
                REAL_GERMANY_CAP_XML
                    .replace("899f121f-1828-4f4d-8e18-660c7494b0b9", "minor-id-1")
                    .replace("Severe", "Minor")
                    .replace("SCHWERES GEWITTER mit ORKANBÖEN", "Glätte")
                    .replace("2027-01-02T12:00:00+01:00", "2035-01-01T12:00:00+01:00"),
            )
        } else {
            MockReply::status(404, b"unexpected")
        }
    });

    *addr_cell.lock() = Some(server.addr);

    let client =
        SkyClient::new(Proxies::None, Trust::System, None).with_endpoints(server.endpoints());
    let stop = Stop::new();
    let target = WarningTarget::new(
        Coords::new(49.0, 11.0).unwrap(),
        Some("DE".to_owned()),
        "de",
    );

    let fetched = client.fetch_warnings(&target, &stop).unwrap();

    assert_eq!(fetched.warnings.len(), 2);
    assert!(!fetched.complete);

    let paths: Vec<String> = server.requests().into_iter().map(|req| req.path).collect();

    assert_eq!(
        paths,
        vec![
            "/meteoalarm/atom-germany",
            "/cap/hit-extreme.xml",
            "/cap/hit-minor.xml",
        ]
    );

    let refs = parse_meteoalarm_atom(
        br#"<feed xmlns="http://www.w3.org/2005/Atom" xmlns:cap="urn:oasis:names:tc:emergency:cap:1.2">
          <entry>
            <cap:geocode><valueName>EMMA_ID</valueName><value>DE410</value></cap:geocode>
            <cap:severity>Minor</cap:severity>
            <link type="application/cap+xml" href="https://feeds.meteoalarm.org/a"/>
          </entry>
          <entry>
            <cap:geocode><valueName>EMMA_ID</valueName><value>DE410</value></cap:geocode>
            <cap:severity>Extreme</cap:severity>
            <link type="application/cap+xml" href="https://feeds.meteoalarm.org/b"/>
          </entry>
        </feed>"#,
        "2027-01-02T06:00:00Z".parse().unwrap(),
    )
    .unwrap();
    let selected = select_atom_cap_urls(&refs, &target, 1);

    assert_eq!(selected, vec!["https://feeds.meteoalarm.org/b"]);
}

#[test]
fn failed_warning_fetch_preserves_earlier_unexpired_warnings_in_cache() {
    let fail_warnings = Arc::new(AtomicBool::new(false));
    let fail_flag = Arc::clone(&fail_warnings);

    let server = MockServer::start(move |path| {
        if path.starts_with("/v1/forecast") {
            MockReply::ok(minimal_forecast_json())
        } else if path.starts_with("/v1/air-quality") {
            MockReply::ok(r#"{"current":{}}"#)
        } else if path.starts_with("/nws/alerts/active") {
            if fail_flag.load(Ordering::Relaxed) {
                MockReply::status(503, b"temporarily unavailable")
            } else {
                MockReply::ok(
                    REAL_NWS_GEOJSON
                        .replace("2027-01-03T03:00:00-07:00", "2035-01-03T03:00:00-07:00"),
                )
            }
        } else {
            MockReply::status(404, b"missing")
        }
    });

    let dir = temp_cache_dir("preserve");
    let client = SkyClient::new(Proxies::None, Trust::System, Some(ForecastCache::new(&dir)))
        .with_endpoints(server.endpoints());
    let stop = Stop::new();
    let coords = Coords::new(33.0, -115.5).unwrap();

    let first = client
        .fetch_forecast_for_place(coords, Some("US"), "en", &stop)
        .unwrap();

    assert_eq!(first.warnings.len(), 1);
    assert!(first.warnings_fetched_at.is_some());

    let original_second = first.warnings_fetched_at.map(Timestamp::as_second);

    fail_warnings.store(true, Ordering::Relaxed);

    let second = client
        .fetch_forecast_for_place(coords, Some("US"), "en", &stop)
        .unwrap();

    assert_eq!(second.warnings.len(), 1);
    assert_eq!(second.warnings[0].event, "Wind Advisory");
    assert_eq!(
        second.warnings_fetched_at.map(Timestamp::as_second),
        original_second
    );

    let cached = client.cached_forecast(coords).unwrap().unwrap();

    assert_eq!(cached.warnings.len(), 1);
    assert_eq!(
        cached.warnings_fetched_at.map(Timestamp::as_second),
        original_second
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn greek_warning_with_200_characters_passes_validation_and_caches() {
    let fetched_at: Timestamp = "2027-01-02T06:00:00Z".parse().unwrap();
    let mut forecast = parse_forecast(minimal_forecast_json().as_bytes(), fetched_at).unwrap();
    let greek_area = "Αττική και Βόρειο Αιγαίο ".repeat(8);

    assert!(greek_area.chars().count() <= 256);
    assert!(greek_area.len() > 256);

    forecast.warnings = vec![Warning {
        id: "gr-1".to_owned(),
        source: WarningSource::MeteoAlarm,
        event: "Ισχυρή βροχόπτωση".to_owned(),
        severity: WarningSeverity::Severe,
        certainty: WarningCertainty::Likely,
        urgency: WarningUrgency::Expected,
        area: greek_area.clone(),
        sent: fetched_at,
        onset: Some(fetched_at),
        expires: "2027-01-02T18:00:00Z".parse().unwrap(),
        headline: None,
        description: "Έντονες βροχοπτώσεις και καταιγίδες.".to_owned(),
        instruction: None,
        sender: "Εθνική Μετεωρολογική Υπηρεσία".to_owned(),
        link: Some("https://meteoalarm.org/".to_owned()),
        language: Some("el-GR".to_owned()),
    }];
    forecast.warnings_fetched_at = Some(fetched_at);

    let encoded = encode_cached(&forecast).expect("Greek warning encodes");
    let decoded = decode_cached(&encoded).expect("Greek warning decodes");

    assert_eq!(decoded.warnings.len(), 1);
    assert_eq!(decoded.warnings[0].area, greek_area);
}

#[test]
fn sixty_four_full_length_warnings_are_bounded_to_fit_in_cache() {
    let now: Timestamp = "2027-01-02T06:00:00Z".parse().unwrap();
    let target = WarningTarget::new(
        Coords::new(33.0, -115.5).unwrap(),
        Some("US".to_owned()),
        "en",
    );
    let long_desc = "A".repeat(8_000);
    let long_inst = "B".repeat(4_000);

    let mut features = Vec::new();

    for idx in 0..64 {
        let severity = if idx == 0 { "Extreme" } else { "Moderate" };

        features.push(format!(
            r#"{{
                "properties": {{
                    "id": "big-{idx}",
                    "status": "Actual",
                    "messageType": "Alert",
                    "severity": "{severity}",
                    "event": "Storm Warning {idx}",
                    "sent": "2027-01-02T05:00:00Z",
                    "expires": "2027-01-03T00:00:00Z",
                    "description": "{long_desc}",
                    "instruction": "{long_inst}"
                }}
            }}"#
        ));
    }

    let json = format!("{{\"features\":[{}]}}", features.join(","));
    let parsed = parse_nws_geojson(json.as_bytes(), &target, now).unwrap();

    assert!(!parsed.is_empty());
    assert_eq!(parsed[0].severity, WarningSeverity::Extreme);

    let mut forecast = parse_forecast(minimal_forecast_json().as_bytes(), now).unwrap();

    forecast.warnings = parsed;
    forecast.warnings_fetched_at = Some(now);

    let encoded = encode_cached(&forecast).expect("bounded warnings fit in cache");

    assert!(encoded.len() < MAX_CACHE_FILE_BYTES);
    assert!(encoded.len() < MAX_WARNINGS_TOTAL_BYTES + 64 * 1024);

    let decoded = decode_cached(&encoded).expect("bounded warnings decode cleanly");

    assert_eq!(decoded.warnings[0].id, "big-0");
}

#[test]
fn failed_or_truncated_cap_fetches_mark_incomplete_while_404_and_410_stay_complete() {
    let addr_cell: Arc<Mutex<Option<SocketAddr>>> = Arc::new(Mutex::new(None));
    let addr_for_handler = Arc::clone(&addr_cell);

    let server = MockServer::start(move |path| {
        let addr = addr_for_handler.lock().unwrap();

        if path == "/meteoalarm/atom-germany" {
            let xml = format!(
                r#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns="http://www.w3.org/2005/Atom" xmlns:cap="urn:oasis:names:tc:emergency:cap:1.2">
  <entry>
    <cap:geocode><valueName>EMMA_ID</valueName><value>DE410</value></cap:geocode>
    <cap:severity>Severe</cap:severity>
    <cap:status>Actual</cap:status>
    <cap:scope>Public</cap:scope>
    <cap:expires>2035-01-01T12:00:00Z</cap:expires>
    <cap:identifier>cap-fail</cap:identifier>
    <link type="application/cap+xml" href="http://{addr}/cap/fail.xml"/>
  </entry>
</feed>"#
            );

            MockReply::ok(xml)
        } else if path == "/meteoalarm/atom-austria" {
            let xml = format!(
                r#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns="http://www.w3.org/2005/Atom" xmlns:cap="urn:oasis:names:tc:emergency:cap:1.2">
  <entry>
    <cap:geocode><valueName>EMMA_ID</valueName><value>AT503</value></cap:geocode>
    <cap:severity>Moderate</cap:severity>
    <cap:status>Actual</cap:status>
    <cap:scope>Public</cap:scope>
    <cap:expires>2035-01-01T12:00:00Z</cap:expires>
    <cap:identifier>cap-404</cap:identifier>
    <link type="application/cap+xml" href="http://{addr}/cap/withdrawn-404.xml"/>
  </entry>
  <entry>
    <cap:geocode><valueName>EMMA_ID</valueName><value>AT503</value></cap:geocode>
    <cap:severity>Moderate</cap:severity>
    <cap:status>Actual</cap:status>
    <cap:scope>Public</cap:scope>
    <cap:expires>2035-01-01T12:00:00Z</cap:expires>
    <cap:identifier>cap-410</cap:identifier>
    <link type="application/cap+xml" href="http://{addr}/cap/withdrawn-410.xml"/>
  </entry>
</feed>"#
            );

            MockReply::ok(xml)
        } else if path == "/meteoalarm/atom-spain" {
            let mut xml = String::from(
                r#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns="http://www.w3.org/2005/Atom" xmlns:cap="urn:oasis:names:tc:emergency:cap:1.2">"#,
            );

            for idx in 0..=MAX_CAP_FETCHES {
                xml.push_str(&format!(
                    r#"<entry>
  <cap:geocode><valueName>EMMA_ID</valueName><value>ES217</value></cap:geocode>
  <cap:severity>Moderate</cap:severity>
  <cap:status>Actual</cap:status>
  <cap:scope>Public</cap:scope>
  <cap:expires>2035-01-01T12:00:00Z</cap:expires>
  <cap:identifier>es-{idx}</cap:identifier>
  <link type="application/cap+xml" href="http://{addr}/cap/es-{idx}.xml"/>
</entry>"#
                ));
            }

            xml.push_str("</feed>");
            MockReply::ok(xml)
        } else if path == "/cap/fail.xml" {
            MockReply::status(500, b"boom")
        } else if path == "/cap/withdrawn-404.xml" {
            MockReply::status(404, b"gone")
        } else if path == "/cap/withdrawn-410.xml" {
            MockReply::status(410, b"gone")
        } else if path.starts_with("/cap/es-") {
            MockReply::ok(
                REAL_SPAIN_CAP_XML
                    .replace("2027-01-02T14:59:59+01:00", "2035-01-02T14:59:59+01:00"),
            )
        } else {
            MockReply::status(404, b"missing")
        }
    });

    *addr_cell.lock() = Some(server.addr);

    let client =
        SkyClient::new(Proxies::None, Trust::System, None).with_endpoints(server.endpoints());
    let stop = Stop::new();

    let de = client
        .fetch_warnings(
            &WarningTarget::new(
                Coords::new(49.0, 11.0).unwrap(),
                Some("DE".to_owned()),
                "de",
            ),
            &stop,
        )
        .unwrap();

    assert!(!de.complete);
    assert!(de.warnings.is_empty());

    let at = client
        .fetch_warnings(
            &WarningTarget::new(
                Coords::new(47.8, 13.0).unwrap(),
                Some("AT".to_owned()),
                "en",
            )
            .with_region_codes(vec!["AT503".to_owned()]),
            &stop,
        )
        .unwrap();

    assert!(at.complete);
    assert!(at.warnings.is_empty());

    let es = client
        .fetch_warnings(
            &WarningTarget::new(
                Coords::new(42.1, -8.5).unwrap(),
                Some("ES".to_owned()),
                "en",
            ),
            &stop,
        )
        .unwrap();

    assert!(!es.complete);
}

#[test]
fn code_only_country_with_no_region_match_marks_incomplete_and_every_country_is_accounted_for() {
    let known_polygon_countries = ["CH", "GB", "NO"];
    let known_unmapped = ["AD", "EE", "IL", "LU", "SE", "UA"];

    for &(iso, _) in meteoalarm_countries() {
        let in_emma = emma_has_country(iso);
        let is_poly = known_polygon_countries.contains(&iso);
        let is_unmapped = known_unmapped.contains(&iso);

        assert!(
            in_emma || is_poly || is_unmapped,
            "country {iso} is neither in EMMA table nor accounted for"
        );
    }

    let addr_cell: Arc<Mutex<Option<SocketAddr>>> = Arc::new(Mutex::new(None));
    let addr_for_handler = Arc::clone(&addr_cell);

    let server = MockServer::start(move |path| {
        let addr = addr_for_handler.lock().unwrap();

        if path == "/meteoalarm/atom-estonia" {
            let xml = format!(
                r#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns="http://www.w3.org/2005/Atom" xmlns:cap="urn:oasis:names:tc:emergency:cap:1.2">
  <entry>
    <cap:geocode><valueName>EMMA_ID</valueName><value>EE001</value></cap:geocode>
    <cap:severity>Severe</cap:severity>
    <cap:status>Actual</cap:status>
    <cap:scope>Public</cap:scope>
    <cap:expires>2035-01-01T12:00:00Z</cap:expires>
    <cap:identifier>ee-1</cap:identifier>
    <link type="application/cap+xml" href="http://{addr}/cap/ee-1.xml"/>
  </entry>
</feed>"#
            );

            MockReply::ok(xml)
        } else {
            MockReply::status(404, b"missing")
        }
    });

    *addr_cell.lock() = Some(server.addr);

    let client =
        SkyClient::new(Proxies::None, Trust::System, None).with_endpoints(server.endpoints());
    let stop = Stop::new();

    let ee = client
        .fetch_warnings(
            &WarningTarget::new(
                Coords::new(59.4, 24.7).unwrap(),
                Some("EE".to_owned()),
                "en",
            ),
            &stop,
        )
        .unwrap();

    assert!(!ee.complete);
}

#[test]
fn truncated_atom_feed_ending_before_closing_tag_is_refused() {
    let now: Timestamp = "2027-01-02T06:00:00Z".parse().unwrap();
    let truncated = br#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns="http://www.w3.org/2005/Atom" xmlns:cap="urn:oasis:names:tc:emergency:cap:1.2">
  <entry>
    <cap:status>Actual</cap:status>
    <link type="application/cap+xml" href="https://feeds.meteoalarm.org/a"/>
  </entry>"#;

    assert!(matches!(
        parse_meteoalarm_atom(truncated, now),
        Err(Error::NotUnderstood {
            what: Malformed::Xml
        })
    ));
}

#[test]
fn polygons_in_nws_eccc_and_cap_honour_the_border_margin_for_rounded_coordinates() {
    let now: Timestamp = "2027-01-02T06:00:00Z".parse().unwrap();
    let just_outside_eccc = WarningTarget::new(
        Coords::new(54.96, -112.5).unwrap(),
        Some("CA".to_owned()),
        "en",
    );

    let eccc = parse_eccc_geojson(REAL_ECCC_GEOJSON.as_bytes(), &just_outside_eccc, now).unwrap();

    assert_eq!(eccc.len(), 1);

    let far_outside_eccc = WarningTarget::new(
        Coords::new(54.8, -112.5).unwrap(),
        Some("CA".to_owned()),
        "en",
    );

    assert!(
        parse_eccc_geojson(REAL_ECCC_GEOJSON.as_bytes(), &far_outside_eccc, now)
            .unwrap()
            .is_empty()
    );

    let nws_poly = r#"{
        "features": [{
            "geometry": {
                "type": "Polygon",
                "coordinates": [[
                    [-100.0, 40.0],
                    [-99.0, 40.0],
                    [-99.0, 41.0],
                    [-100.0, 41.0],
                    [-100.0, 40.0]
                ]]
            },
            "properties": {
                "id": "nws-border",
                "status": "Actual",
                "messageType": "Alert",
                "severity": "Severe",
                "event": "Severe Thunderstorm Warning",
                "sent": "2027-01-02T05:00:00Z",
                "expires": "2027-01-02T12:00:00Z"
            }
        }]
    }"#;
    let nws_near = WarningTarget::new(
        Coords::new(39.96, -99.5).unwrap(),
        Some("US".to_owned()),
        "en",
    );

    assert_eq!(
        parse_nws_geojson(nws_poly.as_bytes(), &nws_near, now)
            .unwrap()
            .len(),
        1
    );

    let cap_near = WarningTarget::new(
        Coords::new(70.0, 20.0).unwrap(),
        Some("NO".to_owned()),
        "no",
    );

    assert_eq!(
        parse_cap_xml(
            REAL_NORWAY_CAP_XML.as_bytes(),
            WarningSource::MeteoAlarm,
            &cap_near,
            now
        )
        .unwrap()
        .len(),
        1
    );
}

#[test]
fn two_places_in_the_same_country_share_one_meteoalarm_atom_feed_fetch() {
    let addr_cell: Arc<Mutex<Option<SocketAddr>>> = Arc::new(Mutex::new(None));
    let addr_for_handler = Arc::clone(&addr_cell);

    let server = MockServer::start(move |path| {
        let addr = addr_for_handler.lock().unwrap();

        if path == "/meteoalarm/atom-germany" {
            let xml = format!(
                r#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns="http://www.w3.org/2005/Atom" xmlns:cap="urn:oasis:names:tc:emergency:cap:1.2">
  <entry>
    <cap:geocode><valueName>EMMA_ID</valueName><value>DE410</value></cap:geocode>
    <cap:severity>Severe</cap:severity>
    <cap:status>Actual</cap:status>
    <cap:scope>Public</cap:scope>
    <cap:expires>2035-01-01T12:00:00Z</cap:expires>
    <cap:identifier>de-shared</cap:identifier>
    <link type="application/cap+xml" href="http://{addr}/cap/de-shared.xml"/>
  </entry>
</feed>"#
            );

            MockReply::ok(xml)
        } else if path == "/cap/de-shared.xml" {
            MockReply::ok(
                REAL_GERMANY_CAP_XML
                    .replace("2027-01-02T12:00:00+01:00", "2035-01-01T12:00:00+01:00"),
            )
        } else {
            MockReply::status(404, b"missing")
        }
    });

    *addr_cell.lock() = Some(server.addr);

    let client =
        SkyClient::new(Proxies::None, Trust::System, None).with_endpoints(server.endpoints());
    let stop = Stop::new();

    let place_one = WarningTarget::new(
        Coords::new(49.0, 11.0).unwrap(),
        Some("DE".to_owned()),
        "de",
    );
    let place_two = WarningTarget::new(
        Coords::new(52.5, 13.4).unwrap(),
        Some("DE".to_owned()),
        "de",
    );

    let first = client.fetch_warnings(&place_one, &stop).unwrap();
    let second = client.fetch_warnings(&place_two, &stop).unwrap();

    assert_eq!(first.warnings.len(), 1);
    assert!(second.warnings.is_empty());

    let atom_requests = server
        .requests()
        .into_iter()
        .filter(|req| req.path == "/meteoalarm/atom-germany")
        .count();

    assert_eq!(atom_requests, 1);
}
