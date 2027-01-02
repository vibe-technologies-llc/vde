use std::time::{Duration, Instant};

use vde_core::{Chord, Key, Modifiers, Point};
use vde_input::{Chords, Command, Input, Keys, Shortcuts};
use vde_protocol::client::{
    vde_remote_v1::{self, VdeRemoteV1},
    vde_shell_surface_v1::VdeShellSurfaceV1,
    vde_shell_v1::VdeShellV1,
};
use wayland_client::{Connection, Dispatch, QueueHandle, protocol::wl_seat::WlSeat};
use wayland_protocols::wp::{
    keyboard_shortcuts_inhibit::zv1::client::zwp_keyboard_shortcuts_inhibit_manager_v1::ZwpKeyboardShortcutsInhibitManagerV1,
    text_input::zv3::client::{
        zwp_text_input_manager_v3::ZwpTextInputManagerV3,
        zwp_text_input_v3::{ContentHint, ContentPurpose},
    },
};

use super::{
    Desk, Heard, LEFT, Pointed, Program, Typed,
    locking::lock_with,
    parts::{PART, overlay},
    touching::Touched,
    watcher::watching,
    writing::keymap_of,
};
use crate::shell::toplevels::identifier_of;

const KEYBOARD: u32 = 1;
const POINTER: u32 = 2;
const BOTH: u32 = KEYBOARD | POINTER;
const TOUCH: u32 = 4;
const FIRST: i32 = 1 << 16;
const A: u32 = 30;
const SHIFT: u32 = 42;
const SMALL_A: u32 = 0x61;
const LARGE_A: u32 = 0x41;

#[derive(Debug, PartialEq)]
pub enum Told {
    Screen(String, [i32; 4]),
    Keymap { size: u32 },
    Done,
    Ended,
}

struct Helper {
    program: Program,
    raw: VdeRemoteV1,
}

impl Dispatch<VdeRemoteV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &VdeRemoteV1,
        event: vde_remote_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        heard.from_remote.push(match event {
            vde_remote_v1::Event::Screen {
                name,
                x,
                y,
                width,
                height,
                ..
            } => Told::Screen(name, [x, y, width, height]),
            vde_remote_v1::Event::Keymap { size, .. } => Told::Keymap { size },
            vde_remote_v1::Event::Done => Told::Done,
            vde_remote_v1::Event::Ended => Told::Ended,
            _ => return,
        });
    }
}

impl Helper {
    fn allowed(desk: &mut Desk, devices: u32) -> Self {
        let mut program = desk.let_in(PART);

        let raw = program
            .global::<VdeShellV1>()
            .get_remote(devices, &program.handle, ());

        desk.talk(&mut program);
        Self { program, raw }
    }

    fn does(&mut self, desk: &mut Desk, asks: impl FnOnce(&VdeRemoteV1)) {
        asks(&self.raw);
        desk.talk(&mut self.program);
    }

    fn holds_the_button_and_a_key(&mut self, desk: &mut Desk) {
        self.does(desk, |remote| {
            remote.point(10.0, 10.0);
            remote.button(LEFT.into(), 1);
            remote.key(A, 1);
        });
    }

    fn taps_a_key_and_clicks(&mut self, desk: &mut Desk) {
        self.does(desk, |remote| {
            remote.point(10.0, 10.0);
            remote.key(A, 1);
            remote.key(A, 0);
            remote.button(LEFT.into(), 1);
            remote.button(LEFT.into(), 0);
        });
    }
}

#[derive(Clone, Copy, Debug)]
enum Marked {
    HidesItsKeys,
    Asks,
}

fn asks_a_question(desk: &mut Desk, marked: Marked) -> Program {
    let mut consent = desk.let_in(PART);

    consent.seat();

    let part = consent.part(overlay);
    let surface: &VdeShellSurfaceV1 = &part.raw;

    match marked {
        Marked::HidesItsKeys => surface.hides_its_keys(),
        Marked::Asks => consent.asks_on(&part.surface),
    }

    desk.talk(&mut consent);

    let (serial, width, height) = *consent.heard.told_sizes.last().unwrap();

    consent.show_part(&part, serial, (width as i32, height as i32));
    desk.talk(&mut consent);
    consent
}

struct Seen {
    program: Program,
    at: Point,
}

impl Seen {
    fn window(desk: &mut Desk) -> Self {
        let mut program = desk.enter();

        program.seat();
        program.opened(desk, 100, 80);
        desk.shell.time_is(Duration::from_secs(10));

        let at = desk.areas()[0].origin;
        let mut seen = Self { program, at };

        seen.forget(desk);
        seen
    }

    fn forget(&mut self, desk: &mut Desk) {
        desk.talk(&mut self.program);
        self.program.heard.typed.clear();
        self.program.heard.pointed.clear();
        self.program.heard.glided.clear();
    }

