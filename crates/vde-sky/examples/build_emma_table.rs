use std::{
    collections::HashMap,
    env,
    fs::{self, File},
    io::{BufWriter, Write},
    path::Path,
};

use serde_json::Value;

const MAGIC: [u8; 8] = *b"VDEEMMA\0";
const VERSION: u32 = 1;
const SIMPLIFY_TOLERANCE_DEG: f64 = 0.01;
const SCALE: f64 = 100.0;

fn main() {
    let args: Vec<String> = env::args().collect();

    if args.len() != 4 {
        eprintln!("usage: build_emma_table <geocodes.json> <aliases.csv> <out.bin>");
        std::process::exit(2);
    }

    let geocodes_bytes = fs::read(&args[1]).expect("read geocodes json");
    let aliases_text = fs::read_to_string(&args[2]).expect("read aliases csv");
    let out_path = Path::new(&args[3]);

    let aliases = parse_aliases(&aliases_text);
    let root: Value = serde_json::from_slice(&geocodes_bytes).expect("parse geocodes json");
    let features = root
        .get("features")
        .and_then(Value::as_array)
        .expect("features array");

    let mut regions = Vec::new();

    for feature in features {
        let Some(props) = feature.get("properties").and_then(Value::as_object) else {
            continue;
        };
        let Some(code) = props.get("code").and_then(Value::as_str) else {
            continue;
        };
        let Some(country_raw) = props.get("country").and_then(Value::as_str) else {
            continue;
        };
        let Some(country) = normalize_country(country_raw) else {
            continue;
        };
        let Some(geometry) = feature.get("geometry") else {
            continue;
        };

        let rings = extract_simplified_rings(geometry);

        if rings.is_empty() {
            continue;
        }

        let mut min_lat = i16::MAX;
        let mut max_lat = i16::MIN;
        let mut min_lon = i16::MAX;
        let mut max_lon = i16::MIN;

        for ring in &rings {
            for &(lat, lon) in ring {
                min_lat = min_lat.min(lat);
                max_lat = max_lat.max(lat);
                min_lon = min_lon.min(lon);
                max_lon = max_lon.max(lon);
            }
        }

        let region_aliases = aliases.get(code).cloned().unwrap_or_default();

        regions.push((
            country,
            code.to_owned(),
            region_aliases,
            (min_lat, max_lat, min_lon, max_lon),
            rings,
        ));
    }

    regions.sort_by(|left, right| left.0.cmp(&right.0).then_with(|| left.1.cmp(&right.1)));

    if let Some(parent) = out_path.parent() {
        fs::create_dir_all(parent).expect("create output directory");
    }

    let mut out = BufWriter::new(File::create(out_path).expect("create output file"));

    out.write_all(&MAGIC).unwrap();
    out.write_all(&VERSION.to_le_bytes()).unwrap();
    out.write_all(&(regions.len() as u32).to_le_bytes())
        .unwrap();

    let mut total_rings = 0usize;
    let mut total_points = 0usize;

    for (country, code, region_aliases, (min_lat, max_lat, min_lon, max_lon), rings) in &regions {
        out.write_all(country).unwrap();

        let code_bytes = code.as_bytes();

        assert!(code_bytes.len() <= usize::from(u8::MAX));

        out.write_all(&[code_bytes.len() as u8]).unwrap();
        out.write_all(code_bytes).unwrap();

        out.write_all(&(region_aliases.len() as u16).to_le_bytes())
            .unwrap();

        for alias in region_aliases {
            let alias_bytes = alias.as_bytes();

            assert!(alias_bytes.len() <= usize::from(u8::MAX));

            out.write_all(&[alias_bytes.len() as u8]).unwrap();
            out.write_all(alias_bytes).unwrap();
        }

        out.write_all(&min_lat.to_le_bytes()).unwrap();
        out.write_all(&max_lat.to_le_bytes()).unwrap();
        out.write_all(&min_lon.to_le_bytes()).unwrap();
        out.write_all(&max_lon.to_le_bytes()).unwrap();
        out.write_all(&(rings.len() as u16).to_le_bytes()).unwrap();

        for ring in rings {
            total_rings += 1;
            total_points += ring.len();
            out.write_all(&(ring.len() as u16).to_le_bytes()).unwrap();

            for &(lat, lon) in ring {
                out.write_all(&lat.to_le_bytes()).unwrap();
                out.write_all(&lon.to_le_bytes()).unwrap();
            }
        }
    }

    out.flush().unwrap();

    let bytes = fs::metadata(out_path).unwrap().len();

    eprintln!(
        "wrote {} regions, {} rings, {} points, {} bytes to {}",
        regions.len(),
        total_rings,
        total_points,
        bytes,
        out_path.display()
    );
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

fn parse_aliases(csv: &str) -> HashMap<String, Vec<String>> {
    let mut map: HashMap<String, Vec<String>> = HashMap::new();

    for (idx, line) in csv.lines().enumerate() {
        if idx == 0 {
            continue;
        }

        let mut parts = line.split(',');

        let Some(code) = parts.next().map(str::trim).filter(|s| !s.is_empty()) else {
            continue;
        };
        let Some(alias) = parts.next().map(str::trim).filter(|s| !s.is_empty()) else {
            continue;
        };

        let entry = map.entry(code.to_owned()).or_default();

        if !entry.iter().any(|existing| existing == alias) {
            entry.push(alias.to_owned());
        }
    }

    map
}

fn extract_simplified_rings(geometry: &Value) -> Vec<Vec<(i16, i16)>> {
    let Some(kind) = geometry.get("type").and_then(Value::as_str) else {
        return Vec::new();
    };
    let Some(coords) = geometry.get("coordinates").and_then(Value::as_array) else {
        return Vec::new();
    };

    let mut raw_rings = Vec::new();

    match kind {
        "Polygon" => {
            if let Some(exterior) = coords.first().and_then(Value::as_array) {
                raw_rings.push(exterior);
            }
        }

        "MultiPolygon" => {
            for polygon in coords.iter().filter_map(Value::as_array) {
                if let Some(exterior) = polygon.first().and_then(Value::as_array) {
                    raw_rings.push(exterior);
                }
            }
        }

        _ => {}
    }

    let mut out = Vec::new();

    for ring in raw_rings {
        let pts: Vec<(f64, f64)> = ring
            .iter()
            .filter_map(|pair| {
                let arr = pair.as_array()?;
                let lon = arr.first()?.as_f64()?;
                let lat = arr.get(1)?.as_f64()?;

                (lat.is_finite() && lon.is_finite()).then_some((lat, lon))
            })
            .collect();

        if pts.len() < 3 {
            continue;
        }

        let simplified = douglas_peucker(&pts, SIMPLIFY_TOLERANCE_DEG);
        let quantized = quantize_ring(&simplified);

        if quantized.len() >= 3 {
            out.push(quantized);
        }
    }

    out
}

fn douglas_peucker(pts: &[(f64, f64)], eps: f64) -> Vec<(f64, f64)> {
    if pts.len() <= 3 {
        return pts.to_vec();
    }

    let mut keep = vec![false; pts.len()];

    keep[0] = true;
    keep[pts.len() - 1] = true;

    let mut stack = vec![(0usize, pts.len() - 1)];

    while let Some((start, end)) = stack.pop() {
        if end - start <= 1 {
            continue;
        }

        let (y1, x1) = pts[start];
        let (y2, x2) = pts[end];

        let dx = x2 - x1;
        let dy = y2 - y1;

        let denom = dx.hypot(dy);
        let mut best_dist = -1.0_f64;
        let mut best_idx = start;

        for (idx, &(y, x)) in pts.iter().enumerate().take(end).skip(start + 1) {
            let dist = if denom == 0.0 {
                (x - x1).hypot(y - y1)
            } else {
                (dy * x - dx * y + x2 * y1 - y2 * x1).abs() / denom
            };

            if dist > best_dist {
                best_dist = dist;
                best_idx = idx;
            }
        }

        if best_dist > eps {
            keep[best_idx] = true;
            stack.push((start, best_idx));
            stack.push((best_idx, end));
        }
    }

    pts.iter()
        .zip(keep)
        .filter_map(|(&pt, kept)| kept.then_some(pt))
        .collect()
}

fn quantize_ring(pts: &[(f64, f64)]) -> Vec<(i16, i16)> {
    let mut out: Vec<(i16, i16)> = Vec::with_capacity(pts.len());

    for &(lat, lon) in pts {
        let q_lat = (lat * SCALE).round().clamp(-9000.0, 9000.0) as i16;
        let q_lon = (lon * SCALE).round().clamp(-18000.0, 18000.0) as i16;

        if out.last() != Some(&(q_lat, q_lon)) {
            out.push((q_lat, q_lon));
        }
    }

    if out.len() > 1 && out.first() == out.last() {
        out.pop();
    }

    out
}
