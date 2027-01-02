use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};

use vde_document::{Action, Document};
use vde_toolkit::{Chosen, Pick, Ticked};

use super::{FetchApp, Of, Signing, With};
use crate::{
    fetches::{Found, Held, NotFound, Order, SignIn, Wish, links_in, links_typed},
    tree::Tree,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LookedUp {
    Looking,
    Found(Found),
    Not(NotFound),
}

#[derive(Clone, Debug)]
pub struct Looked {
    pub link: String,
    pub stand: LookedUp,
    pub is_ticked: bool,
    pub folder: Option<PathBuf>,
    pub files: Vec<Held>,
    pub sign_in: Option<SignIn>,
    pub is_taken: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Destination {
    pub folder: PathBuf,
    pub instead: Option<PathBuf>,
}

impl Destination {
    fn only(folder: PathBuf) -> Self {
        Self {
            folder,
            instead: None,
        }
    }
}

pub struct Adding {
    pub text: String,
    pub written: Option<Document>,
    pub looked: Rc<Vec<Looked>>,
    pub chosen: Option<PathBuf>,
    pub tree: Arc<Tree>,
    pub with: With,
    pub picked: Chosen,
}

impl Looked {
    fn at(link: String) -> Self {
        Self {
            link,
            stand: LookedUp::Looking,
            is_ticked: true,
            folder: None,
            files: Vec::new(),
            sign_in: None,
            is_taken: false,
        }
    }

    pub fn can_be_added(&self) -> bool {
        (self.is_taken || !matches!(self.stand, LookedUp::Not(NotFound::Failed(_))))
            && (self.files.is_empty() || self.files.iter().any(|file| file.is_wanted))
    }
}

impl Adding {
    pub fn new() -> Self {
        Self {
            text: String::new(),
            written: None,
            looked: Rc::default(),
            chosen: None,
            tree: Arc::default(),
            with: With::default(),
            picked: Chosen::default(),
        }
    }

    pub fn only_torrent(&self) -> Option<&Looked> {
        match self.looked.as_slice() {
            [only] if self.written.is_none() && only.files.len() > 1 => Some(only),
            _ => None,
        }
    }

    pub fn count(&self) -> usize {
        self.to_add().count()
    }

    pub fn size(&self) -> u64 {
        self.to_add()
            .filter_map(|looked| match &looked.stand {
                LookedUp::Found(found) => found.size,
                _ => None,
            })
            .sum()
    }

    pub fn all_ticked(&self) -> Ticked {
        let can_be_added = || self.looked.iter().filter(|looked| looked.can_be_added());

        ticked_of(
            can_be_added().filter(|looked| looked.is_ticked).count(),
            can_be_added().count(),
        )
    }

    pub fn all_files_ticked(&self) -> Ticked {
        let files = || {
            self.looked
                .iter()
                .flat_map(|looked| &looked.files)
                .filter(|file| !file.is_padding)
        };

        ticked_of(
            files().filter(|file| file.is_wanted).count(),
            files().count(),
        )
    }

    fn together_with(&self, at: usize) -> Vec<usize> {
        picked_with(&self.picked, at)
    }

    fn to_add(&self) -> impl Iterator<Item = &Looked> {
        self.looked
            .iter()
            .filter(|looked| looked.is_ticked && looked.can_be_added())
    }

    fn is_about(&mut self, links: Vec<String>) -> Vec<String> {
        let mut before: HashMap<String, Looked> =
            Rc::unwrap_or_clone(std::mem::take(&mut self.looked))
                .into_iter()
                .map(|looked| (looked.link.clone(), looked))
                .collect();
        let mut new = Vec::new();

        let looked = links
            .into_iter()
            .map(|link| {
                before.remove(&link).unwrap_or_else(|| {
                    new.push(link.clone());
                    Looked::at(link)
                })
            })
            .collect();

        self.looked = Rc::new(looked);
        self.picked = Chosen::default();
        new
    }

    fn goes_on_in_several_lines(&mut self, links: &[String]) {
        let mut document = Document::default();

        document.apply(Action::Paste(links.join("\n")));
        self.written = Some(document);
    }
}

impl FetchApp {
    pub(super) fn brings(&mut self, links: Vec<String>) {
        if links.is_empty() {
            return;
        }

        let adding = self.adding.get_or_insert_with(Adding::new);
        let mut all: Vec<String> = adding
            .looked
            .iter()
            .map(|looked| looked.link.clone())
            .collect();

        let known: HashSet<String> = all.iter().cloned().collect();

        all.extend(links.into_iter().filter(|link| !known.contains(link)));

        match all.as_slice() {
            [only] => adding.text.clone_from(only),
            _ => adding.goes_on_in_several_lines(&all),
        }

        self.looks_up(all);
    }

    pub(super) fn link_typed(&mut self, text: String) {
        let links = links_typed(&text);

        let Some(adding) = &mut self.adding else {
            return;
        };

        adding.text = text;

        if links.len() > 1 {
            adding.goes_on_in_several_lines(&links);
        }

        self.looks_up(links);
    }

    pub(super) fn links_written(&mut self, action: Action) {
        let Some(document) = self
            .adding
            .as_mut()
            .and_then(|adding| adding.written.as_mut())
        else {
            return;
        };

        document.apply(action);

        let text = document.text();
        let links = links_in(&text.slice(0..text.len()));

        self.looks_up(links);
    }

    pub(super) fn link_was_looked_up(&mut self, link: &str, found: Result<Found, NotFound>) {
        let Some(adding) = &mut self.adding else {
            return;
        };
        let is_alone = adding.looked.len() == 1;
        let Some(looked) = Rc::make_mut(&mut adding.looked)
            .iter_mut()
            .find(|looked| looked.link == link)
        else {
            return;
        };

        match found {
            Ok(found) => {
                looked.files = found.files.to_vec();
                looked.stand = LookedUp::Found(found);

                if is_alone {
                    adding.tree = Arc::new(Tree::of(&looked.files));
                }
            }

            Err(NotFound::NeedsSignIn { host }) => {
                let was_refused = looked.sign_in.take().is_some();

                looked.stand = LookedUp::Not(NotFound::NeedsSignIn { host: host.clone() });

                if is_alone && !looked.is_taken {
                    self.signing = Some(Signing {
                        is_wrong: was_refused,
                        ..Signing::in_at(Of::Link(link.to_owned()), host)
                    });
                }
            }

            Err(not_found) => looked.stand = LookedUp::Not(not_found),
        }
    }

    pub(super) fn link_is_several(&mut self, link: &str, links: Vec<String>) {
        let Some(adding) = &mut self.adding else {
            return;
        };

        Rc::make_mut(&mut adding.looked).retain(|looked| looked.link != link);
        self.brings(links);
    }

    pub(super) fn looks_again_with(&mut self, link: &str, sign_in: SignIn) {
        if let Some(looked) = self.adding.as_mut().and_then(|adding| {
            Rc::make_mut(&mut adding.looked)
                .iter_mut()
                .find(|looked| looked.link == link)
        }) {
            looked.stand = LookedUp::Looking;
            looked.sign_in = Some(sign_in.clone());
            self.behind
                .wishes(Wish::LookInto(link.to_owned(), Some(sign_in)));
        }
    }

    pub(super) fn ticks(&mut self, at: usize) {
        let Some(adding) = &mut self.adding else {
            return;
        };
        let Some(is_ticked) = adding.looked.get(at).map(|looked| !looked.is_ticked) else {
            return;
        };
        let together = adding.together_with(at);

        for at in together {
            if let Some(looked) = Rc::make_mut(&mut adding.looked).get_mut(at) {
                looked.is_ticked = is_ticked;
            }
        }
    }

    pub(super) fn ticks_all(&mut self) {
        let Some(adding) = &mut self.adding else {
            return;
        };

        if adding.only_torrent().is_some() {
            let is_wanted = adding.all_files_ticked() != Ticked::Yes;

            if let [only] = Rc::make_mut(&mut adding.looked).as_mut_slice() {
                for file in only.files.iter_mut().filter(|file| !file.is_padding) {
                    file.is_wanted = is_wanted;
                }
            }
        } else {
            let is_ticked = adding.all_ticked() != Ticked::Yes;

            for looked in Rc::make_mut(&mut adding.looked) {
                looked.is_ticked = is_ticked;
            }
        }
    }

    pub(super) fn picks_to_add(&mut self, pick: &Pick) {
        let Some(adding) = &mut self.adding else {
            return;
        };

        match (pick, adding.picked.stands_at()) {
            (Pick::Letter(' '), Some(at)) => self.ticks(at),
            (Pick::Letter(_) | Pick::Out, _) => {}
            _ => adding.picked.take(pick, adding.looked.len()),
        }
    }

    pub(super) fn picks_a_file(&mut self, pick: &Pick) {
        if let Pick::Open(place) = pick {
            let folder = self
                .files_shown()
                .get(*place)
                .and_then(|at| self.tree_shown().nodes.get(*at))
                .filter(|node| node.is_folder)
                .map(|node| node.path.clone());

            if let Some(folder) = folder {
                self.unfolds(folder);
            }

            return;
        }

        let count = self.files_shown().len();

        self.picked_files_mut().take(pick, count);
    }

    pub(super) fn unfolds(&mut self, folder: PathBuf) {
        let before = self.files_shown();

        if !self.unfolded.remove(&folder) {
            self.unfolded.insert(folder);
        }

        let after = self.files_shown();
        let picked = self.picked_files_mut();

        *picked = picked.moved(|place| after.binary_search(before.get(place)?).ok());
    }

    pub fn picked_files(&self) -> &Chosen {
        self.adding
            .as_ref()
            .map_or(&self.files_picked, |adding| &adding.picked)
    }

    fn picked_files_mut(&mut self) -> &mut Chosen {
        self.adding
            .as_mut()
            .map_or(&mut self.files_picked, |adding| &mut adding.picked)
    }

    fn tree_shown(&self) -> &Tree {
        self.adding
            .as_ref()
            .map_or(&*self.tree, |adding| &*adding.tree)
    }

    fn files_shown(&self) -> Vec<usize> {
        self.tree_shown().shown(&self.unfolded)
    }

    fn files_together_with(&self, at: usize) -> Vec<usize> {
        let shown = self.files_shown();

        let Ok(place) = shown.binary_search(&at) else {
            return vec![at];
        };

        picked_with(self.picked_files(), place)
            .into_iter()
            .filter_map(|place| shown.get(place).copied())
            .collect()
    }

    pub(super) fn saves_one_to(&mut self, at: usize, folder: PathBuf) {
        let Some(adding) = &mut self.adding else {
            return;
        };

        for at in adding.together_with(at) {
            if let Some(looked) = Rc::make_mut(&mut adding.looked).get_mut(at) {
                looked.folder = Some(folder.clone());
            }
        }
    }

    pub(super) fn ticks_a_file(&mut self, at: usize) {
        let together = self.files_together_with(at);

        if let Some(adding) = &mut self.adding {
            let tree = Arc::clone(&adding.tree);

            if let [only] = Rc::make_mut(&mut adding.looked).as_mut_slice() {
                tree.turns((at, &together), &mut only.files);
            }

            return;
        }

        if let Some(details) = &mut self.details {
            let mut files = details.files.to_vec();

            self.tree.turns((at, &together), &mut files);

            let wanted = files.iter().map(|file| file.is_wanted).collect();

            details.files = files.into();
            self.behind.wishes(Wish::Choose(details.number, wanted));
        }
    }

    pub(super) fn adds_now(&mut self) {
        let Some(adding) = self.adding.take() else {
            return;
        };
        let is_paused = !self.prefs.begins_at_once;
        let usual = self.prefs.folder();

        let orders: Vec<Order> = adding
            .looked
            .iter()
            .enumerate()
            .filter(|(_, looked)| looked.is_ticked && looked.can_be_added())
            .map(|(at, looked)| {
                let to = self.goes_to_folder(&adding, looked, &usual);

                (looked, to, self.through(&adding, at))
            })
            .map(|(looked, to, through)| Order {
                link: looked.link.clone(),
                folder: to.folder,
                instead: to.instead,
                wanted: (!looked.files.is_empty())
                    .then(|| looked.files.iter().map(|file| file.is_wanted).collect()),
                sign_in: looked.sign_in.clone(),
                is_paused,
                through,
            })
            .collect();

        if orders.is_empty() {
            self.adding = Some(adding);
        } else {
            self.behind.wishes(Wish::Add(orders));
            self.behind.wishes(Wish::ForgetTheLinks);
        }
    }

    pub fn goes_to_folder(&self, adding: &Adding, looked: &Looked, usual: &Path) -> Destination {
        if let Some(folder) = looked.folder.as_ref().or(adding.chosen.as_ref()) {
            return Destination::only(folder.clone());
        }

        let by_kind = match &looked.stand {
            LookedUp::Found(found) if found.files.len() <= 1 => self.prefs.folder_for(&found.name),
            _ => None,
        };

        by_kind.map_or_else(
            || Destination::only(usual.to_owned()),
            |folder| Destination {
                folder: folder.to_owned(),
                instead: Some(usual.to_owned()),
            },
        )
    }

    pub(super) fn puts_away(&mut self) {
        if self.limiting.take().is_some() {
            return;
        }

        if let Some(Signing {
            of: Of::Download(_),
            ..
        }) = self.signing.take()
        {
            return;
        }

        self.adding = None;
        self.behind.wishes(Wish::ForgetTheLinks);
    }

    fn looks_up(&mut self, links: Vec<String>) {
        let Some(adding) = &mut self.adding else {
            return;
        };

        for link in adding.is_about(links) {
            self.behind.wishes(Wish::LookInto(link, None));
        }

        self.looks_who_takes_them();
    }
}

fn ticked_of(ticked: usize, count: usize) -> Ticked {
    if ticked == 0 {
        Ticked::No
    } else if ticked == count {
        Ticked::Yes
    } else {
        Ticked::Partly
    }
}

fn picked_with(picked: &Chosen, at: usize) -> Vec<usize> {
    if picked.holds(at) {
        picked.items().collect()
    } else {
        vec![at]
    }
}
