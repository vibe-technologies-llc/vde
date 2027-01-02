use std::{
    collections::HashMap,
    env, fs,
    future::poll_fn,
    io,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    os::unix::net::UnixStream,
    path::PathBuf,
    pin::Pin,
    process,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
        mpsc::{Receiver, Sender, channel},
    },
    thread,
    time::{Duration, Instant},
};

use futures_core::Stream;
use parking_lot::Mutex;
use vde_core::{Pixels, Size};
use vde_phones_client::{Client, DeviceKey, Gate, Power, Powers};
use vde_tether::{
    Code, Event as TetherEvent, Few, Phone, Power as TetherPower, Powers as TetherPowers,
    PublicKey, Settings as TetherSettings, Store, Text,
    words::{Button, Kind, Notice, NoticeAnswered, NoticeEnded, NoticePress, NoticePutAway, Word},
};
use zbus::{
    Connection, Guid, Message, MessageStream, OwnedVariant, block_on, connection::Builder,
    message::Type,
};
use zeroize::Zeroizing;

use crate::{
    clipboard::ClipboardPort,
    door::DoorServer,
    media::MediaConfig,
    notices::{BusNotices, NoticeSink},
    phone_notices::{MAX_PICTURE_SIDE, MOST_NOTICE_CHANGES_PER_WINDOW, MOST_NOTICES_PER_DEVICE},
    service::{Config, OpenedAction, RunningService, ServiceHandle},
    steer::{
        FOR_NOW_DISCRETE_MAX_AGE, FOR_NOW_MOTION_MAX_AGE, STEER_HANDOFF, STEER_SILENCE,
        default_remote_opener,
    },
};

