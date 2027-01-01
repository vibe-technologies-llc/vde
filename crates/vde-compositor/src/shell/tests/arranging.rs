use std::{env, fs, process, time::Duration};

use vde_config::{Large, OnDesktop, OpensAs, Rule, Ruled};
use vde_core::{Edge, Point, Rect};
use vde_wm::{Placement, WindowId};
use wayland_client::protocol::wl_region::WlRegion;
use wayland_protocols::xdg::shell::client::xdg_toplevel::State;

use super::{Desk, LEFT, Pane, Program, screen};
use crate::shell::Piece;

const WHOLE: Rect = Rect::new(0, 0, 1000, 800);
const LEFT_HALF: Rect = Rect::new(0, 0, 500, 800);
const RIGHT_HALF: Rect = Rect::new(500, 0, 500, 800);
const SUPER: u16 = 125;

pub(super) fn arranging() -> Desk {
    let mut desk = Desk::new();

    desk.shell.has_desks(3, false);
    desk.shell.arranges_windows(true);
    desk
}

fn last_told(program: &Program) -> (i32, i32) {
    let (width, height, _) = program.heard.configured.last().unwrap();

    (*width, *height)
}

pub(super) struct Shown {
    pub(super) program: Program,
    pub(super) pane: Pane,
    pub(super) window: WindowId,
}

impl Shown {
    pub(super) fn on(desk: &mut Desk) -> Self {
        let mut program = desk.enter();

        let pane = program.pane();

        desk.talk(&mut program);

        let (width, height) = match last_told(&program) {
            (0, 0) => (200, 100),
            told => told,
        };

        program.show(&pane, width, height);
        desk.talk(&mut program);
        Self {
            program,
            pane,
            window: desk.shell.desktop.latest_first()[0].0,
        }
    }

    pub(super) fn follows(&mut self, desk: &mut Desk) -> (i32, i32) {
        desk.talk(&mut self.program);

        let (width, height) = last_told(&self.program);

        self.program.show(&self.pane, width, height);
        desk.talk(&mut self.program);
        (width, height)
    }

    fn placement(&self, desk: &Desk) -> Placement {
        desk.shell.desktop.window(self.window).unwrap().placement
    }

    pub(super) fn area(&self, desk: &Desk) -> Rect {
        desk.shell
            .area_of_window(desk.shell.desktop.window(self.window).unwrap())
    }
}

#[test]
fn a_window_is_told_its_place_before_it_draws_and_those_there_make_room() {
    let mut desk = arranging();

    let mut first = Shown::on(&mut desk);

    assert_eq!(last_told(&first.program), (1000, 800));

    let mut program = desk.enter();

    let pane = program.pane();

    desk.talk(&mut program);

    let (width, height, states) = program.heard.configured.last().unwrap().clone();

    assert_eq!((width, height), (500, 800));

    for state in [
        State::TiledLeft,
        State::TiledRight,
        State::TiledTop,
        State::TiledBottom,
    ] {
        assert!(states.contains(&state), "{states:?}");
    }

    assert_eq!(first.area(&desk), WHOLE);

    program.show(&pane, 500, 800);
    desk.talk(&mut program);

    assert_eq!(first.follows(&mut desk), (500, 800));
    assert_eq!(desk.areas(), [LEFT_HALF, RIGHT_HALF]);

    pane.toplevel.destroy();
    pane.shell.destroy();
    pane.surface.destroy();
    desk.talk(&mut program);

    assert_eq!(first.follows(&mut desk), (1000, 800));
    assert_eq!(desk.areas(), [WHOLE]);
}

