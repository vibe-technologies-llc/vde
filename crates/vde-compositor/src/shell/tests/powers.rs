use std::time::Duration;

use rustix::process::Pid;
use vde_config::{Permitted, Power, Powers};
use vde_protocol::client::vde_shell_v1::VdeShellV1;
use wayland_client::{Proxy, protocol::wl_seat::WlSeat};
use wayland_protocols::{
    ext::{
        data_control::v1::client::{
            ext_data_control_device_v1::ExtDataControlDeviceV1,
            ext_data_control_manager_v1::ExtDataControlManagerV1,
            ext_data_control_source_v1::ExtDataControlSourceV1,
        },
        foreign_toplevel_list::v1::client::ext_foreign_toplevel_list_v1::ExtForeignToplevelListV1,
        workspace::v1::client::ext_workspace_manager_v1::ExtWorkspaceManagerV1,
    },
    wp::{
        idle_inhibit::zv1::client::zwp_idle_inhibit_manager_v1::ZwpIdleInhibitManagerV1,
        keyboard_shortcuts_inhibit::zv1::client::zwp_keyboard_shortcuts_inhibit_manager_v1::ZwpKeyboardShortcutsInhibitManagerV1,
        pointer_constraints::zv1::client::zwp_pointer_constraints_v1::{
            Lifetime, ZwpPointerConstraintsV1,
        },
    },
};
use wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_shell_v1::ZwlrLayerShellV1;

use super::{Desk, Guest, Program, TEXT, every_power_allowed, leaves::Told, parts::PART};
use crate::shell::Visitor;

const BAR: &str = "/usr/bin/bar";

fn saying(said: &[(Power, bool)]) -> Permitted {
    let mut powers = Powers::default();

    for (power, may) in said {
        powers.say(BAR, *power, *may);
    }

    Permitted {
        powers,
        ..Permitted::default()
    }
}

fn named(guest: Guest) -> Visitor {
    Visitor {
        program: Some(BAR.to_owned()),
        ..guest.into()
    }
}

fn nameless(process: i32) -> Visitor {
    Visitor {
        process: Pid::from_raw(process),
        ..Guest::Program.into()
    }
}

fn controls(desk: &mut Desk, program: &mut Program) -> ExtDataControlDeviceV1 {
    let device = program.global::<ExtDataControlManagerV1>().get_data_device(
        &program.global::<WlSeat>(),
        &program.handle,
        (),
    );

    desk.talk(program);
    device
}

fn copied_by_control(
    desk: &mut Desk,
    program: &mut Program,
) -> (ExtDataControlDeviceV1, ExtDataControlSourceV1) {
    let device = controls(desk, program);
    let source = program
        .global::<ExtDataControlManagerV1>()
        .create_data_source(&program.handle, ());

    source.offer(TEXT.to_owned());
    device.set_selection(Some(&source));
    desk.talk(program);
    (device, source)
}

fn keeping(desk: &mut Desk) -> Program {
    let mut part = desk.let_in(PART);

    part.global::<VdeShellV1>().get_captures(&part.handle, ());
    desk.talk(&mut part);
    part
}

fn sees<I: Proxy>(program: &Program) -> bool {
    program
        .heard
        .globals
        .iter()
        .any(|(_, offered, _)| offered == I::interface().name)
}

fn uses_the_clipboard(desk: &mut Desk, program: &mut Program) {
    program.global::<ExtDataControlManagerV1>().get_data_device(
        &program.global::<WlSeat>(),
        &program.handle,
        (),
    );
    desk.talk(program);
}

fn refusal(program: &str, power: Power) -> Told {
    Told::Refused(program.to_owned(), power.key().to_owned())
}

#[test]
fn what_nobody_allowed_is_refused_and_told_once() {
    let mut desk = Desk::over(saying(&[]));

    let mut part = keeping(&mut desk);
    let mut bar = desk.let_in_as(named(Guest::Program));

    uses_the_clipboard(&mut desk, &mut bar);
    uses_the_clipboard(&mut desk, &mut bar);

    let _windows = bar.global::<ExtForeignToplevelListV1>();

    desk.talk(&mut bar);
    desk.talk(&mut part);

    assert_eq!(bar.heard.times_empty, 2);
    assert_eq!(bar.heard.over, ["windows"]);
    assert_eq!(
        part.heard.leaves,
        [refusal(BAR, Power::Clipboard), refusal(BAR, Power::Windows)]
    );
}

#[test]
fn a_name_that_is_not_its_own_gives_a_program_no_leave_and_keeps_from_it_what_was_refused() {
    let borrowed = || Visitor {
        program: None,
        other_names: vec![BAR.to_owned()],
        ..Guest::Program.into()
    };
    let mut desk = Desk::over(saying(&[
        (Power::Windows, true),
        (Power::DesktopKeys, false),
    ]));

    let mut bar = desk.let_in_as(named(Guest::Program));
    let mut other = desk.let_in_as(borrowed());

    for program in [&mut bar, &mut other] {
        let _windows = program.global::<ExtForeignToplevelListV1>();

        desk.talk(program);

        assert!(!sees::<ZwpKeyboardShortcutsInhibitManagerV1>(program));
    }

    assert!(bar.heard.over.is_empty());
    assert_eq!(other.heard.over, ["windows"]);
}

