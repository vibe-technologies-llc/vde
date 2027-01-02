use std::time::Duration;

use wayland_client::protocol::{wl_compositor::WlCompositor, wl_output::WlOutput, wl_seat::WlSeat};
use wayland_protocols::{
    ext::{
        foreign_toplevel_list::v1::client::ext_foreign_toplevel_list_v1::ExtForeignToplevelListV1,
        image_capture_source::v1::client::ext_foreign_toplevel_image_capture_source_manager_v1::ExtForeignToplevelImageCaptureSourceManagerV1,
    },
    xdg::shell::client::{xdg_toplevel::State, xdg_wm_base::XdgWmBase},
};
use wayland_protocols_wlr::output_power_management::v1::client::{
    zwlr_output_power_manager_v1::ZwlrOutputPowerManagerV1, zwlr_output_power_v1::Mode,
};

use super::{Desk, LEFT, Pane, Program, locking::Locker};

const ALL_OF_THE_SCREEN: (i32, i32) = (1000, 800);

const fn ms(count: u64) -> Duration {
    Duration::from_millis(count)
}

fn told(desk: &mut Desk, program: &mut Program) -> Vec<bool> {
    desk.talk(program);
    std::mem::take(&mut program.heard.configured)
        .into_iter()
        .map(|(.., states)| states.contains(&State::Suspended))
        .collect()
}

fn a_window(desk: &mut Desk, (width, height): (i32, i32)) -> (Program, Pane) {
    let mut program = desk.enter();

    let pane = program.opened(desk, width, height);

    program.heard.configured.clear();
    (program, pane)
}

fn hides_what_is_below(program: &Program, pane: &Pane, (width, height): (i32, i32)) {
    let region = program
        .global::<WlCompositor>()
        .create_region(&program.handle, ());

    region.add(0, 0, width, height);
    pane.surface.set_opaque_region(Some(&region));
    pane.surface.commit();
}

fn a_window_over_all(desk: &mut Desk) -> (Program, Pane) {
    let (mut program, pane) = a_window(desk, (200, 100));

    pane.toplevel.set_maximized();
    desk.talk(&mut program);

    let (width, height) = ALL_OF_THE_SCREEN;

    hides_what_is_below(&program, &pane, ALL_OF_THE_SCREEN);
    program.show(&pane, width, height);
    desk.talk(&mut program);
    program.heard.configured.clear();
    (program, pane)
}

#[test]
fn a_window_that_was_put_away_rests_and_is_told_to_go_on_as_it_comes_back() {
    let mut desk = Desk::new();

    let (mut program, _pane) = a_window(&mut desk, (200, 100));

    desk.shell.show_the_desk_or_the_windows();

    assert_eq!(told(&mut desk, &mut program), [true]);

    desk.shell.show_the_desk_or_the_windows();

    assert_eq!(told(&mut desk, &mut program), [false]);
}

#[test]
fn windows_rest_while_the_session_is_on_another_console() {
    let mut desk = Desk::new();

    let (mut program, _pane) = a_window(&mut desk, (200, 100));

    desk.shell.sleep();

    assert_eq!(told(&mut desk, &mut program), [true]);

    desk.shell.sleep();

    assert!(told(&mut desk, &mut program).is_empty());

    desk.shell.wake();

    assert_eq!(told(&mut desk, &mut program), [false]);
}

#[test]
fn a_window_that_opens_while_the_session_is_on_another_console_rests_at_once() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    desk.shell.sleep();
    program.opened(&mut desk, 200, 100);

    assert!(
        program
            .heard
            .configured
            .last()
            .is_some_and(|(.., states)| states.contains(&State::Suspended))
    );
}

#[test]
fn a_window_on_a_desktop_that_is_not_shown_rests() {
    let mut desk = Desk::new();

    desk.shell.has_desks(2, false);

    let (mut program, _pane) = a_window(&mut desk, (200, 100));

    desk.shell.go_to_the_desk(1, "DP-1");

    assert_eq!(told(&mut desk, &mut program), [true]);

    desk.shell.go_to_the_desk(0, "DP-1");

    assert_eq!(told(&mut desk, &mut program), [false]);
}

