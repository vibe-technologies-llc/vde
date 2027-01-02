use crate::geometry::{Point, Rect};

const SIDES: [Side; 4] = [Side::Right, Side::Left, Side::Below, Side::Above];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    Left,
    Right,
    Above,
    Below,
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

    const fn shares_with(self, other: Self) -> bool {
        self.from < other.until() && other.from < self.until()
    }

    fn passable_beside(self, other: Self) -> (i32, i32) {
        const PASSAGE: i32 = 80;

        let passage = PASSAGE.min(self.length / 2).min(other.length / 2);

        (other.from - self.length + passage, other.until() - passage)
    }
}

pub fn mended(wished: &[Rect]) -> Vec<Rect> {
    let mut areas = parted(&within_reach(wished));

    for _ in 1..areas.len() {
        let groups = groups_of(&areas);
        let Some((group, by)) = shortest_way(&areas, &groups) else {
            break;
        };

        for (area, of) in areas.iter_mut().zip(&groups) {
            if *of == group {
                *area = moved(*area, by);
            }
        }
    }

    within_reach(&areas)
}

pub fn touch(one: Rect, other: Rect) -> bool {
    let (across, down) = (Span::across(one), Span::down(one));
    let (other_across, other_down) = (Span::across(other), Span::down(other));
    let meets_end_to_end =
        |one: Span, other: Span| one.until() == other.from || other.until() == one.from;

    meets_end_to_end(across, other_across) && down.shares_with(other_down)
        || meets_end_to_end(down, other_down) && across.shares_with(other_across)
}

fn within_reach(areas: &[Rect]) -> Vec<Rect> {
    const FARTHEST: i64 = 1 << 24;

    let least = |from: fn(&Rect) -> i32| areas.iter().map(from).min().unwrap_or_default();
    let (left, top) = (least(|area| area.origin.x), least(|area| area.origin.y));
    let brought = |at: i32, from: i32| (i64::from(at) - i64::from(from)).min(FARTHEST) as i32;

    areas
        .iter()
        .map(|area| Rect {
            origin: Point {
                x: brought(area.origin.x, left),
                y: brought(area.origin.y, top),
            },
            ..*area
        })
        .collect()
}

fn parted(wished: &[Rect]) -> Vec<Rect> {
    let mut order: Vec<usize> = (0..wished.len()).collect();

    order.sort_by_key(|at| {
        let Rect { origin, size } = wished[*at];

        (origin.x, origin.y, size.width, size.height)
    });

    let mut placed: Vec<(usize, Rect)> = Vec::new();

    for at in order {
        placed.push((at, pushed_clear(at, wished, &placed)));
    }

    placed.sort_by_key(|(at, _)| *at);
    placed.into_iter().map(|(_, area)| area).collect()
}

fn pushed_clear(at: usize, wished: &[Rect], placed: &[(usize, Rect)]) -> Rect {
    let mut area = wished[at];

    for _ in 0..=placed.len() {
        let Some((other, in_the_way)) = placed.iter().find(|(_, other)| other.meets(&area)) else {
            return area;
        };

        area = flush(area, side_of(wished[at], wished[*other]), *in_the_way);
    }

    placed
        .iter()
        .map(|(_, other)| *other)
        .max_by_key(Rect::right)
        .map_or(area, |last| Rect {
            origin: Point {
                x: last.right(),
                y: last.origin.y,
            },
            ..area
        })
}

fn side_of(area: Rect, other: Rect) -> Side {
    let share = |away: i32, length: i32| f64::from(away) / f64::from(length.max(1));
    let right = area.origin.x - other.origin.x;
    let below = area.origin.y - other.origin.y;

    let stands_out = |side: Side| match side {
        Side::Right => share(right, other.size.width),
        Side::Left => share(-right, area.size.width),
        Side::Below => share(below, other.size.height),
        Side::Above => share(-below, area.size.height),
    };

    SIDES
        .into_iter()
        .min_by(|one, another| stands_out(*another).total_cmp(&stands_out(*one)))
        .unwrap_or(Side::Right)
}

