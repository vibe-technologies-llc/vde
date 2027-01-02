use std::{
    cell::RefCell,
    env,
    ffi::OsString,
    fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    process::{Command as ProcessCommand, Stdio},
    rc::Rc,
    thread,
    time::{Duration, Instant},
};

use rustix::process::geteuid;
use vde_core::{Chord, Key, Modifiers, Picture, Size};
use vde_programs::own_icons;
use vde_status::{Drive, Drives, OfADrive};
use vde_toolkit::{
    About, App, Command, Desk, Dialog, Element, Heeded, Input, Leaf, OwnAsked, OwnSettings,
    SettingsTab, Stepping, Stroke, TitleButton,
    config::Settings,
    sheet::Change,
    widgets::{Entry, Icon, Measure, Rect},
};
use vde_words::{common, numbers, sized};
use vde_work::{Asked, Bin, Choosing, Done, Going, Wanted, Work, name_of};

use crate::{
    count::{Node, Snapshot, Stop, count_in_background},
    error::{Error, Result},
    rings::{DisplayRow, Hit, RingGeometry, display_rows, share_percent},
    view, words,
};

pub const PLACES_LEAF: &str = "places";
pub const UNDO_LASTS: Duration = Duration::from_secs(8);
const DOUBLE_CLICK_MS: u64 = 400;

#[derive(Clone, Debug)]
pub enum Message {
    Nothing,
    Icons(Option<Picture>, Option<Picture>),
    Drives(OfADrive),
    Batch(u64, Box<Snapshot>),
    ScanFailed(u64, String),
    Scan(PathBuf),
    ChooseFolder,
    FolderChosen(Option<PathBuf>),
    Rescan,
    Stop,
    Back,
    Up,
    GoToDepth(usize),
    #[cfg(test)]
    Select(Option<usize>),
    ClickRow(usize),
    HoverRow(usize, bool),
    EnterRow(usize),
    GoInsideSelected,
    ShowRowInFiles(usize),
    ShowSelectedInFiles,
    BinRow(usize),
    BinSelected,
    Binned(std::result::Result<BinnedResult, String>),
    Undo,
    Undone(std::result::Result<String, String>),
    RingStroke(Stroke),
    ToggleUnreadable(bool),
    RowWritability(u64, Vec<OsString>, Option<usize>, bool),
    Own(OwnAsked),
    About,
}

#[derive(Clone, Debug)]
pub struct BinnedResult {
    pub name: String,
    pub parent_trail: Vec<OsString>,
    pub item_name: OsString,
    pub done: Vec<Done>,
}

#[derive(Clone, Debug)]
pub struct BinnedUndo {
    pub name: String,
    pub parent_trail: Vec<OsString>,
    pub node: Node,
    pub done: Vec<Done>,
    pub until: Option<Instant>,
}

pub struct SpaceApp {
    pub root: PathBuf,
    pub trail: Vec<OsString>,
    pub history: Vec<Vec<OsString>>,
    pub snapshot: Snapshot,
    pub selected: Option<usize>,
    pub hovered: Option<Hit>,
    pub hovered_row: Option<usize>,
    pub drives: Vec<Drive>,
    pub undo: Option<BinnedUndo>,
    pub shows_unreadable: bool,
    pub own: OwnSettings,
    pub width: f32,
    pub height: f32,
    pub text_share: f32,
    pub ring_cache: Rc<RefCell<Option<(Rect, RingGeometry)>>>,
    pub selected_can_bin: bool,
    home: PathBuf,
    is_imagined: bool,
    scan_id: u64,
    stop: Option<Stop>,
    drives_watcher: Option<Drives>,
    last_click: Option<(Instant, usize)>,
    icons: (Option<Picture>, Option<Picture>),
}

impl From<OwnAsked> for Message {
    fn from(asked: OwnAsked) -> Self {
        Self::Own(asked)
    }
}

impl From<Change> for Message {
    fn from(change: Change) -> Self {
        Self::Own(OwnAsked::Change(change))
    }
}

