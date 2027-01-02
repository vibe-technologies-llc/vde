use std::{collections::BTreeSet, io::pipe, os::fd::AsFd, time::Duration};

use vde_config::{Administrator, Kind, Offered, PROTOCOLS, Permitted};
use vde_core::{DeviceNumber, Rect};
use wayland_client::{
    Proxy,
    protocol::{wl_output::WlOutput, wl_pointer::ButtonState, wl_seat::WlSeat},
};
use wayland_protocols::{
    ext::{
        data_control::v1::client::ext_data_control_manager_v1::ExtDataControlManagerV1,
        foreign_toplevel_list::v1::client::ext_foreign_toplevel_list_v1::ExtForeignToplevelListV1,
        image_capture_source::v1::client::{
            ext_foreign_toplevel_image_capture_source_manager_v1::ExtForeignToplevelImageCaptureSourceManagerV1,
            ext_output_image_capture_source_manager_v1::ExtOutputImageCaptureSourceManagerV1,
        },
        image_copy_capture::v1::client::ext_image_copy_capture_manager_v1::{
            ExtImageCopyCaptureManagerV1, Options,
        },
        session_lock::v1::client::ext_session_lock_manager_v1::ExtSessionLockManagerV1,
        workspace::v1::client::ext_workspace_manager_v1::ExtWorkspaceManagerV1,
    },
    wp::viewporter::client::wp_viewporter::WpViewporter,
    xwayland::shell::v1::client::xwayland_shell_v1::XwaylandShellV1,
};
use wayland_protocols_wlr::{
    data_control::v1::client::zwlr_data_control_manager_v1::ZwlrDataControlManagerV1,
    foreign_toplevel::v1::client::zwlr_foreign_toplevel_manager_v1::ZwlrForeignToplevelManagerV1,
    layer_shell::v1::client::zwlr_layer_shell_v1::{Layer, ZwlrLayerShellV1},
    output_management::v1::client::zwlr_output_manager_v1::ZwlrOutputManagerV1,
    output_power_management::v1::client::{
        zwlr_output_power_manager_v1::ZwlrOutputPowerManagerV1, zwlr_output_power_v1::Mode,
    },
    screencopy::v1::client::zwlr_screencopy_manager_v1::ZwlrScreencopyManagerV1,
    virtual_pointer::v1::client::zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1,
};

use super::{
    Desk, PLAIN, Program, TEXT,
    capture::{Taken, take_what_is_due},
    clipboard::read,
    every_power_allowed,
    heads::{head, managed},
    idle::PowerEvent,
    locking::{Locked, lock_with, shown},
    only_card, timelines,
    watcher::watching,
};
use crate::shell::{Gpu, Guest};

const EVERYONE: [Guest; 5] = [
    Guest::Part,
    Guest::Helper,
    Guest::Program,
    Guest::X11,
    Guest::Sandboxed,
];
const ALL_WHO_CAN_BE_SAID: [Offered; 3] = [
    Offered::Everybody,
    Offered::OutsideSandboxes,
    Offered::Nobody,
];
const LATER: Duration = Duration::from_secs(11);
const BAR: Rect = Rect::new(0, 0, 1000, 30);
const NEEDS_A_CARD: [&str; 2] = ["wp_drm_lease_device_v1", "wp_linux_drm_syncobj_manager_v1"];

fn saying(said: &[(&str, Offered)]) -> Permitted {
    Permitted {
        person: said
            .iter()
            .map(|(interface, offered)| ((*interface).to_owned(), *offered))
            .collect(),
        administrator: Administrator::Silent,
        ..every_power_allowed()
    }
}

pub fn nobody_gets<I: Proxy>() -> Permitted {
    saying(&[(I::interface().name, Offered::Nobody)])
}

fn everything(offered: Offered) -> Permitted {
    saying(&PROTOCOLS.map(|protocol| (protocol.interface, offered)))
}

