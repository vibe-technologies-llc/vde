use std::{
    collections::{BTreeMap, HashMap},
    fs::File,
    future::poll_fn,
    io::{Read, Write},
    os::{fd::AsFd, unix::net::UnixStream},
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use futures_core::Stream;
use parking_lot::Mutex;
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    fs::{MemfdFlags, memfd_create},
};
use vde_config::InputCapture as Kept;
use vde_core::Rect;
use vde_protocol::server::{
    vde_elsewhere_v1::{self, VdeElsewhereV1},
    vde_shell_v1::{self, VdeShellV1},
};
use vde_wayland::Elsewhere;
use wayland_server::{
    Client, DataInit, Dispatch, Display, DisplayHandle, GlobalDispatch, New,
    backend::{ClientData, ClientId, DisconnectReason},
};
use zbus::{
    Connection, Guid, Message, MessageStream, ObjectPath, OwnedObjectPath, OwnedVariant, Variant,
    block_on, connection::Builder, export::serde::Serialize, message::Type, wire::DynamicType,
};

use super::{Granted, INTERFACE, InputCapture, Sending, lies_outside, opened, remembered};
use crate::{
    eis,
    files::Results,
    service::PLACE,
    sharing::{Session, Sessions},
};

const SESSION: &str = "/org/freedesktop/portal/desktop/session/1/one";
const REQUEST: &str = "/org/freedesktop/portal/desktop/request/1/one";
const PATIENCE: Duration = Duration::from_secs(10);

#[derive(Clone, Debug, PartialEq)]
enum Asked {
    Got(u32),
    Barrier(u32, [i32; 4]),
    BarriersAreSet(u32),
    Enable,
    Disable,
    Release(u32, Option<(f64, f64)>),
    Gone,
}

#[derive(Clone, Copy)]
enum Emits {
    Activated,
    Motion,
    Key(u32, bool),
    Frame,
    Screens,
}

#[derive(Default)]
struct Watched {
    asked: Mutex<Vec<Asked>>,
    emits: Mutex<Vec<Emits>>,
    told: Mutex<Vec<(String, HashMap<String, OwnedVariant>)>>,
    is_over: AtomicBool,
}

struct Compositor {
    watched: Arc<Watched>,
    takers: Vec<VdeElsewhereV1>,
}

struct Guest(Arc<Watched>);

struct Stand {
    watched: Arc<Watched>,
    sessions: Arc<Sessions>,
    client: Connection,
    server: Connection,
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
        let vde_shell_v1::Request::GetElsewhere { id, devices } = request else {
            return;
        };

        let raw = data.init(id, ());

        tells_of_the_screens(&raw, 1);
        compositor.takers.push(raw);
        compositor.watched.asked.lock().push(Asked::Got(devices));
    }
}

