use std::{
    collections::HashSet,
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant},
};

use vde_aloud::{Act, Node, Role, State};
use vde_config::Settings;
use vde_core::{Chord, Edge, Key, KeyEvent, Keypad, Modifiers, Rgb, Size};
use vde_theme::{Appearance, Theme, Wear};
use vde_wayland::{
    Arrived, Bearing, Gift, LINES_A_NOTCH, Pointed, PointerButton, PointerShape, SCALE_ONE, Sides,
    Source, States,
};
use vde_widgets::{
    Asked, Book, Control, Entrance, Entry, Field, GrowsFrom, Icon, Measure, Moment, Mover, Moving,
    Pane, Part, Question, Rect, Said, Section, Shape, Stand, Tab, Tabs, Tiles, mixed, named,
};

use super::{Face, Over};
use crate::{
    app::{App, Asking, Command, Heeded, Input, Place, TabAsked},
    desk::{Desk, Wish},
    dock::{Dock, Docked, Half, Knob, Lines, Tile, Told as Words},
    element::{
        Area, Aside, BarButton, Canvas, Choice, Column, Dialog, Element, Footed, Frame, Halves,
        Hand, Head, Item, Leads, Leaf, Line, Many, Offer, Offers, Said as Value, Setting, Shuffle,
        Sign, Steered, Stepper, Stretches, Stroke, Tone, Typing, Zoom,
    },
    extent::Extent,
    mirror::Mirror,
    news::{Cut, Lies, Lift, Lifting, News, Pile},
    page::{Deed, Widened},
    picking::{Carried, Chosen, Pick, Picks},
    stepping::Stepping,
    touch::{Finger, Touch},
};

mod album;
mod apart;
mod between;
mod dialogs;
mod flights;
mod months;
mod pads;
mod panes;
mod planes;
mod prompts;
mod room_to_read;
mod scales;
mod spins;
mod steady;
mod tab_menus;
mod ticks;
mod touched;
mod trees;

#[derive(Clone, Debug, PartialEq)]
pub enum Message {
    Written(String),
    Entered,
    Pressed(u8),
    Slid(f64),
    Asked,
    Sure,
    Shuffled(&'static str, Shuffle),
}

#[derive(Default)]
pub struct Sample {
    pub written: String,
    pressed: Vec<u8>,
    entered: u8,
    level: f64,
    is_sure: bool,
    tabs: Option<Tabs>,
    is_a_book: bool,
    page: &'static str,
    turned: Vec<Asked>,
    sections: Vec<Option<usize>>,
    appearance: Option<Appearance>,
    order: Vec<&'static str>,
    let_go: Vec<&'static str>,
}

impl Book for Sample {
    fn sections(&self) -> Vec<Section> {
        let section = |name, icon, groups| Section {
            name,
            icon,
            groups,
            head: None,
        };

        vec![
            section("Look", Icon::Look, vec!["Colours"]),
            section("Sound", Icon::Loud, Vec::new()),
        ]
    }

    fn fields(&self) -> Vec<Field> {
        let switch = Control::switch(false);

        vec![Field {
            group: "Colours",
            ..Field::new(
                "dark",
                "Dark",
                "Whether it is dark",
                switch.clone(),
                &switch,
            )
        }]
    }
}

impl App for Sample {
    type Message = Message;

    fn title(&self) -> String {
        "Sample".to_owned()
    }

    fn page(&self) -> String {
        self.page.to_owned()
    }

    fn view(&self) -> Element<Message> {
        if !self.order.is_empty() {
            let button = |(place, name): (usize, &&'static str)| {
                let name = *name;

                Element::button(name, Message::Pressed(place as u8))
                    .shuffled(name, move |shuffle| Message::Shuffled(name, shuffle))
            };

            return Element::row(self.order.iter().enumerate().map(button).collect());
        }

        let mut entry = match Element::typing("name", &self.written, Message::Written) {
            Element::Typing(typing) => typing,
            _ => unreachable!(),
        };

        entry.takes_the_keys = true;
        entry.entered = Some(Message::Entered);

        let item = |place: u8| {
            Element::Item(Item {
                icon: None,
                picture: None,
                text: format!("Item {place}"),
                tone: Tone::Plain,
                about: String::new(),
                is_chosen: false,
                means: Some(Message::Pressed(place)),
                menu: Some(Rc::new(move || {
                    vec![vec![Entry {
                        means: Message::Pressed(100 + place),
                        icon: Icon::Open,
                        text: "Open".to_owned(),
                        about: String::new(),
                        chords: Vec::new(),
                        marked: None,
                    }]]
                })),
            })
        };
        let level = Element::Setting {
            name: "Level".to_owned(),
            about: String::new(),
            control: Setting::Slider {
                of: String::new(),
                number: vde_widgets::Number {
                    value: self.level,
                    least: 0.0,
                    most: 10.0,
                    step: 0.5,
                    unit: "",
                    is_whole: false,
                    is_slid: true,
                    is_said_at_the_end: false,
                },
                slid: Rc::new(Message::Slid),
            },
            before: None,
        };

        Element::column(
            [Element::Typing(entry), level]
                .into_iter()
                .chain((0..40).map(item))
                .collect(),
        )
    }

    fn update(&mut self, message: Message, desk: &mut Desk<Message>) {
        match message {
            Message::Written(text) => self.written = text.to_lowercase(),
            Message::Entered => self.entered += 1,
            Message::Pressed(place) => self.pressed.push(place),
            Message::Slid(level) => self.level = level,
            Message::Sure => self.is_sure = true,
            Message::Shuffled(name, Shuffle::LetGo) => self.let_go.push(name),
            Message::Shuffled(name, Shuffle::Away) => self.order.retain(|other| *other != name),

            Message::Shuffled(name, Shuffle::To(place)) => {
                self.order.retain(|other| *other != name);
                self.order.insert(place, name);
            }

            Message::Asked => desk.ask(Question::new(
                "Sure?".to_owned(),
                String::new(),
                "Yes",
                Message::Sure,
            )),
        }
    }

    fn appearance(&self) -> Option<Appearance> {
        self.appearance
    }

    fn commands(&self) -> Vec<Command<Message>> {
        vec![
            Command::new(Icon::Trash, "Ask", Message::Asked)
                .on(Chord::new(Modifiers::CONTROL, Key::Letter('k'))),
        ]
    }

    fn has_settings(&self) -> bool {
        true
    }

    fn tabs(&self) -> Option<&Tabs> {
        self.tabs.as_ref()
    }

    fn tab_asked(&mut self, asked: TabAsked, _: &mut Desk<Message>) {
        let Some(tabs) = &mut self.tabs else {
            return;
        };

        match asked {
            TabAsked::Open => {
                tabs.open_beside_the_focused(Tab::of(Pane::new("new".to_owned())));
            }

            TabAsked::Focus(tab) => {
                tabs.focus(tab);
            }

            TabAsked::Close(tab) => {
                tabs.close(tab);
            }

            TabAsked::Move(tab, place) => tabs.move_to(tab, place),
            TabAsked::OpenTheSettings => self.is_a_book = true,
            TabAsked::LeaveTheSettings => self.is_a_book = false,
        }
    }

    fn book(&self) -> Option<&dyn Book> {
        self.is_a_book.then_some(self)
    }

    fn view_of_the_section(&self, section: usize) -> Option<Element<Message>> {
        (section == 1).then(|| {
            Element::column(vec![
                Element::button("Louder", Message::Pressed(7)),
                Element::typing("name", &self.written, Message::Written),
            ])
        })
    }

    fn section_turned(&mut self, section: Option<usize>, _: &mut Desk<Message>) {
        self.sections.push(section);
    }

    fn book_asked(&mut self, asked: Asked, _: &mut Desk<Message>) {
        self.turned.push(asked);
    }
}

struct Bar;

impl App for Bar {
    type Message = ();

    fn title(&self) -> String {
        "Bar".to_owned()
    }

    fn place(&self) -> Place {
        Place::Panel {
            edge: Edge::Bottom,
            thickness: 36,
            bearing: Bearing::default(),
            yields: false,
        }
    }

    fn view(&self) -> Element<()> {
        Element::row(vec![Element::Spread, Element::text("Now")])
    }

    fn update(&mut self, (): (), _: &mut Desk<()>) {}
}

#[derive(Default)]
struct Loudness {
    turned: Vec<i32>,
}

impl App for Loudness {
    type Message = i32;

    fn title(&self) -> String {
        "Loudness".to_owned()
    }

    fn view(&self) -> Element<i32> {
        let sign = Element::Sign(Sign {
            text: "50%".to_owned(),
            wheeled: Some(Rc::new(|down| down)),
            ..Sign::of(Icon::Loud)
        });

        Element::column(
            std::iter::once(sign)
                .chain((0..200).map(|_| Element::text("Song")))
                .collect(),
        )
    }

    fn update(&mut self, down: i32, _: &mut Desk<i32>) {
        self.turned.push(down);
    }
}

#[derive(Default)]
struct Chooser {
    taken: Vec<u8>,
    asked: Vec<String>,
}

impl App for Chooser {
    type Message = u8;

    fn title(&self) -> String {
        "Chooser".to_owned()
    }

    fn place(&self) -> Place {
        Place::Overlay
    }

    fn begin(&mut self, desk: &mut Desk<u8>) {
        desk.show_the_commands();
    }

    fn view(&self) -> Element<u8> {
        Element::Spread
    }

    fn commands(&self) -> Vec<Command<u8>> {
        vec![
            Command::new(Icon::Window, "First", 1),
            Command::new(Icon::Window, "Second", 2),
        ]
    }

    fn asks_for_a_command_by(&self) -> Option<Asking> {
        Some(Asking {
            unless_typed: "Search",
            nothing: "Nothing",
            is_in_two_lines: false,
            hangs_at: None,
        })
    }

    fn is_asked_for_a_command(&mut self, typed: &str, desk: &mut Desk<u8>) {
        self.asked.push(typed.to_owned());

        if typed == "turn off" {
            desk.ask(Question::new(
                "Turn off?".to_owned(),
                String::new(),
                "Turn off",
                9,
            ));
        }
    }

    fn update(&mut self, message: u8, desk: &mut Desk<u8>) {
        self.taken.push(message);
        desk.close();
    }
}

#[derive(Default)]
struct Sheet {
    strokes: Vec<Stroke>,
    goes_past_its_edges: bool,
    is_steered: bool,
}

impl App for Sheet {
    type Message = Stroke;

    fn title(&self) -> String {
        "Sheet".to_owned()
    }

    fn place(&self) -> Place {
        Place::Cover
    }

    fn view(&self) -> Element<Stroke> {
        let sheet = Element::Spread.stroked(|stroke| stroke);

        if !self.is_steered {
            return sheet;
        }

        sheet.steered(Steered {
            key: "sheet".to_owned(),
            name: "Sheet".to_owned(),
            told: String::new(),
            is_holding: false,
            said: Rc::new(|_| Stroke::Ends),
        })
    }

    fn strokes_past_its_edges(&self) -> bool {
        self.goes_past_its_edges
    }

    fn update(&mut self, stroke: Stroke, _: &mut Desk<Stroke>) {
        self.strokes.push(stroke);
    }
}

#[derive(Default)]
struct Listener {
    heard: Vec<&'static str>,
}

impl App for Listener {
    type Message = ();

    fn title(&self) -> String {
        "Listener".to_owned()
    }

    fn place(&self) -> Place {
        Place::Overlay
    }

    fn view(&self) -> Element<()> {
        Element::Spread
    }

    fn update(&mut self, (): (), _: &mut Desk<()>) {}

    fn hears(&mut self, input: Input<'_>, _: Rect, _: &Measure, desk: &mut Desk<()>) -> Heeded {
        self.heard.push(match input {
            Input::Key(_) => "key",
            Input::Text(_) => "text",
            Input::Held(_) => "held",
            Input::Pointed(_) => "pointed",
            Input::Pressed(..) => "pressed",
            Input::Released(..) => "released",
            Input::Wheeled(..) => "wheeled",
            Input::Rested(_) => "rested",
        });

        if matches!(input, Input::Pressed(_, PointerButton::Right)) {
            desk.offer(vec![vec![Entry {
                means: (),
                icon: Icon::Open,
                text: "Open".to_owned(),
                about: String::new(),
                chords: Vec::new(),
                marked: None,
            }]]);
        }

        Heeded::Anew
    }
}

#[test]
fn a_program_that_draws_itself_is_told_of_what_is_done_and_of_a_pointer_that_moved() {
    let mut face = face(Listener::default());
    let now = Instant::now();

    point(&mut face, (10.0, 10.0));
    point(&mut face, (10.0, 10.0));

    assert!(face.app.heard.is_empty());

    point(&mut face, (20.0, 10.0));
    face.typed(&KeyEvent::pressed(Key::Enter, Modifiers::NONE), now);
    face.insert("a", now);
    face.is_told_what_is_held(Modifiers::SUPER, now);
    face.point(
        Pointed::Pressed {
            button: PointerButton::Left,
            at: 0,
        },
        now,
    );
    face.point(
        Pointed::Released {
            button: PointerButton::Left,
        },
        now,
    );

    assert_eq!(
        face.app.heard,
        ["pointed", "key", "text", "held", "pressed", "released"]
    );
}

#[test]
fn a_pointer_that_rests_is_told_of_once() {
    let mut face = face(Listener::default());

    point(&mut face, (10.0, 10.0));
    point(&mut face, (20.0, 10.0));

    let later = Instant::now() + Duration::from_secs(2);

    assert!(face.until(Instant::now()).is_some());

    face.go_on(later);
    face.go_on(later + Duration::from_secs(2));

    assert_eq!(face.app.heard, ["pointed", "rested"]);
}

#[test]
fn leaving_a_menu_over_an_overlay_that_draws_itself_leaves_the_overlay_open() {
    let mut face = face(Listener::default());
    let now = Instant::now();

    point(&mut face, (10.0, 10.0));
    face.point(
        Pointed::Pressed {
            button: PointerButton::Right,
            at: 0,
        },
        now,
    );
    face.settle(now);
    face.typed(&KeyEvent::pressed(Key::Escape, Modifiers::NONE), now);
    face.typed(&KeyEvent::pressed(Key::Down, Modifiers::NONE), now);

    assert!(!face.wishes().contains(&Wish::Close));
    assert_eq!(face.app.heard, ["pressed", "key"]);
}

fn chooser() -> Face<Chooser> {
    let mut face = Face::new(
        Chooser::default(),
        &Settings::default(),
        Desk::default(),
        Measure::like(1.0, 8.0, 17.0),
    );

    let extent = Extent {
        width: 1000,
        height: 800,
        states: States {
            is_full_screen: true,
            ..States::default()
        },
        ..face.extent
    };

    face.fits(extent, None);
    face.settle(Instant::now());
    face
}

pub fn face<A: App>(app: A) -> Face<A> {
    let mut face = Face::new(
        app,
        &Settings::default(),
        Desk::default(),
        Measure::like(1.0, 8.0, 17.0),
    );

    face.is_still = true;
    face.settle(Instant::now());
    face
}

pub fn point<A: App>(face: &mut Face<A>, (x, y): (f32, f32)) {
    let margins = face.extent.margins();
    let moved = Pointed::Moved {
        x: f64::from(x) + f64::from(margins.left),
        y: f64::from(y) + f64::from(margins.top),
    };

    face.point(moved, Instant::now());
}

fn found<A: App>(face: &mut Face<A>, wanted: impl Fn(&Node) -> bool) -> Vec<Node> {
    fn gather(node: Node, wanted: &dyn Fn(&Node) -> bool, into: &mut Vec<Node>) {
        if wanted(&node) {
            into.push(node.clone());
        }

        for child in node.children {
            gather(child, wanted, into);
        }
    }

    let mut all = Vec::new();

    face.is_told_of_the_screen_reader(true);
    face.settle(Instant::now());
    gather(face.heard(true).window, &wanted, &mut all);
    all
}

fn click<A: App>(face: &mut Face<A>, at: (f32, f32), button: PointerButton) {
    point(face, at);
    face.point(Pointed::Pressed { button, at: 0 }, Instant::now());
    face.point(Pointed::Released { button }, Instant::now());
}

pub fn press<A: App>(face: &mut Face<A>, key: Key, held: Modifiers) {
    let text = match key {
        Key::Letter(letter) if held.is_empty() => letter.to_string(),
        _ => String::new(),
    };

    face.typed(
        &KeyEvent {
            text,
            ..KeyEvent::pressed(key, held)
        },
        Instant::now(),
    );
}

fn middle(rect: Rect) -> (f32, f32) {
    (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0)
}

fn target(face: &Face<Sample>, place: usize) -> Rect {
    face.page.targets[place].rect
}

fn part(face: &Face<Sample>, part: Part) -> (f32, f32) {
    middle(face.chrome.as_ref().unwrap().part_rect(part).unwrap())
}

fn is_written(face: &mut Face<Sample>, wanted: &str) -> bool {
    face.settle(Instant::now());
    face.shapes
        .iter()
        .any(|shape| matches!(shape, Shape::Text { text, .. } if text == wanted))
}

#[test]
fn what_is_typed_goes_to_the_field_and_what_the_program_makes_of_it_is_shown() {
    let mut face = face(Sample::default());

    for letter in ['A', 'b'] {
        press(&mut face, Key::Letter(letter), Modifiers::NONE);
    }

    assert_eq!(face.app.written, "ab");
    assert!(is_written(&mut face, "ab"));

    face.insert("C", Instant::now());
    press(&mut face, Key::Enter, Modifiers::NONE);

    assert_eq!(face.app.written, "abc");
    assert_eq!(face.app.entered, 1);

    press(&mut face, Key::Letter('a'), Modifiers::CONTROL);
    press(&mut face, Key::Letter('x'), Modifiers::CONTROL);

    assert_eq!(
        face.wishes(),
        [
            Wish::CopyPrimary("abc".to_owned()),
            Wish::Copy("abc".to_owned())
        ]
    );
    assert_eq!(face.app.written, "");
}

#[test]
fn what_is_typed_in_a_field_is_undone_in_runs_and_told_to_the_program() {
    let mut face = face(Sample::default());
    let family = "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}";

    for letter in ['a', 'b'] {
        press(&mut face, Key::Letter(letter), Modifiers::NONE);
    }

    face.paste(family, Instant::now());
    press(&mut face, Key::Backspace, Modifiers::NONE);

    assert_eq!(face.app.written, "ab");

    press(&mut face, Key::Letter('z'), Modifiers::CONTROL);

    assert_eq!(face.app.written, format!("ab{family}"));

    press(&mut face, Key::Letter('z'), Modifiers::CONTROL);

    assert_eq!(face.app.written, "ab");

    press(&mut face, Key::Letter('z'), Modifiers::CONTROL);

    assert_eq!(face.app.written, "");

    press(&mut face, Key::Letter('y'), Modifiers::CONTROL);
    press(
        &mut face,
        Key::Letter('z'),
        Modifiers::CONTROL | Modifiers::SHIFT,
    );

    assert_eq!(face.app.written, format!("ab{family}"));
}

#[test]
fn what_is_marked_in_a_field_goes_to_the_primary_selection_and_the_middle_button_pastes_it() {
    let mut face = face(Sample::default());

    for letter in ['a', 'b', 'c'] {
        press(&mut face, Key::Letter(letter), Modifiers::NONE);
    }

    face.wishes();
    press(&mut face, Key::Left, Modifiers::SHIFT);

    assert_eq!(face.wishes(), [Wish::CopyPrimary("c".to_owned())]);

    let field = target(&face, 0);
    let start = (field.x + 1.0, middle(field).1);
    let end = (field.right() - 1.0, middle(field).1);

    point(&mut face, start);
    face.point(
        Pointed::Pressed {
            button: PointerButton::Left,
            at: 1000,
        },
        Instant::now(),
    );
    point(&mut face, end);

    assert_eq!(face.wishes(), []);

    face.point(
        Pointed::Released {
            button: PointerButton::Left,
        },
        Instant::now(),
    );

    assert_eq!(face.wishes(), [Wish::CopyPrimary("abc".to_owned())]);

    click(&mut face, start, PointerButton::Middle);

    assert_eq!(face.wishes(), [Wish::PastePrimary]);

    face.paste("xy", Instant::now());

    assert_eq!(face.app.written, "xyabc");
}

#[test]
fn the_number_block_without_num_lock_works_like_the_ordinary_keys() {
    let mut face = face(Sample::default());

    for letter in ['a', 'b', 'c'] {
        press(&mut face, Key::Letter(letter), Modifiers::NONE);
    }

    press(&mut face, Key::Keypad(Keypad::Home), Modifiers::NONE);
    press(&mut face, Key::Keypad(Keypad::Delete), Modifiers::NONE);
    press(&mut face, Key::Keypad(Keypad::Right), Modifiers::NONE);
    press(&mut face, Key::Letter('x'), Modifiers::NONE);
    press(&mut face, Key::Keypad(Keypad::Enter), Modifiers::NONE);

    assert_eq!(face.app.written, "bxc");
    assert_eq!(face.app.entered, 1);

    press(&mut face, Key::Keypad(Keypad::Down), Modifiers::NONE);
    press(&mut face, Key::Keypad(Keypad::Down), Modifiers::NONE);
    press(&mut face, Key::Keypad(Keypad::Enter), Modifiers::NONE);

    assert_eq!(face.app.pressed, [0]);

    press(&mut face, Key::Letter('k'), Modifiers::CONTROL);
    press(&mut face, Key::Keypad(Keypad::Right), Modifiers::NONE);
    press(&mut face, Key::Keypad(Keypad::Left), Modifiers::NONE);
    press(&mut face, Key::Keypad(Keypad::Enter), Modifiers::NONE);

    assert!(face.app.is_sure);
}

#[test]
fn a_field_shows_no_mark_when_another_window_has_the_keys_but_keeps_its_place() {
    let mut face = face(Sample::default());

    assert_eq!(face.typed_at, None);

    let mut extent = face.extent;

    extent.states.is_active = true;
    face.fits(extent, None);
    face.settle(Instant::now());

    assert!(face.typed_at.is_some());
}

#[test]
fn a_press_counts_where_it_is_let_go() {
    let mut face = face(Sample::default());

    let (first, second) = (middle(target(&face, 3)), middle(target(&face, 4)));

    click(&mut face, first, PointerButton::Left);

    assert_eq!(face.app.pressed, [0]);
    assert_eq!(face.shape(), PointerShape::Arrow);

    let button = PointerButton::Left;

    face.point(Pointed::Pressed { button, at: 900 }, Instant::now());
    point(&mut face, second);
    face.point(Pointed::Released { button }, Instant::now());

    assert_eq!(face.app.pressed, [0]);
}

#[test]
fn the_keys_walk_the_page_and_bring_what_they_reach_into_view() {
    let mut face = face(Sample::default());

    press(&mut face, Key::Tab, Modifiers::NONE);
    press(&mut face, Key::Right, Modifiers::NONE);
    press(&mut face, Key::Right, Modifiers::NONE);

    assert_eq!(face.app.level, 1.0);

    press(&mut face, Key::End, Modifiers::NONE);
    face.settle(Instant::now());

    assert_eq!(face.scrolled, face.page.most);

    press(&mut face, Key::Enter, Modifiers::NONE);
    press(&mut face, Key::Up, Modifiers::NONE);
    press(&mut face, Key::Letter(' '), Modifiers::NONE);

    assert_eq!(face.app.pressed, [39, 38]);
}

#[test]
fn what_is_brought_into_view_leaves_the_keys_where_they_are() {
    struct Long;

    impl App for Long {
        type Message = String;

        fn title(&self) -> String {
            "Long".to_owned()
        }

        fn view(&self) -> Element<String> {
            let marked = Area {
                is_chosen: true,
                ..Area::of("marked", Element::text("Marked"))
            };

            Element::column(vec![
                Element::typing("name", "", std::convert::identity),
                Element::gap(4000.0),
                Element::from(marked),
            ])
        }

        fn update(&mut self, _: String, _: &mut Desk<String>) {}
    }

    let mut face = Face::new(
        Long,
        &Settings::default(),
        Desk::default(),
        Measure::like(1.0, 8.0, 17.0),
    );

    face.settle(Instant::now());
    face.typed(
        &KeyEvent::pressed(Key::Tab, Modifiers::NONE),
        Instant::now(),
    );

    let focused = face.focused;

    face.desk.bring_into_view("marked");
    face.take_back(Instant::now());
    face.is_stale = true;
    face.settle(Instant::now());

    assert!(focused.is_some());
    assert_eq!(face.focused, focused);
    assert!(face.scrolled > 3000.0);
}

#[derive(Default)]
struct Growing {
    lines: usize,
}

impl App for Growing {
    type Message = usize;

