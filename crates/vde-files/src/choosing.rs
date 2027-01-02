use std::{
    env,
    ffi::OsStr,
    io,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    thread,
};

use vde_programs::Kinds;
use vde_toolkit::{
    Button, Desk, Element, Leaf, Setting, Tone, Typing,
    page_head::Quiet,
    widgets::{Icon, Question},
};
use vde_words::common;
use vde_work::{Ask, Choosing, Chosen, Entry, Sort, Wanted, is_a_name, name_of};

use crate::{
    doing::{Deed, Naming},
    error::Error,
    files::{Files, Message, told},
    words,
};

pub const SORTS: &str = "sorts";
pub const ASKED: &str = "asked";

#[derive(Clone, Debug)]
pub enum Choice {
    Named(String),
    Accept,
    Over,
    OnlyThe(usize),
    Answer(usize, String),
    Looked(Vec<PathBuf>, There),
    Cancel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum There {
    Folder,
    File,
    Nothing,
}

pub struct Chooser {
    pub asked: Choosing,
    name: String,
    looks_at: Option<Vec<PathBuf>>,
}

#[derive(Clone, Debug)]
pub struct Only {
    are_folders: bool,
    sort: Option<Sort>,
    mimes: Arc<Kinds>,
}

impl There {
    fn at(path: &Path) -> Self {
        if path.is_dir() {
            Self::Folder
        } else if path.exists() {
            Self::File
        } else {
            Self::Nothing
        }
    }
}

impl Only {
    pub fn takes(&self, entry: &Entry) -> bool {
        entry.is_folder
            || !self.are_folders
                && self
                    .sort
                    .as_ref()
                    .is_none_or(|sort| sort.takes(&entry.shown, &entry.kind, &self.mimes))
    }
}

impl Chooser {
    pub fn title(&self) -> &str {
        if self.asked.title.is_empty() {
            self.accepts()
        } else {
            &self.asked.title
        }
    }

    fn accepts(&self) -> &str {
        self.asked
            .accept
            .as_deref()
            .unwrap_or(match self.asked.wanted {
                Wanted::Files { .. } => common::open(),
                Wanted::Folders { .. } => words::choose_choose(),
                Wanted::ANewFile { .. } | Wanted::AFolderFor { .. } => common::save(),
            })
    }

    pub const fn saves(&self) -> bool {
        matches!(
            self.asked.wanted,
            Wanted::ANewFile { .. } | Wanted::AFolderFor { .. }
        )
    }

    const fn takes_several(&self) -> bool {
        matches!(
            self.asked.wanted,
            Wanted::Files { several: true } | Wanted::Folders { several: true }
        )
    }

    fn only(&self, mimes: &Arc<Kinds>) -> Only {
        Only {
            are_folders: matches!(
                self.asked.wanted,
                Wanted::Folders { .. } | Wanted::AFolderFor { .. }
            ),
            sort: self.asked.sorts.get(self.asked.sort).cloned(),
            mimes: Arc::clone(mimes),
        }
    }
}

impl Files {
    pub fn choosing(mut asked: Choosing) -> Self {
        let home = || env::home_dir().unwrap_or_else(|| PathBuf::from("/"));
        let name = match &asked.wanted {
            Wanted::ANewFile { name } => asked
                .chosen
                .as_deref()
                .filter(|_| name.is_empty())
                .map_or_else(|| name.clone(), name_of),
            _ => String::new(),
        };
        let otherwise: Vec<PathBuf> = asked
            .chosen
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_path_buf)
            .into_iter()
            .chain(asked.folder.take())
            .chain([home()])
            .collect();
        let path = asked.chosen.as_ref().unwrap_or(&otherwise[0]).clone();

        let mut files = Self::new(path);

        for seen in files.seen.values_mut() {
            seen.otherwise.clone_from(&otherwise);
        }

        files.chooser = Some(Chooser {
            asked,
            name,
            looks_at: None,
        });
        files.look_only_for_what_is_wanted();
        files
    }

    pub fn look_only_for_what_is_wanted(&mut self) {
        let Some(chooser) = &self.chooser else {
            return;
        };
        let only = Arc::new(chooser.only(&self.mimes));

        for seen in self.seen.values_mut() {
            seen.only = Some(Arc::clone(&only));
        }
    }

