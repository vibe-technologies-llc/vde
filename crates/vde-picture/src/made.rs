use std::{env, fs, io::Cursor, path::PathBuf, process};

use gif::{DisposalMethod, Encoder, Repeat};
use image_webp::{ColorType, WebPEncoder};
use vde_core::Pixels;

use crate::parts::{self, PNG_SIGNATURE, append_to_a_png, append_to_a_riff};

pub(crate) const RED: [u8; 4] = [0, 0, 255, 255];
pub(crate) const GREEN: [u8; 4] = [0, 255, 0, 255];
pub(crate) const BLUE: [u8; 4] = [255, 0, 0, 255];
pub(crate) const CLEAR: [u8; 4] = [0; 4];
const GREY_LEVEL: u8 = 128;

#[derive(Clone, Copy)]
pub(crate) struct GifFrame<'a> {
    pub(crate) at: (u16, u16),
    pub(crate) size: (u16, u16),
    pub(crate) indices: &'a [u8],
    pub(crate) delay: u16,
    pub(crate) dispose: DisposalMethod,
    pub(crate) is_interlaced: bool,
}

pub(crate) struct WebPFrame {
    pub(crate) at: (u32, u32),
    pub(crate) size: (u32, u32),
    pub(crate) rgba: Vec<u8>,
    pub(crate) lasts: u32,
    pub(crate) flags: u8,
}

pub(crate) fn scratch(name: &str) -> PathBuf {
    let folder = env::temp_dir().join(format!("vde-picture-{name}-{}", process::id()));
    let _ = fs::remove_dir_all(&folder);

    fs::create_dir_all(&folder).unwrap();
    folder
}

pub(crate) fn seen(pixels: &Pixels) -> Vec<[u8; 4]> {
    pixels.bytes.as_chunks().0.to_vec()
}

pub(crate) fn segment(kind: u8, body: &[u8]) -> Vec<u8> {
    let length = (body.len() as u16 + 2).to_be_bytes();

    [&[0xff, kind], &length[..], body].concat()
}

fn data_of(levels: &[u8], components: usize) -> Vec<u8> {
    let mut bits = Vec::new();

    let mut put = |value: i32, length: u32| {
        bits.extend((0..length).rev().map(|place| value >> place & 1 == 1));
    };
    let mut last = vec![0; components];

    for (place, level) in levels.iter().enumerate() {
        let last = &mut last[place % components];
        let value = (i32::from(*level) - i32::from(GREY_LEVEL)) * 8;

        let step = value - *last;
        let length = 32 - step.unsigned_abs().leading_zeros();

        *last = value;
        put(length.cast_signed(), 4);
        put(if step < 0 { step - 1 } else { step }, length);
        put(0, 1);
    }

    while bits.len() % 8 != 0 {
        bits.push(true);
    }

    bits.chunks(8)
        .flat_map(|byte| {
            let byte = byte.iter().fold(0, |byte, bit| byte << 1 | u8::from(*bit));

            if byte == 0xff {
                vec![0xff, 0]
            } else {
                vec![byte]
            }
        })
        .collect()
}

fn jpeg_of<const N: usize>(
    width: u16,
    height: u16,
    before: &[Vec<u8>],
    block: impl Fn(u16, u16) -> [u8; N],
) -> Vec<u8> {
    let [high, low] = height.to_be_bytes();
    let [wide_high, wide_low] = width.to_be_bytes();

    let across = width.div_ceil(8);
    let levels: Vec<u8> = (0..height.div_ceil(8))
        .flat_map(|row| (0..across).map(move |column| (column, row)))
        .flat_map(|(column, row)| block(column * 8, row * 8))
        .collect();

    let table = |class: u8, length: usize, symbols: &[u8]| {
        let mut counts = [0; 16];

        counts[length - 1] = symbols.len() as u8;
        segment(0xc4, &[&[class][..], &counts, symbols].concat())
    };
    let numbers = 1..=N as u8;
    let frame: Vec<u8> = numbers
        .clone()
        .flat_map(|number| [number, 0x11, 0])
        .collect();
    let scan: Vec<u8> = numbers.flat_map(|number| [number, 0]).collect();

    [
        vec![0xff, 0xd8],
        before.concat(),
        segment(0xdb, &[&[0][..], &[1; 64]].concat()),
        segment(
            0xc0,
            &[&[8, high, low, wide_high, wide_low, N as u8][..], &frame].concat(),
        ),
        table(0x00, 4, &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]),
        table(0x10, 1, &[0]),
        segment(0xda, &[&[N as u8][..], &scan, &[0, 63, 0]].concat()),
        data_of(&levels, N),
        vec![0xff, 0xd9],
    ]
    .concat()
}

