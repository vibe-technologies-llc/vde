use std::{
    collections::HashMap,
    fs::File,
    future::poll_fn,
    io::{Read, Write},
    mem,
    os::{
        fd::{AsFd, OwnedFd},
        unix::net::UnixStream,
    },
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
    pipe::{PipeFlags, pipe_with},
};
use vde_wayland::SharedClipboard;
use wayland_protocols::ext::data_control::v1::server::{
    ext_data_control_device_v1::{self, ExtDataControlDeviceV1},
    ext_data_control_manager_v1::{self, ExtDataControlManagerV1},
    ext_data_control_offer_v1::{self, ExtDataControlOfferV1},
    ext_data_control_source_v1::{self, ExtDataControlSourceV1},
};
use wayland_server::{
    Client, DataInit, Dispatch, Display, DisplayHandle, GlobalDispatch, New, Resource,
    backend::{ClientData, ClientId, DisconnectReason},
    protocol::wl_seat::{self, WlSeat},
};
use zbus::{
    Connection, Guid, Message, MessageStream, ObjectPath, OwnedObjectPath, OwnedVariant, Variant,
    block_on, connection::Builder, export::serde::Serialize, message::Type, wire::DynamicType,
};

use super::{Clipboard, INTERFACE};
use crate::{
    sending::Sending,
    service::PLACE,
    sharing::{Session, Sessions},
    strangers,
};

const SESSION: &str = "/org/freedesktop/portal/desktop/session/1/one";
const PATIENCE: Duration = Duration::from_secs(10);
const TEXT: &str = "text/plain;charset=utf-8";
const SECRET: &str = "x-kde-passwordManagerHint";
const COPIED_HERE: &[u8] = b"copied here";

#[derive(Clone, Debug, PartialEq)]
enum Told {
    Holds { kinds: Vec<String>, is_ours: bool },
    Wanted { kind: String, serial: u32 },
}

enum Does {
    Copies(Vec<&'static str>),
    Wants(&'static str, OwnedFd),
}

#[derive(Default)]
struct Watched {
    does: Mutex<Vec<Does>>,
    offered_from_afar: Mutex<Vec<String>>,
    told: Mutex<Vec<Told>>,
    is_reached: AtomicBool,
    is_left: AtomicBool,
    is_over: AtomicBool,
}

struct Compositor {
    watched: Arc<Watched>,
    device: Option<ExtDataControlDeviceV1>,
    kinds: HashMap<wayland_server::backend::ObjectId, Vec<String>>,
    from_afar: Option<ExtDataControlSourceV1>,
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
        self.0.is_left.store(true, Ordering::Relaxed);
    }
}

impl Compositor {
    fn offers(&self, display: &DisplayHandle, kinds: &[String]) {
        let Some(device) = &self.device else {
            return;
        };
        let client = device.client().unwrap();
        let offer = client
            .create_resource::<ExtDataControlOfferV1, (), Self>(display, 1, ())
            .unwrap();

        device.data_offer(&offer);

        for kind in kinds {
            offer.offer(kind.clone());
        }

        device.selection(Some(&offer));
    }

    fn does(&mut self, display: &DisplayHandle, does: Does) {
        match does {
            Does::Copies(kinds) => {
                let kinds: Vec<String> = kinds.into_iter().map(str::to_owned).collect();

                if let Some(before) = self.from_afar.take() {
                    before.cancelled();
                }

                self.offers(display, &kinds);
            }

            Does::Wants(kind, into) => {
                let source = self.from_afar.as_ref().unwrap();

                source.send(kind.to_owned(), into.as_fd());
            }
        }
    }
}

impl GlobalDispatch<WlSeat, ()> for Compositor {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        raw: New<WlSeat>,
        (): &(),
        data: &mut DataInit<'_, Self>,
    ) {
        data.init(raw, ());
    }
}

impl Dispatch<WlSeat, ()> for Compositor {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &WlSeat,
        _: wl_seat::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}

impl GlobalDispatch<ExtDataControlManagerV1, ()> for Compositor {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        raw: New<ExtDataControlManagerV1>,
        (): &(),
        data: &mut DataInit<'_, Self>,
    ) {
        data.init(raw, ());
    }
}

impl Dispatch<ExtDataControlManagerV1, ()> for Compositor {
    fn request(
        compositor: &mut Self,
        _: &Client,
        _: &ExtDataControlManagerV1,
        request: ext_data_control_manager_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        match request {
            ext_data_control_manager_v1::Request::CreateDataSource { id } => {
                let source = data.init(id, ());

                compositor.kinds.insert(source.id(), Vec::new());
            }

            ext_data_control_manager_v1::Request::GetDataDevice { id, .. } => {
                let device = data.init(id, ());

                device.selection(None);
                compositor.device = Some(device);
                compositor.watched.is_reached.store(true, Ordering::Relaxed);
            }

            _ => {}
        }
    }
}

