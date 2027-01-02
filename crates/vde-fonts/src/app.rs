use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, HashSet},
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

use vde_core::{Chord, Key, KeyEvent, Modifiers, Picture, Size, Stroke};
use vde_faces::{
    ConflictChoice, Duplicate, Family, InstallPlan, Kind, Letter, Library, Off, Origin, Paths,
    Script, search_letters,
};
use vde_programs::{FONTS_OPENED, Mimes, Openers, own_icons};
use vde_toolkit::{
    About, Alone, App, Command, Desk, Dialog, Element, Heeded, Input, Keys, Leaf, Menus, OwnAsked,
    OwnSettings, Tone, Way,
    config::Settings,
    own_name,
    render::Fonts,
    sheet::Change,
    widgets::{Icon, Measure, Question, Rect},
};
use vde_work::{
    Asked, Binned, Choosing, FontFileOutcome, FontToRemove, FontsErrand, FontsTrouble, Rule,
    SYSTEM_FONTS_ROOT, Sort, fonts_does,
};

use crate::{
    filter::{
        Filtered, Filters, MAX_DISPLAY_CHARS, SidePage, available_features, available_scripts,
        safe_http_url, sanitize_text,
    },
    install::{InstallDialog, InstallScope},
    kept::{Kept, KeptSaver, MAX_SIZE, MIN_SIZE, Tab},
    menu,
    preview::Previews,
    view, words, worker,
};

pub type SystemFontsRunner =
    Arc<dyn Fn(&FontsErrand) -> Result<Vec<FontFileOutcome>, FontsTrouble> + Send + Sync>;

pub const SEARCH_KEY: &str = "search-fonts";
pub const SAMPLE_KEY: &str = "sample-words";
const WINDOW_WIDTH: i32 = 1060;
const WINDOW_HEIGHT: i32 = 760;
const FOLDS_BELOW: f32 = 720.0;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InstallReport {
    pub installed: u64,
    pub failed: Vec<(String, String)>,
}

#[derive(Clone, Debug)]
pub struct Removed {
    pub family: String,
    pub also_removed: Vec<String>,
    pub files: Vec<PathBuf>,
    pub is_one_copy: bool,
    pub binned: Vec<Binned>,
    pub is_system: bool,
    pub outcome: Result<(), String>,
}

#[derive(Clone, Debug)]
pub struct TrashedUndo {
    pub family: String,
    pub binned: Vec<Binned>,
    pub previous_families: Vec<Family>,
}

#[derive(Clone, Debug)]
pub enum WorkerEvent {
    Batch(Vec<Family>),
    Loaded(Box<Library>),
    LoadFailed(String),
    Inspected {
        plan: Box<InstallPlan>,
        previews: Previews,
    },
    InspectFailed {
        name: String,
        reason: String,
    },
    Installed(InstallReport),
    InstallDismissed,
    InstallSystemFailed(String),
    DisabledSet {
        family: String,
        disabled: bool,
        outcome: Result<(), String>,
    },
    Removed(Removed),
    RemovalDismissed,
    Restored {
        family: String,
        families: Vec<Family>,
        outcome: Result<(), String>,
    },
}

#[derive(Clone, Debug)]
pub enum Message {
    OwnIcons(Option<Picture>, Option<Picture>),
    Worker(WorkerEvent),
    TypedSample(String),
    SizedSample(f64),
    SelectPage(SidePage),
    SetScript(Option<Script>),
    ToggleVariableOnly,
    SetFeature(Option<[u8; 4]>),
    SearchedFonts(String),
    ClearFilters,
    ShowAllKinds,
    Seeks,
    Unfolds,
    ShowsWhatIsFound,
    ToggleOpen(String),
    SelectTab(Tab),
    Pin(String),
    Unpin,
    SetAxis([u8; 4], f64),
    ResetAxes,
    ToggleMoreAxes,
    ToggleFeature([u8; 4]),
    ApplyNamedStyle(usize),
    SelectStaticStyle(usize),
    SearchLetters(String),
    HoverLetter(Option<usize>),
    ClickLetter(usize),
    CopyLetterAt(usize),
    CopyLetterCodeAt(usize),
    CopyFamilyName(String),
    ToggleAvailable(String),
    AskRemove(String),
    ConfirmRemove(String),
    RemoveDuplicateCopy(usize, usize),
    ConfirmRemoveDuplicateCopy(usize, usize),
    UndoTrash,
    DismissUndo,
    ShowInFolder(String),
    OpenLicence(String),
    CloseLicence,
    OpenUrl(String),
    ChooseToInstall,
    OpenPathToInstall(PathBuf),
    ToggleInstallCandidate(usize),
    SetInstallChoice(usize, ConflictChoice),
    SetInstallScope(InstallScope),
    ConfirmInstall,
    CloseInstall,
    Raised(String, Option<String>),
    Own(OwnAsked),
}

impl From<OwnAsked> for Message {
    fn from(asked: OwnAsked) -> Self {
        Self::Own(asked)
    }
}

impl From<Change> for Message {
    fn from(change: Change) -> Self {
        Self::Own(OwnAsked::from(change))
    }
}

pub struct FontsApp {
    pub alone: Option<Alone>,
    pub pending_open: Option<PathBuf>,
    pub paths: Paths,
    pub system_fonts_dir: PathBuf,
    pub system_fonts_runner: SystemFontsRunner,
    pub language: String,
    pub text_scale: f64,
    pub width: f32,
    pub height: f32,
    pub is_unfolded: bool,
    pub is_seeking: bool,
    pub own: OwnSettings,
    pub icons: (Option<Picture>, Option<Picture>),
    pub families: Rc<Vec<Family>>,
    pub disabled_count: usize,
    pub user_count: usize,
    pub total_styles: usize,
    pub kind_counts: [usize; 7],
    pub kind_samples: [Option<String>; 7],
    pub duplicates: Vec<Duplicate>,
    pub is_loading: bool,
    pub kept: Kept,
    pub synced_opened: Option<String>,
    pub filters: Filters,
    pub filtered: Filtered,
    pub scripts: Vec<Script>,
    pub features_all: Vec<vde_faces::Feature>,
    pub axis_values: BTreeMap<[u8; 4], f32>,
    pub show_all_axes: bool,
    pub active_features: BTreeMap<[u8; 4], bool>,
    pub active_style_index: Option<usize>,
    pub letter_query: String,
    pub letters: Rc<Vec<Letter>>,
    pub selected_letter: usize,
    pub hovered_letter: Option<usize>,
    pub hovered_letter_rect: Rc<Cell<Rect>>,
    pub letter_columns: Rc<Cell<usize>>,
    pub install_dialog: Option<InstallDialog>,
    pub licence_dialog: Option<(String, String)>,
    pub undo_trash: Option<TrashedUndo>,
    pub protected_families: Vec<String>,
    pub usual_families: Vec<String>,
    pub installed_families: Rc<HashSet<String>>,
    pub shaper: Rc<RefCell<Option<Fonts>>>,
    pub stop_load: Arc<AtomicBool>,
    pub stop_inspect: Arc<AtomicBool>,
    pub shaped_count: Rc<Cell<usize>>,
    pub saver: Option<KeptSaver>,
    pub auto_load: bool,
}

