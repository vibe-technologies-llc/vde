use crate::{
    bits::Bits,
    moving::{Around, Neighbour, Vector},
    planes::{Canvas, HALF, MACROBLOCK, Nv12, block_at, difference, put_block},
    predicting::moved_colour,
    residual::{Context, write_block},
    tables::{BLOCKS_IN_ORDER, PATTERN_OF_INTER},
    transform::{Block, Quantiser, in_scan_order, restores_the_picture, transforms},
};

const MOST_BITS: usize = 3200;
const DOWN: u8 = 0;
const ACROSS: u8 = 1;
const MEAN: u8 = 2;

type Luma = [[u8; MACROBLOCK]; MACROBLOCK];
type Colour = [[u8; HALF]; HALF];

mod alone;
mod search;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Want {
    Nothing,
    Changed,
    Sharper,
}

#[derive(Clone, Copy, Debug)]
pub struct Shared<'a> {
    pub wide: usize,
    pub now: Nv12<'a>,
    pub before: Nv12<'a>,
    pub shown: &'a Canvas,
    pub quality: &'a [u8],
    pub motion: &'a [Vector],
    pub wanted: &'a [Want],
    pub shifts: &'a [Vector],
    pub quantiser: u8,
    pub is_key: bool,
}

#[derive(Debug)]
pub struct Band<'a> {
    pub first: usize,
    pub y: &'a mut [u8],
    pub u: &'a mut [u8],
    pub v: &'a mut [u8],
    pub quality: &'a mut [u8],
    pub motion: &'a mut [Vector],
}

#[derive(Clone, Copy, Debug)]
pub struct Told {
    luma: [u8; 16],
    colour: [[u8; 4]; 2],
    modes: [u8; 16],
    motion: Option<Vector>,
}

#[derive(Debug, Default)]
pub struct Writing {
    pub bits: Bits,
    pub told: Vec<Told>,
    pub unit: Vec<u8>,
}

#[derive(Clone, Copy)]
struct Source {
    y: Luma,
    u: Colour,
    v: Colour,
}

#[derive(Clone, Copy)]
struct Levels {
    luma: [Block; 16],
    luma_means: Block,
    means: [[i32; 4]; 2],
    colour: [[Block; 4]; 2],
}

pub struct Macroblocks<'w, 'b, 's> {
    shared: Shared<'s>,
    band: &'w mut Band<'b>,
    writing: &'w mut Writing,
    skipped: u32,
    running: u8,
    column: usize,
    row: usize,
}

impl Default for Told {
    fn default() -> Self {
        Self {
            luma: [0; 16],
            colour: [[0; 4]; 2],
            modes: [MEAN; 16],
            motion: None,
        }
    }
}

impl Levels {
    const fn nothing() -> Self {
        Self {
            luma: [[0; 16]; 16],
            luma_means: [0; 16],
            means: [[0; 4]; 2],
            colour: [[[0; 16]; 4]; 2],
        }
    }

    fn luma_pattern(&self) -> u8 {
        (0..4)
            .filter(|quarter| {
                BLOCKS_IN_ORDER[quarter * 4..][..4]
                    .iter()
                    .any(|block| self.luma[*block].iter().any(|level| *level != 0))
            })
            .fold(0, |pattern, quarter| pattern | 1 << quarter)
    }

    fn colour_pattern(&self) -> u8 {
        if self
            .colour
            .as_flattened()
            .iter()
            .any(|block| block.iter().any(|level| *level != 0))
        {
            2
        } else {
            u8::from(self.means.as_flattened().iter().any(|level| *level != 0))
        }
    }
}

impl<'w, 'b, 's> Macroblocks<'w, 'b, 's> {
    pub fn new(shared: Shared<'s>, band: &'w mut Band<'b>, writing: &'w mut Writing) -> Self {
        let rows = band.quality.len() / shared.wide;

        writing.told.clear();
        writing.told.resize(rows * shared.wide, Told::default());

        Self {
            running: shared.quantiser,
            shared,
            band,
            writing,
            skipped: 0,
            column: 0,
            row: 0,
        }
    }

    pub fn codes_all(mut self) {
        let rows = self.band.quality.len() / self.shared.wide;

        for row in 0..rows {
            for column in 0..self.shared.wide {
                (self.row, self.column) = (row, column);
                self.codes();
            }
        }

        if self.skipped > 0 {
            self.writing.bits.unsigned(self.skipped);
        }
    }

