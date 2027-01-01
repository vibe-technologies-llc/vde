use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    ops::ControlFlow,
    path::Path,
    time::Duration,
};

use serde::{Deserialize, Serialize};
use vde_apart::{Reader, Tells};

const MOST_PARTS: usize = 4096;
const MOST_TEXT: u64 = 64 << 10;
const MOST_LETTERS: usize = 200;
const MOST_TRACKS: usize = 16;
const UNDETERMINED: &str = "und";
pub static SONGS: Reader = Reader {
    asked: "--reads-songs",
    prepares: || {},
    reads: reads_a_song,
    patience: Duration::from_secs(20),
    seconds_of_work: 120,
    most_told: 64 << 10,
};

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Media {
    pub length: Option<Duration>,
    pub size: Option<(u32, u32)>,
    pub sound: Vec<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
}

impl Media {
    fn sounds_in(&mut self, code: &str) {
        let Some(name) = language_of(code) else {
            return;
        };

        let is_known = self
            .sound
            .iter()
            .any(|known| language_of(known) == Some(name));

        if self.sound.len() < MOST_TRACKS && !is_known {
            self.sound.push(code.to_owned());
        }
    }

    fn named(mut self) -> Self {
        self.sound = self
            .sound
            .iter()
            .take(MOST_TRACKS)
            .filter_map(|code| language_of(code))
            .map(str::to_owned)
            .collect();

        self
    }

    fn says(&mut self, name: &str, value: &str) {
        let value: String = value
            .chars()
            .filter(|letter| !letter.is_control())
            .take(MOST_LETTERS)
            .collect();
        let value = value.trim();

        if value.is_empty() {
            return;
        }

        let kept = match name {
            "ARTIST" => &mut self.artist,
            "ALBUM" => &mut self.album,
            _ => return,
        };

        kept.get_or_insert_with(|| value.to_owned());
    }
}

pub fn of(path: &Path) -> Option<Media> {
    let (file, size) = vde_picture::opened(path).ok()?;
    let mut said = Vec::new();

    vde_apart::read(&SONGS, &file, &size.to_ne_bytes(), &|| false, &mut |part| {
        said.extend_from_slice(part);
        ControlFlow::Continue(())
    })
    .ok()?;

    postcard::from_bytes::<Media>(&said).ok().map(Media::named)
}

fn reads_a_song(mut file: File, said: &[u8], tells: &mut Tells<'_>) -> io::Result<()> {
    let size = said
        .try_into()
        .map(u64::from_ne_bytes)
        .map_err(|_| io::ErrorKind::InvalidData)?;
    let media = found_in(&mut file, size);

    tells(&postcard::to_stdvec(&media).map_err(io::Error::other)?)
}

fn found_in(from: &mut (impl Read + Seek), size: u64) -> Media {
    let mut media = Media::default();

    let Some(start) = exactly::<12>(from, 0) else {
        return media;
    };

    if start.starts_with(b"fLaC") {
        of_a_flac(from, &mut media);
    } else if start.starts_with(b"OggS") {
        of_an_ogg(from, size, &mut media);
    } else if start.starts_with(b"\x1a\x45\xdf\xa3") {
        of_a_matroska(from, size, &mut media);
    } else if &start[4..8] == b"ftyp" {
        of_an_mp4(from, size, &mut media);
    } else if start.starts_with(b"RIFF") && &start[8..] == b"WAVE" {
        of_a_wave(from, size, &mut media);
    } else if start.starts_with(b"ID3") || is_a_frame([start[0], start[1]]) {
        of_an_mp3(from, size, &mut media);
    }

    media
}

fn exactly<const N: usize>(from: &mut (impl Read + Seek), at: u64) -> Option<[u8; N]> {
    let mut bytes = [0; N];

    from.seek(SeekFrom::Start(at)).ok()?;
    from.read_exact(&mut bytes).ok()?;
    Some(bytes)
}

fn up_to(from: &mut (impl Read + Seek), at: u64, most: u64) -> Vec<u8> {
    let mut bytes = Vec::new();

    if from.seek(SeekFrom::Start(at)).is_err() || from.take(most).read_to_end(&mut bytes).is_err() {
        bytes.clear();
    }

    bytes
}

fn part(from: &mut (impl Read + Seek), at: u64, length: u64) -> Option<Vec<u8>> {
    (length <= MOST_TEXT).then_some(())?;

    let bytes = up_to(from, at, length);

    (bytes.len() as u64 == length).then_some(bytes)
}

fn big_end(bytes: &[u8]) -> u64 {
    bytes
        .iter()
        .take(8)
        .fold(0, |number, byte| (number << 8) | u64::from(*byte))
}

fn lasting(units: u64, in_a_second: u64) -> Option<Duration> {
    let seconds = units.checked_div(in_a_second)?;
    let left = units.checked_rem(in_a_second)?;
    let nanos = u128::from(left) * 1_000_000_000 / u128::from(in_a_second);

    (units > 0).then(|| Duration::new(seconds, nanos as u32))
}

