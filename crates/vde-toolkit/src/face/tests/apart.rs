use std::time::Instant;

use vde_core::{Key, Modifiers};
use vde_wayland::{Pointed, PointerButton};
use vde_widgets::{Icon, Question, Rect};

use super::{face, point, press};
use crate::{
    app::App,
    desk::{Desk, Wish},
    element::{Dialog, Element, Leaf, Tone},
    extent::Extent,
    face::Face,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Said {
    Opens(usize),
    Closes,
    Agrees,
    Asks,
    AsksToSave,
    Sure,
    LosesIt,
    Raises,
}

#[derive(Default)]
struct Opening {
    lines: Option<usize>,
    heard: Vec<Said>,
    turned: Vec<bool>,
}

impl App for Opening {
    type Message = Said;

    fn title(&self) -> String {
        "Opening".to_owned()
    }

    fn view(&self) -> Element<Said> {
        Element::column(vec![Element::button("Behind", Said::Agrees)])
    }

    fn dialog(&self) -> Option<Dialog<Said>> {
        self.lines.map(|lines| Dialog {
            title: "Told".to_owned(),
            icon: Icon::Info,
            view: Element::column(
                (0..lines)
                    .map(|line| Element::toned(format!("line {line}"), Tone::Plain))
                    .chain([Element::main_button("Done", Said::Agrees)])
                    .collect(),
            ),
            wide: 320.0,
            tall: 0.0,
            closed: Said::Closes,
        })
    }

    fn leaf(&self, name: &str) -> Option<Leaf<Said>> {
        (name == "naming").then(|| Leaf {
            view: Element::button("Name it", Said::Agrees),
            wide: 300.0,
            tallest: 200.0,
        })
    }

    fn leaf_turned(&mut self, _: &'static str, is_open: bool, _: &mut Desk<Said>) {
        self.turned.push(is_open);
    }

    fn update(&mut self, said: Said, desk: &mut Desk<Said>) {
        self.heard.push(said);

        match said {
            Said::Opens(lines) => self.lines = Some(lines),
            Said::Closes => self.lines = None,
            Said::Raises => desk.raise("naming"),

            Said::Asks => desk.ask(
                Question::new(
                    "Sure?".to_owned(),
                    "It is gone then.".to_owned(),
                    "Yes",
                    Said::Sure,
                )
                .unless_sure(),
            ),

            Said::AsksToSave => desk.ask(
                Question::new(
                    "Save it?".to_owned(),
                    "It is lost otherwise.".to_owned(),
                    "Save",
                    Said::Sure,
                )
                .or_else("Don't save", Said::LosesIt),
            ),

            Said::Agrees | Said::Sure | Said::LosesIt => {}
        }
    }
}

fn opening(said: Said) -> Face<Opening> {
    let mut face = face(Opening::default());

    face.stands_its_dialogs_apart();
    face.say(said, Instant::now());

    assert!(face.wants_a_window_for_its_dialog());

    face.dialog_stands_apart();
    face.settle(Instant::now());
    face
}

fn clicks(face: &mut Face<Opening>, at: (f32, f32)) {
    let button = PointerButton::Left;

    point(face, at);
    face.point(Pointed::Pressed { button, at: 0 }, Instant::now());
    face.point(Pointed::Released { button }, Instant::now());
}

#[test]
fn a_dialog_fills_a_window_of_its_own_and_the_one_behind_it_stays_as_it_was() {
    let mut alone = face(Opening::default());

    alone.stands_its_dialogs_apart();
    alone.settle(Instant::now());

    let (before, extent) = (alone.shapes.clone(), alone.extent);
    let mut face = opening(Said::Opens(3));

    assert_eq!(face.extent.width, 320);
    assert!(face.extent.height < extent.height);
    assert!(face.page.targets.iter().all(|target| {
        let window = Rect::new(0.0, 0.0, 320.0, face.extent.height as f32);

        target.rect.shared_with(&window) == target.rect
    }));

    face.turn_around();

    assert_eq!(face.shapes, before);
    assert_eq!(face.extent, extent);

    face.turn_around();
    face.say(Said::Closes, Instant::now());

    assert!(!face.wants_a_window_for_its_dialog());

    face.dialog_is_gone();
    face.settle(Instant::now());

    assert_eq!(face.shapes, before);
    assert_eq!(face.extent, extent);
}

#[test]
fn a_dialog_wants_the_height_of_what_it_holds_and_no_more_than_the_screen_has() {
    let mut face = opening(Said::Opens(3));

    let (_, low) = face.size_the_dialog_wants().unwrap();

    face.say(Said::Opens(9), Instant::now());
    face.settle(Instant::now());

    let (_, high) = face.size_the_dialog_wants().unwrap();

    assert!(high > low);
    assert_eq!(face.extent.height, low, "it grows from where it is");

    let top = |face: &Face<Opening>| face.page.view.y;
    let before = top(&face);

    face.dialog_is_sized((320, (low + high) / 2), Instant::now());

    assert_eq!(top(&face), before);
    assert_eq!(face.page.most, 0.0, "nothing is scrolled while it grows");

    face.is_no_taller_than(Some(low));
    face.settle(Instant::now());

    assert_eq!(face.size_the_dialog_wants(), Some((320, low)));
    assert!(face.page.most > 0.0);
}

#[test]
fn a_dialog_is_carried_by_its_bar_as_any_window_and_closed_with_escape() {
    let mut face = opening(Said::Opens(2));

    face.wishes();
    clicks(&mut face, (160.0, 10.0));

    assert!(matches!(face.wishes().as_slice(), [Wish::Move]));

    press(&mut face, Key::Escape, Modifiers::NONE);

    assert_eq!(face.app.heard.last(), Some(&Said::Closes));
}

#[test]
fn enter_does_the_main_button_of_a_dialog() {
    let mut face = opening(Said::Opens(2));

    press(&mut face, Key::Enter, Modifiers::NONE);

    assert_eq!(face.app.heard.last(), Some(&Said::Agrees));
}

#[test]
fn a_question_stands_in_a_window_and_is_answered_there() {
    for (key, heard) in [
        (Key::Enter, Said::Asks),
        (Key::Escape, Said::Asks),
        (Key::Letter('y'), Said::Sure),
    ] {
        let mut face = opening(Said::Asks);

        press(&mut face, key, Modifiers::NONE);

        assert_eq!(face.app.heard.last(), Some(&heard), "{key:?}");
        assert!(!face.wants_a_window_for_its_dialog());
    }

    let mut face = opening(Said::Asks);

    let yes = face.page.targets[1].rect;

    clicks(&mut face, (yes.x + 2.0, yes.y + 2.0));

    assert_eq!(face.app.heard.last(), Some(&Said::Sure));
    assert!(!face.wants_a_window_for_its_dialog());

    let mut face = opening(Said::Asks);

    press(&mut face, Key::Right, Modifiers::NONE);
    press(&mut face, Key::Enter, Modifiers::NONE);

    assert_eq!(face.app.heard.last(), Some(&Said::Sure));
}

#[test]
fn a_question_has_no_cross_is_carried_by_any_empty_place_and_goes_another_way_at_its_left() {
    let mut face = opening(Said::AsksToSave);

    let answers: Vec<Rect> = face.page.targets.iter().map(|target| target.rect).collect();

    assert_eq!(answers.len(), 3);
    assert!(answers.is_sorted_by(|before, after| before.right() < after.x));
    assert!(answers.iter().all(|answer| answer.y == answers[0].y));
    assert!(answers[0].x < 20.0);

    for empty in [(200.0, 12.0), (answers[1].x - 20.0, answers[1].y + 4.0)] {
        clicks(&mut face, empty);

        assert_eq!(face.wishes(), [Wish::Move]);
    }

    clicks(&mut face, (answers[0].x + 20.0, answers[0].y + 4.0));

    assert_eq!(face.app.heard, [Said::AsksToSave, Said::LosesIt]);
}

#[test]
fn a_question_about_a_dialog_gives_it_its_window_back() {
    let mut face = opening(Said::Opens(2));

    let before = face.page.targets.len();

    face.say(Said::Asks, Instant::now());
    face.settle(Instant::now());

    assert!(face.wants_a_window_for_its_dialog());

    press(&mut face, Key::Escape, Modifiers::NONE);
    face.settle(Instant::now());

    assert!(face.wants_a_window_for_its_dialog());
    assert_eq!(face.app.lines, Some(2));
    assert_eq!(face.page.targets.len(), before);
}

#[test]
fn a_leaf_that_hangs_at_nothing_stands_in_a_window() {
    let mut face = opening(Said::Raises);

    assert_eq!(face.app.turned, [true]);
    assert!(face.to_raise().is_none());

    press(&mut face, Key::Escape, Modifiers::NONE);

    assert_eq!(face.app.turned, [true, false]);
    assert!(!face.wants_a_window_for_its_dialog());
}

#[test]
fn the_window_behind_a_dialog_hears_of_its_own_size() {
    let mut face = opening(Said::Opens(2));

    let dialog = face.extent;

    face.turn_around();

    let extent = Extent {
        width: 900,
        ..face.extent
    };

    face.fits(extent, None);
    face.turn_around();
    face.settle(Instant::now());

    assert_eq!(face.extent, dialog);

    face.turn_around();

    assert_eq!(face.extent, extent);
}
