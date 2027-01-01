use std::{collections::VecDeque, io, sync::Arc, time::SystemTime};

use vde_toolkit::wayland::{Copied, News};

use crate::{
    kind::{Seen, What},
    pinned::Pinned,
};

#[derive(Clone, Debug)]
pub struct Kept {
    pub copied: Arc<Copied>,
    pub what: Arc<What>,
    pub pinned_at: Option<SystemTime>,
    pub copied_at: Option<SystemTime>,
    pub program: Option<String>,
}

#[derive(Debug)]
pub enum Heard {
    Copied(Kept),
    NotToBeKept,
    Gone,
}

#[derive(Debug)]
pub struct Cleared {
    kept: Vec<Kept>,
    was_given: bool,
    copies_before: u64,
}

#[derive(Debug)]
pub struct Shelf {
    latest_first: VecDeque<Kept>,
    is_kept_as_it_is: bool,
    copies: u64,
    pinned: Pinned,
}

impl Default for Shelf {
    fn default() -> Self {
        Self::with(Pinned::default())
    }
}

impl Kept {
    pub fn of(copied: Arc<Copied>) -> Self {
        Self {
            what: Arc::new(What::of(&copied)),
            copied,
            pinned_at: None,
            copied_at: None,
            program: None,
        }
    }

    pub const fn is_pinned(&self) -> bool {
        self.pinned_at.is_some()
    }
}

impl Heard {
    pub fn of(news: News, made_in: Option<String>) -> Self {
        match news {
            News::Copied(copied) => Self::Copied(Kept {
                copied_at: Some(SystemTime::now()),
                program: made_in,
                ..Kept::of(copied)
            }),
            News::NotToBeKept => Self::NotToBeKept,
            News::Gone => Self::Gone,
        }
    }
}

impl Cleared {
    pub fn count(&self) -> usize {
        self.kept.len()
    }
}

impl Shelf {
    pub fn with(pinned: Pinned) -> Self {
        let latest_first = pinned
            .latest_first()
            .into_iter()
            .map(|(since, copied)| Kept {
                pinned_at: Some(since),
                ..Kept::of(copied)
            })
            .collect();

        Self {
            latest_first,
            is_kept_as_it_is: true,
            copies: 0,
            pinned,
        }
    }

    pub fn hears(&mut self, heard: Heard, most: usize) -> Option<Arc<Copied>> {
        match heard {
            Heard::NotToBeKept => {
                self.copies += 1;
                self.is_kept_as_it_is = true;
                None
            }

            Heard::Copied(kept) => {
                self.copies += 1;
                self.is_kept_as_it_is = false;
                self.put(kept);
                self.holds_at_most(most);
                None
            }

            Heard::Gone if self.is_kept_as_it_is => None,
            Heard::Gone => self.last(),
        }
    }

    pub fn last(&self) -> Option<Arc<Copied>> {
        self.latest_first
            .front()
            .filter(|_| !self.is_kept_as_it_is)
            .map(|kept| Arc::clone(&kept.copied))
    }

    fn put(&mut self, kept: Kept) {
        let known = self.taken_out(&kept.copied);
        let pinned_at = known.as_ref().and_then(|known| known.pinned_at);
        let what = known
            .filter(|known| kept.what.seen().is_none() && known.what.seen().is_some())
            .map_or(kept.what, |known| known.what);

        self.latest_first.push_front(Kept {
            pinned_at,
            what,
            ..kept
        });
    }

    fn taken_out(&mut self, copied: &Arc<Copied>) -> Option<Kept> {
        self.place_of(copied)
            .and_then(|at| self.latest_first.remove(at))
    }

    fn place_of(&self, copied: &Arc<Copied>) -> Option<usize> {
        self.latest_first
            .iter()
            .position(|kept| kept.copied == *copied)
    }

    pub fn holds(&self, copied: &Arc<Copied>) -> bool {
        self.place_of(copied).is_some()
    }

    pub fn shows(&mut self, copied: &Arc<Copied>, picture: Seen) -> bool {
        let Some(at) = self.place_of(copied) else {
            return false;
        };

        Arc::make_mut(&mut self.latest_first[at].what).shows(picture);
        true
    }

    pub fn holds_at_most(&mut self, count: usize) {
        const MOST_BYTES: usize = 128 << 20;

        let (mut others, mut bytes) = (0, 0);

        self.latest_first.retain(|kept| {
            let is_the_last = others == 0;

            if kept.is_pinned() {
                return true;
            }

            others += 1;
            bytes += kept.copied.size();
            is_the_last || others <= count && bytes <= MOST_BYTES
        });
    }

