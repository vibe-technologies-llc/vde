use std::{mem, time::Duration};

use vde_input::{Input, Touch};
use vde_protocol::client::{
    vde_elsewhere_v1::{self, VdeElsewhereV1},
    vde_shell_surface_v1::VdeShellSurfaceV1,
    vde_shell_v1::VdeShellV1,
};
use wayland_client::{Connection, Dispatch, QueueHandle};
use wayland_protocols::wp::text_input::zv3::client::{
    zwp_text_input_manager_v3::ZwpTextInputManagerV3,
    zwp_text_input_v3::{ContentHint, ContentPurpose},
};

use super::{
    Desk, Heard, LEFT, Pointed, Program, Typed,
    locking::lock_with,
    parts::{PART, overlay},
    screen,
    watcher::watching,
};

const BOTH: u32 = 3;
const A: u16 = 30;
const SHIFT: u16 = 42;
const SHIFTED: u32 = 1;
const RIGHT_EDGE: i32 = 1;
const TOP_EDGE: i32 = 2;

#[derive(Debug, PartialEq)]
pub enum Told {
    Screen([i32; 4]),
    Keymap,
    Done(u32),
    Activated(u32, u32, (f64, f64)),
    Deactivated(u32, (f64, f64)),
    Motion(f64, f64),
    Button(u32, bool),
    Scroll(f64, f64),
    Notches(i32, i32),
    ScrollEnds,
    Key(u32, bool),
    Modifiers(u32),
    Frame,
}

struct Taker {
    program: Program,
    raw: VdeElsewhereV1,
}

impl Dispatch<VdeElsewhereV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &VdeElsewhereV1,
        event: vde_elsewhere_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        heard.from_elsewhere.push(match event {
            vde_elsewhere_v1::Event::Screen {
                x,
                y,
                width,
                height,
            } => Told::Screen([x, y, width, height]),
            vde_elsewhere_v1::Event::Keymap { .. } => Told::Keymap,
            vde_elsewhere_v1::Event::Done { zone_set } => Told::Done(zone_set),
            vde_elsewhere_v1::Event::Activated {
                activation,
                barrier,
                x,
                y,
            } => Told::Activated(activation, barrier, (x, y)),

            vde_elsewhere_v1::Event::Deactivated { activation, x, y } => {
                Told::Deactivated(activation, (x, y))
            }

            vde_elsewhere_v1::Event::Motion { dx, dy } => Told::Motion(dx, dy),

            vde_elsewhere_v1::Event::Button { button, is_pressed } => {
                Told::Button(button, is_pressed != 0)
            }

            vde_elsewhere_v1::Event::Scroll { dx, dy } => Told::Scroll(dx, dy),
            vde_elsewhere_v1::Event::Notches { x, y } => Told::Notches(x, y),
            vde_elsewhere_v1::Event::ScrollEnds => Told::ScrollEnds,
            vde_elsewhere_v1::Event::Key { code, is_pressed } => Told::Key(code, is_pressed != 0),
            vde_elsewhere_v1::Event::Modifiers { pressed, .. } => Told::Modifiers(pressed),
            vde_elsewhere_v1::Event::Frame { .. } => Told::Frame,
            _ => return,
        });
    }
}

impl Taker {
    fn allowed(desk: &mut Desk, devices: u32) -> Self {
        let mut program = desk.let_in(PART);

        let raw = program
            .global::<VdeShellV1>()
            .get_elsewhere(devices, &program.handle, ());

        desk.talk(&mut program);
        Self { program, raw }
    }

    fn waiting(desk: &mut Desk) -> Self {
        let mut taker = Self::allowed(desk, BOTH);

        let zone_set = taker.zone_set();

        taker.does(desk, |raw| {
            raw.barrier(RIGHT_EDGE as u32, 1000, 0, 1000, 799);
            raw.barrier(TOP_EDGE as u32, 100, 0, 199, 0);
            raw.barriers_are_set(zone_set);
            raw.enable();
        });
        taker.hears();
        taker
    }