    fn title(&self) -> String {
        "Growing".to_owned()
    }

    fn stays_at_the_end(&self, region: &str) -> bool {
        region == "followed"
    }

    fn view(&self) -> Element<usize> {
        let lines = (0..self.lines)
            .map(|line| Element::text(format!("Line {line}")))
            .collect();

        Element::scrolled("followed", Element::column(lines))
    }

    fn update(&mut self, more: usize, _: &mut Desk<usize>) {
        self.lines += more;
    }
}

#[test]
fn a_region_that_stays_at_its_end_follows_what_is_added_until_it_is_scrolled_away() {
    let mut face = face(Growing::default());
    let now = Instant::now();
    let adds = |face: &mut Face<Growing>, lines| {
        face.say(lines, now);
        face.settle(now);
    };
    let place = |face: &Face<Growing>| (face.page.regions[0].scrolled, face.page.regions[0].most);

    adds(&mut face, 100);

    let (scrolled, most) = place(&face);

    assert!(most > 0.0);
    assert_eq!(scrolled, most);

    adds(&mut face, 100);

    let (scrolled, further) = place(&face);

    assert!(further > most);
    assert_eq!(scrolled, further);

    face.regions.insert("followed".to_owned(), 40.0);
    face.is_stale = true;
    face.settle(now);
    adds(&mut face, 100);

    assert_eq!(place(&face).0, 40.0);

    face.regions.insert("followed".to_owned(), place(&face).1);
    face.is_stale = true;
    face.settle(now);
    adds(&mut face, 100);

    let (scrolled, most) = place(&face);

    assert_eq!(scrolled, most);
}

struct Places {
    chosen: usize,
}

impl App for Places {
    type Message = usize;

    fn title(&self) -> String {
        "Places".to_owned()
    }

    fn view(&self) -> Element<usize> {
        let places = (0..90)
            .map(|place| {
                Element::Spot(crate::Spot {
                    is_chosen: place == self.chosen,
                    ..crate::Spot::of(Icon::Folder, "place", place)
                })
            })
            .collect();

        Element::scrolled("places", Element::column(places))
    }

    fn update(&mut self, chosen: usize, _: &mut Desk<usize>) {
        self.chosen = chosen;
    }
}

#[test]
fn the_place_that_is_chosen_is_scrolled_to_and_then_left_alone() {
    let mut face = face(Places { chosen: 0 });
    let now = Instant::now();
    let scrolled = |face: &Face<Places>| face.page.regions[0].scrolled;

    assert_eq!(scrolled(&face), 0.0);

    face.say(80, now);
    face.settle(now);

    let shown = scrolled(&face);
    let view = face.page.regions[0].view;
    let chosen = face.page.targets[80].rect;

    assert!(shown > 0.0);
    assert!(chosen.y >= view.y && chosen.bottom() <= view.bottom());

    face.regions.insert("places".to_owned(), 0.0);
    face.is_stale = true;
    face.settle(now);

    assert_eq!(scrolled(&face), 0.0);
}

#[test]
fn a_section_of_a_book_holds_what_the_program_puts_there_and_is_typed_into() {
    let mut face = face(Sample {
        is_a_book: true,
        ..Sample::default()
    });

    assert!(face.page.targets.is_empty());

    press(&mut face, Key::Tab, Modifiers::NONE);
    face.settle(Instant::now());

    assert_eq!(face.app.sections, [Some(0), Some(1)]);

    let (button, field) = (middle(target(&face, 0)), middle(target(&face, 1)));

    click(&mut face, button, PointerButton::Left);

    assert_eq!(face.app.pressed, [7]);

    click(&mut face, field, PointerButton::Left);
    press(&mut face, Key::Letter('a'), Modifiers::NONE);

    assert_eq!(face.app.written, "a");
}

#[test]
fn a_stroke_goes_on_past_the_edges_of_a_sheet_that_asks_for_it() {
    let mut face = face(Sheet {
        goes_past_its_edges: true,
        ..Sheet::default()
    });

    let area = face.page.targets[0].rect;
    let button = PointerButton::Left;
    let at = |across: f32, down: f32| (area.x + across * area.width, area.y + down * area.height);

    point(&mut face, at(0.25, 0.5));
    face.point(Pointed::Pressed { button, at: 0 }, Instant::now());
    point(&mut face, at(-0.5, 2.0));

    assert_eq!(
        face.app.strokes.last(),
        Some(&Stroke::Goes {
            across: -0.5,
            down: 2.0
        })
    );
}

#[test]
fn a_stroke_is_told_from_where_it_begins_to_where_it_ends_in_shares_of_the_sheet() {
    for is_steered in [false, true] {
        draws_a_stroke(Sheet {
            is_steered,
            ..Sheet::default()
        });
    }
}

fn draws_a_stroke(sheet: Sheet) {
    let mut face = face(sheet);

    let area = face.page.targets[0].rect;
    let button = PointerButton::Left;
    let at = |across: f32, down: f32| (area.x + across * area.width, area.y + down * area.height);

    point(&mut face, at(0.25, 0.5));

    assert_eq!(Some(face.shape()), PointerShape::named("crosshair"));

    face.point(Pointed::Pressed { button, at: 0 }, Instant::now());
    point(&mut face, at(0.5, 2.0));
    face.point(Pointed::Released { button }, Instant::now());

    let (across, down) = (0.25, 0.5);

    assert_eq!(
        face.app.strokes,
        [
            Stroke::Over { across, down },
            Stroke::Begins { across, down },
            Stroke::Goes {
                across: 0.5,
                down: 1.0
            },
            Stroke::Ends
        ]
    );
}

#[test]
fn a_slider_follows_the_pointer_even_past_its_ends() {
    let mut face = face(Sample::default());

    let Deed::Slide { track, .. } = face.page.targets[1].deed.clone() else {
        panic!("the second is a slider");
    };

    point(&mut face, (track.x + track.width / 2.0, track.y + 1.0));

    let button = PointerButton::Left;

    face.point(Pointed::Pressed { button, at: 0 }, Instant::now());

    assert_eq!(face.app.level, 5.0);

    point(&mut face, (track.right() + 90.0, track.y + 200.0));

    assert_eq!(face.app.level, 10.0);

    face.point(Pointed::Released { button }, Instant::now());
    point(&mut face, (track.x, track.y));

    assert_eq!(face.app.level, 10.0);
}

#[test]
fn a_menu_opens_by_the_right_button_and_by_its_key() {
    let mut face = face(Sample::default());

    let item = middle(target(&face, 4));

    click(&mut face, item, PointerButton::Right);
    press(&mut face, Key::Down, Modifiers::NONE);
    press(&mut face, Key::Enter, Modifiers::NONE);

    assert_eq!(face.app.pressed, [101]);

    press(&mut face, Key::End, Modifiers::NONE);
    press(&mut face, Key::Menu, Modifiers::NONE);
    press(&mut face, Key::Escape, Modifiers::NONE);
    press(&mut face, Key::Menu, Modifiers::NONE);
    press(&mut face, Key::Enter, Modifiers::NONE);

    assert_eq!(face.app.pressed, [101, 139]);
}

#[test]
fn a_command_is_done_by_its_chord_and_found_by_its_name() {
    let mut face = face(Sample::default());

    press(&mut face, Key::Letter('k'), Modifiers::CONTROL);
    press(&mut face, Key::Escape, Modifiers::NONE);

    assert!(!face.app.is_sure);

    press(
        &mut face,
        Key::Letter('p'),
        Modifiers::CONTROL | Modifiers::SHIFT,
    );

    assert!(face.over.is_none());

    face.show_the_commands();

    for letter in ['a', 's'] {
        press(&mut face, Key::Letter(letter), Modifiers::NONE);
    }

    press(&mut face, Key::Enter, Modifiers::NONE);

    assert!(is_written(&mut face, "Sure?"));

    press(&mut face, Key::Enter, Modifiers::NONE);

    assert!(face.app.is_sure);
    assert_eq!(face.app.written, "");
}

#[test]
fn a_window_is_moved_resized_and_closed_by_its_frame() {
    let mut face = face(Sample::default());

    let window = face.room.window;
    let button = PointerButton::Left;

    click(&mut face, (100.0, 10.0), button);

    assert_eq!(face.wishes(), [Wish::Move]);

    face.point(Pointed::Pressed { button, at: 100 }, Instant::now());

    assert_eq!(face.wishes(), [Wish::Maximize]);

    point(&mut face, (-3.0, 200.0));

    let sides = Sides {
        left: true,
        ..Sides::default()
    };

    assert_eq!(face.shape(), PointerShape::Resize(sides));

    face.point(Pointed::Pressed { button, at: 900 }, Instant::now());

    assert_eq!(face.wishes(), [Wish::Resize(sides)]);

    let at = part(&face, Part::Close);

    click(&mut face, at, button);

    assert_eq!(face.wishes(), [Wish::Close]);
    assert!(window.holds(at.0, at.1));
}

#[test]
fn a_finger_takes_the_frame_and_leaves_nothing_lit() {
    let mut face = face(Sample {
        is_a_book: true,
        ..Sample::default()
    });

    face.settle(Instant::now());

    for (at, is_dragged) in [
        ((100.0, 10.0), true),
        ((-3.0, 200.0), true),
        ((300.0, 200.0), false),
    ] {
        point(&mut face, at);

        assert_eq!(face.is_dragged_by_a_finger(), is_dragged);
    }

    let start = Instant::now();

    face.is_still = false;

    for step in 0..5 {
        face.remember((0.0, 20.0), start + Duration::from_millis(step * 10));
    }

    face.is_let_go_by_the_finger(start + Duration::from_millis(45));

    assert!(face.pointed.is_some());

    for step in 1..200 {
        face.go_on(start + Duration::from_millis(45 + step * 20));
    }

    assert_eq!(face.pointed, None);
}

#[test]
fn what_is_shuffled_goes_where_the_hand_takes_it_and_is_pressed_where_it_rests() {
    let mut face = face(Sample {
        order: vec!["a", "a wide one", "b"],
        ..Sample::default()
    });
    let places = |face: &Face<Sample>| {
        let mut rects: Vec<_> = face.page.targets.iter().map(|target| target.rect).collect();

        rects.sort_by(|one, other| one.x.total_cmp(&other.x));
        rects.into_iter().map(middle).collect::<Vec<_>>()
    };
    let button = PointerButton::Left;

    let (first, wide) = (places(&face)[0], places(&face)[1]);

    click(&mut face, first, button);

    assert_eq!(face.app.pressed, [0]);

    point(&mut face, first);
    face.point(Pointed::Pressed { button, at: 5000 }, Instant::now());

    for step in [2.0, 12.0] {
        point(&mut face, (wide.0 + step, wide.1));
        face.settle(Instant::now());

        assert_eq!(face.app.order, ["a wide one", "a", "b"]);
    }

    assert!(face.app.let_go.is_empty());

    point(&mut face, (wide.0 + 900.0, wide.1));
    face.point(Pointed::Released { button }, Instant::now());

    assert_eq!(face.app.order, ["a wide one", "b", "a"]);
    assert_eq!(face.app.let_go, ["a"]);
    assert_eq!(face.app.pressed, [0]);
}

#[test]
fn tabs_are_opened_dragged_and_closed() {
    let mut face = face(Sample {
        tabs: Some(Tabs::with_one("first".to_owned())),
        ..Sample::default()
    });

    let first = face.app.tabs.as_ref().unwrap().focused().id;
    let open = part(&face, Part::OpenTab);

    click(&mut face, open, PointerButton::Left);
    face.settle(Instant::now());

    let second = face.app.tabs.as_ref().unwrap().focused().id;
    let chrome = face.chrome.as_ref().unwrap();
    let from = middle(chrome.tab_rect(first).unwrap());

    let to = middle(chrome.tab_rect(second).unwrap());

    assert_ne!(first, second);

    point(&mut face, from);
    face.point(
        Pointed::Pressed {
            button: PointerButton::Left,
            at: 5000,
        },
        Instant::now(),
    );
    point(&mut face, (to.0 + 40.0, to.1));
    face.point(
        Pointed::Released {
            button: PointerButton::Left,
        },
        Instant::now(),
    );

    let tabs = face.app.tabs.as_ref().unwrap();

    assert_eq!(tabs.place_of(first), Some(1));
    assert_eq!(tabs.focused().id, first);

    click(&mut face, from, PointerButton::Middle);

    assert_eq!(face.app.tabs.as_ref().unwrap().open().len(), 1);
}

#[test]
fn tabs_that_no_longer_fit_are_all_listed_and_the_arrows_go_along_them() {
    let mut tabs = Tabs::with_one("tab 0".to_owned());

    for number in 1..40 {
        tabs.open_beside_the_focused(Tab::of(Pane::new(format!("tab {number}"))));
    }

    let mut face = face(Sample {
        tabs: Some(tabs),
        ..Sample::default()
    });

    let shown = |face: &Face<Sample>| face.app.tabs.as_ref().unwrap().focused_place();
    let press = |face: &mut Face<Sample>, key: Key| {
        face.typed(&KeyEvent::pressed(key, Modifiers::NONE), Instant::now());
        face.settle(Instant::now());
    };

    assert_eq!(shown(&face), 39);

    let all = part(&face, Part::AllTabs);

    click(&mut face, all, PointerButton::Left);
    face.settle(Instant::now());

    let listed: Vec<&str> = face.menu_in_use().unwrap().texts().collect();

    assert_eq!((listed.len(), listed[2]), (40, "tab 2"));

    press(&mut face, Key::Home);
    press(&mut face, Key::Down);
    press(&mut face, Key::Down);
    press(&mut face, Key::Enter);

    assert_eq!(shown(&face), 2);

    press(&mut face, Key::Right);

    assert_eq!(shown(&face), 2);

    let the_tab = named(("tab", face.app.tabs.as_ref().unwrap().focused().id));

    for _ in 0..200 {
        if face.focused != Some(the_tab) {
            press(&mut face, Key::Tab);
        }
    }

    assert_eq!(face.focused, Some(the_tab));

    press(&mut face, Key::Right);
    press(&mut face, Key::Right);
    press(&mut face, Key::Left);

    assert_eq!(shown(&face), 3);
}

#[test]
fn the_settings_of_a_program_with_tabs_are_a_tab_of_their_own() {
    let mut face = face(Sample {
        tabs: Some(Tabs::with_one("first".to_owned())),
        ..Sample::default()
    });

    let open = part(&face, Part::Settings);

    click(&mut face, open, PointerButton::Left);

    assert!(is_written(&mut face, "Look"));

    let chrome = face.chrome.as_ref().unwrap();
    let leave = (0..700)
        .map(|x| (x as f32, 20.0))
        .find(|(x, y)| chrome.part_at(*x, *y) == Some(Part::LeaveSettings))
        .unwrap();

    click(&mut face, leave, PointerButton::Left);

    assert!(is_written(&mut face, "Item 0"));
}

#[test]
fn a_book_is_turned_by_the_pointer() {
    let mut face = face(Sample {
        is_a_book: true,
        ..Sample::default()
    });

    let window = face.room.window;
    let mut at = (window.right() - 1.0, 0.0);

    'found: for y in (40..500).step_by(6) {
        for x in (300..790).step_by(10) {
            at = (x as f32, y as f32);
            click(&mut face, at, PointerButton::Left);

            if !face.app.turned.is_empty() {
                break 'found;
            }
        }
    }

    assert_eq!(
        face.app.turned,
        [Asked::Change {
            key: "dark".to_owned(),
            said: Said::Yes(true),
        }],
        "{at:?}"
    );
}

#[test]
fn the_program_then_the_desktop_then_the_settings_say_how_it_looks() {
    let ground = |face: &mut Face<Sample>| -> Rgb {
        let now = Instant::now() + Duration::from_secs(1);

        face.go_on(now);
        face.settle(now);
        face.wear.ground
    };
    let of = |appearance| Wear::of(Theme::of(appearance)).ground;
    let mut face = face(Sample::default());

    assert_eq!(ground(&mut face), of(Appearance::Dark));

    face.looks(Some(Appearance::Light), Instant::now());

    assert_eq!(ground(&mut face), of(Appearance::Light));

    face.app.appearance = Some(Appearance::Dark);
    face.say(Message::Entered, Instant::now());

    assert_eq!(ground(&mut face), of(Appearance::Dark));
}

#[test]
fn a_sign_hears_the_wheel_by_whole_notches_and_the_page_stays() {
    let mut face = face(Loudness::default());
    let now = Instant::now();
    let sign = face.page.targets[0].rect;

    point(&mut face, (sign.x + 5.0, sign.y + 5.0));

    for down in [1.5, 1.5, 6.0, -3.0] {
        face.point(
            Pointed::Scrolled {
                across: 0.0,
                down,
                is_smooth: false,
            },
            now,
        );
        face.settle(now);
    }

    assert_eq!(face.app.turned, [1, 2, -1]);
    assert_eq!(face.scrolled, 0.0);

    point(&mut face, (sign.x + 5.0, sign.bottom() + 100.0));
    face.scroll(120.0, true, now);

    assert_eq!(face.app.turned.len(), 3);
    assert_eq!(face.scrolled, 120.0);
}

#[test]
fn a_page_glides_after_the_wheel_begins_at_once_and_ends_where_the_wheel_put_it() {
    let begun = Instant::now();
    let after = |millis| begun + Duration::from_millis(millis);
    let turned = |down| Pointed::Scrolled {
        across: 0.0,
        down,
        is_smooth: false,
    };
    let mut still = face(Sample::default());

    point(&mut still, (200.0, 200.0));
    still.point(turned(LINES_A_NOTCH), begun);

    let whole = still.scrolled;
    let mut face = face(Sample::default());

    face.is_still = false;
    point(&mut face, (200.0, 200.0));
    face.point(turned(LINES_A_NOTCH), begun);

    let at_once = face.scrolled;

    assert!(at_once > 0.0 && at_once < whole);
    assert_eq!(face.until(begun), Some(begun));

    face.go_on(after(40));

    assert!(face.scrolled > at_once && face.scrolled < whole);

    face.go_on(after(1000));

    assert!((face.scrolled - whole).abs() <= 1.0);
    assert_eq!(face.until(after(1000)), None);

    face.point(turned(LINES_A_NOTCH), after(2000));
    face.point(turned(-LINES_A_NOTCH), after(2001));
    face.go_on(after(3000));

    assert!(face.scrolled < whole);

    face.point(turned(-20.0 * LINES_A_NOTCH), after(4000));
    face.go_on(after(4100));
    face.go_on(after(4110));

    assert_eq!(face.scrolled, 0.0);
    assert_eq!(face.until(after(4110)), None);
}

#[test]
fn a_page_is_found_again_where_it_was_left() {
    let mut face = face(Sample::default());
    let now = Instant::now();
    let turn_to = |face: &mut Face<Sample>, page| {
        face.app.page = page;
        face.say(Message::Entered, now);
        face.settle(now);
    };

    point(&mut face, (200.0, 200.0));
    face.scroll(120.0, true, now);
    face.settle(now);

    assert_eq!(face.scrolled, 120.0);

    turn_to(&mut face, "other");

    assert_eq!(face.scrolled, 0.0);

    turn_to(&mut face, "");

    assert_eq!(face.scrolled, 120.0);
}

#[test]
fn what_another_thread_posts_reaches_the_program() {
    let mut face = face(Sample::default());

    let post = face.desk.post();

    std::thread::spawn(move || post.send(Message::Pressed(7)))
        .join()
        .unwrap();
    face.take_what_is_posted(Instant::now());

    assert_eq!(face.app.pressed, [7]);
}

#[test]
fn a_panel_is_a_bar_without_a_frame_and_with_its_row_in_the_middle() {
    const THIN: f32 = 1.0;

    let mut face = Face::new(
        Bar,
        &Settings::default(),
        Desk::default(),
        Measure::like(1.0, 8.0, 17.0),
    );

    let extent = Extent {
        width: 1000,
        height: 36,
        states: States {
            is_full_screen: true,
            ..States::default()
        },
        ..face.extent
    };

    face.fits(extent, None);
    face.settle(Instant::now());

    let wear = Wear::of(Theme::of(Appearance::Dark));
    let bar = Rect::new(0.0, 0.0, 1000.0, 36.0);
    let is_filled = |place: Rect, colour: Rgb| {
        face.shapes.iter().any(
            |shape| matches!(shape, Shape::Fill { rect, tint, .. } if *rect == place && tint.colour == colour),
        )
    };
    let written: Vec<_> = face
        .shapes
        .iter()
        .filter_map(|shape| match shape {
            Shape::Text { x, y, text, .. } => Some((*x, *y, text.as_str())),
            _ => None,
        })
        .collect();

    assert!(is_filled(bar, wear.bar));
    assert!(is_filled(
        Rect {
            height: THIN,
            ..bar
        },
        mixed(wear.bar, wear.line, 0.5)
    ));
    assert_eq!(written, [(1000.0 - 4.0 - 3.0 * 8.0, 11.0, "Now")]);
}

#[test]
fn an_overlay_shows_nothing_but_its_commands_and_goes_with_them() {
    let mut face = chooser();
    let whole = Rect::new(0.0, 0.0, 1000.0, 800.0);

    assert!(
        !face
            .shapes
            .iter()
            .any(|shape| matches!(shape, Shape::Fill { rect, .. } if *rect == whole))
    );

    press(&mut face, Key::Down, Modifiers::default());
    press(&mut face, Key::Enter, Modifiers::default());

    assert_eq!(face.app.taken, [2]);
    assert_eq!(face.wishes(), [Wish::Close]);

    let mut face = chooser();

    press(&mut face, Key::Escape, Modifiers::default());

    assert_eq!(face.wishes(), [Wish::Close]);

    let mut face = chooser();
    let now = Instant::now();

    face.point(Pointed::Moved { x: 20.0, y: 700.0 }, now);
    face.point(
        Pointed::Pressed {
            button: PointerButton::Left,
            at: 0,
        },
        now,
    );

    assert!(face.app.taken.is_empty());
    assert_eq!(face.wishes(), [Wish::Close]);
}

#[test]
fn an_overlay_that_opens_below_the_pointer_chooses_by_it_only_once_it_moves() {
    let of_the_second = |face: &Face<Chooser>| {
        face.shapes
            .iter()
            .find_map(|shape| match shape {
                Shape::Text { text, x, y, .. } if text == "Second" => Some((*x, *y)),
                _ => None,
            })
            .unwrap()
    };

    for (steps, taken) in [(1, 1), (2, 2)] {
        let mut face = chooser();

        let (x, y) = of_the_second(&face);

        for step in 0..steps {
            for _ in 0..2 {
                point(&mut face, (x + step as f32, y));
            }
        }

        press(&mut face, Key::Enter, Modifiers::default());

        assert_eq!(face.app.taken, [taken]);
    }
}

#[derive(Default)]
struct Gate {
    typed: vde_core::Secret,
    tried: Vec<vde_core::Secret>,
    is_hidden: bool,
    is_shown: bool,
    is_checked: Option<bool>,
}

impl App for Gate {
    type Message = Option<vde_core::Secret>;

    fn title(&self) -> String {
        "Gate".to_owned()
    }

