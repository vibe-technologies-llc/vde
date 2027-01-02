use std::rc::Rc;

use vde_aloud::Role;
use vde_core::Modifiers;
use vde_wayland::{Pointed, PointerButton};

use super::{face, found, point};
use crate::{
    app::App,
    desk::Desk,
    element::Element,
    face::Face,
    grid::GridSaid,
    plane::{Plane, PlaneFit, PlaneMoved, PlaneSpan},
};

#[derive(Default)]
struct Map {
    down: PlaneSpan,
    across: PlaneSpan,
    fits: Vec<PlaneFit>,
    zoomed: Vec<((f32, f32), f32)>,
    said: Vec<GridSaid>,
}

#[derive(Clone, Debug)]
enum Message {
    Said(GridSaid),
    Moved(PlaneMoved),
}

impl App for Map {
    type Message = Message;

    fn title(&self) -> String {
        "Map".to_owned()
    }

    fn view(&self) -> Element<Message> {
        Element::stacked(vec![Element::Plane(Box::new(Plane {
            key: "map".to_owned(),
            name: "The lake".to_owned(),
            across: self.across,
            down: self.down,
            takes_the_keys: true,
            pointer: "default",
            draw: Rc::new(|_, _| {}),
            said: Rc::new(Message::Said),
            moved: Rc::new(Message::Moved),
            menu: None,
        }))])
    }

    fn update(&mut self, message: Message, _: &mut Desk<Message>) {
        match message {
            Message::Said(said) => self.said.push(said),
            Message::Moved(PlaneMoved::Fits(fit)) => self.fits.push(fit),
            Message::Moved(PlaneMoved::Across(across)) => self.across.at = across,
            Message::Moved(PlaneMoved::Down(down)) => self.down.at = down,
            Message::Moved(PlaneMoved::Zoomed { at, notches }) => self.zoomed.push((at, notches)),
        }
    }
}

fn map() -> Face<Map> {
    face(Map {
        down: PlaneSpan {
            at: 0.0,
            most: 5000.0,
        },
        ..Map::default()
    })
}

fn turns_the_wheel(face: &mut Face<Map>, down: f64) {
    let now = std::time::Instant::now();

    face.point(
        Pointed::Scrolled {
            across: 0.0,
            down,
            is_smooth: false,
        },
        now,
    );
    face.settle(now);
}

#[test]
fn a_plane_says_once_how_much_of_it_is_seen() {
    let mut face = map();

    let area = face.page.planes[0].area;

    face.is_stale = true;
    face.settle(std::time::Instant::now());

    assert_eq!(
        face.app.fits,
        [PlaneFit {
            width: area.width,
            height: area.height,
            scale: 1.0,
        }]
    );
}

#[test]
fn a_plane_has_a_bar_only_where_it_reaches_past_what_is_seen() {
    let face = map();
    let laid = face.page.planes[0];

    assert!(laid.down.is_some());
    assert!(laid.across.is_none());
}

#[test]
fn a_pull_on_the_bar_moves_the_plane() {
    let mut face = map();

    let area = face.page.planes[0].area;
    let now = std::time::Instant::now();
    let button = PointerButton::Left;

    point(&mut face, (area.right() - 4.0, area.y + 12.0));
    face.point(Pointed::Pressed { button, at: 0 }, now);
    point(&mut face, (area.right() - 4.0, area.bottom() - 2.0));
    face.point(Pointed::Released { button }, now);

    assert!(face.app.down.at > 2500.0, "{}", face.app.down.at);
}

#[test]
fn the_wheel_scrolls_and_with_control_zooms_where_the_pointer_is() {
    let mut face = map();

    let area = face.page.planes[0].area;

    point(&mut face, (area.x + 50.0, area.y + 60.0));
    turns_the_wheel(&mut face, 3.0);

    assert!(face.app.zoomed.is_empty());
    assert!(
        face.app
            .said
            .iter()
            .any(|said| matches!(said, GridSaid::Wheeled { down, .. } if *down > 0.0))
    );

    face.keys_held = Modifiers::CONTROL;
    turns_the_wheel(&mut face, -3.0);

    assert_eq!(face.app.zoomed, [((50.0, 60.0), 1.0)]);
}

#[test]
fn a_screen_reader_hears_the_name_of_a_plane() {
    let mut face = map();

    assert_eq!(
        found(&mut face, |node| node.role == Role::Canvas)
            .iter()
            .map(|node| node.name.as_str())
            .collect::<Vec<_>>(),
        ["The lake"]
    );
}