const PATIENCE: Duration = Duration::from_secs(10);
const SERVICE: &str = "org.freedesktop.Notifications";
const SERVICE_AT: &str = "/org/freedesktop/Notifications";
const DBUS_SERVICE: &str = "org.freedesktop.DBus";
const DBUS_AT: &str = "/org/freedesktop/DBus";

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        static COUNT: AtomicU64 = AtomicU64::new(0);

        let n = COUNT.fetch_add(1, Ordering::Relaxed);
        let folder =
            env::temp_dir().join(format!("vde-phones-notices-{name}-{}-{n}", process::id()));

        let _ = fs::remove_dir_all(&folder);

        fs::create_dir_all(&folder).unwrap();
        Self(folder)
    }

    fn state(&self) -> PathBuf {
        self.0.join("state")
    }

    fn downloads(&self) -> PathBuf {
        let path = self.0.join("downloads");

        fs::create_dir_all(&path).unwrap();
        path
    }

    fn door(&self) -> PathBuf {
        self.0.join("door.sock")
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[derive(Default)]
struct MemoryStore(Mutex<Option<Zeroizing<Vec<u8>>>>);

impl Store for MemoryStore {
    fn load(&self) -> io::Result<Option<Zeroizing<Vec<u8>>>> {
        Ok(self.0.lock().clone())
    }

    fn save(&self, bytes: &[u8]) -> io::Result<()> {
        *self.0.lock() = Some(Zeroizing::new(bytes.to_vec()));
        Ok(())
    }
}

#[derive(Default)]
struct QuietClipboard;

impl ClipboardPort for QuietClipboard {
    fn set_text(&self, _: String) {}

    fn set_active(&self, _: bool) {}
}

#[derive(Clone, Debug)]
struct SeenNotify {
    id: u32,
    app_name: String,
    replaces_id: u32,
    app_icon: String,
    summary: String,
    body: String,
    actions: Vec<String>,
    urgency: Option<u8>,
    suppress_sound: bool,
    tray: bool,
    reply_placeholder: Option<String>,
    image_size: Option<(i32, i32)>,
}

struct MockBusState {
    next_id: AtomicU32,
    delay: Mutex<Duration>,
    posted: Mutex<Vec<SeenNotify>>,
    closed: Mutex<Vec<u32>>,
}

impl Default for MockBusState {
    fn default() -> Self {
        Self {
            next_id: AtomicU32::new(1),
            delay: Mutex::new(Duration::ZERO),
            posted: Mutex::default(),
            closed: Mutex::default(),
        }
    }
}

type NotifyPayload = (
    String,
    u32,
    String,
    String,
    String,
    Vec<String>,
    HashMap<String, OwnedVariant>,
    i32,
);

fn handle_mock_call(bus: &Connection, message: &Message, state: &MockBusState) {
    let header = message.header();

    if header.message_type() != Type::MethodCall {
        return;
    }

    match header.member().map(|member| member.as_str()) {
        Some("Notify") => {
            let Ok((app_name, replaces_id, app_icon, summary, body, actions, hints, _timeout)) =
                message.body().deserialize::<NotifyPayload>()
            else {
                return;
            };
            let delay = *state.delay.lock();

            if !delay.is_zero() {
                thread::sleep(delay);
            }

            let id = if replaces_id != 0 {
                replaces_id
            } else {
                state.next_id.fetch_add(1, Ordering::Relaxed)
            };
            let urgency = hint::<u8>(&hints, "urgency");
            let suppress_sound = hint::<bool>(&hints, "suppress-sound").unwrap_or(false);
            let tray = hint::<bool>(&hints, "x-vde-tray").unwrap_or(false);
            let reply_placeholder = hint::<String>(&hints, "x-kde-reply-placeholder-text");
            let image_size = hint::<(i32, i32, i32, bool, i32, i32, Vec<u8>)>(&hints, "image-data")
                .map(|(w, h, _, _, _, _, _)| (w, h));

            state.posted.lock().push(SeenNotify {
                id,
                app_name,
                replaces_id,
                app_icon,
                summary,
                body,
                actions,
                urgency,
                suppress_sound,
                tray,
                reply_placeholder,
                image_size,
            });

            if let Ok(reply) = Message::method_return(&header).build(&id) {
                let _ = block_on(bus.send(&reply));
            }
        }

        Some("CloseNotification") => {
            if let Ok(id) = message.body().deserialize::<u32>() {
                state.closed.lock().push(id);

                if let Ok(reply) = Message::method_return(&header).build(&()) {
                    let _ = block_on(bus.send(&reply));
                }
            }
        }

        _ => {}
    }
}

fn hint<T: TryFrom<OwnedVariant>>(hints: &HashMap<String, OwnedVariant>, name: &str) -> Option<T> {
    T::try_from(hints.get(name)?.try_clone().ok()?).ok()
}

struct PretendedBus {
    server: Connection,
    state: Arc<MockBusState>,
}

impl PretendedBus {
    fn start(with_service: bool) -> (Self, Connection) {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let state = Arc::new(MockBusState::default());
        let server_state = Arc::clone(&state);

        let server_thread = thread::spawn(move || {
            let builder = Builder::unix_stream(theirs).server(Guid::generate()).p2p();

            block_on(builder.build()).unwrap()
        });
        let client = block_on(Builder::unix_stream(ours).p2p().build()).unwrap();
        let server = server_thread.join().unwrap();

        if with_service {
            let serve_bus = server.clone();

            thread::spawn(move || {
                let mut stream = MessageStream::from(&serve_bus);

                block_on(async {
                    while let Some(item) =
                        poll_fn(|context| Pin::new(&mut stream).poll_next(context)).await
                    {
                        if let Ok(message) = item {
                            handle_mock_call(&serve_bus, &message, &server_state);
                        }
                    }
                });
            });
        }

        (Self { server, state }, client)
    }

    fn posted(&self) -> Vec<SeenNotify> {
        self.state.posted.lock().clone()
    }

    fn closed(&self) -> Vec<u32> {
        self.state.closed.lock().clone()
    }

    fn set_delay(&self, delay: Duration) {
        *self.state.delay.lock() = delay;
    }

    fn emit_action(&self, id: u32, action: &str) {
        block_on(self.server.emit_signal(
            None::<&str>,
            SERVICE_AT,
            SERVICE,
            "ActionInvoked",
            &(id, action),
        ))
        .unwrap();
    }

    fn emit_replied(&self, id: u32, text: &str) {
        block_on(self.server.emit_signal(
            None::<&str>,
            SERVICE_AT,
            SERVICE,
            "NotificationReplied",
            &(id, text),
        ))
        .unwrap();
    }

    fn emit_closed(&self, id: u32, reason: u32) {
        block_on(self.server.emit_signal(
            None::<&str>,
            SERVICE_AT,
            SERVICE,
            "NotificationClosed",
            &(id, reason),
        ))
        .unwrap();
    }

    fn emit_service_restarted(&self) {
        self.state.next_id.store(1, Ordering::Relaxed);
        block_on(self.server.emit_signal(
            None::<&str>,
            DBUS_AT,
            DBUS_SERVICE,
            "NameOwnerChanged",
            &(SERVICE, ":1.1", ":1.2"),
        ))
        .unwrap();
    }
}

struct BusHarness {
    service: RunningService,
    door: DoorServer,
    bus: PretendedBus,
    opened: Arc<Mutex<Vec<OpenedAction>>>,
    locked: Arc<AtomicBool>,
}

impl BusHarness {
    fn start(scratch: &Scratch, with_service: bool, fresh_grace: Duration) -> Self {
        let (bus, client_conn) = PretendedBus::start(with_service);
        let handle_slot: Arc<OnceLock<ServiceHandle>> = Arc::default();
        let event_slot = Arc::clone(&handle_slot);

        let notices: Arc<dyn NoticeSink> = BusNotices::connect_to(
            client_conn,
            Arc::new(move |event| {
                if let Some(handle) = event_slot.get() {
                    handle.notice_event(event);
                }
            }),
        );
        let opened: Arc<Mutex<Vec<OpenedAction>>> = Arc::default();
        let opened_sink = Arc::clone(&opened);
        let locked = Arc::new(AtomicBool::new(false));
        let is_locked = Arc::clone(&locked);

        let config = Config {
            state_folder: scratch.state(),
            downloads_folder: scratch.downloads(),
            computer_name: "Desk".to_owned(),
            port: 0,
            places: Some(vec![SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0)]),
            is_on_the_network: false,
            code_lives: Duration::from_secs(60),
            grace: Duration::from_millis(80),
            fresh_reconcile_grace: fresh_grace,
            disk_reserve: 1024 * 1024,
            room: Arc::new(|_| Ok(10 * 1024 * 1024 * 1024)),
            notices,
            opener: Arc::new(move |action| opened_sink.lock().push(action)),
            clipboard: Arc::new(QuietClipboard),
            is_locked: Arc::new(move || is_locked.load(Ordering::Relaxed)),
            remote_opener: default_remote_opener(),
            steer_silence: STEER_SILENCE,
            steer_handoff: STEER_HANDOFF,
            for_now_motion_max_age: FOR_NOW_MOTION_MAX_AGE,
            for_now_discrete_max_age: FOR_NOW_DISCRETE_MAX_AGE,
            media: MediaConfig::quiet(scratch.0.join("art")),
        };
        let service = RunningService::start(config).unwrap();
        let _ = handle_slot.set(service.handle());
        let door = DoorServer::start(scratch.door(), Gate::SameUser, service.handle()).unwrap();

        Self {
            service,
            door,
            bus,
            opened,
            locked,
        }
    }

    fn client(&self) -> Client {
        Client::at(self.door.path())
    }
}