    fn does(&mut self, desk: &mut Desk, asks: impl FnOnce(&VdeElsewhereV1)) {
        asks(&self.raw);
        desk.talk(&mut self.program);
    }

    fn zone_set(&self) -> u32 {
        self.program
            .heard
            .from_elsewhere
            .iter()
            .rev()
            .find_map(|told| match told {
                Told::Done(zone_set) => Some(*zone_set),
                _ => None,
            })
            .unwrap()
    }

    fn hears(&mut self) -> Vec<Told> {
        mem::take(&mut self.program.heard.from_elsewhere)
    }

    fn hears_without_frames(&mut self, desk: &mut Desk) -> Vec<Told> {
        desk.talk(&mut self.program);
        self.hears()
            .into_iter()
            .filter(|told| *told != Told::Frame)
            .collect()
    }
}

struct Window {
    program: Program,
}

impl Window {
    fn opened(desk: &mut Desk) -> Self {
        let mut program = desk.enter();

        program.seat();
        program.opened(desk, 100, 80);
        desk.shell.time_is(Duration::from_secs(10));
        desk.point_at(500, 400);

        let mut window = Self { program };

        window.forget(desk);
        window
    }

    fn forget(&mut self, desk: &mut Desk) {
        desk.talk(&mut self.program);
        self.program.heard.typed.clear();
        self.program.heard.pointed.clear();
    }

    fn keys(&mut self, desk: &mut Desk) -> Vec<(u32, bool)> {
        desk.talk(&mut self.program);
        mem::take(&mut self.program.heard.typed)
            .into_iter()
            .filter_map(|typed| match typed {
                Typed::Key { code, is_pressed } => Some((code, is_pressed)),
                _ => None,
            })
            .collect()
    }

    fn hears_nothing_of_the_input(&mut self, desk: &mut Desk) -> bool {
        desk.talk(&mut self.program);

        let has_no_keys = !self
            .program
            .heard
            .typed
            .iter()
            .any(|typed| matches!(typed, Typed::Key { .. } | Typed::Enter));
        let has_no_pointer = !self.program.heard.pointed.iter().any(|pointed| {
            matches!(
                pointed,
                Pointed::Enter { .. } | Pointed::Motion { .. } | Pointed::Button { .. }
            )
        });

        self.program.heard.typed.clear();
        self.program.heard.pointed.clear();
        has_no_keys && has_no_pointer
    }
}

fn key(desk: &mut Desk, code: u16, is_pressed: bool) {
    desk.hear(Input::Key { code, is_pressed });
}

fn button(desk: &mut Desk, is_pressed: bool) {
    desk.hear(Input::Button {
        code: LEFT,
        is_pressed,
    });
}

fn push_right(desk: &mut Desk) {
    desk.hear(Input::moved(600.0, 0.0));
}

fn taken(desk: &mut Desk) -> (Window, Taker) {
    let window = Window::opened(desk);
    let mut taker = Taker::waiting(desk);

    push_right(desk);

    assert!(desk.shell.is_sent_elsewhere());

    desk.talk(&mut taker.program);
    taker.hears();
    (window, taker)
}

fn asks_a_question(desk: &mut Desk, hides_its_keys: bool) {
    let mut consent = desk.let_in(PART);

    consent.seat();

    let part = consent.part(overlay);
    let surface: &VdeShellSurfaceV1 = &part.raw;

    if hides_its_keys {
        surface.hides_its_keys();
    } else {
        consent.asks_on(&part.surface);
    }

    desk.talk(&mut consent);

    let (serial, width, height) = *consent.heard.told_sizes.last().unwrap();

    consent.show_part(&part, serial, (width as i32, height as i32));
    desk.talk(&mut consent);
    mem::forget(consent);
}

#[test]
fn a_program_that_may_take_the_input_hears_of_the_screens_and_the_layout() {
    let mut desk = Desk::new();

    let mut taker = Taker::allowed(&mut desk, BOTH);

    assert_eq!(
        taker.hears(),
        [Told::Screen([0, 0, 1000, 800]), Told::Keymap, Told::Done(1)]
    );
}

