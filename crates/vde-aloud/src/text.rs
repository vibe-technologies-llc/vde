use std::{fmt, ops::Range};

const MOST_AROUND: usize = 16 * 1024;

pub trait Pages: Send + Sync + fmt::Debug {
    fn len(&self) -> usize;
    fn chunk_at(&self, at: usize) -> (&str, usize);

    fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn identity(&self) -> Option<usize> {
        None
    }

    fn letters_before(&self, at: usize) -> usize {
        chunks_of(self, 0..at)
            .map(|chunk| chunk.chars().count())
            .sum()
    }

    fn byte_of_letter(&self, letter: usize) -> usize {
        let mut left = letter;
        let mut at = 0;

        for chunk in chunks_of(self, 0..self.len()) {
            let count = chunk.chars().count();

            if left < count {
                return at
                    + chunk
                        .char_indices()
                        .nth(left)
                        .map_or(chunk.len(), |(at, _)| at);
            }

            left -= count;
            at += chunk.len();
        }

        self.len()
    }

    fn row_around(&self, _at: usize) -> Option<Range<usize>> {
        None
    }

    fn first_line(&self) -> Option<u64> {
        None
    }

    fn start_of_line(&self, _line: u64) -> Option<usize> {
        None
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Letter,
    Word,
    Sentence,
    Line,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub at: usize,
    pub gone: Range<usize>,
    pub come: Range<usize>,
}

impl Pages for String {
    fn len(&self) -> usize {
        self.as_str().len()
    }

    fn chunk_at(&self, _at: usize) -> (&str, usize) {
        (self, 0)
    }
}

#[derive(Debug)]
struct After<'a> {
    pages: &'a dyn Pages,
    from: usize,
}

impl Pages for After<'_> {
    fn len(&self) -> usize {
        self.pages.len() - self.from
    }

    fn chunk_at(&self, at: usize) -> (&str, usize) {
        let (chunk, start) = self.pages.chunk_at(at + self.from);

        match self.from.checked_sub(start) {
            Some(before) => (chunk.get(before..).unwrap_or_default(), 0),
            None => (chunk, start - self.from),
        }
    }
}

pub fn changes(before: &dyn Pages, after: &dyn Pages) -> Vec<Change> {
    let (gone, come) = scrolled(before, after);

    let of_the_rest = change(
        &After {
            pages: before,
            from: gone,
        },
        &After {
            pages: after,
            from: come,
        },
    );
    let at_the_top = (gone + come > 0).then_some(Change {
        at: 0,
        gone: 0..gone,
        come: 0..come,
    });

    at_the_top
        .into_iter()
        .chain(of_the_rest.map(|change| Change {
            at: change.at + come,
            gone: change.gone.start + gone..change.gone.end + gone,
            come: change.come.start + come..change.come.end + come,
        }))
        .collect()
}

fn scrolled(before: &dyn Pages, after: &dyn Pages) -> (usize, usize) {
    let (Some(was), Some(is)) = (before.first_line(), after.first_line()) else {
        return (0, 0);
    };
    let up_to = |pages: &dyn Pages, line| pages.start_of_line(line).unwrap_or(pages.len());

    if is > was {
        (up_to(before, is), 0)
    } else {
        (0, up_to(after, was))
    }
}

pub fn chunks(pages: &dyn Pages, range: Range<usize>) -> impl Iterator<Item = &str> {
    chunks_of(pages, range)
}

fn chunks_of<P: Pages + ?Sized>(pages: &P, range: Range<usize>) -> impl Iterator<Item = &str> {
    let end = range.end.min(pages.len());
    let mut at = range.start.min(end);

    std::iter::from_fn(move || {
        if at >= end {
            return None;
        }

        let (chunk, start) = pages.chunk_at(at);

        let upto = chunk.floor_char_boundary((end - start).min(chunk.len()));
        let piece = chunk
            .get(at - start..upto)
            .filter(|piece| !piece.is_empty())?;

        at += piece.len();
        Some(piece)
    })
}

pub fn slice(pages: &dyn Pages, range: Range<usize>) -> String {
    chunks(pages, range).collect()
}

pub fn change(before: &dyn Pages, after: &dyn Pages) -> Option<Change> {
    if before.identity().is_some() && before.identity() == after.identity() {
        return None;
    }

    let start = alike_from_the_start(before, after);

    if start == before.len() && before.len() == after.len() {
        return None;
    }

    let most = before.len().min(after.len()) - start;
    let end = alike_from_the_end(before, after, most);

    Some(Change {
        at: start,
        gone: start..before.len() - end,
        come: start..after.len() - end,
    })
}

