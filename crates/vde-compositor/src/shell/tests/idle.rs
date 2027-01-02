use std::time::Duration;

use vde_protocol::client::{vde_awake_v1::VdeAwakeV1, vde_shell_v1::VdeShellV1};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, WEnum, delegate_noop};
use wayland_protocols::{
    ext::idle_notify::v1::client::{
        ext_idle_notification_v1::{self, ExtIdleNotificationV1},
        ext_idle_notifier_v1::ExtIdleNotifierV1,
    },
    wp::idle_inhibit::zv1::client::{
        zwp_idle_inhibit_manager_v1::ZwpIdleInhibitManagerV1,
        zwp_idle_inhibitor_v1::ZwpIdleInhibitorV1,
    },
};
use wayland_protocols_wlr::output_power_management::v1::client::{
    zwlr_output_power_manager_v1::ZwlrOutputPowerManagerV1,
    zwlr_output_power_v1::{self, Mode, ZwlrOutputPowerV1},
};

use super::{Desk, Guest, Heard, Program, locking::Locker, parts::PART, screen};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerEvent {
    Mode(Mode),
    Failed,
}

const fn ms(count: u64) -> Duration {
    Duration::from_millis(count)
}

impl Dispatch<ExtIdleNotificationV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &ExtIdleNotificationV1,
        event: ext_idle_notification_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        heard
            .idled
            .push(matches!(event, ext_idle_notification_v1::Event::Idled));
    }
}

impl Dispatch<ZwlrOutputPowerV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &ZwlrOutputPowerV1,
        event: zwlr_output_power_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_output_power_v1::Event::Mode {
                mode: WEnum::Value(mode),
            } => heard.power.push(PowerEvent::Mode(mode)),

            zwlr_output_power_v1::Event::Failed => heard.power.push(PowerEvent::Failed),
            _ => {}
        }
    }
}

delegate_noop!(Heard: ExtIdleNotifierV1);
delegate_noop!(Heard: ZwpIdleInhibitManagerV1);
delegate_noop!(Heard: ZwpIdleInhibitorV1);
delegate_noop!(Heard: VdeAwakeV1);
delegate_noop!(Heard: ZwlrOutputPowerManagerV1);

fn told(desk: &mut Desk, program: &mut Program) -> Vec<bool> {
    desk.talk(program);
    std::mem::take(&mut program.heard.idled)
}

#[test]
fn a_program_is_told_when_nobody_is_here_and_when_someone_is_back() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    desk.shell.time_is(ms(1000));
    program.global::<ExtIdleNotifierV1>().get_idle_notification(
        500,
        &program.global(),
        &program.handle,
        (),
    );

    assert!(told(&mut desk, &mut program).is_empty());
    assert_eq!(desk.shell.has_to_look_at(), Some(ms(1500)));

    desk.shell.someone_is_here(ms(1200));
    desk.shell.time_is(ms(1600));

    assert!(told(&mut desk, &mut program).is_empty());
    assert_eq!(desk.shell.has_to_look_at(), Some(ms(1700)));

    desk.shell.time_is(ms(1700));
    desk.shell.time_is(ms(1800));

    assert_eq!(told(&mut desk, &mut program), [true]);
    assert_eq!(desk.shell.has_to_look_at(), None);

    desk.shell.someone_is_here(ms(1900));
    desk.shell.someone_is_here(ms(1901));

    assert_eq!(told(&mut desk, &mut program), [false]);
}

#[test]
fn a_window_that_is_seen_keeps_the_screens_lit_and_one_put_away_does_not() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 10, 10);

    desk.shell.rests_after(Some(ms(500)));
    desk.shell.time_is(ms(1000));

    let inhibitor = program
        .global::<ZwpIdleInhibitManagerV1>()
        .create_inhibitor(&pane.surface, &program.handle, ());

    program
        .global::<ExtIdleNotifierV1>()
        .get_input_idle_notification(700, &program.global(), &program.handle, ());
    desk.talk(&mut program);
    desk.shell.was_stale(Duration::ZERO);
    desk.shell.time_is(ms(2000));

    assert!(!desk.shell.is_at_rest());
    assert_eq!(told(&mut desk, &mut program), [true]);

    pane.toplevel.set_minimized();
    desk.talk(&mut program);
    desk.shell.time_is(ms(2499));

    assert!(!desk.shell.is_at_rest());

    desk.shell.time_is(ms(2500));

    assert!(desk.shell.is_at_rest());

    desk.shell.someone_is_here(ms(2600));

    assert!(!desk.shell.is_at_rest());

    inhibitor.destroy();
    desk.talk(&mut program);
    desk.shell.time_is(ms(3100));

    assert!(desk.shell.is_at_rest());
}

