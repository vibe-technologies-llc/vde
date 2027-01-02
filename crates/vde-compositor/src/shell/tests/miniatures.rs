use std::time::Duration;

use vde_color::Stored;
use vde_core::{DmaBuf, Rect, Size};
use vde_protocol::client::{vde_miniatures_v1::VdeMiniaturesV1, vde_shell_v1::VdeShellV1};
use wayland_client::delegate_noop;
use wayland_protocols::xdg::shell::client::{
    xdg_positioner::{Anchor, Gravity},
    xdg_toplevel::State,
};

use super::{Desk, Heard, Menu, Pane, Program, Stale, locking::Locker, parts, parts::PART, screen};
use crate::shell::{Laid, Piece, Placed, Subject, filling::Spoilt, toplevels::identifier_of};

const LEAF: Size = Size {
    width: 500,
    height: 300,
};
const BESIDE: Rect = Rect::new(100, 0, 40, 32);

delegate_noop!(Heard: VdeMiniaturesV1);

struct Leaf {
    shell: Program,
    part: parts::Part,
    menu: Menu,
    made: VdeMiniaturesV1,
}

const fn ms(count: u64) -> Duration {
    Duration::from_millis(count)
}

fn raised_on(
    desk: &mut Desk,
    shell: &mut Program,
    part: &parts::Part,
    beside: Rect,
) -> (Menu, VdeMiniaturesV1) {
    let positioner = shell.positioner(beside, LEAF);
    let menu = shell.made_menu(None, &positioner, |popup| part.raw.get_popup(popup));
    let made = shell
        .global::<VdeShellV1>()
        .get_miniatures(&menu.surface, &shell.handle, ());

    desk.talk(shell);
    menu.shell.ack_configure(shell.heard.serial.unwrap());
    menu.surface
        .attach(Some(&shell.buffer(LEAF.width, LEAF.height)), 0, 0);
    menu.surface.commit();
    desk.talk(shell);

    (menu, made)
}

fn a_leaf_beside(desk: &mut Desk, beside: Rect) -> Leaf {
    let mut shell = desk.let_in(PART);

    let part = shell.shown_part(desk, parts::panel);
    let (menu, made) = raised_on(desk, &mut shell, &part, beside);

    Leaf {
        shell,
        part,
        menu,
        made,
    }
}

fn a_leaf(desk: &mut Desk) -> Leaf {
    a_leaf_beside(desk, BESIDE)
}

impl Leaf {
    fn shows(&mut self, desk: &mut Desk, places: &[(&str, Rect)]) {
        self.made.clear();

        for (window, Rect { origin, size }) in places {
            self.made.show(
                (*window).to_owned(),
                origin.x,
                origin.y,
                size.width,
                size.height,
            );
        }

        self.menu.surface.commit();
        desk.talk(&mut self.shell);
    }
}

fn identifiers(desk: &Desk) -> Vec<String> {
    let mut windows: Vec<_> = desk.shell.toplevels.keys().copied().collect();

    windows.sort_by_key(|window| window.0);
    windows.into_iter().map(identifier_of).collect()
}

impl Desk {
    fn small(&self) -> Vec<Placed> {
        self.shell
            .laid(Subject::AllAtRest)
            .into_iter()
            .filter_map(|laid| match laid {
                Laid::Picture(placed) => Some(*placed),
                Laid::Plate(_) => None,
            })
            .filter(|placed| placed.is_a_miniature)
            .collect()
    }

    fn small_areas(&self) -> Vec<Rect> {
        self.small()
            .into_iter()
            .filter(|placed| placed.piece == Piece::Picture)
            .map(|placed| placed.area)
            .collect()
    }
}

fn a_window(desk: &mut Desk, (width, height): (i32, i32)) -> (Program, Pane) {
    let mut program = desk.enter();

    let pane = program.opened(desk, width, height);

    program.heard.configured.clear();
    (program, pane)
}

fn told_to_rest(desk: &mut Desk, program: &mut Program) -> Vec<bool> {
    desk.talk(program);
    std::mem::take(&mut program.heard.configured)
        .into_iter()
        .map(|(.., states)| states.contains(&State::Suspended))
        .collect()
}

