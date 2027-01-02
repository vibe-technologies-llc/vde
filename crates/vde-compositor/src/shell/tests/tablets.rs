use std::{path::PathBuf, time::Duration};

use vde_config::DrawingTablet;
use vde_core::{Rect, Size};
use vde_input::{
    Abilities, About, Buttons, Gesture, Input, Pad, PadShape, PadSide, Pen, Tablet, TabletDevice,
    TabletId, Tool, ToolKind, Touch,
};
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, WEnum, event_created_child,
    protocol::{wl_output::WlOutput, wl_seat::WlSeat},
};
use wayland_protocols::wp::tablet::zv2::client::{
    zwp_tablet_manager_v2::ZwpTabletManagerV2,
    zwp_tablet_pad_dial_v2::{self, ZwpTabletPadDialV2},
    zwp_tablet_pad_group_v2::{self, ZwpTabletPadGroupV2},
    zwp_tablet_pad_ring_v2::{self, ZwpTabletPadRingV2},
    zwp_tablet_pad_strip_v2::{self, ZwpTabletPadStripV2},
    zwp_tablet_pad_v2::{self, ZwpTabletPadV2},
    zwp_tablet_seat_v2::{self, ZwpTabletSeatV2},
    zwp_tablet_tool_v2::{self, ZwpTabletToolV2},
    zwp_tablet_v2::{self, ZwpTabletV2},
};

use super::{Crossed, Desk, Heard, LEFT, Look, Pointed, Program, screen};
use crate::shell::{Shown, Stale};

const RIGHT: u16 = 0x111;
const STYLUS: u16 = 0x14b;
const TABLET: TabletId = TabletId(1);
const PAD: TabletId = TabletId(2);
const PEN: Tool = Tool {
    kind: ToolKind::Pen,
    serial: 0x1234,
    hardware_id: 0x802,
    can: Abilities {
        pressure: true,
        distance: true,
        tilt: true,
        rotation: false,
        slider: false,
        wheel: false,
    },
};

#[derive(Clone, Debug, PartialEq)]
pub enum Drawn {
    Tablet,
    Name(String),
    Id(u32, u32),
    Path(String),
    Tool,
    Type(u32),
    Serial(u32),
    Hardware(u32),
    Capability(u32),
    Described,
    Removed(&'static str),
    Entered,
    Left,
    Down,
    Up,
    Motion(f64, f64),
    Pressure(u32),
    Distance(u32),
    Tilt(f64, f64),
    Button(u32, bool),
    Frame(u32),
    PadAdded,
    Group,
    GroupButtons(Vec<u32>),
    Ring,
    Strip,
    Dial,
    Modes(u32),
    PadButtons(u32),
    PadEntered,
    PadLeft,
    Mode(u32),
    PadButton(u32, bool),
    Finger,
    Angle(f64),
    Position(u32),
    Stopped,
    Delta(i32),
    PartFrame,
}

#[derive(Default)]
pub struct Notes {
    drawn: Vec<Drawn>,
    tools: Vec<ZwpTabletToolV2>,
    pads: Vec<ZwpTabletPadV2>,
    rings: Vec<ZwpTabletPadRingV2>,
    entry: u32,
}

impl Dispatch<ZwpTabletManagerV2, ()> for Heard {
    fn event(
        _: &mut Self,
        _: &ZwpTabletManagerV2,
        _: <ZwpTabletManagerV2 as Proxy>::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwpTabletSeatV2, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &ZwpTabletSeatV2,
        event: zwp_tablet_seat_v2::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let drawn = match event {
            zwp_tablet_seat_v2::Event::TabletAdded { .. } => Drawn::Tablet,

            zwp_tablet_seat_v2::Event::ToolAdded { id } => {
                heard.pen.tools.push(id);
                Drawn::Tool
            }

            zwp_tablet_seat_v2::Event::PadAdded { id } => {
                heard.pen.pads.push(id);
                Drawn::PadAdded
            }

            _ => return,
        };

        heard.pen.drawn.push(drawn);
    }

    event_created_child!(Self, ZwpTabletSeatV2, [
        zwp_tablet_seat_v2::EVT_TABLET_ADDED_OPCODE => (ZwpTabletV2, ()),
        zwp_tablet_seat_v2::EVT_TOOL_ADDED_OPCODE => (ZwpTabletToolV2, ()),
        zwp_tablet_seat_v2::EVT_PAD_ADDED_OPCODE => (ZwpTabletPadV2, ()),
    ]);
}

impl Dispatch<ZwpTabletV2, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &ZwpTabletV2,
        event: zwp_tablet_v2::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        heard.pen.drawn.push(match event {
            zwp_tablet_v2::Event::Name { name } => Drawn::Name(name),
            zwp_tablet_v2::Event::Id { vid, pid } => Drawn::Id(vid, pid),
            zwp_tablet_v2::Event::Path { path } => Drawn::Path(path),
            zwp_tablet_v2::Event::Done => Drawn::Described,
            zwp_tablet_v2::Event::Removed => Drawn::Removed("tablet"),
            _ => return,
        });
    }
}

