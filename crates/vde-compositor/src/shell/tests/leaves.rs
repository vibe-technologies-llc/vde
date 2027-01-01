use std::time::Duration;

use vde_protocol::client::{
    vde_captures_v1::{self, VdeCapturesV1},
    vde_shell_v1::VdeShellV1,
};
use wayland_client::{Connection, Dispatch, QueueHandle, protocol::wl_output::WlOutput};
use wayland_protocols::ext::{
    foreign_toplevel_list::v1::client::ext_foreign_toplevel_list_v1::ExtForeignToplevelListV1,
    image_capture_source::v1::client::ext_foreign_toplevel_image_capture_source_manager_v1::ExtForeignToplevelImageCaptureSourceManagerV1,
    workspace::v1::client::ext_workspace_manager_v1::ExtWorkspaceManagerV1,
};
use wayland_protocols_wlr::screencopy::v1::client::{
    zwlr_screencopy_frame_v1::ZwlrScreencopyFrameV1,
    zwlr_screencopy_manager_v1::ZwlrScreencopyManagerV1,
};

use super::{
    Desk, Guest, Heard, Program,
    capture::{Taken, take_what_is_due},
    locking::Locker,
    parts::PART,
    watcher::watching,
};
use crate::shell::Subject;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Told {
    Asked(u32, u32),
    Left(u32),
    Refused(String, String),
    Wanted(u32, String, String),
    Used(String, String),
}

impl Dispatch<VdeCapturesV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &VdeCapturesV1,
        event: vde_captures_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        heard.leaves.extend(match event {
            vde_captures_v1::Event::Asked { asked, process } => Some(Told::Asked(asked, process)),
            vde_captures_v1::Event::Left { asked } => Some(Told::Left(asked)),

            vde_captures_v1::Event::Refused { program, power } => {
                Some(Told::Refused(program, power))
            }

            vde_captures_v1::Event::Used { program, power } => Some(Told::Used(program, power)),

            vde_captures_v1::Event::Wanted {
                asked,
                program,
                power,
            } => Some(Told::Wanted(asked, program, power)),

            _ => None,
        });
    }
}

fn asking() -> (Desk, Program, VdeCapturesV1) {
    let mut desk = Desk::new();

    desk.shell.asks_before_a_capture(true);

    let mut part = desk.let_in(PART);

    let leaves = part.global::<VdeShellV1>().get_captures(&part.handle, ());

    desk.talk(&mut part);
    (desk, part, leaves)
}

fn older_frame(program: &Program) -> ZwlrScreencopyFrameV1 {
    program.global::<ZwlrScreencopyManagerV1>().capture_output(
        0,
        &program.global::<WlOutput>(),
        &program.handle,
        (),
    )
}

fn number_of(part: &Program) -> u32 {
    match part.heard.leaves.last() {
        Some(Told::Asked(asked, _)) => *asked,
        told => panic!("nobody asked last: {told:?}"),
    }
}

#[test]
fn a_program_sees_a_screen_only_once_the_person_said_yes() {
    let (mut desk, mut part, leaves) = asking();
    let mut program = desk.enter();

    let session = program.session_of_the_screen();
    let early = program.capture(&session, (1000, 800));

    desk.talk(&mut program);
    desk.shell.was_stale(Duration::ZERO);
    desk.talk(&mut program);
    desk.talk(&mut part);

    assert_eq!(program.heard.taken, [Taken::Failed]);
    assert_eq!(part.heard.leaves, [Told::Asked(1, std::process::id())]);

    early.destroy();
    leaves.answer(number_of(&part), 1);
    desk.talk(&mut part);
    desk.talk(&mut program);

    assert_eq!(
        program.heard.taken[1..],
        [Taken::Size(1000, 800), Taken::AllIsSaid]
    );

    let _frame = program.capture(&session, (1000, 800));

    desk.talk(&mut program);

    assert_eq!(take_what_is_due(&mut desk), 1);

    let _again = program.session_of_the_screen();

    desk.talk(&mut program);
    desk.talk(&mut part);

    assert_eq!(part.heard.leaves.len(), 1);
}

