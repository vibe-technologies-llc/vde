use std::collections::{HashMap, HashSet};

use vde_programs::{Entry as Program, Mimes, Openers};
use vde_toolkit::{Element, Offer, Offers, Setting, Tone};
use vde_words::common;

use super::Asked;
use crate::{
    Message, SettingsApp,
    faces::Faces,
    sheet::{Row, Sheet, search},
    words,
};

pub const GROUP_LIMIT: usize = 100;
const MAX_SHOWN_ENDINGS: usize = 4;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum TypeGroup {
    Chosen,
    Images,
    Videos,
    Audio,
    Text,
    Documents,
    Archives,
    Other,
}

#[derive(Clone, Debug)]
pub struct FileType {
    pub mime: String,
    pub name: String,
    pub endings: Vec<String>,
    pub group: TypeGroup,
    pub about: String,
    search_lower: String,
}

#[derive(Default)]
pub struct ByType {
    pub is_open: bool,
    pub sought: String,
    pub catalog: Vec<FileType>,
    pub chosen_when_opened: HashSet<String>,
    pub has_snapshot: bool,
    pub expanded: HashSet<TypeGroup>,
}

impl TypeGroup {
    pub const ALL: [Self; 8] = [
        Self::Chosen,
        Self::Images,
        Self::Videos,
        Self::Audio,
        Self::Text,
        Self::Documents,
        Self::Archives,
        Self::Other,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Chosen => words::defaults_group_chosen(),
            Self::Images => words::defaults_pictures(),
            Self::Videos => words::defaults_films(),
            Self::Audio => words::defaults_group_audio(),
            Self::Text => words::defaults_group_text(),
            Self::Documents => words::defaults_group_documents(),
            Self::Archives => words::defaults_archives(),
            Self::Other => words::defaults_group_other(),
        }
    }
}

impl FileType {
    pub fn catalog(openers: &Openers, mimes: &Mimes) -> Vec<Self> {
        let mut raw: Vec<(String, String, Vec<String>, TypeGroup)> = openers
            .file_types(mimes)
            .into_iter()
            .map(|mime| {
                let name = mimes.name_of(&mime);
                let endings: Vec<String> = mimes
                    .endings_of(&mime)
                    .into_iter()
                    .map(str::to_owned)
                    .collect();
                let group = group_of(&mime, mimes);

                (mime, name, endings, group)
            })
            .collect();

        raw.sort_by_cached_key(|(mime, name, ..)| (name.to_lowercase(), mime.clone()));

        let mut counts: HashMap<String, usize> = HashMap::with_capacity(raw.len());

        for (_, name, ..) in &raw {
            *counts.entry(name.to_lowercase()).or_default() += 1;
        }

        raw.into_iter()
            .map(|(mime, name, endings, group)| {
                let is_duplicate = counts
                    .get(&name.to_lowercase())
                    .is_some_and(|&count| count > 1);
                let about = subtitle_of(&mime, &endings, is_duplicate);
                let mut search_lower = format!("{}\0{}", name.to_lowercase(), mime.to_lowercase());

                for ending in &endings {
                    search_lower.push('\0');
                    search_lower.push_str(&ending.to_lowercase());
                }

                Self {
                    mime,
                    name,
                    endings,
                    group,
                    about,
                    search_lower,
                }
            })
            .collect()
    }

    pub fn matches(&self, tokens: &[String], app_name: impl FnOnce() -> String) -> bool {
        let mut left = tokens
            .iter()
            .filter(|token| !self.search_lower.contains(*token))
            .peekable();

        if left.peek().is_none() {
            return true;
        }

        let app_lower = app_name().to_lowercase();

        left.all(|token| app_lower.contains(token))
    }
}

impl ByType {
    pub fn open(&mut self, openers: &Openers, mimes: &Mimes) {
        self.is_open = true;
        self.sought.clear();
        self.expanded.clear();
        self.snapshot(openers, mimes);
    }

    pub fn close(&mut self) {
        self.is_open = false;
        self.sought.clear();
        self.expanded.clear();
        self.has_snapshot = false;
    }

    pub fn loaded(&mut self, catalog: Vec<FileType>, openers: &Openers, mimes: &Mimes) {
        self.catalog = catalog;

        if self.is_open && !self.has_snapshot {
            self.snapshot(openers, mimes);
        }
    }

