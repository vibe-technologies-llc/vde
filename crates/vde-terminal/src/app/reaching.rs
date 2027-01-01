use std::{
    path::{Path, PathBuf},
    sync::Arc,
    thread,
};

use vde_core::{Chord, Key, Modifiers};
use vde_toolkit::{
    Command, Desk, Post,
    widgets::{Icon, PaneId, Question},
};
use vde_vt::laid_bare;
use vde_words::common;

use super::{Message, Terminals};
use crate::{
    error::Result,
    opening::{self, Opened},
    pane::Output,
    things::{self, Opens, Seeker, Sought, Spot, Thing, scheme_of},
    words,
};

#[derive(Clone, Debug)]
pub enum Reach {
    Sought(PaneId, Sought),
    ByLetters,
    Open(Thing),
    OpenForSure(Thing),
    Show(PathBuf),
    CopyText(String),
    Told(String),
    OlderPrompt,
    NewerPrompt,
    Line(u64),
    CopyOutput(Output),
    SelectOutput(Output),
}

impl Terminals {
    pub(super) fn reaches(&mut self, reach: Reach, desk: &mut Desk<Message>) {
        match reach {
            Reach::Sought(pane, sought) => self.takes_what_was_sought(pane, sought, desk),

            Reach::ByLetters => {
                if self.own.is_in_front() {
                    return;
                }

                self.leaves_the_search();

                let asked = self
                    .focused()
                    .and_then(|pane| Some((pane.id, pane.everything_on_screen()?)));

                if let Some((pane, wanted)) = asked {
                    self.do_what_is_wanted(pane, wanted, desk);
                }
            }

            Reach::Open(thing) => self.opens_a_thing(thing, desk),

            Reach::OpenForSure(thing) => match thing.opens {
                Opens::Host(host) => self.opens_a_tab(host.start()),

                Opens::Address | Opens::OddAddress => {
                    visits(thing.link.address, desk.post());
                }

                Opens::Path(spot) => opens_a_file(spot, desk.post()),
            },

            Reach::Show(path) => shows_in_its_folder(path, desk.post()),
            Reach::CopyText(text) => desk.copy(text),
            Reach::Told(text) => desk.say(text),
            Reach::OlderPrompt => self.with_the_focused(|pane| pane.goes_to_a_prompt(true)),
            Reach::NewerPrompt => self.with_the_focused(|pane| pane.goes_to_a_prompt(false)),
            Reach::Line(line) => self.with_the_focused(|pane| pane.goes_to_the_line(line)),

            Reach::CopyOutput(output) => {
                if let Some(text) = self.focused().and_then(|pane| pane.text_of_the(output)) {
                    desk.copy(text);
                }
            }

            Reach::SelectOutput(output) => self.with_the_focused(|pane| pane.selects_the(output)),
        }
    }

    pub(super) fn seeks(&mut self, pane: PaneId, wanted: things::Wanted, desk: &Desk<Message>) {
        let Some(shell) = self.panes.get(&pane).and_then(|pane| pane.shell()) else {
            return;
        };
        let post = desk.post();

        self.seeker
            .get_or_insert_with(|| {
                Seeker::started(move |pane, sought| {
                    post.send(Message::Reach(Reach::Sought(pane, sought)));
                })
            })
            .ask(pane, Arc::clone(shell), wanted);
    }

    fn takes_what_was_sought(&mut self, pane: PaneId, sought: Sought, desk: &mut Desk<Message>) {
        if let Sought::Everything(things) = &sought {
            if self.own.is_in_front() || pane != self.tabs.focused().focused() {
                return;
            }

            if things.is_empty() {
                desk.say(words::no_links());
                return;
            }
        }

        if let Some(pane) = self.panes.get_mut(&pane) {
            pane.takes_what_was_sought(sought);
        }
    }

    pub(super) fn opens_a_thing(&mut self, thing: Thing, desk: &mut Desk<Message>) {
        let (asked, about, yes) = match &thing.opens {
            Opens::Address | Opens::Path(_) => {
                self.reaches(Reach::OpenForSure(thing), desk);
                return;
            }

            Opens::OddAddress => (
                words::open_the_link_asked(),
                words::starts_an_app(scheme_of(&thing.link.address).unwrap_or_default()),
                common::open(),
            ),

            Opens::Host(host) => (
                words::connect_asked(),
                host.port().map_or_else(
                    || words::connects_by_ssh().to_owned(),
                    words::connects_by_ssh_at,
                ),
                common::connect(),
            ),
        };
        let shown = match &thing.opens {
            Opens::Host(host) => host.to_string(),
            _ => laid_bare(&thing.link.address),
        };

        desk.ask(
            Question::new(
                asked.to_owned(),
                about,
                yes,
                Message::Reach(Reach::OpenForSure(thing)),
            )
            .or(words::cancel())
            .showing(in_lines(&shown).into_iter()),
        );
    }

    pub(super) fn commands_to_reach(&self) -> Vec<Command<Message>> {
        let held = Modifiers::CONTROL | Modifiers::SHIFT;
        let on = |key| Chord::new(held, key);
        let new = |icon, name: &str, reach| Command::new(icon, name, Message::Reach(reach));

        vec![
            new(Icon::Link, words::open_links_by_keys(), Reach::ByLetters).on(on(Key::Letter('g'))),
            new(Icon::Above, words::previous_prompt(), Reach::OlderPrompt).on(on(Key::Left)),
            new(Icon::Below, words::next_prompt(), Reach::NewerPrompt).on(on(Key::Right)),
            new(
                Icon::Copy,
                words::copy_last_output(),
                Reach::CopyOutput(Output::Last),
            )
            .on(on(Key::Letter('o'))),
            new(
                Icon::List,
                words::select_last_output(),
                Reach::SelectOutput(Output::Last),
            ),
        ]
    }
}

fn in_lines(text: &str) -> Vec<String> {
    const ON_A_LINE: usize = 56;

    let letters: Vec<char> = text.chars().collect();

    letters
        .chunks(ON_A_LINE)
        .map(|line| line.iter().collect())
        .collect()
}

fn visits(address: String, post: Post<Message>) {
    aside(post, move || {
        let done = opening::visit(&address);

        told_if_not(done.map(|()| None), &address)
    });
}

fn opens_a_file(spot: Spot, post: Post<Message>) {
    aside(post, move || {
        let name = name_of(&spot.path);
        let done = opening::open(&spot).map(|opened| match opened {
            Opened::Itself => None,
            Opened::OnlyItsFolder => Some(words::only_its_folder_opens(&name)),
        });

        told_if_not(done, &name)
    });
}

fn shows_in_its_folder(path: PathBuf, post: Post<Message>) {
    aside(post, move || {
        told_if_not(opening::show(&path).map(|()| None), &name_of(&path))
    });
}

fn aside(post: Post<Message>, done: impl FnOnce() -> Option<String> + Send + 'static) {
    thread::spawn(move || {
        if let Some(text) = done() {
            post.send(Message::Reach(Reach::Told(text)));
        }
    });
}

fn told_if_not(done: Result<Option<String>>, name: &str) -> Option<String> {
    done.unwrap_or_else(|error| {
        eprintln!("vde-terminal: {error}");
        Some(words::not_opened(laid_bare(name)))
    })
}

fn name_of(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}
