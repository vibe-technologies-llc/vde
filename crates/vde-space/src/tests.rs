use std::{ffi::OsString, path::PathBuf, time::Duration};

use vde_core::{Key, KeyEvent, Modifiers};
use vde_toolkit::{
    App, Desk, Heeded, Input, Offscreen, Wish,
    config::Settings,
    wayland::PointerButton,
    widgets::{Measure, Rect},
};

use crate::{
    app::{Deed, Message, SpaceApp},
    count::Snapshot,
    imagined::{GB, a_large_tree, empty_home, half_counted_home, home},
    rings::{Hit, Order, Trail},
};

const WHOLE: Rect = Rect::new(0.0, 0.0, 1000.0, 700.0);

fn app_with(snapshot: Snapshot) -> SpaceApp {
    SpaceApp::imagined(
        snapshot.root_path.clone(),
        PathBuf::from("/home/person"),
        snapshot,
    )
}

fn window_of(snapshot: Snapshot) -> Offscreen<SpaceApp> {
    Offscreen::of(
        app_with(snapshot),
        &Settings::default(),
        Measure::like(1.0, 8.0, 17.0),
    )
}

fn trail(names: &[&str]) -> Trail {
    names.iter().map(OsString::from).collect()
}

fn heard(app: &mut SpaceApp, input: Input<'_>, desk: &mut Desk<Message>) -> Heeded {
    app.hears(input, WHOLE, &Measure::like(1.0, 8.0, 17.0), desk)
}

fn strike(app: &mut SpaceApp, modifiers: Modifiers, key: Key, desk: &mut Desk<Message>) -> Heeded {
    heard(app, Input::Key(&KeyEvent::pressed(key, modifiers)), desk)
}

fn place_of(app: &SpaceApp, names: &[&str]) -> (f32, f32) {
    app.rings
        .borrow()
        .middle_of(&app.snapshot.root, &trail(names))
        .unwrap()
}

fn press(window: &mut Offscreen<SpaceApp>, names: &[&str], button: PointerButton) -> Heeded {
    let mut desk = Desk::default();
    let at = place_of(window.app(), names);

    let heeded = heard(window.app_mut(), Input::Pressed(at, button), &mut desk);

    heard(window.app_mut(), Input::Released(at, button), &mut desk);
    heeded
}

#[test]
fn the_arrows_choose_enter_opens_and_backspace_goes_up() {
    let mut app = app_with(home());
    let mut desk = Desk::default();
    let plain = Modifiers::NONE;

    strike(&mut app, plain, Key::Down, &mut desk);

    assert_eq!(app.chosen, [trail(&["Videos"])]);

    strike(&mut app, plain, Key::Down, &mut desk);

    assert_eq!(app.chosen, [trail(&["Projects"])]);

    strike(&mut app, plain, Key::Up, &mut desk);
    strike(&mut app, plain, Key::Enter, &mut desk);

    assert_eq!(app.trail, trail(&["Videos"]));
    assert_eq!(app.chosen, [trail(&["Videos", "Harbour film"])]);

    strike(&mut app, plain, Key::Backspace, &mut desk);

    assert!(app.trail.is_empty());
    assert_eq!(app.chosen, [trail(&["Videos"])]);
}

#[test]
fn several_are_chosen_with_ctrl_and_what_lies_in_another_is_not_summed_twice() {
    let mut window = window_of(home());
    let mut desk = Desk::default();

    press(&mut window, &["Videos", "Trip north"], PointerButton::Left);
    heard(window.app_mut(), Input::Held(Modifiers::CONTROL), &mut desk);
    press(&mut window, &["Games"], PointerButton::Left);
    press(&mut window, &["Games", "Nordic"], PointerButton::Left);

    assert_eq!(window.app().chosen.len(), 3);
    assert_eq!(window.app().bytes_chosen(), 76 * GB);

    press(&mut window, &["Games"], PointerButton::Left);

    assert_eq!(window.app().bytes_chosen(), 60 * GB);
}