#[test]
fn a_part_keeps_the_screens_lit_without_a_window_until_it_lets_go() {
    let mut desk = Desk::new();

    let mut part = desk.let_in(PART);

    desk.shell.rests_after(Some(ms(500)));
    desk.shell.time_is(ms(1000));

    let kept = part
        .global::<VdeShellV1>()
        .keep_awake("Film".to_owned(), &part.handle, ());

    desk.talk(&mut part);
    desk.shell.time_is(ms(5000));

    assert!(!desk.shell.is_at_rest());
    assert_eq!(desk.shell.idle.kept_lit_by.as_deref(), Some("Film"));

    kept.destroy();
    desk.talk(&mut part);
    desk.shell.time_is(ms(5499));

    assert!(!desk.shell.is_at_rest());

    desk.shell.time_is(ms(5500));

    assert!(desk.shell.is_at_rest());
}

#[test]
fn screens_that_never_rest_stay_lit() {
    let mut desk = Desk::new();

    desk.shell.time_is(ms(1000));
    desk.shell.time_is(Duration::from_hours(20));

    assert!(!desk.shell.is_at_rest());
    assert_eq!(desk.shell.has_to_look_at(), None);
}

#[test]
fn output_power_management_darkens_and_wakes_individual_screens_and_follows_idle() {
    let mut desk = Desk::new();

    desk.shell
        .show_on(vec![screen("DP-1", 1.0), screen("HDMI-1", 1.0)]);

    let mut tool = desk.enter();
    let mut watcher = desk.enter();
    let manager: ZwlrOutputPowerManagerV1 = tool.global();

    let first = manager.get_output_power(&tool.nth_global(0), &tool.handle, ());
    let second = manager.get_output_power(&tool.nth_global(1), &tool.handle, ());
    let _watched = watcher
        .global::<ZwlrOutputPowerManagerV1>()
        .get_output_power(&watcher.nth_global(0), &watcher.handle, ());

    desk.talk(&mut tool);
    desk.talk(&mut watcher);

    assert_eq!(
        tool.heard.power,
        [PowerEvent::Mode(Mode::On), PowerEvent::Mode(Mode::On)]
    );
    assert_eq!(watcher.heard.power, [PowerEvent::Mode(Mode::On)]);
    assert!(!desk.shell.is_screen_at_rest("DP-1"));
    assert!(!desk.shell.is_screen_at_rest("HDMI-1"));

    first.set_mode(Mode::Off);
    desk.talk(&mut tool);
    desk.talk(&mut watcher);

    assert!(desk.shell.is_screen_at_rest("DP-1"));
    assert!(!desk.shell.is_screen_at_rest("HDMI-1"));
    assert!(!desk.shell.are_all_screens_at_rest());
    assert_eq!(
        watcher.heard.power.last(),
        Some(&PowerEvent::Mode(Mode::Off))
    );

    second.set_mode(Mode::Off);
    desk.talk(&mut tool);

    assert!(desk.shell.are_all_screens_at_rest());

    drop((tool, manager, first, second));
    desk.talk(&mut watcher);

    assert!(desk.shell.is_screen_at_rest("DP-1"));

    let mut waker = desk.enter();

    let power = waker.global::<ZwlrOutputPowerManagerV1>().get_output_power(
        &waker.nth_global(0),
        &waker.handle,
        (),
    );

    desk.talk(&mut waker);

    assert_eq!(waker.heard.power, [PowerEvent::Mode(Mode::Off)]);

    power.set_mode(Mode::On);
    desk.talk(&mut waker);
    desk.talk(&mut watcher);

    assert!(!desk.shell.is_screen_at_rest("DP-1"));
    assert_eq!(
        watcher.heard.power.last(),
        Some(&PowerEvent::Mode(Mode::On))
    );

    power.set_mode(Mode::Off);
    desk.talk(&mut waker);
    desk.shell.someone_touches_something(ms(300));

    assert!(desk.shell.is_screen_at_rest("DP-1"));

    desk.shell.someone_touches_something(ms(1100));

    assert!(!desk.shell.is_screen_at_rest("DP-1"));

    desk.shell.rests_after(Some(ms(500)));
    desk.shell.time_is(ms(1200));
    desk.shell.time_is(ms(1700));
    desk.talk(&mut watcher);

    assert!(desk.shell.is_at_rest());
    assert_eq!(
        watcher.heard.power.last(),
        Some(&PowerEvent::Mode(Mode::Off))
    );

    power.set_mode(Mode::On);
    desk.talk(&mut waker);
    desk.talk(&mut watcher);

    assert!(!desk.shell.is_at_rest());
    assert_eq!(
        watcher.heard.power.last(),
        Some(&PowerEvent::Mode(Mode::On))
    );

    desk.shell.show_on(vec![screen("HDMI-1", 1.0)]);
    desk.talk(&mut waker);
    desk.talk(&mut watcher);

    assert_eq!(waker.heard.power.last(), Some(&PowerEvent::Failed));
    assert_eq!(watcher.heard.power.last(), Some(&PowerEvent::Failed));

    power.set_mode(Mode::Off);
    desk.talk(&mut waker);
}

