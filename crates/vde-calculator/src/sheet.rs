use std::fmt::Write as _;

use vde_sums::{Angles, Answer, Face, Precision, Trouble, Ways, Word, is_unfinished, reckoned};

use crate::programmer::{self, Base};

pub const MOST_KEPT: usize = 400;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Written {
    Plain(Angles),
    Word(Word),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sum {
    pub typed: String,
    pub at: u64,
    pub written: Written,
    pub answer: Option<Answer>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Reading {
    #[default]
    Nothing,
    Unfinished,
    Answer(Answer),
    Mistake(Trouble),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Book {
    pub sums: Vec<Sum>,
    pub cleared: usize,
    pub draft: String,
    pub editing: Option<(usize, String)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Earlier,
    Later,
}

impl Reading {
    pub fn of(typed: &str, ways: &Ways) -> Self {
        if typed.trim().is_empty() {
            return Self::Nothing;
        }

        match reckoned(typed, ways) {
            Ok(answer) => Self::Answer(answer),
            Err(trouble) if is_unfinished(typed, &trouble) => Self::Unfinished,
            Err(trouble) => Self::Mistake(trouble),
        }
    }

    pub const fn answer(&self) -> Option<&Answer> {
        match self {
            Self::Answer(answer) => Some(answer),
            _ => None,
        }
    }
}

impl Book {
    pub fn line(&self) -> &str {
        self.editing
            .as_ref()
            .map_or(&self.draft, |(_, typed)| typed)
    }

    pub const fn edited(&self) -> Option<usize> {
        match &self.editing {
            Some((place, _)) => Some(*place),
            None => None,
        }
    }

    pub fn write(&mut self, typed: String) {
        match &mut self.editing {
            Some((_, line)) => *line = typed,
            None => self.draft = typed,
        }
    }

    pub fn edit(&mut self, place: usize) {
        if let Some(sum) = self.sums.get(place) {
            self.editing = Some((place, sum.typed.clone()));
        }
    }

    pub fn leave(&mut self) {
        self.editing = None;
    }

    pub fn walk(&mut self, step: Step) {
        let shown = self.cleared..self.sums.len();

        let next = match (step, self.edited()) {
            (Step::Earlier, None) => shown.last(),
            (Step::Earlier, Some(place)) => Some(place.saturating_sub(1).max(shown.start)),
            (Step::Later, None) => None,
            (Step::Later, Some(place)) => Some(place + 1).filter(|place| *place < shown.end),
        };

        match next {
            Some(place) => self.edit(place),
            None => self.leave(),
        }
    }

    pub fn commit(&mut self, answer: Answer, at: u64, written: Written) {
        match self.editing.take() {
            Some((place, typed)) => {
                if let Some(sum) = self.sums.get_mut(place) {
                    sum.typed = typed;
                    sum.written = written;
                    sum.answer = Some(answer);
                }
            }

            None => {
                let typed = std::mem::take(&mut self.draft);

                self.sums.push(Sum {
                    typed,
                    at,
                    written,
                    answer: Some(answer),
                });
                self.keep_no_more_than_the_most();
            }
        }
    }

    pub fn remove_the_edited(&mut self) {
        let Some((place, _)) = self.editing.take() else {
            return;
        };

        if place < self.sums.len() {
            self.sums.remove(place);
        }

        if place < self.cleared {
            self.cleared -= 1;
        }
    }

    pub fn keep_no_more_than_the_most(&mut self) {
        let surplus = self.sums.len().saturating_sub(MOST_KEPT);

        self.sums.drain(..surplus);
        self.cleared = self.cleared.saturating_sub(surplus);

        if let Some((place, _)) = &mut self.editing {
            *place = place.saturating_sub(surplus);
        }
    }

    pub fn clear_the_sheet(&mut self) -> usize {
        let before = self.cleared;

        self.cleared = self.sums.len();
        self.editing = None;
        self.draft.clear();
        before
    }

    pub fn forget_all(&mut self) {
        self.sums.clear();
        self.cleared = 0;
        self.editing = None;
    }

    pub fn take_in_the_earlier(&mut self, earlier: Self) {
        let added = earlier.sums.len();
        let mine = std::mem::replace(&mut self.sums, earlier.sums);

        self.sums.extend(mine);

        self.cleared = if self.cleared > 0 {
            self.cleared + added
        } else {
            earlier.cleared
        };

        if let Some((place, _)) = &mut self.editing {
            *place += added;
        }

        self.keep_no_more_than_the_most();
    }
}

impl Sum {
    pub fn quoted(&self, base: Base) -> Option<String> {
        const LONGEST_QUOTED: usize = 60;

        let answer = self.answer.as_ref()?;

        if let Written::Word(word) = self.written {
            let pattern = answer.pattern?;

            return Some(bracketed_if_negative(programmer::literal(
                pattern, base, word,
            )));
        }

        if let Some(unit) = answer.unit {
            let unit: String = unit.split_whitespace().collect();

            return Some(format!("({} {unit})", answer.copied));
        }

        if answer.precision != Precision::Exact {
            let fraction = answer.faces.iter().find_map(|face| match face {
                Face::Fraction(fraction) => Some(fraction),
                _ => None,
            });

            if let Some(fraction) = fraction {
                return Some(format!("({fraction})"));
            }

            if self.typed.len() <= LONGEST_QUOTED {
                return Some(closed(&self.typed));
            }
        }

        Some(bracketed_if_negative(answer.copied.clone()))
    }
}

fn bracketed_if_negative(number: String) -> String {
    if number.starts_with('-') {
        format!("({number})")
    } else {
        number
    }
}

fn closed(typed: &str) -> String {
    let typed = typed.trim().trim_end_matches('=').trim_end();

    let open = typed.chars().fold(0_usize, |open, letter| match letter {
        '(' => open + 1,
        ')' => open.saturating_sub(1),
        _ => open,
    });
    let mut quoted = format!("({typed}");

    for _ in 0..=open {
        let _ = quoted.write_char(')');
    }

    quoted
}

#[cfg(test)]
mod tests {
    use vde_sums::{Angles, Ways, Word, reckoned};

    use super::{Book, MOST_KEPT, Reading, Step, Sum, Written};
    use crate::programmer::Base;

    const DEGREES: Written = Written::Plain(Angles::Degrees);

    fn sum(typed: &str) -> Sum {
        Sum {
            typed: typed.to_owned(),
            at: 0,
            written: DEGREES,
            answer: reckoned(typed, &Ways::USUAL).ok(),
        }
    }

    fn committed(book: &mut Book, typed: &str) {
        book.write(typed.to_owned());

        let answer = reckoned(typed, &Ways::USUAL).expect(typed);

        book.commit(answer, 0, DEGREES);
    }

    fn lines(book: &Book) -> Vec<&str> {
        book.sums.iter().map(|sum| sum.typed.as_str()).collect()
    }

    #[test]
    fn what_is_committed_becomes_a_line_and_the_next_one_is_empty() {
        let mut book = Book::default();

        committed(&mut book, "1 + 1");

        assert_eq!(lines(&book), ["1 + 1"]);
        assert_eq!(book.line(), "");
    }

    #[test]
    fn an_earlier_line_is_changed_where_it_stands_and_what_was_being_typed_waits() {
        let mut book = Book::default();

        committed(&mut book, "1 + 1");
        committed(&mut book, "2 + 2");
        book.write("3 +".to_owned());

        book.walk(Step::Earlier);
        book.walk(Step::Earlier);
        book.walk(Step::Earlier);

        assert_eq!(book.edited(), Some(0));
        assert_eq!(book.line(), "1 + 1");

        committed(&mut book, "10 + 1");

        assert_eq!(lines(&book), ["10 + 1", "2 + 2"]);
        assert_eq!(book.line(), "3 +");
    }

    #[test]
    fn walking_down_past_the_last_line_comes_back_to_the_new_one() {
        let mut book = Book::default();

        committed(&mut book, "1 + 1");
        book.walk(Step::Earlier);
        book.walk(Step::Later);

        assert_eq!(book.edited(), None);
    }

    #[test]
    fn a_line_that_was_emptied_is_taken_away() {
        let mut book = Book::default();

        committed(&mut book, "1 + 1");
        committed(&mut book, "2 + 2");
        book.edit(0);
        book.remove_the_edited();

        assert_eq!(lines(&book), ["2 + 2"]);
    }

    #[test]
    fn a_cleared_sheet_keeps_its_sums() {
        let mut book = Book::default();

        committed(&mut book, "1 + 1");

        let before = book.clear_the_sheet();

        assert_eq!((before, book.cleared, book.sums.len()), (0, 1, 1));

        book.walk(Step::Earlier);

        assert_eq!(book.edited(), None);
    }

    #[test]
    fn no_more_than_the_most_are_kept() {
        let mut book = Book {
            sums: vec![sum("1 + 1"); MOST_KEPT],
            cleared: 10,
            ..Book::default()
        };

        committed(&mut book, "2 + 2");

        assert_eq!((book.sums.len(), book.cleared), (MOST_KEPT, 9));
    }

    #[test]
    fn what_was_kept_comes_before_what_was_typed_while_it_was_read() {
        let mut book = Book::default();

        committed(&mut book, "3 + 3");

        let earlier = Book {
            sums: vec![sum("1 + 1"), sum("2 + 2")],
            cleared: 1,
            ..Book::default()
        };

        book.take_in_the_earlier(earlier);

        assert_eq!(lines(&book), ["1 + 1", "2 + 2", "3 + 3"]);
        assert_eq!(book.cleared, 1);
    }

    #[test]
    fn an_answer_is_quoted_without_losing_a_digit() {
        for (typed, quoted) in [
            ("2 + 2", "4"),
            ("2 - 7", "(-5)"),
            ("1/3", "(1/3)"),
            ("sqrt(2", "(sqrt(2))"),
            ("5 km in mi", "(3.10685596118667 mi)"),
            ("2 m * 3 m", "(6 m²)"),
        ] {
            let found = sum(typed).quoted(Base::Decimal);

            assert_eq!(found.as_deref(), Some(quoted), "{typed}");
            assert!(
                reckoned(&format!("1 * {quoted}"), &Ways::USUAL).is_ok(),
                "{quoted}"
            );
        }
    }

    #[test]
    fn a_programmers_answer_is_quoted_in_the_base_that_is_shown() {
        let word = Word {
            bits: 16,
            is_signed: false,
        };
        let ways = Ways {
            word: Some(word),
            ..Ways::USUAL
        };

        let sum = Sum {
            typed: "255".to_owned(),
            at: 0,
            written: Written::Word(word),
            answer: reckoned("255", &ways).ok(),
        };

        assert_eq!(sum.quoted(Base::Hexadecimal).as_deref(), Some("0xFF"));
        assert_eq!(sum.quoted(Base::Binary).as_deref(), Some("0b11111111"));
    }

    #[test]
    fn a_line_that_is_being_typed_is_neither_answered_nor_wrong() {
        let read = |typed| Reading::of(typed, &Ways::USUAL);

        assert_eq!(read(""), Reading::Nothing);
        assert_eq!(read("240 + 35 *"), Reading::Unfinished);
        assert!(matches!(read("42 / 0"), Reading::Mistake(_)));
        assert!(matches!(read("6 * 7"), Reading::Answer(_)));
    }
}