fn times_offered(program: &Program, interface: &str) -> usize {
    program
        .heard
        .globals
        .iter()
        .filter(|(_, offered, _)| offered == interface)
        .count()
}

fn is_offered<I: Proxy>(program: &Program) -> bool {
    times_offered(program, I::interface().name) == 1
}

fn is_meant_for(interface: &str, kind: Kind, said: Option<Offered>, guest: Guest) -> bool {
    match (interface, kind, guest) {
        ("vde_shell_v1" | "vde_x11_v1", ..) => guest == Guest::Part,

        (
            "vde_asking_v1"
            | "vde_macros_v1"
            | "vde_hands_v1"
            | "vde_film_frames_v1"
            | "vde_regions_v1"
            | "vde_film_colours_v1"
            | "vde_lookout_v1"
            | "vde_passes_v1",
            ..,
        ) => {
            matches!(guest, Guest::Part | Guest::Helper)
        }

        ("xwayland_shell_v1", ..) => guest == Guest::X11,
        ("wp_security_context_manager_v1", ..) => guest != Guest::Sandboxed,
        (_, Kind::Needed, _) | (_, _, Guest::Part | Guest::Helper) => true,
        (.., Guest::Program | Guest::X11) => said != Some(Offered::Nobody),

        (.., Guest::Sandboxed) => {
            kind == Kind::Harmless && matches!(said, None | Some(Offered::Everybody))
        }
    }
}

fn assert_offered_as_said(desk: &mut Desk, said: Option<Offered>, has_a_card: bool) {
    for guest in EVERYONE {
        let program = desk.let_in(guest);

        for protocol in &PROTOCOLS {
            let is_there = has_a_card || !NEEDS_A_CARD.contains(&protocol.interface);
            let expected = is_there && is_meant_for(protocol.interface, protocol.kind, said, guest);

            assert_eq!(
                times_offered(&program, protocol.interface),
                usize::from(expected),
                "{} to a {guest:?} where {said:?} is said",
                protocol.interface
            );
        }
    }
}

fn what_a_part_is_offered(desk: &mut Desk) -> BTreeSet<String> {
    let part = desk.let_in(Guest::Part);

    part.heard
        .globals
        .iter()
        .map(|(_, interface, _)| interface.clone())
        .collect()
}

fn named_for_a_part() -> BTreeSet<String> {
    PROTOCOLS
        .iter()
        .filter(|protocol| protocol.interface != XwaylandShellV1::interface().name)
        .map(|protocol| protocol.interface.to_owned())
        .collect()
}

#[test]
fn every_global_that_is_offered_is_named_in_the_table() {
    let mut desk = Desk::with_a_gpu(None);
    let mut expected = named_for_a_part();

    for interface in NEEDS_A_CARD {
        assert!(expected.remove(interface));
    }

    assert_eq!(what_a_part_is_offered(&mut desk), expected);
}

#[test]
#[ignore = "needs a GPU"]
fn every_global_that_a_graphics_card_brings_is_named_and_offered_as_said() {
    let mut desk = Desk::with_a_gpu(Some(timelines()));

    desk.has_headsets(true, &[]);

    assert_eq!(what_a_part_is_offered(&mut desk), named_for_a_part());

    desk.shell.offers(everything(Offered::Nobody));

    assert_offered_as_said(&mut desk, Some(Offered::Nobody), true);
}

#[test]
fn each_is_offered_what_was_said_to_whom_it_was_said() {
    let mut as_it_was = Desk::with_a_gpu(None);

    assert_offered_as_said(&mut as_it_was, None, false);

    for said in ALL_WHO_CAN_BE_SAID {
        let mut desk = Desk::with_a_gpu(None);

        desk.shell.offers(everything(said));

        assert_offered_as_said(&mut desk, Some(said), false);
    }
}

#[test]
fn what_is_refused_before_anybody_came_is_never_there() {
    let device = DeviceNumber {
        major: 226,
        minor: 128,
    };

    for said in ALL_WHO_CAN_BE_SAID {
        let mut desk = Desk::over(everything(said));

        desk.shell
            .draws_with(Gpu::new(device, vec![PLAIN]).unwrap(), None);

        assert_offered_as_said(&mut desk, Some(said), false);
    }
}