#[test]
fn a_window_is_drawn_small_in_the_middle_of_its_place_on_the_leaf_and_never_stretched() {
    let mut desk = Desk::new();

    let _windows = [
        a_window(&mut desk, (400, 200)),
        a_window(&mut desk, (80, 40)),
    ];
    let names = identifiers(&desk);
    let mut leaf = a_leaf(&mut desk);

    leaf.shows(
        &mut desk,
        &[
            (&names[0], Rect::new(20, 30, 200, 150)),
            (&names[1], Rect::new(240, 30, 200, 150)),
        ],
    );

    assert_eq!(
        desk.small_areas(),
        [Rect::new(120, 87, 200, 100), Rect::new(400, 117, 80, 40)]
    );
    assert!(desk.small().iter().all(|placed| {
        placed
            .round
            .is_some_and(|round| round.area.contains(&placed.area) && round.corner > 0.0)
    }));
}

#[test]
fn a_film_drawn_small_is_read_as_the_large_one_is() {
    let mut desk = Desk::that_takes_films();

    let (mut program, pane) = a_window(&mut desk, (64, 32));

    program.shows_a_film(&pane, DmaBuf::NV12, (64, 32));
    desk.talk(&mut program);

    let names = identifiers(&desk);
    let mut leaf = a_leaf(&mut desk);

    leaf.shows(&mut desk, &[(&names[0], Rect::new(20, 30, 32, 16))]);

    let small = desk.small();

    assert_eq!(small.len(), 1);
    assert_eq!(small[0].stored, Stored::usual_for_yuv(32));
}

#[test]
fn what_is_drawn_small_lies_right_above_its_leaf() {
    let mut desk = Desk::new();

    let _window = a_window(&mut desk, (400, 200));
    let names = identifiers(&desk);
    let mut leaf = a_leaf(&mut desk);

    leaf.shows(&mut desk, &[(&names[0], Rect::new(20, 30, 200, 150))]);

    let all = desk.shell.cast().placed;
    let leaf_at = all
        .iter()
        .position(|placed| placed.area.size == LEAF)
        .unwrap();

    assert!(all[leaf_at + 1].is_a_miniature);
    assert!(
        all.iter()
            .take(leaf_at + 1)
            .all(|placed| !placed.is_a_miniature)
    );
}

#[test]
fn a_window_drawn_small_is_placed_by_lengths_on_a_screen_of_a_fractional_scale() {
    let mut desk = Desk::new();

    desk.shell.show_on(vec![screen("DP-1", 1.25)]);

    let _window = a_window(&mut desk, (400, 200));
    let names = identifiers(&desk);
    let mut leaf = a_leaf(&mut desk);

    leaf.shows(&mut desk, &[(&names[0], Rect::new(20, 30, 200, 150))]);

    assert_eq!(desk.small_areas(), [Rect::new(120, 87, 200, 100)]);
}

#[test]
fn where_windows_are_seen_holds_from_the_next_commit_of_the_leaf() {
    let mut desk = Desk::new();

    let _window = a_window(&mut desk, (400, 200));
    let names = identifiers(&desk);
    let mut leaf = a_leaf(&mut desk);

    leaf.made.show(names[0].clone(), 0, 0, 100, 100);
    desk.talk(&mut leaf.shell);

    assert_eq!(desk.small_areas(), []);

    leaf.menu.surface.commit();
    desk.talk(&mut leaf.shell);

    assert_eq!(desk.small_areas().len(), 1);

    leaf.menu.surface.commit();
    desk.talk(&mut leaf.shell);

    assert_eq!(desk.small_areas().len(), 1);

    leaf.shows(&mut desk, &[]);

    assert_eq!(desk.small_areas(), []);
}

#[test]
fn a_window_put_away_or_on_another_desktop_is_still_seen_on_the_leaf() {
    let mut desk = Desk::new();

    desk.shell.has_desks(2, false);

    let _elsewhere = a_window(&mut desk, (400, 200));

    let sent = desk.shell.desktop.lowest_first().next().unwrap().id;

    desk.shell.send_to_the_desk(sent, Some(1));

    let _put_away = a_window(&mut desk, (200, 200));
    let names = identifiers(&desk);

    desk.shell.minimize_the_focused();

    let mut leaf = a_leaf(&mut desk);

    leaf.shows(
        &mut desk,
        &[
            (&names[0], Rect::new(0, 0, 100, 100)),
            (&names[1], Rect::new(200, 0, 100, 100)),
        ],
    );

    assert_eq!(desk.areas().len(), 2);
    assert_eq!(desk.small_areas().len(), 2);
}

