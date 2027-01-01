use std::time::{Duration, Instant};

use vde_aloud::{Node, State};
use vde_config::Settings;
use vde_core::{Key, KeyEvent, Modifiers, Stroke};
use vde_wayland::{Pointed, PointerButton};
use vde_widgets::{Entry, Icon, Measure, Rect};

use super::{MAY_REST_ON_THE_WAY, OPENS_AFTER, heads_for};
use crate::{app::App, desk::Desk, element::Element, face::Face};

#[derive(Clone, Debug, PartialEq)]
enum Said {
    Offers(&'static str),
    Did(&'static str),
}

#[derive(Default)]
struct Trees {
    asked: Vec<&'static str>,
    did: Vec<&'static str>,
    answers_later: bool,
}

impl App for Trees {
    type Message = Said;

    fn title(&self) -> String {
        "Trees".to_owned()
    }

    fn view(&self) -> Element<Said> {
        Element::text("Nothing")
    }

    fn update(&mut self, said: Said, desk: &mut Desk<Said>) {
        match said {
            Said::Did(what) => self.did.push(what),

            Said::Offers(what) => {
                self.asked.push(what);

                if !self.answers_later {
                    desk.offer(below(what));
                }
            }
        }
    }
}

struct Trial {
    face: Face<Trees>,
    now: Instant,
}

impl Trial {
    fn with_a_menu_at(at: (i32, i32)) -> Self {
        let mut trial = Self {
            face: Face::new(
                Trees::default(),
                &Settings::default(),
                Desk::default(),
                Measure::like(1.0, 8.0, 17.0),
            ),
            now: Instant::now(),
        };

        trial.face.settle(trial.now);
        trial.face.desk.offer_at(
            vec![
                vec![does("Close"), leads_on("Snap"), leads_on("Move")],
                vec![does("Rules")],
            ],
            at,
        );
        trial.face.take_back(trial.now);
        trial.face.settle(trial.now);
        trial
    }

    fn shown(&self) -> Vec<Vec<String>> {
        (0..)
            .map_while(|level| self.face.menu_at(level))
            .map(|menu| menu.texts().map(str::to_owned).collect())
            .collect()
    }

    fn levels(&self) -> usize {
        self.shown().len()
    }

    fn first_rows(&self) -> Vec<String> {
        self.shown()
            .into_iter()
            .map(|texts| texts[0].clone())
            .collect()
    }

    fn marked(&self, level: usize) -> Option<usize> {
        self.face.menu_at(level)?.chosen_place()
    }

    fn card(&self, level: usize) -> Rect {
        self.face.card_of_the_menu(level).unwrap()
    }

    fn row(&self, level: usize, place: usize) -> Rect {
        let room = self.face.room_at(level).unwrap();

        self.face
            .menu_at(level)
            .unwrap()
            .row_at(place, room, self.face.measure_for_what_is_raised())
            .unwrap()
    }

    fn middle_of(&self, level: usize, place: usize) -> (f32, f32) {
        let row = self.row(level, place);

        (row.x + row.width / 2.0, row.y + row.height / 2.0)
    }

    fn points(&mut self, (x, y): (f32, f32)) {
        let margins = self.face.extent.margins();

        self.face.point(
            Pointed::Moved {
                x: f64::from(x) + f64::from(margins.left),
                y: f64::from(y) + f64::from(margins.top),
            },
            self.now,
        );
        self.face.settle(self.now);
    }

    fn waits(&mut self, time: Duration) {
        self.now += time;
        self.face.go_on(self.now);
        self.face.settle(self.now);
    }

    fn clicks(&mut self, at: (f32, f32)) {
        let button = PointerButton::Left;

        self.points(at);
        self.face
            .point(Pointed::Pressed { button, at: 0 }, self.now);
        self.face.point(Pointed::Released { button }, self.now);
        self.face.settle(self.now);
    }

    fn types(&mut self, key: Key) {
        self.face
            .typed(&KeyEvent::pressed(key, Modifiers::NONE), self.now);
        self.face.settle(self.now);
    }
}

fn entry(text: &'static str, means: Said, chords: Vec<String>) -> Entry<Said> {
    Entry {
        means,
        icon: Icon::Blank,
        text: text.to_owned(),
        about: String::new(),
        chords,
        marked: None,
    }
}

fn does(text: &'static str) -> Entry<Said> {
    entry(text, Said::Did(text), Vec::new())
}

fn leads_on(text: &'static str) -> Entry<Said> {
    entry(
        text,
        Said::Offers(text),
        vec![Entry::<Said>::LEADS_ON.to_owned()],
    )
}

fn below(what: &str) -> Vec<Vec<Entry<Said>>> {
    match what {
        "Snap" => vec![vec![does("Left"), does("Right"), leads_on("Corners")]],
        "Corners" => vec![vec![does("Upper left"), does("Lower left")]],
        _ => vec![vec![does("One"), does("Two")]],
    }
}

fn named<'a>(node: &'a Node, name: &str) -> Option<&'a Node> {
    if node.name == name {
        return Some(node);
    }

