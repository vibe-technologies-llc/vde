use crate::geometry::{Point, Rect, Size};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Turn {
    #[default]
    Upright,
    Quarter,
    Half,
    ThreeQuarters,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Turned {
    pub is_mirrored: bool,
    pub turn: Turn,
}

impl Turn {
    pub const fn lies_on_its_side(self) -> bool {
        matches!(self, Self::Quarter | Self::ThreeQuarters)
    }

    #[must_use]
    pub const fn back(self) -> Self {
        match self {
            Self::Upright => Self::Upright,
            Self::Quarter => Self::ThreeQuarters,
            Self::Half => Self::Half,
            Self::ThreeQuarters => Self::Quarter,
        }
    }

    pub fn found(self, [across, down]: [f64; 2]) -> [f64; 2] {
        match self {
            Self::Upright => [across, down],
            Self::Quarter => [down, 1.0 - across],
            Self::Half => [1.0 - across, 1.0 - down],
            Self::ThreeQuarters => [1.0 - down, across],
        }
    }

    pub fn way(self, [right, down]: [f64; 2]) -> [f64; 2] {
        match self {
            Self::Upright => [right, down],
            Self::Quarter => [down, -right],
            Self::Half => [-right, -down],
            Self::ThreeQuarters => [-down, right],
        }
    }

    pub const fn size(self, Size { width, height }: Size) -> Size {
        if self.lies_on_its_side() {
            Size {
                width: height,
                height: width,
            }
        } else {
            Size { width, height }
        }
    }

    pub const fn area(self, Rect { origin, size }: Rect, whole: Size) -> Rect {
        let right = whole.width - origin.x - size.width;
        let bottom = whole.height - origin.y - size.height;

        let (x, y) = match self {
            Self::Upright => (origin.x, origin.y),
            Self::Quarter => (origin.y, right),
            Self::Half => (right, bottom),
            Self::ThreeQuarters => (bottom, origin.x),
        };

        Rect {
            origin: Point { x, y },
            size: self.size(size),
        }
    }
}

impl Turned {
    pub const fn lies_on_its_side(self) -> bool {
        self.turn.lies_on_its_side()
    }

    fn found(self, [across, down]: [f64; 2]) -> [f64; 2] {
        let across = if self.is_mirrored {
            1.0 - across
        } else {
            across
        };

        self.turn.found([across, down])
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seen {
    pub origin: [f32; 2],
    pub across: [f32; 2],
    pub down: [f32; 2],
}

impl Seen {
    pub const WHOLE: Self = Self {
        origin: [0.0, 0.0],
        across: [1.0, 0.0],
        down: [0.0, 1.0],
    };

    #[must_use]
    pub fn cut(self, [left, right]: [f32; 2], [top, bottom]: [f32; 2]) -> Self {
        let along = |way: [f32; 2], share: f32| way.map(|length| length * share);
        let (from_the_left, from_the_top) = (along(self.across, left), along(self.down, top));

        Self {
            origin: [
                self.origin[0] + from_the_left[0] + from_the_top[0],
                self.origin[1] + from_the_left[1] + from_the_top[1],
            ],
            across: along(self.across, right - left),
            down: along(self.down, bottom - top),
        }
    }

    pub fn part(turned: Turned, [x, y, width, height]: [f64; 4]) -> Self {
        let origin = turned.found([x, y]);
        let from_the_origin = |place| {
            let [across, down] = turned.found(place);

            [(across - origin[0]) as f32, (down - origin[1]) as f32]
        };

        Self {
            origin: origin.map(|value| value as f32),
            across: from_the_origin([x + width, y]),
            down: from_the_origin([x, y + height]),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Seen, Turn, Turned};
    use crate::{Rect, Size};

    #[test]
    fn a_part_is_cut_out_of_a_part() {
        assert_eq!(
            Seen::WHOLE
                .cut([0.25, 0.75], [0.5, 1.0])
                .cut([0.5, 1.0], [0.0, 0.5]),
            Seen {
                origin: [0.5, 0.5],
                across: [0.25, 0.0],
                down: [0.0, 0.25],
            }
        );
    }

    #[test]
    fn a_place_on_a_turned_screen_is_found_where_its_picture_is() {
        let whole = Size {
            width: 80,
            height: 100,
        };
        let corner = Rect::new(60, 10, 20, 5);
        let places = [
            (Turn::Upright, corner),
            (Turn::Quarter, Rect::new(10, 0, 5, 20)),
            (Turn::Half, Rect::new(0, 85, 20, 5)),
            (Turn::ThreeQuarters, Rect::new(85, 60, 5, 20)),
        ];

        for (turn, place) in places {
            assert_eq!(turn.area(corner, whole), place, "{turn:?}");
        }
    }

    const ALL: [f64; 4] = [0.0, 0.0, 1.0, 1.0];

    fn corners(turned: Turned) -> [[f32; 2]; 2] {
        let Seen { origin, across, .. } = Seen::part(turned, ALL);

        [origin, [origin[0] + across[0], origin[1] + across[1]]]
    }

    #[test]
    fn a_picture_turned_against_the_clock_has_its_right_corner_at_the_left() {
        let turned = |turn| Turned {
            is_mirrored: false,
            turn,
        };

        assert_eq!(corners(turned(Turn::Upright)), [[0.0, 0.0], [1.0, 0.0]]);
        assert_eq!(corners(turned(Turn::Quarter)), [[0.0, 1.0], [0.0, 0.0]]);
        assert_eq!(corners(turned(Turn::Half)), [[1.0, 1.0], [0.0, 1.0]]);
        assert_eq!(
            corners(turned(Turn::ThreeQuarters)),
            [[1.0, 0.0], [1.0, 1.0]]
        );
    }

    #[test]
    fn a_picture_is_mirrored_before_it_is_turned() {
        let turned = |turn| Turned {
            is_mirrored: true,
            turn,
        };

        assert_eq!(corners(turned(Turn::Upright)), [[1.0, 0.0], [0.0, 0.0]]);
        assert_eq!(corners(turned(Turn::Quarter)), [[0.0, 0.0], [0.0, 1.0]]);
        assert_eq!(corners(turned(Turn::Half)), [[0.0, 1.0], [1.0, 1.0]]);
        assert_eq!(
            corners(turned(Turn::ThreeQuarters)),
            [[1.0, 1.0], [1.0, 0.0]]
        );
    }

    #[test]
    fn a_part_is_a_part_of_the_picture_as_it_is_seen() {
        let on_its_side = Turned {
            is_mirrored: false,
            turn: Turn::Quarter,
        };

        assert_eq!(Seen::part(Turned::default(), ALL), Seen::WHOLE);
        assert_eq!(
            Seen::part(on_its_side, [0.5, 0.0, 0.25, 1.0]),
            Seen {
                origin: [0.0, 0.5],
                across: [0.0, -0.25],
                down: [1.0, 0.0],
            }
        );
    }
}
