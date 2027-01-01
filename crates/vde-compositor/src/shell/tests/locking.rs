use std::{env, fs, process, time::Duration};

use vde_core::{Rect, Scale, Size, Turn};
use vde_protocol::client::{
    vde_locker_v1::{self, VdeLockerV1},
    vde_shell_surface_v1::VdeShellSurfaceV1,
    vde_shell_v1::VdeShellV1,
};
use wayland_client::{
    Connection, Dispatch, QueueHandle, delegate_noop,
    protocol::{wl_output::WlOutput, wl_surface::WlSurface},
};
use wayland_protocols::ext::session_lock::v1::client::{
    ext_session_lock_manager_v1::ExtSessionLockManagerV1,
    ext_session_lock_surface_v1::{self, ExtSessionLockSurfaceV1},
    ext_session_lock_v1::{self, ExtSessionLockV1},
};

use super::{Desk, Guest, Heard, LETTER, Pane, Program, Typed, parts::PART};
use crate::{
    shell::{Haste, Repeating},
    stage::Stage,
};

const WHOLE: Rect = Rect::new(0, 0, 1000, 800);

fn repeating(name: &str, of: &str) -> Repeating {
    let size = Size {
        width: 1000,
        height: 800,
    };

    Repeating {
        name: name.to_owned(),
        turned: Turn::Upright,
        size,
        stage: Stage::own(of, size, Scale::nearest(1.0).unwrap()),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Locked {
    Asked,
    Covered,
    AnotherIsWanted,
    Finished,
}

impl Dispatch<VdeLockerV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &VdeLockerV1,
        event: vde_locker_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        heard.locks.push(match event {
            vde_locker_v1::Event::Asked => Locked::Asked,
            vde_locker_v1::Event::AnotherIsWanted => Locked::AnotherIsWanted,
            _ => Locked::Covered,
        });
    }
}

impl Dispatch<ExtSessionLockV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &ExtSessionLockV1,
        event: ext_session_lock_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        heard.locks.push(match event {
            ext_session_lock_v1::Event::Locked => Locked::Covered,
            _ => Locked::Finished,
        });
    }
}

impl Dispatch<ExtSessionLockSurfaceV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &ExtSessionLockSurfaceV1,
        event: ext_session_lock_surface_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let ext_session_lock_surface_v1::Event::Configure {
            serial,
            width,
            height,
        } = event
        {
            heard.told_sizes.push((serial, width, height));
        }
    }
}

delegate_noop!(Heard: ExtSessionLockManagerV1);

pub struct Locker {
    pub program: Program,
    raw: VdeLockerV1,
}

impl Locker {
    pub fn enters(desk: &mut Desk) -> Self {
        let mut program = desk.let_in(PART);

        let raw = program
            .global::<VdeShellV1>()
            .get_locker(&program.handle, ());

        desk.talk(&mut program);
        Self { program, raw }
    }

    pub fn unlock(&mut self, desk: &mut Desk) {
        self.raw.unlock();
        desk.talk(&mut self.program);
    }

    pub fn covers_the_screen(&mut self, desk: &mut Desk) -> VdeShellSurfaceV1 {
        let output: WlOutput = self.program.global();
        let surface = self.program.surface();

        let part = self.program.global::<VdeShellV1>().get_lock(
            &surface,
            &output,
            &self.program.handle,
            (),
        );

        surface.commit();
        desk.talk(&mut self.program);
        part.ack_configure(self.program.heard.told_sizes.last().unwrap().0);
        surface.attach(Some(&self.program.buffer(1000, 800)), 0, 0);
        surface.commit();
        desk.talk(&mut self.program);
        part
    }
}

pub fn shown(desk: &mut Desk) {
    desk.shell.due_on("DP-1").was_shown(
        Duration::ZERO,
        Duration::from_millis(10),
        Haste::AtTheBeat,
    );
}

fn a_window(desk: &mut Desk) -> (Program, Pane) {
    let mut program = desk.enter();

    program.seat();

    let pane = program.opened(desk, 100, 80);

    program.heard.typed.clear();
    (program, pane)
}

pub fn lock_with(
    program: &mut Program,
    desk: &mut Desk,
) -> (ExtSessionLockV1, WlSurface, ExtSessionLockSurfaceV1) {
    let lock = program
        .global::<ExtSessionLockManagerV1>()
        .lock(&program.handle, ());
    let surface = program.surface();

    let cover = lock.get_lock_surface(&surface, &program.global(), &program.handle, ());

    desk.talk(program);
    (lock, surface, cover)
}

