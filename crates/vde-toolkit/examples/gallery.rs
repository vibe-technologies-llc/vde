use std::{process::ExitCode, rc::Rc, sync::Arc};

use jiff::{
    ToSpan,
    civil::{Date, date},
};
use vde_core::{Chord, Key, Modifiers, Picture, Pixels, Rect, Rgb, Secret, Size};
use vde_dates::Dates;
use vde_theme::Appearance;
use vde_toolkit::{
    Album, App, Area, Branch, Button, Calendar, Canvas, Cell, Choice, Chosen, Column, Command,
    Crumb, Day, Desk, Dialog, Drawn, DropDown, Element, Face, FieldEnd, Fold, Folded, Footed,
    Gathered, Greeting, Grid, GridDown, GridScroll, Ground, Guest, Head, Heading, Item, Keyword,
    Line, LineEnd, Many, Mixer, MixerPart, Offer, Offered, Offers, PasswordPill, Photo, Pick,
    Picks, Piece, Plane, PlaneMoved, PlaneSpan, Ruled, Said, SecretTyping, Setting, Sign, Song,
    Square, Stepper, Stroke, Swatch, Tag, Ticked, Tone, Tool, Tools, Trail, Tried, Way, Wide, Word,
    document::{Action, Document},
    in_a_card::{self, CardRow},
    render::{
        CellCursor, CellCursorShape, CellLetter, CellLine, CellPlace, CellRow, CellText, Cells,
        Underlined,
    },
    widgets::{Icon, Lettered, Number, POINTS_OF_A_CELL, Question},
};

const MANY: usize = 14;
const SIDE_OF_THE_PLANE: f32 = 900.0;
const FRUIT: [&str; 3] = ["An apple", "A pear", "A plum"];

struct Gallery {
    name: String,
    password: Secret,
    is_hidden: bool,
    notes: Document,
    is_on: bool,
    appearance: Appearance,
    level: f64,
    presses: usize,
    chosen: Rc<Chosen>,
    picture: Picture,
    is_asked_about: bool,
    page: usize,
    fruit: usize,
    is_unfolded: bool,
    days: [bool; 3],
    tab: usize,
    quarters: i32,
    colour: usize,
    unfolded_row: Option<usize>,
    rows_off: [bool; 2],
    box_ticked: bool,
    is_trip_unfolded: bool,
    grove: Rc<Chosen>,
    month: Date,
    day: Date,
    mixer: Mixer,
    copies: f64,
    screen: CellPlace,
    plane: (PlaneSpan, PlaneSpan),
}

#[derive(Clone, Debug)]
enum Message {
    Name(String),
    Password(Secret),
    Shows,
    Notes(Action),
    Turn,
    Look(Appearance),
    Level(f64),
    Greet,
    Ask,
    Forget,
    Picked(Pick),
    Stroke(Stroke),
    AskAbout(bool),
    Page(usize),
    Fruit(usize),
    Unfold,
    Day(usize),
    Tab(usize),
    Earlier(i32),
    Colour(usize),
    UnfoldRow(usize),
    TurnRow(usize),
    TickBox,
    Unfolds,
    Grove(Pick),
    Month(i32),
    Date(Date),
    Mix(MixerPart, Stroke),
    Written(String),
    Copies(f64),
    Screen,
    Plane(PlaneMoved),
}

impl Gallery {
    fn copies(&self) -> Element<Message> {
        let number = Number {
            value: self.copies,
            least: 1.0,
            most: 200.0,
            step: 1.0,
            unit: "",
            is_whole: true,
            is_slid: false,
            is_said_at_the_end: false,
        };

        Element::row(vec![
            Element::text("A number"),
            Element::Spread,
            Element::spinner("copies", "A number", number, Message::Copies),
        ])
    }

    fn tools(&self) -> Element<Message> {
        let greets = Some(Message::Greet);
        let of = |icon, text: &str| Tool::of(icon, text, greets.clone());
        let menu = || {
            vec![vec![vde_toolkit::widgets::Entry {
                means: Message::Greet,
                icon: Icon::Folder,
                text: "Somewhere else…".to_owned(),
                about: String::new(),
                chords: Vec::new(),
                marked: None,
            }]]
        };

        Element::Tools(Box::new(Tools {
            main: Some(of(Icon::Upload, "Extract all").opening(Rc::new(menu))),
            groups: vec![
                vec![of(Icon::Plus, "Add files"), of(Icon::Folder, "New folder")],
                vec![
                    Tool::of(Icon::Pencil, "Rename", None).told("Select one item to rename it"),
                    of(Icon::Trash, "Delete"),
                ],
            ],
            at_the_end: vec![of(Icon::Info, "Properties")],
        }))
    }

