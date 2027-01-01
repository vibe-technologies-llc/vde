use std::io::Cursor;

use png::{BitDepth, ColorType, Limits, Transformations};
use vde_core::{Rect, Size};

use crate::{
    error::{Error, Result},
    parts::{self, PNG_SIGNATURE, Part, append_to_a_png},
    read::{MOST_BYTES, MOST_PIXELS, sized},
    shot::{EXIF, shot_in},
    turn::{Side, Turn},
    turning::exif,
};

enum Renewed {
    Kept,
    Left,
    Written([u8; 4], Vec<u8>),
}

struct Frame {
    control: Option<usize>,
    area: Rect,
    data: Vec<u8>,
    held_in: Vec<usize>,
}

struct Header {
    size: Size,
    depth_and_colour: [u8; 2],
    interlace: u8,
}

#[derive(Debug)]
pub(crate) struct Stored {
    pub(crate) size: Size,
    colour: ColorType,
    depth: BitDepth,
    palette: Option<Vec<u8>>,
    raw: Vec<u8>,
}

impl Header {
    fn read(body: &[u8]) -> Option<Self> {
        let [a, b, c, d, e, f, g, h, depth, colour, _, _, interlace] = *body.first_chunk()?;
        let side = |bytes| usize::try_from(u32::from_be_bytes(bytes)).ok();

        Some(Self {
            size: sized(side([a, b, c, d])?, side([e, f, g, h])?).ok()?,
            depth_and_colour: [depth, colour],
            interlace,
        })
    }

    fn written(&self, size: Size, interlace: u8) -> Vec<u8> {
        [
            &size.width.unsigned_abs().to_be_bytes()[..],
            &size.height.unsigned_abs().to_be_bytes(),
            &self.depth_and_colour,
            &[0, 0, interlace],
        ]
        .concat()
    }
}

impl Frame {
    fn turned(&self, header: &Header, palette: Option<&[u8]>, turn: Turn) -> Result<Vec<u8>> {
        let mut alone = PNG_SIGNATURE.to_vec();

        append_to_a_png(
            &mut alone,
            *b"IHDR",
            &header.written(self.area.size, header.interlace),
        );

        if let Some(palette) = palette {
            append_to_a_png(&mut alone, *b"PLTE", palette);
        }

        append_to_a_png(&mut alone, *b"IDAT", &self.data);
        append_to_a_png(&mut alone, *b"IEND", &[]);

        let new = stored(&alone)?.turned(turn).encoded()?;

        Ok(parts::of_a_png(&new)
            .filter(|part| &part.kind == b"IDAT")
            .flat_map(|part| &new[part.body])
            .copied()
            .collect())
    }
}

impl Stored {
    pub(crate) fn turned(&self, turn: Turn) -> Self {
        let bits = self.colour.samples() * self.depth as usize;
        let size = turn.size_of(self.size);
        let (wide, tall) = (self.size.width as usize, self.size.height as usize);

        let raw = match bits {
            8 => laid::<1>(&self.raw, wide, turn),
            16 => laid::<2>(&self.raw, wide, turn),
            24 => laid::<3>(&self.raw, wide, turn),
            32 => laid::<4>(&self.raw, wide, turn),
            48 => laid::<6>(&self.raw, wide, turn),
            64 => laid::<8>(&self.raw, wide, turn),

            _ => {
                let apart = unpacked(&self.raw, wide, tall, bits);

                packed(&laid::<1>(&apart, wide, turn), size.width as usize, bits)
            }
        };

        Self {
            size,
            colour: self.colour,
            depth: self.depth,
            palette: self.palette.clone(),
            raw,
        }
    }

    pub(crate) fn cut(&self, part: Rect) -> Self {
        let bits = self.colour.samples() * self.depth as usize;
        let (wide, tall) = (self.size.width as usize, self.size.height as usize);

        let raw = if bits < 8 {
            let apart = unpacked(&self.raw, wide, tall, bits);

            packed(
                &cut_from(&apart, wide, 1, part),
                part.size.width as usize,
                bits,
            )
        } else {
            cut_from(&self.raw, wide, bits / 8, part)
        };

        Self {
            size: part.size,
            colour: self.colour,
            depth: self.depth,
            palette: self.palette.clone(),
            raw,
        }
    }

