use std::time::Duration;

use vde_input::Input;
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, WEnum, delegate_noop,
    protocol::{
        wl_compositor::WlCompositor,
        wl_output::WlOutput,
        wl_pointer::{Axis, AxisRelativeDirection, AxisSource, ButtonState, WlPointer},
        wl_region::WlRegion,
        wl_seat::WlSeat,
    },
};
use wayland_protocols::wp::{
    cursor_shape::v1::client::{
        wp_cursor_shape_device_v1::{self, WpCursorShapeDeviceV1},
        wp_cursor_shape_manager_v1::WpCursorShapeManagerV1,
    },
    pointer_constraints::zv1::client::{
        zwp_confined_pointer_v1::{self, ZwpConfinedPointerV1},
        zwp_locked_pointer_v1::{self, ZwpLockedPointerV1},
        zwp_pointer_constraints_v1::{Lifetime, ZwpPointerConstraintsV1},
    },
    pointer_warp::v1::client::wp_pointer_warp_v1::WpPointerWarpV1,
    relative_pointer::zv1::client::{
        zwp_relative_pointer_manager_v1::ZwpRelativePointerManagerV1,
        zwp_relative_pointer_v1::{self, ZwpRelativePointerV1},
    },
};
use wayland_protocols_wlr::virtual_pointer::v1::client::{
    zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1,
    zwlr_virtual_pointer_v1::{self, ZwlrVirtualPointerV1},
};

use super::{
    Crossed, Desk, Guest, Heard, LEFT, Look, Pane, Pointed, Program, Stale,
    gestures::Glided,
    locking::Locker,
    parts::{PART, notices},
    screen,
};
use crate::shell::Shape;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Held {
    Begins,
    Ends,
    By(f64, f64),
}

impl Dispatch<ZwpLockedPointerV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &ZwpLockedPointerV1,
        event: zwp_locked_pointer_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        heard.held.push(match event {
            zwp_locked_pointer_v1::Event::Locked => Held::Begins,
            _ => Held::Ends,
        });
    }
}

impl Dispatch<ZwpConfinedPointerV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &ZwpConfinedPointerV1,
        event: zwp_confined_pointer_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        heard.held.push(match event {
            zwp_confined_pointer_v1::Event::Confined => Held::Begins,
            _ => Held::Ends,
        });
    }
}

impl Dispatch<ZwpRelativePointerV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &ZwpRelativePointerV1,
        event: zwp_relative_pointer_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zwp_relative_pointer_v1::Event::RelativeMotion { dx, dy, .. } = event {
            heard.held.push(Held::By(dx, dy));
        }
    }
}

delegate_noop!(Heard: ZwpPointerConstraintsV1);
delegate_noop!(Heard: ZwpRelativePointerManagerV1);
delegate_noop!(Heard: WpPointerWarpV1);
delegate_noop!(Heard: WpCursorShapeManagerV1);
delegate_noop!(Heard: WpCursorShapeDeviceV1);
delegate_noop!(Heard: ZwlrVirtualPointerManagerV1);
delegate_noop!(Heard: ZwlrVirtualPointerV1);

struct Game {
    desk: Desk,
    program: Program,
    pane: Pane,
    pointer: WlPointer,
    holds: ZwpPointerConstraintsV1,
}

fn game() -> Game {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let (_, pointer) = program.seat();
    let pane = program.opened(&mut desk, 400, 400);
    let holds = program.global();

    desk.point_at(500, 400);
    desk.talk(&mut program);

    Game {
        desk,
        program,
        pane,
        pointer,
        holds,
    }
}

impl Game {
    fn moves(&mut self, right: f64, down: f64) {
        self.desk.hear(Input::moved(right, down));
        self.desk.talk(&mut self.program);
    }

    fn place(&self) -> [f64; 2] {
        self.desk.shell.pointer().unwrap().exactly_at
    }
}

#[test]
fn a_pointer_that_is_locked_stays_and_its_movement_is_told() {
    let mut game = game();

    let relatives: ZwpRelativePointerManagerV1 = game.program.global();
    let _relative = relatives.get_relative_pointer(&game.pointer, &game.program.handle, ());
    let lock = game.holds.lock_pointer(
        &game.pane.surface,
        &game.pointer,
        None,
        Lifetime::Persistent,
        &game.program.handle,
        (),
    );

    game.desk.talk(&mut game.program);

    let motions = game.program.heard.pointed.len();

    game.moves(5.5, -3.0);

    assert_eq!(game.program.heard.held, [Held::Begins, Held::By(5.5, -3.0)]);
    assert_eq!(game.place(), [500.0, 400.0]);
    assert_eq!(game.program.heard.pointed.len(), motions);
    assert!(game.desk.shell.is_the_pointer_held());

    lock.set_cursor_position_hint(10.0, 20.0);
    lock.destroy();
    game.desk.talk(&mut game.program);

    assert_eq!(game.place(), [310.0, 220.0]);
    assert!(!game.desk.shell.is_the_pointer_held());

    game.moves(1.0, 1.0);

    assert_eq!(game.place(), [311.0, 221.0]);
}

