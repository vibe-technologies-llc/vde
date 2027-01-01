use std::{
    collections::HashMap,
    env, fs, io,
    path::{Path, PathBuf},
    process,
};

use crate::{
    entry::{Entry, Person},
    error::{Error, Result},
    folders::{of_data, said},
    mimes::Mimes,
    programs::{GIVE_WAY_TO_OTHERS, all},
};

const FILE: &str = "mimeapps.list";
const USUAL: &str = "[Default Applications]";
const ADDED: &str = "[Added Associations]";
const REMOVED: &str = "[Removed Associations]";

#[derive(Clone, Debug, Default)]
pub struct Openers {
    entries: Vec<Entry>,
    usual: HashMap<String, Vec<String>>,
    added: HashMap<String, Vec<String>>,
    removed: HashMap<String, Vec<String>>,
}

impl Openers {
    pub fn load() -> Self {
        Self::with(all(), &lists(&list_folders(), &Person::here().desktops))
    }

    pub fn with(entries: Vec<Entry>, lists: &[PathBuf]) -> Self {
        let mut openers = Self {
            entries,
            ..Self::default()
        };

        for list in lists {
            openers.learn(&fs::read_to_string(list).unwrap_or_default());
        }

        openers
    }

    fn learn(&mut self, text: &str) {
        let mut section = "";

        for line in text.lines().map(str::trim) {
            if line.starts_with('[') {
                section = line;
                continue;
            }

            let known = match section {
                USUAL => &mut self.usual,
                ADDED => &mut self.added,
                REMOVED => &mut self.removed,
                _ => continue,
            };

            if let Some((mime, programs)) = line.split_once('=') {
                known
                    .entry(mime.trim().to_owned())
                    .or_default()
                    .extend(ids_in(programs).map(str::to_owned));
            }
        }
    }

    pub fn of(&self, mime: &str, mimes: &Mimes) -> Vec<&Entry> {
        let mut found: Vec<&Entry> = Vec::new();

        for mime in mimes.lineage(mime) {
            let is_said_in = |known: &HashMap<String, Vec<String>>, entry: &Entry| {
                known.get(&mime).is_some_and(|ids| ids.contains(&entry.id))
            };
            let named = [&self.usual, &self.added]
                .into_iter()
                .filter_map(|known| known.get(&mime))
                .flatten()
                .filter_map(|id| self.entries.iter().find(|entry| entry.id == *id));
            let mut saying_so: Vec<&Entry> = self
                .entries
                .iter()
                .filter(|entry| {
                    entry
                        .opens
                        .iter()
                        .any(|opened| mimes.known_as(opened) == mime)
                        && !is_said_in(&self.removed, entry)
                })
                .collect();

            saying_so.sort_by_key(|entry| GIVE_WAY_TO_OTHERS.contains(&entry.id.as_str()));

            for entry in named.chain(saying_so) {
                if !found.iter().any(|known| known.id == entry.id) {
                    found.push(entry);
                }
            }
        }

        found
    }

    pub fn of_any(&self, wanted: &[&str], mimes: &Mimes) -> Vec<&Entry> {
        let mut found: Vec<&Entry> = Vec::new();

        for mime in wanted {
            for kind in mimes.lineage(mime) {
                let Some(ids) = self.usual.get(&kind) else {
                    continue;
                };

                for id in ids {
                    if let Some(entry) = self.entries.iter().find(|entry| entry.id == *id)
                        && !found.iter().any(|known| known.id == entry.id)
                    {
                        found.push(entry);
                    }
                }
            }
        }

        for mime in wanted {
            for entry in self.of(mime, mimes) {
                if !found.iter().any(|known| known.id == entry.id) {
                    found.push(entry);
                }
            }
        }

        found
    }

    pub fn programs(&self) -> &[Entry] {
        &self.entries
    }

    pub fn remember_usual(&mut self, mimes: &[&str], id: &str) {
        for mime in mimes {
            let known = self.usual.entry((*mime).to_owned()).or_default();

            known.retain(|known| known != id);
            known.insert(0, id.to_owned());
        }
    }

    pub fn make_usual(&mut self, mime: &str, id: &str) -> Result<()> {
        self.make_usual_for(&[mime], id)
    }

    pub fn make_usual_for(&mut self, mimes: &[&str], id: &str) -> Result<()> {
        let path = own_folder().ok_or(Error::NoFolderForSettings)?.join(FILE);

        self.make_usual_in(&path, mimes, id)
    }

    pub fn make_usual_in(&mut self, path: &Path, mimes: &[&str], id: &str) -> Result<()> {
        if mimes.is_empty() {
            return Ok(());
        }

        let path = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let before = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
            Err(source) => return Err(Error::NotKept { path, source }),
        };
        let after = mimes
            .iter()
            .fold(before.clone(), |text, mime| with_the_usual(&text, mime, id));

