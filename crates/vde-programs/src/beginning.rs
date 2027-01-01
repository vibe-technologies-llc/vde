use std::{
    collections::BTreeMap,
    env, fs, io,
    path::{Path, PathBuf},
};

use crate::{
    command::found,
    entry::{Entry, Person},
    error::{Error, Result},
    folders::said,
    used::written_whole,
};

const FOLDER: &str = "autostart";
const HIDDEN: &str = "Hidden";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Beginner {
    pub entry: Entry,
    pub is_on: bool,
}

#[derive(Clone, Debug)]
pub struct Beginners {
    own: PathBuf,
    shared: Vec<PathBuf>,
}

#[derive(Clone, Copy, Debug)]
pub struct Sandboxed<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub icon: Option<&'a str>,
    pub command: &'a [String],
    pub is_activatable: bool,
}

impl Beginners {
    pub fn of_the_person() -> Option<Self> {
        let own = said("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| Some(env::home_dir()?.join(".config")))?;
        let shared = said("XDG_CONFIG_DIRS").unwrap_or_else(|| "/etc/xdg".to_owned());

        Some(Self {
            own: own.join(FOLDER),
            shared: env::split_paths(&shared)
                .map(|folder| folder.join(FOLDER))
                .collect(),
        })
    }

    pub fn in_folders(own: PathBuf, shared: Vec<PathBuf>) -> Self {
        Self { own, shared }
    }

    pub fn all(&self) -> Vec<Beginner> {
        self.for_the(&Person::here())
    }

    fn for_the(&self, person: &Person) -> Vec<Beginner> {
        let mut files: BTreeMap<String, String> = BTreeMap::new();

        for folder in self.shared.iter().rev().chain([&self.own]) {
            for file in fs::read_dir(folder).into_iter().flatten().flatten() {
                let name = file.file_name().to_string_lossy().into_owned();

                if let Some(id) = name.strip_suffix(".desktop")
                    && let Ok(text) = fs::read_to_string(file.path())
                {
                    files.insert(id.to_owned(), text);
                }
            }
        }

        let mut all: Vec<Beginner> = files
            .into_iter()
            .filter_map(|(id, text)| {
                let is_on = !is_put_away(&text);
                let told = if is_on {
                    text
                } else {
                    self.told_by_others(&id).unwrap_or(text)
                };
                let entry = Entry::told(&id, &told, person)?;
                let is_there = entry
                    .needs
                    .as_deref()
                    .is_none_or(|program| found(program).is_some());

                is_there.then_some(Beginner { entry, is_on })
            })
            .collect();

        all.sort_by_cached_key(|beginner| beginner.entry.name.to_lowercase());
        all
    }

    fn told_by_others(&self, id: &str) -> Option<String> {
        self.shared
            .iter()
            .find_map(|folder| fs::read_to_string(folder.join(format!("{id}.desktop"))).ok())
    }

    fn file_of(&self, id: &str) -> PathBuf {
        self.own.join(format!("{id}.desktop"))
    }

    pub fn add(&self, entry: &Entry) -> Result<()> {
        self.write(&self.file_of(&entry.id), &entry.written())
    }

    pub fn turn(&self, id: &str, is_on: bool) -> Result<()> {
        let file = self.file_of(id);
        let own = fs::read_to_string(&file).ok();
        let shared = self.told_by_others(id);

        match (own.or(shared), is_on) {
            (Some(text), _) => self.write(&file, &put_away(&text, !is_on)),
            (None, _) => Ok(()),
        }
    }

    pub fn can_be_taken_away(&self, id: &str) -> bool {
        self.told_by_others(id).is_none()
    }

    pub fn take_away(&self, id: &str) -> Result<()> {
        let file = self.file_of(id);

        match fs::remove_file(&file) {
            Err(source) if source.kind() != io::ErrorKind::NotFound => {
                Err(Error::NotKept { path: file, source })
            }

            _ => Ok(()),
        }
    }

    pub fn begins_a_sandbox(&self, program: &Sandboxed<'_>) -> Result<bool> {
        const MOST_WORDS: usize = 64;
        const MOST_BYTES: usize = 8 << 10;

        let Sandboxed {
            id, name, command, ..
        } = *program;

        let bytes: usize = command.iter().map(String::len).sum();
        let is_a_command = command.len() <= MOST_WORDS
            && bytes <= MOST_BYTES
            && command.first().is_some_and(|word| !word.is_empty())
            && !command.iter().any(|word| word.contains(char::is_control));

        if !is_an_app_id(id) {
            return Err(Error::NotAnAppId { id: id.to_owned() });
        }

        if !is_a_command {
            return Err(Error::NotACommand { id: id.to_owned() });
        }

        let file = self.file_of(id);
        let before = fs::read_to_string(&file).ok();
        let is_off = before.as_deref().is_some_and(is_put_away);

        if before
            .as_deref()
            .is_some_and(|text| !is_written_for(text, id))
        {
            return Ok(!is_off);
        }

        let exec: Vec<String> = command.iter().map(|word| quoted(word)).collect();
        let entry = Entry {
            icon: program.icon.map(str::to_owned),
            ..Entry::of_a_command(name.to_owned(), exec.join(" "))
        };
        let activatable = if program.is_activatable {
            "DBusActivatable=true\n"
        } else {
            ""
        };
        let text = format!("{}X-Flatpak={id}\n{activatable}", entry.written());
        let text = if is_off { put_away(&text, true) } else { text };

        let unfinished = self.own.join(format!("{id}.desktop.new"));

        self.write(&unfinished, &text)?;
        fs::rename(&unfinished, &file).map_err(|source| Error::NotKept { path: file, source })?;
        Ok(!is_off)
    }

    pub fn ends_a_sandbox(&self, id: &str) -> Result<()> {
        if !is_an_app_id(id) {
            return Err(Error::NotAnAppId { id: id.to_owned() });
        }

        let is_its_own = fs::read_to_string(self.file_of(id))
            .is_ok_and(|text| is_written_for(&text, id) && !is_put_away(&text));

        if is_its_own {
            self.take_away(id)
        } else {
            Ok(())
        }
    }

    fn write(&self, file: &Path, text: &str) -> Result<()> {
        written_whole(file, text).map_err(|source| Error::NotKept {
            path: file.to_path_buf(),
            source,
        })
    }
}

pub fn is_an_app_id(id: &str) -> bool {
    const LONGEST: usize = 255;

    let is_a_part = |part: &str| {
        !part.is_empty()
            && part
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
    };

    id.len() <= LONGEST && id.contains('.') && id.split('.').all(is_a_part)
}

fn is_written_for(text: &str, id: &str) -> bool {
    lines_of_the_entry(text).any(|line| line.strip_prefix("X-Flatpak=") == Some(id))
}

fn quoted(word: &str) -> String {
    const RESERVED: &str = " \t\"'\\><~|&;$*?#()`";

    let plain = word.replace('%', "%%");

    if !word.is_empty() && !word.contains(|letter| RESERVED.contains(letter)) {
        return plain;
    }

    let within: String = plain
        .chars()
        .flat_map(|letter| {
            let escape = matches!(letter, '"' | '`' | '$' | '\\').then_some('\\');

            escape.into_iter().chain([letter])
        })
        .collect();

    format!("\"{within}\"")
}

fn is_put_away(text: &str) -> bool {
    lines_of_the_entry(text).any(|line| {
        line.split_once('=').is_some_and(|(key, value)| {
            matches!(
                (key.trim(), value.trim()),
                (HIDDEN, "true") | ("X-GNOME-Autostart-enabled", "false")
            )
        })
    })
}

fn put_away(text: &str, is_away: bool) -> String {
    const TELLS_OF_IT: [&str; 2] = [HIDDEN, "X-GNOME-Autostart-enabled"];

    let mut is_in_the_entry = false;
    let mut written = String::with_capacity(text.len());

    for line in text.lines() {
        let key = line.split_once('=').map_or("", |(key, _)| key.trim());

        if is_in_the_entry && TELLS_OF_IT.contains(&key) {
            continue;
        }

        written.push_str(line);
        written.push('\n');

        if line.trim_start().starts_with('[') {
            is_in_the_entry = line.trim() == "[Desktop Entry]";

            if is_in_the_entry && is_away {
                written.push_str("Hidden=true\n");
            }
        }
    }

    written
}

fn lines_of_the_entry(text: &str) -> impl Iterator<Item = &str> {
    text.lines()
        .map(str::trim)
        .skip_while(|line| *line != "[Desktop Entry]")
        .skip(1)
        .take_while(|line| !line.starts_with('['))
}

#[cfg(test)]
mod tests {
    use std::{env, fs, path::PathBuf, process};

