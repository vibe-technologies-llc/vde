use std::rc::Rc;

use jiff::civil::{Date, date};
use vde_core::{Key, KeyEvent, Modifiers};
use vde_dates::Dates;

use super::{Camera, LOOKS};
use crate::element::{Calendar, Element};

fn calendar(month: Date, chosen: Option<Date>) -> Element<()> {
    let picked = chosen.map(|_| Rc::new(|_| ()) as Rc<dyn Fn(Date)>);
    let calendar = Element::calendar(Calendar {
        key: "calendar".to_owned(),
        month,
        today: date(2027, 1, 14),
        chosen,
        dates: Dates::default(),
        turned: Rc::new(|_| ()),
        picked,
        entered: None,
    });

    Element::around(16.0, 16.0, Element::card(calendar))
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn the_calendar_is_drawn_in_every_look() {
    let camera = Camera::new();
    let chosen = || calendar(date(2027, 1, 1), Some(date(2027, 1, 22)));

    for look in LOOKS {
        let mut window = camera.window(look, (360, 340), chosen);

        camera.takes("calendar", look, &mut window);
        camera.takes_as_glass("calendar", look, &mut window);
    }

    let look = LOOKS[0];
    let mut window = camera.window(look, (360, 340), || calendar(date(2026, 11, 1), None));

    camera.takes("calendar-only-shown", look, &mut window);

    let mut window = camera.window(look, (360, 340), || {
        calendar(date(2027, 1, 1), Some(date(2027, 1, 14)))
    });

    camera.takes("calendar-today-chosen", look, &mut window);

    let mut window = camera.window(look, (360, 340), chosen);

    Camera::points(&mut window, (100.0, 190.0));
    camera.takes("calendar-pointed", look, &mut window);

    let mut window = camera.window(look, (360, 340), chosen);

    for _ in 0..3 {
        window.types(&KeyEvent::pressed(Key::Tab, Modifiers::NONE));
    }

    camera.takes("calendar-keys", look, &mut window);
}
