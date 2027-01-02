use std::time::Instant;

use vde_aloud::{Act, Node, Role, State};
use vde_core::{Chord, Key, Modifiers};
use vde_wayland::PointerButton;
use vde_widgets::{Icon, Moving, Pane, Part, Shape, Tab, TabId, Tabs};

use super::{click, face, found, middle, point, press};
use crate::{
    app::{App, Command, TabAsked},
    desk::Desk,
    element::Element,
    face::{Face, titlebar::who_of_the_new_tab},
    house::House,
    page::Deed,
    widgets::Entry,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Chosen {
    Visit(TabId),
    Elsewhere,
    Turn(bool),
}

struct Rooms {
    tabs: Tabs,
    adds_to_tabs: bool,
    adds_to_new_tab: bool,
    gives_away: bool,
    chosen: Vec<Chosen>,
    opened: usize,
}

impl App for Rooms {
    type Message = Chosen;

    fn title(&self) -> String {
        "Rooms".to_owned()
    }

    fn view(&self) -> Element<Chosen> {
        Element::text("A room")
    }

    fn update(&mut self, message: Chosen, _: &mut Desk<Chosen>) {
        self.chosen.push(message);
    }

    fn tabs(&self) -> Option<&Tabs> {
        Some(&self.tabs)
    }

    fn tab_asked(&mut self, asked: TabAsked, _: &mut Desk<Chosen>) {
        match asked {
            TabAsked::Open => self.opened += 1,

            TabAsked::Focus(tab) => {
                self.tabs.focus(tab);
            }

            _ => {}
        }
    }

    fn commands(&self) -> Vec<Command<Chosen>> {
        [(Key::PageDown, true), (Key::PageUp, false)]
            .map(|(key, is_on)| {
                Command::new(Icon::Arrow, "Another tab", Chosen::Turn(is_on))
                    .on(Chord::new(Modifiers::CONTROL, key))
            })
            .into()
    }

    fn can_give_away(&self, _: TabId) -> bool {
        self.gives_away
    }

    fn menu_of_tab(&self, tab: TabId) -> Vec<Vec<Entry<Chosen>>> {
        if !self.adds_to_tabs {
            return Vec::new();
        }

        let name = self.tabs.tab(tab).map_or("", Tab::title);

        vec![vec![entry(&format!("Visit {name}"), Chosen::Visit(tab))]]
    }

    fn menu_of_new_tab(&self) -> Vec<Vec<Entry<Chosen>>> {
        if !self.adds_to_new_tab {
            return Vec::new();
        }

        vec![vec![entry("Elsewhere", Chosen::Elsewhere)]]
    }
}

fn entry(text: &str, means: Chosen) -> Entry<Chosen> {
    Entry {
        means,
        icon: Icon::Plus,
        text: text.to_owned(),
        about: String::new(),
        chords: Vec::new(),
        marked: None,
    }
}

fn rooms(adds_to_tabs: bool, adds_to_new_tab: bool) -> Face<Rooms> {
    let named = |name: &str| {
        let mut tab = Tab::of(Pane::new(String::new()));

        tab.rename(name);
        tab
    };
    let mut tabs = Tabs::with(named("hall"));

    let hall = tabs.focused().id;

    tabs.open_beside_the_focused(named("cellar"));
    tabs.focus(hall);

    face(Rooms {
        tabs,
        adds_to_tabs,
        adds_to_new_tab,
        gives_away: false,
        chosen: Vec::new(),
        opened: 0,
    })
}

fn tab(face: &Face<Rooms>, place: usize) -> TabId {
    face.app.tabs.open()[place].id
}

fn middle_of_tab(face: &Face<Rooms>, place: usize) -> (f32, f32) {
    let chrome = face.chrome.as_ref().unwrap();

    middle(chrome.tab_rect(tab(face, place)).unwrap())
}

fn the_new_tab(face: &Face<Rooms>) -> (f32, f32) {
    let chrome = face.chrome.as_ref().unwrap();

    middle(chrome.part_rect(Part::OpenTab).unwrap())
}

fn right_click(face: &mut Face<Rooms>, at: (f32, f32)) {
    click(face, at, PointerButton::Right);
    face.settle(Instant::now());
}

fn listed(face: &mut Face<Rooms>) -> Vec<String> {
    face.menu_in_use()
        .map(|menu| menu.texts().map(str::to_owned).collect())
        .unwrap_or_default()
}

fn clicks_the_line(face: &mut Face<Rooms>, wanted: &str) {
    let room = face.room_for_menus();
    let measure = face.measure_for_what_is_raised().clone();

    let row = face
        .menu_in_use()
        .unwrap()
        .rows(room, &measure)
        .into_iter()
        .find(|row| row.name == wanted)
        .unwrap();

    click(face, middle(row.rect), PointerButton::Left);
    face.settle(Instant::now());
}

fn goes_by_tab_to(face: &mut Face<Rooms>, who: u64) {
    for _ in 0..20 {
        if face.focused != Some(who) {
            press(face, Key::Tab, Modifiers::NONE);
            face.settle(Instant::now());
        }
    }

    assert_eq!(face.focused, Some(who));
}

fn takes_by_keys(face: &mut Face<Rooms>) {
    face.settle(Instant::now());
    press(face, Key::Enter, Modifiers::NONE);
    face.settle(Instant::now());
}

#[test]
fn control_and_tab_turns_to_another_tab_as_control_and_the_keys_for_pages_do() {
    let mut face = rooms(false, false);

    press(&mut face, Key::PageDown, Modifiers::CONTROL);
    press(&mut face, Key::Tab, Modifiers::CONTROL);
    press(&mut face, Key::Tab, Modifiers::CONTROL | Modifiers::SHIFT);

    assert_eq!(
        face.app.chosen,
        [Chosen::Turn(true), Chosen::Turn(true), Chosen::Turn(false)]
    );
}

#[test]
fn what_a_program_adds_is_in_the_menu_of_the_tab_it_was_asked_for_and_is_chosen_by_the_pointer() {
    let mut face = rooms(true, false);

    let behind = tab(&face, 1);
    let at = middle_of_tab(&face, 1);

    right_click(&mut face, at);

    assert_eq!(listed(&mut face), ["Visit cellar"]);
    assert_eq!(face.tab_with_its_menu(), Some(behind));
    assert_eq!(face.app.tabs.focused().id, tab(&face, 0));

    clicks_the_line(&mut face, "Visit cellar");

    assert_eq!(face.app.chosen, [Chosen::Visit(behind)]);
    assert!(face.over.is_none());
}

#[test]
fn the_menu_of_a_tab_opens_by_keys_and_what_is_chosen_there_is_said() {
    for (key, held) in [
        (Key::Menu, Modifiers::NONE),
        (Key::Function(10), Modifiers::SHIFT),
    ] {
        let mut face = rooms(true, false);

        let shown = tab(&face, 0);
        let the_tab = vde_widgets::named(("tab", shown));

        goes_by_tab_to(&mut face, the_tab);
        press(&mut face, key, held);
        face.settle(Instant::now());

        assert_eq!(listed(&mut face), ["Visit hall"]);

        takes_by_keys(&mut face);

        assert_eq!(face.app.chosen, [Chosen::Visit(shown)]);
    }
}

#[test]
fn a_program_that_adds_nothing_has_the_menu_of_its_tabs_as_before() {
    let mut face = rooms(false, false);

    let at = middle_of_tab(&face, 1);

    right_click(&mut face, at);

    assert!(face.over.is_none());

    face.app.gives_away = true;
    face.lodger = Some(House::opening_by(|_, _| false).lodges("rooms", None));
    face.carries_windows = true;

    right_click(&mut face, at);

    assert_eq!(listed(&mut face), ["Move to new window"]);
}

#[test]
fn what_a_program_adds_stands_in_a_group_of_its_own_before_what_the_toolkit_offers() {
    let mut face = rooms(true, false);

    face.app.gives_away = true;
    face.lodger = Some(House::opening_by(|_, _| false).lodges("rooms", None));
    face.carries_windows = true;

    let groups = face.menu_about_a_tab(tab(&face, 1));
    let texts: Vec<Vec<&str>> = groups
        .iter()
        .map(|group| group.iter().map(|entry| entry.text.as_str()).collect())
        .collect();

    assert_eq!(texts, [vec!["Visit cellar"], vec!["Move to new window"]]);
}

#[test]
fn a_new_tab_without_entries_has_no_menu_and_still_opens_at_once() {
    let mut face = rooms(true, false);

    let plus = the_new_tab(&face);

    assert!(face.page.of(who_of_the_new_tab()).is_none());

    right_click(&mut face, plus);

    assert!(face.over.is_none());
    assert_eq!(face.app.opened, 0);

    click(&mut face, plus, PointerButton::Left);

    assert_eq!(face.app.opened, 1);
}

#[test]
fn a_new_tab_with_entries_offers_them_by_the_right_button_and_opens_at_once_by_the_left() {
    let mut face = rooms(false, true);

    let plus = the_new_tab(&face);

    right_click(&mut face, plus);

    assert_eq!(listed(&mut face), ["Elsewhere"]);
    assert_eq!(face.app.opened, 0);

    clicks_the_line(&mut face, "Elsewhere");

    assert_eq!(face.app.chosen, [Chosen::Elsewhere]);
    assert_eq!(face.app.opened, 0);

    click(&mut face, plus, PointerButton::Left);

    assert_eq!(face.app.opened, 1);
    assert!(face.over.is_none());
}

fn rings_around_the_new_tab(face: &mut Face<Rooms>) -> usize {
    face.settle(Instant::now());

    let chrome = face.chrome.as_ref().unwrap();
    let (x, y) = middle(chrome.part_rect(Part::OpenTab).unwrap());

    face.shapes
        .iter()
        .filter(
            |shape| matches!(shape, Shape::Moving(Moving::Ring { rect, .. }) if rect.holds(x, y)),
        )
        .count()
}

#[test]
fn a_new_tab_that_has_the_keys_is_ringed() {
    let mut face = rooms(false, true);

    assert_eq!(rings_around_the_new_tab(&mut face), 0);

    goes_by_tab_to(&mut face, who_of_the_new_tab());

    assert_eq!(rings_around_the_new_tab(&mut face), 1);
}

#[test]
fn a_new_tab_with_entries_is_reached_and_worked_by_keys() {
    let mut face = rooms(false, true);

    goes_by_tab_to(&mut face, who_of_the_new_tab());
    press(&mut face, Key::Enter, Modifiers::NONE);

    assert_eq!(face.app.opened, 1);

    goes_by_tab_to(&mut face, who_of_the_new_tab());
    press(&mut face, Key::Menu, Modifiers::NONE);
    face.settle(Instant::now());

    assert_eq!(listed(&mut face), ["Elsewhere"]);

    takes_by_keys(&mut face);

    assert_eq!(face.app.chosen, [Chosen::Elsewhere]);
    assert_eq!(face.app.opened, 1);

    goes_by_tab_to(&mut face, who_of_the_new_tab());
    press(&mut face, Key::Function(10), Modifiers::SHIFT);
    face.settle(Instant::now());

    assert_eq!(listed(&mut face), ["Elsewhere"]);

    assert!(matches!(
        face.page.of(who_of_the_new_tab()).unwrap().deed,
        Deed::OpenATab
    ));
}

fn with_a_menu(face: &mut Face<Rooms>, role: Role, name: &str) -> Node {
    let mut all = found(face, |node| node.role == role && node.name == name);

    assert_eq!(all.len(), 1, "{role:?} {name}: {all:#?}");
    all.remove(0)
}

fn asks_aloud_for_the_menu(face: &mut Face<Rooms>, node: &Node) {
    let heard = face.heard(true);

    face.does(heard.does[&node.id], Act::Menu, Instant::now());
    face.settle(Instant::now());
}

#[test]
fn a_screen_reader_is_told_of_the_menus_and_opens_them() {
    let mut face = rooms(true, true);

    let behind = tab(&face, 1);
    let cellar = with_a_menu(&mut face, Role::Tab, "cellar");
    let plus = with_a_menu(&mut face, Role::Button, "New tab");

    assert!(cellar.acts.menu && plus.acts.menu);

    asks_aloud_for_the_menu(&mut face, &cellar);

    assert_eq!(listed(&mut face), ["Visit cellar"]);

    let lines = found(&mut face, |node| node.role == Role::MenuItem);

    assert_eq!(lines.len(), 1);
    assert!(lines[0].states.has(State::Focused));

    takes_by_keys(&mut face);

    assert_eq!(face.app.chosen, [Chosen::Visit(behind)]);

    asks_aloud_for_the_menu(&mut face, &plus);

    assert_eq!(listed(&mut face), ["Elsewhere"]);
}

#[test]
fn a_screen_reader_is_told_of_no_menu_where_there_is_none() {
    let mut face = rooms(false, false);

    let cellar = with_a_menu(&mut face, Role::Tab, "cellar");
    let plus = with_a_menu(&mut face, Role::Button, "New tab");

    assert!(!cellar.acts.menu && !plus.acts.menu);

    asks_aloud_for_the_menu(&mut face, &cellar);
    asks_aloud_for_the_menu(&mut face, &plus);
    point(&mut face, (0.0, 0.0));

    assert!(face.over.is_none());
}