#[test]
fn what_appears_over_a_game_takes_neither_the_pointer_nor_its_movement_from_it() {
    let mut game = game();

    let relatives: ZwpRelativePointerManagerV1 = game.program.global();
    let _relative = relatives.get_relative_pointer(&game.pointer, &game.program.handle, ());
    let _lock = game.holds.lock_pointer(
        &game.pane.surface,
        &game.pointer,
        None,
        Lifetime::Persistent,
        &game.program.handle,
        (),
    );

    game.desk.talk(&mut game.program);

    let mut part = game.desk.let_in(PART);

    let _notices = part.shown_part(&mut game.desk, notices);
    let covers = *game.desk.areas().last().unwrap();
    let under = (covers.origin.x + 5, covers.origin.y + 5);

    assert!(covers.size.width > 10 && covers.size.height > 10);

    game.desk
        .shell
        .point_at((f64::from(under.0), f64::from(under.1)), 0);
    game.moves(5.0, 6.0);

    assert_eq!(game.program.heard.held, [Held::Begins, Held::By(5.0, 6.0)]);
    assert!(game.desk.shell.is_the_pointer_held());
}

#[test]
fn a_game_that_is_typed_into_again_has_the_pointer_back_from_wherever_it_went() {
    let mut game = game();

    let _lock = game.holds.lock_pointer(
        &game.pane.surface,
        &game.pointer,
        None,
        Lifetime::Persistent,
        &game.program.handle,
        (),
    );

    game.desk.talk(&mut game.program);

    let mut other = game.desk.enter();

    let window = other.opened(&mut game.desk, 100, 100);

    game.desk.talk(&mut game.program);
    game.desk.point_at(20, 20);
    window.toplevel.destroy();
    window.surface.destroy();
    game.desk.talk(&mut other);
    game.desk.talk(&mut game.program);

    assert_eq!(game.place(), [500.0, 400.0]);
    assert_eq!(
        game.program.heard.held,
        [Held::Begins, Held::Ends, Held::Begins]
    );
}

#[test]
fn a_game_that_let_the_pointer_go_by_itself_does_not_have_it_back() {
    let mut game = game();

    let lock = game.holds.lock_pointer(
        &game.pane.surface,
        &game.pointer,
        None,
        Lifetime::Persistent,
        &game.program.handle,
        (),
    );

    game.desk.talk(&mut game.program);
    lock.destroy();
    game.desk.talk(&mut game.program);

    let mut other = game.desk.enter();

    let window = other.opened(&mut game.desk, 100, 100);

    game.desk.talk(&mut game.program);
    game.desk.point_at(20, 20);
    window.toplevel.destroy();
    window.surface.destroy();
    game.desk.talk(&mut other);
    game.desk.talk(&mut game.program);

    assert_eq!(game.place(), [20.0, 20.0]);
}

#[test]
fn a_pointer_is_let_go_of_when_another_window_is_typed_into() {
    let mut game = game();

    let _lock = game.holds.lock_pointer(
        &game.pane.surface,
        &game.pointer,
        None,
        Lifetime::Oneshot,
        &game.program.handle,
        (),
    );

    game.desk.talk(&mut game.program);

    let mut other = game.desk.enter();

    let _other = other.opened(&mut game.desk, 100, 100);

    game.desk.talk(&mut game.program);

    assert_eq!(game.program.heard.held, [Held::Begins, Held::Ends]);

    game.moves(9.0, 0.0);

    assert_eq!(game.place(), [509.0, 400.0]);
}