    fn keys(&mut self, desk: &mut Desk) -> Vec<(u32, bool)> {
        desk.talk(&mut self.program);
        std::mem::take(&mut self.program.heard.typed)
            .into_iter()
            .filter_map(|typed| match typed {
                Typed::Key { code, is_pressed } => Some((code, is_pressed)),
                _ => None,
            })
            .collect()
    }

    fn buttons(&mut self, desk: &mut Desk) -> Vec<(u32, bool)> {
        desk.talk(&mut self.program);
        std::mem::take(&mut self.program.heard.pointed)
            .into_iter()
            .filter_map(|pointed| match pointed {
                Pointed::Button { code, is_pressed } => Some((code, is_pressed)),
                _ => None,
            })
            .collect()
    }

    fn nothing_reaches_it(&mut self, desk: &mut Desk, helper: &mut Helper) {
        self.forget(desk);

        let stood = desk.shell.pointer().map(|pointer| pointer.at);

        helper.does(desk, |remote| {
            remote.move_by(5.0, 5.0);
            remote.point(50.0, 40.0);
            remote.notches(0, 120);
            remote.scroll(0.0, 10.0);
        });
        helper.taps_a_key_and_clicks(desk);

        assert_eq!(desk.shell.pointer().map(|pointer| pointer.at), stood);
        assert_eq!(self.keys(desk), []);
        assert_eq!(self.program.heard.pointed, []);
    }
}

const LET_GO: [(u32, bool); 2] = [(A, true), (A, false)];
const CLICKED: [(u32, bool); 2] = [(LEFT as u32, true), (LEFT as u32, false)];

#[test]
fn what_is_sent_from_afar_reaches_the_window_under_the_pointer_and_the_keys() {
    let mut desk = Desk::new();

    let mut window = Seen::window(&mut desk);
    let mut helper = Helper::allowed(&mut desk, BOTH);
    let (x, y) = (f64::from(window.at.x), f64::from(window.at.y));

    helper.does(&mut desk, |remote| remote.point(x + 5.0, y + 6.0));
    helper.does(&mut desk, |remote| remote.move_by(2.0, 1.0));
    desk.talk(&mut window.program);

    assert_eq!(
        window.program.heard.pointed,
        [
            Pointed::Enter { x: 5.0, y: 6.0 },
            Pointed::Motion { x: 5.0, y: 6.0 },
            Pointed::Motion { x: 7.0, y: 7.0 },
        ]
    );

    helper.does(&mut desk, |remote| {
        remote.button(LEFT.into(), 1);
        remote.button(LEFT.into(), 0);
        remote.notches(0, 120);
        remote.scroll(0.0, 10.0);
        remote.scroll_ends();
        remote.key(A, 1);
        remote.key(A, 0);
    });

    assert_eq!(window.keys(&mut desk), LET_GO);
    assert!(!window.program.heard.glided.is_empty());
    assert_eq!(window.buttons(&mut desk), CLICKED);
}

#[test]
fn a_symbol_is_typed_with_shift_held_for_it_and_let_go_of_with_it() {
    let mut desk = Desk::new();

    let mut window = Seen::window(&mut desk);
    let mut helper = Helper::allowed(&mut desk, KEYBOARD);

    helper.does(&mut desk, |remote| {
        remote.symbol(SMALL_A, 1);
        remote.symbol(SMALL_A, 0);
        remote.symbol(LARGE_A, 1);
        remote.symbol(LARGE_A, 0);
    });

    assert_eq!(
        window.keys(&mut desk),
        [
            (A, true),
            (A, false),
            (SHIFT, true),
            (A, true),
            (A, false),
            (SHIFT, false),
        ]
    );
}

#[test]
fn a_letter_no_key_types_reaches_a_program_without_a_text_field_by_a_key_lent_to_it() {
    const LENT: u32 = 183;

    let mut desk = Desk::new();

    let mut window = Seen::window(&mut desk);
    let mut helper = Helper::allowed(&mut desk, KEYBOARD);
    let own = keymap_of(&window.program);

    helper.does(&mut desk, |remote| {
        remote.symbol(0x0100_20ac, 1);
        remote.symbol(0x0100_20ac, 0);
    });

    assert_eq!(window.keys(&mut desk), [(LENT, true), (LENT, false)]);
    assert!(keymap_of(&window.program).contains("U20AC"));

    helper.does(&mut desk, |remote| {
        remote.key(A, 1);
        remote.key(A, 0);
    });

    assert_eq!(window.keys(&mut desk), LET_GO);
    assert_eq!(keymap_of(&window.program), own);

    helper.does(&mut desk, |remote| {
        remote.symbol(0x0100_20ac, 1);
    });
    window.forget(&mut desk);
    desk.hear(Input::Key {
        code: A as u16,
        is_pressed: true,
    });

    assert_eq!(window.keys(&mut desk), [(A, true)]);
    assert_eq!(keymap_of(&window.program), own);
}

