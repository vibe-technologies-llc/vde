use std::{fmt, ops::Range, path::PathBuf, sync::Arc};

use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error as _};
use thiserror::Error;

use crate::{
    Address, Algorithm, Checksum, SignIn,
    address::percent_decoded,
    checksum::{from_hex, to_hex},
    names::{name_from_address, safe_name},
    torrent::metainfo::{Identity, InfoHash, MOST_WEB_SEEDS, Metainfo, NotATorrent},
};

const MOST_MIRRORS: usize = 64;
const MOST_SELECTED_RANGES: usize = 1024;
const SHA256_OF_32_BYTES: &str = "1220";
pub(crate) const MOST_PIECES: usize = 65_536;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum Source {
    Link(Link),
    Magnet(Magnet),
    Torrent(Torrent),
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Link {
    pub address: Address,
    pub mirrors: Vec<Address>,
    pub name: Option<String>,
    pub size: Option<u64>,
    pub checksum: Option<Checksum>,
    pub pieces: Option<Pieces>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Pieces {
    pub algorithm: Algorithm,
    pub length: u64,
    pub sums: Vec<Vec<u8>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Magnet {
    pub name: Option<String>,
    pub(crate) identity: Identity,
    pub(crate) trackers: Vec<String>,
    pub(crate) people: Vec<String>,
    pub(crate) web_seeds: Vec<String>,
    pub(crate) select_only: Vec<(u32, u32)>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Torrent(pub(crate) Arc<Metainfo>);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TorrentFile {
    pub path: PathBuf,
    pub size: u64,
    pub is_padding: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum NotASource {
    #[error("neither a link nor a magnet link")]
    Unknown,
    #[error("the address cannot be read: {0}")]
    Address(#[from] crate::NotAnAddress),
    #[error("the magnet link names nothing that can be shared")]
    Magnet,
    #[error("the torrent cannot be read")]
    Torrent,
    #[error("the torrent is of version {version}, which is not known")]
    TorrentTooNew { version: u64 },
    #[error("the two halves of the torrent do not describe the same files")]
    TorrentHalvesDiffer,
    #[error("the sums in the torrent contradict each other")]
    TorrentSumsDiffer,
    #[error("the Metalink file cannot be read")]
    Metalink,
}

impl From<NotATorrent> for NotASource {
    fn from(why: NotATorrent) -> Self {
        match why {
            NotATorrent::Unreadable => Self::Torrent,
            NotATorrent::TooNew { version } => Self::TorrentTooNew { version },
            NotATorrent::HalvesDiffer => Self::TorrentHalvesDiffer,
            NotATorrent::OneRootForTwoSizes | NotATorrent::LayersDiffer => Self::TorrentSumsDiffer,
        }
    }
}

impl Source {
    pub fn read(text: &str) -> Result<Self, NotASource> {
        Self::read_with_sign_in(text).map(|(source, _)| source)
    }

    pub fn read_with_sign_in(text: &str) -> Result<(Self, Option<SignIn>), NotASource> {
        let text = text.trim();
        let starts = |with: &str| {
            text.get(..with.len())
                .is_some_and(|start| start.eq_ignore_ascii_case(with))
        };

        if starts("magnet:") {
            return Magnet::read(text)
                .map(|magnet| (Self::Magnet(magnet), None))
                .ok_or(NotASource::Magnet);
        }

        if starts("http://")
            || starts("https://")
            || starts("ftp://")
            || starts("ftps://")
            || starts("sftp://")
        {
            let (address, sign_in) = Address::read_with_sign_in(text)?;

            return Ok((Self::Link(Link::to(address)), sign_in));
        }

        Err(NotASource::Unknown)
    }

    pub fn all_in(text: &str) -> Vec<Self> {
        let mut found = Vec::new();

        for word in text.split(|letter: char| letter.is_whitespace() || "<>\"".contains(letter)) {
            if let Ok(source) = Self::read(word)
                && !found.contains(&source)
            {
                found.push(source);
            }
        }

        found
    }

    pub fn torrent(bytes: &[u8]) -> Result<Self, NotASource> {
        let metainfo = Metainfo::read(bytes)?;

        Ok(Self::Torrent(Torrent(Arc::new(metainfo))))
    }

    pub fn metalink(bytes: &[u8]) -> Result<Vec<Self>, NotASource> {
        let text = std::str::from_utf8(bytes).map_err(|_| NotASource::Metalink)?;
        let document = roxmltree::Document::parse(text).map_err(|_| NotASource::Metalink)?;
        let links: Vec<Self> = document
            .descendants()
            .filter(|node| node.has_tag_name_of("file"))
            .filter_map(link_of)
            .map(Self::Link)
            .collect();

        if links.is_empty() {
            Err(NotASource::Metalink)
        } else {
            Ok(links)
        }
    }

    pub fn name(&self) -> String {
        match self {
            Self::Link(link) => link
                .name
                .clone()
                .unwrap_or_else(|| name_from_address(&link.address)),
            Self::Magnet(magnet) => magnet.name.clone().unwrap_or_else(|| magnet.digits()),
            Self::Torrent(torrent) => torrent.0.name.clone(),
        }
    }

    pub fn size(&self) -> Option<u64> {
        match self {
            Self::Link(link) => link.size,
            Self::Magnet(_) => None,
            Self::Torrent(torrent) => Some(torrent.0.size),
        }
    }

    pub const fn is_torrent(&self) -> bool {
        matches!(self, Self::Magnet(_) | Self::Torrent(_))
    }
}

impl fmt::Display for Source {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Link(link) => link.address.fmt(formatter),
            Self::Magnet(magnet) => magnet.fmt(formatter),
            Self::Torrent(torrent) => torrent.magnet().fmt(formatter),
        }
    }
}

impl Link {
    pub const fn to(address: Address) -> Self {
        Self {
            address,
            mirrors: Vec::new(),
            name: None,
            size: None,
            checksum: None,
            pieces: None,
        }
    }
}

impl Pieces {
    pub(crate) fn fits_size(&self, size: u64) -> bool {
        size > 0
            && self.length > 0
            && !self.sums.is_empty()
            && self.sums.len() <= MOST_PIECES
            && size.div_ceil(self.length) == self.sums.len() as u64
            && self
                .sums
                .iter()
                .all(|sum| sum.len() == self.algorithm.length())
    }

    pub(crate) fn range_of(&self, piece: usize, size: u64) -> Range<u64> {
        let start = (piece as u64).saturating_mul(self.length);
        let end = start.saturating_add(self.length).min(size);

        start..end
    }
}

impl Link {
    pub(crate) fn trusted_mirrors(&self) -> impl Iterator<Item = &Address> {
        self.mirrors.iter().filter(|mirror| {
            mirror.is_secure() || !self.address.is_secure() || self.checksum.is_some()
        })
    }
}

impl Magnet {
    fn read(text: &str) -> Option<Self> {
        let (_, query) = text.split_once('?')?;
        let (mut first, mut second) = (None, None);
        let mut bad_select = false;
        let mut magnet = Self {
            name: None,
            identity: Identity::First([0; 20]),
            trackers: Vec::new(),
            people: Vec::new(),
            web_seeds: Vec::new(),
            select_only: Vec::new(),
        };

        for (key, value) in query.split('&').filter_map(|pair| pair.split_once('=')) {
            let value =
                String::from_utf8_lossy(&percent_decoded(&value.replace('+', " "))).into_owned();
            let key = key.split_once('.').map_or(key, |(key, _)| key);

            match key {
                "xt" => {
                    first =
                        first.or_else(|| value.strip_prefix("urn:btih:").and_then(info_hash_from));
                    second = second.or_else(|| {
                        value
                            .strip_prefix("urn:btmh:")?
                            .strip_prefix(SHA256_OF_32_BYTES)
                            .and_then(|digits| from_hex(digits).ok()?.try_into().ok())
                    });
                }

                "dn" => magnet.name = safe_name(&value),
                "tr" if magnet.trackers.len() < MOST_MIRRORS => magnet.trackers.push(value),
                "x" if magnet.people.len() < MOST_MIRRORS => magnet.people.push(value),

                "ws" if magnet.web_seeds.len() < MOST_WEB_SEEDS
                    && Address::read(&value).is_ok_and(|address| address.scheme().is_http())
                    && !magnet.web_seeds.contains(&value) =>
                {
                    magnet.web_seeds.push(value);
                }

                "so" if !bad_select => match parse_select_only(&value) {
                    Some(ranges)
                        if magnet.select_only.len() + ranges.len() <= MOST_SELECTED_RANGES =>
                    {
                        magnet.select_only.extend(ranges);
                    }

                    _ => {
                        bad_select = true;
                        magnet.select_only.clear();
                    }
                },

                _ => {}
            }
        }

        magnet.identity = match (first, second) {
            (Some(first), Some(second)) => Identity::Both(first, second),
            (Some(first), None) => Identity::First(first),
            (None, Some(second)) => Identity::Second(second),
            (None, None) => return None,
        };

        Some(magnet)
    }

    pub fn digits(&self) -> String {
        self.identity.digits()
    }

    pub(crate) fn selected_priorities(&self, metainfo: &Metainfo) -> Vec<crate::Priority> {
        if self.select_only.is_empty() {
            return Vec::new();
        }

        let mut visible = 0_u32;
        let mut any_wanted = false;
        let mut priorities = Vec::with_capacity(metainfo.files.len());

        for file in &metainfo.files {
            if file.is_padding {
                priorities.push(crate::Priority::Skip);
                continue;
            }

            let wanted = self
                .select_only
                .iter()
                .any(|&(start, end)| visible >= start && visible <= end);

            visible = visible.saturating_add(1);

            if wanted {
                any_wanted = true;
                priorities.push(crate::Priority::Usual);
            } else {
                priorities.push(crate::Priority::Skip);
            }
        }

        if any_wanted { priorities } else { Vec::new() }
    }
}

fn parse_select_only(text: &str) -> Option<Vec<(u32, u32)>> {
    if text.is_empty() {
        return None;
    }

    let mut ranges = Vec::new();

    for part in text.split(',') {
        if part.is_empty() || ranges.len() >= MOST_SELECTED_RANGES {
            return None;
        }

        let range = match part.split_once('-') {
            Some((start, end)) => {
                if end.contains('-') {
                    return None;
                }

                let start = parse_plain_u32(start)?;
                let end = parse_plain_u32(end)?;

                if start > end {
                    return None;
                }

                (start, end)
            }

            None => {
                let single = parse_plain_u32(part)?;

                (single, single)
            }
        };

        ranges.push(range);
    }

    Some(ranges)
}

fn parse_plain_u32(text: &str) -> Option<u32> {
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }

    text.parse().ok()
}

impl fmt::Display for Magnet {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let first = self
            .identity
            .first()
            .map(|hash| format!("xt=urn:btih:{}", to_hex(&hash)));
        let second = self
            .identity
            .second()
            .map(|hash| format!("xt=urn:btmh:{SHA256_OF_32_BYTES}{}", to_hex(&hash)));

        let names: Vec<String> = first.into_iter().chain(second).collect();

        write!(formatter, "magnet:?{}", names.join("&"))?;

        if let Some(name) = &self.name {
            write!(formatter, "&dn={}", encoded(name))?;
        }

        for tracker in &self.trackers {
            write!(formatter, "&tr={}", encoded(tracker))?;
        }

        for seed in &self.web_seeds {
            write!(formatter, "&ws={}", encoded(seed))?;
        }

        if !self.select_only.is_empty() {
            write!(formatter, "&so=")?;

            for (place, &(start, end)) in self.select_only.iter().enumerate() {
                if place > 0 {
                    write!(formatter, ",")?;
                }

                if start == end {
                    write!(formatter, "{start}")?;
                } else {
                    write!(formatter, "{start}-{end}")?;
                }
            }
        }

        Ok(())
    }
}

impl Torrent {
    pub fn name(&self) -> &str {
        &self.0.name
    }

    pub fn size(&self) -> u64 {
        self.0.size
    }

    pub fn files(&self) -> &[TorrentFile] {
        &self.0.files
    }

    pub fn magnet(&self) -> Magnet {
        Magnet {
            name: Some(self.0.name.clone()),
            identity: self.0.identity,
            trackers: self.0.trackers.iter().flatten().cloned().collect(),
            people: Vec::new(),
            web_seeds: self.0.web_seeds.clone(),
            select_only: Vec::new(),
        }
    }
}

impl fmt::Debug for Torrent {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "Torrent({})", self.0.identity.digits())
    }
}

