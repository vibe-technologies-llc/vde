mod error;
mod icons;
mod programs;
mod words;

use std::{
    collections::HashMap,
    env,
    process::ExitCode,
    rc::Rc,
    sync::{Arc, mpsc::channel},
    thread,
    time::Duration,
};

use parking_lot::Mutex;
use vde_core::{Chord, Key, Modifiers, Picture};
use vde_programs::{Dress, Entry, Icons, Kind, Shelf, Used};
use vde_search::{Does, Ending, Finding, Learned, Search};
use vde_status::Ongoing;
use vde_toolkit::{
    App, Asking, Command, Desk, Element, Place, Ready,
    config::Settings,
    theme::Appearance,
    wayland::{Bell, Choosing, Summons, token_to_come_to_the_front},
    widgets::{Icon, Question, Standing},
};
use vde_words::common;

use crate::{error::Result, programs::Programs};

const CHOOSES: &str = "--choose";

struct Launcher {
    is_choosing: bool,
    is_starting: bool,
    wanted: Vec<String>,
    kept: Programs,
    programs: Vec<Entry>,
    pictures: HashMap<String, Picture>,
    shelf: Arc<Mutex<Shelf>>,
    settings: Rc<Settings>,
    search: Search,
    sum: Option<Finding>,
    found: Vec<Finding>,
}

#[derive(Clone, Debug)]
enum Message {
    Start(String),
    Does(Does),
    Asks(Ending, Vec<Ongoing>),
    Ends(Ending),
    Learned(Learned),
    Read(Arc<Vec<Entry>>),
    Pictured(HashMap<String, Picture>),
    Started(Option<String>),
    Leave,
}

impl Launcher {
    fn new(
        is_choosing: bool,
        wanted: Vec<String>,
        kept: Programs,
        shelf: Arc<Mutex<Shelf>>,
        settings: Rc<Settings>,
    ) -> Self {
        let programs = offered(&wanted, &kept.known());

        Self {
            is_choosing,
            is_starting: false,
            wanted,
            kept,
            programs,
            pictures: HashMap::new(),
            shelf,
            settings,
            search: Search::default(),
            sum: None,
            found: Vec::new(),
        }
    }

    fn look_again(&mut self, desk: &mut Desk<Message>) {
        self.sum = self.search.sum();
        self.found = self.search.found(&self.programs);
        desk.renew_the_commands();
    }

    fn do_what_was_found(&mut self, does: Does, desk: &mut Desk<Message>) {
        match does {
            Does::Copies(text) => {
                desk.copy(text);
                desk.close();
            }

            Does::Locks => self.begin_by(|| rung(Bell::lock), desk),

            Does::PicksAColor => {
                const UNTIL_THE_SEARCH_IS_GONE: Duration = Duration::from_millis(250);

                vde_search::pick_a_color(UNTIL_THE_SEARCH_IS_GONE);
                desk.close();
            }

            Does::SwitchesPerson => self.begin_by(|| rung(Bell::lock_for_another), desk),

            Does::Ends(ending) => {
                let post = desk.post();

                thread::spawn(move || post.send(Message::Asks(ending, Ongoing::all_now())));
            }

            Does::Begins(program) => self.begin_by(
                move || {
                    vde_programs::begin(&program, &vde_toolkit::said_to_a_new_program())
                        .err()
                        .map(|error| error.to_string())
                },
                desk,
            ),

            Does::OpensAPage(page) => {
                self.start(move || vde_search::settings_at(page.id(), None), desk);
            }

            Does::ShowsASetting(setting) => self.start(
                move || vde_search::settings_at(&setting.page, Some(&setting.id())),
                desk,
            ),

            Does::OpensAFile(path) => self.begin_by(
                move || {
                    vde_search::open(&path, &vde_toolkit::said_to_a_new_program())
                        .err()
                        .map(|error| error.to_string())
                },
                desk,
            ),

            Does::Runs(typed) => self.begin_by(
                move || {
                    vde_programs::begin(&typed.entry(), &vde_toolkit::said_to_a_new_program())
                        .err()
                        .map(|error| error.to_string())
                },
                desk,
            ),
        }
    }