impl Dispatch<VdeElsewhereV1, ()> for Compositor {
    fn request(
        compositor: &mut Self,
        _: &Client,
        _: &VdeElsewhereV1,
        request: vde_elsewhere_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        use vde_elsewhere_v1::Request;

        let asked = match request {
            Request::Barrier {
                barrier,
                x1,
                y1,
                x2,
                y2,
            } => Asked::Barrier(barrier, [x1, y1, x2, y2]),
            Request::BarriersAreSet { zone_set } => Asked::BarriersAreSet(zone_set),
            Request::Enable => Asked::Enable,
            Request::Disable => Asked::Disable,
            Request::Release {
                activation,
                has_place,
                x,
                y,
            } => Asked::Release(activation, (has_place != 0).then_some((x, y))),
            _ => return,
        };

        compositor.watched.asked.lock().push(asked);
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
                .serve_at(PLACE, InputCapture(served));

            block_on(builder.build()).unwrap()
        });
        let client = block_on(Builder::unix_stream(ours).p2p().build()).unwrap();

        Self {
            watched: Arc::default(),
            sessions,
            client,
            server: server.join().unwrap(),
        }
    }

    fn capturing(is_kept: bool) -> Self {
        let stand = Self::new();
        let (ours, theirs) = UnixStream::pair().unwrap();

        composes(theirs, Arc::clone(&stand.watched));
        hears_the_bus(&stand.client, Arc::clone(&stand.watched));

        let mut elsewhere = Elsewhere::over(ours, 3).unwrap();

        let news = elsewhere.hears().unwrap();
        let path = OwnedObjectPath::try_from(SESSION).unwrap();
        let session = Session {
            sending: Some(Sending {
                program: "org.example.Sender".to_owned(),
                is_started: true,
                ..Sending::default()
            }),
            ..opened()
        };

        block_on(
            stand
                .sessions
                .opens(stand.server.object_server(), path, session),
        );

        let granted = Granted {
            elsewhere,
            news,
            capabilities: 3,
            is_kept,
            clipboard: None,
        };

        stand
            .sessions
            .takes_the_input_up(SESSION.to_owned(), stand.server.clone(), granted)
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

    fn answered(
        &self,
        method: &str,
        said: &(impl Serialize + DynamicType),
    ) -> (u32, HashMap<String, OwnedVariant>) {
        self.call(method, said)
            .unwrap()
            .body()
            .deserialize()
            .unwrap()
    }

    fn asked(&self) -> Vec<Asked> {
        self.watched.asked.lock().clone()
    }

    fn signals(&self) -> Vec<String> {
        self.watched
            .told
            .lock()
            .iter()
            .map(|(signal, _)| signal.clone())
            .collect()
    }

    fn emits(&self, emits: &[Emits]) {
        self.watched.emits.lock().extend_from_slice(emits);
    }

    fn waits_until(&self, is_so: impl Fn(&Self) -> bool) {
        let since = Instant::now();

        while !is_so(self) {
            assert!(
                since.elapsed() < PATIENCE,
                "{:?} {:?}",
                self.asked(),
                self.signals()
            );

            thread::sleep(Duration::from_millis(1));
        }
    }

    fn is_open(&self) -> bool {
        self.sessions.0.lock().contains_key(SESSION)
    }

    fn connects(&self) -> (UnixStream, eis::tests::Client) {
        let told: zbus::OwnedFd = self
            .call("ConnectToEIS", &(session(), "app", nothing_more()))
            .unwrap()
            .body()
            .deserialize()
            .unwrap();
        let mut stream = UnixStream::from(std::os::fd::OwnedFd::from(told));
        let mut client = eis::tests::Client::default();

        stream.set_read_timeout(Some(PATIENCE)).unwrap();
        stream.write_all(&eis::tests::handshake(1)).unwrap();
        hears_until(&mut stream, &mut client, |client| {
            !client.told("ei_seat", 3).is_empty()
        });

        let bind = eis::tests::Message::default()
            .long(0b1_1101)
            .to(client.object("ei_seat"), 1);

        stream.write_all(&bind).unwrap();
        hears_until(&mut stream, &mut client, |client| {
            client.told("ei_device", 7).len() == 2
        });
        (stream, client)
    }
}

impl Drop for Stand {
    fn drop(&mut self) {
        self.watched.is_over.store(true, Ordering::Relaxed);
    }
}

fn hears_until(
    stream: &mut UnixStream,
    client: &mut eis::tests::Client,
    is_enough: impl Fn(&eis::tests::Client) -> bool,
) {
    let mut bytes = [0; 4096];

    while !is_enough(client) {
        let length = stream.read(&mut bytes).unwrap();

        assert_ne!(length, 0);

        client.takes(&bytes[..length], None);
    }
}