        if after != before {
            kept(&path, &after).map_err(|source| Error::NotKept { path, source })?;
        }

        self.remember_usual(mimes, id);
        Ok(())
    }
}

pub(crate) fn kept(path: &Path, text: &str) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }

    let beside = path.with_added_extension(format!("{}.new", process::id()));

    fs::write(&beside, text)
        .and_then(|()| fs::rename(&beside, path))
        .inspect_err(|_| {
            let _ = fs::remove_file(&beside);
        })
}

pub(crate) fn own_folder() -> Option<PathBuf> {
    said("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| Some(env::home_dir()?.join(".config")))
}

fn list_folders() -> Vec<PathBuf> {
    let shared = said("XDG_CONFIG_DIRS").unwrap_or_else(|| "/etc/xdg".to_owned());

    own_folder()
        .into_iter()
        .chain(env::split_paths(&shared))
        .chain(
            of_data()
                .into_iter()
                .map(|folder| folder.join("applications")),
        )
        .collect()
}

fn lists(folders: &[PathBuf], desktops: &[String]) -> Vec<PathBuf> {
    folders
        .iter()
        .flat_map(|folder| {
            desktops
                .iter()
                .map(|desktop| folder.join(format!("{}-{FILE}", desktop.to_lowercase())))
                .chain([folder.join(FILE)])
        })
        .collect()
}

fn ids_in(programs: &str) -> impl Iterator<Item = &str> {
    programs
        .split(';')
        .map(str::trim)
        .filter(|program| !program.is_empty())
        .map(|program| program.strip_suffix(".desktop").unwrap_or(program))
}

fn with_the_usual(text: &str, mime: &str, id: &str) -> String {
    let line = format!("{mime}={id}.desktop;");
    let is_it = |line: &str| {
        line.split_once('=')
            .is_some_and(|(known, _)| known.trim() == mime)
    };
    let mut lines: Vec<String> = Vec::new();
    let mut is_among_the_usual = false;
    let mut is_said = false;

    for before in text.lines() {
        let is_a_section = before.trim().starts_with('[');

        if is_a_section && is_among_the_usual && !is_said {
            let end = lines
                .iter()
                .rposition(|line| !line.trim().is_empty())
                .map_or(0, |at| at + 1);

            lines.insert(end, line.clone());
            is_said = true;
        }

        if is_a_section {
            is_among_the_usual = before.trim() == USUAL;
        }

        if is_among_the_usual && is_it(before) {
            if !is_said {
                lines.push(line.clone());
                is_said = true;
            }
        } else {
            lines.push(before.to_owned());
        }
    }

    if !is_said {
        if !is_among_the_usual {
            if !lines.is_empty() {
                lines.push(String::new());
            }

            lines.push(USUAL.to_owned());
        }

        lines.push(line);
    }

    lines.join("\n") + "\n"
}

#[cfg(test)]
mod tests {
    use std::{env, fs, path::PathBuf, process, thread};

    use super::{Openers, lists, with_the_usual};
    use crate::{
        entry::{Entry, Person},
        mimes::Mimes,
    };

    fn entry(id: &str, opens: &str) -> Entry {
        let text =
            format!("[Desktop Entry]\nType=Application\nName={id}\nExec={id} %U\nMimeType={opens}");

        Entry::read(id, &text, &Person::default()).unwrap()
    }

    #[test]
    fn what_marks_pictures_comes_after_what_shows_them_until_it_is_chosen() {
        let mut openers = Openers::with(
            vec![
                entry("vde-shot", "image/png;"),
                entry("zebra", "image/png;"),
            ],
            &[],
        );
        let first = |openers: &Openers| {
            openers
                .of("image/png", &Mimes::default())
                .first()
                .map(|entry| entry.id.clone())
        };

        assert_eq!(first(&openers).as_deref(), Some("zebra"));

        openers.remember_usual(&["image/png"], "vde-shot");

        assert_eq!(first(&openers).as_deref(), Some("vde-shot"));
    }

    #[test]
    fn the_usual_program_comes_first_and_one_that_was_taken_off_does_not_come() {
        let mut openers = Openers::with(
            vec![
                entry("editor", "text/plain;"),
                entry("viewer", "image/png;text/x-csrc;"),
                entry("painter", "image/png"),
                entry("reader", "image/png"),
            ],
            &[],
        );
        let of = |openers: &Openers, mime: &str| -> Vec<String> {
            openers
                .of(mime, &Mimes::default())
                .iter()
                .map(|entry| entry.id.clone())
                .collect()
        };

        openers.learn(
            "[Default Applications]\nimage/png=no-such.desktop;painter.desktop;\n\n\
             [Removed Associations]\nimage/png=reader.desktop\n[Added Associations]\n\
             image/png=editor.desktop",
        );

        assert_eq!(of(&openers, "image/png"), ["painter", "editor", "viewer"]);
        assert_eq!(of(&openers, "text/x-csrc"), ["viewer", "editor"]);
        assert_eq!(of(&openers, "video/mp4"), Vec::<String>::new());
    }

    #[test]
    fn what_a_desktop_says_comes_before_what_all_say_folder_by_folder() {
        let folders = [PathBuf::from("/a"), PathBuf::from("/b")];

        assert_eq!(
            lists(&folders, &["VDE".to_owned()]),
            [
                "/a/vde-mimeapps.list",
                "/a/mimeapps.list",
                "/b/vde-mimeapps.list",
                "/b/mimeapps.list"
            ]
            .map(PathBuf::from)
        );
    }

    #[test]
    fn a_program_is_made_the_usual_one_and_everything_else_stays_as_it_was() {
        assert_eq!(
            with_the_usual("", "image/png", "viewer"),
            "[Default Applications]\nimage/png=viewer.desktop;\n"
        );
        assert_eq!(
            with_the_usual(
                "[Added Associations]\nimage/png=a.desktop;\n\n[Default Applications]\n\
                 image/png=b.desktop\ntext/plain=c.desktop\n",
                "image/png",
                "viewer"
            ),
            "[Added Associations]\nimage/png=a.desktop;\n\n[Default Applications]\n\
             image/png=viewer.desktop;\ntext/plain=c.desktop\n"
        );
        assert_eq!(
            with_the_usual(
                "[Default Applications]\ntext/plain=c.desktop\n\n[Added Associations]\n",
                "image/png",
                "viewer"
            ),
            "[Default Applications]\ntext/plain=c.desktop\nimage/png=viewer.desktop;\n\n\
             [Added Associations]\n"
        );
    }

    #[test]
    fn several_kinds_are_set_together_without_disturbing_the_rest_of_the_file() {
        let folder = env::temp_dir().join(format!(
            "vde-openers-{}-{:?}",
            process::id(),
            thread::current().id()
        ));
        let path = folder.join("mimeapps.list");
        let before = "# kept\n[Added Associations]\ntext/plain=notes.desktop;\n\n\
                      [Default Applications]\ntext/plain=notes.desktop;\n";

        fs::create_dir_all(&folder).unwrap();
        fs::write(&path, before).unwrap();

        let entries = vec![
            entry(
                "fox",
                "x-scheme-handler/http;x-scheme-handler/https;text/html;",
            ),
            entry("bird", "x-scheme-handler/http;x-scheme-handler/https;"),
            entry("notes", "text/plain;"),
        ];
        let mut openers = Openers::with(entries, std::slice::from_ref(&path));
        let web = [
            "x-scheme-handler/http",
            "x-scheme-handler/https",
            "text/html",
        ];

        openers.make_usual_in(&path, &[], "fox").unwrap();

        assert_eq!(fs::read_to_string(&path).unwrap(), before);

        openers.make_usual_in(&path, &web, "bird").unwrap();

        let after = fs::read_to_string(&path).unwrap();

        assert!(after.starts_with("# kept\n[Added Associations]\ntext/plain=notes.desktop;\n"));
        assert!(after.contains("text/plain=notes.desktop;\n"));
        assert!(after.contains("x-scheme-handler/http=bird.desktop;\n"));
        assert!(after.contains("x-scheme-handler/https=bird.desktop;\n"));
        assert!(after.contains("text/html=bird.desktop;\n"));

        let chosen: Vec<&str> = openers
            .of_any(&web[..2], &Mimes::default())
            .into_iter()
            .map(|entry| entry.id.as_str())
            .collect();

        assert_eq!(chosen, ["bird", "fox"]);

        let reread = Openers::with(openers.programs().to_vec(), std::slice::from_ref(&path));
        let reread_chosen: Vec<&str> = reread
            .of_any(&web[..2], &Mimes::default())
            .into_iter()
            .map(|entry| entry.id.as_str())
            .collect();

        assert_eq!(reread_chosen, ["bird", "fox"]);

        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_default_for_any_of_the_kinds_comes_first_without_duplicates() {
        let mut openers = Openers::with(
            vec![
                entry("first", "image/png;image/jpeg;"),
                entry("second", "image/jpeg;image/webp;"),
                entry("third", "image/png;"),
            ],
            &[],
        );

        openers.learn("[Default Applications]\nimage/jpeg=second.desktop;\n");

        let found: Vec<&str> = openers
            .of_any(
                &["image/png", "image/jpeg", "image/webp"],
                &Mimes::default(),
            )
            .into_iter()
            .map(|entry| entry.id.as_str())
            .collect();

        assert_eq!(found, ["second", "first", "third"]);
    }
}
