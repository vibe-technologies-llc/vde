use std::sync::Arc;

pub const REGULAR: u16 = 400;
pub const BOLD: u16 = 700;

#[derive(Clone, Debug, Default, Hash, PartialEq, Eq)]
pub enum Family {
    #[default]
    Interface,
    Fixed,
    Named(Arc<str>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Voice {
    pub family: Family,
    pub pixels: f32,
    pub weight: u16,
    pub is_slanted: bool,
    pub features: Arc<[([u8; 4], u16)]>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Metrics {
    pub width: f32,
    pub height: f32,
    pub baseline: f32,
    pub capital: f32,
    pub underline: f32,
    pub strike: f32,
    pub thin: f32,
}

impl Voice {
    pub fn of(family: Family, pixels: f32) -> Self {
        Self {
            family,
            pixels,
            weight: REGULAR,
            is_slanted: false,
            features: Arc::default(),
        }
    }

    #[must_use]
    pub fn bold_if(self, is_bold: bool) -> Self {
        Self {
            weight: if is_bold { BOLD } else { REGULAR },
            ..self
        }
    }

    #[must_use]
    pub fn slanted_if(self, is_slanted: bool) -> Self {
        Self { is_slanted, ..self }
    }
}