fn alike_from_the_start(one: &dyn Pages, two: &dyn Pages) -> usize {
    let most = one.len().min(two.len());
    let mut at = 0;

    while at < most {
        let (first, first_from) = one.chunk_at(at);
        let (second, second_from) = two.chunk_at(at);

        let first = &first.as_bytes()[at - first_from..];
        let second = &second.as_bytes()[at - second_from..];

        let length = first.len().min(second.len());

        if length == 0 {
            break;
        }

        if !std::ptr::eq(first.as_ptr(), second.as_ptr()) && first[..length] != second[..length] {
            at += first
                .iter()
                .zip(second)
                .take_while(|(one, two)| one == two)
                .count();
            break;
        }

        at += length;
    }

    floor_to_a_letter(one, at.min(most))
}

fn alike_from_the_end(one: &dyn Pages, two: &dyn Pages, most: usize) -> usize {
    let mut alike = 0;

    while alike < most {
        let (first, first_from) = one.chunk_at(one.len() - alike - 1);
        let (second, second_from) = two.chunk_at(two.len() - alike - 1);

        let first = &first.as_bytes()[..one.len() - alike - first_from];
        let second = &second.as_bytes()[..two.len() - alike - second_from];

        let length = first.len().min(second.len()).min(most - alike);
        let first = &first[first.len() - length..];
        let second = &second[second.len() - length..];

        if length == 0 {
            break;
        }

        if !std::ptr::eq(first.as_ptr(), second.as_ptr()) && first != second {
            alike += first
                .iter()
                .rev()
                .zip(second.iter().rev())
                .take_while(|(one, two)| one == two)
                .count();
            break;
        }

        alike += length;
    }

    let from = one.len() - alike;

    one.len() - ceil_to_a_letter(one, from)
}

fn byte_at(pages: &dyn Pages, at: usize) -> Option<u8> {
    if at >= pages.len() {
        return None;
    }

    let (chunk, start) = pages.chunk_at(at);

    chunk.as_bytes().get(at - start).copied()
}

fn is_inside_a_letter(pages: &dyn Pages, at: usize) -> bool {
    byte_at(pages, at).is_some_and(|byte| byte & 0xC0 == 0x80)
}

pub fn floor_to_a_letter(pages: &dyn Pages, mut at: usize) -> usize {
    at = at.min(pages.len());

    while at > 0 && is_inside_a_letter(pages, at) {
        at -= 1;
    }

    at
}

fn ceil_to_a_letter(pages: &dyn Pages, mut at: usize) -> usize {
    while at < pages.len() && is_inside_a_letter(pages, at) {
        at += 1;
    }

    at
}

fn line_around(pages: &dyn Pages, at: usize) -> Range<usize> {
    let at = at.min(pages.len());
    let mut start = at;

    while start > 0 && at - start < MOST_AROUND && byte_at(pages, start - 1) != Some(b'\n') {
        start -= 1;
    }

    let mut end = at;

    while end < pages.len() && end - at < MOST_AROUND {
        end += 1;

        if byte_at(pages, end - 1) == Some(b'\n') {
            break;
        }
    }

    floor_to_a_letter(pages, start)..ceil_to_a_letter(pages, end)
}

fn starts_of(line: &str, unit: Unit) -> Vec<usize> {
    let mut starts = vec![0];
    let mut before: Option<char> = None;
    let mut has_ended = false;

    for (at, letter) in line.char_indices() {
        let begins = match unit {
            Unit::Word => {
                letter.is_alphanumeric()
                    && before.is_some_and(|before| !before.is_alphanumeric() && before != '\'')
            }

            Unit::Sentence => has_ended && !letter.is_whitespace(),
            Unit::Letter | Unit::Line => false,
        };

        if begins {
            starts.push(at);
            has_ended = false;
        }

        if matches!(letter, '.' | '!' | '?') {
            has_ended = true;
        }

        before = Some(letter);
    }

    starts.dedup();
    starts
}

pub fn unit_around(pages: &dyn Pages, at: usize, unit: Unit) -> Range<usize> {
    let at = floor_to_a_letter(pages, at);

    if unit == Unit::Letter {
        return at..ceil_to_a_letter(pages, (at + 1).min(pages.len()));
    }

    let line = line_around(pages, at);

    if unit == Unit::Line {
        return line;
    }

    let written = slice(pages, line.clone());
    let starts = starts_of(&written, unit);
    let inside = at - line.start;

    let next = starts.iter().position(|start| *start > inside);

    let start = next.map_or_else(
        || starts.last().copied().unwrap_or_default(),
        |next| starts[next - 1],
    );
    let end = next.map_or(written.len(), |next| starts[next]);

    line.start + start..line.start + end
}