impl Serialize for Torrent {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.written().serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Torrent {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let bytes = Vec::<u8>::deserialize(deserializer)?;

        Metainfo::read_as_kept(&bytes)
            .map(|metainfo| Self(Arc::new(metainfo)))
            .map_err(D::Error::custom)
    }
}

trait Named {
    fn has_tag_name_of(&self, name: &str) -> bool;
}

impl Named for roxmltree::Node<'_, '_> {
    fn has_tag_name_of(&self, name: &str) -> bool {
        self.is_element() && self.tag_name().name() == name
    }
}

fn link_of(file: roxmltree::Node<'_, '_>) -> Option<Link> {
    let mut addresses: Vec<(u32, Address)> = file
        .descendants()
        .filter(|node| node.has_tag_name_of("url"))
        .filter_map(|node| {
            let address = Address::read(node.text()?).ok()?;
            let order = node
                .attribute("priority")
                .and_then(|text| text.parse::<u32>().ok())
                .or_else(|| {
                    node.attribute("preference")
                        .and_then(|text| text.parse::<u32>().ok())
                        .map(|liked| 1000_u32.saturating_sub(liked))
                })
                .unwrap_or(999_999);

            Some((order, address))
        })
        .take(MOST_MIRRORS)
        .collect();

    addresses.sort_by_key(|(order, _)| *order);

    let mut addresses = addresses.into_iter().map(|(_, address)| address);
    let checksum = file
        .descendants()
        .filter(|node| {
            node.has_tag_name_of("hash")
                && node
                    .parent()
                    .is_none_or(|parent| !parent.has_tag_name_of("pieces"))
        })
        .filter_map(|node| {
            let algorithm = Algorithm::named(node.attribute("type")?)?;

            Checksum::read(node.text()?)
                .ok()
                .filter(|checksum| checksum.algorithm() == algorithm)
        })
        .max_by_key(Checksum::algorithm);

    let size = file
        .descendants()
        .find(|node| node.has_tag_name_of("size"))
        .and_then(|node| node.text())
        .and_then(|text| text.trim().parse().ok());
    let pieces = file
        .descendants()
        .filter(|node| node.has_tag_name_of("pieces"))
        .filter_map(|node| pieces_of(node, size))
        .max_by_key(|pieces| pieces.algorithm);

    Some(Link {
        address: addresses.next()?,
        mirrors: addresses.collect(),
        name: file.attribute("name").and_then(safe_name),
        size,
        checksum,
        pieces,
    })
}