impl Dispatch<ZwpTabletToolV2, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &ZwpTabletToolV2,
        event: zwp_tablet_tool_v2::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        heard.pen.drawn.push(match event {
            zwp_tablet_tool_v2::Event::Type {
                tool_type: WEnum::Value(kind),
            } => Drawn::Type(kind.into()),
            zwp_tablet_tool_v2::Event::HardwareSerial {
                hardware_serial_lo, ..
            } => Drawn::Serial(hardware_serial_lo),

            zwp_tablet_tool_v2::Event::HardwareIdWacom { hardware_id_lo, .. } => {
                Drawn::Hardware(hardware_id_lo)
            }

            zwp_tablet_tool_v2::Event::Capability {
                capability: WEnum::Value(capability),
            } => Drawn::Capability(capability.into()),
            zwp_tablet_tool_v2::Event::Done => Drawn::Described,
            zwp_tablet_tool_v2::Event::Removed => Drawn::Removed("tool"),

            zwp_tablet_tool_v2::Event::ProximityIn { serial, .. } => {
                heard.pen.entry = serial;
                Drawn::Entered
            }

            zwp_tablet_tool_v2::Event::ProximityOut => Drawn::Left,
            zwp_tablet_tool_v2::Event::Down { .. } => Drawn::Down,
            zwp_tablet_tool_v2::Event::Up => Drawn::Up,
            zwp_tablet_tool_v2::Event::Motion { x, y } => Drawn::Motion(x, y),
            zwp_tablet_tool_v2::Event::Pressure { pressure } => Drawn::Pressure(pressure),
            zwp_tablet_tool_v2::Event::Distance { distance } => Drawn::Distance(distance),
            zwp_tablet_tool_v2::Event::Tilt { tilt_x, tilt_y } => Drawn::Tilt(tilt_x, tilt_y),
            zwp_tablet_tool_v2::Event::Button { button, state, .. } => Drawn::Button(
                button,
                state == WEnum::Value(zwp_tablet_tool_v2::ButtonState::Pressed),
            ),
            zwp_tablet_tool_v2::Event::Frame { time } => Drawn::Frame(time),
            _ => return,
        });
    }
}

impl Dispatch<ZwpTabletPadV2, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &ZwpTabletPadV2,
        event: zwp_tablet_pad_v2::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        heard.pen.drawn.push(match event {
            zwp_tablet_pad_v2::Event::Group { .. } => Drawn::Group,
            zwp_tablet_pad_v2::Event::Path { path } => Drawn::Path(path),
            zwp_tablet_pad_v2::Event::Buttons { buttons } => Drawn::PadButtons(buttons),
            zwp_tablet_pad_v2::Event::Done => Drawn::Described,
            zwp_tablet_pad_v2::Event::Enter { .. } => Drawn::PadEntered,
            zwp_tablet_pad_v2::Event::Leave { .. } => Drawn::PadLeft,
            zwp_tablet_pad_v2::Event::Button { button, state, .. } => Drawn::PadButton(
                button,
                state == WEnum::Value(zwp_tablet_pad_v2::ButtonState::Pressed),
            ),
            zwp_tablet_pad_v2::Event::Removed => Drawn::Removed("pad"),
            _ => return,
        });
    }

    event_created_child!(Self, ZwpTabletPadV2, [
        zwp_tablet_pad_v2::EVT_GROUP_OPCODE => (ZwpTabletPadGroupV2, ()),
    ]);
}

impl Dispatch<ZwpTabletPadGroupV2, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &ZwpTabletPadGroupV2,
        event: zwp_tablet_pad_group_v2::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let drawn = match event {
            zwp_tablet_pad_group_v2::Event::Buttons { buttons } => Drawn::GroupButtons(
                buttons
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|number| u32::from_ne_bytes(*number))
                    .collect(),
            ),

            zwp_tablet_pad_group_v2::Event::Ring { ring } => {
                heard.pen.rings.push(ring);
                Drawn::Ring
            }

            zwp_tablet_pad_group_v2::Event::Strip { .. } => Drawn::Strip,
            zwp_tablet_pad_group_v2::Event::Dial { .. } => Drawn::Dial,
            zwp_tablet_pad_group_v2::Event::Modes { modes } => Drawn::Modes(modes),

            zwp_tablet_pad_group_v2::Event::ModeSwitch { mode, serial, .. } => {
                heard.pen.entry = serial;
                Drawn::Mode(mode)
            }

            _ => return,
        };

        heard.pen.drawn.push(drawn);
    }

    event_created_child!(Self, ZwpTabletPadGroupV2, [
        zwp_tablet_pad_group_v2::EVT_RING_OPCODE => (ZwpTabletPadRingV2, ()),
        zwp_tablet_pad_group_v2::EVT_STRIP_OPCODE => (ZwpTabletPadStripV2, ()),
        zwp_tablet_pad_group_v2::EVT_DIAL_OPCODE => (ZwpTabletPadDialV2, ()),
    ]);
}