    fn end(&mut self, ending: Ending, desk: &Desk<Message>) {
        match ending {
            Ending::LogOut => self.begin_by(
                move || match ending.once_nothing_goes_on() {
                    Ok(()) => rung(Bell::leave),
                    Err(error) => Some(error.to_string()),
                },
                desk,
            ),

            Ending::Machine(leaving) => self.begin_by(
                move || {
                    if let Err(error) = ending.once_nothing_goes_on() {
                        return Some(error.to_string());
                    }

                    let (failed, failure) = channel();

                    leaving.begin(move |why| {
                        let _ = failed.send(why.to_string());
                    });
                    failure.recv().ok()
                },
                desk,
            ),
        }
    }

    fn draw_the_pictures(&self, desk: &Desk<Message>) {
        let (post, shelf) = (desk.post(), Arc::clone(&self.shelf));
        let programs = self.programs.clone();
        let dress = dress_of(&self.settings);

        thread::spawn(move || {
            let mut shelf = shelf.lock();

            let icons = shelf.icons(&dress);

            post.send(Message::Pictured(pictures_of(&programs, icons)))
        });
    }

    fn start(
        &mut self,
        program: impl FnOnce() -> Option<Entry> + Send + 'static,
        desk: &Desk<Message>,
    ) {
        self.begin_by(
            || {
                vde_programs::start(&program()?, &vde_toolkit::said_to_a_new_program())
                    .err()
                    .map(|error| error.to_string())
            },
            desk,
        );
    }

    fn begin_by(
        &mut self,
        begun: impl FnOnce() -> Option<String> + Send + 'static,
        desk: &Desk<Message>,
    ) {
        let post = desk.post();

        self.is_starting = true;
        thread::spawn(move || post.send(Message::Started(begun())));
    }
}

impl App for Launcher {
    type Message = Message;

    fn title(&self) -> String {
        words::launcher().to_owned()
    }

    fn place(&self) -> Place {
        Place::Overlay
    }

    fn pane(&self) -> Option<vde_toolkit::config::Pane> {
        Some(vde_toolkit::config::Pane::Search)
    }

    fn begin(&mut self, desk: &mut Desk<Message>) {
        let post = desk.post();

        self.kept.read_anew(move |all| {
            post.send(Message::Read(all));
        });
        self.draw_the_pictures(desk);
        desk.show_the_commands();

        if !self.is_choosing {
            let post = desk.post();

            self.search.begin(move |learned| {
                post.send(Message::Learned(learned));
            });
        }
    }

    fn is_asked_for_a_command(&mut self, typed: &str, desk: &mut Desk<Message>) {
        if self.is_choosing {
            return;
        }

        let post = desk.post();

        self.search.seek(typed.to_owned(), move |learned| {
            post.send(Message::Learned(learned));
        });
        self.look_again(desk);
    }

    fn view(&self) -> Element<Message> {
        Element::Spread
    }

    fn asks_for_a_command_by(&self) -> Option<Asking> {
        Some(Asking {
            unless_typed: if self.is_choosing {
                words::which_program()
            } else {
                words::search_programs()
            },
            nothing: if self.is_choosing {
                words::no_program()
            } else {
                words::nothing_called_that()
            },
            is_in_two_lines: true,
            hangs_at: None,
        })
    }

    fn commands(&self) -> Vec<Command<Message>> {
        if self.is_starting {
            return vec![
                Command::new(Icon::Close, common::close(), Message::Leave)
                    .on(Chord::new(Modifiers::NONE, Key::Escape)),
            ];
        }

        let command_of = |finding: &Finding, standing| {
            Command::new(
                finding.icon,
                &finding.text,
                Message::Does(finding.does.clone()),
            )
            .about(&finding.about)
            .standing(standing)
        };
        let sum = self
            .sum
            .as_ref()
            .map(|sum| command_of(sum, Standing::First));
        let found = self.found.iter().map(|finding| {
            let command = command_of(finding, Standing::Last);

            match &finding.does {
                Does::OpensAPage(_) | Does::ShowsASetting(_) => {
                    command.sorted_as(words::sort_setting())
                }

                Does::OpensAFile(_) => command.sorted_as(words::sort_file()),
                Does::Runs(_) => command.sorted_as(words::sort_command()),
                Does::Copies(_)
                | Does::Locks
                | Does::SwitchesPerson
                | Does::PicksAColor
                | Does::Ends(_)
                | Does::Begins(_) => command,
            }
        });

        self.programs
            .iter()
            .map(|entry| {
                Command::new(
                    icon_of(entry.kind),
                    &entry.name,
                    Message::Start(entry.id.clone()),
                )
                .about(&entry.about)
                .pictured(self.pictures.get(&entry.id).cloned())
                .sorted_as(words::sort_program())
            })
            .chain(found)
            .chain(sum)
            .collect()
    }