impl Dispatch<ExtDataControlDeviceV1, ()> for Compositor {
    fn request(
        compositor: &mut Self,
        _: &Client,
        device: &ExtDataControlDeviceV1,
        request: ext_data_control_device_v1::Request,
        (): &(),
        display: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let ext_data_control_device_v1::Request::SetSelection { source } = request else {
            return;
        };

        if let Some(before) = mem::replace(&mut compositor.from_afar, source) {
            before.cancelled();
        }

        let kinds = compositor
            .from_afar
            .as_ref()
            .and_then(|source| compositor.kinds.get(&source.id()))
            .cloned();

        match &kinds {
            Some(kinds) => compositor.offers(display, kinds),
            None => device.selection(None),
        }

        *compositor.watched.offered_from_afar.lock() = kinds.unwrap_or_default();
    }
}

impl Dispatch<ExtDataControlSourceV1, ()> for Compositor {
    fn request(
        compositor: &mut Self,
        _: &Client,
        source: &ExtDataControlSourceV1,
        request: ext_data_control_source_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if let ext_data_control_source_v1::Request::Offer { mime_type } = request
            && let Some(kinds) = compositor.kinds.get_mut(&source.id())
        {
            kinds.push(mime_type);
        }
    }
}

impl Dispatch<ExtDataControlOfferV1, ()> for Compositor {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ExtDataControlOfferV1,
        request: ext_data_control_offer_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if let ext_data_control_offer_v1::Request::Receive { mime_type, fd } = request
            && mime_type == TEXT
        {
            File::from(fd).write_all(COPIED_HERE).unwrap();
        }
    }
}

impl Stand {
    fn of(is_started: bool) -> Self {
        let sessions = Arc::<Sessions>::default();
        let (ours, theirs) = UnixStream::pair().unwrap();
        let served = Arc::clone(&sessions);

        let server = thread::spawn(move || {
            let builder = Builder::unix_stream(theirs)
                .server(Guid::generate())
                .p2p()
                .serve_at(PLACE, Clipboard(served));

            block_on(builder.build()).unwrap()
        });
        let client = block_on(Builder::unix_stream(ours).p2p().build()).unwrap();

        let stand = Self {
            watched: Arc::default(),
            sessions,
            client,
            server: server.join().unwrap(),
        };

        let path = OwnedObjectPath::try_from(SESSION).unwrap();
        let session = Session {
            sending: Some(if is_started {
                Sending::started()
            } else {
                Sending::default()
            }),
            ..Session::default()
        };

        block_on(
            stand
                .sessions
                .opens(stand.server.object_server(), path, session),
        );
        stand
    }

    fn carrying() -> Self {
        let stand = Self::of(true);
        let (ours, theirs) = UnixStream::pair().unwrap();

        composes(theirs, Arc::clone(&stand.watched));
        hears_the_bus(&stand.client, Arc::clone(&stand.watched));

        let carried = stand.sessions.carries_the_clipboard(
            SESSION,
            SharedClipboard::over(ours).unwrap(),
            &stand.server,
        );

        assert!(carried.is_some());

        stand
            .sessions
            .0
            .lock()
            .get_mut(SESSION)
            .unwrap()
            .clipboard
            .carries(carried);
        stand.waits_until(|stand| stand.watched.is_reached.load(Ordering::Relaxed));
        stand
    }

    fn call(&self, method: &str, said: &(impl Serialize + DynamicType)) -> zbus::Result<Message> {
        block_on(
            self.client
                .call_method(None::<&str>, PLACE, Some(INTERFACE), method, said),
        )
    }

    fn reads(&self, kind: &str) -> zbus::Result<Vec<u8>> {
        let told: zbus::OwnedFd = self
            .call("SelectionRead", &(session(), kind))?
            .body()
            .deserialize()?;
        let mut bytes = Vec::new();

        File::from(OwnedFd::from(told))
            .read_to_end(&mut bytes)
            .unwrap();
        Ok(bytes)
    }

    fn holds_from_afar(&self, kinds: &[&str]) -> zbus::Result<Message> {
        let options = HashMap::from([("mime_types", Variant::from(kinds.to_vec()))]);

        self.call("SetSelection", &(session(), options))
    }

