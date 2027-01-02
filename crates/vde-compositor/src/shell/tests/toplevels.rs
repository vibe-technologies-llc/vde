use wayland_client::{
    Connection, Dispatch, QueueHandle, event_created_child, protocol::wl_output::WlOutput,
};
use wayland_protocols::xdg::shell::client::xdg_toplevel;
use wayland_protocols_wlr::foreign_toplevel::v1::client::{
    zwlr_foreign_toplevel_handle_v1::{self, State, ZwlrForeignToplevelHandleV1},
    zwlr_foreign_toplevel_manager_v1::{self, ZwlrForeignToplevelManagerV1},
};

use super::{Desk, Guest, Heard, LETTER, Program, locking::Locker, screen};

pub struct Managed {
    pub raw: ZwlrForeignToplevelHandleV1,
    pub title: String,
    pub app_id: String,
    pub outputs: Vec<WlOutput>,
    pub states: Vec<State>,
    pub parent: Option<ZwlrForeignToplevelHandleV1>,
    pub parent_events: usize,
    pub done: usize,
    pub is_closed: bool,
}

impl Dispatch<ZwlrForeignToplevelManagerV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &ZwlrForeignToplevelManagerV1,
        event: zwlr_foreign_toplevel_manager_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_foreign_toplevel_manager_v1::Event::Toplevel { toplevel } => {
                heard.foreign_toplevels.push(Managed {
                    raw: toplevel,
                    title: String::new(),
                    app_id: String::new(),
                    outputs: Vec::new(),
                    states: Vec::new(),
                    parent: None,
                    parent_events: 0,
                    done: 0,
                    is_closed: false,
                });
            }

            zwlr_foreign_toplevel_manager_v1::Event::Finished => heard.foreign_finished += 1,
            _ => {}
        }
    }

    event_created_child!(Self, ZwlrForeignToplevelManagerV1, [
        zwlr_foreign_toplevel_manager_v1::EVT_TOPLEVEL_OPCODE => (ZwlrForeignToplevelHandleV1, ()),
    ]);
}

impl Dispatch<ZwlrForeignToplevelHandleV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        raw: &ZwlrForeignToplevelHandleV1,
        event: zwlr_foreign_toplevel_handle_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(managed) = heard
            .foreign_toplevels
            .iter_mut()
            .find(|managed| managed.raw == *raw)
        else {
            return;
        };

        match event {
            zwlr_foreign_toplevel_handle_v1::Event::Title { title } => managed.title = title,
            zwlr_foreign_toplevel_handle_v1::Event::AppId { app_id } => managed.app_id = app_id,

            zwlr_foreign_toplevel_handle_v1::Event::OutputEnter { output } => {
                managed.outputs.push(output);
            }

            zwlr_foreign_toplevel_handle_v1::Event::OutputLeave { output } => {
                managed.outputs.retain(|known| *known != output);
            }

            zwlr_foreign_toplevel_handle_v1::Event::State { state } => {
                managed.states = state
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .copied()
                    .map(u32::from_ne_bytes)
                    .filter_map(|value| State::try_from(value).ok())
                    .collect();
            }

            zwlr_foreign_toplevel_handle_v1::Event::Parent { parent } => {
                managed.parent = parent;
                managed.parent_events += 1;
            }

            zwlr_foreign_toplevel_handle_v1::Event::Done => managed.done += 1,
            zwlr_foreign_toplevel_handle_v1::Event::Closed => managed.is_closed = true,
            _ => {}
        }
    }
}

fn bar(desk: &mut Desk) -> (Program, ZwlrForeignToplevelManagerV1, WlOutput) {
    let mut client = desk.enter();

    let output: WlOutput = client.global();
    let manager: ZwlrForeignToplevelManagerV1 = client.global();

    desk.talk(&mut client);
    (client, manager, output)
}

