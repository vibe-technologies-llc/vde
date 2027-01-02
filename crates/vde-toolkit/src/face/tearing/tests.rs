use std::{collections::HashMap, rc::Rc, time::Instant};

use vde_config::Settings;
use vde_core::{Key, KeyEvent, Modifiers};
use vde_wayland::{Pointed, PointerButton, Touched};
use vde_widgets::{Measure, Pane, Tab, TabId, Tabs};

use super::Lifted;
use crate::{
    app::{App, TabAsked},
    desk::{Desk, Wish},
    element::{Area, Aside, Element, Frame},
    face::{Face, key_of_a_tab_at_the_side},
    house::{House, Parcel},
    touch::{Surface, Touch},
};

type Note = (Tab, String);

struct Shelf {
    tabs: Tabs,
    notes: HashMap<TabId, String>,
    name: &'static str,
    is_at_the_side: bool,
}

impl App for Shelf {
    type Message = ();

    fn title(&self) -> String {
        self.name.to_owned()
    }

    fn view(&self) -> Element<()> {
        let body = Element::column((0..80).map(|_| Element::text("A line")).collect());

        if !self.is_at_the_side {
            return body;
        }

        let rows = self
            .tabs
            .open()
            .iter()
            .map(|tab| {
                Area {
                    least: 34.0,
                    means: Some(()),
                    ..Area::of(
                        key_of_a_tab_at_the_side(tab.id),
                        Element::text(tab.title().to_owned()),
                    )
                }
                .into()
            })
            .collect();

        Element::framed(Frame {
            aside: Some(Aside {
                view: Element::stacked(rows),
                foot: None,
                wide: Some(200.0),
                is_a_rail: false,
                resized: Rc::new(|_| ()),
            }),
            head: None,
            body,
            foot: None,
        })
    }

    fn has_its_tabs_at_the_side(&self) -> bool {
        self.is_at_the_side
    }

    fn update(&mut self, (): (), _: &mut Desk<()>) {}

    fn page(&self) -> String {
        format!("{:?}", self.tabs.focused().id)
    }

    fn tabs(&self) -> Option<&Tabs> {
        Some(&self.tabs)
    }

    fn tab_asked(&mut self, asked: TabAsked, _: &mut Desk<()>) {
        match asked {
            TabAsked::Focus(tab) => {
                self.tabs.focus(tab);
            }

            TabAsked::Move(tab, place) => self.tabs.move_to(tab, place),
            _ => {}
        }
    }

    fn can_give_away(&self, _: TabId) -> bool {
        true
    }

    fn tab_leaves(&mut self, tab: TabId, _: &mut Desk<()>) -> Option<Parcel> {
        let leaving = self.tabs.tab(tab)?.clone();
        let note = self.notes.remove(&tab)?;

        self.tabs.close(tab);
        Some(Parcel::of::<Note>((leaving, note)))
    }

    fn tab_arrives(&mut self, parcel: Parcel, place: usize, _: &mut Desk<()>) {
        let Some((tab, note)) = parcel.opened::<Note>() else {
            return;
        };
        let id = tab.id;

        self.notes.insert(id, note);
        self.tabs.insert(tab, place);
        self.tabs.focus(id);
    }

    fn glimpse_of(&self, tab: TabId) -> Vec<String> {
        self.notes.get(&tab).cloned().into_iter().collect()
    }
}

fn shelf(name: &'static str, titles: &[&str]) -> Shelf {
    let named = |title: &str| {
        let mut tab = Tab::of(Pane::new(String::new()));

        tab.rename(title);
        tab
    };
    let mut tabs = Tabs::with(named(titles[0]));

    for title in &titles[1..] {
        tabs.open_beside_the_focused(named(title));
    }

    let notes = tabs
        .open()
        .iter()
        .map(|tab| (tab.id, format!("note of {}", tab.title())))
        .collect();

    Shelf {
        tabs,
        notes,
        name,
        is_at_the_side: false,
    }
}

