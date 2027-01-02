use std::time::Duration;

use vde_core::Point;
use vde_input::Input;
use vde_protocol::client::vde_asking_v1::VdeAskingV1;
use wayland_client::{
    delegate_noop,
    protocol::{wl_compositor::WlCompositor, wl_surface::WlSurface},
};
use wayland_protocols_wlr::{
    layer_shell::v1::client::{
        zwlr_layer_shell_v1::Layer,
        zwlr_layer_surface_v1::{Anchor, KeyboardInteractivity},
    },
    virtual_pointer::v1::client::zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1,
};

use super::{
    Desk, Guest, Heard, LEFT, LETTER, Pointed, Program, Typed,
    layer::Layered,
    parts::{PART, free_overlay, overlay},
    writing::{keymap_of, strikes, types_keymap},
};
const ESCAPE: u16 = 1;

delegate_noop!(Heard: VdeAskingV1);

impl Desk {
    pub fn after(&mut self, milliseconds: u64) {
        let now = self.shell.now + Duration::from_millis(milliseconds);

        self.shell.time_is(now);
    }
}

impl Program {
    pub(super) fn asks_on(&self, surface: &WlSurface) {
        self.global::<VdeAskingV1>().ask(surface);
    }

    fn covers(&mut self, desk: &mut Desk) -> Layered {
        let cover = self.layered(Layer::Overlay);

        cover
            .raw
            .set_anchor(Anchor::Top | Anchor::Bottom | Anchor::Left | Anchor::Right);
        cover.raw.set_exclusive_zone(-1);
        cover
            .raw
            .set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
        self.show_layered(desk, &cover);
        cover
    }
}

fn keys_of(program: &Program) -> Vec<u32> {
    program
        .heard
        .typed
        .iter()
        .filter_map(|typed| match typed {
            Typed::Key {
                code,
                is_pressed: true,
            } => Some(*code),
            _ => None,
        })
        .collect()
}

fn presses_of(program: &Program) -> usize {
    program
        .heard
        .pointed
        .iter()
        .filter(|pointed| {
            matches!(
                pointed,
                Pointed::Button {
                    is_pressed: true,
                    ..
                }
            )
        })
        .count()
}

fn strikes_a_key(desk: &mut Desk, code: u16) {
    desk.key(code, true, 0);
    desk.key(code, false, 0);
}

#[test]
fn a_question_lies_above_what_any_program_lays_over_the_desktop_afterwards() {
    for asker in [PART, Guest::Helper] {
        let mut desk = Desk::new();

        let mut ours = desk.let_in(asker);
        let mut theirs = desk.enter();

        let _seats = (ours.seat(), theirs.seat());
        let question = ours.covers(&mut desk);

        ours.asks_on(&question.surface);
        desk.talk(&mut ours);

        let _cover = theirs.covers(&mut desk);

        desk.after(1_000);
        strikes_a_key(&mut desk, LETTER);
        desk.point_at(500, 400);
        desk.press(LEFT);
        desk.talk(&mut ours);
        desk.talk(&mut theirs);

        assert_eq!(keys_of(&ours), [u32::from(LETTER)]);
        assert_eq!(keys_of(&theirs), [0_u32; 0]);
        assert_eq!(presses_of(&ours), 1);
        assert_eq!(presses_of(&theirs), 0);
    }
}

#[test]
fn whoever_goes_on_pressing_as_a_question_appears_answers_nothing_for_most_of_a_second() {
    let mut desk = Desk::new();

    let mut ours = desk.let_in(Guest::Helper);

    let _seat = ours.seat();
    let question = ours.covers(&mut desk);

    ours.asks_on(&question.surface);
    desk.talk(&mut ours);
    desk.point_at(500, 383);

    for _ in 0..8 {
        desk.after(100);
        desk.press(LEFT);
        desk.release(LEFT);
        strikes_a_key(&mut desk, LETTER);
    }

    desk.talk(&mut ours);

    assert_eq!(presses_of(&ours), 0);
    assert_eq!(keys_of(&ours), [0_u32; 0]);

    desk.after(100);
    desk.press(LEFT);
    desk.release(LEFT);
    desk.talk(&mut ours);

    assert_eq!(presses_of(&ours), 1);
}