impl Dispatch<ZwpTabletPadRingV2, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &ZwpTabletPadRingV2,
        event: zwp_tablet_pad_ring_v2::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        heard.pen.drawn.push(match event {
            zwp_tablet_pad_ring_v2::Event::Source { .. } => Drawn::Finger,
            zwp_tablet_pad_ring_v2::Event::Angle { degrees } => Drawn::Angle(degrees),
            zwp_tablet_pad_ring_v2::Event::Stop => Drawn::Stopped,
            zwp_tablet_pad_ring_v2::Event::Frame { .. } => Drawn::PartFrame,
            _ => return,
        });
    }
}

impl Dispatch<ZwpTabletPadStripV2, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &ZwpTabletPadStripV2,
        event: zwp_tablet_pad_strip_v2::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        heard.pen.drawn.push(match event {
            zwp_tablet_pad_strip_v2::Event::Source { .. } => Drawn::Finger,
            zwp_tablet_pad_strip_v2::Event::Position { position } => Drawn::Position(position),
            zwp_tablet_pad_strip_v2::Event::Stop => Drawn::Stopped,
            zwp_tablet_pad_strip_v2::Event::Frame { .. } => Drawn::PartFrame,
            _ => return,
        });
    }
}

impl Dispatch<ZwpTabletPadDialV2, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &ZwpTabletPadDialV2,
        event: zwp_tablet_pad_dial_v2::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        heard.pen.drawn.push(match event {
            zwp_tablet_pad_dial_v2::Event::Delta { value120 } => Drawn::Delta(value120),
            zwp_tablet_pad_dial_v2::Event::Frame { .. } => Drawn::PartFrame,
            _ => return,
        });
    }
}

fn about(id: TabletId, name: &str) -> About {
    About {
        id,
        name: name.to_owned(),
        bus: 3,
        vendor: 0x56a,
        product: 0x357,
        group: "usb-1".to_owned(),
        path: Some(PathBuf::from("/dev/input/made-up")),
    }
}

fn tablet(id: TabletId, is_a_screen: bool, millimetres: (f64, f64)) -> TabletDevice {
    TabletDevice::Tablet(Tablet {
        about: about(id, "A tablet"),
        is_a_screen,
        millimetres: Some(millimetres),
    })
}

fn pad() -> TabletDevice {
    TabletDevice::Pad(PadShape {
        about: about(PAD, "Its pad"),
        buttons: 3,
        rings: 1,
        strips: 1,
        dials: 1,
        sides: vec![PadSide { modes: 2, mode: 0 }],
    })
}

pub(super) fn pen((x, y): (i32, i32)) -> Pen {
    Pen {
        tablet: TABLET,
        tool: PEN,
        at: Duration::from_millis(5),
        is_near: true,
        is_down: false,
        across: f64::from(x) / 1000.0,
        down: f64::from(y) / 800.0,
        pressure: 0,
        distance: 900,
        tilt: (0.0, 0.0),
        rotation: None,
        slider: 0,
        turned: 0,
        buttons: Buttons::default(),
    }
}

pub(super) fn touching(at: (i32, i32)) -> Pen {
    Pen {
        is_down: true,
        pressure: 30000,
        distance: 0,
        ..pen(at)
    }
}

fn gone(at: (i32, i32)) -> Pen {
    Pen {
        is_near: false,
        ..pen(at)
    }
}

impl Desk {
    pub(super) fn draws(&mut self, pen: Pen) {
        self.hear(Input::Pen(pen));
    }

    pub(super) fn has_a_tablet(&mut self) {
        self.shell
            .a_tablet_comes(tablet(TABLET, false, (200.0, 125.0)));
    }
}

impl Program {
    pub(super) fn knows_tablets(&self) -> ZwpTabletSeatV2 {
        self.global::<ZwpTabletManagerV2>().get_tablet_seat(
            &self.global::<WlSeat>(),
            &self.handle,
            (),
        )
    }

    fn of_the_pen(&mut self) -> Vec<Drawn> {
        std::mem::take(&mut self.heard.pen.drawn)
    }
}

fn drawing(desk: &mut Desk) -> (Program, super::Pane) {
    desk.has_a_tablet();

    let mut program = desk.enter();

    let _seat = program.knows_tablets();
    let _pointer = program.seat();
    let pane = program.opened(desk, 200, 100);

    program.of_the_pen();
    program.heard.pointed.clear();
    (program, pane)
}