fn shelf_with_tabs_at_the_side(name: &'static str, titles: &[&str]) -> Shelf {
    Shelf {
        is_at_the_side: true,
        ..shelf(name, titles)
    }
}

fn lodged(house: &House, app: Shelf) -> Face<Shelf> {
    let name = app.name;
    let mut face = Face::new(
        app,
        &Settings::default(),
        Desk::default(),
        Measure::like(1.0, 8.0, 17.0),
    );

    face.is_still = true;
    face.lodger = Some(house.lodges(name, None));
    face.carries_windows = true;
    face.settle(Instant::now());
    face
}

fn house() -> House {
    House::opening_by(|_, _| false)
}

fn ids(face: &Face<Shelf>) -> Vec<TabId> {
    face.app.tabs.open().iter().map(|tab| tab.id).collect()
}

fn shown(face: &Face<Shelf>) -> Vec<String> {
    face.strip_tabs()
        .map(|tabs| {
            tabs.open()
                .iter()
                .map(|tab| tab.title().to_owned())
                .collect()
        })
        .unwrap_or_default()
}

fn on_the_surface(face: &Face<Shelf>, (x, y): (f32, f32)) -> (f64, f64) {
    let margins = face.extent.margins();

    (
        f64::from(x) + f64::from(margins.left),
        f64::from(y) + f64::from(margins.top),
    )
}

fn middle_of(face: &Face<Shelf>, tab: TabId) -> (f32, f32) {
    let rect = if face.app.is_at_the_side {
        face.rect_of_a_tab_at_the_side(tab).unwrap()
    } else {
        face.chrome.as_ref().unwrap().tab_rect(tab).unwrap()
    };

    (rect.x + 20.0, rect.y + rect.height / 2.0)
}

fn move_to(face: &mut Face<Shelf>, at: (f32, f32)) {
    let (x, y) = on_the_surface(face, at);

    face.point(Pointed::Moved { x, y }, Instant::now());
    face.settle(Instant::now());
}

fn press(face: &mut Face<Shelf>, tab: TabId, button: PointerButton) {
    let at = middle_of(face, tab);

    move_to(face, at);
    face.point(Pointed::Pressed { button, at: 0 }, Instant::now());
    face.settle(Instant::now());
}

fn pull_down(face: &mut Face<Shelf>, tab: TabId) -> Vec<Wish> {
    let (x, y) = middle_of(face, tab);

    press(face, tab, PointerButton::Left);
    face.wishes();
    move_to(face, (x + 30.0, y + 200.0));
    face.wishes()
}

#[test]
fn a_tab_pulled_away_leaves_the_strip_and_hangs_as_a_picture_of_itself() {
    let mut face = lodged(&house(), shelf("one", &["a", "b", "c"]));

    let [_, b, c] = ids(&face)[..] else {
        panic!("three tabs")
    };
    let (x, y) = middle_of(&face, b);

    press(&mut face, b, PointerButton::Left);
    move_to(&mut face, (x, y + 12.0));

    assert!(face.wishes().is_empty(), "it is only nudged");

    move_to(&mut face, (x, y + 200.0));

    let wishes = face.wishes();
    let [Wish::CarryATab(Lifted::Card(card))] = &wishes[..] else {
        panic!("{wishes:?}");
    };

    assert_eq!(card.title, "b");
    assert_eq!(card.lines, ["note of b"]);
    assert_eq!(shown(&face), ["a", "c"]);
    assert_eq!(face.app.tabs.focused().id, c);
}

