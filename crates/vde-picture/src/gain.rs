mod cut;
mod told;

use std::{
    array,
    io::Cursor,
    ops::ControlFlow,
    sync::atomic::{AtomicU16, Ordering},
};

use vde_color::{Colours, Matrix, Primaries, Signal, icc::Profile};
use vde_core::{Deep, Size};
use zune_core::{bytestream::ZCursor, colorspace::ColorSpace};
use zune_jpeg::JpegDecoder;

pub(crate) use crate::gain::cut::with_the_map_of;
use crate::{
    bands::in_bands,
    deep::{Encoder, colours_said},
    error::{Error, Result},
    preview::mpf_entries,
    read::{Letters, Unsaid, correction_of_a_jpeg, jpeg_decoder, sized},
    shot::{EXIF, Tiff, walk_a_jpeg},
};

const LEVELS: usize = 255 * 16 + 1;
const MOST_STOPS: f64 = 16.0;
const MOST_OFFSET: f64 = 1.0;

const EXIF_AND_XMP_HOLDER: u8 = 0xe1;
const ISO_AND_MPF_HOLDER: u8 = 0xe2;
const XMP: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";
const ISO: &[u8] = b"urn:iso:std:iso:ts:21496:-1\0";
const MPF: &[u8] = b"MPF\0";

const MANY_CHANNELS: u8 = 0x80;
const IN_THE_BASE_COLOURS: u8 = 0x40;
const ONE_DENOMINATOR: u8 = 0x08;
const FROM_BRIGHT_TO_PLAIN: u8 = 0x04;

const VERSION_OF_ULTRA_HDR: &str = "hdrgm:Version";
const POWER_OF_APPLES_MAP: f64 = 2.2;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Headroom {
    hundredths_of_a_stop: u16,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Stops {
    least: [f64; 3],
    most: [f64; 3],
    gamma: [f64; 3],
    offset_of_the_base: [f64; 3],
    offset_of_the_bright: [f64; 3],
    from: f64,
    to: f64,
    is_in_other_colours: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Rule {
    InStops(Stops),
    Apple { headroom: f64 },
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct GainMap<'a> {
    jpeg: &'a [u8],
    rule: Rule,
}

struct Raising {
    factors: Box<[[f32; LEVELS]; 3]>,
    offset_of_the_base: [f32; 3],
    offset_of_the_bright: [f32; 3],
}

struct Base {
    size: Size,
    letters: Letters,
    colours: Colours,
    profile: Option<Vec<u8>>,
}

struct Head<'a> {
    decoder: JpegDecoder<ZCursor<&'a [u8]>>,
    size: Size,
    channels: usize,
}

struct Samples {
    size: Size,
    channels: usize,
    bytes: Vec<u8>,
    profile: Option<Vec<u8>>,
}

#[derive(Clone, Copy)]
struct Between {
    first: usize,
    second: usize,
    along: u32,
}

pub(crate) struct Raised<'a> {
    base: &'a [u8],
    size: Size,
    letters: Letters,
    map: Samples,
    raising: Raising,
    lights: [[f32; 256]; 3],
    into_other_colours: Option<[[f32; 3]; 3]>,
    primaries: Primaries,
}

#[derive(Debug, Default)]
struct Segments<'a> {
    exif: Option<&'a [u8]>,
    xmp: Option<&'a str>,
    iso: Option<&'a [u8]>,
    mpf: Option<(&'a [u8], usize)>,
}

impl Headroom {
    pub const NONE: Self = Self {
        hundredths_of_a_stop: 0,
    };

    pub fn of(times_white: f64) -> Self {
        let stops = times_white.max(1.0).log2().min(MOST_STOPS);

        Self {
            hundredths_of_a_stop: (stops * 100.0).round() as u16,
        }
    }

    pub(crate) const fn from_hundredths(hundredths_of_a_stop: u16) -> Self {
        Self {
            hundredths_of_a_stop,
        }
    }

    pub(crate) const fn hundredths(self) -> u16 {
        self.hundredths_of_a_stop
    }

    fn stops(self) -> f64 {
        f64::from(self.hundredths_of_a_stop) / 100.0
    }
}

impl Stops {
    fn is_sound(&self) -> bool {
        let stops = |number: f64| (-MOST_STOPS..=MOST_STOPS).contains(&number);
        let offset = |number: f64| (-MOST_OFFSET..=MOST_OFFSET).contains(&number);

        (0..3).all(|channel| {
            stops(self.least[channel])
                && stops(self.most[channel])
                && self.least[channel] <= self.most[channel]
                && (0.01..=100.0).contains(&self.gamma[channel])
                && offset(self.offset_of_the_base[channel])
                && offset(self.offset_of_the_bright[channel])
        }) && 0.0 <= self.from
            && self.from < self.to
            && self.to <= MOST_STOPS
    }
}

impl Rule {
    fn raising(&self, headroom: Headroom) -> Option<Raising> {
        let table = |factor: &dyn Fn(f64) -> f64| -> [f32; LEVELS] {
            array::from_fn(|level| factor(level as f64 / (LEVELS - 1) as f64) as f32)
        };

        match *self {
            Self::InStops(stops) => {
                let weight =
                    ((headroom.stops() - stops.from) / (stops.to - stops.from)).clamp(0.0, 1.0);

                (weight > 0.0).then(|| Raising {
                    factors: Box::new(array::from_fn(|channel| {
                        let (least, most) = (stops.least[channel], stops.most[channel]);

                        table(&|value| {
                            let along = value.powf(stops.gamma[channel].recip());

                            ((least + (most - least) * along) * weight).exp2()
                        })
                    })),
                    offset_of_the_base: stops.offset_of_the_base.map(|offset| offset as f32),
                    offset_of_the_bright: stops.offset_of_the_bright.map(|offset| offset as f32),
                })
            }

            Self::Apple { headroom: most } => {
                let reached = headroom.stops().min(most.log2()).exp2();

                (reached > 1.0).then(|| Raising {
                    factors: Box::new(
                        [table(&|value| 1.0 + (reached - 1.0) * value.powf(POWER_OF_APPLES_MAP));
                            3],
                    ),
                    offset_of_the_base: [0.0; 3],
                    offset_of_the_bright: [0.0; 3],
                })
            }
        }
    }

