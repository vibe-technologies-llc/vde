use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    rc::Rc,
    thread,
};

use vde_core::Secret;
use vde_toolkit::{Button, Choice, Desk, Element, Leaf, SecretTyping, Tone, Typing, widgets::Icon};
use vde_words::common;
use vde_work::{
    Asked, Choosing, Error as WorkError, Format, Outcome, Wanted, Why, Work, checked_name, name_of,
};

use crate::{
    doing::Deed,
    files::{Files, Message},
    view, words,
};

#[derive(Clone, Debug)]
pub enum Packs {
    LookInside(PathBuf),
    Unpack(Vec<PathBuf>),
    UnpackTo(Vec<PathBuf>),
    UnpackInto(Vec<PathBuf>, PathBuf),
    Begin(Vec<PathBuf>),
    Named(String),
    As(Format),
    Done,
    Typed(Secret),
    Unlock,
}

#[derive(Debug)]
pub struct Packing {
    pub paths: Vec<PathBuf>,
    pub name: String,
    pub selects: usize,
    pub format: Format,
}

#[derive(Debug)]
pub struct Locked {
    pub archive: PathBuf,
    pub into: PathBuf,
    pub secret: Secret,
    pub is_wrong: bool,
}

#[derive(Debug, Default)]
pub struct Packer {
    pub dialog: Option<Packing>,
    pub asked: Option<Locked>,
    waiting: VecDeque<Locked>,
}

impl Packing {
    fn of(paths: Vec<PathBuf>, folder: &Path, is_one_file: bool) -> Self {
        let name = match paths.as_slice() {
            [path] if is_one_file => {
                let whole = path.file_name().unwrap_or_default();
                let stem = Path::new(whole).file_stem().unwrap_or(whole);

                stem.to_string_lossy().into_owned()
            }

            [path] => name_of(path),
            _ => folder.file_name().map_or_else(
                || words::pack_default_name().to_owned(),
                |name| name.to_string_lossy().into_owned(),
            ),
        };

        Self {
            selects: name.len(),
            name,
            paths,
            format: Format::Zip,
        }
    }

    fn file_name(&self) -> String {
        format!("{}{}", self.name, self.format.ending())
    }

    fn checked(&self) -> Result<(), WorkError> {
        checked_name(self.name.as_ref())?;
        checked_name(self.file_name().as_ref())
    }
}

impl Packer {
    pub fn close_the_dialog(&mut self) {
        self.dialog = None;
    }

    pub fn close_the_lock(&mut self) -> bool {
        self.asked = self.waiting.pop_front();
        self.asked.is_some()
    }

    fn ask(&mut self, locked: Locked) -> bool {
        if self.asked.is_some() {
            self.waiting.push_back(locked);
            return false;
        }

        self.asked = Some(locked);
        true
    }
}

impl Files {
    pub fn packs(&mut self, said: Packs, desk: &mut Desk<Message>) {
        match said {
            Packs::LookInside(archive) => {
                thread::spawn(move || {
                    let program = std::env::current_exe()
                        .ok()
                        .map(|exe| exe.with_file_name("vde-archive"))
                        .filter(|path| path.is_file())
                        .unwrap_or_else(|| PathBuf::from("vde-archive"));
                    let _ = std::process::Command::new(program)
                        .arg("--inside")
                        .arg(archive)
                        .spawn();
                });
            }

            Packs::Unpack(archives) => {
                for archive in archives {
                    let into = archive
                        .parent()
                        .map_or_else(PathBuf::new, Path::to_path_buf);

                    self.unpack(archive, into, None, desk);
                }
            }

            Packs::UnpackTo(archives) => self.choose_where_to_unpack(archives, desk),

            Packs::UnpackInto(archives, into) => {
                for archive in archives {
                    self.unpack(archive, into.clone(), None, desk);
                }
            }

            Packs::Begin(paths) => {
                let listing = &self.shown().listing;
                let is_one_file = matches!(
                    paths.as_slice(),
                    [path] if listing.entry_at(path).is_some_and(|entry| !entry.is_folder)
                );

                self.packer.dialog = Some(Packing::of(paths, self.shown().path(), is_one_file));
                desk.raise(view::PACKING);
            }

            Packs::Named(name) => {
                if let Some(packing) = &mut self.packer.dialog {
                    packing.name = name;
                }
            }

            Packs::As(format) => {
                if let Some(packing) = &mut self.packer.dialog {
                    packing.format = format;
                }
            }

            Packs::Done => {
                if let Some(packing) = self
                    .packer
                    .dialog
                    .take_if(|packing| packing.checked().is_ok())
                {
                    let into = self.shown().path().to_path_buf();
                    let name = packing.file_name().into();

                    desk.leave_the_leaf();
                    self.start_now(
                        Work::Pack {
                            paths: packing.paths,
                            into,
                            name,
                            format: packing.format,
                        },
                        desk,
                    );
                }
            }

            Packs::Typed(secret) => {
                if let Some(locked) = &mut self.packer.asked {
                    locked.secret = secret;
                }
            }

            Packs::Unlock => {
                if let Some(locked) = self
                    .packer
                    .asked
                    .take_if(|locked| !locked.secret.is_empty())
                {
                    desk.leave_the_leaf();
                    self.unpack(locked.archive, locked.into, Some(locked.secret), desk);
                }
            }
        }
    }

