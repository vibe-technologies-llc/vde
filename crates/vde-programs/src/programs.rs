use std::{
    collections::BTreeMap,
    env, fs,
    path::{Path, PathBuf},
};

use vde_kin::{APP_IMAGE, FLATPAK, SCRIPT, of_a_command};
use vde_words::common;

use crate::{
    command::found,
    entry::{Entry, Group, Kind, Person},
    folders::of_data,
    mimes::FOLDER,
    own_icons, words,
};

pub(crate) const ENDING: &str = ".desktop";
const MARKS_PICTURES: &str = "vde-shot";
pub(crate) const GIVE_WAY_TO_OTHERS: [&str; 2] = ["vde-fetch", MARKS_PICTURES];
pub const PICTURES_SHOWN: [&str; 19] = [
    "image/png",
    "image/apng",
    "image/jpeg",
    "image/webp",
    "image/gif",
    "image/svg+xml",
    "image/x-canon-cr2",
    "image/x-canon-cr3",
    "image/x-nikon-nef",
    "image/x-nikon-nrw",
    "image/x-sony-arw",
    "image/x-sony-sr2",
    "image/x-adobe-dng",
    "image/x-fuji-raf",
    "image/x-olympus-orf",
    "image/x-panasonic-rw",
    "image/x-panasonic-rw2",
    "image/x-pentax-pef",
    "image/x-samsung-srw",
];

pub const ARCHIVES_OPENED: [&str; 15] = [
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
];

const DOWNLOADS_OPENED: [&str; 4] = [
    "x-scheme-handler/magnet",
    "application/x-bittorrent",
    "application/metalink4+xml",
    "application/metalink+xml",
];

pub const FONTS_OPENED: [&str; 10] = [
    "font/ttf",
    "font/otf",
    "font/collection",
    "font/woff",
    "font/woff2",
    "application/font-sfnt",
    "application/x-font-ttf",
    "application/x-font-otf",
    "application/font-woff",
    "application/x-font-woff",
];

struct Own {
    program: &'static str,
    name: fn() -> &'static str,
    about: fn() -> &'static str,
    icon: &'static str,
    kind: Kind,
    group: Group,
    opens: &'static [&'static str],
    files: &'static str,
}