#[test]
fn nothing_of_a_locked_session_is_seen_or_typed_into_until_it_is_unlocked() {
    let mut desk = Desk::new();

    let (mut program, _pane) = a_window(&mut desk);
    let mut locker = Locker::enters(&mut desk);

    locker.program.seat();
    desk.shell.ask_to_lock();

    assert!(desk.shell.is_locked());
    assert_eq!(desk.areas(), []);

    desk.talk(&mut locker.program);

    assert_eq!(locker.program.heard.locks, [Locked::Asked]);

    let _cover = locker.covers_the_screen(&mut desk);

    assert_eq!(desk.areas(), [WHOLE]);

    shown(&mut desk);
    desk.hear(vde_input::Input::Key {
        code: LETTER,
        is_pressed: true,
    });
    desk.talk(&mut locker.program);
    desk.talk(&mut program);

    assert_eq!(locker.program.heard.locks, [Locked::Asked, Locked::Covered]);
    assert!(matches!(
        locker.program.heard.typed.last(),
        Some(Typed::Key { .. })
    ));
    assert_eq!(program.heard.typed, [Typed::Leave]);

    locker.raw.unlock();
    desk.talk(&mut locker.program);
    desk.talk(&mut program);

    assert!(!desk.shell.is_locked());
    assert_eq!(locker.program.heard.closed, 1);
    assert_eq!(desk.sizes(), [(100, 80)]);
    assert!(program.heard.typed.contains(&Typed::Enter));
}

#[test]
fn a_session_counts_as_locked_once_the_screens_that_repeat_another_show_it_or_are_gone() {
    for is_unplugged in [false, true] {
        let mut desk = Desk::new();

        let mut locker = Locker::enters(&mut desk);

        desk.shell.repeats_on(vec![repeating("HDMI-A-1", "DP-1")]);
        desk.shell.ask_to_lock();
        shown(&mut desk);
        desk.talk(&mut locker.program);

        assert_eq!(locker.program.heard.locks, [Locked::Asked]);

        if is_unplugged {
            desk.shell.repeats_on(Vec::new());
        } else {
            desk.shell.due_on("HDMI-A-1").was_shown(
                Duration::ZERO,
                Duration::from_millis(10),
                Haste::AtTheBeat,
            );
        }

        desk.talk(&mut locker.program);

        assert_eq!(locker.program.heard.locks, [Locked::Asked, Locked::Covered]);
    }
}

#[test]
fn a_locker_that_dies_opens_nothing_and_the_next_one_is_asked() {
    let mut desk = Desk::new();

    let (_program, _pane) = a_window(&mut desk);
    let mut locker = Locker::enters(&mut desk);

    desk.shell.ask_to_lock();

    let _cover = locker.covers_the_screen(&mut desk);

    drop(locker);

    let mut other = desk.enter();

    desk.talk(&mut other);

    assert!(desk.shell.is_locked());
    assert_eq!(desk.areas(), []);

    let next = Locker::enters(&mut desk);

    assert_eq!(next.program.heard.locks, [Locked::Asked]);
}

#[test]
fn a_session_nobody_could_unlock_is_locked_once_somebody_can() {
    let mut desk = Desk::new();

    desk.shell.ask_to_lock();

    assert!(!desk.shell.is_locked());

    let locker = Locker::enters(&mut desk);

    assert!(desk.shell.is_locked());
    assert_eq!(locker.program.heard.locks, [Locked::Asked]);
}

#[test]
fn where_another_person_wants_to_sign_in_the_session_is_locked_first_and_the_locker_told() {
    let mut desk = Desk::new();

    let mut locker = Locker::enters(&mut desk);
    let mut panel = desk.let_in(PART);

    let shell = panel.global::<VdeShellV1>();

    shell.lock_for_another();
    desk.talk(&mut panel);
    desk.talk(&mut locker.program);

    assert!(desk.shell.is_locked());
    assert_eq!(
        locker.program.heard.locks,
        [Locked::Asked, Locked::AnotherIsWanted]
    );

    let _cover = locker.covers_the_screen(&mut desk);

    shown(&mut desk);
    desk.talk(&mut locker.program);

    assert_eq!(locker.program.heard.locks.last(), Some(&Locked::Covered));

    shell.lock_for_another();
    desk.talk(&mut panel);
    desk.talk(&mut locker.program);

    assert_eq!(
        locker.program.heard.locks.last(),
        Some(&Locked::AnotherIsWanted)
    );
}

#[test]
fn a_session_that_cannot_be_locked_tells_nobody_that_another_person_wants_to_sign_in() {
    let mut desk = Desk::new();

    let mut unable = desk.let_in(PART);

    unable
        .global::<VdeShellV1>()
        .get_unable_locker(&unable.handle, ());
    desk.talk(&mut unable);
    desk.shell.ask_to_lock_for_another();
    desk.talk(&mut unable);

    assert!(!desk.shell.is_locked());
    assert_eq!(unable.heard.locks, [Locked::Asked]);
}