    pub fn takes_a_choice_from_the_list(&mut self) {
        let side = self.in_use();
        let Some(chooser) = &mut self.chooser else {
            return;
        };
        let listing = &self.seen[&side].listing;

        if let Wanted::ANewFile { .. } = chooser.asked.wanted {
            let picked = listing.chosen_entries().find(|entry| !entry.is_folder);

            if let Some(entry) = picked {
                chooser.name.clone_from(&entry.shown);
            }
        }

        if !chooser.takes_several() && listing.chosen.count() > 1 {
            let last = listing.chosen.stands_at();

            self.shown_mut().keep_only(last);
        }
    }

    pub fn choose(&mut self, choice: Choice, desk: &mut Desk<Message>) {
        let Some(chooser) = &mut self.chooser else {
            return;
        };

        match choice {
            Choice::Named(name) => chooser.name = name,
            Choice::Cancel => desk.close(),
            Choice::Accept => self.accept(desk),
            Choice::Over => self.answer(self.wanted_paths(), desk),
            Choice::Looked(paths, there) => self.looked(paths, there, desk),

            Choice::OnlyThe(sort) => {
                chooser.asked.sort = sort;
                self.look_only_for_what_is_wanted();
                self.arrange_every_tab(desk);
                desk.leave_the_leaf();
            }

            Choice::Answer(place, answer) => {
                if let Some(ask) = chooser.asked.asks.get_mut(place) {
                    ask.answer = answer;
                }
            }
        }
    }

    fn accept(&mut self, desk: &mut Desk<Message>) {
        let paths = self.wanted_paths();
        let Some(chooser) = &mut self.chooser else {
            return;
        };
        let Some(first) = paths.first().cloned() else {
            return;
        };

        if matches!(
            chooser.asked.wanted,
            Wanted::Folders { .. } | Wanted::AFolderFor { .. }
        ) {
            self.answer(paths, desk);
            return;
        }

        if chooser.looks_at.as_ref() == Some(&paths) {
            return;
        }

        chooser.looks_at = None;

        let listing = &self.shown().listing;

        if first.parent() == Some(&listing.folder.path) {
            let there = match listing.entry_at(&first) {
                Some(entry) if entry.is_folder => There::Folder,
                Some(_) => There::File,
                None => There::Nothing,
            };

            self.accept_what_is(paths, there, desk);
            return;
        }

        if let Some(chooser) = &mut self.chooser {
            chooser.looks_at = Some(paths.clone());
        }

        let post = desk.post();

        thread::spawn(move || {
            let there = There::at(&first);

            post.send(Message::Choose(Choice::Looked(paths, there)))
        });
    }

    fn looked(&mut self, paths: Vec<PathBuf>, there: There, desk: &mut Desk<Message>) {
        let is_still_wanted = self.wanted_paths() == paths;
        let Some(chooser) = &mut self.chooser else {
            return;
        };

        if chooser.looks_at.take().as_ref() == Some(&paths) && is_still_wanted {
            self.accept_what_is(paths, there, desk);
        }
    }

    fn accept_what_is(&mut self, paths: Vec<PathBuf>, there: There, desk: &mut Desk<Message>) {
        let Some(chooser) = &self.chooser else {
            return;
        };

        match (&chooser.asked.wanted, paths.as_slice(), there) {
            (_, [_], There::Folder) => {
                if let Some(chooser) = &mut self.chooser
                    && chooser.name.contains('/')
                {
                    chooser.name.clear();
                }

                self.go(paths[0].clone(), desk);
            }

            (Wanted::ANewFile { .. }, [path], There::File) => desk.ask(
                Question::new(
                    words::choose_write_over_title(name_of(path)),
                    words::choose_write_over_about().to_owned(),
                    words::choose_write_over_accept(),
                    Message::Choose(Choice::Over),
                )
                .destroys(Icon::Warning),
            ),

            _ => self.answer(paths, desk),
        }
    }

    fn answer(&self, paths: Vec<PathBuf>, desk: &mut Desk<Message>) {
        let Some(chooser) = &self.chooser else {
            return;
        };
        let chosen = Chosen {
            paths,
            sort: (!chooser.asked.sorts.is_empty()).then_some(chooser.asked.sort),
            answers: chooser
                .asked
                .asks
                .iter()
                .map(|ask| (ask.id.clone(), ask.answer.clone()))
                .collect(),
        };

        match chosen.told(io::stdout().lock()) {
            Ok(()) => desk.close(),
            Err(source) => desk.say(told(&Error::NotAnswered { source })),
        }
    }

