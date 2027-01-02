use vde_core::{Picture, Size};

use crate::element::{Element, Leaf, Menus};

pub(crate) const AROUND: f32 = 6.0;
pub(crate) const INSIDE: f32 = 8.0;
pub(crate) const HEAD: f32 = 16.0;
pub(crate) const ROW: f32 = 34.0;
pub(crate) const AROUND_ROWS: f32 = 5.0;
pub(crate) const LIST: f32 = 236.0;
pub(crate) const FOOT: f32 = 45.0;
pub(crate) const AROUND_THE_LARGE: f32 = 14.0;
const WIDE: f32 = 204.0;
const TALL: f32 = 128.0;
const LOWEST: f32 = 218.0;
const TALLEST: f32 = 410.0;
const WIDEST_LARGE: f32 = 430.0;
const FROM_THE_EDGE: f32 = 6.0;

#[derive(Clone)]
pub struct Peek<M> {
    pub leaf: &'static str,
    pub chosen: M,
}

#[derive(Clone)]
pub struct Previews<M> {
    pub is_upright: bool,
    pub room: f32,
    pub windows: Vec<Preview<M>>,
    pub another: Option<(String, M)>,
}

#[derive(Clone)]
pub struct Preview<M> {
    pub window: String,
    pub title: String,
    pub size: Size,
    pub picture: Option<Picture>,
    pub is_in_front: bool,
    pub is_put_away: bool,
    pub brought: M,
    pub closed: M,
    pub menu: Option<Menus<M>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spread {
    Card,
    List,
}

impl<M> Preview<M> {
    fn shape(&self) -> f32 {
        const SHAPES: (f32, f32) = (0.6, 2.2);

        if self.size.width <= 0 || self.size.height <= 0 {
            WIDE / TALL
        } else {
            (self.size.width as f32 / self.size.height as f32).clamp(SHAPES.0, SHAPES.1)
        }
    }

    pub(crate) fn on_a_card(&self, is_upright: bool) -> (f32, f32) {
        const NARROWEST: f32 = 0.9;
        const WIDEST: f32 = 1.9;

        let shape = self.shape().clamp(NARROWEST, WIDEST);

        if is_upright {
            return (WIDE, (WIDE / shape).min(WIDE).floor());
        }

        let wide = if self.size.width > 0 {
            (TALL * shape).min(self.size.width as f32)
        } else {
            TALL * shape
        };

        (wide.max(TALL * NARROWEST).floor(), TALL)
    }

    pub(crate) fn within(&self, (wide, tall): (f32, f32)) -> (f32, f32) {
        let shape = self.shape();
        let fitted = wide.min(tall * shape);

        (fitted.floor(), (fitted / shape).min(tall).floor())
    }
}

impl<M> Previews<M> {
    pub const fn spread(&self) -> Spread {
        if self.windows.len() > 1 {
            Spread::List
        } else {
            Spread::Card
        }
    }

    pub(crate) const fn foot(&self) -> f32 {
        if self.another.is_some() { FOOT } else { 0.0 }
    }

    pub(crate) fn of_the_rows(&self) -> f32 {
        self.windows.len() as f32 * ROW + 2.0 * AROUND_ROWS
    }

    fn tall(&self) -> f32 {
        let most = if self.is_upright {
            TALLEST.min(self.room - 2.0 * FROM_THE_EDGE)
        } else {
            TALLEST
        };

        (self.of_the_rows() + self.foot())
            .clamp(LOWEST, TALLEST)
            .min(most)
    }

    pub(crate) fn room_for_the_large(&self) -> (f32, f32) {
        let tall = self.tall() - 2.0 * AROUND_THE_LARGE;
        let most = if self.is_upright {
            WIDEST_LARGE
        } else {
            WIDEST_LARGE.min(self.room - 2.0 * (FROM_THE_EDGE + AROUND_THE_LARGE) - LIST)
        };

        let widest = self
            .windows
            .iter()
            .map(|window| window.within((most.max(TALL), tall)).0)
            .fold(TALL, f32::max);

        (widest, tall)
    }