#[test]
fn a_finger_pulls_a_tab_off_and_it_hangs_on_once_the_desktop_takes_the_finger_over() {
    let mut face = lodged(&house(), shelf("one", &["a", "b", "c"]));
    let mut touch = Touch::default();

    let mut feels = |face: &mut Face<Shelf>, touched| {
        touch.hear(
            Surface::Window,
            touched,
            face,
            |x, y| (x, y),
            1.0,
            Instant::now(),
        );
        face.settle(Instant::now());
        face.wishes()
    };
    let b = ids(&face)[1];
    let (x, y) = on_the_surface(&face, middle_of(&face, b));

    feels(&mut face, Touched::Down { id: 1, x, y, at: 0 });

    assert!(
        feels(
            &mut face,
            Touched::Moved {
                id: 1,
                x,
                y: y + 12.0
            }
        )
        .is_empty()
    );

    let wishes = feels(
        &mut face,
        Touched::Moved {
            id: 1,
            x: x + 30.0,
            y: y + 200.0,
        },
    );

    assert!(matches!(
        &wishes[..],
        [Wish::CarryATab(Lifted::Card(card))] if card.title == "b"
    ));

    assert!(feels(&mut face, Touched::Cancelled).is_empty());
    assert_eq!(shown(&face), ["a", "c"]);

    face.tab_carried_over(true, Instant::now());

    assert_eq!(face.departures().len(), 1);
    assert!(!ids(&face).contains(&b));
}

#[test]
fn a_tab_that_is_escaped_with_is_back_where_it_was() {
    let mut face = lodged(&house(), shelf("one", &["a", "b", "c"]));

    let before = ids(&face);

    pull_down(&mut face, before[1]);
    face.tab_carried_over(false, Instant::now());
    face.settle(Instant::now());

    assert_eq!(shown(&face), ["a", "b", "c"]);
    assert_eq!(ids(&face), before);
    assert_eq!(face.app.tabs.focused().id, before[1]);
    assert!(face.departures().is_empty());
}

#[test]
fn a_tab_let_go_over_nothing_leaves_for_a_window_of_its_own_with_what_it_had() {
    let mut face = lodged(&house(), shelf("one", &["a", "b", "c"]));

    let b = ids(&face)[1];

    pull_down(&mut face, b);
    face.tab_carried_over(true, Instant::now());

    let mut departures = face.departures();

    let departure = departures.pop().unwrap();

    assert!(departures.is_empty());
    assert!(departure.hangs_at.is_some());
    assert_eq!(departure.travelling.tab, b);
    assert_eq!(
        departure.travelling.parcel.opened::<Note>().unwrap().1,
        "note of b"
    );
    assert_eq!(shown(&face), ["a", "c"]);
    assert!(!ids(&face).contains(&b));
}

#[test]
fn a_tab_held_over_another_window_opens_a_gap_there_and_joins_where_it_is_let_go() {
    let house = house();
    let mut one = lodged(&house, shelf("one", &["a", "b"]));
    let mut two = lodged(&house, shelf("two", &["x", "y"]));
    let b = ids(&one)[1];

    pull_down(&mut one, b);

    let first = middle_of(&two, ids(&two)[0]);
    let over = on_the_surface(&two, (first.0 - 14.0, first.1));

    assert!(two.tab_hangs(Some(over), Instant::now()));

    two.settle(Instant::now());

    assert_eq!(shown(&two), ["", "x", "y"]);

    let below = on_the_surface(&two, (first.0, first.1 + 300.0));

    assert!(!two.tab_hangs(Some(below), Instant::now()));
    assert_eq!(shown(&two), ["x", "y"]);

    two.tab_hangs(Some(over), Instant::now());
    two.settle(Instant::now());
    two.tab_dropped(Instant::now());
    one.tab_was_taken();
    one.tab_carried_over(false, Instant::now());

    assert_eq!(shown(&one), ["a"], "it waits to be asked for");

    one.hears_the_house(Instant::now());
    two.hears_the_house(Instant::now());
    two.settle(Instant::now());

    assert_eq!(ids(&one).len(), 1);
    assert_eq!(shown(&two), ["b", "x", "y"]);
    assert_eq!(two.app.tabs.focused().id, b);
    assert_eq!(two.app.notes[&b], "note of b");
}

