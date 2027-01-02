use std::time::Duration;

use vde_config::{Motion, Movement, Settings};
use vde_wayland::{Pointed, PointerButton};
use vde_widgets::{Icon, Measure, Rect, Shape, mixed};

use super::Film;
use crate::{
    Offscreen,
    app::App,
    desk::Desk,
    element::{Choice, Element, Said as Value, Setting, Spot, Tone},
    sheet::{Body, Fold, Group, Head, Lies, Row, laid},
};

const A_MOMENT: Duration = Duration::from_millis(16);
const LONG: Duration = Duration::from_secs(1);

#[derive(Clone, Debug)]
enum Said {
    Turns(usize),
    Enters(usize),
    Presses(usize),
    Reorders,
}

#[derive(Default)]
struct Parts {
    part: usize,
    entry: usize,
    pressed: Vec<usize>,
    is_reordered: bool,
}

impl App for Parts {
    type Message = Said;

    fn title(&self) -> String {
        "Parts".to_owned()
    }

    fn view(&self) -> Element<Said> {
        const ENTRIES: [&str; 3] = ["First", "Second", "Third"];

        let choices = ["One", "Two", "Three"]
            .into_iter()
            .enumerate()
            .map(|(place, text)| Choice {
                text: text.to_owned(),
                tone: Tone::Plain,
                means: Said::Turns(place),
            })
            .collect();
        let mut entries: Vec<Element<Said>> = ENTRIES
            .into_iter()
            .enumerate()
            .map(|(place, name)| {
                Element::Spot(Spot {
                    is_chosen: place == self.entry,
                    ..Spot::of(Icon::Folder, name, Said::Enters(place))
                })
            })
            .collect();

        if self.is_reordered {
            entries.reverse();
        }

        let (part, entry) = (self.part, self.entry);
        let press = Element::button("Press", Said::Presses(part)).told(format!("Press {part}"));

        Element::column(vec![
            Element::with_one_mark("entries", Element::column(entries)),
            Element::text("The same head"),
            Element::Segmented(choices, Some(part)),
            Element::tab_of(
                "parts",
                (part, part.to_string()),
                Element::row(vec![Element::text(format!("Part {part}")), press]),
            ),
            Element::entry_of(
                "entries",
                (entry, entry.to_string()),
                Element::text(format!("Entry {entry}")),
            ),
        ])
    }

    fn update(&mut self, said: Said, _: &mut Desk<Said>) {
        match said {
            Said::Turns(part) => self.part = part,
            Said::Enters(entry) => self.entry = entry,
            Said::Presses(part) => self.pressed.push(part),
            Said::Reorders => self.is_reordered = !self.is_reordered,
        }
    }
}

fn opened_with(motion: &Motion) -> (Offscreen<Parts>, Film) {
    let window = Offscreen::of(
        Parts::default(),
        &Settings::default(),
        Measure::like(1.0, 8.0, 17.0),
    );
    let mut film = Film::of(motion);

    window.rests(&mut film);
    (window, film)
}

fn opened() -> (Offscreen<Parts>, Film) {
    opened_with(&Motion::default())
}

fn written(shapes: &[Shape], sought: &str) -> Option<(f32, f32)> {
    shapes.iter().find_map(|shape| match shape {
        Shape::Text {
            text, x, y, tint, ..
        } if text == sought => {
            assert_eq!(tint.opacity, 1.0, "{sought}");
            Some((*x, *y))
        }

        _ => None,
    })
}

#[test]
fn another_tab_comes_from_the_side_it_lies_on_and_the_head_stands_still() {
    let (mut window, mut film) = opened();

    let (before, _) = window.goes_on(&mut film, A_MOMENT);
    let rests = written(&before, "Part 0").unwrap();
    let head = written(&before, "The same head");

    for (from, to, side) in [(0, 2, 1.0), (2, 1, -1.0), (1, 0, -1.0)] {
        let mut left = f32::INFINITY;

        window.says(Said::Turns(to));

        for _ in 0..5 {
            let (shapes, is_moving) = window.goes_on(&mut film, A_MOMENT);
            let old = written(&shapes, &format!("Part {from}")).unwrap();
            let new = written(&shapes, &format!("Part {to}")).unwrap();

            assert!(is_moving);
            assert_eq!((old.1, new.1), (rests.1, rests.1));
            assert_eq!(written(&shapes, "The same head"), head);
            assert!((new.0 - old.0) * side > 700.0, "{old:?} {new:?}");
            assert!((new.0 - rests.0) * side < left, "{new:?} {left}");

            left = (new.0 - rests.0) * side;
        }

        let (shapes, is_moving) = window.goes_on(&mut film, LONG);

        assert!(!is_moving);
        assert_eq!(written(&shapes, &format!("Part {to}")), Some(rests));
        assert_eq!(written(&shapes, &format!("Part {from}")), None);
    }
}

