mod arranging;
mod browsing;
mod changing;
mod choosing;
mod keys;
mod making;
mod opening;
mod working;

use std::{
    collections::HashSet,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

use parking_lot::Mutex;
use vde_core::{Chord, Key, Modifiers, Picture, Secret, Size};
use vde_packing::{Format, Kind, Level, Listed, name_without_ending};
use vde_programs::{Dress, own_icons};
use vde_toolkit::{
    About, App, Chosen, Command, Desk, Dialog, Element, Heeded, Input, Leaf, OwnAsked, OwnSettings,
    Pick, Setting, SettingsTab, TabAsked,
    config::Settings,
    sheet::{Body, Change as SheetChange, Group, Row as SheetRow},
    theme::Appearance,
    widgets::{Entry, Icon, Measure, Rect},
};
use vde_words::common;
use vde_work::{Bin, Done, name_of};

pub use self::changing::can_be_a_name;
use crate::{
    error::Failure,
    prefs::{AtTheStart, Prefs},
    tree::{ArchiveTree, SortBy, VisibleRow},
    view, words,
    worker::{
        self, ArchiveMeta, Icons, PreviewContent, ScanOutcome, SourceProbe, WorkOutcome,
        WorkProgress,
    },
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Launch {
    Empty,
    Open {
        path: PathBuf,
        inside: bool,
    },
    Pack(Vec<PathBuf>),
    #[cfg(test)]
    MadeUp,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stage {
    #[default]
    Empty,
    Card,
    Inside,
    NewArchive,
    Working,
    Done,
    Tested,
    Fault,
}

#[derive(Clone, Debug)]
pub enum FaultKind {
    Damaged,
    UnsafeNames,
    NoRoom { needed: u64, free: u64 },
    Rar,
    NotAnArchive,
    UnknownMethod,
    Other(Arc<Failure>),
}

#[derive(Clone, Debug, Default)]
pub struct LockedState {
    pub names_hidden: bool,
    pub secret: Secret,
    pub show_password: bool,
    pub is_wrong: bool,
}

#[derive(Clone, Debug)]
pub struct NewArchiveState {
    pub sources: Vec<PathBuf>,
    pub name: String,
    pub format: Format,
    pub level: Level,
    pub save_in: PathBuf,
    pub password: Secret,
    pub show_password: bool,
    pub probe: SourceProbe,
}

#[derive(Clone, Debug)]
pub struct WorkingState {
    pub number: u64,
    pub title: String,
    pub progress: Option<WorkProgress>,
    pub stop: Arc<AtomicBool>,
    pub behind: Arc<AtomicBool>,
    pub return_stage: Stage,
    pub needed: u64,
}

#[derive(Clone, Debug)]
pub struct Target {
    pub folder: PathBuf,
    pub free_bytes: u64,
}

#[derive(Clone, Debug)]
pub struct DoneState {
    pub is_unpack: bool,
    pub result_path: PathBuf,
    pub into: PathBuf,
    pub files: u64,
    pub size: u64,
    pub left_out: u64,
    pub binned_archive: Option<Vec<Done>>,
    pub can_bin_archive: bool,
}

#[derive(Clone, Debug)]
pub struct PreviewState {
    pub id: u64,
    pub path: PathBuf,
    pub name: String,
    pub loading: bool,
    pub content: PreviewContent,
}

#[derive(Clone, Debug)]
pub enum ActiveDialog {
    NewFolder(String),
    Rename { from: PathBuf, name: String },
    CloseWhileWorking,
}

#[derive(Clone, Debug)]
pub enum Message {
    ReadAtTheStart(AtTheStart),
    IconsLoaded(Box<Icons>),
    ScanMeta(u64, ArchiveMeta),
    ScanBatch(u64, Vec<Listed>),
    ScanFinished(u64, ScanOutcome),
    PasswordTyped(Secret),
    TogglePasswordVisible,
    ChooseTargetFolder,
    TargetFolderChosen(PathBuf, u64),
    ToggleMoveToBin,
    ToggleOpenInside(bool),
    LookInside,
    BackToCard,
    UnpackAll,
    UnpackChosen,
    UnpackSingle(PathBuf),
    UnpackSingleTo(PathBuf, Target),
    UnpackEntriesTo(Vec<PathBuf>),
    Picked(Pick),
    ToggleTick(usize),
    ToggleExpand(usize),
    Sort(SortBy),
    Arranged(u64, Vec<VisibleRow>),
    SearchTyped(String),
    OpenEntry(PathBuf),
    ShowPreview(PathBuf),
    PreviewLoaded(u64, PreviewContent),
    ClosePreview,
    CopyPath(PathBuf),
    StartNewFolder,
    NewFolderTyped(String),
    ConfirmNewFolder,
    StartRename(PathBuf),
    RenameTyped(String),
    ConfirmRename,
    DeleteEntries(Vec<PathBuf>),
    AddFiles,
    FilesAdded(Vec<PathBuf>),
    DropOnEmpty(Vec<PathBuf>),
    DropOnInside(Vec<PathBuf>),
    OpenArchiveChooser,
    ArchiveChosen(PathBuf),
    StartNewArchiveChooser,
    NewArchiveSourcesChosen(Vec<PathBuf>),
    SourcesProbed(SourceProbe),
    NewNameTyped(String),
    NewFormat(Format),
    NewLevel(Level),
    NewChooseFolder,
    NewFolderChosen(PathBuf),
    NewPasswordTyped(Secret),
    NewTogglePassword,
    ConfirmPack,
    CancelNewArchive,
    TestArchive,
    WorkProgress(u64, WorkProgress),
    WorkFinished(u64, WorkOutcome),
    StopWork,
    KeepGoingBehind,
    StopAndClose,
    CancelDialog,
    ShowInFiles(PathBuf),
    ShowArchiveInFolder,
    MoveArchiveToBin,
    ArchiveBinned(Vec<Done>),
    UndoLast,
    UndoFinished(Option<PathBuf>),
    NotUndone(Vec<Done>, Option<PathBuf>),
    CloseWindow,
    Status(String),
    Own(OwnAsked),
    Sheet(SheetChange),
}

pub struct ArchiveApp {
    pub stage: Stage,
    pub path: Option<PathBuf>,
    pub kind: Option<Kind>,
    pub archive_bytes: u64,
    pub target_folder: PathBuf,
    pub free_bytes: u64,
    pub tree: ArchiveTree,
    pub chosen: Chosen,
    pub search: String,
    pub scanning: bool,
    pub thumbs: Vec<(PathBuf, Picture)>,
    pub locked: Option<LockedState>,
    pub new_archive: Option<NewArchiveState>,
    pub working: Option<WorkingState>,
    pub done: Option<DoneState>,
    pub tested_files: u64,
    pub fault: Option<FaultKind>,
    pub preview: Option<PreviewState>,
    pub dialog: Option<ActiveDialog>,
    pub prefs: Prefs,
    pub own: OwnSettings,
    pub icons: Icons,
    pub app_icon: Option<Picture>,
    pub last_undo: Option<(Vec<Done>, PathBuf)>,
    pub bin: Bin,
    dragged_out: Arc<Mutex<Vec<PathBuf>>>,
    pub(crate) preview_stop: Option<Arc<AtomicBool>>,
    pub width: f32,
    pub height: f32,
    pub turn_from: (f32, f32),
    scan_id: u64,
    scan_stop: Option<Arc<AtomicBool>>,
    arranging_id: u64,
    arranging_stop: Option<Arc<AtomicBool>>,
    default_folder: PathBuf,
    preview_id: u64,
    open_inside_requested: bool,
    launch: Launch,
    dress: Dress,
}

impl From<OwnAsked> for Message {
    fn from(asked: OwnAsked) -> Self {
        Self::Own(asked)
    }
}

impl From<SheetChange> for Message {
    fn from(change: SheetChange) -> Self {
        Self::Sheet(change)
    }
}

impl Default for ArchiveApp {
    fn default() -> Self {
        Self::new(Launch::Empty)
    }
}

impl ArchiveApp {
    pub fn new(launch: Launch) -> Self {
        Self {
            stage: Stage::Empty,
            path: None,
            kind: None,
            archive_bytes: 0,
            target_folder: PathBuf::from("/"),
            free_bytes: 0,
            tree: ArchiveTree::new(),
            chosen: Chosen::default(),
            search: String::new(),
            scanning: false,
            thumbs: Vec::new(),
            locked: None,
            new_archive: None,
            working: None,
            done: None,
            tested_files: 0,
            fault: None,
            preview: None,
            dialog: None,
            prefs: Prefs::default(),
            own: OwnSettings::new(),
            icons: Icons::default(),
            app_icon: own_icons::drawn(own_icons::ARCHIVE, 32, None),
            last_undo: None,
            bin: Bin::of_the_person(),
            dragged_out: Arc::default(),
            preview_stop: None,
            width: 460.0,
            height: 450.0,
            turn_from: (0.0, 0.0),
            scan_id: 0,
            scan_stop: None,
            arranging_id: 0,
            arranging_stop: None,
            default_folder: PathBuf::from("/"),
            preview_id: 0,
            open_inside_requested: false,
            launch,
            dress: Dress::default(),
        }
    }

    pub fn archive_stem(&self) -> String {
        self.path.as_ref().map_or_else(
            || words::app_name().to_owned(),
            |path| {
                let name = path.file_name().unwrap_or_default();

                name_without_ending(name).to_string_lossy().into_owned()
            },
        )
    }

    pub fn archive_file_name(&self) -> String {
        self.path
            .as_ref()
            .map_or_else(|| words::app_name().to_owned(), |path| name_of(path))
    }

    pub fn target_display_name(&self) -> String {
        self.tree
            .summary
            .single_top_folder
            .clone()
            .or_else(|| self.tree.summary.single_top_file.clone())
            .unwrap_or_else(|| self.archive_stem())
    }

    pub fn can_edit(&self) -> bool {
        self.kind.is_some_and(Kind::can_edit) && !self.scanning
    }

    pub fn active_password(&self) -> Option<Secret> {
        self.locked
            .as_ref()
            .filter(|locked| !locked.secret.is_empty())
            .map(|locked| locked.secret.clone())
    }

    pub fn focused_node_id(&self) -> Option<usize> {
        let place = self.chosen.stands_at()?;

        self.tree.visible.get(place).map(|row| row.node_id)
    }

    pub fn stage_key(&self) -> String {
        let tag = match self.stage {
            Stage::Empty => "empty",
            Stage::Card => "card",
            Stage::Inside => "inside",
            Stage::NewArchive => "new",
            Stage::Working => "working",
            Stage::Done => "done",
            Stage::Tested => "tested",
            Stage::Fault => "fault",
        };
        let target = self
            .path
            .as_ref()
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_default();

        format!("{tag}:{target}")
    }

    fn set_stage(&mut self, next: Stage) {
        const DEEPER: f32 = 24.0;

        self.turn_from = if next == self.stage {
            (0.0, 0.0)
        } else {
            let delta = stage_depth(next) - stage_depth(self.stage);

            if delta > 0 {
                (DEEPER, 0.0)
            } else if delta < 0 {
                (-DEEPER, 0.0)
            } else {
                (0.0, 14.0)
            }
        };
        self.stage = next;
    }

    pub fn more_menu(&self) -> Vec<Vec<Entry<Message>>> {
        let entry = |icon, text: &str, means| Entry {
            icon,
            text: text.to_owned(),
            about: String::new(),
            chords: Vec::new(),
            marked: None,
            means,
        };
        let mut groups = Vec::new();

        if self.can_edit() {
            groups.push(vec![
                entry(Icon::Plus, words::menu_add_files(), Message::AddFiles),
                entry(
                    Icon::Folder,
                    words::menu_new_folder(),
                    Message::StartNewFolder,
                ),
            ]);
        }

        let mut actions = vec![
            entry(Icon::Shield, words::menu_test(), Message::TestArchive),
            entry(
                Icon::File,
                words::menu_new_archive(),
                Message::StartNewArchiveChooser,
            ),
        ];

        if self.stage == Stage::Inside {
            actions.push(entry(
                Icon::Back,
                words::back_to_card(),
                Message::BackToCard,
            ));
        }

        if self.path.is_some() {
            actions.push(entry(
                Icon::FolderOpen,
                words::menu_show_in_folder(),
                Message::ShowArchiveInFolder,
            ));
        }

        groups.push(actions);
        groups.push(vec![entry(
            Icon::Settings,
            common::settings(),
            Message::Own(OwnAsked::Open),
        )]);

        if self.path.is_some() {
            groups.push(vec![entry(
                Icon::Trash,
                words::move_to_bin(),
                Message::MoveArchiveToBin,
            )]);
        }

        groups
    }

    fn own_settings_view(&self) -> Element<Message> {
        let open_inside = self.prefs.open_inside;
        let move_to_bin = self.prefs.move_to_bin;

        self.own.view(words::app_name(), |rows| {
            let ask_row = SheetRow::of(
                words::settings_open_how(),
                words::settings_open_how_about(),
                Element::setting(
                    words::settings_open_how(),
                    words::settings_open_how_about(),
                    Setting::Choice {
                        options: vec![
                            (
                                words::settings_ask().to_owned(),
                                Message::ToggleOpenInside(false),
                            ),
                            (
                                words::settings_inside().to_owned(),
                                Message::ToggleOpenInside(true),
                            ),
                        ],
                        chosen: Some(usize::from(open_inside)),
                    },
                    None,
                ),
            );
            let bin_row = SheetRow::of(
                words::move_afterwards(),
                words::settings_bin_about(),
                Element::setting(
                    words::move_afterwards(),
                    words::settings_bin_about(),
                    Setting::Switch {
                        is_on: move_to_bin,
                        turned: Message::ToggleMoveToBin,
                    },
                    None,
                ),
            );

            rows.sheet.groups.push(Group {
                name: words::settings_group().to_owned(),
                body: Body::Rows(vec![ask_row, bin_row]),
            });
            rows.sheet.groups.push(Group {
                name: words::app_name().to_owned(),
                body: Body::Rows(vec![rows.font(), rows.text_size()]),
            });
        })
    }
}

impl App for ArchiveApp {
    type Message = Message;

    fn title(&self) -> String {
        match self.stage {
            Stage::Empty => words::app_name().to_owned(),
            Stage::NewArchive => words::new_archive().to_owned(),
            _ => self.archive_file_name(),
        }
    }

    fn icon(&self) -> Option<Picture> {
        self.app_icon.clone()
    }

    fn about(&self) -> Option<About> {
        Some(About {
            name: words::app_name(),
            sentence: words::app_about(),
            picture: own_icons::drawn(own_icons::ARCHIVE, 64, None),
        })
    }

    fn settings_tab(&self) -> SettingsTab {
        self.own.tab()
    }

    fn tab_asked(&mut self, asked: TabAsked, desk: &mut Desk<Self::Message>) {
        self.own.tab_asked(asked, desk);
    }

    fn leaf(&self, name: &str) -> Option<Leaf<Self::Message>> {
        self.own.leaf(name)
    }

    fn leaf_turned(&mut self, _name: &'static str, is_open: bool, _desk: &mut Desk<Self::Message>) {
        if !is_open {
            self.own.leaf_turned();
        }
    }

    fn commands(&self) -> Vec<Command<Self::Message>> {
        let mut all = vec![
            Command::new(
                Icon::FolderOpen,
                words::open_archive(),
                Message::OpenArchiveChooser,
            )
            .on(Chord::new(Modifiers::CONTROL, Key::Letter('o'))),
            Command::new(
                Icon::Plus,
                words::menu_new_archive(),
                Message::StartNewArchiveChooser,
            )
            .on(Chord::new(Modifiers::CONTROL, Key::Letter('n'))),
        ];

        if self.stage == Stage::Card && self.path.is_some() {
            all.push(
                Command::new(Icon::Eye, words::look_inside(), Message::LookInside)
                    .on(Chord::new(Modifiers::CONTROL, Key::Letter('l'))),
            );
        }

        if self.path.is_some() {
            all.push(Command::new(
                Icon::Shield,
                words::menu_test(),
                Message::TestArchive,
            ));
        }

        all.extend(self.own.commands());
        all
    }

    fn begin(&mut self, desk: &mut Desk<Self::Message>) {
        let launch = std::mem::replace(&mut self.launch, Launch::Empty);

        #[cfg(test)]
        if launch == Launch::MadeUp {
            return;
        }

        worker::load_icons(self.dress.clone(), desk.post());

        self.launch = launch;

        if let Some(read) = AtTheStart::read_apart(desk.post()) {
            self.starts(read, desk);
        }
    }

    fn settled(&mut self, settings: &Settings, desk: &mut Desk<Self::Message>) {
        let theme = settings.theme();
        let accent = Some(theme.accent);
        let dress = Dress {
            theme: settings.icons.theme.clone(),
            folders: None,
            is_on_dark: settings.appearance == Appearance::Dark,
            accent,
        };

        self.app_icon = own_icons::drawn(own_icons::ARCHIVE, 32, accent);
        self.own.settled(settings);

        if dress != self.dress {
            self.dress = dress.clone();
            worker::load_icons(dress, desk.post());
        }
    }

    fn size(&self) -> Size {
        if self.own.is_in_front() || self.stage == Stage::Inside {
            return Size {
                width: 760,
                height: 560,
            };
        }

        let height = match self.stage {
            Stage::Empty => 360,
            Stage::Working => 270,
            Stage::Done => 290,
            Stage::Tested => 180,
            Stage::Fault => 310,
            Stage::NewArchive => 470,
            Stage::Card | Stage::Inside => 460,
        };

        Size { width: 460, height }
    }

    fn is_fitted(&mut self, width: f32, height: f32) -> bool {
        self.width = width;
        self.height = height;
        false
    }

    fn asked_to_close(&mut self, desk: &mut Desk<Self::Message>) {
        if self.working.is_some() {
            self.dialog = Some(ActiveDialog::CloseWhileWorking);
            return;
        }

        desk.close();
    }

    fn carry_deferred(&mut self, desk: &mut Desk<Self::Message>) -> bool {
        self.drag_out(desk)
    }

    fn dialog(&self) -> Option<Dialog<Self::Message>> {
        let active = self.dialog.as_ref()?;

        match active {
            ActiveDialog::NewFolder(name) => Some(Dialog {
                title: words::dialog_new_folder().to_owned(),
                icon: Icon::Folder,
                view: view::new_folder_dialog(name),
                wide: 400.0,
                tall: 175.0,
                closed: Message::CancelDialog,
            }),

            ActiveDialog::Rename { name, .. } => Some(Dialog {
                title: words::dialog_rename().to_owned(),
                icon: Icon::Pencil,
                view: view::rename_dialog(name),
                wide: 400.0,
                tall: 175.0,
                closed: Message::CancelDialog,
            }),

            ActiveDialog::CloseWhileWorking => Some(Dialog {
                title: words::dialog_close_title().to_owned(),
                icon: Icon::Hourglass,
                view: view::close_while_working_dialog(),
                wide: 480.0,
                tall: 185.0,
                closed: Message::CancelDialog,
            }),
        }
    }

    fn hears(
        &mut self,
        input: Input<'_>,
        _whole: Rect,
        _measure: &Measure,
        desk: &mut Desk<Self::Message>,
    ) -> Heeded {
        match input {
            Input::Key(event) => self.handle_key(event, desk),
            _ => Heeded::Not,
        }
    }

    fn view(&self) -> Element<Self::Message> {
        if self.own.is_in_front() {
            return self.own_settings_view();
        }

        view::page(self)
    }

    fn update(&mut self, message: Self::Message, desk: &mut Desk<Self::Message>) {
        match message {
            Message::ReadAtTheStart(read) => self.starts(read, desk),

            Message::IconsLoaded(icons) => {
                self.icons = *icons;
            }

            Message::ScanMeta(id, meta) if id == self.scan_id => self.learnt_about(meta),

            Message::ScanBatch(id, batch) if id == self.scan_id => {
                self.more_was_listed(batch, desk)
            }

            Message::ScanFinished(id, outcome) if id == self.scan_id => {
                self.listing_finished(outcome, desk)
            }

            Message::ScanMeta(..) | Message::ScanBatch(..) | Message::ScanFinished(..) => {}

            Message::PasswordTyped(secret) => {
                if let Some(locked) = &mut self.locked {
                    locked.secret = secret;
                    locked.is_wrong = false;
                }
            }

            Message::TogglePasswordVisible => {
                if let Some(locked) = &mut self.locked {
                    locked.show_password = !locked.show_password;
                }
            }

            Message::ChooseTargetFolder => {
                self.open_folder_chooser(self.target_folder.clone(), false, desk);
            }

            Message::TargetFolderChosen(folder, free) => {
                self.target_folder = folder;
                self.free_bytes = free;

                if matches!(self.fault, Some(FaultKind::NoRoom { .. })) {
                    self.fault = None;
                    self.set_stage(Stage::Card);
                }
            }

            Message::ToggleMoveToBin => {
                self.prefs.move_to_bin = !self.prefs.move_to_bin;
                self.prefs.save_in_background();
            }

            Message::ToggleOpenInside(open_inside) => {
                self.prefs.open_inside = open_inside;
                self.prefs.save_in_background();
            }

            Message::LookInside => self.look_inside(desk),

            Message::BackToCard => {
                self.close_preview();
                self.set_stage(Stage::Card);
            }

            Message::UnpackAll => {
                self.start_unpack_work(self.usual_target(), None, desk);
            }

            Message::UnpackChosen => {
                let paths = self.tree.chosen_paths();

                if paths.is_empty() {
                    self.start_unpack_work(self.usual_target(), None, desk);
                } else {
                    self.start_unpack_work(
                        self.usual_target(),
                        Some(paths.into_iter().collect()),
                        desk,
                    );
                }
            }

            Message::UnpackSingle(entry) => {
                self.start_unpack_work(self.usual_target(), Some(HashSet::from([entry])), desk);
            }

            Message::UnpackSingleTo(entry, into) => {
                self.start_unpack_work(into, Some(HashSet::from([entry])), desk);
            }

            Message::UnpackEntriesTo(entries) => self.choose_where_to_unpack(entries, desk),

            Message::Picked(pick) => self.handle_pick(pick, desk),

            Message::ToggleTick(node_id) => {
                self.tree.toggle_tick(node_id);
            }

            Message::ToggleExpand(node_id) => {
                self.tree.toggle_expand(node_id);
                self.arrange(desk);
            }

            Message::Sort(by) => {
                self.tree.set_sort(by);
                self.arrange(desk);
            }

            Message::Arranged(id, rows) if id == self.arranging_id => self.are_arranged(rows),
            Message::Arranged(..) => {}

            Message::SearchTyped(text) => {
                self.search = text;
                self.chosen = Chosen::default();
                self.arrange(desk);
            }

            Message::OpenEntry(path) => self.open_single_entry(path, desk),

            Message::ShowPreview(path) => self.toggle_preview_for(path, desk),

            Message::PreviewLoaded(id, content) => {
                if let Some(preview) = &mut self.preview
                    && preview.id == id
                {
                    preview.loading = false;
                    preview.content = content;
                }
            }

            Message::ClosePreview => {
                self.close_preview();
            }

            Message::CopyPath(path) => {
                desk.copy(path.to_string_lossy().into_owned());
                desk.say(words::status_copied_path());
            }

            Message::StartNewFolder => {
                if self.can_edit() {
                    self.dialog = Some(ActiveDialog::NewFolder(String::new()));
                }
            }

            Message::NewFolderTyped(name) => {
                if let Some(ActiveDialog::NewFolder(current)) = &mut self.dialog {
                    *current = name;
                }
            }

            Message::ConfirmNewFolder => self.confirm_new_folder(desk),

            Message::StartRename(from) => {
                if self.can_edit() {
                    self.dialog = Some(ActiveDialog::Rename {
                        name: name_of(&from),
                        from,
                    });
                }
            }

            Message::RenameTyped(name) => {
                if let Some(ActiveDialog::Rename { name: current, .. }) = &mut self.dialog {
                    *current = name;
                }
            }

            Message::ConfirmRename => self.confirm_rename(desk),

            Message::DeleteEntries(paths) => self.delete(paths, desk),

            Message::AddFiles => {
                if self.can_edit() {
                    self.open_files_chooser(words::choose_files_title().to_owned(), false, desk);
                }
            }

            Message::FilesAdded(sources) => self.files_added(sources, desk),

            Message::DropOnEmpty(paths) => match <[PathBuf; 1]>::try_from(paths) {
                Ok([only]) => {
                    let post = desk.post();

                    thread::spawn(move || {
                        if Kind::of(&only).ok().flatten().is_some() {
                            post.send(Message::ArchiveChosen(only));
                        } else {
                            post.send(Message::NewArchiveSourcesChosen(vec![only]));
                        }
                    });
                }

                Err(paths) => self.begin_new_archive(paths, desk),
            },

            Message::DropOnInside(paths) => self.dropped_inside(paths, desk),

            Message::OpenArchiveChooser => self.open_archive_file_chooser(desk),

            Message::ArchiveChosen(path) => {
                self.open_archive(path, false, desk);
            }

            Message::StartNewArchiveChooser => {
                self.open_files_chooser(words::new_archive().to_owned(), true, desk);
            }

            Message::NewArchiveSourcesChosen(sources) => {
                self.begin_new_archive(sources, desk);
            }

            Message::SourcesProbed(probe) => {
                if let Some(state) = &mut self.new_archive {
                    state.probe = probe;
                }
            }

            Message::NewNameTyped(name) => {
                if let Some(state) = &mut self.new_archive {
                    state.name = name;
                }
            }

            Message::NewFormat(format) => {
                if let Some(state) = &mut self.new_archive {
                    state.format = format;
                }
            }

            Message::NewLevel(level) => {
                if let Some(state) = &mut self.new_archive {
                    state.level = level;
                }
            }

            Message::NewChooseFolder => {
                if let Some(state) = &self.new_archive {
                    self.open_folder_chooser(state.save_in.clone(), true, desk);
                }
            }

            Message::NewFolderChosen(folder) => {
                if let Some(state) = &mut self.new_archive {
                    state.save_in = folder;
                }
            }

            Message::NewPasswordTyped(secret) => {
                if let Some(state) = &mut self.new_archive {
                    state.password = secret;
                }
            }

            Message::NewTogglePassword => {
                if let Some(state) = &mut self.new_archive {
                    state.show_password = !state.show_password;
                }
            }

            Message::ConfirmPack => self.start_pack_work(desk),

            Message::CancelNewArchive => {
                self.new_archive = None;
                self.set_stage(if self.path.is_some() {
                    Stage::Card
                } else {
                    Stage::Empty
                });
            }

            Message::TestArchive => self.test_archive(desk),

            Message::WorkProgress(number, progress) => {
                if let Some(working) = &mut self.working
                    && working.number == number
                {
                    working.progress = Some(progress);
                }
            }

            Message::WorkFinished(number, outcome) => self.work_finished(number, outcome, desk),

            Message::StopWork => {
                if let Some(working) = &self.working {
                    working.stop.store(true, Ordering::Relaxed);
                }
            }

            Message::KeepGoingBehind => {
                self.dialog = None;

                if let Some(working) = &self.working {
                    working.behind.store(true, Ordering::Relaxed);
                }

                desk.close();
            }

            Message::StopAndClose => {
                self.dialog = None;

                if let Some(working) = &self.working {
                    working.stop.store(true, Ordering::Relaxed);
                }

                desk.close();
            }

            Message::CancelDialog => {
                self.dialog = None;
            }

            Message::ShowInFiles(path) => Self::show_in_files(path),

            Message::ShowArchiveInFolder => {
                if let Some(path) = self.path.clone() {
                    self.update(Message::ShowInFiles(path), desk);
                }
            }

            Message::MoveArchiveToBin => {
                if let Some(path) = self.path.clone() {
                    worker::bin_archive(path, self.bin.clone(), desk.post());
                }
            }

            Message::ArchiveBinned(done) => self.archive_binned(done, desk),

            Message::UndoLast => self.undo_last(desk),

            Message::NotUndone(done, reopen) => self.can_still_undo(done, reopen),

            Message::UndoFinished(reopen) => {
                desk.say(words::status_undone());

                if let Some(archive) = reopen {
                    self.open_archive(archive, true, desk);
                }
            }

            Message::CloseWindow => {
                desk.close();
            }

            Message::Status(text) => {
                desk.say(text);
            }

            Message::Own(asked) => self.own.update(asked, desk),
            Message::Sheet(change) => self.own.update(OwnAsked::Change(change), desk),
        }
    }
}

fn stage_depth(stage: Stage) -> i32 {
    match stage {
        Stage::Empty => 0,
        Stage::Card | Stage::NewArchive => 1,
        Stage::Inside | Stage::Fault => 2,
        Stage::Working => 3,
        Stage::Done | Stage::Tested => 4,
    }
}
