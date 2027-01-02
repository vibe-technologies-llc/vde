use std::{
    env,
    fs::{self, File},
    io::{self, Write},
    net::{IpAddr, Ipv4Addr, SocketAddr},
    os::{fd::AsFd, unix::net::UnixStream},
    path::PathBuf,
    process,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    fs::{MemfdFlags, memfd_create},
};
use vde_phones_client::{Client, DeviceKey, Gate, Power, Powers};
use vde_protocol::server::{
    vde_remote_v1::{self, VdeRemoteV1},
    vde_shell_v1::{self, VdeShellV1},
};
use vde_tether::{
    Code, Event as TetherEvent, Phone, Power as TetherPower, Powers as TetherPowers, PublicKey,
    Settings as TetherSettings, Store, Text,
    words::{KeyPress, Kind, PointerButton, PointerMove, Scroll, Typed},
};
use vde_wayland::{Remote, RemoteInput};
use wayland_server::{
    Client as WaylandClient, DataInit, Dispatch, Display, DisplayHandle, GlobalDispatch, New,
    backend::{ClientData, ClientId, DisconnectReason},
};
use zeroize::Zeroizing;

use crate::{
    clipboard::ClipboardPort,
    door::DoorServer,
    media::MediaConfig,
    notices::{NoticeHandle, NoticeSink, NoticeSpec},
    phone_notices::FRESH_RECONCILE_GRACE,
    service::{Config, RunningService},
    steer::{FOR_NOW_DISCRETE_MAX_AGE, FOR_NOW_MOTION_MAX_AGE, STEER_HANDOFF, STEER_SILENCE},
};

const PATIENCE: Duration = Duration::from_secs(10);
const LEFT: u32 = 0x110;
const RIGHT: u32 = 0x111;
const KEY_A: u32 = 30;
const KEY_LEFTCTRL: u32 = 29;
const KEY_LEFTSHIFT: u32 = 42;

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        static COUNT: AtomicU64 = AtomicU64::new(0);

        let n = COUNT.fetch_add(1, Ordering::Relaxed);
        let folder = env::temp_dir().join(format!("vde-phones-steer-{name}-{}-{n}", process::id()));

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

struct QuietNotices;

impl NoticeSink for QuietNotices {
    fn post(&self, _: NoticeHandle, _: NoticeSpec) {}

    fn close(&self, _: NoticeHandle) {}
}

struct QuietClipboard;

impl ClipboardPort for QuietClipboard {
    fn set_text(&self, _: String) {}

    fn set_active(&self, _: bool) {}
}

#[derive(Clone, Debug, PartialEq)]
enum DoorEvent {
    Opened(u32),
    Input(RemoteInput),
    Closed,
}

#[derive(Default)]
struct DoorState {
    events: Vec<DoorEvent>,
    held_buttons: Vec<u32>,
    held_keys: Vec<u32>,
    open_count: u32,
    is_locked: bool,
    is_asking: bool,
}

impl DoorState {
    fn is_shut(&self) -> bool {
        self.is_locked || self.is_asking
    }

    fn release_all(&mut self) {
        self.held_buttons.clear();
        self.held_keys.clear();
    }

    fn has_nothing_held(&self) -> bool {
        self.held_buttons.is_empty() && self.held_keys.is_empty()
    }
}

struct FakeCompositor {
    state: Arc<Mutex<DoorState>>,
    stalled: Arc<AtomicBool>,
    end_remotes: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    incoming_tx: Sender<UnixStream>,
    thread: Option<JoinHandle<()>>,
}

struct ServerWorld {
    state: Arc<Mutex<DoorState>>,
    remotes: Vec<VdeRemoteV1>,
}

struct GuestData(Arc<Mutex<DoorState>>);

impl ClientData for GuestData {
    fn initialized(&self, _: ClientId) {}

    fn disconnected(&self, _: ClientId, _: DisconnectReason) {
        let mut guard = self.0.lock();

        guard.release_all();
        guard.open_count = guard.open_count.saturating_sub(1);
        guard.events.push(DoorEvent::Closed);
    }
}

impl GlobalDispatch<VdeShellV1, ()> for ServerWorld {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &WaylandClient,
        raw: New<VdeShellV1>,
        (): &(),
        data: &mut DataInit<'_, Self>,
    ) {
        data.init(raw, ());
    }
}

impl Dispatch<VdeShellV1, ()> for ServerWorld {
    fn request(
        world: &mut Self,
        _: &WaylandClient,
        _: &VdeShellV1,
        request: vde_shell_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        let vde_shell_v1::Request::GetRemote { id, devices } = request else {
            return;
        };
        let remote = data.init(id, ());
        let mut layout = File::from(memfd_create("keymap", MemfdFlags::CLOEXEC).unwrap());

        layout.write_all(b"xkb_keymap {}\0").unwrap();
        remote.screen("DP-1".to_owned(), 0, 0, 1920, 1080, 1.0);
        remote.keymap(layout.as_fd(), 14);
        remote.done();
        world.remotes.push(remote);

        let mut guard = world.state.lock();

        guard.open_count += 1;
        guard.events.push(DoorEvent::Opened(devices));
    }
}