#[test]
fn a_pointer_that_is_confined_does_not_leave_its_part_of_the_window() {
    let mut game = game();

    let region: WlRegion = game
        .program
        .global::<WlCompositor>()
        .create_region(&game.program.handle, ());

    region.add(100, 100, 150, 400);

    let _confined = game.holds.confine_pointer(
        &game.pane.surface,
        &game.pointer,
        Some(&region),
        Lifetime::Persistent,
        &game.program.handle,
        (),
    );

    game.desk.talk(&mut game.program);
    game.moves(500.0, 7.0);

    assert_eq!(game.place(), [500.0, 407.0]);

    game.moves(20.0, 900.0);

    assert_eq!(game.place(), [520.0, 599.0]);

    let twice = game.holds.lock_pointer(
        &game.pane.surface,
        &game.pointer,
        None,
        Lifetime::Persistent,
        &game.program.handle,
        (),
    );

    assert!(!game.desk.is_heard_by(&mut game.program));

    drop(twice);
}

#[test]
fn a_program_puts_the_pointer_elsewhere_only_within_itself() {
    let mut game = game();

    let warp: WpPointerWarpV1 = game.program.global();

    warp.warp_pointer(&game.pane.surface, &game.pointer, 40.0, 50.0, 0);
    game.desk.talk(&mut game.program);

    assert_eq!(game.place(), [340.0, 250.0]);

    warp.warp_pointer(&game.pane.surface, &game.pointer, 401.0, 50.0, 0);
    game.desk.talk(&mut game.program);

    assert_eq!(game.place(), [340.0, 250.0]);
}

fn is_where_the_input_said(game: &Game) -> bool {
    game.desk.shell.pointer().unwrap().is_where_the_input_said
}

#[test]
fn a_pointer_a_program_put_elsewhere_is_not_where_the_input_said_until_it_speaks_again() {
    let mut game = game();

    let warp: WpPointerWarpV1 = game.program.global();

    assert!(is_where_the_input_said(&game));

    warp.warp_pointer(&game.pane.surface, &game.pointer, 40.0, 50.0, 0);
    game.desk.talk(&mut game.program);

    assert!(!is_where_the_input_said(&game));

    game.desk.point_at(500, 400);

    assert!(is_where_the_input_said(&game));
}

#[test]
fn a_pointer_that_another_input_moves_is_not_where_the_input_said() {
    let mut game = game();

    let mut driver = game.desk.enter();

    let manager: ZwlrVirtualPointerManagerV1 = driver.global();
    let pointer = manager.create_virtual_pointer(None, &driver.handle, ());

    pointer.motion(1, 12.5, -4.0);
    pointer.frame();
    game.desk.talk(&mut driver);

    assert!(!is_where_the_input_said(&game));

    game.moves(1.0, 1.0);

    assert!(is_where_the_input_said(&game));
}

#[test]
fn a_pointer_that_a_lock_holds_is_not_where_an_input_that_names_places_says() {
    let mut game = game();

    let _lock = game.holds.lock_pointer(
        &game.pane.surface,
        &game.pointer,
        None,
        Lifetime::Persistent,
        &game.program.handle,
        (),
    );

    game.desk.talk(&mut game.program);
    game.desk.point_at(600, 450);

    assert!(!is_where_the_input_said(&game));
}

#[test]
fn a_program_names_the_shape_of_the_pointer_while_it_is_pointed_at() {
    let mut game = game();

    let shapes: WpCursorShapeManagerV1 = game.program.global();
    let shape = shapes.get_pointer(&game.pointer, &game.program.handle, ());

    shape.set_shape(0, wp_cursor_shape_device_v1::Shape::Text);
    game.desk.talk(&mut game.program);

    assert_eq!(
        game.desk.shell.pointer().unwrap().look,
        Look::Shape(Shape::Text)
    );

    game.desk.point_at(5, 5);
    shape.set_shape(0, wp_cursor_shape_device_v1::Shape::Wait);
    game.desk.talk(&mut game.program);

    assert_eq!(game.desk.shell.pointer().unwrap().look, Look::ARROW);
}

#[test]
fn asking_for_a_pointer_never_takes_it_from_another_program() {
    let mut game = game();

    game.desk.press(LEFT);
    game.desk.talk(&mut game.program);
    game.program.heard.pointed.clear();

    let mut bystander = game.desk.enter();

    let _their_seat = bystander.seat();

    game.desk.talk(&mut bystander);
    game.desk.hear(Input::moved(5.0, 3.0));
    game.desk.release(LEFT);
    game.desk.talk(&mut game.program);
    game.desk.talk(&mut bystander);

    assert!(!game.program.heard.pointed.contains(&Pointed::Leave));
    assert!(
        game.program
            .heard
            .pointed
            .iter()
            .any(|event| matches!(event, Pointed::Motion { .. }))
    );
    assert!(game.program.heard.pointed.contains(&Pointed::Button {
        code: LEFT.into(),
        is_pressed: false,
    }));
    assert!(bystander.heard.pointed.is_empty());

    game.program.heard.pointed.clear();

    let seat: WlSeat = game.program.global();
    let _second = seat.get_pointer(&game.program.handle, ());

    game.desk.talk(&mut game.program);

    assert_eq!(
        game.program.heard.pointed,
        [Pointed::Enter { x: 205.0, y: 203.0 }]
    );
}

