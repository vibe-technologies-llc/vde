use std::{
    collections::HashMap,
    env, fs,
    future::poll_fn,
    io::{BufRead, BufReader},
    path::PathBuf,
    pin::Pin,
    process::{self, Child, Command, Stdio},
    sync::mpsc::{Receiver, channel},
    thread,
    time::{Duration, Instant},
};

use futures_core::Stream;
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use vde_aloud::{Act, Asked, Node, Role, State};
use vde_input::Input;
use wayland_protocols::xdg::decoration::zv1::client::{
    zxdg_decoration_manager_v1::ZxdgDecorationManagerV1,
    zxdg_toplevel_decoration_v1::{Mode, ZxdgToplevelDecorationV1},
};
use zbus::{
    Connection, Message, MessageStream, OwnedObjectPath, OwnedVariant, Variant, block_on,
    connection::Builder, message::Type,
};

use super::{Desk, Pane, Program, frames::with_bars, locking::lock_with};
use crate::{shell::Voiced, speaking::Speaking};

const RIGHT_ARROW: u16 = 106;
const PATIENCE: Duration = Duration::from_secs(20);
const ROOT: &str = "/org/a11y/atspi/accessible/root";
const ACCESSIBLE: &str = "org.a11y.atspi.Accessible";
const ACTION: &str = "org.a11y.atspi.Action";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";

struct Framed {
    program: Program,
    pane: Pane,
    decoration: ZxdgToplevelDecorationV1,
}

struct Daemon {
    folder: PathBuf,
    address: String,
    child: Child,
}

fn framed(desk: &mut Desk, title: &str) -> Framed {
    let mut program = desk.enter();

    program.seat();

    let pane = program.pane();
    let decoration = program
        .global::<ZxdgDecorationManagerV1>()
        .get_toplevel_decoration(&pane.toplevel, &program.handle, ());

    pane.toplevel.set_title(title.to_owned());
    desk.talk(&mut program);
    program.show(&pane, 400, 300);
    desk.talk(&mut program);

    Framed {
        program,
        pane,
        decoration,
    }
}

fn two_framed() -> (Desk, [Framed; 2]) {
    let (mut desk, _) = with_bars();

    let windows = ["First", "Second"].map(|title| framed(&mut desk, title));

    (desk, windows)
}

fn bars(desk: &Desk) -> Vec<(Voiced, Node)> {
    desk.shell
        .voiced()
        .into_iter()
        .filter(|(of, _)| matches!(of, Voiced::Bar(_)))
        .collect()
}

fn the_one(desk: &Desk, wanted: Voiced) -> Option<Node> {
    desk.shell
        .voiced()
        .into_iter()
        .find_map(|(of, node)| (of == wanted).then_some(node))
}

fn named<'a>(node: &'a Node, name: &str) -> &'a Node {
    node.found(&|node| node.name == name)
        .unwrap_or_else(|| panic!("nothing is called {name} in {node:?}"))
}

fn names(node: &Node) -> Vec<&str> {
    node.children
        .iter()
        .map(|child| child.name.as_str())
        .collect()
}

fn items(node: &Node) -> Vec<(&str, bool)> {
    node.children[0]
        .children
        .iter()
        .map(|item| (item.name.as_str(), item.states.has(State::Focused)))
        .collect()
}

fn pressed(node: &Node) -> Asked {
    Asked {
        node: node.id,
        act: Act::Press,
    }
}

#[test]
fn a_bar_the_compositor_draws_is_told_with_its_buttons_for_as_long_as_it_is_there() {
    let (mut desk, [mut first, _second]) = two_framed();

    let told = bars(&desk);

    assert_eq!(told.len(), 2);

    let (_, bar) = told.iter().find(|(_, bar)| bar.name == "First").unwrap();

    assert_eq!(bar.role, Role::Window);
    assert_eq!(bar.description, "Title bar");
    assert!(!bar.states.has(State::Active));
    assert_eq!(names(bar), ["Minimize", "Maximize", "Close"]);
    assert!(
        bar.children
            .iter()
            .all(|button| button.role == Role::Button && button.acts.press)
    );
    assert!(named(bar, "Close").bounds.x > named(bar, "Maximize").bounds.x);
    assert!(named(bar, "Close").bounds.width > 0);

    first.decoration.set_mode(Mode::ClientSide);
    desk.talk(&mut first.program);
    first.program.accept(&first.pane);
    first.pane.surface.commit();
    desk.talk(&mut first.program);

    let left: Vec<String> = bars(&desk).into_iter().map(|(_, bar)| bar.name).collect();

    assert_eq!(left, ["Second"]);
}

