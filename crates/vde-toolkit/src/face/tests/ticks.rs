use std::rc::Rc;

use vde_aloud::{Node, Role, State};
use vde_core::{Key, Modifiers};
use vde_wayland::PointerButton;

use super::{face, found, point, press};
use crate::{
    app::App,
    desk::Desk,
    element::{Element, Many, Tick, Ticked},
    face::Face,
    page::Deed,
    picking::{Chosen, Pick, Picks},
};

const ROWS: usize = 3;

#[derive(Default)]
struct Ticks {
    ticked: [Ticked; ROWS],
    chosen: Rc<Chosen>,
    picks: Vec<Pick>,
}

#[derive(Clone)]
enum Message {
    Ticks(usize),
    Picked(Pick),
}

impl App for Ticks {
    type Message = Message;

    fn title(&self) -> String {
        "Ticks".to_owned()
    }

    fn view(&self) -> Element<Message> {
        let ticked = self.ticked;

        let rows = Element::Many(Many {
            count: ROWS,
            wide: None,
            tall: 34.0,
            is_a_table: true,
            made: Rc::new(move |place| {
                Element::row(vec![
                    Element::Tick(Tick {
                        ticked: ticked[place],
                        text: String::new(),
                        means: Some(Message::Ticks(place)),
                    }),
                    Element::text(format!("Row {place}")),
                ])
            }),
            picks: Some(Picks {
                chosen: Rc::clone(&self.chosen),
                has_the_keys: false,
                said: Rc::new(Message::Picked),
                menu: None,
                gives: None,
            }),
            naming: None,
            named: None,
        });
        let alone = Element::tick("Keep the old one", self.ticked[0], Message::Ticks(0));

        Element::column(vec![rows, alone])
    }

    fn update(&mut self, message: Message, _: &mut Desk<Message>) {
        match message {
            Message::Ticks(place) => {
                self.ticked[place] = match self.ticked[place] {
                    Ticked::Yes => Ticked::No,
                    Ticked::No | Ticked::Partly => Ticked::Yes,
                };
            }

            Message::Picked(pick) => {
                Rc::make_mut(&mut self.chosen).take(&pick, ROWS);
                self.picks.push(pick);
            }
        }
    }
}

fn boxes(face: &Face<Ticks>) -> Vec<(f32, f32)> {
    face.page
        .targets
        .iter()
        .filter(|target| matches!(target.deed, Deed::Within { .. }))
        .map(|target| {
            (
                target.rect.x + target.rect.width / 2.0,
                target.rect.y + target.rect.height / 2.0,
            )
        })
        .collect()
}

fn pressed(face: &mut Face<Ticks>, at: (f32, f32), button: PointerButton) {
    point(face, at);
    face.point(
        vde_wayland::Pointed::Pressed { button, at: 0 },
        std::time::Instant::now(),
    );
    face.point(
        vde_wayland::Pointed::Released { button },
        std::time::Instant::now(),
    );
    face.settle(std::time::Instant::now());
}

#[test]
fn a_box_in_a_row_ticks_and_does_not_pick_the_row() {
    let mut face = face(Ticks::default());

    let second = boxes(&face)[1];

    pressed(&mut face, second, PointerButton::Left);

    assert_eq!(face.app.ticked, [Ticked::No, Ticked::Yes, Ticked::No]);
    assert!(face.app.picks.is_empty());

    pressed(&mut face, second, PointerButton::Left);

    assert_eq!(face.app.ticked, [Ticked::No; ROWS]);
}

#[test]
fn a_right_press_on_a_box_in_a_row_goes_to_the_row() {
    let mut face = face(Ticks::default());

    let third = boxes(&face)[2];

    pressed(&mut face, third, PointerButton::Right);

    assert_eq!(face.app.ticked, [Ticked::No; ROWS]);
    assert_eq!(face.app.picks, [Pick::Only(2)]);
}

#[test]
fn a_box_on_its_own_is_ticked_by_the_keys() {
    let mut face = face(Ticks::default());

    press(&mut face, Key::Tab, Modifiers::NONE);
    press(&mut face, Key::Tab, Modifiers::NONE);
    press(&mut face, Key::Letter(' '), Modifiers::NONE);

    assert_eq!(face.app.ticked[0], Ticked::Yes);

    press(&mut face, Key::Enter, Modifiers::NONE);

    assert_eq!(face.app.ticked[0], Ticked::No);
}

#[test]
fn a_box_is_told_as_ticked_partly_or_not() {
    let mut face = face(Ticks {
        ticked: [Ticked::Partly, Ticked::Yes, Ticked::No],
        ..Ticks::default()
    });

    let boxes = found(&mut face, |node: &Node| node.role == Role::CheckBox);
    let states: Vec<(bool, bool)> = boxes
        .iter()
        .map(|node| {
            (
                node.states.has(State::Checked),
                node.states.has(State::Indeterminate),
            )
        })
        .collect();

    assert_eq!(
        states,
        [(false, true), (true, false), (false, false), (false, true)]
    );
    assert_eq!(boxes[3].name, "Keep the old one");
}
