use std::time::Duration;

use vde_core::Size;
use wayland_client::protocol::{wl_compositor::WlCompositor, wl_output::WlOutput};
use wayland_protocols::{
    ext::{
        foreign_toplevel_list::v1::client::ext_foreign_toplevel_list_v1::ExtForeignToplevelListV1,
        image_capture_source::v1::client::ext_foreign_toplevel_image_capture_source_manager_v1::ExtForeignToplevelImageCaptureSourceManagerV1,
        image_copy_capture::v1::client::ext_image_copy_capture_session_v1::ExtImageCopyCaptureSessionV1,
    },
    wp::{
        fifo::v1::client::wp_fifo_manager_v1::WpFifoManagerV1,
        presentation_time::client::wp_presentation::WpPresentation,
    },
};
use wayland_protocols_wlr::output_power_management::v1::client::{
    zwlr_output_power_manager_v1::ZwlrOutputPowerManagerV1,
    zwlr_output_power_v1::{Mode, ZwlrOutputPowerV1},
};

use super::{Desk, Pane, Program, capture::take_what_is_due, only_card, screen};
use crate::shell::{Haste, Shown, Subject};

const fn ms(count: u64) -> Duration {
    Duration::from_millis(count)
}

fn two_screens(desk: &mut Desk, periods: [u64; 2]) {
    let shown = ["DP-1", "DP-2"]
        .into_iter()
        .zip(periods)
        .map(|(name, period)| Shown {
            period: ms(period),
            ..screen(name, 1.0)
        })
        .collect();

    desk.shell.show_on(shown);
}

fn across_both(desk: &mut Desk, program: &mut Program) -> Pane {
    let pane = program.opened(desk, 1500, 100);
    let surface = desk.shell.placed().last().unwrap().surface;

    desk.shell.was_stale(Duration::ZERO);

    assert_eq!(desk.shell.surfaces[&surface].on, ["DP-1", "DP-2"]);

    pane
}

fn asks(desk: &mut Desk, program: &mut Program, pane: &Pane) {
    pane.surface.frame(&program.handle, ());
    pane.surface.commit();
    desk.talk(program);
}

fn answers(desk: &mut Desk, program: &mut Program, screen: &str) -> usize {
    let before = program.heard.done.len();

    desk.shell
        .due_on(screen)
        .was_shown(ms(1), Duration::ZERO, Haste::AtTheBeat);
    desk.talk(program);

    program.heard.done.len() - before
}

struct Switch {
    tool: Program,
    power: ZwlrOutputPowerV1,
}

fn switch_of(desk: &mut Desk, place: usize) -> Switch {
    let mut tool = desk.enter();

    let power = tool.global::<ZwlrOutputPowerManagerV1>().get_output_power(
        &tool.nth_global::<WlOutput>(place),
        &tool.handle,
        (),
    );

    desk.talk(&mut tool);
    Switch { tool, power }
}

impl Switch {
    fn turns(&mut self, desk: &mut Desk, mode: Mode) {
        self.power.set_mode(mode);
        desk.talk(&mut self.tool);
    }
}

fn fills_the_first_screen(desk: &mut Desk) -> (Program, Pane) {
    let mut program = desk.enter();

    let pane = program.opened(desk, 10, 10);

    pane.toplevel.set_fullscreen(None);
    desk.talk(&mut program);

    let region = program
        .global::<WlCompositor>()
        .create_region(&program.handle, ());

    region.add(0, 0, 1000, 800);
    pane.surface.set_opaque_region(Some(&region));
    program.show(&pane, 1000, 800);
    desk.talk(&mut program);
    desk.shell.was_stale(Duration::ZERO);

    assert!(desk.shell.what_fills("DP-1").is_some());

    (program, pane)
}

#[test]
fn a_window_across_two_screens_takes_its_beat_from_the_faster_one() {
    let mut desk = Desk::new();

    two_screens(&mut desk, [10, 5]);

    let mut program = desk.enter();

    let pane = across_both(&mut desk, &mut program);

    asks(&mut desk, &mut program, &pane);

    assert_eq!(answers(&mut desk, &mut program, "DP-1"), 0);
    assert_eq!(answers(&mut desk, &mut program, "DP-2"), 1);
}

