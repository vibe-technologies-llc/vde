use std::rc::Rc;

use vde_aloud::{Node, Role, State};
use vde_core::{Key, Modifiers};
use vde_wayland::PointerButton;

use super::{face, found, point, press};
use crate::{
    app::App,
    desk::Desk,
    element::{Branch, Element, Many, Ticked},
    face::Face,
    page::Deed,
    picking::{Chosen, Pick, Picks},
};

#[derive(Default)]
struct Grove {
    is_unfolded: bool,
    is_ticked: bool,
    chosen: Rc<Chosen>,
    opened: Vec<usize>,
}

#[derive(Clone)]
enum Message {
    Unfolds,
    Ticks(usize),
    Picked(Pick),
}

impl Grove {
    const NAMES: [&str; 4] = ["Trip", "Photos", "Jetty", "Notes"];

    fn rows(&self) -> Vec<usize> {
        if self.is_unfolded {
            vec![0, 1, 2, 3]
        } else {
            vec![0, 1, 3]
        }
    }
}

impl App for Grove {
    type Message = Message;

    fn title(&self) -> String {
        "Grove".to_owned()
    }

    fn view(&self) -> Element<Message> {
        let rows = self.rows();
        let count = rows.len();
        let (is_unfolded, is_ticked) = (self.is_unfolded, self.is_ticked);

        Element::Many(Many {
            count,
            wide: None,
            tall: 34.0,
            is_a_table: true,
            made: Rc::new(move |place| {
                let node = rows[place];
                let (depth, parent) = match node {
                    0 | 3 => (0, None),
                    1 => (1, Some(0)),
                    _ => (2, Some(1)),
                };
                let unfolds = match node {
                    0 => Some((true, Message::Ticks(9))),
                    1 => Some((is_unfolded, Message::Unfolds)),
                    _ => None,
                };
                let ticked = if node == 2 && is_ticked {
                    Ticked::Yes
                } else {
                    Ticked::No
                };

                let branch = Branch {
                    name: Self::NAMES[node].to_owned(),
                    depth,
                    parent,
                    unfolds,
                    tick: Some((ticked, Message::Ticks(node))),
                };

                Element::branch(branch, vec![Element::text(Self::NAMES[node])])
            }),
            picks: Some(Picks {
                chosen: Rc::clone(&self.chosen),
                has_the_keys: true,
                said: Rc::new(Message::Picked),
                menu: None,
                gives: None,
            }),
            naming: None,
            named: None,
        })
    }

    fn update(&mut self, message: Message, _: &mut Desk<Message>) {
        match message {
            Message::Unfolds => self.is_unfolded = !self.is_unfolded,
            Message::Ticks(2) => self.is_ticked = !self.is_ticked,
            Message::Ticks(node) => self.opened.push(node),

            Message::Picked(pick) => {
                let count = self.rows().len();

                Rc::make_mut(&mut self.chosen).take(&pick, count);
            }
        }
    }
}

fn grove_standing_at(row: usize) -> Face<Grove> {
    face(Grove {
        chosen: Rc::new(Chosen::only(row)),
        ..Grove::default()
    })
}

fn stands_at(face: &Face<Grove>) -> Option<usize> {
    face.app.chosen.stands_at()
}

#[test]
fn right_unfolds_a_branch_and_then_goes_into_it_and_left_comes_back_out() {
    let mut face = grove_standing_at(1);

    press(&mut face, Key::Right, Modifiers::NONE);

    assert!(face.app.is_unfolded);
    assert_eq!(stands_at(&face), Some(1));

    press(&mut face, Key::Right, Modifiers::NONE);

    assert_eq!(stands_at(&face), Some(2));

    press(&mut face, Key::Right, Modifiers::NONE);

    assert_eq!(stands_at(&face), Some(2));

    press(&mut face, Key::Left, Modifiers::NONE);

    assert_eq!(stands_at(&face), Some(1));

    press(&mut face, Key::Left, Modifiers::NONE);

    assert!(!face.app.is_unfolded);
    assert_eq!(stands_at(&face), Some(1));

    press(&mut face, Key::Left, Modifiers::NONE);

    assert_eq!(stands_at(&face), Some(0));
}

#[test]
fn space_ticks_the_branch_that_is_stood_on() {
    let mut face = face(Grove {
        is_unfolded: true,
        chosen: Rc::new(Chosen::only(2)),
        ..Grove::default()
    });

    press(&mut face, Key::Letter(' '), Modifiers::NONE);

    assert!(face.app.is_ticked);

    press(&mut face, Key::Letter(' '), Modifiers::NONE);

    assert!(!face.app.is_ticked);
}

#[test]
fn a_press_on_the_name_chooses_the_row_and_one_on_the_sign_only_unfolds_it() {
    let mut face = grove_standing_at(0);

    let signs: Vec<(f32, f32)> = face
        .page
        .targets
        .iter()
        .filter(|target| matches!(target.deed, Deed::Within { .. }))
        .map(|target| {
            (
                target.rect.x + target.rect.width / 2.0,
                target.rect.y + target.rect.height / 2.0,
            )
        })
        .collect();
    let click = |face: &mut Face<Grove>, at| {
        point(face, at);
        face.point(
            vde_wayland::Pointed::Pressed {
                button: PointerButton::Left,
                at: 0,
            },
            std::time::Instant::now(),
        );
        face.point(
            vde_wayland::Pointed::Released {
                button: PointerButton::Left,
            },
            std::time::Instant::now(),
        );
        face.settle(std::time::Instant::now());
    };
    let sign_of_the_second_row = signs[3];

    click(&mut face, sign_of_the_second_row);

    assert!(face.app.is_unfolded);
    assert_eq!(stands_at(&face), Some(0));

    let fourth = face.page.lists()[0].1.rect_of(3);

    click(&mut face, (fourth.right() - 30.0, fourth.y + 17.0));

    assert_eq!(stands_at(&face), Some(3));
}

#[test]
fn a_tree_is_told_with_its_depths_and_what_is_folded() {
    let mut face = grove_standing_at(1);

    assert_eq!(
        found(&mut face, |node: &Node| node.role == Role::Tree).len(),
        1
    );

    let branches = found(&mut face, |node: &Node| node.role == Role::TreeItem);
    let told: Vec<(&str, Option<u8>, bool, bool)> = branches
        .iter()
        .map(|node| {
            (
                node.name.as_str(),
                node.level,
                node.states.has(State::Expandable),
                node.states.has(State::Expanded),
            )
        })
        .collect();

    assert_eq!(
        told,
        [
            ("Trip", Some(1), true, true),
            ("Photos", Some(2), true, false),
            ("Notes", Some(1), false, false),
        ]
    );
    assert!(
        branches
            .iter()
            .all(|node| node.states.has(State::Checkable))
    );
}