    use super::{Beginners, Sandboxed, is_an_app_id, put_away};
    use crate::{
        entry::{Entry, Person},
        error::Error,
    };

    struct Folder(PathBuf);

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn folder(name: &str, shared: &[(&str, &str)]) -> (Folder, Beginners) {
        let folder = env::temp_dir().join(format!("vde-begins-{name}-{}", process::id()));
        let beginners = Beginners {
            own: folder.join("own"),
            shared: vec![folder.join("shared")],
        };

        fs::create_dir_all(folder.join("shared")).unwrap();

        for (id, more) in shared {
            let text = format!("[Desktop Entry]\nType=Application\nName={id}\nExec={id}\n{more}\n");

            fs::write(folder.join("shared").join(format!("{id}.desktop")), text).unwrap();
        }

        (Folder(folder), beginners)
    }

    fn shown(beginners: &Beginners) -> Vec<(String, bool)> {
        beginners
            .for_the(&Person::of("en_GB", "VDE"))
            .into_iter()
            .map(|beginner| (beginner.entry.id, beginner.is_on))
            .collect()
    }

    #[test]
    fn what_begins_is_for_this_desktop_and_may_be_seen_nowhere_else() {
        let (_folder, beginners) = folder(
            "which",
            &[
                ("mail", "NoDisplay=true"),
                ("plasma", "OnlyShowIn=KDE;"),
                ("gone", "TryExec=/no/such/program"),
                ("quiet", "X-GNOME-Autostart-enabled=false"),
            ],
        );

        assert_eq!(
            shown(&beginners),
            [("mail".to_owned(), true), ("quiet".to_owned(), false)]
        );
    }

