use std::{io::Cursor, ops::Range};

use vde_core::{Rect, Size};

use crate::{
    cutting::{
        exif_in_a_jpeg,
        facts::{self, Samples},
        grid::Grid,
        huffman::{BitWriter, Reading, Writing},
        remade::Remaking,
        scans::{Part, Plane, Scan, decoded},
    },
    parts::append_to_a_jpeg,
    read::sized,
    shot::{EXIF, shot_in},
    turn::Turn,
    turning::exif,
};

const SIDE_OF_A_BLOCK: usize = 8;
const MOST_SAMPLING: usize = 4;
const MOST_BLOCKS_IN_A_UNIT: usize = 10;
const TABLES: usize = 4;

const PICTURE_BEGINS: [u8; 2] = [0xff, 0xd8];
const PICTURE_ENDS: u8 = 0xd9;
const BASELINE: u8 = 0xc0;
const EXTENDED: u8 = 0xc1;
const PROGRESSIVE: u8 = 0xc2;
const HUFFMAN_TABLES: u8 = 0xc4;
const SCAN: u8 = 0xda;
const QUANT_TABLES: u8 = 0xdb;
const RESTARTS: u8 = 0xdd;
const JFIF_HOLDER: u8 = 0xe0;
const EXIF_HOLDER: u8 = 0xe1;
const PROFILE_HOLDER: u8 = 0xe2;
const ADOBE_HOLDER: u8 = 0xee;
const COMMENT: u8 = 0xfe;

#[derive(Debug)]
struct Segment {
    marker: u8,
    body: Range<usize>,
    end: usize,
}

#[derive(Clone, Copy, Debug)]
struct Component {
    id: u8,
    sampling: (usize, usize),
    table: usize,
}

#[derive(Debug)]
struct Head {
    size: Size,
    components: Vec<Component>,
    is_progressive: bool,
}

#[derive(Debug)]
struct Coefficients {
    head: Head,
    planes: Vec<Plane>,
    quants: Vec<Vec<u8>>,
    kept: Vec<(u8, Range<usize>)>,
}

#[derive(Default)]
struct Decoding {
    head: Option<Head>,
    planes: Vec<Plane>,
    first_tables: [Option<Reading>; TABLES],
    other_tables: [Option<Reading>; TABLES],
    quants: [Option<Range<usize>>; TABLES],
    quants_of_the_planes: Vec<Option<Range<usize>>>,
    interval: usize,
    scans: usize,
    kept: Vec<(u8, Range<usize>)>,
}

#[derive(Clone, Copy, Debug)]
struct Coded {
    class: usize,
    is_first: bool,
    symbol: u8,
    extra: u32,
    length: u32,
}

impl Head {
    fn read(body: &[u8], is_progressive: bool) -> Option<Self> {
        let [8, a, b, c, d, count, ref parts @ ..] = *body else {
            return None;
        };

        let (height, width) = (u16::from_be_bytes([a, b]), u16::from_be_bytes([c, d]));

        (width > 0 && height > 0).then_some(())?;

        let size = sized(usize::from(width), usize::from(height)).ok()?;
        let count = usize::from(count);
        let (parts, rest) = parts.as_chunks::<3>();

        (matches!(count, 1 | 3 | 4) && parts.len() == count && rest.is_empty()).then_some(())?;

        let mut components = Vec::new();

        for &[id, sampling, table] in parts {
            let (wide, tall) = (usize::from(sampling >> 4), usize::from(sampling & 15));

            let is_sound = (1..=MOST_SAMPLING).contains(&wide)
                && (1..=MOST_SAMPLING).contains(&tall)
                && usize::from(table) < TABLES
                && components.iter().all(|before: &Component| before.id != id);

            is_sound.then_some(())?;
            components.push(Component {
                id,
                sampling: if count == 1 { (1, 1) } else { (wide, tall) },
                table: usize::from(table),
            });
        }

        let in_a_unit: usize = components
            .iter()
            .map(|component| component.sampling.0 * component.sampling.1)
            .sum();

        (in_a_unit <= MOST_BLOCKS_IN_A_UNIT).then_some(Self {
            size,
            components,
            is_progressive,
        })
    }

    fn most_sampled(&self) -> (usize, usize) {
        self.components
            .iter()
            .fold((1, 1), |(wide, tall), component| {
                (
                    wide.max(component.sampling.0),
                    tall.max(component.sampling.1),
                )
            })
    }

    fn unit(&self) -> Size {
        let (wide, tall) = self.most_sampled();

        Size {
            width: (wide * SIDE_OF_A_BLOCK) as i32,
            height: (tall * SIDE_OF_A_BLOCK) as i32,
        }
    }

