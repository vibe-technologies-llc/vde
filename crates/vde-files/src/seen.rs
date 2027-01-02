use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
    ffi::{OsStr, OsString},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use vde_programs::{FOLDER, Mimes};
use vde_toolkit::{
    Chosen, Pick, TypedAhead,
    config::{self, Arranged},
};
use vde_work::{Entry, Folder, UNKNOWN, folded};

use crate::{
    by_day::{ByDay, Days},
    choosing::Only,
    finding::{Search, lies_in},
    unfolded::{Inside, Unfolded},
};

pub const ORDERED_AT_ONCE: usize = 4000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Onward,
    Back,
    Forward,
    Again,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asked {
    pub path: PathBuf,
    pub number: u64,
    step: Step,
    chooses: Vec<OsString>,
    otherwise: Vec<PathBuf>,
    sought: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Stood {
    path: PathBuf,
    before: Vec<PathBuf>,
    after: Vec<PathBuf>,
    chosen: Vec<OsString>,
    sought: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Listing {
    pub folder: Arc<Folder>,
    pub order: Arc<Vec<usize>>,
    pub chosen: Arc<Chosen>,
    pub inside: Arc<Inside>,
    pub days: Option<Arc<Days>>,
    pub size: u64,
    outer: Arc<Vec<usize>>,
    above: Arc<HashMap<OsString, usize>>,
}

#[derive(Clone, Debug)]
pub struct Recipe {
    by: config::Files,
    sought: String,
    only: Option<Arc<Only>>,
    by_folder: Option<bool>,
    by_day: Option<ByDay>,
    unfolds: bool,
}

#[derive(Clone, Debug)]
pub struct InOrder {
    places: Vec<usize>,
    days: Option<Arc<Days>>,
    size: u64,
}

#[derive(Clone, Debug)]
pub struct Ready {
    recipe: Recipe,
    order: InOrder,
}

#[derive(Clone, Debug)]
pub struct Job {
    pub number: u64,
    pub folder: Arc<Folder>,
    pub recipe: Recipe,
}

#[derive(Debug)]
pub struct Seen {
    pub listing: Listing,
    pub sought: Option<String>,
    pub asked: Option<Asked>,
    pub only: Option<Arc<Only>>,
    pub search: Option<Search>,
    pub otherwise: Vec<PathBuf>,
    pub is_read: bool,
    arranging: u64,
    before: Vec<PathBuf>,
    after: Vec<PathBuf>,
    typed_ahead: TypedAhead,
    pub by_day: Option<ByDay>,
    is_unfolded_in: bool,
    unfolded_last: Option<(PathBuf, Instant)>,
    unfolding: HashSet<OsString>,
}

impl Listing {
    #[cfg(test)]
    pub fn whole(folder: Folder) -> Self {
        let order = InOrder {
            places: (0..folder.entries.len()).collect(),
            days: None,
            size: 0,
        };

        Self::read(folder, order, Arc::default())
    }

    pub fn read(folder: Folder, order: InOrder, inside: Arc<Inside>) -> Self {
        let places = Arc::new(order.places);

        Self {
            folder: Arc::new(folder),
            order: Arc::clone(&places),
            outer: places,
            days: order.days,
            size: order.size,
            chosen: Arc::default(),
            above: Arc::default(),
            inside,
        }
    }

    pub fn entry(&self, place: usize) -> Option<&Entry> {
        self.home_of(place).map(|(_, entry)| entry)
    }

    pub fn home_of(&self, place: usize) -> Option<(&Folder, &Entry)> {
        let at = *self.order.get(place)?;

        match at.checked_sub(self.folder.entries.len()) {
            None => Some((&self.folder, &self.folder.entries[at])),
            Some(at) => self.inside.home_of(at),
        }
    }

    pub fn is_inside(&self, place: usize) -> bool {
        self.order
            .get(place)
            .is_some_and(|at| *at >= self.folder.entries.len())
    }

    pub fn depth_of(&self, place: usize) -> usize {
        self.entry(place)
            .filter(|_| self.is_inside(place))
            .map_or(0, |entry| Path::new(&entry.name).components().count() - 1)
    }

    pub fn parent_of(&self, place: usize) -> Option<usize> {
        let entry = self.entry(place).filter(|_| self.is_inside(place))?;
        let above = Path::new(&entry.name).parent()?;

        self.above.get(above.as_os_str()).copied()
    }

    pub fn count(&self) -> usize {
        self.outer.len()
    }

    fn name_within<'a>(&self, path: &'a Path) -> &'a Path {
        path.strip_prefix(&self.folder.path).unwrap_or(path)
    }

    pub fn place_of(&self, path: &Path) -> Option<usize> {
        let name = self.name_within(path);

        (0..self.order.len()).find(|place| {
            self.entry(*place)
                .is_some_and(|entry| Path::new(&entry.name) == name)
        })
    }

    fn chosen_as_in(&self, before: &Self) -> Chosen {
        let is_the_same_reading = Arc::ptr_eq(&self.folder, &before.folder);
        let whole = self.folder.entries.len();
        let mut place_of = vec![None; whole];

        for (place, at) in self.order.iter().enumerate().filter(|(_, at)| **at < whole) {
            place_of[*at] = Some(place);
        }

        let is_near = is_the_same_reading && before.inside.is_empty();
        let named: HashMap<&OsStr, usize> = if is_near {
            HashMap::new()
        } else {
            (0..self.order.len())
                .filter(|place| !is_the_same_reading || self.is_inside(*place))
                .filter_map(|place| Some((self.entry(place)?.name.as_os_str(), place)))
                .collect()
        };

        before.chosen.moved(|place| {
            let at = *before.order.get(place)?;

            if is_the_same_reading && at < whole {
                place_of[at]
            } else {
                named.get(before.entry(place)?.name.as_os_str()).copied()
            }
        })
    }

    pub fn chosen_entries(&self) -> impl Iterator<Item = &Entry> {
        self.chosen.items().filter_map(|place| self.entry(place))
    }

    pub fn chosen_alone(&self) -> impl Iterator<Item = &Entry> {
        let above: HashSet<&OsStr> = if self.inside.is_empty() {
            HashSet::new()
        } else {
            self.chosen_entries()
                .filter(|entry| entry.is_folder)
                .map(|entry| entry.name.as_os_str())
                .collect()
        };

        self.chosen_entries().filter(move |entry| {
            above.is_empty()
                || Path::new(&entry.name)
                    .ancestors()
                    .skip(1)
                    .all(|folder| !above.contains(folder.as_os_str()))
        })
    }

    pub fn chosen_paths(&self) -> Vec<PathBuf> {
        self.chosen_alone()
            .map(|entry| self.folder.path.join(&entry.name))
            .collect()
    }

    pub fn chosen_folders(&self) -> Vec<PathBuf> {
        self.chosen_alone()
            .filter(|entry| entry.is_folder)
            .map(|entry| self.folder.path.join(&entry.name))
            .collect()
    }

    pub fn kind_of(&self, path: &Path, mimes: &Mimes) -> String {
        if path == self.folder.path {
            return FOLDER.to_owned();
        }

        self.entry_at(path).map_or_else(
            || {
                let name = path.file_name().unwrap_or_default().to_string_lossy();

                mimes.of_a_name(&name).unwrap_or(UNKNOWN).to_owned()
            },
            |entry| entry.kind.clone(),
        )
    }

    pub fn entry_at(&self, path: &Path) -> Option<&Entry> {
        let name = self.name_within(path).as_os_str();

        self.folder
            .entries
            .iter()
            .chain(self.inside.entries().map(|(_, entry)| entry))
            .find(|entry| entry.name == name)
    }
}

