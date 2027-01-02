use std::{
    rc::Rc,
    time::{Duration, Instant},
};

use vde_aloud::{Bounds, Node};
use vde_config::Settings;
use vde_core::{Edge, Key, KeyEvent, Modifiers, Size};
use vde_wayland::{Bearing, Pointed, PointerButton, SCALE_ONE, States};
use vde_widgets::{Entry, Icon, Measure, Rect, Shape};
use vde_words::Language;

use crate::{
    app::{App, Place},
    desk::Desk,
    dock::{Dock, Docked, Knob, Small, Tile},
    element::{Element, Leaf, Shuffle, Sign, Tone},
    extent::Extent,
    face::{Face, Over},
    previews::{Peek, Preview, Previews},
};

const LEAF: &str = "windows";
const SCREEN: (u32, u32) = (1920, 1080);
const THICK: u32 = 48;

#[derive(Clone, Debug, PartialEq)]
enum Said {
    Chosen(&'static str),
    Pressed(&'static str),
    Another(&'static str),
    Brought(String),
    Closed(String),
    Shuffled(Shuffle),
}

struct Bar {
    edge: Edge,
    shows_windows: bool,
    shows_names: bool,
    marked: Vec<(String, vde_core::Rect)>,
    programs: Vec<(&'static str, Vec<String>)>,
    chosen: Option<&'static str>,
    said: Vec<Said>,
}

impl Bar {
    fn along(edge: Edge) -> Self {
        let named = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect();

        Self {
            edge,
            shows_windows: true,
            shows_names: false,
            marked: Vec::new(),
            programs: vec![
                ("Editor", named(&["notes"])),
                ("Files", named(&["home", "pictures", "music"])),
                ("Terminal", named(&[])),
            ],
            chosen: None,
            said: Vec::new(),
        }
    }

    fn windows_of(&self, program: &str) -> &[String] {
        self.programs
            .iter()
            .find(|(known, _)| *known == program)
            .map_or(&[], |(_, windows)| windows.as_slice())
    }

    fn tile(&self, program: &'static str, windows: &[String]) -> Tile<Said> {
        let peek = (self.shows_windows && !windows.is_empty()).then_some(Peek {
            leaf: LEAF,
            chosen: Said::Chosen(program),
        });
        let menu = || {
            vec![vec![Entry {
                means: Said::Pressed("menu"),
                icon: Icon::Window,
                text: "A window".to_owned(),
                about: String::new(),
                chords: Vec::new(),
                marked: None,
            }]]
        };

        Tile {
            key: program.to_owned(),
            name: program.to_owned(),
            title: program.to_owned(),
            shows_its_name: self.shows_names,
            icon: Icon::Window,
            picture: None,
            windows: windows.to_vec(),
            is_chosen: false,
            is_put_away: false,
            is_beginning: false,
            asks_to_be_seen: false,
            is_hung: false,
            count: None,
            percent: None,
            means: (windows.len() < 2).then_some(Said::Pressed(program)),
            another: Some(Said::Another(program)),
            menu: Some(Rc::new(menu)),
            shuffled: Some(Rc::new(Said::Shuffled)),
            peek,
        }
    }
}

impl App for Bar {
    type Message = Said;

    fn title(&self) -> String {
        "Bar".to_owned()
    }

    fn place(&self) -> Place {
        Place::Panel {
            edge: self.edge,
            thickness: THICK,
            bearing: Bearing::default(),
            yields: false,
        }
    }

    fn view(&self) -> Element<Said> {
        let tiles = self
            .programs
            .iter()
            .map(|(program, windows)| Docked::Program(Box::new(self.tile(program, windows))));
        let knob = Docked::Knob(Knob {
            icon: Icon::Start,
            told: "Start".to_owned(),
            leaf: "start",
            menu: None,
        });

        Element::from(Dock {
            thick: THICK as f32,
            edge: self.edge,
            parts: std::iter::once(knob).chain(tiles).collect(),
        })
    }

    fn lies(&mut self, marked: &[(String, vde_core::Rect)]) {
        self.marked = marked.to_vec();
    }

    fn leaf(&self, name: &str) -> Option<Leaf<Said>> {
        let windows = self.windows_of(self.chosen?);
        let is_upright = matches!(self.edge, Edge::Left | Edge::Right);

        (name == LEAF && !windows.is_empty()).then(|| {
            Previews {
                is_upright,
                room: if is_upright {
                    ((SCREEN.0 - THICK) as f32, SCREEN.1 as f32)
                } else {
                    (SCREEN.0 as f32, (SCREEN.1 - THICK) as f32)
                },
                windows: windows
                    .iter()
                    .map(|window| Preview {
                        window: window.clone(),
                        title: window.clone(),
                        size: Size::default(),
                        picture: None,
                        is_in_front: window == "pictures",
                        is_put_away: false,
                        brought: Said::Brought(window.clone()),
                        closed: Said::Closed(window.clone()),
                        menu: Some(Rc::new(|| {
                            vec![vec![Entry {
                                means: Said::Pressed("menu of a window"),
                                icon: Icon::Window,
                                text: "Of the window".to_owned(),
                                about: String::new(),
                                chords: Vec::new(),
                                marked: None,
                            }]]
                        })),
                    })
                    .collect(),
                another: Some(("New window".to_owned(), Said::Another("new"))),
            }
            .into_leaf()
        })
    }

    fn leaf_turned(&mut self, name: &'static str, is_open: bool, _: &mut Desk<Said>) {
        if name == LEAF && !is_open {
            self.chosen = None;
        }
    }

    fn update(&mut self, message: Said, desk: &mut Desk<Said>) {
        match &message {
            Said::Chosen(program) => {
                self.chosen = Some(program);
                return;
            }

            Said::Closed(closed) => {
                for (_, windows) in &mut self.programs {
                    windows.retain(|window| window != closed);
                }
            }

            Said::Brought(_) => desk.leave_the_leaf(),
            _ => {}
        }

        self.said.push(message);
    }
}

struct Stage {
    face: Face<Bar>,
    now: Instant,
}

impl Stage {
    fn along(edge: Edge) -> Self {
        Self::of(Bar::along(edge))
    }

    fn of(bar: Bar) -> Self {
        let is_upright = matches!(bar.edge, Edge::Left | Edge::Right);
        let (width, height) = if is_upright {
            (THICK, SCREEN.1)
        } else {
            (SCREEN.0, THICK)
        };
        let mut face = Face::new(
            bar,
            &Settings::default(),
            Desk::default(),
            Measure::like(1.0, 8.0, 17.0),
        );

        face.raises_menus = true;
        face.shows_live_windows = true;
        face.is_still = true;
        face.fits(
            Extent {
                width,
                height,
                is_see_through: false,
                states: States {
                    is_full_screen: true,
                    ..States::default()
                },
                ..face.extent
            },
            None,
        );
        face.settle(Instant::now());

        Self {
            face,
            now: Instant::now(),
        }
    }

    fn new() -> Self {
        Self::along(Edge::Bottom)
    }

    fn after(&mut self, millis: u64) {
        self.now += Duration::from_millis(millis);
        self.face.go_on(self.now);
        self.face.settle(self.now);
        self.is_put_where_it_asks();
    }

    fn lies_at(&self, told: &str) -> Rect {
        self.face
            .page
            .targets
            .iter()
            .find(|target| target.told.as_deref() == Some(told))
            .unwrap_or_else(|| panic!("nothing is told as {told}"))
            .rect
    }

    fn point_at(&mut self, (x, y): (f32, f32)) {
        self.face.point(
            Pointed::Moved {
                x: f64::from(x),
                y: f64::from(y),
            },
            self.now,
        );
        self.face.settle(self.now);
        self.is_put_where_it_asks();
    }

    fn point_at_what_is(&mut self, told: &str) {
        let at = middle(self.lies_at(told));

        self.point_at(at);
    }

    fn leaves(&mut self) {
        self.face.point(Pointed::Left, self.now);
        self.face.settle(self.now);
    }

    fn press(&mut self, button: PointerButton) {
        self.face
            .point(Pointed::Pressed { button, at: 0 }, self.now);
        self.face.settle(self.now);
    }

    fn release(&mut self, button: PointerButton) {
        self.face.point(Pointed::Released { button }, self.now);
        self.face.settle(self.now);
        self.is_put_where_it_asks();
    }

    fn click(&mut self, told: &str) {
        self.point_at_what_is(told);
        self.press(PointerButton::Left);
        self.release(PointerButton::Left);
    }

    fn key(&mut self, key: Key) {
        self.face
            .typed(&KeyEvent::pressed(key, Modifiers::NONE), self.now);
        self.face.settle(self.now);
        self.is_put_where_it_asks();
    }

    fn is_put_where_it_asks(&mut self) {
        let Some(rise) = self.face.to_raise() else {
            return;
        };
        let Some((beside, _)) = rise.beside else {
            return;
        };

        let card = match self.face.app.edge {
            Edge::Left => Rect::new(
                beside.right(),
                beside.y + (beside.height - rise.card.height) / 2.0,
                rise.card.width,
                rise.card.height,
            ),
            _ => Rect::new(
                beside.x + (beside.width - rise.card.width) / 2.0,
                beside.y - rise.card.height,
                rise.card.width,
                rise.card.height,
            ),
        };

        self.face.is_put(card);
        self.face.settle(self.now);
    }

    fn rests_on(&mut self, told: &str) {
        self.point_at_what_is(told);
        self.point_at_what_is(told);
        self.after(400);
    }

    fn shown(&self) -> Vec<String> {
        match &self.face.over {
            Some(Over::Leaf(open)) => match &open.leaf.view {
                Element::Previews(arranged) => arranged
                    .previews
                    .windows
                    .iter()
                    .map(|window| window.window.clone())
                    .collect(),
                _ => Vec::new(),
            },
            _ => Vec::new(),
        }
    }

    fn has_the_keys(&self) -> bool {
        self.face.to_raise().is_some_and(|rise| rise.takes_the_keys)
    }

    fn places(&self) -> Vec<(String, Rect)> {
        self.face.risen_miniatures.clone()
    }

    fn said(&mut self) -> Vec<Said> {
        std::mem::take(&mut self.face.app.said)
    }
}

fn middle(rect: Rect) -> (f32, f32) {
    (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0)
}

#[test]
fn resting_on_a_button_of_one_window_shows_one_picture_of_it_after_a_moment() {
    let mut stage = Stage::new();

    stage.point_at_what_is("Editor");
    stage.point_at_what_is("Editor");
    stage.after(399);

    assert!(stage.shown().is_empty());

    stage.after(1);

    assert_eq!(stage.shown(), ["notes"]);
    assert_eq!(stage.places().len(), 1);
    assert!(!stage.has_the_keys());
}

#[test]
fn several_windows_are_cards_side_by_side_and_each_shows_its_picture() {
    for edge in [Edge::Bottom, Edge::Left] {
        let mut stage = Stage::along(edge);

        stage.rests_on("Files");

        let places = stage.places();
        let card = stage.face.to_raise().unwrap().card;
        let seen: Vec<&str> = places.iter().map(|(window, _)| window.as_str()).collect();

        assert_eq!(seen, ["home", "pictures", "music"]);

        for (window, at) in &places {
            stage.point_at(middle(*at));

            assert_eq!(stage.places(), places, "{window}");
            assert_eq!(stage.face.to_raise().unwrap().card, card);
        }

        stage.point_at(middle(places[0].1));
        stage.press(PointerButton::Left);
        stage.release(PointerButton::Left);

        assert_eq!(stage.said(), [Said::Brought("home".to_owned())]);
    }
}

#[test]
fn the_cards_close_the_gap_smoothly_while_the_leaf_gets_smaller_around_them() {
    let mut stage = Stage::new();

    stage.face.is_still = false;
    stage.rests_on("Files");

    let card = stage.face.to_raise().unwrap().card;
    let before = stage.lies_at("music");

    stage.point_at_what_is("home");
    stage.press(PointerButton::Middle);
    stage.release(PointerButton::Middle);

    assert_eq!(stage.shown(), ["pictures", "music"]);
    assert_eq!(stage.lies_at("music"), before);
    assert!(stage.face.is_arranging_the_windows());

    let mut last = before;

    for _ in 0..4 {
        stage.after(40);

        let music = stage.lies_at("music");

        assert!(music.x <= last.x, "{music:?} after {last:?}");
        assert_eq!(stage.places().len(), 2);
        assert_eq!(stage.face.to_raise().unwrap().card.width, card.width);

        last = music;
    }

    stage.after(200);

    let pictures = stage.lies_at("pictures");
    let music = stage.lies_at("music");
    let smaller = stage.face.to_raise().unwrap().card;

    assert!(!stage.face.is_arranging_the_windows());
    assert!(smaller.width < card.width);
    assert_eq!(smaller.bottom(), card.bottom());
    assert!((music.x - pictures.right() - 6.0).abs() <= 1.0);
    assert!((pictures.x - stage.face.put.unwrap().x - 6.0).abs() <= 1.0);
}

#[test]
fn a_window_that_opens_is_uncovered_beside_the_others_and_lives_once_all_of_it_is_seen() {
    let mut stage = Stage::new();

    stage.face.is_still = false;
    stage.rests_on("Files");
    stage.face.app.programs[1].1.push("new one".to_owned());
    stage.face.say(Said::Pressed("anything"), stage.now);
    stage.face.settle(stage.now);
    stage.is_put_where_it_asks();

    assert_eq!(stage.places().len(), 3);

    stage.after(300);

    assert_eq!(stage.places().len(), 4);
    assert!(!stage.face.is_arranging_the_windows());
}

#[test]
fn nothing_is_on_its_way_where_movement_is_off_or_the_windows_are_of_another_app() {
    let mut stage = Stage::new();

    stage.rests_on("Files");
    stage.point_at_what_is("home");
    stage.press(PointerButton::Middle);
    stage.release(PointerButton::Middle);

    assert!(!stage.face.is_arranging_the_windows());
    assert_eq!(stage.places().len(), 2);

    stage.face.is_still = false;
    stage.point_at_what_is("Editor");

    assert_eq!(stage.shown(), ["notes"]);
    assert!(!stage.face.is_arranging_the_windows());
}

#[test]
fn the_arrows_go_from_row_to_row_to_the_card_that_is_nearest() {
    let mut bar = Bar::along(Edge::Bottom);

    bar.programs[1].1 = (0..16).map(|number| format!("window {number}")).collect();

    let mut stage = Stage::of(bar);

    stage.click("Files");

    let goes = |stage: &mut Stage, key| {
        stage.key(key);

        let who = stage.face.focused.unwrap();
        let target = stage.face.page.of(who).unwrap();

        target.told.clone().unwrap()
    };

    assert_eq!(goes(&mut stage, Key::Right), "window 1");
    assert_eq!(goes(&mut stage, Key::Down), "window 9");
    assert_eq!(goes(&mut stage, Key::Down), "window 9");
    assert_eq!(goes(&mut stage, Key::Left), "window 8");
    assert_eq!(goes(&mut stage, Key::Left), "window 7");
    assert_eq!(goes(&mut stage, Key::Down), "window 15");
    assert_eq!(goes(&mut stage, Key::Up), "window 7");
    assert_eq!(goes(&mut stage, Key::Right), "window 8");
}

#[test]
fn every_card_is_told_by_the_title_of_its_window() {
    fn names(node: &Node, into: &mut Vec<String>) {
        into.push(node.name.clone());

        for child in &node.children {
            names(child, into);
        }
    }

    let mut stage = Stage::new();

    stage.face.is_told_of_the_screen_reader(true);
    stage.rests_on("Files");

    let mut told = Vec::new();

    names(&stage.face.heard(true).window, &mut told);

    for title in ["home", "pictures", "music"] {
        assert_eq!(told.iter().filter(|name| *name == title).count(), 1);
    }
}

#[test]
fn another_window_is_opened_at_the_foot_of_the_cards() {
    let mut stage = Stage::new();

    stage.rests_on("Files");
    stage.click("New window");

    assert_eq!(stage.said(), [Said::Another("new")]);
}

#[test]
fn a_button_without_windows_shows_nothing_but_its_name() {
    let mut stage = Stage::new();

    stage.rests_on("Terminal");
    stage.after(600);

    assert!(stage.shown().is_empty());
}

#[test]
fn no_hint_is_shown_beside_the_pictures() {
    let mut stage = Stage::new();

    stage.point_at_what_is("Editor");
    stage.after(600);
    stage.after(600);

    assert!(stage.face.hint.is_none());
    assert_eq!(stage.shown(), ["notes"]);
}

#[test]
fn leaving_the_button_and_the_leaf_closes_it_after_a_moment() {
    let mut stage = Stage::new();

    stage.rests_on("Files");
    stage.leaves();
    stage.after(249);

    assert!(!stage.shown().is_empty());

    stage.after(1);

    assert!(stage.shown().is_empty());
}

#[test]
fn moving_into_the_leaf_keeps_it() {
    let mut stage = Stage::new();

    stage.rests_on("Files");

    let card = stage.lies_at("home");

    stage.leaves();
    stage.after(100);
    stage.point_at(middle(card));
    stage.after(2000);

    assert!(!stage.shown().is_empty());

    stage.leaves();
    stage.after(250);

    assert!(stage.shown().is_empty());
}

#[test]
fn a_part_of_the_bar_that_shows_no_windows_closes_the_leaf_as_leaving_does() {
    let mut stage = Stage::new();

    stage.rests_on("Editor");
    stage.point_at_what_is("Start");
    stage.after(250);

    assert!(stage.shown().is_empty());
}

#[test]
fn the_leaf_glides_to_another_button_at_once_and_shows_its_windows() {
    let mut stage = Stage::new();

    stage.rests_on("Editor");

    let number = stage.face.to_raise().unwrap().number;
    let before = stage.face.to_raise().unwrap().beside;

    stage.point_at_what_is("Files");

    assert_eq!(stage.shown(), ["home", "pictures", "music"]);
    assert_eq!(stage.face.to_raise().unwrap().number, number);
    assert_ne!(stage.face.to_raise().unwrap().beside, before);
}

#[test]
fn another_button_shows_its_windows_at_once_a_moment_after_the_leaf_was_closed() {
    let mut stage = Stage::new();

    stage.rests_on("Editor");
    stage.leaves();
    stage.after(250);
    stage.after(100);
    stage.point_at_what_is("Files");
    stage.point_at_what_is("Files");

    assert_eq!(stage.shown(), ["home", "pictures", "music"]);

    stage.leaves();
    stage.after(250);
    stage.after(600);
    stage.point_at_what_is("Editor");
    stage.point_at_what_is("Editor");

    assert!(stage.shown().is_empty());
}

#[test]
fn a_click_on_a_button_of_several_windows_opens_the_leaf_at_once_with_the_keys() {
    let mut stage = Stage::new();

    stage.click("Files");

    assert_eq!(stage.shown(), ["home", "pictures", "music"]);
    assert!(stage.has_the_keys());
}

#[test]
fn a_leaf_opened_by_a_click_stays_when_the_pointer_goes() {
    let mut stage = Stage::new();

    stage.click("Files");
    stage.leaves();
    stage.after(5000);

    assert_eq!(stage.shown(), ["home", "pictures", "music"]);

    stage.key(Key::Escape);

    assert!(stage.shown().is_empty());
}

#[test]
fn a_leaf_opened_by_a_click_is_closed_by_a_click_elsewhere_and_by_one_on_its_button() {
    let mut stage = Stage::new();

    stage.click("Files");
    stage.point_at((1800.0, 24.0));
    stage.press(PointerButton::Left);
    stage.release(PointerButton::Left);

    assert!(stage.shown().is_empty());

    stage.click("Files");
    stage.click("Files");

    assert!(stage.shown().is_empty());
}

#[test]
fn a_click_on_a_button_of_one_window_presses_it_and_the_leaf_goes() {
    let mut stage = Stage::new();

    stage.rests_on("Editor");
    stage.click("Editor");

    assert!(stage.shown().is_empty());
    assert_eq!(stage.said(), [Said::Pressed("Editor")]);

    stage.after(2000);

    assert!(stage.shown().is_empty());

    stage.leaves();
    stage.rests_on("Editor");

    assert_eq!(stage.shown(), ["notes"]);
}

#[test]
fn a_middle_click_on_a_button_opens_the_program_once_more() {
    let mut stage = Stage::new();

    stage.point_at_what_is("Editor");
    stage.press(PointerButton::Middle);
    stage.release(PointerButton::Middle);

    assert_eq!(stage.said(), [Said::Another("Editor")]);
}

#[test]
fn a_click_on_a_picture_brings_the_window_forward_and_closes_the_leaf() {
    let mut stage = Stage::new();

    stage.rests_on("Files");
    stage.click("music");

    assert_eq!(stage.said(), [Said::Brought("music".to_owned())]);
    assert!(stage.shown().is_empty());
}

#[test]
fn a_middle_click_or_the_cross_closes_a_window_and_the_leaf_goes_with_the_last() {
    let mut stage = Stage::new();

    stage.rests_on("Files");
    stage.point_at_what_is("home");
    stage.press(PointerButton::Middle);
    stage.release(PointerButton::Middle);

    assert_eq!(stage.said(), [Said::Closed("home".to_owned())]);
    assert_eq!(stage.shown(), ["pictures", "music"]);

    stage.click("Close");

    assert_eq!(stage.said(), [Said::Closed("pictures".to_owned())]);
    assert_eq!(stage.shown(), ["music"]);

    stage.click("Close");

    assert_eq!(stage.said(), [Said::Closed("music".to_owned())]);
    assert!(stage.shown().is_empty());
}

#[test]
fn the_arrows_walk_the_pictures_from_the_window_in_front() {
    let mut stage = Stage::new();

    stage.click("Files");
    stage.key(Key::Right);
    stage.key(Key::Enter);

    assert_eq!(stage.said(), [Said::Brought("music".to_owned())]);
    assert!(stage.shown().is_empty());

    stage.click("Files");
    stage.key(Key::Left);
    stage.key(Key::Left);
    stage.key(Key::Enter);

    assert_eq!(stage.said(), [Said::Brought("home".to_owned())]);
}

#[test]
fn delete_closes_the_window_the_keys_are_on_and_the_keys_go_on_to_the_next() {
    let mut stage = Stage::new();

    stage.click("Files");
    stage.key(Key::Delete);
    stage.key(Key::Enter);

    assert_eq!(
        stage.said(),
        [
            Said::Closed("pictures".to_owned()),
            Said::Brought("music".to_owned()),
        ]
    );
}

#[test]
fn a_button_that_is_dragged_along_the_bar_shows_nothing_and_the_leaf_goes() {
    let mut stage = Stage::new();

    stage.rests_on("Editor");

    let from = middle(stage.lies_at("Editor"));

    stage.press(PointerButton::Left);
    stage.point_at((from.0 + 200.0, from.1));
    stage.after(1000);

    assert!(stage.shown().is_empty());
    assert!(
        stage
            .face
            .app
            .said
            .iter()
            .any(|said| matches!(said, Said::Shuffled(Shuffle::To(_))))
    );
}

#[test]
fn a_right_click_opens_the_menu_of_the_button_in_place_of_the_leaf() {
    let mut stage = Stage::new();

    stage.rests_on("Files");
    stage.press(PointerButton::Right);

    assert!(matches!(stage.face.over, Some(Over::Menu(_))));

    stage.after(2000);

    assert!(matches!(stage.face.over, Some(Over::Menu(_))));
}

#[test]
fn a_leaf_with_the_keys_goes_to_the_button_the_pointer_comes_to_and_keeps_them() {
    let mut stage = Stage::new();

    stage.click("Files");
    stage.point_at_what_is("Editor");

    assert_eq!(stage.shown(), ["notes"]);
    assert!(stage.has_the_keys());
}

#[test]
fn a_long_list_of_windows_scrolls_and_shows_large_what_the_keys_reach() {
    let mut stage = Stage::new();

    stage.face.app.programs[1].1 = (0..40).map(|number| format!("window {number}")).collect();
    stage.rests_on("Files");

    assert_eq!(stage.shown().len(), 40);
    assert_eq!(stage.places().len(), 1);

    stage.click("Files");

    for _ in 0..39 {
        stage.key(Key::Down);
    }

    assert!(stage.face.scrolled > 0.0);
    assert_eq!(stage.places()[0].0, "window 39");

    stage.key(Key::Enter);

    assert_eq!(stage.said(), [Said::Brought("window 39".to_owned())]);
}

#[test]
fn a_right_click_on_a_picture_opens_the_menu_of_that_window() {
    let mut stage = Stage::new();

    stage.rests_on("Files");
    stage.point_at_what_is("music");
    stage.press(PointerButton::Right);
    stage.release(PointerButton::Right);

    assert!(matches!(stage.face.over, Some(Over::Menu(_))));
    assert!(stage.places().is_empty());
}

#[test]
fn without_pictures_a_button_says_its_name_and_opens_its_list() {
    let mut stage = Stage::new();

    stage.face.app.shows_windows = false;
    stage.face.say(Said::Chosen("Editor"), stage.now);
    stage.face.settle(stage.now);
    stage.point_at_what_is("Files");
    stage.after(600);

    assert!(stage.shown().is_empty());
    assert!(stage.face.hint.is_some());

    stage.press(PointerButton::Left);
    stage.release(PointerButton::Left);

    assert!(matches!(stage.face.over, Some(Over::Menu(_))));
}

#[test]
fn a_button_with_a_name_is_told_to_lie_where_its_icon_is_seen_whichever_way_is_read() {
    const AROUND_A_BUTTON: i32 = 4;

    let told = |language: Language| {
        vde_words::settle(Some(language));

        let mut stage = Stage::of(Bar {
            shows_names: true,
            ..Bar::along(Edge::Bottom)
        });

        stage.after(500);

        let button = stage.lies_at("Editor");
        let (_, icon) = &stage.face.app.marked[0];

        (button, *icon)
    };

    let (button, icon) = told(Language::English);

    assert!(button.width > 100.0, "{button:?}");
    assert!(icon.size.width < 50, "{icon:?}");
    assert!((icon.origin.x - button.x.round() as i32).abs() <= AROUND_A_BUTTON);

    let (button, icon) = told(Language::Arabic);

    assert!(icon.size.width < 50, "{icon:?}");
    assert!((icon.right() - SCREEN.0 as i32 + button.x.round() as i32).abs() <= AROUND_A_BUTTON);
}

#[test]
fn windows_that_closed_while_the_pointer_rested_leave_nothing_open() {
    let mut stage = Stage::new();

    stage.point_at_what_is("Files");
    stage.point_at_what_is("Files");
    stage.face.app.programs[1].1.clear();
    stage.after(400);

    assert!(stage.face.to_raise().is_none());
    assert_eq!(stage.face.app.chosen, None);
}

#[test]
fn a_click_on_a_button_whose_windows_closed_meanwhile_leaves_the_keys_where_they_were() {
    let mut stage = Stage::new();

    let focused = stage.face.page.targets.first().map(|target| target.who);

    stage.point_at_what_is("Files");
    stage.face.focused = focused;
    stage.face.app.programs[1].1.clear();

    let files = stage
        .face
        .page
        .targets
        .iter()
        .find(|target| target.told.as_deref() == Some("Files"))
        .unwrap()
        .who;

    stage.face.show_the_windows_of(files, true, stage.now);

    assert!(stage.face.to_raise().is_none());
    assert_eq!(stage.face.focused, focused);
    assert_eq!(stage.face.app.chosen, None);
}

#[test]
fn the_bar_is_told_once_and_where_it_lies_while_windows_are_shown_on_a_denser_screen() {
    fn named(node: &Node, name: &str, into: &mut Vec<Bounds>) {
        if node.name == name {
            into.push(node.bounds);
        }

        for child in &node.children {
            named(child, name, into);
        }
    }

    let lies = |stage: &Stage, name: &str| {
        let mut all = Vec::new();

        named(&stage.face.heard(true).window, name, &mut all);
        all
    };
    let mut stage = Stage::new();

    stage.face.is_told_of_the_screen_reader(true);
    stage.face.settle(stage.now);

    let before = lies(&stage, "Editor");

    stage.rests_on("Files");

    let picture = lies(&stage, "music");

    stage
        .face
        .risen_scaled(2 * SCALE_ONE, Measure::like(2.0, 16.0, 34.0));

    let card = stage.face.put.unwrap();

    stage.face.is_put(Rect::new(
        2.0 * card.x,
        2.0 * card.y,
        2.0 * card.width,
        2.0 * card.height,
    ));
    stage.face.settle(stage.now);

    assert_eq!(before.len(), 1);
    assert_eq!(lies(&stage, "Editor"), before);

    let denser = lies(&stage, "music");

    assert_eq!((picture.len(), denser.len()), (1, 1));
    assert!((picture[0].x - denser[0].x).abs() <= 2);
    assert!((picture[0].width - denser[0].width).abs() <= 2);
}

#[test]
fn a_long_list_of_windows_ends_above_the_row_that_opens_another() {
    let mut bar = Bar::along(Edge::Bottom);

    bar.programs[1].1 = (0..40).map(|window| window.to_string()).collect();

    let mut stage = Stage::of(bar);

    stage.point_at_what_is("Files");
    stage.after(1000);

    let card = stage.face.to_raise().unwrap().card;
    let another = stage.lies_at("New window");
    let list = stage
        .face
        .risen
        .iter()
        .filter_map(|shape| match shape {
            Shape::ClipTo(clip) => *clip,
            _ => None,
        })
        .find(|clip| clip.width < card.width / 2.0 + 60.0 && clip.height < card.height)
        .unwrap();

    assert!(list.bottom() <= another.y);
    assert!(another.bottom() <= card.bottom());
}

struct Tray {
    smalls: Vec<&'static str>,
}

impl App for Tray {
    type Message = Said;

    fn title(&self) -> String {
        "Tray".to_owned()
    }

    fn view(&self) -> Element<Said> {
        let small = |told: &&'static str| {
            Docked::Small(Box::new(Small {
                key: (*told).to_owned(),
                told: (*told).to_owned(),
                sign: Sign {
                    icon: Icon::Window,
                    text: String::new(),
                    tone: Tone::Plain,
                    picture: None,
                    means: Some(Said::Pressed(told)),
                    menu: None,
                    wheeled: None,
                },
                leaf: None,
                order: None,
            }))
        };

        Element::from(Dock {
            thick: THICK as f32,
            edge: Edge::Bottom,
            parts: self.smalls.iter().map(small).collect(),
        })
    }

    fn update(&mut self, _: Said, _: &mut Desk<Said>) {}
}

#[test]
fn a_sign_goes_dark_once_the_pointer_has_gone_over_where_it_meets_the_next_one() {
    let mut face = Face::new(
        Tray {
            smalls: vec!["Steam", "Boxes", "Keys"],
        },
        &Settings::default(),
        Desk::default(),
        Measure::like(1.0, 8.0, 17.0),
    );
    let now = Instant::now();

    face.raises_menus = true;
    face.fits(
        Extent {
            width: SCREEN.0,
            height: THICK,
            is_see_through: false,
            states: States {
                is_full_screen: true,
                ..States::default()
            },
            ..face.extent
        },
        None,
    );
    face.settle(now);

    let signs: Vec<Rect> = face
        .page
        .targets
        .iter()
        .filter(|target| target.told.is_some())
        .map(|target| target.rect)
        .collect();
    let (first, second) = (signs[0], signs[1]);

    let mut lit_at = |x: f32| {
        for target in &mut face.page.targets {
            if target.rect == second {
                target.rect.x -= 2.0;
                target.rect.width += 2.0;
            }
        }

        face.point(
            Pointed::Moved {
                x: f64::from(x),
                y: f64::from(first.y + first.height / 2.0),
            },
            now,
        );

        let is_anew = face.is_stale;

        face.settle(now);
        is_anew
    };

    assert!(lit_at(first.x + 4.0));
    assert!(!lit_at(first.x + 6.0));
    assert!(lit_at(second.x - 1.0));
    assert!(lit_at(second.x + 4.0));
    assert!(!lit_at(second.x + 6.0));
}