fn pieces_of(node: roxmltree::Node<'_, '_>, size: Option<u64>) -> Option<Pieces> {
    let length = node
        .attribute("length")?
        .trim()
        .parse::<u64>()
        .ok()
        .filter(|length| *length > 0)?;
    let algorithm = Algorithm::named(node.attribute("type")?)?;
    let mut numbered: Vec<(Option<usize>, Vec<u8>)> = Vec::new();

    for child in node
        .children()
        .filter(|child| child.has_tag_name_of("hash"))
    {
        if numbered.len() >= MOST_PIECES {
            return None;
        }

        let place = match child.attribute("piece") {
            Some(text) => Some(text.trim().parse::<usize>().ok()?),
            None => None,
        };
        let sum = from_hex(child.text()?.trim()).ok()?;

        if sum.len() != algorithm.length() {
            return None;
        }

        numbered.push((place, sum));
    }

    if numbered.is_empty() {
        return None;
    }

    let has_numbers = numbered.iter().any(|(place, _)| place.is_some());
    let sums = if has_numbers {
        let count = numbered.len();
        let mut ordered = vec![None; count];

        for (place, sum) in numbered {
            let place = place.filter(|place| *place < count)?;

            if ordered[place].replace(sum).is_some() {
                return None;
            }
        }

        ordered.into_iter().collect::<Option<Vec<Vec<u8>>>>()?
    } else {
        numbered.into_iter().map(|(_, sum)| sum).collect()
    };

    if let Some(size) = size
        && (size == 0 || size.div_ceil(length) != sums.len() as u64)
    {
        return None;
    }

    Some(Pieces {
        algorithm,
        length,
        sums,
    })
}