#[test]
fn a_question_takes_no_press_and_no_key_but_escape_in_the_moment_it_appears() {
    let mut desk = Desk::new();

    let mut ours = desk.let_in(PART);

    let _seat = ours.seat();

    desk.after(10_000);

    let question = ours.shown_part(&mut desk, overlay);

    ours.asks_on(&question.surface);
    desk.talk(&mut ours);
    desk.point_at(500, 383);
    desk.after(300);
    desk.press(LEFT);
    desk.release(LEFT);
    strikes_a_key(&mut desk, LETTER);
    strikes_a_key(&mut desk, ESCAPE);
    desk.talk(&mut ours);

    assert_eq!(presses_of(&ours), 0);
    assert_eq!(keys_of(&ours), [u32::from(ESCAPE)]);

    desk.after(700);
    desk.press(LEFT);
    desk.release(LEFT);
    strikes_a_key(&mut desk, LETTER);
    desk.talk(&mut ours);

    assert_eq!(presses_of(&ours), 1);
    assert_eq!(keys_of(&ours), [u32::from(ESCAPE), u32::from(LETTER)]);
}

#[test]
fn what_programs_type_and_point_with_goes_nowhere_while_a_question_is_there() {
    let mut desk = Desk::new();

    let mut ours = desk.let_in(PART);
    let mut driver = desk.enter();
    let (_keyboard, _pointer) = ours.seat();
    let _theirs = driver.seat();

    let question = ours.shown_part(&mut desk, overlay);

    ours.asks_on(&question.surface);
    desk.talk(&mut ours);
    desk.talk(&mut driver);
    desk.after(1_000);

    let typing = driver.virtual_keyboard();
    let pointing = driver
        .global::<ZwlrVirtualPointerManagerV1>()
        .create_virtual_pointer(None, &driver.handle, ());

    types_keymap(&typing, &keymap_of(&driver));
    strikes(&typing, LETTER);
    pointing.motion_absolute(1, 500, 383, 1000, 768);
    pointing.button(
        2,
        u32::from(LEFT),
        wayland_client::protocol::wl_pointer::ButtonState::Pressed,
    );
    pointing.frame();
    desk.talk(&mut driver);
    desk.talk(&mut ours);

    assert_eq!(keys_of(&ours), [0_u32; 0]);
    assert_eq!(presses_of(&ours), 0);
    assert!(!desk.shell.seat.is_pressed());

    question.raw.destroy();
    desk.talk(&mut ours);
    pointing.button(
        3,
        u32::from(LEFT),
        wayland_client::protocol::wl_pointer::ButtonState::Pressed,
    );
    pointing.frame();
    desk.talk(&mut driver);

    assert!(desk.shell.seat.is_pressed());
}

fn taps_the_letter(desk: &mut Desk, programs: [&mut Program; 2]) -> [bool; 2] {
    let before = programs.each_ref().map(|program| keys_of(program).len());

    for is_pressed in [true, false] {
        desk.hear(Input::Key {
            code: LETTER,
            is_pressed,
        });
    }

    let mut heard = [false; 2];

    for ((program, before), heard) in programs.into_iter().zip(before).zip(&mut heard) {
        desk.talk(program);
        *heard = keys_of(program).len() > before;
    }

    heard
}

#[test]
fn a_prompt_that_waits_lets_the_person_use_a_window_and_come_back_to_it() {
    let mut desk = Desk::new();

    let mut program = desk.enter();
    let mut ours = desk.let_in(PART);

    let _keys = (program.seat(), ours.seat());
    let _window = program.opened(&mut desk, 900, 600);
    let prompt = ours.shown_part(&mut desk, overlay);

    ours.global::<VdeAskingV1>().wait(&prompt.surface);
    desk.talk(&mut ours);

    assert_eq!(
        taps_the_letter(&mut desk, [&mut program, &mut ours]),
        [false, true]
    );

    desk.shell.pick_an_emoji();

    assert!(desk.shell.overlay().is_some());

    let window = desk.shell.desktop.focused().unwrap().id;
    let screen = desk.shell.name_of_the_screen_in_use();

    desk.shell.put_away_or_bring(window);

    assert_eq!(
        taps_the_letter(&mut desk, [&mut program, &mut ours]),
        [true, false]
    );

    let whole = desk.shell.area_of(&screen).unwrap();

    desk.point_at(whole.size.width / 2, whole.size.height / 2);
    desk.press(LEFT);
    desk.release(LEFT);

    assert_eq!(
        taps_the_letter(&mut desk, [&mut program, &mut ours]),
        [false, true]
    );
}

