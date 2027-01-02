use vde_core::Modifiers;
use vde_widgets::Rect;

use crate::{
    element::{Menus, Pen, Turned},
    grid::GridSaid,
};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PlaneSpan {
    pub at: f64,
    pub most: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PlaneFit {
    pub width: f32,
    pub height: f32,
    pub scale: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PlaneMoved {
    Fits(PlaneFit),
    Across(f64),
    Down(f64),
    Zoomed { at: (f32, f32), notches: f32 },
}

#[derive(Clone)]
pub struct Plane<M> {
    pub key: String,
    pub name: String,
    pub across: PlaneSpan,
    pub down: PlaneSpan,
    pub takes_the_keys: bool,
    pub pointer: &'static str,
    pub draw: Pen,
    pub said: Turned<M, GridSaid>,
    pub moved: Turned<M, PlaneMoved>,
    pub menu: Option<Menus<M>>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct LaidPlane {
    pub who: u64,
    pub area: Rect,
    pub scale: f32,
    pub across: Option<usize>,
    pub down: Option<usize>,
}

impl LaidPlane {
    pub const fn fit(&self) -> PlaneFit {
        PlaneFit {
            width: self.area.width,
            height: self.area.height,
            scale: self.scale,
        }
    }

    pub fn at(&self, (x, y): (f32, f32), held: Modifiers) -> crate::grid::GridAt {
        let pixels = (x - self.area.x, y - self.area.y);

        crate::grid::GridAt {
            column: pixels.0,
            row: pixels.1,
            pixels,
            held,
        }
    }

    pub fn is_past(&self, (_, y): (f32, f32)) -> bool {
        y < self.area.y || y >= self.area.bottom()
    }
}