#[test]
fn a_session_left_for_another_console_locks_itself_once_where_that_is_wanted() {
    let mut desk = Desk::new();

    let mut locker = Locker::enters(&mut desk);

    desk.shell.is_left_for_another_console();

    assert!(!desk.shell.is_locked());

    desk.shell.locks_when_left(true);
    desk.shell.is_left_for_another_console();
    desk.shell.is_left_for_another_console();
    desk.talk(&mut locker.program);

    assert!(desk.shell.is_locked());
    assert_eq!(locker.program.heard.locks, [Locked::Asked]);
}

#[test]
fn who_can_let_nobody_in_is_told_of_each_wish_for_a_lock_and_the_session_stays_open() {
    let mut desk = Desk::new();

    let mut unable = desk.let_in(PART);

    let raw = unable
        .global::<VdeShellV1>()
        .get_unable_locker(&unable.handle, ());

    desk.talk(&mut unable);

    assert_eq!(unable.heard.locks, []);

    desk.shell.ask_to_lock();
    desk.shell.ask_to_lock();
    desk.shell.lock_once();
    desk.talk(&mut unable);

    assert!(!desk.shell.is_locked());
    assert_eq!(unable.heard.locks, [Locked::Asked, Locked::Asked]);

    raw.unlock();
    desk.talk(&mut unable);

    assert!(!desk.shell.is_locked());

    let next = Locker::enters(&mut desk);

    assert!(desk.shell.is_locked());
    assert_eq!(next.program.heard.locks, [Locked::Asked]);
}

#[test]
fn who_can_let_nobody_in_opens_nothing_that_is_locked() {
    let mut desk = Desk::new();

    let locker = Locker::enters(&mut desk);

    desk.shell.ask_to_lock();
    drop(locker);

    let mut unable = desk.let_in(PART);

    let raw = unable
        .global::<VdeShellV1>()
        .get_unable_locker(&unable.handle, ());

    desk.talk(&mut unable);
    raw.unlock();
    desk.talk(&mut unable);

    assert!(desk.shell.is_locked());
    assert_eq!(unable.heard.locks, []);
}

#[test]
fn a_stranger_never_takes_over_a_lock_that_ours_let_fall() {
    let mut desk = Desk::new();

    let locker = Locker::enters(&mut desk);

    desk.shell.ask_to_lock();
    drop(locker);

    let mut stranger = desk.enter();

    lock_with(&mut stranger, &mut desk);

    assert_eq!(stranger.heard.locks, [Locked::Finished]);
    assert!(desk.shell.is_locked());

    let next = Locker::enters(&mut desk);

    assert_eq!(next.program.heard.locks, [Locked::Asked]);
}

#[test]
fn a_lock_of_others_that_died_is_taken_up_by_the_next_where_there_is_none_of_ours() {
    let mut desk = Desk::new();

    let mut first = desk.enter();

    lock_with(&mut first, &mut desk);
    drop(first);

    let mut second = desk.enter();

    lock_with(&mut second, &mut desk);

    assert!(desk.shell.is_locked());
    assert_eq!(second.heard.locks, []);
}

#[test]
fn a_program_that_is_no_locker_unlocks_nothing() {
    let mut desk = Desk::new();

    let _locker = Locker::enters(&mut desk);
    let mut intruder = Locker::enters(&mut desk);

    desk.shell.ask_to_lock();

    let other = Locker::enters(&mut desk);

    drop(other);
    desk.talk(&mut intruder.program);

    assert!(desk.shell.is_locked());

    let mut stranger = desk.let_in(Guest::Program);

    desk.talk(&mut stranger);

    assert!(
        stranger
            .heard
            .globals
            .iter()
            .all(|(_, name, _)| name != "vde_shell_v1")
    );
}

#[test]
fn a_compositor_that_comes_after_one_that_died_is_locked_if_that_was() {
    let path = env::temp_dir().join(format!("vde-lock-{}", process::id()));
    let mut desk = Desk::new();

    fs::write(&path, "").unwrap();

    desk.shell.is_open_while_there_is(path.clone());

    assert!(!desk.shell.is_locked());

    let locker = Locker::enters(&mut desk);

    desk.shell.ask_to_lock();
    drop((locker, desk));

    let mut desk = Desk::new();

    desk.shell.is_open_while_there_is(path.clone());

    assert!(desk.shell.is_locked());

    let mut locker = Locker::enters(&mut desk);

    assert_eq!(locker.program.heard.locks, [Locked::Asked]);

    locker.raw.unlock();
    desk.talk(&mut locker.program);

    assert!(!desk.shell.is_locked());
    assert!(path.exists());

    fs::remove_file(path).unwrap();
}