#[test]
fn tabs_pressed_one_after_another_go_on_from_where_the_strip_is() {
    const AT_MOST_IN_A_MOMENT: f32 = 400.0;

    let (mut window, mut film) = opened();

    let (before, _) = window.goes_on(&mut film, A_MOMENT);
    let rests = written(&before, "Part 0").unwrap().0;

    window.says(Said::Turns(1));

    let (shapes, _) = window.goes_on(&mut film, 3 * A_MOMENT);
    let first = written(&shapes, "Part 1").unwrap().0;

    window.says(Said::Turns(2));

    let (shapes, _) = window.goes_on(&mut film, A_MOMENT);
    let second = written(&shapes, "Part 1").unwrap().0;
    let beside = written(&shapes, "Part 2").unwrap().0;

    assert!(second < first, "{second} {first}");
    assert!(first - second < AT_MOST_IN_A_MOMENT, "{second} {first}");
    assert!(beside - second > 700.0, "{second} {beside}");

    window.says(Said::Turns(1));

    let (shapes, _) = window.goes_on(&mut film, A_MOMENT);
    let back = written(&shapes, "Part 1").unwrap().0;

    assert!(
        (back - second).abs() < AT_MOST_IN_A_MOMENT,
        "{back} {second}"
    );

    let (shapes, _) = window.goes_on(&mut film, LONG);

    assert_eq!(written(&shapes, "Part 1").unwrap().0, rests);
}

#[test]
fn what_is_pressed_on_the_new_page_counts_from_the_first_picture() {
    let (mut window, mut film) = opened();

    window.says(Said::Turns(1));
    window.goes_on(&mut film, Duration::ZERO);

    let button = window.lies_at("Press 1").unwrap();
    let (x, y) = window.on_the_surface((
        button.x + button.width / 2.0,
        button.y + button.height / 2.0,
    ));
    let button = PointerButton::Left;

    window.points(Pointed::Moved { x, y });
    window.points(Pointed::Pressed { button, at: 1 });
    window.points(Pointed::Released { button });

    assert_eq!(window.app().pressed, [1]);
}

#[test]
fn another_entry_comes_a_short_way_from_where_it_lies_in_the_list_and_alone() {
    let (mut window, mut film) = opened();

    let (before, _) = window.goes_on(&mut film, A_MOMENT);
    let rests = written(&before, "Entry 0").unwrap();

    for (from, to, side) in [(0, 2, 1.0), (2, 1, -1.0)] {
        window.says(Said::Enters(to));

        let (shapes, is_moving) = window.goes_on(&mut film, Duration::ZERO);
        let new = written(&shapes, &format!("Entry {to}")).unwrap();

        assert!(is_moving);
        assert_eq!(written(&shapes, &format!("Entry {from}")), None);
        assert_eq!(new.0, rests.0);
        assert!(
            (1.0..=24.0).contains(&((new.1 - rests.1) * side)),
            "{new:?}"
        );

        let (shapes, _) = window.goes_on(&mut film, LONG);

        assert_eq!(written(&shapes, &format!("Entry {to}")), Some(rests));
    }
}