    pub fn ask_for_the_password(
        &mut self,
        work: Option<&Work>,
        outcome: &Outcome,
        desk: &mut Desk<Message>,
    ) {
        let Some(Work::Unpack { archive, into, .. }) = work else {
            return;
        };
        let Some(is_wrong) = outcome.failed.iter().find_map(|trouble| match trouble.why {
            Why::Locked(_) => Some(false),
            Why::WrongPassword(_) => Some(true),
            _ => None,
        }) else {
            return;
        };

        let locked = Locked {
            archive: archive.clone(),
            into: into.clone(),
            secret: Secret::default(),
            is_wrong,
        };

        if self.packer.ask(locked) {
            desk.raise(view::LOCKED);
        }
    }

    fn unpack(
        &mut self,
        archive: PathBuf,
        into: PathBuf,
        password: Option<Secret>,
        desk: &mut Desk<Message>,
    ) {
        self.start_now(
            Work::Unpack {
                archive,
                into,
                password,
            },
            desk,
        );
    }

    fn choose_where_to_unpack(&self, archives: Vec<PathBuf>, desk: &Desk<Message>) {
        let choosing = Choosing {
            title: words::unpack_to_title().to_owned(),
            accept: Some(words::unpack_done().to_owned()),
            wanted: Wanted::Folders { several: false },
            folder: Some(self.shown().path().to_path_buf()),
            parent: desk.post().name_of_the_window(),
            ..Choosing::default()
        };
        let post = desk.post();

        thread::spawn(move || match choosing.put(&Asked::default()) {
            Ok(chosen) => {
                if let Some(into) = chosen.and_then(|chosen| chosen.paths.into_iter().next()) {
                    post.send(Message::Packs(Packs::UnpackInto(archives, into)));
                }
            }

            Err(_) => {
                post.send(Message::Say(words::unpack_to_failed().to_owned()));
            }
        });
    }
}

pub fn is_an_archive(kind: &str) -> bool {
    const ARCHIVES: [&str; 17] = [
        "application/zip",
        "application/x-7z-compressed",
        "application/x-tar",
        "application/x-compressed-tar",
        "application/x-xz-compressed-tar",
        "application/x-zstd-compressed-tar",
        "application/x-bzip-compressed-tar",
        "application/x-bzip2-compressed-tar",
        "application/x-bzip1-compressed-tar",
        "application/gzip",
        "application/x-xz",
        "application/zstd",
        "application/x-zstd",
        "application/x-bzip",
        "application/x-bzip2",
        "application/vnd.rar",
        "application/x-rar",
    ];

    ARCHIVES.contains(&kind)
}

pub fn leaf(files: &Files) -> Option<Leaf<Message>> {
    const FORMATS: [(&str, Format); 4] = [
        ("ZIP", Format::Zip),
        ("tar.gz", Format::TarGzip),
        ("tar.xz", Format::TarXz),
        ("7z", Format::SevenZip),
    ];

    let packing = files.packer.dialog.as_ref()?;
    let says = |said| Message::Packs(said);
    let checked = packing.checked();

    let done = checked.is_ok().then(|| says(Packs::Done));
    let heading = match packing.paths.as_slice() {
        [path] => words::pack_one(name_of(path)),
        several => words::pack_many(several.len() as u64),
    };

    let mut parts = vec![
        Element::heading(heading),
        Element::Typing(Typing {
            key: "packing".to_owned(),
            text: packing.name.clone(),
            unless_typed: words::pack_name().to_owned(),
            icon: None,
            takes_the_keys: true,
            is_wide: true,
            selects: Some(packing.selects),
            typed: Rc::new(|name| Message::Packs(Packs::Named(name))),
            entered: done.clone(),
        }),
        Element::Switcher(
            FORMATS
                .into_iter()
                .map(|(text, format)| Choice {
                    text: text.to_owned(),
                    tone: Tone::Plain,
                    means: says(Packs::As(format)),
                })
                .collect(),
            FORMATS
                .iter()
                .position(|(_, format)| *format == packing.format),
        ),
    ];

    if matches!(checked, Err(WorkError::TooLong { .. })) {
        parts.push(Element::toned(words::naming_too_long(), Tone::Danger));
    }

    parts.push(Element::answers(vec![
        Element::button(common::not_now(), Message::Do(Deed::NotNow)),
        Element::Button(Button {
            text: words::pack_done().to_owned(),
            icon: None,
            is_main: true,
            means: done,
        }),
    ]));

    Some(Leaf {
        view: Element::column(parts),
        wide: 400.0,
        tallest: 260.0,
    })
}

