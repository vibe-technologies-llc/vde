use std::array;

use vde_color::{Chromaticity, Colours, Parametric, Primaries, Signal, TABLE_POINTS};
use vde_core::{Deep, Lit, Written};

pub(super) const MOST_BYTES_OF_COLOURS: u64 =
    BYTES_OF_THE_LIGHT as u64 + 1 + 8 * 8 + 3 * 2 * TABLE_POINTS as u64;

const BYTES_OF_THE_LIGHT: usize = 8;
const MOST_LIGHT_OF_ANY: f64 = 50.0;

const SRGB: u8 = 0;
const LINEAR: u8 = 1;
const GAMMA: u8 = 2;
const PARAMETRIC: u8 = 3;
const TABLE: u8 = 4;
const PQ: u8 = 5;
const HLG: u8 = 6;

pub(super) fn all_of(told: &Written) -> Vec<u8> {
    match told {
        Written::InEightBits(colours) => colours.as_ref().map(written).unwrap_or_default(),

        Written::InTenBits(Deep {
            colours,
            most_light,
        }) => [&most_light.to_ne_bytes()[..], &written(colours)].concat(),

        Written::InHalfFloats(lit) => {
            [&lit.most_light.to_ne_bytes()[..], &written(&lit.colours())].concat()
        }
    }
}

pub(super) fn deep_in(told: &[u8]) -> Option<Deep> {
    let (colours, most_light) = colours_and_light_in(told)?;

    colours.are_plausible_in_ten_bits().then_some(Deep {
        colours,
        most_light,
    })
}

pub(super) fn lit_in(told: &[u8]) -> Option<Lit> {
    let (colours, most_light) = colours_and_light_in(told)?;
    let is_light = colours.signal == Signal::Linear;

    (is_light && colours.are_plausible()).then_some(Lit {
        primaries: colours.primaries,
        most_light,
    })
}

fn colours_and_light_in(told: &[u8]) -> Option<(Colours, f64)> {
    let (light, colours) = told.split_first_chunk::<BYTES_OF_THE_LIGHT>()?;

    let most_light = f64::from_ne_bytes(*light);

    (1.0..=MOST_LIGHT_OF_ANY)
        .contains(&most_light)
        .then(|| read_back(colours))
        .flatten()
        .map(|colours| (colours, most_light))
}

pub(super) fn written(colours: &Colours) -> Vec<u8> {
    let Primaries {
        red,
        green,
        blue,
        white,
    } = colours.primaries;

    let mut written = vec![kind_of(colours.signal)];

    for corner in [red, green, blue, white] {
        written.extend(corner.x.to_ne_bytes());
        written.extend(corner.y.to_ne_bytes());
    }

    match colours.signal {
        Signal::Srgb | Signal::Linear | Signal::Pq | Signal::Hlg => {}
        Signal::Gamma(gamma) => written.extend(gamma.to_ne_bytes()),

        Signal::Parametric(curves) => {
            for number in curves.iter().flat_map(numbers_of) {
                written.extend(number.to_ne_bytes());
            }
        }

        Signal::Table(tables) => {
            for point in tables.iter().flatten() {
                written.extend(point.to_ne_bytes());
            }
        }
    }

    written
}

pub(super) fn read_back(written: &[u8]) -> Option<Colours> {
    let (&kind, mut rest) = written.split_first()?;

    let mut corner = || {
        Some(Chromaticity {
            x: f64::from_ne_bytes(taken(&mut rest)?),
            y: f64::from_ne_bytes(taken(&mut rest)?),
        })
    };

    let primaries = Primaries {
        red: corner()?,
        green: corner()?,
        blue: corner()?,
        white: corner()?,
    };

    let signal = match kind {
        SRGB => Signal::Srgb,
        LINEAR => Signal::Linear,
        GAMMA => Signal::Gamma(f64::from_ne_bytes(taken(&mut rest)?)),
        PQ => Signal::Pq,
        HLG => Signal::Hlg,

        PARAMETRIC => Signal::Parametric([
            parametric(&mut rest)?,
            parametric(&mut rest)?,
            parametric(&mut rest)?,
        ]),

        TABLE => Signal::Table([table(&mut rest)?, table(&mut rest)?, table(&mut rest)?]),
        _ => return None,
    };

    rest.is_empty().then_some(Colours { primaries, signal })
}

const fn kind_of(signal: Signal) -> u8 {
    match signal {
        Signal::Srgb => SRGB,
        Signal::Linear => LINEAR,
        Signal::Gamma(_) => GAMMA,
        Signal::Parametric(_) => PARAMETRIC,
        Signal::Table(_) => TABLE,
        Signal::Pq => PQ,
        Signal::Hlg => HLG,
    }
}