#[test]
fn one_who_is_refused_gets_nothing_and_leave_can_be_taken_back() {
    let (mut desk, mut part, leaves) = asking();
    let mut program = desk.enter();

    let _session = program.session_of_the_screen();
    let _frame = older_frame(&program);

    desk.talk(&mut program);
    desk.talk(&mut part);
    leaves.answer(number_of(&part), 0);
    desk.talk(&mut part);
    desk.talk(&mut program);

    assert_eq!(program.heard.taken, [Taken::Stopped, Taken::Failed]);

    let mut other = desk.enter();

    let session = other.session_of_the_screen();

    desk.talk(&mut other);
    desk.talk(&mut part);

    let asked = number_of(&part);

    leaves.answer(asked, 1);
    desk.talk(&mut part);
    desk.talk(&mut other);

    let _frame = other.capture(&session, (1000, 800));

    desk.talk(&mut other);
    leaves.answer(asked, 0);
    desk.talk(&mut part);
    desk.talk(&mut other);

    assert_eq!(take_what_is_due(&mut desk), 0);
    assert!(other.heard.taken.contains(&Taken::Stopped));
}

#[test]
fn an_older_program_waits_too_and_cannot_go_around_the_question() {
    let (mut desk, mut part, leaves) = asking();
    let mut program = desk.enter();

    let hasty = older_frame(&program);

    hasty.copy(&program.buffer(1000, 800));
    desk.talk(&mut program);
    desk.talk(&mut part);

    assert_eq!(program.heard.taken, [Taken::Failed]);
    assert_eq!(take_what_is_due(&mut desk), 0);

    let held_on_to = older_frame(&program);

    desk.talk(&mut program);
    leaves.answer(number_of(&part), 1);
    desk.talk(&mut part);
    desk.talk(&mut program);

    assert_eq!(
        program.heard.taken,
        [Taken::Failed, Taken::Offered(1000, 800, 4000)]
    );

    held_on_to.destroy();
    hasty.destroy();

    let patient = older_frame(&program);

    desk.talk(&mut program);

    assert_eq!(
        program.heard.taken.last(),
        Some(&Taken::Offered(1000, 800, 4000))
    );

    patient.copy(&program.buffer(1000, 800));
    desk.talk(&mut program);

    assert_eq!(take_what_is_due(&mut desk), 1);

    patient.copy(&program.buffer(1000, 800));

    assert!(!desk.is_heard_by(&mut program));
    assert_eq!(
        program.fault(),
        Some(("zwlr_screencopy_frame_v1".to_owned(), 0))
    );
}

#[test]
fn what_was_asked_before_somebody_was_there_to_answer_is_told_once_one_is() {
    let mut desk = Desk::new();

    desk.shell.asks_before_a_capture(true);

    let mut program = desk.enter();
    let mut ours = desk.let_in(Guest::Helper);
    let _session = program.session_of_the_screen();
    let _frame = older_frame(&ours);

    desk.talk(&mut program);
    desk.talk(&mut ours);

    assert_eq!(program.heard.taken, []);
    assert_eq!(ours.heard.taken, [Taken::Offered(1000, 800, 4000)]);

    let mut part = desk.let_in(PART);

    part.global::<VdeShellV1>().get_captures(&part.handle, ());
    desk.talk(&mut part);

    assert_eq!(part.heard.leaves, [Told::Asked(1, std::process::id())]);

    drop(program);
    desk.talk(&mut ours);
    desk.shell.time_is(Duration::from_secs(1));
    desk.talk(&mut part);

    assert_eq!(part.heard.leaves.last(), Some(&Told::Left(1)));
}

