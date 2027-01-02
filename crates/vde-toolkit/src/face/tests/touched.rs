use std::{collections::HashSet, rc::Rc, time::Instant};

use vde_config::TileSize;
use vde_core::Rgb;
use vde_wayland::{Pointed, PointerButton};
use vde_widgets::{Entry, Icon, Moving, Number, Shape};

use super::face;
use crate::{
    app::App,
    desk::Desk,
    element::{
        Area, BarButton, Cell, Choice, Column, Crumb, Drops, Element, End, Fold, Footed, Ground,
        Head, Item, Leads, Leaf, Line, Menus, Offer, Offers, Plate, Said, Setting, Shown, Sight,
        Sign, Spot, Stepper, Swatch, Text, Tick, Ticked, Toggle, Tone, Typing,
    },
    face::Face,
    page::Deed,
    quick::{Chip, Heed, Quick, Row, RowEnd, Seek, Slider, Square, Switch, Title},
};

type Made = Rc<dyn Fn() -> Element<u8>>;

const LEAF: &str = "leaf";

struct One(Made);

struct WithALeaf;

impl App for One {
    type Message = u8;

    fn title(&self) -> String {
        "Touched".to_owned()
    }

    fn view(&self) -> Element<u8> {
        Element::around(40.0, 40.0, (self.0)())
    }

    fn update(&mut self, _: u8, _: &mut Desk<u8>) {}
}

impl App for WithALeaf {
    type Message = u8;

    fn title(&self) -> String {
        "A leaf".to_owned()
    }

    fn view(&self) -> Element<u8> {
        Element::button("Open", 0)
    }

    fn leaf(&self, _: &str) -> Option<Leaf<u8>> {
        Some(Leaf {
            view: Element::scrolled("rows of the leaf", Element::column(rows(40))),
            wide: 380.0,
            tallest: 400.0,
        })
    }

    fn update(&mut self, _: u8, desk: &mut Desk<u8>) {
        desk.raise(LEAF);
    }
}

fn menu() -> Menus<u8> {
    Rc::new(|| {
        vec![vec![Entry {
            means: 1,
            icon: Icon::Trash,
            text: "Remove".to_owned(),
            about: String::new(),
            chords: Vec::new(),
            marked: None,
        }]]
    })
}

fn rows(count: u8) -> Vec<Element<u8>> {
    (0..count).map(row).collect()
}

fn row(place: u8) -> Element<u8> {
    Area {
        means: Some(place),
        menu: Some(menu()),
        least: 34.0,
        ..Area::of(
            format!("row {place}"),
            Element::text(format!("Row {place}")),
        )
    }
    .into()
}

fn number() -> Number {
    Number {
        value: 20.0,
        least: 0.0,
        most: 100.0,
        step: 1.0,
        unit: "%",
        is_whole: true,
        is_slid: true,
        is_said_at_the_end: false,
    }
}

fn choices() -> Vec<Choice<u8>> {
    ["Well", "Better", "Best"]
        .into_iter()
        .map(|text| Choice {
            text: text.to_owned(),
            tone: Tone::Plain,
            means: 1,
        })
        .collect()
}

fn setting(control: impl Fn() -> Setting<u8> + 'static) -> Made {
    Rc::new(move || Element::setting("A setting", "", control(), None))
}

fn quick(part: impl Fn() -> Quick<u8> + 'static) -> Made {
    Rc::new(move || part().into())
}

fn row_ending_with(end: RowEnd<u8>) -> Quick<u8> {
    Quick::Row(Row {
        end,
        ..Row::of(Icon::Network, "A row")
    })
}

