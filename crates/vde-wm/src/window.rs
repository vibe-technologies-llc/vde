use vde_core::Rect;

use crate::tile::{Split, Tile};

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub struct WindowId(pub u64);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Placement {
    #[default]
    Floating,
    Tiled(Tile),
    Arranged,
    Maximized,
    Fullscreen,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Window {
    pub id: WindowId,
    pub floating: Rect,
    pub placement: Placement,
    pub is_minimized: bool,
    pub parent: Option<WindowId>,
    pub is_modal: bool,
    pub stays_on_top: bool,
    pub desk: Option<u32>,
}

impl Placement {
    pub const fn area(self, output: Rect, free: Rect, split: Split) -> Option<Rect> {
        match self {
            Self::Floating | Self::Arranged => None,
            Self::Tiled(tile) => Some(tile.area(free, split)),
            Self::Maximized => Some(free),
            Self::Fullscreen => Some(output),
        }
    }
}

impl Window {
    pub fn area(&self, output: Rect, free: Rect, split: Split) -> Rect {
        self.placement
            .area(output, free, split)
            .unwrap_or(self.floating)
    }
}

#[cfg(test)]
mod tests {
    use vde_core::{Edge, Rect};

    use super::{Placement, Split, Window, WindowId};

    #[test]
    fn a_maximized_window_leaves_the_panel_and_a_fullscreen_one_covers_it() {
        let output = Rect::new(0, 0, 1920, 1080);
        let free = output.without(Edge::Top, 32);
        let floating = Window {
            id: WindowId(1),
            floating: Rect::new(100, 100, 640, 480),
            ..Window::default()
        };
        let maximized = Window {
            placement: Placement::Maximized,
            ..floating
        };
        let fullscreen = Window {
            placement: Placement::Fullscreen,
            ..floating
        };

        assert_eq!(
            floating.area(output, free, Split::HALVES),
            floating.floating
        );
        assert_eq!(maximized.area(output, free, Split::HALVES), free);
        assert_eq!(fullscreen.area(output, free, Split::HALVES), output);
    }
}
