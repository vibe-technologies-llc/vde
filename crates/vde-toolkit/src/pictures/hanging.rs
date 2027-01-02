use std::{rc::Rc, time::Duration};

use vde_core::{Key, KeyEvent, Modifiers};
use vde_wayland::{Pointed, PointerButton};
use vde_widgets::{Entry, Icon, Question};

use super::{Camera, LOOKS, Look, write};
use crate::{
    app::App,
    desk::Desk,
    element::{Area, Element, Menus, Offer, Offers, Setting, Tool, Tools, Way},
    offscreen::Offscreen,
};

const WHOLE: &str = "what has a menu";
const LONGEST: Duration = Duration::from_secs(2);

type Groups = Vec<Vec<Entry<Said>>>;

#[derive(Clone, Debug, PartialEq)]
enum Said {
    Nothing,
    Offers(Groups),
    Asks(Box<Question<Said>>),
}

#[derive(Clone)]
struct Hangs {
    menu: Groups,
    offers: Vec<(&'static str, Vec<&'static str>, usize)>,
    has_tools: bool,
}

impl App for Hangs {
    type Message = Said;

    fn title(&self) -> String {
        "Opening speech.odt".to_owned()
    }

    fn view(&self) -> Element<Said> {
        let menu = self.menu.clone();
        let menus: Menus<Said> = Rc::new(move || menu.clone());

        let rows = self
            .offers
            .iter()
            .map(|(name, all, chosen)| {
                Element::setting(
                    *name,
                    "",
                    Setting::Offers(Offers {
                        all: all
                            .iter()
                            .map(|text| Offer {
                                text: (*text).to_owned(),
                                picture: None,
                                means: Said::Nothing,
                            })
                            .collect(),
                        chosen: Some(*chosen),
                        unless_chosen: String::new(),
                    }),
                    None,
                )
            })
            .collect::<Vec<_>>();

        let lines = [
            "Good evening, and welcome to the old harbour.",
            "Forty boats have come in since noon, and the last one",
            "is tying up as I speak.",
        ]
        .map(Element::text);
        let page = if rows.is_empty() {
            Element::column(lines.to_vec())
        } else {
            Element::Rows(rows)
        };
        let area = Element::from(Area {
            least: 500.0,
            around: (20.0, 20.0),
            is_from_the_top: true,
            menu: (!self.menu.is_empty()).then_some(menus),
            ..Area::of(WHOLE, page)
        });

        if !self.has_tools {
            return area;
        }

        let tool = |icon, text: &str| Tool::of(icon, text, Some(Said::Nothing));
        let tools = Tools {
            main: None,
            groups: vec![vec![
                tool(Icon::Halves, "").told("Split view"),
                tool(Icon::File, "")
                    .told("Letter to the harbour office about the new jetty and its lamps.odt"),
            ]],
            at_the_end: Vec::new(),
        };

        Element::Several(Way::Flush, vec![Element::Tools(Box::new(tools)), area])
    }

    fn update(&mut self, said: Said, desk: &mut Desk<Said>) {
        match said {
            Said::Nothing => {}
            Said::Offers(menu) => desk.offer(menu),
            Said::Asks(question) => desk.ask(*question),
        }
    }
}

fn entry(icon: Icon, text: &str, key: &str) -> Entry<Said> {
    Entry {
        means: Said::Nothing,
        icon,
        text: text.to_owned(),
        about: String::new(),
        chords: (!key.is_empty())
            .then(|| key.to_owned())
            .into_iter()
            .collect(),
        marked: None,
    }
}

fn leads(icon: Icon, text: &str, to: Groups) -> Entry<Said> {
    Entry {
        means: Said::Offers(to),
        ..entry(icon, text, Entry::<Said>::LEADS_ON)
    }
}

fn of_a_file() -> Groups {
    let openers = vec![
        vec![
            entry(Icon::Window, "Gwenview", "Default"),
            entry(Icon::Window, "Krita", ""),
            entry(Icon::Window, "GIMP", ""),
            entry(Icon::Window, "Inkscape", ""),
        ],
        vec![entry(Icon::Search, "Other app…", "")],
    ];

    vec![
        vec![
            entry(Icon::Open, "Open", "Enter"),
            leads(Icon::Window, "Open with", openers),
        ],
        vec![
            entry(Icon::Scissors, "Cut", "Ctrl+X"),
            entry(Icon::Copy, "Copy", "Ctrl+C"),
            entry(Icon::Edit, "Rename", "F2"),
        ],
        vec![
            entry(Icon::File, "Compress…", ""),
            entry(Icon::Link, "Copy path", ""),
            entry(Icon::Info, "Properties", "Alt+Enter"),
        ],
        vec![entry(Icon::Trash, "Move to trash", "Delete")],
    ]
}

