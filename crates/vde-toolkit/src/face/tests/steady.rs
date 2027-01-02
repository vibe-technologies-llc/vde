use std::{rc::Rc, time::Duration};

use vde_config::Settings;
use vde_core::{Key, KeyEvent, Modifiers};
use vde_wayland::{Pointed, PointerButton};
use vde_widgets::{Icon, Measure, Rect, Shape};

use crate::{
    app::App,
    desk::Desk,
    element::{Aside, Element, Frame, Spot},
    offscreen::{Film, Offscreen},
    sheet,
};

const PAGES: [&str; 3] = ["Sound", "Keyboard", "Network"];

#[derive(Clone)]
enum Said {
    Sought(String),
    Turned(usize),
    Widened,
}

#[derive(Default)]
struct Pages {
    sought: String,
    shown: usize,
    turned: usize,
}

impl App for Pages {
    type Message = Said;

    fn title(&self) -> String {
        "Pages".to_owned()
    }

    fn page(&self) -> String {
        PAGES[self.shown].to_owned()
    }

    fn view(&self) -> Element<Said> {
        let search = sheet::search("sought", &self.sought, "Search", Said::Sought);
        let pages = PAGES.iter().enumerate().map(|(at, name)| {
            Element::Spot(Spot {
                is_chosen: at == self.shown,
                ..Spot::of(Icon::Settings, *name, Said::Turned(at))
            })
        });

        Element::framed(Frame {
            aside: Some(Aside {
                foot: None,
                is_a_rail: false,
                view: Element::stacked(vec![
                    search,
                    Element::scrolled("pages", Element::column(pages.collect())),
                ]),
                wide: None,
                resized: Rc::new(|_| Said::Widened),
            }),
            head: None,
            body: Element::turning(
                PAGES[self.shown],
                Element::button(format!("On {}", PAGES[self.shown]), Said::Widened),
            ),
            foot: None,
        })
    }

    fn update(&mut self, said: Said, _: &mut Desk<Said>) {
        match said {
            Said::Sought(sought) => self.sought = sought,

            Said::Turned(at) => {
                self.shown = at;
                self.turned += 1;
            }

            Said::Widened => {}
        }
    }
}

fn opened() -> (Offscreen<Pages>, Film) {
    let settings = Settings::default();
    let mut window = Offscreen::of(Pages::default(), &settings, Measure::like(1.0, 8.0, 17.0));
    let mut film = Film::of(&settings.motion);

    window.is_sized(800, 500);
    window.rests(&mut film);
    (window, film)
}

fn place_of(window: &Offscreen<Pages>, name: &str) -> Rect {
    window
        .shapes()
        .iter()
        .find_map(|shape| match shape {
            Shape::Text { x, y, text, .. } if text == name => Some(Rect::new(*x, *y, 1.0, 1.0)),
            _ => None,
        })
        .unwrap()
}

fn the_search(shapes: &[Shape]) -> Vec<Shape> {
    const AS_HIGH_AS_A_FIELD: f32 = 40.0;
    const BELOW_THE_TITLE_BAR: f32 = 34.0;

    let (_, top) = shapes
        .iter()
        .find_map(|shape| match shape {
            Shape::Icon { rect, icon, .. } if *icon == Icon::Search => Some((rect.x, rect.y)),
            _ => None,
        })
        .unwrap();
    let is_within = |rect: &Rect| {
        rect.height < AS_HIGH_AS_A_FIELD
            && rect.y >= BELOW_THE_TITLE_BAR
            && rect.y < top + AS_HIGH_AS_A_FIELD / 2.0
            && rect.bottom() > top
    };

    shapes
        .iter()
        .filter(|shape| match shape {
            Shape::Fill { rect, .. }
            | Shape::Light { rect, .. }
            | Shape::Border { rect, .. }
            | Shape::Icon { rect, .. } => is_within(rect),
            _ => false,
        })
        .cloned()
        .collect()
}

fn click(window: &mut Offscreen<Pages>, name: &str, mut looks: impl FnMut(&Offscreen<Pages>)) {
    let button = PointerButton::Left;
    let place = place_of(window, name);
    let (x, y) = window.on_the_surface((place.x + 4.0, place.y + 4.0));

    for pointed in [
        Pointed::Moved { x, y: y + 1.0 },
        Pointed::Moved { x, y },
        Pointed::Pressed { button, at: 0 },
        Pointed::Released { button },
    ] {
        window.points(pointed);
        looks(window);
    }
}

fn strikes(window: &mut Offscreen<Pages>, key: Key) {
    let text = match key {
        Key::Letter(letter) => letter.to_string(),
        _ => String::new(),
    };

    window.types(&KeyEvent {
        text,
        ..KeyEvent::pressed(key, Modifiers::NONE)
    });
}

#[test]
fn a_search_looks_the_same_in_every_frame_of_a_press_on_a_page_beside_it() {
    const A_FRAME: Duration = Duration::from_millis(8);
    const FRAMES: usize = 30;

    let (mut window, mut film) = opened();

    let (shapes, _) = window.goes_on(&mut film, Duration::ZERO);
    let before = the_search(&shapes);

    assert!(
        before
            .iter()
            .any(|shape| matches!(shape, Shape::Border { .. }))
    );

    for name in ["Keyboard", "Network", "Network", "On Network", "Sound"] {
        click(&mut window, name, |window| {
            for frame in 0..FRAMES {
                let by = if frame == 0 { Duration::ZERO } else { A_FRAME };
                let (shapes, _) = window.goes_on(&mut film, by);

                assert_eq!(the_search(&shapes), before, "{name}, {frame}");
            }
        });
    }

    assert_eq!(window.app().turned, 4);
}

#[test]
fn the_keys_go_on_from_what_was_pressed_and_letters_go_to_the_search() {
    let (mut window, _) = opened();

    click(&mut window, "Sound", |_| {});
    strikes(&mut window, Key::Down);
    strikes(&mut window, Key::Enter);

    assert_eq!(window.app().shown, 1);

    let (mut window, _) = opened();

    for key in [Key::Enter, Key::Letter(' ')] {
        let turned = window.app().turned;

        click(&mut window, "Sound", |_| {});
        strikes(&mut window, key);

        assert_eq!(window.app().turned, turned + 2, "{key:?}");

        window.says(Said::Turned(1));
        window.says(Said::Turned(0));
        click(&mut window, "Search", |_| {});
    }

    click(&mut window, "Sound", |_| {});

    for letter in "so on".chars() {
        strikes(&mut window, Key::Letter(letter));
    }

    assert_eq!(window.app().sought, "so on");
}
