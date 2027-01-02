use crate::{
    cursor::{Cursor, Run, Word, is_of_a_word},
    scan::{Frame, INDENT_OF_THE_LINE, Kind, push},
};

fn length_of_a_string(text: &str, quote: char) -> Option<usize> {
    let mut letters = text.char_indices().peekable();
    let mut is_escaped = false;

    while let Some((at, letter)) = letters.next() {
        if std::mem::take(&mut is_escaped) {
            continue;
        }

        if quote == '"' && letter == '\\' {
            is_escaped = true;
        } else if letter == quote {
            if quote == '\'' && letters.peek().is_some_and(|(_, next)| *next == quote) {
                letters.next();
                continue;
            }

            return Some(at + 1);
        }
    }

    None
}

fn string_that_runs_on(cursor: &mut Cursor<'_>, frames: &mut Vec<Frame>, quote: char) {
    push(
        frames,
        Frame::Until {
            end: quote.to_string().into(),
            kind: Kind::String,
        },
    );

    match length_of_a_string(&cursor.rest()[1..], quote) {
        Some(length) => {
            frames.pop();
            cursor.paint_next(length + 1, Kind::String);
        }

        None => {
            cursor.paint_next(1, Kind::String);
            rest_of_a_string(cursor, frames);
        }
    }
}

fn rest_of_a_string(cursor: &mut Cursor<'_>, frames: &mut Vec<Frame>) {
    let Some(Frame::Until { end, .. }) = frames.last() else {
        return;
    };
    let quote = match &**end {
        "\"" => Some(b'"'),
        "'" => Some(b'\''),
        _ => None,
    };
    let from = cursor.at;
    let mut is_closed = false;

    while !is_closed && !cursor.is_far_enough() {
        is_closed = match quote {
            Some(quote) => cursor.eats_quoted(quote),

            None => {
                let is_there = cursor.eats(end);

                if !is_there {
                    cursor.skip_letter();
                }

                is_there
            }
        };
    }

    cursor.paint(from, Kind::String);

    if is_closed {
        frames.pop();
    }
}

fn is_in_a_string(frames: &[Frame], base: usize) -> bool {
    matches!(
        frames.get(base..).and_then(<[Frame]>::last),
        Some(Frame::Until { .. })
    )
}

fn depth_of(frames: &[Frame], base: usize) -> u32 {
    match frames.get(base..).and_then(<[Frame]>::last) {
        Some(Frame::Nested { depth }) => *depth,
        _ => 0,
    }
}

fn nest(frames: &mut Vec<Frame>, base: usize, deeper: bool) {
    let depth = depth_of(frames, base);

    if depth > 0 {
        frames.pop();
    }

    let depth = if deeper {
        depth + 1
    } else {
        depth.saturating_sub(1)
    };

    if depth > 0 {
        push(frames, Frame::Nested { depth });
    }
}

fn is_a_number(word: &str) -> bool {
    let digits = word.trim_start_matches(['+', '-']);

    digits.starts_with(|letter: char| letter.is_ascii_digit())
        && digits
            .chars()
            .all(|letter| letter.is_ascii_alphanumeric() || "_.:+-".contains(letter))
}

fn constant_or_number(word: &str) -> Option<Kind> {
    const CONSTANTS: [&str; 9] = [
        "false", "no", "null", "off", "on", "true", "yes", "~", ".inf",
    ];

    if CONSTANTS
        .iter()
        .any(|constant| word.eq_ignore_ascii_case(constant))
    {
        Some(Kind::Constant)
    } else {
        is_a_number(word).then_some(Kind::Number)
    }
}

fn key_of_yaml(cursor: &mut Cursor<'_>) -> bool {
    let rest = cursor.rest();
    let is_a_break = |after: &str| after.chars().next().is_none_or(char::is_whitespace);

    let length = match rest.chars().next() {
        Some(quote @ ('"' | '\'')) => length_of_a_string(&rest[1..], quote)
            .map(|length| length + 1)
            .filter(|length| {
                rest[*length..]
                    .trim_start()
                    .strip_prefix(':')
                    .is_some_and(is_a_break)
            }),
        Some('#' | '{' | '[' | '&' | '*' | '!' | '|' | '>') | None => None,

        Some(_) => {
            let written = &rest[..rest.find(" #").unwrap_or(rest.len())];

            written
                .match_indices(':')
                .find(|(at, _)| is_a_break(&written[at + 1..]))
                .map(|(at, _)| at)
        }
    };
    let Some(length) = length else {
        return false;
    };

    cursor.paint_next(length, Kind::Key);
    cursor.skip_blanks();
    cursor.paint_next(1, Kind::Operator);
    true
}

