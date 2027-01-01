use vde_core::{Key, KeyEvent, Modifiers};
use vde_widgets::Number;

use super::{Camera, LOOKS};
use crate::element::Element;

fn number(value: f64, unit: &'static str) -> Number {
    Number {
        value,
        least: 1.0,
        most: 200.0,
        step: 1.0,
        unit,
        is_whole: true,
        is_slid: false,
        is_said_at_the_end: false,
    }
}

fn row(name: &str, key: &str, number: Number) -> Element<()> {
    Element::row(vec![
        Element::text(name),
        Element::Spread,
        Element::spinner(key, name, number, |_| ()),
    ])
}

fn spinners() -> Element<()> {
    let rows = Element::column(vec![
        row("Copies", "copies", number(12.0, "")),
        row("At the least", "least", number(1.0, "")),
        row("At the most", "most", number(200.0, "")),
        row("With a unit", "unit", number(48.0, "px")),
    ]);

    Element::around(16.0, 16.0, Element::card(rows))
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn the_spinners_are_drawn_in_every_look() {
    let camera = Camera::new();

    for look in LOOKS {
        let mut window = camera.window(look, (300, 250), spinners);

        camera.takes("spins", look, &mut window);
        camera.takes_as_glass("spins", look, &mut window);
    }

    let look = LOOKS[0];
    let mut window = camera.window(look, (300, 250), spinners);

    window.types(&KeyEvent::pressed(Key::Tab, Modifiers::NONE));
    camera.takes("spins-keys", look, &mut window);

    let mut window = camera.window(look, (300, 250), spinners);

    Camera::points(&mut window, (238.0, 96.0));
    camera.takes("spins-pointed", look, &mut window);
}