    pub fn snapshot(&mut self, openers: &Openers, mimes: &Mimes) {
        self.chosen_when_opened = self
            .catalog
            .iter()
            .filter(|ft| openers.own_choice(&ft.mime, mimes).is_some())
            .map(|ft| ft.mime.clone())
            .collect();
        self.has_snapshot = !self.catalog.is_empty();
    }

    pub fn group_for(&self, ft: &FileType) -> TypeGroup {
        if self.chosen_when_opened.contains(&ft.mime) {
            TypeGroup::Chosen
        } else {
            ft.group
        }
    }
}

pub fn fill(sheet: &mut Sheet, app: &SettingsApp) {
    let defaults = &app.defaults;
    let by_type = &defaults.by_type;

    let search_field = search(
        "file types search",
        &by_type.sought,
        words::defaults_search(),
        |text| Message::Defaults(Asked::Seek(text)),
    )
    .called(words::defaults_search());

    sheet.free("", search_field);

    if !defaults.is_loaded {
        return;
    }

    let tokens: Vec<String> = by_type
        .sought
        .split_whitespace()
        .map(str::to_lowercase)
        .collect();
    let mut groups: [Vec<&FileType>; 8] = Default::default();
    let mut matched = 0usize;

    for ft in &by_type.catalog {
        let app_name = || shown_app_name(ft, &defaults.openers, &defaults.mimes);

        if !ft.matches(&tokens, app_name) {
            continue;
        }

        let group = by_type.group_for(ft);
        let slot = group_index(group);

        groups[slot].push(ft);
        matched += 1;
    }

    if matched == 0 && !tokens.is_empty() {
        let sentence = words::defaults_nothing_found(by_type.sought.trim());

        sheet.free("", Element::toned(sentence, Tone::Faint));
        return;
    }

    for (slot, group) in TypeGroup::ALL.into_iter().enumerate() {
        let items = &groups[slot];

        if items.is_empty() {
            continue;
        }

        let is_trimmed = !by_type.expanded.contains(&group) && items.len() > GROUP_LIMIT;
        let shown = if is_trimmed {
            &items[..GROUP_LIMIT]
        } else {
            items.as_slice()
        };
        let mut rows: Vec<Row> = shown
            .iter()
            .map(|ft| row_of_type(ft, &defaults.openers, &defaults.mimes, &app.faces))
            .collect();

        if is_trimmed {
            rows.push(show_all_row(group, items.len()));
        }

        sheet.group(group.name(), rows);
    }
}

fn show_all_row(group: TypeGroup, total: usize) -> Row {
    let label = words::defaults_showing_count(GROUP_LIMIT, total);
    let button = words::defaults_show_all();

    Row::of(
        &label,
        button,
        Element::setting(
            &label,
            "",
            Setting::Press {
                text: button.to_owned(),
                means: Some(Message::Defaults(Asked::ShowAll(group))),
            },
            None,
        )
        .called(format!("{button} ({})", group.name())),
    )
}

fn shown_app_name(ft: &FileType, openers: &Openers, mimes: &Mimes) -> String {
    let apps = openers.of(&ft.mime, mimes);

    if let Some(first) = apps.first() {
        return first.name.clone();
    }

    openers
        .usual_id(&ft.mime, mimes)
        .map_or_else(|| common::none().to_owned(), words::defaults_not_installed)
}

fn row_of_type(ft: &FileType, openers: &Openers, mimes: &Mimes, faces: &Faces) -> Row {
    let apps = openers.of(&ft.mime, mimes);
    let is_own = openers.own_choice(&ft.mime, mimes).is_some();

    if !apps.is_empty() {
        let mut all: Vec<Offer<Message>> = apps
            .iter()
            .map(|program| offer_of(&ft.mime, program, faces))
            .collect();

        if is_own {
            let text = openers.of_without_own(&ft.mime, mimes).first().map_or_else(
                || words::defaults_as_usual().to_owned(),
                |program| words::defaults_as_usual_named(&program.name),
            );

            all.push(Offer {
                text,
                picture: None,
                means: Message::Defaults(Asked::ResetType(ft.mime.clone())),
            });
        }

        return Row::of(
            &ft.name,
            &ft.about,
            Element::setting(
                &ft.name,
                &ft.about,
                Setting::Offers(Offers {
                    all,
                    chosen: Some(0),
                    unless_chosen: String::new(),
                }),
                None,
            )
            .called(format!("{}, {}", ft.name, ft.about)),
        );
    }

    let shown = shown_app_name(ft, openers, mimes);
    let control = if is_own {
        Setting::Offers(Offers {
            all: vec![Offer {
                text: words::defaults_as_usual().to_owned(),
                picture: None,
                means: Message::Defaults(Asked::ResetType(ft.mime.clone())),
            }],
            chosen: None,
            unless_chosen: shown,
        })
    } else {
        Setting::Told(shown)
    };

    Row::of(
        &ft.name,
        &ft.about,
        Element::setting(&ft.name, &ft.about, control, None)
            .called(format!("{}, {}", ft.name, ft.about)),
    )
}