#[test]
fn a_film_by_an_older_program_is_told_of_and_whoever_is_stopped_must_ask_anew() {
    let mut desk = Desk::new();

    let mut program = desk.enter();
    let mut panel = watching(&mut desk);

    for second in 0..3 {
        let frame = older_frame(&program);

        desk.talk(&mut program);
        desk.shell.time_is(Duration::from_secs(second));
        frame.copy(&program.buffer(1000, 800));
        desk.talk(&mut program);

        assert_eq!(take_what_is_due(&mut desk), 1);
    }

    desk.shell.time_is(Duration::from_secs(3));

    assert_eq!(desk.shell.captures.films, 1);
    assert_eq!(desk.shell.has_to_look_at(), Some(Duration::from_secs(4)));

    desk.shell.time_is(Duration::from_secs(4));

    assert_eq!(desk.shell.captures.films, 0);

    desk.shell.asks_before_a_capture(true);

    let mut part = desk.let_in(PART);

    let leaves = part.global::<VdeShellV1>().get_captures(&part.handle, ());

    for second in 5..8 {
        let frame = older_frame(&program);

        desk.talk(&mut program);
        desk.talk(&mut part);

        if second == 5 {
            leaves.answer(number_of(&part), 1);
            desk.talk(&mut part);
        }

        desk.shell.time_is(Duration::from_secs(second));
        frame.copy(&program.buffer(1000, 800));
        desk.talk(&mut program);
        take_what_is_due(&mut desk);
    }

    desk.shell.time_is(Duration::from_secs(8));

    assert_eq!(desk.shell.captures.films, 1);

    panel.global::<VdeShellV1>().stop_films();
    desk.talk(&mut panel);

    let _frame = older_frame(&program);

    desk.talk(&mut program);

    assert_eq!(desk.shell.captures.films, 0);
    assert_eq!(program.heard.taken.last(), Some(&Taken::Failed));
}

#[test]
fn nothing_of_the_windows_is_captured_while_the_session_is_locked() {
    let mut desk = Desk::new();

    let mut program = desk.enter();
    let mut other = desk.enter();
    let _pane = program.opened(&mut desk, 300, 200);
    let _list: ExtForeignToplevelListV1 = other.global();

    desk.talk(&mut other);

    let source = other
        .global::<ExtForeignToplevelImageCaptureSourceManagerV1>()
        .create_source(&other.heard.listed[0], &other.handle, ());
    let session = other.session(&source);
    let _window = other.capture(&session, (300, 200));
    let whole = older_frame(&other);

    desk.talk(&mut other);
    whole.copy(&other.buffer(1000, 800));
    desk.talk(&mut other);

    assert_eq!(desk.shell.placed_of(Subject::AllAtRest).len(), 1);

    let mut locker = Locker::enters(&mut desk);

    desk.shell.ask_to_lock();

    assert_eq!(desk.shell.captures_due("DP-1").len(), 0);
    assert_eq!(desk.shell.placed_of(Subject::AllAtRest), []);

    locker.unlock(&mut desk);

    assert_eq!(desk.shell.captures_due("DP-1").len(), 2);
}

#[test]
fn nothing_that_happens_behind_the_lock_is_told_before_it_opens() {
    let mut desk = Desk::new();

    let mut program = desk.enter();
    let mut other = desk.enter();
    let _pane = program.opened(&mut desk, 300, 200);
    let _list: ExtForeignToplevelListV1 = other.global();
    let _pager: ExtWorkspaceManagerV1 = other.global();

    desk.talk(&mut other);

    let mut locker = Locker::enters(&mut desk);

    desk.shell.ask_to_lock();

    let mut late = desk.enter();

    let _list_of_the_late: ExtForeignToplevelListV1 = late.global();
    let _pager_of_the_late: ExtWorkspaceManagerV1 = late.global();
    let _opened = program.opened(&mut desk, 100, 100);

    desk.shell.has_desks(3, false);
    desk.talk(&mut other);
    desk.talk(&mut late);

    assert_eq!((other.heard.listed.len(), other.heard.pages.len()), (1, 1));
    assert_eq!((late.heard.listed.len(), late.heard.pages.len()), (0, 0));

    locker.unlock(&mut desk);
    desk.talk(&mut other);
    desk.talk(&mut late);

    for told in [&other, &late] {
        assert_eq!((told.heard.listed.len(), told.heard.pages.len()), (2, 3));
    }
}