#[test]
fn a_virtual_pointer_moves_clicks_and_scrolls_across_screens() {
    let mut game = game();

    game.desk
        .shell
        .show_on(vec![screen("DP-1", 1.0), screen("HDMI-1", 1.0)]);

    let mut driver = game.desk.enter();

    let manager: ZwlrVirtualPointerManagerV1 = driver.global();
    let pointer = manager.create_virtual_pointer(None, &driver.handle, ());

    game.program.heard.pointed.clear();
    game.program.heard.glided.clear();

    pointer.motion(1, 12.5, -4.0);
    pointer.frame();
    game.desk.talk(&mut driver);
    game.desk.talk(&mut game.program);

    assert_eq!(game.place(), [512.5, 396.0]);

    pointer.button(2, u32::from(LEFT), ButtonState::Pressed);
    pointer.button(3, u32::from(LEFT), ButtonState::Pressed);
    pointer.button(4, u32::from(LEFT), ButtonState::Released);
    pointer.frame();
    game.desk.talk(&mut driver);
    game.desk.talk(&mut game.program);

    let buttons: Vec<Pointed> = game
        .program
        .heard
        .pointed
        .iter()
        .copied()
        .filter(|event| matches!(event, Pointed::Button { .. }))
        .collect();

    assert_eq!(
        buttons,
        [
            Pointed::Button {
                code: u32::from(LEFT),
                is_pressed: true,
            },
            Pointed::Button {
                code: u32::from(LEFT),
                is_pressed: false,
            },
        ]
    );

    pointer.axis_source(AxisSource::Wheel);
    pointer.axis_discrete(5, Axis::VerticalScroll, 15.0, 2);
    pointer.axis_stop(6, Axis::VerticalScroll);
    pointer.frame();
    game.desk.talk(&mut driver);
    game.desk.talk(&mut game.program);

    assert_eq!(
        game.program.heard.glided,
        [
            Glided::From(WEnum::Value(AxisSource::Wheel)),
            Glided::Towards(
                WEnum::Value(Axis::VerticalScroll),
                WEnum::Value(AxisRelativeDirection::Identical)
            ),
            Glided::By(WEnum::Value(Axis::VerticalScroll), 15.0),
            Glided::Stops(WEnum::Value(Axis::VerticalScroll)),
        ]
    );
    assert!(
        game.program
            .heard
            .pointed
            .contains(&Pointed::Turned { by: 240 })
    );

    pointer.motion_absolute(7, 1, 1, 0, 100);
    game.desk.talk(&mut driver);

    assert_eq!(game.place(), [512.5, 396.0]);

    let second: WlOutput = driver.nth_global(1);
    let bound = manager.create_virtual_pointer_with_output(None, Some(&second), &driver.handle, ());

    bound.motion_absolute(8, 25, 50, 100, 100);
    bound.frame();
    game.desk.talk(&mut driver);

    assert_eq!(game.place(), [1250.0, 400.0]);

    pointer.motion_absolute(9, 25, 50, 100, 100);
    pointer.frame();
    game.desk.talk(&mut driver);

    assert_eq!(game.place(), [500.0, 400.0]);

    game.desk.shell.show_on(vec![screen("DP-1", 1.0)]);
    bound.motion_absolute(10, 50, 50, 100, 100);
    bound.frame();
    game.desk.talk(&mut driver);

    assert_eq!(game.place(), [500.0, 400.0]);
}

