use vde_toolkit::{
    Stroke,
    wayland::Pointed,
    widgets::{Landing, PaneId, Side},
};

use super::*;
use crate::app::Paning;

const CAT: &str = "stty -echo; echo ready; while read word; do echo got $word; done";

fn split_twice() -> (Window, [PaneId; 3]) {
    let mut window = window(CAT);

    wait_for_text(&mut window, 0, "ready");

    let first = window.app().tabs.focused().focused();

    window.says(Message::Panes(Paning::Split(Side::Right)));

    let second = window.app().tabs.focused().focused();

    window.says(Message::Panes(Paning::Split(Side::Below)));

    let third = window.app().tabs.focused().focused();

    (window, [first, second, third])
}

fn in_order(window: &Window) -> Vec<PaneId> {
    window.app().tabs.focused().split().panes()
}

fn does(window: &mut Window, paning: Paning) {
    window.says(Message::Panes(paning));
}

fn written_by(window: &Window, pane: PaneId) -> String {
    written_in(&window.app().panes[&pane]).join("\n")
}

fn types(window: &mut Window, text: &str) {
    for letter in text.chars() {
        strike(window, Key::Letter(letter), Modifiers::NONE);
    }

    strike(window, Key::Enter, Modifiers::NONE);
}

#[test]
fn a_split_pane_runs_a_program_of_its_own_and_has_the_keys() {
    let (mut window, [first, second, third]) = split_twice();

    assert_eq!(in_order(&window), [first, second, third]);

    types(&mut window, "mauve");
    wait_for(&mut window, |window| {
        written_by(window, third).contains("mauve")
    });

    assert!(!written_by(&window, first).contains("mauve"));
    assert!(!written_by(&window, second).contains("mauve"));

    let columns = |window: &Window, pane| window.app().panes[&pane].screen().cells().columns;

    assert!(columns(&window, first) < 80 && columns(&window, second) < 80);
}

#[test]
fn the_keys_go_from_pane_to_pane_and_to_the_one_that_is_pressed() {
    let (mut window, [first, _, third]) = split_twice();

    strike(&mut window, Key::Left, Modifiers::CONTROL | Modifiers::ALT);

    assert_eq!(window.app().tabs.focused().focused(), first);

    types(&mut window, "teal");
    wait_for(&mut window, |window| {
        written_by(window, first).contains("got teal")
    });
    window.says(Message::Grid(
        third,
        GridSaid::Pressed {
            at: at(1.0, 1.0),
            button: PointerButton::Left,
            times: 1,
        },
    ));
    types(&mut window, "ochre");
    wait_for(&mut window, |window| {
        written_by(window, third).contains("ochre")
    });

    assert!(!written_by(&window, first).contains("ochre"));
}

#[test]
fn what_is_typed_reaches_all_panes_once_that_is_asked_for() {
    let (mut window, panes) = split_twice();

    does(&mut window, Paning::TypeInAll);
    types(&mut window, "plum");
    wait_for(&mut window, |window| {
        panes
            .iter()
            .skip(1)
            .all(|pane| written_by(window, *pane).contains("plum"))
    });

    assert!(!written_by(&window, panes[0]).contains("plum"));

    does(&mut window, Paning::TypeInAll);
    types(&mut window, "rust");
    wait_for(&mut window, |window| {
        written_by(window, panes[2]).contains("rust")
    });

    assert!(!written_by(&window, panes[1]).contains("rust"));
}

#[test]
fn a_pane_fills_the_tab_and_the_hidden_ones_are_not_looked_at() {
    let (mut window, [first, _, third]) = split_twice();

    does(&mut window, Paning::Fill(third));

    let whole = window.app().panes[&third].screen().cells().columns;

    wait_for(&mut window, |window| {
        window.app().panes[&third].screen().cells().columns > whole.min(70)
    });

    let hidden = window.app().panes[&first].shell().unwrap().clone();
    let before = hidden.pieces();

    hidden.write(b"unseen\n");
    wait_for(&mut window, |_| hidden.pieces() > before);
    window.hears_what_is_posted();

    assert!(!written_by(&window, first).contains("unseen"));

    does(&mut window, Paning::Fill(third));
    wait_for(&mut window, |window| {
        written_by(window, first).contains("got unseen")
    });
}

