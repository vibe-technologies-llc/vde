use std::{
    ptr,
    sync::atomic::{AtomicU64, Ordering},
};

use vde_core::{Rect, Seen};

use crate::pipelines::Laid;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Letter(Laid);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Worn {
    AsWritten { opacity: f32 },
    Anew { colour: [f32; 4], behind: f32 },
}

#[derive(Debug)]
pub struct Text {
    number: u64,
    letters: Vec<Letter>,
    count: usize,
    reaches: Reach,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct TextAt<'a> {
    pub text: &'a Text,
    pub at: [i32; 2],
    pub worn: Worn,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Held {
    first: usize,
    number: u64,
    at: [i32; 2],
    worn: Worn,
    round: usize,
}

#[derive(Clone, Copy, Debug)]
struct Reach {
    from: [f32; 2],
    to: [f32; 2],
}

impl Letter {
    #[inline]
    pub const fn of(area: [f32; 4], seen: Seen, colour: [f32; 4], behind: f32) -> Self {
        Self(Laid::letter(area, seen, colour, behind))
    }
}

impl Reach {
    const NOTHING: Self = Self {
        from: [f32::INFINITY; 2],
        to: [f32::NEG_INFINITY; 2],
    };

    const fn with(self, letter: &Letter) -> Self {
        let [x, y, width, height] = letter.0.area();
        let Self { from, to } = self;

        Self {
            from: [from[0].min(x), from[1].min(y)],
            to: [to[0].max(x + width), to[1].max(y + height)],
        }
    }

    fn of<'l>(letters: impl IntoIterator<Item = &'l Letter>) -> Self {
        letters.into_iter().fold(Self::NOTHING, Self::with)
    }

    fn pixels_from(self, [x, y]: [i32; 2]) -> Rect {
        let Self { from, to } = self;

        if from[0] > to[0] {
            return Rect::default();
        }

        let (left, top) = (from[0].floor() as i32, from[1].floor() as i32);

        Rect::new(
            left.saturating_add(x),
            top.saturating_add(y),
            (to[0].ceil() as i32).saturating_sub(left),
            (to[1].ceil() as i32).saturating_sub(top),
        )
    }
}

impl From<Vec<Letter>> for Text {
    fn from(letters: Vec<Letter>) -> Self {
        static NUMBERS: AtomicU64 = AtomicU64::new(1);

        Self {
            number: NUMBERS.fetch_add(1, Ordering::Relaxed),
            reaches: Reach::of(&letters),
            count: letters.len(),
            letters,
        }
    }
}

impl Text {
    pub fn with_room_to_change(letters: Vec<Letter>) -> Self {
        const ROOM_FOR: usize = 32;

        Self {
            count: letters.len().next_multiple_of(ROOM_FOR),
            ..Self::from(letters)
        }
    }

    pub const fn count(&self) -> usize {
        self.count
    }

    pub fn reaches_from(&self, at: [i32; 2]) -> Rect {
        self.reaches.pixels_from(at)
    }
}

impl PartialEq for TextAt<'_> {
    fn eq(&self, other: &Self) -> bool {
        ptr::eq(self.text, other.text) && self.at == other.at && self.worn == other.worn
    }
}

impl Held {
    pub const fn first(&self) -> usize {
        self.first
    }

    pub fn lay(&self, text: &Text, all: &mut Vec<Laid>) {
        let &Self {
            at, worn, round, ..
        } = self;

        all.clear();
        all.reserve(text.count);
        all.extend(
            text.letters
                .iter()
                .map(|letter| letter.0.written_at(at, worn).within(round)),
        );
        all.resize(text.count, Laid::NOTHING);
    }
}

impl TextAt<'_> {
    pub const fn held(self, first: usize, round: usize) -> Held {
        Held {
            first,
            number: self.text.number,
            at: self.at,
            worn: self.worn,
            round,
        }
    }

    pub fn reaches(&self) -> Rect {
        self.text.reaches_from(self.at)
    }

    pub fn changed_into(self, now: Self) -> Vec<Rect> {
        if ptr::eq(self.text, now.text) || self.at != now.at || self.worn != now.worn {
            return vec![self.reaches(), now.reaches()];
        }

        let (before, after) = (&self.text.letters, &now.text.letters);

        if before.len() == after.len() {
            return changed_one_by_one(before, after, self.at);
        }

        let alike = |(before, now): &(&Letter, &Letter)| before == now;
        let first = before.iter().zip(after).take_while(alike).count();
        let most = before.len().min(after.len()) - first;

        let last = before
            .iter()
            .rev()
            .zip(after.iter().rev())
            .take(most)
            .take_while(alike)
            .count();

        [before, after]
            .map(|letters| Reach::of(&letters[first..letters.len() - last]).pixels_from(self.at))
            .into_iter()
            .filter(|area| !area.is_empty())
            .collect()
    }
}

