use std::{
    env, fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    process,
    sync::{
        Arc,
        mpsc::{Receiver, channel},
    },
    thread,
    time::{Duration, Instant},
};

use vde_core::{Key, KeyEvent, Modifiers};
use vde_toolkit::{
    App, Desk, Element, Heeded, Input, Noting, OwnAsked, SettingsTab, TabAsked, Tone, Wish,
    config::{self, Settings},
    document::{Action, Encoding, Ending, Indentation, OneByte, Selection, TabStop},
    syntax::Language,
    widgets::{Icon, Measure, Rect, TabId},
};

use super::{Bar, Editor, Job, Message, State, Submenu, Warning};
use crate::{
    keeper::{Keep, Keeper},
    kept::{Heard, KeptWriter, Pace},
    remembered::Remembered,
    view,
};

const POLISH: &[u8] = b"Za\xbf\xf3\xb3\xe6 g\xea\x9cl\xb9 ja\x9f\xf1\r\n";

struct Folder(PathBuf);

struct Trial {
    editor: Editor,
    desk: Desk<Message>,
}

impl Folder {
    fn new(name: &str) -> Self {
        let folder = env::temp_dir().join(format!("vde-editor-{name}-{}", process::id()));

        fs::create_dir_all(&folder).unwrap();
        Self(folder)
    }

    fn holds(&self, name: &str, text: &str) -> PathBuf {
        let path = self.0.join(name);

        fs::write(&path, text).unwrap();
        path
    }

    fn unsaved(&self) -> PathBuf {
        self.0.join("unsaved")
    }