const OWN: [Own; 17] = [
    Own {
        program: "vde-editor",
        name: words::text_editor,
        about: words::text_editor,
        icon: own_icons::EDITOR,
        kind: Kind::Writing,
        group: Group::Tools,
        opens: &["text/plain", "application/x-zerosize"],
        files: " %F",
    },
    Own {
        program: "vde-files",
        name: common::files,
        about: words::file_manager,
        icon: own_icons::FILES,
        kind: Kind::Files,
        group: Group::System,
        opens: &[FOLDER],
        files: " %f",
    },
    Own {
        program: "vde-disks",
        name: words::disks,
        about: words::drives_and_partitions,
        icon: own_icons::DISKS,
        kind: Kind::Other,
        group: Group::System,
        opens: &[],
        files: "",
    },
    Own {
        program: "vde-space",
        name: words::space,
        about: words::what_fills_a_drive,
        icon: own_icons::SPACE,
        kind: Kind::Other,
        group: Group::System,
        opens: &[],
        files: "",
    },
    Own {
        program: "vde-keyring",
        name: words::keyring,
        about: words::passwords_and_keys,
        icon: own_icons::KEYRING,
        kind: Kind::Other,
        group: Group::System,
        opens: &[],
        files: "",
    },
    Own {
        program: "vde-tasks",
        name: words::tasks,
        about: words::what_the_computer_does,
        icon: own_icons::TASKS,
        kind: Kind::Monitor,
        group: Group::System,
        opens: &[],
        files: "",
    },
    Own {
        program: "vde-terminal",
        name: words::terminal,
        about: words::commands_in_a_shell,
        icon: own_icons::TERMINAL,
        kind: Kind::Terminal,
        group: Group::System,
        opens: &[],
        files: "",
    },
    Own {
        program: "vde-settings",
        name: common::settings,
        about: words::desktop_settings,
        icon: own_icons::SETTINGS,
        kind: Kind::Settings,
        group: Group::System,
        opens: &[],
        files: "",
    },
    Own {
        program: MARKS_PICTURES,
        name: words::screenshot,
        about: words::pictures_of_the_screen,
        icon: own_icons::SHOT,
        kind: Kind::Other,
        group: Group::Pictures,
        opens: &["image/png", "image/jpeg", "image/webp", "image/svg+xml"],
        files: " %f",
    },
    Own {
        program: "vde-camera",
        name: words::camera,
        about: words::photos_and_films,
        icon: own_icons::CAMERA,
        kind: Kind::Other,
        group: Group::Pictures,
        opens: &[],
        files: "",
    },
    Own {
        program: "vde-view",
        name: words::picture_viewer,
        about: words::pictures_looked_at,
        icon: own_icons::VIEW,
        kind: Kind::Other,
        group: Group::Pictures,
        opens: &PICTURES_SHOWN,
        files: " %f",
    },
    Own {
        program: "vde-pdf",
        name: words::pdf_reader,
        about: words::documents_read,
        icon: own_icons::PDF,
        kind: Kind::Other,
        group: Group::Office,
        opens: &["application/pdf"],
        files: " %F",
    },
    Own {
        program: "vde-calculator",
        name: words::calculator,
        about: words::sums_and_units,
        icon: own_icons::CALCULATOR,
        kind: Kind::Other,
        group: Group::Tools,
        opens: &[],
        files: "",
    },
    Own {
        program: "vde-weather",
        name: words::weather,
        about: words::forecast_for_places,
        icon: own_icons::WEATHER,
        kind: Kind::Other,
        group: Group::Tools,
        opens: &[],
        files: "",
    },
    Own {
        program: "vde-archive",
        name: words::archive,
        about: words::archives_opened,
        icon: own_icons::ARCHIVE,
        kind: Kind::Other,
        group: Group::Tools,
        opens: &ARCHIVES_OPENED,
        files: " %f",
    },
    Own {
        program: "vde-fetch",
        name: words::downloads,
        about: words::what_downloads_does,
        icon: own_icons::FETCH,
        kind: Kind::Other,
        group: Group::Internet,
        opens: &DOWNLOADS_OPENED,
        files: " %U",
    },
    Own {
        program: "vde-fonts",
        name: words::fonts,
        about: words::what_fonts_does,
        icon: own_icons::FONTS,
        kind: Kind::Other,
        group: Group::Tools,
        opens: &FONTS_OPENED,
        files: " %f",
    },
];

pub fn all() -> Vec<Entry> {
    let mut entries: Vec<Entry> = beside_this_program().collect();

    let installed = within(&of_data(), &Person::here())
        .into_iter()
        .filter(|entry| entries.iter().all(|own| own.id != entry.id))
        .collect::<Vec<_>>();

    entries.extend(installed);
    entries.sort_by_cached_key(|entry| entry.name.to_lowercase());
    entries
}

pub fn of_a_window<'a>(entries: &'a [Entry], app_id: &str) -> Option<&'a Entry> {
    let wanted = app_id.to_lowercase();
    let is_named = |name: &str| name.to_lowercase() == wanted;
    let end_of = |id: &str| id.rsplit('.').next().unwrap_or_default().to_owned();

    if wanted.is_empty() {
        return None;
    }

    entries
        .iter()
        .find(|entry| is_named(&entry.id))
        .or_else(|| {
            entries
                .iter()
                .find(|entry| entry.window.as_deref().is_some_and(is_named))
        })
        .or_else(|| entries.iter().find(|entry| is_named(&end_of(&entry.id))))
}

pub fn is_the_window_of(entries: &[Entry], app_id: &str, program: &str) -> bool {
    app_id.eq_ignore_ascii_case(program)
        || of_a_window(entries, app_id).is_some_and(|entry| entry.id.eq_ignore_ascii_case(program))
}