    fn form(&self) -> Element<Message> {
        let name = Element::typing("form name", &self.name, Message::Name);
        let tiles = FRUIT.into_iter().enumerate().map(|(place, text)| Choice {
            text: text.to_owned(),
            tone: Tone::Plain,
            means: Message::Fruit(place),
        });
        let word = |text: &str, is_hollow: bool| {
            Element::Keyword(Keyword {
                text: text.to_owned(),
                before: is_hollow.then_some(Icon::Plus),
                after: (!is_hollow).then_some(Icon::Close),
                is_hollow,
                told: text.to_owned(),
                means: Message::Greet,
            })
        };

        Element::column(vec![
            name.ended(FieldEnd::Told(".txt".to_owned()))
                .called("File name"),
            Element::Tiles(tiles.collect(), Some(self.fruit)),
            Element::Flowing(
                6.0,
                vec![
                    word("*.tmp", false),
                    word("*.bak", false),
                    word("Add", true),
                ],
            ),
            Element::row(vec![
                Element::text("A list of its own width"),
                Element::Spread,
                Element::DropDown(DropDown {
                    name: "A list of its own width".to_owned(),
                    wide: 150.0,
                    offers: self.fruit(),
                }),
            ]),
            Element::setting(
                "Cannot be turned on",
                "And says why",
                Setting::Switch {
                    is_on: false,
                    turned: Message::Turn,
                },
                None,
            )
            .off(),
        ])
    }

    fn boxes(&self) -> Element<Message> {
        let ticked = if self.box_ticked {
            Ticked::Yes
        } else {
            Ticked::No
        };

        Element::row(vec![
            Element::tick("A box to tick", ticked, Message::TickBox),
            Element::tick("Partly", Ticked::Partly, Message::TickBox),
        ])
    }

    fn calendar(&self) -> Element<Message> {
        Element::card(Element::calendar(Calendar {
            key: "calendar".to_owned(),
            month: self.month,
            today: date(2027, 1, 1),
            chosen: Some(self.day),
            dates: Dates::default(),
            turned: Rc::new(Message::Month),
            picked: Some(Rc::new(Message::Date)),
            entered: Some(Message::Greet),
        }))
    }

    fn mixing(&self) -> Element<Message> {
        Element::card(self.mixer.view(
            "mixer",
            "#c4a7e7",
            Rc::new(|(part, stroke)| Message::Mix(part, stroke)),
            Message::Written,
        ))
    }

    fn photos(&self) -> Element<Message> {
        const SHAPES: [f32; 5] = [1.5, 0.7, 1.8, 1.5, 1.0];

        let day = |name: &str, count| Day {
            name: name.to_owned(),
            count,
        };
        let days = vec![day("Saturday, 17 October", 3), day("Sunday, 18 October", 2)];
        let album = Rc::new(Album::of(days, Arc::from(SHAPES), 110.0));
        let picture = self.picture.clone();

        let many = Many {
            count: SHAPES.len(),
            wide: None,
            tall: 0.0,
            is_a_table: false,
            made: Rc::new(move |place| {
                Element::Photo(Box::new(Photo {
                    name: format!("Jetty {place}.jpg"),
                    about: "14:08".to_owned(),
                    picture: (place != 4).then(|| picture.clone()),
                    stands_for: None,
                    icon: Icon::Film,
                    tone: Tone::Plain,
                    is_chosen: place == 1,
                    is_always_named: false,
                    menu: None,
                    flies: None,
                }))
            }),
            picks: None,
            naming: None,
            named: None,
        };

        Element::Album(album, many)
    }

    fn tree(&self) -> Element<Message> {
        let is_unfolded = self.is_trip_unfolded;
        let count = if is_unfolded { 3 } else { 1 };
        let ticked = if self.box_ticked {
            Ticked::Yes
        } else {
            Ticked::No
        };

        Element::Many(Many {
            count,
            wide: None,
            tall: 34.0,
            is_a_table: true,
            made: Rc::new(move |place| {
                let (name, icon) = [
                    ("Harbour trip", Icon::Folder),
                    ("Jetty at dusk.jpg", Icon::Image),
                    ("Notes.txt", Icon::File),
                ][place];
                let branch = Branch {
                    name: name.to_owned(),
                    depth: usize::from(place > 0),
                    parent: (place > 0).then_some(0),
                    unfolds: (place == 0).then_some((is_unfolded, Message::Unfolds)),
                    tick: Some((ticked, Message::TickBox)),
                };

                Element::branch(
                    branch,
                    vec![Element::Sign(Sign::of(icon)), Element::text(name)],
                )
            }),
            picks: Some(Picks {
                chosen: Rc::clone(&self.grove),
                has_the_keys: false,
                said: Rc::new(Message::Grove),
                menu: None,
                gives: None,
            }),
            naming: None,
            named: None,
        })
    }

    fn days(&self) -> Setting<Message> {
        let options = ["Mon", "Tue", "Wed"]
            .into_iter()
            .zip(self.days)
            .enumerate()
            .map(|(place, (name, is_chosen))| (name.to_owned(), is_chosen, Message::Day(place)))
            .collect();

        Setting::Several { options }
    }