#[test]
fn a_dialog_and_a_window_of_one_size_float_above_the_others() {
    let mut desk = arranging();

    let mut first = Shown::on(&mut desk);

    let dialog = first.program.pane();

    dialog.toplevel.set_parent(Some(&first.pane.toplevel));
    desk.talk(&mut first.program);

    assert_eq!(last_told(&first.program), (0, 0));

    first.program.show(&dialog, 200, 100);
    desk.talk(&mut first.program);

    let mut other = desk.enter();

    let fixed = other.pane();

    fixed.toplevel.set_min_size(300, 200);
    fixed.toplevel.set_max_size(300, 200);
    desk.talk(&mut other);
    other.show(&fixed, 300, 200);
    desk.talk(&mut other);

    assert_eq!(first.area(&desk), WHOLE);
    assert_eq!(
        desk.areas(),
        [
            WHOLE,
            Rect::new(400, 350, 200, 100),
            Rect::new(350, 300, 300, 200)
        ]
    );

    desk.shell.bring(first.window);

    assert_eq!(desk.areas()[0], WHOLE);
}

#[test]
fn a_window_that_becomes_a_dialog_later_floats_from_then_on() {
    let mut desk = arranging();

    let mut first = Shown::on(&mut desk);

    let later = first.program.pane();

    desk.talk(&mut first.program);
    first.program.show(&later, 500, 800);
    desk.talk(&mut first.program);

    assert_eq!(first.area(&desk), LEFT_HALF);

    later.toplevel.set_parent(Some(&first.pane.toplevel));
    desk.talk(&mut first.program);

    assert_eq!(first.area(&desk), WHOLE);

    let told: Vec<(i32, i32)> = first
        .program
        .heard
        .configured
        .iter()
        .rev()
        .take(2)
        .map(|(width, height, _)| (*width, *height))
        .collect();

    assert!(told.contains(&(500, 480)), "{told:?}");
    assert!(told.contains(&(1000, 800)), "{told:?}");
}

#[test]
fn a_window_put_away_leaves_its_room_and_finds_it_again() {
    let mut desk = arranging();

    let mut windows = [(); 3].map(|()| Shown::on(&mut desk));

    windows
        .iter_mut()
        .for_each(|window| _ = window.follows(&mut desk));

    let before = desk.areas();

    desk.shell.minimize(windows[1].window);

    assert_eq!(windows[2].follows(&mut desk), (500, 800));

    let told = windows[1].program.heard.configured.len();

    desk.talk(&mut windows[1].program);

    let sizes = &windows[1].program.heard.configured[told..];

    assert!(
        sizes
            .iter()
            .all(|(width, height, _)| (*width, *height) == (500, 400)),
        "{sizes:?}"
    );

    desk.shell.bring(windows[1].window);
    windows
        .iter_mut()
        .for_each(|window| _ = window.follows(&mut desk));

    let mut after = desk.areas();

    after.sort_by_key(|area| (area.origin.x, area.origin.y));

    assert_eq!(after, before);
}

#[test]
fn a_window_that_filled_the_screen_goes_back_to_its_place() {
    for placement in [Placement::Maximized, Placement::Fullscreen] {
        let mut desk = arranging();

        let first = Shown::on(&mut desk);
        let second = Shown::on(&mut desk);

        desk.shell.turn_the_focused(placement);

        assert_eq!(second.area(&desk), WHOLE);
        assert_eq!(first.area(&desk), LEFT_HALF);

        desk.shell.turn_the_focused(placement);

        assert_eq!(second.placement(&desk), Placement::Arranged);
        assert_eq!(second.area(&desk), RIGHT_HALF);
    }
}

#[test]
fn a_window_that_opens_over_the_whole_screen_has_a_place_to_go_back_to() {
    let mut desk = arranging();

    let first = Shown::on(&mut desk);

    let mut program = desk.enter();

    let pane = program.pane();

    pane.toplevel.set_fullscreen(None);
    desk.talk(&mut program);
    program.show(&pane, 1000, 800);
    desk.talk(&mut program);

    let game = desk.shell.desktop.latest_first()[0].0;

    assert_eq!(first.area(&desk), LEFT_HALF);

    pane.toplevel.unset_fullscreen();
    desk.talk(&mut program);

    assert_eq!(
        desk.shell.desktop.window(game).unwrap().placement,
        Placement::Arranged
    );
    assert_eq!(last_told(&program), (500, 800));
}