    fn view(&self) -> Element<Option<vde_core::Secret>> {
        if self.is_shown {
            return Element::text("gone");
        }

        let typing = crate::SecretTyping {
            key: "password".to_owned(),
            text: self.typed.clone(),
            unless_typed: "Password".to_owned(),
            icon: None,
            takes_the_keys: true,
            is_wide: true,
            is_hidden: self.is_hidden,
            typed: Rc::new(Some),
            entered: Some(None),
        };

        match self.is_checked {
            None => Element::Pill(typing),

            Some(is_checked) => crate::Greeting::Password(crate::PasswordPill {
                typing,
                shows: Some(vde_core::Secret::default()),
                tried: if is_checked {
                    crate::Tried::IsChecked
                } else {
                    crate::Tried::NotYet
                },
            })
            .into(),
        }
    }

    fn update(
        &mut self,
        message: Option<vde_core::Secret>,
        _: &mut Desk<Option<vde_core::Secret>>,
    ) {
        match message {
            Some(typed) => self.typed = typed,
            None => self.tried.push(self.typed.clone()),
        }
    }
}

#[test]
fn who_has_no_password_gets_in_by_enter_alone_but_not_twice_at_once() {
    let tried_with = |is_checked| {
        let mut face = face(Gate {
            is_checked: Some(is_checked),
            ..Gate::default()
        });

        press(&mut face, Key::Enter, Modifiers::NONE);
        face.app.tried
    };

    assert_eq!(tried_with(false), [vde_core::Secret::default()]);
    assert_eq!(tried_with(true), []);
}

#[test]
fn a_pill_takes_the_keys_at_once_and_is_sent_by_enter_or_by_its_button() {
    let mut face = face(Gate {
        is_hidden: true,
        ..Gate::default()
    });

    for letter in "abc".chars() {
        press(&mut face, Key::Letter(letter), Modifiers::NONE);
    }

    press(&mut face, Key::Enter, Modifiers::NONE);

    assert_eq!(face.app.tried, [vde_core::Secret::of("abc")]);

    face.settle(Instant::now());

    let button = middle(face.page.targets.last().unwrap().rect);

    point(&mut face, button);
    face.point(
        Pointed::Pressed {
            button: PointerButton::Left,
            at: 0,
        },
        Instant::now(),
    );
    face.point(
        Pointed::Released {
            button: PointerButton::Left,
        },
        Instant::now(),
    );

    assert_eq!(
        face.app.tried,
        [vde_core::Secret::of("abc"), vde_core::Secret::of("abc")]
    );
}

#[test]
fn a_secret_field_cannot_be_copied_or_cut_and_is_dropped_when_gone() {
    let mut face = face(Gate {
        is_hidden: true,
        ..Gate::default()
    });

    for letter in "hunter2".chars() {
        press(&mut face, Key::Letter(letter), Modifiers::NONE);
    }

    press(&mut face, Key::Letter('a'), Modifiers::CONTROL);
    press(&mut face, Key::Letter('c'), Modifiers::CONTROL);

    assert!(face.wishes().is_empty());
    assert_eq!(face.app.typed.reveal(), "hunter2");

    press(&mut face, Key::Home, Modifiers::SHIFT);

    let field = face
        .page
        .targets
        .iter()
        .find(|target| matches!(target.deed, Deed::Type { .. }))
        .unwrap()
        .rect;

    for button in [PointerButton::Left, PointerButton::Middle] {
        point(&mut face, middle(field));
        face.point(Pointed::Pressed { button, at: 1000 }, Instant::now());
        point(&mut face, (field.x + 1.0, middle(field).1));
        face.point(Pointed::Released { button }, Instant::now());
    }

    assert!(face.wishes().is_empty());

    press(&mut face, Key::Letter('x'), Modifiers::CONTROL);

    assert!(face.wishes().is_empty());
    assert_eq!(face.app.typed.reveal(), "hunter2");
    assert!(face.fields.contains_key("password"));

    face.app.is_shown = true;
    face.app.typed.clear();
    face.say(Some(vde_core::Secret::default()), Instant::now());
    face.settle(Instant::now());

    assert!(!face.fields.contains_key("password"));
}

#[derive(Default)]
struct SecretLeaf {
    typed: vde_core::Secret,
}

impl App for SecretLeaf {
    type Message = vde_core::Secret;

    fn title(&self) -> String {
        "SecretLeaf".to_owned()
    }

    fn view(&self) -> Element<vde_core::Secret> {
        Element::button("Open", vde_core::Secret::default()).raises("unlock")
    }

    fn leaf(&self, name: &str) -> Option<crate::Leaf<vde_core::Secret>> {
        (name == "unlock").then(|| crate::Leaf {
            view: Element::Secret(crate::SecretTyping {
                key: "unlocking".to_owned(),
                text: self.typed.clone(),
                unless_typed: "Password".to_owned(),
                icon: None,
                takes_the_keys: true,
                is_wide: true,
                is_hidden: true,
                typed: Rc::new(|secret| secret),
                entered: None,
            }),
            wide: 300.0,
            tallest: 120.0,
        })
    }

    fn leaf_turned(&mut self, _: &'static str, is_open: bool, _: &mut Desk<vde_core::Secret>) {
        if !is_open {
            self.typed.clear();
        }
    }

    fn update(&mut self, secret: vde_core::Secret, _: &mut Desk<vde_core::Secret>) {
        self.typed = secret;
    }
}

#[test]
fn closing_a_leaf_with_a_secret_field_drops_its_editing_state() {
    let mut face = face(SecretLeaf::default());

    face.desk.raise("unlock");
    face.take_back(Instant::now());
    face.settle(Instant::now());

    for letter in "p".repeat(80).chars() {
        press(&mut face, Key::Letter(letter), Modifiers::NONE);
    }

    assert_eq!(face.app.typed.len(), 80);
    assert!(face.fields.contains_key("unlocking"));

    press(&mut face, Key::Escape, Modifiers::NONE);

    assert!(face.app.typed.is_empty());
    assert!(!face.fields.contains_key("unlocking"));
}

#[derive(Default)]
struct Watched {
    heard: Vec<&'static str>,
}

impl App for Watched {
    type Message = ();

    fn title(&self) -> String {
        "Watched".to_owned()
    }

    fn view(&self) -> Element<()> {
        Element::label("Watched")
    }

    fn keys_came(&mut self, _: &mut Desk<()>) {
        self.heard.push("came");
    }

    fn keys_left(&mut self, _: &mut Desk<()>) {
        self.heard.push("left");
    }

    fn update(&mut self, (): (), _: &mut Desk<()>) {}
}

#[derive(Default)]
struct Fitted {
    last: (f32, f32),
}

impl App for Fitted {
    type Message = ();

    fn title(&self) -> String {
        "Fitted".to_owned()
    }

    fn view(&self) -> Element<()> {
        Element::label("Fitted")
    }

    fn is_fitted(&mut self, width: f32, height: f32) -> bool {
        self.last = (width, height);
        true
    }

    fn update(&mut self, (): (), _: &mut Desk<()>) {}
}

#[test]
fn a_window_is_told_the_same_size_at_every_scale_of_the_screen() {
    for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
        let mut face = Face::new(
            Fitted::default(),
            &Settings::default(),
            Desk::default(),
            Measure::like(scale, 8.0, 17.0),
        );

        let extent = Extent {
            width: 1000,
            height: 600,
            scale: (scale * SCALE_ONE as f32) as u32,
            states: States {
                is_full_screen: true,
                ..States::default()
            },
            ..face.extent
        };

        face.fits(extent, None);

        assert_eq!(face.app.last, (1000.0, 600.0), "at {scale}");
    }
}

#[test]
fn a_window_is_told_of_the_keys_as_they_come_and_as_they_go() {
    let mut face = face(Watched::default());

    face.took_the_keys(Instant::now());
    face.left_the_keys(Instant::now());

    assert_eq!(face.app.heard, ["came", "left"]);
}

#[derive(Default)]
struct Shelf {
    said: Vec<u8>,
}

impl App for Shelf {
    type Message = u8;

    fn title(&self) -> String {
        "Bar".to_owned()
    }

    fn place(&self) -> Place {
        Place::Panel {
            edge: Edge::Bottom,
            thickness: 42,
            bearing: Bearing::default(),
            yields: false,
        }
    }

    fn view(&self) -> Element<u8> {
        let menu = || {
            vec![vec![Entry {
                means: 7,
                icon: Icon::Window,
                text: "A window".to_owned(),
                about: String::new(),
                chords: Vec::new(),
                marked: None,
            }]]
        };

        let stack = Tile {
            key: "stack".to_owned(),
            name: "Stack".to_owned(),
            title: "Stack".to_owned(),
            shows_its_name: false,
            icon: Icon::Window,
            picture: None,
            windows: vec!["one".to_owned(), "two".to_owned()],
            is_chosen: false,
            is_put_away: false,
            is_beginning: false,
            asks_to_be_seen: false,
            is_hung: false,
            count: None,
            percent: None,
            means: None,
            another: None,
            menu: Some(Rc::new(menu)),
            shuffled: None,
            peek: None,
        };
        let knob = Knob {
            icon: Icon::Start,
            told: "Leaf".to_owned(),
            leaf: "more",
            menu: None,
        };
        let time = Half {
            key: "time".to_owned(),
            leaf: "more",
            parts: vec![Words::Lines(Box::new(Lines {
                all: vec![("The time".to_owned(), Tone::Plain)],
                are_in_a_row: true,
                size: vde_widgets::Size::Plain,
                told: "The day".to_owned(),
            }))],
            menu: None,
        };

        Element::from(Dock {
            thick: 42.0,
            edge: Edge::Bottom,
            parts: vec![
                Docked::Program(Box::new(stack)),
                Docked::Knob(knob),
                Docked::Half(Box::new(time)),
            ],
        })
    }

    fn leaf(&self, name: &str) -> Option<Leaf<u8>> {
        (name == "more" && self.said.len() < 2).then(|| Leaf {
            view: Element::column(vec![Element::button("Say", 1), Element::button("End", 2)]),
            wide: 200.0,
            tallest: 300.0,
        })
    }

    fn update(&mut self, message: u8, _: &mut Desk<u8>) {
        self.said.push(message);
    }
}

fn shelf() -> (Face<Shelf>, Instant) {
    let mut face = Face::new(
        Shelf::default(),
        &Settings::default(),
        Desk::default(),
        Measure::like(1.0, 8.0, 17.0),
    );

    face.raises_menus = true;
    face.fits(
        Extent {
            width: 800,
            height: 42,
            is_see_through: false,
            states: States {
                is_full_screen: true,
                ..States::default()
            },
            ..face.extent
        },
        None,
    );
    (face, Instant::now())
}

fn press_and_release(face: &mut Face<Shelf>, (x, y): (f64, f64), now: Instant) {
    face.point(Pointed::Moved { x, y }, now);
    face.point(
        Pointed::Pressed {
            button: PointerButton::Left,
            at: 0,
        },
        now,
    );
    face.point(
        Pointed::Released {
            button: PointerButton::Left,
        },
        now,
    );
}

#[test]
fn text_that_raises_a_popup_is_pressed_like_a_button() {
    let (mut face, now) = shelf();

    face.point(Pointed::Moved { x: 1.0, y: 1.0 }, now);

    let text = face.page.targets.last().unwrap();
    let middle = (
        f64::from(text.rect.x + text.rect.width / 2.0),
        f64::from(text.rect.y + text.rect.height / 2.0),
    );

    assert_eq!(text.told.as_deref(), Some("The day"));

    press_and_release(&mut face, middle, now);

    assert!(face.to_raise().is_some());
}

#[test]
fn a_stack_opens_its_menu_when_pressed_and_closes_it_when_pressed_again() {
    let (mut face, now) = shelf();
    let stack = (25.0, 20.0);

    press_and_release(&mut face, stack, now);

    let rise = face.to_raise().unwrap();

    assert!(rise.takes_the_keys);
    assert_eq!(rise.beside.unwrap().1, Edge::Top);

    face.close_what_is_raised(now);
    press_and_release(&mut face, stack, now);

    assert_eq!(face.to_raise(), None);

    press_and_release(&mut face, stack, now + Duration::from_secs(1));

    assert!(face.to_raise().is_some());
}

#[test]
fn what_is_on_a_leaf_is_pressed_where_the_leaf_is_put_and_it_goes_once_it_has_no_view() {
    let (mut face, now) = shelf();

    press_and_release(&mut face, (60.0, 20.0), now);

    let rise = face.to_raise().unwrap();

    face.is_put(Rect::new(40.0, -200.0, rise.card.width, rise.card.height));
    press_and_release(&mut face, (60.0, -175.0), now);

    assert_eq!(face.app.said, [1]);
    assert!(face.to_raise().is_some());

    press_and_release(&mut face, (60.0, -175.0), now);

    assert_eq!(face.app.said, [1, 1]);
    assert_eq!(face.to_raise(), None);
}

#[test]
fn a_press_on_another_button_of_the_bar_closes_what_is_open_and_opens_its_own_at_once() {
    let (mut face, now) = shelf();
    let (stack, knob) = ((25.0, 20.0), (60.0, 20.0));

    press_and_release(&mut face, knob, now);

    let leaf = face.to_raise().unwrap().number;

    press_and_release(&mut face, stack, now);

    let menu = face.to_raise().unwrap().number;

    assert_ne!(menu, leaf);

    press_and_release(&mut face, knob, now);

    let again = face.to_raise().unwrap().number;

    assert_ne!(again, menu);

    press_and_release(&mut face, knob, now);

    assert_eq!(face.to_raise(), None);
}

#[test]
fn a_press_on_another_button_of_the_same_leaf_closes_it_and_does_not_open_it_anew() {
    let (mut face, now) = shelf();
    let knob = (60.0, 20.0);

    face.point(Pointed::Moved { x: 1.0, y: 1.0 }, now);

    let time = face.page.targets.last().unwrap().rect;
    let time = (
        f64::from(time.x + time.width / 2.0),
        f64::from(time.y + time.height / 2.0),
    );

    press_and_release(&mut face, knob, now);

    assert!(face.to_raise().is_some());

    press_and_release(&mut face, time, now);

    assert_eq!(face.to_raise(), None);

    press_and_release(&mut face, time, now + Duration::from_secs(1));

    assert!(face.to_raise().is_some());

    face.close_what_is_raised(now + Duration::from_secs(1));
    press_and_release(&mut face, knob, now + Duration::from_secs(1));

    assert_eq!(face.to_raise(), None);
}

#[test]
fn what_a_tile_is_called_is_told_after_a_while_and_at_once_beside_it() {
    let (mut face, now) = shelf();

    face.point(Pointed::Moved { x: 25.0, y: 20.0 }, now);

    assert_eq!(face.to_raise(), None);

    let due = face.until(now).unwrap();

    face.go_on(due);

    let first = face.to_raise().unwrap();

    assert!(!first.takes_the_keys);

    face.point(Pointed::Moved { x: 60.0, y: 20.0 }, due);

    let second = face.to_raise().unwrap();

    assert_ne!(first.number, second.number);

    face.point(Pointed::Left, due);

    assert_eq!(face.to_raise(), None);
}

#[derive(Default)]
struct Rack {
    chosen: Chosen,
    said: Vec<Pick>,
    is_asked: bool,
}

impl Rack {
    const COUNT: usize = 100;
    const TALL: f32 = 30.0;
    const TAKES: usize = 5;
}

impl App for Rack {
    type Message = Pick;

    fn title(&self) -> String {
        "Rack".to_owned()
    }

    fn view(&self) -> Element<Pick> {
        let chosen = Rc::new(self.chosen.clone());
        let menu = |said: Pick| -> crate::element::Menus<Pick> {
            Rc::new(move || {
                vec![vec![Entry {
                    means: said.clone(),
                    icon: Icon::Open,
                    text: "Open".to_owned(),
                    about: String::new(),
                    chords: Vec::new(),
                    marked: None,
                }]]
            })
        };

        Element::scrolled(
            "rack",
            Element::Many(Many {
                is_a_table: false,
                count: Self::COUNT,
                wide: None,
                tall: Self::TALL,
                made: Rc::new(move |at| {
                    let line = Element::Line(Line {
                        icon: Icon::File,
                        picture: None,
                        side: 20.0,
                        text: at.to_string(),
                        tone: Tone::Plain,
                        after: None,
                        ends_with: None,
                        columns: Vec::new(),
                        is_chosen: false,
                        means: None,
                        menu: Some(menu(Pick::Open(at))),
                    });

                    if at == Self::TAKES {
                        line.takes(|_| Pick::Letter('i'))
                    } else {
                        line
                    }
                }),
                picks: Some(Picks {
                    gives: Some(Rc::new(|| Carried {
                        paths: vec![PathBuf::from("/a")],
                        seen: None,
                    })),
                    chosen,
                    has_the_keys: true,
                    said: Rc::new(|pick| pick),
                    menu: Some(menu(Pick::All)),
                }),
                naming: None,
                named: None,
            })
            .takes(|_| Pick::Letter('l')),
        )
    }

    fn leaf(&self, name: &str) -> Option<Leaf<Pick>> {
        (name == "asks").then(|| Leaf {
            view: Element::text("Sure?"),
            wide: 200.0,
            tallest: 100.0,
        })
    }

    fn update(&mut self, pick: Pick, desk: &mut Desk<Pick>) {
        if self.is_asked {
            desk.raise("asks");
        }

        self.chosen.take(&pick, Self::COUNT);
        self.said.push(pick);
    }
}

#[test]
fn a_list_is_scrolled_by_its_bar() {
    let (mut face, now) = rack();
    let bar = face.page.regions[0].bar.unwrap();
    let grabbed = (bar.lane.x + 2.0, bar.thumb.y + 3.0);
    let pressed = Pointed::Pressed {
        button: PointerButton::Left,
        at: 0,
    };

    point(&mut face, grabbed);
    face.point(pressed, now);

    assert_eq!(face.page.regions[0].scrolled, 0.0);

    point(&mut face, (grabbed.0 - 90.0, bar.lane.bottom() + 50.0));
    face.settle(now);

    assert_eq!(face.page.regions[0].scrolled, face.page.regions[0].most);

    face.point(
        Pointed::Released {
            button: PointerButton::Left,
        },
        now,
    );
    point(&mut face, (grabbed.0, bar.lane.y + 1.0));
    face.settle(now);

    assert_eq!(face.page.regions[0].scrolled, face.page.regions[0].most);
}

fn rack() -> (Face<Rack>, Instant) {
    let now = Instant::now();
    let mut face = Face::new(
        Rack::default(),
        &Settings::default(),
        Desk::default(),
        Measure::like(1.0, 8.0, 17.0),
    );

    face.extent.is_see_through = false;
    face.extent.states.is_full_screen = true;
    face.settle(now);
    (face, now)
}

impl Face<Rack> {
    fn pressed_at(&mut self, at: (f64, f64), button: PointerButton, time: u32, now: Instant) {
        self.point(Pointed::Moved { x: at.0, y: at.1 }, now);
        self.point(Pointed::Pressed { button, at: time }, now);
        self.point(Pointed::Released { button }, now);
    }

    fn struck(&mut self, key: Key, modifiers: Modifiers, now: Instant) {
        self.typed(&KeyEvent::pressed(key, modifiers), now);
    }

    fn chosen(&self) -> Vec<usize> {
        self.app.chosen.items().collect()
    }
}

#[test]
fn items_are_picked_with_the_pointer_and_opened_by_a_second_press() {
    let (mut face, now) = rack();
    let row = |at: usize| (200.0, 30.0 + at as f64 * 32.0);

    face.pressed_at(row(1), PointerButton::Left, 0, now);

    assert_eq!(face.chosen(), [1]);

    face.holds(Modifiers::SHIFT);
    face.pressed_at(row(4), PointerButton::Left, 1000, now);

    assert_eq!(face.chosen(), [1, 2, 3, 4]);

    face.holds(Modifiers::NONE);
    face.pressed_at(row(3), PointerButton::Left, 2000, now);

    assert_eq!(face.chosen(), [3]);

    face.pressed_at(row(3), PointerButton::Left, 2100, now);

    assert_eq!(face.app.said.last(), Some(&Pick::Open(3)));

    face.pressed_at(row(6), PointerButton::Middle, 3000, now);

    assert_eq!(face.app.said.last(), Some(&Pick::OpenElsewhere(6)));

    face.pressed_at(row(7), PointerButton::Right, 4000, now);

    assert_eq!(face.chosen(), [7]);
    assert!(face.is_covered());
}

#[test]
fn a_second_slow_press_on_the_name_of_the_only_chosen_item_names_it() {
    let (mut face, now) = rack();
    let soon = now + Duration::from_millis(500);
    let name = face
        .page
        .targets
        .iter()
        .find_map(|target| match target.deed {
            Deed::Pick {
                at: 3,
                name: Some(name),
                ..
            } => Some((
                f64::from(name.x + 2.0),
                f64::from(name.y + name.height / 2.0),
            )),
            _ => None,
        })
        .unwrap();
    let names = |face: &Face<Rack>| {
        face.app
            .said
            .iter()
            .filter(|pick| matches!(pick, Pick::Name(_)))
            .count()
    };

    face.extent.states.is_active = true;
    face.pressed_at(name, PointerButton::Left, 0, now);
    face.go_on(soon);

    assert_eq!(names(&face), 0);

    face.pressed_at(name, PointerButton::Left, 1000, now);
    face.pressed_at(name, PointerButton::Left, 1100, now);
    face.go_on(soon);

    assert_eq!(face.app.said.last(), Some(&Pick::Open(3)));
    assert_eq!(names(&face), 0);

    face.pressed_at(name, PointerButton::Left, 2000, now);
    face.struck(Key::Down, Modifiers::NONE, now);
    face.go_on(soon);

    assert_eq!(names(&face), 0);

    face.pressed_at(name, PointerButton::Left, 3000, now);
    face.pressed_at(name, PointerButton::Left, 4000, now);

    assert!(face.until(now).is_some_and(|until| until <= soon));

    face.go_on(soon);

    assert_eq!(face.app.said.last(), Some(&Pick::Name(3)));
}

#[test]
fn what_is_dropped_goes_to_the_item_that_takes_it_or_to_the_list() {
    let (mut face, now) = rack();
    let row = |at: usize| (200.0, 30.0 + at as f64 * 32.0);
    let drop_at = |face: &mut Face<Rack>, (x, y): (f64, f64)| {
        let arrived = Arrived {
            from: Source::Dropped {
                x: x as i32,
                y: y as i32,
            },
            text: "/a ".to_owned(),
            files: vec![PathBuf::from("/a")],
            are_cut: false,
        };

        face.dropped(arrived, now);
        face.app.said.last().cloned()
    };

    assert!(face.hangs(Some(row(Rack::TAKES)), now));
    assert!(!face.hangs(None, now));

    face.is_brought_files(false);

    assert!(!face.hangs(Some(row(Rack::TAKES)), now));
    assert_eq!(
        drop_at(&mut face, row(Rack::TAKES)),
        Some(Pick::Letter('i'))
    );
    assert_eq!(drop_at(&mut face, row(2)), Some(Pick::Letter('l')));
}

#[test]
fn an_item_that_is_pulled_far_enough_is_carried_away() {
    let (mut face, now) = rack();
    let (button, at) = (PointerButton::Left, 0);

    face.point(Pointed::Moved { x: 200.0, y: 62.0 }, now);
    face.point(Pointed::Pressed { button, at }, now);
    face.point(Pointed::Moved { x: 203.0, y: 62.0 }, now);

    assert_eq!(face.wishes(), []);

    face.point(Pointed::Moved { x: 230.0, y: 62.0 }, now);

    assert_eq!(
        face.wishes(),
        [Wish::Carry(Carried {
            paths: vec![PathBuf::from("/a")],
            seen: None,
        })]
    );

    face.point(Pointed::Moved { x: 260.0, y: 62.0 }, now);

    assert_eq!(face.wishes(), []);
}

