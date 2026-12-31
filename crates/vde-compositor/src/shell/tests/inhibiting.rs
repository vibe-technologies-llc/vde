use vde_wm::Placement;
use wayland_client::{Connection, Dispatch, QueueHandle, delegate_noop};
use wayland_protocols::wp::keyboard_shortcuts_inhibit::zv1::client::{
    zwp_keyboard_shortcuts_inhibit_manager_v1::ZwpKeyboardShortcutsInhibitManagerV1,
    zwp_keyboard_shortcuts_inhibitor_v1::{self, ZwpKeyboardShortcutsInhibitorV1},
};

use super::{Desk, Heard};

delegate_noop!(Heard: ZwpKeyboardShortcutsInhibitManagerV1);

impl Dispatch<ZwpKeyboardShortcutsInhibitorV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &ZwpKeyboardShortcutsInhibitorV1,
        event: zwp_keyboard_shortcuts_inhibitor_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        heard.is_given_all_keys = match event {
            zwp_keyboard_shortcuts_inhibitor_v1::Event::Active => Some(true),
            zwp_keyboard_shortcuts_inhibitor_v1::Event::Inactive => Some(false),
            _ => return,
        };
    }
}

#[test]
fn a_program_is_given_all_keys_while_it_is_typed_into_and_until_the_person_wants_them_back() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 200, 100);
    let manager: ZwpKeyboardShortcutsInhibitManagerV1 = program.global();

    let ask = || manager.inhibit_shortcuts(&pane.surface, &program.global(), &program.handle, ());
    let inhibitor = ask();

    desk.talk(&mut program);

    assert_eq!(program.heard.is_given_all_keys, Some(true));
    assert!(desk.shell.takes_all_keys());

    let other = program.opened(&mut desk, 200, 100);

    assert!(!desk.shell.takes_all_keys());

    other.toplevel.destroy();
    desk.talk(&mut program);

    assert!(desk.shell.takes_all_keys());

    desk.shell.hear_the_shortcuts_again();
    desk.talk(&mut program);

    assert_eq!(program.heard.is_given_all_keys, Some(false));
    assert!(!desk.shell.takes_all_keys());

    inhibitor.destroy();
    desk.talk(&mut program);
}

#[test]
fn a_surface_is_given_all_keys_only_once() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 200, 100);
    let manager: ZwpKeyboardShortcutsInhibitManagerV1 = program.global();

    for _ in 0..2 {
        manager.inhibit_shortcuts(&pane.surface, &program.global(), &program.handle, ());
    }

    assert!(!desk.is_heard_by(&mut program));
}

#[test]
fn the_focused_window_fills_the_screen_and_all_are_put_away_and_come_back() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    program.opened(&mut desk, 200, 100);
    program.opened(&mut desk, 200, 100);

    let areas = desk.areas();

    desk.shell.turn_the_focused(Placement::Fullscreen);

    let waits_until = desk.shell.has_to_look_at().unwrap();

    desk.at(waits_until);

    assert_ne!(desk.areas(), areas);

    desk.shell.turn_the_focused(Placement::Fullscreen);

    assert_eq!(desk.areas(), areas);

    desk.shell.show_the_desk_or_the_windows();

    assert!(desk.areas().is_empty());

    desk.shell.show_the_desk_or_the_windows();

    assert_eq!(desk.areas(), areas);
}
