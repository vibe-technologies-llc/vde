use std::{
    fs::File,
    io::{self, Cursor, Read},
    ops::DerefMut,
    path::Path,
};

use image_webp::WebPDecoder;
use png::{BitDepth, ColorType, Transformations};
use resvg::{
    tiny_skia::{Pixmap, Transform},
    usvg::{ImageHrefResolver, Options, Resolvers, Tree},
};
use rustix::fs::{CWD, FileType, Mode, OFlags, fstat, openat};
use vde_color::{Chromaticity, Colours, Primaries};
use vde_core::{Lit, Pixels, Size, Written};
use zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions};
use zune_jpeg::JpegDecoder;

use crate::{
    bands::{any_in_bands, in_bands},
    colour::Correction,
    deep::{Finer, Samples, only_the_upper_bytes},
    error::{Error, Result},
    lit::Lamp,
    moving,
    parts::PNG_SIGNATURE,
    shot::{ExifColours, shot_in},
    turn::Turn,
};

pub(crate) const MOST_BYTES: u64 = 256 << 20;
pub(crate) const MOST_PIXELS: usize = 128 << 20;
pub(crate) const MOST_IN_LIGHT: usize = MOST_PIXELS * Pixels::BYTES_OF_ONE / Lit::BYTES_OF_ONE;
const MOST_ACROSS: usize = 32_768;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Png,
    Jpeg,
    Gif,
    WebP,
    Svg,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Letters {
    Grey,
    GreyAlpha,
    Rgb,
    Rgba,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Keeps {
    NothingOfItsOwn,
    Colours,
    ColoursAndDepth,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) enum Unsaid<'a> {
    #[default]
    Srgb,
    AdobeRgb,
    Profile(&'a [u8]),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Extent {
    pub(crate) size: Size,
    pub(crate) bytes_of_one: usize,
}

pub(crate) struct StillWebP {
    pub(crate) size: Size,
    pub(crate) raw: Vec<u8>,
    pub(crate) letters: Letters,
    profile: Option<Vec<u8>>,
}

impl Kind {
    pub(crate) fn of(bytes: &[u8]) -> Option<Self> {
        const JPEG: &[u8] = b"\xff\xd8\xff";

        let is_webp = bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP");
        let is_gif = bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a");
        let start = &bytes[..bytes.len().min(1024)];
        let is_svg = [b"<svg".as_slice(), b"<?xml", b"<!DOCTYPE svg"]
            .iter()
            .any(|mark| start.windows(mark.len()).any(|part| part == *mark));

        if bytes.starts_with(PNG_SIGNATURE) {
            Some(Self::Png)
        } else if bytes.starts_with(JPEG) {
            Some(Self::Jpeg)
        } else if is_gif {
            Some(Self::Gif)
        } else if is_webp {
            Some(Self::WebP)
        } else {
            is_svg.then_some(Self::Svg)
        }
    }
}

impl Extent {
    pub(crate) const fn usual(size: Size) -> Self {
        Self {
            size,
            bytes_of_one: Pixels::BYTES_OF_ONE,
        }
    }

    pub(crate) const fn in_half_floats(size: Size) -> Self {
        Self {
            size,
            bytes_of_one: Lit::BYTES_OF_ONE,
        }
    }

    pub(crate) const fn of(size: Size, written: &Written) -> Self {
        Self {
            size,
            bytes_of_one: written.bytes_of_one(),
        }
    }

    pub(crate) fn length(self) -> usize {
        count_of(self.size) * self.bytes_of_one
    }
}

impl Keeps {
    pub(crate) const fn colours(is_wanted: bool) -> Self {
        if is_wanted {
            Self::Colours
        } else {
            Self::NothingOfItsOwn
        }
    }

    pub(crate) const fn colours_and_depth(is_wanted: bool) -> Self {
        if is_wanted {
            Self::ColoursAndDepth
        } else {
            Self::NothingOfItsOwn
        }
    }

    pub(crate) const fn has_depth(self) -> bool {
        matches!(self, Self::ColoursAndDepth)
    }

    const fn has_colours(self) -> bool {
        matches!(self, Self::Colours | Self::ColoursAndDepth)
    }
}

impl Letters {
    pub(crate) fn of(colour: ColorType) -> Self {
        match colour {
            ColorType::Grayscale => Self::Grey,
            ColorType::GrayscaleAlpha => Self::GreyAlpha,
            ColorType::Rgba => Self::Rgba,
            ColorType::Rgb | ColorType::Indexed => Self::Rgb,
        }
    }

    pub(crate) const fn are_grey(self) -> bool {
        matches!(self, Self::Grey | Self::GreyAlpha)
    }

    pub(crate) const fn have_alpha(self) -> bool {
        matches!(self, Self::GreyAlpha | Self::Rgba)
    }

    pub(crate) const fn count(self) -> usize {
        match self {
            Self::Grey => 1,
            Self::GreyAlpha => 2,
            Self::Rgb => 3,
            Self::Rgba => 4,
        }
    }
}

pub fn read(path: &Path, side: u32) -> Result<Pixels> {
    let (file, size) = opened(path)?;

    let bytes = whole(file, path, size, MOST_BYTES)?;

    decoded(&bytes, side)
}

pub(crate) fn whole(from: impl Read, path: &Path, size: u64, most: u64) -> Result<Vec<u8>> {
    let too_big = || Error::TooBig {
        path: path.to_path_buf(),
        most,
    };

    if size > most {
        return Err(too_big());
    }

    let mut bytes = Vec::new();

    from.take(most + 1)
        .read_to_end(&mut bytes)
        .map_err(|source| Error::Read {
            path: path.to_path_buf(),
            source,
        })?;

    if bytes.len() as u64 > most {
        return Err(too_big());
    }

    Ok(bytes)
}

pub fn opened(path: &Path) -> Result<(File, u64)> {
    let failed = |source| Error::Read {
        path: path.to_path_buf(),
        source,
    };
    let fd = openat(
        CWD,
        path,
        OFlags::RDONLY | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(|errno| failed(io::Error::from(errno)))?;

    let told = fstat(&fd).map_err(|errno| failed(io::Error::from(errno)))?;

    if FileType::from_raw_mode(told.st_mode) != FileType::RegularFile {
        return Err(Error::NotAFile {
            path: path.to_path_buf(),
        });
    }

    Ok((
        File::from(fd),
        u64::try_from(told.st_size).unwrap_or(u64::MAX),
    ))
}

pub fn decoded(bytes: &[u8], side: u32) -> Result<Pixels> {
    decoded_into(bytes, side, Keeps::NothingOfItsOwn, owned).map(|(pixels, _)| pixels)
}

pub(crate) fn decoded_into<Held: DerefMut<Target = [u8]>>(
    bytes: &[u8],
    side: u32,
    keeps: Keeps,
    room: impl FnOnce(Extent) -> Result<Held>,
) -> Result<(Pixels<Held>, Written)> {
    let turn = shot_in(&mut Cursor::new(bytes)).turn;

    if turn == Turn::default() {
        stored_into(bytes, side, keeps, room)
    } else {
        let (stored, written) = stored_into(bytes, side, keeps, owned)?;

        Ok((turned_into(turn, &stored, &written, room)?, written))
    }
}

pub(crate) fn turned_into<Held: DerefMut<Target = [u8]>>(
    turn: Turn,
    stored: &Pixels,
    written: &Written,
    room: impl FnOnce(Extent) -> Result<Held>,
) -> Result<Pixels<Held>> {
    let size = turn.size_of(stored.size);
    let extent = Extent::of(size, written);
    let mut bytes = room(extent)?;

    turn.laid_into(stored, &mut bytes[..extent.length()], extent.bytes_of_one);
    Ok(Pixels { size, bytes })
}

pub(crate) fn copied_into<Held: DerefMut<Target = [u8]>>(
    pixels: &Pixels,
    written: &Written,
    room: impl FnOnce(Extent) -> Result<Held>,
) -> Result<Pixels<Held>> {
    let mut bytes = room(Extent::of(pixels.size, written))?;

    bytes[..pixels.bytes.len()].copy_from_slice(&pixels.bytes);

    Ok(Pixels {
        size: pixels.size,
        bytes,
    })
}

pub(crate) fn owned(extent: Extent) -> Result<Vec<u8>> {
    Ok(vec![0; extent.length()])
}

pub(crate) fn length_of(size: Size) -> usize {
    Extent::usual(size).length()
}

pub(crate) fn count_of(size: Size) -> usize {
    size.width.max(0) as usize * size.height.max(0) as usize
}

pub(crate) fn stored(bytes: &[u8], side: u32) -> Result<Pixels> {
    stored_into(bytes, side, Keeps::NothingOfItsOwn, owned).map(|(pixels, _)| pixels)
}

fn stored_into<Held: DerefMut<Target = [u8]>>(
    bytes: &[u8],
    side: u32,
    keeps: Keeps,
    room: impl FnOnce(Extent) -> Result<Held>,
) -> Result<(Pixels<Held>, Written)> {
    let in_srgb = |pixels: Result<Pixels<Held>>| pixels.map(|pixels| (pixels, Written::default()));

    match Kind::of(bytes).ok_or(Error::Unknown)? {
        Kind::Png => of_a_png(bytes, keeps, room),
        Kind::Jpeg => of_a_jpeg_into(bytes, Unsaid::Srgb, keeps, room),
        Kind::Gif => in_srgb(copied_into(
            &moving::first_frame(bytes)?,
            &Written::default(),
            room,
        )),

        Kind::WebP if moving::is_an_animated_webp(bytes) => in_srgb(copied_into(
            &moving::first_frame(bytes)?,
            &Written::default(),
            room,
        )),

        Kind::WebP => of_a_webp(bytes, keeps, room),
        Kind::Svg => in_srgb(copied_into(
            &of_an_svg(bytes, side)?,
            &Written::default(),
            room,
        )),
    }
}

fn kept_beside(
    correction: Option<&Correction>,
    keeps: Keeps,
    is_past: impl FnOnce(&Correction) -> bool,
) -> Option<Colours> {
    let correction = correction.filter(|_| keeps.has_colours())?;

    correction.wider_colours().filter(|_| is_past(correction))
}

fn is_past_in(raw: &[u8], letters: Letters, correction: &Correction) -> bool {
    match letters {
        Letters::Grey | Letters::GreyAlpha => false,

        Letters::Rgb => any_in_bands(raw.as_chunks::<3>().0, |colour| {
            correction.is_past_srgb(*colour)
        }),

        Letters::Rgba => any_in_bands(raw.as_chunks::<4>().0, |&[red, green, blue, alpha]| {
            alpha > 0 && correction.is_past_srgb([red, green, blue])
        }),
    }
}

fn laid_out_keeping(
    into: &mut [u8],
    raw: &[u8],
    letters: Letters,
    correction: Option<&Correction>,
    keeps: Keeps,
) -> Option<Colours> {
    let correction = correction.filter(|correction| correction.suits(letters.are_grey()));
    let kept = kept_beside(correction, keeps, |correction| {
        is_past_in(raw, letters, correction)
    });

    lay_out(into, raw, letters, correction.filter(|_| kept.is_none()));
    kept
}

fn of_a_png<Held: DerefMut<Target = [u8]>>(
    bytes: &[u8],
    keeps: Keeps,
    room: impl FnOnce(Extent) -> Result<Held>,
) -> Result<(Pixels<Held>, Written)> {
    let failed = |source| Error::Png {
        source: Box::new(source),
    };
    let mut decoder = png::Decoder::new(Cursor::new(bytes));

    let has_sixteen_bits =
        decoder.read_header_info().map_err(failed)?.bit_depth == BitDepth::Sixteen;
    let samples = if has_sixteen_bits && keeps == Keeps::ColoursAndDepth {
        Samples::OfSixteenBits
    } else {
        Samples::OfEightBits
    };

    decoder.set_transformations(match samples {
        Samples::OfSixteenBits => Transformations::EXPAND,
        Samples::OfEightBits => Transformations::EXPAND | Transformations::STRIP_16,
    });

    let mut reader = decoder.read_info().map_err(failed)?;

    let size = sized(reader.info().width as usize, reader.info().height as usize)?;
    let correction = correction_of_a_png(reader.info());
    let mut raw = vec![
        0;
        reader
            .output_buffer_size()
            .ok_or(Error::TooLarge { size })?
    ];

    let info = reader.next_frame(&mut raw).map_err(failed)?;
    let letters = Letters::of(info.color_type);

    let finer = keeps
        .has_depth()
        .then(|| Finer::said_by(letters, samples, correction.as_ref()))
        .flatten();

    if let Some(finer) = finer {
        let is_opaque = finer.is_opaque(&raw);

        if is_opaque && finer.is_worth_ten_bits(&raw) {
            let mut bytes = room(Extent::usual(size))?;

            let deep = finer.laid_in_ten_bits(&mut bytes[..length_of(size)], &raw);

            return Ok((Pixels { size, bytes }, Written::InTenBits(deep)));
        }

        if !is_opaque && finer.is_worth_half_floats(&raw) && count_of(size) <= MOST_IN_LIGHT {
            let extent = Extent::in_half_floats(size);
            let lamp = Lamp::of(&finer);
            let mut bytes = room(extent)?;

            lamp.lay(&mut bytes[..extent.length()], &raw);

            let lit = Lit {
                primaries: lamp.written().primaries,
                most_light: lamp.most_light_in(&raw),
            };

            return Ok((Pixels { size, bytes }, Written::InHalfFloats(lit)));
        }
    }

    let mut pixels = Pixels {
        size,
        bytes: room(Extent::usual(size))?,
    };

    if samples == Samples::OfSixteenBits {
        raw = only_the_upper_bytes(&raw);
    }

    let correction = correction.map(|correction| correction.heeding_the_light_in(&raw, letters));

    let colours = laid_out_keeping(
        &mut pixels.bytes[..length_of(size)],
        &raw,
        letters,
        correction.as_ref(),
        keeps,
    );
    Ok((pixels, colours.into()))
}

pub(crate) fn correction_of_a_png(info: &png::Info) -> Option<Correction> {
    if let Some(points) = info.coding_independent_code_points
        && points.is_video_full_range_image
    {
        return Correction::of_code_points(points.color_primaries, points.transfer_function);
    }

    if let Some(profile) = &info.icc_profile {
        return Correction::of_a_profile(profile);
    }

    if info.srgb.is_some() {
        return None;
    }

    let number = |scaled: png::ScaledFloat| f64::from(scaled.into_value());
    let point = |(x, y): (png::ScaledFloat, png::ScaledFloat)| Chromaticity {
        x: number(x),
        y: number(y),
    };
    let gamma = info.gama_chunk.map(number);
    let primaries = info.chrm_chunk.map(|chromaticities| Primaries {
        red: point(chromaticities.red),
        green: point(chromaticities.green),
        blue: point(chromaticities.blue),
        white: point(chromaticities.white),
    });

    Correction::of_gamma_and_primaries(gamma, primaries)
}

pub(crate) fn of_a_jpeg(bytes: &[u8], unsaid: Unsaid<'_>) -> Result<Pixels> {
    of_a_jpeg_into(bytes, unsaid, Keeps::NothingOfItsOwn, owned).map(|(pixels, _)| pixels)
}

pub(crate) fn correction_of_a_jpeg(
    decoder: &JpegDecoder<ZCursor<&[u8]>>,
    unsaid: Unsaid<'_>,
) -> Option<Correction> {
    if let Some(profile) = decoder.icc_profile() {
        return Correction::of_a_profile(&profile);
    }

    let exif = decoder.exif().and_then(|exif| ExifColours::of(exif));

    match (exif, unsaid) {
        (_, Unsaid::Profile(profile)) => Correction::of_a_profile(profile),

        (Some(ExifColours::AdobeRgb), _) | (None, Unsaid::AdobeRgb) => {
            Correction::of_gamma_and_primaries(None, Some(Primaries::ADOBE_RGB))
        }

        _ => None,
    }
}

pub(crate) fn of_a_jpeg_into<Held: DerefMut<Target = [u8]>>(
    bytes: &[u8],
    unsaid: Unsaid<'_>,
    keeps: Keeps,
    room: impl FnOnce(Extent) -> Result<Held>,
) -> Result<(Pixels<Held>, Written)> {
    let failed = |source| Error::Jpeg {
        source: Box::new(source),
    };
    let mut decoder = jpeg_decoder(bytes, ColorSpace::RGB);

    decoder.decode_headers().map_err(failed)?;

    let (width, height) = decoder.dimensions().unwrap_or_default();

    let size = sized(width, height)?;
    let correction = correction_of_a_jpeg(&decoder, unsaid);

    match decoder.input_colorspace() {
        Some(ColorSpace::YCbCr) => {
            let options = decoder.options().jpeg_set_out_colorspace(ColorSpace::BGRA);
            let mut pixels = Pixels {
                size,
                bytes: room(Extent::usual(size))?,
            };

            let shown = &mut pixels.bytes[..length_of(size)];

            decoder.set_options(options);
            decoder.decode_into(shown).map_err(failed)?;

            let correction = correction
                .as_ref()
                .filter(|correction| correction.suits(false));
            let colours = kept_beside(correction, keeps, |correction| {
                any_in_bands(shown.as_chunks::<4>().0, |&[blue, green, red, _]| {
                    correction.is_past_srgb([red, green, blue])
                })
            });

            made_opaque(shown, correction.filter(|_| colours.is_none()));

            Ok((pixels, colours.into()))
        }

        input => {
            let is_grey = input == Some(ColorSpace::Luma);

            if is_grey {
                let options = decoder.options().jpeg_set_out_colorspace(ColorSpace::Luma);

                decoder.set_options(options);
            }

            let raw = decoder.decode().map_err(failed)?;
            let letters = if is_grey { Letters::Grey } else { Letters::Rgb };
            let mut pixels = Pixels {
                size,
                bytes: room(Extent::usual(size))?,
            };

            let colours = laid_out_keeping(
                &mut pixels.bytes[..length_of(size)],
                &raw,
                letters,
                correction.as_ref(),
                keeps,
            );
            Ok((pixels, colours.into()))
        }
    }
}

pub(crate) fn jpeg_size(bytes: &[u8]) -> Option<Size> {
    let mut decoder = jpeg_decoder(bytes, ColorSpace::RGB);

    decoder.decode_headers().ok()?;

    let (width, height) = decoder.dimensions()?;

    sized(width, height).ok()
}

pub(crate) fn jpeg_decoder(bytes: &[u8], colours: ColorSpace) -> JpegDecoder<ZCursor<&[u8]>> {
    let options = DecoderOptions::default()
        .jpeg_set_out_colorspace(colours)
        .set_max_width(MOST_ACROSS)
        .set_max_height(MOST_ACROSS);

    JpegDecoder::new_with_options(ZCursor::new(bytes), options)
}

fn of_a_webp<Held: DerefMut<Target = [u8]>>(
    bytes: &[u8],
    keeps: Keeps,
    room: impl FnOnce(Extent) -> Result<Held>,
) -> Result<(Pixels<Held>, Written)> {
    let still = still_webp(bytes)?;
    let correction = still
        .profile
        .and_then(|profile| Correction::of_a_profile(&profile));
    let mut pixels = Pixels {
        size: still.size,
        bytes: room(Extent::usual(still.size))?,
    };

    let colours = laid_out_keeping(
        &mut pixels.bytes[..length_of(still.size)],
        &still.raw,
        still.letters,
        correction.as_ref(),
        keeps,
    );
    Ok((pixels, colours.into()))
}

pub(crate) fn still_webp(bytes: &[u8]) -> Result<StillWebP> {
    const MOST_PROFILE: usize = 16 << 20;

    let failed = |source| Error::WebP {
        source: Box::new(source),
    };
    let mut decoder = WebPDecoder::new(Cursor::new(bytes)).map_err(failed)?;

    let (width, height) = decoder.dimensions();

    let size = sized(width as usize, height as usize)?;
    let mut raw = vec![
        0;
        decoder
            .output_buffer_size()
            .ok_or(Error::TooLarge { size })?
    ];
    let letters = if decoder.has_alpha() {
        Letters::Rgba
    } else {
        Letters::Rgb
    };

    decoder.set_memory_limit(MOST_PROFILE);
    decoder.read_image(&mut raw).map_err(failed)?;

    let profile = decoder.icc_profile().ok().flatten();

    Ok(StillWebP {
        size,
        raw,
        letters,
        profile,
    })
}

fn of_an_svg(bytes: &[u8], side: u32) -> Result<Pixels> {
    let reaches_no_file = Resolvers {
        image_href: ImageHrefResolver {
            resolve_string: Box::new(|_, _, _| None),
            ..ImageHrefResolver::default()
        },
    };
    let tree = Tree::from_data(bytes, &Options::default(), &reaches_no_file).map_err(|source| {
        Error::Svg {
            source: Box::new(source),
        }
    })?;
    let drawn = tree.size();
    let scale = side as f32 / drawn.width().max(drawn.height());

    let (width, height) = (drawn.width() * scale, drawn.height() * scale);

    let size = sized(width.ceil() as usize, height.ceil() as usize)?;
    let mut map =
        Pixmap::new(size.width as u32, size.height as u32).ok_or(Error::TooLarge { size })?;

    resvg::render(
        &tree,
        Transform::from_scale(scale, scale),
        &mut map.as_mut(),
    );

    let mut bytes = map.take();

    for pixel in bytes.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }

    Ok(Pixels { size, bytes })
}

pub(crate) fn sized(width: usize, height: usize) -> Result<Size> {
    let within = |length: usize| i32::try_from(length).unwrap_or(i32::MAX);
    let size = Size {
        width: within(width),
        height: within(height),
    };
    let is_fine = (1..=MOST_ACROSS).contains(&width)
        && (1..=MOST_ACROSS).contains(&height)
        && width * height <= MOST_PIXELS;

    if is_fine {
        Ok(size)
    } else {
        Err(Error::TooLarge { size })
    }
}

pub(crate) fn pixels_of(
    size: Size,
    raw: &[u8],
    letters: Letters,
    correction: Option<&Correction>,
) -> Pixels {
    let mut pixels = Pixels::clear(size);

    lay_out(&mut pixels.bytes, raw, letters, correction);
    pixels
}

fn lay_out(into: &mut [u8], raw: &[u8], letters: Letters, correction: Option<&Correction>) {
    let each = into.as_chunks_mut::<4>().0;
    let correction = correction.filter(|correction| correction.suits(letters.are_grey()));
    let shown = |colour: [u8; 3]| match correction {
        Some(correction) => correction.corrected(colour),
        None => colour,
    };

    match letters {
        Letters::Grey => laid_out(each, raw, |[grey]| {
            let [red, green, blue] = shown([grey; 3]);

            [blue, green, red, u8::MAX]
        }),

        Letters::GreyAlpha => laid_out(each, raw, |[grey, alpha]| laid(shown([grey; 3]), alpha)),

        Letters::Rgb => laid_out(each, raw, |colour| {
            let [red, green, blue] = shown(colour);

            [blue, green, red, u8::MAX]
        }),

        Letters::Rgba => laid_out(each, raw, |[red, green, blue, alpha]| {
            laid(shown([red, green, blue]), alpha)
        }),
    }
}

fn laid_out<const N: usize>(
    into: &mut [[u8; 4]],
    raw: &[u8],
    pixel_of: impl Fn([u8; N]) -> [u8; 4] + Sync,
) {
    let raw = raw.as_chunks::<N>().0;

    in_bands(into, 1, |first, band| {
        for (pixel, raw) in band.iter_mut().zip(raw.get(first..).unwrap_or_default()) {
            *pixel = pixel_of(*raw);
        }
    });
}

fn made_opaque(bytes: &mut [u8], correction: Option<&Correction>) {
    in_bands(bytes.as_chunks_mut::<4>().0, 1, |_, band| {
        for pixel in band {
            let [blue, green, red, _] = *pixel;

            let [red, green, blue] = match correction {
                Some(correction) => correction.corrected([red, green, blue]),
                None => [red, green, blue],
            };

            *pixel = [blue, green, red, u8::MAX];
        }
    });
}

fn laid([red, green, blue]: [u8; 3], alpha: u8) -> [u8; 4] {
    let times = |part: u8| ((u16::from(part) * u16::from(alpha) + 127) / 255) as u8;

    [times(blue), times(green), times(red), alpha]
}

#[cfg(test)]
mod tests {
    use std::{
        env, fs,
        hint::black_box,
        path::Path,
        process::{self, Command},
        sync::mpsc,
        thread,
        time::{Duration, Instant},
    };

    use vde_core::Size;
    use zune_core::bytestream::ZCursor;
    use zune_jpeg::JpegDecoder;

    use super::{Letters, MOST_BYTES, decoded, pixels_of, read};
    use crate::{
        Error,
        colour::{
            Correction,
            tests::{DISPLAY_P3_UNDER_D50, matrix_profile, srgb_curve},
        },
        look,
        turn::Turn,
    };

    const TWO: Size = Size {
        width: 2,
        height: 1,
    };

    fn png(colour: png::ColorType, raw: &[u8]) -> Vec<u8> {
        let mut bytes = Vec::new();

        let mut encoder = png::Encoder::new(&mut bytes, 2, 1);

        encoder.set_color(colour);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(raw)
            .unwrap();
        bytes
    }

    #[test]
    fn a_png_is_read_whatever_its_colours_are() {
        let clear = png(png::ColorType::Rgba, &[255, 0, 0, 255, 0, 255, 0, 128]);
        let plain = png(png::ColorType::Rgb, &[1, 2, 3, 4, 5, 6]);
        let grey = png(png::ColorType::GrayscaleAlpha, &[200, 255, 200, 0]);

        let clear = decoded(&clear, 0).unwrap();

        assert_eq!(clear.size, TWO);
        assert_eq!(clear.bytes, [0, 0, 255, 255, 0, 128, 0, 128]);
        assert_eq!(
            decoded(&plain, 0).unwrap().bytes,
            [3, 2, 1, 255, 6, 5, 4, 255]
        );
        assert_eq!(
            decoded(&grey, 0).unwrap().bytes,
            [200, 200, 200, 255, 0, 0, 0, 0]
        );
    }

    #[test]
    fn an_svg_is_drawn_as_large_as_it_is_asked_for() {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="4">
            <rect width="4" height="4" fill="#ff0000"/></svg>"##;
        let pixels = decoded(svg, 32).unwrap();
        let at = |x: usize, y: usize| &pixels.bytes[(y * 32 + x) * 4..][..4];

        assert_eq!((pixels.size.width, pixels.size.height), (32, 16));
        assert_eq!(at(3, 3), [0, 0, 255, 255]);
        assert_eq!(at(28, 3), [0, 0, 0, 0]);
    }

    #[test]
    fn an_svg_reaches_no_other_file() {
        let path = std::env::temp_dir().join(format!("vde-picture-{}.png", std::process::id()));

        std::fs::write(&path, png(png::ColorType::Rgb, &[255; 6])).unwrap();

        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8">
            <image href="{}" width="8" height="8"/></svg>"#,
            path.display()
        );
        let pixels = decoded(svg.as_bytes(), 8).unwrap();

        std::fs::remove_file(&path).unwrap();

        assert!(pixels.bytes.iter().all(|byte| *byte == 0));
    }

    #[test]
    fn what_is_broken_or_no_picture_is_an_error_and_no_crash() {
        let whole = png(png::ColorType::Rgb, &[1, 2, 3, 4, 5, 6]);

        for end in 8..whole.len() - 13 {
            assert!(decoded(&whole[..end], 16).is_err(), "{end}");
        }

        for bytes in [
            b"".as_slice(),
            b"text",
            b"\xff\xd8\xff\xe0",
            b"RIFF\0\0\0\0WEBP",
            b"<svg",
        ] {
            assert!(decoded(bytes, 16).is_err());
        }

        assert!(matches!(decoded(b"text", 16), Err(Error::Unknown)));
    }

    #[test]
    fn a_named_pipe_is_refused_without_waiting() {
        let path = env::temp_dir().join(format!("vde-picture-fifo-{}", process::id()));
        let _ = fs::remove_file(&path);

        assert!(
            Command::new("mkfifo")
                .arg(&path)
                .status()
                .unwrap()
                .success()
        );

        let (sent, received) = mpsc::channel();
        let target = path.clone();

        thread::spawn(move || {
            let _ = sent.send(matches!(read(&target, 32), Err(Error::NotAFile { .. })));
        });

        let result = received.recv_timeout(Duration::from_millis(500));
        let _ = fs::remove_file(&path);

        assert_eq!(result, Ok(true));
    }

    #[test]
    fn a_file_larger_than_the_bound_is_refused() {
        let path = env::temp_dir().join(format!("vde-picture-big-{}", process::id()));
        let file = fs::File::create(&path).unwrap();

        file.set_len(MOST_BYTES + 1).unwrap();

        let result = read(&path, 32);

        fs::remove_file(&path).unwrap();

        assert!(matches!(result, Err(Error::TooBig { most, .. }) if most == MOST_BYTES));
    }

    #[test]
    #[ignore = "measures time and tells nothing in a debug build"]
    fn how_long_twenty_four_million_pixels_take() {
        let size = Size {
            width: 6000,
            height: 4000,
        };
        let raw: Vec<u8> = (0..6000_u32 * 4000 * 3)
            .map(|place| (place.wrapping_mul(2_654_435_761) >> 24) as u8)
            .collect();
        let profile = matrix_profile(DISPLAY_P3_UNDER_D50, srgb_curve());

        let correction = timed("reading a profile", || Correction::of_a_profile(&profile));
        let plain = timed("letters alone", || {
            pixels_of(size, &raw, Letters::Rgb, None)
        });

        timed("letters and colours", || {
            pixels_of(size, &raw, Letters::Rgb, correction.as_ref())
        });
        timed("turning a quarter", || Turn::of(6).applied(plain.clone()));
        timed("turning half", || Turn::of(3).applied(plain.clone()));
        timed("cloning", || plain.clone());

        if let Some(path) = env::var_os("VDE_PICTURE_JPEG") {
            let bytes = timed("reading the file", || fs::read(&path).unwrap());

            timed("the JPEG alone", || {
                let mut decoder = JpegDecoder::new(ZCursor::new(&bytes));

                decoder.decode().unwrap()
            });
            timed("the JPEG as looked at", || {
                look(Path::new(&path), 0).unwrap()
            });
        }
    }

    fn timed<T>(what: &str, work: impl Fn() -> T) -> T {
        let mut quickest = Duration::MAX;
        let mut made = None;

        for _ in 0..5 {
            drop(made.take());

            let began = Instant::now();

            made = Some(black_box(work()));
            quickest = quickest.min(began.elapsed());
        }

        println!("{what}: {quickest:?}");
        made.unwrap()
    }
}
