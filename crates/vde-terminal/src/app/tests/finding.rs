use vde_core::{Key, Modifiers};
use vde_toolkit::{App, Desk, GridSaid, render::CellCursorShape, widgets::Entry};

use super::{Window, says, strike, wait_for, wait_for_text, window, written};
use crate::{
    app::{Find, Message},
    searching::Found,
};

fn found(window: &Window) -> Option<Found> {
    window.app().finding.found
}

fn wait_for_matches(window: &mut Window, count: usize, place: Option<usize>) {
    wait_for(window, |window| {
        found(window) == Some(Found::Matches { count, place })
    });
}

fn grounds(window: &Window, row: usize) -> usize {
    window.app().focused().unwrap().screen().cells().rows[row]
        .grounds
        .len()
}

#[test]
fn every_match_is_marked_and_walked_through_and_escape_ends_it() {
    let mut window =
        window("stty -echo; printf 'lake\\nLake lake\\nshore\\n'; read word; read word");

    wait_for_text(&mut window, 2, "shore");
    strike(
        &mut window,
        Key::Letter('f'),
        Modifiers::CONTROL | Modifiers::SHIFT,
    );

    for letter in "lake".chars() {
        strike(&mut window, Key::Letter(letter), Modifiers::NONE);
    }

    wait_for_matches(&mut window, 3, Some(3));
    window.hears_what_is_posted();

    assert_eq!([0, 1, 2].map(|row| grounds(&window, row)), [1, 2, 0]);

    strike(&mut window, Key::Enter, Modifiers::NONE);
    wait_for_matches(&mut window, 3, Some(2));
    strike(&mut window, Key::Function(3), Modifiers::NONE);
    strike(&mut window, Key::Function(3), Modifiers::NONE);
    wait_for_matches(&mut window, 3, Some(1));
    window.says(Message::Find(Find::MatchCase(true)));
    wait_for_matches(&mut window, 2, Some(2));
    strike(&mut window, Key::Escape, Modifiers::NONE);
    window.hears_what_is_posted();

    assert_eq!([0, 1].map(|row| grounds(&window, row)), [0, 0]);
    assert_eq!(found(&window), None);

    strike(&mut window, Key::Letter('x'), Modifiers::NONE);
    strike(&mut window, Key::Enter, Modifiers::NONE);

    assert_eq!(window.app().finding.sought, "lake");
}

fn cursor(window: &Window) -> CellCursorShape {
    let pane = window.app().focused().unwrap();

    pane.screen().cells().cursor.as_ref().unwrap().shape
}

#[test]
fn the_cursor_is_hollow_while_a_search_is_typed_and_full_once_the_text_has_the_keys() {
    let mut window = window("stty -echo; echo lake; read word");

    window.app_mut().keys_came(&mut Desk::default());
    wait_for_text(&mut window, 0, "lake");

    assert_eq!(cursor(&window), CellCursorShape::Block);

    window.says(Message::Find(Find::Open));
    wait_for(&mut window, |window| {
        cursor(window) == CellCursorShape::Hollow
    });
    says(&mut window, GridSaid::Entered);
    wait_for(&mut window, |window| {
        cursor(window) == CellCursorShape::Block
    });
}

#[test]
fn a_pattern_is_heeded_only_where_asked_for_and_a_broken_one_is_named() {
    let mut window = window("stty -echo; echo 'a1 b2 c.'; read word");

    wait_for_text(&mut window, 0, "a1 b2 c.");
    window.says(Message::Find(Find::Open));
    window.says(Message::Find(Find::Sought("[a-z]\\d".to_owned())));
    wait_for_matches(&mut window, 0, None);
    window.says(Message::Find(Find::Pattern(true)));
    wait_for_matches(&mut window, 2, Some(2));
    window.says(Message::Find(Find::Sought("(".to_owned())));
    wait_for(&mut window, |window| {
        found(window) == Some(Found::NoPattern)
    });
}

#[test]
fn what_is_written_during_a_search_is_found_too_and_the_match_shown_stays() {
    let mut window = window("stty -echo; echo lake; echo lake; read word; echo lake; read word");

    wait_for_text(&mut window, 1, "lake");
    window.says(Message::Find(Find::Open));
    window.says(Message::Find(Find::Sought("lake".to_owned())));
    wait_for_matches(&mut window, 2, Some(2));
    window.says(Message::Find(Find::Previous));
    says(&mut window, GridSaid::Written("\r".to_owned()));
    wait_for_matches(&mut window, 3, Some(1));

    assert_eq!(written(&window)[2], "lake");
}

#[test]
fn the_menu_of_a_command_copies_and_selects_what_it_wrote() {
    let script = "stty -echo; \
         printf '\\033]133;A\\007$ \\033]133;B\\007ls\\n\\033]133;C\\007one\\ntwo\\n\
         \\033]133;D;0\\007\\033]133;A\\007$ '; read word";
    let mut window = window(script);

    wait_for_text(&mut window, 2, "two");

    let menu = crate::view::menu_of(&window.app().focused().unwrap().offered());
    let texts: Vec<&str> = menu
        .iter()
        .flatten()
        .map(|Entry { text, .. }| text.as_str())
        .collect();

    assert!(texts.contains(&"Copy output") && texts.contains(&"Select output"));

    window.wishes();
    strike(
        &mut window,
        Key::Letter('o'),
        Modifiers::CONTROL | Modifiers::SHIFT,
    );

    assert_eq!(
        window.wishes(),
        [vde_toolkit::Wish::Copy("one\ntwo".to_owned())]
    );
}

#[test]
fn the_command_above_is_named_while_its_output_is_looked_through() {
    let script = "stty -echo; \
         printf '\\033]133;A\\007$ \\033]133;B\\007count\\n\\033]133;C\\007'; seq 1 200; \
         printf '\\033]133;D;1\\007\\033]133;A\\007$ '; read word";
    let mut window = window(script);

    wait_for(&mut window, |window| {
        written(window).iter().any(|row| row == "200")
    });
    window.says(Message::Scroll(vde_vt::Scroll::PageUp));
    window.hears_what_is_posted();

    let (text, begins) = {
        let pane = window.app().focused().unwrap();
        let (command, _) = pane.command_above().unwrap();

        (command.text.clone(), command.begins)
    };

    assert!(text.contains("count"));

    window.says(Message::Reach(crate::app::Reach::Line(begins)));
    window.hears_what_is_posted();

    assert_eq!(written(&window)[0], "$ count");
    assert!(window.app().focused().unwrap().command_above().is_none());

    window.says(Message::Scroll(vde_vt::Scroll::ToTheBottom));
    strike(
        &mut window,
        Key::Left,
        Modifiers::CONTROL | Modifiers::SHIFT,
    );
    window.hears_what_is_posted();

    assert_eq!(written(&window)[0], "$ count");
}