#[test]
fn several_go_to_the_trash_at_once_and_one_undo_brings_all_of_them_back() {
    let mut window = window_of(home());

    let before = window.app().snapshot.root.clone();

    window.app_mut().chosen = vec![
        trail(&["Games"]),
        trail(&["Videos", "Archive"]),
        trail(&["Games", "Nordic"]),
    ];
    window.says(Message::Does(Deed::Bin));

    let app = window.app();
    let undo = app.undo.as_ref().unwrap();

    assert_eq!(undo.gone.names, ["Games", "Archive"]);
    assert_eq!(app.snapshot.root.bytes, before.bytes - 56 * GB);
    assert!(app.node_of(&trail(&["Games"])).is_none());

    window.says(Message::Undo);

    assert!(window.app().undo.is_none());
    assert_eq!(window.app().snapshot.root, before);
}

#[test]
fn what_stays_keeps_its_colour_when_something_is_moved_to_the_trash() {
    let mut window = window_of(home());
    let tones = |window: &Offscreen<SpaceApp>| -> Vec<(String, usize)> {
        let rows = window.app().rows();

        rows.into_iter().map(|row| (row.shown, row.tone)).collect()
    };

    let before = tones(&window);

    window.app_mut().chosen = vec![trail(&["Games"])];
    window.says(Message::Does(Deed::Bin));

    let after = tones(&window);

    assert_eq!(after.len() + 1, before.len());
    assert!(after.iter().all(|row| before.contains(row)));

    window.says(Message::Undo);

    assert_eq!(tones(&window), before);
}

#[test]
fn escape_leaves_the_search_then_stops_the_scan_and_then_closes() {
    let mut app = app_with(half_counted_home());
    let mut desk = Desk::default();
    let plain = Modifiers::NONE;

    app.update(Message::Seek("harbour".to_owned()), &mut desk);

    assert!(!app.found.is_empty());

    strike(&mut app, plain, Key::Escape, &mut desk);

    assert!(app.sought.is_empty() && app.is_counting());

    strike(&mut app, plain, Key::Escape, &mut desk);

    assert!(app.snapshot.is_stopped && !desk.wishes().contains(&Wish::Close));

    strike(&mut app, plain, Key::Escape, &mut desk);

    assert!(desk.wishes().contains(&Wish::Close));
}

#[test]
fn back_returns_to_the_folder_before_and_else_goes_up() {
    let mut app = app_with(home());
    let mut desk = Desk::default();

    app.update(
        Message::DoesTo(trail(&["Videos", "Harbour film"]), Deed::Open),
        &mut desk,
    );

    assert_eq!(app.trail, trail(&["Videos", "Harbour film"]));

    app.update(Message::Back, &mut desk);

    assert!(app.trail.is_empty());

    app.trail = trail(&["Videos"]);
    app.update(Message::Back, &mut desk);

    assert!(app.trail.is_empty());
}

#[test]
fn a_second_press_on_a_part_opens_it_however_deep_it_lies_and_the_middle_goes_up() {
    let mut window = window_of(home());
    let film = ["Videos", "Harbour film"];

    press(&mut window, &film, PointerButton::Left);

    assert!(window.app().trail.is_empty());

    press(&mut window, &film, PointerButton::Left);

    assert_eq!(window.app().trail, trail(&film));

    window.says(Message::Nothing);

    let middle = window.app().rings.borrow().middle();
    let pressed = Input::Pressed(middle, PointerButton::Left);

    heard(window.app_mut(), pressed, &mut Desk::default());

    assert_eq!(window.app().trail, trail(&["Videos"]));
}

#[test]
fn a_right_click_chooses_the_part_and_keeps_several_that_were_chosen() {
    let mut window = window_of(home());

    assert_eq!(
        press(&mut window, &["Games"], PointerButton::Right),
        Heeded::Anew
    );
    assert_eq!(window.app().chosen, [trail(&["Games"])]);

    window.app_mut().chosen = vec![trail(&["Games"]), trail(&["Photos"])];
    press(&mut window, &["Photos"], PointerButton::Right);

    assert_eq!(window.app().chosen.len(), 2);
}

