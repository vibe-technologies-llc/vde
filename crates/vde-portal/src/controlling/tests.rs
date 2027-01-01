use std::{
    collections::{BTreeMap, HashMap},
    fs::File,
    io::{Read, Write},
    os::{fd::AsFd, unix::net::UnixStream},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    fs::{MemfdFlags, memfd_create},
};
use vde_config::RemoteControl;
use vde_protocol::server::{
    vde_remote_v1::{self, VdeRemoteV1},
    vde_shell_v1::{self, VdeShellV1},
};
use vde_wayland::{RemoteInput, ScreenHere};
use vde_work::{Shared, Sharing};
use wayland_server::{
    Client, DataInit, Dispatch, Display, DisplayHandle, GlobalDispatch, New,
    backend::{ClientData, ClientId, DisconnectReason},
};
use zbus::{
    Connection, Guid, Message, ObjectPath, OwnedObjectPath, OwnedVariant, Variant, block_on,
    connection::Builder, export::serde::Serialize, message::Type, wire::DynamicType,
};

use super::{Aim, Asking, DEVICES, Granted, RemoteDesktop, Remoting};
use crate::{
    eis,
    remote::{Desk, Meant},
    service::PLACE,
    sharing::{SCREENS, ScreenCast, Session, Sessions, Wanted},
    strangers,
};

const INTERFACE: &str = "org.freedesktop.impl.portal.RemoteDesktop";
const SESSION: &str = "/org/freedesktop/portal/desktop/session/1/one";
const ONTO_THE_SECOND: u32 = 7;
const ONTO_A_WINDOW: u32 = 9;
const PATIENCE: Duration = Duration::from_secs(10);

#[derive(Clone, Debug, PartialEq)]
enum Asked {
    Got(u32),
    Input(RemoteInput),
    Gone,
}

#[derive(Default)]
struct Watched {
    asked: Mutex<Vec<Asked>>,
    is_stalled: AtomicBool,
    is_resting: AtomicBool,
    ends: AtomicBool,
    is_over: AtomicBool,
}

struct Compositor {
    watched: Arc<Watched>,
    remotes: Vec<VdeRemoteV1>,
}

struct Guest(Arc<Watched>);

struct Stand {
    watched: Arc<Watched>,
    sessions: Arc<Sessions>,
    client: Connection,
    _server: Connection,
}

impl ClientData for Guest {
    fn initialized(&self, _: ClientId) {}

    fn disconnected(&self, _: ClientId, _: DisconnectReason) {
        self.0.asked.lock().push(Asked::Gone);
    }
}

impl GlobalDispatch<VdeShellV1, ()> for Compositor {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        raw: New<VdeShellV1>,
        (): &(),
        data: &mut DataInit<'_, Self>,
    ) {
        data.init(raw, ());
    }
}

impl Dispatch<VdeShellV1, ()> for Compositor {
    fn request(
        compositor: &mut Self,
        _: &Client,
        _: &VdeShellV1,
        request: vde_shell_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        const LAYOUT: &[u8] = b"a layout\0";

        let vde_shell_v1::Request::GetRemote { id, devices } = request else {
            return;
        };

        let remote = data.init(id, ());
        let mut layout = File::from(memfd_create("keymap", MemfdFlags::CLOEXEC).unwrap());

        layout.write_all(LAYOUT).unwrap();
        remote.screen("DP-1".to_owned(), 0, 0, 1000, 800, 1.0);
        remote.screen("DP-2".to_owned(), 1000, 0, 1000, 800, 1.0);
        remote.keymap(layout.as_fd(), LAYOUT.len() as u32);
        remote.done();
        compositor.remotes.push(remote);
        compositor.watched.asked.lock().push(Asked::Got(devices));
    }
}