impl SpaceApp {
    pub fn new(root: PathBuf) -> Self {
        let home = env::home_dir().unwrap_or_else(|| PathBuf::from("/"));

        Self {
            snapshot: Snapshot {
                root_path: root.clone(),
                root: Node {
                    name: root
                        .file_name()
                        .map_or_else(|| root.as_os_str().to_owned(), ToOwned::to_owned),
                    shown: folder_label(&root, &home),
                    is_folder: true,
                    is_scanning: true,
                    ..Node::default()
                },
                ..Snapshot::default()
            },
            root,
            trail: Vec::new(),
            history: Vec::new(),
            selected: None,
            hovered: None,
            hovered_row: None,
            drives: Vec::new(),
            undo: None,
            shows_unreadable: false,
            own: OwnSettings::new(),
            width: 920.0,
            height: 600.0,
            text_share: 1.0,
            ring_cache: Rc::new(RefCell::new(None)),
            selected_can_bin: true,
            home,
            is_imagined: false,
            scan_id: 0,
            stop: None,
            drives_watcher: None,
            last_click: None,
            icons: (None, None),
        }
    }

    #[cfg(test)]
    pub fn imagined(root: PathBuf, home: PathBuf, snapshot: Snapshot) -> Self {
        Self {
            root,
            home,
            snapshot,
            is_imagined: true,
            ..Self::new(PathBuf::from("/"))
        }
    }

    pub fn home_path(&self) -> &Path {
        &self.home
    }

    pub fn is_counting(&self) -> bool {
        !self.snapshot.is_done && !self.snapshot.is_stopped
    }

    pub fn current_node(&self) -> &Node {
        self.snapshot.at(&self.trail).unwrap_or(&self.snapshot.root)
    }

    pub fn rows(&self) -> Vec<DisplayRow> {
        display_rows(self.current_node())
    }

    pub fn can_go_up(&self) -> bool {
        !self.trail.is_empty()
    }

    pub fn current_folder_name(&self) -> String {
        if let Some(last) = self.trail.last() {
            return last.to_string_lossy().into_owned();
        }

        folder_label(&self.root, &self.home)
    }

    pub fn root_icon(&self) -> Icon {
        if self.root == self.home {
            Icon::House
        } else if self.drive_holding_root().is_some() {
            Icon::Drive
        } else {
            Icon::Folder
        }
    }

    pub fn picker_label(&self) -> String {
        let name = folder_label(&self.root, &self.home);

        if self.snapshot.root.bytes > 0 {
            words::picker_label(name, sized(self.snapshot.root.bytes))
        } else {
            name
        }
    }

    pub fn breadcrumb_segments(&self) -> Vec<(String, usize)> {
        let mut segments = Vec::new();

        if let Some(drive) = self.drive_holding_root()
            && drive.at.as_deref() != Some(self.root.as_path())
        {
            segments.push((drive.called().to_owned(), 0));
        }

        segments.push((folder_label(&self.root, &self.home), 0));

        for (index, part) in self.trail.iter().enumerate() {
            segments.push((part.to_string_lossy().into_owned(), index + 1));
        }

        segments
    }

    pub fn center_subtitle(&self, current: &Node) -> String {
        if self.is_counting() {
            words::files_so_far(current.items)
        } else if let Some(space) = self.snapshot.space {
            words::free_space(sized(space.free))
        } else {
            common::items(current.items)
        }
    }

    pub fn effective_hovered(&self) -> Option<Hit> {
        self.hovered.or_else(|| self.hovered_row.map(Hit::Ring1))
    }

    pub fn inspected_caption(&self, rows: &[DisplayRow]) -> Option<String> {
        match self.hovered? {
            Hit::Ring1(index) => {
                let row = rows.get(index)?;
                let share = words::share_percent(numbers().whole(row.share));

                Some(words::inspect_item(&row.shown, share, sized(row.bytes)))
            }

            Hit::Ring2 { row, child } => {
                let parent_row = rows.get(row)?;
                let parent_name = parent_row.name.as_ref()?;
                let parent_node = self
                    .current_node()
                    .children
                    .iter()
                    .find(|entry| entry.is_folder && &entry.name == parent_name)?;
                let grand = parent_node.children.get(child)?;
                let share = share_percent(grand.bytes, self.current_node().bytes);
                let share_text = words::share_percent(numbers().whole(share));

                Some(words::inspect_item(
                    format!("{} / {}", parent_row.shown, grand.shown),
                    share_text,
                    sized(grand.bytes),
                ))
            }

            Hit::Center | Hit::Uncounted => None,
        }
    }