#[test]
fn a_change_reaches_the_programs_that_are_there_already_and_is_taken_back() {
    let mut desk = Desk::new();

    let mut program = desk.enter();
    let mut inside = desk.let_in(Guest::Sandboxed);
    let mut part = desk.let_in(Guest::Part);
    let mut helper = desk.let_in(Guest::Helper);

    assert!(is_offered::<WpViewporter>(&inside));
    assert!(is_offered::<ZwlrLayerShellV1>(&program));

    desk.shell.offers(saying(&[
        (WpViewporter::interface().name, Offered::OutsideSandboxes),
        (ZwlrLayerShellV1::interface().name, Offered::Nobody),
    ]));

    for each in [&mut program, &mut inside, &mut part, &mut helper] {
        desk.talk(each);
    }

    assert!(is_offered::<WpViewporter>(&program));
    assert!(!is_offered::<ZwlrLayerShellV1>(&program));
    assert!(!is_offered::<WpViewporter>(&inside));

    for ours in [&part, &helper] {
        assert!(is_offered::<WpViewporter>(ours));
        assert!(is_offered::<ZwlrLayerShellV1>(ours));
    }

    desk.shell.offers(nobody_gets::<WpViewporter>());
    desk.talk(&mut program);

    assert!(!is_offered::<WpViewporter>(&program));
    assert!(is_offered::<ZwlrLayerShellV1>(&program));

    desk.shell.offers(every_power_allowed());

    for each in [&mut program, &mut inside] {
        desk.talk(each);
    }

    assert!(is_offered::<WpViewporter>(&program));
    assert!(is_offered::<ZwlrLayerShellV1>(&program));
    assert!(is_offered::<WpViewporter>(&inside));
    assert!(!is_offered::<ZwlrLayerShellV1>(&inside));

    program.global::<WpViewporter>();
    program.global::<ZwlrLayerShellV1>();
    desk.talk(&mut program);
}

#[test]
fn a_bind_that_crosses_the_removal_is_no_fault() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    desk.shell.offers(everything(Offered::Nobody));

    let keeper: ExtDataControlManagerV1 = program.global();
    let _viewporter: WpViewporter = program.global();
    let _list: ExtForeignToplevelListV1 = program.global();
    let _desks: ExtWorkspaceManagerV1 = program.global();
    let _heads: ZwlrOutputManagerV1 = program.global();
    let _layers: ZwlrLayerShellV1 = program.global();
    let _locks: ExtSessionLockManagerV1 = program.global();
    let _captures: ExtImageCopyCaptureManagerV1 = program.global();
    let _screens: ExtOutputImageCaptureSourceManagerV1 = program.global();
    let _windows: ExtForeignToplevelImageCaptureSourceManagerV1 = program.global();
    let _older: ZwlrScreencopyManagerV1 = program.global();

    let _device = keeper.get_data_device(&program.global::<WlSeat>(), &program.handle, ());

    desk.talk(&mut program);

    assert_eq!(program.heard.over, ["windows"]);
    assert_eq!(program.heard.times_empty, 1);
    assert_eq!(times_offered(&program, "ext_data_control_manager_v1"), 0);
    assert_eq!(desk.shell.has_to_look_at(), Some(Duration::from_secs(10)));

    desk.shell.time_is(LATER);
    desk.talk(&mut program);

    assert_eq!(program.heard.over, ["windows", "desktops", "arranging"]);
    assert_eq!(desk.shell.has_to_look_at(), None);

    let newcomer = desk.enter();

    assert_eq!(times_offered(&newcomer, "ext_data_control_manager_v1"), 0);
    assert_eq!(times_offered(&newcomer, "wp_viewporter"), 0);
}

