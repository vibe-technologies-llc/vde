use std::{
    collections::{BTreeSet, HashMap},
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
    saying_so: HashMap<String, Vec<usize>>,
    before_own: HashMap<String, Vec<String>>,
    own: HashMap<String, Vec<String>>,
    after_own: HashMap<String, Vec<String>>,
    added: HashMap<String, Vec<String>>,
    removed: HashMap<String, Vec<String>>,
}

#[derive(Clone, Copy)]
enum Layer {
    BeforeOwn,
    Own,
    AfterOwn,
}

impl Openers {
    pub fn own_list_path() -> Option<PathBuf> {
        own_folder().map(|folder| folder.join(FILE))
    }

    pub fn load() -> Self {
        let own = Self::own_list_path();
        let all_lists = lists(&list_folders(), &Person::here().desktops);

        Self::with_lists(all(), own.as_deref(), &all_lists)
    }

    pub fn with(entries: Vec<Entry>, lists: &[PathBuf]) -> Self {
        Self::with_lists(entries, lists.first().map(PathBuf::as_path), lists)
    }

    pub fn with_lists(entries: Vec<Entry>, own: Option<&Path>, lists: &[PathBuf]) -> Self {
        let mut openers = Self {
            saying_so: places_by_type(&entries),
            entries,
            ..Self::default()
        };
        let own_at = own.and_then(|own| lists.iter().position(|list| list.as_path() == own));

        if let Some(own) = own
            && own_at.is_none()
        {
            openers.learn_in(&fs::read_to_string(own).unwrap_or_default(), Layer::Own);
        }

        for (place, list) in lists.iter().enumerate() {
            let layer = match own_at {
                Some(at) if place < at => Layer::BeforeOwn,
                Some(at) if place == at => Layer::Own,
                _ => Layer::AfterOwn,
            };

            openers.learn_in(&fs::read_to_string(list).unwrap_or_default(), layer);
        }

        openers
    }

    #[cfg(test)]
    fn learn(&mut self, text: &str) {
        self.learn_in(text, Layer::Own);
    }