fn info_hash_from(text: &str) -> Option<InfoHash> {
    match text.len() {
        40 => (0..20)
            .map(|place| {
                text.get(place * 2..place * 2 + 2)
                    .and_then(|pair| u8::from_str_radix(pair, 16).ok())
            })
            .collect::<Option<Vec<u8>>>()?
            .try_into()
            .ok(),

        32 => {
            let mut bits = 0_u64;
            let mut count = 0;
            let mut bytes = Vec::with_capacity(20);

            for letter in text.bytes() {
                let value = match letter.to_ascii_lowercase() {
                    letter @ b'a'..=b'z' => letter - b'a',
                    letter @ b'2'..=b'7' => letter - b'2' + 26,
                    _ => return None,
                };

                bits = (bits << 5) | u64::from(value);
                count += 5;

                if count >= 8 {
                    count -= 8;
                    bytes.push((bits >> count) as u8);
                }
            }

            bytes.try_into().ok()
        }

        _ => None,
    }
}

fn encoded(text: &str) -> String {
    text.bytes()
        .map(|byte| {
            if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
                char::from(byte).to_string()
            } else {
                format!("%{byte:02X}")
            }
        })
        .collect()
}

pub(crate) fn checksum_from_base64(algorithm: &str, text: &str) -> Option<Checksum> {
    let value = STANDARD.decode(text.trim()).ok()?;

    Checksum::of_bytes(Algorithm::named(algorithm)?, value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pasted_text_gives_every_link_in_it_once() {
        let text = "see https://a.example/x.iso and <http://b.example/y>\n\
            https://a.example/x.iso magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567&dn=Atlas+2027";
        let names: Vec<String> = Source::all_in(text).iter().map(Source::name).collect();

        assert_eq!(names, ["x.iso", "y", "Atlas 2027"]);
    }

    #[test]
    fn a_magnet_link_is_read_in_both_ways_of_writing() {
        let digits = "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567&tr=udp%3A%2F%2Ft.example%3A80";
        let letters = "magnet:?tr.1=x&xt=urn:btih:AERUKZ4JVPG66AJDIVTYTK6N54ASGRLH";

        let Ok(Source::Magnet(first)) = Source::read(digits) else {
            panic!("no magnet");
        };
        let Ok(Source::Magnet(second)) = Source::read(letters) else {
            panic!("no magnet");
        };

        assert_eq!(first.identity, second.identity);
        assert_eq!(first.trackers, ["udp://t.example:80"]);
        assert_eq!(first.to_string(), digits);
    }

    #[test]
    fn a_magnet_names_a_torrent_by_either_sum_or_by_both() {
        let (first, second) = ("0123456789".repeat(4), "0123456789abcdef".repeat(4));
        let (one, other) = (
            format!("xt=urn:btih:{first}"),
            format!("xt=urn:btmh:1220{second}"),
        );

        for (link, written, digits) in [
            (
                format!("magnet:?{other}"),
                format!("magnet:?{other}"),
                &second,
            ),
            (
                format!("magnet:?{other}&dn=Atlas&{one}"),
                format!("magnet:?{one}&{other}&dn=Atlas"),
                &first,
            ),
            (
                format!(
                    "magnet:?xt.1={one}&xt.2={other}",
                    one = &one[3..],
                    other = &other[3..]
                ),
                format!("magnet:?{one}&{other}"),
                &first,
            ),
            (
                format!("magnet:?{other}0&{one}"),
                format!("magnet:?{one}"),
                &first,
            ),
        ] {
            let Ok(Source::Magnet(magnet)) = Source::read(&link) else {
                panic!("no magnet: {link}");
            };

            assert_eq!(magnet.to_string(), written);
            assert_eq!(&magnet.digits(), digits);
        }

        for broken in [
            format!("magnet:?xt=urn:btmh:{second}"),
            format!("magnet:?xt=urn:btmh:1114{first}"),
            format!("magnet:?{}", &other[..other.len() - 2]),
            format!("magnet:?{other}00"),
            format!("magnet:?{}zz", &other[..other.len() - 2]),
        ] {
            assert_eq!(Source::read(&broken), Err(NotASource::Magnet), "{broken}");
        }
    }

    #[test]
    fn a_magnet_keeps_only_http_and_https_web_seeds_up_to_the_limit() {
        let mut link = String::from("magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567");

        link.push_str("&ws=ftp%3A%2F%2Fbad.example%2Fa");
        link.push_str("&ws=file%3A%2F%2F%2Fetc%2Fpasswd");

        for number in 0..40 {
            link.push_str(&format!("&ws=https%3A%2F%2Fs{number}.example%2Ffile.bin"));
        }

        let Ok(Source::Magnet(magnet)) = Source::read(&link) else {
            panic!("no magnet");
        };

        assert_eq!(magnet.web_seeds.len(), MOST_WEB_SEEDS);
        assert_eq!(magnet.web_seeds[0], "https://s0.example/file.bin");
        assert!(
            magnet
                .web_seeds
                .iter()
                .all(|seed| seed.starts_with("https://"))
        );
    }

    #[test]
    fn a_metalink_gives_mirrors_in_their_order_with_the_strongest_checksum() {
        let text = format!(
            r#"<metalink xmlns="urn:ietf:params:xml:ns:metalink"><file name="../x.iso"><size>12</size>
            <hash type="md5">{}</hash><hash type="sha-256">{}</hash>
            <pieces length="4" type="sha-256"><hash>{}</hash></pieces>
            <url priority="2">http://b.example/x</url><url priority="1">http://a.example/x</url>
            <url>ftp://c.example/x</url><url>gopher://d.example/x</url></file></metalink>"#,
            "a".repeat(32),
            "b".repeat(64),
            "c".repeat(64)
        );
        let sources = Source::metalink(text.as_bytes()).expect("a metalink");
        let [Source::Link(link)] = &sources[..] else {
            panic!("one link");
        };

        assert_eq!(link.name.as_deref(), Some("x.iso"));
        assert_eq!(link.size, Some(12));
        assert_eq!(link.address.host(), "a.example");
        assert_eq!(link.mirrors.len(), 2);
        assert_eq!(
            link.checksum.as_ref().map(Checksum::digits),
            Some("b".repeat(64))
        );
        assert_eq!(link.pieces, None);
    }

    #[test]
    fn metalink_pieces_are_read_in_both_forms_and_the_strongest_wins() {
        let (first, second, third) = ("1".repeat(64), "2".repeat(64), "3".repeat(64));
        let (weak_one, weak_two, weak_three) = ("a".repeat(32), "b".repeat(32), "c".repeat(32));
        let rfc5854 = format!(
            r#"<metalink xmlns="urn:ietf:params:xml:ns:metalink"><file name="a.iso"><size>10</size>
            <pieces length="4" type="md5"><hash>{weak_one}</hash><hash>{weak_two}</hash><hash>{weak_three}</hash></pieces>
            <pieces length="4" type="sha-256"><hash>{first}</hash><hash>{second}</hash><hash>{third}</hash></pieces>
            <url>http://a.example/a.iso</url></file></metalink>"#
        );
        let metalink3 = format!(
            r#"<metalink version="3.0"><files><file name="b.iso"><size>10</size>
            <verification>
                <pieces length="4" type="sha256">
                    <hash piece="2">{third}</hash>
                    <hash piece="0">{first}</hash>
                    <hash piece="1">{second}</hash>
                </pieces>
            </verification>
            <resources><url>http://b.example/b.iso</url></resources></file></files></metalink>"#
        );
        let without_size = format!(
            r#"<metalink xmlns="urn:ietf:params:xml:ns:metalink"><file name="c.iso">
            <pieces length="4" type="sha-256"><hash>{first}</hash><hash>{second}</hash></pieces>
            <url>http://c.example/c.iso</url></file></metalink>"#
        );

        let expected = Pieces {
            algorithm: Algorithm::Sha256,
            length: 4,
            sums: vec![vec![0x11; 32], vec![0x22; 32], vec![0x33; 32]],
        };

        let [Source::Link(from_rfc)] = &Source::metalink(rfc5854.as_bytes()).expect("rfc5854")[..]
        else {
            panic!("one link");
        };
        let [Source::Link(from_v3)] = &Source::metalink(metalink3.as_bytes()).expect("v3")[..]
        else {
            panic!("one link");
        };
        let [Source::Link(without_a_size)] =
            &Source::metalink(without_size.as_bytes()).expect("without size")[..]
        else {
            panic!("one link");
        };

        assert_eq!(from_rfc.pieces.as_ref(), Some(&expected));
        assert_eq!(from_v3.pieces.as_ref(), Some(&expected));
        assert_eq!(
            without_a_size.pieces,
            Some(Pieces {
                algorithm: Algorithm::Sha256,
                length: 4,
                sums: vec![vec![0x11; 32], vec![0x22; 32]],
            })
        );
    }

    #[test]
    fn spoilt_metalink_pieces_are_left_out_without_a_panic() {
        let valid = "a".repeat(64);
        let short = "a".repeat(62);
        let bad_hex = format!("{}z", "a".repeat(63));
        let cases = [
            format!(
                r#"<metalink><file name="a"><size>8</size><pieces length="0" type="sha-256"><hash>{valid}</hash></pieces><url>http://a.example/a</url></file></metalink>"#
            ),
            format!(
                r#"<metalink><file name="a"><size>8</size><pieces length="4" type="sha-256"><hash>{short}</hash><hash>{valid}</hash></pieces><url>http://a.example/a</url></file></metalink>"#
            ),
            format!(
                r#"<metalink><file name="a"><size>8</size><pieces length="4" type="sha-256"><hash>{bad_hex}</hash><hash>{valid}</hash></pieces><url>http://a.example/a</url></file></metalink>"#
            ),
            format!(
                r#"<metalink><file name="a"><size>8</size><pieces length="4" type="sha-256"><hash piece="0">{valid}</hash><hash piece="2">{valid}</hash></pieces><url>http://a.example/a</url></file></metalink>"#
            ),
            format!(
                r#"<metalink><file name="a"><size>8</size><pieces length="4" type="sha-256"><hash piece="0">{valid}</hash><hash piece="0">{valid}</hash></pieces><url>http://a.example/a</url></file></metalink>"#
            ),
            format!(
                r#"<metalink><file name="a"><size>8</size><pieces length="4" type="sha-256"><hash piece="0">{valid}</hash><hash>{valid}</hash></pieces><url>http://a.example/a</url></file></metalink>"#
            ),
            format!(
                r#"<metalink><file name="a"><size>12</size><pieces length="4" type="sha-256"><hash>{valid}</hash><hash>{valid}</hash></pieces><url>http://a.example/a</url></file></metalink>"#
            ),
            format!(
                r#"<metalink><file name="a"><size>4</size><pieces length="4" type="sha-256"><hash>{valid}</hash><hash>{valid}</hash></pieces><url>http://a.example/a</url></file></metalink>"#
            ),
            format!(
                r#"<metalink><file name="a"><size>0</size><pieces length="4" type="sha-256"><hash>{valid}</hash></pieces><url>http://a.example/a</url></file></metalink>"#
            ),
            r#"<metalink><file name="a"><size>4</size><pieces length="4" type="sha-256"></pieces><url>http://a.example/a</url></file></metalink>"#.to_owned(),
            {
                let mut huge = String::from(
                    r#"<metalink><file name="a"><pieces length="4" type="md5">"#,
                );

                for _ in 0..=MOST_PIECES {
                    huge.push_str("<hash>00112233445566778899aabbccddeeff</hash>");
                }

                huge.push_str("</pieces><url>http://a.example/a</url></file></metalink>");
                huge
            },
        ];

        for text in cases {
            let [Source::Link(link)] = &Source::metalink(text.as_bytes()).expect("a metalink")[..]
            else {
                panic!("one link");
            };

            assert_eq!(link.pieces, None);
        }
    }

    #[test]
    fn magnet_select_only_reads_each_form_and_ignores_hostile_ones() {
        let base = "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567";
        let single = Magnet::read(&format!("{base}&so=3")).expect("single");
        let list = Magnet::read(&format!("{base}&so=0,2,4,6-8")).expect("list");
        let range = Magnet::read(&format!("{base}&so=1-4")).expect("range");
        let encoded = Magnet::read(&format!("{base}&so=0%2C2-3")).expect("encoded");

        assert_eq!(single.select_only, [(3, 3)]);
        assert_eq!(list.select_only, [(0, 0), (2, 2), (4, 4), (6, 8)]);
        assert_eq!(range.select_only, [(1, 4)]);
        assert_eq!(encoded.select_only, [(0, 0), (2, 3)]);
        assert!(list.to_string().ends_with("&so=0,2,4,6-8"));
        assert_eq!(Magnet::read(&list.to_string()), Some(list.clone()));

        let too_many: String = (0..=MOST_SELECTED_RANGES)
            .map(|number| number.to_string())
            .collect::<Vec<_>>()
            .join(",");

        for bad in [
            "",
            "-1",
            "8-6",
            "1-2-3",
            "1,a",
            ",1",
            "1,",
            "1,,2",
            "+1",
            " 1",
            "99999999999999999999",
            "0-99999999999999999999",
            &too_many,
        ] {
            let magnet = Magnet::read(&format!("{base}&so={bad}")).expect("magnet");

            assert!(magnet.select_only.is_empty(), "{bad}");
        }

        let mixed_bad = Magnet::read(&format!("{base}&so=0,1&so=bad")).expect("mixed");

        assert!(mixed_bad.select_only.is_empty());
    }

    #[test]
    fn magnet_select_only_maps_visible_files_and_falls_back_when_none_remain() {
        let base = "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567";
        let made = crate::torrent::metainfo::example_with_trees(
            &[("a", &[1; 10]), ("b", &[2; 10]), ("c", &[3; 10])],
            16 * 1024,
            crate::torrent::metainfo::Halves::Second,
        );
        let metainfo = Metainfo::read(&made.torrent).expect("metainfo");

        let chosen = Magnet::read(&format!("{base}&so=0,2,99"))
            .expect("chosen")
            .selected_priorities(&metainfo);

        assert_eq!(chosen.len(), metainfo.files.len());

        let visible: Vec<_> = metainfo
            .files
            .iter()
            .zip(&chosen)
            .filter(|(file, _)| !file.is_padding)
            .map(|(_, priority)| *priority)
            .collect();

        assert_eq!(
            visible,
            [
                crate::Priority::Usual,
                crate::Priority::Skip,
                crate::Priority::Usual,
            ]
        );

        let none_left = Magnet::read(&format!("{base}&so=50-60"))
            .expect("none left")
            .selected_priorities(&metainfo);

        assert!(none_left.is_empty());
    }
}