    fn fruit(&self) -> Offers<Message> {
        Offers {
            all: FRUIT
                .into_iter()
                .enumerate()
                .map(|(place, text)| Offer {
                    text: text.to_owned(),
                    picture: None,
                    means: Message::Fruit(place),
                })
                .collect(),
            chosen: Some(self.fruit),
            unless_chosen: String::new(),
        }
    }

    fn many(&self) -> Element<Message> {
        let chosen = Rc::clone(&self.chosen);

        Element::Many(Many {
            is_a_table: false,
            count: MANY,
            wide: Some(84.0),
            tall: 96.0,
            made: Rc::new(move |place| {
                Element::Cell(Cell {
                    name: format!("Number {place}"),
                    icon: Icon::File,
                    picture: None,
                    side: 40.0,
                    tone: Tone::Plain,
                    is_chosen: chosen.holds(place),
                    means: None,
                    menu: None,
                })
            }),
            picks: Some(Picks {
                has_the_keys: true,
                chosen: Rc::clone(&self.chosen),
                said: Rc::new(Message::Picked),
                menu: None,
                gives: None,
            }),
            naming: None,
            named: None,
        })
    }

    fn parts_of_a_page(&self) -> Element<Message> {
        let choice = |place: usize, text: &str| Choice {
            text: text.to_owned(),
            tone: Tone::Plain,
            means: Message::Tab(place),
        };

        let parts = Element::Segmented(vec![choice(0, "Look"), choice(1, "Words")], Some(self.tab));

        Element::column(vec![parts, self.ruled_sheet()])
    }

    fn ruled_sheet(&self) -> Element<Message> {
        const RAIL: f32 = 110.0;

        let cell = |key: &str, ground, wide, inner| {
            Element::from(Area {
                ground: Ground::Ruled(ground),
                wide,
                around: (12.0, 4.0),
                least: 36.0,
                ..Area::of(key, inner)
            })
        };
        let line = |key: &str, ground, typed: Element<Message>, answer: &str| {
            Element::Several(
                Way::Joined,
                vec![
                    cell(key, ground, Wide::Stretched, typed),
                    cell(
                        answer,
                        Ruled::Rail,
                        Wide::Fixed(RAIL),
                        Element::text(answer),
                    ),
                ],
            )
        };
        let field = Element::typing("ruled", &self.name, Message::Name);

        Element::ruled(
            RAIL,
            Element::stacked(vec![
                line("first", Ruled::Page, Element::text("2 400 / 12"), "200"),
                line(
                    "written",
                    Ruled::Written,
                    field.framed_by_what_holds_it(),
                    "12",
                ),
                line("wrong", Ruled::Wrong, Element::text("42 / 0"), ""),
            ]),
        )
    }

    fn folding(&self) -> Element<Message> {
        let below = || {
            vec![
                Folded::Band("What is below".to_owned()),
                Folded::Row {
                    name: "A switch".to_owned(),
                    control: Box::new(
                        Element::Setting {
                            name: String::new(),
                            about: String::new(),
                            control: Setting::Switch {
                                is_on: self.is_on,
                                turned: Message::Turn,
                            },
                            before: None,
                        }
                        .called("A switch"),
                    ),
                    end: Some(Box::new(
                        Element::icon(Icon::Close, Some(Message::Greet)).told("Remove"),
                    )),
                },
                Folded::Whole(Element::Flowing(
                    6.0,
                    vec![
                        Element::button("One more", Message::Greet),
                        Element::button("And another", Message::Greet),
                        Element::Spread,
                        Element::icon(Icon::Trash, Some(Message::Greet)).told("Delete"),
                    ],
                )),
            ]
        };

        Element::Folding(
            ["A row that opens", "Another one"]
                .into_iter()
                .zip(self.rows_off)
                .enumerate()
                .map(|(place, (name, is_off))| Fold {
                    key: name.to_owned(),
                    icon: Icon::Window,
                    picture: None,
                    name: name.to_owned(),
                    aside: String::new(),
                    warning: String::new(),
                    about: "What it holds, in a sentence".to_owned(),
                    switch: name.to_owned(),
                    is_on: !is_off,
                    means: Message::UnfoldRow(place),
                    turned: Message::TurnRow(place),
                    carried: Rc::new(|_| Message::Greet),
                    menu: None,
                    shows: (self.unfolded_row == Some(place)).then(below),
                })
                .collect(),
        )
    }

    fn gathering(&self) -> Element<Message> {
        let row = |key: String, text: String, means: Message| {
            Element::from(Area {
                around: (12.0, 5.0),
                least: 48.0,
                means: Some(means),
                ..Area::of(key, Element::text(text))
            })
        };
        let below = || {
            vec![(
                "what it holds".to_owned(),
                Element::around(12.0, 10.0, Element::button("Inside it", Message::Greet)),
            )]
        };

        Element::Gathering(
            ["An entry that opens", "The one below it"]
                .into_iter()
                .enumerate()
                .map(|(place, name)| Gathered {
                    key: name.to_owned(),
                    head: row(
                        format!("gathered {name}"),
                        name.to_owned(),
                        Message::UnfoldRow(place),
                    ),
                    below: (self.unfolded_row == Some(place)).then(below),
                })
                .collect(),
        )
    }