#[test]
fn a_symbol_that_is_no_letter_or_meets_a_question_is_dropped() {
    let mut desk = Desk::new();

    let mut window = Seen::window(&mut desk);
    let mut helper = Helper::allowed(&mut desk, KEYBOARD);
    let mut pointing = Helper::allowed(&mut desk, POINTER);

    helper.does(&mut desk, |remote| remote.symbol(0xfe50, 1));
    pointing.does(&mut desk, |remote| remote.symbol(0x0100_20ac, 1));

    assert_eq!(window.keys(&mut desk), []);

    let mut consent = asks_a_question(&mut desk, Marked::Asks);

    window.forget(&mut desk);
    consent.heard.typed.clear();
    helper.does(&mut desk, |remote| remote.symbol(0x0100_20ac, 1));
    desk.talk(&mut consent);

    assert_eq!(window.keys(&mut desk), []);
    assert!(
        consent
            .heard
            .typed
            .iter()
            .all(|typed| !matches!(typed, Typed::Key { .. }))
    );
}

#[test]
fn only_the_devices_that_were_allowed_are_worked_and_only_buttons_of_a_pointer() {
    let mut desk = Desk::new();

    let mut window = Seen::window(&mut desk);
    let mut typing = Helper::allowed(&mut desk, KEYBOARD);

    typing.does(&mut desk, |remote| {
        remote.point(10.0, 10.0);
        remote.button(LEFT.into(), 1);
    });

    assert_eq!(window.buttons(&mut desk), []);
    assert_eq!(desk.shell.pointer(), None);

    let mut pointing = Helper::allowed(&mut desk, POINTER);

    pointing.does(&mut desk, |remote| {
        remote.key(A, 1);
        remote.symbol(SMALL_A, 1);
        remote.button(30, 1);
        remote.button(0x14a, 1);
        remote.key(0x1_0000, 1);
    });

    assert_eq!(window.keys(&mut desk), []);
    assert_eq!(window.buttons(&mut desk), []);
}

#[test]
fn nothing_comes_from_afar_while_the_session_is_locked_and_all_it_held_is_let_go_of() {
    let mut desk = Desk::new();

    let mut window = Seen::window(&mut desk);
    let mut helper = Helper::allowed(&mut desk, BOTH);

    helper.holds_the_button_and_a_key(&mut desk);

    assert_eq!(window.keys(&mut desk), [(A, true)]);

    window.forget(&mut desk);
    helper.holds_the_button_and_a_key(&mut desk);

    let mut locker = desk.enter();

    locker.seat();

    let _lock = lock_with(&mut locker, &mut desk);

    assert!(desk.shell.is_locked());
    assert_eq!(window.keys(&mut desk), [(A, false)]);

    helper.holds_the_button_and_a_key(&mut desk);
    helper.taps_a_key_and_clicks(&mut desk);

    assert_eq!(window.keys(&mut desk), []);
    assert_eq!(locker.heard.pointed, []);
    assert!(
        locker
            .heard
            .typed
            .iter()
            .all(|typed| !matches!(typed, Typed::Key { .. }))
    );
}

#[test]
fn nothing_is_typed_or_clicked_into_a_question_of_the_desktop() {
    for marked in [Marked::HidesItsKeys, Marked::Asks] {
        let mut desk = Desk::new();

        let mut window = Seen::window(&mut desk);
        let mut helper = Helper::allowed(&mut desk, BOTH);

        let mut consent = asks_a_question(&mut desk, marked);

        window.forget(&mut desk);
        consent.heard.typed.clear();
        consent.heard.pointed.clear();

        helper.holds_the_button_and_a_key(&mut desk);
        helper.taps_a_key_and_clicks(&mut desk);
        helper.does(&mut desk, |remote| {
            remote.symbol(LARGE_A, 1);
            remote.notches(0, 120);
            remote.point(500.0, 400.0);
        });
        desk.talk(&mut consent);

        assert!(
            consent
                .heard
                .typed
                .iter()
                .all(|typed| !matches!(typed, Typed::Key { .. }))
        );
        assert!(
            consent
                .heard
                .pointed
                .iter()
                .all(|pointed| !matches!(pointed, Pointed::Button { .. }))
        );
        assert_eq!(window.keys(&mut desk), []);
    }
}