fn head_of_yaml(cursor: &mut Cursor<'_>) -> usize {
    cursor.skip_blanks();

    let mut column = cursor.at;

    if cursor.starts_with("---") || cursor.starts_with("...") {
        cursor.paint_next(3, Kind::Operator);
    } else if cursor.byte() == Some(b'%') {
        cursor.paint_rest(Kind::Attribute);
        return column;
    }

    while cursor.starts_with("- ") || cursor.rest() == "-" {
        column = cursor.at;
        cursor.paint_next(1, Kind::Operator);
        cursor.skip_blanks();
    }

    let before_the_key = cursor.at;

    if key_of_yaml(cursor) {
        column = before_the_key;
    }

    column
}

pub(crate) fn yaml(cursor: &mut Cursor<'_>, frames: &mut Vec<Frame>, base: usize) {
    let is_in_parts = cursor.is_cut() || cursor.is_resumed();

    if let Some(&Frame::Block { indent }) = frames.get(base..).and_then(<[Frame]>::last) {
        let written = cursor.line.trim_start();
        let is_of_the_block =
            cursor.is_resumed() || written.is_empty() || cursor.line.len() - written.len() > indent;

        if is_of_the_block {
            if !cursor.is_far_enough() {
                cursor.run(Run::Rest(Some(Kind::String)));
            }

            return;
        }

        frames.pop();
    }

    let mut column = 0;

    if !cursor.is_resumed() && !is_in_a_string(frames, base) && depth_of(frames, base) == 0 {
        column = head_of_yaml(cursor);

        if is_in_parts {
            cursor.carried.column = Some(column);
        }
    }

    if is_in_parts {
        column = INDENT_OF_THE_LINE;
    }

    while !cursor.is_far_enough() {
        if is_in_a_string(frames, base) {
            rest_of_a_string(cursor, frames);
        } else {
            value_of_yaml(cursor, frames, base, column);
        }
    }
}

fn value_of_yaml(cursor: &mut Cursor<'_>, frames: &mut Vec<Frame>, base: usize, column: usize) {
    let Some(first) = cursor.rest().chars().next() else {
        return;
    };
    let is_in_a_flow = depth_of(frames, base) > 0;
    let is_apart = cursor
        .before()
        .is_none_or(|byte| byte.is_ascii_whitespace());

    match first {
        blank if blank.is_whitespace() => {
            cursor.skip_blanks();
        }

        '#' if is_apart => cursor.paint_rest(Kind::Comment),

        '&' | '*' | '!' => {
            let kind = if first == '!' {
                Kind::Type
            } else {
                Kind::Attribute
            };

            cursor.paint_next(1, kind);
            cursor.run(Run::Word {
                of: Word::Anchor,
                kind: Some(kind),
            });
        }

        '|' | '>' if !is_in_a_flow => {
            let said = cursor.rest()[1..]
                .trim_start_matches(|letter: char| letter.is_ascii_digit() || "+-".contains(letter))
                .trim_start();

            if said.is_empty() || said.starts_with('#') {
                push(frames, Frame::Block { indent: column });
                cursor.paint_next(1, Kind::Operator);
                cursor.skip_while(|letter| !letter.is_whitespace());
                cursor.skip_blanks();
                cursor.paint_rest(Kind::Comment);
            } else {
                cursor.paint_next(1, Kind::Operator);
            }
        }

        '"' | '\'' => string_that_runs_on(cursor, frames, first),

        '{' | '[' | '}' | ']' => {
            nest(frames, base, matches!(first, '{' | '['));
            cursor.paint_next(1, Kind::Operator);
        }

        ',' | ':' => cursor.paint_next(1, Kind::Operator),

        _ => {
            let of = Word::Scalar { is_in_a_flow };

            let rest = cursor.rest();
            let end = of.length_in(rest);

            if end == rest.len() && cursor.is_cut() {
                cursor.run(Run::Word { of, kind: None });
                return;
            }

            let written = rest[..end].trim_end();
            let kind = if is_in_a_flow && rest[end..].starts_with(':') {
                Some(Kind::Key)
            } else {
                constant_or_number(written)
            };

            if written.is_empty() {
                cursor.skip_letter();
            } else if let Some(kind) = kind {
                cursor.paint_next(written.len(), kind);
            } else {
                cursor.at += written.len();
            }
        }
    }
}

