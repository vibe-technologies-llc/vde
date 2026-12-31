use std::io::{self, Read, Seek, SeekFrom};

use vde_core::{Pixels, Size};

use crate::{
    preview::{Head, Small, Stored, fitting, head_of, shrunk},
    read::{Unsaid, jpeg_size, of_a_jpeg},
    shot::{self, ExifColours, Shot, Tag, Tiff, exactly},
    turn::Turn,
};

pub(crate) const MOST_CARRIED: u64 = 64 << 20;
const MOST_DIRECTORIES: usize = 64;
const MOST_TAGS: u16 = 512;
const ORIENTATION: u16 = 0x0112;
const PICTURE_AT: u16 = 0x0201;
const PICTURE_LENGTH: u16 = 0x0202;
const RAF: &[u8] = b"FUJIFILMCCD-RAW ";
const CR3: &[u8] = b"ftypcrx ";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Place {
    pub(crate) at: u64,
    pub(crate) length: u64,
    pub(crate) turn: Turn,
    pub(crate) colours: Option<ExifColours>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Container {
    Tiff {
        is_little: bool,
        is_of_one_maker: bool,
    },
    Cr3,
    Raf,
}

#[derive(Debug)]
enum Bytes {
    Held(Vec<u8>),
    Stored(Stored),
}

#[derive(Debug)]
struct Carried {
    bytes: Bytes,
    size: Size,
}

#[derive(Debug)]
pub(crate) struct Raw {
    smallest_first: Vec<Carried>,
    turn: Turn,
    colours: Option<ExifColours>,
    sensor: Option<Size>,
    told_in_boxes: [Option<IsoBox>; 2],
}

#[derive(Debug, Default)]
struct Found {
    stored: Vec<Stored>,
    turn: Option<Turn>,
    space: Option<u32>,
    is_of_the_option_for_adobe_rgb: bool,
    sensor: Option<Size>,
    told_in_boxes: [Option<IsoBox>; 2],
    is_of_a_sensor: bool,
}

#[derive(Clone, Copy)]
struct Ground {
    begins: u64,
    is_little: bool,
}

#[derive(Clone)]
struct Directory {
    ground: Ground,
    tags: Vec<Tag>,
    next: Option<u64>,
}

struct Walk<'a, R> {
    from: &'a mut R,
    seen: Vec<u64>,
    found: Found,
}

#[derive(Clone, Copy, Debug)]
struct IsoBox {
    kind: [u8; 4],
    begins: u64,
    ends: u64,
}

struct Within<'a, R> {
    from: &'a mut R,
    begins: u64,
    length: u64,
    at: u64,
}

impl Found {
    fn colours(&self) -> Option<ExifColours> {
        ExifColours::said(self.space, self.is_of_the_option_for_adobe_rgb)
    }

    fn keep(&mut self, at: u64, length: u64) {
        const MOST_PICTURES: usize = 32;

        let stored = Stored { at, length };
        let is_wanted = (4..=MOST_CARRIED).contains(&length)
            && self.stored.len() < MOST_PICTURES
            && !self.stored.contains(&stored);

        if is_wanted {
            self.stored.push(stored);
        }
    }
}

impl Raw {
    pub(crate) fn largest(&self) -> Option<Place> {
        self.smallest_first
            .iter()
            .rev()
            .find_map(|carried| match carried.bytes {
                Bytes::Stored(stored) => Some(Place {
                    at: stored.at,
                    length: stored.length,
                    turn: self.turn,
                    colours: self.colours,
                }),

                Bytes::Held(_) => None,
            })
    }

    pub(crate) fn preview(
        &self,
        from: &mut (impl Read + Seek),
        side: u32,
        most: u64,
    ) -> Option<Small> {
        let whole = self.smallest_first.last()?.size;
        let needed = needed_of(whole, side);
        let large_enough = || {
            self.smallest_first
                .iter()
                .filter(|carried| longest(carried.size) >= needed)
        };

        let fitted = large_enough()
            .find_map(|carried| shaped(&carried.read(from, most)?, whole, side, self.unsaid()));
        let pixels = fitted.or_else(|| {
            large_enough()
                .rev()
                .find_map(|carried| of_a_jpeg(&carried.read(from, most)?, self.unsaid()).ok())
        })?;

        Some(self.stood_up(pixels, whole, side))
    }

    pub(crate) fn first(&self, from: &mut (impl Read + Seek), side: u32) -> Option<Small> {
        const LARGEST_FIRST: i32 = 2048;

        let whole = self.smallest_first.last()?.size;
        let needed = needed_of(whole, side);
        let quick = || {
            self.smallest_first
                .iter()
                .filter(|carried| longest(carried.size) <= LARGEST_FIRST)
        };

        let large_enough = quick()
            .filter(|carried| longest(carried.size) >= needed)
            .find_map(|carried| {
                shaped(
                    &carried.read(from, MOST_CARRIED)?,
                    whole,
                    side,
                    self.unsaid(),
                )
            });
        let pixels = large_enough.or_else(|| {
            quick().rev().find_map(|carried| {
                shaped(&carried.read(from, MOST_CARRIED)?, whole, 1, self.unsaid())
            })
        })?;

        Some(self.stood_up(pixels, whole, side))
    }

    const fn unsaid(&self) -> Unsaid<'static> {
        match self.colours {
            Some(ExifColours::AdobeRgb) => Unsaid::AdobeRgb,
            Some(ExifColours::Srgb) | None => Unsaid::Srgb,
        }
    }

    fn stood_up(&self, pixels: Pixels, whole: Size, side: u32) -> Small {
        Small {
            whole: self.turn.size_of(whole),
            pixels: self.turn.applied(shrunk(pixels, side)),
        }
    }
}

impl Carried {
    fn read(&self, from: &mut (impl Read + Seek), most: u64) -> Option<Vec<u8>> {
        match &self.bytes {
            Bytes::Held(bytes) => Some(bytes.clone()),

            Bytes::Stored(stored) => (stored.length <= most)
                .then(|| bytes_at(from, stored.at, stored.length))
                .flatten(),
        }
    }
}

impl Directory {
    fn tag(&self, number: u16) -> Option<&Tag> {
        self.tags.iter().find(|tag| tag.number == number)
    }

    fn values(&self) -> Tiff<'static> {
        Tiff::ordered(&[], self.ground.is_little)
    }

    fn number(&self, number: u16) -> Option<u64> {
        let tag = self.tag(number).filter(|tag| tag.count == 1)?;

        self.values().whole(tag).map(u64::from)
    }

    fn place_of(&self, tag: &Tag) -> Option<u64> {
        let offset = self.values().value_at(tag)?;

        self.ground.begins.checked_add(offset as u64)
    }

    fn offset(&self, number: u16) -> Option<u64> {
        self.ground.begins.checked_add(self.number(number)?)
    }
}

impl Container {
    fn of(start: &[u8; 16]) -> Option<Self> {
        let tiff = |is_little, is_of_one_maker| {
            Some(Self::Tiff {
                is_little,
                is_of_one_maker,
            })
        };

        match &start[..4] {
            b"II*\0" => tiff(true, &start[8..10] == b"CR"),
            b"MM\0*" => tiff(false, false),
            b"IIU\0" | b"IIRO" | b"IIRS" => tiff(true, true),
            b"MMOR" => tiff(false, true),
            _ if start.starts_with(RAF) => Some(Self::Raf),
            _ if &start[4..12] == CR3 => Some(Self::Cr3),
            _ => None,
        }
    }
}