    fn learn_in(&mut self, text: &str, layer: Layer) {
        let mut section = "";

        for line in text.lines().map(str::trim) {
            if line.starts_with('[') {
                section = line;
                continue;
            }

            let known = match section {
                USUAL => match layer {
                    Layer::BeforeOwn => &mut self.before_own,
                    Layer::Own => &mut self.own,
                    Layer::AfterOwn => &mut self.after_own,
                },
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
        self.of_layers(
            mime,
            mimes,
            &[&self.before_own, &self.own, &self.after_own, &self.added],
        )
    }

    pub fn of_without_own(&self, mime: &str, mimes: &Mimes) -> Vec<&Entry> {
        self.of_layers(
            mime,
            mimes,
            &[&self.before_own, &self.after_own, &self.added],
        )
    }

    fn of_layers(
        &self,
        mime: &str,
        mimes: &Mimes,
        layers: &[&HashMap<String, Vec<String>>],
    ) -> Vec<&Entry> {
        let mut found: Vec<&Entry> = Vec::new();

        for mime in mimes.lineage(mime) {
            let is_said_in = |known: &HashMap<String, Vec<String>>, entry: &Entry| {
                ids_for(known, &mime, mimes).any(|id| id == entry.id)
            };
            let named = layers
                .iter()
                .flat_map(|known| ids_for(known, &mime, mimes))
                .filter_map(|id| self.entries.iter().find(|entry| entry.id == id));
            let mut saying_so: Vec<&Entry> = self
                .places_saying_so(&mime, mimes)
                .into_iter()
                .map(|place| &self.entries[place])
                .filter(|entry| !is_said_in(&self.removed, entry))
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

    fn places_saying_so(&self, mime: &str, mimes: &Mimes) -> Vec<usize> {
        if mimes.known_as(mime) != mime {
            return Vec::new();
        }

        let mut places: Vec<usize> = std::iter::once(mime)
            .chain(mimes.aliases_of(mime).iter().map(String::as_str))
            .filter_map(|name| self.saying_so.get(name))
            .flatten()
            .copied()
            .collect();

        places.sort_unstable();
        places.dedup();

        places
    }

    pub fn of_any(&self, wanted: &[&str], mimes: &Mimes) -> Vec<&Entry> {
        let mut found: Vec<&Entry> = Vec::new();
        let usual_layers = [&self.before_own, &self.own, &self.after_own];

        for mime in wanted {
            for kind in mimes.lineage(mime) {
                for id in usual_layers
                    .iter()
                    .flat_map(|known| ids_for(known, &kind, mimes))
                {
                    if let Some(entry) = self.entries.iter().find(|entry| entry.id == id)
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

    pub fn own_choice<'a>(&'a self, mime: &str, mimes: &Mimes) -> Option<&'a str> {
        ids_for(&self.own, mimes.known_as(mime), mimes).next()
    }

    pub fn usual_id<'a>(&'a self, mime: &str, mimes: &Mimes) -> Option<&'a str> {
        let canonical = mimes.known_as(mime);

        [&self.before_own, &self.own, &self.after_own]
            .into_iter()
            .flat_map(|known| ids_for(known, canonical, mimes))
            .next()
    }

    pub fn file_types(&self, mimes: &Mimes) -> Vec<String> {
        let mut types = BTreeSet::new();

        for mime in self
            .entries
            .iter()
            .flat_map(|entry| entry.opens.iter().map(String::as_str))
            .chain(self.own.keys().map(String::as_str))
        {
            let canonical = mimes.known_as(mime);

            if is_file_type(canonical) {
                types.insert(canonical.to_owned());
            }
        }

        types.into_iter().collect()
    }

    pub fn programs(&self) -> &[Entry] {
        &self.entries
    }

    pub fn remember_usual(&mut self, mimes: &[&str], id: &str) {
        for mime in mimes {
            let known = self.own.entry((*mime).to_owned()).or_default();

            known.retain(|known| known != id);
            known.insert(0, id.to_owned());
        }
    }

    pub fn forget_usual(&mut self, mime: &str, mimes: &Mimes) {
        let canonical = mimes.known_as(mime);

        self.own.remove(canonical);

        for alias in mimes.aliases_of(canonical) {
            self.own.remove(alias);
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

    pub fn take_back(&mut self, mime: &str, mimes: &Mimes) -> Result<()> {
        let path = own_folder().ok_or(Error::NoFolderForSettings)?.join(FILE);

        self.take_back_in(&path, mime, mimes)
    }

    pub fn take_back_in(&mut self, path: &Path, mime: &str, mimes: &Mimes) -> Result<()> {
        let path = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let before = match fs::read_to_string(&path) {
            Ok(text) => text,

            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                self.forget_usual(mime, mimes);
                return Ok(());
            }

            Err(source) => return Err(Error::NotKept { path, source }),
        };
        let canonical = mimes.known_as(mime);
        let keys: Vec<&str> = std::iter::once(canonical)
            .chain(mimes.aliases_of(canonical).iter().map(String::as_str))
            .collect();

        let after = without_the_usual(&before, &keys);

        if after != before {
            kept(&path, &after).map_err(|source| Error::NotKept { path, source })?;
        }

        self.forget_usual(mime, mimes);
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

fn places_by_type(entries: &[Entry]) -> HashMap<String, Vec<usize>> {
    let mut places: HashMap<String, Vec<usize>> = HashMap::new();

    for (place, entry) in entries.iter().enumerate() {
        for mime in &entry.opens {
            places.entry(mime.clone()).or_default().push(place);
        }
    }

    places
}

fn is_file_type(mime: &str) -> bool {
    mime.contains('/') && !mime.starts_with("x-scheme-handler/") && !mime.starts_with("inode/")
}

fn ids_for<'a>(
    known: &'a HashMap<String, Vec<String>>,
    canonical: &str,
    mimes: &Mimes,
) -> impl Iterator<Item = &'a str> {
    let direct = known
        .get(canonical)
        .into_iter()
        .flatten()
        .map(String::as_str);
    let aliased = mimes
        .aliases_of(canonical)
        .iter()
        .filter_map(|alias| known.get(alias))
        .flatten()
        .map(String::as_str);

    direct.chain(aliased)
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

fn without_the_usual(text: &str, mimes: &[&str]) -> String {
    let is_removed = |line: &str| {
        line.split_once('=')
            .is_some_and(|(known, _)| mimes.contains(&known.trim()))
    };
    let mut sections: Vec<(Option<String>, Vec<String>)> = Vec::new();
    let mut header: Option<String> = None;
    let mut body: Vec<String> = Vec::new();

    for line in text.lines() {
        if line.trim().starts_with('[') {
            if header.is_some() || !body.is_empty() {
                sections.push((header.take(), std::mem::take(&mut body)));
            }

            header = Some(line.to_owned());
        } else {
            body.push(line.to_owned());
        }
    }

    if header.is_some() || !body.is_empty() {
        sections.push((header, body));
    }

    let mut out: Vec<String> = Vec::new();

    for (header, mut body) in sections {
        let is_usual = header.as_deref().is_some_and(|line| line.trim() == USUAL);

        if is_usual {
            body.retain(|line| !is_removed(line));

            let has_anything = body.iter().any(|line| !line.trim().is_empty());

            if !has_anything {
                while out.last().is_some_and(|line| line.trim().is_empty()) {
                    out.pop();
                }

                continue;
            }
        }

        if let Some(header) = header {
            out.push(header);
        }

        out.extend(body);
    }

    if out.is_empty() {
        String::new()
    } else {
        out.join("\n") + "\n"
    }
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

    #[test]
    fn file_types_include_entries_and_own_list_merge_aliases_and_skip_schemes_and_inodes() {
        let folder = env::temp_dir().join(format!(
            "vde-openers-types-{}-{:?}",
            process::id(),
            thread::current().id()
        ));
        let mime_folder = folder.join("mime");
        let own = folder.join("mimeapps.list");

        fs::create_dir_all(&mime_folder).unwrap();
        fs::write(
            mime_folder.join("aliases"),
            "application/x-pdf application/pdf\nimage/x-png image/png\n",
        )
        .unwrap();
        fs::write(
            &own,
            "[Default Applications]\n\
             application/x-pdf=gone.desktop;\n\
             model/stl=gone-cad.desktop;\n\
             x-scheme-handler/http=browser.desktop;\n\
             inode/directory=files.desktop;\n",
        )
        .unwrap();

        let mimes = Mimes::within(std::slice::from_ref(&mime_folder));
        let entries = vec![
            entry(
                "viewer",
                "image/png;image/x-png;application/pdf;x-scheme-handler/https;inode/directory;",
            ),
            entry("browser", "x-scheme-handler/http;text/html;"),
        ];
        let openers = Openers::with(entries, std::slice::from_ref(&own));

        assert_eq!(
            openers.file_types(&mimes),
            ["application/pdf", "image/png", "model/stl", "text/html"]
        );
        assert_eq!(openers.own_choice("application/pdf", &mimes), Some("gone"));
        assert_eq!(openers.own_choice("model/stl", &mimes), Some("gone-cad"));
        assert_eq!(openers.own_choice("image/png", &mimes), None);

        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn writing_a_choice_leaves_all_other_bytes_untouched() {
        let folder = env::temp_dir().join(format!(
            "vde-openers-bytes-{}-{:?}",
            process::id(),
            thread::current().id()
        ));
        let own = folder.join("mimeapps.list");
        let before = "# top comment\n\
                      [Unknown Group]\n\
                      custom-key = kept   value\n\
                      # another comment\n\
                      \n\
                      [Added Associations]\n\
                      image/png=extra.desktop;\n\
                      \n\
                      [Default Applications]\n\
                      # inside default\n\
                      text/plain=notes.desktop;\n\
                      \n\
                      [Removed Associations]\n\
                      image/png=old.desktop;\n";

        fs::create_dir_all(&folder).unwrap();
        fs::write(&own, before).unwrap();

        let mut openers = Openers::with(
            vec![entry("viewer", "image/png;")],
            std::slice::from_ref(&own),
        );

        openers
            .make_usual_in(&own, &["image/png"], "viewer")
            .unwrap();

        let expected = "# top comment\n\
                        [Unknown Group]\n\
                        custom-key = kept   value\n\
                        # another comment\n\
                        \n\
                        [Added Associations]\n\
                        image/png=extra.desktop;\n\
                        \n\
                        [Default Applications]\n\
                        # inside default\n\
                        text/plain=notes.desktop;\n\
                        image/png=viewer.desktop;\n\
                        \n\
                        [Removed Associations]\n\
                        image/png=old.desktop;\n";

        assert_eq!(fs::read_to_string(&own).unwrap(), expected);

        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn taking_a_choice_back_removes_only_it_and_leaves_an_empty_group_sane() {
        let folder = env::temp_dir().join(format!(
            "vde-openers-take-back-{}-{:?}",
            process::id(),
            thread::current().id()
        ));
        let mime_folder = folder.join("mime");
        let own = folder.join("mimeapps.list");

        fs::create_dir_all(&mime_folder).unwrap();
        fs::write(mime_folder.join("aliases"), "image/x-png image/png\n").unwrap();
        fs::write(
            &own,
            "# keep me\n\
             [Added Associations]\n\
             image/png=extra.desktop;\n\
             \n\
             [Default Applications]\n\
             image/x-png=painter.desktop;\n\
             text/plain=notes.desktop;\n",
        )
        .unwrap();

        let mimes = Mimes::within(std::slice::from_ref(&mime_folder));
        let mut openers = Openers::with(
            vec![
                entry("painter", "image/png;"),
                entry("viewer", "image/png;"),
                entry("notes", "text/plain;"),
            ],
            std::slice::from_ref(&own),
        );

        openers.take_back_in(&own, "image/png", &mimes).unwrap();

        assert_eq!(
            fs::read_to_string(&own).unwrap(),
            "# keep me\n\
             [Added Associations]\n\
             image/png=extra.desktop;\n\
             \n\
             [Default Applications]\n\
             text/plain=notes.desktop;\n"
        );
        assert_eq!(openers.own_choice("image/png", &mimes), None);

        openers.take_back_in(&own, "text/plain", &mimes).unwrap();

        assert_eq!(
            fs::read_to_string(&own).unwrap(),
            "# keep me\n\
             [Added Associations]\n\
             image/png=extra.desktop;\n"
        );

        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_gone_app_is_ignored_when_another_opens_the_type_and_reported_when_none_does() {
        let folder = env::temp_dir().join(format!(
            "vde-openers-gone-{}-{:?}",
            process::id(),
            thread::current().id()
        ));
        let own = folder.join("mimeapps.list");

        fs::create_dir_all(&folder).unwrap();
        fs::write(
            &own,
            "[Default Applications]\n\
             image/png=gone.desktop;\n\
             model/stl=gone-cad.desktop;\n",
        )
        .unwrap();

        let mimes = Mimes::default();
        let openers = Openers::with(
            vec![entry("viewer", "image/png;")],
            std::slice::from_ref(&own),
        );

        let png_openers: Vec<&str> = openers
            .of("image/png", &mimes)
            .into_iter()
            .map(|entry| entry.id.as_str())
            .collect();

        assert_eq!(png_openers, ["viewer"]);
        assert!(openers.of("model/stl", &mimes).is_empty());
        assert_eq!(openers.usual_id("model/stl", &mimes), Some("gone-cad"));

        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn several_lists_follow_their_precedence_and_taking_own_back_falls_through() {
        let folder = env::temp_dir().join(format!(
            "vde-openers-precedence-{}-{:?}",
            process::id(),
            thread::current().id()
        ));
        let desktop_own = folder.join("vde-mimeapps.list");
        let own = folder.join("mimeapps.list");
        let system = folder.join("system-mimeapps.list");

        fs::create_dir_all(&folder).unwrap();
        fs::write(
            &desktop_own,
            "[Default Applications]\napplication/pdf=desktop-reader.desktop;\n",
        )
        .unwrap();
        fs::write(
            &own,
            "[Default Applications]\n\
             image/png=own-viewer.desktop;\n\
             application/pdf=own-reader.desktop;\n",
        )
        .unwrap();
        fs::write(
            &system,
            "[Default Applications]\n\
             image/png=sys-viewer.desktop;\n\
             text/plain=sys-notes.desktop;\n",
        )
        .unwrap();

        let mimes = Mimes::default();
        let entries = vec![
            entry("desktop-reader", "application/pdf;"),
            entry("own-reader", "application/pdf;"),
            entry("own-viewer", "image/png;"),
            entry("sys-viewer", "image/png;"),
            entry("sys-notes", "text/plain;"),
        ];
        let lists = vec![desktop_own, own.clone(), system];

        let mut openers = Openers::with_lists(entries, Some(&own), &lists);

        assert_eq!(
            openers.of("application/pdf", &mimes)[0].id,
            "desktop-reader"
        );
        assert_eq!(openers.of("image/png", &mimes)[0].id, "own-viewer");
        assert_eq!(
            openers.of_without_own("image/png", &mimes)[0].id,
            "sys-viewer"
        );
        assert_eq!(openers.of("text/plain", &mimes)[0].id, "sys-notes");
        assert_eq!(openers.own_choice("text/plain", &mimes), None);

        openers.take_back_in(&own, "image/png", &mimes).unwrap();

        assert_eq!(openers.of("image/png", &mimes)[0].id, "sys-viewer");

        fs::remove_dir_all(&folder).unwrap();
    }
}