fn tells_of_the_screens(raw: &VdeElsewhereV1, zone_set: u32) {
    const LAYOUT: &[u8] = b"a layout\0";

    let mut layout = File::from(memfd_create("keymap", MemfdFlags::CLOEXEC).unwrap());

    layout.write_all(LAYOUT).unwrap();
    raw.screen(0, 0, 1000, 800);
    raw.screen(1000, 0, 1000, 800);
    raw.keymap(layout.as_fd(), LAYOUT.len() as u32);
    raw.done(zone_set);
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
            takers: Vec::new(),
        };

        handle.create_global::<Compositor, VdeShellV1, _>(1, ());
        handle
            .insert_client(theirs, Arc::new(Guest(Arc::clone(&watched))))
            .unwrap();

        while !watched.is_over.load(Ordering::Relaxed) {
            let backend = display.backend();
            let mut polled = [PollFd::from_borrowed_fd(backend.poll_fd(), PollFlags::IN)];

            let _ = poll(&mut polled, Some(&A_MOMENT));

            display.dispatch_clients(&mut compositor).unwrap();

            for emits in watched.emits.lock().drain(..) {
                for taker in &compositor.takers {
                    match emits {
                        Emits::Activated => taker.activated(1, 5, 2000.0, 40.0),
                        Emits::Motion => taker.motion(3.0, 4.0),
                        Emits::Key(code, is_pressed) => taker.key(code, is_pressed.into()),
                        Emits::Frame => taker.frame(0, 9),
                        Emits::Screens => tells_of_the_screens(taker, 2),
                    }
                }
            }

            display.flush_clients().unwrap();
        }
    });
}

fn hears_the_bus(client: &Connection, watched: Arc<Watched>) {
    let mut heard = MessageStream::from(client);

    thread::spawn(move || {
        while let Some(Ok(message)) =
            block_on(poll_fn(|context| Pin::new(&mut heard).poll_next(context)))
        {
            let header = message.header();

            if message.message_type() != Type::Signal
                || header
                    .interface()
                    .is_none_or(|interface| interface != INTERFACE)
            {
                continue;
            }

            let (_, options): (OwnedObjectPath, HashMap<String, OwnedVariant>) =
                message.body().deserialize().unwrap();
            let signal = header.member().unwrap().to_string();

            watched.told.lock().push((signal, options));
        }
    });
}

fn session() -> ObjectPath<'static> {
    ObjectPath::try_from(SESSION).unwrap()
}

fn request() -> ObjectPath<'static> {
    ObjectPath::try_from(REQUEST).unwrap()
}

fn nothing_more() -> HashMap<&'static str, Variant<'static>> {
    HashMap::new()
}

fn barrier(number: u32, place: (i32, i32, i32, i32)) -> HashMap<&'static str, Variant<'static>> {
    HashMap::from([
        ("barrier_id", Variant::from(number)),
        ("position", Variant::from(place)),
    ])
}

fn failed_of(stand: &Stand, zone_set: u32) -> Vec<u32> {
    let barriers = vec![
        barrier(1, (0, 0, 0, 799)),
        barrier(2, (2000, 0, 2000, 799)),
        barrier(3, (1000, 0, 1000, 799)),
        barrier(4, (500, 800, 1500, 800)),
        barrier(5, (1000, 800, 1999, 800)),
        barrier(6, (0, 0, 10, 10)),
        barrier(0, (0, 0, 999, 0)),
    ];
    let said = (
        request(),
        session(),
        "app",
        nothing_more(),
        barriers,
        zone_set,
    );

    let (response, mut results) = stand.answered("SetPointerBarriers", &said);

    assert_eq!(response, 0);

    Vec::<u32>::try_from(results.remove("failed_barriers").unwrap()).unwrap()
}