#[test]
fn windows_that_are_open_are_arranged_once_it_is_wished_and_float_again_after() {
    let mut desk = Desk::new();

    let mut windows = [(); 2].map(|()| {
        let mut program = desk.enter();

        let pane = program.opened(&mut desk, 200, 100);
        let window = desk.shell.desktop.latest_first()[0].0;

        Shown {
            program,
            pane,
            window,
        }
    });
    let before = desk.areas();

    desk.shell.arranges_windows(true);
    windows
        .iter_mut()
        .for_each(|window| _ = window.follows(&mut desk));

    assert_eq!(desk.areas(), [LEFT_HALF, RIGHT_HALF]);

    desk.shell.turn_the_focused(Placement::Maximized);
    desk.shell.arranges_windows(false);
    desk.shell.turn_the_focused(Placement::Maximized);
    windows
        .iter_mut()
        .for_each(|window| _ = window.follows(&mut desk));

    assert_eq!(desk.areas(), before);
}

#[test]
fn a_window_too_large_for_its_place_is_cut_and_covers_no_other() {
    let mut desk = arranging();

    let mut program = desk.enter();

    let pane = program.pane();

    pane.toplevel.set_min_size(700, 300);
    desk.talk(&mut program);
    program.show(&pane, 1000, 800);
    desk.talk(&mut program);

    let whole: WlRegion = program
        .global::<wayland_client::protocol::wl_compositor::WlCompositor>()
        .create_region(&program.handle, ());

    whole.add(0, 0, 700, 800);
    pane.surface.set_opaque_region(Some(&whole));

    let second = Shown::on(&mut desk);

    desk.talk(&mut program);
    program.show(&pane, 700, 800);
    desk.talk(&mut program);

    assert_eq!(second.area(&desk), RIGHT_HALF);
    assert_eq!(desk.areas(), [LEFT_HALF, RIGHT_HALF]);

    for placed in desk.shell.placed() {
        if placed.piece == Piece::Picture {
            assert!([LEFT_HALF, RIGHT_HALF].contains(&placed.area));
        }
    }
}

#[test]
fn a_window_sent_to_another_desktop_is_arranged_there() {
    let mut desk = arranging();

    let first = Shown::on(&mut desk);
    let second = Shown::on(&mut desk);

    desk.shell.go_straight_to(1, true);

    assert_eq!(second.area(&desk), WHOLE);
    assert_eq!(first.area(&desk), WHOLE);

    desk.shell.send_to_the_desk(second.window, None);

    assert_eq!(second.placement(&desk), Placement::Floating);
}

#[test]
fn a_window_sent_to_the_screen_beside_is_arranged_there() {
    let mut desk = arranging();

    desk.shell
        .show_on(vec![screen("DP-1", 1.0), screen("DP-2", 1.0)]);

    let first = Shown::on(&mut desk);
    let second = Shown::on(&mut desk);
    let third = Shown::on(&mut desk);

    desk.shell.send_the_focused(Edge::Right);

    assert_eq!(third.area(&desk), Rect::new(1000, 0, 1000, 800));
    assert_eq!(second.area(&desk), RIGHT_HALF);

    desk.shell.bring(second.window);
    desk.shell.send_the_focused(Edge::Right);

    assert_eq!(first.area(&desk), WHOLE);
    assert_eq!(third.area(&desk), Rect::new(1000, 0, 500, 800));
    assert_eq!(second.area(&desk), Rect::new(1500, 0, 500, 800));

    desk.shell.show_on(vec![screen("DP-1", 1.0)]);

    let on_the_first: i32 = [&first, &second, &third]
        .map(|window| window.area(&desk).size)
        .iter()
        .map(|size| size.width * size.height)
        .sum();

    assert_eq!(on_the_first, 1000 * 800);

    desk.shell
        .show_on(vec![screen("DP-1", 1.0), screen("DP-2", 1.0)]);

    assert_eq!(first.area(&desk), WHOLE);
    assert_eq!(third.area(&desk), Rect::new(1000, 0, 500, 800));
    assert_eq!(second.area(&desk), Rect::new(1500, 0, 500, 800));
}