impl Asked {
    pub fn found(&self) -> PathBuf {
        match self.path.parent() {
            Some(above) if self.path.is_file() => above.to_path_buf(),

            _ => self
                .otherwise
                .iter()
                .find(|folder| folder.is_dir())
                .unwrap_or(&self.path)
                .clone(),
        }
    }
}

impl PartialEq for Recipe {
    fn eq(&self, other: &Self) -> bool {
        let is_only_alike = match (&self.only, &other.only) {
            (Some(one), Some(other)) => Arc::ptr_eq(one, other),
            (one, other) => one.is_none() && other.is_none(),
        };

        self.by == other.by
            && self.sought == other.sought
            && self.by_folder == other.by_folder
            && self.by_day == other.by_day
            && self.unfolds == other.unfolds
            && is_only_alike
    }
}

impl Recipe {
    pub fn order(&self, folder: &Folder) -> InOrder {
        let places = self.places(folder);
        let by_day = self
            .by_day
            .as_ref()
            .and_then(|by_day| by_day.order(folder, &self.by, &places));

        let size = places
            .iter()
            .map(|at| &folder.entries[*at])
            .filter(|entry| !entry.is_folder)
            .map(|entry| entry.size)
            .sum();

        match by_day {
            Some((places, days)) => InOrder {
                places,
                days: Some(Arc::new(days)),
                size,
            },
            None => InOrder {
                places,
                days: None,
                size,
            },
        }
    }

