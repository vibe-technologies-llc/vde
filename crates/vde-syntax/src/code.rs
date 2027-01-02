use crate::{
    cursor::{Cursor, Run, Word, begins_a_word, is_of_a_word},
    language::Language,
    rules::{Quote, Rules},
    scan::{Frame, Kind, push},
    specials::{Regexes, special},
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Line {
    pub after_value: bool,
    pub continues: bool,
    pub queued: Vec<Frame>,
    pub regexes: Option<Regexes>,
    names_a_function: bool,
    string_from: Option<usize>,
}

pub(crate) fn scan(rules: &Rules, cursor: &mut Cursor<'_>, frames: &mut Vec<Frame>, base: usize) {
    let mut line = std::mem::take(&mut cursor.carried.line);

    while !cursor.is_far_enough() {
        match frames.get(base..).and_then(<[Frame]>::last) {
            Some(Frame::Comment { .. }) => comment(rules, cursor, frames),

            Some(&Frame::Quoted {
                quote,
                is_raw,
                has_holes,
            }) => {
                let quote = &rules.quotes[usize::from(quote)];

                quoted(rules, quote, (is_raw, has_holes), cursor, frames, &mut line);
            }

            Some(Frame::Until { .. }) => until(cursor, frames),
            Some(Frame::ClosedByALine { .. }) => closed_by_a_line(cursor, frames),

            Some(Frame::Continued { kind }) => {
                line.continues = cursor.rest().ends_with('\\');

                match *kind {
                    Some(kind) => cursor.paint_rest(kind),

                    None => {
                        frames.pop();
                    }
                }
            }

            _ => {
                let is_php_over = rules.language == Language::Php && cursor.starts_with("?>");

                if is_php_over {
                    return;
                }

                code(rules, cursor, frames, base, &mut line);
            }
        }
    }

    if cursor.is_at_the_end_of_the_line() {
        ends(rules, frames, base, line);
    } else {
        cursor.carried.line = Line {
            regexes: None,
            string_from: None,
            ..line
        };
    }
}

fn ends(rules: &Rules, frames: &mut Vec<Frame>, base: usize, line: Line) {
    let broken = frames
        .iter()
        .enumerate()
        .skip(base)
        .find(|(_, frame)| match frame {
            Frame::Quoted { quote, .. } => !rules.quotes[usize::from(*quote)].runs_on,
            Frame::Continued { .. } => true,
            _ => false,
        })
        .map(|(at, _)| at);

    if let Some(at) = broken
        && !line.continues
    {
        frames.truncate(at);
    }

    for frame in line.queued.into_iter().rev() {
        push(frames, frame);
    }
}

fn comment(rules: &Rules, cursor: &mut Cursor<'_>, frames: &mut Vec<Frame>) {
    let from = cursor.at;
    let (open, close) = rules.block_comment.unwrap_or(("/*", "*/"));

    while !cursor.is_done() {
        let Some(Frame::Comment { depth }) = frames.last_mut() else {
            break;
        };

        if cursor.eats(close) {
            *depth -= 1;

            if *depth == 0 {
                frames.pop();
                break;
            }
        } else if rules.comments_nest && cursor.eats(open) {
            *depth += 1;
        } else {
            cursor.skip_letter();
        }
    }

    cursor.paint(from, Kind::Comment);
}

pub(crate) fn until(cursor: &mut Cursor<'_>, frames: &mut Vec<Frame>) {
    let Some(Frame::Until { end, kind }) = frames.last() else {
        return;
    };
    let kind = *kind;

    match cursor.rest().find(&**end) {
        Some(found) => {
            let length = found + end.len();

            frames.pop();
            cursor.paint_next(length, kind);
        }

        None => cursor.paint_onward(kind),
    }
}

pub(crate) fn closed_by_a_line(cursor: &mut Cursor<'_>, frames: &mut Vec<Frame>) {
    let Some(Frame::ClosedByALine {
        end,
        kind,
        may_be_indented,
        has_holes,
    }) = frames.last()
    else {
        return;
    };

    let (kind, has_holes) = (*kind, *has_holes);
    let begins = if *may_be_indented {
        cursor.rest().trim_start()
    } else {
        cursor.rest()
    };
    let is_closing = cursor.at == 0
        && begins
            .strip_prefix(&**end)
            .is_some_and(|after| !end.ends_with(is_of_a_word) || !after.starts_with(is_of_a_word));

    if is_closing {
        let length = cursor.rest().len() - begins.len() + end.len();

        frames.pop();
        cursor.paint_next(length, kind);
        return;
    }

    if !has_holes {
        cursor.run(Run::Rest(Some(kind)));
        return;
    }

    let mut from = cursor.at;

    while !cursor.is_far_enough() {
        if cursor.byte() == Some(b'\\') {
            cursor.paint(from, kind);
            from = cursor.at;
            cursor.at += 1;
            cursor.skip_letter();
            cursor.paint(from, Kind::Escape);
            from = cursor.at;
        } else if cursor.byte() == Some(b'$') {
            cursor.paint(from, kind);
            variable_that_may_go_on(cursor);
            from = cursor.at;
        } else {
            cursor.skip_letter();
        }
    }

    cursor.paint(from, kind);
}

pub(crate) fn variable_that_may_go_on(cursor: &mut Cursor<'_>) {
    let after = &cursor.rest()[1..];

    if after.starts_with('{') {
        cursor.paint_next(2, Kind::Constant);
        cursor.run(Run::ClosedBy {
            mark: b'}',
            kind: Kind::Constant,
        });
    } else if cursor.is_cut() && Word::Name.length_in(after) == after.len() && !after.is_empty() {
        cursor.paint_next(1, Kind::Constant);
        cursor.run(Run::Word {
            of: Word::Name,
            kind: Some(Kind::Constant),
        });
    } else {
        variable(cursor);
    }
}

pub(crate) fn variable(cursor: &mut Cursor<'_>) {
    let from = cursor.at;

    cursor.at += 1;

    if cursor.eats("{") {
        cursor.skip_while(|letter| letter != '}');
        cursor.eats("}");
    } else if cursor.skip_while(is_of_a_word).is_empty()
        && cursor.byte().is_some_and(|byte| b"?#!@*$-".contains(&byte))
    {
        cursor.at += 1;
    }

    let kind = if cursor.at == from + 1 {
        Kind::Operator
    } else {
        Kind::Constant
    };

    cursor.paint(from, kind);
}

fn quoted(
    rules: &Rules,
    quote: &Quote,
    (is_raw, has_holes): (bool, bool),
    cursor: &mut Cursor<'_>,
    frames: &mut Vec<Frame>,
    line: &mut Line,
) {
    let mut from = cursor.at;
    let escape = quote.escape.filter(|_| !is_raw);
    let opener = quote.holes.opened_by.filter(|_| has_holes);

    while !cursor.is_done() {
        let rest = cursor.rest();
        let opens_a_hole = opener
            .filter(|opener| rest.starts_with(opener))
            .or_else(|| {
                (rules.language == Language::PowerShell && has_holes && rest.starts_with("$("))
                    .then_some("$(")
            });

        if let Some(opener) = opens_a_hole {
            cursor.paint(from, Kind::String);

            if opener == "{" && rest.starts_with("{{") {
                cursor.paint_next(2, Kind::Escape);
                from = cursor.at;
                continue;
            }

            let (opened, closed) = if opener.ends_with('(') {
                (b'(', b')')
            } else {
                (b'{', b'}')
            };

            cursor.paint_next(opener.len(), Kind::Escape);
            push(
                frames,
                Frame::Hole {
                    opener: opened,
                    closer: closed,
                    depth: 1,
                },
            );
            line.after_value = false;
            return;
        }

        if escape.is_some_and(|mark| rest.starts_with(mark)) {
            cursor.paint(from, Kind::String);

            let escaped = cursor.at;

            cursor.skip_letter();
            line.continues = cursor.is_done();
            cursor.skip_letter();
            cursor.paint(escaped, Kind::Escape);
            from = cursor.at;
            continue;
        }

        if quote.close == "''"
            && rest.starts_with("''")
            && matches!(rest.as_bytes().get(2), Some(b'\'' | b'$' | b'\\'))
        {
            cursor.paint(from, Kind::String);
            cursor.paint_next(3, Kind::Escape);
            from = cursor.at;
            continue;
        }

        if let Some(after) = rest.strip_prefix(quote.close) {
            if quote.doubles && after.starts_with(quote.close) {
                cursor.paint(from, Kind::String);
                cursor.paint_next(2 * quote.close.len(), Kind::Escape);
                from = cursor.at;
                continue;
            }

            cursor.at += quote.close.len();
            cursor.paint(from, Kind::String);
            frames.pop();

            let string_from = line.string_from.take();

            if rules.language == Language::Json
                && cursor.next_shown() == Some(b':')
                && let Some(string_from) = string_from
            {
                cursor.repaint(string_from, Kind::Key);
            }

            line.after_value = true;
            return;
        }

        let is_a_name = has_holes
            && quote.holes.has_names
            && rest
                .strip_prefix('$')
                .is_some_and(|after| after.starts_with(begins_a_word));

        if is_a_name {
            cursor.paint(from, Kind::String);
            variable(cursor);
            from = cursor.at;
            continue;
        }

        cursor.skip_letter();
    }

    cursor.paint(from, Kind::String);
}

pub(crate) fn number(cursor: &mut Cursor<'_>) {
    let from = cursor.at;
    let is_hex = cursor.starts_with("0x") || cursor.starts_with("0X");

    cursor.at += 1;

    while let Some(byte) = cursor.byte() {
        if byte.is_ascii_alphanumeric() || byte == b'_' {
            let is_an_exponent = byte.to_ascii_lowercase() == if is_hex { b'p' } else { b'e' };

            cursor.at += 1;

            if is_an_exponent && matches!(cursor.byte(), Some(b'+' | b'-')) {
                cursor.at += 1;
            }
        } else if byte == b'.' {
            let goes_on = cursor.ahead(1).is_none_or(|next| {
                next.is_ascii_digit()
                    || !(next == b'.' || next == b'_' || next.is_ascii_alphabetic())
            });

            if !goes_on {
                break;
            }

            cursor.at += 1;
        } else if byte == b'\'' && cursor.ahead(1).is_some_and(|next| next.is_ascii_hexdigit()) {
            cursor.at += 1;
        } else {
            break;
        }
    }

    cursor.paint(from, Kind::Number);
}

pub(crate) fn line_comment(
    rules: &Rules,
    cursor: &mut Cursor<'_>,
    frames: &mut Vec<Frame>,
    line: &mut Line,
) {
    if rules.language == Language::Php
        && let Some(end) = cursor.rest().find("?>")
    {
        cursor.paint_next(end, Kind::Comment);
        return;
    }

    let goes_on =
        matches!(rules.language, Language::C | Language::Cpp) && cursor.rest().ends_with('\\');

    cursor.paint_rest(Kind::Comment);

    if goes_on {
        line.continues = true;
        push(
            frames,
            Frame::Continued {
                kind: Some(Kind::Comment),
            },
        );
    }
}

fn code(
    rules: &Rules,
    cursor: &mut Cursor<'_>,
    frames: &mut Vec<Frame>,
    base: usize,
    line: &mut Line,
) {
    let from = cursor.at;
    let Some(first) = cursor.rest().chars().next() else {
        return;
    };

    if first.is_whitespace() {
        cursor.skip_blanks();
        return;
    }

    if special(rules, cursor, frames, line) {
        return;
    }

    if rules
        .line_comments
        .iter()
        .any(|marker| cursor.starts_with(marker))
    {
        line_comment(rules, cursor, frames, line);
        return;
    }

    if let Some((open, _)) = rules.block_comment
        && cursor.starts_with(open)
    {
        push(frames, Frame::Comment { depth: 1 });
        cursor.paint_next(open.len(), Kind::Comment);
        return;
    }

    let quote = rules
        .quotes
        .iter()
        .enumerate()
        .find(|(_, quote)| cursor.starts_with(quote.open));

    if let Some((at, quote)) = quote {
        push(
            frames,
            Frame::Quoted {
                quote: at as u8,
                is_raw: false,
                has_holes: quote.holes.opened_by.is_some(),
            },
        );
        line.string_from = Some(from);
        cursor.paint_next(quote.open.len(), Kind::String);
        return;
    }

    let is_a_fraction = first == '.'
        && cursor.before() != Some(b'.')
        && cursor.ahead(1).is_some_and(|next| next.is_ascii_digit());

    if first.is_ascii_digit() || is_a_fraction && !line.after_value {
        number(cursor);
        line.after_value = true;
        return;
    }

    let is_of_this_language =
        rules.word_extra.contains(&first) && !matches!(first, '-' | '\'' | '.');

    if begins_a_word(first) || is_of_this_language {
        word(rules, cursor, line);
        return;
    }

    if frames.len() > base
        && let Some(Frame::Hole {
            opener,
            closer,
            depth,
        }) = frames.last_mut()
    {
        if cursor.byte() == Some(*opener) {
            *depth += 1;
        } else if cursor.byte() == Some(*closer) {
            *depth -= 1;

            if *depth == 0 {
                frames.pop();
                cursor.paint_next(1, Kind::Escape);
                return;
            }
        }
    }

    line.after_value = matches!(first, ')' | ']' | '}');
    cursor.paint_next(first.len_utf8(), Kind::Operator);
}

fn word(rules: &Rules, cursor: &mut Cursor<'_>, line: &mut Line) {
    let from = cursor.at;
    let word =
        cursor.skip_while(|letter| is_of_a_word(letter) || rules.word_extra.contains(&letter));
    let lowered;

    let folded = if rules.ignores_case {
        lowered = word.to_ascii_lowercase();
        lowered.as_str()
    } else {
        word
    };
    let is_among = |words: &[&str]| words.binary_search(&folded).is_ok();
    let is_a_keyword = is_among(rules.keywords);

    line.after_value = !is_a_keyword;

    let is_named_here = std::mem::replace(
        &mut line.names_a_function,
        is_a_keyword && matches!(folded, "fn" | "fun" | "func" | "function" | "def" | "sub"),
    );

    if !cursor.is_coloured() {
        return;
    }

    let next = cursor.next_shown();
    let kind = if is_a_keyword {
        Some(Kind::Keyword)
    } else if is_named_here {
        Some(Kind::Function)
    } else if is_among(rules.types) {
        Some(Kind::Type)
    } else if is_among(rules.constants) {
        Some(Kind::Constant)
    } else if rules.language == Language::Rust
        && cursor.byte() == Some(b'!')
        && cursor.ahead(1) != Some(b'=')
    {
        cursor.at += 1;
        Some(Kind::Attribute)
    } else if next == Some(b'(') {
        Some(Kind::Function)
    } else if rules.capitals_are_types && word.starts_with(char::is_uppercase) {
        if word.len() > 1 && !word.contains(char::is_lowercase) {
            Some(Kind::Constant)
        } else {
            Some(Kind::Type)
        }
    } else if rules.language == Language::Nix && next == Some(b'=') {
        Some(Kind::Key)
    } else {
        None
    };

    if let Some(kind) = kind {
        cursor.paint(from, kind);
    }
}