#[test]
fn a_window_that_closes_leaves_its_place_empty() {
    let mut desk = Desk::new();

    let (mut program, pane) = a_window(&mut desk, (400, 200));
    let _other = a_window(&mut desk, (400, 200));
    let names = identifiers(&desk);
    let mut leaf = a_leaf(&mut desk);

    leaf.shows(
        &mut desk,
        &[
            (&names[0], Rect::new(0, 0, 100, 100)),
            (&names[1], Rect::new(200, 0, 100, 100)),
        ],
    );
    pane.toplevel.destroy();
    pane.shell.destroy();
    pane.surface.destroy();
    desk.talk(&mut program);

    assert_eq!(desk.small_areas(), [Rect::new(300, 57, 100, 50)]);
}

#[test]
fn a_window_that_is_not_there_is_left_out() {
    let mut desk = Desk::new();

    let _window = a_window(&mut desk, (400, 200));
    let mut leaf = a_leaf(&mut desk);

    leaf.shows(&mut desk, &[("vde-0-99", Rect::new(0, 0, 100, 100))]);

    assert_eq!(desk.small_areas(), []);
}

#[test]
fn what_is_drawn_small_goes_with_the_object_and_with_the_leaf() {
    let mut desk = Desk::new();

    let _window = a_window(&mut desk, (400, 200));
    let names = identifiers(&desk);
    let mut leaf = a_leaf(&mut desk);

    leaf.shows(&mut desk, &[(&names[0], Rect::new(0, 0, 100, 100))]);
    leaf.made.destroy();
    desk.talk(&mut leaf.shell);

    assert_eq!(desk.small_areas(), []);

    leaf.made = leaf.shell.global::<VdeShellV1>().get_miniatures(
        &leaf.menu.surface,
        &leaf.shell.handle,
        (),
    );
    leaf.shows(&mut desk, &[(&names[0], Rect::new(0, 0, 100, 100))]);

    assert_eq!(desk.small_areas().len(), 1);

    leaf.menu.popup.destroy();
    leaf.menu.shell.destroy();
    leaf.menu.surface.destroy();
    desk.talk(&mut leaf.shell);

    assert_eq!(desk.small_areas(), []);
}

#[test]
fn nothing_is_drawn_small_while_the_session_is_locked() {
    let mut desk = Desk::new();

    let _locker = Locker::enters(&mut desk);
    let _window = a_window(&mut desk, (400, 200));
    let names = identifiers(&desk);
    let mut leaf = a_leaf(&mut desk);

    leaf.shows(&mut desk, &[(&names[0], Rect::new(0, 0, 100, 100))]);
    desk.shell.ask_to_lock();

    assert_eq!(desk.small_areas(), []);
    assert_eq!(desk.shell.paces_what_is_out_of_sight_next(), None);
}

#[test]
fn a_surface_has_the_windows_drawn_small_on_it_once() {
    let mut desk = Desk::new();

    let mut leaf = a_leaf(&mut desk);

    let _again = leaf.shell.global::<VdeShellV1>().get_miniatures(
        &leaf.menu.surface,
        &leaf.shell.handle,
        (),
    );

    assert!(!desk.is_heard_by(&mut leaf.shell));
    assert_eq!(leaf.shell.fault().map(|(_, code)| code), Some(2));
}

#[test]
fn a_window_drawn_small_is_neither_clicked_nor_captured_there() {
    let mut desk = Desk::new();

    let _window = a_window(&mut desk, (400, 200));
    let names = identifiers(&desk);
    let mut leaf = a_leaf(&mut desk);

    leaf.shows(&mut desk, &[(&names[0], Rect::new(20, 20, 200, 150))]);

    let small = desk.small_areas()[0];
    let inside = (
        f64::from(small.origin.x) + 5.0,
        f64::from(small.origin.y) + 5.0,
    );
    let window = desk.shell.desktop.lowest_first().next().unwrap().id;
    let below = desk.shell.below(inside).unwrap();

    assert_eq!(desk.shell.window_of(below.surface), None);
    assert_eq!(desk.shell.placed_of(Subject::Window(window)).len(), 1);
    assert!(
        desk.shell
            .placed_of(Subject::Window(window))
            .iter()
            .all(|placed| !placed.is_a_miniature)
    );
}

