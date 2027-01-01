use std::ops::Deref;

use vde_core::{Pixels, Point, Rect, Size, scaled};
use vde_toolkit::config::LastPart;

use crate::marks::At;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Density {
    across: f64,
    down: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Seen {
    pub name: String,
    pub at: Rect,
    pub pixels: Size,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub name: String,
    pub area: Rect,
    pub pixels: Size,
    density: Density,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Screens {
    placed: Vec<Placed>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Piece {
    pub screen: usize,
    pub from: Rect,
    pub to: Rect,
}

impl Density {
    const fn even(both: f64) -> Self {
        Self {
            across: both,
            down: both,
        }
    }

    const fn or_denser(self, other: Self) -> Self {
        Self {
            across: self.across.max(other.across),
            down: self.down.max(other.down),
        }
    }

    fn undone(self) -> Self {
        Self {
            across: self.across.recip(),
            down: self.down.recip(),
        }
    }
}

impl Placed {
    fn pixels_of(&self, part: Rect) -> Rect {
        let whole = Rect::new(0, 0, self.pixels.width, self.pixels.height);

        self.away_from_its_corner(part)
            .shared_with(&whole)
            .unwrap_or_default()
    }

    fn away_from_its_corner(&self, part: Rect) -> Rect {
        let within = Rect::new(
            part.origin.x - self.area.origin.x,
            part.origin.y - self.area.origin.y,
            part.size.width,
            part.size.height,
        );

        times(within, self.density)
    }

    fn desk_of(&self, part: Rect) -> Rect {
        let within = times(part, self.density.undone());

        Rect::new(
            self.area.origin.x + within.origin.x,
            self.area.origin.y + within.origin.y,
            within.size.width,
            within.size.height,
        )
    }
}

impl Screens {
    pub fn laid_out(seen: &[Seen]) -> Self {
        let logical_width = |seen: &Seen| f64::from(seen.at.size.width.max(1));
        let of_pixels = |seen: &Seen| f64::from(seen.pixels.width) / logical_width(seen);
        let densest = seen.iter().map(of_pixels).fold(0.0, f64::max).max(0.1);

        let left = seen.iter().map(|seen| seen.at.origin.x).min().unwrap_or(0);
        let top = seen.iter().map(|seen| seen.at.origin.y).min().unwrap_or(0);

        let mut placed: Vec<_> = seen
            .iter()
            .map(|seen| {
                let is_densest = (of_pixels(seen) - densest).abs() < 0.001;
                let from_the_corner = Rect::new(
                    seen.at.origin.x - left,
                    seen.at.origin.y - top,
                    seen.at.size.width,
                    seen.at.size.height,
                );
                let mut area = times(from_the_corner, Density::even(densest));

                if is_densest {
                    area.size = seen.pixels;
                }

                let along = |pixels: i32, units: i32| f64::from(pixels) / f64::from(units.max(1));

                Placed {
                    name: seen.name.clone(),
                    area,
                    pixels: seen.pixels,
                    density: Density {
                        across: along(seen.pixels.width, area.size.width),
                        down: along(seen.pixels.height, area.size.height),
                    },
                }
            })
            .collect();

        meet_as_they_do(&mut placed, seen);
        Self { placed }
    }

    pub const fn count(&self) -> usize {
        self.placed.len()
    }

    pub fn get(&self, screen: usize) -> &Placed {
        &self.placed[screen]
    }

    pub fn area(&self, screen: usize) -> Rect {
        self.placed[screen].area
    }

    pub fn on_the_desk(&self, screen: usize, pixels: Rect) -> Rect {
        self.placed[screen].desk_of(pixels)
    }

    pub fn whole(&self) -> Size {
        Size {
            width: self
                .placed
                .iter()
                .map(|screen| screen.area.right())
                .max()
                .unwrap_or(0),
            height: self
                .placed
                .iter()
                .map(|screen| screen.area.bottom())
                .max()
                .unwrap_or(0),
        }
    }

    pub fn everything(&self) -> Rect {
        let Size { width, height } = self.whole();

        Rect::new(0, 0, width, height)
    }

    pub fn largest(&self) -> Size {
        self.placed
            .iter()
            .map(|screen| screen.area.size)
            .max_by_key(|size| i64::from(size.width) * i64::from(size.height))
            .unwrap_or_default()
    }

    pub fn touched(&self, part: Rect) -> impl Iterator<Item = (usize, Rect)> {
        self.placed
            .iter()
            .enumerate()
            .filter_map(move |(screen, placed)| {
                let shared = placed.area.shared_with(&part)?;

                (!shared.is_empty()).then_some((screen, shared))
            })
    }

    pub fn touches(&self, part: Rect) -> bool {
        self.touched(part).next().is_some()
    }

    pub fn main_of(&self, part: Rect) -> Option<usize> {
        let mut largest = None;

        for (screen, shared) in self.touched(part) {
            let room = i64::from(shared.size.width) * i64::from(shared.size.height);

            if largest.is_none_or(|(_, most)| room > most) {
                largest = Some((screen, room));
            }
        }

        largest.map(|(screen, _)| screen)
    }

    pub fn holding(&self, at: At) -> Option<usize> {
        let at = Point {
            x: at.x.floor() as i32,
            y: at.y.floor() as i32,
        };

        self.placed.iter().position(|screen| screen.area.holds(at))
    }

    fn density(&self, part: Rect) -> Density {
        self.touched(part)
            .map(|(screen, _)| self.placed[screen].density)
            .reduce(Density::or_denser)
            .unwrap_or(Density::even(1.0))
    }

    pub fn seen_on(&self, part: Rect) -> (usize, Rect) {
        let corner = At::new(part.origin.x as f32, part.origin.y as f32);
        let screen = self
            .holding(corner)
            .or_else(|| self.main_of(part))
            .unwrap_or_default();

        (screen, self.placed[screen].away_from_its_corner(part))
    }

    pub fn number_of(&self, screen: usize) -> usize {
        let place = |screen: usize| {
            let Point { x, y } = self.placed[screen].area.origin;

            (x, y, screen)
        };

        1 + (0..self.count())
            .filter(|other| place(*other) < place(screen))
            .count()
    }

    pub fn step(&self, part: Rect) -> i32 {
        (self.density(part).across.recip().round() as i32).max(1)
    }

    pub fn size_of(&self, part: Rect) -> Size {
        times(part, self.density(part)).size
    }

    pub fn pieces(&self, part: Rect) -> Vec<Piece> {
        let density = self.density(part);
        let within = times(part, density);

        self.touched(part)
            .filter_map(|(screen, shared)| {
                let on_the_picture = times(shared, density);
                let piece = Piece {
                    screen,
                    from: self.placed[screen].pixels_of(shared),
                    to: Rect::new(
                        on_the_picture.origin.x - within.origin.x,
                        on_the_picture.origin.y - within.origin.y,
                        on_the_picture.size.width,
                        on_the_picture.size.height,
                    ),
                };

                (!piece.from.is_empty() && !piece.to.is_empty()).then_some(piece)
            })
            .collect()
    }

    pub fn picture<Held: Deref<Target = [u8]>>(
        &self,
        part: Rect,
        pictures: &[&Pixels<Held>],
    ) -> Pixels {
        let mut made = Pixels::clear(self.size_of(part));

        let whole_row = made.size.width.max(0) as usize * Pixels::BYTES_OF_ONE;

        for Piece { screen, from, to } in self.pieces(part) {
            let mut cut = pictures[screen].cut(from);

            if cut.size != to.size {
                cut = scaled(&cut, to.size);
            }

            let row = to.size.width as usize * Pixels::BYTES_OF_ONE;
            let first =
                to.origin.y as usize * whole_row + to.origin.x as usize * Pixels::BYTES_OF_ONE;

            for (line, from) in cut.bytes.chunks_exact(row).enumerate() {
                let at = first + line * whole_row;

                made.bytes[at..at + row].copy_from_slice(from);
            }
        }

        made
    }

    pub fn remembered(&self, part: Rect) -> Option<LastPart> {
        let mut touched: Vec<(usize, i64)> = self
            .touched(part)
            .map(|(screen, shared)| {
                let room = i64::from(shared.size.width) * i64::from(shared.size.height);

                (screen, room)
            })
            .collect();

        touched.sort_by_key(|(_, room)| -room);

        let mut as_seen = touched.into_iter().map(|(screen, _)| {
            let placed = &self.placed[screen];

            LastPart::on(&placed.name, placed.away_from_its_corner(part))
        });

        let mut first = as_seen.next()?;

        first.also = as_seen.collect();
        Some(first)
    }

    pub fn found_again(&self, last: &LastPart) -> Option<Rect> {
        let named = |name: &str| self.placed.iter().position(|screen| screen.name == name);
        let told = || [last].into_iter().chain(&last.also);

        let (screen, as_seen) = told().find_map(|one| Some((named(&one.screen)?, one)))?;

        let part = self.placed[screen].desk_of(as_seen.area());

        let is_all_there = told().all(|one| named(&one.screen).is_some());
        let shown = if last.also.is_empty() {
            part.shared_with(&self.area(screen))?
        } else if is_all_there {
            part.shared_with(&self.everything())?
        } else {
            self.touched(part)
                .map(|(_, shared)| shared)
                .reduce(around)?
        };

        (!shown.is_empty() && self.touches(shown)).then_some(shown)
    }
}

fn meet_as_they_do(placed: &mut [Placed], seen: &[Seen]) {
    let mut from_the_left: Vec<_> = (0..seen.len()).collect();

    from_the_left.sort_by_key(|screen| seen[*screen].at.origin.x);

    for screen in from_the_left.clone() {
        let at = seen[screen].at;
        let before = (0..seen.len()).find(|other| {
            let other = seen[*other].at;

            other.right() == at.origin.x
                && other.origin.y < at.bottom()
                && at.origin.y < other.bottom()
        });

        if let Some(before) = before {
            placed[screen].area.origin.x = placed[before].area.right();
        }
    }

    from_the_left.sort_by_key(|screen| seen[*screen].at.origin.y);

    for screen in from_the_left {
        let at = seen[screen].at;
        let above = (0..seen.len()).find(|other| {
            let other = seen[*other].at;

            other.bottom() == at.origin.y
                && other.origin.x < at.right()
                && at.origin.x < other.right()
        });

        if let Some(above) = above {
            placed[screen].area.origin.y = placed[above].area.bottom();
        }
    }
}

fn times(part: Rect, by: Density) -> Rect {
    let along = |at: i32, factor: f64| (f64::from(at) * factor).round() as i32;
    let (left, top) = (
        along(part.origin.x, by.across),
        along(part.origin.y, by.down),
    );

    Rect::new(
        left,
        top,
        along(part.right(), by.across) - left,
        along(part.bottom(), by.down) - top,
    )
}

fn around(one: Rect, other: Rect) -> Rect {
    let left = one.origin.x.min(other.origin.x);
    let top = one.origin.y.min(other.origin.y);

    Rect::new(
        left,
        top,
        one.right().max(other.right()) - left,
        one.bottom().max(other.bottom()) - top,
    )
}

#[cfg(test)]
pub mod tests {
    use vde_core::{Pixels, Rect, Size};
    use vde_toolkit::config::LastPart;

    use super::{Piece, Screens, Seen};
    use crate::marks::At;

    pub fn seen(name: &str, at: Rect, pixels: (i32, i32)) -> Seen {
        Seen {
            name: name.to_owned(),
            at,
            pixels: Size {
                width: pixels.0,
                height: pixels.1,
            },
        }
    }

    pub fn two_like_the_desk() -> Screens {
        Screens::laid_out(&[
            seen("DP-1", Rect::new(0, 0, 2560, 1440), (2560, 1440)),
            seen("DP-2", Rect::new(2560, 360, 1920, 1080), (1920, 1080)),
        ])
    }

    fn flat(size: (i32, i32), value: u8) -> Pixels {
        let mut pixels = Pixels::clear(Size {
            width: size.0,
            height: size.1,
        });

        pixels.bytes.fill(value);
        pixels
    }

    fn pixel(pixels: &Pixels, x: i32, y: i32) -> [u8; 4] {
        let at = (y * pixels.size.width + x) as usize * 4;

        pixels.bytes[at..at + 4].try_into().unwrap()
    }

    #[test]
    fn a_part_over_two_screens_of_different_heights_is_cut_from_both_and_leaves_the_rest_clear() {
        let screens = two_like_the_desk();
        let part = Rect::new(2460, 300, 200, 100);

        assert_eq!(
            screens.whole(),
            Size {
                width: 4480,
                height: 1440
            }
        );
        assert_eq!(screens.size_of(part), part.size);
        assert_eq!(
            screens.pieces(part),
            [
                Piece {
                    screen: 0,
                    from: Rect::new(2460, 300, 100, 100),
                    to: Rect::new(0, 0, 100, 100),
                },
                Piece {
                    screen: 1,
                    from: Rect::new(0, 0, 100, 40),
                    to: Rect::new(100, 60, 100, 40),
                },
            ]
        );

        let (left, right) = (flat((2560, 1440), 10), flat((1920, 1080), 20));

        let picture = screens.picture(part, &[&left, &right]);

        assert_eq!(picture.size, part.size);
        assert_eq!(pixel(&picture, 99, 0), [10; 4]);
        assert_eq!(pixel(&picture, 100, 59), [0; 4]);
        assert_eq!(pixel(&picture, 100, 60), [20; 4]);
    }

    #[test]
    fn a_screen_left_of_and_above_the_first_is_where_it_is_told_to_be() {
        let screens = Screens::laid_out(&[
            seen("DP-1", Rect::new(0, 0, 200, 100), (200, 100)),
            seen("DP-2", Rect::new(-100, -50, 100, 100), (100, 100)),
        ]);

        assert_eq!(screens.area(0), Rect::new(100, 50, 200, 100));
        assert_eq!(screens.area(1), Rect::new(0, 0, 100, 100));
        assert_eq!(
            screens.whole(),
            Size {
                width: 300,
                height: 150
            }
        );
        assert_eq!(screens.holding(At::new(99.5, 0.0)), Some(1));
        assert_eq!(screens.holding(At::new(100.0, 0.0)), None);
        assert_eq!(screens.main_of(Rect::new(90, 40, 40, 40)), Some(0));
    }

    #[test]
    fn a_picture_is_as_dense_as_the_densest_screen_it_touches_and_no_denser() {
        let screens = Screens::laid_out(&[
            seen("DP-1", Rect::new(0, 0, 100, 100), (200, 200)),
            seen("DP-2", Rect::new(100, 0, 100, 100), (100, 100)),
        ]);

        assert_eq!(screens.area(0), Rect::new(0, 0, 200, 200));
        assert_eq!(screens.area(1), Rect::new(200, 0, 200, 200));

        let across = Rect::new(180, 0, 40, 20);
        let on_the_other = Rect::new(240, 20, 40, 20);

        assert_eq!(screens.size_of(across), across.size);
        assert_eq!(
            screens.pieces(across)[1],
            Piece {
                screen: 1,
                from: Rect::new(0, 0, 10, 10),
                to: Rect::new(20, 0, 20, 20),
            }
        );
        assert_eq!(
            screens.size_of(on_the_other),
            Size {
                width: 20,
                height: 10
            }
        );
        assert_eq!(
            screens.pieces(on_the_other),
            [Piece {
                screen: 1,
                from: Rect::new(20, 10, 20, 10),
                to: Rect::new(0, 0, 20, 10),
            }]
        );
        assert_eq!((screens.step(across), screens.step(on_the_other)), (1, 2));

        let (dense, plain) = (flat((200, 200), 10), flat((100, 100), 20));

        let picture = screens.picture(across, &[&dense, &plain]);

        assert_eq!(pixel(&picture, 19, 19), [10; 4]);
        assert_eq!(pixel(&picture, 20, 19), [20; 4]);
    }

    #[test]
    fn a_whole_screen_of_an_uneven_scale_keeps_every_one_of_its_pixels() {
        let screens = Screens::laid_out(&[
            seen("DP-1", Rect::new(0, 0, 200, 100), (400, 200)),
            seen("DP-2", Rect::new(200, 0, 1707, 960), (2560, 1440)),
        ]);

        let second = screens.area(1);

        assert_eq!(
            screens.pieces(second),
            [Piece {
                screen: 1,
                from: Rect::new(0, 0, 2560, 1440),
                to: Rect::new(0, 0, 2560, 1440),
            }]
        );
    }

    #[test]
    fn screens_of_an_uneven_scale_that_touch_leave_no_line_between_them() {
        let side_by_side = Screens::laid_out(&[
            seen("DP-1", Rect::new(0, 0, 1707, 960), (2560, 1440)),
            seen("DP-2", Rect::new(1707, 0, 1280, 720), (1920, 1080)),
        ]);
        let one_above = Screens::laid_out(&[
            seen("DP-1", Rect::new(0, 0, 1707, 960), (2560, 1440)),
            seen("DP-2", Rect::new(0, 960, 1280, 720), (1920, 1080)),
        ]);

        assert_eq!(side_by_side.area(1).origin.x, side_by_side.area(0).right());
        assert_eq!(one_above.area(1).origin.y, one_above.area(0).bottom());
    }

    #[test]
    fn a_turned_screen_takes_the_room_it_shows() {
        let screens = Screens::laid_out(&[
            seen("DP-1", Rect::new(0, 0, 200, 100), (200, 100)),
            seen("DP-2", Rect::new(200, -50, 100, 200), (100, 200)),
        ]);

        assert_eq!(screens.area(1), Rect::new(200, 0, 100, 200));
        assert_eq!(screens.area(0), Rect::new(0, 50, 200, 100));
        assert_eq!(screens.everything(), Rect::new(0, 0, 300, 200));
    }

    #[test]
    fn a_part_over_two_screens_is_found_again_also_when_one_of_them_is_gone() {
        let screens = two_like_the_desk();
        let part = Rect::new(2300, 500, 500, 200);

        let last = screens.remembered(part).unwrap();

        assert_eq!(
            last,
            LastPart {
                also: vec![LastPart::on("DP-2", Rect::new(-260, 140, 500, 200))],
                ..LastPart::on("DP-1", part)
            }
        );
        assert_eq!(screens.found_again(&last), Some(part));

        let only_the_first =
            Screens::laid_out(&[seen("DP-1", Rect::new(0, 0, 2560, 1440), (2560, 1440))]);
        let only_the_second =
            Screens::laid_out(&[seen("DP-2", Rect::new(0, 0, 1920, 1080), (1920, 1080))]);

        assert_eq!(
            only_the_first.found_again(&last),
            Some(Rect::new(2300, 500, 260, 200))
        );
        assert_eq!(
            only_the_second.found_again(&last),
            Some(Rect::new(0, 140, 240, 200))
        );
        assert_eq!(
            only_the_second.found_again(&LastPart::on("DP-1", part)),
            None
        );
    }

    #[test]
    fn a_part_of_one_screen_stays_on_that_screen_when_it_became_smaller() {
        let screens = two_like_the_desk();
        let last = LastPart::on("DP-2", Rect::new(1800, 1000, 500, 500));

        assert_eq!(
            screens.found_again(&last),
            Some(Rect::new(4360, 1360, 120, 80))
        );
    }
}
