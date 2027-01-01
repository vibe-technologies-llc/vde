use crate::{
    code::{self, number},
    cursor::{Cursor, is_of_a_word},
    language::Language,
    scan::{Frame, Kind, push},
};

pub(crate) fn scan(
    language: Language,
    cursor: &mut Cursor<'_>,
    frames: &mut Vec<Frame>,
    base: usize,
) {
    let mut is_in_a_value = std::mem::take(&mut cursor.carried.is_in_a_value);

    while !cursor.is_far_enough() {
        if matches!(
            frames.get(base..).and_then(<[Frame]>::last),
            Some(Frame::Until { .. })
        ) {
            code::until(cursor, frames);
        } else {
            code(language, cursor, frames, base, &mut is_in_a_value);
        }
    }

    cursor.carried.is_in_a_value = is_in_a_value && !cursor.is_at_the_end_of_the_line();
}

fn is_of_a_name(letter: char) -> bool {
    is_of_a_word(letter) || letter == '-'
}

fn opens_a_block(text: &str) -> bool {
    let text = text.split("//").next().unwrap_or_default();

    text.find(['{', ';', '}'])
        .is_some_and(|at| text[at..].starts_with('{'))
}

fn declares_a_variable(text: &str) -> bool {
    text.strip_prefix('$')
        .or_else(|| text.strip_prefix("--"))
        .is_some_and(|name| name.trim_start_matches(is_of_a_name).starts_with(':'))
}

fn nest(frames: &mut Vec<Frame>, base: usize, deeper: bool) {
    match frames.get_mut(base..).and_then(<[Frame]>::last_mut) {
        Some(Frame::Nested { depth }) => {
            *depth = if deeper {
                *depth + 1
            } else {
                depth.saturating_sub(1)
            };

            if *depth == 0 {
                frames.pop();
            }
        }

        _ if deeper => push(frames, Frame::Nested { depth: 1 }),
        _ => {}
    }
}

fn named(cursor: &mut Cursor<'_>, skipped: usize, kind: Kind) {
    let from = cursor.at;

    cursor.at += skipped;
    cursor.skip_while(is_of_a_name);
    cursor.paint(from, kind);
}

fn code(
    language: Language,
    cursor: &mut Cursor<'_>,
    frames: &mut Vec<Frame>,
    base: usize,
    is_in_a_value: &mut bool,
) {
    let Some(first) = cursor.rest().chars().next() else {
        return;
    };

    if first.is_whitespace() {
        cursor.skip_blanks();
    } else if cursor.starts_with("/*") {
        push(
            frames,
            Frame::Until {
                end: "*/".into(),
                kind: Kind::Comment,
            },
        );
        cursor.paint_next(2, Kind::Comment);
    } else if language == Language::Scss && cursor.starts_with("//") {
        cursor.paint_rest(Kind::Comment);
    } else if matches!(first, '"' | '\'') {
        let mut is_escaped = false;

        let end = cursor.rest().char_indices().skip(1).find(|(_, letter)| {
            let closes = *letter == first && !is_escaped;

            is_escaped = *letter == '\\' && !is_escaped;
            closes
        });

        match end {
            Some((end, _)) => cursor.paint_next(end + 1, Kind::String),

            None => {
                if cursor.is_cut() {
                    push(
                        frames,
                        Frame::Until {
                            end: first.to_string().into(),
                            kind: Kind::String,
                        },
                    );
                }

                cursor.paint_rest(Kind::String);
            }
        }
    } else if matches!(first, '@' | '!') {
        named(cursor, 1, Kind::Keyword);
    } else if matches!(first, '{' | '}' | ';') {
        if first != ';' {
            nest(frames, base, first == '{');
        }

        *is_in_a_value = false;
        cursor.paint_next(1, Kind::Operator);
    } else if cursor.starts_with("url(") {
        cursor.paint_next(3, Kind::Function);
        cursor.paint_next(1, Kind::Operator);

        if let Some(end) = cursor.rest().find(')') {
            cursor.paint_next(end, Kind::String);
        }
    } else if !*is_in_a_value
        && !declares_a_variable(cursor.rest())
        && (frames.len() == base || opens_a_block(cursor.rest()))
    {
        selector(first, cursor);
    } else {
        declaration(first, cursor, is_in_a_value);
    }
}

fn selector(first: char, cursor: &mut Cursor<'_>) {
    match first {
        '.' => named(cursor, 1, Kind::Type),
        '#' if cursor.ahead(1) != Some(b'{') => named(cursor, 1, Kind::Constant),

        ':' => {
            let colons = 1 + usize::from(cursor.ahead(1) == Some(b':'));

            named(cursor, colons, Kind::Attribute);
        }

        '[' => {
            let end = cursor
                .rest()
                .find(']')
                .map_or(cursor.rest().len(), |end| end + 1);

            cursor.paint_next(end, Kind::Attribute);
        }

        '&' | '*' => cursor.paint_next(1, Kind::Keyword),
        '$' => named(cursor, 1, Kind::Constant),

        digit if digit.is_ascii_digit() => {
            number(cursor);
            cursor.eats("%");
        }

        letter if is_of_a_name(letter) => named(cursor, 0, Kind::Keyword),
        other => cursor.paint_next(other.len_utf8(), Kind::Operator),
    }
}

fn declaration(first: char, cursor: &mut Cursor<'_>, is_in_a_value: &mut bool) {
    let after = |by: usize| cursor.rest().chars().nth(by).unwrap_or(' ');
    let is_a_number = first.is_ascii_digit()
        || first == '.' && after(1).is_ascii_digit()
        || matches!(first, '-' | '+') && (after(1).is_ascii_digit() || after(1) == '.');
    let from = cursor.at;

    if first == '#' && after(1).is_ascii_hexdigit() {
        named(cursor, 1, Kind::Constant);
    } else if is_a_number {
        cursor.at += 1;
        cursor.skip_while(|letter| letter.is_ascii_digit() || letter == '.');
        cursor.skip_while(|letter| letter.is_alphabetic() || letter == '%');
        cursor.paint(from, Kind::Number);
    } else if is_of_a_name(first) || first == '$' {
        cursor.at += first.len_utf8();
        cursor.skip_while(is_of_a_name);

        let is_a_variable = first == '$' || cursor.line[from..].starts_with("--");
        let next = cursor.next_shown();

        let kind = if next == Some(b':') && !*is_in_a_value {
            *is_in_a_value = true;
            Some(Kind::Key)
        } else if is_a_variable {
            Some(Kind::Constant)
        } else {
            (next == Some(b'(')).then_some(Kind::Function)
        };

        if let Some(kind) = kind {
            cursor.paint(from, kind);
        }
    } else {
        cursor.paint_next(first.len_utf8(), Kind::Operator);
    }
}
