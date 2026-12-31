use vde_core::{Pixels, Size};
use vde_picture::decoded;
use vde_stream::{Form, Packing, Tint};

const LARGEST_SIDE: i32 = 8192;

#[derive(Clone, Copy)]
struct Mix {
    black: i32,
    luma: i32,
    red_of_v: i32,
    green_of_u: i32,
    green_of_v: i32,
    blue_of_u: i32,
}

impl Mix {
    const fn of(tint: Tint) -> Self {
        let (black, luma) = if tint.is_full_range {
            (0, 256)
        } else {
            (16, 298)
        };
        let [red_of_v, green_of_u, green_of_v, blue_of_u] =
            match (tint.is_full_range, tint.is_bt709) {
                (false, false) => [409, 100, 208, 516],
                (false, true) => [459, 55, 136, 541],
                (true, false) => [359, 88, 183, 454],
                (true, true) => [403, 48, 120, 475],
            };

        Self {
            black,
            luma,
            red_of_v,
            green_of_u,
            green_of_v,
            blue_of_u,
        }
    }

    #[inline]
    fn lay(self, into: &mut [u8], luma: u8, u: u8, v: u8) {
        const HALF: i32 = 128;

        let y = (i32::from(luma) - self.black) * self.luma + HALF;
        let (u, v) = (i32::from(u) - 128, i32::from(v) - 128);
        let part = |sum: i32| (sum >> 8).clamp(0, 255) as u8;

        into.copy_from_slice(&[
            part(y + self.blue_of_u * u),
            part(y - self.green_of_u * u - self.green_of_v * v),
            part(y + self.red_of_v * v),
            u8::MAX,
        ]);
    }
}

pub fn developed(form: Form, stride: u32, bytes: &[u8], is_mirrored: bool) -> Option<Pixels> {
    let size = form.mode.size;

    if size.width < 2 || size.height < 2 || size.width.max(size.height) > LARGEST_SIDE {
        return None;
    }

    let mut pixels = match form.mode.packing {
        Packing::Yuy2 => of_yuy2(size, stride as usize, bytes, Mix::of(form.tint))?,
        Packing::Nv12 => of_nv12(size, stride as usize, bytes, Mix::of(form.tint))?,
        Packing::Mjpeg => decoded(bytes, 0)
            .ok()
            .filter(|pixels| pixels.size == size)?,
    };

    if is_mirrored {
        mirror(&mut pixels);
    }

    Some(pixels)
}

pub fn mirror(pixels: &mut Pixels) {
    let width = pixels.size.width.max(0) as usize * Pixels::BYTES_OF_ONE;

    if width == 0 {
        return;
    }

    for row in pixels.bytes.chunks_exact_mut(width) {
        row.as_chunks_mut::<{ Pixels::BYTES_OF_ONE }>().0.reverse();
    }
}

fn room_of(size: Size) -> Pixels {
    let bytes = size.width as usize * size.height as usize * Pixels::BYTES_OF_ONE;

    Pixels {
        size,
        bytes: vec![0; bytes],
    }
}

fn of_yuy2(size: Size, stride: usize, bytes: &[u8], mix: Mix) -> Option<Pixels> {
    let (width, height) = (size.width as usize, size.height as usize);
    let row = width / 2 * 4;
    let stride = stride.max(row);

    if bytes.len() < stride * (height - 1) + row {
        return None;
    }

    let mut pixels = room_of(size);

    for (into, from) in pixels
        .bytes
        .chunks_exact_mut(width * Pixels::BYTES_OF_ONE)
        .zip(bytes.chunks(stride))
    {
        for (two, &[first, u, second, v]) in into
            .as_chunks_mut::<{ 2 * Pixels::BYTES_OF_ONE }>()
            .0
            .iter_mut()
            .zip(from.as_chunks::<4>().0)
        {
            let (left, right) = two.split_at_mut(Pixels::BYTES_OF_ONE);

            mix.lay(left, first, u, v);
            mix.lay(right, second, u, v);
        }
    }

    Some(pixels)
}

fn of_nv12(size: Size, stride: usize, bytes: &[u8], mix: Mix) -> Option<Pixels> {
    let (width, height) = (size.width as usize, size.height as usize);
    let across = width.next_multiple_of(2);
    let stride = stride.max(across);

    let colour_at = stride * height;

    if bytes.len() < colour_at + stride * (height.div_ceil(2) - 1) + across {
        return None;
    }

    let mut pixels = room_of(size);

    for (down, into) in pixels
        .bytes
        .chunks_exact_mut(width * Pixels::BYTES_OF_ONE)
        .enumerate()
    {
        let luma = &bytes[down * stride..][..width];
        let colour = &bytes[colour_at + down / 2 * stride..][..across];

        for (along, pixel) in into
            .as_chunks_mut::<{ Pixels::BYTES_OF_ONE }>()
            .0
            .iter_mut()
            .enumerate()
        {
            let pair = along / 2 * 2;

            mix.lay(pixel, luma[along], colour[pair], colour[pair + 1]);
        }
    }

    Some(pixels)
}

