use std::{env, path::PathBuf};

use vde_toolkit::{
    Desk,
    widgets::{Host, Name, PaneId, Side, TabId},
};

use super::{Message, Terminals};
use crate::{
    again::{Refusal, arguments_again, says_something_relative, ssh_on},
    asked::Start,
    elsewhere::{folder_of_a_prompt, host_in, name_of_a_folder, titled},
    pane::Pane,
    view::aside::shortened,
    words,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum There {
    Tab,
    Window,
    Split(Side),
}

const MOST_COMPUTERS: usize = 5;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Computer {
    pub pane: PaneId,
    pub name: String,
}

impl Terminals {
    fn computer_at(&self, pane: PaneId) -> Option<Computer> {
        self.reached_by_ssh(pane)
            .map(|name| Computer { pane, name })
    }

    pub(super) fn computer_of(&self, tab: TabId) -> Option<Computer> {
        let tab = self.tabs.open().iter().find(|open| open.id == tab)?;

        self.computer_at(tab.focused())
    }

    pub(crate) fn computers(&self) -> Vec<Computer> {
        let mut computers: Vec<Computer> = Vec::new();
        let panes = self.tabs.open().iter().flat_map(|tab| {
            let focused = tab.focused();

            [focused].into_iter().chain(
                tab.panes()
                    .iter()
                    .map(|pane| pane.id)
                    .filter(move |pane| *pane != focused),
            )
        });

        for computer in panes.filter_map(|pane| self.computer_at(pane)) {
            if !computers.iter().any(|known| known.name == computer.name) {
                computers.push(computer);
            }
        }

        computers.truncate(MOST_COMPUTERS);
        computers
    }

    pub fn reached_by_ssh(&self, pane: PaneId) -> Option<String> {
        self.panes
            .get(&pane)
            .and_then(Pane::shell)
            .filter(|shell| shell.is_connected_by_ssh())?
            .away()
            .map(|away| away.host.name)
    }

    pub(super) fn names_anew(&mut self, pane: PaneId) {
        let told = self
            .panes
            .get(&pane)
            .and_then(Pane::shell)
            .and_then(|shell| shell.title());

        self.shows_the_title(pane, told.as_deref());
    }

    pub(super) fn shows_the_title(&mut self, pane: PaneId, told: Option<&str>) {
        let shell = self.panes.get(&pane).and_then(Pane::shell);

        if shell.is_some_and(|shell| shell.transfer().is_some()) {
            return;
        }

        let program = shell.map(|shell| shell.program.clone()).unwrap_or_default();
        let is_a_command = shell.is_some_and(|shell| shell.is_a_command);
        let reached = || {
            let name = shell?.reaches.as_ref()?.reaches.as_deref()?;

            Host::of(name, name)
        };
        let host = shell
            .and_then(|shell| shell.away())
            .map(|away| away.host)
            .or_else(reached);

        let is_a_command = is_a_command && shell.is_some_and(|shell| shell.reaches.is_none());
        let title = match told {
            Some(title) if !title.trim().is_empty() => title,
            Some(_) => &program,
            None if host.is_some() => "",
            None if is_a_command => &program,
            None => words::terminal(),
        };
        let (title, mut name) = titled(title, &program, host.as_ref());

        if let Some(prompt) = folder_of_a_prompt(told.unwrap_or_default()) {
            name = match &host {
                None => name_of_a_folder(prompt),

                Some(host) => Name {
                    what: host.name.clone(),
                    folder: None,
                    whole: title.clone(),
                },
            };
        } else if told.is_none() && host.is_none() && !is_a_command {
            let folder = self.panes.get(&pane).and_then(Pane::folder);

            if let Some(folder) = folder {
                let home = env::var_os("HOME").map(PathBuf::from);

                name = name_of_a_folder(&shortened(folder, home.as_deref()));
            }
        }

        if let Some(place) = self.tabs.pane_mut(pane) {
            place.title = title;
            place.name = name;
        }
    }

    pub(super) fn has_lost_its_program(&mut self, pane: PaneId, desk: &mut Desk<Message>) {
        match self
            .panes
            .get_mut(&pane)
            .filter(|pane| pane.lost().is_some())
        {
            Some(lost) => {
                lost.is_touched();
                self.names_anew(pane);
                self.tells_what_was_not_carried(pane, desk);
            }

            None => {
                self.tells_what_was_carried(pane, desk);
                self.closes_what_ended(pane, desk);
            }
        }
    }

    pub(super) fn connects_again(&mut self, pane: PaneId) {
        let tell = self.tell_of(pane);

        if let Some(lost) = self.panes.get_mut(&pane) {
            lost.connects_again(&self.dress, &self.own.now().terminal, tell);
            self.names_anew(pane);
            self.shows_that_it_carries(pane);
            self.turned_to_another();
        }
    }

    pub(super) fn start_there(&self) -> Result<Start, Refusal> {
        self.start_there_from(self.tabs.focused().focused())
    }

    pub(super) fn start_there_from(&self, pane: PaneId) -> Result<Start, Refusal> {
        let shell = self
            .panes
            .get(&pane)
            .and_then(Pane::shell)
            .ok_or(Refusal::NoConnection)?;
        let process = shell
            .leading_elsewhere()
            .filter(|process| process.name == "ssh")
            .ok_or(Refusal::NoConnection)?;
        let started = process.arguments().ok_or(Refusal::NoConnection)?;
        let ssh = ssh_on(&self.path).ok_or(Refusal::SshMissing)?;

        if !process.runs(&ssh) {
            return Err(Refusal::AnotherSsh);
        }

        let again = arguments_again(&started)?;
        let folder = process.folder();

        if folder.is_none() && says_something_relative(&again) {
            return Err(Refusal::FolderGone);
        }

        let name = host_in(&process.name, &started).ok_or(Refusal::NoConnection)?;

        Ok(Start {
            folder,
            command: [ssh.into_os_string()].into_iter().chain(again).collect(),
            reaches: Some(name.name),
            ..Start::default()
        })
    }

    pub(super) fn goes_there(&mut self, there: There, desk: &mut Desk<Message>) {
        let start = self.start_there().unwrap_or_else(|refusal| {
            let name = self.reached_by_ssh(self.tabs.focused().focused());

            self.opens_here_instead(&refusal, name, desk)
        });

        self.opens_there(there, start, desk);
    }

    pub(super) fn goes_to(&mut self, computer: Computer, there: There, desk: &mut Desk<Message>) {
        let start = self
            .start_there_from(computer.pane)
            .and_then(|start| {
                if start.reaches.as_ref() == Some(&computer.name) {
                    Ok(start)
                } else {
                    Err(Refusal::NoConnection)
                }
            })
            .unwrap_or_else(|refusal| self.opens_here_instead(&refusal, Some(computer.name), desk));

        self.opens_there(there, start, desk);
    }

    fn opens_here_instead(
        &self,
        refusal: &Refusal,
        name: Option<String>,
        desk: &mut Desk<Message>,
    ) -> Start {
        if let Some(name) = name {
            eprintln!("vde-terminal: not connected again: {refusal}");
            desk.say(words::opened_here(name));
        }

        self.like_the_focused()
    }

    fn opens_there(&mut self, there: There, start: Start, desk: &mut Desk<Message>) {
        match there {
            There::Tab => self.opens_a_tab(start),
            There::Split(side) => self.splits_with(side, Some(start), desk),

            There::Window => {
                if let Some(door) = desk.door() {
                    door.opens(start.said(), None);
                }
            }
        }
    }
}