#[test]
fn a_button_of_a_bar_pressed_by_a_screen_reader_does_what_a_click_does() {
    let (mut desk, _windows) = two_framed();

    let (of, bar) = bars(&desk)
        .into_iter()
        .find(|(_, bar)| bar.name == "First")
        .unwrap();

    desk.shell
        .does_what_was_asked(of, &pressed(named(&bar, "Maximize")));
    desk.shell.time_is(Duration::from_secs(5));

    let turned = the_one(&desk, of).unwrap();

    assert!(turned.found(&|node| node.name == "Restore").is_some());

    desk.shell
        .does_what_was_asked(of, &pressed(named(&turned, "Minimize")));

    assert_eq!(the_one(&desk, of), None);
}

#[test]
fn the_windows_switched_between_are_told_with_the_chosen_one_and_only_meanwhile() {
    let (mut desk, _windows) = two_framed();

    assert_eq!(the_one(&desk, Voiced::Switcher), None);

    desk.shell.switch_windows(false);

    let switcher = the_one(&desk, Voiced::Switcher).unwrap();

    assert_eq!(switcher.name, "Switch windows");
    assert!(switcher.states.has(State::Active));
    assert_eq!(items(&switcher), [("Second", false), ("First", true)]);

    desk.shell.switch_windows(false);

    let switcher = the_one(&desk, Voiced::Switcher).unwrap();

    assert_eq!(items(&switcher), [("Second", true), ("First", false)]);

    desk.shell
        .does_what_was_asked(Voiced::Switcher, &pressed(named(&switcher, "First")));

    assert_eq!(the_one(&desk, Voiced::Switcher), None);
    assert_eq!(desk.focused(), "First");
}

#[test]
fn all_windows_seen_from_above_are_told_and_one_is_chosen_taken_or_closed() {
    let (mut desk, _windows) = two_framed();

    desk.shell.show_all_windows_or_not();
    desk.shell.time_is(Duration::from_secs(5));

    let overview = the_one(&desk, Voiced::Overview).unwrap();

    assert_eq!(overview.name, "All windows");
    assert_eq!(
        items(&overview)
            .iter()
            .filter(|(_, chosen)| *chosen)
            .count(),
        0
    );

    desk.hear(Input::Key {
        code: RIGHT_ARROW,
        is_pressed: true,
    });

    let overview = the_one(&desk, Voiced::Overview).unwrap();
    let chosen: Vec<&str> = items(&overview)
        .into_iter()
        .filter_map(|(name, is_chosen)| is_chosen.then_some(name))
        .collect();

    assert_eq!(chosen.len(), 1);
    assert_eq!(names(named(&overview, chosen[0])), ["Close"]);

    let other = if chosen[0] == "First" {
        "Second"
    } else {
        "First"
    };

    desk.shell
        .does_what_was_asked(Voiced::Overview, &pressed(named(&overview, other)));

    assert_eq!(the_one(&desk, Voiced::Overview), None);
    assert_eq!(desk.focused(), other);
}

#[test]
fn nothing_the_compositor_draws_is_told_while_the_session_is_locked() {
    let (mut desk, _windows) = two_framed();

    let (of, bar) = bars(&desk).remove(0);

    let mut locker = desk.enter();

    locker.seat();

    let _lock = lock_with(&mut locker, &mut desk);

    assert_eq!(desk.shell.voiced(), []);

    desk.shell
        .does_what_was_asked(of, &pressed(named(&bar, "Minimize")));

    let Voiced::Bar(window) = of else {
        panic!("no bar was told");
    };

    assert!(!desk.shell.desktop.window(window).unwrap().is_minimized);
}

impl Daemon {
    fn started() -> Self {
        let folder = env::temp_dir().join(format!("vde-voiced-{}", process::id()));

        fs::create_dir_all(&folder).unwrap();

        let rules = folder.join("bus.conf");

        fs::write(
            &rules,
            format!(
                "<busconfig><type>session</type><listen>unix:path={}/bus</listen>\
                 <auth>EXTERNAL</auth><policy context=\"default\"><allow own=\"*\"/>\
                 <allow send_destination=\"*\"/><allow receive_sender=\"*\"/></policy></busconfig>",
                folder.display()
            ),
        )
        .unwrap();

        let mut child = Command::new("dbus-daemon")
            .arg("--nofork")
            .arg("--print-address")
            .arg(format!("--config-file={}", rules.display()))
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut address = String::new();

        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut address)
            .unwrap();

        Self {
            folder,
            address: address.trim().to_owned(),
            child,
        }
    }

    fn joined(&self) -> Connection {
        block_on(Builder::address(self.address.as_str()).build()).unwrap()
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = fs::remove_dir_all(&self.folder);
    }
}

