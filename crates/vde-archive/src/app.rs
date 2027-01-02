pub(crate) mod album;
mod archive;
mod arranging;
mod browsing;
mod changing;
mod choosing;
pub(crate) mod commands;
mod destination;
pub(crate) mod making;
mod opening;
mod reach;
mod working;

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{Arc, LazyLock, atomic::Ordering},
    thread,
};

use parking_lot::Mutex;
use vde_compress::Said;
use vde_core::{Modifiers, Picture, Secret, Size};
use vde_dates::Dates;
use vde_packing::Kind;
use vde_programs::{DrawnIcons, Dress, Kinds, Mimes, WantedIcon, own_icons};
use vde_toolkit::{
    About, App, Command, Desk, Dialog, Element, Heeded, Input, Leaf, Neighbour, OwnAsked,
    OwnSettings, Pick, Setting, SettingsTab, Stepping, TabAsked,
    config::Settings,
    sheet::{Body, Change as SheetChange, Group, Lies, Row as SheetRow},
    soft_graph,
    theme::Appearance,
    wayland::Files,
    widgets::{Entry, Icon, Measure, Pane, Rect, Tab, TabId, TabSign, Tabs},
};
use vde_work::{Bin, name_of};

#[cfg(test)]
pub use self::reach::Pace;
pub use self::{
    album::{Photos, TALL as TALL_OF_A_PHOTO, is_a_photo, name_of_the_page},
    archive::{
        Archive, Binned, Ended, Extraction, FaultKind, Hindrance, LockedState, Naming,
        PreviewState, WorkingState,
    },
    changing::can_be_a_name,
    reach::{Reach, Reached},
};
use crate::{
    prefs::{AtTheStart, Place, Prefs},
    tree::{Kinded, SortBy},
    view, words,
    worker::{
        self, ArchiveMeta, PreviewContent, Recent, ScanOutcome, There, WorkOutcome, WorkProgress,
    },
};

const USUAL: (f32, f32) = (980.0, 620.0);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Launch {
    Empty,
    Open(PathBuf),
    Pack(Vec<PathBuf>),
    #[cfg(test)]
    MadeUp,
}

#[derive(Clone, Debug)]
pub struct Properties {
    pub name: String,
    pub icon: String,
    pub kind: Option<Arc<str>>,
    pub facts: Vec<(String, String)>,
}

#[derive(Clone, Debug)]
pub enum ActiveDialog {
    NewFolder(String),
    Properties(Properties),
    CloseWhileWorking(Option<TabId>),
}

#[derive(Clone, Debug)]
pub enum Where {
    There,
    Here,
    Choose,
}

#[derive(Clone, Debug)]
pub enum Message {
    ReadAtTheStart(AtTheStart),
    IconDrawn(WantedIcon, Option<Picture>),
    RecentFound(Vec<Recent>),
    KindNamed(Arc<str>, String),
    ScanMeta(u64, ArchiveMeta),
    ScanBatch(u64, Vec<Kinded>),
    ScanFinished(u64, ScanOutcome),
    PasswordTyped(Secret),
    TogglePasswordVisible,
    Unlock,
    PasswordChecked(PathBuf, Secret, bool),
    ToggleMoveToBin,
    ToggleNewFolder,
    GoesInto(PathBuf),
    ChooseTheDestination,
    SeenThere(PathBuf, Arc<There>),
    Unfold(PathBuf),
    PhotosSeen(u64, Vec<(PathBuf, Picture)>),
    Extract(Where, bool),
    ExtractInto(Extraction),
    Picked(Pick),
    Go(PathBuf),
    GoBack,
    GoForward,
    GoUp,
    Sort(SortBy),
    Arranged(u64, Vec<usize>),
    SearchTyped(String),
    Search,
    StepBack,
    ShowPreview,
    PreviewLoaded(u64, PreviewContent),
    OpenThePreviewed,
    Copy,
    CopiedOut(Vec<PathBuf>),
    StartNewFolder,
    NewFolderTyped(String),
    ConfirmNewFolder,
    StartRename,
    NameTyped(String),
    TakeTheName,
    Delete,
    AddFiles,
    Paste,
    Add(TabId, Vec<PathBuf>, PathBuf),
    Drop(Vec<PathBuf>, PathBuf),
    DropOnNothing(Vec<PathBuf>),
    DropIntoThePane(Vec<PathBuf>),
    OpenArchiveChooser,
    Open(PathBuf),
    StartNewArchive,
    AddToTheNew,
    DropOnTheNew(Vec<PathBuf>),
    AddsToTheNew(TabId, Vec<PathBuf>, bool),
    RemoveFromTheNew,
    Compresses(Vec<PathBuf>, bool),
    Compress(TabId, Said),
    TestArchive,
    TellAbout,
    TellAboutTheArchive,
    WorkProgress(u64, WorkProgress),
    WorkFinished(u64, WorkOutcome),
    StopWork,
    KeepGoingBehind,
    StopAndClose,
    CancelDialog,
    ShowInFiles(PathBuf),
    MoveArchiveToBin,
    ArchiveBinned(PathBuf, Binned),
    UndoLast,
    UndoFinished(PathBuf),
    NotUndone(Binned),
    NewTab,
    CloseTheTab,
    NextTab,
    PreviousTab,
    Status(String),
    Own(OwnAsked),
    Sheet(SheetChange),
}