impl Dispatch<VdeRemoteV1, ()> for Compositor {
    fn request(
        compositor: &mut Self,
        _: &Client,
        _: &VdeRemoteV1,
        request: vde_remote_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        use vde_remote_v1::Request;

        let input = match request {
            Request::MoveBy { dx, dy } => RemoteInput::MoveBy { dx, dy },
            Request::Point { x, y } => RemoteInput::Point { x, y },

            Request::PointAtWindow {
                identifier,
                x,
                y,
                width,
                height,
            } => RemoteInput::PointAtWindow {
                window: identifier,
                x,
                y,
                of: (width, height),
            },

            Request::Button { button, is_pressed } => RemoteInput::Button {
                code: button,
                is_pressed: is_pressed != 0,
            },

            Request::Scroll { dx, dy } => RemoteInput::Scroll { dx, dy },
            Request::Notches { x, y } => RemoteInput::Notches { x, y },
            Request::ScrollEnds => RemoteInput::ScrollEnds,

            Request::Touch {
                finger,
                is_new,
                x,
                y,
            } => RemoteInput::Touch {
                finger,
                is_new: is_new != 0,
                x,
                y,
            },

            Request::TouchWindow {
                finger,
                is_new,
                identifier,
                x,
                y,
                width,
                height,
            } => RemoteInput::TouchAtWindow {
                finger,
                is_new: is_new != 0,
                window: identifier,
                x,
                y,
                of: (width, height),
            },

            Request::Lift { finger } => RemoteInput::Lift { finger },
            Request::TouchesTold => RemoteInput::TouchesTold,

            Request::Key { code, is_pressed } => RemoteInput::Key {
                code,
                is_pressed: is_pressed != 0,
            },

            Request::Symbol { keysym, is_pressed } => RemoteInput::Symbol {
                keysym,
                is_pressed: is_pressed != 0,
            },

            Request::LetGo => RemoteInput::LetGo,
            _ => return,
        };

        compositor.watched.asked.lock().push(Asked::Input(input));
    }
}

impl Stand {
    fn new() -> Self {
        let sessions = Arc::<Sessions>::default();
        let (ours, theirs) = UnixStream::pair().unwrap();
        let served = Arc::clone(&sessions);

        let server = thread::spawn(move || {
            let builder = Builder::unix_stream(theirs)
                .server(Guid::generate())
                .p2p()
                .serve_at(PLACE, ScreenCast(Arc::clone(&served)))
                .serve_at(PLACE, RemoteDesktop(served));

            block_on(builder.build()).unwrap()
        });
        let client = block_on(Builder::unix_stream(ours).p2p().build()).unwrap();

        Self {
            watched: Arc::default(),
            sessions,
            client,
            _server: server.join().unwrap(),
        }
    }

    fn controlled(devices: u32) -> Self {
        Self::controlled_for(devices, None)
    }

    fn controlled_for(devices: u32, kept_for: Option<&str>) -> Self {
        let stand = Self::new();
        let (ours, theirs) = UnixStream::pair().unwrap();

        composes(theirs, Arc::clone(&stand.watched));

        let mut remote = vde_wayland::Remote::over(ours, devices).unwrap();

        let desk = Desk::heard(remote.hears().unwrap()).unwrap();
        let session = Session {
            remoting: Some(Remoting::default()),
            ..Session::default()
        };
        let path = OwnedObjectPath::try_from(SESSION).unwrap();

        block_on(
            stand
                .sessions
                .opens(stand._server.object_server(), path, session),
        );

        let aims = HashMap::from([
            (ONTO_THE_SECOND, Aim::Screen("DP-2".to_owned())),
            (
                ONTO_A_WINDOW,
                Aim::Window {
                    identifier: "vde-1-4".to_owned(),
                    size: (640, 480),
                },
            ),
        ]);
        let granted = Granted {
            running: Vec::new(),
            remote: Some((remote, desk)),
            devices,
            aims,
            kept_for: kept_for.map(str::to_owned),
            clipboard: None,
            results: HashMap::new(),
        };

        stand
            .sessions
            .takes_up(SESSION.to_owned(), stand._server.clone(), granted)
            .unwrap()
            .unwrap();
        stand
    }

    fn call(&self, method: &str, said: &(impl Serialize + DynamicType)) -> zbus::Result<Message> {
        block_on(
            self.client
                .call_method(None::<&str>, PLACE, Some(INTERFACE), method, said),
        )
    }

    fn asked(&self) -> Vec<Asked> {
        self.watched.asked.lock().clone()
    }

