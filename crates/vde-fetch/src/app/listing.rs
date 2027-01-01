use std::{
    cmp::Reverse,
    collections::HashMap,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    time::Instant,
};

use vde_programs::own_folder;
use vde_toolkit::{Chosen, Desk, Pick, widgets::Icon};
use vde_work::name_of;

use super::{FetchApp, Message};
use crate::{
    fetches::{Download, Number, Stand, Told, Wish},
    opening, view,
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Place {
    #[default]
    All,
    Downloading,
    Waiting,
    Finished,
    Failed,
    Folder(Arc<Path>),
    Limits,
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
            Self::Downloading => "downloading".to_owned(),
            Self::Waiting => "waiting".to_owned(),
            Self::Finished => "finished".to_owned(),
            Self::Failed => "failed".to_owned(),
            Self::Folder(folder) => format!("folder {}", folder.display()),
            Self::Limits => "limits".to_owned(),
        }
    }

    fn holds(&self, download: &Download) -> bool {
        match self {
            Self::All => true,
            Self::Downloading => download.stand.is_running(),
            Self::Waiting => download.stand.is_waiting(),
            Self::Finished => matches!(download.stand, Stand::Finished { .. }),
            Self::Failed => download.stand.has_failed(),
            Self::Folder(folder) => download.folder == *folder,
            Self::Limits => false,
        }
    }
}

impl Counts {
    fn of(told: &Told) -> Self {
        const MOST: usize = 6;

        let mut counts = Self::default();
        let mut folders: HashMap<Arc<Path>, (usize, usize)> = HashMap::new();

        for download in &*told.downloads {
            let stand = &download.stand;

            counts.downloading += usize::from(stand.is_running());
            counts.waiting += usize::from(stand.is_waiting());
            counts.finished += usize::from(matches!(stand, Stand::Finished { .. }));
            counts.failed += usize::from(stand.has_failed());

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
    pub fn only_chosen(&self) -> Option<&Arc<Download>> {
        let at = self.chosen.items().next()?;

        (self.chosen.count() == 1).then(|| self.at(at)).flatten()
    }

    pub fn chosen_downloads(&self) -> Vec<Arc<Download>> {
        self.chosen
            .items()
            .filter_map(|at| self.at(at).cloned())
            .collect()
    }

    pub fn goes_on_next(&self) -> bool {
        let chosen = self.what_is_meant();

        !chosen.iter().any(|download| download.stand.can_be_paused())
            && chosen.iter().any(|download| download.stand.can_go_on())
    }

    pub fn can_be_paused_or_go_on(&self) -> bool {
        self.what_is_meant()
            .iter()
            .any(|download| download.stand.can_be_paused() || download.stand.can_go_on())
    }

    pub(super) fn takes_the_list(&mut self, told: Told) {
        let is_in_the_same_order = self.told.downloads.len() == told.downloads.len()
            && self
                .told
                .downloads
                .iter()
                .zip(told.downloads.iter())
                .all(|(one, other)| one.number == other.number);
        let kept = self.numbers_shown();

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

        let shown = self.what_is_shown();

        if !is_in_the_same_order || shown != *self.shown {
            self.shown = Rc::new(shown);
            self.chooses_the_same(&kept);
        }
    }

    pub(super) fn lists_anew(&mut self) {
        let kept = self.numbers_shown();

        self.shown = Rc::new(self.what_is_shown());
        self.chooses_the_same(&kept);
        self.watches();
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

    pub(super) fn goes_to(&mut self, place: Place, desk: &mut Desk<Message>) {
        desk.leave_the_leaf();
        self.place = place;
        self.chosen = Chosen::default();
        self.lists_anew();
    }

    pub(super) fn is_picked(&mut self, pick: &Pick, desk: &mut Desk<Message>) {
        match pick {
            Pick::Out => {}

            Pick::Open(at) => {
                self.chosen.take(pick, self.shown.len());

                match self.at(*at).map(|download| download.stand.clone()) {
                    Some(Stand::NeedsSignIn { .. }) => self.asks_to_sign_in(),

                    Some(Stand::Finished { .. } | Stand::Sharing) => {
                        if let Some(download) = self.at(*at) {
                            opening::opens(download.path(), None);
                        }
                    }

                    _ => self.prefers(|prefs| prefs.shows_details = true),
                }
            }

            Pick::Letter(letter) => {
                let names = |at: usize| {
                    let at = *self.shown.get(at)?;

                    Some(self.told.downloads.get(at)?.name.as_str())
                };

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

        self.watches();

        if let Some(at) = self.chosen.stands_at()
            && self.chosen.count() == 1
            && let Some(download) = self.at(at)
        {
            desk.bring_into_view(view::key_of_a_row(download.number));
        }
    }

    pub(super) fn watches(&mut self) {
        let wanted = self
            .only_chosen()
            .filter(|_| self.prefs.shows_details)
            .map(|download| download.number);

        if wanted != self.details.as_ref().map(|details| details.number) {
            self.details = None;
        }

        self.behind.wishes(Wish::Watch(wanted));
    }

    pub(super) fn pauses(&self) {
        self.behind.wishes(Wish::Pause(
            self.numbers_of(|download| download.stand.can_be_paused()),
        ));
    }

    pub(super) fn goes_on(&self) {
        self.behind.wishes(Wish::GoOn(
            self.numbers_of(|download| download.stand.can_go_on()),
        ));
    }

    pub(super) fn to_the_top(&self) {
        for download in self.chosen_downloads().iter().rev() {
            self.behind.wishes(Wish::Move(download.number, 0));
        }
    }

    fn what_is_meant(&self) -> Vec<Arc<Download>> {
        if self.chosen.is_empty() {
            self.shown
                .iter()
                .filter_map(|at| self.told.downloads.get(*at).cloned())
                .collect()
        } else {
            self.chosen_downloads()
        }
    }

    fn numbers_of(&self, which: impl Fn(&Download) -> bool) -> Vec<Number> {
        self.what_is_meant()
            .iter()
            .filter(|download| which(download))
            .map(|download| download.number)
            .collect()
    }

    fn at(&self, at: usize) -> Option<&Arc<Download>> {
        self.told.downloads.get(*self.shown.get(at)?)
    }

    fn numbers_shown(&self) -> Vec<Option<Number>> {
        self.chosen
            .items()
            .chain(self.chosen.stands_at())
            .max()
            .map_or_else(Vec::new, |last| {
                (0..=last)
                    .map(|at| self.at(at).map(|download| download.number))
                    .collect()
            })
    }

    fn what_is_shown(&self) -> Vec<usize> {
        let sought = self.search.trim().to_lowercase();
        let is_sought = |download: &Download| {
            sought.is_empty() || download.name.to_lowercase().contains(&sought)
        };

        self.told
            .downloads
            .iter()
            .enumerate()
            .filter(|(_, download)| self.place.holds(download) && is_sought(download))
            .map(|(at, _)| at)
            .collect()
    }

    fn chooses_the_same(&mut self, before: &[Option<Number>]) {
        if before.is_empty() {
            return;
        }

        let places: HashMap<Number, usize> = self
            .shown
            .iter()
            .enumerate()
            .map(|(place, at)| (self.told.downloads[*at].number, place))
            .collect();

        self.chosen = self.chosen.moved(|at| {
            let number = (*before.get(at)?)?;

            places.get(&number).copied()
        });
    }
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