    fn wanted_paths(&self) -> Vec<PathBuf> {
        let Some(chooser) = &self.chooser else {
            return Vec::new();
        };

        if !self.shown().is_read {
            return Vec::new();
        }

        let listing = &self.shown().listing;
        let here = || listing.folder.path.clone();

        match &chooser.asked.wanted {
            Wanted::Files { .. } => {
                let files: Vec<PathBuf> = listing
                    .chosen_entries()
                    .filter(|entry| !entry.is_folder)
                    .map(|entry| listing.folder.path.join(&entry.name))
                    .collect();

                if files.is_empty() {
                    listing.chosen_paths().into_iter().take(1).collect()
                } else {
                    files
                }
            }

            Wanted::Folders { .. } if listing.chosen.is_empty() => vec![here()],
            Wanted::Folders { .. } => listing.chosen_paths(),

            Wanted::ANewFile { .. } => {
                let name = chooser.name.trim();
                let path = Path::new(name);
                let can_be = path.file_name().is_some_and(is_a_name) && path.parent().is_some();

                if can_be {
                    vec![here().join(path)]
                } else {
                    Vec::new()
                }
            }

            Wanted::AFolderFor { .. } => listing
                .chosen_paths()
                .into_iter()
                .take(1)
                .chain([here()])
                .take(1)
                .collect(),
        }
    }
}

pub fn foot(files: &Files, chooser: &Chooser) -> Vec<Element<Message>> {
    const FITS_IN_ONE_ROW: f32 = 760.0;

    let accept = (!files.wanted_paths().is_empty()).then_some(Message::Choose(Choice::Accept));
    let mut parts = Vec::new();
    let is_short = files.width >= FITS_IN_ONE_ROW * files.text.max(1.0);

    if let Wanted::ANewFile { .. } = chooser.asked.wanted {
        parts.push(Element::toned(common::name(), Tone::Faint));
        parts.push(Element::Typing(Typing {
            key: "saving".to_owned(),
            text: chooser.name.clone(),
            unless_typed: words::choose_name_hint().to_owned(),
            icon: None,
            takes_the_keys: files.typed.is_none() && files.shown().sought.is_none(),
            is_wide: true,
            selects: Some(stem_of(&chooser.name)),
            typed: Rc::new(|name| Message::Choose(Choice::Named(name))),
            entered: accept.clone(),
        }));
        parts.push(
            Quiet {
                has_words: is_short,
                ..Quiet::of(
                    "new folder",
                    Icon::Plus,
                    words::command_new_folder(),
                    Some(Message::Do(Deed::Name(Naming::AFolder))),
                )
            }
            .element(),
        );
    }

    let mut answers = Vec::new();

    if let Some(sort) = chooser.asked.sorts.get(chooser.asked.sort) {
        answers.push(
            Element::Button(Button {
                text: sort.name.clone(),
                icon: Some(Icon::Down),
                is_main: false,
                means: None,
            })
            .raises(SORTS),
        );
    }

    if !chooser.asked.asks.is_empty() {
        answers.push(
            Element::icon(Icon::Settings, None)
                .told(words::choose_else_asked())
                .raises(ASKED),
        );
    }

    answers.push(match &chooser.asked.wanted {
        Wanted::AFolderFor { names } => {
            let told = match names.as_slice() {
                [name] => name.display().to_string(),
                names => words::choose_files_count(names.len() as u64),
            };

            Element::toned(told, Tone::Faint)
        }

        Wanted::Files { several: true } => {
            let count = files.wanted_paths().len();

            Element::toned(
                if count > 1 {
                    words::choose_files_count(count as u64)
                } else {
                    String::new()
                },
                Tone::Faint,
            )
        }

        _ => Element::toned(String::new(), Tone::Faint),
    });

    if parts.is_empty() || !is_short {
        answers.push(Element::Spread);
    }

    answers.extend([
        Element::button(common::not_now(), Message::Choose(Choice::Cancel)),
        Element::Button(Button {
            text: chooser.accepts().to_owned(),
            icon: None,
            is_main: true,
            means: accept,
        }),
    ]);

    if is_short || parts.is_empty() {
        parts.extend(answers);
        vec![Element::row(parts)]
    } else {
        vec![Element::row(parts), Element::row(answers)]
    }
}

