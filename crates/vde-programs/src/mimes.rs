use std::{
    cmp::Reverse,
    collections::HashMap,
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
};

use crate::{entry::Person, folders::of_data};

pub const FOLDER: &str = "inode/directory";
const TEXT: &str = "text/plain";
const ANYTHING: &str = "application/octet-stream";

#[derive(Debug, Default)]
pub struct Mimes {
    names: HashMap<String, (u32, String)>,
    endings: HashMap<String, (u32, String)>,
    endings_of: HashMap<String, Vec<(u32, String)>>,
    icons: HashMap<String, String>,
    parents: HashMap<String, Vec<String>>,
    aliases: HashMap<String, String>,
    aliases_of: HashMap<String, Vec<String>>,
    folders: Vec<PathBuf>,
}

impl Mimes {
    pub fn load() -> Self {
        let folders: Vec<PathBuf> = of_data()
            .into_iter()
            .map(|folder| folder.join("mime"))
            .collect();

        Self::within(&folders)
    }

    pub fn within(folders: &[PathBuf]) -> Self {
        let mut mimes = Self {
            folders: folders.to_vec(),
            ..Self::default()
        };

        for folder in folders {
            let text = fs::read_to_string(folder.join("aliases")).unwrap_or_default();

            for line in text.lines() {
                if let Some((alias, mime)) = line.split_once(' ') {
                    mimes.aliases.insert(alias.to_owned(), mime.to_owned());
                }
            }
        }

        for (alias, mime) in &mimes.aliases {
            mimes
                .aliases_of
                .entry(mime.clone())
                .or_default()
                .push(alias.clone());
        }

        for folder in folders {
            let lines = |name: &str| fs::read_to_string(folder.join(name)).unwrap_or_default();

            for line in lines("globs2").lines() {
                mimes.learn_a_glob(line);
            }

            for line in lines("generic-icons").lines() {
                if let Some((mime, icon)) = line.split_once(':') {
                    mimes
                        .icons
                        .entry(mime.to_owned())
                        .or_insert_with(|| icon.to_owned());
                }
            }

            for line in lines("subclasses").lines() {
                if let Some((mime, parent)) = line.split_once(' ') {
                    mimes
                        .parents
                        .entry(mime.to_owned())
                        .or_default()
                        .push(parent.to_owned());
                }
            }
        }

        for endings in mimes.endings_of.values_mut() {
            endings.sort_by_key(|(weight, _)| Reverse(*weight));
        }

        mimes
    }

    fn learn_a_glob(&mut self, line: &str) {
        let mut parts = line.split(':');

        let (Some(weight), Some(mime), Some(glob)) = (
            parts.next().and_then(|weight| weight.parse::<u32>().ok()),
            parts.next(),
            parts.next(),
        ) else {
            return;
        };
        let is_ending = glob.starts_with('*');
        let (known, name) = match glob.strip_prefix('*') {
            Some(ending) => (&mut self.endings, ending),
            None => (&mut self.names, glob),
        };

        if name.is_empty() || name.contains(['*', '?', '[']) {
            return;
        }

        let known = known.entry(name.to_owned()).or_default();

        if weight > known.0 {
            *known = (weight, mime.to_owned());
        }

        if is_ending {
            let canonical = self.known_as(mime).to_owned();
            let listed = self.endings_of.entry(canonical).or_default();

            if let Some(existing) = listed.iter_mut().find(|(_, ending)| ending == name) {
                if weight > existing.0 {
                    existing.0 = weight;
                }
            } else {
                listed.push((weight, name.to_owned()));
            }
        }
    }

    pub fn of_a_name(&self, name: &str) -> Option<&str> {
        let lower = name.to_lowercase();
        let whole = self.names.get(name).or_else(|| self.names.get(&lower));

        if let Some((_, mime)) = whole {
            return Some(mime);
        }

        [name, &lower].into_iter().find_map(|name| {
            name.char_indices()
                .filter(|(at, letter)| *letter == '.' || at + 1 == name.len())
                .find_map(|(at, _)| self.endings.get(&name[at..]))
                .map(|(_, mime)| mime.as_str())
        })
    }