    pub(crate) fn encoded(&self) -> Result<Vec<u8>> {
        let failed = |source| Error::PngNotWritten {
            source: Box::new(source),
        };
        let mut bytes = Vec::new();

        let mut encoder = png::Encoder::new(
            &mut bytes,
            self.size.width.unsigned_abs(),
            self.size.height.unsigned_abs(),
        );

        encoder.set_color(self.colour);
        encoder.set_depth(self.depth);

        if let Some(palette) = &self.palette {
            encoder.set_palette(palette.as_slice());
        }

        let mut writer = encoder.write_header().map_err(failed)?;

        writer.write_image_data(&self.raw).map_err(failed)?;
        writer.finish().map_err(failed)?;

        Ok(bytes)
    }
}

pub(super) fn turned(bytes: &[u8], side: Side) -> Result<Option<Vec<u8>>> {
    let parts: Vec<Part> = parts::of_a_png(bytes)
        .scan(false, |has_ended, part| {
            let is_wanted = !*has_ended;

            *has_ended |= &part.kind == b"IEND";
            is_wanted.then_some(part)
        })
        .collect();
    let can_be_turned = parts.first().is_some_and(|part| &part.kind == b"IHDR")
        && parts.last().is_some_and(|part| &part.kind == b"IEND")
        && parts.iter().all(|part| part.is_whole)
        && parts.iter().all(|part| {
            is_ancillary(part.kind) || [b"IHDR", b"PLTE", b"IDAT", b"IEND"].contains(&&part.kind)
        });

    if !can_be_turned {
        return Ok(None);
    }

    let held = shot_in(&mut Cursor::new(bytes)).turn;
    let turn = held.then(side);
    let is_animated = parts.iter().any(|part| &part.kind == b"acTL");

    let renewed = if is_animated {
        of_the_frames(bytes, &parts, turn)?
    } else {
        Some(of_the_one_picture(bytes, &parts, turn)?)
    };
    let Some(renewed) = renewed else {
        return Ok(None);
    };

    let mut turned = PNG_SIGNATURE.to_vec();
    let mut number: u32 = 0;

    for (part, renewed) in parts.iter().zip(renewed) {
        let whole = &bytes[part.start..part.end];
        let body = &bytes[part.body.clone()];

        match renewed {
            Renewed::Kept => {}
            Renewed::Left => continue,

            Renewed::Written(kind, mut new) => {
                if [*b"fcTL", *b"fdAT"].contains(&kind) {
                    new[..4].copy_from_slice(&number.to_be_bytes());
                    number += 1;
                }

                append_to_a_png(&mut turned, kind, &new);
                continue;
            }
        }

        match &part.kind {
            b"acTL" => turned.extend(whole),

            b"pHYs" | b"sCAL" if turn.swaps_sides => match with_sides_swapped(part.kind, body) {
                Some(swapped) => append_to_a_png(&mut turned, part.kind, &swapped),
                None => turned.extend(whole),
            },

            b"eXIf" => {
                let prefix = if body.starts_with(EXIF) {
                    EXIF.len()
                } else {
                    0
                };

                match exif::set_to(&body[prefix..], Turn::default()) {
                    Some(upright) => {
                        append_to_a_png(
                            &mut turned,
                            part.kind,
                            &[&body[..prefix], &upright].concat(),
                        );
                    }

                    None if held == Turn::default() => turned.extend(whole),
                    None => {}
                }
            }

            kind => {
                if is_still_true(*kind) {
                    turned.extend(whole);
                }
            }
        }
    }

    if let Some(end) = parts.last() {
        turned.extend(&bytes[end.end..]);
    }

    Ok(Some(turned))
}

fn of_the_one_picture(bytes: &[u8], parts: &[Part], turn: Turn) -> Result<Vec<Renewed>> {
    let new = stored(bytes)?.turned(turn).encoded()?;

    let new_parts: Vec<Part> = parts::of_a_png(&new).collect();
    let of_kind = |kind: [u8; 4]| {
        new_parts
            .iter()
            .filter(|part| part.kind == kind)
            .flat_map(|part| &new[part.body.clone()])
            .copied()
            .collect()
    };
    let mut has_the_picture = false;

    Ok(parts
        .iter()
        .map(|part| match &part.kind {
            b"IHDR" => Renewed::Written(part.kind, of_kind(part.kind)),

            b"IDAT" if std::mem::replace(&mut has_the_picture, true) => Renewed::Left,
            b"IDAT" => Renewed::Written(part.kind, of_kind(part.kind)),
            _ => Renewed::Kept,
        })
        .collect())
}

