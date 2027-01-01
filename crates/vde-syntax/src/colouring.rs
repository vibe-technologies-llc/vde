use std::{fmt, ops::Range, sync::Arc};

use parking_lot::Mutex;
use vde_document::Rope;

use crate::{
    language::Language,
    long::{LongLine, LongLines},
    scan::{Kind, Span, State, is_scanned_in_parts, scan},
};

const LINES_BETWEEN_MARKS: usize = 256;
const LONGEST_LINE: usize = 16 * 1024;
const SCANNED_WHILE_DRAWING: usize = 256 * 1024;

type Asks = dyn Fn(Colouring) + Send + Sync;

#[derive(Clone)]
pub struct Colouring(Arc<Shared>);

struct Shared {
    language: Language,
    asks: Box<Asks>,
    known: Mutex<Known>,
}

struct Known {
    text: Rope,
    marks: Vec<State>,
    last_seen: Option<(usize, State)>,
    long: LongLines,
    wanted: usize,
    is_asked: bool,
}

impl Known {
    fn keeps_up_with(&mut self, text: &Rope) {
        if self.text.is_the_same_as(text) {
            return;
        }

        let begins = self.text.alike_from_the_start(text);
        let line = text.line_of(begins);

        if !self.long.is_empty() {
            self.long.follow(&self.text.change_into(text));
        }

        self.marks.truncate(line / LINES_BETWEEN_MARKS + 1);
        self.last_seen.take_if(|(seen, _)| *seen > line);
        self.text = text.clone();
    }

    fn nearest_before(&self, line: usize) -> (usize, State) {
        let mark = (line / LINES_BETWEEN_MARKS).min(self.marks.len() - 1);
        let marked = mark * LINES_BETWEEN_MARKS;

        match &self.last_seen {
            Some((seen, state)) if (marked..=line).contains(seen) => (*seen, state.clone()),
            _ => (marked, self.marks[mark].clone()),
        }
    }

    fn mark(&mut self, line: usize, state: &State) {
        if line.is_multiple_of(LINES_BETWEEN_MARKS)
            && line / LINES_BETWEEN_MARKS == self.marks.len()
        {
            self.marks.push(state.clone());
        }
    }
}

impl Colouring {
    pub fn new(language: Language, asks: impl Fn(Self) + Send + Sync + 'static) -> Self {
        Self(Arc::new(Shared {
            language,
            asks: Box::new(asks),
            known: Mutex::new(Known {
                text: Rope::default(),
                marks: vec![State::default()],
                last_seen: None,
                long: LongLines::default(),
                wanted: 0,
                is_asked: false,
            }),
        }))
    }

    pub fn language(&self) -> Language {
        self.0.language
    }

    pub fn is_a_heading(&self, text: &Rope, line: usize) -> bool {
        const LOOKED_AT: usize = 64;

        let start = text.line_start(line);
        let end = text.floor_to_a_letter(text.line_end(line).min(start + LOOKED_AT));

        let may_be_one = self.language() == Language::Markdown
            && text
                .chunks(start..end)
                .find_map(|chunk| chunk.trim_start().chars().next())
                .is_some_and(|first| matches!(first, '#' | '='));

        may_be_one
            && self
                .spans_of(text, line..line + 1, &|_| 0..1, false)
                .iter()
                .flatten()
                .any(|span| span.kind == Kind::Heading)
    }

    pub fn lines(
        &self,
        text: &Rope,
        lines: Range<usize>,
        seen: &dyn Fn(usize) -> Range<usize>,
    ) -> Vec<Vec<Span>> {
        self.spans_of(text, lines, seen, true)
    }

