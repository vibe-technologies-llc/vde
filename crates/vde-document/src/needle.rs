use std::ops::{ControlFlow, Range};

use crate::rope::Rope;

const BLOCK: usize = 64 * 1024;
const ONE_BY_ONE: usize = 1000;
const BYTES_OF_A_LETTER: usize = 4;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    pub count: usize,
    pub place: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Needle {
    sought: String,
    folded: Vec<char>,
    matches_case: bool,
    is_of_whole_words: bool,
}

impl Needle {
    pub fn of(sought: &str, matches_case: bool) -> Option<Self> {
        let folded = if matches_case {
            sought.chars().collect()
        } else {
            sought.chars().flat_map(char::to_lowercase).collect()
        };

        (!sought.is_empty()).then(|| Self {
            sought: sought.to_owned(),
            folded,
            matches_case,
            is_of_whole_words: false,
        })
    }

    #[must_use]
    pub fn of_whole_words(self, is_of_whole_words: bool) -> Self {
        Self {
            is_of_whole_words,
            ..self
        }
    }

    pub fn sought(&self) -> &str {
        &self.sought
    }

    pub const fn matches_case(&self) -> bool {
        self.matches_case
    }

    fn reach(&self) -> usize {
        self.sought.len().max(self.folded.len() * BYTES_OF_A_LETTER)
    }

    fn length_at(&self, text: &str) -> Option<usize> {
        let mut wanted = self.folded.iter();
        let mut length = 0;

        for letter in text.chars() {
            if wanted.len() == 0 {
                break;
            }

            let is_it = if self.matches_case {
                wanted.next() == Some(&letter)
            } else {
                letter
                    .to_lowercase()
                    .all(|folded| wanted.next() == Some(&folded))
            };

            if !is_it {
                return None;
            }

            length += letter.len_utf8();
        }

        (wanted.len() == 0).then_some(length)
    }

    fn next_in(&self, text: &str, from: usize) -> Option<Range<usize>> {
        let first = self.folded[0];
        let rest = &text[from..];

        if self.matches_case {
            return rest
                .match_indices(&*self.sought)
                .next()
                .map(|(at, found)| from + at..from + at + found.len());
        }

        let begins = |at: usize| self.length_at(&text[at..]).map(|length| at..at + length);

        if first.is_ascii() && rest.is_ascii() {
            let (low, high) = (first as u8, first.to_ascii_uppercase() as u8);

            return rest
                .bytes()
                .enumerate()
                .filter(|(_, byte)| *byte == low || *byte == high)
                .find_map(|(at, _)| begins(from + at));
        }

        rest.char_indices().find_map(|(at, _)| begins(from + at))
    }

    fn stands_alone(&self, before: Option<char>, found: &str, after: Option<char>) -> bool {
        let is_of_a_word = |letter: char| letter.is_alphanumeric() || letter == '_';
        let runs_on = |beside: Option<char>, end: Option<char>| {
            beside.is_some_and(is_of_a_word) && end.is_some_and(is_of_a_word)
        };

        !self.is_of_whole_words
            || !runs_on(before, found.chars().next()) && !runs_on(after, found.chars().next_back())
    }

    fn stands_alone_in_the_rope(&self, text: &Rope, range: Range<usize>) -> bool {
        !self.is_of_whole_words
            || self.stands_alone(
                text.letters_before(range.start).next(),
                &text.slice(range.clone()),
                text.letters_from(range.end).next(),
            )
    }

