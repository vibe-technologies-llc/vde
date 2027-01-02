use std::{
    cmp::Reverse,
    collections::HashMap,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    time::Instant,
};

use vde_programs::own_folder;
use vde_toolkit::{Chosen, Pick, widgets::Icon};
use vde_work::name_of;

use super::{
    FetchApp,
    ordering::{Column, Group, Row, Sorted, Totals, put_in_order},
};
use crate::{
    fetches::{Download, Number, Stand, Told, Wish},
    opening,
};

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
enum Mark {
    Heading(Group),
    Download(Number),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Place {
    #[default]
    All,
    Of(Group),
    Speed,
    Folder(Arc<Path>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedIn {
    pub folder: Arc<Path>,
    pub name: String,
    pub icon: Icon,
    count: usize,
    images: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub downloading: usize,
    pub waiting: usize,
    pub finished: usize,
    pub failed: usize,
    pub folders: Vec<SavedIn>,
}

impl Place {
    pub fn key(&self) -> String {
        match self {
            Self::All => "all".to_owned(),
            Self::Of(group) => format!("{group:?}"),
            Self::Folder(folder) => format!("folder {}", folder.display()),
            Self::Speed => "speed".to_owned(),
        }
    }

    const fn has_groups(&self) -> bool {
        matches!(self, Self::All | Self::Folder(_))
    }

    fn holds(&self, download: &Download) -> bool {
        match self {
            Self::All => true,
            Self::Of(group) => Group::of(&download.stand) == *group,
            Self::Folder(folder) => download.folder == *folder,
            Self::Speed => false,
        }
    }
}

impl Counts {
    pub const fn of_a_group(&self, group: Group) -> usize {
        match group {
            Group::Downloading => self.downloading,
            Group::Waiting => self.waiting,
            Group::Failed => self.failed,
            Group::Finished => self.finished,
        }
    }

    fn of(told: &Told) -> Self {
        const MOST: usize = 6;

        let mut counts = Self::default();
        let mut folders: HashMap<Arc<Path>, (usize, usize)> = HashMap::new();

        for download in &*told.downloads {
            let of_its_group = match Group::of(&download.stand) {
                Group::Downloading => &mut counts.downloading,
                Group::Waiting => &mut counts.waiting,
                Group::Failed => &mut counts.failed,
                Group::Finished => &mut counts.finished,
            };

            *of_its_group += 1;

            let held = folders.entry(Arc::clone(&download.folder)).or_default();

            held.0 += 1;
            held.1 += usize::from(is_an_image_of_a_disk(&download.name));
        }

        let mut folders: Vec<SavedIn> = folders
            .into_iter()
            .map(|(folder, (count, images))| SavedIn {
                name: name_of(&folder),
                icon: if images * 2 > count {
                    Icon::Drive
                } else {
                    Icon::Folder
                },
                folder,
                count,
                images,
            })
            .collect();

        folders.sort_by(|one, other| {
            (Reverse(one.count), &one.name).cmp(&(Reverse(other.count), &other.name))
        });
        folders.truncate(MOST);

        for saved in &mut folders {
            if let Some(icon) = icon_of_an_own_folder(&saved.folder) {
                saved.icon = icon;
            }
        }

        counts.folders = folders;
        counts
    }
}

impl FetchApp {
    pub fn only_chosen(&self) -> Option<Arc<Download>> {
        match self.chosen_downloads().as_slice() {
            [only] => Some(Arc::clone(only)),
            _ => None,
        }
    }

    pub fn chosen_downloads(&self) -> Vec<Arc<Download>> {
        if let Some(opened) = self.opened_download() {
            return vec![Arc::clone(opened)];
        }

        self.chosen
            .items()
            .filter_map(|at| self.at(at).cloned())
            .collect()
    }

    pub fn goes_on_next(&self) -> bool {
        would_go_on(&self.what_is_meant())
    }

    pub fn can_be_paused_or_go_on(&self) -> bool {
        self.what_is_meant()
            .iter()
            .any(|download| download.stand.can_be_paused() || download.stand.can_go_on())
    }

    pub fn can_all_be_paused(&self) -> bool {
        self.told
            .downloads
            .iter()
            .any(|download| download.stand.can_be_paused())
    }

    pub fn can_all_go_on(&self) -> bool {
        self.told
            .downloads
            .iter()
            .any(|download| download.stand.can_go_on())
    }

    fn downloads_shown(&self) -> impl Iterator<Item = &Download> + Clone {
        self.held
            .iter()
            .filter_map(|at| self.told.downloads.get(*at))
            .map(Arc::as_ref)
    }

    pub(super) fn takes_the_list(&mut self, told: Told) {
        let is_in_the_same_order = self.told.downloads.len() == told.downloads.len()
            && self
                .told
                .downloads
                .iter()
                .zip(told.downloads.iter())
                .all(|(one, other)| one.number == other.number);
        let kept = self.marks_shown();

        self.told = told;
        self.counts = Counts::of(&self.told);

        if let Place::Folder(folder) = &self.place
            && !self
                .told
                .downloads
                .iter()
                .any(|download| download.folder == *folder)
        {
            self.place = Place::All;
        }

        if self.opened.is_some() && self.opened_download().is_none() {
            self.opened = None;
            self.details = None;
        }

        let (held, shown) = self.what_is_shown();

        self.held = held;
        self.totals = Totals::of(self.downloads_shown());

        if !is_in_the_same_order || shown != *self.shown {
            self.shown = Rc::new(shown);
            self.chooses_the_same(&kept);
        }
    }

    pub(super) fn lists_anew(&mut self) {
        let kept = self.marks_shown();
        let (held, shown) = self.what_is_shown();

        self.held = held;
        self.totals = Totals::of(self.downloads_shown());
        self.shown = Rc::new(shown);
        self.chooses_the_same(&kept);
    }

    pub(super) fn folds(&mut self, group: Group) {
        if !self.folded.remove(&group) {
            self.folded.insert(group);
        }

        self.lists_anew();
    }

    pub(super) fn sorts(&mut self, by: Column) {
        self.sorted = Sorted::after(self.sorted, by);
        self.lists_anew();
    }

    pub(super) fn is_carried_to(&self, number: Number, place: usize) -> Option<usize> {
        let of = |row: &Row| {
            let at = row.download()?;
            let download = self.told.downloads.get(at)?;

            Some((at, download.number, Group::of(&download.stand)))
        };
        let (.., group) = self
            .shown
            .iter()
            .filter_map(of)
            .find(|(_, other, _)| *other == number)?;

        self.shown
            .iter()
            .enumerate()
            .filter_map(|(place, row)| Some((place, of(row)?)))
            .filter(|(_, (.., other))| *other == group)
            .min_by_key(|(other, _)| other.abs_diff(place))
            .map(|(_, (at, ..))| at)
    }

    pub(super) fn moves_at_once(&mut self, number: Number, to: usize) {
        let mut downloads = (*self.told.downloads).clone();

        if let Some(from) = downloads
            .iter()
            .position(|download| download.number == number)
        {
            let moved = downloads.remove(from);

            downloads.insert(to.min(downloads.len()), moved);

            let told = Told {
                downloads: Arc::new(downloads),
                ..self.told.clone()
            };

            self.takes_the_list(told);
        }
    }

    pub(super) fn goes_to(&mut self, place: Place) {
        self.place = place;
        self.chosen = Chosen::default();
        self.opened = None;
        self.lists_anew();
        self.watches();
        self.looks_at_the_speed();
    }

    pub(super) fn is_picked(&mut self, pick: &Pick) {
        match pick {
            Pick::Out => {}

            Pick::Open(at) => {
                self.chosen.take(pick, self.shown.len());

                match self.shown.get(*at).copied() {
                    Some(Row::Heading(group, _)) => self.folds(group),
                    Some(Row::Download(_)) => self.opens_what_is_chosen(),
                    None => {}
                }
            }

            Pick::Letter(letter) => {
                let (shown, downloads) = (&self.shown, &self.told.downloads);

                let names =
                    |at: usize| Some(downloads.get(shown.get(at)?.download()?)?.name.as_str());

                let found = self.typed.place_of(
                    (*letter, Instant::now()),
                    self.chosen.stands_at(),
                    self.shown.len(),
                    names,
                );

                if let Some(at) = found {
                    self.chosen = Chosen::only(at);
                }
            }

            _ => self.chosen.take(pick, self.shown.len()),
        }
    }

    fn opens_what_is_chosen(&mut self) {
        let Some(download) = self.only_chosen() else {
            return;
        };

        match &download.stand {
            Stand::NeedsSignIn { .. } => self.asks_to_sign_in(),
            stand if stand.is_finished() => opening::opens(download.path(), None),
            _ => self.opens_the_details(),
        }
    }

    pub(super) fn pauses(&self) {
        self.pauses_these(&self.what_is_meant());
    }

    pub(super) fn goes_on(&self) {
        self.goes_on_with_these(&self.what_is_meant());
    }

    pub(super) fn pauses_these(&self, which: &[Arc<Download>]) {
        self.behind
            .wishes(Wish::Pause(numbers_of(which, |download| {
                download.stand.can_be_paused()
            })));
    }

    pub(super) fn goes_on_with_these(&self, which: &[Arc<Download>]) {
        self.behind.wishes(Wish::GoOn(numbers_of(which, |download| {
            download.stand.can_go_on()
        })));
    }

    pub(super) fn to_the_top(&self) {
        for download in self.chosen_downloads().iter().rev() {
            self.behind.wishes(Wish::Move(download.number, 0));
        }
    }

    pub(super) fn chooses_only(&mut self, number: Number) {
        let place = self.shown.iter().position(|row| {
            row.download()
                .and_then(|at| self.told.downloads.get(at))
                .is_some_and(|download| download.number == number)
        });

        self.chosen = place.map_or_else(Chosen::default, Chosen::only);
    }

    fn what_is_meant(&self) -> Vec<Arc<Download>> {
        let chosen = self.chosen_downloads();

        if chosen.is_empty() {
            self.held
                .iter()
                .filter_map(|at| self.told.downloads.get(*at).cloned())
                .collect()
        } else {
            chosen
        }
    }

    fn at(&self, place: usize) -> Option<&Arc<Download>> {
        self.told.downloads.get(self.shown.get(place)?.download()?)
    }

    fn mark_of(&self, row: Row) -> Option<Mark> {
        match row {
            Row::Heading(group, _) => Some(Mark::Heading(group)),
            Row::Download(at) => Some(Mark::Download(self.told.downloads.get(at)?.number)),
        }
    }

    fn marks_shown(&self) -> Vec<Option<Mark>> {
        self.chosen
            .items()
            .chain(self.chosen.stands_at())
            .max()
            .map_or_else(Vec::new, |last| {
                (0..=last)
                    .map(|at| self.mark_of(*self.shown.get(at)?))
                    .collect()
            })
    }

    fn what_is_shown(&self) -> (Vec<usize>, Vec<Row>) {
        let sought = self.search.trim().to_lowercase();
        let is_sought = |download: &Download| {
            sought.is_empty() || download.name.to_lowercase().contains(&sought)
        };
        let mut groups: [Vec<usize>; Group::ALL.len()] = Default::default();

        for (at, download) in self.told.downloads.iter().enumerate() {
            if self.place.holds(download) && is_sought(download) {
                groups[Group::of(&download.stand) as usize].push(at);
            }
        }

        let has_groups = self.place.has_groups();
        let mut shown = Vec::new();

        for (group, places) in Group::ALL.into_iter().zip(&mut groups) {
            if places.is_empty() {
                continue;
            }

            put_in_order(places, (group, self.sorted), &self.told.downloads);

            if has_groups {
                shown.push(Row::Heading(group, places.len()));
            }

            if !has_groups || !self.folded.contains(&group) {
                shown.extend(places.iter().copied().map(Row::Download));
            }
        }

        (groups.concat(), shown)
    }

    fn chooses_the_same(&mut self, before: &[Option<Mark>]) {
        if before.is_empty() {
            return;
        }

        let places: HashMap<Mark, usize> = self
            .shown
            .iter()
            .enumerate()
            .filter_map(|(place, row)| Some((self.mark_of(*row)?, place)))
            .collect();

        self.chosen = self.chosen.moved(|at| {
            let mark = (*before.get(at)?)?;

            places.get(&mark).copied()
        });
    }
}

fn would_go_on(which: &[Arc<Download>]) -> bool {
    !which.iter().any(|download| download.stand.can_be_paused())
        && which.iter().any(|download| download.stand.can_go_on())
}

fn numbers_of(which: &[Arc<Download>], wanted: impl Fn(&Download) -> bool) -> Vec<Number> {
    which
        .iter()
        .filter(|download| wanted(download))
        .map(|download| download.number)
        .collect()
}

fn is_an_image_of_a_disk(name: &str) -> bool {
    Path::new(name).extension().is_some_and(|ending| {
        ending.eq_ignore_ascii_case("iso") || ending.eq_ignore_ascii_case("img")
    })
}

fn icon_of_an_own_folder(folder: &Path) -> Option<Icon> {
    const OWN: [(&str, &str, Icon); 5] = [
        ("XDG_DOWNLOAD_DIR", "Downloads", Icon::Folder),
        ("XDG_VIDEOS_DIR", "Videos", Icon::Strip),
        ("XDG_MUSIC_DIR", "Music", Icon::Music),
        ("XDG_PICTURES_DIR", "Pictures", Icon::Image),
        ("XDG_DOCUMENTS_DIR", "Documents", Icon::Page),
    ];

    OWN.into_iter()
        .find(|(_, usual, _)| folder.ends_with(usual))
        .or_else(|| {
            OWN.into_iter().find(|(key, usual, _)| {
                own_folder(key, usual).is_some_and(|own: PathBuf| own == folder)
            })
        })
        .map(|(.., icon)| icon)
}
