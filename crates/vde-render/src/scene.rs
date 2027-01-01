use std::collections::HashMap;

use vde_color::{Described, Stored};
use vde_core::{Rect, Rgba, Seen, Size};
use vde_widgets::Shape;

use crate::{cells::PlacedCells, picture::Picture};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Quad {
    pub area: Rect,
    pub colour: Rgba,
    pub corner: u16,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    pub area: Rect,
    pub seen: Seen,
    pub picture: Picture,
    pub opacity: f32,
    pub colours: Described,
    pub stored: Stored,
    pub is_opaque: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Sketched {
    pub shapes: Vec<Shape>,
    pub from: (f32, f32),
    pub scale: f32,
    pub stretched: (f32, f32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Blurred {
    pub area: Rect,
    pub around: Rect,
    pub shape: usize,
    pub spread: f32,
    pub grain: f32,
    pub opacity: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Round {
    pub window: vde_widgets::Rect,
    pub corner: f32,
    pub opacity: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Framed {
    pub window: vde_widgets::Rect,
    pub corner: f32,
    pub shadow: f32,
}

impl Blurred {
    pub fn share_while_it_fades(opacity: f32, hides: f32) -> f32 {
        let seen_past_it = 1.0 - opacity * hides;

        if seen_past_it <= f32::EPSILON {
            1.0
        } else {
            opacity * (1.0 - hides) / seen_past_it
        }
    }
}

impl Framed {
    pub const fn see_through(size: Size) -> Self {
        Self {
            window: vde_widgets::Rect::new(0.0, 0.0, size.width as f32, size.height as f32),
            corner: 0.0,
            shadow: 0.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Quad(Quad),
    Image(Box<Image>),
    Sketched(Sketched),
    Round(Option<Round>),
    Shadow(f32),
    Within(Option<Rect>),
    Blurred(Blurred),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scene {
    pub framed: Option<Framed>,
    items: Vec<Item>,
    round: Option<Round>,
    cells: HashMap<usize, PlacedCells>,
}

impl Scene {
    pub fn round(&mut self, round: Option<Round>) {
        if self.round != round {
            self.round = round;
            self.items.push(Item::Round(round));
        }
    }

    pub fn within(&mut self, area: Option<Rect>) {
        self.items.push(Item::Within(area));
    }

    pub fn shadow(&mut self, reach: f32) {
        if reach > 0.0 && self.round.is_some() {
            self.items.push(Item::Shadow(reach));
        }
    }

    pub fn blurred(&mut self, blurred: Blurred) {
        if !blurred.area.is_empty() && blurred.opacity > 0.0 {
            self.items.push(Item::Blurred(blurred));
        }
    }

    pub fn quad(&mut self, quad: Quad) {
        if !quad.area.is_empty() && quad.colour.alpha > 0 {
            self.items.push(Item::Quad(quad));
        }
    }

    pub fn image(&mut self, image: Image) {
        if !image.area.is_empty() && image.opacity > 0.0 {
            self.items.push(Item::Image(Box::new(image)));
        }
    }

    pub fn sketched(&mut self, sketched: Sketched) {
        if !sketched.shapes.is_empty() {
            self.items.push(Item::Sketched(sketched));
        }
    }

    pub fn cells(&mut self, placed: PlacedCells) {
        self.cells.insert(placed.place.picture().number(), placed);
    }

    pub const fn placed_cells(&self) -> &HashMap<usize, PlacedCells> {
        &self.cells
    }

    pub fn items(&self) -> &[Item] {
        &self.items
    }

    pub fn shows(&self, picture: &Picture) -> bool {
        self.items
            .iter()
            .any(|item| matches!(item, Item::Image(image) if image.picture == *picture))
    }

    pub(crate) fn keep_the_items(&mut self, is_kept: &[bool]) {
        let mut is_kept = is_kept.iter();

        self.items.retain(|_| is_kept.next() != Some(&false));
    }
}

#[cfg(test)]
mod tests {
    use vde_core::{Rect, Rgba};

    use super::{Blurred, Quad, Scene, Sketched};

    #[test]
    fn a_card_and_the_blur_behind_it_come_and_go_as_one_picture() {
        let near = |one: f32, other: f32| (one - other).abs() < 1e-5;

        for hides in [0.0, 0.5, 0.95, 1.0] {
            for step in 0..=20 {
                let opacity = step as f32 / 20.0;
                let blurred = Blurred::share_while_it_fades(opacity, hides);
                let past_the_card = 1.0 - opacity * hides;

                assert!((0.0..=1.0).contains(&blurred));
                assert!(near((1.0 - blurred) * past_the_card, 1.0 - opacity));
                assert!(near(blurred * past_the_card, opacity * (1.0 - hides)));
            }
        }

        assert!(near(Blurred::share_while_it_fades(1.0, 0.95), 1.0));
    }

    #[test]
    fn what_cannot_be_seen_is_not_kept() {
        let seen = Quad {
            area: Rect::new(0, 0, 10, 10),
            colour: Rgba::opaque(1, 2, 3),
            corner: 0,
        };
        let empty = Quad {
            area: Rect::new(0, 0, 0, 10),
            ..seen.clone()
        };
        let clear = Quad {
            colour: Rgba {
                alpha: 0,
                ..seen.colour
            },
            ..seen.clone()
        };

        let mut scene = Scene::default();

        scene.quad(seen);
        scene.quad(empty);
        scene.quad(clear);
        scene.sketched(Sketched {
            shapes: Vec::new(),
            from: (0.0, 0.0),
            scale: 1.0,
            stretched: (1.0, 1.0),
        });

        scene.round(None);
        scene.shadow(8.0);

        assert_eq!(scene.items().len(), 1);
    }
}
