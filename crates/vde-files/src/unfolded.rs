use std::{
    collections::HashMap,
    ffi::{OsStr, OsString},
    path::Path,
    sync::Arc,
};

use vde_work::{Entry, Folder};

use crate::seen::Recipe;

#[derive(Clone, Debug)]
pub struct Unfolded {
    pub name: OsString,
    pub folder: Arc<Folder>,
    recipe: Recipe,
    order: Vec<usize>,
}

#[derive(Clone, Debug, Default)]
pub struct Inside {
    folders: Vec<Unfolded>,
    begins: Vec<usize>,
}

impl Unfolded {
    pub fn of(name: OsString, mut folder: Folder, recipe: Recipe) -> Self {
        let order = recipe.places(&folder);

        for entry in &mut folder.entries {
            entry.name = Path::new(&name).join(&entry.name).into_os_string();
        }

        Self {
            order,
            folder: Arc::new(folder),
            recipe,
            name,
        }
    }
}

impl Inside {
    pub fn is_empty(&self) -> bool {
        self.folders.is_empty()
    }

    pub fn names(&self) -> impl Iterator<Item = &OsStr> {
        self.folders
            .iter()
            .map(|unfolded| unfolded.name.as_os_str())
    }

    pub fn holds(&self, name: &OsStr) -> bool {
        self.names().any(|held| held == name)
    }

    pub fn home_of(&self, at: usize) -> Option<(&Folder, &Entry)> {
        let place = self.begins.partition_point(|begins| *begins <= at);
        let place = place.checked_sub(1)?;
        let folder = &self.folders.get(place)?.folder;

        Some((folder, folder.entries.get(at - self.begins[place])?))
    }

    pub fn entries(&self) -> impl Iterator<Item = (usize, &Entry)> {
        self.folders
            .iter()
            .zip(&self.begins)
            .flat_map(|(unfolded, begins)| (*begins..).zip(&unfolded.folder.entries))
    }

    #[must_use]
    pub fn with(&self, unfolded: Unfolded) -> Self {
        let mut folders = self.folders.clone();

        match folders.iter_mut().find(|held| held.name == unfolded.name) {
            Some(held) => *held = unfolded,
            None => folders.push(unfolded),
        }

        Self::of(folders)
    }

    #[must_use]
    pub fn without(&self, name: &OsStr) -> Self {
        Self::of(
            self.folders
                .iter()
                .filter(|held| !Path::new(&held.name).starts_with(name))
                .cloned()
                .collect(),
        )
    }

    pub fn keeping(&self, stays: impl Fn(&Entry) -> bool) -> Option<Self> {
        let folders: Vec<Unfolded> = self
            .folders
            .iter()
            .map(|held| Unfolded {
                order: held
                    .order
                    .iter()
                    .copied()
                    .filter(|at| stays(&held.folder.entries[*at]))
                    .collect(),
                ..held.clone()
            })
            .collect();
        let count =
            |folders: &[Unfolded]| folders.iter().map(|held| held.order.len()).sum::<usize>();

        (count(&folders) < count(&self.folders)).then(|| Self::of(folders))
    }

    #[must_use]
    pub fn laid_by(&self, recipe: &Recipe) -> Self {
        Self::of(
            self.folders
                .iter()
                .map(|held| {
                    if held.recipe == *recipe {
                        held.clone()
                    } else {
                        Unfolded {
                            order: recipe.places(&held.folder),
                            recipe: recipe.clone(),
                            ..held.clone()
                        }
                    }
                })
                .collect(),
        )
    }

    fn of(folders: Vec<Unfolded>) -> Self {
        let begins = folders
            .iter()
            .scan(0, |next, unfolded| {
                let begins = *next;

                *next += unfolded.folder.entries.len();
                Some(begins)
            })
            .collect();

        Self { folders, begins }
    }

    pub fn among(
        &self,
        folder: &Folder,
        order: &[usize],
    ) -> (Vec<usize>, HashMap<OsString, usize>) {
        let by_name: HashMap<&OsStr, usize> = self.names().zip(0..).collect();
        let whole: usize = self.folders.iter().map(|held| held.order.len()).sum();
        let mut laid = Vec::with_capacity(order.len() + whole);
        let mut above = HashMap::new();

        for at in order {
            let entry = &folder.entries[*at];

            laid.push(*at);

            if entry.is_folder {
                self.lay_below(
                    &entry.name,
                    folder.entries.len(),
                    &by_name,
                    (&mut laid, &mut above),
                );
            }
        }

        (laid, above)
    }