impl Default for FontsApp {
    fn default() -> Self {
        Self::with_paths(Paths::from_environment(), Kept::default(), None)
    }
}

impl FontsApp {
    pub fn to_be_served(alone: Option<Alone>, open_path: Option<PathBuf>) -> Self {
        let kept = Kept::load();
        let mut app = Self::with_paths(Paths::from_environment(), kept, kept_state_path());

        app.alone = alone;
        app.pending_open = open_path;
        app.auto_load = true;
        app
    }

    pub fn with_paths(paths: Paths, kept: Kept, state_path: Option<PathBuf>) -> Self {
        let saver = state_path.map(KeptSaver::start);
        let language = vde_words::spoken().code().to_owned();

        Self {
            alone: None,
            pending_open: None,
            paths,
            system_fonts_dir: PathBuf::from(SYSTEM_FONTS_ROOT),
            system_fonts_runner: Arc::new(fonts_does),
            language,
            text_scale: 1.0,
            width: WINDOW_WIDTH as f32,
            height: WINDOW_HEIGHT as f32,
            is_unfolded: false,
            is_seeking: false,
            own: OwnSettings::new(),
            icons: (None, None),
            families: Rc::new(Vec::new()),
            disabled_count: 0,
            user_count: 0,
            total_styles: 0,
            kind_counts: [0; 7],
            kind_samples: std::array::from_fn(|_| None),
            duplicates: Vec::new(),
            is_loading: false,
            kept,
            synced_opened: None,
            filters: Filters::default(),
            filtered: Filtered::default(),
            scripts: Vec::new(),
            features_all: Vec::new(),
            axis_values: BTreeMap::new(),
            show_all_axes: false,
            active_features: BTreeMap::new(),
            active_style_index: None,
            letter_query: String::new(),
            letters: Rc::default(),
            selected_letter: 0,
            hovered_letter: None,
            hovered_letter_rect: Rc::new(Cell::new(Rect::default())),
            letter_columns: Rc::new(Cell::new(1)),
            install_dialog: None,
            licence_dialog: None,
            undo_trash: None,
            protected_families: Vec::new(),
            usual_families: Vec::new(),
            installed_families: Rc::default(),
            shaper: Rc::new(RefCell::new(None)),
            stop_load: Arc::new(AtomicBool::new(false)),
            stop_inspect: Arc::new(AtomicBool::new(false)),
            shaped_count: Rc::new(Cell::new(0)),
            saver,
            auto_load: false,
        }
    }

    pub fn text_share(&self) -> f32 {
        self.text_scale as f32
    }

    pub fn grown(&self, wide: f32) -> f32 {
        const GROWS_BY: f32 = 0.5;

        (wide * (1.0 + (self.text_share() - 1.0).max(0.0) * GROWS_BY)).round()
    }

    pub fn is_narrow(&self) -> bool {
        self.width > 0.0 && self.width < self.grown(FOLDS_BELOW)
    }

    pub fn set_families(&mut self, families: Vec<Family>) {
        let mut disabled_count = 0_usize;
        let mut user_count = 0_usize;
        let mut total_styles = 0_usize;
        let mut kind_counts = [0_usize; 7];
        let mut kind_samples: [Option<String>; 7] = std::array::from_fn(|_| None);

        for family in &families {
            if family.is_disabled() {
                disabled_count += 1;
            }

            if family.origin == Origin::User {
                user_count += 1;
            }

            total_styles += family.style_count().max(1);

            if let Some(slot) = kind_slot(family.kind) {
                kind_counts[slot] += 1;

                if family.kind != Kind::Symbols
                    && kind_samples[slot].is_none()
                    && !family.is_disabled()
                    && self.can_draw_family(family)
                {
                    kind_samples[slot] = Some(family.name.clone());
                }
            }
        }

        let library = Library {
            families,
            disabled_count,
            failed_files: Vec::new(),
        };

        self.duplicates = library.duplicates();
        self.disabled_count = disabled_count;
        self.user_count = user_count;
        self.total_styles = total_styles;
        self.kind_counts = kind_counts;
        self.kind_samples = kind_samples;
        self.scripts = available_scripts(&library.families);
        self.features_all = available_features(&library.families);
        self.families = Rc::new(library.families);
        self.recompute_filtered();
        self.sync_opened_if_changed();
    }

    pub fn is_searching(&self) -> bool {
        self.is_seeking || !self.filters.query.trim().is_empty()
    }

    fn seeks(&mut self, desk: &mut Desk<Message>) {
        self.own.leave();
        self.is_unfolded = false;
        self.is_seeking = true;

        if self.filters.page == SidePage::Duplicates {
            self.filters.page = SidePage::All;
            self.recompute_filtered();
        }

        desk.give_the_keys_to_a_field(SEARCH_KEY);
    }

    pub fn recompute_filtered(&mut self) {
        self.filtered = self.filters.apply(&self.families, &self.kept.sample);
    }

    pub fn kind_count(&self, kind: Kind) -> usize {
        kind_slot(kind).map_or(0, |slot| self.kind_counts[slot])
    }

    pub fn kind_sample(&self, kind: Kind) -> Option<&str> {
        kind_slot(kind).and_then(|slot| self.kind_samples[slot].as_deref())
    }

    pub fn visible_side_pages(&self) -> Vec<SidePage> {
        let mut pages = vec![
            SidePage::All,
            SidePage::InstalledByYou,
            SidePage::TurnedOff,
            SidePage::Duplicates,
        ];

        for kind in [
            Kind::SansSerif,
            Kind::Serif,
            Kind::Monospace,
            Kind::Display,
            Kind::Handwriting,
            Kind::Symbols,
        ] {
            pages.push(SidePage::Kind(kind));
        }

        if self.kind_count(Kind::Other) > 0 {
            pages.push(SidePage::Kind(Kind::Other));
        }

        pages
    }