    fn codes(&mut self) {
        let at = self.row * self.shared.wide + self.column;
        let in_picture = at + self.band.first * self.shared.wide;

        if self.shared.is_key {
            let source = self.source();

            self.codes_alone(&source, self.quantiser_for(&source.y));
            return;
        }

        match self.shared.wanted[in_picture] {
            Want::Nothing => self.stays(),

            Want::Sharper => {
                let source = self.source();

                self.codes_moved(&source, Vector::STILL, self.quantiser_for(&source.y));
            }

            Want::Changed => self.codes_changed(),
        }
    }

    fn at_in_picture(&self) -> usize {
        (self.band.first + self.row) * self.shared.wide + self.column
    }

    fn corner(&self) -> [usize; 2] {
        [
            self.column * MACROBLOCK,
            (self.band.first + self.row) * MACROBLOCK,
        ]
    }

    fn width(&self) -> usize {
        self.shared.wide * MACROBLOCK
    }

    fn source(&self) -> Source {
        let [x, y] = self.corner();
        let width = self.width();

        let mut source = Source {
            y: block_at(self.shared.now.luma, width, x, y),
            u: [[0; HALF]; HALF],
            v: [[0; HALF]; HALF],
        };

        for (row, (u, v)) in source.u.iter_mut().zip(&mut source.v).enumerate() {
            let pairs = &self.shared.now.chroma[(y / 2 + row) * width + x..][..MACROBLOCK];

            for ((u, v), pair) in u.iter_mut().zip(v).zip(pairs.as_chunks::<2>().0) {
                [*u, *v] = *pair;
            }
        }

        source
    }

    fn quantiser_for(&self, luma: &Luma) -> u8 {
        const SHARPER: u8 = 2;
        const COARSER: u8 = 2;
        const EVEN: u8 = 1;
        const STEEP: u8 = 48;
        const EDGES: u32 = 8;
        const MOSTLY_EVEN: u32 = 140;
        const BARELY_EVEN: u32 = 80;

        let (mut even, mut steep) = (0, 0);

        for row in luma {
            for pair in row.windows(2) {
                let step = pair[0].abs_diff(pair[1]);

                even += u32::from(step <= EVEN);
                steep += u32::from(step >= STEEP);
            }
        }

        let base = self.shared.quantiser;

        if steep >= EDGES && even >= MOSTLY_EVEN {
            base - SHARPER
        } else if even < BARELY_EVEN {
            base + COARSER
        } else {
            base
        }
    }

    fn told_at(&self, column: isize, row: isize) -> Option<&Told> {
        let column = usize::try_from(column).ok()?;
        let row = usize::try_from(row).ok()?;

        (column < self.shared.wide).then(|| &self.writing.told[row * self.shared.wide + column])
    }

    fn around(&self) -> Around {
        let (column, row) = (self.column as isize, self.row as isize);
        let neighbour = |column, row| match self.told_at(column, row) {
            None => Neighbour::Outside,
            Some(Told { motion: None, .. }) => Neighbour::Alone,
            Some(Told {
                motion: Some(vector),
                ..
            }) => Neighbour::Moved(*vector),
        };

        Around {
            left: neighbour(column - 1, row),
            above: neighbour(column, row - 1),
            above_right: neighbour(column + 1, row - 1),
            above_left: neighbour(column - 1, row - 1),
        }
    }

    fn inherited(&self, by: Vector) -> u8 {
        let [x, y] = self.corner();

        let [x, y] = [x as i32 + i32::from(by.x), y as i32 + i32::from(by.y)];
        let side = MACROBLOCK as i32;
        let over = |from: i32| (from / side) as usize..=((from + side - 1) / side) as usize;

        over(y)
            .flat_map(|row| over(x).map(move |column| row * self.shared.wide + column))
            .map(|at| self.shared.quality[at])
            .max()
            .unwrap_or(self.shared.quantiser)
    }

    fn keeps(&mut self, told: Told, quality: u8) {
        let at = self.row * self.shared.wide + self.column;

        self.band.motion[at] = told.motion.unwrap_or_default();
        self.band.quality[at] = quality;
        self.writing.told[at] = told;
    }