    fn letters(&self) -> Element<Message> {
        const GROUND: Rgb = Rgb::new(24, 24, 27);
        const TEXT: Rgb = Rgb::new(228, 228, 231);

        let rows = [
            ("╭──────────────╮", Underlined::Not),
            ("│ ▁▂▃▄▅▆▇█ ░▒▓ │", Underlined::Not),
            ("╰──────────────╯", Underlined::Not),
            ("underlined once", Underlined::Once),
            ("or with a wave", Underlined::Wavy),
        ]
        .map(|(text, underlined)| written(text, TEXT, GROUND, underlined));

        Element::Grid(Box::new(Grid {
            key: "letters".to_owned(),
            name: "Letters in a grid".to_owned(),
            place: self.screen.clone(),
            cells: Rc::new(Cells {
                rows: rows.to_vec(),
                columns: 40,
                lettered: Lettered {
                    family: Arc::from(""),
                    points: POINTS_OF_A_CELL,
                    weight: 400,
                    bold_weight: 700,
                    bold: None,
                    features: Arc::default(),
                    letter_spacing: 0.0,
                    line_spacing: 0.0,
                    joins: false,
                },
                shift: 0.0,
                cursor: Some(CellCursor {
                    row: 4,
                    columns: 15..16,
                    shape: CellCursorShape::Beam,
                    colour: TEXT,
                    letter: GROUND,
                }),
                pictures: Vec::new(),
            }),
            ground: GROUND,
            around: (8.0, 8.0),
            down: GridDown::default(),
            tall: Some(120.0),
            scroll: GridScroll::default(),
            takes_the_keys: false,
            takes_the_pointer: false,
            follows_the_pointer: false,
            glides: false,
            pointer: "text",
            said: Rc::new(|_| Message::Screen),
            menu: None,
            beneath: None,
            over: None,
            aloud: None,
        }))
    }

    fn plane(&self) -> Element<Message> {
        const TALL: f32 = 160.0;
        const SQUARE: f32 = 60.0;

        let (across, down) = self.plane;

        let plane = Element::Plane(Box::new(Plane {
            key: "squares".to_owned(),
            name: "Squares".to_owned(),
            across,
            down,
            takes_the_keys: false,
            pointer: "default",
            draw: Rc::new(move |rect, on| {
                let (side, many) = (on.of(SQUARE), (SIDE_OF_THE_PLANE / SQUARE) as usize);
                let (floor, raised) = (on.wear.floor, on.wear.raised);

                on.fill(rect, floor, 0.0);

                for place in (0..many * many).filter(|place| (place % many + place / many) % 2 == 0)
                {
                    let square = vde_toolkit::widgets::Rect::new(
                        rect.x + (place % many) as f32 * side - across.at as f32,
                        rect.y + (place / many) as f32 * side - down.at as f32,
                        side,
                        side,
                    );

                    on.fill(square, raised, 0.0);
                }
            }),
            said: Rc::new(|_| Message::Screen),
            moved: Rc::new(Message::Plane),
            menu: None,
        }));

        Element::as_tall_as(TALL, plane)
    }

    fn time(&self) -> Setting<Message> {
        let minutes = (19 * 60 + 15 * self.quarters).rem_euclid(24 * 60);

        Setting::Stepped(Stepper {
            name: "Dark from".to_owned(),
            text: format!("{:02}:{:02}", minutes / 60, minutes % 60),
            leaf: "time",
            wheeled: Rc::new(Message::Earlier),
        })
    }

    fn colours(&self) -> Setting<Message> {
        const COLOURS: [Rgb; 3] = [
            Rgb::new(196, 167, 231),
            Rgb::new(140, 170, 238),
            Rgb::new(166, 209, 137),
        ];

        Setting::Colours {
            options: COLOURS
                .into_iter()
                .zip((0..).map(Message::Colour))
                .collect(),
            chosen: (self.colour < COLOURS.len()).then_some(self.colour),
            more: vec![Swatch {
                name: "Of the picture".to_owned(),
                picture: self.picture.clone(),
                sign: Some(Icon::Image),
                is_chosen: self.colour == COLOURS.len(),
                means: Some(Message::Colour(COLOURS.len())),
                raises: None,
            }],
        }
    }

    fn cards(&self) -> Element<Message> {
        let card = |appearance, icon, name: &str| {
            let is_lit = self.appearance == appearance;
            let picture = self.picture.clone();

            Footed {
                picture: Rc::new(move |rect, on| on.picture(rect, &picture)),
                tall: 96.0,
                icon,
                name: name.to_owned(),
                is_lit,
                chip: is_lit.then(|| "On now".to_owned()),
                word: Some(format!("Always {}", name.to_lowercase())),
                means: Message::Look(appearance),
                foot: None,
            }
        };

        Element::Footed(vec![
            card(Appearance::Light, Icon::Sun, "Light"),
            card(Appearance::Dark, Icon::Moon, "Dark"),
        ])
    }

