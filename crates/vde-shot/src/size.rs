use vde_core::{
    Rect, Size,
    frame::{Sides, sized, sized_in_shape},
};
use vde_toolkit::{Choice, Element, Leaf, Tone, widgets::Number};

use crate::{marks::At, words};

pub const LEAF: &str = "size of the area";

pub const FAR_SIDES: Sides = Sides {
    left: false,
    top: false,
    right: true,
    bottom: true,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shape {
    #[default]
    Free,
    Square,
    FourToThree,
    ThreeToTwo,
    SixteenToNine,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Held {
    pub shape: Shape,
    pub is_upright: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Resized {
    Wide(f64),
    Tall(f64),
    Shaped(Shape),
}

impl Shape {
    const ALL: [Self; 5] = [
        Self::Free,
        Self::Square,
        Self::FourToThree,
        Self::ThreeToTwo,
        Self::SixteenToNine,
    ];

    const fn sides(self) -> Option<(i32, i32)> {
        match self {
            Self::Free => None,
            Self::Square => Some((1, 1)),
            Self::FourToThree => Some((4, 3)),
            Self::ThreeToTwo => Some((3, 2)),
            Self::SixteenToNine => Some((16, 9)),
        }
    }

    fn told(self, is_upright: bool) -> String {
        match self.sides() {
            None => words::any_shape().to_owned(),
            Some((long, short)) if is_upright => words::shape_of(short, long),
            Some((long, short)) => words::shape_of(long, short),
        }
    }
}

impl Held {
    pub fn share(self) -> Option<f64> {
        let (long, short) = self.shape.sides()?;

        let share = f64::from(long) / f64::from(short);

        Some(if self.is_upright {
            share.recip()
        } else {
            share
        })
    }

    pub fn tall_for(self, wide: i32) -> Option<i32> {
        self.share()
            .map(|share| (f64::from(wide) / share).round() as i32)
    }

    pub fn wide_for(self, tall: i32) -> Option<i32> {
        self.share()
            .map(|share| (f64::from(tall) * share).round() as i32)
    }

    #[must_use]
    pub fn turned_to(self, shape: Shape, frame: Rect) -> Self {
        let is_again = shape == self.shape && !matches!(shape, Shape::Free | Shape::Square);

        Self {
            shape,
            is_upright: if is_again {
                !self.is_upright
            } else {
                frame.size.height > frame.size.width
            },
        }
    }

    pub fn sized(self, was: Rect, sides: Sides, by: (i32, i32), whole: Size) -> Rect {
        match self.share() {
            Some(share) => sized_in_shape(was, sides, by, whole, share),
            None => sized(was, sides, by, whole),
        }
    }

    pub fn drawn(self, from: At, to: At, whole: Size) -> Option<Rect> {
        let (across, down) = (to.x - from.x, to.y - from.y);
        let corner = Rect::new(from.x.round() as i32, from.y.round() as i32, 0, 0);

        let sides = Sides {
            left: across < 0.0,
            top: down < 0.0,
            right: across >= 0.0,
            bottom: down >= 0.0,
        };
        let by = (across.round() as i32, down.round() as i32);

        self.share()
            .map(|share| sized_in_shape(corner, sides, by, whole, share))
    }
}

pub fn leaf<M: Clone + 'static>(
    (size, most): (Size, Size),
    held: Held,
    said: fn(Resized) -> M,
) -> Leaf<M> {
    const WIDE: f32 = 292.0;
    const TALLEST: f32 = 160.0;

    let number = |value: i32, most: i32| Number {
        value: f64::from(value),
        least: 1.0,
        most: f64::from(most),
        step: 1.0,
        unit: "",
        is_whole: true,
        is_slid: false,
        is_said_at_the_end: false,
    };
    let shapes = Shape::ALL
        .into_iter()
        .map(|shape| Choice {
            text: shape.told(held.is_upright && shape == held.shape),
            tone: Tone::Plain,
            means: said(Resized::Shaped(shape)),
        })
        .collect();

    Leaf {
        view: Element::column(vec![
            Element::row(vec![
                Element::spinner(
                    "width of the area",
                    words::width(),
                    number(size.width, most.width),
                    move |wide| said(Resized::Wide(wide)),
                ),
                Element::Spread,
                Element::toned("×", Tone::Faint),
                Element::Spread,
                Element::spinner(
                    "height of the area",
                    words::height(),
                    number(size.height, most.height),
                    move |tall| said(Resized::Tall(tall)),
                ),
            ]),
            Element::Tiles(
                shapes,
                Shape::ALL.iter().position(|shape| *shape == held.shape),
            ),
        ]),
        wide: WIDE,
        tallest: TALLEST,
    }
}

#[cfg(test)]
mod tests {
    use vde_core::{Rect, Size};

    use super::{FAR_SIDES, Held, Shape};
    use crate::marks::At;

    const WHOLE: Size = Size {
        width: 1600,
        height: 900,
    };

    #[test]
    fn a_shape_lies_as_the_area_does_and_is_turned_when_it_is_chosen_again() {
        let wide = Rect::new(0, 0, 320, 180);
        let held = Held::default().turned_to(Shape::SixteenToNine, wide);

        assert_eq!(held.share(), Some(16.0 / 9.0));

        let turned = held.turned_to(Shape::SixteenToNine, wide);

        assert_eq!(turned.share(), Some(9.0 / 16.0));
        assert_eq!(turned.turned_to(Shape::Free, wide).share(), None);

        let upright = Held::default().turned_to(Shape::FourToThree, Rect::new(0, 0, 10, 20));

        assert_eq!(upright.share(), Some(3.0 / 4.0));
    }

    #[test]
    fn an_area_keeps_its_shape_while_it_is_drawn_and_sized_in_every_direction() {
        let held = Held {
            shape: Shape::Square,
            is_upright: false,
        };
        let drawn = |to| held.drawn(At::new(400.0, 300.0), to, WHOLE).unwrap();

        assert_eq!(drawn(At::new(600.0, 320.0)), Rect::new(400, 300, 200, 200));
        assert_eq!(drawn(At::new(300.0, 290.0)), Rect::new(300, 200, 100, 100));
        assert_eq!(
            held.sized(Rect::new(10, 10, 50, 50), FAR_SIDES, (30, 0), WHOLE),
            Rect::new(10, 10, 80, 80)
        );
        assert_eq!(
            Held::default().sized(Rect::new(10, 10, 50, 50), FAR_SIDES, (30, 0), WHOLE),
            Rect::new(10, 10, 80, 50)
        );
    }
}