    fn units(&self, size: Size) -> (usize, usize) {
        let unit = self.unit();

        (
            size.width
                .cast_unsigned()
                .div_ceil(unit.width.cast_unsigned()) as usize,
            size.height
                .cast_unsigned()
                .div_ceil(unit.height.cast_unsigned()) as usize,
        )
    }

    fn blocks_seen(&self, component: &Component, size: Size) -> (usize, usize) {
        let (most_wide, most_tall) = self.most_sampled();
        let blocks = |length: i32, sampled: usize, most: usize| {
            (length.cast_unsigned() as usize * sampled)
                .div_ceil(most)
                .div_ceil(SIDE_OF_A_BLOCK)
        };

        (
            blocks(size.width, component.sampling.0, most_wide),
            blocks(size.height, component.sampling.1, most_tall),
        )
    }
}

impl Decoding {
    fn begin_the_frame(&mut self, head: Head, most_blocks: usize) -> Option<()> {
        const MOST_BLOCKS: usize = 1 << 22;

        self.head.is_none().then_some(())?;

        let (across, down) = head.units(head.size);

        let blocks: usize = head
            .components
            .iter()
            .map(|component| across * component.sampling.0 * down * component.sampling.1)
            .sum();

        (blocks <= most_blocks.min(MOST_BLOCKS)).then_some(())?;

        self.planes = head
            .components
            .iter()
            .map(|component| {
                let (wide, tall) = component.sampling;

                Plane {
                    across: across * wide,
                    seen: head.blocks_seen(component, head.size),
                    sampling: component.sampling,
                    blocks: vec![[0; 64]; across * wide * down * tall],
                }
            })
            .collect();
        self.quants_of_the_planes = vec![None; head.components.len()];
        self.head = Some(head);
        Some(())
    }

    fn take_huffman_tables(&mut self, mut body: &[u8]) -> Option<()> {
        while let [told, rest @ ..] = body {
            let (counts, rest) = rest.split_first_chunk::<16>()?;
            let length = counts.iter().map(|count| usize::from(*count)).sum();

            let (symbols, rest) = rest.split_at_checked(length)?;
            let tables = match told >> 4 {
                0 => &mut self.first_tables,
                1 => &mut self.other_tables,
                _ => return None,
            };

            *tables.get_mut(usize::from(told & 15))? = Some(Reading::of(counts, symbols)?);
            body = rest;
        }

        Some(())
    }

    fn take_quant_tables(&mut self, bytes: &[u8], body: Range<usize>) -> Option<()> {
        let mut at = body.start;

        while at < body.end {
            let told = bytes[at];
            let length = match told >> 4 {
                0 => 1 + 64,
                1 => 1 + 128,
                _ => return None,
            };
            let table = at..at + length;

            (table.end <= body.end).then_some(())?;
            *self.quants.get_mut(usize::from(told & 15))? = Some(table);
            at += length;
        }

        Some(())
    }