    fn inputs(&self) -> Vec<RemoteInput> {
        self.asked()
            .into_iter()
            .filter_map(|asked| match asked {
                Asked::Input(input) => Some(input),
                _ => None,
            })
            .collect()
    }

    fn waits_until(&self, is_so: impl Fn(&Self) -> bool) {
        let since = Instant::now();

        while !is_so(self) {
            assert!(since.elapsed() < PATIENCE, "{:?}", self.asked());

            thread::sleep(Duration::from_millis(1));
        }
    }

    fn is_open(&self) -> bool {
        self.sessions.0.lock().contains_key(SESSION)
    }
}

impl Drop for Stand {
    fn drop(&mut self) {
        self.watched.is_over.store(true, Ordering::Relaxed);
    }
}

fn composes(theirs: UnixStream, watched: Arc<Watched>) {
    thread::spawn(move || {
        const A_MOMENT: Timespec = Timespec {
            tv_sec: 0,
            tv_nsec: 1_000_000,
        };

        let mut display = Display::<Compositor>::new().unwrap();

        let mut handle = display.handle();
        let mut compositor = Compositor {
            watched: Arc::clone(&watched),
            remotes: Vec::new(),
        };

        handle.create_global::<Compositor, VdeShellV1, _>(1, ());
        handle
            .insert_client(theirs, Arc::new(Guest(Arc::clone(&watched))))
            .unwrap();

        while !watched.is_over.load(Ordering::Relaxed) {
            if watched.is_stalled.load(Ordering::Relaxed) {
                watched.is_resting.store(true, Ordering::Relaxed);
                thread::sleep(Duration::from_millis(1));
                continue;
            }

            let backend = display.backend();
            let mut polled = [PollFd::from_borrowed_fd(backend.poll_fd(), PollFlags::IN)];

            let _ = poll(&mut polled, Some(&A_MOMENT));

            display.dispatch_clients(&mut compositor).unwrap();

            if watched.ends.swap(false, Ordering::Relaxed) {
                for remote in &compositor.remotes {
                    remote.ended();
                }
            }

            display.flush_clients().unwrap();
        }
    });
}

fn session() -> ObjectPath<'static> {
    ObjectPath::try_from(SESSION).unwrap()
}

fn nothing_more() -> HashMap<&'static str, Variant<'static>> {
    HashMap::new()
}

fn is_pressed(code: u32, is_pressed: bool) -> Asked {
    Asked::Input(RemoteInput::Key { code, is_pressed })
}

#[test]
fn what_the_portal_is_told_reaches_the_desktop_in_the_order_it_was_said() {
    let stand = Stand::controlled(DEVICES);
    let none = nothing_more;

    stand
        .call("NotifyKeyboardKeycode", &(session(), none(), 30_i32, 1_u32))
        .unwrap();
    stand
        .call("NotifyKeyboardKeycode", &(session(), none(), 30_i32, 0_u32))
        .unwrap();
    stand
        .call("NotifyPointerButton", &(session(), none(), 272_i32, 1_u32))
        .unwrap();
    stand
        .call("NotifyPointerButton", &(session(), none(), 272_i32, 0_u32))
        .unwrap();
    stand
        .call("NotifyPointerMotion", &(session(), none(), 4.0, -2.0))
        .unwrap();

    let finished = HashMap::from([("finish", Variant::from(true))]);

    stand
        .call("NotifyPointerAxis", &(session(), finished, 0.0, 5.0))
        .unwrap();
    stand
        .call(
            "NotifyPointerAxisDiscrete",
            &(session(), none(), 0_u32, -2_i32),
        )
        .unwrap();
    stand
        .call(
            "NotifyKeyboardKeysym",
            &(session(), none(), 0x61_i32, 1_u32),
        )
        .unwrap();
    stand
        .call(
            "NotifyPointerMotionAbsolute",
            &(session(), none(), ONTO_THE_SECOND, 10.0, 20.0),
        )
        .unwrap();
    stand
        .call(
            "NotifyPointerMotionAbsolute",
            &(session(), none(), 1234_u32, 1.0, 1.0),
        )
        .unwrap();
    stand
        .call("NotifyPointerButton", &(session(), none(), 273_i32, 1_u32))
        .unwrap();
    stand
        .call(
            "NotifyPointerMotionAbsolute",
            &(session(), none(), ONTO_A_WINDOW, 3.0, 4.0),
        )
        .unwrap();
    stand.waits_until(|stand| stand.inputs().len() == 12);

    let button = |code, is_pressed| RemoteInput::Button { code, is_pressed };

    assert_eq!(stand.asked()[0], Asked::Got(DEVICES));
    assert_eq!(
        stand.inputs(),
        [
            RemoteInput::Key {
                code: 30,
                is_pressed: true
            },
            RemoteInput::Key {
                code: 30,
                is_pressed: false
            },
            button(272, true),
            button(272, false),
            RemoteInput::MoveBy { dx: 4.0, dy: -2.0 },
            RemoteInput::Scroll { dx: 0.0, dy: 5.0 },
            RemoteInput::ScrollEnds,
            RemoteInput::Notches { x: 0, y: -240 },
            RemoteInput::Symbol {
                keysym: 0x61,
                is_pressed: true
            },
            RemoteInput::Point { x: 1010.0, y: 20.0 },
            button(273, true),
            RemoteInput::PointAtWindow {
                window: "vde-1-4".to_owned(),
                x: 3.0,
                y: 4.0,
                of: (640, 480),
            },
        ]
    );
}