fn controls() -> Vec<(&'static str, Made)> {
    let of = |made: fn() -> Element<u8>| -> Made { Rc::new(made) };
    let options = || vec![("Well".to_owned(), 1), ("Better".to_owned(), 2)];

    vec![
        (
            "switch",
            setting(|| Setting::Switch {
                is_on: false,
                turned: 1,
            }),
        ),
        (
            "switch that is on",
            setting(|| Setting::Switch {
                is_on: true,
                turned: 1,
            }),
        ),
        (
            "switch that waits",
            setting(|| Setting::Turning {
                is_on: true,
                turned: 1,
            }),
        ),
        (
            "slider of a setting",
            setting(|| Setting::Slider {
                of: String::new(),
                number: number(),
                slid: Rc::new(|_| 1),
            }),
        ),
        ("slider", of(|| Element::Slider(number(), Rc::new(|_| 1)))),
        ("track", of(|| Element::Track(number(), Rc::new(|_| 1)))),
        (
            "choice",
            setting(move || Setting::Choice {
                options: options(),
                chosen: Some(1),
            }),
        ),
        (
            "icons",
            setting(|| Setting::Icons {
                options: vec![(Icon::Sun, 1), (Icon::Moon, 2)],
                chosen: Some(1),
            }),
        ),
        (
            "several",
            setting(|| Setting::Several {
                options: vec![("60".to_owned(), true, 1), ("144".to_owned(), false, 2)],
            }),
        ),
        (
            "colours",
            setting(|| Setting::Colours {
                options: vec![(Rgb::new(200, 90, 90), 1), (Rgb::new(90, 90, 200), 2)],
                chosen: Some(1),
                more: Vec::<Swatch<u8>>::new(),
            }),
        ),
        (
            "stepper",
            setting(|| {
                Setting::Stepped(Stepper {
                    name: "A time".to_owned(),
                    text: "20:00".to_owned(),
                    leaf: LEAF,
                    wheeled: Rc::new(|_| 1),
                })
            }),
        ),
        (
            "drop-down",
            setting(|| Setting::Drops {
                text: "Inter".to_owned(),
                drops: Drops::Menu(menu()),
            }),
        ),
        (
            "offers",
            setting(|| {
                Setting::Offers(Offers {
                    all: vec![Offer {
                        text: "Inter".to_owned(),
                        picture: None,
                        means: 1,
                    }],
                    chosen: Some(0),
                    unless_chosen: String::new(),
                })
            }),
        ),
        (
            "button of a setting",
            setting(|| Setting::Press {
                text: "Change…".to_owned(),
                means: Some(1),
            }),
        ),
        (
            "chords",
            setting(|| Setting::Chords {
                chords: Vec::new(),
                struck: Rc::new(|_| 1),
            }),
        ),
        (
            "button beside what is said",
            setting(|| {
                Setting::Said(Said {
                    beside: Some((Icon::Copy, 1)),
                    ..Said::of("192.0.2.1")
                })
            }),
        ),
        (
            "setting that folds",
            setting(|| Setting::Folds {
                is_open: false,
                turned: 1,
            }),
        ),
        (
            "sign before a setting",
            Rc::new(|| Element::setting("A setting", "", Setting::Told("x".to_owned()), Some(1))),
        ),
        (
            "spinner",
            of(|| Element::spinner("spun", "Copies", number(), |_| 1)),
        ),
        ("button", of(|| Element::button("Press", 1))),
        ("main button", of(|| Element::main_button("Press", 1))),
        ("icon", of(|| Element::icon(Icon::Trash, Some(1)))),
        (
            "bar button",
            of(|| {
                Element::BarButton(BarButton {
                    icon: Some(Icon::Pencil),
                    swatch: None,
                    text: String::new(),
                    is_chosen: true,
                    is_main: false,
                    is_small: false,
                    leads: Leads::Nowhere,
                    means: Some(1),
                    menu: None,
                })
            }),
        ),
        (
            "quiet button",
            of(|| Element::Quiet {
                text: "Skip".to_owned(),
                means: Some(1),
                is_small: true,
            }),
        ),
        (
            "item",
            of(|| {
                Element::Item(Item {
                    icon: Some(Icon::File),
                    picture: None,
                    text: "An item".to_owned(),
                    tone: Tone::Plain,
                    about: String::new(),
                    is_chosen: false,
                    means: Some(1),
                    menu: None,
                })
            }),
        ),
        (
            "chosen item",
            of(|| {
                Element::Item(Item {
                    icon: None,
                    picture: None,
                    text: "An item".to_owned(),
                    tone: Tone::Plain,
                    about: String::new(),
                    is_chosen: true,
                    means: Some(1),
                    menu: None,
                })
            }),
        ),
        (
            "cell",
            of(|| {
                Element::Cell(Cell {
                    name: "A file".to_owned(),
                    icon: Icon::File,
                    picture: None,
                    side: 48.0,
                    tone: Tone::Plain,
                    is_chosen: false,
                    means: Some(1),
                    menu: None,
                })
            }),
        ),
        (
            "line",
            of(|| {
                Element::Line(Line {
                    icon: Icon::File,
                    picture: None,
                    side: 20.0,
                    text: "A file".to_owned(),
                    tone: Tone::Plain,
                    after: None,
                    ends_with: None,
                    columns: Vec::<Column>::new(),
                    is_chosen: false,
                    means: Some(1),
                    menu: None,
                })
            }),
        ),
        (
            "heads",
            of(|| {
                Element::Heads(vec![Head {
                    text: "Name".to_owned(),
                    wide: None,
                    is_at_the_end: false,
                    is_falling: None,
                    inset: 0.0,
                    total: None,
                    total_tone: Tone::Plain,
                    means: 1,
                    resized: None,
                    menu: None,
                }])
            }),
        ),
        (
            "crumbs",
            of(|| {
                Element::Crumbs(
                    vec![Crumb {
                        picture: None,
                        text: "Home".to_owned(),
                        means: 1,
                        menu: None,
                    }],
                    None,
                )
            }),
        ),
        (
            "sign",
            of(|| {
                Element::Sign(Sign {
                    means: Some(1),
                    ..Sign::of(Icon::Bluetooth)
                })
            }),
        ),
        ("switcher", of(|| Element::Switcher(choices(), Some(1)))),
        ("choices", of(|| Element::Choices(choices(), Some(1)))),
        ("segmented", of(|| Element::Segmented(choices(), Some(1)))),
        (
            "spot",
            of(|| Element::Spot(Spot::of(Icon::House, "Home", 1))),
        ),
        (
            "picture to choose",
            of(|| {
                Element::Shown(Shown {
                    name: "Waves".to_owned(),
                    tall: 60.0,
                    draw: Rc::new(|_, _| {}),
                    is_chosen: false,
                    is_open: false,
                    means: Some(1),
                    menu: None,
                })
            }),
        ),
        (
            "sight",
            of(|| {
                Element::Sight(Sight {
                    picture: None,
                    icon: Icon::Screen,
                    sign: None,
                    name: "A screen".to_owned(),
                    about: String::new(),
                    is_chosen: false,
                    means: Some(1),
                })
            }),
        ),
        (
            "plate",
            of(|| {
                Element::Plate(Plate {
                    means: Some(1),
                    ..Plate::of(Icon::Strong, "Cabin")
                })
            }),
        ),
        (
            "plate with a switch",
            of(|| {
                Element::Plate(Plate {
                    end: End::Switch(false, 1),
                    ..Plate::of(Icon::Shield, "Work")
                })
            }),
        ),
        (
            "toggles of a field",
            of(|| {
                Element::Toggled(
                    Typing {
                        key: "sought".to_owned(),
                        text: String::new(),
                        unless_typed: String::new(),
                        icon: None,
                        takes_the_keys: false,
                        is_wide: true,
                        selects: None,
                        typed: Rc::new(|_| 1),
                        entered: None,
                    },
                    vec![Toggle {
                        text: "Aa".to_owned(),
                        is_underlined: false,
                        is_on: false,
                        told: "Match case".to_owned(),
                        means: 1,
                    }],
                )
            }),
        ),
        ("area", of(|| row(1))),
        (
            "chosen area",
            of(|| {
                Area {
                    ground: Ground::Card,
                    is_chosen: true,
                    means: Some(1),
                    least: 34.0,
                    ..Area::of("chosen", Element::text("Chosen"))
                }
                .into()
            }),
        ),
        (
            "footed",
            of(|| {
                Element::Footed(vec![Footed {
                    picture: Rc::new(|_, _| {}),
                    tall: 80.0,
                    icon: Icon::Sun,
                    name: "Light".to_owned(),
                    is_lit: false,
                    chip: None,
                    word: None,
                    means: 1,
                    foot: None,
                }])
            }),
        ),
        (
            "fold",
            of(|| {
                Element::Folding(vec![Fold {
                    key: "fold".to_owned(),
                    icon: Icon::File,
                    picture: None,
                    name: "A rule".to_owned(),
                    aside: String::new(),
                    warning: String::new(),
                    about: "What it does".to_owned(),
                    switch: "Use it".to_owned(),
                    is_on: true,
                    means: 1,
                    turned: 2,
                    carried: Rc::new(|_| 3),
                    menu: None,
                    shows: None,
                }])
            }),
        ),
        (
            "tick",
            of(|| {
                Element::Tick(Tick {
                    ticked: Ticked::No,
                    text: "Keep it".to_owned(),
                    means: Some(1),
                })
            }),
        ),
        ("what unfolds", of(|| Element::Unfolds(false, 1))),
        (
            "what raises a leaf",
            of(|| {
                Element::Raises(
                    LEAF,
                    Box::new(Element::Text(Text {
                        text: "20:00".to_owned(),
                        ..Text::default()
                    })),
                )
            }),
        ),
        (
            "tile",
            quick(|| {
                Quick::Switch(Switch {
                    icon: Icon::Strong,
                    name: "Wi-Fi".to_owned(),
                    about: "On".to_owned(),
                    is_on: true,
                    is_working: false,
                    failed: None,
                    means: Some(1),
                    deeper: None,
                    size: TileSize::Medium,
                    menu: None,
                })
            }),
        ),
        (
            "level",
            quick(|| {
                Quick::Slider(Slider {
                    key: "volume".to_owned(),
                    lead: crate::quick::Lead::Named {
                        icon: Icon::Sun,
                        picture: None,
                        name: "Light".to_owned(),
                        is_long: false,
                    },
                    number: number(),
                    said: "20 %".to_owned(),
                    is_muted: false,
                    slid: Rc::new(|_| 1),
                    end: None,
                    keeps_room: false,
                })
            }),
        ),
        (
            "place in a song",
            quick(|| {
                Quick::Seek(Seek {
                    gone: "0:10".to_owned(),
                    whole: "3:00".to_owned(),
                    share: 0.2,
                    sought: Some(Rc::new(|_| 1)),
                })
            }),
        ),
        (
            "row with a switch",
            quick(|| row_ending_with(RowEnd::Switch(false, 1))),
        ),
        (
            "button of a row",
            quick(|| row_ending_with(RowEnd::Press("Pair".to_owned(), 1))),
        ),
        ("what plays", quick(|| row_ending_with(RowEnd::Play(1)))),
        (
            "switch of a title",
            quick(|| {
                Quick::Title(Title {
                    name: "Wi-Fi".to_owned(),
                    back: None,
                    turned: Some((true, 1)),
                    working: None,
                })
            }),
        ),
        (
            "way back",
            quick(|| {
                Quick::Title(Title {
                    name: "Wi-Fi".to_owned(),
                    back: Some(1),
                    turned: None,
                    working: None,
                })
            }),
        ),
        ("chip", quick(|| Quick::Chip(Chip::of("Settings", 1)))),
        (
            "squares",
            quick(|| {
                Quick::Squares(
                    28.0,
                    vec![Square {
                        icon: Icon::Playing,
                        means: Some(1),
                        told: "Play".to_owned(),
                    }],
                )
            }),
        ),
        (
            "button that settles",
            quick(|| {
                Quick::Heed(Heed {
                    icon: Icon::Trouble,
                    text: "In use".to_owned(),
                    press: Some(("Mute".to_owned(), 1)),
                })
            }),
        ),
    ]
}

