use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};
use sha2::Sha256;
use thiserror::Error;

use super::{
    bencode::{Value, Writer},
    file_tree::{Leaf, leaves_of},
    merkle::{Levels, Sum, blank_at, height_over},
};
use crate::{Address, TorrentFile, checksum::to_hex, names::safe_name};

pub(crate) const BLOCK: u32 = 16 * 1024;
pub(crate) const MOST_WEB_SEEDS: usize = 32;
const LARGEST_PIECE: u64 = 512 * 1024 * 1024;
const MOST_FILES: usize = 1_000_000;
const MOST_PIECES_OF_A_TREE: u64 = 4 * 1024 * 1024;
const LONGEST_STEP: usize = 255;
const SHORTENED_STEP: usize = 200;
const SUM_OF_FIRST: usize = 20;
const SUM_OF_SECOND: usize = size_of::<Sum>();

pub(crate) type InfoHash = [u8; SUM_OF_FIRST];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub(crate) enum Identity {
    First(InfoHash),
    Second(Sum),
    Both(InfoHash, Sum),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Name {
    pub(crate) hash: InfoHash,
    pub(crate) newer: Option<InfoHash>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub(crate) enum NotATorrent {
    #[error("it is not written as a torrent is")]
    Unreadable,
    #[error("it is of version {version}")]
    TooNew { version: u64 },
    #[error("its two halves describe different files")]
    HalvesDiffer,
    #[error("files of different sizes have the same root")]
    OneRootForTwoSizes,
    #[error("the sums of its pieces do not lead to the roots of its files")]
    LayersDiffer,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Metainfo {
    pub(crate) identity: Identity,
    pub(crate) info: Vec<u8>,
    pub(crate) name: String,
    pub(crate) piece_length: u32,
    pub(crate) pieces: Vec<u8>,
    pub(crate) roots: Vec<Option<Sum>>,
    pub(crate) layers: BTreeMap<Sum, Vec<u8>>,
    pub(crate) files: Vec<TorrentFile>,
    pub(crate) starts: Vec<u64>,
    pub(crate) span: u64,
    pub(crate) size: u64,
    pub(crate) in_a_folder: bool,
    pub(crate) private: bool,
    pub(crate) trackers: Vec<Vec<String>>,
    pub(crate) web_seeds: Vec<String>,
}

struct Listed {
    files: Vec<TorrentFile>,
    roots: Vec<Option<Sum>>,
    name: String,
    in_a_folder: bool,
}

#[derive(Default)]
struct Paths {
    lowered: HashSet<String>,
    files: HashSet<String>,
    folders: HashSet<String>,
}

impl Identity {
    pub(crate) const fn first(&self) -> Option<InfoHash> {
        match *self {
            Self::First(first) | Self::Both(first, _) => Some(first),
            Self::Second(_) => None,
        }
    }

    pub(crate) const fn second(&self) -> Option<Sum> {
        match *self {
            Self::Second(second) | Self::Both(_, second) => Some(second),
            Self::First(_) => None,
        }
    }

    pub(crate) fn short_second(&self) -> Option<InfoHash> {
        self.second()
            .map(|second| std::array::from_fn(|place| second[place]))
    }

    pub(crate) fn main(&self) -> InfoHash {
        self.first()
            .or_else(|| self.short_second())
            .unwrap_or_default()
    }

    pub(crate) fn names(&self) -> Vec<Name> {
        let newer = self.short_second();
        let first = self.first().map(|hash| Name { hash, newer });
        let second = newer.map(|hash| Name { hash, newer: None });

        first.into_iter().chain(second).collect()
    }

    pub(crate) fn name(&self, hash: &InfoHash) -> Option<Name> {
        self.names().into_iter().find(|name| name.hash == *hash)
    }

    pub(crate) fn digits(&self) -> String {
        self.first()
            .map(|first| to_hex(&first))
            .or_else(|| self.second().map(|second| to_hex(&second)))
            .unwrap_or_default()
    }

    pub(crate) fn is_of(&self, info: &[u8]) -> bool {
        self.first()
            .is_none_or(|first| first == *Sha1::digest(info))
            && self
                .second()
                .is_none_or(|second| second == *Sha256::digest(info))
    }

    pub(crate) fn covers(&self, asked: &Self) -> bool {
        (asked.first().is_none() || asked.first() == self.first())
            && (asked.second().is_none() || asked.second() == self.second())
    }
}

impl Metainfo {
    pub(crate) fn read(torrent: &[u8]) -> Result<Self, NotATorrent> {
        Self::read_by(torrent, |whole, raw| {
            let metainfo = Self::from_info(raw)?;
            let layers = layers_of(whole, &metainfo).ok_or(NotATorrent::LayersDiffer)?;

            Ok(Self { layers, ..metainfo })
        })
    }

    pub(crate) fn read_as_kept(torrent: &[u8]) -> Result<Self, NotATorrent> {
        Self::read(torrent).or_else(|why| {
            Self::read_by(torrent, |_, raw| {
                Value::read_info(raw)
                    .and_then(|info| Self::of_first(raw, &info))
                    .ok_or(why)
            })
        })
    }

    fn read_by(
        torrent: &[u8],
        describe: impl Fn(&Value<'_>, &[u8]) -> Result<Self, NotATorrent>,
    ) -> Result<Self, NotATorrent> {
        let whole = Value::read(torrent).ok_or(NotATorrent::Unreadable)?;
        let raw = whole
            .get("info")
            .and_then(Value::place)
            .and_then(|place| torrent.get(place))
            .ok_or(NotATorrent::Unreadable)?;

        let mut metainfo = describe(&whole, raw)?;

        metainfo.trackers = trackers_of(&whole);
        metainfo.web_seeds = web_seeds_of(&whole);

        Ok(metainfo)
    }

    pub(crate) fn from_info(raw: &[u8]) -> Result<Self, NotATorrent> {
        let info = Value::read_info(raw).ok_or(NotATorrent::Unreadable)?;

        match info.get("meta version").and_then(Value::amount) {
            Some(version) if version > 2 => Err(NotATorrent::TooNew { version }),
            Some(2) => Self::of_second(raw, &info),
            _ => Self::of_first(raw, &info).ok_or(NotATorrent::Unreadable),
        }
    }

    fn of_first(raw: &[u8], info: &Value<'_>) -> Option<Self> {
        let piece_length = info
            .get("piece length")?
            .amount()
            .filter(|length| (1..=LARGEST_PIECE).contains(length))?;
        let pieces = info.get("pieces")?.bytes()?.to_vec();
        let name = name_of(info)
            .map(String::from_utf8_lossy)
            .and_then(|name| safe_name(&name))
            .unwrap_or_else(without_a_name);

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

        let listed = Listed {
            files,
            roots: Vec::new(),
            name,
            in_a_folder,
        };
        let metainfo = Self::new(
            Identity::First(Sha1::digest(raw).into()),
            raw,
            info,
            piece_length,
            listed,
        )?;
        let fits = pieces.len().is_multiple_of(SUM_OF_FIRST)
            && metainfo.span.div_ceil(piece_length) == (pieces.len() / SUM_OF_FIRST) as u64
            && u32::try_from(pieces.len() / SUM_OF_FIRST).is_ok();

        fits.then_some(Self { pieces, ..metainfo })
    }

    fn of_second(raw: &[u8], info: &Value<'_>) -> Result<Self, NotATorrent> {
        let piece_length = info
            .get("piece length")
            .and_then(Value::amount)
            .filter(|length| {
                length.is_power_of_two()
                    && (u64::from(BLOCK)..=LARGEST_PIECE).contains(length)
                    && Value::is_written_one_way_only(raw)
            })
            .ok_or(NotATorrent::Unreadable)?;
        let leaves = info
            .get("file tree")
            .and_then(leaves_of)
            .filter(|leaves| {
                leaves
                    .iter()
                    .try_fold(0_u64, |sum, leaf| {
                        sum.checked_add(leaf.size.div_ceil(piece_length))
                    })
                    .is_some_and(|pieces| (1..=MOST_PIECES_OF_A_TREE).contains(&pieces))
            })
            .ok_or(NotATorrent::Unreadable)?;
        let mut sizes = HashMap::new();
        let second = Sha256::digest(raw).into();

        for leaf in &leaves {
            if let Some(root) = leaf.root
                && *sizes.entry(root).or_insert(leaf.size) != leaf.size
            {
                return Err(NotATorrent::OneRootForTwoSizes);
            }
        }

        if info.get("pieces").is_some() {
            let first = Self::of_first(raw, info).ok_or(NotATorrent::Unreadable)?;
            let roots = first
                .roots_if_the_same(info, &leaves)
                .ok_or(NotATorrent::HalvesDiffer)?;

            return Ok(Self {
                identity: Identity::Both(first.identity.main(), second),
                roots,
                ..first
            });
        }

        Self::new(
            Identity::Second(second),
            raw,
            info,
            piece_length,
            listed_from_a_tree(info, &leaves, piece_length),
        )
        .ok_or(NotATorrent::Unreadable)
    }

    fn new(
        identity: Identity,
        raw: &[u8],
        info: &Value<'_>,
        piece_length: u64,
        listed: Listed,
    ) -> Option<Self> {
        let mut starts = Vec::with_capacity(listed.files.len());
        let mut span = 0_u64;

        for file in &listed.files {
            starts.push(span);
            span = span.checked_add(file.size)?;
        }

        let size = listed
            .files
            .iter()
            .filter(|file| !file.is_padding)
            .map(|file| file.size)
            .sum();

        (size > 0).then(|| Self {
            identity,
            info: raw.to_vec(),
            name: listed.name,
            piece_length: piece_length as u32,
            pieces: Vec::new(),
            roots: listed.roots,
            layers: BTreeMap::new(),
            files: listed.files,
            starts,
            span,
            size,
            in_a_folder: listed.in_a_folder,
            private: info.get("private").and_then(Value::number) == Some(1),
            trackers: Vec::new(),
            web_seeds: Vec::new(),
        })
    }

    fn roots_if_the_same(&self, info: &Value<'_>, leaves: &[Leaf<'_>]) -> Option<Vec<Option<Sum>>> {
        let listed = info.get("files").and_then(Value::list);
        let length = u64::from(self.piece_length);
        let mut leaves = leaves.iter();
        let mut roots = Vec::with_capacity(self.files.len());
        let mut pieces = 0;

        for (place, file) in self.files.iter().enumerate() {
            if file.is_padding {
                roots.push(None);
                continue;
            }

            let leaf = leaves.next()?;
            let steps: Vec<&[u8]> = match listed {
                Some(listed) => steps_of(listed.get(place)?)?
                    .iter()
                    .filter_map(Value::bytes)
                    .collect(),
                None => name_of(info).into_iter().collect(),
            };
            let begins_a_piece = file.size == 0 || self.starts[place] == pieces * length;

            if steps != leaf.steps || file.size != leaf.size || !begins_a_piece {
                return None;
            }

            pieces += file.size.div_ceil(length);
            roots.push(leaf.root);
        }

        (leaves.next().is_none() && pieces == u64::from(self.piece_count())).then_some(roots)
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

        if self.has_second() {
            writer.text("piece layers").table();

            for (root, layer) in &self.layers {
                writer.bytes(root).bytes(layer);
            }

            writer.end();
        }

        writer.text("url-list").list();

        for seed in &self.web_seeds {
            writer.text(seed);
        }

        writer.end().end();
        writer.0
    }

    pub(crate) const fn has_first(&self) -> bool {
        !self.pieces.is_empty()
    }

    pub(crate) const fn has_second(&self) -> bool {
        !self.roots.is_empty()
    }

    pub(crate) fn piece_count(&self) -> u32 {
        if self.has_first() {
            (self.pieces.len() / SUM_OF_FIRST) as u32
        } else {
            self.span.div_ceil(self.piece_length.into()) as u32
        }
    }

    pub(crate) fn file_at(&self, at: u64) -> usize {
        self.starts
            .partition_point(|start| *start <= at)
            .saturating_sub(1)
    }

    pub(crate) fn piece_size(&self, piece: u32) -> u32 {
        let start = self.start_of(piece);

        if !self.has_second() {
            return self.piece_size_with_padding(piece);
        }

        let file = self.file_at(start);
        let end = self.starts[file] + self.files[file].size;

        (end - start).min(u64::from(self.piece_length)) as u32
    }

    pub(crate) fn piece_size_with_padding(&self, piece: u32) -> u32 {
        (self.span - self.start_of(piece)).min(u64::from(self.piece_length)) as u32
    }

    pub(crate) fn largest_request_end(&self, piece: u32) -> u32 {
        if self.has_first() {
            self.piece_size_with_padding(piece)
        } else {
            self.piece_size(piece)
        }
    }

    pub(crate) fn start_of(&self, piece: u32) -> u64 {
        u64::from(piece) * u64::from(self.piece_length)
    }

    pub(crate) fn piece_hash(&self, piece: u32) -> &[u8] {
        let start = piece as usize * SUM_OF_FIRST;

        &self.pieces[start..start + SUM_OF_FIRST]
    }

    pub(crate) const fn level_of_pieces(&self) -> u32 {
        (self.piece_length / BLOCK).trailing_zeros()
    }

    pub(crate) fn starts_without_padding(&self) -> Vec<u64> {
        self.files
            .iter()
            .scan(0, |at, file| {
                let start = *at;

                *at += if file.is_padding { 0 } else { file.size };

                Some(start)
            })
            .collect()
    }
}

pub(crate) fn levels_of_layer(layer: Vec<Sum>, level_of_pieces: u32) -> Levels {
    let height = height_over(layer.len() as u64);

    Levels::over(layer, blank_at(level_of_pieces), height)
}

fn layers_of(whole: &Value<'_>, metainfo: &Metainfo) -> Option<BTreeMap<Sum, Vec<u8>>> {
    let Some(given) = whole.get("piece layers").filter(|_| metainfo.has_second()) else {
        return Some(BTreeMap::new());
    };
    let sizes: HashMap<Sum, u64> = metainfo
        .files
        .iter()
        .zip(&metainfo.roots)
        .filter_map(|(file, root)| Some(((*root)?, file.size)))
        .collect();
    let length = u64::from(metainfo.piece_length);
    let mut layers = BTreeMap::new();

    for (root, layer) in given.table()? {
        let root = Sum::try_from(*root).ok()?;
        let size = *sizes.get(&root)?;

        if size <= length {
            continue;
        }

        let layer = layer
            .bytes()
            .filter(|layer| layer.len() as u64 == size.div_ceil(length) * SUM_OF_SECOND as u64)?;
        let levels = levels_of_layer(layer.as_chunks().0.to_vec(), metainfo.level_of_pieces());

        if levels.top() != root {
            return None;
        }

        layers.insert(root, layer.to_vec());
    }

    Some(layers)
}

fn listed_from_a_tree(info: &Value<'_>, leaves: &[Leaf<'_>], piece_length: u64) -> Listed {
    let mut paths = Paths::default();
    let mut files = Vec::with_capacity(leaves.len());
    let mut roots = Vec::with_capacity(leaves.len());
    let mut lacking = 0;

    for (place, leaf) in leaves.iter().enumerate() {
        if leaf.size > 0 && lacking > 0 {
            files.push(TorrentFile {
                path: PathBuf::from(".pad").join(lacking.to_string()),
                size: lacking,
                is_padding: true,
            });
            roots.push(None);
            lacking = 0;
        }

        if leaf.size > 0 {
            lacking = leaf.size.next_multiple_of(piece_length) - leaf.size;
        }

        files.push(TorrentFile {
            path: paths.apart(place, path_of(leaf.steps.iter().copied(), place)),
            size: leaf.size,
            is_padding: false,
        });
        roots.push(leaf.root);
    }

    let in_a_folder = leaves.len() > 1 || leaves.iter().any(|leaf| leaf.steps.len() > 1);
    let name = if in_a_folder {
        name_of(info)
            .map(String::from_utf8_lossy)
            .and_then(|name| safe_name(&name))
            .unwrap_or_else(without_a_name)
    } else {
        files[0].path.display().to_string()
    };

    Listed {
        files,
        roots,
        name,
        in_a_folder,
    }
}

impl Paths {
    fn apart(&mut self, place: usize, wished: PathBuf) -> PathBuf {
        let mut path = wished;
        let mut attempt = 0;

        while !self.is_free(&path) {
            let flat = path.display().to_string().replace('/', " ");

            attempt += 1;
            path = PathBuf::from(
                if place.to_string().len() + 1 + flat.len() <= LONGEST_STEP {
                    format!("{place} {flat}")
                } else {
                    let tail = flat.ceil_char_boundary(flat.len() - SHORTENED_STEP);

                    format!("{place} {attempt} {}", &flat[tail..])
                },
            );
        }

        let text = path.to_string_lossy();

        self.lowered.insert(text.to_lowercase());
        self.folders.extend(folders_of(&text).map(str::to_owned));
        self.files.insert(text.into_owned());
        path
    }

    fn is_free(&self, path: &Path) -> bool {
        let text = path.to_string_lossy();

        !self.lowered.contains(&text.to_lowercase())
            && !self.folders.contains(&*text)
            && !folders_of(&text).any(|folder| self.files.contains(folder))
    }
}

fn folders_of(path: &str) -> impl Iterator<Item = &str> {
    path.match_indices('/').map(|(at, _)| &path[..at])
}

fn without_a_name() -> String {
    "torrent".to_owned()
}

fn name_of<'a>(info: &Value<'a>) -> Option<&'a [u8]> {
    info.get("name.utf-8")
        .or_else(|| info.get("name"))
        .and_then(Value::bytes)
}

