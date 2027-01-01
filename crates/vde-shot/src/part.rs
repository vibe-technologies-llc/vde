use std::{collections::HashMap, ops::Deref};

use vde_core::{Pixels, Rect, Size};
use vde_toolkit::wayland::{PointedOn, SeenWindow, Taken};

use crate::alone::Alone;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Share {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Lit {
    pub share: Share,
    pub program: String,
    pub identifier: String,
    pub is_active: bool,
    pub alone: Option<Alone>,
}

impl Share {
    pub const WHOLE: Self = Self {
        left: 0.0,
        top: 0.0,
        right: 1.0,
        bottom: 1.0,
    };

    pub fn of(self, whole: Size) -> Rect {
        let along = |share: f32, length: i32| {
            ((f64::from(share) * f64::from(length)).round() as i32).clamp(0, length)
        };
        let (left, right) = (
            along(self.left, whole.width),
            along(self.right, whole.width),
        );
        let (top, bottom) = (
            along(self.top, whole.height),
            along(self.bottom, whole.height),
        );

        Rect::new(left, top, right - left, bottom - top)
    }
}

pub fn windows_on(
    taken: &Taken,
    seen: &[SeenWindow],
    alone: &mut HashMap<String, Pixels>,
    pointed: Option<&PointedOn>,
) -> Vec<Lit> {
    let size = taken.pixels.size;
    let pointer = pointed.map(|pointed| (&pointed.pixels, pointed.origin));
    let share = |at: i32, length: i32| (at as f32 / length.max(1) as f32).clamp(0.0, 1.0);

    seen.iter()
        .filter(|window| window.screen == taken.name)
        .map(|window| {
            let area = window.area;

            Lit {
                share: Share {
                    left: share(area.origin.x, size.width),
                    top: share(area.origin.y, size.height),
                    right: share(area.right(), size.width),
                    bottom: share(area.bottom(), size.height),
                },
                program: window.program.clone(),
                identifier: window.identifier.clone(),
                is_active: window.is_active,
                alone: alone
                    .remove(&window.identifier)
                    .map(|pixels| Alone::of(pixels, area.origin, pointer)),
            }
        })
        .filter(|Lit { share, .. }| share.right > share.left && share.bottom > share.top)
        .collect()
}

pub fn colour_at<Held: Deref<Target = [u8]>>(
    pixels: &Pixels<Held>,
    (x, y): (i32, i32),
) -> Option<[u8; 3]> {
    let Size { width, height } = pixels.size;

    if !(0..width).contains(&x) || !(0..height).contains(&y) {
        return None;
    }

    let at = (y as usize * width as usize + x as usize) * Pixels::BYTES_OF_ONE;
    let [blue, green, red] = pixels.bytes[at..at + 3] else {
        return None;
    };

    Some([red, green, blue])
}

#[cfg(test)]
mod tests {
    use vde_core::{Pixels, Rect, Size};

    use super::{Share, colour_at};

    fn numbered(width: i32, height: i32) -> Pixels {
        Pixels {
            size: Size { width, height },
            bytes: (0..width * height)
                .flat_map(|at| [at as u8, 1, 2, 255])
                .collect(),
        }
    }

    #[test]
    fn a_colour_is_read_where_there_is_one() {
        let pixels = numbered(5, 4);

        assert_eq!(colour_at(&pixels, (2, 1)), Some([2, 1, 7]));
        assert_eq!(colour_at(&pixels, (5, 0)), None);
        assert_eq!(colour_at(&pixels, (0, -1)), None);
    }

    #[test]
    fn a_share_of_a_screen_is_told_in_its_pixels() {
        let whole = Size {
            width: 200,
            height: 100,
        };
        let share = Share {
            left: 0.25,
            top: 0.2,
            right: 0.75,
            bottom: 0.8,
        };

        assert_eq!(share.of(whole), Rect::new(50, 20, 100, 60));
        assert_eq!(Share::WHOLE.of(whole), Rect::new(0, 0, 200, 100));
    }
}