#[test]
fn a_program_is_told_of_every_tablet_and_of_a_pen_once_it_comes_near() {
    let mut desk = Desk::new();

    desk.has_a_tablet();

    let mut program = desk.enter();

    let _seat = program.knows_tablets();

    desk.talk(&mut program);

    assert_eq!(
        program.of_the_pen(),
        [
            Drawn::Tablet,
            Drawn::Name("A tablet".to_owned()),
            Drawn::Id(0x56a, 0x357),
            Drawn::Path("/dev/input/made-up".to_owned()),
            Drawn::Described,
        ]
    );

    desk.draws(pen((10, 10)));
    desk.talk(&mut program);

    assert_eq!(
        program.of_the_pen(),
        [
            Drawn::Tool,
            Drawn::Type(0x140),
            Drawn::Serial(0x1234),
            Drawn::Hardware(0x802),
            Drawn::Capability(1),
            Drawn::Capability(2),
            Drawn::Capability(3),
            Drawn::Described,
        ]
    );

    let mut later = desk.enter();

    let _seat = later.knows_tablets();

    desk.talk(&mut later);

    assert_eq!(later.of_the_pen().len(), 13);
}

#[test]
fn the_program_below_the_pen_hears_each_report_as_a_frame_of_its_own_time() {
    let mut desk = Desk::new();

    let (mut program, _pane) = drawing(&mut desk);

    desk.draws(pen((410, 360)));
    desk.draws(Pen {
        at: Duration::from_millis(9),
        tilt: (12.0, -3.0),
        ..touching((410, 360))
    });
    desk.draws(Pen {
        at: Duration::from_millis(11),
        pressure: 40000,
        tilt: (12.0, -3.0),
        ..touching((420, 370))
    });
    desk.draws(Pen {
        at: Duration::from_millis(13),
        tilt: (12.0, -3.0),
        ..pen((420, 370))
    });
    desk.talk(&mut program);

    let drawn: Vec<Drawn> = program
        .of_the_pen()
        .into_iter()
        .skip_while(|drawn| *drawn != Drawn::Entered)
        .collect();

    assert_eq!(
        drawn,
        [
            Drawn::Entered,
            Drawn::Motion(10.0, 10.0),
            Drawn::Pressure(0),
            Drawn::Distance(900),
            Drawn::Tilt(0.0, 0.0),
            Drawn::Frame(5),
            Drawn::Pressure(30000),
            Drawn::Distance(0),
            Drawn::Tilt(12.0, -3.0),
            Drawn::Down,
            Drawn::Frame(9),
            Drawn::Motion(20.0, 20.0),
            Drawn::Pressure(40000),
            Drawn::Frame(11),
            Drawn::Pressure(0),
            Drawn::Distance(900),
            Drawn::Up,
            Drawn::Frame(13),
        ]
    );
    assert!(
        program
            .heard
            .pointed
            .iter()
            .all(|pointed| !matches!(pointed, Pointed::Button { .. } | Pointed::Motion { .. }))
    );
}

#[test]
fn a_tip_held_down_keeps_the_pen_on_the_program_it_began_on() {
    let mut desk = Desk::new();

    let (mut program, _pane) = drawing(&mut desk);

    desk.draws(pen((410, 360)));
    desk.draws(touching((410, 360)));
    desk.draws(touching((10, 20)));
    desk.talk(&mut program);

    let held = program.of_the_pen();

    assert!(held.contains(&Drawn::Motion(-390.0, -330.0)), "{held:?}");
    assert!(!held.contains(&Drawn::Left), "{held:?}");

    desk.draws(pen((10, 20)));
    desk.draws(pen((11, 20)));
    desk.talk(&mut program);

    let let_go = program.of_the_pen();

    assert!(let_go.contains(&Drawn::Up), "{let_go:?}");
    assert_eq!(let_go.iter().rev().nth(1), Some(&Drawn::Left), "{let_go:?}");
}

#[test]
fn a_pen_that_goes_away_lets_go_and_leaves_the_pointer_where_it_was() {
    let mut desk = Desk::new();

    let (mut program, _pane) = drawing(&mut desk);

    desk.draws(Pen {
        buttons: Buttons::default().with(STYLUS, true),
        ..touching((410, 360))
    });
    desk.talk(&mut program);

    let came = program.of_the_pen();

    assert!(came.contains(&Drawn::Down), "{came:?}");
    assert!(
        came.contains(&Drawn::Button(STYLUS.into(), true)),
        "{came:?}"
    );

    desk.draws(gone((410, 360)));
    desk.talk(&mut program);

    assert_eq!(
        program.of_the_pen(),
        [
            Drawn::Button(STYLUS.into(), false),
            Drawn::Up,
            Drawn::Left,
            Drawn::Frame(5),
        ]
    );
    assert!(program.heard.pointed.ends_with(&[
        Pointed::Enter { x: 10.0, y: 10.0 },
        Pointed::Motion { x: 10.0, y: 10.0 },
    ]));
}

