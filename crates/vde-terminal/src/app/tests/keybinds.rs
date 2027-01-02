use vde_core::{Chord, Key, KeyEvent, Modifiers};
use vde_toolkit::{
    App, OwnAsked,
    wayland::{Pointed, PointerButton},
    widgets::Shape,
};
use vde_words::common;

use super::{Message, Window, strike, window};
use crate::{
    keybinds::{Keying, chord_for},
    paned, view, words,
};

fn chord(text: &str) -> Chord {
    text.parse().unwrap()
}

fn click_at(window: &mut Window, (x, y): (f32, f32)) {
    let (x, y) = window.on_the_surface((x, y));

    window.points(Pointed::Moved { x, y });
    window.points(Pointed::Pressed {
        button: PointerButton::Left,
        at: 0,
    });
    window.points(Pointed::Released {
        button: PointerButton::Left,
    });
}

fn click_row(window: &mut Window, label: &str) {
    let shapes = window.shapes();
    let label_y = shapes
        .iter()
        .find_map(|shape| match shape {
            Shape::Text { y, text, .. } if text == label => Some(*y),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no row labelled {label:?}"));

    let (x, y) = shapes
        .iter()
        .filter_map(|shape| match shape {
            Shape::Text { x, y, .. } if (*y - label_y).abs() < 12.0 => Some((*x, *y)),
            _ => None,
        })
        .max_by(|(a, _), (b, _)| a.total_cmp(b))
        .unwrap();

    click_at(window, (x + 4.0, y + 6.0));
}

fn click_button(window: &mut Window, label: &str) {
    if let Some(rect) = window.lies_at(label) {
        click_at(
            window,
            (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0),
        );
        return;
    }

    let (x, y) = window
        .shapes()
        .into_iter()
        .find_map(|shape| match shape {
            Shape::Text { x, y, text, .. } if text == label => Some((x, y)),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no button called {label:?}"));

    click_at(window, (x + 8.0, y + 6.0));
}

fn open_shortcuts(window: &mut Window) {
    window.is_sized(760, 2400);
    window.says(Message::Own(OwnAsked::Open));
    window.says(Message::Keys(Keying::Open));
}

fn command_chord(window: &Window, matches: impl Fn(&Message) -> bool) -> Option<Chord> {
    window
        .app()
        .commands()
        .into_iter()
        .find(|command| matches(&command.means))
        .and_then(|command| command.chord)
}

fn has_text(window: &Window, wanted: &str) -> bool {
    window
        .shapes()
        .into_iter()
        .any(|shape| matches!(shape, Shape::Text { text, .. } if text.contains(wanted)))
}

#[test]
fn choosing_and_resetting_keys_updates_commands_menus_and_the_list() {
    let mut window = window("read word");

    open_shortcuts(&mut window);

    assert!(window.app().shows_keys);
    assert!(has_text(&window, "Copy"));

    click_row(&mut window, "Copy");
    strike(&mut window, Key::Escape, Modifiers::NONE);

    assert!(window.app().own.now().terminal.keys.is_empty());

    click_row(&mut window, "Copy");
    strike(
        &mut window,
        Key::Letter('c'),
        Modifiers::CONTROL | Modifiers::ALT,
    );

    assert_eq!(
        chord_for("copy", &window.app().own.now().terminal.keys),
        Some(chord("ctrl+alt+c"))
    );
    assert_eq!(
        command_chord(&window, |message| matches!(message, Message::Copy)),
        Some(chord("ctrl+alt+c"))
    );

    window.says(Message::Keys(Keying::Strike(
        "open-tab",
        Some(chord("ctrl+alt+y")),
    )));

    let more_menu = view::more(window.app().own.now().terminal.keys.clone(), None)
        .menu
        .unwrap()();
    let new_tab = more_menu
        .iter()
        .flatten()
        .find(|entry| matches!(entry.means, Message::NewTab))
        .unwrap();

    assert_eq!(new_tab.chords, ["Ctrl+Alt+Y"]);

    let pane = window.app().focused().unwrap();
    let context_menu = paned::menu_of(window.app(), pane)();
    let paste = context_menu
        .iter()
        .flatten()
        .find(|entry| matches!(entry.means, Message::Paste))
        .unwrap();

    assert_eq!(paste.chords, ["Ctrl+Shift+V"]);

    window.says(Message::Keys(Keying::Reset("copy")));

    assert_eq!(
        chord_for("copy", &window.app().own.now().terminal.keys),
        Some(chord("ctrl+shift+c"))
    );
    assert!(!window.app().own.now().terminal.keys.contains_key("copy"));
    assert!(
        window
            .app()
            .own
            .now()
            .terminal
            .keys
            .contains_key("open-tab")
    );

    click_button(&mut window, words::reset_all());

    assert!(window.app().own.now().terminal.keys.is_empty());
    assert_eq!(
        command_chord(&window, |message| matches!(message, Message::NewTab)),
        Some(chord("ctrl+shift+t"))
    );
}

#[test]
fn taken_keys_ask_and_each_answer_does_what_it_says() {
    let mut window = window("read word");

    open_shortcuts(&mut window);

    click_row(&mut window, "Copy");
    strike(
        &mut window,
        Key::Letter('v'),
        Modifiers::CONTROL | Modifiers::SHIFT,
    );

    assert!(has_text(&window, words::cancel()));
    assert!(has_text(&window, words::keys_use_here()));

    window.types(&KeyEvent::pressed(Key::Escape, Modifiers::NONE));

    assert!(!has_text(&window, words::keys_use_here()));
    assert!(window.app().own.now().terminal.keys.is_empty());
    assert_eq!(
        command_chord(&window, |message| matches!(message, Message::Paste)),
        Some(chord("ctrl+shift+v"))
    );

    click_row(&mut window, "Copy");
    strike(
        &mut window,
        Key::Letter('v'),
        Modifiers::CONTROL | Modifiers::SHIFT,
    );

    assert!(has_text(&window, words::keys_use_here()));

    window.types(&KeyEvent::pressed(Key::Letter('y'), Modifiers::NONE));

    assert!(!has_text(&window, words::keys_use_here()));

    assert_eq!(
        command_chord(&window, |message| matches!(message, Message::Copy)),
        Some(chord("ctrl+shift+v"))
    );
    assert_eq!(
        command_chord(&window, |message| matches!(message, Message::Paste)),
        None
    );
}

#[test]
fn refused_keys_say_why_and_change_nothing() {
    let mut window = window("read word");

    open_shortcuts(&mut window);

    click_row(&mut window, "Copy");
    strike(&mut window, Key::Letter('c'), Modifiers::CONTROL);

    assert!(window.app().own.now().terminal.keys.is_empty());
    assert!(has_text(&window, words::keys_why_shell()));

    click_row(&mut window, "Copy");
    strike(&mut window, Key::Letter('a'), Modifiers::NONE);

    assert!(window.app().own.now().terminal.keys.is_empty());
    assert!(has_text(&window, words::keys_why_needed()));

    click_row(&mut window, "Copy");
    strike(&mut window, Key::Letter('l'), Modifiers::SUPER);

    assert!(window.app().own.now().terminal.keys.is_empty());
    assert!(has_text(&window, "already used by the desktop"));
}

#[test]
fn keyboard_alone_opens_binds_and_steps_back() {
    let mut window = window("read word");

    open_shortcuts(&mut window);

    window.types(&KeyEvent::pressed(Key::Tab, Modifiers::NONE));
    window.types(&KeyEvent::pressed(Key::Tab, Modifiers::NONE));
    window.types(&KeyEvent::pressed(Key::Enter, Modifiers::NONE));
    window.types(&KeyEvent::pressed(Key::Function(8), Modifiers::NONE));

    assert_eq!(
        chord_for("open-tab", &window.app().own.now().terminal.keys),
        Some(chord("f8"))
    );

    window.types(&KeyEvent::pressed(Key::Escape, Modifiers::NONE));

    assert!(window.app().own.is_in_front());
    assert!(!window.app().shows_keys);

    window.types(&KeyEvent::pressed(Key::Escape, Modifiers::NONE));

    assert!(!window.app().own.is_in_front());
}

#[test]
fn the_keyboard_shortcuts_row_opens_the_list_and_counts_changes() {
    let mut window = window("read word");

    window.is_sized(760, 1800);
    window.says(Message::Own(OwnAsked::Open));

    assert!(!window.app().shows_keys);
    assert!(has_text(&window, words::keyboard_shortcuts()));
    assert!(has_text(&window, words::keyboard_shortcuts_about()));

    click_button(&mut window, common::open());

    assert!(window.app().shows_keys);

    window.says(Message::Keys(Keying::Bind(
        "copy",
        Some(chord("ctrl+alt+c")),
    )));
    window.says(Message::Keys(Keying::Close));

    assert!(has_text(&window, &words::keys_changed(1)));
}