    node.children.iter().find_map(|child| named(child, name))
}

#[test]
fn a_submenu_opens_beside_its_row_after_a_moment_and_the_parent_stays_marked() {
    let mut trial = Trial::with_a_menu_at((100, 100));

    trial.points(trial.middle_of(0, 1));
    trial.waits(OPENS_AFTER / 2);

    assert_eq!(trial.levels(), 1);

    trial.waits(OPENS_AFTER / 2);

    assert_eq!(trial.first_rows(), ["Close", "Left"]);
    assert_eq!(trial.row(1, 0).y, trial.row(0, 1).y);
    assert!(trial.card(1).x > trial.middle_of(0, 1).0);

    trial.points(trial.middle_of(1, 1));
    trial.waits(OPENS_AFTER * 4);

    assert_eq!((trial.marked(0), trial.marked(1)), (Some(1), Some(1)));
    assert_eq!(trial.levels(), 2);
    assert_eq!(trial.face.app.asked, ["Snap"]);
}

#[test]
fn a_click_opens_a_submenu_at_once_and_does_what_is_clicked_in_it() {
    let mut trial = Trial::with_a_menu_at((100, 100));

    trial.clicks(trial.middle_of(0, 1));

    assert_eq!(trial.levels(), 2);

    trial.clicks(trial.middle_of(1, 2));

    assert_eq!(trial.first_rows(), ["Close", "Left", "Upper left"]);

    trial.clicks(trial.middle_of(2, 1));

    assert_eq!(trial.levels(), 0);
    assert_eq!(trial.face.app.did, ["Lower left"]);
    assert_eq!(trial.face.app.asked, ["Snap", "Corners"]);
}

#[test]
fn a_click_on_another_row_of_the_parent_does_it_and_one_outside_only_closes_all() {
    let mut trial = Trial::with_a_menu_at((100, 100));

    trial.clicks(trial.middle_of(0, 1));
    trial.clicks(trial.middle_of(0, 0));

    assert_eq!(trial.face.app.did, ["Close"]);
    assert_eq!(trial.levels(), 0);

    let mut trial = Trial::with_a_menu_at((100, 100));

    trial.clicks(trial.middle_of(0, 1));
    trial.clicks((20.0, 500.0));

    assert_eq!(trial.levels(), 0);
    assert!(trial.face.app.did.is_empty());
}

#[test]
fn another_row_of_the_parent_closes_the_submenu_after_a_moment_and_opens_its_own() {
    let mut trial = Trial::with_a_menu_at((100, 100));

    trial.clicks(trial.middle_of(0, 1));
    trial.points(trial.middle_of(0, 2));

    assert_eq!(trial.first_rows(), ["Close", "Left"]);

    trial.waits(OPENS_AFTER);

    assert_eq!(trial.first_rows(), ["Close", "One"]);

    trial.points(trial.middle_of(0, 4));
    trial.waits(OPENS_AFTER);

    assert_eq!(trial.levels(), 1);
    assert_eq!(trial.marked(0), Some(4));
}

#[test]
fn a_way_straight_to_the_submenu_over_other_rows_keeps_it_open() {
    let mut trial = Trial::with_a_menu_at((100, 100));

    trial.clicks(trial.middle_of(0, 1));

    let from = trial.middle_of(0, 1);
    let to = (trial.card(1).x + 10.0, trial.card(1).bottom() - 10.0);

    for step in 1..=20_u8 {
        let part = f32::from(step) / 20.0;

        trial.points((
            from.0 + (to.0 - from.0) * part,
            from.1 + (to.1 - from.1) * part,
        ));
        trial.waits(Duration::from_millis(25));

        assert_eq!(trial.levels(), 2, "{step}");
        assert_eq!(trial.marked(0), Some(1), "{step}");
    }

    assert_eq!(trial.marked(1), Some(2));
}

#[test]
fn who_rests_on_the_way_gets_the_row_that_is_rested_on() {
    let mut trial = Trial::with_a_menu_at((100, 100));

    trial.clicks(trial.middle_of(0, 1));

    let from = trial.middle_of(0, 1);
    let below = trial.middle_of(0, 2);

    trial.points((from.0 + 5.0, from.1));
    trial.points((from.0 + 60.0, below.1 - 8.0));

    assert_eq!(trial.marked(0), Some(1));

    trial.waits(MAY_REST_ON_THE_WAY);

    assert_eq!(trial.first_rows(), ["Close", "One"]);
}

