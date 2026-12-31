use std::{
    fs::{self, File},
    path::Path,
    time::{Duration, Instant},
};

use vde_load::Who;
use vde_picture::write_a_png;
use vde_programs::own_icons;
use vde_toolkit::{Offscreen, config::Settings, render::Renderer, theme::Appearance};
use vde_words::Language;

use crate::{
    app::{Message, Page, Span, Tasks},
    naming::Resource,
    roster::{Key, Seen},
    tests::{seen, services},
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

        window.says(Message::Icons(sign(18), sign(128)));
        window.says(Message::Services(services().into()));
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

        for (name, resource) in [
            ("10-processor", Resource::Processor),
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

        let mut window = self.open(|seen| seen);

        window.is_sized(1920, 1000);
        self.takes("9-large", &mut window);
        window.says(Message::Goes(Page::Processes));
        self.takes("14-large-processes", &mut window);
    }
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
        look("german", Appearance::Dark, 1.0, Language::German),
        look("polish", Appearance::Dark, 1.0, Language::Polish),
        look("arabic", Appearance::Dark, 1.0, Language::Arabic),
    ] {
        vde_words::settle(Some(look.language));

        Stage {
            renderer: &renderer,
            look,
        }
        .takes_all();
    }
}