#[test]
fn a_program_that_knows_no_tablets_hears_the_pen_as_its_pointer_with_its_button_as_the_right_one() {
    let mut desk = Desk::new();

    desk.has_a_tablet();

    let mut program = desk.enter();

    let _pointer = program.seat();
    let _pane = program.opened(&mut desk, 200, 100);
    let button = |code: u16, is_pressed| Pointed::Button {
        code: code.into(),
        is_pressed,
    };
    let pressing = Buttons::default().with(STYLUS, true);

    program.heard.pointed.clear();
    desk.draws(pen((410, 360)));
    desk.draws(touching((410, 360)));
    desk.draws(touching((430, 370)));
    desk.draws(pen((430, 370)));
    desk.draws(Pen {
        buttons: pressing,
        ..pen((430, 370))
    });
    desk.draws(pen((430, 370)));
    desk.talk(&mut program);

    assert_eq!(
        program.heard.pointed,
        [
            Pointed::Enter { x: 10.0, y: 10.0 },
            Pointed::Motion { x: 10.0, y: 10.0 },
            button(LEFT, true),
            Pointed::Motion { x: 30.0, y: 20.0 },
            button(LEFT, false),
            button(RIGHT, true),
            button(RIGHT, false),
        ]
    );
    assert!(!desk.shell.seat.is_pressed());
}

#[test]
fn a_window_that_asks_to_be_moved_is_moved_by_the_pen_on_it() {
    let mut desk = Desk::new();

    let (mut program, pane) = drawing(&mut desk);

    desk.draws(touching((410, 360)));
    pane.toplevel._move(&program.global(), 0);
    desk.talk(&mut program);

    let taken = program.of_the_pen();

    assert_eq!(
        taken[taken.len() - 3..],
        [Drawn::Up, Drawn::Left, Drawn::Frame(0)]
    );

    desk.draws(touching((310, 380)));

    assert_eq!(desk.areas(), [Rect::new(300, 370, 200, 100)]);

    desk.draws(pen((310, 380)));
    desk.draws(pen((10, 10)));

    assert_eq!(desk.areas(), [Rect::new(300, 370, 200, 100)]);
    assert!(!desk.shell.seat.is_pressed());
}

#[test]
fn a_menu_closes_when_the_pen_touches_beside_it() {
    let mut desk = Desk::new();

    let (mut program, pane) = drawing(&mut desk);

    let _menu = program.opened_menu(&mut desk, &pane.shell, true);

    desk.draws(touching((10, 20)));
    desk.talk(&mut program);

    assert_eq!(program.heard.dismissed, 1);
}

#[test]
fn the_pen_has_the_cursor_its_program_gives_it_until_the_mouse_is_moved() {
    let mut desk = Desk::new();

    let (mut program, _pane) = drawing(&mut desk);

    desk.draws(pen((410, 360)));
    desk.talk(&mut program);

    assert_eq!(desk.shell.pointer().unwrap().look, Look::ARROW);

    let cursor = program.surface();

    program.heard.pen.tools[0].set_cursor(program.heard.pen.entry, Some(&cursor), 3, 4);
    desk.talk(&mut program);

    let look = desk.shell.pointer().unwrap().look;

    assert!(
        matches!(look, Look::Surface { tip, .. } if (tip.x, tip.y) == (3, 4)),
        "{look:?}"
    );

    desk.point_at(420, 360);
    desk.talk(&mut program);

    assert_eq!(desk.shell.pointer().unwrap().look, Look::ARROW);
    assert!(program.heard.pointed.ends_with(&[
        Pointed::Enter { x: 10.0, y: 10.0 },
        Pointed::Motion { x: 10.0, y: 10.0 },
        Pointed::Motion { x: 20.0, y: 10.0 },
    ]));

    desk.draws(pen((411, 360)));
    desk.talk(&mut program);

    assert_eq!(desk.shell.pointer().unwrap().look, look);
    assert_eq!(program.heard.pointed.last(), Some(&Pointed::Leave));
}