#[test]
fn a_program_without_leave_copies_and_pastes_only_while_it_is_typed_into() {
    let mut desk = Desk::over(saying(&[]));

    let mut writes = desk.enter();
    let mut bar = desk.let_in_as(named(Guest::Program));
    let (manager, device) = writes.clipboard();
    let keeper = bar.global::<ExtDataControlManagerV1>();

    let held = keeper.get_data_device(&bar.global::<WlSeat>(), &bar.handle, ());
    let _writes = writes.opened(&mut desk, 100, 100);
    let source = manager.create_data_source(&writes.handle, ());

    source.offer(TEXT.to_owned());
    device.set_selection(Some(&source), 0);
    desk.talk(&mut writes);
    desk.talk(&mut bar);

    assert!(bar.heard.controlled.iter().all(Option::is_none));

    let early = keeper.create_data_source(&bar.handle, ());

    early.offer(TEXT.to_owned());
    held.set_selection(Some(&early));
    desk.talk(&mut bar);
    desk.talk(&mut writes);

    assert!(!writes.heard.is_cancelled);

    let _window = bar.opened(&mut desk, 100, 100);

    assert!(bar.heard.controlled.iter().any(Option::is_some));

    let copied = keeper.create_data_source(&bar.handle, ());

    copied.offer(TEXT.to_owned());
    held.set_selection(Some(&copied));
    desk.talk(&mut bar);
    desk.talk(&mut writes);

    assert!(writes.heard.is_cancelled);

    desk.shell.offers(saying(&[]));
    desk.talk(&mut bar);

    assert_eq!(bar.heard.over, [""; 0]);
}

#[test]
fn a_program_copies_over_another_connection_while_its_window_is_typed_into() {
    let mut desk = Desk::over(saying(&[]));

    let mut pastes = desk.enter();
    let mut shows = desk.let_in_as(nameless(2));
    let mut copies = desk.let_in_as(nameless(2));
    let mut stranger = desk.let_in_as(nameless(3));
    let _clipboard = pastes.clipboard();
    let _shown = shows.opened(&mut desk, 100, 100);

    let (_, _theirs) = copied_by_control(&mut desk, &mut stranger);
    let (_, _ours) = copied_by_control(&mut desk, &mut copies);

    assert!(stranger.heard.is_cancelled);
    assert!(!copies.heard.is_cancelled);

    let _pastes = pastes.opened(&mut desk, 100, 100);

    assert!(pastes.heard.copied.is_some());
}

#[test]
fn a_program_sees_and_takes_back_what_it_copied_itself_and_nothing_else() {
    let mut desk = Desk::over(saying(&[]));

    let mut pastes = desk.enter();
    let mut shows = desk.let_in_as(nameless(2));
    let mut copies = desk.let_in_as(nameless(2));
    let (manager, device) = pastes.clipboard();
    let _shown = shows.opened(&mut desk, 100, 100);

    let (_, _password) = copied_by_control(&mut desk, &mut copies);
    let _pastes = pastes.opened(&mut desk, 100, 100);

    let mut clears = desk.let_in_as(nameless(2));
    let mut stranger = desk.let_in_as(nameless(3));

    controls(&mut desk, &mut stranger).set_selection(None);
    desk.talk(&mut stranger);
    desk.talk(&mut pastes);

    assert!(stranger.heard.controlled.iter().all(Option::is_none));
    assert!(pastes.heard.copied.is_some());

    controls(&mut desk, &mut clears).set_selection(None);

    assert!(clears.heard.controlled.iter().any(Option::is_some));

    desk.talk(&mut clears);
    desk.talk(&mut pastes);

    assert!(pastes.heard.copied.is_none());

    let source = manager.create_data_source(&pastes.handle, ());

    source.offer(TEXT.to_owned());
    device.set_selection(Some(&source), 0);
    desk.talk(&mut pastes);

    let mut late = desk.let_in_as(nameless(2));

    controls(&mut desk, &mut late).set_selection(None);
    desk.talk(&mut late);
    desk.talk(&mut pastes);

    assert!(late.heard.controlled.iter().all(Option::is_none));
    assert!(!pastes.heard.is_cancelled);
}

#[test]
fn a_refusal_waits_for_somebody_to_tell_of_it() {
    let mut desk = Desk::over(saying(&[]));

    let mut unknown = desk.enter();

    uses_the_clipboard(&mut desk, &mut unknown);

    let part = keeping(&mut desk);

    assert_eq!(part.heard.leaves, [refusal("", Power::Clipboard)]);
}

