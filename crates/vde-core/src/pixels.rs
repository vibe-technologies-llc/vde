use std::{
    fmt,
    ops::{Deref, Range},
    sync::Arc,
};

use vde_color::{Colours, Described};

use crate::{Rect, Size};

#[derive(Clone, PartialEq, Eq)]
pub struct Pixels<Held = Vec<u8>> {
    pub size: Size,
    pub bytes: Held,
}

#[derive(Clone)]
pub struct Bytes {
    whole: Arc<dyn AsRef<[u8]> + Send + Sync>,
    part: Range<usize>,
}

#[derive(Clone)]
pub struct Picture(Arc<Shown>);

struct Shown {
    pixels: Pixels<Bytes>,
    drawing: Option<Drawing>,
    written: Written,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Written {
    InEightBits(Option<Colours>),
    InTenBits(Deep),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Deep {
    pub colours: Colours,
    pub most_light: f64,
}

impl Deep {
    pub const MOST_CODE: u16 = 1023;

    #[inline]
    pub fn pixel_of([red, green, blue]: [u16; 3]) -> [u8; 4] {
        const OPAQUE: u32 = 3 << 30;

        let [red, green, blue] =
            [red, green, blue].map(|code| u32::from(code.min(Self::MOST_CODE)));

        (OPAQUE | red << 20 | green << 10 | blue).to_ne_bytes()
    }

    #[inline]
    pub const fn codes_of(pixel: [u8; 4]) -> [u16; 3] {
        let pixel = u32::from_ne_bytes(pixel);
        let most = Self::MOST_CODE as u32;

        [
            (pixel >> 20 & most) as u16,
            (pixel >> 10 & most) as u16,
            (pixel & most) as u16,
        ]
    }

    pub fn described(&self) -> Described {
        let described = self.colours.described();

        if self.colours.signal.is_hdr() {
            described.reaching(self.most_light)
        } else {
            described
        }
    }
}

impl Default for Written {
    fn default() -> Self {
        Self::InEightBits(None)
    }
}

impl From<Option<Colours>> for Written {
    fn from(colours: Option<Colours>) -> Self {
        Self::InEightBits(colours)
    }
}

pub struct Drawing {
    pub fitted: &'static [i32],
    pub draw: Box<dyn Fn(i32) -> Option<Pixels> + Send + Sync>,
}

impl Pixels {
    pub const BYTES_OF_ONE: usize = 4;

    pub fn clear(size: Size) -> Self {
        let count = size.width.max(0) as usize * size.height.max(0) as usize;

        Self {
            size,
            bytes: vec![0; count * Self::BYTES_OF_ONE],
        }
    }
}

impl<Held: Deref<Target = [u8]>> Pixels<Held> {
    #[must_use]
    pub fn made_opaque(&self) -> Pixels {
        let mut opaque = self.copied();

        for [.., alpha] in opaque.bytes.as_chunks_mut::<4>().0 {
            *alpha = u8::MAX;
        }

        opaque
    }

    pub fn is_opaque(&self) -> bool {
        self.bytes
            .as_chunks()
            .0
            .iter()
            .all(|[.., alpha]: &[u8; 4]| *alpha == u8::MAX)
    }

    #[must_use]
    pub fn copied(&self) -> Pixels {
        Pixels {
            size: self.size,
            bytes: self.bytes.to_vec(),
        }
    }

    #[must_use]
    pub fn cut(&self, part: Rect) -> Pixels {
        let mut cut = Pixels::clear(part.size);
        let row = part.size.width.max(0) as usize * Pixels::BYTES_OF_ONE;
        let whole = self.size.width.max(0) as usize * Pixels::BYTES_OF_ONE;

        if row == 0 {
            return cut;
        }

        for (at, to) in cut.bytes.chunks_exact_mut(row).enumerate() {
            let from = (part.origin.y as usize + at) * whole
                + part.origin.x as usize * Pixels::BYTES_OF_ONE;

            to.copy_from_slice(&self.bytes[from..from + row]);
        }

        cut
    }

    #[must_use]
    pub fn halved(&self) -> Pixels {
        let mut half = Pixels::clear(self.halved_size());

        self.halved_into(&mut half.bytes);
        half
    }

    pub fn halved_size(&self) -> Size {
        Size {
            width: (self.size.width + 1) / 2,
            height: (self.size.height + 1) / 2,
        }
    }

    pub fn halved_into(&self, into: &mut [u8]) {
        let whole = self.size.width.max(0) as usize * Pixels::BYTES_OF_ONE;
        let row = self.halved_size().width.max(0) as usize * Pixels::BYTES_OF_ONE;

        if whole == 0 || row == 0 {
            return;
        }

        for (two, to) in self.bytes.chunks(2 * whole).zip(into.chunks_exact_mut(row)) {
            let (upper, lower) = two.split_at(whole);

            let lower = if lower.is_empty() { upper } else { lower };

            for ((upper, lower), to) in upper
                .as_chunks::<8>()
                .0
                .iter()
                .zip(lower.as_chunks::<8>().0)
                .zip(to.as_chunks_mut::<4>().0)
            {
                *to = std::array::from_fn(|part| {
                    let sum = u16::from(upper[part])
                        + u16::from(upper[part + 4])
                        + u16::from(lower[part])
                        + u16::from(lower[part + 4]);

                    ((sum + 2) / 4) as u8
                });
            }

            if !whole.is_multiple_of(2 * Pixels::BYTES_OF_ONE) {
                let last = whole - Pixels::BYTES_OF_ONE;

                for part in 0..Pixels::BYTES_OF_ONE {
                    let sum = u16::from(upper[last + part]) + u16::from(lower[last + part]);

                    to[row - Pixels::BYTES_OF_ONE + part] = sum.div_ceil(2) as u8;
                }
            }
        }
    }
}

impl Bytes {
    pub fn of(whole: Arc<dyn AsRef<[u8]> + Send + Sync>) -> Self {
        Self {
            part: 0..(*whole).as_ref().len(),
            whole,
        }
    }

    pub fn part(&self, part: Range<usize>) -> Option<Self> {
        self.get(part.clone())?;

        Some(Self {
            whole: Arc::clone(&self.whole),
            part: self.part.start + part.start..self.part.start + part.end,
        })
    }
}

impl From<Vec<u8>> for Bytes {
    fn from(bytes: Vec<u8>) -> Self {
        Self {
            part: 0..bytes.len(),
            whole: Arc::new(bytes),
        }
    }
}

impl Deref for Bytes {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        &(*self.whole).as_ref()[self.part.clone()]
    }
}

impl PartialEq for Bytes {
    fn eq(&self, other: &Self) -> bool {
        **self == **other
    }
}

impl Eq for Bytes {}

impl fmt::Debug for Bytes {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        (**self).fmt(formatter)
    }
}