pub(crate) fn painted(
    width: u16,
    height: u16,
    before: &[Vec<u8>],
    level: impl Fn(u16, u16) -> u8,
) -> Vec<u8> {
    jpeg_of(width, height, before, |x, y| [level(x, y)])
}

pub(crate) fn coloured(
    width: u16,
    height: u16,
    before: &[Vec<u8>],
    luma_and_chroma: [u8; 3],
) -> Vec<u8> {
    jpeg_of(width, height, before, |_, _| luma_and_chroma)
}

pub(crate) fn profile_segments(profile: &[u8], count: usize) -> Vec<Vec<u8>> {
    let each = profile.len().div_ceil(count);

    profile
        .chunks(each)
        .enumerate()
        .map(|(place, part)| {
            let numbers = [place as u8 + 1, count as u8];

            segment(0xe2, &[&b"ICC_PROFILE\0"[..], &numbers, part].concat())
        })
        .rev()
        .collect()
}

pub(crate) fn xmp_segment(said: &str) -> Vec<u8> {
    let xmp = format!("<x:xmpmeta><rdf:RDF><rdf:Description {said}</rdf:RDF></x:xmpmeta>");

    segment(
        0xe1,
        &[&b"http://ns.adobe.com/xap/1.0/\0"[..], xmp.as_bytes()].concat(),
    )
}

pub(crate) fn with_a_map(base: &[u8], before: &[Vec<u8>], map: &[u8]) -> Vec<u8> {
    const INDEX: usize = 8 + 2 + 12 + 4;
    const ENTRIES: usize = 32;

    let head = before.concat();
    let length_of_the_index = 4 + 4 + INDEX + ENTRIES;
    let begins_at = 2 + head.len() + 4 + 4;

    let primary = base.len() + head.len() + length_of_the_index;

    let entry = |kind: u32, size: usize, offset: usize| {
        [kind, size as u32, offset as u32, 0]
            .map(u32::to_be_bytes)
            .concat()
    };
    let index = [
        &b"MPF\0MM\0*"[..],
        &8_u32.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &0xb002_u16.to_be_bytes(),
        &7_u16.to_be_bytes(),
        &(ENTRIES as u32).to_be_bytes(),
        &(INDEX as u32).to_be_bytes(),
        &0_u32.to_be_bytes(),
        &entry(0x2003_0000, primary, 0),
        &entry(0, map.len(), primary - begins_at),
    ]
    .concat();

    [&base[..2], &head, &segment(0xe2, &index), &base[2..], map].concat()
}

pub(crate) fn zlib(data: &[u8]) -> Vec<u8> {
    let mut bytes = vec![0x78, 0x01];
    let mut blocks = data.chunks(usize::from(u16::MAX)).peekable();

    while let Some(block) = blocks.next() {
        let length = block.len() as u16;

        bytes.push(u8::from(blocks.peek().is_none()));
        bytes.extend(length.to_le_bytes());
        bytes.extend((!length).to_le_bytes());
        bytes.extend(block);
    }

    let (first, second) = data.iter().fold((1_u32, 0_u32), |(first, second), byte| {
        let first = (first + u32::from(*byte)) % 65521;

        (first, (second + first) % 65521)
    });

    bytes.extend((second << 16 | first).to_be_bytes());
    bytes
}

pub(crate) fn png_of(chunks: &[([u8; 4], Vec<u8>)]) -> Vec<u8> {
    let mut bytes = PNG_SIGNATURE.to_vec();

    for (kind, body) in chunks {
        append_to_a_png(&mut bytes, *kind, body);
    }

    bytes
}

pub(crate) fn png_header(width: u32, height: u32, depth: u8, colour: u8) -> ([u8; 4], Vec<u8>) {
    let body = [
        &width.to_be_bytes()[..],
        &height.to_be_bytes(),
        &[depth, colour, 0, 0, 0],
    ]
    .concat();

    (*b"IHDR", body)
}

