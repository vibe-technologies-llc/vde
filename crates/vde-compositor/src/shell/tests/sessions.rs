use std::{env, fs, path::PathBuf, process, time::Duration};

use vde_core::Rect;
use vde_protocol::session_management::client::{
    xdg_session_manager_v1::{Reason, XdgSessionManagerV1},
    xdg_session_v1::{self, XdgSessionV1},
    xdg_toplevel_session_v1::{self, XdgToplevelSessionV1},
};
use vde_wm::{Placement, WindowId};
use wayland_client::{Connection, Dispatch, QueueHandle, delegate_noop};
use wayland_protocols::xdg::shell::client::{xdg_toplevel::State, xdg_wm_base::XdgWmBase};

use super::{Desk, Heard, Pane, Program};

const LIES: Rect = Rect::new(120, 90, 300, 200);
const MAIN: &str = "main";

#[derive(Debug, PartialEq, Eq)]
pub enum Told {
    Created(String),
    Restored,
    Replaced,
    Window,
}

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        Self(env::temp_dir().join(format!("vde-sessions-{name}-{}", process::id())))
    }

    fn file(&self) -> PathBuf {
        self.0.join("window-sessions")
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Dispatch<XdgSessionV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &XdgSessionV1,
        event: xdg_session_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        heard.sessions.push(match event {
            xdg_session_v1::Event::Created { session_id } => Told::Created(session_id),
            xdg_session_v1::Event::Restored => Told::Restored,
            xdg_session_v1::Event::Replaced => Told::Replaced,
            _ => return,
        });
    }
}

impl Dispatch<XdgToplevelSessionV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &XdgToplevelSessionV1,
        event: xdg_toplevel_session_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if matches!(event, xdg_toplevel_session_v1::Event::Restored) {
            heard.sessions.push(Told::Window);
        }
    }
}

delegate_noop!(Heard: XdgSessionManagerV1);

impl Program {
    fn session_asked_for(&self, reason: Reason, known: Option<&str>) -> XdgSessionV1 {
        self.global::<XdgSessionManagerV1>().get_session(
            reason,
            known.map(str::to_owned),
            &self.handle,
            (),
        )
    }

    pub(super) fn uncommitted(&self) -> Pane {
        let surface = self.surface();
        let shell = self
            .global::<XdgWmBase>()
            .get_xdg_surface(&surface, &self.handle, ());
        let toplevel = shell.get_toplevel(&self.handle, ());

        Pane {
            surface,
            shell,
            toplevel,
        }
    }
}

struct Started {
    program: Program,
    session: XdgSessionV1,
    pane: Pane,
    window: XdgToplevelSessionV1,
}

fn desk_keeping_at(folder: &Folder) -> Desk {
    let mut desk = Desk::new();

    desk.shell.has_desks(2, false);
    desk.shell.keeps_the_sessions_at(folder.file());
    desk
}

fn started(desk: &mut Desk, reason: Reason, known: Option<&str>) -> Started {
    started_as("", desk, reason, known)
}

fn started_as(program: &str, desk: &mut Desk, reason: Reason, known: Option<&str>) -> Started {
    let app_id = program.to_owned();
    let mut program = desk.enter();

    let session = program.session_asked_for(reason, known);
    let pane = program.uncommitted();

    let window = session.restore_toplevel(&pane.toplevel, MAIN.to_owned(), &program.handle, ());

    pane.toplevel.set_app_id(app_id);
    pane.surface.commit();
    desk.talk(&mut program);
    Started {
        program,
        session,
        pane,
        window,
    }
}

fn shown(desk: &mut Desk, started: &mut Started, (width, height): (i32, i32)) -> WindowId {
    started.program.show(&started.pane, width, height);
    desk.talk(&mut started.program);
    desk.shell.desktop.latest_first()[0].0
}

fn named_by(started: &Started) -> String {
    started
        .program
        .heard
        .sessions
        .iter()
        .find_map(|told| match told {
            Told::Created(id) => Some(id.clone()),
            _ => None,
        })
        .unwrap()
}

fn left_behind(folder: &Folder, arranged: impl FnOnce(&mut Desk, WindowId)) -> String {
    let mut desk = desk_keeping_at(folder);

    let mut first = started(&mut desk, Reason::Launch, None);

    let window = shown(&mut desk, &mut first, (LIES.size.width, LIES.size.height));

    desk.shell.desktop.lies_at(window, LIES);
    arranged(&mut desk, window);
    desk.shell.keep_the_sessions_now();

    named_by(&first)
}

fn last_told(started: &Started) -> (i32, i32, Vec<State>) {
    started.program.heard.configured.last().unwrap().clone()
}