fn head_of_toml(cursor: &mut Cursor<'_>) {
    cursor.skip_blanks();

    if cursor.byte() == Some(b'[') {
        let comment = cursor.rest().find('#');

        if comment.is_none() && cursor.is_cut() {
            cursor.run(Run::Word {
                of: Word::Heading,
                kind: Some(Kind::Heading),
            });
            return;
        }

        let written = &cursor.rest()[..comment.unwrap_or(cursor.rest().len())];
        let end = written.rfind(']').map_or(written.len(), |end| end + 1);

        cursor.paint_next(end, Kind::Heading);
    } else if cursor.byte() != Some(b'#')
        && let Some(assigned) = cursor.rest().find('=')
    {
        let key = cursor.rest()[..assigned].trim_end().len();

        cursor.paint_next(key, Kind::Key);
    }
}

pub(crate) fn toml(cursor: &mut Cursor<'_>, frames: &mut Vec<Frame>, base: usize) {
    if !cursor.is_resumed() && !is_in_a_string(frames, base) && depth_of(frames, base) == 0 {
        head_of_toml(cursor);
    }

    while !cursor.is_far_enough() {
        if is_in_a_string(frames, base) {
            rest_of_a_string(cursor, frames);
        } else {
            value_of_toml(cursor, frames, base);
        }
    }
}

fn value_of_toml(cursor: &mut Cursor<'_>, frames: &mut Vec<Frame>, base: usize) {
    let Some(first) = cursor.rest().chars().next() else {
        return;
    };
    let long = ["\"\"\"", "'''"]
        .into_iter()
        .find(|long| cursor.starts_with(long));

    if let Some(long) = long {
        push(
            frames,
            Frame::Until {
                end: long.into(),
                kind: Kind::String,
            },
        );
        cursor.paint_next(3, Kind::String);
        return;
    }

    match first {
        '#' => cursor.paint_rest(Kind::Comment),

        '"' | '\'' => match length_of_a_string(&cursor.rest()[1..], first) {
            Some(length) => cursor.paint_next(length + 1, Kind::String),

            None if cursor.is_cut() => {
                cursor.paint_next(1, Kind::String);
                cursor.run(Run::Quoted { quote: first as u8 });
            }

            None => cursor.paint_rest(Kind::String),
        },

        '[' | '{' | ']' | '}' => {
            nest(frames, base, matches!(first, '[' | '{'));
            cursor.paint_next(1, Kind::Operator);
        }

        ',' | '=' => cursor.paint_next(1, Kind::Operator),

        letter if is_of_a_word(letter) || matches!(letter, '+' | '-') => {
            let rest = cursor.rest();
            let end = Word::Bare.length_in(rest);

            if end == rest.len() && cursor.is_cut() {
                cursor.run(Run::Word {
                    of: Word::Bare,
                    kind: None,
                });
                return;
            }

            let word = &rest[..end];
            let is_a_key = rest[end..].trim_start().starts_with('=');

            let kind = if is_a_key {
                Some(Kind::Key)
            } else if matches!(word, "true" | "false" | "inf" | "nan" | "+inf" | "-inf") {
                Some(Kind::Constant)
            } else {
                is_a_number(word).then_some(Kind::Number)
            };

            match kind {
                Some(kind) => cursor.paint_next(end, kind),
                None => cursor.at += end,
            }
        }

        _ => cursor.skip_letter(),
    }
}

fn head_of_ini(cursor: &mut Cursor<'_>) {
    cursor.skip_blanks();

    match cursor.byte() {
        Some(b';' | b'#') => cursor.paint_rest(Kind::Comment),
        Some(b'[') if cursor.is_cut() => cursor.run(Run::Rest(Some(Kind::Heading))),

        Some(b'[') => {
            let end = cursor
                .rest()
                .rfind(']')
                .map_or(cursor.rest().len(), |end| end + 1);

            cursor.paint_next(end, Kind::Heading);
        }

        _ => {
            if let Some(assigned) = cursor.rest().find('=') {
                let key = cursor.rest()[..assigned].trim_end().len();

                cursor.paint_next(key, Kind::Key);
                cursor.skip_blanks();
                cursor.paint_next(1, Kind::Operator);
            }
        }
    }
}

pub(crate) fn ini(cursor: &mut Cursor<'_>) {
    if !cursor.is_resumed() {
        head_of_ini(cursor);
    }

    while !cursor.is_far_enough() {
        value_of_ini(cursor);
    }
}

