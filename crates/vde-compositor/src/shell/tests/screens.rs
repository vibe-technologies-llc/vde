use std::time::Duration;

use vde_config::Stands;
use vde_core::{Point, Rect, Scale, Size, Turn};
use vde_input::{Input, MovementInAWindow, PlaceInAWindow, ScreenWindow, Touch};
use wayland_client::protocol::wl_output::WlOutput;
use wayland_protocols::xdg::shell::client::xdg_toplevel::State;

use super::{Desk, LEFT, parts, screen};
use crate::{
    shell::{Guest, Repeating, Shown},
    stage::Stage,
};

const FIRST: Rect = Rect::new(0, 0, 1000, 800);
const SECOND: Rect = Rect::new(1000, 0, 1000, 800);

fn with_two() -> Desk {
    let mut desk = Desk::new();

    desk.shell
        .show_on(vec![screen("DP-1", 1.0), screen("DP-2", 1.0)]);
    desk
}

fn point_at_the_second(desk: &mut Desk) {
    desk.point_at(500, 400);
    desk.shell.hear(Input::moved(1000.0, 0.0), Duration::ZERO);
}

#[test]
fn a_window_opens_where_the_pointer_is_and_fills_that_screen() {
    let mut desk = with_two();

    let mut program = desk.enter();

    point_at_the_second(&mut desk);

    let pane = program.opened(&mut desk, 200, 100);

    assert_eq!(desk.areas(), [Rect::new(1400, 350, 200, 100)]);

    pane.toplevel.set_maximized();
    desk.talk(&mut program);

    assert_eq!(desk.areas()[0].origin, SECOND.origin);
}

#[test]
fn a_game_opens_on_the_main_screen_wherever_the_pointer_is() {
    let mut desk = with_two();

    let mut program = desk.enter();

    point_at_the_second(&mut desk);

    let pane = program.pane();

    pane.toplevel.set_app_id("steam_app_730".to_owned());
    pane.toplevel.set_fullscreen(None);
    desk.talk(&mut program);

    let &(width, height, _) = program.heard.configured.last().unwrap();

    program.show(&pane, width, height);
    desk.talk(&mut program);

    assert_eq!(desk.areas(), [FIRST]);

    pane.toplevel.unset_fullscreen();
    desk.talk(&mut program);

    assert!(FIRST.holds(desk.areas()[0].origin));
}

#[test]
fn every_window_opens_on_the_main_screen_where_that_is_wanted_and_a_dialog_by_its_parent() {
    let mut desk = with_two();

    desk.shell.opens_windows_on_the_main_screen(true);

    let mut program = desk.enter();

    point_at_the_second(&mut desk);

    let pane = program.opened(&mut desk, 200, 100);

    assert_eq!(desk.areas(), [Rect::new(400, 350, 200, 100)]);

    pane.toplevel
        .set_fullscreen(Some(&program.nth_global::<WlOutput>(1)));
    desk.talk(&mut program);

    assert_eq!(desk.areas()[0].origin, SECOND.origin);

    let dialog = program.pane();

    dialog.toplevel.set_parent(Some(&pane.toplevel));
    desk.talk(&mut program);
    program.show(&dialog, 100, 50);
    desk.talk(&mut program);

    assert!(SECOND.holds(desk.areas()[1].origin));

    desk.shell.opens_windows_on_the_main_screen(false);

    let _third = program.opened(&mut desk, 300, 200);

    assert!(SECOND.holds(desk.areas()[2].origin));
}

#[test]
fn a_window_that_filled_the_screen_goes_back_to_what_it_was() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 200, 100);
    let mut states = |ask: &dyn Fn()| {
        ask();
        desk.talk(&mut program);
        program.heard.configured.last().unwrap().2.clone()
    };

    states(&|| pane.toplevel.set_maximized());

    assert!(states(&|| pane.toplevel.set_fullscreen(None)).contains(&State::Fullscreen));
    assert!(states(&|| pane.toplevel.unset_fullscreen()).contains(&State::Maximized));
    assert!(!states(&|| pane.toplevel.unset_maximized()).contains(&State::Maximized));
}