#[test]
fn a_capture_that_is_under_way_fails_once_the_screen_may_not_be_captured() {
    let mut desk = Desk::new();

    let mut program = desk.enter();
    let mut ours = desk.let_in(Guest::Helper);

    desk.shell
        .knows_the_cards(vec![only_card(7, vec![PLAIN; 2])]);

    let sources: ExtOutputImageCaptureSourceManagerV1 = program.global();
    let manager: ExtImageCopyCaptureManagerV1 = program.global();
    let source = sources.create_source(&program.global::<WlOutput>(), &program.handle, ());

    let session = manager.create_session(&source, Options::empty(), &program.handle, ());
    let first = program.capture(&session, (1000, 800));
    let kept = ours.session_of_the_screen();

    desk.talk(&mut program);
    desk.talk(&mut ours);
    desk.shell.was_stale(Duration::ZERO);

    assert_eq!(take_what_is_due(&mut desk), 1);

    desk.talk(&mut program);
    first.destroy();

    let waiting = program.capture(&session, (1000, 800));
    let ours_waiting = ours.capture(&kept, (1000, 800));

    desk.talk(&mut program);
    desk.talk(&mut ours);
    program.heard.taken.clear();
    ours.heard.taken.clear();

    desk.shell
        .offers(nobody_gets::<ExtImageCopyCaptureManagerV1>());
    desk.talk(&mut program);
    desk.talk(&mut ours);

    assert_eq!(program.heard.taken, [Taken::Stopped, Taken::Failed]);
    assert_eq!(ours.heard.taken, []);

    waiting.destroy();
    program.heard.taken.clear();

    let _on_the_stopped = program.capture(&session, (1000, 800));
    let _anew = manager.create_session(&source, Options::empty(), &program.handle, ());
    let other = sources.create_source(&program.global::<WlOutput>(), &program.handle, ());
    let _of_another = manager.create_session(&other, Options::empty(), &program.handle, ());

    desk.talk(&mut program);

    assert_eq!(
        program.heard.taken,
        [Taken::Failed, Taken::Stopped, Taken::Stopped]
    );

    ours_waiting.destroy();

    let _ours_again = ours.capture(&kept, (1000, 800));

    desk.talk(&mut ours);

    assert_eq!(take_what_is_due(&mut desk), 1);
}

#[test]
fn a_window_is_still_captured_when_only_screens_may_not_be() {
    let mut desk = Desk::new();

    let mut program = desk.enter();
    let mut other = desk.enter();

    desk.shell
        .knows_the_cards(vec![only_card(7, vec![PLAIN; 2])]);
    program.named(&mut desk, "Notes");

    let _list: ExtForeignToplevelListV1 = other.global();

    desk.talk(&mut other);

    let windows: ExtForeignToplevelImageCaptureSourceManagerV1 = other.global();
    let source = windows.create_source(&other.heard.listed[0], &other.handle, ());
    let _of_the_window = other.session(&source);
    let _of_the_screen = other.session_of_the_screen();

    desk.talk(&mut other);
    other.heard.taken.clear();

    desk.shell
        .offers(nobody_gets::<ExtOutputImageCaptureSourceManagerV1>());
    desk.talk(&mut other);

    assert_eq!(other.heard.taken, [Taken::Stopped]);

    desk.shell
        .offers(nobody_gets::<ExtForeignToplevelImageCaptureSourceManagerV1>());
    desk.talk(&mut other);

    assert_eq!(other.heard.taken, [Taken::Stopped, Taken::Stopped]);
}

#[test]
fn a_film_is_over_once_the_screen_may_not_be_captured() {
    let mut desk = Desk::new();

    let mut program = desk.enter();
    let _panel = watching(&mut desk);
    let session = program.session_of_the_screen();
    let mut pictures = 0;

    desk.talk(&mut program);

    while desk.shell.captures.films == 0 && pictures < 10 {
        let _pane = program.opened(&mut desk, 100, 100);
        let frame = program.capture(&session, (1000, 800));

        desk.talk(&mut program);
        desk.shell.was_stale(Duration::ZERO);
        pictures += take_what_is_due(&mut desk);
        desk.shell.time_is(Duration::from_secs(1));
        desk.talk(&mut program);
        frame.destroy();
    }

    assert_eq!(desk.shell.captures.films, 1);

    desk.shell
        .offers(nobody_gets::<ExtImageCopyCaptureManagerV1>());
    desk.talk(&mut program);

    assert_eq!(desk.shell.captures.films, 0);
    assert_eq!(program.heard.taken.last(), Some(&Taken::Stopped));
}