    fn begins_a_coded_one(&mut self) {
        if !self.shared.is_key {
            self.writing.bits.unsigned(self.skipped);
            self.skipped = 0;
        }
    }

    fn moved_luma(&self, by: Vector) -> Luma {
        let [x, y] = self.corner();

        block_at(
            &self.shared.shown.y,
            self.width(),
            x.wrapping_add_signed(by.x.into()),
            y.wrapping_add_signed(by.y.into()),
        )
    }

    fn moved_colours(&self, by: Vector) -> [Colour; 2] {
        let [x, y] = self.corner();

        [&self.shared.shown.u, &self.shared.shown.v].map(|plane| {
            moved_colour(
                plane,
                self.width() / 2,
                [x / 2, y / 2],
                [by.x.into(), by.y.into()],
            )
        })
    }

    fn puts(&mut self, luma: &Luma, colours: &[Colour; 2]) {
        let [x, y] = [self.column * MACROBLOCK, self.row * MACROBLOCK];
        let width = self.width();

        put_block(self.band.y, width, x, y, luma);
        put_block(self.band.u, width / 2, x / 2, y / 2, &colours[0]);
        put_block(self.band.v, width / 2, x / 2, y / 2, &colours[1]);
    }

    fn skips(&mut self, by: Vector) {
        let (luma, colours) = (self.moved_luma(by), self.moved_colours(by));
        let quality = self.inherited(by);

        self.puts(&luma, &colours);
        self.skipped += 1;
        self.keeps(
            Told {
                motion: Some(by),
                ..Told::default()
            },
            quality,
        );
    }

    fn stays(&mut self) {
        let around = self.around();

        if around.skipped() == Vector::STILL {
            self.skips(Vector::STILL);
            return;
        }

        let (luma, colours) = (
            self.moved_luma(Vector::STILL),
            self.moved_colours(Vector::STILL),
        );
        let quality = self.inherited(Vector::STILL);

        self.puts(&luma, &colours);
        self.writes_moved(
            Vector::STILL,
            around.predicted(),
            &Levels::nothing(),
            quality,
        );
    }

    fn codes_changed(&mut self) {
        const WORTH_A_LOOK_ALONE: u32 = 3 * 256;
        const ALONE_COSTS: u32 = 24;
        const SHARP_ENOUGH: u8 = 2;

        let source = self.source();
        let around = self.around();
        let predicted = around.predicted();
        let quantiser = self.quantiser_for(&source.y);

        let (by, is_exact) = self.searched(&source, predicted);

        if is_exact && self.inherited(by) <= self.shared.quantiser + SHARP_ENOUGH {
            self.codes_copied(&source, by, predicted, quantiser);
            return;
        }

        let apart = difference(&source.y, &self.moved_luma(by));

        if !is_exact && apart > WORTH_A_LOOK_ALONE {
            let (_, alone) = self.best_sixteen(&source.y);

            if alone + ALONE_COSTS * lambda_of(quantiser) < apart {
                self.codes_alone(&source, quantiser);
                return;
            }
        }

        self.codes_moved(&source, by, quantiser);
    }

    fn codes_copied(&mut self, source: &Source, by: Vector, predicted: Vector, quantiser: u8) {
        const COLOUR_AS_GOOD: u32 = 96;

        let luma = self.moved_luma(by);
        let mut colours = self.moved_colours(by);
        let quality = self.inherited(by);

        let is_off = difference(&source.u, &colours[0]) + difference(&source.v, &colours[1])
            > COLOUR_AS_GOOD;
        let mut levels = Levels::nothing();

        if is_off {
            let colour = Quantiser::of(Quantiser::of(quantiser).of_colour());

            colours_within(source, &mut colours, &colour, false, &mut levels);
        }

        if levels.colour_pattern() == 0 && by == self.around().skipped() {
            self.puts(&luma, &colours);
            self.skipped += 1;
            self.keeps(
                Told {
                    motion: Some(by),
                    ..Told::default()
                },
                quality,
            );
            return;
        }

        let before = self.writing.bits.mark();
        let skipped = self.skipped;

        self.puts(&luma, &colours);

        if !self.writes_moved_within(by, predicted, &levels, quantiser, quality) {
            self.writing.bits.back_to(before);
            self.skipped = skipped;
            self.writes_as_it_is(source);
        }
    }