#[test]
fn a_window_that_draws_is_drawn_anew_on_the_screen_of_the_leaf_too() {
    let mut desk = Desk::new();

    desk.shell
        .show_on(vec![screen("DP-1", 1.0), screen("DP-2", 1.0)]);

    let (mut program, pane) = a_window(&mut desk, (400, 200));

    let moved = desk.shell.desktop.lowest_first().next().unwrap().id;

    desk.shell.bring_to_a_screen(moved, "DP-2".to_owned());

    let names = identifiers(&desk);
    let _ = program.heard.configured.drain(..);

    desk.talk(&mut program);
    desk.shell.was_stale(Duration::ZERO);

    let mut draws = |desk: &mut Desk| {
        pane.surface.attach(Some(&program.buffer(400, 200)), 0, 0);
        pane.surface.damage(0, 0, 1, 1);
        pane.surface.commit();
        desk.talk(&mut program);
        desk.shell.was_stale(Duration::ZERO)
    };

    assert!(!draws(&mut desk).is_on("DP-1"));

    let mut leaf = a_leaf(&mut desk);

    leaf.shows(&mut desk, &[(&names[0], Rect::new(0, 0, 100, 100))]);
    desk.shell.was_stale(Duration::ZERO);

    let stale = draws(&mut desk);

    assert!(stale.is_on("DP-1") && stale.is_on("DP-2"));
    assert_ne!(stale, Stale::Everywhere);
}

#[test]
fn a_window_put_away_draws_anew_only_where_it_is_seen_small() {
    let mut desk = Desk::new();

    let (mut program, pane) = a_window(&mut desk, (400, 200));
    let names = identifiers(&desk);

    desk.shell.minimize_the_focused();
    desk.shell.was_stale(Duration::ZERO);

    let mut draws = |desk: &mut Desk| {
        pane.surface.attach(Some(&program.buffer(400, 200)), 0, 0);
        pane.surface.damage(0, 0, 1, 1);
        pane.surface.commit();
        desk.talk(&mut program);
        desk.shell.was_stale(Duration::ZERO)
    };

    assert_eq!(draws(&mut desk), Stale::Nowhere);

    let mut leaf = a_leaf(&mut desk);

    leaf.shows(&mut desk, &[(&names[0], Rect::new(0, 0, 100, 100))]);
    desk.shell.was_stale(Duration::ZERO);

    assert_eq!(
        draws(&mut desk),
        Stale::On(vec![Spoilt {
            screen: "DP-1".to_owned(),
            only_in: None,
        }])
    );

    leaf.made.destroy();
    desk.talk(&mut leaf.shell);
    desk.shell.was_stale(Duration::ZERO);

    assert_eq!(draws(&mut desk), Stale::Nowhere);
}

#[test]
fn a_window_put_away_counts_as_seen_while_it_is_drawn_small() {
    let mut desk = Desk::new();

    let (mut program, _pane) = a_window(&mut desk, (400, 200));
    let names = identifiers(&desk);

    desk.shell.minimize_the_focused();

    assert_eq!(told_to_rest(&mut desk, &mut program), [true]);

    let mut leaf = a_leaf(&mut desk);

    assert_eq!(told_to_rest(&mut desk, &mut program), [true]);

    leaf.shows(&mut desk, &[(&names[0], Rect::new(0, 0, 100, 100))]);

    assert_eq!(told_to_rest(&mut desk, &mut program), [false]);

    leaf.part.raw.destroy();
    desk.talk(&mut leaf.shell);

    assert_eq!(told_to_rest(&mut desk, &mut program), [true, true]);
}

#[test]
fn a_window_out_of_sight_is_asked_for_a_picture_twice_a_second_while_it_is_drawn_small() {
    let mut desk = Desk::new();

    let (mut program, pane) = a_window(&mut desk, (400, 200));
    let names = identifiers(&desk);

    desk.shell.minimize_the_focused();

    let asks = |desk: &mut Desk, program: &mut Program| {
        pane.surface.frame(&program.handle, ());
        pane.surface.commit();
        desk.talk(program);
    };

    asks(&mut desk, &mut program);
    desk.shell.time_is(ms(10_000));
    desk.talk(&mut program);

    assert_eq!(program.heard.done, []);

    let mut leaf = a_leaf(&mut desk);

    leaf.shows(&mut desk, &[(&names[0], Rect::new(0, 0, 100, 100))]);
    desk.shell.time_is(ms(10_000));
    desk.talk(&mut program);

    assert_eq!(program.heard.done, [10_000]);
    assert_eq!(desk.shell.has_to_look_at(), None);

    asks(&mut desk, &mut program);

    assert_eq!(desk.shell.has_to_look_at(), Some(ms(10_500)));

    desk.shell.time_is(ms(10_499));
    desk.talk(&mut program);

    assert_eq!(program.heard.done.len(), 1);

    desk.shell.time_is(ms(10_500));
    desk.talk(&mut program);

    assert_eq!(program.heard.done, [10_000, 10_500]);

    leaf.made.destroy();
    desk.talk(&mut leaf.shell);
    asks(&mut desk, &mut program);
    desk.shell.time_is(ms(20_000));
    desk.talk(&mut program);

    assert_eq!(program.heard.done.len(), 2);
}

