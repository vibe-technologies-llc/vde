use std::{
    fs::{self, File},
    path::Path,
    time::{Duration, Instant},
};

use vde_load::{State, Thread, Who};
use vde_picture::write_a_png;
use vde_programs::own_icons;
use vde_toolkit::{
    Film, Offscreen,
    config::{Motion, Settings},
    render::Renderer,
    theme::Appearance,
};
use vde_words::Language;

use crate::{
    app::{Message, Page, Span, Tasks},
    journal::{Failure, Line, Told},
    naming::Resource,
    roster::{Key, Seen},
    services::{Service, Shown, Standing, Whose},
    tests::{seen, seen_with_others, services},
};

const INTO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/look/tasks");
const SECONDS: u32 = 60;

struct Look {
    name: &'static str,
    appearance: Appearance,
    text: f64,
    language: Language,
}

struct Stage<'a> {
    renderer: &'a Renderer,
    look: Look,
}

impl Stage<'_> {
    fn window(&self) -> Offscreen<Tasks> {
        let mut settings = Settings {
            appearance: self.look.appearance,
            ..Settings::default()
        };

        settings.text.size = self.look.text;

        let measure = Offscreen::<Tasks>::measure_of(self.renderer, &settings);
        let sign = |side| own_icons::drawn(own_icons::TASKS, side, None);
        let mut window = Offscreen::of(Tasks::default(), &settings, measure);

        window.app_mut().traffic.is_allowed = true;

        window.says(Message::Icons(sign(18), sign(128)));
        window.says(Message::Services(Whose::Yours, services().into()));
        window.says(Message::Services(
            Whose::TheSystems,
            system_services().into(),
        ));
        window
    }

    fn open(&self, change: impl Fn(Seen) -> Seen) -> Offscreen<Tasks> {
        let now = Instant::now();
        let mut window = self.window();

        for second in 0..=SECONDS {
            let at = now
                .checked_sub(Duration::from_secs((SECONDS - second).into()))
                .unwrap_or(now);

            window.says(Message::Seen(Box::new(change(seen(at, second)))));
        }

        window
    }

    fn takes(&self, name: &str, window: &mut Offscreen<Tasks>) {
        let pixels = window.pictured(self.renderer).unwrap();
        let path = Path::new(INTO).join(format!("{}-{name}.png", self.look.name));

        write_a_png(&pixels, File::create(path).unwrap()).unwrap();
    }

    fn after(&self, name: &str, messages: Vec<Message>) {
        let mut window = self.open(|seen| seen);

        for message in messages {
            window.says(message);
        }

        self.takes(name, &mut window);
    }

    fn takes_what_needs_the_password(&self) {
        let theirs = |mut seen: Seen| {
            for task in &mut seen.tasks {
                if task.key == Key::Program("heron".to_owned()) {
                    for process in &mut task.processes {
                        process.person = 0;
                    }
                }
            }

            seen
        };
        let tab = seen(Instant::now(), 0)
            .processes()
            .find(|process| process.who.pid == 4302)
            .unwrap()
            .who;

        for (name, width, messages) in [
            (
                "23-theirs",
                960,
                vec![
                    Message::Goes(Page::Task(Key::Program("heron".to_owned()))),
                    Message::LaysOpen(tab),
                ],
            ),
            (
                "23-theirs-narrow",
                480,
                vec![Message::Goes(Page::Processes), Message::LaysOpen(tab)],
            ),
            (
                "24-asked",
                960,
                vec![
                    Message::Goes(Page::Task(Key::Program("heron".to_owned()))),
                    Message::LaysOpen(tab),
                    Message::EndsWhatIsChosen,
                ],
            ),
            (
                "25-system-services",
                960,
                vec![
                    Message::Goes(Page::Services),
                    Message::ShowsTheServices(Shown::Of(Whose::TheSystems)),
                ],
            ),
            (
                "26-services-of-others",
                960,
                vec![
                    Message::Seen(Box::new(seen_with_others())),
                    Message::Goes(Page::Services),
                    Message::ShowsTheServices(Shown::OfOthers),
                ],
            ),
            (
                "25-system-services-narrow",
                480,
                vec![
                    Message::Goes(Page::Services),
                    Message::ShowsTheServices(Shown::Of(Whose::TheSystems)),
                ],
            ),
        ] {
            let mut window = self.open(theirs);

            window.is_sized(width, 640);

            for message in messages {
                window.says(message);
            }

            self.takes(name, &mut window);
        }
    }

    fn takes_the_threads(&self, tab: Who) {
        let threads = || {
            [
                (4302, "heron", State::Runs, 0.011),
                (4303, "Compositor", State::Rests, 0.004),
                (4304, "IOThread", State::Rests, 0.0),
                (4305, "Socket Thread", State::WaitsForADisk, 0.001),
                (4310, "StyleThread#1", State::Rests, 0.0),
                (4311, "Renderer", State::Runs, 0.002),
            ]
            .map(|(number, name, state, share)| Thread {
                number,
                name: name.to_owned(),
                state,
                processor: Some(share),
            })
            .to_vec()
        };

        for (name, width, height, page) in [
            ("21-threads", 960, 640, Page::Processes),
            ("21-threads-least", 480, 480, Page::Processes),
            (
                "22-threads-of-a-program",
                960,
                640,
                Page::Task(Key::Program("heron".to_owned())),
            ),
        ] {
            let mut window = self.open(|seen| seen);

            window.is_sized(width, height);

            for message in [
                Message::Goes(page),
                Message::LaysOpen(tab),
                Message::ShowsTheThreads(tab),
                Message::Threads(tab, threads()),
            ] {
                window.says(message);
            }

            self.takes(name, &mut window);
        }
    }

    fn takes_the_log(&self) {
        let services = || {
            vec![Message::ShowsTheLog(
                Whose::Yours,
                "tidepool.service".to_owned(),
            )]
        };
        let opened = |width, lines: Vec<Line>, messages: Vec<Message>| {
            let mut window = self.open(|seen| seen);

            window.is_sized(width, 640);

            for message in services() {
                window.says(message);
            }

            let opening = window.app().log.as_ref().unwrap().opening;

            if !lines.is_empty() {
                window.says(Message::Logged(opening, Told::Lines(lines)));
            }

            for message in messages {
                window.says(message);
            }

            (window, opening)
        };

        for (name, width, lines, messages) in [
            ("15-log", 960, log_lines(60), Vec::new()),
            ("15-log-narrow", 480, log_lines(60), Vec::new()),
            (
                "16-log-line",
                960,
                log_lines(60),
                vec![Message::LaysOpenALine(58)],
            ),
            (
                "16-log-line-narrow",
                480,
                log_lines(60),
                vec![Message::LaysOpenALine(58)],
            ),
            (
                "17-log-sought",
                960,
                log_lines(60),
                vec![Message::SearchesTheLog("sync".to_owned())],
            ),
            (
                "18-log-not-found",
                960,
                log_lines(60),
                vec![Message::SearchesTheLog("zzz".to_owned())],
            ),
            ("19-log-empty", 960, Vec::new(), Vec::new()),
        ] {
            let (mut window, _) = opened(width, lines, messages);

            self.takes(name, &mut window);
        }

        let (mut window, opening) = opened(720, Vec::new(), Vec::new());

        window.says(Message::Logged(
            opening,
            Told::Failed(Failure::Stopped { code: Some(1) }),
        ));
        self.takes("20-log-failed", &mut window);
    }

    fn takes_narrow(&self, widths: &[u32], tab: Who) {
        let program = |id: &str| Key::Program(id.to_owned());
        let states = [
            ("machine", Vec::new()),
            ("grown", vec![Message::Grows(Some(Resource::Graphics))]),
            (
                "cores",
                vec![
                    Message::Grows(Some(Resource::Processor)),
                    Message::ShowsEachCore(true),
                ],
            ),
            (
                "program",
                vec![
                    Message::Goes(Page::Task(program("heron"))),
                    Message::LaysOpen(tab),
                ],
            ),
            ("services", vec![Message::Goes(Page::Services)]),
            (
                "processes",
                vec![Message::Goes(Page::Processes), Message::LaysOpen(tab)],
            ),
            (
                "by-disk",
                vec![
                    Message::Goes(Page::Processes),
                    Message::SortsBy(Resource::Disk),
                ],
            ),
        ];

        for width in widths {
            for (name, messages) in &states {
                let mut window = self.open(|seen| seen);

                window.is_sized(*width, 480);

                for message in messages {
                    window.says(message.clone());
                }

                self.takes(&format!("8-{width}-{name}"), &mut window);
            }
        }
    }

    fn takes_all(&self) {
        let program = |id: &str| Key::Program(id.to_owned());
        let task = |id: &str| Message::Goes(Page::Task(program(id)));
        let tab = seen(Instant::now(), 0)
            .processes()
            .find(|process| process.who.pid == 4302)
            .unwrap()
            .who;

        self.after("1-machine", Vec::new());
        self.after("2-program", vec![task("heron"), Message::LaysOpen(tab)]);
        self.after("4-services", vec![Message::Goes(Page::Services)]);
        self.after(
            "6-processes",
            vec![Message::Goes(Page::Processes), Message::LaysOpen(tab)],
        );

        let mut window = self.open(|seen| seen);

        window.says(Message::Grows(Some(Resource::Memory)));
        window.says(Message::Lasts(Span::Minute));
        window.app_mut().pointed = Some((560.0, 280.0));
        window.says(Message::Lasts(Span::Minute));
        self.takes("3-grown", &mut window);

        self.after(
            "27-by-network",
            vec![
                Message::Goes(Page::Processes),
                Message::SortsBy(Resource::Network),
            ],
        );
        self.after(
            "28-network-of-a-program",
            vec![task("heron"), Message::SortsBy(Resource::Network)],
        );

        let mut window = self.open(|mut seen| {
            for task in &mut seen.tasks {
                task.numbers.network = 0.0;

                for process in &mut task.processes {
                    process.network = None;
                }
            }

            seen
        });

        window.app_mut().traffic.is_allowed = false;
        window.says(Message::Grows(Some(Resource::Network)));
        self.takes("29-network-off", &mut window);

        for (name, resource) in [
            ("10-processor", Resource::Processor),
            ("13-network", Resource::Network),
            ("12-graphics", Resource::Graphics),
        ] {
            self.after(name, vec![Message::Grows(Some(resource))]);
        }

        self.after(
            "11-cores",
            vec![
                Message::Grows(Some(Resource::Processor)),
                Message::ShowsEachCore(true),
            ],
        );

        let mut window = self.open(|mut seen| {
            for task in &mut seen.tasks {
                if task.key == Key::Program("darkroom".to_owned()) {
                    task.panes[0].is_hung = true;
                }
            }

            seen
        });

        window.says(task("darkroom"));
        self.takes("5-hung", &mut window);

        let mut window = self.window();

        window.says(Message::Seen(Box::new(Seen {
            is_measured: false,
            ..seen(Instant::now(), 0)
        })));
        self.takes("7-just-opened", &mut window);

        self.takes_narrow(&[720, 480], tab);
        self.takes_the_log();
        self.takes_the_threads(tab);
        self.takes_what_needs_the_password();

        let mut window = self.open(|seen| seen);

        window.is_sized(1920, 1000);
        self.takes("9-large", &mut window);
        window.says(Message::Goes(Page::Processes));
        self.takes("14-large-processes", &mut window);
    }
}

