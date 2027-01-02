use std::{
    fs::{self, File},
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

use vde_load::{State, Thread, Who};
use vde_picture::write_a_png;
use vde_programs::own_icons;
use vde_toolkit::{
    App, Desk, Film, Offscreen, Pick,
    config::{Motion, Settings},
    render::Renderer,
    theme::Appearance,
    wayland::{Pointed, PointerButton},
    widgets::Shape,
};

use crate::{
    app::{Message, Page, Tasks},
    journal::{Failure, Line, Told},
    naming::Resource,
    people::SignedIn,
    roster::{Key, Seen},
    rows::{Sort, Subject},
    services::{Service, Shown, Standing, Whose},
    startup::Starter,
    tests::{seen, seen_with_many, seen_with_others, services},
};

const INTO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/look/tasks");
const SECONDS: u32 = 70;
const USUAL: (u32, u32) = (1000, 700);

struct Stage<'a> {
    renderer: &'a Renderer,
    name: &'static str,
    appearance: Appearance,
    text: f64,
    scale: f32,
}

impl Stage<'_> {
    fn window(&self) -> Offscreen<Tasks> {
        let mut settings = Settings {
            appearance: self.appearance,
            ..Settings::default()
        };

        settings.text.size = self.text;

        let measure = Offscreen::<Tasks>::measure_at(self.renderer, &settings, self.scale);
        let sign = |side| own_icons::drawn(own_icons::TASKS, side, None);
        let mut window = Offscreen::of(Tasks::default(), &settings, measure);

        window.app_mut().traffic.is_allowed = true;
        window.says(Message::Icons(sign(18), sign(128)));
        window.says(Message::Services(Whose::Yours, services().into()));
        window.says(Message::Services(
            Whose::TheSystems,
            system_services().into(),
        ));
        window.says(Message::StartupApps(starters().into()));
        window
    }

    fn open(&self, page: Page, change: impl Fn(Seen) -> Seen) -> Offscreen<Tasks> {
        let now = Instant::now();
        let mut window = self.window();

        window.says(Message::Goes(page));

        let seen_at = |second: u32| {
            let at = now
                .checked_sub(Duration::from_secs((SECONDS - second).into()))
                .unwrap_or(now);

            Message::Seen(Box::new(change(seen(at, second))))
        };
        let mut desk = Desk::default();

        for second in 0..SECONDS {
            window.app_mut().update(seen_at(second), &mut desk);
        }

        window.says(seen_at(SECONDS));

        window
    }

    fn takes(&self, name: &str, window: &mut Offscreen<Tasks>) {
        let pixels = window.pictured(self.renderer).unwrap();
        let path = Path::new(INTO).join(format!("{}-{name}.png", self.name));

        write_a_png(&pixels, File::create(path).unwrap()).unwrap();
    }

    fn after(&self, name: &str, page: Page, (width, height): (u32, u32), said: Vec<Message>) {
        let mut window = self.open(page, |seen| seen);

        window.is_sized(width, height);

        for message in said {
            window.says(message);
        }

        self.takes(name, &mut window);
    }

    fn takes_every_page(&self, size: (u32, u32), suffix: &str) {
        let heron = || Key::Program("heron".to_owned());
        let chosen = |window: &Offscreen<Tasks>, subject: &Subject| {
            Message::Picks(Pick::Only(window.app().rows.place_of(subject).unwrap()))
        };
        let pages = [
            ("details", Page::Details),
            ("memory", Page::Machine(Resource::Memory)),
            ("disk", Page::Machine(Resource::Disk)),
            ("network", Page::Machine(Resource::Network)),
            ("gpu", Page::Machine(Resource::Graphics)),
            ("cpu", Page::Machine(Resource::Processor)),
            ("startup", Page::Startup),
            ("services", Page::Services),
            ("properties", Page::Task(heron())),
        ];

        for (name, page) in pages {
            self.after(&format!("{name}{suffix}"), page, size, Vec::new());
        }

        self.after(
            &format!("cores{suffix}"),
            Page::Machine(Resource::Processor),
            size,
            vec![Message::ShowsEachCore(true)],
        );

        let mut window = self.open(Page::Processes, |seen| seen);

        window.is_sized(size.0, size.1);
        self.takes(&format!("processes{suffix}"), &mut window);
        window.says(chosen(&window, &Subject::Task(heron())));
        window.says(Message::Unfolds(Subject::Task(heron())));
        self.takes(&format!("unfolded{suffix}"), &mut window);

        let mut window = self.open(Page::Users, |mut seen| {
            seen.people = Arc::new([(1000, "mara".to_owned()), (1001, "jonas".to_owned())].into());

            for process in seen.tasks.iter_mut().flat_map(|task| &mut task.processes) {
                match &*process.name {
                    "tidepool" => process.person = 1001,
                    "vde-session" => process.person = 0,
                    _ => {}
                }
            }

            seen
        });

        window.is_sized(size.0, size.1);
        window.says(Message::SignedIn(Arc::new([
            SignedIn {
                person: 1000,
                name: "mara".to_owned(),
                is_locked: false,
            },
            SignedIn {
                person: 1001,
                name: "jonas".to_owned(),
                is_locked: true,
            },
        ])));
        window.says(Message::Unfolds(Subject::Person(1000)));
        self.takes(&format!("users{suffix}"), &mut window);
    }

    fn takes_the_rest(&self) {
        let heron = || Page::Task(Key::Program("heron".to_owned()));
        let leader = Who {
            pid: 4188,
            began: 7,
        };

        self.after("run", Page::Processes, USUAL, vec![Message::AsksWhatToRun]);
        self.after(
            "no-results",
            Page::Processes,
            USUAL,
            vec![Message::Searches("nothing of it".to_owned())],
        );
        self.after(
            "asks",
            Page::Processes,
            USUAL,
            vec![Message::AsksToEnd(Subject::Process(leader))],
        );
        self.after(
            "threads",
            heron(),
            USUAL,
            vec![
                Message::ShowsTheThreads(true),
                Message::Threads(leader, threads()),
            ],
        );
        self.after(
            "one",
            Page::One(leader),
            USUAL,
            vec![Message::Threads(leader, threads())],
        );
        self.after(
            "system-services",
            Page::Services,
            USUAL,
            vec![Message::ShowsTheServices(Shown::Of(Whose::TheSystems))],
        );

        let mut window = self.open(Page::Processes, |seen| seen);

        right_click(&mut window, "Heron");
        self.takes("right-click", &mut window);

        let mut window = self.open(Page::Services, |_| seen_with_others());

        window.says(Message::ShowsTheServices(Shown::OfOthers));
        self.takes("services-of-others", &mut window);

        let mut window = self.open(Page::Processes, |mut seen| {
            for task in &mut seen.tasks {
                match &task.key {
                    Key::Program(id) if id == "darkroom" => task.panes[0].is_hung = true,

                    Key::Program(id) if id == "tidepool" => {
                        task.processes[0].state = State::IsPaused;
                    }

                    Key::Program(id) if id == "clipwright" => task.processes[0].nice = 19,
                    _ => {}
                }
            }

            seen
        });

        self.takes("marks", &mut window);
        window.says(Message::Goes(Page::Task(Key::Program(
            "darkroom".to_owned(),
        ))));
        self.takes("hung", &mut window);

        let mut window = self.open(Page::Machine(Resource::Processor), |seen| seen);

        window.app_mut().pointed = Some((640.0, 300.0));
        window.says(Message::Lasts(crate::app::Span::Minute));
        self.takes("pointed", &mut window);

        let mut window = self.window();

        window.says(Message::Seen(Box::new(seen_with_many(Instant::now(), 4))));
        self.takes("full", &mut window);
        self.takes_the_log();
    }

    fn takes_the_log(&self) {
        for (name, lines, said) in [
            ("log", log_lines(60), Vec::new()),
            ("log-line", log_lines(60), vec![Message::LaysOpenALine(58)]),
            ("log-empty", Vec::new(), Vec::new()),
        ] {
            let mut window = self.open(Page::Services, |seen| seen);

            window.says(Message::ShowsTheLog(
                Whose::Yours,
                "tidepool.service".to_owned(),
            ));

            let opening = window.app().log.as_ref().unwrap().opening;

            window.says(Message::Logged(
                opening,
                if lines.is_empty() {
                    Told::Failed(Failure::Stopped { code: Some(1) })
                } else {
                    Told::Lines(lines)
                },
            ));

            for message in said {
                window.says(message);
            }

            self.takes(name, &mut window);
        }
    }
}