    pub fn size(&self) -> (f32, f32) {
        match (self.spread(), self.windows.first()) {
            (Spread::Card, Some(window)) => {
                let (wide, tall) = card_around(window.on_a_card(self.is_upright));

                (wide + 2.0 * AROUND, tall + 2.0 * AROUND)
            }

            _ => (
                LIST + 2.0 * AROUND_THE_LARGE + self.room_for_the_large().0,
                self.tall().max(self.of_the_rows() + self.foot()),
            ),
        }
    }

    pub fn into_leaf(self) -> Leaf<M> {
        let (wide, tall) = self.size();
        let tallest = match self.spread() {
            Spread::Card => tall,
            Spread::List => self.tall(),
        };

        Leaf {
            view: Element::Previews(Box::new(self)),
            wide,
            tallest,
        }
    }
}

pub(crate) fn card_around((wide, tall): (f32, f32)) -> (f32, f32) {
    (wide + 2.0 * INSIDE, HEAD + tall + 3.0 * INSIDE)
}

#[cfg(test)]
mod tests {
    use vde_core::Size;

    use super::{FOOT, LIST, Preview, Previews, Spread};

    const A_SCREEN: Size = Size {
        width: 1920,
        height: 1080,
    };

    fn of_windows(sizes: &[Size], is_upright: bool, room: f32) -> Previews<()> {
        let window = |size| Preview {
            window: String::new(),
            title: String::new(),
            size,
            picture: None,
            is_in_front: false,
            is_put_away: false,
            brought: (),
            closed: (),
            menu: None,
        };

        Previews {
            is_upright,
            room,
            windows: sizes.iter().copied().map(window).collect(),
            another: Some(("New window".to_owned(), ())),
        }
    }

    #[test]
    fn a_card_is_as_wide_as_the_picture_of_its_window() {
        for (width, height, wide) in [
            (1920, 1080, 227.0),
            (1000, 1000, 128.0),
            (800, 600, 170.0),
            (180, 100, 180.0),
            (400, 900, 115.0),
            (3000, 500, 243.0),
        ] {
            let all = of_windows(&[Size { width, height }], false, 1920.0);

            assert_eq!(all.spread(), Spread::Card);
            assert_eq!(
                all.windows[0].on_a_card(false),
                (wide, 128.0),
                "{width} × {height}"
            );
        }
    }

    #[test]
    fn two_windows_are_a_list_beside_one_large_picture_that_keeps_the_shape_of_its_window() {
        let all = of_windows(&[A_SCREEN; 2], false, 1920.0);
        let leaf = of_windows(&[A_SCREEN; 2], false, 1920.0).into_leaf();
        let (wide, tall) = all.room_for_the_large();

        assert_eq!(all.spread(), Spread::List);
        assert_eq!((leaf.wide, leaf.tallest), (LIST + 28.0 + wide, 218.0));
        assert!((wide / tall - 16.0 / 9.0).abs() < 0.02);
    }

    #[test]
    fn the_list_scrolls_once_it_is_taller_than_the_leaf_may_be() {
        let many = of_windows(&[A_SCREEN; 40], false, 1920.0);
        let leaf = of_windows(&[A_SCREEN; 40], false, 1920.0).into_leaf();

        assert_eq!(leaf.tallest, 410.0);
        assert_eq!(many.size().1, 40.0 * 34.0 + 10.0 + FOOT);
    }

    #[test]
    fn the_leaf_never_gets_wider_or_taller_than_the_screen_has_room_for() {
        let narrow = of_windows(&[A_SCREEN; 9], false, 560.0).into_leaf();
        let low = of_windows(&[A_SCREEN; 9], true, 300.0).into_leaf();

        assert!(narrow.wide <= 560.0 - 12.0);
        assert!(low.tallest <= 300.0 - 12.0);
    }

    #[test]
    fn what_is_shown_large_does_not_change_the_size_of_the_leaf() {
        let sizes =
            [(1920, 1080), (800, 600), (400, 900)].map(|(width, height)| Size { width, height });
        let all = of_windows(&sizes, false, 1920.0);
        let room = all.room_for_the_large();

        for window in &all.windows {
            let (wide, tall) = window.within(room);

            assert!(wide <= room.0 && tall <= room.1);
        }
    }
}