fn of_the_frames(bytes: &[u8], parts: &[Part], turn: Turn) -> Result<Option<Vec<Renewed>>> {
    let Some((header, frames)) = frames_of(bytes, parts) else {
        return Ok(None);
    };
    let palette = parts
        .iter()
        .find(|part| &part.kind == b"PLTE")
        .map(|part| &bytes[part.body.clone()]);
    let size = turn.size_of(header.size);
    let mut pixels_left = 16 * MOST_PIXELS;
    let mut renewed: Vec<Renewed> = parts.iter().map(|_| Renewed::Kept).collect();

    renewed[0] = Renewed::Written(*b"IHDR", header.written(size, 0));

    for frame in frames {
        let Frame {
            control,
            area,
            ref held_in,
            ..
        } = frame;

        let count = area.size.width as usize * area.size.height as usize;

        let Some(left) = pixels_left.checked_sub(count) else {
            return Ok(None);
        };

        pixels_left = left;

        if let Some(at) = control {
            let old = &bytes[parts[at].body.clone()];
            let seen = turn.seen(area, header.size);
            let mut new = old.to_vec();

            for (into, number) in new[4..20].as_chunks_mut::<4>().0.iter_mut().zip([
                seen.size.width,
                seen.size.height,
                seen.origin.x,
                seen.origin.y,
            ]) {
                *into = number.unsigned_abs().to_be_bytes();
            }

            renewed[at] = Renewed::Written(*b"fcTL", new);
        }

        let data = frame.turned(&header, palette, turn)?;

        for (place, at) in held_in.iter().enumerate() {
            renewed[*at] = match (place, &parts[*at].kind) {
                (0, b"IDAT") => Renewed::Written(*b"IDAT", data.clone()),
                (0, _) => Renewed::Written(*b"fdAT", [&[0; 4][..], &data].concat()),
                _ => Renewed::Left,
            };
        }
    }

    Ok(Some(renewed))
}

fn frames_of(bytes: &[u8], parts: &[Part]) -> Option<(Header, Vec<Frame>)> {
    const CONTROL: usize = 26;

    let header = Header::read(&bytes[parts.first()?.body.clone()])?;
    let canvas = Rect {
        size: header.size,
        ..Rect::default()
    };
    let mut frames: Vec<Frame> = Vec::new();

    for (at, part) in parts.iter().enumerate() {
        let body = &bytes[part.body.clone()];

        match &part.kind {
            b"fcTL" => {
                let body: &[u8; CONTROL] = body.try_into().ok()?;

                let number =
                    |at: usize| i32::try_from(u32::from_be_bytes(*body[at..].first_chunk()?)).ok();
                let (width, height) = (number(4)?, number(8)?);

                let area = Rect::new(number(12)?, number(16)?, width, height);
                let is_within = width > 0
                    && height > 0
                    && area.origin.x.checked_add(width)? <= header.size.width
                    && area.origin.y.checked_add(height)? <= header.size.height;

                is_within.then_some(())?;
                frames.push(Frame {
                    control: Some(at),
                    area,
                    data: Vec::new(),
                    held_in: Vec::new(),
                });
            }

            b"IDAT" => {
                if frames.is_empty() {
                    frames.push(Frame {
                        control: None,
                        area: canvas,
                        data: Vec::new(),
                        held_in: Vec::new(),
                    });
                }

                let frame = frames.last_mut().filter(|frame| frame.area == canvas)?;

                frame.data.extend(body);
                frame.held_in.push(at);
            }

            b"fdAT" => {
                let frame = frames.last_mut()?;

                frame.data.extend(body.get(4..)?);
                frame.held_in.push(at);
            }

            _ => {}
        }
    }

    let are_whole = frames.iter().all(|frame| !frame.held_in.is_empty());

    are_whole.then_some((header, frames))
}