    pub fn family_by_name(&self, name: &str) -> Option<&Family> {
        self.families.iter().find(|family| family.name == name)
    }

    pub fn opened_family(&self) -> Option<&Family> {
        self.kept
            .opened
            .as_deref()
            .and_then(|name| self.family_by_name(name))
    }

    pub fn pinned_family(&self) -> Option<&Family> {
        self.kept
            .pinned
            .as_deref()
            .and_then(|name| self.family_by_name(name))
    }

    pub fn can_draw_family(&self, family: &Family) -> bool {
        if !self.installed_families.is_empty() && self.installed_families.contains(&family.name) {
            return true;
        }

        family.styles.iter().any(|style| style.path.is_file())
    }

    pub fn can_draw_family_name(&self, name: &str) -> bool {
        self.installed_families.contains(name)
            || self
                .family_by_name(name)
                .is_some_and(|family| self.can_draw_family(family))
    }

    pub fn is_protected_family(&self, family: &Family) -> bool {
        menu::is_protected(family, &self.protected_families)
    }

    pub fn system_remove_targets_for_paths(&self, paths: &[PathBuf]) -> Option<Vec<FontToRemove>> {
        menu::system_files_to_remove(paths, &self.system_fonts_dir)
    }

    pub fn system_remove_targets(&self, family: &Family) -> Option<Vec<FontToRemove>> {
        menu::system_font_to_remove(family, &self.system_fonts_dir)
    }

    pub fn can_remove_family(&self, family: &Family) -> bool {
        menu::can_be_removed(family, &self.protected_families, &self.system_fonts_dir)
    }

    pub fn shared_collection_families(&self, family: &Family) -> Vec<String> {
        let paths: HashSet<&PathBuf> = family.styles.iter().map(|style| &style.path).collect();
        let mut others = Vec::new();

        for candidate in self.families.iter() {
            if candidate.name == family.name {
                continue;
            }

            if candidate
                .styles
                .iter()
                .any(|style| paths.contains(&style.path))
            {
                others.push(candidate.name.clone());
            }
        }

        others
    }

    pub fn current_axes_slice(&self) -> Arc<[([u8; 4], f32)]> {
        let Some(family) = self.opened_family() else {
            return Arc::default();
        };

        if !family.is_variable || self.axis_values.is_empty() {
            return Arc::default();
        }

        let pairs: Vec<([u8; 4], f32)> = self
            .axis_values
            .iter()
            .map(|(tag, value)| (*tag, *value))
            .collect();

        Arc::from(pairs)
    }

    pub fn current_features_slice(&self) -> Arc<[([u8; 4], u16)]> {
        let pairs: Vec<([u8; 4], u16)> = self
            .active_features
            .iter()
            .filter_map(|(tag, enabled)| enabled.then_some((*tag, 1_u16)))
            .collect();

        Arc::from(pairs)
    }

    pub fn axes_are_modified(&self) -> bool {
        let Some(family) = self.opened_family() else {
            return false;
        };

        family.axes.iter().any(|axis| {
            self.axis_values
                .get(&axis.tag)
                .is_some_and(|value| (*value - axis.default).abs() > 0.01)
        })
    }

    fn sync_opened_if_changed(&mut self) {
        let current = self.opened_family().map(|family| family.name.clone());

        if current != self.synced_opened {
            self.sync_opened_controls();
        }
    }

    pub fn sync_opened_controls(&mut self) {
        self.axis_values.clear();
        self.active_features.clear();
        self.active_style_index = None;
        self.show_all_axes = false;
        self.letter_query.clear();
        self.selected_letter = 0;
        self.hovered_letter = None;

        let Some(family) = self.opened_family().cloned() else {
            self.synced_opened = None;
            self.letters = Rc::default();
            return;
        };

        self.synced_opened = Some(family.name.clone());

        for axis in &family.axes {
            self.axis_values.insert(axis.tag, axis.default);
        }

        if family
            .features
            .iter()
            .any(|feature| feature.tag == *b"liga")
        {
            self.active_features.insert(*b"liga", true);
        }

        self.refresh_letters();
    }

    fn refresh_letters(&mut self) {
        let Some(family) = self.opened_family() else {
            self.letters = Rc::default();
            self.selected_letter = 0;
            self.hovered_letter = None;
            return;
        };

        let mut found = search_letters(&family.codepoints, &self.letter_query);

        if self.letter_query.trim().is_empty() {
            found.retain(|letter| !letter.ch.is_whitespace() && !letter.ch.is_control());
        }

        self.letters = Rc::new(found);

        if self.selected_letter >= self.letters.len() {
            self.selected_letter = 0;
        }

        if self
            .hovered_letter
            .is_some_and(|index| index >= self.letters.len())
        {
            self.hovered_letter = None;
        }
    }

    fn schedule_save(&self) {
        if let Some(saver) = &self.saver {
            saver.schedule(self.kept.clone());
        }
    }

    fn start_loading(&mut self, desk: &mut Desk<Message>) {
        self.stop_load.store(true, Ordering::Relaxed);
        self.stop_load = Arc::new(AtomicBool::new(false));
        self.is_loading = true;
        worker::spawn_load(
            self.paths.clone(),
            self.language.clone(),
            Arc::clone(&self.stop_load),
            desk.post(),
        );
    }

    fn start_inspect(&mut self, path: PathBuf, desk: &mut Desk<Message>) {
        self.stop_inspect.store(true, Ordering::Relaxed);
        self.stop_inspect = Arc::new(AtomicBool::new(false));
        worker::spawn_inspect(
            path,
            (*self.families).clone(),
            self.language.clone(),
            Arc::clone(&self.stop_inspect),
            desk.post(),
        );
    }

    pub fn line_menu(&self, family: &Family) -> Menus<Message> {
        let is_pinned = self.kept.pinned.as_deref() == Some(family.name.as_str());
        let family = family.clone();
        let protected = self.protected_families.clone();
        let system_fonts_dir = self.system_fonts_dir.clone();

        Rc::new(move || menu::of_a_font(&family, is_pinned, &protected, &system_fonts_dir))
    }