impl<R: Read + Seek> Walk<'_, R> {
    fn directory(&mut self, ground: Ground, at: u64) -> Option<Directory> {
        if self.seen.len() >= MOST_DIRECTORIES || self.seen.contains(&at) {
            return None;
        }

        self.seen.push(at);

        let count = Tiff::ordered(&exactly::<2>(self.from, at)?, ground.is_little).short(0)?;

        let count = count.min(MOST_TAGS);
        let length = 2 + u64::from(count) * 12 + 4;
        let mut bytes = Vec::new();

        self.from.seek(SeekFrom::Start(at)).ok()?;
        self.from
            .by_ref()
            .take(length)
            .read_to_end(&mut bytes)
            .ok()?;

        let tiff = Tiff::ordered(&bytes, ground.is_little);
        let next = tiff
            .long(2 + usize::from(count) * 12)
            .filter(|next| *next > 0)
            .and_then(|next| ground.begins.checked_add(u64::from(next)));

        Some(Directory {
            ground,
            tags: tiff.tags(0),
            next,
        })
    }

    fn chain(&mut self, ground: Ground, first: u64, depth: u8) {
        let mut at = Some(first);

        while let Some(directory) = at.and_then(|at| self.directory(ground, at)) {
            at = directory.next;
            self.look_into(&directory, depth);
        }
    }

    fn look_into(&mut self, directory: &Directory, depth: u8) {
        const PHOTOMETRIC: u16 = 0x0106;
        const STRIP_AT: u16 = 0x0111;
        const STRIP_LENGTH: u16 = 0x0117;
        const MORE_DIRECTORIES: u16 = 0x014a;
        const EXIF: u16 = 0x8769;
        const MAKER_NOTE: u16 = 0x927c;
        const DNG_VERSION: u16 = 0xc612;
        const WHOLE_PICTURE: u16 = 0x002e;
        const WIDTH: u16 = 0x0100;
        const HEIGHT: u16 = 0x0101;
        const OF_A_SENSOR: [u64; 2] = [32803, 34892];
        const DEEPEST: u8 = 3;

        let is_of_a_sensor = directory
            .number(PHOTOMETRIC)
            .is_some_and(|kind| OF_A_SENSOR.contains(&kind));

        self.found.is_of_a_sensor |= is_of_a_sensor || directory.tag(DNG_VERSION).is_some();

        if is_of_a_sensor
            && let Some(size) = size_in(directory, WIDTH, HEIGHT)
            && self.found.sensor.is_none_or(|held| area(held) < area(size))
        {
            self.found.sensor = Some(size);
        }

        if !is_of_a_sensor {
            for (at, length) in [(PICTURE_AT, PICTURE_LENGTH), (STRIP_AT, STRIP_LENGTH)] {
                if let (Some(at), Some(length)) = (directory.offset(at), directory.number(length)) {
                    self.found.keep(at, length);
                }
            }

            if let Some(tag) = directory.tag(WHOLE_PICTURE)
                && let Some(at) = directory.place_of(tag)
            {
                self.found.keep(at, u64::from(tag.count));
            }
        }

        if let Some(space) = directory.number(ExifColours::SPACE) {
            self.found.space = u32::try_from(space).ok();
        }

        if let Some(at) = directory.offset(ExifColours::INTEROPERABILITY) {
            self.look_for_the_option(directory.ground, at);
        }

        if depth >= DEEPEST {
            return;
        }

        if let Some(tag) = directory.tag(MORE_DIRECTORIES) {
            for at in self.places_in(directory, tag) {
                self.chain(directory.ground, at, depth + 1);
            }
        }

        if let Some(at) = directory.offset(EXIF) {
            self.chain(directory.ground, at, depth + 1);
        }

        if let Some(at) = directory
            .tag(MAKER_NOTE)
            .and_then(|tag| directory.place_of(tag))
        {
            self.look_into_a_maker_note(directory.ground, at);
        }
    }

    fn look_for_the_option(&mut self, ground: Ground, at: u64) {
        let is_said = self.directory(ground, at).is_some_and(|directory| {
            directory
                .tag(ExifColours::INDEX)
                .is_some_and(|tag| directory.values().raw(tag) == Some(ExifColours::OF_ADOBE_RGB))
        });

        self.found.is_of_the_option_for_adobe_rgb |= is_said;
    }

    fn places_in(&mut self, directory: &Directory, tag: &Tag) -> Vec<u64> {
        const LONG: u16 = 4;
        const DIRECTORY: u16 = 13;
        const MOST: u32 = 8;

        if ![LONG, DIRECTORY].contains(&tag.kind) {
            return Vec::new();
        }

        let ground = directory.ground;
        let offsets: Vec<u64> = if tag.count == 1 {
            directory
                .values()
                .value_at(tag)
                .into_iter()
                .map(|offset| offset as u64)
                .collect()
        } else {
            let listed = directory
                .place_of(tag)
                .and_then(|at| bytes_at(self.from, at, u64::from(tag.count.min(MOST)) * 4))
                .unwrap_or_default();
            let listed = Tiff::ordered(&listed, ground.is_little);

            (0..tag.count.min(MOST) as usize)
                .filter_map(|place| listed.long(place * 4).map(u64::from))
                .collect()
        };

        offsets
            .into_iter()
            .filter_map(|offset| ground.begins.checked_add(offset))
            .collect()
    }

    fn look_into_a_maker_note(&mut self, around: Ground, at: u64) {
        const NIKON_PREVIEW: u16 = 0x0011;
        const OLYMPUS_CAMERA_SETTINGS: u16 = 0x2020;
        const OLYMPUS_AT: u16 = 0x0101;
        const OLYMPUS_LENGTH: u16 = 0x0102;
        const PENTAX_LENGTH: u16 = 0x0003;
        const PENTAX_AT: u16 = 0x0004;

        let Some(start) = exactly::<16>(self.from, at) else {
            return;
        };
        let is_little = |mark: &[u8]| mark == b"II";

        if start.starts_with(b"Nikon\0") {
            let ground = Ground {
                begins: at + 10,
                is_little: is_little(&start[10..12]),
            };
            let preview = exactly::<4>(self.from, ground.begins + 4)
                .and_then(|first| Tiff::ordered(&first, ground.is_little).long(0))
                .and_then(|first| self.directory(ground, ground.begins + u64::from(first)))
                .and_then(|directory| directory.offset(NIKON_PREVIEW))
                .and_then(|preview| self.directory(ground, preview));

            if let Some(preview) = preview
                && let (Some(at), Some(length)) =
                    (preview.offset(PICTURE_AT), preview.number(PICTURE_LENGTH))
            {
                self.found.keep(at, length);
            }
        } else if start.starts_with(b"OLYMPUS\0") || start.starts_with(b"OM SYSTEM\0") {
            let (order, first) = if start.starts_with(b"OM") {
                (&start[12..14], 16)
            } else {
                (&start[8..10], 12)
            };
            let ground = Ground {
                begins: at,
                is_little: is_little(order),
            };

            let settings = self
                .directory(ground, at + first)
                .and_then(|directory| {
                    let tag = directory.tag(OLYMPUS_CAMERA_SETTINGS)?;

                    directory.place_of(tag)
                })
                .and_then(|settings| self.directory(ground, settings));

            if let Some(settings) = settings
                && let (Some(at), Some(length)) =
                    (settings.offset(OLYMPUS_AT), settings.number(OLYMPUS_LENGTH))
            {
                self.found.keep(at, length);
            }
        } else {
            let (ground, first) = if start.starts_with(b"PENTAX \0") {
                let ground = Ground {
                    begins: at,
                    is_little: is_little(&start[8..10]),
                };

                (ground, at + 10)
            } else if start.starts_with(b"AOC\0") {
                let ground = Ground {
                    is_little: is_little(&start[4..6]),
                    ..around
                };

                (ground, at + 6)
            } else {
                return;
            };

            if let Some(directory) = self.directory(ground, first)
                && let (Some(at), Some(length)) =
                    (directory.offset(PENTAX_AT), directory.number(PENTAX_LENGTH))
            {
                self.found.keep(at, length);
            }
        }
    }
}

impl<R: Read + Seek> Read for Within<'_, R> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let left = self.length.saturating_sub(self.at);
        let wanted = usize::try_from(left).map_or(into.len(), |left| into.len().min(left));

        self.from
            .seek(SeekFrom::Start(self.begins.saturating_add(self.at)))?;

        let read = self.from.read(&mut into[..wanted])?;

        self.at += read as u64;
        Ok(read)
    }
}

impl<R: Read + Seek> Seek for Within<'_, R> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let at = match to {
            SeekFrom::Start(at) => Some(at),
            SeekFrom::Current(by) => self.at.checked_add_signed(by),
            SeekFrom::End(by) => self.length.checked_add_signed(by),
        };

        self.at = at.ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.at)
    }
}

pub(crate) fn raw_in(from: &mut (impl Read + Seek)) -> Option<Raw> {
    let container = Container::of(&exactly::<16>(from, 0)?)?;

    let found = match container {
        Container::Tiff {
            is_little,
            is_of_one_maker,
        } => of_a_tiff(from, is_little, is_of_one_maker),
        Container::Cr3 => of_a_cr3(from),
        Container::Raf => of_a_raf(from),
    };

    found.is_of_a_sensor.then(|| read_through(from, &found))
}