fn lit<A: App>(face: &Face<A>) -> HashSet<u64> {
    face.shapes
        .iter()
        .chain(&face.risen)
        .filter_map(|shape| match shape {
            Shape::Moving(Moving::Glow {
                who, is_on: true, ..
            }) => Some(*who),
            _ => None,
        })
        .collect()
}

fn outlines<A: App>(shapes: &[Shape], face: &Face<A>, who: u64) -> bool {
    let rect = face.page.of(who).unwrap().rect;

    shapes
        .iter()
        .any(|shape| matches!(shape, Shape::Border { rect: at, .. } if *at == rect))
}

fn points_at<A: App>(face: &mut Face<A>, at: (f32, f32)) {
    super::point(face, at);
    face.settle(Instant::now());
}

fn presses<A: App>(face: &mut Face<A>, button: PointerButton) {
    face.point(Pointed::Pressed { button, at: 0 }, Instant::now());
    face.settle(Instant::now());
}

fn lets_go<A: App>(face: &mut Face<A>, button: PointerButton) {
    face.point(Pointed::Released { button }, Instant::now());
    face.settle(Instant::now());
}

fn middle_of(rect: vde_widgets::Rect) -> (f32, f32) {
    (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0)
}

fn place_to_press(face: &Face<One>) -> ((f32, f32), bool) {
    face.page
        .targets
        .iter()
        .rev()
        .find_map(|target| {
            let is_opened_by_a_press = matches!(
                target.deed,
                Deed::OpenTheMenu | Deed::Offer(_) | Deed::Strike(_)
            );

            match &target.deed {
                Deed::Nothing | Deed::Type { .. } | Deed::Widen(_) => None,
                Deed::Choose { parts, .. } => Some((middle_of(parts[0]), false)),
                _ => Some((middle_of(target.rect), is_opened_by_a_press)),
            }
        })
        .unwrap()
}

