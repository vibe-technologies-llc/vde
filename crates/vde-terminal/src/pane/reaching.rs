use std::{ops::RangeInclusive, sync::Arc};

use vde_core::{Held, Key, KeyEvent, Modifiers, Stroke};
use vde_toolkit::{GridAt, wayland::PointerButton, widgets::PaneId};
use vde_vt::{Found, LinkSeen, NamedPointer, Point, Terminal};

use super::{Pane, Wanted, point_in};
use crate::{
    labels::{Labelled, Labels},
    shell::Shell,
    things::{self, Opens, Sought, Thing},
};

#[derive(Default)]
pub(super) struct Reaching {
    at: Option<GridAt>,
    was_at: Option<GridAt>,
    found: Option<Found>,
    thing: Option<Thing>,
    is_ready_to_open: bool,
    labels: Option<Labels<Thing>>,
    labelled: Option<LinkSeen>,
}

#[derive(Clone)]
pub struct Offered {
    pub thing: Option<Thing>,
    pub has_a_selection: bool,
    pub pane: PaneId,
    shell: Option<Arc<Shell>>,
    at: Option<GridAt>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Output {
    Last,
    At(u64),
}

impl Reaching {
    fn forgets_what_is_under(&mut self) -> bool {
        self.found = None;
        self.thing.take().is_some()
    }
}

impl Offered {
    pub fn is_connected_by_ssh(&self) -> bool {
        self.shell
            .as_ref()
            .is_some_and(|shell| shell.is_connected_by_ssh())
    }

    pub fn path_there(&self) -> Option<String> {
        let terminal = self.shell.as_ref()?.terminal();
        let at = point_in(&terminal, self.at?);

        terminal
            .paths_at(at.line, at.column)
            .into_iter()
            .next()
            .map(|seen| seen.path)
    }

    pub fn output(&self) -> Option<Output> {
        let terminal = self.shell.as_ref()?.terminal();

        match self.at {
            Some(at) => {
                let line = point_in(&terminal, at).line;

                terminal.output_at(line).map(|_| Output::At(line))
            }

            None => terminal.line_of_the_last_output().map(|_| Output::Last),
        }
    }
}

impl Pane {
    pub(super) fn points(&mut self, shell: &Shell, at: Option<GridAt>) -> Option<Wanted> {
        self.reaching.at = at;
        self.reaching.was_at = at.or(self.reaching.was_at);

        let Some(at) = at else {
            self.is_touched |= self.reaching.forgets_what_is_under();
            return None;
        };

        self.is_ready_to_open(at.held.has(Modifiers::CONTROL));

        let terminal = shell.terminal();
        let found = found_at(&terminal, point_in(&terminal, at));

        drop(terminal);

        if found == self.reaching.found {
            return None;
        }

        self.is_touched |= self.reaching.forgets_what_is_under();
        self.reaching.found.clone_from(&found);

        found.map(|found| Wanted::Seek(things::Wanted::Under(found)))
    }

    fn is_ready_to_open(&mut self, is_ready: bool) {
        let was = std::mem::replace(&mut self.reaching.is_ready_to_open, is_ready);

        self.is_touched |= was != is_ready && self.reaching.thing.is_some();
    }

    pub(super) fn heeds_control(&mut self, event: &KeyEvent) {
        if matches!(event.key, Key::Held(Held::LeftControl | Held::RightControl)) {
            self.is_ready_to_open(event.stroke != Stroke::Release);
        }
    }

    pub(super) fn forgets_what_moved(&mut self, terminal: &Terminal) {
        let Some(at) = self.reaching.at.filter(|_| self.reaching.thing.is_some()) else {
            return;
        };

        if found_at(terminal, point_in(terminal, at)) != self.reaching.found {
            self.reaching.forgets_what_is_under();
        }
    }

    pub(super) fn opened_by_a_press(
        &self,
        terminal: &Terminal,
        at: GridAt,
        button: PointerButton,
    ) -> Option<Wanted> {
        if button != PointerButton::Left || !at.held.has(Modifiers::CONTROL) {
            return None;
        }

        let point = point_in(terminal, at);
        let thing = self.reaching.thing.as_ref().filter(|thing| {
            thing
                .link
                .on
                .iter()
                .any(|(line, columns)| *line == point.line && columns.contains(&point.column))
        })?;

        Some(Wanted::Open(thing.clone()))
    }

    fn is_heeding_links(&self) -> bool {
        self.reaching.is_ready_to_open || !self.is_told_of_the_mouse
    }

    pub(super) fn link_shown(&self) -> Option<&LinkSeen> {
        self.reaching.labelled.as_ref().or_else(|| {
            self.reaching
                .thing
                .as_ref()
                .filter(|_| self.is_heeding_links())
                .map(|thing| &thing.link)
        })
    }

    pub(super) fn pointer_over_a_link(&self) -> Option<NamedPointer> {
        self.thing_to_open().map(|_| NamedPointer::Pointer)
    }