    fn writes(&self, serial: u32) -> zbus::Result<File> {
        let told: zbus::OwnedFd = self
            .call("SelectionWrite", &(session(), serial))?
            .body()
            .deserialize()?;

        Ok(File::from(OwnedFd::from(told)))
    }

    fn does(&self, does: Does) {
        self.watched.does.lock().push(does);
    }

    fn told(&self) -> Vec<Told> {
        self.watched.told.lock().clone()
    }

    fn is_wanted(&self) -> Option<u32> {
        self.told().into_iter().rev().find_map(|told| match told {
            Told::Wanted { serial, .. } => Some(serial),
            Told::Holds { .. } => None,
        })
    }

    fn waits_until(&self, is_so: impl Fn(&Self) -> bool) {
        let since = Instant::now();

        while !is_so(self) {
            assert!(since.elapsed() < PATIENCE, "{:?}", self.told());

            thread::sleep(Duration::from_millis(1));
        }
    }

    fn hears(&self, told: &Told) {
        self.waits_until(|stand| stand.told().last() == Some(told));
    }
}

impl Drop for Stand {
    fn drop(&mut self) {
        self.watched.is_over.store(true, Ordering::Relaxed);
    }
}

fn session() -> ObjectPath<'static> {
    ObjectPath::try_from(SESSION).unwrap()
}

fn holds(kinds: &[&str], is_ours: bool) -> Told {
    Told::Holds {
        kinds: kinds.iter().map(|kind| (*kind).to_owned()).collect(),
        is_ours,
    }
}

fn a_pipe() -> (File, OwnedFd) {
    let (reads, writes) = pipe_with(PipeFlags::CLOEXEC).unwrap();

    (File::from(reads), writes)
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
            device: None,
            kinds: HashMap::new(),
            from_afar: None,
        };

        handle.create_global::<Compositor, WlSeat, _>(1, ());
        handle.create_global::<Compositor, ExtDataControlManagerV1, _>(1, ());
        handle
            .insert_client(theirs, Arc::new(Guest(Arc::clone(&watched))))
            .unwrap();

        while !watched.is_over.load(Ordering::Relaxed) {
            let backend = display.backend();
            let mut polled = [PollFd::from_borrowed_fd(backend.poll_fd(), PollFlags::IN)];

            let _ = poll(&mut polled, Some(&A_MOMENT));

            display.dispatch_clients(&mut compositor).unwrap();

            if compositor.device.is_some() {
                let asked = mem::take(&mut *watched.does.lock());

                for does in asked {
                    compositor.does(&handle, does);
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

            if message.message_type() != Type::Signal {
                continue;
            }

            let told = match header.member().unwrap().as_str() {
                "SelectionOwnerChanged" => {
                    let (_, mut options): (OwnedObjectPath, HashMap<String, OwnedVariant>) =
                        message.body().deserialize().unwrap();
                    let mut said = |name| Variant::from(options.remove(name).unwrap());

                    Told::Holds {
                        kinds: said("mime_types").downcast().unwrap(),
                        is_ours: said("session_is_owner").downcast().unwrap(),
                    }
                }

                "SelectionTransfer" => {
                    let (_, kind, serial): (OwnedObjectPath, String, u32) =
                        message.body().deserialize().unwrap();

                    Told::Wanted { kind, serial }
                }

                _ => continue,
            };

            watched.told.lock().push(told);
        }
    });
}

#[test]
fn what_is_copied_here_is_told_of_and_read_from_afar() {
    let stand = Stand::carrying();

    stand.hears(&holds(&[], false));
    stand.does(Does::Copies(vec![TEXT, "text/html", "TARGETS"]));
    stand.hears(&holds(&[TEXT, "text/html"], false));

    assert_eq!(stand.reads(TEXT).unwrap(), COPIED_HERE);
    assert_eq!(stand.reads("text/html").unwrap(), b"");
    assert!(stand.reads("image/png").is_err());
    assert!(stand.reads("TARGETS").is_err());
}

#[test]
fn what_a_password_manager_marked_looks_like_nothing_and_cannot_be_read() {
    let stand = Stand::carrying();

    stand.does(Does::Copies(vec![TEXT]));
    stand.hears(&holds(&[TEXT], false));
    stand.does(Does::Copies(vec![TEXT, SECRET]));
    stand.hears(&holds(&[], false));

    assert!(stand.reads(TEXT).is_err());
    assert!(stand.reads(SECRET).is_err());

    stand.holds_from_afar(&["image/png"]).unwrap();
    stand.hears(&holds(&["image/png"], true));
    stand.does(Does::Copies(vec![SECRET, TEXT]));
    stand.hears(&holds(&[], false));

    assert!(stand.reads(TEXT).is_err());
    assert!(!stand.told().iter().any(|told| matches!(
        told,
        Told::Holds { kinds, .. } if kinds.iter().any(|kind| kind == SECRET)
    )));
}