#[test]
fn a_tab_brought_back_into_its_own_strip_goes_where_the_gap_is() {
    let mut face = lodged(&house(), shelf("one", &["a", "b", "c"]));

    let [a, b, _] = ids(&face)[..] else {
        panic!("three tabs")
    };

    pull_down(&mut face, b);

    let (x, y) = middle_of(&face, a);

    let over = on_the_surface(&face, (x - 14.0, y));

    assert!(face.tab_hangs(Some(over), Instant::now()));

    face.settle(Instant::now());

    assert_eq!(shown(&face), ["", "a", "c"]);

    face.tab_dropped(Instant::now());
    face.tab_was_taken();
    face.tab_carried_over(false, Instant::now());
    face.settle(Instant::now());

    assert_eq!(shown(&face), ["b", "a", "c"]);
    assert_eq!(face.app.tabs.focused().id, b);
    assert_eq!(face.app.notes[&b], "note of b");
}

#[test]
fn a_tab_that_was_taken_and_never_asked_for_is_back_at_the_next_press() {
    let mut face = lodged(&house(), shelf("one", &["a", "b"]));

    let [a, b] = ids(&face)[..] else {
        panic!("two tabs")
    };

    pull_down(&mut face, b);
    face.tab_was_taken();
    face.tab_carried_over(false, Instant::now());
    face.settle(Instant::now());

    assert_eq!(shown(&face), ["a"]);

    press(&mut face, a, PointerButton::Left);

    assert_eq!(shown(&face), ["a", "b"]);
}

#[test]
fn a_drag_that_carries_no_tab_of_this_program_opens_no_gap() {
    let house = house();
    let mut face = lodged(&house, shelf("one", &["a", "b"]));

    let (x, y) = middle_of(&face, ids(&face)[0]);

    let over = on_the_surface(&face, (x, y));

    assert!(!face.tab_hangs(Some(over), Instant::now()));

    face.tab_dropped(Instant::now());
    face.hears_the_house(Instant::now());

    assert_eq!(shown(&face), ["a", "b"]);
}

#[test]
fn the_only_tab_moves_its_window_and_the_window_goes_once_another_takes_the_tab() {
    let house = house();
    let mut one = lodged(&house, shelf("one", &["a"]));
    let mut two = lodged(&house, shelf("two", &["x"]));
    let a = ids(&one)[0];

    let wishes = pull_down(&mut one, a);

    assert!(
        matches!(wishes[..], [Wish::CarryATab(Lifted::Window { .. })]),
        "{wishes:?}"
    );
    assert_eq!(shown(&one), ["a"]);

    let (x, y) = middle_of(&two, ids(&two)[0]);

    let over = on_the_surface(&two, (x + 60.0, y));

    assert!(two.tab_hangs(Some(over), Instant::now()));

    two.tab_dropped(Instant::now());
    one.tab_was_taken();
    one.tab_carried_over(false, Instant::now());
    one.hears_the_house(Instant::now());
    two.hears_the_house(Instant::now());

    assert!(one.wishes().contains(&Wish::Close));
    assert_eq!(two.app.tabs.focused().id, a);
    assert_eq!(two.app.notes[&a], "note of a");
}

#[test]
fn a_right_click_and_a_key_move_a_tab_without_dragging_it() {
    let house = house();
    let mut face = lodged(&house, shelf("one", &["a", "b"]));

    let b = ids(&face)[1];
    let told = |face: &Face<Shelf>| {
        face.tab_entries(b)
            .into_iter()
            .map(|entry| entry.text)
            .collect::<Vec<_>>()
    };

    assert_eq!(told(&face), ["Move to new window"]);

    let mut two = lodged(&house, shelf("Two", &["x"]));

    assert_eq!(told(&face), ["Move to new window", "Move to…"]);
    assert_eq!(two.tab_entries(ids(&two)[0]).len(), 1, "its only tab");

    press(&mut face, b, PointerButton::Right);

    assert!(face.over.is_some());

    let other = face.lodger.as_ref().unwrap().others()[0].0;

    face.over = None;
    face.moves_to(b, other, Instant::now());
    two.hears_the_house(Instant::now());

    assert!(face.wishes().contains(&Wish::RaiseAnother(other)));
    assert_eq!(two.app.notes[&b], "note of b");

    let mut face = lodged(&house, shelf("one", &["a", "b"]));

    let b = ids(&face)[1];

    face.typed(
        &KeyEvent::pressed(Key::Letter('m'), Modifiers::CONTROL.with(Modifiers::SHIFT)),
        Instant::now(),
    );

    let departures = face.departures();

    assert_eq!(departures.len(), 1);
    assert_eq!(departures[0].travelling.tab, b);
    assert!(departures[0].hangs_at.is_none());
}