    const fn is_in_other_colours(&self) -> bool {
        matches!(
            self,
            Self::InStops(Stops {
                is_in_other_colours: true,
                ..
            })
        )
    }
}

impl Base {
    fn of(jpeg: &[u8]) -> Option<Self> {
        let mut decoder = jpeg_decoder(jpeg, ColorSpace::RGB);

        decoder.decode_headers().ok()?;

        let (width, height) = decoder.dimensions()?;

        let size = sized(width, height).ok()?;
        let letters = match decoder.input_colorspace()? {
            ColorSpace::Luma => Letters::Grey,
            ColorSpace::YCbCr => Letters::Rgb,
            _ => return None,
        };
        let correction = correction_of_a_jpeg(&decoder, Unsaid::Srgb);

        let colours = colours_said(letters, correction.as_ref())?;

        (!colours.signal.is_hdr()).then(|| Self {
            size,
            letters,
            colours,
            profile: decoder.icc_profile(),
        })
    }
}

impl<'a> Head<'a> {
    fn of_a_map(jpeg: &'a [u8], most: Size) -> Option<Self> {
        let mut decoder = jpeg_decoder(jpeg, ColorSpace::RGB);

        decoder.decode_headers().ok()?;

        let (width, height) = decoder.dimensions()?;

        let size = sized(width, height).ok()?;

        (size.width <= most.width && size.height <= most.height).then_some(())?;

        let channels = match decoder.input_colorspace()? {
            ColorSpace::Luma => 1,
            ColorSpace::YCbCr | ColorSpace::RGB => 3,
            _ => return None,
        };

        Some(Self {
            decoder,
            size,
            channels,
        })
    }
}

impl Samples {
    fn of_a_map(jpeg: &[u8], most: Size) -> Option<Self> {
        Self::decoded(Head::of_a_map(jpeg, most)?)
    }

    fn decoded(head: Head<'_>) -> Option<Self> {
        let Head {
            mut decoder,
            size,
            channels,
        } = head;

        if channels == 1 {
            let options = decoder.options().jpeg_set_out_colorspace(ColorSpace::Luma);

            decoder.set_options(options);
        }

        let profile = decoder.icc_profile();
        let bytes = decoder.decode().ok()?;

        let length = size.width as usize * size.height as usize * channels;

        (bytes.len() >= length).then_some(Self {
            size,
            channels,
            bytes,
            profile,
        })
    }

    fn mix_the_rows(&self, down: Between, mixed: &mut [u32]) {
        let length = mixed.len();
        let row = |at: usize| &self.bytes[at * length..][..length];

        for ((mixed, upper), lower) in mixed.iter_mut().zip(row(down.first)).zip(row(down.second)) {
            *mixed = u32::from(*upper) * (256 - down.along) + u32::from(*lower) * down.along;
        }
    }
}

impl Between {
    fn of(place: usize, of: usize, within: usize) -> Self {
        let at = ((2 * place + 1) as u64 * within as u64 * 128 / of as u64).saturating_sub(128);

        Self::at(at, 0, within - 1)
    }

    fn at(at: u64, least: usize, most: usize) -> Self {
        let at = at.clamp(least as u64 * 256, most as u64 * 256);
        let first = (at >> 8) as usize;

        Self {
            first,
            second: (first + 1).min(most),
            along: (at & 255) as u32,
        }
    }
}

impl<'a> GainMap<'a> {
    pub(crate) fn of(bytes: &'a [u8]) -> Option<Self> {
        let primary = Segments::of(bytes);

        let (mpf, begins_at) = primary.mpf?;

        mpf_entries(mpf, begins_at as u64)
            .into_iter()
            .filter(|(_, stored)| stored.at > begins_at as u64)
            .find_map(|(_, stored)| {
                let start = usize::try_from(stored.at).ok()?;
                let end = start.checked_add(usize::try_from(stored.length).ok()?)?;

                let jpeg = bytes.get(start..end.min(bytes.len()))?;

                jpeg.starts_with(b"\xff\xd8").then_some(())?;

                let rule = rule_of(&Segments::of(jpeg), primary.exif)?;

                Some(Self { jpeg, rule })
            })
    }

    pub(crate) fn raised(&self, base: &'a [u8], headroom: Headroom) -> Option<Raised<'a>> {
        let raising = self.rule.raising(headroom)?;

        let Base {
            size,
            letters,
            colours,
            ..
        } = Base::of(base)?;

        let map = Samples::of_a_map(self.jpeg, size)?;
        let other = self
            .rule
            .is_in_other_colours()
            .then_some(map.profile.as_deref())
            .flatten()
            .and_then(primaries_of);
        let into_other_colours = match other {
            Some(other) => Some(narrowed(&colours.primaries.conversion_to(&other)?)),
            None => None,
        };

        let levels: [[f64; 3]; 256] =
            array::from_fn(|level| colours.signal.light_of_each([level as f64 / 255.0; 3]));
        let lights =
            array::from_fn(|channel| array::from_fn(|level| levels[level][channel] as f32));

        Some(Raised {
            base,
            size,
            letters,
            map,
            raising,
            lights,
            into_other_colours,
            primaries: other.unwrap_or(colours.primaries),
        })
    }
}

impl Raised<'_> {
    pub(crate) const fn size(&self) -> Size {
        self.size
    }