    pub fn ring_spoken(&self, current: &Node, rows: &[DisplayRow]) -> String {
        if let Some(index) = self.selected
            && let Some(row) = rows.get(index)
        {
            let share = words::share_percent(numbers().whole(row.share));

            return words::ring_spoken(&row.shown, share, sized(row.bytes));
        }

        words::finished_summary(current.items, sized(current.bytes))
    }

    pub fn can_bin_row(&self, index: usize) -> bool {
        let rows = self.rows();

        if rows.get(index).is_none_or(|row| row.name.is_none()) {
            return false;
        }

        if self.selected == Some(index) {
            return self.selected_can_bin;
        }

        true
    }

    fn drive_holding_root(&self) -> Option<&Drive> {
        self.drives
            .iter()
            .filter(|drive| {
                drive
                    .at
                    .as_deref()
                    .is_some_and(|mount| self.root.starts_with(mount))
            })
            .max_by_key(|drive| drive.at.as_ref().map_or(0, |path| path.as_os_str().len()))
    }

    fn start_scan(&mut self, root: PathBuf, desk: &Desk<Message>) {
        if let Some(previous) = self.stop.take() {
            previous.stop();
        }

        self.scan_id += 1;

        let scan_id = self.scan_id;

        self.root = root.clone();
        self.trail.clear();
        self.history.clear();
        self.selected = None;
        self.hovered = None;
        self.hovered_row = None;
        self.shows_unreadable = false;
        self.undo = None;
        self.snapshot = Snapshot {
            root_path: root.clone(),
            root: Node {
                name: root
                    .file_name()
                    .map_or_else(|| root.as_os_str().to_owned(), ToOwned::to_owned),
                shown: folder_label(&root, &self.home),
                is_folder: true,
                is_scanning: true,
                ..Node::default()
            },
            ..Snapshot::default()
        };

        if self.is_imagined {
            return;
        }

        let stop = Stop::new();
        let post = desk.post();

        self.stop = Some(stop.clone());

        if let Err(error) = count_in_background(root, stop, move |snapshot| {
            post.send(Message::Batch(scan_id, Box::new(snapshot)))
        }) {
            desk.post()
                .send(Message::ScanFailed(scan_id, error.to_string()));
        }
    }

    fn enter_row(&mut self, index: usize, desk: &Desk<Message>) {
        let rows = self.rows();
        let Some(row) = rows.get(index) else {
            return;
        };

        if !row.is_folder {
            return;
        }

        let Some(name) = row.name.clone() else {
            return;
        };

        self.history.push(self.trail.clone());
        self.trail.push(name);
        self.selected = None;
        self.hovered = None;
        self.hovered_row = None;
        self.select_default_if_any(desk);
    }

    fn select_default_if_any(&mut self, desk: &Desk<Message>) {
        let rows = self.rows();

        if rows.first().is_some_and(|row| row.name.is_some()) {
            self.set_selected(Some(0), desk);
        } else {
            self.set_selected(None, desk);
        }
    }

    fn set_selected(&mut self, selected: Option<usize>, desk: &Desk<Message>) {
        self.selected = selected;
        self.selected_can_bin = true;

        if self.is_imagined {
            return;
        }

        let Some(index) = selected else {
            return;
        };
        let Some(path) = self.path_of_row(index) else {
            self.selected_can_bin = false;
            return;
        };

        if self
            .drive_holding_root()
            .is_some_and(|drive| drive.is_read_only)
        {
            self.selected_can_bin = false;
            return;
        }

        let post = desk.post();
        let scan_id = self.scan_id;
        let trail = self.trail.clone();

        thread::spawn(move || {
            let writable = is_item_binnable(&path);

            post.send(Message::RowWritability(
                scan_id,
                trail,
                Some(index),
                writable,
            ));
        });
    }