#[test]
fn fingers_told_over_the_bus_land_on_the_screen_or_window_of_their_stream() {
    let stand = Stand::controlled(DEVICES);
    let none = nothing_more;

    let touches = |method: &str, stream: u32, slot: u32, x: f64, y: f64| {
        stand
            .call(method, &(session(), none(), stream, slot, x, y))
            .unwrap();
    };

    touches("NotifyTouchDown", ONTO_THE_SECOND, 4, 10.0, 20.0);
    touches("NotifyTouchDown", ONTO_A_WINDOW, 5, 3.0, 4.0);
    touches("NotifyTouchDown", 1234, 6, 1.0, 1.0);
    touches("NotifyTouchMotion", ONTO_THE_SECOND, 4, 11.0, 21.0);
    stand
        .call("NotifyTouchUp", &(session(), none(), 4_u32))
        .unwrap();
    stand.waits_until(|stand| stand.inputs().len() == 8);

    assert_eq!(
        stand.inputs(),
        [
            RemoteInput::Touch {
                finger: 4,
                is_new: true,
                x: 1010.0,
                y: 20.0
            },
            RemoteInput::TouchesTold,
            RemoteInput::TouchAtWindow {
                finger: 5,
                is_new: true,
                window: "vde-1-4".to_owned(),
                x: 3.0,
                y: 4.0,
                of: (640, 480),
            },
            RemoteInput::TouchesTold,
            RemoteInput::Touch {
                finger: 4,
                is_new: false,
                x: 1011.0,
                y: 21.0
            },
            RemoteInput::TouchesTold,
            RemoteInput::Lift { finger: 4 },
            RemoteInput::TouchesTold,
        ]
    );

    let without = Stand::controlled(Sharing::POINTER | Sharing::KEYBOARD);
    let refused = without.call(
        "NotifyTouchDown",
        &(session(), none(), ONTO_THE_SECOND, 4_u32, 1.0, 1.0),
    );

    assert!(refused.is_err());
}

#[test]
fn nothing_is_passed_on_for_what_was_not_granted_or_for_anyone_but_the_portal() {
    let stand = Stand::controlled(Sharing::POINTER);
    let unknown = ObjectPath::try_from("/org/freedesktop/portal/desktop/session/1/two").unwrap();

    let typed = stand.call(
        "NotifyKeyboardKeycode",
        &(session(), nothing_more(), 30_i32, 1_u32),
    );
    let elsewhere = stand.call("NotifyPointerMotion", &(unknown, nothing_more(), 1.0, 1.0));
    let stranger = strangers::asked_by(
        &stand.client,
        ":1.99",
        (PLACE, INTERFACE, "NotifyPointerMotion"),
        &(session(), nothing_more(), 1.0, 1.0),
    );

    assert!(typed.is_err());
    assert!(elsewhere.is_err());
    assert_eq!(stranger.message_type(), Type::Error);

    stand
        .call(
            "NotifyPointerMotion",
            &(session(), nothing_more(), f64::NAN, 1.0),
        )
        .unwrap();
    stand
        .call(
            "NotifyPointerMotion",
            &(session(), nothing_more(), 1.0, 1.0),
        )
        .unwrap();
    stand.waits_until(|stand| !stand.inputs().is_empty());

    assert_eq!(stand.inputs(), [RemoteInput::MoveBy { dx: 1.0, dy: 1.0 }]);
}