pub fn kept_by<'a>(entries: &'a [Entry], program: &str) -> (Option<&'a Entry>, Option<String>) {
    const ASKS_FOR_SSH_AND_GIT: &str = "vde-askpass";

    let script = program.strip_prefix(SCRIPT);
    let holds_the_app = script.and_then(|path| holder_of_the_app(Path::new(path)));

    let entry = match program.strip_prefix(FLATPAK) {
        Some(id) => of_a_window(entries, id),

        None => {
            let file = script
                .or_else(|| program.strip_prefix(APP_IMAGE))
                .unwrap_or(program);

            holds_the_app
                .is_none()
                .then(|| behind(entries, Path::new(file)))
                .flatten()
                .or_else(|| {
                    script.and_then(|_| {
                        entries
                            .iter()
                            .find(|entry| kept_as(entry).as_deref() == Some(program))
                    })
                })
        }
    };
    let name = entry.map(|entry| entry.name.clone()).or_else(|| {
        holds_the_app
            .unwrap_or(program)
            .rsplit(['/', ':'])
            .next()
            .filter(|name| !name.is_empty() && *name != "?")
            .map(|name| match name {
                ASKS_FOR_SSH_AND_GIT => "SSH & Git",
                _ => name,
            })
            .map(str::to_owned)
    });

    (entry, name)
}

fn holder_of_the_app(path: &Path) -> Option<&str> {
    const APPS: [&str; 2] = ["app", "app.asar"];
    const HOLDS_THEM: &str = "resources";

    let name = path.file_name()?.to_str()?;

    if !APPS.contains(&name) {
        return None;
    }

    let folder = path.parent()?;
    let folder = if folder.ends_with(HOLDS_THEM) {
        folder.parent()?
    } else {
        folder
    };

    folder.to_str()
}

pub fn kept_as(entry: &Entry) -> Option<String> {
    let folders: Vec<PathBuf> = env::var_os("PATH")
        .map(|path| env::split_paths(&path).collect())
        .unwrap_or_default();

    of_a_command(&entry.command, &folders)
}

pub fn behind<'a>(entries: &'a [Entry], program: &Path) -> Option<&'a Entry> {
    let name = program.file_name()?.to_str()?;
    let begins_with = |entry: &&Entry| {
        entry
            .command
            .split_whitespace()
            .map(|word| word.trim_matches('"'))
            .find(|word| !word.contains('=') && *word != "env")
            .and_then(|word| Path::new(word).file_name())
            .is_some_and(|word| word == name)
    };

    entries
        .iter()
        .find(begins_with)
        .or_else(|| of_a_window(entries, name))
}

pub fn of_a_file(name: &str) -> Option<Entry> {
    let Some(id) = name.strip_suffix(ENDING) else {
        return own(name);
    };

    of_an_id(id).or_else(|| all().into_iter().find(|entry| entry.id == id))
}

pub fn of_an_id(id: &str) -> Option<Entry> {
    own(id).or_else(|| at_its_place(id, &of_data(), &Person::here()))
}

fn at_its_place(id: &str, folders: &[PathBuf], person: &Person) -> Option<Entry> {
    if id.is_empty() || id.contains('/') {
        return None;
    }

    let file = format!("{id}{ENDING}");
    let text = folders
        .iter()
        .find_map(|folder| fs::read_to_string(folder.join("applications").join(&file)).ok())?;

    Entry::read(id, &text, person).filter(can_be_begun)
}

fn can_be_begun(entry: &Entry) -> bool {
    entry
        .needs
        .as_deref()
        .is_none_or(|program| found(program).is_some())
}

pub fn own(id: &str) -> Option<Entry> {
    beside_this_program().find(|entry| entry.id == id)
}

pub fn is_own(program: &Path) -> bool {
    let this = env::current_exe().unwrap_or_default();

    OWN.iter()
        .any(|own| this.with_file_name(own.program) == program)
}

fn beside_this_program() -> impl Iterator<Item = Entry> {
    let this = env::current_exe().unwrap_or_default();

    own_programs(move |program| {
        let path = this.with_file_name(program);

        path.is_file().then_some(path)
    })
}

fn own_programs(found: impl Fn(&str) -> Option<PathBuf>) -> impl Iterator<Item = Entry> {
    OWN.into_iter().filter_map(move |own| {
        let program = found(own.program)?;

        Some(Entry {
            id: own.program.to_owned(),
            icon: Some(own.icon.to_owned()),
            window: None,
            name: (own.name)().to_owned(),
            about: (own.about)().to_owned(),
            kind: own.kind,
            group: own.group,
            command: format!("\"{}\"{}", program.display(), own.files),
            folder: None,
            needs: None,
            is_in_a_terminal: false,
            opens: own.opens.iter().map(|&mime| mime.to_owned()).collect(),
            actions: Vec::new(),
        })
    })
}