#[test]
fn a_window_that_is_pulled_out_floats_and_the_others_close_up_until_it_is_dropped() {
    let mut desk = arranging();

    let first = Shown::on(&mut desk);
    let mut second = Shown::on(&mut desk);

    desk.key(SUPER, true, 1);
    desk.point_at(700, 300);
    desk.press(LEFT);
    desk.point_at(600, 30);

    assert_eq!(second.placement(&desk), Placement::Floating);
    assert_eq!(first.area(&desk), WHOLE);
    assert_eq!(second.follows(&mut desk), (500, 480));

    let landing = desk.shell.landing.as_ref().unwrap().area;

    desk.release(LEFT);
    desk.key(SUPER, false, 1);

    assert_eq!(landing, Rect::new(0, 0, 1000, 400));
    assert_eq!(second.placement(&desk), Placement::Arranged);
    assert_eq!(second.area(&desk), landing);
    assert_eq!(first.area(&desk), Rect::new(0, 400, 1000, 400));
}

#[test]
fn a_window_that_floats_joins_the_others_only_at_the_edge_of_the_screen() {
    let mut desk = arranging();

    let first = Shown::on(&mut desk);
    let mut second = Shown::on(&mut desk);

    desk.shell.float_the_focused_or_not();
    second.follows(&mut desk);

    let drags = |desk: &mut Desk, x, y| {
        let from = second.area(desk).origin;

        desk.key(SUPER, true, 1);
        desk.point_at(from.x + 50, from.y + 50);
        desk.press(LEFT);
        desk.point_at(x, y);
        desk.release(LEFT);
        desk.key(SUPER, false, 1);
    };

    drags(&mut desk, 300, 300);

    assert_eq!(second.placement(&desk), Placement::Floating);
    assert_eq!(second.area(&desk).origin, Point { x: 250, y: 250 });

    drags(&mut desk, 1, 400);

    assert_eq!(second.placement(&desk), Placement::Arranged);
    assert_eq!(second.area(&desk), LEFT_HALF);
    assert_eq!(first.area(&desk), RIGHT_HALF);
}

fn focused(desk: &Desk) -> WindowId {
    desk.shell.desktop.focused().unwrap().id
}

#[test]
fn the_arrows_go_from_window_to_window_and_on_to_the_next_screen() {
    let mut desk = arranging();

    desk.shell
        .show_on(vec![screen("DP-1", 1.0), screen("DP-2", 1.0)]);

    let first = Shown::on(&mut desk);
    let second = Shown::on(&mut desk);
    let third = Shown::on(&mut desk);

    desk.shell.step_the_focused(Edge::Top);

    assert_eq!(focused(&desk), second.window);

    desk.shell.step_the_focused(Edge::Left);

    assert_eq!(focused(&desk), first.window);

    desk.shell.step_the_focused(Edge::Left);

    assert_eq!(focused(&desk), first.window);

    desk.shell.step_the_focused(Edge::Right);

    assert_eq!(focused(&desk), second.window);

    desk.shell.step_the_focused(Edge::Right);

    assert_eq!(focused(&desk), second.window, "nothing is there");

    desk.shell.bring(third.window);
    desk.shell.send_the_focused(Edge::Right);
    desk.shell.bring(second.window);
    desk.shell.step_the_focused(Edge::Right);

    assert_eq!(focused(&desk), third.window);

    desk.shell.step_the_focused(Edge::Left);

    assert_eq!(focused(&desk), second.window);

    desk.shell.float_the_focused_or_not();
    desk.shell.step_the_focused(Edge::Right);

    assert_eq!(focused(&desk), third.window);
}

#[test]
fn a_window_changes_places_with_the_one_beside_and_turns_with_it() {
    let mut desk = arranging();

    let first = Shown::on(&mut desk);
    let second = Shown::on(&mut desk);

    desk.shell.send_the_focused(Edge::Left);

    assert_eq!(second.area(&desk), LEFT_HALF);
    assert_eq!(first.area(&desk), RIGHT_HALF);
    assert_eq!(focused(&desk), second.window);

    desk.shell.turn_the_focused_around();

    assert_eq!(second.area(&desk), Rect::new(0, 0, 1000, 400));
    assert_eq!(first.area(&desk), Rect::new(0, 400, 1000, 400));
}

