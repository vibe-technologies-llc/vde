use crate::{
    code::{closed_by_a_line, number, variable_that_may_go_on},
    cursor::{Cursor, Run, Word, begins_a_word, is_of_a_word},
    language::Language,
    scan::{Frame, Kind, MOST_FRAMES, push},
};

const SINGLE: u8 = 0;
const DOUBLE: u8 = 1;
const BACKTICK: u8 = 2;
const WITH_ESCAPES: u8 = 3;

pub(crate) fn scan(
    language: Language,
    cursor: &mut Cursor<'_>,
    frames: &mut Vec<Frame>,
    base: usize,
) {
    scan_from(language, cursor, frames, base, true);
}

pub(crate) fn scan_from(
    language: Language,
    cursor: &mut Cursor<'_>,
    frames: &mut Vec<Frame>,
    base: usize,
    is_at_a_command: bool,
) {
    if !cursor.is_resumed() {
        cursor.carried.is_at_a_command = is_at_a_command;
    }

    while !cursor.is_far_enough() {
        match frames.get(base..).and_then(<[Frame]>::last) {
            Some(&Frame::Quoted { quote, .. }) => quoted(language, quote, cursor, frames),
            Some(Frame::ClosedByALine { .. }) => closed_by_a_line(cursor, frames),
            _ => code(language, cursor, frames, base),
        }
    }

    if cursor.is_at_the_end_of_the_line() {
        for frame in std::mem::take(&mut cursor.carried.line.queued)
            .into_iter()
            .rev()
        {
            push(frames, frame);
        }
    }
}

fn queue(queued: &mut Vec<Frame>, frame: Frame) {
    if queued.len() == MOST_FRAMES {
        queued.remove(0);
    }

    queued.push(frame);
}

pub(crate) fn heredoc_end(text: &str) -> Option<(usize, &str, bool)> {
    let first = text.chars().next()?;

    if matches!(first, '"' | '\'') {
        let end = text[1..].find(first)?;

        return Some((end + 2, &text[1..=end], first == '\''));
    }

    let skipped = usize::from(first == '\\');
    let after = &text[skipped..];

    if !after.starts_with(begins_a_word) {
        return None;
    }

    let length = after
        .find(|letter| !(is_of_a_word(letter) || letter == '-'))
        .unwrap_or(after.len());

    Some((skipped + length, &after[..length], skipped > 0))
}

fn open(cursor: &mut Cursor<'_>, frames: &mut Vec<Frame>, quote: u8, length: usize) {
    push(
        frames,
        Frame::Quoted {
            quote,
            is_raw: false,
            has_holes: quote == DOUBLE,
        },
    );
    cursor.paint_next(length, Kind::String);
}

fn substitution(cursor: &mut Cursor<'_>, frames: &mut Vec<Frame>) -> bool {
    let (length, depth) = if cursor.starts_with("$((") {
        (3, 2)
    } else if cursor.starts_with("$(") {
        (2, 1)
    } else {
        return false;
    };

    push(
        frames,
        Frame::Hole {
            opener: b'(',
            closer: b')',
            depth,
        },
    );
    cursor.paint_next(length, Kind::Escape);
    cursor.carried.is_at_a_command = depth == 1;
    true
}

fn quoted(language: Language, quote: u8, cursor: &mut Cursor<'_>, frames: &mut Vec<Frame>) {
    let mut from = cursor.at;
    let escapes = language == Language::Fish || quote != SINGLE;
    let close = match quote {
        SINGLE | WITH_ESCAPES => b'\'',
        DOUBLE => b'"',
        _ => b'`',
    };

    while let Some(byte) = cursor.byte().filter(|_| !cursor.is_far_enough()) {
        if byte == b'\\' && escapes {
            cursor.paint(from, Kind::String);

            let escaped = cursor.at;

            cursor.at += 1;
            cursor.skip_letter();
            cursor.paint(escaped, Kind::Escape);
            from = cursor.at;
        } else if byte == close {
            cursor.at += 1;
            cursor.paint(from, Kind::String);
            frames.pop();
            return;
        } else if byte == b'$' && quote == DOUBLE {
            cursor.paint(from, Kind::String);

            if substitution(cursor, frames) {
                return;
            }

            variable_that_may_go_on(cursor);
            from = cursor.at;
        } else {
            cursor.skip_letter();
        }
    }

    cursor.paint(from, Kind::String);
}

fn is_a_keyword(language: Language, word: &str) -> bool {
    const SHELL: [&str; 24] = [
        "!", "[[", "]]", "case", "coproc", "declare", "do", "done", "elif", "else", "esac",
        "export", "fi", "for", "function", "if", "in", "local", "readonly", "return", "select",
        "then", "until", "while",
    ];
    const FISH: [&str; 19] = [
        "and", "begin", "break", "builtin", "case", "command", "continue", "else", "end", "exit",
        "for", "function", "if", "in", "not", "or", "return", "switch", "while",
    ];

    if language == Language::Fish {
        FISH.binary_search(&word).is_ok()
    } else {
        SHELL.binary_search(&word).is_ok()
    }
}