    pub fn places(&self, folder: &Folder) -> Vec<usize> {
        let mut order = folder.order(&self.by, &self.sought);

        if let Some(only) = &self.only {
            order.retain(|at| only.takes(&folder.entries[*at]));
        }

        let lies = |at: &usize| folded(&lies_in(&folder.entries[*at].name));

        match self.by_folder {
            Some(false) => order.sort_by_cached_key(lies),
            Some(true) => order.sort_by_cached_key(|at| Reverse(lies(at))),
            None => {}
        }

        order
    }

    pub fn ready(self, folder: &Folder) -> Ready {
        Ready {
            order: self.order(folder),
            recipe: self,
        }
    }
}

impl Seen {
    pub fn at(path: PathBuf) -> Self {
        Self {
            listing: Listing {
                folder: Arc::new(Folder {
                    path,
                    ..Folder::default()
                }),
                ..Listing::default()
            },
            sought: None,
            asked: None,
            only: None,
            search: None,
            otherwise: Vec::new(),
            is_read: false,
            arranging: 0,
            before: Vec::new(),
            after: Vec::new(),
            typed_ahead: TypedAhead::default(),
            by_day: None,
            is_unfolded_in: false,
            unfolded_last: None,
            unfolding: HashSet::new(),
        }
    }

    pub fn beside(shown: &Self) -> Self {
        Self {
            listing: Listing {
                chosen: Arc::default(),
                ..shown.listing.clone()
            },
            is_read: shown.is_read,
            is_unfolded_in: shown.is_unfolded_in,
            ..Self::at(shown.path().to_path_buf())
        }
    }

    pub fn shows(&self, folder: &Path) -> bool {
        self.path() == folder
            || self
                .listing
                .folder
                .gathered_from
                .iter()
                .any(|also| also == folder)
    }

    pub fn unfolded_at(&self, folder: &Path) -> Option<OsString> {
        let name = folder.strip_prefix(self.path()).ok()?.as_os_str();

        self.listing.inside.holds(name).then(|| name.to_owned())
    }

    pub fn path(&self) -> &Path {
        &self.listing.folder.path
    }

    pub fn can_go(&self, step: Step) -> bool {
        match step {
            Step::Back => !self.before.is_empty(),
            Step::Forward => !self.after.is_empty(),
            Step::Onward | Step::Again => true,
        }
    }

    pub fn ask(&mut self, path: PathBuf, step: Step, number: u64) {
        let chooses = self
            .path()
            .strip_prefix(&path)
            .ok()
            .and_then(|below| below.iter().next())
            .map(OsStr::to_owned)
            .into_iter()
            .collect();

        self.asked = Some(Asked {
            path,
            number,
            step,
            chooses,
            otherwise: std::mem::take(&mut self.otherwise),
            sought: None,
        });
    }

    pub fn where_it_stands(&self) -> Stood {
        Stood {
            path: self.path().to_path_buf(),
            before: self.before.clone(),
            after: self.after.clone(),
            chosen: self
                .listing
                .chosen_entries()
                .map(|entry| entry.name.clone())
                .collect(),
            sought: self.sought.clone(),
        }
    }

