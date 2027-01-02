use std::{fs::File, os::fd::AsFd, os::unix::fs::FileExt};

use rustix::fs::{MemfdFlags, memfd_create};
use vde_config::{Permitted, Power, Powers, Strangers};
use vde_protocol::client::{vde_captures_v1::VdeCapturesV1, vde_shell_v1::VdeShellV1};
use wayland_client::protocol::{wl_pointer::ButtonState, wl_seat::WlSeat};
use wayland_protocols::ext::{
    data_control::v1::client::ext_data_control_manager_v1::ExtDataControlManagerV1,
    foreign_toplevel_list::v1::client::ext_foreign_toplevel_list_v1::ExtForeignToplevelListV1,
};
use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1;
use wayland_protocols_wlr::{
    layer_shell::v1::client::zwlr_layer_shell_v1::Layer,
    virtual_pointer::v1::client::zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1,
};

use super::{
    Desk, Guest, LEFT, LETTER, Program, Typed,
    layer::Layered,
    leaves::Told,
    locking::{Locked, lock_with, shown},
    parts::{PART, overlay},
    writing::{keymap_of, strikes, types_keymap},
};
use crate::shell::Visitor;

const BAR: &str = "/usr/bin/bar";
const NO: u32 = 0;
const ONCE: u32 = 1;
const WHILE_IT_RUNS: u32 = 2;

struct Keeper {
    program: Program,
    captures: VdeCapturesV1,
}

impl Keeper {
    fn wanted(&mut self, desk: &mut Desk) -> Vec<(u32, Power)> {
        desk.talk(&mut self.program);
        self.program
            .heard
            .leaves
            .iter()
            .filter_map(|told| match told {
                Told::Wanted(number, program, power) => {
                    assert_eq!(program, BAR);
                    Some((*number, Power::called(power).unwrap()))
                }

                _ => None,
            })
            .collect()
    }

    fn answers(&mut self, desk: &mut Desk, span: u32) {
        let (number, _) = *self.wanted(desk).last().unwrap();

        self.captures.answer_wanted(number, span);
        desk.talk(&mut self.program);
    }
}

fn saying(unknown: Strangers, said: &[(Power, bool)]) -> Permitted {
    let mut powers = Powers {
        unknown,
        ..Powers::default()
    };

    for (power, may) in said {
        powers.say(BAR, *power, *may);
    }

    Permitted {
        powers,
        ..Permitted::default()
    }
}

fn asking() -> (Desk, Keeper) {
    let mut desk = Desk::over(saying(Strangers::Asked, &[]));

    let mut program = desk.let_in(PART);

    let captures = program
        .global::<VdeShellV1>()
        .get_captures(&program.handle, ());

    desk.talk(&mut program);
    (desk, Keeper { program, captures })
}

fn bar(desk: &mut Desk) -> Program {
    desk.let_in_as(Visitor {
        program: Some(BAR.to_owned()),
        ..Guest::Program.into()
    })
}

fn lays_a_bar(desk: &mut Desk, program: &mut Program) -> Layered {
    let bar = program.layered(Layer::Top);

    bar.raw.set_size(200, 30);
    bar.surface.commit();
    desk.talk(program);
    bar
}

fn sizes(program: &Program) -> Vec<(u32, u32)> {
    program
        .heard
        .told_sizes
        .iter()
        .map(|(_, width, height)| (*width, *height))
        .collect()
}

#[test]
fn a_bar_waits_for_its_size_until_the_person_said_yes() {
    let (mut desk, mut keeper) = asking();
    let mut program = bar(&mut desk);

    let _bar = lays_a_bar(&mut desk, &mut program);

    assert_eq!(sizes(&program), []);
    assert_eq!(program.heard.closed, 0);
    assert_eq!(keeper.wanted(&mut desk), [(1, Power::Overlay)]);

    keeper.answers(&mut desk, WHILE_IT_RUNS);
    desk.talk(&mut program);

    assert_eq!(sizes(&program), [(200, 30)]);

    let _second = lays_a_bar(&mut desk, &mut program);

    assert_eq!(sizes(&program).len(), 2);
    assert_eq!(keeper.wanted(&mut desk).len(), 1);
}

