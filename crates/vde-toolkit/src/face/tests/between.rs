use std::rc::Rc;

use vde_core::{Key, Modifiers, Rgb};
use vde_wayland::PointerButton;
use vde_widgets::{Icon, Rect, Shape};

use super::{click, face, middle, press};
use crate::{
    app::App,
    desk::Desk,
    element::{Area, Element, Ground, Way, Wide},
    face::Face,
    widgets::Entry,
};

const LEFT: f32 = 120.0;
const RIGHT: f32 = 180.0;

struct Larder {
    has_a_left: bool,
    has_a_right: bool,
    chosen: usize,
    told: Vec<usize>,
}

impl App for Larder {
    type Message = usize;

    fn title(&self) -> String {
        "Larder".to_owned()
    }

    fn view(&self) -> Element<usize> {
        let side = |key: &str, wide| {
            Element::from(Area {
                ground: Ground::Bar,
                wide: Wide::Fixed(wide),
                ..Area::of(key, Element::scrolled(key, Element::text(key)))
            })
        };
        let shelf = |at: usize| {
            let chosen = self.chosen;
            let about = format!("About {at} of {chosen}");

            Element::from(Area {
                least: 30.0,
                is_chosen: at == chosen,
                means: Some(at),
                menu: Some(Rc::new(move || {
                    vec![vec![Entry {
                        means: 90 + at,
                        icon: Icon::Blank,
                        text: about.clone(),
                        about: String::new(),
                        chords: Vec::new(),
                        marked: None,
                    }]]
                })),
                ..Area::of(format!("shelf {at}"), Element::text(format!("Shelf {at}")))
            })
            .chosen_by_its_menu(at)
        };
        let page = Area::of("page", Element::stacked((0..3).map(shelf).collect()));

        let parts = self
            .has_a_left
            .then(|| side("left", LEFT))
            .into_iter()
            .chain([page.into()])
            .chain(self.has_a_right.then(|| side("right", RIGHT)))
            .collect();

        Element::Several(Way::Joined, parts)
    }

    fn update(&mut self, message: usize, _: &mut Desk<usize>) {
        self.told.push(message);
        self.chosen = message;
    }
}

fn larder(has_a_left: bool, has_a_right: bool) -> Face<Larder> {
    face(Larder {
        has_a_left,
        has_a_right,
        chosen: 0,
        told: Vec::new(),
    })
}

fn lies(face: &Face<Larder>, area: &str) -> Rect {
    face.page
        .areas
        .iter()
        .find(|placed| placed.key == area)
        .unwrap()
        .rect
}

fn corners(face: &Face<Larder>, colour: Rgb) -> Vec<Rect> {
    face.shapes
        .iter()
        .filter_map(|shape| match shape {
            Shape::Border {
                rect, tint, radius, ..
            } if tint.colour == colour && *radius == 10.0 => Some(*rect),
            _ => None,
        })
        .collect()
}

fn lines_along_the_top(face: &Face<Larder>, colour: Rgb) -> Vec<(f32, f32)> {
    let top = lies(face, "page").y;

    face.shapes
        .iter()
        .filter_map(|shape| match shape {
            Shape::Fill { rect, tint, .. }
                if tint.colour == colour && rect.y == top && rect.height == 1.0 =>
            {
                Some((rect.x, rect.right()))
            }

            _ => None,
        })
        .collect()
}

#[test]
fn a_page_between_two_sides_is_round_at_both_and_its_line_ends_where_they_begin() {
    let both = larder(true, true);
    let line = both.wears().line;
    let page = lies(&both, "page");

    assert_eq!(corners(&both, line).len(), 2);
    assert!(
        lines_along_the_top(&both, line)
            .iter()
            .all(|(begins, ends)| *begins == page.x + 9.0 && *ends == page.right() - 9.0)
    );

    for (has_a_left, has_a_right) in [(true, false), (false, true)] {
        let one = larder(has_a_left, has_a_right);
        let page = lies(&one, "page");
        let begins = if has_a_left { page.x + 9.0 } else { page.x };
        let ends = if has_a_right {
            page.right() - 9.0
        } else {
            page.right()
        };

        assert_eq!(corners(&one, line).len(), 1);
        assert_eq!(lines_along_the_top(&one, line), [(begins, ends)]);
    }
}

#[test]
fn a_right_click_chooses_what_its_menu_is_of_before_the_menu_opens() {
    let mut face = larder(true, true);

    let second = middle(lies(&face, "shelf 1"));

    click(&mut face, second, PointerButton::Right);

    assert_eq!(face.app.told, [1]);

    press(&mut face, Key::Down, Modifiers::NONE);
    press(&mut face, Key::Enter, Modifiers::NONE);

    assert_eq!(face.app.told, [1, 91]);

    let first = middle(lies(&face, "shelf 0"));

    click(&mut face, first, PointerButton::Left);

    assert_eq!(face.app.told, [1, 91, 0]);
}
