use std::{
    ops::Range,
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant},
};

use vde_core::Picture;
use vde_widgets::Rect;

use crate::{
    album::LaidAlbum,
    element::{Branch, Element, Menus, Turned},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    Only(usize),
    Also(usize),
    UpTo(usize),
    AlsoUpTo(usize),
    Stand(usize),
    Within { items: Vec<usize>, keeps: bool },
    All,
    Nothing,
    Open(usize),
    OpenElsewhere(usize),
    Name(usize),
    Letter(char),
    Out,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Spans(Vec<Range<usize>>);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Chosen {
    items: Spans,
    kept: Option<Spans>,
    from: Option<usize>,
    stands_at: Option<usize>,
}

pub type Gives = Rc<dyn Fn() -> Carried>;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Carried {
    pub paths: Vec<PathBuf>,
    pub seen: Option<Picture>,
}

#[derive(Clone)]
pub struct Picks<M> {
    pub chosen: Rc<Chosen>,
    pub has_the_keys: bool,
    pub said: Turned<M, Pick>,
    pub menu: Option<Menus<M>>,
    pub gives: Option<Gives>,
}

#[derive(Clone)]
pub struct Listed<M> {
    pub made: Rc<dyn Fn(usize) -> Element<M>>,
    pub rect: Rect,
    pub count: usize,
    pub columns: usize,
    pub step: (f32, f32),
    pub size: (f32, f32),
    pub album: Option<Rc<LaidAlbum>>,
    pub picks: Picks<M>,
}

#[derive(Clone, Debug, Default)]
pub struct TypedAhead {
    letters: String,
    last: Option<Instant>,
}

impl TypedAhead {
    pub fn place_of<'a>(
        &mut self,
        (letter, now): (char, Instant),
        stands_at: Option<usize>,
        count: usize,
        named: impl Fn(usize) -> Option<&'a str>,
    ) -> Option<usize> {
        const TOGETHER: Duration = Duration::from_millis(900);

        let is_going_on = self
            .last
            .is_some_and(|at| now.saturating_duration_since(at) < TOGETHER);

        if !is_going_on {
            self.letters.clear();
        }

        self.last = Some(now);
        self.letters.extend(letter.to_lowercase());

        let is_one_again = {
            let mut letters = self.letters.chars();

            let first = letters.next();

            letters.clone().next().is_some() && letters.all(|letter| Some(letter) == first)
        };
        let sought: String = if is_one_again {
            self.letters.chars().take(1).collect()
        } else {
            self.letters.clone()
        };
        let stood = stands_at.unwrap_or_default();

        let from = if is_going_on && !is_one_again {
            stood
        } else {
            stood + usize::from(stands_at.is_some())
        };

        (0..count)
            .map(|place| (from + place) % count)
            .find(|place| {
                named(*place).is_some_and(|name| name.to_lowercase().starts_with(&sought))
            })
    }
}

impl Spans {
    fn of(range: Range<usize>) -> Self {
        let mut spans = Self::default();

        spans.add(range);
        spans
    }

    fn these(items: impl IntoIterator<Item = usize>) -> Self {
        let mut spans = Self::default();

        for at in items {
            spans.add(at..at + 1);
        }

        spans
    }

    fn at(&self, at: usize) -> Option<usize> {
        let place = self.0.partition_point(|span| span.end <= at);

        self.0
            .get(place)
            .is_some_and(|span| span.start <= at)
            .then_some(place)
    }

    fn add(&mut self, range: Range<usize>) {
        if range.is_empty() {
            return;
        }

        let first = self.0.partition_point(|span| span.end < range.start);
        let past = self.0.partition_point(|span| span.start <= range.end);

        let merged = self.0[first..past].iter().fold(range, |merged, span| {
            merged.start.min(span.start)..merged.end.max(span.end)
        });

        self.0.splice(first..past, [merged]);
    }

    fn remove(&mut self, at: usize) -> bool {
        let Some(place) = self.at(at) else {
            return false;
        };
        let span = self.0[place].clone();
        let left = [span.start..at, at + 1..span.end];

        self.0.splice(
            place..=place,
            left.into_iter().filter(|span| !span.is_empty()),
        );
        true
    }