fn language_of(code: &str) -> Option<&'static str> {
    let code = code.split(['-', '_']).next()?.to_ascii_lowercase();

    Some(match code.as_str() {
        "ar" | "ara" => crate::words::media_lang_ar(),
        "bg" | "bul" => crate::words::media_lang_bg(),
        "ca" | "cat" => crate::words::media_lang_ca(),
        "cs" | "ces" | "cze" => crate::words::media_lang_cs(),
        "da" | "dan" => crate::words::media_lang_da(),
        "de" | "deu" | "ger" => crate::words::media_lang_de(),
        "el" | "ell" | "gre" => crate::words::media_lang_el(),
        "en" | "eng" => crate::words::media_lang_en(),
        "es" | "spa" => crate::words::media_lang_es(),
        "et" | "est" => crate::words::media_lang_et(),
        "fa" | "fas" | "per" => crate::words::media_lang_fa(),
        "fi" | "fin" => crate::words::media_lang_fi(),
        "fr" | "fra" | "fre" => crate::words::media_lang_fr(),
        "he" | "heb" => crate::words::media_lang_he(),
        "hi" | "hin" => crate::words::media_lang_hi(),
        "hr" | "hrv" => crate::words::media_lang_hr(),
        "hu" | "hun" => crate::words::media_lang_hu(),
        "id" | "ind" => crate::words::media_lang_id(),
        "it" | "ita" => crate::words::media_lang_it(),
        "ja" | "jpn" => crate::words::media_lang_ja(),
        "ko" | "kor" => crate::words::media_lang_ko(),
        "lt" | "lit" => crate::words::media_lang_lt(),
        "lv" | "lav" => crate::words::media_lang_lv(),
        "nl" | "nld" | "dut" => crate::words::media_lang_nl(),
        "no" | "nor" | "nb" | "nob" => crate::words::media_lang_no(),
        "pl" | "pol" => crate::words::media_lang_pl(),
        "pt" | "por" => crate::words::media_lang_pt(),
        "ro" | "ron" | "rum" => crate::words::media_lang_ro(),
        "ru" | "rus" => crate::words::media_lang_ru(),
        "sk" | "slk" | "slo" => crate::words::media_lang_sk(),
        "sl" | "slv" => crate::words::media_lang_sl(),
        "sr" | "srp" => crate::words::media_lang_sr(),
        "sv" | "swe" => crate::words::media_lang_sv(),
        "ta" | "tam" => crate::words::media_lang_ta(),
        "th" | "tha" => crate::words::media_lang_th(),
        "tr" | "tur" => crate::words::media_lang_tr(),
        "uk" | "ukr" => crate::words::media_lang_uk(),
        "vi" | "vie" => crate::words::media_lang_vi(),
        "zh" | "zho" | "chi" => crate::words::media_lang_zh(),
        _ => return None,
    })
}

fn of_a_flac(from: &mut (impl Read + Seek), media: &mut Media) {
    const ABOUT_THE_SOUND: u8 = 0;
    const COMMENTS: u8 = 4;

    let mut at = 4_u64;

    for _ in 0..MOST_PARTS {
        let Some([kind, a, b, c]) = exactly::<4>(from, at) else {
            return;
        };

        let length = big_end(&[a, b, c]);
        let body = at + 4;

        match kind & 0x7f {
            ABOUT_THE_SOUND => {
                if let Some(told) = exactly::<18>(from, body) {
                    let packed = big_end(&told[10..18]);
                    let (rate, samples) = (packed >> 44, packed & 0xf_ffff_ffff);

                    media.length = lasting(samples, rate);
                }
            }

            COMMENTS => {
                let comments = up_to(from, body, length.min(MOST_TEXT));

                read_comments(&comments, media);
            }

            _ => {}
        }

        if kind & 0x80 != 0 {
            return;
        }

        at = body + length;
    }
}

fn read_comments(bytes: &[u8], media: &mut Media) {
    let mut left = bytes;

    let mut counted = || {
        let (length, rest) = left.split_first_chunk::<4>()?;
        let length = u32::from_le_bytes(*length) as usize;

        let (body, rest) = rest.split_at_checked(length)?;

        left = rest;
        Some(body)
    };

    if counted().is_none() {
        return;
    }

    let Some((count, rest)) = left.split_first_chunk::<4>() else {
        return;
    };
    let count = (u32::from_le_bytes(*count) as usize).min(MOST_PARTS);

    left = rest;

    for _ in 0..count {
        let Some((length, rest)) = left.split_first_chunk::<4>() else {
            return;
        };
        let length = u32::from_le_bytes(*length) as usize;

        let Some((comment, rest)) = rest.split_at_checked(length) else {
            return;
        };

        left = rest;

        if let Some((name, value)) = String::from_utf8_lossy(comment).split_once('=') {
            media.says(&name.to_ascii_uppercase(), value);
        }
    }
}

fn of_an_ogg(from: &mut (impl Read + Seek), size: u64, media: &mut Media) {
    const MOST_PACKET: usize = 256 << 10;
    const END_LOOKED_AT: u64 = 128 << 10;

    let mut at = 0_u64;
    let mut serial = None;
    let mut packets: Vec<Vec<u8>> = vec![Vec::new()];

    for _ in 0..MOST_PARTS {
        let Some(head) = exactly::<27>(from, at) else {
            break;
        };

        if &head[..4] != b"OggS" {
            break;
        }

        let count = usize::from(head[26]);
        let Some(lengths) = part(from, at + 27, count as u64) else {
            break;
        };
        let body = at + 27 + count as u64;
        let whole: u64 = lengths.iter().map(|length| u64::from(*length)).sum();
        let of = &head[14..18];

        at = body + whole;

        if *serial.get_or_insert_with(|| of.to_vec()) != of {
            continue;
        }

        let Some(bytes) = part(from, body, whole) else {
            break;
        };
        let mut start = 0;

        for length in lengths {
            let end = start + usize::from(length);

            if let Some(packet) = packets.last_mut()
                && packet.len() < MOST_PACKET
            {
                packet.extend_from_slice(&bytes[start..end]);
            }

            start = end;

            if length < 255 {
                packets.push(Vec::new());
            }
        }

        if packets.len() > 2 {
            break;
        }
    }

    let Some(first) = packets.first() else {
        return;
    };
    let (rate, skipped, comments) = if let Some(told) = first.strip_prefix(b"\x01vorbis") {
        let rate = told
            .get(5..9)
            .and_then(|rate| rate.try_into().ok())
            .map(u32::from_le_bytes);

        (rate.map(u64::from), 0, b"\x03vorbis".as_slice())
    } else if let Some(told) = first.strip_prefix(b"OpusHead") {
        let skipped = told
            .get(2..4)
            .and_then(|skipped| skipped.try_into().ok())
            .map(u16::from_le_bytes);

        (
            Some(48_000),
            skipped.unwrap_or_default(),
            b"OpusTags".as_slice(),
        )
    } else {
        return;
    };

    if let Some(told) = packets
        .get(1)
        .and_then(|second| second.strip_prefix(comments))
    {
        read_comments(told, media);
    }

    let end = up_to(from, size.saturating_sub(END_LOOKED_AT), END_LOOKED_AT);
    let last = serial.and_then(|serial| {
        (0..end.len().saturating_sub(26))
            .rev()
            .find(|at| {
                end.get(*at..at + 4) == Some(b"OggS")
                    && end.get(at + 14..at + 18) == Some(&serial[..])
            })
            .and_then(|at| end.get(at + 6..at + 14))
            .and_then(|heard| heard.try_into().ok())
            .map(u64::from_le_bytes)
    });

    media.length = last
        .filter(|heard| *heard != u64::MAX)
        .zip(rate)
        .and_then(|(heard, rate)| lasting(heard.saturating_sub(u64::from(skipped)), rate));
}

