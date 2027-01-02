use std::sync::OnceLock;

use crate::{Coords, point_in_polygon};

const EMMA_BYTES: &[u8] = include_bytes!("../data/emma_regions.bin");
const MAGIC: [u8; 8] = *b"VDEEMMA\0";
const VERSION: u32 = 1;
const SCALE: f64 = 100.0;
pub const EMMA_SIMPLIFY_TOLERANCE_DEG: f64 = 0.01;
pub const EMMA_BORDER_MARGIN_DEG: f64 = 0.06;

struct EmmaRegion {
    country: [u8; 2],
    code: String,
    aliases: Vec<String>,
    min_lat: f64,
    max_lat: f64,
    min_lon: f64,
    max_lon: f64,
    rings: Vec<Vec<(f64, f64)>>,
}

static TABLE: OnceLock<Vec<EmmaRegion>> = OnceLock::new();

pub fn emma_has_country(country_code: &str) -> bool {
    let Some(country) = normalize_country(country_code) else {
        return false;
    };
    let table = TABLE.get_or_init(|| decode_table(EMMA_BYTES));

    table.iter().any(|region| region.country == country)
}

pub fn emma_regions_for(country_code: &str, coords: Coords) -> Vec<String> {
    let Some(country) = normalize_country(country_code) else {
        return Vec::new();
    };
    let table = TABLE.get_or_init(|| decode_table(EMMA_BYTES));
    let mut matched = Vec::new();

    for region in table {
        if region.country != country {
            continue;
        }

        if coords.latitude < region.min_lat - EMMA_BORDER_MARGIN_DEG
            || coords.latitude > region.max_lat + EMMA_BORDER_MARGIN_DEG
            || coords.longitude < region.min_lon - EMMA_BORDER_MARGIN_DEG
            || coords.longitude > region.max_lon + EMMA_BORDER_MARGIN_DEG
        {
            continue;
        }

        let hits = region.rings.iter().any(|ring| {
            point_in_polygon(coords, ring) || near_ring_edge(coords, ring, EMMA_BORDER_MARGIN_DEG)
        });

        if hits {
            push_unique(&mut matched, &region.code);

            for alias in &region.aliases {
                push_unique(&mut matched, alias);
            }
        }
    }

    matched
}

fn push_unique(out: &mut Vec<String>, value: &str) {
    if !out
        .iter()
        .any(|existing| existing.eq_ignore_ascii_case(value))
    {
        out.push(value.to_owned());
    }
}

fn normalize_country(raw: &str) -> Option<[u8; 2]> {
    let upper = raw.trim().to_ascii_uppercase();
    let mapped = match upper.as_str() {
        "UK" => "GB",
        "EL" => "GR",
        other => other,
    };
    let bytes = mapped.as_bytes();

    (bytes.len() == 2).then(|| [bytes[0], bytes[1]])
}

fn near_ring_edge(point: Coords, ring: &[(f64, f64)], margin_deg: f64) -> bool {
    if ring.len() < 2 {
        return false;
    }

    let margin_sq = margin_deg * margin_deg;
    let count = ring.len();

    for idx in 0..count {
        let (y1, x1) = ring[idx];
        let (y2, x2) = ring[(idx + 1) % count];

        if point_to_segment_sq(point.longitude, point.latitude, x1, y1, x2, y2) <= margin_sq {
            return true;
        }
    }

    false
}

fn point_to_segment_sq(px: f64, py: f64, x1: f64, y1: f64, x2: f64, y2: f64) -> f64 {
    let dx = x2 - x1;
    let dy = y2 - y1;

    let len_sq = dx * dx + dy * dy;

    if len_sq == 0.0 {
        let ex = px - x1;
        let ey = py - y1;

        return ex * ex + ey * ey;
    }

    let t = (((px - x1) * dx + (py - y1) * dy) / len_sq).clamp(0.0, 1.0);
    let proj_x = x1 + t * dx;
    let proj_y = y1 + t * dy;
    let ex = px - proj_x;
    let ey = py - proj_y;

    ex * ex + ey * ey
}

fn decode_table(bytes: &[u8]) -> Vec<EmmaRegion> {
    let mut cursor = Cursor::new(bytes);

    let Some(magic) = cursor.read_array::<8>() else {
        return Vec::new();
    };
    let Some(version) = cursor.read_u32() else {
        return Vec::new();
    };

    if magic != MAGIC || version != VERSION {
        return Vec::new();
    }

    let Some(region_count) = cursor.read_u32() else {
        return Vec::new();
    };

    let mut regions = Vec::with_capacity(region_count as usize);

    for _ in 0..region_count {
        let Some(country) = cursor.read_array::<2>() else {
            break;
        };
        let Some(code) = cursor.read_str_u8() else {
            break;
        };
        let Some(alias_count) = cursor.read_u16() else {
            break;
        };

        let mut aliases = Vec::with_capacity(usize::from(alias_count));

        for _ in 0..alias_count {
            let Some(alias) = cursor.read_str_u8() else {
                return regions;
            };

            aliases.push(alias);
        }

        let (Some(min_lat), Some(max_lat), Some(min_lon), Some(max_lon)) = (
            cursor.read_i16(),
            cursor.read_i16(),
            cursor.read_i16(),
            cursor.read_i16(),
        ) else {
            break;
        };
        let Some(ring_count) = cursor.read_u16() else {
            break;
        };

        let mut rings = Vec::with_capacity(usize::from(ring_count));

        for _ in 0..ring_count {
            let Some(point_count) = cursor.read_u16() else {
                return regions;
            };
            let mut ring = Vec::with_capacity(usize::from(point_count));

            for _ in 0..point_count {
                let (Some(lat), Some(lon)) = (cursor.read_i16(), cursor.read_i16()) else {
                    return regions;
                };

                ring.push((f64::from(lat) / SCALE, f64::from(lon) / SCALE));
            }

            rings.push(ring);
        }

        regions.push(EmmaRegion {
            country,
            code,
            aliases,
            min_lat: f64::from(min_lat) / SCALE,
            max_lat: f64::from(max_lat) / SCALE,
            min_lon: f64::from(min_lon) / SCALE,
            max_lon: f64::from(max_lon) / SCALE,
            rings,
        });
    }

    regions
}

struct Cursor<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> Cursor<'a> {
    const fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, offset: 0 }
    }

    fn read_slice(&mut self, len: usize) -> Option<&'a [u8]> {
        let end = self.offset.checked_add(len)?;
        let slice = self.bytes.get(self.offset..end)?;

        self.offset = end;
        Some(slice)
    }

    fn read_array<const N: usize>(&mut self) -> Option<[u8; N]> {
        let slice = self.read_slice(N)?;

        slice.try_into().ok()
    }

    fn read_u8(&mut self) -> Option<u8> {
        self.read_array::<1>().map(|arr| arr[0])
    }

    fn read_u16(&mut self) -> Option<u16> {
        self.read_array::<2>().map(u16::from_le_bytes)
    }

    fn read_i16(&mut self) -> Option<i16> {
        self.read_array::<2>().map(i16::from_le_bytes)
    }

    fn read_u32(&mut self) -> Option<u32> {
        self.read_array::<4>().map(u32::from_le_bytes)
    }

    fn read_str_u8(&mut self) -> Option<String> {
        let len = usize::from(self.read_u8()?);
        let slice = self.read_slice(len)?;

        std::str::from_utf8(slice).ok().map(str::to_owned)
    }
}
