use std::{path::PathBuf, sync::Arc};

use vde_toolkit::{
    Desk,
    widgets::{Pane as Place, PaneId, Side, Split, SplitShape, Tab, Tabs},
};

use super::{Message, Terminals};
use crate::{
    asked::Start,
    early::ThoseEarly,
    keeper::{Keeper, Lain, WindowKey},
    kept::{self, KeptTab, KeptWindow},
    pane::Pane,
    words,
};

pub const AGAIN: &str = "again ";

const KEPT: &str = "kept ";

pub(super) struct Keeping {
    keeper: Arc<Keeper>,
    key: WindowKey,
    others: Vec<KeptWindow>,
}

impl Terminals {
    pub fn asked(said: &str, keeper: Option<&Arc<Keeper>>, mut early: ThoseEarly) -> Self {
        let starting = || Self::starting(Start::heard(said));
        let Some(keeper) = keeper else {
            return starting().with(early.fresh.take());
        };

        let mut windows = if let Some(text) = said.strip_prefix(KEPT) {
            kept::understood(text).unwrap_or_default()
        } else if said.starts_with(AGAIN) {
            keeper.takes_what_waits()
        } else {
            Vec::new()
        }
        .into_iter();

        match windows.next() {
            Some(window) => starting().kept_by(Some(keeper)).bringing_back(
                window,
                windows.collect(),
                &mut early,
            ),
            None => starting().kept_by(Some(keeper)).with(early.fresh.take()),
        }
    }

    pub fn kept_by(self, keeper: Option<&Arc<Keeper>>) -> Self {
        Self {
            keeping: keeper.map(|keeper| Keeping {
                keeper: Arc::clone(keeper),
                key: keeper.opens(),
                others: Vec::new(),
            }),
            ..self
        }
    }

    fn bringing_back(
        mut self,
        window: KeptWindow,
        others: Vec<KeptWindow>,
        early: &mut ThoseEarly,
    ) -> Self {
        let mut panes = Vec::new();

        if let Some(keeping) = &self.keeping {
            early.starts_what_is_missing(keeping.keeper.seen_at_once(&window));
        }

        let mut tabs: Option<Tabs> = None;

        for tab in window.tabs {
            let Some(tab) = self.brought_back(tab, &mut panes, early) else {
                continue;
            };

            match &mut tabs {
                Some(tabs) => tabs.insert(tab, usize::MAX),
                None => tabs = Some(Tabs::with(tab)),
            }
        }

        if let Some(mut tabs) = tabs {
            tabs.focus_at(window.focused);
            self.tabs = tabs;
            self.panes = panes.into_iter().map(|pane| (pane.id, pane)).collect();
        }

        if let Some(keeping) = &mut self.keeping {
            keeping.others = others;
        }

        self
    }

    fn brought_back(
        &mut self,
        kept: KeptTab,
        panes: &mut Vec<Pane>,
        early: &mut ThoseEarly,
    ) -> Option<Tab> {
        let keeper = Arc::clone(&self.keeping.as_ref()?.keeper);
        let mut places = Vec::new();

        let split = Split::from_shape(kept.split, &mut |leaf| {
            let place = Place::new(words::terminal().to_owned());
            let id = place.id;

            let start = Start {
                folder: leaf.folder.filter(|folder| folder.is_dir()),
                ..Start::default()
            };
            let written = keeper.brings_back(id, leaf.number);

            let pane = match early.of_kept.remove(&leaf.number) {
                Some(early) => {
                    let pane = Pane::arriving(id, Arc::clone(&early.shell), &self.dress);

                    self.early.push((id, early));
                    pane
                }

                None => Pane::restored(id, start, &self.dress, written),
            };

            panes.push(pane.had(leaf.fit));
            places.push(place);
            Some(id)
        })?;

        let focused = places.get(kept.focused).map(|place| place.id);
        let mut places = places.into_iter().map(Tab::of);

        let mut tab = places.next()?;

        for place in places {
            tab.join(place, split.first(), Side::Right);
        }

        *tab.split_mut() = split;
        tab.focus(focused.unwrap_or(tab.split().first()));
        tab.is_filled_by_one = kept.is_filled && tab.is_split();

        if let Some(name) = kept.name {
            tab.rename(&name);
        }

        Some(tab)
    }

    pub(super) fn opens_the_other_windows(&mut self, desk: &Desk<Message>) {
        let Some((keeping, door)) = self.keeping.as_mut().zip(desk.door()) else {
            return;
        };

        for window in keeping.others.drain(..) {
            door.opens(format!("{KEPT}{}", kept::written(&[window])), None);
        }
    }

    pub(super) fn has_written(&self) {
        if let Some(keeping) = &self.keeping {
            keeping.keeper.asks_for_a_save();
        }
    }

    pub(super) fn is_rearranged(&self) {
        if let Some(keeping) = &self.keeping {
            let arranged = self.arranged(&keeping.keeper);

            keeping.keeper.arranges(keeping.key, arranged);
        }
    }

    pub(super) fn keeps_or_not(&self) {
        if let Some(keeping) = &self.keeping {
            keeping.keeper.is_wanted(self.own.now().terminal.restores);
        }
    }

    pub(super) fn is_left_for_later(&self) {
        self.is_rearranged();

        if let Some(keeping) = &self.keeping {
            keeping.keeper.closes(keeping.key);
        }
    }

    pub(super) fn is_done_with(&self) {
        self.is_rearranged();

        if let Some(keeping) = &self.keeping {
            keeping.keeper.saves();
        }
    }

    fn arranged(&self, keeper: &Keeper) -> KeptWindow<Lain> {
        let focused = self.tabs.focused().id;
        let mut window = KeptWindow::default();

        for tab in self.tabs.open() {
            let Some(split) = self.lain(&tab.split().shape(&mut |pane| pane), keeper) else {
                continue;
            };
            let kept = tab.split().panes().into_iter();

            let focused_pane = kept
                .filter(|pane| self.is_kept(*pane))
                .position(|pane| pane == tab.focused());

            if tab.id == focused {
                window.focused = window.tabs.len();
            }

            window.tabs.push(KeptTab {
                name: tab.given_name().map(str::to_owned),
                focused: focused_pane.unwrap_or(0),
                is_filled: tab.is_filled_by_one,
                split,
            });
        }

        window
    }

    fn lain(&self, shape: &SplitShape<PaneId>, keeper: &Keeper) -> Option<SplitShape<Lain>> {
        match shape {
            SplitShape::One(pane) => self.is_kept(*pane).then(|| {
                let pane = &self.panes[pane];
                let folder: Option<PathBuf> = pane.awaits().and_then(|start| start.folder.clone());

                SplitShape::One(Lain {
                    number: keeper.number_of(pane.id),
                    shell: pane.shell().map(Arc::downgrade).unwrap_or_default(),
                    folder,
                    fit: pane.fit(),
                })
            }),

            SplitShape::Two {
                is_across,
                share,
                both,
            } => {
                let [first, second] = both.each_ref().map(|part| self.lain(part, keeper));

                match (first, second) {
                    (Some(first), Some(second)) => Some(SplitShape::Two {
                        is_across: *is_across,
                        share: *share,
                        both: Box::new([first, second]),
                    }),
                    (first, second) => first.or(second),
                }
            }
        }
    }

    fn is_kept(&self, pane: PaneId) -> bool {
        self.panes.get(&pane).is_some_and(|pane| {
            pane.awaits().is_some_and(|start| start.command.is_empty())
                || pane.shell().is_some_and(|shell| !shell.is_a_command)
        })
    }
}
