use std::{
    collections::HashSet,
    ffi::OsStr,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

use parking_lot::Mutex;
use vde_core::{Chord, Key, KeyEvent, Modifiers, Picture, Secret, Size, Stroke};
use vde_packing::{Change, Format, Kind, Level, Listed, name_without_ending};
use vde_programs::{Dress, Openers, open, own_folder, own_icons};
use vde_toolkit::{
    About, App, Chosen, Command, Desk, Dialog, Element, Heeded, Input, Keys, Leaf, OwnAsked,
    OwnSettings, Pick, Setting, SettingsTab, Stay, TabAsked,
    config::Settings,
    is_leftward_now,
    sheet::{Body, Change as SheetChange, Group, Row as SheetRow},
    theme::Appearance,
    widgets::{Entry, Icon, Measure, Rect},
};
use vde_words::{common, sized};
use vde_work::{Asked, Bin, Choosing, Done, Rule, Sort as FileSort, Wanted, is_a_name, name_of};

use crate::{
    error::Failure,
    prefs::Prefs,
    tree::{ArchiveTree, SortBy, Tick},
    view, words,
    worker::{
        self, ArchiveMeta, Icons, PreviewContent, ScanOutcome, SourceProbe, WorkOutcome,
        WorkProgress,
    },
};

const ARCHIVE_MIMES: [&str; 17] = [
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
    UnpackSingleTo(PathBuf, PathBuf),
    UnpackEntriesTo(Vec<PathBuf>),
    Picked(Pick),
    ToggleTick(usize),
    ToggleExpand(usize),
    Sort(SortBy),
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
        let prefs = Prefs::load();
        let target_folder = default_folder();

        Self {
            stage: Stage::Empty,
            path: None,
            kind: None,
            archive_bytes: 0,
            target_folder,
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
            prefs,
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

    fn was_dragged_out(&self, paths: &[PathBuf]) -> bool {
        let folders = self.dragged_out.lock();

        paths
            .iter()
            .all(|path| folders.iter().any(|folder| path.starts_with(folder)))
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

    fn open_archive(&mut self, path: PathBuf, inside: bool, desk: &Desk<Message>) {
        if let Some(stop) = self.scan_stop.take() {
            stop.store(true, Ordering::Relaxed);
        }

        self.scan_id += 1;

        let target = path.parent().map_or_else(default_folder, Path::to_path_buf);

        self.path = Some(path.clone());
        self.kind = None;
        self.archive_bytes = 0;
        self.target_folder = target.clone();
        self.free_bytes = 0;
        self.close_preview();
        self.tree.clear();
        self.chosen = Chosen::default();
        self.search.clear();
        self.thumbs.clear();
        self.locked = None;
        self.done = None;
        self.fault = None;
        self.scanning = true;
        self.open_inside_requested = inside || self.prefs.open_inside;
        self.set_stage(if self.open_inside_requested {
            Stage::Inside
        } else {
            Stage::Card
        });

        let stop = Arc::new(AtomicBool::new(false));

        self.scan_stop = Some(Arc::clone(&stop));
        worker::scan_archive(self.scan_id, path, target, None, stop, desk.post());
    }

    fn rescan_with_password(&mut self, desk: &Desk<Message>) {
        let Some(path) = self.path.clone() else {
            return;
        };

        if let Some(stop) = self.scan_stop.take() {
            stop.store(true, Ordering::Relaxed);
        }

        self.scan_id += 1;
        self.tree.clear();
        self.chosen = Chosen::default();
        self.thumbs.clear();
        self.scanning = true;

        let password = self.active_password();
        let stop = Arc::new(AtomicBool::new(false));

        self.scan_stop = Some(Arc::clone(&stop));
        worker::scan_archive(
            self.scan_id,
            path,
            self.target_folder.clone(),
            password,
            stop,
            desk.post(),
        );
    }

    fn begin_new_archive(&mut self, sources: Vec<PathBuf>, desk: &Desk<Message>) {
        if sources.is_empty() {
            return;
        }

        let save_in = sources
            .first()
            .and_then(|path| path.parent())
            .map_or_else(default_folder, Path::to_path_buf);
        let default_name = match sources.as_slice() {
            [only] => {
                let name = only.file_name().unwrap_or_default();

                Path::new(name)
                    .file_stem()
                    .unwrap_or(name)
                    .to_string_lossy()
                    .into_owned()
            }

            _ => save_in
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| words::app_name().to_owned()),
        };

        self.new_archive = Some(NewArchiveState {
            sources: sources.clone(),
            name: default_name,
            format: Format::Zip,
            level: Level::Normal,
            save_in,
            password: Secret::default(),
            show_password: false,
            probe: SourceProbe::default(),
        });
        self.set_stage(Stage::NewArchive);
        worker::probe_sources(sources, desk.post());
    }

    fn start_unpack_work(
        &mut self,
        into: PathBuf,
        chosen: Option<HashSet<PathBuf>>,
        desk: &mut Desk<Message>,
    ) {
        let Some(archive) = self.path.clone() else {
            return;
        };

        if self.working.is_some() {
            return;
        }

        if let Some(locked) = &self.locked
            && locked.secret.is_empty()
        {
            return;
        }

        let needed = if chosen.is_some() {
            self.tree.chosen_summary().1
        } else {
            self.tree.summary.unpacked_bytes
        };

        if needed > 0 && self.free_bytes > 0 && needed > self.free_bytes {
            self.fault = Some(FaultKind::NoRoom {
                needed,
                free: self.free_bytes,
            });
            self.set_stage(Stage::Fault);
            return;
        }

        let number = worker::next_work_number();
        let stop = Arc::new(AtomicBool::new(false));
        let behind = Arc::new(AtomicBool::new(false));
        let stay = stay_of(desk);
        let return_stage = self.stage;
        let move_to_bin = (self.prefs.move_to_bin && chosen.is_none()).then(|| self.bin.clone());

        self.working = Some(WorkingState {
            number,
            title: words::unpacking_title(self.archive_stem()),
            progress: None,
            stop: Arc::clone(&stop),
            behind: Arc::clone(&behind),
            return_stage,
        });
        self.set_stage(Stage::Working);

        worker::start_unpack(
            number,
            archive,
            into,
            chosen,
            self.active_password(),
            move_to_bin,
            stop,
            behind,
            stay,
            desk.post(),
        );
    }

    fn start_pack_work(&mut self, desk: &mut Desk<Message>) {
        let Some(state) = self.new_archive.clone() else {
            return;
        };
        let trimmed = state.name.trim();

        if trimmed.is_empty() || trimmed.contains('/') || trimmed == "." || trimmed == ".." {
            return;
        }

        let file_name = format!("{trimmed}{}", state.format.ending());
        let password = (state.format.supports_password() && !state.password.is_empty())
            .then_some(state.password);
        let number = worker::next_work_number();
        let stop = Arc::new(AtomicBool::new(false));
        let behind = Arc::new(AtomicBool::new(false));
        let stay = stay_of(desk);

        self.working = Some(WorkingState {
            number,
            title: words::packing_title(trimmed),
            progress: None,
            stop: Arc::clone(&stop),
            behind: Arc::clone(&behind),
            return_stage: Stage::NewArchive,
        });
        self.set_stage(Stage::Working);

        worker::start_pack(
            number,
            state.sources,
            state.save_in,
            file_name,
            state.format,
            state.level,
            password,
            stop,
            behind,
            stay,
            desk.post(),
        );
    }

    fn start_edit_work(&mut self, changes: Vec<Change>, summary: String, desk: &mut Desk<Message>) {
        let Some(archive) = self.path.clone() else {
            return;
        };

        if !self.can_edit() || self.working.is_some() {
            return;
        }

        let number = worker::next_work_number();
        let stop = Arc::new(AtomicBool::new(false));
        let behind = Arc::new(AtomicBool::new(false));

        self.working = Some(WorkingState {
            number,
            title: words::editing_title(self.archive_stem()),
            progress: None,
            stop: Arc::clone(&stop),
            behind: Arc::clone(&behind),
            return_stage: Stage::Inside,
        });
        self.set_stage(Stage::Working);

        worker::start_edit(
            number,
            archive,
            changes,
            self.active_password(),
            summary,
            self.bin.clone(),
            stop,
            behind,
            stay_of(desk),
            desk.post(),
        );
    }

    fn current_drop_folder(&self) -> PathBuf {
        let Some(id) = self.focused_node_id() else {
            return PathBuf::new();
        };
        let node = &self.tree.nodes[id];

        if node.is_folder {
            node.path.clone()
        } else {
            node.path
                .parent()
                .map_or_else(PathBuf::new, Path::to_path_buf)
        }
    }

    fn handle_pick(&mut self, pick: Pick, desk: &mut Desk<Message>) {
        let count = self.tree.visible.len();

        match pick {
            Pick::Open(at) => {
                self.chosen.take(&Pick::Only(at), count);

                if let Some(row) = self.tree.visible.get(at) {
                    let node_id = row.node_id;
                    let is_folder = self.tree.nodes[node_id].is_folder;
                    let path = self.tree.nodes[node_id].path.clone();

                    if is_folder {
                        self.tree.toggle_expand(node_id, &self.search);
                    } else {
                        self.open_single_entry(path, desk);
                    }
                }
            }

            Pick::All => self.tree.tick_all_toggle(),
            Pick::Nothing => self.chosen.take(&Pick::Nothing, count),

            other => {
                self.chosen.take(&other, count);
            }
        }
    }

    fn open_single_entry(&self, entry: PathBuf, desk: &Desk<Message>) {
        let Some(archive) = self.path.clone() else {
            return;
        };

        worker::open_entry(archive, entry, self.active_password(), desk.post());
    }

    fn toggle_preview_for(&mut self, entry: PathBuf, desk: &Desk<Message>) {
        let is_shown = self
            .preview
            .as_ref()
            .is_some_and(|preview| preview.path == entry);

        self.close_preview();

        if is_shown {
            return;
        }

        let Some(archive) = self.path.clone() else {
            return;
        };

        self.preview_id += 1;

        let id = self.preview_id;

        self.preview = Some(PreviewState {
            id,
            name: name_of(&entry),
            path: entry.clone(),
            loading: true,
            content: PreviewContent::Unavailable,
        });

        let stop = Arc::new(AtomicBool::new(false));

        self.preview_stop = Some(Arc::clone(&stop));
        worker::load_preview(
            id,
            archive,
            entry,
            self.active_password(),
            stop,
            desk.post(),
        );
    }

    fn close_preview(&mut self) -> bool {
        if let Some(stop) = self.preview_stop.take() {
            stop.store(true, Ordering::Relaxed);
        }

        self.preview.take().is_some()
    }

    fn handle_key(&mut self, event: &KeyEvent, desk: &mut Desk<Message>) -> Heeded {
        if event.stroke == Stroke::Release {
            return Heeded::Not;
        }

        let ctrl = event.modifiers == Modifiers::CONTROL;
        let plain = event.modifiers.is_empty();
        let in_field = matches!(desk.who_has_the_keys(), Keys::Field(_));

        if self.dialog.is_some() {
            if plain && event.key == Key::Escape {
                self.dialog = None;
                return Heeded::Anew;
            }

            return Heeded::Not;
        }

        if self.own.is_in_front() {
            if plain && event.key == Key::Escape {
                self.own.leave();
                return Heeded::Anew;
            }

            return Heeded::Not;
        }

        if ctrl {
            match event.key {
                Key::Letter(',') => {
                    self.update(Message::Own(OwnAsked::Open), desk);
                    return Heeded::Anew;
                }

                Key::Letter('o') if self.working.is_none() => {
                    self.update(Message::OpenArchiveChooser, desk);
                    return Heeded::Anew;
                }

                Key::Letter('n') if self.working.is_none() => {
                    self.update(Message::StartNewArchiveChooser, desk);
                    return Heeded::Anew;
                }

                Key::Letter('l') if self.stage == Stage::Card && self.path.is_some() => {
                    self.update(Message::LookInside, desk);
                    return Heeded::Anew;
                }

                Key::Letter('f') if self.stage == Stage::Inside => {
                    desk.give_the_keys_to_a_field(view::SEARCH_KEY);
                    return Heeded::Anew;
                }

                Key::Letter('a') if self.stage == Stage::Inside && !in_field => {
                    self.tree.tick_all_toggle();
                    return Heeded::Anew;
                }

                Key::Letter('z') if !in_field => {
                    if self.last_undo.is_some()
                        || self
                            .done
                            .as_ref()
                            .is_some_and(|done| done.binned_archive.is_some())
                    {
                        self.update(Message::UndoLast, desk);
                        return Heeded::Anew;
                    }
                }

                Key::Letter(' ') if self.stage == Stage::Inside && !in_field => {
                    if let Some(id) = self.focused_node_id() {
                        self.tree.toggle_tick(id);
                        return Heeded::Anew;
                    }
                }

                Key::Enter => {
                    return self.trigger_main_action(desk);
                }

                _ => {}
            }
        }

        if plain {
            match event.key {
                Key::Escape => {
                    if self.stage == Stage::Working {
                        return Heeded::AsBefore;
                    }

                    if self.close_preview() {
                        return Heeded::Anew;
                    }

                    if self.stage == Stage::Inside && !self.search.is_empty() {
                        self.search.clear();
                        self.tree.rebuild_visible("");
                        return Heeded::Anew;
                    }

                    if self.stage == Stage::Inside {
                        self.set_stage(Stage::Card);
                        return Heeded::Anew;
                    }

                    if self.stage == Stage::Tested {
                        self.set_stage(if self.open_inside_requested {
                            Stage::Inside
                        } else {
                            Stage::Card
                        });
                        return Heeded::Anew;
                    }

                    desk.close();
                    return Heeded::Anew;
                }

                Key::Enter if !in_field => match self.stage {
                    Stage::Card => {
                        self.update(Message::UnpackAll, desk);
                        return Heeded::Anew;
                    }

                    Stage::Inside => {
                        if let Some(place) = self.chosen.stands_at() {
                            self.handle_pick(Pick::Open(place), desk);
                            return Heeded::Anew;
                        }
                    }

                    _ => {}
                },

                Key::Letter(' ') if self.stage == Stage::Inside && !in_field => {
                    if let Some(id) = self.focused_node_id() {
                        let node = &self.tree.nodes[id];

                        if !node.is_folder {
                            self.toggle_preview_for(node.path.clone(), desk);
                            return Heeded::Anew;
                        }
                    }
                }

                Key::Insert if self.stage == Stage::Inside && !in_field => {
                    if let Some(id) = self.focused_node_id() {
                        self.tree.toggle_tick(id);
                        return Heeded::Anew;
                    }
                }

                Key::Delete if self.stage == Stage::Inside && !in_field && self.can_edit() => {
                    let chosen = self.tree.chosen_paths();
                    let targets = if !chosen.is_empty() {
                        chosen
                    } else if let Some(id) = self.focused_node_id() {
                        vec![self.tree.nodes[id].path.clone()]
                    } else {
                        Vec::new()
                    };

                    if !targets.is_empty() {
                        self.update(Message::DeleteEntries(targets), desk);
                        return Heeded::Anew;
                    }
                }

                Key::Function(2) if self.stage == Stage::Inside && !in_field && self.can_edit() => {
                    if let Some(id) = self.focused_node_id() {
                        let path = self.tree.nodes[id].path.clone();

                        self.update(Message::StartRename(path), desk);
                        return Heeded::Anew;
                    }
                }

                Key::Left | Key::Right if self.stage == Stage::Inside && !in_field => {
                    let expand = if is_leftward_now() {
                        event.key == Key::Left
                    } else {
                        event.key == Key::Right
                    };

                    if let Some(id) = self.focused_node_id() {
                        if self.tree.nodes[id].is_folder {
                            if self.tree.set_expanded(id, expand, &self.search) {
                                return Heeded::Anew;
                            }
                        } else if !expand
                            && let Some(parent_id) = self.tree.nodes[id].parent
                            && let Some(place) = self
                                .tree
                                .visible
                                .iter()
                                .position(|row| row.node_id == parent_id)
                        {
                            self.chosen = Chosen::only(place);
                            return Heeded::Anew;
                        }
                    }
                }

                Key::Up | Key::Down | Key::Home | Key::End | Key::PageUp | Key::PageDown
                    if self.stage == Stage::Inside
                        && !in_field
                        && !self.tree.visible.is_empty() =>
                {
                    let count = self.tree.visible.len();
                    let current = self.chosen.stands_at().unwrap_or(0);

                    let next = match event.key {
                        Key::Up => current.saturating_sub(1),
                        Key::Down => (current + 1).min(count - 1),
                        Key::Home => 0,
                        Key::End => count - 1,
                        Key::PageUp => current.saturating_sub(12),
                        Key::PageDown => (current + 12).min(count - 1),
                        _ => current,
                    };

                    self.chosen = Chosen::only(next);
                    return Heeded::Anew;
                }

                _ => {}
            }
        }

        Heeded::Not
    }

    fn trigger_main_action(&mut self, desk: &mut Desk<Message>) -> Heeded {
        match self.stage {
            Stage::Card => {
                self.update(Message::UnpackAll, desk);
                Heeded::Anew
            }

            Stage::Inside => {
                let (chosen_count, _) = self.tree.chosen_summary();

                if chosen_count > 0 {
                    self.update(Message::UnpackChosen, desk);
                } else {
                    self.update(Message::UnpackAll, desk);
                }

                Heeded::Anew
            }

            Stage::NewArchive => {
                self.update(Message::ConfirmPack, desk);
                Heeded::Anew
            }

            Stage::Done => {
                if let Some(done) = &self.done {
                    let path = done.result_path.clone();

                    self.update(Message::ShowInFiles(path), desk);
                    return Heeded::Anew;
                }

                Heeded::Not
            }

            _ => Heeded::Not,
        }
    }

    fn open_folder_chooser(&self, current: PathBuf, for_new: bool, desk: &Desk<Message>) {
        let choosing = Choosing {
            title: words::choose_folder_title().to_owned(),
            accept: None,
            wanted: Wanted::Folders { several: false },
            folder: Some(current),
            parent: desk.post().name_of_the_window(),
            ..Choosing::default()
        };
        let post = desk.post();

        thread::spawn(move || {
            if let Ok(Some(chosen)) = choosing.put(&Asked::default())
                && let Some(folder) = chosen.paths.into_iter().next()
            {
                if for_new {
                    post.send(Message::NewFolderChosen(folder));
                } else {
                    let free = worker::free_space(&folder);

                    post.send(Message::TargetFolderChosen(folder, free));
                }
            }
        });
    }

    fn open_archive_file_chooser(&self, desk: &Desk<Message>) {
        let choosing = Choosing {
            title: words::choose_archive_title().to_owned(),
            accept: None,
            wanted: Wanted::Files { several: false },
            folder: Some(self.target_folder.clone()),
            sorts: vec![FileSort {
                name: words::filter_archives().to_owned(),
                rules: ARCHIVE_MIMES
                    .into_iter()
                    .map(|mime| Rule::OfAKind(mime.to_owned()))
                    .collect(),
            }],
            parent: desk.post().name_of_the_window(),
            ..Choosing::default()
        };
        let post = desk.post();

        thread::spawn(move || {
            if let Ok(Some(chosen)) = choosing.put(&Asked::default())
                && let Some(path) = chosen.paths.into_iter().next()
            {
                post.send(Message::ArchiveChosen(path));
            }
        });
    }

    fn open_files_chooser(&self, title: String, for_new_archive: bool, desk: &Desk<Message>) {
        let choosing = Choosing {
            title,
            accept: None,
            wanted: Wanted::Files { several: true },
            folder: Some(self.target_folder.clone()),
            parent: desk.post().name_of_the_window(),
            ..Choosing::default()
        };
        let post = desk.post();

        thread::spawn(move || {
            if let Ok(Some(chosen)) = choosing.put(&Asked::default())
                && !chosen.paths.is_empty()
            {
                if for_new_archive {
                    post.send(Message::NewArchiveSourcesChosen(chosen.paths));
                } else {
                    post.send(Message::FilesAdded(chosen.paths));
                }
            }
        });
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

        match launch {
            Launch::Empty => {
                self.stage = Stage::Empty;
            }

            Launch::Open { path, inside } => {
                self.open_archive(path, inside, desk);
            }

            Launch::Pack(sources) => {
                self.begin_new_archive(sources, desk);
            }

            #[cfg(test)]
            Launch::MadeUp => {}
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
        let Some(archive) = self.path.clone() else {
            return false;
        };
        let dragged_paths = match self.stage {
            Stage::Inside => {
                let Some(focused_id) = self.focused_node_id() else {
                    return false;
                };
                let focused = &self.tree.nodes[focused_id];

                if focused.tick == Tick::All {
                    self.tree.chosen_paths()
                } else {
                    vec![focused.path.clone()]
                }
            }

            _ => return false,
        };

        if dragged_paths.is_empty() {
            return false;
        }

        let password = self.active_password();
        let icon = self.icons.folder_small.clone();
        let dragged_out = Arc::clone(&self.dragged_out);
        let post = desk.post();

        desk.carry_files_later(
            move || {
                let unpacked = worker::next_item_folder()
                    .map_err(|source| Failure::written(&archive, source))
                    .and_then(|folder| {
                        dragged_out.lock().push(folder.clone());
                        worker::extract_into(&folder, &archive, &dragged_paths, password.as_ref())
                    });

                unpacked.unwrap_or_else(|failure| {
                    post.send(Message::Status(failure.to_string()));
                    Vec::new()
                })
            },
            icon,
        );
        true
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
            Message::IconsLoaded(icons) => {
                self.icons = *icons;
            }

            Message::ScanMeta(id, meta) if id == self.scan_id => {
                self.kind = Some(meta.kind);
                self.archive_bytes = meta.archive_bytes;
                self.free_bytes = meta.free_bytes;
            }

            Message::ScanBatch(id, batch) if id == self.scan_id => {
                let was_empty = self.tree.nodes.is_empty();

                self.tree.insert_batch(batch);

                if was_empty {
                    self.tree.expand_first_level();
                }

                if self.tree.is_worth_showing_anew() {
                    self.tree.rebuild_visible(&self.search);
                }
            }

            Message::ScanFinished(id, outcome) if id == self.scan_id => {
                self.scanning = false;
                self.scan_stop = None;

                match outcome {
                    ScanOutcome::Done { thumbs } => {
                        self.thumbs = thumbs;
                        self.tree.expand_first_level();
                        self.tree.rebuild_visible(&self.search);

                        if self.tree.summary.has_locked_entries && self.active_password().is_none()
                        {
                            self.locked = Some(LockedState {
                                names_hidden: false,
                                secret: Secret::default(),
                                show_password: false,
                                is_wrong: false,
                            });
                        } else if let Some(locked) = &mut self.locked {
                            locked.is_wrong = false;
                            locked.names_hidden = false;
                        }

                        if self.open_inside_requested
                            && !self
                                .locked
                                .as_ref()
                                .is_some_and(|locked| locked.names_hidden)
                        {
                            self.set_stage(Stage::Inside);
                        }
                    }

                    ScanOutcome::LockedNamesHidden => {
                        self.locked = Some(LockedState {
                            names_hidden: true,
                            secret: Secret::default(),
                            show_password: false,
                            is_wrong: false,
                        });
                        self.set_stage(Stage::Card);
                    }

                    ScanOutcome::WrongPassword => {
                        let locked = self.locked.get_or_insert_with(|| LockedState {
                            names_hidden: true,
                            secret: Secret::default(),
                            show_password: false,
                            is_wrong: true,
                        });

                        locked.is_wrong = true;
                        self.set_stage(Stage::Card);
                    }

                    ScanOutcome::Damaged => {
                        self.fault = Some(FaultKind::Damaged);
                        self.set_stage(Stage::Fault);
                    }

                    ScanOutcome::UnsafeNames => {
                        self.fault = Some(FaultKind::UnsafeNames);
                        self.set_stage(Stage::Fault);
                    }

                    ScanOutcome::Rar => {
                        self.fault = Some(FaultKind::Rar);
                        self.set_stage(Stage::Fault);
                    }

                    ScanOutcome::NotAnArchive => {
                        self.fault = Some(FaultKind::NotAnArchive);
                        self.set_stage(Stage::Fault);
                    }

                    ScanOutcome::UnknownMethod => {
                        self.fault = Some(FaultKind::UnknownMethod);
                        self.set_stage(Stage::Fault);
                    }

                    ScanOutcome::Failed(why) => {
                        self.fault = Some(FaultKind::Other(why));
                        self.set_stage(Stage::Fault);
                    }
                }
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

            Message::LookInside => {
                if let Some(locked) = &self.locked
                    && locked.names_hidden
                {
                    if locked.secret.is_empty() {
                        return;
                    }

                    self.open_inside_requested = true;
                    self.rescan_with_password(desk);
                    return;
                }

                self.set_stage(Stage::Inside);
            }

            Message::BackToCard => {
                self.close_preview();
                self.set_stage(Stage::Card);
            }

            Message::UnpackAll => {
                let into = self.target_folder.clone();

                self.start_unpack_work(into, None, desk);
            }

            Message::UnpackChosen => {
                let paths = self.tree.chosen_paths();

                if paths.is_empty() {
                    let into = self.target_folder.clone();

                    self.start_unpack_work(into, None, desk);
                } else {
                    let into = self.target_folder.clone();

                    self.start_unpack_work(into, Some(paths.into_iter().collect()), desk);
                }
            }

            Message::UnpackSingleTo(entry, into) => {
                let mut set = HashSet::new();

                set.insert(entry);
                self.start_unpack_work(into, Some(set), desk);
            }

            Message::UnpackEntriesTo(entries) => {
                let choosing = Choosing {
                    title: words::choose_folder_title().to_owned(),
                    accept: Some(words::unpack().to_owned()),
                    wanted: Wanted::Folders { several: false },
                    folder: Some(self.target_folder.clone()),
                    parent: desk.post().name_of_the_window(),
                    ..Choosing::default()
                };
                let post = desk.post();

                thread::spawn(move || {
                    if let Ok(Some(chosen)) = choosing.put(&Asked::default())
                        && let Some(folder) = chosen.paths.into_iter().next()
                        && let Some(first) = entries.into_iter().next()
                    {
                        post.send(Message::UnpackSingleTo(first, folder));
                    }
                });
            }

            Message::Picked(pick) => self.handle_pick(pick, desk),

            Message::ToggleTick(node_id) => {
                self.tree.toggle_tick(node_id);
            }

            Message::ToggleExpand(node_id) => {
                self.tree.toggle_expand(node_id, &self.search);
            }

            Message::Sort(by) => {
                self.tree.set_sort(by, &self.search);
            }

            Message::SearchTyped(text) => {
                self.search = text;
                self.tree.rebuild_visible(&self.search);
                self.chosen = Chosen::default();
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

            Message::ConfirmNewFolder => {
                if let Some(ActiveDialog::NewFolder(name)) = self.dialog.take() {
                    let trimmed = name.trim();

                    if can_be_a_name(trimmed) {
                        let folder = self.current_drop_folder().join(trimmed);

                        self.start_edit_work(
                            vec![Change::NewFolder(folder)],
                            words::status_folder_made().to_owned(),
                            desk,
                        );
                    }
                }
            }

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

            Message::ConfirmRename => {
                if let Some(ActiveDialog::Rename { from, name }) = self.dialog.take() {
                    let trimmed = name.trim();

                    if can_be_a_name(trimmed) {
                        let to = from
                            .parent()
                            .map_or_else(|| PathBuf::from(trimmed), |parent| parent.join(trimmed));

                        if to != from {
                            self.start_edit_work(
                                vec![Change::Rename { from, to }],
                                words::status_renamed().to_owned(),
                                desk,
                            );
                        }
                    }
                }
            }

            Message::DeleteEntries(paths) => {
                if !paths.is_empty() && self.can_edit() {
                    self.tree.untick_all();
                    self.start_edit_work(
                        vec![Change::Remove(paths)],
                        words::status_removed().to_owned(),
                        desk,
                    );
                }
            }

            Message::AddFiles => {
                if self.can_edit() {
                    self.open_files_chooser(words::choose_files_title().to_owned(), false, desk);
                }
            }

            Message::FilesAdded(sources) => {
                if !sources.is_empty() && self.can_edit() {
                    let into = self.current_drop_folder();

                    self.start_edit_work(
                        vec![Change::Add { sources, into }],
                        words::status_added().to_owned(),
                        desk,
                    );
                }
            }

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

            Message::DropOnInside(paths) => {
                if !paths.is_empty() && !self.was_dragged_out(&paths) && self.can_edit() {
                    let into = self.current_drop_folder();

                    self.start_edit_work(
                        vec![Change::Add {
                            sources: paths,
                            into,
                        }],
                        words::status_added().to_owned(),
                        desk,
                    );
                }
            }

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

            Message::TestArchive => {
                let Some(archive) = self.path.clone() else {
                    return;
                };

                if self.working.is_some() {
                    return;
                }

                let number = worker::next_work_number();
                let stop = Arc::new(AtomicBool::new(false));
                let behind = Arc::new(AtomicBool::new(false));

                self.working = Some(WorkingState {
                    number,
                    title: words::testing_title(self.archive_stem()),
                    progress: None,
                    stop: Arc::clone(&stop),
                    behind: Arc::clone(&behind),
                    return_stage: self.stage,
                });
                self.set_stage(Stage::Working);
                worker::start_test(
                    number,
                    archive,
                    self.active_password(),
                    stop,
                    behind,
                    stay_of(desk),
                    desk.post(),
                );
            }

            Message::WorkProgress(number, progress) => {
                if let Some(working) = &mut self.working
                    && working.number == number
                {
                    working.progress = Some(progress);
                }
            }

            Message::WorkFinished(number, outcome) => {
                let Some(working) = self.working.take_if(|working| working.number == number) else {
                    return;
                };

                self.dialog = None;

                match outcome {
                    WorkOutcome::Unpacked {
                        result_path,
                        into,
                        files,
                        left_out,
                        binned_archive,
                    } => {
                        let can_bin_archive = binned_archive.is_none() && self.path.is_some();

                        self.done = Some(DoneState {
                            is_unpack: true,
                            result_path,
                            into,
                            files,
                            size: 0,
                            left_out,
                            binned_archive,
                            can_bin_archive,
                        });
                        self.set_stage(Stage::Done);
                    }

                    WorkOutcome::Packed {
                        archive,
                        into,
                        size,
                        left_out,
                    } => {
                        self.new_archive = None;
                        self.done = Some(DoneState {
                            is_unpack: false,
                            result_path: archive,
                            into,
                            files: 0,
                            size,
                            left_out,
                            binned_archive: None,
                            can_bin_archive: false,
                        });
                        self.set_stage(Stage::Done);
                    }

                    WorkOutcome::Tested { files } => {
                        self.tested_files = files;
                        self.set_stage(Stage::Tested);
                    }

                    WorkOutcome::Edited {
                        archive,
                        undo,
                        summary,
                    } => {
                        let locked = self.locked.take();

                        self.last_undo = Some((undo, archive.clone()));
                        desk.say(summary);
                        self.open_archive(archive, true, desk);

                        if locked.is_some() {
                            self.locked = locked;
                            self.rescan_with_password(desk);
                        }
                    }

                    WorkOutcome::WrongPassword => {
                        let locked = self.locked.get_or_insert_with(|| LockedState {
                            names_hidden: false,
                            secret: Secret::default(),
                            show_password: false,
                            is_wrong: true,
                        });

                        locked.is_wrong = true;
                        self.set_stage(Stage::Card);
                    }

                    WorkOutcome::NeedsPassword => {
                        self.locked.get_or_insert_with(|| LockedState {
                            names_hidden: false,
                            secret: Secret::default(),
                            show_password: false,
                            is_wrong: false,
                        });
                        self.set_stage(Stage::Card);
                    }

                    WorkOutcome::NoRoom { needed, free } => {
                        self.fault = Some(FaultKind::NoRoom {
                            needed: needed.max(self.tree.summary.unpacked_bytes),
                            free,
                        });
                        self.set_stage(Stage::Fault);
                    }

                    WorkOutcome::Damaged => {
                        self.fault = Some(FaultKind::Damaged);
                        self.set_stage(Stage::Fault);
                    }

                    WorkOutcome::UnsafeNames => {
                        self.fault = Some(FaultKind::UnsafeNames);
                        self.set_stage(Stage::Fault);
                    }

                    WorkOutcome::NameTaken(name) => {
                        desk.say(words::status_name_taken(name));
                        self.set_stage(working.return_stage);
                    }

                    WorkOutcome::Stopped => {
                        self.set_stage(working.return_stage);
                    }

                    WorkOutcome::Failed(why) => {
                        self.fault = Some(FaultKind::Other(why));
                        self.set_stage(Stage::Fault);
                    }
                }
            }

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

            Message::ShowInFiles(path) => {
                thread::spawn(move || {
                    let target = if path.is_dir() {
                        path
                    } else {
                        path.parent().map_or(path.clone(), Path::to_path_buf)
                    };

                    if let Some(files) = vde_programs::own("vde-files") {
                        let _ = open(&files, &[target], &[]);
                    } else {
                        let openers = Openers::load();
                        let mimes = vde_programs::Mimes::load();

                        if let Some(program) = openers.of(vde_programs::FOLDER, &mimes).first() {
                            let _ = open(program, &[target], &[]);
                        }
                    }
                });
            }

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

            Message::ArchiveBinned(done) => {
                if let Some(state) = &mut self.done {
                    state.binned_archive = Some(done);
                    state.can_bin_archive = false;
                } else {
                    desk.say(words::status_binned());
                    self.path = None;
                    self.set_stage(Stage::Empty);
                }
            }

            Message::UndoLast => {
                if let Some(state) = &mut self.done
                    && let Some(done) = state.binned_archive.take()
                {
                    state.can_bin_archive = true;
                    worker::undo_bin(done, None, self.bin.clone(), desk.post());
                } else if let Some((done, archive)) = self.last_undo.take() {
                    worker::undo_bin(done, Some(archive), self.bin.clone(), desk.post());
                }
            }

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

pub fn can_be_a_name(name: &str) -> bool {
    is_a_name(OsStr::new(name)) && !name.contains('\\')
}

fn stay_of(desk: &mut Desk<Message>) -> Option<Arc<Stay>> {
    desk.door()
        .and_then(|door| door.stays_without_a_window())
        .map(Arc::new)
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

pub fn format_left(progress: &WorkProgress) -> Option<String> {
    const WAIT_BEFORE_ESTIMATE: Duration = Duration::from_secs(2);

    let elapsed = progress.started.elapsed();

    if elapsed < WAIT_BEFORE_ESTIMATE || progress.done == 0 || progress.whole <= progress.done {
        return None;
    }

    let remaining = elapsed.mul_f64((progress.whole - progress.done) as f64 / progress.done as f64);
    let secs = remaining.as_secs().max(1);

    Some(if secs < 2 {
        words::left_moment().to_owned()
    } else if secs < 90 {
        words::left_seconds(secs)
    } else {
        words::left_minutes(secs.div_ceil(60))
    })
}

pub fn default_folder() -> PathBuf {
    own_folder("XDG_DOWNLOAD_DIR", "Downloads")
        .filter(|path| path.is_dir())
        .or_else(std::env::home_dir)
        .unwrap_or_else(|| PathBuf::from("/"))
}

pub fn kind_summary_line(tree: &ArchiveTree) -> String {
    let summary = &tree.summary;
    let mut parts = Vec::new();

    if summary.photos > 0 {
        parts.push(words::kind_photos(summary.photos));
    }

    if summary.films > 0 {
        parts.push(words::kind_films(summary.films));
    }

    if summary.music > 0 {
        parts.push(words::kind_music(summary.music));
    }

    if summary.documents > 0 {
        parts.push(words::kind_documents(summary.documents));
    }

    if summary.other > 0 {
        parts.push(words::kind_other(summary.other));
    }

    parts.join(" · ")
}

pub fn card_facts_line(app: &ArchiveApp) -> String {
    if app.scanning {
        return words::facts_reading(app.tree.summary.file_count);
    }

    let kind = app.kind.map_or("ZIP", worker::kind_name);

    if let Some(locked) = &app.locked
        && locked.names_hidden
    {
        return words::facts_locked(kind, sized(app.archive_bytes));
    }

    let files = app.tree.summary.file_count;
    let unpacked = app.tree.summary.unpacked_bytes;

    if app.archive_bytes > 0 {
        words::facts_packed_unpacked(files, sized(app.archive_bytes), sized(unpacked))
    } else {
        words::facts_unpacked(files, sized(unpacked))
    }
}

pub fn inside_facts_line(app: &ArchiveApp) -> String {
    if app.scanning {
        return words::facts_reading(app.tree.summary.file_count);
    }

    let files = app.tree.summary.file_count;
    let packed = app.archive_bytes;
    let unpacked = app.tree.summary.unpacked_bytes;

    if packed > 0 && unpacked > packed {
        let saved = ((unpacked - packed) * 100) / unpacked;

        if saved > 0 {
            return words::facts_saved(files, sized(packed), saved, sized(unpacked));
        }
    }

    if packed > 0 {
        words::facts_packed_unpacked(files, sized(packed), sized(unpacked))
    } else {
        words::facts_unpacked(files, sized(unpacked))
    }
}
