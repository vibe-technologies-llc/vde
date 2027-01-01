use std::time::Instant;

use vde_aloud::{Bounds, Node, Role};
use vde_wayland::{Pointed, SCALE_ONE};
use vde_widgets::{Entry, Icon, Measure, Rect};

use super::{face, found, middle};
use crate::{
    app::App,
    desk::Desk,
    element::{Element, Leaf},
    face::Face,
};

#[derive(Clone)]
enum Asked {
    Leaf,
    Menu,
    Pressed,
}

struct Shop;

impl App for Shop {
    type Message = Asked;

    fn title(&self) -> String {
        "Shop".to_owned()
    }

    fn view(&self) -> Element<Asked> {
        Element::column(vec![
            Element::button("Shelf", Asked::Pressed).raises("leaf"),
            Element::button("Counter", Asked::Pressed),
        ])
    }

    fn leaf(&self, name: &str) -> Option<Leaf<Asked>> {
        let goods = (0..30)
            .map(|place| Element::button(format!("Good {place}"), Asked::Pressed))
            .collect();

        (name == "leaf").then(|| Leaf {
            view: Element::column(vec![
                Element::sideways("strip", Element::row(goods)),
                Element::button("Till", Asked::Pressed),
            ]),
            wide: 300.0,
            tallest: 400.0,
        })
    }

    fn update(&mut self, message: Asked, desk: &mut Desk<Asked>) {
        match message {
            Asked::Leaf => desk.raise("leaf"),
            Asked::Pressed => {}

            Asked::Menu => desk.offer_at(
                vec![vec![Entry {
                    means: Asked::Pressed,
                    icon: Icon::Open,
                    text: "Open".to_owned(),
                    about: String::new(),
                    chords: Vec::new(),
                    marked: None,
                }]],
                (60, 60),
            ),
        }
    }
}

fn with_raised(asked: Asked, scale: u32) -> Face<Shop> {
    let now = Instant::now();
    let factor = scale as f32 / SCALE_ONE as f32;
    let mut face = face(Shop);

    face.raises_menus = true;
    face.say(asked, now);
    face.settle(now);
    face.risen_scaled(scale, Measure::like(factor, 8.0 * factor, 17.0 * factor));
    face.is_put(Rect::new(
        40.0 * factor,
        80.0 * factor,
        300.0 * factor,
        200.0 * factor,
    ));
    face.settle(now);
    face
}

fn bounds_of(face: &mut Face<Shop>, name: &str) -> Bounds {
    let named: Vec<Node> = found(face, |node| node.name == name);

    assert_eq!(named.len(), 1, "{name}");
    named[0].bounds
}

fn are_the_same_place(one: Bounds, other: Bounds) -> bool {
    const OF_ROUNDING: i32 = 2;

    [
        (one.x, other.x),
        (one.y, other.y),
        (one.width, other.width),
        (one.height, other.height),
    ]
    .into_iter()
    .all(|(one, other)| (one - other).abs() <= OF_ROUNDING)
}

#[test]
fn what_is_raised_on_a_screen_of_another_scale_is_scrolled_sideways_as_far_as_it_looks() {
    let scrolled_by = |scale: u32| {
        let now = Instant::now();
        let mut face = with_raised(Asked::Leaf, scale);

        let strip = face
            .page
            .regions
            .iter()
            .find(|region| region.is_sideways)
            .unwrap()
            .view;

        face.pointed = Some(middle(strip));
        face.point(
            Pointed::Scrolled {
                across: 2.0,
                down: 0.0,
                is_smooth: true,
            },
            now,
        );
        face.settle(now);
        face.page
            .regions
            .iter()
            .find(|region| region.is_sideways)
            .unwrap()
            .scrolled
    };
    let as_the_window = scrolled_by(SCALE_ONE);
    let twice_as_dense = scrolled_by(2 * SCALE_ONE);

    assert!(as_the_window > 0.0);
    assert!((twice_as_dense - 2.0 * as_the_window).abs() < 1.0);
}

#[test]
fn a_screen_reader_is_told_where_things_lie_when_a_popup_has_another_scale_than_its_window() {
    let counter = bounds_of(&mut face(Shop), "Counter");

    for scale in [SCALE_ONE, 2 * SCALE_ONE] {
        let mut with_a_menu = with_raised(Asked::Menu, scale);

        assert_eq!(bounds_of(&mut with_a_menu, "Counter"), counter);

        let line = bounds_of(&mut with_a_menu, "Open");

        assert!((40..340).contains(&line.x) && (80..280).contains(&line.y));
    }

    let [as_the_window, twice_as_dense] = [SCALE_ONE, 2 * SCALE_ONE].map(|scale| {
        let mut with_a_leaf = with_raised(Asked::Leaf, scale);

        bounds_of(&mut with_a_leaf, "Till")
    });

    assert!(are_the_same_place(as_the_window, twice_as_dense));

    let title = |face: &mut Face<Shop>| found(face, |node| node.role == Role::ToolBar)[0].bounds;

    assert_eq!(
        title(&mut with_raised(Asked::Leaf, 2 * SCALE_ONE)),
        title(&mut face(Shop))
    );
}
