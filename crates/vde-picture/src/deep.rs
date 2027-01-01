use std::{array, time::Duration};

use vde_color::{Colours, FollowedLight, LightCounts, Primaries, Signal, Transfer};
use vde_core::{Deep, Pixels};

use crate::{
    bands::{any_in_bands, in_bands},
    colour::{Bent, Correction},
    levels::halved_by,
    read::Letters,
};

const CODES: usize = Deep::MOST_CODE as usize + 1;
const OCTAVES: u32 = 32;
const STEPS_OF_AN_OCTAVE: u32 = 11;
const LIGHT_PLACES: usize = (OCTAVES << STEPS_OF_AN_OCTAVE) as usize;
const LEFT_OF_A_FLOAT: u32 = f32::MANTISSA_DIGITS - 1 - STEPS_OF_AN_OCTAVE;
const DARKEST: f32 = 1.0 / (1_u64 << OCTAVES) as f32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Samples {
    OfEightBits,
    OfSixteenBits,
}

pub(crate) struct Finer<'a> {
    pub(crate) letters: Letters,
    pub(crate) samples: Samples,
    written: Colours,
    bent: Option<&'a Bent>,
}

pub(crate) struct Halver {
    channels: [Channel; 3],
}

pub(crate) struct Encoder {
    codes: Channel,
    white: f32,
}

#[derive(Clone)]
struct Channel {
    lights: Box<[f32]>,
    codes: Box<[u16]>,
}

impl Samples {
    pub(crate) const fn bytes(self) -> usize {
        match self {
            Self::OfEightBits => 1,
            Self::OfSixteenBits => 2,
        }
    }

    pub(crate) const fn levels(self) -> usize {
        1 << (8 * self.bytes())
    }

    #[inline]
    pub(crate) fn at(self, raw: &[u8], place: usize) -> usize {
        match self {
            Self::OfEightBits => raw[place].into(),
            Self::OfSixteenBits => u16::from_be_bytes([raw[2 * place], raw[2 * place + 1]]).into(),
        }
    }
}

impl<'a> Finer<'a> {
    pub(crate) fn said_by(
        letters: Letters,
        samples: Samples,
        correction: Option<&'a Correction>,
    ) -> Option<Self> {
        let bent = correction
            .filter(|correction| correction.suits(letters.are_grey()))
            .and_then(Correction::bent);
        let written = match bent {
            Some(bent) => Colours {
                primaries: bent.primaries,
                signal: Signal::REFERENCE,
            },

            None => colours_said(letters, correction)?,
        };

        Some(Self {
            letters,
            samples,
            written,
            bent,
        })
    }

    pub(crate) const fn written(&self) -> &Colours {
        &self.written
    }

    pub(crate) const fn is_hdr(&self) -> bool {
        self.written.signal.is_hdr()
    }

    pub(crate) const fn bytes_of_one(&self) -> usize {
        self.letters.count() * self.samples.bytes()
    }

    pub(crate) fn light_of_each(&self, signal: f64) -> [f64; 3] {
        match self.bent {
            Some(bent) => array::from_fn(|channel| bent.light(channel, signal)),
            None => self.written.signal.light_of_each([signal; 3]),
        }
    }

    pub(crate) fn is_opaque(&self, raw: &[u8]) -> bool {
        is_opaque(raw, self.letters, self.samples)
    }

    pub(crate) fn is_worth_ten_bits(&self, raw: &[u8]) -> bool {
        match self.samples {
            Samples::OfEightBits => self.is_hdr(),
            Samples::OfSixteenBits => is_finer_than_eight_bits(raw),
        }
    }

    pub(crate) fn is_worth_half_floats(&self, raw: &[u8]) -> bool {
        self.is_hdr() || self.is_worth_ten_bits(raw)
    }

    pub(crate) fn laid_in_ten_bits(&self, into: &mut [u8], raw: &[u8]) -> Deep {
        let Self {
            letters,
            samples,
            written,
            bent,
        } = self;
        let colours = carried(written);

        let codes: [Box<[u16]>; 3] = match bent {
            Some(bent) => array::from_fn(|channel| {
                codes_of_the_light(*samples, |signal| bent.light(channel, signal))
            }),

            None => {
                let codes = codes_for(*samples, written.signal, colours.signal);

                [codes.clone(), codes.clone(), codes]
            }
        };
        let each = self.bytes_of_one();

        in_bands(into.as_chunks_mut::<4>().0, 1, |first, band| {
            let raw = raw.get(first * each..).unwrap_or_default();

            for (pixel, raw) in band.iter_mut().zip(raw.chunks_exact(each)) {
                let code = |channel: usize, place| codes[channel][samples.at(raw, place)];

                *pixel = Deep::pixel_of(if letters.are_grey() {
                    [code(0, 0), code(1, 0), code(2, 0)]
                } else {
                    [code(0, 0), code(1, 1), code(2, 2)]
                });
            }
        });

        Deep {
            colours,
            most_light: most_light_of_codes(into, &colours),
        }
    }
}

