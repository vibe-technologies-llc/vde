use std::{
    fs,
    io::{self, Write},
    ops::Range,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU32, Ordering},
};

use crate::{client::bounded, error::Error, limits};

const DEFAULT: &str = "Default";
const ORDINARY: &str = "Dest";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Own {
    lines: Vec<Vec<u8>>,
}

struct Read<'a> {
    is_default: bool,
    head: Range<usize>,
    name: &'a [u8],
    is_an_instance: bool,
    options: Vec<Range<usize>>,
    end: usize,
}

fn is_gap(byte: u8) -> bool {
    byte.is_ascii_whitespace()
}

fn words(line: &[u8], from: usize, to: usize) -> Vec<Range<usize>> {
    let mut all = Vec::new();
    let mut start = None;
    let mut quote = None;
    let mut depth = 0_usize;
    let mut at = from;

    while at < to {
        let byte = line[at];

        if quote.is_none() && depth == 0 && is_gap(byte) {
            if let Some(start) = start.take() {
                all.push(start..at);
            }

            at += 1;
            continue;
        }

        start.get_or_insert(at);

        match (byte, quote) {
            (b'\\', _) => at += 1,
            (_, Some(open)) if byte == open => quote = None,
            (_, Some(_)) => {}
            (b'"' | b'\'', None) => quote = Some(byte),
            (b'{', None) => depth += 1,
            (b'}', None) => depth = depth.saturating_sub(1),
            _ => {}
        }

        at += 1;
    }

    all.extend(start.map(|start| start..to));
    all
}

fn word_after(line: &[u8], from: usize, to: usize) -> Option<Range<usize>> {
    let start = from + line[from..to].iter().position(|byte| !is_gap(*byte))?;
    let length = line[start..to]
        .iter()
        .position(|byte| is_gap(*byte))
        .unwrap_or(to - start);

    Some(start..start + length)
}

fn end_of_what_counts(line: &[u8]) -> usize {
    let mut is_escaped = false;

    for (at, byte) in line.iter().enumerate() {
        match byte {
            b'#' if !is_escaped => return at,
            b'\\' => is_escaped = !is_escaped,
            _ => is_escaped = false,
        }
    }

    line.len()
}

fn read(line: &[u8]) -> Option<Read<'_>> {
    let end = end_of_what_counts(line);

    let head = word_after(line, 0, end)?;
    let is_default = line[head.clone()].eq_ignore_ascii_case(DEFAULT.as_bytes());

    if !is_default && !line[head.clone()].eq_ignore_ascii_case(ORDINARY.as_bytes()) {
        return None;
    }

    let whole = word_after(line, head.end, end)?;
    let mut parts = line[whole.clone()].splitn(2, |byte| *byte == b'/');

    Some(Read {
        is_default,
        head,
        name: parts.next()?,
        is_an_instance: parts.next().is_some(),
        options: words(line, whole.end, end),
        end,
    })
}

fn split(option: &[u8]) -> (&[u8], &[u8]) {
    option
        .iter()
        .position(|byte| *byte == b'=')
        .map_or((option, &[][..]), |at| (&option[..at], &option[at + 1..]))
}

fn unquoted(value: &[u8]) -> String {
    let mut out = Vec::new();
    let mut is_escaped = false;
    let mut quote = None;

    for byte in value {
        match (byte, quote) {
            _ if is_escaped => {
                out.push(*byte);
                is_escaped = false;
            }

            (b'\\', _) => is_escaped = true,
            (_, Some(open)) if *byte == open => quote = None,
            (b'"' | b'\'', None) => quote = Some(*byte),
            _ => out.push(*byte),
        }
    }

    String::from_utf8_lossy(&out).into_owned()
}

pub(crate) fn quoted(value: &str) -> String {
    let is_plain = !value.chars().any(|letter| {
        letter.is_whitespace() || matches!(letter, '"' | '\'' | '\\' | '#' | '{' | '}')
    });

    if is_plain {
        return value.to_owned();
    }

    let mut out = "\"".to_owned();

    for letter in value.chars() {
        if matches!(letter, '"' | '\\' | '#') {
            out.push('\\');
        }

        out.push(letter);
    }

    out.push('"');
    out
}

fn members(all: &str) -> Vec<(String, String)> {
    let inner = all
        .strip_prefix('{')
        .and_then(|all| all.strip_suffix('}'))
        .unwrap_or_default()
        .as_bytes();

    words(inner, 0, inner.len())
        .into_iter()
        .map(|word| split(&inner[word]))
        .map(|(name, value)| {
            (
                String::from_utf8_lossy(name).into_owned(),
                String::from_utf8_lossy(value).into_owned(),
            )
        })
        .filter(|(_, value)| !value.is_empty())
        .collect()
}

impl Read<'_> {
    fn is_of(&self, printer: &str) -> bool {
        !self.is_an_instance && self.name.eq_ignore_ascii_case(printer.as_bytes())
    }
}

impl Own {
    pub(crate) fn at(path: &Path) -> Result<Self, Error> {
        Ok(Self::read(&bounded(path, limits::OWN_OPTIONS)?))
    }