    pub(crate) fn lay_into(&self, into: &mut [u8]) -> Result<Deep> {
        self.decode_the_base_into(into)?;

        let encoder = Encoder::in_pq();
        let brightest = AtomicU16::new(0);
        let (width, height) = (self.size.width as usize, self.size.height as usize);
        let across: Vec<Between> = (0..width)
            .map(|x| Between::of(x, width, self.map.size.width as usize))
            .collect();

        in_bands(into.as_chunks_mut::<4>().0, width, |first, band| {
            let mut mixed = vec![0; self.map.size.width as usize * self.map.channels];
            let mut most = 0;

            for (line, to) in band.chunks_mut(width).enumerate() {
                let down = Between::of(first + line, height, self.map.size.height as usize);

                self.map.mix_the_rows(down, &mut mixed);
                most = most.max(if self.map.channels == 1 {
                    self.lay_a_line::<1>(&mixed, &across, &encoder, to)
                } else {
                    self.lay_a_line::<3>(&mixed, &across, &encoder, to)
                });
            }

            brightest.fetch_max(most, Ordering::Relaxed);
        });

        let nits = Signal::Pq.usual_nits();
        let signal = f64::from(brightest.into_inner()) / f64::from(Deep::MOST_CODE);

        let light = Signal::Pq.light_of_each([signal; 3])[0] * nits.most / nits.white;

        Ok(Deep {
            colours: Colours {
                primaries: self.primaries,
                signal: Signal::Pq,
            },
            most_light: light.max(1.0),
        })
    }

    fn decode_the_base_into(&self, into: &mut [u8]) -> Result<()> {
        let failed = |source| Error::Jpeg {
            source: Box::new(source),
        };
        let out = if self.letters.are_grey() {
            ColorSpace::Luma
        } else {
            ColorSpace::BGRA
        };
        let mut decoder = jpeg_decoder(self.base, out);

        if self.letters.are_grey() {
            let greys = decoder.decode().map_err(failed)?;

            for (pixel, grey) in into.as_chunks_mut::<4>().0.iter_mut().zip(greys) {
                *pixel = [grey; 4];
            }

            Ok(())
        } else {
            decoder.decode_into(into).map_err(failed)
        }
    }

    fn lay_a_line<const CHANNELS_OF_THE_MAP: usize>(
        &self,
        mixed: &[u32],
        across: &[Between],
        encoder: &Encoder,
        to: &mut [[u8; 4]],
    ) -> u16 {
        let Raising {
            factors,
            offset_of_the_base,
            offset_of_the_bright,
        } = &self.raising;
        let mixed = mixed.as_chunks::<CHANNELS_OF_THE_MAP>().0;
        let mut most = 0;

        for (pixel, between) in to.iter_mut().zip(across) {
            let (first, second) = (&mixed[between.first], &mixed[between.second]);

            let level = |channel: usize| {
                let channel = channel.min(CHANNELS_OF_THE_MAP - 1);
                let level = (first[channel] * (256 - between.along)
                    + second[channel] * between.along)
                    >> 12;

                (level as usize).min(LEVELS - 1)
            };

            let [blue, green, red, _] = *pixel;

            let mut light = [
                self.lights[0][usize::from(red)],
                self.lights[1][usize::from(green)],
                self.lights[2][usize::from(blue)],
            ];

            if let Some(matrix) = &self.into_other_colours {
                light = matrix.map(|row| row[0] * light[0] + row[1] * light[1] + row[2] * light[2]);
            }

            let code = |channel: usize| {
                encoder.code_of(
                    (light[channel] + offset_of_the_base[channel])
                        * factors[channel][level(channel)]
                        - offset_of_the_bright[channel],
                )
            };
            let codes = [code(0), code(1), code(2)];

            most = most.max(codes[0]).max(codes[1]).max(codes[2]);
            *pixel = Deep::pixel_of(codes);
        }

        most
    }
}

impl<'a> Segments<'a> {
    fn of(jpeg: &'a [u8]) -> Self {
        let mut segments = Self::default();

        walk_a_jpeg(&mut Cursor::new(jpeg), |_, kind, at, length| {
            let (start, length) = (at as usize, length as usize);

            let Some(body) = jpeg.get(start..start + length) else {
                return ControlFlow::Break(());
            };

            if kind == EXIF_AND_XMP_HOLDER {
                if segments.exif.is_none() {
                    segments.exif = body.strip_prefix(EXIF);
                }

                if segments.xmp.is_none() {
                    segments.xmp = body
                        .strip_prefix(XMP)
                        .and_then(|xmp| std::str::from_utf8(xmp).ok());
                }
            }

            if kind == ISO_AND_MPF_HOLDER {
                if segments.iso.is_none() {
                    segments.iso = body.strip_prefix(ISO);
                }

                if segments.mpf.is_none() {
                    segments.mpf = body.strip_prefix(MPF).map(|mpf| (mpf, start + MPF.len()));
                }
            }

            ControlFlow::Continue(())
        });

        segments
    }
}

fn primaries_of(profile: &[u8]) -> Option<Primaries> {
    let described = Profile::from_bytes(profile).ok()?.described().ok()?;

    Some(described.primaries).filter(Primaries::are_plausible)
}

fn rule_of(map: &Segments<'_>, exif_of_the_base: Option<&[u8]>) -> Option<Rule> {
    const APPLES_MAP: &str = "urn:com:apple:photo:2020:aux:hdrgainmap";
    const MOST_OF_APPLE: f64 = 64.0;

    if let Some(stops) = map.iso.and_then(of_iso_21496) {
        return Some(Rule::InStops(stops));
    }

    let xmp = map.xmp?;

    if xmp.contains(VERSION_OF_ULTRA_HDR) {
        return of_ultra_hdr(xmp).map(Rule::InStops);
    }

    xmp.contains(APPLES_MAP).then_some(())?;

    let headroom = match said_in_xmp(xmp, "HDRGainMap:HDRGainMapHeadroom") {
        Some(said) => said.first()?.trim().parse().ok()?,
        None => headroom_of_apples_notes(exif_of_the_base?)?,
    };

    (headroom > 1.0 && headroom <= MOST_OF_APPLE).then_some(Rule::Apple { headroom })
}

