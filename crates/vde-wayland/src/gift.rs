use std::{
    os::fd::OwnedFd,
    path::PathBuf,
    sync::mpsc::Sender,
    thread::{self, JoinHandle},
};

use crate::{
    Waker,
    given::{FILES, TEXT},
    transfer::{Arrived, Bounds, Source, all_of, files_in, paths_in},
};

const TITLED: [&str; 2] = ["text/x-moz-url", "_NETSCAPE_URL"];
const PROMISED_NAME: &str = "application/x-moz-file-promise-dest-filename";
const WHOLE_FILE: &str = "application/octet-stream";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Gift {
    pub address: Option<String>,
    pub title: Option<String>,
    pub name: Option<String>,
    pub pictures: Vec<Vec<u8>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Piece {
    List,
    Titled,
    Text,
    PromisedName,
    WholeFile { name: String },
    Picture,
}

pub(crate) struct Bringing {
    pub at: Source,
    pub arrived: Sender<Arrived>,
    pub brings: Sender<Gift>,
    pub waker: Waker,
}

pub(crate) fn pieces_of(offered: &[String]) -> Vec<(Piece, &str)> {
    let first_of = |kinds: &[&str]| {
        kinds
            .iter()
            .find_map(|wanted| offered.iter().find(|offered| offered == wanted))
            .map(String::as_str)
    };
    let whole_file = offered
        .iter()
        .find_map(|kind| Some((Piece::WholeFile { name: named(kind)? }, kind.as_str())));

    [
        first_of(&[FILES]).map(|kind| (Piece::List, kind)),
        first_of(&TITLED).map(|kind| (Piece::Titled, kind)),
        first_of(&TEXT).map(|kind| (Piece::Text, kind)),
        first_of(&[PROMISED_NAME]).map(|kind| (Piece::PromisedName, kind)),
        whole_file,
        picture_among(offered).map(|kind| (Piece::Picture, kind)),
    ]
    .into_iter()
    .flatten()
    .collect()
}

pub(crate) fn kind_to_keep(offered: &[String]) -> Option<&str> {
    pieces_of(offered)
        .into_iter()
        .find(|(piece, _)| {
            matches!(
                piece,
                Piece::Titled | Piece::WholeFile { .. } | Piece::Picture
            )
        })
        .map(|(_, kind)| kind)
}

pub(crate) fn receive(
    pipes: Vec<(Piece, OwnedFd)>,
    bringing: Bringing,
    bounds: Bounds,
    once_read: impl FnOnce(bool) + Send + 'static,
) -> JoinHandle<()> {
    thread::spawn(move || {
        let pieces = all_of(pipes, bounds, || true);

        once_read(!pieces.is_empty());

        let Bringing {
            at,
            arrived,
            brings,
            waker,
        } = bringing;
        let (text, files, brought) = told_by(pieces);

        let has_something = files.is_empty() && brought != Gift::default();

        if has_something {
            let _ = brings.send(brought);
        }

        if has_something || !text.trim().is_empty() {
            let _ = arrived.send(Arrived {
                from: at,
                text,
                files,
                are_cut: false,
            });
        }

        waker.wake();
    })
}

fn told_by(pieces: Vec<(Piece, Vec<u8>)>) -> (String, Vec<PathBuf>, Gift) {
    let mut text = String::new();
    let mut files = Vec::new();
    let mut listed = None;
    let mut promised = None;
    let mut brought = Gift::default();

    for (piece, bytes) in pieces {
        match piece {
            Piece::List => {
                let list = String::from_utf8_lossy(&bytes);

                files = files_in(&list);
                text = format!("{} ", paths_in(&list));
                listed = list
                    .lines()
                    .map(str::trim)
                    .find(|line| !line.is_empty() && !line.starts_with('#'))
                    .map(str::to_owned);
            }

            Piece::Titled => {
                let told = narrow(&bytes);
                let mut lines = told.lines().map(str::trim);

                brought.address = lines.next().filter(|line| !line.is_empty()).map(Into::into);
                brought.title = lines.next().filter(|line| !line.is_empty()).map(Into::into);
            }

            Piece::Text if text.trim().is_empty() => {
                text = String::from_utf8_lossy(&bytes).into_owned();
            }

            Piece::Text => {}
            Piece::PromisedName => promised = Some(narrow(&bytes)).filter(|name| !name.is_empty()),

            Piece::WholeFile { name } => {
                brought.name = Some(name).filter(|name| !name.is_empty());
                brought.pictures.extend(held(bytes));
            }

            Piece::Picture => brought.pictures.extend(held(bytes)),
        }
    }

    brought.address = brought.address.or(listed);
    brought.name = brought.name.or(promised);
    (text, files, brought)
}

fn held(bytes: Vec<u8>) -> Option<Vec<u8>> {
    (!bytes.is_empty()).then_some(bytes)
}

fn narrow(bytes: &[u8]) -> String {
    let (bytes, is_backwards) = match bytes {
        [0xff, 0xfe, rest @ ..] => (rest, false),
        [0xfe, 0xff, rest @ ..] => (rest, true),
        [0, _, ..] => (bytes, true),
        _ => (bytes, false),
    };

    let told = match std::str::from_utf8(bytes) {
        Ok(told) if !told.contains('\0') => told.to_owned(),

        _ => {
            let units: Vec<u16> = bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| {
                    if is_backwards {
                        u16::from_be_bytes(*pair)
                    } else {
                        u16::from_le_bytes(*pair)
                    }
                })
                .collect();

            String::from_utf16_lossy(&units)
        }
    };

    told.trim_end_matches('\0').to_owned()
}