#[test]
fn what_was_given_once_is_asked_for_again() {
    let (mut desk, mut keeper) = asking();
    let mut program = bar(&mut desk);

    let _bar = lays_a_bar(&mut desk, &mut program);

    keeper.answers(&mut desk, ONCE);
    desk.talk(&mut program);

    let _second = lays_a_bar(&mut desk, &mut program);

    assert_eq!(sizes(&program), [(200, 30)]);
    assert_eq!(program.heard.closed, 0);
    assert_eq!(keeper.wanted(&mut desk).len(), 2);

    desk.shell
        .offers(saying(Strangers::Asked, &[(Power::Windows, true)]));
    desk.talk(&mut program);

    assert_eq!(program.heard.closed, 0);
}

#[test]
fn what_the_person_said_no_to_is_closed_and_not_asked_about_again() {
    let (mut desk, mut keeper) = asking();
    let mut program = bar(&mut desk);

    let _bar = lays_a_bar(&mut desk, &mut program);

    keeper.answers(&mut desk, NO);
    desk.talk(&mut program);

    assert_eq!(program.heard.closed, 1);

    let _second = lays_a_bar(&mut desk, &mut program);

    assert_eq!(program.heard.closed, 2);
    assert_eq!(sizes(&program), []);
    assert_eq!(keeper.wanted(&mut desk).len(), 1);

    let mut again = bar(&mut desk);

    let _third = lays_a_bar(&mut desk, &mut again);

    assert_eq!(keeper.wanted(&mut desk).len(), 2);
}

#[test]
fn a_question_is_asked_once_however_often_the_program_tries() {
    let (mut desk, mut keeper) = asking();
    let mut first = bar(&mut desk);
    let mut second = bar(&mut desk);

    for _ in 0..40 {
        lays_a_bar(&mut desk, &mut first);
    }

    lays_a_bar(&mut desk, &mut second);

    assert_eq!(keeper.wanted(&mut desk).len(), 1);
    assert_eq!(sizes(&first), []);

    keeper.answers(&mut desk, WHILE_IT_RUNS);
    desk.talk(&mut first);
    desk.talk(&mut second);

    assert_eq!(sizes(&first).len(), 40);
    assert_eq!(sizes(&second).len(), 1);
}

#[test]
fn the_list_of_windows_is_not_told_before_the_answer() {
    let (mut desk, mut keeper) = asking();
    let mut program = bar(&mut desk);

    let _windows = program.global::<ExtForeignToplevelListV1>();

    desk.talk(&mut program);

    assert_eq!(keeper.wanted(&mut desk), [(1, Power::Windows)]);
    assert!(program.heard.over.is_empty());

    keeper.answers(&mut desk, NO);
    desk.talk(&mut program);

    assert_eq!(program.heard.over, ["windows"]);
}

#[test]
fn what_is_copied_before_the_answer_is_kept_for_it() {
    for (span, is_taken) in [(ONCE, false), (NO, true)] {
        let (mut desk, mut keeper) = asking();
        let mut program = bar(&mut desk);

        let manager = program.global::<ExtDataControlManagerV1>();
        let device = manager.get_data_device(&program.global::<WlSeat>(), &program.handle, ());
        let source = manager.create_data_source(&program.handle, ());

        source.offer("text/plain".to_owned());
        device.set_selection(Some(&source));
        desk.talk(&mut program);

        assert!(!program.heard.is_cancelled);
        assert_eq!(program.heard.times_empty, 0);
        assert_eq!(keeper.wanted(&mut desk), [(1, Power::Clipboard)]);

        keeper.answers(&mut desk, span);
        desk.talk(&mut program);

        assert_eq!(program.heard.is_cancelled, is_taken);
    }
}

