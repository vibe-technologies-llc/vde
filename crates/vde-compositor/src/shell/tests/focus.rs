use std::{process, time::Duration};

use vde_core::Rect;
use vde_input::Input;
use vde_protocol::client::{
    vde_focus_v1::{self, VdeFocusV1},
    vde_shell_v1::VdeShellV1,
};
use wayland_client::{Connection, Dispatch, QueueHandle};

use super::{Desk, Heard, Program, parts::PART};

const LEFT_BUTTON: u16 = 272;
const TAB: u16 = 15;

struct FocusPart {
    program: Program,
    raw: VdeFocusV1,
}

impl Dispatch<VdeFocusV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &VdeFocusV1,
        event: vde_focus_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let vde_focus_v1::Event::Wanted { is_wanted } = event {
            heard.focus_wanted.push(is_wanted != 0);
        }
    }
}

impl FocusPart {
    fn listens(desk: &mut Desk) -> Self {
        let mut program = desk.let_in(PART);

        let raw = program
            .global::<VdeShellV1>()
            .get_focus(&program.handle, ());

        desk.talk(&mut program);

        Self { program, raw }
    }
}

#[test]
fn focus_is_wanted_only_when_asked_and_a_stranger_cannot_bind_the_shell() {
    let mut desk = Desk::new();

    let stranger = desk.enter();

    assert!(
        stranger
            .heard
            .globals
            .iter()
            .all(|(_, interface, _)| interface != "vde_shell_v1")
    );

    let mut part = FocusPart::listens(&mut desk);

    assert_eq!(part.program.heard.focus_wanted, [false]);

    desk.shell.wants_the_focus(true);
    desk.talk(&mut part.program);

    assert_eq!(part.program.heard.focus_wanted, [false, true]);

    desk.shell.wants_the_focus(false);
    desk.talk(&mut part.program);

    assert_eq!(part.program.heard.focus_wanted, [false, true, false]);
}

#[test]
fn focus_extents_are_placed_on_the_focused_window_cut_to_it_and_checked_by_process() {
    let mut desk = Desk::new();

    let mut app = desk.enter();

    let _window = app.opened(&mut desk, 400, 300);
    let mut part = FocusPart::listens(&mut desk);
    let pid = process::id() as i32;

    desk.shell.wants_the_focus(true);
    desk.talk(&mut part.program);

    let window_area = desk
        .shell
        .placed_of(crate::shell::Subject::AllAtRest)
        .into_iter()
        .find(|placed| placed.piece == crate::shell::Piece::Picture)
        .unwrap()
        .area;

    part.raw.focused(pid + 999, 20, 30, 100, 40);
    desk.talk(&mut part.program);

    assert_eq!(desk.shell.reported_focus(), None);

    part.raw.focused(pid, 20, 30, 100, 40);
    desk.talk(&mut part.program);

    let placed = desk.shell.reported_focus().unwrap();

    assert_eq!(
        placed.area,
        Rect::new(
            window_area.origin.x + 20,
            window_area.origin.y + 30,
            100,
            40,
        )
    );

    part.raw.focused(pid, -50, 10, 100, 600);
    desk.talk(&mut part.program);

    let cut = desk.shell.reported_focus().unwrap();

    assert_eq!(
        cut.area,
        Rect::new(
            window_area.origin.x,
            window_area.origin.y + 10,
            50,
            window_area.size.height - 10,
        )
    );
    assert!(cut.serial > placed.serial);

    part.raw.focused(pid, 10, 10, 0, 20);
    part.raw.focused(pid, 10, 10, 20, -5);
    part.raw.focused(pid, 100_000, 10, 20, 20);
    desk.talk(&mut part.program);

    assert_eq!(desk.shell.reported_focus(), Some(cut));
}

#[test]
fn a_click_suppresses_a_focus_report_until_the_grace_ends_or_a_key_is_pressed() {
    let mut desk = Desk::new();

    let mut app = desk.enter();

    let _window = app.opened(&mut desk, 400, 300);
    let mut part = FocusPart::listens(&mut desk);
    let pid = process::id() as i32;

    desk.shell.wants_the_focus(true);
    desk.talk(&mut part.program);

    let clicked = Duration::from_secs(10);

    desk.shell.now = clicked;
    desk.shell.hear(
        Input::Button {
            code: LEFT_BUTTON,
            is_pressed: true,
        },
        clicked,
    );

    part.raw.focused(pid, 20, 20, 80, 30);
    desk.talk(&mut part.program);

    assert_eq!(desk.shell.reported_focus(), None);

    let keyed = clicked + Duration::from_millis(50);

    desk.shell.now = keyed;
    desk.shell.hear(
        Input::Key {
            code: TAB,
            is_pressed: true,
        },
        keyed,
    );

    part.raw.focused(pid, 30, 40, 80, 30);
    desk.talk(&mut part.program);

    assert!(desk.shell.reported_focus().is_some());
}
