use std::{
    io::{Read, Seek, SeekFrom},
    ops::ControlFlow,
    path::Path,
};

use crate::{error::Result, outside, raw, turn::Turn};

pub(crate) const EXIF: &[u8] = b"Exif\0\0";
const MOST_PARTS: usize = 1024;
const MOST_EXIF: u64 = 256 << 10;
const MOST_TAGS: u16 = 512;
pub(crate) const MOST_LETTERS: usize = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Taken {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shot {
    pub size: Option<(u32, u32)>,
    pub make: Option<String>,
    pub model: Option<String>,
    pub lens: Option<String>,
    pub exposure: Option<(u32, u32)>,
    pub f_number: Option<(u32, u32)>,
    pub iso: Option<u32>,
    pub taken: Option<Taken>,
    pub(crate) turn: Turn,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ExifColours {
    Srgb,
    AdobeRgb,
}

#[derive(Clone, Copy)]
pub(crate) struct Tiff<'a> {
    bytes: &'a [u8],
    is_little: bool,
}

#[derive(Clone, Copy)]
pub(crate) struct Tag {
    pub(crate) number: u16,
    pub(crate) kind: u16,
    pub(crate) count: u32,
    value: [u8; 4],
}

impl ExifColours {
    pub(crate) const SPACE: u16 = 0xa001;
    pub(crate) const INTEROPERABILITY: u16 = 0xa005;
    pub(crate) const INDEX: u16 = 0x0001;
    pub(crate) const OF_ADOBE_RGB: &[u8] = b"R03\0";

    pub(crate) fn said(space: Option<u32>, is_of_the_option_for_adobe_rgb: bool) -> Option<Self> {
        const SRGB: u32 = 1;
        const ADOBE_RGB: u32 = 2;

        match space {
            Some(ADOBE_RGB) => Some(Self::AdobeRgb),
            Some(SRGB) => Some(Self::Srgb),
            _ => is_of_the_option_for_adobe_rgb.then_some(Self::AdobeRgb),
        }
    }

    pub(crate) fn of(exif: &[u8]) -> Option<Self> {
        const MORE: u16 = 0x8769;

        let (tiff, first) = Tiff::of(exif.strip_prefix(EXIF).unwrap_or(exif))?;

        let find = |tags: Vec<Tag>, number| tags.into_iter().find(|tag| tag.number == number);
        let more = find(tiff.tags(first), MORE).and_then(|tag| tiff.whole(&tag))?;

        let space = find(tiff.tags(more), Self::SPACE).and_then(|tag| tiff.whole(&tag));

        let is_of_the_option = find(tiff.tags(more), Self::INTEROPERABILITY)
            .and_then(|tag| tiff.whole(&tag))
            .and_then(|at| find(tiff.tags(at), Self::INDEX))
            .is_some_and(|tag| tiff.raw(&tag) == Some(Self::OF_ADOBE_RGB));

        Self::said(space, is_of_the_option)
    }
}

impl Shot {
    pub fn camera(&self) -> Option<String> {
        match (&self.make, &self.model) {
            (Some(make), Some(model)) => {
                let first = make.split_whitespace().next().unwrap_or_default();

                let is_named = model
                    .get(..first.len())
                    .is_some_and(|start| start.eq_ignore_ascii_case(first));

                Some(if is_named {
                    model.clone()
                } else {
                    format!("{make} {model}")
                })
            }

            (make, model) => model.clone().or_else(|| make.clone()),
        }
    }

    pub(crate) fn read_exif(&mut self, bytes: &[u8]) {
        const ORIENTATION: u16 = 0x0112;
        const MORE: u16 = 0x8769;

        let bytes = bytes.strip_prefix(EXIF).unwrap_or(bytes);

        let Some((tiff, first)) = Tiff::of(bytes) else {
            return;
        };

        let main = tiff.tags(first);
        let find = |number| main.iter().find(|tag| tag.number == number).copied();

        let more = find(MORE)
            .and_then(|tag| tiff.whole(&tag))
            .map(|at| tiff.tags(at))
            .unwrap_or_default();

        self.read_tags(tiff, &main, &more, |tag, length| {
            tiff.value(tag, length).map(<[u8]>::to_vec)
        });
        self.turn = find(ORIENTATION)
            .and_then(|tag| tiff.whole(&tag))
            .map(Turn::of)
            .unwrap_or_default();
    }

    pub(crate) fn read_tags(
        &mut self,
        order: Tiff<'_>,
        main: &[Tag],
        more: &[Tag],
        mut value: impl FnMut(&Tag, usize) -> Option<Vec<u8>>,
    ) {
        const MAKE: u16 = 0x010f;
        const MODEL: u16 = 0x0110;
        const CHANGED: u16 = 0x0132;
        const EXPOSURE: u16 = 0x829a;
        const F_NUMBER: u16 = 0x829d;
        const ISO: u16 = 0x8827;
        const TAKEN: u16 = 0x9003;
        const LENS: u16 = 0xa434;
        const ASCII: u16 = 2;
        const RATIONAL: u16 = 5;

        let find = |tags: &[Tag], number| tags.iter().find(|tag| tag.number == number).copied();
        let mut text = |tags: &[Tag], number| {
            let tag = find(tags, number).filter(|tag| tag.kind == ASCII)?;
            let length = (tag.count as usize).min(MOST_LETTERS);

            text_of(&value(&tag, length)?)
        };

        let make = text(main, MAKE);
        let model = text(main, MODEL);
        let lens = text(more, LENS);
        let changed = text(main, CHANGED);
        let taken = text(more, TAKEN);

        let mut part = |number| {
            let tag = find(more, number).filter(|tag| tag.kind == RATIONAL && tag.count > 0)?;
            let bytes = value(&tag, 8)?;
            let read = Tiff::ordered(&bytes, order.is_little);
            let (top, bottom) = (read.long(0)?, read.long(4)?);

            (top > 0 && bottom > 0).then_some((top, bottom))
        };

        let exposure = part(EXPOSURE);
        let f_number = part(F_NUMBER);
        let iso = find(more, ISO).and_then(|tag| order.whole(&tag));

        self.make = make.or(self.make.take());
        self.model = model.or(self.model.take());
        self.lens = lens.or(self.lens.take());
        self.exposure = exposure.or(self.exposure);
        self.f_number = f_number.or(self.f_number);
        self.iso = iso.or(self.iso);
        self.taken = taken
            .and_then(|taken| Taken::of(&taken))
            .or(self.taken)
            .or_else(|| changed.and_then(|changed| Taken::of(&changed)));
    }

    pub(crate) fn filled_from(self, other: Self) -> Self {
        Self {
            make: self.make.or(other.make),
            model: self.model.or(other.model),
            lens: self.lens.or(other.lens),
            exposure: self.exposure.or(other.exposure),
            f_number: self.f_number.or(other.f_number),
            iso: self.iso.or(other.iso),
            taken: self.taken.or(other.taken),
            ..self
        }
    }

    fn settled(mut self) -> Self {
        self.size = self
            .size
            .filter(|(width, height)| *width > 0 && *height > 0)
            .map(|(width, height)| {
                if self.turn.swaps_sides {
                    (height, width)
                } else {
                    (width, height)
                }
            });
        self
    }
}

impl Taken {
    fn of(text: &str) -> Option<Self> {
        let number = |from: usize, to: usize| {
            let part = text.get(from..to)?;

            part.bytes()
                .all(|byte| byte.is_ascii_digit())
                .then(|| part.parse::<u16>().ok())?
        };
        let small = |from, to| number(from, to).and_then(|number| u8::try_from(number).ok());

        let taken = Self {
            year: number(0, 4)?,
            month: small(5, 7)?,
            day: small(8, 10)?,
            hour: small(11, 13)?,
            minute: small(14, 16)?,
        };
        let is_a_time = (1..=12).contains(&taken.month)
            && (1..=31).contains(&taken.day)
            && taken.year > 0
            && taken.hour < 24
            && taken.minute < 60;

        is_a_time.then_some(taken)
    }
}

impl<'a> Tiff<'a> {
    pub(crate) fn of(bytes: &'a [u8]) -> Option<(Self, u32)> {
        let is_little = match bytes.get(..2)? {
            b"II" => true,
            b"MM" => false,
            _ => return None,
        };
        let tiff = Self { bytes, is_little };

        (tiff.short(2)? == 42).then_some(())?;
        Some((tiff, tiff.long(4)?))
    }

    pub(crate) fn ordered(bytes: &'a [u8], is_little: bool) -> Self {
        Self { bytes, is_little }
    }

    fn at<const N: usize>(&self, at: usize) -> Option<[u8; N]> {
        self.bytes.get(at..at.checked_add(N)?)?.try_into().ok()
    }

    pub(crate) fn short_bytes(&self, value: u16) -> [u8; 2] {
        if self.is_little {
            value.to_le_bytes()
        } else {
            value.to_be_bytes()
        }
    }

    pub(crate) fn long_bytes(&self, value: u32) -> [u8; 4] {
        if self.is_little {
            value.to_le_bytes()
        } else {
            value.to_be_bytes()
        }
    }

    pub(crate) fn short(&self, at: usize) -> Option<u16> {
        let bytes = self.at(at)?;

        Some(if self.is_little {
            u16::from_le_bytes(bytes)
        } else {
            u16::from_be_bytes(bytes)
        })
    }

    pub(crate) fn long(&self, at: usize) -> Option<u32> {
        let bytes = self.at(at)?;

        Some(if self.is_little {
            u32::from_le_bytes(bytes)
        } else {
            u32::from_be_bytes(bytes)
        })
    }

    pub(crate) fn after(&self, at: u32) -> Option<u32> {
        let at = at as usize;
        let count = usize::from(self.short(at)?);

        self.long(at.checked_add(2 + count * 12)?)
            .filter(|next| *next > 0)
    }

    pub(crate) fn tags(&self, at: u32) -> Vec<Tag> {
        const EACH: usize = 12;

        let at = at as usize;
        let count = self.short(at).unwrap_or_default().min(MOST_TAGS);

        (0..usize::from(count))
            .map_while(|place| {
                let start = at.checked_add(2 + place * EACH)?;

                Some(Tag {
                    number: self.short(start)?,
                    kind: self.short(start.checked_add(2)?)?,
                    count: self.long(start.checked_add(4)?)?,
                    value: self.at(start.checked_add(8)?)?,
                })
            })
            .collect()
    }

    pub(crate) fn value_at(&self, tag: &Tag) -> Option<usize> {
        let at = Tiff {
            bytes: &tag.value,
            ..*self
        }
        .long(0)?;

        Some(at as usize)
    }

    pub(crate) fn whole(&self, tag: &Tag) -> Option<u32> {
        const SHORT: u16 = 3;
        const LONG: u16 = 4;

        let value = Tiff {
            bytes: &tag.value,
            ..*self
        };

        match tag.kind {
            SHORT => value.short(0).map(u32::from),
            LONG => value.long(0),
            _ => None,
        }
    }

    pub(crate) fn raw<'b>(&'b self, tag: &'b Tag) -> Option<&'b [u8]> {
        const MOST: usize = 1024;

        let each = match tag.kind {
            1 | 2 | 6 | 7 => 1,
            3 | 8 => 2,
            4 | 9 | 11 => 4,
            5 | 10 | 12 => 8,
            _ => return None,
        };
        let length = (tag.count as usize).checked_mul(each)?;

        if length <= tag.value.len() {
            return tag.value.get(..length);
        }

        let at = self.value_at(tag)?;

        self.bytes
            .get(at..at.checked_add(length)?)
            .filter(|_| length <= MOST)
    }

    pub(crate) fn value<'b>(&'b self, tag: &'b Tag, length: usize) -> Option<&'b [u8]> {
        if tag.count as usize <= tag.value.len() && length <= tag.count as usize {
            return self.raw(tag).and_then(|held| held.get(..length));
        }

        let at = self.value_at(tag)?;

        self.bytes.get(at..at.checked_add(length)?)
    }
}

pub fn shot(path: &Path) -> Result<Shot> {
    outside::told(path)
}

pub fn shot_in(from: &mut (impl Read + Seek)) -> Shot {
    let mut shot = Shot::default();

    let Some(start) = exactly::<12>(from, 0) else {
        return shot;
    };

    if let Some(told) = raw::told_in(from) {
        shot = told;
    } else if start.starts_with(b"\xff\xd8") {
        of_a_jpeg(from, &mut shot);
    } else if start.starts_with(b"\x89PNG\r\n\x1a\n") {
        of_a_png(from, &mut shot);
    } else if start.starts_with(b"RIFF") && start.ends_with(b"WEBP") {
        of_a_webp(from, &mut shot);
    } else if start.starts_with(b"GIF87a") || start.starts_with(b"GIF89a") {
        shot.size = Some((
            u32::from(u16::from_le_bytes([start[6], start[7]])),
            u32::from(u16::from_le_bytes([start[8], start[9]])),
        ));
    }

    shot.settled()
}

fn text_of(bytes: &[u8]) -> Option<String> {
    let bytes = bytes.split(|byte| *byte == 0).next()?;
    let text: String = String::from_utf8_lossy(bytes)
        .chars()
        .filter(|letter| !letter.is_control())
        .collect();
    let text = text.trim();

    (!text.is_empty()).then(|| text.to_owned())
}

pub(crate) fn exactly<const N: usize>(from: &mut (impl Read + Seek), at: u64) -> Option<[u8; N]> {
    let mut bytes = [0; N];

    from.seek(SeekFrom::Start(at)).ok()?;
    from.read_exact(&mut bytes).ok()?;
    Some(bytes)
}

pub(crate) fn whole_part(from: &mut (impl Read + Seek), at: u64, length: u64) -> Option<Vec<u8>> {
    (length <= MOST_EXIF).then_some(())?;

    let mut bytes = Vec::new();

    from.seek(SeekFrom::Start(at)).ok()?;
    from.take(length).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 == length).then_some(bytes)
}