    fn update(&mut self, message: Message, desk: &mut Desk<Message>) {
        match message {
            Message::Start(_) | Message::Does(_) | Message::Ends(_) if self.is_starting => {}

            Message::Start(id) => {
                let Some(program) = self.programs.iter().find(|entry| entry.id == id).cloned()
                else {
                    return;
                };

                if self.is_choosing {
                    say_which(&program);
                    desk.close();
                    return;
                }

                self.start(move || Some(program), desk);
            }

            Message::Does(does) => self.do_what_was_found(does, desk),

            Message::Asks(ending, going_on) => {
                let question = ending.question_while(&going_on, self.search.are_others_in());

                if question.can_be_done {
                    desk.ask(
                        Question::new(
                            question.asks,
                            question.about,
                            ending.name(),
                            Message::Ends(ending),
                        )
                        .or(common::not_now()),
                    );
                } else {
                    desk.say(question.asks);
                }
            }

            Message::Ends(ending) => self.end(ending, desk),

            Message::Learned(learned) => {
                self.search.learn(learned);
                self.look_again(desk);
            }

            Message::Read(all) => {
                let programs = offered(&self.wanted, &all);

                if programs != self.programs {
                    self.programs = programs;
                    self.draw_the_pictures(desk);
                    desk.renew_the_commands();
                }
            }

            Message::Pictured(pictures) => {
                self.pictures.extend(pictures);
                desk.picture_the_commands();
            }

            Message::Started(None) | Message::Leave => desk.close(),

            Message::Started(Some(why)) => {
                self.is_starting = false;
                desk.say(why);
                desk.show_the_commands();
            }
        }
    }
}

fn rung(rings: impl FnOnce(&Bell)) -> Option<String> {
    match Bell::found() {
        Ok(bell) => {
            rings(&bell);
            bell.is_heard();
            None
        }

        Err(error) => Some(error.to_string()),
    }
}

fn say_which(program: &Entry) {
    println!("{}", program.id);

    if let Some(token) = token_to_come_to_the_front() {
        println!("{token}");
    }
}

fn offered(ids: &[String], programs: &[Entry]) -> Vec<Entry> {
    let place = |entry: &Entry| ids.iter().position(|id| *id == entry.id);

    let mut offered: Vec<Entry> = programs
        .iter()
        .filter(|entry| place(entry).is_some())
        .cloned()
        .collect();

    offered.sort_by_key(place);

    if offered.is_empty() {
        programs.to_vec()
    } else {
        offered
    }
}

fn programs_here() -> Vec<Entry> {
    most_used_first(vde_programs::all())
}

fn most_used_first(mut programs: Vec<Entry>) -> Vec<Entry> {
    let used = Used::load();

    programs.sort_by(|one, other| {
        used.weight_of(&other.id)
            .total_cmp(&used.weight_of(&one.id))
    });
    programs
}

fn dress_of(settings: &Settings) -> Dress {
    Dress {
        theme: settings.icons.theme.clone(),
        folders: settings.folders(),
        is_on_dark: settings.appearance == Appearance::Dark,
        accent: Some(settings.accent_on_dark()),
    }
}

fn pictures_of(programs: &[Entry], icons: &mut Icons) -> HashMap<String, Picture> {
    const SIDES: [u32; 2] = [20, 48];

    programs
        .iter()
        .filter_map(|entry| {
            let picture = icons.drawn_for(None, entry.icon.as_deref()?, &SIDES)?;

            Some((entry.id.clone(), picture))
        })
        .collect()
}

const fn icon_of(kind: Kind) -> Icon {
    match kind {
        Kind::Terminal => Icon::Terminal,
        Kind::Browser => Icon::Globe,
        Kind::Files => Icon::Folder,
        Kind::Settings => Icon::Settings,
        Kind::Writing => Icon::Pencil,
        Kind::Monitor => Icon::Gauge,
        Kind::Other => Icon::Window,
    }
}

fn main() -> ExitCode {
    if let Some(made) = vde_picture::makes_pictures(&vde_toolkit::render::Pages) {
        return made;
    }

    vde_toolkit::config::speak();
    vde_core::outcome("vde-launcher", done())
}