    fn rows_in_a_card(&self) -> Element<Message> {
        let row = |name: &str, about: &str, is_chosen| {
            CardRow {
                named: Some(name.to_owned()),
                means: Some(Message::Turn),
                ..CardRow::of(
                    format!("device {name}"),
                    vec![
                        in_a_card::radio(is_chosen),
                        in_a_card::sign(Icon::Speaker, Tone::Faint),
                        in_a_card::words(name, about),
                        in_a_card::small_sign(Icon::Right, Tone::Faint),
                    ],
                )
            }
            .view()
        };
        let facts = vec![
            in_a_card::fact("Link speed", None, "866 Mbit/s"),
            in_a_card::fact("Signal", Some(in_a_card::bars(0.8)), "Strong, 82 %"),
            in_a_card::fact("IP address", None, "192.168.1.24"),
        ];

        in_a_card::card(
            "rows in a card",
            vec![
                Element::around(12.0, 12.0, in_a_card::facts(facts)),
                in_a_card::opened("the one in use", vec![row("Studio DAC", "", self.is_on)]),
                row("Living room screen", "", !self.is_on),
            ],
        )
    }

    fn greeting(&self) -> Vec<Element<Message>> {
        let guest = |name: &str, face, is_chosen| {
            Greeting::Guest(Guest {
                face,
                name: name.to_owned(),
                about: if is_chosen { "Signed in" } else { "" }.to_owned(),
                is_beside_more: true,
                is_chosen,
                means: Message::Greet,
            })
            .into()
        };
        let password = Greeting::Password(PasswordPill {
            typing: SecretTyping {
                key: "password".to_owned(),
                text: self.password.clone(),
                unless_typed: "Password".to_owned(),
                icon: None,
                takes_the_keys: false,
                is_wide: true,
                is_hidden: self.is_hidden,
                typed: Rc::new(Message::Password),
                entered: Some(Message::Greet),
            },
            shows: Message::Shows,
            tried: Tried::NotYet,
        });
        let word = Greeting::Word(Word {
            icon: Some(Icon::Trouble),
            text: "That is not the password".to_owned(),
            tone: Tone::Danger,
        });
        let tag = Greeting::Tag(Tag {
            icon: Some(Icon::Keys),
            picture: None,
            text: "Italian".to_owned(),
            leads: true,
        });
        let song = Greeting::Song(Song {
            cover: None,
            title: "Evening on the Harbour".to_owned(),
            by: "The Lantern Keepers".to_owned(),
        });
        let bare = |icon, told: &str| Square {
            icon,
            means: Some(Message::Greet),
            told: told.to_owned(),
        };
        let signs = Greeting::Bare(vec![
            bare(Icon::Backward, "Previous"),
            bare(Icon::Paused, "Pause"),
            bare(Icon::Forward, "Next"),
        ]);
        let offered = |name: &str, is_chosen| {
            Greeting::Offered(Offered {
                icon: Icon::Screen,
                picture: None,
                name: name.to_owned(),
                is_chosen,
                means: Message::Greet,
            })
            .into()
        };
        let refusal = Greeting::Refusal(
            Icon::Lock,
            "Nobody can sign in here".to_owned(),
            "Ask whoever looks after this computer.".to_owned(),
        );

        vec![
            Element::heading("Of a screen that greets"),
            Element::row(vec![
                guest("Ada", Face::of_a_name("Ada"), true),
                guest("Grace", Face::Picture(self.picture.clone()), false),
            ]),
            password.into(),
            word.into(),
            Element::row(vec![
                tag.into(),
                Greeting::Way("Other user".to_owned(), Message::Greet).into(),
            ]),
            Element::row(vec![song.into(), signs.into()]),
            Element::close(vec![offered("VDE", true), offered("Plasma", false)]),
            refusal.into(),
        ]
    }
}

fn written(text: &str, colour: Rgb, behind: Rgb, underlined: Underlined) -> Arc<CellRow> {
    let columns = 0..text.chars().count() as u16;

    Arc::new(CellRow {
        letters: columns
            .clone()
            .zip(text.chars())
            .filter(|(_, letter)| *letter != ' ')
            .map(|(column, letter)| CellLetter {
                columns: column..column + 1,
                text: CellText::Letter(letter),
                colour,
                behind,
                is_bold: false,
                is_slanted: false,
                has_room_beside: false,
            })
            .collect(),
        lines: vec![CellLine {
            columns,
            colour,
            underlined,
            is_struck: false,
            is_overlined: false,
        }],
        ..CellRow::default()
    })
}