    pub(crate) fn read(bytes: &[u8]) -> Self {
        Self {
            lines: bytes
                .split_inclusive(|byte| *byte == b'\n')
                .map(<[u8]>::to_vec)
                .collect(),
        }
    }

    pub(crate) fn bytes(&self) -> Vec<u8> {
        self.lines.concat()
    }

    pub(crate) fn default_printer(&self) -> Option<String> {
        self.lines
            .iter()
            .filter_map(|line| read(line))
            .find(|read| read.is_default)
            .map(|read| String::from_utf8_lossy(read.name).into_owned())
    }

    pub(crate) fn option(&self, printer: &str, name: &str) -> Option<String> {
        self.as_written(printer, name)
            .map(|value| unquoted(value.as_bytes()))
    }

    pub(crate) fn members(&self, printer: &str, name: &str) -> Vec<(String, String)> {
        self.as_written(printer, name)
            .map(|all| members(&all))
            .unwrap_or_default()
    }

    fn as_written(&self, printer: &str, name: &str) -> Option<String> {
        self.lines.iter().rev().find_map(|line| {
            let read = read(line).filter(|read| read.is_of(printer))?;

            read.options.iter().rev().find_map(|option| {
                let (one, value) = split(&line[option.clone()]);

                one.eq_ignore_ascii_case(name.as_bytes())
                    .then(|| String::from_utf8_lossy(value).into_owned())
            })
        })
    }

    pub(crate) fn set(&mut self, printer: &str, gone: &[&str], added: &[(&str, String)]) {
        let is_gone = |option: &[u8]| {
            gone.iter()
                .chain(added.iter().map(|(name, _)| name))
                .any(|name| split(option).0.eq_ignore_ascii_case(name.as_bytes()))
        };

        let mut place = None;
        let mut emptied = Vec::new();

        for (at, line) in self.lines.iter_mut().enumerate() {
            let Some(found) = read(line).filter(|read| read.is_of(printer)) else {
                continue;
            };

            place = Some(at);

            let taken: Vec<Range<usize>> = found
                .options
                .iter()
                .filter(|option| is_gone(&line[(*option).clone()]))
                .cloned()
                .collect();

            if !taken.is_empty() && taken.len() == found.options.len() && !found.is_default {
                emptied.push(at);
            }

            for option in taken.into_iter().rev() {
                let gap = line[..option.start]
                    .iter()
                    .rev()
                    .take_while(|byte| is_gap(**byte))
                    .count();

                line.drain(option.start - gap..option.end);
            }
        }

        if !added.is_empty() {
            let at = place.unwrap_or_else(|| self.appended(format!("{ORDINARY} {printer}")));
            let line = &mut self.lines[at];

            let end = read(line).map_or(0, |read| {
                line[..read.end]
                    .iter()
                    .rposition(|byte| !is_gap(*byte))
                    .map_or(0, |last| last + 1)
            });
            let words: String = added
                .iter()
                .map(|(name, value)| format!(" {name}={value}"))
                .collect();

            line.splice(end..end, words.into_bytes());
            emptied.retain(|one| *one != at);
        }

        for at in emptied.into_iter().rev() {
            self.lines.remove(at);
        }
    }

    pub(crate) fn make_default(&mut self, printer: &str) {
        self.forget_default();

        let at = self
            .lines
            .iter()
            .position(|line| read(line).is_some_and(|read| read.is_of(printer)))
            .unwrap_or_else(|| self.appended(format!("{ORDINARY} {printer}")));

        begin_with(&mut self.lines[at], DEFAULT);
    }

    pub(crate) fn forget_default(&mut self) {
        for line in &mut self.lines {
            if read(line).is_some_and(|read| read.is_default) {
                begin_with(line, ORDINARY);
            }
        }
    }

    fn appended(&mut self, line: String) -> usize {
        if let Some(last) = self.lines.last_mut()
            && last.last() != Some(&b'\n')
        {
            last.push(b'\n');
        }

        self.lines.push(format!("{line}\n").into_bytes());
        self.lines.len() - 1
    }

    pub(crate) fn keep(&self, path: &Path) -> Result<(), Error> {
        static WRITTEN: AtomicU32 = AtomicU32::new(0);

        let unwritten = |source: io::Error| Error::NotWritten {
            path: path.to_owned(),
            source,
        };

        let real = target_of(path);
        let folder = real.parent().unwrap_or(Path::new("/"));
        let mode = fs::metadata(&real).map_or(0o644, |known| known.permissions().mode() & 0o7777);

        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(folder)
            .map_err(unwritten)?;

        let mut beside = real.clone().into_os_string();

        beside.push(format!(
            ".{}-{}.new",
            std::process::id(),
            WRITTEN.fetch_add(1, Ordering::Relaxed)
        ));

        let beside = PathBuf::from(beside);
        let written = (|| {
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .mode(0o600)
                .open(&beside)?;

            file.write_all(&self.bytes())?;
            file.set_permissions(fs::Permissions::from_mode(mode))?;
            file.sync_all()?;

            fs::rename(&beside, &real)
        })();

        written.map_err(|source| {
            let _ = fs::remove_file(&beside);

            unwritten(source)
        })
    }
}

