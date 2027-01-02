use std::{path::PathBuf, thread};

use vde_programs::own_folder;
use vde_toolkit::{
    Desk, GridSaid,
    widgets::{Mark, Pane as Place, PaneId, Question, Tab},
};
use vde_vt::{Progress, laid_bare};
use vde_work::{Asked, Choosing, Wanted};

use super::{Message, Terminals, title_of};
use crate::{
    again::Refusal,
    pane::Pane,
    remote::Connection,
    transfer::{Transfer, What, free_place, joined, name_in, percent_in, told},
    words,
};

#[derive(Clone, Debug)]
pub enum Carry {
    ChooseFiles,
    Chosen(PaneId, Vec<PathBuf>),
    Begin(Box<Transfer>),
    Fetch(PaneId, String),
    FoundNoPlace(String),
}

impl Terminals {
    pub(super) fn carries(&mut self, carry: Carry, desk: &mut Desk<Message>) {
        match carry {
            Carry::ChooseFiles => self.chooses_what_to_send(desk),
            Carry::Chosen(pane, files) => self.asks_to_send(pane, files, desk),
            Carry::Begin(transfer) => self.begins_to_carry(*transfer, desk),
            Carry::Fetch(pane, path) => self.finds_a_place_for(pane, &path, desk),

            Carry::FoundNoPlace(path) => desk.say(words::not_downloaded(name_in(&path))),
        }
    }

    pub(super) fn connection_of(&self, pane: PaneId) -> Result<Connection, Refusal> {
        let ssh = self.start_there_from(pane)?;

        Connection::made_by(&ssh).ok_or(Refusal::NoConnection)
    }

    fn chooses_what_to_send(&self, desk: &mut Desk<Message>) {
        let pane = self.tabs.focused().focused();

        if self.own.is_in_front() {
            return;
        }

        match self.connection_of(pane) {
            Err(refusal) => desk.say(told_of_the_refusal(&refusal)),

            Ok(_) => {
                let post = desk.post();
                let choosing = Choosing {
                    title: words::choose_what_to_send().to_owned(),
                    accept: Some(words::send().to_owned()),
                    wanted: Wanted::Files { several: true },
                    parent: post.name_of_the_window(),
                    ..Choosing::default()
                };

                thread::spawn(move || {
                    let chosen = choosing.put(&Asked::default()).ok().flatten();

                    if let Some(chosen) = chosen {
                        post.send(Message::Carry(Carry::Chosen(pane, chosen.paths)));
                    }
                });
            }
        }
    }

    pub(super) fn asks_to_send(
        &mut self,
        pane: PaneId,
        files: Vec<PathBuf>,
        desk: &mut Desk<Message>,
    ) {
        if files.is_empty() {
            return;
        }

        let connection = match self.connection_of(pane) {
            Err(refusal) => {
                desk.say(told_of_the_refusal(&refusal));
                return;
            }

            Ok(connection) => connection,
        };
        let to = self.folder_there(pane);
        let about = to.as_deref().map_or_else(
            || words::goes_into_the_home_folder().to_owned(),
            |folder| words::goes_into(laid_bare(folder)),
        );
        let names: Vec<String> = files
            .iter()
            .map(|file| name_in(&file.to_string_lossy()))
            .collect();
        let asked = words::send_asked(connection.address.as_str(), told(&files));

        let transfer = Transfer {
            connection,
            what: What::Send { files, to },
        };

        desk.ask(
            Question::new(
                asked,
                about,
                words::send(),
                Message::Carry(Carry::Begin(Box::new(transfer))),
            )
            .or(words::cancel())
            .showing(names.into_iter()),
        );
    }

    fn folder_there(&self, pane: PaneId) -> Option<String> {
        self.panes.get(&pane)?.shell()?.folder_there()
    }

    fn finds_a_place_for(&self, pane: PaneId, path: &str, desk: &mut Desk<Message>) {
        let connection = match self.connection_of(pane) {
            Err(refusal) => {
                desk.say(told_of_the_refusal(&refusal));
                return;
            }

            Ok(connection) => connection,
        };
        let path = joined(self.folder_there(pane).as_deref(), path);
        let taken: Vec<PathBuf> = self
            .panes
            .values()
            .filter_map(|pane| match &pane.shell()?.transfer()?.what {
                What::Fetch { into, .. } => Some(into.clone()),
                What::Send { .. } => None,
            })
            .collect();
        let post = desk.post();

        thread::spawn(move || {
            let into = own_folder("XDG_DOWNLOAD_DIR", "Downloads")
                .and_then(|folder| free_place(&folder, &path, &taken));

            let carry = match into {
                Some(into) => Carry::Begin(Box::new(Transfer {
                    connection,
                    what: What::Fetch { path, into },
                })),
                None => Carry::FoundNoPlace(path),
            };

            post.send(Message::Carry(carry));
        });
    }

    fn begins_to_carry(&mut self, transfer: Transfer, desk: &mut Desk<Message>) {
        let fit = self.focused().and_then(Pane::fit);
        let start = transfer.start();
        let tab = Tab::of(Place::new(title_of(&start)));

        let pane = Pane::starting(tab.focused(), start, &self.dress);
        let id = pane.id;

        self.panes.insert(id, pane);
        self.tabs.insert(tab, self.tabs.focused_place() + 1);
        self.is_as_far_as(id, Progress::Going);

        if let Some(fit) = fit {
            self.handle(Message::Grid(id, GridSaid::Fits(fit)), desk);
        }
    }

    pub(super) fn follows_what_is_carried(&mut self, pane: PaneId) {
        let Some(shell) = self.panes.get(&pane).and_then(Pane::shell).cloned() else {
            return;
        };
        let Some(transfer) = shell.transfer() else {
            return;
        };

        let is_shown = self.tabs.focused().pane(pane).is_some();
        let line = shell.last_line();

        if !is_shown {
            shell.is_looked_at();
        }

        if let Some(percent) = percent_in(&line) {
            let progress = if transfer.counts_one_thing() {
                Progress::Percent(percent)
            } else {
                Progress::Going
            };

            self.is_as_far_as(pane, progress);
        } else if !is_shown && asks_something(&line) {
            self.shows_the_pane(pane);
        }
    }

    pub(super) fn tells_what_was_carried(&self, pane: PaneId, desk: &mut Desk<Message>) {
        if let Some(transfer) = self.transfer_in(pane) {
            desk.say(transfer.done());
        }
    }

    pub(super) fn tells_what_was_not_carried(&mut self, pane: PaneId, desk: &mut Desk<Message>) {
        let Some(transfer) = self.transfer_in(pane) else {
            return;
        };

        if !self.is_in_sight(pane) {
            desk.say(transfer.failed());
        }

        self.is_as_far_as(pane, Progress::None);
        self.marks(pane, Mark::Failed);
    }

    pub(super) fn shows_that_it_carries(&mut self, pane: PaneId) {
        if self.transfer_in(pane).is_some() {
            self.is_as_far_as(pane, Progress::Going);
        }
    }

    fn transfer_in(&self, pane: PaneId) -> Option<&Transfer> {
        self.panes.get(&pane)?.shell()?.transfer()
    }
}

fn asks_something(line: &str) -> bool {
    line.trim_end().ends_with([':', '?'])
}

fn told_of_the_refusal(refusal: &Refusal) -> String {
    eprintln!("vde-terminal: no files go over this connection: {refusal}");

    match refusal {
        Refusal::NoConnection => words::not_on_another_computer().to_owned(),
        Refusal::OptionUnknown { option } => words::connection_not_repeated(option.as_str()),
        _ => words::not_over_this_connection().to_owned(),
    }
}