fn numbers_of(curve: &Parametric) -> [f32; 7] {
    let Parametric {
        gamma,
        scale,
        offset,
        slope,
        from,
        above,
        below,
    } = *curve;

    [gamma, scale, offset, slope, from, above, below]
}

fn parametric(rest: &mut &[u8]) -> Option<Parametric> {
    let mut numbers = [0.0; 7];

    for number in &mut numbers {
        *number = f32::from_ne_bytes(taken(rest)?);
    }

    let [gamma, scale, offset, slope, from, above, below] = numbers;

    Some(Parametric {
        gamma,
        scale,
        offset,
        slope,
        from,
        above,
        below,
    })
}

fn table(rest: &mut &[u8]) -> Option<[u16; TABLE_POINTS]> {
    let bytes: [u8; 2 * TABLE_POINTS] = taken(rest)?;

    Some(array::from_fn(|at| {
        u16::from_ne_bytes([bytes[2 * at], bytes[2 * at + 1]])
    }))
}

fn taken<const N: usize>(rest: &mut &[u8]) -> Option<[u8; N]> {
    let (taken, after) = rest.split_first_chunk()?;

    *rest = after;
    Some(*taken)
}

#[cfg(test)]
mod tests {
    use vde_color::{Colours, Parametric, Primaries, Signal, TABLE_POINTS};
    use vde_core::{Deep, Lit, Written};

    use super::{MOST_BYTES_OF_COLOURS, all_of, deep_in, lit_in, read_back, written};

    #[test]
    fn the_light_of_a_deep_picture_is_told_beside_its_colours_and_believed_only_if_it_can_be() {
        let deep = |signal, most_light| Deep {
            colours: Colours {
                primaries: Primaries::BT2020,
                signal,
            },
            most_light,
        };
        let told_back = |deep| deep_in(&all_of(&Written::InTenBits(deep)));

        for fine in [
            deep(Signal::Pq, 10_000.0 / 203.0),
            deep(Signal::Hlg, 1.0),
            deep(
                Signal::Table([std::array::from_fn(|at| at as u16 * 1000); 3]),
                1.0,
            ),
        ] {
            assert_eq!(told_back(fine), Some(fine));
            assert!(all_of(&Written::InTenBits(fine)).len() as u64 <= MOST_BYTES_OF_COLOURS);
        }

        for hostile in [
            deep(Signal::Pq, f64::NAN),
            deep(Signal::Pq, f64::INFINITY),
            deep(Signal::Pq, 0.0),
            deep(Signal::Pq, 1e9),
            deep(Signal::Gamma(-1.0), 1.0),
        ] {
            assert_eq!(told_back(hostile), None, "{hostile:?}");
        }

        assert_eq!(deep_in(&[]), None);
        assert_eq!(deep_in(&[0; 8]), None);
    }

    #[test]
    fn of_half_floats_their_corners_and_light_are_told_and_no_signal_but_light_itself() {
        let lit = |most_light| Lit {
            primaries: Primaries::DISPLAY_P3,
            most_light,
        };
        let told = |lit| all_of(&Written::InHalfFloats(lit));
        let in_pq = all_of(&Written::InTenBits(Deep {
            colours: Colours {
                primaries: Primaries::BT2020,
                signal: Signal::Pq,
            },
            most_light: 2.0,
        }));

        assert_eq!(lit_in(&told(lit(4.0))), Some(lit(4.0)));
        assert!(told(lit(4.0)).len() as u64 <= MOST_BYTES_OF_COLOURS);

        for hostile in [f64::NAN, f64::INFINITY, 0.5, 51.0] {
            assert_eq!(lit_in(&told(lit(hostile))), None, "{hostile}");
        }

        assert_eq!(lit_in(&in_pq), None);
        assert_eq!(lit_in(&[]), None);
    }

    #[test]
    fn colours_are_read_back_as_they_were_written_and_nothing_cut_or_longer_is() {
        let curve = Parametric {
            gamma: 2.4,
            scale: 0.9,
            offset: 0.1,
            slope: 0.08,
            from: 0.04,
            above: 0.0,
            below: 0.0,
        };

        for signal in [
            Signal::Srgb,
            Signal::Linear,
            Signal::Gamma(1.8),
            Signal::Parametric([curve; 3]),
            Signal::Table([[7; TABLE_POINTS]; 3]),
            Signal::Pq,
            Signal::Hlg,
        ] {
            let colours = Colours {
                primaries: Primaries::DISPLAY_P3,
                signal,
            };

            let mut told = written(&colours);

            assert!(told.len() as u64 <= MOST_BYTES_OF_COLOURS);
            assert_eq!(read_back(&told), Some(colours));
            assert_eq!(read_back(&told[..told.len() - 1]), None);

            told.push(0);

            assert_eq!(read_back(&told), None);
        }

        assert_eq!(read_back(&[]), None);
        assert_eq!(read_back(&[0xff; 65]), None);
    }
}