    fn codes_moved(&mut self, source: &Source, by: Vector, quantiser: u8) {
        let around = self.around();
        let predicted = around.predicted();
        let mut luma = self.moved_luma(by);
        let mut colours = self.moved_colours(by);
        let mut levels = Levels::nothing();
        let steps = Quantiser::of(quantiser);
        let nothing_below = steps.leaves_nothing_below();

        for (block, kept) in levels.luma.iter_mut().enumerate() {
            let [x, y] = [block % 4 * 4, block / 4 * 4];

            if apart_in_a_block(&source.y, &luma, x, y) < nothing_below {
                continue;
            }

            let mut values = left_over(&source.y, &luma, x, y);

            transforms(&mut values);

            if steps.quantises(&mut values, false) {
                *kept = values;
                steps.restores(&mut values);
                adds(&mut luma, x, y, values);
            }
        }

        let colour = Quantiser::of(steps.of_colour());

        colours_within(source, &mut colours, &colour, false, &mut levels);

        let is_nothing = levels.luma_pattern() == 0 && levels.colour_pattern() == 0;
        let quality = self.shared.quantiser;
        let before = self.writing.bits.mark();
        let skipped = self.skipped;

        self.puts(&luma, &colours);

        if is_nothing && by == around.skipped() {
            self.skipped += 1;
            self.keeps(
                Told {
                    motion: Some(by),
                    ..Told::default()
                },
                quality,
            );
        } else if !self.writes_moved_within(by, predicted, &levels, quantiser, quality) {
            self.writing.bits.back_to(before);
            self.skipped = skipped;
            self.writes_as_it_is(source);
        }
    }

    fn writes_moved_within(
        &mut self,
        by: Vector,
        predicted: Vector,
        levels: &Levels,
        quantiser: u8,
        quality: u8,
    ) -> bool {
        let began = self.writing.bits.length();
        let running = self.running;

        self.writes_moved_at(by, predicted, levels, quantiser, quality);

        let fits = self.writing.bits.length() - began <= MOST_BITS;

        if !fits {
            self.running = running;
        }

        fits
    }

    fn writes_moved(&mut self, by: Vector, predicted: Vector, levels: &Levels, quality: u8) {
        self.writes_moved_at(by, predicted, levels, self.running, quality);
    }

    fn writes_moved_at(
        &mut self,
        by: Vector,
        predicted: Vector,
        levels: &Levels,
        quantiser: u8,
        quality: u8,
    ) {
        let pattern = levels.luma_pattern() | levels.colour_pattern() << 4;
        let mut told = Told {
            motion: Some(by),
            ..Told::default()
        };

        self.begins_a_coded_one();

        let bits = &mut self.writing.bits;

        bits.unsigned(0);
        bits.signed(4 * i32::from(by.x - predicted.x));
        bits.signed(4 * i32::from(by.y - predicted.y));
        bits.unsigned(PATTERN_OF_INTER[usize::from(pattern)].into());

        if pattern > 0 {
            self.writes_quantiser(quantiser);
            self.writes_fours(levels, &mut told);
            self.writes_colour(levels, &mut told);
        }

        self.keeps(told, quality);
    }

    fn writes_quantiser(&mut self, quantiser: u8) {
        self.writing
            .bits
            .signed(i32::from(quantiser) - i32::from(self.running));
        self.running = quantiser;
    }

    fn count_beside(
        &self,
        inside: Option<u8>,
        column: isize,
        row: isize,
        of: impl Fn(&Told) -> u8,
    ) -> Option<u8> {
        inside.or_else(|| {
            self.told_at(self.column as isize + column, self.row as isize + row)
                .map(of)
        })
    }

    fn context_of_light(&self, told: &Told, block: usize) -> Context {
        let [x, y] = [block % 4, block / 4];

        let left = self.count_beside((x > 0).then(|| told.luma[block - 1]), -1, 0, |beside| {
            beside.luma[y * 4 + 3]
        });
        let above = self.count_beside((y > 0).then(|| told.luma[block - 4]), 0, -1, |beside| {
            beside.luma[12 + x]
        });

        Context::Beside(between(left, above))
    }

