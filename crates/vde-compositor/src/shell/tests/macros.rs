use std::time::{Duration, Instant};

use rustix::process::Pid;
use vde_config::{
    Does, GamepadButton, MAX_STEPS, MIN_REPEAT_ROUND_MS, Macro, MacroRepeat, MacroStep,
    MacroTrigger, MouseButton,
};
use vde_input::Input;
use vde_protocol::client::{
    vde_asking_v1::VdeAskingV1,
    vde_knobs_v1::{Knob, VdeKnobsV1},
    vde_macro_pads_v1::VdeMacroPadsV1,
    vde_macro_recorder_v1::{self, Reason, VdeMacroRecorderV1},
    vde_macros_v1::VdeMacrosV1,
    vde_shell_surface_v1::VdeShellSurfaceV1,
    vde_shell_v1::VdeShellV1,
};
use wayland_client::{Connection, Dispatch, QueueHandle, WEnum, delegate_noop};
use wayland_protocols::wp::{
    keyboard_shortcuts_inhibit::zv1::client::zwp_keyboard_shortcuts_inhibit_manager_v1::ZwpKeyboardShortcutsInhibitManagerV1,
    text_input::zv3::client::{
        zwp_text_input_manager_v3::ZwpTextInputManagerV3,
        zwp_text_input_v3::{ContentHint, ContentPurpose, ZwpTextInputV3},
    },
};
use wayland_protocols_wlr::layer_shell::v1::client::{
    zwlr_layer_shell_v1::Layer, zwlr_layer_surface_v1::Anchor,
};

use super::{
    Desk, Guest, Heard, LEFT, Pane, Program, Visitor,
    locking::lock_with,
    parts::{PART, overlay},
};

const KEY_ESC: u16 = 1;
const KEY_E: u16 = 18;
const KEY_A: u16 = 30;
const KEY_B: u16 = 48;
const KEY_LEFTCTRL: u16 = 29;
const KEY_LEFTALT: u16 = 56;
const KEY_F9: u16 = 67;
const KEY_F10: u16 = 68;
const KEY_F12: u16 = 88;
const KEY_LEFTMETA: u16 = 125;
const BTN_SIDE: u16 = 0x113;
const BTN_EXTRA: u16 = 0x114;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TimedEvent {
    Key {
        time: u32,
        code: u32,
        is_pressed: bool,
    },
    Button {
        time: u32,
        code: u32,
        is_pressed: bool,
    },
    Wheel {
        axis: String,
        value120: i32,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Recorded {
    Key {
        code: u32,
        name: String,
        is_pressed: bool,
        time: u32,
    },
    Button {
        button: u32,
        is_pressed: bool,
        time: u32,
    },
    Wheel {
        x: i32,
        y: i32,
        time: u32,
    },
    Omitted,
    Ended(Reason),
}

delegate_noop!(Heard: VdeMacrosV1);
delegate_noop!(Heard: VdeMacroPadsV1);

impl Dispatch<VdeMacroRecorderV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &VdeMacroRecorderV1,
        event: vde_macro_recorder_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let recorded = match event {
            vde_macro_recorder_v1::Event::Key {
                code,
                name,
                is_pressed,
                time,
            } => Recorded::Key {
                code,
                name,
                is_pressed: is_pressed != 0,
                time,
            },
            vde_macro_recorder_v1::Event::Button {
                button,
                is_pressed,
                time,
            } => Recorded::Button {
                button,
                is_pressed: is_pressed != 0,
                time,
            },
            vde_macro_recorder_v1::Event::Wheel { x, y, time } => Recorded::Wheel { x, y, time },
            vde_macro_recorder_v1::Event::Omitted => Recorded::Omitted,
            vde_macro_recorder_v1::Event::Ended {
                reason: WEnum::Value(reason),
            } => Recorded::Ended(reason),
            _ => return,
        };

        heard.macro_recorded.push(recorded);
    }
}

fn open_window(desk: &mut Desk, guest: Guest, app_id: &str) -> (Program, Pane) {
    let mut program = desk.let_in(guest);

    program.seat();

    let pane = program.opened(desk, 200, 150);

    pane.toplevel.set_app_id(app_id.to_owned());
    desk.talk(&mut program);
    point_into_focused(desk);
    desk.talk(&mut program);
    program.heard.typed.clear();
    program.heard.pointed.clear();
    program.heard.macro_timed.clear();
    (program, pane)
}

fn point_into_focused(desk: &mut Desk) {
    let area = desk
        .shell
        .desktop
        .focused()
        .map(|window| desk.shell.area_of_window(window))
        .unwrap();

    desk.point_at(
        area.origin.x + area.size.width / 2,
        area.origin.y + area.size.height / 2,
    );
}

fn hear_at(desk: &mut Desk, ms: u64, input: Input) {
    let at = Duration::from_millis(ms);

    desk.shell.time_is(at);
    desk.shell.hear(input, at);
}

fn key_at(desk: &mut Desk, ms: u64, code: u16, is_pressed: bool) {
    hear_at(desk, ms, Input::Key { code, is_pressed });
}

fn button_at(desk: &mut Desk, ms: u64, code: u16, is_pressed: bool) {
    hear_at(desk, ms, Input::Button { code, is_pressed });
}

fn advance_to(desk: &mut Desk, ms: u64) {
    desk.shell.time_is(Duration::from_millis(ms));
}

fn drain_timed(desk: &mut Desk, program: &mut Program) -> Vec<TimedEvent> {
    desk.talk(program);
    std::mem::take(&mut program.heard.macro_timed)
}

fn assert_nothing_held(desk: &Desk) {
    assert!(!desk.shell.has_running_macros());
    assert!(desk.shell.seat.keys().held().is_empty());
    assert!(desk.shell.seat.buttons().is_empty());
}

fn a_field(desk: &mut Desk, program: &mut Program) -> ZwpTextInputV3 {
    let field = program.global::<ZwpTextInputManagerV3>().get_text_input(
        &program.global(),
        &program.handle,
        (),
    );

    desk.talk(program);
    field
}