pub(crate) fn small_png(extra: &[([u8; 4], Vec<u8>)], rgb: [u8; 3]) -> Vec<u8> {
    let row = [&[0][..], &rgb, &rgb].concat();

    png_of(
        &[
            &[png_header(2, 1, 8, 2)][..],
            extra,
            &[(*b"IDAT", zlib(&row)), (*b"IEND", Vec::new())],
        ]
        .concat(),
    )
}

pub(crate) fn gif_of(screen: (u16, u16), repeat: Repeat, frames: &[GifFrame]) -> Vec<u8> {
    const PALETTE: [u8; 12] = [255, 0, 0, 0, 255, 0, 0, 0, 255, 9, 9, 9];
    const SEE_THROUGH: u8 = 3;

    let mut bytes = Vec::new();

    let mut encoder = Encoder::new(&mut bytes, screen.0, screen.1, &PALETTE).unwrap();

    encoder.set_repeat(repeat).unwrap();

    for frame in frames {
        encoder
            .write_frame(&gif::Frame {
                left: frame.at.0,
                top: frame.at.1,
                width: frame.size.0,
                height: frame.size.1,
                buffer: frame.indices.into(),
                delay: frame.delay,
                dispose: frame.dispose,
                interlaced: frame.is_interlaced,
                transparent: Some(SEE_THROUGH),
                ..gif::Frame::default()
            })
            .unwrap();
    }

    drop(encoder);
    bytes
}

pub(crate) fn lossless_chunk(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::new();

    WebPEncoder::new(&mut bytes)
        .encode(rgba, width, height, ColorType::Rgba8)
        .unwrap();

    let part = parts::of_a_riff(&bytes, 12)
        .find(|part| &part.kind == b"VP8L")
        .unwrap();

    bytes[part.start..part.end].to_vec()
}

pub(crate) fn three(value: u32) -> [u8; 3] {
    let [low, middle, high, _] = value.to_le_bytes();

    [low, middle, high]
}

pub(crate) fn webp_of(chunks: &[([u8; 4], Vec<u8>)]) -> Vec<u8> {
    let mut parts = Vec::new();

    for (kind, body) in chunks {
        append_to_a_riff(&mut parts, *kind, body);
    }

    let length = (parts.len() as u32 + 4).to_le_bytes();

    [&b"RIFF"[..], &length, b"WEBP", &parts].concat()
}

pub(crate) fn extended_header(flags: u8, width: u32, height: u32) -> ([u8; 4], Vec<u8>) {
    let body = [&[flags, 0, 0, 0][..], &three(width - 1), &three(height - 1)].concat();

    (*b"VP8X", body)
}

pub(crate) fn animation_frame(
    at: (u32, u32),
    size: (u32, u32),
    lasts: u32,
    flags: u8,
    data: &[u8],
) -> ([u8; 4], Vec<u8>) {
    let body = [
        &three(at.0 / 2)[..],
        &three(at.1 / 2),
        &three(size.0 - 1),
        &three(size.1 - 1),
        &three(lasts),
        &[flags],
        data,
    ]
    .concat();

    (*b"ANMF", body)
}

pub(crate) fn moving_webp(
    size: (u32, u32),
    loops: u16,
    extra: &[([u8; 4], Vec<u8>)],
    frames: &[WebPFrame],
) -> Vec<u8> {
    const ANIMATED: u8 = 0x02;
    const HAS_PROFILE: u8 = 0x20;
    const HAS_EXIF: u8 = 0x08;

    let has = |kind: &[u8; 4]| extra.iter().any(|(held, _)| held == kind);
    let flags = ANIMATED
        | if has(b"ICCP") { HAS_PROFILE } else { 0 }
        | if has(b"EXIF") { HAS_EXIF } else { 0 };
    let animation = [&[9, 9, 9, 9][..], &loops.to_le_bytes()].concat();
    let frames: Vec<_> = frames
        .iter()
        .map(|frame| {
            let data = lossless_chunk(frame.size.0, frame.size.1, &frame.rgba);

            animation_frame(frame.at, frame.size, frame.lasts, frame.flags, &data)
        })
        .collect();
    let (before, after): (Vec<_>, Vec<_>) =
        extra.iter().cloned().partition(|(kind, _)| kind == b"ICCP");

    webp_of(
        &[
            vec![extended_header(flags, size.0, size.1)],
            before,
            vec![(*b"ANIM", animation)],
            frames,
            after,
        ]
        .concat(),
    )
}