#[test]
fn keys_held_from_afar_are_let_go_of_as_a_question_appears() {
    for marked in [Marked::HidesItsKeys, Marked::Asks] {
        let mut desk = Desk::new();

        let mut window = Seen::window(&mut desk);
        let mut helper = Helper::allowed(&mut desk, BOTH);

        helper.holds_the_button_and_a_key(&mut desk);
        window.forget(&mut desk);

        let consent = asks_a_question(&mut desk, marked);

        assert_eq!(window.keys(&mut desk), [(A, false)]);
        assert!(
            consent
                .heard
                .typed
                .iter()
                .all(|typed| !matches!(typed, Typed::Key { .. }))
        );
    }
}

#[test]
fn no_key_is_typed_from_afar_where_a_password_is_typed() {
    let mut desk = Desk::new();

    let mut window = Seen::window(&mut desk);
    let mut helper = Helper::allowed(&mut desk, BOTH);

    helper.does(&mut desk, |remote| remote.key(A, 1));

    let field = window
        .program
        .global::<ZwpTextInputManagerV3>()
        .get_text_input(&window.program.global(), &window.program.handle, ());

    desk.talk(&mut window.program);
    field.enable();
    field.set_content_type(ContentHint::None, ContentPurpose::Password);
    field.commit();

    assert_eq!(window.keys(&mut desk), LET_GO);

    helper.does(&mut desk, |remote| {
        remote.key(A, 1);
        remote.key(A, 0);
        remote.symbol(SMALL_A, 1);
        remote.symbol(SMALL_A, 0);
    });

    assert_eq!(window.keys(&mut desk), []);

    field.disable();
    field.commit();
    desk.talk(&mut window.program);
    helper.does(&mut desk, |remote| {
        remote.key(A, 1);
        remote.key(A, 0);
    });

    assert_eq!(window.keys(&mut desk), LET_GO);
}

#[test]
fn the_person_who_moves_or_types_wins_over_what_comes_from_afar() {
    let mut desk = Desk::new();

    let mut window = Seen::window(&mut desk);
    let mut helper = Helper::allowed(&mut desk, BOTH);
    let start = desk.shell.now;

    helper.holds_the_button_and_a_key(&mut desk);
    window.forget(&mut desk);
    desk.hear(Input::moved(1.0, 0.0));

    assert_eq!(window.keys(&mut desk), [(A, false)]);

    desk.shell.time_is(start + Duration::from_millis(300));
    window.nothing_reaches_it(&mut desk, &mut helper);

    desk.shell.time_is(start + Duration::from_millis(900));
    desk.hear(Input::Key {
        code: SHIFT as u16,
        is_pressed: true,
    });
    desk.shell.time_is(start + Duration::from_secs(5));
    window.nothing_reaches_it(&mut desk, &mut helper);

    desk.hear(Input::Key {
        code: SHIFT as u16,
        is_pressed: false,
    });
    desk.shell.time_is(start + Duration::from_secs(10));
    window.forget(&mut desk);
    helper.taps_a_key_and_clicks(&mut desk);

    assert_eq!(window.keys(&mut desk), LET_GO);
}

#[test]
fn nothing_comes_from_afar_while_another_console_is_shown_or_the_screens_rest() {
    let mut desk = Desk::new();

    let mut window = Seen::window(&mut desk);
    let mut helper = Helper::allowed(&mut desk, BOTH);

    helper.holds_the_button_and_a_key(&mut desk);
    window.forget(&mut desk);
    desk.shell.rest_the_screens();

    assert_eq!(window.keys(&mut desk), [(A, false)]);

    window.nothing_reaches_it(&mut desk, &mut helper);

    assert!(desk.shell.is_at_rest());

    desk.shell.wake_the_screens();
    window.forget(&mut desk);
    helper.holds_the_button_and_a_key(&mut desk);
    window.forget(&mut desk);
    desk.shell.sleep();

    assert_eq!(window.keys(&mut desk), [(A, false)]);

    window.nothing_reaches_it(&mut desk, &mut helper);
}

#[test]
fn keys_held_from_afar_are_let_go_of_when_it_ends_however_it_ends() {
    let mut desk = Desk::new();

    let mut window = Seen::window(&mut desk);
    let mut gone = Helper::allowed(&mut desk, BOTH);

    gone.holds_the_button_and_a_key(&mut desk);
    window.forget(&mut desk);
    gone.does(&mut desk, VdeRemoteV1::destroy);

    assert_eq!(window.keys(&mut desk), [(A, false)]);
    assert_eq!(desk.shell.remotes(), 0);

    let mut died = Helper::allowed(&mut desk, BOTH);

    died.holds_the_button_and_a_key(&mut desk);
    window.forget(&mut desk);
    drop(died);
    desk.display.dispatch_clients(&mut desk.shell).unwrap();

    assert_eq!(window.keys(&mut desk), [(A, false)]);

    let mut let_go = Helper::allowed(&mut desk, BOTH);

    let_go.holds_the_button_and_a_key(&mut desk);
    window.forget(&mut desk);
    let_go.does(&mut desk, VdeRemoteV1::let_go);

    assert_eq!(window.keys(&mut desk), [(A, false)]);
    assert_eq!(desk.shell.remotes(), 1);
}