fn set_field(
    desk: &mut Desk,
    program: &mut Program,
    field: &ZwpTextInputV3,
    hint: ContentHint,
    purpose: ContentPurpose,
) {
    field.enable();
    field.set_content_type(hint, purpose);
    field.commit();
    desk.talk(program);
}

#[test]
fn once_while_held_and_until_pressed_again_play_and_stop_cleanly() {
    let mut desk = Desk::new();

    let (mut app, _pane) = open_window(&mut desk, Guest::Program, "factorio");
    let mut portal = desk.let_in(PART);

    let pads: VdeMacroPadsV1 = portal
        .global::<VdeShellV1>()
        .get_macro_pads(&portal.handle, ());

    desk.talk(&mut portal);

    desk.shell.has_macros(&[
        Macro {
            name: "once".to_owned(),
            is_on: true,
            trigger: Some(MacroTrigger::Key("f9".parse().unwrap())),
            repeat: MacroRepeat::Once,
            programs: Vec::new(),
            steps: vec![
                MacroStep::KeyDown("e".parse().unwrap()),
                MacroStep::Wait(30),
            ],
        },
        Macro {
            name: "held".to_owned(),
            is_on: true,
            trigger: Some(MacroTrigger::Button(MouseButton::Side)),
            repeat: MacroRepeat::WhileHeld,
            programs: Vec::new(),
            steps: vec![
                MacroStep::KeyDown("a".parse().unwrap()),
                MacroStep::Wait(20),
                MacroStep::KeyUp("a".parse().unwrap()),
            ],
        },
        Macro {
            name: "toggle".to_owned(),
            is_on: true,
            trigger: Some(MacroTrigger::Gamepad(GamepadButton::RightBumper)),
            repeat: MacroRepeat::UntilPressedAgain,
            programs: Vec::new(),
            steps: vec![
                MacroStep::KeyDown("b".parse().unwrap()),
                MacroStep::Wait(60),
                MacroStep::KeyUp("b".parse().unwrap()),
            ],
        },
    ]);

    key_at(&mut desk, 100, KEY_F9, true);
    key_at(&mut desk, 105, KEY_F9, false);

    assert_eq!(
        drain_timed(&mut desk, &mut app),
        [TimedEvent::Key {
            time: 100,
            code: KEY_E.into(),
            is_pressed: true,
        }]
    );

    advance_to(&mut desk, 130);

    assert_eq!(
        drain_timed(&mut desk, &mut app),
        [TimedEvent::Key {
            time: 130,
            code: KEY_E.into(),
            is_pressed: false,
        }]
    );

    assert_nothing_held(&desk);

    button_at(&mut desk, 200, BTN_SIDE, true);

    assert_eq!(
        drain_timed(&mut desk, &mut app),
        [TimedEvent::Key {
            time: 200,
            code: KEY_A.into(),
            is_pressed: true,
        }]
    );

    advance_to(&mut desk, 220);

    assert_eq!(
        drain_timed(&mut desk, &mut app),
        [TimedEvent::Key {
            time: 220,
            code: KEY_A.into(),
            is_pressed: false,
        }]
    );

    advance_to(&mut desk, 250);

    assert_eq!(
        drain_timed(&mut desk, &mut app),
        [TimedEvent::Key {
            time: 250,
            code: KEY_A.into(),
            is_pressed: true,
        }]
    );

    button_at(&mut desk, 255, BTN_SIDE, false);

    assert_eq!(
        drain_timed(&mut desk, &mut app),
        [TimedEvent::Key {
            time: 255,
            code: KEY_A.into(),
            is_pressed: false,
        }]
    );

    assert_nothing_held(&desk);

    advance_to(&mut desk, 400);
    pads.button(1, "right-bumper".to_owned(), 1);
    desk.talk(&mut portal);
    pads.button(1, "right-bumper".to_owned(), 0);
    desk.talk(&mut portal);

    assert_eq!(
        drain_timed(&mut desk, &mut app),
        [TimedEvent::Key {
            time: 400,
            code: KEY_B.into(),
            is_pressed: true,
        }]
    );

    advance_to(&mut desk, 460);

    assert_eq!(
        drain_timed(&mut desk, &mut app),
        [
            TimedEvent::Key {
                time: 460,
                code: KEY_B.into(),
                is_pressed: false,
            },
            TimedEvent::Key {
                time: 460,
                code: KEY_B.into(),
                is_pressed: true,
            },
        ]
    );

    advance_to(&mut desk, 470);
    pads.button(1, "right-bumper".to_owned(), 1);
    desk.talk(&mut portal);

    assert_eq!(
        drain_timed(&mut desk, &mut app),
        [TimedEvent::Key {
            time: 470,
            code: KEY_B.into(),
            is_pressed: false,
        }]
    );

    assert_nothing_held(&desk);
}

#[test]
fn order_of_events_and_their_times_follow_the_pretended_clock() {
    let mut desk = Desk::new();

    let (mut app, _pane) = open_window(&mut desk, Guest::Program, "cs2");
    let mut panel = desk.let_in(PART);

    let _knobs: VdeKnobsV1 = panel.global::<VdeShellV1>().get_knobs(&panel.handle, ());

    desk.talk(&mut panel);

    desk.shell.has_macros(&[Macro {
        name: "Quick ping".to_owned(),
        is_on: true,
        trigger: Some(MacroTrigger::Button(MouseButton::Side)),
        repeat: MacroRepeat::Once,
        programs: Vec::new(),
        steps: vec![
            MacroStep::KeyDown("e".parse().unwrap()),
            MacroStep::Wait(45),
            MacroStep::ButtonDown(MouseButton::Left),
            MacroStep::ButtonUp(MouseButton::Left),
            MacroStep::Wheel { x: 0, y: -2 },
            MacroStep::Wait(120),
            MacroStep::KeyUp("e".parse().unwrap()),
            MacroStep::Shortcut(Does::Microphone),
        ],
    }]);

    assert_eq!(desk.shell.has_to_look_at(), None);

    button_at(&mut desk, 1000, BTN_SIDE, true);
    button_at(&mut desk, 1005, BTN_SIDE, false);

    assert_eq!(
        desk.shell.has_to_look_at(),
        Some(Duration::from_millis(1045))
    );
    assert_eq!(
        drain_timed(&mut desk, &mut app),
        [TimedEvent::Key {
            time: 1000,
            code: KEY_E.into(),
            is_pressed: true,
        }]
    );

    advance_to(&mut desk, 1045);

    assert_eq!(
        desk.shell.has_to_look_at(),
        Some(Duration::from_millis(1165))
    );
    assert_eq!(
        drain_timed(&mut desk, &mut app),
        [
            TimedEvent::Button {
                time: 1045,
                code: LEFT.into(),
                is_pressed: true,
            },
            TimedEvent::Button {
                time: 1045,
                code: LEFT.into(),
                is_pressed: false,
            },
            TimedEvent::Wheel {
                axis: "Value(VerticalScroll)".to_owned(),
                value120: -240,
            },
        ]
    );

    advance_to(&mut desk, 1165);
    desk.talk(&mut panel);

    assert_eq!(
        drain_timed(&mut desk, &mut app),
        [TimedEvent::Key {
            time: 1165,
            code: KEY_E.into(),
            is_pressed: false,
        }]
    );
    assert_eq!(
        panel.heard.turned,
        [(Knob::Microphone, true), (Knob::Microphone, false)]
    );

    assert_nothing_held(&desk);

    assert_eq!(desk.shell.macros_due_at(), None);
}

