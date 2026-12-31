use std::time::Duration;

use vde_config::Typing;
use vde_core::Rect;
use vde_input::Input;
use vde_wm::WindowId;
use wayland_protocols::{
    wp::pointer_constraints::zv1::client::zwp_pointer_constraints_v1::{
        Lifetime, ZwpPointerConstraintsV1,
    },
    xdg::shell::client::xdg_toplevel::State,
};
use wayland_protocols_wlr::layer_shell::v1::client::{
    zwlr_layer_shell_v1::Layer, zwlr_layer_surface_v1::KeyboardInteractivity,
};

use super::{Desk, LEFT, Pane, Program, Typed, locking::Locker, watcher::watching};

const LEFT_WINDOW: Rect = Rect::new(100, 100, 300, 200);
const RIGHT_WINDOW: Rect = Rect::new(300, 100, 300, 200);
const ON_THE_LEFT: (i32, i32) = (150, 150);
const ON_THE_RIGHT: (i32, i32) = (550, 150);
const ON_BOTH: (i32, i32) = (350, 150);
const ON_THE_WALLPAPER: (i32, i32) = (900, 700);

const fn ms(count: u64) -> Duration {
    Duration::from_millis(count)
}

struct Two {
    desk: Desk,
    left: (Program, Pane),
    right: (Program, Pane),
    ids: [WindowId; 2],
}

impl Two {
    fn beside_each_other(typing: Typing, comes_forward: bool) -> Self {
        let mut desk = Desk::new();

        desk.shell.is_typed_into_by(typing, ms(120), comes_forward);

        let mut left = desk.enter();
        let mut right = desk.enter();

        let _keys = (left.seat(), right.seat());
        let panes = (
            left.opened(&mut desk, 300, 200),
            right.opened(&mut desk, 300, 200),
        );
        let ids: Vec<WindowId> = desk
            .shell
            .desktop
            .lowest_first()
            .map(|window| window.id)
            .collect();
        let ids = [ids[0], ids[1]];

        desk.shell.desktop.lies_at(ids[0], LEFT_WINDOW);
        desk.shell.desktop.lies_at(ids[1], RIGHT_WINDOW);

        Self {
            desk,
            left: (left, panes.0),
            right: (right, panes.1),
            ids,
        }
    }

    fn following() -> Self {
        Self::beside_each_other(Typing::Follows, false)
    }

    fn point_at(&mut self, (x, y): (i32, i32)) {
        self.desk.point_at(x, y);
    }

    fn rests_until(&mut self, count: u64) {
        self.desk.shell.time_is(ms(count));
    }

    fn has_the_keys(&self) -> WindowId {
        self.desk.shell.desktop.focused().unwrap().id
    }

    fn is_on_top(&self) -> WindowId {
        self.desk
            .shell
            .desktop
            .lowest_first()
            .next_back()
            .unwrap()
            .id
    }

    fn assert_the_keys_stay_on_the_right(&mut self) {
        self.rests_until(10_000);

        assert_eq!(self.has_the_keys(), self.ids[1]);
        assert_eq!(self.desk.shell.follows_the_pointer_at(), None);
    }
}

#[test]
fn a_window_is_typed_into_only_after_a_click_unless_another_way_was_chosen() {
    let mut two = Two::beside_each_other(Typing::Click, true);

    two.point_at(ON_THE_LEFT);

    assert_eq!(two.desk.shell.has_to_look_at(), None);

    two.assert_the_keys_stay_on_the_right();
}

#[test]
fn the_window_the_pointer_rests_on_is_typed_into_after_a_moment() {
    let mut two = Two::following();

    two.desk.talk(&mut two.left.0);
    two.left.0.heard.typed.clear();
    two.point_at(ON_THE_LEFT);

    assert_eq!(two.desk.shell.has_to_look_at(), Some(ms(120)));

    two.rests_until(119);

    assert_eq!(two.has_the_keys(), two.ids[1]);

    two.rests_until(120);
    two.desk.talk(&mut two.left.0);

    assert_eq!(two.has_the_keys(), two.ids[0]);
    assert!(two.left.0.heard.typed.contains(&Typed::Enter));
    assert!(
        two.left
            .0
            .heard
            .configured
            .last()
            .is_some_and(|(.., states)| states.contains(&State::Activated))
    );
    assert_eq!(two.desk.shell.has_to_look_at(), None);
    assert_eq!(two.is_on_top(), two.ids[1]);
}