    pub fn move_letter_selection(&mut self, key: Key) -> bool {
        if self.kept.opened.is_none() || self.kept.tab != Tab::Letters || self.letters.is_empty() {
            return false;
        }

        let count = self.letters.len();
        let columns = self.letter_columns.get().max(1);

        let next = match key {
            Key::Left => self.selected_letter.saturating_sub(1),
            Key::Right => (self.selected_letter + 1).min(count - 1),
            Key::Up => self.selected_letter.saturating_sub(columns),
            Key::Down => (self.selected_letter + columns).min(count - 1),
            Key::Home => 0,
            Key::End => count - 1,
            _ => return false,
        };

        self.selected_letter = next;
        true
    }

    fn step_side_page(&mut self, delta: isize) -> bool {
        let pages = self.visible_side_pages();
        let Some(current) = pages.iter().position(|page| *page == self.filters.page) else {
            return false;
        };
        let Some(next) = current.checked_add_signed(delta) else {
            return false;
        };

        let Some(&target) = pages.get(next) else {
            return false;
        };

        self.own.leave();
        self.filters.page = target;
        self.recompute_filtered();
        true
    }

    fn refresh_protected_families(&mut self, settings: &Settings) {
        let mut protected = self.usual_families.clone();
        let own_text = settings.text_of(&own_name());

        for candidate in [
            settings.text.font.as_deref(),
            settings.text.fixed_font.as_deref(),
            own_text.font.as_deref(),
            own_text.fixed_font.as_deref(),
        ]
        .into_iter()
        .flatten()
        {
            if !candidate.is_empty()
                && !protected
                    .iter()
                    .any(|known| known.eq_ignore_ascii_case(candidate))
            {
                protected.push(candidate.to_owned());
            }
        }

        self.protected_families = protected;
    }

    fn start_trash_user_family(&mut self, family: &Family, desk: &mut Desk<Message>) {
        let also_removed = self.shared_collection_families(family);
        let mut files: Vec<PathBuf> = family
            .styles
            .iter()
            .map(|style| style.path.clone())
            .collect();

        files.sort();
        files.dedup();
        worker::spawn_trash_user_files(
            self.paths.clone(),
            family.name.clone(),
            files,
            also_removed,
            false,
            desk.post(),
        );
    }

    fn trash_or_ask(&mut self, family: &Family, desk: &mut Desk<Message>) {
        let others = self.shared_collection_families(family);

        if others.is_empty() {
            self.start_trash_user_family(family, desk);
            return;
        }

        let others: Vec<String> = others
            .iter()
            .map(|other| sanitize_text(other, MAX_DISPLAY_CHARS))
            .collect();
        let question = Question::new(
            words::remove_question(sanitize_text(&family.name, MAX_DISPLAY_CHARS)),
            words::remove_about_collection(others.join(", ")),
            words::remove_confirm(),
            Message::ConfirmRemove(family.name.clone()),
        )
        .deletes();

        desk.ask(question);
    }

    fn ask_remove_system_family(
        &self,
        family: &Family,
        message: Message,
        desk: &mut Desk<Message>,
    ) {
        let others = self.shared_collection_families(family);
        let about = if others.is_empty() {
            words::remove_system_question_about().to_owned()
        } else {
            let joined: Vec<String> = others
                .iter()
                .map(|other| sanitize_text(other, MAX_DISPLAY_CHARS))
                .collect();

            words::remove_system_question_about_collection(joined.join(", "))
        };
        let question = Question::new(
            words::remove_question(sanitize_text(&family.name, MAX_DISPLAY_CHARS)),
            about,
            words::remove_system_confirm(),
            message,
        )
        .deletes();

        desk.ask(question);
    }

    fn handle_removed(&mut self, removed: Removed, desk: &mut Desk<Message>) {
        let Removed {
            family,
            also_removed,
            files,
            is_one_copy,
            binned,
            is_system,
            outcome,
        } = removed;

        match outcome {
            Ok(()) => {
                let previous_families = (*self.families).clone();
                let removed_set: HashSet<&Path> = files.iter().map(PathBuf::as_path).collect();

                if is_one_copy {
                    let mut remaining = Vec::with_capacity(self.families.len());

                    for entry in self.families.iter() {
                        let mut updated = entry.clone();

                        updated
                            .styles
                            .retain(|style| !removed_set.contains(style.path.as_path()));

                        if !updated.styles.is_empty() {
                            remaining.push(updated);
                        }
                    }

                    self.set_families(remaining);
                } else {
                    let mut gone: HashSet<String> = also_removed.into_iter().collect();

                    gone.insert(family.clone());

                    if self
                        .kept
                        .opened
                        .as_deref()
                        .is_some_and(|opened| gone.contains(opened))
                    {
                        self.kept.opened = None;
                        self.sync_opened_controls();
                    }

                    if self
                        .kept
                        .pinned
                        .as_deref()
                        .is_some_and(|pinned| gone.contains(pinned))
                    {
                        self.kept.pinned = None;
                    }

                    let remaining: Vec<Family> = self
                        .families
                        .iter()
                        .filter(|item| !gone.contains(&item.name))
                        .cloned()
                        .collect();

                    self.set_families(remaining);
                    self.schedule_save();
                }

                let safe_name = sanitize_text(&family, MAX_DISPLAY_CHARS);

                if is_system {
                    desk.say(words::removed_system_notice(safe_name));
                } else if !binned.is_empty() {
                    self.undo_trash = Some(TrashedUndo {
                        family: safe_name.clone(),
                        binned,
                        previous_families,
                    });
                    desk.announce(words::removed_notice(safe_name));
                } else {
                    desk.say(words::removed_notice(safe_name));
                }
            }

            Err(reason) => {
                desk.say(words::remove_failed(
                    sanitize_text(&family, MAX_DISPLAY_CHARS),
                    reason,
                ));

                if self.auto_load {
                    self.start_loading(desk);
                }
            }
        }
    }
}

pub fn sentence_case_unicode_name(raw: &str) -> String {
    if raw.starts_with("U+") || raw.is_empty() {
        return raw.to_owned();
    }

    let is_small = raw.split(' ').any(|word| word == "SMALL");
    let words: Vec<String> = raw
        .split(' ')
        .enumerate()
        .map(|(place, word)| {
            let is_lone_letter = word.chars().count() == 1;

            if place == 0 {
                let (first, rest) = word.split_at(word.chars().next().map_or(0, char::len_utf8));

                first.to_uppercase() + &rest.to_lowercase()
            } else if is_lone_letter && !is_small {
                word.to_owned()
            } else {
                word.to_lowercase()
            }
        })
        .collect();

    words.join(" ")
}

