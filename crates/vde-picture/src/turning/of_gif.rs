use std::{borrow::Cow, io::Cursor, num::NonZeroU64, ops::Range};

use gif::{ColorOutput, DecodeOptions, Decoder, MemoryLimit};
use vde_core::Size;

use crate::{
    error::{Error, Result},
    read::{MOST_BYTES, MOST_PIXELS, sized},
    turn::{Side, Turn},
};

const SCREEN_ENDS: usize = 13;
const HAS_A_PALETTE: u8 = 0x80;

#[derive(Clone, Copy, Debug)]
struct Area {
    left: usize,
    top: usize,
    width: usize,
    height: usize,
}

#[derive(Debug)]
struct Image {
    area: Area,
    flags: u8,
    palette: Range<usize>,
}

#[derive(Debug)]
enum Block {
    Kept(Range<usize>),
    Image(Image),
    Text(Range<usize>),
}

#[derive(Debug)]
struct Blocks {
    all: Vec<Block>,
    trailer: usize,
}

impl Area {
    fn within(self, canvas: Size) -> Option<Self> {
        let (wide, tall) = (canvas.width as usize, canvas.height as usize);
        let width = self.width.min(wide.saturating_sub(self.left));
        let height = self.height.min(tall.saturating_sub(self.top));

        (width > 0 && height > 0).then_some(Self {
            width,
            height,
            ..self
        })
    }

    fn turned(self, side: Side, canvas: Size) -> Self {
        let (wide, tall) = (canvas.width as usize, canvas.height as usize);

        let (left, top) = match side {
            Side::Right => (tall - self.top - self.height, self.left),
            Side::Left => (self.top, wide - self.left - self.width),
        };

        Self {
            left,
            top,
            width: self.height,
            height: self.width,
        }
    }
}

pub(super) fn turned(bytes: &[u8], side: Side) -> Result<Option<Vec<u8>>> {
    let (Some(blocks), Some(screen)) = (blocks_of(bytes), bytes.get(..SCREEN_ENDS)) else {
        return Ok(None);
    };
    let Some(first) = blocks.all.iter().find_map(|block| match block {
        Block::Image(image) => Some(image.area),
        Block::Kept(_) | Block::Text(_) => None,
    }) else {
        return Ok(None);
    };

    let number = |at: usize| usize::from(u16::from_le_bytes([screen[at], screen[at + 1]]));
    let canvas = sized(
        number(6).max(first.left + first.width),
        number(8).max(first.top + first.height),
    )?;
    let global = palette_length(screen[10]);

    let (Ok(wide), Ok(tall), Some(global)) = (
        u16::try_from(canvas.width),
        u16::try_from(canvas.height),
        bytes.get(SCREEN_ENDS..SCREEN_ENDS + global),
    ) else {
        return Ok(None);
    };

    let mut turned = [
        &screen[..6],
        &tall.to_le_bytes(),
        &wide.to_le_bytes(),
        &[screen[10], screen[11], swapped_aspect(screen[12])],
        global,
    ]
    .concat();
    let mut decoder = decoder_of(bytes)?;
    let mut pixels_left = 16 * MOST_PIXELS;

    for block in &blocks.all {
        match block {
            Block::Kept(range) => turned.extend(&bytes[range.clone()]),

            Block::Text(range) => {
                let start = turned.len();

                turned.extend(&bytes[range.clone()]);
                turn_the_grid(&mut turned[start..], side, canvas);
            }

            Block::Image(image) => {
                let Image {
                    area,
                    flags,
                    palette,
                } = image;
                let frame = decoder
                    .read_next_frame()
                    .map_err(failed)?
                    .ok_or(Error::NoFrame)?;

                let is_the_same = (usize::from(frame.width), usize::from(frame.height))
                    == (area.width, area.height)
                    && frame.buffer.len() == area.width * area.height;

                let (Some(seen), Some(left)) = (
                    area.within(canvas).filter(|_| is_the_same),
                    pixels_left.checked_sub(frame.buffer.len()),
                ) else {
                    return Ok(None);
                };

                pixels_left = left;

                let indices: Vec<u8> = frame
                    .buffer
                    .chunks(area.width)
                    .take(seen.height)
                    .flat_map(|row| &row[..seen.width])
                    .copied()
                    .collect();

                write_an_image(
                    &mut turned,
                    seen.turned(side, canvas),
                    *flags,
                    &bytes[palette.clone()],
                    laid(&indices, seen.width, side),
                );
            }
        }

        if turned.len() as u64 > MOST_BYTES {
            return Ok(None);
        }
    }

    turned.extend(&bytes[blocks.trailer..]);

    if blocks.trailer == bytes.len() {
        turned.push(b';');
    }

    Ok(Some(turned))
}