pub struct ArchiveApp {
    pub tabs: Tabs,
    pub open: HashMap<TabId, Archive>,
    pub recent: Vec<Recent>,
    pub has_nothing_recent: bool,
    pub dialog: Option<ActiveDialog>,
    pub prefs: Prefs,
    pub own: OwnSettings,
    pub icons: Rc<DrawnIcons>,
    pub kinds: Arc<Kinds>,
    pub dates: Dates,
    pub downloads: PathBuf,
    pub places: Vec<Place>,
    pub others: Vec<PathBuf>,
    pub there: Option<(PathBuf, Arc<There>)>,
    pub width: f32,
    pub has_caps_lock: bool,
    pub graph: soft_graph::Kept,
    pub bin: Bin,
    pub app_icon: Option<Picture>,
    dragged_out: Arc<Mutex<Vec<PathBuf>>>,
    dress: Dress,
    launch: Launch,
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

impl ArchiveApp {
    pub fn new(launch: Launch) -> Self {
        let tabs = Tabs::with(named_tab(&Archive::default()));

        Self {
            open: HashMap::from([(tabs.focused().id, Archive::default())]),
            tabs,
            recent: Vec::new(),
            has_nothing_recent: false,
            dialog: None,
            prefs: Prefs::default(),
            own: OwnSettings::new(),
            icons: Rc::default(),
            kinds: Arc::new(LazyLock::new(Mimes::load)),
            dates: Dates::default(),
            downloads: PathBuf::from("/"),
            places: Vec::new(),
            others: Vec::new(),
            there: None,
            width: USUAL.0,
            has_caps_lock: false,
            graph: soft_graph::Kept::default(),
            bin: Bin::of_the_person(),
            app_icon: own_icons::drawn(own_icons::ARCHIVE, 32, None),
            dragged_out: Arc::default(),
            dress: Dress::default(),
            launch,
        }
    }

    pub const fn is_still_to_open(&self) -> bool {
        matches!(self.launch, Launch::Open(_) | Launch::Pack(_))
    }

    pub fn shown(&self) -> &Archive {
        &self.open[&self.tabs.focused().id]
    }

    pub fn shown_mut(&mut self) -> &mut Archive {
        self.open
            .get_mut(&self.tabs.focused().id)
            .expect("every tab has an archive or none yet")
    }

    pub fn icon_at(&self, name: &str, side: u32) -> Option<Picture> {
        self.icons.of(WantedIcon::at(name, side))
    }

    pub fn icon_of_the(&self, archive: &Archive, side: u32) -> Option<Picture> {
        self.icon_at(worker::mime_of(archive.kind.unwrap_or(Kind::Zip)), side)
    }