#[test]
fn a_band_is_drawn_from_an_empty_place_over_the_items_it_picks() {
    let (mut face, now) = rack();

    face.struck(Key::End, Modifiers::NONE, now);
    face.settle(now);

    assert_eq!(face.chosen(), [99]);

    let last = face.page.lists()[0].1.rect_of(99);

    assert!(last.bottom() <= face.page.view.bottom());

    face.regions.insert("rack".to_owned(), 0.0);
    face.is_stale = true;
    face.settle(now);
    face.stood.clear();

    let list = face.page.lists()[0].0;

    face.press_a_list(list, PointerButton::Left, (300.0, 60.0), now);
    face.move_to(Some((320.0, 130.0)), now);

    assert_eq!(face.chosen(), [1, 2, 3]);

    face.move_to(Some((320.0, 90.0)), now);

    assert_eq!(face.chosen(), [1, 2]);

    face.release(PointerButton::Left, now);

    assert_eq!(face.chosen(), [1, 2]);
}

#[test]
fn a_list_is_walked_through_by_keys_without_being_focused_first() {
    let (mut face, now) = rack();

    for key in [Key::Down, Key::Down, Key::Down] {
        face.struck(key, Modifiers::NONE, now);
    }

    assert_eq!(face.chosen(), [2]);

    face.struck(Key::Down, Modifiers::SHIFT, now);

    assert_eq!(face.chosen(), [2, 3]);

    face.struck(Key::Enter, Modifiers::NONE, now);

    assert_eq!(face.app.said.last(), Some(&Pick::Open(3)));

    face.struck(Key::Letter('a'), Modifiers::CONTROL, now);

    assert_eq!(face.chosen().len(), Rack::COUNT);

    face.struck(Key::Escape, Modifiers::NONE, now);

    assert_eq!(face.chosen(), []);
}

#[test]
fn a_leaf_that_belongs_to_no_button_is_raised_in_the_middle_of_a_window() {
    let (mut face, now) = rack();

    face.raises_menus = true;
    face.app.is_asked = true;
    face.say(Pick::Nothing, now);

    let rise = face.to_raise().unwrap();
    let window = face.room.window;

    assert_eq!(rise.beside, None);
    assert!((rise.card.x + rise.card.width / 2.0 - window.width / 2.0).abs() <= 1.0);
    assert!((rise.card.y + rise.card.height / 2.0 - window.height / 2.0).abs() <= 1.0);
}