#[test]
fn of_two_screens_alike_the_one_it_came_to_first_gives_the_beat() {
    let mut desk = Desk::new();

    two_screens(&mut desk, [10, 10]);

    let mut program = desk.enter();

    let pane = across_both(&mut desk, &mut program);

    asks(&mut desk, &mut program, &pane);

    assert_eq!(answers(&mut desk, &mut program, "DP-2"), 0);
    assert_eq!(answers(&mut desk, &mut program, "DP-1"), 1);
}

#[test]
fn a_dark_screen_gives_no_beat() {
    let mut desk = Desk::new();

    two_screens(&mut desk, [5, 10]);

    let mut program = desk.enter();

    let pane = across_both(&mut desk, &mut program);
    let mut first = switch_of(&mut desk, 0);

    first.turns(&mut desk, Mode::Off);
    asks(&mut desk, &mut program, &pane);

    assert_eq!(answers(&mut desk, &mut program, "DP-1"), 0);
    assert_eq!(answers(&mut desk, &mut program, "DP-2"), 1);
}

#[test]
fn a_screen_filled_by_another_window_gives_no_beat() {
    let mut desk = Desk::new();

    two_screens(&mut desk, [5, 10]);

    let mut program = desk.enter();

    let pane = across_both(&mut desk, &mut program);
    let _over = fills_the_first_screen(&mut desk);

    asks(&mut desk, &mut program, &pane);

    assert!(desk.shell.was_stale(Duration::ZERO).is_on("DP-2"));
    assert_eq!(answers(&mut desk, &mut program, "DP-1"), 0);
    assert_eq!(answers(&mut desk, &mut program, "DP-2"), 1);
}

#[test]
fn what_waits_for_a_beat_is_taken_by_the_screen_that_gives_it_from_then_on() {
    let mut desk = Desk::new();

    two_screens(&mut desk, [5, 10]);

    let mut program = desk.enter();

    let pane = across_both(&mut desk, &mut program);
    let mut first = switch_of(&mut desk, 0);
    let fifo = program
        .global::<WpFifoManagerV1>()
        .get_fifo(&pane.surface, &program.handle, ());

    fifo.set_barrier();
    asks(&mut desk, &mut program, &pane);
    fifo.wait_barrier();
    program.show(&pane, 1400, 100);
    desk.talk(&mut program);
    desk.shell.was_stale(Duration::ZERO);
    first.turns(&mut desk, Mode::Off);

    assert!(desk.shell.was_stale(Duration::ZERO).is_on("DP-2"));
    assert_eq!(answers(&mut desk, &mut program, "DP-2"), 1);

    desk.shell.let_through_what_is_drawn();

    assert_eq!(desk.areas()[0].size.width, 1400);
    assert_eq!(
        desk.shell.was_stale(Duration::ZERO),
        crate::shell::Stale::Everywhere
    );
}

#[test]
fn a_window_covered_by_one_that_fills_the_only_screen_is_given_no_beat() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 100, 100);
    let _over = fills_the_first_screen(&mut desk);

    asks(&mut desk, &mut program, &pane);

    assert_eq!(answers(&mut desk, &mut program, "DP-1"), 0);
}

struct Film {
    program: Program,
    session: ExtImageCopyCaptureSessionV1,
    size: (i32, i32),
}

impl Film {
    fn of_the_first_window(desk: &mut Desk, size: (i32, i32)) -> Self {
        desk.shell.knows_the_cards(vec![only_card(7, Vec::new())]);

        let mut program = desk.enter();

        let _list: ExtForeignToplevelListV1 = program.global();

        desk.talk(&mut program);

        let source = program
            .global::<ExtForeignToplevelImageCaptureSourceManagerV1>()
            .create_source(&program.heard.listed[0], &program.handle, ());
        let session = program.session(&source);

        desk.talk(&mut program);

        let mut film = Self {
            program,
            session,
            size,
        };

        assert_eq!(film.takes(desk), 1);

        film
    }

    fn takes(&mut self, desk: &mut Desk) -> usize {
        let frame = self.program.capture(&self.session, self.size);

        desk.talk(&mut self.program);
        desk.shell.was_stale(Duration::ZERO);

        let taken = take_what_is_due(desk);

        desk.talk(&mut self.program);
        frame.destroy();
        desk.talk(&mut self.program);
        taken
    }

    fn waits(&mut self, desk: &mut Desk) {
        self.program.capture(&self.session, self.size);
        desk.talk(&mut self.program);
    }
}

