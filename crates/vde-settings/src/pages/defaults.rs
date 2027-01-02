mod file_types;
#[cfg(test)]
mod tests_by_type;

use std::{sync::Arc, thread};

use vde_config::Watch;
use vde_programs::{Entry as Program, FOLDER, Mimes, Openers};
use vde_toolkit::{
    Element, Offer, Offers, Post, Resting, Setting, in_a_card, sheet::Change, widgets::Icon,
};
use vde_words::common;

pub use self::file_types::{FileType, TypeGroup};
use crate::{
    Message, SettingsApp,
    faces::Faces,
    sheet::{Row, Sheet},
    words,
    writing::Write,
};

const KINDS_WORTH_ASKING_FOR: [Kind; 5] =
    [Kind::Web, Kind::Mail, Kind::Films, Kind::Music, Kind::Pdf];
const WEB_SOUGHT: [&str; 2] = ["x-scheme-handler/http", "x-scheme-handler/https"];
const WEB_WRITTEN: [&str; 3] = [
    "x-scheme-handler/http",
    "x-scheme-handler/https",
    "text/html",
];
const MAIL: [&str; 1] = ["x-scheme-handler/mailto"];
const TEXT: [&str; 1] = ["text/plain"];
const PICTURES: [&str; 4] = ["image/png", "image/jpeg", "image/webp", "image/gif"];
const FILMS: [&str; 3] = ["video/mp4", "video/x-matroska", "video/webm"];
const MUSIC: [&str; 4] = ["audio/mpeg", "audio/flac", "audio/ogg", "audio/x-wav"];
const PDF: [&str; 1] = ["application/pdf"];
const FOLDERS: [&str; 1] = [FOLDER];
const TORRENTS: [&str; 2] = ["x-scheme-handler/magnet", "application/x-bittorrent"];
const ARCHIVES: [&str; 5] = [
    "application/zip",
    "application/x-tar",
    "application/gzip",
    "application/x-compressed-tar",
    "application/x-7z-compressed",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Web,
    Mail,
    Text,
    Pictures,
    Films,
    Music,
    Pdf,
    Folders,
    Archives,
    Torrents,
}

#[derive(Clone, Debug)]
pub enum Asked {
    Loaded(Arc<Openers>, Arc<Mimes>, Own, Vec<FileType>),
    Choose(Kind, String),
    ChooseTheTerminal(String),
    ByType(bool),
    Seek(String),
    ChooseType(String, String),
    ResetType(String),
    ShowAll(TypeGroup),
    FileChanged,
}

impl Asked {
    pub const fn goes_deeper(&self) -> bool {
        matches!(self, Self::ByType(true))
    }
}

#[derive(Clone, Debug, Default)]
pub struct Own {
    terminals: Vec<Program>,
    task_managers: Vec<Program>,
}

#[derive(Default)]
pub struct Defaults {
    openers: Openers,
    mimes: Arc<Mimes>,
    own: Own,
    is_loaded: bool,
    by_type: file_types::ByType,
}

impl Kind {
    pub const ALL: [Self; 10] = [
        Self::Web,
        Self::Mail,
        Self::Text,
        Self::Pictures,
        Self::Films,
        Self::Music,
        Self::Pdf,
        Self::Folders,
        Self::Archives,
        Self::Torrents,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Web => words::defaults_web(),
            Self::Mail => words::defaults_mail(),
            Self::Text => words::defaults_text(),
            Self::Pictures => words::defaults_pictures(),
            Self::Films => words::defaults_films(),
            Self::Music => words::defaults_music(),
            Self::Pdf => words::defaults_pdf(),
            Self::Folders => words::defaults_folders(),
            Self::Archives => words::defaults_archives(),
            Self::Torrents => words::defaults_torrents(),
        }
    }

    pub const fn sought(self) -> &'static [&'static str] {
        match self {
            Self::Web => &WEB_SOUGHT,
            Self::Mail => &MAIL,
            Self::Text => &TEXT,
            Self::Pictures => &PICTURES,
            Self::Films => &FILMS,
            Self::Music => &MUSIC,
            Self::Pdf => &PDF,
            Self::Folders => &FOLDERS,
            Self::Archives => &ARCHIVES,
            Self::Torrents => &TORRENTS,
        }
    }

    pub const fn written(self) -> &'static [&'static str] {
        match self {
            Self::Web => &WEB_WRITTEN,
            _ => self.sought(),
        }
    }
}

