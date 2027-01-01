use std::{
    rc::Rc,
    time::{Duration, Instant},
};

use vde_aloud::{Act, Node, Role};
use vde_core::{Key, Modifiers};
use vde_wayland::{LINES_A_NOTCH, Pointed, PointerButton};
use vde_widgets::{Number, Rect};

use super::{face, found, middle, point, press};
use crate::{
    app::App,
    desk::Desk,
    element::{Element, Setting},
    face::Face,
    page::{Deed, Field},
};

struct Counter {
    copies: f64,
    told: Vec<f64>,
}

impl Default for Counter {
    fn default() -> Self {
        Self {
            copies: 50.0,
            told: Vec::new(),
        }
    }
}

impl App for Counter {
    type Message = f64;

    fn title(&self) -> String {
        "Counter".to_owned()
    }

    fn view(&self) -> Element<f64> {
        let number = Number {
            value: self.copies,
            least: 10.0,
            most: 200.0,
            step: 1.0,
            unit: "%",
            is_whole: false,
            is_slid: false,
            is_said_at_the_end: false,
        };

        Element::column(vec![
            Element::spinner(
                "copies",
                "Copies",
                Number {
                    unit: "",
                    is_whole: true,
                    ..number
                },
                |copies| copies,
            ),
            Element::button("Elsewhere", 0.0),
        ])
    }

    fn update(&mut self, copies: f64, _: &mut Desk<f64>) {
        self.told.push(copies);

        if copies > 0.0 {
            self.copies = copies;
        }
    }
}

fn counter() -> Face<Counter> {
    face(Counter::default())
}

fn written(face: &mut Face<Counter>) -> String {
    face.settle(Instant::now());

    match face.fields.get("copies") {
        Some(Field::Plain(field)) => field.text.clone(),
        _ => String::new(),
    }
}

fn types(face: &mut Face<Counter>, text: &str) {
    for letter in text.chars() {
        press(face, Key::Letter(letter), Modifiers::NONE);
        face.settle(Instant::now());
    }
}

fn lies(face: &Face<Counter>, wanted: impl Fn(&Deed<f64>) -> bool) -> Rect {
    face.page
        .targets
        .iter()
        .find(|target| wanted(&target.deed))
        .unwrap()
        .rect
}

#[test]
fn a_number_is_typed_over_and_said_as_soon_as_it_is_one_that_fits() {
    let mut face = counter();

    press(&mut face, Key::Tab, Modifiers::NONE);
    face.settle(Instant::now());
    types(&mut face, "1");

    assert_eq!(written(&mut face), "1");
    assert!(face.app.told.is_empty(), "1 is less than the least");

    types(&mut face, "5");

    assert_eq!(face.app.copies, 15.0);
    assert_eq!(written(&mut face), "15");

    types(&mut face, "00");

    assert_eq!(face.app.copies, 200.0);
    assert_eq!(written(&mut face), "1500");

    press(&mut face, Key::Enter, Modifiers::NONE);

    assert_eq!(written(&mut face), "200");
}

#[test]
fn what_makes_no_number_goes_back_when_the_field_is_left() {
    let mut face = counter();

    press(&mut face, Key::Tab, Modifiers::NONE);
    face.settle(Instant::now());
    types(&mut face, "3");
    press(&mut face, Key::Enter, Modifiers::NONE);

    assert_eq!(face.app.copies, 10.0, "entering takes the nearest");

    types(&mut face, "x");
    press(&mut face, Key::Tab, Modifiers::NONE);

    assert_eq!(written(&mut face), "10");
    assert_eq!(face.app.told, [10.0]);
}

#[test]
fn the_arrows_and_the_pages_step_the_number() {
    let mut face = counter();

    press(&mut face, Key::Tab, Modifiers::NONE);
    press(&mut face, Key::Up, Modifiers::NONE);
    face.settle(Instant::now());
    press(&mut face, Key::PageUp, Modifiers::NONE);
    face.settle(Instant::now());
    press(&mut face, Key::Down, Modifiers::NONE);

    assert_eq!(face.app.told, [51.0, 61.0, 60.0]);
    assert_eq!(written(&mut face), "60");
}