struct TestPhone {
    phone: Phone,
    events: Receiver<TetherEvent>,
    store: Arc<MemoryStore>,
}

impl TestPhone {
    fn start(name: &str, can: TetherPowers, may: TetherPowers) -> Self {
        Self::start_with_store(name, can, may, Arc::new(MemoryStore::default()))
    }

    fn start_with_store(
        name: &str,
        can: TetherPowers,
        may: TetherPowers,
        store: Arc<MemoryStore>,
    ) -> Self {
        let (tx, rx): (Sender<TetherEvent>, Receiver<TetherEvent>) = channel();
        let settings = TetherSettings {
            can,
            may,
            system: Text::cut("Android 15"),
            version: Text::cut("1.0"),
            grace: Duration::from_millis(80),
            is_on_the_network: false,
            ..TetherSettings::new(name, Kind::Phone)
        };

        let phone = Phone::start(
            settings,
            Arc::clone(&store) as _,
            Arc::new(move |event| {
                let _ = tx.send(event);
            }),
        )
        .unwrap();

        Self {
            phone,
            events: rx,
            store,
        }
    }

    fn wait_word(&self, matches: impl Fn(&Word) -> bool) -> Word {
        let deadline = Instant::now() + PATIENCE;

        while Instant::now() < deadline {
            let left = deadline.saturating_duration_since(Instant::now());

            if let Ok(TetherEvent::Told { word, .. }) = self
                .events
                .recv_timeout(left.min(Duration::from_millis(50)))
                && matches(&word)
            {
                return word;
            }
        }

        panic!("timed out waiting for expected word on phone");
    }

    fn drain_words(&self, for_duration: Duration) -> Vec<Word> {
        let deadline = Instant::now() + for_duration;
        let mut words = Vec::new();

        while Instant::now() < deadline {
            let left = deadline.saturating_duration_since(Instant::now());

            if let Ok(event) = self
                .events
                .recv_timeout(left.min(Duration::from_millis(30)))
                && let TetherEvent::Told { word, .. } = event
            {
                words.push(word);
            }
        }

        words
    }

    fn key(&self) -> DeviceKey {
        DeviceKey(*self.phone.key().bytes())
    }
}

fn wait_until(what: &str, mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + PATIENCE;

    while Instant::now() < deadline {
        if condition() {
            return;
        }

        thread::sleep(Duration::from_millis(15));
    }

    panic!("timed out waiting for: {what}");
}

