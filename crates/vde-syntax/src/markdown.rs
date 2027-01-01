use crate::{
    code,
    cursor::{Cursor, is_of_a_word},
    language::Language,
    scan::{Frame, Kind, push, within},
};

#[derive(Default)]
struct Searched {
    closers: Option<Vec<usize>>,
    unclosed: Vec<(char, usize)>,
}

impl Searched {
    fn end_of_the_bracket(&mut self, line: &str, at: usize) -> Option<usize> {
        let closers = self.closers.get_or_insert_with(|| closers_of(line));

        closers
            .get(at)
            .filter(|closer| **closer > at)
            .map(|closer| closer + 1)
    }
}

pub(crate) fn scan(cursor: &mut Cursor<'_>, frames: &mut Vec<Frame>, base: usize) {
    if let Some(&Frame::Fence { mark, length }) = frames.get(base) {
        fenced(cursor, frames, base, (mark, length));
        return;
    }

    let is_within_a_comment = frames.len() > base;

    if !is_within_a_comment && !cursor.is_resumed() && block(cursor, frames) {
        return;
    }

    let mut searched = Searched::default();

    while !cursor.is_far_enough() {
        if frames.len() > base {
            code::until(cursor, frames);
        } else {
            inline(cursor, frames, &mut searched);
        }
    }
}

fn fenced(
    cursor: &mut Cursor<'_>,
    frames: &mut Vec<Frame>,
    base: usize,
    (mark, length): (u8, usize),
) {
    let written = cursor.rest().trim();
    let closes =
        !cursor.is_resumed() && written.len() >= length && written.bytes().all(|byte| byte == mark);

    if closes {
        frames.truncate(base);
        cursor.paint_rest(Kind::Attribute);
        return;
    }

    match frames.get(base + 1) {
        Some(&Frame::Inside(language)) => within(language, cursor, frames, base + 2),
        _ => cursor.paint_rest(Kind::String),
    }
}

fn opens_a_fence(cursor: &mut Cursor<'_>, frames: &mut Vec<Frame>) -> bool {
    let rest = cursor.rest();
    let Some(mark) = rest
        .bytes()
        .next()
        .filter(|mark| matches!(mark, b'`' | b'~'))
    else {
        return false;
    };

    let length = rest.bytes().take_while(|byte| *byte == mark).count();
    let said = rest[length..].trim();

    if length < 3 || mark == b'`' && said.contains('`') {
        return false;
    }

    push(frames, Frame::Fence { mark, length });

    if let Some(language) = Language::of_a_fence(said).filter(|said| *said != Language::Markdown) {
        push(frames, Frame::Inside(language));
    }

    cursor.paint_rest(Kind::Attribute);
    true
}

fn block(cursor: &mut Cursor<'_>, frames: &mut Vec<Frame>) -> bool {
    cursor.skip_blanks();

    if opens_a_fence(cursor, frames) {
        return true;
    }

    let rest = cursor.rest();
    let level = rest.len() - rest.trim_start_matches('#').len();

    let is_a_heading =
        (1..=6).contains(&level) && rest[level..].chars().next().is_none_or(char::is_whitespace);
    let written = rest.trim_end();
    let is_an_underline = !written.is_empty() && written.chars().all(|letter| letter == '=');

    if is_a_heading || is_an_underline {
        cursor.paint_rest(Kind::Heading);
        return true;
    }

    let is_a_break = ['*', '_', '-'].into_iter().any(|mark| {
        let mut marks = written.chars().filter(|letter| !letter.is_whitespace());

        marks.clone().count() > 2 && marks.all(|letter| letter == mark)
    });

    if is_a_break {
        cursor.paint_rest(Kind::Operator);
        return true;
    }

    while cursor.byte() == Some(b'>') {
        cursor.paint_next(1, Kind::Comment);
        cursor.skip_blanks();
    }

    let rest = cursor.rest();
    let digits = rest.len()
        - rest
            .trim_start_matches(|letter: char| letter.is_ascii_digit())
            .len();

    let marker = if rest.starts_with(['-', '*', '+']) {
        1
    } else if digits > 0 && rest[digits..].starts_with(['.', ')']) {
        digits + 1
    } else {
        0
    };

    if marker > 0
        && rest[marker..]
            .chars()
            .next()
            .is_none_or(char::is_whitespace)
    {
        cursor.paint_next(marker, Kind::Keyword);
        cursor.skip_blanks();

        if ["[ ] ", "[x] ", "[X] "]
            .iter()
            .any(|task| cursor.starts_with(task))
        {
            cursor.paint_next(3, Kind::Constant);
        }
    }

    false
}