    pub fn says_why_not(hindrance: Option<Hindrance>, desk: &mut Desk<Message>) -> bool {
        match hindrance {
            Some(Hindrance::Locked) => {
                desk.give_the_keys_to_a_field(view::PASSWORD_KEY);
                true
            }

            Some(hindrance) => {
                desk.say(hindrance.told());
                true
            }

            None => false,
        }
    }

    fn step_back(&mut self, desk: &Desk<Message>) {
        let archive = self.shown_mut();

        if archive.naming.take().is_some() {
            return;
        }

        if std::mem::take(&mut archive.is_seeking) || !archive.search.is_empty() {
            archive.search.clear();
            archive.arrange(desk);
        } else if archive.ended.take().is_none() && !archive.chosen.is_empty() {
            archive.close_preview();
            archive.is_chosen_anew(vde_toolkit::Chosen::default());
        }
    }

    pub fn is_narrow(&self) -> bool {
        const NARROW: f32 = 720.0;

        self.width < NARROW
    }

    pub fn has_room_for_words(&self) -> bool {
        const ROOM: f32 = 780.0;

        self.width >= ROOM * (self.own.share_of_the_text() as f32).max(1.0)
    }

    fn focused_is_another(&mut self, desk: &Desk<Message>) {
        worker::find_recent(Arc::clone(&self.kinds), desk.post());
        self.looks_there(desk);
    }

    pub fn shows_what_was_opened_last(&self) -> bool {
        let archive = self.shown();

        archive.is_empty() || archive.fault.is_some() && archive.tree.nodes.is_empty()
    }

    fn open_a_tab(&mut self, archive: Archive) -> TabId {
        let tab = self.tabs.open_beside_the_focused(named_tab(&archive));

        self.open.insert(tab, archive);
        tab
    }

    fn close_the(&mut self, tab: TabId, desk: &mut Desk<Message>) {
        let is_working = self
            .open
            .get(&tab)
            .is_some_and(|archive| archive.working.is_some());

        if is_working {
            self.dialog = Some(ActiveDialog::CloseWhileWorking(Some(tab)));
        } else {
            self.closes_the(tab, desk);
        }
    }

    fn closes_the(&mut self, tab: TabId, desk: &mut Desk<Message>) {
        if self.tabs.open().len() == 1 {
            desk.close();
            return;
        }

        self.tabs.close(tab);
        self.open.remove(&tab);
        self.focused_is_another(desk);
    }

    fn leaves_what_works(&mut self, goes_on: bool, desk: &mut Desk<Message>) {
        let Some(ActiveDialog::CloseWhileWorking(tab)) = self.dialog.take() else {
            return;
        };

        let left = self
            .open
            .iter()
            .filter(|(id, _)| tab.is_none_or(|tab| tab == **id))
            .filter_map(|(_, archive)| archive.working.as_ref());

        for working in left {
            let told = if goes_on {
                &working.behind
            } else {
                &working.stop
            };

            told.store(true, Ordering::Relaxed);
        }

        match tab {
            Some(tab) => self.closes_the(tab, desk),
            None => desk.close(),
        }
    }

    fn own_settings_view(&self) -> Element<Message> {
        let Prefs {
            move_to_bin,
            new_folder,
        } = self.prefs;

        self.own.view(words::app_name(), |rows| {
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

            let folder_row = SheetRow::of(
                words::settings_new_folder(),
                words::settings_new_folder_about(),
                Element::setting(
                    words::settings_new_folder(),
                    words::settings_new_folder_about(),
                    Setting::Switch {
                        is_on: new_folder,
                        turned: Message::ToggleNewFolder,
                    },
                    None,
                ),
            );

            rows.sheet.groups.push(Group {
                name: words::settings_group().to_owned(),
                body: Body::Rows(vec![folder_row, bin_row]),
                lies: Lies::Ruled,
            });
            rows.sheet.groups.push(Group {
                name: words::app_name().to_owned(),
                body: Body::Rows(vec![rows.font(), rows.text_size()]),
                lies: Lies::Ruled,
            });
        })
    }
}

impl App for ArchiveApp {
    type Message = Message;