#[test]
fn a_window_floats_and_takes_a_place_again() {
    let mut desk = arranging();

    let first = Shown::on(&mut desk);
    let mut second = Shown::on(&mut desk);

    desk.shell.float_the_focused_or_not();

    assert_eq!(second.placement(&desk), Placement::Floating);
    assert_eq!(first.area(&desk), WHOLE);
    assert_eq!(second.follows(&mut desk), (500, 480));

    desk.shell.float_the_focused_or_not();

    assert_eq!(second.area(&desk), RIGHT_HALF);

    desk.shell.turn_the_focused(Placement::Maximized);
    desk.shell.float_the_focused_or_not();

    assert_eq!(second.placement(&desk), Placement::Floating);
    assert_eq!(first.area(&desk), WHOLE);
}

#[test]
fn one_desktop_is_arranged_while_the_others_are_not() {
    for arranges in [false, true] {
        let mut desk = arranging();

        desk.shell.arranges_windows(arranges);

        let first = Shown::on(&mut desk);

        assert_eq!(first.placement(&desk) == Placement::Arranged, arranges);

        desk.shell.arrange_the_desk_or_not();

        let here = first.placement(&desk);

        assert_eq!(here == Placement::Arranged, !arranges);

        let second = Shown::on(&mut desk);

        assert_eq!(second.placement(&desk), here);

        desk.shell.go_straight_to(1, true);

        assert_eq!(second.placement(&desk) == Placement::Arranged, arranges);
        assert_eq!(first.placement(&desk), here);

        desk.shell.go_straight_to(0, true);

        assert_eq!(second.placement(&desk), here);

        desk.shell.arrange_the_desk_or_not();

        assert_eq!(first.placement(&desk) == Placement::Arranged, arranges);
        assert_eq!(second.placement(&desk) == Placement::Arranged, arranges);
    }
}

#[test]
fn a_window_goes_to_another_desktop_alone_where_that_is_wished() {
    let mut desk = arranging();

    let first = Shown::on(&mut desk);
    let second = Shown::on(&mut desk);

    desk.shell.goes_along_with_a_window(false);
    desk.shell.go_straight_to(1, true);

    assert_eq!(desk.shell.desktop.desk_of(second.window), Some(1));
    assert_eq!(focused(&desk), first.window);
    assert_eq!(desk.areas(), [WHOLE]);

    desk.shell.go_straight_to(1, false);

    assert_eq!(focused(&desk), second.window);
}

#[test]
fn the_line_between_two_windows_is_dragged_by_its_edge_or_from_anywhere_on_them() {
    const RIGHT: u16 = 0x111;

    let mut desk = arranging();

    let mut first = Shown::on(&mut desk);
    let mut second = Shown::on(&mut desk);

    first.follows(&mut desk);
    desk.point_at(498, 300);
    desk.press(LEFT);
    desk.point_at(598, 300);

    assert_eq!(first.area(&desk), Rect::new(0, 0, 600, 800));

    let _ = second.follows(&mut desk);
    let states = &second.program.heard.configured.last().unwrap().2;

    assert!(states.contains(&State::Resizing));

    desk.release(LEFT);
    first.follows(&mut desk);
    second.follows(&mut desk);
    desk.key(SUPER, true, 1);
    desk.point_at(950, 400);
    desk.press(RIGHT);
    desk.point_at(850, 400);
    desk.release(RIGHT);
    desk.key(SUPER, false, 1);

    assert_eq!(first.area(&desk), LEFT_HALF);
    assert_eq!(second.area(&desk), RIGHT_HALF);

    let states = {
        second.follows(&mut desk);
        &second.program.heard.configured.last().unwrap().2
    };

    assert!(!states.contains(&State::Resizing));
}