fn closers_of(line: &str) -> Vec<usize> {
    let mut closers = vec![0; line.len()];
    let (mut squares, mut rounds) = (Vec::new(), Vec::new());
    let mut is_escaped = false;

    for (at, byte) in line.bytes().enumerate() {
        if std::mem::take(&mut is_escaped) {
            continue;
        }

        let opener = match byte {
            b'\\' => {
                is_escaped = true;
                None
            }

            b'[' => {
                squares.push(at);
                None
            }

            b'(' => {
                rounds.push(at);
                None
            }

            b']' => squares.pop(),
            b')' => rounds.pop(),
            _ => None,
        };

        if let Some(opener) = opener {
            closers[opener] = at;
        }
    }

    closers
}

fn link(cursor: &mut Cursor<'_>, searched: &mut Searched) -> bool {
    let line = cursor.line;
    let opener = cursor.at + usize::from(cursor.byte() == Some(b'!'));

    if !line[opener..].starts_with('[') {
        return false;
    }

    let Some(text) = searched.end_of_the_bracket(line, opener) else {
        return false;
    };

    let target = match line.as_bytes().get(text) {
        Some(b'(') => searched
            .end_of_the_bracket(line, text)
            .map(|end| (end, Kind::String)),

        Some(b'[') => searched
            .end_of_the_bracket(line, text)
            .map(|end| (end, Kind::Link)),

        Some(b':') if cursor.is_first_of_the_line() => Some((line.len(), Kind::String)),
        _ => None,
    };
    let Some((end, kind)) = target else {
        return false;
    };

    cursor.paint_next(text - cursor.at, Kind::Link);
    cursor.paint_next(end - text, kind);
    true
}

fn emphasis(cursor: &mut Cursor<'_>, searched: &mut Searched) -> bool {
    let rest = cursor.rest();
    let Some(mark) = rest.chars().next().filter(|mark| matches!(mark, '*' | '_')) else {
        return false;
    };

    let length = if rest[1..].starts_with(mark) { 2 } else { 1 };
    let marks = &rest[..length];
    let inner = &rest[length..];
    let may_open = !inner.starts_with(char::is_whitespace)
        && !(mark == '_' && cursor.line[..cursor.at].ends_with(is_of_a_word));

    if !may_open || searched.unclosed.contains(&(mark, length)) {
        cursor.at += length;
        return true;
    }

    let closes = inner.match_indices(marks).find(|(at, _)| {
        *at > 0
            && !inner[..*at].ends_with(char::is_whitespace)
            && !(mark == '_' && inner[at + length..].starts_with(is_of_a_word))
    });

    match closes {
        Some((at, _)) => cursor.paint_next(at + 2 * length, Kind::Emphasis),

        None => {
            searched.unclosed.push((mark, length));
            cursor.at += length;
        }
    }

    true
}

fn inline(cursor: &mut Cursor<'_>, frames: &mut Vec<Frame>, searched: &mut Searched) {
    let rest = cursor.rest();

    if rest.starts_with('\\') && rest[1..].starts_with(|letter: char| letter.is_ascii_punctuation())
    {
        cursor.paint_next(2, Kind::Escape);
    } else if rest.starts_with('`') {
        let length = rest.len() - rest.trim_start_matches('`').len();
        let closes = rest[length..]
            .match_indices(&rest[..length])
            .find(|(at, found)| {
                let around = &rest[length..];

                !around[..*at].ends_with('`') && !around[at + found.len()..].starts_with('`')
            });

        match closes {
            Some((at, _)) => cursor.paint_next(at + 2 * length, Kind::String),
            None => cursor.at += length,
        }
    } else if rest.starts_with("<!--") {
        push(
            frames,
            Frame::Until {
                end: "-->".into(),
                kind: Kind::Comment,
            },
        );
        cursor.paint_next(4, Kind::Comment);
    } else if rest.starts_with("<http") || rest.starts_with("<mailto:") {
        match rest.find('>') {
            Some(end) => cursor.paint_next(end + 1, Kind::Link),
            None => cursor.at += 1,
        }
    } else if (rest.starts_with("http://") || rest.starts_with("https://"))
        && !cursor.line[..cursor.at].ends_with(is_of_a_word)
    {
        let end = rest
            .find(|letter: char| letter.is_whitespace() || matches!(letter, ')' | '>' | ']'))
            .unwrap_or(rest.len());

        cursor.paint_next(end, Kind::Link);
    } else if rest.starts_with('|') {
        cursor.paint_next(1, Kind::Operator);
    } else if !link(cursor, searched) && !emphasis(cursor, searched) {
        cursor.skip_letter();
    }
}
