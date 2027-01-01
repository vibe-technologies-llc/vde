use vde_core::{Pixels, Point, Rect};

pub fn laid_over(picture: &Pixels, pointer: &Pixels, origin: Point) -> Pixels {
    let mut laid = picture.copied();

    let area = Rect {
        origin,
        size: pointer.size,
    };
    let whole = Rect::new(0, 0, picture.size.width, picture.size.height);

    let Some(part) = area.shared_with(&whole) else {
        return laid;
    };
    let at = |of: Rect, x: i32, y: i32| {
        ((y - of.origin.y) as usize * of.size.width as usize + (x - of.origin.x) as usize)
            * Pixels::BYTES_OF_ONE
    };

    for y in part.origin.y..part.bottom() {
        for x in part.origin.x..part.right() {
            let from = at(area, x, y);
            let onto = at(whole, x, y);
            let dot = &pointer.bytes[from..from + Pixels::BYTES_OF_ONE];
            let left = u32::from(u8::MAX - dot[3]);

            for (held, ink) in laid.bytes[onto..onto + Pixels::BYTES_OF_ONE]
                .iter_mut()
                .zip(dot)
            {
                *held = (u32::from(*ink) + (u32::from(*held) * left + 127) / 255).min(255) as u8;
            }
        }
    }

    laid
}

#[cfg(test)]
mod tests {
    use vde_core::{Pixels, Point, Size};

    use super::laid_over;

    fn filled(side: i32, dot: [u8; 4]) -> Pixels {
        let size = Size {
            width: side,
            height: side,
        };

        Pixels {
            size,
            bytes: dot.repeat((side * side) as usize),
        }
    }

    #[test]
    fn the_pointer_lies_over_the_picture_where_it_was_and_is_cut_at_the_edge() {
        let picture = filled(4, [100, 100, 100, 255]);
        let pointer = filled(2, [127, 0, 0, 127]);

        let laid = laid_over(&picture, &pointer, Point { x: 3, y: -1 });
        let dot = |x: usize, y: usize| &laid.bytes[(y * 4 + x) * 4..][..4];

        assert_eq!(dot(3, 0), [177, 50, 50, 255]);
        assert_eq!(dot(2, 0), [100, 100, 100, 255]);
        assert_eq!(dot(3, 1), [100, 100, 100, 255]);
    }
}