#[test]
fn every_control_is_lit_as_it_is_pointed_at_and_again_as_it_is_held() {
    let mut unlit = Vec::new();

    for (name, made) in controls() {
        let mut face = face(One(made));

        let at_rest = lit(&face);
        let (place, is_opened_by_a_press) = place_to_press(&face);

        points_at(&mut face, place);

        let pointed = lit(&face);

        if pointed.is_subset(&at_rest) {
            unlit.push((name, "pointed at"));
        }

        if is_opened_by_a_press {
            continue;
        }

        presses(&mut face, PointerButton::Left);

        if lit(&face).is_subset(&pointed) {
            unlit.push((name, "held"));
        }
    }

    assert_eq!(unlit, []);
}

#[test]
fn the_row_a_menu_belongs_to_stays_marked_until_the_menu_is_gone() {
    let mut face = face(One(Rc::new(|| Element::column(rows(4)))));
    let second = crate::page::who_of_an_area("row 1");

    let at = middle_of(face.page.of(second).unwrap().rect);
    let rest = lit(&face);

    points_at(&mut face, at);

    let pointed = lit(&face);

    presses(&mut face, PointerButton::Right);
    lets_go(&mut face, PointerButton::Right);
    points_at(&mut face, (400.0, 20.0));

    assert!(face.over.is_some());
    assert_eq!(lit(&face), pointed);
    assert!(outlines(&face.shapes, &face, second));

    face.close_what_is_raised(Instant::now());
    face.settle(Instant::now());

    assert_eq!(lit(&face), rest);
    assert!(!outlines(&face.shapes, &face, second));
}