#[test]
fn every_stop_releases_all_held_keys_and_buttons() {
    let hold_macro = |trigger| Macro {
        name: "hold".to_owned(),
        is_on: true,
        trigger: Some(trigger),
        repeat: MacroRepeat::UntilPressedAgain,
        programs: Vec::new(),
        steps: vec![
            MacroStep::KeyDown("e".parse().unwrap()),
            MacroStep::ButtonDown(MouseButton::Left),
            MacroStep::Wait(500),
            MacroStep::ButtonUp(MouseButton::Left),
            MacroStep::KeyUp("e".parse().unwrap()),
        ],
    };

    let mut desk = Desk::new();

    let (app, _pane) = open_window(&mut desk, Guest::Program, "game");

    desk.shell
        .has_macros(&[hold_macro(MacroTrigger::Key("f9".parse().unwrap()))]);

    key_at(&mut desk, 100, KEY_F9, true);
    key_at(&mut desk, 101, KEY_F9, false);

    assert!(desk.shell.has_running_macros());
    assert_eq!(desk.shell.seat.keys().held(), [u32::from(KEY_E)]);
    assert_eq!(desk.shell.seat.buttons(), [LEFT]);

    key_at(&mut desk, 110, KEY_LEFTCTRL, true);
    key_at(&mut desk, 111, KEY_LEFTMETA, true);
    key_at(&mut desk, 112, KEY_ESC, true);
    key_at(&mut desk, 113, KEY_ESC, false);
    key_at(&mut desk, 114, KEY_LEFTMETA, false);
    key_at(&mut desk, 115, KEY_LEFTCTRL, false);

    assert_nothing_held(&desk);

    desk.shell
        .has_stop_macros_chords(&["alt+f12".parse().unwrap()]);
    key_at(&mut desk, 200, KEY_F9, true);
    key_at(&mut desk, 201, KEY_F9, false);

    assert!(desk.shell.has_running_macros());

    key_at(&mut desk, 210, KEY_LEFTALT, true);
    key_at(&mut desk, 211, KEY_F12, true);
    key_at(&mut desk, 212, KEY_F12, false);
    key_at(&mut desk, 213, KEY_LEFTALT, false);

    assert_nothing_held(&desk);

    key_at(&mut desk, 250, KEY_F9, true);
    key_at(&mut desk, 251, KEY_F9, false);

    assert!(desk.shell.has_running_macros());

    key_at(&mut desk, 260, KEY_LEFTMETA, true);
    key_at(&mut desk, 261, KEY_ESC, true);
    key_at(&mut desk, 262, KEY_ESC, false);
    key_at(&mut desk, 263, KEY_LEFTMETA, false);

    assert_nothing_held(&desk);

    key_at(&mut desk, 300, KEY_F9, true);
    key_at(&mut desk, 301, KEY_F9, false);

    assert!(desk.shell.has_running_macros());

    let mut locker = desk.enter();

    locker.seat();

    let _lock = lock_with(&mut locker, &mut desk);

    assert!(desk.shell.is_locked());

    assert_nothing_held(&desk);

    let mut desk = Desk::new();

    let (_app, _pane) = open_window(&mut desk, Guest::Program, "game");

    desk.shell
        .has_macros(&[hold_macro(MacroTrigger::Key("f9".parse().unwrap()))]);
    key_at(&mut desk, 100, KEY_F9, true);
    key_at(&mut desk, 101, KEY_F9, false);

    assert!(desk.shell.has_running_macros());

    desk.shell.sleep();

    assert_nothing_held(&desk);

    desk.shell.wake();
    point_into_focused(&mut desk);
    key_at(&mut desk, 200, KEY_F9, true);
    key_at(&mut desk, 201, KEY_F9, false);

    assert!(desk.shell.has_running_macros());

    desk.shell.locks_when_left(true);
    desk.shell.sleep();
    desk.shell.is_left_for_another_console();

    assert_nothing_held(&desk);

    desk.shell.wake();
    point_into_focused(&mut desk);
    key_at(&mut desk, 300, KEY_F9, true);
    key_at(&mut desk, 301, KEY_F9, false);

    assert!(desk.shell.has_running_macros());

    let (_other, other_pane) = open_window(&mut desk, Guest::Program, "other");
    let other_window = desk
        .shell
        .desktop
        .lowest_first()
        .find(|window| {
            desk.shell
                .toplevels
                .get(&window.id)
                .is_some_and(|toplevel| toplevel.app_id == "other")
        })
        .unwrap()
        .id;

    desk.shell.bring(other_window);

    assert_nothing_held(&desk);

    let _ = other_pane;

    key_at(&mut desk, 400, KEY_F9, true);
    key_at(&mut desk, 401, KEY_F9, false);

    assert!(desk.shell.has_running_macros());

    desk.shell.has_macros(&[]);

    assert_nothing_held(&desk);

    desk.shell
        .has_macros(&[hold_macro(MacroTrigger::Key("f9".parse().unwrap()))]);
    key_at(&mut desk, 500, KEY_F9, true);
    key_at(&mut desk, 501, KEY_F9, false);

    assert!(desk.shell.has_running_macros());

    desk.shell.let_go_of_keys();

    assert_nothing_held(&desk);

    let mut portal = desk.let_in(PART);

    let pads: VdeMacroPadsV1 = portal
        .global::<VdeShellV1>()
        .get_macro_pads(&portal.handle, ());

    desk.talk(&mut portal);
    desk.shell.has_macros(&[hold_macro(MacroTrigger::Gamepad(
        GamepadButton::RightBumper,
    ))]);

    advance_to(&mut desk, 600);
    pads.button(7, "right-bumper".to_owned(), 1);
    desk.talk(&mut portal);

    assert!(desk.shell.has_running_macros());

    pads.pad_gone(7);
    desk.talk(&mut portal);

    assert_nothing_held(&desk);

    advance_to(&mut desk, 700);
    pads.button(7, "right-bumper".to_owned(), 1);
    desk.talk(&mut portal);

    assert!(desk.shell.has_running_macros());

    pads.destroy();
    desk.talk(&mut portal);

    assert_nothing_held(&desk);

    let _ = app;
}