fn of_a_window() -> Groups {
    let places = vec![
        vec![
            entry(Icon::LeftHalf, "Left half", "Super+Left"),
            entry(Icon::RightHalf, "Right half", "Super+Right"),
        ],
        vec![
            entry(Icon::UpperHalf, "Top half", ""),
            entry(Icon::LowerHalf, "Bottom half", ""),
        ],
        vec![
            entry(Icon::UpperLeft, "Top left", ""),
            entry(Icon::UpperRight, "Top right", ""),
            entry(Icon::LowerLeft, "Bottom left", ""),
            entry(Icon::LowerRight, "Bottom right", ""),
        ],
    ];

    vec![
        vec![
            entry(Icon::Minimize, "Minimize", "Super+M"),
            entry(Icon::Maximize, "Maximize", "Super+Up"),
            entry(Icon::Crop, "Full screen", "Super+F"),
        ],
        vec![
            entry(Icon::Check, "Always on top", "Super+T"),
            entry(Icon::Camera, "Take screenshot", ""),
            entry(Icon::EyeShut, "Hide from screenshots and sharing", ""),
            entry(Icon::List, "Window rules…", ""),
        ],
        vec![
            leads(Icon::Halves, "Snap", places),
            leads(Icon::Screen, "Move to display", Vec::new()),
            leads(Icon::Windows, "Move to desktop", Vec::new()),
        ],
        vec![entry(Icon::Close, "Close", "Alt+F4")],
    ]
}

fn of_an_app() -> Groups {
    let status = vec![vec![
        entry(Icon::Check, "Online", ""),
        entry(Icon::Blank, "Away", ""),
        entry(Icon::Blank, "Do not disturb", ""),
        entry(Icon::Blank, "Invisible", ""),
    ]];

    vec![
        vec![entry(Icon::Blank, "Open Parley", "")],
        vec![
            leads(Icon::Blank, "Status", status),
            entry(Icon::Check, "Notifications", ""),
        ],
        vec![
            entry(Icon::Check, "Start at login", ""),
            entry(Icon::Blank, "Settings…", ""),
        ],
        vec![entry(Icon::Blank, "Quit Parley", "")],
    ]
}

fn without_signs() -> Groups {
    vec![
        ["Open", "Open in a new tab", "Copy link"]
            .map(|text| entry(Icon::Blank, text, ""))
            .to_vec(),
        vec![entry(Icon::Blank, "Save as…", "Ctrl+S")],
    ]
}

fn very_long() -> Groups {
    let names = [
        "Harbour festival / Programme draft 4.odt",
        "Harbour festival / Budget 2027.ods",
        "Letter to the harbour office about the new jetty.odt",
        "Заметки о путешествиях и морских прогулках.txt",
        "Applications from bands that answered after the deadline.ods",
        "港の図書館.pdf",
        "Invoice 2026-0417 Nordkyst Scene og Lyd ApS, stage and light.pdf",
        "Map of the coast.png",
        "Minutes of the meeting on 3 December.odt",
        "Recipe for fish soup.txt",
        "Stage plan.svg",
        "Warranty.pdf",
        "Songs for the boat trip.txt",
        "Tide tables.ods",
        "Who brings what.txt",
    ];

    vec![names.map(|name| entry(Icon::File, name, "")).to_vec()]
}

fn sizes_and_zones() -> Vec<(&'static str, Vec<&'static str>, usize)> {
    vec![
        ("Picture size", vec!["Fill", "Fit", "Center", "Tile"], 0),
        (
            "Time zone",
            vec![
                "Amsterdam",
                "Athens",
                "Berlin",
                "Bern",
                "Cairo",
                "Copenhagen",
                "Dublin",
                "Halifax",
                "Helsinki",
                "Istanbul",
                "Karachi",
                "Lisbon",
                "London",
                "Oslo",
                "Paris",
                "Reykjavík",
            ],
            5,
        ),
    ]
}