fn named(kind: &str) -> Option<String> {
    let rest = kind
        .strip_prefix(WHOLE_FILE)?
        .trim_start_matches([';', ' '])
        .strip_prefix("name=")?;

    let Some(quoted) = rest.strip_prefix('"') else {
        return Some(rest.to_owned());
    };

    let mut name = String::new();
    let mut letters = quoted.chars();

    while let Some(letter) = letters.next() {
        match letter {
            '"' => break,
            '\\' => name.extend(letters.next()),
            letter => name.push(letter),
        }
    }

    Some(name)
}

fn picture_among(offered: &[String]) -> Option<&str> {
    const AS_IT_WAS_FIRST: [&str; 7] = [
        "image/svg+xml",
        "image/gif",
        "image/webp",
        "image/avif",
        "image/jxl",
        "image/png",
        "image/jpeg",
    ];

    AS_IT_WAS_FIRST
        .iter()
        .find_map(|wanted| offered.iter().find(|offered| offered == wanted))
        .or_else(|| offered.iter().find(|kind| kind.starts_with("image/")))
        .map(String::as_str)
}

#[cfg(test)]
mod tests {
    use std::{
        path::PathBuf,
        sync::{Arc, mpsc::channel},
        time::Duration,
    };

    use super::{Bringing, Gift, Piece, kind_to_keep, named, narrow, pieces_of, receive};
    use crate::{
        Waker,
        transfer::{Arrived, Bounds, Source, pipe, send},
    };

    const AT: Source = Source::Dropped { x: 1, y: 2 };

    fn offered(kinds: &[&str]) -> Vec<String> {
        kinds.iter().map(|kind| (*kind).to_owned()).collect()
    }

    fn wide(text: &str) -> Vec<u8> {
        text.encode_utf16().flat_map(u16::to_le_bytes).collect()
    }