#[test]
fn person_and_macro_holding_the_same_key_and_button_are_counted_apart() {
    let mut desk = Desk::new();

    let (mut app, _pane) = open_window(&mut desk, Guest::Program, "game");

    desk.shell.has_macros(&[Macro {
        name: "overlap".to_owned(),
        is_on: true,
        trigger: Some(MacroTrigger::Button(MouseButton::Side)),
        repeat: MacroRepeat::Once,
        programs: Vec::new(),
        steps: vec![
            MacroStep::KeyDown("e".parse().unwrap()),
            MacroStep::ButtonDown(MouseButton::Left),
            MacroStep::Wait(50),
            MacroStep::ButtonUp(MouseButton::Left),
            MacroStep::KeyUp("e".parse().unwrap()),
        ],
    }]);

    key_at(&mut desk, 100, KEY_E, true);
    button_at(&mut desk, 100, LEFT, true);

    let _ = drain_timed(&mut desk, &mut app);

    button_at(&mut desk, 110, BTN_SIDE, true);
    button_at(&mut desk, 115, BTN_SIDE, false);
    advance_to(&mut desk, 160);

    assert!(drain_timed(&mut desk, &mut app).is_empty());
    assert_eq!(desk.shell.seat.keys().held(), [u32::from(KEY_E)]);
    assert_eq!(desk.shell.seat.buttons(), [LEFT]);

    key_at(&mut desk, 170, KEY_E, false);
    button_at(&mut desk, 170, LEFT, false);

    assert_eq!(
        drain_timed(&mut desk, &mut app),
        [
            TimedEvent::Key {
                time: 170,
                code: KEY_E.into(),
                is_pressed: false,
            },
            TimedEvent::Button {
                time: 170,
                code: LEFT.into(),
                is_pressed: false,
            },
        ]
    );

    assert_nothing_held(&desk);

    button_at(&mut desk, 300, BTN_SIDE, true);
    button_at(&mut desk, 305, BTN_SIDE, false);

    assert_eq!(
        drain_timed(&mut desk, &mut app),
        [
            TimedEvent::Key {
                time: 300,
                code: KEY_E.into(),
                is_pressed: true,
            },
            TimedEvent::Button {
                time: 300,
                code: LEFT.into(),
                is_pressed: true,
            },
        ]
    );

    key_at(&mut desk, 310, KEY_E, true);
    key_at(&mut desk, 320, KEY_E, false);
    button_at(&mut desk, 310, LEFT, true);
    button_at(&mut desk, 320, LEFT, false);

    assert!(drain_timed(&mut desk, &mut app).is_empty());
    assert_eq!(desk.shell.seat.keys().held(), [u32::from(KEY_E)]);
    assert_eq!(desk.shell.seat.buttons(), [LEFT]);

    advance_to(&mut desk, 350);

    assert_eq!(
        drain_timed(&mut desk, &mut app),
        [
            TimedEvent::Button {
                time: 350,
                code: LEFT.into(),
                is_pressed: false,
            },
            TimedEvent::Key {
                time: 350,
                code: KEY_E.into(),
                is_pressed: false,
            },
        ]
    );

    assert_nothing_held(&desk);
}

#[test]
fn a_macro_for_one_program_does_not_fire_in_another_and_a_vm_keeps_all_keys() {
    let mut desk = Desk::new();

    desk.shell.has_macros(&[
        Macro {
            name: "factorio only".to_owned(),
            is_on: true,
            trigger: Some(MacroTrigger::Key("f9".parse().unwrap())),
            repeat: MacroRepeat::Once,
            programs: vec!["factorio".to_owned()],
            steps: vec![
                MacroStep::KeyDown("a".parse().unwrap()),
                MacroStep::KeyUp("a".parse().unwrap()),
            ],
        },
        Macro {
            name: "everywhere".to_owned(),
            is_on: true,
            trigger: Some(MacroTrigger::Key("f10".parse().unwrap())),
            repeat: MacroRepeat::Once,
            programs: Vec::new(),
            steps: vec![
                MacroStep::KeyDown("b".parse().unwrap()),
                MacroStep::KeyUp("b".parse().unwrap()),
            ],
        },
    ]);

    let (mut blender, _blender_pane) = open_window(&mut desk, Guest::Program, "blender");

    key_at(&mut desk, 100, KEY_F9, true);
    key_at(&mut desk, 110, KEY_F9, false);

    assert_eq!(
        drain_timed(&mut desk, &mut blender),
        [
            TimedEvent::Key {
                time: 100,
                code: KEY_F9.into(),
                is_pressed: true,
            },
            TimedEvent::Key {
                time: 110,
                code: KEY_F9.into(),
                is_pressed: false,
            },
        ]
    );

    let (mut factorio, _factorio_pane) = open_window(&mut desk, Guest::Program, "factorio");

    key_at(&mut desk, 200, KEY_F9, true);
    key_at(&mut desk, 210, KEY_F9, false);

    assert_eq!(
        drain_timed(&mut desk, &mut factorio),
        [
            TimedEvent::Key {
                time: 200,
                code: KEY_A.into(),
                is_pressed: true,
            },
            TimedEvent::Key {
                time: 200,
                code: KEY_A.into(),
                is_pressed: false,
            },
        ]
    );

    advance_to(&mut desk, 2000);

    let (mut vm, vm_pane) = open_window(&mut desk, Guest::Program, "qemu");
    let manager: ZwpKeyboardShortcutsInhibitManagerV1 = vm.global();

    let _inhibitor = manager.inhibit_shortcuts(&vm_pane.surface, &vm.global(), &vm.handle, ());

    desk.talk(&mut vm);

    assert!(desk.shell.takes_all_keys());

    key_at(&mut desk, 300, KEY_F10, true);
    key_at(&mut desk, 310, KEY_F10, false);

    assert_eq!(
        drain_timed(&mut desk, &mut vm),
        [
            TimedEvent::Key {
                time: 300,
                code: KEY_F10.into(),
                is_pressed: true,
            },
            TimedEvent::Key {
                time: 310,
                code: KEY_F10.into(),
                is_pressed: false,
            },
        ]
    );
}