pub(crate) fn walk_a_jpeg<R: Read + Seek>(
    from: &mut R,
    mut met: impl FnMut(&mut R, u8, u64, u64) -> ControlFlow<()>,
) {
    const PICTURE_BEGINS: u8 = 0xda;
    const PICTURE_ENDS: u8 = 0xd9;

    let mut at = 2_u64;

    for _ in 0..MOST_PARTS {
        let Some([mark, kind, high, low]) = exactly::<4>(from, at) else {
            return;
        };

        if mark != 0xff || kind == PICTURE_BEGINS || kind == PICTURE_ENDS {
            return;
        }

        if kind == 0xff {
            at += 1;
            continue;
        }

        let length = u64::from(u16::from_be_bytes([high, low]));

        if length < 2 || met(from, kind, at + 4, length - 2).is_break() {
            return;
        }

        at += 2 + length;
    }
}

pub(crate) const fn is_a_frame(kind: u8) -> bool {
    matches!(kind, 0xc0..=0xcf) && !matches!(kind, 0xc4 | 0xc8 | 0xcc)
}

pub(crate) fn frame_size(from: &mut (impl Read + Seek), at: u64) -> Option<(u32, u32)> {
    let [_, a, b, c, d] = exactly::<5>(from, at)?;

    Some((
        u32::from(u16::from_be_bytes([c, d])),
        u32::from(u16::from_be_bytes([a, b])),
    ))
}