    fn context_of_colour(&self, told: &Told, plane: usize, block: usize) -> Context {
        let [x, y] = [block % 2, block / 2];

        let left = self.count_beside(
            (x > 0).then(|| told.colour[plane][block - 1]),
            -1,
            0,
            |beside| beside.colour[plane][y * 2 + 1],
        );
        let above = self.count_beside(
            (y > 0).then(|| told.colour[plane][block - 2]),
            0,
            -1,
            |beside| beside.colour[plane][2 + x],
        );

        Context::Beside(between(left, above))
    }

    fn writes_fours(&mut self, levels: &Levels, told: &mut Told) {
        let pattern = levels.luma_pattern();

        for (order, block) in BLOCKS_IN_ORDER.into_iter().enumerate() {
            if pattern & 1 << (order / 4) != 0 {
                let context = self.context_of_light(told, block);
                let scanned = in_scan_order(&levels.luma[block]);

                told.luma[block] = write_block(&mut self.writing.bits, &scanned, context);
            }
        }
    }

    fn writes_colour(&mut self, levels: &Levels, told: &mut Told) {
        let pattern = levels.colour_pattern();

        if pattern == 0 {
            return;
        }

        for means in &levels.means {
            write_block(&mut self.writing.bits, means, Context::Pair);
        }

        if pattern < 2 {
            return;
        }

        for (plane, blocks) in levels.colour.iter().enumerate() {
            for (block, values) in blocks.iter().enumerate() {
                let context = self.context_of_colour(told, plane, block);
                let scanned = in_scan_order(values);

                told.colour[plane][block] =
                    write_block(&mut self.writing.bits, &scanned[1..], context);
            }
        }
    }
}

fn lambda_of(quantiser: u8) -> u32 {
    ((f32::from(quantiser) - 12.0) / 6.0)
        .exp2()
        .round()
        .max(1.0) as u32
}

fn between(left: Option<u8>, above: Option<u8>) -> u8 {
    match (left, above) {
        (Some(left), Some(above)) => (left + above).div_ceil(2),
        (Some(one), None) | (None, Some(one)) => one,
        (None, None) => 0,
    }
}

#[inline]
fn left_over<const N: usize>(
    wanted: &[[u8; N]; N],
    found: &[[u8; N]; N],
    x: usize,
    y: usize,
) -> Block {
    let mut values = [0; 16];

    for (row, values) in values.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        for (along, value) in values.iter_mut().enumerate() {
            *value = i32::from(wanted[y + row][x + along]) - i32::from(found[y + row][x + along]);
        }
    }

    values
}

#[inline]
fn apart_in_a_block(wanted: &Luma, found: &Luma, x: usize, y: usize) -> u32 {
    (y..y + 4)
        .map(|row| {
            wanted[row][x..x + 4]
                .iter()
                .zip(&found[row][x..x + 4])
                .map(|(wanted, found)| u32::from(wanted.abs_diff(*found)))
                .sum::<u32>()
        })
        .sum()
}

#[inline]
fn adds<const N: usize>(found: &mut [[u8; N]; N], x: usize, y: usize, mut values: Block) {
    restores_the_picture(&mut values);

    for (row, values) in values.as_chunks::<4>().0.iter().enumerate() {
        for (pixel, value) in found[y + row][x..x + 4].iter_mut().zip(values) {
            *pixel = (i32::from(*pixel) + value).clamp(0, 255) as u8;
        }
    }
}

fn colours_within(
    source: &Source,
    found: &mut [Colour; 2],
    steps: &Quantiser,
    is_alone: bool,
    levels: &mut Levels,
) {
    for (plane, (wanted, found)) in [&source.u, &source.v].into_iter().zip(found).enumerate() {
        let mut blocks = [[0; 16]; 4];
        let mut means = [0; 4];

        for (block, values) in blocks.iter_mut().enumerate() {
            *values = left_over(wanted, found, block % 2 * 4, block / 2 * 4);
            transforms(values);
            means[block] = values[0];
            values[0] = 0;
            steps.quantises(values, is_alone);
        }

        steps.quantises_the_pair(&mut means, is_alone);
        levels.means[plane] = means;
        levels.colour[plane] = blocks;

        if means == [0; 4] && blocks.as_flattened().iter().all(|level| *level == 0) {
            continue;
        }

        steps.restores_the_pair(&mut means);

        for (block, mut values) in blocks.into_iter().enumerate() {
            steps.restores(&mut values);
            values[0] = means[block];
            adds(found, block % 2 * 4, block / 2 * 4, values);
        }
    }
}
