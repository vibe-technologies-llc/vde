use std::{cell::RefCell, ops::Range, rc::Rc, sync::Arc};

use vde_widgets::{Measure, Rect};

pub const HEAD: f32 = 34.0;
pub const BETWEEN: f32 = 6.0;
const ABOVE_A_DAY: f32 = 8.0;
const SQUAREST: f32 = 0.4;
const WIDEST: f32 = 3.0;
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Day {
    pub name: String,
    pub count: usize,
}

#[derive(Debug, Default)]
pub struct Album {
    pub days: Vec<Day>,
    pub shapes: Arc<[f32]>,
    pub tall: f32,
    keeps_its_height: bool,
    laid: RefCell<Vec<(Room, Rc<LaidAlbum>)>>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Room {
    wide: f32,
    tall: f32,
    between: f32,
    head: f32,
    above: f32,
    keeps_its_height: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Across {
    left: f32,
    wide: f32,
}

#[derive(Clone, Debug, PartialEq)]
struct Strip {
    items: Range<usize>,
    top: f32,
    tall: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LaidAlbum {
    across: Vec<Across>,
    strips: Vec<Strip>,
    pub heads: Vec<(usize, f32)>,
    pub tall: f32,
}

impl Album {
    pub fn of(days: Vec<Day>, shapes: Arc<[f32]>, tall: f32) -> Self {
        Self {
            days,
            shapes,
            tall,
            keeps_its_height: false,
            laid: RefCell::default(),
        }
    }

    #[must_use]
    pub fn keeping_its_height(self) -> Self {
        Self {
            keeps_its_height: true,
            ..self
        }
    }

    pub(crate) fn laid(&self, wide: f32, measure: &Measure) -> Rc<LaidAlbum> {
        const WIDTHS_KEPT: usize = 3;

        let letters = measure.small.height;
        let room = Room {
            wide: wide.floor().max(1.0),
            tall: measure.of(self.tall).round().max(1.0),
            between: measure.of(BETWEEN).round(),
            head: measure.of(HEAD).max(letters).round(),
            above: measure.of(ABOVE_A_DAY).round(),
            keeps_its_height: self.keeps_its_height,
        };
        let mut laid = self.laid.borrow_mut();

        if let Some((_, album)) = laid.iter().find(|(of, _)| *of == room) {
            return Rc::clone(album);
        }

        let album = Rc::new(LaidAlbum::of(&self.days, &self.shapes, room));

        laid.truncate(WIDTHS_KEPT - 1);
        laid.insert(0, (room, Rc::clone(&album)));
        album
    }
}

impl LaidAlbum {
    fn of(days: &[Day], shapes: &[f32], room: Room) -> Self {
        let mut laid = Self {
            across: Vec::with_capacity(shapes.len()),
            ..Self::default()
        };
        let mut first = 0;
        let mut top = 0.0;

        for (day, Day { count, .. }) in days.iter().enumerate() {
            let past = (first + count).min(shapes.len());

            if first == past {
                continue;
            }

            if top > 0.0 {
                top += room.above;
            }

            laid.heads.push((day, top));
            top += room.head;

            for strip in strips_of(&shapes[first..past], room) {
                let items = first + strip.items.start..first + strip.items.end;

                laid.lay(&shapes[items.clone()], strip.tall, room);
                laid.strips.push(Strip {
                    items,
                    top,
                    tall: strip.tall,
                });
                top += strip.tall + room.between;
            }

            first = past;
        }

        laid.tall = (top - room.between).max(0.0);
        laid
    }

    fn lay(&mut self, shapes: &[f32], tall: f32, room: Room) {
        let mut left = 0.0;
        let last = shapes.len().saturating_sub(1);
        let sum: f32 = shapes.iter().map(|shape| held(*shape)).sum();
        let whole = room.wide - room.between * last as f32;
        let lost_by_rounding = sum + shapes.len() as f32;

        let fills = (whole - sum * tall).abs() <= lost_by_rounding;

        for (place, shape) in shapes.iter().enumerate() {
            let wide = if fills && place == last {
                room.wide - left
            } else {
                (held(*shape) * tall).round()
            };

            self.across.push(Across {
                left,
                wide: wide.max(1.0),
            });
            left += wide + room.between;
        }
    }

    pub fn rect_of(&self, at: usize) -> Rect {
        let strip = &self.strips[self.strip_of(at)];
        let across = self.across[at];

        Rect::new(across.left, strip.top, across.wide, strip.tall)
    }

    fn strip_of(&self, at: usize) -> usize {
        self.strips
            .partition_point(|strip| strip.items.end <= at)
            .min(self.strips.len() - 1)
    }

    pub fn between(&self, top: f32, bottom: f32) -> Range<usize> {
        let first = self
            .strips
            .partition_point(|strip| strip.top + strip.tall <= top);
        let past = self.strips.partition_point(|strip| strip.top < bottom);

        if first >= past {
            return 0..0;
        }

        self.strips[first].items.start..self.strips[past - 1].items.end
    }

    pub fn nearest_to(&self, (x, y): (f32, f32)) -> usize {
        let strip = self
            .strips
            .partition_point(|strip| strip.top + strip.tall <= y)
            .min(self.strips.len() - 1);

        self.nearest_in(strip, x)
    }

    fn nearest_in(&self, strip: usize, x: f32) -> usize {
        let items = &self.strips[strip].items;

        items
            .clone()
            .find(|at| {
                let across = self.across[*at];

                x < across.left + across.wide
            })
            .unwrap_or(items.end - 1)
    }

    pub fn beside(&self, at: usize, down: isize) -> usize {
        let from = self.strip_of(at);
        let strip = from
            .saturating_add_signed(down)
            .min(self.strips.len().saturating_sub(1));

        if strip == from {
            return at;
        }

        let across = self.across[at];

        self.nearest_in(strip, across.left + across.wide / 2.0)
    }

    pub fn usual_step(&self) -> f32 {
        self.tall / self.strips.len().max(1) as f32
    }
}

const fn held(shape: f32) -> f32 {
    if shape.is_nan() {
        1.0
    } else {
        shape.clamp(SQUAREST, WIDEST)
    }
}

fn strips_of(shapes: &[f32], room: Room) -> Vec<Strip> {
    const TALLEST: f32 = 1.3;
    const LOWEST: f32 = 0.5;
    const EMPTY_ROOM_COSTS: f32 = 0.35;
    const LEFT_EMPTY_IN_THE_MIDST: f32 = 1.0;

    let (tallest, lowest) = (room.tall * TALLEST, room.tall * LOWEST);
    let mut least = vec![f32::INFINITY; shapes.len() + 1];
    let mut begins = vec![0_usize; shapes.len() + 1];

    least[0] = 0.0;

    let filled = |sum: f32, count: usize| (room.wide - room.between * (count - 1) as f32) / sum;

    for past in 1..=shapes.len() {
        let mut sum = 0.0;

        for first in (0..past).rev() {
            sum += held(shapes[first]);

            let whole = filled(sum, past - first);
            let is_alone = first + 1 == past;

            if whole < lowest && !is_alone {
                break;
            }

            let tall = whole.min(tallest);
            let off = (tall - room.tall) / room.tall;
            let empty = (1.0 - tall / whole).max(0.0) * EMPTY_ROOM_COSTS;

            let costs = least[first]
                + if room.keeps_its_height && past == shapes.len() && whole > room.tall {
                    0.0
                } else if room.keeps_its_height && whole > tallest {
                    LEFT_EMPTY_IN_THE_MIDST
                } else {
                    off * off + empty
                };

            if costs < least[past] {
                least[past] = costs;
                begins[past] = first;
            }
        }
    }

    let mut strips = Vec::new();
    let mut past = shapes.len();

    while past > 0 {
        let first = begins[past];
        let sum: f32 = shapes[first..past].iter().map(|shape| held(*shape)).sum();

        let most = if room.keeps_its_height && past == shapes.len() {
            room.tall
        } else {
            tallest
        };

        strips.push(Strip {
            items: first..past,
            top: 0.0,
            tall: filled(sum, past - first).min(most).floor().max(1.0),
        });
        past = first;
    }

    strips.reverse();
    strips
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{Day, LaidAlbum, Room};

    const ROOM: Room = Room {
        wide: 828.0,
        tall: 150.0,
        between: 6.0,
        head: 34.0,
        above: 8.0,
        keeps_its_height: false,
    };

    fn days(counts: &[usize]) -> Vec<Day> {
        counts
            .iter()
            .map(|count| Day {
                name: String::new(),
                count: *count,
            })
            .collect()
    }

    fn mixed(count: usize) -> Vec<f32> {
        (0..count)
            .map(|at| [1.5, 0.667, 1.5, 1.778, 1.0][at % 5])
            .collect()
    }

    #[test]
    fn rows_of_a_day_fill_the_width_and_are_about_as_tall_as_wished() {
        let laid = LaidAlbum::of(&days(&[7, 12]), &mixed(19), ROOM);

        for strip in &laid.strips {
            let last = laid.rect_of(strip.items.end - 1);

            let fills = (last.right() - ROOM.wide).abs() < 0.5;
            let is_as_tall_as_can_be = (strip.tall - ROOM.tall * 1.3).abs() < 1.0;

            assert!(last.right() < ROOM.wide + 0.5, "{last:?}");
            assert!(fills || is_as_tall_as_can_be, "{last:?}");
            assert!((100.0..=195.0).contains(&strip.tall), "{}", strip.tall);
        }
    }

    #[test]
    fn pictures_of_a_row_stand_apart_and_never_lie_on_one_another() {
        let laid = LaidAlbum::of(&days(&[19]), &mixed(19), ROOM);

        for strip in &laid.strips {
            for at in strip.items.start + 1..strip.items.end {
                let (before, after) = (laid.rect_of(at - 1), laid.rect_of(at));

                assert_eq!(after.x - before.right(), ROOM.between);
            }
        }
    }

    #[test]
    fn a_picture_alone_keeps_its_shape_and_does_not_fill_the_page() {
        let laid = LaidAlbum::of(&days(&[1]), &[1.5], ROOM);
        let only = laid.rect_of(0);

        assert!(only.height <= ROOM.tall * 1.3);
        assert!((only.width / only.height - 1.5).abs() < 0.02);
    }

    #[test]
    fn a_picture_of_no_shape_or_a_very_long_one_is_laid_as_well() {
        let laid = LaidAlbum::of(&days(&[3]), &[f32::NAN, 40.0, 0.0], ROOM);

        assert!((0..3).all(|at| laid.rect_of(at).width.is_finite()));
        assert!((0..3).all(|at| laid.rect_of(at).right() <= ROOM.wide + 0.5));
    }

    #[test]
    fn every_day_begins_with_its_name_and_no_day_without_pictures_is_named() {
        let laid = LaidAlbum::of(&days(&[3, 0, 4]), &mixed(7), ROOM);

        assert_eq!(
            laid.heads.iter().map(|(day, _)| *day).collect::<Vec<_>>(),
            [0, 2]
        );
        assert!(laid.heads[1].1 > laid.rect_of(2).bottom());
        assert!(laid.rect_of(3).y >= laid.heads[1].1 + ROOM.head);
    }

    #[test]
    fn keys_go_from_row_to_row_across_days_and_stop_at_the_ends() {
        let laid = LaidAlbum::of(&days(&[7, 12]), &mixed(19), ROOM);
        let last_of_the_first_day = laid.strip_of(6);

        assert_eq!(laid.strip_of(laid.beside(6, 1)), last_of_the_first_day + 1);
        assert_eq!(laid.beside(1, -1), 1);
        assert_eq!(laid.beside(18, 1), 18);
        assert_eq!(laid.strip_of(laid.beside(0, 400)), laid.strips.len() - 1);
    }

    #[test]
    fn what_is_in_sight_is_found_without_looking_at_the_rest() {
        let laid = LaidAlbum::of(&days(&[7, 12]), &mixed(19), ROOM);
        let seen = laid.between(laid.rect_of(7).y + 1.0, laid.rect_of(7).y + 2.0);

        assert!(seen.contains(&7));
        assert!(!seen.contains(&6));
        assert_eq!(laid.between(-50.0, -1.0), 0..0);
        assert_eq!(laid.between(f32::MIN, f32::MAX), 0..19);
    }

    #[test]
    fn the_picture_under_a_point_is_found_also_beside_and_below_all() {
        let laid = LaidAlbum::of(&days(&[7]), &mixed(7), ROOM);
        let third = laid.rect_of(2);

        assert_eq!(laid.nearest_to((third.x + 3.0, third.y + 3.0)), 2);
        assert_eq!(laid.nearest_to((9000.0, 9000.0)), 6);
        assert_eq!(laid.nearest_to((-5.0, -5.0)), 0);
    }

    #[test]
    fn fifty_thousand_pictures_are_laid_within_a_few_milliseconds() {
        let shapes = mixed(50_000);
        let begun = Instant::now();
        let laid = LaidAlbum::of(&days(&[20_000, 30_000]), &shapes, ROOM);

        assert_eq!(laid.across.len(), 50_000);
        assert!(begun.elapsed() < Duration::from_millis(500));
    }

    #[test]
    fn the_last_row_of_a_day_keeps_its_height_and_those_before_it_fill_theirs() {
        let shapes = [1.78, 0.67, 1.5, 1.5, 0.67, 1.78, 1.5];
        let room = Room {
            keeps_its_height: true,
            wide: 922.0,
            ..ROOM
        };

        let laid = LaidAlbum::of(&days(&[shapes.len()]), &shapes, room);
        let rects: Vec<_> = (0..shapes.len()).map(|at| laid.rect_of(at)).collect();

        assert_eq!(rects[4].right(), 922.0);
        assert!((rects[4].height - 150.0).abs() < 10.0 && rects[4].y < rects[5].y);
        assert_eq!(rects[6].height, 150.0);
        assert!(rects[6].right() < 700.0);
    }
}