fn leads_to_a_command(word: &str) -> bool {
    matches!(
        word,
        "!" | "and"
            | "begin"
            | "do"
            | "elif"
            | "else"
            | "function"
            | "if"
            | "not"
            | "or"
            | "then"
            | "until"
            | "while"
    )
}

fn code(language: Language, cursor: &mut Cursor<'_>, frames: &mut Vec<Frame>, base: usize) {
    let Some(byte) = cursor.byte() else {
        return;
    };
    let is_apart = cursor
        .before()
        .is_none_or(|byte| byte.is_ascii_whitespace() || b";|&(".contains(&byte));

    match byte {
        byte if byte.is_ascii_whitespace() => {
            cursor.skip_blanks();
        }

        b'#' if is_apart => cursor.paint_rest(Kind::Comment),

        b'\\' => {
            let from = cursor.at;

            cursor.at += 1;
            cursor.skip_letter();
            cursor.paint(from, Kind::Escape);
        }

        b'\'' => open(cursor, frames, SINGLE, 1),
        b'"' => open(cursor, frames, DOUBLE, 1),
        b'`' => open(cursor, frames, BACKTICK, 1),
        b'$' if cursor.starts_with("$'") => open(cursor, frames, WITH_ESCAPES, 2),

        b'$' => {
            if !substitution(cursor, frames) {
                variable_that_may_go_on(cursor);
                cursor.carried.is_at_a_command = false;
            }
        }

        b'<' if cursor.starts_with("<<<") => cursor.paint_next(3, Kind::Operator),

        b'<' if language == Language::Shell && cursor.starts_with("<<") => {
            let strips = usize::from(cursor.ahead(2) == Some(b'-'));
            let after = &cursor.rest()[2 + strips..];
            let blanks = after.len() - after.trim_start().len();

            match heredoc_end(after.trim_start()) {
                Some((length, end, is_as_written)) => {
                    queue(
                        &mut cursor.carried.line.queued,
                        Frame::ClosedByALine {
                            end: end.into(),
                            kind: Kind::String,
                            may_be_indented: strips > 0,
                            has_holes: !is_as_written,
                        },
                    );
                    cursor.paint_next(2 + strips + blanks, Kind::Operator);
                    cursor.paint_next(length, Kind::String);
                }

                None => cursor.paint_next(2, Kind::Operator),
            }
        }

        b';' | b'|' | b'&' | b'(' | b')' | b'{' | b'}' | b'<' | b'>' | b'=' => {
            if frames.len() > base
                && let Some(Frame::Hole {
                    opener,
                    closer,
                    depth,
                }) = frames.last_mut()
            {
                if byte == *opener {
                    *depth += 1;
                } else if byte == *closer {
                    *depth -= 1;

                    if *depth == 0 {
                        frames.pop();
                        cursor.paint_next(1, Kind::Escape);
                        cursor.carried.is_at_a_command = false;
                        return;
                    }
                }
            }

            if !matches!(byte, b'<' | b'>' | b'=') {
                cursor.carried.is_at_a_command = true;
            }

            cursor.paint_next(1, Kind::Operator);
        }

        _ => word(language, cursor),
    }
}

fn word(language: Language, cursor: &mut Cursor<'_>) {
    let from = cursor.at;
    let is_assigned = cursor.before() == Some(b'=');
    let word = &cursor.rest()[..Word::Argument.length_in(cursor.rest())];

    if word.is_empty() {
        cursor.skip_letter();
        return;
    }

    cursor.at += word.len();

    let is_cut_short = cursor.is_done() && cursor.is_cut();
    let is_at_a_command = cursor.carried.is_at_a_command;
    let is_a_name = word.starts_with(begins_a_word) && word.chars().all(is_of_a_word);

    let assigns = is_at_a_command
        && language == Language::Shell
        && is_a_name
        && (cursor.byte() == Some(b'=') || cursor.starts_with("+="));

    let kind = if assigns {
        Some(Kind::Key)
    } else if is_a_keyword(language, word) {
        cursor.carried.is_at_a_command = leads_to_a_command(word);
        Some(Kind::Keyword)
    } else if word.bytes().all(|byte| byte.is_ascii_digit()) {
        if !is_cut_short {
            cursor.at = from;
            number(cursor);
            return;
        }

        Some(Kind::Number)
    } else if word.starts_with('-') {
        cursor.carried.is_at_a_command = false;
        Some(Kind::Attribute)
    } else if is_at_a_command && !is_assigned {
        cursor.carried.is_at_a_command = false;
        (!matches!(word, "[" | "]" | "{" | "}")).then_some(Kind::Function)
    } else {
        None
    };

    if is_cut_short {
        cursor.at = from;
        cursor.run(Run::Word {
            of: Word::Argument,
            kind,
        });
    } else if let Some(kind) = kind {
        cursor.paint(from, kind);
    }
}