#[test]
fn an_older_capture_fails_once_it_may_not_be_made() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let manager: ZwlrScreencopyManagerV1 = program.global();
    let output: WlOutput = program.global();

    let first = manager.capture_output(0, &output, &program.handle, ());

    first.copy(&program.buffer(1000, 800));
    desk.talk(&mut program);

    assert_eq!(take_what_is_due(&mut desk), 1);

    let waiting = manager.capture_output(0, &output, &program.handle, ());
    let not_copied = manager.capture_output(0, &output, &program.handle, ());

    waiting.copy_with_damage(&program.buffer(1000, 800));
    desk.talk(&mut program);
    program.heard.taken.clear();

    desk.shell.offers(nobody_gets::<ZwlrScreencopyManagerV1>());
    desk.talk(&mut program);

    assert_eq!(program.heard.taken, [Taken::Failed]);

    not_copied.copy(&program.buffer(1000, 800));

    let _anew = manager.capture_output(0, &output, &program.handle, ());

    desk.talk(&mut program);
    desk.shell.was_stale(Duration::ZERO);

    assert_eq!(
        program.heard.taken,
        [Taken::Failed, Taken::Failed, Taken::Failed]
    );
    assert_eq!(take_what_is_due(&mut desk), 0);
}

#[test]
fn a_list_of_windows_is_finished_once_they_may_not_be_listed() {
    let mut desk = Desk::new();

    let mut program = desk.enter();
    let mut other = desk.enter();
    let pane = program.named(&mut desk, "Notes");

    let list: ExtForeignToplevelListV1 = other.global();

    desk.talk(&mut other);
    desk.shell.offers(nobody_gets::<ExtForeignToplevelListV1>());
    desk.talk(&mut other);

    assert_eq!(
        other.heard.taken,
        [Taken::Window("Notes".to_owned()), Taken::Closed]
    );
    assert_eq!(other.heard.over, ["windows"]);

    pane.toplevel.set_title("Secrets".to_owned());
    desk.talk(&mut program);
    desk.talk(&mut other);

    assert_eq!(other.heard.taken.len(), 2);

    list.stop();
    other.heard.listed[0].destroy();
    list.destroy();
    desk.talk(&mut other);

    assert_eq!(other.heard.over, ["windows"]);
}

#[test]
fn the_clipboard_is_heard_no_longer_once_it_may_not_be_read_unasked() {
    let mut desk = Desk::new();

    let mut copies = desk.enter();
    let mut keeps = desk.enter();
    let (manager, device) = copies.clipboard();
    let keeper: ExtDataControlManagerV1 = keeps.global();
    let seat: WlSeat = keeps.global();

    let kept = keeper.get_data_device(&seat, &keeps.handle, ());
    let _copies = copies.opened(&mut desk, 100, 100);
    let source = manager.create_data_source(&copies.handle, ());

    source.offer(TEXT.to_owned());
    device.set_selection(Some(&source), 0);
    desk.talk(&mut copies);
    desk.talk(&mut keeps);

    let offer = keeps.heard.controlled[0].clone().unwrap();
    let mut pasted = |desk: &mut Desk, keeps: &mut Program| {
        let (from, to) = pipe().unwrap();

        offer.receive(TEXT.to_owned(), to.as_fd());
        desk.talk(keeps);
        drop(to);
        desk.talk(&mut copies);
        read(from)
    };

    assert_eq!(pasted(&mut desk, &mut keeps), TEXT);

    desk.shell.offers(nobody_gets::<ExtDataControlManagerV1>());
    desk.talk(&mut keeps);

    assert_eq!(keeps.heard.over, ["clipboard"]);
    assert_eq!(pasted(&mut desk, &mut keeps), "");

    let ours = keeper.create_data_source(&keeps.handle, ());

    ours.offer(TEXT.to_owned());
    kept.set_selection(Some(&ours));
    desk.talk(&mut keeps);
    desk.talk(&mut copies);

    assert!(keeps.heard.is_cancelled);
    assert!(!copies.heard.is_cancelled);

    let _again = keeper.get_data_device(&seat, &keeps.handle, ());

    desk.talk(&mut keeps);

    assert_eq!(keeps.heard.over, ["clipboard"]);
    assert_eq!(keeps.heard.times_empty, 1);
}