fn begin_with(line: &mut Vec<u8>, word: &str) {
    if let Some(head) = read(line).map(|read| read.head) {
        line.splice(head, word.bytes());
    }
}

fn target_of(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_owned())
}

#[cfg(test)]
mod tests {
    use super::{Own, members, quoted, unquoted};

    const KEPT: &str = "# mine, by hand\n\
                        Dest Office/draft print-quality=3 number-up=2\n\
                        Dest Office PageSize=A4 fit-to-page=true # the big one\n\
                        Default Kitchen sides=one-sided page-set='odd even'\n\
                        Something else entirely\n\
                        dest Attic";

    fn own() -> Own {
        Own::read(KEPT.as_bytes())
    }

    fn text(own: &Own) -> String {
        String::from_utf8(own.bytes()).unwrap()
    }

    #[test]
    fn the_file_is_read_as_the_library_of_cups_reads_it() {
        let own = own();

        assert_eq!(own.default_printer().as_deref(), Some("Kitchen"));
        assert_eq!(own.option("office", "pagesize").as_deref(), Some("A4"));
        assert_eq!(own.option("Office", "print-quality"), None);
        assert_eq!(
            own.option("Kitchen", "page-set").as_deref(),
            Some("odd even")
        );
        assert_eq!(own.option("Office", "the"), None);
        assert_eq!(text(&own), KEPT);
    }

    #[test]
    fn a_changed_choice_leaves_all_else_as_it_stood() {
        let mut own = own();

        own.set(
            "Office",
            &["PageSize"],
            &[("media", "iso_a5_148x210mm".to_owned())],
        );

        assert_eq!(
            text(&own),
            KEPT.replace(
                "Dest Office PageSize=A4 fit-to-page=true # the big one",
                "Dest Office fit-to-page=true media=iso_a5_148x210mm # the big one"
            )
        );
    }

    #[test]
    fn a_printer_without_a_line_is_given_one() {
        let mut own = own();

        own.set("Cellar", &[], &[("sides", "one-sided".to_owned())]);

        assert_eq!(text(&own), format!("{KEPT}\nDest Cellar sides=one-sided\n"));
    }

    #[test]
    fn a_line_that_says_nothing_more_goes() {
        let mut own = Own::read(b"Dest Office sides=one-sided\nDest Attic media=A4\n");

        own.set("Office", &["sides"], &[]);

        assert_eq!(text(&own), "Dest Attic media=A4\n");
    }

    #[test]
    fn only_one_printer_is_the_default() {
        let mut own = own();

        own.make_default("Office");

        assert_eq!(
            text(&own),
            KEPT.replace("Default Kitchen", "Dest Kitchen")
                .replace("Dest Office PageSize", "Default Office PageSize")
        );

        own.forget_default();

        assert_eq!(own.default_printer(), None);
        assert_eq!(text(&own), KEPT.replace("Default Kitchen", "Dest Kitchen"));
    }

    #[test]
    fn a_brace_in_a_name_does_not_swallow_the_line() {
        let mut own = Own::read(b"Dest odd{one sides=one-sided\n");

        assert_eq!(own.option("odd{one", "sides").as_deref(), Some("one-sided"));

        own.set("odd{one", &["sides"], &[("media", "a4".to_owned())]);

        assert_eq!(text(&own), "Dest odd{one media=a4\n");
    }

    #[test]
    fn what_is_no_text_is_kept_byte_for_byte() {
        let mut own = Own::read(b"Dest Old note=\xff\xfe\\\nDest \n\\\n{\"\n");

        own.set("New", &[], &[("sides", "one-sided".to_owned())]);
        own.make_default("New");

        assert_eq!(
            own.bytes(),
            b"Dest Old note=\xff\xfe\\\nDest \n\\\n{\"\nDefault New sides=one-sided\n"
        );
    }

    #[test]
    fn a_collection_written_as_text_is_taken_apart() {
        let all = members("{media-size={x-dimension=1 y-dimension=2} media-source=main odd}");

        assert_eq!(
            all,
            [
                (
                    "media-size".to_owned(),
                    "{x-dimension=1 y-dimension=2}".to_owned()
                ),
                ("media-source".to_owned(), "main".to_owned()),
            ]
        );
        assert_eq!(members("media-source=main"), []);
        assert_eq!(members("{"), []);
    }

    #[test]
    fn a_value_with_gaps_is_written_so_that_it_is_read_again() {
        for value in ["plain", "a b", "it's \"#1\" \\ {x", "ż ź"] {
            assert_eq!(unquoted(quoted(value).as_bytes()), value);

            let own = Own::read(format!("Dest A x={} y=1\n", quoted(value)).as_bytes());

            assert_eq!(own.option("A", "x").as_deref(), Some(value));
            assert_eq!(own.option("A", "y").as_deref(), Some("1"));
        }
    }
}
