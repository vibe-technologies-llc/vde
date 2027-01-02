mod carrying;
mod finding;
mod keeping;
mod keybinds;
mod panes;
mod reaching;
mod settings;
mod there;

use std::{
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use vde_core::{Key, KeyEvent, Modifiers, Stroke};
use vde_toolkit::{
    App, Desk, GridAt, GridSaid, Offscreen, TabAsked, Wish,
    config::{Settings, TerminalCursor},
    render::{CellCursorShape, CellText},
    sheet::Change,
    wayland::PointerButton,
    widgets::Measure,
};

use super::{Message, Terminals};
use crate::{asked::Start, pane::Pane};

const DEADLINE: Duration = Duration::from_secs(5);

type Window = Offscreen<Terminals>;

fn running(script: &str) -> Start {
    Start {
        folder: Some("/".into()),
        command: ["/bin/sh", "-c", script].map(Into::into).to_vec(),
        ..Start::default()
    }
}

fn window(script: &str) -> Window {
    let settings = Settings::default();

    Offscreen::of(
        Terminals::starting(running(script)),
        &settings,
        Measure::like(1.0, 8.0, 17.0),
    )
}

fn written_in(pane: &Pane) -> Vec<String> {
    pane.screen()
        .cells()
        .rows
        .iter()
        .map(|row| {
            let mut text = String::new();

            for letter in &row.letters {
                while text.chars().count() < usize::from(letter.columns.start) {
                    text.push(' ');
                }

                match &letter.text {
                    CellText::Letter(letter) => text.push(*letter),
                    CellText::Joined(joined) | CellText::Run(joined) => text.push_str(joined),
                }
            }

            text
        })
        .collect()
}

fn written(window: &Window) -> Vec<String> {
    written_in(window.app().focused().unwrap())
}

fn wait_for(window: &mut Window, holds: impl Fn(&mut Window) -> bool) {
    let begun = Instant::now();

    loop {
        window.hears_what_is_posted();

        if holds(window) {
            return;
        }

        assert!(begun.elapsed() < DEADLINE, "{:?}", written(window));

        thread::sleep(Duration::from_millis(2));
    }
}

fn wait_for_text(window: &mut Window, row: usize, text: &str) {
    wait_for(window, |window| {
        written(window).get(row).is_some_and(|row| row == text)
    });
}

fn strike(window: &mut Window, key: Key, held: Modifiers) {
    let text = match key {
        Key::Letter(letter) if held.is_empty() => letter.to_string(),
        _ => String::new(),
    };

    window.types(&KeyEvent {
        text,
        ..KeyEvent::pressed(key, held)
    });
}

fn says(window: &mut Window, said: GridSaid) {
    let pane = window.app().focused().unwrap().id;

    window.says(Message::Grid(pane, said));
}

fn at(column: f32, row: f32) -> GridAt {
    GridAt {
        column,
        row,
        pixels: (column * 8.0, row * 17.0),
        held: Modifiers::NONE,
    }
}

#[test]
fn what_is_typed_reaches_the_program_and_what_it_answers_is_shown() {
    let mut window = window("stty -echo; echo ready; read word; echo got $word; read word");

    wait_for_text(&mut window, 0, "ready");

    for letter in "mauve".chars() {
        strike(&mut window, Key::Letter(letter), Modifiers::NONE);
    }

    strike(&mut window, Key::Enter, Modifiers::NONE);
    wait_for_text(&mut window, 1, "got mauve");
}

#[test]
fn only_the_rows_that_changed_are_set_again() {
    let mut window = window("stty -echo; printf 'one\\ntwo\\n'; read word; echo $word; read word");

    wait_for_text(&mut window, 1, "two");

    let before = window
        .app()
        .focused()
        .unwrap()
        .screen()
        .cells()
        .rows
        .clone();

    window.hears_what_is_posted();

    assert!(
        before
            .iter()
            .zip(&window.app().focused().unwrap().screen().cells().rows)
            .all(|(one, other)| Arc::ptr_eq(one, other))
    );

    says(&mut window, GridSaid::Written("three\r".to_owned()));
    wait_for_text(&mut window, 2, "three");

    let after = &window.app().focused().unwrap().screen().cells().rows;
    let same: Vec<bool> = before
        .iter()
        .zip(after)
        .map(|(one, other)| Arc::ptr_eq(one, other))
        .collect();

    assert!(same[0] && same[1] && !same[2] && same[5..].iter().all(|same| *same));
}

#[test]
fn a_title_names_the_tab_and_the_program_does_once_it_is_taken_back() {
    let mut window =
        window("printf '\\033]2;Mail\\007up'; read word; printf '\\033]2;\\007down'; read word");

    wait_for(&mut window, |window| window.app().title() == "Mail");
    says(&mut window, GridSaid::Written("\r".to_owned()));
    wait_for(&mut window, |window| window.app().title() == "sh");
}

#[test]
fn a_tab_closes_with_its_program_and_the_window_with_the_last() {
    let mut window = window("read word");

    let first = window.app().tabs.focused().id;

    window
        .app_mut()
        .opens_a_tab(running("echo second; read word"));
    window.says(Message::NextTab);
    window.says(Message::NextTab);
    wait_for_text(&mut window, 0, "second");

    assert_eq!(window.app().tabs.open().len(), 2);

    says(&mut window, GridSaid::Written("\r".to_owned()));
    wait_for(&mut window, |window| window.app().tabs.open().len() == 1);

    assert_eq!(window.app().tabs.focused().id, first);

    window.wishes();
    says(&mut window, GridSaid::Written("\r".to_owned()));
    wait_for(&mut window, |window| window.wishes().contains(&Wish::Close));
}

#[test]
fn a_tab_with_a_running_program_is_closed_only_after_a_question() {
    let mut window = window("stty -echo; echo up; set -m; sleep 5; echo");

    window.app_mut().opens_a_tab(running("read word"));
    window.app_mut().tabs.focus_at(0);
    window.says(Message::UsualZoom);
    wait_for_text(&mut window, 0, "up");
    wait_for(&mut window, |window| {
        let app = window.app();

        !app.running_in(app.tabs.focused()).is_empty()
    });

    let tab = window.app().tabs.focused().id;
    let mut desk = Desk::default();

    window.app_mut().closes(tab, &mut desk);

    assert_eq!(window.app().tabs.open().len(), 2);

    window.says(Message::CloseForSure(tab));

    assert_eq!(window.app().tabs.open().len(), 1);
}

#[test]
fn a_tab_moved_to_another_window_goes_on_where_it_was() {
    let mut first = window("stty -echo; echo here; read word; echo got $word; read word");
    let mut second = window("echo other; read word");

    wait_for_text(&mut first, 0, "here");
    wait_for_text(&mut second, 0, "other");

    let tab = first.app().tabs.focused().id;
    let mut desk = Desk::default();

    assert!(first.app().can_give_away(tab));

    let parcel = first.app_mut().tab_leaves(tab, &mut desk).unwrap();

    second.app_mut().tab_arrives(parcel, 1, &mut desk);
    second.says(Message::UsualZoom);
    drop(first);

    assert_eq!(second.app().tabs.focused().id, tab);

    wait_for_text(&mut second, 0, "here");
    says(&mut second, GridSaid::Written("mauve\r".to_owned()));
    wait_for_text(&mut second, 1, "got mauve");

    assert_eq!(second.app().tabs.open().len(), 2);
}

#[test]
fn what_is_dragged_over_is_chosen_and_kept_as_the_primary_selection() {
    let mut window = window("stty -echo; echo alpha beta gamma; read word");

    wait_for_text(&mut window, 0, "alpha beta gamma");
    window.wishes();

    let pressed = |times| GridSaid::Pressed {
        at: at(6.2, 0.5),
        button: PointerButton::Left,
        times,
    };
    let released = |column| GridSaid::Released {
        at: at(column, 0.5),
        button: PointerButton::Left,
    };

    says(&mut window, pressed(1));
    says(
        &mut window,
        GridSaid::Dragged {
            at: at(9.8, 0.5),
            button: PointerButton::Left,
        },
    );
    says(&mut window, released(9.8));

    assert_eq!(window.wishes(), [Wish::CopyPrimary("beta".to_owned())]);

    window.hears_what_is_posted();

    let row = Arc::clone(&window.app().focused().unwrap().screen().cells().rows[0]);

    assert_eq!(row.grounds.len(), 1);
    assert_eq!(row.grounds[0].columns, 6..10);

    says(&mut window, pressed(3));
    says(&mut window, released(6.2));

    assert_eq!(
        window.wishes(),
        [Wish::CopyPrimary("alpha beta gamma".to_owned())]
    );

    says(&mut window, pressed(1));
    says(&mut window, released(6.2));

    assert_eq!(window.wishes(), []);
}

#[test]
fn a_program_that_asks_for_the_mouse_is_told_of_it_until_shift_is_held() {
    let mut window = window(
        "stty raw -echo; printf '\\033[?1000h\\033[?1006hup'; head -c 9 | cat -v; read word",
    );

    wait_for_text(&mut window, 0, "up");
    window.wishes();

    let mut shifted = at(2.5, 1.5);

    shifted.held = Modifiers::SHIFT;
    says(
        &mut window,
        GridSaid::Pressed {
            at: shifted,
            button: PointerButton::Middle,
            times: 1,
        },
    );

    assert_eq!(window.wishes(), [Wish::PastePrimary]);

    says(
        &mut window,
        GridSaid::Pressed {
            at: at(2.5, 1.5),
            button: PointerButton::Left,
            times: 1,
        },
    );
    wait_for_text(&mut window, 0, "up^[[<0;3;2M");
}

#[test]
fn many_lines_are_pasted_at_once_only_where_the_program_takes_them_as_one() {
    let mut window = window(
        "stty -echo; echo up; read word; stty raw; printf '\\033[?2004hon'; head -c 15 | cat -v; \
         read word",
    );
    let lines = || GridSaid::Pasted("a\nb".to_owned());

    wait_for_text(&mut window, 0, "up");
    says(&mut window, lines());
    thread::sleep(Duration::from_millis(50));
    window.hears_what_is_posted();

    assert!(!written(&window)[1].contains("on"));

    says(&mut window, GridSaid::Written("\r".to_owned()));
    wait_for_text(&mut window, 1, "on");
    says(&mut window, lines());
    wait_for(&mut window, |window| {
        written(window)[2].trim() == "b^[[201~"
    });

    assert_eq!(written(&window)[1], "on^[[200~a");
}

#[test]
fn a_look_back_moves_the_lines_and_a_key_comes_back_to_the_end() {
    let mut window = window("stty -echo; seq 1 200; read word; read word");
    let first = |window: &Window| written(window)[0].clone();

    wait_for(&mut window, |window| {
        written(window).iter().any(|row| row == "200")
    });

    let end = first(&window);

    window.says(Message::Scroll(vde_vt::Scroll::ToTheTop));
    window.hears_what_is_posted();

    assert_eq!(first(&window), "1");

    says(&mut window, GridSaid::ScrolledTo(10.0));
    window.hears_what_is_posted();

    assert_eq!(first(&window), "11");

    strike(&mut window, Key::Letter('x'), Modifiers::NONE);
    window.hears_what_is_posted();

    assert_eq!(first(&window), end);
}

#[test]
fn a_changed_setting_is_worn_at_once() {
    let mut window = window("stty -echo; echo up; read word");

    wait_for_text(&mut window, 0, "up");

    let ground = window.app().focused().unwrap().screen().ground();

    window.app_mut().keys_came(&mut Desk::default());
    window.says(
        Change::by(|settings| {
            settings.terminal.colours = Some("solarized-light".to_owned());
            settings.terminal.cursor = TerminalCursor::Bar;
            settings.terminal.zoom = 200;
        })
        .into(),
    );
    window.hears_what_is_posted();
    window.hears_what_is_posted();

    let screen = window.app().focused().unwrap().screen();

    assert_ne!(screen.ground(), ground);
    assert_eq!(
        screen.cells().cursor.as_ref().unwrap().shape,
        CellCursorShape::Beam
    );
    assert!(screen.cells().columns < 80);
}

#[test]
fn a_program_that_is_not_there_is_named_in_its_tab() {
    let start = Start {
        command: vec!["/nowhere/at-all".into()],
        ..Start::default()
    };
    let window: Window = Offscreen::of(
        Terminals::starting(start),
        &Settings::default(),
        Measure::like(1.0, 8.0, 17.0),
    );

    assert!(window.app().focused().unwrap().shell().is_none());
    assert_eq!(window.app().title(), "at-all");
}

#[test]
fn the_settings_open_as_a_tab_of_their_own() {
    let mut window = window("read word");

    window
        .app_mut()
        .tab_asked(TabAsked::OpenTheSettings, &mut Desk::default());

    assert!(window.app().own.is_in_front());

    window.says(Message::CloseTheTab);

    assert!(!window.app().own.is_in_front());
}

#[test]
fn f11_fills_the_screen_and_gives_it_back() {
    let mut window = window("read word");

    window.wishes();
    strike(&mut window, Key::Function(11), Modifiers::NONE);

    assert_eq!(window.wishes(), [Wish::FillTheScreen(true)]);

    window.fills_the_screen(true);
    strike(&mut window, Key::Function(11), Modifiers::NONE);

    assert_eq!(window.wishes(), [Wish::FillTheScreen(false)]);
}

#[test]
fn f11_does_not_reach_a_program_that_asks_to_hear_of_every_key() {
    let mut window = window("stty raw -echo; printf '\\033[>31u'; echo up; exec cat -v");

    wait_for_text(&mut window, 0, "up");

    let f11 = KeyEvent::pressed(Key::Function(11), Modifiers::NONE);

    window.types(&f11);
    window.types(&KeyEvent {
        stroke: Stroke::Release,
        ..f11
    });
    strike(&mut window, Key::Letter('a'), Modifiers::NONE);
    wait_for(&mut window, |window| {
        written(window).iter().any(|row| row.contains("[97"))
    });

    let heard = written(&window).join("\n");

    assert!(!heard.contains("[23"), "{heard}");
}

#[test]
fn terminal_window_passes_the_window_check() {
    let mut window = window("sleep 5");

    window.is_sized(800, 500);
    window.check().assert_clean();
}