#[test]
fn what_the_person_ends_is_over_and_the_panel_was_told_of_it_all_along() {
    let mut desk = Desk::new();

    let mut window = Seen::window(&mut desk);
    let mut panel = watching(&mut desk);
    let mut helper = Helper::allowed(&mut desk, BOTH);

    assert!(helper.program.heard.from_remote.contains(&Told::Done));

    helper.holds_the_button_and_a_key(&mut desk);
    window.forget(&mut desk);
    desk.talk(&mut panel);

    assert_eq!(panel.heard.told_remotes, [1]);

    panel.global::<VdeShellV1>().end_remotes();
    desk.talk(&mut panel);
    desk.talk(&mut helper.program);

    assert_eq!(panel.heard.told_remotes, [1, 0]);
    assert_eq!(helper.program.heard.from_remote.last(), Some(&Told::Ended));
    assert_eq!(window.keys(&mut desk), [(A, false)]);

    window.nothing_reaches_it(&mut desk, &mut helper);
}

#[test]
fn a_panel_is_not_covered_by_what_fills_the_screen_while_the_computer_is_worked_from_afar() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    program.seat();

    let pane = program.opened(&mut desk, 100, 80);

    pane.toplevel.set_fullscreen(None);
    desk.talk(&mut program);
    program.show(&pane, 1000, 800);
    desk.talk(&mut program);

    assert!(desk.shell.are_panels_covered_on("DP-1"));

    let mut helper = Helper::allowed(&mut desk, POINTER);

    assert!(!desk.shell.are_panels_covered_on("DP-1"));

    helper.does(&mut desk, VdeRemoteV1::destroy);

    assert!(desk.shell.are_panels_covered_on("DP-1"));
}

#[test]
fn a_place_in_the_picture_of_a_window_is_found_in_the_window_whatever_its_size() {
    let mut desk = Desk::new();

    let mut window = Seen::window(&mut desk);
    let mut helper = Helper::allowed(&mut desk, POINTER);
    let identifier = identifier_of(desk.shell.desktop.focused().unwrap().id);

    helper.does(&mut desk, |remote| {
        remote.point_at_window(identifier, 100.0, 40.0, 200, 160);
        remote.point_at_window("nobody".to_owned(), 1.0, 1.0, 200, 160);
    });
    desk.talk(&mut window.program);

    assert_eq!(
        window.program.heard.pointed,
        [
            Pointed::Enter { x: 50.0, y: 20.0 },
            Pointed::Motion { x: 50.0, y: 20.0 },
        ]
    );
}

#[test]
fn the_screens_and_the_layout_are_told_and_told_anew() {
    let mut desk = Desk::new();

    let mut helper = Helper::allowed(&mut desk, BOTH);

    let told = std::mem::take(&mut helper.program.heard.from_remote);

    assert!(matches!(
        told.as_slice(),
        [Told::Screen(name, [0, 0, 1000, 800]), Told::Keymap { size }, Told::Done]
            if name == "DP-1" && *size > 100
    ));

    desk.shell
        .show_on(vec![super::screen("DP-1", 2.0), super::screen("DP-2", 1.0)]);
    desk.talk(&mut helper.program);

    let screens = helper
        .program
        .heard
        .from_remote
        .iter()
        .filter(|told| matches!(told, Told::Screen(..)))
        .count();

    assert_eq!(screens, 2);
}

#[test]
fn no_more_than_a_few_programs_work_the_computer_at_once_and_each_holds_only_so_many_keys() {
    let mut desk = Desk::new();

    let mut window = Seen::window(&mut desk);
    let mut helpers: Vec<Helper> = (0..9).map(|_| Helper::allowed(&mut desk, BOTH)).collect();

    assert_eq!(desk.shell.remotes(), 8);
    assert_eq!(
        helpers[8].program.heard.from_remote.last(),
        Some(&Told::Ended)
    );

    helpers[0].does(&mut desk, |remote| {
        for code in 1..=100 {
            remote.key(code, 1);
        }
    });

    assert_eq!(window.keys(&mut desk).len(), 32);
}