#[test]
fn a_maximized_window_resized_with_super_goes_back_to_its_place_and_takes_its_line_along() {
    const RIGHT: u16 = 0x111;

    let mut desk = arranging();

    let mut first = Shown::on(&mut desk);
    let mut second = Shown::on(&mut desk);

    first.follows(&mut desk);

    let floating = desk.shell.desktop.window(second.window).unwrap().floating;

    desk.shell.turn_the_focused(Placement::Maximized);
    second.follows(&mut desk);
    desk.key(SUPER, true, 1);
    desk.point_at(100, 400);
    desk.press(RIGHT);
    desk.point_at(200, 400);
    desk.release(RIGHT);
    desk.key(SUPER, false, 1);

    assert_eq!(second.placement(&desk), Placement::Arranged);
    assert_eq!(second.area(&desk), Rect::new(600, 0, 400, 800));
    assert_eq!(first.area(&desk), Rect::new(0, 0, 600, 800));
    assert_eq!(
        desk.shell.desktop.window(second.window).unwrap().floating,
        floating
    );
}

#[test]
fn a_window_resized_by_hand_is_told_the_next_size_once_it_drew_the_last_one() {
    let mut desk = arranging();

    let mut first = Shown::on(&mut desk);
    let mut second = Shown::on(&mut desk);

    first.follows(&mut desk);
    desk.point_at(498, 300);
    desk.press(LEFT);
    first.follows(&mut desk);

    let before = first.program.heard.configured.len();
    let times_told = |shown: &Shown| shown.program.heard.configured.len() - before;

    for x in 499..=598 {
        desk.point_at(x, 300);
    }

    desk.talk(&mut first.program);

    assert_eq!(times_told(&first), 1);
    assert_eq!(last_told(&first.program), (501, 800));
    assert_eq!(first.area(&desk), Rect::new(0, 0, 600, 800));

    first.follows(&mut desk);

    assert_eq!(times_told(&first), 2);
    assert_eq!(last_told(&first.program), (600, 800));

    first.follows(&mut desk);

    assert_eq!(times_told(&first), 2);

    second.follows(&mut desk);
    second.follows(&mut desk);

    assert_eq!(desk.shell.waits_for_an_owed_picture_until(), None);
}

#[test]
fn a_window_that_never_draws_the_size_it_was_told_hears_of_the_next_one_all_the_same() {
    let mut desk = arranging();

    let mut first = Shown::on(&mut desk);
    let _second = Shown::on(&mut desk);

    first.follows(&mut desk);
    desk.point_at(498, 300);
    desk.press(LEFT);
    desk.point_at(508, 300);
    desk.point_at(548, 300);
    desk.shell.time_is(Duration::from_millis(249));
    desk.talk(&mut first.program);

    assert_eq!(last_told(&first.program), (510, 800));

    desk.shell.time_is(Duration::from_millis(250));
    desk.talk(&mut first.program);

    assert_eq!(last_told(&first.program), (550, 800));

    desk.point_at(598, 300);
    desk.release(LEFT);
    desk.talk(&mut first.program);

    assert_eq!(last_told(&first.program), (600, 800));
    assert_eq!(desk.shell.waits_for_an_owed_picture_until(), None);
}

#[test]
fn the_compositor_that_comes_after_one_that_failed_arranges_the_windows_as_they_were() {
    let path = env::temp_dir().join(format!("vde-arranged-{}", process::id()));
    let later = |seconds| Duration::from_secs(seconds);
    let mut desk = arranging();

    desk.shell.keeps_the_windows_at(path.clone(), later(0));

    let mut program = desk.enter();
    let names = ["First", "Second", "Third", "Fourth"];

    let _panes = names.map(|name| program.named(&mut desk, name));
    let places = |desk: &Desk| {
        let mut places: Vec<(String, Rect)> = desk
            .shell
            .desktop
            .latest_first()
            .into_iter()
            .map(|(id, _)| {
                (
                    desk.shell.toplevels[&id].title.clone(),
                    desk.shell
                        .area_of_window(desk.shell.desktop.window(id).unwrap()),
                )
            })
            .collect();

        places.sort_by(|(one, _), (other, _)| one.cmp(other));
        places
    };
    let second = desk.shell.desktop.latest_first()[2].0;

    desk.shell.put(second, Placement::Floating);
    desk.shell.put(second, Placement::Arranged);
    desk.shell.put(second, Placement::Fullscreen);
    desk.shell.go_straight_to(2, false);
    desk.shell.arrange_the_desk_or_not();
    desk.shell.go_straight_to(0, false);

    let before = places(&desk);

    desk.shell.was_stale(Duration::ZERO);
    desk.shell.time_is(later(1));
    drop(desk);

    let mut desk = arranging();

    desk.shell.keeps_the_windows_at(path.clone(), later(2));

    let mut program = desk.enter();

    let _panes = ["Third", "Second", "Fourth", "First"].map(|name| program.named(&mut desk, name));

    assert_eq!(places(&desk), before);
    assert!(desk.shell.arranges_on("DP-1", 0));
    assert!(!desk.shell.arranges_on("DP-1", 2));

    fs::remove_file(path).unwrap();
}

