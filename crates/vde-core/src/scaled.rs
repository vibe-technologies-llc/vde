use std::{collections::VecDeque, ops::Deref, sync::LazyLock};

use crate::{Pixels, Size};

const STEPS: usize = 4096;
const GAMMA_OF_A_REFERENCE_DISPLAY: f32 = 2.2;

static INTO_LIGHT: LazyLock<[f32; 256]> = LazyLock::new(|| {
    std::array::from_fn(|value| (value as f32 / 255.0).powf(GAMMA_OF_A_REFERENCE_DISPLAY))
});
static FROM_THE_ROOT_OF_LIGHT: LazyLock<Vec<u8>> = LazyLock::new(|| {
    (0..=STEPS)
        .map(|step| {
            let root = step as f32 / STEPS as f32;
            let value = root.powf(2.0 / GAMMA_OF_A_REFERENCE_DISPLAY);

            (value * 255.0).round() as u8
        })
        .collect()
});

type Light = [f32; 4];

struct Share {
    first: usize,
    weights: Vec<f32>,
}

pub fn scaled<Held: Deref<Target = [u8]>>(pixels: &Pixels<Held>, to: Size) -> Pixels {
    if to == pixels.size {
        return pixels.copied();
    }

    of_a_part(
        pixels,
        (0.0, 0.0),
        (f64::from(pixels.size.width), f64::from(pixels.size.height)),
        to,
    )
}

pub fn covering<Held: Deref<Target = [u8]>>(pixels: &Pixels<Held>, to: Size) -> Pixels {
    let (width, height) = (f64::from(pixels.size.width), f64::from(pixels.size.height));

    let scale = (f64::from(to.width) / width).max(f64::from(to.height) / height);
    let seen = (f64::from(to.width) / scale, f64::from(to.height) / scale);
    let from = ((width - seen.0) / 2.0, (height - seen.1) / 2.0);

    of_a_part(pixels, from, seen, to)
}

pub fn with_round_corners(mut pixels: Pixels, corner: f32) -> Pixels {
    let Size { width, height } = pixels.size;

    let (each, _) = pixels.bytes.as_chunks_mut::<{ Pixels::BYTES_OF_ONE }>();

    for (at, pixel) in each.iter_mut().enumerate() {
        let aside = |at: i32, length: i32| {
            (corner - (at as f32 + 0.5))
                .max(at as f32 + 0.5 - (length as f32 - corner))
                .max(0.0)
        };
        let away = aside(at as i32 % width, width).hypot(aside(at as i32 / width, height));
        let covered = (corner + 0.5 - away).clamp(0.0, 1.0);

        for part in pixel {
            *part = (f32::from(*part) * covered).round() as u8;
        }
    }

    pixels
}

pub fn fitting<Held: Deref<Target = [u8]>>(pixels: &Pixels<Held>, to: Size) -> Pixels {
    if to.width <= 0 || to.height <= 0 || pixels.size.width <= 0 || pixels.size.height <= 0 {
        return Pixels::clear(to);
    }

    let (width, height) = (f64::from(pixels.size.width), f64::from(pixels.size.height));

    let scale = (f64::from(to.width) / width).min(f64::from(to.height) / height);
    let inner = Size {
        width: ((width * scale).round() as i32).clamp(1, to.width),
        height: ((height * scale).round() as i32).clamp(1, to.height),
    };
    let fit = scaled(pixels, inner);

    if inner == to {
        return fit;
    }

    centred(&fit, to)
}

pub fn centred<Held: Deref<Target = [u8]>>(pixels: &Pixels<Held>, to: Size) -> Pixels {
    let mut made = Pixels::clear(to);

    if to.width <= 0 || to.height <= 0 || pixels.size.width <= 0 || pixels.size.height <= 0 {
        return made;
    }

    let dx = (to.width - pixels.size.width) / 2;
    let dy = (to.height - pixels.size.height) / 2;
    let src_x = (-dx).max(0) as usize;
    let src_y = (-dy).max(0) as usize;
    let dst_x = dx.max(0) as usize;
    let dst_y = dy.max(0) as usize;

    let copy_w = (pixels.size.width - src_x as i32)
        .min(to.width - dst_x as i32)
        .max(0) as usize;
    let copy_h = (pixels.size.height - src_y as i32)
        .min(to.height - dst_y as i32)
        .max(0) as usize;
    let src_row = pixels.size.width as usize * Pixels::BYTES_OF_ONE;
    let dst_row = to.width as usize * Pixels::BYTES_OF_ONE;
    let bytes_w = copy_w * Pixels::BYTES_OF_ONE;

    for row in 0..copy_h {
        let from = (src_y + row) * src_row + src_x * Pixels::BYTES_OF_ONE;
        let into = (dst_y + row) * dst_row + dst_x * Pixels::BYTES_OF_ONE;

        made.bytes[into..into + bytes_w].copy_from_slice(&pixels.bytes[from..from + bytes_w]);
    }

    made
}