#[cfg(test)]
mod tests {
    use super::{Change, Pages, Unit, change, changes, slice, unit_around};

    #[derive(Debug)]
    struct InPieces(Vec<&'static str>);

    impl Pages for InPieces {
        fn len(&self) -> usize {
            self.0.iter().map(|piece| piece.len()).sum()
        }

        fn chunk_at(&self, at: usize) -> (&str, usize) {
            let mut start = 0;

            for piece in &self.0 {
                if at < start + piece.len() {
                    return (piece, start);
                }

                start += piece.len();
            }

            ("", start)
        }
    }

    #[test]
    fn letters_are_counted_as_the_reader_counts_them_and_not_as_bytes() {
        let text = InPieces(vec!["zaż", "ółć ", "ok"]);

        assert_eq!(text.letters_before(text.0[0].len()), 3);
        assert_eq!(text.byte_of_letter(3), "zaż".len());
        assert_eq!(text.byte_of_letter(99), "zażółć ok".len());
        assert_eq!(
            slice(&text, text.byte_of_letter(2)..text.byte_of_letter(5)),
            "żół"
        );
    }

    #[test]
    fn what_changed_is_found_between_what_stayed_at_both_ends() {
        let before = InPieces(vec!["one tw", "o three"]);
        let after = InPieces(vec!["one tXYo th", "ree"]);

        assert_eq!(
            change(&before, &after),
            Some(Change {
                at: 5,
                gone: 5..6,
                come: 5..7,
            })
        );
        assert_eq!(change(&before, &before), None);
        assert_eq!(
            change(&"aa".to_owned(), &"aaa".to_owned()),
            Some(Change {
                at: 2,
                gone: 2..2,
                come: 2..3,
            })
        );
        assert_eq!(
            change(&"é".to_owned(), &"è".to_owned()),
            Some(Change {
                at: 0,
                gone: 0..2,
                come: 0..2,
            })
        );
    }

    #[derive(Debug)]
    struct Screen(u64, &'static str);

    impl Pages for Screen {
        fn len(&self) -> usize {
            self.1.len()
        }

        fn chunk_at(&self, _at: usize) -> (&str, usize) {
            (self.1, 0)
        }

        fn first_line(&self) -> Option<u64> {
            Some(self.0)
        }

        fn start_of_line(&self, line: u64) -> Option<usize> {
            let before = usize::try_from(line.checked_sub(self.0)?).ok()?;

            std::iter::once(0)
                .chain(self.1.match_indices('\n').map(|(at, _)| at + 1))
                .nth(before)
        }
    }

    #[test]
    fn a_screen_that_scrolls_loses_its_first_lines_and_gains_its_last_ones_alone() {
        let told = |before: &Screen, after: &Screen| -> Vec<(usize, String, String)> {
            changes(before, after)
                .into_iter()
                .map(|change| {
                    (
                        change.at,
                        slice(before, change.gone),
                        slice(after, change.come),
                    )
                })
                .collect()
        };
        let text = |text: &str| text.to_owned();
        let early = Screen(4, "one\ntwo\nthree");
        let late = Screen(5, "two\nthree\nfour");

        assert_eq!(
            told(&early, &late),
            [(0, text("one\n"), text("")), (9, text(""), text("\nfour"))]
        );
        assert_eq!(
            told(&late, &early),
            [(0, text(""), text("one\n")), (13, text("\nfour"), text(""))]
        );
        assert_eq!(
            told(&early, &Screen(90, "far\non")),
            [
                (0, text("one\ntwo\nthree"), text("")),
                (0, text(""), text("far\non"))
            ]
        );
        assert_eq!(told(&early, &Screen(4, "one\ntwo\nthree")), []);
    }

    #[test]
    fn a_word_a_sentence_and_a_line_are_found_around_a_place() {
        let text = InPieces(vec!["It is here. Go", " on\nnext line"]);
        let around = |at, unit| slice(&text, unit_around(&text, at, unit));

        assert_eq!(around(0, Unit::Letter), "I");
        assert_eq!(around(7, Unit::Word), "here. ");
        assert_eq!(around(12, Unit::Sentence), "Go on\n");
        assert_eq!(around(13, Unit::Line), "It is here. Go on\n");
        assert_eq!(around(20, Unit::Line), "next line");
        assert_eq!(around(text.0.concat().len(), Unit::Line), "next line");
    }
}