#[derive(Clone, Debug, PartialEq)]
enum GardenNews {
    Written(String),
    Dropped(Vec<PathBuf>),
    Slid(f64),
    Shifted(usize),
    HideOwner,
    Raise(&'static str),
    RaiseAsAsked(&'static str),
    Clicked,
}

#[derive(Default)]
struct Garden {
    leading: usize,
    hides_owner: bool,
    written: String,
    dropped: Vec<Vec<PathBuf>>,
    level: f64,
    place: Place,
}

impl App for Garden {
    type Message = GardenNews;

    fn title(&self) -> String {
        "Garden".to_owned()
    }

    fn place(&self) -> Place {
        self.place
    }

    fn view(&self) -> Element<GardenNews> {
        let header: Vec<Element<GardenNews>> = (0..self.leading)
            .map(|at| Element::text(format!("Row {at}")))
            .collect();
        let mut items = vec![
            Element::column(header),
            Element::typing("main", &self.written, GardenNews::Written),
        ];

        if !self.hides_owner {
            items.push(Element::button("Leaf", GardenNews::Clicked).raises("leaf"));
            items.push(
                Element::Item(Item {
                    icon: None,
                    picture: None,
                    text: "Menu".to_owned(),
                    tone: Tone::Plain,
                    about: String::new(),
                    is_chosen: false,
                    means: None,
                    menu: Some(Rc::new(|| {
                        vec![vec![Entry {
                            means: GardenNews::Clicked,
                            icon: Icon::Open,
                            text: "First".to_owned(),
                            about: String::new(),
                            chords: Vec::new(),
                            marked: None,
                        }]]
                    })),
                })
                .told("Helpful tip"),
            );
        }

        for at in 0..30 {
            items.push(Element::text(format!("Filler {at}")));
        }

        Element::column(items)
    }

    fn leaf(&self, name: &str) -> Option<Leaf<GardenNews>> {
        (name == "leaf").then(|| {
            let mut field = match Element::typing("leaf_field", &self.written, GardenNews::Written)
            {
                Element::Typing(typing) => typing,
                _ => unreachable!(),
            };

            field.takes_the_keys = true;

            let slider = Element::Setting {
                name: "Volume".to_owned(),
                about: String::new(),
                control: Setting::Slider {
                    of: String::new(),
                    number: vde_widgets::Number {
                        value: self.level,
                        least: 0.0,
                        most: 10.0,
                        step: 1.0,
                        unit: "",
                        is_whole: true,
                        is_slid: true,
                        is_said_at_the_end: false,
                    },
                    slid: Rc::new(GardenNews::Slid),
                },
                before: None,
            };

            Leaf {
                view: Element::column(vec![
                    Element::Typing(field),
                    Element::button("Drop here", GardenNews::Clicked).takes(GardenNews::Dropped),
                    Element::link("Visit", GardenNews::Clicked).told("Far away"),
                    slider,
                ]),
                wide: 220.0,
                tallest: 260.0,
            }
        })
    }

    fn update(&mut self, message: GardenNews, desk: &mut Desk<GardenNews>) {
        match message {
            GardenNews::Written(text) => self.written = text,
            GardenNews::Dropped(paths) => self.dropped.push(paths),
            GardenNews::Slid(level) => self.level = level,
            GardenNews::Shifted(leading) => self.leading = leading,
            GardenNews::HideOwner => self.hides_owner = true,
            GardenNews::Raise(name) => desk.raise(name),

            GardenNews::RaiseAsAsked(name) => {
                desk.answer_a_press();
                desk.raise(name);
            }

            GardenNews::Clicked => {}
        }
    }
}

fn garden(place: Place) -> (Face<Garden>, Instant) {
    let now = Instant::now();
    let mut face = Face::new(
        Garden {
            place,
            ..Garden::default()
        },
        &Settings::default(),
        Desk::default(),
        Measure::like(1.0, 8.0, 17.0),
    );

    face.raises_menus = true;
    face.settle(now);
    (face, now)
}

fn middle_of(rect: Rect, margins: vde_wayland::Margins) -> (f64, f64) {
    (
        f64::from(rect.x + rect.width / 2.0) + f64::from(margins.left),
        f64::from(rect.y + rect.height / 2.0) + f64::from(margins.top),
    )
}

fn click_garden(face: &mut Face<Garden>, (x, y): (f64, f64), now: Instant) {
    face.point(Pointed::Moved { x, y }, now);
    face.point(
        Pointed::Pressed {
            button: PointerButton::Left,
            at: 0,
        },
        now,
    );
    face.point(
        Pointed::Released {
            button: PointerButton::Left,
        },
        now,
    );
}

#[test]
fn something_dropped_on_a_leaf_reaches_the_target_and_the_field_inside_it() {
    let (mut face, now) = garden(Place::Window);
    let margins = face.extent.margins();
    let owner = face
        .page
        .targets
        .iter()
        .find(|target| matches!(target.deed, Deed::Raise("leaf")))
        .unwrap()
        .rect;

    click_garden(&mut face, middle_of(owner, margins), now);

    let rise = face.to_raise().unwrap();

    face.is_put(Rect::new(40.0, 60.0, rise.card.width, rise.card.height));
    face.settle(now);

    let drop_target = face
        .page
        .targets
        .iter()
        .find(|target| target.takes.is_some())
        .unwrap()
        .rect;
    let field = face
        .page
        .targets
        .iter()
        .find(|target| matches!(target.deed, Deed::Type { .. }))
        .unwrap()
        .rect;

    let drop_at = middle_of(drop_target, margins);

    assert!(face.hangs(Some(drop_at), now));

    face.dropped(
        Arrived {
            from: Source::Dropped {
                x: drop_at.0 as i32,
                y: drop_at.1 as i32,
            },
            text: "/tmp/a".to_owned(),
            files: vec![PathBuf::from("/tmp/a")],
            are_cut: false,
        },
        now,
    );

    assert_eq!(face.app.dropped, [vec![PathBuf::from("/tmp/a")]]);

    let field_at = middle_of(field, margins);

    assert!(face.hangs(Some(field_at), now));

    face.dropped(
        Arrived {
            from: Source::Dropped {
                x: field_at.0 as i32,
                y: field_at.1 as i32,
            },
            text: "hello".to_owned(),
            files: Vec::new(),
            are_cut: false,
        },
        now,
    );

    assert_eq!(face.app.written, "hello");
}

#[test]
fn the_pointer_shape_over_a_leaf_or_menu_ignores_the_window_below_and_returns_after_closing() {
    let (mut face, now) = garden(Place::Window);
    let margins = face.extent.margins();
    let main_field = face
        .page
        .targets
        .iter()
        .find(|target| matches!(target.deed, Deed::Type { .. }))
        .unwrap()
        .rect;
    let owner = face
        .page
        .targets
        .iter()
        .find(|target| matches!(target.deed, Deed::Raise("leaf")))
        .unwrap()
        .rect;

    click_garden(&mut face, middle_of(owner, margins), now);

    let rise = face.to_raise().unwrap();

    face.is_put(Rect::new(-18.0, 20.0, rise.card.width, rise.card.height));
    face.settle(now);

    let leaf_field = face
        .page
        .targets
        .iter()
        .find(|target| matches!(target.deed, Deed::Type { .. }))
        .unwrap()
        .rect;
    let leaf_link = face
        .page
        .targets
        .iter()
        .find(|target| target.is_a_link)
        .unwrap()
        .rect;

    let edge_point = (
        f64::from(leaf_field.x + 2.0) + f64::from(margins.left),
        f64::from(leaf_field.y + leaf_field.height / 2.0) + f64::from(margins.top),
    );

    assert!(face.extent.edges_at(edge_point.0, edge_point.1).is_some());

    face.point(
        Pointed::Moved {
            x: edge_point.0,
            y: edge_point.1,
        },
        now,
    );

    assert_eq!(face.shape(), PointerShape::Text);

    let link_at = middle_of(leaf_link, margins);

    face.point(
        Pointed::Moved {
            x: link_at.0,
            y: link_at.1,
        },
        now,
    );

    assert_eq!(face.shape(), PointerShape::Hand);

    let over_main_field = middle_of(main_field, margins);

    face.point(
        Pointed::Moved {
            x: over_main_field.0,
            y: over_main_field.1,
        },
        now,
    );
    face.close_what_is_raised(now);
    face.settle(now);

    assert_eq!(face.shape(), PointerShape::Text);

    let menu_owner = face
        .page
        .targets
        .iter()
        .find(|target| matches!(target.deed, Deed::OpenTheMenu))
        .unwrap()
        .rect;

    click_garden(&mut face, middle_of(menu_owner, margins), now);
    face.point(
        Pointed::Moved {
            x: over_main_field.0,
            y: over_main_field.1,
        },
        now,
    );

    assert_eq!(face.shape(), PointerShape::Arrow);

    face.close_what_is_raised(now);
    face.settle(now);

    assert_eq!(face.shape(), PointerShape::Text);
}

#[test]
fn what_is_told_within_a_leaf_is_drawn_there_and_never_rises_on_its_own() {
    let (mut face, now) = garden(Place::Window);
    let margins = face.extent.margins();
    let owner = face
        .page
        .targets
        .iter()
        .find(|target| matches!(target.deed, Deed::Raise("leaf")))
        .unwrap()
        .rect;

    click_garden(&mut face, middle_of(owner, margins), now);
    face.settle(now);

    let leaf = face.to_raise().unwrap();
    let drawn = |face: &mut Face<Garden>| {
        let (wear, measure) = (
            Wear::of(Theme::of(Appearance::Dark)),
            Measure::like(1.0, 8.0, 17.0),
        );

        let mut on = vde_widgets::Sketch::new(&wear, &measure);

        face.draw_what_is_raised(&mut on);
        on.shapes
            .iter()
            .any(|shape| matches!(shape, Shape::Text { text, .. } if text == "Far away"))
    };

    assert!(!drawn(&mut face));

    let link = face
        .page
        .targets
        .iter()
        .find(|target| target.told.is_some())
        .unwrap()
        .rect;

    face.pointed = Some((link.x + 2.0, link.y + 2.0));
    face.hint_at(now);

    let due = face.hint_due().unwrap();

    face.show_the_hint(due);

    assert!(drawn(&mut face));
    assert_eq!(face.to_raise().unwrap().number, leaf.number);

    face.over = None;

    assert_eq!(face.to_raise(), None);
}

#[test]
fn a_leaf_menu_and_hint_follow_their_owner_and_close_when_it_leaves_sight_or_goes() {
    let (mut face, now) = garden(Place::Window);
    let margins = face.extent.margins();
    let owner = face
        .page
        .targets
        .iter()
        .find(|target| matches!(target.deed, Deed::Raise("leaf")))
        .unwrap()
        .rect;

    click_garden(&mut face, middle_of(owner, margins), now);

    let before = face.to_raise().unwrap().beside.unwrap().0;

    face.say(GardenNews::Shifted(3), now);
    face.settle(now);

    let after = face.to_raise().unwrap().beside.unwrap().0;

    assert!(after.y > before.y);

    face.say(GardenNews::HideOwner, now);
    face.settle(now);

    assert_eq!(face.to_raise(), None);

    let (mut face, now) = garden(Place::Window);
    let margins = face.extent.margins();
    let menu_owner = face
        .page
        .targets
        .iter()
        .find(|target| matches!(target.deed, Deed::OpenTheMenu))
        .unwrap()
        .rect;

    click_garden(&mut face, middle_of(menu_owner, margins), now);

    let before = face.to_raise().unwrap().beside.unwrap().0;

    face.say(GardenNews::Shifted(2), now);
    face.settle(now);

    let after = face.to_raise().unwrap().beside.unwrap().0;

    assert!(after.y > before.y);

    face.scrolled = 600.0;
    face.is_stale = true;
    face.settle(now);

    assert_eq!(face.to_raise(), None);

    let (mut face, now) = garden(Place::Window);
    let margins = face.extent.margins();
    let tip_owner = face
        .page
        .targets
        .iter()
        .find(|target| target.told.is_some())
        .unwrap()
        .rect;

    let tip_at = middle_of(tip_owner, margins);

    face.point(
        Pointed::Moved {
            x: tip_at.0,
            y: tip_at.1,
        },
        now,
    );

    let due = face.until(now).unwrap();

    face.go_on(due);

    let before = face.to_raise().unwrap().beside.unwrap().0;

    face.say(GardenNews::Shifted(2), due);
    face.settle(due);

    let after = face.to_raise().unwrap().beside.unwrap().0;

    assert!(after.y > before.y);

    face.scrolled = 600.0;
    face.is_stale = true;
    face.settle(due);

    assert_eq!(face.to_raise(), None);
}

#[test]
fn a_leaf_that_answers_a_press_takes_the_keys_though_it_comes_from_another_thread() {
    let (mut face, now) = garden(Place::Window);

    face.desk.post().send(GardenNews::RaiseAsAsked("leaf"));
    face.take_what_is_posted(now);
    face.settle(now);

    assert!(face.to_raise().unwrap().takes_the_keys);

    face.desk.post().send(GardenNews::Raise("leaf"));
    face.take_what_is_posted(now);
    face.desk.post().send(GardenNews::Raise("leaf"));
    face.take_what_is_posted(now);
    face.settle(now);

    assert!(!face.to_raise().unwrap().takes_the_keys);
}

#[test]
fn a_leaf_raised_from_another_thread_asks_for_no_grab_on_a_window_and_a_slider_in_a_leaf_is_dragged()
 {
    let (mut face, now) = garden(Place::Window);

    face.desk.post().send(GardenNews::Raise("leaf"));
    face.take_what_is_posted(now);
    face.settle(now);

    let rise = face.to_raise().unwrap();

    assert!(!rise.takes_the_keys);

    let margins = face.extent.margins();

    face.is_put(Rect::new(40.0, 60.0, rise.card.width, rise.card.height));
    face.settle(now);

    let slider = face
        .page
        .targets
        .iter()
        .find(|target| matches!(target.deed, Deed::Slide { .. }))
        .unwrap()
        .rect;
    let slider_at = middle_of(slider, margins);

    face.point(
        Pointed::Moved {
            x: slider_at.0,
            y: slider_at.1,
        },
        now,
    );

    assert!(face.is_dragged_by_a_finger());

    let (mut panel, now) = garden(Place::Panel {
        edge: Edge::Bottom,
        thickness: 42,
        bearing: Bearing::default(),
        yields: false,
    });

    panel.desk.post().send(GardenNews::Raise("leaf"));
    panel.take_what_is_posted(now);
    panel.settle(now);

    assert!(panel.to_raise().unwrap().takes_the_keys);
}

#[test]
fn a_button_of_a_panel_is_met_at_the_very_edge_and_corner_of_the_screen() {
    let (mut panel, now) = garden(Place::Panel {
        edge: Edge::Bottom,
        thickness: 42,
        bearing: Bearing::default(),
        yields: false,
    });
    let corner = (0.0, f64::from(panel.extent.height) - 0.5);

    assert!(panel.page.at(0.0, corner.1 as f32).is_none());

    panel.point(
        Pointed::Moved {
            x: corner.0,
            y: corner.1,
        },
        now,
    );

    let (x, y) = panel.pointed.unwrap();

    assert!(panel.page.at(x, y).is_some(), "nothing is met at {x}, {y}");
}

struct Floating {
    makes_way: bool,
}

impl App for Floating {
    type Message = bool;

    fn title(&self) -> String {
        "Floating".to_owned()
    }

    fn place(&self) -> Place {
        Place::Panel {
            edge: Edge::Bottom,
            thickness: 36,
            bearing: Bearing {
                floats: 8,
                shades: 12,
                ..Bearing::default()
            },
            yields: self.makes_way,
        }
    }

    fn view(&self) -> Element<bool> {
        Element::text("Now")
    }

    fn update(&mut self, makes_way: bool, _: &mut Desk<bool>) {
        self.makes_way = makes_way;
    }
}

#[test]
fn a_bar_that_is_told_to_make_way_or_not_does_so_at_once() {
    const LONG_ENOUGH: Duration = Duration::from_secs(1);

    let mut bar = face(Floating { makes_way: true });
    let mut now = Instant::now();

    let mut stands_off = |bar: &mut Face<Floating>| {
        now += LONG_ENOUGH;
        bar.go_on(now);
        now += LONG_ENOUGH;
        bar.go_on(now);
        bar.settle(now);
        bar.room.window.x > 0.0
    };

    assert!(stands_off(&mut bar));

    bar.is_crowded(true);

    assert!(!stands_off(&mut bar));

    for makes_way in [false, true] {
        bar.desk.post().send(makes_way);
        bar.take_what_is_posted(Instant::now());

        assert_eq!(stands_off(&mut bar), !makes_way);
    }
}

#[derive(Default)]
struct Drawing {
    strokes: Vec<Stroke>,
    lines_below: usize,
}

impl App for Drawing {
    type Message = Stroke;

    fn title(&self) -> String {
        "Drawing".to_owned()
    }

    fn view(&self) -> Element<Stroke> {
        let size = vde_core::Size {
            width: 4000,
            height: 2000,
        };

        let canvas = Element::Canvas(Canvas {
            key: "picture".to_owned(),
            size,
            tall: 200.0,
            pieces: Rc::from([]),
            closer: None,
            under: None,
            over: None,
            hand: Hand::Draws(Rc::new(|stroke| stroke)),
            gives: None,
            lies_in: None,
        });

        Element::column(
            [Element::text("Above"), canvas]
                .into_iter()
                .chain((0..self.lines_below).map(|_| Element::text("Below")))
                .collect(),
        )
    }

    fn update(&mut self, stroke: Stroke, _: &mut Desk<Stroke>) {
        self.strokes.push(stroke);
    }
}

#[test]
fn a_canvas_is_zoomed_by_control_and_the_wheel_and_dragged_by_the_middle_button() {
    let mut face = face(Drawing::default());
    let easel = |face: &Face<Drawing>| face.page.easels[0].1.clone();
    let wheel = |down| Pointed::Scrolled {
        across: 0.0,
        down,
        is_smooth: false,
    };

    let fitted = easel(&face);
    let middle = (
        fitted.view.x + fitted.view.width / 2.0,
        fitted.view.y + fitted.view.height / 2.0,
    );

    assert!(fitted.picture.width <= fitted.view.width);
    assert!(fitted.picture.height <= fitted.view.height);

    point(&mut face, middle);
    face.holds(Modifiers::CONTROL);
    face.point(wheel(-15.0), Instant::now());
    face.point(wheel(-15.0), Instant::now());
    face.settle(Instant::now());

    let closer = easel(&face);

    assert!(closer.picture.width > fitted.picture.width * 1.5);

    face.holds(Modifiers::NONE);

    let button = PointerButton::Middle;

    face.point(Pointed::Pressed { button, at: 0 }, Instant::now());
    point(&mut face, (middle.0 - 20.0, middle.1));
    face.point(Pointed::Released { button }, Instant::now());
    point(&mut face, middle);
    face.settle(Instant::now());

    let dragged = easel(&face);

    assert_eq!(dragged.picture.x, closer.picture.x - 20.0);
    assert!(
        face.app
            .strokes
            .iter()
            .all(|stroke| matches!(stroke, Stroke::Over { .. }))
    );

    face.app.strokes.clear();

    let button = PointerButton::Left;
    let at = |across: f32, down: f32| {
        (
            dragged.picture.x + across * dragged.picture.width,
            dragged.picture.y + down * dragged.picture.height,
        )
    };

    point(&mut face, at(0.5, 0.5));
    face.point(Pointed::Pressed { button, at: 0 }, Instant::now());
    face.point(Pointed::Released { button }, Instant::now());

    let (across, down) = (0.5, 0.5);

    let near = |stroke: &Stroke| {
        matches!(stroke, Stroke::Begins { across: a, down: d }
            if (a - across).abs() < 0.01 && (d - down).abs() < 0.01)
    };

    assert!(face.app.strokes.iter().any(near));
    assert_eq!(face.app.strokes.last(), Some(&Stroke::Ends));
}

#[test]
fn the_wheel_goes_on_to_the_page_over_a_picture_that_is_seen_whole() {
    let mut face = face(Drawing {
        lines_below: 200,
        ..Drawing::default()
    });

    let view = face.page.easels[0].1.view;

    point(&mut face, (view.x + 2.0, view.y + 2.0));
    face.point(
        Pointed::Scrolled {
            across: 0.0,
            down: 15.0,
            is_smooth: false,
        },
        Instant::now(),
    );
    face.settle(Instant::now());

    assert!(face.page.scrolled > 0.0);
    assert!(face.page.easels[0].1.view.y < view.y);
}

#[derive(Clone, Debug, PartialEq)]
enum Viewed {
    Turned(usize),
    Picked(&'static str),
    Copied,
    Closed,
    Deleted,
    Asks,
    Raises,
}

#[derive(Default)]
struct Viewer {
    is_open: bool,
    tab: usize,
    heard: Vec<Viewed>,
}

impl App for Viewer {
    type Message = Viewed;

    fn title(&self) -> String {
        "Viewer".to_owned()
    }

    fn view(&self) -> Element<Viewed> {
        Element::button("Behind", Viewed::Deleted)
    }

    fn dialog(&self) -> Option<Dialog<Viewed>> {
        let tabs = ["One", "Two", "Three"]
            .into_iter()
            .enumerate()
            .map(|(place, text)| Choice {
                text: text.to_owned(),
                tone: Tone::Plain,
                means: Viewed::Turned(place),
            })
            .collect();
        let offer = |text: &str, means| Offer {
            text: text.to_owned(),
            picture: None,
            means,
        };
        let list = Setting::Offers(Offers {
            all: vec![
                offer("First", Viewed::Picked("first")),
                offer("Second", Viewed::Picked("second")),
            ],
            chosen: Some(0),
            unless_chosen: String::new(),
        });
        let value = Setting::Said(Value {
            beside: Some((Icon::Copy, Viewed::Copied)),
            ..Value::of("a value")
        });

        self.is_open.then(|| Dialog {
            title: "About it".to_owned(),
            icon: Icon::Info,
            view: Element::column(vec![
                Element::Switcher(tabs, Some(self.tab)),
                Element::Snug(vec![
                    Element::setting("List", "", list, None),
                    Element::setting("Value", "", value, None),
                    Element::switch("Asked first", false, Viewed::Asks),
                ]),
            ]),
            wide: 300.0,
            tall: 260.0,
            closed: Viewed::Closed,
        })
    }

    fn commands(&self) -> Vec<Command<Viewed>> {
        let delete = Chord::new(Modifiers::NONE, Key::Delete);

        vec![Command::new(Icon::Trash, "Delete", Viewed::Deleted).on(delete)]
    }

    fn leaf(&self, name: &str) -> Option<Leaf<Viewed>> {
        (name == "more").then(|| Leaf {
            view: Element::button("On the leaf", Viewed::Picked("leaf")),
            wide: 200.0,
            tallest: 100.0,
        })
    }

    fn update(&mut self, message: Viewed, desk: &mut Desk<Viewed>) {
        match message {
            Viewed::Turned(tab) => self.tab = tab,
            Viewed::Closed => self.is_open = false,

            Viewed::Raises => desk.raise("more"),

            Viewed::Asks => desk.ask(Question::new(
                "Sure?".to_owned(),
                String::new(),
                "Yes",
                Viewed::Picked("sure"),
            )),

            _ => {}
        }

        self.heard.push(message);
    }
}

#[test]
fn a_message_stands_above_what_lies_below_a_large_canvas() {
    let face = face(Drawing {
        lines_below: 2,
        ..Drawing::default()
    });
    let view = face.easels[0].1.view;

    assert!(view.bottom() < face.room.body.bottom());
    assert_eq!(face.room_for_messages().body, view);
}

#[test]
fn a_button_that_copies_shows_a_tick_for_a_while() {
    let mut face = viewer();
    let mut now = Instant::now();
    let shows = |face: &Face<Viewer>, wanted: Icon| {
        face.shapes
            .iter()
            .any(|shape| matches!(shape, Shape::Icon { icon, .. } if *icon == wanted))
    };
    let copies = face
        .page
        .targets
        .iter()
        .find(|target| matches!(target.deed, Deed::Say(Viewed::Copied)))
        .map(|target| target.who)
        .unwrap();

    assert!(shows(&face, Icon::Copy) && !shows(&face, Icon::Check));

    face.do_the_deed(copies, now);
    face.settle(now);

    assert!(shows(&face, Icon::Check) && !shows(&face, Icon::Copy));

    now = face.copied.unwrap().1;
    face.go_on(now);
    face.settle(now);

    assert!(shows(&face, Icon::Copy) && !shows(&face, Icon::Check));
}

fn viewer() -> Face<Viewer> {
    face(Viewer {
        is_open: true,
        ..Viewer::default()
    })
}

fn pressed_at(face: &mut Face<Viewer>, at: (f32, f32)) {
    let button = PointerButton::Left;

    point(face, at);
    face.point(Pointed::Pressed { button, at: 0 }, Instant::now());
    face.point(Pointed::Released { button }, Instant::now());
    face.settle(Instant::now());
}

fn middle_of_what_says(face: &Face<Viewer>, wanted: &Viewed) -> (f32, f32) {
    let target = face
        .page
        .targets
        .iter()
        .find(|target| matches!(&target.deed, Deed::Say(means) if means == wanted))
        .unwrap();

    middle(target.rect)
}

#[test]
fn a_dialog_is_closed_by_escape_by_its_cross_and_by_a_press_beside_it() {
    let mut face = viewer();

    press(&mut face, Key::Escape, Modifiers::NONE);

    assert_eq!(face.app.heard, [Viewed::Closed]);

    face.app.is_open = true;
    face.say(Viewed::Turned(0), Instant::now());
    face.settle(Instant::now());

    let cross = middle_of_what_says(&face, &Viewed::Closed);

    pressed_at(&mut face, cross);

    assert!(!face.app.is_open);

    face.app.is_open = true;
    face.say(Viewed::Turned(0), Instant::now());
    face.settle(Instant::now());

    let card = face.dialog_card.unwrap();

    pressed_at(&mut face, (card.x + 4.0, card.y + card.height - 4.0));

    assert!(face.app.is_open);

    pressed_at(&mut face, (card.x - 4.0, card.y + 4.0));

    assert!(!face.app.is_open);
    assert!(!face.app.heard.contains(&Viewed::Deleted));
}

#[test]
fn what_lies_behind_a_dialog_is_neither_pressed_nor_struck() {
    let mut face = viewer();

    press(&mut face, Key::Delete, Modifiers::NONE);

    assert_eq!(face.app.heard, []);

    press(&mut face, Key::Escape, Modifiers::NONE);
    press(&mut face, Key::Delete, Modifiers::NONE);

    assert_eq!(face.app.heard, [Viewed::Closed, Viewed::Deleted]);
}

#[test]
fn the_arrows_turn_the_tabs_of_a_dialog_and_tab_reaches_all_of_it() {
    let mut face = viewer();

    press(&mut face, Key::Right, Modifiers::NONE);
    face.settle(Instant::now());
    press(&mut face, Key::Right, Modifiers::NONE);
    face.settle(Instant::now());
    press(&mut face, Key::Right, Modifiers::NONE);
    face.settle(Instant::now());
    press(&mut face, Key::Left, Modifiers::NONE);

    assert_eq!(
        face.app.heard,
        [Viewed::Turned(1), Viewed::Turned(2), Viewed::Turned(1)]
    );

    let mut reached = Vec::new();

    for _ in 0..8 {
        press(&mut face, Key::Tab, Modifiers::NONE);
        face.settle(Instant::now());

        if let Some(who) = face.focused
            && !reached.contains(&who)
        {
            reached.push(who);
        }
    }

    assert_eq!(reached.len(), 5);
}

#[test]
fn a_list_of_a_dialog_opens_above_it_and_says_what_is_chosen() {
    let mut face = viewer();

    press(&mut face, Key::Tab, Modifiers::NONE);
    face.settle(Instant::now());
    press(&mut face, Key::Tab, Modifiers::NONE);
    face.settle(Instant::now());
    press(&mut face, Key::Enter, Modifiers::NONE);
    face.settle(Instant::now());

    assert!(matches!(face.over, Some(Over::Menu(_))));
    assert!(face.app.is_open);

    press(&mut face, Key::Down, Modifiers::NONE);
    press(&mut face, Key::Enter, Modifiers::NONE);

    assert_eq!(face.app.heard, [Viewed::Picked("second")]);
    assert!(face.over.is_none());
    assert!(face.app.is_open);
}

#[test]
fn a_question_stands_over_a_dialog_and_escape_leaves_the_question_alone() {
    let mut face = viewer();

    face.say(Viewed::Asks, Instant::now());
    face.settle(Instant::now());
    press(&mut face, Key::Escape, Modifiers::NONE);

    assert!(face.over.is_none());
    assert!(face.app.is_open);
    assert_eq!(face.app.heard, [Viewed::Asks]);
}

#[test]
fn a_leaf_raised_over_a_dialog_is_pressed_and_left_without_closing_it() {
    let mut face = viewer();

    face.say(Viewed::Raises, Instant::now());
    face.settle(Instant::now());

    assert!(matches!(face.over, Some(Over::Leaf(_))));

    let on_the_leaf = middle_of_what_says(&face, &Viewed::Picked("leaf"));

    press(&mut face, Key::Right, Modifiers::NONE);
    pressed_at(&mut face, on_the_leaf);

    assert_eq!(face.app.heard, [Viewed::Raises, Viewed::Picked("leaf")]);
    assert!(face.app.is_open);

    press(&mut face, Key::Escape, Modifiers::NONE);

    assert!(face.over.is_none());
    assert!(face.app.is_open);
}

#[derive(Debug, Default)]
struct Table {
    chosen: Rc<Chosen>,
    said: Vec<OfATable>,
    rows: usize,
    side: f32,
    aside: Option<f32>,
    column: Option<f32>,
}

#[derive(Clone, Debug, PartialEq)]
enum OfATable {
    Picked(Pick),
    Aside(Option<f32>),
    Column(Option<f32>),
    Sorted,
    Zoomed(Zoom),
}

impl App for Table {
    type Message = OfATable;

    fn title(&self) -> String {
        "Table".to_owned()
    }

    fn view(&self) -> Element<OfATable> {
        let side = self.side;
        let heads = [("Name", None), ("Size", Some(self.column.unwrap_or(100.0)))]
            .into_iter()
            .map(|(text, wide)| Head {
                text: text.to_owned(),
                wide,
                is_at_the_end: false,
                is_falling: None,
                inset: 0.0,
                total: None,
                total_tone: Tone::Plain,
                means: OfATable::Sorted,
                resized: wide
                    .map(|_| -> Rc<dyn Fn(Option<f32>) -> OfATable> { Rc::new(OfATable::Column) }),
                menu: None,
            })
            .collect();
        let rows = Element::Many(Many {
            is_a_table: true,
            count: self.rows,
            wide: None,
            tall: side + 10.0,
            made: Rc::new(move |at| {
                Element::Line(Line {
                    icon: Icon::File,
                    picture: None,
                    side,
                    text: format!("n{at}"),
                    tone: Tone::Plain,
                    after: None,
                    ends_with: None,
                    columns: vec![Column {
                        text: "1 kB".to_owned(),
                        tone: Tone::Plain,
                        wide: 100.0,
                        is_at_the_end: true,
                    }],
                    is_chosen: false,
                    means: None,
                    menu: None,
                })
            }),
            picks: Some(Picks {
                chosen: Rc::clone(&self.chosen),
                has_the_keys: true,
                said: Rc::new(OfATable::Picked),
                menu: None,
                gives: Some(Rc::new(Carried::default)),
            }),
            naming: None,
            named: None,
        });

        Element::framed(Frame {
            aside: Some(Aside {
                foot: None,
                is_a_rail: false,
                view: Element::text("aside"),
                wide: self.aside,
                resized: Rc::new(OfATable::Aside),
            }),
            head: None,
            body: Element::close(vec![Element::Heads(heads), Element::scrolled("rows", rows)])
                .zooms(OfATable::Zoomed),
            foot: None,
        })
    }

    fn update(&mut self, message: OfATable, _: &mut Desk<OfATable>) {
        match &message {
            OfATable::Picked(pick) => Rc::make_mut(&mut self.chosen).take(pick, self.rows),
            OfATable::Aside(wide) => self.aside = *wide,
            OfATable::Column(wide) => self.column = *wide,
            OfATable::Zoomed(Zoom::By(by)) => self.side += 8.0 * *by as f32,
            OfATable::Zoomed(Zoom::Usual) => self.side = 20.0,
            OfATable::Sorted => {}
        }

        self.said.push(message);
    }
}

fn table(rows: usize) -> Face<Table> {
    let mut face = Face::new(
        Table {
            rows,
            side: 20.0,
            ..Table::default()
        },
        &Settings::default(),
        Desk::default(),
        Measure::like(1.0, 8.0, 17.0),
    );

    let extent = Extent {
        width: 1000,
        height: 600,
        states: States {
            is_full_screen: true,
            ..States::default()
        },
        ..face.extent
    };

    face.is_still = true;
    face.fits(extent, None);
    face.settle(Instant::now());
    face
}

impl Face<Table> {
    fn row(&mut self, at: usize) -> Rect {
        self.settle(Instant::now());
        self.page.lists()[0].1.rect_of(at)
    }

    fn scrolled_by(&mut self) -> f32 {
        self.settle(Instant::now());
        self.page.regions[0].scrolled
    }

    fn down(&mut self, at: (f32, f32), time: u32) {
        point(self, at);
        self.point(
            Pointed::Pressed {
                button: PointerButton::Left,
                at: time,
            },
            Instant::now(),
        );
    }

    fn up(&mut self) {
        self.point(
            Pointed::Released {
                button: PointerButton::Left,
            },
            Instant::now(),
        );
    }

    fn turns_the_wheel(&mut self, notches: f64) {
        self.point(
            Pointed::Scrolled {
                across: 0.0,
                down: -notches * LINES_A_NOTCH,
                is_smooth: false,
            },
            Instant::now(),
        );
    }

    fn chosen(&self) -> Vec<usize> {
        self.app.chosen.items().collect()
    }

    fn grip(&mut self, wanted: Widened) -> Rect {
        self.settle(Instant::now());
        self.page
            .targets
            .iter()
            .find_map(|target| match &target.deed {
                Deed::Widen(widening) if widening.of == wanted => Some(target.rect),
                _ => None,
            })
            .unwrap()
    }
}

fn name_of(row: Rect) -> (f32, f32) {
    (row.x + 40.0, row.y + row.height / 2.0)
}

fn after_the_name_of(row: Rect) -> (f32, f32) {
    (row.x + 300.0, row.y + row.height / 2.0)
}

fn beside_the_name_of(row: Rect) -> (f32, f32) {
    (row.right() - 50.0, row.y + row.height / 2.0)
}

fn has_carried(face: &mut Face<Table>) -> bool {
    face.wishes()
        .iter()
        .any(|wish| matches!(wish, Wish::Carry(_)))
}

#[test]
fn rows_of_a_table_touch_one_another() {
    let mut face = table(5);

    let rows: Vec<Rect> = (0..5).map(|at| face.row(at)).collect();

    for pair in rows.windows(2) {
        assert_eq!(pair[0].bottom(), pair[1].y);
    }
}

#[test]
fn a_press_beside_a_name_chooses_that_row_once_let_go() {
    let mut face = table(20);

    let row = face.row(3);

    face.down(beside_the_name_of(row), 0);

    assert_eq!(face.chosen(), []);

    face.up();

    assert_eq!(face.chosen(), [3]);

    face.holds(Modifiers::SHIFT);

    let below = face.row(5);

    face.down(beside_the_name_of(below), 1000);
    face.up();

    assert_eq!(face.chosen(), [3, 4, 5]);

    face.holds(Modifiers::CONTROL);
    face.down(beside_the_name_of(row), 2000);
    face.up();

    assert_eq!(face.chosen(), [4, 5]);
}

#[test]
fn a_drag_from_beside_a_name_draws_a_band_and_one_from_the_name_carries_the_chosen() {
    let mut face = table(20);

    let (first, fourth) = (face.row(1), face.row(4));

    face.down(beside_the_name_of(first), 0);
    point(&mut face, beside_the_name_of(fourth));
    face.up();

    assert_eq!(face.chosen(), [1, 2, 3, 4]);
    assert!(
        !face
            .wishes()
            .iter()
            .any(|wish| matches!(wish, Wish::Carry(_)))
    );

    let third = face.row(2);

    face.down(name_of(third), 1000);
    point(&mut face, name_of(fourth));

    assert!(
        face.wishes()
            .iter()
            .any(|wish| matches!(wish, Wish::Carry(_)))
    );
    assert_eq!(face.chosen(), [1, 2, 3, 4]);
}

#[test]
fn a_drag_from_the_empty_room_after_a_name_carries_that_row_alone() {
    let mut face = table(20);

    let (first, third, fourth) = (face.row(1), face.row(3), face.row(4));

    face.down(name_of(first), 0);
    face.up();
    face.down(after_the_name_of(third), 1000);

    assert_eq!(face.chosen(), [3]);

    let (x, y) = after_the_name_of(third);

    point(&mut face, (x + 3.0, y));

    assert!(!has_carried(&mut face));

    point(&mut face, (x + 5.0, y));

    assert!(has_carried(&mut face));

    point(&mut face, after_the_name_of(fourth));

    assert_eq!(face.chosen(), [3]);
}

#[test]
fn a_chosen_row_is_carried_from_anywhere_in_it_with_all_the_others() {
    let mut face = table(20);

    let (first, third) = (face.row(1), face.row(3));

    face.down(beside_the_name_of(first), 0);
    point(&mut face, beside_the_name_of(third));
    face.up();
    face.down(beside_the_name_of(third), 1000);
    point(&mut face, beside_the_name_of(first));

    assert!(has_carried(&mut face));
    assert_eq!(face.chosen(), [1, 2, 3]);
}

#[test]
fn a_click_on_one_of_several_chosen_chooses_it_alone_only_once_let_go() {
    let mut face = table(20);

    let (first, second, third) = (face.row(1), face.row(2), face.row(3));

    for (at, place) in [
        name_of(second),
        after_the_name_of(second),
        beside_the_name_of(second),
    ]
    .into_iter()
    .enumerate()
    {
        let time = at as u32 * 10_000;

        face.down(beside_the_name_of(first), time);
        point(&mut face, beside_the_name_of(third));
        face.up();
        face.down(place, time + 5_000);

        assert_eq!(face.chosen(), [1, 2, 3]);

        face.up();

        assert_eq!(face.chosen(), [2]);

        face.down((first.x + 300.0, 590.0), time + 8_000);
        face.up();
    }

    assert!(!has_carried(&mut face));
}

#[test]
fn control_and_shift_draw_a_band_from_a_name_that_adds_to_what_is_chosen() {
    for held in [Modifiers::CONTROL, Modifiers::SHIFT] {
        let mut face = table(20);

        let (first, fourth, fifth) = (face.row(1), face.row(4), face.row(5));

        face.down(name_of(first), 0);
        face.up();
        face.holds(held);
        face.down(name_of(fourth), 1000);
        point(&mut face, name_of(fifth));
        face.holds(Modifiers::NONE);
        face.up();

        assert!(!has_carried(&mut face));
        assert_eq!(face.chosen(), [1, 4, 5]);
    }
}

#[test]
fn a_click_counts_with_the_key_that_was_held_as_it_was_pressed() {
    let mut face = table(20);

    let (first, fourth) = (face.row(1), face.row(4));

    face.down(name_of(first), 0);
    face.up();
    face.holds(Modifiers::CONTROL);
    face.down(name_of(fourth), 1000);
    face.holds(Modifiers::NONE);
    face.up();

    assert_eq!(face.chosen(), [1, 4]);
}

#[derive(Default)]
struct Ordered {
    order: Vec<usize>,
}

impl App for Ordered {
    type Message = (usize, Shuffle);

    fn title(&self) -> String {
        "Ordered".to_owned()
    }

    fn view(&self) -> Element<(usize, Shuffle)> {
        let row = |number: &usize| {
            let number = *number;

            Element::button(format!("Row {number}"), (number, Shuffle::LetGo))
                .shuffled(format!("row {number}"), move |shuffle| (number, shuffle))
        };

        Element::column(self.order.iter().map(row).collect())
    }

    fn update(&mut self, (number, shuffle): (usize, Shuffle), _: &mut Desk<(usize, Shuffle)>) {
        if let Shuffle::To(place) = shuffle {
            self.order.retain(|other| *other != number);
            self.order.insert(place, number);
        }
    }
}

#[test]
fn what_is_carried_past_the_edge_of_a_long_list_takes_the_list_along() {
    let mut face = face(Ordered {
        order: (0..60).collect(),
    });

    let extent = Extent {
        width: 1000,
        height: 600,
        states: States {
            is_full_screen: true,
            ..States::default()
        },
        ..face.extent
    };

    face.fits(extent, None);
    face.settle(Instant::now());

    let from = middle(face.page.targets[0].rect);
    let now = Instant::now();

    point(&mut face, from);
    face.point(
        Pointed::Pressed {
            button: PointerButton::Left,
            at: 0,
        },
        now,
    );
    point(&mut face, (from.0, 700.0));

    let at_first = face.app.order.iter().position(|number| *number == 0);

    for tick in 1..=300 {
        face.go_on(now + Duration::from_millis(20 * tick));
    }

    assert!(at_first.unwrap() < 30);
    assert_eq!(face.app.order.last(), Some(&0));
    assert!(face.scrolled > 0.0);

    point(&mut face, (from.0, -100.0));

    for tick in 301..=600 {
        face.go_on(now + Duration::from_millis(20 * tick));
    }

    assert_eq!(face.app.order.first(), Some(&0));
    assert_eq!(face.scrolled, 0.0);

    face.point(
        Pointed::Released {
            button: PointerButton::Left,
        },
        now,
    );
    face.go_on(now + Duration::from_secs(20));

    assert_eq!(face.edge_due, None);
}

struct Queue {
    order: Vec<usize>,
    chosen: Rc<Chosen>,
}

#[derive(Clone, Debug, PartialEq)]
enum OfAQueue {
    Picked(Pick),
    Carried(usize, Shuffle),
}

impl App for Queue {
    type Message = OfAQueue;

    fn title(&self) -> String {
        "Queue".to_owned()
    }

    fn view(&self) -> Element<OfAQueue> {
        let order = self.order.clone();

        let rows = Element::Many(Many {
            count: self.order.len(),
            wide: None,
            tall: 30.0,
            is_a_table: true,
            made: Rc::new(move |at| {
                let number = order[at];
                let row = Area {
                    menu: Some(Rc::new(Vec::new)),
                    ..Area::of(format!("waits {number}"), Element::text("A row"))
                };

                Element::from(row).shuffled(format!("row {number}"), move |shuffle| {
                    OfAQueue::Carried(number, shuffle)
                })
            }),
            picks: Some(Picks {
                chosen: Rc::clone(&self.chosen),
                has_the_keys: true,
                said: Rc::new(OfAQueue::Picked),
                menu: None,
                gives: None,
            }),
            naming: None,
            named: None,
        });

        Element::scrolled("queue", rows)
    }

    fn update(&mut self, message: OfAQueue, _: &mut Desk<OfAQueue>) {
        match message {
            OfAQueue::Picked(pick) => {
                Rc::make_mut(&mut self.chosen).take(&pick, self.order.len());
            }

            OfAQueue::Carried(number, Shuffle::To(place)) => {
                self.order.retain(|other| *other != number);
                self.order.insert(place, number);
                self.chosen = Rc::new(Chosen::only(place));
            }

            OfAQueue::Carried(..) => {}
        }
    }
}

#[test]
fn a_row_of_a_list_that_is_chosen_from_is_carried_to_where_the_pointer_is() {
    let mut face = face(Queue {
        order: (0..500).collect(),
        chosen: Rc::default(),
    });
    let at = |face: &mut Face<Queue>, place: usize| {
        face.settle(Instant::now());
        middle(face.page.lists()[0].1.rect_of(place))
    };

    let (third, eighth) = (at(&mut face, 2), at(&mut face, 7));
    let pressed = Pointed::Pressed {
        button: PointerButton::Left,
        at: 0,
    };
    let released = Pointed::Released {
        button: PointerButton::Left,
    };

    point(&mut face, third);
    face.point(pressed, Instant::now());

    assert_eq!(face.app.chosen.items().collect::<Vec<_>>(), [2]);

    point(&mut face, eighth);
    point(&mut face, (eighth.0, eighth.1 + 1.0));
    face.point(released, Instant::now());

    assert_eq!(face.app.order[7], 2);
    assert_eq!(face.app.chosen.items().collect::<Vec<_>>(), [7]);
    assert_eq!(face.app.order[2], 3);

    face.update_the_choice([1, 3]);

    let second = at(&mut face, 1);

    point(&mut face, second);
    face.point(
        Pointed::Pressed {
            button: PointerButton::Left,
            at: 5000,
        },
        Instant::now(),
    );
    face.point(released, Instant::now());

    assert_eq!(face.app.chosen.items().collect::<Vec<_>>(), [1]);
}

impl Face<Queue> {
    fn update_the_choice(&mut self, these: [usize; 2]) {
        self.app.chosen = Rc::new(Chosen::these(these));
        self.is_stale = true;
    }
}

#[test]
fn a_band_held_at_the_edge_goes_on_scrolling_by_itself() {
    let mut face = table(100);

    let first = face.row(0);
    let now = Instant::now();

    face.down(beside_the_name_of(first), 0);
    point(&mut face, (first.x + 300.0, 598.0));

    for tick in 1..=600 {
        face.go_on(now + Duration::from_millis(20 * tick));
    }

    assert!(face.scrolled_by() > 0.0);
    assert_eq!(face.chosen().len(), 100);

    face.up();

    assert_eq!(face.edge_due, None);
}

#[test]
fn a_list_goes_on_while_something_hangs_near_its_edge_and_waits_a_moment_first() {
    let mut face = table(100);

    let now = Instant::now();
    let after = |millis| now + Duration::from_millis(millis);
    let hold = |face: &mut Face<Table>, y: f64, from: u64, to: u64| {
        face.hangs(Some((500.0, y)), after(from));

        for at in (from..=to).step_by(8) {
            face.go_on(after(at));
        }

        face.scrolled_by()
    };

    assert_eq!(hold(&mut face, 300.0, 0, 1000), 0.0);
    assert!(!face.is_pulled_by_what_hangs());

    assert_eq!(hold(&mut face, 590.0, 1000, 1200), 0.0);
    assert!(face.is_pulled_by_what_hangs());

    let a_little = hold(&mut face, 575.0, 1200, 1700);
    let much_more = hold(&mut face, 599.0, 1700, 2200) - a_little;

    assert!(a_little > 0.0);
    assert!(much_more > 2.0 * a_little, "{a_little} {much_more}");

    let at_the_end = hold(&mut face, 599.0, 2200, 9000);

    assert_eq!(at_the_end, face.page.regions[0].most);
    assert!(!face.is_pulled_by_what_hangs());
    assert_eq!(face.pulled_due(after(9000)), None);

    let top = f64::from(face.page.regions[0].view.y) + 1.0;

    assert_eq!(hold(&mut face, top, 9000, 16000), 0.0);

    face.hangs(Some((500.0, 599.0)), after(16000));
    face.carrying_ends(false, after(16000));

    assert!(!face.is_pulled_by_what_hangs());
}

#[derive(Default)]
struct Pair {
    is_second_led: bool,
    chosen: [Rc<Chosen>; 2],
    share: Option<f32>,
}

#[derive(Clone)]
enum OfAPair {
    Picked(usize, Pick),
    Shared(Option<f32>),
}

impl App for Pair {
    type Message = OfAPair;

    fn title(&self) -> String {
        "Pair".to_owned()
    }

    fn view(&self) -> Element<OfAPair> {
        let side = |place: usize| {
            Element::Many(Many {
                is_a_table: false,
                count: 40,
                wide: None,
                tall: 20.0,
                made: Rc::new(|at| Element::text(format!("row {at}"))),
                picks: Some(Picks {
                    chosen: Rc::clone(&self.chosen[place]),
                    has_the_keys: self.is_second_led == (place == 1),
                    said: Rc::new(move |pick| OfAPair::Picked(place, pick)),
                    menu: None,
                    gives: None,
                }),
                naming: None,
                named: None,
            })
        };

        Element::halves(Halves {
            first: Element::scrolled("first", side(0)),
            second: Element::scrolled("second", side(1)),
            share: self.share,
            is_stacked: false,
            shared: Rc::new(OfAPair::Shared),
        })
    }

    fn update(&mut self, message: OfAPair, _: &mut Desk<OfAPair>) {
        match message {
            OfAPair::Picked(place, pick) => {
                self.is_second_led = place == 1;
                Rc::make_mut(&mut self.chosen[place]).take(&pick, 40);
            }

            OfAPair::Shared(share) => self.share = share,
        }
    }
}

#[test]
fn the_keys_go_to_the_list_the_program_says_has_them_and_the_line_between_is_dragged() {
    let mut face = Face::new(
        Pair::default(),
        &Settings::default(),
        Desk::default(),
        Measure::like(1.0, 8.0, 17.0),
    );

    face.settle(Instant::now());

    let lists: Vec<Rect> = face.page.regions.iter().map(|region| region.view).collect();

    assert_eq!(lists.len(), 2);
    assert!((lists[0].width - lists[1].width).abs() <= 2.0);
    assert!(lists[0].right() < lists[1].x);

    press(&mut face, Key::Down, Modifiers::NONE);

    assert_eq!(face.app.chosen[0].count(), 1);

    face.app.is_second_led = true;
    face.take_back(Instant::now());
    press(&mut face, Key::Down, Modifiers::NONE);

    assert_eq!(face.app.chosen[1].count(), 1);
    assert!(face.app.is_second_led);

    let line = face
        .page
        .targets
        .iter()
        .find(|target| matches!(target.deed, Deed::Widen(_)))
        .map(|target| target.rect)
        .unwrap();
    let at = (line.x + line.width / 2.0, line.y + 100.0);

    dragged(&mut face, at, -80.0);

    assert!(face.app.share.unwrap() < 0.45, "{:?}", face.app.share);
}

#[test]
fn the_keys_move_alone_with_ctrl_and_by_a_page_as_high_as_what_is_seen() {
    let mut face = table(100);

    let row = face.row(0);

    face.down(beside_the_name_of(row), 0);
    face.up();
    press(&mut face, Key::Down, Modifiers::CONTROL);
    press(&mut face, Key::Down, Modifiers::CONTROL);

    assert_eq!(face.chosen(), [0]);
    assert_eq!(face.app.chosen.stands_at(), Some(2));

    press(&mut face, Key::Letter(' '), Modifiers::CONTROL);

    assert_eq!(face.chosen(), [0, 2]);

    let before = face.app.chosen.stands_at().unwrap();

    press(&mut face, Key::PageDown, Modifiers::NONE);

    let by = face.app.chosen.stands_at().unwrap() - before;

    assert!(by > 6, "{by}");

    press(&mut face, Key::End, Modifiers::SHIFT);

    assert_eq!(face.chosen().last(), Some(&99));
}

#[test]
fn the_side_is_dragged_wider_told_once_and_put_back_by_two_presses() {
    let mut face = table(5);

    let grip = face.grip(Widened::Aside);
    let at = (grip.x + grip.width / 2.0, grip.y + 100.0);

    point(&mut face, at);

    assert_eq!(Some(face.shape()), PointerShape::named("col-resize"));

    face.down(at, 0);
    point(&mut face, (at.0 + 30.0, at.1));
    point(&mut face, (at.0 + 60.0, at.1));

    assert_eq!(face.app.said, []);
    assert!(face.grip(Widened::Aside).x > grip.x);

    face.up();

    assert_eq!(face.app.said, [OfATable::Aside(Some(300.0))]);

    let grip = face.grip(Widened::Aside);
    let at = (grip.x + 4.0, grip.y + 100.0);

    face.down(at, 1000);
    face.up();
    face.down(at, 1100);
    face.up();

    assert_eq!(face.app.said.last(), Some(&OfATable::Aside(None)));
}

#[test]
fn the_side_keeps_within_what_makes_sense() {
    let mut face = table(5);

    let grip = face.grip(Widened::Aside);

    face.down((grip.x + 4.0, 300.0), 0);
    point(&mut face, (5.0, 300.0));
    face.up();

    assert_eq!(face.app.aside, Some(160.0));

    let grip = face.grip(Widened::Aside);

    face.down((grip.x + 4.0, 300.0), 5000);
    point(&mut face, (990.0, 300.0));
    face.up();

    assert_eq!(face.app.aside, Some(420.0));
}

#[test]
fn a_column_is_made_wider_by_shift_and_the_arrows_on_its_head_and_its_width_is_told() {
    let mut face = table(5);

    face.focused = face
        .page
        .targets
        .iter()
        .find(|target| target.widens.is_some())
        .map(|target| target.who);

    press(&mut face, Key::Right, Modifiers::SHIFT);
    face.settle(Instant::now());

    assert_eq!(face.app.said, [OfATable::Column(Some(116.0))]);

    let told = found(&mut face, |node| node.states.has(State::Focused));
    let width = told[0].amount.as_ref().unwrap();

    assert_eq!(told[0].role, Role::ColumnHeader);
    assert_eq!((width.now, width.told.as_str()), (116.0, "116 px wide"));

    press(&mut face, Key::Left, Modifiers::SHIFT);
    face.settle(Instant::now());
    press(&mut face, Key::Enter, Modifiers::SHIFT);

    assert_eq!(
        face.app.said[1..],
        [OfATable::Column(Some(100.0)), OfATable::Column(None),]
    );
}

#[test]
fn a_column_is_made_wider_by_dragging_its_left_side() {
    let mut face = table(5);

    let grip = face.grip(Widened::Column(0));
    let at = (grip.x + grip.width / 2.0, grip.y + grip.height / 2.0);

    face.down(at, 0);
    point(&mut face, (at.0 - 50.0, at.1));

    assert_eq!(face.app.said, []);

    face.up();

    assert_eq!(face.app.said, [OfATable::Column(Some(150.0))]);
}

#[test]
fn ctrl_and_the_wheel_zoom_and_what_is_under_the_pointer_stays() {
    let mut face = table(200);

    point(&mut face, (600.0, 300.0));
    face.turns_the_wheel(-20.0);

    let before = face.scrolled_by();

    assert!(before > 0.0);

    let under = |face: &mut Face<Table>| {
        face.settle(Instant::now());

        let listed = face.page.lists()[0].1.clone();

        listed.nearest_to((600.0, 300.0)).unwrap()
    };
    let item = under(&mut face);

    face.holds(Modifiers::CONTROL);
    face.turns_the_wheel(2.0);

    assert_eq!(face.app.said, [OfATable::Zoomed(Zoom::By(2))]);
    assert_eq!(under(&mut face), item);
    assert!(face.scrolled_by() > before);
}

#[test]
fn a_list_at_its_top_stays_there_when_it_is_zoomed() {
    let mut face = table(200);

    point(&mut face, (600.0, 300.0));
    face.holds(Modifiers::CONTROL);
    face.turns_the_wheel(2.0);

    assert_eq!(face.scrolled_by(), 0.0);
}

#[test]
fn ctrl_with_plus_minus_and_nought_zooms_too() {
    let mut face = table(5);

    for key in ['=', '-', '0'] {
        press(&mut face, Key::Letter(key), Modifiers::CONTROL);
    }

    assert_eq!(
        face.app.said,
        [
            OfATable::Zoomed(Zoom::By(1)),
            OfATable::Zoomed(Zoom::By(-1)),
            OfATable::Zoomed(Zoom::Usual),
        ]
    );
}

#[derive(Default)]
struct Workbench {
    pressed: Vec<&'static str>,
}

impl App for Workbench {
    type Message = &'static str;

    fn title(&self) -> String {
        "Workbench".to_owned()
    }

    fn view(&self) -> Element<&'static str> {
        let tools = || {
            vec![vec![Entry {
                means: "Ellipse",
                icon: Icon::Blank,
                text: "Ellipse".to_owned(),
                about: String::new(),
                chords: vec!["e".to_owned()],
                marked: None,
            }]]
        };
        let shapes = |means: Option<&'static str>| {
            Element::BarButton(BarButton {
                icon: Some(Icon::Maximize),
                swatch: None,
                text: String::new(),
                is_chosen: means.is_none(),
                is_main: false,
                is_small: false,
                leads: Leads::ToOthers,
                means,
                menu: Some(Rc::new(tools)),
            })
        };

        let usual = Element::BarButton(BarButton {
            icon: Some(Icon::Check),
            swatch: None,
            text: "Save and copy".to_owned(),
            is_chosen: false,
            is_main: true,
            is_small: false,
            leads: Leads::Nowhere,
            means: Some("Usual"),
            menu: None,
        });

        Element::column(vec![
            Element::Bar(vec![shapes(Some("Box")), shapes(None), usual]).told("Shapes\tB"),
            Element::Zoom("picture".to_owned()),
            Element::Canvas(Canvas {
                key: "picture".to_owned(),
                size: vde_core::Size {
                    width: 4000,
                    height: 2000,
                },
                tall: 200.0,
                pieces: Rc::from([]),
                closer: None,
                under: None,
                over: None,
                hand: Hand::Draws(Rc::new(|_| "Stroked")),
                gives: None,
                lies_in: None,
            }),
        ])
    }

    fn menu(&self) -> Vec<Vec<Entry<&'static str>>> {
        vec![vec![Entry {
            means: "Its own",
            icon: Icon::Blank,
            text: "Its own".to_owned(),
            about: String::new(),
            chords: Vec::new(),
            marked: None,
        }]]
    }