    fn title(&self) -> String {
        self.shown()
            .path
            .as_deref()
            .map_or_else(|| words::app_name().to_owned(), name_of)
    }

    fn icon(&self) -> Option<Picture> {
        self.app_icon.clone()
    }

    fn is_fitted(&mut self, width: f32, _: f32) -> bool {
        let before = (self.is_narrow(), self.has_room_for_words());

        self.width = width;
        before != (self.is_narrow(), self.has_room_for_words())
    }

    fn keys_came(&mut self, desk: &mut Desk<Self::Message>) {
        self.looks_there(desk);
    }

    fn menu_of_new_tab(&self) -> Vec<Vec<Entry<Self::Message>>> {
        view::menu_of_a_new_tab(self)
    }

    fn page(&self) -> String {
        if self.own.is_in_front() {
            return "settings".to_owned();
        }

        self.shown().key_of_the_page()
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

    fn opens_its_settings(&self) -> Option<Self::Message> {
        (!self.own.is_in_front()).then_some(Message::Own(OwnAsked::Open))
    }

    fn tabs(&self) -> Option<&Tabs> {
        let has_one = self.tabs.open().len() > 1 || !self.shown().is_empty();

        has_one.then_some(&self.tabs)
    }

    fn sign_of_tab(&self, tab: TabId) -> Option<TabSign> {
        const SIDE: u32 = 16;

        let archive = self.open.get(&tab)?;

        Some(if archive.is_empty() {
            TabSign::Icon(Icon::FolderOpen)
        } else {
            self.icon_of_the(archive, SIDE)
                .map_or(TabSign::Icon(Icon::File), TabSign::Picture)
        })
    }

    fn tab_asked(&mut self, asked: TabAsked, desk: &mut Desk<Self::Message>) {
        self.own.tab_asked(asked, desk);

        match asked {
            TabAsked::Open => self.update(Message::NewTab, desk),
            TabAsked::Close(tab) => self.close_the(tab, desk),
            TabAsked::Move(tab, place) => self.tabs.move_to(tab, place),

            TabAsked::Focus(tab) => {
                self.tabs.focus(tab);
                self.focused_is_another(desk);
                self.lays_out_what_was_arranged(desk);
            }

            TabAsked::OpenTheSettings | TabAsked::LeaveTheSettings => {}
        }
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
        self.all_commands()
    }

    fn begin(&mut self, desk: &mut Desk<Self::Message>) {
        let drawn = desk.post();

        self.icons = Rc::new(DrawnIcons::drawn_by(&self.kinds, move |wanted, picture| {
            drawn.send(Message::IconDrawn(wanted, picture))
        }));
        self.icons.dress(self.dress.clone());

        #[cfg(test)]
        if self.launch == Launch::MadeUp {
            return;
        }

        if let Some(read) = AtTheStart::read_apart(desk.post()) {
            self.starts(read, desk);
        }

        self.focused_is_another(desk);
    }

    fn settled(&mut self, settings: &Settings, _desk: &mut Desk<Self::Message>) {
        self.dress = Dress {
            theme: settings.icons.theme.clone(),
            folders: settings.folders(),
            is_on_dark: settings.appearance == Appearance::Dark,
            accent: Some(settings.accent_on_dark()),
        };
        self.icons.dress(self.dress.clone());
        self.dates = Dates::of_the_person(settings.time.hours);
        self.app_icon = own_icons::drawn(own_icons::ARCHIVE, 32, Some(settings.theme().accent));
        self.own.settled(settings);
    }

    fn size(&self) -> Size {
        Size {
            width: USUAL.0 as i32,
            height: USUAL.1 as i32,
        }
    }

    fn least_size(&self) -> Size {
        Size {
            width: 440,
            height: 320,
        }
    }

    fn asked_to_close(&mut self, desk: &mut Desk<Self::Message>) {
        if self.open.values().any(|archive| archive.working.is_some()) {
            self.dialog = Some(ActiveDialog::CloseWhileWorking(None));
            return;
        }

        desk.close();
    }

    fn carry_deferred(&mut self, desk: &mut Desk<Self::Message>) -> bool {
        self.drag_out(desk)
    }

    fn keeps_what_is_brought(&self) -> bool {
        false
    }

    fn pasted(&mut self, files: Files, desk: &mut Desk<Self::Message>) {
        let (tab, folder) = (self.tabs.focused().id, self.shown().folder.clone());

        if self.shown().is_empty() {
            self.update(Message::DropOnNothing(files.paths), desk);
        } else if self.shown().making.is_some() {
            self.update(Message::DropOnTheNew(files.paths), desk);
        } else {
            self.update(Message::Add(tab, files.paths, folder), desk);
        }
    }

    fn stepped(&self, stepping: Stepping, _: Option<&str>) -> Option<Message> {
        (!self.own.is_in_front()).then_some(match stepping {
            Stepping::Back => Message::GoBack,
            Stepping::Forward => Message::GoForward,
        })
    }

    fn dialog(&self) -> Option<Dialog<Self::Message>> {
        self.dialog
            .as_ref()
            .map(|dialog| view::dialog(self, dialog))
    }

    fn hears(
        &mut self,
        input: Input<'_>,
        _: Rect,
        _: &Measure,
        desk: &mut Desk<Message>,
    ) -> Heeded {
        if let Input::Held(held) = input {
            let is_on = held.has(Modifiers::CAPS_LOCK);

            if is_on != std::mem::replace(&mut self.has_caps_lock, is_on)
                && self.shown().locked.is_some()
            {
                return Heeded::Anew;
            }

            return Heeded::Not;
        }

        let archive = self.shown();
        let said = match (input, &archive.making) {
            (Input::Key(event), Some(compress))
                if archive.working.is_none()
                    && self.dialog.is_none()
                    && !self.own.is_in_front() =>
            {
                compress.typed_in_the_pane(event)
            }

            _ => None,
        };

        let Some(said) = said else {
            return Heeded::Not;
        };

        self.compresses(self.tabs.focused().id, said, desk);
        Heeded::Anew
    }

    fn view(&self) -> Element<Self::Message> {
        if self.own.is_in_front() {
            return self.own_settings_view();
        }

        view::page(self)
    }

    fn update(&mut self, message: Self::Message, desk: &mut Desk<Self::Message>) {
        self.does(message, desk);
        self.lays_out_what_was_arranged(desk);
    }
}

impl ArchiveApp {
    fn lays_out_what_was_arranged(&mut self, desk: &Desk<Message>) {
        let dates = self.dates;
        let archive = self.shown_mut();

        if std::mem::take(&mut archive.was_arranged) {
            archive.lays_out_its_photos(&dates, desk);
        }
    }