const fn kind_slot(kind: Kind) -> Option<usize> {
    match kind {
        Kind::SansSerif => Some(0),
        Kind::Serif => Some(1),
        Kind::Monospace => Some(2),
        Kind::Display => Some(3),
        Kind::Handwriting => Some(4),
        Kind::Symbols => Some(5),
        Kind::Other => Some(6),
    }
}

impl App for FontsApp {
    type Message = Message;

    fn title(&self) -> String {
        words::fonts().to_owned()
    }

    fn icon(&self) -> Option<Picture> {
        self.icons.0.clone()
    }

    fn about(&self) -> Option<About> {
        Some(About {
            name: words::fonts(),
            sentence: words::fonts_about(),
            picture: self.icons.1.clone(),
        })
    }

    fn size(&self) -> Size {
        Size {
            width: WINDOW_WIDTH,
            height: WINDOW_HEIGHT,
        }
    }

    fn least_size(&self) -> Size {
        Size {
            width: 420,
            height: 440,
        }
    }

    fn is_fitted(&mut self, width: f32, height: f32) -> bool {
        let has_changed =
            (self.width.to_bits(), self.height.to_bits()) != (width.to_bits(), height.to_bits());

        self.width = width;
        self.height = height;
        has_changed
    }

    fn begin(&mut self, desk: &mut Desk<Self::Message>) {
        let post = desk.post();

        thread::spawn(move || {
            let small = own_icons::drawn(own_icons::FONTS, 18, None);
            let large = own_icons::drawn(own_icons::FONTS, 128, None);

            post.send(Message::OwnIcons(small, large));
        });

        let fonts = Fonts::default();
        let (plain, fixed) = fonts.usual_families();

        self.usual_families = [plain, fixed]
            .into_iter()
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
            .collect();

        if self.installed_families.is_empty() {
            self.installed_families = Rc::new(fonts.families().into_iter().collect());
        }

        self.shaper = Rc::new(RefCell::new(Some(fonts)));

        let now_settings = self.own.now().clone();

        self.refresh_protected_families(&now_settings);

        if let Some(alone) = self.alone.take() {
            let post = desk.post();

            alone.hears(move |asked| {
                post.send(Message::Raised(asked.said, asked.token));
                true
            });
        }

        if self.auto_load {
            self.start_loading(desk);
        }

        if let Some(path) = self.pending_open.take() {
            self.start_inspect(path, desk);
        }
    }

    fn settled(&mut self, settings: &Settings, desk: &mut Desk<Self::Message>) {
        self.own.settled(settings);
        self.language = vde_words::spoken().code().to_owned();
        self.text_scale = settings.text_of(&own_name()).share();
        self.refresh_protected_families(settings);
        desk.renew_the_commands();
    }

    fn commands(&self) -> Vec<Command<Self::Message>> {
        let mut commands = self.own.commands();

        if self.own.is_in_front() {
            return commands;
        }

        commands.push(
            Command::new(
                Icon::Plus,
                words::install_fonts_ellipsis(),
                Message::ChooseToInstall,
            )
            .on(Chord::new(Modifiers::CONTROL, Key::Letter('o'))),
        );

        if let Some(family) = self.opened_family() {
            let is_pinned = self.kept.pinned.as_deref() == Some(family.name.as_str());

            commands.push(
                Command::new(
                    Icon::Pin,
                    if is_pinned {
                        words::unpin()
                    } else {
                        words::pin_to_top()
                    },
                    if is_pinned {
                        Message::Unpin
                    } else {
                        Message::Pin(family.name.clone())
                    },
                )
                .on(Chord::new(Modifiers::CONTROL, Key::Letter('p'))),
            );
        }

        commands
    }

    fn has_settings(&self) -> bool {
        true
    }

    fn opens_its_settings(&self) -> Option<Self::Message> {
        (!self.own.is_in_front()).then_some(Message::Own(OwnAsked::Open))
    }

    fn leaf(&self, name: &str) -> Option<Leaf<Self::Message>> {
        self.own.leaf(name)
    }

    fn leaf_turned(
        &mut self,
        _name: &'static str,
        _is_open: bool,
        _desk: &mut Desk<Self::Message>,
    ) {
        self.own.leaf_turned();
    }

    fn dialog(&self) -> Option<Dialog<Self::Message>> {
        if let Some(install) = &self.install_dialog {
            return Some(view::install_dialog(self, install));
        }

        if let Some((title, text)) = &self.licence_dialog {
            let view = Element::around(
                16.0,
                12.0,
                Element::Several(
                    Way::Down,
                    vec![
                        Element::no_taller_than(
                            340.0,
                            "licence-text",
                            Element::prose(text.clone(), Tone::Plain),
                        ),
                        Element::gap(12.0),
                        Element::answers(vec![Element::main_button(
                            words::close(),
                            Message::CloseLicence,
                        )]),
                    ],
                ),
            );

            return Some(Dialog {
                title: title.clone(),
                icon: Icon::Info,
                view,
                wide: 540.0,
                tall: 440.0,
                closed: Message::CloseLicence,
            });
        }

        None
    }