#[test]
fn a_pointer_pushed_past_a_barrier_takes_keys_and_pointer_away_from_this_computer() {
    let mut desk = Desk::new();

    let mut window = Window::opened(&mut desk);
    let mut taker = Taker::waiting(&mut desk);

    desk.hear(Input::moved(600.0, 10.0));

    assert_eq!(
        taker.hears_without_frames(&mut desk),
        [Told::Activated(1, 1, (1100.0, 410.0)), Told::Modifiers(0)]
    );
    assert!(desk.shell.is_sent_elsewhere());
    assert_eq!(
        desk.shell.pointer().map(|pointer| pointer.look),
        Some(crate::shell::seat::Look::Nothing)
    );

    window.forget(&mut desk);
    desk.hear(Input::moved(5.0, -3.0));
    button(&mut desk, true);
    button(&mut desk, false);
    desk.hear(Input::Scrolled {
        right: 0,
        down: 120,
        is_inverted: false,
    });
    desk.hear(Input::Glided {
        right: 0.0,
        down: 4.0,
        by: vde_input::Drives::Fingers,
        is_inverted: false,
    });
    desk.hear(Input::GlideEnds(vde_input::Drives::Fingers));
    key(&mut desk, SHIFT, true);
    key(&mut desk, A, true);
    key(&mut desk, A, false);
    key(&mut desk, SHIFT, false);

    assert_eq!(
        taker.hears_without_frames(&mut desk),
        [
            Told::Motion(5.0, -3.0),
            Told::Button(LEFT.into(), true),
            Told::Button(LEFT.into(), false),
            Told::Notches(0, 120),
            Told::Scroll(0.0, 4.0),
            Told::ScrollEnds,
            Told::Key(SHIFT.into(), true),
            Told::Modifiers(SHIFTED),
            Told::Key(A.into(), true),
            Told::Key(A.into(), false),
            Told::Key(SHIFT.into(), false),
            Told::Modifiers(0),
        ]
    );
    assert!(window.hears_nothing_of_the_input(&mut desk));
}

#[test]
fn a_finger_on_a_screen_of_this_computer_still_works_while_the_input_is_elsewhere() {
    let mut desk = Desk::new();

    let (mut window, mut taker) = taken(&mut desk);
    let area = desk.areas()[0];

    window.forget(&mut desk);
    desk.hear(Input::Touch(Touch::Lands {
        finger: 0,
        across: f64::from(area.origin.x + 5) / 1000.0,
        down: f64::from(area.origin.y + 5) / 800.0,
    }));
    desk.hear(Input::Touch(Touch::Lifts { finger: 0 }));
    desk.hear(Input::Touch(Touch::AllTold));
    desk.talk(&mut window.program);

    assert!(window.program.heard.pointed.contains(&Pointed::Button {
        code: LEFT.into(),
        is_pressed: true,
    }));
    assert_eq!(taker.hears_without_frames(&mut desk), []);
    assert!(desk.shell.is_sent_elsewhere());
}

#[test]
fn only_the_devices_that_were_allowed_are_told() {
    let mut desk = Desk::new();

    let mut window = Window::opened(&mut desk);
    let mut taker = Taker::allowed(&mut desk, 2);

    let zone_set = taker.zone_set();

    taker.does(&mut desk, |raw| {
        raw.barrier(1, 1000, 0, 1000, 799);
        raw.barriers_are_set(zone_set);
        raw.enable();
    });
    taker.hears();
    push_right(&mut desk);
    window.forget(&mut desk);
    key(&mut desk, A, true);
    desk.hear(Input::moved(1.0, 0.0));

    assert_eq!(
        taker.hears_without_frames(&mut desk),
        [
            Told::Activated(1, 1, (1100.0, 400.0)),
            Told::Motion(1.0, 0.0)
        ]
    );
    assert_eq!(window.keys(&mut desk), []);
}