impl Dispatch<VdeRemoteV1, ()> for ServerWorld {
    fn request(
        world: &mut Self,
        _: &WaylandClient,
        raw: &VdeRemoteV1,
        request: vde_remote_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let mut guard = world.state.lock();

        match request {
            vde_remote_v1::Request::MoveBy { dx, dy } => {
                if !guard.is_shut() {
                    guard
                        .events
                        .push(DoorEvent::Input(RemoteInput::MoveBy { dx, dy }));
                }
            }

            vde_remote_v1::Request::Button { button, is_pressed } => {
                let pressed = is_pressed != 0;

                if pressed {
                    if !guard.is_shut() && !guard.held_buttons.contains(&button) {
                        guard.held_buttons.push(button);
                        guard.events.push(DoorEvent::Input(RemoteInput::Button {
                            code: button,
                            is_pressed: true,
                        }));
                    }
                } else if let Some(pos) = guard.held_buttons.iter().position(|b| *b == button) {
                    guard.held_buttons.remove(pos);
                    guard.events.push(DoorEvent::Input(RemoteInput::Button {
                        code: button,
                        is_pressed: false,
                    }));
                }
            }

            vde_remote_v1::Request::Scroll { dx, dy } => {
                if !guard.is_shut() {
                    guard
                        .events
                        .push(DoorEvent::Input(RemoteInput::Scroll { dx, dy }));
                }
            }

            vde_remote_v1::Request::ScrollEnds => {
                if !guard.is_shut() {
                    guard.events.push(DoorEvent::Input(RemoteInput::ScrollEnds));
                }
            }

            vde_remote_v1::Request::Key { code, is_pressed } => {
                let pressed = is_pressed != 0;

                if pressed {
                    if !guard.is_shut() && !guard.held_keys.contains(&code) {
                        guard.held_keys.push(code);
                        guard.events.push(DoorEvent::Input(RemoteInput::Key {
                            code,
                            is_pressed: true,
                        }));
                    }
                } else if let Some(pos) = guard.held_keys.iter().position(|k| *k == code) {
                    guard.held_keys.remove(pos);
                    guard.events.push(DoorEvent::Input(RemoteInput::Key {
                        code,
                        is_pressed: false,
                    }));
                }
            }

            vde_remote_v1::Request::Symbol { keysym, is_pressed } => {
                if !guard.is_shut() {
                    guard.events.push(DoorEvent::Input(RemoteInput::Symbol {
                        keysym,
                        is_pressed: is_pressed != 0,
                    }));
                }
            }

            vde_remote_v1::Request::LetGo => {
                guard.release_all();
                guard.events.push(DoorEvent::Input(RemoteInput::LetGo));
            }

            vde_remote_v1::Request::Destroy => {
                world.remotes.retain(|remote| remote != raw);
                guard.release_all();
            }

            _ => {}
        }
    }

    fn destroyed(world: &mut Self, _: ClientId, raw: &VdeRemoteV1, (): &()) {
        world.remotes.retain(|remote| remote != raw);
        world.state.lock().release_all();
    }
}

impl FakeCompositor {
    fn start() -> Self {
        let state = Arc::new(Mutex::new(DoorState::default()));
        let stalled = Arc::new(AtomicBool::new(false));
        let end_remotes = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));
        let (incoming_tx, incoming_rx) = mpsc::channel::<UnixStream>();

        let loop_state = Arc::clone(&state);
        let loop_stalled = Arc::clone(&stalled);
        let loop_end = Arc::clone(&end_remotes);
        let loop_stop = Arc::clone(&stop);

        let thread = thread::Builder::new()
            .name("test-remote-compositor".to_owned())
            .spawn(move || {
                let mut display: Display<ServerWorld> = Display::new().unwrap();

                display
                    .handle()
                    .create_global::<ServerWorld, VdeShellV1, ()>(1, ());

                let mut world = ServerWorld {
                    state: loop_state,
                    remotes: Vec::new(),
                };

                while !loop_stop.load(Ordering::Relaxed) {
                    while let Ok(stream) = incoming_rx.try_recv() {
                        let _ = display
                            .handle()
                            .insert_client(stream, Arc::new(GuestData(Arc::clone(&world.state))));
                    }

                    if loop_end.swap(false, Ordering::Relaxed) {
                        world.state.lock().release_all();

                        for remote in world.remotes.drain(..) {
                            remote.ended();
                        }

                        let _ = display.flush_clients();
                    }

                    if !loop_stalled.load(Ordering::Relaxed) {
                        let _ = display.dispatch_clients(&mut world);
                        let _ = display.flush_clients();
                    }

                    let backend = display.backend();
                    let poll_fd = backend.poll_fd();
                    let timeout = Timespec {
                        tv_sec: 0,
                        tv_nsec: 2_000_000,
                    };
                    let mut fds = [PollFd::new(&poll_fd, PollFlags::IN)];

                    let _ = poll(&mut fds, Some(&timeout));
                }
            })
            .unwrap();

        Self {
            state,
            stalled,
            end_remotes,
            stop,
            incoming_tx,
            thread: Some(thread),
        }
    }

    fn opener(&self) -> crate::steer::RemoteOpener {
        let tx = self.incoming_tx.clone();

        Arc::new(move |devices| {
            let (client_end, server_end) = UnixStream::pair().unwrap();

            tx.send(server_end).unwrap();
            Remote::over(client_end, devices)
        })
    }

    fn events(&self) -> Vec<DoorEvent> {
        self.state.lock().events.clone()
    }

    fn inputs(&self) -> Vec<RemoteInput> {
        self.state
            .lock()
            .events
            .iter()
            .filter_map(|event| match event {
                DoorEvent::Input(input) => Some(input.clone()),
                _ => None,
            })
            .collect()
    }

    fn clear_events(&self) {
        self.state.lock().events.clear();
    }

    fn set_locked(&self, locked: bool) {
        let mut guard = self.state.lock();

        guard.is_locked = locked;

        if locked {
            guard.release_all();
        }
    }

    fn set_asking(&self, asking: bool) {
        let mut guard = self.state.lock();

        guard.is_asking = asking;

        if asking {
            guard.release_all();
        }
    }

    fn set_stalled(&self, stalled: bool) {
        self.stalled.store(stalled, Ordering::Relaxed);
    }

    fn end_remotes(&self) {
        self.end_remotes.store(true, Ordering::Relaxed);
    }

    fn has_nothing_held(&self) -> bool {
        self.state.lock().has_nothing_held()
    }

    fn open_count(&self) -> u32 {
        self.state.lock().open_count
    }
}