    pub fn of_a_file(&self, path: &Path) -> String {
        if path.is_dir() {
            return FOLDER.to_owned();
        }

        let name = path.file_name().unwrap_or_default().to_string_lossy();

        self.of_a_name(&name).map_or_else(
            || {
                let mut start = Vec::new();

                let read = File::open(path)
                    .and_then(|file| file.take(512).read_to_end(&mut start))
                    .is_ok();

                if read {
                    of_what_it_holds(&start)
                } else {
                    ANYTHING
                }
                .to_owned()
            },
            str::to_owned,
        )
    }

    pub fn endings_of(&self, mime: &str) -> Vec<&str> {
        self.endings_of
            .get(self.known_as(mime))
            .map(|endings| endings.iter().map(|(_, ending)| ending.as_str()).collect())
            .unwrap_or_default()
    }

    pub fn name_of(&self, mime: &str) -> String {
        self.name_of_in(mime, &Person::here().languages)
    }

    pub fn name_of_in(&self, mime: &str, languages: &[String]) -> String {
        let canonical = self.known_as(mime);

        self.folders
            .iter()
            .filter_map(|folder| fs::read_to_string(folder.join(format!("{canonical}.xml"))).ok())
            .find_map(|text| comment_in(&text, languages))
            .map_or_else(
                || canonical.to_owned(),
                |name| {
                    let mut letters = name.chars();

                    let first = letters.next().into_iter().flat_map(char::to_uppercase);

                    first.chain(letters.clone()).collect()
                },
            )
    }

    pub fn known_as<'a>(&'a self, mime: &'a str) -> &'a str {
        self.aliases.get(mime).map_or(mime, String::as_str)
    }

    pub fn aliases_of(&self, mime: &str) -> &[String] {
        self.aliases_of
            .get(self.known_as(mime))
            .map_or(&[], Vec::as_slice)
    }

    pub fn icons_of(&self, mime: &str) -> Vec<String> {
        let own = mime.replace('/', "-");
        let kind = mime.split('/').next().unwrap_or_default();

        std::iter::once(own)
            .chain(self.icons.get(mime).cloned())
            .chain([format!("{kind}-x-generic"), "unknown".to_owned()])
            .collect()
    }

    pub fn lineage(&self, mime: &str) -> Vec<String> {
        let mut lineage = vec![self.known_as(mime).to_owned()];
        let mut at = 0;

        while let Some(mime) = lineage.get(at) {
            let parents = self.parents.get(mime).cloned().unwrap_or_default();

            for parent in parents {
                if !lineage.contains(&parent) {
                    lineage.push(parent);
                }
            }

            at += 1;
        }

        let is_text = lineage.iter().any(|mime| mime.starts_with("text/"));

        if is_text && !lineage.iter().any(|mime| mime == TEXT) {
            lineage.push(TEXT.to_owned());
        }

        lineage
    }
}

fn comment_in(text: &str, languages: &[String]) -> Option<String> {
    let mut best: Option<(usize, &str)> = None;
    let mut fallback: Option<&str> = None;
    let mut rest = text;

    while let Some(at) = rest.find("<comment") {
        let after = &rest[at + "<comment".len()..];
        let Some(end_tag) = after.find('>') else {
            break;
        };

        let attrs = &after[..end_tag];
        let body = &after[end_tag + 1..];
        let Some(close) = body.find("</comment>") else {
            break;
        };

        let value = body[..close].trim();

        rest = &body[close + "</comment>".len()..];

        if attrs.is_empty() {
            if fallback.is_none() && !value.is_empty() {
                fallback = Some(value);
            }

            continue;
        }

        if !attrs.starts_with(char::is_whitespace) {
            continue;
        }

        if let Some(lang) = xml_lang_in(attrs)
            && let Some(rank) = languages
                .iter()
                .position(|wanted| same_language(wanted, lang))
            && best.is_none_or(|(best_rank, _)| rank < best_rank)
            && !value.is_empty()
        {
            best = Some((rank, value));
        }
    }

    best.map(|(_, value)| value).or(fallback).map(unescaped)
}