fn within(folders: &[PathBuf], person: &Person) -> Vec<Entry> {
    let mut files = BTreeMap::new();

    for folder in folders {
        find(&folder.join("applications"), "", &mut files);
    }

    files
        .into_iter()
        .filter_map(|(file, path)| {
            let id = file.strip_suffix(ENDING)?;

            Entry::read(id, &fs::read_to_string(path).ok()?, person)
        })
        .filter(can_be_begun)
        .collect()
}

fn find(folder: &Path, before: &str, files: &mut BTreeMap<String, PathBuf>) {
    let Ok(listed) = fs::read_dir(folder) else {
        return;
    };

    for file in listed.flatten() {
        let path = file.path();
        let name = format!("{before}{}", file.file_name().to_string_lossy());

        if file.file_type().is_ok_and(|kind| kind.is_dir()) {
            find(&path, &format!("{name}-"), files);
        } else if name.ends_with(ENDING) {
            files.entry(name).or_insert(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        env, fs,
        path::{Path, PathBuf},
        process,
    };

    use super::{at_its_place, behind, kept_by, of_a_window, own_programs, within};
    use crate::entry::{Entry, Person, said_in};

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let folder = env::temp_dir().join(format!("vde-launcher-{name}-{}", process::id()));

            fs::create_dir_all(folder.join("applications/kit")).unwrap();
            Self(folder)
        }

        fn holds(&self, file: &str, name: &str, more: &str) {
            fs::write(
                self.0.join("applications").join(file),
                format!("[Desktop Entry]\nType=Application\nName={name}\nExec=true\n{more}"),
            )
            .unwrap();
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn what_the_person_has_wins_over_what_is_shared_and_may_hide_it() {
        let own = Folder::new("own");
        let shared = Folder::new("shared");

        shared.holds("a.desktop", "zebra", "");
        shared.holds("b.desktop", "Hidden by the person", "");
        shared.holds("c.desktop", "Broken", "TryExec=/no/such/program");
        shared.holds("kit/d.desktop", "Kit", "");
        shared.holds("notes.txt", "No program", "");
        own.holds("a.desktop", "Apple", "");
        own.holds("b.desktop", "b", "Hidden=true");
        own.holds("e.desktop", "mine", "");

        let folders = [own.0.clone(), shared.0.clone(), PathBuf::from("/no/such")];
        let mut names: Vec<String> = within(&folders, &Person::default())
            .into_iter()
            .map(|entry| entry.name)
            .collect();

        names.sort();

        assert_eq!(names, ["Apple", "Kit", "mine"]);

        let found = |id| at_its_place(id, &folders, &Person::default()).map(|entry| entry.name);

        assert_eq!(found("a"), Some("Apple".to_owned()));
        assert_eq!(
            [found("b"), found("no.such"), found("")],
            [None, None, None]
        );
        assert_eq!(found("../applications/a"), None);
    }

    #[test]
    fn the_programs_of_the_desktop_say_what_they_open_and_take_files_as_they_can() {
        let own: Vec<_> = own_programs(|program| Some(PathBuf::from("/usr/lib/vde").join(program)))
            .map(|entry| (entry.id, entry.command, entry.opens.first().cloned()))
            .collect();

        assert_eq!(
            own[0],
            (
                "vde-editor".to_owned(),
                "\"/usr/lib/vde/vde-editor\" %F".to_owned(),
                Some("text/plain".to_owned())
            )
        );
        assert_eq!(own[1].1, "\"/usr/lib/vde/vde-files\" %f");
        assert_eq!(own.len(), 17);
        assert_eq!(own_programs(|_| None).count(), 0);
    }

    #[test]
    fn a_program_of_the_desktop_is_started_as_its_packaged_entry_says() {
        let packaging = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packaging");

        for own in own_programs(|program| Some(PathBuf::from("/usr/lib/vde").join(program))) {
            let text = fs::read_to_string(packaging.join(format!("{}.desktop", own.id))).unwrap();
            let said = said_in(&text);
            let opens: Vec<&str> = said
                .get("MimeType")
                .map(|kinds| kinds.split_terminator(';').collect())
                .unwrap_or_default();

            assert_eq!(own.command.replace('"', ""), said["Exec"]);
            assert_eq!(own.opens, opens);
            assert_eq!(own.command.contains('%'), !own.opens.is_empty());
        }
    }

    #[test]
    fn the_program_of_a_window_is_found_by_its_file_its_class_or_the_end_of_its_name() {
        let own = Folder::new("windows");

        own.holds("org.example.Editor.desktop", "Editor", "");
        own.holds("viewer.desktop", "Viewer", "StartupWMClass=Viewer-Window");

        let entries = within(std::slice::from_ref(&own.0), &Person::default());
        let name = |app_id: &str| of_a_window(&entries, app_id).map(|entry| entry.name.as_str());

        assert_eq!(name("org.example.editor"), Some("Editor"));
        assert_eq!(name("editor"), Some("Editor"));
        assert_eq!(name("viewer-window"), Some("Viewer"));
        assert_eq!(name("other"), None);
        assert_eq!(name(""), None);
    }

    #[test]
    fn an_app_on_the_systems_electron_is_found_by_the_command_of_its_entry() {
        let folder = Folder::new("electron");
        let electron = folder.0.join("electron");

        fs::copy("/usr/bin/cat", &electron).unwrap();

        let entry = |id: &str, command: String| Entry {
            id: id.to_owned(),
            ..Entry::of_a_command(id.to_owned(), command)
        };
        let begun = |app: &str| format!("{} {app} %U", electron.display());

        let entries = [
            entry("h.app", "true".to_owned()),
            entry("Mail", begun("/usr/lib/mail/app.asar")),
            entry("Chat", begun("/usr/lib/chat/app.asar")),
            entry("Notes", begun("/usr/lib/notes")),
        ];
        let called = |program: &str| {
            let (entry, name) = kept_by(&entries, program);

            (entry.map(|entry| entry.id.as_str()), name)
        };
        let of = |id: &'static str| (Some(id), Some(id.to_owned()));

        assert_eq!(called("script:/usr/lib/mail/app.asar"), of("Mail"));
        assert_eq!(called("script:/usr/lib/chat/app.asar"), of("Chat"));
        assert_eq!(called("script:/usr/lib/notes"), of("Notes"));
        assert_eq!(
            called("script:/usr/lib/h/app.asar"),
            (None, Some("h".to_owned()))
        );
        assert_eq!(
            called("script:/opt/Draw/resources/app"),
            (None, Some("Draw".to_owned()))
        );
    }

    #[test]
    fn the_program_behind_a_process_is_found_by_what_its_entry_begins() {
        let entry = |id: &str, command: &str| Entry {
            id: id.to_owned(),
            ..Entry::of_a_command(id.to_owned(), command.to_owned())
        };
        let entries = [
            entry(
                "org.mozilla.firefox",
                "env MOZ=1 /usr/lib/firefox/firefox %u",
            ),
            entry("org.gnome.Geary", "geary-wrapped"),
        ];
        let found =
            |program: &str| behind(&entries, Path::new(program)).map(|entry| entry.id.as_str());

        assert_eq!(
            found("/usr/lib/firefox/firefox"),
            Some("org.mozilla.firefox")
        );
        assert_eq!(found("/usr/bin/geary"), Some("org.gnome.Geary"));
        assert_eq!(found("/usr/bin/env"), None);
        assert_eq!(found("/"), None);

        let called = |program: &str| kept_by(&entries, program).1;

        assert_eq!(
            called("flatpak:org.gnome.Geary").as_deref(),
            Some("org.gnome.Geary")
        );
        assert_eq!(
            called("appimage:Cursor/usr/bin/cursor").as_deref(),
            Some("cursor")
        );
        assert_eq!(
            called("/usr/lib/vde/vde-askpass").as_deref(),
            Some("SSH & Git")
        );
        assert_eq!(called("?"), None);
    }
}