const fn flush(area: Rect, side: Side, other: Rect) -> Rect {
    let Point { x, y } = area.origin;

    Rect {
        origin: match side {
            Side::Left => Point {
                x: other.origin.x - area.size.width,
                y,
            },
            Side::Right => Point {
                x: other.right(),
                y,
            },
            Side::Above => Point {
                x,
                y: other.origin.y - area.size.height,
            },
            Side::Below => Point {
                x,
                y: other.bottom(),
            },
        },
        ..area
    }
}

const fn moved(area: Rect, by: Point) -> Rect {
    Rect {
        origin: Point {
            x: area.origin.x + by.x,
            y: area.origin.y + by.y,
        },
        ..area
    }
}

fn groups_of(areas: &[Rect]) -> Vec<usize> {
    let mut groups: Vec<usize> = (0..areas.len()).collect();

    for one in 0..areas.len() {
        for other in 0..one {
            let (kept, given_up) = (groups[other], groups[one]);

            if kept != given_up && touch(areas[one], areas[other]) {
                for group in &mut groups {
                    if *group == given_up {
                        *group = kept;
                    }
                }
            }
        }
    }

    groups
}

fn shortest_way(areas: &[Rect], groups: &[usize]) -> Option<(usize, Point)> {
    let corner = |at: usize| (areas[at].origin.x, areas[at].origin.y);
    let stays = groups[(0..areas.len()).min_by_key(|at| corner(*at))?];

    let is_free = |group: usize, by: Point| {
        let of = |is_moving: bool| {
            areas
                .iter()
                .zip(groups)
                .filter(move |(_, of)| (**of == group) == is_moving)
                .map(|(area, _)| *area)
        };

        of(true).all(|area| of(false).all(|other| !other.meets(&moved(area, by))))
    };

    (0..areas.len())
        .filter(|at| groups[*at] != stays)
        .flat_map(|at| {
            (0..areas.len())
                .filter(move |other| groups[*other] != groups[at])
                .flat_map(move |other| ways_beside(at, other, areas, groups))
                .map(move |by| (at, by))
        })
        .filter(|(at, by)| is_free(groups[*at], *by))
        .min_by_key(|(at, by)| (squared(*by), corner(*at), by.x, by.y))
        .map(|(at, by)| (groups[at], by))
}