fn steps_of<'v, 'a>(file: &'v Value<'a>) -> Option<&'v [Value<'a>]> {
    file.get("path.utf-8").or_else(|| file.get("path"))?.list()
}

fn path_of<'a>(steps: impl Iterator<Item = &'a [u8]>, place: usize) -> PathBuf {
    safe_path(steps.map(|step| String::from_utf8_lossy(step).into_owned()))
        .unwrap_or_else(|| PathBuf::from(format!("file {place}")))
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

    let mut paths = Paths::default();
    let mut files = Vec::with_capacity(list.len());

    for (place, file) in list.iter().enumerate() {
        let is_padding = file
            .get("attr")
            .and_then(Value::bytes)
            .is_some_and(|attributes| attributes.contains(&b'p'));
        let path = path_of(steps_of(file)?.iter().filter_map(Value::bytes), place);

        files.push(TorrentFile {
            path: if is_padding {
                path
            } else {
                paths.apart(place, path)
            },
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

        if Address::read(text).is_ok_and(|address| address.scheme().is_http())
            && !seeds.iter().any(|known| known == text)
        {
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
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Halves {
    Second,
    Both,
}

#[cfg(test)]
pub(crate) struct Made {
    pub(crate) torrent: Vec<u8>,
    pub(crate) pieces: Vec<Vec<u8>>,
}

#[cfg(test)]
pub(crate) fn example_with_trees(
    files: &[(&str, &[u8])],
    piece_length: u32,
    halves: Halves,
) -> Made {
    use super::merkle::{NO_BLOCK, sums_of_blocks};

    let length = piece_length as usize;
    let level = (piece_length / BLOCK).trailing_zeros();
    let mut info = Writer::default();
    let mut layers = BTreeMap::new();
    let pieces: Vec<Vec<u8>> = files
        .iter()
        .flat_map(|(_, content)| content.chunks(length).map(<[u8]>::to_vec))
        .collect();

    info.table().text("file tree").table();

    for (name, content) in files {
        info.text(name).table().text("").table();
        info.text("length").number(content.len() as i64);

        if !content.is_empty() {
            let blocks = sums_of_blocks(content);
            let height = height_over(blocks.len() as u64);

            let levels = Levels::over(blocks, NO_BLOCK, height);

            info.text("pieces root").bytes(&levels.top());

            if content.len() > length {
                let layer: Vec<u8> = (0..content.len().div_ceil(length) as u64)
                    .flat_map(|place| levels.at(level, place))
                    .collect();

                layers.insert(levels.top(), layer);
            }
        }

        info.end().end();
    }

    info.end();

    if halves == Halves::Both {
        info.text("files").list();

        for (name, content) in files {
            info.table().text("length").number(content.len() as i64);
            info.text("path").list().text(name).end().end();

            let lacking = content.len().next_multiple_of(length) - content.len();

            if lacking > 0 {
                info.table().text("attr").text("p");
                info.text("length").number(lacking as i64);
                info.text("path").list().text(".pad");
                info.text(&lacking.to_string()).end().end();
            }
        }

        info.end();
    }

    info.text("meta version").number(2);
    info.text("name").text("shared");
    info.text("piece length").number(piece_length.into());

    if halves == Halves::Both {
        let sums: Vec<u8> = pieces
            .iter()
            .flat_map(|piece| {
                let mut whole = piece.clone();

                whole.resize(length, 0);
                <InfoHash>::from(Sha1::digest(&whole))
            })
            .collect();

        info.text("pieces").bytes(&sums);
    }

    info.end();

    let mut torrent = Writer::default();

    torrent.table().text("info").0.extend_from_slice(&info.0);
    torrent.text("piece layers").table();

    for (root, layer) in &layers {
        torrent.bytes(root).bytes(layer);
    }

    torrent.end().end();

    Made {
        torrent: torrent.0,
        pieces,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KIB: usize = 1024;

    fn replaced(torrent: &[u8], one: &[u8], other: &[u8]) -> Vec<u8> {
        let at = torrent
            .windows(one.len())
            .position(|window| window == one)
            .expect("something to replace");

        [&torrent[..at], other, &torrent[at + one.len()..]].concat()
    }

    fn two_files(halves: Halves) -> Vec<u8> {
        example_with_trees(
            &[
                ("a", &[1; 100 * KIB]),
                ("b", b""),
                ("c", &[2; 5]),
                ("d", &[3; 40 * KIB]),
            ],
            32 * 1024,
            halves,
        )
        .torrent
    }

    #[test]
    fn files_of_a_tree_each_begin_a_piece_and_their_last_ones_are_short() {
        let metainfo = Metainfo::read(&two_files(Halves::Second)).expect("a torrent");
        let sizes: Vec<u32> = (0..metainfo.piece_count())
            .map(|piece| metainfo.piece_size(piece) / 1024)
            .collect();
        let shown: Vec<&TorrentFile> = metainfo
            .files
            .iter()
            .filter(|file| !file.is_padding)
            .collect();

        assert_eq!(sizes, [32, 32, 32, 4, 0, 32, 8]);
        assert_eq!(metainfo.piece_size(4), 5);
        assert_eq!(shown.len(), 4);
        assert_eq!(metainfo.size, 140 * 1024 + 5);
        assert_eq!(metainfo.identity.first(), None);
        assert_eq!(metainfo.layers.len(), 2);
        assert_eq!(Metainfo::read(&metainfo.written()), Ok(metainfo));
    }

    #[test]
    fn a_torrent_of_both_versions_is_met_by_either_name() {
        let metainfo = Metainfo::read(&two_files(Halves::Both)).expect("a torrent");
        let sha1: InfoHash = Sha1::digest(&metainfo.info).into();
        let sha256: Sum = Sha256::digest(&metainfo.info).into();
        let names = metainfo.identity.names();

        assert_eq!(metainfo.identity, Identity::Both(sha1, sha256));
        assert_eq!(names[0].hash, sha1);
        assert_eq!(names[0].newer, Some(names[1].hash));
        assert_eq!(names[1].hash, sha256[..20]);
        assert_eq!(metainfo.piece_count(), 7);
        assert_eq!(metainfo.piece_size(4), 5);
        assert_eq!(metainfo.largest_request_end(4), 32 * 1024);
        assert_eq!(Metainfo::read(&metainfo.written()), Ok(metainfo));
    }

    #[test]
    fn halves_that_describe_different_files_are_refused_with_that_reason() {
        let torrent = two_files(Halves::Both);

        for (one, other) in [
            (&b"4:pathl1:aee"[..], &b"4:pathl1:xee"[..]),
            (b"6:lengthi5e4:path", b"6:lengthi4e4:path"),
            (b"d6:lengthi0e4:pathl1:bee", b""),
        ] {
            assert_eq!(
                Metainfo::read(&replaced(&torrent, one, other)),
                Err(NotATorrent::HalvesDiffer)
            );
        }
    }

    #[test]
    fn a_kept_torrent_whose_halves_differ_goes_on_by_its_first_half() {
        let torrent = replaced(&two_files(Halves::Both), b"4:pathl1:aee", b"4:pathl1:xee");
        let kept = Metainfo::read_as_kept(&torrent).expect("a torrent");

        assert!(!kept.has_second());
        assert_eq!(kept.files[0].path, Path::new("x"));
        assert_eq!(
            kept.identity,
            Identity::First(Sha1::digest(&kept.info).into())
        );
        assert_eq!(Metainfo::read_as_kept(&kept.written()), Ok(kept));
    }

    #[test]
    fn a_torrent_newer_than_what_is_known_is_refused_with_its_version() {
        for halves in [Halves::Second, Halves::Both] {
            let torrent = replaced(
                &two_files(halves),
                b"12:meta versioni2e",
                b"12:meta versioni3e",
            );

            assert_eq!(
                Metainfo::read(&torrent),
                Err(NotATorrent::TooNew { version: 3 })
            );
        }
    }

    #[test]
    fn layers_that_are_short_or_wrong_or_of_no_file_are_refused() {
        let torrent = two_files(Halves::Second);
        let metainfo = Metainfo::read(&torrent).expect("a torrent");
        let (root, layer) = metainfo.layers.first_key_value().expect("a layer");

        let with = |layers: BTreeMap<Sum, Vec<u8>>| {
            Metainfo {
                layers,
                ..metainfo.clone()
            }
            .written()
        };
        let mut wrong = layer.clone();

        wrong[40] ^= 1;

        for broken in [
            with([(*root, wrong)].into()),
            with([(*root, layer[32..].to_vec())].into()),
            with([(*root, layer[1..].to_vec())].into()),
            with([(*root, [&layer[..], &[0; 32]].concat())].into()),
            with([([9; 32], layer.clone())].into()),
        ] {
            assert_eq!(Metainfo::read(&broken), Err(NotATorrent::LayersDiffer));
        }

        let without = Metainfo::read(&with(BTreeMap::new())).expect("a torrent");

        assert!(without.layers.is_empty());
    }

    #[test]
    fn piece_lengths_and_sizes_a_tree_cannot_have_are_refused() {
        let small = example_with_trees(&[("a", &[1; 5])], BLOCK, Halves::Second).torrent;

        for (one, other) in [
            (
                &b"12:piece lengthi16384e"[..],
                &b"12:piece lengthi8192e"[..],
            ),
            (b"12:piece lengthi16384e", b"12:piece lengthi16385e"),
            (b"12:piece lengthi16384e", b"12:piece lengthi0e"),
            (b"12:piece lengthi16384e", b"12:piece lengthi1099511627776e"),
            (b"6:lengthi5e", b"6:lengthi9223372036854775807e"),
            (b"6:lengthi5e", b"6:lengthi68719493120e"),
            (b"6:lengthi5e", b"6:lengthi05e"),
        ] {
            assert_eq!(
                Metainfo::read(&replaced(&small, one, other)),
                Err(NotATorrent::Unreadable),
                "{}",
                String::from_utf8_lossy(other)
            );
        }
    }

    #[test]
    fn one_root_for_two_sizes_is_refused_and_the_same_file_twice_is_not() {
        let twice = [7; 5];
        let torrent =
            example_with_trees(&[("a", &twice), ("b", &twice)], BLOCK, Halves::Second).torrent;

        assert!(Metainfo::read(&torrent).is_ok());
        assert_eq!(
            Metainfo::read(&replaced(&torrent, b"6:lengthi5e", b"6:lengthi6e")),
            Err(NotATorrent::OneRootForTwoSizes)
        );
    }

    #[test]
    fn names_in_a_tree_stay_in_the_folder_and_apart_from_each_other() {
        let torrent = example_with_trees(
            &[
                ("..", b"1"),
                ("../../etc/passwd", b"2"),
                (".a", b"3"),
                ("A", b"4"),
                ("a", b"5"),
                ("a\u{200b}", b"6"),
            ],
            BLOCK,
            Halves::Second,
        )
        .torrent;
        let metainfo = Metainfo::read(&torrent).expect("a torrent");
        let paths: Vec<String> = metainfo
            .files
            .iter()
            .filter(|file| !file.is_padding)
            .map(|file| file.path.display().to_string())
            .collect();
        let apart: HashSet<String> = paths.iter().map(|path| path.to_lowercase()).collect();

        assert_eq!(apart.len(), 6, "{paths:?}");
        assert!(paths.iter().all(|path| !path.contains('/')));
        assert!(paths.iter().all(|path| !path.starts_with('.')));
    }

    #[test]
    fn a_file_is_kept_apart_from_a_folder_of_the_same_name() {
        let mut paths = Paths::default();

        let file = paths.apart(0, PathBuf::from("a"));
        let inside = paths.apart(1, PathBuf::from("a/b"));
        let deep = paths.apart(2, PathBuf::from("c/d/e"));
        let folder = paths.apart(3, PathBuf::from("c/d"));
        let long = PathBuf::from("x".repeat(200)).join("y".repeat(200));
        let first = paths.apart(4, long.clone());
        let second = paths.apart(5, long.clone());

        assert_eq!(file, Path::new("a"));
        assert_eq!(inside, Path::new("1 a b"));
        assert_eq!(deep, Path::new("c/d/e"));
        assert_eq!(folder, Path::new("3 c d"));
        assert_eq!(first, long);
        assert!(second.as_os_str().len() <= LONGEST_STEP);
    }

    #[test]
    fn a_torrent_tells_its_files_and_is_written_again_the_same() {
        let (bytes, _) = example(&[(&["a", "b.txt"], b"hello"), (&["c"], b"world!")], 4);
        let metainfo = Metainfo::read(&bytes).expect("a torrent");

        assert_eq!(metainfo.name, "shared");
        assert_eq!(metainfo.size, 11);
        assert_eq!(metainfo.piece_count(), 3);
        assert_eq!(metainfo.piece_size(2), 3);
        assert_eq!(metainfo.files[0].path, Path::new("a/b.txt"));
        assert_eq!(Metainfo::read(&metainfo.written()), Ok(metainfo));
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

        assert_eq!(
            Metainfo::read(text.as_bytes()),
            Err(NotATorrent::Unreadable)
        );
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
