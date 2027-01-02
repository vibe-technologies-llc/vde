use std::{
    cmp::Ordering,
    collections::{HashMap, HashSet},
};

use jiff::Timestamp;
use quick_xml::{Reader, events::Event};
use roxmltree::{Document, Node, ParsingOptions};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use vde_fetching::Address;

use crate::{
    Coords, Error, Malformed, emma_regions_for,
    weather::{serde_opt_timestamp, serde_timestamp},
    words,
};

pub const MAX_WARNINGS: usize = 64;
pub const MAX_WARNINGS_RESPONSE_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_WARNINGS_TOTAL_BYTES: usize = 256 * 1024;
pub const MAX_CAP_FETCHES: usize = 32;
pub const MAX_XML_DEPTH: usize = 32;
pub const MAX_XML_NODES: u32 = 50_000;
pub const MAX_JSON_DEPTH: usize = 32;
pub const MAX_POLYGONS: usize = 64;
pub const MAX_POLYGON_POINTS: usize = 4_096;
pub const MAX_REFERENCES: usize = 64;
pub const MAX_INFO_BLOCKS: usize = 16;
pub const MAX_ATOM_ENTRIES: usize = 32_768;
pub const MAX_FEATURES: usize = 256;
pub const MAX_EVENT_LEN: usize = 160;
pub const MAX_AREA_LEN: usize = 256;
pub const MAX_HEADLINE_LEN: usize = 512;
pub const MAX_DESCRIPTION_LEN: usize = 8_192;
pub const MAX_INSTRUCTION_LEN: usize = 4_096;
pub const MAX_SENDER_LEN: usize = 160;
pub const MAX_ID_LEN: usize = 256;
pub const MAX_URL_LEN: usize = 512;
pub const POLYGON_BORDER_MARGIN_DEG: f64 = 0.06;

const EARTH_RADIUS_KM: f64 = 6_371.008_8;