impl Drop for FakeCompositor {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);

        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct SteerHarness {
    service: RunningService,
    door: DoorServer,
    compositor: FakeCompositor,
}

impl SteerHarness {
    fn start(
        scratch: &Scratch,
        steer_silence: Duration,
        steer_handoff: Duration,
        for_now_motion_max_age: Duration,
        for_now_discrete_max_age: Duration,
    ) -> Self {
        let compositor = FakeCompositor::start();
        let config = Config {
            state_folder: scratch.state(),
            downloads_folder: scratch.downloads(),
            computer_name: "Desk".to_owned(),
            port: 0,
            places: Some(vec![SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0)]),
            is_on_the_network: false,
            code_lives: Duration::from_secs(60),
            grace: Duration::from_millis(80),
            fresh_reconcile_grace: FRESH_RECONCILE_GRACE,
            disk_reserve: 1024 * 1024,
            room: Arc::new(|_| Ok(10 * 1024 * 1024 * 1024)),
            notices: Arc::new(QuietNotices),
            opener: Arc::new(|_| {}),
            clipboard: Arc::new(QuietClipboard),
            is_locked: Arc::new(|| false),
            remote_opener: compositor.opener(),
            steer_silence,
            steer_handoff,
            for_now_motion_max_age,
            for_now_discrete_max_age,
            media: MediaConfig::quiet(scratch.0.join("art")),
        };
        let service = RunningService::start(config).unwrap();
        let door = DoorServer::start(scratch.door(), Gate::SameUser, service.handle()).unwrap();

        Self {
            service,
            door,
            compositor,
        }
    }

    fn start_default(scratch: &Scratch) -> Self {
        Self::start(
            scratch,
            STEER_SILENCE,
            STEER_HANDOFF,
            FOR_NOW_MOTION_MAX_AGE,
            FOR_NOW_DISCRETE_MAX_AGE,
        )
    }

    fn client(&self) -> Client {
        Client::at(self.door.path())
    }

    fn assert_nothing_held(&self) {
        let (_, hub_clear) = self.service.handle().steer_state();

        assert!(hub_clear, "steer hub still holds state");
        assert!(
            self.compositor.has_nothing_held(),
            "compositor door still holds buttons or keys"
        );
    }
}

struct TestPhone {
    phone: Phone,
    events: Receiver<TetherEvent>,
    _store: Arc<MemoryStore>,
}

impl TestPhone {
    fn start(name: &str) -> Self {
        let store = Arc::new(MemoryStore::default());
        let (tx, rx) = mpsc::channel();
        let settings = TetherSettings {
            can: TetherPowers::all(),
            may: TetherPowers::all(),
            system: Text::cut("Android"),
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
            _store: store,
        }
    }

    fn key(&self) -> DeviceKey {
        DeviceKey(*self.phone.key().bytes())
    }

    fn wait_event(&self, matches: impl Fn(&TetherEvent) -> bool) -> TetherEvent {
        let deadline = Instant::now() + PATIENCE;

        while Instant::now() < deadline {
            let left = deadline.saturating_duration_since(Instant::now());

            if let Ok(event) = self
                .events
                .recv_timeout(left.min(Duration::from_millis(50)))
                && matches(&event)
            {
                return event;
            }
        }

        panic!("timed out waiting for expected phone event");
    }
}

fn wait_until(what: &str, mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + PATIENCE;

    while Instant::now() < deadline {
        if condition() {
            return;
        }

        thread::sleep(Duration::from_millis(10));
    }

    panic!("timed out waiting for: {what}");
}

fn pair_phone(harness: &SteerHarness, phone: &TestPhone) -> PublicKey {
    let code_shown = harness.client().show_code().unwrap();
    let mut parsed = Code::read(&code_shown.text).unwrap();
    let port = harness.service.handle().listening_port().unwrap();

    parsed.port = port;
    phone.phone.pair(parsed);

    let TetherEvent::Paired { other } =
        phone.wait_event(|event| matches!(event, TetherEvent::Paired { .. }))
    else {
        unreachable!();
    };

    wait_until("device near and introduced", || {
        harness
            .client()
            .state()
            .unwrap()
            .devices
            .iter()
            .any(|device| device.key == phone.key() && device.is_near && device.has_introduced)
    });

    other.key
}

fn allow_steer(harness: &SteerHarness, phone: &TestPhone, computer: &PublicKey, enabled: bool) {
    harness
        .client()
        .set_powers(
            phone.key(),
            Powers::DEFAULT_MAY.with(Power::Steer, enabled),
            false,
        )
        .unwrap();

    wait_until("phone sees steer allowance", || {
        phone
            .phone
            .known()
            .into_iter()
            .find(|known| known.key == *computer)
            .is_some_and(|known| known.allows.has(TetherPower::Steer) == enabled)
    });
}

