use std::{fmt, str::FromStr};

use vde_core::{Edge, Point, Rect, Size};

use crate::{share::Share, window::Placement};

const NAMES: [(Tile, &str); 8] = [
    (Tile::of(Span::First, Span::Whole), "left"),
    (Tile::of(Span::Second, Span::Whole), "right"),
    (Tile::of(Span::Whole, Span::First), "top"),
    (Tile::of(Span::Whole, Span::Second), "bottom"),
    (Tile::of(Span::First, Span::First), "top-left"),
    (Tile::of(Span::Second, Span::First), "top-right"),
    (Tile::of(Span::First, Span::Second), "bottom-left"),
    (Tile::of(Span::Second, Span::Second), "bottom-right"),
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Span {
    #[default]
    Whole,
    First,
    Second,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tile {
    pub across: Span,
    pub down: Span,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Split {
    across: Share,
    down: Share,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Put(Placement),
    PutBeyond(Placement),
    Minimize,
    Stay,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoTile;

impl Default for Split {
    fn default() -> Self {
        Self::HALVES
    }
}

impl Split {
    pub const HALVES: Self = Self {
        across: Share::HALF,
        down: Share::HALF,
    };

    pub fn with_lines_at(lines: Point, free: Rect) -> Self {
        Self {
            across: Share::with_a_line_at(lines.x, free.size.width),
            down: Share::with_a_line_at(lines.y, free.size.height),
        }
    }

    pub const fn lines(self, free: Rect) -> Point {
        Point {
            x: self.across.of(free.size.width),
            y: self.down.of(free.size.height),
        }
    }
}

impl Span {
    const fn within(self, start: i32, length: i32, first: i32) -> (i32, i32) {
        match self {
            Self::Whole => (start, length),
            Self::First => (start, first),
            Self::Second => (start.saturating_add(first), length - first),
        }
    }
}

impl Tile {
    pub const LEFT: Self = Self::of(Span::First, Span::Whole);
    pub const RIGHT: Self = Self::of(Span::Second, Span::Whole);

    pub const fn of(across: Span, down: Span) -> Self {
        Self { across, down }
    }

    pub const fn area(self, free: Rect, split: Split) -> Rect {
        let Rect { origin, size } = free;
        let lines = split.lines(free);

        let (x, width) = self.across.within(origin.x, size.width, lines.x);
        let (y, height) = self.down.within(origin.y, size.height, lines.y);

        Rect {
            origin: Point { x, y },
            size: Size { width, height },
        }
    }

    pub const fn touches(self, edge: Edge) -> bool {
        !matches!(
            (edge, self.across, self.down),
            (Edge::Left, Span::Second, _)
                | (Edge::Right, Span::First, _)
                | (Edge::Top, _, Span::Second)
                | (Edge::Bottom, _, Span::First)
        )
    }

    fn stepped(self, toward: Edge) -> Step {
        let Self { across, down } = self;
        let put = |across, down| Step::Put(Placement::Tiled(Self::of(across, down)));

        let is_a_quarter = across != Span::Whole && down != Span::Whole;

        match (toward, across, down) {
            (Edge::Left, Span::First, _) => {
                Step::PutBeyond(Placement::Tiled(Self::of(Span::Second, down)))
            }

            (Edge::Right, Span::Second, _) => {
                Step::PutBeyond(Placement::Tiled(Self::of(Span::First, down)))
            }

            (Edge::Left, Span::Whole, _) => put(Span::First, down),
            (Edge::Right, Span::Whole, _) => put(Span::Second, down),
            (Edge::Left, Span::Second, _) if is_a_quarter => put(Span::First, down),
            (Edge::Right, Span::First, _) if is_a_quarter => put(Span::Second, down),
            (Edge::Left | Edge::Right, ..) => Step::Put(Placement::Floating),
            (Edge::Top, _, Span::Whole) => put(across, Span::First),
            (Edge::Top, _, Span::First) => Step::Put(Placement::Maximized),
            (Edge::Top, Span::Whole, Span::Second) => Step::Put(Placement::Floating),

            (Edge::Top, _, Span::Second) | (Edge::Bottom, _, Span::First) => {
                put(across, Span::Whole)
            }

            (Edge::Bottom, _, Span::Whole) => put(across, Span::Second),
            (Edge::Bottom, _, Span::Second) => Step::Minimize,
        }
    }
}

impl Placement {
    pub fn stepped(self, toward: Edge) -> Step {
        match (self, toward) {
            (Self::Fullscreen | Self::Arranged, _) | (Self::Maximized, Edge::Top) => Step::Stay,
            (Self::Tiled(tile), _) => tile.stepped(toward),
            (_, Edge::Left) => Step::Put(Self::Tiled(Tile::LEFT)),
            (_, Edge::Right) => Step::Put(Self::Tiled(Tile::RIGHT)),
            (Self::Floating, Edge::Top) => Step::Put(Self::Maximized),
            (Self::Floating, Edge::Bottom) => Step::Minimize,
            (Self::Maximized, Edge::Bottom) => Step::Put(Self::Floating),
        }
    }

    pub fn beside(at: Point, screen: Rect) -> Option<Self> {
        const NEAR: i32 = 8;
        const PART_OF_A_CORNER: i32 = 5;

        let is_near = |edge| !screen.without(edge, NEAR).holds(at);
        let is_in_a_corner = |edge| {
            !screen
                .without(edge, screen.size.height / PART_OF_A_CORNER)
                .holds(at)
        };
        let across = match (is_near(Edge::Left), is_near(Edge::Right)) {
            (true, _) => Span::First,
            (_, true) => Span::Second,
            _ => return is_near(Edge::Top).then_some(Self::Maximized),
        };
        let down = if is_in_a_corner(Edge::Top) {
            Span::First
        } else if is_in_a_corner(Edge::Bottom) {
            Span::Second
        } else {
            Span::Whole
        };

        screen
            .holds(at)
            .then_some(Self::Tiled(Tile::of(across, down)))
    }
}

impl fmt::Display for Tile {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = NAMES
            .iter()
            .find(|(tile, _)| tile == self)
            .map_or("whole", |(_, name)| *name);

        formatter.write_str(name)
    }
}

impl FromStr for Tile {
    type Err = NoTile;

    fn from_str(name: &str) -> Result<Self, NoTile> {
        NAMES
            .iter()
            .find(|(_, known)| *known == name)
            .map(|(tile, _)| *tile)
            .ok_or(NoTile)
    }
}

#[cfg(test)]
mod tests {
    use vde_core::{Edge, Point, Rect};

    use super::{NAMES, NoTile, Span, Split, Step, Tile};
    use crate::window::Placement;

    const SCREEN: Rect = Rect::new(100, 0, 1001, 800);

    #[test]
    fn the_line_between_two_tiles_lies_where_it_was_put_and_leaves_no_gap() {
        for x in [0, 1, 333, 500, 700, 1001] {
            let split = Split::with_lines_at(Point { x, y: 200 }, SCREEN);
            let (left, right) = (
                Tile::LEFT.area(SCREEN, split),
                Tile::RIGHT.area(SCREEN, split),
            );

            assert_eq!(split.lines(SCREEN), Point { x, y: 200 });
            assert_eq!((left.size.width, left.right()), (x, right.origin.x));
            assert_eq!(right.right(), SCREEN.right());
        }
    }

    #[test]
    fn two_halves_fill_what_is_free_without_a_gap() {
        assert_eq!(
            Tile::LEFT.area(SCREEN, Split::HALVES),
            Rect::new(100, 0, 500, 800)
        );
        assert_eq!(
            Tile::RIGHT.area(SCREEN, Split::HALVES),
            Rect::new(600, 0, 501, 800)
        );
        assert_eq!(
            Tile::of(Span::Second, Span::Second).area(SCREEN, Split::HALVES),
            Rect::new(600, 400, 501, 400)
        );
        assert!(Tile::LEFT.touches(Edge::Left) && Tile::LEFT.touches(Edge::Top));
        assert!(!Tile::LEFT.touches(Edge::Right));
    }

    #[test]
    fn a_window_steps_from_half_to_quarter_and_back() {
        let went = |from: Placement, toward: &[Edge]| {
            toward
                .iter()
                .fold(from, |placement, edge| match placement.stepped(*edge) {
                    Step::Put(placement) => placement,
                    other => panic!("{other:?}"),
                })
        };
        let (left, floating) = (Placement::Tiled(Tile::LEFT), Placement::Floating);

        assert_eq!(went(floating, &[Edge::Left]), left);
        assert_eq!(went(floating, &[Edge::Left, Edge::Right]), floating);
        assert_eq!(went(left, &[Edge::Top, Edge::Bottom]), left);
        assert_eq!(went(left, &[Edge::Top, Edge::Top]), Placement::Maximized);
        assert_eq!(
            went(left, &[Edge::Bottom, Edge::Right]),
            Placement::Tiled(Tile::of(Span::Second, Span::Second))
        );
        assert_eq!(went(floating, &[Edge::Top, Edge::Bottom]), floating);
        assert_eq!(floating.stepped(Edge::Bottom), Step::Minimize);
        assert_eq!(Placement::Fullscreen.stepped(Edge::Left), Step::Stay);
        assert_eq!(
            left.stepped(Edge::Left),
            Step::PutBeyond(Placement::Tiled(Tile::RIGHT))
        );
    }

    #[test]
    fn an_edge_of_the_screen_gives_a_half_and_a_corner_a_quarter() {
        let beside = |x, y| Placement::beside(Point { x, y }, SCREEN);

        assert_eq!(beside(100, 400), Some(Placement::Tiled(Tile::LEFT)));
        assert_eq!(beside(1100, 400), Some(Placement::Tiled(Tile::RIGHT)));
        assert_eq!(
            beside(103, 20),
            Some(Placement::Tiled(Tile::of(Span::First, Span::First)))
        );
        assert_eq!(beside(600, 2), Some(Placement::Maximized));
        assert_eq!(beside(600, 798), None);
        assert_eq!(beside(600, 400), None);
        assert_eq!(beside(20, 400), None);
    }

    #[test]
    fn a_tile_is_written_by_its_name() {
        for (tile, name) in NAMES {
            assert_eq!(tile.to_string(), name);
            assert_eq!(name.parse(), Ok(tile));
        }

        assert_eq!("middle".parse::<Tile>(), Err(NoTile));
    }
}