const METEOALARM_COUNTRIES: &[(&str, &str)] = &[
    ("AD", "andorra"),
    ("AT", "austria"),
    ("BA", "bosnia-herzegovina"),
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
    ("MK", "republic-of-north-macedonia"),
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
pub struct WarningFetch {
    pub warnings: Vec<Warning>,
    pub complete: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AtomWarningRef {
    pub identifier: String,
    pub cap_url: String,
    pub severity: WarningSeverity,
    pub expires: Option<Timestamp>,
    pub geocodes: Vec<(String, String)>,
    pub polygons: Vec<Vec<(f64, f64)>>,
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

pub fn meteoalarm_countries() -> &'static [(&'static str, &'static str)] {
    METEOALARM_COUNTRIES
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

pub fn point_in_or_near_polygon(point: Coords, ring: &[(f64, f64)], margin_deg: f64) -> bool {
    if point_in_polygon(point, ring) {
        return true;
    }

    if ring.len() < 3
        || ring.len() > MAX_POLYGON_POINTS
        || !margin_deg.is_finite()
        || margin_deg <= 0.0
    {
        return false;
    }

    let mut shifted = Vec::with_capacity(ring.len());

    for &(lat, lon) in ring {
        if !lat.is_finite()
            || !lon.is_finite()
            || !(-90.0..=90.0).contains(&lat)
            || !(-180.0..=180.0).contains(&lon)
        {
            return false;
        }

        shifted.push((lat, wrap_longitude_delta(lon - point.longitude)));
    }

    let py = point.latitude;
    let margin_sq = margin_deg * margin_deg;
    let count = shifted.len();

    for idx in 0..count {
        let (y1, x1) = shifted[idx];
        let (y2, x2) = shifted[(idx + 1) % count];

        let dx = x2 - x1;
        let dy = y2 - y1;

        let len_sq = dx * dx + dy * dy;

        let dist_sq = if len_sq == 0.0 {
            x1 * x1 + (py - y1) * (py - y1)
        } else {
            let t = (((-x1) * dx + (py - y1) * dy) / len_sq).clamp(0.0, 1.0);
            let proj_x = x1 + t * dx;
            let proj_y = y1 + t * dy;

            proj_x * proj_x + (py - proj_y) * (py - proj_y)
        };

        if dist_sq <= margin_sq {
            return true;
        }
    }

    false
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
    let mut reader = Reader::from_str(text);

    reader.config_mut().trim_text(false);

    let mut depth = 0usize;
    let mut saw_feed = false;
    let mut in_entry = false;
    let mut seen_entries = 0usize;
    let mut current_tag = String::new();
    let mut in_geocode = false;
    let mut geo_name = String::new();
    let mut geo_value = String::new();
    let mut text_buf = String::new();

    let mut status = String::new();
    let mut scope = String::new();
    let mut expires_text = String::new();
    let mut identifier = String::new();
    let mut atom_id = String::new();
    let mut severity_text = String::new();
    let mut cap_url = String::new();
    let mut geocodes: Vec<(String, String)> = Vec::new();
    let mut polygons: Vec<Vec<(f64, f64)>> = Vec::new();
    let mut out = Vec::new();

    loop {
        match reader.read_event() {
            Ok(Event::DocType(_)) => {
                return Err(Error::NotUnderstood {
                    what: Malformed::Xml,
                });
            }

            Ok(Event::Start(tag)) => {
                depth += 1;

                if depth > MAX_XML_DEPTH {
                    return Err(Error::NotUnderstood {
                        what: Malformed::TooDeep,
                    });
                }

                let qname = tag.name();
                let local = local_xml_name(qname.as_ref());

                if depth == 1 {
                    if local != "feed" {
                        return Err(Error::NotUnderstood {
                            what: Malformed::Xml,
                        });
                    }

                    saw_feed = true;
                } else if depth == 2 && local == "entry" {
                    seen_entries += 1;

                    if seen_entries > MAX_ATOM_ENTRIES {
                        return Err(Error::NotUnderstood {
                            what: Malformed::TooManyItems,
                        });
                    }

                    in_entry = true;
                    status.clear();
                    scope.clear();
                    expires_text.clear();
                    identifier.clear();
                    atom_id.clear();
                    severity_text.clear();
                    cap_url.clear();
                    geocodes.clear();
                    polygons.clear();
                } else if in_entry {
                    if local == "link" {
                        if let Some(href) = extract_cap_link_href(&tag) {
                            cap_url = href;
                        }
                    } else if local == "geocode" {
                        in_geocode = true;
                        geo_name.clear();
                        geo_value.clear();
                    } else {
                        current_tag.clear();
                        current_tag.push_str(local);
                        text_buf.clear();
                    }
                }
            }

            Ok(Event::Empty(tag)) => {
                if depth + 1 > MAX_XML_DEPTH {
                    return Err(Error::NotUnderstood {
                        what: Malformed::TooDeep,
                    });
                }

                let qname = tag.name();
                let local = local_xml_name(qname.as_ref());

                if depth == 0 && local == "feed" {
                    saw_feed = true;
                } else if depth == 1 && local == "entry" {
                    seen_entries += 1;

                    if seen_entries > MAX_ATOM_ENTRIES {
                        return Err(Error::NotUnderstood {
                            what: Malformed::TooManyItems,
                        });
                    }
                } else if in_entry
                    && local == "link"
                    && let Some(href) = extract_cap_link_href(&tag)
                {
                    cap_url = href;
                }
            }

            Ok(Event::Text(text)) => {
                if in_entry && !current_tag.is_empty() && text_buf.len() < MAX_DESCRIPTION_LEN {
                    let decoded = text.decode().map_err(|_| Error::NotUnderstood {
                        what: Malformed::Xml,
                    })?;

                    text_buf.push_str(&decoded);
                }
            }

            Ok(Event::CData(data)) => {
                if in_entry
                    && !current_tag.is_empty()
                    && text_buf.len() < MAX_DESCRIPTION_LEN
                    && let Ok(decoded) = std::str::from_utf8(data.as_ref())
                {
                    text_buf.push_str(decoded);
                }
            }

            Ok(Event::End(tag)) => {
                let qname = tag.name();
                let local = local_xml_name(qname.as_ref());

                if in_entry {
                    if local == "entry" && depth == 2 {
                        in_entry = false;

                        let is_actual =
                            status.is_empty() || status.trim().eq_ignore_ascii_case("actual");
                        let is_public =
                            scope.is_empty() || scope.trim().eq_ignore_ascii_case("public");
                        let expires = parse_rfc3339(&expires_text);
                        let is_active = expires.is_none_or(|exp| exp > now);

                        if is_actual && is_public && is_active && !cap_url.is_empty() {
                            let id = if !identifier.is_empty() {
                                sanitize_single_line(&identifier, MAX_ID_LEN)
                            } else {
                                sanitize_single_line(&atom_id, MAX_ID_LEN)
                            };

                            out.push(AtomWarningRef {
                                identifier: id,
                                cap_url: cap_url.clone(),
                                severity: WarningSeverity::from_cap(&severity_text),
                                expires,
                                geocodes: geocodes.clone(),
                                polygons: polygons.clone(),
                            });
                        }
                    } else if local == "geocode" && in_geocode {
                        in_geocode = false;

                        let name = sanitize_single_line(&geo_name, 64);
                        let value = sanitize_single_line(&geo_value, 64);

                        if !name.is_empty() && !value.is_empty() {
                            geocodes.push((name, value));
                        }
                    } else if in_geocode {
                        match local {
                            "valueName" => {
                                geo_name.clear();
                                geo_name.push_str(&text_buf);
                            }

                            "value" => {
                                geo_value.clear();
                                geo_value.push_str(&text_buf);
                            }

                            _ => {}
                        }

                        current_tag.clear();
                        text_buf.clear();
                    } else {
                        match current_tag.as_str() {
                            "status" => status = text_buf.clone(),
                            "scope" => scope = text_buf.clone(),
                            "expires" => expires_text = text_buf.clone(),
                            "identifier" => identifier = text_buf.clone(),
                            "id" => atom_id = text_buf.clone(),
                            "severity" => severity_text = text_buf.clone(),

                            "polygon" => {
                                if polygons.len() < MAX_POLYGONS
                                    && let Some(ring) = parse_cap_polygon(&text_buf)
                                {
                                    polygons.push(ring);
                                }
                            }

                            _ => {}
                        }

                        current_tag.clear();
                        text_buf.clear();
                    }
                }

                depth = depth.saturating_sub(1);
            }

            Ok(Event::Eof) => break,

            Err(_) => {
                return Err(Error::NotUnderstood {
                    what: Malformed::Xml,
                });
            }

            _ => {}
        }
    }

    if !saw_feed || depth != 0 {
        return Err(Error::NotUnderstood {
            what: Malformed::Xml,
        });
    }

    Ok(out)
}

pub fn select_atom_cap_urls(
    entries: &[AtomWarningRef],
    target: &WarningTarget,
    max_fetches: usize,
) -> Vec<String> {
    select_atom_cap_urls_with_status(entries, target, max_fetches).0
}

pub(crate) fn select_atom_cap_urls_with_status(
    entries: &[AtomWarningRef],
    target: &WarningTarget,
    max_fetches: usize,
) -> (Vec<String>, bool) {
    let region_codes: Vec<String> = if !target.region_codes.is_empty() {
        target.region_codes.clone()
    } else if let Some(code) = target.country_code.as_deref() {
        emma_regions_for(code, target.coords.rounded())
    } else {
        Vec::new()
    };

    let mut matching: Vec<(WarningSeverity, &str)> = Vec::new();

    for entry in entries {
        let matches = if !entry.polygons.is_empty() {
            entry.polygons.iter().any(|ring| {
                point_in_or_near_polygon(target.coords, ring, POLYGON_BORDER_MARGIN_DEG)
            })
        } else if !entry.geocodes.is_empty() {
            !region_codes.is_empty()
                && entry.geocodes.iter().any(|(_, value)| {
                    region_codes
                        .iter()
                        .any(|code| code.eq_ignore_ascii_case(value.trim()))
                })
        } else {
            true
        };

        if matches {
            matching.push((entry.severity, entry.cap_url.as_str()));
        }
    }

    matching.sort_by_key(|left| std::cmp::Reverse(left.0));

    let mut seen = HashSet::new();
    let mut urls = Vec::new();
    let mut truncated = false;

    for (_, url) in matching {
        if !seen.insert(url) {
            continue;
        }

        if urls.len() >= max_fetches {
            truncated = true;
            break;
        }

        urls.push(url.to_owned());
    }

    (urls, truncated)
}

fn local_xml_name(raw: &[u8]) -> &str {
    let text = std::str::from_utf8(raw).unwrap_or("");

    text.rsplit_once(':').map_or(text, |(_, local)| local)
}

fn extract_cap_link_href(tag: &quick_xml::events::BytesStart<'_>) -> Option<String> {
    let mut is_cap = false;
    let mut href = None;

    for attr in tag.attributes().flatten() {
        let key = local_xml_name(attr.key.as_ref());
        let Ok(raw_value) = std::str::from_utf8(attr.value.as_ref()) else {
            continue;
        };
        let value = raw_value.replace("&amp;", "&");

        if key == "type" && value.eq_ignore_ascii_case("application/cap+xml") {
            is_cap = true;
        } else if key == "href" {
            let trimmed = value.trim();

            if !trimmed.is_empty() && trimmed.len() <= MAX_URL_LEN {
                href = Some(trimmed.to_owned());
            }
        }
    }

    is_cap.then_some(href).flatten()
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
                    && point_in_or_near_polygon(target.coords, &ring, POLYGON_BORDER_MARGIN_DEG)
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

    if !point_in_or_near_polygon(point, &exterior, POLYGON_BORDER_MARGIN_DEG) {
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

    let mut bounded = Vec::with_capacity(out.len());
    let mut total_bytes = 0usize;

    for warning in out {
        let size = warning_byte_size(&warning);

        if total_bytes.saturating_add(size) > MAX_WARNINGS_TOTAL_BYTES {
            break;
        }

        total_bytes += size;
        bounded.push(warning);
    }

    bounded
}

pub fn merge_warnings(newer: Vec<Warning>, earlier: &[Warning], now: Timestamp) -> Vec<Warning> {
    let mut by_id: HashMap<String, Warning> = HashMap::new();

    for warning in earlier {
        if warning.is_active_at(now) {
            by_id.insert(warning.id.clone(), warning.clone());
        }
    }

    for warning in newer {
        if warning.is_active_at(now) {
            by_id.insert(warning.id.clone(), warning);
        }
    }

    let mut out: Vec<Warning> = by_id.into_values().collect();

    out.sort_by(compare_warnings);
    out.truncate(MAX_WARNINGS);

    let mut bounded = Vec::with_capacity(out.len());
    let mut total_bytes = 0usize;

    for warning in out {
        let size = warning_byte_size(&warning);

        if total_bytes.saturating_add(size) > MAX_WARNINGS_TOTAL_BYTES {
            break;
        }

        total_bytes += size;
        bounded.push(warning);
    }

    bounded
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

fn warning_byte_size(warning: &Warning) -> usize {
    warning.id.len()
        + warning.event.len()
        + warning.area.len()
        + warning.description.len()
        + warning.sender.len()
        + warning.headline.as_ref().map_or(0, String::len)
        + warning.instruction.as_ref().map_or(0, String::len)
        + warning.link.as_ref().map_or(0, String::len)
        + warning.language.as_ref().map_or(0, String::len)
        + 64
}

pub(crate) fn validate_warnings(warnings: &[Warning]) -> Result<(), Malformed> {
    if warnings.len() > MAX_WARNINGS {
        return Err(Malformed::TooManyItems);
    }

    let mut total_bytes = 0usize;

    for warning in warnings {
        total_bytes = total_bytes.saturating_add(warning_byte_size(warning));

        if total_bytes > MAX_WARNINGS_TOTAL_BYTES {
            return Err(Malformed::TooManyItems);
        }

        if warning.id.is_empty()
            || warning.id.chars().count() > MAX_ID_LEN
            || warning.event.is_empty()
            || warning.event.chars().count() > MAX_EVENT_LEN
            || warning.area.chars().count() > MAX_AREA_LEN
            || warning.sender.chars().count() > MAX_SENDER_LEN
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