    fn update(&mut self, means: &'static str, _: &mut Desk<&'static str>) {
        self.pressed.push(means);
    }
}

#[test]
fn the_menu_of_a_program_opens_by_a_key_where_nothing_has_the_keys() {
    let now = Instant::now();

    for (key, held) in [
        (Key::Menu, Modifiers::NONE),
        (Key::Function(10), Modifiers::SHIFT),
    ] {
        let mut face = face(Workbench::default());

        face.typed(&KeyEvent::pressed(key, held), now);
        face.typed(&KeyEvent::pressed(Key::Enter, Modifiers::NONE), now);

        assert_eq!(face.app.pressed, ["Its own"]);
    }
}

fn buttons_of_the_workbench(face: &Face<Workbench>) -> Vec<Rect> {
    face.page
        .targets
        .iter()
        .filter(|target| target.menu.is_some())
        .map(|target| target.rect)
        .collect()
}

fn pressed_on_the_workbench(
    face: &mut Face<Workbench>,
    rect: Rect,
    button: PointerButton,
    now: Instant,
) {
    point(
        face,
        (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0),
    );
    face.settle(now);
    face.point(Pointed::Pressed { button, at: 0 }, now);
}

#[test]
fn a_button_that_was_clicked_gets_no_outline_by_a_key_that_does_nothing_to_it() {
    #[derive(Default)]
    struct Pressed(usize);

    impl App for Pressed {
        type Message = ();

        fn title(&self) -> String {
            "Pressed".to_owned()
        }

        fn view(&self) -> Element<()> {
            Element::button("Press", ())
        }

        fn update(&mut self, (): (), _: &mut Desk<()>) {
            self.0 += 1;
        }
    }

    let mut face = face(Pressed::default());

    let button = face.page.beside(None, 1).unwrap();
    let Rect { x, y, .. } = face.page.of(button).unwrap().rect;

    click(&mut face, (x + 4.0, y + 4.0), PointerButton::Left);

    assert_eq!(face.app.0, 1);
    assert_eq!(face.focused, Some(button));

    press(
        &mut face,
        Key::Held(vde_core::Held::LeftSuper),
        Modifiers::NONE,
    );
    press(&mut face, Key::Letter('a'), Modifiers::NONE);

    assert!(!face.is_led_by_keys);

    press(&mut face, Key::Enter, Modifiers::NONE);

    assert!(face.is_led_by_keys);
    assert_eq!(face.app.0, 2);
}

#[test]
fn a_bar_button_is_pressed_at_once_and_opens_its_list_when_it_is_held_or_clicked_with_the_right_button()
 {
    let mut face = face(Workbench::default());
    let now = Instant::now();
    let [first, chosen] = buttons_of_the_workbench(&face)[..] else {
        panic!("two buttons");
    };
    let button = PointerButton::Left;

    pressed_on_the_workbench(&mut face, first, button, now);
    face.go_on(now + Duration::from_millis(100));
    face.point(Pointed::Released { button }, now);

    assert_eq!(face.app.pressed, ["Box"]);
    assert!(face.over.is_none());

    pressed_on_the_workbench(&mut face, first, button, now);
    face.go_on(now + Duration::from_secs(1));
    face.point(Pointed::Released { button }, now);

    assert!(matches!(face.over, Some(Over::Menu(_))));
    assert_eq!(face.app.pressed, ["Box"]);

    face.close_what_is_raised(now);

    let later = now + Duration::from_secs(5);

    pressed_on_the_workbench(&mut face, first, PointerButton::Right, later);

    assert!(matches!(face.over, Some(Over::Menu(_))));

    face.close_what_is_raised(later);

    let later = later + Duration::from_secs(5);

    pressed_on_the_workbench(&mut face, chosen, button, later);
    face.point(Pointed::Released { button }, later);

    assert!(matches!(face.over, Some(Over::Menu(_))));
    assert_eq!(face.app.pressed, ["Box"]);
}

#[test]
fn a_zoom_says_how_large_the_picture_is_seen_and_makes_it_larger_or_fits_it_again() {
    let mut face = face(Workbench::default());
    let now = Instant::now();
    let parts: Vec<Rect> = face
        .page
        .targets
        .iter()
        .filter(|target| matches!(target.deed, Deed::Zoom { .. }))
        .map(|target| target.rect)
        .collect();
    let [_, share, more] = parts[..] else {
        panic!("three parts");
    };
    let scale = |face: &Face<Workbench>| face.page.easels[0].1.scale();
    let click = |face: &mut Face<Workbench>, rect: Rect| {
        let button = PointerButton::Left;

        pressed_on_the_workbench(face, rect, button, now);
        face.point(Pointed::Released { button }, now);
        face.settle(now);
    };

    let fitted = scale(&face);

    click(&mut face, more);

    assert!(scale(&face) > fitted * 1.2);

    click(&mut face, share);

    assert_eq!(scale(&face).to_bits(), fitted.to_bits());
}

#[test]
fn a_bar_too_wide_for_its_room_keeps_every_button_and_drops_the_words_beside_the_signs() {
    let mut face = face(Workbench::default());
    let now = Instant::now();
    let usual = |face: &mut Face<Workbench>, width: u32| {
        let extent = Extent {
            width,
            ..face.extent
        };

        face.fits(extent, None);
        face.settle(now);

        face.page
            .targets
            .iter()
            .find(|target| matches!(target.deed, Deed::Say("Usual")))
            .map(|target| target.rect.width)
            .unwrap()
    };

    assert!(usual(&mut face, 600) > 100.0);
    assert!(is_written_on_the_workbench(&face, "Save and copy"));
    assert_eq!(usual(&mut face, 160).to_bits(), 36.0_f32.to_bits());
    assert!(!is_written_on_the_workbench(&face, "Save and copy"));
}

fn is_written_on_the_workbench(face: &Face<Workbench>, wanted: &str) -> bool {
    face.shapes
        .iter()
        .any(|shape| matches!(shape, Shape::Text { text, .. } if text == wanted))
}

#[derive(Default)]
struct Told {
    said: Vec<&'static str>,
    bell: Option<Edge>,
}

impl App for Told {
    type Message = &'static str;

    fn title(&self) -> String {
        "Told".to_owned()
    }

    fn place(&self) -> Place {
        Place::Notices
    }

    fn view(&self) -> Element<&'static str> {
        let alone = News {
            pressed: Some("pressed"),
            hovered: Some(Rc::new(
                |is_there| if is_there { "rests" } else { "goes on" },
            )),
            lift: self.bell.map(|toward| Lift {
                toward,
                told: "Alone".to_owned(),
                said: Rc::new(|how| match how {
                    Lifting::Off => "lifted",
                    Lifting::Taken => "taken",
                    Lifting::PutBack => "put back",
                }),
            }),
            ..News::of(1, "Alone", "dismissed")
        };
        let row = News::of(2, "In a stack", "dismissed");

        Element::Pile(Pile {
            lies: Lies::End,
            grows_from: GrowsFrom::Above,
            all: vec![
                Element::News(Box::new(alone)),
                Element::stacked(vec![Element::News(Box::new(row))]),
            ],
        })
    }

    fn update(&mut self, message: &'static str, _: &mut Desk<&'static str>) {
        self.said.push(message);
    }
}

fn told() -> Face<Told> {
    let mut face = face(Told::default());

    let extent = Extent {
        width: 624,
        height: 400,
        states: States {
            is_full_screen: true,
            ..States::default()
        },
        ..face.extent
    };

    face.fits(extent, None);
    face.settle(Instant::now());
    face
}

fn cards(face: &Face<Told>) -> Vec<Rect> {
    face.page
        .targets
        .iter()
        .filter(|target| matches!(target.deed, Deed::Card { .. }))
        .map(|target| target.rect)
        .collect()
}

#[test]
fn cards_stand_in_the_very_states_they_were_fitted_with_so_they_are_not_fitted_anew_for_ever() {
    let mut face = face(Told::default());

    let extent = Extent {
        width: 624,
        height: 400,
        ..face.extent
    };

    face.fits(extent, None);

    let stands_in = face.stands_in(extent.states);

    assert_eq!(stands_in, face.extent.states);
    assert_ne!(stands_in, extent.states);
}

fn dragged<A: App>(face: &mut Face<A>, (x, y): (f32, f32), aside: f32) {
    let button = PointerButton::Left;

    point(face, (x, y));
    face.point(Pointed::Pressed { button, at: 0 }, Instant::now());
    point(face, (x + aside, y));
    face.point(Pointed::Released { button }, Instant::now());
    face.settle(Instant::now());
}

#[test]
fn a_card_is_dismissed_once_it_is_dragged_past_a_third_of_its_width() {
    let mut face = told();

    let card = cards(&face)[0];
    let at = middle(card);

    dragged(&mut face, at, card.width / 4.0);

    assert!(face.app.said.iter().all(|&said| said != "dismissed"));
    assert!(face.app.said.iter().all(|&said| said != "pressed"));

    dragged(&mut face, at, -card.width / 2.0);

    assert!(face.app.said.contains(&"dismissed"));
}

fn pulled(face: &mut Face<Told>, (x, y): (f32, f32), (aside, down): (f32, f32)) {
    let button = PointerButton::Left;

    point(face, (x, y));
    face.point(Pointed::Pressed { button, at: 0 }, Instant::now());
    point(face, (x + aside, y + down));
    face.settle(Instant::now());
}

fn told_with_a_bell(toward: Edge) -> Face<Told> {
    let mut face = told();

    face.app.bell = Some(toward);
    face.say("shown", Instant::now());
    face.settle(Instant::now());
    face.app.said.clear();
    face.wishes();
    face
}

#[test]
fn a_card_dragged_toward_the_bell_is_carried_off_and_told_where_it_ends_up() {
    for (is_taken, ended) in [(true, "taken"), (false, "put back")] {
        let mut face = told_with_a_bell(Edge::Bottom);

        let card = cards(&face)[0];
        let (x, y) = middle(card);

        pulled(&mut face, (x, y), (10.0, card.height));

        assert!(
            face.wishes()
                .contains(&Wish::CarryACard("Alone".to_owned(), Edge::Bottom))
        );
        assert_eq!(face.lifted(), Some(vde_widgets::named(("news", 1_u64))));

        face.card_was_put_down(is_taken, Instant::now());
        face.card_was_put_down(is_taken, Instant::now());

        let said: Vec<&str> = face
            .app
            .said
            .iter()
            .copied()
            .filter(|&said| said != "rests" && said != "goes on")
            .collect();

        assert_eq!(said, ["lifted", ended]);
        assert_eq!(face.lifted(), None);
    }
}

#[test]
fn a_card_is_not_carried_off_away_from_the_bell_or_by_a_drag_aside() {
    let mut face = told_with_a_bell(Edge::Top);

    let card = cards(&face)[0];
    let at = middle(card);

    pulled(&mut face, at, (0.0, card.height));

    assert!(
        face.wishes()
            .iter()
            .all(|wish| !matches!(wish, Wish::CarryACard(..)))
    );

    face.point(
        Pointed::Released {
            button: PointerButton::Left,
        },
        Instant::now(),
    );

    let mut face = told_with_a_bell(Edge::Bottom);

    dragged(&mut face, at, -card.width / 2.0);

    assert!(face.app.said.contains(&"dismissed"));
    assert!(
        face.wishes()
            .iter()
            .all(|wish| !matches!(wish, Wish::CarryACard(..)))
    );
}

#[test]
fn an_upright_panel_takes_a_card_that_is_dragged_to_its_side_or_down() {
    for (toward, by) in [
        (Edge::Left, (-1.0, 0.0)),
        (Edge::Right, (1.0, 0.0)),
        (Edge::Left, (0.0, 1.0)),
        (Edge::Top, (0.0, -1.0)),
    ] {
        let mut face = told_with_a_bell(toward);

        let card = cards(&face)[0];
        let (aside, down): (f32, f32) = by;

        pulled(
            &mut face,
            middle(card),
            (aside * card.width, down * card.height),
        );

        assert!(
            face.wishes()
                .contains(&Wish::CarryACard("Alone".to_owned(), toward)),
            "{toward:?} {by:?}"
        );
    }
}