#[test]
fn panes_are_closed_one_by_one_and_then_the_tab() {
    let (mut window, [first, second, _]) = split_twice();

    window.says(Message::CloseTheTab);

    assert_eq!(in_order(&window), [first, second]);

    window.says(Message::CloseTheTab);

    assert_eq!(in_order(&window), [first]);
    assert_eq!(window.app().panes.len(), 1);
}

#[test]
fn a_line_is_moved_and_goes_back_to_the_middle() {
    let (mut window, [first, ..]) = split_twice();
    let columns = |window: &Window| window.app().panes[&first].screen().cells().columns;

    does(&mut window, Paning::Share(0, Some(0.3)));
    wait_for(&mut window, |window| columns(window) < 40);

    let narrow = columns(&window);

    does(&mut window, Paning::Share(0, None));
    wait_for(&mut window, |window| columns(window) > narrow);
}

#[test]
fn a_pane_is_pulled_by_its_bar_to_a_side_of_another() {
    let (mut window, [first, second, third]) = split_twice();

    does(&mut window, Paning::Fill(third));
    does(&mut window, Paning::Fill(third));
    does(
        &mut window,
        Paning::Pulled(
            third,
            Stroke::Begins {
                across: 0.5,
                down: 0.5,
            },
        ),
    );
    does(
        &mut window,
        Paning::Pulled(
            third,
            Stroke::Goes {
                across: -2.0,
                down: 4.0,
            },
        ),
    );
    window.says(Message::Grid(
        first,
        GridSaid::Crossed {
            across: 0.1,
            down: 0.5,
        },
    ));

    assert_eq!(
        window.app().lands_on(first),
        Some(Landing::Beside(first, Side::Left))
    );
    assert_eq!(window.app().lands_on(second), None);

    does(&mut window, Paning::Pulled(third, Stroke::Ends));

    assert_eq!(in_order(&window), [third, first, second]);
}

#[test]
fn the_pointer_carries_a_pane_over_another_and_they_change_places() {
    let (mut window, [first, second, third]) = split_twice();

    does(&mut window, Paning::Close(third));

    does(&mut window, Paning::BarOf(first, true));

    let button = window.lies_at("Maximize pane").unwrap();
    let from = (button.x - 60.0, button.y + button.height / 2.0);
    let over = (from.0, from.1 + 200.0);
    let goes = |window: &mut Window, at: (f32, f32)| {
        let (x, y) = window.on_the_surface(at);

        window.points(Pointed::Moved { x, y });
    };

    goes(&mut window, from);
    window.points(Pointed::Pressed {
        button: PointerButton::Left,
        at: 100,
    });

    assert_eq!(window.app().tabs.focused().focused(), first);

    goes(&mut window, over);

    assert_eq!(window.app().lands_on(first), None);

    goes(&mut window, (over.0 + 400.0, over.1));

    assert_eq!(
        window.app().lands_on(second),
        Some(Landing::InPlaceOf(second))
    );

    window.points(Pointed::Released {
        button: PointerButton::Left,
    });

    assert_eq!(in_order(&window), [second, first]);
}

#[test]
fn a_pane_moves_to_a_tab_of_its_own_with_what_runs_in_it() {
    let (mut window, [first, second, third]) = split_twice();

    let runs = window.app().panes[&first].shell().unwrap().clone();

    does(&mut window, Paning::MoveToATab(first));

    assert_eq!(window.app().tabs.open().len(), 2);
    assert_eq!(in_order(&window), [first]);
    assert!(!runs.has_ended());

    window.says(Message::PreviousTab);

    assert_eq!(in_order(&window), [second, third]);
}