#[test]
fn the_signs_step_while_held_and_the_wheel_steps_too() {
    let mut face = counter();

    let more = lies(&face, |deed| matches!(deed, Deed::Repeat(51.0)));
    let now = Instant::now();
    let after = |millis| now + Duration::from_millis(millis);
    let button = PointerButton::Left;

    point(&mut face, middle(more));
    face.point(Pointed::Pressed { button, at: 0 }, now);
    face.settle(now);
    face.go_on(after(400));
    face.point(Pointed::Released { button }, after(401));

    assert_eq!(face.app.told, [51.0, 52.0]);

    face.point(
        Pointed::Scrolled {
            across: 0.0,
            down: LINES_A_NOTCH,
            is_smooth: false,
        },
        after(500),
    );

    assert_eq!(face.app.copies, 51.0);
}

#[test]
fn a_sign_that_can_go_no_further_cannot_be_pressed() {
    let face = face(Counter {
        copies: 10.0,
        ..Counter::default()
    });
    let signs = face
        .page
        .targets
        .iter()
        .filter(|target| matches!(target.deed, Deed::Repeat(_)))
        .count();

    assert_eq!(signs, 1);
}

#[test]
fn a_spinner_is_told_with_its_amount_and_can_be_set() {
    let mut face = counter();

    let spinners = found(&mut face, |node: &Node| node.role == Role::SpinButton);
    let amount = spinners[0].amount.clone().unwrap();

    assert_eq!(spinners.len(), 1);
    assert_eq!(spinners[0].name, "Copies");
    assert_eq!((amount.now, amount.least, amount.most), (50.0, 10.0, 200.0));

    let heard = face.heard(true);
    let spinner = heard.does[&spinners[0].id];

    face.does(spinner, Act::Set(120.0), Instant::now());

    assert_eq!(face.app.copies, 120.0);
    assert_eq!(written(&mut face), "120");
}

struct Speeds([f64; 2]);

impl App for Speeds {
    type Message = (usize, f64);

    fn title(&self) -> String {
        "Speeds".to_owned()
    }

    fn view(&self) -> Element<(usize, f64)> {
        let speed = |which: usize, group: &str| {
            let control = Setting::Slider {
                of: String::new(),
                number: Number {
                    value: self.0[which],
                    least: -1.0,
                    most: 1.0,
                    step: 0.01,
                    unit: "%",
                    is_whole: false,
                    is_slid: true,
                    is_said_at_the_end: false,
                },
                slid: Rc::new(move |value| (which, value)),
            };

            Element::setting("Pointer speed", "", control, None).told_apart_by(group)
        };

        Element::column(vec![speed(0, "Mouse"), speed(1, "Touchpad")])
    }

    fn update(&mut self, (which, value): (usize, f64), _: &mut Desk<(usize, f64)>) {
        self.0[which] = value;
    }
}

#[test]
fn a_press_on_the_number_of_a_slider_chooses_it_whole_and_only_that_one_is_typed_over() {
    let mut face = face(Speeds([0.0, 0.0]));
    let now = Instant::now();

    face.settle(now);

    let second = face
        .page
        .targets
        .iter()
        .filter(|target| matches!(target.deed, Deed::Type { .. }))
        .nth(1)
        .unwrap()
        .rect;

    point(&mut face, middle(second));
    face.point(
        Pointed::Pressed {
            button: PointerButton::Left,
            at: 0,
        },
        now,
    );
    face.point(
        Pointed::Released {
            button: PointerButton::Left,
        },
        now,
    );
    face.settle(now);

    let chosen = |face: &Face<Speeds>| {
        face.fields
            .values()
            .filter_map(|field| match field {
                Field::Plain(written) => written.selected_text().map(str::to_owned),
                Field::Secret(_) => None,
            })
            .collect::<Vec<_>>()
    };

    assert_eq!(chosen(&face), ["0"]);

    for letter in ['3', '5'] {
        press(&mut face, Key::Letter(letter), Modifiers::NONE);
        face.settle(now);
    }

    assert_eq!(face.app.0, [0.0, 0.35]);
}