    pub fn come_back(&mut self, stood: Stood, number: u64) {
        self.before = stood.before;
        self.after = stood.after;

        if stood.path == self.path() {
            self.asked = None;
            return;
        }

        self.ask(stood.path, Step::Again, number);

        if let Some(asked) = &mut self.asked {
            asked.chooses = stood.chosen;
            asked.sought = stood.sought;
        }
    }

    pub fn step(&mut self, step: Step, number: u64) -> bool {
        let to = match step {
            Step::Back => self.before.last().cloned(),
            Step::Forward => self.after.last().cloned(),
            Step::Onward => None,
            Step::Again => Some(self.listing.folder.path.clone()),
        };

        to.is_some_and(|path| {
            self.ask(path, step, number);
            true
        })
    }

    pub fn choose_once_read(&mut self, names: Vec<OsString>) {
        if let Some(asked) = &mut self.asked {
            asked.chooses = names;
        }
    }

    #[must_use]
    pub fn take(&mut self, folder: Folder, ready: Option<Ready>, by: &config::Files) -> bool {
        let Some(mut asked) = self.asked.take() else {
            return false;
        };

        if asked.path.parent() == Some(&folder.path)
            && let Some(name) = asked.path.file_name()
        {
            asked.chooses = vec![name.to_owned()];
        }

        self.is_read = true;

        if self.search.is_some() && self.path() == folder.path {
            let recipe = self.recipe(by, &folder.path);
            let order = match ready {
                Some(ready) if ready.recipe == recipe => ready.order,
                _ => recipe.order(&folder),
            };

            self.read_while_searching(folder, order);
            self.choose(&asked.chooses);
            return false;
        }

        let left = self.listing.folder.path.clone();
        let is_another = left != folder.path;

        match asked.step {
            Step::Again => {}

            Step::Onward if is_another => {
                self.before.push(left);
                self.after.clear();
            }

            Step::Onward => {}

            Step::Back => {
                self.before.pop();
                self.after.push(left);
            }

            Step::Forward => {
                self.after.pop();
                self.before.push(left);
            }
        }

        if is_another {
            self.sought = asked.sought.take();
            self.search = None;
            self.unfolding.clear();
            self.listing = Listing::default();
        }

        let recipe = self.recipe(by, &folder.path);
        let is_large = folder.entries.len() > ORDERED_AT_ONCE;

        let (order, is_out_of_order) = match ready {
            Some(ready) if ready.recipe == recipe => (ready.order, false),
            Some(ready) if is_large => (ready.order, true),
            _ => (recipe.order(&folder), false),
        };

        self.arranging += 1;
        self.lay(Arc::new(folder), order, &recipe);
        self.choose(&asked.chooses);
        is_out_of_order
    }

    pub fn recipe(&self, by: &config::Files, path: &Path) -> Recipe {
        let is_the_same = path == self.path();
        let sought = self
            .sought
            .clone()
            .filter(|_| is_the_same)
            .unwrap_or_default();

        Recipe {
            unfolds: by.arranged == Arranged::List && sought.is_empty(),
            by_day: self
                .by_day
                .clone()
                .filter(|_| ByDay::is_wanted(by) && !(is_the_same && self.search.is_some())),
            by: config::Files {
                sorted: by.sorted,
                is_falling: by.is_falling,
                puts_folders_first: by.puts_folders_first,
                puts_hidden_last: by.puts_hidden_last,
                shows_hidden: by.shows_hidden,
                ..config::Files::default()
            },
            sought: if self.search.is_none() {
                sought
            } else {
                String::new()
            },
            only: self.only.clone(),
            by_folder: self
                .search
                .as_ref()
                .filter(|_| is_the_same)
                .and_then(|search| search.by_folder),
        }
    }