#[test]
fn played_keys_begin_no_other_macro_and_no_macro_begins_itself() {
    let mut desk = Desk::new();

    let (mut app, _pane) = open_window(&mut desk, Guest::Program, "editor");

    desk.shell.has_macros(&[
        Macro {
            name: "self and chain".to_owned(),
            is_on: true,
            trigger: Some(MacroTrigger::Key("f9".parse().unwrap())),
            repeat: MacroRepeat::Once,
            programs: Vec::new(),
            steps: vec![
                MacroStep::KeyDown("f9".parse().unwrap()),
                MacroStep::KeyUp("f9".parse().unwrap()),
                MacroStep::KeyDown("f10".parse().unwrap()),
                MacroStep::KeyUp("f10".parse().unwrap()),
                MacroStep::ButtonDown(MouseButton::Extra),
                MacroStep::ButtonUp(MouseButton::Extra),
            ],
        },
        Macro {
            name: "chained key".to_owned(),
            is_on: true,
            trigger: Some(MacroTrigger::Key("f10".parse().unwrap())),
            repeat: MacroRepeat::Once,
            programs: Vec::new(),
            steps: vec![
                MacroStep::KeyDown("b".parse().unwrap()),
                MacroStep::KeyUp("b".parse().unwrap()),
            ],
        },
        Macro {
            name: "chained button".to_owned(),
            is_on: true,
            trigger: Some(MacroTrigger::Button(MouseButton::Extra)),
            repeat: MacroRepeat::Once,
            programs: Vec::new(),
            steps: vec![
                MacroStep::KeyDown("a".parse().unwrap()),
                MacroStep::KeyUp("a".parse().unwrap()),
            ],
        },
    ]);

    key_at(&mut desk, 100, KEY_F9, true);
    key_at(&mut desk, 110, KEY_F9, false);

    assert_eq!(
        drain_timed(&mut desk, &mut app),
        [
            TimedEvent::Key {
                time: 100,
                code: KEY_F9.into(),
                is_pressed: true,
            },
            TimedEvent::Key {
                time: 100,
                code: KEY_F9.into(),
                is_pressed: false,
            },
            TimedEvent::Key {
                time: 100,
                code: KEY_F10.into(),
                is_pressed: true,
            },
            TimedEvent::Key {
                time: 100,
                code: KEY_F10.into(),
                is_pressed: false,
            },
            TimedEvent::Button {
                time: 100,
                code: BTN_EXTRA.into(),
                is_pressed: true,
            },
            TimedEvent::Button {
                time: 100,
                code: BTN_EXTRA.into(),
                is_pressed: false,
            },
        ]
    );

    assert_nothing_held(&desk);
}

#[test]
fn a_repeating_macro_respects_the_least_time_of_a_round() {
    let mut desk = Desk::new();

    let (mut app, _pane) = open_window(&mut desk, Guest::Program, "game");

    desk.shell.has_macros(&[Macro {
        name: "fast".to_owned(),
        is_on: true,
        trigger: Some(MacroTrigger::Button(MouseButton::Side)),
        repeat: MacroRepeat::WhileHeld,
        programs: Vec::new(),
        steps: vec![
            MacroStep::KeyDown("a".parse().unwrap()),
            MacroStep::KeyUp("a".parse().unwrap()),
        ],
    }]);

    button_at(&mut desk, 1000, BTN_SIDE, true);

    assert_eq!(
        drain_timed(&mut desk, &mut app),
        [
            TimedEvent::Key {
                time: 1000,
                code: KEY_A.into(),
                is_pressed: true,
            },
            TimedEvent::Key {
                time: 1000,
                code: KEY_A.into(),
                is_pressed: false,
            },
        ]
    );
    assert_eq!(
        desk.shell.has_to_look_at(),
        Some(Duration::from_millis(1000 + u64::from(MIN_REPEAT_ROUND_MS)))
    );

    advance_to(&mut desk, 1000 + u64::from(MIN_REPEAT_ROUND_MS) - 1);

    assert!(drain_timed(&mut desk, &mut app).is_empty());

    advance_to(&mut desk, 1000 + u64::from(MIN_REPEAT_ROUND_MS));

    assert_eq!(
        drain_timed(&mut desk, &mut app),
        [
            TimedEvent::Key {
                time: 1000 + MIN_REPEAT_ROUND_MS,
                code: KEY_A.into(),
                is_pressed: true,
            },
            TimedEvent::Key {
                time: 1000 + MIN_REPEAT_ROUND_MS,
                code: KEY_A.into(),
                is_pressed: false,
            },
        ]
    );

    button_at(&mut desk, 1100, BTN_SIDE, false);
    assert_nothing_held(&desk);

    let _ = drain_timed(&mut desk, &mut app);

    desk.shell.has_macros(&[Macro {
        name: "short wait".to_owned(),
        is_on: true,
        trigger: Some(MacroTrigger::Button(MouseButton::Side)),
        repeat: MacroRepeat::WhileHeld,
        programs: Vec::new(),
        steps: vec![
            MacroStep::KeyDown("a".parse().unwrap()),
            MacroStep::Wait(20),
            MacroStep::KeyUp("a".parse().unwrap()),
        ],
    }]);

    button_at(&mut desk, 2000, BTN_SIDE, true);

    assert_eq!(
        drain_timed(&mut desk, &mut app),
        [TimedEvent::Key {
            time: 2000,
            code: KEY_A.into(),
            is_pressed: true,
        }]
    );

    advance_to(&mut desk, 2020);

    assert_eq!(
        drain_timed(&mut desk, &mut app),
        [TimedEvent::Key {
            time: 2020,
            code: KEY_A.into(),
            is_pressed: false,
        }]
    );
    assert_eq!(
        desk.shell.macros_due_at(),
        Some(Duration::from_millis(2000 + u64::from(MIN_REPEAT_ROUND_MS)))
    );

    advance_to(&mut desk, 2000 + u64::from(MIN_REPEAT_ROUND_MS));

    assert_eq!(
        drain_timed(&mut desk, &mut app),
        [TimedEvent::Key {
            time: 2000 + MIN_REPEAT_ROUND_MS,
            code: KEY_A.into(),
            is_pressed: true,
        }]
    );

    button_at(&mut desk, 2060, BTN_SIDE, false);
    assert_nothing_held(&desk);
}

