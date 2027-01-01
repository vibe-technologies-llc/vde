use std::ops::Deref;

use vde_core::{Bytes, Lit, Picture, Pixels, Rect, Size, Written};

use crate::{bands::in_bands, read::Extent};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Right,
    Left,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Turn {
    pub(crate) swaps_sides: bool,
    mirrors_across: bool,
    mirrors_down: bool,
}

impl Side {
    #[must_use]
    pub fn applied<Held: Deref<Target = [u8]>>(self, pixels: &Pixels<Held>) -> Pixels {
        Turn::default().then(self).laid(pixels, &Written::default())
    }

    #[must_use]
    pub fn turned(self, picture: &Picture) -> Picture {
        let written = picture.written();
        let Pixels { size, bytes } = Turn::default().then(self).laid(picture, &written);

        Picture::written_in(
            Pixels {
                size,
                bytes: Bytes::from(bytes),
            },
            written,
        )
    }
}

impl Turn {
    pub(crate) const fn of(orientation: u32) -> Self {
        let (swaps_sides, mirrors_across, mirrors_down) = match orientation {
            2 => (false, true, false),
            3 => (false, true, true),
            4 => (false, false, true),
            5 => (true, false, false),
            6 => (true, false, true),
            7 => (true, true, true),
            8 => (true, true, false),
            _ => (false, false, false),
        };

        Self {
            swaps_sides,
            mirrors_across,
            mirrors_down,
        }
    }

    pub(crate) fn orientation(self) -> u16 {
        (1..=8)
            .find(|orientation| Self::of(u32::from(*orientation)) == self)
            .unwrap_or(1)
    }

    pub(crate) fn then(self, side: Side) -> Self {
        const TO_THE_RIGHT: [u32; 8] = [6, 7, 8, 5, 2, 3, 4, 1];

        let quarters = match side {
            Side::Right => 1,
            Side::Left => 3,
        };

        (0..quarters).fold(self, |turn, _| {
            Self::of(TO_THE_RIGHT[usize::from(turn.orientation() - 1)])
        })
    }

    pub(crate) fn mirrors(self) -> (bool, bool) {
        (self.mirrors_across, self.mirrors_down)
    }

    pub(crate) fn stored(self, seen: Rect, stored: Size) -> Rect {
        let across = (seen.origin.x, seen.right());
        let down = (seen.origin.y, seen.bottom());

        let (across, down) = if self.swaps_sides {
            (down, across)
        } else {
            (across, down)
        };
        let unmirrored = |(from, to): (i32, i32), is_mirrored: bool, length: i32| {
            if is_mirrored {
                (length - to, length - from)
            } else {
                (from, to)
            }
        };

        let (left, right) = unmirrored(across, self.mirrors_across, stored.width);
        let (top, bottom) = unmirrored(down, self.mirrors_down, stored.height);

        Rect::new(left, top, right - left, bottom - top)
    }

    pub(crate) fn seen(self, part: Rect, stored: Size) -> Rect {
        let back = match self.orientation() {
            6 => 8,
            8 => 6,
            kept => kept,
        };

        Self::of(back.into()).stored(part, self.size_of(stored))
    }

    pub(crate) fn size_of(self, size: Size) -> Size {
        if self.swaps_sides {
            Size {
                width: size.height,
                height: size.width,
            }
        } else {
            size
        }
    }

    pub(crate) fn applied(self, pixels: Pixels) -> Pixels {
        self.applied_to(pixels, &Written::default())
    }

    pub(crate) fn applied_to(self, pixels: Pixels, written: &Written) -> Pixels {
        if self == Self::default() {
            return pixels;
        }

        self.laid(&pixels, written)
    }

    fn laid<Held: Deref<Target = [u8]>>(self, pixels: &Pixels<Held>, written: &Written) -> Pixels {
        let extent = Extent::of(self.size_of(pixels.size), written);
        let mut bytes = vec![0; extent.length()];

        self.laid_into(pixels, &mut bytes, extent.bytes_of_one);

        Pixels {
            size: extent.size,
            bytes,
        }
    }

    pub(crate) fn laid_into<Held: Deref<Target = [u8]>>(
        self,
        pixels: &Pixels<Held>,
        into: &mut [u8],
        bytes_of_one: usize,
    ) {
        let wide = pixels.size.width as usize;

        if bytes_of_one == Lit::BYTES_OF_ONE {
            self.lay(
                pixels.bytes.as_chunks::<{ Lit::BYTES_OF_ONE }>().0,
                wide,
                into.as_chunks_mut().0,
            );
        } else {
            self.lay(
                pixels.bytes.as_chunks::<{ Pixels::BYTES_OF_ONE }>().0,
                wide,
                into.as_chunks_mut().0,
            );
        }
    }