fn shades() -> Picture {
    let size = Size {
        width: 640,
        height: 360,
    };
    let bytes = (0..size.height)
        .flat_map(|y| (0..size.width).map(move |x| (x, y)))
        .flat_map(|(x, y)| [(x / 3) as u8, (y / 2) as u8, 160, u8::MAX])
        .collect();

    Picture::from(Pixels { size, bytes })
}

impl App for Gallery {
    type Message = Message;

    fn title(&self) -> String {
        "Gallery".to_owned()
    }

    fn view(&self) -> Element<Message> {
        const SIZE: f32 = 90.0;

        let name = match Element::typing("name", &self.name, Message::Name) {
            Element::Typing(mut typing) => {
                typing.unless_typed = "Your name".to_owned();
                typing.icon = Some(Icon::Pencil);
                typing.takes_the_keys = true;
                typing.entered = Some(Message::Greet);
                Element::Typing(typing)
            }

            element => element,
        };
        let nothing = Element::Button(Button {
            text: "Cancel".to_owned(),
            icon: None,
            is_main: false,
            means: None,
        });
        let look = Element::Setting {
            name: "Appearance".to_owned(),
            about: "Said by the program here, and by the desktop unless it does".to_owned(),
            control: Setting::Choice {
                options: vec![
                    ("Dark".to_owned(), Message::Look(Appearance::Dark)),
                    ("Light".to_owned(), Message::Look(Appearance::Light)),
                ],
                chosen: Some(usize::from(self.appearance == Appearance::Light)),
            },
            before: None,
        };
        let level = Element::Setting {
            name: "Level".to_owned(),
            about: String::new(),
            control: Setting::Slider {
                of: String::new(),
                number: Number {
                    value: self.level,
                    least: 0.0,
                    most: 1.0,
                    step: 0.01,
                    unit: "%",
                    is_whole: false,
                    is_slid: true,
                    is_said_at_the_end: false,
                },
                slid: Rc::new(Message::Level),
            },
            before: None,
        };
        let level_drawn = self.level as f32;
        let drawn = Element::Drawn(Drawn {
            wide: None,
            tall: 10.0,
            draw: Rc::new(move |rect, on| {
                let colour = on.wear.accent;
                let shown = vde_toolkit::widgets::Rect {
                    width: rect.width * level_drawn,
                    ..rect
                };

                on.fill(rect, on.wear.raised, rect.height / 2.0);
                on.fill(shown, colour, rect.height / 2.0);
            }),
        });
        let item = |icon, text: &str, about: &str, is_chosen| {
            Element::Item(Item {
                icon: Some(icon),
                picture: None,
                text: text.to_owned(),
                tone: Tone::Plain,
                about: about.to_owned(),
                is_chosen,
                means: Some(Message::Greet),
                menu: None,
            })
        };

        let crumbs = ["Home", "Pictures", "Holiday"]
            .into_iter()
            .map(|text| Crumb {
                picture: None,
                text: text.to_owned(),
                means: Message::Greet,
                menu: None,
            })
            .collect();
        let heads = [("Name", None, Some(false)), ("Size", Some(SIZE), None)]
            .into_iter()
            .map(|(text, wide, is_falling)| Head {
                text: text.to_owned(),
                wide,
                is_at_the_end: wide.is_some(),
                is_falling,
                inset: 0.0,
                total: None,
                total_tone: Tone::Plain,
                means: Message::Greet,
                resized: None,
                menu: None,
            })
            .collect();
        let line = Element::Line(Line {
            icon: Icon::File,
            picture: None,
            side: 20.0,
            text: "A line".to_owned(),
            tone: Tone::Plain,
            after: None,
            ends_with: Some(LineEnd::Share(0.6)),
            columns: vec![Column {
                text: "12 kB".to_owned(),
                tone: Tone::Plain,
                wide: SIZE,
                is_at_the_end: true,
            }],
            is_chosen: false,
            means: Some(Message::Greet),
            menu: None,
        });

        Element::column(vec![
            Element::title("Every element there is"),
            Element::prose(
                "Tab and the arrows go from one to the next, Enter and the space bar press.",
                Tone::Faint,
            ),
            Element::row(vec![
                name,
                Element::main_button("Greet", Message::Greet),
                Element::button("Forget…", Message::Ask),
                nothing,
                Element::Spread,
                Element::icon(Icon::Search, Some(Message::Greet)).told("Search"),
                Element::toned(format!("Pressed: {}", self.presses), Tone::Accent),
            ]),
            Element::lines("notes", self.notes.snapshot(), 96.0, Message::Notes).called("Notes"),
            Element::card(Element::column(vec![
                Element::switch("A switch", self.is_on, Message::Turn),
                Element::setting(
                    "A switch that waits for an answer",
                    "Turning on…",
                    Setting::Turning {
                        is_on: true,
                        turned: Message::Greet,
                    },
                    None,
                ),
                look,
                level,
                Element::setting("A time", "", self.time(), None),
                Element::setting("A colour", "", self.colours(), None),
                drawn,
                self.copies(),
                self.boxes(),
            ])),
            Element::heading("The parts of a page"),
            self.parts_of_a_page(),
            self.cards(),
            Element::heading("Tiles that go on below"),
            Element::Wrapped(
                6,
                120.0,
                (1..=8)
                    .map(|place| Element::button(format!("Tile {place}"), Message::Greet))
                    .collect(),
            ),
            Element::button("A dialog", Message::AskAbout(true)),
            Element::heading("Rows that open into cards"),
            self.folding(),
            self.gathering(),
            Element::heading("Rows in a card"),
            self.rows_in_a_card(),
            Element::heading("A date"),
            self.calendar(),
            Element::heading("A colour of one's own"),
            self.mixing(),
            Element::heading("A tree"),
            self.tree(),
            Element::heading("Photos by day"),
            self.photos(),
            Element::heading("The path of a folder"),
            path_of_a_folder(),
            Element::heading("A list"),
            item(Icon::Folder, "A folder", "today", false),
            item(Icon::File, "A file", "yesterday", true),
            Element::Parting,
            Element::Crumbs(crumbs, Some(Message::Greet)),
            self.tools(),
            Element::Heads(heads),
            line,
            Element::heading("A part that takes what is left"),
            Element::row(vec![
                Element::button("Beside it", Message::Greet),
                Element::Filling(Rc::new(|rect, on| {
                    let raised = on.wear.raised;

                    on.fill(rect, raised, on.of(6.0));
                })),
            ]),
            Element::heading("A picture, zoomed with Ctrl and the wheel"),
            Element::Canvas(Canvas {
                key: "shades".to_owned(),
                size: self.picture.size,
                tall: 200.0,
                pieces: Rc::from([Piece {
                    at: Rect::new(0, 0, self.picture.size.width, self.picture.size.height),
                    halvings: Arc::from([self.picture.clone()]),
                }]),
                over: None,
                closer: None,
                under: None,
                hand: vde_toolkit::Hand::Draws(Rc::new(Message::Stroke)),
                gives: None,
                lies_in: None,
            }),
            Element::heading("Letters in a grid, as a terminal shows them"),
            self.letters(),
            Element::heading("A plane that is moved in both ways"),
            self.plane(),
            Element::heading("Many of which some are chosen"),
            self.many(),
            Element::Progress(level_drawn),
            in_a_card::running_bar(6.0),
            Element::heading("A row wider than its place"),
            Element::sideways(
                "shades of the row",
                Element::row(
                    (1..=24)
                        .map(|place| Element::button(format!("Number {place}"), Message::Greet))
                        .collect(),
                ),
            ),
            Element::Parting,
            Element::row(vec![
                Element::toned("Well", Tone::Success),
                Element::toned("Careful", Tone::Warning),
                Element::toned("Wrong", Tone::Danger),
            ]),
            Element::close(self.greeting()),
        ])
    }