#[test]
fn recording_hears_keys_buttons_and_wheel_until_stopped_left_or_limit() {
    let mut desk = Desk::new();

    let (mut settings, pane) = open_window(&mut desk, Guest::Helper, "vde-settings");
    let manager: VdeMacrosV1 = settings.global();

    advance_to(&mut desk, 1000);

    let recorder = manager.record(Some(&pane.surface), &settings.handle, ());

    desk.talk(&mut settings);

    key_at(&mut desk, 1000, KEY_E, true);
    button_at(&mut desk, 1045, LEFT, true);
    button_at(&mut desk, 1045, LEFT, false);
    hear_at(
        &mut desk,
        1080,
        Input::Scrolled {
            right: 0,
            down: -240,
            is_inverted: false,
        },
    );
    key_at(&mut desk, 1165, KEY_E, false);
    key_at(&mut desk, 1200, KEY_LEFTCTRL, true);
    key_at(&mut desk, 1201, KEY_LEFTMETA, true);
    key_at(&mut desk, 1202, KEY_ESC, true);
    desk.talk(&mut settings);

    assert!(settings.heard.macro_timed.is_empty());
    assert_eq!(
        settings.heard.macro_recorded,
        [
            Recorded::Key {
                code: KEY_E.into(),
                name: "e".to_owned(),
                is_pressed: true,
                time: 0,
            },
            Recorded::Button {
                button: LEFT.into(),
                is_pressed: true,
                time: 45,
            },
            Recorded::Button {
                button: LEFT.into(),
                is_pressed: false,
                time: 45,
            },
            Recorded::Wheel {
                x: 0,
                y: -2,
                time: 80,
            },
            Recorded::Key {
                code: KEY_E.into(),
                name: "e".to_owned(),
                is_pressed: false,
                time: 165,
            },
            Recorded::Key {
                code: KEY_LEFTCTRL.into(),
                name: "ctrl".to_owned(),
                is_pressed: true,
                time: 200,
            },
            Recorded::Key {
                code: KEY_LEFTMETA.into(),
                name: "super".to_owned(),
                is_pressed: true,
                time: 201,
            },
            Recorded::Ended(Reason::Stopped),
        ]
    );

    recorder.destroy();
    key_at(&mut desk, 1203, KEY_ESC, false);
    key_at(&mut desk, 1204, KEY_LEFTMETA, false);
    key_at(&mut desk, 1205, KEY_LEFTCTRL, false);
    settings.heard.macro_recorded.clear();

    let recorder = manager.record(Some(&pane.surface), &settings.handle, ());

    desk.talk(&mut settings);

    let (mut other, other_pane) = open_window(&mut desk, Guest::Program, "other");

    desk.talk(&mut settings);

    assert_eq!(
        settings.heard.macro_recorded,
        [Recorded::Ended(Reason::LeftWindow)]
    );

    recorder.destroy();
    other_pane.toplevel.destroy();
    desk.talk(&mut other);
    desk.talk(&mut settings);
    settings.heard.macro_recorded.clear();

    advance_to(&mut desk, 2000);

    let recorder = manager.record(Some(&pane.surface), &settings.handle, ());

    desk.talk(&mut settings);

    for step in 0..MAX_STEPS {
        key_at(&mut desk, 2000 + step as u64, KEY_A, step % 2 == 0);
    }

    desk.talk(&mut settings);

    assert_eq!(settings.heard.macro_recorded.len(), MAX_STEPS + 1);
    assert_eq!(
        settings.heard.macro_recorded.last(),
        Some(&Recorded::Ended(Reason::Limit))
    );

    recorder.destroy();
    settings.heard.macro_recorded.clear();

    advance_to(&mut desk, 5000);

    let _recorder = manager.record(Some(&pane.surface), &settings.handle, ());

    desk.talk(&mut settings);
    advance_to(&mut desk, 65_000);
    desk.talk(&mut settings);

    assert_eq!(
        settings.heard.macro_recorded,
        [Recorded::Ended(Reason::Limit)]
    );
}