fn pair(harness: &BusHarness, phone: &TestPhone) -> PublicKey {
    let code_shown = harness.client().show_code().unwrap();
    let mut parsed = Code::read(&code_shown.text).unwrap();
    let port = harness.service.handle().listening_port().unwrap();

    parsed.port = port;
    phone.phone.pair(parsed);

    let deadline = Instant::now() + PATIENCE;
    let computer_key = loop {
        assert!(Instant::now() < deadline, "timed out waiting for pairing");

        if let Ok(TetherEvent::Paired { other }) =
            phone.events.recv_timeout(Duration::from_millis(50))
        {
            break other.key;
        }
    };

    wait_until("computer sees phone", || {
        harness
            .client()
            .state()
            .unwrap()
            .devices
            .iter()
            .any(|device| device.key == phone.key() && device.is_near && device.has_introduced)
    });
    wait_until("phone knows computer powers", || {
        phone
            .phone
            .known()
            .iter()
            .any(|known| known.key == computer_key && known.allows != TetherPowers::NONE)
    });

    computer_key
}

fn sample_notice(key: &str, app: &str, title: &str, text: &str) -> Notice {
    Notice {
        key: Text::new(key).unwrap(),
        app: Text::new(app).unwrap(),
        app_id: Text::new("org.example.app").unwrap(),
        app_picture: None,
        title: Text::new(title).unwrap(),
        text: Text::new(text).unwrap(),
        posted_at_ms: 1_800_000_000_000,
        can_be_put_away: true,
        is_secret: false,
        is_silent: false,
        picture: None,
        buttons: Few::new([
            Button {
                number: 1,
                label: Text::new("Reply").unwrap(),
                answer_hint: Some(Text::new("Write a reply").unwrap()),
            },
            Button {
                number: 2,
                label: Text::new("Mark read").unwrap(),
                answer_hint: None,
            },
        ])
        .unwrap(),
    }
}

fn sample_png(width: i32, height: i32) -> Vec<u8> {
    let mut pixels = Pixels::clear(Size { width, height });

    for px in pixels.bytes.as_chunks_mut::<4>().0 {
        *px = [40, 120, 220, 255];
    }

    let mut out = Vec::new();

    vde_picture::write_a_png(&pixels, &mut out).unwrap();
    out
}