#[test]
fn a_program_that_is_started_again_finds_its_window_where_it_was() {
    let folder = Folder::new("place");
    let id = left_behind(&folder, |_, _| {});

    let mut desk = desk_keeping_at(&folder);

    let mut again = started(&mut desk, Reason::Launch, Some(&id));

    assert_eq!(again.program.heard.sessions, [Told::Restored, Told::Window]);
    assert_eq!(last_told(&again), (300, 200, vec![]));

    shown(&mut desk, &mut again, (300, 200));

    assert_eq!(desk.areas(), [LIES]);
}

#[test]
fn a_window_that_filled_the_screen_is_told_so_before_it_draws() {
    let folder = Folder::new("maximized");
    let id = left_behind(&folder, |desk, window| {
        desk.shell.put(window, Placement::Maximized);
    });

    let mut desk = desk_keeping_at(&folder);

    let mut again = started(&mut desk, Reason::Launch, Some(&id));

    assert_eq!(last_told(&again), (1000, 800, vec![State::Maximized]));

    let window = shown(&mut desk, &mut again, (1000, 800));

    desk.shell.put(window, Placement::Floating);

    assert_eq!(
        desk.shell.desktop.window(window).unwrap().floating.origin,
        LIES.origin
    );
}

#[test]
fn a_program_launched_anew_opens_on_the_desktop_that_is_shown() {
    let folder = Folder::new("launched");
    let id = left_behind(&folder, |desk, window| {
        desk.shell.send_to_the_desk(window, Some(1));
        desk.shell.minimize(window);
    });

    let mut desk = desk_keeping_at(&folder);

    let mut again = started(&mut desk, Reason::Launch, Some(&id));

    let window = shown(&mut desk, &mut again, (300, 200));

    assert_eq!(desk.shell.desktop.desk_of(window), Some(0));
    assert_eq!(desk.areas(), [LIES]);
}

#[test]
fn a_session_that_is_restored_has_its_desktop_and_what_was_put_away_too() {
    for reason in [Reason::SessionRestore, Reason::Recover] {
        let folder = Folder::new(&format!("{reason:?}"));
        let id = left_behind(&folder, |desk, window| {
            desk.shell.send_to_the_desk(window, Some(1));
            desk.shell.minimize(window);
        });

        let mut desk = desk_keeping_at(&folder);

        let mut again = started(&mut desk, reason, Some(&id));

        let window = shown(&mut desk, &mut again, (300, 200));
        let known = desk.shell.desktop.window(window).unwrap();

        assert_eq!(known.floating, LIES);
        assert!(known.is_minimized);
        assert_eq!(desk.shell.desktop.desk_of(window), Some(1));
    }
}

#[test]
fn a_window_that_stood_off_every_screen_is_put_on_one() {
    let folder = Folder::new("off");
    let id = left_behind(&folder, |desk, window| {
        desk.shell
            .desktop
            .lies_at(window, Rect::new(5000, 5000, 300, 200));
    });

    let mut desk = desk_keeping_at(&folder);

    let mut again = started(&mut desk, Reason::Launch, Some(&id));

    shown(&mut desk, &mut again, (300, 200));

    assert_eq!(desk.areas(), [Rect::new(350, 300, 300, 200)]);
}

#[test]
fn a_window_that_hung_over_the_edge_opens_whole_and_is_left_alone_after_a_crash() {
    let hung = Rect::new(900, -50, 300, 200);

    for (reason, lies) in [
        (Reason::Launch, Rect::new(700, 0, 300, 200)),
        (Reason::Recover, hung),
    ] {
        let folder = Folder::new(&format!("over-{reason:?}"));
        let id = left_behind(&folder, |desk, window| {
            desk.shell.desktop.lies_at(window, hung);
        });

        let mut desk = desk_keeping_at(&folder);

        let mut again = started(&mut desk, reason, Some(&id));

        shown(&mut desk, &mut again, (300, 200));

        assert_eq!(desk.areas(), [lies]);
    }
}

#[test]
fn where_a_window_was_is_kept_as_it_closes_and_written_once_windows_rest() {
    let folder = Folder::new("closes");
    let mut desk = desk_keeping_at(&folder);

    let mut first = started(&mut desk, Reason::Launch, None);

    let window = shown(&mut desk, &mut first, (300, 200));
    let id = named_by(&first);

    desk.shell.was_stale(Duration::ZERO);

    assert_eq!(
        desk.shell.has_to_look_at(),
        Some(Duration::from_millis(500))
    );

    desk.shell.time_is(Duration::from_millis(500));
    desk.shell.desktop.lies_at(window, LIES);
    first.window.destroy();
    first.pane.toplevel.destroy();
    desk.talk(&mut first.program);
    drop(desk);

    let mut desk = desk_keeping_at(&folder);

    let mut again = started(&mut desk, Reason::Launch, Some(&id));

    shown(&mut desk, &mut again, (300, 200));

    assert_eq!(desk.areas(), [LIES]);
}