fn is_a_frame([first, second]: [u8; 2]) -> bool {
    first == 0xff && second & 0xe0 == 0xe0 && second & 0x06 != 0 && second & 0x18 != 0x08
}

#[derive(Clone, Copy)]
struct Frame {
    rate: u64,
    bits: u64,
    samples: u64,
    length: u64,
    before_the_count: u64,
}

fn frame_of(head: [u8; 4]) -> Option<Frame> {
    const OF_ONE: [u64; 14] = [
        32, 64, 96, 128, 160, 192, 224, 256, 288, 320, 352, 384, 416, 448,
    ];
    const OF_TWO: [u64; 14] = [
        32, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384,
    ];
    const OF_THREE: [u64; 14] = [
        32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320,
    ];
    const LATER_ONE: [u64; 14] = [
        32, 48, 56, 64, 80, 96, 112, 128, 144, 160, 176, 192, 224, 256,
    ];
    const LATER: [u64; 14] = [8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160];
    const RATES: [u64; 3] = [44_100, 48_000, 32_000];

    is_a_frame([head[0], head[1]]).then_some(())?;

    let version = head[1] >> 3 & 0x3;
    let layer = 4 - (head[1] >> 1 & 0x3);
    let is_first = version == 3;
    let halved = match version {
        3 => 1,
        2 => 2,
        _ => 4,
    };
    let rate = RATES.get(usize::from(head[2] >> 2 & 0x3))? / halved;

    let table = match (is_first, layer) {
        (true, 1) => &OF_ONE,
        (true, 2) => &OF_TWO,
        (true, _) => &OF_THREE,
        (false, 1) => &LATER_ONE,
        (false, _) => &LATER,
    };
    let bits = table.get(usize::from(head[2] >> 4).checked_sub(1)?)? * 1000;
    let padding = u64::from(head[2] >> 1 & 1);
    let is_mono = head[3] >> 6 == 3;
    let samples = match (layer, is_first) {
        (1, _) => 384,
        (2, _) | (_, true) => 1152,
        _ => 576,
    };

    let length = if layer == 1 {
        (12 * bits / rate + padding) * 4
    } else {
        samples / 8 * bits / rate + padding
    };
    let before_the_count = 4 + match (is_first, is_mono) {
        (true, false) => 32,
        (true, true) | (false, false) => 17,
        (false, true) => 9,
    };

    Some(Frame {
        rate,
        bits,
        samples,
        length,
        before_the_count,
    })
}

fn of_an_mp3(from: &mut (impl Read + Seek), size: u64, media: &mut Media) {
    const LOOKED_AT: u64 = 64 << 10;
    const OLD_TAG: u64 = 128;

    let mut begins = 0;

    if let Some(head) = exactly::<10>(from, 0)
        && head.starts_with(b"ID3")
    {
        begins = 10 + unsynced(&head[6..10]);

        if head[5] & 0x10 != 0 {
            begins += 10;
        }

        read_a_tag(from, 0, head, media);
    }

    let bytes = up_to(from, begins, LOOKED_AT);
    let head_at =
        |at: usize| -> Option<Frame> { frame_of(bytes.get(at..at + 4)?.try_into().ok()?) };

    let found = (0..bytes.len()).find_map(|at| {
        let frame = head_at(at)?;
        let next = head_at(at + frame.length as usize)?;

        (next.rate == frame.rate).then_some((at, frame, next))
    });
    let Some((at, frame, next)) = found else {
        return;
    };

    let count_at = at + frame.before_the_count as usize;
    let four = |from: usize| bytes.get(from..from + 4);

    let counted = match four(count_at) {
        Some(b"Xing" | b"Info") => four(count_at + 4)
            .filter(|flags| flags[3] & 1 != 0)
            .and_then(|_| four(count_at + 8)),
        _ => four(at + 36)
            .filter(|mark| *mark == b"VBRI")
            .and_then(|_| four(at + 50)),
    };

    if let Some(frames) = counted.map(big_end) {
        media.length = lasting(frames.saturating_mul(frame.samples), frame.rate);
    } else if next.bits == frame.bits {
        let ends = if exactly::<3>(from, size.saturating_sub(OLD_TAG)) == Some(*b"TAG") {
            size.saturating_sub(OLD_TAG)
        } else {
            size
        };
        let sound = ends.saturating_sub(begins + at as u64);

        media.length = lasting(sound.saturating_mul(8), frame.bits);
    }
}

fn unsynced(bytes: &[u8]) -> u64 {
    bytes
        .iter()
        .fold(0, |number, byte| (number << 7) | u64::from(byte & 0x7f))
}