    fn count(&self) -> usize {
        self.0.iter().map(ExactSizeIterator::len).sum()
    }

    fn items(&self) -> impl Iterator<Item = usize> {
        self.0.iter().flat_map(Range::clone)
    }

    fn runs_within(&self, range: Range<usize>) -> impl Iterator<Item = Range<usize>> {
        let first = self.0.partition_point(|span| span.end <= range.start);

        self.0[first..]
            .iter()
            .take_while(move |span| span.start < range.end)
            .cloned()
    }
}

impl Chosen {
    pub fn only(at: usize) -> Self {
        Self {
            items: Spans::of(at..at + 1),
            kept: None,
            from: Some(at),
            stands_at: Some(at),
        }
    }

    pub fn these(items: impl IntoIterator<Item = usize>) -> Self {
        let items = Spans::these(items);
        let first = items.items().next();

        Self {
            items,
            kept: None,
            from: first,
            stands_at: first,
        }
    }

    pub fn holds(&self, at: usize) -> bool {
        self.items.at(at).is_some()
    }

    pub fn items(&self) -> impl Iterator<Item = usize> {
        self.items.items()
    }

    pub fn runs_within(&self, range: Range<usize>) -> impl Iterator<Item = Range<usize>> {
        self.items.runs_within(range)
    }

    pub fn count(&self) -> usize {
        self.items.count()
    }

    pub fn is_empty(&self) -> bool {
        self.items.0.is_empty()
    }

    pub const fn stands_at(&self) -> Option<usize> {
        self.stands_at
    }

    #[must_use]
    pub fn moved(&self, to: impl Fn(usize) -> Option<usize>) -> Self {
        let moved = |spans: &Spans| {
            let mut places: Vec<usize> = spans.items().filter_map(&to).collect();

            places.sort_unstable();
            Spans::these(places)
        };

        Self {
            items: moved(&self.items),
            kept: self.kept.as_ref().map(moved),
            from: self.from.and_then(&to),
            stands_at: self.stands_at.and_then(&to),
        }
    }

    pub fn take(&mut self, pick: &Pick, count: usize) {
        match pick {
            Pick::Within { items, keeps } => {
                let kept = self.kept.get_or_insert_with(|| {
                    if *keeps {
                        std::mem::take(&mut self.items)
                    } else {
                        Spans::default()
                    }
                });
                let mut chosen = kept.clone();

                for at in items {
                    chosen.add(*at..at + 1);
                }

                self.items = chosen;
                self.stands_at = items.last().copied().or(self.stands_at);
                self.from = self.from.or(items.first().copied());
                return;
            }

            Pick::Only(at) | Pick::Open(at) | Pick::OpenElsewhere(at) | Pick::Name(at) => {
                *self = Self::only(*at);
            }

            Pick::Also(at) => {
                if !self.items.remove(*at) {
                    self.items.add(*at..at + 1);
                }

                self.from = Some(*at);
                self.stands_at = Some(*at);
            }

            Pick::UpTo(at) | Pick::AlsoUpTo(at) => {
                let from = self.from.unwrap_or(*at);
                let span = from.min(*at)..from.max(*at) + 1;

                if matches!(pick, Pick::UpTo(_)) {
                    self.items = Spans::of(span);
                } else {
                    self.items.add(span);
                }

                self.from = Some(from);
                self.stands_at = Some(*at);
            }

            Pick::Stand(at) => {
                self.from = Some(*at);
                self.stands_at = Some(*at);
            }

            Pick::All => self.items = Spans::of(0..count),
            Pick::Nothing => self.items = Spans::default(),
            Pick::Letter(_) | Pick::Out => {}
        }

        self.kept = None;
    }
}

impl<M> Listed<M> {
    pub fn rect_of(&self, at: usize) -> Rect {
        if let Some(album) = &self.album {
            return album.rect_of(at).moved(self.rect.x, self.rect.y);
        }

        Rect::new(
            self.rect.x + (at % self.columns) as f32 * self.step.0,
            self.rect.y + (at / self.columns) as f32 * self.step.1,
            self.size.0,
            self.size.1,
        )
    }

