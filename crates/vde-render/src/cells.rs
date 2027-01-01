use std::{ops::Range, rc::Rc, sync::Arc};

use vde_core::{Picture, Pixels, Rgb, Seen, Size};
use vde_widgets::{Lettered, Rect};

pub(crate) mod set;
pub(crate) mod signs;

pub(crate) use self::set::{KeptCells, Piece, Pressed, RowAt, letters_of};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CellText {
    Letter(char),
    Joined(Box<str>),
    Run(Box<str>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CellLetter {
    pub columns: Range<u16>,
    pub text: CellText,
    pub colour: Rgb,
    pub behind: Rgb,
    pub is_bold: bool,
    pub is_slanted: bool,
    pub has_room_beside: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CellGround {
    pub columns: Range<u16>,
    pub colour: Rgb,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Underlined {
    #[default]
    Not,
    Once,
    Twice,
    Wavy,
    Dotted,
    Dashed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CellLine {
    pub columns: Range<u16>,
    pub colour: Rgb,
    pub underlined: Underlined,
    pub is_struck: bool,
    pub is_overlined: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CellRow {
    pub grounds: Vec<CellGround>,
    pub letters: Vec<CellLetter>,
    pub lines: Vec<CellLine>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CellCursorShape {
    #[default]
    Block,
    Hollow,
    Beam,
    Underline,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CellCursor {
    pub row: u16,
    pub columns: Range<u16>,
    pub shape: CellCursorShape,
    pub colour: Rgb,
    pub letter: Rgb,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CellPicture {
    pub picture: Picture,
    pub seen: Seen,
    pub at: Rect,
    pub is_below_the_letters: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Cells {
    pub rows: Vec<Arc<CellRow>>,
    pub columns: u16,
    pub lettered: Lettered,
    pub shift: f32,
    pub cursor: Option<CellCursor>,
    pub pictures: Vec<CellPicture>,
}

#[derive(Clone, Debug)]
pub struct CellPlace {
    picture: Picture,
}

#[derive(Clone, Debug)]
pub struct PlacedCells {
    pub place: CellPlace,
    pub cells: Rc<Cells>,
}

impl CellPlace {
    pub fn new() -> Self {
        const SMALLEST: Size = Size {
            width: 1,
            height: 1,
        };

        Self {
            picture: Picture::from(Pixels::clear(SMALLEST)),
        }
    }

    pub const fn picture(&self) -> &Picture {
        &self.picture
    }
}

impl Default for CellPlace {
    fn default() -> Self {
        Self::new()
    }
}

impl PartialEq for PlacedCells {
    fn eq(&self, other: &Self) -> bool {
        self.place.picture.number() == other.place.picture.number()
            && Rc::ptr_eq(&self.cells, &other.cells)
    }
}