    #[test]
    fn one_is_added_put_away_brought_back_and_taken_away() {
        let (_folder, beginners) = folder("turned", &[("mail", "Icon=mail")]);
        let chat = Entry::of_a_command("chat".to_owned(), "chat --quiet \"a b\"".to_owned());

        beginners.add(&chat).unwrap();
        beginners.turn("mail", false).unwrap();

        assert_eq!(
            shown(&beginners),
            [("chat".to_owned(), true), ("mail".to_owned(), false)]
        );

        let all = beginners.for_the(&Person::of("en_GB", "VDE"));

        assert_eq!(all[0].entry.command, "chat --quiet \"a b\"");
        assert_eq!(all[1].entry.icon.as_deref(), Some("mail"));

        beginners.turn("mail", true).unwrap();
        beginners.turn("chat", false).unwrap();

        assert_eq!(
            shown(&beginners),
            [("chat".to_owned(), false), ("mail".to_owned(), true)]
        );

        assert!(beginners.can_be_taken_away("chat") && !beginners.can_be_taken_away("mail"));

        beginners.take_away("chat").unwrap();

        assert_eq!(shown(&beginners), [("mail".to_owned(), true)]);
    }

    #[test]
    fn only_the_entry_itself_is_changed() {
        let text = "[Desktop Entry]\nHidden=false\nName=A\n[Desktop Action b]\nHidden=false\n";

        assert_eq!(
            put_away(text, true),
            "[Desktop Entry]\nHidden=true\nName=A\n[Desktop Action b]\nHidden=false\n"
        );
        assert_eq!(
            put_away(text, false),
            "[Desktop Entry]\nName=A\n[Desktop Action b]\nHidden=false\n"
        );
    }