#[test]
fn a_virtual_pointer_is_refused_in_sandboxes_while_locked_on_bad_enums_and_releases_on_death() {
    let mut game = game();

    let sandboxed = game.desk.let_in(Guest::Sandboxed);

    assert!(
        !sandboxed
            .heard
            .globals
            .iter()
            .any(|(_, name, _)| name == "zwlr_virtual_pointer_manager_v1")
    );

    let mut locker = Locker::enters(&mut game.desk);
    let mut driver = game.desk.enter();

    let pointer = driver
        .global::<ZwlrVirtualPointerManagerV1>()
        .create_virtual_pointer(None, &driver.handle, ());

    game.desk.shell.ask_to_lock();

    pointer.motion(1, 40.0, 40.0);
    pointer.motion_absolute(2, 10, 10, 100, 100);
    pointer.button(3, u32::from(LEFT), ButtonState::Pressed);
    pointer.axis(4, Axis::VerticalScroll, 15.0);
    pointer.frame();
    game.desk.talk(&mut driver);

    assert_eq!(
        game.desk.shell.pointer().unwrap().exactly_at,
        [500.0, 400.0]
    );
    assert!(!game.desk.shell.seat.is_pressed());

    locker.unlock(&mut game.desk);

    pointer.button(5, u32::from(LEFT), ButtonState::Pressed);
    game.desk.talk(&mut driver);

    assert!(game.desk.shell.seat.is_pressed());

    let mut other = game.desk.enter();

    let other_pointer = other
        .global::<ZwlrVirtualPointerManagerV1>()
        .create_virtual_pointer(None, &other.handle, ());

    other_pointer.button(6, u32::from(LEFT), ButtonState::Released);
    game.desk.talk(&mut other);

    assert!(game.desk.shell.seat.is_pressed());

    drop((driver, pointer));
    game.desk.talk(&mut game.program);

    assert!(!game.desk.shell.seat.is_pressed());

    let mut bad_axis = game.desk.enter();

    let bad_pointer = bad_axis
        .global::<ZwlrVirtualPointerManagerV1>()
        .create_virtual_pointer(None, &bad_axis.handle, ());

    bad_pointer
        .send_request(zwlr_virtual_pointer_v1::Request::Axis {
            time: 1,
            axis: WEnum::Unknown(99),
            value: 1.0,
        })
        .unwrap();

    assert!(!game.desk.is_heard_by(&mut bad_axis));
    assert_eq!(
        bad_axis.fault(),
        Some((
            "zwlr_virtual_pointer_v1".to_owned(),
            zwlr_virtual_pointer_v1::Error::InvalidAxis as u32
        ))
    );

    let mut bad_source = game.desk.enter();

    let bad_pointer = bad_source
        .global::<ZwlrVirtualPointerManagerV1>()
        .create_virtual_pointer(None, &bad_source.handle, ());

    bad_pointer
        .send_request(zwlr_virtual_pointer_v1::Request::AxisSource {
            axis_source: WEnum::Unknown(99),
        })
        .unwrap();

    assert!(!game.desk.is_heard_by(&mut bad_source));
    assert_eq!(
        bad_source.fault(),
        Some((
            "zwlr_virtual_pointer_v1".to_owned(),
            zwlr_virtual_pointer_v1::Error::InvalidAxisSource as u32
        ))
    );
}

#[test]
fn a_pointer_that_looks_otherwise_counts_as_a_move_and_spoils_no_screen() {
    let mut game = game();

    let shapes: WpCursorShapeManagerV1 = game.program.global();
    let shape = shapes.get_pointer(&game.pointer, &game.program.handle, ());
    let look = game.program.surface();
    let _output: WlOutput = game.program.global();

    game.desk.talk(&mut game.program);
    game.desk.shell.was_stale(Duration::ZERO);
    game.desk.shell.has_the_pointer_moved();
    game.program.heard.crossed.clear();
    game.program.heard.whole_scales.clear();

    let settles = |game: &mut Game| {
        game.desk.talk(&mut game.program);

        assert_eq!(game.desk.shell.was_stale(Duration::ZERO), Stale::Nowhere);
        assert!(game.desk.shell.has_the_pointer_moved());
        (
            std::mem::take(&mut game.program.heard.crossed),
            std::mem::take(&mut game.program.heard.whole_scales),
        )
    };

    shape.set_shape(0, wp_cursor_shape_device_v1::Shape::Text);
    settles(&mut game);

    game.pointer.set_cursor(0, Some(&look), 3, 4);

    assert_eq!(settles(&mut game), (vec![Crossed::Enter], vec![1]));

    game.pointer.set_cursor(0, None, 0, 0);

    assert_eq!(settles(&mut game), (vec![Crossed::Leave], Vec::new()));
    assert_eq!(game.desk.shell.pointer().unwrap().look, Look::Nothing);

    game.pointer.set_cursor(0, Some(&look), 3, 4);

    assert_eq!(settles(&mut game), (vec![Crossed::Enter], Vec::new()));

    shape.set_shape(0, wp_cursor_shape_device_v1::Shape::Wait);

    assert_eq!(settles(&mut game), (vec![Crossed::Leave], Vec::new()));
}
