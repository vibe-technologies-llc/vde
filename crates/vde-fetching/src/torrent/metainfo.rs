use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

use sha1::{Digest, Sha1};

use super::bencode::{Value, Writer};
use crate::{Address, TorrentFile, names::safe_name};

pub(crate) const BLOCK: u32 = 16 * 1024;
pub(crate) const MOST_WEB_SEEDS: usize = 32;
const LARGEST_PIECE: u64 = 512 * 1024 * 1024;
const MOST_FILES: usize = 1_000_000;

pub(crate) type InfoHash = [u8; 20];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Metainfo {
    pub(crate) info_hash: InfoHash,
    pub(crate) info: Vec<u8>,
    pub(crate) name: String,
    pub(crate) piece_length: u32,
    pub(crate) pieces: Vec<u8>,
    pub(crate) files: Vec<TorrentFile>,
    pub(crate) size: u64,
    pub(crate) in_a_folder: bool,
    pub(crate) private: bool,
    pub(crate) trackers: Vec<Vec<String>>,
    pub(crate) web_seeds: Vec<String>,
}

impl Metainfo {
    pub(crate) fn read(torrent: &[u8]) -> Option<Self> {
        let whole = Value::read(torrent)?;
        let info = whole.get("info")?;
        let raw = torrent.get(info.place()?)?;
        let mut metainfo = Self::from_info(raw)?;

        metainfo.trackers = trackers_of(&whole);
        metainfo.web_seeds = web_seeds_of(&whole);

        Some(metainfo)
    }

    pub(crate) fn from_info(raw: &[u8]) -> Option<Self> {
        let info = Value::read(raw)?;
        let piece_length = info
            .get("piece length")?
            .amount()
            .filter(|length| (1..=LARGEST_PIECE).contains(length))?;
        let pieces = info.get("pieces")?.bytes()?.to_vec();
        let offered = info
            .get("name.utf-8")
            .or_else(|| info.get("name"))
            .and_then(Value::bytes)
            .map(String::from_utf8_lossy);
        let name = offered
            .and_then(|name| safe_name(&name))
            .unwrap_or_else(|| "torrent".to_owned());

        let (files, in_a_folder) = match info.get("files") {
            Some(files) => (files_of(files)?, true),
            None => (
                vec![TorrentFile {
                    path: PathBuf::from(&name),
                    size: info.get("length")?.amount()?,
                    is_padding: false,
                }],
                false,
            ),
        };
        let size = files
            .iter()
            .try_fold(0_u64, |sum, file| sum.checked_add(file.size))?;
        let fits = size > 0
            && pieces.len() % 20 == 0
            && size.div_ceil(piece_length) == (pieces.len() / 20) as u64
            && u32::try_from(pieces.len() / 20).is_ok();

        fits.then(|| Self {
            info_hash: Sha1::digest(raw).into(),
            info: raw.to_vec(),
            name,
            piece_length: piece_length as u32,
            pieces,
            files,
            size,
            in_a_folder,
            private: info.get("private").and_then(Value::number) == Some(1),
            trackers: Vec::new(),
            web_seeds: Vec::new(),
        })
    }

    pub(crate) fn written(&self) -> Vec<u8> {
        let mut writer = Writer::default();

        writer.table().text("announce-list").list();

        for tier in &self.trackers {
            writer.list();

            for tracker in tier {
                writer.text(tracker);
            }

            writer.end();
        }

        writer.end().text("info");
        writer.0.extend_from_slice(&self.info);
        writer.text("url-list").list();

        for seed in &self.web_seeds {
            writer.text(seed);
        }

        writer.end().end();
        writer.0
    }

    pub(crate) fn piece_count(&self) -> u32 {
        (self.pieces.len() / 20) as u32
    }

    pub(crate) fn piece_size(&self, piece: u32) -> u32 {
        let start = u64::from(piece) * u64::from(self.piece_length);

        (self.size - start).min(u64::from(self.piece_length)) as u32
    }

    pub(crate) fn piece_hash(&self, piece: u32) -> &[u8] {
        let start = piece as usize * 20;

        &self.pieces[start..start + 20]
    }
}

pub(crate) fn safe_path(steps: impl Iterator<Item = String>) -> Option<PathBuf> {
    let mut path = PathBuf::new();

    for step in steps {
        if step.trim().is_empty() || step == "." {
            continue;
        }

        path.push(safe_name(&step.replace(['/', '\\'], "_"))?);
    }

    (path != Path::new("")).then_some(path)
}

fn files_of(list: &Value<'_>) -> Option<Vec<TorrentFile>> {
    let list = list.list()?;

    if list.is_empty() || list.len() > MOST_FILES {
        return None;
    }

    let mut seen = HashSet::new();
    let mut files = Vec::with_capacity(list.len());

    for (place, file) in list.iter().enumerate() {
        let steps = file
            .get("path.utf-8")
            .or_else(|| file.get("path"))?
            .list()?;
        let is_padding = file
            .get("attr")
            .and_then(Value::bytes)
            .is_some_and(|attributes| attributes.contains(&b'p'));
        let mut path = safe_path(
            steps
                .iter()
                .filter_map(Value::bytes)
                .map(|step| String::from_utf8_lossy(step).into_owned()),
        )
        .unwrap_or_else(|| PathBuf::from(format!("file {place}")));

        while !is_padding && !seen.insert(path.to_string_lossy().to_lowercase()) {
            path = PathBuf::from(format!(
                "{place} {}",
                path.display().to_string().replace('/', " ")
            ));
        }

        files.push(TorrentFile {
            path,
            size: file.get("length")?.amount()?,
            is_padding,
        });
    }

    Some(files)
}