    fn take_a_scan(&mut self, bytes: &[u8], segment: &Segment) -> Option<usize> {
        const MOST_SCANS: usize = 64;
        const MOST_SHIFT: u8 = 13;

        let head = self.head.as_ref()?;
        let [count, ref told @ ..] = bytes[segment.body.clone()] else {
            return None;
        };
        let count = usize::from(count);
        let (parts, [first, last, shifts]) = told.split_last_chunk::<3>()?;
        let (parts, rest) = parts.as_chunks::<2>();

        let (first, last) = (usize::from(*first), usize::from(*last));
        let (high, low) = (shifts >> 4, shifts & 15);

        self.scans += 1;

        let is_sound = if head.is_progressive {
            first <= last
                && last < 64
                && (first == 0) == (last == 0)
                && (first == 0 || count == 1)
                && high <= MOST_SHIFT
                && low <= MOST_SHIFT
                && (high == 0 || high == low + 1)
        } else {
            (first, last, *shifts) == (0, 63, 0)
        };

        (is_sound
            && self.scans <= MOST_SCANS
            && (1..=head.components.len()).contains(&count)
            && parts.len() == count
            && rest.is_empty())
        .then_some(())?;

        let is_refining = high > 0;
        let mut scanned = Vec::new();

        for &[id, tables] in parts {
            let plane = head
                .components
                .iter()
                .position(|component| component.id == id)?;
            let quant = self.quants[head.components[plane].table].clone()?;

            scanned
                .iter()
                .all(|part: &Part<'_>| part.plane != plane)
                .then_some(())?;
            self.quants_of_the_planes[plane].get_or_insert(quant);

            let first_values = self.first_tables.get(usize::from(tables >> 4))?.as_ref();
            let other_values = self.other_tables.get(usize::from(tables & 15))?.as_ref();

            scanned.push(Part {
                plane,
                first_values,
                other_values,
            });
        }

        let scan = Scan {
            parts: scanned,
            first,
            last,
            is_refining,
            shift: u32::from(low),
            is_progressive: head.is_progressive,
        };

        decoded(
            &scan,
            &mut self.planes,
            head.units(head.size),
            self.interval,
            bytes,
            segment.end,
        )
    }

    fn finished(self, bytes: &[u8]) -> Option<Coefficients> {
        let head = self.head?;
        let quants = self
            .quants_of_the_planes
            .into_iter()
            .map(|quant| Some(bytes[quant?].to_vec()))
            .collect::<Option<Vec<_>>>()?;

        Some(Coefficients {
            head,
            planes: self.planes,
            quants,
            kept: self.kept,
        })
    }
}

impl Coefficients {
    fn read(bytes: &[u8]) -> Option<Self> {
        bytes.starts_with(&PICTURE_BEGINS).then_some(())?;

        let most_blocks = bytes.len().saturating_mul(8);
        let mut decoding = Decoding::default();
        let mut at = PICTURE_BEGINS.len();

        loop {
            let segment = segment_at(bytes, at)?;
            let body = &bytes[segment.body.clone()];

            at = segment.end;

            match segment.marker {
                PICTURE_ENDS => return decoding.finished(bytes),

                BASELINE | EXTENDED | PROGRESSIVE => {
                    let head = Head::read(body, segment.marker == PROGRESSIVE)?;

                    decoding.begin_the_frame(head, most_blocks)?;
                }

                HUFFMAN_TABLES => decoding.take_huffman_tables(body)?,
                QUANT_TABLES => decoding.take_quant_tables(bytes, segment.body)?,

                RESTARTS => {
                    let [high, low] = *body.first_chunk()?;

                    decoding.interval = usize::from(u16::from_be_bytes([high, low]));
                }

                SCAN => at = decoding.take_a_scan(bytes, &segment)?,

                JFIF_HOLDER..=0xef | COMMENT => {
                    decoding.kept.push((segment.marker, segment.body));
                }

                _ => return None,
            }
        }
    }

    fn cut(&self, part: Rect) -> Option<Vec<Plane>> {
        let head = &self.head;
        let unit = head.unit();
        let (across, down) = head.units(part.size);
        let (left, top) = (
            (part.origin.x / unit.width) as usize,
            (part.origin.y / unit.height) as usize,
        );
        let (most_wide, most_tall) = head.most_sampled();
        let is_cut_at_the_right = part.right() < head.size.width;
        let is_cut_below = part.bottom() < head.size.height;

        head.components
            .iter()
            .zip(&self.planes)
            .zip(&self.quants)
            .map(|((component, plane), quant)| {
                let (wide, tall) = component.sampling;
                let seen = head.blocks_seen(component, part.size);
                let remaking = Remaking::with(quant)?;

                let in_the_last = |length: i32, sampled: usize, most: usize, is_cut: bool| {
                    let samples = (length.cast_unsigned() as usize * sampled).div_ceil(most);
                    let left_over = samples % SIDE_OF_A_BLOCK;

                    (is_cut && left_over > 0).then_some(left_over)
                };
                let at_the_right =
                    in_the_last(part.size.width, wide, most_wide, is_cut_at_the_right);
                let below = in_the_last(part.size.height, tall, most_tall, is_cut_below);

                let kept = |column: usize, row: usize| {
                    let block =
                        plane.blocks[(top * tall + row) * plane.across + left * wide + column];
                    let at_the_right = at_the_right.filter(|_| column + 1 == seen.0);
                    let below = below.filter(|_| row + 1 == seen.1);

                    if at_the_right.is_none() && below.is_none() {
                        block
                    } else {
                        remaking.filled_from_what_stays(
                            &block,
                            (
                                at_the_right.unwrap_or(SIDE_OF_A_BLOCK),
                                below.unwrap_or(SIDE_OF_A_BLOCK),
                            ),
                        )
                    }
                };

                let blocks = (0..down * tall)
                    .flat_map(|row| (0..across * wide).map(move |column| (column, row)))
                    .map(|(column, row)| {
                        if column < seen.0 && row < seen.1 {
                            kept(column, row)
                        } else {
                            let mut flat = [0; 64];

                            flat[0] = kept(column.min(seen.0 - 1), row.min(seen.1 - 1))[0];
                            flat
                        }
                    })
                    .collect();

                Some(Plane {
                    across: across * wide,
                    seen,
                    sampling: component.sampling,
                    blocks,
                })
            })
            .collect()
    }