fn presses(window: &mut Offscreen<Hangs>, (x, y): (f32, f32), button: PointerButton) {
    points(window, (x, y));
    window.points(Pointed::Pressed { button, at: 1 });
    window.points(Pointed::Released { button });
    window.waits(LONGEST);
}

fn points(window: &mut Offscreen<Hangs>, at: (f32, f32)) {
    let (x, y) = window.on_the_surface(at);

    window.points(Pointed::Moved { x, y });
}

fn middle_of(window: &Offscreen<Hangs>, place: usize, wide: u32) -> (f32, f32) {
    let target = window.lies_at_target(place);
    let scale = window.surface().0 as f32 / wide as f32;

    (
        (target.x + target.width / 2.0) / scale,
        (target.y + target.height / 2.0) / scale,
    )
}

fn walks_to(window: &mut Offscreen<Hangs>, down: usize) {
    for _ in 0..down {
        window.types(&KeyEvent::pressed(Key::Down, Modifiers::NONE));
    }

    window.types(&KeyEvent::pressed(Key::Right, Modifiers::NONE));
    window.waits(LONGEST);
}

fn takes(camera: &Camera, name: &str, look: Look, window: &mut Offscreen<Hangs>) {
    window.waits(LONGEST);

    let pixels = window.pictured(&camera.renderer).unwrap();

    write(&format!("hanging-{name}-{}", look.name), &pixels);
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn what_hangs_and_asks_is_drawn_in_every_look() {
    let camera = Camera::new();

    for look in LOOKS {
        let hangs = |menu: Groups| Hangs {
            menu,
            offers: Vec::new(),
            has_tools: false,
        };

        for (name, menu, down) in [
            ("file", of_a_file(), Some(2)),
            ("window", of_a_window(), Some(8)),
            ("app", of_an_app(), Some(2)),
            ("without-signs", without_signs(), None),
            ("very-long", very_long(), None),
        ] {
            let size = if name == "very-long" {
                (568, 420)
            } else {
                (864, 560)
            };
            let mut window = camera.window_for(look, size, hangs(menu));

            presses(&mut window, (190.0, 60.0), PointerButton::Right);

            if let Some(down) = down {
                walks_to(&mut window, down);
            }

            takes(&camera, name, look, &mut window);
        }

        let sheet = Hangs {
            menu: Vec::new(),
            offers: sizes_and_zones(),
            has_tools: false,
        };

        for (name, place) in [("list", 0), ("long-list", 1)] {
            let mut window = camera.window_for(look, (480, 480), sheet.clone());

            let word = middle_of(&window, place, 480);

            presses(&mut window, word, PointerButton::Left);
            takes(&camera, name, look, &mut window);

            if name == "long-list" {
                for letter in ['h', 'a'] {
                    window.types(&KeyEvent {
                        text: String::from(letter),
                        ..KeyEvent::pressed(Key::Letter(letter), Modifiers::NONE)
                    });
                }

                takes(&camera, "searched-list", look, &mut window);
            }
        }

        let tooled = Hangs {
            has_tools: true,
            ..hangs(Vec::new())
        };

        for (name, place) in [("hint", 0), ("long-hint", 1)] {
            let mut window = camera.window_for(look, (480, 240), tooled.clone());

            let tool = middle_of(&window, place, 480);

            points(&mut window, tool);
            takes(&camera, name, look, &mut window);
        }

        let deletes = Question::new(
            "Delete 3 files permanently?".to_owned(),
            "You cannot undo this.".to_owned(),
            "Delete",
            Said::Nothing,
        )
        .showing(
            [
                "Festival trailer, long cut.mp4",
                "Flyer fonts.zip",
                "Site map.pdf",
            ]
            .map(str::to_owned)
            .into_iter(),
        )
        .deletes();
        let saves = Question::new(
            "Save changes to “Opening speech”?".to_owned(),
            "Changes are lost if you don't save them.".to_owned(),
            "Save",
            Said::Nothing,
        )
        .or_else("Don't save", Said::Nothing);

        for (name, question) in [("delete", deletes), ("save", saves)] {
            let mut window = camera.window_for(look, (568, 360), hangs(Vec::new()));

            window.says(Said::Asks(Box::new(question)));
            takes(&camera, name, look, &mut window);
        }
    }
}