#[test]
fn a_whole_batch_from_afar_is_done_in_no_time_a_frame_would_notice() {
    const BATCHES: u32 = 50;
    const AT_MOST_IN_A_BATCH: u32 = 64;

    let mut desk = Desk::new();

    let mut window = Seen::window(&mut desk);
    let mut helper = Helper::allowed(&mut desk, BOTH);

    let began = Instant::now();

    for batch in 0..BATCHES {
        helper.does(&mut desk, |remote| {
            for step in 0..AT_MOST_IN_A_BATCH {
                let by = if (batch + step) % 2 == 0 { 1.0 } else { -1.0 };

                remote.move_by(by, by);
            }
        });
        window.forget(&mut desk);
    }

    let each = began.elapsed() / BATCHES;

    println!("a batch of {AT_MOST_IN_A_BATCH} moves from afar took {each:?}");

    assert!(each < Duration::from_millis(50), "{each:?}");
}

fn touched_window(desk: &mut Desk) -> (Seen, Helper) {
    let mut window = Seen::window(desk);

    let helper = Helper::allowed(desk, TOUCH);
    let _touch = window
        .program
        .global::<WlSeat>()
        .get_touch(&window.program.handle, ());

    window.forget(desk);
    (window, helper)
}

fn fingers(desk: &mut Desk, window: &mut Seen) -> Vec<Touched> {
    desk.talk(&mut window.program);
    std::mem::take(&mut window.program.heard.touched)
}

#[test]
fn fingers_from_afar_land_slide_and_leave_and_the_seat_can_be_touched_meanwhile() {
    let mut desk = Desk::new();

    let (mut window, mut helper) = touched_window(&mut desk);
    let (x, y) = (f64::from(window.at.x), f64::from(window.at.y));

    helper.does(&mut desk, |remote| {
        remote.touch(0, 1, x + 5.0, y + 6.0);
        remote.touch(7, 1, x + 20.0, y + 30.0);
        remote.touches_told();
        remote.touch(0, 0, x + 8.0, y + 9.0);
        remote.touch(3, 0, x + 8.0, y + 9.0);
        remote.touch(7, 1, x + 1.0, y + 1.0);
        remote.lift(0);
        remote.lift(7);
        remote.lift(7);
        remote.touches_told();
    });

    assert_eq!(
        fingers(&mut desk, &mut window),
        [
            Touched::Down {
                finger: FIRST,
                x: 5.0,
                y: 6.0
            },
            Touched::Down {
                finger: FIRST + 1,
                x: 20.0,
                y: 30.0
            },
            Touched::Frame,
            Touched::Motion {
                finger: FIRST,
                x: 8.0,
                y: 9.0
            },
            Touched::Up { finger: FIRST },
            Touched::Up { finger: FIRST + 1 },
            Touched::Frame,
        ]
    );
    assert_eq!(window.program.heard.pointed, []);
}

#[test]
fn a_finger_in_the_picture_of_a_window_is_found_in_the_window() {
    let mut desk = Desk::new();

    let (mut window, mut helper) = touched_window(&mut desk);
    let identifier = identifier_of(desk.shell.desktop.focused().unwrap().id);

    helper.does(&mut desk, |remote| {
        remote.touch_window(2, 1, identifier, 25.0, 20.0, 50, 40);
        remote.touches_told();
    });

    assert_eq!(
        fingers(&mut desk, &mut window),
        [
            Touched::Down {
                finger: FIRST,
                x: 50.0,
                y: 40.0
            },
            Touched::Frame,
        ]
    );
}

#[test]
fn a_finger_from_afar_is_the_pointer_to_a_program_that_knows_no_fingers() {
    let mut desk = Desk::new();

    let mut window = Seen::window(&mut desk);
    let mut helper = Helper::allowed(&mut desk, TOUCH);
    let (x, y) = (f64::from(window.at.x), f64::from(window.at.y));

    window.forget(&mut desk);
    helper.does(&mut desk, |remote| {
        remote.touch(0, 1, x + 5.0, y + 6.0);
        remote.touches_told();
    });
    helper.does(&mut desk, |remote| {
        remote.touch(0, 0, x + 7.0, y + 6.0);
        remote.lift(0);
        remote.touches_told();
    });

    desk.talk(&mut window.program);

    let pointed: Vec<Pointed> = window
        .program
        .heard
        .pointed
        .drain(..)
        .filter(|pointed| matches!(pointed, Pointed::Motion { .. } | Pointed::Button { .. }))
        .collect();
    let button = |is_pressed| Pointed::Button {
        code: LEFT.into(),
        is_pressed,
    };

    assert_eq!(
        pointed,
        [
            Pointed::Motion { x: 5.0, y: 6.0 },
            button(true),
            Pointed::Motion { x: 7.0, y: 6.0 },
            button(false),
        ]
    );
}