pub fn password_leaf(files: &Files) -> Option<Leaf<Message>> {
    let locked = files.packer.asked.as_ref()?;
    let done = (!locked.secret.is_empty()).then_some(Message::Packs(Packs::Unlock));

    let mut parts = vec![
        Element::heading(words::unpack_password_of(name_of(&locked.archive))),
        Element::Secret(SecretTyping {
            key: format!("locked {}", locked.archive.display()),
            text: locked.secret.clone(),
            unless_typed: words::share_password().to_owned(),
            icon: Some(Icon::Lock),
            takes_the_keys: true,
            is_wide: true,
            is_hidden: true,
            typed: Rc::new(|secret| Message::Packs(Packs::Typed(secret))),
            entered: done.clone(),
        }),
    ];

    if locked.is_wrong {
        parts.push(Element::toned(words::unpack_wrong_password(), Tone::Danger));
    }

    parts.push(Element::answers(vec![
        Element::button(common::not_now(), Message::Do(Deed::NotNow)),
        Element::Button(Button {
            text: words::unpack_done().to_owned(),
            icon: None,
            is_main: true,
            means: done,
        }),
    ]));

    Some(Leaf {
        view: Element::column(parts),
        wide: 400.0,
        tallest: 260.0,
    })
}

#[cfg(test)]
mod tests {
    use std::{env, fs, path::PathBuf, process, time::Duration};

    use vde_core::Secret;
    use vde_toolkit::{App, Desk};
    use vde_work::{Format, Orders, Outcome, Trouble, Why, Work};

    use super::Packs;
    use crate::{
        doing::Deed,
        files::{Files, Message},
        menus::{Around, of_what_is_chosen},
        view,
    };

    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let folder = env::temp_dir().join(format!("vde-files-{name}-{}", process::id()));

            fs::create_dir_all(&folder).unwrap();
            Self(fs::canonicalize(folder).unwrap())
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn heard_until(files: &mut Files, desk: &mut Desk<Message>, is_so: impl Fn(&Files) -> bool) {
        const PATIENCE: Duration = Duration::from_secs(10);

        while !is_so(files) {
            let message = desk.next_posted(PATIENCE).expect("an answer");

            files.update(message, desk);
        }
    }

    fn shown_with(chosen: &[PathBuf]) -> (Files, Desk<Message>) {
        let mut files = Files::showing(chosen, false);
        let mut desk = Desk::default();

        files.update(Message::Begun(Orders::default()), &mut desk);
        heard_until(&mut files, &mut desk, |files| files.shown().asked.is_none());

        (files, desk)
    }

    fn is_chosen(files: &Files, name: &str) -> bool {
        files
            .shown()
            .listing
            .chosen_entries()
            .map(|entry| entry.shown.as_str())
            .eq([name])
    }

    fn offered(chosen: &[PathBuf]) -> Vec<String> {
        let (files, _) = shown_with(chosen);
        let around = Around::of(&files, files.in_use());

        of_what_is_chosen(&around)
            .iter()
            .flatten()
            .map(|entry| entry.text.clone())
            .filter(|text| text.starts_with("Extract") || text.starts_with("Compress"))
            .collect()
    }

    fn asked_for(archive: &str, why: fn(PathBuf) -> Why) -> (Work, Outcome) {
        let work = Work::Unpack {
            archive: PathBuf::from(archive),
            into: PathBuf::from("/nowhere"),
            password: None,
        };
        let outcome = Outcome {
            failed: vec![Trouble {
                told: String::new(),
                why: why(PathBuf::from(archive)),
            }],
            ..Outcome::default()
        };

        (work, outcome)
    }

