use std::ops::Deref;

use vde_core::{Pixels, Point, Rect, Size};
use vde_toolkit::wayland::{SeenPanel, SeenPiece};

const OPAQUE: u32 = 255;
const ALPHA: usize = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shape {
    pub area: Rect,
    pub edges: Vec<SeenPiece>,
    cover: Vec<u8>,
}

#[derive(Clone, Debug, Default)]
struct Island {
    top: i32,
    spans: Vec<(i32, i32)>,
}

#[derive(Clone, Copy)]
pub struct Covered<'a> {
    pub alone: &'a Pixels,
    pub origin: Point,
    pub by: &'a [Rect],
}

struct Alphas<'a, Held> {
    pixels: &'a Pixels<Held>,
    body: u32,
}

impl Shape {
    fn rounded(edges: Vec<SeenPiece>) -> Option<Self> {
        let area = edges
            .iter()
            .map(|edge| edge.area)
            .reduce(|one, other| one.joined_with(&other))
            .filter(|area| !area.is_empty())?;
        let mut shape = Self::clear(area, edges);

        for edge in shape.edges.clone() {
            shape.covers_a_rounded(&edge);
        }

        Some(shape)
    }

    fn clear(area: Rect, edges: Vec<SeenPiece>) -> Self {
        Self {
            area,
            edges,
            cover: vec![0; area.size.width as usize * area.size.height as usize],
        }
    }

    fn square(area: Rect) -> Option<Self> {
        Self::rounded(vec![SeenPiece { area, corner: 0 }])
    }

    fn covers_a_rounded(&mut self, edge: &SeenPiece) {
        let Rect { origin, size } = edge.area;
        let corner = edge.corner.clamp(0, size.width.min(size.height) / 2);
        let radius = f64::from(corner);

        for y in 0..size.height {
            let from_the_end = y.min(size.height - 1 - y);
            let row = self.row(origin.y + y);
            let start = row + (origin.x - self.area.origin.x) as usize;
            let line = &mut self.cover[start..start + size.width as usize];

            if from_the_end >= corner {
                line.fill(u8::MAX);
                continue;
            }

            let (left, rest) = line.split_at_mut(corner as usize);
            let (middle, right) = rest.split_at_mut(rest.len() - corner as usize);
            let down = radius - f64::from(from_the_end) - 0.5;

            middle.fill(u8::MAX);

            for (x, (left, right)) in left.iter_mut().zip(right.iter_mut().rev()).enumerate() {
                let across = radius - x as f64 - 0.5;
                let covered = (radius - across.hypot(down) + 0.5).clamp(0.0, 1.0);
                let covered = (covered * f64::from(u8::MAX)).round() as u8;

                *left = covered.max(*left);
                *right = covered.max(*right);
            }
        }
    }

    fn covers_an_island<Held: Deref<Target = [u8]>>(
        &mut self,
        island: &Island,
        origin: Point,
        alphas: &Alphas<'_, Held>,
    ) {
        for (line, &(from, to)) in island.spans.iter().enumerate() {
            let y = island.top + line as i32;
            let row = self.row(origin.y + y);
            let beside = [
                line.checked_sub(1)
                    .and_then(|above| island.spans.get(above)),
                island.spans.get(line + 1),
            ];

            for x in from..to {
                let is_at_an_end = x == from || x == to - 1;
                let is_at_the_edge = is_at_an_end
                    || beside
                        .iter()
                        .any(|span| span.is_none_or(|(from, to)| x < *from || x >= *to));

                self.cover[row + (origin.x + x - self.area.origin.x) as usize] = if is_at_the_edge {
                    (alphas.at(x, y) * OPAQUE / alphas.body).min(OPAQUE) as u8
                } else {
                    u8::MAX
                };
            }
        }
    }

    const fn row(&self, y: i32) -> usize {
        (y - self.area.origin.y) as usize * self.area.size.width as usize
    }