#[test]
fn a_barrier_is_passed_only_outward_along_its_length_and_only_once_enabled() {
    let mut desk = Desk::new();

    let _window = Window::opened(&mut desk);
    let mut taker = Taker::allowed(&mut desk, BOTH);

    let zone_set = taker.zone_set();

    taker.does(&mut desk, |raw| {
        raw.barrier(1, 1000, 100, 1000, 199);
        raw.barriers_are_set(zone_set);
    });
    taker.hears();

    desk.point_at(999, 150);
    push_right(&mut desk);

    assert!(!desk.shell.is_sent_elsewhere());

    taker.does(&mut desk, VdeElsewhereV1::enable);
    desk.point_at(999, 300);
    push_right(&mut desk);
    desk.point_at(999, 150);
    desk.hear(Input::moved(0.0, 10.0));
    desk.hear(Input::moved(-10.0, 0.0));

    assert!(!desk.shell.is_sent_elsewhere());

    desk.point_at(990, 150);
    desk.hear(Input::moved(5.0, 0.0));

    assert!(!desk.shell.is_sent_elsewhere());

    desk.point_at(999, 150);
    desk.hear(Input::moved(0.2, 0.0));

    assert!(desk.shell.is_sent_elsewhere());
}

#[test]
fn nothing_a_program_points_with_passes_a_barrier() {
    let mut desk = Desk::new();

    let _window = Window::opened(&mut desk);
    let _taker = Taker::waiting(&mut desk);
    let mut helper = desk.let_in(PART);

    let remote = helper
        .global::<VdeShellV1>()
        .get_remote(BOTH, &helper.handle, ());

    desk.talk(&mut helper);
    desk.shell.time_is(Duration::from_secs(20));
    remote.move_by(5000.0, 0.0);
    remote.point(5000.0, 400.0);
    desk.talk(&mut helper);

    assert!(!desk.shell.is_sent_elsewhere());
}

#[test]
fn a_pointer_that_holds_a_button_passes_no_barrier() {
    let mut desk = Desk::new();

    let _window = Window::opened(&mut desk);
    let _taker = Taker::waiting(&mut desk);

    button(&mut desk, true);
    push_right(&mut desk);

    assert!(!desk.shell.is_sent_elsewhere());

    button(&mut desk, false);
    push_right(&mut desk);

    assert!(desk.shell.is_sent_elsewhere());
}

#[test]
fn keys_held_as_the_barrier_is_passed_are_let_go_of_here_and_are_not_told_there() {
    let mut desk = Desk::new();

    let mut window = Window::opened(&mut desk);
    let mut taker = Taker::waiting(&mut desk);

    key(&mut desk, A, true);

    assert_eq!(window.keys(&mut desk), [(A.into(), true)]);

    push_right(&mut desk);

    assert_eq!(window.keys(&mut desk), [(A.into(), false)]);

    taker.hears_without_frames(&mut desk);
    key(&mut desk, A, false);

    assert_eq!(taker.hears_without_frames(&mut desk), []);
    assert_eq!(window.keys(&mut desk), []);
}

#[test]
fn what_is_held_is_let_go_of_on_both_sides_when_the_person_takes_the_input_back() {
    let mut desk = Desk::new();

    let (mut window, mut taker) = taken(&mut desk);

    key(&mut desk, A, true);
    button(&mut desk, true);
    taker.hears_without_frames(&mut desk);
    window.forget(&mut desk);

    desk.shell.end_the_remotes();

    assert_eq!(
        taker.hears_without_frames(&mut desk),
        [
            Told::Key(A.into(), false),
            Told::Button(LEFT.into(), false),
            Told::Modifiers(0),
            Told::Deactivated(1, (992.0, 400.0)),
        ]
    );
    assert!(!desk.shell.is_sent_elsewhere());
    assert_eq!(
        desk.shell.pointer().map(|pointer| pointer.at),
        Some(vde_core::Point { x: 992, y: 400 })
    );

    desk.talk(&mut window.program);

    assert!(
        window
            .program
            .heard
            .typed
            .iter()
            .any(|typed| matches!(typed, Typed::Enter))
    );

    key(&mut desk, A, false);
    button(&mut desk, false);

    assert_eq!(window.keys(&mut desk), []);
}

