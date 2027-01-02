use std::{
    fs::{self, File},
    path::Path,
    time::{Duration, Instant},
};

use vde_connections::{
    bluetooth,
    joining::{Field, Told as Typed},
    network::{self, Air, Ending as Joined},
};
use vde_core::{Edge, Modifiers, Picture, Pixels, Secret, Size};
use vde_picture::write_a_png;
use vde_programs::{Entry, Group, Kind};
use vde_search::{Ending, Learned, OwnFile};
use vde_status::{
    Around, Battery, Bluetooth, BudPart, BudPlace, Buds, Charge, Device, Drive, Emblem, Image,
    Leaving, Light, Link, ListeningMode, Lock, Missed, Nearby, Network, NotJoined, Notice,
    OfADrive, Ongoing, Peer, Playing, Power, Radios, Sort, Sound, Told as Heard, Tunnel,
};
use vde_toolkit::{
    App, BESIDE_WHAT_IS_RAISED, Crew, Desk, DeskTile, Dock, Docked, Element, Half, Knob, Leaf,
    Offscreen, Peek, Place, Preview, Previews, Sign, Small, Tile, Told, Tone,
    config::{Part, Settings, Shows, StartButton, StartPlace},
    render::Renderer,
    theme::Appearance,
    wayland::{Bearing, FilmHere, FilmTime, Pointed, PointerButton, StuckKeys},
    widgets::Icon,
};
use vde_words::Language;

use crate::{
    Message, Panel, arranging,
    editing::Tab,
    faces::{Found, Known},
    films, missed, ongoing, plugged, quick, start,
    status::News,
    words,
};

const INTO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/h/pictures");
const LONG: u32 = 900;
const TALL: u32 = 560;
const PROGRAMS: [(&str, Group, [u8; 3]); 12] = [
    ("Files", Group::System, [0x5b, 0x8d, 0xd9]),
    ("Fiddle", Group::Media, [0xd9, 0x7a, 0x4a]),
    ("Text Editor", Group::Tools, [0x4c, 0xa8, 0x73]),
    ("Harbour", Group::Internet, [0x6b, 0x6b, 0x78]),
    ("Lantern", Group::Pictures, [0xc4, 0x9a, 0x3a]),
    ("Tide Tables", Group::Office, [0x3a, 0x9a, 0xc4]),
    ("Anchor", Group::Games, [0xa0, 0x5b, 0xd9]),
    ("Beacon", Group::Internet, [0xd9, 0x5b, 0x7a]),
    ("Compass", Group::Tools, [0x5b, 0xd9, 0xa0]),
    ("Drift", Group::Games, [0x8a, 0x8a, 0xd9]),
    ("Ferry", Group::Office, [0xd9, 0xc0, 0x5b]),
    ("Gull", Group::Media, [0x9a, 0xd9, 0x5b]),
];
const BEHIND: [u8; 4] = [0x6a, 0x58, 0x4c, 0xff];
const BEHIND_IN_THE_LIGHT: [u8; 4] = [0xd8, 0xc8, 0xb8, 0xff];

#[derive(Clone, Copy)]
struct Look {
    name: &'static str,
    appearance: Appearance,
    language: Language,
    edge: Edge,
    thickness: u32,
}

struct Stage<'a> {
    renderer: &'a Renderer,
    look: Look,
}

#[derive(Clone)]
struct Taskbar {
    edge: Edge,
    thickness: u32,
    room: f32,
    titles: Vec<&'static str>,
}

impl App for Taskbar {
    type Message = ();

    fn title(&self) -> String {
        String::new()
    }

    fn place(&self) -> Place {
        Place::Panel {
            edge: self.edge,
            thickness: self.thickness,
            bearing: Bearing::default(),
            yields: false,
        }
    }

    fn view(&self) -> Element<()> {
        let tile = |name: &str, colour, windows: usize| {
            Docked::Program(Box::new(Tile {
                key: name.to_owned(),
                name: name.to_owned(),
                shows_its_name: false,
                icon: Icon::Window,
                picture: Some(picture_of(&square(colour))),
                windows: (0..windows).map(|window| window.to_string()).collect(),
                is_chosen: windows > 0,
                is_put_away: false,
                is_beginning: false,
                asks_to_be_seen: false,
                is_hung: false,
                count: None,
                percent: None,
                means: None,
                another: None,
                menu: None,
                shuffled: None,
                peek: (windows > 0).then_some(Peek {
                    leaf: "windows",
                    chosen: (),
                }),
            }))
        };

        Element::from(Dock {
            thick: self.thickness as f32,
            edge: self.edge,
            parts: vec![
                tile("Editor", [0x5b, 0x8d, 0xd9], 0),
                tile("Web", [0xd9, 0x7a, 0x4a], 0),
                tile("Files", [0x4c, 0xa8, 0x73], self.titles.len()),
                tile("Terminal", [0x6b, 0x6b, 0x78], 0),
            ],
        })
    }

    fn leaf(&self, _: &str) -> Option<Leaf<()>> {
        const SIZES_OF_WINDOWS: [Size; 3] = [
            Size {
                width: 1096,
                height: 712,
            },
            Size {
                width: 1920,
                height: 1032,
            },
            Size {
                width: 560,
                height: 640,
            },
        ];

        let windows = self
            .titles
            .iter()
            .enumerate()
            .map(|(at, title)| Preview {
                window: at.to_string(),
                title: (*title).to_owned(),
                size: SIZES_OF_WINDOWS[at % SIZES_OF_WINDOWS.len()],
                picture: Some(picture_of(&square([0x4c, 0xa8, 0x73]))),
                is_in_front: at == 0,
                is_put_away: at == 2,
                brought: (),
                closed: (),
                menu: None,
            })
            .collect();

        Some(
            Previews {
                is_upright: matches!(self.edge, Edge::Left | Edge::Right),
                room: self.room,
                windows,
            }
            .into_leaf(),
        )
    }

    fn update(&mut self, (): (), _: &mut Desk<()>) {}
}

