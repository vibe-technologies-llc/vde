use std::{collections::HashMap, sync::Arc};

use vde_toolkit::{
    Parcel,
    widgets::{Closed, PaneId, Tab, TabId},
};

use super::{Message, Terminals};
use crate::{
    asked::Start,
    pane::Pane,
    shell::{News, Shell},
};

pub struct Moved {
    tab: Tab,
    shells: HashMap<PaneId, Arc<Shell>>,
}

impl Terminals {
    pub fn welcoming(parcel: Parcel) -> Self {
        let arriving = parcel.opened();

        if arriving.is_none() {
            eprintln!("vde-terminal: what arrived is not a tab of a terminal");
        }

        Self {
            arriving,
            ..Self::starting(Start::default())
        }
    }

    pub(super) fn may_move(&self, tab: TabId) -> bool {
        self.tabs.tab(tab).is_some_and(|tab| {
            tab.panes().iter().all(|place| {
                self.panes
                    .get(&place.id)
                    .is_some_and(|pane| pane.shell().is_some())
            })
        })
    }

    pub(super) fn gives_away(&mut self, tab: TabId) -> Option<Moved> {
        if !self.may_move(tab) {
            return None;
        }

        let leaving = self.tabs.tab(tab)?.clone();
        let shells = leaving
            .panes()
            .iter()
            .filter_map(|place| {
                let shell = self.panes.remove(&place.id)?.leaves()?;

                Some((place.id, shell))
            })
            .collect();

        if self.tabs.close(tab) == Closed::OneOfSeveral {
            self.turned_to_another();
        } else {
            self.is_rearranged();
        }

        Some(Moved {
            tab: leaving,
            shells,
        })
    }

    pub(super) fn takes_in(&mut self, moved: Moved, place: usize) {
        let Moved { tab, shells } = moved;
        let id = tab.id;

        let blanks: Vec<TabId> = self
            .tabs
            .open()
            .iter()
            .filter(|tab| !self.has_begun(tab))
            .map(|tab| tab.id)
            .collect();

        self.own.step_back();
        self.tabs.insert(tab, place);
        self.tabs.focus(id);

        for (pane, shell) in shells {
            let has_ended = shell.has_ended();

            shell.tells(self.tell_of(pane));
            shell.wear(self.dress.colours.clone());
            self.panes
                .insert(pane, Pane::arriving(pane, shell, &self.dress));
            self.names_anew(pane);

            if has_ended && let Some(post) = &self.post {
                post.send(Message::News(pane, News::Ended));
            }
        }

        for blank in blanks {
            if let Some(tab) = self.tabs.tab(blank) {
                let gone: Vec<PaneId> = tab.panes().iter().map(|place| place.id).collect();

                self.panes.retain(|id, _| !gone.contains(id));
            }

            self.tabs.close(blank);
        }

        self.turned_to_another();
    }

    fn has_begun(&self, tab: &Tab) -> bool {
        tab.panes().iter().any(|place| {
            self.panes
                .get(&place.id)
                .is_some_and(|pane| !pane.awaits_its_size())
        })
    }
}