fn system_services() -> Vec<Service> {
    let service = |unit: &str, name: &str, standing, begins| Service {
        whose: Whose::TheSystems,
        unit: format!("{unit}.service"),
        name: name.to_owned(),
        standing,
        since: (standing == Standing::Runs).then_some(1_700_000_000_000_000),
        begins_with_the_session: begins,
    };

    vec![
        service("backup", "Nightly backup", Standing::HasFailed, Some(true)),
        service("cups", "CUPS Scheduler", Standing::Runs, Some(true)),
        service(
            "systemd-logind",
            "User Login Management",
            Standing::Runs,
            None,
        ),
        service("sshd", "OpenSSH Daemon", Standing::Rests, Some(true)),
    ]
}

fn log_lines(many: u32) -> Vec<Line> {
    const SAID: [(u8, &str); 6] = [
        (6, "Started Tidepool sync."),
        (6, "sync: 14 files compared, 2 sent, 0 received"),
        (5, "watching /home/someone/Pictures for changes"),
        (4, "sync: the server answered slowly, trying again in 30 s"),
        (
            3,
            "sync: could not upload \"Night trains to the coast, spring timetable and fares for groups.pdf\": the connection was reset by the other side after 4.2 MB of 18.7 MB",
        ),
        (6, "sync: done"),
    ];

    (0..many)
        .zip(SAID.into_iter().cycle())
        .map(|(number, (priority, said))| Line {
            at: Some(1_700_000_000_000_000 + u64::from(number) * 1_300_000),
            from: "tidepool[902]".into(),
            priority,
            text: said.to_owned(),
        })
        .collect()
}