    fn spans_of(
        &self,
        text: &Rope,
        lines: Range<usize>,
        seen: &dyn Fn(usize) -> Range<usize>,
        is_kept: bool,
    ) -> Vec<Vec<Span>> {
        let language = self.language();
        let last = lines.end.min(text.lines());
        let first = lines.start.min(last);

        let has_long_lines = is_scanned_in_parts(language)
            && text.line_start(last) - text.line_start(first) > LONGEST_LINE;
        let seen: Vec<Range<usize>> = (first..last)
            .take_while(|_| has_long_lines)
            .map(seen)
            .collect();

        let mut found = Vec::with_capacity(last - first);
        let mut asks = false;

        {
            let mut known = self.0.known.lock();

            known.keeps_up_with(text);

            let (mut from, mut state) = known.nearest_before(first);
            let is_near = first / LINES_BETWEEN_MARKS < known.marks.len()
                || text.line_start(first) - text.line_start(from) <= SCANNED_WHILE_DRAWING;

            if !is_near {
                known.wanted = first;
                asks = !std::mem::replace(&mut known.is_asked, true);
                (from, state) = (first, State::default());
            }

            let goes_in_parts = is_scanned_in_parts(language);
            let mut left = SCANNED_WHILE_DRAWING;
            let mut is_sure = is_near;

            each_line(text, from..last, |line, written, is_whole| {
                if is_sure {
                    known.mark(line, &state);

                    if line == first && is_kept {
                        known.last_seen = Some((line, state.clone()));
                    }
                }

                let mut spans = Vec::new();
                let is_wanted = line >= first;

                if is_whole || !goes_in_parts {
                    let wanted = is_wanted.then_some(&mut spans);

                    scan_a_line(language, &mut state, (written, is_whole), wanted);
                } else {
                    let place = (text.line_start(line), text.line_end(line));
                    let long = known.long.line(place, &state);

                    if is_wanted {
                        spans = long.spans_within(
                            (language, text),
                            seen[line - first].clone(),
                            &mut left,
                        );
                    }

                    if line + 1 < last {
                        match long.ends((language, text), &mut left) {
                            Some(ended) => state = ended.clone(),
                            None => is_sure = false,
                        }
                    }
                }

                if is_wanted {
                    found.push(spans);
                }
            });

            if left == 0 {
                asks |= !std::mem::replace(&mut known.is_asked, true);
            }
        }

        if asks {
            (self.0.asks)(self.clone());
        }

        found
    }

    pub fn catch_up(self) {
        let language = self.language();

        loop {
            let (text, at, mut state) = {
                let mut known = self.0.known.lock();

                let at = known.marks.len() - 1;
                let next = (at + 1) * LINES_BETWEEN_MARKS;

                if next > known.wanted || next >= known.text.lines() {
                    known.is_asked = false;
                    return;
                }

                (known.text.clone(), at, known.marks[at].clone())
            };

            if Arc::strong_count(&self.0) == 1 {
                return;
            }

            let lines = at * LINES_BETWEEN_MARKS..(at + 1) * LINES_BETWEEN_MARKS;
            let next = lines.end;

            each_line(&text, lines, |line, written, is_whole| {
                if is_whole || !is_scanned_in_parts(language) {
                    scan_a_line(language, &mut state, (written, is_whole), None);
                    return;
                }

                let place = (text.line_start(line), text.line_end(line));
                let mut long = LongLine::new(place, &state);
                let mut left = usize::MAX;

                if let Some(ended) = long.ends((language, &text), &mut left) {
                    state = ended.clone();
                }
            });

            let mut known = self.0.known.lock();

            if known.marks.len() == at + 1
                && known.text.alike_from_the_start(&text) >= text.line_start(next)
            {
                known.marks.push(state);
            }
        }
    }
}

impl fmt::Debug for Colouring {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_tuple("Colouring")
            .field(&self.language())
            .finish()
    }
}

fn scan_a_line(
    language: Language,
    state: &mut State,
    (written, is_whole): (&str, bool),
    spans: Option<&mut Vec<Span>>,
) {
    if is_whole {
        scan(language, state, written, spans);
    } else if spans.is_some() {
        scan(language, &mut state.clone(), written, spans);
    }
}

