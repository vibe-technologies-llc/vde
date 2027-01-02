use std::time::Duration;

use vde_core::{Edge as Side, Rect};
use vde_input::Input;
use vde_protocol::client::{
    vde_film_frame_v1::VdeFilmFrameV1,
    vde_film_frames_v1::VdeFilmFramesV1,
    vde_lookout_v1::VdeLookoutV1,
    vde_shell_surface_v1::{self, VdeShellSurfaceV1},
    vde_shell_v1::{Edge, VdeShellV1},
};
use wayland_client::{
    Connection, Dispatch, QueueHandle, delegate_noop,
    protocol::{wl_compositor::WlCompositor, wl_output::WlOutput, wl_surface::WlSurface},
};
use wayland_protocols::xdg::shell::client::xdg_positioner::ConstraintAdjustment;

use super::{BUTTON, Desk, Guest, Heard, LEFT, LETTER, MENU, Pointed, Program, Typed, screen};
use crate::shell::toplevels::identifier_of;

pub const PART: Guest = Guest::Part;

type Asks = fn(&VdeShellV1, &WlSurface, &WlOutput, &QueueHandle<Heard>) -> VdeShellSurfaceV1;

pub struct Part {
    pub surface: WlSurface,
    pub raw: VdeShellSurfaceV1,
}

impl Dispatch<VdeShellSurfaceV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &VdeShellSurfaceV1,
        event: vde_shell_surface_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            vde_shell_surface_v1::Event::Configure {
                serial,
                width,
                height,
            } => heard.told_sizes.push((serial, width, height)),
            vde_shell_surface_v1::Event::Closed => heard.closed += 1,
            vde_shell_surface_v1::Event::Crowded { is } => heard.crowded.push(is != 0),
            _ => {}
        }
    }
}

delegate_noop!(Heard: VdeFilmFrameV1);
delegate_noop!(Heard: VdeFilmFramesV1);
delegate_noop!(Heard: VdeShellV1);
delegate_noop!(Heard: VdeLookoutV1);

pub fn panel(
    shell: &VdeShellV1,
    surface: &WlSurface,
    output: &WlOutput,
    handle: &QueueHandle<Heard>,
) -> VdeShellSurfaceV1 {
    shell.get_panel(surface, Some(output), Edge::Top, 32, handle, ())
}

pub fn bottom_panel(
    shell: &VdeShellV1,
    surface: &WlSurface,
    output: &WlOutput,
    handle: &QueueHandle<Heard>,
) -> VdeShellSurfaceV1 {
    shell.get_panel(surface, Some(output), Edge::Bottom, 32, handle, ())
}

pub fn taskbar(
    shell: &VdeShellV1,
    surface: &WlSurface,
    output: &WlOutput,
    handle: &QueueHandle<Heard>,
) -> VdeShellSurfaceV1 {
    shell.get_panel(surface, Some(output), Edge::Bottom, 48, handle, ())
}

pub fn free_panel(
    shell: &VdeShellV1,
    surface: &WlSurface,
    _: &WlOutput,
    handle: &QueueHandle<Heard>,
) -> VdeShellSurfaceV1 {
    shell.get_panel(surface, None, Edge::Top, 32, handle, ())
}

pub fn free_overlay(
    shell: &VdeShellV1,
    surface: &WlSurface,
    _: &WlOutput,
    handle: &QueueHandle<Heard>,
) -> VdeShellSurfaceV1 {
    shell.get_overlay(surface, None, handle, ())
}

fn dock(
    shell: &VdeShellV1,
    surface: &WlSurface,
    output: &WlOutput,
    handle: &QueueHandle<Heard>,
) -> VdeShellSurfaceV1 {
    shell.get_panel(surface, Some(output), Edge::Left, 50, handle, ())
}

pub fn wallpaper(
    shell: &VdeShellV1,
    surface: &WlSurface,
    output: &WlOutput,
    handle: &QueueHandle<Heard>,
) -> VdeShellSurfaceV1 {
    shell.get_wallpaper(surface, output, handle, ())
}

