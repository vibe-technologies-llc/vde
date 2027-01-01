use std::time::Duration;

use vde_input::Input;
use vde_protocol::client::vde_window_v1::State;
use wayland_client::{Connection, Dispatch, QueueHandle};
use wayland_protocols::xdg::shell::client::xdg_wm_base::{self, XdgWmBase};

use super::{Desk, Heard, LETTER, Program, watcher::watching};

impl Dispatch<XdgWmBase, ()> for Heard {
    fn event(
        heard: &mut Self,
        base: &XdgWmBase,
        event: xdg_wm_base::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_wm_base::Event::Ping { serial } = event {
            heard.pings.push((base.clone(), serial));
        }
    }
}

impl Program {
    pub fn answers(&mut self, desk: &mut Desk) {
        for (base, serial) in self.heard.pings.drain(..) {
            base.pong(serial);
        }

        desk.talk(self);
    }
}

pub fn types_a_letter(desk: &mut Desk, at: u64) {
    desk.shell.time_is(Duration::from_secs(at));
    desk.shell.hear(
        Input::Key {
            code: LETTER,
            is_pressed: true,
        },
        Duration::from_secs(at),
    );
}

pub fn are_hung(panel: &Program) -> Vec<bool> {
    panel
        .heard
        .windows
        .iter()
        .map(super::watcher::Told::is_hung)
        .collect()
}

#[test]
fn a_program_that_leaves_what_is_typed_unanswered_is_hung_until_it_answers() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    program.seat();
    desk.talk(&mut program);

    let mut panel = watching(&mut desk);
    let _pane = program.named(&mut desk, "Only");

    types_a_letter(&mut desk, 100);
    types_a_letter(&mut desk, 103);
    desk.talk(&mut program);

    assert_eq!(program.heard.pings.len(), 1);
    assert_eq!(desk.shell.has_to_look_at(), Some(Duration::from_secs(106)));

    desk.shell.time_is(Duration::from_secs(105));
    desk.talk(&mut panel);

    assert_eq!(are_hung(&panel), [false]);

    desk.shell.time_is(Duration::from_secs(106));
    desk.talk(&mut panel);

    assert_eq!(are_hung(&panel), [true]);
    assert_eq!(panel.told(), [("Only", State::Active)]);
    assert_eq!(desk.shell.has_to_look_at(), None);

    let (base, serial) = program.heard.pings.pop().unwrap();

    base.pong(serial);
    desk.talk(&mut program);
    desk.talk(&mut panel);

    assert_eq!(are_hung(&panel), [false]);
}

#[test]
fn a_hung_program_is_told_no_more_of_the_mouse_until_it_answers() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    program.seat();
    desk.talk(&mut program);

    let _pane = program.opened(&mut desk, 300, 200);
    let area = desk.areas()[0];

    let heard_moves = |desk: &mut Desk, program: &mut Program| {
        program.heard.pointed.clear();
        desk.point_at(area.origin.x + 20, area.origin.y + 20);
        desk.point_at(area.origin.x + 40, area.origin.y + 40);
        desk.talk(program);
        program.heard.pointed.len()
    };

    assert_ne!(heard_moves(&mut desk, &mut program), 0);

    types_a_letter(&mut desk, 100);
    desk.talk(&mut program);
    desk.shell.time_is(Duration::from_secs(106));

    assert_eq!(heard_moves(&mut desk, &mut program), 0);

    let (base, serial) = program.heard.pings.pop().unwrap();

    base.pong(serial);
    desk.talk(&mut program);

    assert_ne!(heard_moves(&mut desk, &mut program), 0);
}