#[test]
fn phone_notice_is_shown_replaced_pressed_answered_and_ended_without_looping() {
    let scratch = Scratch::new("lifecycle");
    let harness = BusHarness::start(&scratch, true, Duration::from_secs(2));
    let phone = TestPhone::start("Pixel", TetherPowers::all(), TetherPowers::all());

    let computer = pair(&harness, &phone);

    let png = sample_png(400, 400);
    let pic_id = phone.phone.keep_picture(&png).unwrap();
    let mut first = sample_notice("mail-1", "Mail", "Ada", "See you at eight?");

    first.picture = Some(pic_id);
    phone.phone.tell(&computer, first.clone()).unwrap();

    wait_until("notice posted with decoded picture", || {
        harness
            .bus
            .posted()
            .iter()
            .any(|seen| seen.summary == "Ada" && seen.image_size.is_some())
    });

    let posted = harness.bus.posted();
    let initial = &posted[0];

    assert_eq!(initial.app_name, "Mail · Pixel");
    assert_eq!(initial.app_icon, "phone");
    assert_eq!(initial.summary, "Ada");
    assert_eq!(initial.body, "See you at eight?");
    assert_eq!(initial.urgency, Some(1));
    assert!(!initial.suppress_sound);
    assert!(!initial.tray);
    assert_eq!(initial.reply_placeholder.as_deref(), Some("Write a reply"));
    assert_eq!(
        initial.actions,
        vec![
            "default",
            "Open",
            "inline-reply",
            "Reply",
            "btn:2",
            "Mark read"
        ]
    );

    let with_pic = posted
        .iter()
        .find(|seen| seen.image_size.is_some())
        .unwrap();

    assert_eq!(with_pic.id, initial.id);
    assert!(with_pic.image_size.unwrap().0 <= MAX_PICTURE_SIDE as i32);
    assert!(with_pic.image_size.unwrap().1 <= MAX_PICTURE_SIDE as i32);

    let mut silent_update = first.clone();

    silent_update.text = Text::new("Updated quietly").unwrap();
    silent_update.is_silent = true;
    phone.phone.tell(&computer, silent_update).unwrap();

    wait_until("silent replacement", || {
        harness
            .bus
            .posted()
            .iter()
            .any(|seen| seen.body == "Updated quietly")
    });

    let quiet = harness
        .bus
        .posted()
        .into_iter()
        .find(|seen| seen.body == "Updated quietly")
        .unwrap();

    assert_eq!(quiet.replaces_id, initial.id);
    assert!(quiet.suppress_sound);
    assert!(quiet.tray);

    let mut loud_update = first;

    loud_update.text = Text::new("New message!").unwrap();
    loud_update.posted_at_ms += 5_000;
    loud_update.is_silent = false;
    phone.phone.tell(&computer, loud_update).unwrap();

    wait_until("loud replacement", || {
        harness
            .bus
            .posted()
            .iter()
            .any(|seen| seen.body == "New message!")
    });

    let loud = harness
        .bus
        .posted()
        .into_iter()
        .find(|seen| seen.body == "New message!")
        .unwrap();

    assert_eq!(loud.replaces_id, initial.id);
    assert!(!loud.suppress_sound);
    assert!(!loud.tray);

    harness.bus.emit_action(initial.id, "btn:2");
    harness.bus.emit_closed(initial.id, 2);

    let pressed = phone.wait_word(|word| matches!(word, Word::NoticePress(_)));

    assert_eq!(
        pressed,
        Word::NoticePress(NoticePress {
            key: Text::new("mail-1").unwrap(),
            button: Some(2),
        })
    );

    let stray = phone.drain_words(Duration::from_millis(150));

    assert!(
        !stray
            .iter()
            .any(|word| matches!(word, Word::NoticePutAway(_))),
        "pressing must not also send NoticePutAway: {stray:?}"
    );

    let second = sample_notice("chat-1", "Chat", "Mira", "Ready?");

    phone.phone.tell(&computer, second).unwrap();
    wait_until("chat notice posted", || {
        harness
            .bus
            .posted()
            .iter()
            .any(|seen| seen.summary == "Mira")
    });

    let chat_id = harness
        .bus
        .posted()
        .into_iter()
        .find(|seen| seen.summary == "Mira")
        .unwrap()
        .id;

    harness.bus.emit_replied(chat_id, "On my way");
    harness.bus.emit_closed(chat_id, 2);

    let answered = phone.wait_word(|word| matches!(word, Word::NoticeAnswered(_)));

    assert_eq!(
        answered,
        Word::NoticeAnswered(NoticeAnswered {
            key: Text::new("chat-1").unwrap(),
            button: 1,
            answer: Text::new("On my way").unwrap(),
        })
    );

    let stray = phone.drain_words(Duration::from_millis(150));

    assert!(
        !stray
            .iter()
            .any(|word| matches!(word, Word::NoticePutAway(_))),
        "answering must not also send NoticePutAway: {stray:?}"
    );

    let third = sample_notice("note-1", "Notes", "Groceries", "Milk");

    phone.phone.tell(&computer, third).unwrap();
    wait_until("third notice posted", || {
        harness
            .bus
            .posted()
            .iter()
            .any(|seen| seen.summary == "Groceries")
    });

    let third_id = harness
        .bus
        .posted()
        .into_iter()
        .find(|seen| seen.summary == "Groceries")
        .unwrap()
        .id;

    phone
        .phone
        .tell(
            &computer,
            NoticeEnded {
                key: Text::new("note-1").unwrap(),
            },
        )
        .unwrap();
    wait_until("third notice closed on bus", || {
        harness.bus.closed().contains(&third_id)
    });

    harness.bus.emit_closed(third_id, 3);

    let stray = phone.drain_words(Duration::from_millis(150));

    assert!(
        !stray
            .iter()
            .any(|word| matches!(word, Word::NoticePutAway(_))),
        "ending from phone must not loop back NoticePutAway: {stray:?}"
    );

    let fourth = sample_notice("note-2", "Notes", "Keys", "On the table");

    phone.phone.tell(&computer, fourth).unwrap();
    wait_until("fourth notice posted", || {
        harness
            .bus
            .posted()
            .iter()
            .any(|seen| seen.summary == "Keys")
    });

    let fourth_id = harness
        .bus
        .posted()
        .into_iter()
        .find(|seen| seen.summary == "Keys")
        .unwrap()
        .id;

    harness.bus.emit_closed(fourth_id, 2);

    let put_away = phone.wait_word(|word| matches!(word, Word::NoticePutAway(_)));

    assert_eq!(
        put_away,
        Word::NoticePutAway(NoticePutAway {
            key: Text::new("note-2").unwrap(),
        })
    );

    phone
        .phone
        .tell(
            &computer,
            NoticeEnded {
                key: Text::new("note-2").unwrap(),
            },
        )
        .unwrap();

    let stray = phone.drain_words(Duration::from_millis(150));

    assert!(
        !stray
            .iter()
            .any(|word| matches!(word, Word::NoticePutAway(_))),
        "dismissal must go back once: {stray:?}"
    );

    let state_json = fs::read_to_string(scratch.state().join("state.json")).unwrap_or_default();

    for secret in ["See you at eight?", "On my way", "Groceries", "mail-1"] {
        assert!(!state_json.contains(secret), "notice leaked to disk");
    }

    phone.phone.stop();
}

