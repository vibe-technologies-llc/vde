use std::{rc::Rc, sync::Arc, time::Instant};

use vde_core::{Key, Modifiers};
use vde_wayland::{Pointed, PointerButton};
use vde_widgets::Icon;

use super::{face, point, press};
use crate::{
    album::{Album, Day},
    app::App,
    desk::Desk,
    element::{Branch, Column, Element, Line, Many, Photo, Tone},
    face::Face,
    picking::{Chosen, Pick, Picks},
};

const LANDSCAPE: f32 = 1.5;
const PORTRAIT: f32 = 0.667;

struct Shelf {
    album: Rc<Album>,
    chosen: Rc<Chosen>,
}

#[derive(Default)]
struct Ledger {
    is_unfolded: bool,
    chosen: Rc<Chosen>,
}

#[derive(Clone)]
enum Told {
    Picked(Pick),
    Unfolds,
}

fn album(shapes: &[f32]) -> Rc<Album> {
    let half = shapes.len() / 2;
    let day = |name: &str, count| Day {
        name: name.to_owned(),
        count,
    };

    Rc::new(Album::of(
        vec![
            day("Saturday, 17 October", half),
            day("Sunday, 18 October", shapes.len() - half),
        ],
        Arc::from(shapes),
        90.0,
    ))
}

fn picks(chosen: &Rc<Chosen>) -> Picks<Told> {
    Picks {
        chosen: Rc::clone(chosen),
        has_the_keys: true,
        said: Rc::new(Told::Picked),
        menu: None,
        gives: None,
    }
}

impl App for Shelf {
    type Message = Told;

    fn title(&self) -> String {
        "Shelf".to_owned()
    }

    fn view(&self) -> Element<Told> {
        let chosen = Rc::clone(&self.chosen);

        let many = Many {
            count: self.album.shapes.len(),
            wide: None,
            tall: 90.0,
            is_a_table: false,
            made: Rc::new(move |at| {
                Element::Photo(Box::new(Photo {
                    name: format!("Photo {at}.jpg"),
                    about: String::new(),
                    picture: None,
                    stands_for: None,
                    icon: Icon::Image,
                    tone: Tone::Plain,
                    is_chosen: chosen.holds(at),
                    is_always_named: false,
                    menu: None,
                    flies: None,
                }))
            }),
            picks: Some(picks(&self.chosen)),
            naming: None,
            named: None,
        };

        Element::scrolled("shelf", Element::Album(Rc::clone(&self.album), many))
    }

    fn update(&mut self, told: Told, _: &mut Desk<Told>) {
        if let Told::Picked(pick) = told {
            Rc::make_mut(&mut self.chosen).take(&pick, self.album.shapes.len());
        }
    }
}

impl App for Ledger {
    type Message = Told;

    fn title(&self) -> String {
        "Ledger".to_owned()
    }

    fn view(&self) -> Element<Told> {
        let (is_unfolded, chosen) = (self.is_unfolded, Rc::clone(&self.chosen));

        Element::Many(Many {
            count: if is_unfolded { 3 } else { 2 },
            wide: None,
            tall: 34.0,
            is_a_table: true,
            made: Rc::new(move |at| {
                let is_inside = is_unfolded && at == 1;
                let name =
                    ["Posters", "Poster.png", "To do.txt"][if is_unfolded { at } else { at * 2 }];

                let branch = Branch {
                    name: name.to_owned(),
                    depth: usize::from(is_inside),
                    parent: is_inside.then_some(0),
                    unfolds: (at == 0).then_some((is_unfolded, Told::Unfolds)),
                    tick: None,
                };
                let line = Line {
                    icon: Icon::File,
                    picture: None,
                    side: 20.0,
                    text: name.to_owned(),
                    tone: Tone::Plain,
                    after: None,
                    ends_with: None,
                    columns: vec![Column {
                        text: "8 MB".to_owned(),
                        tone: Tone::Plain,
                        wide: 90.0,
                        is_at_the_end: true,
                    }],
                    is_chosen: chosen.holds(at),
                    means: None,
                    menu: None,
                };

                Element::branching(branch, Element::Line(line).told(name))
            }),
            picks: Some(picks(&self.chosen)),
            naming: None,
            named: None,
        })
    }

