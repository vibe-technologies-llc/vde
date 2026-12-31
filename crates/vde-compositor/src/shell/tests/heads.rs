use vde_core::{Point, Rect, Scale, Size, Turn};
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, WEnum, delegate_noop, event_created_child,
    protocol::wl_output::Transform,
};
use wayland_protocols_wlr::output_management::v1::client::{
    zwlr_output_configuration_head_v1::ZwlrOutputConfigurationHeadV1,
    zwlr_output_configuration_v1::{self, ZwlrOutputConfigurationV1},
    zwlr_output_head_v1::{self, AdaptiveSyncState, ZwlrOutputHeadV1},
    zwlr_output_manager_v1::{self, ZwlrOutputManagerV1},
    zwlr_output_mode_v1::{self, ZwlrOutputModeV1},
};

use super::{Desk, Heard, Program, screen};
use crate::shell::{Head, HeadMode, HeadShown};

const FAST: HeadMode = HeadMode {
    size: Size {
        width: 1000,
        height: 800,
    },
    millihertz: 144_000,
};
const SLOW: HeadMode = HeadMode {
    millihertz: 60_000,
    ..FAST
};

#[derive(Debug, Default)]
pub struct Managed {
    pub heads: Vec<ZwlrOutputHeadV1>,
    pub modes: Vec<ZwlrOutputModeV1>,
    refreshes: Vec<i32>,
    places: Vec<(i32, i32)>,
    is_on: Vec<bool>,
    vary: Vec<bool>,
    pub finished: usize,
    pub serial: u32,
    pub ended: Vec<&'static str>,
}

impl Dispatch<ZwlrOutputManagerV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &ZwlrOutputManagerV1,
        event: zwlr_output_manager_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_output_manager_v1::Event::Head { head } => heard.managed.heads.push(head),
            zwlr_output_manager_v1::Event::Done { serial } => heard.managed.serial = serial,
            zwlr_output_manager_v1::Event::Finished => heard.over.push("arranging"),
            _ => {}
        }
    }

    event_created_child!(Heard, ZwlrOutputManagerV1, [
        zwlr_output_manager_v1::EVT_HEAD_OPCODE => (ZwlrOutputHeadV1, ()),
    ]);
}

impl Dispatch<ZwlrOutputHeadV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &ZwlrOutputHeadV1,
        event: zwlr_output_head_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let managed = &mut heard.managed;

        match event {
            zwlr_output_head_v1::Event::Mode { mode } => managed.modes.push(mode),
            zwlr_output_head_v1::Event::Position { x, y } => managed.places.push((x, y)),
            zwlr_output_head_v1::Event::Enabled { enabled } => managed.is_on.push(enabled != 0),
            zwlr_output_head_v1::Event::AdaptiveSync {
                state: WEnum::Value(state),
            } => managed.vary.push(state == AdaptiveSyncState::Enabled),

            zwlr_output_head_v1::Event::Finished => managed.finished += 1,
            _ => {}
        }
    }

    event_created_child!(Heard, ZwlrOutputHeadV1, [
        zwlr_output_head_v1::EVT_MODE_OPCODE => (ZwlrOutputModeV1, ()),
    ]);
}

impl Dispatch<ZwlrOutputModeV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &ZwlrOutputModeV1,
        event: zwlr_output_mode_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zwlr_output_mode_v1::Event::Refresh { refresh } = event {
            heard.managed.refreshes.push(refresh);
        }
    }
}

impl Dispatch<ZwlrOutputConfigurationV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &ZwlrOutputConfigurationV1,
        event: zwlr_output_configuration_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        heard.managed.ended.push(match event {
            zwlr_output_configuration_v1::Event::Succeeded => "succeeded",
            zwlr_output_configuration_v1::Event::Failed => "failed",
            _ => "cancelled",
        });
    }
}

delegate_noop!(Heard: ZwlrOutputConfigurationHeadV1);

pub fn head(name: &str, is_on: bool) -> Head {
    Head {
        name: name.to_owned(),
        model: None,
        millimetres: Size::default(),
        modes: vec![SLOW, FAST],
        shown: is_on.then_some(HeadShown {
            mode: 1,
            turned: Turn::Upright,
            scale: Scale::ONE,
            varies: None,
        }),
    }
}