#[test]
fn a_pointer_within_one_part_draws_nothing_anew_and_details_come_once_it_rests() {
    let mut window = window_of(home());
    let mut desk = Desk::default();
    let (x, y) = place_of(window.app(), &["Games"]);

    let first = heard(window.app_mut(), Input::Pointed(Some((x, y))), &mut desk);

    window.says(Message::Nothing);

    let again = heard(
        window.app_mut(),
        Input::Pointed(Some((x + 1.0, y))),
        &mut desk,
    );

    assert_eq!((first, again), (Heeded::Anew, Heeded::AsBefore));
    assert!(matches!(
        window.app().rings.borrow().lit,
        Some(Hit::Part(_))
    ));
    assert!(!window.app().is_detailed);

    heard(window.app_mut(), Input::Rested((x + 1.0, y)), &mut desk);

    assert!(window.app().is_detailed);

    assert_eq!(
        heard(window.app_mut(), Input::Pointed(None), &mut desk),
        Heeded::Anew
    );
    assert!(!window.app().is_detailed);
}

#[test]
fn what_is_searched_for_is_found_at_any_depth_with_the_largest_first() {
    let mut app = app_with(home());
    let mut desk = Desk::default();

    app.update(Message::Seek("HARBOUR".to_owned()), &mut desk);

    let found: Vec<_> = app
        .found
        .iter()
        .map(|found| (found.shown.as_str(), found.lies_in.as_str()))
        .collect();

    assert_eq!(
        found,
        [
            ("Harbour film", "Videos"),
            ("harbour-site", "Projects"),
            ("harbour-film-4k.mov", "Videos › Harbour film › Exports"),
        ]
    );

    app.chosen = vec![app.found[2].trail.clone()];
    app.update(Message::OpensWhatIsFound, &mut desk);

    assert_eq!(app.trail, trail(&["Videos", "Harbour film", "Exports"]));
    assert_eq!(app.chosen[0].last().unwrap(), "harbour-film-4k.mov");
}

#[test]
fn rows_are_put_in_order_by_name_and_keep_their_colour() {
    let mut app = app_with(home());

    app.order = Order::Name;

    let rows: Vec<_> = app
        .rows()
        .into_iter()
        .map(|row| (row.shown, row.tone))
        .collect();

    assert_eq!(rows[0], ("Caches".to_owned(), 5));
    assert_eq!(rows[5], ("Videos".to_owned(), 0));
    assert_eq!(rows[6].0, "9 smaller items");
}

#[test]
fn nothing_wakes_while_it_rests() {
    for snapshot in [home(), half_counted_home(), empty_home()] {
        let mut window = window_of(snapshot);

        assert_eq!(window.app().catches_up_at(), None);
        assert!(!window.app_mut().catches_up());
    }
}

#[test]
fn the_rings_turn_from_where_they_were_and_then_rest() {
    let mut window = window_of(a_large_tree());

    window.app_mut().trail = trail(&["F 1"]);
    window.app_mut().is_turned_from(Vec::new(), 0.0);

    assert!(window.app().catches_up_at().is_some());

    let mut pictures = 0;

    while window.app().catches_up_at().is_some() {
        std::thread::sleep(Duration::from_millis(8));
        window.hears_what_is_posted();
        pictures += 1;
    }

    assert!((5..80).contains(&pictures), "{pictures}");
    assert!(window.app().before().is_none());
}

#[test]
fn everything_is_reached_and_named_with_the_keyboard() {
    let mut window = window_of(home());

    window.app_mut().chosen = vec![trail(&["Videos"])];
    window.says(Message::Nothing);

    let walked = window.walks_by_keys();

    assert_eq!(walked.nameless, Vec::<String>::new());
    assert_eq!(walked.unreached, Vec::<String>::new());
    assert!(walked.stops > 8, "{}", walked.stops);
}