#[test]
fn a_window_covered_for_a_second_rests_and_goes_on_as_soon_as_it_is_uncovered() {
    let mut desk = Desk::new();

    let (mut below, _pane) = a_window(&mut desk, (200, 100));
    let (mut above, over) = a_window_over_all(&mut desk);

    assert_eq!(told(&mut desk, &mut below), [false]);
    assert_eq!(desk.shell.has_to_look_at(), Some(ms(1000)));

    desk.shell.time_is(ms(999));

    assert!(told(&mut desk, &mut below).is_empty());

    desk.shell.time_is(ms(1000));

    assert_eq!(told(&mut desk, &mut below), [true]);
    assert_eq!(desk.shell.has_to_look_at(), None);

    over.toplevel.set_minimized();
    desk.talk(&mut above);

    assert_eq!(told(&mut desk, &mut below), [false]);
}

#[test]
fn a_window_covered_for_a_moment_is_never_told_to_rest() {
    let mut desk = Desk::new();

    let (mut below, _pane) = a_window(&mut desk, (200, 100));
    let (mut above, over) = a_window_over_all(&mut desk);

    desk.shell.time_is(ms(500));
    over.toplevel.set_minimized();
    desk.talk(&mut above);
    desk.shell.time_is(ms(5000));

    assert!(!told(&mut desk, &mut below).contains(&true));
}

#[test]
fn a_covered_window_whose_surface_goes_first_is_not_waited_for_any_more() {
    let mut desk = Desk::new();

    let (mut below, pane) = a_window(&mut desk, (200, 100));
    let _above = a_window_over_all(&mut desk);

    assert_eq!(desk.shell.has_to_look_at(), Some(ms(1000)));

    pane.surface.destroy();
    desk.talk(&mut below);

    assert_eq!(desk.shell.has_to_look_at(), None);
}

#[test]
fn a_window_that_can_be_seen_through_covers_nothing() {
    let mut desk = Desk::new();

    let (mut below, _pane) = a_window(&mut desk, (200, 100));
    let (mut above, over) = a_window_over_all(&mut desk);

    over.surface.set_opaque_region(None);
    over.surface.commit();
    desk.talk(&mut above);
    desk.shell.time_is(ms(5000));

    assert!(!told(&mut desk, &mut below).contains(&true));

    hides_what_is_below(&above, &over, ALL_OF_THE_SCREEN);
    desk.talk(&mut above);
    desk.shell.time_is(ms(6000));

    assert_eq!(told(&mut desk, &mut below), [true]);
}

#[test]
fn a_window_uncovered_by_dragging_the_one_above_away_goes_on() {
    let mut desk = Desk::new();

    let (mut below, _pane) = a_window(&mut desk, (100, 50));
    let mut above = desk.enter();

    let _pointer = above.seat();
    let over = above.opened(&mut desk, 400, 300);

    hides_what_is_below(&above, &over, (400, 300));
    desk.talk(&mut above);
    desk.shell.time_is(ms(1000));

    assert_eq!(told(&mut desk, &mut below).last(), Some(&true));

    let lies = desk.areas()[1];

    desk.point_at(lies.origin.x + 10, lies.origin.y + 10);
    desk.press(LEFT);
    over.toplevel._move(&above.global::<WlSeat>(), 0);
    desk.talk(&mut above);
    desk.point_at(lies.origin.x + 510, lies.origin.y + 10);

    assert_eq!(told(&mut desk, &mut below).last(), Some(&false));
}

#[test]
fn windows_rest_while_the_screen_is_locked() {
    let mut desk = Desk::new();

    let mut locker = Locker::enters(&mut desk);
    let (mut program, _pane) = a_window(&mut desk, (200, 100));

    desk.shell.ask_to_lock();

    assert_eq!(told(&mut desk, &mut program), [true]);

    locker.unlock(&mut desk);

    assert_eq!(told(&mut desk, &mut program), [false]);
}

#[test]
fn a_window_that_opens_while_the_screen_is_locked_rests_once_it_has_a_picture() {
    let mut desk = Desk::new();

    let _locker = Locker::enters(&mut desk);

    desk.shell.ask_to_lock();

    let mut program = desk.enter();

    let pane = program.pane();

    assert_eq!(told(&mut desk, &mut program), [false]);

    program.show(&pane, 200, 100);

    assert_eq!(told(&mut desk, &mut program), [true]);
}