    fn dialog(&self) -> Option<Dialog<Message>> {
        let pages = ["Rows", "Nothing", "Form"]
            .into_iter()
            .enumerate()
            .map(|(place, text)| Choice {
                text: text.to_owned(),
                tone: Tone::Plain,
                means: Message::Page(place),
            })
            .collect();
        let value = Said {
            beside: Some((Icon::Copy, Message::Greet)),
            is_working: true,
            ..Said::of("Said at the end")
        };
        let folds = Setting::Folds {
            is_open: self.is_unfolded,
            turned: Message::Unfold,
        };

        let mut rows = vec![
            Element::setting("A list", "", Setting::Offers(self.fruit()), None),
            Element::Offering {
                name: "A word".to_owned(),
                about: self.fruit(),
                control: Setting::Said(Said::of("opens the same")),
            },
            Element::setting("A value", "", Setting::Said(value), None),
            Element::setting("More", "", folds, None),
            Element::setting("Several at once", "", self.days(), None),
        ];

        if self.is_unfolded {
            let code = Said {
                is_code: true,
                ..Said::of("755 · rwxr-xr-x")
            };

            rows.push(Element::setting("In code", "", Setting::Said(code), None));
        }

        let body = match self.page {
            0 => Element::Snug(rows),
            1 => Element::Spread,
            _ => self.form(),
        };

        self.is_asked_about.then(|| Dialog {
            title: "A dialog".to_owned(),
            icon: Icon::Info,
            view: Element::column(vec![
                Element::Switcher(pages, Some(self.page)),
                Element::scrolled("dialog", body),
            ]),
            wide: 440.0,
            tall: 0.0,
            closed: Message::AskAbout(false),
        })
    }

    fn heading_of_the_dialog(&self) -> Option<Heading> {
        (self.page == 2).then(|| Heading {
            picture: Some(self.picture.clone()),
            about: "With a picture and what it is about".to_owned(),
        })
    }