fn xml_lang_in(attrs: &str) -> Option<&str> {
    let after = attrs.split("xml:lang=").nth(1)?;
    let quote = after.chars().next().filter(|&ch| ch == '"' || ch == '\'')?;

    let rest = &after[quote.len_utf8()..];
    let end = rest.find(quote)?;

    Some(&rest[..end])
}

fn same_language(first: &str, second: &str) -> bool {
    let normalize = |ch: char| {
        if ch == '-' {
            '_'
        } else {
            ch.to_ascii_lowercase()
        }
    };

    first.len() == second.len()
        && first
            .chars()
            .zip(second.chars())
            .all(|(a, b)| normalize(a) == normalize(b))
}

fn unescaped(text: &str) -> String {
    text.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
}

fn of_what_it_holds(start: &[u8]) -> &'static str {
    const KNOWN: [(&[u8], &str); 9] = [
        (b"\x7fELF", "application/x-executable"),
        (b"#!", "application/x-shellscript"),
        (b"\x89PNG", "image/png"),
        (b"\xff\xd8\xff", "image/jpeg"),
        (b"%PDF", "application/pdf"),
        (b"PK\x03\x04", "application/zip"),
        (b"\x1f\x8b", "application/gzip"),
        (b"GIF8", "image/gif"),
        (b"SQLite format 3", "application/vnd.sqlite3"),
    ];

    let is_text = match std::str::from_utf8(start) {
        Ok(text) => !text.contains('\0'),
        Err(error) => error.error_len().is_none() && !start.contains(&0),
    };

    KNOWN
        .into_iter()
        .find(|(mark, _)| start.starts_with(mark))
        .map_or(if is_text { TEXT } else { ANYTHING }, |(_, mime)| mime)
}

#[cfg(test)]
mod tests {
    use std::{env, fs, process, thread};

    use super::{Mimes, of_what_it_holds};

    fn mimes() -> Mimes {
        let folder = env::temp_dir().join(format!(
            "vde-mimes-{}-{:?}",
            process::id(),
            thread::current().id()
        ));

        fs::create_dir_all(&folder).unwrap();
        fs::write(
            folder.join("globs2"),
            "# made up\n50:application/gzip:*.gz\n50:application/x-tar-gz:*.tar.gz\n\
             50:text/x-c++src:*.C:cs\n50:text/x-csrc:*.c\n50:text/x-makefile:makefile\n\
             10:text/plain:*.c\n50:application/x-trash:*~\n50:text/x-readme:readme*\n",
        )
        .unwrap();
        fs::write(folder.join("subclasses"), "text/x-c++src text/x-csrc\n").unwrap();
        fs::write(folder.join("aliases"), "text/x-c text/x-csrc\n").unwrap();
        fs::write(
            folder.join("generic-icons"),
            "application/gzip:package-x-generic\n",
        )
        .unwrap();

        let mimes = Mimes::within(std::slice::from_ref(&folder));

        fs::remove_dir_all(&folder).unwrap();
        mimes
    }

    #[test]
    fn a_file_is_known_by_the_longest_end_of_its_name() {
        let mimes = mimes();
        let of = |name| mimes.of_a_name(name);

        assert_eq!(of("a.gz"), Some("application/gzip"));
        assert_eq!(of("a.b.tar.gz"), Some("application/x-tar-gz"));
        assert_eq!(of("A.TAR.GZ"), Some("application/x-tar-gz"));
        assert_eq!(of("a.c"), Some("text/x-csrc"));
        assert_eq!(of("a.C"), Some("text/x-c++src"));
        assert_eq!(of("Makefile"), Some("text/x-makefile"));
        assert_eq!(of("notes~"), Some("application/x-trash"));
        assert_eq!(of("nothing"), None);
        assert_eq!(of(""), None);
    }

    #[test]
    fn a_kind_is_opened_by_what_opens_those_it_comes_from() {
        let mimes = mimes();

        assert_eq!(
            mimes.lineage("text/x-c++src"),
            ["text/x-c++src", "text/x-csrc", "text/plain"]
        );
        assert_eq!(mimes.lineage("text/x-c")[0], "text/x-csrc");
        assert_eq!(mimes.lineage("image/png"), ["image/png"]);
        assert_eq!(
            mimes.icons_of("application/gzip"),
            [
                "application-gzip",
                "package-x-generic",
                "application-x-generic",
                "unknown"
            ]
        );
    }

