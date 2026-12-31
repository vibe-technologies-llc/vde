use vde_core::Pixels;

pub(crate) fn in_a_circle(mut pixels: Pixels) -> Pixels {
    let (width, height) = (
        pixels.size.width.max(1) as f32,
        pixels.size.height.max(1) as f32,
    );

    let radius = width.min(height) / 2.0;
    let across = pixels.size.width.max(1) as usize;

    for (place, pixel) in pixels
        .bytes
        .as_chunks_mut::<{ Pixels::BYTES_OF_ONE }>()
        .0
        .iter_mut()
        .enumerate()
    {
        let x = (place % across) as f32 + 0.5 - width / 2.0;
        let y = (place / across) as f32 + 0.5 - height / 2.0;

        let inside = (radius - x.hypot(y) + 0.5).clamp(0.0, 1.0);

        for part in pixel {
            *part = (f32::from(*part) * inside).round() as u8;
        }
    }

    pixels
}

#[cfg(test)]
mod tests {
    use vde_core::{Pixels, Size};

    use super::in_a_circle;

    #[test]
    fn a_face_is_whole_in_the_middle_and_gone_at_the_corners() {
        const SIDE: usize = 32;

        let mut square = Pixels::clear(Size {
            width: SIDE as i32,
            height: SIDE as i32,
        });

        square.bytes.fill(200);

        let round = in_a_circle(square);
        let at = |x: usize, y: usize| round.bytes[(y * SIDE + x) * Pixels::BYTES_OF_ONE];

        assert_eq!(at(16, 16), 200);
        assert_eq!(at(16, 1), 200);
        assert_eq!(at(0, 0), 0);
        assert_eq!(at(31, 31), 0);
    }
}