    fn written(
        &self,
        planes: &[Plane],
        size: Size,
        bytes: &[u8],
        exif: Option<&[u8]>,
    ) -> Option<Vec<u8>> {
        const LAST_VALUE: u8 = 63;

        let count = planes.len();
        let classes = count.min(2);
        let units = self.head.units(size);
        let mut seen = [[[0_u32; 256]; 2]; 2];

        coded(planes, units, |coded| {
            seen[usize::from(!coded.is_first)][coded.class][usize::from(coded.symbol)] += 1;
        })?;

        let tables = seen.map(|of_a_kind| of_a_kind.map(|seen| Writing::fitted(&seen)));
        let mut into = PICTURE_BEGINS.to_vec();

        self.write_what_is_kept(&mut into, bytes, exif)?;

        let mut written_quants: Vec<&[u8]> = Vec::new();
        let mut is_extended = false;

        for quant in &self.quants {
            let number = quant[0] & 15;

            match written_quants
                .iter()
                .find(|before| before[0] & 15 == number)
            {
                Some(before) => (*before == quant.as_slice()).then_some(())?,

                None => {
                    is_extended |= quant[0] >> 4 == 1;
                    append_to_a_jpeg(&mut into, QUANT_TABLES, quant)?;
                    written_quants.push(quant);
                }
            }
        }

        let mut frame = vec![8];

        frame.extend(u16::try_from(size.height).ok()?.to_be_bytes());
        frame.extend(u16::try_from(size.width).ok()?.to_be_bytes());
        frame.push(count as u8);

        for (component, quant) in self.head.components.iter().zip(&self.quants) {
            let (wide, tall) = component.sampling;

            frame.extend([component.id, (wide << 4 | tall) as u8, quant[0] & 15]);
        }

        let kind = if is_extended { EXTENDED } else { BASELINE };

        append_to_a_jpeg(&mut into, kind, &frame)?;

        for (kind, of_a_kind) in tables.iter().enumerate() {
            for (class, table) in of_a_kind.iter().take(classes).enumerate() {
                let told = [&[(kind << 4 | class) as u8][..], &table.table].concat();

                append_to_a_jpeg(&mut into, HUFFMAN_TABLES, &told)?;
            }
        }

        let mut scan = vec![count as u8];

        for (number, component) in self.head.components.iter().enumerate() {
            let class = u8::from(number > 0);

            scan.extend([component.id, class << 4 | class]);
        }

        scan.extend([0, LAST_VALUE, 0]);
        append_to_a_jpeg(&mut into, SCAN, &scan)?;

        let mut bits = BitWriter::after(into);

        coded(planes, units, |coded| {
            let table = &tables[usize::from(!coded.is_first)][coded.class];

            bits.symbol(table, coded.symbol);
            bits.put(coded.extra, coded.length);
        })?;
        bits.finish();

        let mut into = bits.bytes;

        into.extend([0xff, PICTURE_ENDS]);
        Some(into)
    }

