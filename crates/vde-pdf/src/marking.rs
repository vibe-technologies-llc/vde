use std::collections::HashMap;

use vde_core::{Picture, Pixels, Rgb};
use vde_toolkit::widgets::Rect;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
struct Place {
    picture: usize,
    from: (i32, i32),
    size: (i32, i32),
    colour: Rgb,
}

#[derive(Debug)]
struct Kept {
    of: Picture,
    marked: Picture,
    is_used: bool,
}

#[derive(Debug, Default)]
pub struct Marking {
    kept: HashMap<Place, Kept>,
}

impl Marking {
    pub fn begins(&mut self) {
        for kept in self.kept.values_mut() {
            kept.is_used = false;
        }
    }

    pub fn ends(&mut self) {
        self.kept.retain(|_, kept| kept.is_used);
    }

    pub fn marked(
        &mut self,
        (picture, lies): (&Picture, Rect),
        band: Rect,
        colour: Rgb,
    ) -> Option<(Rect, Picture)> {
        let size = picture.size;
        let (wide, tall) = (
            size.width as f32 / lies.width,
            size.height as f32 / lies.height,
        );

        let across = |at: f32| (((at - lies.x) * wide).round() as i32).clamp(0, size.width);
        let down = |at: f32| (((at - lies.y) * tall).round() as i32).clamp(0, size.height);

        let (left, top) = (across(band.x), down(band.y));

        let (width, height) = (across(band.right()) - left, down(band.bottom()) - top);

        if width <= 0 || height <= 0 {
            return None;
        }

        let place = Place {
            picture: picture.number(),
            from: (left, top),
            size: (width, height),
            colour,
        };
        let kept = self.kept.entry(place).or_insert_with(|| Kept {
            of: picture.clone(),
            marked: tinted(
                &picture.cut(vde_core::Rect::new(left, top, width, height)),
                colour,
            ),
            is_used: true,
        });

        debug_assert_eq!(kept.of.number(), place.picture);

        kept.is_used = true;

        Some((
            Rect::new(
                lies.x + left as f32 / wide,
                lies.y + top as f32 / tall,
                width as f32 / wide,
                height as f32 / tall,
            ),
            kept.marked.clone(),
        ))
    }
}

fn tinted(picture: &Picture, colour: Rgb) -> Picture {
    let parts = [colour.blue, colour.green, colour.red];
    let mut pixels = Pixels {
        size: picture.size,
        bytes: picture.bytes.to_vec(),
    };

    for pixel in pixels.bytes.as_chunks_mut::<{ Pixels::BYTES_OF_ONE }>().0 {
        for (part, tint) in pixel.iter_mut().zip(parts) {
            *part = (u16::from(*part) * u16::from(tint) / 255) as u8;
        }
    }

    Picture::from(pixels)
}

#[cfg(test)]
mod tests {
    use vde_core::{Picture, Pixels, Rgb, Size};
    use vde_toolkit::widgets::Rect;

    use super::Marking;

    const YELLOW: Rgb = Rgb::new(255, 204, 51);

    fn white_with_a_black_corner() -> Picture {
        let mut bytes = vec![255; 4 * 4 * 4];

        bytes[..3].fill(0);
        Picture::from(Pixels {
            size: Size {
                width: 4,
                height: 4,
            },
            bytes,
        })
    }

    #[test]
    fn paper_takes_the_colour_of_a_mark_and_black_letters_stay_black() {
        let picture = white_with_a_black_corner();
        let lies = Rect::new(10.0, 20.0, 8.0, 8.0);

        let (rect, marked) = Marking::default()
            .marked((&picture, lies), Rect::new(6.0, 18.0, 8.0, 4.0), YELLOW)
            .unwrap();

        assert_eq!(rect, Rect::new(10.0, 20.0, 4.0, 2.0));
        assert_eq!(marked.bytes[..], [0, 0, 0, 255, 51, 204, 255, 255]);
    }

    #[test]
    fn a_mark_is_made_once_and_let_go_when_it_is_shown_no_more() {
        let picture = white_with_a_black_corner();
        let lies = Rect::new(0.0, 0.0, 4.0, 4.0);
        let band = Rect::new(0.0, 0.0, 2.0, 2.0);
        let mut marking = Marking::default();

        let number = |marking: &mut Marking| {
            marking
                .marked((&picture, lies), band, YELLOW)
                .unwrap()
                .1
                .number()
        };

        let first = number(&mut marking);

        marking.begins();

        assert_eq!(number(&mut marking), first);

        marking.ends();

        assert_eq!(marking.kept.len(), 1);

        marking.begins();
        marking.ends();

        assert!(marking.kept.is_empty());
    }

    #[test]
    fn what_lies_beside_the_picture_is_not_marked() {
        let picture = white_with_a_black_corner();

        assert!(
            Marking::default()
                .marked(
                    (&picture, Rect::new(0.0, 0.0, 4.0, 4.0)),
                    Rect::new(5.0, 0.0, 2.0, 2.0),
                    YELLOW,
                )
                .is_none()
        );
    }
}