    fn hears(
        &mut self,
        input: Input<'_>,
        _whole: Rect,
        _measure: &Measure,
        desk: &mut Desk<Self::Message>,
    ) -> Heeded {
        let Input::Key(KeyEvent {
            key,
            modifiers,
            stroke: Stroke::Press,
            ..
        }) = input
        else {
            return Heeded::Not;
        };

        let is_writing = matches!(desk.who_has_the_keys(), Keys::Field(_));
        let is_searching =
            matches!(desk.who_has_the_keys(), Keys::Field(field) if field == SEARCH_KEY);

        if *key == Key::Escape {
            if self.install_dialog.is_some() {
                self.install_dialog = None;
                return Heeded::Anew;
            }

            if self.licence_dialog.is_some() {
                self.licence_dialog = None;
                return Heeded::Anew;
            }

            if is_searching && self.is_searching() {
                self.is_seeking = false;
                self.filters.query.clear();
                self.recompute_filtered();
                desk.give_the_keys_to_a_field(SAMPLE_KEY);
                return Heeded::Anew;
            }

            if self.is_unfolded {
                self.is_unfolded = false;
                return Heeded::Anew;
            }

            if self.own.is_in_front() {
                self.own.leave();
                return Heeded::Anew;
            }

            if self.kept.opened.is_some() {
                self.kept.opened = None;
                self.sync_opened_controls();
                self.schedule_save();
                return Heeded::Anew;
            }
        }

        if *modifiers == Modifiers::CONTROL && *key == Key::Letter('f') {
            self.seeks(desk);
            return Heeded::Anew;
        }

        if *modifiers == Modifiers::CONTROL
            && *key == Key::Letter('z')
            && !is_writing
            && self.undo_trash.is_some()
        {
            self.update(Message::UndoTrash, desk);
            return Heeded::Anew;
        }

        if *modifiers == Modifiers::NONE && !is_writing && self.move_letter_selection(*key) {
            return Heeded::Anew;
        }

        if *modifiers == Modifiers::NONE
            && !is_writing
            && matches!(key, Key::Up | Key::Down)
            && self.kept.opened.is_none()
            && self.step_side_page(if *key == Key::Up { -1 } else { 1 })
        {
            return Heeded::Anew;
        }

        if *modifiers == Modifiers::CONTROL && *key == Key::Letter('c') && !is_writing {
            if self.kept.opened.is_some()
                && self.kept.tab == Tab::Letters
                && let Some(letter) = self.letters.get(self.selected_letter)
            {
                desk.copy(letter.ch.to_string());
                return Heeded::Anew;
            }

            if let Some(opened) = self.kept.opened.clone() {
                desk.copy(opened);
                return Heeded::Anew;
            }
        }

        if *modifiers == Modifiers::CONTROL
            && *key == Key::Letter('p')
            && let Some(opened) = self.kept.opened.clone()
        {
            if self.kept.pinned.as_deref() == Some(opened.as_str()) {
                self.update(Message::Unpin, desk);
            } else {
                self.update(Message::Pin(opened), desk);
            }

            return Heeded::Anew;
        }

        if *modifiers == Modifiers::NONE
            && *key == Key::Delete
            && !is_writing
            && let Some(opened) = self.kept.opened.clone()
        {
            self.update(Message::AskRemove(opened), desk);
            return Heeded::Anew;
        }

        Heeded::Not
    }