impl Stage<'_> {
    fn settings(&self) -> Settings {
        let mut settings = Settings {
            appearance: self.look.appearance,
            language: Some(self.look.language),
            ..Settings::default()
        };

        settings.panel.edge = self.look.edge;
        settings.panel.thickness = self.look.thickness;
        settings.panel.pinned = ["files", "editor", "terminal"].map(str::to_owned).into();
        settings
    }

    const fn is_upright(&self) -> bool {
        matches!(self.look.edge, Edge::Left | Edge::Right)
    }

    fn screen(&self) -> (u32, u32) {
        if self.is_upright() {
            (520, 760)
        } else {
            (LONG, TALL)
        }
    }

    fn bar(&self, settings: Settings) -> Offscreen<Panel> {
        let measure = Offscreen::<Panel>::measure_of(self.renderer, &settings);
        let thick = settings.panel.thick();
        let (width, height) = self.screen();

        vde_words::settle(settings.language);

        let panel = Panel::new(settings.clone(), Crew::default(), None, None, None);
        let mut bar = Offscreen::of(panel, &settings, measure);

        if self.is_upright() {
            bar.is_sized(thick, height);
        } else {
            bar.is_sized(width, thick);
        }

        bar.raises_what_opens();
        fill(&mut bar);
        bar
    }

    fn takes(&self, name: &str, bar: &mut Offscreen<Panel>) {
        let strip = bar.pictured(self.renderer).unwrap();
        let mut screen = self.behind(&strip);

        let Size { width, height } = screen.size;
        let factor = self.factor_of(&strip);
        let pixels = |length: f32| (length * factor).round() as i32;

        let at = match self.look.edge {
            Edge::Bottom => (0, height - strip.size.height),
            Edge::Right => (width - strip.size.width, 0),
            Edge::Top | Edge::Left => (0, 0),
        };

        laid_over(&mut screen, &strip, at);

        let is_a_leaf = name.starts_with("arranging");

        if let (Some(card), Some(raised)) =
            (bar.raised(), bar.pictured_raised(self.renderer).unwrap())
        {
            let beside = BESIDE_WHAT_IS_RAISED;
            let held = |at: i32, length: i32, most: i32| {
                at.clamp(-beside, (most - length + beside).max(-beside))
            };
            let under = at.1 + pixels(card.y);
            let tall = pixels(card.height);

            let top = if under + tall > height {
                under - tall
            } else {
                under
            };
            let at = if is_a_leaf {
                self.beside_the_bar(
                    (width, height),
                    (pixels(card.width), tall),
                    (strip.size.width, strip.size.height),
                )
            } else {
                (
                    held(at.0 + pixels(card.x) - beside, raised.size.width, width),
                    held(top - beside, raised.size.height, height),
                )
            };

            laid_over(&mut screen, &raised, at);
        }

        let path = Path::new(INTO).join(format!("{}-{name}.png", self.look.name));

        write_a_png(&screen, File::create(path).unwrap()).unwrap();
    }

    fn factor_of(&self, strip: &Pixels) -> f32 {
        let (width, height) = self.screen();

        if self.is_upright() {
            strip.size.height as f32 / height as f32
        } else {
            strip.size.width as f32 / width as f32
        }
    }

    fn behind(&self, strip: &Pixels) -> Pixels {
        let factor = self.factor_of(strip);
        let (width, height) = self.screen();

        let size = Size {
            width: (width as f32 * factor).round() as i32,
            height: (height as f32 * factor).round() as i32,
        };
        let behind = if self.look.appearance == Appearance::Light {
            BEHIND_IN_THE_LIGHT
        } else {
            BEHIND
        };

        Pixels {
            size,
            bytes: behind.repeat((size.width * size.height) as usize),
        }
    }

    fn beside_the_bar(
        &self,
        (width, height): (i32, i32),
        (wide, tall): (i32, i32),
        (across, down): (i32, i32),
    ) -> (i32, i32) {
        const GAP: i32 = 8;

        let (x, y) = match self.look.edge {
            Edge::Bottom => ((width - wide) / 2, height - down - GAP - tall),
            Edge::Top => ((width - wide) / 2, down + GAP),
            Edge::Left => (across + GAP, (height - tall) / 2),
            Edge::Right => (width - across - GAP - wide, (height - tall) / 2),
        };

        (x - BESIDE_WHAT_IS_RAISED, y - BESIDE_WHAT_IS_RAISED)
    }

    fn takes_the_windows(&self, name: &str, titles: &[&'static str]) {
        let (width, height) = self.screen();
        let settings = self.settings();
        let measure = Offscreen::<Taskbar>::measure_of(self.renderer, &settings);
        let thick = settings.panel.thick();

        let app = Taskbar {
            edge: self.look.edge,
            thickness: thick,
            room: if self.is_upright() { height } else { width } as f32,
            titles: titles.to_vec(),
        };

        vde_words::settle(settings.language);

        let mut bar = Offscreen::of(app, &settings, measure);

        if self.is_upright() {
            bar.is_sized(thick, height);
        } else {
            bar.is_sized(width, thick);
        }

        bar.raises_what_opens();

        let tile = bar.lies_at("Files").unwrap();
        let at = Pointed::Moved {
            x: f64::from(tile.x + tile.width / 2.0),
            y: f64::from(tile.y + tile.height / 2.0),
        };

        bar.points(at);
        bar.points(at);
        bar.waits(Duration::from_millis(500));

        let card = bar.raised().unwrap();
        let strip = bar.pictured(self.renderer).unwrap();
        let raised = bar.pictured_raised(self.renderer).unwrap().unwrap();

        let is_leftward = self.look.language == Language::Arabic;
        let along = if self.is_upright() {
            tile.y + tile.height / 2.0 - card.height / 2.0
        } else if is_leftward {
            width as f32 - tile.x - tile.width / 2.0 - card.width / 2.0
        } else {
            tile.x + tile.width / 2.0 - card.width / 2.0
        };

        let most = if self.is_upright() {
            height as f32 - card.height
        } else {
            width as f32 - card.width
        };
        let mut screen = self.behind(&strip);
        let factor = self.factor_of(&strip);
        let pixels = |length: f32| (length * factor).round() as i32;
        let Size { width, height } = screen.size;

        let along = pixels(along.clamp(6.0, most.max(6.0) - 6.0));
        let across = pixels(thick as f32 + 8.0);
        let (wide, tall) = (pixels(card.width), pixels(card.height));
        let beside = BESIDE_WHAT_IS_RAISED;

        let (strip_at, leaf_at) = match self.look.edge {
            Edge::Bottom => (
                (0, height - strip.size.height),
                (along, height - across - tall),
            ),
            Edge::Top => ((0, 0), (along, across)),
            Edge::Left => ((0, 0), (across, along)),
            Edge::Right => (
                (width - strip.size.width, 0),
                (width - across - wide, along),
            ),
        };

        laid_over(&mut screen, &strip, strip_at);
        laid_over(
            &mut screen,
            &raised,
            (leaf_at.0 - beside, leaf_at.1 - beside),
        );

        let path = Path::new(INTO).join(format!("{}-windows-{name}.png", self.look.name));

        write_a_png(&screen, File::create(path).unwrap()).unwrap();
    }

    fn takes_the_arranging(&self) {
        let mut settings = self.settings();

        settings
            .panel
            .parts
            .retain(|part| *part != Part::Clipboard && *part != Part::Day);

        let mut bar = self.bar(settings.clone());

        bar.says(Message::Parts(arranging::Asked::Begin));
        self.takes("arranging", &mut bar);

        for (name, asked) in [
            ("arranging-part", arranging::Asked::Pressed(Part::Windows)),
            ("arranging-look", arranging::Asked::Turned(Tab::Look)),
            (
                "arranging-behavior",
                arranging::Asked::Turned(Tab::Behavior),
            ),
            ("arranging-icons", arranging::Asked::Turned(Tab::Icons)),
        ] {
            let mut bar = self.bar(settings.clone());

            bar.says(Message::Parts(arranging::Asked::Begin));
            bar.says(Message::Parts(asked));
            self.takes(name, &mut bar);
        }

        let middle = |at: vde_toolkit::widgets::Rect| {
            (
                f64::from(at.x + at.width / 2.0),
                f64::from(at.y + at.height / 2.0),
            )
        };
        let points = |bar: &mut Offscreen<Panel>, (x, y)| bar.points(Pointed::Moved { x, y });
        let clock = bar.lies_at(arranging::name_of(Part::Time)).unwrap();

        let (x, y) = middle(clock);

        points(&mut bar, (x, y));
        points(&mut bar, (x + 2.0, y + 2.0));
        self.takes("arranging-pointed", &mut bar);

        let start = bar.lies_at(arranging::name_of(Part::Start)).unwrap();

        bar.points(Pointed::Pressed {
            button: PointerButton::Left,
            at: 0,
        });
        points(&mut bar, (x - 12.0, y - 12.0));
        points(&mut bar, middle(start));
        points(&mut bar, middle(start));
        self.takes("arranging-dragging", &mut bar);

        let beside = bar.lies_at(arranging::name_of(Part::Clipboard)).unwrap();

        points(&mut bar, middle(beside));
        self.takes("arranging-dragged-off", &mut bar);

        let mut bar = self.bar(Settings {
            panel: vde_toolkit::config::Panel {
                parts: Vec::new(),
                ..settings.panel
            },
            ..settings
        });

        bar.says(Message::Parts(arranging::Asked::Begin));
        self.takes("arranging-empty", &mut bar);
    }

    fn takes_the_menu(&self) {
        let mut bar = self.bar(self.settings());
        let (width, height) = self.screen();
        let thick = f64::from(self.settings().panel.thick());

        let (x, y) = if self.is_upright() {
            (thick / 2.0, f64::from(height) * 0.36)
        } else {
            (f64::from(width) / 2.0, thick / 2.0)
        };

        bar.points(Pointed::Moved { x, y });
        bar.points(Pointed::Pressed {
            button: PointerButton::Right,
            at: 0,
        });
        bar.points(Pointed::Released {
            button: PointerButton::Right,
        });
        self.takes("menu", &mut bar);
    }

    fn takes_what_sticks(&self) {
        let mut bar = self.bar(self.settings());

        bar.says(Message::Stuck(StuckKeys {
            once: Modifiers::CONTROL | Modifiers::SHIFT,
            until_struck_again: Modifiers::SUPER,
        }));
        bar.waits(Duration::from_secs(1));
        self.takes("sticks", &mut bar);
    }

    fn takes_what_is_recorded_and_shared(&self) {
        let share = |number, program: &str| FilmHere {
            number,
            is_a_recording: false,
            program: program.to_owned(),
            time: None,
        };
        let mut bar = self.bar(self.settings());

        bar.says(Message::Films(films::Asked::Told(vec![
            FilmHere {
                number: 1,
                is_a_recording: true,
                program: String::new(),
                time: Some(FilmTime {
                    ran: Duration::from_secs(754),
                    since: None,
                }),
            },
            share(2, "Discord"),
        ])));
        bar.waits(Duration::from_secs(1));
        self.takes("recorded-and-shared-paused", &mut bar);
        bar.says(Message::Films(films::Asked::Told(vec![
            FilmHere {
                number: 1,
                is_a_recording: true,
                program: String::new(),
                time: Some(FilmTime {
                    ran: Duration::from_secs(754),
                    since: Some(Instant::now()),
                }),
            },
            share(2, "Discord"),
        ])));
        bar.waits(Duration::from_secs(1));
        self.takes("recorded-and-shared", &mut bar);
    }

    fn takes_the_shelf(&self) {
        let mut settings = self.settings();

        settings.panel.show("sync", Shows::BehindTheArrow);

        let mut bar = self.bar(settings.clone());

        self.takes("shelf-shut", &mut bar);
        bar.says(Message::Unfold(true));
        self.takes("shelf-open", &mut bar);

        let mut bar = self.bar(settings);

        let at = bar.lies_at("Parley").unwrap();
        let (x, y) = (
            f64::from(at.x + at.width / 2.0),
            f64::from(at.y + at.height / 2.0),
        );

        let along = |by: f64| {
            if self.is_upright() {
                (x, y + by)
            } else {
                (x + by, y)
            }
        };
        let points = |bar: &mut Offscreen<Panel>, (x, y)| bar.points(Pointed::Moved { x, y });

        points(&mut bar, (x, y));
        bar.points(Pointed::Pressed {
            button: PointerButton::Left,
            at: 0,
        });
        points(&mut bar, along(12.0));

        let arrow = bar.lies_at(words::show_what_is_put_away()).unwrap();

        points(
            &mut bar,
            (
                f64::from(arrow.x + arrow.width / 2.0),
                f64::from(arrow.y + arrow.height / 2.0),
            ),
        );
        self.takes("shelf-dragging", &mut bar);
    }
}