fn said_in_xmp<'a>(xmp: &'a str, name: &str) -> Option<Vec<&'a str>> {
    for (at, _) in xmp.match_indices(name) {
        let before = &xmp[..at];
        let after = &xmp[at + name.len()..];

        if before.ends_with('<') {
            let Some(rest) = after.strip_prefix('>') else {
                continue;
            };
            let held = rest.split_once("</").map(|(held, _)| held)?;

            if !held.trim_start().starts_with('<') {
                return Some(vec![held]);
            }

            let (list, _) = rest.split_once(&format!("</{name}>"))?;

            return Some(
                list.split("<rdf:li>")
                    .skip(1)
                    .filter_map(|item| item.split_once("</rdf:li>").map(|(item, _)| item))
                    .collect(),
            );
        }

        if let Some(rest) = after.trim_start().strip_prefix('=') {
            let rest = rest.trim_start();
            let quote = rest
                .chars()
                .next()
                .filter(|quote| ['"', '\''].contains(quote))?;

            return rest[1..].split_once(quote).map(|(said, _)| vec![said]);
        }
    }

    None
}

fn of_ultra_hdr(xmp: &str) -> Option<Stops> {
    const USUAL_OFFSET: f64 = 1.0 / 64.0;

    let per_channel = |name: &str, unsaid: Option<f64>| -> Option<[f64; 3]> {
        let Some(said) = said_in_xmp(xmp, name) else {
            return unsaid.map(|unsaid| [unsaid; 3]);
        };
        let numbers: Vec<f64> = said
            .iter()
            .map(|number| number.trim().parse().ok())
            .collect::<Option<_>>()?;

        match numbers[..] {
            [all] => Some([all; 3]),
            [red, green, blue] => Some([red, green, blue]),
            _ => None,
        }
    };
    let one =
        |name: &str, unsaid: Option<f64>| per_channel(name, unsaid).map(|[first, _, _]| first);

    let is_of_a_bright_base = said_in_xmp(xmp, "hdrgm:BaseRenditionIsHDR")
        .is_some_and(|said| said.first().is_none_or(|said| said.trim() != "False"));

    if is_of_a_bright_base {
        return None;
    }

    let stops = Stops {
        least: per_channel("hdrgm:GainMapMin", Some(0.0))?,
        most: per_channel("hdrgm:GainMapMax", None)?,
        gamma: per_channel("hdrgm:Gamma", Some(1.0))?,
        offset_of_the_base: per_channel("hdrgm:OffsetSDR", Some(USUAL_OFFSET))?,
        offset_of_the_bright: per_channel("hdrgm:OffsetHDR", Some(USUAL_OFFSET))?,
        from: one("hdrgm:HDRCapacityMin", Some(0.0))?,
        to: one("hdrgm:HDRCapacityMax", None)?,
        is_in_other_colours: false,
    };

    stops.is_sound().then_some(stops)
}

fn of_iso_21496(written: &[u8]) -> Option<Stops> {
    let mut rest = written;

    let mut next = |length: usize| {
        let (taken, after) = rest.split_at_checked(length)?;

        rest = after;
        Some(
            taken
                .iter()
                .fold(0_u32, |number, byte| number << 8 | u32::from(*byte)),
        )
    };

    (next(2)? == 0).then_some(())?;
    next(2)?;

    let flags = next(1)? as u8;

    (flags & FROM_BRIGHT_TO_PLAIN == 0).then_some(())?;

    let common = if flags & ONE_DENOMINATOR == 0 {
        None
    } else {
        Some(next(4)?)
    };
    let mut fraction = |is_signed: bool| {
        let top = next(4)?;
        let bottom = match common {
            Some(bottom) => bottom,
            None => next(4)?,
        };
        let top = if is_signed {
            f64::from(top.cast_signed())
        } else {
            f64::from(top)
        };

        (bottom != 0).then(|| top / f64::from(bottom))
    };

    let from = fraction(false)?;
    let to = fraction(false)?;

    let mut stops = Stops {
        least: [0.0; 3],
        most: [0.0; 3],
        gamma: [1.0; 3],
        offset_of_the_base: [0.0; 3],
        offset_of_the_bright: [0.0; 3],
        from,
        to,
        is_in_other_colours: flags & IN_THE_BASE_COLOURS == 0,
    };
    let channels = if flags & MANY_CHANNELS == 0 { 1 } else { 3 };

    for channel in 0..channels {
        stops.least[channel] = fraction(true)?;
        stops.most[channel] = fraction(true)?;
        stops.gamma[channel] = fraction(false)?;
        stops.offset_of_the_base[channel] = fraction(true)?;
        stops.offset_of_the_bright[channel] = fraction(true)?;
    }

    for of in [
        &mut stops.least,
        &mut stops.most,
        &mut stops.gamma,
        &mut stops.offset_of_the_base,
        &mut stops.offset_of_the_bright,
    ] {
        if channels == 1 {
            *of = [of[0]; 3];
        }
    }

    stops.is_sound().then_some(stops)
}