struct Listing {
    said: Vec<&'static str>,
}

impl App for Listing {
    type Message = &'static str;

    fn title(&self) -> String {
        "Listing".to_owned()
    }

    fn view(&self) -> Element<&'static str> {
        Element::button("Open", "opened").raises("list")
    }

    fn leaf(&self, _: &str) -> Option<Leaf<&'static str>> {
        let card = News {
            cut: Cut::Kept,
            ..News::of(1, "Kept", "cleared")
        };

        Some(Leaf {
            view: Element::column(vec![Element::News(Box::new(card))]),
            wide: 380.0,
            tallest: 300.0,
        })
    }

    fn update(&mut self, message: &'static str, _: &mut Desk<&'static str>) {
        self.said.push(message);
    }
}

#[test]
fn a_finger_that_goes_aside_over_a_card_of_a_popup_clears_it_and_one_that_goes_down_does_not() {
    for (to, is_cleared) in [((-260.0, 4.0), true), ((-4.0, 260.0), false)] {
        let mut face = face(Listing { said: Vec::new() });
        let mut touch = Touch::default();
        let button = face.page.targets[0].rect;

        dragged(&mut face, middle(button), 0.0);

        let (x, y) = middle(
            face.page
                .targets
                .iter()
                .find(|target| matches!(target.deed, Deed::Card { .. }))
                .unwrap()
                .rect,
        );

        let (x, y) = (f64::from(x), f64::from(y));
        let (aside, down): (f64, f64) = to;
        let now = Instant::now();
        let margins = face.extent.margins();
        let (left, top) = (f64::from(margins.left), f64::from(margins.top));

        let fingers = [
            Finger::Down { x, y, at: 0 },
            Finger::Moved {
                x: x + aside,
                y: y + down,
                across: aside,
                down,
            },
            Finger::Lifted,
        ];

        for finger in fingers {
            touch.feel(&mut face, finger, |x, y| (x + left, y + top), 1.0, now);
            face.settle(now);
        }

        assert_eq!(face.app.said.contains(&"cleared"), is_cleared, "{to:?}");
    }
}

#[test]
fn a_card_that_is_pressed_where_it_lies_does_what_it_is_for() {
    let mut face = told();

    let at = middle(cards(&face)[0]);

    dragged(&mut face, at, 0.0);

    assert!(face.app.said.contains(&"pressed"));
}

#[test]
fn the_pointer_resting_on_a_card_is_told_when_it_comes_and_when_it_goes() {
    let mut face = told();

    let (x, y) = middle(cards(&face)[0]);

    point(&mut face, (x, y));
    point(&mut face, (x + 4.0, y));

    assert_eq!(face.app.said, ["rests"]);

    point(&mut face, (1.0, y));

    assert_eq!(face.app.said, ["rests", "goes on"]);
}

#[test]
fn the_cards_of_an_opened_stack_lie_in_the_same_lane_as_the_others() {
    let face = told();

    let cards = cards(&face);

    assert_eq!(cards.len(), 2);
    assert_eq!(cards[0].x, cards[1].x);
    assert_eq!(cards[0].width, cards[1].width);
}

#[test]
fn the_pointer_is_taken_only_where_cards_lie() {
    let mut face = told();

    face.go_on(Instant::now());

    let taken = face.takes_input_at().map(<[vde_core::Rect]>::len);

    assert_eq!(taken, Some(2));
}

#[test]
fn a_search_tells_its_program_what_is_typed_and_closes_when_its_question_is_answered_with_no() {
    let (mut face, now) = (chooser(), Instant::now());

    for letter in "turn off".chars() {
        face.typed(
            &KeyEvent {
                text: letter.to_string(),
                ..KeyEvent::pressed(Key::Letter(letter), Modifiers::NONE)
            },
            now,
        );
    }

    assert_eq!(face.app.asked.first().map(String::as_str), Some("t"));
    assert_eq!(face.app.asked.last().map(String::as_str), Some("turn off"));
    assert!(matches!(face.over, Some(Over::Question(_))));

    face.typed(&KeyEvent::pressed(Key::Escape, Modifiers::NONE), now);

    assert!(face.app.taken.is_empty());
    assert!(face.desk.wishes().contains(&Wish::Close));
}

struct Narrow;

impl App for Narrow {
    type Message = u8;

    fn title(&self) -> String {
        "Narrow".to_owned()
    }

    fn size(&self) -> Size {
        Size {
            width: 340,
            height: 200,
        }
    }

    fn view(&self) -> Element<u8> {
        let field = Typing {
            key: "full name".to_owned(),
            text: String::new(),
            unless_typed: String::new(),
            icon: None,
            takes_the_keys: false,
            is_wide: false,
            selects: None,
            typed: Rc::new(|_| 0),
            entered: None,
        };

        Element::setting("Full name", "", Setting::Typed(field), None)
    }

    fn update(&mut self, _: u8, _: &mut Desk<u8>) {}
}

#[test]
fn a_row_with_a_field_keeps_its_name_where_there_is_little_room() {
    let mut face = face(Narrow);

    face.settle(Instant::now());

    assert!(
        face.shapes
            .iter()
            .any(|shape| matches!(shape, Shape::Text { text, .. } if text == "Full name"))
    );
}

struct Alike {
    opens: bool,
}

impl App for Alike {
    type Message = u8;

    fn title(&self) -> String {
        "Alike".to_owned()
    }

    fn view(&self) -> Element<u8> {
        let row = |name: &str, about: &str| {
            Element::setting(name, about, Setting::Said(Value::of("220 ms")), None)
        };
        let how_long = self.opens.then(|| row("How long", ""));

        Element::Rows(
            [Some(row("Opening", "Windows"))]
                .into_iter()
                .chain([how_long])
                .chain([
                    Some(row("Gliding", "Sizes")),
                    Some(row("How long", "")),
                    Some(row("Twice", "The same")),
                    Some(row("Twice", "The same")),
                ])
                .flatten()
                .collect(),
        )
    }

    fn update(&mut self, _: u8, _: &mut Desk<u8>) {}
}

#[test]
fn rows_with_the_same_name_are_known_apart_and_known_again() {
    let who_comes = |opens: bool| -> Vec<Entrance> {
        let mut face = face(Alike { opens });

        face.settle(Instant::now());
        face.shapes
            .iter()
            .filter_map(|shape| match shape {
                Shape::Moving(Moving::Enter(coming)) => Some(coming.who),
                _ => None,
            })
            .collect()
    };
    let all = who_comes(true);
    let without_the_first = who_comes(false);
    let apart = |all: &[Entrance]| all.iter().copied().collect::<HashSet<_>>().len();
    let (before, after) = (&all[..2], &all[5..]);

    assert_eq!((all.len(), apart(&all)), (7, 7));
    assert_eq!((without_the_first.len(), apart(&without_the_first)), (6, 6));
    assert!(without_the_first.starts_with(before) && without_the_first.ends_with(after));
}

struct Broad {
    is_shown_beside: bool,
}

impl App for Broad {
    type Message = u8;

    fn title(&self) -> String {
        "Broad".to_owned()
    }

    fn view(&self) -> Element<u8> {
        let buttons = (0..30)
            .map(|place| Element::button(format!("Button {place}"), place))
            .collect();
        let value = Element::setting("Where", "", Setting::Said(Value::of(LONG_PATH)), None);
        let below = (0..40).map(|place| Element::button(format!("Below {place}"), place));

        let first = if self.is_shown_beside {
            value
        } else {
            Element::sideways("strip", Element::row(buttons))
        };

        Element::scrolled(
            "page",
            Element::column(std::iter::once(first).chain(below).collect()),
        )
    }

    fn update(&mut self, _: u8, _: &mut Desk<u8>) {}
}

const LONG_PATH: &str = "/home/somebody/Projects/a-very-long-folder-name/and-another-one-inside-it/\
                         then-one-more-that-is-long-as-well/the-folder-of-the-pictures/\
                         of-the-summer-before-the-last-one/at-the-sea";

fn broad(is_shown_beside: bool) -> Face<Broad> {
    face(Broad { is_shown_beside })
}

fn sideways(face: &mut Face<Broad>) -> (f32, f32, Rect) {
    face.settle(Instant::now());

    let region = face
        .page
        .regions
        .iter()
        .find(|region| region.is_sideways)
        .unwrap();

    (region.scrolled, region.most, region.view)
}

fn down_the_page(face: &mut Face<Broad>) -> f32 {
    face.settle(Instant::now());
    face.page
        .regions
        .iter()
        .find(|region| !region.is_sideways)
        .unwrap()
        .scrolled
}

fn turn(face: &mut Face<Broad>, (across, down): (f64, f64), is_smooth: bool, now: Instant) {
    face.point(
        Pointed::Scrolled {
            across,
            down,
            is_smooth,
        },
        now,
    );
}

#[test]
fn what_is_wider_than_its_place_is_scrolled_sideways_by_wheel_touchpad_and_shift() {
    let now = Instant::now();
    let mut face = broad(false);

    let (at_first, most, view) = sideways(&mut face);

    assert_eq!(at_first, 0.0);
    assert!(most > 0.0);

    point(&mut face, middle(view));
    turn(&mut face, (1.0, 0.0), true, now);

    let (after_touchpad, ..) = sideways(&mut face);

    assert!(after_touchpad > 0.0);
    assert_eq!(down_the_page(&mut face), 0.0);

    turn(&mut face, (0.0, 1.0), true, now);

    assert_eq!(sideways(&mut face).0, after_touchpad);
    assert!(down_the_page(&mut face) > 0.0);

    face.regions.clear();
    face.is_stale = true;
    face.is_told_what_is_held(Modifiers::SHIFT, now);
    point(&mut face, middle(view));
    turn(&mut face, (0.0, 1.0), true, now);

    assert!(sideways(&mut face).0 > 0.0);
    assert_eq!(down_the_page(&mut face), 0.0);

    turn(&mut face, (0.0, 1000.0), true, now);

    assert_eq!(sideways(&mut face).0, most);
}

#[test]
fn a_picture_is_zoomed_bit_by_bit_around_the_pointer_and_follows_a_hand_at_once() {
    let mut face = face(Drawing::default());

    face.is_still = false;

    let start = Instant::now();
    let after = |steps: u64| start + Duration::from_millis(steps * 16);
    let easel = |face: &Face<Drawing>| face.page.easels[0].1.clone();
    let wheel = |is_smooth| Pointed::Scrolled {
        across: 0.0,
        down: -3.0,
        is_smooth,
    };
    let fitted = easel(&face);
    let at = (
        fitted.picture.x + fitted.picture.width * 0.25,
        fitted.picture.y + fitted.picture.height * 0.5,
    );
    let share = |easel: &crate::page::Easel| (at.0 - easel.picture.x) / easel.picture.width;

    point(&mut face, at);
    face.holds(Modifiers::CONTROL);
    face.point(wheel(false), start);
    face.point(wheel(false), start);

    let widths: Vec<f32> = (1..60)
        .map(|step| {
            face.go_on(after(step));
            face.settle(after(step));
            easel(&face).picture.width
        })
        .collect();

    let goal = fitted.picture.width * 1.25 * 1.25;
    let most = widths
        .windows(2)
        .map(|pair| pair[1] - pair[0])
        .fold(0.0, f32::max);

    assert!(widths.is_sorted());
    assert!(widths[0] > fitted.picture.width && widths[0] < goal);
    assert!(most < (goal - fitted.picture.width) * 0.4);
    assert!((widths[58] - goal).abs() <= 1.0);
    assert!(!face.is_nearing());

    let whole = easel(&face);

    face.point(wheel(false), after(60));

    for step in 61..120 {
        face.go_on(after(step));
        face.settle(after(step));

        assert!((share(&easel(&face)) - share(&whole)).abs() < 0.01);
    }

    face.point(wheel(false), after(120));
    face.point(wheel(true), after(121));

    assert!(!face.is_nearing());
}

#[test]
fn a_notch_of_a_wheel_glides_sideways_and_a_flick_of_the_fingers_coasts() {
    let start = Instant::now();
    let mut face = broad(false);

    face.is_still = false;

    let (_, most, view) = sideways(&mut face);

    point(&mut face, middle(view));
    turn(&mut face, (1.0, 0.0), false, start);

    let first = sideways(&mut face).0;

    for step in 1..40 {
        face.glide_on(start + Duration::from_millis(step * 16));
    }

    let glided = sideways(&mut face).0;

    assert!(
        first > 0.0 && glided > first && glided < most,
        "{first} {glided}"
    );

    for step in 0..4 {
        let now = start + Duration::from_secs(1) + Duration::from_millis(step * 10);

        turn(&mut face, (1.0, 0.0), true, now);
    }

    let by_hand = sideways(&mut face).0;

    face.point(Pointed::Lifted, start + Duration::from_millis(1031));
    face.coast(start + Duration::from_millis(1047));

    assert!(sideways(&mut face).0 > by_hand);
}

#[test]
fn a_page_that_coasts_stops_as_fingers_rest_on_the_touchpad() {
    let start = Instant::now();
    let mut face = broad(false);

    face.is_still = false;

    let (_, _, view) = sideways(&mut face);

    point(&mut face, middle(view));

    for step in 0..4 {
        turn(
            &mut face,
            (1.0, 0.0),
            true,
            start + Duration::from_millis(step * 10),
        );
    }

    face.point(Pointed::Lifted, start + Duration::from_millis(31));
    face.coast(start + Duration::from_millis(47));

    let coasted = sideways(&mut face).0;

    turn(
        &mut face,
        (0.0, 0.0),
        true,
        start + Duration::from_millis(60),
    );
    face.coast(start + Duration::from_millis(76));

    assert!(coasted > 0.0);
    assert_eq!(sideways(&mut face).0, coasted);
}

#[test]
fn the_bar_below_what_is_scrolled_sideways_is_dragged() {
    let mut face = broad(false);

    let (_, most, view) = sideways(&mut face);

    let bar = face
        .page
        .regions
        .iter()
        .find_map(|region| region.bar.filter(|_| region.is_sideways))
        .unwrap();

    assert!(bar.lane.y >= view.bottom() - 0.5 && bar.thumb.width < view.width);

    point(&mut face, middle(bar.thumb));
    face.point(
        Pointed::Pressed {
            button: PointerButton::Left,
            at: 0,
        },
        Instant::now(),
    );
    point(&mut face, (view.right() + 500.0, view.bottom() + 100.0));

    assert_eq!(sideways(&mut face).0, most);

    face.point(
        Pointed::Released {
            button: PointerButton::Left,
        },
        Instant::now(),
    );
    point(&mut face, middle(view));

    assert_eq!(sideways(&mut face).0, most);
}

#[test]
fn what_is_scrolled_sideways_keeps_its_order_and_its_bar_where_all_else_is_turned() {
    let mut face = broad(false);

    let (_, _, view) = sideways(&mut face);

    let bar = face
        .page
        .regions
        .iter()
        .find_map(|region| region.bar.filter(|_| region.is_sideways))
        .unwrap();
    let mut mirror = Mirror::for_window(true, face.extent.window().width);

    mirror.shapes(&face.shapes, &face.measure);

    let turned = mirror.rect(view);

    let window = f64::from(face.extent.window().width);

    for x in [turned.x + 3.0, turned.right() - 3.0] {
        for y in [middle(view).1, middle(bar.lane).1] {
            let seen = mirror.x_in(f64::from(x), f64::from(y), window, 1.0) as f32;

            assert_eq!(seen - view.x, x - turned.x, "{x} {y}");
        }
    }
}

#[test]
fn the_keys_bring_what_lies_off_to_the_side_into_view() {
    let mut face = broad(false);

    for _ in 0..30 {
        press(&mut face, Key::Tab, Modifiers::NONE);
    }

    let (scrolled, most, view) = sideways(&mut face);
    let last = face.page.of(face.focused.unwrap()).unwrap().rect;

    assert_eq!(scrolled, most);
    assert!(last.x >= view.x && last.right() <= view.right() + 0.5);

    for _ in 0..29 {
        press(&mut face, Key::Tab, Modifiers::SHIFT);
    }

    assert_eq!(sideways(&mut face).0, 0.0);
}

#[test]
fn a_value_too_long_for_its_row_is_cut_until_it_is_scrolled_sideways() {
    let mut face = broad(true);

    let (_, most, view) = sideways(&mut face);

    let written = |face: &Face<Broad>| {
        face.shapes
            .iter()
            .find_map(|shape| match shape {
                Shape::Text { x, text, .. } if text.starts_with("/home") => {
                    Some((*x, text.clone()))
                }

                _ => None,
            })
            .unwrap()
    };
    let (_, cut) = written(&face);

    assert!(most > 0.0);
    assert!(cut.contains('…') && cut.ends_with("at-the-sea"));

    point(&mut face, middle(view));
    turn(&mut face, (2.0, 0.0), true, Instant::now());

    let (scrolled, ..) = sideways(&mut face);
    let (x, whole) = written(&face);

    assert_eq!(whole, LONG_PATH);
    assert_eq!(x, (view.x - scrolled.round()).round());
}

#[derive(Default)]
struct Porch {
    tabs: Option<Tabs>,
    opened: Vec<&'static str>,
    ended: Vec<bool>,
}

impl App for Porch {
    type Message = &'static str;

    fn title(&self) -> String {
        "Porch".to_owned()
    }

    fn view(&self) -> Element<&'static str> {
        let folder = |name: &'static str| {
            Element::button(name, "pressed")
                .takes(|_| "dropped")
                .keeps(|_| "kept")
                .opens_when_held(name)
        };

        Element::column(vec![
            folder("a"),
            folder("b"),
            Element::button("file", "pressed").takes(|_| "dropped"),
        ])
    }

    fn update(&mut self, message: &'static str, _: &mut Desk<&'static str>) {
        self.opened.push(message);
    }

    fn tabs(&self) -> Option<&Tabs> {
        self.tabs.as_ref()
    }

    fn tab_asked(&mut self, asked: TabAsked, _: &mut Desk<&'static str>) {
        if let (Some(tabs), TabAsked::Focus(tab)) = (&mut self.tabs, asked) {
            tabs.focus(tab);
        }
    }

    fn carrying_ends(&mut self, is_dropped: bool, _: &mut Desk<&'static str>) {
        self.ended.push(is_dropped);
    }
}

fn porch(tabs: Option<Tabs>) -> (Face<Porch>, Instant, Vec<(f64, f64)>) {
    let now = Instant::now();
    let mut face = Face::new(
        Porch {
            tabs,
            ..Porch::default()
        },
        &Settings::default(),
        Desk::default(),
        Measure::like(1.0, 8.0, 17.0),
    );

    face.settle(now);

    let margins = face.extent.margins();
    let rows = face
        .page
        .targets
        .iter()
        .filter(|target| target.takes.is_some())
        .map(|target| middle_of(target.rect, margins))
        .collect();

    (face, now, rows)
}

#[test]
fn a_link_that_names_no_file_is_kept_only_where_something_keeps_it() {
    let (mut face, now, rows) = porch(None);
    let let_go_over = |face: &mut Face<Porch>, (x, y): (f64, f64)| {
        face.is_given(Some(Gift {
            address: Some("https://example.org/".to_owned()),
            ..Gift::default()
        }));
        face.dropped(
            Arrived {
                from: Source::Dropped {
                    x: x as i32,
                    y: y as i32,
                },
                text: "https://example.org/".to_owned(),
                files: Vec::new(),
                are_cut: false,
            },
            now,
        );
    };

    face.is_brought_files(false);

    assert!(!face.hangs(Some(rows[0]), now));

    face.is_brought_something_to_keep(true);

    assert!(face.hangs(Some(rows[0]), now));
    assert!(!face.hangs(Some(rows[2]), now));

    let_go_over(&mut face, rows[2]);

    assert!(face.app.opened.is_empty());

    let_go_over(&mut face, rows[0]);

    assert_eq!(face.app.opened, ["kept"]);
}

#[test]
fn a_folder_that_something_is_held_over_opens_after_a_moment_and_only_once() {
    let (mut face, now, rows) = porch(None);
    let after = |millis| now + Duration::from_millis(millis);

    assert!(face.hangs(Some(rows[0]), now));

    face.go_on(after(600));
    face.hangs(Some((rows[0].0 + 4.0, rows[0].1)), after(600));

    assert!(face.app.opened.is_empty());
    assert_eq!(face.held_due(), Some(after(700)));

    face.go_on(after(700));

    assert_eq!(face.app.opened, ["a"]);
    assert_eq!(face.held_due(), None);

    face.go_on(after(3000));
    face.hangs(Some(rows[0]), after(3000));
    face.go_on(after(9000));

    assert_eq!(face.app.opened, ["a"]);
}

#[test]
fn moving_on_begins_the_wait_again_and_a_file_never_opens() {
    let (mut face, now, rows) = porch(None);
    let after = |millis| now + Duration::from_millis(millis);

    face.hangs(Some(rows[0]), now);
    face.hangs(Some(rows[1]), after(500));
    face.go_on(after(900));

    assert!(face.app.opened.is_empty());

    face.go_on(after(1200));

    assert_eq!(face.app.opened, ["b"]);

    face.hangs(Some(rows[2]), after(2000));

    assert_eq!(face.held_due(), None);

    face.hangs(Some(rows[0]), after(3000));
    face.hangs(None, after(3100));
    face.carrying_ends(false, after(3100));
    face.go_on(after(9000));

    assert_eq!(face.app.opened, ["b"]);
    assert_eq!(face.app.ended, [false]);
}

#[test]
fn a_tab_is_turned_to_once_held_over_and_back_again_when_the_drag_is_given_up() {
    let mut tabs = Tabs::with_one("first".to_owned());

    let first = tabs.focused().id;
    let second = tabs.open_beside_the_focused(Tab::of(Pane::new("second".to_owned())));

    tabs.focus(first);

    for is_dropped in [false, true] {
        let (mut face, now, _) = porch(Some(tabs.clone()));
        let after = |millis| now + Duration::from_millis(millis);
        let margins = face.extent.margins();
        let strip = face.chrome.as_ref().unwrap().tab_rect(second).unwrap();

        let over = middle_of(strip, margins);
        let focused = |face: &Face<Porch>| face.app.tabs.as_ref().unwrap().focused().id;

        assert!(!face.hangs(Some(over), now));
        assert_eq!(focused(&face), first);

        face.go_on(after(700));

        assert_eq!(focused(&face), second);

        face.hangs(None, after(800));
        face.carrying_ends(is_dropped, after(800));

        assert_eq!(focused(&face), if is_dropped { second } else { first });
        assert_eq!(face.app.ended, [is_dropped]);
    }
}

struct Larder {
    size: (f32, f32),
}

impl App for Larder {
    type Message = Option<(f32, f32)>;

    fn title(&self) -> String {
        "Larder".to_owned()
    }

    fn place(&self) -> Place {
        Place::Panel {
            edge: Edge::Bottom,
            thickness: 48,
            bearing: Bearing::default(),
            yields: false,
        }
    }

    fn view(&self) -> Element<Self::Message> {
        Element::button("Leaf", None).raises("leaf")
    }

    fn leaf(&self, name: &str) -> Option<Leaf<Self::Message>> {
        (name == "leaf").then(|| Leaf {
            view: Element::scrolled(
                "all",
                Element::column((0..90).map(|at| Element::text(format!("{at}"))).collect()),
            ),
            wide: self.size.0,
            tallest: self.size.1,
        })
    }

    fn stretches(&self, leaf: &str) -> Option<Stretches<Self::Message>> {
        (leaf == "leaf").then(|| Stretches {
            least: 200.0,
            most: 900.0,
            told: Rc::new(|size| size),
        })
    }

    fn update(&mut self, size: Self::Message, _: &mut Desk<Self::Message>) {
        self.size = size.unwrap_or((400.0, 300.0));
    }
}