#[test]
fn what_was_copied_before_the_answer_and_is_gone_by_then_takes_the_place_of_nothing() {
    let (mut desk, mut keeper) = asking();
    let mut giver = bar(&mut desk);
    let mut program = bar(&mut desk);
    let copies = |program: &Program| {
        let manager = program.global::<ExtDataControlManagerV1>();
        let device = manager.get_data_device(&program.global::<WlSeat>(), &program.handle, ());
        let source = manager.create_data_source(&program.handle, ());

        source.offer("text/plain".to_owned());
        device.set_selection(Some(&source));
        source
    };

    let _kept = copies(&giver);

    desk.talk(&mut giver);
    keeper.answers(&mut desk, WHILE_IT_RUNS);
    desk.talk(&mut giver);

    let gone = copies(&program);

    gone.destroy();
    desk.talk(&mut program);
    keeper.answers(&mut desk, WHILE_IT_RUNS);
    desk.talk(&mut program);
    desk.talk(&mut giver);

    assert!(!giver.heard.is_cancelled);
}

#[test]
fn a_request_that_cannot_wait_is_refused_and_a_yes_holds_for_the_next_try() {
    let (mut desk, mut keeper) = asking();
    let mut program = bar(&mut desk);

    let presses = |desk: &mut Desk, program: &mut Program| {
        let pointer = program
            .global::<ZwlrVirtualPointerManagerV1>()
            .create_virtual_pointer(None, &program.handle, ());

        pointer.button(1, LEFT.into(), ButtonState::Pressed);
        pointer.frame();
        desk.talk(program);
    };

    presses(&mut desk, &mut program);

    assert!(!desk.shell.seat.is_pressed());
    assert_eq!(keeper.wanted(&mut desk), [(1, Power::Typing)]);

    keeper.answers(&mut desk, ONCE);
    presses(&mut desk, &mut program);

    assert!(desk.shell.seat.is_pressed());
    assert_eq!(keeper.wanted(&mut desk).len(), 1);
}

fn letters(window: &Program) -> usize {
    window
        .heard
        .typed
        .iter()
        .filter(|typed| matches!(typed, Typed::Key { .. }))
        .count()
}

#[test]
fn what_was_typed_before_the_answer_arrives_once_the_question_is_gone() {
    for (span, arrive) in [(ONCE, 2), (NO, 0)] {
        let (mut desk, mut keeper) = asking();
        let mut window = desk.enter();
        let mut program = bar(&mut desk);

        let _seat = window.seat();
        let _pane = window.opened(&mut desk, 100, 100);
        let keyboard = program.virtual_keyboard();

        types_keymap(&keyboard, &keymap_of(&window));
        strikes(&keyboard, LETTER);
        desk.talk(&mut program);

        assert_eq!(keeper.wanted(&mut desk), [(1, Power::Typing)]);

        desk.shell
            .offers(saying(Strangers::Asked, &[(Power::Windows, true)]));

        let question = keeper.program.shown_part(&mut desk, overlay);

        keeper.program.asks_on(&question.surface);
        keeper.answers(&mut desk, span);
        desk.talk(&mut window);

        assert_eq!(letters(&window), 0);

        question.raw.destroy();
        desk.talk(&mut keeper.program);
        desk.talk(&mut window);

        assert_eq!(letters(&window), arrive);

        strikes(&keyboard, LETTER);
        desk.talk(&mut program);
        desk.talk(&mut window);

        assert_eq!(letters(&window), 2 * arrive);
    }
}