#[test]
fn only_who_may_touch_touches_and_not_where_nothing_reaches_from_afar() {
    let mut desk = Desk::new();

    let (mut window, mut helper) = touched_window(&mut desk);
    let mut pointing = Helper::allowed(&mut desk, BOTH);
    let lands = |remote: &VdeRemoteV1| {
        remote.touch(0, 1, 5.0, 5.0);
        remote.touches_told();
    };

    pointing.does(&mut desk, lands);

    assert_eq!(fingers(&mut desk, &mut window), []);

    desk.shell.rest_the_screens();
    helper.does(&mut desk, lands);

    assert_eq!(fingers(&mut desk, &mut window), []);
}

#[test]
fn a_finger_from_afar_is_taken_back_and_not_lifted_when_the_person_or_a_question_comes() {
    for is_asked in [false, true] {
        let mut desk = Desk::new();

        let (mut window, mut helper) = touched_window(&mut desk);
        let (x, y) = (f64::from(window.at.x), f64::from(window.at.y));

        helper.does(&mut desk, |remote| {
            remote.touch(0, 1, x + 5.0, y + 5.0);
            remote.touches_told();
        });
        fingers(&mut desk, &mut window);

        let _consent = is_asked.then(|| asks_a_question(&mut desk, Marked::Asks));

        if !is_asked {
            desk.hear(Input::moved(1.0, 0.0));
        }

        assert_eq!(fingers(&mut desk, &mut window), [Touched::Cancel]);

        helper.does(&mut desk, |remote| {
            remote.touch(0, 0, x + 9.0, y + 5.0);
            remote.lift(0);
            remote.touches_told();
        });

        assert_eq!(fingers(&mut desk, &mut window), []);
    }
}

#[test]
fn fingers_of_what_is_gone_are_taken_back() {
    let mut desk = Desk::new();

    let (mut window, mut helper) = touched_window(&mut desk);
    let (x, y) = (f64::from(window.at.x), f64::from(window.at.y));

    helper.does(&mut desk, |remote| {
        remote.touch(0, 1, x + 5.0, y + 5.0);
        remote.touches_told();
    });
    fingers(&mut desk, &mut window);
    helper.does(&mut desk, VdeRemoteV1::destroy);

    assert_eq!(fingers(&mut desk, &mut window), [Touched::Cancel]);
}

const CTRL: u32 = 29;
const ALT: u32 = 56;
const SUPER: u32 = 125;
const TAB: u32 = 15;
const RIGHT: u32 = 106;
const ESCAPE: u32 = 1;

fn heeds_shortcuts(desk: &mut Desk) {
    let chord = |held, key| Chord::new(held, key);
    let chords = Chords {
        struck: vec![
            (
                chord(Modifiers::CONTROL | Modifiers::SUPER, Key::Right),
                Command::StepTheDesk {
                    is_backwards: false,
                    takes_the_window: false,
                },
            ),
            (chord(Modifiers::SUPER, Key::Tab), Command::ShowAllWindows),
            (
                chord(Modifiers::ALT, Key::Tab),
                Command::SwitchWindows {
                    is_backwards: false,
                },
            ),
        ],
        numbered: Vec::new(),
        super_alone: Some(Command::ShowAllWindows),
    };
    let mut shortcuts = Shortcuts::default();

    shortcuts.bound(chords, &Keys::of(Some("us"), "", &[]));
    desk.shell.is_commanded_from_afar_by(&shortcuts);
}

fn strikes(helper: &mut Helper, desk: &mut Desk, codes: &[u32]) {
    helper.does(desk, |remote| {
        for code in codes {
            remote.key(*code, 1);
        }

        for code in codes.iter().rev() {
            remote.key(*code, 0);
        }
    });
}

#[test]
fn a_shortcut_of_the_desktop_struck_from_afar_is_done_and_not_typed() {
    let mut desk = Desk::new();

    desk.shell.has_desks(3, false);

    let mut window = Seen::window(&mut desk);
    let mut before = Helper::allowed(&mut desk, BOTH);

    heeds_shortcuts(&mut desk);

    let mut after = Helper::allowed(&mut desk, BOTH);

    strikes(&mut before, &mut desk, &[SUPER, TAB]);

    assert!(desk.shell.is_seen_from_above());
    assert!(!window.keys(&mut desk).contains(&(TAB, true)));

    strikes(&mut after, &mut desk, &[SUPER, TAB]);

    assert!(!desk.shell.is_seen_from_above());

    strikes(&mut after, &mut desk, &[CTRL, SUPER, RIGHT]);

    assert_eq!(desk.areas().len(), 0);
    assert!(!window.keys(&mut desk).contains(&(RIGHT, true)));
    assert!(!desk.shell.is_seen_from_above());
}