#[test]
fn a_program_has_what_it_was_allowed_and_no_more_until_it_is_taken_back() {
    let mut desk = Desk::over(saying(&[(Power::Clipboard, true)]));

    let mut bar = desk.let_in_as(named(Guest::Program));

    uses_the_clipboard(&mut desk, &mut bar);

    let _windows = bar.global::<ExtForeignToplevelListV1>();

    desk.talk(&mut bar);

    assert_eq!(bar.heard.over, ["windows"]);

    desk.shell.offers(saying(&[(Power::Clipboard, false)]));
    desk.talk(&mut bar);

    assert_eq!(bar.heard.over, ["windows", "clipboard"]);
}

#[test]
fn what_a_program_was_refused_by_name_it_does_not_see_and_nobody_is_told() {
    let mut desk = Desk::over(saying(&[
        (Power::Clipboard, false),
        (Power::HoldPointer, false),
    ]));

    let mut part = keeping(&mut desk);
    let bar = desk.let_in_as(named(Guest::Program));
    let sandboxed = desk.let_in_as(named(Guest::Sandboxed));
    let other = desk.enter();

    assert!(!sees::<ExtDataControlManagerV1>(&bar));
    assert!(!sees::<ZwpPointerConstraintsV1>(&bar));
    assert!(sees::<ZwlrLayerShellV1>(&bar));
    assert!(!sees::<ZwpPointerConstraintsV1>(&sandboxed));
    assert!(sees::<ExtDataControlManagerV1>(&other));
    assert!(sees::<ZwpPointerConstraintsV1>(&other));

    desk.talk(&mut part);

    assert!(part.heard.leaves.is_empty());
}

#[test]
fn a_program_that_saw_a_power_before_it_was_refused_is_not_cut_off() {
    let mut desk = Desk::over(saying(&[]));

    let mut bar = desk.let_in_as(named(Guest::Program));

    desk.shell.offers(saying(&[
        (Power::Clipboard, false),
        (Power::Desktops, false),
    ]));
    uses_the_clipboard(&mut desk, &mut bar);

    let _desks = bar.global::<ExtWorkspaceManagerV1>();

    desk.talk(&mut bar);

    assert_eq!(bar.heard.times_empty, 1);
}

#[test]
fn programs_of_ours_and_programs_nobody_named_have_what_is_said_of_them() {
    let mut desk = Desk::over(saying(&[(Power::Windows, false)]));

    let mut ours = desk.let_in_as(Visitor {
        is_ours: true,
        ..named(Guest::Program)
    });

    let _of_ours = ours.global::<ExtForeignToplevelListV1>();

    desk.talk(&mut ours);

    assert!(ours.heard.over.is_empty());

    let mut allowing = every_power_allowed();

    allowing.powers.say(BAR, Power::Windows, false);
    desk.shell.offers(allowing);

    let bar = desk.let_in_as(named(Guest::Program));
    let mut other = desk.enter();

    let _of_the_other = other.global::<ExtForeignToplevelListV1>();

    desk.talk(&mut other);

    assert!(!sees::<ExtForeignToplevelListV1>(&bar));
    assert!(other.heard.over.is_empty());
}

#[test]
fn what_a_program_holds_is_taken_back_with_its_permission_and_not_given_anew() {
    let mut desk = Desk::over(saying(&[]));

    let mut bar = desk.let_in_as(named(Guest::Program));

    let pane = bar.opened(&mut desk, 200, 100);
    let pointer = bar.global::<WlSeat>().get_pointer(&bar.handle, ());
    let pointers: ZwpPointerConstraintsV1 = bar.global();
    let keys: ZwpKeyboardShortcutsInhibitManagerV1 = bar.global();
    let awake: ZwpIdleInhibitManagerV1 = bar.global();

    let holds = |bar: &Program| {
        let lock = pointers.lock_pointer(
            &pane.surface,
            &pointer,
            None,
            Lifetime::Persistent,
            &bar.handle,
            (),
        );
        let all_keys = keys.inhibit_shortcuts(&pane.surface, &bar.global(), &bar.handle, ());
        let lit = awake.create_inhibitor(&pane.surface, &bar.handle, ());

        (lock, all_keys, lit)
    };
    let held = |desk: &mut Desk| {
        desk.shell.was_stale(Duration::ZERO);
        desk.shell.time_is(Duration::ZERO);

        [
            desk.shell.is_the_pointer_held(),
            desk.shell.takes_all_keys(),
            desk.shell.idle.kept_lit_by.is_some(),
        ]
    };

    desk.point_at(500, 400);

    let (lock, all_keys, lit) = holds(&bar);

    desk.talk(&mut bar);

    assert_eq!(held(&mut desk), [true; 3]);

    desk.shell.offers(saying(&[
        (Power::HoldPointer, false),
        (Power::DesktopKeys, false),
        (Power::KeepAwake, false),
    ]));

    assert_eq!(held(&mut desk), [false; 3]);

    lock.destroy();
    all_keys.destroy();
    lit.destroy();

    let _again = holds(&bar);

    desk.talk(&mut bar);

    assert_eq!(held(&mut desk), [false; 3]);
}
