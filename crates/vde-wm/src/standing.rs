use vde_core::{Point, Rect, Size, mending::mended};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Beside {
    Left,
    Right,
    Above,
    Below,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stand<'a> {
    #[default]
    InTurn,
    Beside(Beside, &'a str),
    At(Point),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Standing<'a> {
    pub name: &'a str,
    pub size: Size,
    pub stands: Stand<'a>,
}

pub fn stood(screens: &[Standing<'_>]) -> Vec<Rect> {
    let mut found: Vec<Option<Rect>> = vec![None; screens.len()];

    for (found, screen) in found.iter_mut().zip(screens) {
        if let Stand::At(origin) = screen.stands {
            *found = Some(Rect {
                origin,
                size: screen.size,
            });
        }
    }

    while let Some(next) = next_to_stand(screens, &found) {
        let screen = &screens[next];
        let neighbour = match screen.stands {
            Stand::Beside(side, other) => {
                place_of(screens, &found, other).map(|area| beside(area, side, screen.size))
            }

            _ => None,
        };

        found[next] = Some(neighbour.unwrap_or_else(|| after_all(&found, screen.size)));
    }

    let areas: Vec<Rect> = found.into_iter().flatten().collect();

    mended(&areas)
}

fn next_to_stand(screens: &[Standing<'_>], found: &[Option<Rect>]) -> Option<usize> {
    let open = || (0..screens.len()).filter(|at| found[*at].is_none());

    open()
        .find(|at| match screens[*at].stands {
            Stand::Beside(_, other) => place_of(screens, found, other).is_some(),
            _ => true,
        })
        .or_else(|| open().next())
}

fn place_of(screens: &[Standing<'_>], found: &[Option<Rect>], name: &str) -> Option<Rect> {
    let at = screens.iter().position(|screen| screen.name == name)?;

    found[at]
}

fn after_all(found: &[Option<Rect>], size: Size) -> Rect {
    let last = found
        .iter()
        .flatten()
        .max_by_key(|area| area.right())
        .copied()
        .unwrap_or_default();

    beside(last, Beside::Right, size)
}

const fn beside(area: Rect, side: Beside, size: Size) -> Rect {
    let Point { x, y } = area.origin;

    Rect {
        origin: match side {
            Beside::Left => Point {
                x: x.saturating_sub(size.width),
                y,
            },
            Beside::Right => Point { x: area.right(), y },
            Beside::Above => Point {
                x,
                y: y.saturating_sub(size.height),
            },
            Beside::Below => Point {
                x,
                y: area.bottom(),
            },
        },
        size,
    }
}

#[cfg(test)]
mod tests {
    use vde_core::{Point, Rect, Size};

    use super::{Beside, Stand, Standing, stood};

    const SIZE: Size = Size {
        width: 100,
        height: 80,
    };

    fn screen<'a>(name: &'a str, stands: Stand<'a>) -> Standing<'a> {
        Standing {
            name,
            size: SIZE,
            stands,
        }
    }

    fn corners(screens: &[Standing<'_>]) -> Vec<(i32, i32)> {
        stood(screens)
            .iter()
            .map(|area| (area.origin.x, area.origin.y))
            .collect()
    }

    #[test]
    fn screens_nobody_placed_stand_in_a_row() {
        let row = ["A", "B", "C"].map(|name| screen(name, Stand::InTurn));

        assert_eq!(corners(&row), [(0, 0), (100, 0), (200, 0)]);
        assert_eq!(stood(&[]), Vec::<Rect>::new());
    }

    #[test]
    fn a_screen_stands_where_it_was_said_whichever_comes_first() {
        let screens = [
            screen("A", Stand::Beside(Beside::Below, "B")),
            screen("B", Stand::Beside(Beside::Left, "C")),
            screen("C", Stand::InTurn),
        ];

        assert_eq!(corners(&screens), [(0, 80), (0, 0), (100, 0)]);
    }

    #[test]
    fn screens_that_wait_for_each_other_stand_all_the_same() {
        let screens = [
            screen("A", Stand::Beside(Beside::Right, "B")),
            screen("B", Stand::Beside(Beside::Above, "A")),
            screen("C", Stand::Beside(Beside::Right, "gone")),
        ];
        let areas = stood(&screens);

        assert_eq!(areas.len(), 3);

        for (at, area) in areas.iter().enumerate() {
            assert!(areas[at + 1..].iter().all(|other| !area.meets(other)));
        }
    }

    #[test]
    fn a_place_left_of_everything_moves_everything() {
        let screens = [
            screen("A", Stand::InTurn),
            screen("B", Stand::At(Point { x: -100, y: -40 })),
        ];

        assert_eq!(corners(&screens)[1], (0, 0));
    }

    #[test]
    fn a_screen_turned_off_between_two_others_leaves_no_gap_and_finds_its_place_again() {
        let all = [
            screen("A", Stand::At(Point { x: 0, y: 0 })),
            screen("B", Stand::At(Point { x: 100, y: 0 })),
            screen("C", Stand::At(Point { x: 200, y: 20 })),
        ];

        assert_eq!(corners(&all), [(0, 0), (100, 0), (200, 20)]);
        assert_eq!(corners(&[all[0], all[2]]), [(0, 0), (100, 20)]);
        assert_eq!(corners(&all), [(0, 0), (100, 0), (200, 20)]);
    }

    #[test]
    fn a_screen_of_another_scale_neither_covers_its_neighbours_nor_parts_from_them() {
        let placed = |width, height| {
            let wide = Standing {
                size: Size { width, height },
                ..screen("B", Stand::At(Point { x: 100, y: 0 }))
            };

            corners(&[
                screen("A", Stand::At(Point { x: 0, y: 0 })),
                wide,
                screen("C", Stand::At(Point { x: 200, y: 0 })),
            ])
        };

        assert_eq!(placed(100, 80), [(0, 0), (100, 0), (200, 0)]);
        assert_eq!(placed(150, 120), [(0, 0), (100, 0), (250, 0)]);
        assert_eq!(placed(67, 54), [(0, 0), (100, 0), (167, 0)]);
    }

    #[test]
    fn two_screens_wished_at_one_place_stand_side_by_side() {
        let screens = ["A", "B"].map(|name| screen(name, Stand::At(Point::default())));

        assert_eq!(corners(&screens), [(0, 0), (100, 0)]);
    }
}
