use crate::{
    code,
    cursor::{Cursor, is_of_a_word},
    language::Language,
    rules,
    scan::{Frame, Kind, push, within},
};

pub(crate) fn scan(
    language: Language,
    cursor: &mut Cursor<'_>,
    frames: &mut Vec<Frame>,
    base: usize,
) {
    while !cursor.is_far_enough() {
        let inside = frames
            .iter()
            .enumerate()
            .skip(base)
            .find_map(|(at, frame)| match frame {
                Frame::Inside(inner) => Some((at, *inner)),
                _ => None,
            });

        if let Some((at, inner)) = inside {
            within_the_markup(inner, cursor, frames, at);
            continue;
        }

        match frames.get(base..).and_then(<[Frame]>::last) {
            Some(Frame::Until { .. }) => code::until(cursor, frames),
            Some(&Frame::Tag { holds }) => tag(language, holds, cursor, frames),
            _ => text(language, cursor, frames),
        }
    }
}

fn within_the_markup(inner: Language, cursor: &mut Cursor<'_>, frames: &mut Vec<Frame>, at: usize) {
    if inner == Language::Php {
        code::scan(rules::of(inner), cursor, frames, at + 1);

        if cursor.starts_with("?>") {
            frames.truncate(at);
            cursor.paint_next(2, Kind::Attribute);
        }

        return;
    }

    let closer: &[u8] = if inner == Language::Css {
        b"</style"
    } else {
        b"</script"
    };
    let found = cursor
        .rest()
        .as_bytes()
        .windows(closer.len())
        .position(|window| window.eq_ignore_ascii_case(closer));
    let end = found.map_or(cursor.line.len(), |found| cursor.at + found);

    let mut narrowed = cursor.narrowed(end);

    within(inner, &mut narrowed, frames, at + 1);
    cursor.at = narrowed.at;

    if found.is_some() && cursor.at == end {
        frames.truncate(at);
    }
}

fn opens_php(language: Language, cursor: &mut Cursor<'_>, frames: &mut Vec<Frame>) -> bool {
    let length = ["<?php", "<?="]
        .iter()
        .find(|opening| cursor.starts_with(opening))
        .map(|opening| opening.len());
    let Some(length) = length.filter(|_| language != Language::Xml) else {
        return false;
    };

    cursor.paint_next(length, Kind::Attribute);
    push(frames, Frame::Inside(Language::Php));
    true
}

fn until(
    cursor: &mut Cursor<'_>,
    frames: &mut Vec<Frame>,
    (opening, end): (&str, &str),
    kind: Kind,
) -> bool {
    let is_there = cursor.starts_with(opening);

    if is_there {
        push(
            frames,
            Frame::Until {
                end: end.into(),
                kind,
            },
        );
        cursor.paint_next(opening.len(), kind);
    }

    is_there
}

fn is_of_a_name(letter: char) -> bool {
    is_of_a_word(letter) || matches!(letter, '-' | ':' | '.')
}

fn text(language: Language, cursor: &mut Cursor<'_>, frames: &mut Vec<Frame>) {
    if until(cursor, frames, ("<!--", "-->"), Kind::Comment)
        || until(cursor, frames, ("<![CDATA[", "]]>"), Kind::String)
        || opens_php(language, cursor, frames)
        || until(cursor, frames, ("<!", ">"), Kind::Attribute)
        || until(cursor, frames, ("<?", ">"), Kind::Attribute)
    {
        return;
    }

    let from = cursor.at;

    match cursor.byte() {
        Some(b'<') => {
            let closes = cursor.ahead(1) == Some(b'/');
            let skipped = 1 + usize::from(closes);
            let is_a_tag = cursor.rest()[skipped..].starts_with(char::is_alphabetic);

            cursor.at += skipped;

            if !is_a_tag {
                return;
            }

            let name = cursor.skip_while(is_of_a_name);
            let holds = [("script", Language::JavaScript), ("style", Language::Css)]
                .into_iter()
                .find(|(holding, _)| !closes && name.eq_ignore_ascii_case(holding))
                .map(|(_, language)| language);

            cursor.paint(from, Kind::Keyword);
            push(frames, Frame::Tag { holds });
        }

        Some(b'&') => {
            cursor.at += 1;
            cursor.skip_while(|letter| letter.is_alphanumeric() || letter == '#');

            if cursor.eats(";") {
                cursor.paint(from, Kind::Escape);
            }
        }

        _ => {
            cursor.skip_letter();
            cursor.skip_while(|letter| !matches!(letter, '<' | '&'));
        }
    }
}

fn tag(
    language: Language,
    holds: Option<Language>,
    cursor: &mut Cursor<'_>,
    frames: &mut Vec<Frame>,
) {
    if cursor.skip_blanks() || opens_php(language, cursor, frames) {
        return;
    }

    if cursor.starts_with("/>") {
        frames.pop();
        cursor.paint_next(2, Kind::Keyword);
    } else if cursor.byte() == Some(b'>') {
        frames.pop();
        cursor.paint_next(1, Kind::Keyword);

        if let Some(inner) = holds {
            push(frames, Frame::Inside(inner));
        }
    } else if until(cursor, frames, ("\"", "\""), Kind::String)
        || until(cursor, frames, ("'", "'"), Kind::String)
    {
    } else if cursor.byte() == Some(b'=') {
        cursor.paint_next(1, Kind::Operator);
        cursor.skip_blanks();

        if !matches!(cursor.byte(), Some(b'"' | b'\'')) {
            let from = cursor.at;

            cursor.skip_while(|letter| !letter.is_whitespace() && letter != '>');
            cursor.paint(from, Kind::String);
        }
    } else {
        let from = cursor.at;
        let name = cursor.skip_while(|letter| {
            !letter.is_whitespace() && !matches!(letter, '=' | '/' | '>' | '"' | '\'' | '<')
        });

        if name.is_empty() {
            cursor.skip_letter();
        } else {
            cursor.paint(from, Kind::Attribute);
        }
    }
}