pub fn notices(
    shell: &VdeShellV1,
    surface: &WlSurface,
    output: &WlOutput,
    handle: &QueueHandle<Heard>,
) -> VdeShellSurfaceV1 {
    shell.get_notices(surface, Some(output), handle, ())
}

pub fn level(
    shell: &VdeShellV1,
    surface: &WlSurface,
    output: &WlOutput,
    handle: &QueueHandle<Heard>,
) -> VdeShellSurfaceV1 {
    shell.get_level(surface, Some(output), handle, ())
}

pub fn overlay(
    shell: &VdeShellV1,
    surface: &WlSurface,
    output: &WlOutput,
    handle: &QueueHandle<Heard>,
) -> VdeShellSurfaceV1 {
    shell.get_overlay(surface, Some(output), handle, ())
}

impl Program {
    pub fn part(&self, asks: Asks) -> Part {
        let surface = self.surface();
        let raw = asks(&self.global(), &surface, &self.global(), &self.handle);

        surface.commit();
        Part { surface, raw }
    }

    pub fn shown_part(&mut self, desk: &mut Desk, asks: Asks) -> Part {
        let part = self.part(asks);

        desk.talk(self);

        let (serial, width, height) = *self.heard.told_sizes.last().unwrap();

        self.show_part(&part, serial, (width as i32, height as i32));
        desk.talk(self);
        part
    }

    pub fn show_part(&self, part: &Part, serial: u32, (width, height): (i32, i32)) {
        part.raw.ack_configure(serial);
        part.surface.attach(Some(&self.buffer(width, height)), 0, 0);
        part.surface.commit();
    }

    fn sizes_told(&self) -> Vec<(u32, u32)> {
        self.heard
            .told_sizes
            .iter()
            .map(|(_, width, height)| (*width, *height))
            .collect()
    }
}

#[test]
fn only_parts_of_the_session_are_offered_the_shell() {
    let mut desk = Desk::new();
    let offered = |program: &Program| {
        program
            .heard
            .globals
            .iter()
            .any(|(_, interface, _)| interface == "vde_shell_v1")
    };

    assert!(offered(&desk.let_in(PART)));
    assert!(!offered(&desk.enter()));
}

#[test]
fn a_wallpaper_lies_below_windows_and_a_panel_above_them() {
    let mut desk = Desk::new();

    let mut shell = desk.let_in(PART);
    let mut program = desk.enter();

    let _panel = shell.shown_part(&mut desk, panel);
    let _pane = program.opened(&mut desk, 100, 100);
    let _wallpaper = shell.shown_part(&mut desk, wallpaper);

    assert_eq!(shell.sizes_told(), [(1000, 32), (1000, 800)]);
    assert_eq!(
        desk.areas(),
        [
            Rect::new(0, 0, 1000, 800),
            Rect::new(450, 366, 100, 100),
            Rect::new(0, 0, 1000, 32),
        ]
    );
}

#[test]
fn a_maximized_window_leaves_the_panels_free_and_takes_their_place_once_they_are_gone() {
    let mut desk = Desk::new();

    let mut shell = desk.let_in(PART);
    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 100, 100);

    pane.toplevel.set_maximized();
    desk.talk(&mut program);

    let panel = shell.shown_part(&mut desk, panel);
    let dock = shell.shown_part(&mut desk, dock);

    desk.talk(&mut program);

    assert_eq!(shell.sizes_told(), [(1000, 32), (50, 768)]);
    assert_eq!(program.heard.configured.last().unwrap().0, 950);

    program.show(&pane, 950, 768);
    desk.talk(&mut program);

    assert!(desk.areas().contains(&Rect::new(50, 32, 950, 768)));
    assert!(desk.areas().contains(&Rect::new(0, 32, 50, 768)));

    panel.raw.destroy();
    dock.surface.destroy();
    desk.talk(&mut shell);
    desk.talk(&mut program);

    let (width, height, _) = *program.heard.configured.last().unwrap();

    assert_eq!((width, height), (1000, 800));
    assert_eq!(desk.areas(), [Rect::new(0, 0, 950, 768)]);
}