#[test]
fn secret_notices_never_reach_the_bus_while_locked_and_core_has_no_due_time() {
    let scratch = Scratch::new("secret-locked");
    let harness = BusHarness::start(&scratch, true, Duration::from_secs(2));
    let phone = TestPhone::start("Pixel", TetherPowers::all(), TetherPowers::all());

    let computer = pair(&harness, &phone);

    harness.locked.store(true, Ordering::Relaxed);

    assert!(harness.service.handle().screen_locked(true));

    let mut secret_stays = sample_notice("sec-1", "Bank", "Code", "849201");

    secret_stays.is_secret = true;

    let mut secret_ends = sample_notice("sec-2", "Bank", "Temp", "111222");

    secret_ends.is_secret = true;

    let plain = sample_notice("pub-1", "Weather", "Rain", "Umbrella");

    phone.phone.tell(&computer, secret_stays).unwrap();
    phone.phone.tell(&computer, secret_ends).unwrap();
    phone.phone.tell(&computer, plain).unwrap();

    wait_until("non-secret notice posted while locked", || {
        harness
            .bus
            .posted()
            .iter()
            .any(|seen| seen.summary == "Rain")
    });

    assert_eq!(
        harness.service.handle().next_due(),
        None,
        "held secret notices while locked must not schedule any core due time"
    );

    assert!(
        !harness
            .bus
            .posted()
            .iter()
            .any(|seen| seen.body.contains("849201") || seen.body.contains("111222")),
        "secret notices must not reach the bus while locked"
    );

    phone
        .phone
        .tell(
            &computer,
            NoticeEnded {
                key: Text::new("sec-2").unwrap(),
            },
        )
        .unwrap();
    thread::sleep(Duration::from_millis(80));

    harness.locked.store(false, Ordering::Relaxed);

    assert!(harness.service.handle().screen_locked(false));

    wait_until("remaining secret notice shown after unlock", || {
        harness
            .bus
            .posted()
            .iter()
            .any(|seen| seen.body == "849201")
    });

    assert_eq!(
        harness.service.handle().next_due(),
        None,
        "shown secret notice while unlocked must not schedule any core due time"
    );

    assert!(
        !harness
            .bus
            .posted()
            .iter()
            .any(|seen| seen.body == "111222"),
        "secret notice that ended while locked must never appear"
    );

    let sec_id = harness
        .bus
        .posted()
        .into_iter()
        .find(|seen| seen.body == "849201")
        .unwrap()
        .id;

    harness.locked.store(true, Ordering::Relaxed);

    assert!(harness.service.handle().screen_locked(true));

    wait_until("active secret notice closed when screen locks", || {
        harness.bus.closed().contains(&sec_id)
    });

    assert_eq!(harness.service.handle().next_due(), None);

    phone.phone.stop();
}

#[test]
fn revoking_powers_or_forgetting_takes_notices_away_and_missing_act_blocks_actions() {
    let scratch = Scratch::new("powers-forget");
    let harness = BusHarness::start(&scratch, true, Duration::from_secs(2));
    let phone = TestPhone::start("Pixel", TetherPowers::all(), TetherPowers::all());

    let computer = pair(&harness, &phone);

    harness
        .client()
        .set_powers(
            phone.key(),
            Powers::DEFAULT_MAY.with(Power::ActOnNotices, false),
            false,
        )
        .unwrap();

    phone
        .phone
        .tell(&computer, sample_notice("k1", "Mail", "NoAct", "Body"))
        .unwrap();

    wait_until("notice shown without act power", || {
        harness
            .bus
            .posted()
            .iter()
            .any(|seen| seen.summary == "NoAct")
    });

    let seen = harness
        .bus
        .posted()
        .into_iter()
        .find(|seen| seen.summary == "NoAct")
        .unwrap();

    assert!(seen.actions.is_empty());

    harness.bus.emit_action(seen.id, "default");
    harness.bus.emit_replied(seen.id, "blocked");
    harness.bus.emit_closed(seen.id, 2);

    let words = phone.drain_words(Duration::from_millis(150));

    assert!(
        words.is_empty(),
        "no action/reply/dismissal may go back without ActOnNotices: {words:?}"
    );

    phone
        .phone
        .tell(&computer, sample_notice("k2", "Mail", "Revoked", "Gone"))
        .unwrap();
    wait_until("second notice shown", || {
        harness
            .bus
            .posted()
            .iter()
            .any(|seen| seen.summary == "Revoked")
    });

    let revoked_id = harness
        .bus
        .posted()
        .into_iter()
        .find(|seen| seen.summary == "Revoked")
        .unwrap()
        .id;

    harness
        .client()
        .set_powers(
            phone.key(),
            Powers::DEFAULT_MAY.with(Power::ShowNotices, false),
            false,
        )
        .unwrap();

    wait_until("notice closed when ShowNotices revoked", || {
        harness.bus.closed().contains(&revoked_id)
    });

    harness
        .client()
        .set_powers(phone.key(), Powers::DEFAULT_MAY, false)
        .unwrap();
    wait_until("phone sees ShowNotices restored", || {
        phone
            .phone
            .known()
            .iter()
            .any(|known| known.key == computer && known.allows.has(TetherPower::ShowNotices))
    });

    phone
        .phone
        .tell(&computer, sample_notice("k3", "Mail", "Forgotten", "Bye"))
        .unwrap();
    wait_until("third notice shown", || {
        harness
            .bus
            .posted()
            .iter()
            .any(|seen| seen.summary == "Forgotten")
    });

    let forgotten_id = harness
        .bus
        .posted()
        .into_iter()
        .find(|seen| seen.summary == "Forgotten")
        .unwrap()
        .id;

    harness.client().forget(phone.key()).unwrap();
    wait_until("notice closed when device forgotten", || {
        harness.bus.closed().contains(&forgotten_id)
    });

    phone.phone.stop();
}