#[test]
fn a_new_picture_of_the_cursor_of_a_pen_makes_nothing_stale_and_counts_as_a_move() {
    let mut desk = Desk::new();

    let (mut program, _pane) = drawing(&mut desk);

    desk.draws(pen((410, 360)));
    desk.talk(&mut program);

    let cursor = program.surface();
    let _output: WlOutput = program.global();

    desk.shell.was_stale(Duration::ZERO);
    desk.shell.has_the_pointer_moved();
    desk.talk(&mut program);
    program.heard.crossed.clear();

    program.heard.pen.tools[0].set_cursor(program.heard.pen.entry, Some(&cursor), 3, 4);
    desk.talk(&mut program);

    assert_eq!(desk.shell.was_stale(Duration::ZERO), Stale::Nowhere);
    assert!(desk.shell.has_the_pointer_moved());
    assert_eq!(program.heard.crossed, [Crossed::Enter]);

    cursor.attach(Some(&program.buffer(8, 8)), 0, 0);
    cursor.commit();
    desk.talk(&mut program);

    assert_eq!(desk.shell.was_stale(Duration::ZERO), Stale::Nowhere);
    assert!(desk.shell.has_the_pointer_moved());
}

#[test]
fn a_cursor_of_a_pen_is_no_surface_that_is_something_else() {
    let mut desk = Desk::new();

    let (mut program, pane) = drawing(&mut desk);

    desk.draws(pen((410, 360)));
    desk.talk(&mut program);
    program.heard.pen.tools[0].set_cursor(program.heard.pen.entry, Some(&pane.surface), 0, 0);

    assert!(!desk.is_heard_by(&mut program));
    assert_eq!(
        program.fault(),
        Some((ZwpTabletToolV2::interface().name.to_owned(), 0))
    );
}

#[test]
fn a_window_that_goes_from_below_a_still_pen_takes_the_pen_with_it() {
    let mut desk = Desk::new();

    let (mut program, pane) = drawing(&mut desk);

    desk.draws(pen((410, 360)));
    desk.talk(&mut program);
    program.of_the_pen();

    pane.toplevel.destroy();
    pane.shell.destroy();
    pane.surface.destroy();
    desk.talk(&mut program);
    desk.shell.was_stale(Duration::from_millis(30));
    desk.talk(&mut program);

    assert_eq!(program.of_the_pen(), [Drawn::Left, Drawn::Frame(30)]);
}

#[test]
fn a_pen_display_reaches_its_own_screen_and_a_tablet_without_one_all_of_them() {
    let mut desk = Desk::new();
    let sized = |name, width, height| Shown {
        millimetres: Size { width, height },
        ..screen(name, 1.0)
    };

    desk.shell
        .show_on(vec![sized("eDP-1", 310, 170), sized("DP-1", 480, 270)]);
    desk.shell
        .a_tablet_comes(tablet(TABLET, true, (476.0, 268.0)));

    let place = |desk: &mut Desk, tablet| {
        desk.draws(Pen {
            tablet,
            ..pen((500, 400))
        });

        let at = desk.shell.pointer().unwrap().at;

        desk.draws(Pen {
            tablet,
            ..gone((500, 400))
        });
        (at.x, at.y)
    };

    assert_eq!(place(&mut desk, TABLET), (500, 400));

    desk.shell
        .a_tablet_comes(tablet(TabletId(5), true, (900.0, 500.0)));

    assert_eq!(place(&mut desk, TabletId(5)), (1500, 400));

    desk.shell
        .a_tablet_comes(tablet(TabletId(6), false, (476.0, 268.0)));

    assert_eq!(place(&mut desk, TabletId(6)), (1000, 400));
}

fn drawn_at(desk: &mut Desk, at: (i32, i32)) -> (i32, i32) {
    desk.draws(pen(at));

    let at = desk.shell.pointer().unwrap().at;

    (at.x, at.y)
}

fn wishes(desk: &mut Desk, wished: DrawingTablet) {
    desk.shell
        .has_tablets(&[("A tablet".to_owned(), wished)].into());
}

#[test]
fn a_tablet_is_mapped_to_the_screen_and_by_the_part_that_were_chosen() {
    let mut desk = Desk::new();

    desk.shell
        .show_on(vec![screen("DP-1", 1.0), screen("DP-2", 1.0)]);
    desk.has_a_tablet();

    assert_eq!(drawn_at(&mut desk, (500, 400)), (1000, 400));

    let on_the_second = DrawingTablet {
        screen: Some("DP-2".to_owned()),
        ..DrawingTablet::default()
    };

    wishes(&mut desk, on_the_second.clone());

    assert_eq!(drawn_at(&mut desk, (500, 400)), (1500, 400));
    assert_eq!(drawn_at(&mut desk, (0, 0)), (1000, 0));
    assert_eq!(drawn_at(&mut desk, (1000, 800)), (1999, 799));
    assert_eq!(
        desk.shell
            .screen_answering(Input::Pen(pen((10, 10))))
            .unwrap(),
        "DP-2"
    );

    wishes(
        &mut desk,
        DrawingTablet {
            area_width: 0.5,
            area_across: 0.0,
            ..on_the_second.clone()
        },
    );

    assert_eq!(drawn_at(&mut desk, (250, 400)), (1500, 400));
    assert_eq!(drawn_at(&mut desk, (900, 400)), (1999, 400));

    wishes(
        &mut desk,
        DrawingTablet {
            screen: Some("HDMI-1".to_owned()),
            ..on_the_second
        },
    );

    assert_eq!(drawn_at(&mut desk, (500, 400)), (1000, 400));
}