#[test]
fn a_waiting_virtual_keyboard_reads_only_its_newest_keymap_once_it_is_let() {
    const FIRST: &str = "xkb_keymap { first };";
    const SECOND: &str = "xkb_keymap { second};";

    let (mut desk, mut keeper) = asking();
    let mut window = desk.enter();
    let mut program = bar(&mut desk);

    let _seat = window.seat();
    let _pane = window.opened(&mut desk, 100, 100);
    let keyboard = program.virtual_keyboard();

    let memory = File::from(
        memfd_create("keymap", MemfdFlags::CLOEXEC | MemfdFlags::ALLOW_SEALING).unwrap(),
    );

    memory.write_all_at(FIRST.as_bytes(), 0).unwrap();
    memory.write_all_at(&[0], FIRST.len() as u64).unwrap();
    keyboard.keymap(1, memory.as_fd(), FIRST.len() as u32 + 1);
    strikes(&keyboard, LETTER);
    desk.talk(&mut program);

    assert_eq!(keeper.wanted(&mut desk), [(1, Power::Typing)]);
    assert_eq!(desk.shell.keymaps_read(), 0);

    let newer = File::from(
        memfd_create("keymap", MemfdFlags::CLOEXEC | MemfdFlags::ALLOW_SEALING).unwrap(),
    );

    newer.write_all_at(FIRST.as_bytes(), 0).unwrap();
    newer.write_all_at(&[0], FIRST.len() as u64).unwrap();
    keyboard.keymap(1, newer.as_fd(), FIRST.len() as u32 + 1);
    desk.talk(&mut program);
    newer.write_all_at(SECOND.as_bytes(), 0).unwrap();

    assert_eq!(desk.shell.keymaps_read(), 0);

    desk.shell
        .offers(saying(Strangers::Asked, &[(Power::Windows, true)]));

    let question = keeper.program.shown_part(&mut desk, overlay);

    keeper.program.asks_on(&question.surface);
    keeper.answers(&mut desk, ONCE);
    question.raw.destroy();
    desk.talk(&mut keeper.program);
    desk.talk(&mut window);

    assert_eq!(desk.shell.keymaps_read(), 1);
    assert_eq!(letters(&window), 2);
    assert_eq!(keymap_of(&window), SECOND);
}

#[test]
fn a_refused_or_withdrawn_virtual_keyboard_reads_nothing_from_its_keymap() {
    let (mut desk, mut keeper) = asking();
    let mut program = bar(&mut desk);
    let _seat = program.seat();

    let keyboard = program.virtual_keyboard();

    types_keymap(&keyboard, &keymap_of(&program));
    desk.talk(&mut program);

    assert_eq!(desk.shell.keymaps_read(), 0);

    keeper.answers(&mut desk, NO);
    types_keymap(&keyboard, &keymap_of(&program));
    desk.talk(&mut program);

    assert_eq!(desk.shell.keymaps_read(), 0);

    desk.shell
        .offers(saying(Strangers::Asked, &[(Power::Typing, true)]));

    let mut allowed = desk.enter();
    let _seat = allowed.seat();

    let live = allowed.virtual_keyboard();

    desk.talk(&mut allowed);
    desk.shell
        .offers(super::offering::nobody_gets::<ZwpVirtualKeyboardManagerV1>());
    types_keymap(&live, &keymap_of(&allowed));
    desk.talk(&mut allowed);

    assert_eq!(desk.shell.keymaps_read(), 0);
}

#[test]
fn a_lock_waits_with_its_surfaces_until_the_person_said_yes() {
    let (mut desk, mut keeper) = asking();
    let mut program = bar(&mut desk);

    let _lock = lock_with(&mut program, &mut desk);

    assert_eq!(program.heard.locks, []);
    assert_eq!(keeper.wanted(&mut desk), [(1, Power::Lock)]);
    assert!(!desk.shell.is_locked());

    keeper.answers(&mut desk, ONCE);
    desk.talk(&mut program);

    assert!(desk.shell.is_locked());
    assert_eq!(sizes(&program), [(1000, 800)]);

    shown(&mut desk);
    desk.talk(&mut program);

    assert_eq!(program.heard.locks, [Locked::Covered]);
}

#[test]
fn a_lock_that_was_refused_or_taken_back_locks_nothing() {
    let (mut desk, mut keeper) = asking();
    let mut program = bar(&mut desk);

    let _lock = lock_with(&mut program, &mut desk);

    keeper.answers(&mut desk, NO);
    desk.talk(&mut program);

    assert_eq!(program.heard.locks, [Locked::Finished]);
    assert_eq!(sizes(&program), []);

    let mut again = bar(&mut desk);

    let (lock, _surface, cover) = lock_with(&mut again, &mut desk);

    cover.destroy();
    lock.destroy();
    desk.talk(&mut again);
    keeper.answers(&mut desk, ONCE);
    desk.talk(&mut again);

    assert!(!desk.shell.is_locked());
}