#[test]
fn a_program_chooses_the_screen_it_fills() {
    let mut desk = with_two();

    let mut program = desk.enter();

    let screens: [WlOutput; 2] = [program.global(), program.nth_global(1)];
    let pane = program.opened(&mut desk, 200, 100);

    assert_eq!(desk.areas(), [Rect::new(400, 350, 200, 100)]);

    pane.toplevel.set_fullscreen(Some(&screens[1]));
    desk.talk(&mut program);

    assert_eq!(desk.areas()[0].origin, SECOND.origin);
}

#[test]
fn windows_come_back_to_a_screen_that_was_gone_for_a_while() {
    let mut desk = with_two();

    let mut program = desk.enter();

    point_at_the_second(&mut desk);
    program.opened(&mut desk, 200, 100);
    desk.shell.show_on(vec![screen("DP-1", 1.0)]);

    assert!(FIRST.contains(&desk.areas()[0]));

    desk.shell
        .show_on(vec![screen("DP-2", 1.0), screen("DP-1", 1.0)]);

    assert_eq!(desk.areas(), [Rect::new(1400, 350, 200, 100)]);
    assert_eq!(desk.shell.area_of("DP-1"), Some(FIRST));
}

#[test]
fn a_screen_that_changes_stays_the_same_screen_to_programs() {
    let mut desk = with_two();

    let mut program = desk.enter();

    let _outputs: [WlOutput; 2] = [program.global(), program.nth_global(1)];

    desk.talk(&mut program);

    let known = program.heard.globals.len();
    let told = program.heard.screens.len();

    desk.shell
        .show_on(vec![screen("DP-1", 2.0), screen("DP-2", 1.0)]);
    desk.talk(&mut program);

    assert_eq!(program.heard.globals.len(), known);
    assert_eq!(program.heard.screens.len(), told + 2);
    assert_eq!(desk.shell.area_of("DP-2").unwrap().origin.x, 500);
}

#[test]
fn a_panel_put_nowhere_in_particular_moves_to_the_screen_that_is_left() {
    let mut desk = with_two();

    let mut program = desk.let_in(Guest::Part);

    program.shown_part(&mut desk, parts::free_panel);

    assert_eq!(desk.areas(), [Rect::new(0, 0, 1000, 32)]);

    desk.shell.show_on(vec![screen("DP-2", 1.25)]);
    desk.talk(&mut program);

    assert_eq!(program.heard.closed, 0);
    assert_eq!(
        program.heard.told_sizes.last().map(|told| told.1),
        Some(800)
    );
}

#[test]
fn a_panel_put_on_a_screen_stays_there_and_goes_with_it() {
    let mut desk = with_two();

    let mut program = desk.let_in(Guest::Part);
    let main = || Shown {
        is_main: true,
        ..screen("DP-2", 1.0)
    };

    program.shown_part(&mut desk, parts::panel);
    desk.shell.show_on(vec![screen("DP-1", 1.0), main()]);
    desk.talk(&mut program);

    let first = desk.shell.area_of("DP-1").unwrap();

    assert_ne!(first.origin, FIRST.origin);
    assert_eq!(desk.areas()[0].origin, first.origin);
    assert_eq!(program.heard.closed, 0);

    desk.shell.show_on(vec![main()]);
    desk.talk(&mut program);

    assert_eq!(program.heard.closed, 1);
}

#[test]
fn an_overlay_put_nowhere_in_particular_comes_where_the_pointer_is() {
    let mut desk = with_two();

    let mut program = desk.let_in(Guest::Part);

    point_at_the_second(&mut desk);
    program.shown_part(&mut desk, parts::free_overlay);

    assert!(SECOND.contains(&desk.areas()[0]));

    desk.shell
        .show_on(vec![screen("DP-1", 1.0), screen("DP-2", 1.0)]);
    desk.talk(&mut program);

    assert!(SECOND.contains(&desk.areas()[0]));
}

#[test]
fn a_program_that_hears_too_late_of_a_lost_screen_is_not_cut_off() {
    let mut desk = with_two();

    let mut program = desk.enter();

    desk.shell.show_on(vec![screen("DP-1", 1.0)]);

    let _gone: WlOutput = program.nth_global(1);

    assert!(desk.is_heard_by(&mut program));

    desk.shell.time_is(Duration::from_secs(60));

    assert!(desk.is_heard_by(&mut program));
}

