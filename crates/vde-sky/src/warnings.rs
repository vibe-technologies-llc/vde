use std::{
    cmp::Ordering,
    collections::{HashMap, HashSet},
};

use jiff::Timestamp;
use roxmltree::{Document, Node, ParsingOptions};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use vde_fetching::Address;

use crate::{
    Coords, Error, Malformed,
    weather::{serde_opt_timestamp, serde_timestamp},
    words,
};

pub const MAX_WARNINGS: usize = 64;
pub const MAX_WARNINGS_RESPONSE_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_CAP_FETCHES: usize = 32;
pub const MAX_XML_DEPTH: usize = 32;
pub const MAX_XML_NODES: u32 = 50_000;
pub const MAX_JSON_DEPTH: usize = 32;
pub const MAX_POLYGONS: usize = 64;
pub const MAX_POLYGON_POINTS: usize = 4_096;
pub const MAX_REFERENCES: usize = 64;
pub const MAX_INFO_BLOCKS: usize = 16;
pub const MAX_ATOM_ENTRIES: usize = 4_096;
pub const MAX_FEATURES: usize = 256;
pub const MAX_EVENT_LEN: usize = 160;
pub const MAX_AREA_LEN: usize = 256;
pub const MAX_HEADLINE_LEN: usize = 512;
pub const MAX_DESCRIPTION_LEN: usize = 8_192;
pub const MAX_INSTRUCTION_LEN: usize = 4_096;
pub const MAX_SENDER_LEN: usize = 160;
pub const MAX_ID_LEN: usize = 256;
pub const MAX_URL_LEN: usize = 512;

const ATOM_NS: &str = "http://www.w3.org/2005/Atom";
const CAP_NS: &str = "urn:oasis:names:tc:emergency:cap:1.2";
const EARTH_RADIUS_KM: f64 = 6_371.008_8;

const METEOALARM_COUNTRIES: &[(&str, &str)] = &[
    ("AD", "andorra"),
    ("AT", "austria"),
    ("BA", "bosnia-and-herzegovina"),
    ("BE", "belgium"),
    ("BG", "bulgaria"),
    ("CH", "switzerland"),
    ("CY", "cyprus"),
    ("CZ", "czechia"),
    ("DE", "germany"),
    ("DK", "denmark"),
    ("EE", "estonia"),
    ("ES", "spain"),
    ("FI", "finland"),
    ("FR", "france"),
    ("GB", "united-kingdom"),
    ("GR", "greece"),
    ("HR", "croatia"),
    ("HU", "hungary"),
    ("IE", "ireland"),
    ("IL", "israel"),
    ("IS", "iceland"),
    ("IT", "italy"),
    ("LT", "lithuania"),
    ("LU", "luxembourg"),
    ("LV", "latvia"),
    ("MD", "moldova"),
    ("ME", "montenegro"),
    ("MK", "north-macedonia"),
    ("MT", "malta"),
    ("NL", "netherlands"),
    ("NO", "norway"),
    ("PL", "poland"),
    ("PT", "portugal"),
    ("RO", "romania"),
    ("RS", "serbia"),
    ("SE", "sweden"),
    ("SI", "slovenia"),
    ("SK", "slovakia"),
    ("UA", "ukraine"),
];

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, Deserialize, Serialize)]
pub enum WarningSource {
    Nws,
    MeteoAlarm,
    Eccc,
}

impl WarningSource {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Nws => "National Weather Service",
            Self::MeteoAlarm => "EUMETNET \u{2013} MeteoAlarm",
            Self::Eccc => "Environment and Climate Change Canada",
        }
    }

    pub const fn homepage(self) -> &'static str {
        match self {
            Self::Nws => "https://www.weather.gov/",
            Self::MeteoAlarm => "https://meteoalarm.org/",
            Self::Eccc => "https://weather.gc.ca/",
        }
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
pub enum WarningSeverity {
    Unknown,
    Minor,
    Moderate,
    Severe,
    Extreme,
}

impl WarningSeverity {
    pub fn name(self) -> &'static str {
        match self {
            Self::Extreme => words::warning_severity_extreme(),
            Self::Severe => words::warning_severity_severe(),
            Self::Moderate => words::warning_severity_moderate(),
            Self::Minor => words::warning_severity_minor(),
            Self::Unknown => words::warning_severity_unknown(),
        }
    }

    pub const fn is_high(self) -> bool {
        matches!(self, Self::Severe | Self::Extreme)
    }

    fn from_cap(text: &str) -> Self {
        match text.trim().to_ascii_lowercase().as_str() {
            "extreme" => Self::Extreme,
            "severe" => Self::Severe,
            "moderate" => Self::Moderate,
            "minor" => Self::Minor,
            _ => Self::Unknown,
        }
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, Deserialize, Serialize)]
pub enum WarningCertainty {
    Unknown,
    Unlikely,
    Possible,
    Likely,
    Observed,
}

impl WarningCertainty {
    fn from_cap(text: &str) -> Self {
        match text.trim().to_ascii_lowercase().as_str() {
            "observed" => Self::Observed,
            "likely" => Self::Likely,
            "possible" => Self::Possible,
            "unlikely" => Self::Unlikely,
            _ => Self::Unknown,
        }
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, Deserialize, Serialize)]
pub enum WarningUrgency {
    Unknown,
    Past,
    Future,
    Expected,
    Immediate,
}