#[test]
fn each_steering_word_is_played_in_order_and_door_opens_only_while_steering() {
    let scratch = Scratch::new("order");
    let harness = SteerHarness::start_default(&scratch);
    let phone = TestPhone::start("Pixel");

    let computer = pair_phone(&harness, &phone);

    assert_eq!(harness.compositor.open_count(), 0);

    allow_steer(&harness, &phone, &computer, true);

    assert_eq!(harness.compositor.open_count(), 0);

    phone
        .phone
        .tell(
            &computer,
            PointerMove {
                right: 512,
                down: -256,
            },
        )
        .unwrap();
    phone
        .phone
        .tell(
            &computer,
            PointerButton {
                button: LEFT,
                is_down: true,
            },
        )
        .unwrap();
    phone
        .phone
        .tell(
            &computer,
            PointerButton {
                button: LEFT,
                is_down: false,
            },
        )
        .unwrap();
    phone
        .phone
        .tell(
            &computer,
            Scroll {
                right: 128,
                down: 512,
                is_over: true,
            },
        )
        .unwrap();
    phone
        .phone
        .tell(
            &computer,
            KeyPress {
                key: KEY_A,
                is_down: true,
            },
        )
        .unwrap();
    phone
        .phone
        .tell(
            &computer,
            KeyPress {
                key: KEY_A,
                is_down: false,
            },
        )
        .unwrap();
    phone
        .phone
        .tell(
            &computer,
            Typed {
                text: Text::new("hi€").unwrap(),
            },
        )
        .unwrap();

    wait_until("all steering words played", || {
        harness.compositor.inputs().iter().any(|input| {
            matches!(
                input,
                RemoteInput::Symbol {
                    keysym: 0x0100_20ac,
                    is_pressed: false,
                }
            )
        })
    });

    assert_eq!(harness.compositor.open_count(), 1);

    let inputs = harness.compositor.inputs();
    let expected = [
        RemoteInput::MoveBy { dx: 2.0, dy: -1.0 },
        RemoteInput::Button {
            code: LEFT,
            is_pressed: true,
        },
        RemoteInput::Button {
            code: LEFT,
            is_pressed: false,
        },
        RemoteInput::Scroll { dx: 0.5, dy: 2.0 },
        RemoteInput::ScrollEnds,
        RemoteInput::Key {
            code: KEY_A,
            is_pressed: true,
        },
        RemoteInput::Key {
            code: KEY_A,
            is_pressed: false,
        },
        RemoteInput::Symbol {
            keysym: u32::from('h'),
            is_pressed: true,
        },
        RemoteInput::Symbol {
            keysym: u32::from('h'),
            is_pressed: false,
        },
        RemoteInput::Symbol {
            keysym: u32::from('i'),
            is_pressed: true,
        },
        RemoteInput::Symbol {
            keysym: u32::from('i'),
            is_pressed: false,
        },
        RemoteInput::Symbol {
            keysym: 0x0100_20ac,
            is_pressed: true,
        },
        RemoteInput::Symbol {
            keysym: 0x0100_20ac,
            is_pressed: false,
        },
    ];

    assert_eq!(inputs, expected);

    harness.assert_nothing_held();
}

#[test]
fn without_steer_right_nothing_opens_or_reaches_the_compositor() {
    let scratch = Scratch::new("no-right");
    let harness = SteerHarness::start_default(&scratch);
    let phone = TestPhone::start("Pixel");

    let computer = pair_phone(&harness, &phone);

    let device = harness
        .client()
        .state()
        .unwrap()
        .devices
        .into_iter()
        .find(|device| device.key == phone.key())
        .unwrap();

    assert!(!device.may.steer);
    assert!(
        phone
            .phone
            .tell(
                &computer,
                PointerMove {
                    right: 256,
                    down: 256,
                }
            )
            .is_err()
    );
    assert!(
        phone
            .phone
            .tell(
                &computer,
                PointerButton {
                    button: LEFT,
                    is_down: true,
                }
            )
            .is_err()
    );

    thread::sleep(Duration::from_millis(80));

    assert_eq!(harness.compositor.open_count(), 0);
    assert!(harness.compositor.events().is_empty());

    harness.assert_nothing_held();
}

#[test]
fn taking_steer_right_away_mid_drag_releases_held_button_and_closes_door() {
    let scratch = Scratch::new("revoke-mid-drag");
    let harness = SteerHarness::start_default(&scratch);
    let phone = TestPhone::start("Pixel");

    let computer = pair_phone(&harness, &phone);

    allow_steer(&harness, &phone, &computer, true);

    phone
        .phone
        .tell(
            &computer,
            PointerButton {
                button: LEFT,
                is_down: true,
            },
        )
        .unwrap();
    phone
        .phone
        .tell(
            &computer,
            PointerMove {
                right: 256,
                down: 0,
            },
        )
        .unwrap();

    wait_until("drag started at compositor", || {
        harness.compositor.inputs().contains(&RemoteInput::Button {
            code: LEFT,
            is_pressed: true,
        }) && harness
            .compositor
            .inputs()
            .contains(&RemoteInput::MoveBy { dx: 1.0, dy: 0.0 })
    });

    allow_steer(&harness, &phone, &computer, false);

    wait_until("door closed after revocation", || {
        harness.compositor.open_count() == 0
            && harness.compositor.inputs().contains(&RemoteInput::LetGo)
    });

    harness.assert_nothing_held();
}