#[test]
fn a_program_that_speaks_ei_works_the_pointer_and_dbus_is_no_longer_listened_to() {
    let stand = Stand::controlled(DEVICES);
    let connect = || stand.call("ConnectToEIS", &(session(), "app", nothing_more()));

    let told: zbus::OwnedFd = connect().unwrap().body().deserialize().unwrap();
    let mut stream = UnixStream::from(std::os::fd::OwnedFd::from(told));
    let mut client = eis::tests::Client::default();

    assert!(connect().is_err());
    assert!(
        stand
            .call(
                "NotifyPointerMotion",
                &(session(), nothing_more(), 1.0, 1.0)
            )
            .is_err()
    );

    stream.set_read_timeout(Some(PATIENCE)).unwrap();
    stream.write_all(&eis::tests::handshake(2)).unwrap();

    let hears_until = |stream: &mut UnixStream,
                       client: &mut eis::tests::Client,
                       is_enough: fn(&eis::tests::Client) -> bool| {
        let mut bytes = [0; 4096];

        while !is_enough(client) {
            let length = stream.read(&mut bytes).unwrap();

            assert_ne!(length, 0);

            client.takes(&bytes[..length], None);
        }
    };

    hears_until(&mut stream, &mut client, |client| {
        !client.told("ei_seat", 3).is_empty()
    });

    let bind = eis::tests::Message::default()
        .long(eis::tests::EVERYTHING)
        .to(client.object("ei_seat"), 1);

    stream.write_all(&bind).unwrap();
    hears_until(&mut stream, &mut client, |client| {
        client.told("ei_device", 7).len() == 3
    });

    let device = client.device_of("ei_pointer");
    let sent = [
        eis::tests::Message::default()
            .number(0)
            .number(1)
            .to(device, 1),
        eis::tests::Message::default()
            .part(6.0)
            .part(7.0)
            .to(client.object("ei_pointer"), 1),
        eis::tests::Message::default()
            .number(0)
            .long(0)
            .to(device, 3),
    ]
    .concat();

    stream.write_all(&sent).unwrap();
    stand.waits_until(|stand| stand.inputs().len() == 2);

    assert_eq!(
        stand.inputs(),
        [RemoteInput::LetGo, RemoteInput::MoveBy { dx: 6.0, dy: 7.0 }]
    );

    drop(stream);
    stand.waits_until(|stand| stand.asked().last() == Some(&Asked::Gone));

    assert!(stand.is_open());
}

#[test]
fn the_desktop_is_let_go_of_when_the_session_is_closed() {
    let stand = Stand::controlled(DEVICES);
    let closed = block_on(stand.client.call_method(
        None::<&str>,
        SESSION,
        Some("org.freedesktop.impl.portal.Session"),
        "Close",
        &(),
    ));

    closed.unwrap();
    stand.waits_until(|stand| stand.asked().last() == Some(&Asked::Gone));

    assert!(!stand.is_open());
}

#[test]
fn the_session_ends_when_the_person_ends_control() {
    let stand = Stand::controlled(DEVICES);

    stand.watched.ends.store(true, Ordering::Relaxed);
    stand.waits_until(|stand| !stand.is_open());
    stand.waits_until(|stand| stand.asked().last() == Some(&Asked::Gone));

    assert!(
        stand
            .call(
                "NotifyPointerMotion",
                &(session(), nothing_more(), 1.0, 1.0)
            )
            .is_err()
    );
}