impl<Held> fmt::Debug for Pixels<Held> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Pixels")
            .field("size", &self.size)
            .finish_non_exhaustive()
    }
}

impl From<Pixels> for Picture {
    fn from(pixels: Pixels) -> Self {
        Self::of_bytes(Pixels {
            size: pixels.size,
            bytes: Bytes::from(pixels.bytes),
        })
    }
}

impl Deref for Picture {
    type Target = Pixels<Bytes>;

    fn deref(&self) -> &Pixels<Bytes> {
        &self.0.pixels
    }
}

impl PartialEq for Picture {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for Picture {}

impl fmt::Debug for Picture {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.pixels.fmt(formatter)
    }
}

impl Picture {
    pub fn of_bytes(pixels: Pixels<Bytes>) -> Self {
        Self::written_in(pixels, Written::default())
    }

    pub fn written_in(pixels: Pixels<Bytes>, written: impl Into<Written>) -> Self {
        Self(Arc::new(Shown {
            pixels,
            drawing: None,
            written: written.into(),
        }))
    }

    pub fn written(&self) -> Written {
        self.0.written
    }

    pub fn colours(&self) -> Option<Colours> {
        match self.0.written {
            Written::InEightBits(colours) => colours,
            Written::InTenBits(deep) => Some(deep.colours),
        }
    }

    pub fn described(&self) -> Option<Described> {
        match self.0.written {
            Written::InEightBits(colours) => Some(colours?.described()),
            Written::InTenBits(deep) => Some(deep.described()),
        }
    }

    pub fn is_deep(&self) -> bool {
        matches!(self.0.written, Written::InTenBits(_))
    }

    pub fn is_opaque(&self) -> bool {
        self.is_deep() || self.0.pixels.is_opaque()
    }

    pub fn of_a_drawing(side: i32, drawing: Drawing) -> Option<Self> {
        let drawn = (drawing.draw)(side)?;

        Some(Self(Arc::new(Shown {
            pixels: Pixels {
                size: drawn.size,
                bytes: Bytes::from(drawn.bytes),
            },
            drawing: Some(drawing),
            written: Written::default(),
        })))
    }

