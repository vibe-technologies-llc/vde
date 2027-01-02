use std::{cell::RefCell, collections::HashMap, ops::Deref, rc::Rc};

use vde_core::{Picture as Pixels, Pixels as Raw, Size, Written, scaled};
use vde_vk::{Depth, Pipelines};
use vde_widgets::{Rect, Shape};

use crate::{
    error::Result,
    picture::Picture,
    scene::{Item, Scene},
};

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct Sent {
    number: usize,
    size: Size,
}

pub struct Pictures {
    sent: RefCell<HashMap<Sent, (Pixels, Picture)>>,
    pipelines: Rc<Pipelines>,
}

impl Sent {
    pub fn of(pixels: &Pixels, rect: &Rect) -> Self {
        const LARGEST_SHRUNK: i32 = 256;

        let shown = Size {
            width: (rect.width.round() as i32).max(1),
            height: (rect.height.round() as i32).max(1),
        };

        let Size { width, height } = pixels.size;

        let is_shrunk = shown.width < width && shown.height < height;
        let is_small = width.max(height) <= LARGEST_SHRUNK;

        let is_made_to_fit = if pixels.is_a_drawing() {
            shown.width == shown.height
        } else {
            is_shrunk && is_small && !pixels.is_deep()
        };

        Self {
            number: pixels.number(),
            size: if is_made_to_fit { shown } else { pixels.size },
        }
    }

    pub fn whole(pixels: &Pixels) -> Self {
        Self {
            number: pixels.number(),
            size: pixels.size,
        }
    }

    fn made_from(self, pixels: &Pixels) -> Raw {
        pixels
            .drawn_at(self.size.width)
            .unwrap_or_else(|| scaled(pixels, self.size))
    }
}

impl Pictures {
    pub fn new(pipelines: Rc<Pipelines>) -> Self {
        Self {
            sent: RefCell::default(),
            pipelines,
        }
    }

    pub fn keeps_only_what_is_drawn(&self) {
        self.sent
            .borrow_mut()
            .retain(|_, (_, picture)| picture.is_used_elsewhere());
    }

    pub fn of(&self, scene: &Scene) -> Result<HashMap<Sent, Picture>> {
        const MOST_KEPT: usize = 1024;

        let mut sent = self.sent.borrow_mut();
        let mut shown = HashMap::new();

        sent.retain(|_, (pixels, _)| pixels.is_used_elsewhere());

        for shown_in_cells in scene
            .placed_cells()
            .values()
            .flat_map(|placed| &placed.cells.pictures)
        {
            let pixels = &shown_in_cells.picture;
            let wanted = Sent::whole(pixels);

            if pixels.size.width <= 0 || pixels.size.height <= 0 {
                continue;
            }

            let made = match sent.get(&wanted) {
                Some((_, known)) => known.clone(),
                None => self.sent_over(pixels, depth_of(pixels))?,
            };

            sent.insert(wanted, (pixels.clone(), made.clone()));
            shown.insert(wanted, made);
        }

        for item in scene.items() {
            let Item::Sketched(sketched) = item else {
                continue;
            };

            for shape in &sketched.shapes {
                let Shape::Picture {
                    picture: pixels,
                    rect,
                    ..
                } = shape
                else {
                    continue;
                };

                if pixels.size.width <= 0
                    || pixels.size.height <= 0
                    || scene.placed_cells().contains_key(&pixels.number())
                {
                    continue;
                }

                let wanted = Sent::of(pixels, rect);

                if let Some((_, known)) = sent.get(&wanted) {
                    shown.insert(wanted, known.clone());
                    continue;
                }

                let made = if wanted.size == pixels.size {
                    self.sent_over(pixels, depth_of(pixels))?
                } else {
                    self.sent_over(&wanted.made_from(pixels), Depth::Eight)?
                };

                sent.insert(wanted, (pixels.clone(), made.clone()));
                shown.insert(wanted, made);
            }
        }

        if sent.len() > MOST_KEPT {
            sent.retain(|key, _| shown.contains_key(key));
        }

        Ok(shown)
    }

    fn sent_over<Held: Deref<Target = [u8]>>(
        &self,
        pixels: &Raw<Held>,
        depth: Depth,
    ) -> Result<Picture> {
        let has_alpha = depth != Depth::Ten;
        let made = Picture::in_depth(&self.pipelines, pixels.size, depth, has_alpha)?;
        let stride = pixels.size.width.unsigned_abs() * depth.bytes_of_a_pixel() as u32;

        made.fill(stride, |room| {
            room.copy_from_slice(&pixels.bytes);
            Ok(())
        })?;

        Ok(made)
    }
}

fn depth_of(pixels: &Pixels) -> Depth {
    match pixels.written() {
        Written::InEightBits(_) => Depth::Eight,
        Written::InTenBits(_) => Depth::Ten,
        Written::InHalfFloats(_) => Depth::Half,
    }
}

#[cfg(test)]
mod tests {
    use vde_color::{Colours, Primaries, Signal};
    use vde_core::{Bytes, Deep, Drawing, Lit, Picture, Pixels, Size, Written};
    use vde_widgets::Rect;

    use super::Sent;

    fn square(side: i32) -> Pixels {
        Pixels::clear(Size {
            width: side,
            height: side,
        })
    }

    fn sent_side(pixels: &Picture, side: f32) -> i32 {
        Sent::of(pixels, &Rect::new(0.5, 0.0, side, side))
            .size
            .width
    }

    #[test]
    fn small_pictures_are_shrunk_to_what_is_shown_and_never_blown_up() {
        let icon = Picture::from(square(64));
        let photo = Picture::from(square(1024));

        assert_eq!(sent_side(&icon, 23.0), 23);
        assert_eq!(sent_side(&icon, 64.0), 64);
        assert_eq!(sent_side(&icon, 90.0), 64);
        assert_eq!(sent_side(&photo, 23.0), 1024);
    }

    #[test]
    fn a_deep_picture_is_never_made_smaller_as_one_of_eight_bits_would_be() {
        let ten = Written::InTenBits(Deep {
            colours: Colours {
                primaries: Primaries::BT2020,
                signal: Signal::Pq,
            },
            most_light: 5.0,
        });
        let half_floats = Written::InHalfFloats(Lit {
            primaries: Primaries::BT2020,
            most_light: 5.0,
        });

        for written in [ten, half_floats] {
            let size = square(64).size;

            let deep = Picture::written_in(
                Pixels {
                    size,
                    bytes: Bytes::from(vec![0; 64 * 64 * written.bytes_of_one()]),
                },
                written,
            );

            assert_eq!(sent_side(&deep, 23.0), 64);
        }
    }

    #[test]
    fn a_drawing_is_drawn_anew_for_every_side_it_is_shown_at() {
        let drawing = Picture::of_a_drawing(
            64,
            Drawing {
                fitted: &[24],
                draw: Box::new(|side| Some(square(side))),
            },
        )
        .unwrap();
        let shown = Sent::of(&drawing, &Rect::new(0.0, 0.0, 24.0, 24.0));

        assert_eq!(shown.made_from(&drawing).size, square(24).size);
        assert_eq!(sent_side(&drawing, 96.0), 96);
    }
}