    fn write_what_is_kept(
        &self,
        into: &mut Vec<u8>,
        bytes: &[u8],
        exif: Option<&[u8]>,
    ) -> Option<()> {
        const JFIF: &[u8] = b"JFIF\0";
        const PROFILE: &[u8] = b"ICC_PROFILE\0";
        const ADOBE: &[u8] = b"Adobe";
        const BEFORE_THE_SMALL_PICTURE: usize = 12;

        let kept = self
            .kept
            .iter()
            .map(|(marker, body)| (*marker, &bytes[body.clone()]));

        for (marker, body) in kept.clone() {
            if marker == JFIF_HOLDER
                && body.starts_with(JFIF)
                && let Some(facts) = body.get(..BEFORE_THE_SMALL_PICTURE)
            {
                append_to_a_jpeg(into, marker, &[facts, &[0, 0]].concat())?;
                break;
            }
        }

        if let Some(exif) = exif {
            append_to_a_jpeg(into, EXIF_HOLDER, &[EXIF, exif].concat())?;
        }

        for (marker, body) in kept {
            let is_wanted = (marker == PROFILE_HOLDER && body.starts_with(PROFILE))
                || (marker == ADOBE_HOLDER && body.starts_with(ADOBE));

            if is_wanted {
                append_to_a_jpeg(into, marker, body)?;
            }
        }

        Some(())
    }
}

pub(super) fn cut(bytes: &[u8], part: Rect) -> Option<Vec<u8>> {
    let turn = shot_in(&mut Cursor::new(bytes)).turn;
    let coefficients = Coefficients::read(bytes)?;
    let stored = coefficients.head.size;

    let whole = turn.size_of(stored);
    let grid = Grid::new(coefficients.head.unit(), turn);
    let part = part.shared_with(&Rect {
        size: whole,
        ..Rect::default()
    })?;

    grid.takes(part, whole).then_some(())?;

    let part = turn.stored(part, stored);
    let planes = coefficients.cut(part)?;

    coefficients.written(&planes, part.size, bytes, kept_exif(bytes, turn).as_deref())
}

pub(crate) fn cut_bare(bytes: &[u8], part: Rect) -> Option<Vec<u8>> {
    let coefficients = Coefficients::read(bytes)?;
    let head = &coefficients.head;

    let all = Rect {
        size: head.size,
        ..Rect::default()
    };

    let is_inside = part.shared_with(&all) == Some(part);

    (is_inside && Grid::new(head.unit(), Turn::default()).takes(part, head.size)).then_some(())?;
    coefficients.written(&coefficients.cut(part)?, part.size, bytes, None)
}

pub(crate) fn grid_of(bytes: &[u8]) -> Option<Grid> {
    bytes.starts_with(&PICTURE_BEGINS).then_some(())?;

    let mut at = PICTURE_BEGINS.len();

    loop {
        let segment = segment_at(bytes, at)?;

        match segment.marker {
            BASELINE | EXTENDED | PROGRESSIVE => {
                let head = Head::read(&bytes[segment.body], segment.marker == PROGRESSIVE)?;
                let turn = shot_in(&mut Cursor::new(bytes)).turn;

                return Some(Grid::new(head.unit(), turn));
            }

            SCAN | PICTURE_ENDS => return None,
            _ => at = segment.end,
        }
    }
}

fn segment_at(bytes: &[u8], mut at: usize) -> Option<Segment> {
    const RESTART_MARKS: std::ops::RangeInclusive<u8> = 0xd0..=0xd7;

    loop {
        let [0xff, marker] = *bytes.get(at..)?.first_chunk()? else {
            return None;
        };

        if marker == 0xff {
            at += 1;
        } else if RESTART_MARKS.contains(&marker) {
            at += 2;
        } else if marker == PICTURE_ENDS {
            return Some(Segment {
                marker,
                body: at..at,
                end: at + 2,
            });
        } else {
            let [high, low] = *bytes.get(at + 2..)?.first_chunk()?;

            let end = at + 2 + usize::from(u16::from_be_bytes([high, low]));

            return (at + 4 <= end && end <= bytes.len()).then_some(Segment {
                marker,
                body: at + 4..end,
                end,
            });
        }
    }
}

fn kept_exif(bytes: &[u8], turn: Turn) -> Option<Vec<u8>> {
    let facts =
        exif_in_a_jpeg(bytes).and_then(|held| facts::kept(held.strip_prefix(EXIF)?, Samples::Kept));

    if turn == Turn::default() {
        facts
    } else {
        facts
            .and_then(|facts| exif::set_to(&facts, turn))
            .or_else(|| Some(exif::minimal(turn)))
    }
}

fn coded(
    planes: &[Plane],
    (across, down): (usize, usize),
    mut met: impl FnMut(Coded),
) -> Option<()> {
    const MOST_FOR_A_FIRST: u32 = 11;
    const MOST_FOR_ANOTHER: u32 = 10;
    const SIXTEEN_ZEROS: u8 = 0xf0;
    const NOTHING_MORE: u8 = 0;

    let mut predicted = [0_i32; 4];

    for unit in 0..across * down {
        let (column, row) = (unit % across, unit / across);

        for (number, plane) in planes.iter().enumerate() {
            let (wide, tall) = plane.sampling;
            let class = number.min(1);

            for (beside, below) in (0..tall).flat_map(|below| (0..wide).map(move |at| (at, below)))
            {
                let place = (row * tall + below) * plane.across + column * wide + beside;
                let block = plane.blocks.get(place)?;
                let value = i32::from(block[0]);
                let (length, extra) = measured(value - predicted[number]);
                let mut zeros = 0;

                predicted[number] = value;
                (length <= MOST_FOR_A_FIRST).then_some(())?;
                met(Coded {
                    class,
                    is_first: true,
                    symbol: length as u8,
                    extra,
                    length,
                });

                let other = |symbol, extra, length| Coded {
                    class,
                    is_first: false,
                    symbol,
                    extra,
                    length,
                };

                for value in &block[1..] {
                    if *value == 0 {
                        zeros += 1;
                        continue;
                    }

                    let (length, extra) = measured(i32::from(*value));

                    (length <= MOST_FOR_ANOTHER).then_some(())?;

                    while zeros > 15 {
                        met(other(SIXTEEN_ZEROS, 0, 0));
                        zeros -= 16;
                    }

                    met(other(zeros << 4 | length as u8, extra, length));
                    zeros = 0;
                }

                if zeros > 0 {
                    met(other(NOTHING_MORE, 0, 0));
                }
            }
        }
    }

    Some(())
}

fn measured(value: i32) -> (u32, u32) {
    let length = u32::BITS - value.unsigned_abs().leading_zeros();
    let extra = if value < 0 { value - 1 } else { value };

    (length, extra.cast_unsigned())
}

#[cfg(test)]
mod tests {
    use jpeg_encoder::{ColorType, Encoder, SamplingFactor};
    use vde_core::{Rect, Size};
    use zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions};
    use zune_jpeg::JpegDecoder;

