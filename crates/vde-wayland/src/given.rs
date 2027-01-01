use std::{
    fmt,
    path::PathBuf,
    process,
    sync::{Arc, OnceLock},
};

use vde_core::{Secret, address_of};

use crate::transfer;

pub(crate) const FILES: &str = "text/uri-list";
pub(crate) const FILES_AND_WHY: &str = "x-special/gnome-copied-files";
pub(crate) const SECRET: &str = "x-kde-passwordManagerHint";
pub(crate) const ARE_CUT: &str = "application/x-kde-cutselection";
pub(crate) const MADE_WHEN_ASKED: &str = "application/x-vde-made-when-asked";
const PICTURE: &str = "image/png";
pub(crate) const TEXT: [&str; 5] = [
    "text/plain;charset=utf-8",
    "UTF8_STRING",
    "text/plain",
    "STRING",
    "TEXT",
];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Files {
    pub paths: Vec<PathBuf>,
    pub are_cut: bool,
}

#[derive(Clone, Debug)]
pub(crate) enum Said {
    Open(Arc<str>),
    Secret(Arc<Secret>),
    Bytes(Arc<[u8]>),
}

pub(crate) struct LazyFiles {
    make: Arc<dyn Fn() -> Files + Send + Sync>,
    resolved: OnceLock<Files>,
}

#[derive(Debug)]
pub(crate) struct Given {
    pub text: Said,
    pub files: Option<Files>,
    kinds: Vec<(String, Said)>,
    lazy: Option<Arc<LazyFiles>>,
}

impl fmt::Debug for LazyFiles {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("LazyFiles")
    }
}

impl LazyFiles {
    fn new(make: Arc<dyn Fn() -> Files + Send + Sync>) -> Self {
        Self {
            make,
            resolved: OnceLock::new(),
        }
    }

    pub fn said_as(&self, kind: &str) -> Option<Said> {
        if kind == ARE_CUT {
            return Some(Said::Open(Arc::from("0")));
        }

        let holds_the_files = [FILES, FILES_AND_WHY].contains(&kind) || TEXT.contains(&kind);

        if !holds_the_files {
            return None;
        }

        let files = self.resolved.get_or_init(|| (self.make)());

        Given::of_files(files).said_as(kind)
    }
}

impl Said {
    pub fn reveal(&self) -> &str {
        match self {
            Self::Open(text) => text,
            Self::Secret(secret) => secret.reveal(),
            Self::Bytes(_) => "",
        }
    }
}

impl transfer::Bytes for Said {
    fn as_bytes(&self) -> &[u8] {
        match self {
            Self::Bytes(bytes) => bytes,
            Self::Open(_) | Self::Secret(_) => self.reveal().as_bytes(),
        }
    }
}

impl Given {
    pub fn of_text(text: &str) -> Self {
        let text = Said::Open(Arc::from(text));

        Self {
            kinds: of_text(&text).collect(),
            text,
            files: None,
            lazy: None,
        }
    }

    pub fn of_a_secret(secret: &Secret) -> Self {
        const SAYS_SO: &str = "secret";

        let text = Said::Secret(Arc::new(secret.clone()));
        let mark = (SECRET.to_owned(), Said::Open(Arc::from(SAYS_SO)));

        Self {
            kinds: of_text(&text).chain([mark]).collect(),
            text,
            files: None,
            lazy: None,
        }
    }

    pub fn of_a_picture(png: Arc<[u8]>) -> Self {
        Self {
            text: Said::Open(Arc::from("")),
            files: None,
            kinds: vec![(PICTURE.to_owned(), Said::Bytes(png))],
            lazy: None,
        }
    }

    pub const fn is_a_secret(&self) -> bool {
        matches!(self.text, Said::Secret(_))
    }

    pub fn of_lazy_files(make: Arc<dyn Fn() -> Files + Send + Sync>) -> Self {
        let empty = Said::Open(Arc::from(""));
        let kinds = [FILES, FILES_AND_WHY, ARE_CUT, MADE_WHEN_ASKED]
            .into_iter()
            .map(|kind| (kind.to_owned(), empty.clone()))
            .chain(of_text(&empty))
            .collect();

        Self {
            text: empty,
            files: None,
            kinds,
            lazy: Some(Arc::new(LazyFiles::new(make))),
        }
    }

    pub fn lazy_files(&self) -> Option<Arc<LazyFiles>> {
        self.lazy.clone()
    }

    pub fn of_files(files: &Files) -> Self {
        let addresses: Vec<String> = files.paths.iter().map(|path| address_of(path)).collect();
        let paths: Vec<String> = files
            .paths
            .iter()
            .map(|path| path.display().to_string())
            .collect();
        let why = if files.are_cut { "cut" } else { "copy" };
        let said: Arc<str> = Arc::from(if files.are_cut { "1" } else { "0" });
        let text = Said::Open(Arc::from(paths.join("\n")));
        let list: String = addresses
            .iter()
            .map(|address| format!("{address}\r\n"))
            .collect();

        let of_files = [
            (FILES, Arc::from(list)),
            (
                FILES_AND_WHY,
                Arc::from(format!("{why}\n{}", addresses.join("\n"))),
            ),
            (ARE_CUT, said),
        ];

        Self {
            kinds: of_files
                .into_iter()
                .map(|(kind, said)| (kind.to_owned(), Said::Open(said)))
                .chain(of_text(&text))
                .collect(),
            text,
            files: Some(files.clone()),
            lazy: None,
        }
    }