#[test]
fn what_is_copied_afar_is_handed_over_once_it_is_pasted_here() {
    let stand = Stand::carrying();
    let (mut pasted, into) = a_pipe();

    stand.holds_from_afar(&[TEXT]).unwrap();
    stand.hears(&holds(&[TEXT], true));

    assert_eq!(*stand.watched.offered_from_afar.lock(), [TEXT]);

    stand.does(Does::Wants(TEXT, into));
    stand.waits_until(|stand| stand.is_wanted().is_some());

    let serial = stand.is_wanted().unwrap();
    let long = b"copied afar".repeat(20_000);
    let mut writes = stand.writes(serial).unwrap();
    let written = long.clone();

    let writer = thread::spawn(move || writes.write_all(&written).unwrap());
    let mut bytes = Vec::new();

    pasted.read_to_end(&mut bytes).unwrap();
    writer.join().unwrap();

    assert!(bytes == long);
    assert!(stand.writes(serial).is_err());

    stand
        .call("SelectionWriteDone", &(session(), serial, true))
        .unwrap();
}

#[test]
fn who_pastes_waits_no_longer_once_nothing_comes_from_afar() {
    let stand = Stand::carrying();
    let (mut pasted, into) = a_pipe();

    stand.holds_from_afar(&[TEXT]).unwrap();
    stand.hears(&holds(&[TEXT], true));
    stand.does(Does::Wants(TEXT, into));
    stand.waits_until(|stand| stand.is_wanted().is_some());
    stand
        .call(
            "SelectionWriteDone",
            &(session(), stand.is_wanted().unwrap(), false),
        )
        .unwrap();

    let mut bytes = Vec::new();

    assert_eq!(pasted.read_to_end(&mut bytes).unwrap(), 0);
}

#[test]
fn nothing_of_the_clipboard_outlives_the_session() {
    let stand = Stand::carrying();
    let (mut pasted, into) = a_pipe();
    let (mut pasted_later, into_later) = a_pipe();

    stand.holds_from_afar(&[TEXT]).unwrap();
    stand.hears(&holds(&[TEXT], true));
    stand.does(Does::Wants(TEXT, into));
    stand.waits_until(|stand| stand.is_wanted().is_some());

    let _still_open = stand.writes(stand.is_wanted().unwrap()).unwrap();

    stand.does(Does::Wants(TEXT, into_later));
    stand.waits_until(|stand| stand.is_wanted() == Some(2));
    stand.sessions.closes(SESSION, &stand.server);

    let mut bytes = Vec::new();

    assert_eq!(pasted.read_to_end(&mut bytes).unwrap(), 0);
    assert_eq!(pasted_later.read_to_end(&mut bytes).unwrap(), 0);

    stand.waits_until(|stand| stand.watched.is_left.load(Ordering::Relaxed));

    assert!(stand.reads(TEXT).is_err());
    assert!(stand.holds_from_afar(&[TEXT]).is_err());
}

#[test]
fn a_session_that_was_given_no_clipboard_has_none() {
    let stand = Stand::of(true);

    assert!(stand.holds_from_afar(&[TEXT]).is_err());
    assert!(stand.reads(TEXT).is_err());
    assert!(stand.writes(1).is_err());
    assert!(
        stand
            .call("SelectionWriteDone", &(session(), 1_u32, true))
            .is_err()
    );
}

#[test]
fn the_clipboard_is_asked_for_before_a_session_begins_and_never_after() {
    for (is_started, may_ask) in [(false, true), (true, false)] {
        let stand = Stand::of(is_started);
        let options = HashMap::<&str, Variant<'_>>::new();

        assert!(!stand.sessions.wants_the_clipboard(SESSION));
        assert_eq!(
            stand
                .call("RequestClipboard", &(session(), options))
                .is_ok(),
            may_ask
        );
        assert_eq!(stand.sessions.wants_the_clipboard(SESSION), may_ask);
    }
}

#[test]
fn nobody_but_the_portal_reaches_the_clipboard() {
    let stand = Stand::carrying();

    stand.does(Does::Copies(vec![TEXT]));
    stand.hears(&holds(&[TEXT], false));

    let asked = strangers::asked_by(
        &stand.client,
        ":1.66",
        (PLACE, INTERFACE, "SelectionRead"),
        &(session(), TEXT),
    );

    assert_eq!(asked.message_type(), Type::Error);
}
