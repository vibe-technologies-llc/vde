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

    use super::{Quad, Scene, Sketched};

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