#[test]
fn notices_lie_in_the_corner_beside_the_panel_and_take_no_keys_from_a_window() {
    let mut desk = Desk::new();

    let mut shell = desk.let_in(PART);
    let mut program = desk.enter();

    let _keys = (shell.seat(), program.seat());
    let _panel = shell.shown_part(&mut desk, panel);
    let _pane = program.opened(&mut desk, 100, 100);
    let part = shell.part(notices);

    desk.talk(&mut shell);

    let (serial, width, height) = *shell.heard.told_sizes.last().unwrap();

    assert_eq!((width, height), (1000, 768));

    shell.show_part(&part, serial, (300, 90));
    desk.talk(&mut shell);
    desk.shell.hear(
        Input::Key {
            code: LETTER,
            is_pressed: true,
        },
        Duration::ZERO,
    );
    desk.talk(&mut shell);

    assert_eq!(desk.areas().last(), Some(&Rect::new(700, 710, 300, 90)));
    assert!(shell.heard.typed.is_empty());

    shell.show_part(&part, serial, (300, 200));
    desk.talk(&mut shell);

    assert_eq!(desk.areas().last(), Some(&Rect::new(700, 600, 300, 200)));
}

#[test]
fn how_loud_it_is_stands_in_the_middle_of_the_lower_third() {
    let mut desk = Desk::new();

    let mut shell = desk.let_in(PART);

    let part = shell.part(level);

    desk.talk(&mut shell);

    let (serial, ..) = *shell.heard.told_sizes.last().unwrap();

    shell.show_part(&part, serial, (300, 60));
    desk.talk(&mut shell);

    assert_eq!(desk.areas(), [Rect::new(350, 503, 300, 60)]);
}

#[test]
fn notices_have_the_keys_while_they_ask_for_them_and_until_a_window_is_clicked() {
    let mut desk = Desk::new();

    let mut shell = desk.let_in(PART);
    let mut program = desk.enter();

    let _keys = (shell.seat(), program.seat());
    let _pane = program.opened(&mut desk, 100, 100);
    let part = shell.part(notices);

    desk.talk(&mut shell);

    let (serial, _, _) = *shell.heard.told_sizes.last().unwrap();

    shell.show_part(&part, serial, (300, 90));
    desk.talk(&mut shell);

    let typed_into_the_notices = |desk: &mut Desk, shell: &mut Program| {
        shell.heard.typed.clear();

        for is_pressed in [true, false] {
            desk.hear(Input::Key {
                code: LETTER,
                is_pressed,
            });
        }

        desk.talk(shell);
        shell
            .heard
            .typed
            .iter()
            .any(|typed| matches!(typed, Typed::Key { .. }))
    };

    desk.point_at(800, 750);
    desk.press(LEFT);
    desk.release(LEFT);

    assert!(!typed_into_the_notices(&mut desk, &mut shell));

    part.raw.take_keys(1);
    desk.talk(&mut shell);

    assert!(typed_into_the_notices(&mut desk, &mut shell));

    part.raw.take_keys(0);
    desk.talk(&mut shell);

    assert!(!typed_into_the_notices(&mut desk, &mut shell));

    part.raw.take_keys(1);
    desk.talk(&mut shell);
    desk.point_at(50, 50);
    desk.press(LEFT);
    desk.release(LEFT);
    desk.talk(&mut shell);

    assert!(!typed_into_the_notices(&mut desk, &mut shell));
}

#[test]
fn a_part_shows_the_desktop_and_all_windows_as_the_keys_do() {
    let mut desk = Desk::new();

    let mut shell = desk.let_in(PART);
    let mut program = desk.enter();

    let _pane = program.opened(&mut desk, 100, 100);
    let asked: VdeShellV1 = shell.global();
    let areas = desk.areas();

    asked.show_desktop();
    desk.talk(&mut shell);

    assert!(desk.areas().is_empty());

    asked.show_desktop();
    desk.talk(&mut shell);

    assert_eq!(desk.areas(), areas);

    asked.show_all_windows();
    desk.talk(&mut shell);

    assert!(desk.shell.is_seen_from_above());

    asked.show_all_windows();
    desk.talk(&mut shell);

    assert!(!desk.shell.is_seen_from_above());
}

