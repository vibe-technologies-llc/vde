use std::sync::Arc;

use vde_toolkit::{
    Desk, GridSaid,
    widgets::{PaneId, Tab},
};
use vde_vt::{Pasting, pasted};

use super::{Message, Terminals};
use crate::{
    asked::Start,
    asking::Rooms,
    errand::{Answer, Asker, Awaited, Does, Errand, Listed, Refusal, Told},
    shell::Shell,
    waiting::Until,
};

impl Terminals {
    pub fn lodged_in(mut self, rooms: &Arc<Rooms>, ticket: Option<u64>) -> Self {
        let awaited = ticket.and_then(|ticket| rooms.redeems(ticket));

        self.rooms = Some(Arc::clone(rooms));

        if let Some(awaited) = awaited {
            let pane = self.tabs.focused().focused();

            self.asked_for.insert(pane, awaited);
        }

        self
    }

    pub(super) fn moves_in(&mut self, desk: &Desk<Message>) {
        self.room = self
            .rooms
            .as_ref()
            .map(|rooms| rooms.lodges(desk.post(), desk.door().cloned()));
    }

    pub(super) fn is_asked(&mut self, told: Told, desk: &mut Desk<Message>) {
        let Told { errand, asker } = told;
        let Errand { does, waits, token } = errand;

        match does {
            Does::List => self.lists_its_tabs(&asker),
            Does::OpenAWindow(_) => {}

            Does::OpenATab { beside, start } => {
                if beside.is_some() && self.tab_numbered(beside).is_none() {
                    return;
                }

                self.opens_what_was_asked(start, Awaited { asker, waits }, desk);

                if let Some(token) = token {
                    desk.come_forward(token);
                }
            }

            Does::Type { tab, text, enters } => {
                let Some(pane) = self.tab_numbered(tab).map(Tab::focused) else {
                    return;
                };

                self.types_what_was_asked(pane, (&text, enters), (waits, &asker));
            }

            Does::Watch { tab } => {
                let shell = self
                    .tab_numbered(tab)
                    .and_then(|tab| self.panes.get(&tab.focused())?.shell());

                match shell {
                    Some(shell) if shell.waits_at_a_prompt() => asker.hears(&Answer::Done(Some(0))),
                    Some(shell) => shell.waiting.waits(Until::ACommandEnds, asker),
                    None => {}
                }
            }
        }
    }

    fn tab_numbered(&self, number: Option<u64>) -> Option<&Tab> {
        match number {
            Some(number) => self
                .tabs
                .open()
                .iter()
                .find(|tab| tab.id.number() == number),
            None => Some(self.tabs.focused()),
        }
    }

    fn lists_its_tabs(&self, asker: &Asker) {
        let shown = self.tabs.focused().id;
        let window = self.room.as_ref().map_or(0, |room| room.number);

        for tab in self.tabs.open() {
            let shell = self.panes.get(&tab.focused()).and_then(|pane| pane.shell());

            asker.hears(&Answer::Listed(Listed {
                window,
                tab: tab.id.number(),
                is_shown: tab.id == shown,
                running: shell.and_then(|shell| shell.running()),
                folder: shell.and_then(|shell| shell.folder()),
                title: tab.title().to_owned(),
            }));
        }
    }

    fn opens_what_was_asked(&mut self, start: Start, awaited: Awaited, desk: &mut Desk<Message>) {
        let fit = self.focused().and_then(|pane| pane.fit());
        let folder = start
            .folder
            .clone()
            .or_else(|| self.like_the_focused().folder);

        self.opens_a_tab(Start { folder, ..start });

        let pane = self.tabs.focused().focused();

        self.asked_for.insert(pane, awaited);

        if let Some(fit) = fit {
            self.handle(Message::Grid(pane, GridSaid::Fits(fit)), desk);
        }
    }

    pub(super) fn tells_who_asked_for(&mut self, pane: PaneId) {
        let Some(Awaited { asker, waits }) = self.asked_for.remove(&pane) else {
            return;
        };
        let (Some(tab), Some(begun)) = (self.tabs.tab_of(pane), self.panes.get(&pane)) else {
            return;
        };

        if let Some(why) = begun.failure() {
            let why = why.to_owned();

            asker.hears(&Answer::Refused(Refusal::NotStarted { why }));
        } else if let Some(shell) = begun.shell() {
            asker.hears(&Answer::Opened { tab: tab.number() });

            if waits {
                shell.waiting.waits(Until::TheProgramEnds, asker);
            }
        }
    }