#[test]
fn a_layer_over_the_desktop_is_closed_once_it_may_not_lie_there() {
    let mut desk = Desk::new();

    let mut program = desk.enter();
    let mut ours = desk.let_in(Guest::Helper);
    let bar = program.bar(&mut desk);
    let layers: ZwlrLayerShellV1 = program.global();
    let _ours_bar = ours.bar(&mut desk);

    assert_eq!(desk.areas().len(), 2);

    desk.shell.offers(nobody_gets::<ZwlrLayerShellV1>());
    desk.talk(&mut program);
    desk.talk(&mut ours);

    assert_eq!(program.heard.closed, 1);
    assert_eq!(ours.heard.closed, 0);
    assert_eq!(desk.areas(), [BAR]);

    bar.raw.set_size(0, 40);
    bar.surface.commit();

    let surface = program.surface();
    let _anew = layers.get_layer_surface(
        &surface,
        None,
        Layer::Overlay,
        "test".to_owned(),
        &program.handle,
        (),
    );

    surface.commit();
    desk.talk(&mut program);

    assert_eq!(program.heard.closed, 2);
    assert_eq!(desk.areas(), [BAR]);

    let positioner = program.positioner(BAR, BAR.size);

    let _menu = program.made_menu(None, &positioner, |popup| bar.raw.get_popup(popup));

    desk.talk(&mut program);

    assert_eq!(program.heard.dismissed, 1);
    assert_eq!(desk.areas(), [BAR]);

    bar.raw.destroy();
    desk.talk(&mut program);
}

#[test]
fn a_lock_that_holds_the_session_stays_when_locking_is_turned_off() {
    let mut desk = Desk::new();

    let mut theirs = desk.enter();
    let mut second = desk.enter();
    let (lock, surface, cover) = lock_with(&mut theirs, &mut desk);
    let locks: ExtSessionLockManagerV1 = second.global();

    cover.ack_configure(theirs.heard.told_sizes[0].0);
    surface.attach(Some(&theirs.buffer(1000, 800)), 0, 0);
    surface.commit();
    desk.talk(&mut theirs);
    shown(&mut desk);
    desk.talk(&mut theirs);

    desk.shell.offers(nobody_gets::<ExtSessionLockManagerV1>());
    desk.talk(&mut theirs);
    desk.talk(&mut second);

    assert!(desk.shell.is_locked());
    assert_eq!(theirs.heard.locks, [Locked::Covered]);
    assert_eq!(desk.areas().len(), 1);

    let _refused = locks.lock(&second.handle, ());

    desk.talk(&mut second);

    assert_eq!(second.heard.locks, [Locked::Finished]);
    assert!(desk.shell.is_locked());

    lock.unlock_and_destroy();
    desk.talk(&mut theirs);

    assert!(!desk.shell.is_locked());

    let _too_late = locks.lock(&second.handle, ());

    desk.talk(&mut second);

    assert!(!desk.shell.is_locked());
    assert_eq!(second.heard.locks, [Locked::Finished; 2]);
}

