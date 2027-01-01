use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    rc::Rc,
    thread,
};

use vde_compress::{Art, Compress, Order, Said, Then, kind_of, name_for};
use vde_core::{KeyEvent, Secret};
use vde_toolkit::{
    Button, Desk, Dialog, Element, Heading, Leaf, SecretTyping, Tone, widgets::Icon,
};
use vde_words::common;
use vde_work::{Asked, Choosing, Outcome, Wanted, Why, Work, name_of};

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
    Compress(Said),
    Typed(Secret),
    Unlock,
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
    pub dialog: Option<Compress>,
    pub asked: Option<Locked>,
    waiting: VecDeque<Locked>,
}

impl Packer {
    pub fn close_the_dialog(&mut self) {
        self.dialog = None;
    }

    pub fn close_the_lock(&mut self) -> bool {
        self.asked = self.waiting.pop_front();
        self.asked.is_some()
    }

    pub fn typed(&self, event: &KeyEvent) -> Option<Said> {
        self.dialog.as_ref()?.typed(event)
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
                    let _ = std::process::Command::new(program).arg(archive).spawn();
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

                let into = self.shown().path().to_path_buf();
                let name = name_for(&paths, &into, is_one_file);

                let mut compress = Compress::of(paths, into, name);

                compress.begins(desk.post(), compresses);
                self.packer.dialog = Some(compress);
            }

            Packs::Compress(said) => self.compresses(said, desk),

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

    fn compresses(&mut self, said: Said, desk: &mut Desk<Message>) {
        let Some(compress) = &mut self.packer.dialog else {
            return;
        };

        match compress.hears(said) {
            Then::Stays => {}
            Then::Closes => self.packer.close_the_dialog(),
            Then::Counts => compress.counts_anew(desk.post(), compresses),

            Then::ChoosesAFolder => {
                compress.chooses_a_folder(
                    desk.post().name_of_the_window(),
                    desk.post(),
                    compresses,
                );
            }

            Then::Starts(Order {
                paths,
                into,
                name,
                how,
            }) => {
                if !cfg!(test) {
                    compress.keeps_its_choices();
                }

                self.packer.close_the_dialog();
                self.start_now(
                    Work::Pack {
                        paths,
                        into,
                        name,
                        how,
                    },
                    desk,
                );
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

pub fn dialog(files: &Files) -> Option<Dialog<Message>> {
    let compress = files.packer.dialog.as_ref()?;

    Some(compress.dialog(&art(files, compress), compresses))
}

pub fn heading(files: &Files) -> Option<Heading> {
    let compress = files.packer.dialog.as_ref()?;

    Some(compress.heading(&art(files, compress)))
}

fn art(files: &Files, compress: &Compress) -> Art {
    const LARGE: u32 = 32;
    const SMALL: u32 = 16;

    Art {
        archive: view::icon(&files.pictures, kind_of(compress.format()), LARGE),
        folder: view::icon(&files.pictures, "folder", SMALL),
    }
}

fn compresses(said: Said) -> Message {
    Message::Packs(Packs::Compress(said))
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

    use vde_compress::Said;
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

        assert_eq!(dialog.name(), "notes");

        files.update(
            Message::Packs(Packs::Compress(Said::Named("sent".to_owned()))),
            &mut desk,
        );
        files.update(
            Message::Packs(Packs::Compress(Said::As(Format::TarXz))),
            &mut desk,
        );
        files.update(Message::Packs(Packs::Compress(Said::Starts)), &mut desk);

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
    fn files_are_counted_anew_with_every_change_of_what_is_skipped() {
        let scratch = Scratch::new("counted");
        let [notes, hidden, passing] = ["notes.txt", ".hidden", "b.tmp"].map(|name| {
            let path = scratch.0.join(name);

            fs::write(&path, "words").unwrap();
            path
        });
        let (mut files, mut desk) = shown_with(std::slice::from_ref(&notes));
        let about = |files: &Files| files.heading_of_the_dialog().map(|heading| heading.about);

        files.update(
            Message::Packs(Packs::Begin(vec![notes, hidden, passing])),
            &mut desk,
        );

        for said in [
            Said::SkipsHidden,
            Said::Adds,
            Said::Adding("*.tmp".to_owned()),
            Said::Added,
        ] {
            files.update(Message::Packs(Packs::Compress(said)), &mut desk);
        }

        heard_until(&mut files, &mut desk, |files| {
            about(files).is_some_and(|about| about.starts_with("3 files"))
        });
    }

    #[test]
    fn a_name_that_cannot_be_a_file_packs_nothing() {
        let mut files = Files::new(PathBuf::from("/"));
        let mut desk = Desk::default();

        files.update(
            Message::Packs(Packs::Begin(vec![PathBuf::from("/a"), PathBuf::from("/b")])),
            &mut desk,
        );

        assert_eq!(files.packer.dialog.as_ref().unwrap().name(), "Archive");

        for name in ["", "..", "a/b"] {
            files.update(
                Message::Packs(Packs::Compress(Said::Named(name.to_owned()))),
                &mut desk,
            );
            files.update(Message::Packs(Packs::Compress(Said::Starts)), &mut desk);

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