    pub fn within(&self, band: Rect) -> Vec<usize> {
        let meets = |at: &usize| {
            let item = self.rect_of(*at);

            item.x < band.right()
                && band.x < item.right()
                && item.y < band.bottom()
                && band.y < item.bottom()
        };

        if let Some(album) = &self.album {
            return album
                .between(band.y - self.rect.y, band.bottom() - self.rect.y)
                .filter(meets)
                .collect();
        }

        let row = |y: f32| ((y - self.rect.y) / self.step.1).floor().max(0.0) as usize;
        let (first, last) = (row(band.y), row(band.bottom()) + 1);

        (first * self.columns..self.count.min(last * self.columns))
            .filter(meets)
            .collect()
    }

    pub fn branch(&self, at: usize) -> Option<Branch<M>>
    where
        M: Clone,
    {
        if at >= self.count {
            return None;
        }

        match (self.made)(at).bare() {
            Element::Branch(branch, _) => Some((**branch).clone()),
            _ => None,
        }
    }

    pub fn nearest_to(&self, (x, y): (f32, f32)) -> Option<usize> {
        let last = self.count.checked_sub(1)?;

        if let Some(album) = &self.album {
            return Some(album.nearest_to((x - self.rect.x, y - self.rect.y)));
        }

        let place = |at: f32, step: f32| (at / step.max(1.0)).floor().max(0.0) as usize;
        let across = place(x - self.rect.x, self.step.0).min(self.columns - 1);

        Some((place(y - self.rect.y, self.step.1) * self.columns + across).min(last))
    }