pub fn tiled<Held: Deref<Target = [u8]>>(pixels: &Pixels<Held>, to: Size) -> Pixels {
    let mut made = Pixels::clear(to);

    if to.width <= 0 || to.height <= 0 || pixels.size.width <= 0 || pixels.size.height <= 0 {
        return made;
    }

    let src_w = pixels.size.width as usize;
    let src_h = pixels.size.height as usize;
    let dst_w = to.width as usize;
    let dst_h = to.height as usize;
    let src_row = src_w * Pixels::BYTES_OF_ONE;
    let dst_row = dst_w * Pixels::BYTES_OF_ONE;

    for y in 0..dst_h {
        let sy = y % src_h;
        let src = &pixels.bytes[sy * src_row..(sy + 1) * src_row];
        let dst = &mut made.bytes[y * dst_row..(y + 1) * dst_row];
        let mut x = 0;

        while x < dst_w {
            let chunk = src_w.min(dst_w - x) * Pixels::BYTES_OF_ONE;
            let into = x * Pixels::BYTES_OF_ONE;

            dst[into..into + chunk].copy_from_slice(&src[..chunk]);
            x += src_w;
        }
    }

    made
}

fn of_a_part<Held: Deref<Target = [u8]>>(
    pixels: &Pixels<Held>,
    from: (f64, f64),
    seen: (f64, f64),
    to: Size,
) -> Pixels {
    let across = shares(from.0, seen.0, pixels.size.width, to.width);
    let down = shares(from.1, seen.1, pixels.size.height, to.height);

    let mut made = Pixels::clear(to);
    let row_of_one = pixels.size.width as usize * Pixels::BYTES_OF_ONE;
    let row_of_the_other = to.width as usize * Pixels::BYTES_OF_ONE;

    if row_of_one == 0 || row_of_the_other == 0 {
        return made;
    }

    let mut rows: VecDeque<Vec<Light>> = VecDeque::new();
    let mut first = 0;

    for (share, made) in down
        .iter()
        .zip(made.bytes.chunks_exact_mut(row_of_the_other))
    {
        while first < share.first && !rows.is_empty() {
            rows.pop_front();
            first += 1;
        }

        if rows.is_empty() {
            first = share.first;
        }

        while rows.len() < share.weights.len() {
            let row = &pixels.bytes[(first + rows.len()) * row_of_one..][..row_of_one];

            rows.push_back(narrowed(row, &across));
        }

        for (at, pixel) in made.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let mut light = Light::default();

            for (row, weight) in rows.iter().zip(&share.weights) {
                for (sum, part) in light.iter_mut().zip(row[at]) {
                    *sum += part * weight;
                }
            }

            *pixel = shown(light);
        }
    }

    made
}

fn shares(from: f64, seen: f64, length: i32, to: i32) -> Vec<Share> {
    let step = seen / f64::from(to.max(1));
    let reach = step.max(1.0);
    let last = f64::from(length - 1);

    (0..to)
        .map(|place| {
            let middle = from + (f64::from(place) + 0.5) * step - 0.5;
            let first = (middle - reach).ceil().clamp(0.0, last);

            let end = (middle + reach).floor().clamp(first, last);

            let mut weights: Vec<f32> = (first as usize..=end as usize)
                .map(|at| (1.0 - (at as f64 - middle).abs() / reach).max(0.0) as f32)
                .collect();

            let whole: f32 = weights.iter().sum();

            if whole > 0.0 {
                weights.iter_mut().for_each(|weight| *weight /= whole);
            } else {
                let share = 1.0 / weights.len() as f32;

                weights.fill(share);
            }

            Share {
                first: first as usize,
                weights,
            }
        })
        .collect()
}

fn narrowed(row: &[u8], across: &[Share]) -> Vec<Light> {
    let row: Vec<Light> = row.as_chunks().0.iter().map(lit).collect();

    across
        .iter()
        .map(|share| {
            let mut light = Light::default();

            for (pixel, weight) in row[share.first..].iter().zip(&share.weights) {
                for (sum, part) in light.iter_mut().zip(pixel) {
                    *sum += part * weight;
                }
            }

            light
        })
        .collect()
}

fn lit(pixel: &[u8; 4]) -> Light {
    let [blue, green, red, alpha] = *pixel;

    if alpha == 0 {
        return Light::default();
    }

    let share = f32::from(alpha) / 255.0;
    let light = |part: u8| {
        let whole = if alpha == u8::MAX {
            part
        } else {
            (u32::from(part) * 255 / u32::from(alpha)).min(255) as u8
        };

        INTO_LIGHT[usize::from(whole)] * share
    };

    [light(blue), light(green), light(red), share]
}

fn shown([blue, green, red, alpha]: Light) -> [u8; 4] {
    if alpha <= 0.0 {
        return [0; 4];
    }

    let value = |light: f32| {
        let step = (light / alpha).clamp(0.0, 1.0).sqrt() * STEPS as f32;

        (f32::from(FROM_THE_ROOT_OF_LIGHT[step.round() as usize]) * alpha).round() as u8
    };

    [
        value(blue),
        value(green),
        value(red),
        (alpha * 255.0).round() as u8,
    ]
}