#[test]
fn where_a_tab_was_scrolled_to_goes_with_it() {
    let house = house();
    let mut one = lodged(&house, shelf("one", &["a", "b"]));
    let mut two = lodged(&house, shelf("two", &["x"]));
    let b = ids(&one)[1];

    one.ask_for_a_tab(TabAsked::Focus(b), Instant::now());
    one.settle(Instant::now());
    move_to(&mut one, (400.0, 300.0));
    one.scroll(120.0, true, Instant::now());
    one.settle(Instant::now());

    let scrolled = one.scrolled;
    let other = one.lodger.as_ref().unwrap().others()[0].0;

    assert!(scrolled > 0.0);

    one.moves_to(b, other, Instant::now());
    two.hears_the_house(Instant::now());
    two.settle(Instant::now());

    assert_eq!(two.app.tabs.focused().id, b);
    assert_eq!(two.scrolled, scrolled);
    assert_eq!(one.scrolled, 0.0);
}

#[test]
fn a_tab_at_the_side_is_turned_to_by_a_press_and_carried_up_and_down() {
    let mut face = lodged(
        &house(),
        shelf_with_tabs_at_the_side("one", &["a", "b", "c"]),
    );

    let [a, b, c] = ids(&face)[..] else {
        panic!("three tabs")
    };

    assert!(face.tabs_on_the_bar().is_none());

    press(&mut face, c, PointerButton::Left);

    assert_eq!(face.app.tabs.focused().id, c);

    let (x, y) = middle_of(&face, a);

    move_to(&mut face, (x, y - 4.0));

    assert_eq!(ids(&face), [c, a, b]);
    assert!(face.wishes().is_empty());

    face.point(
        Pointed::Released {
            button: PointerButton::Left,
        },
        Instant::now(),
    );
    move_to(&mut face, (x, y + 200.0));

    assert_eq!(ids(&face), [c, a, b]);
}

#[test]
fn a_tab_at_the_side_is_pulled_out_over_the_text_and_joins_another_window() {
    let house = house();
    let mut one = lodged(&house, shelf_with_tabs_at_the_side("one", &["a", "b"]));
    let mut two = lodged(&house, shelf_with_tabs_at_the_side("two", &["x", "y"]));

    let [_, b] = ids(&one)[..] else {
        panic!("two tabs")
    };
    let [_, y] = ids(&two)[..] else {
        panic!("two tabs")
    };
    let (across, down) = middle_of(&one, b);

    press(&mut one, b, PointerButton::Left);
    one.wishes();
    move_to(&mut one, (across + 300.0, down));

    let wishes = one.wishes();
    let [Wish::CarryATab(Lifted::Card(card))] = &wishes[..] else {
        panic!("{wishes:?}");
    };

    assert_eq!(card.title, "b");

    let (across, down) = middle_of(&two, y);

    let over = on_the_surface(&two, (across, down - 4.0));

    assert!(two.tab_hangs(Some(over), Instant::now()));

    two.settle(Instant::now());
    two.tab_dropped(Instant::now());
    one.tab_was_taken();
    one.tab_carried_over(false, Instant::now());
    one.hears_the_house(Instant::now());
    two.hears_the_house(Instant::now());
    two.settle(Instant::now());

    assert_eq!(ids(&one).len(), 1);
    assert_eq!(ids(&two)[1], b);
    assert_eq!(two.app.notes[&b], "note of b");
}
