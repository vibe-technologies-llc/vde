use vde_core::{Key, KeyEvent, Modifiers};

use super::{Camera, LOOKS};
use crate::element::{Element, Tick, Ticked};

fn boxes() -> Element<()> {
    let labelled = |text: &str, ticked| Element::tick(text, ticked, ());
    let bare = |ticked, means| {
        Element::Tick(Tick {
            ticked,
            text: String::new(),
            means,
        })
    };

    let column = Element::column(vec![
        Element::heading("Boxes to tick"),
        labelled("Not ticked", Ticked::No),
        labelled("Partly ticked", Ticked::Partly),
        labelled("Ticked", Ticked::Yes),
        Element::Tick(Tick {
            ticked: Ticked::Yes,
            text: "Cannot be changed now".to_owned(),
            means: None,
        }),
        Element::Tick(Tick {
            ticked: Ticked::No,
            text: "Cannot be ticked now".to_owned(),
            means: None,
        }),
        Element::row(vec![
            bare(Ticked::No, Some(())),
            bare(Ticked::Partly, Some(())),
            bare(Ticked::Yes, Some(())),
        ]),
        Element::card(Element::column(vec![
            labelled(
                "Move the archive to the bin afterwards, which is a very long sentence for a box",
                Ticked::Yes,
            ),
            labelled("Keep it", Ticked::No),
        ])),
    ]);

    Element::around(16.0, 16.0, column)
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn the_boxes_are_drawn_in_every_look() {
    let camera = Camera::new();

    for look in LOOKS {
        let mut window = camera.window(look, (360, 420), boxes);

        camera.takes("tick", look, &mut window);
        camera.takes_as_glass("tick", look, &mut window);
    }

    let look = LOOKS[0];
    let mut window = camera.window(look, (360, 420), boxes);

    let (x, y) = {
        let target = window.lies_at_target(1);

        (target.x + 40.0, target.y + target.height / 2.0)
    };

    Camera::points(&mut window, (x, y));
    camera.takes("tick-pointed", look, &mut window);
    Camera::holds(&mut window, (x, y));
    camera.takes("tick-held", look, &mut window);

    let mut window = camera.window(look, (360, 420), boxes);

    window.types(&KeyEvent::pressed(Key::Tab, Modifiers::NONE));
    window.types(&KeyEvent::pressed(Key::Tab, Modifiers::NONE));
    camera.takes("tick-keys", look, &mut window);
}