#[test]
fn broken_line_keeps_notices_and_fresh_reconnect_removes_what_ended_meanwhile() {
    let scratch = Scratch::new("reconnect");
    let harness = BusHarness::start(&scratch, true, Duration::from_millis(250));
    let phone = TestPhone::start("Pixel", TetherPowers::all(), TetherPowers::all());
    let store = Arc::clone(&phone.store);

    let computer = pair(&harness, &phone);

    phone
        .phone
        .tell(
            &computer,
            sample_notice("stays", "Mail", "Stays", "Still here"),
        )
        .unwrap();
    phone
        .phone
        .tell(&computer, sample_notice("ends", "Mail", "Ends", "Will go"))
        .unwrap();

    wait_until("both notices shown", || {
        let posted = harness.bus.posted();

        posted.iter().any(|seen| seen.summary == "Stays")
            && posted.iter().any(|seen| seen.summary == "Ends")
    });

    let stays_id = harness
        .bus
        .posted()
        .into_iter()
        .find(|seen| seen.summary == "Stays")
        .unwrap()
        .id;
    let ends_id = harness
        .bus
        .posted()
        .into_iter()
        .find(|seen| seen.summary == "Ends")
        .unwrap()
        .id;

    phone.phone.stop();
    wait_until("phone away", || {
        !harness.client().state().unwrap().devices[0].is_near
    });

    assert!(
        !harness.bus.closed().contains(&stays_id) && !harness.bus.closed().contains(&ends_id),
        "broken line must leave notices where they are"
    );

    let phone_back =
        TestPhone::start_with_store("Pixel", TetherPowers::all(), TetherPowers::all(), store);
    let port = harness.service.handle().listening_port().unwrap();

    phone_back
        .phone
        .add_place(&computer, &format!("127.0.0.1:{port}"))
        .unwrap();
    phone_back.phone.look_up();

    wait_until("phone back near", || {
        harness.client().state().unwrap().devices[0].is_near
    });

    phone_back
        .phone
        .tell(
            &computer,
            sample_notice("stays", "Mail", "Stays", "Still here"),
        )
        .unwrap();

    wait_until("ended notice reconciled away", || {
        harness.bus.closed().contains(&ends_id)
    });

    assert!(!harness.bus.closed().contains(&stays_id));

    phone_back.phone.stop();
}

#[test]
fn flood_is_bounded_and_hostile_text_and_pictures_are_safe() {
    let scratch = Scratch::new("flood-hostile");
    let harness = BusHarness::start(&scratch, true, Duration::from_secs(2));
    let phone = TestPhone::start("Pixel", TetherPowers::all(), TetherPowers::all());

    let computer = pair(&harness, &phone);

    let bad_pic = phone
        .phone
        .keep_picture(b"\x89PNG\r\n\x1a\nnot-a-valid-png-payload")
        .unwrap();
    let hostile = Notice {
        key: Text::new("hostile-1").unwrap(),
        app: Text::new("App\u{202e}\x07Name").unwrap(),
        app_id: Text::new("org.evil").unwrap(),
        app_picture: None,
        title: Text::new(format!("Title\u{200f}\u{2066}{}", "X".repeat(300))).unwrap(),
        text: Text::new("<b><a href=\"https://evil.example\">click</a></b> & \u{202e}spoof")
            .unwrap(),
        posted_at_ms: 1_800_000_000_000,
        can_be_put_away: true,
        is_secret: false,
        is_silent: false,
        picture: Some(bad_pic),
        buttons: Few::default(),
    };

    phone.phone.tell(&computer, hostile).unwrap();

    wait_until("hostile notice posted", || {
        harness
            .bus
            .posted()
            .iter()
            .any(|seen| seen.app_name == "AppName · Pixel")
    });

    let seen = harness.bus.posted().pop().unwrap();
    let hostile_id = seen.id;

    assert!(!seen.summary.contains('\u{200f}'));
    assert!(!seen.summary.contains('\u{2066}'));
    assert!(seen.summary.chars().count() <= 161);
    assert_eq!(
        seen.body,
        "&lt;b&gt;&lt;a href=\"https://evil.example\"&gt;click&lt;/a&gt;&lt;/b&gt; &amp; spoof"
    );
    assert_eq!(seen.app_icon, "phone");
    assert_eq!(seen.image_size, None);
    assert!(harness.opened.lock().is_empty());

    let flood_count = MOST_NOTICES_PER_DEVICE + 25;

    for idx in 0..flood_count {
        phone
            .phone
            .tell(
                &computer,
                sample_notice(
                    &format!("flood-{idx}"),
                    "Spam",
                    &format!("Msg {idx}"),
                    "flood",
                ),
            )
            .unwrap();
    }

    wait_until("oldest notice evicted by flood", || {
        harness.bus.closed().contains(&hostile_id)
    });
    thread::sleep(Duration::from_millis(150));

    let spam_posts = harness
        .bus
        .posted()
        .into_iter()
        .filter(|seen| seen.app_name == "Spam · Pixel")
        .count();

    assert!(
        spam_posts <= MOST_NOTICE_CHANGES_PER_WINDOW,
        "expected at most {MOST_NOTICE_CHANGES_PER_WINDOW} posts in window, got {spam_posts}"
    );
    assert!(
        harness.service.handle().next_due().is_some(),
        "rate-held newest notices should schedule a due time for the rate window"
    );

    phone.phone.stop();
}