    fn update(&mut self, message: Message, desk: &mut Desk<Message>) {
        match message {
            Message::Name(name) => self.name = name,
            Message::Password(password) => self.password = password,
            Message::Shows => self.is_hidden = !self.is_hidden,
            Message::Notes(action) => self.notes.apply(action),
            Message::Turn => self.is_on = !self.is_on,
            Message::Look(appearance) => self.appearance = appearance,
            Message::Level(level) => self.level = level,
            Message::Forget => self.name.clear(),
            Message::Stroke(Stroke::Ends) => desk.say("The picture was clicked"),
            Message::Stroke(_) => {}
            Message::Picked(pick) => Rc::make_mut(&mut self.chosen).take(&pick, MANY),
            Message::AskAbout(is_asked_about) => self.is_asked_about = is_asked_about,
            Message::Page(page) => self.page = page,
            Message::Fruit(fruit) => self.fruit = fruit,
            Message::Unfold => self.is_unfolded = !self.is_unfolded,
            Message::Day(place) => self.days[place] = !self.days[place],
            Message::Tab(tab) => self.tab = tab,
            Message::Earlier(notches) => self.quarters -= notches,
            Message::Colour(colour) => self.colour = colour,
            Message::TurnRow(row) => self.rows_off[row] = !self.rows_off[row],

            Message::TickBox => self.box_ticked = !self.box_ticked,
            Message::Unfolds => self.is_trip_unfolded = !self.is_trip_unfolded,

            Message::Month(months) => {
                self.month = self
                    .month
                    .checked_add(months.months())
                    .unwrap_or(self.month);
            }

            Message::Mix(part, stroke) => {
                self.mixer.stroke(part, stroke);
            }

            Message::Copies(copies) => self.copies = copies,
            Message::Screen => {}
            Message::Plane(PlaneMoved::Across(across)) => self.plane.0.at = across,
            Message::Plane(PlaneMoved::Down(down)) => self.plane.1.at = down,
            Message::Plane(PlaneMoved::Zoomed { .. }) => {}

            Message::Plane(PlaneMoved::Fits(fit)) => {
                let most = |side: f32| f64::from((SIDE_OF_THE_PLANE * fit.scale - side).max(0.0));

                self.plane = (
                    PlaneSpan {
                        most: most(fit.width),
                        ..self.plane.0
                    },
                    PlaneSpan {
                        most: most(fit.height),
                        ..self.plane.1
                    },
                );
            }

            Message::Written(text) => {
                self.mixer.write(text);
            }

            Message::Date(day) => {
                self.day = day;
                self.month = day.first_of_month();
            }

            Message::Grove(pick) => Rc::make_mut(&mut self.grove).take(&pick, 3),

            Message::UnfoldRow(row) => {
                self.unfolded_row = (self.unfolded_row != Some(row)).then_some(row);
            }

            Message::Greet => {
                self.presses += 1;
                desk.say(format!("Hello {}", self.name));
            }

            Message::Ask => desk.ask(Question::new(
                "Forget the name?".to_owned(),
                self.name.clone(),
                "Forget",
                Message::Forget,
            )),
        }
    }

    fn appearance(&self) -> Option<Appearance> {
        Some(self.appearance)
    }

    fn commands(&self) -> Vec<Command<Message>> {
        vec![
            Command::new(Icon::Check, "Greet", Message::Greet)
                .on(Chord::new(Modifiers::CONTROL, Key::Letter('g'))),
            Command::new(Icon::Trash, "Forget the name", Message::Ask),
        ]
    }
}

fn path_of_a_folder() -> Element<Message> {
    let parents = ["Home", "Pictures"]
        .into_iter()
        .map(|text| Crumb {
            picture: None,
            text: text.to_owned(),
            means: Message::Greet,
            menu: None,
        })
        .collect();

    Element::Trail(Box::new(Trail {
        parents,
        name: "Holiday".to_owned(),
        about: "20 items".to_owned(),
        parents_as: vde_toolkit::widgets::Size::Plain,
        leads_to_others: false,
        about_tone: Tone::Faint,
        means: Some(Message::Greet),
        menu: None,
    }))
}

fn main() -> ExitCode {
    vde_core::outcome(
        "gallery",
        vde_toolkit::run(Gallery {
            name: String::new(),
            password: Secret::default(),
            is_hidden: true,
            notes: Document::default(),
            is_on: true,
            appearance: Appearance::Dark,
            level: 0.4,
            presses: 0,
            chosen: Rc::default(),
            picture: shades(),
            is_asked_about: false,
            page: 0,
            fruit: 0,
            is_unfolded: false,
            days: [true, false, true],
            tab: 0,
            quarters: 0,
            colour: 0,
            unfolded_row: Some(0),
            rows_off: [false, true],
            box_ticked: true,
            is_trip_unfolded: true,
            grove: Rc::new(Chosen::default()),
            month: date(2027, 1, 1),
            day: date(2027, 1, 14),
            mixer: Mixer::default(),
            copies: 2.0,
            screen: CellPlace::new(),
            plane: (PlaneSpan::default(), PlaneSpan::default()),
        }),
    )
}