    pub fn cut_out_of<Held: Deref<Target = [u8]>>(
        &self,
        picture: &Pixels<Held>,
        covered: Option<Covered<'_>>,
    ) -> Option<(Pixels, Point)> {
        let whole = Rect {
            size: picture.size,
            ..Rect::default()
        };
        let seen = self
            .area
            .shared_with(&whole)
            .filter(|seen| !seen.is_empty())?;
        let mut pixels = picture.cut(seen);
        let row = seen.size.width as usize;

        if let Some(covered) = covered {
            self.shows_what_is_covered(&mut pixels, seen, covered);
        }

        for (line, dots) in pixels
            .bytes
            .chunks_exact_mut(row * Pixels::BYTES_OF_ONE)
            .enumerate()
        {
            let start = self.row(seen.origin.y + line as i32)
                + (seen.origin.x - self.area.origin.x) as usize;
            let cover = &self.cover[start..start + row];
            let is_whole = cover.iter().fold(u8::MAX, |all, covered| all & covered) == u8::MAX;

            if is_whole {
                continue;
            }

            for (dot, covered) in dots
                .as_chunks_mut::<{ Pixels::BYTES_OF_ONE }>()
                .0
                .iter_mut()
                .zip(cover)
                .filter(|(_, covered)| **covered < u8::MAX)
            {
                for part in dot {
                    *part = ((u32::from(*part) * u32::from(*covered) + OPAQUE / 2) / OPAQUE) as u8;
                }
            }
        }

        Some((pixels, seen.origin))
    }
}

impl Shape {
    fn shows_what_is_covered(&self, cut: &mut Pixels, seen: Rect, covered: Covered<'_>) {
        const COLOURS: usize = 3;

        let Covered { alone, origin, by } = covered;

        let captured = Rect {
            origin,
            size: alone.size,
        };
        let is_covered = |x: i32, y: i32| by.iter().any(|area| area.holds(Point { x, y }));
        let dot_of = |of: Rect, x: i32, y: i32| {
            let at =
                (y - of.origin.y) as usize * of.size.width as usize + (x - of.origin.x) as usize;

            at * Pixels::BYTES_OF_ONE
        };

        let Some(known) = captured.shared_with(&seen) else {
            return;
        };
        let places = || {
            (known.origin.y..known.bottom())
                .flat_map(move |y| (known.origin.x..known.right()).map(move |x| (x, y)))
        };

        let (mut behind, mut seen_through) = ([0_i64; COLOURS], 0_i64);

        for (x, y) in places() {
            let is_within = self.cover[self.row(y) + (x - self.area.origin.x) as usize] == u8::MAX;

            if !is_within || is_covered(x, y) {
                continue;
            }

            let (shown, own) = (dot_of(seen, x, y), dot_of(captured, x, y));

            for (colour, sum) in behind.iter_mut().enumerate() {
                *sum += i64::from(cut.bytes[shown + colour]) - i64::from(alone.bytes[own + colour]);
            }

            seen_through += i64::from(u8::MAX - alone.bytes[own + ALPHA]);
        }

        for (x, y) in places().filter(|(x, y)| is_covered(*x, *y)) {
            let (shown, own) = (dot_of(seen, x, y), dot_of(captured, x, y));
            let left = i64::from(u8::MAX - alone.bytes[own + ALPHA]);

            for (colour, sum) in behind.iter().enumerate() {
                let light = sum.max(&0) * left / seen_through.max(1);

                cut.bytes[shown + colour] =
                    (i64::from(alone.bytes[own + colour]) + light).min(i64::from(u8::MAX)) as u8;
            }

            cut.bytes[shown + ALPHA] = u8::MAX;
        }
    }
}

impl Island {
    fn area(&self) -> Rect {
        let left = self.spans.iter().map(|(from, _)| *from).min();
        let right = self.spans.iter().map(|(_, to)| *to).max();

        let (left, right) = (left.unwrap_or_default(), right.unwrap_or_default());

        Rect::new(left, self.top, right - left, self.spans.len() as i32)
    }