pub(crate) fn with_sides_swapped(kind: [u8; 4], body: &[u8]) -> Option<Vec<u8>> {
    match &kind {
        b"pHYs" if body.len() == 9 => Some([&body[4..8], &body[..4], &body[8..]].concat()),
        b"sCAL" => swapped_scale(body),
        _ => None,
    }
}

pub(crate) fn stored(bytes: &[u8]) -> Result<Stored> {
    let failed = |source| Error::Png {
        source: Box::new(source),
    };
    let limits = Limits {
        bytes: MOST_BYTES as usize,
    };
    let mut decoder = png::Decoder::new_with_limits(Cursor::new(bytes), limits);

    decoder.set_transformations(Transformations::IDENTITY);

    let mut reader = decoder.read_info().map_err(failed)?;

    let info = reader.info();

    let size = sized(info.width as usize, info.height as usize)?;
    let (colour, depth) = (info.color_type, info.bit_depth);
    let palette = info.palette.as_ref().map(|palette| palette.to_vec());
    let length = reader
        .output_buffer_size()
        .filter(|length| *length <= MOST_PIXELS * 4)
        .ok_or(Error::TooLarge { size })?;
    let mut raw = vec![0; length];

    reader.next_frame(&mut raw).map_err(failed)?;
    reader.finish().map_err(failed)?;

    Ok(Stored {
        size,
        colour,
        depth,
        palette,
        raw,
    })
}

fn laid<const N: usize>(raw: &[u8], wide: usize, turn: Turn) -> Vec<u8> {
    let mut laid = vec![0; raw.len()];

    turn.lay(raw.as_chunks::<N>().0, wide, laid.as_chunks_mut::<N>().0);
    laid
}

fn cut_from(raw: &[u8], wide: usize, pixel: usize, part: Rect) -> Vec<u8> {
    let (left, taken) = (
        part.origin.x as usize * pixel,
        part.size.width as usize * pixel,
    );

    raw.chunks(wide * pixel)
        .skip(part.origin.y as usize)
        .take(part.size.height as usize)
        .flat_map(|row| &row[left..left + taken])
        .copied()
        .collect()
}

fn unpacked(raw: &[u8], wide: usize, tall: usize, bits: usize) -> Vec<u8> {
    let line = (wide * bits).div_ceil(8);
    let mask = u8::MAX >> (8 - bits);

    raw.chunks(line)
        .take(tall)
        .flat_map(|row| {
            (0..wide).map(move |x| {
                let at = x * bits;

                (row[at / 8] >> (8 - bits - at % 8)) & mask
            })
        })
        .collect()
}

fn packed(apart: &[u8], wide: usize, bits: usize) -> Vec<u8> {
    apart
        .chunks(wide)
        .flat_map(|row| {
            row.chunks(8 / bits).map(|together| {
                together.iter().enumerate().fold(0, |byte, (place, value)| {
                    byte | value << (8 - bits - place * bits)
                })
            })
        })
        .collect()
}

fn is_ancillary(kind: [u8; 4]) -> bool {
    kind[0].is_ascii_lowercase()
}

fn is_still_true(kind: [u8; 4]) -> bool {
    const KNOWN: [&[u8; 4]; 19] = [
        b"PLTE", b"IEND", b"cHRM", b"gAMA", b"iCCP", b"sBIT", b"sRGB", b"cICP", b"mDCV", b"cLLI",
        b"bKGD", b"hIST", b"tRNS", b"pHYs", b"sPLT", b"tIME", b"sCAL", b"oFFs", b"pCAL",
    ];
    const WORDS: [&[u8; 4]; 4] = [b"tEXt", b"zTXt", b"iTXt", b"sTER"];

    let is_safe_to_copy = kind[3].is_ascii_lowercase();

    is_safe_to_copy || KNOWN.contains(&&kind) || WORDS.contains(&&kind)
}

fn swapped_scale(body: &[u8]) -> Option<Vec<u8>> {
    let (unit, numbers) = body.split_first()?;
    let middle = numbers.iter().position(|byte| *byte == 0)?;

    let (width, height) = (&numbers[..middle], &numbers[middle + 1..]);

    Some([&[*unit][..], height, &[0], width].concat())
}