fn stem_of(name: &str) -> usize {
    Path::new(name)
        .file_stem()
        .and_then(OsStr::to_str)
        .map_or(name.len(), str::len)
}

pub fn sorts(files: &Files) -> Option<Leaf<Message>> {
    let asked = &files.chooser.as_ref()?.asked;
    let items = asked
        .sorts
        .iter()
        .enumerate()
        .map(|(place, sort)| {
            Element::Item(vde_toolkit::Item {
                icon: Some(if place == asked.sort {
                    Icon::Check
                } else {
                    Icon::File
                }),
                picture: None,
                text: sort.name.clone(),
                tone: Tone::Plain,
                about: String::new(),
                is_chosen: place == asked.sort,
                means: Some(Message::Choose(Choice::OnlyThe(place))),
                menu: None,
            })
        })
        .collect();

    Some(Leaf {
        view: Element::column(items),
        wide: 320.0,
        tallest: 360.0,
    })
}

pub fn asked(files: &Files) -> Option<Leaf<Message>> {
    let asks = &files.chooser.as_ref()?.asked.asks;
    let items = asks
        .iter()
        .enumerate()
        .map(|(place, ask)| {
            let answer =
                move |answer: &str| Message::Choose(Choice::Answer(place, answer.to_owned()));

            if ask.is_yes_or_no() {
                let is_so = ask.answer == Ask::YES;

                return Element::switch(
                    &ask.text,
                    is_so,
                    answer(if is_so { Ask::NO } else { Ask::YES }),
                );
            }

            Element::Setting {
                name: ask.text.clone(),
                about: String::new(),
                control: Setting::Choice {
                    options: ask
                        .options
                        .iter()
                        .map(|(id, text)| (text.clone(), answer(id)))
                        .collect(),
                    chosen: ask.options.iter().position(|(id, _)| *id == ask.answer),
                },
                before: None,
            }
        })
        .collect();

    Some(Leaf {
        view: Element::column(items),
        wide: 460.0,
        tallest: 420.0,
    })
}

#[cfg(test)]
mod tests {
    use std::{ffi::OsStr, path::PathBuf, sync::Arc, time::Duration};

    use vde_toolkit::{App, Desk, Pick, Zoom, config::Arranged};
    use vde_work::{Choosing, Folder, Rule, Sort, Trouble, Wanted};

    use super::Choice;
    use crate::files::{Arranging, Files, Message};

    fn settle(files: &mut Files, desk: &mut Desk<Message>) {
        let (tab, asked) = {
            let (tab, seen) = files.seen.iter().next().unwrap();

            match seen.asked.clone() {
                Some(asked) => (*tab, asked),
                None => return,
            }
        };
        let read = Folder::read(asked.found(), &files.mimes).map_err(Trouble::from);

        files.update(Message::Read(tab, asked.number, Arc::new(read), None), desk);
    }

    fn choosing(asked: Choosing) -> Files {
        let mut files = Files::choosing(asked);
        let mut desk = Desk::default();

        files.update(Message::Step(crate::seen::Step::Again), &mut desk);
        settle(&mut files, &mut desk);
        files
    }

    fn names(files: &Files) -> Vec<String> {
        let listing = &files.shown().listing;

        (0..listing.order.len())
            .map(|place| listing.entry(place).unwrap().shown.clone())
            .collect()
    }

    fn pick(files: &mut Files, name: &str) {
        let place = names(files).iter().position(|known| known == name).unwrap();

        files.update(Message::Picked(Pick::Only(place)), &mut Desk::default());
    }

    #[test]
    fn only_what_is_wanted_is_shown_and_folders_always() {
        let sort = |pattern: &str| Sort {
            name: pattern.to_owned(),
            rules: vec![Rule::Named(pattern.to_owned())],
        };
        let mut files = choosing(Choosing {
            folder: Some(PathBuf::from("/etc")),
            sorts: vec![sort("pass*"), sort("nothing")],
            ..Choosing::default()
        });

        assert!(names(&files).contains(&"passwd".to_owned()));
        assert!(names(&files).contains(&"systemd".to_owned()));
        assert!(!names(&files).contains(&"fstab".to_owned()));

        files.update(Message::Choose(Choice::OnlyThe(1)), &mut Desk::default());

        assert!(!names(&files).contains(&"passwd".to_owned()));

        let folders = choosing(Choosing {
            folder: Some(PathBuf::from("/etc")),
            wanted: Wanted::Folders { several: false },
            ..Choosing::default()
        });

        assert!(!names(&folders).contains(&"passwd".to_owned()));
        assert_eq!(folders.wanted_paths(), [PathBuf::from("/etc")]);
    }

