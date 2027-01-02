use std::rc::Rc;

use vde_core::{Key, KeyEvent, Modifiers};

use super::{Camera, LOOKS};
use crate::element::{Aside, Element, Frame, Halves};

fn list(names: &[&str]) -> Element<()> {
    Element::column(names.iter().map(|name| Element::text(*name)).collect())
}

fn panes() -> Element<()> {
    let stacked = Element::halves(Halves {
        first: Element::around(12.0, 12.0, list(&["Letter.txt", "Plan.odt", "Budget.ods"])),
        second: Element::around(12.0, 12.0, Element::text("What is in the file")),
        share: None,
        is_stacked: true,
        shared: Rc::new(|_| ()),
    });
    let beside = Element::halves(Halves {
        first: Element::around(12.0, 12.0, list(&["Documents", "Pictures", "Music"])),
        second: stacked,
        share: Some(0.45),
        is_stacked: false,
        shared: Rc::new(|_| ()),
    });
    let places = Element::around(
        12.0,
        12.0,
        Element::column(vec![Element::text("Home"), Element::text("Trash")]),
    );

    Element::framed(Frame {
        aside: Some(Aside {
            foot: None,
            is_a_rail: false,
            view: places,
            wide: None,
            resized: Rc::new(|_| ()),
        }),
        head: None,
        body: beside,
        foot: None,
    })
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn the_panes_are_drawn_in_every_look() {
    let camera = Camera::new();
    let size = (620, 340);

    for look in LOOKS {
        let mut window = camera.window(look, size, panes);

        camera.takes("panes", look, &mut window);
        camera.takes_as_glass("panes", look, &mut window);
    }

    let look = LOOKS[0];

    for (name, tabs) in [("keys-first", 1), ("keys-second", 2), ("keys-third", 3)] {
        let mut window = camera.window(look, size, panes);

        for _ in 0..tabs {
            window.types(&KeyEvent::pressed(Key::Tab, Modifiers::NONE));
        }

        camera.takes(&format!("panes-{name}"), look, &mut window);
    }
}