    pub fn choose(&mut self, names: &[OsString]) {
        if names.is_empty() {
            return;
        }

        let names: HashSet<&OsStr> = names.iter().map(OsString::as_os_str).collect();
        let places: Vec<usize> = (0..self.listing.order.len())
            .filter(|place| {
                self.listing
                    .entry(*place)
                    .is_some_and(|entry| names.contains(entry.name.as_os_str()))
            })
            .collect();

        if !places.is_empty() {
            self.listing.chosen = Arc::new(Chosen::these(places));
        }
    }

    #[must_use]
    pub fn arrange(&mut self, by: &config::Files) -> Option<Job> {
        let recipe = self.recipe(by, self.path());
        let folder = Arc::clone(&self.listing.folder);

        self.arranging += 1;

        if folder.entries.len() > ORDERED_AT_ONCE && self.search.is_none() {
            return Some(Job {
                number: self.arranging,
                folder,
                recipe,
            });
        }

        let order = recipe.order(&folder);

        self.lay(folder, order, &recipe);
        None
    }

    pub fn ordered(&mut self, number: u64, order: InOrder, by: &config::Files) {
        if number == self.arranging {
            let recipe = self.recipe(by, self.path());

            self.lay(Arc::clone(&self.listing.folder), order, &recipe);
        }
    }

    pub fn lay_what_was_found(&mut self, folder: Folder, by: &config::Files) {
        let recipe = self.recipe(by, &folder.path);
        let order = recipe.order(&folder);

        self.arranging += 1;
        self.lay(Arc::new(folder), order, &recipe);
    }

    pub fn loses(&mut self, gone: &HashSet<PathBuf>) {
        let folder = Arc::clone(&self.listing.folder);
        let stays = |entry: &Entry| !gone.contains(&folder.path.join(&entry.name));

        let kept: Vec<bool> = self
            .listing
            .outer
            .iter()
            .map(|at| stays(&folder.entries[*at]))
            .collect();
        let inside = self.listing.inside.keeping(stays);

        if kept.iter().all(|stays| *stays) && inside.is_none() {
            return;
        }

        let places: Vec<usize> = self
            .listing
            .outer
            .iter()
            .zip(&kept)
            .filter(|(_, stays)| **stays)
            .map(|(at, _)| *at)
            .collect();
        let size = places
            .iter()
            .map(|at| &folder.entries[*at])
            .filter(|entry| !entry.is_folder)
            .map(|entry| entry.size)
            .sum();
        let days = self
            .listing
            .days
            .as_ref()
            .map(|days| Arc::new(days.keeping(&kept)));
        let inside = inside.map_or_else(|| Arc::clone(&self.listing.inside), Arc::new);

        self.lay_with(Arc::clone(&folder), InOrder { places, days, size }, inside);
    }

    fn lay(&mut self, folder: Arc<Folder>, order: InOrder, recipe: &Recipe) {
        let unfolds = recipe.unfolds && !folder.is_a_bin();
        let inside = if unfolds && self.search.is_none() {
            Arc::new(self.listing.inside.laid_by(recipe))
        } else {
            Arc::default()
        };

        self.is_unfolded_in = unfolds;
        self.lay_with(folder, order, inside);
    }

    fn lay_with(&mut self, folder: Arc<Folder>, order: InOrder, inside: Arc<Inside>) {
        let outer = Arc::new(order.places);

        let (places, above) = if inside.is_empty() {
            (Arc::clone(&outer), HashMap::new())
        } else {
            let (places, above) = inside.among(&folder, &outer);

            (Arc::new(places), above)
        };

        let before = std::mem::replace(
            &mut self.listing,
            Listing {
                folder,
                order: places,
                chosen: Arc::default(),
                inside,
                days: order.days,
                size: order.size,
                outer,
                above: Arc::new(above),
            },
        );

        if before.chosen.stands_at().is_some() || !before.chosen.is_empty() {
            self.listing.chosen = Arc::new(self.listing.chosen_as_in(&before));
        }
    }

    pub fn unfold(&mut self, name: OsString) -> Option<PathBuf> {
        let path = self.path().join(&name);

        (!self.listing.inside.holds(&name) && self.unfolding.insert(name)).then_some(path)
    }

