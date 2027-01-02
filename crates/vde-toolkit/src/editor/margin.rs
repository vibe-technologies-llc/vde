use std::{fmt, ops::Range, sync::Arc};

use vde_document::{Needle, Rope, Row, Rows, Snapshot, TabStop, advanced};
use vde_syntax::Colouring;

use crate::element::{Element, Turned};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Noting {
    Changed,
    New,
    Gone,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Noted {
    pub lines: Range<usize>,
    pub noting: Noting,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Moved {
    pub from: usize,
    pub was_to: usize,
    pub to: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Notes {
    pub all: Arc<[Noted]>,
    pub moved: Option<Moved>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EdgeMark {
    pub by_bytes: f32,
    pub by_lines: f32,
    pub noting: Option<Noting>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tint {
    Removed,
    Added,
    Wrong,
}

#[derive(Clone, Debug)]
pub struct Between {
    pub after: Vec<(usize, Range<usize>)>,
    pub shown: Snapshot,
    pub colouring: Option<Colouring>,
    pub named: String,
}

#[derive(Clone)]
pub struct Hung<M> {
    pub line: usize,
    pub wide: f32,
    pub head: Box<Element<M>>,
    pub body: Box<Element<M>>,
}

#[derive(Clone)]
pub struct Margin<M> {
    pub has_room_for_notes: bool,
    pub notes: Notes,
    pub noted: Option<Turned<M, usize>>,
    pub edges: Vec<Arc<[EdgeMark]>>,
    pub tints: Arc<[(Range<usize>, Tint)]>,
    pub tints_named: String,
    pub between: Option<Arc<Between>>,
    pub becomes: Option<String>,
    pub hung: Option<Hung<M>>,
    pub shows_at_most: Option<usize>,
}

#[derive(Clone, Debug)]
pub struct Becoming {
    pub needle: Needle,
    pub with: String,
    pub wide: usize,
}

impl Moved {
    pub fn between(was: &Rope, now: &Rope) -> Option<Self> {
        if was.is_the_same_as(now) {
            return None;
        }

        let change = was.change_into(now);

        Some(Self {
            from: was.line_of(change.begins),
            was_to: was.line_of(change.ended),
            to: now.line_of(change.ends),
        })
    }

    const fn is_about(&self, line: usize) -> bool {
        line >= self.from && line <= self.to
    }

    const fn back(&self, line: usize) -> usize {
        if line > self.to {
            line - self.to + self.was_to
        } else {
            line
        }
    }
}

impl Notes {
    pub fn is_empty(&self) -> bool {
        self.all.is_empty() && self.moved.is_none()
    }

    pub fn at(&self, line: usize) -> Option<Noting> {
        match &self.moved {
            Some(moved) if moved.is_about(line) => {
                let known = [moved.from, moved.was_to]
                    .into_iter()
                    .find_map(|line| self.known(line));

                Some(known.unwrap_or(Noting::Changed))
            }

            Some(moved) => self.known(moved.back(line)),
            None => self.known(line),
        }
    }

    fn known(&self, line: usize) -> Option<Noting> {
        let place = self.all.partition_point(|noted| noted.lines.end <= line);

        self.all
            .get(place)
            .filter(|noted| noted.lines.contains(&line))
            .map(|noted| noted.noting)
    }

    pub fn is_gone_before(&self, line: usize) -> bool {
        let line = match &self.moved {
            Some(moved) if moved.is_about(line) => return false,
            Some(moved) => moved.back(line),
            None => line,
        };
        let place = self.all.partition_point(|noted| noted.lines.start < line);

        self.all
            .get(place)
            .is_some_and(|noted| noted.lines == (line..line))
    }

    pub fn as_they_lie_now(&self) -> Vec<Noted> {
        let Some(moved) = self.moved else {
            return self.all.to_vec();
        };
        let about = Noted {
            lines: moved.from..moved.to + 1,
            noting: self.at(moved.from).unwrap_or(Noting::Changed),
        };
        let forth = |line: usize| line - moved.was_to + moved.to;
        let mut lie: Vec<Noted> = Vec::with_capacity(self.all.len() + 1);

        let mut add = |noted: Noted| match lie.last_mut() {
            Some(last)
                if last.noting == noted.noting
                    && !noted.lines.is_empty()
                    && last.lines.end == noted.lines.start =>
            {
                last.lines.end = noted.lines.end;
            }

            _ => lie.push(noted),
        };

        for noted in self.all.iter() {
            let end = noted.lines.end.min(moved.from);

            if noted.lines.start < end || noted.lines.is_empty() && end < moved.from {
                add(Noted {
                    lines: noted.lines.start..end,
                    noting: noted.noting,
                });
            }
        }

        add(about);

        for noted in self.all.iter() {
            let start = noted.lines.start.max(moved.was_to + 1);

            if start < noted.lines.end || noted.lines.is_empty() && start == noted.lines.start {
                add(Noted {
                    lines: forth(start)..forth(noted.lines.end),
                    noting: noted.noting,
                });
            }
        }

        lie
    }
}

impl<M> Margin<M> {
    pub fn tint_of(&self, line: usize) -> Option<(Tint, bool)> {
        let place = self.tints.partition_point(|(lines, _)| lines.end <= line);

        self.tints
            .get(place)
            .filter(|(lines, _)| lines.contains(&line))
            .map(|(lines, tint)| (*tint, lines.start == line))
    }
}

impl Between {
    pub fn lines_after(&self, line: usize) -> Range<usize> {
        self.after
            .binary_search_by_key(&line, |(after, _)| *after)
            .map_or(0..0, |place| self.after[place].1.clone())
    }

    pub fn rows_after(&self, rows: &Rows<'_>, row: Row) -> usize {
        let lines = self.lines_after(row.line);
        let goes_on = || rows.after(row).is_some_and(|after| after.line == row.line);

        if lines.is_empty() || goes_on() {
            0
        } else {
            lines.len()
        }
    }

    pub fn whole(&self) -> usize {
        self.after.iter().map(|(_, lines)| lines.len()).sum()
    }
}

impl Becoming {
    pub fn of(needle: Needle, with: String, stop: TabStop) -> Self {
        let wide = with
            .chars()
            .fold(0, |column, letter| advanced(column, letter, stop));

        Self { needle, with, wide }
    }

    pub fn inserted_before(&self, found: &[Range<usize>], at: usize) -> usize {
        found.partition_point(|found| found.end <= at) * self.wide
    }

    pub fn without_what_is_inserted(
        &self,
        found: &[Range<usize>],
        column: usize,
        column_of: impl Fn(usize) -> usize,
    ) -> usize {
        let mut inserted = 0;

        for found in found {
            let end = column_of(found.end) + inserted;

            if column <= end {
                break;
            }

            if column < end + self.wide {
                return end - inserted;
            }

            inserted += self.wide;
        }

        column - inserted
    }

    pub fn in_the_row(&self, text: &Rope, row: Row) -> Vec<Range<usize>> {
        const LONGEST_LOOKED_THROUGH: usize = 16 * 1024;

        if row.end - row.start > LONGEST_LOOKED_THROUGH {
            return Vec::new();
        }

        self.needle
            .matches_in(&text.slice(row.start..row.end))
            .map(|found| row.start + found.start..row.start + found.end)
            .collect()
    }
}

impl<M> Default for Margin<M> {
    fn default() -> Self {
        Self {
            has_room_for_notes: false,
            notes: Notes::default(),
            noted: None,
            edges: Vec::new(),
            tints: Arc::default(),
            tints_named: String::new(),
            between: None,
            becomes: None,
            hung: None,
            shows_at_most: None,
        }
    }
}

impl<M> fmt::Debug for Margin<M> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Margin")
            .field("notes", &self.notes)
            .field("edges", &self.edges.len())
            .field("between", &self.between.is_some())
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use std::ops::Range;

    use vde_document::Rope;

    use super::{Moved, Noted, Notes, Noting};

    fn noted(lines: Range<usize>, noting: Noting) -> Noted {
        Noted { lines, noting }
    }

    fn notes(was: &str, now: &str, all: &[Noted]) -> Notes {
        Notes {
            all: all.into(),
            moved: Moved::between(&Rope::from(was), &Rope::from(now)),
        }
    }

    #[test]
    fn what_was_noted_goes_along_with_the_lines_until_it_is_looked_at_again() {
        let all = [
            noted(0..1, Noting::New),
            noted(3..3, Noting::Gone),
            noted(5..6, Noting::Changed),
        ];
        let notes = notes("a\nb\nc\nd\ne\nf\n", "a\nb\nb2\nc\nd\ne\nf\n", &all);

        assert_eq!(notes.at(0), Some(Noting::New));
        assert_eq!(notes.at(6), Some(Noting::Changed));
        assert_eq!(notes.at(5), None);
        assert!(notes.is_gone_before(4));
    }

    #[test]
    fn a_line_that_is_typed_into_keeps_what_was_noted_or_counts_as_changed() {
        let all = [noted(1..2, Noting::New)];

        assert_eq!(
            notes("a\nb\nc\n", "a\nbx\nc\n", &all).at(1),
            Some(Noting::New)
        );
        assert_eq!(
            notes("a\nb\nc\n", "a\nb\ncx\n", &all).at(2),
            Some(Noting::Changed)
        );
    }

    #[test]
    fn what_is_told_of_every_line_is_told_of_all_of_them_together() {
        let all = [
            noted(0..1, Noting::New),
            noted(2..2, Noting::Gone),
            noted(4..6, Noting::Changed),
        ];
        let notes = notes("a\nb\nc\nd\ne\nf\ng\n", "a\nb\nc\nd1\nd2\ne\nf\ng\n", &all);
        let lie = notes.as_they_lie_now();

        for line in 0..8 {
            let told = lie
                .iter()
                .find(|noted| noted.lines.contains(&line))
                .map(|noted| noted.noting);

            assert_eq!(told, notes.at(line), "{line}: {lie:?}");
        }

        assert!(lie.contains(&noted(2..2, Noting::Gone)));
    }
}