fn headroom_of_apples_notes(exif: &[u8]) -> Option<f64> {
    const MORE: u16 = 0x8769;
    const NOTES: u16 = 0x927c;
    const HEADROOM: u16 = 0x0021;
    const GAIN: u16 = 0x0030;
    const APPLES: &[u8] = b"Apple iOS\0\0\x01MM";
    const SIGNED_RATIONAL: u16 = 10;

    let (tiff, first) = Tiff::of(exif)?;

    let more = tiff
        .tags(first)
        .into_iter()
        .find(|tag| tag.number == MORE)?;
    let notes = tiff
        .tags(tiff.whole(&more)?)
        .into_iter()
        .find(|tag| tag.number == NOTES)?;
    let notes = exif.get(tiff.value_at(&notes)?..)?;

    notes.starts_with(APPLES).then_some(())?;

    let apples = Tiff::ordered(notes, false);
    let tags = apples.tags(APPLES.len() as u32);

    let number = |number: u16| {
        let tag = tags
            .iter()
            .find(|tag| tag.number == number && tag.kind == SIGNED_RATIONAL)?;
        let at = apples.value_at(tag)?;
        let top = apples.long(at)?.cast_signed();
        let bottom = apples.long(at.checked_add(4)?)?.cast_signed();

        (bottom != 0).then(|| f64::from(top) / f64::from(bottom))
    };

    let (headroom, gain) = (number(HEADROOM)?, number(GAIN)?);

    let stops = match (headroom < 1.0, gain <= 0.01) {
        (true, true) => -20.0 * gain + 1.8,
        (true, false) => -0.101 * gain + 1.601,
        (false, true) => -70.0 * gain + 3.0,
        (false, false) => -0.303 * gain + 2.303,
    };

    Some(stops.clamp(0.0, MOST_STOPS).exp2())
}