pub(crate) fn of_a_jpeg(from: &mut (impl Read + Seek), shot: &mut Shot) {
    const EXIF_HOLDER: u8 = 0xe1;

    let mut has_exif = false;

    walk_a_jpeg(from, |from, kind, at, length| {
        let is_a_frame = is_a_frame(kind);

        if is_a_frame && let Some(size) = frame_size(from, at) {
            shot.size = Some(size);
        }

        if kind == EXIF_HOLDER
            && !has_exif
            && let Some(bytes) = whole_part(from, at, length)
            && bytes.starts_with(EXIF)
        {
            has_exif = true;
            shot.read_exif(&bytes);
        }

        if is_a_frame && has_exif {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    });
}

fn of_a_png(from: &mut (impl Read + Seek), shot: &mut Shot) {
    let mut at = 8_u64;

    for _ in 0..MOST_PARTS {
        let Some([a, b, c, d, kind @ ..]) = exactly::<8>(from, at) else {
            return;
        };

        let length = u64::from(u32::from_be_bytes([a, b, c, d]));

        match &kind {
            b"IHDR" => {
                if let Some([a, b, c, d, e, f, g, h]) = exactly::<8>(from, at + 8) {
                    shot.size = Some((
                        u32::from_be_bytes([a, b, c, d]),
                        u32::from_be_bytes([e, f, g, h]),
                    ));
                }
            }

            b"eXIf" => {
                if let Some(bytes) = whole_part(from, at + 8, length) {
                    shot.read_exif(&bytes);
                }
            }

            b"IEND" => return,
            _ => {}
        }

        at += 12 + length;
    }
}

fn of_a_webp(from: &mut (impl Read + Seek), shot: &mut Shot) {
    let mut at = 12_u64;

    for _ in 0..MOST_PARTS {
        let Some([a, b, c, d, e, f, g, h]) = exactly::<8>(from, at) else {
            return;
        };

        let length = u64::from(u32::from_le_bytes([e, f, g, h]));
        let body = at + 8;

        match &[a, b, c, d] {
            b"VP8X" => {
                if let Some([_, _, _, _, a, b, c, d, e, f]) = exactly::<10>(from, body) {
                    shot.size = Some((
                        u32::from_le_bytes([a, b, c, 0]) + 1,
                        u32::from_le_bytes([d, e, f, 0]) + 1,
                    ));
                }
            }

            b"VP8 " if shot.size.is_none() => {
                if let Some([_, _, _, 0x9d, 0x01, 0x2a, a, b, c, d]) = exactly::<10>(from, body) {
                    shot.size = Some((
                        u32::from(u16::from_le_bytes([a, b]) & 0x3fff),
                        u32::from(u16::from_le_bytes([c, d]) & 0x3fff),
                    ));
                }
            }

            b"VP8L" if shot.size.is_none() => {
                if let Some([0x2f, a, b, c, d]) = exactly::<5>(from, body) {
                    let packed = u32::from_le_bytes([a, b, c, d]);

                    shot.size = Some(((packed & 0x3fff) + 1, ((packed >> 14) & 0x3fff) + 1));
                }
            }

            b"EXIF" => {
                if let Some(bytes) = whole_part(from, body, length) {
                    shot.read_exif(&bytes);
                }
            }

            _ => {}
        }

        at = body + length + length % 2;
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::{Shot, Taken, shot_in};

    struct Exif {
        is_little: bool,
    }

    impl Exif {
        fn short(&self, value: u16) -> [u8; 2] {
            if self.is_little {
                value.to_le_bytes()
            } else {
                value.to_be_bytes()
            }
        }

        fn long(&self, value: u32) -> [u8; 4] {
            if self.is_little {
                value.to_le_bytes()
            } else {
                value.to_be_bytes()
            }
        }

        fn directory(&self, at: u32, tags: &[(u16, u16, u32, Vec<u8>)]) -> Vec<u8> {
            let mut directory = self.short(tags.len() as u16).to_vec();
            let mut beyond: Vec<u8> = Vec::new();
            let after = at + 2 + 12 * tags.len() as u32 + 4;

            for (number, kind, count, value) in tags {
                directory.extend(self.short(*number));
                directory.extend(self.short(*kind));
                directory.extend(self.long(*count));

                if value.len() <= 4 {
                    let mut within = value.clone();

                    within.resize(4, 0);
                    directory.extend(within);
                } else {
                    directory.extend(self.long(after + beyond.len() as u32));
                    beyond.extend(value);
                }
            }

            directory.extend(self.long(0));
            directory.extend(beyond);
            directory
        }

        fn written(&self) -> Vec<u8> {
            let ascii = |number, text: &str| {
                (
                    number,
                    2,
                    text.len() as u32 + 1,
                    [text, "\0"].concat().into(),
                )
            };
            let part =
                |number, top, bottom| (number, 5, 1, [self.long(top), self.long(bottom)].concat());
            let pointing = |at: u32| {
                [
                    ascii(0x010f, "Canon"),
                    ascii(0x0110, "Canon EOS R6"),
                    (0x0112, 3, 1, self.short(6).to_vec()),
                    (0x8769, 4, 1, self.long(at).to_vec()),
                ]
            };
            let main_length = self.directory(8, &pointing(0)).len() as u32;

            let more = self.directory(
                8 + main_length,
                &[
                    part(0x829a, 1, 500),
                    part(0x829d, 8, 1),
                    (0x8827, 3, 1, self.short(100).to_vec()),
                    ascii(0x9003, "2026:08:12 19:42:07"),
                    ascii(0xa434, "RF 24-105 mm"),
                ],
            );

            let order: &[u8] = if self.is_little { b"II" } else { b"MM" };

            [
                order,
                &self.short(42),
                &self.long(8),
                &self.directory(8, &pointing(8 + main_length)),
                &more,
            ]
            .concat()
        }
    }

    fn told(bytes: &[u8]) -> Shot {
        shot_in(&mut Cursor::new(bytes))
    }

    fn segment(kind: u8, body: &[u8]) -> Vec<u8> {
        let length = (body.len() as u16 + 2).to_be_bytes();

        [&[0xff, kind], &length[..], body].concat()
    }

    fn jpeg(exif: &[u8]) -> Vec<u8> {
        [
            vec![0xff, 0xd8],
            segment(0xe0, b"JFIF\0"),
            segment(0xe1, &[b"Exif\0\0", exif].concat()),
            segment(0xc0, &[8, 0x0f, 0xa0, 0x17, 0x70, 3]),
            segment(0xda, &[0; 4]),
        ]
        .concat()
    }

    fn chunk(kind: &[u8], body: &[u8]) -> Vec<u8> {
        let length = (body.len() as u32).to_be_bytes();

        [&length[..], kind, body, &[0; 4]].concat()
    }

    fn png(exif: &[u8]) -> Vec<u8> {
        let header = [640_u32.to_be_bytes(), 480_u32.to_be_bytes()].concat();

        [
            b"\x89PNG\r\n\x1a\n".to_vec(),
            chunk(b"IHDR", &header),
            chunk(b"IDAT", &[1, 2, 3]),
            chunk(b"eXIf", exif),
            chunk(b"IEND", &[]),
        ]
        .concat()
    }

    fn riff_part(kind: &[u8], body: &[u8]) -> Vec<u8> {
        let length = (body.len() as u32).to_le_bytes();
        let padding = vec![0; body.len() % 2];

        [kind, &length, body, &padding].concat()
    }

    fn webp(exif: &[u8]) -> Vec<u8> {
        let parts = [
            riff_part(b"VP8X", &[8, 0, 0, 0, 0x7f, 0x02, 0, 0xdf, 0x01, 0]),
            riff_part(b"VP8 ", &[1, 2, 3]),
            riff_part(b"EXIF", exif),
        ]
        .concat();
        let length = (parts.len() as u32 + 4).to_le_bytes();

        [&b"RIFF"[..], &length, b"WEBP", &parts].concat()
    }

    #[test]
    fn what_a_camera_wrote_is_read_from_each_kind_of_picture_in_either_order_of_bytes() {
        for is_little in [true, false] {
            let exif = Exif { is_little }.written();

            for (bytes, size) in [
                (jpeg(&exif), (4000, 6000)),
                (png(&exif), (480, 640)),
                (webp(&exif), (480, 640)),
            ] {
                let shot = told(&bytes);

                assert_eq!(shot.size, Some(size));
                assert_eq!(shot.camera().as_deref(), Some("Canon EOS R6"));
                assert_eq!(shot.lens.as_deref(), Some("RF 24-105 mm"));
                assert_eq!(shot.exposure, Some((1, 500)));
                assert_eq!(shot.f_number, Some((8, 1)));
                assert_eq!(shot.iso, Some(100));
                assert_eq!(
                    shot.taken,
                    Some(Taken {
                        year: 2026,
                        month: 8,
                        day: 12,
                        hour: 19,
                        minute: 42
                    })
                );
            }
        }
    }

    #[test]
    fn a_maker_is_named_beside_a_model_that_does_not_name_it() {
        let shot = |make: &str, model: &str| Shot {
            make: Some(make.to_owned()),
            model: Some(model.to_owned()),
            ..Shot::default()
        };

        assert_eq!(
            shot("Apple", "iPhone 15").camera().as_deref(),
            Some("Apple iPhone 15")
        );
        assert_eq!(
            shot("NIKON CORPORATION", "NIKON Z 6").camera().as_deref(),
            Some("NIKON Z 6")
        );
    }

    #[test]
    fn a_picture_that_is_cut_off_anywhere_tells_what_it_got_to_and_no_more() {
        let exif = Exif { is_little: true }.written();

        for whole in [jpeg(&exif), png(&exif), webp(&exif)] {
            for length in 0..whole.len() {
                told(&whole[..length]);
            }
        }
    }

    #[test]
    fn a_picture_with_any_byte_spoilt_is_read_without_a_fault() {
        let exif = Exif { is_little: true }.written();

        for whole in [jpeg(&exif), png(&exif), webp(&exif)] {
            for place in 0..whole.len() {
                for spoilt in [0x00, 0x7f, 0x80, 0xff] {
                    let mut bytes = whole.clone();

                    bytes[place] = spoilt;
                    told(&bytes);
                }
            }
        }
    }

    #[test]
    fn places_and_counts_that_lead_nowhere_are_passed_over() {
        let far = [&b"II"[..], &42_u16.to_le_bytes(), &u32::MAX.to_le_bytes()].concat();
        let huge = [
            &b"II"[..],
            &42_u16.to_le_bytes(),
            &8_u32.to_le_bytes(),
            &u16::MAX.to_le_bytes(),
            &0x010f_u16.to_le_bytes(),
            &2_u16.to_le_bytes(),
            &u32::MAX.to_le_bytes(),
            &u32::MAX.to_le_bytes(),
        ]
        .concat();
        let endless = [vec![0xff, 0xd8], vec![0xff; 4096]].concat();

        assert_eq!(told(&jpeg(&far)).make, None);
        assert_eq!(told(&jpeg(&huge)).make, None);
        assert_eq!(told(&endless), Shot::default());
        assert_eq!(told(b"not a picture at all"), Shot::default());
    }

    #[test]
    fn a_time_that_is_none_is_not_told() {
        for text in ["0000:00:00 00:00:00", "2026:13:01 10:00:00", "today", ""] {
            assert_eq!(Taken::of(text), None, "{text}");
        }
    }
}