#[test]
fn a_locker_of_others_locks_and_unlocks_and_a_second_one_is_turned_away() {
    let mut desk = Desk::new();

    let (_program, _pane) = a_window(&mut desk);
    let mut theirs = desk.enter();

    let (lock, surface, cover) = lock_with(&mut theirs, &mut desk);

    assert!(desk.shell.is_locked());

    cover.ack_configure(theirs.heard.told_sizes[0].0);
    surface.attach(Some(&theirs.buffer(1000, 800)), 0, 0);
    surface.commit();
    desk.talk(&mut theirs);
    shown(&mut desk);
    desk.talk(&mut theirs);

    assert_eq!(theirs.heard.locks, [Locked::Covered]);
    assert_eq!(desk.areas(), [WHOLE]);

    let mut second = desk.enter();

    let (_, surface, _cover) = lock_with(&mut second, &mut desk);

    assert_eq!(second.heard.locks, [Locked::Finished]);
    assert_eq!(second.heard.told_sizes, []);

    surface.attach(Some(&second.buffer(1000, 800)), 0, 0);
    surface.commit();
    desk.talk(&mut second);

    assert_eq!(desk.areas(), [WHOLE]);

    lock.unlock_and_destroy();
    desk.talk(&mut theirs);

    assert!(!desk.shell.is_locked());
}

#[test]
fn who_watches_the_windows_is_told_that_a_locker_of_others_locked_and_unlocked() {
    let mut desk = Desk::new();

    let mut panel = desk.let_in(PART);
    let mut theirs = desk.enter();

    panel.global::<VdeShellV1>().get_windows(&panel.handle, ());
    desk.talk(&mut panel);

    let (lock, surface, cover) = lock_with(&mut theirs, &mut desk);

    desk.talk(&mut panel);

    assert_eq!(panel.heard.told_locked, [true]);

    let mut late = desk.let_in(PART);

    late.global::<VdeShellV1>().get_windows(&late.handle, ());
    desk.talk(&mut late);

    assert_eq!(late.heard.told_locked, [true]);

    cover.ack_configure(theirs.heard.told_sizes[0].0);
    surface.attach(Some(&theirs.buffer(1000, 800)), 0, 0);
    surface.commit();
    desk.talk(&mut theirs);
    shown(&mut desk);
    desk.talk(&mut theirs);
    lock.unlock_and_destroy();
    desk.talk(&mut theirs);
    desk.talk(&mut panel);

    assert_eq!(panel.heard.told_locked, [true, false]);
}

#[test]
fn a_locker_of_others_that_unlocks_too_soon_or_leaves_opens_nothing() {
    let mut desk = Desk::new();

    let mut ours = Locker::enters(&mut desk);
    let mut theirs = desk.enter();

    let (lock, ..) = lock_with(&mut theirs, &mut desk);

    lock.unlock_and_destroy();

    assert!(!desk.is_heard_by(&mut theirs));

    drop(theirs);
    desk.talk(&mut ours.program);

    assert!(desk.shell.is_locked());
    assert_eq!(ours.program.heard.locks, [Locked::Asked]);
}

#[test]
fn a_lock_that_lost_its_hold_leaves_nothing_over_the_next_one() {
    let mut desk = Desk::new();

    let mut first = desk.enter();

    first.seat();

    let (lock, surface, cover) = lock_with(&mut first, &mut desk);

    cover.ack_configure(first.heard.told_sizes[0].0);
    surface.attach(Some(&first.buffer(1000, 800)), 0, 0);
    surface.commit();
    desk.talk(&mut first);

    assert_eq!(desk.areas(), [WHOLE]);

    lock.destroy();
    desk.talk(&mut first);
    first.heard.typed.clear();

    assert_eq!(desk.areas(), []);

    let mut second = desk.enter();

    second.seat();

    let (_second_lock, second_surface, second_cover) = lock_with(&mut second, &mut desk);

    second_cover.ack_configure(second.heard.told_sizes[0].0);
    second_surface.attach(Some(&second.buffer(1000, 800)), 0, 0);
    second_surface.commit();
    desk.talk(&mut second);
    second.heard.typed.clear();

    desk.hear(vde_input::Input::Key {
        code: LETTER,
        is_pressed: true,
    });
    desk.talk(&mut first);
    desk.talk(&mut second);

    assert_eq!(desk.areas(), [WHOLE]);
    assert!(first.heard.typed.is_empty());
    assert!(matches!(second.heard.typed.last(), Some(Typed::Key { .. })));
}