    fn path_of_row(&self, index: usize) -> Option<PathBuf> {
        let rows = self.rows();
        let name = rows.get(index)?.name.as_ref()?;
        let mut path = self.snapshot.path_of(&self.trail);

        path.push(name);
        Some(path)
    }

    fn handle_ring_stroke(&mut self, stroke: Stroke, desk: &mut Desk<Message>) {
        let hit = {
            let cache = self.ring_cache.borrow();
            let Some((rect, geometry)) = cache.as_ref() else {
                return;
            };

            match stroke {
                Stroke::Over { across, down } | Stroke::Begins { across, down } => {
                    let x = rect.x + across * rect.width;
                    let y = rect.y + down * rect.height;

                    geometry.hit_test(x, y)
                }

                Stroke::Goes { .. } | Stroke::Ends => return,
            }
        };

        match stroke {
            Stroke::Over { .. } => {
                self.hovered = hit;
            }

            Stroke::Begins { .. } => match hit {
                Some(Hit::Center) => {
                    if self.can_go_up() {
                        self.go_up(desk);
                    }
                }

                Some(Hit::Ring1(index)) => {
                    let rows = self.rows();
                    let is_real = rows.get(index).is_some_and(|row| row.name.is_some());

                    if !is_real {
                        return;
                    }

                    if self.selected == Some(index)
                        && rows.get(index).is_some_and(|row| row.is_folder)
                    {
                        self.enter_row(index, desk);
                    } else {
                        self.set_selected(Some(index), desk);
                    }
                }

                Some(Hit::Ring2 { row, child }) => {
                    let parent_rows = self.rows();
                    let Some(parent_name) = parent_rows
                        .get(row)
                        .and_then(|entry| entry.is_folder.then(|| entry.name.clone()).flatten())
                    else {
                        return;
                    };

                    self.history.push(self.trail.clone());
                    self.trail.push(parent_name);
                    self.hovered = None;
                    self.hovered_row = None;

                    let child_rows = self.rows();

                    if child_rows
                        .get(child)
                        .is_some_and(|entry| entry.name.is_some())
                    {
                        self.set_selected(Some(child), desk);
                    } else {
                        self.select_default_if_any(desk);
                    }
                }

                Some(Hit::Uncounted) | None => {}
            },

            Stroke::Goes { .. } | Stroke::Ends => {}
        }
    }

    fn go_up(&mut self, desk: &Desk<Message>) {
        if let Some(previous_name) = self.trail.pop() {
            let mut old_trail = self.trail.clone();

            old_trail.push(previous_name.clone());
            self.history.push(old_trail);
            self.hovered = None;
            self.hovered_row = None;

            let rows = self.rows();
            let chosen = rows
                .iter()
                .position(|row| row.name.as_ref() == Some(&previous_name));

            self.set_selected(chosen, desk);
        }
    }

    fn go_back(&mut self, desk: &Desk<Message>) {
        if let Some(previous) = self.history.pop() {
            self.trail = previous;
            self.hovered = None;
            self.hovered_row = None;
            self.select_default_if_any(desk);
        }
    }

    fn move_selection(&mut self, step: isize, desk: &Desk<Message>) {
        let rows = self.rows();
        let selectable = rows.iter().filter(|row| row.name.is_some()).count();

        if selectable == 0 {
            self.set_selected(None, desk);
            return;
        }

        let next = match self.selected {
            Some(current) => (current as isize + step).clamp(0, selectable as isize - 1) as usize,
            None => 0,
        };

        self.set_selected(Some(next), desk);
    }

    fn bin_row(&mut self, index: usize, desk: &mut Desk<Message>) {
        let rows = self.rows();
        let Some(row) = rows.get(index) else {
            return;
        };
        let Some(item_name) = row.name.clone() else {
            return;
        };

        if !self.can_bin_row(index) {
            desk.say(words::cannot_bin_read_only());
            return;
        }

        let mut path = self.snapshot.path_of(&self.trail);

        path.push(&item_name);

        let display_name = row.shown.clone();
        let parent_trail = self.trail.clone();

        if self.is_imagined {
            if let Some(removed) = self.snapshot.root.remove_at(&parent_trail, &item_name) {
                self.undo = Some(BinnedUndo {
                    name: display_name,
                    parent_trail,
                    node: removed,
                    done: Vec::new(),
                    until: None,
                });
                self.fix_selection_after_removal(desk);
            }

            return;
        }

        let post = desk.post();

        thread::spawn(move || {
            let outcome = Work::Bin(vec![path]).done_by(&Bin::of_the_person(), &Going::new(|_| {}));

            if let Some(trouble) = outcome.failed.into_iter().next() {
                post.send(Message::Binned(Err(trouble.told)));
            } else {
                post.send(Message::Binned(Ok(BinnedResult {
                    name: display_name,
                    parent_trail,
                    item_name,
                    done: outcome.done,
                })));
            }
        });
    }

