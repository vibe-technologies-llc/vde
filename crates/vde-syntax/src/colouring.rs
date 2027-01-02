use std::{fmt, ops::Range, sync::Arc};

use parking_lot::Mutex;
use vde_document::Rope;

use crate::{
    language::Language,
    long::{LongLine, LongLines},
    scan::{Kind, Span, State, scan},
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

        if language == Language::Plain {
            return vec![Vec::new(); last - first];
        }

        let has_long_lines = text.line_start(last) - text.line_start(first) > LONGEST_LINE;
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

                if is_whole {
                    scan(
                        language,
                        &mut state,
                        written,
                        is_wanted.then_some(&mut spans),
                    );
                } else {
                    let long = known.long.line(place_of(text, line), &state);

                    if is_wanted {
                        spans = long.spans_within(
                            (language, text),
                            seen[line - first].clone(),
                            &mut left,
                        );
                    }

                    if line + 1 < last {
                        match long.ends((language, text), &mut left) {
                            Some(ended) => state = ended,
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
                if is_whole {
                    scan(language, &mut state, written, None);
                    return;
                }

                let mut long = LongLine::new(place_of(&text, line), &state);
                let mut left = usize::MAX;

                if let Some(ended) = long.ends((language, &text), &mut left) {
                    state = ended;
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

fn place_of(text: &Rope, line: usize) -> (usize, usize) {
    let (start, end) = (text.line_start(line), text.line_end(line));

    let last = text.floor_to_a_letter(end.saturating_sub(1).max(start));
    let ends_in_a_return = text.chunks(last..end).eq(["\r"]);

    (start, if ends_in_a_return { last } else { end })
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

    use super::{Colouring, LINES_BETWEEN_MARKS, LONGEST_LINE, SCANNED_WHILE_DRAWING, each_line};
    use crate::{
        language::Language,
        long::{LongLine, READ},
        scan::{Span, State, scan},
    };

    const STRIDE: usize = 2 * 1024;

    struct Written {
        language: Language,
        head: &'static str,
        pieces: &'static [&'static str],
        between: &'static str,
        closed_far_behind: (&'static str, &'static str),
    }

    const WIDE: &str = "\u{6f22}\u{5b57} e\u{301} \u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467} ";

    const READ_IN_PARTS_SINCE: [Written; 9] = [
        Written {
            language: Language::Yaml,
            head: "services: [",
            pieces: &[
                "{name: \"jetty \\\" #\", image: 'it''s', replicas: 3, on: true}, ",
                "&base !!str plain words here, *base, ",
                "[0.25, ~, null, -7], ",
                "a#b: c:d, ",
                "\"quoted: {not} [a] flow\": 'x', ",
                WIDE,
            ],
            between: "",
            closed_far_behind: ("\"", "b\", "),
        },
        Written {
            language: Language::Toml,
            head: "matrix = [",
            pieces: &[
                "\"a \\\" b # c\", 'lit = [', 42, ",
                "{ name = \"x\", at = 1979-05-27T07:32:00Z }, ",
                "\"\"\"three \"quoted\" here\"\"\", '''and ' there''', ",
                "0xDEAD_beef, +inf, false, ",
                WIDE,
            ],
            between: "",
            closed_far_behind: ("'", "\"'\\\"\", "),
        },
        Written {
            language: Language::Ini,
            head: "Exec=",
            pieces: &[
                "env \"quoted value; %f\" 'single' %U ",
                "${HOME} $USER true, 12; ",
                "--class=a#b;c ",
                WIDE,
            ],
            between: "",
            closed_far_behind: ("\"", "b\" "),
        },
        Written {
            language: Language::Diff,
            head: "+{",
            pieces: &[
                "\"version\":\"1.2.3\",\"deps\":[\"a\"],",
                "@@ -1,2 +3,4 @@ ",
                "diff --git + - ",
                WIDE,
            ],
            between: "",
            closed_far_behind: ("\"", "b\" "),
        },
        Written {
            language: Language::Makefile,
            head: "OBJECTS := ",
            pieces: &[
                "$(patsubst %.c,%.o,$(wildcard src/*.c ${EXTRA})) ",
                "\"quoted $(x)\" 'single' ",
                "$@ $< $$ \\# a:b | c ; ",
                "${CURDIR}/out ",
                WIDE,
            ],
            between: "",
            closed_far_behind: ("\"", "b\" "),
        },
        Written {
            language: Language::Dockerfile,
            head: "RUN ",
            pieces: &[
                "apt-get install -y curl && echo \"$HOME ${PATH:-/bin}\" ; ",
                "printf '%s\\n' \"$(date +%s)\" | tee `mktemp` ; ",
                "ARG=1 make -j4 ; ",
                WIDE,
            ],
            between: "",
            closed_far_behind: ("'", "\\' "),
        },
        Written {
            language: Language::Shell,
            head: "",
            pieces: &[
                "echo \"a \\\"b\\\" $HOME ${x:-y} $? $(date +%s) `ls -l`\" ; ",
                "x=$(( 1 + (2 * 3) )) y=$'tab\\t' ; ",
                "if [ -f \"$(dirname \"$(readlink '${0}')\")\" ]; then run --now; fi ; ",
                "grep <<<\"$y\" | sed 's/\"//' && \\\" true 123 ; ",
                WIDE,
            ],
            between: "",
            closed_far_behind: ("'", "\\' "),
        },
        Written {
            language: Language::Fish,
            head: "",
            pieces: &[
                "set -x PATH \"$HOME/bin\" (date +%s) ; ",
                "if test -f 'a\\'b'; echo \\\" ; end ; ",
                "and not false | read -l x ; ",
                WIDE,
            ],
            between: "",
            closed_far_behind: ("", ""),
        },
        Written {
            language: Language::Markdown,
            head: "",
            pieces: &["one *two* `three` [four](five) ", WIDE],
            between: "",
            closed_far_behind: ("\"", "b\" "),
        },
    ];

    impl Written {
        fn line(&self, length: usize, mut seed: Option<u64>) -> (String, Vec<usize>) {
            let mut line = self.head.to_owned();
            let mut borders = Vec::new();

            for nth in 0.. {
                if line.len() >= length {
                    break;
                }

                let chosen = seed
                    .as_mut()
                    .map_or(nth, |seed| drawn(seed, self.pieces.len()));

                borders.push(line.len());
                line.push_str(self.pieces[chosen % self.pieces.len()]);
                line.push_str(self.between);
            }

            (line, borders)
        }
    }

    fn in_parts(language: Language, line: &str) -> (Vec<Span>, State) {
        let text = Rope::from(line);
        let mut long = LongLine::new((0, text.len()), &State::default());
        let mut left = usize::MAX;

        let spans = long.spans_within((language, &text), 0..usize::MAX, &mut left);
        let ended = long.ends((language, &text), &mut left).unwrap();

        (joined(&[spans]).remove(0), ended)
    }

    fn at_once(language: Language, line: &str) -> (Vec<Span>, State) {
        let mut state = State::default();
        let mut spans = Vec::new();

        scan(language, &mut state, line, Some(&mut spans));

        (joined(&[spans]).remove(0), state)
    }

    fn assert_the_parts_are_the_whole(language: Language, line: &str, what: &str) {
        let (parts, ended_in_parts) = in_parts(language, line);
        let (whole, ended) = at_once(language, line);

        let differing = parts
            .iter()
            .zip(&whole)
            .find(|(one, other)| one != other)
            .map(|(one, other)| {
                let from = line.floor_char_boundary(other.start.saturating_sub(80));
                let to = line.floor_char_boundary((other.end + 40).min(line.len()));

                (*one, *other, &line[from..to])
            });

        assert_eq!(differing, None, "{language:?} {what}");
        assert_eq!(parts.len(), whole.len(), "{language:?} {what}");
        assert_eq!(ended_in_parts, ended, "{language:?} {what}");
    }

    #[test]
    fn long_lines_of_real_pieces_and_of_chance_are_coloured_as_ones_read_at_once() {
        const STRAY: [&str; 16] = [
            "\"", "'", "`", "$(", "${", "$((", ")", "}", "{", "[", "]", "\\", " ", "=", ": ", "$",
        ];

        for written in READ_IN_PARTS_SINCE {
            let language = written.language;
            let (real, _) = written.line(300 * 1024, None);

            assert_the_parts_are_the_whole(language, &real, "real");

            for seed in 1..4 {
                let (mut line, borders) = written.line(200 * 1024, Some(seed * 0x9e37));
                let mut seed = seed * 0x51ed;

                for border in borders.into_iter().rev() {
                    if drawn(&mut seed, 3) == 0 {
                        line.insert_str(border, STRAY[drawn(&mut seed, STRAY.len())]);
                    }
                }

                assert_the_parts_are_the_whole(language, &line, "chance");
            }
        }
    }

    #[test]
    fn every_token_across_a_border_of_a_stride_is_coloured_as_in_a_line_read_at_once() {
        const TOKENS: [&str; 34] = [
            "\"double \\\" quoted\"",
            "'single '' quoted'",
            "\\\"",
            "\\\\",
            "# a comment to the end",
            "; another comment",
            "$(a \"$(b `c` ${d})\" $((1+(2))))",
            "${name:-$other}",
            "`back \\` quoted`",
            "$'with\\nescapes'",
            "<<EOF",
            "<<-'END OF IT'",
            "<<<\"word\"",
            "$(make $(nested ${deep}) (and) more)",
            "\"\"\"long string\"\"\"",
            "'''long literal'''",
            "&anchor !tag *alias",
            "key: value",
            "name = 1979-05-27T07:32:00Z",
            "true",
            "null",
            "-12.5e+3",
            "function-name --flag",
            "VARIABLE=value",
            "VARIABLE+=value",
            "@@ -1 +1 @@",
            "{ [ ] }",
            " #",
            "%U%%",
            "\u{6f22}\u{5b57}",
            "e\u{301}",
            "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}",
            "| >-",
            "then if",
        ];

        for written in READ_IN_PARTS_SINCE {
            let language = written.language;
            let filler = "ab, ".repeat(STRIDE);

            for token in TOKENS {
                for shift in 0..=token.len() + 2 {
                    let before = STRIDE - shift - written.head.len().min(STRIDE - shift);
                    let line = format!(
                        "{}{} {token} {}",
                        written.head,
                        &filler[..before],
                        &filler[..STRIDE]
                    );

                    assert_the_parts_are_the_whole(language, &line, &format!("{token} {shift}"));
                }
            }
        }
    }

    #[test]
    fn what_goes_on_for_many_strides_is_coloured_as_in_a_line_read_at_once() {
        let words = "some words \u{6f22} ".repeat(1000);
        let blob = "LS0tLS1CRUdJTiBDRVJUSUZJQ0FURS0tLS0t".repeat(500);
        let nested = "$(".repeat(40) + &words + &")".repeat(40);

        for (language, line) in [
            (Language::Yaml, format!("data: {blob}")),
            (Language::Yaml, format!("data: {words} # {words}")),
            (
                Language::Yaml,
                format!("[{blob}, \"{words}\\\"{words}\", '{words}''{words}', {blob}]"),
            ),
            (Language::Yaml, format!("- &{blob} !{blob} x")),
            (Language::Yaml, format!("key: | # {words}")),
            (Language::Yaml, format!("%TAG {}", "- a: b ".repeat(1000))),
            (Language::Yaml, format!("# {}", "- a: b ".repeat(1000))),
            (
                Language::Toml,
                format!("a = \"{words}\\\"{words}\" # {words}"),
            ),
            (
                Language::Toml,
                format!("a = [ '{words}', {blob}, \"\"\"{words}\"\"\" ]"),
            ),
            (Language::Toml, format!("a = \"{words}")),
            (Language::Toml, format!("[table.{blob}]")),
            (Language::Toml, format!("[table.{blob}] # {words}")),
            (Language::Ini, format!("Exec=\"{words}\" {blob} # {words}")),
            (Language::Ini, format!("Exec={blob} don't {blob}")),
            (Language::Ini, format!("[section {blob}]")),
            (Language::Diff, format!("+{words}")),
            (Language::Diff, format!("-{words}")),
            (Language::Diff, format!(" {words}")),
            (Language::Diff, format!("@@ -1 +1 @@ {words}")),
            (
                Language::Makefile,
                format!("A = $({words} ${{x}} $({words}) ) b # {words}"),
            ),
            (Language::Makefile, format!("A = $({words}")),
            (Language::Makefile, format!("A = \"{words}\" {words}")),
            (Language::Makefile, format!("\t@echo {words}")),
            (Language::Dockerfile, format!("# {words} \\")),
            (Language::Dockerfile, format!("ENV A={words} # {words} \\")),
            (
                Language::Shell,
                format!("echo \"{words}$HOME{words}\" # {words}"),
            ),
            (
                Language::Shell,
                format!("echo '{words}' $'{words}\\'{words}' `{words}`"),
            ),
            (
                Language::Shell,
                format!("x=${{y:-{words}}} ${blob} --{blob} {blob} next"),
            ),
            (Language::Shell, format!("echo {nested} end")),
            (
                Language::Shell,
                format!("echo {}", "\"$(".repeat(40) + &words),
            ),
            (Language::Shell, format!("cat <<A <<B {words} # {words}")),
            (Language::Shell, format!("{} {words}", "<<A ".repeat(40))),
        ] {
            assert!(line.len() > 2 * STRIDE);

            assert_the_parts_are_the_whole(language, &line, &line[..line.floor_char_boundary(40)]);
        }
    }

    #[test]
    fn long_lines_within_what_was_begun_above_them_are_coloured_as_read_at_once() {
        let words = "some words $HOME ${x} \\$ ".repeat(2000);

        for (language, text) in [
            (Language::Shell, format!("cat <<EOF\n{words}\nEOF\necho")),
            (Language::Shell, format!("cat <<'EOF'\n{words}\nEOF\necho")),
            (Language::Shell, format!("echo \"\n{words}\" done\necho")),
            (
                Language::Yaml,
                format!("  key: |\n    {words}\n    more\n  next: 1"),
            ),
            (Language::Yaml, format!("key: \"\n {words}\" # c\nnext: 1")),
            (
                Language::Toml,
                format!("key = \"\"\"\n{words}\"\"\" # c\nnext = 1"),
            ),
            (
                Language::Diff,
                format!("@@ -1,2 +1,2 @@\n+{words}\n-{words}\n+++ not a heading\n--- one"),
            ),
            (
                Language::Makefile,
                format!("A = \\\n{words} \\\nmore: x\nb: c"),
            ),
            (
                Language::Dockerfile,
                format!("RUN a \\\n{words} \\\n && b\nFROM x"),
            ),
            (
                Language::Dockerfile,
                format!("RUN a \\\n# {words}\n && b\nFROM x"),
            ),
        ] {
            let text = Rope::from(&*text);
            let (colouring, asked) = counted(language);

            let seen = seen_at_last(&colouring, &text, &asked);

            assert!(
                seen == joined(&as_one_line_each(language, &text)),
                "{language:?} {}",
                text.slice(0..40)
            );
        }
    }

    #[test]
    fn what_a_long_line_of_a_shell_or_of_yaml_leaves_open_goes_on_below() {
        let words = "echo a ; ".repeat(3000);
        let flow = "one, two, ".repeat(3000);
        let blanks = "a ".repeat(10_000);

        for (language, text) in [
            (
                Language::Yaml,
                format!("  k: | # {words}\n    in the block\n  next: 1"),
            ),
            (
                Language::Shell,
                format!("{words}echo \"open\nstill $x\" done"),
            ),
            (Language::Shell, format!("{words}echo $(date\n+%s) done")),
            (
                Language::Shell,
                format!("{words}cat <<EOF {words}\nin it $x\nEOF\ndone"),
            ),
            (Language::Shell, format!("{words}echo `a\nb` done")),
            (
                Language::Yaml,
                format!("key: [{flow}\"open\n still open\", 3]\nnext: 1"),
            ),
            (Language::Yaml, format!("key: [{flow}\n 3, true]\nnext: 1")),
            (
                Language::Yaml,
                format!("  - key: &a !{blanks} |\n      in the block\n    next: 1"),
            ),
            (
                Language::Yaml,
                format!("  - key: \"{blanks}\" |\n      in the block\n    next: 1"),
            ),
        ] {
            let text = Rope::from(&*text);
            let (colouring, asked) = counted(language);

            let seen = seen_at_last(&colouring, &text, &asked);
            let truth = joined(&as_one_line_each(language, &text));

            assert!(text.line_end(0) > LONGEST_LINE);
            assert_eq!(seen[1..], truth[1..], "{language:?}");
            assert!(seen == truth, "{language:?}");
        }
    }

    #[test]
    fn a_change_in_a_long_line_reads_a_few_strides_of_it_and_colours_it_as_anew() {
        const LENGTH: usize = 200 * 1024;

        for written in READ_IN_PARTS_SINCE {
            let language = written.language;
            let (line, borders) = written.line(LENGTH, None);
            let middle = borders[borders.len() / 2];
            let end = line.len();
            let first = if language == Language::Dockerfile {
                written.head.len()
            } else {
                1
            };

            let mut text = Rope::from(&*format!("{line}\nbelow = 1"));
            let (colouring, asked) = counted(language);

            seen_at_last(&colouring, &text, &asked);

            let mut changes = vec![("x", middle), ("x", first), (" x", end + 2)];

            if language != Language::Diff {
                changes.push(("  ", 0));
            }

            for (put, at) in changes {
                text = text.replaced(at..at, put);
                READ.set(0);

                colouring.lines(&text, 0..2, &|_| at.saturating_sub(100)..at + 100);

                let read = READ.get();
                let (anew, asked_anew) = counted(language);

                assert!(read < 8 * STRIDE, "{language:?} {at} {read}");
                assert!(
                    seen_at_last(&colouring, &text, &asked)
                        == seen_at_last(&anew, &text, &asked_anew),
                    "{language:?} {at}"
                );
            }
        }
    }

    #[test]
    fn a_quote_opened_in_a_long_line_and_closed_far_behind_is_read_as_far_as_that() {
        const LENGTH: usize = 200 * 1024;

        for written in READ_IN_PARTS_SINCE {
            let language = written.language;

            if matches!(
                language,
                Language::Diff | Language::Fish | Language::Markdown
            ) {
                continue;
            }

            let (quote, closer) = written.closed_far_behind;
            let (mut line, borders) = written.line(LENGTH, None);
            let plain = match language {
                Language::Yaml => "one, ",
                Language::Toml => "17, ",
                _ => "word ",
            };
            let opened = borders[borders.len() / 4];
            let closed = borders[borders.len() / 2];

            let far = closed - opened;

            let quiet = plain.repeat(far / plain.len());

            let pairs_any_two_quotes = matches!(language, Language::Ini | Language::Makefile);

            line.replace_range(opened..closed, &quiet);
            line.insert_str(opened + quiet.len(), closer);

            if pairs_any_two_quotes {
                line.truncate(opened + quiet.len() + closer.len());
                line.push_str(&plain.repeat(2 * far / plain.len()));
            }

            let mut text = Rope::from(&*format!("{line}\nbelow = 1"));
            let (colouring, asked) = counted(language);

            seen_at_last(&colouring, &text, &asked);
            text = text.replaced(opened..opened, quote);
            READ.set(0);

            colouring.lines(&text, 0..2, &|_| opened..opened + 100);

            let read = READ.get();
            let (anew, asked_anew) = counted(language);

            assert!(read > far, "{language:?} {read} {far}");
            assert!(read < far + 8 * STRIDE, "{language:?} {read} {far}");
            assert!(
                seen_at_last(&colouring, &text, &asked) == seen_at_last(&anew, &text, &asked_anew),
                "{language:?}"
            );
        }
    }

    #[test]
    fn one_drawing_of_a_line_of_four_mebibytes_reads_no_more_than_it_may() {
        const LENGTH: usize = 4 * 1024 * 1024;

        for written in READ_IN_PARTS_SINCE {
            let language = written.language;
            let (line, _) = written.line(LENGTH, None);
            let text = Rope::from(&*format!("{line}\nbelow = 1"));
            let (colouring, asked) = counted(language);

            READ.set(0);
            colouring.lines(&text, 0..2, &|_| LENGTH - 4000..LENGTH);

            let read = READ.get();

            assert!(
                (SCANNED_WHILE_DRAWING / 2..SCANNED_WHILE_DRAWING + 2 * STRIDE).contains(&read),
                "{language:?} {read}"
            );
            assert_eq!(asked.load(Ordering::Relaxed), 1, "{language:?}");
        }
    }

    #[test]
    fn a_long_line_that_ends_in_a_return_is_coloured_as_one_that_does_not() {
        let words = "word ".repeat(5000);

        for (language, text) in [
            (Language::Makefile, format!("A = {words}\\\nb: c\nd: e")),
            (Language::Shell, format!("echo {words}\"\nb\" c\nd")),
        ] {
            let colours = |text: String| {
                let text = Rope::from(&*text);
                let (colouring, asked) = counted(language);

                seen_at_last(&colouring, &text, &asked)
            };

            assert_eq!(
                colours(text.replace('\n', "\r\n")),
                colours(text),
                "{language:?}"
            );
        }
    }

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

                scan(language, &mut state, line, Some(&mut spans));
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