fn right_click(window: &mut Offscreen<Tasks>, told: &str) {
    let (x, y) = window
        .shapes()
        .iter()
        .find_map(|shape| match shape {
            Shape::Text { x, y, text, .. } if text.as_str() == told => Some((*x + 4.0, *y + 4.0)),
            _ => None,
        })
        .unwrap();

    let (x, y) = window.on_the_surface((x, y));

    window.points(Pointed::Moved { x, y });
    window.points(Pointed::Pressed {
        button: PointerButton::Right,
        at: 0,
    });
    window.points(Pointed::Released {
        button: PointerButton::Right,
    });
}

fn threads() -> Vec<Thread> {
    [
        (4302, "heron", State::Runs, 0.011),
        (4303, "Compositor", State::Rests, 0.004),
        (4304, "IOThread", State::Rests, 0.0),
        (4305, "Socket Thread", State::WaitsForADisk, 0.001),
        (4311, "Renderer", State::Runs, 0.002),
    ]
    .map(|(number, name, state, share)| Thread {
        number,
        name: name.to_owned(),
        state,
        processor: Some(share),
    })
    .to_vec()
}

fn starters() -> Vec<Starter> {
    [
        ("driftsync", "Driftsync", "driftsync --quiet", true),
        ("tidepool", "Tidepool", "tidepool --hidden", true),
        ("weather", "Weather", "weather --tray", false),
    ]
    .map(|(id, name, command, is_on)| Starter {
        id: id.to_owned(),
        name: name.to_owned(),
        command: command.to_owned(),
        is_on,
        picture: None,
    })
    .to_vec()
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

fn draws(
    (name, appearance, text): (&'static str, Appearance, f64),
    takes: impl FnOnce(&Stage<'_>),
) {
    let renderer = Renderer::open_to_draw().unwrap();

    fs::create_dir_all(INTO).unwrap();
    takes(&Stage {
        renderer: &renderer,
        name,
        appearance,
        text,
        scale: 1.0,
    });
}

#[test]
#[ignore = "needs a GPU"]
fn every_page_is_drawn_to_look_at() {
    draws(("dark", Appearance::Dark, 1.0), |stage| {
        stage.takes_every_page(USUAL, "");
    });
}

#[test]
#[ignore = "needs a GPU"]
fn every_page_of_a_narrow_window_is_drawn_to_look_at() {
    const NARROW: (u32, u32) = (560, 700);

    draws(("dark", Appearance::Dark, 1.0), |stage| {
        stage.takes_every_page(NARROW, "-narrow");
    });
}

#[test]
#[ignore = "needs a GPU"]
fn every_page_in_the_light_is_drawn_to_look_at() {
    draws(("light", Appearance::Light, 1.0), |stage| {
        stage.takes_every_page(USUAL, "");
    });
}

#[test]
#[ignore = "needs a GPU"]
fn every_page_with_large_text_is_drawn_to_look_at() {
    draws(("large", Appearance::Dark, 1.5), |stage| {
        stage.takes_every_page(USUAL, "");
    });
}

#[test]
#[ignore = "needs a GPU"]
fn what_comes_up_now_and_then_is_drawn_to_look_at() {
    draws(("dark", Appearance::Dark, 1.0), |stage| {
        stage.takes_the_rest()
    });
}

#[test]
#[ignore = "needs a GPU"]
fn the_small_graphs_are_drawn_to_look_at_on_every_screen() {
    let renderer = Renderer::open_to_draw().unwrap();

    fs::create_dir_all(INTO).unwrap();

    for (name, appearance) in [
        ("graphs-dark", Appearance::Dark),
        ("graphs-light", Appearance::Light),
    ] {
        for (suffix, scale) in [("100", 1.0_f32), ("125", 1.25), ("150", 1.5)] {
            let stage = Stage {
                renderer: &renderer,
                name,
                appearance,
                text: 1.0,
                scale,
            };
            let size = ((800.0 * scale) as u32, (640.0 * scale) as u32);

            stage.after(suffix, Page::Machine(Resource::Processor), size, Vec::new());
        }
    }
}

#[test]
#[ignore = "needs a GPU"]
fn what_moves_is_drawn_to_look_at_picture_by_picture() {
    const MOMENTS: [u64; 8] = [0, 8, 24, 40, 64, 96, 136, 200];

    let renderer = Renderer::open_to_draw().unwrap();
    let moments = MOMENTS.map(Duration::from_millis);
    let stage = Stage {
        renderer: &renderer,
        name: "film",
        appearance: Appearance::Dark,
        text: 1.0,
        scale: 1.0,
    };

    fs::create_dir_all(INTO).unwrap();

    let off = Motion {
        is_on: false,
        ..Motion::default()
    };
    let heron = || Key::Program("heron".to_owned());
    let chooses = |window: &Offscreen<Tasks>| {
        let heron = Subject::Task(heron());

        Message::Picks(Pick::Only(window.app().rows.place_of(&heron).unwrap()))
    };

    for (film, before) in [
        ("details", Page::Processes),
        ("properties", Page::Processes),
        ("unfolds", Page::Processes),
        ("chooses", Page::Processes),
        ("sorts", Page::Processes),
        ("graph", Page::Machine(Resource::Processor)),
    ] {
        for (suffix, motion) in [("", &Motion::default()), ("-off", &off)] {
            let mut window = stage.open(before.clone(), |seen| seen);
            let mut reel = Film::of(motion);

            if before == Page::Processes {
                let first = chooses(&window);

                window.says(first);
            }

            window.rests(&mut reel);

            let pressed = match film {
                "details" => Message::Goes(Page::Details),
                "properties" => Message::Goes(Page::Task(heron())),
                "unfolds" => Message::Unfolds(Subject::Task(heron())),
                "chooses" => Message::Picks(Pick::Only(1)),
                "sorts" => Message::SortsBy(Sort::Named),
                _ => Message::Goes(Page::Machine(Resource::Memory)),
            };

            window.says(pressed);

            let pictures = window.filmed(&renderer, &mut reel, &moments, 4).unwrap();
            let path = Path::new(INTO).join(format!("film-{film}{suffix}.png"));

            write_a_png(&pictures, File::create(path).unwrap()).unwrap();
        }
    }
}