#[cfg(test)]
mod tests {
    use jpeg_encoder::{ColorType, Encoder};
    use vde_core::{Pixels, Size};
    use vde_stream::{Form, Mode, Packing, Rate, Tint};

    use super::{developed, mirror};

    const SIZE: Size = Size {
        width: 4,
        height: 2,
    };
    const FULL: Tint = Tint {
        is_full_range: true,
        is_bt709: false,
    };

    fn form(packing: Packing, size: Size, tint: Tint) -> Form {
        Form {
            mode: Mode {
                packing,
                size,
                rate: Rate {
                    count: 30,
                    seconds: 1,
                },
            },
            tint,
        }
    }

    fn pixel(pixels: &Pixels, x: usize, y: usize) -> [u8; 3] {
        let at = (y * pixels.size.width as usize + x) * 4;

        [pixels.bytes[at + 2], pixels.bytes[at + 1], pixels.bytes[at]]
    }

    fn is_near(found: [u8; 3], wanted: [u8; 3]) -> bool {
        found
            .iter()
            .zip(wanted)
            .all(|(found, wanted)| found.abs_diff(wanted) <= 4)
    }

    #[test]
    fn what_a_camera_packs_as_yuy2_is_shown_in_its_colours_and_mirrored_when_asked() {
        let row = [76, 85, 76, 255, 255, 128, 0, 128];
        let bytes = [row, row].concat();
        let form = form(Packing::Yuy2, SIZE, FULL);

        let seen = developed(form, 8, &bytes, false).unwrap();
        let mirrored = developed(form, 0, &bytes, true).unwrap();

        assert!(is_near(pixel(&seen, 0, 0), [255, 0, 0]));
        assert!(is_near(pixel(&seen, 2, 1), [255, 255, 255]));
        assert!(is_near(pixel(&seen, 3, 1), [0, 0, 0]));
        assert!(is_near(pixel(&mirrored, 3, 0), [255, 0, 0]));
        assert!(is_near(pixel(&mirrored, 0, 1), [0, 0, 0]));
    }

    #[test]
    fn a_limited_range_is_stretched_to_the_whole_one() {
        let bytes = [235, 128, 16, 128].repeat(4);
        let seen = developed(form(Packing::Yuy2, SIZE, Tint::default()), 8, &bytes, false).unwrap();

        assert!(is_near(pixel(&seen, 0, 0), [255, 255, 255]));
        assert!(is_near(pixel(&seen, 1, 0), [0, 0, 0]));
    }

    #[test]
    fn what_a_camera_packs_as_nv12_takes_its_colour_from_the_plane_after_the_light() {
        let luma = [76, 76, 150, 150, 76, 76, 150, 150];
        let colour = [85, 255, 44, 21];

        let bytes = [&luma[..], &colour].concat();
        let seen = developed(form(Packing::Nv12, SIZE, FULL), 4, &bytes, false).unwrap();

        assert!(is_near(pixel(&seen, 0, 1), [255, 0, 0]));
        assert!(is_near(pixel(&seen, 3, 0), [0, 255, 0]));
    }

    #[test]
    fn a_picture_packed_as_jpeg_is_taken_out_of_it() {
        let size = Size {
            width: 16,
            height: 8,
        };
        let mut jpeg = Vec::new();

        Encoder::new(&mut jpeg, 100)
            .encode(&[0, 0, 255].repeat(128), 16, 8, ColorType::Rgb)
            .unwrap();

        let seen = developed(form(Packing::Mjpeg, size, Tint::default()), 0, &jpeg, false).unwrap();

        assert!(is_near(pixel(&seen, 5, 5), [0, 0, 255]));
        assert!(developed(form(Packing::Mjpeg, SIZE, FULL), 0, &jpeg, false).is_none());
    }

    #[test]
    fn a_picture_that_is_cut_short_is_left_out() {
        for (packing, length) in [
            (Packing::Yuy2, 15),
            (Packing::Nv12, 11),
            (Packing::Mjpeg, 64),
        ] {
            let bytes = vec![7; length];

            assert!(developed(form(packing, SIZE, FULL), 0, &bytes, false).is_none());
        }
    }

    #[test]
    fn mirrored_twice_a_picture_is_itself_again() {
        let mut pixels = Pixels {
            size: SIZE,
            bytes: (0..32).collect(),
        };

        let before = pixels.clone();

        mirror(&mut pixels);

        assert_eq!(pixels.bytes[..4], before.bytes[12..16]);

        mirror(&mut pixels);

        assert_eq!(pixels, before);
    }
}