#[test]
fn the_screens_are_told_as_zones_and_only_barriers_along_their_outer_sides_are_kept() {
    let stand = Stand::capturing(false);

    let (response, mut results) =
        stand.answered("GetZones", &(request(), session(), "app", nothing_more()));
    let zones: Vec<(u32, u32, i32, i32)> = results.remove("zones").unwrap().try_into().unwrap();

    assert_eq!(response, 0);
    assert_eq!(zones, [(1000, 800, 0, 0), (1000, 800, 1000, 0)]);
    assert_eq!(
        u32::try_from(results.remove("zone_set").unwrap()).unwrap(),
        1
    );

    assert_eq!(failed_of(&stand, 1), [3, 4, 6, 0]);

    stand.waits_until(|stand| stand.asked().contains(&Asked::BarriersAreSet(1)));

    assert_eq!(
        stand.asked()[1..],
        [
            Asked::Barrier(1, [0, 0, 0, 799]),
            Asked::Barrier(2, [2000, 0, 2000, 799]),
            Asked::Barrier(5, [1000, 800, 1999, 800]),
            Asked::BarriersAreSet(1),
        ]
    );
    assert_eq!(failed_of(&stand, 7), [1, 2, 3, 4, 5, 6, 0]);
}

#[test]
fn a_side_between_two_screens_or_past_the_end_of_one_is_no_outer_side() {
    let apart = [Rect::new(0, 0, 100, 100), Rect::new(100, 50, 100, 100)];

    assert!(lies_outside(&apart, [100, 0, 100, 49]));
    assert!(!lies_outside(&apart, [100, 0, 100, 60]));
    assert!(lies_outside(&apart, [100, 100, 100, 149]));
    assert!(!lies_outside(&apart, [100, 100, 100, 150]));
    assert!(lies_outside(&apart, [0, 100, 99, 100]));
    assert!(!lies_outside(&apart, [50, 0, 50, 99]));
}

#[test]
fn what_is_taken_is_told_over_ei_and_the_bus_and_a_release_lets_go_of_it() {
    let stand = Stand::capturing(false);
    let (mut stream, mut client) = stand.connects();

    assert!(
        stand
            .call("ConnectToEIS", &(session(), "app", nothing_more()))
            .is_err()
    );

    let (response, _) = stand.answered("Enable", &(session(), "app", nothing_more()));

    assert_eq!(response, 0);

    stand.waits_until(|stand| stand.asked().contains(&Asked::Enable));
    stand.emits(&[
        Emits::Activated,
        Emits::Key(30, true),
        Emits::Motion,
        Emits::Frame,
    ]);
    hears_until(&mut stream, &mut client, |client| {
        client.told("ei_device", 11).len() == 2
    });

    assert_eq!(client.told("ei_device", 9)[0].number(4), 1);
    assert_eq!(client.told("ei_pointer", 1).len(), 1);
    assert_eq!(client.told("ei_keyboard", 2)[0].number(0), 30);

    stand.waits_until(|stand| stand.signals() == ["Activated"]);

    let told = stand.watched.told.lock()[0].1["cursor_position"]
        .try_clone()
        .unwrap();

    assert_eq!(<(f64, f64)>::try_from(told).unwrap(), (2000.0, 40.0));

    let place = HashMap::from([
        ("activation_id", Variant::from(1_u32)),
        ("cursor_position", Variant::from((10.0_f64, 20.0_f64))),
    ]);
    let (response, _) = stand.answered("Release", &(session(), "app", place));

    assert_eq!(response, 0);

    hears_until(&mut stream, &mut client, |client| {
        client.told("ei_device", 10).len() == 2
    });

    assert_eq!(client.told("ei_keyboard", 2)[1].number(4), 0);

    stand.waits_until(|stand| {
        stand
            .asked()
            .contains(&Asked::Release(1, Some((10.0, 20.0))))
    });
}

#[test]
fn nothing_is_enabled_before_the_program_can_be_told_what_is_taken() {
    let stand = Stand::capturing(false);
    let enable = || {
        stand
            .answered("Enable", &(session(), "app", nothing_more()))
            .0
    };

    assert_eq!(enable(), 2);

    let _connected = stand.connects();

    assert_eq!(enable(), 0);

    stand.waits_until(|stand| stand.asked().contains(&Asked::Enable));

    assert_eq!(
        stand
            .asked()
            .iter()
            .filter(|asked| **asked == Asked::Enable)
            .count(),
        1
    );
}

