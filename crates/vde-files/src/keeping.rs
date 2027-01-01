use std::{
    ffi::OsString,
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    sync::Arc,
    thread,
};

use vde_core::without_percents;
use vde_toolkit::{Desk, wayland::Gift};
use vde_work::{Work, is_a_bin, names_to_try};

use crate::{doing::Deed, files::Message, words};

const LINK_ENDING: &str = ".desktop";
const HEADING: &str = "[Desktop Entry]";
const PICTURE_ENDINGS: [&[&str]; 11] = [
    &["png"],
    &["jpg", "jpeg", "jpe", "jfif"],
    &["gif"],
    &["webp"],
    &["avif"],
    &["heic", "heif"],
    &["jxl"],
    &["bmp"],
    &["tiff", "tif"],
    &["ico"],
    &["svg"],
];

pub fn keep(gift: Arc<Gift>, into: PathBuf, desk: &Desk<Message>) {
    let post = desk.post();

    thread::spawn(move || {
        if is_a_bin(&into) {
            return false;
        }

        post.send(match kept(&gift) {
            Some((name, holds)) => Message::Do(Deed::Start(Work::Keep { into, name, holds })),
            None => Message::Say(words::drop_not_kept().to_owned()),
        })
    });
}

pub fn address_in(file: &Path) -> Option<String> {
    const MOST: u64 = 64 << 10;

    if file.extension()? != LINK_ENDING.trim_start_matches('.') {
        return None;
    }

    let mut text = String::new();

    File::open(file)
        .ok()?
        .take(MOST)
        .read_to_string(&mut text)
        .ok()?;

    let lines = || {
        text.lines()
            .map(str::trim)
            .skip_while(|line| *line != HEADING)
            .skip(1)
            .take_while(|line| !line.starts_with('['))
    };
    let said = |key: &str| {
        lines().find_map(|line| {
            let (known, said) = line.split_once('=')?;

            (known.trim_end() == key).then(|| said.trim_start())
        })
    };

    said("URL")
        .filter(|_| said("Type") == Some("Link"))
        .and_then(link_to)
}

fn kept(gift: &Gift) -> Option<(OsString, Arc<[u8]>)> {
    let picture = gift
        .pictures
        .iter()
        .find_map(|bytes| Some((name_of_a_picture(gift, endings_of(bytes)?), bytes)));

    if let Some((name, bytes)) = picture {
        return Some((fitted(&name), Arc::from(bytes.as_slice())));
    }

    let address = link_to(gift.address.as_deref()?)?;
    let title = gift
        .title
        .as_deref()
        .map(cleaned)
        .filter(|title| !title.is_empty());

    let called = title.unwrap_or_else(|| bare(&address).to_owned());
    let text = format!(
        "{HEADING}\nType=Link\nName={}\nURL={address}\nIcon=text-html\n",
        called.replace('\\', "\\\\")
    );

    Some((
        fitted(&format!("{}{LINK_ENDING}", as_a_name(&called))),
        Arc::from(text.into_bytes()),
    ))
}

fn name_of_a_picture(gift: &Gift, endings: &[&str]) -> String {
    let of_the_address = gift.address.as_deref().and_then(last_part);
    let is_a_picture = |name: &String| ending_in(name).is_some();

    let named = [
        gift.name.clone(),
        of_the_address.clone().filter(is_a_picture),
        gift.title.clone(),
        of_the_address,
    ]
    .into_iter()
    .flatten()
    .map(|name| as_a_name(&name))
    .find(|name| !stem_of(name).is_empty())
    .unwrap_or_else(|| words::drop_picture().to_owned());

    match ending_in(&named) {
        Some(ending) if endings.contains(&ending.as_str()) => named,
        _ => format!("{}.{}", stem_of(&named), endings[0]),
    }
}

fn ending_in(name: &str) -> Option<String> {
    let (_, ending) = name.rsplit_once('.')?;
    let ending = ending.to_lowercase();

    PICTURE_ENDINGS
        .iter()
        .any(|endings| endings.contains(&ending.as_str()))
        .then_some(ending)
}

fn stem_of(name: &str) -> &str {
    match name.rsplit_once('.') {
        Some((stem, _)) if ending_in(name).is_some() => stem,
        _ => name,
    }
}