impl WarningUrgency {
    fn from_cap(text: &str) -> Self {
        match text.trim().to_ascii_lowercase().as_str() {
            "immediate" => Self::Immediate,
            "expected" => Self::Expected,
            "future" => Self::Future,
            "past" => Self::Past,
            _ => Self::Unknown,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WarningMessageType {
    Alert,
    Update,
    Cancel,
}

impl WarningMessageType {
    fn from_cap(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "alert" => Some(Self::Alert),
            "update" => Some(Self::Update),
            "cancel" => Some(Self::Cancel),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Warning {
    pub id: String,
    pub source: WarningSource,
    pub event: String,
    pub severity: WarningSeverity,
    pub certainty: WarningCertainty,
    pub urgency: WarningUrgency,
    pub area: String,
    #[serde(with = "serde_timestamp")]
    pub sent: Timestamp,
    #[serde(with = "serde_opt_timestamp")]
    pub onset: Option<Timestamp>,
    #[serde(with = "serde_timestamp")]
    pub expires: Timestamp,
    pub headline: Option<String>,
    pub description: String,
    pub instruction: Option<String>,
    pub sender: String,
    pub link: Option<String>,
    pub language: Option<String>,
}

impl Warning {
    pub fn is_active_at(&self, now: Timestamp) -> bool {
        self.expires > now
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct WarningTarget {
    pub coords: Coords,
    pub country_code: Option<String>,
    pub region_codes: Vec<String>,
    pub language: String,
}

impl WarningTarget {
    pub fn new(coords: Coords, country_code: Option<String>, language: impl Into<String>) -> Self {
        Self {
            coords: coords.rounded(),
            country_code: country_code
                .map(|code| code.trim().to_ascii_uppercase())
                .filter(|code| !code.is_empty()),
            region_codes: Vec::new(),
            language: language.into(),
        }
    }

    pub fn with_region_codes(mut self, codes: Vec<String>) -> Self {
        self.region_codes = codes;
        self
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AtomWarningRef {
    pub identifier: String,
    pub cap_url: String,
    pub expires: Option<Timestamp>,
    pub geocodes: Vec<(String, String)>,
}

#[derive(Clone, Debug)]
pub(crate) struct ParsedWarning {
    pub warning: Warning,
    pub message_type: WarningMessageType,
    pub references: Vec<String>,
}

pub fn warning_source_for_country(country_code: &str) -> Option<WarningSource> {
    let code = country_code.trim().to_ascii_uppercase();

    if code == "US" {
        Some(WarningSource::Nws)
    } else if code == "CA" {
        Some(WarningSource::Eccc)
    } else if meteoalarm_slug_for_country(&code).is_some() {
        Some(WarningSource::MeteoAlarm)
    } else {
        None
    }
}

pub fn meteoalarm_slug_for_country(country_code: &str) -> Option<&'static str> {
    let code = country_code.trim().to_ascii_uppercase();

    METEOALARM_COUNTRIES
        .iter()
        .find(|(iso, _)| *iso == code)
        .map(|(_, slug)| *slug)
}

pub fn active_warnings(warnings: &[Warning], now: Timestamp) -> Vec<&Warning> {
    let mut active: Vec<&Warning> = warnings
        .iter()
        .filter(|warning| warning.is_active_at(now))
        .collect();

    active.sort_by(|left, right| compare_warnings(left, right));
    active
}

pub fn sanitize_https_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();

    if trimmed.is_empty()
        || trimmed.len() > MAX_URL_LEN
        || !trimmed.starts_with("https://")
        || trimmed
            .chars()
            .any(|character| character.is_control() || character.is_whitespace())
    {
        return None;
    }

    Address::read(trimmed).ok()?;
    Some(trimmed.to_owned())
}

pub fn point_in_polygon(point: Coords, ring: &[(f64, f64)]) -> bool {
    if ring.len() < 3 || ring.len() > MAX_POLYGON_POINTS {
        return false;
    }

    let mut distinct = 0usize;
    let mut shifted = Vec::with_capacity(ring.len());

    for &(lat, lon) in ring {
        if !lat.is_finite()
            || !lon.is_finite()
            || !(-90.0..=90.0).contains(&lat)
            || !(-180.0..=180.0).contains(&lon)
        {
            return false;
        }

        let dx = wrap_longitude_delta(lon - point.longitude);

        if shifted
            .last()
            .is_none_or(|&(prev_lat, prev_dx): &(f64, f64)| {
                (prev_lat - lat).abs() > 1e-12 || (prev_dx - dx).abs() > 1e-12
            })
        {
            distinct += 1;
        }

        shifted.push((lat, dx));
    }

    if let (Some(&first), Some(&last)) = (shifted.first(), shifted.last())
        && (first.0 - last.0).abs() <= 1e-12
        && (first.1 - last.1).abs() <= 1e-12
    {
        distinct = distinct.saturating_sub(1);
    }

    if distinct < 3 {
        return false;
    }

    let py = point.latitude;
    let mut inside = false;
    let count = shifted.len();

    for idx in 0..count {
        let (y1, x1) = shifted[idx];
        let (y2, x2) = shifted[(idx + 1) % count];

        if point_on_segment(0.0, py, x1, y1, x2, y2) {
            return true;
        }

        let crosses = (y1 > py) != (y2 > py);

        if crosses {
            let x_intersect = x1 + (py - y1) * (x2 - x1) / (y2 - y1);

            if x_intersect > 0.0 {
                inside = !inside;
            }
        }
    }

    inside
}

pub fn point_in_circle(point: Coords, center: Coords, radius_km: f64) -> bool {
    if !radius_km.is_finite() || radius_km < 0.0 || radius_km > 20_050.0 {
        return false;
    }

    let d_lat = (point.latitude - center.latitude).to_radians();
    let d_lon = wrap_longitude_delta(point.longitude - center.longitude).to_radians();
    let lat1 = center.latitude.to_radians();
    let lat2 = point.latitude.to_radians();

    let a = (d_lat / 2.0).sin().powi(2) + lat1.cos() * lat2.cos() * (d_lon / 2.0).sin().powi(2);
    let c = 2.0 * a.clamp(0.0, 1.0).sqrt().asin();

    EARTH_RADIUS_KM * c <= radius_km + 1e-6
}

fn wrap_longitude_delta(delta: f64) -> f64 {
    let wrapped = (delta + 180.0).rem_euclid(360.0) - 180.0;

    if wrapped == -180.0 { 180.0 } else { wrapped }
}

fn point_on_segment(px: f64, py: f64, x1: f64, y1: f64, x2: f64, y2: f64) -> bool {
    let cross = (px - x1) * (y2 - y1) - (py - y1) * (x2 - x1);

    if cross.abs() > 1e-9 {
        return false;
    }

    let min_x = x1.min(x2) - 1e-9;
    let max_x = x1.max(x2) + 1e-9;
    let min_y = y1.min(y2) - 1e-9;
    let max_y = y1.max(y2) + 1e-9;

    px >= min_x && px <= max_x && py >= min_y && py <= max_y
}

pub fn parse_nws_geojson(
    bytes: &[u8],
    target: &WarningTarget,
    now: Timestamp,
) -> Result<Vec<Warning>, Error> {
    let root = parse_bounded_json(bytes)?;
    let features = root
        .get("features")
        .and_then(Value::as_array)
        .ok_or(Error::NotUnderstood {
            what: Malformed::MissingField { field: "features" },
        })?;

    if features.len() > MAX_FEATURES {
        return Err(Error::NotUnderstood {
            what: Malformed::TooManyItems,
        });
    }

    let mut records = Vec::new();

    for feature in features {
        let Some(props) = feature.get("properties").and_then(Value::as_object) else {
            continue;
        };

        let status = props.get("status").and_then(Value::as_str).unwrap_or("");

        if !status.eq_ignore_ascii_case("actual") {
            continue;
        }

        let scope = props
            .get("scope")
            .and_then(Value::as_str)
            .unwrap_or("Public");

        if !scope.eq_ignore_ascii_case("public") {
            continue;
        }

        let Some(message_type) = props
            .get("messageType")
            .and_then(Value::as_str)
            .and_then(WarningMessageType::from_cap)
        else {
            continue;
        };

        if let Some(geometry) = feature.get("geometry").filter(|value| !value.is_null())
            && !geojson_geometry_contains(geometry, target.coords)
        {
            continue;
        }

        let Some(id) = props
            .get("id")
            .and_then(Value::as_str)
            .or_else(|| props.get("@id").and_then(Value::as_str))
            .map(|text| sanitize_single_line(text, MAX_ID_LEN))
            .filter(|text| !text.is_empty())
        else {
            continue;
        };

        let Some(sent) = props
            .get("sent")
            .and_then(Value::as_str)
            .and_then(parse_rfc3339)
        else {
            continue;
        };

        let onset = props
            .get("onset")
            .and_then(Value::as_str)
            .and_then(parse_rfc3339)
            .or_else(|| {
                props
                    .get("effective")
                    .and_then(Value::as_str)
                    .and_then(parse_rfc3339)
            });

        let Some(expires) = props
            .get("ends")
            .and_then(Value::as_str)
            .and_then(parse_rfc3339)
            .or_else(|| {
                props
                    .get("expires")
                    .and_then(Value::as_str)
                    .and_then(parse_rfc3339)
            })
        else {
            continue;
        };

        let event = props
            .get("event")
            .and_then(Value::as_str)
            .map(|text| sanitize_single_line(text, MAX_EVENT_LEN))
            .unwrap_or_default();

        if event.is_empty() && message_type != WarningMessageType::Cancel {
            continue;
        }

        let area = props
            .get("areaDesc")
            .and_then(Value::as_str)
            .map(|text| sanitize_single_line(text, MAX_AREA_LEN))
            .unwrap_or_default();

        let severity = props
            .get("severity")
            .and_then(Value::as_str)
            .map_or(WarningSeverity::Unknown, WarningSeverity::from_cap);
        let certainty = props
            .get("certainty")
            .and_then(Value::as_str)
            .map_or(WarningCertainty::Unknown, WarningCertainty::from_cap);
        let urgency = props
            .get("urgency")
            .and_then(Value::as_str)
            .map_or(WarningUrgency::Unknown, WarningUrgency::from_cap);

        let headline = props
            .get("headline")
            .and_then(Value::as_str)
            .map(|text| sanitize_single_line(text, MAX_HEADLINE_LEN))
            .filter(|text| !text.is_empty());

        let description = props
            .get("description")
            .and_then(Value::as_str)
            .map(|text| sanitize_plain_text(text, MAX_DESCRIPTION_LEN))
            .unwrap_or_default();

        let instruction = props
            .get("instruction")
            .and_then(Value::as_str)
            .map(|text| sanitize_plain_text(text, MAX_INSTRUCTION_LEN))
            .filter(|text| !text.is_empty());

        let sender = props
            .get("senderName")
            .and_then(Value::as_str)
            .map(|text| sanitize_single_line(text, MAX_SENDER_LEN))
            .filter(|text| !text.is_empty())
            .unwrap_or_else(|| WarningSource::Nws.name().to_owned());

        let link = props
            .get("web")
            .and_then(Value::as_str)
            .and_then(sanitize_https_url)
            .or_else(|| {
                props
                    .get("@id")
                    .and_then(Value::as_str)
                    .and_then(sanitize_https_url)
            });

        let language = props
            .get("language")
            .and_then(Value::as_str)
            .map(|text| sanitize_single_line(text, 32))
            .filter(|text| !text.is_empty());

        let references = props
            .get("references")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .take(MAX_REFERENCES)
                    .filter_map(|item| {
                        item.get("identifier")
                            .and_then(Value::as_str)
                            .or_else(|| item.get("@id").and_then(Value::as_str))
                            .map(|text| sanitize_single_line(text, MAX_ID_LEN))
                            .filter(|text| !text.is_empty())
                    })
                    .collect()
            })
            .unwrap_or_default();

        records.push(ParsedWarning {
            warning: Warning {
                id,
                source: WarningSource::Nws,
                event,
                severity,
                certainty,
                urgency,
                area,
                sent,
                onset,
                expires,
                headline,
                description,
                instruction,
                sender,
                link,
                language,
            },
            message_type,
            references,
        });
    }

    Ok(reconcile_warnings(records, now, &target.language))
}

pub fn parse_eccc_geojson(
    bytes: &[u8],
    target: &WarningTarget,
    now: Timestamp,
) -> Result<Vec<Warning>, Error> {
    let root = parse_bounded_json(bytes)?;
    let features = root
        .get("features")
        .and_then(Value::as_array)
        .ok_or(Error::NotUnderstood {
            what: Malformed::MissingField { field: "features" },
        })?;

    if features.len() > MAX_FEATURES {
        return Err(Error::NotUnderstood {
            what: Malformed::TooManyItems,
        });
    }

    let prefer_french = primary_language_subtag(&target.language) == "fr";
    let mut records = Vec::new();

    for feature in features {
        let Some(props) = feature.get("properties").and_then(Value::as_object) else {
            continue;
        };

        let status = props
            .get("status_en")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();

        if matches!(status.as_str(), "ended" | "cancelled" | "test" | "draft") {
            continue;
        }

        let Some(geometry) = feature.get("geometry").filter(|value| !value.is_null()) else {
            continue;
        };

        if !geojson_geometry_contains(geometry, target.coords) {
            continue;
        }

        let Some(id) = feature
            .get("id")
            .and_then(Value::as_str)
            .map(|text| sanitize_single_line(text, MAX_ID_LEN))
            .filter(|text| !text.is_empty())
        else {
            continue;
        };

        let Some(sent) = props
            .get("publication_datetime")
            .and_then(Value::as_str)
            .and_then(parse_rfc3339)
        else {
            continue;
        };

        let onset = props
            .get("validity_datetime")
            .and_then(Value::as_str)
            .and_then(parse_rfc3339);

        let Some(expires) = props
            .get("event_end_datetime")
            .and_then(Value::as_str)
            .and_then(parse_rfc3339)
            .or_else(|| {
                props
                    .get("expiration_datetime")
                    .and_then(Value::as_str)
                    .and_then(parse_rfc3339)
            })
        else {
            continue;
        };

        let pick = |en_key: &str, fr_key: &str| -> Option<&str> {
            if prefer_french {
                props
                    .get(fr_key)
                    .and_then(Value::as_str)
                    .filter(|text| !text.trim().is_empty())
                    .or_else(|| props.get(en_key).and_then(Value::as_str))
            } else {
                props
                    .get(en_key)
                    .and_then(Value::as_str)
                    .filter(|text| !text.trim().is_empty())
                    .or_else(|| props.get(fr_key).and_then(Value::as_str))
            }
        };

        let Some(event) = pick("alert_name_en", "alert_name_fr")
            .or_else(|| pick("alert_short_name_en", "alert_short_name_fr"))
            .map(|text| sanitize_single_line(text, MAX_EVENT_LEN))
            .filter(|text| !text.is_empty())
        else {
            continue;
        };

        let description = pick("alert_text_en", "alert_text_fr")
            .map(|text| sanitize_plain_text(text, MAX_DESCRIPTION_LEN))
            .unwrap_or_default();

        let area = pick("feature_name_en", "feature_name_fr")
            .map(|text| sanitize_single_line(text, MAX_AREA_LEN))
            .unwrap_or_default();

        let severity = eccc_severity(
            props.get("risk_colour_en").and_then(Value::as_str),
            props.get("alert_type").and_then(Value::as_str),
        );
        let urgency = match props
            .get("alert_type")
            .and_then(Value::as_str)
            .map(|text| text.trim().to_ascii_lowercase())
            .as_deref()
        {
            Some("warning") => WarningUrgency::Immediate,
            Some("watch") => WarningUrgency::Future,
            Some("advisory" | "statement") => WarningUrgency::Expected,
            _ => WarningUrgency::Unknown,
        };
        let certainty = props.get("confidence_en").and_then(Value::as_str).map_or(
            WarningCertainty::Unknown,
            |text| match text.trim().to_ascii_lowercase().as_str() {
                "very high" | "high" => WarningCertainty::Likely,
                "moderate" => WarningCertainty::Possible,
                "low" => WarningCertainty::Unlikely,
                _ => WarningCertainty::Unknown,
            },
        );

        let language =
            if prefer_french && props.get("alert_text_fr").and_then(Value::as_str).is_some() {
                Some("fr-CA".to_owned())
            } else {
                Some("en-CA".to_owned())
            };

        records.push(ParsedWarning {
            warning: Warning {
                id,
                source: WarningSource::Eccc,
                event,
                severity,
                certainty,
                urgency,
                area,
                sent,
                onset,
                expires,
                headline: None,
                description,
                instruction: None,
                sender: WarningSource::Eccc.name().to_owned(),
                link: Some(WarningSource::Eccc.homepage().to_owned()),
                language,
            },
            message_type: WarningMessageType::Alert,
            references: Vec::new(),
        });
    }

    Ok(reconcile_warnings(records, now, &target.language))
}

pub fn parse_meteoalarm_atom(bytes: &[u8], now: Timestamp) -> Result<Vec<AtomWarningRef>, Error> {
    let text = std::str::from_utf8(bytes).map_err(|_| Error::NotUnderstood {
        what: Malformed::Xml,
    })?;
    let doc = parse_bounded_xml(text)?;
    let root = doc.root_element();

    if root.tag_name().name() != "feed" {
        return Err(Error::NotUnderstood {
            what: Malformed::Xml,
        });
    }

    let mut out = Vec::new();
    let mut seen_entries = 0usize;

    for entry in root
        .children()
        .filter(|node| node.is_element() && node.tag_name().name() == "entry")
    {
        seen_entries += 1;

        if seen_entries > MAX_ATOM_ENTRIES {
            return Err(Error::NotUnderstood {
                what: Malformed::TooManyItems,
            });
        }

        if let Some(status) = child_text(entry, "status", Some(CAP_NS))
            && !status.trim().eq_ignore_ascii_case("actual")
        {
            continue;
        }

        if let Some(scope) = child_text(entry, "scope", Some(CAP_NS))
            && !scope.trim().eq_ignore_ascii_case("public")
        {
            continue;
        }

        let expires = child_text(entry, "expires", Some(CAP_NS)).and_then(parse_rfc3339);

        if let Some(exp) = expires
            && exp <= now
        {
            continue;
        }

        let cap_url = entry
            .children()
            .filter(|node| node.is_element() && node.tag_name().name() == "link")
            .find(|link| {
                link.attribute("type")
                    .is_some_and(|kind| kind.eq_ignore_ascii_case("application/cap+xml"))
            })
            .and_then(|link| link.attribute("href"))
            .map(|href| href.trim().to_owned())
            .filter(|href| !href.is_empty() && href.len() <= MAX_URL_LEN);

        let Some(cap_url) = cap_url else {
            continue;
        };

        let identifier = child_text(entry, "identifier", Some(CAP_NS))
            .or_else(|| child_text(entry, "id", Some(ATOM_NS)))
            .map(|text| sanitize_single_line(text, MAX_ID_LEN))
            .unwrap_or_default();

        let mut geocodes = Vec::new();

        for geo in entry
            .children()
            .filter(|node| node.is_element() && node.tag_name().name() == "geocode")
        {
            let name = child_text(geo, "valueName", None)
                .map(|text| sanitize_single_line(text, 64))
                .unwrap_or_default();
            let value = child_text(geo, "value", None)
                .map(|text| sanitize_single_line(text, 64))
                .unwrap_or_default();

            if !name.is_empty() && !value.is_empty() {
                geocodes.push((name, value));
            }
        }

        out.push(AtomWarningRef {
            identifier,
            cap_url,
            expires,
            geocodes,
        });
    }

    Ok(out)
}

pub fn parse_cap_xml(
    bytes: &[u8],
    source: WarningSource,
    target: &WarningTarget,
    now: Timestamp,
) -> Result<Vec<Warning>, Error> {
    let records = parse_cap_xml_records(bytes, source, target)?;

    Ok(reconcile_warnings(records, now, &target.language))
}

pub(crate) fn parse_cap_xml_records(
    bytes: &[u8],
    source: WarningSource,
    target: &WarningTarget,
) -> Result<Vec<ParsedWarning>, Error> {
    let text = std::str::from_utf8(bytes).map_err(|_| Error::NotUnderstood {
        what: Malformed::Xml,
    })?;
    let doc = parse_bounded_xml(text)?;
    let root = doc.root_element();

    if root.tag_name().name() != "alert" {
        return Err(Error::NotUnderstood {
            what: Malformed::Xml,
        });
    }

    let status = child_text(root, "status", None).unwrap_or("");

    if !status.trim().eq_ignore_ascii_case("actual") {
        return Ok(Vec::new());
    }

    let scope = child_text(root, "scope", None).unwrap_or("Public");

    if !scope.trim().eq_ignore_ascii_case("public") {
        return Ok(Vec::new());
    }

    let Some(message_type) =
        child_text(root, "msgType", None).and_then(WarningMessageType::from_cap)
    else {
        return Ok(Vec::new());
    };

    let Some(id) = child_text(root, "identifier", None)
        .map(|text| sanitize_single_line(text, MAX_ID_LEN))
        .filter(|text| !text.is_empty())
    else {
        return Err(Error::NotUnderstood {
            what: Malformed::MissingField {
                field: "identifier",
            },
        });
    };

    let Some(sent) = child_text(root, "sent", None).and_then(parse_rfc3339) else {
        return Err(Error::NotUnderstood {
            what: Malformed::DateTime,
        });
    };

    let references = child_text(root, "references", None)
        .map(parse_cap_references)
        .unwrap_or_default();

    if message_type == WarningMessageType::Cancel {
        return Ok(vec![ParsedWarning {
            warning: Warning {
                id,
                source,
                event: String::new(),
                severity: WarningSeverity::Unknown,
                certainty: WarningCertainty::Unknown,
                urgency: WarningUrgency::Unknown,
                area: String::new(),
                sent,
                onset: None,
                expires: sent,
                headline: None,
                description: String::new(),
                instruction: None,
                sender: String::new(),
                link: None,
                language: None,
            },
            message_type,
            references,
        }]);
    }

    let infos: Vec<Node<'_, '_>> = root
        .children()
        .filter(|node| node.is_element() && node.tag_name().name() == "info")
        .collect();

    if infos.len() > MAX_INFO_BLOCKS {
        return Err(Error::NotUnderstood {
            what: Malformed::TooManyItems,
        });
    }

    let mut parsed_infos = Vec::new();

    for info in infos {
        if let Some(parsed) = parse_cap_info(info, &id, source, sent, target)? {
            parsed_infos.push(parsed);
        }
    }

    if parsed_infos.is_empty() {
        return Ok(Vec::new());
    }

    let chosen = pick_preferred_language(parsed_infos, &target.language);

    Ok(vec![ParsedWarning {
        warning: chosen,
        message_type,
        references,
    }])
}

fn parse_cap_info(
    info: Node<'_, '_>,
    id: &str,
    source: WarningSource,
    sent: Timestamp,
    target: &WarningTarget,
) -> Result<Option<Warning>, Error> {
    let areas: Vec<Node<'_, '_>> = info
        .children()
        .filter(|node| node.is_element() && node.tag_name().name() == "area")
        .collect();

    if areas.is_empty() {
        return Ok(None);
    }

    let mut matched_areas = Vec::new();

    for area in areas {
        if cap_area_matches(area, target)? {
            let desc = child_text(area, "areaDesc", None)
                .map(|text| sanitize_single_line(text, MAX_AREA_LEN))
                .filter(|text| !text.is_empty());

            if let Some(desc) = desc
                && !matched_areas.contains(&desc)
            {
                matched_areas.push(desc);
            } else if matched_areas.is_empty() {
                matched_areas.push(String::new());
            }
        }
    }

    if matched_areas.is_empty() {
        return Ok(None);
    }

    let Some(event) = child_text(info, "event", None)
        .map(|text| sanitize_single_line(text, MAX_EVENT_LEN))
        .filter(|text| !text.is_empty())
    else {
        return Ok(None);
    };

    let onset = child_text(info, "onset", None)
        .and_then(parse_rfc3339)
        .or_else(|| child_text(info, "effective", None).and_then(parse_rfc3339));

    let Some(expires) = child_text(info, "expires", None).and_then(parse_rfc3339) else {
        return Ok(None);
    };

    let severity = child_text(info, "severity", None)
        .map_or(WarningSeverity::Unknown, WarningSeverity::from_cap);
    let certainty = child_text(info, "certainty", None)
        .map_or(WarningCertainty::Unknown, WarningCertainty::from_cap);
    let urgency =
        child_text(info, "urgency", None).map_or(WarningUrgency::Unknown, WarningUrgency::from_cap);

    let headline = child_text(info, "headline", None)
        .map(|text| sanitize_single_line(text, MAX_HEADLINE_LEN))
        .filter(|text| !text.is_empty());

    let description = child_text(info, "description", None)
        .map(|text| sanitize_plain_text(text, MAX_DESCRIPTION_LEN))
        .unwrap_or_default();

    let instruction = child_text(info, "instruction", None)
        .map(|text| sanitize_plain_text(text, MAX_INSTRUCTION_LEN))
        .filter(|text| !text.is_empty());

    let sender = child_text(info, "senderName", None)
        .map(|text| sanitize_single_line(text, MAX_SENDER_LEN))
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| source.name().to_owned());

    let link = child_text(info, "web", None).and_then(sanitize_https_url);

    let language = child_text(info, "language", None)
        .map(|text| sanitize_single_line(text, 32))
        .filter(|text| !text.is_empty());

    let area = sanitize_single_line(
        &matched_areas
            .into_iter()
            .filter(|name| !name.is_empty())
            .collect::<Vec<_>>()
            .join(", "),
        MAX_AREA_LEN,
    );

    Ok(Some(Warning {
        id: id.to_owned(),
        source,
        event,
        severity,
        certainty,
        urgency,
        area,
        sent,
        onset,
        expires,
        headline,
        description,
        instruction,
        sender,
        link,
        language,
    }))
}

fn cap_area_matches(area: Node<'_, '_>, target: &WarningTarget) -> Result<bool, Error> {
    let mut polygon_count = 0usize;

    for child in area.children().filter(|node| node.is_element()) {
        match child.tag_name().name() {
            "polygon" => {
                polygon_count += 1;

                if polygon_count > MAX_POLYGONS {
                    return Err(Error::NotUnderstood {
                        what: Malformed::TooManyItems,
                    });
                }

                if let Some(text) = child.text()
                    && let Some(ring) = parse_cap_polygon(text)
                    && point_in_polygon(target.coords, &ring)
                {
                    return Ok(true);
                }
            }

            "circle" => {
                if let Some(text) = child.text()
                    && let Some((center, radius_km)) = parse_cap_circle(text)
                    && point_in_circle(target.coords, center, radius_km)
                {
                    return Ok(true);
                }
            }

            "geocode" => {
                if !target.region_codes.is_empty()
                    && let Some(value) = child_text(child, "value", None)
                {
                    let trimmed = value.trim();

                    if target
                        .region_codes
                        .iter()
                        .any(|code| code.eq_ignore_ascii_case(trimmed))
                    {
                        return Ok(true);
                    }
                }
            }

            _ => {}
        }
    }

    Ok(false)
}

fn parse_cap_polygon(text: &str) -> Option<Vec<(f64, f64)>> {
    let mut ring = Vec::new();

    for pair in text.split_whitespace() {
        if ring.len() >= MAX_POLYGON_POINTS {
            return None;
        }

        let (lat_str, lon_str) = pair.split_once(',')?;
        let lat: f64 = lat_str.parse().ok()?;
        let lon: f64 = lon_str.parse().ok()?;

        if !lat.is_finite()
            || !lon.is_finite()
            || !(-90.0..=90.0).contains(&lat)
            || !(-180.0..=180.0).contains(&lon)
        {
            return None;
        }

        ring.push((lat, lon));
    }

    (ring.len() >= 3).then_some(ring)
}

fn parse_cap_circle(text: &str) -> Option<(Coords, f64)> {
    let mut parts = text.split_whitespace();

    let (lat_str, lon_str) = parts.next()?.split_once(',')?;
    let radius_str = parts.next()?;

    let lat: f64 = lat_str.parse().ok()?;
    let lon: f64 = lon_str.parse().ok()?;
    let radius_km: f64 = radius_str.parse().ok()?;

    let center = Coords::new(lat, lon).ok()?;

    (radius_km.is_finite() && radius_km >= 0.0).then_some((center, radius_km))
}

fn parse_cap_references(text: &str) -> Vec<String> {
    let mut refs = Vec::new();

    for token in text.split_whitespace().take(MAX_REFERENCES) {
        let mut parts = token.split(',');

        let _sender = parts.next();

        if let Some(id) = parts.next() {
            let cleaned = sanitize_single_line(id, MAX_ID_LEN);

            if !cleaned.is_empty() {
                refs.push(cleaned);
            }
        }
    }

    refs
}

fn geojson_geometry_contains(geometry: &Value, point: Coords) -> bool {
    let Some(kind) = geometry.get("type").and_then(Value::as_str) else {
        return false;
    };
    let Some(coords) = geometry.get("coordinates").and_then(Value::as_array) else {
        return false;
    };

    match kind {
        "Polygon" => geojson_polygon_contains(coords, point),

        "MultiPolygon" => {
            if coords.len() > MAX_POLYGONS {
                return false;
            }

            coords
                .iter()
                .filter_map(Value::as_array)
                .any(|polygon| geojson_polygon_contains(polygon, point))
        }

        _ => false,
    }
}

fn geojson_polygon_contains(rings: &[Value], point: Coords) -> bool {
    let Some(exterior) = rings.first().and_then(parse_geojson_ring) else {
        return false;
    };

    if !point_in_polygon(point, &exterior) {
        return false;
    }

    for hole in rings.iter().skip(1).take(MAX_POLYGONS) {
        if let Some(ring) = parse_geojson_ring(hole)
            && point_in_polygon(point, &ring)
        {
            return false;
        }
    }

    true
}

fn parse_geojson_ring(value: &Value) -> Option<Vec<(f64, f64)>> {
    let coords = value.as_array()?;

    if coords.len() < 3 || coords.len() > MAX_POLYGON_POINTS {
        return None;
    }

    let mut ring = Vec::with_capacity(coords.len());

    for pair in coords {
        let pair = pair.as_array()?;

        if pair.len() < 2 {
            return None;
        }

        let lon = pair[0].as_f64()?;
        let lat = pair[1].as_f64()?;

        if !lat.is_finite()
            || !lon.is_finite()
            || !(-90.0..=90.0).contains(&lat)
            || !(-180.0..=180.0).contains(&lon)
        {
            return None;
        }

        ring.push((lat, lon));
    }

    Some(ring)
}

pub(crate) fn reconcile_warnings(
    records: Vec<ParsedWarning>,
    now: Timestamp,
    preferred_language: &str,
) -> Vec<Warning> {
    let mut cancelled = HashSet::new();
    let mut superseded = HashSet::new();

    for record in &records {
        match record.message_type {
            WarningMessageType::Cancel => {
                cancelled.insert(record.warning.id.clone());

                for reference in &record.references {
                    cancelled.insert(reference.clone());
                }
            }

            WarningMessageType::Update => {
                for reference in &record.references {
                    superseded.insert(reference.clone());
                }
            }

            WarningMessageType::Alert => {}
        }
    }

    let mut by_id: HashMap<String, Warning> = HashMap::new();

    for record in records {
        if record.message_type == WarningMessageType::Cancel {
            continue;
        }

        let warning = record.warning;

        if cancelled.contains(&warning.id)
            || superseded.contains(&warning.id)
            || !warning.is_active_at(now)
        {
            continue;
        }

        match by_id.get(&warning.id) {
            Some(existing) if !prefers_candidate(&warning, existing, preferred_language) => {}

            _ => {
                by_id.insert(warning.id.clone(), warning);
            }
        }
    }

    let mut by_signature: HashMap<(String, WarningSeverity, i64, i64), Warning> = HashMap::new();

    for warning in by_id.into_values() {
        let key = (
            warning.event.to_ascii_lowercase(),
            warning.severity,
            warning.onset.unwrap_or(warning.sent).as_second(),
            warning.expires.as_second(),
        );

        match by_signature.get(&key) {
            Some(existing) if !prefers_candidate(&warning, existing, preferred_language) => {}

            _ => {
                by_signature.insert(key, warning);
            }
        }
    }

    let mut out: Vec<Warning> = by_signature.into_values().collect();

    out.sort_by(compare_warnings);
    out.truncate(MAX_WARNINGS);
    out
}

fn compare_warnings(left: &Warning, right: &Warning) -> Ordering {
    right
        .severity
        .cmp(&left.severity)
        .then_with(|| {
            left.onset
                .unwrap_or(left.sent)
                .cmp(&right.onset.unwrap_or(right.sent))
        })
        .then_with(|| left.expires.cmp(&right.expires))
        .then_with(|| left.event.cmp(&right.event))
        .then_with(|| left.id.cmp(&right.id))
}

fn pick_preferred_language(mut candidates: Vec<Warning>, preferred: &str) -> Warning {
    let mut best = candidates.remove(0);

    for candidate in candidates {
        if prefers_candidate(&candidate, &best, preferred) {
            best = candidate;
        }
    }

    best
}

fn prefers_candidate(candidate: &Warning, current: &Warning, preferred: &str) -> bool {
    let cand_rank = language_rank(candidate.language.as_deref(), preferred);
    let curr_rank = language_rank(current.language.as_deref(), preferred);

    cand_rank > curr_rank || (cand_rank == curr_rank && candidate.sent > current.sent)
}

fn language_rank(lang: Option<&str>, preferred: &str) -> u8 {
    let Some(lang) = lang else {
        return 0;
    };
    let pref = primary_language_subtag(preferred);
    let actual = primary_language_subtag(lang);

    if !pref.is_empty() && actual == pref {
        3
    } else if actual == "en" {
        2
    } else {
        1
    }
}

fn primary_language_subtag(tag: &str) -> String {
    tag.trim()
        .split(['-', '_', '.', '@'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase()
}

fn parse_bounded_xml(text: &str) -> Result<Document<'_>, Error> {
    let doc = Document::parse_with_options(
        text,
        ParsingOptions {
            allow_dtd: false,
            nodes_limit: MAX_XML_NODES,
            ..ParsingOptions::default()
        },
    )
    .map_err(|_| Error::NotUnderstood {
        what: Malformed::Xml,
    })?;

    check_xml_depth(doc.root(), 0)?;
    Ok(doc)
}

fn check_xml_depth(node: Node<'_, '_>, depth: usize) -> Result<(), Error> {
    if depth > MAX_XML_DEPTH {
        return Err(Error::NotUnderstood {
            what: Malformed::TooDeep,
        });
    }

    for child in node.children() {
        if child.is_element() {
            check_xml_depth(child, depth + 1)?;
        }
    }

    Ok(())
}

fn parse_bounded_json(bytes: &[u8]) -> Result<Value, Error> {
    let value: Value = serde_json::from_slice(bytes).map_err(|_| Error::NotUnderstood {
        what: Malformed::Json,
    })?;

    check_json_depth(&value, 0)?;
    Ok(value)
}

fn check_json_depth(value: &Value, depth: usize) -> Result<(), Error> {
    if depth > MAX_JSON_DEPTH {
        return Err(Error::NotUnderstood {
            what: Malformed::TooDeep,
        });
    }

    match value {
        Value::Array(items) => {
            for item in items {
                check_json_depth(item, depth + 1)?;
            }
        }

        Value::Object(map) => {
            for item in map.values() {
                check_json_depth(item, depth + 1)?;
            }
        }

        _ => {}
    }

    Ok(())
}

fn child_text<'a>(
    node: Node<'a, 'a>,
    local_name: &str,
    namespace: Option<&str>,
) -> Option<&'a str> {
    node.children()
        .find(|child| {
            child.is_element()
                && child.tag_name().name() == local_name
                && namespace.is_none_or(|ns| child.tag_name().namespace() == Some(ns))
        })
        .and_then(|child| child.text())
}

fn parse_rfc3339(text: &str) -> Option<Timestamp> {
    let trimmed = text.trim();

    if trimmed.is_empty() || trimmed.len() > 64 {
        return None;
    }

    trimmed.parse::<Timestamp>().ok()
}

fn eccc_severity(colour: Option<&str>, alert_type: Option<&str>) -> WarningSeverity {
    match colour
        .map(|text| text.trim().to_ascii_lowercase())
        .as_deref()
    {
        Some("red") => WarningSeverity::Extreme,
        Some("orange") => WarningSeverity::Severe,
        Some("yellow") => WarningSeverity::Moderate,
        Some("grey" | "gray") => WarningSeverity::Minor,

        _ => match alert_type
            .map(|text| text.trim().to_ascii_lowercase())
            .as_deref()
        {
            Some("warning") => WarningSeverity::Severe,
            Some("watch") => WarningSeverity::Moderate,
            Some("advisory" | "statement") => WarningSeverity::Minor,
            _ => WarningSeverity::Unknown,
        },
    }
}

fn strip_html_tags(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_tag = false;

    for ch in input.chars() {
        match ch {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }

    out.replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
}

fn sanitize_single_line(input: &str, max_chars: usize) -> String {
    let stripped = strip_html_tags(input);
    let mut out = String::new();
    let mut last_was_space = true;
    let mut count = 0usize;

    for ch in stripped.chars() {
        if count >= max_chars {
            break;
        }

        if ch.is_control() || ch.is_whitespace() {
            if !last_was_space {
                out.push(' ');
                last_was_space = true;
                count += 1;
            }
        } else {
            out.push(ch);
            last_was_space = false;
            count += 1;
        }
    }

    out.trim_end().to_owned()
}

fn sanitize_plain_text(input: &str, max_chars: usize) -> String {
    let stripped = strip_html_tags(input)
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let mut out = String::new();
    let mut count = 0usize;
    let mut consecutive_newlines = 0u8;

    for ch in stripped.chars() {
        if count >= max_chars {
            break;
        }

        if ch == '\n' {
            if consecutive_newlines < 2 && !out.is_empty() {
                out.push('\n');
                consecutive_newlines += 1;
                count += 1;
            }
        } else if !ch.is_control() {
            out.push(ch);
            consecutive_newlines = 0;
            count += 1;
        }
    }

    out.trim().to_owned()
}

pub(crate) fn validate_warnings(warnings: &[Warning]) -> Result<(), Malformed> {
    if warnings.len() > MAX_WARNINGS {
        return Err(Malformed::TooManyItems);
    }

    for warning in warnings {
        if warning.id.is_empty()
            || warning.id.len() > MAX_ID_LEN
            || warning.event.is_empty()
            || warning.event.len() > MAX_EVENT_LEN
            || warning.area.len() > MAX_AREA_LEN
            || warning.sender.len() > MAX_SENDER_LEN
            || warning.description.chars().count() > MAX_DESCRIPTION_LEN
            || warning
                .headline
                .as_ref()
                .is_some_and(|text| text.chars().count() > MAX_HEADLINE_LEN)
            || warning
                .instruction
                .as_ref()
                .is_some_and(|text| text.chars().count() > MAX_INSTRUCTION_LEN)
            || warning
                .link
                .as_ref()
                .is_some_and(|url| sanitize_https_url(url).is_none())
        {
            return Err(Malformed::TooManyItems);
        }
    }

    Ok(())
}