fn each_line(text: &Rope, lines: Range<usize>, mut done: impl FnMut(usize, &str, bool)) {
    let last = lines.end.min(text.lines());
    let mut line = lines.start;

    if line >= last {
        return;
    }

    let mut at = text.line_start(line);
    let mut held = String::new();

    while line < last {
        let (chunk, starts) = text.chunk_at(at);

        let rest = &chunk[at - starts..];
        let found = rest.find('\n');

        let length = found.unwrap_or(rest.len());
        let room = LONGEST_LINE - held.len();

        let goes_on = found.is_none() && length <= room && at + length < text.len();

        held.push_str(&rest[..rest.floor_char_boundary(length.min(room))]);

        if goes_on {
            at += length;
            continue;
        }

        let written = held.strip_suffix('\r').unwrap_or(&held);

        done(line, written, length <= room);
        held.clear();
        line += 1;

        match found {
            Some(end) if end <= room => at += end + 1,
            _ if line < last => at = text.line_start(line),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        ops::Range,
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
        time::{Duration, Instant},
    };

    use vde_document::Rope;

    use super::{Colouring, LINES_BETWEEN_MARKS, LONGEST_LINE, each_line};
    use crate::{
        language::Language,
        scan::{Span, State, scan},
    };

    fn everything(_: usize) -> Range<usize> {
        0..usize::MAX
    }

    fn whole(language: Language, text: &Rope) -> Vec<Vec<Span>> {
        let mut state = State::default();

        text.slice(0..text.len())
            .split('\n')
            .map(|line| {
                let line = line.strip_suffix('\r').unwrap_or(line);
                let mut spans = Vec::new();
                let shown = &line[..line.floor_char_boundary(LONGEST_LINE)];

                if shown.len() == line.len() {
                    scan(language, &mut state, shown, Some(&mut spans));
                } else {
                    scan(language, &mut state.clone(), shown, Some(&mut spans));
                }

                spans
            })
            .collect()
    }

    fn counted(language: Language) -> (Colouring, Arc<AtomicUsize>) {
        let asked = Arc::new(AtomicUsize::new(0));
        let counts = Arc::clone(&asked);
        let colouring = Colouring::new(language, move |_| {
            counts.fetch_add(1, Ordering::Relaxed);
        });

        (colouring, asked)
    }

    fn drawn(seed: &mut u64, below: usize) -> usize {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 7;
        *seed ^= *seed << 17;
        (*seed % below.max(1) as u64) as usize
    }

    #[test]
    fn lines_are_read_one_by_one_however_long_they_are() {
        let long = "x".repeat(3 * LONGEST_LINE);
        let text = Rope::from(&*format!("one\r\n\ntwo {}\n{long}\nlast", "y".repeat(3000)));
        let mut found = Vec::new();

        each_line(&text, 0..100, |line, written, is_whole| {
            found.push((line, written.len(), is_whole));
        });

        assert_eq!(
            found,
            [
                (0, 3, true),
                (1, 0, true),
                (2, 3004, true),
                (3, LONGEST_LINE, false),
                (4, 4, true),
            ]
        );

        let ends_in_a_break = Rope::from("a\n");
        let mut found = Vec::new();

        each_line(&ends_in_a_break, 1..2, |line, written, _| {
            found.push((line, written.to_owned()));
        });

        assert_eq!(found, [(1, String::new())]);
    }

    #[test]
    fn what_is_coloured_bit_by_bit_is_what_is_coloured_anew_whatever_was_changed() {
        const PIECES: [&str; 14] = [
            "/*",
            "*/",
            "\"",
            "'",
            "\n",
            "\n\n",
            "fn f() {}",
            "//",
            "r#\"",
            "\"#",
            " word ",
            "```",
            "${",
            "<!--",
        ];

        for language in [
            Language::Rust,
            Language::Shell,
            Language::Markdown,
            Language::Html,
        ] {
            let mut seed = 0xc010_u64 + language as u64;
            let mut text = Rope::from(&*"let a = 1; // one\n\"two\"\n".repeat(700));
            let (colouring, _) = counted(language);

            for round in 0..150 {
                let start = text.floor_to_a_letter(drawn(&mut seed, text.len() + 1));
                let end = text.floor_to_a_letter(start + drawn(&mut seed, 40));
                let put = PIECES[drawn(&mut seed, PIECES.len())].repeat(1 + drawn(&mut seed, 3));

                text = text.replaced(start..end, &put);

                let first = drawn(&mut seed, text.lines());
                let lines = first..(first + 40).min(text.lines());
                let mut seen = colouring.lines(&text, lines.clone(), &everything);

                if seen != whole(language, &text)[lines.clone()] {
                    colouring.clone().catch_up();
                    seen = colouring.lines(&text, lines.clone(), &everything);
                }

                assert_eq!(seen, whole(language, &text)[lines], "{language:?} {round}");
            }
        }
    }

    #[test]
    fn a_far_jump_is_not_waited_for_and_is_right_once_it_was_caught_up_with() {
        let mut source = "/*\n".to_owned();

        source.push_str(&"still the comment\n".repeat(40_000));
        source.push_str("*/\nlet after = 1;\n");

        let text = Rope::from(&*source);
        let (colouring, asked) = counted(Language::Rust);
        let far = 30_000..30_005;
        let truth = whole(Language::Rust, &text);

        let guessed = colouring.lines(&text, far.clone(), &everything);

        assert_eq!(asked.load(Ordering::Relaxed), 1);
        assert!(guessed.iter().all(Vec::is_empty), "{guessed:?}");

        colouring.lines(&text, far.clone(), &everything);

        assert_eq!(asked.load(Ordering::Relaxed), 1);

        colouring.clone().catch_up();

        assert_eq!(
            colouring.lines(&text, far.clone(), &everything),
            truth[far.clone()]
        );
        assert_eq!(asked.load(Ordering::Relaxed), 1);

        let edited = text.replaced(3..3, "x");

        assert_eq!(
            colouring.lines(&edited, 0..5, &everything),
            whole(Language::Rust, &edited)[0..5]
        );

        colouring.lines(&edited, far.clone(), &everything);

        assert_eq!(asked.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn long_lines_before_what_is_shown_are_not_asked_for_over_and_over() {
        let line = format!("let a = \"{}\";\n", "y".repeat(4000));
        let text = Rope::from(&*line.repeat(2 * LINES_BETWEEN_MARKS));
        let (colouring, asked) = counted(Language::Rust);
        let shown = 400..405;

        colouring.lines(&text, shown.clone(), &everything);
        colouring.clone().catch_up();

        let seen = colouring.lines(&text, shown.clone(), &everything);
        let before = asked.load(Ordering::Relaxed);

        colouring.lines(&text, shown.clone(), &everything);

        assert_eq!(asked.load(Ordering::Relaxed), before);
        assert_eq!(seen, whole(Language::Rust, &text)[shown]);
    }

    fn as_one_line_each(language: Language, text: &Rope) -> Vec<Vec<Span>> {
        let mut state = State::default();

        text.slice(0..text.len())
            .split('\n')
            .map(|line| {
                let mut spans = Vec::new();

                scan(language, &mut state, line, Some(&mut spans));
                spans
            })
            .collect()
    }

    fn joined(spans: &[Vec<Span>]) -> Vec<Vec<Span>> {
        let joins = |line: &Vec<Span>| {
            let mut joined: Vec<Span> = Vec::new();

            for span in line {
                match joined.last_mut() {
                    Some(last) if last.end == span.start && last.kind == span.kind => {
                        last.end = span.end;
                    }

                    _ => joined.push(*span),
                }
            }

            joined
        };

        spans.iter().map(joins).collect()
    }

    fn seen_at_last(colouring: &Colouring, text: &Rope, asked: &AtomicUsize) -> Vec<Vec<Span>> {
        loop {
            let before = asked.load(Ordering::Relaxed);
            let seen = colouring.lines(text, 0..text.lines(), &everything);

            if asked.load(Ordering::Relaxed) == before {
                return joined(&seen);
            }

            colouring.clone().catch_up();
        }
    }

    #[test]
    fn a_long_line_is_coloured_to_its_end_and_what_it_opens_goes_on_below() {
        let data = "{\"name\": \"jetty \\\" /*\", \"opens\": 7, \"is\": true}, ".repeat(20_000);
        let code = "let a=\"one // two\";call(a/2,/re[/]x/,`t ${a+1} t`);/* so */".repeat(2000);
        let style = ".a>b{color:#fff;background:url(x.png) no-repeat}/* so */".repeat(2000);
        let page = "<p class=\"a\">one &amp; two</p><script>let a='b';</script>".repeat(2000);
        let words = "one *two* `three` [four](five) six ".repeat(3000);

        for (language, text) in [
            (Language::Json, data),
            (
                Language::JavaScript,
                format!("{code}/* goes on\nover here */ let b;"),
            ),
            (Language::JavaScript, format!("{code}// {code}\nlet b = 1;")),
            (
                Language::Css,
                format!("{style}/* goes on\nover here */ a{{}}"),
            ),
            (
                Language::Html,
                format!("{page}<!-- goes on\nover here --><b>"),
            ),
            (
                Language::Markdown,
                format!("{words}<!-- goes on\nover here --> *b*"),
            ),
            (Language::Markdown, format!("# {words}\n*b*")),
        ] {
            let text = Rope::from(&*text);
            let (colouring, asked) = counted(language);

            let seen = seen_at_last(&colouring, &text, &asked);

            assert!(
                seen == joined(&as_one_line_each(language, &text)),
                "{language:?}"
            );
        }
    }

    #[test]
    fn a_long_line_changed_bit_by_bit_is_coloured_as_one_coloured_anew() {
        const PIECES: [&str; 9] = ["\"", "/*", "*/", "x", " ", "'", "\n", "`", "//"];

        let mut seed = 0x1096_u64;
        let line = "let a=\"one two\";call(a,1);/* so */b();".repeat(1200);
        let mut text = Rope::from(&*format!(
            "let first;\n{line}\nlet middle;\n{line}\nlast();"
        ));
        let (colouring, asked) = counted(Language::JavaScript);

        for round in 0..120 {
            let start = drawn(&mut seed, text.len() + 1);
            let end = (start + drawn(&mut seed, 30)).min(text.len());

            text = text.replaced(start..end, PIECES[drawn(&mut seed, PIECES.len())]);

            let (anew, asked_anew) = counted(Language::JavaScript);

            let changed = seen_at_last(&colouring, &text, &asked).concat();
            let read_anew = seen_at_last(&anew, &text, &asked_anew).concat();

            let differing = changed
                .iter()
                .zip(&read_anew)
                .find(|(one, other)| one != other);

            assert_eq!(differing, None, "{round}");
            assert_eq!(changed.len(), read_anew.len(), "{round}");
        }
    }

    #[test]
    fn a_key_and_a_scroll_in_a_large_file_cost_no_more_than_in_a_small_one() {
        const ENOUGH: Duration = Duration::from_millis(100);

        let line = "    let value = call(\"text\", 42); // and a comment\n";
        let mut text = Rope::from(&*line.repeat(200_000));
        let (colouring, _) = counted(Language::Rust);
        let middle = 100_000..100_050;

        colouring.lines(&text, middle.clone(), &everything);
        colouring.clone().catch_up();
        colouring.lines(&text, middle.clone(), &everything);

        let started = Instant::now();

        for round in 0..20 {
            let at = text.line_start(middle.start + 10) + 4;

            text = text.replaced(at..at, "x");
            colouring.lines(&text, middle.start + round..middle.end + round, &everything);
        }

        assert!(started.elapsed() < ENOUGH * 10, "{:?}", started.elapsed());

        let started = Instant::now();

        colouring.lines(&text, 199_900..199_950, &everything);

        assert!(started.elapsed() < ENOUGH, "{:?}", started.elapsed());

        let single = Rope::from(&*"[1, \"two\", 3], ".repeat(200_000));
        let (colouring, _) = counted(Language::Json);
        let started = Instant::now();

        for _ in 0..20 {
            colouring.lines(&single, 0..1, &|_| 4000..8000);
        }

        assert!(started.elapsed() < ENOUGH * 10, "{:?}", started.elapsed());
    }
}