fn endings_of(bytes: &[u8]) -> Option<&'static [&'static str]> {
    let ending = match bytes {
        [0x89, b'P', b'N', b'G', ..] => "png",
        [0xff, 0xd8, 0xff, ..] => "jpg",
        [b'G', b'I', b'F', b'8', ..] => "gif",
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => "webp",

        [_, _, _, _, b'f', b't', b'y', b'p', brand @ ..] => match brand.first_chunk::<4>()? {
            b"avif" | b"avis" => "avif",
            b"heic" | b"heix" | b"mif1" | b"msf1" => "heic",
            _ => return None,
        },

        [0xff, 0x0a, ..] | [0, 0, 0, 0x0c, b'J', b'X', b'L', b' ', ..] => "jxl",
        [b'B', b'M', _, _, _, _, 0, 0, 0, 0, ..] => "bmp",
        [b'I', b'I', 0x2a, 0, ..] | [b'M', b'M', 0, 0x2a, ..] => "tiff",
        [0, 0, 1, 0, ..] => "ico",
        bytes if is_drawn_in_words(bytes) => "svg",
        _ => return None,
    };

    PICTURE_ENDINGS
        .into_iter()
        .find(|endings| endings[0] == ending)
}

fn is_drawn_in_words(bytes: &[u8]) -> bool {
    const LOOKED_AT: usize = 4096;
    const BEGINS: [&str; 4] = ["<?xml", "<!--", "<!doctype svg", "<svg"];

    let start = String::from_utf8_lossy(&bytes[..bytes.len().min(LOOKED_AT)]).to_lowercase();
    let start = start.trim_start_matches('\u{feff}').trim_start();

    BEGINS.iter().any(|begins| start.starts_with(begins))
        && start.contains("<svg")
        && !start.contains("<html")
}

fn link_to(address: &str) -> Option<String> {
    const LED_TO: [&str; 4] = ["http", "https", "ftp", "mailto"];

    let (scheme, rest) = address.split_once(':')?;
    let is_plain = !address.chars().any(char::is_control);

    (is_plain
        && !rest.is_empty()
        && LED_TO
            .iter()
            .any(|known| scheme.eq_ignore_ascii_case(known)))
    .then(|| address.replace(' ', "%20"))
}

fn bare(address: &str) -> &str {
    let (_, rest) = address.split_once(':').unwrap_or_default();

    rest.trim_matches('/')
}

fn last_part(address: &str) -> Option<String> {
    let (_, rest) = address.split_once("://")?;
    let path = rest.split(['?', '#']).next()?;
    let (_, part) = path.trim_end_matches('/').rsplit_once('/')?;

    Some(String::from_utf8_lossy(&without_percents(part)).into_owned())
}