#[test]
fn barriers_past_what_the_desktop_keeps_are_said_to_have_failed() {
    let stand = Stand::capturing(false);
    let barriers: Vec<_> = (1..=66)
        .map(|number| barrier(number, (0, 0, 0, 799)))
        .collect();
    let said = (request(), session(), "app", nothing_more(), barriers, 1_u32);

    let (_, mut results) = stand.answered("SetPointerBarriers", &said);

    assert_eq!(
        Vec::<u32>::try_from(results.remove("failed_barriers").unwrap()).unwrap(),
        [65, 66]
    );
}

#[test]
fn screens_that_change_are_told_of_over_the_bus() {
    let stand = Stand::capturing(false);

    stand.emits(&[Emits::Screens]);
    stand.waits_until(|stand| stand.signals() == ["ZonesChanged"]);

    assert_eq!(
        u32::try_from(
            stand.watched.told.lock()[0].1["zone_set"]
                .try_clone()
                .unwrap()
        )
        .unwrap(),
        1
    );
}

#[test]
fn a_program_that_hangs_up_gives_everything_back_at_once() {
    let stand = Stand::capturing(false);
    let (stream, _client) = stand.connects();

    drop(stream);
    stand.waits_until(|stand| stand.asked().last() == Some(&Asked::Gone));
    stand.waits_until(|stand| !stand.is_open());
}

#[test]
fn a_program_that_does_not_read_what_it_is_told_is_cut_off() {
    let stand = Stand::capturing(false);
    let (_stream, _client) = stand.connects();

    stand.emits(&[Emits::Activated]);

    let flood = [Emits::Motion, Emits::Frame].repeat(1000);

    stand.waits_until(|stand| {
        stand.emits(&flood);
        stand.asked().last() == Some(&Asked::Gone)
    });
    stand.waits_until(|stand| !stand.is_open());
}

#[test]
fn a_session_that_is_closed_lets_the_desktop_go() {
    let stand = Stand::capturing(false);

    block_on(stand.client.call_method(
        None::<&str>,
        SESSION,
        Some("org.freedesktop.impl.portal.Session"),
        "Close",
        &(),
    ))
    .unwrap();

    stand.waits_until(|stand| stand.asked().last() == Some(&Asked::Gone));

    assert!(!stand.is_open());
    assert!(
        stand
            .call("ConnectToEIS", &(session(), "app", nothing_more()))
            .is_err()
    );
}

#[test]
fn a_program_the_person_takes_it_back_from_loses_it_at_once() {
    let kept = |may: Option<bool>| Kept {
        programs: may
            .map(|may| BTreeMap::from([("org.example.Sender".to_owned(), may)]))
            .unwrap_or_default(),
        ..Kept::default()
    };

    for (is_kept, may, stays) in [
        (true, Some(true), true),
        (true, None, false),
        (true, Some(false), false),
        (false, None, true),
        (false, Some(false), false),
    ] {
        let stand = Stand::capturing(is_kept);

        stand
            .sessions
            .settled_who_may_take_the_input(&kept(may), &stand.server);

        assert_eq!(stand.is_open(), stays, "{is_kept} {may:?}");

        if !stays {
            stand.waits_until(|stand| stand.signals() == ["Disabled"]);
        }
    }
}

#[test]
fn a_program_is_told_how_to_come_back_only_when_the_person_lets_it() {
    let results = || Results::from([("capabilities", Variant::from(3_u32))]);

    assert!(remembered(results(), true, 2).contains_key("restore_data"));
    assert!(!remembered(results(), true, 0).contains_key("restore_data"));
    assert!(!remembered(results(), false, 2).contains_key("restore_data"));
}