#[test]
fn windows_rest_while_nobody_is_here_and_the_screens_are_dark() {
    let mut desk = Desk::new();

    desk.shell.time_is(ms(0));
    desk.shell.rests_after(Some(ms(1000)));

    let (mut program, _pane) = a_window(&mut desk, (200, 100));

    desk.shell.time_is(ms(999));

    assert!(told(&mut desk, &mut program).is_empty());

    desk.shell.time_is(ms(1000));

    assert_eq!(told(&mut desk, &mut program), [true]);

    desk.shell.someone_is_here(ms(1000));

    assert_eq!(told(&mut desk, &mut program), [false]);

    desk.shell.rest_the_screens();

    assert_eq!(told(&mut desk, &mut program), [true]);

    desk.shell.wake_the_screens();

    assert_eq!(told(&mut desk, &mut program), [false]);
}

#[test]
fn windows_on_a_screen_that_was_switched_off_rest() {
    let mut desk = Desk::new();

    let (mut program, _pane) = a_window(&mut desk, (200, 100));
    let mut tool = desk.enter();

    let power = tool.global::<ZwlrOutputPowerManagerV1>().get_output_power(
        &tool.global::<WlOutput>(),
        &tool.handle,
        (),
    );

    power.set_mode(Mode::Off);
    desk.talk(&mut tool);

    assert_eq!(told(&mut desk, &mut program), [true]);

    power.set_mode(Mode::On);
    desk.talk(&mut tool);

    assert_eq!(told(&mut desk, &mut program), [false]);
}

#[test]
fn a_window_that_is_captured_on_its_own_counts_as_seen() {
    let mut desk = Desk::new();

    let (mut program, _pane) = a_window(&mut desk, (200, 100));
    let mut film = desk.enter();

    let _list: ExtForeignToplevelListV1 = film.global();

    desk.talk(&mut film);
    desk.shell.minimize_the_focused();

    assert_eq!(told(&mut desk, &mut program), [true]);

    let source = film
        .global::<ExtForeignToplevelImageCaptureSourceManagerV1>()
        .create_source(&film.heard.listed[0], &film.handle, ());
    let session = film.session(&source);

    desk.talk(&mut film);

    assert_eq!(told(&mut desk, &mut program), [false]);

    session.destroy();
    desk.talk(&mut film);

    assert_eq!(told(&mut desk, &mut program), [true]);
}

#[test]
fn a_window_shown_in_the_list_of_windows_counts_as_seen_until_the_list_closes() {
    let mut desk = Desk::new();

    let (mut program, _pane) = a_window(&mut desk, (200, 100));
    let (_cover, _) = a_window_over_all(&mut desk);

    desk.shell.time_is(ms(0));
    desk.shell.time_is(ms(1000));

    assert_eq!(told(&mut desk, &mut program).last(), Some(&true));

    desk.shell.switch_windows(false);

    assert_eq!(told(&mut desk, &mut program).last(), Some(&false));

    desk.shell.stop_switching(false);
    desk.shell.time_is(ms(3000));

    assert_eq!(told(&mut desk, &mut program), [true]);
}

#[test]
fn every_window_counts_as_seen_while_all_of_them_are_shown() {
    let mut desk = Desk::new();

    let (mut program, _pane) = a_window(&mut desk, (200, 100));

    desk.shell.minimize_the_focused();

    assert_eq!(told(&mut desk, &mut program), [true]);

    desk.shell.show_all_windows_or_not();

    assert_eq!(told(&mut desk, &mut program), [false]);

    desk.shell.show_all_windows_or_not();
    desk.shell.time_is(ms(1000));

    assert_eq!(told(&mut desk, &mut program), [true]);
}

#[test]
fn a_program_that_knows_an_older_shell_is_never_told_to_rest() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let base: XdgWmBase = program.older(5);
    let surface = program.surface();

    let shell = base.get_xdg_surface(&surface, &program.handle, ());
    let toplevel = shell.get_toplevel(&program.handle, ());

    surface.commit();
    desk.talk(&mut program);

    let pane = Pane {
        surface,
        shell,
        toplevel,
    };

    program.show(&pane, 200, 100);
    desk.talk(&mut program);
    program.heard.configured.clear();
    desk.shell.minimize_the_focused();

    assert!(!told(&mut desk, &mut program).contains(&true));
    assert_eq!(program.fault(), None);
}