    #[test]
    fn the_rows_of_a_dialog_are_lower_and_say_nothing_of_those_of_a_window() {
        let mut files = choosing(Choosing::default());

        files.by.row_size = 32;

        let row = |files: &Files| files.sized_as_shown().icon_in_a_row();
        let usual = files.by.icon_in_a_row();

        files.update(
            Message::Arrange(Arranging::As(Arranged::List)),
            &mut Desk::default(),
        );

        let of_the_dialog = row(&files);

        assert!(of_the_dialog < usual);

        files.update(
            Message::Arrange(Arranging::Zoom(Zoom::By(1))),
            &mut Desk::default(),
        );

        assert!(row(&files) > of_the_dialog);
        assert_eq!(files.by.icon_in_a_row(), usual);
    }

    #[test]
    fn a_file_is_chosen_and_a_folder_is_gone_into() {
        let mut files = choosing(Choosing {
            folder: Some(PathBuf::from("/etc")),
            ..Choosing::default()
        });

        assert!(files.wanted_paths().is_empty());

        pick(&mut files, "passwd");

        assert_eq!(files.wanted_paths(), [PathBuf::from("/etc/passwd")]);

        files.update(Message::Picked(Pick::Also(0)), &mut Desk::default());

        assert_eq!(files.shown().listing.chosen.count(), 1);

        let mut desk = Desk::default();

        pick(&mut files, "systemd");
        files.update(Message::Choose(Choice::Accept), &mut desk);
        settle(&mut files, &mut desk);

        assert_eq!(files.shown().path(), OsStr::new("/etc/systemd"));
    }

    #[test]
    fn a_folder_typed_as_a_name_is_looked_at_off_the_thread_that_takes_the_keys() {
        let mut files = choosing(Choosing {
            folder: Some(PathBuf::from("/etc")),
            wanted: Wanted::ANewFile {
                name: "/usr".to_owned(),
            },
            ..Choosing::default()
        });
        let mut desk = Desk::default();

        files.update(Message::Choose(Choice::Accept), &mut desk);

        assert!(files.shown().asked.is_none());

        let message = desk
            .next_posted(Duration::from_secs(10))
            .expect("an answer");

        files.update(message, &mut desk);
        settle(&mut files, &mut desk);

        assert_eq!(files.shown().path(), OsStr::new("/usr"));
    }

    #[test]
    fn what_was_chosen_before_is_shown_or_else_the_folder_that_was_asked_for() {
        let at = |chosen: &str| {
            let files = choosing(Choosing {
                folder: Some(PathBuf::from("/usr")),
                chosen: Some(PathBuf::from(chosen)),
                ..Choosing::default()
            });
            let shown = files.shown();

            (shown.path().to_path_buf(), shown.listing.chosen_paths())
        };

        assert_eq!(
            at("/etc/passwd"),
            (PathBuf::from("/etc"), vec![PathBuf::from("/etc/passwd")])
        );
        assert_eq!(at("/no/such/file").0, PathBuf::from("/usr"));
    }

    #[test]
    fn a_new_file_is_named_by_hand_or_by_one_that_is_there() {
        let mut files = choosing(Choosing {
            folder: Some(PathBuf::from("/etc")),
            wanted: Wanted::ANewFile {
                name: "a.txt".to_owned(),
            },
            ..Choosing::default()
        });

        assert_eq!(files.wanted_paths(), [PathBuf::from("/etc/a.txt")]);

        pick(&mut files, "passwd");

        assert_eq!(files.wanted_paths(), [PathBuf::from("/etc/passwd")]);

        for (typed, wanted) in [
            ("", None),
            ("..", None),
            ("/usr/b", Some("/usr/b")),
            ("systemd/c", Some("/etc/systemd/c")),
        ] {
            files.update(
                Message::Choose(Choice::Named(typed.to_owned())),
                &mut Desk::default(),
            );

            assert_eq!(
                files.wanted_paths(),
                wanted.map(PathBuf::from).into_iter().collect::<Vec<_>>()
            );
        }
    }
}