#[test]
fn breaking_the_line_releases_held_buttons_and_modifiers_and_closes_door() {
    let scratch = Scratch::new("line-broken");
    let harness = SteerHarness::start_default(&scratch);
    let phone = TestPhone::start("Pixel");

    let computer = pair_phone(&harness, &phone);

    allow_steer(&harness, &phone, &computer, true);

    phone
        .phone
        .tell(
            &computer,
            PointerButton {
                button: LEFT,
                is_down: true,
            },
        )
        .unwrap();
    phone
        .phone
        .tell(
            &computer,
            KeyPress {
                key: KEY_LEFTSHIFT,
                is_down: true,
            },
        )
        .unwrap();

    wait_until("button and modifier held", || {
        let inputs = harness.compositor.inputs();

        inputs.contains(&RemoteInput::Button {
            code: LEFT,
            is_pressed: true,
        }) && inputs.contains(&RemoteInput::Key {
            code: KEY_LEFTSHIFT,
            is_pressed: true,
        })
    });

    phone.phone.stop();

    wait_until("door closed after disconnect", || {
        harness.compositor.open_count() == 0
            && harness.compositor.inputs().contains(&RemoteInput::LetGo)
    });

    harness.assert_nothing_held();
}

#[test]
fn falling_silent_releases_held_state_and_closes_door() {
    let scratch = Scratch::new("silence");
    let harness = SteerHarness::start(
        &scratch,
        Duration::from_millis(200),
        STEER_HANDOFF,
        FOR_NOW_MOTION_MAX_AGE,
        FOR_NOW_DISCRETE_MAX_AGE,
    );
    let phone = TestPhone::start("Pixel");

    let computer = pair_phone(&harness, &phone);

    allow_steer(&harness, &phone, &computer, true);

    phone
        .phone
        .tell(
            &computer,
            PointerButton {
                button: LEFT,
                is_down: true,
            },
        )
        .unwrap();
    phone
        .phone
        .tell(
            &computer,
            KeyPress {
                key: KEY_LEFTCTRL,
                is_down: true,
            },
        )
        .unwrap();

    wait_until("held at compositor", || {
        harness.compositor.inputs().contains(&RemoteInput::Key {
            code: KEY_LEFTCTRL,
            is_pressed: true,
        })
    });

    wait_until("released and door closed after silence", || {
        harness.compositor.open_count() == 0
            && harness.compositor.inputs().contains(&RemoteInput::LetGo)
    });

    harness.assert_nothing_held();
}

#[test]
fn a_flood_coalesces_movement_and_scroll_and_preserves_button_order() {
    let scratch = Scratch::new("flood");
    let harness = SteerHarness::start(
        &scratch,
        STEER_SILENCE,
        STEER_HANDOFF,
        Duration::from_secs(2),
        Duration::from_secs(2),
    );
    let phone = TestPhone::start("Pixel");

    let computer = pair_phone(&harness, &phone);

    allow_steer(&harness, &phone, &computer, true);

    phone
        .phone
        .tell(
            &computer,
            PointerMove {
                right: 256,
                down: 0,
            },
        )
        .unwrap();

    wait_until("door opened", || harness.compositor.open_count() == 1);

    harness.compositor.clear_events();
    harness.compositor.set_stalled(true);

    for _ in 0..200 {
        let _ = phone.phone.tell(
            &computer,
            PointerMove {
                right: 128,
                down: 64,
            },
        );
    }

    let _ = phone.phone.tell(
        &computer,
        PointerButton {
            button: LEFT,
            is_down: true,
        },
    );

    for _ in 0..50 {
        let _ = phone.phone.tell(
            &computer,
            Scroll {
                right: 0,
                down: 128,
                is_over: false,
            },
        );
    }

    let _ = phone.phone.tell(
        &computer,
        Scroll {
            right: 0,
            down: 0,
            is_over: true,
        },
    );
    let _ = phone.phone.tell(
        &computer,
        PointerButton {
            button: LEFT,
            is_down: false,
        },
    );

    thread::sleep(Duration::from_millis(120));
    harness.compositor.set_stalled(false);

    wait_until("button release played after flood", || {
        harness.compositor.inputs().contains(&RemoteInput::Button {
            code: LEFT,
            is_pressed: false,
        })
    });

    let inputs = harness.compositor.inputs();
    let move_count = inputs
        .iter()
        .filter(|input| matches!(input, RemoteInput::MoveBy { .. }))
        .count();
    let scroll_count = inputs
        .iter()
        .filter(|input| matches!(input, RemoteInput::Scroll { .. }))
        .count();
    let press_pos = inputs
        .iter()
        .position(|input| {
            *input
                == RemoteInput::Button {
                    code: LEFT,
                    is_pressed: true,
                }
        })
        .unwrap();
    let release_pos = inputs
        .iter()
        .position(|input| {
            *input
                == RemoteInput::Button {
                    code: LEFT,
                    is_pressed: false,
                }
        })
        .unwrap();
    let scroll_end_pos = inputs
        .iter()
        .position(|input| *input == RemoteInput::ScrollEnds)
        .unwrap();

    assert!(move_count < 200, "moves were not coalesced: {move_count}");
    assert!(
        scroll_count < 50,
        "scrolls were not coalesced: {scroll_count}"
    );
    assert!(press_pos < scroll_end_pos && scroll_end_pos < release_pos);

    harness.assert_nothing_held();
}

