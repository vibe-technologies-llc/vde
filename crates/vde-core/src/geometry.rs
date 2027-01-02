#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub struct Size {
    pub width: i32,
    pub height: i32,
}

impl Size {
    pub const fn even(self) -> Self {
        Self {
            width: self.width & !1,
            height: self.height & !1,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Top,
    Bottom,
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub origin: Point,
    pub size: Size,
}

impl Rect {
    pub const fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self {
            origin: Point { x, y },
            size: Size { width, height },
        }
    }

    pub const fn right(&self) -> i32 {
        self.origin.x.saturating_add(self.size.width)
    }

    pub const fn bottom(&self) -> i32 {
        self.origin.y.saturating_add(self.size.height)
    }

    pub const fn is_empty(&self) -> bool {
        self.size.width <= 0 || self.size.height <= 0
    }

    pub fn holds(&self, point: Point) -> bool {
        (self.origin.x..self.right()).contains(&point.x)
            && (self.origin.y..self.bottom()).contains(&point.y)
    }

    pub const fn contains(&self, other: &Self) -> bool {
        self.origin.x <= other.origin.x
            && self.origin.y <= other.origin.y
            && self.right() >= other.right()
            && self.bottom() >= other.bottom()
    }

    pub const fn meets(&self, other: &Self) -> bool {
        !self.is_empty()
            && !other.is_empty()
            && self.origin.x < other.right()
            && other.origin.x < self.right()
            && self.origin.y < other.bottom()
            && other.origin.y < self.bottom()
    }

    pub fn joined_with(&self, other: &Self) -> Self {
        let origin = Point {
            x: self.origin.x.min(other.origin.x),
            y: self.origin.y.min(other.origin.y),
        };

        Self {
            origin,
            size: Size {
                width: self.right().max(other.right()) - origin.x,
                height: self.bottom().max(other.bottom()) - origin.y,
            },
        }
    }

    pub fn shared_with(&self, other: &Self) -> Option<Self> {
        let left = self.origin.x.max(other.origin.x);
        let top = self.origin.y.max(other.origin.y);

        self.meets(other).then(|| {
            Self::new(
                left,
                top,
                self.right().min(other.right()) - left,
                self.bottom().min(other.bottom()) - top,
            )
        })
    }

    pub const fn inset(&self, by: i32) -> Self {
        Self::new(
            self.origin.x.saturating_add(by),
            self.origin.y.saturating_add(by),
            self.size.width.saturating_sub(by.saturating_mul(2)),
            self.size.height.saturating_sub(by.saturating_mul(2)),
        )
    }

    pub fn without(&self, edge: Edge, thickness: i32) -> Self {
        let mut left = *self;

        match edge {
            Edge::Top | Edge::Bottom => {
                let taken = thickness.clamp(0, self.size.height.max(0));

                left.size.height -= taken;

                if edge == Edge::Top {
                    left.origin.y = left.origin.y.saturating_add(taken);
                }
            }

            Edge::Left | Edge::Right => {
                let taken = thickness.clamp(0, self.size.width.max(0));

                left.size.width -= taken;

                if edge == Edge::Left {
                    left.origin.x = left.origin.x.saturating_add(taken);
                }
            }
        }

        left
    }
}

#[cfg(test)]
mod tests {
    use super::{Edge, Point, Rect, Size};

    #[test]
    fn a_rectangle_holds_its_first_corner_and_not_its_last() {
        let area = Rect::new(10, 20, 30, 40);

        assert!(area.holds(Point { x: 10, y: 20 }));
        assert!(!area.holds(Point { x: 40, y: 60 }));
    }

    #[test]
    fn a_size_is_made_even_by_what_is_over() {
        let size = |width, height| Size { width, height };

        assert_eq!(size(1921, 1081).even(), size(1920, 1080));
        assert_eq!(size(1920, 1080).even(), size(1920, 1080));
        assert_eq!(size(1, 2).even(), size(0, 2));
    }

    #[test]
    fn rectangles_meet_where_they_share_more_than_an_edge() {
        let area = Rect::new(0, 0, 10, 10);

        assert!(area.meets(&Rect::new(9, 9, 10, 10)));
        assert!(!area.meets(&Rect::new(10, 0, 10, 10)));
        assert!(!area.meets(&Rect::new(5, 5, 0, 10)));
        assert_eq!(
            area.shared_with(&Rect::new(4, -5, 20, 8)),
            Some(Rect::new(4, 0, 6, 3))
        );
        assert_eq!(area.shared_with(&Rect::new(10, 0, 10, 10)), None);
    }

    #[test]
    fn a_reserved_edge_leaves_the_rest_of_the_area() {
        let area = Rect::new(0, 0, 100, 50);

        assert_eq!(area.without(Edge::Top, 10), Rect::new(0, 10, 100, 40));
        assert_eq!(area.without(Edge::Bottom, 10), Rect::new(0, 0, 100, 40));
        assert_eq!(area.without(Edge::Left, 10), Rect::new(10, 0, 90, 50));
        assert_eq!(area.without(Edge::Right, 10), Rect::new(0, 0, 90, 50));
    }

    #[test]
    fn an_edge_thicker_than_the_area_leaves_nothing_and_never_less() {
        let area = Rect::new(0, 0, 100, 50);

        assert_eq!(area.without(Edge::Top, 80), Rect::new(0, 50, 100, 0));
        assert_eq!(area.without(Edge::Top, -5), area);
    }
}
