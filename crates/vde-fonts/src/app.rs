use std::{
    cell::Cell,
    collections::{BTreeMap, HashSet},
    path::PathBuf,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

use vde_core::{Key, KeyEvent, Modifiers, Picture, Size, Stroke};
use vde_faces::{
    ConflictChoice, Family, InstallPlan, Kind, KnownLicence, Letter, Library, Off, Origin, Paths,
    Script, search_letters,
};
use vde_programs::{FONTS_OPENED, Mimes, Openers, own_icons};
use vde_toolkit::{
    Alone, App, Desk, Dialog, Element, Heading, Heeded, Input, Tone, Way,
    config::Settings,
    widgets::{Entry, Icon, Measure, Question, Rect},
};
use vde_work::{
    Asked, Choosing, FontFileOutcome, FontToRemove, FontsErrand, FontsTrouble, Rule,
    SYSTEM_FONTS_ROOT, Sort, fonts_does,
};

use crate::{
    filter::{
        FeatureFilter, Filtered, Filters, MAX_DISPLAY_CHARS, available_features, available_scripts,
        safe_http_url, sanitize_text,
    },
    install::{InstallDialog, InstallScope},
    kept::{Kept, KeptSaver, MAX_SIZE, MIN_SIZE, Tab},
    view, words, worker,
};

pub type SystemFontsRunner =
    Arc<dyn Fn(&FontsErrand) -> Result<Vec<FontFileOutcome>, FontsTrouble> + Send + Sync>;

const WINDOW_WIDTH: i32 = 1000;
const WINDOW_HEIGHT: i32 = 660;
const LETTER_COLUMNS_DEFAULT: usize = 20;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InstallReport {
    pub installed: u64,
    pub failed: Vec<(String, String)>,
}

#[derive(Clone, Debug)]
pub enum WorkerEvent {
    Batch(Vec<Family>),
    Loaded(Box<Library>),
    LoadFailed(String),
    Inspected(Box<InstallPlan>),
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
    Removed {
        family: String,
        also_removed: Vec<String>,
        is_system: bool,
        dismissed: bool,
        outcome: Result<(), String>,
    },
}

#[derive(Clone, Debug)]
pub enum Message {
    OwnIcon(Option<Picture>),
    Worker(WorkerEvent),
    TypedSample(String),
    SizedSample(f64),
    SetKind(Option<Kind>),
    SetScript(Option<Script>),
    SetFeature(FeatureFilter),
    SearchedFonts(String),
    ClearFilters,
    ShowAllKinds,
    ToggleOpen(String),
    SelectTab(Tab),
    Pin(String),
    Unpin,
    HoverLine(Option<String>),
    SetAxis([u8; 4], f64),
    ResetAxes,
    ToggleMoreAxes,
    ToggleFeature([u8; 4]),
    ApplyNamedStyle(usize),
    SelectStaticStyle(usize),
    SearchLetters(String),
    SelectLetter(usize),
    CopyLetter,
    CopyLetterCode,
    CopyFamilyName(String),
    ToggleAvailable(String),
    AskRemove(String),
    ConfirmRemove(String),
    ShowInFolder(String),
    OpenLicence(String),
    CloseLicence,
    OpenUrl(String),
    ChooseToInstall,
    OpenPathToInstall(PathBuf),
    SetInstallChoice(usize, ConflictChoice),
    SetInstallScope(InstallScope),
    ConfirmInstall,
    CloseInstall,
    OpenLineMenu(String),
    Raised(String, Option<String>),
}

pub struct FontsApp {
    pub alone: Option<Alone>,
    pub pending_open: Option<PathBuf>,
    pub paths: Paths,
    pub system_fonts_dir: PathBuf,
    pub system_fonts_runner: SystemFontsRunner,
    pub language: String,
    pub text_scale: f64,
    pub icon: Option<Picture>,
    pub families: Rc<Vec<Family>>,
    pub disabled_count: usize,
    pub is_loading: bool,
    pub kept: Kept,
    pub synced_opened: Option<String>,
    pub filters: Filters,
    pub filtered: Filtered,
    pub scripts: Vec<Script>,
    pub features_all: Vec<vde_faces::Feature>,
    pub hovered: Option<String>,
    pub axis_values: BTreeMap<[u8; 4], f32>,
    pub show_all_axes: bool,
    pub active_features: BTreeMap<[u8; 4], bool>,
    pub active_style_index: Option<usize>,
    pub letter_query: String,
    pub letters: Vec<Letter>,
    pub selected_letter: usize,
    pub letter_columns: usize,
    pub install_dialog: Option<InstallDialog>,
    pub licence_dialog: Option<(String, String)>,
    pub protected_families: Vec<String>,
    pub installed_families: HashSet<String>,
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
            icon: None,
            families: Rc::new(Vec::new()),
            disabled_count: 0,
            is_loading: false,
            kept,
            synced_opened: None,
            filters: Filters::default(),
            filtered: Filtered::default(),
            scripts: Vec::new(),
            features_all: Vec::new(),
            hovered: None,
            axis_values: BTreeMap::new(),
            show_all_axes: false,
            active_features: BTreeMap::new(),
            active_style_index: None,
            letter_query: String::new(),
            letters: Vec::new(),
            selected_letter: 0,
            letter_columns: LETTER_COLUMNS_DEFAULT,
            install_dialog: None,
            licence_dialog: None,
            protected_families: vec![
                "Inter".to_owned(),
                "JetBrains Mono".to_owned(),
                "DejaVu Sans".to_owned(),
            ],
            installed_families: HashSet::new(),
            stop_load: Arc::new(AtomicBool::new(false)),
            stop_inspect: Arc::new(AtomicBool::new(false)),
            shaped_count: Rc::new(Cell::new(0)),
            saver,
            auto_load: false,
        }
    }

    pub fn set_families(&mut self, families: Vec<Family>) {
        self.disabled_count = families
            .iter()
            .filter(|family| family.is_disabled())
            .count();
        self.scripts = available_scripts(&families);
        self.features_all = available_features(&families);
        self.families = Rc::new(families);
        self.recompute_filtered();
        self.sync_opened_if_changed();
    }

    pub fn recompute_filtered(&mut self) {
        self.filtered = self.filters.apply(&self.families, &self.kept.sample);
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

    pub fn is_protected_family(&self, family: &Family) -> bool {
        self.protected_families.iter().any(|protected| {
            family.name.eq_ignore_ascii_case(protected)
                || family
                    .all_names
                    .iter()
                    .any(|alias| alias.eq_ignore_ascii_case(protected))
        })
    }

    pub fn system_remove_targets(&self, family: &Family) -> Option<Vec<FontToRemove>> {
        if family.origin != Origin::System || family.styles.is_empty() {
            return None;
        }

        let system_root = self
            .system_fonts_dir
            .canonicalize()
            .unwrap_or_else(|_| self.system_fonts_dir.clone());
        let mut seen = HashSet::new();
        let mut targets = Vec::new();

        for style in &family.styles {
            let path = style
                .path
                .canonicalize()
                .unwrap_or_else(|_| style.path.clone());
            let relative = path.strip_prefix(&system_root).ok()?;
            let mut parts = relative.components();

            let family_dir = parts.next()?.as_os_str().to_str()?.to_owned();
            let file_name = parts.next()?.as_os_str().to_str()?.to_owned();

            if parts.next().is_some() {
                return None;
            }

            if seen.insert((family_dir.clone(), file_name.clone())) {
                targets.push(FontToRemove {
                    family: family_dir,
                    file_name,
                });
            }
        }

        (!targets.is_empty()).then_some(targets)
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

        let Some(family) = self.opened_family().cloned() else {
            self.synced_opened = None;
            self.letters.clear();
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
            self.letters.clear();
            self.selected_letter = 0;
            return;
        };

        let mut found = search_letters(&family.codepoints, &self.letter_query);

        if self.letter_query.trim().is_empty() {
            found.retain(|letter| !letter.ch.is_whitespace() && !letter.ch.is_control());
        }

        self.letters = found;

        if self.selected_letter >= self.letters.len() {
            self.selected_letter = 0;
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

    pub fn line_menu(&self, family: &Family) -> Vec<Vec<Entry<Message>>> {
        let is_pinned = self.kept.pinned.as_deref() == Some(family.name.as_str());
        let entry = |icon, text: &str, means| Entry {
            means,
            icon,
            text: text.to_owned(),
            about: String::new(),
            chords: Vec::new(),
            marked: None,
        };

        let mut first_group = vec![
            if is_pinned {
                entry(Icon::Pin, words::unpin(), Message::Unpin)
            } else {
                entry(
                    Icon::Pin,
                    words::compare_with_this(),
                    Message::Pin(family.name.clone()),
                )
            },
            entry(
                Icon::Copy,
                words::copy_family_name(),
                Message::CopyFamilyName(family.name.clone()),
            ),
            entry(
                Icon::FolderOpen,
                words::show_in_folder(),
                Message::ShowInFolder(family.name.clone()),
            ),
        ];

        if family.off != Off::ByOtherRule && !self.is_protected_family(family) {
            let toggle_label = if family.is_disabled() {
                words::turn_on_font()
            } else {
                words::turn_off_font()
            };
            let toggle_icon = if family.is_disabled() {
                Icon::Eye
            } else {
                Icon::EyeShut
            };

            first_group.push(entry(
                toggle_icon,
                toggle_label,
                Message::ToggleAvailable(family.name.clone()),
            ));
        }

        if self.is_protected_family(family) {
            return vec![first_group];
        }

        let danger = entry(
            Icon::Trash,
            words::remove_font(),
            Message::AskRemove(family.name.clone()),
        );

        vec![first_group, vec![danger]]
    }

    pub fn move_letter_selection(&mut self, key: Key) -> bool {
        if self.kept.opened.is_none() || self.kept.tab != Tab::Letters || self.letters.is_empty() {
            return false;
        }

        let count = self.letters.len();
        let columns = self.letter_columns.max(1);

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

    pub fn licence_summary(licence: KnownLicence) -> &'static str {
        match licence {
            KnownLicence::SilOfl11 => words::license_sil_ofl_summary(),
            KnownLicence::Apache2 => words::license_apache_summary(),
            KnownLicence::Mit => words::license_mit_summary(),
            KnownLicence::Ubuntu => words::license_ubuntu_summary(),
            KnownLicence::GplWithFontException => words::license_gpl_summary(),
            KnownLicence::BitstreamVera => words::license_vera_summary(),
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

impl App for FontsApp {
    type Message = Message;

    fn title(&self) -> String {
        words::fonts().to_owned()
    }

    fn icon(&self) -> Option<Picture> {
        self.icon.clone()
    }

    fn size(&self) -> Size {
        Size {
            width: WINDOW_WIDTH,
            height: WINDOW_HEIGHT,
        }
    }

    fn least_size(&self) -> Size {
        Size {
            width: 640,
            height: 440,
        }
    }

    fn begin(&mut self, desk: &mut Desk<Self::Message>) {
        let post = desk.post();

        thread::spawn(move || {
            let icon = own_icons::drawn(own_icons::FONTS, 20, None);

            post.send(Message::OwnIcon(icon));
        });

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

    fn settled(&mut self, settings: &Settings, _desk: &mut Desk<Self::Message>) {
        self.language = vde_words::spoken().code().to_owned();
        self.text_scale = settings.text.size;

        let mut protected = vec!["Inter".to_owned(), "JetBrains Mono".to_owned()];

        if let Some(font) = &settings.text.font
            && !font.is_empty()
        {
            protected.push(font.clone());
        }

        if let Some(fixed) = &settings.text.fixed_font
            && !fixed.is_empty()
        {
            protected.push(fixed.clone());
        }

        self.protected_families = protected;
    }

    fn dialog(&self) -> Option<Dialog<Self::Message>> {
        if let Some(install) = &self.install_dialog {
            return Some(install.to_dialog());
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

    fn heading_of_the_dialog(&self) -> Option<Heading> {
        self.install_dialog.as_ref().map(InstallDialog::heading)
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

        if *key == Key::Escape {
            if self.install_dialog.is_some() {
                self.install_dialog = None;
                return Heeded::Anew;
            }

            if self.licence_dialog.is_some() {
                self.licence_dialog = None;
                return Heeded::Anew;
            }

            if self.kept.opened.is_some() {
                self.kept.opened = None;
                self.sync_opened_controls();
                self.schedule_save();
                return Heeded::Anew;
            }
        }

        if *modifiers == Modifiers::NONE && self.move_letter_selection(*key) {
            return Heeded::Anew;
        }

        if *modifiers == Modifiers::CONTROL
            && *key == Key::Letter('c')
            && self.kept.opened.is_some()
            && self.kept.tab == Tab::Letters
            && let Some(letter) = self.letters.get(self.selected_letter)
        {
            desk.copy(letter.ch.to_string());
            return Heeded::Anew;
        }

        Heeded::Not
    }

    fn update(&mut self, message: Self::Message, desk: &mut Desk<Self::Message>) {
        match message {
            Message::OwnIcon(icon) => self.icon = icon,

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
                    self.is_loading = false;
                    self.set_families(library.families);
                }

                WorkerEvent::LoadFailed(reason) => {
                    self.is_loading = false;
                    desk.say(format!("{} {reason}", words::load_failed()));
                }

                WorkerEvent::Inspected(plan) => {
                    self.install_dialog = Some(InstallDialog::from_plan(*plan));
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

                        self.disabled_count =
                            updated.iter().filter(|item| item.is_disabled()).count();
                        self.families = Rc::new(updated);
                        self.recompute_filtered();
                    }

                    Err(reason) => {
                        desk.say(words::disable_failed(
                            sanitize_text(&family, MAX_DISPLAY_CHARS),
                            reason,
                        ));
                    }
                },

                WorkerEvent::Removed {
                    family,
                    also_removed,
                    is_system,
                    dismissed,
                    outcome,
                } => {
                    if dismissed {
                        return;
                    }

                    match outcome {
                        Ok(()) => {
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

                            let safe_name = sanitize_text(&family, MAX_DISPLAY_CHARS);

                            desk.say(if is_system {
                                words::removed_system_notice(safe_name)
                            } else {
                                words::removed_notice(safe_name)
                            });
                        }

                        Err(reason) => {
                            desk.say(words::remove_failed(
                                sanitize_text(&family, MAX_DISPLAY_CHARS),
                                reason,
                            ));
                        }
                    }
                }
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

            Message::SetKind(kind) => {
                self.filters.kind = kind;
                self.recompute_filtered();
            }

            Message::SetScript(script) => {
                self.filters.script = script;
                self.recompute_filtered();
            }

            Message::SetFeature(feature) => {
                self.filters.feature = feature;
                self.recompute_filtered();
            }

            Message::SearchedFonts(query) => {
                self.filters.query = query;
                self.recompute_filtered();
            }

            Message::ClearFilters => {
                self.filters = Filters::default();
                self.recompute_filtered();
            }

            Message::ShowAllKinds => {
                self.filters.kind = None;
                self.recompute_filtered();
            }

            Message::ToggleOpen(name) => {
                if self.kept.opened.as_deref() == Some(name.as_str()) {
                    self.kept.opened = None;
                } else {
                    self.kept.opened = Some(name);
                }

                self.sync_opened_controls();
                self.schedule_save();
            }

            Message::SelectTab(tab) => {
                self.kept.tab = tab;
                self.schedule_save();
            }

            Message::Pin(name) => {
                self.kept.pinned = Some(name);
                self.schedule_save();
            }

            Message::Unpin => {
                self.kept.pinned = None;
                self.schedule_save();
            }

            Message::HoverLine(name) => self.hovered = name,

            Message::SetAxis(tag, value) => {
                self.axis_values.insert(tag, value as f32);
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

            Message::SelectLetter(index) => {
                if index < self.letters.len() {
                    self.selected_letter = index;
                }
            }

            Message::CopyLetter => {
                if let Some(letter) = self.letters.get(self.selected_letter) {
                    desk.copy(letter.ch.to_string());
                }
            }

            Message::CopyLetterCode => {
                if let Some(letter) = self.letters.get(self.selected_letter) {
                    desk.copy(format!("U+{:04X}", letter.code));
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
                let Some(family) = self.family_by_name(&name) else {
                    return;
                };

                if self.is_protected_family(family) {
                    desk.say(words::cannot_remove_interface());
                    return;
                }

                let is_removable_system = self.system_remove_targets(family).is_some();

                if family.origin == Origin::System && !is_removable_system {
                    desk.say(words::remove_system_about());
                    return;
                }

                let others = self.shared_collection_families(family);
                let about = if others.is_empty() {
                    if is_removable_system {
                        words::remove_system_question_about().to_owned()
                    } else {
                        words::remove_about().to_owned()
                    }
                } else {
                    let joined: Vec<String> = others
                        .iter()
                        .map(|other| sanitize_text(other, MAX_DISPLAY_CHARS))
                        .collect();

                    if is_removable_system {
                        words::remove_system_question_about_collection(joined.join(", "))
                    } else {
                        words::remove_about_collection(joined.join(", "))
                    }
                };
                let confirm = if is_removable_system {
                    words::remove_system_confirm()
                } else {
                    words::remove_confirm()
                };

                let question = Question::new(
                    words::remove_question(sanitize_text(&family.name, MAX_DISPLAY_CHARS)),
                    about,
                    confirm,
                    Message::ConfirmRemove(family.name.clone()),
                )
                .deletes();

                desk.ask(question);
            }

            Message::ConfirmRemove(name) => {
                let Some(family) = self.family_by_name(&name) else {
                    return;
                };

                if self.is_protected_family(family) {
                    desk.say(words::cannot_remove_interface());
                    return;
                }

                let also_removed = self.shared_collection_families(family);

                if family.origin == Origin::System {
                    let Some(targets) = self.system_remove_targets(family) else {
                        desk.say(words::remove_system_about());
                        return;
                    };

                    worker::spawn_remove_system_family(
                        Arc::clone(&self.system_fonts_runner),
                        family.name.clone(),
                        targets,
                        also_removed,
                        desk.post(),
                    );
                    return;
                }

                let mut files: Vec<PathBuf> = family
                    .styles
                    .iter()
                    .map(|style| style.path.clone())
                    .collect();

                files.sort();
                files.dedup();
                worker::spawn_remove_family(
                    self.paths.clone(),
                    family.name.clone(),
                    files,
                    also_removed,
                    desk.post(),
                );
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

            Message::SetInstallChoice(index, choice) => {
                if let Some(dialog) = &mut self.install_dialog
                    && let Some(slot) = dialog.choices.get_mut(index)
                {
                    *slot = choice;
                }
            }

            Message::SetInstallScope(scope) => {
                if let Some(dialog) = &mut self.install_dialog {
                    dialog.scope = scope;
                }
            }

            Message::ConfirmInstall => {
                if let Some(dialog) = &mut self.install_dialog {
                    dialog.is_installing = true;
                    worker::spawn_install(
                        dialog.plan.clone(),
                        dialog.choices.clone(),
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

            Message::OpenLineMenu(name) => {
                if let Some(family) = self.family_by_name(&name) {
                    desk.offer(self.line_menu(family));
                }
            }

            Message::Raised(said, token) => {
                if let Some(token) = token {
                    desk.come_forward(token);
                }

                if !said.is_empty() {
                    self.start_inspect(PathBuf::from(said), desk);
                }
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