#[test]
fn recording_hears_nothing_in_any_password_field_and_only_sends_omitted() {
    for (hint, purpose) in [
        (ContentHint::None, ContentPurpose::Password),
        (ContentHint::None, ContentPurpose::Pin),
        (ContentHint::HiddenText, ContentPurpose::Normal),
        (ContentHint::SensitiveData, ContentPurpose::Normal),
    ] {
        let mut desk = Desk::new();

        let (mut settings, pane) = open_window(&mut desk, Guest::Helper, "vde-settings");
        let field = a_field(&mut desk, &mut settings);
        let manager: VdeMacrosV1 = settings.global();

        let recorder = manager.record(Some(&pane.surface), &settings.handle, ());

        desk.talk(&mut settings);
        set_field(&mut desk, &mut settings, &field, hint, purpose);

        key_at(&mut desk, 100, KEY_A, true);
        key_at(&mut desk, 110, KEY_A, false);
        key_at(&mut desk, 120, KEY_B, true);
        key_at(&mut desk, 130, KEY_B, false);
        desk.talk(&mut settings);

        assert_eq!(
            settings.heard.macro_recorded,
            [Recorded::Omitted],
            "secret field {hint:?} {purpose:?} leaked"
        );

        recorder.destroy();
    }

    let mut desk = Desk::new();

    let (mut settings, pane) = open_window(&mut desk, Guest::Helper, "vde-settings");
    let manager: VdeMacrosV1 = settings.global();

    let recorder = manager.record(Some(&pane.surface), &settings.handle, ());

    desk.talk(&mut settings);

    let mut polkit = desk.let_in(PART);

    polkit.seat();

    let asked = polkit.shown_part(&mut desk, overlay);
    let polkit_surface: &VdeShellSurfaceV1 = &asked.raw;

    polkit_surface.hides_its_keys();
    desk.talk(&mut polkit);

    key_at(&mut desk, 200, KEY_A, true);
    key_at(&mut desk, 210, KEY_A, false);
    desk.talk(&mut settings);

    assert_eq!(settings.heard.macro_recorded, [Recorded::Omitted]);

    polkit_surface.destroy();
    desk.talk(&mut polkit);
    settings.heard.macro_recorded.clear();

    let mut asking = desk.let_in(Guest::Helper);

    asking.seat();

    let question = asking.layered(Layer::Overlay);

    question
        .raw
        .set_anchor(Anchor::Top | Anchor::Bottom | Anchor::Left | Anchor::Right);
    asking.show_layered(&mut desk, &question);
    asking.global::<VdeAskingV1>().ask(&question.surface);
    desk.talk(&mut asking);

    key_at(&mut desk, 250, KEY_A, true);
    key_at(&mut desk, 260, KEY_A, false);
    desk.talk(&mut settings);

    assert_eq!(settings.heard.macro_recorded, [Recorded::Omitted]);

    question.raw.destroy();
    desk.talk(&mut asking);
    settings.heard.macro_recorded.clear();

    let mut locker = desk.enter();

    locker.seat();

    let _lock = lock_with(&mut locker, &mut desk);

    assert!(desk.shell.is_locked());

    key_at(&mut desk, 300, KEY_B, true);
    key_at(&mut desk, 310, KEY_B, false);
    desk.talk(&mut settings);

    assert_eq!(settings.heard.macro_recorded, [Recorded::Omitted]);

    recorder.destroy();

    let mut desk = Desk::new();

    let (mut settings, pane) = open_window(&mut desk, Guest::Helper, "vde-settings");
    let manager: VdeMacrosV1 = settings.global();

    let _recorder = manager.record(Some(&pane.surface), &settings.handle, ());

    desk.talk(&mut settings);

    let (_keyring, _keyring_pane) = open_window(&mut desk, Guest::Helper, "vde-keyring");

    key_at(&mut desk, 400, KEY_A, true);
    key_at(&mut desk, 410, KEY_A, false);
    desk.talk(&mut settings);

    assert!(settings.heard.macro_recorded.iter().all(|event| matches!(
        event,
        Recorded::Ended(Reason::LeftWindow) | Recorded::Omitted
    )));
}

#[test]
fn a_stranger_cannot_record_nor_strike_a_gamepads_macro() {
    let mut desk = Desk::new();

    for guest in [Guest::Program, Guest::X11, Guest::Sandboxed] {
        let stranger = desk.let_in(guest);

        assert!(
            !stranger
                .heard
                .globals
                .iter()
                .any(|(_, name, _)| name == "vde_macros_v1" || name == "vde_shell_v1"),
            "{guest:?} saw a private macro interface"
        );
    }

    let (mut files, files_pane) = open_window(&mut desk, Guest::Helper, "vde-files");

    assert!(
        !files
            .heard
            .globals
            .iter()
            .any(|(_, name, _)| name == "vde_shell_v1")
    );

    let manager: VdeMacrosV1 = files.global();
    let recorder = manager.record(Some(&files_pane.surface), &files.handle, ());

    desk.talk(&mut files);

    assert_eq!(
        files.heard.macro_recorded,
        [Recorded::Ended(Reason::Refused)]
    );

    recorder.destroy();

    let pid = Pid::from_raw(4242);
    let mut settings_window = desk.let_in_as(Visitor {
        process: pid,
        ..Guest::Helper.into()
    });

    settings_window.seat();

    let pane = settings_window.opened(&mut desk, 200, 150);

    pane.toplevel.set_app_id("vde-settings".to_owned());
    desk.talk(&mut settings_window);

    let mut other_helper = desk.let_in_as(Visitor {
        process: Pid::from_raw(9999),
        ..Guest::Helper.into()
    });

    let other_mgr: VdeMacrosV1 = other_helper.global();
    let refused = other_mgr.record(None, &other_helper.handle, ());

    desk.talk(&mut other_helper);

    assert_eq!(
        other_helper.heard.macro_recorded,
        [Recorded::Ended(Reason::Refused)]
    );

    refused.destroy();

    let mut settings_helper = desk.let_in_as(Visitor {
        process: pid,
        ..Guest::Helper.into()
    });

    let helper_mgr: VdeMacrosV1 = settings_helper.global();
    let allowed = helper_mgr.record(None, &settings_helper.handle, ());

    desk.talk(&mut settings_helper);
    key_at(&mut desk, 50, KEY_E, true);
    desk.talk(&mut settings_helper);

    assert_eq!(
        settings_helper.heard.macro_recorded,
        [Recorded::Key {
            code: KEY_E.into(),
            name: "e".to_owned(),
            is_pressed: true,
            time: 50,
        }]
    );

    allowed.destroy();
}