#[test]
fn what_is_filmed_is_framed_until_the_film_is_over() {
    let mut desk = Desk::new();

    let mut film = desk.let_in(Guest::Helper);

    let ms = Duration::from_millis;
    let part = Rect::new(10, 20, 300, 200);
    let screen = desk.shell.screens[0].shown.name.clone();

    let frame = film.global::<VdeFilmFramesV1>().get_frame(
        screen.clone(),
        10,
        20,
        300,
        200,
        &film.handle,
        (),
    );

    desk.talk(&mut film);

    assert_eq!(desk.shell.frames_on(&screen), [(part, 0.0)]);
    assert!(desk.shell.frames_on("another").is_empty());

    desk.shell.time_is(ms(1000));

    assert_eq!(desk.shell.frames_on(&screen), [(part, 1.0)]);

    frame.destroy();
    desk.talk(&mut film);

    assert_eq!(desk.shell.frames_on(&screen), [(part, 1.0)]);

    desk.shell.time_is(ms(2000));

    assert!(desk.shell.frames_on(&screen).is_empty());
}

#[test]
fn a_window_that_is_filmed_is_framed_wherever_it_goes_while_nothing_covers_it() {
    let mut desk = Desk::new();

    let mut film = desk.let_in(Guest::Helper);
    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 300, 200);
    let screen = desk.shell.screens[0].shown.name.clone();
    let area = desk.areas()[0];
    let window = desk.shell.desktop.lowest_first().next().unwrap().id;
    let frames: VdeFilmFramesV1 = film.global();

    let _frame = frames.get_frame_of_a_window(identifier_of(window), &film.handle, ());
    let _of_none = frames.get_frame_of_a_window("vde-0-0".to_owned(), &film.handle, ());

    desk.talk(&mut film);

    assert_eq!(desk.shell.frames_on(&screen), [(area, 0.0)]);
    assert!(desk.shell.frames_on("another").is_empty());

    let above = program.opened(&mut desk, 300, 200);

    assert!(desk.shell.frames_on(&screen).is_empty());

    above.toplevel.set_minimized();
    desk.talk(&mut program);

    assert_eq!(desk.shell.frames_on(&screen), [(area, 0.0)]);

    desk.shell.step_the_focused(Side::Left);
    desk.talk(&mut program);
    program.show(&pane, 500, 800);
    desk.talk(&mut program);

    let moved = desk.areas()[0];

    assert_ne!(moved, area);
    assert_eq!(desk.shell.frames_on(&screen), [(moved, 0.0)]);

    pane.toplevel.set_minimized();
    desk.talk(&mut program);

    assert!(desk.shell.frames_on(&screen).is_empty());
}

#[test]
fn a_window_that_fills_the_screen_covers_the_panel() {
    let mut desk = Desk::new();

    let mut shell = desk.let_in(PART);
    let mut program = desk.enter();

    let _panel = shell.shown_part(&mut desk, panel);
    let pane = program.opened(&mut desk, 100, 100);
    let whole = Rect::new(0, 0, 1000, 800);

    pane.toplevel.set_fullscreen(None);
    desk.talk(&mut program);
    program.show(&pane, 1000, 800);
    desk.talk(&mut program);

    assert_eq!(desk.areas(), [Rect::new(0, 0, 1000, 32), whole]);

    let _another = program.opened(&mut desk, 100, 100);

    assert_eq!(desk.areas().last(), Some(&Rect::new(0, 0, 1000, 32)));
}