    fn undo_bin(&mut self, desk: &mut Desk<Message>) {
        let Some(undo) = self.undo.take() else {
            return;
        };

        if self.is_imagined {
            self.snapshot.root.insert_at(&undo.parent_trail, undo.node);
            desk.say(words::brought_back(&undo.name));
            return;
        }

        let post = desk.post();
        let name = undo.name.clone();
        let done = undo.done.clone();

        self.snapshot.root.insert_at(&undo.parent_trail, undo.node);

        thread::spawn(move || {
            let outcome = Work::Undo(done).done_by(&Bin::of_the_person(), &Going::new(|_| {}));

            if let Some(trouble) = outcome.failed.into_iter().next() {
                post.send(Message::Undone(Err(trouble.told)));
            } else {
                post.send(Message::Undone(Ok(name)));
            }
        });
    }

    fn fix_selection_after_removal(&mut self, desk: &Desk<Message>) {
        let rows = self.rows();
        let selectable = rows.iter().filter(|row| row.name.is_some()).count();

        if selectable == 0 {
            self.set_selected(None, desk);
        } else {
            let clamped = self.selected.unwrap_or(0).min(selectable - 1);

            self.set_selected(Some(clamped), desk);
        }
    }

    fn show_in_files(&self, index: usize, desk: &mut Desk<Message>) {
        let Some(path) = self.path_of_row(index) else {
            return;
        };

        if self.is_imagined {
            return;
        }

        if let Err(error) = start_files(&path) {
            desk.say(format!("{}: {error}", words::files_not_started()));
        }
    }

    fn choose_folder(&self, desk: &Desk<Message>) {
        if self.is_imagined {
            return;
        }

        let post = desk.post();
        let folder = self.snapshot.path_of(&self.trail);
        let parent = post.name_of_the_window();
        let title = words::choose_folder_title().to_owned();

        thread::spawn(move || {
            let choosing = Choosing {
                title,
                wanted: Wanted::Folders { several: false },
                folder: Some(folder),
                parent,
                ..Choosing::default()
            };
            let chosen = choosing
                .put(&Asked::default())
                .ok()
                .flatten()
                .and_then(|chosen| chosen.paths.into_iter().next());

            post.send(Message::FolderChosen(chosen));
        });
    }

    fn app_menu(&self) -> Vec<Vec<Entry<Message>>> {
        let mut actions = vec![
            Entry {
                means: Message::ChooseFolder,
                icon: Icon::FolderOpen,
                text: words::choose_folder().to_owned(),
                about: String::new(),
                chords: vec![Chord::new(Modifiers::CONTROL, Key::Letter('o')).to_string()],
                marked: None,
            },
            Entry {
                means: Message::Rescan,
                icon: Icon::Restart,
                text: words::rescan().to_owned(),
                about: String::new(),
                chords: vec![Chord::new(Modifiers::CONTROL, Key::Letter('r')).to_string()],
                marked: None,
            },
        ];

        if self.undo.is_some() {
            actions.push(Entry {
                means: Message::Undo,
                icon: Icon::Undo,
                text: common::undo().to_owned(),
                about: String::new(),
                chords: vec![Chord::new(Modifiers::CONTROL, Key::Letter('z')).to_string()],
                marked: None,
            });
        }

        vec![
            actions,
            vec![
                Entry {
                    means: Message::Own(OwnAsked::Open),
                    icon: Icon::Settings,
                    text: common::settings().to_owned(),
                    about: String::new(),
                    chords: vec![Chord::new(Modifiers::CONTROL, Key::Letter(',')).to_string()],
                    marked: None,
                },
                Entry {
                    means: Message::About,
                    icon: Icon::Info,
                    text: words::about().to_owned(),
                    about: String::new(),
                    chords: Vec::new(),
                    marked: None,
                },
            ],
        ]
    }
}

