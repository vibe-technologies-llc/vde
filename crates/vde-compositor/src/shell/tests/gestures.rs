use vde_input::{Drives, Gesture, Input};
use wayland_client::{
    Connection, Dispatch, QueueHandle, WEnum, delegate_noop,
    protocol::{
        wl_pointer::{Axis, AxisRelativeDirection, AxisSource},
        wl_seat::WlSeat,
    },
};
use wayland_protocols::wp::pointer_gestures::zv1::client::{
    zwp_pointer_gesture_hold_v1::{self, ZwpPointerGestureHoldV1},
    zwp_pointer_gesture_pinch_v1::{self, ZwpPointerGesturePinchV1},
    zwp_pointer_gesture_swipe_v1::{self, ZwpPointerGestureSwipeV1},
    zwp_pointer_gestures_v1::ZwpPointerGesturesV1,
};

use super::{Desk, Heard, Program, watcher::watching};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Gestured {
    Begins { fingers: u32 },
    Swiped { right: f64, down: f64 },
    Pinched { scale: f64, turned: f64 },
    Ends { is_cancelled: bool },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Glided {
    From(WEnum<AxisSource>),
    By(WEnum<Axis>, f64),
    Stops(WEnum<Axis>),
    Towards(WEnum<Axis>, WEnum<AxisRelativeDirection>),
}

impl Dispatch<ZwpPointerGestureSwipeV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &ZwpPointerGestureSwipeV1,
        event: zwp_pointer_gesture_swipe_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        heard.gestured.push(match event {
            zwp_pointer_gesture_swipe_v1::Event::Begin { fingers, .. } => {
                Gestured::Begins { fingers }
            }

            zwp_pointer_gesture_swipe_v1::Event::Update { dx, dy, .. } => Gestured::Swiped {
                right: dx,
                down: dy,
            },
            zwp_pointer_gesture_swipe_v1::Event::End { cancelled, .. } => Gestured::Ends {
                is_cancelled: cancelled != 0,
            },
            _ => return,
        });
    }
}

impl Dispatch<ZwpPointerGesturePinchV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &ZwpPointerGesturePinchV1,
        event: zwp_pointer_gesture_pinch_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        heard.gestured.push(match event {
            zwp_pointer_gesture_pinch_v1::Event::Begin { fingers, .. } => {
                Gestured::Begins { fingers }
            }

            zwp_pointer_gesture_pinch_v1::Event::Update {
                scale, rotation, ..
            } => Gestured::Pinched {
                scale,
                turned: rotation,
            },
            zwp_pointer_gesture_pinch_v1::Event::End { cancelled, .. } => Gestured::Ends {
                is_cancelled: cancelled != 0,
            },
            _ => return,
        });
    }
}

impl Dispatch<ZwpPointerGestureHoldV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &ZwpPointerGestureHoldV1,
        event: zwp_pointer_gesture_hold_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        heard.gestured.push(match event {
            zwp_pointer_gesture_hold_v1::Event::Begin { fingers, .. } => {
                Gestured::Begins { fingers }
            }

            zwp_pointer_gesture_hold_v1::Event::End { cancelled, .. } => Gestured::Ends {
                is_cancelled: cancelled != 0,
            },
            _ => return,
        });
    }
}

delegate_noop!(Heard: ZwpPointerGesturesV1);

fn swipe(desk: &mut Desk, fingers: u32, by: &[(f64, f64)]) {
    desk.hear(Input::Gesture(Gesture::SwipeBegins { fingers }));

    for (right, down) in by {
        desk.hear(Input::Gesture(Gesture::Swiped {
            right: *right,
            down: *down,
        }));
    }

    desk.hear(Input::Gesture(Gesture::SwipeEnds {
        is_cancelled: false,
    }));
}

#[test]
fn what_fingers_do_on_a_touchpad_is_told_to_the_program_below_the_pointer() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let (_, pointer) = program.seat();
    let _pane = program.opened(&mut desk, 200, 100);
    let gestures: ZwpPointerGesturesV1 = program.global();

    let _swipe = gestures.get_swipe_gesture(&pointer, &program.handle, ());
    let _pinch = gestures.get_pinch_gesture(&pointer, &program.handle, ());

    desk.talk(&mut program);
    swipe(&mut desk, 3, &[(5.0, 1.0)]);
    desk.talk(&mut program);

    assert_eq!(program.heard.gestured, []);

    desk.point_at(450, 380);
    swipe(&mut desk, 3, &[(5.0, 1.0)]);
    desk.hear(Input::Gesture(Gesture::PinchBegins { fingers: 2 }));
    desk.hear(Input::Gesture(Gesture::Pinched {
        right: 0.0,
        down: 0.0,
        scale: 1.5,
        turned: -10.0,
    }));
    desk.shell.sleep();
    desk.talk(&mut program);

    assert_eq!(
        program.heard.gestured,
        [
            Gestured::Begins { fingers: 3 },
            Gestured::Swiped {
                right: 5.0,
                down: 1.0
            },
            Gestured::Ends {
                is_cancelled: false
            },
            Gestured::Begins { fingers: 2 },
            Gestured::Pinched {
                scale: 1.5,
                turned: -10.0
            },
            Gestured::Ends { is_cancelled: true },
        ]
    );
}