fn changed_one_by_one(before: &[Letter], now: &[Letter], at: [i32; 2]) -> Vec<Rect> {
    let mut areas = Vec::new();
    let mut reach = None;

    for (before, now) in before.iter().zip(now) {
        if before == now {
            areas.extend(reach.take().map(|reach: Reach| reach.pixels_from(at)));
        } else {
            reach = Some(reach.unwrap_or(Reach::NOTHING).with(before).with(now));
        }
    }

    areas.extend(reach.map(|reach| reach.pixels_from(at)));
    areas
}

#[cfg(test)]
mod tests {
    use vde_core::{Rect, Seen};

    use super::{Letter, Text, TextAt, Worn};
    use crate::pipelines::Laid;

    const PLAIN: Worn = Worn::AsWritten { opacity: 1.0 };

    fn text(places: &[(f32, f32)]) -> Text {
        let letter = |(x, origin): &(f32, f32)| {
            let seen = Seen {
                origin: [*origin, 0.0],
                ..Seen::WHOLE
            };

            Letter::of([*x, 0.0, 8.0, 10.0], seen, [1.0; 4], 0.0)
        };

        Text::from(places.iter().map(letter).collect::<Vec<_>>())
    }

    fn changed(before: &[(f32, f32)], now: &[(f32, f32)]) -> Vec<Rect> {
        let (before, now) = (text(before), text(now));
        let at = |text| TextAt {
            text,
            at: [100, 50],
            worn: PLAIN,
        };

        at(&before).changed_into(at(&now))
    }

    #[test]
    fn a_letter_that_is_another_changes_its_place_and_no_other() {
        let before = [(0.0, 0.1), (10.0, 0.2), (20.0, 0.3), (30.0, 0.4)];
        let now = [(0.0, 0.1), (10.0, 0.9), (20.0, 0.3), (30.0, 0.8)];

        assert_eq!(changed(&before, &before), []);
        assert_eq!(
            changed(&before, &now),
            [Rect::new(110, 50, 8, 10), Rect::new(130, 50, 8, 10)]
        );
    }

    #[test]
    fn a_text_with_room_to_change_takes_as_much_room_and_reaches_no_farther() {
        let plain = text(&[(5.0, 0.1), (10.0, 0.2)]);
        let roomy = Text::with_room_to_change(plain.letters.clone());
        let mut laid = Vec::new();

        let held = TextAt {
            text: &roomy,
            at: [3, 4],
            worn: PLAIN,
        }
        .held(0, 0);

        held.lay(&roomy, &mut laid);

        assert_eq!((plain.count(), roomy.count(), laid.len()), (2, 32, 32));
        assert_eq!(laid[2..], [Laid::NOTHING; 30]);
        assert_eq!(roomy.reaches_from([3, 4]), plain.reaches_from([3, 4]));
    }

    #[test]
    fn a_letter_that_came_between_others_changes_only_what_it_moved() {
        let before = [(0.0, 0.1), (10.0, 0.2), (20.0, 0.3)];
        let now = [(0.0, 0.1), (10.0, 0.9), (20.0, 0.2), (30.0, 0.3)];

        assert_eq!(
            changed(&before, &now),
            [Rect::new(110, 50, 18, 10), Rect::new(110, 50, 28, 10)]
        );
        assert_eq!(changed(&before, &before[..2]), [Rect::new(120, 50, 8, 10)]);
    }

    #[test]
    fn a_text_that_moved_or_is_worn_anew_changes_where_it_was_and_where_it_is() {
        let text = text(&[(0.0, 0.1), (10.0, 0.2)]);
        let at = |at, worn| TextAt {
            text: &text,
            at,
            worn,
        };
        let anew = Worn::Anew {
            colour: [0.5; 4],
            behind: 1.0,
        };

        assert_eq!(
            at([0, 0], PLAIN).changed_into(at([0, 7], PLAIN)),
            [Rect::new(0, 0, 18, 10), Rect::new(0, 7, 18, 10)]
        );
        assert_eq!(at([3, 4], PLAIN), at([3, 4], PLAIN));
        assert_ne!(at([3, 4], PLAIN), at([3, 4], anew));
    }
}
