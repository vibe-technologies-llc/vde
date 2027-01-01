use std::rc::Rc;

use vde_core::{Key, KeyEvent, Modifiers, Rgb};

use super::{Camera, LOOKS};
use crate::{element::Element, mixer::Mixer};

fn mixer(colour: Rgb) -> Element<()> {
    let mut mixer = Mixer::default();

    mixer.open(colour);

    let view = mixer.view("mixer", "#c4a7e7", Rc::new(|_| ()), |_| ());

    Element::around(16.0, 16.0, view)
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn the_mixer_is_drawn_in_every_look() {
    let camera = Camera::new();
    let blue = || mixer(Rgb::new(58, 143, 208));

    for look in LOOKS {
        let mut window = camera.window(look, (316, 340), blue);

        camera.takes("mixer", look, &mut window);
        camera.takes_as_glass("mixer", look, &mut window);
    }

    let look = LOOKS[0];

    for (name, colour) in [
        ("black", Rgb::new(0, 0, 0)),
        ("white", Rgb::new(255, 255, 255)),
    ] {
        let mut window = camera.window(look, (316, 340), move || mixer(colour));

        camera.takes(&format!("mixer-{name}"), look, &mut window);
    }

    for (name, tabs) in [("field-keys", 1), ("rainbow-keys", 2)] {
        let mut window = camera.window(look, (316, 340), blue);

        for _ in 0..tabs {
            window.types(&KeyEvent::pressed(Key::Tab, Modifiers::NONE));
        }

        camera.takes(&format!("mixer-{name}"), look, &mut window);
    }
}
