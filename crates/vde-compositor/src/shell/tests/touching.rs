use vde_config::Touchscreen;
use vde_core::{Rect, Turn};
use vde_input::{Input, Touch};
use wayland_client::{
    Connection, Dispatch, QueueHandle,
    protocol::{
        wl_seat::WlSeat,
        wl_touch::{self, WlTouch},
    },
};

use super::{Desk, Heard, LEFT, Look, MENU, Pointed, Program, screen};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Touched {
    Down { finger: i32, x: f64, y: f64 },
    Motion { finger: i32, x: f64, y: f64 },
    Up { finger: i32 },
    Frame,
    Cancel,
}

impl Dispatch<WlTouch, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &WlTouch,
        event: wl_touch::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        heard.touched.push(match event {
            wl_touch::Event::Down {
                id: finger, x, y, ..
            } => Touched::Down { finger, x, y },
            wl_touch::Event::Motion {
                id: finger, x, y, ..
            } => Touched::Motion { finger, x, y },
            wl_touch::Event::Up { id: finger, .. } => Touched::Up { finger },
            wl_touch::Event::Frame => Touched::Frame,
            wl_touch::Event::Cancel => Touched::Cancel,
            _ => return,
        });
    }
}

impl Desk {
    fn touch(&mut self, touch: Touch) {
        self.hear(Input::Touch(touch));
        self.hear(Input::Touch(Touch::AllTold));
    }

    fn lands(&mut self, finger: i32, (x, y): (i32, i32)) {
        self.touch(Touch::Lands {
            finger,
            across: f64::from(x) / 1000.0,
            down: f64::from(y) / 800.0,
        });
    }

    fn slides(&mut self, finger: i32, (x, y): (i32, i32)) {
        self.touch(Touch::Moves {
            finger,
            across: f64::from(x) / 1000.0,
            down: f64::from(y) / 800.0,
        });
    }

    fn lifts(&mut self, finger: i32) {
        self.touch(Touch::Lifts { finger });
    }

    fn is_touchable(&mut self) -> Program {
        self.shell.can_be_touched(true);
        self.enter()
    }
}

impl Program {
    fn touch(&self) -> WlTouch {
        self.global::<WlSeat>().get_touch(&self.handle, ())
    }
}

#[test]
fn a_program_that_knows_fingers_hears_each_of_them() {
    let mut desk = Desk::new();

    let mut program = desk.is_touchable();

    let _pointer = program.seat();
    let _touch = program.touch();
    let _pane = program.opened(&mut desk, 200, 100);

    desk.lands(0, (410, 360));
    desk.lands(3, (450, 400));
    desk.slides(0, (10, 20));
    desk.lifts(0);
    desk.lifts(3);
    desk.talk(&mut program);

    assert_eq!(
        program.heard.touched,
        [
            Touched::Down {
                finger: 0,
                x: 10.0,
                y: 10.0
            },
            Touched::Frame,
            Touched::Down {
                finger: 3,
                x: 50.0,
                y: 50.0
            },
            Touched::Frame,
            Touched::Motion {
                finger: 0,
                x: -390.0,
                y: -330.0
            },
            Touched::Frame,
            Touched::Up { finger: 0 },
            Touched::Frame,
            Touched::Up { finger: 3 },
            Touched::Frame,
        ]
    );
    assert_eq!(program.heard.pointed, []);
}

#[test]
fn a_program_that_knows_no_fingers_hears_the_first_as_its_pointer() {
    let mut desk = Desk::new();

    let mut program = desk.is_touchable();

    let _pointer = program.seat();
    let _pane = program.opened(&mut desk, 200, 100);
    let button = |is_pressed| Pointed::Button {
        code: LEFT.into(),
        is_pressed,
    };

    desk.lands(0, (410, 360));
    desk.lands(1, (450, 400));
    desk.slides(1, (460, 400));
    desk.lifts(0);
    desk.lifts(1);
    desk.talk(&mut program);

    assert_eq!(
        program.heard.pointed,
        [
            Pointed::Enter { x: 10.0, y: 10.0 },
            Pointed::Motion { x: 10.0, y: 10.0 },
            button(true),
            button(false),
            Pointed::Leave
        ]
    );
    assert_eq!(desk.shell.pointer().unwrap().look, Look::Nothing);

    desk.point_at(420, 360);

    assert_ne!(desk.shell.pointer().unwrap().look, Look::Nothing);
}