fn read_through(from: &mut (impl Read + Seek), found: &Found) -> Raw {
    let mut carried = Vec::new();
    let mut turn_of_the_largest = (0, Turn::default());
    let mut colours_of_a_picture = None;

    for stored in &found.stored {
        let Some(head) = head_within(from, *stored) else {
            continue;
        };
        let Some(size) = head.size.filter(|_| head.can_be_drawn) else {
            continue;
        };

        colours_of_a_picture = colours_of_a_picture.or(head.colours);

        let area = i64::from(size.width) * i64::from(size.height);

        if area > turn_of_the_largest.0 {
            turn_of_the_largest = (area, head.turn);
        }

        carried.push(Carried {
            bytes: Bytes::Stored(*stored),
            size,
        });

        if let Some(bytes) = head.thumbnail
            && let Some(size) = jpeg_size(&bytes)
        {
            carried.push(Carried {
                bytes: Bytes::Held(bytes),
                size,
            });
        }

        for larger in head.larger {
            let larger = Stored {
                at: stored.at.saturating_add(larger.at),
                ..larger
            };

            if let Some(size) = head_within(from, larger).and_then(|head| head.size) {
                carried.push(Carried {
                    bytes: Bytes::Stored(larger),
                    size,
                });
            }
        }
    }

    carried.sort_by_key(|carried| i64::from(carried.size.width) * i64::from(carried.size.height));

    Raw {
        smallest_first: carried,
        turn: found.turn.unwrap_or(turn_of_the_largest.1),
        colours: found.colours().or(colours_of_a_picture),
        sensor: found.sensor,
        told_in_boxes: found.told_in_boxes,
    }
}

fn head_within(from: &mut (impl Read + Seek), stored: Stored) -> Option<Head> {
    head_of(&mut Within {
        from,
        begins: stored.at,
        length: stored.length,
        at: 0,
    })
}

fn of_a_tiff(from: &mut (impl Read + Seek), is_little: bool, is_of_one_maker: bool) -> Found {
    let ground = Ground {
        begins: 0,
        is_little,
    };
    let first = exactly::<4>(from, 4).and_then(|first| Tiff::ordered(&first, is_little).long(0));
    let mut walk = Walk {
        from,
        seen: Vec::new(),
        found: Found {
            is_of_a_sensor: is_of_one_maker,
            ..Found::default()
        },
    };

    if let Some(first) = first {
        let first = u64::from(first);

        if let Some(directory) = walk.directory(ground, first) {
            walk.found.turn = turn_said_in(&directory);
            walk.look_into(&directory, 0);

            if let Some(next) = directory.next {
                walk.chain(ground, next, 0);
            }
        }
    }

    walk.found
}

fn turn_said_in(directory: &Directory) -> Option<Turn> {
    directory
        .number(ORIENTATION)
        .and_then(|orientation| u32::try_from(orientation).ok())
        .map(Turn::of)
}

fn of_a_raf(from: &mut (impl Read + Seek)) -> Found {
    const PICTURE_SAID_AT: u64 = 84;

    let mut found = Found {
        is_of_a_sensor: true,
        ..Found::default()
    };

    if let Some([a, b, c, d, e, f, g, h]) = exactly::<8>(from, PICTURE_SAID_AT) {
        found.keep(
            u64::from(u32::from_be_bytes([a, b, c, d])),
            u64::from(u32::from_be_bytes([e, f, g, h])),
        );
    }

    found
}

fn of_a_cr3(from: &mut (impl Read + Seek)) -> Found {
    const CANON: [u8; 16] = [
        0x85, 0xc0, 0xb6, 0x87, 0x82, 0x0f, 0x11, 0xe0, 0x81, 0x11, 0xf4, 0xce, 0x46, 0x2b, 0x6a,
        0x48,
    ];
    const PREVIEW: [u8; 16] = [
        0xea, 0xf4, 0x2b, 0x5e, 0x1c, 0x98, 0x4b, 0x88, 0xb9, 0xfb, 0xb7, 0xdc, 0x40, 0x6e, 0x4d,
        0x16,
    ];
    const BEFORE_THE_PREVIEW: u64 = 8;

    let mut found = Found {
        is_of_a_sensor: true,
        ..Found::default()
    };
    let ends = from.seek(SeekFrom::End(0)).unwrap_or_default();

    for outer in boxes_in(from, 0, ends) {
        match &outer.kind {
            b"moov" => {
                for inner in boxes_in(from, outer.begins, outer.ends) {
                    match &inner.kind {
                        b"uuid" if exactly::<16>(from, inner.begins) == Some(CANON) => {
                            for told in boxes_in(from, inner.begins + 16, inner.ends) {
                                match &told.kind {
                                    b"CMT1" => {
                                        found.turn = turn_in_a_box(from, told);
                                        found.told_in_boxes[0] = Some(told);
                                    }

                                    b"CMT2" => {
                                        look_for_the_colours_in(from, told, &mut found);
                                        found.told_in_boxes[1] = Some(told);
                                    }

                                    b"THMB" => keep_the_picture_in(from, told, &mut found),
                                    _ => {}
                                }
                            }
                        }

                        b"trak" => keep_the_track(from, inner, &mut found),
                        _ => {}
                    }
                }
            }

            b"uuid" if exactly::<16>(from, outer.begins) == Some(PREVIEW) => {
                let begins = outer.begins + 16 + BEFORE_THE_PREVIEW;

                for inner in boxes_in(from, begins, outer.ends) {
                    if &inner.kind == b"PRVW" {
                        keep_the_picture_in(from, inner, &mut found);
                    }
                }
            }

            _ => {}
        }
    }

    found
}

fn boxes_in(from: &mut (impl Read + Seek), begins: u64, ends: u64) -> Vec<IsoBox> {
    const MOST_BOXES: usize = 64;

    let mut boxes = Vec::new();
    let mut at = begins;

    while boxes.len() < MOST_BOXES && at.saturating_add(8) <= ends {
        let Some([a, b, c, d, kind @ ..]) = exactly::<8>(from, at) else {
            break;
        };

        let (length, head) = match u32::from_be_bytes([a, b, c, d]) {
            0 => (ends - at, 8),
            1 => (exactly::<8>(from, at + 8).map_or(0, u64::from_be_bytes), 16),
            length => (u64::from(length), 8),
        };

        if length < head {
            break;
        }

        let after = at.saturating_add(length);

        boxes.push(IsoBox {
            kind,
            begins: at + head,
            ends: after.min(ends),
        });
        at = after;
    }

    boxes
}

fn turn_in_a_box(from: &mut (impl Read + Seek), held: IsoBox) -> Option<Turn> {
    walked_in_a_box(from, held, |_, directory| turn_said_in(directory))?
}

fn look_for_the_colours_in(from: &mut (impl Read + Seek), held: IsoBox, found: &mut Found) {
    let colours = walked_in_a_box(from, held, |walk, directory| {
        walk.look_into(directory, u8::MAX);

        (walk.found.space, walk.found.is_of_the_option_for_adobe_rgb)
    });

    if let Some((space, is_of_the_option)) = colours {
        found.space = space;
        found.is_of_the_option_for_adobe_rgb = is_of_the_option;
    }
}