    fn types_what_was_asked(
        &mut self,
        pane: PaneId,
        (text, enters): (&str, bool),
        (waits, asker): (bool, &Asker),
    ) {
        let Some(pane) = self.panes.get_mut(&pane) else {
            return;
        };
        let Some(shell) = pane.shell().filter(|shell| !shell.has_ended()).cloned() else {
            return;
        };

        match what_to_write(&shell, text, enters) {
            Ok(bytes) => {
                if waits {
                    shell.waiting.waits(Until::ACommandEnds, asker.clone());
                }

                asker.hears(&Answer::Typed);
                shell.write(&bytes);
                pane.is_touched();
            }

            Err(refusal) => asker.hears(&Answer::Refused(refusal)),
        }
    }
}

fn what_to_write(shell: &Shell, text: &str, enters: bool) -> Result<Vec<u8>, Refusal> {
    if shell.asks_for_what_is_hidden() {
        return Err(Refusal::AsksForAPassword);
    }

    let mut terminal = shell.terminal();

    if !enters && Pasting::of(text, terminal.modes()).runs_at_once {
        return Err(Refusal::RunsWithoutEnter);
    }

    let mut bytes = if text.is_empty() {
        Vec::new()
    } else {
        pasted(text, terminal.modes())
    };

    if enters {
        bytes.push(b'\r');
    }

    terminal.show_the_end();
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use std::{
        io::{BufRead, BufReader},
        os::unix::net::UnixStream,
        thread,
        time::{Duration, Instant},
    };

    use vde_toolkit::{Offscreen, config::Settings, widgets::Measure};

    use super::{Answer, Asker, Does, Errand, Refusal, Start, Terminals, Told};
    use crate::app::Message;

    const PATIENCE: Duration = Duration::from_secs(5);

    fn window(script: &str) -> Offscreen<Terminals> {
        let start = Start {
            command: ["/bin/sh", "-c", script].map(Into::into).to_vec(),
            ..Start::default()
        };

        Offscreen::of(
            Terminals::starting(start),
            &Settings::default(),
            Measure::like(1.0, 8.0, 17.0),
        )
    }

    fn typed(window: &mut Offscreen<Terminals>, text: &str, enters: bool) -> BufReader<UnixStream> {
        let (ours, theirs) = UnixStream::pair().unwrap();

        ours.set_read_timeout(Some(PATIENCE)).unwrap();
        window.says(Message::Asked(Told {
            errand: Errand {
                does: Does::Type {
                    tab: None,
                    text: text.to_owned(),
                    enters,
                },
                waits: enters,
                token: None,
            },
            asker: Asker::over(theirs).unwrap(),
        }));
        BufReader::new(ours)
    }

    fn answer(heard: &mut BufReader<UnixStream>) -> Option<Answer> {
        let mut line = String::new();

        heard.read_line(&mut line).unwrap();
        Answer::heard(line.trim_end())
    }

    #[test]
    fn what_is_typed_from_outside_is_run_and_its_end_is_told() {
        let mut window = window("read word; test \"$word\" = mauve && exit 3");

        let mut heard = typed(&mut window, "mauve", true);

        assert_eq!(answer(&mut heard), Some(Answer::Typed));
        assert_eq!(answer(&mut heard), Some(Answer::Done(Some(3))));
    }

    #[test]
    fn lines_do_not_run_unasked_and_nothing_is_typed_where_a_password_is_asked_for() {
        let mut open = window("read word");

        assert_eq!(
            answer(&mut typed(&mut open, "one\ntwo", false)),
            Some(Answer::Refused(Refusal::RunsWithoutEnter))
        );

        let mut hidden = window("stty -echo; read word");
        let begun = Instant::now();

        while !hidden
            .app()
            .focused()
            .unwrap()
            .shell()
            .unwrap()
            .asks_for_what_is_hidden()
        {
            assert!(begun.elapsed() < PATIENCE);

            thread::sleep(Duration::from_millis(2));
        }

        assert_eq!(
            answer(&mut typed(&mut hidden, "secret", true)),
            Some(Answer::Refused(Refusal::AsksForAPassword))
        );
    }
}