#[test]
fn a_leaf_glides_to_where_it_is_put_next_and_takes_its_windows_along() {
    let mut desk = Desk::moving();

    let _window = a_window(&mut desk, (400, 200));
    let names = identifiers(&desk);
    let mut leaf = a_leaf(&mut desk);

    leaf.shows(&mut desk, &[(&names[0], Rect::new(20, 20, 200, 150))]);
    desk.at(ms(0));
    desk.at(ms(5000));

    let first = desk.small_as_it_moves();
    let positioner = leaf.shell.positioner(Rect::new(400, 0, 40, 32), LEAF);

    leaf.menu.popup.reposition(&positioner, 1);
    desk.talk(&mut leaf.shell);
    leaf.menu
        .shell
        .ack_configure(leaf.shell.heard.serial.unwrap());
    leaf.menu.surface.commit();
    desk.talk(&mut leaf.shell);
    desk.at(ms(5000));
    desk.at(ms(5030));

    let on_its_way = desk.small_as_it_moves();

    desk.at(ms(9000));

    let arrived = desk.small_as_it_moves();

    assert_eq!(arrived.origin.x, first.origin.x + 300);
    assert_eq!(on_its_way.size, first.size);
    assert!(on_its_way.origin.x > first.origin.x && on_its_way.origin.x < arrived.origin.x);
}

#[test]
fn a_leaf_that_gets_another_size_beside_the_same_button_has_it_at_once() {
    const A_BUTTON: Rect = Rect::new(400, 0, 40, 32);

    let mut desk = Desk::moving();

    let _window = a_window(&mut desk, (400, 200));
    let names = identifiers(&desk);
    let mut leaf = a_leaf_beside(&mut desk, A_BUTTON);

    leaf.shows(&mut desk, &[(&names[0], Rect::new(20, 20, 200, 150))]);
    desk.at(ms(0));
    desk.at(ms(5000));

    let smaller = Size {
        width: LEAF.width - 40,
        height: LEAF.height - 60,
    };
    let positioner = leaf.shell.positioner(A_BUTTON, smaller);

    positioner.set_anchor(Anchor::Bottom);
    positioner.set_gravity(Gravity::Bottom);
    leaf.menu.popup.reposition(&positioner, 1);
    desk.talk(&mut leaf.shell);
    leaf.menu
        .shell
        .ack_configure(leaf.shell.heard.serial.unwrap());
    leaf.menu.surface.attach(
        Some(&leaf.shell.buffer(smaller.width, smaller.height)),
        0,
        0,
    );
    leaf.menu.surface.commit();
    desk.talk(&mut leaf.shell);
    desk.at(ms(5000));
    desk.at(ms(5030));

    let at_once = desk.small_as_it_moves();

    desk.at(ms(9000));

    assert_eq!(at_once, desk.small_as_it_moves());
}

impl Desk {
    fn small_as_it_moves(&self) -> Rect {
        self.shell
            .laid(Subject::AllAsItMoves)
            .into_iter()
            .find_map(|laid| match laid {
                Laid::Picture(placed) if placed.is_a_miniature => Some(placed.area),
                _ => None,
            })
            .unwrap()
    }
}

#[test]
fn a_leaf_opened_anew_where_one_was_goes_on_from_it_without_growing_again() {
    let mut desk = Desk::moving();

    let _window = a_window(&mut desk, (400, 200));
    let names = identifiers(&desk);
    let mut leaf = a_leaf(&mut desk);

    leaf.shows(&mut desk, &[(&names[0], Rect::new(20, 20, 200, 150))]);
    desk.at(ms(0));
    desk.at(ms(5000));
    leaf.menu.popup.destroy();
    leaf.menu.shell.destroy();
    leaf.menu.surface.destroy();
    desk.talk(&mut leaf.shell);
    desk.at(ms(5000));

    (leaf.menu, leaf.made) = raised_on(&mut desk, &mut leaf.shell, &leaf.part, BESIDE);
    leaf.shows(&mut desk, &[(&names[0], Rect::new(20, 20, 200, 150))]);
    desk.at(ms(5001));

    assert!(
        desk.shell
            .laid(Subject::AllAsItMoves)
            .into_iter()
            .all(|laid| matches!(laid, Laid::Picture(placed) if placed.opacity > 0.75))
    );
}