impl Defaults {
    #[cfg(test)]
    pub fn showing(openers: Openers, terminals: Vec<Program>, task_managers: Vec<Program>) -> Self {
        Self::showing_with_mimes(openers, Arc::default(), terminals, task_managers)
    }

    #[cfg(test)]
    pub fn showing_with_mimes(
        openers: Openers,
        mimes: Arc<Mimes>,
        terminals: Vec<Program>,
        task_managers: Vec<Program>,
    ) -> Self {
        let catalog = FileType::catalog(&openers, &mimes);
        let mut by_type = file_types::ByType::default();

        by_type.loaded(catalog, &openers, &mimes);

        Self {
            openers,
            mimes,
            own: Own {
                terminals,
                task_managers,
            },
            is_loaded: true,
            by_type,
        }
    }

    pub const fn is_deeper(&self) -> bool {
        self.by_type.is_open
    }

    pub fn depth(&self) -> Option<&'static str> {
        self.is_deeper().then_some("by type of file")
    }

    pub fn goes_back(&self) -> Option<Message> {
        self.is_deeper()
            .then(|| Message::Defaults(Asked::ByType(false)))
    }

    pub fn leave(&mut self) {
        self.by_type.close();
    }

    pub fn look(&self, post: &Post<Message>) {
        let post = post.clone();

        thread::spawn(move || post.send(Message::Defaults(Self::loaded())));
    }

    pub fn loaded() -> Asked {
        let openers = Openers::load();
        let mimes = Mimes::load();
        let own = Own {
            terminals: vde_programs::terminals(openers.programs()),
            task_managers: vde_programs::task_managers(openers.programs()),
        };

        let catalog = FileType::catalog(&openers, &mimes);

        Asked::Loaded(Arc::new(openers), Arc::new(mimes), own, catalog)
    }

    pub fn take(&mut self, asked: Asked, keeper: Option<&Resting<Write>>, post: &Post<Message>) {
        match asked {
            Asked::Loaded(openers, mimes, own, catalog) => {
                self.openers = Arc::unwrap_or_clone(openers);
                self.mimes = mimes;
                self.own = own;
                self.is_loaded = true;
                self.by_type.loaded(catalog, &self.openers, &self.mimes);
            }

            Asked::Choose(kind, id) => {
                self.openers.remember_usual(kind.written(), &id);

                if let Some(keeper) = keeper {
                    keeper.keep(Write::Usual(kind, id));
                }
            }

            Asked::ChooseTheTerminal(id) => {
                self.own.terminals.sort_by_key(|terminal| terminal.id != id);

                if let Some(keeper) = keeper {
                    keeper.keep(Write::Terminal(id));
                }
            }

            Asked::ByType(true) => {
                self.by_type.open(&self.openers, &self.mimes);
                self.look(post);
            }

            Asked::ByType(false) => self.by_type.close(),
            Asked::Seek(text) => self.by_type.sought = text,

            Asked::ChooseType(mime, id) => {
                self.openers.remember_usual(&[&mime], &id);

                if let Some(keeper) = keeper {
                    keeper.keep(Write::UsualType(mime, id));
                }
            }

            Asked::ResetType(mime) => {
                self.openers.forget_usual(&mime, &self.mimes);

                if let Some(keeper) = keeper {
                    keeper.keep(Write::ForgetType(mime, Arc::clone(&self.mimes)));
                }
            }

            Asked::ShowAll(group) => {
                self.by_type.expanded.insert(group);
            }

            Asked::FileChanged => {}
        }
    }

    fn openers_of(&self, kind: Kind) -> Vec<&Program> {
        self.openers.of_any(kind.sought(), &self.mimes)
    }

    fn types_differ(&self, kind: Kind) -> bool {
        if !self.is_loaded {
            return false;
        }

        let mut first: Option<&str> = None;

        for mime in kind.sought() {
            let Some(opener) = self.openers.of(mime, &self.mimes).first().copied() else {
                continue;
            };

            match first {
                None => first = Some(opener.id.as_str()),
                Some(known) if known != opener.id => return true,
                Some(_) => {}
            }
        }

        false
    }
}