#[test]
fn absent_slow_and_restarting_notification_service_never_blocks_or_breaks_core() {
    let absent_scratch = Scratch::new("absent-bus");
    let absent = BusHarness::start(&absent_scratch, false, Duration::from_secs(2));
    let phone_absent = TestPhone::start("Pixel", TetherPowers::all(), TetherPowers::all());

    let comp_absent = pair(&absent, &phone_absent);

    phone_absent
        .phone
        .tell(&comp_absent, sample_notice("a1", "Mail", "Absent", "Body"))
        .unwrap();

    assert!(absent.client().state().is_ok());

    phone_absent.phone.stop();

    let scratch = Scratch::new("slow-restart-bus");
    let harness = BusHarness::start(&scratch, true, Duration::from_secs(2));
    let phone = TestPhone::start("Pixel", TetherPowers::all(), TetherPowers::all());

    let computer = pair(&harness, &phone);

    harness.bus.set_delay(Duration::from_millis(450));
    phone
        .phone
        .tell(&computer, sample_notice("s1", "Mail", "Slow", "Wait"))
        .unwrap();

    let started = Instant::now();
    let state = harness.client().state().unwrap();

    assert_eq!(state.devices.len(), 1);
    assert!(
        started.elapsed() < Duration::from_millis(200),
        "core thread must not wait for a slow notification service"
    );

    wait_until("slow notice eventually delivered", || {
        harness
            .bus
            .posted()
            .iter()
            .any(|seen| seen.summary == "Slow")
    });

    harness.bus.set_delay(Duration::ZERO);
    harness.bus.emit_service_restarted();

    wait_until(
        "notice re-posted with fresh id after service restart",
        || {
            harness
                .bus
                .posted()
                .iter()
                .filter(|seen| seen.summary == "Slow")
                .count()
                >= 2
        },
    );

    let reposted = harness
        .bus
        .posted()
        .into_iter()
        .rev()
        .find(|seen| seen.summary == "Slow")
        .unwrap();

    assert_eq!(reposted.replaces_id, 0);
    assert!(reposted.suppress_sound);

    harness.bus.emit_closed(reposted.id, 2);

    let put_away = phone.wait_word(|word| matches!(word, Word::NoticePutAway(_)));

    assert_eq!(
        put_away,
        Word::NoticePutAway(NoticePutAway {
            key: Text::new("s1").unwrap(),
        })
    );

    phone.phone.stop();
}

#[test]
fn an_answer_of_a_notification_service_that_is_gone_names_no_notice_of_the_next_one() {
    let scratch = Scratch::new("late-answer-bus");
    let harness = BusHarness::start(&scratch, true, Duration::from_secs(2));
    let phone = TestPhone::start("Pixel", TetherPowers::all(), TetherPowers::all());

    let computer = pair(&harness, &phone);

    harness.bus.set_delay(Duration::from_millis(300));
    phone
        .phone
        .tell(&computer, sample_notice("l1", "Mail", "Late", "Body"))
        .unwrap();
    thread::sleep(Duration::from_millis(150));
    harness.bus.emit_service_restarted();

    let late = || -> Vec<u32> {
        harness
            .bus
            .posted()
            .iter()
            .filter(|seen| seen.summary == "Late")
            .map(|seen| seen.replaces_id)
            .collect()
    };

    wait_until("the notice is posted to the next service", || {
        late().len() >= 2
    });

    assert!(late().iter().all(|replaces| *replaces == 0), "{:?}", late());

    phone.phone.stop();
}
