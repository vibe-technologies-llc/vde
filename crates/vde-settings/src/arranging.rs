use vde_core::{Point, Rect, Size};
use vde_toolkit::Towards;

use crate::words;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Guide {
    pub from: Point,
    pub to: Point,
    pub lies_in_the_middle: bool,
}

#[derive(Clone, Copy, Debug)]
struct Span {
    from: i32,
    length: i32,
}

impl Span {
    const fn across(area: Rect) -> Self {
        Self {
            from: area.origin.x,
            length: area.size.width,
        }
    }

    const fn down(area: Rect) -> Self {
        Self {
            from: area.origin.y,
            length: area.size.height,
        }
    }

    const fn until(self) -> i32 {
        self.from + self.length
    }

    const fn lined_up(self, length: i32) -> [i32; 3] {
        [
            self.from,
            self.from + (self.length - length) / 2,
            self.until() - length,
        ]
    }

    fn lined_up_with(self, other: Self) -> Option<(i32, bool)> {
        let middle = |span: Self| span.from + span.length / 2;

        if self.from == other.from {
            Some((self.from, false))
        } else if self.until() == other.until() {
            Some((self.until(), false))
        } else {
            other
                .lined_up(self.length)
                .contains(&self.from)
                .then(|| (middle(other), true))
        }
    }
}

pub fn landing(area: Rect, others: &[Rect], reach: i32) -> Option<Point> {
    let Point { x, y } = area.origin;
    let Size { width, height } = area.size;

    let places = |span: fn(Rect) -> Span, beside: Rect| {
        let (own, beside) = (span(area), span(beside));
        let others: Vec<Span> = others.iter().map(|other| span(*other)).collect();

        places_along(own, beside, &others, reach)
    };

    others
        .iter()
        .flat_map(|other| {
            let beside = places(Span::down, *other)
                .into_iter()
                .flat_map(|(wished, y)| {
                    [other.origin.x - width, other.right()]
                        .map(|x| (Point { x, y: wished }, Point { x, y }))
                });
            let above_or_below =
                places(Span::across, *other)
                    .into_iter()
                    .flat_map(|(wished, x)| {
                        [other.origin.y - height, other.bottom()]
                            .map(|y| (Point { x: wished, y }, Point { x, y }))
                    });

            beside.chain(above_or_below).collect::<Vec<_>>()
        })
        .filter(|(_, at)| is_free(*at, area.size, others))
        .min_by_key(|(wished, _)| {
            let (across, down) = (i64::from(wished.x - x), i64::from(wished.y - y));

            across * across + down * down
        })
        .map(|(_, at)| at)
}

pub const fn drawn_to(from: Point, lands: Point, reach: i32) -> Point {
    const fn drawn(from: i32, to: i32, reach: i32) -> i32 {
        if (to - from).abs() <= reach { to } else { from }
    }

    Point {
        x: drawn(from.x, lands.x, reach),
        y: drawn(from.y, lands.y, reach),
    }
}

fn places_along(own: Span, beside: Span, others: &[Span], reach: i32) -> Vec<(i32, i32)> {
    const PASSAGE: i32 = 80;

    let passage = PASSAGE.min(own.length / 2).min(beside.length / 2);
    let first = beside.from - own.length + passage;
    let last = beside.until() - passage;

    let nearest = own.from.clamp(first, last);

    let lined_up = others
        .iter()
        .flat_map(|other| other.lined_up(own.length))
        .filter(|at| (first..=last).contains(at) && (at - nearest).abs() <= reach)
        .min_by_key(|at| (at - nearest).abs());
    let past_the_others = others
        .iter()
        .flat_map(|other| [other.from - own.length, other.until()])
        .map(|at| at.clamp(first, last))
        .map(|at| (at, at));

    lined_up
        .map(|at| (nearest, at))
        .into_iter()
        .chain([(nearest, nearest)])
        .chain(past_the_others)
        .collect()
}

fn is_free(origin: Point, size: Size, others: &[Rect]) -> bool {
    let area = Rect { origin, size };

    !others.iter().any(|other| other.meets(&area))
}