fn cleaned(told: &str) -> String {
    let turns_the_line = |letter: char| matches!(letter, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    let plain: String = told
        .chars()
        .filter(|letter| !turns_the_line(*letter))
        .map(|letter| if letter.is_control() { ' ' } else { letter })
        .collect();

    plain.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn as_a_name(told: &str) -> String {
    cleaned(told)
        .replace('/', "-")
        .trim_start_matches(['.', ' '])
        .to_owned()
}

fn fitted(name: &str) -> OsString {
    names_to_try(name.as_ref(), false)
        .next()
        .unwrap_or_else(|| name.into())
}

#[cfg(test)]
mod tests {
    use std::{env, fs, path::PathBuf, process, sync::Arc, time::Duration};

    use vde_toolkit::{App, Desk, wayland::Gift};

    use super::{address_in, kept};
    use crate::{
        doing::Deed,
        files::{Files, Message},
        words,
    };

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";
    const JPEG: &[u8] = b"\xff\xd8\xff\xe0";

    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let folder = env::temp_dir().join(format!("vde-keeping-{name}-{}", process::id()));

            fs::create_dir_all(&folder).unwrap();
            Self(folder)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn picture(name: Option<&str>, address: Option<&str>, title: Option<&str>) -> Gift {
        Gift {
            name: name.map(Into::into),
            address: address.map(Into::into),
            title: title.map(Into::into),
            pictures: vec![PNG.to_vec()],
        }
    }

    fn link(address: &str, title: Option<&str>) -> Gift {
        Gift {
            address: Some(address.to_owned()),
            title: title.map(Into::into),
            ..Gift::default()
        }
    }

    fn named(gift: &Gift) -> String {
        kept(gift).unwrap().0.into_string().unwrap()
    }

    #[test]
    fn a_picture_is_called_as_it_was_and_ends_as_what_it_is() {
        for (name, address, title, called) in [
            (Some("a.png"), None, None, "a.png"),
            (Some("a.PNG"), None, None, "a.PNG"),
            (Some("a.jpg"), None, None, "a.png"),
            (Some("v1.2"), None, None, "v1.2.png"),
            (Some("../../etc/a\n.png"), None, None, "-..-etc-a .png"),
            (Some("\u{202e}gnp.a"), None, None, "gnp.a.png"),
            (
                None,
                Some("https://example.org/x/b%20c.webp?w=1#d"),
                Some("Title"),
                "b c.png",
            ),
            (
                None,
                Some("https://example.org/x/view"),
                Some("A title"),
                "A title.png",
            ),
            (None, Some("https://example.org/x/view"), None, "view.png"),
            (None, Some("https://example.org/"), None, "Picture.png"),
            (
                None,
                Some("data:image/png;base64,AA/b"),
                None,
                "Picture.png",
            ),
            (Some(".png"), None, None, "png.png"),
            (None, None, None, "Picture.png"),
        ] {
            assert_eq!(named(&picture(name, address, title)), called, "{name:?}");
        }

        let long = named(&picture(Some(&"é".repeat(300)), None, None));

        assert!(long.len() <= 255 && long.ends_with("é.png"));
    }

    #[test]
    fn what_a_picture_is_says_what_it_holds_and_not_what_it_was_called() {
        let ends = |bytes: &[u8]| {
            kept(&Gift {
                name: Some("a".to_owned()),
                pictures: vec![b"no picture".to_vec(), bytes.to_vec()],
                ..Gift::default()
            })
            .map(|(name, _)| name.into_string().unwrap())
        };

        for (bytes, called) in [
            (JPEG, "a.jpg"),
            (b"GIF89a", "a.gif"),
            (b"RIFF\0\0\0\0WEBPVP8 ", "a.webp"),
            (b"\0\0\0\x1cftypavif\0", "a.avif"),
            (b"<?xml version='1.0'?>\n<svg/>", "a.svg"),
        ] {
            assert_eq!(ends(bytes).as_deref(), Some(called));
        }

        assert_eq!(ends(b"#!/bin/sh"), None);
        assert_eq!(ends(b"<!-- a --><html><svg/></html>"), None);
    }

    #[test]
    fn a_link_is_kept_as_a_file_that_leads_back_to_it() {
        let scratch = Scratch::new("link");
        let (name, holds) = kept(&link(
            "https://example.org/a b?c=1",
            Some("News / to\\day\nURL=https://example.net/"),
        ))
        .unwrap();

        assert_eq!(name, "News - to\\day URL=https:--example.net-.desktop");
        assert_eq!(
            String::from_utf8_lossy(&holds),
            "[Desktop Entry]\nType=Link\nName=News / to\\\\day URL=https://example.net/\n\
             URL=https://example.org/a%20b?c=1\nIcon=text-html\n"
        );

        let file = scratch.0.join(&name);

        fs::write(&file, &holds).unwrap();

        assert_eq!(
            address_in(&file).as_deref(),
            Some("https://example.org/a%20b?c=1")
        );
        assert_eq!(
            named(&link("https://example.org/a/", None)),
            "example.org-a.desktop"
        );
    }

    #[test]
    fn only_what_leads_to_a_page_or_a_letter_is_a_link() {
        let scratch = Scratch::new("no-link");
        let file = scratch.0.join("a.desktop");

        for address in ["javascript:alert(1)", "file:///etc/passwd", "data:,a", "a"] {
            assert_eq!(kept(&link(address, Some("a"))), None, "{address}");

            fs::write(
                &file,
                format!("[Desktop Entry]\nType=Link\nURL={address}\n"),
            )
            .unwrap();

            assert_eq!(address_in(&file), None, "{address}");
        }

        fs::write(
            &file,
            "[Desktop Entry]\nType=Application\nURL=https://example.org/\n",
        )
        .unwrap();

        assert_eq!(address_in(&file), None);
    }

    #[test]
    fn a_picture_let_go_over_a_folder_lies_in_it_and_is_undone() {
        const PATIENCE: Duration = Duration::from_secs(10);

        let scratch = Scratch::new("dropped");
        let mut files = Files::new(scratch.0.clone());
        let mut desk = Desk::default();

        for (gift, name) in [
            (picture(Some("a.png"), None, None), "a.png"),
            (picture(Some("a.png"), None, None), "a (2).png"),
            (link("https://example.org/", Some("b")), "b.desktop"),
        ] {
            files.does(Deed::Keep(Arc::new(gift), scratch.0.clone()), &mut desk);

            while !scratch.0.join(name).exists() || !files.doing.running.is_empty() {
                let message = desk.next_posted(PATIENCE).expect("an answer");

                files.update(message, &mut desk);
            }
        }

        assert_eq!(fs::read(scratch.0.join("a (2).png")).unwrap(), PNG);

        files.does(
            Deed::Keep(Arc::new(Gift::default()), scratch.0.clone()),
            &mut desk,
        );

        loop {
            let message = desk.next_posted(PATIENCE).expect("an answer");

            if matches!(&message, Message::Say(said) if said == words::drop_not_kept()) {
                break;
            }

            files.update(message, &mut desk);
        }

        assert_eq!(fs::read_dir(&scratch.0).unwrap().count(), 3);
    }
}