    fn corner(&self) -> i32 {
        const MISSING_OF_A_SQUARE: f64 = 1.0 - std::f64::consts::FRAC_PI_4;

        let area = self.area();
        let half = self.spans.len() / 2;

        let radius = |missing: i32| (f64::from(missing) / MISSING_OF_A_SQUARE).sqrt();
        let missing_at = |inset: &dyn Fn(&(i32, i32)) -> i32, is_from_below: bool| -> i32 {
            let at = |line: usize| {
                let line = if is_from_below {
                    self.spans.len() - 1 - line
                } else {
                    line
                };

                inset(&self.spans[line])
            };

            (0..half).map(at).take_while(|inset| *inset > 0).sum()
        };
        let from_the_left = |(from, _): &(i32, i32)| from - area.origin.x;
        let from_the_right = |(_, to): &(i32, i32)| area.right() - to;

        let missing = [false, true]
            .into_iter()
            .flat_map(|is_from_below| {
                [
                    missing_at(&from_the_left, is_from_below),
                    missing_at(&from_the_right, is_from_below),
                ]
            })
            .min()
            .unwrap_or_default();

        (radius(missing).round() as i32).min(area.size.width.min(area.size.height) / 2)
    }

    fn largest_card(&self) -> Self {
        const A_STEP: i32 = 4;
        const ROWS_OF_A_CORNER: usize = 3;

        let steps = self
            .spans
            .windows(2)
            .enumerate()
            .filter(|(_, rows)| {
                let [(left, right), (next_left, next_right)] = rows else {
                    return false;
                };

                (left - next_left).abs() >= A_STEP && (right - next_right).abs() >= A_STEP
            })
            .map(|(line, _)| line + 1)
            .filter(|line| {
                (ROWS_OF_A_CORNER..=self.spans.len().saturating_sub(ROWS_OF_A_CORNER))
                    .contains(line)
            });
        let ends: Vec<usize> = std::iter::once(0)
            .chain(steps)
            .chain([self.spans.len()])
            .collect();

        ends.windows(2)
            .map(|ends| Self {
                top: self.top + ends[0] as i32,
                spans: self.spans[ends[0]..ends[1]].to_vec(),
            })
            .max_by_key(|card| card.spans.len())
            .unwrap_or_default()
    }

    fn holds(&mut self, y: i32, (from, to): (i32, i32)) {
        match self.spans.get_mut((y - self.top) as usize) {
            Some(span) => *span = (span.0.min(from), span.1.max(to)),
            None => self.spans.push((from, to)),
        }
    }

    fn takes_in(&mut self, other: &Self) {
        let (mut first, second) = if self.top <= other.top {
            (std::mem::take(self), other.clone())
        } else {
            (other.clone(), std::mem::take(self))
        };

        for (line, span) in second.spans.iter().enumerate() {
            first.holds(second.top + line as i32, *span);
        }

        *self = first;
    }
}

impl<'a, Held: Deref<Target = [u8]>> Alphas<'a, Held> {
    fn of(pixels: &'a Pixels<Held>) -> Option<Self> {
        const HARDLY_SEEN: usize = 8;

        let mut counts = [0_u32; 256];

        for dot in pixels.bytes.as_chunks::<{ Pixels::BYTES_OF_ONE }>().0 {
            counts[usize::from(dot[ALPHA])] += 1;
        }

        let (body, count) = counts
            .iter()
            .enumerate()
            .skip(HARDLY_SEEN)
            .max_by_key(|(_, count)| **count)?;

        (*count > 0).then_some(Self {
            pixels,
            body: body as u32,
        })
    }

    fn at(&self, x: i32, y: i32) -> u32 {
        let Size { width, height } = self.pixels.size;

        if !(0..width).contains(&x) || !(0..height).contains(&y) {
            return 0;
        }

        let at = (y as usize * width as usize + x as usize) * Pixels::BYTES_OF_ONE;

        self.pixels.bytes[at + ALPHA].into()
    }