    pub fn fold(&mut self, name: &OsStr) {
        self.unfolding.retain(|unfolding| unfolding != name);

        if !self.listing.inside.holds(name) {
            return;
        }

        let had_chosen = !self.listing.chosen.is_empty();

        self.lay_inside(self.listing.inside.without(name));

        if had_chosen && self.listing.chosen.is_empty() {
            self.choose(&[name.to_owned()]);
        }
    }

    pub fn is_to_be_unfolded(&self, name: &OsStr) -> bool {
        self.unfolding.contains(name) || self.listing.inside.holds(name)
    }

    pub fn take_what_unfolds(&mut self, unfolded: Unfolded, by: &config::Files) {
        if !self.is_to_be_unfolded(&unfolded.name) {
            return;
        }

        let recipe = self.recipe(by, self.path());

        if self.unfolding.remove(&unfolded.name) {
            self.unfolded_last = Some((PathBuf::from(&unfolded.name), Instant::now()));
        }

        if recipe.unfolds {
            self.lay_inside(self.listing.inside.with(unfolded).laid_by(&recipe));
        }
    }

    fn lay_inside(&mut self, inside: Inside) {
        let order = InOrder {
            places: self.listing.outer.to_vec(),
            days: self.listing.days.clone(),
            size: self.listing.size,
        };

        self.lay_with(Arc::clone(&self.listing.folder), order, Arc::new(inside));
    }

    pub fn keep_only(&mut self, place: Option<usize>) {
        self.listing.chosen = Arc::new(place.map_or_else(Chosen::default, Chosen::only));
    }

    pub fn pick(&mut self, pick: &Pick, now: Instant) {
        let count = self.listing.order.len();
        let pick = match pick {
            Pick::Letter(letter) => match self.found_by(*letter, now) {
                Some(place) => Pick::Only(place),
                None => return,
            },
            pick => pick.clone(),
        };

        Arc::make_mut(&mut self.listing.chosen).take(&pick, count);
    }

    fn found_by(&mut self, letter: char, now: Instant) -> Option<usize> {
        let listing = &self.listing;

        self.typed_ahead.place_of(
            (letter, now),
            listing.chosen.stands_at(),
            listing.order.len(),
            |place| listing.entry(place).map(|entry| entry.shown.as_str()),
        )
    }

    pub fn just_unfolded(&self) -> Option<PathBuf> {
        const COMES_WITHIN: Duration = Duration::from_millis(400);

        self.unfolded_last
            .as_ref()
            .filter(|(_, when)| when.elapsed() < COMES_WITHIN)
            .map(|(folder, _)| folder.clone())
    }

    pub fn unfolds(&self) -> bool {
        self.is_unfolded_in && self.search.is_none() && !self.is_sought()
    }

    pub fn is_sought(&self) -> bool {
        self.sought
            .as_ref()
            .is_some_and(|sought| !sought.is_empty())
    }

    pub fn title(&self) -> String {
        self.listing.folder.title()
    }
}

#[cfg(test)]
mod tests {
    use std::{
        path::PathBuf,
        time::{Duration, Instant},
    };

    use vde_programs::Mimes;
    use vde_toolkit::{Pick, config::Files};
    use vde_work::{Entry, Folder};

    use super::{ORDERED_AT_ONCE, Seen, Step};

    fn folder(path: &str, names: &[&str]) -> Folder {
        Folder {
            path: PathBuf::from(path),
            entries: names
                .iter()
                .map(|name| Entry::new(name.into(), None, false, &Mimes::default()))
                .collect(),
            ..Folder::default()
        }
    }

    fn go(seen: &mut Seen, path: &str, names: &[&str]) {
        seen.ask(PathBuf::from(path), Step::Onward, 0);

        assert!(!seen.take(folder(path, names), None, &Files::default()));
    }

    fn chosen(seen: &Seen) -> Vec<PathBuf> {
        seen.listing.chosen_paths()
    }