fn square(colour: [u8; 3]) -> Image {
    const SIDE: i32 = 48;
    const CUT: i32 = 10;

    let [red, green, blue] = colour;

    let bytes = (0..SIDE)
        .flat_map(|y| (0..SIDE).map(move |x| (x, y)))
        .flat_map(|(x, y)| {
            let is_inside = x.min(SIDE - 1 - x) + y.min(SIDE - 1 - y) >= CUT;

            if is_inside {
                [blue, green, red, 255]
            } else {
                [0; 4]
            }
        })
        .collect();

    Image {
        width: SIDE,
        height: SIDE,
        bytes,
    }
}

fn picture_of(image: &Image) -> Picture {
    Picture::from(Pixels {
        size: Size {
            width: image.width,
            height: image.height,
        },
        bytes: image.bytes.clone(),
    })
}

fn emblem(id: &str, name: &str, colour: [u8; 3]) -> Emblem {
    Emblem {
        key: id.to_owned(),
        id: id.to_owned(),
        name: name.to_owned(),
        image: Some(square(colour)),
        ..Emblem::default()
    }
}

fn fill(bar: &mut Offscreen<Panel>) {
    let panel = bar.app_mut();

    panel.now = "2026-03-14T10:42[UTC]".parse().unwrap();
    panel.task_managers = vec![vde_programs::Entry::of_a_command(
        "btop".to_owned(),
        "btop".to_owned(),
    )];
    panel.shelf.learn(vec![
        emblem("chat", "Parley", [0x5b, 0x8d, 0xd9]),
        emblem("sync", "Cloud folder", [0x4c, 0xa8, 0x73]),
        emblem("music", "Jukebox", [0xd9, 0x7a, 0x4a]),
    ]);

    for news in [
        News::Sound(Some(Sound {
            outputs: vec![Device {
                name: "Speakers".to_owned(),
                share: 0.6,
                is_chosen: true,
                ..Device::default()
            }],
            ..Sound::default()
        })),
        News::Network(Some(Network {
            link: Link::Wireless { strength: 80 },
            name: "Cabin".to_owned(),
            reaches_the_internet: true,
            radios: Radios::default(),
        })),
        News::Battery(Some(Battery {
            share: 0.7,
            power: Power::Drains,
            lasts: None,
        })),
    ] {
        bar.says(Message::Heard(news));
    }

    bar.says(Message::Missed(missed::Asked::Heard(Some(Missed {
        count: 3,
        notices: Vec::new(),
    }))));
}

