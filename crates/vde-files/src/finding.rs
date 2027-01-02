use std::{
    collections::{HashMap, HashSet},
    ffi::{OsStr, OsString},
    path::{Path, PathBuf},
    sync::Arc,
    thread,
    time::Duration,
};

use vde_toolkit::{Desk, config, widgets::TabId};
use vde_work::{Entry, Finding, Folder, Found, MOST_FOUND, Sought, Stop};

use crate::{
    choosing::Chooser,
    files::{Files, Message},
    seen::{Listing, ORDERED_AT_ONCE, Seen},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scope {
    Here,
    #[default]
    Below,
    Inside,
}

#[derive(Debug)]
pub struct Search {
    pub before: Listing,
    pub number: u64,
    pub is_going: bool,
    pub is_cut_short: bool,
    pub is_outdated: bool,
    pub by_folder: Option<bool>,
    pub shows_hidden: bool,
    sought: Sought,
    scope: Scope,
    unconfirmed: HashSet<OsString>,
    stop: Stop,
}

impl Scope {
    pub const ALL: [Self; 3] = [Self::Here, Self::Below, Self::Inside];
}

impl Drop for Search {
    fn drop(&mut self) {
        self.stop.stop();
    }
}

impl Seen {
    pub fn begin_search(
        &mut self,
        number: u64,
        sought: Sought,
        scope: Scope,
        by: &config::Files,
    ) -> Stop {
        let previous = self.search.take();
        let is_the_same_question = previous
            .as_ref()
            .is_some_and(|search| search.sought == sought && search.scope == scope);
        let before = previous
            .as_ref()
            .map_or_else(|| self.listing.clone(), |search| search.before.clone());
        let as_read = Arc::clone(&before.folder);
        let mut entries: Vec<Entry> = Vec::new();
        let mut kinds = as_read.kinds.clone();

        if previous.is_some() {
            kinds.extend(self.listing.folder.kinds.clone());
            entries.extend(
                self.listing
                    .folder
                    .entries
                    .iter()
                    .filter(|entry| is_the_same_question || sought.is_in(&entry.shown))
                    .cloned(),
            );
        }

        if as_read.entries.len() <= ORDERED_AT_ONCE {
            let known: HashSet<OsString> = entries.iter().map(|entry| entry.name.clone()).collect();

            entries.extend(
                as_read
                    .entries
                    .iter()
                    .filter(|entry| !known.contains(&entry.name))
                    .filter(|entry| by.shows_hidden || !entry.is_hidden)
                    .filter(|entry| sought.is_in(&entry.shown))
                    .cloned(),
            );
        }

        entries.truncate(MOST_FOUND);

        let stop = Stop::default();

        self.search = Some(Search {
            before,
            number,
            is_going: true,
            is_cut_short: false,
            is_outdated: false,
            by_folder: previous.as_ref().and_then(|search| search.by_folder),
            shows_hidden: by.shows_hidden,
            unconfirmed: entries.iter().map(|entry| entry.name.clone()).collect(),
            sought,
            scope,
            stop: stop.clone(),
        });

        self.lay_what_was_found(
            Folder {
                path: as_read.path.clone(),
                entries,
                kinds,
                owners: as_read.owners.clone(),
                space: as_read.space,
                bin: as_read.bin.clone(),
                is_far_away: as_read.is_far_away,
                changed: as_read.changed,
                owner: as_read.owner,
                write_access: as_read.write_access,
                gathered_from: as_read.gathered_from.clone(),
            },
            by,
        );
        stop
    }

    pub fn take_what_was_found(&mut self, number: u64, found: &Found, by: &config::Files) {
        let Some(search) = self
            .search
            .as_mut()
            .filter(|search| search.number == number)
        else {
            return;
        };
        let mut entries = self.listing.folder.entries.clone();

        let places: HashMap<OsString, usize> = entries
            .iter()
            .enumerate()
            .map(|(place, entry)| (entry.name.clone(), place))
            .collect();

        for entry in &found.entries {
            search.unconfirmed.remove(&entry.name);

            match places.get(&entry.name) {
                Some(place) => entries[*place] = entry.clone(),
                None => entries.push(entry.clone()),
            }
        }

        if found.is_done {
            let gone = std::mem::take(&mut search.unconfirmed);

            entries.retain(|entry| !gone.contains(&entry.name));
            search.is_going = false;
        }

        search.is_cut_short |= found.is_cut_short;

        let shown = &self.listing.folder;
        let mut kinds = shown.kinds.clone();

        kinds.extend(found.kinds.clone());

        let folder = Folder {
            path: shown.path.clone(),
            entries,
            kinds,
            owners: shown.owners.clone(),
            space: shown.space,
            bin: shown.bin.clone(),
            is_far_away: shown.is_far_away,
            changed: shown.changed,
            owner: shown.owner,
            write_access: shown.write_access,
            gathered_from: shown.gathered_from.clone(),
        };

        self.lay_what_was_found(folder, by);
    }

    pub fn read_while_searching(&mut self, folder: Folder, order: Vec<usize>) {
        let Some(search) = &mut self.search else {
            return;
        };
        let names = |folder: &Folder| {
            folder.entries.iter().map(|entry| &entry.name).eq(search
                .before
                .folder
                .entries
                .iter()
                .map(|entry| &entry.name))
        };

        search.is_outdated |= !names(&folder);
        search.before = Listing {
            folder: Arc::new(folder),
            order: Arc::new(order),
            chosen: Arc::default(),
        };
    }

    pub fn end_search(&mut self) {
        let Some(search) = self.search.take() else {
            return;
        };
        let chosen: Vec<OsString> = self
            .listing
            .chosen_entries()
            .map(|entry| entry.name.clone())
            .collect();

        self.listing = search.before.clone();
        self.listing.chosen = Arc::default();
        self.choose(&chosen);
    }

    pub fn sort_by_folder(&mut self) {
        if let Some(search) = &mut self.search {
            search.by_folder = Some(search.by_folder == Some(false));
        }
    }
}

impl Files {
    pub fn scope_in(&self, seen: &Seen) -> Option<Scope> {
        let is_in_a_bin = seen.listing.folder.bin.is_some();
        let saves = self.chooser.as_ref().is_some_and(Chooser::saves);

        (!is_in_a_bin && !saves).then_some(self.scope)
    }

    pub fn look(&mut self, tab: TabId, desk: &Desk<Message>) {
        const BEFORE_GOING_BELOW: Duration = Duration::from_millis(80);

        let Some(seen) = self.seen.get(&tab) else {
            return;
        };
        let sought = Sought::of(seen.sought.as_deref().unwrap_or_default());

        let scope = self
            .scope_in(seen)
            .filter(|scope| *scope != Scope::Here && !sought.is_empty());
        let by = self.by_for(seen.path());

        self.asked += 1;

        let number = self.asked;
        let Some(seen) = self.seen.get_mut(&tab) else {
            return;
        };
        let Some(scope) = scope else {
            seen.end_search();
            self.arrange_a_tab(tab, desk);
            return;
        };

        let finding = Finding {
            root: seen.path().to_path_buf(),
            sought: sought.clone(),
            shows_hidden: by.shows_hidden,
            looks_inside: scope == Scope::Inside,
        };
        let stop = seen.begin_search(number, sought, scope, &by);
        let (mimes, post) = (Arc::clone(&self.mimes), desk.post());

        thread::spawn(move || {
            thread::sleep(BEFORE_GOING_BELOW);

            if !stop.is_stopped() {
                vde_work::find(&finding, &mimes, &stop, |found| {
                    post.send(Message::Found(tab, number, Arc::new(found)))
                });
            }
        });
    }

    pub fn look_again(&mut self, tab: TabId, desk: &Desk<Message>) {
        if self
            .seen
            .get(&tab)
            .is_some_and(|seen| seen.search.is_some())
        {
            self.look(tab, desk);
        }
    }

    pub fn search_in(&mut self, scope: Scope, desk: &Desk<Message>) {
        self.scope = scope;

        let searching: Vec<TabId> = self
            .seen
            .iter()
            .filter(|(_, seen)| seen.sought.is_some())
            .map(|(tab, _)| *tab)
            .collect();

        for tab in searching {
            self.look(tab, desk);
        }
    }

    pub fn show_in_its_folder(&mut self, path: &Path, desk: &Desk<Message>) {
        let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else {
            return;
        };
        let name = name.to_owned();

        self.shown_mut().sought = None;
        self.shown_mut().end_search();
        self.go(folder.to_path_buf(), desk);
        self.shown_mut().choose_once_read(vec![name]);
    }
}

pub fn lies_in(name: &OsStr) -> String {
    Path::new(name)
        .parent()
        .map(|folder| folder.display().to_string())
        .unwrap_or_default()
}

pub fn chosen_one(seen: &Seen) -> Option<PathBuf> {
    seen.search.as_ref()?;

    match seen.listing.chosen_paths().as_slice() {
        [path] => Some(path.clone()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::{
        env, fs,
        path::{Path, PathBuf},
        process,
        time::Duration,
    };

    use vde_toolkit::{App, Desk, Pick, TabAsked, config::Sorted};
    use vde_work::Choosing;

    use super::Scope;
    use crate::{
        files::{Arranging, Files, Message},
        seen::Step,
    };

    const PATIENCE: Duration = Duration::from_secs(20);

    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let folder = env::temp_dir().join(format!("vde-files-search-{name}-{}", process::id()));

            for file in [
                "report.txt",
                "notes",
                "a/b/Report 2024.pdf",
                "a/letter.txt",
                "z/report.old",
                ".hidden/report",
            ] {
                let path = folder.join(file);

                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, "about the report").unwrap();
            }

            Self(folder)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    struct Tried {
        files: Files,
        desk: Desk<Message>,
    }

    impl Tried {
        fn at(path: &Path) -> Self {
            Self::with(Files::new(path.to_path_buf()))
        }

        fn with(files: Files) -> Self {
            let mut tried = Self {
                files,
                desk: Desk::default(),
            };

            tried.say(Message::Step(Step::Again));
            tried.settle();
            tried
        }

        fn say(&mut self, message: Message) {
            self.files.update(message, &mut self.desk);
        }

        fn heard_until(&mut self, is_so: impl Fn(&Files) -> bool) {
            while !is_so(&self.files) {
                let message = self.desk.next_posted(PATIENCE).expect("an answer");

                self.say(message);
            }
        }

        fn settle(&mut self) {
            self.heard_until(|files| {
                let seen = files.shown();

                seen.asked.is_none() && seen.search.as_ref().is_none_or(|search| !search.is_going)
            });
        }

        fn seek(&mut self, typed: &str) {
            self.say(Message::Seek(typed.to_owned()));
            self.settle();
        }

        fn shown(&self) -> Vec<String> {
            let listing = &self.files.shown().listing;

            (0..listing.order.len())
                .map(|place| {
                    listing
                        .entry(place)
                        .unwrap()
                        .name
                        .to_string_lossy()
                        .into_owned()
                })
                .collect()
        }

        fn place_of(&self, name: &str) -> usize {
            self.shown().iter().position(|shown| shown == name).unwrap()
        }
    }

    #[test]
    fn what_is_typed_is_found_here_at_once_and_below_as_it_comes() {
        let scratch = Scratch::new("below");
        let mut tried = Tried::at(&scratch.0);

        tried.say(Message::Seek("report".to_owned()));

        assert_eq!(tried.shown(), ["report.txt"]);

        tried.settle();

        assert_eq!(
            tried.shown(),
            ["z/report.old", "report.txt", "a/b/Report 2024.pdf"]
        );

        tried.seek("2024 rep");

        assert_eq!(tried.shown(), ["a/b/Report 2024.pdf"]);

        tried.seek("rep");

        assert_eq!(tried.shown().len(), 3);

        tried.seek("");

        assert!(tried.files.shown().search.is_none());
        assert_eq!(tried.shown(), ["a", "z", "notes", "report.txt"]);
    }

    #[test]
    fn what_is_found_is_sorted_as_the_folder_is_and_by_folder_too() {
        let scratch = Scratch::new("sorted");
        let mut tried = Tried::at(&scratch.0);

        tried.seek("report");
        tried.say(Message::Arrange(Arranging::By(Sorted::Name)));

        assert_eq!(
            tried.shown(),
            ["a/b/Report 2024.pdf", "report.txt", "z/report.old"]
        );

        tried.say(Message::SortByFolder);

        assert_eq!(
            tried.shown(),
            ["report.txt", "a/b/Report 2024.pdf", "z/report.old"]
        );

        tried.say(Message::SortByFolder);

        assert_eq!(
            tried.shown(),
            ["z/report.old", "a/b/Report 2024.pdf", "report.txt"]
        );
    }

    #[test]
    fn how_far_it_looks_is_chosen_and_hidden_files_count_only_while_shown() {
        let scratch = Scratch::new("scope");
        let mut tried = Tried::at(&scratch.0);

        tried.say(Message::SearchIn(Scope::Here));
        tried.seek("report");

        assert_eq!(tried.shown(), ["report.txt"]);
        assert!(tried.files.shown().search.is_none());

        tried.say(Message::SearchIn(Scope::Inside));
        tried.settle();

        assert_eq!(
            tried.shown(),
            [
                "a/letter.txt",
                "notes",
                "z/report.old",
                "report.txt",
                "a/b/Report 2024.pdf"
            ]
        );

        tried.say(Message::Arrange(Arranging::Hidden(true)));
        tried.settle();

        assert!(tried.shown().contains(&".hidden/report".to_owned()));

        tried.say(Message::Arrange(Arranging::Hidden(false)));
        tried.settle();

        assert!(!tried.shown().contains(&".hidden/report".to_owned()));
    }

    #[test]
    fn what_is_found_is_chosen_stays_chosen_and_can_be_shown_in_its_folder() {
        let scratch = Scratch::new("in-its-folder");
        let mut tried = Tried::at(&scratch.0);

        tried.seek("report");

        let place = tried.place_of("a/b/Report 2024.pdf");

        tried.say(Message::Picked(Pick::Only(place)));

        let path = scratch.0.join("a/b/Report 2024.pdf");

        assert_eq!(
            tried.files.shown().listing.chosen_paths(),
            std::slice::from_ref(&path)
        );
        assert_eq!(tried.files.kind_of(&path), "application/pdf");

        tried.seek("repor");

        assert_eq!(
            tried.files.shown().listing.chosen_paths(),
            std::slice::from_ref(&path)
        );

        tried.say(Message::ShowInItsFolder(path.clone()));
        tried.settle();

        assert_eq!(tried.files.shown().path(), scratch.0.join("a/b"));
        assert_eq!(tried.files.shown().sought, None);
        assert_eq!(tried.files.shown().listing.chosen_paths(), [path]);
    }

    #[test]
    fn a_folder_that_was_found_is_opened_and_the_search_is_left_behind() {
        let scratch = Scratch::new("opened");
        let mut tried = Tried::at(&scratch.0);

        tried.seek("b");

        let place = tried.place_of("a/b");

        tried.say(Message::Picked(Pick::Open(place)));
        tried.settle();

        assert_eq!(tried.files.shown().path(), scratch.0.join("a/b"));
        assert!(tried.files.shown().search.is_none());
        assert_eq!(tried.shown(), ["Report 2024.pdf"]);
    }

    #[test]
    fn what_is_gone_is_no_longer_shown_once_the_folder_is_read_again() {
        let scratch = Scratch::new("gone");
        let mut tried = Tried::at(&scratch.0);

        tried.seek("report");
        fs::remove_file(scratch.0.join("z/report.old")).unwrap();
        fs::write(scratch.0.join("a/report new"), "").unwrap();
        tried.say(Message::Step(Step::Again));
        tried.heard_until(|files| files.shown().asked.is_none());

        assert!(tried.shown().contains(&"z/report.old".to_owned()));

        tried.settle();

        assert_eq!(
            tried.shown(),
            ["report.txt", "a/b/Report 2024.pdf", "a/report new"]
        );
    }

    #[test]
    fn a_change_that_leaves_the_names_as_they_were_does_not_begin_the_search_again() {
        let scratch = Scratch::new("written-to");
        let mut tried = Tried::at(&scratch.0);
        let number = |files: &Files| files.shown().search.as_ref().unwrap().number;

        tried.seek("report");

        let before = number(&tried.files);
        let folder = scratch.0.clone();

        fs::write(folder.join("notes"), "written to").unwrap();
        tried.say(Message::Changed(folder.clone()));
        tried.settle();

        assert_eq!(number(&tried.files), before);

        fs::write(folder.join("report two"), "").unwrap();
        tried.say(Message::Changed(folder));
        tried.settle();

        assert!(number(&tried.files) > before);
        assert!(tried.shown().contains(&"report two".to_owned()));
    }

    #[test]
    fn a_folder_opened_while_carrying_is_left_again_once_the_drag_is_given_up() {
        let scratch = Scratch::new("carried");
        let mut tried = Tried::at(&scratch.0);

        let notes = tried.place_of("notes");
        let carrying = |tried: &mut Tried, folder: &str| {
            tried.say(Message::OpenWhileCarrying(scratch.0.join(folder)));
            tried.settle();
        };

        tried.say(Message::Picked(Pick::Only(notes)));
        carrying(&mut tried, "a");
        carrying(&mut tried, "a/b");

        assert_eq!(tried.files.shown().path(), scratch.0.join("a/b"));

        tried.files.carrying_ends(false, &mut tried.desk);
        tried.settle();

        assert_eq!(tried.files.shown().path(), scratch.0);
        assert_eq!(
            tried.files.shown().listing.chosen_paths(),
            [scratch.0.join("notes")]
        );
        assert!(!tried.files.shown().can_go(Step::Back));

        carrying(&mut tried, "a");
        tried.files.carrying_ends(true, &mut tried.desk);
        tried.files.carrying_ends(false, &mut tried.desk);
        tried.settle();

        assert_eq!(tried.files.shown().path(), scratch.0.join("a"));
        assert!(tried.files.shown().can_go(Step::Back));
    }

    #[test]
    fn a_search_is_taken_up_again_after_a_drag_from_it_was_given_up() {
        let scratch = Scratch::new("carried-search");
        let mut tried = Tried::at(&scratch.0);

        tried.seek("report");
        tried.say(Message::OpenWhileCarrying(scratch.0.join("z")));
        tried.settle();

        assert!(tried.files.shown().search.is_none());

        tried.files.carrying_ends(false, &mut tried.desk);
        tried.settle();

        assert_eq!(tried.files.shown().sought.as_deref(), Some("report"));
        assert_eq!(tried.shown().len(), 3);
    }

    #[test]
    fn what_is_carried_and_the_folder_shown_are_not_opened() {
        let scratch = Scratch::new("carried-itself");
        let mut tried = Tried::at(&scratch.0);

        let a = tried.place_of("a");

        tried.say(Message::Picked(Pick::Only(a)));
        tried.say(Message::OpenWhileCarrying(scratch.0.join("a")));
        tried.say(Message::OpenWhileCarrying(scratch.0.clone()));

        assert!(tried.files.shown().asked.is_none());
    }

    #[test]
    fn each_tab_searches_on_its_own_and_a_closed_one_stops() {
        let scratch = Scratch::new("tabs");
        let mut tried = Tried::at(&scratch.0);

        let first = tried.files.tabs.focused().id;

        tried.seek("report");
        tried.say(Message::GoInATab(scratch.0.join("a")));
        tried.settle();
        tried.seek("letter");

        assert_eq!(tried.shown(), ["letter.txt"]);

        tried
            .files
            .tab_asked(TabAsked::Focus(first), &mut tried.desk);

        assert_eq!(tried.shown().len(), 3);

        let second = tried
            .files
            .seen
            .keys()
            .copied()
            .find(|tab| *tab != first)
            .unwrap();

        tried
            .files
            .tab_asked(TabAsked::Close(second), &mut tried.desk);

        assert_eq!(tried.files.seen.len(), 1);
    }

    #[test]
    fn in_a_bin_and_where_something_is_saved_only_the_folder_is_looked_through() {
        let scratch = Scratch::new("here-only");
        let bin = scratch.0.join("Trash/files");

        fs::create_dir_all(bin.join("report deeper")).unwrap();
        fs::create_dir_all(scratch.0.join("Trash/info")).unwrap();
        fs::write(bin.join("report deeper/report"), "").unwrap();

        let mut tried = Tried::at(&bin);

        tried.seek("report");

        assert!(tried.files.shown().search.is_none());
        assert_eq!(tried.shown(), ["report deeper"]);

        let mut tried = Tried::with(Files::choosing(Choosing {
            wanted: vde_work::Wanted::ANewFile {
                name: "new".to_owned(),
            },
            folder: Some(scratch.0.clone()),
            ..Choosing::default()
        }));

        tried.seek("report");

        assert!(tried.files.shown().search.is_none());
    }
}