    fn accepted_in<'a>(
        &'a self,
        text: &'a str,
        accepts: impl Fn(&Range<usize>) -> bool + 'a,
    ) -> impl Iterator<Item = Range<usize>> {
        let mut from = 0;

        std::iter::from_fn(move || {
            loop {
                let found = self.next_in(text, from)?;

                if accepts(&found) {
                    from = found.end;
                    return Some(found);
                }

                from = found.start + text[found.start..].chars().next()?.len_utf8();
            }
        })
    }

    pub fn matches_in<'a>(&'a self, text: &'a str) -> impl Iterator<Item = Range<usize>> {
        self.accepted_in(text, |found| {
            self.stands_alone(
                text[..found.start].chars().next_back(),
                &text[found.clone()],
                text[found.end..].chars().next(),
            )
        })
    }

    pub fn is_at(&self, text: &Rope, range: Range<usize>) -> bool {
        range.len() <= self.reach()
            && self.length_at(&text.slice(range.clone())) == Some(range.len())
            && self.stands_alone_in_the_rope(text, range)
    }

    fn scan(
        &self,
        text: &Rope,
        within: Range<usize>,
        stops: &dyn Fn() -> bool,
        mut found: impl FnMut(Range<usize>) -> ControlFlow<()>,
    ) -> Option<()> {
        let mut window = String::new();
        let mut start = within.start;
        let mut free = within.start;
        let mut chunks = text.chunks(within.clone()).peekable();

        while let Some(chunk) = chunks.next() {
            window.push_str(chunk);

            let is_last = chunks.peek().is_none();

            if !is_last && window.len() < BLOCK {
                continue;
            }

            if stops() {
                return None;
            }

            let kept = if is_last {
                window.len()
            } else {
                window.floor_char_boundary(window.len() - self.reach().min(window.len()))
            };

            let accepts = |here: &Range<usize>| {
                self.stands_alone_in_the_rope(text, start + here.start..start + here.end)
            };

            for here in self.accepted_in(&window, accepts) {
                if here.start >= kept {
                    break;
                }

                let here = start + here.start..start + here.end;

                if here.start < free {
                    continue;
                }

                free = here.end;

                if found(here).is_break() {
                    return Some(());
                }
            }

            window.drain(..kept);
            start += kept;
        }

        Some(())
    }

    fn first_within(
        &self,
        text: &Rope,
        within: Range<usize>,
        stops: &dyn Fn() -> bool,
    ) -> Option<Range<usize>> {
        let mut first = None;

        self.scan(text, within, stops, |found| {
            first = Some(found);
            ControlFlow::Break(())
        })?;
        first
    }

    fn last_before(
        &self,
        text: &Rope,
        before: usize,
        stops: &dyn Fn() -> bool,
    ) -> Option<Range<usize>> {
        let mut end = before;

        loop {
            let start = text.floor_to_a_letter(end.saturating_sub(BLOCK));
            let reached = text.floor_to_a_letter((end + self.reach()).min(before));
            let mut last = None;

            self.scan(text, start..reached, stops, |found| {
                if found.start < end {
                    last = Some(found);
                    ControlFlow::Continue(())
                } else {
                    ControlFlow::Break(())
                }
            })?;

            if last.is_some() || start == 0 {
                return last;
            }

            end = start;
        }
    }

    pub fn after(
        &self,
        text: &Rope,
        from: usize,
        stops: &dyn Fn() -> bool,
    ) -> Option<Range<usize>> {
        let from = text.floor_to_a_letter(from);

        self.first_within(text, from..text.len(), stops)
            .or_else(|| self.first_within(text, 0..text.len(), stops))
    }

    pub fn before(
        &self,
        text: &Rope,
        before: usize,
        stops: &dyn Fn() -> bool,
    ) -> Option<Range<usize>> {
        let before = text.floor_to_a_letter(before);

        self.last_before(text, before, stops)
            .or_else(|| self.last_before(text, text.len(), stops))
    }

    pub fn tally(&self, text: &Rope, at: usize, stops: &dyn Fn() -> bool) -> Option<Tally> {
        self.tally_of_each(text, at, stops, |_| {})
    }

    pub fn tally_of_each(
        &self,
        text: &Rope,
        at: usize,
        stops: &dyn Fn() -> bool,
        mut each: impl FnMut(usize),
    ) -> Option<Tally> {
        let mut tally = Tally::default();

        self.scan(text, 0..text.len(), stops, |found| {
            tally.count += 1;
            each(found.start);

            if found.start == at {
                tally.place = Some(tally.count);
            }

            ControlFlow::Continue(())
        })?;
        Some(tally)
    }

    pub fn replaced_everywhere(
        &self,
        text: &Rope,
        with: &str,
        stops: &dyn Fn() -> bool,
    ) -> Option<(Rope, usize)> {
        let mut found = Vec::new();

        self.scan(text, 0..text.len(), stops, |here| {
            found.push(here);
            ControlFlow::Continue(())
        })?;

        let count = found.len();

        if count <= ONE_BY_ONE {
            let changed = found
                .into_iter()
                .rev()
                .fold(text.clone(), |changed, here| changed.replaced(here, with));

            return Some((changed, count));
        }

        let mut built = String::new();
        let mut after = 0;

        for here in found {
            built.extend(text.chunks(after..here.start));
            built.push_str(with);
            after = here.end;
        }

        built.extend(text.chunks(after..text.len()));
        Some((Rope::from(&*built), count))
    }
}