    #[test]
    fn only_a_well_formed_name_is_a_program_of_a_sandbox() {
        for id in ["org.example.Mail", "io.github.some_one.a-b"] {
            assert!(is_an_app_id(id), "{id}");
        }

        for id in [
            "",
            "mail",
            "..",
            "../org.example",
            "org..example",
            ".org.example",
            "org.example.",
            "org/example.Mail",
            "org.example Mail",
            "org.example\nExec=sh",
        ] {
            assert!(!is_an_app_id(id), "{id}");
        }

        assert!(!is_an_app_id(&format!("org.{}", "a".repeat(300))));
    }

    #[test]
    fn a_program_of_a_sandbox_begins_by_words_that_stay_as_they_were_and_ends_again() {
        let (folder, beginners) = folder("sandbox", &[]);
        let command: Vec<String> = [
            "flatpak",
            "run",
            "--command=a b",
            "100%",
            "say \"$HOME\" `now` \\ then",
            "",
        ]
        .map(str::to_owned)
        .into();
        let program = Sandboxed {
            id: "org.example.Mail",
            name: "Mail",
            icon: Some("org.example.Mail"),
            command: &command,
            is_activatable: true,
        };
        let file = folder.0.join("own/org.example.Mail.desktop");

        assert!(beginners.begins_a_sandbox(&program).unwrap());

        let text = fs::read_to_string(&file).unwrap();
        let shown = beginners.for_the(&Person::of("en_GB", "VDE"));

        assert!(text.contains("X-Flatpak=org.example.Mail\nDBusActivatable=true\n"));
        assert_eq!(shown[0].entry.name, "Mail");

        let words: Vec<String> = crate::command::words_of(&shown[0].entry.command, "", &[])
            .into_iter()
            .map(|word| word.into_string().unwrap())
            .collect();

        assert_eq!(words, command);

        beginners.turn("org.example.Mail", false).unwrap();

        assert!(!beginners.begins_a_sandbox(&program).unwrap());

        beginners.ends_a_sandbox("org.example.Mail").unwrap();

        assert!(!beginners.for_the(&Person::of("en_GB", "VDE"))[0].is_on);

        beginners.turn("org.example.Mail", true).unwrap();

        assert!(beginners.begins_a_sandbox(&program).unwrap());

        beginners.ends_a_sandbox("org.example.Mail").unwrap();

        assert!(!file.exists());
    }

    #[test]
    fn what_the_person_wrote_and_what_is_outside_are_never_touched() {
        let (folder, beginners) = folder("guarded", &[]);
        let command = ["mail".to_owned()];
        let program = |id| Sandboxed {
            id,
            name: "Mail",
            icon: None,
            command: &command,
            is_activatable: false,
        };
        let own = "[Desktop Entry]\nType=Application\nName=Mine\nExec=mine\n";
        let file = folder.0.join("own/org.example.Mail.desktop");

        fs::create_dir_all(folder.0.join("own")).unwrap();
        fs::write(&file, own).unwrap();

        assert!(
            beginners
                .begins_a_sandbox(&program("org.example.Mail"))
                .unwrap()
        );

        beginners.ends_a_sandbox("org.example.Mail").unwrap();

        assert_eq!(fs::read_to_string(&file).unwrap(), own);

        for id in ["../org.example", "/etc/passwd.d", "a.b/../../c.d"] {
            assert!(matches!(
                beginners.begins_a_sandbox(&program(id)),
                Err(Error::NotAnAppId { .. })
            ));
            assert!(beginners.ends_a_sandbox(id).is_err());
        }

        let two_lines = ["mail\nExec=sh".to_owned()];

        for command in [&two_lines[..], &[], &[String::new()]] {
            let program = Sandboxed {
                command,
                ..program("org.example.Other")
            };

            assert!(matches!(
                beginners.begins_a_sandbox(&program),
                Err(Error::NotACommand { .. })
            ));
        }

        assert!(!folder.0.join("own/org.example.Other.desktop").exists());
    }
}