    fn update(&mut self, message: Self::Message, desk: &mut Desk<Self::Message>) {
        match message {
            Message::OwnIcons(small, large) => self.icons = (small, large),

            Message::Worker(event) => match event {
                WorkerEvent::Batch(batch) => {
                    if self.families.is_empty() {
                        self.set_families(batch);
                    } else {
                        let mut merged = (*self.families).clone();

                        let mut existing: HashSet<String> =
                            merged.iter().map(|family| family.name.clone()).collect();

                        for family in batch {
                            if existing.insert(family.name.clone()) {
                                merged.push(family);
                            }
                        }

                        merged.sort_by_key(|family| family.name.to_lowercase());
                        self.set_families(merged);
                    }
                }

                WorkerEvent::Loaded(library) => {
                    let is_first = self.families.is_empty();

                    self.is_loading = false;
                    self.set_families(library.families);

                    if let Some(opened) = self.kept.opened.as_ref().filter(|_| is_first) {
                        desk.bring_into_view(view::card_of(opened));
                    }
                }

                WorkerEvent::LoadFailed(reason) => {
                    self.is_loading = false;
                    desk.say(format!("{} {reason}", words::load_failed()));
                }

                WorkerEvent::Inspected { plan, previews } => {
                    self.install_dialog = Some(InstallDialog::from_plan(*plan).showing(previews));
                }

                WorkerEvent::InspectFailed { name, reason } => {
                    desk.say(words::inspect_failed(name, reason));
                }

                WorkerEvent::Installed(report) => {
                    self.install_dialog = None;

                    let failed_count = report.failed.len() as u64;

                    if report.installed > 0 && failed_count == 0 {
                        desk.say(words::install_done(report.installed));
                        self.start_loading(desk);
                    } else if report.installed > 0 && failed_count == 1 {
                        if let Some((file_name, reason)) = report.failed.first() {
                            desk.say(words::install_partial_one(
                                report.installed,
                                sanitize_text(file_name, MAX_DISPLAY_CHARS),
                                reason,
                            ));
                        }

                        self.start_loading(desk);
                    } else if report.installed > 0 {
                        if let Some((file_name, reason)) = report.failed.first() {
                            desk.say(words::install_partial_many(
                                failed_count,
                                report.installed,
                                sanitize_text(file_name, MAX_DISPLAY_CHARS),
                                reason,
                            ));
                        } else {
                            desk.say(words::install_partial(failed_count, report.installed));
                        }

                        self.start_loading(desk);
                    } else if let Some((file_name, reason)) = report.failed.first() {
                        desk.say(words::install_failed_one(
                            sanitize_text(file_name, MAX_DISPLAY_CHARS),
                            reason,
                        ));
                    } else {
                        desk.say(words::install_none_chosen());
                    }
                }

                WorkerEvent::InstallDismissed => {
                    if let Some(dialog) = &mut self.install_dialog {
                        dialog.is_installing = false;
                    }
                }

                WorkerEvent::InstallSystemFailed(reason) => {
                    if let Some(dialog) = &mut self.install_dialog {
                        dialog.is_installing = false;
                    }

                    desk.say(words::install_failed_system(reason));
                }

                WorkerEvent::DisabledSet {
                    family,
                    disabled,
                    outcome,
                } => match outcome {
                    Ok(()) => {
                        let mut updated = (*self.families).clone();

                        if let Some(entry) = updated.iter_mut().find(|item| item.name == family) {
                            entry.off = if disabled { Off::ByUs } else { Off::On };
                        }

                        self.set_families(updated);
                    }

                    Err(reason) => {
                        desk.say(words::disable_failed(
                            sanitize_text(&family, MAX_DISPLAY_CHARS),
                            reason,
                        ));
                    }
                },

                WorkerEvent::Removed(removed) => self.handle_removed(removed, desk),
                WorkerEvent::RemovalDismissed => {}

                WorkerEvent::Restored {
                    family,
                    families,
                    outcome,
                } => match outcome {
                    Ok(()) => {
                        self.set_families(families);
                        desk.say(words::restored_notice(family));

                        if self.auto_load {
                            self.start_loading(desk);
                        }
                    }

                    Err(reason) => {
                        desk.say(words::restore_failed(family, reason));
                    }
                },
            },

            Message::TypedSample(text) => {
                self.kept.sample = text;
                self.recompute_filtered();
                self.schedule_save();
            }

            Message::SizedSample(value) => {
                self.kept.size = (value.round() as u32).clamp(MIN_SIZE, MAX_SIZE);
                self.schedule_save();
            }

            Message::SelectPage(page) => {
                self.own.leave();
                self.is_unfolded = false;
                self.filters.page = page;
                self.recompute_filtered();
            }

            Message::SetScript(script) => {
                self.filters.script = script;
                self.recompute_filtered();
            }

            Message::ToggleVariableOnly => {
                self.filters.variable_only = !self.filters.variable_only;
                self.recompute_filtered();
            }

            Message::SetFeature(feature) => {
                self.filters.feature = feature;
                self.recompute_filtered();
            }

            Message::SearchedFonts(query) => {
                self.own.leave();
                self.filters.query = query;
                self.recompute_filtered();
            }

            Message::ClearFilters => {
                self.filters = Filters::default();
                self.recompute_filtered();
            }

            Message::ShowAllKinds => {
                self.filters.page = SidePage::All;
                self.recompute_filtered();
            }

            Message::Seeks => {
                self.seeks(desk);
            }

            Message::Unfolds => {
                self.own.leave();
                self.is_unfolded = true;
            }

            Message::ShowsWhatIsFound => {
                desk.give_the_keys_to_a_field(SAMPLE_KEY);
            }

            Message::ToggleOpen(name) => {
                if self.kept.opened.as_deref() == Some(name.as_str()) {
                    self.kept.opened = None;
                } else {
                    desk.bring_into_view(view::card_of(&name));
                    self.kept.opened = Some(name);
                }

                self.sync_opened_controls();
                self.schedule_save();
                desk.renew_the_commands();
            }

            Message::SelectTab(tab) => {
                self.kept.tab = tab;
                self.hovered_letter = None;

                if let Some(opened) = &self.kept.opened {
                    desk.bring_into_view(view::card_of(opened));
                }

                if tab == Tab::Letters {
                    desk.give_the_keys_to_an_area(view::TABS);
                }

                self.schedule_save();
            }

            Message::Pin(name) => {
                self.kept.pinned = Some(name);
                self.schedule_save();
                desk.renew_the_commands();
            }

            Message::Unpin => {
                self.kept.pinned = None;
                self.schedule_save();
                desk.renew_the_commands();
            }

            Message::SetAxis(tag, value) => {
                self.axis_values.insert(tag, value as f32);
                self.active_style_index = None;
            }

            Message::ResetAxes => {
                if let Some(family) = self.opened_family().cloned() {
                    for axis in &family.axes {
                        self.axis_values.insert(axis.tag, axis.default);
                    }

                    self.active_style_index = None;
                }
            }

            Message::ToggleMoreAxes => {
                self.show_all_axes = !self.show_all_axes;
            }

            Message::ToggleFeature(tag) => {
                let entry = self.active_features.entry(tag).or_insert(false);

                *entry = !*entry;
            }

            Message::ApplyNamedStyle(index) => {
                if let Some(family) = self.opened_family().cloned()
                    && let Some(style) = family.named_styles.get(index)
                {
                    for (tag, value) in &style.coordinates {
                        self.axis_values.insert(*tag, *value);
                    }

                    self.active_style_index = Some(index);
                }
            }

            Message::SelectStaticStyle(index) => {
                self.active_style_index = Some(index);
            }

            Message::SearchLetters(query) => {
                self.letter_query = query;
                self.refresh_letters();
            }

            Message::HoverLetter(index) => {
                self.hovered_letter = index.filter(|i| *i < self.letters.len());
            }

            Message::ClickLetter(index) => {
                if let Some(letter) = self.letters.get(index) {
                    self.selected_letter = index;
                    desk.copy(letter.ch.to_string());
                    desk.say(words::copied_letter(
                        format!("{:04X}", letter.code),
                        letter.ch.to_string(),
                    ));
                }
            }

            Message::CopyLetterAt(index) => {
                if let Some(letter) = self.letters.get(index) {
                    self.selected_letter = index;
                    desk.copy(letter.ch.to_string());
                    desk.say(words::copied_letter(
                        format!("{:04X}", letter.code),
                        letter.ch.to_string(),
                    ));
                }
            }

            Message::CopyLetterCodeAt(index) => {
                if let Some(letter) = self.letters.get(index) {
                    let code = format!("{:04X}", letter.code);

                    self.selected_letter = index;
                    desk.copy(format!("U+{code}"));
                    desk.say(words::copied_letter_code(code));
                }
            }

            Message::CopyFamilyName(name) => {
                desk.copy(name);
            }

            Message::ToggleAvailable(name) => {
                let Some(family) = self.family_by_name(&name).cloned() else {
                    return;
                };

                if family.off == Off::ByOtherRule {
                    desk.say(words::turned_off_by_other());
                    return;
                }

                if self.is_protected_family(&family) {
                    desk.say(words::cannot_disable_interface());
                    return;
                }

                let disabled = !family.is_disabled();

                worker::spawn_set_disabled(
                    self.paths.clone(),
                    family.name.clone(),
                    family.all_names.clone(),
                    disabled,
                    desk.post(),
                );
            }

            Message::AskRemove(name) => {
                let Some(family) = self.family_by_name(&name).cloned() else {
                    return;
                };

                if self.is_protected_family(&family) {
                    desk.say(words::cannot_remove_interface());
                    return;
                }

                if family.origin == Origin::User {
                    self.trash_or_ask(&family, desk);
                    return;
                }

                if self.system_remove_targets(&family).is_none() {
                    desk.say(words::remove_system_about());
                    return;
                }

                self.ask_remove_system_family(
                    &family,
                    Message::ConfirmRemove(family.name.clone()),
                    desk,
                );
            }

            Message::ConfirmRemove(name) => {
                let Some(family) = self.family_by_name(&name).cloned() else {
                    return;
                };

                if self.is_protected_family(&family) {
                    desk.say(words::cannot_remove_interface());
                    return;
                }

                let also_removed = self.shared_collection_families(&family);

                if family.origin == Origin::System {
                    let Some(targets) = self.system_remove_targets(&family) else {
                        desk.say(words::remove_system_about());
                        return;
                    };
                    let removed_paths: Vec<PathBuf> = family
                        .styles
                        .iter()
                        .map(|style| style.path.clone())
                        .collect();

                    worker::spawn_remove_system_family(
                        Arc::clone(&self.system_fonts_runner),
                        family.name,
                        targets,
                        removed_paths,
                        also_removed,
                        false,
                        desk.post(),
                    );
                    return;
                }

                self.start_trash_user_family(&family, desk);
            }

            Message::RemoveDuplicateCopy(dup_index, copy_index) => {
                let Some(duplicate) = self.duplicates.get(dup_index).cloned() else {
                    return;
                };
                let Some(copy) = duplicate.copies.get(copy_index).cloned() else {
                    return;
                };

                if self
                    .family_by_name(&duplicate.family)
                    .is_some_and(|family| self.is_protected_family(family))
                {
                    desk.say(words::cannot_remove_interface());
                    return;
                }

                if copy.origin == Origin::User {
                    worker::spawn_trash_user_files(
                        self.paths.clone(),
                        duplicate.family,
                        copy.files,
                        Vec::new(),
                        true,
                        desk.post(),
                    );
                    return;
                }

                if self.system_remove_targets_for_paths(&copy.files).is_none() {
                    desk.say(words::remove_system_about());
                    return;
                }

                let question = Question::new(
                    words::remove_question(sanitize_text(&duplicate.family, MAX_DISPLAY_CHARS)),
                    words::remove_system_question_about().to_owned(),
                    words::remove_system_confirm(),
                    Message::ConfirmRemoveDuplicateCopy(dup_index, copy_index),
                )
                .deletes();

                desk.ask(question);
            }

            Message::ConfirmRemoveDuplicateCopy(dup_index, copy_index) => {
                let Some(duplicate) = self.duplicates.get(dup_index).cloned() else {
                    return;
                };
                let Some(copy) = duplicate.copies.get(copy_index).cloned() else {
                    return;
                };
                let Some(targets) = self.system_remove_targets_for_paths(&copy.files) else {
                    desk.say(words::remove_system_about());
                    return;
                };

                worker::spawn_remove_system_family(
                    Arc::clone(&self.system_fonts_runner),
                    duplicate.family,
                    targets,
                    copy.files,
                    Vec::new(),
                    true,
                    desk.post(),
                );
            }

            Message::UndoTrash => {
                let Some(undo) = self.undo_trash.take() else {
                    return;
                };

                worker::spawn_restore_trashed(
                    self.paths.clone(),
                    undo.family,
                    undo.binned,
                    undo.previous_families,
                    desk.post(),
                );
            }

            Message::DismissUndo => {
                self.undo_trash = None;
            }

            Message::ShowInFolder(name) => {
                if let Some(family) = self.family_by_name(&name)
                    && let Some(style) = family.styles.first()
                    && let Some(folder) = style.path.parent()
                {
                    let folder = folder.to_path_buf();

                    thread::spawn(move || {
                        let mimes = Mimes::load();
                        let openers = Openers::load();

                        if let Some(entry) = openers.of("inode/directory", &mimes).first() {
                            let _ = vde_programs::open(entry, &[folder], &[]);
                        }
                    });
                }
            }

            Message::OpenLicence(name) => {
                let Some(family) = self.family_by_name(&name) else {
                    return;
                };

                if let Some(text) = &family.about.licence_text
                    && !text.trim().is_empty()
                {
                    let heading = family.about.known_licence.map_or_else(
                        || words::license_heading().to_owned(),
                        |licence| licence.label().to_owned(),
                    );

                    self.licence_dialog = Some((heading, text.clone()));
                    return;
                }

                if let Some(url) = &family.about.licence_url {
                    self.update(Message::OpenUrl(url.clone()), desk);
                }
            }

            Message::CloseLicence => {
                self.licence_dialog = None;
            }

            Message::OpenUrl(raw) => {
                let Some(safe) = safe_http_url(&raw) else {
                    desk.say(words::link_blocked());
                    return;
                };

                thread::spawn(move || {
                    let mimes = Mimes::load();
                    let openers = Openers::load();
                    let scheme = if safe.starts_with("https://") {
                        "x-scheme-handler/https"
                    } else {
                        "x-scheme-handler/http"
                    };

                    if let Some(entry) = openers.of(scheme, &mimes).first() {
                        let _ = vde_programs::visit(entry, &safe, &[]);
                    }
                });
            }

            Message::ChooseToInstall => {
                let post = desk.post();

                thread::spawn(move || {
                    let mut rules: Vec<Rule> = FONTS_OPENED
                        .iter()
                        .map(|mime| Rule::OfAKind((*mime).to_owned()))
                        .collect();

                    rules.push(Rule::OfAKind("application/zip".to_owned()));

                    let choosing = Choosing {
                        title: words::choose_fonts().to_owned(),
                        sorts: vec![Sort {
                            name: words::font_files().to_owned(),
                            rules,
                        }],
                        ..Choosing::default()
                    };

                    if let Ok(Some(chosen)) = choosing.put(&Asked::default())
                        && let Some(path) = chosen.paths.into_iter().next()
                    {
                        post.send(Message::OpenPathToInstall(path));
                    }
                });
            }

            Message::OpenPathToInstall(path) => {
                self.start_inspect(path, desk);
            }

            Message::ToggleInstallCandidate(index) => {
                if let Some(dialog) = &mut self.install_dialog {
                    dialog.toggle_candidate(index);
                }
            }

            Message::SetInstallChoice(index, choice) => {
                if let Some(dialog) = &mut self.install_dialog {
                    dialog.set_choice(index, choice);
                }
            }

            Message::SetInstallScope(scope) => {
                if let Some(dialog) = &mut self.install_dialog {
                    dialog.scope = scope;
                }
            }

            Message::ConfirmInstall => {
                if let Some(dialog) = &mut self.install_dialog {
                    let (filtered_plan, filtered_choices) = dialog.filtered_for_install();

                    dialog.is_installing = true;
                    worker::spawn_install(
                        filtered_plan,
                        filtered_choices,
                        dialog.scope,
                        self.paths.clone(),
                        Arc::clone(&self.system_fonts_runner),
                        desk.post(),
                    );
                }
            }

            Message::CloseInstall => {
                self.install_dialog = None;
            }

            Message::Raised(said, token) => {
                if let Some(token) = token {
                    desk.come_forward(token);
                }

                if !said.is_empty() {
                    self.start_inspect(PathBuf::from(said), desk);
                }
            }

            Message::Own(asked) => {
                self.own.update(asked, desk);
                self.text_scale = self.own.share_of_the_text();
                desk.renew_the_commands();
            }
        }
    }

    fn view(&self) -> Element<Self::Message> {
        view::window(self)
    }
}

fn kept_state_path() -> Option<PathBuf> {
    crate::kept::state_path()
}