pub(crate) fn string_of_one_line(cursor: &mut Cursor<'_>, quote: u8) {
    let closer = cursor.rest()[1..].find(char::from(quote));
    let begins_a_value = cursor
        .before()
        .is_none_or(|byte| byte.is_ascii_whitespace() || b"=:(,".contains(&byte));

    match closer {
        Some(end) => cursor.paint_next(end + 2, Kind::String),

        None if cursor.is_cut() && begins_a_value => {
            cursor.paint_next(1, Kind::String);
            cursor.run(Run::ClosedBy {
                mark: quote,
                kind: Kind::String,
            });
        }

        None => cursor.at += 1,
    }
}

fn value_of_ini(cursor: &mut Cursor<'_>) {
    let Some(first) = cursor.rest().chars().next() else {
        return;
    };
    let is_apart = cursor
        .before()
        .is_none_or(|byte| byte.is_ascii_whitespace());

    match first {
        blank if blank.is_whitespace() => {
            cursor.skip_blanks();
        }

        '#' | ';' if is_apart => cursor.paint_rest(Kind::Comment),

        '"' | '\'' => string_of_one_line(cursor, first as u8),

        '%' if cursor
            .ahead(1)
            .is_some_and(|byte| byte.is_ascii_alphabetic()) =>
        {
            cursor.paint_next(2, Kind::Escape);
        }

        '$' => {
            let from = cursor.at;

            cursor.at += 1;
            cursor.eats("{");
            cursor.skip_while(is_of_a_word);
            cursor.eats("}");
            cursor.paint(from, Kind::Constant);
        }

        _ => {
            let rest = cursor.rest();
            let end = Word::Value.length_in(rest).max(first.len_utf8());

            if end == rest.len() && cursor.is_cut() {
                cursor.skip_letter();
                cursor.run(Run::Word {
                    of: Word::Value,
                    kind: None,
                });
                return;
            }

            match constant_or_number(rest[..end].trim_end_matches([';', ','])) {
                Some(kind) => cursor.paint_next(end, kind),
                None => cursor.at += end,
            }
        }
    }
}

fn lines_of_a_hunk(said: Option<&str>) -> Option<u32> {
    let said = said?.get(1..)?;

    match said.split_once(',') {
        Some((_, count)) => count.parse().ok(),
        None => said.parse::<u32>().ok().map(|_| 1),
    }
}

pub(crate) fn diff(cursor: &mut Cursor<'_>, frames: &mut Vec<Frame>, base: usize) {
    const HEADERS: [&str; 10] = [
        "diff ",
        "index ",
        "new file",
        "deleted file",
        "rename ",
        "copy ",
        "similarity ",
        "old mode",
        "new mode",
        "Binary ",
    ];

    if cursor.is_resumed() {
        if !cursor.is_far_enough() {
            cursor.run(Run::Rest(None));
        }

        return;
    }

    let hunk = match frames.get(base..).and_then(<[Frame]>::last) {
        Some(&Frame::Hunk { old, new }) => Some((old, new)),
        _ => None,
    };

    if cursor.starts_with("@@ ") {
        if hunk.is_some() {
            frames.pop();
        }

        let mut said = cursor.rest()[3..].split_whitespace();

        let old = lines_of_a_hunk(said.next());
        let new = lines_of_a_hunk(said.next());

        if let (Some(old), Some(new)) = (old, new) {
            push(frames, Frame::Hunk { old, new });
        }

        match cursor.rest()[2..].find("@@") {
            Some(end) => {
                cursor.paint_next(end + 4, Kind::Attribute);
                cursor.run(Run::Rest(None));
            }

            None => cursor.paint_rest(Kind::Attribute),
        }

        return;
    }

    let first = cursor.byte();

    let kind = if let Some((old, new)) = hunk {
        frames.pop();

        let (old, new, kind) = match first {
            Some(b'+') => (old, new.saturating_sub(1), Some(Kind::Added)),
            Some(b'-') => (old.saturating_sub(1), new, Some(Kind::Removed)),
            Some(b'\\') => (old, new, Some(Kind::Comment)),
            _ => (old.saturating_sub(1), new.saturating_sub(1), None),
        };

        if old > 0 || new > 0 {
            push(frames, Frame::Hunk { old, new });
        }

        kind
    } else if cursor.starts_with("+++ ") || cursor.starts_with("--- ") {
        Some(Kind::Heading)
    } else if first == Some(b'+') {
        Some(Kind::Added)
    } else if first == Some(b'-') {
        Some(Kind::Removed)
    } else {
        HEADERS
            .iter()
            .any(|header| cursor.starts_with(header))
            .then_some(Kind::Keyword)
    };

    cursor.run(Run::Rest(kind));
}