#[test]
fn a_session_nobody_knows_is_a_new_one_under_another_name() {
    let folder = Folder::new("unknown");
    let mut desk = desk_keeping_at(&folder);

    for wanted in ["0".repeat(32), "../../window-sessions".to_owned()] {
        let again = started(&mut desk, Reason::Launch, Some(&wanted));
        let id = named_by(&again);

        assert_eq!(again.program.heard.sessions, [Told::Created(id.clone())]);
        assert_ne!(id, wanted);
        assert_eq!(id.len(), 32);
    }
}

#[test]
fn a_program_that_asks_for_a_session_another_holds_takes_its_place() {
    let folder = Folder::new("replaced");
    let mut desk = desk_keeping_at(&folder);

    let mut first = started(&mut desk, Reason::Launch, None);

    let id = named_by(&first);

    shown(&mut desk, &mut first, (300, 200));
    first.program.heard.sessions.clear();

    let second = started(&mut desk, Reason::Launch, Some(&id));

    desk.talk(&mut first.program);

    assert_eq!(first.program.heard.sessions, [Told::Replaced]);
    assert_eq!(
        second.program.heard.sessions,
        [Told::Restored, Told::Window]
    );

    first.session.remove_toplevel(MAIN.to_owned());
    first.session.remove();
    desk.talk(&mut first.program);

    let third = started(&mut desk, Reason::Launch, Some(&id));

    assert_eq!(third.program.heard.sessions, [Told::Restored, Told::Window]);
}

#[test]
fn what_is_removed_is_forgotten_and_what_is_renamed_is_not() {
    let folder = Folder::new("removed");
    let id = left_behind(&folder, |_, _| {});

    let mut desk = desk_keeping_at(&folder);

    let mut again = started(&mut desk, Reason::Launch, Some(&id));

    shown(&mut desk, &mut again, (300, 200));
    again.window.rename("other".to_owned());
    again.window.rename("o".repeat(300));
    desk.talk(&mut again.program);

    drop(desk);

    let written = fs::read_to_string(folder.file()).unwrap();

    assert!(written.contains("\nwindow\t6f74686572\t"), "{written}");
    assert!(!written.contains("\nwindow\t6d61696e\t"), "{written}");

    let mut desk = desk_keeping_at(&folder);

    let mut third = started(&mut desk, Reason::Launch, Some(&id));

    third.session.remove_toplevel("other".to_owned());
    third.session.destroy();
    desk.talk(&mut third.program);

    let nothing = started(&mut desk, Reason::Launch, Some(&id));

    assert!(matches!(
        nothing.program.heard.sessions[..],
        [Told::Created(_)]
    ));
}

#[test]
fn a_session_that_is_removed_is_not_restored_again() {
    let folder = Folder::new("forgotten");
    let id = left_behind(&folder, |_, _| {});

    let mut desk = desk_keeping_at(&folder);

    let mut again = started(&mut desk, Reason::Launch, Some(&id));

    again.session.remove();
    desk.talk(&mut again.program);

    let after = started(&mut desk, Reason::Launch, Some(&id));

    assert!(matches!(
        after.program.heard.sessions[..],
        [Told::Created(_)]
    ));
}

#[test]
fn a_program_that_breaks_the_rules_of_sessions_is_cut_off() {
    type Breaks = fn(&mut Desk, &Started);

    let folder = Folder::new("rules");
    let cases: [(Breaks, &str, u32); 4] = [
        (
            |_, started| {
                let other = started.program.uncommitted();

                started.session.add_toplevel(
                    &other.toplevel,
                    MAIN.to_owned(),
                    &started.program.handle,
                    (),
                );
            },
            "xdg_session_v1",
            1,
        ),
        (
            |_, started| {
                started.session.restore_toplevel(
                    &started.pane.toplevel,
                    "late".to_owned(),
                    &started.program.handle,
                    (),
                );
            },
            "xdg_session_v1",
            2,
        ),
        (
            |_, started| {
                started.session.add_toplevel(
                    &started.pane.toplevel,
                    "twice".to_owned(),
                    &started.program.handle,
                    (),
                );
            },
            "xdg_session_v1",
            4,
        ),
        (
            |_, started| {
                let id = named_by(started);

                started.program.session_asked_for(Reason::Launch, Some(&id));
            },
            "xdg_session_manager_v1",
            1,
        ),
    ];

    for (breaks, interface, code) in cases {
        let mut desk = desk_keeping_at(&folder);

        let mut broken = started(&mut desk, Reason::Launch, None);

        breaks(&mut desk, &broken);

        assert!(!desk.is_heard_by(&mut broken.program));
        assert_eq!(broken.program.fault(), Some((interface.to_owned(), code)));
    }
}

