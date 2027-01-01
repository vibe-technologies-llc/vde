use std::iter;

use vde_core::{Bytes, Picture, Pixels, Size, Written};

use crate::{bands::in_bands, deep::Halver, lit, read::Extent};

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Layout {
    sizes: Vec<Size>,
    bytes_of_one: usize,
    pub(crate) left_out: usize,
}

impl Layout {
    pub(crate) fn of(extent: Extent, apart: i32, is_moving: bool) -> Self {
        const SHORT_ENOUGH: i32 = 256;

        let longest = |size: &Size| size.width.max(size.height);
        let halved = |size: &Size| Size {
            width: (size.width + 1) / 2,
            height: (size.height + 1) / 2,
        };

        let sizes: Vec<Size> = iter::successors(Some(extent.size), |size| {
            (longest(size) > SHORT_ENOUGH).then(|| halved(size))
        })
        .collect();
        let left_out = sizes
            .iter()
            .take_while(|size| !is_moving && longest(size) >= apart)
            .count()
            .min(sizes.len() - 1);

        Self {
            sizes,
            bytes_of_one: extent.bytes_of_one,
            left_out,
        }
    }

    pub(crate) fn large_length(&self) -> usize {
        self.sizes[..self.left_out]
            .iter()
            .map(|size| self.length_of(*size))
            .sum()
    }

    pub(crate) fn kept_length(&self) -> usize {
        self.sizes[self.left_out..]
            .iter()
            .map(|size| self.length_of(*size))
            .sum()
    }

    fn length_of(&self, size: Size) -> usize {
        Extent {
            size,
            bytes_of_one: self.bytes_of_one,
        }
        .length()
    }

    pub(crate) fn halve_through(&self, large: &mut [u8], kept: &mut [u8], written: Written) {
        let (large_sizes, kept_sizes) = self.sizes.split_at(self.left_out);
        let mut levels: Vec<&mut [u8]> = Vec::with_capacity(self.sizes.len());

        for (mut room, sizes) in [(large, large_sizes), (kept, kept_sizes)] {
            for size in sizes {
                let (level, rest) = std::mem::take(&mut room).split_at_mut(self.length_of(*size));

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

            match (&written, &halver) {
                (Written::InHalfFloats(_), _) => lit::halve(&source, rest[0]),
                (_, Some(halver)) => halver.halve(&source, rest[0]),
                (_, None) => source.halved_into(rest[0]),
            }
        }
    }

    pub(crate) fn large_in(&self, room: &Bytes, written: Written) -> Option<Vec<Picture>> {
        self.cut_into(&self.sizes[..self.left_out], room, written)
    }

    pub(crate) fn kept_in(&self, room: &Bytes, written: Written) -> Option<Vec<Picture>> {
        self.cut_into(&self.sizes[self.left_out..], room, written)
    }

    fn cut_into(&self, sizes: &[Size], room: &Bytes, written: Written) -> Option<Vec<Picture>> {
        let mut start = 0;

        sizes
            .iter()
            .map(|size| {
                let part = start..start + self.length_of(*size);

                start = part.end;

                let pixels = Pixels {
                    size: *size,
                    bytes: room.part(part)?,
                };

                Some(Picture::written_in(pixels, written))
            })
            .collect()
    }
}

pub fn halvings(pixels: Pixels) -> Vec<Picture> {
    halvings_of(pixels, Written::default())
}

pub(crate) fn halvings_of(pixels: Pixels, written: Written) -> Vec<Picture> {
    let layout = Layout::of(Extent::of(pixels.size, &written), i32::MAX, false);
    let mut room = pixels.bytes;

    room.resize(layout.kept_length(), 0);
    layout.halve_through(&mut [], &mut room, written);

    layout
        .kept_in(&Bytes::from(room), written)
        .unwrap_or_default()
}

pub(crate) fn halved_by<const N: usize>(
    pixels: &Pixels<&[u8]>,
    into: &mut [u8],
    mean_of: impl Fn([[u8; N]; 4]) -> [u8; N] + Sync,
) {
    let Size { width, .. } = pixels.halved_size();
    let (whole, row) = (pixels.size.width.max(0) as usize, width.max(0) as usize);

    if whole == 0 || row == 0 {
        return;
    }

    let from = pixels.bytes.as_chunks::<N>().0;

    in_bands(into.as_chunks_mut::<N>().0, row, |first, band| {
        for (line, to) in band.chunks_mut(row).enumerate() {
            let above = 2 * (first + line) * whole;
            let below = if above + whole < from.len() {
                above + whole
            } else {
                above
            };

            let (Some(upper), Some(lower)) = (
                from.get(above..above + whole),
                from.get(below..below + whole),
            ) else {
                return;
            };

            for (at, to) in to.iter_mut().enumerate() {
                let (left, right) = (2 * at, (2 * at + 1).min(whole - 1));

                *to = mean_of([upper[left], upper[right], lower[left], lower[right]]);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use vde_core::{Pixels, Size, Written};

    use super::{Layout, halvings};
    use crate::read::Extent;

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
        let layout = Layout::of(Extent::usual(size), 600, false);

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
        assert_eq!(Layout::of(Extent::usual(size), 600, true).left_out, 0);
        assert_eq!(Layout::of(Extent::usual(size), 1, false).left_out, 3);
    }
}
