use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use super::{
    book::Status,
    served::{Inside, Part, Row},
};
use crate::fetches::Stand;

const SMALLEST_PIECE: u64 = 1024 * 1024;
const MOST_PIECES: u64 = 2048;

const NEEDS_INSIDE: [&str; 7] = [
    "files",
    "bittorrent",
    "infoHash",
    "connections",
    "numSeeders",
    "bitfield",
    "uploadLength",
];

pub fn gid_of(key: u64) -> String {
    format!("{key:016x}")
}

pub fn needs_inside(keys: &[String]) -> bool {
    keys.is_empty() || keys.iter().any(|key| NEEDS_INSIDE.contains(&key.as_str()))
}

pub fn status(row: &Row, status: Status, inside: Option<&Inside>, keys: &[String]) -> Value {
    let size = row.size.unwrap_or_default();
    let count = inside.map_or(0, |inside| inside.links.len());
    let (piece, pieces) = pieces_of(size);

    let mut all = Map::new();

    let mut says = |name: &str, value: Value| {
        all.insert(name.to_owned(), value);
    };

    says("gid", gid_of(row.key).into());
    says("status", status.name().into());
    says("totalLength", size.to_string().into());
    says("completedLength", row.done.to_string().into());
    says("downloadSpeed", row.down.to_string().into());
    says("uploadSpeed", row.up.to_string().into());
    says("connections", count.to_string().into());
    says("dir", row.folder.display().to_string().into());
    says(
        "uploadLength",
        inside.map_or(0, |inside| inside.sent).to_string().into(),
    );

    if pieces > 0 {
        says("pieceLength", piece.to_string().into());
        says("numPieces", pieces.to_string().into());

        if row.done > 0 || status == Status::Complete {
            let finished = inside.map_or(&[][..], |inside| &inside.finished);

            says(
                "bitfield",
                bitfield(size, piece, pieces, status, finished).into(),
            );
        }
    }

    if row.stand == Stand::Checking {
        says("verifiedLength", row.done.to_string().into());
    }

    match status {
        Status::Complete => says("errorCode", "0".into()),

        Status::Error => {
            says("errorCode", row.error_code.to_string().into());
            says("errorMessage", message_of(&row.stand).into());
        }

        Status::Active | Status::Waiting | Status::Paused | Status::Removed => {}
    }

    if row.is_torrent {
        says("seeder", (row.stand == Stand::Sharing).to_string().into());

        if let Some(inside) = inside {
            says("numSeeders", inside.seeders.to_string().into());

            if let Some(hash) = &inside.info_hash {
                says("infoHash", hash.clone().into());
            }
        }

        let trackers: Vec<Value> = inside
            .map(|inside| inside.trackers.iter().map(|url| json!([url])).collect())
            .unwrap_or_default();
        let mode = if inside.is_some_and(|inside| inside.files.len() > 1) {
            "multi"
        } else {
            "single"
        };

        says(
            "bittorrent",
            json!({ "announceList": trackers, "mode": mode, "info": { "name": row.name } }),
        );
    }

    says("files", files(row, inside, status));

    if !keys.is_empty() {
        all.retain(|name, _| keys.contains(name));
    }

    Value::Object(all)
}

fn message_of(stand: &Stand) -> String {
    match stand {
        Stand::Failed(why) => format!("{}: {}", why.short, why.about),
        Stand::NeedsSignIn { host } => format!("{host} needs a sign-in"),

        Stand::NeedsPlainText { host } => {
            format!("{host} has no encryption, so the sign-in was not sent")
        }

        Stand::NameTaken => "a file of this name exists".to_owned(),
        _ => String::new(),
    }
}

fn pieces_of(size: u64) -> (u64, u64) {
    let mut piece = SMALLEST_PIECE;

    while size.div_ceil(piece) > MOST_PIECES {
        piece *= 2;
    }

    (piece, size.div_ceil(piece))
}

fn bitfield(
    size: u64,
    piece: u64,
    pieces: u64,
    status: Status,
    finished: &[std::ops::Range<u64>],
) -> String {
    let mut bytes = vec![0_u8; pieces.div_ceil(8) as usize];

    for place in 0..pieces {
        let (from, until) = (place * piece, ((place + 1) * piece).min(size));

        let is_there = status == Status::Complete
            || finished
                .iter()
                .any(|range| range.start <= from && range.end >= until);

        if is_there {
            bytes[(place / 8) as usize] |= 0x80 >> (place % 8);
        }
    }

    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub fn uris(inside: Option<&Inside>) -> Value {
    let uris = inside.map_or(&[][..], |inside| &inside.uris);

    uris.iter()
        .enumerate()
        .map(|(place, uri)| {
            let status = if place == 0 { "used" } else { "waiting" };

            json!({ "uri": uri, "status": status })
        })
        .collect()
}

pub fn files(row: &Row, inside: Option<&Inside>, status: Status) -> Value {
    let root = row.folder.join(&row.name);
    let is_done = status == Status::Complete;

    let entry = |place: usize, path: PathBuf, size: u64, done: u64, is_wanted: bool, uris| {
        json!({
            "index": (place + 1).to_string(),
            "path": path.display().to_string(),
            "length": size.to_string(),
            "completedLength": done.to_string(),
            "selected": is_wanted.to_string(),
            "uris": uris,
        })
    };

    let held = inside.map_or(&[][..], |inside| &inside.files);

    if held.is_empty() {
        let size = row.size.unwrap_or_default();

        return Value::Array(vec![entry(0, root, size, row.done, true, uris(inside))]);
    }

    held.iter()
        .enumerate()
        .map(|(place, part)| {
            let done = if is_done && part.is_wanted {
                part.size
            } else {
                part.done
            };

            entry(
                place,
                path_of(&root, &row.name, held, part),
                part.size,
                done,
                part.is_wanted,
                Value::Array(Vec::new()),
            )
        })
        .collect()
}

fn path_of(root: &Path, name: &str, all: &[Part], part: &Part) -> PathBuf {
    if all.len() == 1 && part.path == Path::new(name) {
        root.to_owned()
    } else {
        root.join(&part.path)
    }
}

pub fn servers(inside: &Inside) -> Value {
    let servers: Vec<Value> = inside
        .links
        .iter()
        .filter(|link| !link.is_peer)
        .map(|link| {
            let uri = inside
                .uris
                .iter()
                .find(|uri| uri.contains(&link.host))
                .or_else(|| inside.uris.first())
                .cloned()
                .unwrap_or_default();

            json!({ "uri": uri, "currentUri": uri, "downloadSpeed": link.down.to_string() })
        })
        .collect();

    json!([{ "index": "1", "servers": servers }])
}

pub fn peers(inside: &Inside) -> Value {
    inside
        .links
        .iter()
        .filter(|link| link.is_peer)
        .filter_map(|link| Some((link, link.address?)))
        .map(|(link, address)| {
            json!({
                "peerId": "",
                "ip": address.ip().to_string(),
                "port": address.port().to_string(),
                "bitfield": "",
                "amChoking": "false",
                "peerChoking": "false",
                "downloadSpeed": link.down.to_string(),
                "uploadSpeed": link.up.to_string(),
                "seeder": "false",
            })
        })
        .collect()
}