#[cfg(test)]
mod tests {
    use super::{centred, covering, fitting, scaled, tiled};
    use crate::{Pixels, Size};

    const WHITE: [u8; 4] = [255; 4];
    const BLACK: [u8; 4] = [0, 0, 0, 255];

    fn size(width: i32, height: i32) -> Size {
        Size { width, height }
    }

    fn pixels(width: i32, all: &[[u8; 4]]) -> Pixels {
        Pixels {
            size: size(width, all.len() as i32 / width),
            bytes: all.concat(),
        }
    }

    #[test]
    fn colours_are_mixed_as_light_and_not_as_numbers() {
        let checked: Vec<[u8; 4]> = (0..64)
            .map(|at| if (at + at / 8) % 2 == 0 { WHITE } else { BLACK })
            .collect();
        let small = scaled(&pixels(8, &checked), size(2, 2));

        for pixel in small.bytes.chunks(4) {
            assert!(pixel[0].abs_diff(186) <= 3, "{pixel:?}");
            assert_eq!(pixel[3], 255);
        }
    }

    #[test]
    fn one_colour_stays_the_same_at_every_size() {
        let same = pixels(5, &[[10, 90, 200, 255]; 15]);

        for to in [size(1, 1), size(3, 7), size(5, 3), size(40, 2)] {
            let made = scaled(&same, to);

            assert_eq!(made.size, to);
            assert!(
                made.bytes.chunks(4).all(|pixel| pixel
                    .iter()
                    .zip([10, 90, 200, 255])
                    .all(|(a, b)| a.abs_diff(b) <= 1)),
                "{to:?}"
            );
        }
    }

    #[test]
    fn every_grey_stays_the_very_same_when_it_is_made_smaller() {
        for grey in 0..=u8::MAX {
            let same = pixels(4, &[[grey, grey, grey, 255]; 16]);

            assert_eq!(scaled(&same, size(1, 1)).bytes, [grey, grey, grey, 255]);
        }
    }

    #[test]
    fn a_picture_that_covers_loses_its_sides_and_keeps_its_middle() {
        let wide = pixels(4, &[BLACK, WHITE, WHITE, BLACK]);
        let made = covering(&wide, size(2, 1));
        let square = covering(&wide, size(1, 1));

        assert_eq!(made.size, size(2, 1));
        assert!(square.bytes[0] > 250, "{:?}", square.bytes);
    }

    #[test]
    fn what_is_clear_adds_no_colour_to_what_is_beside_it() {
        let half = pixels(2, &[[0, 0, 255, 255], [0, 0, 0, 0]]);
        let made = scaled(&half, size(1, 1));

        assert_eq!(made.bytes, [0, 0, 128, 128]);
    }

    #[test]
    fn a_picture_that_is_fitted_keeps_its_shape_with_clear_bars() {
        let wide = pixels(4, &[WHITE; 8]);
        let made = fitting(&wide, size(4, 4));
        let at = |x: usize, y: usize| &made.bytes[(y * 4 + x) * 4..][..4];

        assert_eq!(made.size, size(4, 4));
        assert_eq!(at(0, 0), [0, 0, 0, 0]);
        assert_eq!(at(0, 1), WHITE);
        assert_eq!(at(3, 2), WHITE);
        assert_eq!(at(0, 3), [0, 0, 0, 0]);
    }

    #[test]
    fn a_picture_that_is_centred_keeps_its_size_or_crops_symmetrically() {
        let small = pixels(2, &[WHITE; 4]);
        let in_large = centred(&small, size(4, 4));

        fn at(img: &Pixels, x: usize, y: usize) -> &[u8] {
            &img.bytes[(y * img.size.width as usize + x) * 4..][..4]
        }

        assert_eq!(at(&in_large, 0, 0), [0, 0, 0, 0]);
        assert_eq!(at(&in_large, 1, 1), WHITE);
        assert_eq!(at(&in_large, 2, 2), WHITE);
        assert_eq!(at(&in_large, 3, 3), [0, 0, 0, 0]);

        let large = pixels(
            4,
            &[
                BLACK, BLACK, BLACK, BLACK, BLACK, WHITE, WHITE, BLACK, BLACK, WHITE, WHITE, BLACK,
                BLACK, BLACK, BLACK, BLACK,
            ],
        );
        let in_small = centred(&large, size(2, 2));

        assert_eq!(in_small.bytes, [WHITE; 4].concat());
    }

    #[test]
    fn a_picture_that_is_tiled_repeats_across_the_whole_area() {
        let tile = pixels(2, &[WHITE, BLACK, BLACK, WHITE]);
        let made = tiled(&tile, size(5, 3));

        for y in 0..3 {
            for x in 0..5 {
                let pixel = &made.bytes[(y * 5 + x) * 4..][..4];
                let expected = if (x + y) % 2 == 0 { WHITE } else { BLACK };

                assert_eq!(pixel, expected, "{x}, {y}");
            }
        }
    }
}