#[test]
fn a_window_is_told_the_room_there_is_again_once_it_is_moved_to_another_screen() {
    let mut desk = Desk::new();

    desk.shell
        .show_on(vec![screen("DP-1", 1.0), screen("DP-2", 2.0)]);

    let mut program = desk.enter();

    let _pointer = program.seat();
    let pane = program.opened(&mut desk, 200, 100);
    let area = desk.areas()[0];

    assert_eq!(program.heard.bounds, [(1000, 800)]);

    desk.point_at(area.origin.x + 100, area.origin.y + 10);
    desk.press(LEFT);
    pane.toplevel._move(&program.global(), 0);
    desk.talk(&mut program);
    desk.point_at(1200, 100);
    desk.talk(&mut program);

    assert_eq!(program.heard.bounds, [(1000, 800), (500, 400)]);

    desk.point_at(1220, 120);
    desk.release(LEFT);
    desk.talk(&mut program);

    assert_eq!(program.heard.bounds, [(1000, 800), (500, 400)]);
}

#[test]
fn a_window_is_told_the_room_there_is_again_once_a_panel_or_the_scale_changes_it() {
    let mut desk = Desk::new();

    let mut shell = desk.let_in(Guest::Part);
    let mut program = desk.enter();

    program.opened(&mut desk, 200, 100);

    let panel = shell.shown_part(&mut desk, parts::panel);

    desk.talk(&mut program);

    assert_eq!(program.heard.bounds, [(1000, 800), (1000, 768)]);

    desk.shell.show_on(vec![screen("DP-1", 2.0)]);
    desk.talk(&mut program);

    assert_eq!(program.heard.bounds.last(), Some(&(500, 368)));

    let told = program.heard.bounds.len();

    desk.shell.show_on(vec![screen("DP-1", 2.0)]);
    desk.talk(&mut program);

    assert_eq!(program.heard.bounds.len(), told);

    panel.raw.destroy();
    desk.talk(&mut shell);
    desk.talk(&mut program);

    assert_eq!(program.heard.bounds.last(), Some(&(500, 400)));
}

#[test]
fn a_pointer_that_names_a_place_reaches_every_screen() {
    let mut desk = with_two();
    let place = |desk: &mut Desk, across: f64, down: f64| {
        desk.hear(Input::PointedAt { across, down });

        let at = desk.shell.pointer().unwrap().at;

        (at.x, at.y)
    };

    assert_eq!(place(&mut desk, 0.0, 0.0), (0, 0));
    assert_eq!(place(&mut desk, 0.75, 0.5), (1500, 400));
    assert_eq!(place(&mut desk, 1.0, 1.0), (1999, 799));
}

#[test]
fn keys_belong_to_the_screen_typed_into_and_the_pointer_and_fingers_to_the_one_they_are_on() {
    let mut desk = with_two();
    let key = Input::Key {
        code: 30,
        is_pressed: true,
    };
    let moved = Input::moved(1.0, 0.0);

    let mut program = desk.enter();

    point_at_the_second(&mut desk);

    assert_eq!(desk.shell.screen_answering(key).unwrap(), "DP-2");

    let _pane = program.opened(&mut desk, 200, 100);

    desk.point_at(500, 400);

    assert_eq!(desk.shell.screen_answering(key).unwrap(), "DP-2");
    assert_eq!(desk.shell.screen_answering(moved).unwrap(), "DP-1");

    let touched = Input::Touch(Touch::Lifts { finger: 0 });

    assert_eq!(desk.shell.screen_answering(touched).unwrap(), "DP-1");
}

fn in_window(window: usize, size: (i32, i32), at: (i32, i32)) -> Shown {
    Shown {
        size: Size {
            width: size.0,
            height: size.1,
        },
        stands: Some(Stands::At(Point { x: at.0, y: at.1 })),
        ..screen(&ScreenWindow(window).name(), 1.0)
    }
}

fn in_a_window(window: usize, across: f64, down: f64) -> PlaceInAWindow {
    PlaceInAWindow {
        window: ScreenWindow(window),
        across,
        down,
    }
}

fn pointed(desk: &mut Desk, window: usize, across: f64, down: f64) -> (i32, i32) {
    desk.hear(Input::PointedInAWindow(in_a_window(window, across, down)));

    let at = desk.shell.pointer().unwrap().at;

    (at.x, at.y)
}