#[test]
fn lock_and_question_block_input_and_release_held_state_at_the_compositor_door() {
    for is_question in [false, true] {
        let scratch = Scratch::new(if is_question { "question" } else { "lock" });
        let harness = SteerHarness::start_default(&scratch);
        let phone = TestPhone::start("Pixel");

        let computer = pair_phone(&harness, &phone);

        allow_steer(&harness, &phone, &computer, true);

        phone
            .phone
            .tell(
                &computer,
                PointerButton {
                    button: LEFT,
                    is_down: true,
                },
            )
            .unwrap();

        wait_until("button held", || {
            harness.compositor.inputs().contains(&RemoteInput::Button {
                code: LEFT,
                is_pressed: true,
            })
        });

        if is_question {
            harness.compositor.set_asking(true);
        } else {
            harness.compositor.set_locked(true);
        }

        harness.compositor.clear_events();

        phone
            .phone
            .tell(
                &computer,
                PointerMove {
                    right: 512,
                    down: 512,
                },
            )
            .unwrap();
        phone
            .phone
            .tell(
                &computer,
                KeyPress {
                    key: KEY_A,
                    is_down: true,
                },
            )
            .unwrap();
        phone
            .phone
            .tell(
                &computer,
                KeyPress {
                    key: KEY_A,
                    is_down: false,
                },
            )
            .unwrap();
        phone
            .phone
            .tell(
                &computer,
                PointerButton {
                    button: LEFT,
                    is_down: false,
                },
            )
            .unwrap();

        thread::sleep(Duration::from_millis(80));

        assert!(harness.compositor.inputs().is_empty());
        assert!(harness.compositor.has_nothing_held());

        wait_until("hub cleared held state", || {
            harness.service.handle().steer_state().1
        });
        harness.assert_nothing_held();
    }
}

#[test]
fn person_ending_remote_control_from_the_desktop_stops_and_revokes_steer() {
    let scratch = Scratch::new("ended-by-person");
    let harness = SteerHarness::start_default(&scratch);
    let phone = TestPhone::start("Pixel");

    let computer = pair_phone(&harness, &phone);

    allow_steer(&harness, &phone, &computer, true);

    phone
        .phone
        .tell(
            &computer,
            PointerButton {
                button: LEFT,
                is_down: true,
            },
        )
        .unwrap();

    wait_until("button held", || {
        harness.compositor.inputs().contains(&RemoteInput::Button {
            code: LEFT,
            is_pressed: true,
        })
    });

    harness.compositor.end_remotes();

    wait_until("steer revoked in state", || {
        harness
            .client()
            .state()
            .unwrap()
            .devices
            .iter()
            .find(|device| device.key == phone.key())
            .is_some_and(|device| !device.may.steer)
    });
    wait_until("phone learns steer was revoked", || {
        phone
            .phone
            .known()
            .into_iter()
            .find(|known| known.key == computer)
            .is_some_and(|known| !known.allows.has(TetherPower::Steer))
    });
    wait_until("door closed", || harness.compositor.open_count() == 0);

    harness.assert_nothing_held();
}

#[test]
fn two_phones_at_once_keeps_first_steerer_until_idle_then_hands_off() {
    let scratch = Scratch::new("two-phones");
    let harness = SteerHarness::start(
        &scratch,
        STEER_SILENCE,
        Duration::from_millis(120),
        FOR_NOW_MOTION_MAX_AGE,
        FOR_NOW_DISCRETE_MAX_AGE,
    );
    let phone_a = TestPhone::start("Phone A");
    let phone_b = TestPhone::start("Phone B");

    let computer_a = pair_phone(&harness, &phone_a);
    let computer_b = pair_phone(&harness, &phone_b);

    allow_steer(&harness, &phone_a, &computer_a, true);
    allow_steer(&harness, &phone_b, &computer_b, true);

    phone_a
        .phone
        .tell(
            &computer_a,
            PointerButton {
                button: LEFT,
                is_down: true,
            },
        )
        .unwrap();

    wait_until("phone A holds button", || {
        harness.compositor.inputs().contains(&RemoteInput::Button {
            code: LEFT,
            is_pressed: true,
        })
    });

    phone_b
        .phone
        .tell(
            &computer_b,
            PointerButton {
                button: RIGHT,
                is_down: true,
            },
        )
        .unwrap();
    phone_b
        .phone
        .tell(
            &computer_b,
            PointerButton {
                button: RIGHT,
                is_down: false,
            },
        )
        .unwrap();

    thread::sleep(Duration::from_millis(60));

    assert!(
        !harness.compositor.inputs().contains(&RemoteInput::Button {
            code: RIGHT,
            is_pressed: true,
        }),
        "second phone interrupted active drag"
    );

    phone_a
        .phone
        .tell(
            &computer_a,
            PointerButton {
                button: LEFT,
                is_down: false,
            },
        )
        .unwrap();

    wait_until("phone A released button", || {
        harness.compositor.inputs().contains(&RemoteInput::Button {
            code: LEFT,
            is_pressed: false,
        })
    });

    thread::sleep(Duration::from_millis(160));

    phone_b
        .phone
        .tell(
            &computer_b,
            PointerButton {
                button: RIGHT,
                is_down: true,
            },
        )
        .unwrap();
    phone_b
        .phone
        .tell(
            &computer_b,
            PointerButton {
                button: RIGHT,
                is_down: false,
            },
        )
        .unwrap();

    wait_until("phone B took over after handoff", || {
        harness.compositor.inputs().contains(&RemoteInput::Button {
            code: RIGHT,
            is_pressed: false,
        })
    });

    assert_eq!(harness.compositor.open_count(), 1);

    harness.assert_nothing_held();
}

#[test]
fn forgetting_a_steering_phone_releases_held_state_and_closes_door() {
    let scratch = Scratch::new("forgotten");
    let harness = SteerHarness::start_default(&scratch);
    let phone = TestPhone::start("Pixel");

    let computer = pair_phone(&harness, &phone);

    allow_steer(&harness, &phone, &computer, true);

    phone
        .phone
        .tell(
            &computer,
            PointerButton {
                button: LEFT,
                is_down: true,
            },
        )
        .unwrap();
    phone
        .phone
        .tell(
            &computer,
            KeyPress {
                key: KEY_LEFTCTRL,
                is_down: true,
            },
        )
        .unwrap();

    wait_until("held at compositor", || {
        harness.compositor.inputs().contains(&RemoteInput::Key {
            code: KEY_LEFTCTRL,
            is_pressed: true,
        })
    });

    harness.client().forget(phone.key()).unwrap();

    wait_until("door closed after forgetting", || {
        harness.compositor.open_count() == 0
            && harness.compositor.inputs().contains(&RemoteInput::LetGo)
    });

    harness.assert_nothing_held();
}