#[test]
fn a_flood_waits_for_the_desktop_in_a_queue_that_has_an_end_and_ends_in_letting_go() {
    let stand = Stand::controlled(DEVICES);

    stand.watched.is_stalled.store(true, Ordering::Relaxed);
    stand.waits_until(|stand| stand.watched.is_resting.load(Ordering::Relaxed));

    for turn in 0..20_000_u32 {
        stand
            .sessions
            .passes(SESSION, Sharing::KEYBOARD, |_| {
                vec![Meant::Input(RemoteInput::Key {
                    code: 30,
                    is_pressed: turn % 2 == 0,
                })]
            })
            .unwrap();
    }

    stand.watched.is_stalled.store(false, Ordering::Relaxed);
    stand.waits_until(|stand| stand.inputs().last() == Some(&RemoteInput::LetGo));

    assert!(
        stand.inputs().len() <= 64 + 256 + 1,
        "{}",
        stand.inputs().len()
    );
    assert_eq!(stand.asked()[1], is_pressed(30, true));
}

#[test]
fn screen_cast_does_not_start_a_session_that_would_also_control() {
    let stand = Stand::controlled(DEVICES);
    let handle = ObjectPath::try_from("/org/freedesktop/portal/desktop/request/1/one").unwrap();

    let started = block_on(stand.client.call_method(
        None::<&str>,
        PLACE,
        Some("org.freedesktop.impl.portal.ScreenCast"),
        "Start",
        &(handle, session(), "app", "", nothing_more()),
    ));
    let (response, _): (u32, HashMap<String, OwnedVariant>) =
        started.unwrap().body().deserialize().unwrap();

    assert_eq!(response, 2);
}

fn asking(devices: u32, restored: Option<(u32, Vec<String>)>) -> Asking {
    Asking {
        devices,
        lasts: 2,
        restored,
    }
}

fn may(program: &str, controls: bool) -> RemoteControl {
    RemoteControl {
        programs: BTreeMap::from([(program.to_owned(), controls)]),
        clipboard: BTreeMap::new(),
    }
}

#[test]
fn control_comes_back_unasked_only_for_the_program_the_person_still_allows_it() {
    let wanted = Wanted {
        kinds: SCREENS,
        ..Wanted::default()
    };
    let here = ScreenHere {
        name: "DP-1".to_owned(),
        ..ScreenHere::default()
    };

    let offered = wanted.offered(vec![here], Vec::new());
    let screen = vec!["screen\nDP-1".to_owned()];
    let asks = asking(DEVICES, Some((DEVICES, screen.clone())));

    let restored = |program: &str, may: &RemoteControl, asks: &Asking| {
        asks.restores(program, may, &wanted, (&offered, false))
            .map(|answer| (answer.chosen, answer.is_controlled))
    };

    assert_eq!(
        restored("app", &may("app", true), &asks),
        Some((vec![0], true))
    );
    assert_eq!(restored("app", &may("app", false), &asks), None);
    assert_eq!(restored("app", &may("other", true), &asks), None);
    assert_eq!(restored("app", &RemoteControl::default(), &asks), None);
    assert_eq!(restored("", &may("", true), &asks), None);

    let more = asking(DEVICES, Some((Sharing::POINTER, screen.clone())));

    assert_eq!(restored("app", &may("app", true), &more), None);

    let gone = asking(DEVICES, Some((DEVICES, vec!["screen\nDP-9".to_owned()])));

    assert_eq!(restored("app", &may("app", true), &gone), None);

    let only_seen = asking(DEVICES, Some((0, screen)));

    assert_eq!(
        restored("app", &may("app", false), &only_seen),
        Some((vec![0], false))
    );
    assert_eq!(restored("app", &may("app", true), &only_seen), None);

    let with_the_clipboard = |said: Option<bool>| {
        let may = RemoteControl {
            clipboard: said
                .map(|said| BTreeMap::from([("app".to_owned(), said)]))
                .unwrap_or_default(),
            ..may("app", true)
        };

        asks.restores("app", &may, &wanted, (&offered, true))
            .map(|answer| answer.has_the_clipboard)
    };

    assert_eq!(with_the_clipboard(None), None);
    assert_eq!(with_the_clipboard(Some(false)), Some(false));
    assert_eq!(with_the_clipboard(Some(true)), Some(true));
}

