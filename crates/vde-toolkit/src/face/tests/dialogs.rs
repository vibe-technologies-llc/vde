use std::time::Instant;

use vde_core::{Key, Modifiers};
use vde_document::Document;
use vde_wayland::{Pointed, PointerButton};
use vde_widgets::{Icon, Rect};

use super::{face, point, press};
use crate::{
    about::About,
    app::App,
    desk::Desk,
    element::{Dialog, Element},
    face::Face,
};

#[derive(Default)]
struct Asking {
    title: Option<&'static str>,
    note: Option<Document>,
    closed: usize,
}

impl App for Asking {
    type Message = ();

    fn title(&self) -> String {
        "Asking".to_owned()
    }

    fn about(&self) -> Option<About> {
        Some(About {
            name: "Asking",
            sentence: "Asks.",
            picture: None,
        })
    }

    fn view(&self) -> Element<()> {
        Element::text("Behind")
    }

    fn dialog(&self) -> Option<Dialog<()>> {
        self.title.map(|title| Dialog {
            title: title.to_owned(),
            icon: Icon::Info,
            view: self.note.as_ref().map_or_else(
                || Element::text("Keep it?"),
                |note| Element::editor("note", note.snapshot(), |_| ()),
            ),
            wide: 200.0,
            tall: 120.0,
            closed: (),
        })
    }

    fn update(&mut self, (): (), _: &mut Desk<()>) {
        self.closed += 1;
    }
}

fn asking() -> Face<Asking> {
    face(Asking {
        title: Some("Cancel"),
        ..Asking::default()
    })
}

fn card(face: &mut Face<Asking>) -> Rect {
    face.settle(Instant::now());
    face.dialog_card.unwrap()
}

fn drags(face: &mut Face<Asking>, from: (f32, f32), by: (f32, f32)) {
    let button = PointerButton::Left;

    point(face, from);
    face.point(Pointed::Pressed { button, at: 0 }, Instant::now());
    point(face, (from.0 + by.0, from.1 + by.1));
    face.point(Pointed::Released { button }, Instant::now());
}

fn on_the_bar(card: Rect) -> (f32, f32) {
    (card.x + card.width / 2.0, card.y + 10.0)
}

#[test]
fn a_dialog_is_dragged_by_its_bar_and_stays_inside_the_window() {
    let mut face = asking();

    let at_first = card(&mut face);

    drags(&mut face, on_the_bar(at_first), (40.0, -30.0));

    let moved = card(&mut face);

    assert_eq!((moved.x - at_first.x, moved.y - at_first.y), (40.0, -30.0));

    drags(&mut face, on_the_bar(moved), (9000.0, 9000.0));

    let body = face.room.body;
    let pushed = card(&mut face);

    assert!((body.right() - pushed.right()).abs() <= 1.0);
    assert!((body.bottom() - pushed.bottom()).abs() <= 1.0);

    drags(&mut face, on_the_bar(pushed), (-20.0, 0.0));

    assert_eq!(
        pushed.x - card(&mut face).x,
        20.0,
        "nothing is lost past the edge"
    );
    assert_eq!(face.app.closed, 0);
}

#[test]
fn a_dialog_is_moved_with_alt_and_the_arrows() {
    let mut face = asking();

    let at_first = card(&mut face);

    press(&mut face, Key::Right, Modifiers::ALT);
    face.settle(Instant::now());
    press(&mut face, Key::Down, Modifiers::ALT);

    let moved = card(&mut face);

    assert_eq!((moved.x - at_first.x, moved.y - at_first.y), (32.0, 32.0));

    press(&mut face, Key::Home, Modifiers::ALT);

    assert_eq!(card(&mut face), at_first);

    press(&mut face, Key::Right, Modifiers::NONE);

    assert_eq!(card(&mut face), at_first);
}

#[test]
fn what_is_told_about_a_program_stays_where_it_is() {
    let mut face = face(Asking::default());

    face.open_the_about();
    face.take_back(Instant::now());

    let at_first = card(&mut face);

    press(&mut face, Key::Right, Modifiers::ALT);
    drags(&mut face, on_the_bar(at_first), (80.0, 60.0));

    assert_eq!(card(&mut face), at_first);
    assert!(face.about.is_some());
}

#[test]
fn the_next_dialog_opens_in_the_middle() {
    let mut face = asking();

    let at_first = card(&mut face);

    press(&mut face, Key::Left, Modifiers::ALT);

    face.app.title = Some("Send");
    face.take_back(Instant::now());

    assert_eq!(card(&mut face), at_first);
}

#[test]
fn a_text_that_is_written_in_a_dialog_keeps_alt_and_the_arrows() {
    let mut face = face(Asking {
        title: Some("Note"),
        note: Some(Document::default()),
        ..Asking::default()
    });

    let at_first = card(&mut face);

    for _ in 0..3 {
        if !face.is_writing() {
            press(&mut face, Key::Tab, Modifiers::NONE);
            face.settle(Instant::now());
        }
    }

    assert!(face.is_writing());

    press(&mut face, Key::Down, Modifiers::ALT);

    assert_eq!(card(&mut face), at_first);
}