    fn does(&mut self, message: Message, desk: &mut Desk<Message>) {
        match message {
            Message::ReadAtTheStart(read) => self.starts(read, desk),
            Message::IconDrawn(wanted, picture) => self.icons.learn(wanted, picture),

            Message::RecentFound(recent) => {
                self.has_nothing_recent = recent.is_empty();
                self.recent = recent;
            }

            Message::KindNamed(kind, name) => self.names_the_kind(&kind, name),

            Message::ScanMeta(id, meta) => self.learnt_about(id, meta),
            Message::ScanBatch(id, batch) => self.more_was_listed(id, batch, desk),
            Message::ScanFinished(id, outcome) => self.listing_finished(id, outcome, desk),

            Message::PasswordTyped(typed) => {
                if let Some(locked) = &mut self.shown_mut().locked {
                    locked.typed = typed;
                    locked.is_wrong = false;
                }
            }

            Message::TogglePasswordVisible => {
                if let Some(locked) = &mut self.shown_mut().locked {
                    locked.shows = !locked.shows;
                }
            }

            Message::Unlock => self.unlock(desk),

            Message::PasswordChecked(archive, password, is_right) => {
                self.password_was_checked(&archive, password, is_right);
            }

            Message::ToggleMoveToBin => {
                self.prefs.move_to_bin = !self.prefs.move_to_bin;
                self.prefs.save_in_background();
            }

            Message::ToggleNewFolder => {
                self.prefs.new_folder = !self.prefs.new_folder;
                self.prefs.save_in_background();
            }

            Message::GoesInto(folder) => self.goes_into(folder, desk),
            Message::SeenThere(folder, there) => self.seen(folder, there),

            Message::ChooseTheDestination => {
                self.choose_a_folder(self.destination(), Message::GoesInto, desk);
            }

            Message::PhotosSeen(id, pictures) => self.photos_were_seen(id, pictures),

            Message::Unfold(folder) => {
                let tab = self.tabs.focused().id;

                self.shown_mut().tree.turns(folder);
                self.arrange_the(tab, desk);
            }

            Message::Extract(to, is_binned_after) => self.extract(&to, is_binned_after, desk),
            Message::ExtractInto(extraction) => self.extract_into(extraction, desk),

            Message::Picked(pick) => self.handle_pick(pick, desk),
            Message::Go(folder) => self.shown_mut().goes_to(folder, desk),
            Message::GoBack => self.shown_mut().goes_back(desk),
            Message::GoForward => self.shown_mut().goes_forward(desk),
            Message::GoUp => self.shown_mut().goes_up(desk),

            Message::Sort(by) => {
                let tab = self.tabs.focused().id;

                self.shown_mut().tree.set_sort(by);
                self.arrange_the(tab, desk);
            }

            Message::Arranged(id, rows) => self.take_the_order(id, rows),

            Message::SearchTyped(text) => {
                let archive = self.shown_mut();

                archive.search = text;
                archive.is_chosen_anew(vde_toolkit::Chosen::default());
                archive.arrange(desk);
            }

            Message::Search => {
                let is_narrow = self.is_narrow();

                self.shown_mut().is_seeking = is_narrow;
                desk.give_the_keys_to_a_field(view::SEARCH_KEY);
            }

            Message::StepBack => self.step_back(desk),

            Message::ShowPreview => self.toggle_preview(desk),

            Message::PreviewLoaded(id, content) => {
                let shown = self
                    .open
                    .values_mut()
                    .filter_map(|archive| archive.preview.as_mut())
                    .find(|preview| preview.id == id);

                if let Some(preview) = shown {
                    preview.loading = false;
                    preview.content = content;
                }
            }

            Message::OpenThePreviewed => self.open_the_previewed(desk),

            Message::Copy => self.copy(desk),

            Message::CopiedOut(paths) => {
                desk.copy_files(Files {
                    paths,
                    are_cut: false,
                });
                desk.say(words::status_copied());
            }

            Message::StartNewFolder => {
                if !Self::says_why_not(self.shown().why_it_cannot_be_changed(), desk) {
                    self.dialog = Some(ActiveDialog::NewFolder(String::new()));
                }
            }

            Message::NewFolderTyped(name) => {
                if let Some(ActiveDialog::NewFolder(current)) = &mut self.dialog {
                    *current = name;
                }
            }

            Message::ConfirmNewFolder => self.confirm_new_folder(desk),
            Message::StartRename => self.start_rename(desk),

            Message::NameTyped(typed) => {
                if let Some(naming) = &mut self.shown_mut().naming {
                    naming.typed = typed;
                }
            }

            Message::TakeTheName => self.take_the_name(desk),
            Message::Delete => self.delete(desk),

            Message::AddFiles => {
                if !Self::says_why_not(self.shown().why_it_cannot_be_changed(), desk) {
                    self.open_files_chooser(words::choose_files_title().to_owned(), false, desk);
                }
            }

            Message::Paste => desk.paste_files(),
            Message::Add(tab, sources, into) => self.add(tab, sources, into, desk),
            Message::Drop(paths, into) => self.dropped(paths, into, desk),

            Message::DropOnNothing(paths) => match <[PathBuf; 1]>::try_from(paths) {
                Ok([only]) => {
                    let post = desk.post();

                    thread::spawn(move || {
                        if Kind::of(&only).ok().flatten().is_some() {
                            post.send(Message::Open(only));
                        } else {
                            let is_one_file = only.is_file();

                            post.send(Message::Compresses(vec![only], is_one_file));
                        }
                    });
                }

                Err(paths) => self.begins_to_compress(paths, false, desk),
            },

            Message::DropIntoThePane(paths) => {
                if self.shown().making.is_some() {
                    self.does(Message::DropOnTheNew(paths), desk);
                } else if self.shown().is_empty() {
                    self.does(Message::DropOnNothing(paths), desk);
                } else if self.was_dragged_out(&paths) {
                    self.extract(&Where::There, false, desk);
                } else {
                    self.dropped(paths, self.shown().folder.clone(), desk);
                }
            }

            Message::OpenArchiveChooser => self.open_archive_file_chooser(desk),
            Message::Open(path) => self.open_archive(path, desk),

            Message::StartNewArchive => self.begins_to_compress(Vec::new(), false, desk),

            Message::AddToTheNew => {
                self.open_files_chooser(words::choose_files_title().to_owned(), true, desk);
            }

            Message::DropOnTheNew(paths) => {
                let tab = self.tabs.focused().id;
                let post = desk.post();

                thread::spawn(move || {
                    let is_one_file = matches!(paths.as_slice(), [only] if only.is_file());

                    post.send(Message::AddsToTheNew(tab, paths, is_one_file));
                });
            }

            Message::AddsToTheNew(tab, paths, is_one_file) => {
                self.adds_to_the_new(tab, paths, is_one_file, desk);
            }

            Message::RemoveFromTheNew => self.removes_from_the_new(desk),

            Message::Compresses(sources, is_one_file) => {
                self.begins_to_compress(sources, is_one_file, desk);
            }

            Message::Compress(tab, said) => self.compresses(tab, said, desk),
            Message::TestArchive => self.test_archive(desk),
            Message::TellAbout => self.tell_about_what_is_chosen(desk),
            Message::TellAboutTheArchive => self.tell_about_the_archive(),

            Message::WorkProgress(number, progress) => self.goes_on(number, progress),
            Message::WorkFinished(number, outcome) => self.work_finished(number, outcome, desk),

            Message::StopWork => {
                if let Some(working) = &self.shown().working {
                    working.stop.store(true, Ordering::Relaxed);
                }
            }

            Message::KeepGoingBehind => self.leaves_what_works(true, desk),
            Message::StopAndClose => self.leaves_what_works(false, desk),
            Message::CancelDialog => self.dialog = None,
            Message::ShowInFiles(path) => Self::show_in_files(path),

            Message::MoveArchiveToBin => {
                if let Some(path) = self.shown().path.clone() {
                    worker::bin_archive(path, self.bin.clone(), desk.post());
                }
            }

            Message::ArchiveBinned(path, binned) => self.archive_binned(&path, binned, desk),
            Message::UndoLast => self.undo_last(desk),
            Message::NotUndone(binned) => self.can_still_undo(binned),

            Message::UndoFinished(archive) => {
                desk.say(words::status_undone());
                self.reopen(archive, desk);
            }

            Message::NewTab => {
                self.own.step_back();
                self.open_a_tab(Archive::default());
                self.focused_is_another(desk);
            }

            Message::CloseTheTab if self.own.is_in_front() => self.own.leave(),
            Message::CloseTheTab => self.close_the(self.tabs.focused().id, desk),
            Message::NextTab => self.own.turn(&mut self.tabs, Neighbour::Next),
            Message::PreviousTab => self.own.turn(&mut self.tabs, Neighbour::Previous),
            Message::Status(text) => desk.say(text),
            Message::Own(asked) => self.own.update(asked, desk),
            Message::Sheet(change) => self.own.update(OwnAsked::Change(change), desk),
        }
    }
}

fn named_tab(archive: &Archive) -> Tab {
    let mut tab = Tab::of(Pane::new(String::new()));

    tab.rename(&archive.title());
    tab
}

pub fn folder_of(path: &Path) -> PathBuf {
    path.parent()
        .map_or_else(|| PathBuf::from("/"), Path::to_path_buf)
}