#[test]
fn only_a_way_towards_the_near_edge_heads_for_a_submenu() {
    let card = Rect::new(200.0, 100.0, 150.0, 120.0);

    assert!(heads_for(card, (100.0, 110.0), (120.0, 125.0), 3.0));
    assert!(!heads_for(card, (100.0, 110.0), (100.0, 125.0), 3.0));
    assert!(!heads_for(card, (100.0, 110.0), (80.0, 110.0), 3.0));
    assert!(!heads_for(card, (100.0, 110.0), (110.0, 160.0), 3.0));
    assert!(heads_for(card, (450.0, 110.0), (430.0, 115.0), 3.0));
}

#[test]
fn keys_go_into_a_submenu_walk_it_and_come_back() {
    let mut trial = Trial::with_a_menu_at((100, 100));

    trial.types(Key::Down);
    trial.types(Key::Right);

    assert_eq!(trial.levels(), 1);

    trial.types(Key::Down);
    trial.types(Key::Right);

    assert_eq!((trial.levels(), trial.marked(1)), (2, Some(0)));

    trial.types(Key::End);
    trial.types(Key::Enter);

    assert_eq!((trial.levels(), trial.marked(2)), (3, Some(0)));

    trial.types(Key::Letter('l'));

    assert_eq!(trial.marked(2), Some(1));

    trial.types(Key::Left);
    trial.types(Key::Escape);

    assert_eq!((trial.levels(), trial.marked(0)), (1, Some(1)));

    trial.types(Key::Right);
    trial.types(Key::Down);
    trial.types(Key::Enter);

    assert_eq!(trial.face.app.did, ["Right"]);
    assert_eq!(trial.levels(), 0);
}

#[test]
fn a_held_enter_opens_a_submenu_and_takes_nothing_from_it() {
    let mut trial = Trial::with_a_menu_at((100, 100));

    trial.types(Key::Down);
    trial.types(Key::Down);
    trial.types(Key::Enter);

    let held = KeyEvent {
        stroke: Stroke::Repeat,
        ..KeyEvent::pressed(Key::Enter, Modifiers::NONE)
    };

    trial.face.typed(&held, trial.now);

    assert_eq!(trial.levels(), 2);
    assert!(trial.face.app.did.is_empty());
}

#[test]
fn a_submenu_opened_by_the_pointer_is_entered_by_the_key_that_leads_to_it() {
    let mut trial = Trial::with_a_menu_at((100, 100));

    trial.points(trial.middle_of(0, 1));
    trial.waits(OPENS_AFTER);

    assert_eq!(trial.marked(1), None);

    trial.types(Key::Right);

    assert_eq!(trial.marked(1), Some(0));
}

#[test]
fn a_menu_that_is_answered_later_still_opens_beside_its_row() {
    let mut trial = Trial::with_a_menu_at((100, 100));

    trial.face.app.answers_later = true;
    trial.points(trial.middle_of(0, 1));
    trial.waits(OPENS_AFTER);
    trial.waits(OPENS_AFTER * 3);

    assert_eq!(trial.levels(), 1);
    assert_eq!(trial.face.app.asked, ["Snap"]);

    let answers = |trial: &mut Trial| {
        trial.face.desk.offer_as_a_submenu(below("Snap"));
        trial.face.take_back(trial.now);
        trial.face.settle(trial.now);
    };

    answers(&mut trial);

    assert_eq!(trial.first_rows(), ["Close", "Left"]);

    trial.clicks((20.0, 500.0));
    answers(&mut trial);

    assert_eq!(trial.levels(), 0);
}

#[test]
fn a_submenu_goes_to_the_side_that_has_room() {
    let width = Trial::with_a_menu_at((100, 100)).face.room.window.width;
    let mut trial = Trial::with_a_menu_at((width as i32 - 10, 100));

    trial.clicks(trial.middle_of(0, 1));

    let (parent, beneath) = (trial.card(0), trial.card(1));

    assert!(beneath.right() > parent.x && beneath.right() < parent.x + 10.0);
}

#[test]
fn a_screen_reader_hears_which_row_has_a_submenu_and_whether_it_is_open() {
    let mut trial = Trial::with_a_menu_at((100, 100));

    let told = |trial: &Trial, name: &str| {
        let window = trial.face.heard(true).window;
        let node = named(&window, name).expect("a row by that name");

        (
            node.states.has(State::HasPopup),
            node.states.has(State::Expanded),
        )
    };

    assert_eq!(told(&trial, "Close"), (false, false));
    assert_eq!(told(&trial, "Snap"), (true, false));

    trial.clicks(trial.middle_of(0, 1));

    assert_eq!(told(&trial, "Snap"), (true, true));
    assert_eq!(told(&trial, "Left"), (false, false));
}