fn comes_back_to(desk: &Desk, expected: &[PlaceInAWindow]) {
    let places = desk.shell.windows_pointed_at();

    assert_eq!(places.len(), expected.len(), "{places:?}");

    for (place, expected) in places.iter().zip(expected) {
        assert_eq!(place.window, expected.window, "{places:?}");
        assert!((place.across - expected.across).abs() < 1e-3, "{places:?}");
        assert!((place.down - expected.down).abs() < 1e-3, "{places:?}");
    }
}

#[test]
fn a_place_in_a_window_is_on_its_screen_where_that_lies_and_as_large_as_it_is_scaled() {
    let mut desk = Desk::new();
    let below = Shown {
        scale: Scale::nearest(1.5).unwrap(),
        ..in_window(1, (1200, 900), (0, 800))
    };

    desk.shell
        .show_on(vec![in_window(0, (1000, 800), (0, 0)), below]);

    assert_eq!(pointed(&mut desk, 0, 0.5, 0.25), (500, 200));

    comes_back_to(&desk, &[in_a_window(0, 0.5, 0.25)]);

    assert_eq!(pointed(&mut desk, 1, 0.75, 0.5), (600, 1100));

    comes_back_to(&desk, &[in_a_window(1, 0.75, 0.5)]);

    assert_eq!(pointed(&mut desk, 1, 1.0, 1.0), (799, 1399));
}

#[test]
fn a_turned_window_is_pointed_at_as_the_screen_in_it_is_turned() {
    for (turned, expected) in [
        (Turn::Quarter, (720, 250)),
        (Turn::ThreeQuarters, (80, 750)),
    ] {
        let mut desk = Desk::new();
        let shown = Shown {
            turned,
            ..in_window(0, (800, 1000), (0, 0))
        };

        desk.shell.show_on(vec![shown]);

        assert_eq!(pointed(&mut desk, 0, 0.25, 0.1), expected);

        comes_back_to(&desk, &[in_a_window(0, 0.25, 0.1)]);
    }
}

#[test]
fn a_window_that_shows_another_screen_points_to_it_and_what_is_black_around_to_its_edge() {
    let mut desk = Desk::new();
    let onto = Size {
        width: 2000,
        height: 800,
    };
    let source = Stage::own(
        &ScreenWindow(0).name(),
        Size {
            width: 1000,
            height: 800,
        },
        Scale::nearest(1.0).unwrap(),
    );

    desk.shell.show_on(vec![in_window(0, (1000, 800), (0, 0))]);
    desk.shell.repeats_on(vec![Repeating {
        name: ScreenWindow(1).name(),
        turned: Turn::Upright,
        size: onto,
        stage: source.repeated(onto).unwrap(),
    }]);

    assert_eq!(pointed(&mut desk, 1, 0.5, 0.5), (500, 400));

    comes_back_to(&desk, &[in_a_window(0, 0.5, 0.5), in_a_window(1, 0.5, 0.5)]);

    assert_eq!(pointed(&mut desk, 1, 0.375, 0.25), (250, 200));

    comes_back_to(
        &desk,
        &[in_a_window(0, 0.25, 0.25), in_a_window(1, 0.375, 0.25)],
    );

    assert_eq!(pointed(&mut desk, 1, 0.1, 0.5), (0, 400));
    assert_eq!(pointed(&mut desk, 1, 0.9, 0.5), (999, 400));
}

fn moved_in_a_window(window: usize, right: f64, down: f64) -> MovementInAWindow {
    MovementInAWindow {
        window: ScreenWindow(window),
        right,
        down,
        bare: (4.0, 2.0),
    }
}