    #[test]
    fn unpacking_is_offered_for_archives_alone_and_packing_for_anything() {
        let scratch = Scratch::new("offered");
        let [archive, other, plain] =
            ["a.zip", "b.tar.gz", "c.txt"].map(|name| scratch.0.join(name));

        for path in [&archive, &other, &plain] {
            fs::write(path, "x").unwrap();
        }

        assert_eq!(
            offered(&[archive.clone(), other]),
            ["Extract here", "Extract to…", "Compress…"]
        );
        assert_eq!(offered(&[archive, plain.clone()]), ["Compress…"]);
        assert_eq!(offered(&[plain]), ["Compress…"]);
    }

    #[test]
    fn what_is_packed_and_then_unpacked_is_chosen_afterwards() {
        let scratch = Scratch::new("chosen");
        let notes = scratch.0.join("notes.txt");

        fs::write(&notes, "words").unwrap();

        let (mut files, mut desk) = shown_with(std::slice::from_ref(&notes));

        files.update(Message::Packs(Packs::Begin(vec![notes])), &mut desk);

        let dialog = files.packer.dialog.as_ref().unwrap();

        assert_eq!(
            (dialog.name.as_str(), dialog.format),
            ("notes", Format::Zip)
        );

        files.update(Message::Packs(Packs::Named("sent".to_owned())), &mut desk);
        files.update(Message::Packs(Packs::As(Format::TarXz)), &mut desk);
        files.update(Message::Packs(Packs::Done), &mut desk);

        assert!(files.packer.dialog.is_none());

        heard_until(&mut files, &mut desk, |files| {
            is_chosen(files, "sent.tar.xz")
        });

        let made = scratch.0.join("sent.tar.xz");

        files.update(Message::Packs(Packs::Unpack(vec![made])), &mut desk);
        heard_until(&mut files, &mut desk, |files| {
            is_chosen(files, "notes (2).txt")
        });

        assert_eq!(
            fs::read_to_string(scratch.0.join("notes (2).txt")).unwrap(),
            "words"
        );
    }

    #[test]
    fn a_name_that_cannot_be_a_file_packs_nothing() {
        let mut files = Files::new(PathBuf::from("/"));
        let mut desk = Desk::default();

        files.update(
            Message::Packs(Packs::Begin(vec![PathBuf::from("/a"), PathBuf::from("/b")])),
            &mut desk,
        );

        assert_eq!(files.packer.dialog.as_ref().unwrap().name, "Archive");

        for name in ["", "..", "a/b"] {
            files.update(Message::Packs(Packs::Named(name.to_owned())), &mut desk);
            files.update(Message::Packs(Packs::Done), &mut desk);

            assert!(files.packer.dialog.is_some(), "{name:?}");
            assert!(files.doing.running.is_empty());
        }

        files.update(Message::Do(Deed::NotNow), &mut desk);

        assert!(files.packer.dialog.is_none());
    }

    #[test]
    fn passwords_are_asked_one_after_another_and_a_wrong_one_is_said_so() {
        let mut files = Files::new(PathBuf::from("/"));
        let mut desk = Desk::default();
        let asked = |files: &Files| {
            files
                .packer
                .asked
                .as_ref()
                .map(|locked| (locked.archive.clone(), locked.is_wrong))
        };

        for (work, outcome) in [
            asked_for("/first.zip", Why::Locked),
            asked_for("/second.7z", Why::WrongPassword),
        ] {
            files.ask_for_the_password(Some(&work), &outcome, &mut desk);
        }

        assert_eq!(asked(&files), Some((PathBuf::from("/first.zip"), false)));

        files.update(
            Message::Packs(Packs::Typed(Secret::of("hunter2"))),
            &mut desk,
        );

        assert!(!format!("{:?}", files.packer).contains("hunter2"));
        assert!(!format!("{:?}", Packs::Typed(Secret::of("hunter2"))).contains("hunter2"));

        files.leaf_turned(view::LOCKED, false, &mut desk);

        assert_eq!(asked(&files), Some((PathBuf::from("/second.7z"), true)));
        assert!(files.packer.asked.as_ref().unwrap().secret.is_empty());

        files.update(Message::Packs(Packs::Unlock), &mut desk);

        assert!(files.packer.asked.is_some());

        files.update(Message::Packs(Packs::Typed(Secret::of("right"))), &mut desk);
        files.update(Message::Packs(Packs::Unlock), &mut desk);

        assert!(files.packer.asked.is_none());
        assert!(matches!(
            files.doing.running.last().map(|running| &running.work),
            Some(Work::Unpack { password: Some(password), .. }) if password.reveal() == "right"
        ));

        files.leaf_turned(view::LOCKED, false, &mut desk);

        assert!(files.packer.asked.is_none());
    }
}