#[test]
fn a_panel_comes_over_a_window_that_fills_the_screen_while_its_menu_is_open() {
    const BAR: Rect = Rect::new(0, 0, 1000, 32);
    const WHOLE: Rect = Rect::new(0, 0, 1000, 800);

    let mut desk = Desk::new();

    let mut shell = desk.let_in(PART);
    let mut program = desk.enter();

    let _keys = (shell.seat(), program.seat());
    let panel = shell.shown_part(&mut desk, panel);
    let pane = program.opened(&mut desk, 100, 100);

    pane.toplevel.set_fullscreen(None);
    desk.talk(&mut program);
    program.show(&pane, 1000, 800);
    desk.talk(&mut program);
    desk.shell.was_stale(Duration::ZERO);

    assert_eq!(desk.areas(), [WHOLE]);

    let positioner = shell.positioner(BUTTON, MENU);
    let menu = shell.menu_of_a_part(&panel.raw, &positioner);

    desk.talk(&mut shell);
    shell.show_the_menu(&menu);
    desk.talk(&mut shell);
    desk.shell.was_stale(Duration::ZERO);

    assert_eq!(desk.areas()[..2], [WHOLE, BAR]);
    assert_eq!(desk.areas().len(), 3);

    menu.popup.destroy();
    desk.talk(&mut shell);
    desk.shell.was_stale(Duration::ZERO);

    assert_eq!(desk.areas(), [WHOLE]);
}

#[test]
fn a_panel_that_is_pressed_stays_over_what_fills_the_screen_until_the_pointer_leaves_it() {
    let mut desk = Desk::new();

    let mut shell = desk.let_in(PART);
    let mut program = desk.enter();

    let _seats = (shell.seat(), program.seat());
    let panel = shell.shown_part(&mut desk, bottom_panel);
    let pane = program.opened(&mut desk, 100, 100);

    pane.toplevel.set_fullscreen(None);
    desk.talk(&mut program);
    program.show(&pane, 1000, 800);
    desk.talk(&mut program);

    let positioner = shell.positioner(BUTTON, MENU);
    let menu = shell.menu_of_a_part(&panel.raw, &positioner);

    desk.talk(&mut shell);
    shell.show_the_menu(&menu);
    desk.talk(&mut shell);
    desk.point_at(500, 780);
    desk.press(LEFT);
    desk.talk(&mut shell);
    menu.popup.destroy();
    desk.talk(&mut shell);
    desk.point_at(501, 781);
    desk.talk(&mut shell);

    assert_eq!(
        shell.heard.pointed.last(),
        Some(&Pointed::Motion { x: 501.0, y: 13.0 })
    );

    desk.release(LEFT);
    desk.talk(&mut shell);
    desk.shell.was_stale(Duration::ZERO);

    assert_eq!(desk.areas().len(), 2);

    desk.point_at(500, 300);
    desk.shell.was_stale(Duration::ZERO);

    assert_eq!(desk.areas(), [Rect::new(0, 0, 1000, 800)]);

    desk.point_at(500, 780);
    desk.shell.was_stale(Duration::ZERO);

    assert_eq!(desk.areas(), [Rect::new(0, 0, 1000, 800)]);
}

#[test]
fn a_panel_is_clicked_without_taking_the_keys_and_an_overlay_takes_them() {
    let mut desk = Desk::new();

    let mut shell = desk.let_in(PART);
    let mut program = desk.enter();

    let (_, _pointer) = shell.seat();
    let (_, _other_pointer) = program.seat();
    let _panel = shell.shown_part(&mut desk, panel);
    let _pane = program.opened(&mut desk, 100, 100);

    desk.point_at(20, 10);
    desk.press(LEFT);
    desk.release(LEFT);
    desk.hear(Input::Key {
        code: LETTER,
        is_pressed: true,
    });
    desk.talk(&mut shell);
    desk.talk(&mut program);

    let is_a_key = |typed: &Typed| matches!(typed, Typed::Key { .. });

    assert_eq!(shell.heard.pointed.len(), 4);
    assert!(!shell.heard.typed.iter().any(is_a_key));
    assert!(program.heard.typed.iter().any(is_a_key));

    let surface = shell.part(overlay);

    desk.talk(&mut shell);

    let (serial, width, height) = *shell.heard.told_sizes.last().unwrap();

    assert_eq!((width, height), (1000, 768));

    shell.show_part(&surface, serial, (200, 100));
    desk.talk(&mut shell);
    desk.talk(&mut program);

    assert_eq!(desk.areas().last(), Some(&Rect::new(400, 366, 200, 100)));
    assert!(shell.heard.typed.contains(&Typed::Enter));
    assert!(program.heard.typed.contains(&Typed::Leave));

    surface.raw.destroy();
    desk.talk(&mut shell);
    desk.talk(&mut program);

    assert_eq!(shell.heard.typed.last(), Some(&Typed::Leave));
}

