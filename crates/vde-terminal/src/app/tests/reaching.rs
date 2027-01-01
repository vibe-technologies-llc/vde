use std::{env, fs, process};

use vde_core::{Key, Modifiers};
use vde_toolkit::{
    GridAt, GridSaid,
    render::{CellText, Underlined},
    wayland::PointerButton,
};

use super::{Window, at, says, strike, wait_for, wait_for_text, window};
use crate::{
    app::{Message, Reach, Terminals},
    asked::Start,
    pane::{Pane, Wanted},
    things::{Opens, Spot},
};

fn pane(window: &Window) -> &Pane {
    window.app().focused().unwrap()
}

fn underlined(window: &Window, row: usize) -> Vec<std::ops::Range<u16>> {
    pane(window).screen().cells().rows[row]
        .lines
        .iter()
        .filter(|line| line.underlined == Underlined::Once)
        .map(|line| line.columns.clone())
        .collect()
}

fn controlled(at: GridAt) -> GridAt {
    GridAt {
        held: Modifiers::CONTROL,
        ..at
    }
}

fn pressed(window: &mut Window, at: GridAt) -> Option<Wanted> {
    window
        .app_mut()
        .focused_mut()
        .unwrap()
        .hears(GridSaid::Pressed {
            at,
            button: PointerButton::Left,
            times: 1,
        })
}

fn lets_go(window: &mut Window) {
    says(
        window,
        GridSaid::Released {
            at: at(6.5, 0.5),
            button: PointerButton::Left,
        },
    );
}

#[test]
fn an_address_is_underlined_below_the_pointer_and_opened_only_with_control() {
    let mut window = window("stty -echo; echo see https://vde.org/a, or not; read word");

    wait_for_text(&mut window, 0, "see https://vde.org/a, or not");
    says(&mut window, GridSaid::Pointed(Some(at(6.5, 0.5))));
    wait_for(&mut window, |window| !underlined(window, 0).is_empty());

    assert_eq!(underlined(&window, 0), vec![4..21]);
    assert_eq!(pane(&window).address_to_open(), None);
    assert_eq!(pressed(&mut window, at(6.5, 0.5)), None);

    lets_go(&mut window);

    let Some(Wanted::Open(thing)) = pressed(&mut window, controlled(at(6.5, 0.5))) else {
        panic!("nothing opens");
    };

    assert_eq!(thing.link.address, "https://vde.org/a");
    assert_eq!(pressed(&mut window, controlled(at(1.5, 0.5))), None);

    lets_go(&mut window);
    says(
        &mut window,
        GridSaid::Pointed(Some(controlled(at(6.5, 0.5)))),
    );

    assert_eq!(
        pane(&window).address_to_open().unwrap().0,
        "https://vde.org/a"
    );

    says(&mut window, GridSaid::Pointed(None));
    window.hears_what_is_posted();

    assert!(underlined(&window, 0).is_empty());
}

#[test]
fn a_path_is_known_with_its_line_only_where_it_is_there() {
    let folder = env::temp_dir().join(format!("vde-terminal-reaching-{}", process::id()));

    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("lake.rs"), "").unwrap();

    let start = Start {
        folder: Some(folder.clone()),
        command: [
            "/bin/sh",
            "-c",
            "stty -echo; echo lake.rs:12:5 gone.rs:1; read word",
        ]
        .map(Into::into)
        .to_vec(),
        ..Start::default()
    };
    let mut window = Window::of(
        Terminals::starting(start),
        &vde_toolkit::config::Settings::default(),
        vde_toolkit::widgets::Measure::like(1.0, 8.0, 17.0),
    );

    wait_for_text(&mut window, 0, "lake.rs:12:5 gone.rs:1");
    says(&mut window, GridSaid::Pointed(Some(at(15.5, 0.5))));
    says(&mut window, GridSaid::Pointed(Some(at(2.5, 0.5))));
    wait_for(&mut window, |window| !underlined(window, 0).is_empty());

    assert_eq!(underlined(&window, 0), vec![0..12]);

    let thing = pane(&window).offered().thing.unwrap();

    assert_eq!(
        thing.opens,
        Opens::Path(Spot {
            path: folder.join("lake.rs"),
            line: Some(12),
            column: Some(5),
        })
    );

    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn an_odd_link_of_a_program_is_asked_about_and_opens_nothing_by_itself() {
    let mut window =
        window("stty -echo; printf '\\033]8;;steam://run/1\\007play\\033]8;;\\007'; read word");

    wait_for_text(&mut window, 0, "play");
    says(&mut window, GridSaid::Pointed(Some(at(1.5, 0.5))));
    wait_for(&mut window, |window| !underlined(window, 0).is_empty());

    let thing = pane(&window).offered().thing.unwrap();

    assert_eq!(thing.opens, Opens::OddAddress);

    let before = window.shapes().len();

    window.says(Message::Reach(Reach::Open(thing)));
    window.waits(std::time::Duration::from_secs(1));

    assert!(window.shapes().len() > before);
}

#[test]
fn a_link_is_chosen_by_the_letters_over_it() {
    let mut window =
        window("stty -echo; printf 'https://one.org\\nhttps://two.org\\n'; read word; echo $word");

    wait_for_text(&mut window, 1, "https://two.org");
    strike(
        &mut window,
        Key::Letter('g'),
        Modifiers::CONTROL | Modifiers::SHIFT,
    );
    wait_for(&mut window, |window| pane(window).is_labelled());
    window.hears_what_is_posted();

    let labels: Vec<CellText> = [0, 1]
        .map(|row| {
            pane(&window).screen().cells().rows[row]
                .letters
                .last()
                .unwrap()
                .text
                .clone()
        })
        .to_vec();

    assert_eq!(labels, [CellText::Letter('s'), CellText::Letter('a')]);

    let typed = GridSaid::Key(vde_core::KeyEvent::pressed(
        Key::Letter('s'),
        Modifiers::NONE,
    ));
    let Some(Wanted::Open(thing)) = window.app_mut().focused_mut().unwrap().hears(typed) else {
        panic!("nothing opens");
    };

    assert_eq!(thing.link.address, "https://one.org");
    assert!(!pane(&window).is_labelled());

    window.hears_what_is_posted();
    wait_for_text(&mut window, 0, "https://one.org");
}