#[test]
fn output_power_management_works_while_locked_refuses_sandboxes_and_bad_modes() {
    let mut desk = Desk::new();

    let sandboxed = desk.let_in(Guest::Sandboxed);

    assert!(
        !sandboxed
            .heard
            .globals
            .iter()
            .any(|(_, name, _)| name == "zwlr_output_power_manager_v1")
    );

    let _locker = Locker::enters(&mut desk);
    let mut tool = desk.enter();

    let power = tool.global::<ZwlrOutputPowerManagerV1>().get_output_power(
        &tool.global(),
        &tool.handle,
        (),
    );

    desk.talk(&mut tool);
    desk.shell.ask_to_lock();

    power.set_mode(Mode::Off);
    desk.talk(&mut tool);

    assert!(desk.shell.is_screen_at_rest("DP-1"));
    assert_eq!(tool.heard.power.last(), Some(&PowerEvent::Mode(Mode::Off)));

    power.set_mode(Mode::On);
    desk.talk(&mut tool);

    assert!(!desk.shell.is_screen_at_rest("DP-1"));
    assert_eq!(tool.heard.power.last(), Some(&PowerEvent::Mode(Mode::On)));

    let mut bad = desk.enter();

    let bad_power =
        bad.global::<ZwlrOutputPowerManagerV1>()
            .get_output_power(&bad.global(), &bad.handle, ());

    desk.talk(&mut bad);
    bad_power
        .send_request(zwlr_output_power_v1::Request::SetMode {
            mode: WEnum::Unknown(99),
        })
        .unwrap();

    assert!(!desk.is_heard_by(&mut bad));
    assert_eq!(
        bad.fault(),
        Some((
            "zwlr_output_power_v1".to_owned(),
            zwlr_output_power_v1::Error::InvalidMode as u32
        ))
    );
}

#[test]
fn a_part_can_put_the_screens_to_rest_and_wake_them_again() {
    let mut desk = Desk::new();

    let mut part = desk.let_in(PART);

    desk.shell.time_is(ms(1000));
    part.global::<VdeShellV1>().rest();
    desk.talk(&mut part);

    assert!(desk.shell.is_at_rest());
    assert!(!desk.shell.is_idle_at_rest());

    part.global::<VdeShellV1>().wake();
    desk.talk(&mut part);

    assert!(!desk.shell.is_at_rest());

    part.global::<VdeShellV1>().rest();
    desk.talk(&mut part);

    assert!(desk.shell.is_at_rest());

    desk.shell.someone_is_here(ms(2000));

    assert!(!desk.shell.is_at_rest());
}

#[test]
fn screens_darken_at_the_battery_or_power_time_with_ten_seconds_grace_when_unplugged() {
    let mut desk = Desk::new();

    let mut part = desk.let_in(PART);

    desk.shell.rests_after(Some(Duration::from_secs(600)));
    desk.shell
        .rests_after_on_battery(Some(Duration::from_secs(120)));

    desk.shell.time_is(Duration::from_secs(0));
    desk.shell.someone_is_here(Duration::from_secs(0));

    desk.shell.time_is(Duration::from_secs(300));

    assert!(!desk.shell.is_at_rest());

    part.global::<VdeShellV1>().on_battery(1);
    desk.talk(&mut part);

    assert!(!desk.shell.is_at_rest());

    desk.shell.time_is(Duration::from_secs(309));

    assert!(!desk.shell.is_at_rest());

    desk.shell.time_is(Duration::from_secs(310));

    assert!(desk.shell.is_at_rest());

    part.global::<VdeShellV1>().on_battery(0);
    desk.talk(&mut part);

    assert!(!desk.shell.is_at_rest());

    desk.shell.time_is(Duration::from_secs(599));

    assert!(!desk.shell.is_at_rest());

    desk.shell.time_is(Duration::from_secs(600));

    assert!(desk.shell.is_at_rest());

    desk.shell.someone_is_here(Duration::from_secs(700));
    desk.shell.time_is(Duration::from_secs(760));
    part.global::<VdeShellV1>().on_battery(1);
    desk.talk(&mut part);

    desk.shell.time_is(Duration::from_secs(819));

    assert!(!desk.shell.is_at_rest());

    desk.shell.time_is(Duration::from_secs(820));

    assert!(desk.shell.is_at_rest());
}