#[test]
fn a_session_that_locks_takes_the_input_back_and_nothing_is_taken_while_it_is_locked() {
    let mut desk = Desk::new();

    let (_window, mut taker) = taken(&mut desk);
    let mut locker = desk.enter();

    locker.seat();
    key(&mut desk, A, true);
    taker.hears_without_frames(&mut desk);

    let _lock = lock_with(&mut locker, &mut desk);

    assert!(desk.shell.is_locked());
    assert!(!desk.shell.is_sent_elsewhere());
    assert_eq!(
        taker.hears_without_frames(&mut desk),
        [
            Told::Key(A.into(), false),
            Told::Modifiers(0),
            Told::Deactivated(1, (992.0, 400.0)),
        ]
    );

    push_right(&mut desk);
    key(&mut desk, A, false);

    assert!(!desk.shell.is_sent_elsewhere());
    assert_eq!(taker.hears_without_frames(&mut desk), []);
}

#[test]
fn a_question_of_the_desktop_takes_the_input_back_and_keeps_it() {
    for hides_its_keys in [true, false] {
        let mut desk = Desk::new();

        let (_window, mut taker) = taken(&mut desk);

        asks_a_question(&mut desk, hides_its_keys);

        assert!(!desk.shell.is_sent_elsewhere());
        assert!(
            taker
                .hears_without_frames(&mut desk)
                .contains(&Told::Deactivated(1, (992.0, 400.0)))
        );

        desk.point_at(999, 400);
        push_right(&mut desk);

        assert!(!desk.shell.is_sent_elsewhere());
    }
}

#[test]
fn no_barrier_is_passed_while_a_password_field_has_the_keys() {
    let mut desk = Desk::new();

    let mut window = Window::opened(&mut desk);
    let _taker = Taker::waiting(&mut desk);
    let field = window
        .program
        .global::<ZwpTextInputManagerV3>()
        .get_text_input(&window.program.global(), &window.program.handle, ());

    desk.talk(&mut window.program);
    field.enable();
    field.set_content_type(ContentHint::None, ContentPurpose::Password);
    field.commit();
    desk.talk(&mut window.program);
    push_right(&mut desk);

    assert!(!desk.shell.is_sent_elsewhere());

    field.disable();
    field.commit();
    desk.talk(&mut window.program);
    desk.point_at(999, 400);
    push_right(&mut desk);

    assert!(desk.shell.is_sent_elsewhere());
}

#[test]
fn another_console_or_screens_at_rest_take_the_input_back() {
    let mut desk = Desk::new();

    let (_window, mut taker) = taken(&mut desk);

    desk.shell.rest_the_screens();

    assert!(!desk.shell.is_sent_elsewhere());
    assert!(
        taker
            .hears_without_frames(&mut desk)
            .contains(&Told::Deactivated(1, (992.0, 400.0)))
    );

    desk.shell.wake_the_screens();
    desk.point_at(999, 400);
    push_right(&mut desk);

    assert!(desk.shell.is_sent_elsewhere());

    desk.shell.sleep();

    assert!(!desk.shell.is_sent_elsewhere());
    assert!(
        taker
            .hears_without_frames(&mut desk)
            .contains(&Told::Deactivated(2, (992.0, 400.0)))
    );
}