#[test]
fn how_long_the_pointer_rests_first_is_the_persons_choice() {
    let mut two = Two::following();

    two.desk
        .shell
        .is_typed_into_by(Typing::Follows, ms(300), true);
    two.point_at(ON_THE_LEFT);
    two.rests_until(299);

    assert_eq!(two.has_the_keys(), two.ids[1]);

    two.rests_until(300);

    assert_eq!(two.has_the_keys(), two.ids[0]);
    assert_eq!(two.is_on_top(), two.ids[1]);
    assert_eq!(two.desk.shell.has_to_look_at(), Some(ms(680)));

    two.rests_until(680);

    assert_eq!(two.is_on_top(), two.ids[0]);
}

#[test]
fn a_window_is_typed_into_at_once_where_the_pointer_need_not_rest() {
    let mut two = Two::following();

    two.desk
        .shell
        .is_typed_into_by(Typing::Follows, ms(0), false);
    two.point_at(ON_THE_LEFT);
    two.rests_until(0);

    assert_eq!(two.has_the_keys(), two.ids[0]);

    two.point_at(ON_THE_RIGHT);
    two.rests_until(0);

    assert_eq!(two.has_the_keys(), two.ids[1]);
}

#[test]
fn a_mouse_that_is_moved_counts_like_a_pointer_that_names_a_place() {
    let mut two = Two::following();

    two.point_at(ON_THE_RIGHT);
    two.desk.hear(Input::moved(-400.0, 0.0));
    two.rests_until(120);

    assert_eq!(two.has_the_keys(), two.ids[0]);
}

#[test]
fn a_window_that_is_only_crossed_takes_no_keys() {
    let mut two = Two::following();

    two.point_at(ON_THE_LEFT);
    two.rests_until(100);
    two.point_at(ON_THE_WALLPAPER);
    two.assert_the_keys_stay_on_the_right();
}

#[test]
fn the_rest_begins_anew_as_long_as_the_pointer_moves() {
    let mut two = Two::following();

    two.point_at(ON_THE_LEFT);
    two.rests_until(100);
    two.point_at((160, 150));
    two.rests_until(219);

    assert_eq!(two.has_the_keys(), two.ids[1]);

    two.rests_until(220);

    assert_eq!(two.has_the_keys(), two.ids[0]);
}

#[test]
fn the_bare_wallpaper_leaves_the_keys_where_they_are() {
    let mut two = Two::following();

    two.point_at(ON_THE_LEFT);
    two.rests_until(120);
    two.point_at(ON_THE_WALLPAPER);
    two.rests_until(10_000);

    assert_eq!(two.has_the_keys(), two.ids[0]);
}

#[test]
fn a_pointer_that_is_told_the_same_place_again_has_not_moved() {
    let mut two = Two::following();

    two.point_at(ON_THE_LEFT);
    two.rests_until(120);
    two.desk.shell.switch_windows(false);
    two.desk.shell.stop_switching(true);
    two.point_at(ON_THE_LEFT);
    two.rests_until(10_000);

    assert_eq!(two.has_the_keys(), two.ids[1]);
}

#[test]
fn the_keys_stay_while_a_button_is_held() {
    let mut two = Two::following();

    two.point_at(ON_THE_WALLPAPER);
    two.desk.press(LEFT);
    two.point_at(ON_THE_LEFT);
    two.rests_until(120);

    assert_eq!(two.has_the_keys(), two.ids[1]);

    two.desk.release(LEFT);
    two.assert_the_keys_stay_on_the_right();
}

#[test]
fn a_button_pressed_before_the_rest_is_over_holds_the_keys_where_they_are() {
    let mut two = Two::following();

    two.point_at(ON_THE_LEFT);
    two.desk.shell.seat.is_held_by_hand();
    two.assert_the_keys_stay_on_the_right();
}