fn read_a_tag(from: &mut (impl Read + Seek), begins: u64, head: [u8; 10], media: &mut Media) {
    let version = head[3];
    let is_unsynced = head[5] & 0x80 != 0;
    let ends = begins + 10 + unsynced(&head[6..10]);
    let mut at = begins + 10;

    if !(2..=4).contains(&version) {
        return;
    }

    if version > 2
        && head[5] & 0x40 != 0
        && let Some(length) = exactly::<4>(from, at)
    {
        at += if version == 4 {
            unsynced(&length)
        } else {
            big_end(&length) + 4
        };
    }

    let head_length = if version == 2 { 6 } else { 10 };

    for _ in 0..MOST_PARTS {
        if at + head_length > ends {
            return;
        }

        let Some(header) = exactly::<10>(from, at) else {
            return;
        };

        if header[0] == 0 {
            return;
        }

        let length = match version {
            2 => big_end(&header[3..6]),
            3 => big_end(&header[4..8]),
            _ => unsynced(&header[4..8]),
        };
        let name = match &header[..if version == 2 { 3 } else { 4 }] {
            b"TPE1" | b"TP1" => Some("ARTIST"),
            b"TALB" | b"TAL" => Some("ALBUM"),
            _ => None,
        };

        if let Some(name) = name
            && let Some(mut body) = part(from, at + head_length, length)
        {
            if is_unsynced {
                body = without_the_stuffing(&body);
            }

            if let Some(text) = text_of(&body) {
                media.says(name, &text);
            }
        }

        at += head_length + length;
    }
}

fn without_the_stuffing(bytes: &[u8]) -> Vec<u8> {
    let mut plain: Vec<u8> = Vec::with_capacity(bytes.len());

    for byte in bytes {
        if !(*byte == 0 && plain.last() == Some(&0xff)) {
            plain.push(*byte);
        }
    }

    plain
}