#[test]
fn a_press_on_the_window_that_lies_in_front_already_takes_the_keys_from_a_prompt() {
    let mut desk = Desk::new();

    let mut program = desk.enter();
    let mut ours = desk.let_in(PART);

    let _keys = (program.seat(), ours.seat());
    let _window = program.opened(&mut desk, 900, 600);
    let prompt = ours.part(free_overlay);

    desk.talk(&mut ours);

    let (serial, ..) = *ours.heard.told_sizes.last().unwrap();

    ours.show_part(&prompt, serial, (200, 100));
    ours.global::<VdeAskingV1>().wait(&prompt.surface);
    desk.talk(&mut ours);

    let window = desk.shell.desktop.focused().unwrap().floating;

    desk.point_at(window.origin.x + 20, window.origin.y + 20);
    desk.press(LEFT);
    desk.release(LEFT);

    assert_eq!(
        taps_the_letter(&mut desk, [&mut program, &mut ours]),
        [true, false]
    );
}

#[test]
fn a_prompt_has_the_keys_again_once_no_window_could_take_them() {
    let mut desk = Desk::new();

    let mut program = desk.enter();
    let mut ours = desk.let_in(PART);

    let _keys = (program.seat(), ours.seat());
    let _window = program.opened(&mut desk, 900, 600);
    let prompt = ours.shown_part(&mut desk, overlay);

    ours.global::<VdeAskingV1>().wait(&prompt.surface);
    desk.talk(&mut ours);
    desk.shell.turns_away_from_what_waits();

    let window = desk.shell.desktop.focused().unwrap().id;

    desk.shell.minimize(window);

    assert_eq!(
        taps_the_letter(&mut desk, [&mut program, &mut ours]),
        [false, true]
    );
}

#[test]
fn a_prompt_is_carried_by_hand_and_stays_on_its_screen() {
    let mut desk = Desk::new();

    let mut ours = desk.let_in(PART);

    let _keys = ours.seat();
    let prompt = ours.part(free_overlay);

    desk.talk(&mut ours);

    let (serial, ..) = *ours.heard.told_sizes.last().unwrap();

    ours.show_part(&prompt, serial, (200, 100));
    desk.talk(&mut ours);

    let asking = ours.global::<VdeAskingV1>();

    asking.wait(&prompt.surface);
    desk.talk(&mut ours);

    let screen = desk.shell.name_of_the_screen_in_use();
    let whole = desk.shell.area_of(&screen).unwrap();
    let part = desk.shell.overlay().unwrap();
    let lies = |desk: &Desk| desk.shell.origin_of_a_part(part).unwrap();
    let before = lies(&desk);
    let (x, y) = (whole.size.width / 2, whole.size.height / 2);

    desk.point_at(x, y);
    asking.carry(&prompt.surface);
    desk.talk(&mut ours);
    desk.point_at(x + 30, y + 20);

    assert_eq!(lies(&desk), before);

    desk.point_at(x, y);
    desk.press(LEFT);
    asking.carry(&prompt.surface);
    desk.talk(&mut ours);
    desk.point_at(x + 30, y + 20);

    assert_eq!(
        lies(&desk),
        Point {
            x: before.x + 30,
            y: before.y + 20
        }
    );

    desk.point_at(0, 0);
    desk.release(LEFT);
    desk.point_at(x, y);

    assert_eq!(lies(&desk), whole.origin);
}

#[test]
fn a_prompt_that_draws_on_the_whole_screen_is_carried_until_its_card_meets_the_edge() {
    let mut desk = Desk::new();

    let mut ours = desk.let_in(PART);

    let _keys = ours.seat();
    let prompt = ours.part(free_overlay);

    desk.talk(&mut ours);

    let (serial, width, height) = *ours.heard.told_sizes.last().unwrap();

    let (width, height) = (width as i32, height as i32);
    let region = ours
        .global::<WlCompositor>()
        .create_region(&ours.handle, ());

    region.add(width / 2 - 100, height / 2 - 50, 200, 100);
    prompt.surface.set_input_region(Some(&region));
    ours.show_part(&prompt, serial, (width, height));

    let asking = ours.global::<VdeAskingV1>();

    asking.wait(&prompt.surface);
    desk.talk(&mut ours);
    desk.point_at(width / 2, height / 2);
    desk.press(LEFT);
    asking.carry(&prompt.surface);
    desk.talk(&mut ours);
    desk.point_at(0, 0);

    let part = desk.shell.overlay().unwrap();
    let lies = desk.shell.origin_of_a_part(part).unwrap();

    assert_eq!(
        lies,
        Point {
            x: 100 - width / 2,
            y: 50 - height / 2
        }
    );
}