    fn islands(&self) -> Vec<Island> {
        let least = (self.body / 2).max(1);
        let width = self.pixels.size.width as usize;
        let mut islands: Vec<Option<Island>> = Vec::new();
        let mut above: Vec<((i32, i32), usize)> = Vec::new();

        for (y, row) in self
            .pixels
            .bytes
            .chunks_exact(width.max(1) * Pixels::BYTES_OF_ONE)
            .enumerate()
        {
            let dots = row.as_chunks::<{ Pixels::BYTES_OF_ONE }>().0;
            let mut here: Vec<((i32, i32), usize)> = Vec::new();
            let mut x = 0;

            while x < width {
                let is_seen = |dot: &[u8; 4]| u32::from(dot[ALPHA]) >= least;
                let Some(from) = dots[x..].iter().position(is_seen).map(|at| x + at) else {
                    break;
                };

                let to = dots[from..]
                    .iter()
                    .position(|dot| !is_seen(dot))
                    .map_or(width, |at| from + at);
                let span = (from as i32, to as i32);

                let mut touched: Vec<usize> = above
                    .iter()
                    .filter(|((from, to), _)| *from < span.1 && span.0 < *to)
                    .map(|(_, island)| *island)
                    .collect();

                touched.sort_unstable();
                touched.dedup();

                let island = touched.first().copied().unwrap_or_else(|| {
                    islands.push(Some(Island {
                        top: y as i32,
                        spans: Vec::new(),
                    }));
                    islands.len() - 1
                });

                for other in touched.into_iter().skip(1) {
                    let taken = islands[other].take();

                    if let (Some(island), Some(taken)) = (&mut islands[island], taken) {
                        island.takes_in(&taken);
                    }

                    above
                        .iter_mut()
                        .chain(&mut here)
                        .filter(|(_, of)| *of == other)
                        .for_each(|(_, of)| *of = island);
                }

                if let Some(island) = &mut islands[island] {
                    island.holds(y as i32, span);
                }

                here.push((span, island));
                x = to;
            }

            above = here;
        }

        islands.into_iter().flatten().collect()
    }

    fn fitted(&self, piece: SeenPiece, origin: Point) -> SeenPiece {
        let Rect { origin: at, size } = piece.area;
        let (left, top) = (at.x - origin.x, at.y - origin.y);

        let (right, bottom) = (left + size.width, top + size.height);

        let amid = |from: i32, length: i32| from + length / 4..from + length - length / 4;
        let across = |x: i32, towards: i32| -> i32 {
            amid(top, size.height)
                .map(|y| self.at(x, y).cast_signed() - self.at(x - towards, y).cast_signed())
                .sum()
        };
        let down = |y: i32, towards: i32| -> i32 {
            amid(left, size.width)
                .map(|x| self.at(x, y).cast_signed() - self.at(x, y - towards).cast_signed())
                .sum()
        };

        let left = steepest(left, |x| across(x, 1));
        let right = steepest(right, |x| across(x - 1, -1));
        let top = steepest(top, |y| down(y, 1));
        let bottom = steepest(bottom, |y| down(y - 1, -1));

        SeenPiece {
            area: Rect::new(
                origin.x + left,
                origin.y + top,
                (right - left).max(0),
                (bottom - top).max(0),
            ),
            ..piece
        }
    }
}

pub fn shapes_of<Held: Deref<Target = [u8]>>(
    panel: &SeenPanel,
    alone: Option<&Pixels<Held>>,
) -> Vec<Shape> {
    if panel.is_exact && !panel.pieces.is_empty() {
        return Shape::rounded(panel.pieces.clone()).into_iter().collect();
    }

    let Some(alone) = alone else {
        return if panel.pieces.is_empty() {
            Shape::square(panel.area)
        } else {
            Shape::rounded(panel.pieces.clone())
        }
        .into_iter()
        .collect();
    };
    let Some(alphas) = Alphas::of(alone) else {
        return Vec::new();
    };
    let origin = panel.area.origin;

    if !panel.pieces.is_empty() {
        let fitted = panel
            .pieces
            .iter()
            .map(|piece| alphas.fitted(*piece, origin))
            .collect();

        return Shape::rounded(fitted).into_iter().collect();
    }

    shapes_in(&alphas, panel)
}