#[test]
fn an_overlay_closes_the_menu_of_a_window_and_takes_the_keys() {
    let mut desk = Desk::new();

    let (mut program, mut shell) = (desk.enter(), desk.let_in(PART));

    let _keys = (program.seat(), shell.seat());
    let pane = program.opened(&mut desk, 100, 100);
    let _menu = program.opened_menu(&mut desk, &pane.shell, true);
    let _overlay = shell.shown_part(&mut desk, overlay);

    desk.talk(&mut program);

    assert_eq!(program.heard.dismissed, 1);

    desk.key(LETTER, true, 0);
    desk.talk(&mut shell);

    assert!(
        shell
            .heard
            .typed
            .iter()
            .any(|typed| matches!(typed, Typed::Key { .. }))
    );
}

#[test]
fn a_press_beside_an_overlay_that_lets_it_through_reaches_the_window_and_closes_the_overlay() {
    for is_let_through in [true, false] {
        let mut desk = Desk::new();

        let (mut program, mut shell) = (desk.enter(), desk.let_in(PART));

        let _hands = (program.seat(), shell.seat());
        let _pane = program.opened(&mut desk, 1000, 800);
        let overlay = shell.shown_part(&mut desk, overlay);

        if is_let_through {
            let card = shell
                .global::<WlCompositor>()
                .create_region(&shell.handle, ());

            card.add(0, 0, 200, 100);
            overlay.surface.set_input_region(Some(&card));
            overlay.surface.commit();
            desk.talk(&mut shell);
        }

        desk.point_at(100, 50);
        desk.press(LEFT);
        desk.release(LEFT);
        desk.talk(&mut shell);

        assert_eq!(shell.heard.closed, 0);

        desk.point_at(700, 600);
        desk.press(LEFT);
        desk.release(LEFT);
        desk.talk(&mut program);
        desk.talk(&mut shell);

        let is_pressed = program
            .heard
            .pointed
            .iter()
            .any(|pointed| matches!(pointed, Pointed::Button { .. }));

        assert_eq!(is_pressed, is_let_through);
        assert_eq!(shell.heard.closed > 0, is_let_through);
    }
}

#[test]
fn a_menu_of_a_panel_opens_beside_it_has_the_keys_and_goes_with_it() {
    let mut desk = Desk::new();

    let mut shell = desk.let_in(PART);
    let mut program = desk.enter();

    let _keys = (shell.seat(), program.seat());
    let panel = shell.shown_part(&mut desk, panel);
    let _pane = program.opened(&mut desk, 100, 100);
    let positioner = shell.positioner(BUTTON, MENU);

    positioner
        .set_constraint_adjustment(ConstraintAdjustment::FlipY | ConstraintAdjustment::SlideY);

    let menu = shell.menu_of_a_part(&panel.raw, &positioner);

    desk.talk(&mut shell);
    shell.show_the_menu(&menu);
    desk.talk(&mut shell);

    assert_eq!(shell.heard.places, [Rect::new(10, 32, 60, 80)]);
    assert_eq!(desk.areas().last(), Some(&Rect::new(10, 32, 60, 80)));
    assert!(shell.heard.typed.contains(&Typed::Enter));

    let part = shell.part(notices);

    desk.talk(&mut shell);

    let (serial, ..) = *shell.heard.told_sizes.last().unwrap();

    shell.show_part(&part, serial, (300, 90));
    desk.talk(&mut shell);

    assert_eq!(desk.areas().last(), Some(&Rect::new(10, 32, 60, 80)));

    let _another = program.opened(&mut desk, 100, 100);

    desk.talk(&mut shell);

    assert_eq!(shell.heard.dismissed, 0);

    panel.raw.destroy();
    desk.talk(&mut shell);

    assert_eq!(shell.heard.dismissed, 1);
    assert_eq!(shell.heard.typed.last(), Some(&Typed::Leave));
}