#[test]
fn super_alone_from_afar_counts_only_where_nothing_was_done_meanwhile() {
    let mut desk = Desk::new();

    let mut helper = Helper::allowed(&mut desk, BOTH);

    desk.shell.time_is(Duration::from_secs(10));
    heeds_shortcuts(&mut desk);
    helper.does(&mut desk, |remote| {
        remote.key(SUPER, 1);
        remote.scroll(0.0, 10.0);
        remote.key(SUPER, 0);
        remote.key(SUPER, 1);
        remote.button(LEFT.into(), 1);
        remote.button(LEFT.into(), 0);
        remote.key(SUPER, 0);
    });

    assert!(!desk.shell.is_seen_from_above());

    strikes(&mut helper, &mut desk, &[SUPER]);

    assert!(desk.shell.is_seen_from_above());
}

#[test]
fn windows_are_switched_from_afar_while_the_modifier_is_held() {
    let mut desk = Desk::new();

    let _first = Seen::window(&mut desk);
    let _second = Seen::window(&mut desk);
    let before = desk.shell.desktop.focused().unwrap().id;
    let mut helper = Helper::allowed(&mut desk, BOTH);

    heeds_shortcuts(&mut desk);
    helper.does(&mut desk, |remote| {
        remote.key(ALT, 1);
        remote.key(TAB, 1);
        remote.key(TAB, 0);
    });

    assert!(desk.shell.is_switching());

    helper.does(&mut desk, |remote| remote.key(ALT, 0));

    assert!(!desk.shell.is_switching());
    assert_ne!(desk.shell.desktop.focused().unwrap().id, before);
}

#[test]
fn a_switch_begun_from_afar_is_given_up_however_the_remote_lets_go() {
    let ends: [fn(&mut Helper, &mut Desk); 4] = [
        |helper, desk| helper.does(desk, VdeRemoteV1::let_go),
        |helper, desk| helper.does(desk, VdeRemoteV1::destroy),
        |_, desk| desk.hear(Input::moved(1.0, 0.0)),
        |_, desk| desk.shell.end_the_remotes(),
    ];

    for end in ends {
        let mut desk = Desk::new();

        let _first = Seen::window(&mut desk);
        let _second = Seen::window(&mut desk);
        let before = desk.shell.desktop.focused().unwrap().id;
        let mut helper = Helper::allowed(&mut desk, BOTH);

        heeds_shortcuts(&mut desk);
        helper.does(&mut desk, |remote| {
            remote.key(ALT, 1);
            remote.key(TAB, 1);
        });

        assert!(desk.shell.is_switching());

        end(&mut helper, &mut desk);

        assert!(!desk.shell.is_switching());
        assert_eq!(desk.shell.desktop.focused().unwrap().id, before);
        assert!(desk.shell.seat.keys().held().is_empty());
    }
}

#[test]
fn no_shortcut_is_done_from_afar_at_the_lock_in_a_question_or_to_end_what_works_it() {
    let mut desk = Desk::new();

    desk.shell.has_desks(3, false);

    let _window = Seen::window(&mut desk);
    let mut helper = Helper::allowed(&mut desk, BOTH);

    heeds_shortcuts(&mut desk);
    strikes(&mut helper, &mut desk, &[SUPER, ESCAPE]);

    assert_eq!(desk.shell.remotes(), 1);

    let question = asks_a_question(&mut desk, Marked::Asks);
    let shown = desk.areas().len();

    strikes(&mut helper, &mut desk, &[SUPER, TAB]);
    strikes(&mut helper, &mut desk, &[CTRL, SUPER, RIGHT]);

    assert!(!desk.shell.is_seen_from_above());
    assert_eq!(desk.areas().len(), shown);

    drop(question);
    desk.display.dispatch_clients(&mut desk.shell).unwrap();

    let mut locker = desk.let_in(PART);

    let _lock = lock_with(&mut locker, &mut desk);

    assert!(desk.shell.is_locked());

    strikes(&mut helper, &mut desk, &[SUPER, TAB]);

    assert!(!desk.shell.is_seen_from_above());
}

#[test]
fn a_program_that_takes_all_keys_is_given_the_shortcuts_from_afar_as_well() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    program.seat();

    let pane = program.opened(&mut desk, 200, 100);
    let manager: ZwpKeyboardShortcutsInhibitManagerV1 = program.global();

    manager.inhibit_shortcuts(&pane.surface, &program.global(), &program.handle, ());
    desk.talk(&mut program);
    desk.shell.time_is(Duration::from_secs(10));

    let mut helper = Helper::allowed(&mut desk, BOTH);

    heeds_shortcuts(&mut desk);
    strikes(&mut helper, &mut desk, &[SUPER, TAB]);
    desk.talk(&mut program);

    assert!(!desk.shell.is_seen_from_above());
    assert!(program.heard.typed.contains(&Typed::Key {
        code: TAB,
        is_pressed: true,
    }));
}
