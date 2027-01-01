use std::{rc::Rc, time::Instant};

use vde_aloud::{Act, Node, Role};
use vde_core::{Key, Modifiers, Rgb};

use super::{face, found, press};
use crate::{
    app::App,
    desk::Desk,
    element::{Element, Stroke},
    face::Face,
    mixer::{Mixer, MixerPart},
};

#[derive(Default)]
struct Studio {
    mixer: Mixer,
    worn: Vec<String>,
}

#[derive(Clone)]
enum Message {
    Mixed(MixerPart, Stroke),
    Written(String),
}

impl App for Studio {
    type Message = Message;

    fn title(&self) -> String {
        "Studio".to_owned()
    }

    fn view(&self) -> Element<Message> {
        self.mixer.view(
            "studio",
            "#000000",
            Rc::new(|(part, stroke)| Message::Mixed(part, stroke)),
            Message::Written,
        )
    }

    fn update(&mut self, message: Message, _: &mut Desk<Message>) {
        match message {
            Message::Mixed(part, stroke) => {
                if !self.mixer.stroke(part, stroke) && stroke == Stroke::Ends {
                    self.worn.push(self.mixer.colour().to_string());
                }
            }

            Message::Written(text) => {
                self.mixer.write(text);
            }
        }
    }
}

fn studio() -> Face<Studio> {
    let mut studio = Studio::default();

    studio.mixer.open(Rgb::new(128, 0, 0));
    face(studio)
}

#[test]
fn the_arrows_move_on_a_pad_and_let_go_of_what_they_moved() {
    let mut face = studio();

    press(&mut face, Key::Tab, Modifiers::NONE);
    press(&mut face, Key::Down, Modifiers::SHIFT);

    assert!(face.app.mixer.mixing().bright < 0.45);
    assert_eq!(face.app.worn.len(), 1);

    press(&mut face, Key::Home, Modifiers::NONE);

    assert_eq!(face.app.mixer.mixing().strong, 0.0);

    press(&mut face, Key::Left, Modifiers::NONE);

    assert_eq!(face.app.worn.len(), 2, "nothing moves past the edge");

    press(&mut face, Key::Right, Modifiers::NONE);

    assert!((face.app.mixer.mixing().strong - 0.01).abs() < 0.001);

    press(&mut face, Key::Tab, Modifiers::NONE);
    press(&mut face, Key::End, Modifiers::NONE);

    assert!(face.app.mixer.mixing().hue > 0.99);

    let field = face.focused;

    press(&mut face, Key::Down, Modifiers::NONE);

    assert_ne!(
        face.focused, field,
        "down leaves a pad that goes only across"
    );
}

#[test]
fn a_pad_is_told_as_a_slider_and_can_be_set() {
    let mut face = studio();

    let sliders = found(&mut face, |node: &Node| node.role == Role::Slider);

    assert_eq!(sliders.len(), 2);
    assert_eq!(sliders[0].name, "Color");
    assert_eq!(sliders[0].description, "Saturation 100 %, brightness 50 %");
    assert_eq!(sliders[1].name, "Hue");

    let heard = face.heard(true);
    let hue = heard.does[&sliders[1].id];

    face.does(hue, Act::Set(50.0), Instant::now());

    assert!((face.app.mixer.mixing().hue - 0.5).abs() < 0.01);
    assert_eq!(face.app.worn.len(), 1);
}