fn laid_over(screen: &mut Pixels, part: &Pixels, (left, top): (i32, i32)) {
    for y in 0..part.size.height {
        for x in 0..part.size.width {
            let (to_x, to_y) = (left + x, top + y);

            if to_x < 0 || to_y < 0 || to_x >= screen.size.width || to_y >= screen.size.height {
                continue;
            }

            let from = ((y * part.size.width + x) * 4) as usize;
            let to = ((to_y * screen.size.width + to_x) * 4) as usize;
            let left_of_what_is_below = 255 - u32::from(part.bytes[from + 3]);

            for channel in 0..4 {
                let below = u32::from(screen.bytes[to + channel]) * left_of_what_is_below / 255;

                screen.bytes[to + channel] =
                    (u32::from(part.bytes[from + channel]) + below).min(255) as u8;
            }
        }
    }
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn the_taskbar_is_drawn_in_every_look() {
    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();

    for (name, appearance, language, edge) in [
        ("dark", Appearance::Dark, Language::English, Edge::Bottom),
        ("light", Appearance::Light, Language::English, Edge::Bottom),
        (
            "right-to-left",
            Appearance::Dark,
            Language::Arabic,
            Edge::Bottom,
        ),
        ("upright", Appearance::Dark, Language::English, Edge::Left),
    ] {
        let stage = Stage {
            renderer: &renderer,
            look: Look {
                name,
                appearance,
                language,
                edge,
                thickness: 48,
            },
        };

        stage.takes_the_menu();
        stage.takes_what_sticks();
        stage.takes_what_is_recorded_and_shared();
        stage.takes_the_shelf();
        stage.takes_the_arranging();
    }

    for (name, edge, thickness) in [
        ("top", Edge::Top, 48),
        ("right", Edge::Right, 48),
        ("slim", Edge::Bottom, 36),
        ("extra-large", Edge::Bottom, 76),
    ] {
        let stage = Stage {
            renderer: &renderer,
            look: Look {
                name,
                appearance: Appearance::Dark,
                language: Language::English,
                edge,
                thickness,
            },
        };

        stage.takes_the_arranging();
    }
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn the_windows_of_a_button_are_drawn_in_every_look() {
    const TITLES: [&str; 3] = [
        "Home",
        "Holiday pictures from the mountains and the sea",
        "Music",
    ];
    const IN_ARABIC: [&str; 3] = ["المنزل", "صور العطلة من الجبال والبحر", "الموسيقى"];

    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();

    for (name, appearance, language, edge, thickness) in [
        (
            "dark",
            Appearance::Dark,
            Language::English,
            Edge::Bottom,
            48,
        ),
        (
            "light",
            Appearance::Light,
            Language::English,
            Edge::Bottom,
            48,
        ),
        (
            "right-to-left",
            Appearance::Dark,
            Language::Arabic,
            Edge::Bottom,
            48,
        ),
        (
            "upright",
            Appearance::Dark,
            Language::English,
            Edge::Left,
            48,
        ),
        (
            "upright-light",
            Appearance::Light,
            Language::English,
            Edge::Right,
            48,
        ),
        ("top", Appearance::Dark, Language::English, Edge::Top, 36),
    ] {
        let stage = Stage {
            renderer: &renderer,
            look: Look {
                name,
                appearance,
                language,
                edge,
                thickness,
            },
        };
        let titles = if language == Language::Arabic {
            IN_ARABIC
        } else {
            TITLES
        };

        let many: Vec<&str> = titles.into_iter().cycle().take(5).collect();
        let very_many: Vec<&str> = titles.into_iter().cycle().take(16).collect();

        stage.takes_the_windows("one", &titles[..1]);
        stage.takes_the_windows("three", &titles);
        stage.takes_the_windows("many", &many);
        stage.takes_the_windows("very-many", &very_many);
    }
}

fn letters(bar: &mut Offscreen<Panel>, language: Language) {
    let square_of = |colour| Some(square(colour));
    let notice = |id, program: &str, summary: &str, body: &str| Notice {
        id,
        program: program.to_owned(),
        summary: summary.to_owned(),
        body: body.to_owned(),
        came: 1_773_480_000,
        ..Notice::default()
    };
    let [
        chat,
        mira,
        asked,
        reply,
        power,
        battery,
        plug,
        mail,
        tickets,
        train,
    ] = match language {
        Language::Arabic => [
            "محادثة",
            "ميرا",
            "هل ستأتي إلى الميناء الليلة؟",
            "رد على ميرا",
            "الطاقة",
            "البطارية ضعيفة",
            "صِل الحاسوب بالكهرباء.",
            "البريد",
            "التذاكر",
            "يغادر قطارك الساعة ١٨:٠٤.",
        ],
        _ => [
            "Parley",
            "Mira",
            "Are you still coming to the harbour tonight?",
            "Reply to Mira",
            "Power",
            "Battery low",
            "Plug the computer in.",
            "Mail",
            "Tickets",
            "Your train leaves at 18:04.",
        ],
    };

    let notices = vec![
        Notice {
            is_urgent: true,
            ..notice(1, power, battery, plug)
        },
        Notice {
            badge: square_of([0x4c, 0xa8, 0x73]),
            ..notice(2, mail, tickets, train)
        },
        Notice {
            badge: square_of([0x5b, 0x8d, 0xd9]),
            reply: Some(reply.to_owned()),
            ..notice(3, chat, mira, asked)
        },
    ];

    bar.says(Message::Missed(missed::Asked::Heard(Some(Missed {
        count: notices.len(),
        notices,
    }))));
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn the_notification_centre_is_drawn_in_every_look() {
    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();

    for (name, appearance, language) in [
        ("dark", Appearance::Dark, Language::English),
        ("light", Appearance::Light, Language::English),
        ("right-to-left", Appearance::Dark, Language::Arabic),
    ] {
        let stage = Stage {
            renderer: &renderer,
            look: Look {
                name,
                appearance,
                language,
                edge: Edge::Bottom,
                thickness: 48,
            },
        };
        let mut bar = stage.bar(stage.settings());

        letters(&mut bar, language);

        let bell = bar.lies_at(&words::missed(3)).unwrap();
        let at = (
            f64::from(bell.x + bell.width / 2.0),
            f64::from(bell.y + bell.height / 2.0),
        );

        bar.hangs_a_card(at);
        bar.waits(Duration::from_secs(2));
        stage.takes("bell-would-take-it", &mut bar);
        bar.hangs_a_card((-1.0, -1.0));

        let click = |bar: &mut Offscreen<Panel>, (x, y): (f64, f64)| {
            bar.points(Pointed::Moved { x, y });
            bar.points(Pointed::Pressed {
                button: PointerButton::Left,
                at: 0,
            });
        };

        click(&mut bar, at);
        bar.points(Pointed::Released {
            button: PointerButton::Left,
        });
        bar.says(Message::Missed(missed::Asked::Write(
            3,
            match language {
                Language::Arabic => "أنا في الطريق",
                _ => "On my way",
            }
            .to_owned(),
        )));
        bar.waits(Duration::from_secs(2));
        stage.takes("centre", &mut bar);

        let card = bar.raised().unwrap();
        let middle = card.x + card.width / 2.0;
        let along = if language == Language::Arabic {
            LONG as f32 - middle
        } else {
            middle
        };

        let from = (f64::from(along), f64::from(card.y) + 100.0);

        click(&mut bar, from);
        bar.points(Pointed::Moved {
            x: from.0 + 100.0,
            y: from.1,
        });
        bar.waits(Duration::from_secs(2));
        stage.takes("centre-swiped", &mut bar);
    }
}

struct Card {
    air: Air,
    network: Network,
    is_of_the_cable: bool,
}

impl App for Card {
    type Message = network::Asked;

    fn title(&self) -> String {
        String::new()
    }

    fn view(&self) -> Element<network::Asked> {
        if self.is_of_the_cable {
            return self.air.tunnels_page(
                Some(&self.network),
                true,
                network::Asked::NotNow,
                network::Asked::NotNow,
            );
        }

        self.air.page(
            Some(&self.network),
            network::Asked::NotNow,
            network::Asked::NotNow,
        )
    }

    fn update(&mut self, asked: network::Asked, desk: &mut Desk<network::Asked>) {
        self.air.take(asked, &desk.post());
    }
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn the_card_of_the_network_is_drawn_in_every_look() {
    const WIDE: u32 = 372;

    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();
    let around = Around {
        has_an_antenna: true,
        is_on: true,
        networks: vec![
            Nearby::unknown("Maple Street", 88, Lock::Password),
            Nearby::unknown("eduroam", 71, Lock::Account),
            Nearby::unknown("Research lab", 62, Lock::StrongAccount),
            Nearby::unknown(
                "Guest of the café on the corner with a long name",
                44,
                Lock::Open,
            ),
        ],
        cabled: vec![Nearby::by_cable("Desk")],
        tunnels: vec![Tunnel::unknown("Office")],
        ..Around::default()
    };
    let desk = Nearby::by_cable("Desk");
    let eduroam = Nearby::unknown("eduroam", 71, Lock::Account);
    let typed = |field, text: &str| network::Asked::Told(Typed::Typed(field, text.to_owned()));
    let password = || network::Asked::Told(Typed::Password(Secret::of("a password")));
    let refused = |nearby: &Nearby, account: Option<&str>, why: &str| {
        network::Asked::Ended(Joined::TurnedAway {
            nearby: Box::new(nearby.clone()),
            account: account.map(str::to_owned),
            why: why.to_owned(),
        })
    };
    let maple = Nearby::unknown("Maple Street", 88, Lock::Password);

    for (look, appearance, language) in [
        ("dark", Appearance::Dark, Language::English),
        ("light", Appearance::Light, Language::English),
        ("right-to-left", Appearance::Dark, Language::Arabic),
    ] {
        let settings = Settings {
            appearance,
            language: Some(language),
            ..Settings::default()
        };

        vde_words::settle(settings.language);

        let of_the_password = NotJoined::TurnedAway {
            name: maple.name.clone(),
        };
        let of_the_account = NotJoined::AccountTurnedAway {
            name: eduroam.name.clone(),
            identity: String::new(),
        };
        let of_the_cable = NotJoined::AccountTurnedAway {
            name: desk.name.clone(),
            identity: String::new(),
        };

        for (scene, asked) in [
            ("list", Vec::new()),
            (
                "password",
                vec![network::Asked::Join(Box::new(maple.clone()))],
            ),
            (
                "password-again",
                vec![
                    refused(&maple, None, &of_the_password.to_string()),
                    network::Asked::Typed(Secret::of("a password")),
                ],
            ),
            (
                "account-again",
                vec![
                    refused(
                        &eduroam,
                        Some("a.person@example.edu"),
                        &of_the_account.to_string(),
                    ),
                    network::Asked::Typed(Secret::of("a password")),
                ],
            ),
            (
                "cabled-again",
                vec![
                    refused(&desk, Some("a.person"), &of_the_cable.to_string()),
                    network::Asked::Typed(Secret::of("a password")),
                ],
            ),
            (
                "hidden",
                vec![
                    network::Asked::JoinHidden,
                    typed(Field::Name, "Cellar"),
                    password(),
                ],
            ),
            (
                "account",
                vec![
                    network::Asked::Join(Box::new(eduroam.clone())),
                    typed(Field::Identity, "a.person@example.edu"),
                    password(),
                ],
            ),
        ] {
            let card = Card {
                air: Air::default(),
                network: Network {
                    link: Link::Cut,
                    ..Network::default()
                },
                is_of_the_cable: scene == "cabled-again",
            };
            let measure = Offscreen::<Card>::measure_of(&renderer, &settings);

            let mut window = Offscreen::of(card, &settings, measure);

            window.is_sized(WIDE, 560);
            window.says(network::Asked::Heard(Some(around.clone())));

            for asked in asked {
                window.says(asked);
            }

            window.waits(Duration::from_secs(2));

            let pixels = window.pictured(&renderer).unwrap();
            let path = Path::new(INTO).join(format!("{look}-card-{scene}.png"));

            write_a_png(&pixels, File::create(path).unwrap()).unwrap();
        }
    }
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn the_ways_of_leaving_with_another_person_are_drawn_in_every_look() {
    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();

    for (name, appearance, language) in [
        ("dark", Appearance::Dark, Language::English),
        ("light", Appearance::Light, Language::English),
        ("right-to-left", Appearance::Dark, Language::Arabic),
    ] {
        let stage = Stage {
            renderer: &renderer,
            look: Look {
                name,
                appearance,
                language,
                edge: Edge::Bottom,
                thickness: 48,
            },
        };
        let menu = || {
            let mut settings = stage.settings();

            settings.start.height = 420;

            let mut bar = stage.bar(settings);
            let learned = |learned| Message::Start(start::Asked::Learned(learned));

            bar.raises(start::NAME);
            bar.says(learned(Learned::Ends(Leaving::ALL.to_vec())));
            bar.says(learned(Learned::MaySwitchPerson(true)));
            bar.says(learned(Learned::OthersAreIn(true)));
            bar
        };

        let mut bar = menu();

        bar.waits(Duration::from_secs(2));
        stage.takes("power", &mut bar);

        let mut bar = menu();
        let ending = Ending::Machine(Leaving::TurnOff);

        bar.says(Message::Start(start::Asked::End(Some(ending))));
        bar.waits(Duration::from_secs(2));
        stage.takes("turn-off-with-others", &mut bar);
    }
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn what_goes_on_and_what_is_plugged_in_are_drawn_in_every_look() {
    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();

    for (name, appearance, language) in [
        ("dark", Appearance::Dark, Language::English),
        ("light", Appearance::Light, Language::English),
        ("right-to-left", Appearance::Dark, Language::Arabic),
    ] {
        let stage = Stage {
            renderer: &renderer,
            look: Look {
                name,
                appearance,
                language,
                edge: Edge::Bottom,
                thickness: 48,
            },
        };
        let copying = Ongoing {
            number: 1,
            what: vde_words::common::files().to_owned(),
            about: "2.1 GB / 4.8 GB".to_owned(),
            share: Some(0.42),
            can_be_stopped: true,
            ..Ongoing::default()
        };
        let formatting = Ongoing {
            number: 2,
            share: None,
            about: String::new(),
            can_be_stopped: false,
            ..copying.clone()
        };
        let sticks = [("/dev/sdy1", 32_000_000_000), ("/dev/sdz1", 8_000_000_000)]
            .map(|(device, size)| Drive::stick(device, size));

        let mut bar = stage.bar(stage.settings());

        bar.says(Message::Ongoing(ongoing::Asked::Told(vec![
            copying.clone(),
            formatting,
        ])));
        bar.raises(ongoing::NAME);
        bar.waits(Duration::from_secs(2));
        stage.takes("going-on", &mut bar);

        let mut bar = stage.bar(stage.settings());

        bar.says(Message::Plugged(plugged::Asked::Told(OfADrive::All(
            sticks.clone().into(),
        ))));

        bar.raises(plugged::NAME);
        bar.waits(Duration::from_secs(2));
        bar.says(Message::Plugged(plugged::Asked::Told(OfADrive::LetGo(
            sticks[1].clone(),
        ))));
        stage.takes("plugged-in", &mut bar);

        let mut bar = stage.bar(stage.settings());

        bar.says(Message::Ongoing(ongoing::Asked::Told(vec![copying])));
        bar.raises(start::NAME);
        bar.says(Message::Start(start::Asked::End(Some(Ending::LogOut))));
        bar.waits(Duration::from_secs(2));
        stage.takes("leaving", &mut bar);
    }
}

#[test]
#[ignore = "draws the start menu in every state, to be looked at"]
fn the_start_is_drawn_in_every_state() {
    let renderer = Renderer::open_to_draw().unwrap();

    for (name, appearance, language) in [
        ("dark", Appearance::Dark, Language::English),
        ("light", Appearance::Light, Language::English),
        ("right-to-left", Appearance::Dark, Language::Arabic),
    ] {
        let stage = Stage {
            renderer: &renderer,
            look: Look {
                name,
                appearance,
                language,
                edge: Edge::Bottom,
                thickness: 46,
            },
        };

        for (scene, asked) in [
            ("start-usual", None),
            ("start-all", Some(start::Asked::Shown(start::Pane::All))),
            ("start-sought", Some(start::Asked::Typed("fi".to_owned()))),
        ] {
            let mut settings = stage.settings();

            settings.start.pinned = PROGRAMS[..6]
                .iter()
                .map(|(name, ..)| name.to_lowercase())
                .collect();

            settings
                .start
                .buttons
                .retain(|button| *button != StartButton::Power);

            let mut bar = stage.bar(settings);

            bar.raises(start::NAME);
            bar.says(Message::Found(Found::All(
                PROGRAMS
                    .iter()
                    .map(|(name, group, colour)| program(name, *group, *colour))
                    .collect(),
            )));
            bar.waits(Duration::from_millis(600));
            bar.says(Message::Start(start::Asked::Lately(
                [
                    "field notes.md",
                    "harbour plan.pdf",
                    "lake map.png",
                    "budget.ods",
                ]
                .into_iter()
                .map(|name| start::Lately {
                    file: OwnFile {
                        name: name.to_owned(),
                        place: "Documents".to_owned(),
                        path: name.into(),
                    },
                    picture: None,
                })
                .collect(),
                [
                    StartPlace::Home,
                    StartPlace::Documents,
                    StartPlace::Downloads,
                ]
                .into_iter()
                .map(|kind| start::Place {
                    kind,
                    path: "/".into(),
                })
                .collect(),
            )));
            bar.says(Message::Start(start::Asked::Learned(Learned::Ends(vec![
                Leaving::Sleep,
                Leaving::Restart,
                Leaving::TurnOff,
            ]))));
            bar.waits(Duration::from_millis(600));

            if let Some(asked) = asked {
                bar.says(Message::Start(asked));
            }

            bar.waits(Duration::from_secs(2));
            stage.takes(scene, &mut bar);
        }
    }
}

fn program(name: &str, group: Group, colour: [u8; 3]) -> Known {
    let entry = Entry {
        id: name.to_lowercase(),
        name: name.to_owned(),
        about: "Does what it is for".to_owned(),
        kind: Kind::Other,
        group,
        icon: None,
        window: None,
        command: name.to_lowercase(),
        folder: None,
        needs: None,
        is_in_a_terminal: false,
        opens: Vec::new(),
        actions: Vec::new(),
    };

    Known {
        entry: Some(entry),
        picture: Some(picture_of(&square(colour))),
    }
}

fn two_players() -> Vec<Playing> {
    [
        (
            "jukebox",
            "Jukebox",
            "Evening on the Harbour",
            "The Lantern Keepers",
        ),
        (
            "cinema",
            "Cinema",
            "How boats are built, part two",
            "Sea Museum",
        ),
    ]
    .map(|(player, program, title, by)| Playing {
        player: player.to_owned(),
        program: program.to_owned(),
        title: title.to_owned(),
        by: by.to_owned(),
        is_playing: player == "jukebox",
        has_a_next: true,
        has_a_previous: true,
        ..Playing::default()
    })
    .into()
}

fn networks_around() -> Around {
    let mut joined = Nearby::unknown("Cabin", 86, Lock::Password);

    joined.is_joined = true;

    let mut office = Tunnel::unknown("Office");
    let mut home = Tunnel::unknown("Home server");

    office.is_open = true;
    home.is_wireguard = true;

    Around {
        has_an_antenna: true,
        is_on: true,
        networks: vec![
            joined,
            Nearby::unknown("Maple Street", 68, Lock::Password),
            Nearby::unknown("Harbour Café", 41, Lock::Open),
        ],
        tunnels: vec![office, home],
        takes_openvpn: true,
        ..Around::default()
    }
}

fn headphones_around() -> Bluetooth {
    let charge = |part, share, is_charging, place| Charge {
        part,
        share,
        is_charging,
        place,
    };
    let mut worn = Peer::unknown("AirPods Pro", Sort::Headphones, "AC:12:2F:6B:00:01");
    let mut around = Bluetooth::default();

    worn.is_joined = true;
    worn.buds = Some(Buds {
        charges: vec![
            charge(BudPart::Left, 90, false, Some(BudPlace::InEar)),
            charge(BudPart::Right, 85, true, Some(BudPlace::InCase)),
            charge(BudPart::Case, 60, false, None),
        ],
        mode: Some(ListeningMode::Transparency),
        modes: ListeningMode::ALL.to_vec(),
    });
    around.is_on = true;
    around.peers = vec![
        worn,
        Peer::unknown("Desk keyboard", Sort::Keyboard, "AC:12:2F:6B:00:02"),
    ];
    around
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn the_quick_settings_are_drawn_with_a_network_and_music() {
    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();

    for (name, appearance, language) in [
        ("dark", Appearance::Dark, Language::English),
        ("light", Appearance::Light, Language::English),
        ("right-to-left", Appearance::Dark, Language::Arabic),
    ] {
        let stage = Stage {
            renderer: &renderer,
            look: Look {
                name,
                appearance,
                language,
                edge: Edge::Bottom,
                thickness: 48,
            },
        };

        for (scene, asked) in [
            ("quick", Vec::new()),
            (
                "quick-players",
                vec![Message::Quick(quick::Asked::ShowPlayers(true))],
            ),
            (
                "quick-wifi",
                vec![Message::Quick(quick::Asked::Go(quick::Page::Wifi))],
            ),
            (
                "quick-bluetooth",
                vec![
                    Message::Bluetooth(bluetooth::Asked::Heard(Heard::State(Some(
                        headphones_around(),
                    )))),
                    Message::Quick(quick::Asked::Go(quick::Page::Bluetooth)),
                ],
            ),
            (
                "quick-tunnels",
                vec![Message::Quick(quick::Asked::Go(quick::Page::Tunnels))],
            ),
            (
                "quick-edit",
                vec![Message::Quick(quick::Asked::Go(quick::Page::Edit))],
            ),
        ] {
            let mut bar = stage.bar(stage.settings());

            bar.raises(quick::NAME);
            bar.says(Message::Network(network::Asked::Heard(Some(
                networks_around(),
            ))));
            bar.says(Message::Heard(News::Network(Some(Network {
                link: Link::Wireless { strength: 86 },
                name: "Cabin".to_owned(),
                reaches_the_internet: true,
                radios: Radios {
                    wifi: Some(true),
                    broadband: None,
                },
            }))));
            bar.says(Message::Playing(two_players()));
            bar.says(Message::Quick(quick::Asked::Lit(vec![Light::of(
                "eDP-1", 0.7,
            )])));

            for message in asked {
                bar.says(message);
            }

            bar.waits(Duration::from_secs(2));
            stage.takes(scene, &mut bar);
        }

        let mut bar = stage.bar(stage.settings());

        bar.says(Message::Ongoing(ongoing::Asked::Told(vec![Ongoing {
            number: 1,
            what: vde_words::common::files().to_owned(),
            about: "2.1 GB / 4.8 GB".to_owned(),
            share: Some(0.42),
            can_be_stopped: true,
            ..Ongoing::default()
        }])));
        bar.raises(start::NAME);
        bar.says(Message::Start(start::Asked::End(Some(Ending::LogOut))));
        bar.waits(Duration::from_secs(2));

        let leaf = bar.pictured_raised(&renderer).unwrap().unwrap();
        let path = Path::new(INTO).join(format!("{name}-leaving-whole.png"));

        write_a_png(&leaf, File::create(path).unwrap()).unwrap();
    }
}

struct Crowded {
    edge: Edge,
    thickness: u32,
    shows_names: bool,
}

impl Crowded {
    fn tiles(&self) -> Vec<Docked<()>> {
        type Of = (usize, bool, bool, Option<u32>, Option<u8>);

        const STATES: [(&str, Of); 9] = [
            ("Files", (1, true, false, None, None)),
            (
                "A browser with a very long name of its own",
                (3, false, false, Some(7), None),
            ),
            ("Mail", (1, false, true, Some(128), None)),
            ("Downloads", (1, false, false, None, Some(42))),
            ("Terminal", (2, false, false, None, None)),
            ("Music", (0, false, false, None, None)),
            ("Chat", (0, false, false, Some(3), None)),
            ("Notes", (12, false, false, None, Some(100))),
            ("Editor", (1, false, false, None, None)),
        ];

        STATES
            .iter()
            .zip(PROGRAMS)
            .enumerate()
            .map(
                |(at, ((name, (windows, is_chosen, asks, count, percent)), (.., colour)))| {
                    Docked::Program(Box::new(Tile {
                        key: (*name).to_owned(),
                        name: (*name).to_owned(),
                        shows_its_name: self.shows_names && *windows > 0,
                        icon: Icon::Window,
                        picture: Some(picture_of(&square(colour))),
                        windows: (0..*windows).map(|window| window.to_string()).collect(),
                        is_chosen: *is_chosen,
                        is_put_away: at == 4,
                        is_beginning: at == 5,
                        asks_to_be_seen: *asks,
                        is_hung: at == 8,
                        count: *count,
                        percent: *percent,
                        means: Some(()),
                        another: None,
                        menu: None,
                        shuffled: None,
                        peek: None,
                    }))
                },
            )
            .collect()
    }
}

impl App for Crowded {
    type Message = ();

    fn title(&self) -> String {
        String::new()
    }

    fn place(&self) -> Place {
        Place::Panel {
            edge: self.edge,
            thickness: self.thickness,
            bearing: Bearing::default(),
            yields: false,
        }
    }

    fn view(&self) -> Element<()> {
        let small = |key: &str, icon, tone, text: &str| {
            Docked::Small(Box::new(Small {
                key: key.to_owned(),
                sign: Sign {
                    tone,
                    text: text.to_owned(),
                    means: Some(()),
                    ..Sign::of(icon)
                },
                told: key.to_owned(),
                leaf: None,
                order: None,
            }))
        };
        let desks = (1..=4)
            .map(|number: u32| DeskTile {
                name: number.to_string(),
                is_shown: number == 2,
                asks_to_be_seen: number == 4,
                means: (),
            })
            .collect();
        let sign = |icon| Told::Sign(Sign::of(icon), String::new());

        let mut parts = vec![
            Docked::Knob(Knob {
                icon: Icon::Start,
                told: "Start".to_owned(),
                leaf: "start",
            }),
            Docked::Desks(desks),
            Docked::Parting,
        ];

        parts.extend(self.tiles());
        parts.extend([
            Docked::Space,
            small("camera", Icon::Camera, Tone::Danger, ""),
            small("copying", Icon::Copy, Tone::Plain, "42 %"),
            small("clipboard", Icon::Paste, Tone::Plain, ""),
            Docked::Halves(vec![
                Half {
                    leaf: "quick",
                    parts: vec![sign(Icon::Strong), sign(Icon::Loud), sign(Icon::Bluetooth)],
                },
                Half {
                    leaf: "missed",
                    parts: vec![
                        Told::Count {
                            text: "99+".to_owned(),
                            is_quiet: false,
                        },
                        Told::Lines(
                            vec![
                                ("10:42".to_owned(), Tone::Plain),
                                ("14 Mar".to_owned(), Tone::Faint),
                            ],
                            String::new(),
                        ),
                    ],
                },
            ]),
        ]);

        Element::from(Dock {
            thick: self.thickness as f32,
            edge: self.edge,
            parts,
        })
    }

    fn update(&mut self, (): (), _: &mut Desk<()>) {}
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn a_crowded_taskbar_is_drawn_at_every_edge_and_thickness() {
    const PAST_THE_BARS: u32 = 1180;

    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();

    for (name, appearance, edge, shows_names) in [
        ("dark", Appearance::Dark, Edge::Bottom, false),
        ("light", Appearance::Light, Edge::Top, false),
        ("named", Appearance::Dark, Edge::Bottom, true),
        ("upright", Appearance::Dark, Edge::Left, false),
        ("upright-light", Appearance::Light, Edge::Right, false),
    ] {
        for (thickness, length) in [
            (36, PAST_THE_BARS),
            (48, PAST_THE_BARS),
            (60, PAST_THE_BARS),
            (76, PAST_THE_BARS),
            (48, 760),
        ] {
            let settings = Settings {
                appearance,
                ..Settings::default()
            };
            let app = Crowded {
                edge,
                thickness,
                shows_names,
            };
            let measure = Offscreen::<Crowded>::measure_of(&renderer, &settings);

            let mut bar = Offscreen::of(app, &settings, measure);

            if matches!(edge, Edge::Left | Edge::Right) {
                bar.is_sized(thickness, length);
            } else {
                bar.is_sized(length, thickness);
            }

            bar.waits(Duration::from_secs(2));

            let pixels = bar.pictured(&renderer).unwrap();
            let path = Path::new(INTO).join(format!("{name}-crowded-{thickness}-{length}.png"));

            write_a_png(&pixels, File::create(path).unwrap()).unwrap();
        }
    }
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn what_else_opens_from_the_taskbar_is_drawn() {
    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();

    for (name, appearance) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
        let stage = Stage {
            renderer: &renderer,
            look: Look {
                name,
                appearance,
                language: Language::English,
                edge: Edge::Bottom,
                thickness: 48,
            },
        };

        for (scene, leaf, messages) in [
            ("quick-bare", quick::NAME, Vec::new()),
            (
                "quick-sound",
                quick::NAME,
                vec![Message::Quick(quick::Asked::Go(quick::Page::Sound))],
            ),
            (
                "quick-power",
                quick::NAME,
                vec![Message::Quick(quick::Asked::Go(quick::Page::Power))],
            ),
            (
                "quick-wifi-bare",
                quick::NAME,
                vec![Message::Quick(quick::Asked::Go(quick::Page::Wifi))],
            ),
            (
                "quick-bluetooth-bare",
                quick::NAME,
                vec![Message::Quick(quick::Asked::Go(quick::Page::Bluetooth))],
            ),
            (
                "quick-tunnels-bare",
                quick::NAME,
                vec![Message::Quick(quick::Asked::Go(quick::Page::Tunnels))],
            ),
            (
                "centre-bare",
                missed::NAME,
                vec![Message::Missed(missed::Asked::Heard(Some(
                    Missed::default(),
                )))],
            ),
            (
                "centre-turned",
                missed::NAME,
                vec![Message::TurnTheCalendar(1)],
            ),
            (
                "start-nothing",
                start::NAME,
                vec![Message::Start(start::Asked::Typed("qqqq".to_owned()))],
            ),
            ("start-bare", start::NAME, Vec::new()),
        ] {
            let mut bar = stage.bar(stage.settings());

            bar.raises(leaf);

            for message in messages {
                bar.says(message);
            }

            bar.waits(Duration::from_secs(2));
            stage.takes(scene, &mut bar);
        }
    }
}
