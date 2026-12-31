use std::iter;

use vde_core::{Bytes, Picture, Pixels, Size, Written};

use crate::{deep::Halver, read::length_of};

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Layout {
    sizes: Vec<Size>,
    pub(crate) left_out: usize,
}

impl Layout {
    pub(crate) fn of(size: Size, apart: i32, is_moving: bool) -> Self {
        const SHORT_ENOUGH: i32 = 256;

        let longest = |size: &Size| size.width.max(size.height);
        let halved = |size: &Size| Size {
            width: (size.width + 1) / 2,
            height: (size.height + 1) / 2,
        };

        let sizes: Vec<Size> = iter::successors(Some(size), |size| {
            (longest(size) > SHORT_ENOUGH).then(|| halved(size))
        })
        .collect();
        let left_out = sizes
            .iter()
            .take_while(|size| !is_moving && longest(size) >= apart)
            .count()
            .min(sizes.len() - 1);

        Self { sizes, left_out }
    }

    pub(crate) fn large_length(&self) -> usize {
        self.sizes[..self.left_out]
            .iter()
            .copied()
            .map(length_of)
            .sum()
    }

    pub(crate) fn kept_length(&self) -> usize {
        self.sizes[self.left_out..]
            .iter()
            .copied()
            .map(length_of)
            .sum()
    }

    pub(crate) fn halve_through(&self, large: &mut [u8], kept: &mut [u8], written: Written) {
        let (large_sizes, kept_sizes) = self.sizes.split_at(self.left_out);
        let mut levels: Vec<&mut [u8]> = Vec::with_capacity(self.sizes.len());

        for (mut room, sizes) in [(large, large_sizes), (kept, kept_sizes)] {
            for size in sizes {
                let (level, rest) = std::mem::take(&mut room).split_at_mut(length_of(*size));

                levels.push(level);
                room = rest;
            }
        }

        let halver = match written {
            Written::InTenBits(deep) if levels.len() > 1 => Some(Halver::of(&deep.colours)),
            _ => None,
        };

        for below in 1..levels.len() {
            let (above, rest) = levels.split_at_mut(below);
            let source = Pixels {
                size: self.sizes[below - 1],
                bytes: &*above[below - 1],
            };

            match &halver {
                Some(halver) => halver.halve(&source, rest[0]),
                None => source.halved_into(rest[0]),
            }
        }
    }

    pub(crate) fn large_in(&self, room: &Bytes, written: Written) -> Option<Vec<Picture>> {
        cut_into(&self.sizes[..self.left_out], room, written)
    }

    pub(crate) fn kept_in(&self, room: &Bytes, written: Written) -> Option<Vec<Picture>> {
        cut_into(&self.sizes[self.left_out..], room, written)
    }
}

pub fn halvings(pixels: Pixels) -> Vec<Picture> {
    let layout = Layout::of(pixels.size, i32::MAX, false);
    let mut room = pixels.bytes;

    room.resize(layout.kept_length(), 0);
    layout.halve_through(&mut [], &mut room, Written::default());

    layout
        .kept_in(&Bytes::from(room), Written::default())
        .unwrap_or_default()
}

fn cut_into(sizes: &[Size], room: &Bytes, written: Written) -> Option<Vec<Picture>> {
    let mut start = 0;

    sizes
        .iter()
        .map(|size| {
            let part = start..start + length_of(*size);

            start = part.end;

            let pixels = Pixels {
                size: *size,
                bytes: room.part(part)?,
            };

            Some(Picture::written_in(pixels, written))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use vde_core::{Pixels, Size, Written};

    use super::{Layout, halvings};

    #[test]
    fn every_level_is_half_of_the_one_above_and_the_large_ones_lie_apart() {
        let size = Size {
            width: 1201,
            height: 700,
        };
        let pixels: Pixels = Pixels {
            size,
            bytes: (0..size.width * size.height * 4)
                .map(|place| (place % 251) as u8)
                .collect(),
        };
        let layout = Layout::of(size, 600, false);

        let mut large = pixels.bytes.clone();
        let mut kept = vec![0; layout.kept_length()];

        large.resize(layout.large_length(), 0);
        layout.halve_through(&mut large, &mut kept, Written::default());

        let levels = halvings(pixels.clone());
        let joined: Vec<u8> = levels
            .iter()
            .flat_map(|level| level.bytes.to_vec())
            .collect();

        assert_eq!(layout.left_out, 2);
        assert_eq!(levels.len(), 4);
        assert_eq!(levels[1].bytes[..], pixels.halved().bytes[..]);
        assert_eq!([large, kept].concat(), joined);
        assert_eq!(Layout::of(size, 600, true).left_out, 0);
        assert_eq!(Layout::of(size, 1, false).left_out, 3);
    }
}