    fn dropped(given: &[(&str, &[u8])]) -> (Option<Gift>, Option<Arrived>) {
        let kinds: Vec<String> = given.iter().map(|(kind, _)| (*kind).to_owned()).collect();
        let (arrived, arriving) = channel();
        let (brings, bringing) = channel();

        let pipes = pieces_of(&kinds)
            .into_iter()
            .map(|(piece, kind)| {
                let (from, into) = pipe().unwrap();
                let (_, bytes) = given.iter().find(|(known, _)| *known == kind).unwrap();

                send(Arc::<[u8]>::from(*bytes), into);
                (piece, from)
            })
            .collect();

        receive(
            pipes,
            Bringing {
                at: AT,
                arrived,
                brings,
                waker: Waker::new().unwrap(),
            },
            Bounds {
                longest_silence: Duration::from_secs(10),
                ..Bounds::default()
            },
            |is_read| assert!(is_read),
        )
        .join()
        .unwrap();

        (bringing.try_recv().ok(), arriving.try_recv().ok())
    }

    #[test]
    fn a_picture_dragged_from_chromium_comes_with_its_bytes_and_its_name() {
        let (brought, arrived) = dropped(&[
            ("text/uri-list", b"https://example.org/a?b\r\n"),
            ("text/html", b"<img>"),
            (
                "application/octet-stream;name=\"a \\\"b\\\".png\"",
                b"\x89PNG",
            ),
        ]);

        assert_eq!(
            brought,
            Some(Gift {
                address: Some("https://example.org/a?b".to_owned()),
                name: Some("a \"b\".png".to_owned()),
                pictures: vec![b"\x89PNG".to_vec()],
                title: None,
            })
        );
        assert!(arrived.unwrap().files.is_empty());
    }

    #[test]
    fn a_link_dragged_from_firefox_comes_with_its_title_and_is_still_text_for_a_field() {
        let (brought, arrived) = dropped(&[
            (
                "text/x-moz-url",
                &wide("https://example.org/é\nA title\u{0}"),
            ),
            ("text/plain;charset=utf-8", b"https://example.org/"),
        ]);

        assert_eq!(
            brought,
            Some(Gift {
                address: Some("https://example.org/é".to_owned()),
                title: Some("A title".to_owned()),
                ..Gift::default()
            })
        );
        assert_eq!(
            arrived,
            Some(Arrived {
                from: AT,
                text: "https://example.org/".to_owned(),
                files: Vec::new(),
                are_cut: false,
            })
        );
    }

    #[test]
    fn a_picture_alone_arrives_though_nothing_says_a_word_about_it() {
        let (brought, arrived) = dropped(&[("image/jpeg", b"\xff\xd8\xff"), ("image/png", b"p")]);

        assert_eq!(brought.unwrap().pictures, [b"p".to_vec()]);
        assert_eq!(arrived.unwrap().text, "");
    }

    #[test]
    fn files_that_are_named_are_files_and_nothing_is_brought_beside_them() {
        let (brought, arrived) =
            dropped(&[("text/uri-list", b"file:///a/b\r\n"), ("image/png", b"p")]);

        assert_eq!(brought, None);
        assert_eq!(arrived.unwrap().files, [PathBuf::from("/a/b")]);
    }

    #[test]
    fn plain_text_alone_is_nothing_to_keep() {
        assert_eq!(kind_to_keep(&offered(&["text/plain", "text/html"])), None);
        assert_eq!(
            kind_to_keep(&offered(&["text/plain", "image/png"])),
            Some("image/png")
        );
        assert_eq!(named("application/octet-stream"), None);
        assert_eq!(
            pieces_of(&offered(&["application/octet-stream;name=a.png"])),
            [(
                Piece::WholeFile {
                    name: "a.png".to_owned()
                },
                "application/octet-stream;name=a.png"
            )]
        );
    }

    #[test]
    fn wide_and_narrow_letters_are_told_apart() {
        assert_eq!(narrow(b"https://a\nb"), "https://a\nb");
        assert_eq!(narrow(&wide("日本.png")), "日本.png");
        assert_eq!(narrow(b"\xfe\xff\0a"), "a");
        assert_eq!(narrow(b""), "");
    }
}
