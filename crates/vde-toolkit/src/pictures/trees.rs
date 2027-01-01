use std::rc::Rc;

use vde_core::{Key, KeyEvent, Modifiers};

use super::{Camera, LOOKS};
use crate::{
    element::{Branch, Element, Many, Text, Ticked, Tone},
    picking::{Chosen, Picks},
};

const BRANCHES: [(&str, usize, Option<bool>, Ticked); 9] = [
    ("Harbour trip", 0, Some(true), Ticked::Partly),
    ("Clips", 1, Some(true), Ticked::Yes),
    ("Boats leaving.mp4", 2, None, Ticked::Yes),
    ("Photos", 1, Some(false), Ticked::No),
    (
        "A very long name of a folder that does not fit into the room there is for it",
        1,
        Some(false),
        Ticked::No,
    ),
    ("Jetty at dusk.jpg", 1, None, Ticked::Yes),
    ("Tickets", 1, Some(true), Ticked::No),
    ("receipt.txt", 2, None, Ticked::No),
    ("Notes.txt", 0, None, Ticked::No),
];

fn tree(count: usize, chosen: usize) -> Element<()> {
    let many = Element::Many(Many {
        count,
        wide: None,
        tall: 34.0,
        is_a_table: true,
        made: Rc::new(|place| {
            let (name, depth, unfolded, ticked) = BRANCHES[place % BRANCHES.len()];

            let branch = Branch {
                name: name.to_owned(),
                depth,
                parent: None,
                unfolds: unfolded.map(|is_unfolded| (is_unfolded, ())),
                tick: Some((ticked, ())),
            };
            let icon = if unfolded.is_some() {
                crate::widgets::Icon::Folder
            } else {
                crate::widgets::Icon::File
            };

            Element::branch(
                branch,
                vec![
                    Element::Sign(crate::element::Sign::of(icon)),
                    Element::text(name),
                    Element::Spread,
                    Element::Text(Text {
                        text: "12 kB".to_owned(),
                        size: crate::widgets::Size::Small,
                        tone: Tone::Faint,
                        is_bold: false,
                    }),
                ],
            )
        }),
        picks: Some(Picks {
            chosen: Rc::new(Chosen::only(chosen)),
            has_the_keys: true,
            said: Rc::new(|_| ()),
            menu: None,
            gives: None,
        }),
        naming: None,
        named: None,
    });

    Element::scrolled("tree", Element::around(8.0, 8.0, many))
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn the_tree_is_drawn_in_every_look() {
    let camera = Camera::new();

    for look in LOOKS {
        let mut window = camera.window(look, (440, 380), || tree(BRANCHES.len(), 1));

        camera.takes("tree", look, &mut window);
        camera.takes_as_glass("tree", look, &mut window);
    }

    let look = LOOKS[0];
    let mut window = camera.window(look, (440, 380), || tree(BRANCHES.len(), 1));

    let sign = window.lies_at_target(3);
    let at = (sign.x + sign.width / 2.0, sign.y + sign.height / 2.0);

    Camera::points(&mut window, at);
    camera.takes("tree-pointed", look, &mut window);
    Camera::holds(&mut window, at);
    camera.takes("tree-held", look, &mut window);

    let mut window = camera.window(look, (440, 380), || tree(BRANCHES.len(), 1));

    window.types(&KeyEvent::pressed(Key::Down, Modifiers::NONE));
    camera.takes("tree-keys", look, &mut window);

    let mut window = camera.window(look, (440, 380), || tree(100_000, 0));

    camera.takes("tree-of-a-hundred-thousand", look, &mut window);
}