    pub fn takes_out(&mut self, copied: &Arc<Copied>) {
        self.is_kept_as_it_is = false;

        let kept = self
            .taken_out(copied)
            .unwrap_or_else(|| Kept::of(Arc::clone(copied)));

        self.latest_first.push_front(kept);
    }

    pub fn clear(&mut self) -> Cleared {
        let was_given = self.last().is_some();
        let (pinned, others): (VecDeque<Kept>, Vec<Kept>) = std::mem::take(&mut self.latest_first)
            .into_iter()
            .fold(Default::default(), |(mut pinned, mut others), kept| {
                if kept.is_pinned() {
                    pinned.push_back(kept);
                } else {
                    others.push(kept);
                }

                (pinned, others)
            });

        self.latest_first = pinned;
        self.is_kept_as_it_is = true;

        Cleared {
            kept: others,
            was_given,
            copies_before: self.copies,
        }
    }

    pub fn put_back(&mut self, cleared: Cleared, most: usize) -> Option<Arc<Copied>> {
        let has_newer = self.last().is_some() || self.copies != cleared.copies_before;

        for kept in cleared.kept {
            if self.place_of(&kept.copied).is_none() {
                self.latest_first.push_back(kept);
            }
        }

        self.holds_at_most(most);

        if has_newer || !cleared.was_given {
            return None;
        }

        let others_first = self.latest_first.iter().position(|kept| !kept.is_pinned());

        if let Some(kept) = others_first.and_then(|at| self.latest_first.remove(at)) {
            self.latest_first.push_front(kept);
        }

        self.is_kept_as_it_is = false;
        self.last()
    }

    pub fn turn_the_pin(&mut self, copied: &Arc<Copied>) -> io::Result<()> {
        let Some(kept) = self
            .latest_first
            .iter_mut()
            .find(|kept| kept.copied == *copied)
        else {
            return Ok(());
        };

        if kept.is_pinned() {
            self.pinned.forget(copied)?;
            kept.pinned_at = None;
        } else {
            let since = SystemTime::now();

            self.pinned.keep(copied, since)?;
            kept.pinned_at = Some(since);
        }

        Ok(())
    }

    pub fn takes_away(&mut self, copied: &Arc<Copied>) -> io::Result<bool> {
        let was_given = self.last().as_ref() == Some(copied);

        self.latest_first.retain(|kept| kept.copied != *copied);
        self.is_kept_as_it_is |= was_given;
        self.pinned.forget(copied)?;
        Ok(was_given)
    }

    pub fn changes(&mut self, copied: &Arc<Copied>, into: Arc<Copied>) -> io::Result<bool> {
        let was_given = self.last().as_ref() == Some(copied);

        let Some(at) = self.place_of(copied) else {
            return Ok(false);
        };
        let other = self.place_of(&into).filter(|other| *other != at);
        let known = &self.latest_first[at];

        let pinned_at = known
            .pinned_at
            .or_else(|| self.latest_first[other?].pinned_at);
        let changed = Kept {
            pinned_at,
            copied_at: known.copied_at,
            program: known.program.clone(),
            ..Kept::of(into)
        };

        if let Some(since) = changed.pinned_at {
            self.pinned.keep(&changed.copied, since)?;

            if changed.copied != *copied {
                self.pinned.forget(copied)?;
            }
        }

        self.latest_first[at] = changed;

        if let Some(other) = other {
            self.latest_first.remove(other);
        }

        Ok(was_given)
    }

    pub fn all(&self) -> Vec<Kept> {
        self.latest_first.iter().cloned().collect()
    }
}

#[cfg(test)]
pub mod tests {
    use std::sync::Arc;

    use vde_toolkit::wayland::{Copied, News};

    use super::{Heard, Pinned, Shelf};

    pub fn text(said: &str) -> Arc<Copied> {
        Arc::new(Copied {
            kinds: vec![("text/plain".to_owned(), said.as_bytes().to_vec())],
        })
    }

    pub fn heard(said: &str) -> Heard {
        Heard::of(News::Copied(text(said)), None)
    }

    fn said(shelf: &Shelf) -> Vec<String> {
        shelf
            .all()
            .iter()
            .map(|kept| String::from_utf8(kept.copied.kinds[0].1.clone()).unwrap())
            .collect()
    }

