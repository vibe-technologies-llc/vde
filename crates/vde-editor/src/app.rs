use std::{
    collections::HashMap,
    env, io,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    thread,
};

use jiff::Timestamp;
use vde_core::{Chord, Key, KeyEvent, Modifiers, Picture, Size, Stroke};
use vde_programs::{Dress, own_icons};
use vde_toolkit::{
    About, App, Command, Desk, Dialog, Element, Heeded, Input, Leaf, Neighbour, OwnAsked,
    OwnSettings, Parcel, Post, Seat, SettingsTab, TabAsked, TitleButton, Tone,
    config::{self, Settings},
    document::{
        Action, Document, Encoding, Ending, Format, Indentation, Needle, OneByte, Rope, Selection,
        TabStop, Tally,
    },
    sheet::Change,
    syntax::{Colouring, Language},
    theme::Appearance,
    widgets::{Icon, Measure, Pane, Rect, Tab, TabId, TabSign, Tabs},
};
use vde_words::common;
use vde_work::{Echoes, Stamp, Unsaved, Watch};

use crate::{
    asked::Place,
    disk::{self, Foreign, Held, Unread, Unwritten},
    keeper::{Keep, Keeper},
    kept::{
        self, Heard, KeptText, KeptWriter, MOST_KEPT, Position, Restored, Safekeeping, TakenBack,
    },
    marks::{Comparer, Comparing, Edges, Watched, bytes_of},
    recent::{self, Lately, Recent},
    remembered::Remembered,
    seeker::{Answer, Request, Seeker, Sought},
    view, words,
};

const ZOOM_STEP: u32 = 10;

