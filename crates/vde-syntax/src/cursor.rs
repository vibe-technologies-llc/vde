use crate::{
    code,
    scan::{Kind, Span},
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Carried {
    pub line: code::Line,
    pub is_in_a_value: bool,
    pub rest: Option<Kind>,
}

#[derive(Clone, Copy)]
pub(crate) struct Reach {
    pub from: usize,
    pub until: usize,
    pub is_cut: bool,
}

pub(crate) struct Cursor<'a> {
    pub line: &'a str,
    pub at: usize,
    pub carried: &'a mut Carried,
    spans: Option<&'a mut Vec<Span>>,
    reach: Reach,
}

impl Reach {
    pub const WHOLE: Self = Self {
        from: 0,
        until: usize::MAX,
        is_cut: false,
    };
}

impl<'a> Cursor<'a> {
    pub fn new(
        line: &'a str,
        reach: Reach,
        carried: &'a mut Carried,
        spans: Option<&'a mut Vec<Span>>,
    ) -> Self {
        Self {
            line,
            at: reach.from,
            carried,
            spans,
            reach,
        }
    }

    pub fn narrowed(&mut self, end: usize) -> Cursor<'_> {
        Cursor {
            line: &self.line[..end],
            at: self.at,
            carried: self.carried,
            spans: self.spans.as_deref_mut(),
            reach: Reach {
                is_cut: self.reach.is_cut && end == self.line.len(),
                ..self.reach
            },
        }
    }

    pub fn is_done(&self) -> bool {
        self.at >= self.line.len()
    }

    pub fn is_far_enough(&self) -> bool {
        self.is_done() || self.at >= self.reach.until
    }

    pub fn is_cut(&self) -> bool {
        self.reach.is_cut
    }

    pub fn is_at_the_end_of_the_line(&self) -> bool {
        self.is_done() && !self.is_cut()
    }

    pub fn is_resumed(&self) -> bool {
        self.reach.from > 0
    }

    pub fn is_coloured(&self) -> bool {
        self.spans.is_some()
    }

    pub fn rest(&self) -> &'a str {
        &self.line[self.at..]
    }

    pub fn byte(&self) -> Option<u8> {
        self.ahead(0)
    }

    pub fn ahead(&self, by: usize) -> Option<u8> {
        self.line.as_bytes().get(self.at + by).copied()
    }

    pub fn before(&self) -> Option<u8> {
        self.at
            .checked_sub(1)
            .and_then(|at| self.line.as_bytes().get(at))
            .copied()
    }

    pub fn starts_with(&self, what: &str) -> bool {
        self.rest().starts_with(what)
    }

    pub fn is_first_of_the_line(&self) -> bool {
        !self.is_resumed() && self.line[..self.at].trim_start().is_empty()
    }

    pub fn eats(&mut self, what: &str) -> bool {
        let is_there = self.starts_with(what);

        if is_there {
            self.at += what.len();
        }

        is_there
    }

    pub fn skip_letter(&mut self) {
        self.at += self.rest().chars().next().map_or(0, char::len_utf8);
    }

    pub fn skip_while(&mut self, holds: impl Fn(char) -> bool) -> &'a str {
        let rest = self.rest();
        let length = rest.find(|letter| !holds(letter)).unwrap_or(rest.len());

        self.at += length;
        &rest[..length]
    }

    pub fn skip_blanks(&mut self) -> bool {
        !self.skip_while(char::is_whitespace).is_empty()
    }

    pub fn next_shown(&self) -> Option<u8> {
        self.rest().trim_start().bytes().next()
    }

    pub fn paint(&mut self, from: usize, kind: Kind) {
        let to = self.at.min(self.line.len());
        let Some(spans) = self.spans.as_deref_mut() else {
            return;
        };

        if to <= from {
            return;
        }

        match spans.last_mut() {
            Some(last) if last.end == from && last.kind == kind => last.end = to,
            _ => spans.push(Span {
                start: from,
                end: to,
                kind,
            }),
        }
    }

    pub fn paint_next(&mut self, length: usize, kind: Kind) {
        let from = self.at;

        self.at = (self.at + length).min(self.line.len());
        self.paint(from, kind);
    }

    pub fn paint_rest(&mut self, kind: Kind) {
        if self.is_cut() && kind != Kind::String {
            self.carried.rest = Some(kind);
        }

        self.paint_onward(kind);
    }

    pub fn paint_onward(&mut self, kind: Kind) {
        self.paint_next(self.line.len() - self.at, kind);
    }

    pub fn repaint(&mut self, from: usize, kind: Kind) {
        if let Some(spans) = self.spans.as_deref_mut() {
            while spans.last().is_some_and(|span| span.start >= from) {
                spans.pop();
            }

            if let Some(last) = spans.last_mut() {
                last.end = last.end.min(from);
            }
        }

        self.paint(from, kind);
    }
}

pub(crate) fn is_of_a_word(letter: char) -> bool {
    letter.is_alphanumeric() || letter == '_'
}

pub(crate) fn begins_a_word(letter: char) -> bool {
    letter.is_alphabetic() || letter == '_'
}