    use super::{Coefficients, cut, grid_of, segment_at};
    use crate::{made::segment, shot::shot_in};

    const REFINED: &[u8] = include_bytes!("jpegs/refined.jpg");
    const SCAN_BY_SCAN: &[u8] = include_bytes!("jpegs/scan-by-scan.jpg");

    #[derive(Clone, Copy, Debug)]
    struct Written {
        size: (u16, u16),
        colours: ColorType,
        sampling: SamplingFactor,
        is_progressive: bool,
        restarts_every: u16,
    }

    impl Written {
        const fn usual(sampling: SamplingFactor) -> Self {
            Self {
                size: (77, 59),
                colours: ColorType::Rgb,
                sampling,
                is_progressive: false,
                restarts_every: 0,
            }
        }

        fn bytes(self) -> Vec<u8> {
            let (width, height) = self.size;
            let channels = match self.colours {
                ColorType::Luma => 1,
                ColorType::Cmyk => 4,
                _ => 3,
            };

            let data: Vec<u8> = (0..u32::from(width) * u32::from(height) * channels as u32)
                .map(|at| {
                    let noise = at.wrapping_mul(2_654_435_761) >> 27;

                    (at / 7 + noise * 3) as u8
                })
                .collect();
            let mut bytes = Vec::new();

            let mut encoder = Encoder::new(&mut bytes, 90);

            encoder.set_sampling_factor(self.sampling);
            encoder.set_progressive(self.is_progressive);
            encoder.set_restart_interval(self.restarts_every);
            encoder.encode(&data, width, height, self.colours).unwrap();
            bytes
        }
    }

    fn samples(jpeg: &[u8]) -> (Size, usize, Vec<u8>) {
        let mut decoder = JpegDecoder::new(ZCursor::new(jpeg));

        decoder.decode_headers().unwrap();

        let (colours, channels) = match decoder.input_colorspace() {
            Some(ColorSpace::Luma) => (ColorSpace::Luma, 1),
            _ => (ColorSpace::YCbCr, 3),
        };

        decoder.set_options(DecoderOptions::default().jpeg_set_out_colorspace(colours));

        let samples = decoder.decode().unwrap();
        let (width, height) = decoder.dimensions().unwrap();

        (
            Size {
                width: width as i32,
                height: height as i32,
            },
            channels,
            samples,
        )
    }

    fn assert_the_same_samples(original: &[u8], part: Rect, told: &str) {
        let cut = cut(original, part).unwrap_or_else(|| panic!("not cut: {told}"));
        let unit = Coefficients::read(original).unwrap().head.unit();
        let (whole, channels, before) = samples(original);
        let (size, _, after) = samples(&cut);

        assert_eq!(size, part.size, "{told}");

        for y in 0..size.height {
            for x in 0..size.width {
                let at = |wide: i32, x: i32, y: i32| (y * wide + x) as usize * channels;
                let was = at(whole.width, x + part.origin.x, y + part.origin.y);
                let is = at(size.width, x, y);
                let is_inside = (unit.width == 8 || (2..size.width - 4).contains(&x))
                    && (unit.height == 8 || (2..size.height - 4).contains(&y));
                let compared = if is_inside { channels } else { 1 };
                let is_made_anew = |at: i32, length: i32, unit: i32, end: i32, whole: i32| {
                    end < whole && length % 8 != 0 && at + 2 >= length - length % unit
                };
                let may_differ =
                    if is_made_anew(x, size.width, unit.width, part.right(), whole.width)
                        || is_made_anew(y, size.height, unit.height, part.bottom(), whole.height)
                    {
                        24
                    } else {
                        0
                    };

                for (after, before) in after[is..is + compared]
                    .iter()
                    .zip(&before[was..was + compared])
                {
                    assert!(
                        after.abs_diff(*before) <= may_differ,
                        "{told} at {x} {y}: {after} {before}"
                    );
                }
            }
        }
    }