pub fn follow_the_list(post: Post<Message>) {
    let Some(path) = Openers::own_list_path() else {
        return;
    };

    thread::spawn(move || {
        let Ok(watch) = Watch::over(path) else {
            return;
        };

        while watch.wait().is_ok() {
            post.send(Message::Defaults(Asked::FileChanged));
        }
    });
}

pub fn by_type_head() -> Element<Message> {
    in_a_card::back_head(
        Message::Defaults(Asked::ByType(false)),
        words::network_back(),
        words::defaults_by_type(),
        None,
    )
}

pub fn fill(sheet: &mut Sheet, app: &SettingsApp) {
    if app.defaults.is_deeper() {
        file_types::fill(sheet, app);
        return;
    }

    const INTERNET: [(Kind, Icon); 3] = [
        (Kind::Web, Icon::Globe),
        (Kind::Mail, Icon::Envelope),
        (Kind::Torrents, Icon::Fetch),
    ];
    const FILES: [(Kind, Icon); 7] = [
        (Kind::Pictures, Icon::Image),
        (Kind::Films, Icon::Strip),
        (Kind::Music, Icon::Music),
        (Kind::Text, Icon::Page),
        (Kind::Pdf, Icon::PdfFile),
        (Kind::Archives, Icon::ZipFile),
        (Kind::Folders, Icon::Folder),
    ];

    let chosen = app.settings.task_manager.as_deref();
    let rows = |kinds: &[(Kind, Icon)]| -> Vec<Row> {
        kinds
            .iter()
            .map(|(kind, sign)| row_of(*kind, &app.defaults, &app.faces).with_a_sign(*sign))
            .collect()
    };
    let mut files = rows(&FILES);

    files.push(row_by_type_of_file());

    let system = vec![
        row_of_the_terminal(&app.defaults, &app.faces).with_a_sign(Icon::Terminal),
        row_of_the_task_manager(chosen, &app.defaults, &app.faces).with_a_sign(Icon::Gauge),
    ];

    sheet.group(words::defaults_group_internet(), rows(&INTERNET));
    sheet.group(words::defaults_group_files(), files);
    sheet.group(words::defaults_group_system(), system);
}

fn row_by_type_of_file() -> Row {
    let name = words::defaults_by_type();

    Row::of(
        name,
        words::defaults_by_type_search(),
        in_a_card::leading(
            "by type of file",
            (Some(Icon::Rows), name, ""),
            "",
            Message::Defaults(Asked::ByType(true)),
        ),
    )
}

pub fn worth_asking_for(app: &SettingsApp) -> Vec<Row> {
    KINDS_WORTH_ASKING_FOR
        .into_iter()
        .filter(|kind| !app.defaults.is_loaded || !app.defaults.openers_of(*kind).is_empty())
        .map(|kind| row_of(kind, &app.defaults, &app.faces))
        .collect()
}

pub fn names_worth_telling(app: &SettingsApp) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();

    for kind in KINDS_WORTH_ASKING_FOR {
        let opener = app.defaults.openers_of(kind).first().copied();

        if let Some(opener) = opener.filter(|opener| !names.contains(&opener.name)) {
            names.push(opener.name.clone());
        }
    }

    names
}

fn row_of_the_terminal(defaults: &Defaults, faces: &Faces) -> Row {
    row_of_the_programs(
        words::defaults_terminal(),
        "",
        (defaults.own.terminals.iter().collect(), 0),
        defaults.is_loaded,
        faces,
        |program| Message::Defaults(Asked::ChooseTheTerminal(program.id.clone())),
    )
}

fn row_of_the_task_manager(chosen: Option<&str>, defaults: &Defaults, faces: &Faces) -> Row {
    let managers: Vec<&Program> = defaults.own.task_managers.iter().collect();
    let at = chosen
        .and_then(|id| managers.iter().position(|manager| manager.id == id))
        .unwrap_or(0);
    let choose = |program: &Program| {
        let id = program.id.clone();

        Message::Change(Change::by(move |settings| {
            settings.task_manager = Some(id.clone());
        }))
    };

    row_of_the_programs(
        words::defaults_task_manager(),
        "",
        (managers, at),
        defaults.is_loaded,
        faces,
        choose,
    )
}