#[test]
fn another_entry_of_a_list_is_marked_at_once_and_the_mark_of_the_former_one_fades_where_it_is() {
    let (mut window, mut film) = opened();
    let wear = window.face.wears();
    let chosen = mixed(wear.ground, wear.accent, 0.2);

    let marks = |shapes: &[Shape]| -> Vec<(Rect, f32)> {
        shapes
            .iter()
            .filter_map(|shape| match shape {
                Shape::Fill { rect, tint, .. } if tint.colour == chosen && rect.width > 400.0 => {
                    Some((*rect, tint.opacity))
                }

                _ => None,
            })
            .collect()
    };
    let first = marks(&window.goes_on(&mut film, A_MOMENT).0);

    window.says(Said::Enters(2));

    let at_once = marks(&window.goes_on(&mut film, A_MOMENT).0);
    let last = marks(&window.goes_on(&mut film, LONG).0);

    let [(before, faded), (after, full)] = at_once[..] else {
        panic!("{at_once:?}");
    };

    assert_eq!((first.len(), last.len()), (1, 1));
    assert_eq!((before, after), (first[0].0, last[0].0));
    assert!(faded < 1.0);
    assert_eq!(full, 1.0);

    window.says(Said::Reorders);

    let (shapes, is_moving) = window.goes_on(&mut film, Duration::ZERO);

    assert_eq!(marks(&shapes), first);
    assert!(!is_moving);
}

#[test]
fn who_wants_it_calm_has_another_tab_and_another_entry_at_once() {
    let calm = Motion {
        style: Movement::Calm,
        ..Motion::default()
    };
    let still = Motion {
        is_on: false,
        ..Motion::default()
    };

    for motion in [calm, still] {
        let (mut window, mut film) = opened_with(&motion);

        let (before, _) = window.goes_on(&mut film, LONG);

        window.says(Said::Turns(1));
        window.says(Said::Enters(1));

        let (shapes, _) = window.goes_on(&mut film, Duration::ZERO);

        for (old, new) in [("Part 0", "Part 1"), ("Entry 0", "Entry 1")] {
            assert_eq!(written(&shapes, old), None);
            assert_eq!(written(&shapes, new), written(&before, old));
        }
    }
}

struct Unfolds {
    is_open: bool,
}

impl App for Unfolds {
    type Message = bool;

    fn title(&self) -> String {
        "Unfolds".to_owned()
    }

    fn view(&self) -> Element<bool> {
        let below = ["From", "Until", "Color temperature"]
            .into_iter()
            .filter(|_| self.is_open);
        let rows = std::iter::once("Night light")
            .chain(below)
            .map(|name| Element::setting(name, "", Setting::Said(Value::of("20:00")), None))
            .collect();

        Element::scrolled("page", Element::column(vec![Element::Rows(rows)]))
    }

    fn update(&mut self, opens: bool, _: &mut Desk<bool>) {
        self.is_open = opens;
    }
}

#[test]
fn rows_that_come_or_go_are_never_seen_outside_of_their_card() {
    let mut window = Offscreen::of(
        Unfolds { is_open: true },
        &Settings::default(),
        Measure::like(1.0, 8.0, 17.0),
    );
    let mut film = Film::of(&Motion::default());
    let card_colour = window.face.wears().raised;
    let mut pictures_on_the_way = 0;

    window.rests(&mut film);

    for opens in [false, true] {
        window.says(opens);

        for _ in 0..40 {
            let (shapes, is_moving) = window.goes_on(&mut film, A_MOMENT);
            let card = shapes
                .iter()
                .find_map(|shape| match shape {
                    Shape::Fill { rect, tint, .. } if tint.colour == card_colour => Some(*rect),
                    _ => None,
                })
                .unwrap();
            let mut clip: Option<Rect> = None;

            for shape in &shapes {
                match shape {
                    Shape::ClipTo(rect) => clip = *rect,

                    Shape::Text { y, text, .. } if *y > card.bottom() => {
                        let seen_to = clip.map_or(f32::MAX, |clip| clip.bottom());

                        assert!(seen_to <= card.bottom() + 1.0, "{} {opens}", &**text);
                    }

                    _ => {}
                }
            }

            pictures_on_the_way += usize::from(is_moving);
        }
    }

    assert!(pictures_on_the_way > 8);
}

struct Folds {
    open: Option<usize>,
}

impl App for Folds {
    type Message = Option<usize>;

    fn title(&self) -> String {
        "Folds".to_owned()
    }