fn blocks_of(bytes: &[u8]) -> Option<Blocks> {
    const EXTENSION: u8 = 0x21;
    const PLAIN_TEXT: u8 = 0x01;
    const IMAGE: u8 = 0x2c;
    const TRAILER: u8 = 0x3b;

    let mut at = SCREEN_ENDS + palette_length(*bytes.get(10)?);
    let mut all = Vec::new();

    while let Some(&kind) = bytes.get(at) {
        match kind {
            EXTENSION => {
                let end = after_the_parts(bytes, at + 2)?;

                all.push(if *bytes.get(at + 1)? == PLAIN_TEXT {
                    Block::Text(at..end)
                } else {
                    Block::Kept(at..end)
                });
                at = end;
            }

            IMAGE => {
                let [a, b, c, d, e, f, g, h, flags] = *bytes.get(at + 1..)?.first_chunk()?;
                let number = |low: u8, high: u8| usize::from(u16::from_le_bytes([low, high]));
                let data = at + 10 + palette_length(flags);

                all.push(Block::Image(Image {
                    area: Area {
                        left: number(a, b),
                        top: number(c, d),
                        width: number(e, f),
                        height: number(g, h),
                    },
                    flags,
                    palette: at + 10..data,
                }));
                at = after_the_parts(bytes, data + 1)?;
            }

            TRAILER => break,
            _ => return None,
        }
    }

    Some(Blocks { all, trailer: at })
}

fn turn_the_grid(block: &mut [u8], side: Side, canvas: Size) {
    const LENGTH_OF_THE_GRID: u8 = 12;

    let Some([_, _, LENGTH_OF_THE_GRID, grid @ ..]) = block.first_chunk_mut::<11>() else {
        return;
    };
    let number = |at: usize| usize::from(u16::from_le_bytes([grid[at], grid[at + 1]]));
    let area = Area {
        left: number(0),
        top: number(2),
        width: number(4),
        height: number(6),
    };

    let Some(area) = area.within(canvas) else {
        return;
    };
    let turned = area.turned(side, canvas);

    for (into, number) in grid.as_chunks_mut::<2>().0.iter_mut().zip([
        turned.left,
        turned.top,
        turned.width,
        turned.height,
    ]) {
        *into = (number as u16).to_le_bytes();
    }
}

fn after_the_parts(bytes: &[u8], mut at: usize) -> Option<usize> {
    loop {
        let length = usize::from(*bytes.get(at)?);

        at += 1 + length;

        if length == 0 {
            return Some(at);
        }
    }
}

const fn palette_length(flags: u8) -> usize {
    if flags & HAS_A_PALETTE == 0 {
        0
    } else {
        3 << ((flags & 7) + 1)
    }
}

fn swapped_aspect(aspect: u8) -> u8 {
    if aspect == 0 {
        return 0;
    }

    let sixty_fourths = u32::from(aspect) + 15;
    let other = (64 * 64 + sixty_fourths / 2) / sixty_fourths;

    other.saturating_sub(15).clamp(1, 255) as u8
}

fn decoder_of(bytes: &[u8]) -> Result<Decoder<Cursor<&[u8]>>> {
    let mut options = DecodeOptions::new();

    options.set_color_output(ColorOutput::Indexed);

    if let Some(most) = NonZeroU64::new(MOST_PIXELS as u64) {
        options.set_memory_limit(MemoryLimit::Bytes(most));
    }

    options.read_info(Cursor::new(bytes)).map_err(failed)
}

fn laid(indices: &[u8], wide: usize, side: Side) -> Vec<u8> {
    let mut laid = vec![0; indices.len()];

    Turn::default().then(side).lay(
        indices.as_chunks::<1>().0,
        wide,
        laid.as_chunks_mut::<1>().0,
    );
    laid
}

fn write_an_image(into: &mut Vec<u8>, area: Area, flags: u8, palette: &[u8], indices: Vec<u8>) {
    const INTERLACED: u8 = 0x40;
    const MOST_IN_A_PART: usize = 255;

    let mut frame = gif::Frame {
        buffer: Cow::Owned(indices),
        ..gif::Frame::default()
    };

    frame.make_lzw_pre_encoded();
    into.push(b',');

    for number in [area.left, area.top, area.width, area.height] {
        into.extend((number as u16).to_le_bytes());
    }

    into.push(flags & !INTERLACED);
    into.extend(palette);

    let Some((code_size, data)) = frame.buffer.split_first() else {
        return;
    };

    into.push(*code_size);

    for part in data.chunks(MOST_IN_A_PART) {
        into.push(part.len() as u8);
        into.extend(part);
    }

    into.push(0);
}

fn failed(source: gif::DecodingError) -> Error {
    Error::Gif {
        source: Box::new(source),
    }
}