pub fn next_beside(area: Rect, others: &[Rect], towards: Towards) -> Option<Point> {
    const ASIDE_COUNTS: i64 = 3;

    let Size { width, height } = area.size;

    others
        .iter()
        .flat_map(|other| {
            let beside = Span::down(*other)
                .lined_up(height)
                .into_iter()
                .flat_map(|y| [other.origin.x - width, other.right()].map(|x| Point { x, y }));
            let above_or_below = Span::across(*other)
                .lined_up(width)
                .into_iter()
                .flat_map(|x| [other.origin.y - height, other.bottom()].map(|y| Point { x, y }));

            beside.chain(above_or_below)
        })
        .filter(|at| is_free(*at, area.size, others))
        .filter_map(|at| {
            let (x, y) = (at.x - area.origin.x, at.y - area.origin.y);

            let (along, aside) = match towards {
                Towards::Left => (-x, y),
                Towards::Right => (x, y),
                Towards::Up => (-y, x),
                Towards::Down => (y, x),
            };

            (along > 0).then(|| (i64::from(along) + ASIDE_COUNTS * i64::from(aside.abs()), at))
        })
        .min_by_key(|(far, at)| (*far, at.x, at.y))
        .map(|(_, at)| at)
}

pub fn guides(area: Rect, others: &[Rect]) -> Vec<Guide> {
    let level = line_shared(area, others, Span::down, Span::across);
    let upright = line_shared(area, others, Span::across, Span::down).map(|guide| Guide {
        from: turned(guide.from),
        to: turned(guide.to),
        ..guide
    });

    level.into_iter().chain(upright).collect()
}

const fn turned(Point { x, y }: Point) -> Point {
    Point { x: y, y: x }
}

fn line_shared(
    area: Rect,
    others: &[Rect],
    lined_up: fn(Rect) -> Span,
    along: fn(Rect) -> Span,
) -> Option<Guide> {
    let own = along(area);
    let shared = |other: &Rect| {
        lined_up(area)
            .lined_up_with(lined_up(*other))
            .map(|line| (line, along(*other)))
    };
    let apart = |other: Span| {
        (other.from - own.until())
            .max(own.from - other.until())
            .max(0)
    };

    others
        .iter()
        .filter_map(shared)
        .min_by_key(|(_, other)| apart(*other))
        .map(|((y, lies_in_the_middle), other)| Guide {
            from: Point {
                x: own.from.min(other.from),
                y,
            },
            to: Point {
                x: own.until().max(other.until()),
                y,
            },
            lies_in_the_middle,
        })
}

pub fn apart(one: Rect, two: Rect) -> i64 {
    let across = i64::from(
        (two.origin.x - one.right())
            .max(one.origin.x - two.right())
            .max(0),
    );
    let down = i64::from(
        (two.origin.y - one.bottom())
            .max(one.origin.y - two.bottom())
            .max(0),
    );

    across * across + down * down
}

pub fn stands_to((area, screen): (Rect, &str), (other, name): (Rect, &str)) -> String {
    let is_aside = area.right() <= other.origin.x || area.origin.x >= other.right();
    let span: fn(Rect) -> Span = if is_aside { Span::down } else { Span::across };
    let (own, against) = (span(area), span(other));

    let starts = own.from == against.from;
    let middles = against.lined_up(own.length)[1] == own.from;
    let ends = own.until() == against.until();

    if is_aside {
        let is_left = area.right() <= other.origin.x;

        match (is_left, starts, middles, ends) {
            (true, true, ..) => words::screens_left_tops_level(name, screen),
            (true, _, true, _) => words::screens_left_middles_level(name, screen),
            (true, .., true) => words::screens_left_bottoms_level(name, screen),
            (true, ..) => words::screens_left(name, screen),
            (false, true, ..) => words::screens_right_tops_level(name, screen),
            (false, _, true, _) => words::screens_right_middles_level(name, screen),
            (false, .., true) => words::screens_right_bottoms_level(name, screen),
            (false, ..) => words::screens_right(name, screen),
        }
    } else {
        let is_above = area.bottom() <= other.origin.y;

        match (is_above, starts, middles, ends) {
            (true, true, ..) => words::screens_above_lefts_level(name, screen),
            (true, _, true, _) => words::screens_above_middles_level(name, screen),
            (true, .., true) => words::screens_above_rights_level(name, screen),
            (true, ..) => words::screens_above(name, screen),
            (false, true, ..) => words::screens_below_lefts_level(name, screen),
            (false, _, true, _) => words::screens_below_middles_level(name, screen),
            (false, .., true) => words::screens_below_rights_level(name, screen),
            (false, ..) => words::screens_below(name, screen),
        }
    }
}