#[test]
fn a_program_that_opens_as_normal_by_its_rule_floats_until_it_is_arranged_by_hand() {
    let mut desk = arranging();

    desk.shell.is_ruled_by(&[Rule {
        program: "org.example.Notes".to_owned(),
        ruled: Ruled {
            opens_as: Some(OpensAs::Normal),
            size: Some(Large {
                width: 640,
                height: 480,
            }),
            ..Ruled::default()
        },
        ..Rule::default()
    }]);

    let other = Shown::on(&mut desk);
    let mut program = desk.enter();

    let pane = program.uncommitted();

    pane.toplevel.set_app_id("org.example.Notes".to_owned());
    pane.surface.commit();
    desk.talk(&mut program);

    assert_eq!(last_told(&program), (640, 480));

    program.show(&pane, 640, 480);
    desk.talk(&mut program);

    let notes = desk.shell.desktop.latest_first()[0].0;
    let placement = |desk: &Desk| desk.shell.desktop.window(notes).unwrap().placement;

    assert_eq!(placement(&desk), Placement::Floating);
    assert_eq!(other.area(&desk), Rect::new(0, 0, 1000, 800));

    desk.shell.arranges_windows(false);
    desk.shell.arranges_windows(true);

    assert_eq!(placement(&desk), Placement::Floating);

    desk.shell.float_the_focused_or_not();

    assert_eq!(placement(&desk), Placement::Arranged);
}

fn on_all_desktops() -> [Rule; 1] {
    [Rule {
        program: "org.example.Notes".to_owned(),
        ruled: Ruled {
            desktop: Some(OnDesktop::All),
            ..Ruled::default()
        },
        ..Rule::default()
    }]
}

#[test]
fn a_window_that_its_rule_keeps_on_all_desktops_floats_on_each_of_them() {
    let mut desk = arranging();

    desk.shell.is_ruled_by(&on_all_desktops());

    let other = Shown::on(&mut desk);
    let mut program = desk.enter();

    let pane = program.uncommitted();

    pane.toplevel.set_app_id("org.example.Notes".to_owned());
    pane.surface.commit();
    desk.talk(&mut program);

    assert_eq!(last_told(&program), (0, 0));

    program.show(&pane, 300, 200);
    desk.talk(&mut program);

    let notes = desk.shell.desktop.latest_first()[0].0;
    let lies = |desk: &Desk| {
        let known = desk.shell.desktop.window(notes).unwrap();

        (known.desk, known.placement, known.floating.size)
    };
    let floats = (None, Placement::Floating, Rect::new(0, 0, 300, 200).size);

    assert_eq!(lies(&desk), floats);
    assert_eq!(other.area(&desk), WHOLE);

    desk.shell.go_straight_to(1, false);

    let there = Shown::on(&mut desk);

    assert_eq!(lies(&desk), floats);
    assert_eq!(there.area(&desk), WHOLE);
}

#[test]
fn an_arranged_window_floats_once_a_rule_keeps_it_on_all_desktops() {
    let mut desk = arranging();

    let other = Shown::on(&mut desk);
    let mut program = desk.enter();

    let pane = program.uncommitted();

    pane.toplevel.set_app_id("org.example.Notes".to_owned());
    pane.surface.commit();
    desk.talk(&mut program);
    program.show(&pane, 500, 800);
    desk.talk(&mut program);

    let notes = desk.shell.desktop.latest_first()[0].0;
    let placement = |desk: &Desk| desk.shell.desktop.window(notes).unwrap().placement;

    assert_eq!(placement(&desk), Placement::Arranged);

    desk.shell.is_ruled_by(&on_all_desktops());

    assert_eq!(placement(&desk), Placement::Floating);
    assert_eq!(other.area(&desk), WHOLE);
}

