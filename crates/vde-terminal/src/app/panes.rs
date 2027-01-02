use vde_toolkit::{
    Desk, GridSaid, Stroke,
    widgets::{
        Hearing, Landing, Pane as Place, PaneId, Parted, Question, Rect, Side, Split, Tab,
        who_hears,
    },
};
use vde_vt::Pasting;
use vde_words::common;

use super::{Message, Terminals, still_running, title_of};
use crate::{
    asked::Start,
    pane::{Pane, Wanted},
    words,
};

#[derive(Clone, Debug)]
pub enum Paning {
    Split(Side),
    TurnTo(Side),
    Grow(Side),
    Swap(usize),
    EvenOut,
    Share(usize, Option<f32>),
    Fill(PaneId),
    TypeInAll,
    MoveToATab(PaneId),
    Close(PaneId),
    CloseForSure(PaneId),
    Pulled(PaneId, Stroke),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Pulled {
    pane: PaneId,
    landing: Option<Landing>,
}

impl Pulled {
    fn over(self, pane: PaneId, (across, down): (f32, f32)) -> Self {
        const NEAR: f32 = 0.28;

        let (away, side) = [
            (across, Side::Left),
            (1.0 - across, Side::Right),
            (down, Side::Above),
            (1.0 - down, Side::Below),
        ]
        .into_iter()
        .fold((f32::MAX, Side::Left), |nearest, one| {
            if one.0 < nearest.0 { one } else { nearest }
        });

        let landing = if away < NEAR {
            Landing::Beside(pane, side)
        } else {
            Landing::InPlaceOf(pane)
        };

        Self {
            landing: (pane != self.pane).then_some(landing),
            ..self
        }
    }
}

impl Terminals {
    pub fn is_split(&self) -> bool {
        self.tabs.focused().is_split()
    }

    pub fn lands_on(&self, pane: PaneId) -> Option<Landing> {
        self.pulled?.landing.filter(|landing| {
            let (Landing::Beside(over, _) | Landing::InPlaceOf(over)) = landing;

            *over == pane
        })
    }

    pub(super) fn does_with_panes(&mut self, paning: Paning, desk: &mut Desk<Message>) {
        match paning {
            Paning::Split(side) => self.splits_with(side, None, desk),

            Paning::TurnTo(side) => {
                let split = self.tabs.focused().split();
                let beside = laid_out(split).beside(self.tabs.focused().focused(), side);

                if let Some(pane) = beside {
                    self.turns_to_the_pane(pane);
                }
            }

            Paning::Grow(side) => {
                const STEP: f32 = 0.04;

                let pane = self.tabs.focused().focused();

                self.tabs.focused_mut().split_mut().nudge(pane, side, STEP);
            }

            Paning::Swap(away) => {
                let tab = self.tabs.focused_mut();
                let (pane, panes) = (tab.focused(), tab.split().panes());

                if let Some(place) = panes.iter().position(|one| *one == pane) {
                    let other = panes[(place + away) % panes.len()];

                    tab.split_mut().swap(pane, other);
                }
            }

            Paning::EvenOut => self.tabs.focused_mut().split_mut().even_out(),

            Paning::Share(line, share) => {
                const HALF: f32 = 0.5;

                self.tabs
                    .focused_mut()
                    .split_mut()
                    .set_share(line, share.unwrap_or(HALF));
            }

            Paning::Fill(pane) => {
                self.turns_to_the_pane(pane);

                let tab = self.tabs.focused_mut();

                tab.is_filled_by_one = tab.is_split() && !tab.is_filled_by_one;
                self.turned_to_another();
            }

            Paning::TypeInAll => {
                let tab = self.tabs.focused_mut();

                tab.types_in_all = tab.is_split() && !tab.types_in_all;
                tab.is_filled_by_one &= !tab.types_in_all;
            }

            Paning::MoveToATab(pane) => self.moves_to_a_tab(pane),
            Paning::Close(pane) => self.closes_the_pane(pane, desk),
            Paning::CloseForSure(pane) => self.closes_what_ended(pane, desk),
            Paning::Pulled(pane, stroke) => self.is_pulled(pane, stroke),
        }
    }

    pub(super) fn said_in(&mut self, pane: PaneId, said: GridSaid) -> Option<Wanted> {
        match said {
            GridSaid::Key(_) | GridSaid::Written(_) | GridSaid::Pasted(_) => {
                return self.types_where_it_is_heard(pane, said);
            }

            GridSaid::Crossed { across, down } => {
                self.pulled = self.pulled.map(|pulled| pulled.over(pane, (across, down)));
            }

            GridSaid::Entered
            | GridSaid::Pressed { .. }
            | GridSaid::Dropped(_)
            | GridSaid::Brought(_) => self.turns_to_the_pane(pane),

            _ => {}
        }

        self.panes.get_mut(&pane)?.hears(said)
    }

