use std::array;

use vde_color::{Colours, Primaries, Signal};
use vde_core::{Lit, Pixels};

use crate::{
    bands::{any_in_bands, in_bands},
    deep::{Finer, Samples, most_light_seen},
    levels::halved_by,
    read::Letters,
};

pub(crate) struct Lamp {
    letters: Letters,
    samples: Samples,
    bytes_of_one: usize,
    written: Colours,
    lights: [Box<[f32]>; 3],
    into_working: [[f32; 3]; 3],
}

impl Lamp {
    pub(crate) fn of(finer: &Finer<'_>) -> Self {
        const UNCHANGED: [[f32; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

        let written = *finer.written();
        let nits = written.signal.usual_nits();
        let whole = nits.most / nits.white;
        let last = (finer.samples.levels() - 1) as f64;

        let each: Vec<[f64; 3]> = (0..finer.samples.levels())
            .map(|level| finer.light_of_each(level as f64 / last))
            .collect();

        Self {
            letters: finer.letters,
            samples: finer.samples,
            bytes_of_one: finer.bytes_of_one(),
            written,
            lights: array::from_fn(|channel| {
                each.iter()
                    .map(|light| (light[channel] * whole) as f32)
                    .collect()
            }),
            into_working: written
                .primaries
                .conversion_to(&Primaries::WORKING)
                .map_or(UNCHANGED, |matrix| {
                    matrix.0.map(|row| row.map(|part| part as f32))
                }),
        }
    }

    pub(crate) const fn written(&self) -> &Colours {
        &self.written
    }

    pub(crate) fn lay(&self, into: &mut [u8], raw: &[u8]) {
        in_bands(
            into.as_chunks_mut::<{ Lit::BYTES_OF_ONE }>().0,
            1,
            |first, band| {
                let raw = raw.get(first * self.bytes_of_one..).unwrap_or_default();

                for (pixel, raw) in band.iter_mut().zip(raw.chunks_exact(self.bytes_of_one)) {
                    let alpha = self.alpha_of(raw);

                    let [red, green, blue] = if alpha > 0.0 {
                        self.light_of(raw).map(|light| light * alpha)
                    } else {
                        [0.0; 3]
                    };

                    *pixel = Lit::pixel_of([red, green, blue, alpha]);
                }
            },
        );
    }

    pub(crate) fn most_light_in(&self, raw: &[u8]) -> f64 {
        if !self.written.signal.is_hdr() {
            return 1.0;
        }

        most_light_seen(raw.len() / self.bytes_of_one, |at| {
            let pixel = &raw[at * self.bytes_of_one..][..self.bytes_of_one];

            (self.alpha_of(pixel) > 0.0).then(|| {
                let [red, green, blue] = self.light_of(pixel);

                let brightest = self
                    .into_working
                    .map(|[a, b, c]| a * red + b * green + c * blue)
                    .into_iter()
                    .fold(0.0, f32::max);

                f64::from(brightest)
            })
        })
    }

    #[inline]
    fn alpha_of(&self, pixel: &[u8]) -> f32 {
        if self.letters.have_alpha() {
            let most = (self.samples.levels() - 1) as f32;

            self.samples.at(pixel, self.letters.count() - 1) as f32 / most
        } else {
            1.0
        }
    }

    #[inline]
    fn light_of(&self, pixel: &[u8]) -> [f32; 3] {
        let places = if self.letters.are_grey() {
            [0; 3]
        } else {
            [0, 1, 2]
        };
        let light =
            array::from_fn(|channel| self.lights[channel][self.samples.at(pixel, places[channel])]);

        if self.written.signal == Signal::Hlg {
            self.seen_together(light)
        } else {
            light
        }
    }

    fn seen_together(&self, light: [f32; 3]) -> [f32; 3] {
        let nits = self.written.signal.usual_nits();
        let whole = nits.most / nits.white;

        self.written
            .signal
            .seen_together(light.map(|light| f64::from(light) / whole))
            .map(|light| (light * whole) as f32)
    }
}

pub(crate) fn halve(pixels: &Pixels<&[u8]>, into: &mut [u8]) {
    halved_by(pixels, into, |four| {
        let four = four.map(Lit::light_of);

        Lit::pixel_of(array::from_fn(|part| {
            four.iter().map(|light| light[part]).sum::<f32>() / 4.0
        }))
    });
}

pub(crate) fn lay_over(under: &mut [u8], over: &[u8]) {
    const PIXELS: usize = Lit::BYTES_OF_ONE;

    for (under, over) in under
        .as_chunks_mut::<PIXELS>()
        .0
        .iter_mut()
        .zip(over.as_chunks::<PIXELS>().0)
    {
        let above = Lit::light_of(*over);
        let seen_through = 1.0 - above[3];

        if seen_through <= 0.0 {
            *under = *over;
        } else if above[3] > 0.0 {
            let below = Lit::light_of(*under);

            *under = Lit::pixel_of(array::from_fn(|part| {
                above[part] + below[part] * seen_through
            }));
        }
    }
}

pub(crate) fn is_light_alone(pixels: &[u8]) -> bool {
    !any_in_bands(pixels.as_chunks::<{ Lit::BYTES_OF_ONE }>().0, |pixel| {
        !Lit::is_light(*pixel)
    })
}