#[test]
fn the_keys_stay_while_a_window_is_moved_and_after_it_is_let_go_of() {
    let mut two = Two::following();

    two.point_at(ON_THE_RIGHT);
    two.desk.press(LEFT);
    two.right.1.toplevel._move(&two.right.0.global(), 0);
    two.desk.talk(&mut two.right.0);
    two.point_at(ON_THE_LEFT);

    assert_eq!(two.desk.shell.follows_the_pointer_at(), None);

    two.desk.release(LEFT);
    two.assert_the_keys_stay_on_the_right();
}

#[test]
fn the_keys_stay_while_something_is_dragged() {
    let mut two = Two::following();

    let (manager, device) = two.right.0.clipboard();
    let source = manager.create_data_source(&two.right.0.handle, ());

    two.point_at(ON_THE_RIGHT);
    two.desk.press(LEFT);
    device.start_drag(Some(&source), &two.right.1.surface, None, 0);
    two.desk.talk(&mut two.right.0);

    assert!(two.desk.shell.is_dragging());

    two.point_at(ON_THE_LEFT);

    assert_eq!(two.desk.shell.follows_the_pointer_at(), None);

    two.rests_until(600);

    assert_eq!(two.has_the_keys(), two.ids[1]);
}

#[test]
fn the_keys_stay_with_a_menu() {
    let mut two = Two::following();

    let _menu = two
        .right
        .0
        .opened_menu(&mut two.desk, &two.right.1.shell, true);

    two.point_at(ON_THE_LEFT);
    two.assert_the_keys_stay_on_the_right();

    assert!(two.desk.shell.menu().is_some());
}

#[test]
fn the_keys_stay_with_a_bar_that_was_given_them() {
    let mut two = Two::following();

    let mut other = two.desk.enter();

    let bar = other.layered(Layer::Top);

    bar.raw.set_size(50, 50);
    bar.raw
        .set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
    other.show_layered(&mut two.desk, &bar);

    assert!(two.desk.shell.overlay().is_some());

    two.point_at(ON_THE_LEFT);
    two.assert_the_keys_stay_on_the_right();
}

#[test]
fn nothing_follows_the_pointer_while_the_session_is_locked() {
    let mut two = Two::following();

    let mut locker = Locker::enters(&mut two.desk);

    two.point_at(ON_THE_LEFT);
    two.desk.shell.ask_to_lock();
    locker.covers_the_screen(&mut two.desk);

    assert!(two.desk.shell.is_locked());

    two.rests_until(120);

    assert_eq!(two.has_the_keys(), two.ids[1]);

    two.point_at((160, 150));

    assert_eq!(two.desk.shell.follows_the_pointer_at(), None);
}

#[test]
fn nothing_follows_the_pointer_while_all_windows_are_seen_from_above() {
    let mut two = Two::following();

    two.desk.shell.show_all_windows_or_not();
    two.point_at(ON_THE_LEFT);

    assert_eq!(two.desk.shell.follows_the_pointer_at(), None);

    two.desk.shell.show_all_windows_or_not();
    two.assert_the_keys_stay_on_the_right();
}

#[test]
fn nothing_follows_the_pointer_while_windows_are_switched() {
    let mut two = Two::following();

    two.desk.shell.switch_windows(false);

    let chosen = two.has_the_keys();

    two.point_at(ON_THE_RIGHT);
    two.point_at(ON_THE_LEFT);

    assert_eq!(two.desk.shell.follows_the_pointer_at(), None);

    two.rests_until(10_000);

    assert_eq!(two.has_the_keys(), chosen);
}

#[test]
fn keys_moved_by_the_keyboard_stay_until_the_pointer_moves_again() {
    let mut two = Two::following();

    two.point_at(ON_THE_LEFT);
    two.rests_until(120);
    two.point_at((160, 150));
    two.desk.shell.switch_windows(false);
    two.desk.shell.stop_switching(true);
    two.rests_until(10_000);

    assert_eq!(two.has_the_keys(), two.ids[1]);

    two.point_at(ON_THE_LEFT);
    two.rests_until(10_120);

    assert_eq!(two.has_the_keys(), two.ids[0]);
}

#[test]
fn a_window_that_is_put_below_a_still_pointer_takes_no_keys() {
    let mut two = Two::following();

    two.point_at(ON_THE_WALLPAPER);
    two.desk
        .shell
        .desktop
        .lies_at(two.ids[0], Rect::new(850, 650, 100, 100));
    two.assert_the_keys_stay_on_the_right();
}