    fn view(&self) -> Element<Option<usize>> {
        let rows = ["First", "Second", "Third", "Fourth"]
            .into_iter()
            .enumerate()
            .map(|(place, name)| {
                let fold = Fold {
                    key: name.to_owned(),
                    is_open: self.open == Some(place),
                    turned: Some(place).filter(|place| self.open != Some(*place)),
                };
                let below = ["Camera", "Microphone", "Location"].map(|of| {
                    let said = Setting::Said(Value::of("Ask"));

                    Row::of(of, "", Element::setting(of, "", said, None))
                });

                Row::opening(Head::of(name, "", Vec::new()), fold, below.into())
            })
            .collect();

        let group = Group {
            name: "Permissions".to_owned(),
            body: Body::Rows(rows),
            lies: Lies::InACard(None),
        };

        Element::scrolled("page", laid(vec![group]))
    }

    fn update(&mut self, open: Option<usize>, _: &mut Desk<Option<usize>>) {
        self.open = open;
    }
}

#[test]
fn rows_below_one_that_opens_or_closes_go_with_it_and_are_seen_whole_all_the_way() {
    let mut window = Offscreen::of(
        Folds { open: None },
        &Settings::default(),
        Measure::like(1.0, 8.0, 17.0),
    );
    let mut film = Film::of(&Motion::default());

    window.rests(&mut film);

    for open in [Some(0), None] {
        let (before, _) = window.goes_on(&mut film, Duration::ZERO);
        let mut above = ["Second", "Third", "Fourth"].map(|name| lies_whole(&before, name));

        window.says(open);

        for _ in 0..60 {
            let (shapes, _) = window.goes_on(&mut film, A_MOMENT);

            for (name, above) in ["Second", "Third", "Fourth"].into_iter().zip(&mut above) {
                let now = lies_whole(&shapes, name);

                if open.is_some() {
                    assert!(now >= *above - 0.5, "{name}: {above} {now}");
                } else {
                    assert!(now <= *above + 0.5, "{name}: {above} {now}");
                }

                *above = now;
            }
        }
    }
}

fn lies_whole(shapes: &[Shape], sought: &str) -> f32 {
    const TALL: f32 = 12.0;

    let mut clip: Option<Rect> = None;

    for shape in shapes {
        match shape {
            Shape::ClipTo(rect) => clip = *rect,

            Shape::Text { text, y, tint, .. } if &**text == sought => {
                assert_eq!(tint.opacity, 1.0, "{sought}");
                assert!(
                    clip.is_none_or(|clip| clip.y <= *y && *y + TALL <= clip.bottom()),
                    "{sought} at {y} is cut by {clip:?}"
                );

                return *y;
            }

            _ => {}
        }
    }

    panic!("{sought} is gone")
}

struct Glass {
    is_custom: bool,
}

impl App for Glass {
    type Message = bool;

    fn title(&self) -> String {
        "Glass".to_owned()
    }

    fn view(&self) -> Element<bool> {
        let about = if self.is_custom {
            ""
        } else {
            "Shows some of what lies behind"
        };
        let rows = [
            ("Look", about),
            ("Transparency", ""),
            ("Strength", ""),
            ("Noise", ""),
        ]
        .map(|(name, about)| {
            let said = Setting::Said(Value::of("30"));

            Row::of(name, about, Element::setting(name, about, said, None))
        });

        let group = Group {
            name: "Glass".to_owned(),
            body: Body::Rows(rows.into()),
            lies: Lies::InACard(None),
        };

        Element::scrolled("page", laid(vec![group]))
    }

    fn update(&mut self, is_custom: bool, _: &mut Desk<bool>) {
        self.is_custom = is_custom;
    }
}

#[test]
fn rows_stay_seen_while_what_is_told_below_the_name_of_one_comes_and_goes() {
    let mut window = Offscreen::of(
        Glass { is_custom: false },
        &Settings::default(),
        Measure::like(1.0, 8.0, 17.0),
    );
    let mut film = Film::of(&Motion::default());

    window.rests(&mut film);

    for is_custom in [true, false] {
        window.says(is_custom);

        for _ in 0..40 {
            let (shapes, _) = window.goes_on(&mut film, A_MOMENT);

            for name in ["Look", "Transparency", "Strength"] {
                lies_whole(&shapes, name);
            }
        }
    }
}