pub(crate) fn colours_said(letters: Letters, correction: Option<&Correction>) -> Option<Colours> {
    match correction.filter(|correction| correction.suits(letters.are_grey())) {
        Some(correction) => correction.said(),

        None => Some(Colours {
            primaries: Primaries::BT709,
            signal: Signal::REFERENCE,
        }),
    }
}

pub(crate) fn only_the_upper_bytes(raw: &[u8]) -> Vec<u8> {
    raw.as_chunks().0.iter().map(|&[upper, _]| upper).collect()
}

pub(crate) fn most_light_in(
    colours: &Colours,
    count: usize,
    signal_at: impl Fn(usize) -> Option<[f64; 3]>,
) -> f64 {
    let described = colours.described();
    let Some(into_light) = described.into_light().filter(|_| colours.signal.is_hdr()) else {
        return 1.0;
    };

    let brightest = |signal| {
        into_light
            .applied_to(colours.signal.decoded(signal))
            .into_iter()
            .fold(0.0, f64::max)
    };

    most_light_seen(count, |at| signal_at(at).map(brightest))
}

pub(crate) fn most_light_seen(count: usize, light_at: impl Fn(usize) -> Option<f64>) -> f64 {
    const LOOKS: usize = 1 << 17;

    let step = count.div_ceil(LOOKS) | 1;

    let counts = LightCounts::of((0..count).step_by(step).filter_map(light_at));

    FollowedLight::since(counts, Duration::ZERO)
        .most_light()
        .max(1.0)
}

pub(crate) fn most_light_of_codes(pixels: &[u8], colours: &Colours) -> f64 {
    let pixels = pixels.as_chunks::<4>().0;

    most_light_in(colours, pixels.len(), |at| {
        Some(Deep::codes_of(pixels[at]).map(|code| f64::from(code) / f64::from(Deep::MOST_CODE)))
    })
}

pub(crate) fn is_finer_than_eight_bits(raw: &[u8]) -> bool {
    any_in_bands(raw.as_chunks::<2>().0, |[upper, lower]| {
        *lower != 0 && lower != upper
    })
}

fn is_opaque(raw: &[u8], letters: Letters, samples: Samples) -> bool {
    let bytes = samples.bytes();
    let is_clear = |alpha: &[u8]| alpha.iter().any(|byte| *byte != u8::MAX);

    match (letters, bytes) {
        (Letters::Grey | Letters::Rgb, _) => true,

        (Letters::GreyAlpha, 1) => {
            !any_in_bands(raw.as_chunks::<2>().0, |pixel| is_clear(&pixel[1..]))
        }

        (Letters::GreyAlpha, _) | (Letters::Rgba, 1) => {
            !any_in_bands(raw.as_chunks::<4>().0, |pixel| {
                is_clear(&pixel[4 - bytes..])
            })
        }

        (Letters::Rgba, _) => !any_in_bands(raw.as_chunks::<8>().0, |pixel| is_clear(&pixel[6..])),
    }
}

fn carried(written: &Colours) -> Colours {
    const FLATTEST: f64 = 1.8;

    let signal = match written.signal {
        Signal::Linear => Signal::REFERENCE,
        Signal::Gamma(gamma) if gamma < FLATTEST => Signal::REFERENCE,
        kept => kept,
    };

    Colours { signal, ..*written }
}

fn codes_of_the_light(samples: Samples, light_of: impl Fn(f64) -> f64) -> Box<[u16]> {
    let last = (samples.levels() - 1) as f64;

    (0..samples.levels())
        .map(|level| {
            let signal = Transfer::REFERENCE.encoded(light_of(level as f64 / last));

            (signal * f64::from(Deep::MOST_CODE)).round() as u16
        })
        .collect()
}

fn codes_for(samples: Samples, written: Signal, carried: Signal) -> Box<[u16]> {
    let last = (samples.levels() - 1) as f64;

    (0..samples.levels())
        .map(|level| {
            let signal = level as f64 / last;
            let signal = if written == carried {
                signal
            } else {
                Transfer::REFERENCE.encoded(written.light_of_each([signal; 3])[0])
            };

            (signal * f64::from(Deep::MOST_CODE)).round() as u16
        })
        .collect()
}

impl Channel {
    fn of(lights: Box<[f32]>) -> Self {
        let mut code = 0;

        let codes = (0..LIGHT_PLACES)
            .map(|place| {
                let light = light_in_the_middle_of(place);

                while lights
                    .get(code + 1)
                    .is_some_and(|next| (lights[code] + next) / 2.0 <= light)
                {
                    code += 1;
                }

                code as u16
            })
            .collect();

        Self { lights, codes }
    }

