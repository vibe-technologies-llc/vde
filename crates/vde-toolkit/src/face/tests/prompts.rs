use std::time::Instant;

use vde_core::{Key, KeyEvent, Modifiers};
use vde_wayland::PointerButton;
use vde_widgets::{Entrance, Icon, Moving, Shape};

use super::{face, point};
use crate::{
    app::{App, Place},
    desk::{Desk, Wish},
    element::Element,
    face::Face,
    plea::Plea,
    prompt::{Answer, AnswerKind, Emblem},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Said {
    Cancels,
    Does,
    Grows,
}

struct Asks {
    kind: AnswerKind,
    went_wrong: bool,
    heard: Vec<Said>,
}

impl App for Asks {
    type Message = Said;

    fn title(&self) -> String {
        "Asks".to_owned()
    }

    fn place(&self) -> Place {
        Place::Overlay
    }

    fn waits_for_an_answer(&self) -> bool {
        true
    }

    fn view(&self) -> Element<Said> {
        Plea {
            icon: Icon::Shield,
            heading: "Permission".to_owned(),
            emblem: Emblem::Sign(Icon::Shield),
            title: "May it?".to_owned(),
            about: Vec::new(),
            within: self
                .went_wrong
                .then(|| Element::went_wrong("Wrong password"))
                .into_iter()
                .collect(),
            tick: None,
            answers: vec![
                Answer::quiet("Cancel", Said::Cancels),
                Answer {
                    kind: self.kind,
                    ..Answer::main("Allow", Some(Said::Does))
                },
            ],
            closes: Said::Cancels,
        }
        .into()
    }

    fn update(&mut self, said: Said, _: &mut Desk<Said>) {
        self.heard.push(said);
        self.went_wrong |= said == Said::Grows;
    }
}

fn asking(kind: AnswerKind) -> Face<Asks> {
    let mut face = face(Asks {
        kind,
        went_wrong: false,
        heard: Vec::new(),
    });

    face.settle(Instant::now());
    face
}

fn strikes(face: &mut Face<Asks>, key: Key) {
    face.typed(&KeyEvent::pressed(key, Modifiers::NONE), Instant::now());
    face.settle(Instant::now());
}

fn top_of_the_card(face: &Face<Asks>) -> f32 {
    face.shapes
        .iter()
        .find_map(|shape| match shape {
            Shape::Moving(Moving::Card { rect, .. }) => Some(rect.y),
            _ => None,
        })
        .unwrap()
}

fn feet(face: &Face<Asks>) -> Vec<f32> {
    face.shapes
        .iter()
        .filter_map(|shape| match shape {
            Shape::Moving(Moving::Enter(coming)) if matches!(coming.who, Entrance::Of(_)) => {
                Some(coming.at.1)
            }

            _ => None,
        })
        .filter(|down| *down > 0.0)
        .collect()
}

#[test]
fn enter_gives_the_main_answer_of_a_prompt_where_nothing_else_has_the_keys() {
    let mut face = asking(AnswerKind::Main);

    strikes(&mut face, Key::Enter);

    assert_eq!(face.app.heard, [Said::Does]);
}

#[test]
fn the_keys_rest_on_cancel_where_the_answer_deletes() {
    let mut face = asking(AnswerKind::Deletes);

    assert!(face.is_led_by_keys);

    strikes(&mut face, Key::Enter);

    assert_eq!(face.app.heard, [Said::Cancels]);

    strikes(&mut face, Key::Right);
    strikes(&mut face, Key::Enter);

    assert_eq!(face.app.heard, [Said::Cancels, Said::Does]);
}

#[test]
fn a_prompt_grows_downwards_and_its_answers_go_with_its_lower_edge() {
    let mut face = asking(AnswerKind::Main);

    let (top, foot) = (top_of_the_card(&face), feet(&face)[0]);

    face.say(Said::Grows, Instant::now());
    face.settle(Instant::now());

    assert_eq!(top_of_the_card(&face), top);
    assert!(feet(&face).iter().any(|down| *down > foot));
}

#[test]
fn a_prompt_takes_presses_on_its_card_alone_and_is_carried_by_its_empty_space() {
    let mut face = asking(AnswerKind::Main);

    let card = face.page.prompt.unwrap();
    let taken = face.takes_input_at().unwrap();

    assert_eq!(taken, [face.extent.on_the_surface(card)]);
    assert!(taken[0].size.width < face.extent.width as i32);

    point(&mut face, (card.x + card.width / 2.0, card.y + 10.0));
    face.press(PointerButton::Left, 0, Instant::now());

    assert_eq!(face.wishes(), [Wish::Move]);
}