#[test]
fn what_a_program_may_do_is_kept_only_when_the_person_ticked_it() {
    let answer = |is_remembered, is_controlled| Shared {
        is_remembered,
        is_controlled,
        has_the_clipboard: is_controlled,
        ..Shared::default()
    };
    let kept = |asks: &Asking, program: &str, answer: Shared, mut before: RemoteControl| {
        asks.is_kept(program, false, &answer, &mut before);
        before.programs.get("app").copied()
    };
    let control = asking(DEVICES, None);
    let sight = asking(0, None);
    let nothing = RemoteControl::default;

    assert_eq!(
        kept(&control, "app", answer(true, true), nothing()),
        Some(true)
    );
    assert_eq!(
        kept(&control, "app", answer(true, false), may("app", true)),
        Some(false)
    );
    assert_eq!(
        kept(&control, "app", answer(false, true), may("app", true)),
        None
    );
    assert_eq!(
        kept(&sight, "app", answer(true, false), nothing()),
        Some(false)
    );
    assert_eq!(
        kept(&sight, "app", answer(true, false), may("app", true)),
        Some(true)
    );
    assert_eq!(
        kept(&sight, "app", answer(false, false), may("app", true)),
        Some(true)
    );
    assert_eq!(kept(&control, "", answer(true, true), nothing()), None);

    let said_of_the_clipboard = |answer: Shared, wants: bool| {
        let mut kept = RemoteControl {
            clipboard: BTreeMap::from([("app".to_owned(), true)]),
            ..RemoteControl::default()
        };

        control.is_kept("app", wants, &answer, &mut kept);
        kept.clipboard.get("app").copied()
    };

    assert_eq!(said_of_the_clipboard(answer(true, true), true), Some(true));
    assert_eq!(said_of_the_clipboard(answer(true, true), false), None);
    assert_eq!(said_of_the_clipboard(answer(true, false), true), None);
    assert_eq!(said_of_the_clipboard(answer(false, true), true), None);

    assert!(control.can_be_remembered("app"));
    assert!(!control.can_be_remembered(""));
    assert!(
        !Asking {
            lasts: 1,
            ..control
        }
        .can_be_remembered("app")
    );
}

#[test]
fn what_is_asked_for_is_read_as_the_portal_says_it() {
    let options = |told: Vec<(&str, Variant<'static>)>| {
        told.into_iter()
            .map(|(name, value)| (name.to_owned(), OwnedVariant::try_from(value).unwrap()))
            .collect::<HashMap<_, _>>()
    };
    let kept = (
        "VDE",
        2_u32,
        Variant::new((Sharing::POINTER, vec!["screen\nDP-1".to_owned()])),
    );

    assert_eq!(Asking::of(&options(Vec::new())).devices, DEVICES);

    let asked = Asking::of(&options(vec![
        ("types", Variant::from(10_u32)),
        ("persist_mode", Variant::from(2_u32)),
        ("restore_data", Variant::from(kept)),
    ]));

    assert_eq!(
        asked,
        Asking {
            devices: Sharing::POINTER,
            lasts: 2,
            restored: Some((Sharing::POINTER, vec!["screen\nDP-1".to_owned()])),
        }
    );
}

#[test]
fn a_program_the_person_takes_control_back_from_loses_it_at_once() {
    const PROGRAM: &str = "org.example.Afar";

    let may = |is_let: Option<bool>| RemoteControl {
        programs: is_let
            .map(|is_let| BTreeMap::from([(PROGRAM.to_owned(), is_let)]))
            .unwrap_or_default(),
        ..RemoteControl::default()
    };

    for (kept_for, is_let, stays) in [
        (Some(PROGRAM), Some(true), true),
        (Some(PROGRAM), Some(false), false),
        (Some(PROGRAM), None, false),
        (None, Some(false), true),
        (None, None, true),
    ] {
        let stand = Stand::controlled_for(DEVICES, kept_for);

        stand
            .sessions
            .settled_who_may_control(&may(is_let), &stand._server);

        assert_eq!(stand.is_open(), stays, "{kept_for:?} {is_let:?}");

        if !stays {
            stand.waits_until(|stand| stand.asked().last() == Some(&Asked::Gone));
        }
    }
}