    fn types_where_it_is_heard(&mut self, pane: PaneId, said: GridSaid) -> Option<Wanted> {
        if self
            .panes
            .get(&pane)
            .is_some_and(|pane| pane.lost().is_some())
        {
            return self.panes.get_mut(&pane)?.hears(said);
        }

        let hearing = self.hearing(pane);

        if let GridSaid::Pasted(text) = &said {
            let asks = hearing.iter().find_map(|pane| {
                let shell = self.panes.get(pane)?.shell()?;

                Some(Pasting::of(text, shell.terminal().modes())).filter(Pasting::is_risky)
            });

            if let Some(pasting) = asks {
                return Some(Wanted::AskToPaste(text.clone(), pasting));
            }
        }

        let (last, others) = hearing.split_last()?;

        for pane in others {
            if let Some(pane) = self.panes.get_mut(pane) {
                pane.hears(said.clone());
            }
        }

        self.panes.get_mut(last)?.hears(said)
    }

    pub(super) fn pastes_for_sure(&mut self, pane: PaneId, text: &str) {
        for pane in self.hearing(pane) {
            if let Some(pane) = self.panes.get_mut(&pane) {
                pane.pastes(text);
            }
        }
    }

    fn hearing(&self, pane: PaneId) -> Vec<PaneId> {
        let tab = self.tabs.focused();

        if tab.pane(pane).is_none() {
            return vec![pane];
        }

        let is_labelled = self.focused().is_some_and(Pane::is_labelled);

        if !tab.is_typing_in_all() || is_labelled {
            return vec![tab.focused()];
        }

        let panes: Vec<Hearing> = tab
            .panes()
            .iter()
            .map(|place| {
                let shell = self.panes.get(&place.id).and_then(Pane::shell);

                Hearing {
                    pane: place.id,
                    is_focused: place.id == tab.focused(),
                    hides_input: shell.is_some_and(|shell| shell.hides_what_is_typed()),
                    is_lost: false,
                    has_ended: shell.is_none_or(|shell| shell.has_ended()),
                }
            })
            .collect();

        who_hears(true, false, &panes)
    }

    pub(super) fn turns_to_the_pane(&mut self, pane: PaneId) {
        let tab = self.tabs.focused_mut();

        if tab.focused() != pane && tab.focus(pane) {
            self.turned_to_another();
        }
    }

    pub(super) fn splits_with(
        &mut self,
        side: Side,
        start: Option<Start>,
        desk: &mut Desk<Message>,
    ) {
        const LEAST_COLUMNS: u16 = 20;
        const LEAST_ROWS: u16 = 6;

        let beside = self.tabs.focused().focused();
        let has_room = self
            .focused()
            .and_then(Pane::shell)
            .map(|shell| shell.terminal().size())
            .is_none_or(|size| {
                if side.is_across() {
                    size.columns.get() >= LEAST_COLUMNS
                } else {
                    size.rows.get() >= LEAST_ROWS
                }
            });

        if !has_room {
            desk.say(words::no_room_to_split());
            return;
        }

        let start = start.unwrap_or_else(|| self.like_the_focused());
        let tab = Tab::of(Place::new(title_of(&start)));

        let pane = Pane::starting(tab.focused(), start, &self.dress);

        self.panes.insert(pane.id, pane);
        self.tabs.focused_mut().join(tab, beside, side);
        self.turned_to_another();
    }

    fn moves_to_a_tab(&mut self, pane: PaneId) {
        if let Some(tab) = self.tabs.focused_mut().take_out(pane) {
            self.tabs.open_beside_the_focused(tab);
            self.turned_to_another();
        }
    }

    fn closes_the_pane(&mut self, pane: PaneId, desk: &mut Desk<Message>) {
        let running = self
            .panes
            .get(&pane)
            .and_then(Pane::shell)
            .and_then(|shell| shell.running());
        let Some(running) = running else {
            self.closes_what_ended(pane, desk);
            return;
        };

        desk.ask(
            Question::new(
                words::close_the_pane_asked().to_owned(),
                still_running(&[running]),
                common::close(),
                Message::Panes(Paning::CloseForSure(pane)),
            )
            .or(words::cancel()),
        );
    }

    fn is_pulled(&mut self, pane: PaneId, stroke: Stroke) {
        match stroke {
            Stroke::Over { .. } => {}

            Stroke::Begins { .. } => {
                self.turns_to_the_pane(pane);
                self.pulled = Some(Pulled {
                    pane,
                    landing: None,
                });
            }

            Stroke::Goes { .. } => {
                self.pulled = self.pulled.map(|pulled| Pulled {
                    landing: None,
                    ..pulled
                });
            }

            Stroke::Ends => {
                let tab = self.tabs.focused_mut();

                match self.pulled.take().and_then(|pulled| pulled.landing) {
                    Some(Landing::Beside(other, side)) => tab.move_beside(pane, other, side),
                    Some(Landing::InPlaceOf(other)) => tab.split_mut().swap(pane, other),
                    None => {}
                }
            }
        }
    }
}

pub(super) fn takes_out(tab: &mut Tab, pane: PaneId) -> bool {
    let panes = tab.split().panes();
    let place = panes.iter().position(|one| *one == pane);
    let next = match place {
        Some(0) => panes.get(1),
        Some(place) => panes.get(place - 1),
        None => None,
    };
    let was_focused = tab.focused() == pane;

    if tab.take_out(pane).is_none() {
        return false;
    }

    if let Some(next) = next.filter(|_| was_focused) {
        tab.focus(*next);
    }

    true
}

fn laid_out(split: &Split) -> Parted {
    const WHOLE: f32 = 1000.0;

    split.laid_out(Rect::new(0.0, 0.0, WHOLE, WHOLE), 1.0)
}