fn trackers_of(whole: &Value<'_>) -> Vec<Vec<String>> {
    let known = |text: &&str| {
        text.starts_with("http://") || text.starts_with("https://") || text.starts_with("udp://")
    };
    let tiers: Vec<Vec<String>> = whole
        .get("announce-list")
        .and_then(Value::list)
        .unwrap_or_default()
        .iter()
        .filter_map(Value::list)
        .map(|tier| {
            tier.iter()
                .filter_map(Value::text)
                .filter(known)
                .map(str::to_owned)
                .collect::<Vec<String>>()
        })
        .filter(|tier| !tier.is_empty())
        .collect();

    if tiers.is_empty() {
        whole
            .get("announce")
            .and_then(Value::text)
            .filter(known)
            .map(|tracker| vec![vec![tracker.to_owned()]])
            .unwrap_or_default()
    } else {
        tiers
    }
}

fn web_seeds_of(whole: &Value<'_>) -> Vec<String> {
    let raw: Vec<&str> = match whole.get("url-list") {
        Some(Value::List(list)) => list.iter().filter_map(Value::text).collect(),
        Some(Value::Bytes(_)) => whole
            .get("url-list")
            .and_then(Value::text)
            .into_iter()
            .collect(),
        _ => Vec::new(),
    };
    let mut seeds = Vec::new();

    for text in raw {
        if seeds.len() >= MOST_WEB_SEEDS {
            break;
        }

        if Address::read(text).is_ok() && !seeds.iter().any(|known| known == text) {
            seeds.push(text.to_owned());
        }
    }

    seeds
}

#[cfg(test)]
pub(crate) fn example(files: &[(&[&str], &[u8])], piece_length: u32) -> (Vec<u8>, Vec<u8>) {
    let content: Vec<u8> = files
        .iter()
        .flat_map(|(_, bytes)| bytes.iter().copied())
        .collect();
    let hashes: Vec<u8> = content
        .chunks(piece_length as usize)
        .flat_map(|piece| <[u8; 20]>::from(Sha1::digest(piece)))
        .collect();
    let mut writer = Writer::default();

    writer.table().text("info").table().text("files").list();

    for (path, bytes) in files {
        writer
            .table()
            .text("length")
            .number(bytes.len() as i64)
            .text("path")
            .list();

        for step in *path {
            writer.text(step);
        }

        writer.end().end();
    }

    writer
        .end()
        .text("name")
        .text("shared")
        .text("piece length")
        .number(i64::from(piece_length))
        .text("pieces")
        .bytes(&hashes)
        .end()
        .end();

    (writer.0, content)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_torrent_tells_its_files_and_is_written_again_the_same() {
        let (bytes, _) = example(&[(&["a", "b.txt"], b"hello"), (&["c"], b"world!")], 4);
        let metainfo = Metainfo::read(&bytes).expect("a torrent");

        assert_eq!(metainfo.name, "shared");
        assert_eq!(metainfo.size, 11);
        assert_eq!(metainfo.piece_count(), 3);
        assert_eq!(metainfo.piece_size(2), 3);
        assert_eq!(metainfo.files[0].path, Path::new("a/b.txt"));
        assert_eq!(Metainfo::read(&metainfo.written()), Some(metainfo));
    }

    #[test]
    fn paths_of_a_torrent_stay_in_its_folder_and_apart() {
        let (bytes, _) = example(
            &[
                (&["..", "..", "etc", "passwd"], b"a"),
                (&["/root/x"], b"b"),
                (&["same"], b"c"),
                (&["SAME"], b"d"),
            ],
            4,
        );
        let metainfo = Metainfo::read(&bytes).expect("a torrent");

        for file in &metainfo.files {
            assert!(file.path.is_relative());
            assert!(
                file.path
                    .components()
                    .all(|step| matches!(step, std::path::Component::Normal(_)))
            );
        }

        assert_ne!(metainfo.files[2].path, metainfo.files[3].path);
    }

    #[test]
    fn a_torrent_whose_pieces_do_not_add_up_is_refused() {
        let (bytes, _) = example(&[(&["a"], b"hello")], 4);
        let text = String::from_utf8_lossy(&bytes).replace("lengthi5e", "lengthi9e");

        assert_eq!(Metainfo::read(text.as_bytes()), None);
    }

    #[test]
    fn web_seeds_in_a_torrent_are_limited_to_http_and_https() {
        let (bytes, _) = example(&[(&["a"], b"hello")], 4);
        let mut metainfo = Metainfo::read(&bytes).expect("a torrent");

        metainfo.web_seeds.push("ftp://bad.example/a".to_owned());
        metainfo.web_seeds.push("file:///etc/passwd".to_owned());

        for number in 0..40 {
            metainfo
                .web_seeds
                .push(format!("http://s{number}.example/pub/"));
        }

        let reread = Metainfo::read(&metainfo.written()).expect("a torrent");

        assert_eq!(reread.web_seeds.len(), MOST_WEB_SEEDS);
        assert_eq!(reread.web_seeds[0], "http://s0.example/pub/");
        assert!(
            reread
                .web_seeds
                .iter()
                .all(|seed| seed.starts_with("http://"))
        );
    }
}
