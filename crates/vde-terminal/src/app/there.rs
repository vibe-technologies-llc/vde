use vde_toolkit::{
    Desk,
    widgets::{Host, PaneId, Side},
};

use super::{Message, Terminals};
use crate::{
    again::{Refusal, arguments_again, says_something_relative, ssh_on},
    asked::Start,
    elsewhere::{host_in, titled},
    pane::Pane,
    words,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum There {
    Tab,
    Window,
    Split(Side),
}

impl Terminals {
    pub fn reached_by_ssh(&self, pane: PaneId) -> Option<String> {
        self.panes
            .get(&pane)
            .and_then(Pane::shell)
            .filter(|shell| !shell.has_ended())?
            .away()
            .filter(|away| away.is_by_ssh)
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
        let (title, name) = titled(title, &program, host.as_ref());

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
            }

            None => self.closes_what_ended(pane, desk),
        }
    }

    pub(super) fn connects_again(&mut self, pane: PaneId) {
        let tell = self.tell_of(pane);

        if let Some(lost) = self.panes.get_mut(&pane) {
            lost.connects_again(&self.dress, &self.own.now().terminal, tell);
            self.names_anew(pane);
            self.turned_to_another();
        }
    }

    pub(super) fn start_there(&self) -> Result<Start, Refusal> {
        let shell = self
            .focused()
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

            if let Some(name) = name {
                eprintln!("vde-terminal: not connected again: {refusal}");
                desk.say(words::opened_here(name));
            }

            self.like_the_focused()
        });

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