#[test]
fn another_panel_lists_controls_and_closes_windows() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let first = program.named(&mut desk, "First");
    let second = program.named(&mut desk, "Second");
    let (mut client, manager, output) = bar(&mut desk);

    assert_eq!(client.heard.foreign_toplevels.len(), 2);
    assert_eq!(client.heard.foreign_toplevels[0].title, "First");
    assert_eq!(client.heard.foreign_toplevels[0].app_id, "program");
    assert_eq!(
        client.heard.foreign_toplevels[0].outputs,
        std::slice::from_ref(&output)
    );
    assert_eq!(client.heard.foreign_toplevels[0].states, []);
    assert_eq!(client.heard.foreign_toplevels[1].title, "Second");
    assert_eq!(client.heard.foreign_toplevels[1].states, [State::Activated]);
    assert!(client.heard.foreign_toplevels[0].done >= 1);

    let first_handle = client.heard.foreign_toplevels[0].raw.clone();
    let seat = client.global();

    first_handle.activate(&seat);
    desk.talk(&mut client);

    assert_eq!(client.heard.foreign_toplevels[0].states, [State::Activated]);
    assert_eq!(client.heard.foreign_toplevels[1].states, []);

    first_handle.set_maximized();
    desk.talk(&mut client);
    desk.talk(&mut program);

    assert_eq!(
        client.heard.foreign_toplevels[0].states,
        [State::Maximized, State::Activated]
    );
    assert!(
        program
            .heard
            .configured
            .last()
            .unwrap()
            .2
            .contains(&xdg_toplevel::State::Maximized)
    );

    first_handle.unset_maximized();
    desk.talk(&mut client);

    assert_eq!(client.heard.foreign_toplevels[0].states, [State::Activated]);

    first_handle.set_fullscreen(Some(&output));
    desk.talk(&mut client);

    assert_eq!(
        client.heard.foreign_toplevels[0].states,
        [State::Activated, State::Fullscreen]
    );

    first_handle.unset_fullscreen();
    desk.talk(&mut client);

    assert_eq!(client.heard.foreign_toplevels[0].states, [State::Activated]);

    first_handle.set_minimized();
    desk.talk(&mut client);

    assert_eq!(client.heard.foreign_toplevels[0].states, [State::Minimized]);
    assert!(client.heard.foreign_toplevels[0].outputs.is_empty());

    first_handle.unset_minimized();
    desk.talk(&mut client);

    assert_eq!(client.heard.foreign_toplevels[0].states, [State::Activated]);
    assert_eq!(client.heard.foreign_toplevels[0].outputs, [output]);

    let surface = client.surface();

    first_handle.set_rectangle(&surface, 10, 20, 40, 30);
    first_handle.set_rectangle(&surface, 0, 0, 0, 0);
    desk.talk(&mut client);

    first_handle.close();
    desk.talk(&mut client);
    desk.talk(&mut program);

    assert_eq!(program.heard.closed, 1);

    first.toplevel.destroy();
    first.shell.destroy();
    desk.talk(&mut program);
    desk.talk(&mut client);

    assert!(client.heard.foreign_toplevels[0].is_closed);

    first_handle.activate(&seat);
    first_handle.close();
    desk.talk(&mut client);

    manager.stop();
    desk.talk(&mut client);

    assert_eq!(client.heard.foreign_finished, 1);

    let _third = program.named(&mut desk, "Third");

    desk.talk(&mut client);

    assert_eq!(client.heard.foreign_toplevels.len(), 2);

    drop(second);
}

#[test]
fn parent_handles_and_screen_changes_are_told_without_reannouncing_destroyed_handles() {
    let mut desk = Desk::new();

    desk.shell
        .show_on(vec![screen("DP-1", 1.0), screen("HDMI-1", 1.0)]);

    let mut program = desk.enter();

    let parent = program.named(&mut desk, "Parent");
    let child = program.named(&mut desk, "Child");

    child.toplevel.set_parent(Some(&parent.toplevel));
    desk.talk(&mut program);

    let (mut client, _manager, first_output) = bar(&mut desk);
    let second_output: WlOutput = client.nth_global(1);

    desk.talk(&mut client);

    assert_eq!(client.heard.foreign_toplevels.len(), 2);

    let parent_handle = client.heard.foreign_toplevels[0].raw.clone();
    let child_handle = client.heard.foreign_toplevels[1].raw.clone();

    assert_eq!(
        client.heard.foreign_toplevels[1].parent.as_ref(),
        Some(&parent_handle)
    );
    assert_eq!(client.heard.foreign_toplevels[1].parent_events, 1);

    parent_handle.destroy();
    desk.talk(&mut client);

    parent.toplevel.set_title("Renamed".to_owned());
    desk.talk(&mut program);
    desk.talk(&mut client);

    assert_eq!(client.heard.foreign_toplevels.len(), 2);
    assert_eq!(client.heard.foreign_toplevels[1].parent_events, 1);

    child_handle.set_fullscreen(Some(&second_output));
    desk.talk(&mut client);

    assert_eq!(
        client.heard.foreign_toplevels[1].outputs,
        std::slice::from_ref(&second_output)
    );
    assert!(
        !client.heard.foreign_toplevels[1]
            .outputs
            .contains(&first_output)
    );
}