    pub(crate) fn lay<const N: usize>(self, from: &[[u8; N]], wide: usize, into: &mut [[u8; N]]) {
        const BLOCK: usize = 64;

        if from.is_empty() || wide == 0 {
            return;
        }

        let tall = from.len() / wide;
        let row = if self.swaps_sides { tall } else { wide };

        let across_step = if self.mirrors_across { -1 } else { 1 };
        let down_step = if self.mirrors_down {
            -wide.cast_signed()
        } else {
            wide.cast_signed()
        };

        let (x_step, y_step) = if self.swaps_sides {
            (down_step, across_step)
        } else {
            (across_step, down_step)
        };
        let origin = if self.mirrors_across { wide - 1 } else { 0 }
            + if self.mirrors_down {
                (tall - 1) * wide
            } else {
                0
            };

        in_bands(into, row, |first, band| {
            for (block, rows) in band.chunks_mut(row * BLOCK).enumerate() {
                let top = first + block * BLOCK;

                for left in (0..row).step_by(BLOCK) {
                    let right = row.min(left + BLOCK);

                    for (line, into) in rows.chunks_mut(row).enumerate() {
                        let mut at = origin.cast_signed()
                            + (top + line).cast_signed() * y_step
                            + left.cast_signed() * x_step;

                        for pixel in &mut into[left..right] {
                            *pixel = from[at.cast_unsigned()];
                            at += x_step;
                        }
                    }
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use vde_core::{Pixels, Rect, Size};

    use super::{Side, Turn};

    fn numbered(width: i32, height: i32) -> Pixels {
        Pixels {
            size: Size { width, height },
            bytes: (1..=width * height)
                .flat_map(|number| number.to_le_bytes())
                .collect(),
        }
    }

    #[test]
    fn each_orientation_a_camera_writes_stands_the_picture_up() {
        let stored = numbered(3, 2);
        let seen = |orientation| {
            let turned = Turn::of(orientation).applied(stored.clone());
            let numbers: Vec<u8> = turned.bytes.iter().copied().step_by(4).collect();

            (turned.size.width, numbers)
        };

        assert_eq!(seen(0), (3, vec![1, 2, 3, 4, 5, 6]));
        assert_eq!(seen(1), (3, vec![1, 2, 3, 4, 5, 6]));
        assert_eq!(seen(2), (3, vec![3, 2, 1, 6, 5, 4]));
        assert_eq!(seen(3), (3, vec![6, 5, 4, 3, 2, 1]));
        assert_eq!(seen(4), (3, vec![4, 5, 6, 1, 2, 3]));
        assert_eq!(seen(5), (2, vec![1, 4, 2, 5, 3, 6]));
        assert_eq!(seen(6), (2, vec![4, 1, 5, 2, 6, 3]));
        assert_eq!(seen(7), (2, vec![6, 3, 5, 2, 4, 1]));
        assert_eq!(seen(8), (2, vec![3, 6, 2, 5, 1, 4]));
        assert_eq!(seen(9), (3, vec![1, 2, 3, 4, 5, 6]));
    }

    #[test]
    fn a_part_that_is_seen_is_found_where_it_is_stored() {
        let stored = numbered(7, 5);
        let part = Rect::new(1, 2, 3, 2);

        for orientation in 1..=8 {
            let turn = Turn::of(orientation);

            let seen = turn.applied(stored.clone()).cut(part);
            let found = turn.applied(stored.cut(turn.stored(part, stored.size)));

            assert_eq!(found, seen, "{orientation}");
        }
    }

    #[test]
    fn a_picture_of_many_blocks_is_turned_pixel_for_pixel() {
        let (width, height) = (1031, 1029);

        let stored = numbered(width, height);
        let number_at = |pixels: &Pixels, x: i32, y: i32| {
            let at = (y * pixels.size.width + x) as usize * 4;

            i32::from_le_bytes(pixels.bytes[at..at + 4].try_into().unwrap())
        };

        let right = Turn::of(6).applied(stored.clone());
        let across = Turn::of(7).applied(stored.clone());
        let upside_down = Turn::of(3).applied(stored.clone());

        for (x, y) in (0..height).flat_map(|y| (0..width).map(move |x| (x, y))) {
            let number = number_at(&stored, x, y);

            assert_eq!(number_at(&right, height - 1 - y, x), number);
            assert_eq!(
                number_at(&across, height - 1 - y, width - 1 - x),
                number,
                "{x} {y}"
            );
            assert_eq!(
                number_at(&upside_down, width - 1 - x, height - 1 - y),
                number
            );
        }
    }

    #[test]
    fn turning_what_is_seen_is_the_same_as_composing_the_orientation() {
        let stored = numbered(5, 3);
        let quarter = |side| match side {
            Side::Right => Turn::of(6),
            Side::Left => Turn::of(8),
        };

        for orientation in 1..=8 {
            for side in [Side::Right, Side::Left] {
                let turn = Turn::of(orientation);

                let seen = quarter(side).applied(turn.applied(stored.clone()));
                let composed = turn.then(side).applied(stored.clone());

                assert_eq!(composed, seen, "{orientation} {side:?}");
            }

            let turn = Turn::of(orientation);

            assert_eq!(u32::from(turn.orientation()), orientation);
            assert_eq!(turn.then(Side::Left).then(Side::Right), turn);
        }
    }
}