fn done() -> Result<()> {
    let mut said = env::args().skip(1);

    if said.next().as_deref() == Some(CHOOSES) {
        let ready = Ready::new()?;

        return Ok(ready.run(Launcher::new(
            true,
            said.collect(),
            Programs::read_by(programs_here),
            Arc::default(),
            ready.settings(),
        ))?);
    }

    let mut summons = Summons::awaited(&[Choosing::BySearch])?;
    let ready = Ready::new()?;
    let shelf = Arc::<Mutex<Shelf>>::default();
    let filled = Arc::clone(&shelf);
    let dress = dress_of(&ready.settings());
    let kept = Programs::read_by(programs_here);

    icons::are_found(Arc::clone(&shelf), kept.clone())?;
    kept.read_anew(move |all| {
        thread::spawn(move || {
            let mut shelf = filled.lock();

            pictures_of(&all, shelf.icons(&dress))
        });
    });

    loop {
        summons.wait()?;
        ready.run(Launcher::new(
            false,
            Vec::new(),
            kept.clone(),
            Arc::clone(&shelf),
            ready.settings(),
        ))?;
    }
}

#[cfg(test)]
mod tests {
    use std::{
        rc::Rc,
        sync::{Arc, mpsc::channel},
        thread,
        time::Duration,
    };

    use vde_programs::Entry;
    use vde_toolkit::{App, Desk, Wish, config::Settings};

    use super::{Launcher, Message, Programs};

    const PATIENCE: Duration = Duration::from_secs(10);

    fn told(launcher: &Launcher) -> Vec<String> {
        launcher
            .commands()
            .into_iter()
            .filter(|command| matches!(command.means, Message::Start(_)))
            .map(|command| command.name)
            .collect()
    }

    #[test]
    fn it_opens_with_what_it_knows_while_the_programs_are_read_anew() {
        let (go_on, waits) = channel::<()>();
        let kept = Programs::read_by(move || {
            let _ = waits.recv();

            vec![Entry::of_a_command("Mail".to_owned(), "mail".to_owned())]
        });
        let (opened, is_open) = channel();

        thread::spawn(move || {
            let mut launcher = Launcher::new(
                false,
                Vec::new(),
                kept,
                Arc::default(),
                Rc::new(Settings::default()),
            );
            let mut desk = Desk::default();

            launcher.begin(&mut desk);
            opened.send(told(&launcher)).unwrap();

            while told(&launcher).is_empty() {
                let message = desk.next_posted(PATIENCE).expect("the programs");

                launcher.update(message, &mut desk);
            }

            opened.send(told(&launcher)).unwrap();
        });

        assert_eq!(is_open.recv_timeout(PATIENCE), Ok(Vec::new()));

        go_on.send(()).unwrap();

        assert_eq!(is_open.recv_timeout(PATIENCE), Ok(vec!["Mail".to_owned()]));
    }

    #[test]
    fn a_program_is_started_off_the_thread_that_takes_the_keys() {
        let program = Entry::of_a_command("Gone".to_owned(), "/no/such/program".to_owned());
        let id = program.id.clone();
        let mut launcher = Launcher::new(
            false,
            Vec::new(),
            Programs::read_by(Vec::new),
            Arc::default(),
            Rc::new(Settings::default()),
        );
        let mut desk = Desk::default();

        launcher.programs = vec![program];
        launcher.update(Message::Start(id), &mut desk);

        assert!(launcher.is_starting);

        let started = desk.next_posted(PATIENCE).expect("how it went");

        assert!(matches!(started, Message::Started(Some(_))));

        launcher.update(started, &mut desk);

        assert!(!launcher.is_starting);
        assert!(!desk.wishes().contains(&Wish::Close));
    }

    #[test]
    fn launcher_window_passes_the_window_check() {
        let mut launcher = Launcher::new(
            false,
            Vec::new(),
            Programs::read_by(Vec::new),
            Arc::default(),
            Rc::new(Settings::default()),
        );

        launcher.programs = vec![
            Entry::of_a_command("Files".to_owned(), "vde-files".to_owned()),
            Entry::of_a_command("Terminal".to_owned(), "vde-terminal".to_owned()),
            Entry::of_a_command("Settings".to_owned(), "vde-settings".to_owned()),
        ];

        let mut window = vde_toolkit::Offscreen::of(
            launcher,
            &Settings::default(),
            vde_toolkit::widgets::Measure::like(1.0, 8.0, 17.0),
        );

        window.is_sized(640, 520);
        window.check().assert_clean();
    }
}