fn offer_of(mime: &str, program: &Program, faces: &Faces) -> Offer<Message> {
    Offer {
        text: program.name.clone(),
        picture: faces.of(Some(program)),
        means: Message::Defaults(Asked::ChooseType(mime.to_owned(), program.id.clone())),
    }
}

fn subtitle_of(mime: &str, endings: &[String], is_duplicate: bool) -> String {
    if endings.is_empty() {
        return mime.to_owned();
    }

    let endings_text = if endings.len() <= MAX_SHOWN_ENDINGS {
        endings.join(", ")
    } else {
        let rest = (endings.len() - MAX_SHOWN_ENDINGS) as u64;

        words::defaults_endings_more(rest, endings[..MAX_SHOWN_ENDINGS].join(", "))
    };

    if is_duplicate {
        words::defaults_endings_with_mime(endings_text, mime)
    } else {
        endings_text
    }
}

fn group_of(mime: &str, mimes: &Mimes) -> TypeGroup {
    if mime.starts_with("image/") {
        return TypeGroup::Images;
    }

    if mime.starts_with("video/") {
        return TypeGroup::Videos;
    }

    if mime.starts_with("audio/") {
        return TypeGroup::Audio;
    }

    if is_document(mime) {
        return TypeGroup::Documents;
    }

    if is_archive(mime, mimes) {
        return TypeGroup::Archives;
    }

    if mime.starts_with("text/")
        || mimes
            .lineage(mime)
            .iter()
            .any(|parent| parent == "text/plain")
    {
        return TypeGroup::Text;
    }

    TypeGroup::Other
}

fn is_document(mime: &str) -> bool {
    matches!(
        mime,
        "application/pdf"
            | "application/postscript"
            | "application/epub+zip"
            | "application/rtf"
            | "application/msword"
            | "application/x-abiword"
            | "application/vnd.wordperfect"
            | "application/x-dvi"
            | "application/x-fictionbook+xml"
    ) || mime.starts_with("application/vnd.ms-")
        || mime.starts_with("application/vnd.openxmlformats-officedocument.")
        || mime.starts_with("application/vnd.oasis.opendocument.")
        || mime.starts_with("application/vnd.comicbook")
}

fn is_archive(mime: &str, mimes: &Mimes) -> bool {
    const ARCHIVES: [&str; 26] = [
        "application/zip",
        "application/x-tar",
        "application/gzip",
        "application/x-gzip",
        "application/x-bzip",
        "application/x-bzip2",
        "application/x-xz",
        "application/zstd",
        "application/x-lzma",
        "application/x-lz4",
        "application/x-lzip",
        "application/x-7z-compressed",
        "application/vnd.rar",
        "application/x-rar",
        "application/x-compressed-tar",
        "application/x-bzip-compressed-tar",
        "application/x-bzip2-compressed-tar",
        "application/x-xz-compressed-tar",
        "application/x-zstd-compressed-tar",
        "application/x-lzma-compressed-tar",
        "application/x-archive",
        "application/x-cpio",
        "application/x-iso9660-image",
        "application/vnd.debian.binary-package",
        "application/x-rpm",
        "application/vnd.ms-cab-compressed",
    ];

    ARCHIVES.contains(&mime)
        || mimes
            .lineage(mime)
            .iter()
            .any(|parent| ARCHIVES.contains(&parent.as_str()))
}

const fn group_index(group: TypeGroup) -> usize {
    match group {
        TypeGroup::Chosen => 0,
        TypeGroup::Images => 1,
        TypeGroup::Videos => 2,
        TypeGroup::Audio => 3,
        TypeGroup::Text => 4,
        TypeGroup::Documents => 5,
        TypeGroup::Archives => 6,
        TypeGroup::Other => 7,
    }
}