    pub fn is_a_drawing(&self) -> bool {
        self.0.drawing.is_some()
    }

    pub fn drawn_at(&self, side: i32) -> Option<Pixels> {
        (self.0.drawing.as_ref()?.draw)(side)
    }

    pub fn fitted_side_near(&self, side: f32) -> f32 {
        const NEAR: f32 = 2.0;

        let fitted = self
            .0
            .drawing
            .iter()
            .flat_map(|drawing| drawing.fitted)
            .map(|fitted| *fitted as f32)
            .min_by(|one, other| (one - side).abs().total_cmp(&(other - side).abs()));

        fitted
            .filter(|fitted| (fitted - side).abs() <= NEAR)
            .unwrap_or(side)
    }

    pub fn number(&self) -> usize {
        Arc::as_ptr(&self.0).addr()
    }

    pub fn is_used_elsewhere(&self) -> bool {
        Arc::strong_count(&self.0) > 1
    }
}

#[cfg(test)]
mod tests {
    use vde_color::{Colours, Primaries, Signal};

    use super::{Bytes, Deep, Drawing, Picture, Pixels, Written};
    use crate::Size;

    #[test]
    fn a_drawing_takes_the_nearest_side_it_was_fitted_to_and_other_pictures_any() {
        let square = |side| {
            Pixels::clear(Size {
                width: side,
                height: side,
            })
        };
        let drawn = Picture::of_a_drawing(
            64,
            Drawing {
                fitted: &[20, 24],
                draw: Box::new(move |side| Some(square(side))),
            },
        )
        .unwrap();
        let plain = Picture::from(square(64));

        assert_eq!(drawn.fitted_side_near(23.0), 24.0);
        assert_eq!(drawn.fitted_side_near(18.0), 20.0);
        assert_eq!(drawn.fitted_side_near(46.0), 46.0);
        assert_eq!(drawn.drawn_at(24), Some(square(24)));
        assert_eq!(plain.fitted_side_near(23.0), 23.0);
        assert_eq!(plain.drawn_at(24), None);
    }

    #[test]
    fn a_picture_says_the_colours_it_is_written_in_and_is_srgb_where_it_says_none() {
        let size = Size {
            width: 1,
            height: 1,
        };
        let wide = Colours {
            primaries: Primaries::DISPLAY_P3,
            signal: Signal::Srgb,
        };
        let pixels = Pixels {
            size,
            bytes: Bytes::from(vec![0; 4]),
        };

        let plain = Picture::of_bytes(pixels.clone());
        let written = Picture::written_in(pixels, Some(wide));

        assert_eq!(plain.colours(), None);
        assert_eq!(written.colours(), Some(wide));
        assert_eq!(written.clone().colours(), Some(wide));
    }

    #[test]
    fn a_picture_in_ten_bits_keeps_its_codes_and_is_opaque_whatever_its_bytes_look_like() {
        let deep = Deep {
            colours: Colours {
                primaries: Primaries::BT2020,
                signal: Signal::Pq,
            },
            most_light: 5.0,
        };
        let pixels = Pixels {
            size: Size {
                width: 1,
                height: 1,
            },
            bytes: Bytes::from(Deep::pixel_of([0, 1023, 512]).to_vec()),
        };
        let eight = Picture::of_bytes(pixels.clone());

        let ten = Picture::written_in(pixels, Written::InTenBits(deep));

        assert_eq!(
            Deep::codes_of(*ten.bytes.first_chunk().unwrap()),
            [0, 1023, 512]
        );
        assert_eq!(Deep::codes_of(Deep::pixel_of([2000, 3, 4])), [1023, 3, 4]);
        assert!(ten.is_deep() && ten.is_opaque());
        assert!(!eight.is_deep() && !eight.is_opaque());
        assert!((ten.described().unwrap().most_light() - 5.0).abs() < 1e-9);
        assert_eq!(ten.colours(), Some(deep.colours));
    }

    #[test]
    fn a_picture_is_equal_to_its_copies_alone() {
        let pixels = Pixels::clear(Size {
            width: 2,
            height: 1,
        });
        let picture = Picture::from(pixels.clone());

        assert!(!picture.is_used_elsewhere());

        let copy = picture.clone();

        assert_eq!(picture, copy);
        assert!(picture.is_used_elsewhere());
        assert_ne!(picture, Picture::from(pixels.clone()));
        assert!(!pixels.is_opaque());
        assert_eq!(pixels.bytes.len(), 8);
    }
}