#[test]
fn loopback_latency_from_phone_word_to_compositor_door_over_a_thousand_moves() {
    const SAMPLES: usize = 1000;

    let scratch = Scratch::new("latency");
    let harness = SteerHarness::start_default(&scratch);
    let phone = TestPhone::start("Pixel");

    let computer = pair_phone(&harness, &phone);

    allow_steer(&harness, &phone, &computer, true);

    phone
        .phone
        .tell(
            &computer,
            PointerMove {
                right: 256,
                down: 0,
            },
        )
        .unwrap();

    wait_until("door opened", || harness.compositor.open_count() == 1);
    harness.compositor.clear_events();

    phone
        .phone
        .tell(
            &computer,
            PointerMove {
                right: 512,
                down: 0,
            },
        )
        .unwrap();

    wait_until("warmed up", || {
        harness
            .compositor
            .inputs()
            .contains(&RemoteInput::MoveBy { dx: 2.0, dy: 0.0 })
    });
    harness.compositor.clear_events();

    let mut samples = Vec::with_capacity(SAMPLES);

    for step in 1..=SAMPLES as i32 {
        let expected_dx = f64::from(step + 2);
        let before_count = harness.compositor.state.lock().events.len();
        let started = Instant::now();

        phone
            .phone
            .tell(
                &computer,
                PointerMove {
                    right: (step + 2) * 256,
                    down: 0,
                },
            )
            .unwrap();

        loop {
            let arrived = {
                let guard = harness.compositor.state.lock();

                guard.events.len() > before_count
                    && guard.events[before_count..].iter().any(|event| {
                        matches!(event, DoorEvent::Input(RemoteInput::MoveBy { dx, .. }) if (*dx - expected_dx).abs() < 1e-6)
                    })
            };

            if arrived {
                break;
            }

            thread::yield_now();
        }

        samples.push(started.elapsed());
    }

    samples.sort_unstable();

    let median = samples[SAMPLES / 2];
    let p99 = samples[(SAMPLES * 99) / 100];
    let worst = *samples.last().unwrap();

    eprintln!(
        "steer loopback latency ({SAMPLES} moves): median={median:?} p99={p99:?} worst={worst:?}"
    );

    assert!(median < Duration::from_millis(20), "median={median:?}");

    harness.assert_nothing_held();
}

#[test]
fn revoking_or_disconnecting_while_another_phone_speaks_continuously_never_hangs() {
    let scratch = Scratch::new("no-hang");
    let harness = SteerHarness::start(
        &scratch,
        STEER_SILENCE,
        Duration::from_millis(10),
        FOR_NOW_MOTION_MAX_AGE,
        FOR_NOW_DISCRETE_MAX_AGE,
    );
    let phone_a = TestPhone::start("Speaker");
    let phone_b = TestPhone::start("Toggled");

    let computer_a = pair_phone(&harness, &phone_a);
    let computer_b = pair_phone(&harness, &phone_b);

    allow_steer(&harness, &phone_a, &computer_a, true);
    allow_steer(&harness, &phone_b, &computer_b, true);

    let stop_speaking = Arc::new(AtomicBool::new(false));
    let keep_going = Arc::clone(&stop_speaking);
    let speaker = thread::spawn(move || {
        while !keep_going.load(Ordering::Relaxed) {
            let _ = phone_a.phone.tell(
                &computer_a,
                PointerMove {
                    right: 128,
                    down: 0,
                },
            );

            thread::sleep(Duration::from_millis(1));
        }

        phone_a
    });

    wait_until("speaker opened door", || {
        harness.compositor.open_count() == 1
    });

    let started = Instant::now();

    for round in 0..20 {
        let enabled = round % 2 == 1;
        let step_start = Instant::now();

        harness
            .client()
            .set_powers(
                phone_b.key(),
                Powers::DEFAULT_MAY.with(Power::Steer, enabled),
                false,
            )
            .unwrap();

        assert!(
            step_start.elapsed() < Duration::from_secs(1),
            "set_powers stalled on round {round}"
        );
    }

    stop_speaking.store(true, Ordering::Relaxed);

    let phone_a = speaker.join().unwrap();
    let revoke_start = Instant::now();

    allow_steer(&harness, &phone_a, &computer_a, false);

    assert!(revoke_start.elapsed() < Duration::from_secs(1));
    assert!(started.elapsed() < Duration::from_secs(5));

    harness.assert_nothing_held();
}