fn shapes_in<Held: Deref<Target = [u8]>>(
    alphas: &Alphas<'_, Held>,
    panel: &SeenPanel,
) -> Vec<Shape> {
    const LEAST_SIDE: i32 = 16;
    const MOST_ISLANDS: usize = 12;

    let origin = panel.area.origin;
    let islands = alphas.islands();

    let on_the_screen = |island: &Island| {
        let area = island.area();

        Rect {
            origin: Point {
                x: area.origin.x + origin.x,
                y: area.origin.y + origin.y,
            },
            ..area
        }
    };
    let large: Vec<&Island> = islands
        .iter()
        .filter(|island| {
            let Size { width, height } = island.area().size;

            width >= LEAST_SIDE && height >= LEAST_SIDE
        })
        .collect();

    if large.is_empty() || large.len() > MOST_ISLANDS {
        let all = islands
            .iter()
            .map(on_the_screen)
            .reduce(|one, other| one.joined_with(&other))
            .map(|seen| if panel.is_one { panel.area } else { seen });

        return all.and_then(Shape::square).into_iter().collect();
    }

    let together: Vec<Vec<&Island>> = if panel.is_one {
        vec![large]
    } else {
        large.into_iter().map(|island| vec![island]).collect()
    };

    together
        .into_iter()
        .filter_map(|islands| {
            let edges: Vec<SeenPiece> = islands
                .iter()
                .map(|island| island.largest_card())
                .map(|card| SeenPiece {
                    area: on_the_screen(&card),
                    corner: card.corner(),
                })
                .collect();
            let area = islands
                .iter()
                .map(|island| on_the_screen(island))
                .reduce(|one, other| one.joined_with(&other))?;

            let mut shape = Shape::clear(area, edges);

            for island in islands {
                shape.covers_an_island(island, origin, alphas);
            }

            Some(shape)
        })
        .collect()
}

fn steepest(near: i32, rises: impl Fn(i32) -> i32) -> i32 {
    const ASTRAY: i32 = 2;

    (near - ASTRAY..=near + ASTRAY)
        .max_by_key(|at| (rises(*at), -(at - near).abs()))
        .unwrap_or(near)
}

#[cfg(test)]
mod tests {
    use vde_core::{Pixels, Point, Rect, Size};
    use vde_toolkit::wayland::{SeenPanel, SeenPiece};

    use super::{ALPHA, Covered, Shape, shapes_of};

    const WHOLE: Size = Size {
        width: 300,
        height: 200,
    };
    const CARD: Rect = Rect::new(40, 30, 120, 100);
    const CORNER: i32 = 14;

    fn panel(pieces: Vec<SeenPiece>, is_exact: bool) -> SeenPanel {
        SeenPanel {
            screen: "DP-1".to_owned(),
            area: Rect::new(0, 0, WHOLE.width, WHOLE.height),
            pieces,
            is_one: false,
            is_exact,
            program: String::new(),
            window: None,
            identifier: "panel-7".to_owned(),
            windows_above: 0,
        }
    }

    const fn rounded(area: Rect, corner: i32) -> SeenPiece {
        SeenPiece { area, corner }
    }

