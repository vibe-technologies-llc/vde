use std::{path::PathBuf, rc::Rc};

use vde_core::{KeyEvent, Modifiers, Rgb};
use vde_render::{CellPlace, Cells, PlacedCells};
use vde_wayland::PointerButton;
use vde_widgets::Rect;

use crate::{
    element::{Menus, Pen, Turned},
    plane::PlaneMoved,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GridFit {
    pub columns: u16,
    pub rows: u16,
    pub cell: (u32, u32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridAt {
    pub column: f32,
    pub row: f32,
    pub pixels: (f32, f32),
    pub held: Modifiers,
}

#[derive(Clone, Debug, PartialEq)]
pub enum GridSaid {
    Fits(GridFit),
    Key(KeyEvent),
    Written(String),
    Pasted(String),
    Pressed {
        at: GridAt,
        button: PointerButton,
        times: u8,
    },
    Dragged {
        at: GridAt,
        button: PointerButton,
    },
    Released {
        at: GridAt,
        button: PointerButton,
    },
    Pointed(Option<GridAt>),
    Wheeled {
        at: GridAt,
        across: f32,
        down: f32,
        is_smooth: bool,
    },
    ScrolledTo(f32),
    Dropped(String),
    Brought(Vec<PathBuf>),
    Entered,
    Crossed {
        across: f32,
        down: f32,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GridScroll {
    pub above: f32,
    pub kept: f32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GridLine {
    pub number: u64,
    pub letters: Vec<String>,
    pub columns: Vec<u16>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GridAloud {
    pub lines: Vec<GridLine>,
    pub caret: Option<(usize, usize)>,
}

#[derive(Clone)]
pub struct Grid<M> {
    pub key: String,
    pub name: String,
    pub place: CellPlace,
    pub cells: Rc<Cells>,
    pub ground: Rgb,
    pub around: f32,
    pub tall: Option<f32>,
    pub scroll: GridScroll,
    pub takes_the_keys: bool,
    pub takes_the_pointer: bool,
    pub follows_the_pointer: bool,
    pub glides: bool,
    pub pointer: &'static str,
    pub said: Turned<M, GridSaid>,
    pub menu: Option<Menus<M>>,
    pub over: Option<Pen>,
    pub aloud: Option<Rc<dyn Fn() -> GridAloud>>,
}

pub(crate) struct Celled<'a, M> {
    pub key: &'a str,
    pub takes_the_keys: bool,
    pub takes_the_pointer: bool,
    pub follows_the_pointer: bool,
    pub glides: bool,
    pub pointer: &'static str,
    pub said: &'a Turned<M, GridSaid>,
    pub moved: Option<&'a Turned<M, PlaneMoved>>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct LaidGrid {
    pub who: u64,
    pub key: String,
    pub area: Rect,
    pub cell: (f32, f32),
    pub region: Option<usize>,
    pub placed: PlacedCells,
}

impl LaidGrid {
    pub fn fit(&self) -> GridFit {
        let (wide, tall) = self.cell;
        let whole = |length: f32, cell: f32| (length / cell).floor().clamp(1.0, 4096.0) as u16;

        GridFit {
            columns: whole(self.area.width, wide),
            rows: whole(self.area.height, tall),
            cell: (wide as u32, tall as u32),
        }
    }

    pub fn at(&self, (x, y): (f32, f32), held: Modifiers) -> GridAt {
        let pixels = (x - self.area.x, y - self.area.y);

        GridAt {
            column: pixels.0 / self.cell.0,
            row: pixels.1 / self.cell.1,
            pixels,
            held,
        }
    }

    pub fn is_past(&self, (_, y): (f32, f32)) -> bool {
        y < self.area.y || y >= self.area.bottom()
    }
}