    fn holds_bytes(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.0.join(name);

        fs::write(&path, bytes).unwrap();
        path
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Trial {
    fn new() -> Self {
        let mut editor = Editor::opening(Vec::new());

        editor.remembered_at = None;
        editor.recent_at = None;

        Self {
            editor,
            desk: Desk::default(),
        }
    }

    fn opening(path: &Path) -> Self {
        let mut trial = Self::new();

        trial.editor.open(path.to_path_buf());
        trial.run();
        trial
    }

    fn run(&mut self) {
        while !self.editor.jobs.is_empty() {
            let job = self.editor.jobs.remove(0);

            if matches!(job, Job::ChooseToOpen(_) | Job::ChooseToSave { .. }) {
                self.editor.jobs.push(job);
                return;
            }

            if let Some(message) = job.done(None) {
                self.editor.handle(message, &mut self.desk);
            }
        }
    }

    fn say(&mut self, message: Message) {
        self.editor.handle(message, &mut self.desk);
        self.run();
    }

    fn edit(&mut self, action: Action) {
        let tab = self.editor.focused();

        self.say(Message::Edit(tab, action));
    }

    fn typed(&mut self, text: &str) {
        self.edit(Action::Type(text.to_owned()));
    }

    fn choose(&mut self, path: Option<PathBuf>) {
        let Some(Job::ChooseToSave { tab, .. }) = self.editor.jobs.pop() else {
            panic!("no place was asked for");
        };

        self.say(Message::ToSaveAs(tab, path));
    }

    fn text(&self) -> String {
        let text = self.editor.sheet().document.text();

        text.slice(0..text.len())
    }

    fn titles(&self) -> Vec<String> {
        self.editor
            .tabs
            .open()
            .iter()
            .map(|tab| {
                let mark = if tab.is_unsaved { "• " } else { "" };

                format!("{mark}{}", tab.title())
            })
            .collect()
    }

    fn tab(&self, place: usize) -> TabId {
        self.editor.tabs.open()[place].id
    }

    fn asks_for_a_tab(&mut self, asked: TabAsked) {
        self.editor.tab_asked(asked, &mut self.desk);
        self.run();
    }

    fn hears(&mut self, input: Input<'_>) -> Heeded {
        let room = Rect {
            x: 0.0,
            y: 0.0,
            width: 900.0,
            height: 660.0,
        };
        let heeded = self
            .editor
            .hears(input, room, &Measure::like(1.0, 7.0, 17.0), &mut self.desk);

        self.run();
        heeded
    }

    fn strikes(&mut self, key: Key, modifiers: Modifiers, text: &str) -> Heeded {
        let event = KeyEvent {
            text: text.to_owned(),
            ..KeyEvent::pressed(key, modifiers)
        };

        self.hears(Input::Key(&event))
    }

    fn is_closed(&self) -> bool {
        format!("{:?}", self.desk).contains("wishes: [Close]")
    }

    fn keeping_in(unsaved: PathBuf) -> (Self, Receiver<Heard>) {
        let mut trial = Self::new();
        let (heard, hears) = channel();
        let pace = Pace {
            rest: Duration::ZERO,
            longest: Duration::ZERO,
        };

        trial.editor.writer = Some(Arc::new(KeptWriter::started(unsaved, pace, move |news| {
            let _ = heard.send(news);
        })));
        (trial, hears)
    }

    fn started_again(unsaved: PathBuf) -> Self {
        let (mut trial, hears) = Self::keeping_in(unsaved);

        trial.editor.writer.as_ref().unwrap().take_back();

        let Ok(Heard::TakenBack(taken)) = hears.recv_timeout(Duration::from_secs(30)) else {
            panic!("nothing was told of what was kept");
        };

        trial.say(Message::TakenBack(taken));
        trial
    }

    fn ends(mut self) {
        self.editor.writer = None;
    }

    fn selection(&self) -> Selection {
        self.editor.sheet().document.selection()
    }
}

#[test]
fn a_file_is_opened_changed_and_saved_as_it_was_written() {
    let folder = Folder::new("saved");
    let path = folder.holds("a.txt", "one\r\ntwo\r\n");
    let mut trial = Trial::opening(&path);

    assert_eq!(trial.titles(), ["a.txt"]);
    assert_eq!(trial.editor.sheet().format.ending, Ending::CrLf);

    trial.typed("zero ");

    assert_eq!(trial.titles(), ["• a.txt"]);

    trial.say(Message::Save);

    assert_eq!(fs::read_to_string(&path).unwrap(), "zero one\r\ntwo\r\n");
    assert_eq!(trial.titles(), ["a.txt"]);
    assert_eq!(trial.editor.sheet().warning, None);
}

#[test]
fn a_new_text_is_named_by_the_person_once_it_is_saved() {
    let folder = Folder::new("named");
    let path = folder.0.join("named.txt");
    let mut trial = Trial::new();

    trial.typed("words");
    trial.say(Message::Save);
    trial.choose(None);

    assert_eq!(trial.titles(), ["• Untitled"]);

    trial.say(Message::Save);
    trial.choose(Some(path.clone()));

    assert_eq!(fs::read_to_string(&path).unwrap(), "words");
    assert_eq!(trial.titles(), ["named.txt"]);
}

#[test]
fn a_path_that_is_not_there_yet_is_made_by_saving() {
    let folder = Folder::new("made");
    let path = folder.0.join("new.txt");
    let mut trial = Trial::opening(&path);

    assert_eq!(trial.titles(), ["new.txt"]);
    assert!(!path.exists());

    trial.say(Message::Save);

    assert_eq!(fs::read_to_string(&path).unwrap(), "");
}

#[test]
fn a_file_is_opened_once_and_into_a_tab_that_holds_nothing_yet() {
    let folder = Folder::new("once");
    let (first, second) = (folder.holds("a.txt", "a"), folder.holds("b.txt", "b"));
    let mut trial = Trial::new();

    trial.say(Message::Dropped(vec![first.clone(), second, first]));

    assert_eq!(trial.titles(), ["a.txt", "b.txt"]);
    assert_eq!(trial.editor.focused(), trial.tab(0));
}

#[test]
fn what_is_not_text_is_refused_and_can_only_be_closed() {
    let folder = Folder::new("refused");
    let path = folder.holds("program", "\u{7f}ELF\0\0");
    let mut trial = Trial::opening(&path);

    assert!(matches!(&trial.editor.sheet().state, State::Refused(why) if why.contains("not text")));

    trial.typed("x");
    trial.say(Message::Save);

    assert_eq!(fs::read_to_string(&path).unwrap(), "\u{7f}ELF\0\0");

    trial.say(Message::CloseTheTab);

    assert!(!trial.is_closed());
    assert!(trial.editor.is_at_the_start());

    trial.say(Message::CloseTheTab);

    assert!(trial.is_closed());
}

#[test]
fn closing_what_was_not_saved_asks_first() {
    let folder = Folder::new("asks");
    let path = folder.holds("a.txt", "kept");
    let mut trial = Trial::opening(&path);

    trial.typed("new ");
    trial.say(Message::CloseTheTab);

    let asked = trial.editor.dialog().expect("a dialog asks");

    assert_eq!(trial.editor.closing, Some(trial.editor.focused()));
    assert!(!trial.is_closed());

    trial.say(asked.closed);

    assert_eq!(trial.editor.closing, None);
    assert!(trial.editor.dialog().is_none());
    assert_eq!(trial.text(), "new kept");

    trial.say(Message::CloseTheTab);
    trial.say(Message::SaveAndClose);

    assert_eq!(fs::read_to_string(&path).unwrap(), "new kept");
    assert!(trial.editor.is_at_the_start());
    assert!(!trial.is_closed());
}

#[test]
fn the_window_closes_once_every_text_was_asked_about() {
    let folder = Folder::new("window");
    let (first, second) = (folder.holds("a.txt", "a"), folder.holds("b.txt", "b"));
    let mut trial = Trial::opening(&first);

    trial.typed("1");
    trial.say(Message::Dropped(vec![second.clone()]));
    trial.typed("2");
    trial.say(Message::New);
    trial.editor.asked_to_close(&mut trial.desk);

    assert_eq!(trial.editor.focused(), trial.tab(0));

    trial.say(Message::CloseWithoutSaving);

    assert_eq!(trial.editor.sheet().name(), "b.txt");
    assert_eq!(trial.editor.closing, Some(trial.editor.focused()));

    trial.say(Message::SaveAndClose);

    assert!(trial.is_closed());
    assert_eq!(fs::read_to_string(&first).unwrap(), "a");
    assert_eq!(fs::read_to_string(&second).unwrap(), "2b");
}

#[test]
fn a_window_whose_new_text_is_not_given_a_name_stays_open_with_it() {
    let mut trial = Trial::new();

    trial.typed("precious");
    trial.editor.asked_to_close(&mut trial.desk);
    trial.say(Message::SaveAndClose);
    trial.choose(None);

    assert!(!trial.is_closed());
    assert_eq!(trial.text(), "precious");

    trial.say(Message::Save);
    trial.choose(Some(PathBuf::from("/proc/vde-editor-cannot-write-here")));

    assert!(!trial.is_closed());
    assert!(matches!(
        trial.editor.sheet().warning,
        Some(Warning::NotSaved(_))
    ));
    assert_eq!(trial.text(), "precious");
    assert_eq!(trial.titles(), ["• Untitled"]);
}

#[test]
fn a_change_by_somebody_else_is_noticed_and_can_be_read_or_left() {
    let folder = Folder::new("changed");
    let path = folder.holds("a.txt", "mine");
    let mut trial = Trial::opening(&path);

    trial.say(Message::Changed(folder.0.clone()));

    assert_eq!(trial.editor.sheet().warning, None);

    fs::write(&path, "theirs, longer").unwrap();
    trial.say(Message::Changed(folder.0.clone()));

    assert!(matches!(
        trial.editor.sheet().warning,
        Some(Warning::Changed(Some(_)))
    ));
    assert_eq!(trial.text(), "mine");

    trial.say(Message::Reload);

    assert_eq!(trial.text(), "theirs, longer");
    assert_eq!(trial.titles(), ["a.txt"]);

    trial.say(Message::Undo);

    assert_eq!(trial.text(), "mine");

    fs::write(&path, "theirs once more").unwrap();
    trial.say(Message::Changed(folder.0.clone()));
    trial.say(Message::KeepWhatIsHere);

    assert_eq!(trial.titles(), ["• a.txt"]);

    trial.say(Message::Save);

    assert_eq!(fs::read_to_string(&path).unwrap(), "mine");
}

#[test]
fn saving_over_what_somebody_else_wrote_is_asked_for_first() {
    let folder = Folder::new("over");
    let path = folder.holds("a.txt", "mine");
    let mut trial = Trial::opening(&path);

    trial.typed("new ");
    fs::write(&path, "theirs, which is longer").unwrap();
    trial.say(Message::Save);

    assert_eq!(trial.editor.sheet().warning, Some(Warning::Overwrite));
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "theirs, which is longer"
    );

    trial.say(Message::SaveOver);

    assert_eq!(fs::read_to_string(&path).unwrap(), "new mine");
    assert_eq!(trial.editor.sheet().warning, None);
}

#[test]
fn a_file_that_is_gone_as_it_is_read_again_leaves_the_text_where_it_is() {
    let folder = Folder::new("gone-as-it-is-read");
    let path = folder.holds("a.txt", "still here");
    let mut trial = Trial::opening(&path);

    fs::remove_file(&path).unwrap();
    trial.say(Message::Reload);

    assert_eq!(trial.editor.sheet().warning, Some(Warning::Gone));
    assert_eq!(trial.text(), "still here");
    assert_eq!(trial.titles(), ["• a.txt"]);
}

#[test]
fn a_file_that_went_away_is_made_again_by_saving() {
    let folder = Folder::new("gone");
    let path = folder.holds("a.txt", "still here");
    let mut trial = Trial::opening(&path);

    fs::remove_file(&path).unwrap();
    trial.say(Message::Changed(folder.0.clone()));

    assert_eq!(trial.editor.sheet().warning, Some(Warning::Gone));
    assert_eq!(trial.titles(), ["• a.txt"]);

    trial.say(Message::Save);

    assert_eq!(fs::read_to_string(&path).unwrap(), "still here");
}

#[test]
fn what_is_typed_while_a_file_is_written_is_saved_after_it() {
    let folder = Folder::new("meanwhile");
    let path = folder.holds("a.txt", "");
    let mut trial = Trial::opening(&path);

    let tab = trial.editor.focused();

    trial.typed("first");
    trial.editor.handle(Message::Save, &mut trial.desk);
    trial.editor.handle(
        Message::Edit(tab, Action::Type("!".to_owned())),
        &mut trial.desk,
    );
    trial.editor.handle(Message::Save, &mut trial.desk);

    let saves = trial
        .editor
        .jobs
        .iter()
        .filter(|job| matches!(job, Job::Save { .. }))
        .count();

    assert_eq!(saves, 1);

    trial.run();

    assert_eq!(fs::read_to_string(&path).unwrap(), "first!");
    assert_eq!(trial.titles(), ["a.txt"]);
}

#[test]
fn what_is_sought_is_selected_counted_and_replaced() {
    let folder = Folder::new("sought");
    let path = folder.holds("a.txt", "one two One\none");
    let mut trial = Trial::opening(&path);
    let chosen = |trial: &Trial| trial.editor.sheet().document.selection().range();
    let tally = |trial: &Trial| {
        let tally = trial.editor.finding.tally.unwrap();

        (tally.place, tally.count)
    };

    trial.say(Message::Find);
    trial.say(Message::Seek("one".to_owned()));

    assert_eq!((chosen(&trial), tally(&trial)), (0..3, (Some(1), 3)));

    trial.say(Message::FindNext);

    assert_eq!((chosen(&trial), tally(&trial)), (8..11, (Some(2), 3)));

    trial.say(Message::FindPrevious);
    trial.say(Message::FindPrevious);

    assert_eq!(chosen(&trial), 12..15);

    trial.say(Message::MatchCase(true));

    assert_eq!(tally(&trial), (Some(2), 2));

    trial.say(Message::With("1".to_owned()));
    trial.say(Message::ReplaceOne);

    assert_eq!(trial.text(), "one two One\n1");
    assert_eq!(chosen(&trial), 0..3);

    trial.say(Message::MatchCase(false));
    trial.say(Message::ReplaceEverywhere);

    assert_eq!(trial.text(), "1 two 1\n1");

    trial.say(Message::Undo);

    assert_eq!(trial.text(), "one two One\n1");

    trial.say(Message::Dismiss);

    assert_eq!(trial.editor.bar, Bar::None);
    assert_eq!(trial.editor.needle(), None);
}

#[test]
fn what_is_selected_is_sought_first() {
    let mut trial = Trial::new();

    trial.typed("abc abc");
    trial.edit(Action::Select {
        selection: Selection { anchor: 4, head: 7 },
        follows: true,
    });
    trial.say(Message::Find);

    assert_eq!(trial.editor.finding.sought, "abc");
    assert_eq!(
        trial.editor.finding.tally.map(|tally| tally.place),
        Some(Some(2))
    );
}

#[test]
fn a_line_is_gone_to_by_its_number_and_a_column() {
    let mut trial = Trial::new();

    trial.edit(Action::Paste("aa\nbbbb\ncc".to_owned()));
    trial.say(Message::GoTo);
    trial.say(Message::Line("2:3".to_owned()));
    trial.say(Message::GoThere);

    assert_eq!(trial.editor.sheet().document.selection(), Selection::at(5));
    assert_eq!(trial.editor.bar, Bar::None);
}

#[test]
fn a_size_does_not_spring_back_to_what_was_written_on_the_way_to_it() {
    let mut trial = Trial::new();
    let mut settings = Settings::default();

    for _ in 0..3 {
        trial.say(Message::Zoom(1));
    }

    let chosen = trial.editor.choice.zoom;

    settings.editor.zoom = config::Editor::USUAL + 10;
    trial.editor.settled(&settings, &mut trial.desk);

    assert_eq!(trial.editor.choice.zoom, chosen);

    settings.editor.zoom = chosen;
    trial.editor.settled(&settings, &mut trial.desk);

    assert_eq!(trial.editor.choice.zoom, chosen);

    settings.editor.zoom = 70;
    trial.editor.settled(&settings, &mut trial.desk);

    assert_eq!(trial.editor.choice.zoom, 70);
}

#[test]
fn a_size_is_written_into_the_settings_and_is_there_again_after_closing() {
    const LONGEST: Duration = Duration::from_secs(20);

    let folder = Folder::new("size");
    let path = folder.0.join("config.toml");
    let mut trial = Trial::new();

    trial.editor.keeper = Some(Keeper::started(None, None, Some(path.clone()), |why| {
        panic!("{why}")
    }));

    for _ in 0..4 {
        trial.say(Message::Zoom(1));
    }

    let chosen = trial.editor.choice.zoom;

    drop(trial);

    let begun = Instant::now();
    let kept = loop {
        let kept = Settings::read(&path).unwrap();

        if kept.editor.zoom == chosen || begun.elapsed() > LONGEST {
            break kept;
        }

        thread::sleep(Duration::from_millis(5));
    };
    let mut again = Trial::new();

    again.editor.settled(&kept, &mut again.desk);

    assert_eq!(chosen, config::Editor::USUAL + 40);
    assert_eq!(again.editor.choice.zoom, chosen);
}

#[test]
fn how_texts_are_shown_is_chosen_and_stays_within_bounds() {
    let mut trial = Trial::new();

    for _ in 0..40 {
        trial.say(Message::Zoom(1));
    }

    assert_eq!(trial.editor.choice.zoom, 300);

    trial.say(Message::Zoom(-100));

    assert_eq!(trial.editor.choice.zoom, 50);

    trial.say(Message::UsualZoom);
    trial.say(Message::Wrap(false));
    trial.say(Message::Numbers(true));
    trial.say(Message::New);

    let Element::Paged(tab) = trial.editor.view() else {
        panic!("a tab is a page of the window");
    };
    let shown = match tab.inner {
        Element::Several(_, parts) => parts.into_iter().find_map(|part| match part {
            Element::Gliding(_, inner) => match *inner {
                Element::Takes(_, inner) => match *inner {
                    Element::Called(_, inner) => match *inner {
                        Element::Editor(editor) => Some(editor),
                        _ => None,
                    },
                    Element::Editor(editor) => Some(editor),
                    _ => None,
                },
                _ => None,
            },
            _ => None,
        }),
        _ => None,
    }
    .unwrap();

    assert_eq!(
        (shown.share, shown.wraps, shown.is_numbered),
        (1.0, false, true)
    );
}

#[test]
fn every_tab_keeps_its_own_text_and_history() {
    let mut trial = Trial::new();

    trial.typed("first");
    trial.editor.tab_asked(TabAsked::Open, &mut trial.desk);
    trial.typed("second");

    assert_eq!(trial.titles(), ["• Untitled", "• Untitled 2"]);

    let first = trial.tab(0);

    trial
        .editor
        .tab_asked(TabAsked::Focus(first), &mut trial.desk);

    assert_eq!(trial.text(), "first");

    trial.say(Message::Undo);

    assert_eq!(trial.text(), "");
    assert_eq!(trial.titles(), ["Untitled", "• Untitled 2"]);
}

#[test]
fn a_file_in_two_bytes_a_letter_stays_one() {
    let folder = Folder::new("wide");
    let path = folder.0.join("wide.txt");

    fs::write(&path, b"\xff\xfeh\0i\0").unwrap();

    let mut trial = Trial::opening(&path);

    assert_eq!(
        trial.editor.sheet().format.encoding,
        Encoding::Utf16 { is_big: false }
    );

    trial.typed("o");
    trial.say(Message::Save);

    assert_eq!(fs::read(&path).unwrap(), b"\xff\xfeo\0h\0i\0");
}

#[test]
fn the_language_is_told_by_the_file_and_one_chosen_by_hand_is_remembered_for_it() {
    let folder = Folder::new("language");
    let path = folder.holds("run", "#!/bin/sh\necho one\n");
    let place = folder.0.join("state/languages");
    let (keeps, kept) = channel();
    let mut trial = Trial::new();

    trial.editor.remembered_at = Some(place.clone());
    trial.editor.keeper = Some(Keeper::over(keeps));
    trial.editor.open(path.clone());
    trial.run();

    assert_eq!(trial.editor.sheet().language(), Language::Shell);
    assert!(trial.editor.sheet().colouring.is_some());

    trial.say(Message::Choose(Some(Language::Python)));

    assert_eq!(trial.editor.sheet().language(), Language::Python);

    let real = fs::canonicalize(&path).unwrap();

    assert_eq!(
        kept.try_recv(),
        Ok(Keep::Language {
            path: real.clone(),
            language: Some(Language::Python),
        })
    );

    let mut remembered = Remembered::default();

    remembered.remember(&real, Some(Language::Python));
    remembered.save_to(&place).unwrap();

    let mut again = Trial::new();

    again.editor.remembered_at = Some(place);
    again.editor.open(path);
    again.run();

    assert_eq!(again.editor.sheet().language(), Language::Python);

    again.say(Message::Choose(None));

    assert_eq!(again.editor.sheet().language(), Language::Shell);

    again.say(Message::Choose(Some(Language::Plain)));

    assert!(again.editor.sheet().colouring.is_none());
}

#[test]
fn a_text_that_is_saved_under_a_name_takes_its_language_from_it() {
    let folder = Folder::new("saved-language");
    let mut trial = Trial::new();

    trial.typed("fn main() {}");

    assert_eq!(trial.editor.sheet().language(), Language::Plain);

    trial.say(Message::Save);
    trial.choose(Some(folder.0.join("main.rs")));

    assert_eq!(trial.editor.sheet().language(), Language::Rust);
    assert!(trial.editor.sheet().colouring.is_some());
}

#[test]
fn every_language_is_offered_below_the_one_that_was_guessed_and_the_chosen_one_is_ticked() {
    let mut trial = Trial::new();
    let offered = |trial: &Trial| {
        view::menus::submenu(&trial.editor, Submenu::Languages)
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
    };
    let ticked = |trial: &Trial| {
        offered(trial)
            .into_iter()
            .filter(|entry| entry.icon == Icon::Check)
            .map(|entry| entry.text)
            .collect::<Vec<_>>()
    };

    let names: Vec<String> = offered(&trial)
        .into_iter()
        .map(|entry| entry.text)
        .collect();

    assert_eq!(
        names[..4],
        ["Auto-detect (Plain text)", "Plain text", "Assembly", "C"]
    );
    assert_eq!(names.len(), Language::ALL.len() + 2);
    assert_eq!(ticked(&trial), ["Auto-detect (Plain text)"]);

    trial.say(Message::Choose(Some(Language::Rust)));

    assert_eq!(trial.editor.sheet().language(), Language::Rust);
    assert_eq!(ticked(&trial), ["Rust"]);
}

#[test]
fn tabs_or_spaces_are_taken_from_the_file_and_changed_by_hand() {
    let folder = Folder::new("indented");
    let spaced = folder.holds("a.py", "def f():\n  if x:\n    pass\n");
    let tabbed = folder.holds("b.c", "int f() {\n\treturn 0;\n}\n");
    let (keeps, kept) = channel();
    let mut trial = Trial::opening(&spaced);

    trial.editor.keeper = Some(Keeper::over(keeps));

    let indented = |trial: &Trial| trial.editor.sheet().document.indentation();

    assert_eq!(
        indented(&trial),
        Indentation {
            stop: TabStop::Two,
            uses_spaces: true,
        }
    );

    trial.editor.open(tabbed);
    trial.run();

    assert_eq!(
        indented(&trial),
        Indentation {
            stop: TabStop::Four,
            uses_spaces: false,
        }
    );

    let wide = Indentation {
        stop: TabStop::Eight,
        uses_spaces: false,
    };

    trial.say(Message::IndentBy(wide));

    assert_eq!(indented(&trial), wide);
    assert_eq!(
        trial.editor.sheet().document.text().tab_stop(),
        TabStop::Eight
    );
    assert!(matches!(
        kept.try_recv(),
        Ok(Keep::Settings { now: choice, .. }) if choice.tab_width == 8 && !choice.uses_spaces
    ));

    let mut settings = Settings::default();

    settings.editor.tab_width = 2;
    trial.editor.settled(&settings, &mut trial.desk);

    assert_eq!(indented(&trial), wide);

    trial.say(Message::New);

    assert_eq!(indented(&trial).stop, TabStop::Two);
}

#[test]
fn line_endings_are_changed_and_written_as_chosen() {
    let folder = Folder::new("endings");
    let path = folder.holds("a.txt", "one\ntwo\n");
    let mut trial = Trial::opening(&path);

    trial.say(Message::EndLines(Ending::CrLf));

    assert_eq!(trial.text(), "one\r\ntwo\r\n");
    assert_eq!(trial.titles(), ["• a.txt"]);

    trial.say(Message::Save);

    assert_eq!(fs::read_to_string(&path).unwrap(), "one\r\ntwo\r\n");
    assert_eq!(trial.titles(), ["a.txt"]);

    trial.edit(Action::Undo);

    assert_eq!(trial.text(), "one\ntwo\n");
    assert_eq!(trial.editor.sheet().document.ending(), Ending::Lf);

    trial.say(Message::Save);

    assert_eq!(fs::read_to_string(&path).unwrap(), "one\ntwo\n");

    let tab = trial.editor.focused();
    let before = trial.editor.sheet().document.text().clone();

    trial.typed("x");
    trial.say(Message::Converted {
        tab,
        after: Ending::CrLf.applied_to(&before),
        before,
        ending: Ending::CrLf,
    });

    assert_eq!(trial.editor.sheet().document.ending(), Ending::Lf);
}

#[test]
fn line_numbers_are_shown_until_they_are_turned_off() {
    let mut trial = Trial::new();

    assert!(trial.editor.choice.is_numbered);

    trial.say(Message::Numbers(false));

    assert!(!trial.editor.choice.is_numbered);
}

fn titles_of_the_buttons(editor: &Editor) -> Vec<(&'static str, Tone, bool)> {
    editor
        .title_buttons()
        .into_iter()
        .map(|button| {
            let is_pressable =
                button.means.is_some() || button.menu.is_some() || button.raises.is_some();

            (button.name, button.tone, is_pressable)
        })
        .collect()
}

#[test]
fn a_narrow_window_leaves_its_room_to_the_tabs_and_shows_only_the_sign_of_saving() {
    let mut trial = Trial::new();
    let said = |trial: &Trial| trial.editor.title_buttons()[0].said;

    trial.say(Message::New);
    trial.typed("words");

    assert!(!trial.editor.is_fitted(900.0, 660.0));
    assert_eq!(said(&trial), Some("Save"));
    assert!(trial.editor.is_fitted(640.0, 660.0));
    assert!(!trial.editor.is_fitted(620.0, 660.0));
    assert_eq!(said(&trial), None);
    assert_eq!(
        titles_of_the_buttons(&trial.editor),
        [
            ("Save", Tone::Plain, true),
            ("Find", Tone::Plain, true),
            ("More", Tone::Plain, true)
        ]
    );
    assert!(trial.editor.is_fitted(900.0, 660.0));
}

#[test]
fn a_start_without_a_file_shows_no_tab_until_a_text_is_begun_or_opened() {
    let folder = Folder::new("start");
    let path = folder.holds("a.txt", "a");
    let mut trial = Trial::new();

    assert!(trial.editor.is_at_the_start());
    assert!(trial.editor.hides_the_tabs());
    assert_eq!(trial.editor.title(), "Text Editor");
    assert_eq!(
        titles_of_the_buttons(&trial.editor),
        [("More", Tone::Plain, true)]
    );

    trial.say(Message::New);

    assert!(!trial.editor.is_at_the_start());
    assert_eq!(trial.titles(), ["Untitled"]);

    trial.say(Message::New);

    assert_eq!(trial.titles(), ["Untitled", "Untitled 2"]);

    let mut opened = Trial::new();

    opened.say(Message::OpenLately(path));

    assert!(!opened.editor.is_at_the_start());
    assert_eq!(opened.titles(), ["a.txt"]);

    let mut pasted = Trial::new();

    pasted.say(Message::Paste);

    assert!(!pasted.editor.is_at_the_start());
    assert_eq!(pasted.desk.wishes(), [Wish::Paste]);
}

#[test]
fn saving_is_offered_in_the_title_bar_only_while_something_is_unsaved() {
    let folder = Folder::new("marked");
    let path = folder.holds("a.txt", "a");
    let mut trial = Trial::opening(&path);
    let names = |trial: &Trial| {
        titles_of_the_buttons(&trial.editor)
            .into_iter()
            .map(|(name, ..)| name)
            .collect::<Vec<_>>()
    };

    assert_eq!(names(&trial), ["Find", "More"]);

    trial.typed("b");

    assert_eq!(names(&trial), ["Save", "Find", "More"]);
    assert_eq!(trial.editor.title(), "• a.txt");

    trial.say(Message::Save);

    assert_eq!(names(&trial), ["Find", "More"]);
    assert_eq!(trial.editor.title(), "a.txt");
}

#[test]
fn a_changed_line_is_shown_beside_what_was_saved_and_taken_back() {
    let folder = Folder::new("since");
    let path = folder.holds("a.txt", "one\ntwo\nthree\n");
    let mut trial = Trial::opening(&path);

    let tab = trial.editor.focused();
    let noting = |trial: &Trial, line| trial.editor.sheet().watched.notes().at(line);

    trial.edit(Action::Select {
        selection: Selection::at(7),
        follows: true,
    });
    trial.typed("s");

    assert_eq!(noting(&trial, 1), Some(Noting::Changed));
    assert_eq!(noting(&trial, 0), None);

    trial.say(Message::ShowChange(tab, 1));

    assert_eq!(trial.editor.change_at, Some((tab, 1)));
    assert!(trial.editor.can_dismiss());

    trial.say(Message::UndoTheChange);

    assert_eq!(trial.text(), "one\ntwo\nthree\n");
    assert_eq!(trial.editor.change_at, None);
    assert!(trial.editor.sheet().watched.notes().is_empty());

    trial.say(Message::Undo);

    assert_eq!(trial.text(), "one\ntwos\nthree\n");
}

#[test]
fn a_line_stays_marked_until_the_file_is_saved() {
    let folder = Folder::new("marks");
    let path = folder.holds("a.txt", "one\n");
    let mut trial = Trial::opening(&path);

    trial.typed("new\n");

    assert_eq!(
        trial.editor.sheet().watched.notes().at(0),
        Some(Noting::New)
    );

    trial.say(Message::Save);

    assert!(trial.editor.sheet().watched.notes().is_empty());
}

#[test]
fn what_another_program_wrote_is_shown_below_the_lines_it_changed() {
    let folder = Folder::new("beside");
    let path = folder.holds("a.txt", "one\ntwo\nthree\n");
    let mut trial = Trial::opening(&path);

    trial.typed("my ");
    fs::write(&path, "one\ntwo or more\nthree\n").unwrap();
    trial.say(Message::Changed(folder.0.clone()));

    let beside = trial.editor.sheet().watched.beside().unwrap();

    assert_eq!(beside.between.after, [(1, 0..2)]);
    assert_eq!(beside.tints.len(), 1);

    trial.say(Message::KeepWhatIsHere);

    assert!(trial.editor.sheet().watched.beside().is_none());
    assert_eq!(trial.text(), "my one\ntwo\nthree\n");
    assert_eq!(
        trial.editor.sheet().watched.notes().at(0),
        Some(Noting::Changed)
    );

    trial.say(Message::Save);

    assert_eq!(fs::read_to_string(&path).unwrap(), "my one\ntwo\nthree\n");
}

#[test]
fn another_encoding_is_chosen_for_a_file_and_written_by_saving() {
    let folder = Folder::new("encoded");
    let path = folder.holds("a.txt", "Zażółć");
    let mut trial = Trial::opening(&path);

    trial.say(Message::EncodeAs(Encoding::Utf8 { has_a_mark: false }));

    assert_eq!(trial.titles(), ["a.txt"]);

    trial.say(Message::EncodeAs(Encoding::OneByte(OneByte::Windows1250)));

    assert_eq!(trial.titles(), ["• a.txt"]);

    trial.say(Message::Save);

    assert_eq!(
        fs::read(&path).unwrap(),
        [b'Z', b'a', 0xbf, 0xf3, 0xb3, 0xe6]
    );
}

#[test]
fn a_file_that_was_opened_or_saved_is_kept_as_opened_lately() {
    let folder = Folder::new("lately");
    let path = folder.holds("a.txt", "a");
    let (keeps, kept) = channel();
    let mut trial = Trial::new();
    let opened = |kept: &Receiver<Keep>| match kept.try_recv() {
        Ok(Keep::Opened { path, .. }) => Some(path),
        _ => None,
    };

    trial.editor.recent_at = Some(folder.0.join("state/recent-texts"));
    trial.editor.keeper = Some(Keeper::over(keeps));
    trial.editor.open(path.clone());
    trial.run();

    assert_eq!(opened(&kept), Some(path.clone()));

    trial.say(Message::Reload);

    assert_eq!(opened(&kept), None);

    trial.editor.open(folder.0.join("not-there.txt"));
    trial.run();

    assert_eq!(opened(&kept), None);

    trial.typed("x");
    trial.say(Message::Save);

    assert_eq!(opened(&kept), Some(folder.0.join("not-there.txt")));
}

#[test]
fn words_that_run_on_are_passed_over_while_whole_words_are_sought() {
    let mut trial = Trial::new();

    trial.typed("path paths path");
    trial.edit(Action::Select {
        selection: Selection::at(0),
        follows: true,
    });
    trial.say(Message::Find);
    trial.say(Message::Seek("path".to_owned()));

    let count = |trial: &Trial| trial.editor.finding.tally.map(|tally| tally.count);

    assert_eq!(count(&trial), Some(3));

    trial.say(Message::WholeWords(true));

    assert_eq!(count(&trial), Some(2));

    trial.say(Message::With("way".to_owned()));
    trial.say(Message::ReplaceEverywhere);

    assert_eq!(trial.text(), "way paths way");
}

#[test]
fn replacing_is_shown_and_put_away_while_finding() {
    let mut trial = Trial::new();

    trial.say(Message::Replaces(true));

    assert_eq!(trial.editor.bar, Bar::None);

    trial.say(Message::New);
    trial.say(Message::Find);
    trial.say(Message::Replaces(true));

    assert_eq!(trial.editor.bar, Bar::Find { replaces: true });

    trial.say(Message::Replaces(false));

    assert_eq!(trial.editor.bar, Bar::Find { replaces: false });
}

#[test]
fn the_settings_are_a_tab_beside_the_texts_that_stays_until_it_is_closed() {
    let mut trial = Trial::new();

    trial.say(Message::Edit(
        trial.editor.focused(),
        Action::Type("one".to_owned()),
    ));
    trial.say(OwnAsked::Open.into());

    let tab = trial.editor.focused();

    assert_eq!(trial.editor.settings_tab(), SettingsTab::InFront);
    assert!(trial.editor.title_buttons().is_empty());

    trial.asks_for_a_tab(TabAsked::Focus(tab));

    assert_eq!(trial.editor.settings_tab(), SettingsTab::Behind);
    assert_eq!(trial.editor.sheet().document.text().slice(0..3), "one");

    trial.asks_for_a_tab(TabAsked::OpenTheSettings);

    assert_eq!(trial.editor.settings_tab(), SettingsTab::InFront);

    trial.asks_for_a_tab(TabAsked::LeaveTheSettings);

    assert_eq!(trial.editor.settings_tab(), SettingsTab::Closed);

    trial.say(OwnAsked::Open.into());
    trial.say(Message::CloseTheTab);

    assert_eq!(trial.editor.settings_tab(), SettingsTab::Closed);
    assert_eq!(trial.editor.tabs.open().len(), 1);
}

#[test]
fn the_keys_that_turn_tabs_reach_the_settings_after_the_last_text() {
    let mut trial = Trial::new();

    trial.say(Message::New);
    trial.say(Message::New);
    trial.say(OwnAsked::Open.into());

    let [first, .., last] = trial.editor.tabs.open() else {
        panic!("several texts are open");
    };

    let (first, last) = (first.id, last.id);

    trial.say(Message::NextTab);

    assert_eq!(trial.editor.settings_tab(), SettingsTab::Behind);
    assert_eq!(trial.editor.focused(), first);

    trial.say(Message::PreviousTab);

    assert_eq!(trial.editor.settings_tab(), SettingsTab::InFront);

    trial.say(Message::PreviousTab);

    assert_eq!(trial.editor.settings_tab(), SettingsTab::Behind);
    assert_eq!(trial.editor.focused(), last);
}

#[test]
fn a_text_that_is_not_kept_comes_before_the_settings_when_the_window_is_closed() {
    let mut trial = Trial::new();

    trial.say(Message::Edit(
        trial.editor.focused(),
        Action::Type("one".to_owned()),
    ));
    trial.say(OwnAsked::Open.into());
    trial.editor.asked_to_close(&mut trial.desk);

    assert_eq!(trial.editor.settings_tab(), SettingsTab::Behind);
    assert_eq!(trial.editor.closing, Some(trial.editor.focused()));
}

#[test]
fn the_settings_keep_the_window_when_the_last_text_is_closed() {
    let mut trial = Trial::new();

    trial.say(Message::New);
    trial.say(OwnAsked::Open.into());

    let tab = trial.editor.focused();

    trial.asks_for_a_tab(TabAsked::Focus(tab));
    trial.asks_for_a_tab(TabAsked::Close(tab));

    assert!(!trial.is_closed());
    assert!(trial.editor.is_at_the_start());
    assert_eq!(trial.editor.settings_tab(), SettingsTab::InFront);

    trial.asks_for_a_tab(TabAsked::Close(tab));

    assert!(trial.is_closed());
}

#[test]
fn the_first_text_is_indented_with_spaces_before_any_setting_was_changed() {
    let mut trial = Trial::new();

    trial.say(Message::New);

    assert!(trial.editor.sheet().document.indentation().uses_spaces);
}

#[test]
fn what_was_not_saved_comes_back_with_its_file_language_and_cursor_and_is_marked_changed() {
    let folder = Folder::new("back");
    let path = folder.holds("a.txt", "one\r\ntwo\r\n");
    let (mut trial, _hears) = Trial::keeping_in(folder.unsaved());

    trial.say(Message::Dropped(vec![path.clone()]));
    trial.typed("changed ");
    trial.say(Message::Choose(Some(Language::Python)));
    trial.say(Message::New);
    trial.typed("never had a file");
    trial.say(Message::New);
    trial.asks_for_a_tab(TabAsked::Focus(trial.tab(0)));
    trial.edit(Action::Select {
        selection: Selection { anchor: 2, head: 5 },
        follows: false,
    });
    trial.ends();

    let again = Trial::started_again(folder.unsaved());

    assert_eq!(again.titles(), ["• a.txt", "• Untitled"]);
    assert_eq!(again.editor.focused(), again.tab(0));
    assert_eq!(again.text(), "changed one\r\ntwo\r\n");
    assert_eq!(again.editor.sheet().path.as_deref(), Some(&*path));
    assert_eq!(again.editor.sheet().language(), Language::Python);
    assert_eq!(again.editor.sheet().format.ending, Ending::CrLf);
    assert_eq!(again.selection(), Selection { anchor: 2, head: 5 });
    assert_eq!(again.editor.sheet().warning, None);
    assert!(again.editor.sheet().stamp.is_some());
    assert!(format!("{:?}", again.desk).contains("2 unsaved files restored"));
    assert_eq!(fs::read_to_string(&path).unwrap(), "one\r\ntwo\r\n");
}

#[test]
fn what_is_brought_back_stays_kept_until_it_is_saved_or_thrown_away() {
    let folder = Folder::new("until");
    let path = folder.0.join("saved.txt");
    let (mut trial, _hears) = Trial::keeping_in(folder.unsaved());

    trial.typed("to be saved");
    trial.say(Message::New);
    trial.typed("to be thrown away");
    trial.ends();

    Trial::started_again(folder.unsaved()).ends();

    let mut again = Trial::started_again(folder.unsaved());

    assert_eq!(again.titles(), ["• Untitled", "• Untitled 2"]);

    again.say(Message::Save);
    again.choose(Some(path.clone()));
    again.asks_for_a_tab(TabAsked::Focus(again.tab(1)));
    again.say(Message::CloseTheTab);
    again.say(Message::CloseWithoutSaving);
    again.ends();

    let last = Trial::started_again(folder.unsaved());

    assert_eq!(fs::read_to_string(&path).unwrap(), "to be saved");
    assert!(last.editor.is_at_the_start());
    assert!(!format!("{:?}", last.desk).contains("not saved"));
}

#[test]
fn a_text_thrown_away_with_the_window_and_one_taken_back_to_how_it_was_are_not_kept() {
    let folder = Folder::new("thrown");
    let path = folder.holds("a.txt", "kept");
    let (mut trial, _hears) = Trial::keeping_in(folder.unsaved());

    trial.say(Message::Dropped(vec![path]));
    trial.typed("undone ");
    trial.say(Message::Undo);
    trial.say(Message::New);
    trial.typed("thrown away");
    trial.editor.asked_to_close(&mut trial.desk);
    trial.run();
    trial.say(Message::CloseWithoutSaving);

    assert!(trial.is_closed());

    trial.ends();

    assert!(
        Trial::started_again(folder.unsaved())
            .editor
            .is_at_the_start()
    );
}

#[test]
fn a_file_that_was_changed_or_removed_meanwhile_is_told_of_once_its_text_is_back() {
    let folder = Folder::new("meanwhile-kept");
    let changed = folder.holds("changed.txt", "mine");
    let gone = folder.holds("gone.txt", "mine too");
    let (mut trial, _hears) = Trial::keeping_in(folder.unsaved());

    trial.say(Message::Dropped(vec![changed.clone()]));
    trial.typed("new ");
    trial.say(Message::Dropped(vec![gone.clone()]));
    trial.typed("new ");
    trial.ends();

    fs::write(&changed, "theirs, which is longer").unwrap();
    fs::remove_file(&gone).unwrap();

    let mut again = Trial::started_again(folder.unsaved());

    assert!(matches!(
        again.editor.sheet().warning,
        Some(Warning::Changed(Some(_)))
    ));
    assert_eq!(again.text(), "new mine");

    again.say(Message::Save);

    assert_eq!(again.editor.sheet().warning, Some(Warning::Overwrite));
    assert_eq!(
        fs::read_to_string(&changed).unwrap(),
        "theirs, which is longer"
    );

    again.asks_for_a_tab(TabAsked::Focus(again.tab(1)));

    assert_eq!(again.editor.sheet().warning, Some(Warning::Gone));
    assert_eq!(again.text(), "new mine too");

    again.say(Message::Save);

    assert_eq!(fs::read_to_string(&gone).unwrap(), "new mine too");
}

#[test]
fn a_file_that_was_emptied_and_not_saved_comes_back_empty_and_is_opened_once() {
    let folder = Folder::new("emptied");
    let path = folder.holds("a.txt", "all of it");
    let (mut trial, _hears) = Trial::keeping_in(folder.unsaved());

    trial.say(Message::Dropped(vec![path.clone()]));
    trial.edit(Action::SelectAll);
    trial.edit(Action::Cut);
    trial.ends();

    let (mut again, hears) = Trial::keeping_in(folder.unsaved());

    again.editor.opening = vec![path];
    again.editor.writer.as_ref().unwrap().take_back();

    let Ok(Heard::TakenBack(taken)) = hears.recv_timeout(Duration::from_secs(30)) else {
        panic!("nothing was told of what was kept");
    };

    again.say(Message::TakenBack(taken));

    assert_eq!(again.titles(), ["• a.txt"]);
    assert_eq!(again.text(), "");
}

#[test]
fn a_text_too_large_to_be_kept_is_told_of_and_left_out() {
    let folder = Folder::new("too-large");
    let (mut trial, _hears) = Trial::keeping_in(folder.unsaved());

    trial.typed("small");
    trial.edit(Action::Paste("x".repeat(crate::kept::MOST_KEPT)));

    assert!(format!("{:?}", trial.desk).contains("Unsaved changes over 32 MiB are not backed up"));

    trial.ends();

    assert!(
        Trial::started_again(folder.unsaved())
            .editor
            .is_at_the_start()
    );
}

#[test]
fn a_text_that_did_not_change_is_not_written_again() {
    let folder = Folder::new("unchanged");
    let (mut trial, _hears) = Trial::keeping_in(folder.unsaved());
    let written = |ending: &str| {
        fs::read_dir(folder.unsaved())
            .into_iter()
            .flatten()
            .flat_map(|own| fs::read_dir(own.unwrap().path()).into_iter().flatten())
            .map(|file| file.unwrap().path())
            .find(|file| file.extension().is_some_and(|known| known == ending))
            .and_then(|file| {
                Some((
                    fs::metadata(&file).ok()?.ino(),
                    fs::read_to_string(file).ok()?,
                ))
            })
    };
    let waited = |ending: &str, holding: &str| {
        let since = Instant::now();

        loop {
            if let Some(found) = written(ending).filter(|(_, text)| text.ends_with(holding)) {
                return found.0;
            }

            assert!(since.elapsed() < Duration::from_secs(30), "{holding:?}");

            thread::sleep(Duration::from_millis(5));
        }
    };

    trial.typed("once");

    let text = waited("text", "once");

    trial.edit(Action::Select {
        selection: Selection { anchor: 1, head: 1 },
        follows: false,
    });
    waited("position", " 1 1\n");
    trial.say(Message::Find);
    trial.say(Message::Dismiss);

    assert_eq!(written("text").map(|(inode, _)| inode), Some(text));
}

#[test]
fn the_start_screen_comes_when_the_last_tab_is_closed_and_closing_it_once_more_ends_the_window() {
    let folder = Folder::new("last-tab");
    let path = folder.holds("a.txt", "a");
    let mut trial = Trial::opening(&path);

    let tab = trial.editor.focused();

    trial.say(Message::Find);
    trial.asks_for_a_tab(TabAsked::Close(tab));

    assert!(!trial.is_closed());
    assert!(trial.editor.is_at_the_start());
    assert!(trial.editor.hides_the_tabs());
    assert_eq!(trial.editor.bar, Bar::None);
    assert_eq!(trial.titles(), ["Start"]);

    trial.say(Message::CloseTheTab);

    assert!(trial.is_closed());
}

#[test]
fn what_is_typed_on_the_start_screen_begins_a_text_with_those_letters() {
    let mut trial = Trial::new();

    for (key, modifiers, text) in [
        (Key::Letter('s'), Modifiers::CONTROL, "\u{13}"),
        (Key::Letter('z'), Modifiers::ALT, "z"),
        (Key::Letter(' '), Modifiers::NONE, " "),
        (Key::Enter, Modifiers::NONE, "\r"),
        (Key::Tab, Modifiers::NONE, "\t"),
        (Key::Backspace, Modifiers::NONE, "\u{8}"),
    ] {
        assert_eq!(trial.strikes(key, modifiers, text), Heeded::Not, "{key:?}");
    }

    assert!(trial.editor.is_at_the_start());
    assert_eq!(
        trial.strikes(Key::Letter('h'), Modifiers::SHIFT, "H"),
        Heeded::Anew
    );
    assert!(!trial.editor.is_at_the_start());
    assert_eq!(trial.text(), "H");
    assert_eq!(trial.selection(), Selection { anchor: 1, head: 1 });
    assert_eq!(trial.titles(), ["• Untitled"]);
    assert_eq!(
        trial.strikes(Key::Letter('i'), Modifiers::NONE, "i"),
        Heeded::Not
    );

    let tab = trial.editor.focused();

    trial.say(Message::CloseTheTab);
    trial.say(Message::CloseWithoutSaving);

    assert_eq!(trial.editor.focused(), tab);
    assert_eq!(trial.hears(Input::Text("zażółć")), Heeded::Anew);
    assert_eq!(trial.text(), "zażółć");
}

#[test]
fn nothing_typed_into_a_menu_or_the_settings_begins_a_text() {
    let mut trial = Trial::new();

    trial.editor.leaf_turned(view::GO_TO, true, &mut trial.desk);

    assert_eq!(trial.hears(Input::Text("a")), Heeded::Not);

    trial
        .editor
        .leaf_turned(view::GO_TO, false, &mut trial.desk);
    trial.say(OwnAsked::Open.into());

    assert_eq!(trial.hears(Input::Text("a")), Heeded::Not);
    assert!(trial.editor.is_at_the_start());
}

#[test]
fn a_file_of_another_encoding_is_opened_once_it_is_said_what_it_is_and_saved_as_that() {
    let folder = Folder::new("foreign");
    let path = folder.holds_bytes("a.txt", POLISH);
    let mut trial = Trial::opening(&path);

    let State::Asking { foreign, chosen } = &trial.editor.sheet().state else {
        panic!("{:?}", trial.editor.sheet().state);
    };

    assert_eq!(*chosen, OneByte::Windows1250);
    assert_eq!(foreign.would_read(*chosen), "Zażółć gęślą jaźń");

    view::of(&trial.editor);
    trial.typed("x");
    trial.say(Message::Save);
    trial.say(Message::ChooseEncoding(OneByte::Windows1252));

    assert!(matches!(
        &trial.editor.sheet().state,
        State::Asking {
            chosen: OneByte::Windows1252,
            ..
        }
    ));

    trial.say(Message::ChooseEncoding(OneByte::Windows1250));
    trial.say(Message::OpenInTheChosen);

    assert_eq!(trial.editor.sheet().state, State::Ready);
    assert_eq!(trial.text(), "Zażółć gęślą jaźń\r\n");
    assert_eq!(trial.titles(), ["a.txt"]);
    assert_eq!(
        trial.editor.sheet().format.encoding,
        Encoding::OneByte(OneByte::Windows1250)
    );

    trial.typed("Łódź ");
    trial.say(Message::Save);

    assert_eq!(
        fs::read(&path).unwrap(),
        [&b"\xa3\xf3d\x9f "[..], POLISH].concat()
    );

    trial.say(Message::Reload);

    assert_eq!(trial.text(), "Łódź Zażółć gęślą jaźń\r\n");
    assert_eq!(trial.editor.sheet().warning, None);
}

#[test]
fn a_letter_the_encoding_lacks_is_told_of_before_anything_is_written() {
    let folder = Folder::new("lacks");
    let path = folder.holds_bytes("a.txt", b"caf\xe9\n");
    let mut trial = Trial::opening(&path);

    trial.say(Message::ChooseEncoding(OneByte::Latin1));
    trial.say(Message::OpenInTheChosen);
    trial.edit(Action::Select {
        selection: Selection { anchor: 6, head: 6 },
        follows: false,
    });
    trial.typed("5 €");
    trial.say(Message::CloseTheTab);
    trial.say(Message::SaveAndClose);

    assert_eq!(fs::read(&path).unwrap(), b"caf\xe9\n");
    assert!(!trial.editor.is_at_the_start());
    assert_eq!(
        trial.editor.sheet().warning,
        Some(Warning::NoSuchLetter {
            letter: '€',
            at: 8,
            encoding: OneByte::Latin1,
        })
    );

    view::of(&trial.editor);
    trial.say(Message::ShowTheLetter);

    assert_eq!(
        trial.selection(),
        Selection {
            anchor: 8,
            head: 11
        }
    );

    trial.say(Message::SaveAsUtf8);

    assert_eq!(fs::read_to_string(&path).unwrap(), "café\n5 €");
    assert_eq!(trial.editor.sheet().warning, None);
    assert_eq!(trial.titles(), ["a.txt"]);
}

#[test]
fn what_was_not_saved_of_a_file_of_another_encoding_comes_back_in_it() {
    let folder = Folder::new("foreign-kept");
    let path = folder.holds_bytes("a.txt", POLISH);
    let (mut trial, _hears) = Trial::keeping_in(folder.unsaved());

    trial.say(Message::Dropped(vec![path.clone()]));
    trial.say(Message::OpenInTheChosen);
    trial.typed("Łódź ");
    trial.ends();

    let mut again = Trial::started_again(folder.unsaved());

    assert_eq!(
        again.editor.sheet().format.encoding,
        Encoding::OneByte(OneByte::Windows1250)
    );

    again.say(Message::Save);

    assert_eq!(
        fs::read(&path).unwrap(),
        [&b"\xa3\xf3d\x9f "[..], POLISH].concat()
    );
}

fn moves(from: &mut Trial, to: &mut Trial, tab: TabId, place: usize) {
    let moved = from
        .editor
        .gives_away(tab, &mut from.desk)
        .expect("the tab may move");

    to.editor.takes_in(moved, place, &mut to.desk);
    to.run();
}

#[test]
fn a_text_moved_to_another_window_loses_nothing_and_is_undone_and_saved_there() {
    let folder = Folder::new("moved");
    let path = folder.holds_bytes("a.txt", POLISH);
    let mut one = Trial::opening(&path);

    one.say(Message::OpenInTheChosen);
    one.typed("Łódź ");
    one.asks_for_a_tab(TabAsked::Open);
    one.asks_for_a_tab(TabAsked::Focus(one.tab(0)));

    let moving = one.tab(0);
    let written = one.text();
    let selected = one.editor.sheet().document.selection();
    let mut two = Trial::new();

    two.typed("kept here");
    moves(&mut one, &mut two, moving, 0);

    assert_eq!(one.titles().len(), 1);
    assert_eq!(two.editor.focused(), moving);
    assert_eq!(two.titles(), ["• a.txt", "• Untitled"]);
    assert_eq!(two.text(), written);
    assert_eq!(two.editor.sheet().document.selection(), selected);
    assert_eq!(
        two.editor.sheet().format.encoding,
        Encoding::OneByte(OneByte::Windows1250)
    );

    two.say(Message::Undo);

    assert_eq!(two.titles()[0], "a.txt");

    two.say(Message::Redo);
    two.say(Message::Save);

    assert_eq!(
        fs::read(&path).unwrap(),
        [&b"\xa3\xf3d\x9f "[..], POLISH].concat()
    );
}

#[test]
fn a_new_text_that_moves_keeps_what_it_holds_and_takes_a_free_number() {
    let mut one = Trial::new();
    let mut two = Trial::new();
    let mut three = Trial::new();

    one.typed("from the first");
    two.typed("from the second");

    let first = one.tab(0);

    moves(&mut one, &mut two, first, 1);

    assert_eq!(two.titles(), ["• Untitled", "• Untitled 2"]);
    assert_eq!(two.text(), "from the first");
    assert!(one.editor.is_at_the_start());

    assert!(three.editor.is_at_the_start());

    let arrived = two.tab(1);

    moves(&mut two, &mut three, arrived, 0);

    assert_eq!(three.titles(), ["• Untitled 2"]);
    assert_eq!(three.text(), "from the first");
}

#[test]
fn the_kept_copy_of_a_text_that_moved_stays_whole_and_is_forgotten_only_where_it_is_closed() {
    let folder = Folder::new("moved-kept");
    let (mut one, _hears) = Trial::keeping_in(folder.unsaved());
    let mut two = Trial::new();

    one.typed("half written");
    one.asks_for_a_tab(TabAsked::Open);

    let moving = one.tab(0);

    moves(&mut one, &mut two, moving, 0);
    two.typed(" and gone on with");
    one.ends();
    two.ends();

    let again = Trial::started_again(folder.unsaved());

    assert_eq!(again.text(), "half written and gone on with");
}

#[test]
fn a_text_that_is_being_written_stays_until_it_is_done() {
    let folder = Folder::new("moved-saving");
    let path = folder.holds("a.txt", "one");
    let mut trial = Trial::opening(&path);

    trial.typed("two ");

    let tab = trial.tab(0);

    assert!(trial.editor.may_move(tab));

    trial.editor.handle(Message::Save, &mut trial.desk);

    assert!(!trial.editor.may_move(tab));
    assert!(trial.editor.gives_away(tab, &mut trial.desk).is_none());

    trial.run();

    assert!(trial.editor.may_move(tab));
}

#[test]
fn a_text_that_waits_for_a_name_stays_until_the_chooser_answers() {
    let mut trial = Trial::new();

    trial.typed("nameless");

    let tab = trial.tab(0);

    trial.editor.handle(Message::Save, &mut trial.desk);

    assert!(!trial.editor.may_move(tab));

    trial
        .editor
        .handle(Message::ToSaveAs(tab, None), &mut trial.desk);

    assert!(trial.editor.may_move(tab));
}

#[test]
fn the_picture_of_a_tab_shows_its_first_lines_that_say_something() {
    let folder = Folder::new("glimpse");
    let path = folder.holds("a.txt", "\n\talpha\n\nbeta\ngamma\ndelta\nepsilon\n");
    let trial = Trial::opening(&path);

    assert_eq!(
        trial.editor.sheet().glimpse(),
        ["    alpha", "beta", "gamma", "delta", "epsilon"]
    );
}