    #[inline]
    fn mean_of(&self, codes: [u16; 4]) -> u16 {
        let light: f32 = codes
            .map(|code| self.lights[usize::from(code)])
            .iter()
            .sum();

        self.codes[place_of(light / 4.0)]
    }
}

impl Encoder {
    pub(crate) fn in_pq() -> Self {
        let lights = (0..CODES)
            .map(|code| {
                let signal = code as f64 / f64::from(Deep::MOST_CODE);

                Signal::Pq.light_of_each([signal; 3])[0] as f32
            })
            .collect();
        let nits = Signal::Pq.usual_nits();

        Self {
            codes: Channel::of(lights),
            white: (nits.white / nits.most) as f32,
        }
    }

    #[inline]
    pub(crate) fn code_of(&self, light: f32) -> u16 {
        self.codes.codes[place_of(light * self.white)]
    }
}

impl Halver {
    pub(crate) fn of(colours: &Colours) -> Self {
        let lights: [Box<[f32]>; 3] = array::from_fn(|channel| {
            let mut brightest = 0.0_f32;

            (0..CODES)
                .map(|code| {
                    let signal = code as f64 / f64::from(Deep::MOST_CODE);
                    let light = colours.signal.light_of_each([signal; 3])[channel] as f32;

                    brightest = brightest.max(light);
                    brightest
                })
                .collect()
        });

        Self {
            channels: lights.map(Channel::of),
        }
    }

    pub(crate) fn halve(&self, pixels: &Pixels<&[u8]>, into: &mut [u8]) {
        halved_by(pixels, into, |four| {
            let four = four.map(Deep::codes_of);

            Deep::pixel_of(array::from_fn(|channel| {
                self.channels[channel].mean_of(four.map(|codes| codes[channel]))
            }))
        });
    }
}

#[inline]
fn place_of(light: f32) -> usize {
    let above_the_darkest = light.max(DARKEST).to_bits() - DARKEST.to_bits();

    ((above_the_darkest >> LEFT_OF_A_FLOAT) as usize).min(LIGHT_PLACES - 1)
}

fn light_in_the_middle_of(place: usize) -> f32 {
    const HALF_A_PLACE: u32 = 1 << (LEFT_OF_A_FLOAT - 1);

    f32::from_bits(DARKEST.to_bits() + ((place as u32) << LEFT_OF_A_FLOAT) + HALF_A_PLACE)
}

#[cfg(test)]
mod tests {
    use vde_color::{Colours, Primaries, Signal, Transfer};
    use vde_core::{Deep, Pixels, Size};

    use super::Halver;

    fn in_a(signal: Signal) -> Colours {
        Colours {
            primaries: Primaries::BT2020,
            signal,
        }
    }

    fn halved(size: Size, codes: &[u16], signal: Signal) -> Vec<u16> {
        let bytes: Vec<u8> = codes
            .iter()
            .flat_map(|code| Deep::pixel_of([*code; 3]))
            .collect();
        let pixels = Pixels {
            size,
            bytes: &bytes[..],
        };
        let half = pixels.halved_size();
        let mut into = vec![0; (half.width * half.height * 4) as usize];

        Halver::of(&in_a(signal)).halve(&pixels, &mut into);

        into.as_chunks()
            .0
            .iter()
            .map(|pixel| Deep::codes_of(*pixel)[1])
            .collect()
    }

    #[test]
    fn one_colour_stays_the_very_same_when_it_is_halved_in_every_curve() {
        let two = Size {
            width: 2,
            height: 2,
        };

        for signal in [Signal::Pq, Signal::Hlg, Signal::REFERENCE, Signal::Srgb] {
            for code in 0..=Deep::MOST_CODE {
                assert_eq!(halved(two, &[code; 4], signal), [code], "{signal:?}");
            }
        }
    }

    #[test]
    fn black_and_bright_dots_by_turns_give_half_the_light_and_an_odd_edge_counts_twice() {
        let pq = Transfer::Pq { white_nits: 203.0 };
        let code = |nits: f64| (pq.encoded(nits / 203.0) * 1023.0).round() as u16;
        let odd = Size {
            width: 3,
            height: 3,
        };
        let bright = code(1000.0);

        let dots = [bright, 0, bright, 0, bright, 0, bright, 0, bright];
        let half = halved(odd, &dots, Signal::Pq);

        assert_eq!(half.len(), 4);
        assert!(half[0].abs_diff(code(500.0)) <= 1, "{half:?}");
        assert!(half[1].abs_diff(code(500.0)) <= 1, "{half:?}");
        assert_eq!(half[3], bright);
    }
}
