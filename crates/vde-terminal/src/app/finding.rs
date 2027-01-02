use std::sync::Arc;

use vde_core::{Chord, Key, Modifiers};
use vde_toolkit::{
    Command,
    widgets::{Icon, PaneId},
};
use vde_vt::SearchOptions;

use super::{Message, Terminals};
use crate::{
    searching::{Found, Request, Searcher},
    words,
};

#[derive(Clone, Debug)]
pub enum Find {
    Open,
    Close,
    Sought(String),
    MatchCase(bool),
    WholeWords(bool),
    Pattern(bool),
    Next,
    Previous,
    Found(u64, Found),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Awaits {
    #[default]
    Nothing,
    Matches,
    Renewal,
}

#[derive(Default)]
pub struct Finding {
    pub sought: String,
    pub options: SearchOptions,
    pub number: u64,
    pub found: Option<Found>,
    pub has_the_keys: bool,
    pane: Option<PaneId>,
    asked: u64,
    awaits: Awaits,
    is_behind: bool,
    steps: i32,
    searcher: Option<Searcher>,
}

impl Finding {
    pub fn is_in(&self, pane: PaneId) -> bool {
        self.pane == Some(pane)
    }
}

impl Terminals {
    pub(super) fn finds(&mut self, find: Find) {
        match find {
            Find::Open => self.opens_the_search(),

            Find::Close => self.leaves_the_search(),

            Find::Sought(sought) => {
                self.finding.sought = sought;
                self.finding.has_the_keys = true;
                self.searches(false);
            }

            Find::MatchCase(is_on) => {
                self.finding.options.minds_case = is_on;
                self.searches(false);
            }

            Find::WholeWords(is_on) => {
                self.finding.options.whole_words = is_on;
                self.searches(false);
            }

            Find::Pattern(is_on) => {
                self.finding.options.is_regex = is_on;
                self.searches(false);
            }

            Find::Next => self.steps_to_a_match(1),
            Find::Previous => self.steps_to_a_match(-1),
            Find::Found(number, found) => self.takes_what_was_found(number, found),
        }

        self.tells_the_focus();
    }

    fn opens_the_search(&mut self) {
        const LONGEST_TAKEN: usize = 200;

        if self.own.is_in_front() {
            return;
        }

        let Some(pane) = self.focused_mut() else {
            return;
        };

        pane.leaves_the_labels();

        let id = pane.id;
        let taken = pane
            .selected()
            .filter(|text| !text.is_empty() && text.len() <= LONGEST_TAKEN)
            .filter(|text| !text.contains('\n'));

        if let Some(taken) = taken {
            self.finding.sought = taken;
        }

        self.finding.number += 1;
        self.finding.pane = Some(id);
        self.finding.has_the_keys = true;
        self.searches(false);
    }

    pub(super) fn leaves_the_search(&mut self) {
        let Some(pane) = self.finding.pane.take() else {
            return;
        };

        if let Some(searcher) = &self.finding.searcher {
            searcher.stop();
        }

        self.finding.has_the_keys = false;
        self.finding.found = None;
        self.finding.awaits = Awaits::Nothing;
        self.finding.is_behind = false;
        self.finding.steps = 0;

        if let Some(pane) = self.panes.get_mut(&pane) {
            pane.marks_no_matches();
        }
    }

    pub(super) fn searches_where_one_is(&mut self) {
        let focused = self.tabs.focused().focused();

        if self.finding.pane.is_some_and(|pane| pane != focused) {
            self.leaves_the_search();
            self.finding.pane = Some(focused);
            self.searches(false);
        }
    }

    pub(super) fn searches_what_is_new(&mut self, pane: PaneId) {
        if !self.finding.is_in(pane) || self.finding.sought.is_empty() {
            return;
        }

        if self.finding.awaits == Awaits::Nothing {
            self.searches(true);
        } else {
            self.finding.is_behind = true;
        }
    }

    fn searches(&mut self, is_renewed: bool) {
        let Some(pane) = self.finding.pane.and_then(|pane| self.panes.get_mut(&pane)) else {
            return;
        };
        let Some(shell) = pane.shell().cloned() else {
            return;
        };

        pane.keeps_clear_of_the_find_row(true);

        if !is_renewed {
            self.finding.found = None;
            self.finding.steps = 0;
        }

        self.finding.is_behind = false;

        if self.finding.sought.is_empty() {
            if let Some(searcher) = &self.finding.searcher {
                searcher.stop();
            }

            self.finding.awaits = Awaits::Nothing;
            pane.marks_no_matches();
            return;
        }

        if self.finding.searcher.is_none() {
            let Some(post) = self.post.clone() else {
                return;
            };

            self.finding.searcher = Some(Searcher::started(move |number, found| {
                post.send(Message::Find(Find::Found(number, found)));
            }));
        }

        self.finding.asked += 1;
        self.finding.awaits = if is_renewed {
            Awaits::Renewal
        } else {
            Awaits::Matches
        };

        if let Some(searcher) = &self.finding.searcher {
            searcher.ask(Request {
                number: self.finding.asked,
                shell: Arc::clone(&shell),
                sought: self.finding.sought.clone(),
                options: self.finding.options,
                is_renewed,
            });
        }
    }

    fn steps_to_a_match(&mut self, step: i32) {
        if self.finding.awaits == Awaits::Matches {
            self.finding.steps += step;
            return;
        }

        if matches!(self.finding.found, Some(Found::Matches { .. }))
            && let Some(pane) = self.finding.pane.and_then(|pane| self.panes.get_mut(&pane))
        {
            self.finding.found = pane.steps_over_matches(step);
        }
    }

    fn takes_what_was_found(&mut self, number: u64, found: Found) {
        if number != self.finding.asked || self.finding.awaits == Awaits::Nothing {
            return;
        }

        self.finding.awaits = Awaits::Nothing;
        self.finding.found = Some(found);

        let steps = std::mem::take(&mut self.finding.steps);

        if let Some(pane) = self.finding.pane.and_then(|pane| self.panes.get_mut(&pane)) {
            pane.is_touched();
        }

        if steps != 0 {
            self.steps_to_a_match(steps);
        }

        if self.finding.is_behind {
            self.searches(true);
        }
    }

    pub(super) fn commands_to_find(&self) -> Vec<Command<Message>> {
        let held = Modifiers::CONTROL | Modifiers::SHIFT;
        let mut commands = vec![
            Command::new(Icon::Search, words::find(), Message::Find(Find::Open))
                .on(Chord::new(held, Key::Letter('f'))),
        ];

        if self.finding.pane.is_some() && !self.own.is_in_front() {
            commands.extend([
                Command::new(Icon::Below, words::find_next(), Message::Find(Find::Next))
                    .on(Chord::new(Modifiers::NONE, Key::Function(3))),
                Command::new(
                    Icon::Above,
                    words::find_previous(),
                    Message::Find(Find::Previous),
                )
                .on(Chord::new(Modifiers::SHIFT, Key::Function(3))),
                Command::new(
                    Icon::Close,
                    words::close_the_search(),
                    Message::Find(Find::Close),
                )
                .on(Chord::new(Modifiers::NONE, Key::Escape)),
            ]);
        }

        commands
    }
}
