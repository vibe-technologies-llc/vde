use crate::{
    code::{Line, number},
    cursor::{Cursor, begins_a_word, is_of_a_word},
    language::Language,
    rules::Rules,
    scan::{Frame, Kind, push},
    shell::heredoc_end,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Regexes {
    from: usize,
    closers: Vec<usize>,
}

impl Regexes {
    fn of(line: &str, from: usize) -> Self {
        let bytes = &line.as_bytes()[from..];
        let nowhere = bytes.len();

        let mut closers = vec![nowhere; nowhere + 2];
        let (mut in_a_class, mut in_a_class_after) = (nowhere, nowhere);

        for (at, byte) in bytes.iter().enumerate().rev() {
            let (outside, within) = match byte {
                b'\\' => (closers[at + 2], in_a_class_after),
                b'[' => (in_a_class, in_a_class),
                b']' => (closers[at + 1], closers[at + 1]),
                b'/' => (at, in_a_class),
                _ => (closers[at + 1], in_a_class),
            };

            closers[at] = outside;
            (in_a_class, in_a_class_after) = (within, in_a_class);
        }

        Self { from, closers }
    }

    fn closer_of(&self, opener: usize) -> Option<usize> {
        let begins = opener + 1 - self.from;
        let nowhere = self.closers.len() - 2;

        self.closers
            .get(begins)
            .filter(|closer| (begins + 1..nowhere).contains(*closer))
            .map(|closer| self.from + closer)
    }
}

pub(crate) fn special(
    rules: &Rules,
    cursor: &mut Cursor<'_>,
    frames: &mut Vec<Frame>,
    line: &mut Line,
) -> bool {
    match rules.language {
        Language::C => directive(cursor),
        Language::Cpp => directive(cursor) || raw_of_cpp(cursor, frames),
        Language::Glsl | Language::Hlsl | Language::Slang => directive(cursor),
        Language::Java | Language::Kotlin | Language::Wgsl => annotation(cursor),
        Language::CSharp => csharp(cursor, frames),
        Language::Swift => swift(cursor, frames),
        Language::Zig => zig(cursor),
        Language::Rust => rust(cursor, frames, line),
        Language::Python => python(cursor, frames, line),
        Language::JavaScript | Language::TypeScript => annotation(cursor) || regex(cursor, line),
        Language::Ruby => ruby(cursor, frames, line),
        Language::Perl => perl(cursor, frames, line),
        Language::Php => php(cursor, line),
        Language::Lua => lua(cursor, frames),
        Language::Sql => dollar_quoted(cursor, frames),
        Language::Haskell => haskell(cursor, line),
        Language::Nix => nix_path(cursor, line),
        Language::CMake => cmake(cursor, frames, line),
        Language::PowerShell => powershell(cursor, frames, line),
        Language::Assembly => assembly(cursor),
        _ => false,
    }
}

fn begins_here(cursor: &Cursor<'_>) -> bool {
    !cursor.line[..cursor.at].ends_with(is_of_a_word)
}

fn named(cursor: &mut Cursor<'_>, skipped: usize, kind: Kind) {
    let from = cursor.at;

    cursor.at += skipped;
    cursor.skip_while(|letter| is_of_a_word(letter) || letter == '.');
    cursor.paint(from, kind);
}

fn until(
    cursor: &mut Cursor<'_>,
    frames: &mut Vec<Frame>,
    opened_by: usize,
    end: String,
    kind: Kind,
) {
    push(
        frames,
        Frame::Until {
            end: end.into(),
            kind,
        },
    );
    cursor.paint_next(opened_by, kind);
}

fn annotation(cursor: &mut Cursor<'_>) -> bool {
    let is_one = cursor.byte() == Some(b'@') && cursor.rest()[1..].starts_with(begins_a_word);

    if is_one {
        named(cursor, 1, Kind::Attribute);
    }

    is_one
}

fn directive(cursor: &mut Cursor<'_>) -> bool {
    if cursor.byte() != Some(b'#') || !cursor.is_first_of_the_line() {
        return false;
    }

    let from = cursor.at;

    cursor.at += 1;
    cursor.skip_blanks();

    let name = cursor.skip_while(is_of_a_word);

    cursor.paint(from, Kind::Attribute);

    if matches!(name, "include" | "include_next" | "import" | "embed") {
        cursor.skip_blanks();

        if let Some(end) = cursor.rest().find('>')
            && cursor.byte() == Some(b'<')
        {
            cursor.paint_next(end + 1, Kind::String);
        }
    }

    true
}

fn raw_of_cpp(cursor: &mut Cursor<'_>, frames: &mut Vec<Frame>) -> bool {
    const LONGEST_MARK: usize = 16;

    if !begins_here(cursor) {
        return false;
    }

    let opened = ["R\"", "LR\"", "uR\"", "UR\"", "u8R\""]
        .iter()
        .find_map(|prefix| Some((prefix.len(), cursor.rest().strip_prefix(prefix)?)));
    let Some((prefix, after)) = opened else {
        return false;
    };
    let Some(mark) = after.find('(').filter(|mark| *mark <= LONGEST_MARK) else {
        return false;
    };
    let end = format!("){}\"", &after[..mark]);

    until(cursor, frames, prefix + mark + 1, end, Kind::String);
    true
}

fn csharp(cursor: &mut Cursor<'_>, frames: &mut Vec<Frame>) -> bool {
    if directive(cursor) {
        return true;
    }

    let dollars = cursor.rest().len() - cursor.rest().trim_start_matches('$').len();
    let after = &cursor.rest()[dollars..];
    let quotes = after.len() - after.trim_start_matches('"').len();

    if quotes >= 3 {
        until(
            cursor,
            frames,
            dollars + quotes,
            "\"".repeat(quotes),
            Kind::String,
        );
        return true;
    }

    let is_an_attribute = cursor.byte() == Some(b'[')
        && cursor.is_first_of_the_line()
        && cursor.rest()[1..].starts_with(char::is_uppercase);

    if is_an_attribute {
        cursor.paint_next(1, Kind::Operator);
        named(cursor, 0, Kind::Attribute);
    }

    is_an_attribute
}

fn swift(cursor: &mut Cursor<'_>, frames: &mut Vec<Frame>) -> bool {
    let hashes = cursor.rest().len() - cursor.rest().trim_start_matches('#').len();

    if hashes > 0 && cursor.rest()[hashes..].starts_with('"') {
        let end = format!("\"{}", "#".repeat(hashes));

        until(cursor, frames, hashes + 1, end, Kind::String);
        return true;
    }

    if hashes == 1 && cursor.rest()[1..].starts_with(begins_a_word) {
        named(cursor, 1, Kind::Attribute);
        return true;
    }

    annotation(cursor)
}

fn zig(cursor: &mut Cursor<'_>) -> bool {
    if cursor.starts_with("\\\\") {
        cursor.paint_rest(Kind::String);
        return true;
    }

    let is_built_in = cursor.byte() == Some(b'@') && cursor.rest()[1..].starts_with(begins_a_word);

    if is_built_in {
        named(cursor, 1, Kind::Function);
    }

    is_built_in
}

fn rust(cursor: &mut Cursor<'_>, frames: &mut Vec<Frame>, line: &mut Line) -> bool {
    if cursor.byte() == Some(b'#') {
        let is_an_attribute = cursor.starts_with("#[") || cursor.starts_with("#![");

        if is_an_attribute {
            let from = cursor.at;

            cursor.at += 1;
            cursor.eats("!");
            cursor.eats("[");
            cursor.skip_while(|letter| is_of_a_word(letter) || letter == ':');
            cursor.paint(from, Kind::Attribute);
        }

        return is_an_attribute;
    }

    if cursor.byte() == Some(b'\'') {
        char_or_lifetime(cursor);
        line.after_value = true;
        return true;
    }

    if !begins_here(cursor) {
        return false;
    }

    for prefix in ["r", "br", "cr"] {
        let Some(after) = cursor.rest().strip_prefix(prefix) else {
            continue;
        };
        let hashes = after.len() - after.trim_start_matches('#').len();

        if after[hashes..].starts_with('"') {
            let end = format!("\"{}", "#".repeat(hashes));

            until(cursor, frames, prefix.len() + hashes + 1, end, Kind::String);
            return true;
        }
    }

    let is_of_bytes =
        cursor.starts_with("b\"") || cursor.starts_with("c\"") || cursor.starts_with("b'");

    if is_of_bytes {
        cursor.paint_next(1, Kind::String);
    }

    is_of_bytes
}

fn char_or_lifetime(cursor: &mut Cursor<'_>) {
    let after = &cursor.rest()[1..];
    let mut letters = after.chars();

    let first = letters.next();

    if first == Some('\\') {
        match after.get(2..).and_then(|rest| rest.find('\'')) {
            Some(end) => cursor.paint_next(end + 4, Kind::String),
            None => cursor.paint_rest(Kind::String),
        }
    } else if let Some(first) = first
        && letters.next() == Some('\'')
    {
        cursor.paint_next(first.len_utf8() + 2, Kind::String);
    } else if first.is_some_and(begins_a_word) {
        let from = cursor.at;

        cursor.at += 1;
        cursor.skip_while(is_of_a_word);
        cursor.paint(from, Kind::Type);
    } else {
        cursor.paint_next(1, Kind::Operator);
    }
}

fn python(cursor: &mut Cursor<'_>, frames: &mut Vec<Frame>, line: &mut Line) -> bool {
    if cursor.byte() == Some(b'@') && cursor.is_first_of_the_line() {
        return annotation(cursor);
    }

    let letters = cursor
        .rest()
        .bytes()
        .take_while(|byte| b"rRbBuUfFtT".contains(byte))
        .count();

    if letters > 2 || letters > 0 && !begins_here(cursor) {
        return false;
    }

    let (prefix, after) = cursor.rest().split_at(letters);
    let quote = ["\"\"\"", "'''", "\"", "'"]
        .iter()
        .enumerate()
        .find(|(_, quote)| after.starts_with(*quote));
    let Some((at, quote)) = quote else {
        return false;
    };

    push(
        frames,
        Frame::Quoted {
            quote: at as u8,
            is_raw: prefix.contains(['r', 'R']),
            has_holes: prefix.contains(['f', 'F', 't', 'T']),
        },
    );
    cursor.paint_next(letters + quote.len(), Kind::String);
    line.after_value = true;
    true
}

fn count_of_flags(rest: &str) -> usize {
    rest.bytes().take_while(u8::is_ascii_alphabetic).count()
}

fn regex(cursor: &mut Cursor<'_>, line: &mut Line) -> bool {
    let may_be_one = cursor.byte() == Some(b'/')
        && !matches!(cursor.ahead(1), Some(b'/' | b'*' | b' '))
        && !line.after_value
        && cursor.before() != Some(b'<');

    if !may_be_one {
        return false;
    }

    let closer = line
        .regexes
        .get_or_insert_with(|| Regexes::of(cursor.line, cursor.at))
        .closer_of(cursor.at);
    let Some(closer) = closer else {
        return false;
    };

    cursor.paint_next(closer + 1 - cursor.at, Kind::String);
    cursor.paint_next(count_of_flags(cursor.rest()), Kind::String);
    line.after_value = true;
    true
}

fn heredoc(cursor: &mut Cursor<'_>, line: &mut Line, opened_by: usize, is_indented: bool) -> bool {
    let Some((length, end, is_as_written)) = heredoc_end(&cursor.rest()[opened_by..]) else {
        return false;
    };

    line.queued.push(Frame::ClosedByALine {
        end: end.into(),
        kind: Kind::String,
        may_be_indented: is_indented,
        has_holes: !is_as_written,
    });
    cursor.paint_next(opened_by + length, Kind::String);
    line.after_value = true;
    true
}

fn heredoc_of_ruby_or_perl(cursor: &mut Cursor<'_>, line: &mut Line) -> bool {
    if !cursor.starts_with("<<") || cursor.starts_with("<<=") {
        return false;
    }

    if cursor.starts_with("<<~") || cursor.starts_with("<<-") {
        return heredoc(cursor, line, 3, true);
    }

    let is_plain = cursor.rest()[2..]
        .starts_with(|letter: char| letter.is_uppercase() || matches!(letter, '"' | '\'' | '_'));

    is_plain && heredoc(cursor, line, 2, false)
}

fn closer_of(opener: u8) -> u8 {
    match opener {
        b'(' => b')',
        b'[' => b']',
        b'{' => b'}',
        b'<' => b'>',
        other => other,
    }
}

fn ruby(cursor: &mut Cursor<'_>, frames: &mut Vec<Frame>, line: &mut Line) -> bool {
    if cursor.at == 0 && cursor.starts_with("=begin") {
        push(
            frames,
            Frame::ClosedByALine {
                end: "=end".into(),
                kind: Kind::Comment,
                may_be_indented: false,
                has_holes: false,
            },
        );
        cursor.paint_rest(Kind::Comment);
        return true;
    }

    if cursor.at == 0 && cursor.rest() == "__END__" {
        until(cursor, frames, 7, "\0".to_owned(), Kind::Comment);
        return true;
    }

    let first = cursor.byte();
    let is_a_symbol = first == Some(b':')
        && cursor.before() != Some(b':')
        && cursor.rest()[1..].starts_with(begins_a_word);
    let is_a_variable = matches!(first, Some(b'@' | b'$'));

    if is_a_symbol || is_a_variable {
        let from = cursor.at;

        cursor.at += 1;
        cursor.eats("@");

        if cursor.skip_while(is_of_a_word).is_empty() && first == Some(b'$') {
            cursor.skip_letter();
        }

        cursor.paint(from, Kind::Constant);
        line.after_value = true;
        return true;
    }

    if first == Some(b'%') && !line.after_value {
        let kind = usize::from(
            cursor
                .ahead(1)
                .is_some_and(|byte| b"qQwWiIxrs".contains(&byte)),
        );
        let opener = cursor.ahead(1 + kind);

        if let Some(opener) = opener.filter(|byte| b"([{<|".contains(byte)) {
            let end = char::from(closer_of(opener)).to_string();

            until(cursor, frames, 2 + kind, end, Kind::String);
            line.after_value = true;
            return true;
        }
    }

    heredoc_of_ruby_or_perl(cursor, line) || regex(cursor, line)
}

fn end_of_a_part(text: &str, from: usize, opener: u8) -> Option<usize> {
    let closer = closer_of(opener);
    let bytes = text.as_bytes();
    let mut depth = 0;
    let mut at = from;

    while at < bytes.len() {
        let byte = bytes[at];

        if byte == b'\\' {
            at += 1;
        } else if byte == closer {
            if depth == 0 {
                return Some(at + 1);
            }

            depth -= 1;
        } else if byte == opener {
            depth += 1;
        }

        at += 1;
    }

    None
}

fn quoting_of_perl(cursor: &mut Cursor<'_>, frames: &mut Vec<Frame>) -> bool {
    if !begins_here(cursor) || matches!(cursor.before(), Some(b'$' | b'@' | b'%' | b'>')) {
        return false;
    }

    let rest = cursor.rest();
    let name = &rest[..rest
        .find(|letter| !is_of_a_word(letter))
        .unwrap_or(rest.len())];
    let parts = match name {
        "q" | "qq" | "qw" | "qx" | "qr" | "m" => 1,
        "s" | "tr" | "y" => 2,
        _ => return false,
    };

    let Some(&opener) = rest.as_bytes().get(name.len()) else {
        return false;
    };

    if !b"/|!#{([<\"'".contains(&opener) {
        return false;
    }

    let is_paired = closer_of(opener) != opener;
    let mut end = Some(name.len() + 1);

    for part in 0..parts {
        end = end.and_then(|at| {
            let at = if part > 0 && is_paired {
                at + rest[at..].find(char::from(opener))? + 1
            } else {
                at
            };

            end_of_a_part(rest, at, opener)
        });
    }

    match end {
        Some(end) => cursor.paint_next(end, Kind::String),

        None => {
            let end = char::from(closer_of(opener)).to_string();

            until(cursor, frames, name.len() + 1, end, Kind::String);
        }
    }

    true
}

fn perl(cursor: &mut Cursor<'_>, frames: &mut Vec<Frame>, line: &mut Line) -> bool {
    let is_documentation = cursor.at == 0
        && cursor.byte() == Some(b'=')
        && cursor.rest()[1..].starts_with(char::is_alphabetic);

    if is_documentation {
        push(
            frames,
            Frame::ClosedByALine {
                end: "=cut".into(),
                kind: Kind::Comment,
                may_be_indented: false,
                has_holes: false,
            },
        );
        cursor.paint_rest(Kind::Comment);
        return true;
    }

    if cursor.at == 0 && matches!(cursor.rest(), "__END__" | "__DATA__") {
        until(
            cursor,
            frames,
            cursor.line.len(),
            "\0".to_owned(),
            Kind::Comment,
        );
        return true;
    }

    let first = cursor.byte();
    let is_a_variable = match first {
        Some(b'$') => true,
        Some(b'@') => cursor.rest()[1..].starts_with(begins_a_word),
        Some(b'%') => !line.after_value && cursor.rest()[1..].starts_with(begins_a_word),
        _ => false,
    };

    if is_a_variable {
        let from = cursor.at;

        cursor.at += 1;
        cursor.eats("#");

        if cursor.skip_while(is_of_a_word).is_empty() && cursor.byte() != Some(b'{') {
            cursor.skip_letter();
        }

        cursor.paint(from, Kind::Constant);
        line.after_value = true;
        return true;
    }

    heredoc_of_ruby_or_perl(cursor, line) || quoting_of_perl(cursor, frames) || regex(cursor, line)
}

fn php(cursor: &mut Cursor<'_>, line: &mut Line) -> bool {
    if cursor.starts_with("#[") {
        let from = cursor.at;

        cursor.at += 2;
        cursor.skip_while(|letter| is_of_a_word(letter) || letter == '\\');
        cursor.paint(from, Kind::Attribute);
        return true;
    }

    if cursor.byte() == Some(b'$') && cursor.rest()[1..].starts_with(begins_a_word) {
        named(cursor, 1, Kind::Constant);
        line.after_value = true;
        return true;
    }

    if cursor.starts_with("<<<") {
        let blanks = cursor.rest()[3..].len() - cursor.rest()[3..].trim_start().len();

        return heredoc(cursor, line, 3 + blanks, true);
    }

    false
}

fn length_of_a_long_bracket(text: &str) -> Option<usize> {
    let after = text.strip_prefix('[')?;
    let level = after.len() - after.trim_start_matches('=').len();

    after[level..].starts_with('[').then_some(level)
}

fn long_bracket(
    cursor: &mut Cursor<'_>,
    frames: &mut Vec<Frame>,
    before: usize,
    kind: Kind,
) -> bool {
    let Some(level) = cursor
        .rest()
        .get(before..)
        .and_then(length_of_a_long_bracket)
    else {
        return false;
    };
    let end = format!("]{}]", "=".repeat(level));

    until(cursor, frames, before + level + 2, end, kind);
    true
}

fn lua(cursor: &mut Cursor<'_>, frames: &mut Vec<Frame>) -> bool {
    if cursor.starts_with("--") {
        return long_bracket(cursor, frames, 2, Kind::Comment);
    }

    long_bracket(cursor, frames, 0, Kind::String)
}

fn dollar_quoted(cursor: &mut Cursor<'_>, frames: &mut Vec<Frame>) -> bool {
    if cursor.byte() != Some(b'$') {
        return false;
    }

    let after = &cursor.rest()[1..];
    let tag = after
        .find(|letter| !is_of_a_word(letter))
        .unwrap_or(after.len());

    if !after[tag..].starts_with('$') || after.starts_with(|letter: char| letter.is_ascii_digit()) {
        return false;
    }

    let end = cursor.rest()[..tag + 2].to_owned();

    until(cursor, frames, tag + 2, end, Kind::String);
    true
}

fn haskell(cursor: &mut Cursor<'_>, line: &mut Line) -> bool {
    const SYMBOLS: &str = "!#$%&*+./<=>?@\\^|~:";

    if cursor.starts_with("--") {
        let after = cursor.rest().trim_start_matches('-');

        if after.starts_with(|letter| SYMBOLS.contains(letter)) {
            return false;
        }

        cursor.paint_rest(Kind::Comment);
        return true;
    }

    if cursor.byte() == Some(b'\'') {
        char_or_lifetime(cursor);
        line.after_value = true;
        return true;
    }

    let is_declared = cursor.at == 0
        && cursor.rest().starts_with(char::is_lowercase)
        && cursor
            .rest()
            .trim_start_matches(|letter| is_of_a_word(letter) || letter == '\'')
            .trim_start()
            .starts_with("::");

    if is_declared {
        let from = cursor.at;

        cursor.skip_while(|letter| is_of_a_word(letter) || letter == '\'');
        cursor.paint(from, Kind::Function);
    }

    is_declared
}

fn nix_path(cursor: &mut Cursor<'_>, line: &mut Line) -> bool {
    let is_of_a_path = |letter: char| is_of_a_word(letter) || "./-+~".contains(letter);
    let rest = cursor.rest();

    let length = if let Some(after) = rest.strip_prefix('<') {
        after
            .find(|letter| !is_of_a_path(letter))
            .filter(|end| *end > 0 && after[*end..].starts_with('>'))
            .map(|end| end + 2)
    } else if ["./", "../", "~/"]
        .iter()
        .any(|start| rest.starts_with(start))
    {
        Some(
            rest.find(|letter| !is_of_a_path(letter))
                .unwrap_or(rest.len()),
        )
    } else {
        None
    };
    let Some(length) = length else {
        return false;
    };

    cursor.paint_next(length, Kind::String);
    line.after_value = true;
    true
}

fn cmake(cursor: &mut Cursor<'_>, frames: &mut Vec<Frame>, line: &mut Line) -> bool {
    if cursor.byte() == Some(b'#') {
        return long_bracket(cursor, frames, 1, Kind::Comment);
    }

    if cursor.starts_with("${")
        && let Some(end) = cursor.rest().find('}')
    {
        cursor.paint_next(end + 1, Kind::Constant);
        line.after_value = true;
        return true;
    }

    long_bracket(cursor, frames, 0, Kind::String)
}

fn powershell(cursor: &mut Cursor<'_>, frames: &mut Vec<Frame>, line: &mut Line) -> bool {
    for (open, close) in [("@\"", "\"@"), ("@'", "'@")] {
        let is_here = cursor
            .rest()
            .strip_prefix(open)
            .is_some_and(|after| after.trim().is_empty());

        if is_here {
            push(
                frames,
                Frame::ClosedByALine {
                    end: close.into(),
                    kind: Kind::String,
                    may_be_indented: false,
                    has_holes: close == "\"@",
                },
            );
            cursor.paint_rest(Kind::String);
            return true;
        }
    }

    if cursor.byte() == Some(b'$') {
        let from = cursor.at;

        cursor.at += 1;

        if cursor.eats("{") {
            cursor.skip_while(|letter| letter != '}');
            cursor.eats("}");
        } else {
            cursor.skip_while(|letter| is_of_a_word(letter) || "?:".contains(letter));
        }

        cursor.paint(from, Kind::Constant);
        line.after_value = true;
        return true;
    }

    let is_a_parameter = cursor.byte() == Some(b'-')
        && cursor
            .before()
            .is_none_or(|byte| byte.is_ascii_whitespace())
        && cursor.rest()[1..].starts_with(char::is_alphabetic);

    if is_a_parameter {
        named(cursor, 1, Kind::Attribute);
        return true;
    }

    let rest = cursor.rest();
    let joined = &rest[..rest
        .find(|letter| !(is_of_a_word(letter) || letter == '-'))
        .unwrap_or(rest.len())];

    let is_a_cmdlet = rest.starts_with(char::is_alphabetic) && joined.contains('-');

    if is_a_cmdlet {
        cursor.paint_next(joined.len(), Kind::Function);
    }

    is_a_cmdlet
}

fn assembly(cursor: &mut Cursor<'_>) -> bool {
    let first = cursor.byte();

    if first == Some(b'#') {
        let is_a_comment = cursor.is_first_of_the_line()
            || cursor
                .ahead(1)
                .is_none_or(|byte| byte.is_ascii_whitespace());

        if is_a_comment {
            cursor.paint_rest(Kind::Comment);
        }

        return is_a_comment;
    }

    if first == Some(b'%') && cursor.rest()[1..].starts_with(begins_a_word) {
        named(cursor, 1, Kind::Constant);
        return true;
    }

    if first == Some(b'$') && cursor.ahead(1).is_some_and(|byte| byte.is_ascii_digit()) {
        cursor.at += 1;
        number(cursor);
        return true;
    }

    let before = cursor.line[..cursor.at].trim_end();
    let leads = before.is_empty() || before.ends_with(':');
    let is_a_word = cursor
        .rest()
        .starts_with(|letter| begins_a_word(letter) || letter == '.');

    if !leads || !is_a_word {
        return false;
    }

    let from = cursor.at;
    let word = cursor.skip_while(|letter| is_of_a_word(letter) || letter == '.');

    let kind = if cursor.eats(":") {
        Kind::Function
    } else if word.starts_with('.') {
        Kind::Attribute
    } else {
        Kind::Keyword
    };

    cursor.paint(from, kind);
    true
}