    fn parts_on_the_blocks(original: &[u8]) -> Vec<Rect> {
        let head = Coefficients::read(original).unwrap().head;
        let Size { width, height } = head.unit();
        let whole = head.size;

        vec![
            Rect::new(0, 0, whole.width, whole.height),
            Rect::new(width, height, 33, 27),
            Rect::new(width * 2, 0, whole.width - width * 2, 1),
            Rect::new(0, height, 1, whole.height - height),
            Rect::new(width, height, width, height),
        ]
    }

    #[test]
    fn a_jpeg_cut_on_its_blocks_keeps_the_very_same_samples() {
        let samplings = [
            SamplingFactor::R_4_4_4,
            SamplingFactor::R_4_2_2,
            SamplingFactor::R_4_2_0,
            SamplingFactor::R_4_4_0,
            SamplingFactor::R_4_1_1,
        ];
        let usual = samplings.map(Written::usual);
        let other = [
            Written {
                is_progressive: true,
                ..Written::usual(SamplingFactor::R_4_2_0)
            },
            Written {
                restarts_every: 3,
                ..Written::usual(SamplingFactor::R_4_2_2)
            },
            Written {
                restarts_every: 2,
                is_progressive: true,
                ..Written::usual(SamplingFactor::R_4_4_4)
            },
            Written {
                colours: ColorType::Luma,
                ..Written::usual(SamplingFactor::R_4_4_4)
            },
            Written {
                colours: ColorType::Luma,
                is_progressive: true,
                restarts_every: 5,
                ..Written::usual(SamplingFactor::R_4_2_0)
            },
        ];

        let made = usual
            .into_iter()
            .chain(other)
            .map(|written| (written.bytes(), format!("{written:?}")));
        let fixtures = [
            (REFINED.to_vec(), "refined".to_owned()),
            (SCAN_BY_SCAN.to_vec(), "scan by scan".to_owned()),
        ];

        for (original, told) in made.chain(fixtures) {
            for part in parts_on_the_blocks(&original) {
                assert_the_same_samples(&original, part, &format!("{told} {part:?}"));
            }
        }
    }

    fn shown_whole_to_the_edge_of_its_blocks(jpeg: &[u8], (width, height): (u16, u16)) -> Vec<u8> {
        let frame_at = jpeg
            .windows(2)
            .position(|mark| mark == [0xff, 0xc0])
            .unwrap();
        let mut revealed = jpeg.to_vec();

        revealed[frame_at + 5..frame_at + 7].copy_from_slice(&height.to_be_bytes());
        revealed[frame_at + 7..frame_at + 9].copy_from_slice(&width.to_be_bytes());
        revealed
    }