    fn drawn(cards: &[SeenPiece], (body, shadow): (u8, u8)) -> Pixels {
        let mut pixels = Pixels::clear(WHOLE);

        for card in cards {
            let Rect { origin, size } = card.area;

            let around = Rect::new(
                origin.x - 10,
                origin.y - 10,
                size.width + 20,
                size.height + 20,
            );
            let shape = Shape::rounded(vec![*card]).unwrap();

            for y in around.origin.y.max(0)..around.bottom().min(WHOLE.height) {
                for x in around.origin.x.max(0)..around.right().min(WHOLE.width) {
                    let within = if card.area.holds(Point { x, y }) {
                        shape.cover[shape.row(y) + (x - origin.x) as usize]
                    } else {
                        0
                    };
                    let at = ((y * WHOLE.width + x) * 4) as usize + ALPHA;
                    let shown = u32::from(body) * u32::from(within) / 255;

                    pixels.bytes[at] = pixels.bytes[at].max(shadow).max(shown as u8);
                }
            }
        }

        pixels
    }

    fn cut(shape: &Shape) -> (Pixels, Point) {
        let white = Pixels {
            size: WHOLE,
            bytes: vec![u8::MAX; (WHOLE.width * WHOLE.height * 4) as usize],
        };

        shape.cut_out_of(&white, None).unwrap()
    }

    fn alpha(pixels: &Pixels, x: i32, y: i32) -> u8 {
        pixels.bytes[((y * pixels.size.width + x) * 4) as usize + ALPHA]
    }

    #[test]
    fn a_rounded_card_is_cut_out_with_clear_corners_and_whole_edges() {
        let shapes = shapes_of::<Vec<u8>>(&panel(vec![rounded(CARD, CORNER)], true), None);
        let (pixels, origin) = cut(&shapes[0]);
        let (right, bottom) = (CARD.size.width - 1, CARD.size.height - 1);

        assert_eq!((pixels.size, origin), (CARD.size, CARD.origin));

        for (x, y) in [(0, 0), (right, 0), (0, bottom), (right, bottom)] {
            assert_eq!(alpha(&pixels, x, y), 0);
        }

        for (x, y) in [(60, 0), (0, 50), (right, 50), (60, bottom), (5, 5)] {
            assert_eq!(alpha(&pixels, x, y), 255);
        }
    }

    #[test]
    fn what_reaches_past_the_screen_is_cut_where_the_screen_ends() {
        let over = Rect::new(-20, 150, 120, 100);
        let shapes = shapes_of::<Vec<u8>>(&panel(vec![rounded(over, CORNER)], true), None);
        let (pixels, origin) = cut(&shapes[0]);

        assert_eq!(origin, Point { x: 0, y: 150 });
        assert_eq!((pixels.size.width, pixels.size.height), (100, 50));
        assert_eq!(alpha(&pixels, 0, 0), 255);
        assert_eq!(alpha(&pixels, 99, 0), 0);
    }

    #[test]
    fn the_shape_of_a_menu_that_tells_none_is_read_from_its_own_picture_without_its_shadow() {
        for light in [(255, 90), (255, 0), (140, 40)] {
            let alone = drawn(&[rounded(CARD, CORNER)], light);
            let shapes = shapes_of(&panel(Vec::new(), true), Some(&alone));

            assert_eq!(shapes.len(), 1, "{light:?}");
            assert_eq!(shapes[0].area, CARD, "{light:?}");
            assert!(
                (shapes[0].edges[0].corner - CORNER).abs() <= 1,
                "{light:?}: {:?}",
                shapes[0].edges
            );

            let (pixels, _) = cut(&shapes[0]);

            assert_eq!(alpha(&pixels, 0, 0), 0);
            assert_eq!(alpha(&pixels, 60, 50), 255);
        }
    }

    #[test]
    fn cards_apart_are_pointed_at_one_by_one_and_those_of_a_bar_as_one() {
        let cards = [
            rounded(Rect::new(20, 10, 100, 40), 8),
            rounded(Rect::new(150, 10, 120, 40), 8),
        ];
        let alone = drawn(&cards, (255, 0));
        let apart = panel(Vec::new(), true);
        let bar = SeenPanel {
            is_one: true,
            ..apart.clone()
        };

        let areas: Vec<_> = shapes_of(&apart, Some(&alone))
            .into_iter()
            .map(|shape| shape.area)
            .collect();
        let as_one = shapes_of(&bar, Some(&alone));
        let (pixels, _) = cut(&as_one[0]);

        assert_eq!(areas, cards.map(|card| card.area));
        assert_eq!(as_one.len(), 1);
        assert_eq!(as_one[0].area, Rect::new(20, 10, 250, 40));
        assert_eq!(as_one[0].edges.len(), 2);
        assert_eq!(alpha(&pixels, 110, 20), 0);
    }