#[test]
fn whoever_arranges_the_screens_is_finished_once_that_is_turned_off() {
    let mut desk = Desk::new();

    let (mut program, manager) = managed(&mut desk, vec![head("DP-1", true)]);
    let serial = program.heard.managed.serial;

    let drafted = manager.create_configuration(serial, &program.handle, ());

    drafted.enable_head(&program.heard.managed.heads[0], &program.handle, ());
    drafted.apply();
    desk.talk(&mut program);

    desk.shell.offers(nobody_gets::<ZwlrOutputManagerV1>());
    desk.talk(&mut program);

    assert_eq!(program.heard.managed.finished, 1);
    assert_eq!(program.heard.managed.ended, ["failed"]);
    assert!(desk.shell.wished_heads().is_empty());

    let serial = program.heard.managed.serial;
    let anew = manager.create_configuration(serial, &program.handle, ());

    anew.enable_head(&program.heard.managed.heads[0], &program.handle, ());
    anew.test();
    desk.talk(&mut program);

    assert_eq!(program.heard.managed.ended, ["failed", "cancelled"]);
    assert!(desk.shell.wished_heads().is_empty());

    manager.stop();
    desk.talk(&mut program);

    assert_eq!(program.heard.over, ["arranging"]);
    assert_eq!(desk.shell.has_to_look_at(), Some(Duration::from_secs(10)));

    desk.shell.time_is(LATER);
    desk.talk(&mut program);

    assert_eq!(program.heard.over, ["arranging"]);
}

#[test]
fn the_desktops_are_gone_from_a_bar_once_they_may_not_be_shown() {
    let mut desk = Desk::new();

    desk.shell.has_desks(3, false);

    let mut bar = desk.enter();

    let _output: WlOutput = bar.global();
    let manager: ExtWorkspaceManagerV1 = bar.global();

    desk.talk(&mut bar);

    let page = bar.heard.pages[2].raw.clone();

    desk.shell.offers(nobody_gets::<ExtWorkspaceManagerV1>());

    page.activate();
    manager.commit();
    desk.talk(&mut bar);

    assert!(bar.heard.pages.is_empty());
    assert!(bar.heard.over.is_empty());

    desk.shell.has_desks(2, false);
    desk.talk(&mut bar);

    assert!(bar.heard.pages.is_empty());

    desk.shell.time_is(LATER);
    desk.talk(&mut bar);

    assert_eq!(bar.heard.over, ["desktops"]);
}

#[test]
fn what_does_no_harm_goes_on_for_whoever_has_it_already() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let viewporter: WpViewporter = program.global();

    desk.shell.offers(nobody_gets::<WpViewporter>());
    desk.talk(&mut program);

    let surface = program.surface();
    let _viewport = viewporter.get_viewport(&surface, &program.handle, ());

    desk.talk(&mut program);
}

#[test]
fn a_dock_of_another_controls_no_windows_once_that_is_turned_off() {
    let mut desk = Desk::new();

    let mut program = desk.enter();
    let mut dock = desk.enter();
    let mut late = desk.enter();
    let pane = program.named(&mut desk, "Notes");

    let manager: ZwlrForeignToplevelManagerV1 = dock.global();

    desk.talk(&mut dock);

    let shown = dock.heard.foreign_toplevels[0].raw.clone();

    desk.shell
        .offers(nobody_gets::<ZwlrForeignToplevelManagerV1>());

    let _late: ZwlrForeignToplevelManagerV1 = late.global();

    shown.set_minimized();
    shown.close();
    desk.talk(&mut dock);
    desk.talk(&mut late);
    desk.talk(&mut program);

    assert!(dock.heard.foreign_toplevels[0].is_closed);
    assert!(late.heard.foreign_toplevels.is_empty());
    assert_eq!(program.heard.closed, 0);
    assert_eq!(desk.areas().len(), 1);

    pane.toplevel.set_title("Secrets".to_owned());
    desk.talk(&mut program);
    desk.talk(&mut dock);

    assert_eq!(dock.heard.foreign_toplevels[0].title, "Notes");

    shown.destroy();
    manager.stop();
    desk.talk(&mut dock);

    assert_eq!(dock.heard.foreign_finished, 1);

    desk.shell.time_is(LATER);
    desk.talk(&mut dock);
    desk.talk(&mut late);

    assert_eq!(dock.heard.foreign_finished, 1);
    assert_eq!(late.heard.foreign_finished, 1);
}