#[test]
fn a_program_that_floated_before_is_arranged_when_it_is_launched_and_floats_when_it_is_restored() {
    for (reason, placement) in [
        (Reason::Launch, Placement::Arranged),
        (Reason::SessionRestore, Placement::Floating),
    ] {
        let folder = Folder::new(&format!("arranged-{reason:?}"));
        let id = left_behind(&folder, |_, _| {});
        let mut desk = desk_keeping_at(&folder);

        desk.shell.arranges_windows(true);

        let mut again = started(&mut desk, reason, Some(&id));

        let (width, height, _) = last_told(&again);

        let window = shown(&mut desk, &mut again, (width, height));

        assert_eq!(
            desk.shell.desktop.window(window).unwrap().placement,
            placement
        );
        assert_eq!(
            desk.areas(),
            [if placement == Placement::Arranged {
                Rect::new(0, 0, 1000, 800)
            } else {
                LIES
            }]
        );
    }
}

#[test]
fn a_window_that_was_arranged_floats_where_nothing_is_arranged_any_more() {
    let folder = Folder::new("no-longer-arranged");
    let id = left_behind(&folder, |desk, _| desk.shell.arranges_windows(true));

    let mut desk = desk_keeping_at(&folder);

    let mut again = started(&mut desk, Reason::Launch, Some(&id));

    let window = shown(&mut desk, &mut again, (300, 200));

    assert_eq!(
        desk.shell.desktop.window(window).unwrap().placement,
        Placement::Floating
    );
}

#[test]
fn windows_that_a_program_finds_again_lie_on_top_of_one_another_as_before() {
    let names = ["first", "second", "third"];

    for reason in [Reason::Launch, Reason::SessionRestore, Reason::Recover] {
        let folder = Folder::new(&format!("order-{reason:?}"));
        let titles = |desk: &Desk| -> Vec<String> {
            desk.shell
                .desktop
                .lowest_first()
                .map(|window| desk.shell.toplevels[&window.id].title.clone())
                .collect()
        };
        let opened = |desk: &mut Desk, program: &mut Program, session: &XdgSessionV1| {
            names.map(|name| {
                let pane = program.uncommitted();
                let named =
                    session.restore_toplevel(&pane.toplevel, name.to_owned(), &program.handle, ());

                pane.toplevel.set_title(name.to_owned());
                pane.surface.commit();
                desk.talk(program);
                program.show(&pane, 300, 200);
                desk.talk(program);
                (pane, named)
            })
        };

        let mut desk = desk_keeping_at(&folder);

        let mut program = desk.enter();

        let session = program.session_asked_for(Reason::Launch, None);
        let _panes = opened(&mut desk, &mut program, &session);

        assert_eq!(titles(&desk), names);

        let lowest = desk.shell.desktop.lowest_first().next().unwrap().id;

        desk.shell.bring(lowest);
        desk.shell.keep_the_sessions_now();

        let Some(Told::Created(id)) = program.heard.sessions.first() else {
            panic!("no session was made");
        };
        let id = id.clone();

        drop(desk);

        let mut desk = desk_keeping_at(&folder);

        let mut program = desk.enter();

        let session = program.session_asked_for(reason, Some(&id));
        let _panes = opened(&mut desk, &mut program, &session);

        assert_eq!(titles(&desk), ["second", "third", "first"]);

        let focused = desk.shell.desktop.focused().unwrap().id;

        assert_eq!(desk.shell.toplevels[&focused].title, "first");
    }
}

#[test]
fn a_window_that_is_opened_long_after_the_others_comes_to_the_front() {
    let folder = Folder::new("later");
    let id = left_behind(&folder, |_, _| {});

    let mut desk = desk_keeping_at(&folder);

    let mut other = started(&mut desk, Reason::Launch, None);

    shown(&mut desk, &mut other, (300, 200));

    let mut again = started(&mut desk, Reason::Launch, Some(&id));

    let window = shown(&mut desk, &mut again, (300, 200));

    assert_eq!(desk.shell.desktop.focused().unwrap().id, window);
}
