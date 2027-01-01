use std::time::Duration;

use vde_input::Input;
use vde_protocol::client::{
    vde_shell_surface_v1::VdeShellSurfaceV1,
    vde_shell_v1::VdeShellV1,
    vde_switching_v1::{self, VdeSwitchingV1},
};
use wayland_client::{
    Connection, Dispatch, QueueHandle,
    protocol::{wl_output::WlOutput, wl_surface::WlSurface},
};

use super::{Desk, Heard, LETTER, Program, Typed, parts::PART, watcher::watching};

impl Dispatch<VdeSwitchingV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &VdeSwitchingV1,
        event: vde_switching_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        heard.switched.push(match event {
            vde_switching_v1::Event::Window { title, .. } => title,
            vde_switching_v1::Event::Begins { .. } => "begins".to_owned(),
            vde_switching_v1::Event::Chosen { window } => window.to_string(),
            _ => "ends".to_owned(),
        });
    }
}

fn names(panel: &Program) -> Vec<String> {
    panel
        .told()
        .into_iter()
        .filter(|(_, state)| *state == vde_protocol::client::vde_window_v1::State::Active)
        .map(|(name, _)| name.to_owned())
        .collect()
}

impl Desk {
    pub fn active(&mut self, panel: &mut Program) -> Vec<String> {
        self.talk(panel);
        names(panel)
    }

    fn strike_a_letter(&mut self) {
        for is_pressed in [true, false] {
            self.shell.hear(
                Input::Key {
                    code: LETTER,
                    is_pressed,
                },
                Duration::ZERO,
            );
        }
    }
}

#[test]
fn windows_are_gone_through_from_the_one_used_last_and_only_the_taken_one_comes_forward() {
    let mut desk = Desk::new();

    let mut panel = watching(&mut desk);
    let mut program = desk.enter();

    let _panes = ["First", "Second", "Third"].map(|name| program.named(&mut desk, name));

    desk.shell.switch_windows(false);
    desk.shell.switch_windows(false);

    assert_eq!(desk.active(&mut panel), ["Third"]);

    desk.shell.stop_switching(true);

    assert_eq!(desk.active(&mut panel), ["First"]);

    desk.shell.switch_windows(false);
    desk.shell.stop_switching(true);

    assert_eq!(desk.active(&mut panel), ["Third"]);

    desk.shell.switch_windows(true);
    desk.shell.stop_switching(false);

    assert_eq!(desk.active(&mut panel), ["Third"]);

    desk.shell.switch_windows(true);
    desk.shell.stop_switching(true);

    assert_eq!(desk.active(&mut panel), ["Second"]);
}

#[test]
fn a_minimized_window_stays_put_away_until_it_is_taken() {
    let mut desk = Desk::new();

    let mut panel = watching(&mut desk);
    let mut program = desk.enter();

    let first = program.named(&mut desk, "First");
    let _second = program.named(&mut desk, "Second");

    first.toplevel.set_minimized();
    desk.talk(&mut program);
    desk.shell.switch_windows(false);
    desk.shell.stop_switching(false);

    assert_eq!(desk.active(&mut panel), ["Second"]);
    assert_eq!(desk.areas().len(), 1);

    desk.shell.switch_windows(false);
    desk.shell.stop_switching(true);

    assert_eq!(desk.active(&mut panel), ["First"]);
    assert_eq!(desk.areas().len(), 2);
}

#[test]
fn nobody_is_typed_into_until_a_window_is_taken() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    program.seat();
    desk.talk(&mut program);

    let _panes = ["First", "Second"].map(|name| program.named(&mut desk, name));

    desk.shell.switch_windows(false);
    desk.strike_a_letter();
    desk.talk(&mut program);

    assert_eq!(program.heard.typed.last(), Some(&Typed::Leave));

    desk.shell.stop_switching(true);
    desk.talk(&mut program);

    assert!(program.heard.typed.contains(&Typed::Enter));
    assert_ne!(program.heard.typed.last(), Some(&Typed::Leave));
}

#[test]
fn switching_without_windows_does_nothing() {
    let mut desk = Desk::new();

    desk.shell.switch_windows(false);
    desk.shell.stop_switching(true);
    desk.shell.close_the_focused();

    assert!(desk.areas().is_empty());
}

#[test]
fn the_pointer_chooses_once_it_moved_since_the_list_is_there() {
    let mut desk = Desk::new();

    let mut program = desk.enter();
    let mut part = desk.let_in(PART);

    let _panes = ["First", "Second", "Third"].map(|name| program.named(&mut desk, name));
    let switching = part.global::<VdeShellV1>().get_switching(&part.handle, ());

    desk.talk(&mut part);
    desk.point_at(40, 40);
    desk.shell.switch_windows(false);
    switching.choose(2);
    desk.talk(&mut part);
    desk.point_at(60, 40);
    switching.choose(2);
    switching.choose(9);
    desk.talk(&mut part);

    assert_eq!(part.heard.switched[3..], ["begins", "1", "2"]);
}

#[test]
fn a_part_hears_what_there_is_to_switch_to_and_what_is_chosen() {
    let mut desk = Desk::new();

    let mut program = desk.enter();
    let mut part = desk.let_in(PART);

    let _panes = ["First", "Second"].map(|name| program.named(&mut desk, name));

    part.global::<VdeShellV1>().get_switching(&part.handle, ());
    desk.talk(&mut part);
    desk.shell.switch_windows(false);
    desk.shell.switch_windows(false);
    desk.shell.stop_switching(true);
    desk.shell.stop_switching(true);
    desk.talk(&mut part);

    assert_eq!(
        part.heard.switched,
        ["Second", "First", "begins", "1", "0", "ends"]
    );
}

#[test]
fn windows_are_seen_in_the_list_as_large_as_fits_and_leave_it_with_the_list() {
    let mut desk = Desk::new();

    let mut program = desk.enter();
    let mut part = desk.let_in(PART);

    let _panes = ["First", "Second"].map(|name| program.named(&mut desk, name));
    let switching = part.global::<VdeShellV1>().get_switching(&part.handle, ());

    desk.talk(&mut part);
    desk.shell.switch_windows(false);

    let before = desk.areas().len();
    let list = part.shown_part(&mut desk, listed);

    switching.show(1, 50, 40, 200, 100);
    desk.talk(&mut part);

    let areas = desk.areas();
    let (list_lies, seen) = (areas[before], areas[before + 1]);

    assert_eq!(areas.len(), before + 2);
    assert!(seen.size.width <= 200 && seen.size.height <= 100);
    assert!(seen.size.width == 200 || seen.size.height == 100);
    assert!(seen.origin.x >= list_lies.origin.x + 50);
    assert!(seen.origin.y >= list_lies.origin.y + 40);

    desk.shell.stop_switching(true);
    list.raw.destroy();
    desk.talk(&mut part);

    assert_eq!(desk.areas().len(), before);
}

pub fn listed(
    shell: &VdeShellV1,
    surface: &WlSurface,
    _: &WlOutput,
    handle: &QueueHandle<Heard>,
) -> VdeShellSurfaceV1 {
    shell.get_list(surface, None, handle, ())
}
