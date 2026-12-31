use super::{
    ACROSS, Colour, DOWN, Levels, Luma, MEAN, MOST_BITS, Macroblocks, Source, Told, adds,
    colours_within, lambda_of, left_over,
};
use crate::{
    planes::{HALF, MACROBLOCK, block_at, difference, put_block},
    predicting::{Edges, PLANE_16},
    residual::write_block,
    tables::{BLOCKS_IN_ORDER, PATTERN_OF_INTRA},
    transform::{Quantiser, in_scan_order, restores_the_picture, transforms},
};

type Predicts = fn(&Edges<HALF>) -> Option<Colour>;

#[derive(Clone, Copy)]
enum Luminance {
    Sixteen(u8),
    Fours([u8; 16]),
}

impl Macroblocks<'_, '_, '_> {
    fn edges_of_light(&self) -> Edges<MACROBLOCK> {
        Edges::of(
            self.band.y,
            self.width(),
            self.column * MACROBLOCK,
            self.row * MACROBLOCK,
            [self.row > 0, self.column > 0],
        )
    }

    pub(super) fn best_sixteen(&self, source: &Luma) -> (u8, u32) {
        let edges = self.edges_of_light();
        let flat = edges.flat();
        let mut best = (MEAN, difference(source, &flat));

        for (mode, predicted) in [
            (DOWN, edges.down()),
            (ACROSS, edges.across()),
            (PLANE_16, edges.sloped()),
        ] {
            if let Some(predicted) = predicted {
                let apart = difference(source, &predicted);

                if apart < best.1 {
                    best = (mode, apart);
                }
            }
        }

        best
    }

    fn predicted_sixteen(&self, mode: u8) -> Luma {
        let edges = self.edges_of_light();

        match mode {
            DOWN => edges.down(),
            ACROSS => edges.across(),
            PLANE_16 => edges.sloped(),
            _ => None,
        }
        .unwrap_or_else(|| edges.flat())
    }

    fn best_colour(&self, source: &Source) -> (u8, [Colour; 2]) {
        let edges = [&*self.band.u, &*self.band.v].map(|plane| {
            Edges::<HALF>::of(
                plane,
                self.width() / 2,
                self.column * HALF,
                self.row * HALF,
                [self.row > 0, self.column > 0],
            )
        });
        let apart = |found: &[Colour; 2]| {
            difference(&source.u, &found[0]) + difference(&source.v, &found[1])
        };
        let flat = edges.map(|edges| edges.flat_in_quarters());

        let mut best = (0, apart(&flat), flat);
        let others: [(u8, Predicts); 3] = [
            (1, Edges::across),
            (2, Edges::down),
            (3, Edges::<HALF>::sloped),
        ];

        for (mode, predicts) in others {
            if let [Some(u), Some(v)] = edges.map(|edges| predicts(&edges)) {
                let found = apart(&[u, v]);

                if found < best.1 {
                    best = (mode, found, [u, v]);
                }
            }
        }

        (best.0, best.2)
    }

    fn predicted_mode(&self, modes: &[u8; 16], block: usize) -> u8 {
        let [x, y] = [block % 4, block / 4];
        let (column, row) = (self.column as isize, self.row as isize);

        let left = if x > 0 {
            Some(modes[block - 1])
        } else {
            self.told_at(column - 1, row)
                .map(|told| told.modes[y * 4 + 3])
        };
        let above = if y > 0 {
            Some(modes[block - 4])
        } else {
            self.told_at(column, row - 1).map(|told| told.modes[12 + x])
        };

        left.zip(above)
            .map_or(MEAN, |(left, above)| left.min(above))
    }

    fn tries_fours(
        &mut self,
        source: &Luma,
        steps: &Quantiser,
        levels: &mut Levels,
    ) -> (u32, [u8; 16]) {
        let width = self.width();
        let lambda = lambda_of(steps.parameter());
        let mut modes = [MEAN; 16];
        let mut whole = 0;

        for block in BLOCKS_IN_ORDER {
            let [x, y] = [block % 4 * 4, block / 4 * 4];

            let [left, top] = [self.column * MACROBLOCK + x, self.row * MACROBLOCK + y];

            let edges = Edges::<4>::of(
                self.band.y,
                width,
                left,
                top,
                [self.row > 0 || y > 0, self.column > 0 || x > 0],
            );
            let wanted: [[u8; 4]; 4] = block_at(source.as_flattened(), MACROBLOCK, x, y);
            let likely = self.predicted_mode(&modes, block);

            let cost = |mode, found: &[[u8; 4]; 4]| {
                difference(&wanted, found) + if mode == likely { 0 } else { 3 * lambda }
            };
            let flat = edges.flat();

            let mut best = (cost(MEAN, &flat), MEAN, flat);

            for (mode, found) in [(DOWN, edges.down()), (ACROSS, edges.across())] {
                if let Some(found) = found {
                    let cost = cost(mode, &found);

                    if cost < best.0 {
                        best = (cost, mode, found);
                    }
                }
            }

            let (cost, mode, mut found) = best;
            let mut values = [0; 16];

            for (row, values) in values.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                for (along, value) in values.iter_mut().enumerate() {
                    *value = i32::from(wanted[row][along]) - i32::from(found[row][along]);
                }
            }

            transforms(&mut values);

            if steps.quantises(&mut values, true) {
                levels.luma[block] = values;
                steps.restores(&mut values);
                restores_the_picture(&mut values);

                for (row, values) in found.iter_mut().zip(values.as_chunks::<4>().0) {
                    for (pixel, value) in row.iter_mut().zip(values) {
                        *pixel = (i32::from(*pixel) + value).clamp(0, 255) as u8;
                    }
                }
            } else {
                levels.luma[block] = [0; 16];
            }

            put_block(self.band.y, width, left, top, &found);
            modes[block] = mode;
            whole += cost;
        }

        (whole, modes)
    }

    fn codes_sixteen(&mut self, source: &Luma, mode: u8, steps: &Quantiser, levels: &mut Levels) {
        let mut found = self.predicted_sixteen(mode);
        let mut means = [0; 16];

        for (block, (kept, mean)) in levels.luma.iter_mut().zip(&mut means).enumerate() {
            let mut values = left_over(source, &found, block % 4 * 4, block / 4 * 4);

            transforms(&mut values);
            *mean = values[0];
            values[0] = 0;
            steps.quantises(&mut values, true);
            *kept = values;
        }

        steps.quantises_the_means(&mut means, true);
        levels.luma_means = means;
        steps.restores_the_means(&mut means);

        for (block, (mut values, mean)) in levels.luma.into_iter().zip(means).enumerate() {
            steps.restores(&mut values);
            values[0] = mean;
            adds(&mut found, block % 4 * 4, block / 4 * 4, values);
        }

        let [x, y] = [self.column * MACROBLOCK, self.row * MACROBLOCK];
        let width = self.width();

        put_block(self.band.y, width, x, y, &found);
    }

    pub(super) fn codes_alone(&mut self, source: &Source, quantiser: u8) {
        const FLAT_ENOUGH: u32 = 384;

        let steps = Quantiser::of(quantiser);
        let mut levels = Levels::nothing();
        let (mode, apart) = self.best_sixteen(&source.y);
        let mut luminance = Luminance::Sixteen(mode);

        if apart > FLAT_ENOUGH {
            let (cost, modes) = self.tries_fours(&source.y, &steps, &mut levels);

            if cost < apart {
                luminance = Luminance::Fours(modes);
            }
        }

        if let Luminance::Sixteen(mode) = luminance {
            levels = Levels::nothing();
            self.codes_sixteen(&source.y, mode, &steps, &mut levels);
        }

        let (colour_mode, mut colours) = self.best_colour(source);
        let colour = Quantiser::of(steps.of_colour());

        colours_within(source, &mut colours, &colour, true, &mut levels);

        let [x, y] = [self.column * HALF, self.row * HALF];
        let half = self.width() / 2;

        put_block(self.band.u, half, x, y, &colours[0]);
        put_block(self.band.v, half, x, y, &colours[1]);

        let before = self.writing.bits.mark();
        let (skipped, running) = (self.skipped, self.running);

        self.begins_a_coded_one();

        let began = self.writing.bits.length();

        self.writes_alone(luminance, colour_mode, &levels, quantiser);

        if self.writing.bits.length() - began > MOST_BITS {
            self.writing.bits.back_to(before);
            (self.skipped, self.running) = (skipped, running);
            self.writes_as_it_is(source);
        }
    }

    fn type_alone(&self, kind: u32) -> u32 {
        const INTRA_AFTER_PREDICTED: u32 = 5;

        if self.shared.is_key {
            kind
        } else {
            kind + INTRA_AFTER_PREDICTED
        }
    }

    fn writes_alone(
        &mut self,
        luminance: Luminance,
        colour_mode: u8,
        levels: &Levels,
        quantiser: u8,
    ) {
        let colour_pattern = levels.colour_pattern();
        let mut told = Told::default();

        match luminance {
            Luminance::Fours(modes) => {
                let kind = self.type_alone(0);
                let pattern = levels.luma_pattern() | colour_pattern << 4;

                self.writing.bits.unsigned(kind);

                for block in BLOCKS_IN_ORDER {
                    let likely = self.predicted_mode(&modes, block);
                    let mode = modes[block];

                    if mode == likely {
                        self.writing.bits.flag(true);
                    } else {
                        self.writing.bits.flag(false);
                        self.writing
                            .bits
                            .put(u32::from(mode - u8::from(mode > likely)), 3);
                    }
                }

                told.modes = modes;
                self.writing.bits.unsigned(colour_mode.into());
                self.writing
                    .bits
                    .unsigned(PATTERN_OF_INTRA[usize::from(pattern)].into());

                if pattern > 0 {
                    self.writes_quantiser(quantiser);
                    self.writes_fours(levels, &mut told);
                    self.writes_colour(levels, &mut told);
                }
            }

            Luminance::Sixteen(mode) => {
                let has_detail = levels.luma.iter().flatten().any(|level| *level != 0);
                let kind = self.type_alone(
                    1 + u32::from(mode)
                        + 4 * u32::from(colour_pattern)
                        + 12 * u32::from(has_detail),
                );

                self.writing.bits.unsigned(kind);
                self.writing.bits.unsigned(colour_mode.into());
                self.writes_quantiser(quantiser);

                let context = self.context_of_light(&told, 0);

                write_block(
                    &mut self.writing.bits,
                    &in_scan_order(&levels.luma_means),
                    context,
                );

                if has_detail {
                    for block in BLOCKS_IN_ORDER {
                        let context = self.context_of_light(&told, block);
                        let scanned = in_scan_order(&levels.luma[block]);

                        told.luma[block] =
                            write_block(&mut self.writing.bits, &scanned[1..], context);
                    }
                }

                self.writes_colour(levels, &mut told);
            }
        }

        self.keeps(told, self.shared.quantiser);
    }

    pub(super) fn writes_as_it_is(&mut self, source: &Source) {
        const AS_IT_IS: u32 = 25;

        self.begins_a_coded_one();

        let kind = self.type_alone(AS_IT_IS);
        let bits = &mut self.writing.bits;

        bits.unsigned(kind);
        bits.aligns();
        bits.raw(source.y.as_flattened());
        bits.raw(source.u.as_flattened());
        bits.raw(source.v.as_flattened());

        self.puts(&source.y, &[source.u, source.v]);
        self.keeps(
            Told {
                luma: [16; 16],
                colour: [[16; 4]; 2],
                ..Told::default()
            },
            0,
        );
    }
}