#[test]
fn an_older_clipboard_tool_is_no_way_round_what_was_turned_off() {
    let mut desk = Desk::new();

    let mut copies = desk.enter();
    let mut keeps = desk.enter();
    let (manager, device) = copies.clipboard();
    let keeper: ZwlrDataControlManagerV1 = keeps.global();
    let seat: WlSeat = keeps.global();

    let kept = keeper.get_data_device(&seat, &keeps.handle, ());
    let _copies = copies.opened(&mut desk, 100, 100);
    let source = manager.create_data_source(&copies.handle, ());

    source.offer(TEXT.to_owned());
    device.set_selection(Some(&source), 0);
    desk.talk(&mut copies);
    desk.talk(&mut keeps);

    let offer = keeps.heard.older_controlled[0].clone().unwrap();

    desk.shell.offers(nobody_gets::<ZwlrDataControlManagerV1>());

    let (from, to) = pipe().unwrap();

    offer.receive(TEXT.to_owned(), to.as_fd());

    let ours = keeper.create_data_source(&keeps.handle, ());
    let _again = keeper.get_data_device(&seat, &keeps.handle, ());

    ours.offer(TEXT.to_owned());
    kept.set_selection(Some(&ours));
    desk.talk(&mut keeps);
    drop(to);
    desk.talk(&mut copies);

    assert_eq!(read(from), "");
    assert_eq!(keeps.heard.over, ["older clipboard"]);
    assert!(!copies.heard.is_cancelled);
}

#[test]
fn a_steered_pointer_lets_go_and_rests_once_that_is_turned_off() {
    const LEFT: u32 = 0x110;

    let mut desk = Desk::new();

    let mut driver = desk.enter();

    let manager: ZwlrVirtualPointerManagerV1 = driver.global();
    let pointer = manager.create_virtual_pointer(None, &driver.handle, ());

    pointer.motion(1, 10.0, 10.0);
    pointer.button(2, LEFT, ButtonState::Pressed);
    desk.talk(&mut driver);

    let at = desk.shell.pointer().unwrap().exactly_at;

    assert!(desk.shell.seat.is_pressed());

    desk.shell
        .offers(nobody_gets::<ZwlrVirtualPointerManagerV1>());

    assert!(!desk.shell.seat.is_pressed());

    let anew = manager.create_virtual_pointer(None, &driver.handle, ());

    for steered in [&pointer, &anew] {
        steered.motion(3, 40.0, 40.0);
        steered.motion_absolute(4, 1, 1, 100, 100);
        steered.button(5, LEFT, ButtonState::Pressed);
        steered.frame();
    }

    desk.talk(&mut driver);

    assert_eq!(desk.shell.pointer().unwrap().exactly_at, at);
    assert!(!desk.shell.seat.is_pressed());
}

#[test]
fn a_screen_is_darkened_no_longer_once_that_is_turned_off() {
    let mut desk = Desk::new();

    let mut tool = desk.enter();

    let manager: ZwlrOutputPowerManagerV1 = tool.global();
    let output: WlOutput = tool.global();

    let power = manager.get_output_power(&output, &tool.handle, ());

    desk.talk(&mut tool);
    desk.shell.offers(nobody_gets::<ZwlrOutputPowerManagerV1>());

    let anew = manager.get_output_power(&output, &tool.handle, ());

    power.set_mode(Mode::Off);
    anew.set_mode(Mode::Off);
    desk.talk(&mut tool);

    assert_eq!(
        tool.heard.power,
        [
            PowerEvent::Mode(Mode::On),
            PowerEvent::Failed,
            PowerEvent::Failed
        ]
    );
    assert!(!desk.shell.are_all_screens_at_rest());
}
