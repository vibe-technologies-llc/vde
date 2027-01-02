use std::time::{Duration, Instant};

use vde_core::{Key, Modifiers};
use vde_toolkit::{
    App, Desk, GridSaid, Wish,
    config::{Settings, TerminalRightClick},
    sheet::Change,
    wayland::PointerButton,
};

use super::{Terminals, Window, at, says, strike, wait_for, wait_for_text, window};

const SHOWN: &str = "printf 'one two'; read word; echo got $word; read word";

fn set(window: &mut Window, change: impl Fn(&mut Settings) + Send + Sync + 'static) {
    window.says(Change::by(change).into());
    window.hears_what_is_posted();
    window.wishes();
}

fn selects_the_first_word(window: &mut Window) {
    for said in [
        GridSaid::Pressed {
            at: at(1.5, 0.5),
            button: PointerButton::Left,
            times: 2,
        },
        GridSaid::Released {
            at: at(1.5, 0.5),
            button: PointerButton::Left,
        },
    ] {
        says(window, said);
    }
}

fn clicks_right(window: &mut Window, column: f32) {
    for said in [
        GridSaid::Pressed {
            at: at(column, 0.5),
            button: PointerButton::Right,
            times: 1,
        },
        GridSaid::Released {
            at: at(column, 0.5),
            button: PointerButton::Right,
        },
    ] {
        says(window, said);
    }
}

fn is_lit(terminals: &Terminals) -> bool {
    let screen = terminals.focused().unwrap().screen();

    screen.cells().cursor.is_some()
}

#[test]
fn what_is_selected_is_copied_at_once_only_where_that_is_asked_for() {
    let mut window = window(SHOWN);

    wait_for_text(&mut window, 0, "one two");
    window.wishes();
    selects_the_first_word(&mut window);

    assert_eq!(window.wishes(), [Wish::CopyPrimary("one".to_owned())]);

    set(&mut window, |settings| {
        settings.terminal.copies_on_select = true;
    });
    selects_the_first_word(&mut window);

    assert_eq!(
        window.wishes(),
        [
            Wish::Copy("one".to_owned()),
            Wish::CopyPrimary("one".to_owned())
        ]
    );
}

#[test]
fn a_program_copies_only_where_it_may_and_only_from_the_tab_in_use() {
    const COPIES: &str = "stty -echo; echo up; \
        while read word; do printf '\\033]52;c;aGk=\\007'; echo said $word; done";

    let mut window = window(COPIES);

    let copied = |window: &mut Window, letter: char, row: usize| {
        strike(window, Key::Letter(letter), Modifiers::NONE);
        strike(window, Key::Enter, Modifiers::NONE);
        wait_for_text(window, row, &format!("said {letter}"));
        window.wishes().contains(&Wish::Copy("hi".to_owned()))
    };

    wait_for_text(&mut window, 0, "up");

    assert!(copied(&mut window, 'a', 1));

    set(&mut window, |settings| {
        settings.terminal.lets_programs_copy = false;
    });

    assert!(!copied(&mut window, 'b', 2));
}

#[test]
fn the_right_button_pastes_or_extends_what_is_selected_where_that_is_chosen() {
    let mut window = window(SHOWN);

    wait_for_text(&mut window, 0, "one two");
    set(&mut window, |settings| {
        settings.terminal.right_click = TerminalRightClick::Paste;
    });
    clicks_right(&mut window, 1.5);

    assert_eq!(window.wishes(), [Wish::Paste]);

    set(&mut window, |settings| {
        settings.terminal.right_click = TerminalRightClick::Extend;
    });
    selects_the_first_word(&mut window);
    window.wishes();
    clicks_right(&mut window, 5.5);

    assert_eq!(window.wishes(), [Wish::CopyPrimary("one two".to_owned())]);
}

#[test]
fn closing_asks_nothing_where_that_is_turned_off() {
    let mut window = window("set -m; sleep 5; echo");

    window.hears_what_is_posted();
    wait_for(&mut window, |window| {
        let shell = window.app().focused().unwrap().shell();

        shell.is_some_and(|shell| shell.running().is_some())
    });
    window.wishes();
    window.is_asked_to_close();

    assert!(!window.wishes().contains(&Wish::Close));

    set(&mut window, |settings| {
        settings.terminal.asks_before_closing = false;
    });
    window.is_asked_to_close();

    assert!(window.wishes().contains(&Wish::Close));
}

#[test]
fn a_cursor_blinks_only_where_that_is_asked_for() {
    let mut window = window(SHOWN);

    wait_for_text(&mut window, 0, "one two");
    window.app_mut().keys_came(&mut Desk::default());
    window.hears_what_is_posted();

    assert!(is_lit(window.app()));
    assert_eq!(window.app().catches_up_at(), None);

    set(&mut window, |settings| {
        settings.terminal.cursor_blinks = true;
    });

    let turns_at = window.app().catches_up_at().unwrap();

    assert!(turns_at > Instant::now());

    wait_for(&mut window, |window| !is_lit(window.app()));

    assert!(Instant::now() >= turns_at);

    wait_for(&mut window, |window| is_lit(window.app()));
}

#[test]
fn padding_weight_and_ligatures_reach_the_letters() {
    let mut window = window(SHOWN);

    wait_for_text(&mut window, 0, "one two");

    let columns = window.app().focused().unwrap().screen().cells().columns;

    set(&mut window, |settings| {
        settings.terminal.padding = 40;
        settings.terminal.weight = 600;
        settings.terminal.ligatures = true;
    });
    window.waits(Duration::ZERO);
    window.hears_what_is_posted();
    window.hears_what_is_posted();

    let cells = window.app().focused().unwrap().screen().cells();

    assert!(cells.columns < columns);
    assert_eq!(cells.lettered.weight, 600);
    assert_eq!(cells.lettered.bold_weight, 900);
    assert!(cells.lettered.joins);
}