#[test]
fn a_menu_of_a_panel_keeps_off_the_edge_of_the_screen() {
    let mut desk = Desk::new();

    let mut shell = desk.let_in(PART);

    let _keys = shell.seat();
    let panel = shell.shown_part(&mut desk, panel);
    let positioner = shell.positioner(Rect::new(970, -6, 30, 44), MENU);

    positioner.set_constraint_adjustment(ConstraintAdjustment::SlideX);

    let menu = shell.menu_of_a_part(&panel.raw, &positioner);

    desk.talk(&mut shell);
    shell.show_the_menu(&menu);
    desk.talk(&mut shell);

    assert_eq!(shell.heard.places, [Rect::new(934, 38, 60, 80)]);
}

#[test]
fn a_menu_that_is_hung_at_the_whole_thickness_of_its_panel_reaches_to_the_edge_of_the_screen() {
    let mut desk = Desk::new();

    let mut shell = desk.let_in(PART);

    let _keys = shell.seat();
    let panel = shell.shown_part(&mut desk, panel);
    let positioner = shell.positioner(Rect::new(970, 0, 30, 32), MENU);

    positioner.set_constraint_adjustment(ConstraintAdjustment::SlideX);

    let menu = shell.menu_of_a_part(&panel.raw, &positioner);

    desk.talk(&mut shell);
    shell.show_the_menu(&menu);
    desk.talk(&mut shell);

    assert_eq!(shell.heard.places, [Rect::new(940, 32, 60, 80)]);
}

#[test]
fn a_part_is_told_when_its_screen_changes_and_when_it_is_gone() {
    let mut desk = Desk::new();

    let mut shell = desk.let_in(PART);

    let _wallpaper = shell.shown_part(&mut desk, wallpaper);

    desk.shell.show_on(vec![screen("DP-1", 2.0)]);
    desk.talk(&mut shell);

    assert_eq!(shell.heard.closed, 0);
    assert_eq!(shell.sizes_told(), [(1000, 800), (500, 400)]);

    desk.shell.show_on(vec![screen("DP-2", 1.0)]);
    desk.talk(&mut shell);

    assert_eq!(shell.heard.closed, 1);
    assert_eq!(desk.areas(), []);
}

#[test]
fn a_part_that_breaks_the_rules_is_cut_off() {
    type Breaks = fn(&Program);

    let breaks: [(&str, u32, Breaks); 4] = [
        ("vde_shell_surface_v1", 0, |shell| {
            let part = shell.part(wallpaper);

            part.surface.attach(Some(&shell.buffer(4, 4)), 0, 0);
            part.surface.commit();
        }),
        ("vde_shell_surface_v1", 1, |shell| {
            shell.part(wallpaper).raw.ack_configure(4321);
        }),
        ("vde_shell_v1", 0, |shell| {
            let pane = shell.pane();

            wallpaper(
                &shell.global(),
                &pane.surface,
                &shell.global(),
                &shell.handle,
            );
        }),
        ("vde_shell_v1", 0, |shell| {
            let part = shell.part(wallpaper);

            panel(
                &shell.global(),
                &part.surface,
                &shell.global(),
                &shell.handle,
            );
        }),
    ];

    for (interface, code, broken) in breaks {
        let mut desk = Desk::new();

        let mut shell = desk.let_in(PART);

        broken(&shell);

        assert!(!desk.is_heard_by(&mut shell));
        assert_eq!(shell.fault(), Some((interface.to_owned(), code)));
    }
}