#[test]
fn a_maximized_window_stays_so_where_nothing_is_arranged() {
    let mut desk = arranging();

    desk.shell.arranges_windows(false);

    let window = Shown::on(&mut desk);

    desk.shell.turn_the_focused(Placement::Maximized);
    desk.shell.float_the_focused_or_not();

    assert_eq!(window.placement(&desk), Placement::Maximized);
}

#[test]
fn a_window_whose_way_through_the_tree_cannot_be_read_comes_back_all_the_same() {
    let path = env::temp_dir().join(format!("vde-unreadable-way-{}", process::id()));
    let later = |seconds| Duration::from_secs(seconds);
    let mut desk = arranging();

    desk.shell.keeps_the_windows_at(path.clone(), later(0));

    let mut program = desk.enter();

    let _pane = program.named(&mut desk, "Notes");
    let notes = desk.shell.desktop.latest_first()[0].0;

    desk.shell.send_to_the_desk(notes, Some(2));
    desk.shell.was_stale(Duration::ZERO);
    desk.shell.time_is(later(1));
    drop(desk);

    let kept = fs::read_to_string(&path).unwrap();
    let the_root = kept.strip_suffix("\tDP-1\t\n").unwrap();

    fs::write(&path, format!("{the_root}\tDP-1\tnowhere?\n")).unwrap();

    let mut desk = arranging();

    desk.shell.keeps_the_windows_at(path.clone(), later(2));

    let mut program = desk.enter();

    let _pane = program.named(&mut desk, "Notes");
    let notes = desk.shell.desktop.latest_first()[0].0;
    let known = desk.shell.desktop.window(notes).unwrap();

    assert_eq!(
        (known.desk, known.placement),
        (Some(2), Placement::Arranged)
    );
    assert!(desk.shell.desktop.is_rooted(notes));

    fs::remove_file(path).unwrap();
}

#[test]
fn a_line_stops_where_a_window_beside_it_can_be_no_smaller() {
    let mut desk = arranging();

    let mut first = Shown::on(&mut desk);
    let mut second = Shown::on(&mut desk);

    first.pane.toplevel.set_min_size(430, 100);
    second.pane.toplevel.set_min_size(300, 100);

    for window in [&mut first, &mut second] {
        window.pane.surface.commit();
        window.follows(&mut desk);
    }

    desk.point_at(498, 300);
    desk.press(LEFT);

    for (x, width) in [(100, 430), (980, 700), (600, 602)] {
        desk.point_at(x, 300);

        assert_eq!(first.area(&desk), Rect::new(0, 0, width, 800));
    }
}

#[test]
fn a_picture_that_is_late_keeps_to_the_side_that_does_not_move() {
    let mut desk = arranging();

    let mut first = Shown::on(&mut desk);
    let mut second = Shown::on(&mut desk);

    first.follows(&mut desk);
    second.follows(&mut desk);
    desk.point_at(498, 300);
    desk.press(LEFT);

    let pictures = |desk: &Desk| -> Vec<(Rect, Option<Rect>)> {
        desk.shell
            .placed()
            .iter()
            .filter(|placed| placed.piece == Piece::Picture)
            .map(|placed| (placed.area, placed.uncut))
            .collect()
    };

    desk.point_at(598, 300);

    assert_eq!(
        pictures(&desk),
        [
            (LEFT_HALF, None),
            (Rect::new(600, 0, 400, 800), Some(RIGHT_HALF))
        ]
    );

    desk.point_at(398, 300);

    assert_eq!(
        pictures(&desk),
        [
            (Rect::new(0, 0, 400, 800), Some(LEFT_HALF)),
            (RIGHT_HALF, None)
        ]
    );
}
