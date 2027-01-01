use std::path::{Path, PathBuf};

use base64::{Engine, engine::general_purpose::STANDARD};

use crate::{Address, address::percent_decoded};

pub(crate) const WITHOUT_A_NAME: &str = "download";
const LONGEST: usize = 200;

pub(crate) fn safe_name(offered: &str) -> Option<String> {
    let last = offered
        .rsplit(['/', '\\'])
        .find(|step| !step.trim().is_empty())?;
    let clean: String = last
        .chars()
        .map(|letter| {
            if letter.is_control() || is_hidden_mark(letter) || letter == '\0' {
                ' '
            } else {
                letter
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let clean = clean
        .trim_start_matches(['.', '-', '~', ' '])
        .trim_end_matches(['.', ' ']);

    (!clean.is_empty()).then(|| shortened(clean))
}

pub(crate) fn name_from_address(address: &Address) -> String {
    let decoded = percent_decoded(address.path());

    safe_name(&String::from_utf8_lossy(&decoded))
        .or_else(|| safe_name(address.host()))
        .unwrap_or_else(|| WITHOUT_A_NAME.to_owned())
}

pub(crate) fn name_from_disposition(header: &str) -> Option<String> {
    let parameters = parameters(header);
    let find = |wanted: &str| {
        parameters
            .iter()
            .find(|(name, _)| name == wanted)
            .map(|(_, value)| value.as_str())
    };

    find("filename*")
        .and_then(extended)
        .or_else(|| find("filename").map(plain_or_encoded))
        .and_then(|name| safe_name(&name))
}

pub(crate) fn with_number(path: &Path, number: u32) -> PathBuf {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let (stem, ending) = split_ending(&name);

    path.with_file_name(format!("{stem} ({number}){ending}"))
}

fn is_hidden_mark(letter: char) -> bool {
    matches!(letter, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
}

fn split_ending(name: &str) -> (&str, &str) {
    const DOUBLE: [&str; 6] = [
        ".tar.gz",
        ".tar.xz",
        ".tar.bz2",
        ".tar.zst",
        ".tar.lz",
        ".tar.lzma",
    ];

    let lower = name.to_ascii_lowercase();

    if let Some(ending) = DOUBLE
        .iter()
        .find(|ending| lower.ends_with(*ending) && name.len() > ending.len())
    {
        return name.split_at(name.len() - ending.len());
    }

    name.rfind('.')
        .filter(|at| *at > 0 && name.len() - at <= 12)
        .map_or((name, ""), |at| name.split_at(at))
}

fn shortened(name: &str) -> String {
    if name.len() <= LONGEST {
        return name.to_owned();
    }

    let (stem, ending) = split_ending(name);

    let end = stem.floor_char_boundary(LONGEST - ending.len());

    format!("{}{ending}", stem[..end].trim_end())
}

fn parameters(header: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let mut rest = header.split_once(';').map_or("", |(_, rest)| rest);

    while let Some((name, after)) = rest.split_once('=') {
        let after = after.trim_start();
        let (value, next) = if let Some(quoted) = after.strip_prefix('"') {
            unquoted(quoted)
        } else {
            after
                .split_once(';')
                .map_or((after.trim().to_owned(), ""), |(value, next)| {
                    (value.trim().to_owned(), next)
                })
        };

        found.push((
            name.trim_matches([' ', ';', '\t']).to_ascii_lowercase(),
            value,
        ));
        rest = next;
    }

    found
}

fn unquoted(text: &str) -> (String, &str) {
    let mut value = String::new();
    let mut letters = text.char_indices();

    while let Some((at, letter)) = letters.next() {
        match letter {
            '"' => return (value, &text[at + 1..]),
            '\\' => match letters.next() {
                Some((_, escaped @ ('"' | '\\'))) => value.push(escaped),

                Some((_, other)) => {
                    value.push('\\');
                    value.push(other);
                }

                None => {}
            },
            _ => value.push(letter),
        }
    }

    (value, "")
}

fn extended(value: &str) -> Option<String> {
    let mut parts = value.splitn(3, '\'');

    let charset = parts.next()?.to_ascii_lowercase();
    let bytes = percent_decoded(parts.nth(1)?);

    match charset.as_str() {
        "utf-8" => String::from_utf8(bytes).ok(),
        "iso-8859-1" => Some(bytes.into_iter().map(char::from).collect()),
        _ => None,
    }
}

fn plain_or_encoded(value: &str) -> String {
    if let Some(encoded) = value
        .strip_prefix("=?")
        .and_then(|rest| rest.strip_suffix("?="))
    {
        let parts: Vec<&str> = encoded.splitn(3, '?').collect();

        if let [charset, way, text] = parts[..]
            && charset.eq_ignore_ascii_case("utf-8")
            && way.eq_ignore_ascii_case("b")
            && let Some(name) = STANDARD
                .decode(text)
                .ok()
                .and_then(|bytes| String::from_utf8(bytes).ok())
        {
            return name;
        }
    }

    if value.contains('%')
        && let Ok(decoded) = String::from_utf8(percent_decoded(value))
    {
        return decoded;
    }

    value.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_never_leaves_the_folder_or_hides() {
        for (offered, kept) in [
            ("../../etc/passwd", Some("passwd")),
            ("/etc/shadow", Some("shadow")),
            ("..\\..\\x.exe", Some("x.exe")),
            (".bashrc", Some("bashrc")),
            ("..", None),
            ("/", None),
            ("a\0b\nc", Some("a b c")),
            ("-rf", Some("rf")),
            ("photo\u{202e}gpj.exe", Some("photo gpj.exe")),
            ("  ", None),
        ] {
            assert_eq!(safe_name(offered).as_deref(), kept, "{offered:?}");
        }
    }

    #[test]
    fn a_long_name_keeps_its_ending() {
        let name = safe_name(&format!("{}.tar.gz", "ä".repeat(400))).expect("a name");

        assert!(name.len() <= LONGEST);
        assert!(name.ends_with("ä.tar.gz"));
    }

    #[test]
    fn names_are_read_as_servers_write_them() {
        for (header, name) in [
            ("attachment; filename=\"a b.txt\"", "a b.txt"),
            ("attachment; filename=plain.txt; x=y", "plain.txt"),
            (
                "attachment; filename=\"x.txt\"; filename*=UTF-8''na%C3%AFve.txt",
                "naïve.txt",
            ),
            (
                "attachment; filename=\"a;b=\\\"c\\\".txt\"",
                "a;b=\"c\".txt",
            ),
            ("inline; FileName=\"../../up.sh\"", "up.sh"),
            ("attachment; filename==?UTF-8?B?w6QudHh0?=", "ä.txt"),
        ] {
            assert_eq!(
                name_from_disposition(header).as_deref(),
                Some(name),
                "{header}"
            );
        }

        assert_eq!(name_from_disposition("attachment"), None);
    }

    #[test]
    fn a_number_goes_before_the_ending() {
        let numbered = |name: &str| with_number(Path::new(name), 2).display().to_string();

        assert_eq!(numbered("/a/b.txt"), "/a/b (2).txt");
        assert_eq!(numbered("/a/b.tar.zst"), "/a/b (2).tar.zst");
        assert_eq!(numbered("/a/b"), "/a/b (2)");
    }
}