fn stands_in_for_the_accessibility_bus(daemon: &Daemon) -> Receiver<String> {
    let connection = daemon.joined();
    let address = daemon.address.clone();
    let (ready, is_ready) = channel();
    let (embedded, program) = channel();

    thread::spawn(move || {
        block_on(async move {
            let mut calls = MessageStream::from(&connection);

            connection.request_name("org.a11y.Bus").await.unwrap();
            connection
                .request_name("org.a11y.atspi.Registry")
                .await
                .unwrap();
            ready.send(()).unwrap();

            while let Some(Ok(call)) =
                poll_fn(|context| Pin::new(&mut calls).poll_next(context)).await
            {
                let header = call.header();

                if header.message_type() != Type::MethodCall {
                    continue;
                }

                match header.member().map(|member| member.as_str()) {
                    Some("GetAddress") => connection.reply(&header, &address).await.unwrap(),

                    Some("GetAll") => {
                        let status = HashMap::from([("IsEnabled", Variant::from(true))]);

                        connection.reply(&header, &status).await.unwrap();
                    }

                    Some("Embed") => {
                        let ((name, _),): ((String, OwnedObjectPath),) =
                            call.body().deserialize().unwrap();
                        let desktop = (
                            "org.a11y.atspi.Registry",
                            OwnedObjectPath::try_from(ROOT).unwrap(),
                        );

                        connection.reply(&header, &(desktop,)).await.unwrap();
                        embedded.send(name).unwrap();
                    }

                    _ => {}
                }
            }
        });
    });

    is_ready.recv().unwrap();
    program
}

fn called<B>(
    reader: &Connection,
    program: &str,
    path: &str,
    (interface, member): (&str, &str),
    body: &B,
) -> Option<Message>
where
    B: zbus::export::serde::Serialize + zbus::DynamicType,
{
    block_on(reader.call_method(Some(program), path, Some(interface), member, body)).ok()
}

fn children(reader: &Connection, program: &str, path: &str) -> Vec<String> {
    called(reader, program, path, (ACCESSIBLE, "GetChildren"), &())
        .and_then(|reply| {
            reply
                .body()
                .deserialize::<Vec<(String, OwnedObjectPath)>>()
                .ok()
        })
        .unwrap_or_default()
        .into_iter()
        .map(|(_, path)| path.to_string())
        .collect()
}

fn name_of(reader: &Connection, program: &str, path: &str) -> String {
    called(
        reader,
        program,
        path,
        (PROPERTIES, "Get"),
        &(ACCESSIBLE, "Name"),
    )
    .and_then(|reply| reply.body().deserialize::<OwnedVariant>().ok())
    .and_then(|name| String::try_from(name).ok())
    .unwrap_or_default()
}

fn once<T>(mut found: impl FnMut() -> Option<T>) -> T {
    let began = Instant::now();

    loop {
        if let Some(found) = found() {
            return found;
        }

        assert!(began.elapsed() < PATIENCE);

        thread::sleep(Duration::from_millis(5));
    }
}

fn is_rung(speaking: &Speaking) -> bool {
    let mut polled = [PollFd::from_borrowed_fd(speaking.bell(), PollFlags::IN)];
    let at_once = Timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };

    poll(&mut polled, Some(&at_once)).is_ok_and(|ready| ready > 0)
}

#[test]
fn a_screen_reader_reads_the_bars_over_its_bus_and_presses_a_button_of_one() {
    let (mut desk, _windows) = two_framed();

    let daemon = Daemon::started();
    let program = stands_in_for_the_accessibility_bus(&daemon);
    let reader = daemon.joined();

    let mut speaking = Speaking::on_the_bus_at(daemon.address.clone()).unwrap();

    speaking.tells(&mut desk.shell);

    let program = program.recv_timeout(PATIENCE).unwrap();

    let windows = once(|| {
        speaking.tells(&mut desk.shell);

        let windows = children(&reader, &program, ROOT);

        (windows.len() == 2).then_some(windows)
    });
    let first = windows
        .iter()
        .find(|window| name_of(&reader, &program, window) == "First")
        .unwrap();
    let minimize = children(&reader, &program, first)
        .into_iter()
        .find(|button| name_of(&reader, &program, button) == "Minimize")
        .unwrap();

    speaking.is_woken();

    called(&reader, &program, &minimize, (ACTION, "DoAction"), &0_i32).unwrap();

    once(|| is_rung(&speaking).then_some(()));
    speaking.is_woken();
    speaking.tells(&mut desk.shell);

    assert_eq!(bars(&desk).len(), 1);

    once(|| (children(&reader, &program, ROOT).len() == 1).then_some(()));
}