fn larder_raised() -> (Face<Larder>, Instant) {
    let now = Instant::now();
    let mut face = Face::new(
        Larder {
            size: (400.0, 300.0),
        },
        &Settings::default(),
        Desk::default(),
        Measure::like(1.0, 8.0, 17.0),
    );

    face.raises_menus = true;
    face.settle(now);
    face.desk.raise("leaf");
    face.raise_what_is_wished();
    face.settle(now);
    put_the_leaf(&mut face, now);
    (face, now)
}

fn put_the_leaf(face: &mut Face<Larder>, now: Instant) {
    const LEFT_EDGE: f32 = 250.0;
    const PUSHED_BY: f32 = 14.0;

    let rise = face.to_raise().unwrap();
    let (beside, _) = rise.beside.unwrap();

    let left = beside.x + beside.width / 2.0 - rise.card.width / 2.0;
    let is_pushed = rise.card.height > 800.0;
    let pushed = if is_pushed { PUSHED_BY } else { 0.0 };

    face.is_put(Rect::new(
        left.max(LEFT_EDGE),
        beside.y - rise.card.height + pushed,
        rise.card.width,
        rise.card.height,
    ));
    face.settle(now);
}

fn press_and_pull(
    face: &mut Face<Larder>,
    from: (f32, f32),
    by: (f32, f32),
    now: Instant,
) -> PointerShape {
    let margins = face.extent.margins();
    let at = |x: f32, y: f32| Pointed::Moved {
        x: f64::from(x) + f64::from(margins.left),
        y: f64::from(y) + f64::from(margins.top),
    };
    let button = PointerButton::Left;

    face.point(at(from.0, from.1), now);

    let shape = face.shape();

    face.point(Pointed::Pressed { button, at: 0 }, now);
    put_the_leaf(face, now);
    face.is_seen_where_it_was_put();
    face.point(at(from.0 + by.0, from.1 + by.1), now);
    face.settle(now);
    shape
}

fn card_of(face: &Face<Larder>) -> Rect {
    face.risen
        .iter()
        .find_map(|shape| match shape {
            Shape::Fill { rect, .. } | Shape::Moving(Moving::Card { rect, .. }) => Some(*rect),
            _ => None,
        })
        .unwrap()
}

fn let_go(face: &mut Face<Larder>, now: Instant) {
    face.point(
        Pointed::Released {
            button: PointerButton::Left,
        },
        now,
    );
    face.settle(now);
}

#[test]
fn a_leaf_is_stretched_by_its_corner_and_stays_on_the_panel() {
    let (mut face, now) = larder_raised();
    let put = face.put.unwrap();

    assert_eq!((put.x, put.width, put.height), (250.0, 400.0, 300.0));

    let shape = press_and_pull(
        &mut face,
        (put.right() + 3.0, put.y - 3.0),
        (50.0, -70.0),
        now,
    );

    assert_eq!(
        shape,
        PointerShape::Resize(Sides {
            right: true,
            top: true,
            ..Sides::default()
        })
    );
    assert_eq!(face.app.size, (400.0, 300.0));

    let shown = card_of(&face);
    let whole = face.put.unwrap();

    assert_eq!(shown, Rect::new(250.0, put.bottom() - 370.0, 450.0, 370.0));
    assert_eq!((whole.width, whole.height), (900.0, 900.0));

    let_go(&mut face, now);

    assert_eq!(face.app.size, (450.0, 370.0));

    put_the_leaf(&mut face, now);

    assert_eq!(card_of(&face), shown);
}

#[test]
fn a_leaf_is_not_pulled_by_the_side_that_lies_on_the_panel_or_the_edge_of_the_screen() {
    let (mut face, now) = larder_raised();
    let put = face.put.unwrap();

    for at in [
        (put.x + 1.0, put.y + 100.0),
        (put.x + 100.0, put.bottom() - 1.0),
    ] {
        press_and_pull(&mut face, at, (40.0, 40.0), now);
        let_go(&mut face, now);

        assert_eq!(face.app.size, (400.0, 300.0));
    }
}

#[test]
fn a_leaf_is_as_it_was_at_first_after_two_clicks_on_its_side() {
    let (mut face, now) = larder_raised();
    let put = face.put.unwrap();
    let corner = (put.right() - 2.0, put.y + 2.0);

    press_and_pull(&mut face, corner, (60.0, -10.0), now);
    let_go(&mut face, now);
    put_the_leaf(&mut face, now);

    let later = now + Duration::from_secs(5);
    let put = face.put.unwrap();
    let corner = (put.right() - 2.0, put.y + 2.0);

    assert_eq!(face.app.size, (460.0, 310.0));

    press_and_pull(&mut face, corner, (0.0, 0.0), later);
    let_go(&mut face, later);
    put_the_leaf(&mut face, later);
    press_and_pull(&mut face, corner, (0.0, 0.0), later);
    let_go(&mut face, later);

    assert_eq!(face.app.size, (400.0, 300.0));
}

struct Cupboard {
    tallest: f32,
    sought: String,
    said: Vec<u8>,
    is_open: bool,
    was_taken_away: bool,
}

impl App for Cupboard {
    type Message = u8;

    fn title(&self) -> String {
        "Cupboard".to_owned()
    }

    fn view(&self) -> Element<u8> {
        Element::text("A room")
    }

    fn leaf(&self, _: &str) -> Option<Leaf<u8>> {
        let menu = || {
            vec![
                [1, 2]
                    .map(|means| Entry {
                        means,
                        icon: Icon::Open,
                        text: format!("Shelf {means}"),
                        about: String::new(),
                        chords: Vec::new(),
                        marked: None,
                    })
                    .to_vec(),
            ]
        };

        Some(Leaf {
            view: Element::column(vec![
                Element::Item(Item {
                    icon: None,
                    picture: None,
                    text: "A cup".to_owned(),
                    about: String::new(),
                    tone: Tone::Plain,
                    is_chosen: false,
                    means: Some(9),
                    menu: Some(Rc::new(menu)),
                }),
                Element::Typing(Typing {
                    key: "sought".to_owned(),
                    text: self.sought.clone(),
                    unless_typed: String::new(),
                    icon: None,
                    takes_the_keys: true,
                    is_wide: true,
                    selects: None,
                    typed: Rc::new(|text| text.len() as u8 + 100),
                    entered: None,
                }),
                Element::button("Bare", 8),
                Element::gap(self.tallest),
            ]),
            wide: 300.0,
            tallest: self.tallest,
        })
    }

    fn stepped(&self, stepping: Stepping, _: Option<&str>) -> Option<u8> {
        Some(match stepping {
            Stepping::Back => 91,
            Stepping::Forward => 92,
        })
    }

    fn leaf_turned(&mut self, _: &str, is_open: bool, desk: &mut Desk<u8>) {
        self.is_open = is_open;
        self.was_taken_away = desk.is_taken_away();
    }

    fn update(&mut self, message: u8, desk: &mut Desk<u8>) {
        self.said.push(message);

        if message == 0 {
            desk.raise("cupboard");
        }
    }
}

fn cupboard_with_a_menu_open(tallest: f32) -> (Face<Cupboard>, Instant) {
    let now = Instant::now();
    let mut face = Face::new(
        Cupboard {
            tallest,
            sought: String::new(),
            said: Vec::new(),
            is_open: false,
            was_taken_away: false,
        },
        &Settings::default(),
        Desk::default(),
        Measure::like(1.0, 8.0, 17.0),
    );

    face.raises_menus = true;
    face.say(0, now);
    face.settle(now);
    face.is_put(face.to_raise().unwrap().card);
    face.settle(now);

    let cup = face
        .page
        .targets
        .iter()
        .find(|target| target.menu.is_some())
        .unwrap()
        .rect;

    face.pointed = Some((cup.x + 20.0, cup.y + 5.0));
    face.press(PointerButton::Right, 0, now);
    face.settle(now);
    (face, now)
}

fn strike(face: &mut Face<Cupboard>, key: Key, now: Instant) {
    face.typed(&KeyEvent::pressed(key, Modifiers::NONE), now);
    face.settle(now);
}

#[test]
fn a_menu_within_a_leaf_lies_on_it_and_leaves_it_open() {
    let (mut face, now) = cupboard_with_a_menu_open(400.0);
    let leaf = face.to_raise().unwrap();

    assert!(face.has_a_menu_on_the_leaf());

    strike(&mut face, Key::Down, now);
    strike(&mut face, Key::Down, now);
    strike(&mut face, Key::Enter, now);

    assert_eq!(face.app.said, [0, 2]);
    assert!(face.app.is_open);
    assert!(!face.has_a_menu_on_the_leaf());
    assert_eq!(face.to_raise(), Some(leaf));
}

#[test]
fn a_menu_within_a_leaf_never_moves_the_page_it_lies_on() {
    let (face, _) = cupboard_with_a_menu_open(400.0);
    let mut movers: Vec<Entrance> = face
        .risen
        .iter()
        .filter_map(|shape| match shape {
            Shape::Moving(Moving::Enter(coming)) => Some(coming.who),
            _ => None,
        })
        .collect();

    let count = movers.len();

    movers.sort_unstable_by_key(|who| format!("{who:?}"));
    movers.dedup();

    assert!(movers.contains(&Entrance::Menu));
    assert_eq!(movers.len(), count, "{movers:?}");
}

#[test]
fn the_side_buttons_close_what_is_raised_and_then_go_back_and_forward() {
    let (mut face, now) = cupboard_with_a_menu_open(400.0);

    face.press(PointerButton::Back, 0, now);
    face.settle(now);

    assert!(!face.has_a_menu_on_the_leaf());
    assert_eq!(face.app.said, [0]);

    face.close_what_is_raised(now);
    face.settle(now);
    point(&mut face, (40.0, 60.0));

    face.press(PointerButton::Back, 0, now);
    face.press(PointerButton::Forward, 0, now);

    assert_eq!(face.app.said, [0, 91, 92]);
}

#[test]
fn a_program_knows_a_leaf_that_was_taken_away_from_one_the_person_closed() {
    for is_taken_away in [false, true] {
        let (mut face, now) = cupboard_with_a_menu_open(400.0);

        if is_taken_away {
            face.has_what_is_raised_taken_away(now);
        } else {
            face.close_what_is_raised(now);
        }

        assert!(!face.app.is_open);
        assert_eq!(face.app.was_taken_away, is_taken_away);
        assert!(!face.desk.is_taken_away());
    }
}

#[test]
fn escape_closes_the_menu_and_then_the_leaf_below_it() {
    let (mut face, now) = cupboard_with_a_menu_open(400.0);

    strike(&mut face, Key::Escape, now);

    assert!(!face.has_a_menu_on_the_leaf());
    assert!(face.app.is_open);

    strike(&mut face, Key::Escape, now);

    assert!(!face.app.is_open);
}

#[test]
fn letters_go_to_the_search_of_a_leaf_again_after_something_else_was_pressed_in_it() {
    let (mut face, now) = cupboard_with_a_menu_open(400.0);

    strike(&mut face, Key::Escape, now);
    face.typed(
        &KeyEvent {
            text: "x".to_owned(),
            ..KeyEvent::pressed(Key::Letter('x'), Modifiers::NONE)
        },
        now,
    );

    assert_eq!(face.app.said, [0, 101]);
}

#[test]
fn a_press_beside_the_menu_closes_it_and_one_beside_the_leaf_closes_both() {
    let (mut face, now) = cupboard_with_a_menu_open(400.0);
    let put = face.put.unwrap();

    face.pointed = Some((put.right() - 5.0, put.bottom() - 5.0));
    face.press(PointerButton::Left, 0, now);

    assert!(!face.has_a_menu_on_the_leaf());
    assert!(face.app.is_open);

    let (mut face, now) = cupboard_with_a_menu_open(400.0);

    face.pointed = Some((put.right() + 50.0, put.y));
    face.press(PointerButton::Left, 0, now);

    assert!(!face.app.is_open);
}

#[test]
fn a_right_click_on_what_has_no_menu_leaves_the_leaf_open() {
    let (mut face, now) = cupboard_with_a_menu_open(400.0);

    strike(&mut face, Key::Escape, now);

    let bare = face
        .page
        .targets
        .iter()
        .find(|target| matches!(target.deed, Deed::Say(8)))
        .unwrap()
        .rect;

    face.pointed = Some((bare.x + 5.0, bare.y + 5.0));
    face.press(PointerButton::Right, 0, now);
    face.settle(now);

    assert!(face.app.is_open);
    assert!(!face.has_a_menu_on_the_leaf());
}

#[test]
fn a_menu_that_is_larger_than_the_leaf_takes_its_place() {
    let (face, _) = cupboard_with_a_menu_open(50.0);

    assert!(!face.app.is_open);
    assert!(matches!(face.over, Some(Over::Menu(_))));
}

fn sized<A: App>(mut face: Face<A>, width: u32, height: u32) -> Face<A> {
    let extent = Extent {
        width,
        height,
        states: States {
            is_full_screen: true,
            ..States::default()
        },
        ..face.extent
    };

    face.fits(extent, None);
    face.settle(Instant::now());
    face
}

#[derive(Default)]
struct Times {
    notched: Vec<i32>,
    is_opened: bool,
}

impl App for Times {
    type Message = i32;

    fn title(&self) -> String {
        "Times".to_owned()
    }

    fn view(&self) -> Element<i32> {
        let stepper = Stepper {
            name: "Light from".to_owned(),
            text: "07:00".to_owned(),
            leaf: "time",
            wheeled: Rc::new(|notches| notches),
        };

        Element::column(vec![
            Element::setting("", "", Setting::Stepped(stepper), None),
            Element::button("Elsewhere", 100),
        ])
    }

    fn leaf(&self, name: &str) -> Option<Leaf<i32>> {
        (name == "time").then(|| Leaf {
            view: Element::text("Times of day"),
            wide: 200.0,
            tallest: 100.0,
        })
    }

    fn leaf_turned(&mut self, _: &'static str, is_open: bool, _: &mut Desk<i32>) {
        self.is_opened = is_open;
    }

    fn update(&mut self, notches: i32, _: &mut Desk<i32>) {
        self.notched.push(notches);
    }
}

fn parts_of_the_stepper(face: &Face<Times>) -> [Rect; 3] {
    let lies = |wanted: fn(&Deed<i32>) -> bool| {
        face.page
            .targets
            .iter()
            .find(|target| wanted(&target.deed))
            .unwrap()
            .rect
    };

    [
        lies(|deed| matches!(deed, Deed::Repeat(1))),
        lies(|deed| matches!(deed, Deed::Spin { .. })),
        lies(|deed| matches!(deed, Deed::Repeat(-1))),
    ]
}

#[test]
fn a_sign_of_a_stepper_steps_when_it_is_pressed_and_again_and_again_while_it_is_held() {
    let mut face = face(Times::default());

    let [_, _, later] = parts_of_the_stepper(&face);
    let now = Instant::now();
    let after = |millis| now + Duration::from_millis(millis);
    let button = PointerButton::Left;

    point(&mut face, middle(later));
    face.point(Pointed::Pressed { button, at: 0 }, now);

    assert_eq!(face.app.notched, [-1]);

    face.go_on(after(399));

    assert_eq!(face.app.notched, [-1]);

    face.go_on(after(400));
    face.go_on(after(500));

    assert_eq!(face.app.notched, [-1; 3]);

    point(&mut face, (later.right() + 200.0, later.y));
    face.go_on(after(600));

    assert_eq!(face.app.notched, [-1; 3]);

    point(&mut face, middle(later));
    face.go_on(after(700));
    face.point(Pointed::Released { button }, after(750));
    face.go_on(after(2000));

    assert_eq!(face.app.notched, [-1; 4]);
}

#[test]
fn a_time_is_one_stop_that_the_arrows_and_the_wheel_step_and_that_opens_its_leaf() {
    let mut face = face(Times::default());

    let [earlier, value, later] = parts_of_the_stepper(&face);

    assert!(earlier.right() <= value.x && value.right() <= later.x);

    press(&mut face, Key::Tab, Modifiers::NONE);
    press(&mut face, Key::Up, Modifiers::NONE);
    press(&mut face, Key::Down, Modifiers::NONE);

    assert_eq!(face.app.notched, [-1, 1]);
    assert!(!face.app.is_opened);

    point(&mut face, middle(value));
    face.point(
        Pointed::Scrolled {
            across: 0.0,
            down: -LINES_A_NOTCH,
            is_smooth: false,
        },
        Instant::now(),
    );

    assert_eq!(face.app.notched, [-1, 1, -1]);

    press(&mut face, Key::Enter, Modifiers::NONE);

    assert!(face.app.is_opened);

    press(&mut face, Key::Escape, Modifiers::NONE);

    assert!(!face.app.is_opened);

    press(&mut face, Key::Tab, Modifiers::NONE);
    press(&mut face, Key::Enter, Modifiers::NONE);

    assert_eq!(face.app.notched.last(), Some(&100));
}

#[derive(Default)]
struct Pictured {
    said: Vec<u8>,
    lit: usize,
    is_wordy: bool,
}

impl App for Pictured {
    type Message = u8;

    fn title(&self) -> String {
        "Pictured".to_owned()
    }

    fn view(&self) -> Element<u8> {
        let card = |place: u8| Footed {
            picture: Rc::new(|_, _| {}),
            tall: 100.0,
            icon: Icon::Sun,
            name: format!("Card {place}"),
            is_lit: usize::from(place) == self.lit,
            chip: None,
            word: self.is_wordy.then(|| format!("Always {place}")),
            means: place,
            foot: None,
        };

        Element::Footed(vec![card(0), card(1)])
    }

    fn update(&mut self, place: u8, _: &mut Desk<u8>) {
        self.said.push(place);
        self.lit = usize::from(place);
    }
}

fn pictures_of(face: &Face<Pictured>) -> Vec<Rect> {
    face.page
        .targets
        .iter()
        .filter(|target| matches!(target.deed, Deed::Say(_)) && !target.is_passed_by_keys)
        .map(|target| target.rect)
        .collect()
}

#[test]
fn picture_cards_stand_side_by_side_and_one_above_the_other_where_there_is_little_room() {
    let wide = sized(face(Pictured::default()), 700, 600);
    let narrow = sized(face(Pictured::default()), 500, 600);

    let [first, second] = pictures_of(&wide)[..] else {
        panic!("two pictures");
    };
    let [above, below] = pictures_of(&narrow)[..] else {
        panic!("two pictures");
    };

    assert_eq!(first.y, second.y);
    assert!(second.x >= first.right() + 10.0);
    assert_eq!(above.x, below.x);
    assert!(below.y > above.bottom());
}

#[test]
fn a_picture_is_chosen_by_a_press_on_it_and_by_the_arrows_and_the_foot_is_no_part_of_it() {
    let mut face = sized(face(Pictured::default()), 700, 600);

    let [first, second] = pictures_of(&face)[..] else {
        panic!("two pictures");
    };
    let button = PointerButton::Left;
    let press_at = |face: &mut Face<Pictured>, at| {
        point(face, at);
        face.point(Pointed::Pressed { button, at: 0 }, Instant::now());
        face.point(Pointed::Released { button }, Instant::now());
        face.settle(Instant::now());
    };

    press_at(&mut face, middle(second));
    press_at(
        &mut face,
        (first.x + first.width / 2.0, first.bottom() + 10.0),
    );

    assert_eq!(face.app.said, [1]);

    press(&mut face, Key::Tab, Modifiers::NONE);
    press(&mut face, Key::Enter, Modifiers::NONE);
    press(&mut face, Key::Right, Modifiers::NONE);
    press(&mut face, Key::Letter(' '), Modifiers::NONE);
    press(&mut face, Key::Left, Modifiers::NONE);
    press(&mut face, Key::Enter, Modifiers::NONE);

    assert_eq!(face.app.said, [1, 0, 1, 0]);
}

#[test]
fn what_a_press_on_a_picture_would_do_is_said_over_it_while_it_is_pointed_at() {
    let mut face = sized(
        face(Pictured {
            is_wordy: true,
            ..Pictured::default()
        }),
        700,
        600,
    );

    let [first, _] = pictures_of(&face)[..] else {
        panic!("two pictures");
    };
    let is_told = |face: &mut Face<Pictured>| {
        face.settle(Instant::now());
        face.shapes
            .iter()
            .any(|shape| matches!(shape, Shape::Text { text, .. } if text == "Always 0"))
    };

    assert!(!is_told(&mut face));

    point(&mut face, middle(first));

    assert!(is_told(&mut face));
}

struct Tiled(usize);

impl App for Tiled {
    type Message = u8;

    fn title(&self) -> String {
        "Tiled".to_owned()
    }

    fn view(&self) -> Element<u8> {
        let all = (0..self.0).map(|place| Element::button("tile", place as u8));

        Element::Wrapped(6, 100.0, all.collect())
    }

    fn update(&mut self, _: u8, _: &mut Desk<u8>) {}
}

#[test]
fn tiles_go_on_in_a_line_below_once_they_would_get_too_narrow() {
    let lines = |width| {
        let face = sized(face(Tiled(5)), width, 600);
        let top = face.page.targets[0].rect.y;

        let in_the_first = face
            .page
            .targets
            .iter()
            .filter(|target| target.rect.y == top)
            .count();

        (in_the_first, face.page.targets[4].rect.y > top)
    };

    assert_eq!(lines(800), (5, false));
    assert_eq!(lines(360), (3, true));
    assert_eq!(lines(150), (1, true));
}

struct Copying {
    is_there: bool,
}

impl App for Copying {
    type Message = ();

    fn title(&self) -> String {
        "Copying".to_owned()
    }

    fn view(&self) -> Element<()> {
        Element::column(
            self.is_there
                .then(|| Element::bar_button(Icon::Copy, Some(())))
                .into_iter()
                .collect(),
        )
    }

    fn update(&mut self, (): (), _desk: &mut Desk<()>) {
        self.is_there = !self.is_there;
    }
}

#[test]
fn a_button_that_copies_goes_at_once_with_what_it_lies_on() {
    let now = Instant::now();
    let stand = Stand {
        size: (800, 600),
        scale: 1.0,
    };
    let mut face = face(Copying { is_there: true });
    let mut mover = Mover::default();

    let mut is_seen_at = |face: &Face<Copying>, now: Instant| {
        let moment = Moment {
            now,
            is_still: false,
            stand,
        };

        mover.begin(&Tiles::NONE, moment);
        mover.place(face.shapes.iter(), moment);
        mover.placed().iter().any(|shape| {
            matches!(
                shape,
                Shape::Icon {
                    icon: Icon::Copy,
                    ..
                }
            )
        })
    };

    assert!(is_seen_at(&face, now));

    face.app.is_there = false;
    face.view = face.app.view();
    face.is_stale = true;
    face.settle(now);

    assert!(!is_seen_at(&face, now + Duration::from_millis(16)));
}

#[test]
fn a_book_of_settings_is_told_with_its_whole_page_and_is_worked_by_what_is_told() {
    let mut face = face(Sample {
        is_a_book: true,
        ..Sample::default()
    });

    let all = found(&mut face, |_| true);
    let named = |role: Role, name: &str| {
        all.iter()
            .find(|node| node.role == role && node.name == name)
            .unwrap_or_else(|| panic!("no {role:?} called {name:?} in {all:#?}"))
    };

    assert_eq!(named(Role::List, "Settings").children.len(), 3);
    assert!(named(Role::ListItem, "Look").states.has(State::Selected));
    assert_eq!(named(Role::ListItem, "Sound").place, Some((2, 3)));

    named(Role::Heading, "Colours");

    let dark = named(Role::Switch, "Dark");

    assert_eq!(dark.description, "Whether it is dark");
    assert!(!dark.states.has(State::Checked));

    let heard = face.heard(true);

    face.does(heard.does[&dark.id], Act::Press, Instant::now());

    assert!(matches!(
        face.app.turned.as_slice(),
        [Asked::Change { key, .. }] if key == "dark"
    ));

    let focused = found(&mut face, |node| node.states.has(State::Focused));

    assert_eq!(focused.len(), 1);
    assert_eq!(focused[0].name, "Dark");
}