#[test]
fn what_was_drawn_keeps_its_aspect_ratio_where_that_was_chosen() {
    let mut desk = Desk::new();

    desk.shell
        .show_on(vec![screen("DP-1", 1.0), screen("DP-2", 1.0)]);
    wishes(
        &mut desk,
        DrawingTablet {
            keeps_its_proportions: true,
            ..DrawingTablet::default()
        },
    );
    desk.has_a_tablet();

    let (left, top) = drawn_at(&mut desk, (400, 400));
    let (right, _) = drawn_at(&mut desk, (600, 400));
    let (_, bottom) = drawn_at(&mut desk, (400, 480));
    let millimetres = (0.2 * 200.0, 0.1 * 125.0);

    let density = (
        f64::from(right - left) / millimetres.0,
        f64::from(bottom - top) / millimetres.1,
    );

    assert!((density.0 - density.1).abs() < 0.2, "{density:?}");
}

#[test]
fn a_pen_display_belongs_to_the_screen_that_was_chosen_for_it() {
    let mut desk = Desk::new();

    desk.shell
        .show_on(vec![screen("DP-1", 1.0), screen("eDP-1", 1.0)]);
    desk.shell
        .a_tablet_comes(tablet(TABLET, true, (476.0, 268.0)));

    assert_eq!(drawn_at(&mut desk, (500, 400)), (1500, 400));

    wishes(
        &mut desk,
        DrawingTablet {
            screen: Some("DP-1".to_owned()),
            area_width: 0.5,
            keeps_its_proportions: true,
            ..DrawingTablet::default()
        },
    );

    assert_eq!(drawn_at(&mut desk, (500, 400)), (500, 400));
}

#[test]
fn a_pad_with_a_mode_on_each_side_has_a_group_for_each_and_switches_only_one() {
    let mut desk = Desk::new();
    let two_sided = TabletDevice::Pad(PadShape {
        about: about(PAD, "Its pad"),
        buttons: 4,
        rings: 2,
        strips: 0,
        dials: 0,
        sides: vec![PadSide { modes: 3, mode: 1 }, PadSide { modes: 3, mode: 2 }],
    });

    desk.has_a_tablet();
    desk.shell.a_tablet_comes(two_sided);

    let mut program = desk.enter();

    let _seat = program.knows_tablets();

    desk.talk(&mut program);

    let groups: Vec<Drawn> = program
        .of_the_pen()
        .into_iter()
        .filter(|drawn| {
            matches!(
                drawn,
                Drawn::Group | Drawn::GroupButtons(_) | Drawn::Ring | Drawn::Modes(_)
            )
        })
        .collect();

    assert_eq!(
        groups,
        [
            Drawn::Group,
            Drawn::GroupButtons(vec![0, 1]),
            Drawn::Ring,
            Drawn::Modes(3),
            Drawn::Group,
            Drawn::GroupButtons(vec![2, 3]),
            Drawn::Ring,
            Drawn::Modes(3),
        ]
    );

    let _pane = program.opened(&mut desk, 200, 100);

    assert_eq!(
        program.of_the_pen(),
        [Drawn::PadEntered, Drawn::Mode(1), Drawn::Mode(2)]
    );

    for (number, mode) in [(0, 1), (2, 0), (3, 0), (1, 1)] {
        desk.hear(Input::Pad(Pad::Button {
            pad: PAD,
            at: Duration::from_millis(8),
            number,
            is_pressed: true,
            mode,
        }));
    }

    desk.talk(&mut program);

    assert_eq!(
        program.of_the_pen(),
        [
            Drawn::PadButton(0, true),
            Drawn::Mode(0),
            Drawn::PadButton(2, true),
            Drawn::PadButton(3, true),
            Drawn::PadButton(1, true),
        ]
    );
}

#[test]
fn a_hand_that_rests_on_the_touchpad_does_not_take_the_pointer_from_the_pen() {
    let mut desk = Desk::new();

    let (mut program, _pane) = drawing(&mut desk);

    desk.draws(touching((410, 360)));
    desk.talk(&mut program);
    program.of_the_pen();

    desk.hear(Input::Gesture(Gesture::HoldBegins { fingers: 1 }));
    desk.draws(touching((420, 360)));
    desk.talk(&mut program);

    assert!(matches!(
        program.of_the_pen()[..],
        [Drawn::Motion(..), Drawn::Frame(_)]
    ));
}