    pub fn beside(&self, right: isize, down: isize) -> Option<usize> {
        let last = self.count.checked_sub(1)?;
        let Some(at) = self.picks.chosen.stands_at().filter(|at| *at <= last) else {
            return Some(if right > last as isize { last } else { 0 });
        };

        if let Some(album) = self.album.as_ref().filter(|_| down != 0) {
            return Some(album.beside(at, down));
        }

        let row = down.saturating_mul(self.columns as isize);

        let next = at.saturating_add_signed(right).saturating_add_signed(row);

        if next > last {
            let is_in_the_last_row = at / self.columns == last / self.columns;

            Some(if is_in_the_last_row && down == 1 {
                at
            } else {
                last
            })
        } else if down < 0 && (at as isize) < -row {
            Some(at % self.columns)
        } else {
            Some(next)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use vde_widgets::Rect;

    use super::{Chosen, Listed, Pick, Picks};
    use crate::element::Element;

    fn after(picks: &[Pick]) -> Vec<usize> {
        let mut chosen = Chosen::default();

        for pick in picks {
            chosen.take(pick, 10);
        }

        chosen.items().collect()
    }

    fn listed(stands_at: Option<usize>) -> Listed<Pick> {
        Listed {
            made: Rc::new(|_| Element::Spread),
            rect: Rect::new(10.0, 20.0, 300.0, 1000.0),
            count: 10,
            columns: 4,
            step: (50.0, 60.0),
            size: (48.0, 58.0),
            album: None,
            picks: Picks {
                has_the_keys: true,
                chosen: Rc::new(stands_at.map(Chosen::only).unwrap_or_default()),
                said: Rc::new(|pick| pick),
                menu: None,
                gives: None,
            },
        }
    }

    #[test]
    fn items_are_picked_one_by_one_up_to_another_or_all_at_once() {
        assert_eq!(after(&[Pick::Only(3), Pick::Only(5)]), [5]);
        assert_eq!(after(&[Pick::Only(3), Pick::Also(5), Pick::Also(3)]), [5]);
        assert_eq!(
            after(&[Pick::Only(3), Pick::UpTo(5), Pick::UpTo(2)]),
            [2, 3]
        );
        assert_eq!(after(&[Pick::All]).len(), 10);
        assert_eq!(after(&[Pick::All, Pick::Nothing]), []);
    }

    #[test]
    fn ctrl_moves_the_standing_place_alone_and_ctrl_shift_adds_a_stretch() {
        assert_eq!(after(&[Pick::Only(1), Pick::Stand(4)]), [1]);
        assert_eq!(
            after(&[Pick::Only(1), Pick::Stand(4), Pick::Also(4)]),
            [1, 4]
        );
        assert_eq!(
            after(&[Pick::Only(1), Pick::Also(4), Pick::AlsoUpTo(6)]),
            [1, 4, 5, 6]
        );
        assert_eq!(
            after(&[Pick::Only(5), Pick::Stand(2), Pick::UpTo(3)]),
            [2, 3]
        );
    }

    #[test]
    fn a_hundred_thousand_chosen_are_one_stretch_and_one_can_be_taken_out_of_it() {
        let mut chosen = Chosen::default();

        chosen.take(&Pick::All, 100_000);

        assert_eq!(chosen.items.0.len(), 1);
        assert_eq!(chosen.count(), 100_000);

        chosen.take(&Pick::Also(50_000), 100_000);

        assert_eq!(chosen.items.0, [0..50_000, 50_001..100_000]);
        assert!(!chosen.holds(50_000));
        assert!(chosen.holds(49_999) && chosen.holds(99_999) && !chosen.holds(100_000));
        assert_eq!(
            chosen.runs_within(49_990..50_010).collect::<Vec<_>>(),
            [0..50_000, 50_001..100_000]
        );

        chosen.take(&Pick::Also(50_000), 100_000);

        assert_eq!(chosen.items.0.len(), 1);
    }

    #[test]
    fn stretches_that_touch_become_one() {
        let mut chosen = Chosen::these([5, 1, 3]);

        assert_eq!(chosen.items.0, [1..2, 3..4, 5..6]);

        chosen.take(&Pick::Also(2), 10);
        chosen.take(&Pick::Also(4), 10);

        assert_eq!(chosen.items.0, std::iter::once(1..6).collect::<Vec<_>>());
    }

    #[test]
    fn the_item_nearest_to_a_point_is_found_inside_and_past_the_ends() {
        let listed = listed(None);

        assert_eq!(listed.nearest_to((10.0, 20.0)), Some(0));
        assert_eq!(listed.nearest_to((120.0, 85.0)), Some(6));
        assert_eq!(listed.nearest_to((900.0, 5000.0)), Some(9));
        assert_eq!(listed.nearest_to((-50.0, -50.0)), Some(0));
    }

    #[test]
    fn a_band_picks_what_is_in_it_now_and_keeps_what_was_picked_before_it() {
        let within = |items: &[usize], keeps| Pick::Within {
            items: items.to_vec(),
            keeps,
        };

        assert_eq!(
            after(&[Pick::Only(9), within(&[1, 2], true), within(&[1], true)]),
            [1, 9]
        );
        assert_eq!(after(&[Pick::Only(9), within(&[1, 2], false)]), [1, 2]);
    }

    #[test]
    fn what_is_chosen_goes_along_when_the_items_move() {
        let mut chosen = Chosen::only(3);

        chosen.take(&Pick::UpTo(5), 10);

        let moved = chosen.moved(|at| (at != 4).then_some(at + 1));

        assert_eq!(moved.items().collect::<Vec<usize>>(), [4, 6]);
        assert_eq!(moved.stands_at(), Some(6));
    }

    #[test]
    fn a_band_over_a_grid_meets_the_cells_below_it() {
        let listed = listed(None);

        assert_eq!(
            listed.within(Rect::new(70.0, 30.0, 60.0, 60.0)),
            [1, 2, 5, 6]
        );
        assert_eq!(
            listed.within(Rect::new(0.0, 0.0, 400.0, 900.0)).len(),
            listed.count
        );
        assert!(
            listed
                .within(Rect::new(0.0, 500.0, 400.0, 900.0))
                .is_empty()
        );
    }

    #[test]
    fn keys_go_through_a_grid_and_stop_at_its_ends() {
        let from = |at, right, down| listed(Some(at)).beside(right, down).unwrap();

        assert_eq!(listed(None).beside(1, 0), Some(0));
        assert_eq!(from(3, 1, 0), 4);
        assert_eq!(from(0, -1, 0), 0);
        assert_eq!(from(5, 0, -1), 1);
        assert_eq!(from(2, 0, -1), 2);
        assert_eq!(from(5, 0, 1), 9);
        assert_eq!(from(7, 0, 1), 9);
        assert_eq!(from(8, 0, 1), 8);
        assert_eq!(from(1, 0, 10), 9);
        assert_eq!(from(9, 0, -10), 1);
    }
}