fn goes_as_far_held_as_free(
    desk: &mut Desk,
    window: usize,
    picture: Size,
    [from, to]: [[f64; 2]; 2],
) {
    let movement = moved_in_a_window(
        window,
        (to[0] - from[0]) * f64::from(picture.width),
        (to[1] - from[1]) * f64::from(picture.height),
    );

    desk.hear(Input::PointedInAWindow(in_a_window(window, to[0], to[1])));

    let pointed_to = desk.shell.seat.place().unwrap();

    desk.hear(Input::PointedInAWindow(in_a_window(
        window, from[0], from[1],
    )));

    let stood = desk.shell.seat.place().unwrap();

    let told = desk.shell.moved_from_a_window(movement);

    desk.hear(Input::MovedInAWindow(movement));

    let moved_to = desk.shell.seat.place().unwrap();

    let Some(Input::Moved { right, down, .. }) = told else {
        panic!("{told:?}");
    };
    let near = |one: f64, other: f64| (one - other).abs() < 1e-9;

    assert!(near(right, pointed_to.0 - stood.0), "{told:?}");
    assert!(near(down, pointed_to.1 - stood.1), "{told:?}");
    assert!(
        near(moved_to.0, pointed_to.0),
        "{moved_to:?} {pointed_to:?}"
    );
    assert!(
        near(moved_to.1, pointed_to.1),
        "{moved_to:?} {pointed_to:?}"
    );
}

#[test]
fn a_held_movement_in_a_window_goes_as_far_as_the_places_it_lies_between() {
    let picture = Size {
        width: 1200,
        height: 900,
    };

    for factor in [1.0, 1.5, 2.0] {
        for turned in [
            Turn::Upright,
            Turn::Quarter,
            Turn::Half,
            Turn::ThreeQuarters,
        ] {
            let mut desk = Desk::new();
            let size = turned.size(picture);
            let shown = Shown {
                turned,
                scale: Scale::nearest(factor).unwrap(),
                ..in_window(0, (size.width, size.height), (0, 0))
            };

            desk.shell.show_on(vec![shown]);

            goes_as_far_held_as_free(&mut desk, 0, picture, [[0.25, 0.25], [0.5, 0.75]]);
        }
    }
}

#[test]
fn a_held_movement_is_turned_and_what_is_not_accelerated_is_not_scaled() {
    for (turned, right, down, bare) in [
        (Turn::Upright, (5.0, 0.0), (0.0, 5.0), (4.0, 2.0)),
        (Turn::Quarter, (0.0, 5.0), (-5.0, 0.0), (-2.0, 4.0)),
        (Turn::Half, (-5.0, 0.0), (0.0, -5.0), (-4.0, -2.0)),
        (Turn::ThreeQuarters, (0.0, -5.0), (5.0, 0.0), (2.0, -4.0)),
    ] {
        let mut desk = Desk::new();
        let shown = Shown {
            turned,
            scale: Scale::nearest(2.0).unwrap(),
            ..in_window(0, (800, 800), (0, 0))
        };

        desk.shell.show_on(vec![shown]);

        for (across, along, (to_the_right, downwards)) in [(10.0, 0.0, right), (0.0, 10.0, down)] {
            let told = desk
                .shell
                .moved_from_a_window(moved_in_a_window(0, across, along));

            assert_eq!(
                told,
                Some(Input::Moved {
                    right: to_the_right,
                    down: downwards,
                    bare,
                }),
                "{turned:?}"
            );
        }
    }
}

#[test]
fn a_held_movement_in_a_window_that_repeats_a_screen_goes_over_that_screen() {
    let mut desk = Desk::new();
    let onto = Size {
        width: 2000,
        height: 800,
    };
    let source = Stage::own(
        &ScreenWindow(0).name(),
        Size {
            width: 1000,
            height: 800,
        },
        Scale::nearest(1.0).unwrap(),
    );

    desk.shell.show_on(vec![in_window(0, (1000, 800), (0, 0))]);
    desk.shell.repeats_on(vec![Repeating {
        name: ScreenWindow(1).name(),
        turned: Turn::Upright,
        size: onto,
        stage: source.repeated(onto).unwrap(),
    }]);

    goes_as_far_held_as_free(&mut desk, 1, onto, [[0.375, 0.25], [0.5, 0.75]]);
}

#[test]
fn a_window_that_shows_nothing_known_moves_no_pointer() {
    let mut desk = Desk::new();

    desk.shell.show_on(vec![in_window(0, (1000, 800), (0, 0))]);
    pointed(&mut desk, 0, 0.5, 0.5);

    assert_eq!(pointed(&mut desk, 4, 0.1, 0.1), (500, 400));

    desk.hear(Input::MovedInAWindow(moved_in_a_window(4, 100.0, 100.0)));

    let at = desk.shell.pointer().unwrap().at;

    assert_eq!((at.x, at.y), (500, 400));
}