#[test]
fn a_window_is_moved_by_the_finger_on_it() {
    let mut desk = Desk::new();

    let mut program = desk.is_touchable();

    let _touch = program.touch();
    let pane = program.opened(&mut desk, 200, 100);

    desk.lands(2, (410, 360));
    pane.toplevel._move(&program.global(), 0);
    desk.talk(&mut program);

    assert_eq!(program.heard.touched.last(), Some(&Touched::Cancel));

    desk.slides(2, (310, 380));

    assert_eq!(desk.areas(), [Rect::new(300, 370, 200, 100)]);

    desk.lifts(2);
    desk.slides(2, (10, 10));

    assert_eq!(desk.areas(), [Rect::new(300, 370, 200, 100)]);
    assert!(!desk.shell.seat.is_pressed());
}

#[test]
fn a_menu_closes_when_a_finger_lands_beside_it() {
    let mut desk = Desk::new();

    let mut program = desk.is_touchable();

    let _touch = program.touch();
    let pane = program.opened(&mut desk, 200, 100);
    let _menu = program.opened_menu(&mut desk, &pane.shell, true);

    assert_eq!(desk.sizes().last(), Some(&(MENU.width, MENU.height)));

    desk.lands(0, (900, 700));
    desk.talk(&mut program);

    assert_eq!(program.heard.dismissed, 1);
}

#[test]
fn fingers_are_taken_back_when_there_is_no_screen_to_touch() {
    let mut desk = Desk::new();

    let mut program = desk.is_touchable();

    let _touch = program.touch();
    let _pane = program.opened(&mut desk, 200, 100);

    desk.lands(0, (410, 360));
    desk.shell.can_be_touched(false);
    desk.lifts(0);
    desk.talk(&mut program);

    assert_eq!(program.heard.touched.last(), Some(&Touched::Cancel));
}

#[test]
fn a_finger_on_a_turned_screen_touches_what_is_seen_below_it() {
    let mut desk = Desk::new();

    let mut program = desk.is_touchable();

    let _touch = program.touch();
    let _pane = program.opened(&mut desk, 1000, 800);

    for (turned, x, y) in [
        (Turn::Upright, 100.0, 160.0),
        (Turn::Quarter, 800.0, 80.0),
        (Turn::Half, 900.0, 640.0),
        (Turn::ThreeQuarters, 200.0, 720.0),
    ] {
        desk.shell.show_on(vec![super::Shown {
            turned,
            ..screen("eDP-1", 1.0)
        }]);
        program.heard.touched.clear();
        desk.lands(0, (100, 160));
        desk.lifts(0);
        desk.talk(&mut program);

        let Touched::Down {
            x: at_x, y: at_y, ..
        } = program.heard.touched[0]
        else {
            panic!("{:?}", program.heard.touched);
        };
        let origin = desk.areas()[0].origin;

        assert!(
            (at_x + f64::from(origin.x) - x).abs() < 1.0,
            "{turned:?} {at_x}"
        );
        assert!(
            (at_y + f64::from(origin.y) - y).abs() < 1.0,
            "{turned:?} {at_y}"
        );
    }
}

#[test]
fn a_touchscreen_belongs_to_the_screen_that_was_chosen_for_it_alone() {
    let mut desk = Desk::new();

    desk.shell
        .show_on(vec![screen("DP-1", 1.0), screen("eDP-1", 1.0)]);
    desk.shell.can_be_touched(true);
    desk.shell.has_touchscreens(
        &[(
            "A panel".to_owned(),
            Touchscreen {
                screen: Some("DP-1".to_owned()),
            },
        )]
        .into(),
    );

    let touched = |desk: &mut Desk, through: &str| {
        desk.shell.is_touched_through(through);
        desk.lands(0, (500, 400));
        desk.lifts(0);

        let at = desk.shell.seat.place().unwrap();

        (at.0 as i32, at.1 as i32)
    };

    assert_eq!(touched(&mut desk, "Another"), (1500, 400));
    assert_eq!(touched(&mut desk, "A panel"), (500, 400));
    assert_eq!(
        desk.shell
            .screen_answering(Input::Touch(Touch::AllTold))
            .unwrap(),
        "DP-1"
    );

    desk.shell.show_on(vec![screen("eDP-1", 1.0)]);

    assert_eq!(touched(&mut desk, "A panel"), (500, 400));
}