    #[test]
    fn a_file_without_an_end_is_known_by_what_it_holds() {
        assert_eq!(
            of_what_it_holds(b"#!/bin/sh\n"),
            "application/x-shellscript"
        );
        assert_eq!(of_what_it_holds("Grüße".as_bytes()), "text/plain");
        assert_eq!(of_what_it_holds(&"ü".as_bytes()[..1]), "text/plain");
        assert_eq!(of_what_it_holds(b"a\0b"), "application/octet-stream");
        assert_eq!(of_what_it_holds(b""), "text/plain");
    }

    #[test]
    fn endings_of_a_type_follow_their_weight_and_merge_aliases() {
        let folder = env::temp_dir().join(format!(
            "vde-mimes-endings-{}-{:?}",
            process::id(),
            thread::current().id()
        ));

        fs::create_dir_all(&folder).unwrap();
        fs::write(
            folder.join("aliases"),
            "image/x-png image/png\napplication/x-pdf application/pdf\n",
        )
        .unwrap();
        fs::write(
            folder.join("globs2"),
            "50:image/jpeg:*.jpg\n\
             50:image/jpeg:*.jpeg\n\
             60:image/jpeg:*.jpe\n\
             40:image/jpeg:*.jfif\n\
             50:image/x-png:*.png\n\
             50:image/png:*.png\n\
             80:image/png:*.apng\n\
             50:application/x-pdf:*.pdf\n",
        )
        .unwrap();

        let mimes = Mimes::within(std::slice::from_ref(&folder));

        assert_eq!(
            mimes.endings_of("image/jpeg"),
            [".jpe", ".jpg", ".jpeg", ".jfif"]
        );
        assert_eq!(mimes.endings_of("image/png"), [".apng", ".png"]);
        assert_eq!(mimes.endings_of("image/x-png"), [".apng", ".png"]);
        assert_eq!(mimes.endings_of("application/pdf"), [".pdf"]);
        assert!(mimes.endings_of("application/octet-stream").is_empty());

        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_name_follows_the_persons_language_and_falls_back_to_english() {
        let folder = env::temp_dir().join(format!(
            "vde-mimes-lang-{}-{:?}",
            process::id(),
            thread::current().id()
        ));

        fs::create_dir_all(folder.join("image")).unwrap();
        fs::write(folder.join("aliases"), "image/x-png image/png\n").unwrap();
        fs::write(
            folder.join("image/png.xml"),
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
             <mime-type xmlns=\"http://www.freedesktop.org/standards/shared-mime-info\" type=\"image/png\">\n\
               <comment>PNG image</comment>\n\
               <comment xml:lang=\"de\">PNG-Bild</comment>\n\
               <comment xml:lang=\"pt-BR\">imagem PNG &amp; alfa</comment>\n\
               <comment xml:lang=\"pl\">obraz PNG</comment>\n\
             </mime-type>\n",
        )
        .unwrap();

        let mimes = Mimes::within(std::slice::from_ref(&folder));
        let in_lang = |langs: &[&str]| {
            let langs: Vec<String> = langs.iter().map(|lang| (*lang).to_owned()).collect();

            mimes.name_of_in("image/png", &langs)
        };

        assert_eq!(in_lang(&["de_DE", "de"]), "PNG-Bild");
        assert_eq!(in_lang(&["pt_BR", "pt"]), "Imagem PNG & alfa");
        assert_eq!(in_lang(&["pl_PL", "pl"]), "Obraz PNG");
        assert_eq!(in_lang(&["fr_FR", "fr"]), "PNG image");
        assert_eq!(in_lang(&[]), "PNG image");
        assert_eq!(
            mimes.name_of_in("image/x-png", &["de".to_owned()]),
            "PNG-Bild"
        );
        assert_eq!(
            mimes.name_of_in("model/stl", &["de".to_owned()]),
            "model/stl"
        );

        fs::remove_dir_all(&folder).unwrap();
    }
}