#[test]
#[ignore = "needs a GPU"]
fn every_page_is_drawn_to_look_at() {
    let renderer = Renderer::open_to_draw().unwrap();
    let look = |name, appearance, text, language| Look {
        name,
        appearance,
        text,
        language,
    };

    fs::create_dir_all(INTO).unwrap();

    for look in [
        look("dark", Appearance::Dark, 1.0, Language::English),
        look("light", Appearance::Light, 1.0, Language::English),
        look("large", Appearance::Dark, 1.5, Language::English),
        look("right-to-left", Appearance::Dark, 1.0, Language::Arabic),
    ] {
        vde_words::settle(Some(look.language));

        Stage {
            renderer: &renderer,
            look,
        }
        .takes_all();
    }
}

#[test]
#[ignore = "needs a GPU"]
fn another_page_and_other_services_are_filmed_to_look_at() {
    const MOMENTS: [u64; 8] = [0, 8, 24, 40, 64, 96, 136, 200];

    let renderer = Renderer::open_to_draw().unwrap();
    let moments = MOMENTS.map(Duration::from_millis);

    fs::create_dir_all(INTO).unwrap();

    for (name, appearance) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
        let stage = Stage {
            renderer: &renderer,
            look: Look {
                name,
                appearance,
                text: 1.0,
                language: Language::English,
            },
        };

        for (film, before, pressed) in [
            ("services", Page::Machine, Message::Goes(Page::Services)),
            ("machine", Page::Processes, Message::Goes(Page::Machine)),
            (
                "the-systems",
                Page::Services,
                Message::ShowsTheServices(Shown::Of(Whose::TheSystems)),
            ),
        ] {
            let mut window = stage.open(|seen| seen);
            let mut reel = Film::of(&Motion::default());

            window.says(Message::Goes(before));
            window.rests(&mut reel);
            window.says(pressed);

            let pictures = window.filmed(&renderer, &mut reel, &moments, 4).unwrap();
            let path = Path::new(INTO).join(format!("film-{film}-{name}.png"));

            write_a_png(&pictures, File::create(path).unwrap()).unwrap();
        }
    }
}