#[test]
fn an_unplugged_tablet_takes_its_pen_along_and_the_pad_is_told_to_go() {
    let mut desk = Desk::new();

    let (mut program, _pane) = drawing(&mut desk);

    desk.shell.a_tablet_comes(pad());
    desk.draws(pen((410, 360)));
    desk.talk(&mut program);
    program.of_the_pen();

    desk.shell.a_tablet_goes(TABLET);
    desk.shell.a_tablet_goes(PAD);
    desk.talk(&mut program);

    let gone: Vec<Drawn> = program
        .of_the_pen()
        .into_iter()
        .filter(|drawn| matches!(drawn, Drawn::Left | Drawn::Removed(_)))
        .collect();

    assert_eq!(
        gone,
        [
            Drawn::Left,
            Drawn::Removed("tool"),
            Drawn::Removed("tablet"),
            Drawn::Removed("pad"),
        ]
    );
}

#[test]
fn a_pad_is_of_whoever_is_typed_into_and_tells_its_buttons_rings_strips_dials_and_modes() {
    let mut desk = Desk::new();

    desk.has_a_tablet();
    desk.shell.a_tablet_comes(pad());

    let mut program = desk.enter();

    let _seat = program.knows_tablets();

    desk.talk(&mut program);

    let described: Vec<Drawn> = program
        .of_the_pen()
        .into_iter()
        .skip_while(|drawn| *drawn != Drawn::PadAdded)
        .collect();

    assert_eq!(
        described,
        [
            Drawn::PadAdded,
            Drawn::Group,
            Drawn::GroupButtons(vec![0, 1, 2]),
            Drawn::Ring,
            Drawn::Strip,
            Drawn::Dial,
            Drawn::Modes(2),
            Drawn::Path("/dev/input/made-up".to_owned()),
            Drawn::PadButtons(3),
            Drawn::Described,
        ]
    );

    let pane = program.opened(&mut desk, 200, 100);

    assert_eq!(program.of_the_pen(), [Drawn::PadEntered, Drawn::Mode(0)]);

    let at = Duration::from_millis(8);

    program.heard.pen.pads[0].set_feedback(0, "Undo".to_owned(), program.heard.pen.entry);
    program.heard.pen.rings[0].set_feedback("Zoom".to_owned(), program.heard.pen.entry);

    for pad in [
        Pad::Button {
            pad: PAD,
            at,
            number: 1,
            is_pressed: true,
            mode: 1,
        },
        Pad::Ring {
            pad: PAD,
            at,
            number: 0,
            angle: Some(90.0),
            is_a_finger: true,
        },
        Pad::Strip {
            pad: PAD,
            at,
            number: 0,
            position: None,
        },
        Pad::Dial {
            pad: PAD,
            at,
            number: 0,
            by: -120,
        },
    ] {
        desk.hear(Input::Pad(pad));
    }

    desk.talk(&mut program);

    assert_eq!(
        program.of_the_pen(),
        [
            Drawn::Mode(1),
            Drawn::PadButton(1, true),
            Drawn::Finger,
            Drawn::Angle(90.0),
            Drawn::PartFrame,
            Drawn::Finger,
            Drawn::Stopped,
            Drawn::PartFrame,
            Drawn::Delta(-120),
            Drawn::PartFrame,
        ]
    );

    pane.toplevel.destroy();
    pane.shell.destroy();
    desk.talk(&mut program);

    assert_eq!(program.of_the_pen(), [Drawn::PadLeft]);
}

#[test]
fn a_finger_that_stands_for_the_pointer_takes_it_from_a_pen_that_hovers() {
    let mut desk = Desk::new();

    let (mut program, _pane) = drawing(&mut desk);

    desk.shell.can_be_touched(true);
    desk.draws(pen((410, 360)));
    desk.talk(&mut program);
    program.heard.pointed.clear();

    for touch in [
        Touch::Lands {
            finger: 0,
            across: 0.45,
            down: 0.5,
        },
        Touch::AllTold,
    ] {
        desk.hear(Input::Touch(touch));
    }

    desk.talk(&mut program);

    assert!(program.heard.pointed.contains(&Pointed::Button {
        code: LEFT.into(),
        is_pressed: true
    }));
}

#[test]
fn a_tablet_beside_screens_of_two_sizes_never_points_between_them() {
    let mut desk = Desk::new();
    let small = Shown {
        size: Size {
            width: 500,
            height: 400,
        },
        ..screen("HDMI-1", 1.0)
    };

    desk.shell.show_on(vec![screen("DP-1", 1.0), small]);
    desk.has_a_tablet();
    desk.draws(pen((1000, 800)));

    let at = desk.shell.pointer().unwrap().at;

    assert_eq!((at.x, at.y), (1499, 399));
}