#[cfg(test)]
mod tests {
    use vde_core::{Point, Rect, mending::touch};

    use super::{Guide, drawn_to, guides, landing};

    const REACH: i32 = 100;

    #[test]
    fn a_screen_let_go_of_lies_against_the_nearest_edge_of_another() {
        let first = Rect::new(0, 0, 2560, 1440);

        for (dropped, at) in [
            (Rect::new(2700, 330, 1920, 1080), (2560, 360)),
            (Rect::new(2700, 250, 1920, 1080), (2560, 180)),
            (Rect::new(2700, 600, 1920, 1080), (2560, 600)),
            (Rect::new(-2300, 20, 1920, 1080), (-1920, 0)),
            (Rect::new(400, 1300, 1920, 1080), (320, 1440)),
            (Rect::new(700, -900, 1920, 1080), (640, -1080)),
            (Rect::new(4000, 4000, 1920, 1080), (2480, 1440)),
        ] {
            let put = landing(dropped, &[first], REACH).unwrap();

            assert_eq!((put.x, put.y), at, "{dropped:?}");
        }
    }

    #[test]
    fn a_screen_lands_in_the_gap_it_was_pulled_from_and_over_no_other() {
        let others = [Rect::new(0, 0, 2560, 1440), Rect::new(4480, 0, 1707, 960)];
        let back = landing(Rect::new(2600, 30, 1920, 1080), &others, REACH).unwrap();

        assert_eq!(back, Point { x: 2560, y: 0 });

        for x in (-4000..8000).step_by(170) {
            for y in (-3000..3000).step_by(130) {
                let held = Rect::new(x, y, 1920, 1080);
                let origin = landing(held, &others, REACH).unwrap();

                let lies = Rect { origin, ..held };

                assert!(others.iter().all(|other| !other.meets(&lies)), "{held:?}");
                assert!(others.iter().any(|other| touch(*other, lies)), "{held:?}");
            }
        }
    }

    #[test]
    fn a_screen_follows_the_hand_until_it_is_near_where_it_lands() {
        let lands = Point { x: 2560, y: 0 };

        assert_eq!(
            drawn_to(Point { x: 2900, y: 300 }, lands, REACH),
            Point { x: 2900, y: 300 }
        );
        assert_eq!(
            drawn_to(Point { x: 2900, y: -60 }, lands, REACH),
            Point { x: 2900, y: 0 }
        );
        assert_eq!(drawn_to(Point { x: 2500, y: 60 }, lands, REACH), lands);
    }

    #[test]
    fn what_lines_up_is_marked_by_a_line_along_both() {
        let first = Rect::new(0, 0, 2560, 1440);
        let line = |from: (i32, i32), to: (i32, i32), lies_in_the_middle| Guide {
            lies_in_the_middle,
            from: Point {
                x: from.0,
                y: from.1,
            },
            to: Point { x: to.0, y: to.1 },
        };

        for (area, found) in [
            (
                Rect::new(2560, 0, 1920, 1080),
                vec![line((0, 0), (4480, 0), false)],
            ),
            (
                Rect::new(2560, 360, 1920, 1080),
                vec![line((0, 1440), (4480, 1440), false)],
            ),
            (
                Rect::new(2560, 180, 1920, 1080),
                vec![line((0, 720), (4480, 720), true)],
            ),
            (
                Rect::new(320, 1440, 1920, 1080),
                vec![line((1280, 0), (1280, 2520), true)],
            ),
            (Rect::new(2560, 200, 1920, 1080), vec![]),
        ] {
            assert_eq!(guides(area, &[first]), found);
        }
    }
}