    pub fn kinds(&self) -> impl Iterator<Item = String> {
        self.kinds
            .iter()
            .map(|(kind, _)| kind.clone())
            .chain([kind_of_ours()])
    }

    pub fn said_as(&self, kind: &str) -> Option<Said> {
        self.kinds
            .iter()
            .find(|(known, _)| known == kind)
            .map(|(_, said)| said.clone())
    }
}

pub(crate) fn kind_of_ours() -> String {
    format!("application/x-vde-copy-{}", process::id())
}

fn of_text(text: &Said) -> impl Iterator<Item = (String, Said)> {
    TEXT.into_iter().map(|kind| (kind.to_owned(), text.clone()))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use vde_core::Secret;

    use super::{ARE_CUT, FILES, FILES_AND_WHY, Files, Given, PICTURE, SECRET, TEXT};
    use crate::transfer::{Bounds, Bytes, patience_for};

    #[test]
    fn a_picture_is_given_byte_for_byte_and_as_nothing_else() {
        let png = [0x89, b'P', b'N', b'G', 0, 0xff];
        let given = Given::of_a_picture(png.as_slice().into());

        assert_eq!(given.said_as(PICTURE).unwrap().as_bytes(), png);
        assert!(given.said_as("text/plain").is_none());
        assert!(!given.is_a_secret());
    }

    #[test]
    fn a_secret_is_given_as_text_with_the_mark_that_keeps_it_out_of_the_history() {
        let given = Given::of_a_secret(&Secret::of("hunter2"));
        let said = |kind: &str| given.said_as(kind).map(|said| said.reveal().to_owned());

        assert!(given.is_a_secret());
        assert!(!Given::of_text("hunter2").is_a_secret());
        assert_eq!(said(SECRET).as_deref(), Some("secret"));
        assert!(
            TEXT.iter()
                .all(|kind| said(kind).as_deref() == Some("hunter2"))
        );
        assert!(given.kinds().any(|kind| kind == SECRET));
        assert!(!Given::of_text("hunter2").kinds().any(|kind| kind == SECRET));
        assert!(!format!("{given:?}").contains("hunter2"));
    }

    #[test]
    fn files_are_given_as_every_kind_other_file_managers_read() {
        let given = Given::of_files(&Files {
            paths: vec![PathBuf::from("/a b"), PathBuf::from("/c")],
            are_cut: true,
        });
        let said = |kind| given.said_as(kind).map(|said| said.reveal().to_owned());

        assert_eq!(
            said(FILES).as_deref(),
            Some("file:///a%20b\r\nfile:///c\r\n")
        );
        assert_eq!(
            said(FILES_AND_WHY).as_deref(),
            Some("cut\nfile:///a%20b\nfile:///c")
        );
        assert_eq!(said(ARE_CUT).as_deref(), Some("1"));
        assert_eq!(said("text/plain").as_deref(), Some("/a b\n/c"));
        assert_eq!(said("image/png"), None);
    }

    #[test]
    fn lazy_files_are_built_only_once_when_asked_for() {
        use std::sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        };

        let calls = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&calls);
        let given = Given::of_lazy_files(Arc::new(move || {
            counter.fetch_add(1, Ordering::Relaxed);
            Files {
                paths: vec![PathBuf::from("/tmp/unpacked.txt")],
                are_cut: false,
            }
        }));

        assert_eq!(calls.load(Ordering::Relaxed), 0);
        assert!(given.kinds().any(|kind| kind == FILES));

        let lazy = given.lazy_files().unwrap();

        assert_eq!(calls.load(Ordering::Relaxed), 0);
        assert_eq!(
            lazy.said_as(FILES)
                .map(|said| said.reveal().to_owned())
                .as_deref(),
            Some("file:///tmp/unpacked.txt\r\n")
        );
        assert_eq!(
            lazy.said_as("text/plain")
                .map(|said| said.reveal().to_owned())
                .as_deref(),
            Some("/tmp/unpacked.txt")
        );
        assert_eq!(calls.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn what_is_only_made_when_asked_is_waited_for_longer() {
        let made_later = Given::of_lazy_files(std::sync::Arc::new(Files::default));
        let at_hand = Given::of_files(&Files::default());
        let patience = |given: &Given| patience_for(&given.kinds().collect::<Vec<_>>());

        assert!(patience(&made_later).longest_silence >= std::time::Duration::from_secs(600));
        assert_eq!(
            patience(&at_hand).longest_silence,
            Bounds::default().longest_silence
        );
    }

    #[test]
    fn nothing_is_made_for_a_kind_that_does_not_hold_the_files() {
        use std::sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        };

        let calls = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&calls);
        let lazy = Given::of_lazy_files(Arc::new(move || {
            counter.fetch_add(1, Ordering::Relaxed);
            Files::default()
        }))
        .lazy_files()
        .unwrap();

        assert_eq!(
            lazy.said_as(ARE_CUT)
                .map(|said| said.reveal().to_owned())
                .as_deref(),
            Some("0")
        );
        assert!(lazy.said_as(&super::kind_of_ours()).is_none());
        assert!(lazy.said_as("image/png").is_none());
        assert_eq!(calls.load(Ordering::Relaxed), 0);
    }
}
