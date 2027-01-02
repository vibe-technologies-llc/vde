use std::time::Duration;

use vde_config::{Flash, Motion};
use vde_core::Rect;
use vde_protocol::client::vde_shell_v1::VdeShellV1;
use wayland_protocols::xdg::system_bell::v1::client::xdg_system_bell_v1::XdgSystemBellV1;

use super::{Desk, locking::lock_with, parts::PART};
use crate::shell::flashing::{COOLDOWN, LASTS, PEAK, STILL_OPACITY};

fn ms(millis: u64) -> Duration {
    Duration::from_millis(millis)
}

#[test]
fn a_flash_is_soft_from_nothing_to_nothing_and_leaves_nothing_to_draw_after_it() {
    let mut desk = Desk::new();

    let whole = desk.shell.area_of("DP-1").unwrap();

    desk.shell.flashes_as(Flash::Screen);

    let mut program = desk.enter();

    let window = program.named(&mut desk, "First");

    desk.at(ms(1000));

    let bell: XdgSystemBellV1 = program.global();

    bell.ring(Some(&window.surface));
    desk.talk(&mut program);

    let start = desk.shell.flash_on("DP-1").unwrap();

    assert_eq!(
        start.area,
        Rect::new(0, 0, whole.size.width, whole.size.height)
    );
    assert_eq!(start.opacity, 0.0);
    assert!(!start.is_still);
    assert!(!desk.shell.is_at_rest_on("DP-1"));

    let mut brightest = 0.0_f32;

    for step in (0..400).step_by(20) {
        desk.at(ms(1000 + step));

        let shown = desk.shell.flash_on("DP-1").unwrap();

        assert!(
            shown.opacity <= 0.5,
            "opacity {} exceeded 0.5",
            shown.opacity
        );

        brightest = brightest.max(shown.opacity);
    }

    assert!((brightest - PEAK).abs() < 0.01, "brightest was {brightest}");

    desk.at(ms(1000) + LASTS);

    assert_eq!(desk.shell.flash_on("DP-1"), None);
    assert!(desk.shell.is_at_rest_on("DP-1"));
}

#[test]
fn at_most_one_flash_a_second_across_several_programs_and_nothing_is_queued() {
    let mut desk = Desk::new();

    desk.shell.flashes_as(Flash::Window);

    let mut first = desk.enter();

    let window_a = first.named(&mut desk, "First");
    let mut second = desk.enter();

    let window_b = second.named(&mut desk, "Second");
    let mut part = desk.let_in(PART);

    let shell: VdeShellV1 = part.global();

    desk.at(ms(2000));

    let bell_a: XdgSystemBellV1 = first.global();
    let bell_b: XdgSystemBellV1 = second.global();

    bell_a.ring(Some(&window_a.surface));
    desk.talk(&mut first);

    desk.at(ms(2200));

    let area_a = desk.shell.flash_on("DP-1").unwrap().area;

    bell_b.ring(Some(&window_b.surface));
    desk.talk(&mut second);

    assert_eq!(desk.shell.flash_on("DP-1").unwrap().area, area_a);

    desk.at(ms(2500));

    assert_eq!(desk.shell.flash_on("DP-1"), None);

    shell.flash(String::new());
    desk.talk(&mut part);

    assert_eq!(desk.shell.flash_on("DP-1"), None);

    desk.at(ms(2000) + COOLDOWN);

    assert_eq!(desk.shell.flash_on("DP-1"), None);

    bell_b.ring(Some(&window_b.surface));
    desk.talk(&mut second);

    desk.at(ms(2000) + COOLDOWN + LASTS / 2);

    let flashed_b = desk.shell.flash_on("DP-1").unwrap();

    assert_ne!(flashed_b.area, area_a);
    assert!(flashed_b.opacity > 0.0);
}

#[test]
fn with_animations_off_the_flash_is_a_still_border_for_the_same_time() {
    let mut desk = Desk::new();

    desk.shell.flashes_as(Flash::Window);
    desk.shell.moves_as(Motion {
        is_on: false,
        ..Motion::default()
    });

    let mut program = desk.enter();

    let window = program.named(&mut desk, "First");

    desk.at(ms(1000));

    let bell: XdgSystemBellV1 = program.global();

    bell.ring(Some(&window.surface));
    desk.talk(&mut program);

    for offset in [0, 100, 200, 399] {
        desk.at(ms(1000 + offset));

        let shown = desk.shell.flash_on("DP-1").unwrap();

        assert!(shown.is_still);
        assert_eq!(shown.opacity, STILL_OPACITY);
        assert!(shown.opacity <= 0.5);
    }

    desk.at(ms(1000) + LASTS);

    assert_eq!(desk.shell.flash_on("DP-1"), None);
}

#[test]
fn the_right_window_flashes_by_bell_or_shell_request_else_the_whole_screen() {
    let mut desk = Desk::new();

    let whole = desk.shell.area_of("DP-1").unwrap();

    desk.shell.flashes_as(Flash::Window);

    let mut program = desk.enter();

    let window = program.named(&mut desk, "Mail");

    window.toplevel.set_app_id("org.example.Mail".to_owned());
    window.surface.commit();
    desk.talk(&mut program);

    let mut part = desk.let_in(PART);

    let shell: VdeShellV1 = part.global();

    desk.at(ms(1000));
    shell.flash("org.example.Mail".to_owned());
    desk.talk(&mut part);
    desk.at(ms(1200));

    let on_window = desk.shell.flash_on("DP-1").unwrap();

    assert_ne!(
        on_window.area,
        Rect::new(0, 0, whole.size.width, whole.size.height)
    );
    assert!(on_window.area.size.width > 0 && on_window.area.size.height > 0);

    desk.at(ms(3000));
    shell.flash("org.example.Unknown".to_owned());
    desk.talk(&mut part);
    desk.at(ms(3200));

    let on_screen = desk.shell.flash_on("DP-1").unwrap();

    assert_eq!(
        on_screen.area,
        Rect::new(0, 0, whole.size.width, whole.size.height)
    );
    assert_eq!(on_screen.corner, 0);

    desk.shell.flashes_as(Flash::Off);

    assert_eq!(desk.shell.flash_on("DP-1"), None);

    desk.at(ms(5000));
    shell.flash("org.example.Mail".to_owned());
    desk.talk(&mut part);

    assert_eq!(desk.shell.flash_on("DP-1"), None);
}

#[test]
fn no_flash_while_locked_and_programs_outside_the_shell_cannot_ask_for_it() {
    let mut desk = Desk::new();

    desk.shell.flashes_as(Flash::Screen);

    let mut outsider = desk.enter();

    assert!(
        !outsider
            .heard
            .globals
            .iter()
            .any(|(_, interface, _)| interface == "vde_shell_v1")
    );

    let mut part = desk.let_in(PART);

    let shell: VdeShellV1 = part.global();
    let _lock = lock_with(&mut part, &mut desk);

    assert!(desk.shell.is_locked());

    desk.at(ms(1000));
    shell.flash(String::new());
    desk.talk(&mut part);

    assert_eq!(desk.shell.flash_on("DP-1"), None);

    let bell: XdgSystemBellV1 = outsider.global();

    bell.ring(None);
    desk.talk(&mut outsider);

    assert_eq!(desk.shell.flash_on("DP-1"), None);
}
