use std::{
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use vde_core::{Modifiers, Size};
use vde_wayland::Pointed;
use vde_widgets::{Icon, Rect};

use super::{face, point};
use crate::{
    album::{Album, Day},
    app::App,
    desk::Desk,
    element::{Canvas, Closeness, Element, Flies, Hand, LiesIn, Look, Many, Nearness, Photo, Tone},
    face::Face,
    page::Easel,
};

const SIZE: Size = Size {
    width: 3000,
    height: 2000,
};
const PHOTOS: usize = 12;
const FIFTH: usize = 4;

#[derive(Clone)]
enum Told {
    Opens(usize),
    Leaves,
    Looks(Look),
}

#[derive(Default)]
struct Shelf {
    opened: Option<usize>,
    left: usize,
}

impl Shelf {
    fn folder(&self) -> Element<Told> {
        let days = vec![Day {
            name: "Today".to_owned(),
            count: PHOTOS,
        }];
        let album = Album::of(days, Arc::from([1.5; PHOTOS]), 60.0);

        Element::scrolled(
            "folder",
            Element::Album(
                Rc::new(album),
                Many {
                    count: PHOTOS,
                    wide: None,
                    tall: 60.0,
                    is_a_table: false,
                    made: Rc::new(|at| {
                        Element::Photo(Box::new(Photo {
                            name: at.to_string(),
                            about: String::new(),
                            picture: None,
                            stands_for: None,
                            icon: Icon::Image,
                            tone: Tone::Plain,
                            is_chosen: false,
                            is_always_named: false,
                            menu: None,
                            flies: Some(Flies {
                                key: at.to_string(),
                                halvings: Arc::from([]),
                            }),
                        }))
                    }),
                    picks: None,
                    naming: None,
                    named: None,
                },
            ),
        )
    }
}

impl App for Shelf {
    type Message = Told;

    fn title(&self) -> String {
        "Shelf".to_owned()
    }

    fn view(&self) -> Element<Told> {
        let shown = self.opened.map_or_else(
            || self.folder(),
            |at| {
                Element::Canvas(Canvas {
                    key: "picture".to_owned(),
                    size: SIZE,
                    tall: 0.0,
                    pieces: Rc::from([]),
                    closer: None,
                    under: None,
                    over: None,
                    hand: Hand::Looks(Rc::new(|_| Told::Looks(Look::Fitted))),
                    gives: None,
                    lies_in: Some(Rc::new(LiesIn {
                        key: at.to_string(),
                        leaves: Told::Leaves,
                        seen: self.folder(),
                    })),
                })
            },
        );
        let closeness = Element::Closeness(Box::new(Closeness {
            canvas: "picture".to_owned(),
            is_out: self.opened.is_none(),
            is_small: false,
            leaves: Told::Leaves,
            slid: Rc::new(|along| Told::Looks(Look::Along(along as f32))),
            out_told: "Folder".to_owned(),
            whole_told: "Actual size".to_owned(),
            told: Rc::new(|nearness| {
                let word = match nearness {
                    Nearness::Out => "Folder".to_owned(),
                    Nearness::Fitted => "Fit".to_owned(),
                    Nearness::Percent(share) => format!("{share} %"),
                };

                (word, Rc::new(Vec::new))
            }),
        }));

        Element::stacked(vec![shown, closeness])
    }

    fn update(&mut self, told: Told, desk: &mut Desk<Told>) {
        match told {
            Told::Opens(at) => self.opened = Some(at),

            Told::Leaves => {
                self.left += 1;
                self.opened = None;
            }

            Told::Looks(look) => desk.look("picture", look),
        }
    }
}

fn shelf() -> Face<Shelf> {
    let mut face = face(Shelf::default());

    face.is_still = false;
    face.settle(Instant::now());
    face
}

fn hero_of(face: &Face<Shelf>, at: usize) -> Rect {
    face.page
        .heroes
        .iter()
        .find(|hero| hero.key == at.to_string())
        .unwrap()
        .at
}

fn flown(face: &mut Face<Shelf>, at: usize, from: Instant) -> Vec<Rect> {
    (1..60)
        .map_while(|step| {
            if !face.is_flying() {
                return None;
            }

            let now = from + Duration::from_millis(step * 8);

            face.go_on(now);
            face.settle(now);
            Some(hero_of(face, at))
        })
        .collect()
}

fn easel(face: &Face<Shelf>) -> Easel {
    face.page.easels[0].1.clone()
}

#[test]
fn a_photo_grows_out_of_its_folder_and_shrinks_back_into_its_place() {
    let now = Instant::now();
    let mut face = shelf();

    let tile = hero_of(&face, FIFTH);

    face.say(Told::Opens(FIFTH), now);
    face.settle(now);

    assert!(face.is_flying());

    let inwards = flown(&mut face, FIFTH, now);

    assert!(inwards.len() > 10);
    assert!(inwards.is_sorted_by(|one, next| one.width <= next.width));
    assert!(inwards[0].width < tile.width * 2.0);
    assert_eq!(*inwards.last().unwrap(), easel(&face).picture);

    let later = now + Duration::from_secs(2);

    face.say(Told::Leaves, later);
    face.settle(later);

    let outwards = flown(&mut face, FIFTH, later);

    assert!(outwards.is_sorted_by(|one, next| one.width >= next.width));
    assert_eq!(*outwards.last().unwrap(), tile);
    assert!(face.page.easels.is_empty());
}

#[test]
fn a_photo_turned_back_on_its_way_goes_on_from_where_it_is() {
    let now = Instant::now();
    let halfway = now + Duration::from_millis(120);
    let mut face = shelf();

    face.say(Told::Opens(FIFTH), now);
    face.settle(now);
    face.go_on(halfway);
    face.settle(halfway);

    let there = hero_of(&face, FIFTH);

    face.say(Told::Leaves, halfway);
    face.settle(halfway);

    let begun = hero_of(&face, FIFTH);

    assert!(face.is_flying());
    assert!((begun.width - there.width).abs() < there.width * 0.1);
}

#[test]
fn nothing_flies_when_nothing_is_to_move() {
    let now = Instant::now();
    let mut face = shelf();

    face.is_still = true;
    face.say(Told::Opens(FIFTH), now);
    face.settle(now);

    assert!(!face.is_flying());
    assert_eq!(hero_of(&face, FIFTH), easel(&face).picture);
}

#[test]
fn turning_the_wheel_on_beyond_the_whole_picture_leaves_it_once_it_has_rested() {
    let now = Instant::now();
    let at = |milliseconds| now + Duration::from_millis(milliseconds);
    let wheel = |down| Pointed::Scrolled {
        across: 0.0,
        down,
        is_smooth: false,
    };
    let mut face = shelf();

    face.is_still = true;
    face.say(Told::Opens(FIFTH), now);
    face.settle(now);

    let view = easel(&face).view;

    point(
        &mut face,
        (view.x + view.width / 2.0, view.y + view.height / 2.0),
    );
    face.holds(Modifiers::CONTROL);
    face.point(wheel(-3.0), now);
    face.point(wheel(3.0), at(50));
    face.point(wheel(3.0), at(100));
    face.settle(at(100));

    assert_eq!(face.app.left, 0);
    assert!(easel(&face).is_fitted());

    face.point(wheel(3.0), at(600));
    face.point(wheel(3.0), at(620));

    assert_eq!(face.app.left, 1);
}

#[test]
fn every_place_of_the_zoom_line_is_the_place_its_picture_is_shown_at() {
    let size = |width, height| Size { width, height };

    for size in [size(6000, 4000), size(300, 200)] {
        let view = Rect::new(0.0, 0.0, 960.0, 540.0);
        let easel = Easel::laid("", view, crate::page::Seeing::fitted(size));

        for step in 30..=100 {
            let along = step as f32 / 100.0;
            let seen = Easel::laid("", view, easel.seen_along(along));
            let is_drawn_to_a_stop = (along - easel.stop_of_the_pixels()).abs() < 0.021;

            assert!(
                (seen.along() - along).abs() < if is_drawn_to_a_stop { 0.021 } else { 0.005 },
                "{along} of {size:?} is {}",
                seen.along()
            );
        }
    }
}