#[derive(Clone, Debug)]
pub enum Message {
    Edit(TabId, Action),
    Read(TabId, Arc<Result<Held, Unread>>),
    Saved(TabId, Saved),
    Looked {
        tab: TabId,
        was: Option<Stamp>,
        is: Option<Stamp>,
    },
    Changed(PathBuf),
    TakenBack(TakenBack),
    Checked {
        tab: TabId,
        was: Option<Stamp>,
        is: Option<Stamp>,
        real: PathBuf,
    },
    ToOpen(Vec<PathBuf>),
    ToSaveAs(TabId, Option<PathBuf>),
    NotChosen(Arc<io::Error>),
    Drawn(Option<Picture>, Option<Picture>),
    Lately(Vec<Lately>),
    Pictured(Vec<(PathBuf, Option<Picture>)>),
    ShowLately,
    OpenLately(PathBuf),
    Own(OwnAsked),
    About,
    Replaces(bool),
    WholeWords(bool),
    Found(TabId, u64, Answer),
    NotKept(String),
    Dropped(Vec<PathBuf>),
    New,
    Open,
    Save,
    SaveAs,
    CloseTheTab,
    NextTab,
    PreviousTab,
    Find,
    Replace,
    Seek(String),
    With(String),
    MatchCase(bool),
    FindNext,
    FindPrevious,
    ReplaceOne,
    ReplaceEverywhere,
    GoTo,
    Line(String),
    GoThere,
    Dismiss,
    Wrap(bool),
    Numbers(bool),
    Zoom(i32),
    UsualZoom,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    SelectAll,
    Reload,
    KeepWhatIsHere,
    SaveOver,
    SaveAsUtf8,
    ShowTheLetter,
    ChooseEncoding(OneByte),
    OpenInTheChosen,
    EncodeAs(Encoding),
    SaveAndClose,
    CloseWithoutSaving,
    DoNotClose,
    Offer(Submenu),
    Choose(Option<Language>),
    Coloured,
    ReadBeside(TabId, Arc<Result<Held, Unread>>),
    Marked(TabId),
    ShowChange(TabId, usize),
    UndoTheChange,
    SortRecent(RecentBy),
    IndentBy(Indentation),
    EndLines(Ending),
    Converted {
        tab: TabId,
        before: Rope,
        after: Rope,
        ending: Ending,
    },
    CommentLines,
    DoubleTheLine,
    MoveLines {
        is_up: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Submenu {
    Languages,
    Indentation,
    Endings,
    Encodings,
    Zoom,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RecentBy {
    Name,
    Folder,
    #[default]
    Opened,
}

#[derive(Clone, Debug)]
pub struct Saved {
    pub path: PathBuf,
    pub real: PathBuf,
    pub text: Rope,
    pub ending: Ending,
    pub outcome: Arc<Result<Stamp, Unwritten>>,
}

#[derive(Debug)]
pub enum Job {
    Picture(Vec<PathBuf>),

    Read {
        tab: TabId,
        path: PathBuf,
        known: Option<OneByte>,
        remembered_at: Option<PathBuf>,
    },
    Decode {
        tab: TabId,
        foreign: Box<Foreign>,
        encoding: OneByte,
    },
    Convert {
        tab: TabId,
        text: Rope,
        ending: Ending,
    },
    Save {
        tab: TabId,
        path: PathBuf,
        text: Rope,
        format: Format,
        expected: Option<Option<Stamp>>,
    },
    Look {
        tab: TabId,
        path: PathBuf,
        was: Option<Stamp>,
    },
    Check {
        tab: TabId,
        path: PathBuf,
        was: Option<Stamp>,
    },
    ChooseToOpen(Option<PathBuf>),
    ChooseToSave {
        tab: TabId,
        folder: Option<PathBuf>,
        name: String,
    },
    ReadBeside {
        tab: TabId,
        path: PathBuf,
        known: Option<OneByte>,
    },
    Seek(Request),
    Compare(Comparing),
    Recall(PathBuf),
}

#[derive(Debug, PartialEq, Eq)]
pub enum State {
    Reading,
    Asking {
        foreign: Box<Foreign>,
        chosen: OneByte,
    },
    Ready,
    Refused(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Warning {
    Changed(Option<Stamp>),
    Gone,
    Overwrite,
    NotSaved(String),
    NoSuchLetter {
        letter: char,
        at: usize,
        encoding: OneByte,
    },
}

#[derive(Debug)]
pub struct Sheet {
    pub path: Option<PathBuf>,
    pub real: PathBuf,
    pub number: u32,
    pub document: Document,
    pub format: Format,
    pub stamp: Option<Stamp>,
    pub state: State,
    pub warning: Option<Warning>,
    pub is_saving: bool,
    pub guessed: Language,
    pub chosen: Option<Language>,
    pub colouring: Option<Colouring>,
    pub watched: Watched,
    is_indented_by_hand: bool,
    saves_again: bool,
    closes_once_saved: bool,
    outgrew_keeping: bool,
}

#[derive(Debug)]
struct Safe {
    id: u64,
    kept: KeptText,
    position: Position,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Bar {
    #[default]
    None,
    Find {
        replaces: bool,
    },
}

#[derive(Debug, Default)]
pub struct Finding {
    pub sought: String,
    pub with: String,
    pub matches_case: bool,
    pub whole_words: bool,
    pub tally: Option<Tally>,
    pub number: u64,
    pub edges: Option<Edges>,
    asked: u64,
    within: Rope,
}

pub struct Editor {
    pub own: OwnSettings,
    pub tabs: Tabs,
    pub sheets: HashMap<TabId, Sheet>,
    pub bar: Bar,
    pub finding: Finding,
    pub closing: Option<TabId>,
    pub choice: config::Editor,
    pub jobs: Vec<Job>,
    pub change_at: Option<(TabId, usize)>,
    pub recent_by: (RecentBy, bool),
    pub remembered_at: Option<PathBuf>,
    pub recent_at: Option<PathBuf>,
    pub typed_line: String,
    pub lately: Vec<Lately>,
    pub big_icon: Option<Picture>,
    awaits_a_text: bool,
    is_narrow: bool,
    is_tight: bool,
    is_raised: bool,
    offers_lately: bool,
    post: Option<Post<Message>>,
    kept: config::Editor,
    echoes: Echoes<config::Editor>,
    opening: Vec<PathBuf>,
    places: HashMap<PathBuf, Place>,
    is_leaving: bool,
    is_choosing: bool,
    being_named: Option<TabId>,
    untitled: u32,
    watch: Option<Watch>,
    seeker: Option<Seeker>,
    comparer: Option<Comparer>,
    keeper: Option<Keeper>,
    writer: Option<Arc<KeptWriter>>,
    safe: HashMap<TabId, Safe>,
    icon: Option<Picture>,
    safekeeping: Arc<Safekeeping>,
    seat: Option<Seat<Heard>>,
    arriving: Option<moving::Moved>,
    pictures: HashMap<PathBuf, Option<Picture>>,
}

impl Job {
    pub fn done(self, asker: Option<String>) -> Option<Message> {
        match self {
            Self::Read {
                tab,
                path,
                known,
                remembered_at,
            } => {
                let chosen = |real: &Path| {
                    remembered_at
                        .as_deref()
                        .and_then(|place| Remembered::load_from(place).of(real))
                };
                let read = match disk::read(&path, known) {
                    Ok(held) => Ok(Held {
                        chosen: chosen(&held.real),
                        ..held
                    }),

                    Err(Unread::OfAnotherEncoding(mut foreign)) => {
                        foreign.chosen = chosen(&foreign.real);
                        Err(Unread::OfAnotherEncoding(foreign))
                    }

                    Err(error) => Err(error),
                };

                Some(Message::Read(tab, Arc::new(read)))
            }

            Self::Decode {
                tab,
                foreign,
                encoding,
            } => Some(Message::Read(tab, Arc::new(foreign.read_as(encoding)))),

            Self::Convert { tab, text, ending } => Some(Message::Converted {
                tab,
                after: ending.applied_to(&text),
                before: text,
                ending,
            }),

            Self::Save {
                tab,
                path,
                text,
                format,
                expected,
            } => {
                let outcome = Arc::new(disk::write(&path, &text, format, expected));
                let real = path.canonicalize().unwrap_or_else(|_| path.clone());

                let saved = Saved {
                    path,
                    real,
                    text,
                    ending: format.ending,
                    outcome,
                };

                Some(Message::Saved(tab, saved))
            }

            Self::Look { tab, path, was } => {
                let is = Stamp::of(&path).ok()?;

                Some(Message::Looked { tab, was, is })
            }

            Self::Check { tab, path, was } => {
                let real = path.canonicalize().unwrap_or_else(|_| path.clone());
                let is = Stamp::of(&path).ok()?;

                Some(Message::Checked { tab, was, is, real })
            }

            Self::ChooseToOpen(folder) => Some(match disk::files_to_open(folder, asker) {
                Ok(paths) => Message::ToOpen(paths),
                Err(error) => Message::NotChosen(Arc::new(error)),
            }),

            Self::ChooseToSave { tab, folder, name } => {
                Some(match disk::place_to_save(folder, name, asker) {
                    Ok(path) => Message::ToSaveAs(tab, path),
                    Err(error) => Message::NotChosen(Arc::new(error)),
                })
            }

            Self::Seek(request) => {
                let answer = request.answered(&|| false)?;

                Some(Message::Found(request.tab, request.number, answer))
            }

            Self::ReadBeside { tab, path, known } => {
                Some(Message::ReadBeside(tab, Arc::new(disk::read(&path, known))))
            }

            Self::Compare(comparing) => {
                let tab = comparing.tab;

                comparing.done(&|| false).then_some(Message::Marked(tab))
            }

            Self::Recall(place) => Some(Message::Lately(recent::lately(&place))),

            Self::Picture(paths) => {
                const SIDE: u32 = 32;

                let settings = Settings::load().unwrap_or_default();
                let pictures =
                    recent::pictures_of(paths.iter().map(PathBuf::as_path), SIDE, &settings);

                Some(Message::Pictured(paths.into_iter().zip(pictures).collect()))
            }
        }
    }
}

impl Sheet {
    fn is_drawn_as(&self) -> &Path {
        const PLAIN: &str = "a.txt";

        self.path.as_deref().unwrap_or(Path::new(PLAIN))
    }

    fn empty(number: u32, usual: Indentation) -> Self {
        let mut document = Document::default();

        document.indents_by(usual);

        Self {
            path: None,
            real: PathBuf::new(),
            number,
            document,
            format: Format::default(),
            stamp: None,
            state: State::Ready,
            warning: None,
            is_saving: false,
            guessed: Language::Plain,
            chosen: None,
            colouring: None,
            watched: Watched::default(),
            is_indented_by_hand: false,
            saves_again: false,
            closes_once_saved: false,
            outgrew_keeping: false,
        }
    }

    fn brought_back(kept: &KeptText, usual: Indentation) -> Self {
        let mut document = Document::of(kept.text.clone(), kept.format.ending);

        document.is_unsaved();

        let mut sheet = Self {
            path: kept.path.clone(),
            real: kept.path.clone().unwrap_or_default(),
            document,
            format: kept.format,
            stamp: kept.stamp,
            chosen: kept.chosen,
            ..Self::empty(kept.number, usual)
        };

        sheet
            .document
            .indents_by(Indentation::shown_by(&kept.text, usual));
        sheet.guess_the_language();
        sheet
    }

    fn to_be_kept(&self) -> Option<KeptText> {
        let is_to_be_kept = self.has_something_to_lose() && self.document.text().len() <= MOST_KEPT;

        is_to_be_kept.then(|| KeptText {
            path: self.path.clone(),
            number: self.number,
            chosen: self.chosen,
            format: Format {
                ending: self.document.ending(),
                ..self.format
            },
            stamp: self.stamp,
            text: self.document.text().clone(),
        })
    }

    pub fn language(&self) -> Language {
        self.chosen.unwrap_or(self.guessed)
    }

    fn guess_the_language(&mut self) {
        const LONGEST_LOOKED_AT: usize = 512;

        let text = self.document.text();
        let end = text.floor_to_a_letter(text.line_end(0).min(LONGEST_LOOKED_AT));
        let name = self
            .path
            .as_deref()
            .and_then(Path::file_name)
            .and_then(|name| name.to_str());

        self.guessed = Language::guessed(name, &text.slice(0..end));
    }

    pub fn name(&self) -> String {
        match &self.path {
            Some(path) => path
                .file_name()
                .unwrap_or(path.as_os_str())
                .to_string_lossy()
                .into_owned(),
            None if self.number > 1 => words::new_text_numbered(self.number),
            None => words::untitled().to_owned(),
        }
    }

    pub const fn is_in_conflict(&self) -> bool {
        matches!(self.warning, Some(Warning::Changed(_) | Warning::Overwrite))
    }

    pub fn has_something_to_lose(&self) -> bool {
        self.state == State::Ready
            && self.document.is_modified()
            && !(self.stamp.is_none() && self.document.text().is_empty())
    }

    fn is_gone_from_the_disk(&mut self) {
        self.stamp = None;
        self.document.is_unsaved();
        self.warning = Some(Warning::Gone);
    }

    fn is_blank(&self) -> bool {
        self.state == State::Ready
            && self.path.is_none()
            && self.document.text().is_empty()
            && !self.document.can_undo()
    }
}

impl Editor {
    pub fn opening(paths: Vec<PathBuf>) -> Self {
        let tab = tab_called(words::untitled());
        let tabs = Tabs::with(tab);
        let choice = config::Editor::default();

        Self {
            sheets: HashMap::from([(tabs.focused().id, Sheet::empty(1, indentation_by(choice)))]),
            tabs,
            bar: Bar::None,
            finding: Finding::default(),
            closing: None,
            choice,
            jobs: Vec::new(),
            change_at: None,
            recent_by: (RecentBy::default(), true),
            remembered_at: Remembered::place(),
            recent_at: Recent::place(),
            typed_line: String::new(),
            lately: Vec::new(),
            big_icon: None,
            own: OwnSettings::new(),
            awaits_a_text: paths.is_empty(),
            is_narrow: false,
            is_tight: false,
            is_raised: false,
            offers_lately: false,
            post: None,
            kept: choice,
            echoes: Echoes::default(),
            opening: paths,
            places: HashMap::new(),
            is_leaving: false,
            is_choosing: false,
            being_named: None,
            untitled: 1,
            watch: None,
            seeker: None,
            comparer: None,
            keeper: None,
            writer: None,
            safe: HashMap::new(),
            icon: None,
            safekeeping: Arc::default(),
            seat: None,
            arriving: None,
            pictures: HashMap::new(),
        }
    }

    pub fn picture_of(&self, sheet: &Sheet) -> Option<Picture> {
        self.pictures.get(sheet.is_drawn_as())?.clone()
    }

    pub const fn is_narrow(&self) -> bool {
        self.is_narrow
    }

    pub const fn is_tight(&self) -> bool {
        self.is_tight
    }

    pub fn focused(&self) -> TabId {
        self.tabs.focused().id
    }

    pub fn is_at_the_start(&self) -> bool {
        self.awaits_a_text && self.tabs.open().len() == 1 && self.sheet().is_blank()
    }

    pub fn sheet(&self) -> &Sheet {
        &self.sheets[&self.focused()]
    }

    fn sheet_mut(&mut self) -> &mut Sheet {
        let tab = self.focused();

        self.sheets.get_mut(&tab).expect("every tab holds a text")
    }

    pub fn needle(&self) -> Option<Needle> {
        matches!(self.bar, Bar::Find { .. }).then(|| self.sought())?
    }

    fn sought(&self) -> Option<Needle> {
        Needle::of(&self.finding.sought, self.finding.matches_case)
            .map(|needle| needle.of_whole_words(self.finding.whole_words))
    }

    pub fn open(&mut self, path: PathBuf) {
        self.awaits_a_text = false;

        let held = self
            .sheets
            .iter()
            .find(|(_, sheet)| sheet.path.as_ref() == Some(&path))
            .map(|(tab, _)| *tab);

        if let Some(tab) = held {
            self.turn_to(tab);
            self.goes_to_the_place_asked_for(tab);
            return;
        }

        self.own.step_back();

        if !self.sheet().is_blank() {
            self.open_a_tab(Sheet::empty(0, self.usual_indentation()));
        }

        let tab = self.focused();
        let sheet = self.sheet_mut();

        sheet.path = Some(path.clone());
        sheet.real = path.clone();
        sheet.state = State::Reading;
        self.read(tab, path);
    }

    fn turn_to(&mut self, tab: TabId) -> bool {
        self.own.step_back();
        self.tabs.focus(tab)
    }

    fn start_a_text(&mut self) {
        self.own.step_back();

        if self.is_at_the_start() {
            self.awaits_a_text = false;
        } else {
            self.open_an_empty_tab();
        }
    }

    fn keep_as_opened(&self, tab: TabId) {
        let path = self
            .sheets
            .get(&tab)
            .filter(|sheet| sheet.stamp.is_some())
            .and_then(|sheet| sheet.path.clone());

        if let Some(path) = path.filter(|_| self.recent_at.is_some()) {
            self.keep(Keep::Opened {
                path,
                at: Timestamp::now().as_second(),
            });
        }
    }

    fn recall(&mut self) {
        if let Some(place) = self.recent_at.clone() {
            self.jobs.push(Job::Recall(place));
        }
    }

    fn read(&mut self, tab: TabId, path: PathBuf) {
        let remembered_at = self.remembered_at.clone();
        let known = self
            .sheets
            .get(&tab)
            .filter(|sheet| sheet.state == State::Ready)
            .and_then(|sheet| match sheet.format.encoding {
                Encoding::OneByte(encoding) => Some(encoding),
                _ => None,
            });

        self.jobs.push(Job::Read {
            tab,
            path,
            known,
            remembered_at,
        });
    }

    fn open_in_the_chosen(&mut self) {
        let tab = self.focused();
        let sheet = self.sheet_mut();

        if let State::Asking { foreign, chosen } = &sheet.state {
            let (foreign, encoding) = (foreign.clone(), *chosen);

            sheet.state = State::Reading;
            self.jobs.push(Job::Decode {
                tab,
                foreign,
                encoding,
            });
        }
    }

    fn open_a_tab(&mut self, sheet: Sheet) {
        let tab = self.tabs.open_beside_the_focused(tab_called(&sheet.name()));

        self.sheets.insert(tab, sheet);
    }

    fn is_taken(&self, number: u32) -> bool {
        self.sheets
            .values()
            .any(|sheet| sheet.path.is_none() && sheet.number == number)
    }

    fn free_number(&self) -> u32 {
        (1..).find(|number| !self.is_taken(*number)).unwrap_or(1)
    }

    fn open_an_empty_tab(&mut self) {
        self.untitled = self.free_number();

        self.open_a_tab(Sheet::empty(self.untitled, self.usual_indentation()));
    }

    fn take(&mut self, tab: TabId, read: &Result<Held, Unread>, desk: &mut Desk<Message>) {
        let usual = self.usual_indentation();
        let Some(sheet) = self.sheets.get_mut(&tab) else {
            return;
        };
        let is_read_again = sheet.state == State::Ready;

        match read {
            Ok(held) if is_read_again && held.stamp.is_none() => sheet.is_gone_from_the_disk(),

            Ok(held) => {
                if is_read_again {
                    sheet.document.replace_all_by(held.text.clone());
                    sheet.document.ends_lines_with(held.format.ending);
                    sheet.document.is_saved_as(&held.text, held.format.ending);
                } else {
                    sheet.document = Document::of(held.text.clone(), held.format.ending);
                    sheet.chosen = held.chosen;

                    if held.stamp.is_none() {
                        sheet.document.is_unsaved();
                    }
                }

                if held.stamp.is_some() {
                    sheet.watched.was_saved_as(held.text.clone());
                }

                sheet.format = held.format;
                sheet.stamp = held.stamp;
                sheet.real = held.real.clone();
                sheet.state = State::Ready;
                sheet.warning = None;
                sheet.guess_the_language();

                if !sheet.is_indented_by_hand {
                    let shown = Indentation::shown_by(&held.text, usual);

                    sheet.document.indents_by(shown);
                }
            }

            Err(error) if is_read_again => {
                desk.say(words::not_read_again(error.told()));
            }

            Err(Unread::OfAnotherEncoding(foreign)) => {
                sheet.real = foreign.real.clone();
                sheet.state = State::Asking {
                    chosen: foreign.guessed,
                    foreign: foreign.clone(),
                };
            }

            Err(error) => sheet.state = State::Refused(error.told()),
        }

        self.goes_to_the_place_asked_for(tab);
        self.colour_in(tab);
        self.watch_what_is_open();

        if !is_read_again && read.is_ok() {
            self.keep_as_opened(tab);
        }
    }

    fn take_back(&mut self, taken: TakenBack, desk: &mut Desk<Message>) {
        let usual = self.usual_indentation();
        let count = taken.texts.len();
        let mut first = None;

        for Restored { id, kept, position } in taken.texts {
            let mut sheet = Sheet::brought_back(&kept, usual);

            sheet.document.select(Selection {
                anchor: position.anchor,
                head: position.head,
            });

            let blank = self.sheet().is_blank().then(|| self.focused());

            if let Some(tab) = blank {
                self.sheets.remove(&tab);
            }

            if sheet.path.is_none() && self.is_taken(sheet.number) {
                sheet.number = self.free_number();
            }

            let tab = match blank {
                Some(tab) => {
                    self.sheets.insert(tab, sheet);
                    tab
                }

                None => {
                    self.open_a_tab(sheet);
                    self.focused()
                }
            };

            first.get_or_insert(tab);
            self.safe.insert(tab, Safe { id, kept, position });
            self.colour_in(tab);

            if let Some(sheet) = self.sheets.get(&tab)
                && let Some(path) = sheet.path.clone()
            {
                self.jobs.push(Job::Check {
                    tab,
                    path,
                    was: sheet.stamp,
                });
            }
        }

        if let Some(tab) = first {
            self.awaits_a_text = false;
            self.turn_to(tab);
            self.watch_what_is_open();
        }

        if taken.damaged > 0 {
            desk.say(words::kept_put_aside(
                taken.damaged,
                taken.damaged_in.display(),
            ));
        } else if count > 0 {
            desk.say(words::brought_back(count));
        }

        for path in std::mem::take(&mut self.opening) {
            self.open(path);
        }
    }

    fn checked(&mut self, tab: TabId, was: Option<Stamp>, is: Option<Stamp>, real: PathBuf) {
        let Some(sheet) = self.sheets.get_mut(&tab) else {
            return;
        };

        if sheet.stamp != was || sheet.is_saving {
            return;
        }

        sheet.real = real;

        let is_as_it_was = was
            .zip(is)
            .is_some_and(|(was, is)| was.is_unchanged_whatever_the_drive_is_numbered(is));

        if is_as_it_was {
            sheet.stamp = is;

            if !sheet.watched.knows_what_was_saved() {
                self.look_beside(tab);
            }
        } else {
            self.looked(tab, was, is);
        }

        self.watch_what_is_open();
    }

    fn keep_what_is_unsaved(&mut self, desk: &mut Desk<Message>) {
        let Some(writer) = &self.writer else {
            return;
        };

        self.safe.retain(|tab, safe| {
            let stays = self
                .sheets
                .get(tab)
                .is_some_and(|sheet| sheet.to_be_kept().is_some());

            if !stays {
                writer.forget(safe.id);
            }

            stays
        });

        for (order, tab) in self.tabs.open().iter().enumerate() {
            let Some(sheet) = self.sheets.get_mut(&tab.id) else {
                continue;
            };
            let outgrows_keeping =
                sheet.has_something_to_lose() && sheet.document.text().len() > MOST_KEPT;

            if outgrows_keeping && !sheet.outgrew_keeping {
                desk.say(words::too_large_to_keep(MOST_KEPT >> 20));
            }

            sheet.outgrew_keeping = outgrows_keeping;

            let Some(kept) = sheet.to_be_kept() else {
                continue;
            };
            let selection = sheet.document.selection();
            let position = Position {
                order,
                anchor: selection.anchor,
                head: selection.head,
            };

            match self.safe.get_mut(&tab.id) {
                Some(safe) if !safe.kept.is_as(&kept) => {
                    writer.keep(safe.id, kept.clone(), position);
                    safe.kept = kept;
                    safe.position = position;
                }

                Some(safe) if safe.position != position => {
                    writer.keep_the_position(safe.id, position);
                    safe.position = position;
                }

                Some(_) => {}

                None => {
                    let id = kept::new_id();

                    writer.keep(id, kept.clone(), position);
                    self.safe.insert(tab.id, Safe { id, kept, position });
                }
            }
        }
    }

    fn colour_in(&mut self, tab: TabId) {
        let post = self.post.clone();
        let Some(sheet) = self.sheets.get_mut(&tab) else {
            return;
        };
        let language = sheet.language();
        let coloured = sheet
            .colouring
            .as_ref()
            .map_or(Language::Plain, Colouring::language);

        sheet.document.follows_the_manners_of(language.manners());

        if coloured != language {
            sheet.colouring = colouring_of(language, post);
        }
    }

    fn look_beside(&mut self, tab: TabId) {
        let Some(sheet) = self.sheets.get(&tab) else {
            return;
        };
        let known = match sheet.format.encoding {
            Encoding::OneByte(encoding) => Some(encoding),
            _ => None,
        };

        if let Some(path) = sheet.path.clone() {
            self.jobs.push(Job::ReadBeside { tab, path, known });
        }
    }

    fn take_what_lies_beside(&mut self, tab: TabId, read: &Result<Held, Unread>) {
        let post = self.post.clone();
        let (Some(sheet), Ok(held)) = (self.sheets.get_mut(&tab), read) else {
            return;
        };

        if held.stamp.is_none() {
            return;
        }

        if sheet.is_in_conflict() {
            let colouring = colouring_of(sheet.language(), post);

            sheet.watched.is_changed_to(held.text.clone(), colouring);
        } else if held.stamp == sheet.stamp && !sheet.watched.knows_what_was_saved() {
            sheet.watched.was_saved_as(held.text.clone());
        }
    }

    fn compare_what_changed(&mut self) {
        for (tab, sheet) in &mut self.sheets {
            if !sheet.is_in_conflict() {
                sheet.watched.forget_theirs();
            }

            let text = sheet.document.text();

            self.jobs
                .extend(sheet.watched.compares(*tab, text).map(Job::Compare));
        }
    }

    fn show_the_change(&mut self, tab: TabId, line: usize) {
        let here = Some((tab, line));

        self.change_at = here.filter(|_| self.change_at != here);
    }

    fn undo_the_change(&mut self) {
        let Some((_, line)) = self.change_at.take() else {
            return;
        };
        let sheet = self.sheet_mut();
        let text = sheet.document.text().clone();

        let Some((change, former)) = sheet.watched.change_at(line, &text) else {
            return;
        };

        let (range, with) = (
            bytes_of(&text, &change.is),
            former.slice(bytes_of(former, &change.was)),
        );

        sheet.document.replace(range, &with);
        self.count_again_in(self.focused());
    }

    fn keep(&self, keep: Keep) {
        if let Some(keeper) = &self.keeper {
            keeper.keep(keep);
        }
    }

    fn keep_the_language(&self, tab: TabId) {
        let Some(sheet) = self.sheets.get(&tab) else {
            return;
        };

        if sheet.path.is_some() {
            self.keep(Keep::Language {
                path: sheet.real.clone(),
                language: sheet.chosen,
            });
        }
    }

    fn choose_a_language(&mut self, language: Option<Language>) {
        let tab = self.focused();

        self.sheet_mut().chosen = language;
        self.colour_in(tab);
        self.keep_the_language(tab);
    }

    pub fn usual_indentation(&self) -> Indentation {
        indentation_by(self.choice)
    }

    fn indent_by(&mut self, indentation: Indentation) {
        let sheet = self.sheet_mut();

        sheet.document.indents_by(indentation);
        sheet.is_indented_by_hand = true;
        self.choose(|choice| {
            choice.tab_width = indentation.stop.columns() as u32;
            choice.uses_spaces = indentation.uses_spaces;
        });
    }

    fn end_lines(&mut self, ending: Ending) {
        let tab = self.focused();
        let sheet = self.sheet();

        if sheet.state != State::Ready || sheet.document.ending() == ending {
            return;
        }

        let text = sheet.document.text().clone();

        self.jobs.push(Job::Convert { tab, text, ending });
    }

    fn converted(
        &mut self,
        tab: TabId,
        (before, after): (Rope, Rope),
        ending: Ending,
        desk: &mut Desk<Message>,
    ) {
        let Some(sheet) = self.sheets.get_mut(&tab) else {
            return;
        };

        if !sheet.document.text().is_the_same_as(&before) {
            desk.say(words::endings_stayed());
            return;
        }

        sheet.document.ends_lines_anew(after, ending);
        self.count_again_in(tab);
    }

    fn count_again_in(&mut self, tab: TabId) {
        if tab == self.focused() && matches!(self.bar, Bar::Find { .. }) {
            let at = self.sheet().document.selection().range().start;

            self.seek(Sought::Tally { at });
        }
    }

    fn watch_what_is_open(&self) {
        let Some(watch) = &self.watch else {
            return;
        };
        let mut folders: Vec<PathBuf> = self
            .sheets
            .values()
            .filter_map(|sheet| Some([sheet.path.as_deref()?, &sheet.real]))
            .flatten()
            .filter_map(Path::parent)
            .map(Path::to_path_buf)
            .collect();

        folders.sort();
        folders.dedup();
        watch.look_at_soon(&folders);
    }

    fn look_again(&mut self, folder: &Path) {
        for (tab, sheet) in &self.sheets {
            let Some(path) = &sheet.path else {
                continue;
            };
            let lies_there = [path, &sheet.real]
                .iter()
                .any(|path| path.parent() == Some(folder));

            if lies_there && sheet.state == State::Ready && !sheet.is_saving {
                self.jobs.push(Job::Look {
                    tab: *tab,
                    path: path.clone(),
                    was: sheet.stamp,
                });
            }
        }
    }

    fn looked(&mut self, tab: TabId, was: Option<Stamp>, is: Option<Stamp>) {
        let Some(sheet) = self.sheets.get_mut(&tab) else {
            return;
        };

        if sheet.stamp != was || sheet.is_saving {
            return;
        }

        if is == sheet.stamp {
            if matches!(sheet.warning, Some(Warning::Changed(_) | Warning::Gone)) {
                sheet.warning = None;
            }
        } else if is.is_none() {
            sheet.is_gone_from_the_disk();
        } else {
            sheet.warning = Some(Warning::Changed(is));
            self.look_beside(tab);
        }
    }

    fn folder_to_choose_in(&self) -> Option<PathBuf> {
        let beside = self
            .sheet()
            .path
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_path_buf);

        beside.or_else(|| env::home_dir().map(|home| home.join("Documents")))
    }

    fn save(&mut self, tab: TabId) {
        let Some(sheet) = self.sheets.get_mut(&tab) else {
            return;
        };

        if sheet.state != State::Ready {
            return;
        }

        if sheet.is_saving {
            sheet.saves_again = true;
            return;
        }

        let Some(path) = sheet.path.clone() else {
            self.save_as(tab);
            return;
        };

        if !sheet.document.is_modified() && sheet.stamp.is_some() && !sheet.closes_once_saved {
            return;
        }

        let expected = Some(sheet.stamp);

        self.write(tab, path, expected);
    }

    fn write(&mut self, tab: TabId, path: PathBuf, expected: Option<Option<Stamp>>) {
        let Some(sheet) = self.sheets.get_mut(&tab) else {
            return;
        };

        sheet.is_saving = true;
        self.jobs.push(Job::Save {
            tab,
            path,
            text: sheet.document.text().clone(),
            format: Format {
                ending: sheet.document.ending(),
                ..sheet.format
            },
            expected,
        });
    }

    fn save_as(&mut self, tab: TabId) {
        let Some(sheet) = self.sheets.get_mut(&tab) else {
            return;
        };

        if self.is_choosing || sheet.state != State::Ready {
            sheet.closes_once_saved = false;
            return;
        }

        let name = match &sheet.path {
            Some(_) => sheet.name(),
            None => format!("{}.txt", sheet.name()),
        };

        self.is_choosing = true;
        self.being_named = Some(tab);
        self.jobs.push(Job::ChooseToSave {
            tab,
            folder: self.folder_to_choose_in(),
            name,
        });
    }

    fn saved(&mut self, tab: TabId, saved: Saved, desk: &mut Desk<Message>) {
        let Some(sheet) = self.sheets.get_mut(&tab) else {
            return;
        };

        sheet.is_saving = false;

        let saves_again = std::mem::take(&mut sheet.saves_again);

        match &*saved.outcome {
            Ok(stamp) => {
                let is_elsewhere = sheet.real != saved.real;

                sheet.path = Some(saved.path);
                sheet.real = saved.real;
                sheet.stamp = Some(*stamp);
                sheet.format.ending = saved.ending;
                sheet.warning = None;
                sheet.document.is_saved_as(&saved.text, saved.ending);
                sheet.watched.was_saved_as(saved.text);
                sheet.guess_the_language();

                let is_behind = sheet.document.is_modified();
                let closes = sheet.closes_once_saved;
                let is_to_be_kept = is_elsewhere && sheet.chosen.is_some();

                self.colour_in(tab);
                self.watch_what_is_open();
                self.keep_as_opened(tab);

                if is_to_be_kept {
                    self.keep_the_language(tab);
                }

                if is_behind && (saves_again || closes) {
                    self.save(tab);
                } else if closes {
                    self.drop_the_tab(tab, desk);
                }
            }

            Err(error) => {
                sheet.closes_once_saved = false;
                sheet.warning = Some(match error {
                    Unwritten::Saving(Unsaved::Changed { .. }) => Warning::Overwrite,
                    Unwritten::Saving(error) => Warning::NotSaved(told(error)),
                    Unwritten::NoSuchLetter {
                        letter,
                        at,
                        encoding,
                    } => Warning::NoSuchLetter {
                        letter: *letter,
                        at: *at,
                        encoding: *encoding,
                    },
                });
                self.is_leaving = false;

                if sheet.is_in_conflict() {
                    self.look_beside(tab);
                }

                self.turn_to(tab);
            }
        }
    }

    fn close(&mut self, tab: TabId, desk: &mut Desk<Message>) {
        let Some(sheet) = self.sheets.get_mut(&tab) else {
            return;
        };

        if sheet.is_saving {
            sheet.closes_once_saved = true;
        } else if sheet.has_something_to_lose() {
            self.turn_to(tab);
            self.closing = Some(tab);
        } else {
            self.drop_the_tab(tab, desk);
        }
    }

    fn drop_the_tab(&mut self, tab: TabId, desk: &mut Desk<Message>) {
        if self.closing == Some(tab) {
            self.closing = None;
        }

        if self.tabs.open().len() == 1 {
            let is_done_with_the_window = self.is_leaving || self.is_at_the_start();

            self.begin_anew(tab);

            if is_done_with_the_window {
                desk.close();
            }

            return;
        }

        self.tabs.close(tab);
        self.sheets.remove(&tab);
        self.watch_what_is_open();

        if self.is_leaving {
            self.leave(desk);
        }
    }

    fn begin_anew(&mut self, tab: TabId) {
        self.sheets
            .insert(tab, Sheet::empty(1, self.usual_indentation()));
        self.awaits_a_text = true;
        self.bar = Bar::None;
        self.own.come_to_the_front();
        self.watch_what_is_open();
        self.recall();
    }

    fn begins_a_text_with(&self, input: Input<'_>) -> Option<String> {
        let takes_a_text = self.is_at_the_start() && !self.own.is_in_front() && !self.is_raised;
        let typed = match input {
            Input::Key(event) if is_for_writing(event) => &event.text,
            Input::Text(text) => text,
            _ => return None,
        };
        let letters: String = typed
            .chars()
            .filter(|letter| !letter.is_control())
            .collect();

        (takes_a_text && !letters.trim().is_empty()).then_some(letters)
    }

    fn leave(&mut self, desk: &mut Desk<Message>) {
        self.is_leaving = true;

        let waits = self.tabs.open().iter().map(|tab| tab.id).find(|tab| {
            self.sheets
                .get(tab)
                .is_some_and(|sheet| sheet.is_saving || sheet.has_something_to_lose())
        });

        match waits {
            Some(tab) => self.close(tab, desk),
            None => desk.close(),
        }
    }

    fn seek(&mut self, sought: Sought) {
        let Some(needle) = self.sought() else {
            self.finding.tally = None;
            self.finding.edges = None;
            return;
        };
        let tab = self.focused();
        let text = self.sheet().document.text().clone();

        self.finding.asked += 1;
        self.finding.within = text.clone();
        self.jobs.push(Job::Seek(Request {
            number: self.finding.asked,
            tab,
            text,
            needle,
            sought,
        }));
    }

    fn seek_from_here(&mut self) {
        let from = self.sheet().document.selection().range().start;

        self.seek(Sought::Next { from });
    }

    fn seek_on(&mut self, is_backwards: bool) {
        let chosen = self.sheet().document.selection().range();

        self.seek(if is_backwards {
            Sought::Previous {
                before: chosen.start,
            }
        } else {
            Sought::Next { from: chosen.end }
        });
    }

    fn found(&mut self, tab: TabId, number: u64, answer: Answer, desk: &mut Desk<Message>) {
        if number != self.finding.asked || tab != self.focused() {
            return;
        }

        let within = self.finding.within.clone();
        let document = &mut self.sheet_mut().document;

        let is_as_it_was = document.text().is_the_same_as(&within);

        match answer {
            Answer::Found {
                range,
                tally,
                edges,
            } if is_as_it_was => {
                if let Some(range) = range {
                    document.show(&range);
                }

                self.finding.tally = Some(tally);
                self.finding.edges = Some(edges);
            }

            Answer::Replaced {
                before,
                after,
                count,
            } if document.text().is_the_same_as(&before) => {
                if count > 0 {
                    document.replace_all_by(after);
                }

                self.finding.tally = None;
                self.finding.edges = None;
                desk.say(match count {
                    0 => words::nothing_was_found().to_owned(),
                    count => words::replaced(count),
                });
            }

            Answer::Found { .. } => {}

            Answer::Replaced { .. } => {
                desk.say(words::nothing_replaced());
            }
        }
    }

    fn find(&mut self, replaces: bool) {
        const LONGEST_TAKEN: usize = 200;

        let document = &self.sheet().document;
        let chosen = document.selection().range();

        if !chosen.is_empty() && chosen.len() <= LONGEST_TAKEN {
            let taken = document.text().slice(chosen);

            if !taken.contains(['\n', '\r']) {
                self.finding.sought = taken;
            }
        }

        self.finding.number += 1;
        self.finding.tally = None;
        self.finding.edges = None;
        self.bar = Bar::Find { replaces };
        self.seek_from_here();
    }

    fn replace_one(&mut self) {
        let Some(needle) = self.needle() else {
            return;
        };
        let with = self.finding.with.clone();
        let document = &mut self.sheet_mut().document;
        let chosen = document.selection().range();

        if needle.is_at(document.text(), chosen.clone()) {
            document.replace(chosen, &with);
        }

        self.seek_on(false);
    }

    fn go_there(&mut self, desk: &mut Desk<Message>) {
        let mut parts = self
            .typed_line
            .split([':', ','])
            .map(|part| part.trim().parse());

        let Some(Ok(line)) = parts.next() else {
            return;
        };
        let column = parts.next().and_then(Result::ok).unwrap_or(1);

        self.sheet_mut().document.go_to(line, column);
        desk.leave_the_leaf();
    }

    pub fn can_dismiss(&self) -> bool {
        self.change_at.is_some() || self.bar != Bar::None || self.sheet().warning.is_some()
    }

    fn dismiss(&mut self) {
        if self.change_at.take().is_some() {
            return;
        }

        if self.bar != Bar::None {
            self.bar = Bar::None;
        } else {
            self.sheet_mut().warning = None;
        }
    }

    fn do_not_close(&mut self) {
        self.closing = None;
        self.is_leaving = false;
    }

    fn choose(&mut self, change: impl FnOnce(&mut config::Editor)) {
        change(&mut self.choice);

        if self.choice != self.kept {
            let before = std::mem::replace(&mut self.kept, self.choice);

            self.echoes.sent(self.choice);
            self.keep(Keep::Settings {
                before,
                now: self.choice,
            });
        }
    }

    fn zoom(&mut self, steps: i32) {
        self.choose(|choice| {
            choice.zoom = choice
                .zoomed()
                .saturating_add_signed(steps.saturating_mul(ZOOM_STEP as i32))
                .clamp(config::Editor::SMALLEST, config::Editor::LARGEST);
        });
    }

    fn act(&mut self, action: Action) {
        let tab = self.focused();

        self.edit(tab, action);
    }

    fn edit(&mut self, tab: TabId, action: Action) {
        let Some(sheet) = self.sheets.get_mut(&tab) else {
            return;
        };

        if sheet.state != State::Ready {
            return;
        }

        let before = sheet.document.text().clone();

        self.change_at = None;
        sheet.document.apply(action);

        let has_changed = !sheet.document.text().is_the_same_as(&before);

        if has_changed {
            self.count_again_in(tab);
        }
    }

    fn copy(&mut self, desk: &mut Desk<Message>) -> bool {
        let snapshot = self.sheet().document.snapshot();
        let is_any = !snapshot.selection.is_empty();

        if is_any {
            desk.copy(snapshot.selected());
        }

        is_any
    }

    fn turned_to_another(&mut self) {
        self.finding.tally = None;
        self.finding.edges = None;
        self.finding.asked += 1;
        self.change_at = None;

        if self.closing.is_some_and(|tab| tab != self.focused()) {
            self.do_not_close();
        }
    }

    fn retitle(&mut self) {
        let is_at_the_start = self.is_at_the_start();

        for (tab, sheet) in &self.sheets {
            let name = if is_at_the_start {
                words::start().to_owned()
            } else {
                sheet.name()
            };

            if let Some(tab) = self.tabs.tab_mut(*tab) {
                tab.is_unsaved = sheet.has_something_to_lose();
                tab.works(sheet.state == State::Reading);

                if tab.title() != name {
                    tab.rename(&name);
                }
            }
        }
    }

    pub fn handle(&mut self, message: Message, desk: &mut Desk<Message>) {
        match message {
            Message::Edit(tab, action) => self.edit(tab, action),
            Message::Read(tab, read) => self.take(tab, &read, desk),
            Message::Saved(tab, saved) => self.saved(tab, saved, desk),
            Message::Looked { tab, was, is } => self.looked(tab, was, is),
            Message::Changed(folder) => self.look_again(&folder),
            Message::TakenBack(taken) => self.take_back(taken, desk),
            Message::Checked { tab, was, is, real } => self.checked(tab, was, is, real),

            Message::Drawn(icon, big_icon) => {
                self.icon = icon;
                self.big_icon = big_icon;
            }

            Message::Lately(lately) => {
                self.lately = lately;

                if std::mem::take(&mut self.offers_lately) {
                    desk.offer_as_a_submenu(view::menus::lately(&self.lately));
                }
            }

            Message::Pictured(pictures) => self.pictures.extend(pictures),

            Message::ShowLately => {
                self.offers_lately = self.recent_at.is_some();
                self.recall();

                if !self.offers_lately {
                    desk.offer_as_a_submenu(view::menus::lately(&self.lately));
                }
            }

            Message::OpenLately(path) => {
                self.open(path);
                self.turned_to_another();
            }

            Message::Own(asked) => self.own.update(asked, desk),
            Message::About => desk.show_the_about(),
            Message::Found(tab, number, answer) => self.found(tab, number, answer, desk),
            Message::NotKept(why) => desk.say(why),

            Message::ToOpen(paths) => {
                self.is_choosing = false;
                paths.into_iter().for_each(|path| self.open(path));
                self.turned_to_another();
            }

            Message::Dropped(paths) => {
                paths.into_iter().for_each(|path| self.open(path));
                self.turned_to_another();
            }

            Message::ToSaveAs(tab, path) => {
                self.is_choosing = false;
                self.being_named = None;

                match path {
                    Some(path) => self.write(tab, path, None),

                    None => {
                        if let Some(sheet) = self.sheets.get_mut(&tab) {
                            sheet.closes_once_saved = false;
                        }

                        self.is_leaving = false;
                    }
                }
            }

            Message::NotChosen(error) => {
                self.is_choosing = false;
                self.being_named = None;
                self.is_leaving = false;
                desk.say(words::no_file_chosen(vde_words::reason(&error)));
            }

            Message::New => {
                self.start_a_text();
                self.turned_to_another();
            }

            Message::Open => {
                if !self.is_choosing {
                    self.is_choosing = true;
                    self.jobs
                        .push(Job::ChooseToOpen(self.folder_to_choose_in()));
                }
            }

            Message::Save => self.save(self.focused()),
            Message::SaveAs => self.save_as(self.focused()),
            Message::CloseTheTab if self.own.is_in_front() => self.own.leave(),
            Message::CloseTheTab => self.close(self.focused(), desk),

            Message::NextTab => {
                self.own.turn(&mut self.tabs, Neighbour::Next);
                self.turned_to_another();
            }

            Message::PreviousTab => {
                self.own.turn(&mut self.tabs, Neighbour::Previous);
                self.turned_to_another();
            }

            Message::Find => self.find(false),
            Message::Replace => self.find(true),

            Message::Seek(sought) => {
                self.finding.sought = sought;
                self.seek_from_here();
            }

            Message::With(with) => self.finding.with = with,

            Message::MatchCase(matches_case) => {
                self.finding.matches_case = matches_case;
                self.seek_from_here();
            }

            Message::FindNext => self.seek_on(false),
            Message::FindPrevious => self.seek_on(true),
            Message::ReplaceOne => self.replace_one(),

            Message::ReplaceEverywhere => {
                let with = self.finding.with.clone();

                self.seek(Sought::Everywhere { with });
            }

            Message::GoTo => {
                if self.sheet().state == State::Ready && !self.is_at_the_start() {
                    desk.raise(view::GO_TO);
                }
            }

            Message::Line(typed) => self.typed_line = typed,
            Message::GoThere => self.go_there(desk),

            Message::Replaces(replaces) => {
                if matches!(self.bar, Bar::Find { .. }) {
                    self.bar = Bar::Find { replaces };
                }
            }

            Message::WholeWords(whole_words) => {
                self.finding.whole_words = whole_words;
                self.seek_from_here();
            }

            Message::Dismiss => self.dismiss(),
            Message::Wrap(wraps) => self.choose(|choice| choice.wraps = wraps),
            Message::Numbers(shown) => self.choose(|choice| choice.is_numbered = shown),
            Message::Zoom(steps) => self.zoom(steps),
            Message::UsualZoom => self.choose(|choice| choice.zoom = config::Editor::USUAL),
            Message::Undo => self.act(Action::Undo),
            Message::Redo => self.act(Action::Redo),
            Message::SelectAll => self.act(Action::SelectAll),

            Message::Paste => {
                self.awaits_a_text = false;
                desk.paste();
            }

            Message::Copy => {
                self.copy(desk);
            }

            Message::Cut => {
                if self.copy(desk) {
                    self.act(Action::Cut);
                }
            }

            Message::Reload => {
                let tab = self.focused();

                if let Some(path) = self.sheet().path.clone() {
                    self.read(tab, path);
                }
            }

            Message::KeepWhatIsHere => {
                let sheet = self.sheet_mut();

                if let Some(Warning::Changed(stamp)) = sheet.warning {
                    sheet.stamp = stamp;
                    sheet.document.is_unsaved();
                    sheet.watched.is_written_over_theirs();
                }

                sheet.warning = None;
            }

            Message::SaveOver => {
                let tab = self.focused();

                if let Some(path) = self.sheet().path.clone() {
                    self.sheet_mut().warning = None;
                    self.write(tab, path, None);
                }
            }

            Message::SaveAsUtf8 => {
                let sheet = self.sheet_mut();

                sheet.format.encoding = Encoding::Utf8 { has_a_mark: false };
                sheet.warning = None;
                self.save(self.focused());
            }

            Message::ShowTheLetter => {
                let sheet = self.sheet_mut();

                if let Some(Warning::NoSuchLetter { letter, at, .. }) = sheet.warning {
                    sheet.document.show(&(at..at + letter.len_utf8()));
                }
            }

            Message::ChooseEncoding(encoding) => {
                if let State::Asking { chosen, .. } = &mut self.sheet_mut().state {
                    *chosen = encoding;
                }
            }

            Message::OpenInTheChosen => self.open_in_the_chosen(),

            Message::SaveAndClose => {
                if let Some(tab) = self.closing.take()
                    && let Some(sheet) = self.sheets.get_mut(&tab)
                {
                    sheet.closes_once_saved = true;
                    self.save(tab);
                }
            }

            Message::CloseWithoutSaving => {
                if let Some(tab) = self.closing.take() {
                    self.drop_the_tab(tab, desk);
                }
            }

            Message::DoNotClose => self.do_not_close(),

            Message::Offer(submenu) => {
                desk.offer_as_a_submenu(view::menus::submenu(self, submenu));
            }

            Message::EncodeAs(encoding) => {
                let sheet = self.sheet_mut();

                if sheet.state == State::Ready && sheet.format.encoding != encoding {
                    sheet.format.encoding = encoding;
                    sheet.document.is_unsaved();
                }
            }

            Message::Choose(language) => self.choose_a_language(language),
            Message::Coloured => {}
            Message::ReadBeside(tab, read) => self.take_what_lies_beside(tab, &read),

            Message::Marked(tab) => {
                if let Some(sheet) = self.sheets.get_mut(&tab) {
                    sheet.watched.takes_what_was_found();
                }
            }

            Message::ShowChange(tab, line) => self.show_the_change(tab, line),
            Message::UndoTheChange => self.undo_the_change(),

            Message::SortRecent(by) => {
                let (now, is_falling) = self.recent_by;

                self.recent_by = (by, if by == now { !is_falling } else { false });
            }

            Message::IndentBy(indentation) => self.indent_by(indentation),
            Message::EndLines(ending) => self.end_lines(ending),

            Message::Converted {
                tab,
                before,
                after,
                ending,
            } => self.converted(tab, (before, after), ending, desk),

            Message::CommentLines => self.act(Action::Comment),
            Message::DoubleTheLine => self.act(Action::Double),
            Message::MoveLines { is_up } => self.act(Action::MoveLines { is_up }),
        }

        self.compare_what_changed();
        self.retitle();
        self.keep_what_is_unsaved(desk);
    }

    pub fn pictures_to_ask_for(&mut self) -> Option<Job> {
        let unknown: Vec<PathBuf> = self
            .sheets
            .values()
            .map(Sheet::is_drawn_as)
            .filter(|path| !self.pictures.contains_key(*path))
            .map(Path::to_path_buf)
            .collect();

        self.pictures
            .extend(unknown.iter().map(|path| (path.clone(), None)));
        (!unknown.is_empty()).then_some(Job::Picture(unknown))
    }

    fn run_the_jobs(&mut self, desk: &Desk<Message>) {
        if cfg!(test) {
            return;
        }

        let pictures = self.pictures_to_ask_for();

        self.jobs.extend(pictures);

        for job in std::mem::take(&mut self.jobs) {
            match (job, &self.seeker, &self.comparer) {
                (Job::Seek(request), Some(seeker), _) => {
                    seeker.ask(request);
                }

                (Job::Compare(comparing), _, Some(comparer)) => {
                    comparer.ask(comparing);
                }

                (job, ..) => {
                    let post = desk.post();

                    thread::spawn(move || {
                        if let Some(message) = job.done(post.name_of_the_window()) {
                            post.send(message);
                        }
                    });
                }
            }
        }
    }
}

impl From<OwnAsked> for Message {
    fn from(asked: OwnAsked) -> Self {
        Self::Own(asked)
    }
}

impl From<Change> for Message {
    fn from(change: Change) -> Self {
        Self::Own(change.into())
    }
}

impl App for Editor {
    type Message = Message;

    fn is_found_where_it_was(&self) -> bool {
        true
    }

    fn title(&self) -> String {
        if self.is_at_the_start() || self.own.is_in_front() {
            return words::text_editor().to_owned();
        }

        let tab = self.tabs.focused();
        let mark = if tab.is_unsaved { "• " } else { "" };

        format!("{mark}{}", tab.title())
    }

    fn hides_the_tabs(&self) -> bool {
        self.is_at_the_start()
    }

    fn about(&self) -> Option<About> {
        Some(About {
            name: words::text_editor(),
            sentence: words::about_sentence(),
            picture: self.big_icon.clone(),
        })
    }

    fn settings_tab(&self) -> SettingsTab {
        self.own.tab()
    }

    fn opens_its_settings(&self) -> Option<Message> {
        (!self.own.is_in_front()).then_some(Message::Own(OwnAsked::Open))
    }

    fn title_buttons(&self) -> Vec<TitleButton<Message>> {
        if self.own.is_in_front() {
            return Vec::new();
        }

        let entries = view::menus::more(self);
        let more = TitleButton {
            menu: Some(Rc::new(move || entries.clone())),
            ..TitleButton::of(Icon::More, words::more())
        };

        if self.is_at_the_start() || self.sheet().state != State::Ready {
            return vec![more];
        }

        let button = |icon, name, letter, means| TitleButton {
            chord: Some(Chord::new(Modifiers::CONTROL, Key::Letter(letter))),
            means: Some(means),
            ..TitleButton::of(icon, name)
        };
        let save = self.sheet().has_something_to_lose().then(|| TitleButton {
            said: (!self.is_narrow).then_some(common::save()),
            tone: Tone::Plain,
            ..button(Icon::Save, common::save(), 's', Message::Save)
        });
        let find = button(Icon::Search, words::find(), 'f', Message::Find);

        save.into_iter().chain([find, more]).collect()
    }

    fn is_fitted(&mut self, width: f32, _: f32) -> bool {
        const NARROW: f32 = 720.0;
        const TIGHT: f32 = 860.0;

        let before = (self.is_narrow, self.is_tight);
        let of_the_usual = (self.own.share_of_the_text() as f32).max(1.0);

        self.is_narrow = width < NARROW * of_the_usual;
        self.is_tight = width < TIGHT * of_the_usual;
        before != (self.is_narrow, self.is_tight)
    }

    fn page(&self) -> String {
        if self.own.is_in_front() {
            return "settings".to_owned();
        }

        format!("{:?}", self.focused())
    }

    fn size(&self) -> Size {
        Size {
            width: 900,
            height: 660,
        }
    }

    fn least_size(&self) -> Size {
        Size {
            width: 600,
            height: 260,
        }
    }

    fn icon(&self) -> Option<Picture> {
        self.icon.clone()
    }

    fn begin(&mut self, desk: &mut Desk<Message>) {
        const SIDE: u32 = 32;
        const BIG_SIDE: u32 = 96;

        let (changed, found, failed, drawn) = (desk.post(), desk.post(), desk.post(), desk.post());
        let compared = desk.post();

        self.post = Some(desk.post());
        self.watch = Watch::new(move |folder| changed.send(Message::Changed(folder)));
        self.seeker = Some(Seeker::started(move |tab, number, answer| {
            found.send(Message::Found(tab, number, answer));
        }));
        self.comparer = Some(Comparer::started(move |tab| {
            compared.send(Message::Marked(tab));
        }));
        self.keeper = Some(Keeper::started(
            self.remembered_at.clone(),
            self.recent_at.clone(),
            None,
            move |why| {
                failed.send(Message::NotKept(why));
            },
        ));

        thread::spawn(move || {
            let settings = Settings::load().unwrap_or_default();
            let dress = Dress {
                theme: settings.icons.theme.clone(),
                folders: None,
                is_on_dark: settings.appearance == Appearance::Dark,
                accent: Some(settings.accent_on_dark()),
            };

            drawn.send(Message::Drawn(
                vde_programs::icon_of(own_icons::EDITOR, &dress, SIDE),
                vde_programs::icon_of(own_icons::EDITOR, &dress, BIG_SIDE),
            ))
        });

        let waits_for_what_was_kept = self.keeps_with_the_others(desk);

        if let Some(moved) = self.arriving.take() {
            self.takes_in(moved, 0, desk);
        }

        if !waits_for_what_was_kept {
            for path in std::mem::take(&mut self.opening) {
                self.open(path);
            }
        }

        self.recall();

        self.retitle();
        self.run_the_jobs(desk);
    }

    fn settled(&mut self, settings: &Settings, _: &mut Desk<Message>) {
        self.own.settled(settings);

        let is_older = self
            .echoes
            .is_older_than_what_was_said_last(&settings.editor);

        if is_older || settings.editor == self.kept {
            return;
        }

        self.choice = settings.editor;
        self.kept = settings.editor;

        let usual = self.usual_indentation();

        for sheet in self.sheets.values_mut() {
            if !sheet.is_indented_by_hand {
                let shown = Indentation::shown_by(sheet.document.text(), usual);

                sheet.document.indents_by(shown);
            }
        }
    }

    fn view(&self) -> Element<Message> {
        view::of(self)
    }

    fn dialog(&self) -> Option<Dialog<Message>> {
        view::asks_to_save(self)
    }

    fn leaf(&self, name: &str) -> Option<Leaf<Message>> {
        self.own.leaf(name).or_else(|| view::leaf(self, name))
    }

    fn is_a_list(&self, _: &str) -> bool {
        true
    }

    fn leaf_turned(&mut self, name: &'static str, is_open: bool, _: &mut Desk<Message>) {
        self.is_raised = is_open;
        self.own.leaf_turned();

        if name == view::GO_TO && is_open {
            self.typed_line.clear();
            self.finding.number += 1;
        }
    }

    fn hears(
        &mut self,
        input: Input<'_>,
        _: Rect,
        _: &Measure,
        desk: &mut Desk<Message>,
    ) -> Heeded {
        let Some(letters) = self.begins_a_text_with(input) else {
            return Heeded::Not;
        };

        self.awaits_a_text = false;
        self.update(Message::Edit(self.focused(), Action::Type(letters)), desk);
        Heeded::Anew
    }

    fn update(&mut self, message: Message, desk: &mut Desk<Message>) {
        self.handle(message, desk);
        self.run_the_jobs(desk);
    }

    fn pasted(&mut self, files: vde_toolkit::wayland::Files, desk: &mut Desk<Message>) {
        self.update(Message::Dropped(files.paths), desk);
    }

    fn asked_to_close(&mut self, desk: &mut Desk<Message>) {
        self.leave(desk);
        self.retitle();
        self.keep_what_is_unsaved(desk);
        self.run_the_jobs(desk);
    }

    fn commands(&self) -> Vec<Command<Message>> {
        let control = |key| Chord::new(Modifiers::CONTROL, key);
        let both = |key| Chord::new(Modifiers::CONTROL | Modifiers::SHIFT, key);
        let letter = Key::Letter;
        let new = Command::new;
        let choice = self.choice;

        let mut commands = vec![
            new(Icon::Plus, words::new_text(), Message::New).on(control(letter('n'))),
            new(Icon::Open, words::open_a_file(), Message::Open).on(control(letter('o'))),
            new(Icon::Check, common::save(), Message::Save).on(control(letter('s'))),
            new(
                Icon::Page,
                words::save_under_another_name(),
                Message::SaveAs,
            )
            .on(both(letter('s'))),
            new(Icon::Close, words::close_the_tab(), Message::CloseTheTab).on(control(letter('w'))),
            new(Icon::Arrow, words::next_tab(), Message::NextTab).on(control(Key::PageDown)),
            new(Icon::Left, words::previous_tab(), Message::PreviousTab).on(control(Key::PageUp)),
            new(Icon::Search, words::find(), Message::Find).on(control(letter('f'))),
            new(Icon::Pencil, words::find_and_replace(), Message::Replace).on(control(letter('h'))),
            new(Icon::Down, words::find_the_next(), Message::FindNext).on(control(letter('g'))),
            new(
                Icon::Up,
                words::find_the_one_before(),
                Message::FindPrevious,
            )
            .on(both(letter('g'))),
            new(Icon::Rows, words::go_to_a_line(), Message::GoTo).on(control(letter('l'))),
            new(Icon::Undo, common::undo(), Message::Undo).on(control(letter('z'))),
            new(Icon::Redo, common::redo(), Message::Redo).on(both(letter('z'))),
            new(Icon::Scissors, common::cut(), Message::Cut).on(control(letter('x'))),
            new(Icon::Copy, common::copy(), Message::Copy).on(control(letter('c'))),
            new(Icon::Paste, common::paste(), Message::Paste).on(control(letter('v'))),
            new(Icon::List, common::select_all(), Message::SelectAll).on(control(letter('a'))),
            new(
                Icon::Look,
                if choice.wraps {
                    words::do_not_wrap()
                } else {
                    words::wrap_long_lines()
                },
                Message::Wrap(!choice.wraps),
            )
            .on(Chord::new(Modifiers::ALT, letter('z'))),
            new(
                Icon::Rows,
                if choice.is_numbered {
                    words::hide_line_numbers()
                } else {
                    words::show_line_numbers()
                },
                Message::Numbers(!choice.is_numbered),
            ),
            new(Icon::Plus, words::larger_text(), Message::Zoom(1)).on(control(letter('+'))),
            new(Icon::Minus, words::smaller_text(), Message::Zoom(-1)).on(control(letter('-'))),
            new(Icon::Font, words::text_of_usual_size(), Message::UsualZoom)
                .on(control(letter('0'))),
            new(Icon::Code, words::comment_lines(), Message::CommentLines).on(control(letter('/'))),
            new(Icon::Copy, words::double_the_line(), Message::DoubleTheLine)
                .on(control(letter('d'))),
            new(
                Icon::Up,
                words::move_lines_up(),
                Message::MoveLines { is_up: true },
            )
            .on(Chord::new(Modifiers::ALT, Key::Up)),
            new(
                Icon::Down,
                words::move_lines_down(),
                Message::MoveLines { is_up: false },
            )
            .on(Chord::new(Modifiers::ALT, Key::Down)),
        ];

        if self.own.is_in_front() {
            commands.retain(|command| {
                matches!(
                    command.means,
                    Message::New
                        | Message::Open
                        | Message::CloseTheTab
                        | Message::NextTab
                        | Message::PreviousTab
                )
            });
        } else if self.is_at_the_start() {
            commands.retain(|command| {
                matches!(
                    command.means,
                    Message::New
                        | Message::Open
                        | Message::Paste
                        | Message::CloseTheTab
                        | Message::NextTab
                        | Message::PreviousTab
                        | Message::Wrap(_)
                        | Message::Numbers(_)
                        | Message::Zoom(_)
                        | Message::UsualZoom
                )
            });
        }

        commands.extend(self.own.commands());

        if self.can_dismiss() && !self.own.is_in_front() {
            commands.push(
                new(Icon::Close, words::close_the_bar(), Message::Dismiss)
                    .on(Chord::new(Modifiers::NONE, Key::Escape)),
            );
        }

        if matches!(self.sheet().state, State::Asking { .. }) {
            commands.push(
                new(Icon::Open, common::open(), Message::OpenInTheChosen)
                    .on(Chord::new(Modifiers::NONE, Key::Enter)),
            );
        }

        commands
    }

    fn tabs(&self) -> Option<&Tabs> {
        Some(&self.tabs)
    }

    fn sign_of_tab(&self, tab: TabId) -> Option<TabSign> {
        self.picture_of(self.sheets.get(&tab)?)
            .map(TabSign::Picture)
    }

    fn can_give_away(&self, tab: TabId) -> bool {
        self.may_move(tab)
    }

    fn tab_leaves(&mut self, tab: TabId, desk: &mut Desk<Message>) -> Option<Parcel> {
        self.gives_away(tab, desk).map(Parcel::of)
    }

    fn tab_arrives(&mut self, parcel: Parcel, place: usize, desk: &mut Desk<Message>) {
        match parcel.opened() {
            Some(moved) => self.takes_in(moved, place, desk),
            None => eprintln!("vde-editor: what arrived is not a tab of the editor"),
        }
    }

    fn glimpse_of(&self, tab: TabId) -> Vec<String> {
        self.sheets
            .get(&tab)
            .map(Sheet::glimpse)
            .unwrap_or_default()
    }

    fn tab_asked(&mut self, asked: TabAsked, desk: &mut Desk<Message>) {
        self.own.tab_asked(asked, desk);

        match asked {
            TabAsked::Open => self.handle(Message::New, desk),
            TabAsked::Close(tab) => self.close(tab, desk),
            TabAsked::Move(tab, place) => self.tabs.move_to(tab, place),

            TabAsked::Focus(tab) => {
                if self.tabs.focus(tab) {
                    self.turned_to_another();
                }
            }

            TabAsked::OpenTheSettings | TabAsked::LeaveTheSettings => {}
        }

        self.retitle();
        self.keep_what_is_unsaved(desk);
        self.run_the_jobs(desk);
    }
}

fn is_for_writing(event: &KeyEvent) -> bool {
    event.stroke != Stroke::Release
        && (event.modifiers.without_locks().bits() & !Modifiers::SHIFT.bits()) == 0
}

fn colouring_of(language: Language, post: Option<Post<Message>>) -> Option<Colouring> {
    (language != Language::Plain).then(|| {
        Colouring::new(language, move |colouring| {
            catch_up(colouring, post.clone());
        })
    })
}

fn catch_up(colouring: Colouring, post: Option<Post<Message>>) {
    let Some(post) = post else {
        return;
    };

    thread::spawn(move || {
        colouring.catch_up();
        post.send(Message::Coloured);
    });
}

fn indentation_by(choice: config::Editor) -> Indentation {
    Indentation {
        stop: TabStop::of(choice.tab_width),
        uses_spaces: choice.uses_spaces,
    }
}

fn tab_called(title: &str) -> Tab {
    let mut tab = Tab::of(Pane::new(String::new()));

    tab.rename(title);
    tab
}

fn told(error: &Unsaved) -> String {
    match std::error::Error::source(error) {
        Some(source) => format!("{error}: {source}"),
        None => error.to_string(),
    }
}

mod moving;
#[cfg(test)]
mod tests;