    fn thing_to_open(&self) -> Option<&Thing> {
        self.reaching
            .thing
            .as_ref()
            .filter(|_| self.reaching.is_ready_to_open)
    }

    pub fn address_to_open(&self) -> Option<(&str, GridAt)> {
        let thing = self
            .thing_to_open()
            .filter(|thing| !matches!(thing.opens, Opens::Path(_)))?;

        Some((&thing.link.address, self.reaching.at?))
    }

    pub(super) fn lines_under_its_menu(&self) -> impl Fn() -> Option<RangeInclusive<u64>> + use<> {
        let shell = self.shell().cloned();
        let at = self.reaching.was_at;

        move || {
            let terminal = shell.as_ref()?.terminal();
            let line = point_in(&terminal, at?).line;

            terminal.command_with_its_output_at(line)
        }
    }

    pub fn first_and_last_label(&self) -> Option<(String, String)> {
        let (first, last) = self.reaching.labels.as_ref()?.first_and_last()?;

        Some((first.to_uppercase(), last.to_uppercase()))
    }

    pub fn offered(&self) -> Offered {
        Offered {
            thing: self.reaching.thing.clone(),
            has_a_selection: self.has_a_selection,
            pane: self.id,
            shell: self.shell().cloned(),
            at: self.reaching.at,
        }
    }

    pub fn takes_what_was_sought(&mut self, sought: Sought) {
        match sought {
            Sought::Under { found, thing } => {
                if self.reaching.found.as_ref() == Some(&found) {
                    self.is_touched |= thing.is_some();
                    self.reaching.thing = thing;
                }
            }

            Sought::Everything(things) => {
                self.reaching.labelled = Some(LinkSeen {
                    address: String::new(),
                    on: things
                        .iter()
                        .flat_map(|thing| thing.link.on.iter().cloned())
                        .collect(),
                });
                self.reaching.labels = Some(Labels::on(things));
                self.shows_the_labels();
            }
        }
    }

    pub fn everything_on_screen(&self) -> Option<Wanted> {
        let found = self.shell()?.terminal().everything_found();

        Some(Wanted::Seek(things::Wanted::Everything(found)))
    }

    pub const fn is_labelled(&self) -> bool {
        self.reaching.labels.is_some()
    }

    pub(super) fn types_a_label(&mut self, event: &KeyEvent) -> Option<Wanted> {
        let labelled = self.reaching.labels.as_mut()?.typed(event);

        match labelled {
            Labelled::Nothing => {
                self.shows_the_labels();
                None
            }

            Labelled::Left => {
                self.leaves_the_labels();
                None
            }

            Labelled::Chosen {
                thing,
                is_to_be_copied,
            } => {
                self.leaves_the_labels();

                Some(if is_to_be_copied {
                    Wanted::Copy(thing.copied())
                } else {
                    Wanted::Open(thing)
                })
            }
        }
    }

    pub fn leaves_the_labels(&mut self) {
        if self.reaching.labels.take().is_some() {
            self.reaching.labelled = None;
            self.shows_the_labels();
        }
    }

    fn shows_the_labels(&mut self) {
        let shown = self
            .reaching
            .labels
            .as_ref()
            .map(|labels| {
                labels.shown(|thing| {
                    thing
                        .link
                        .on
                        .first()
                        .map(|(line, columns)| (*line, columns.start))
                })
            })
            .unwrap_or_default();

        self.screen.wears_labels(shown);
        self.is_touched = true;
    }

    pub fn goes_to_a_prompt(&mut self, is_older: bool) {
        if let Some(shell) = self.shell() {
            shell.terminal().go_to_a_prompt(is_older);
            self.is_touched = true;
        }
    }

    pub fn goes_to_the_line(&mut self, line: u64) {
        if let Some(shell) = self.shell() {
            shell.terminal().go_to_the_line(line);
            self.is_touched = true;
        }
    }

    pub fn text_of_the(&self, output: Output) -> Option<String> {
        let terminal = self.shell()?.terminal();

        match output {
            Output::Last => terminal.text_of_the_last_output(),
            Output::At(line) => terminal.text_of_the_output_at(line),
        }
    }

    pub fn selects_the(&mut self, output: Output) {
        if let Some(shell) = self.shell() {
            let mut terminal = shell.terminal();

            match output {
                Output::Last => terminal.select_the_last_output(),
                Output::At(line) => terminal.select_the_output_at(line),
            };

            drop(terminal);
            self.is_touched = true;
        }
    }
}

fn found_at(terminal: &Terminal, at: Point) -> Option<Found> {
    if let Some(link) = terminal.link_at(at.line, at.column) {
        return Some(Found::Address(link));
    }

    let paths = terminal.paths_at(at.line, at.column);

    (!paths.is_empty()).then_some(Found::Path(paths))
}
