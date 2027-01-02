use crate::{
    code,
    scan::{Kind, Span},
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Carried {
    pub line: code::Line,
    pub is_in_a_value: bool,
    pub is_at_a_command: bool,
    pub is_a_comment_line: bool,
    pub column: Option<usize>,
    pub run: Option<Run>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Run {
    Rest(Option<Kind>),
    ClosedBy { mark: u8, kind: Kind },
    Quoted { quote: u8 },
    Expansion { opener: u8, closer: u8, depth: u32 },
    Word { of: Word, kind: Option<Kind> },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Word {
    Name,
    Heading,
    Anchor,
    Scalar { is_in_a_flow: bool },
    Bare,
    Value,
    Argument,
}

impl Word {
    fn is_over_before(self, rest: &str) -> bool {
        let Some(letter) = rest.chars().next() else {
            return true;
        };

        match self {
            Self::Name => !is_of_a_word(letter),

            Self::Heading => {
                const BLANKS_BEFORE_A_COMMENT: usize = 64;

                let after_the_blanks = rest
                    .bytes()
                    .take(BLANKS_BEFORE_A_COMMENT)
                    .find(|byte| !byte.is_ascii_whitespace());

                after_the_blanks == Some(b'#')
            }

            Self::Anchor => letter.is_whitespace() || ",[]{}".contains(letter),

            Self::Scalar { is_in_a_flow } => {
                rest.starts_with(" #")
                    || is_in_a_flow && (",[]{}".contains(letter) || rest.starts_with(": "))
            }

            Self::Bare => !(is_of_a_word(letter) || "+-.:".contains(letter)),
            Self::Value => letter.is_whitespace() || "\"'%$".contains(letter),
            Self::Argument => letter.is_whitespace() || "'\"`$;&|()<>\\=".contains(letter),
        }
    }

    pub fn length_in(self, text: &str) -> usize {
        text.char_indices()
            .find(|(at, _)| self.is_over_before(&text[*at..]))
            .map_or(text.len(), |(at, _)| at)
    }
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
            self.run(Run::Rest(Some(kind)));
        } else {
            self.paint_onward(kind);
        }
    }

    pub fn eats_quoted(&mut self, quote: u8) -> bool {
        match self.byte() {
            Some(b'\\') if quote == b'"' => {
                self.at += 1;
                self.skip_letter();
            }

            Some(byte) if byte == quote => {
                let is_doubled = quote == b'\'' && self.ahead(1) == Some(quote);

                self.at += 1 + usize::from(is_doubled);
                return !is_doubled;
            }

            _ => self.skip_letter(),
        }

        false
    }

    pub fn run(&mut self, mut run: Run) {
        let from = self.at;
        let mut is_over = false;

        let kind = match &mut run {
            Run::Rest(kind) => {
                let border = self
                    .line
                    .ceil_char_boundary(self.reach.until.min(self.line.len()));

                self.at = self.at.max(border);
                *kind
            }

            Run::ClosedBy { mark, kind } => {
                while !is_over && !self.is_far_enough() {
                    is_over = self.byte() == Some(*mark);
                    self.skip_letter();
                }

                Some(*kind)
            }

            Run::Quoted { quote } => {
                while !is_over && !self.is_far_enough() {
                    is_over = self.eats_quoted(*quote);
                }

                Some(Kind::String)
            }

            Run::Expansion {
                opener,
                closer,
                depth,
            } => {
                while !is_over && !self.is_far_enough() {
                    let byte = self.byte();

                    if byte == Some(*opener) {
                        *depth += 1;
                    } else if byte == Some(*closer) {
                        is_over = *depth == 0;
                        *depth = depth.saturating_sub(1);
                    }

                    self.skip_letter();
                }

                Some(Kind::Constant)
            }

            Run::Word { of, kind } => {
                while !is_over && !self.is_far_enough() {
                    is_over = of.is_over_before(self.rest());

                    if !is_over {
                        self.skip_letter();
                    }
                }

                *kind
            }
        };

        if let Some(kind) = kind {
            self.paint(from, kind);
        }

        if !is_over && !self.is_at_the_end_of_the_line() {
            self.carried.run = Some(run);
        }
    }

    pub fn without_a_border(&mut self, does: impl FnOnce(&mut Self)) {
        let until = std::mem::replace(&mut self.reach.until, usize::MAX);

        does(self);
        self.reach.until = until;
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