#[test]
fn a_program_that_lets_go_says_where_the_pointer_is_wanted_and_keeps_its_barriers() {
    let mut desk = Desk::new();

    let (_window, mut taker) = taken(&mut desk);

    taker.does(&mut desk, |raw| raw.release(7, 1, 20.0, 30.0));

    assert!(desk.shell.is_sent_elsewhere());

    taker.does(&mut desk, |raw| raw.release(1, 1, 20.0, 30.0));

    assert!(!desk.shell.is_sent_elsewhere());
    assert_eq!(taker.hears_without_frames(&mut desk), [Told::Modifiers(0)]);
    assert_eq!(
        desk.shell.pointer().map(|pointer| pointer.at),
        Some(vde_core::Point { x: 20, y: 30 })
    );

    desk.point_at(999, 400);
    push_right(&mut desk);

    assert!(desk.shell.is_sent_elsewhere());

    taker.does(&mut desk, VdeElsewhereV1::disable);
    desk.point_at(999, 400);
    push_right(&mut desk);

    assert!(!desk.shell.is_sent_elsewhere());
}

#[test]
fn a_program_that_is_gone_gives_everything_back_at_once() {
    let mut desk = Desk::new();

    let (mut window, mut taker) = taken(&mut desk);

    key(&mut desk, A, true);
    window.forget(&mut desk);
    taker.does(&mut desk, VdeElsewhereV1::destroy);

    assert!(!desk.shell.is_sent_elsewhere());

    key(&mut desk, A, false);
    key(&mut desk, A, true);

    assert_eq!(window.keys(&mut desk), [(A.into(), true)]);

    key(&mut desk, A, false);

    let (mut window, taker) = taken(&mut desk);

    window.forget(&mut desk);
    drop(taker);
    desk.display.dispatch_clients(&mut desk.shell).unwrap();

    assert!(!desk.shell.is_sent_elsewhere());

    key(&mut desk, A, true);

    assert!(window.keys(&mut desk).contains(&(A.into(), true)));
}

#[test]
fn barriers_are_gone_when_the_screens_change_and_those_made_for_other_screens_count_for_none() {
    let mut desk = Desk::new();

    let (_window, mut taker) = taken(&mut desk);

    desk.shell
        .show_on(vec![screen("DP-1", 1.0), screen("DP-2", 1.0)]);

    assert!(!desk.shell.is_sent_elsewhere());

    desk.talk(&mut taker.program);

    let told = taker.hears();

    assert!(told.contains(&Told::Screen([1000, 0, 1000, 800])));
    assert!(told.contains(&Told::Done(2)));

    taker.does(&mut desk, |raw| {
        raw.barrier(1, 2000, 0, 2000, 799);
        raw.barriers_are_set(1);
        raw.enable();
    });
    desk.point_at(1999, 400);
    push_right(&mut desk);

    assert!(!desk.shell.is_sent_elsewhere());

    taker.does(&mut desk, |raw| {
        raw.barrier(1, 2000, 0, 2000, 799);
        raw.barriers_are_set(2);
        raw.enable();
    });
    desk.point_at(1999, 400);
    push_right(&mut desk);

    assert!(desk.shell.is_sent_elsewhere());
}

#[test]
fn a_barrier_between_two_screens_is_passed_by_nobody() {
    let mut desk = Desk::new();

    desk.shell
        .show_on(vec![screen("DP-1", 1.0), screen("DP-2", 1.0)]);

    let mut taker = Taker::allowed(&mut desk, BOTH);

    let zone_set = taker.zone_set();

    taker.does(&mut desk, |raw| {
        raw.barrier(1, 1000, 0, 1000, 799);
        raw.barriers_are_set(zone_set);
        raw.enable();
    });
    desk.point_at(999, 400);
    push_right(&mut desk);

    assert!(!desk.shell.is_sent_elsewhere());
}

#[test]
fn the_panel_is_told_while_the_input_goes_elsewhere_and_is_covered_by_nothing() {
    let mut desk = Desk::new();

    let mut panel = watching(&mut desk);
    let (_window, _taker) = taken(&mut desk);

    desk.talk(&mut panel);

    assert_eq!(panel.heard.told_elsewhere, [1]);
    assert!(!desk.shell.are_panels_covered_on("DP-1"));

    panel.global::<VdeShellV1>().end_remotes();
    desk.talk(&mut panel);

    assert_eq!(panel.heard.told_elsewhere, [1, 0]);
    assert!(!desk.shell.is_sent_elsewhere());
}