pub fn managed(desk: &mut Desk, heads: Vec<Head>) -> (Program, ZwlrOutputManagerV1) {
    let mut program = desk.enter();

    desk.shell.knows_the_heads(heads);

    let manager = program.global();

    desk.talk(&mut program);
    (program, manager)
}

#[test]
fn every_screen_is_listed_with_its_modes_even_one_that_is_off() {
    let mut desk = Desk::new();

    let (mut program, _manager) = managed(&mut desk, vec![head("DP-1", true), head("DP-2", false)]);

    assert_eq!(
        program.heard.managed.refreshes,
        [60_000, 144_000, 60_000, 144_000]
    );
    assert_eq!(program.heard.managed.is_on, [true, false]);
    assert_eq!(program.heard.managed.places, [(0, 0)]);

    desk.shell.knows_the_heads(vec![head("DP-1", true)]);
    desk.talk(&mut program);

    assert_eq!(program.heard.managed.finished, 1);
    assert_eq!(program.heard.managed.heads.len(), 2);
}

#[test]
fn whether_the_refresh_varies_is_told_only_of_a_screen_that_can() {
    let mut desk = Desk::new();

    let heads = [None, Some(false), Some(true)].map(|varies| {
        let mut head = head("DP-1", true);

        head.shown = head.shown.map(|shown| HeadShown { varies, ..shown });
        head
    });

    let (program, _manager) = managed(&mut desk, heads.into());

    assert_eq!(program.heard.managed.vary, [false, true]);
}

#[test]
fn a_program_arranges_the_screens_and_is_told_how_it_went() {
    let mut desk = Desk::new();

    let (mut program, manager) = managed(&mut desk, vec![head("DP-1", true)]);
    let ask = |program: &Program, serial: u32| {
        let asked = manager.create_configuration(serial, &program.handle, ());
        let wish = asked.enable_head(&program.heard.managed.heads[0], &program.handle, ());

        wish.set_mode(&program.heard.managed.modes[0]);
        wish.set_position(-300, 20);
        wish.set_transform(Transform::_90);
        asked.apply();
    };
    let serial = program.heard.managed.serial;

    ask(&program, serial);
    desk.talk(&mut program);

    let [wished] = desk.shell.wished_heads().try_into().unwrap();
    let (name, wish) = &wished.heads[0];

    assert_eq!(name, "DP-1");
    assert_eq!(wish.mode, Some(SLOW));
    assert_eq!(wish.at, Some(Point { x: -300, y: 20 }));
    assert_eq!(wish.turned, Some(Turn::Quarter));

    wished.was_done(true);

    ask(&program, serial + 100);
    desk.talk(&mut program);

    assert!(desk.shell.wished_heads().is_empty());
    assert_eq!(program.heard.managed.ended, ["succeeded", "cancelled"]);
}

#[test]
fn nobody_turns_every_screen_off() {
    let mut desk = Desk::new();

    let (mut program, manager) = managed(&mut desk, vec![head("DP-1", true)]);

    let asked = manager.create_configuration(program.heard.managed.serial, &program.handle, ());

    asked.disable_head(&program.heard.managed.heads[0]);
    asked.apply();
    desk.talk(&mut program);

    assert_eq!(program.heard.managed.ended, ["failed"]);
}

#[test]
fn a_screen_left_out_is_a_fault() {
    let mut desk = Desk::new();

    let (mut program, manager) = managed(&mut desk, vec![head("DP-1", true), head("DP-2", true)]);

    let asked = manager.create_configuration(program.heard.managed.serial, &program.handle, ());

    asked.enable_head(&program.heard.managed.heads[0], &program.handle, ());
    asked.apply();

    assert!(!desk.is_heard_by(&mut program));
    assert_eq!(
        program.fault(),
        Some((ZwlrOutputConfigurationV1::interface().name.to_owned(), 2))
    );
}

#[test]
fn screens_stand_where_the_settings_say_with_the_main_one_first() {
    let mut desk = Desk::new();
    let mut second = screen("DP-2", 1.0);

    second.is_main = true;
    second.stands = Some("below DP-1".parse().unwrap());
    desk.shell.show_on(vec![screen("DP-1", 1.0), second]);

    assert_eq!(
        desk.shell.area_of("DP-2"),
        Some(Rect::new(0, 800, 1000, 800))
    );
    assert_eq!(desk.shell.home().origin, Point { x: 0, y: 800 });
}