    #[test]
    fn a_card_with_another_below_it_is_one_shape_and_outlined_by_the_card_in_front() {
        let front = rounded(Rect::new(40, 36, 160, 90), 12);
        let below = rounded(Rect::new(56, 30, 128, 40), 12);

        let alone = drawn(&[below, front], (180, 60));

        let shapes = shapes_of(&panel(Vec::new(), true), Some(&alone));
        let (pixels, _) = cut(&shapes[0]);

        assert_eq!(shapes.len(), 1);
        assert_eq!(shapes[0].area, Rect::new(40, 30, 160, 96));
        assert_eq!(shapes[0].edges[0].area, front.area);
        assert!((shapes[0].edges[0].corner - 12).abs() <= 1);
        assert_eq!(alpha(&pixels, 80, 2), 255);
        assert_eq!(alpha(&pixels, 4, 2), 0);
    }

    #[test]
    fn a_piece_told_nearly_right_is_moved_onto_the_edges_that_are_drawn() {
        let alone = drawn(&[rounded(CARD, CORNER)], (120, 70));
        let told = rounded(Rect::new(39, 31, 122, 98), CORNER);

        let shapes = shapes_of(&panel(vec![told], false), Some(&alone));

        assert_eq!(shapes[0].area, CARD);
    }

    #[test]
    fn a_card_that_lies_over_a_menu_is_not_in_its_picture_and_what_is_blurred_behind_goes_on() {
        let picture = |dot: [u8; 4]| Pixels {
            size: WHOLE,
            bytes: dot.repeat((WHOLE.width * WHOLE.height) as usize),
        };
        let alone = picture([10, 20, 30, 155]);
        let mut screen = picture([60, 30, 50, 255]);
        let over = Rect::new(100, 30, 60, 100);

        for y in over.origin.y..over.bottom() {
            for x in over.origin.x..over.right() {
                let at = ((y * WHOLE.width + x) * 4) as usize;

                screen.bytes[at..at + 4].copy_from_slice(&[200, 200, 200, 255]);
            }
        }

        let shape = Shape::rounded(vec![rounded(CARD, CORNER)]).unwrap();
        let covered = Covered {
            alone: &alone,
            origin: Point::default(),
            by: &[over],
        };

        let (pixels, _) = shape.cut_out_of(&screen, Some(covered)).unwrap();
        let dot = |x: i32, y: i32| &pixels.bytes[((y * CARD.size.width + x) * 4) as usize..][..4];

        assert_eq!(dot(20, 50), [60, 30, 50, 255]);
        assert_eq!(dot(100, 50), [60, 30, 50, 255]);
        assert_eq!(dot(CARD.size.width - 1, 0), [0; 4]);
    }

    #[test]
    fn a_surface_that_shows_nothing_is_not_pointed_at() {
        assert_eq!(
            shapes_of(&panel(Vec::new(), true), Some(&Pixels::clear(WHOLE))),
            []
        );
    }

    #[test]
    fn a_bar_of_loose_letters_is_pointed_at_as_a_whole() {
        let letters: Vec<_> = (0..20)
            .map(|place| rounded(Rect::new(20 + place * 12, 80, 6, 9), 0))
            .collect();
        let mut bar = panel(Vec::new(), true);

        bar.is_one = true;

        let shapes = shapes_of(&bar, Some(&drawn(&letters, (255, 0))));

        assert_eq!(shapes.len(), 1);
        assert_eq!(shapes[0].area, bar.area);
    }
}
