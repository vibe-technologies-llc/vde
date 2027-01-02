use std::time::{Duration, Instant};

use vde_core::{Picture, Size};
use vde_widgets::Rect;

use crate::element::{Element, Leaf, Menus};

pub(crate) const INSIDE: f32 = 8.0;
pub(crate) const HEAD: f32 = 16.0;
pub(crate) const ROW: f32 = 34.0;
pub(crate) const AROUND_ROWS: f32 = 5.0;
pub(crate) const LIST: f32 = 236.0;
pub(crate) const FOOT: f32 = 45.0;
pub(crate) const AROUND_THE_LARGE: f32 = 14.0;
const BETWEEN: f32 = 6.0;
const WIDE: f32 = 204.0;
const TALL: f32 = 128.0;
const LOWEST: f32 = 218.0;
const TALLEST: f32 = 410.0;
const WIDEST_LARGE: f32 = 430.0;
const FROM_THE_EDGE: f32 = 6.0;

#[derive(Clone)]
pub struct Peek<M> {
    pub leaf: &'static str,
    pub chosen: M,
}

#[derive(Clone)]
pub struct Previews<M> {
    pub is_upright: bool,
    pub room: (f32, f32),
    pub windows: Vec<Preview<M>>,
    pub another: Option<(String, M)>,
}