#[test]
fn foreign_toplevel_management_refuses_bad_rectangles_sandboxes_and_locked_sessions() {
    let mut desk = Desk::new();

    let sandboxed = desk.let_in(Guest::Sandboxed);

    assert!(
        !sandboxed
            .heard
            .globals
            .iter()
            .any(|(_, name, _)| name == "zwlr_foreign_toplevel_manager_v1")
    );

    let mut program = desk.enter();

    let _pane = program.named(&mut desk, "Notes");
    let mut locker = Locker::enters(&mut desk);
    let (mut bad, _bad_manager, _) = bar(&mut desk);
    let surface = bad.surface();

    bad.heard.foreign_toplevels[0]
        .raw
        .set_rectangle(&surface, 0, 0, -5, 10);

    assert!(!desk.is_heard_by(&mut bad));
    assert_eq!(
        bad.fault(),
        Some((
            "zwlr_foreign_toplevel_handle_v1".to_owned(),
            zwlr_foreign_toplevel_handle_v1::Error::InvalidRectangle as u32
        ))
    );

    let (mut client, _manager, _) = bar(&mut desk);
    let handle = client.heard.foreign_toplevels[0].raw.clone();

    desk.shell.ask_to_lock();

    handle.set_maximized();
    handle.set_minimized();
    handle.set_fullscreen(None);
    handle.close();
    desk.talk(&mut client);
    desk.talk(&mut program);

    assert_eq!(program.heard.closed, 0);
    assert_eq!(client.heard.foreign_toplevels[0].states, [State::Activated]);

    let (mut late, _late_manager, _) = bar(&mut desk);

    assert!(late.heard.foreign_toplevels.is_empty());

    locker.unlock(&mut desk);
    desk.talk(&mut late);

    assert_eq!(late.heard.foreign_toplevels.len(), 1);
    assert_eq!(late.heard.foreign_toplevels[0].title, "Notes");

    drop((client, handle));
    late.heard.foreign_toplevels[0].raw.set_maximized();
    desk.talk(&mut late);

    assert_eq!(
        late.heard.foreign_toplevels[0].states,
        [State::Maximized, State::Activated]
    );
}

#[test]
fn a_window_that_opens_while_another_is_typed_into_waits_behind_it() {
    const ENTER: u16 = 28;

    let mut desk = Desk::new();

    let mut writer = desk.enter();
    let mut other = desk.enter();

    let _keys = writer.seat();
    let _page = writer.named(&mut desk, "Page");
    let opens = |desk: &mut Desk, other: &mut Program, name: &str| {
        let pane = other.pane();

        pane.toplevel.set_title(name.to_owned());
        pane.toplevel.set_app_id("other".to_owned());
        desk.talk(other);
        other.show(&pane, 100, 100);
        desk.talk(other);
        pane
    };

    desk.strike(LETTER);

    let _early = opens(&mut desk, &mut other, "Early");

    assert_eq!(desk.focused(), "Page");

    desk.shell.switch_windows(false);
    desk.shell.stop_switching(true);

    assert_eq!(desk.focused(), "Early");

    desk.shell.switch_windows(false);
    desk.shell.stop_switching(true);
    desk.strike(LETTER);
    desk.after(1500);

    let _late = opens(&mut desk, &mut other, "Late");

    assert_eq!(desk.focused(), "Late");

    desk.shell.switch_windows(false);
    desk.shell.stop_switching(true);
    desk.strike(LETTER);
    desk.strike(ENTER);

    let _asked_for = opens(&mut desk, &mut other, "Asked for");

    assert_eq!(desk.focused(), "Asked for");
}