fn ways_beside(at: usize, other: usize, areas: &[Rect], groups: &[usize]) -> Vec<Point> {
    let (area, beside) = (areas[at], areas[other]);

    SIDES
        .into_iter()
        .flat_map(|side| {
            let along: fn(Rect) -> Span = match side {
                Side::Left | Side::Right => Span::down,
                Side::Above | Side::Below => Span::across,
            };
            let to = flush(area, side, beside).origin;
            let own = along(area);

            let (first, last) = own.passable_beside(along(beside));
            let past_the_others = areas
                .iter()
                .zip(groups)
                .filter(|(_, group)| **group != groups[at])
                .flat_map(move |(past, _)| {
                    let past = along(*past);

                    [past.from - own.length, past.until()]
                });

            std::iter::once(own.from)
                .chain(past_the_others)
                .map(move |from| from.clamp(first, last))
                .map(move |from| {
                    let to = match side {
                        Side::Left | Side::Right => Point { y: from, ..to },
                        Side::Above | Side::Below => Point { x: from, ..to },
                    };

                    Point {
                        x: to.x - area.origin.x,
                        y: to.y - area.origin.y,
                    }
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

fn squared(by: Point) -> i64 {
    let (x, y) = (i64::from(by.x), i64::from(by.y));

    x * x + y * y
}

#[cfg(test)]
mod tests {
    use super::{mended, touch};
    use crate::geometry::Rect;

    fn hang_together(areas: &[Rect]) -> bool {
        let mut reached = vec![0];
        let mut next = 0;

        while let Some(at) = reached.get(next).copied() {
            next += 1;

            let found: Vec<usize> = (0..areas.len())
                .filter(|other| !reached.contains(other) && touch(areas[at], areas[*other]))
                .collect();

            reached.extend(found);
        }

        reached.len() == areas.len()
    }

    fn overlap(areas: &[Rect]) -> bool {
        areas
            .iter()
            .enumerate()
            .any(|(at, area)| areas[at + 1..].iter().any(|other| area.meets(other)))
    }

    #[test]
    fn screens_that_hang_together_stay_as_they_are() {
        let areas = [
            Rect::new(0, 200, 2560, 1440),
            Rect::new(2560, 0, 1080, 1920),
            Rect::new(600, 1640, 1707, 960),
        ];

        assert_eq!(mended(&areas), areas);
        assert_eq!(mended(&[]), []);
    }

    #[test]
    fn the_gap_of_a_screen_that_is_gone_is_closed() {
        let wished = [
            Rect::new(0, 0, 2560, 1440),
            Rect::new(4480, 360, 1920, 1080),
        ];

        assert_eq!(
            mended(&wished),
            [
                Rect::new(0, 0, 2560, 1440),
                Rect::new(2560, 360, 1920, 1080)
            ]
        );
    }

    #[test]
    fn screens_that_belong_together_are_moved_up_together() {
        let wished = [
            Rect::new(0, 0, 1920, 1080),
            Rect::new(3840, 0, 1920, 1080),
            Rect::new(4000, -1440, 2560, 1440),
        ];

        assert_eq!(
            mended(&wished),
            [
                Rect::new(0, 1440, 1920, 1080),
                Rect::new(1920, 1440, 1920, 1080),
                Rect::new(2080, 0, 2560, 1440),
            ]
        );
    }

    #[test]
    fn screens_that_touch_at_a_corner_alone_get_an_edge_to_pass() {
        let areas = mended(&[
            Rect::new(0, 0, 1920, 1080),
            Rect::new(1920, 1080, 1920, 1080),
        ]);

        assert!(hang_together(&areas), "{areas:?}");
        assert!(!overlap(&areas), "{areas:?}");
    }

    #[test]
    fn a_screen_that_grew_pushes_the_others_on_to_the_side_they_were() {
        let row = [
            Rect::new(0, 0, 2560, 1440),
            Rect::new(1280, 0, 1920, 1080),
            Rect::new(3200, 0, 1707, 960),
        ];
        let column = [Rect::new(0, 0, 2560, 1440), Rect::new(0, 720, 1920, 1080)];

        assert_eq!(
            mended(&row),
            [
                Rect::new(0, 0, 2560, 1440),
                Rect::new(2560, 0, 1920, 1080),
                Rect::new(4480, 0, 1707, 960),
            ]
        );
        assert_eq!(
            mended(&column),
            [Rect::new(0, 0, 2560, 1440), Rect::new(0, 1440, 1920, 1080)]
        );
    }

    #[test]
    fn a_screen_that_shrank_draws_its_neighbour_near() {
        let wished = [Rect::new(0, 0, 1280, 720), Rect::new(2560, 0, 1920, 1080)];

        assert_eq!(mended(&wished)[1], Rect::new(1280, 0, 1920, 1080));
    }

    #[test]
    fn whatever_is_wished_nothing_overlaps_and_all_hang_together_in_one_way() {
        const SIZES: [(i32, i32); 5] = [
            (2560, 1440),
            (1920, 1080),
            (1707, 960),
            (1080, 1920),
            (3072, 1728),
        ];

        let mut seed = 7_u32;

        let mut drawn = |most: u32| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) % most
        };

        for _ in 0..4000 {
            let count = 2 + drawn(4) as usize;
            let wished: Vec<Rect> = (0..count)
                .map(|_| {
                    let (width, height) = SIZES[drawn(5) as usize];
                    let place = |drawn: u32| drawn as i32 * 320 - 4000;

                    Rect::new(place(drawn(25)), place(drawn(25)), width, height)
                })
                .collect();
            let areas = mended(&wished);

            assert!(!overlap(&areas), "{wished:?} {areas:?}");
            assert!(hang_together(&areas), "{wished:?} {areas:?}");
            assert_eq!(mended(&areas), areas, "{wished:?}");

            let sizes = |areas: &[Rect]| areas.iter().map(|area| area.size).collect::<Vec<_>>();

            assert_eq!(sizes(&areas), sizes(&wished));
        }
    }

    #[test]
    fn places_beyond_all_bounds_are_brought_near() {
        let wished = [
            Rect::new(i32::MIN, i32::MAX, 1920, 1080),
            Rect::new(i32::MAX, i32::MIN, 1920, 1080),
            Rect::new(i32::MAX, i32::MAX, 1920, 1080),
        ];
        let areas = mended(&wished);

        assert!(hang_together(&areas), "{areas:?}");
        assert!(!overlap(&areas), "{areas:?}");
    }
}