fn filmed_and(out_of_sight: impl FnOnce(&mut Desk) -> Option<(Program, Pane)>) {
    let mut desk = Desk::new();

    desk.shell.has_desks(2, false);
    desk.shell.time_is(ms(1000));

    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 100, 100);
    let surface = desk.shell.placed().last().unwrap().surface;
    let mut film = Film::of_the_first_window(&mut desk, (100, 100));

    let _over = out_of_sight(&mut desk);

    desk.shell.was_stale(Duration::ZERO);
    film.takes(&mut desk);
    film.waits(&mut desk);

    assert_eq!(take_what_is_due(&mut desk), 0);

    program
        .global::<WpPresentation>()
        .feedback(&pane.surface, &program.handle, ());
    asks(&mut desk, &mut program, &pane);

    let stale = desk.shell.was_stale(Duration::ZERO);

    assert!(!stale.is_on("DP-1"));
    assert_eq!(take_what_is_due(&mut desk), 1);
    assert!(
        desk.shell
            .placed_of(Subject::Window(desk.shell.window_of(surface).unwrap()))
            .iter()
            .any(|placed| placed.surface == surface)
    );

    desk.shell.time_is(ms(1000));
    desk.talk(&mut program);

    assert_eq!(program.heard.done, [1000]);
    assert_eq!(program.heard.presented, [None]);
    assert_eq!(desk.shell.has_to_look_at(), None);

    asks(&mut desk, &mut program, &pane);

    let next = desk.shell.has_to_look_at().unwrap();

    assert_eq!(next, ms(1000) + Duration::from_nanos(16_666_667));

    desk.shell.time_is(next - Duration::from_nanos(1));
    desk.talk(&mut program);

    assert_eq!(program.heard.done.len(), 1);

    desk.shell.time_is(next);
    desk.talk(&mut program);

    assert_eq!(program.heard.done.len(), 2);
}

#[test]
fn a_filmed_window_that_is_put_away_goes_on_in_the_film() {
    filmed_and(|desk| {
        desk.shell.minimize_the_focused();
        None
    });
}

#[test]
fn a_filmed_window_on_another_desktop_goes_on_in_the_film() {
    filmed_and(|desk| {
        desk.shell.go_to_the_desk(1, "DP-1");
        None
    });
}

#[test]
fn a_filmed_window_behind_one_that_fills_the_screen_goes_on_in_the_film() {
    filmed_and(|desk| Some(fills_the_first_screen(desk)));
}

#[test]
fn a_film_lets_the_pictures_that_follow_a_beat_through() {
    let mut desk = Desk::new();

    desk.shell.time_is(ms(1000));

    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 100, 100);
    let surface = desk.shell.placed().last().unwrap().surface;
    let _film = Film::of_the_first_window(&mut desk, (100, 100));
    let fifo = program
        .global::<WpFifoManagerV1>()
        .get_fifo(&pane.surface, &program.handle, ());

    desk.shell.minimize_the_focused();

    for side in [110, 120] {
        fifo.set_barrier();
        fifo.wait_barrier();
        program.show(&pane, side, side);
    }

    desk.talk(&mut program);
    desk.shell.time_is(ms(1001));
    desk.shell.let_through_what_is_drawn();

    assert_eq!(
        desk.shell.size_of(surface),
        Some(Size {
            width: 120,
            height: 120
        })
    );
}

#[test]
fn what_is_out_of_sight_is_not_woken_for_when_nobody_films() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 100, 100);

    desk.shell.minimize_the_focused();
    asks(&mut desk, &mut program, &pane);

    assert_eq!(desk.shell.has_to_look_at(), None);

    let film = Film::of_the_first_window(&mut desk, (100, 100));

    assert!(desk.shell.has_to_look_at().is_some());

    film.session.destroy();

    let mut filming = film.program;

    desk.talk(&mut filming);

    assert_eq!(desk.shell.has_to_look_at(), None);
}

#[test]
fn a_filmed_window_on_a_dark_screen_is_not_woken_for_the_film() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 100, 100);
    let _film = Film::of_the_first_window(&mut desk, (100, 100));
    let mut screen = switch_of(&mut desk, 0);

    screen.turns(&mut desk, Mode::Off);
    asks(&mut desk, &mut program, &pane);

    assert_eq!(desk.shell.has_to_look_at(), None);

    screen.turns(&mut desk, Mode::On);

    assert_eq!(answers(&mut desk, &mut program, "DP-1"), 1);
}