impl App for SpaceApp {
    type Message = Message;

    fn title(&self) -> String {
        words::space().to_owned()
    }

    fn icon(&self) -> Option<Picture> {
        self.icons.0.clone()
    }

    fn is_found_where_it_was(&self) -> bool {
        true
    }

    fn size(&self) -> Size {
        Size {
            width: 920,
            height: 600,
        }
    }

    fn least_size(&self) -> Size {
        Size {
            width: 740,
            height: 480,
        }
    }

    fn pointer(&self) -> &'static str {
        "default"
    }

    fn begin(&mut self, desk: &mut Desk<Message>) {
        if self.is_imagined {
            return;
        }

        let post = desk.post();

        thread::spawn(move || {
            let small = own_icons::drawn(own_icons::SPACE, 18, None);
            let large = own_icons::drawn(own_icons::SPACE, 128, None);

            post.send(Message::Icons(small, large));
        });

        let drive_post = desk.post();

        self.drives_watcher = Some(Drives::watched(move |told| {
            drive_post.send(Message::Drives(told))
        }));

        let root = self.root.clone();

        self.start_scan(root, desk);
    }

    fn settled(&mut self, settings: &Settings, _desk: &mut Desk<Message>) {
        self.own.settled(settings);
        self.text_share = settings.text_of(&vde_toolkit::own_name()).share() as f32;
    }

    fn is_fitted(&mut self, width: f32, height: f32) -> bool {
        let changed = (self.width - width).abs() > 1.0 || (self.height - height).abs() > 1.0;

        self.width = width;
        self.height = height;
        changed
    }

    fn title_buttons(&self) -> Vec<TitleButton<Message>> {
        if self.own.is_in_front() {
            return Vec::new();
        }

        let entries = self.app_menu();

        vec![TitleButton {
            menu: Some(Rc::new(move || entries.clone())),
            ..TitleButton::of(Icon::More, words::more())
        }]
    }

    fn has_settings(&self) -> bool {
        true
    }

    fn settings_tab(&self) -> SettingsTab {
        self.own.tab()
    }

    fn opens_its_settings(&self) -> Option<Message> {
        Some(Message::Own(OwnAsked::Open))
    }

    fn about(&self) -> Option<About> {
        Some(About {
            name: words::space(),
            sentence: words::about_sentence(),
            picture: self.icons.1.clone(),
        })
    }

    fn leaf(&self, name: &str) -> Option<Leaf<Message>> {
        if name == PLACES_LEAF {
            return Some(view::places_leaf(self));
        }

        self.own.leaf(name)
    }

    fn leaf_turned(&mut self, _name: &'static str, is_open: bool, _desk: &mut Desk<Message>) {
        if !is_open {
            self.own.leaf_turned();
        }
    }

    fn dialog(&self) -> Option<Dialog<Message>> {
        self.shows_unreadable.then(|| view::unreadable_dialog(self))
    }

    fn view(&self) -> Element<Message> {
        view::window(self)
    }

    fn stepped(&self, stepping: Stepping, _: Option<&str>) -> Option<Message> {
        let goes_back = stepping == Stepping::Back
            && !self.own.is_in_front()
            && !self.shows_unreadable
            && !self.history.is_empty();

        goes_back.then_some(Message::Back)
    }

    fn commands(&self) -> Vec<Command<Message>> {
        let mut all = self.own.commands();

        if self.own.is_in_front() {
            return all;
        }

        all.push(
            Command::new(Icon::Restart, words::rescan(), Message::Rescan)
                .on(Chord::new(Modifiers::CONTROL, Key::Letter('r'))),
        );
        all.push(
            Command::new(Icon::Restart, words::rescan(), Message::Rescan)
                .on(Chord::new(Modifiers::NONE, Key::Function(5))),
        );
        all.push(
            Command::new(
                Icon::Open,
                words::show_in_files(),
                Message::ShowSelectedInFiles,
            )
            .on(Chord::new(Modifiers::CONTROL, Key::Letter('o'))),
        );

        if self.undo.is_some() {
            all.push(
                Command::new(Icon::Undo, common::undo(), Message::Undo)
                    .on(Chord::new(Modifiers::CONTROL, Key::Letter('z'))),
            );
        }

        if self.can_go_up() {
            all.push(
                Command::new(Icon::Above, words::up(), Message::Up)
                    .on(Chord::new(Modifiers::ALT, Key::Up)),
            );
        }

        all
    }

    fn hears(
        &mut self,
        input: Input<'_>,
        _whole: Rect,
        _measure: &Measure,
        desk: &mut Desk<Message>,
    ) -> Heeded {
        if self.own.is_in_front() || self.shows_unreadable {
            return Heeded::Not;
        }

        let Input::Key(event) = input else {
            return Heeded::Not;
        };

        if !matches!(
            event.stroke,
            vde_core::Stroke::Press | vde_core::Stroke::Repeat
        ) {
            return Heeded::Not;
        }

        let event = event.on_the_main_keys();
        let key = event.key;
        let mods = event.modifiers.without_locks();

        if !mods.is_empty() {
            return Heeded::Not;
        }

        match key {
            Key::Up => {
                self.move_selection(-1, desk);
                Heeded::Anew
            }

            Key::Down => {
                self.move_selection(1, desk);
                Heeded::Anew
            }

            Key::Enter | Key::Right => {
                if let Some(index) = self.selected {
                    self.enter_row(index, desk);
                    Heeded::Anew
                } else {
                    Heeded::Not
                }
            }

            Key::Backspace | Key::Left => {
                if self.can_go_up() {
                    self.go_up(desk);
                    Heeded::Anew
                } else {
                    Heeded::Not
                }
            }

            Key::Delete => {
                if let Some(index) = self.selected {
                    self.bin_row(index, desk);
                    Heeded::Anew
                } else {
                    Heeded::Not
                }
            }

            Key::Escape => {
                if self.is_counting() {
                    self.update(Message::Stop, desk);
                } else {
                    desk.close();
                }

                Heeded::Anew
            }

            _ => Heeded::Not,
        }
    }

    fn update(&mut self, message: Message, desk: &mut Desk<Message>) {
        match message {
            Message::Nothing => {}
            Message::Icons(small, large) => self.icons = (small, large),

            Message::Drives(OfADrive::All(drives)) => {
                self.drives = drives;
            }

            Message::Drives(_) => {}

            Message::Batch(id, snapshot) => {
                if id != self.scan_id {
                    return;
                }

                let was_empty = self.selected.is_none();

                self.snapshot = *snapshot;

                if self.snapshot.is_done || self.snapshot.is_stopped {
                    self.stop = None;
                }

                if self.snapshot.at(&self.trail).is_none() {
                    self.trail.clear();
                }

                if was_empty {
                    self.select_default_if_any(desk);
                } else {
                    let count = self.rows().iter().filter(|row| row.name.is_some()).count();

                    if self.selected.is_some_and(|index| index >= count) {
                        self.selected = (count > 0).then_some(count - 1);
                    }
                }
            }

            Message::ScanFailed(id, why) => {
                if id != self.scan_id {
                    return;
                }

                self.stop = None;
                self.snapshot.is_done = true;
                self.snapshot.root.is_scanning = false;
                desk.say(why);
            }

            Message::Scan(path) => {
                desk.leave_the_leaf();
                self.start_scan(path, desk);
            }

            Message::ChooseFolder => {
                desk.leave_the_leaf();
                self.choose_folder(desk);
            }

            Message::FolderChosen(Some(path)) => self.start_scan(path, desk),
            Message::FolderChosen(None) => {}

            Message::Rescan => {
                let path = self.snapshot.path_of(&self.trail);

                self.start_scan(path, desk);
            }

            Message::Stop => {
                if let Some(stop) = self.stop.take() {
                    stop.stop();
                }

                self.snapshot.is_stopped = true;
                self.snapshot.is_done = false;
                self.snapshot.scanning_at = None;
                self.snapshot.root.is_scanning = false;
            }

            Message::Back => self.go_back(desk),
            Message::Up => self.go_up(desk),

            Message::GoToDepth(depth) => {
                if depth < self.trail.len() {
                    self.history.push(self.trail.clone());
                    self.trail.truncate(depth);
                    self.hovered = None;
                    self.hovered_row = None;
                    self.select_default_if_any(desk);
                }
            }

            #[cfg(test)]
            Message::Select(selected) => self.set_selected(selected, desk),

            Message::ClickRow(index) => {
                let now = Instant::now();
                let is_double = self.last_click.is_some_and(|(at, last)| {
                    last == index
                        && now.duration_since(at) <= Duration::from_millis(DOUBLE_CLICK_MS)
                });

                self.last_click = Some((now, index));

                if is_double {
                    self.enter_row(index, desk);
                } else {
                    self.set_selected(Some(index), desk);
                }
            }

            Message::HoverRow(index, over) => {
                if over {
                    self.hovered_row = Some(index);
                } else if self.hovered_row == Some(index) {
                    self.hovered_row = None;
                }
            }

            Message::EnterRow(index) => self.enter_row(index, desk),

            Message::GoInsideSelected => {
                if let Some(index) = self.selected {
                    self.enter_row(index, desk);
                }
            }

            Message::ShowRowInFiles(index) => self.show_in_files(index, desk),

            Message::ShowSelectedInFiles => {
                if let Some(index) = self.selected {
                    self.show_in_files(index, desk);
                }
            }

            Message::BinRow(index) => self.bin_row(index, desk),

            Message::BinSelected => {
                if let Some(index) = self.selected {
                    self.bin_row(index, desk);
                }
            }

            Message::Binned(Ok(result)) => {
                if let Some(removed) = self
                    .snapshot
                    .root
                    .remove_at(&result.parent_trail, &result.item_name)
                {
                    self.undo = Some(BinnedUndo {
                        name: result.name,
                        parent_trail: result.parent_trail,
                        node: removed,
                        done: result.done,
                        until: Some(Instant::now() + UNDO_LASTS),
                    });
                    self.fix_selection_after_removal(desk);
                }
            }

            Message::Binned(Err(why)) => desk.say(why),
            Message::Undo => self.undo_bin(desk),
            Message::Undone(Ok(name)) => desk.say(words::brought_back(name)),
            Message::Undone(Err(why)) => desk.say(why),
            Message::RingStroke(stroke) => self.handle_ring_stroke(stroke, desk),
            Message::ToggleUnreadable(open) => self.shows_unreadable = open,

            Message::RowWritability(scan_id, trail, index, writable) => {
                if scan_id == self.scan_id && trail == self.trail && self.selected == index {
                    self.selected_can_bin = writable;
                }
            }

            Message::Own(asked) => self.own.update(asked, desk),
            Message::About => desk.show_the_about(),
        }
    }
}

pub fn folder_label(path: &Path, home: &Path) -> String {
    if path == home {
        words::home().to_owned()
    } else if path == Path::new("/") {
        words::this_computer().to_owned()
    } else {
        name_of(path)
    }
}

fn is_item_binnable(path: &Path) -> bool {
    let euid = geteuid().as_raw();
    let Ok(meta) = fs::symlink_metadata(path) else {
        return false;
    };

    if meta.uid() != euid && euid != 0 {
        return false;
    }

    let Some(parent) = path.parent() else {
        return false;
    };

    rustix::fs::access(parent, rustix::fs::Access::WRITE_OK).is_ok()
}

fn start_files(path: &Path) -> Result<()> {
    const FILES: &str = "vde-files";

    let failed = |source| Error::NotStarted {
        program: FILES,
        source,
    };
    let beside = env::current_exe().map_err(failed)?.with_file_name(FILES);

    let mut begun = ProcessCommand::new(beside)
        .arg("--show")
        .arg(path)
        .envs(vde_toolkit::said_to_a_new_program())
        .stdin(Stdio::null())
        .spawn()
        .map_err(failed)?;

    thread::spawn(move || begun.wait());
    Ok(())
}