fn walked_in_a_box<R: Read + Seek, T>(
    from: &mut R,
    held: IsoBox,
    look: impl FnOnce(&mut Walk<'_, R>, &Directory) -> T,
) -> Option<T> {
    let is_little = match &exactly::<2>(from, held.begins)? {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let ground = Ground {
        begins: held.begins,
        is_little,
    };
    let first = Tiff::ordered(&exactly::<4>(from, held.begins + 4)?, is_little).long(0)?;
    let mut walk = Walk {
        from,
        seen: Vec::new(),
        found: Found::default(),
    };

    let directory = walk.directory(ground, held.begins + u64::from(first))?;

    Some(look(&mut walk, &directory))
}

fn keep_the_picture_in(from: &mut (impl Read + Seek), held: IsoBox, found: &mut Found) {
    const BEGINS_WITHIN: u64 = 32;

    let length = held.ends.saturating_sub(held.begins);

    let start = bytes_at(from, held.begins, length.min(BEGINS_WITHIN)).unwrap_or_default();

    if let Some(skipped) = start.windows(3).position(|mark| mark == [0xff, 0xd8, 0xff]) {
        found.keep(held.begins + skipped as u64, length - skipped as u64);
    }
}

fn keep_the_track(from: &mut (impl Read + Seek), track: IsoBox, found: &mut Found) {
    let mut tables = Some(track);

    for kind in [b"mdia", b"minf", b"stbl"] {
        tables = tables.and_then(|outer| {
            boxes_in(from, outer.begins, outer.ends)
                .into_iter()
                .find(|inner| &inner.kind == kind)
        });
    }

    let Some(tables) = tables else {
        return;
    };

    let (mut at, mut length) = (None, None);

    for table in boxes_in(from, tables.begins, tables.ends) {
        match &table.kind {
            b"stsz" => {
                length = match long_at(from, table.begins + 4) {
                    Some(0) => long_at(from, table.begins + 12),
                    each => each,
                }
                .map(u64::from);
            }

            b"stco" => at = long_at(from, table.begins + 8).map(u64::from),
            b"co64" => at = exactly::<8>(from, table.begins + 8).map(u64::from_be_bytes),
            _ => {}
        }
    }

    if let (Some(at), Some(length)) = (at, length) {
        found.keep(at, length);
    }
}

fn size_in(directory: &Directory, width: u16, height: u16) -> Option<Size> {
    let length = |number| {
        directory
            .number(number)
            .and_then(|length| i32::try_from(length).ok())
            .filter(|length| *length > 0)
    };

    Some(Size {
        width: length(width)?,
        height: length(height)?,
    })
}

fn area(size: Size) -> i64 {
    i64::from(size.width) * i64::from(size.height)
}

fn told_by(
    from: &mut (impl Read + Seek),
    shot: &mut Shot,
    main: Option<&Directory>,
    more: Option<&Directory>,
) {
    let mut read = |directory: &Directory, is_main: bool| {
        let (of_main, of_more): (&[Tag], &[Tag]) = if is_main {
            (&directory.tags, &[])
        } else {
            (&[], &directory.tags)
        };

        shot.read_tags(directory.values(), of_main, of_more, |tag, length| {
            let inline = directory.values().value(tag, length).map(<[u8]>::to_vec);

            inline.or_else(|| bytes_at(from, directory.place_of(tag)?, length as u64))
        });
    };

    if let Some(main) = main {
        read(main, true);
    }

    if let Some(more) = more {
        read(more, false);
    }
}

fn longest(size: Size) -> i32 {
    size.width.max(size.height)
}

fn needed_of(whole: Size, side: u32) -> i32 {
    longest(whole).min(i32::try_from(side).unwrap_or(i32::MAX))
}

fn long_at(from: &mut (impl Read + Seek), at: u64) -> Option<u32> {
    exactly::<4>(from, at).map(u32::from_be_bytes)
}

fn bytes_at(from: &mut (impl Read + Seek), at: u64, length: u64) -> Option<Vec<u8>> {
    (length <= MOST_CARRIED).then_some(())?;

    let mut bytes = Vec::new();

    from.seek(SeekFrom::Start(at)).ok()?;
    from.take(length).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 == length).then_some(bytes)
}

pub(crate) fn told_in(from: &mut (impl Read + Seek)) -> Option<Shot> {
    const EXIF: u16 = 0x8769;
    const ACROSS: u16 = 0xa002;
    const DOWN: u16 = 0xa003;

    let container = Container::of(&exactly::<16>(from, 0)?)?;
    let raw = raw_in(from)?;

    let [main, more] = match container {
        Container::Tiff { is_little, .. } => {
            let ground = Ground {
                begins: 0,
                is_little,
            };
            let first =
                exactly::<4>(from, 4).and_then(|first| Tiff::ordered(&first, is_little).long(0))?;
            let mut walk = Walk {
                from: &mut *from,
                seen: Vec::new(),
                found: Found::default(),
            };

            let main = walk.directory(ground, u64::from(first));
            let more = main
                .as_ref()
                .and_then(|main| main.offset(EXIF))
                .and_then(|at| walk.directory(ground, at));

            [main, more]
        }

        Container::Cr3 => raw.told_in_boxes.map(|held| {
            held.and_then(|held| walked_in_a_box(from, held, |_, directory| directory.clone()))
        }),

        Container::Raf => [None, None],
    };
    let mut shot = Shot::default();

    told_by(from, &mut shot, main.as_ref(), more.as_ref());

    if let Some(place) = raw.largest() {
        let mut carried = Shot::default();

        shot::of_a_jpeg(
            &mut Within {
                from: &mut *from,
                begins: place.at,
                length: place.length,
                at: 0,
            },
            &mut carried,
        );
        shot = shot.filled_from(carried);
    }

    let said = more.and_then(|more| size_in(&more, ACROSS, DOWN));
    let carried = raw.smallest_first.last().map(|carried| carried.size);

    let shown = [said, carried]
        .into_iter()
        .flatten()
        .max_by_key(|size| area(*size));
    let size = match (shown, raw.sensor) {
        (Some(shown), Some(sensor)) if area(sensor) > 2 * area(shown) => Some(sensor),
        (shown, sensor) => shown.or(sensor),
    };

    shot.size = size.map(|size| (size.width.cast_unsigned(), size.height.cast_unsigned()));
    shot.turn = raw.turn;
    Some(shot)
}

fn shaped(bytes: &[u8], of: Size, side: u32, unsaid: Unsaid<'_>) -> Option<Pixels> {
    const NEARLY: i64 = 32;

    let small = jpeg_size(bytes)?;

    let across = i64::from(small.width) * i64::from(of.height);
    let down = i64::from(small.height) * i64::from(of.width);

    if (across - down).abs() * NEARLY <= across.max(down) {
        return of_a_jpeg(bytes, unsaid).ok();
    }

    fitting(bytes, of, side, unsaid)
}

#[cfg(test)]
pub(crate) mod tests {
    use std::{
        fs,
        io::{self, Cursor, Read, Seek, SeekFrom},
        path::Path,
    };

    use vde_color::Primaries;
    use vde_core::Picture;

    use super::{Place, Raw, raw_in};
    use crate::{
        Call, Error, Headroom, Wanted, first_preview, look,
        made::{coloured, painted, scratch, segment},
        preview,
        preview::Small,
        read::{Unsaid, of_a_jpeg},
        seen,
        shot::{Taken, shot_in},
        turn::Turn,
    };

    pub(crate) const THUMBNAIL: u8 = 40;
    pub(crate) const PREVIEW: u8 = 120;
    pub(crate) const WHOLE: u8 = 200;
    const SENSOR: u8 = 250;
    const UPRIGHT: u16 = 1;
    const TURNED_RIGHT: u16 = 6;
    const ASCII: u16 = 2;
    const SHORT: u16 = 3;
    const LONG: u16 = 4;
    const UNDEFINED: u16 = 7;
    const CANON: [u8; 16] = [
        0x85, 0xc0, 0xb6, 0x87, 0x82, 0x0f, 0x11, 0xe0, 0x81, 0x11, 0xf4, 0xce, 0x46, 0x2b, 0x6a,
        0x48,
    ];
    const CANON_PREVIEW: [u8; 16] = [
        0xea, 0xf4, 0x2b, 0x5e, 0x1c, 0x98, 0x4b, 0x88, 0xb9, 0xfb, 0xb7, 0xdc, 0x40, 0x6e, 0x4d,
        0x16,
    ];

    #[derive(Clone, Copy)]
    struct Sizes {
        thumbnail: (u16, u16),
        preview: (u16, u16),
        whole: (u16, u16),
    }

    const AS_A_CAMERA: Sizes = Sizes {
        thumbnail: (160, 120),
        preview: (320, 240),
        whole: (640, 480),
    };

    const TINY: Sizes = Sizes {
        thumbnail: (8, 8),
        preview: (16, 8),
        whole: (24, 8),
    };

    struct Tiffed {
        bytes: Vec<u8>,
        is_little: bool,
    }

    struct Counted<'a> {
        inner: Cursor<&'a [u8]>,
        read: u64,
    }

    impl Sizes {
        fn thumbnail(self) -> Vec<u8> {
            flat(self.thumbnail, THUMBNAIL)
        }

        fn preview(self) -> Vec<u8> {
            flat(self.preview, PREVIEW)
        }

        fn whole(self) -> Vec<u8> {
            flat(self.whole, WHOLE)
        }
    }

    impl Tiffed {
        fn new(header: &[u8]) -> Self {
            let mut bytes = header.to_vec();

            bytes.resize(bytes.len().max(16), 0);

            Self {
                is_little: header.starts_with(b"II"),
                bytes,
            }
        }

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

        fn data(&mut self, data: &[u8]) -> u32 {
            let at = self.bytes.len() as u32;

            self.bytes.extend_from_slice(data);
            at
        }

        fn longs(&mut self, values: &[u32]) -> u32 {
            let data: Vec<u8> = values.iter().flat_map(|value| self.long(*value)).collect();

            self.data(&data)
        }

        fn directory(&mut self, tags: &[(u16, u16, u32, u32)], next: u32) -> u32 {
            let mut directory = self.short(tags.len() as u16).to_vec();

            for (number, kind, count, value) in tags {
                directory.extend(self.short(*number));
                directory.extend(self.short(*kind));
                directory.extend(self.long(*count));

                if *kind == SHORT && *count == 1 {
                    directory.extend(self.short(*value as u16));
                    directory.extend([0, 0]);
                } else {
                    directory.extend(self.long(*value));
                }
            }

            directory.extend(self.long(next));
            self.data(&directory)
        }

        fn picture(&mut self, jpeg: &[u8]) -> [(u16, u16, u32, u32); 2] {
            let at = self.data(jpeg);

            [(0x0201, LONG, 1, at), (0x0202, LONG, 1, jpeg.len() as u32)]
        }

        fn strip(&mut self, data: &[u8]) -> [(u16, u16, u32, u32); 2] {
            let at = self.data(data);

            [(0x0111, LONG, 1, at), (0x0117, LONG, 1, data.len() as u32)]
        }

        fn sensor(&mut self, data: &[u8]) -> u32 {
            let [at, length] = self.strip(data);

            self.directory(&[(0x0106, SHORT, 1, 32803), at, length], 0)
        }

        fn begins_with(mut self, first: u32) -> Vec<u8> {
            let first = self.long(first);

            self.bytes[4..8].copy_from_slice(&first);
            self.bytes
        }
    }

    impl Read for Counted<'_> {
        fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
            let read = self.inner.read(into)?;

            self.read += read as u64;
            Ok(read)
        }
    }

    impl Seek for Counted<'_> {
        fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
            self.inner.seek(to)
        }
    }

    fn flat((width, height): (u16, u16), level: u8) -> Vec<u8> {
        painted(width, height, &[], |_, _| level)
    }

    fn lossless((width, height): (u16, u16)) -> Vec<u8> {
        let mut jpeg = flat((width, height), SENSOR);

        let frame = jpeg
            .windows(2)
            .position(|mark| mark == [0xff, 0xc0])
            .unwrap();

        jpeg[frame + 1] = 0xc3;
        jpeg
    }

    fn cr2(sizes: Sizes, orientation: u16) -> Vec<u8> {
        let mut file = Tiffed::new(b"II*\0\0\0\0\0CR\x02\0");

        let [raw_at, raw_length] = file.strip(&lossless(sizes.whole));

        let raw = file.directory(&[(0x0103, SHORT, 1, 6), raw_at, raw_length], 0);
        let [at, length] = file.picture(&sizes.thumbnail());

        let small = file.directory(&[at, length], raw);
        let [at, length] = file.strip(&sizes.whole());

        let first = file.directory(
            &[
                (0x0103, SHORT, 1, 6),
                at,
                (0x0112, SHORT, 1, u32::from(orientation)),
                length,
            ],
            small,
        );

        file.begins_with(first)
    }

    fn nef(sizes: Sizes, orientation: u16) -> Vec<u8> {
        let mut note = Tiffed::new(b"MM\0*");

        let [at, length] = note.picture(&sizes.preview());

        let preview = note.directory(&[at, length], 0);
        let first = note.directory(&[(0x0011, LONG, 1, preview)], 0);
        let note = [b"Nikon\0\x02\x10\0\0".to_vec(), note.begins_with(first)].concat();

        let mut file = Tiffed::new(b"II*\0");

        let note_at = file.data(&note);
        let exif = file.directory(&[(0x927c, UNDEFINED, note.len() as u32, note_at)], 0);
        let [at, length] = file.picture(&sizes.whole());

        let full = file.directory(&[at, length], 0);
        let raw = file.sensor(&[7; 64]);

        let more = file.longs(&[full, raw]);
        let [at, length] = file.strip(&[9; 64]);

        let first = file.directory(
            &[
                at,
                (0x0112, SHORT, 1, u32::from(orientation)),
                length,
                (0x014a, LONG, 2, more),
                (0x8769, LONG, 1, exif),
            ],
            0,
        );

        file.begins_with(first)
    }

    fn arw(sizes: Sizes, orientation: u16) -> Vec<u8> {
        let mut file = Tiffed::new(b"II*\0");

        let [at, length] = file.picture(&sizes.whole());

        let third = file.directory(&[at, length], 0);
        let [at, length] = file.picture(&sizes.thumbnail());

        let second = file.directory(&[at, length], third);
        let raw = file.sensor(&[7; 64]);
        let [at, length] = file.picture(&sizes.preview());

        let first = file.directory(
            &[
                (0x0112, SHORT, 1, u32::from(orientation)),
                at,
                length,
                (0x014a, LONG, 1, raw),
            ],
            second,
        );

        file.begins_with(first)
    }

    fn dng(sizes: Sizes, orientation: u16) -> Vec<u8> {
        let mut file = Tiffed::new(b"MM\0*");

        let [at, length] = file.strip(&sizes.whole());

        let whole = file.directory(&[(0x0103, SHORT, 1, 7), at, length], 0);
        let [at, length] = file.strip(&sizes.preview());

        let preview = file.directory(&[(0x0103, SHORT, 1, 7), at, length], 0);
        let [at, length] = file.strip(&flat((800, 600), SENSOR));

        let lossy = file.directory(&[(0x0106, SHORT, 1, 34892), at, length], 0);
        let mosaic = file.sensor(&flat((800, 600), SENSOR));

        let more = file.longs(&[lossy, whole, preview, mosaic]);
        let [at, length] = file.strip(&[9; 64]);

        let first = file.directory(
            &[
                at,
                (0x0112, SHORT, 1, u32::from(orientation)),
                length,
                (0x014a, LONG, 4, more),
                (0xc612, 1, 4, 0x0104_0000),
            ],
            0,
        );

        file.begins_with(first)
    }

    fn pef(sizes: Sizes, orientation: u16) -> Vec<u8> {
        let mut note = Tiffed::new(b"MM");

        note.bytes = b"PENTAX \0MM".to_vec();

        let picture = sizes.preview();
        let data_at = note.bytes.len() as u32 + 2 + 2 * 12 + 4;
        let count = picture.len() as u32;

        note.directory(&[(0x0003, LONG, 1, count), (0x0004, LONG, 1, data_at)], 0);
        note.data(&picture);

        let mut file = Tiffed::new(b"MM\0*");

        let note_at = file.data(&note.bytes);
        let exif = file.directory(&[(0x927c, UNDEFINED, note.bytes.len() as u32, note_at)], 0);
        let [at, length] = file.strip(&sizes.whole());

        let third = file.directory(&[at, length], 0);
        let [at, length] = file.picture(&sizes.thumbnail());

        let second = file.directory(&[at, length], third);
        let first = file.directory(
            &[
                (0x0106, SHORT, 1, 32803),
                (0x0112, SHORT, 1, u32::from(orientation)),
                (0x8769, LONG, 1, exif),
            ],
            second,
        );

        file.begins_with(first)
    }

    fn older_pef(sizes: Sizes) -> Vec<u8> {
        let mut file = Tiffed::new(b"MM\0*");

        let picture = sizes.preview();
        let picture_at = file.data(&picture);
        let note_at = file.data(b"AOC\0MM");

        file.directory(
            &[
                (0x0003, LONG, 1, picture.len() as u32),
                (0x0004, LONG, 1, picture_at),
            ],
            0,
        );

        let note_length = file.bytes.len() as u32 - note_at;
        let exif = file.directory(&[(0x927c, UNDEFINED, note_length, note_at)], 0);
        let first = file.directory(&[(0x0106, SHORT, 1, 32803), (0x8769, LONG, 1, exif)], 0);

        file.begins_with(first)
    }

    fn orf(sizes: Sizes, orientation: u16, header: &[u8], maker: &[u8]) -> Vec<u8> {
        let mut note = Tiffed::new(b"II");

        note.bytes = maker.to_vec();

        let picture = sizes.preview();
        let settings_at = note.bytes.len() as u32 + 2 + 12 + 4;
        let data_at = settings_at + 2 + 2 * 12 + 4;

        note.directory(&[(0x2020, 13, 1, settings_at)], 0);
        note.directory(
            &[
                (0x0101, LONG, 1, data_at),
                (0x0102, LONG, 1, picture.len() as u32),
            ],
            0,
        );
        note.data(&picture);

        let mut file = Tiffed::new(header);

        let note_at = file.data(&note.bytes);
        let exif = file.directory(&[(0x927c, UNDEFINED, note.bytes.len() as u32, note_at)], 0);
        let [at, length] = file.picture(&sizes.thumbnail());

        let second = file.directory(&[at, length], 0);
        let [at, length] = file.strip(&[7; 64]);

        let first = file.directory(
            &[
                at,
                (0x0112, SHORT, 1, u32::from(orientation)),
                length,
                (0x8769, LONG, 1, exif),
            ],
            second,
        );

        file.begins_with(first)
    }

    fn rw2(sizes: Sizes, orientation: u16) -> Vec<u8> {
        let mut file = Tiffed::new(b"IIU\0");

        let exif = [
            b"Exif\0\0".to_vec(),
            exif_with(orientation, &sizes.thumbnail()),
        ]
        .concat();
        let (width, height) = sizes.preview;

        let picture = painted(width, height, &[segment(0xe1, &exif)], |_, _| PREVIEW);
        let at = file.data(&picture);

        let first = file.directory(
            &[
                (0x002e, UNDEFINED, picture.len() as u32, at),
                (0x0112, SHORT, 1, u32::from(orientation)),
            ],
            0,
        );

        file.begins_with(first)
    }

    fn exif_with(orientation: u16, thumbnail: &[u8]) -> Vec<u8> {
        let mut exif = Tiffed::new(b"II*\0");

        exif.bytes.truncate(8);

        let [at, length] = exif.picture(thumbnail);

        let second = exif.directory(&[at, length], 0);
        let first = exif.directory(&[(0x0112, SHORT, 1, u32::from(orientation))], second);

        exif.begins_with(first)
    }

    fn raf(sizes: Sizes, orientation: u16) -> Vec<u8> {
        let exif = [
            b"Exif\0\0".to_vec(),
            exif_with(orientation, &sizes.thumbnail()),
        ]
        .concat();
        let (width, height) = sizes.whole;

        let picture = painted(width, height, &[segment(0xe1, &exif)], |_, _| WHOLE);
        let mut file = b"FUJIFILMCCD-RAW 0201".to_vec();

        file.resize(148, 0);
        file[84..88].copy_from_slice(&148_u32.to_be_bytes());
        file[88..92].copy_from_slice(&(picture.len() as u32).to_be_bytes());
        file.extend(picture);
        file.extend([7; 64]);
        file
    }

    fn iso(kind: &[u8; 4], body: &[&[u8]]) -> Vec<u8> {
        let body = body.concat();

        [&(body.len() as u32 + 8).to_be_bytes()[..], kind, &body].concat()
    }

    fn cr3(sizes: Sizes, orientation: u16) -> Vec<u8> {
        let mut told = Tiffed::new(b"II*\0");

        told.bytes.truncate(8);

        let first = told.directory(&[(0x0112, SHORT, 1, u32::from(orientation))], 0);
        let told = told.begins_with(first);
        let kind = iso(b"ftyp", &[b"crx \0\0\0\x01crx isom"]);
        let whole = sizes.whole();

        let movie = |whole_at: u64| {
            let thumbnail = sizes.thumbnail();
            let of_canon = iso(
                b"uuid",
                &[
                    &CANON,
                    &iso(b"CMT1", &[&told]),
                    &iso(b"THMB", &[&[0; 16], &thumbnail]),
                ],
            );
            let sizes_table = iso(
                b"stsz",
                &[
                    &[0; 4],
                    &(whole.len() as u32).to_be_bytes(),
                    &1_u32.to_be_bytes(),
                ],
            );
            let places = iso(
                b"co64",
                &[&[0; 4], &1_u32.to_be_bytes(), &whole_at.to_be_bytes()],
            );

            let track = iso(
                b"trak",
                &[&iso(
                    b"mdia",
                    &[&iso(b"minf", &[&iso(b"stbl", &[&sizes_table, &places])])],
                )],
            );

            iso(b"moov", &[&of_canon, &track])
        };
        let preview = iso(
            b"uuid",
            &[
                &CANON_PREVIEW,
                &[0, 0, 0, 0, 0, 0, 0, 1],
                &iso(b"PRVW", &[&[0; 16], &sizes.preview()]),
            ],
        );

        let whole_at = (kind.len() + movie(0).len() + preview.len() + 8) as u64;

        [kind, movie(whole_at), preview, iso(b"mdat", &[&whole])].concat()
    }

    fn older_orf(sizes: Sizes, orientation: u16) -> Vec<u8> {
        orf(sizes, orientation, b"MMOR", b"OLYMPUS\0II\x03\0")
    }

    fn every_kind(sizes: Sizes, orientation: u16) -> [(&'static str, Vec<u8>); 10] {
        [
            ("cr2", cr2(sizes, orientation)),
            ("cr3", cr3(sizes, orientation)),
            ("nef", nef(sizes, orientation)),
            ("arw", arw(sizes, orientation)),
            ("dng", dng(sizes, orientation)),
            ("raf", raf(sizes, orientation)),
            (
                "orf",
                orf(sizes, orientation, b"IIRO", b"OLYMPUS\0II\x03\0"),
            ),
            (
                "om",
                orf(sizes, orientation, b"IIRS", b"OM SYSTEM\0\0\0II\x04\0"),
            ),
            ("rw2", rw2(sizes, orientation)),
            ("pef", pef(sizes, orientation)),
        ]
    }

    fn largest_of(name: &str) -> (i32, i32) {
        match name {
            "orf" | "om" | "rw2" => (320, 240),
            _ => (640, 480),
        }
    }

    pub(crate) fn a_raw_file() -> Vec<u8> {
        arw(AS_A_CAMERA, TURNED_RIGHT)
    }

    fn read(bytes: &[u8]) -> Option<Raw> {
        raw_in(&mut Cursor::new(bytes))
    }

    fn shown(bytes: &[u8], side: u32) -> Option<Small> {
        read(bytes)?.preview(&mut Cursor::new(bytes), side, u64::MAX)
    }

    fn what_is_shown(bytes: &[u8], side: u32) -> (i32, i32, u8) {
        let small = shown(bytes, side).unwrap();

        (
            small.pixels.size.width,
            small.pixels.size.height,
            small.pixels.bytes[0],
        )
    }

    #[test]
    fn each_kind_of_raw_file_is_shown_by_the_smallest_picture_large_enough_for_the_size_asked() {
        for (name, bytes) in every_kind(AS_A_CAMERA, UPRIGHT) {
            let of_the_thumbnail = what_is_shown(&bytes, 128);
            let of_the_preview = what_is_shown(&bytes, 256);
            let of_the_whole = what_is_shown(&bytes, 1024);

            let (thumbnail, preview, whole) = match name {
                "cr2" => (THUMBNAIL, WHOLE, WHOLE),
                "raf" => (THUMBNAIL, WHOLE, WHOLE),
                "nef" => (PREVIEW, PREVIEW, WHOLE),
                "dng" => (PREVIEW, PREVIEW, WHOLE),
                "orf" | "om" | "rw2" => (THUMBNAIL, PREVIEW, PREVIEW),
                _ => (THUMBNAIL, PREVIEW, WHOLE),
            };
            let largest = largest_of(name);

            assert_eq!(of_the_thumbnail, (128, 96, thumbnail), "{name}");
            assert_eq!(of_the_preview, (256, 192, preview), "{name}");
            assert_eq!(of_the_whole, (largest.0, largest.1, whole), "{name}");
        }

        assert_eq!(
            what_is_shown(&older_pef(AS_A_CAMERA), 256),
            (256, 192, PREVIEW)
        );
        assert_eq!(
            what_is_shown(&older_orf(AS_A_CAMERA, UPRIGHT), 256),
            (256, 192, PREVIEW)
        );
    }

    const OF_A_COLOUR: [u8; 3] = [150, 54, 34];

    fn said_in_a_directory(file: &mut Tiffed, space: u32, index: &[u8; 4]) -> u32 {
        let index = u32::from_ne_bytes(*index);
        let index = if file.is_little {
            index.to_le()
        } else {
            index.to_be()
        };
        let option = file.directory(&[(0x0001, ASCII, 4, index)], 0);

        file.directory(&[(0xa001, SHORT, 1, space), (0xa005, LONG, 1, option)], 0)
    }

    fn raw_that_says(space: u32, index: &[u8; 4], jpeg: &[u8]) -> Vec<u8> {
        let mut file = Tiffed::new(b"II*\0");

        let exif = said_in_a_directory(&mut file, space, index);
        let sensor = file.sensor(&[7; 64]);
        let [at, length] = file.picture(jpeg);

        let first = file.directory(
            &[
                (0x014a, LONG, 1, sensor),
                at,
                length,
                (0x8769, LONG, 1, exif),
            ],
            0,
        );

        file.begins_with(first)
    }

    fn cr3_that_says(index: &[u8; 4], jpeg: &[u8]) -> Vec<u8> {
        let mut told = Tiffed::new(b"II*\0");

        told.bytes.truncate(8);

        let first = said_in_a_directory(&mut told, 0xffff, index);
        let told = told.begins_with(first);
        let of_canon = iso(
            b"uuid",
            &[
                &CANON,
                &iso(b"CMT2", &[&told]),
                &iso(b"THMB", &[&[0; 16], jpeg]),
            ],
        );

        [
            iso(b"ftyp", &[b"crx \0\0\0\x01crx isom"]),
            iso(b"moov", &[&of_canon]),
        ]
        .concat()
    }

    #[test]
    fn a_raw_file_that_says_adobe_rgb_by_exif_alone_is_shown_in_those_colours() {
        let jpeg = coloured(16, 8, &[], OF_A_COLOUR);
        let as_srgb = of_a_jpeg(&jpeg, Unsaid::Srgb).unwrap();
        let as_adobe = of_a_jpeg(&jpeg, Unsaid::AdobeRgb).unwrap();
        let folder = scratch("raw-in-adobe-rgb");
        let path = folder.join("a");

        assert_ne!(as_srgb, as_adobe);

        for (file, expected) in [
            (raw_that_says(0xffff, b"R03\0", &jpeg), &as_adobe),
            (raw_that_says(2, b"R98\0", &jpeg), &as_adobe),
            (cr3_that_says(b"R03\0", &jpeg), &as_adobe),
            (raw_that_says(1, b"R03\0", &jpeg), &as_srgb),
            (raw_that_says(0xffff, b"R98\0", &jpeg), &as_srgb),
            (cr3_that_says(b"R98\0", &jpeg), &as_srgb),
        ] {
            fs::write(&path, file).unwrap();

            assert_eq!(&look(&path, 16).unwrap().pixels, expected);
            assert_eq!(&preview(&path, 16, false).unwrap(), expected);
            assert_eq!(&first_preview(&path, 16).unwrap(), expected);
        }

        fs::write(&path, raw_that_says(2, b"R03\0", &jpeg)).unwrap();

        let wider = read_with_colours(&path);

        assert_eq!(
            wider.colours().map(|colours| colours.primaries),
            Some(Primaries::ADOBE_RGB)
        );
        assert_eq!(
            wider.bytes[..],
            of_a_jpeg(&jpeg, Unsaid::Srgb).unwrap().bytes
        );

        fs::remove_dir_all(folder).unwrap();
    }

    fn read_with_colours(path: &Path) -> Picture {
        let wanted = Wanted {
            side: 16,
            apart: 4096,
            with_the_large: false,
            with_colours: true,
            headroom: Headroom::NONE,
        };

        seen(path, wanted, &Call::default()).unwrap().kept[0].clone()
    }

    fn words(file: &mut Tiffed, number: u16, text: &str) -> (u16, u16, u32, u32) {
        let bytes = [text.as_bytes(), b"\0"].concat();

        (number, ASCII, bytes.len() as u32, file.data(&bytes))
    }

    fn share(file: &mut Tiffed, number: u16, top: u32, bottom: u32) -> (u16, u16, u32, u32) {
        (number, 5, 1, file.longs(&[top, bottom]))
    }

    fn of_the_camera(file: &mut Tiffed) -> [(u16, u16, u32, u32); 3] {
        [
            words(file, 0x010f, "Canon"),
            words(file, 0x0110, "Canon EOS R6"),
            words(file, 0x0132, "2026:08:13 08:00:00"),
        ]
    }

    fn of_the_exposure(file: &mut Tiffed) -> Vec<(u16, u16, u32, u32)> {
        vec![
            share(file, 0x829a, 1, 500),
            share(file, 0x829d, 8, 1),
            (0x8827, SHORT, 1, 100),
            words(file, 0x9003, "2026:08:12 19:42:07"),
            (0xa002, LONG, 1, 6000),
            (0xa003, LONG, 1, 4000),
            words(file, 0xa434, "RF 24-105 mm"),
        ]
    }

    fn told_in_a_tiff(header: &[u8], sizes: Sizes) -> Vec<u8> {
        let mut file = Tiffed::new(header);

        let exposure = of_the_exposure(&mut file);
        let exif = file.directory(&exposure, 0);
        let [make, model, changed] = of_the_camera(&mut file);
        let sensor = file.sensor(&[7; 64]);
        let [at, length] = file.picture(&sizes.thumbnail());

        let first = file.directory(
            &[
                make,
                model,
                (0x0112, SHORT, 1, u32::from(TURNED_RIGHT)),
                changed,
                (0x014a, LONG, 1, sensor),
                at,
                length,
                (0x8769, LONG, 1, exif),
            ],
            0,
        );

        file.begins_with(first)
    }

    fn tiff_of(tags: impl FnOnce(&mut Tiffed) -> Vec<(u16, u16, u32, u32)>) -> Vec<u8> {
        let mut told = Tiffed::new(b"II*\0");

        told.bytes.truncate(8);

        let tags = tags(&mut told);
        let first = told.directory(&tags, 0);

        told.begins_with(first)
    }

    fn told_in_a_cr3(sizes: Sizes) -> Vec<u8> {
        let main = tiff_of(|file| {
            let mut tags = of_the_camera(file).to_vec();

            tags.push((0x0112, SHORT, 1, u32::from(TURNED_RIGHT)));
            tags
        });
        let exif = tiff_of(of_the_exposure);

        let of_canon = iso(
            b"uuid",
            &[
                &CANON,
                &iso(b"CMT1", &[&main]),
                &iso(b"CMT2", &[&exif]),
                &iso(b"THMB", &[&[0; 16], &sizes.thumbnail()]),
            ],
        );

        [
            iso(b"ftyp", &[b"crx \0\0\0\x01crx isom"]),
            iso(b"moov", &[&of_canon]),
        ]
        .concat()
    }

    #[test]
    fn what_a_camera_wrote_is_told_of_its_raw_files_wherever_each_kind_keeps_it() {
        let taken = |minute| Taken {
            year: 2026,
            month: 8,
            day: 12,
            hour: 19,
            minute,
        };

        for (name, bytes) in [
            ("little end first", told_in_a_tiff(b"II*\0", AS_A_CAMERA)),
            ("big end first", told_in_a_tiff(b"MM\0*", AS_A_CAMERA)),
            ("cr3", told_in_a_cr3(AS_A_CAMERA)),
        ] {
            let shot = shot_in(&mut Cursor::new(&bytes));

            assert_eq!(shot.camera().as_deref(), Some("Canon EOS R6"), "{name}");
            assert_eq!(shot.lens.as_deref(), Some("RF 24-105 mm"), "{name}");
            assert_eq!(shot.exposure, Some((1, 500)), "{name}");
            assert_eq!(shot.f_number, Some((8, 1)), "{name}");
            assert_eq!(shot.iso, Some(100), "{name}");
            assert_eq!(shot.taken, Some(taken(42)), "{name}");
            assert_eq!(shot.size, Some((4000, 6000)), "{name}");
        }
    }

    #[test]
    fn what_a_raw_file_does_not_say_itself_is_told_by_the_picture_it_carries() {
        for (name, bytes) in [
            ("raf", raf(AS_A_CAMERA, TURNED_RIGHT)),
            ("rw2", rw2(AS_A_CAMERA, TURNED_RIGHT)),
        ] {
            let of_the_carried = if name == "raf" {
                AS_A_CAMERA.whole
            } else {
                AS_A_CAMERA.preview
            };
            let shot = shot_in(&mut Cursor::new(&bytes));

            assert_eq!(
                shot.size,
                Some((of_the_carried.1.into(), of_the_carried.0.into())),
                "{name}"
            );
        }

        let mut carried = Tiffed::new(b"II*\0");

        carried.bytes.truncate(8);

        let [make, model, _] = of_the_camera(&mut carried);

        let first = carried.directory(&[make, model], 0);
        let exif = [b"Exif\0\0".to_vec(), carried.begins_with(first)].concat();
        let picture = painted(640, 480, &[segment(0xe1, &exif)], |_, _| WHOLE);
        let mut file = raf(TINY, UPRIGHT);

        file.truncate(148);
        file[88..92].copy_from_slice(&(picture.len() as u32).to_be_bytes());
        file.extend(picture);

        let shot = shot_in(&mut Cursor::new(&file));

        assert_eq!(shot.camera().as_deref(), Some("Canon EOS R6"));
        assert_eq!(shot.size, Some((640, 480)));
    }

    #[test]
    fn a_raw_file_is_stood_up_as_the_camera_was_held() {
        for (name, bytes) in every_kind(AS_A_CAMERA, TURNED_RIGHT) {
            let small = shown(&bytes, 128).unwrap();

            assert_eq!(
                (small.pixels.size.width, small.pixels.size.height),
                (96, 128),
                "{name}"
            );
            assert!(small.whole.height > small.whole.width, "{name}");
            assert_eq!(
                read(&bytes).unwrap().largest().unwrap().turn,
                Turn::of(6),
                "{name}"
            );
        }
    }

    #[test]
    fn the_whole_picture_of_a_raw_file_is_the_largest_it_carries() {
        for (name, bytes) in every_kind(AS_A_CAMERA, UPRIGHT) {
            let Place { at, length, .. } = read(&bytes).unwrap().largest().unwrap();

            let carried = &bytes[at as usize..][..length as usize];
            let largest = largest_of(name);
            let size = crate::read::jpeg_size(carried).unwrap();

            assert_eq!((size.width, size.height), largest, "{name}");
        }
    }

    #[test]
    fn a_raw_file_is_looked_at_and_previewed_from_its_path() {
        let folder = scratch("raw-looked");
        let path = folder.join("a.arw");

        fs::write(&path, a_raw_file()).unwrap();

        let looked = look(&path, 16).unwrap();
        let small = preview(&path, 128, false).unwrap();
        let far = preview(&path, 128, true).unwrap();

        fs::remove_dir_all(folder).unwrap();

        assert!(looked.is_only_looked_at);
        assert!(!looked.is_moving);
        assert_eq!(looked.grid, None);
        assert_eq!(
            (looked.pixels.size.width, looked.pixels.size.height),
            (480, 640)
        );
        assert_eq!(looked.pixels.bytes[0], WHOLE);
        assert_eq!(small, far);
        assert_eq!((small.size.width, small.size.height), (96, 128));
    }

    #[test]
    fn a_raw_file_that_carries_no_picture_is_told_so() {
        let folder = scratch("raw-without");
        let path = folder.join("a.dng");
        let mut file = Tiffed::new(b"II*\0");

        let raw = file.sensor(&[7; 64]);

        fs::write(&path, file.begins_with(raw)).unwrap();

        let previewed = preview(&path, 128, false);
        let looked = look(&path, 16);

        fs::remove_dir_all(folder).unwrap();

        assert!(matches!(previewed, Err(Error::NoPictureCarried { .. })));
        assert!(matches!(looked, Err(Error::Unknown)));
    }

    #[test]
    fn a_tiff_picture_that_no_sensor_wrote_is_no_raw_file() {
        let mut file = Tiffed::new(b"II*\0");

        let [at, length] = file.picture(&AS_A_CAMERA.thumbnail());

        let second = file.directory(&[at, length], 0);
        let [at, length] = file.strip(&[9; 64]);

        let first = file.directory(&[(0x0106, SHORT, 1, 2), at, length], second);

        assert!(read(&file.begins_with(first)).is_none());
    }

    #[test]
    fn no_more_of_a_raw_file_is_read_than_leads_to_the_picture_taken() {
        for (name, mut bytes) in every_kind(AS_A_CAMERA, UPRIGHT) {
            let carried = bytes.len() as u64;

            bytes.resize(16 << 20, 7);

            let mut from = Counted {
                inner: Cursor::new(&bytes),
                read: 0,
            };

            let raw = raw_in(&mut from).unwrap();

            assert!(raw.preview(&mut from, 128, u64::MAX).is_some(), "{name}");
            assert!(from.read < carried, "{name}: {} of {carried}", from.read);
        }
    }

    #[test]
    fn a_small_picture_of_a_raw_file_is_there_first_and_never_a_very_large_one() {
        let large = Sizes {
            whole: (2400, 1800),
            ..AS_A_CAMERA
        };
        let first = |bytes: &[u8], side| {
            let raw = read(bytes).unwrap();
            let small = raw.first(&mut Cursor::new(bytes), side).unwrap();

            small.pixels.bytes[0]
        };

        assert_eq!(first(&cr2(large, UPRIGHT), 1024), THUMBNAIL);
        assert_eq!(first(&arw(large, UPRIGHT), 1024), PREVIEW);
        assert_eq!(first(&arw(large, UPRIGHT), 128), THUMBNAIL);
    }

    #[test]
    fn what_is_too_large_to_be_read_from_far_away_is_left() {
        let bytes = cr2(AS_A_CAMERA, UPRIGHT);
        let thumbnail = AS_A_CAMERA.thumbnail().len() as u64;
        let raw = read(&bytes).unwrap();

        let shown = |side| raw.preview(&mut Cursor::new(&bytes), side, thumbnail);

        assert!(shown(128).is_some());
        assert!(shown(256).is_none());
    }

    #[test]
    fn a_raw_file_that_is_cut_off_or_spoilt_anywhere_is_read_without_a_fault() {
        let others = [
            ("aoc", older_pef(TINY)),
            ("mmor", older_orf(TINY, TURNED_RIGHT)),
        ];

        for (name, whole) in every_kind(TINY, TURNED_RIGHT).into_iter().chain(others) {
            assert!(shown(&whole, 16).is_some(), "{name}");

            for length in 0..whole.len() {
                shown(&whole[..length], 16);
                shot_in(&mut Cursor::new(&whole[..length]));
            }

            for place in 0..whole.len() {
                for spoilt in [0x00, 0x80, 0xff] {
                    let mut bytes = whole.clone();

                    bytes[place] = spoilt;
                    shown(&bytes, 64);
                    shot_in(&mut Cursor::new(&bytes));
                }
            }
        }
    }

    #[test]
    fn directories_that_lead_to_one_another_end() {
        let mut file = Tiffed::new(b"II*\0");

        let [at, length] = file.picture(&AS_A_CAMERA.thumbnail());
        let first_at = file.bytes.len() as u32;
        let second_at = first_at + 2 + 5 * 12 + 4;

        let first = file.directory(
            &[
                (0x014a, LONG, 1, second_at),
                at,
                length,
                (0x8769, LONG, 1, first_at),
                (0xc612, 1, 4, 0x0104_0000),
            ],
            second_at,
        );

        file.directory(
            &[(0x014a, LONG, 1, first_at), (0x8769, LONG, 1, second_at)],
            first_at,
        );

        let bytes = file.begins_with(first);

        assert!(shown(&bytes, 128).is_some());
    }

    #[test]
    fn places_and_counts_that_claim_more_than_there_is_are_passed_over() {
        let mut file = Tiffed::new(b"II*\0");

        let first = file.directory(
            &[
                (0x0111, LONG, 1, u32::MAX),
                (0x0117, LONG, 1, u32::MAX),
                (0x0201, LONG, 1, 8),
                (0x0202, LONG, 1, u32::MAX),
                (0x002e, UNDEFINED, u32::MAX, u32::MAX),
                (0x014a, LONG, u32::MAX, u32::MAX),
                (0x8769, LONG, 1, u32::MAX),
                (0x927c, UNDEFINED, u32::MAX, u32::MAX),
                (0xc612, 1, 4, 0x0104_0000),
            ],
            u32::MAX,
        );
        let huge = file.begins_with(first);
        let endless_boxes = [
            iso(b"ftyp", &[b"crx "]),
            1_u32.to_be_bytes().to_vec(),
            b"moov".to_vec(),
            u64::MAX.to_be_bytes().to_vec(),
            [0; 4].to_vec(),
            b"uuid".to_vec(),
        ]
        .concat();
        let many_boxes = [iso(b"ftyp", &[b"crx "]), iso(b"free", &[]).repeat(100_000)].concat();
        let mut far = raf(TINY, UPRIGHT);

        far[84..92].copy_from_slice(&[0xff; 8]);

        for bytes in [huge, endless_boxes, many_boxes, far] {
            assert!(shown(&bytes, 128).is_none());
        }
    }
}