    #[test]
    fn what_is_listed_by_a_whole_path_is_found_by_it() {
        let mut seen = Seen::at(PathBuf::from("/home/a/Trash/files"));

        go(
            &mut seen,
            "/home/a/Trash/files",
            &["near", "/media/usb/.Trash-1000/files/far"],
        );

        let listing = &seen.listing;

        for path in [
            "/home/a/Trash/files/near",
            "/media/usb/.Trash-1000/files/far",
        ] {
            let path = PathBuf::from(path);
            let place = listing.place_of(&path).unwrap();
            let entry = listing.entry(place).unwrap();

            assert_eq!(listing.entry_at(&path), Some(entry));
            assert_eq!(listing.folder.path.join(&entry.name), path);
        }
    }

    #[test]
    fn one_goes_back_and_forward_and_finds_where_one_came_from() {
        let mut seen = Seen::at(PathBuf::from("/a/b/c"));

        go(&mut seen, "/a", &["b", "x"]);

        assert_eq!(chosen(&seen), [PathBuf::from("/a/b")]);

        go(&mut seen, "/other", &[]);

        assert!(seen.step(Step::Back, 1));

        assert!(!seen.take(folder("/a", &["b"]), None, &Files::default()));

        assert!(seen.can_go(Step::Back));
        assert!(seen.can_go(Step::Forward));

        go(&mut seen, "/third", &[]);

        assert!(!seen.can_go(Step::Forward));
    }

    #[test]
    fn what_is_chosen_stays_chosen_when_the_folder_changes() {
        let mut seen = Seen::at(PathBuf::from("/"));

        go(&mut seen, "/a", &["b", "c", "d"]);
        seen.pick(&Pick::Only(1), Instant::now());

        assert!(seen.step(Step::Again, 1));

        assert!(!seen.take(folder("/a", &["a", "b", "c"]), None, &Files::default()));

        assert_eq!(chosen(&seen), [PathBuf::from("/a/c")]);
    }

    #[test]
    fn what_is_chosen_stays_chosen_when_it_is_sorted_the_other_way() {
        let mut seen = Seen::at(PathBuf::from("/"));
        let other_way = Files {
            is_falling: true,
            ..Files::default()
        };

        go(&mut seen, "/a", &["b", "c", "d"]);
        seen.pick(&Pick::Only(0), Instant::now());

        assert!(seen.arrange(&other_way).is_none());
        assert_eq!(seen.listing.chosen.stands_at(), Some(2));
        assert_eq!(chosen(&seen), [PathBuf::from("/a/b")]);
    }

    #[test]
    fn a_large_folder_is_sorted_elsewhere_and_an_order_that_came_late_is_dropped() {
        let mut seen = Seen::at(PathBuf::from("/"));
        let names: Vec<String> = (0..=ORDERED_AT_ONCE).map(|n| n.to_string()).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let other_way = Files {
            is_falling: true,
            ..Files::default()
        };

        go(&mut seen, "/a", &names);
        seen.pick(&Pick::Only(0), Instant::now());

        let late = seen.arrange(&other_way).unwrap();
        let job = seen.arrange(&other_way).unwrap();

        assert_eq!(seen.listing.chosen.stands_at(), Some(0));

        seen.ordered(late.number, late.recipe.order(&late.folder), &other_way);

        assert_eq!(seen.listing.chosen.stands_at(), Some(0));

        seen.ordered(job.number, job.recipe.order(&job.folder), &other_way);

        assert_eq!(seen.listing.chosen.stands_at(), Some(ORDERED_AT_ONCE));
        assert_eq!(chosen(&seen), [PathBuf::from("/a/0")]);
    }

    #[test]
    fn letters_typed_together_find_a_name_and_one_again_the_next() {
        let mut seen = Seen::at(PathBuf::from("/"));
        let began = Instant::now();
        let later = began + Duration::from_secs(5);

        go(&mut seen, "/a", &["bar", "baz", "boo", "car"]);

        let mut after = |letter, at| {
            seen.pick(&Pick::Letter(letter), at);
            seen.listing.chosen.stands_at()
        };

        assert_eq!(after('b', began), Some(0));
        assert_eq!(after('o', began), Some(2));
        assert_eq!(after('c', later), Some(3));
        assert_eq!(after('b', later + Duration::from_secs(5)), Some(0));
    }
}