fn row_of(kind: Kind, defaults: &Defaults, faces: &Faces) -> Row {
    let found = defaults.openers_of(kind);
    let about = if defaults.types_differ(kind) {
        words::defaults_some_types_differ()
    } else {
        ""
    };

    row_of_the_programs(
        kind.name(),
        about,
        (found, 0),
        defaults.is_loaded,
        faces,
        |program| Message::Defaults(Asked::Choose(kind, program.id.clone())),
    )
}

fn row_of_the_programs(
    name: &str,
    about: &str,
    (found, chosen): (Vec<&Program>, usize),
    is_loaded: bool,
    faces: &Faces,
    choose: impl Fn(&Program) -> Message,
) -> Row {
    let told = |text: String| {
        Row::of(
            name,
            about,
            Element::setting(name, about, Setting::Told(text), None),
        )
    };

    if !is_loaded {
        return told(String::new());
    }

    let Some(shown) = found.get(chosen) else {
        return told(common::none().to_owned());
    };
    let chosen_name = shown.name.clone();
    let row_about = if about.is_empty() {
        chosen_name
    } else {
        format!("{about} {chosen_name}")
    };
    let all = found
        .into_iter()
        .map(|program| Offer {
            text: program.name.clone(),
            picture: faces.of(Some(program)),
            means: choose(program),
        })
        .collect();

    let element = Element::setting(
        name,
        about,
        Setting::Offers(Offers {
            all,
            chosen: Some(chosen),
            unless_chosen: String::new(),
        }),
        None,
    );
    let element = if about.is_empty() {
        element
    } else {
        element.called(format!("{name}, {about}"))
    };

    Row::of(name, &row_about, element)
}

#[cfg(test)]
mod tests {
    use std::{env, fs, process, sync::Arc, thread};

    use vde_config::Settings;
    use vde_programs::{Mimes, Openers};

    use super::{Defaults, Kind, fill};
    use crate::{SettingsApp, sheet::Body};

    #[test]
    fn every_kind_is_a_row_that_search_finds_and_web_sets_all_three_types() {
        let mut sheet = crate::sheet::Sheet::of(&Settings::default());

        fill(&mut sheet, &SettingsApp::default());

        let rows: Vec<_> = sheet
            .groups
            .iter()
            .flat_map(|group| match &group.body {
                Body::Rows(rows) => rows,
                Body::Free(_) => panic!("default programs must be searchable rows"),
            })
            .collect();

        assert_eq!(rows.len(), Kind::ALL.len() + 3);

        for word in [
            "web",
            "mail",
            "text",
            "images",
            "videos",
            "music",
            "pdf",
            "folders",
            "archives",
            "torrents",
            "terminal",
            "by type of file",
        ] {
            let sought = [word.to_owned()];

            assert!(
                rows.iter().any(|row| row.is_about(&sought)),
                "missing row for {word}"
            );
        }

        assert_eq!(
            Kind::Web.written(),
            [
                "x-scheme-handler/http",
                "x-scheme-handler/https",
                "text/html",
            ]
        );
    }

    #[test]
    fn choosing_a_web_browser_updates_only_its_entries_in_the_persons_list() {
        let folder = env::temp_dir().join(format!(
            "vde-settings-defaults-{}-{:?}",
            process::id(),
            thread::current().id()
        ));
        let path = folder.join("mimeapps.list");
        let before = "[Default Applications]\napplication/pdf=reader.desktop;\n";

        fs::create_dir_all(&folder).unwrap();
        fs::write(&path, before).unwrap();

        let mut openers = Openers::with(Vec::new(), std::slice::from_ref(&path));

        openers
            .make_usual_in(&path, Kind::Web.written(), "browser")
            .unwrap();

        let after = fs::read_to_string(&path).unwrap();

        assert!(after.contains("application/pdf=reader.desktop;\n"));
        assert!(after.contains("x-scheme-handler/http=browser.desktop;\n"));
        assert!(after.contains("x-scheme-handler/https=browser.desktop;\n"));
        assert!(after.contains("text/html=browser.desktop;\n"));

        let defaults = Defaults {
            openers,
            mimes: Arc::new(Mimes::default()),
            own: super::Own::default(),
            is_loaded: true,
            by_type: super::file_types::ByType::default(),
        };

        assert!(defaults.openers_of(Kind::Web).is_empty());

        fs::remove_dir_all(&folder).unwrap();
    }
}