    #[test]
    fn nothing_of_what_was_cut_away_lies_past_the_edge() {
        const STAYS: u8 = 128;

        for sampling in [SamplingFactor::R_4_4_4, SamplingFactor::R_4_2_0] {
            let (width, height) = (48_u16, 48_u16);

            let data: Vec<u8> = (0..height)
                .flat_map(|y| (0..width).map(move |x| (x, y)))
                .flat_map(|(x, y)| {
                    if x < 20 && y < 21 {
                        [STAYS; 3]
                    } else if (x + y) % 2 == 0 {
                        [255, 0, 0]
                    } else {
                        [0, 0, 255]
                    }
                })
                .collect();
            let mut original = Vec::new();

            let mut encoder = Encoder::new(&mut original, 100);

            encoder.set_sampling_factor(sampling);
            encoder
                .encode(&data, width, height, ColorType::Rgb)
                .unwrap();

            let cut = cut(&original, Rect::new(0, 0, 20, 21)).unwrap();
            let unit = Coefficients::read(&cut).unwrap().head.unit();
            let whole = (
                20_u16.next_multiple_of(unit.width as u16),
                21_u16.next_multiple_of(unit.height as u16),
            );

            let revealed = shown_whole_to_the_edge_of_its_blocks(&cut, whole);
            let (size, channels, samples) = samples(&revealed);

            assert_eq!(
                (size.width, size.height),
                (i32::from(whole.0), i32::from(whole.1))
            );

            for y in 0..size.height as usize {
                for x in 0..size.width as usize {
                    let is_next_to_the_last_kept_colour =
                        sampling == SamplingFactor::R_4_2_0 && (x == 19 || x == 20 || y >= 20);
                    let luma = samples[(y * size.width as usize + x) * channels];

                    assert!(
                        luma.abs_diff(STAYS) <= 4 || is_next_to_the_last_kept_colour,
                        "{sampling:?} at {x} {y}: {luma}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_jpeg_of_four_inks_keeps_its_coefficients() {
        let original = Written {
            colours: ColorType::Cmyk,
            ..Written::usual(SamplingFactor::R_4_4_4)
        }
        .bytes();

        let cut = cut(&original, Rect::new(16, 8, 40, 30)).unwrap();
        let (before, after) = (
            Coefficients::read(&original).unwrap(),
            Coefficients::read(&cut).unwrap(),
        );

        assert_eq!(after.head.components.len(), 4);
        assert_eq!(after.quants, before.quants);

        for (was, is) in before.planes.iter().zip(&after.planes) {
            for (column, row) in (0..3).flat_map(|row| (0..5).map(move |column| (column, row))) {
                assert_eq!(
                    is.blocks[row * is.across + column],
                    was.blocks[(row + 1) * was.across + column + 2]
                );
            }
        }
    }

    #[test]
    fn what_lies_off_the_blocks_or_is_of_another_making_is_left_to_be_encoded_anew() {
        let original = Written::usual(SamplingFactor::R_4_2_0).bytes();
        let part = Rect::new(16, 16, 32, 32);

        assert!(cut(&original, part).is_some());

        for off in [Rect::new(8, 16, 32, 32), Rect::new(16, 9, 32, 32)] {
            assert!(cut(&original, off).is_none());
        }

        assert!(cut(&original, Rect::new(160, 0, 16, 16)).is_none());

        let frame_at = original
            .windows(2)
            .position(|mark| mark == [0xff, 0xc0])
            .unwrap();

        for (place, value) in [(1, 0xc9), (1, 0xc3), (4, 12)] {
            let mut other = original.clone();

            other[frame_at + place] = value;

            assert!(cut(&other, part).is_none(), "{place} {value}");
        }

        assert!(grid_of(b"\xff\xd8 no picture").is_none());
    }

    #[test]
    fn a_broken_or_cut_off_jpeg_is_never_cut_as_if_it_were_whole() {
        let part = Rect::new(16, 16, 20, 20);

        for original in [REFINED, SCAN_BY_SCAN] {
            for length in 0..original.len() - 1 {
                assert!(cut(&original[..length], part).is_none(), "{length}");

                let _ = grid_of(&original[..length]);
            }

            for at in (2..original.len()).step_by(3) {
                for flipped in [0x01, 0x10, 0xff] {
                    let mut broken = original.to_vec();

                    broken[at] ^= flipped;

                    let _ = cut(&broken, part);
                    let _ = grid_of(&broken);
                }
            }
        }
    }

    #[test]
    fn a_small_file_that_claims_a_large_picture_is_given_no_room_for_it() {
        let mut claims = Written::usual(SamplingFactor::R_4_4_4).bytes();

        let frame_at = claims
            .windows(2)
            .position(|mark| mark == [0xff, 0xc0])
            .unwrap();

        claims[frame_at + 5..frame_at + 9].copy_from_slice(&[0x20, 0, 0x20, 0]);

        assert!(Coefficients::read(&claims).is_none());
    }

    #[test]
    fn colours_and_facts_are_kept_and_what_could_show_the_whole_picture_is_not() {
        const JFIF_WITH_A_SMALL_PICTURE: &[u8] = b"JFIF\0\x01\x02\x01\0\x48\0\x48\x01\x01abc";

        let plain = Written::usual(SamplingFactor::R_4_4_4).bytes();
        let after_the_first = segment_at(&plain, 2).unwrap().end;
        let added = [
            segment(0xe0, b"JFXX\0\x13small picture"),
            segment(0xe1, b"http://ns.adobe.com/xap/1.0/\0<thumbnail/>"),
            segment(0xe2, b"ICC_PROFILE\0\x01\x01the profile"),
            segment(0xe2, b"MPF\0more pictures"),
            segment(0xed, b"Photoshop 3.0\0preview"),
            segment(0xfe, b"a comment"),
        ]
        .concat();

        let original = [
            &plain[..2],
            &segment(0xe0, JFIF_WITH_A_SMALL_PICTURE),
            &added,
            &plain[after_the_first..],
            b"a second picture",
        ]
        .concat();

        let cut = cut(&original, Rect::new(8, 8, 16, 16)).unwrap();
        let holds = |words: &[u8]| cut.windows(words.len()).any(|part| part == words);

        assert!(holds(b"ICC_PROFILE\0\x01\x01the profile"));
        assert!(holds(b"JFIF\0\x01\x02\x01\0\x48\0\x48\0\0\xff"));

        for gone in [
            b"small picture".as_slice(),
            b"<thumbnail/>",
            b"more pictures",
            b"preview",
            b"a comment",
            b"a second picture",
        ] {
            assert!(!holds(gone), "{}", String::from_utf8_lossy(gone));
        }

        assert!(cut.ends_with(&[0xff, 0xd9]));
        assert_eq!(
            shot_in(&mut std::io::Cursor::new(&cut)).size,
            Some((16, 16))
        );
    }
}