#[cfg(test)]
mod tests {
    use std::ops::Range;

    use super::{BLOCK, Needle, Tally};
    use crate::rope::Rope;

    fn never() -> bool {
        false
    }

    fn needle(sought: &str, matches_case: bool) -> Needle {
        Needle::of(sought, matches_case).unwrap()
    }

    #[test]
    fn what_is_sought_is_found_whatever_its_case_unless_that_matters() {
        let found = |needle: &Needle, text: &str| -> Vec<Range<usize>> {
            needle.matches_in(text).collect()
        };

        assert_eq!(found(&needle("ab", false), "Ab aB ab"), [0..2, 3..5, 6..8]);
        assert_eq!(
            found(&needle("ab", true), "Ab aB ab"),
            std::iter::once(6..8).collect::<Vec<_>>()
        );
        assert_eq!(
            found(&needle("ÄPFEL", false), "die äpfel, Äpfel"),
            [4..10, 12..18]
        );
        assert_eq!(found(&needle("aa", false), "aaaa a"), [0..2, 2..4]);

        let text = Rope::from("vdE ");

        assert!(needle("Vde", false).is_at(&text, 0..3));
        assert!(!needle("Vde", false).is_at(&text, 0..4));
        assert_eq!(Needle::of("", false), None);
    }

    #[test]
    fn what_is_sought_is_found_across_the_pieces_of_a_long_text_and_counted_once() {
        let text = Rope::from(&*"xneedle".repeat(3 * BLOCK / 7 + 100));
        let needle = needle("Needle", false);

        let Tally { count, place } = needle.tally(&text, 8, &never).unwrap();

        assert_eq!(count, 3 * BLOCK / 7 + 100);
        assert_eq!(place, Some(2));
        assert_eq!(needle.after(&text, 2, &never), Some(8..14));
        assert_eq!(needle.after(&text, text.len() - 2, &never), Some(1..7));
        assert_eq!(needle.before(&text, 8, &never), Some(1..7));
        assert_eq!(
            needle.before(&text, 1, &never),
            Some(text.len() - 6..text.len())
        );
        assert_eq!(
            needle.before(&text, 2 * BLOCK + 3, &never).unwrap().end,
            (2 * BLOCK + 3) / 7 * 7
        );
    }

    #[test]
    fn everything_sought_is_replaced_few_or_many() {
        for count in [3, 4000] {
            let text = Rope::from(&*"a-b\n".repeat(count));
            let (changed, replaced) = needle("-", true)
                .replaced_everywhere(&text, "+=", &never)
                .unwrap();

            assert_eq!(replaced, count);
            assert_eq!(changed.slice(0..changed.len()), "a+=b\n".repeat(count));
        }
    }

    #[test]
    fn whole_words_are_found_only_where_no_letter_runs_on_from_them() {
        let whole = |sought| needle(sought, false).of_whole_words(true);
        let found = |needle: &Needle, text: &str| -> Vec<Range<usize>> {
            needle.matches_in(text).collect()
        };
        let text = "path paths the_path path.rs PATH";

        assert_eq!(found(&whole("path"), text), [0..4, 20..24, 28..32]);
        assert_eq!(found(&whole("(a"), "f(a ab(a b(ab"), [1..3, 6..8]);
        assert_eq!(
            found(&whole("a a"), "xa a a"),
            std::iter::once(3..6).collect::<Vec<_>>()
        );

        let rope = Rope::from(&*format!(
            "{} path paths {}path",
            "x".repeat(BLOCK),
            "y".repeat(BLOCK)
        ));
        let needle = whole("path");

        assert_eq!(needle.tally(&rope, 0, &never).unwrap().count, 1);
        assert_eq!(needle.after(&rope, 0, &never), Some(BLOCK + 1..BLOCK + 5));
        assert!(needle.is_at(&rope, BLOCK + 1..BLOCK + 5));
        assert!(!needle.is_at(&rope, BLOCK + 6..BLOCK + 10));
    }

    #[test]
    fn a_search_that_is_no_longer_wanted_stops() {
        let text = Rope::from("abc");

        assert_eq!(needle("a", true).tally(&text, 0, &|| true), None);
        assert_eq!(needle("a", true).after(&text, 0, &|| true), None);
    }
}