#[test]
fn fingers_that_rest_on_a_touchpad_are_told_to_the_program_below_the_pointer() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let (_, pointer) = program.seat();
    let _pane = program.opened(&mut desk, 200, 100);
    let gestures: ZwpPointerGesturesV1 = program.global();

    let hold = gestures.get_hold_gesture(&pointer, &program.handle, ());

    let rests = |desk: &mut Desk, is_cancelled| {
        desk.hear(Input::Gesture(Gesture::HoldBegins { fingers: 2 }));
        desk.hear(Input::Gesture(Gesture::HoldEnds { is_cancelled }));
    };

    desk.talk(&mut program);
    rests(&mut desk, false);
    desk.talk(&mut program);

    assert_eq!(program.heard.gestured, []);

    desk.point_at(450, 380);
    rests(&mut desk, true);
    desk.talk(&mut program);

    assert_eq!(
        program.heard.gestured,
        [
            Gestured::Begins { fingers: 2 },
            Gestured::Ends { is_cancelled: true },
        ]
    );

    hold.destroy();
    desk.talk(&mut program);
    rests(&mut desk, false);
    desk.talk(&mut program);

    assert_eq!(program.heard.gestured.len(), 2);
}

#[test]
fn four_fingers_go_through_the_windows() {
    let mut desk = Desk::new();

    let mut panel = watching(&mut desk);
    let mut program: Program = desk.enter();

    let _panes = ["First", "Second", "Third"].map(|name| program.named(&mut desk, name));

    swipe(&mut desk, 4, &[(150.0, 0.0), (100.0, 0.0), (220.0, 10.0)]);

    assert_eq!(desk.active(&mut panel), ["First"]);
    assert!(desk.shell.switching.is_none());

    swipe(&mut desk, 4, &[(100.0, 0.0)]);

    assert_eq!(desk.active(&mut panel), ["First"]);
}

#[test]
fn what_scrolls_says_so_and_when_it_stops_and_only_fingers_let_a_page_coast() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let _pointer = program.seat();
    let _pane = program.opened(&mut desk, 200, 100);
    let (across, down) = (
        WEnum::Value(Axis::HorizontalScroll),
        WEnum::Value(Axis::VerticalScroll),
    );

    desk.point_at(450, 380);

    for (by, source) in [
        (Drives::Fingers, AxisSource::Finger),
        (Drives::Button, AxisSource::Continuous),
    ] {
        let source = Glided::From(WEnum::Value(source));

        program.heard.glided.clear();
        desk.hear(Input::Glided {
            right: 0.0,
            down: 2.5,
            by,
            is_inverted: false,
        });
        desk.hear(Input::GlideEnds(by));
        desk.talk(&mut program);

        assert_eq!(
            program.heard.glided,
            [
                source,
                Glided::Towards(down, WEnum::Value(AxisRelativeDirection::Identical)),
                Glided::By(down, 2.5),
                source,
                Glided::Stops(across),
                Glided::Stops(down),
            ]
        );
    }
}

#[test]
fn a_wheel_and_fingers_say_whether_natural_scrolling_turned_them_round() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let _pointer = program.seat();
    let _pane = program.opened(&mut desk, 200, 100);
    let down = WEnum::Value(Axis::VerticalScroll);
    let towards = |direction| Glided::Towards(down, WEnum::Value(direction));

    desk.point_at(450, 380);

    for (is_inverted, direction) in [
        (true, AxisRelativeDirection::Inverted),
        (false, AxisRelativeDirection::Identical),
    ] {
        program.heard.glided.clear();
        desk.hear(Input::Scrolled {
            right: 0,
            down: 120,
            is_inverted,
        });
        desk.hear(Input::Glided {
            right: 0.0,
            down: 2.5,
            by: Drives::Fingers,
            is_inverted,
        });
        desk.talk(&mut program);

        assert_eq!(
            program.heard.glided,
            [
                Glided::From(WEnum::Value(AxisSource::Wheel)),
                towards(direction),
                Glided::By(down, 15.0),
                Glided::From(WEnum::Value(AxisSource::Finger)),
                towards(direction),
                Glided::By(down, 2.5),
            ]
        );
    }
}

#[test]
fn a_program_that_knows_an_older_seat_is_not_told_the_direction() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let _pointer = program.older::<WlSeat>(8).get_pointer(&program.handle, ());
    let _pane = program.opened(&mut desk, 200, 100);

    desk.point_at(450, 380);
    desk.hear(Input::Scrolled {
        right: 0,
        down: 120,
        is_inverted: true,
    });
    desk.talk(&mut program);

    assert!(
        program
            .heard
            .glided
            .iter()
            .all(|heard| !matches!(heard, Glided::Towards(..)))
    );
    assert!(
        program
            .heard
            .glided
            .contains(&Glided::By(WEnum::Value(Axis::VerticalScroll), 15.0))
    );
}