fn wide(bytes: &[u8], is_little: bool) -> String {
    let units = bytes.as_chunks::<2>().0.iter().map(|&pair| {
        if is_little {
            u16::from_le_bytes(pair)
        } else {
            u16::from_be_bytes(pair)
        }
    });

    char::decode_utf16(units)
        .map(|letter| letter.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect()
}

fn text_of(body: &[u8]) -> Option<String> {
    let (way, bytes) = body.split_first()?;

    let text = match way {
        0 => bytes.iter().map(|byte| char::from(*byte)).collect(),
        1 => match bytes.split_at_checked(2)? {
            ([0xff, 0xfe], rest) => wide(rest, true),
            ([0xfe, 0xff], rest) => wide(rest, false),
            _ => return None,
        },
        2 => wide(bytes, false),
        3 => String::from_utf8_lossy(bytes).into_owned(),
        _ => return None,
    };

    text.split('\0').next().map(str::to_owned)
}

struct Atom {
    name: [u8; 4],
    body: u64,
    end: u64,
}

fn atoms(from: &mut (impl Read + Seek), mut at: u64, end: u64) -> Vec<Atom> {
    let mut found = Vec::new();

    while found.len() < MOST_PARTS && at.saturating_add(8) <= end {
        let Some([a, b, c, d, name @ ..]) = exactly::<8>(from, at) else {
            break;
        };

        let (mut length, mut head) = (big_end(&[a, b, c, d]), 8);

        if length == 1 {
            let Some(long) = exactly::<8>(from, at + 8) else {
                break;
            };

            (length, head) = (big_end(&long), 16);
        } else if length == 0 {
            length = end - at;
        }

        if length < head || length > end - at {
            break;
        }

        found.push(Atom {
            name,
            body: at + head,
            end: at + length,
        });
        at += length;
    }

    found
}

fn of_an_mp4(from: &mut (impl Read + Seek), size: u64, media: &mut Media) {
    let top = atoms(from, 0, size);
    let Some(film) = top.iter().find(|atom| &atom.name == b"moov") else {
        return;
    };

    for atom in atoms(from, film.body, film.end) {
        match &atom.name {
            b"mvhd" => media.length = length_of(from, &atom),
            b"trak" => read_a_track(from, &atom, media),
            b"udta" => read_who_plays(from, &atom, media),
            _ => {}
        }
    }
}

fn length_of(from: &mut (impl Read + Seek), atom: &Atom) -> Option<Duration> {
    let bytes = up_to(from, atom.body, atom.end.saturating_sub(atom.body).min(32));
    let (in_a_second, units) = if *bytes.first()? == 1 {
        (bytes.get(20..24)?, bytes.get(24..32)?)
    } else {
        (bytes.get(12..16)?, bytes.get(16..20)?)
    };
    let units = big_end(units);

    (units != u64::from(u32::MAX) && units != u64::MAX)
        .then(|| lasting(units, big_end(in_a_second)))?
}

fn read_a_track(from: &mut (impl Read + Seek), track: &Atom, media: &mut Media) {
    let parts = atoms(from, track.body, track.end);
    let Some(inner) = parts.iter().find(|atom| &atom.name == b"mdia") else {
        return;
    };
    let inner = atoms(from, inner.body, inner.end);
    let kind = inner
        .iter()
        .find(|atom| &atom.name == b"hdlr")
        .and_then(|atom| exactly::<4>(from, atom.body + 8));

    match kind.as_ref() {
        Some(b"vide") => {
            let shown = parts.iter().find(|atom| &atom.name == b"tkhd");
            let size = shown
                .and_then(|atom| part(from, atom.body, atom.end.saturating_sub(atom.body)))
                .and_then(|bytes| {
                    let at = if *bytes.first()? == 1 { 88 } else { 76 };
                    let across = big_end(bytes.get(at..at + 2)?);
                    let down = big_end(bytes.get(at + 4..at + 6)?);

                    Some((across as u32, down as u32))
                })
                .filter(|(across, down)| *across > 0 && *down > 0);

            media.size = media.size.or(size);
        }

        Some(b"soun") => {
            let code = inner
                .iter()
                .find(|atom| &atom.name == b"mdhd")
                .and_then(|atom| part(from, atom.body, atom.end.saturating_sub(atom.body)))
                .and_then(|bytes| {
                    let at = if *bytes.first()? == 1 { 32 } else { 20 };
                    let packed = big_end(bytes.get(at..at + 2)?);

                    Some(
                        [10, 5, 0]
                            .map(|shift| char::from(0x60 + (packed >> shift & 0x1f) as u8))
                            .iter()
                            .collect::<String>(),
                    )
                });

            media.sounds_in(code.as_deref().unwrap_or(UNDETERMINED));
        }

        _ => {}
    }
}

fn read_who_plays(from: &mut (impl Read + Seek), told_by_people: &Atom, media: &mut Media) {
    let parts = atoms(from, told_by_people.body, told_by_people.end);
    let Some(meta) = parts.iter().find(|atom| &atom.name == b"meta") else {
        return;
    };
    let is_of_quicktime = exactly::<8>(from, meta.body).is_some_and(|start| &start[4..] == b"hdlr");

    let begins = if is_of_quicktime {
        meta.body
    } else {
        meta.body + 4
    };
    let parts = atoms(from, begins, meta.end);
    let Some(list) = parts.iter().find(|atom| &atom.name == b"ilst") else {
        return;
    };
    let mut of_the_album = None;

    for entry in atoms(from, list.body, list.end) {
        if ![b"\xa9ART", b"\xa9alb", b"aART"].contains(&&entry.name) {
            continue;
        }

        let said = atoms(from, entry.body, entry.end)
            .iter()
            .find(|atom| &atom.name == b"data")
            .and_then(|atom| part(from, atom.body, atom.end - atom.body))
            .and_then(|bytes| {
                let (head, value) = bytes.split_first_chunk::<8>()?;

                match big_end(&head[..4]) {
                    1 => Some(String::from_utf8_lossy(value).into_owned()),
                    2 => Some(wide(value, false)),
                    _ => None,
                }
            });
        let Some(said) = said else {
            continue;
        };

        match &entry.name {
            b"\xa9ART" => media.says("ARTIST", &said),
            b"\xa9alb" => media.says("ALBUM", &said),
            _ => of_the_album = Some(said),
        }
    }

    if let Some(artist) = of_the_album {
        media.says("ARTIST", &artist);
    }
}

fn of_a_wave(from: &mut (impl Read + Seek), size: u64, media: &mut Media) {
    let mut at = 12_u64;
    let mut bytes_in_a_second = 0;
    let mut sound = None;

    for _ in 0..MOST_PARTS {
        let Some([a, b, c, d, e, f, g, h]) = exactly::<8>(from, at) else {
            break;
        };

        let length = u64::from(u32::from_le_bytes([e, f, g, h]));
        let body = at + 8;

        match &[a, b, c, d] {
            b"fmt " => {
                if let Some(rate) = exactly::<4>(from, body + 8) {
                    bytes_in_a_second = u64::from(u32::from_le_bytes(rate));
                }
            }

            b"data" => sound = Some(length.min(size.saturating_sub(body))),

            b"LIST" if exactly::<4>(from, body) == Some(*b"INFO") => {
                read_the_info(from, body + 4, body + length, media);
            }

            b"id3 " | b"ID3 " => {
                if let Some(head) = exactly::<10>(from, body)
                    && head.starts_with(b"ID3")
                {
                    read_a_tag(from, body, head, media);
                }
            }

            _ => {}
        }

        at = body + length + length % 2;
    }

    media.length = sound.and_then(|sound| lasting(sound, bytes_in_a_second));
}

fn read_the_info(from: &mut (impl Read + Seek), mut at: u64, ends: u64, media: &mut Media) {
    for _ in 0..MOST_PARTS {
        if at + 8 > ends {
            return;
        }

        let Some([a, b, c, d, e, f, g, h]) = exactly::<8>(from, at) else {
            return;
        };

        let length = u64::from(u32::from_le_bytes([e, f, g, h]));
        let name = match &[a, b, c, d] {
            b"IART" => Some("ARTIST"),
            b"IPRD" => Some("ALBUM"),
            _ => None,
        };

        if let Some(name) = name
            && let Some(bytes) = part(from, at + 8, length)
        {
            let bytes = bytes.split(|byte| *byte == 0).next().unwrap_or_default();
            let text = std::str::from_utf8(bytes).map_or_else(
                |_| bytes.iter().map(|byte| char::from(*byte)).collect(),
                str::to_owned,
            );

            media.says(name, &text);
        }

        at += 8 + length + length % 2;
    }
}

struct Element {
    id: u64,
    body: u64,
    end: Option<u64>,
}

fn element(from: &mut (impl Read + Seek), at: u64) -> Option<Element> {
    let bytes = up_to(from, at, 16);
    let number = |bytes: &[u8], keeps_the_mark: bool| {
        let first = *bytes.first()?;
        let long = first.leading_zeros() as usize + 1;
        let rest = bytes.get(1..long).filter(|_| long <= 8)?;
        let mask = if keeps_the_mark { 0xff } else { 0xff >> long };

        let value = rest
            .iter()
            .fold(u64::from(first & mask as u8), |value, byte| {
                (value << 8) | u64::from(*byte)
            });

        Some((value, long))
    };

    let (id, id_long) = number(&bytes, true)?;
    let (length, length_long) = number(bytes.get(id_long..)?, false)?;

    let is_unknown = length == (1 << (7 * length_long)) - 1;
    let body = at + (id_long + length_long) as u64;

    Some(Element {
        id,
        body,
        end: (!is_unknown).then(|| body.saturating_add(length)),
    })
}

fn elements(from: &mut (impl Read + Seek), mut at: u64, end: u64) -> Vec<Element> {
    const CLUSTER: u64 = 0x1f43_b675;

    let mut found = Vec::new();

    while found.len() < MOST_PARTS && at < end {
        let Some(one) = element(from, at) else {
            break;
        };

        if one.id == CLUSTER {
            break;
        }

        let next = one.end.filter(|next| *next > at && *next <= end);

        found.push(one);

        let Some(next) = next else {
            break;
        };

        at = next;
    }

    found
}

fn of_a_matroska(from: &mut (impl Read + Seek), size: u64, media: &mut Media) {
    const SEGMENT: u64 = 0x1853_8067;
    const INFO: u64 = 0x1549_a966;
    const TRACKS: u64 = 0x1654_ae6b;
    const SCALE: u64 = 0x002a_d7b1;
    const LENGTH: u64 = 0x4489;
    const TRACK: u64 = 0xae;
    const KIND: u64 = 0x83;
    const LANGUAGE: u64 = 0x0022_b59c;
    const TAGGED_LANGUAGE: u64 = 0x0022_b59d;
    const PICTURE: u64 = 0xe0;
    const ACROSS: u64 = 0xb0;
    const DOWN: u64 = 0xba;

    let segment = element(from, 0)
        .and_then(|head| head.end)
        .and_then(|at| element(from, at))
        .filter(|segment| segment.id == SEGMENT);
    let Some(segment) = segment else {
        return;
    };
    let end = segment.end.map_or(size, |end| end.min(size));
    let inside = |from: &mut _, one: &Element| {
        let end = one.end.map_or(size, |end| end.min(size));

        elements(from, one.body, end)
    };
    let held =
        |from: &mut _, one: &Element| part(from, one.body, one.end?.saturating_sub(one.body));

    for one in elements(from, segment.body, end) {
        if one.id == INFO {
            let mut scale = 1_000_000.0;
            let mut length = None;

            for fact in inside(from, &one) {
                let Some(bytes) = held(from, &fact) else {
                    continue;
                };

                match (fact.id, bytes.len()) {
                    (SCALE, _) => scale = big_end(&bytes) as f64,

                    (LENGTH, 4) => {
                        length = bytes.try_into().ok().map(f32::from_be_bytes).map(f64::from);
                    }

                    (LENGTH, 8) => length = bytes.try_into().ok().map(f64::from_be_bytes),
                    _ => {}
                }
            }

            media.length = length
                .and_then(|length| Duration::try_from_secs_f64(length * scale / 1e9).ok())
                .filter(|length| !length.is_zero());
        }

        if one.id == TRACKS {
            for track in inside(from, &one) {
                if track.id != TRACK {
                    continue;
                }

                let mut kind = 0;
                let mut language = "eng".to_owned();
                let mut tagged = None;
                let mut shown = (None, None);

                for fact in inside(from, &track) {
                    if fact.id == PICTURE {
                        for side in inside(from, &fact) {
                            let length = held(from, &side).map(|bytes| big_end(&bytes) as u32);

                            match side.id {
                                ACROSS => shown.0 = length,
                                DOWN => shown.1 = length,
                                _ => {}
                            }
                        }

                        continue;
                    }

                    if ![KIND, LANGUAGE, TAGGED_LANGUAGE].contains(&fact.id) {
                        continue;
                    }

                    let Some(bytes) = held(from, &fact) else {
                        continue;
                    };
                    let text = || {
                        String::from_utf8_lossy(&bytes)
                            .trim_end_matches('\0')
                            .to_owned()
                    };

                    match fact.id {
                        KIND => kind = big_end(&bytes),
                        LANGUAGE => language = text(),
                        _ => tagged = Some(text()),
                    }
                }

                match (kind, shown) {
                    (1, (Some(across), Some(down))) => {
                        media.size = media.size.or(Some((across, down)));
                    }

                    (2, _) => media.sounds_in(&tagged.unwrap_or(language)),
                    _ => {}
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{io::Cursor, time::Duration};

    use super::{Media, SONGS, found_in, of};

    fn media_in(from: &mut (impl std::io::Read + std::io::Seek), size: u64) -> Media {
        found_in(from, size).named()
    }

    fn told(bytes: &[u8]) -> Media {
        media_in(&mut Cursor::new(bytes), bytes.len() as u64)
    }

    fn atom(name: &[u8], body: &[u8]) -> Vec<u8> {
        let length = (body.len() as u32 + 8).to_be_bytes();

        [&length[..], name, body].concat()
    }

    fn film() -> Vec<u8> {
        let header = |timescale: u32, units: u32| {
            let mut body = vec![0; 100];

            body[12..16].copy_from_slice(&timescale.to_be_bytes());
            body[16..20].copy_from_slice(&units.to_be_bytes());
            body
        };
        let shown = {
            let mut body = vec![0; 84];

            body[76..78].copy_from_slice(&3840_u16.to_be_bytes());
            body[80..82].copy_from_slice(&2160_u16.to_be_bytes());
            body
        };
        let handler = |kind: &[u8]| atom(b"hdlr", &[&[0; 8][..], kind, &[0; 12]].concat());
        let language = |code: &str| {
            let mut body = header(1000, 1);

            let packed = code.bytes().fold(0_u16, |packed, letter| {
                (packed << 5) | u16::from(letter - 0x60)
            });

            body[20..22].copy_from_slice(&packed.to_be_bytes());
            atom(b"mdhd", &body)
        };

        let picture = atom(
            b"trak",
            &[atom(b"tkhd", &shown), atom(b"mdia", &handler(b"vide"))].concat(),
        );
        let sound = |code| {
            atom(
                b"trak",
                &atom(b"mdia", &[language(code), handler(b"soun")].concat()),
            )
        };

        let movie = [
            atom(b"mvhd", &header(600, 600 * 6120)),
            picture,
            sound("eng"),
            sound("deu"),
            sound("und"),
        ]
        .concat();

        [
            atom(b"ftyp", b"isom\0\0\0\0"),
            atom(b"mdat", &[7; 64]),
            atom(b"moov", &movie),
        ]
        .concat()
    }

    fn matroska_part(id: &[u8], body: &[u8]) -> Vec<u8> {
        let length = (body.len() as u64 | 1 << 56).to_be_bytes();

        [id, &length[..], body].concat()
    }

    fn matroska() -> Vec<u8> {
        let information = [
            matroska_part(&[0x2a, 0xd7, 0xb1], &1_000_000_u32.to_be_bytes()),
            matroska_part(&[0x44, 0x89], &6_120_000_f64.to_be_bytes()),
        ]
        .concat();
        let picture = [
            matroska_part(&[0x83], &[1]),
            matroska_part(
                &[0xe0],
                &[
                    matroska_part(&[0xb0], &3840_u16.to_be_bytes()),
                    matroska_part(&[0xba], &2160_u16.to_be_bytes()),
                ]
                .concat(),
            ),
        ]
        .concat();
        let sound = |language: Option<&[u8]>| {
            let mut facts = matroska_part(&[0x83], &[2]);

            if let Some(language) = language {
                facts.extend(matroska_part(&[0x22, 0xb5, 0x9c], language));
            }

            matroska_part(&[0xae], &facts)
        };

        let tracks = [
            matroska_part(&[0xae], &picture),
            sound(None),
            sound(Some(b"ger")),
        ]
        .concat();
        let segment = [
            matroska_part(&[0x15, 0x49, 0xa9, 0x66], &information),
            matroska_part(&[0x16, 0x54, 0xae, 0x6b], &tracks),
            matroska_part(&[0x1f, 0x43, 0xb6, 0x75], &[0; 32]),
        ]
        .concat();

        [
            matroska_part(&[0x1a, 0x45, 0xdf, 0xa3], &[]),
            matroska_part(&[0x18, 0x53, 0x80, 0x67], &segment),
        ]
        .concat()
    }

    fn comments(all: &[&str]) -> Vec<u8> {
        let counted =
            |text: &str| [&(text.len() as u32).to_le_bytes()[..], text.as_bytes()].concat();
        let mut bytes = counted("a writer");

        bytes.extend((all.len() as u32).to_le_bytes());
        bytes.extend(all.iter().flat_map(|comment| counted(comment)));
        bytes
    }

    fn flac() -> Vec<u8> {
        let mut about = [0; 34];
        let packed = (44_100_u64 << 44) | (44_100 * 228);
        let block = |kind: u8, body: &[u8]| {
            let length = (body.len() as u32).to_be_bytes();

            [&[kind], &length[1..], body].concat()
        };

        about[10..18].copy_from_slice(&packed.to_be_bytes());

        [
            b"fLaC".to_vec(),
            block(0, &about),
            block(
                0x84,
                &comments(&["artist=Night Harbour", "ALBUM=Low Tide", "nonsense"]),
            ),
        ]
        .concat()
    }

    fn page(serial: u32, heard: u64, packet: &[u8]) -> Vec<u8> {
        let mut lengths = vec![255; packet.len() / 255];

        lengths.push((packet.len() % 255) as u8);

        [
            b"OggS\0\0".to_vec(),
            heard.to_le_bytes().to_vec(),
            serial.to_le_bytes().to_vec(),
            vec![0; 8],
            vec![lengths.len() as u8],
            lengths,
            packet.to_vec(),
        ]
        .concat()
    }

    fn opus() -> Vec<u8> {
        let mut head = b"OpusHead\x01\x02".to_vec();

        head.extend(312_u16.to_le_bytes());
        head.extend([0; 7]);

        let long_note = format!("COMMENT={}", "x".repeat(600));
        let tags = [
            b"OpusTags".to_vec(),
            comments(&[&long_note, "ARTIST=Night Harbour", "Album=Low Tide"]),
        ]
        .concat();

        [
            page(9, 0, &head),
            page(9, 0, &tags),
            page(9, 312 + 48_000 * 228, &[0; 100]),
        ]
        .concat()
    }

    fn tag_part(name: &[u8], body: &[u8]) -> Vec<u8> {
        let length = (body.len() as u32).to_be_bytes();

        [name, &length, &[0, 0], body].concat()
    }

    fn mp3(frames_said: Option<u32>) -> Vec<u8> {
        let wide: Vec<u8> = "Low Tide"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        let parts = [
            tag_part(b"TPE1", b"\0Night Harbour\0"),
            tag_part(b"TALB", &[&[1, 0xff, 0xfe][..], &wide].concat()),
        ]
        .concat();
        let length = parts.len() as u32;
        let said = [21, 14, 7, 0].map(|shift| (length >> shift & 0x7f) as u8);
        let mut frame = vec![0; 417];

        frame[..4].copy_from_slice(&[0xff, 0xfb, 0x90, 0x00]);

        let mut first = frame.clone();

        if let Some(count) = frames_said {
            first[36..40].copy_from_slice(b"Xing");
            first[43] = 1;
            first[44..48].copy_from_slice(&count.to_be_bytes());
        }

        [
            b"ID3\x03\0\0".to_vec(),
            said.to_vec(),
            parts,
            first,
            frame.repeat(99),
        ]
        .concat()
    }

    fn entry(name: &[u8], way: u32, value: &[u8]) -> Vec<u8> {
        let data = [&way.to_be_bytes()[..], &[0; 4], value].concat();

        atom(name, &atom(b"data", &data))
    }

    fn song_in_an_mp4(entries: &[Vec<u8>], is_of_quicktime: bool) -> Vec<u8> {
        let mut header = vec![0; 100];

        header[12..16].copy_from_slice(&600_u32.to_be_bytes());
        header[16..20].copy_from_slice(&(600_u32 * 228).to_be_bytes());

        let version: &[u8] = if is_of_quicktime { &[] } else { &[0; 4] };
        let meta = [
            version,
            &atom(b"hdlr", &[0; 24]),
            &atom(b"ilst", &entries.concat()),
        ]
        .concat();
        let movie = [atom(b"mvhd", &header), atom(b"udta", &atom(b"meta", &meta))].concat();

        [atom(b"ftyp", b"M4A \0\0\0\0"), atom(b"moov", &movie)].concat()
    }

    fn chunk(name: &[u8], body: &[u8]) -> Vec<u8> {
        let padding = vec![0; body.len() % 2];

        [name, &(body.len() as u32).to_le_bytes(), body, &padding].concat()
    }

    fn wave(parts: &[Vec<u8>]) -> Vec<u8> {
        let rate = 8000_u32.to_le_bytes();
        let format = [&[1, 0, 1, 0][..], &rate, &rate].concat();
        let body = [
            b"WAVE".to_vec(),
            chunk(b"fmt ", &format),
            chunk(b"data", &[128; 24_000]),
            parts.concat(),
        ]
        .concat();

        chunk(b"RIFF", &body)
    }

    fn told_by_info() -> Vec<u8> {
        let info = [
            b"INFO".to_vec(),
            chunk(b"INAM", b"A song\0"),
            chunk(b"IART", b"Night Harbour\0"),
            chunk(b"IPRD", b"Low Tide\0"),
        ]
        .concat();

        wave(&[chunk(b"LIST", &info)])
    }

    fn told_by_a_tag() -> Vec<u8> {
        let parts = [
            tag_part(b"TPE1", b"\0Night Harbour"),
            tag_part(b"TALB", b"\0Low Tide"),
        ]
        .concat();
        let said = [21, 14, 7, 0].map(|shift| (parts.len() >> shift & 0x7f) as u8);

        let tag = [b"ID3\x03\0\0".to_vec(), said.to_vec(), parts].concat();

        wave(&[chunk(b"id3 ", &tag)])
    }

    #[test]
    fn what_is_told_of_a_song_is_read_by_who_may_open_nothing() {
        let bytes = film();
        let path = std::env::temp_dir().join(format!("vde-files-song-{}", std::process::id()));

        std::fs::write(&path, &bytes).unwrap();

        let file = std::fs::File::open(&path).unwrap();
        let told_apart =
            vde_apart::read_shut_in(&SONGS, file, &(bytes.len() as u64).to_ne_bytes()).unwrap();
        let apart: Media = postcard::from_bytes(&told_apart.concat()).unwrap();

        assert_eq!(apart.named(), told(&bytes));
        assert_eq!(of(&path), Some(told(&bytes)));

        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn a_song_in_an_mp4_tells_who_plays_it_in_either_way_of_writing_that() {
        let wide: Vec<u8> = "Low Tide"
            .encode_utf16()
            .flat_map(u16::to_be_bytes)
            .collect();
        let entries = [
            entry(b"aART", 1, b"Various"),
            entry(b"\xa9ART", 1, b"Night Harbour"),
            entry(b"\xa9alb", 2, &wide),
            entry(b"covr", 13, &[0xff; 32]),
        ];

        for is_of_quicktime in [false, true] {
            let media = told(&song_in_an_mp4(&entries, is_of_quicktime));

            assert_eq!(media.artist.as_deref(), Some("Night Harbour"));
            assert_eq!(media.album.as_deref(), Some("Low Tide"));
            assert_eq!(media.length, Some(Duration::from_secs(228)));
        }

        let of_the_album_alone = told(&song_in_an_mp4(&entries[..1], false));

        assert_eq!(of_the_album_alone.artist.as_deref(), Some("Various"));
    }

    #[test]
    fn a_song_in_a_wav_tells_who_plays_it_and_how_long() {
        for bytes in [told_by_info(), told_by_a_tag()] {
            let media = told(&bytes);

            assert_eq!(media.artist.as_deref(), Some("Night Harbour"));
            assert_eq!(media.album.as_deref(), Some("Low Tide"));
            assert_eq!(media.length, Some(Duration::from_secs(3)));
        }
    }

    fn all() -> [Vec<u8>; 9] {
        [
            song_in_an_mp4(&[entry(b"\xa9ART", 1, b"Night Harbour")], false),
            told_by_info(),
            told_by_a_tag(),
            film(),
            matroska(),
            flac(),
            opus(),
            mp3(Some(8729)),
            mp3(None),
        ]
    }

    #[test]
    fn a_film_tells_how_long_and_large_it_is_and_what_is_spoken() {
        for bytes in [film(), matroska()] {
            let media = told(&bytes);

            assert_eq!(media.length, Some(Duration::from_secs(6120)));
            assert_eq!(media.size, Some((3840, 2160)));
            assert_eq!(media.sound, ["English", "German"]);
        }
    }

    #[test]
    fn music_tells_who_plays_from_which_album_and_how_long() {
        for bytes in [flac(), opus(), mp3(Some(8729))] {
            let media = told(&bytes);

            assert_eq!(media.artist.as_deref(), Some("Night Harbour"));
            assert_eq!(media.album.as_deref(), Some("Low Tide"));
            assert_eq!(media.length.map(|length| length.as_secs()), Some(228));
        }
    }

    #[test]
    fn a_song_of_one_speed_that_does_not_count_its_frames_is_measured_by_its_size() {
        let media = told(&mp3(None));

        assert_eq!(media.length, Some(Duration::from_micros(2_606_250)));
    }

    #[test]
    fn a_file_that_is_cut_off_anywhere_is_read_without_a_fault() {
        for whole in all() {
            for length in (0..whole.len()).step_by(7).chain(0..64) {
                told(&whole[..length.min(whole.len())]);
            }
        }
    }

    #[test]
    fn a_file_with_any_byte_spoilt_is_read_without_a_fault() {
        for whole in all() {
            for place in 0..whole.len().min(1200) {
                for spoilt in [0x00, 0x01, 0x80, 0xff] {
                    let mut bytes = whole.clone();

                    bytes[place] = spoilt;
                    told(&bytes);
                }
            }
        }
    }

    #[test]
    fn lengths_that_lead_nowhere_end_the_reading() {
        let endless = [
            atom(b"ftyp", b"isom"),
            [&[0, 0, 0, 1][..], b"moov", &[0xff; 8]].concat(),
        ]
        .concat();
        let nothing = [
            atom(b"ftyp", b"isom"),
            [&[0, 0, 0, 3][..], b"moov"].concat(),
        ]
        .concat();
        let unknown = [
            matroska_part(&[0x1a, 0x45, 0xdf, 0xa3], &[]),
            vec![0x18, 0x53, 0x80, 0x67, 0xff],
            vec![0x00; 64],
        ]
        .concat();

        for bytes in [endless, nothing, unknown, b"fLaC\x7f\xff\xff\xff".to_vec()] {
            assert_eq!(told(&bytes), Media::default());
        }
    }
}