#[test]
fn ended_by_person_never_reopens_door_while_phone_keeps_moving() {
    let scratch = Scratch::new("ended-continuous");
    let harness = SteerHarness::start_default(&scratch);
    let phone = TestPhone::start("Pixel");

    let computer = pair_phone(&harness, &phone);

    allow_steer(&harness, &phone, &computer, true);

    let stop = Arc::new(AtomicBool::new(false));
    let stop_flag = Arc::clone(&stop);
    let phone_key = phone.key();
    let mover = thread::spawn(move || {
        while !stop_flag.load(Ordering::Relaxed) {
            let _ = phone.phone.tell(
                &computer,
                PointerMove {
                    right: 256,
                    down: 0,
                },
            );

            thread::sleep(Duration::from_millis(2));
        }

        phone
    });

    wait_until("door opened", || harness.compositor.open_count() == 1);
    harness.compositor.end_remotes();

    wait_until("door closed after end_remotes", || {
        harness.compositor.open_count() == 0
    });

    harness.compositor.clear_events();
    thread::sleep(Duration::from_millis(120));

    assert_eq!(harness.compositor.open_count(), 0);
    assert!(
        !harness
            .compositor
            .events()
            .iter()
            .any(|event| matches!(event, DoorEvent::Opened(_) | DoorEvent::Input(_))),
        "door reopened or played input after Ended: {:?}",
        harness.compositor.events()
    );

    stop.store(true, Ordering::Relaxed);

    let _phone = mover.join().unwrap();

    wait_until("steer stays off in state", || {
        harness
            .client()
            .state()
            .unwrap()
            .devices
            .iter()
            .find(|device| device.key == phone_key)
            .is_some_and(|device| !device.may.steer)
    });
    harness.assert_nothing_held();
}

#[test]
fn large_correction_and_three_hundred_ms_stall_preserve_all_backspaces_and_typed_text() {
    const KEY_BACKSPACE: u32 = 14;

    let scratch = Scratch::new("correction-stall");
    let harness = SteerHarness::start_default(&scratch);
    let phone = TestPhone::start("Pixel");

    let computer = pair_phone(&harness, &phone);

    allow_steer(&harness, &phone, &computer, true);

    phone
        .phone
        .tell(
            &computer,
            PointerMove {
                right: 256,
                down: 0,
            },
        )
        .unwrap();

    wait_until("door opened", || harness.compositor.open_count() == 1);

    harness.compositor.clear_events();
    harness.compositor.set_stalled(true);

    for step in 0..128 {
        if step > 0 && step % 32 == 0 {
            thread::sleep(Duration::from_millis(25));
        }

        phone
            .phone
            .tell(
                &computer,
                KeyPress {
                    key: KEY_BACKSPACE,
                    is_down: true,
                },
            )
            .unwrap();
        phone
            .phone
            .tell(
                &computer,
                KeyPress {
                    key: KEY_BACKSPACE,
                    is_down: false,
                },
            )
            .unwrap();
    }

    phone
        .phone
        .tell(
            &computer,
            Typed {
                text: Text::new("replacement").unwrap(),
            },
        )
        .unwrap();

    thread::sleep(Duration::from_millis(300));
    harness.compositor.set_stalled(false);

    wait_until("replacement typed after 300 ms stall", || {
        harness.compositor.inputs().iter().any(|input| {
            matches!(
                input,
                RemoteInput::Symbol {
                    keysym,
                    is_pressed: false,
                } if *keysym == u32::from('t')
            )
        })
    });

    let inputs = harness.compositor.inputs();
    let backspace_downs = inputs
        .iter()
        .filter(|input| {
            matches!(
                input,
                RemoteInput::Key {
                    code: KEY_BACKSPACE,
                    is_pressed: true,
                }
            )
        })
        .count();
    let backspace_ups = inputs
        .iter()
        .filter(|input| {
            matches!(
                input,
                RemoteInput::Key {
                    code: KEY_BACKSPACE,
                    is_pressed: false,
                }
            )
        })
        .count();
    let typed: String = inputs
        .iter()
        .filter_map(|input| match input {
            RemoteInput::Symbol {
                keysym,
                is_pressed: true,
            } => char::from_u32(*keysym),
            _ => None,
        })
        .collect();
    let last_bs = inputs
        .iter()
        .rposition(|input| {
            matches!(
                input,
                RemoteInput::Key {
                    code: KEY_BACKSPACE,
                    is_pressed: false,
                }
            )
        })
        .unwrap();
    let first_sym = inputs
        .iter()
        .position(|input| matches!(input, RemoteInput::Symbol { .. }))
        .unwrap();

    assert_eq!(backspace_downs, 128);
    assert_eq!(backspace_ups, 128);
    assert_eq!(typed, "replacement");
    assert!(last_bs < first_sym);

    harness.assert_nothing_held();
}

#[test]
fn zero_move_keepalive_keeps_held_modifier_alive_past_silence_timeout() {
    let scratch = Scratch::new("modifier-keepalive");
    let harness = SteerHarness::start(
        &scratch,
        Duration::from_millis(180),
        STEER_HANDOFF,
        FOR_NOW_MOTION_MAX_AGE,
        FOR_NOW_DISCRETE_MAX_AGE,
    );
    let phone = TestPhone::start("Pixel");

    let computer = pair_phone(&harness, &phone);

    allow_steer(&harness, &phone, &computer, true);

    phone
        .phone
        .tell(
            &computer,
            KeyPress {
                key: KEY_LEFTCTRL,
                is_down: true,
            },
        )
        .unwrap();

    wait_until("ctrl held", || {
        harness.compositor.inputs().contains(&RemoteInput::Key {
            code: KEY_LEFTCTRL,
            is_pressed: true,
        })
    });

    for _ in 0..5 {
        thread::sleep(Duration::from_millis(70));
        phone
            .phone
            .tell(&computer, PointerMove { right: 0, down: 0 })
            .unwrap();
    }

    assert_eq!(harness.compositor.open_count(), 1);
    assert!(!harness.compositor.inputs().contains(&RemoteInput::LetGo));

    phone
        .phone
        .tell(
            &computer,
            KeyPress {
                key: KEY_LEFTCTRL,
                is_down: false,
            },
        )
        .unwrap();

    wait_until("ctrl released", || {
        harness.compositor.inputs().contains(&RemoteInput::Key {
            code: KEY_LEFTCTRL,
            is_pressed: false,
        })
    });
    harness.assert_nothing_held();
}