#[derive(Clone)]
pub struct Preview<M> {
    pub window: String,
    pub title: String,
    pub size: Size,
    pub picture: Option<Picture>,
    pub is_in_front: bool,
    pub is_put_away: bool,
    pub brought: M,
    pub closed: M,
    pub menu: Option<Menus<M>>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Spread {
    Cards(Vec<Rect>),
    List,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Layout {
    pub spread: Spread,
    pub size: (f32, f32),
    pub foot: Option<f32>,
}

#[derive(Clone)]
struct Regrouping {
    from: Layout,
    began: Instant,
}

#[derive(Clone)]
pub struct Arranged<M> {
    pub(crate) previews: Previews<M>,
    pub(crate) shown: Layout,
    rests: Layout,
    regrouping: Option<Regrouping>,
}

impl<M> Preview<M> {
    fn shape(&self) -> f32 {
        const SHAPES: (f32, f32) = (0.6, 2.2);

        if self.size.width <= 0 || self.size.height <= 0 {
            WIDE / TALL
        } else {
            (self.size.width as f32 / self.size.height as f32).clamp(SHAPES.0, SHAPES.1)
        }
    }

    fn on_a_card(&self, is_upright: bool) -> (f32, f32) {
        const NARROWEST: f32 = 0.9;
        const WIDEST: f32 = 1.9;

        let shape = self.shape().clamp(NARROWEST, WIDEST);

        if is_upright {
            return (WIDE, (WIDE / shape).min(WIDE).floor());
        }

        let wide = if self.size.width > 0 {
            (TALL * shape).min(self.size.width as f32)
        } else {
            TALL * shape
        };

        (wide.max(TALL * NARROWEST).floor(), TALL)
    }

    fn card(&self, is_upright: bool, scale: f32) -> (f32, f32) {
        const NARROWEST_MADE_SMALLER: f32 = 96.0;

        let (wide, tall) = self.on_a_card(is_upright);

        let (wide, tall) = (
            (wide * scale).max(NARROWEST_MADE_SMALLER).floor(),
            (tall * scale).floor(),
        );

        (wide + 2.0 * INSIDE, HEAD + tall + 3.0 * INSIDE)
    }

    pub(crate) fn within(&self, (wide, tall): (f32, f32)) -> (f32, f32) {
        let shape = self.shape();
        let fitted = wide.min(tall * shape);

        (fitted.floor(), (fitted / shape).min(tall).floor())
    }
}

impl<M> Previews<M> {
    pub(crate) const fn foot(&self) -> f32 {
        if self.another.is_some() { FOOT } else { 0.0 }
    }

    pub(crate) fn of_the_rows(&self) -> f32 {
        self.windows.len() as f32 * ROW + 2.0 * AROUND_ROWS
    }

    fn most(&self) -> (f32, f32) {
        let (wide, tall) = self.room;

        (wide - 2.0 * FROM_THE_EDGE, tall - 2.0 * FROM_THE_EDGE)
    }

    fn tall_as_a_list(&self) -> f32 {
        (self.of_the_rows() + self.foot())
            .clamp(LOWEST, TALLEST)
            .min(self.most().1)
    }

    pub(crate) fn room_for_the_large(&self) -> (f32, f32) {
        let tall = self.tall_as_a_list() - 2.0 * AROUND_THE_LARGE;
        let most = WIDEST_LARGE.min(self.most().0 - 2.0 * AROUND_THE_LARGE - LIST);

        let widest = self
            .windows
            .iter()
            .map(|window| window.within((most.max(TALL), tall)).0)
            .fold(TALL, f32::max);

        (widest, tall)
    }

    fn layout(&self) -> Layout {
        const MOST_LINES: usize = 3;
        const SCALES: [f32; 9] = [1.0, 0.95, 0.9, 0.85, 0.8, 0.75, 0.7, 0.65, 0.6];

        let (wide, tall) = self.most();
        let count = self.windows.len();

        if count == 1 {
            return self.in_lines(1, 1.0);
        }

        (1..=MOST_LINES.min(count))
            .flat_map(|lines| SCALES.map(|scale| (lines, scale)))
            .map(|(lines, scale)| self.in_lines(lines, scale))
            .find(|layout| layout.size.0 <= wide && layout.size.1 <= tall)
            .unwrap_or_else(|| self.as_a_list())
    }

    fn as_a_list(&self) -> Layout {
        let size = (
            LIST + 2.0 * AROUND_THE_LARGE + self.room_for_the_large().0,
            self.tall_as_a_list(),
        );

        Layout {
            spread: Spread::List,
            size,
            foot: self.another.as_ref().map(|_| size.1 - FOOT),
        }
    }

    fn in_lines(&self, lines: usize, scale: f32) -> Layout {
        let sizes: Vec<(f32, f32)> = self
            .windows
            .iter()
            .map(|window| window.card(self.is_upright, scale))
            .collect();

        let (cards, (wide, below)) = if self.is_upright {
            in_columns(&sizes, lines)
        } else {
            in_rows(&sizes, lines)
        };
        let has_a_foot = self.windows.len() > 1 && self.another.is_some();

        Layout {
            spread: Spread::Cards(cards),
            size: (wide, if has_a_foot { below + FOOT } else { below }),
            foot: has_a_foot.then_some(below),
        }
    }

    pub fn into_leaf(self) -> Leaf<M> {
        let rests = self.layout();
        let (wide, tallest) = rests.size;

        Leaf {
            view: Element::Previews(Box::new(Arranged {
                previews: self,
                shown: rests.clone(),
                rests,
                regrouping: None,
            })),
            wide,
            tallest,
        }
    }
}

impl<M> Arranged<M> {
    pub(crate) fn height_unscrolled(&self) -> f32 {
        match self.shown.spread {
            Spread::Cards(_) => self.shown.size.1,
            Spread::List => self
                .shown
                .size
                .1
                .max(self.previews.of_the_rows() + self.previews.foot()),
        }
    }

    pub(crate) fn room_it_takes(&self) -> (f32, f32) {
        let (wide, tall) = self.rests.size;
        let from = self
            .regrouping
            .as_ref()
            .map_or((0.0, 0.0), |regrouping| regrouping.from.size);

        (wide.max(from.0), tall.max(from.1))
    }

    pub(crate) fn is_on_its_way(&self) -> bool {
        self.regrouping.is_some()
    }

    pub(crate) fn goes_on_from(&mut self, former: &Self, now: Instant) {
        if self.rests == former.rests {
            self.shown = former.shown.clone();
            self.regrouping.clone_from(&former.regrouping);
            return;
        }

        if let Some(from) = self.as_it_sets_off(former) {
            self.shown = from.clone();
            self.regrouping = Some(Regrouping { from, began: now });
        }
    }

    pub(crate) fn goes_on(&mut self, lasts: Duration, now: Instant) {
        let Some(Regrouping { from, began }) = &self.regrouping else {
            return;
        };
        let gone = now.saturating_duration_since(*began);

        if gone >= lasts {
            self.shown = self.rests.clone();
            self.regrouping = None;
            return;
        }

        let left = 1.0 - gone.as_secs_f32() / lasts.as_secs_f32();

        self.shown = from.on_the_way_to(&self.rests, 1.0 - left.powi(3));
    }

    fn as_it_sets_off(&self, former: &Self) -> Option<Layout> {
        let (Spread::Cards(rest), Spread::Cards(were)) = (&self.rests.spread, &former.shown.spread)
        else {
            return None;
        };
        let windows = &self.previews.windows;

        let before = |window: &str| {
            former
                .previews
                .windows
                .iter()
                .position(|known| known.window == window)
                .and_then(|at| were.get(at))
        };
        let is_of_others = windows.iter().all(|known| before(&known.window).is_none());

        if is_of_others {
            return None;
        }

        let mut cards: Vec<Rect> = Vec::with_capacity(rest.len());

        for (window, rest) in windows.iter().zip(rest) {
            let card = before(&window.window)
                .copied()
                .unwrap_or_else(|| match cards.last() {
                    Some(last) if self.previews.is_upright => Rect {
                        x: last.x,
                        y: last.bottom() + BETWEEN,
                        ..*rest
                    },
                    Some(last) => Rect {
                        x: last.right() + BETWEEN,
                        y: last.y,
                        ..*rest
                    },
                    None if self.previews.is_upright => Rect {
                        y: -rest.height,
                        ..*rest
                    },
                    None => Rect {
                        x: -rest.width,
                        ..*rest
                    },
                });

            cards.push(card);
        }

        Some(Layout {
            spread: Spread::Cards(cards),
            ..former.shown.clone()
        })
    }
}

impl Layout {
    fn on_the_way_to(&self, rests: &Self, share: f32) -> Self {
        let between = |from: f32, to: f32| (to - from).mul_add(share, from);

        let spread = match (&self.spread, &rests.spread) {
            (Spread::Cards(from), Spread::Cards(to)) => Spread::Cards(
                from.iter()
                    .zip(to)
                    .map(|(from, to)| {
                        Rect::new(
                            between(from.x, to.x),
                            between(from.y, to.y),
                            between(from.width, to.width),
                            between(from.height, to.height),
                        )
                    })
                    .collect(),
            ),
            (_, rests) => rests.clone(),
        };

        Self {
            spread,
            size: (
                between(self.size.0, rests.size.0),
                between(self.size.1, rests.size.1),
            ),
            foot: rests
                .foot
                .map(|foot| self.foot.map_or(foot, |from| between(from, foot))),
        }
    }
}

fn shared_out(count: usize, lines: usize) -> impl Iterator<Item = std::ops::Range<usize>> {
    let (each, over) = (count / lines, count % lines);

    (0..lines).map(move |line| {
        let first = line * each + line.min(over);

        first..first + each + usize::from(line < over)
    })
}

fn in_rows(sizes: &[(f32, f32)], lines: usize) -> (Vec<Rect>, (f32, f32)) {
    const GROWS_BY_AT_MOST: f32 = 0.25;

    let wide = |row: &[(f32, f32)]| {
        row.iter().map(|(wide, _)| wide).sum::<f32>() + (row.len() - 1) as f32 * BETWEEN
    };
    let widest = shared_out(sizes.len(), lines)
        .map(|row| wide(&sizes[row]))
        .fold(0.0, f32::max);
    let mut cards = Vec::with_capacity(sizes.len());
    let mut y = BETWEEN;

    for row in shared_out(sizes.len(), lines) {
        let row = &sizes[row];
        let tallest = row.iter().map(|(_, tall)| *tall).fold(0.0, f32::max);
        let spare = widest - wide(row);

        let fills_the_row = spare <= GROWS_BY_AT_MOST * wide(row);

        let (mut x, each, over) = if fills_the_row {
            let each = (spare / row.len() as f32).floor();

            (BETWEEN, each, (spare - each * row.len() as f32) as usize)
        } else {
            (BETWEEN + (spare / 2.0).floor(), 0.0, 0)
        };

        for (at, (wide, _)) in row.iter().enumerate() {
            let wide = wide + each + f32::from(u8::from(at < over));

            cards.push(Rect::new(x, y, wide, tallest));
            x += wide + BETWEEN;
        }

        y += tallest + BETWEEN;
    }

    (cards, (widest + 2.0 * BETWEEN, y))
}

fn in_columns(sizes: &[(f32, f32)], lines: usize) -> (Vec<Rect>, (f32, f32)) {
    let wide = sizes.iter().map(|(wide, _)| *wide).fold(0.0, f32::max);
    let rows = sizes.len().div_ceil(lines);
    let mut tallest = vec![0.0_f32; rows];

    for column in shared_out(sizes.len(), lines) {
        for (tallest, (_, tall)) in tallest.iter_mut().zip(&sizes[column]) {
            *tallest = tallest.max(*tall);
        }
    }

    let mut cards = Vec::with_capacity(sizes.len());

    for (at, column) in shared_out(sizes.len(), lines).enumerate() {
        let x = BETWEEN + at as f32 * (wide + BETWEEN);
        let mut y = BETWEEN;

        for tall in tallest.iter().take(column.len()) {
            cards.push(Rect::new(x, y, wide, *tall));
            y += tall + BETWEEN;
        }
    }

    let below = tallest.iter().map(|tall| tall + BETWEEN).sum::<f32>() + BETWEEN;

    (cards, (BETWEEN + lines as f32 * (wide + BETWEEN), below))
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use vde_core::Size;
    use vde_widgets::Rect;

    use super::{Arranged, FOOT, LIST, Preview, Previews, Spread};
    use crate::element::Element;

    const A_SCREEN: Size = Size {
        width: 1920,
        height: 1080,
    };
    const ROOM: (f32, f32) = (1920.0, 1032.0);
    const NARROW: (f32, f32) = (560.0, 912.0);
    const UPRIGHT: (f32, f32) = (1872.0, 1080.0);
    const MIXED: [Size; 4] = [
        A_SCREEN,
        Size {
            width: 800,
            height: 600,
        },
        Size {
            width: 400,
            height: 900,
        },
        Size {
            width: 3000,
            height: 500,
        },
    ];

    fn of_windows(sizes: &[Size], is_upright: bool, room: (f32, f32)) -> Previews<()> {
        let window = |(at, size): (usize, &Size)| Preview {
            window: at.to_string(),
            title: String::new(),
            size: *size,
            picture: None,
            is_in_front: false,
            is_put_away: false,
            brought: (),
            closed: (),
            menu: None,
        };

        Previews {
            is_upright,
            room,
            windows: sizes.iter().enumerate().map(window).collect(),
            another: Some(("New window".to_owned(), ())),
        }
    }

    fn mixed(count: usize) -> Vec<Size> {
        MIXED.into_iter().cycle().take(count).collect()
    }

    fn cards_of(previews: &Previews<()>) -> Option<Vec<Rect>> {
        match previews.layout().spread {
            Spread::Cards(cards) => Some(cards),
            Spread::List => None,
        }
    }

    fn arranged(previews: Previews<()>) -> Arranged<()> {
        match previews.into_leaf().view {
            Element::Previews(arranged) => *arranged,
            _ => unreachable!(),
        }
    }

    fn rows_of(cards: &[Rect]) -> usize {
        let mut rows: Vec<i32> = cards.iter().map(|card| card.y as i32).collect();

        rows.sort_unstable();
        rows.dedup();
        rows.len()
    }

    #[test]
    fn a_card_is_as_wide_as_the_picture_of_its_window() {
        for (width, height, wide) in [
            (1920, 1080, 227.0),
            (1000, 1000, 128.0),
            (800, 600, 170.0),
            (180, 100, 180.0),
            (400, 900, 115.0),
            (3000, 500, 243.0),
        ] {
            let all = of_windows(&[Size { width, height }], false, ROOM);
            let layout = all.layout();

            assert_eq!(all.windows[0].on_a_card(false), (wide, 128.0));
            assert_eq!(layout.size, (wide + 28.0, 180.0), "{width} × {height}");
            assert_eq!(
                layout.spread,
                Spread::Cards(vec![Rect::new(6.0, 6.0, wide + 16.0, 168.0)])
            );
        }
    }

    #[test]
    fn a_few_windows_are_as_large_as_one_and_lie_in_one_row() {
        for count in [2, 5] {
            let all = of_windows(&vec![A_SCREEN; count], false, ROOM);
            let layout = all.layout();
            let cards = cards_of(&all).unwrap();

            assert_eq!(rows_of(&cards), 1);
            assert!(
                cards
                    .iter()
                    .all(|card| (card.width, card.height) == (243.0, 168.0))
            );
            assert_eq!(
                layout.size,
                (6.0 + count as f32 * 249.0, 6.0 + 168.0 + 6.0 + FOOT)
            );
            assert_eq!(layout.foot, Some(180.0));
        }
    }

    #[test]
    fn what_does_not_fit_gets_smaller_together_then_lies_in_rows_and_at_last_is_a_list() {
        let looks = |count: usize, room| {
            cards_of(&of_windows(&vec![A_SCREEN; count], false, room))
                .map(|cards| (rows_of(&cards), cards[0].height))
        };

        assert_eq!(looks(7, ROOM), Some((1, 168.0)));
        assert_eq!(looks(8, ROOM), Some((1, 161.0)));
        assert_eq!(looks(12, ROOM), Some((1, 116.0)));
        assert_eq!(looks(13, ROOM), Some((2, 168.0)));
        assert_eq!(looks(36, ROOM), Some((3, 116.0)));
        assert_eq!(looks(40, ROOM), None);
        assert_eq!(looks(2, NARROW), Some((1, 168.0)));
        assert_eq!(looks(5, NARROW), Some((2, 129.0)));
        assert_eq!(looks(12, NARROW), None);
    }

    #[test]
    fn no_card_is_outside_and_the_gaps_are_the_same_everywhere() {
        for (is_upright, room) in [
            (false, ROOM),
            (false, NARROW),
            (false, (1280.0, 420.0)),
            (true, UPRIGHT),
            (true, (512.0, 560.0)),
        ] {
            for count in [1, 2, 5, 12, 40] {
                let all = of_windows(&mixed(count), is_upright, room);
                let (wide, tall) = all.layout().size;
                let of = format!("{count} windows in {room:?}");

                assert!(wide <= room.0 - 12.0 && tall <= room.1 - 12.0, "{of}");

                let Some(cards) = cards_of(&all) else {
                    assert!(count > 5 || room.1 < 600.0, "{of}");

                    continue;
                };
                let below = all.layout().foot.unwrap_or(tall);

                let first = |of: fn(&Rect) -> f32| cards.iter().map(of).fold(f32::MAX, f32::min);
                let last = |of: fn(&Rect) -> f32| cards.iter().map(of).fold(0.0, f32::max);

                assert_eq!(cards.len(), count);
                assert!((first(|card| card.x) - 6.0).abs() < 1.0, "{of}");
                assert!((wide - last(Rect::right) - 6.0).abs() < 1.0, "{of}");
                assert_eq!(first(|card| card.y), 6.0, "{of}");
                assert_eq!(below - last(Rect::bottom), 6.0, "{of}");

                for pair in cards.windows(2) {
                    let (one, other) = (pair[0], pair[1]);

                    if one.y == other.y {
                        assert_eq!(one.height, other.height, "{of}");
                        assert_eq!(other.x - one.right(), 6.0, "{of}");
                    } else if one.x == other.x {
                        assert_eq!(other.y - one.bottom(), 6.0, "{of}");
                    }
                }

                for (at, one) in cards.iter().enumerate() {
                    for other in &cards[at + 1..] {
                        let shared = one.shared_with(other);

                        assert!(shared.width == 0.0 || shared.height == 0.0, "{of}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_row_that_is_a_little_shorter_reaches_both_edges_and_a_much_shorter_one_is_in_the_middle() {
        let edges = |sizes: &[Size]| {
            let all = of_windows(sizes, false, NARROW);
            let cards = cards_of(&all).unwrap();
            let below: Vec<&Rect> = cards.iter().filter(|card| card.y > cards[0].y).collect();

            (
                below[0].x,
                all.layout().size.0 - below[below.len() - 1].right(),
            )
        };
        let [large, small, ..] = MIXED;

        assert_eq!(
            edges(&[large, large, large, large, large, small]),
            (6.0, 6.0)
        );

        let (left, right) = edges(&[large; 5]);

        assert!(left > 50.0 && (left - right).abs() <= 1.0);
    }

    #[test]
    fn along_an_upright_taskbar_the_cards_lie_below_one_another_and_then_in_columns() {
        let columns = |count: usize| {
            let cards = cards_of(&of_windows(&vec![A_SCREEN; count], true, UPRIGHT)).unwrap();
            let mut columns: Vec<i32> = cards.iter().map(|card| card.x as i32).collect();

            columns.dedup();
            columns.len()
        };

        assert_eq!(columns(5), 1);
        assert_eq!(columns(12), 2);
    }

    #[test]
    fn the_list_scrolls_once_it_is_taller_than_the_leaf_may_be() {
        let leaf = of_windows(&[A_SCREEN; 40], false, ROOM).into_leaf();
        let many = arranged(of_windows(&[A_SCREEN; 40], false, ROOM));
        let low = of_windows(&[A_SCREEN; 9], true, (500.0, 300.0)).into_leaf();

        assert!(leaf.wide > LIST);
        assert_eq!(leaf.tallest, 410.0);
        assert_eq!(many.height_unscrolled(), 40.0 * 34.0 + 10.0 + FOOT);
        assert!(low.tallest <= 300.0 - 12.0);
    }

    #[test]
    fn what_is_shown_large_does_not_change_the_size_of_the_leaf() {
        let all = of_windows(&MIXED, false, ROOM);
        let room = all.room_for_the_large();

        for window in &all.windows {
            let (wide, tall) = window.within(room);

            assert!(wide <= room.0 && tall <= room.1);
        }
    }

    #[test]
    fn a_leaf_that_changes_again_on_its_way_goes_on_from_where_it_is() {
        const LASTS: Duration = Duration::from_millis(200);

        let began = Instant::now();
        let halfway = began + LASTS / 2;
        let first = arranged(of_windows(&[A_SCREEN; 5], false, ROOM));
        let mut second = arranged(of_windows(&[A_SCREEN; 4], false, ROOM));

        second.goes_on_from(&first, began);

        assert_eq!(second.shown.size, first.shown.size);

        second.goes_on(LASTS, halfway);

        let mut again = arranged(of_windows(&[A_SCREEN; 4], false, ROOM));
        let mut third = arranged(of_windows(&[A_SCREEN; 3], false, ROOM));

        again.goes_on_from(&second, halfway);
        third.goes_on_from(&second, halfway);

        assert_eq!(again.shown, second.shown);
        assert!(again.is_on_its_way());
        assert_eq!(third.shown.size, second.shown.size);
        assert!(third.shown.size.0 < first.shown.size.0);

        third.goes_on(LASTS, halfway + LASTS);

        assert!(!third.is_on_its_way());
        assert_eq!(third.shown, third.rests);
    }
}
