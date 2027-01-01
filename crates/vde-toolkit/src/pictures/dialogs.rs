use std::rc::Rc;

use vde_core::{Key, KeyEvent, Modifiers};
use vde_widgets::Icon;

use super::{Camera, LOOKS, Shown};
use crate::element::{Dialog, Element};

fn asking() -> Shown {
    Shown {
        view: Rc::new(|| {
            Element::around(
                24.0,
                24.0,
                Element::column(
                    ["Letter.txt", "Plan.odt", "Budget.ods", "Photo.jpg"]
                        .map(Element::text)
                        .to_vec(),
                ),
            )
        }),
        asks: Some(Rc::new(|| Dialog {
            title: "Rename".to_owned(),
            icon: Icon::File,
            view: Element::text("What is it to be called?"),
            wide: 260.0,
            tall: 130.0,
            closed: (),
        })),
    }
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn a_moved_dialog_is_drawn_in_every_look() {
    let camera = Camera::new();
    let size = (520, 340);

    let moved = |look| {
        let mut window = camera.window_of(look, size, asking());

        for key in [Key::Right, Key::Right, Key::Right, Key::Down, Key::Down] {
            window.types(&KeyEvent::pressed(key, Modifiers::ALT));
        }

        window
    };

    for look in LOOKS {
        let mut window = moved(look);

        camera.takes("dialog-moved", look, &mut window);
        camera.takes_as_glass("dialog-moved", look, &mut window);
    }
}