    fn update(&mut self, told: Told, _: &mut Desk<Told>) {
        match told {
            Told::Unfolds => self.is_unfolded = !self.is_unfolded,
            Told::Picked(pick) => Rc::make_mut(&mut self.chosen).take(&pick, 3),
        }
    }
}

fn click<A: App>(face: &mut Face<A>, at: (f32, f32)) {
    let now = Instant::now();
    let button = PointerButton::Left;

    point(face, at);
    face.point(Pointed::Pressed { button, at: 0 }, now);
    face.point(Pointed::Released { button }, now);
    face.settle(now);
}

fn shelf(count: usize) -> Face<Shelf> {
    let shapes: Vec<f32> = (0..count)
        .map(|at| if at % 3 == 1 { PORTRAIT } else { LANDSCAPE })
        .collect();

    face(Shelf {
        album: album(&shapes),
        chosen: Rc::default(),
    })
}

fn chosen(face: &Face<Shelf>) -> Vec<usize> {
    face.app.chosen.items().collect()
}

#[test]
fn a_press_on_a_photo_chooses_that_one_whatever_the_shapes_beside_it() {
    let mut face = shelf(12);

    for at in [0, 1, 4] {
        let lies = face.page.lists()[0].1.rect_of(at);

        click(
            &mut face,
            (lies.x + lies.width / 2.0, lies.y + lies.height / 2.0),
        );

        assert_eq!(chosen(&face), [at]);
    }
}

#[test]
fn the_arrows_go_from_photo_to_photo_and_down_into_the_next_day() {
    let mut face = shelf(12);

    press(&mut face, Key::Right, Modifiers::NONE);
    press(&mut face, Key::Right, Modifiers::NONE);

    assert_eq!(chosen(&face), [1]);

    for _ in 0..12 {
        press(&mut face, Key::Down, Modifiers::NONE);
    }

    assert!(chosen(&face)[0] >= 6);

    press(&mut face, Key::End, Modifiers::NONE);

    assert_eq!(chosen(&face), [11]);
}

#[test]
fn photos_whose_shapes_become_known_leave_the_one_under_the_pointer_in_its_place() {
    let mut face = shelf(300);
    let now = Instant::now();

    press(&mut face, Key::End, Modifiers::NONE);
    face.stood.clear();

    let middle = (200.0, 150.0);

    point(&mut face, middle);

    let before = face.page.lists()[0].1.nearest_to(middle);

    face.app.album = album(&vec![PORTRAIT; 300]);
    face.is_stale = true;
    face.settle(now);

    assert_eq!(face.page.lists()[0].1.nearest_to(middle), before);
}

#[test]
fn a_row_of_a_table_unfolds_by_its_sign_and_is_chosen_anywhere_else() {
    let mut face = face(Ledger::default());

    let first = face.page.lists()[0].1.rect_of(0);
    let sign = (first.x + 15.0, first.y + first.height / 2.0);

    click(&mut face, sign);

    assert!(face.app.is_unfolded);
    assert!(face.app.chosen.is_empty());

    let inside = face.page.lists()[0].1.rect_of(1);

    click(&mut face, (inside.x + 90.0, inside.y + 17.0));

    assert_eq!(face.app.chosen.items().collect::<Vec<_>>(), [1]);

    press(&mut face, Key::Left, Modifiers::NONE);

    assert_eq!(face.app.chosen.items().collect::<Vec<_>>(), [0]);

    press(&mut face, Key::Left, Modifiers::NONE);

    assert!(!face.app.is_unfolded);
}