#[test]
fn only_vdes_own_may_say_that_a_surface_is_a_question() {
    let mut desk = Desk::new();
    let offered = |program: &Program| {
        program
            .heard
            .globals
            .iter()
            .any(|(_, interface, _)| interface == "vde_asking_v1")
    };

    assert!(offered(&desk.let_in(PART)));
    assert!(offered(&desk.let_in(Guest::Helper)));
    assert!(!offered(&desk.enter()));
    assert!(!offered(&desk.let_in(Guest::Sandboxed)));
}

#[test]
fn a_question_that_was_there_behind_the_lock_appears_anew_once_it_is_opened() {
    let mut desk = Desk::new();

    let mut ours = desk.let_in(Guest::Helper);

    let _seat = ours.seat();
    let question = ours.covers(&mut desk);

    ours.asks_on(&question.surface);
    desk.talk(&mut ours);

    let mut locker = super::locking::Locker::enters(&mut desk);

    desk.shell.ask_to_lock();
    desk.after(5_000);
    locker.unlock(&mut desk);
    desk.point_at(500, 383);
    desk.press(LEFT);
    desk.release(LEFT);
    desk.talk(&mut ours);

    assert!(!desk.shell.is_locked());
    assert_eq!(presses_of(&ours), 0);

    desk.after(1_000);
    desk.press(LEFT);
    desk.release(LEFT);
    desk.talk(&mut ours);

    assert_eq!(presses_of(&ours), 1);
}

#[test]
fn a_question_of_a_helper_lets_windows_be_switched_and_typed_into_as_well() {
    let mut desk = Desk::new();

    let mut program = desk.enter();
    let mut ours = desk.let_in(Guest::Helper);

    let _keys = (program.seat(), ours.seat());
    let _windows = [
        program.opened(&mut desk, 900, 600),
        program.opened(&mut desk, 900, 600),
    ];
    let question = ours.layered(Layer::Overlay);

    question.raw.set_anchor(Anchor::all());
    question
        .raw
        .set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
    ours.show_layered(&mut desk, &question);
    ours.global::<VdeAskingV1>().ask(&question.surface);
    ours.global::<VdeAskingV1>().wait(&question.surface);
    desk.talk(&mut ours);
    desk.shell.time_is(Duration::from_secs(5));

    assert_eq!(
        taps_the_letter(&mut desk, [&mut program, &mut ours]),
        [false, true]
    );

    desk.shell.switch_windows(false);
    desk.shell.stop_switching(true);

    assert_eq!(
        taps_the_letter(&mut desk, [&mut program, &mut ours]),
        [true, false]
    );
}

#[test]
fn a_prompt_on_a_surface_of_the_whole_screen_is_carried_until_its_card_meets_the_edge() {
    let mut desk = Desk::new();

    let mut program = desk.enter();
    let mut ours = desk.let_in(Guest::Helper);

    let _keys = (program.seat(), ours.seat());
    let _window = program.opened(&mut desk, 900, 600);
    let prompt = ours.layered(Layer::Overlay);
    let card = ours
        .global::<WlCompositor>()
        .create_region(&ours.handle, ());

    card.add(400, 300, 200, 100);
    prompt.raw.set_anchor(Anchor::all());
    prompt
        .raw
        .set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
    prompt.surface.set_input_region(Some(&card));
    ours.show_layered(&mut desk, &prompt);

    let asking = ours.global::<VdeAskingV1>();

    asking.wait(&prompt.surface);
    desk.talk(&mut ours);

    let part = desk.shell.overlay().unwrap();
    let lies = |desk: &Desk| desk.shell.origin_of_a_part(part).unwrap();

    desk.point_at(500, 350);
    desk.press(LEFT);
    asking.carry(&prompt.surface);
    desk.talk(&mut ours);
    desk.point_at(530, 370);

    assert_eq!(lies(&desk), Point { x: 30, y: 20 });

    desk.point_at(0, 0);

    assert_eq!(lies(&desk), Point { x: -400, y: -300 });

    desk.release(LEFT);
    desk.point_at(700, 500);
    desk.press(LEFT);
    desk.release(LEFT);

    assert_eq!(
        taps_the_letter(&mut desk, [&mut program, &mut ours]),
        [true, false]
    );
}