#[test]
fn nothing_wakes_while_no_macro_plays_and_keys_without_macros_stay_fast() {
    const ITERATIONS: usize = 50_000;

    let mut desk = Desk::new();

    let (_app, _pane) = open_window(&mut desk, Guest::Program, "editor");

    assert_eq!(desk.shell.has_to_look_at(), None);
    assert_eq!(desk.shell.macros_due_at(), None);

    let baseline_start = Instant::now();

    for i in 0..ITERATIONS {
        desk.shell.heed_a_key(KEY_A, i % 2 == 0, i as u32);
    }

    let baseline = baseline_start.elapsed();

    let with_check_start = Instant::now();

    for i in 0..ITERATIONS {
        desk.shell.hear(
            Input::Key {
                code: KEY_A,
                is_pressed: i % 2 == 0,
            },
            Duration::from_millis(i as u64),
        );
    }

    let with_check = with_check_start.elapsed();

    eprintln!(
        "keys without macros ({ITERATIONS} events): baseline={baseline:?} ({:.1} ns/key), through hear={with_check:?} ({:.1} ns/key)",
        baseline.as_nanos() as f64 / ITERATIONS as f64,
        with_check.as_nanos() as f64 / ITERATIONS as f64,
    );

    assert_eq!(desk.shell.macros_due_at(), None);

    desk.shell.has_macros(&[Macro {
        name: "idle".to_owned(),
        is_on: true,
        trigger: Some(MacroTrigger::Key("f9".parse().unwrap())),
        repeat: MacroRepeat::Once,
        programs: Vec::new(),
        steps: vec![
            MacroStep::KeyDown("e".parse().unwrap()),
            MacroStep::Wait(30),
            MacroStep::KeyUp("e".parse().unwrap()),
        ],
    }]);

    assert_eq!(desk.shell.macros_due_at(), None);
}

#[test]
fn a_chord_that_begins_a_macro_does_not_colour_what_is_played() {
    let mut desk = Desk::new();

    let (mut program, _pane) = open_window(&mut desk, Guest::Program, "writer");

    desk.shell.has_macros(&[Macro {
        name: "types".to_owned(),
        trigger: Some(MacroTrigger::Key("ctrl+f9".parse().unwrap())),
        steps: vec![
            MacroStep::KeyDown("e".parse().unwrap()),
            MacroStep::KeyUp("e".parse().unwrap()),
            MacroStep::Wait(100),
            MacroStep::KeyDown("a".parse().unwrap()),
            MacroStep::KeyUp("a".parse().unwrap()),
        ],
        ..Macro::default()
    }]);

    let keys = |events: Vec<TimedEvent>| -> Vec<(u32, bool)> {
        events
            .into_iter()
            .filter_map(|event| match event {
                TimedEvent::Key {
                    code, is_pressed, ..
                } => Some((code, is_pressed)),
                _ => None,
            })
            .collect()
    };
    let control = u32::from(KEY_LEFTCTRL);

    key_at(&mut desk, 1000, KEY_LEFTCTRL, true);
    key_at(&mut desk, 1010, KEY_F9, true);

    assert_eq!(
        keys(drain_timed(&mut desk, &mut program)),
        [
            (control, true),
            (control, false),
            (KEY_E.into(), true),
            (KEY_E.into(), false),
        ]
    );

    advance_to(&mut desk, 1110);

    assert_eq!(
        keys(drain_timed(&mut desk, &mut program)),
        [(KEY_A.into(), true), (KEY_A.into(), false), (control, true),]
    );

    key_at(&mut desk, 1120, KEY_F9, false);
    key_at(&mut desk, 1130, KEY_F9, true);
    key_at(&mut desk, 1140, KEY_LEFTCTRL, false);
    key_at(&mut desk, 1150, KEY_F9, false);

    assert!(desk.shell.has_running_macros());

    advance_to(&mut desk, 1230);

    assert_eq!(
        keys(drain_timed(&mut desk, &mut program)),
        [
            (control, false),
            (KEY_E.into(), true),
            (KEY_E.into(), false),
            (KEY_A.into(), true),
            (KEY_A.into(), false),
        ]
    );

    assert_nothing_held(&desk);

    key_at(&mut desk, 2000, KEY_LEFTCTRL, true);
    key_at(&mut desk, 2010, KEY_F9, true);
    key_at(&mut desk, 2020, KEY_LEFTMETA, true);
    key_at(&mut desk, 2030, KEY_ESC, true);
    key_at(&mut desk, 2040, KEY_ESC, false);
    key_at(&mut desk, 2050, KEY_LEFTMETA, false);
    key_at(&mut desk, 2060, KEY_LEFTCTRL, false);
    key_at(&mut desk, 2070, KEY_F9, false);

    assert_nothing_held(&desk);
}

#[test]
fn a_recording_leaves_no_key_hanging_at_either_end() {
    let mut desk = Desk::new();

    let (mut settings, pane) = open_window(&mut desk, Guest::Helper, "vde-settings");
    let manager: VdeMacrosV1 = settings.global();

    key_at(&mut desk, 1000, KEY_A, true);

    let recorder = manager.record(Some(&pane.surface), &settings.handle, ());

    desk.talk(&mut settings);
    settings.heard.macro_timed.clear();

    key_at(&mut desk, 1010, KEY_A, false);
    key_at(&mut desk, 1020, KEY_E, true);
    button_at(&mut desk, 1030, LEFT, true);
    desk.talk(&mut settings);

    assert_eq!(
        settings.heard.macro_timed,
        [TimedEvent::Key {
            time: 1010,
            code: KEY_A.into(),
            is_pressed: false,
        }]
    );
    assert_eq!(settings.heard.macro_recorded.len(), 2);

    recorder.destroy();
    desk.talk(&mut settings);
    settings.heard.macro_timed.clear();

    key_at(&mut desk, 1040, KEY_E, false);
    button_at(&mut desk, 1050, LEFT, false);
    desk.talk(&mut settings);

    assert!(settings.heard.macro_timed.is_empty());

    assert_nothing_held(&desk);
}