#[test]
fn a_window_that_closes_below_a_still_pointer_does_not_move_the_keys() {
    let mut two = Two::following();

    let mut third = two.desk.enter();

    let _pane = third.opened(&mut two.desk, 100, 100);
    let in_use = two.has_the_keys();

    two.point_at(ON_BOTH);
    two.right.1.toplevel.destroy();
    two.right.1.shell.destroy();
    two.right.1.surface.destroy();
    two.desk.talk(&mut two.right.0);
    two.rests_until(10_000);

    assert_eq!(two.has_the_keys(), in_use);
}

#[test]
fn nothing_follows_the_pointer_while_another_console_is_shown() {
    let mut two = Two::following();

    two.point_at(ON_THE_LEFT);
    two.desk.shell.sleep();
    two.rests_until(120);
    two.desk.shell.wake();
    two.assert_the_keys_stay_on_the_right();
}

#[test]
fn a_click_brings_forward_a_window_that_has_the_keys_from_behind() {
    let mut two = Two::following();

    two.point_at(ON_THE_LEFT);
    two.rests_until(120);
    two.desk.press(LEFT);
    two.desk.release(LEFT);

    assert_eq!(two.is_on_top(), two.ids[0]);
}

#[test]
fn a_window_stays_behind_unless_it_is_to_come_forward_too() {
    let mut two = Two::following();

    two.point_at(ON_THE_LEFT);
    two.rests_until(10_000);

    assert_eq!(two.has_the_keys(), two.ids[0]);
    assert_eq!(two.is_on_top(), two.ids[1]);
}

#[test]
fn a_window_comes_forward_after_a_longer_rest_where_that_is_chosen() {
    let mut two = Two::beside_each_other(Typing::Follows, true);

    two.point_at(ON_THE_LEFT);
    two.rests_until(120);

    assert_eq!(two.has_the_keys(), two.ids[0]);
    assert_eq!(two.is_on_top(), two.ids[1]);
    assert_eq!(two.desk.shell.has_to_look_at(), Some(ms(500)));

    two.rests_until(499);

    assert_eq!(two.is_on_top(), two.ids[1]);

    two.rests_until(500);

    assert_eq!(two.is_on_top(), two.ids[0]);
    assert_eq!(two.desk.shell.has_to_look_at(), None);
}

#[test]
fn a_pointer_a_program_holds_moves_no_keys() {
    let mut two = Two::following();

    let holds: ZwpPointerConstraintsV1 = two.right.0.global();
    let (_, pointer) = two.right.0.seat();

    two.point_at(ON_THE_RIGHT);

    let _lock = holds.lock_pointer(
        &two.right.1.surface,
        &pointer,
        None,
        Lifetime::Persistent,
        &two.right.0.handle,
        (),
    );

    two.desk.talk(&mut two.right.0);
    two.desk.hear(Input::moved(-400.0, 0.0));
    two.assert_the_keys_stay_on_the_right();
}

#[test]
fn a_press_on_the_button_of_a_window_brings_it_forward_and_puts_it_away_once_nothing_covers_it() {
    let mut two = Two::following();

    let mut panel = watching(&mut two.desk);

    two.point_at(ON_THE_LEFT);
    two.rests_until(120);

    assert_eq!(two.has_the_keys(), two.ids[0]);
    assert_eq!(two.is_on_top(), two.ids[1]);

    let mut press = |two: &mut Two| {
        panel.heard.windows[0].raw().press();
        two.desk.talk(&mut panel);
    };

    press(&mut two);

    assert_eq!(two.is_on_top(), two.ids[0]);
    assert_eq!(two.has_the_keys(), two.ids[0]);

    press(&mut two);

    assert_eq!(two.has_the_keys(), two.ids[1]);

    press(&mut two);

    assert_eq!(two.has_the_keys(), two.ids[0]);

    let beside = Rect::new(500, 400, 100, 100);

    two.desk.shell.desktop.raise(two.ids[1]);
    two.desk.shell.desktop.turns_to(two.ids[0]);
    two.desk.shell.desktop.lies_at(two.ids[1], beside);
    press(&mut two);

    assert_eq!(two.has_the_keys(), two.ids[1]);
}