pub(crate) fn blank_lossy_chunk(width: u16, height: u16) -> Vec<u8> {
    const FIRST_PARTITION: u32 = 64;
    const IS_SHOWN: u32 = 0x10;

    let [a, b, c, _] = (FIRST_PARTITION << 5 | IS_SHOWN).to_le_bytes();

    let body = [
        &[a, b, c, 0x9d, 0x01, 0x2a][..],
        &width.to_le_bytes(),
        &height.to_le_bytes(),
        &[0; 256],
    ]
    .concat();
    let mut chunk = Vec::new();

    append_to_a_riff(&mut chunk, *b"VP8 ", &body);
    chunk
}

pub(crate) fn still_webp(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::new();

    WebPEncoder::new(Cursor::new(&mut bytes))
        .encode(rgba, width, height, ColorType::Rgba8)
        .unwrap();
    bytes
}

pub(crate) fn sixteen_bit_png(
    (width, height): (u32, u32),
    extra: &[([u8; 4], Vec<u8>)],
    colour_of: impl Fn(u32, u32) -> Vec<u16>,
) -> Vec<u8> {
    let kind = match colour_of(0, 0).len() {
        1 => 0,
        2 => 4,
        3 => 2,
        _ => 6,
    };
    let rows: Vec<u8> = (0..height)
        .flat_map(|y| {
            let samples = (0..width).flat_map(|x| colour_of(x, y));

            [vec![0], samples.flat_map(u16::to_be_bytes).collect()].concat()
        })
        .collect();

    png_of(
        &[
            &[png_header(width, height, 16, kind)][..],
            extra,
            &[(*b"IDAT", zlib(&rows)), (*b"IEND", Vec::new())],
        ]
        .concat(),
    )
}

#[derive(Clone)]
pub(crate) struct DeepFrame {
    pub(crate) at: (u32, u32),
    pub(crate) size: (u32, u32),
    pub(crate) rgba: Vec<[u16; 4]>,
    pub(crate) then: u8,
    pub(crate) is_laid_over: bool,
}

pub(crate) fn moving_png(
    (width, height): (u32, u32),
    depth: u8,
    extra: &[([u8; 4], Vec<u8>)],
    frames: &[DeepFrame],
) -> Vec<u8> {
    const RGBA: u8 = 6;
    const FOR_EVER: u32 = 0;
    const LASTS: [u8; 4] = [0, 3, 0, 100];

    let packed = |frame: &DeepFrame| {
        let rows: Vec<u8> = frame
            .rgba
            .chunks(frame.size.0 as usize)
            .flat_map(|row| {
                let samples = row.iter().flatten().flat_map(|sample| {
                    let bytes = sample.to_be_bytes();

                    bytes.into_iter().take(usize::from(depth / 8))
                });

                std::iter::once(0).chain(samples).collect::<Vec<u8>>()
            })
            .collect();

        zlib(&rows)
    };
    let mut chunks = vec![png_header(width, height, depth, RGBA)];
    let mut sequence = 0_u32..;

    let mut next = || sequence.next().unwrap().to_be_bytes();

    chunks.extend_from_slice(extra);
    chunks.push((
        *b"acTL",
        [(frames.len() as u32).to_be_bytes(), FOR_EVER.to_be_bytes()].concat(),
    ));

    for (place, frame) in frames.iter().enumerate() {
        let numbers = [frame.size.0, frame.size.1, frame.at.0, frame.at.1];

        chunks.push((
            *b"fcTL",
            [
                &next()[..],
                &numbers.map(u32::to_be_bytes).concat(),
                &LASTS,
                &[frame.then, u8::from(frame.is_laid_over)],
            ]
            .concat(),
        ));
        chunks.push(if place == 0 {
            (*b"IDAT", packed(frame))
        } else {
            (*b"fdAT", [&next()[..], &packed(frame)].concat())
        });
    }

    chunks.push((*b"IEND", Vec::new()));
    png_of(&chunks)
}