fn narrowed(matrix: &Matrix) -> [[f32; 3]; 3] {
    matrix.0.map(|row| row.map(|number| number as f32))
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use jpeg_encoder::{ColorType, Encoder};
    use vde_color::{Primaries, Signal, Transfer};
    use vde_core::{Deep, Pixels};

    use super::{GainMap, Headroom};
    use crate::{
        decoded,
        made::{coloured, painted, profile_segments, segment, with_a_map, xmp_segment},
        turn::Turn,
    };

    const WHITE: u8 = 255;
    const PLAIN: &str = "hdrgm:Version=\"1.0\" hdrgm:GainMapMax=\"2\" hdrgm:HDRCapacityMax=\"2\" \
                         hdrgm:OffsetSDR=\"0\" hdrgm:OffsetHDR=\"0\"/>";

    fn light_of(level: u8) -> f64 {
        Transfer::REFERENCE.decoded(f64::from(level) / 255.0)
    }

    fn code_of(light: f64) -> u16 {
        (Transfer::Pq { white_nits: 203.0 }.encoded(light) * 1023.0).round() as u16
    }

    fn grey(width: u16, height: u16, level: u8) -> Vec<u8> {
        painted(width, height, &[], |_, _| level)
    }

    fn map_that_says(said: &str, level: u8) -> Vec<u8> {
        painted(8, 8, &[xmp_segment(said)], |_, _| level)
    }

    fn phone_picture(base: u8, said: &str, level: u8) -> Vec<u8> {
        with_a_map(&grey(16, 8, base), &[], &map_that_says(said, level))
    }

    fn codes(bytes: &[u8], screen: f64) -> Option<(Vec<[u16; 3]>, f64)> {
        let raised = GainMap::of(bytes)?.raised(bytes, Headroom::of(screen))?;
        let size = raised.size();
        let mut pixels = vec![0; (size.width * size.height * 4) as usize];

        let deep = raised.lay_into(&mut pixels).ok()?;

        assert_eq!(deep.colours.signal, Signal::Pq);

        Some((
            pixels
                .as_chunks()
                .0
                .iter()
                .map(|pixel| Deep::codes_of(*pixel))
                .collect(),
            deep.most_light,
        ))
    }

    fn first_is_near(bytes: &[u8], screen: f64, light: [f64; 3]) {
        let (codes, _) = codes(bytes, screen).unwrap();

        for (code, light) in codes[0].iter().zip(light) {
            assert!(
                code.abs_diff(code_of(light)) <= 1,
                "{:?} on a screen of {screen}: {light}",
                codes[0]
            );
        }
    }

    pub(super) fn fractions(numbers: &[(i32, u32)]) -> Vec<u8> {
        numbers
            .iter()
            .flat_map(|(top, bottom)| [top.to_be_bytes(), bottom.to_be_bytes()].concat())
            .collect()
    }

    pub(super) fn iso_segment(flags: u8, numbers: &[u8]) -> Vec<u8> {
        segment(
            0xe2,
            &[
                &b"urn:iso:std:iso:ts:21496:-1\0"[..],
                &[0, 0, 0, 0, flags],
                numbers,
            ]
            .concat(),
        )
    }

    fn map_in_iso(flags: u8, numbers: &[u8]) -> Vec<u8> {
        painted(8, 8, &[iso_segment(flags, numbers)], |_, _| WHITE)
    }

    pub(super) fn apples_exif(headroom: (i32, i32), gain: (i32, i32), orientation: u16) -> Vec<u8> {
        let entry = |number: u16, kind: u16, count: u32, value: [u8; 4]| {
            [
                &number.to_be_bytes()[..],
                &kind.to_be_bytes(),
                &count.to_be_bytes(),
                &value,
            ]
            .concat()
        };
        let directory = |entries: &[Vec<u8>]| {
            [
                &(entries.len() as u16).to_be_bytes()[..],
                &entries.concat(),
                &[0; 4],
            ]
            .concat()
        };
        let long = u32::to_be_bytes;
        let (more, notes) = (8 + 2 + 2 * 12 + 4, 8 + 2 + 2 * 12 + 4 + 2 + 12 + 4);
        let numbers = 14 + 2 + 2 * 12 + 4;

        let note = [
            &b"Apple iOS\0\0\x01MM"[..],
            &directory(&[
                entry(0x0021, 10, 1, long(numbers)),
                entry(0x0030, 10, 1, long(numbers + 8)),
            ]),
            &[headroom.0, headroom.1, gain.0, gain.1]
                .map(i32::to_be_bytes)
                .concat(),
        ]
        .concat();
        let tiff = [
            &b"MM\0*"[..],
            &long(8),
            &directory(&[
                entry(0x0112, 3, 1, [0, orientation as u8, 0, 0]),
                entry(0x8769, 4, 1, long(more)),
            ]),
            &directory(&[entry(0x927c, 7, note.len() as u32, long(notes))]),
            &note,
        ]
        .concat();

        segment(0xe1, &[&b"Exif\0\0"[..], &tiff].concat())
    }

    fn apples_map(said: &str, level: u8) -> Vec<u8> {
        let said = format!(
            "apdi:AuxiliaryImageType=\"urn:com:apple:photo:2020:aux:hdrgainmap\" \
             HDRGainMap:HDRGainMapVersion=\"65536\"{said}/>"
        );

        map_that_says(&said, level)
    }

    #[test]
    fn a_map_counts_as_far_as_the_screen_has_light_past_white() {
        let bytes = phone_picture(WHITE, PLAIN, WHITE);

        for (screen, light) in [(8.0, 4.0), (4.0, 4.0), (2.0, 2.0)] {
            first_is_near(&bytes, screen, [light; 3]);
        }

        let half_way = phone_picture(128, PLAIN, WHITE);

        first_is_near(&half_way, 4.0, [light_of(128) * 4.0; 3]);

        assert!((codes(&bytes, 4.0).unwrap().1 - 4.0).abs() < 0.1);
        assert!(codes(&bytes, 1.0).is_none());
        assert!(codes(&bytes, 0.0).is_none());
    }

    #[test]
    fn a_screen_without_light_past_white_sees_the_base_picture_as_it_is() {
        let base = grey(16, 8, 90);
        let bytes = with_a_map(&base, &[], &map_that_says(PLAIN, WHITE));

        assert_eq!(decoded(&bytes, 0).unwrap(), decoded(&base, 0).unwrap());
    }

    #[test]
    fn what_ultra_hdr_leaves_unsaid_is_taken_as_it_says_to() {
        let said = "hdrgm:Version=\"1.0\" hdrgm:GainMapMax=\"3\" hdrgm:HDRCapacityMax=\"3\"/>";
        let bytes = phone_picture(128, said, WHITE);
        let offset = 1.0 / 64.0;

        first_is_near(&bytes, 8.0, [(light_of(128) + offset) * 8.0 - offset; 3]);
    }

    #[test]
    fn the_map_is_read_by_its_own_gamma_between_its_least_and_most() {
        let said = "hdrgm:Version=\"1.0\" hdrgm:GainMapMin=\"-1\" hdrgm:GainMapMax=\"3\" \
                    hdrgm:Gamma=\"2\" hdrgm:HDRCapacityMin=\"1\" hdrgm:HDRCapacityMax=\"3\" \
                    hdrgm:OffsetSDR=\"0\" hdrgm:OffsetHDR=\"0\"/>";
        let bytes = phone_picture(WHITE, said, 64);
        let stops = -1.0 + 4.0 * (64.0_f64 / 255.0).sqrt();

        first_is_near(&bytes, 8.0, [stops.exp2(); 3]);
        first_is_near(&bytes, 4.0, [(stops * 0.5).exp2(); 3]);

        assert!(codes(&bytes, 2.0).is_none());
    }

    #[test]
    fn each_channel_may_have_numbers_of_its_own_in_a_list() {
        let said = "hdrgm:Version=\"1.0\"><hdrgm:GainMapMax><rdf:Seq><rdf:li>1</rdf:li>\
                    <rdf:li>2</rdf:li><rdf:li> 3 </rdf:li></rdf:Seq></hdrgm:GainMapMax>\
                    <hdrgm:HDRCapacityMax>3</hdrgm:HDRCapacityMax>\
                    <hdrgm:OffsetSDR>0</hdrgm:OffsetSDR><hdrgm:OffsetHDR>0</hdrgm:OffsetHDR>\
                    </rdf:Description>";

        first_is_near(&phone_picture(WHITE, said, WHITE), 8.0, [2.0, 4.0, 8.0]);
    }

    #[test]
    fn a_small_map_is_stretched_over_the_picture_by_the_places_of_its_samples() {
        let map = painted(16, 8, &[xmp_segment(PLAIN)], |column, _| {
            if column == 0 { 0 } else { WHITE }
        });
        let bytes = with_a_map(&grey(32, 16, WHITE), &[], &map);

        let (codes, _) = codes(&bytes, 4.0).unwrap();

        for (x, share) in [
            (0, 0.0),
            (14, 0.0),
            (15, 0.25),
            (16, 0.75),
            (17, 1.0),
            (31, 1.0),
        ] {
            let light = f64::exp2(2.0 * share);

            for y in [0, 15] {
                assert!(
                    codes[y * 32 + x][1].abs_diff(code_of(light)) <= 1,
                    "{x} {y}"
                );
            }
        }
    }

    #[test]
    fn a_large_picture_is_raised_the_same_in_every_band() {
        let map = painted(8, 64, &[xmp_segment(PLAIN)], |_, y| (y / 8) as u8 * 36);
        let bytes = with_a_map(&grey(1024, 1024, WHITE), &[], &map);

        let (codes, _) = codes(&bytes, 4.0).unwrap();

        let row = |y: usize| &codes[y * 1024..][..1024];

        for y in 0..1023 {
            assert!(row(y).iter().all(|code| *code == row(y)[0]), "{y}");
            assert!(row(y)[0][0] <= row(y + 1)[0][0], "{y}");
        }

        assert!(row(0)[0][0].abs_diff(code_of(1.0)) <= 1);
        assert!(row(1023)[0][0].abs_diff(code_of(f64::exp2(2.0 * 252.0 / 255.0))) <= 1);
    }

    #[test]
    fn iso_21496_is_read_with_one_channel_or_three_and_comes_before_the_rest() {
        let channel = |most: i32| [(0, 1), (most, 2), (1, 1), (0, 1), (0, 1)];
        let one = [&fractions(&[(0, 1), (4, 2)])[..], &fractions(&channel(4))].concat();
        let three = [
            fractions(&[(0, 1), (6, 2)]),
            fractions(&channel(2)),
            fractions(&channel(4)),
            fractions(&channel(6)),
        ]
        .concat();
        let shared: Vec<u8> = [2_u32, 0, 4, 0, 4, 2, 0, 0]
            .iter()
            .flat_map(|number| number.to_be_bytes())
            .collect();
        let picture = |map: Vec<u8>| with_a_map(&grey(16, 8, WHITE), &[], &map);

        first_is_near(&picture(map_in_iso(0x40, &one)), 4.0, [4.0; 3]);
        first_is_near(&picture(map_in_iso(0x40, &one)), 2.0, [2.0; 3]);
        first_is_near(&picture(map_in_iso(0xc0, &three)), 8.0, [2.0, 4.0, 8.0]);
        first_is_near(&picture(map_in_iso(0x48, &shared)), 4.0, [4.0; 3]);

        let beside_ultra_hdr = painted(
            8,
            8,
            &[xmp_segment(PLAIN), iso_segment(0x40, &three[..16 + 40])],
            |_, _| WHITE,
        );

        first_is_near(&picture(beside_ultra_hdr), 8.0, [2.0; 3]);

        let bright_base = picture(map_in_iso(0x44, &one));
        let version_alone = picture(painted(8, 8, &[iso_segment(0, &[])[..].to_vec()], |_, _| 0));

        assert!(GainMap::of(&bright_base).is_none());
        assert!(GainMap::of(&version_alone).is_none());
    }

    #[test]
    fn a_map_in_the_other_colours_is_applied_in_those_of_its_own_profile() {
        let numbers = [
            &fractions(&[(0, 1), (2, 1)])[..],
            &fractions(&[(0, 1), (2, 1), (1, 1), (0, 1), (0, 1)]),
        ]
        .concat();
        let mut before =
            profile_segments(&crate::colour::tests::p3_profile_that_says_what_it_is(), 1);

        before.push(iso_segment(0, &numbers));

        let map = painted(8, 8, &before, |_, _| WHITE);
        let base = coloured(16, 8, &[], [120, 90, 180]);

        let bytes = with_a_map(&base, &[], &map);
        let raised = GainMap::of(&bytes)
            .unwrap()
            .raised(&bytes, Headroom::of(4.0))
            .unwrap();
        let mut pixels = vec![0; 16 * 8 * 4];

        let into_p3 = Primaries::BT709
            .conversion_to(&Primaries::DISPLAY_P3)
            .unwrap();
        let [blue, green, red, _] = decoded(&base, 0).unwrap().bytes[..4].try_into().unwrap();

        let light = into_p3
            .applied_to([red, green, blue].map(light_of))
            .map(|light| light * 4.0);

        assert!(
            raised
                .lay_into(&mut pixels)
                .unwrap()
                .colours
                .primaries
                .are_near(&Primaries::DISPLAY_P3)
        );

        first_is_near(&bytes, 4.0, light);
    }

    #[test]
    fn apples_map_raises_in_a_straight_line_up_to_what_it_or_the_screen_reaches() {
        let said = " HDRGainMap:HDRGainMapHeadroom=\"5\"";
        let picture = |level| with_a_map(&grey(16, 8, WHITE), &[], &apples_map(said, level));
        let weight = |level: f64| (level / 255.0).powf(2.2);

        first_is_near(&picture(WHITE), 16.0, [5.0; 3]);
        first_is_near(&picture(WHITE), 3.0, [3.0; 3]);
        first_is_near(&picture(128), 16.0, [1.0 + 4.0 * weight(128.0); 3]);

        assert!(codes(&picture(WHITE), 1.0).is_none());
    }

    #[test]
    fn apples_headroom_comes_from_the_notes_of_the_camera_where_the_map_says_none() {
        let notes = apples_exif((6, 5), (1, 200), 1);
        let bytes = with_a_map(&grey(16, 8, WHITE), &[notes], &apples_map("", WHITE));
        let headroom = f64::exp2(-70.0 * 0.005 + 3.0);

        first_is_near(&bytes, 16.0, [headroom; 3]);

        let unsaid = with_a_map(&grey(16, 8, WHITE), &[], &apples_map("", WHITE));

        assert!(GainMap::of(&unsaid).is_none());
    }

    #[test]
    fn a_raised_picture_stands_as_the_camera_was_held() {
        let base = painted(16, 8, &[], |column, _| if column == 0 { WHITE } else { 0 });
        let notes = apples_exif((0, 1), (0, 1), 6);

        let bytes = with_a_map(&base, &[notes], &apples_map("", 0));
        let sight = crate::look::Sight {
            side: 0,
            with_colours: true,
            headroom: Headroom::of(4.0),
        };
        let folder = crate::made::scratch("raised-turned");
        let path = folder.join("a.jpg");

        std::fs::write(&path, &bytes).unwrap();

        let (mut file, length) = crate::opened(&path).unwrap();

        let (pixels, found) =
            crate::look::looked_into(&mut file, &path, length, sight, |extent, _| {
                crate::read::owned(extent)
            })
            .unwrap();
        let expected: Pixels = Turn::of(6).applied(decoded(&base, 0).unwrap());

        assert!(found.follows_the_light);
        assert_eq!(pixels.size, expected.size);

        for (deep, plain) in pixels
            .bytes
            .as_chunks()
            .0
            .iter()
            .zip(expected.bytes.as_chunks::<4>().0)
        {
            let [red, ..] = Deep::codes_of(*deep);

            assert!(
                red.abs_diff(code_of(light_of(plain[0]))) <= 1,
                "{red} {plain:?}"
            );
        }

        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    #[ignore = "measures time and tells little in a debug build"]
    fn how_long_twelve_million_pixels_with_a_map_take() {
        const ROUNDS: usize = 7;

        let encoded = |width: u16, height: u16, colours: ColorType| {
            let length = usize::from(width) * usize::from(height);
            let samples: Vec<u8> = (0..length)
                .flat_map(|at| {
                    let (x, y) = (at % usize::from(width), at / usize::from(width));

                    let grain = ((x * 7919) ^ (y * 104_729)) >> 3 & 15;
                    let level = |by: usize| (by + grain) as u8;

                    [level(x / 24), level(y / 16), level((x + y) / 40)]
                        .into_iter()
                        .take(if colours == ColorType::Luma { 1 } else { 3 })
                })
                .collect();
            let mut bytes = Vec::new();

            Encoder::new(&mut bytes, 90)
                .encode(&samples, width, height, colours)
                .unwrap();
            bytes
        };
        let base = encoded(4000, 3000, ColorType::Rgb);
        let map = encoded(1000, 750, ColorType::Luma);
        let said = xmp_segment(PLAIN);

        let map = [&map[..2], &said, &map[2..]].concat();
        let folder = crate::made::scratch("twelve-million");
        let path = folder.join("phone.jpg");

        std::fs::write(&path, with_a_map(&base, &[], &map)).unwrap();

        for (what, with_colours, headroom) in [
            ("as before", false, Headroom::NONE),
            ("on a screen without HDR", true, Headroom::NONE),
            ("on one with it", true, Headroom::of(4.0)),
        ] {
            let mut times: Vec<_> = (0..ROUNDS)
                .map(|_| {
                    let (mut file, length) = crate::opened(&path).unwrap();
                    let sight = crate::look::Sight {
                        side: 0,
                        with_colours,
                        headroom,
                    };
                    let began = Instant::now();

                    crate::look::looked_into(&mut file, &path, length, sight, |size, _| {
                        crate::read::owned(size)
                    })
                    .unwrap();
                    began.elapsed()
                })
                .collect();

            times.sort_unstable();
            println!(
                "{what}: quickest {:?}, middle {:?}",
                times[0],
                times[ROUNDS / 2]
            );
        }

        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn numbers_that_can_be_none_leave_the_base_picture_alone() {
        let said = |named: &str| {
            format!(
                "hdrgm:Version=\"1.0\" hdrgm:GainMapMax=\"2\" hdrgm:HDRCapacityMax=\"2\" {named}/>"
            )
        };

        for named in [
            "hdrgm:GainMapMin=\"3\"",
            "hdrgm:GainMapMin=\"NaN\"",
            "hdrgm:GainMapMin=\"-inf\"",
            "hdrgm:Gamma=\"0\"",
            "hdrgm:Gamma=\"a lot\"",
            "hdrgm:OffsetSDR=\"1e30\"",
            "hdrgm:HDRCapacityMin=\"2\"",
            "hdrgm:BaseRenditionIsHDR=\"True\"",
        ] {
            assert!(
                GainMap::of(&phone_picture(128, &said(named), 0)).is_none(),
                "{named}"
            );
        }

        for said in [
            "hdrgm:Version=\"1.0\" hdrgm:HDRCapacityMax=\"2\"/>",
            "hdrgm:Version=\"1.0\" hdrgm:GainMapMax=\"2\"/>",
            "hdrgm:Version=\"1.0\" hdrgm:GainMapMax=\"40\" hdrgm:HDRCapacityMax=\"2\"/>",
        ] {
            assert!(
                GainMap::of(&phone_picture(128, said, 0)).is_none(),
                "{said}"
            );
        }

        let zero = map_in_iso(
            0x40,
            &fractions(&[(0, 0), (2, 1), (0, 1), (2, 1), (1, 1), (0, 1), (0, 1)]),
        );

        assert!(GainMap::of(&with_a_map(&grey(16, 8, 0), &[], &zero)).is_none());
    }

    #[test]
    fn a_map_larger_than_its_picture_is_not_taken() {
        let large = painted(32, 8, &[xmp_segment(PLAIN)], |_, _| WHITE);
        let bytes = with_a_map(&grey(16, 8, WHITE), &[], &large);

        assert!(codes(&bytes, 4.0).is_none());
    }

    #[test]
    fn a_picture_with_a_map_that_is_cut_off_or_spoilt_anywhere_is_read_without_a_fault() {
        let numbers = fractions(&[(0, 1), (2, 1), (0, 1), (2, 1), (1, 1), (0, 1), (0, 1)]);
        let wholes = [
            phone_picture(128, PLAIN, WHITE),
            with_a_map(&grey(16, 8, 128), &[], &map_in_iso(0x40, &numbers)),
            with_a_map(
                &grey(16, 8, 128),
                &[apples_exif((6, 5), (1, 200), 1)],
                &apples_map("", WHITE),
            ),
        ];

        for whole in wholes {
            assert!(codes(&whole, 4.0).is_some());

            for length in 0..whole.len() {
                codes(&whole[..length], 4.0);
            }

            for place in 0..whole.len() {
                for spoilt in [0x00, 0x7f, 0x80, 0xff] {
                    let mut bytes = whole.clone();

                    bytes[place] = spoilt;
                    codes(&bytes, 4.0);
                }
            }
        }
    }
}