    fn holding(all: &[&str]) -> Shelf {
        let mut shelf = Shelf::with(Pinned::nowhere());

        for said in all {
            shelf.hears(heard(said), 25);
        }

        shelf
    }

    #[test]
    fn what_was_copied_last_is_given_again_once_its_program_is_gone() {
        let mut shelf = holding(&[]);

        assert!(shelf.hears(Heard::Gone, 5).is_none());

        for said in ["one", "two", "one"] {
            shelf.hears(heard(said), 5);
        }

        assert_eq!(shelf.hears(Heard::Gone, 5), Some(text("one")));
        assert_eq!(shelf.all().len(), 2);
    }

    #[test]
    fn what_is_not_to_be_kept_stays_away_once_it_is_gone() {
        let mut shelf = holding(&["one"]);

        shelf.hears(Heard::of(News::NotToBeKept, Some("vault".to_owned())), 5);

        assert!(shelf.hears(Heard::Gone, 5).is_none());
        assert!(shelf.last().is_none());
        assert_eq!(said(&shelf), ["one"]);

        shelf.takes_out(&text("one"));

        assert_eq!(shelf.last(), Some(text("one")));
    }

    #[test]
    fn the_oldest_goes_first_and_the_last_stays_even_when_none_are_to_be_kept() {
        let mut shelf = holding(&[]);

        for said in ["one", "two", "three"] {
            shelf.hears(heard(said), 2);
        }

        assert_eq!(said(&shelf), ["three", "two"]);

        shelf.hears(heard("four"), 0);

        assert_eq!(said(&shelf), ["four"]);
    }

    #[test]
    fn what_is_pinned_outlives_all_others_until_it_is_taken_away() {
        let mut shelf = holding(&["pinned"]);

        shelf.turn_the_pin(&text("pinned")).unwrap();

        for said in ["one", "two", "three"] {
            shelf.hears(heard(said), 2);
        }

        assert_eq!(said(&shelf), ["three", "two", "pinned"]);
        assert!(!shelf.takes_away(&text("two")).unwrap());
        assert!(shelf.takes_away(&text("three")).unwrap());
        assert_eq!(shelf.last(), None);

        shelf.hears(heard("four"), 2);
        shelf.clear();

        assert_eq!(said(&shelf), ["pinned"]);
        assert_eq!(shelf.last(), None);

        shelf.hears(heard("pinned"), 2);

        assert!(shelf.all()[0].is_pinned());
    }

    #[test]
    fn what_was_cleared_comes_back_with_what_was_in_the_clipboard() {
        let mut shelf = holding(&["pinned", "one", "two"]);

        shelf.turn_the_pin(&text("pinned")).unwrap();

        let cleared = shelf.clear();

        assert_eq!(cleared.count(), 2);
        assert_eq!(shelf.put_back(cleared, 25), Some(text("two")));
        assert_eq!(said(&shelf), ["two", "pinned", "one"]);
    }

    #[test]
    fn what_was_copied_after_clearing_stays_first_when_the_rest_comes_back() {
        let mut shelf = holding(&["one", "two"]);

        let cleared = shelf.clear();

        shelf.hears(heard("three"), 25);

        assert_eq!(shelf.put_back(cleared, 25), None);
        assert_eq!(said(&shelf), ["three", "two", "one"]);
    }

    #[test]
    fn what_was_cleared_comes_back_without_taking_the_place_of_a_secret_copied_since() {
        let mut shelf = holding(&["one", "two"]);

        let cleared = shelf.clear();

        shelf.hears(Heard::Gone, 25);
        shelf.hears(Heard::of(News::NotToBeKept, None), 25);

        assert_eq!(shelf.put_back(cleared, 25), None);
        assert_eq!(said(&shelf), ["two", "one"]);
        assert!(shelf.hears(Heard::Gone, 25).is_none());
    }

    #[test]
    fn what_is_changed_stays_in_its_place_and_pinned() {
        let mut shelf = holding(&["one", "two", "three"]);

        shelf.turn_the_pin(&text("two")).unwrap();

        assert!(!shelf.changes(&text("two"), text("changed")).unwrap());
        assert_eq!(said(&shelf), ["three", "changed", "one"]);
        assert!(shelf.all()[1].is_pinned());
        assert!(shelf.changes(&text("three"), text("one")).unwrap());
        assert_eq!(said(&shelf), ["one", "changed"]);
        assert!(shelf.changes(&text("one"), text("changed")).unwrap());
        assert_eq!(said(&shelf), ["changed"]);
        assert!(shelf.all()[0].is_pinned());
    }
}