    fn lay_below(
        &self,
        name: &OsStr,
        after: usize,
        by_name: &HashMap<&OsStr, usize>,
        (laid, above): (&mut Vec<usize>, &mut HashMap<OsString, usize>),
    ) {
        let Some(place) = by_name.get(name) else {
            return;
        };
        let unfolded = &self.folders[*place];

        above.insert(name.to_owned(), laid.len() - 1);

        for at in &unfolded.order {
            let entry = &unfolded.folder.entries[*at];

            laid.push(after + self.begins[*place] + at);

            if entry.is_folder {
                self.lay_below(&entry.name, after, by_name, (laid, above));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{ffi::OsString, path::PathBuf, time::Instant};

    use vde_programs::Mimes;
    use vde_toolkit::{Pick, config::Files};
    use vde_work::{Entry, Folder};

    use super::Unfolded;
    use crate::seen::{Seen, Step};

    fn folder(path: &str, names: &[&str]) -> Folder {
        let entry = |name: &&str| {
            let mut entry = Entry::new(
                name.trim_end_matches('/').into(),
                None,
                false,
                &Mimes::default(),
            );

            entry.is_folder = name.ends_with('/');
            entry
        };

        Folder {
            path: PathBuf::from(path),
            entries: names.iter().map(entry).collect(),
            ..Folder::default()
        }
    }

    fn in_a_list() -> Files {
        Files {
            arranged: vde_toolkit::config::Arranged::List,
            ..Files::default()
        }
    }

    fn goes_to(names: &[&str]) -> Seen {
        let mut seen = Seen::at(PathBuf::from("/"));

        seen.ask(PathBuf::from("/a"), Step::Onward, 0);

        assert!(!seen.take(folder("/a", names), None, &in_a_list()));
        seen
    }

    fn unfolds(seen: &mut Seen, name: &str, names: &[&str]) {
        let by = in_a_list();
        let path = seen.unfold(OsString::from(name)).unwrap();
        let recipe = seen.recipe(&by, seen.path());
        let read = folder(path.to_str().unwrap(), names);

        seen.take_what_unfolds(Unfolded::of(name.into(), read, recipe), &by);
    }

    fn shown(seen: &Seen) -> Vec<(String, usize, Option<usize>)> {
        let listing = &seen.listing;

        (0..listing.order.len())
            .map(|place| {
                (
                    listing.entry(place).unwrap().shown.clone(),
                    listing.depth_of(place),
                    listing.parent_of(place),
                )
            })
            .collect()
    }

    fn row(name: &str, depth: usize, parent: Option<usize>) -> (String, usize, Option<usize>) {
        (name.to_owned(), depth, parent)
    }

    #[test]
    fn what_a_folder_holds_lies_below_it_and_goes_when_it_is_folded() {
        let mut seen = goes_to(&["b/", "a/", "c.txt"]);

        unfolds(&mut seen, "a", &["y.txt", "x/"]);
        unfolds(&mut seen, "a/x", &["deep.txt"]);

        assert_eq!(
            shown(&seen),
            [
                row("a", 0, None),
                row("x", 1, Some(0)),
                row("deep.txt", 2, Some(1)),
                row("y.txt", 1, Some(0)),
                row("b", 0, None),
                row("c.txt", 0, None),
            ]
        );
        assert_eq!(seen.listing.count(), 3);

        seen.fold("a".as_ref());

        assert_eq!(shown(&seen).len(), 3);
        assert!(seen.listing.inside.is_empty());
    }

    #[test]
    fn what_is_chosen_stays_chosen_while_folders_unfold_and_fold() {
        let mut seen = goes_to(&["a/", "b/", "c.txt"]);

        seen.pick(&Pick::Only(2), Instant::now());
        unfolds(&mut seen, "a", &["inner.txt"]);

        assert_eq!(seen.listing.chosen_paths(), [PathBuf::from("/a/c.txt")]);

        seen.pick(&Pick::Only(1), Instant::now());

        assert_eq!(
            seen.listing.chosen_paths(),
            [PathBuf::from("/a/a/inner.txt")]
        );

        unfolds(&mut seen, "b", &["other.txt"]);

        assert_eq!(
            seen.listing.chosen_paths(),
            [PathBuf::from("/a/a/inner.txt")]
        );

        seen.fold("a".as_ref());

        assert_eq!(seen.listing.chosen_paths(), [PathBuf::from("/a/a")]);
    }

    #[test]
    fn a_folder_that_is_chosen_takes_what_lies_in_it_along_only_once() {
        let mut seen = goes_to(&["a/", "c.txt"]);

        unfolds(&mut seen, "a", &["inner.txt"]);
        seen.pick(&Pick::All, Instant::now());

        assert_eq!(
            seen.listing.chosen_paths(),
            [PathBuf::from("/a/a"), PathBuf::from("/a/c.txt")]
        );
    }

    #[test]
    fn folders_stay_unfolded_when_their_folder_is_read_again_and_fold_when_another_is_shown() {
        let mut seen = goes_to(&["a/", "c.txt"]);

        unfolds(&mut seen, "a", &["inner.txt"]);

        assert!(seen.step(Step::Again, 1));
        assert!(!seen.take(folder("/a", &["a/", "b.txt", "c.txt"]), None, &in_a_list()));
        assert_eq!(shown(&seen).len(), 4);

        seen.ask(PathBuf::from("/other"), Step::Onward, 2);

        assert!(!seen.take(folder("/other", &["a/"]), None, &in_a_list()));
        assert_eq!(shown(&seen).len(), 1);
    }

    #[test]
    fn nothing_is_unfolded_among_icons() {
        let mut seen = goes_to(&["a/", "c.txt"]);

        unfolds(&mut seen, "a", &["inner.txt"]);

        assert!(seen.arrange(&Files::default()).is_none());
        assert!(!seen.unfolds());
        assert_eq!(shown(&seen).len(), 2);
    }
}
