use std::{rc::Rc, time::Instant};

use vde_aloud::{Act, Node, Role};
use vde_core::{Key, Modifiers};
use vde_wayland::{Pointed, PointerButton};
use vde_widgets::Rect;

use super::{face, found, middle, point, press};
use crate::{
    app::App,
    desk::Desk,
    element::{Aside, Element, Frame, Halves},
    face::Face,
    page::{Deed, Widened},
};

#[derive(Default)]
struct Panes {
    across: Option<f32>,
    down: Option<f32>,
    aside: Option<f32>,
    told: usize,
}

#[derive(Clone)]
enum Message {
    Across(Option<f32>),
    Down(Option<f32>),
    Aside(Option<f32>),
}

impl App for Panes {
    type Message = Message;

    fn title(&self) -> String {
        "Panes".to_owned()
    }

    fn view(&self) -> Element<Message> {
        let stacked = Element::halves(Halves {
            first: Element::text("Above"),
            second: Element::text("Below"),
            share: self.down,
            is_stacked: true,
            shared: Rc::new(Message::Down),
        });
        let beside = Element::halves(Halves {
            first: Element::text("Beside"),
            second: stacked,
            share: self.across,
            is_stacked: false,
            shared: Rc::new(Message::Across),
        });

        Element::framed(Frame {
            aside: Some(Aside {
                view: Element::text("Places"),
                wide: self.aside,
                resized: Rc::new(Message::Aside),
            }),
            head: None,
            body: beside,
            foot: None,
        })
    }

    fn update(&mut self, message: Message, _: &mut Desk<Message>) {
        self.told += 1;

        match message {
            Message::Across(share) => self.across = share,
            Message::Down(share) => self.down = share,
            Message::Aside(wide) => self.aside = wide,
        }
    }
}

fn edge(face: &mut Face<Panes>, wanted: impl Fn(Widened, bool) -> bool) -> (u64, Rect) {
    face.settle(Instant::now());
    face.page
        .targets
        .iter()
        .find_map(|target| match &target.deed {
            Deed::Widen(widening) if wanted(widening.of, widening.is_stacked) => {
                Some((target.who, target.rect))
            }

            _ => None,
        })
        .unwrap()
}

fn of_the_side_list(of: Widened, _: bool) -> bool {
    of == Widened::Aside
}

fn across(of: Widened, is_stacked: bool) -> bool {
    matches!(of, Widened::Half(_)) && !is_stacked
}

fn down(_: Widened, is_stacked: bool) -> bool {
    is_stacked
}

fn goes_to(face: &mut Face<Panes>, who: u64) {
    for _ in 0..6 {
        if face.focused == Some(who) {
            return;
        }

        press(face, Key::Tab, Modifiers::NONE);
        face.settle(Instant::now());
    }

    panic!("tab does not reach the line");
}

fn keys(face: &mut Face<Panes>, all: &[(Key, Modifiers)]) {
    for (key, held) in all {
        press(face, *key, *held);
        face.settle(Instant::now());
    }
}

#[test]
fn the_line_between_is_reached_by_tab_and_moved_with_the_arrows() {
    let mut face = face(Panes::default());

    let (who, at_first) = edge(&mut face, across);

    goes_to(&mut face, who);
    keys(&mut face, &[(Key::Right, Modifiers::NONE)]);

    let (_, moved) = edge(&mut face, across);

    assert_eq!(moved.x - at_first.x, 16.0);

    keys(&mut face, &[(Key::Left, Modifiers::SHIFT)]);

    let (_, moved) = edge(&mut face, across);

    assert_eq!(moved.x - at_first.x, -48.0);

    keys(&mut face, &[(Key::Home, Modifiers::NONE)]);

    let least = face.app.across.unwrap();

    keys(&mut face, &[(Key::Left, Modifiers::NONE)]);

    assert_eq!(face.app.across, Some(least), "it goes no further");
    assert_eq!(face.app.told, 3);

    keys(&mut face, &[(Key::Enter, Modifiers::NONE)]);

    assert_eq!(face.app.across, None);
    assert_eq!(edge(&mut face, across).1, at_first);
}

#[test]
fn panes_one_above_the_other_are_moved_up_and_down_and_dragged() {
    let mut face = face(Panes::default());

    let (who, at_first) = edge(&mut face, down);

    assert!(at_first.width > at_first.height);

    goes_to(&mut face, who);
    keys(&mut face, &[(Key::Down, Modifiers::NONE)]);

    assert_eq!(edge(&mut face, down).1.y - at_first.y, 16.0);

    let (_, line) = edge(&mut face, down);
    let (x, y) = middle(line);
    let button = PointerButton::Left;

    point(&mut face, (x, y));
    face.point(Pointed::Pressed { button, at: 0 }, Instant::now());
    point(&mut face, (x + 30.0, y - 40.0));
    face.point(Pointed::Released { button }, Instant::now());

    assert_eq!(edge(&mut face, down).1.y, line.y - 40.0);
    assert_eq!(face.app.across, None, "the other line stays");
}

#[test]
fn a_line_is_dragged_without_moving_the_one_inside_it() {
    let mut face = face(Panes::default());

    let (_, line) = edge(&mut face, across);
    let (_, inner) = edge(&mut face, down);
    let (x, y) = (line.x + line.width / 2.0, line.y + 20.0);
    let button = PointerButton::Left;

    point(&mut face, (x, y));
    face.point(Pointed::Pressed { button, at: 0 }, Instant::now());
    point(&mut face, (x + 40.0, y));

    assert_eq!(edge(&mut face, down).1.y, inner.y);

    face.point(Pointed::Released { button }, Instant::now());

    assert!(face.app.down.is_none());
    assert!(face.app.across.is_some());
}

#[test]
fn the_edge_of_the_side_list_is_moved_by_keys_too() {
    let mut face = face(Panes::default());

    let (who, at_first) = edge(&mut face, of_the_side_list);

    goes_to(&mut face, who);
    keys(&mut face, &[(Key::Right, Modifiers::NONE)]);

    assert_eq!(edge(&mut face, of_the_side_list).1.x - at_first.x, 16.0);
    assert!(face.app.aside.is_some());
}

#[test]
fn the_lines_are_told_as_separators_and_can_be_set() {
    let mut face = face(Panes::default());

    let lines = found(&mut face, |node: &Node| {
        node.role == Role::Separator && node.acts.set
    });
    let names: Vec<&str> = lines.iter().map(|line| line.name.as_str()).collect();

    assert_eq!(
        names,
        [
            "Line between the two",
            "Line between the two",
            "Edge of the side list"
        ]
    );

    let told: Vec<String> = lines
        .iter()
        .map(|line| line.amount.clone().unwrap().told)
        .collect();

    assert_eq!(told[..2], ["50 %", "50 %"]);

    let heard = face.heard(true);
    let stacked = heard.does[&lines[0].id];

    face.does(stacked, Act::Set(0.6), Instant::now());
    face.settle(Instant::now());

    let set = face.app.down.unwrap();

    assert!((set - 0.6).abs() < 0.01, "{set}");
}