#[test]
fn a_button_that_opens_a_menu_stays_lit_and_has_no_outline() {
    let mut face = face(One(setting(|| Setting::Drops {
        text: "Inter".to_owned(),
        drops: Drops::Menu(menu()),
    })));

    let (place, _) = place_to_press(&face);
    let who = face.page.at(place.0, place.1).unwrap().who;

    points_at(&mut face, place);

    let pointed = lit(&face);

    presses(&mut face, PointerButton::Left);
    lets_go(&mut face, PointerButton::Left);

    assert!(face.over.is_some());
    assert!(lit(&face).is_superset(&pointed));
    assert!(!outlines(&face.shapes, &face, who));
}

#[test]
fn a_row_of_a_leaf_stays_marked_while_its_menu_is_open() {
    let mut face = face(WithALeaf);

    let (x, y) = middle_of(face.page.targets[0].rect);

    points_at(&mut face, (x, y));
    presses(&mut face, PointerButton::Left);
    lets_go(&mut face, PointerButton::Left);
    face.settle(Instant::now());

    let second = crate::page::who_of_an_area("row 1");
    let at = middle_of(face.page.of(second).unwrap().rect);

    points_at(&mut face, at);
    presses(&mut face, PointerButton::Right);
    lets_go(&mut face, PointerButton::Right);

    assert!(face.has_a_menu_on_the_leaf());
    assert!(outlines(&face.risen, &face, second) || outlines(&face.shapes, &face, second));
}

#[test]
fn a_leaf_that_opens_again_begins_at_its_top() {
    let mut face = face(WithALeaf);

    let button = middle_of(face.page.targets[0].rect);
    let opens = |face: &mut Face<WithALeaf>| {
        points_at(face, button);
        face.say(0, Instant::now());
        face.settle(Instant::now());
    };
    let scrolled = |face: &Face<WithALeaf>| {
        face.page
            .regions
            .iter()
            .find(|region| region.key == "rows of the leaf")
            .map(|region| region.scrolled)
    };

    opens(&mut face);
    face.regions.insert("rows of the leaf".to_owned(), 200.0);
    face.is_stale = true;
    face.settle(Instant::now());

    assert_eq!(scrolled(&face), Some(200.0));

    face.close_what_is_raised(Instant::now());
    face.settle(Instant::now());
    opens(&mut face);

    assert_eq!(scrolled(&face), Some(0.0));
}