fn uses(keeper: &mut Keeper, desk: &mut Desk) -> Vec<String> {
    desk.talk(&mut keeper.program);
    keeper
        .program
        .heard
        .leaves
        .iter()
        .filter_map(|told| match told {
            Told::Used(program, power) => {
                assert_eq!(program, BAR);
                Some(power.clone())
            }

            _ => None,
        })
        .collect()
}

#[test]
fn each_use_of_a_power_is_told_once_to_whoever_keeps_the_record() {
    let (mut desk, mut keeper) = asking();
    let mut program = bar(&mut desk);

    let _bar = lays_a_bar(&mut desk, &mut program);

    assert_eq!(uses(&mut keeper, &mut desk), [""; 0]);

    keeper.answers(&mut desk, WHILE_IT_RUNS);

    let _second = lays_a_bar(&mut desk, &mut program);

    assert_eq!(uses(&mut keeper, &mut desk), ["overlay"]);

    desk.after(61_000);

    let _third = lays_a_bar(&mut desk, &mut program);

    assert_eq!(uses(&mut keeper, &mut desk), ["overlay", "overlay"]);
}

#[test]
fn a_use_before_anybody_keeps_the_record_is_told_later() {
    let mut desk = Desk::over(saying(Strangers::Refused, &[(Power::Overlay, true)]));

    let mut program = bar(&mut desk);

    let _bar = lays_a_bar(&mut desk, &mut program);

    let part = desk.let_in(PART);
    let captures = part.global::<VdeShellV1>().get_captures(&part.handle, ());

    let mut keeper = Keeper {
        program: part,
        captures,
    };

    assert_eq!(uses(&mut keeper, &mut desk), ["overlay"]);
}

#[test]
fn with_nobody_there_to_ask_it_is_refused_at_once() {
    let mut desk = Desk::over(saying(Strangers::Asked, &[]));

    let mut program = bar(&mut desk);

    let _bar = lays_a_bar(&mut desk, &mut program);

    assert_eq!(program.heard.closed, 1);
}

#[test]
fn whoever_was_to_ask_leaves_and_what_waited_is_refused() {
    let (mut desk, mut keeper) = asking();
    let mut program = bar(&mut desk);

    let _bar = lays_a_bar(&mut desk, &mut program);

    keeper.captures.destroy();
    desk.talk(&mut keeper.program);
    desk.talk(&mut program);

    assert_eq!(program.heard.closed, 1);
}

#[test]
fn what_the_settings_say_meanwhile_answers_for_the_person() {
    for (may, closed) in [(true, 0), (false, 1)] {
        let (mut desk, mut keeper) = asking();
        let mut program = bar(&mut desk);

        let _bar = lays_a_bar(&mut desk, &mut program);

        desk.shell
            .offers(saying(Strangers::Asked, &[(Power::Overlay, may)]));
        desk.talk(&mut program);

        assert_eq!(program.heard.closed, closed);
        assert_eq!(sizes(&program).len(), 1 - closed);
        assert_eq!(keeper.wanted(&mut desk).len(), 1);
    }
}

#[test]
fn a_change_of_other_settings_leaves_what_waits_waiting() {
    let (mut desk, mut keeper) = asking();
    let mut program = bar(&mut desk);

    let _bar = lays_a_bar(&mut desk, &mut program);

    desk.shell
        .offers(saying(Strangers::Asked, &[(Power::Windows, true)]));
    desk.talk(&mut program);

    assert_eq!(program.heard.closed, 0);
    assert_eq!(sizes(&program), []);

    keeper.answers(&mut desk, ONCE);
    desk.talk(&mut program);

    assert_eq!(sizes(&program), [(200, 30)]);
}
