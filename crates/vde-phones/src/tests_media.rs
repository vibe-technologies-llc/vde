use std::{
    collections::HashMap,
    env, fs,
    io::{self, BufRead, BufReader},
    net::{IpAddr, Ipv4Addr, SocketAddr},
    path::PathBuf,
    process::{self, Child, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{Receiver, channel},
    },
    thread,
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use vde_core::{Pixels, Size};
use vde_phones_client::{Client, DeviceKey, Gate, Power, Powers};
use vde_tether::{
    Code, Event as TetherEvent, Few, Phone, Power as TetherPower, Powers as TetherPowers,
    PublicKey, Settings as TetherSettings, Store, Text,
    words::{Call, Kind, PlayerCommand, PlayerOrder, Playing, PlayingEnded, PlayingState, Word},
};
use zbus::{
    Connection, OwnedObjectPath, OwnedVariant, Variant, block_on, connection::Builder,
    fdo::DBusProxy, interface, object_server::SignalEmitter,
};
use zeroize::Zeroizing;

use crate::{
    clipboard::ClipboardPort,
    door::DoorServer,
    media::{
        ExportedPlayerSpec, LocalPlayer, MOST_PHONE_PLAYERS_PER_DEVICE, MediaConfig, MediaHub,
        MediaPort, PHONE_BUS_PREFIX,
    },
    notices::QuietNotices,
    phone_notices::FRESH_RECONCILE_GRACE,
    service::{Config, RunningService},
    steer::{
        FOR_NOW_DISCRETE_MAX_AGE, FOR_NOW_MOTION_MAX_AGE, STEER_HANDOFF, STEER_SILENCE,
        default_remote_opener,
    },
};

const PATIENCE: Duration = Duration::from_secs(10);
const MPRIS_PATH: &str = "/org/mpris/MediaPlayer2";
const MPRIS_ROOT: &str = "org.mpris.MediaPlayer2";
const MPRIS_PLAYER: &str = "org.mpris.MediaPlayer2.Player";
const DBUS_PROPERTIES: &str = "org.freedesktop.DBus.Properties";

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        static COUNT: AtomicU64 = AtomicU64::new(0);

        let n = COUNT.fetch_add(1, Ordering::Relaxed);
        let folder = env::temp_dir().join(format!("vde-phones-media-{name}-{}-{n}", process::id()));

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

    fn art(&self) -> PathBuf {
        self.0.join("art")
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

struct PrivateBus {
    daemon: Child,
    address: String,
    folder: PathBuf,
}

impl PrivateBus {
    fn new(name: &str) -> Self {
        static COUNT: AtomicU64 = AtomicU64::new(0);

        let n = COUNT.fetch_add(1, Ordering::Relaxed);
        let folder = env::temp_dir().join(format!("vde-phones-bus-{name}-{}-{n}", process::id()));

        let _ = fs::remove_dir_all(&folder);

        fs::create_dir_all(&folder).unwrap();

        let mut daemon = Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--print-address"])
            .arg(format!("--address=unix:path={}/bus", folder.display()))
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut address = String::new();

        BufReader::new(daemon.stdout.take().unwrap())
            .read_line(&mut address)
            .unwrap();

        Self {
            daemon,
            address: address.trim().to_owned(),
            folder,
        }
    }

    fn joined(&self) -> Connection {
        block_on(Builder::address(self.address.as_str()).build()).unwrap()
    }
}

impl Drop for PrivateBus {
    fn drop(&mut self) {
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
        let _ = fs::remove_dir_all(&self.folder);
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

struct QuietClipboard;

impl ClipboardPort for QuietClipboard {
    fn set_text(&self, _: String) {}

    fn set_active(&self, _: bool) {}
}

struct MediaFixture {
    service: RunningService,
    door: DoorServer,
    bus: PrivateBus,
    locked: Arc<AtomicBool>,
    shows_at_lock: Arc<AtomicBool>,
}

impl MediaFixture {
    fn start(scratch: &Scratch, name: &str) -> Self {
        let bus = PrivateBus::new(name);
        let locked = Arc::new(AtomicBool::new(false));
        let shows_at_lock = Arc::new(AtomicBool::new(true));
        let is_locked = Arc::clone(&locked);
        let lock_media = Arc::clone(&shows_at_lock);

        let config = Config {
            state_folder: scratch.state(),
            downloads_folder: scratch.downloads(),
            computer_name: "Desk".to_owned(),
            port: 0,
            places: Some(vec![SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0)]),
            is_on_the_network: false,
            code_lives: Duration::from_secs(60),
            grace: Duration::from_millis(120),
            fresh_reconcile_grace: FRESH_RECONCILE_GRACE,
            disk_reserve: 1024 * 1024,
            room: Arc::new(|_| Ok(10 * 1024 * 1024 * 1024)),
            notices: Arc::new(QuietNotices),
            opener: Arc::new(|_| {}),
            clipboard: Arc::new(QuietClipboard),
            is_locked: Arc::new(move || is_locked.load(Ordering::Relaxed)),
            remote_opener: default_remote_opener(),
            steer_silence: STEER_SILENCE,
            steer_handoff: STEER_HANDOFF,
            for_now_motion_max_age: FOR_NOW_MOTION_MAX_AGE,
            for_now_discrete_max_age: FOR_NOW_DISCRETE_MAX_AGE,
            media: MediaConfig {
                bus_address: Some(bus.address.clone()),
                connect_bus: true,
                art_folder: scratch.art(),
                shows_what_plays_at_lock: Arc::new(move || lock_media.load(Ordering::Relaxed)),
                port: None,
            },
        };
        let service = RunningService::start(config).unwrap();
        let door = DoorServer::start(scratch.door(), Gate::SameUser, service.handle()).unwrap();

        Self {
            service,
            door,
            bus,
            locked,
            shows_at_lock,
        }
    }

    fn client(&self) -> Client {
        Client::at(self.door.path())
    }
}

struct PairedPhone {
    phone: Phone,
    events: Receiver<TetherEvent>,
    computer_key: PublicKey,
    device_key: DeviceKey,
}

fn pair_phone(fixture: &MediaFixture, name: &str) -> PairedPhone {
    let client = fixture.client();
    let shown = client.show_code().unwrap();
    let mut code = Code::read(&shown.text).unwrap();

    code.port = fixture.service.handle().listening_port().unwrap();

    let store = Arc::new(MemoryStore::default());
    let (tx, rx) = channel();

    let settings = TetherSettings {
        name: Text::cut(name),
        kind: Kind::Phone,
        system: Text::cut("Android"),
        version: Text::cut("0.1.0"),
        can: TetherPowers::all(),
        may: TetherPowers::all(),
        is_on_the_network: false,
        grace: Duration::from_millis(120),
        ..TetherSettings::new(name, Kind::Phone)
    };
    let phone = Phone::start(
        settings,
        store,
        Arc::new(move |event| {
            let _ = tx.send(event);
        }),
    )
    .unwrap();

    phone.pair(code);

    let computer_key = wait_for_event(&rx, |event| match event {
        TetherEvent::Paired { other } => Some(other.key),
        _ => None,
    });

    wait_until("device near", || {
        client
            .state()
            .ok()
            .and_then(|state| {
                state
                    .devices
                    .into_iter()
                    .find(|d| d.is_near && d.has_introduced)
            })
            .is_some()
    });

    let device_key = client
        .state()
        .unwrap()
        .devices
        .into_iter()
        .find(|d| d.is_near)
        .unwrap()
        .key;

    PairedPhone {
        phone,
        events: rx,
        computer_key,
        device_key,
    }
}

fn wait_until(what: &str, mut cond: impl FnMut() -> bool) {
    let deadline = Instant::now() + PATIENCE;

    while Instant::now() < deadline {
        if cond() {
            return;
        }

        thread::sleep(Duration::from_millis(20));
    }

    panic!("timed out waiting for {what}");
}

fn wait_for_event<T>(
    rx: &Receiver<TetherEvent>,
    mut pick: impl FnMut(TetherEvent) -> Option<T>,
) -> T {
    let deadline = Instant::now() + PATIENCE;

    while let Some(left) = deadline.checked_duration_since(Instant::now()) {
        match rx.recv_timeout(left) {
            Ok(event) => {
                if let Some(got) = pick(event) {
                    return got;
                }
            }

            Err(_) => break,
        }
    }

    panic!("timed out waiting for tether event");
}

fn mpris_phone_names(conn: &Connection) -> Vec<String> {
    block_on(async {
        DBusProxy::new(conn)
            .await
            .unwrap()
            .list_names()
            .await
            .unwrap()
            .into_iter()
            .map(|name| name.as_str().to_owned())
            .filter(|name| name.starts_with(PHONE_BUS_PREFIX))
            .collect()
    })
}

fn get_props(conn: &Connection, bus_name: &str, iface: &str) -> HashMap<String, OwnedVariant> {
    block_on(async {
        conn.call_method(
            Some(bus_name),
            MPRIS_PATH,
            Some(DBUS_PROPERTIES),
            "GetAll",
            &(iface,),
        )
        .await
        .unwrap()
        .body()
        .deserialize()
        .unwrap()
    })
}

fn sample_png() -> Vec<u8> {
    let pixels = Pixels {
        size: Size {
            width: 8,
            height: 8,
        },
        bytes: [0x44, 0x88, 0xcc, 0xff].repeat(64),
    };
    let mut out = Vec::new();

    vde_picture::write_a_png(&pixels, &mut out).unwrap();
    out
}

#[derive(Clone, Debug)]
struct MockLocalState {
    identity: String,
    status: String,
    title: String,
    artist: String,
    album: String,
    track_id: OwnedObjectPath,
    length_us: i64,
    position_us: i64,
    volume: f64,
    orders: Vec<String>,
}

struct MockRoot {
    state: Arc<Mutex<MockLocalState>>,
}

#[interface(name = "org.mpris.MediaPlayer2")]
impl MockRoot {
    #[zbus(property)]
    fn identity(&self) -> String {
        self.state.lock().identity.clone()
    }
}

struct MockPlayer {
    state: Arc<Mutex<MockLocalState>>,
}

#[interface(name = "org.mpris.MediaPlayer2.Player")]
impl MockPlayer {
    async fn play(&self, #[zbus(signal_emitter)] emitter: SignalEmitter<'_>) {
        {
            let mut st = self.state.lock();

            st.status = "Playing".to_owned();
            st.orders.push("play".to_owned());
        }

        let _ = self.playback_status_changed(&emitter).await;
    }

    async fn pause(&self, #[zbus(signal_emitter)] emitter: SignalEmitter<'_>) {
        {
            let mut st = self.state.lock();

            st.status = "Paused".to_owned();
            st.orders.push("pause".to_owned());
        }

        let _ = self.playback_status_changed(&emitter).await;
    }

    async fn play_pause(&self, #[zbus(signal_emitter)] emitter: SignalEmitter<'_>) {
        {
            let mut st = self.state.lock();

            st.status = if st.status == "Playing" {
                "Paused".to_owned()
            } else {
                "Playing".to_owned()
            };
            st.orders.push("play-pause".to_owned());
        }

        let _ = self.playback_status_changed(&emitter).await;
    }

    fn next(&self) {
        self.state.lock().orders.push("next".to_owned());
    }

    fn previous(&self) {
        self.state.lock().orders.push("previous".to_owned());
    }

    fn set_position(&self, track_id: OwnedObjectPath, pos: i64) {
        let mut st = self.state.lock();

        if st.track_id == track_id {
            st.position_us = pos;
            st.orders.push(format!("seek:{pos}"));
        }
    }

    #[zbus(property)]
    fn playback_status(&self) -> String {
        self.state.lock().status.clone()
    }

    #[zbus(property)]
    fn metadata(&self) -> HashMap<String, OwnedVariant> {
        let st = self.state.lock();
        let mut map = HashMap::new();

        map.insert(
            "mpris:trackid".to_owned(),
            Variant::from(st.track_id.clone()).try_to_owned().unwrap(),
        );
        map.insert(
            "xesam:title".to_owned(),
            Variant::from(st.title.clone()).try_to_owned().unwrap(),
        );
        map.insert(
            "xesam:artist".to_owned(),
            Variant::from(vec![st.artist.clone()])
                .try_to_owned()
                .unwrap(),
        );
        map.insert(
            "xesam:album".to_owned(),
            Variant::from(st.album.clone()).try_to_owned().unwrap(),
        );
        map.insert(
            "mpris:length".to_owned(),
            Variant::from(st.length_us).try_to_owned().unwrap(),
        );
        map
    }

    #[zbus(property)]
    fn position(&self) -> i64 {
        self.state.lock().position_us
    }

    #[zbus(property)]
    fn volume(&self) -> f64 {
        self.state.lock().volume
    }

    #[zbus(property)]
    fn set_volume(&self, volume: f64) {
        let mut st = self.state.lock();

        st.volume = volume;
        st.orders.push(format!("vol:{:.2}", volume));
    }

    #[zbus(property)]
    fn can_play(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_pause(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_go_next(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_go_previous(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_seek(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_control(&self) -> bool {
        true
    }
}

fn spawn_local_player(
    bus: &PrivateBus,
    bus_name: &str,
    identity: &str,
    status: &str,
    title: &str,
) -> (Connection, Arc<Mutex<MockLocalState>>) {
    let state = Arc::new(Mutex::new(MockLocalState {
        identity: identity.to_owned(),
        status: status.to_owned(),
        title: title.to_owned(),
        artist: "The Lantern Keepers".to_owned(),
        album: "Harbour Nights".to_owned(),
        track_id: OwnedObjectPath::try_from("/org/example/track/1").unwrap(),
        length_us: 240_000_000,
        position_us: 30_000_000,
        volume: 0.75,
        orders: Vec::new(),
    }));
    let conn = block_on(
        Builder::address(bus.address.as_str())
            .serve_at(
                MPRIS_PATH,
                MockRoot {
                    state: Arc::clone(&state),
                },
            )
            .serve_at(
                MPRIS_PATH,
                MockPlayer {
                    state: Arc::clone(&state),
                },
            )
            .name(bus_name)
            .build(),
    )
    .unwrap();

    (conn, state)
}

#[test]
fn phone_player_appears_on_mpris_with_art_is_steered_and_never_echoed_back() {
    let scratch = Scratch::new("phone-to-mpris");
    let fixture = MediaFixture::start(&scratch, "phone-to-mpris");
    let paired = pair_phone(&fixture, "Pixel 9");
    let inspector = fixture.bus.joined();

    let png = sample_png();
    let art_id = paired.phone.keep_picture(&png).unwrap();

    paired
        .phone
        .tell(
            &paired.computer_key,
            Playing {
                player: Text::new("com.spotify.music:default").unwrap(),
                name: Text::new("Spotify\u{202e}").unwrap(),
                state: PlayingState::Plays,
                title: Text::new("Evening\u{0007} Song").unwrap(),
                artist: Text::new("Ada").unwrap(),
                album: Text::new("Harbour").unwrap(),
                art: Some(art_id),
                position_ms: Some(45_000),
                position_age_ms: 0,
                length_ms: Some(200_000),
                volume_percent: Some(60),
                can: Few::new([
                    PlayerCommand::PlayOrPause,
                    PlayerCommand::Next,
                    PlayerCommand::SeekTo,
                ])
                .unwrap(),
            },
        )
        .unwrap();

    wait_until("phone MPRIS player appears", || {
        !mpris_phone_names(&inspector).is_empty()
    });

    let bus_name = mpris_phone_names(&inspector)[0].clone();
    let root = get_props(&inspector, &bus_name, MPRIS_ROOT);
    let identity: String = root
        .get("Identity")
        .unwrap()
        .try_clone()
        .unwrap()
        .try_into()
        .unwrap();

    assert_eq!(identity, "Spotify · Pixel 9");

    wait_until("phone MPRIS artUrl ready", || {
        let props = get_props(&inspector, &bus_name, MPRIS_PLAYER);
        let meta: HashMap<String, OwnedVariant> = props
            .get("Metadata")
            .unwrap()
            .try_clone()
            .unwrap()
            .try_into()
            .unwrap();

        meta.contains_key("mpris:artUrl")
    });

    let props = get_props(&inspector, &bus_name, MPRIS_PLAYER);
    let status: String = props
        .get("PlaybackStatus")
        .unwrap()
        .try_clone()
        .unwrap()
        .try_into()
        .unwrap();
    let meta: HashMap<String, OwnedVariant> = props
        .get("Metadata")
        .unwrap()
        .try_clone()
        .unwrap()
        .try_into()
        .unwrap();
    let title: String = meta
        .get("xesam:title")
        .unwrap()
        .try_clone()
        .unwrap()
        .try_into()
        .unwrap();
    let artist: Vec<String> = meta
        .get("xesam:artist")
        .unwrap()
        .try_clone()
        .unwrap()
        .try_into()
        .unwrap();
    let album: String = meta
        .get("xesam:album")
        .unwrap()
        .try_clone()
        .unwrap()
        .try_into()
        .unwrap();
    let length: i64 = meta
        .get("mpris:length")
        .unwrap()
        .try_clone()
        .unwrap()
        .try_into()
        .unwrap();
    let art_url: String = meta
        .get("mpris:artUrl")
        .unwrap()
        .try_clone()
        .unwrap()
        .try_into()
        .unwrap();
    let track_id: OwnedObjectPath = meta
        .get("mpris:trackid")
        .unwrap()
        .try_clone()
        .unwrap()
        .try_into()
        .unwrap();

    assert_eq!(status, "Playing");
    assert_eq!(title, "Evening Song");
    assert_eq!(artist, vec!["Ada".to_owned()]);
    assert_eq!(album, "Harbour");
    assert_eq!(length, 200_000_000);
    assert!(art_url.starts_with("file://"));

    let art_file = PathBuf::from(art_url.strip_prefix("file://").unwrap());

    assert!(art_file.exists());

    block_on(inspector.call_method(
        Some(bus_name.as_str()),
        MPRIS_PATH,
        Some(MPRIS_PLAYER),
        "PlayPause",
        &(),
    ))
    .unwrap();

    let order = wait_for_event(&paired.events, |event| match event {
        TetherEvent::Told {
            word: Word::PlayerOrder(order),
            ..
        } => Some(order),
        _ => None,
    });

    assert_eq!(order.player.as_str(), "com.spotify.music:default");
    assert_eq!(order.command, PlayerCommand::PlayOrPause);

    block_on(inspector.call_method(
        Some(bus_name.as_str()),
        MPRIS_PATH,
        Some(MPRIS_PLAYER),
        "SetPosition",
        &(track_id, 90_000_000_i64),
    ))
    .unwrap();

    let seek_order = wait_for_event(&paired.events, |event| match event {
        TetherEvent::Told {
            word: Word::PlayerOrder(order),
            ..
        } => Some(order),
        _ => None,
    });

    assert_eq!(seek_order.command, PlayerCommand::SeekTo);
    assert_eq!(seek_order.value, Some(90_000));

    thread::sleep(Duration::from_millis(200));

    while let Ok(event) = paired.events.try_recv() {
        if let TetherEvent::Told {
            word: Word::Playing(echoed),
            ..
        } = event
        {
            assert!(
                !echoed.player.as_str().starts_with(PHONE_BUS_PREFIX),
                "phone player was echoed back: {}",
                echoed.player.as_str()
            );
        }
    }

    paired
        .phone
        .tell(
            &paired.computer_key,
            PlayingEnded {
                player: Text::new("com.spotify.music:default").unwrap(),
            },
        )
        .unwrap();

    wait_until("phone MPRIS player removed on PlayingEnded", || {
        mpris_phone_names(&inspector).is_empty()
    });

    paired.phone.stop();
    fixture.service.stop();

    assert!(!art_file.exists());
    assert!(!scratch.art().exists());
}

#[test]
fn revoking_show_playing_or_line_break_ends_phone_mpris_player() {
    let scratch = Scratch::new("revoke-and-away");
    let fixture = MediaFixture::start(&scratch, "revoke-and-away");
    let paired = pair_phone(&fixture, "Pixel 9");
    let inspector = fixture.bus.joined();
    let client = fixture.client();

    let send_song = |phone: &Phone, key: &PublicKey| {
        phone
            .tell(
                key,
                Playing {
                    player: Text::new("com.music:1").unwrap(),
                    name: Text::new("Music").unwrap(),
                    state: PlayingState::Plays,
                    title: Text::new("Track").unwrap(),
                    artist: Text::new("Artist").unwrap(),
                    album: Text::new("").unwrap(),
                    art: None,
                    position_ms: Some(1_000),
                    position_age_ms: 0,
                    length_ms: Some(60_000),
                    volume_percent: None,
                    can: Few::new([PlayerCommand::PlayOrPause]).unwrap(),
                },
            )
            .unwrap();
    };

    send_song(&paired.phone, &paired.computer_key);

    wait_until("phone player appears", || {
        !mpris_phone_names(&inspector).is_empty()
    });

    client
        .set_powers(
            paired.device_key,
            Powers::DEFAULT_MAY.with(Power::ShowPlaying, false),
            false,
        )
        .unwrap();

    wait_until("phone player removed on power revoke", || {
        mpris_phone_names(&inspector).is_empty()
    });

    client
        .set_powers(paired.device_key, Powers::DEFAULT_MAY, false)
        .unwrap();

    wait_until("phone hears ShowPlaying restored", || {
        paired
            .phone
            .known()
            .into_iter()
            .any(|k| k.allows.has(TetherPower::ShowPlaying))
    });

    send_song(&paired.phone, &paired.computer_key);

    wait_until("phone player reappears", || {
        !mpris_phone_names(&inspector).is_empty()
    });

    paired.phone.stop();

    wait_until("phone player removed after line break grace", || {
        mpris_phone_names(&inspector).is_empty()
    });
}

#[test]
fn local_player_reaches_phone_is_steered_and_respects_lock_setting() {
    let scratch = Scratch::new("local-to-phone");
    let fixture = MediaFixture::start(&scratch, "local-to-phone");
    let paired = pair_phone(&fixture, "Pixel 9");
    let (_local_conn, local_state) = spawn_local_player(
        &fixture.bus,
        "org.mpris.MediaPlayer2.tidepool",
        "Tidepool",
        "Playing",
        "Harbour Lights",
    );

    let playing = wait_for_event(&paired.events, |event| match event {
        TetherEvent::Told {
            word: Word::Playing(p),
            ..
        } if p.player.as_str() == "org.mpris.MediaPlayer2.tidepool" => Some(p),
        _ => None,
    });

    assert_eq!(playing.name.as_str(), "Tidepool");
    assert_eq!(playing.title.as_str(), "Harbour Lights");
    assert_eq!(playing.state, PlayingState::Plays);

    paired
        .phone
        .tell(
            &paired.computer_key,
            PlayerOrder {
                player: Text::new("org.mpris.MediaPlayer2.tidepool").unwrap(),
                command: PlayerCommand::Next,
                value: None,
            },
        )
        .unwrap();

    wait_until("local player received Next order", || {
        local_state.lock().orders.iter().any(|o| o == "next")
    });

    fixture.shows_at_lock.store(false, Ordering::Relaxed);
    fixture.locked.store(true, Ordering::Relaxed);
    fixture.service.handle().screen_locked(true);

    let ended = wait_for_event(&paired.events, |event| match event {
        TetherEvent::Told {
            word: Word::PlayingEnded(e),
            ..
        } if e.player.as_str() == "org.mpris.MediaPlayer2.tidepool" => Some(e),
        _ => None,
    });

    assert_eq!(ended.player.as_str(), "org.mpris.MediaPlayer2.tidepool");

    fixture.locked.store(false, Ordering::Relaxed);
    fixture.service.handle().screen_locked(false);

    let restored = wait_for_event(&paired.events, |event| match event {
        TetherEvent::Told {
            word: Word::Playing(p),
            ..
        } if p.player.as_str() == "org.mpris.MediaPlayer2.tidepool" => Some(p),
        _ => None,
    });

    assert_eq!(restored.title.as_str(), "Harbour Lights");

    paired.phone.stop();
}

#[test]
fn flood_of_playing_words_from_phone_is_bounded_and_holds_up_nothing() {
    let scratch = Scratch::new("flood");
    let fixture = MediaFixture::start(&scratch, "flood");
    let paired = pair_phone(&fixture, "Bad Phone");
    let inspector = fixture.bus.joined();
    let client = fixture.client();

    for idx in 0..80_u32 {
        let _ = paired.phone.tell(
            &paired.computer_key,
            Playing {
                player: Text::new(format!("bad.app:{idx}")).unwrap(),
                name: Text::new("Spam").unwrap(),
                state: PlayingState::Plays,
                title: Text::new(format!("Track {idx}")).unwrap(),
                artist: Text::new("Spammer").unwrap(),
                album: Text::new("").unwrap(),
                art: None,
                position_ms: Some(u64::from(idx) * 1000),
                position_age_ms: 0,
                length_ms: Some(120_000),
                volume_percent: None,
                can: Few::default(),
            },
        );
    }

    let state = client.state().unwrap();

    assert_eq!(state.devices.len(), 1);

    thread::sleep(Duration::from_millis(250));

    let exported = mpris_phone_names(&inspector);

    assert!(
        exported.len() <= MOST_PHONE_PLAYERS_PER_DEVICE,
        "exported {} players, exceeding bound {}",
        exported.len(),
        MOST_PHONE_PLAYERS_PER_DEVICE
    );

    paired.phone.stop();
}

#[test]
fn call_pauses_playing_local_media_and_resumes_only_when_untouched() {
    let scratch = Scratch::new("call-pause-resume");
    let fixture = MediaFixture::start(&scratch, "call-pause-resume");
    let paired = pair_phone(&fixture, "Pixel 9");
    let (_conn_a, state_a) = spawn_local_player(
        &fixture.bus,
        "org.mpris.MediaPlayer2.player_a",
        "Player A",
        "Playing",
        "Song A",
    );
    let (_conn_b, state_b) = spawn_local_player(
        &fixture.bus,
        "org.mpris.MediaPlayer2.player_b",
        "Player B",
        "Paused",
        "Song B",
    );

    wait_for_event(&paired.events, |event| match event {
        TetherEvent::Told {
            word: Word::Playing(p),
            ..
        } if p.player.as_str() == "org.mpris.MediaPlayer2.player_a" => Some(()),
        _ => None,
    });

    paired
        .phone
        .tell(&paired.computer_key, Call { is_on: true })
        .unwrap();

    wait_until("player A paused for call", || {
        state_a.lock().status == "Paused"
    });

    assert_eq!(state_b.lock().orders, Vec::<String>::new());

    paired
        .phone
        .tell(&paired.computer_key, Call { is_on: false })
        .unwrap();

    wait_until("player A resumed after call", || {
        state_a.lock().status == "Playing"
    });

    assert_eq!(state_b.lock().status, "Paused");
    assert_eq!(state_b.lock().orders, Vec::<String>::new());

    paired.phone.stop();
}

#[test]
fn call_does_not_resume_if_person_touched_player_during_call() {
    let scratch = Scratch::new("call-touched");
    let fixture = MediaFixture::start(&scratch, "call-touched");
    let paired = pair_phone(&fixture, "Pixel 9");
    let (conn_a, state_a) = spawn_local_player(
        &fixture.bus,
        "org.mpris.MediaPlayer2.player_touched",
        "Touched",
        "Playing",
        "Song A",
    );

    wait_for_event(&paired.events, |event| match event {
        TetherEvent::Told {
            word: Word::Playing(p),
            ..
        } if p.player.as_str() == "org.mpris.MediaPlayer2.player_touched" => Some(()),
        _ => None,
    });

    paired
        .phone
        .tell(&paired.computer_key, Call { is_on: true })
        .unwrap();

    wait_until("paused for call", || state_a.lock().status == "Paused");

    thread::sleep(Duration::from_millis(120));

    let inspector = fixture.bus.joined();

    block_on(inspector.call_method(
        Some("org.mpris.MediaPlayer2.player_touched"),
        MPRIS_PATH,
        Some(MPRIS_PLAYER),
        "Play",
        &(),
    ))
    .unwrap();

    wait_until("person resumed player", || {
        state_a.lock().status == "Playing"
    });

    thread::sleep(Duration::from_millis(120));

    block_on(inspector.call_method(
        Some("org.mpris.MediaPlayer2.player_touched"),
        MPRIS_PATH,
        Some(MPRIS_PLAYER),
        "Pause",
        &(),
    ))
    .unwrap();

    wait_until("person paused player again", || {
        state_a.lock().status == "Paused"
    });

    thread::sleep(Duration::from_millis(120));

    paired
        .phone
        .tell(&paired.computer_key, Call { is_on: false })
        .unwrap();

    thread::sleep(Duration::from_millis(250));

    assert_eq!(state_a.lock().status, "Paused");

    drop(conn_a);
    paired.phone.stop();
}

#[test]
fn line_lost_during_call_clears_call_state_without_resuming() {
    let scratch = Scratch::new("call-line-lost");
    let fixture = MediaFixture::start(&scratch, "call-line-lost");
    let paired = pair_phone(&fixture, "Pixel 9");
    let (_conn_a, state_a) = spawn_local_player(
        &fixture.bus,
        "org.mpris.MediaPlayer2.player_lost",
        "Lost",
        "Playing",
        "Song A",
    );

    wait_for_event(&paired.events, |event| match event {
        TetherEvent::Told {
            word: Word::Playing(p),
            ..
        } if p.player.as_str() == "org.mpris.MediaPlayer2.player_lost" => Some(()),
        _ => None,
    });

    paired
        .phone
        .tell(&paired.computer_key, Call { is_on: true })
        .unwrap();

    wait_until("paused for call", || state_a.lock().status == "Paused");

    paired.phone.stop();

    wait_until("device away", || {
        fixture
            .client()
            .state()
            .unwrap()
            .devices
            .iter()
            .all(|d| !d.is_near)
    });

    thread::sleep(Duration::from_millis(200));

    assert_eq!(state_a.lock().status, "Paused");
}

#[test]
fn older_store_without_media_defaults_enables_media_and_call_powers_once() {
    let scratch = Scratch::new("store-migration");
    let device_key = {
        let fixture = MediaFixture::start(&scratch, "store-migration-1");
        let paired = pair_phone(&fixture, "Pixel 9");
        let client = fixture.client();

        client
            .set_powers(
                paired.device_key,
                Powers::DEFAULT_MAY
                    .with(Power::ShowPlaying, false)
                    .with(Power::ControlPlaying, false)
                    .with(Power::PauseForCalls, false),
                false,
            )
            .unwrap();

        let key = paired.device_key;

        paired.phone.stop();
        fixture.service.stop();
        key
    };

    let state_path = scratch.state().join("state.json");
    let older_json = format!(
        r#"{{"version":1,"devices":{{"{device_key}":{{"nickname":null,"sends_clipboard":false,"accepted_files":false,"steer_revoked":false}}}},"pending_links":[],"pending_transfers":[]}}"#
    );

    fs::write(&state_path, older_json).unwrap();

    let fixture = MediaFixture::start(&scratch, "store-migration-2");
    let state = fixture.client().state().unwrap();
    let device = state
        .devices
        .into_iter()
        .find(|d| d.key == device_key)
        .unwrap();

    assert!(device.may.show_playing);
    assert!(device.may.control_playing);
    assert!(device.may.pause_for_calls);

    fixture
        .client()
        .set_powers(
            device_key,
            device.may.with(Power::PauseForCalls, false),
            false,
        )
        .unwrap();
    fixture.service.stop();

    let fixture = MediaFixture::start(&scratch, "store-migration-3");
    let state = fixture.client().state().unwrap();
    let device = state
        .devices
        .into_iter()
        .find(|d| d.key == device_key)
        .unwrap();

    assert!(device.may.show_playing);
    assert!(device.may.control_playing);
    assert!(!device.may.pause_for_calls);

    fixture.service.stop();
}

#[derive(Default)]
struct OrdersSeen(Mutex<Vec<String>>);

impl MediaPort for OrdersSeen {
    fn set_watching_local(&self, _active: bool) {}

    fn upsert_phone_player(&self, _device: DeviceKey, _player: String, _spec: ExportedPlayerSpec) {}

    fn remove_phone_player(&self, _device: DeviceKey, _player: &str) {}

    fn clear_phone_players(&self, _device: DeviceKey) {}

    fn order_local_player(
        &self,
        bus_name: String,
        _command: PlayerCommand,
        _value: Option<u64>,
        _track_id: Option<String>,
    ) {
        self.0.lock().push(bus_name);
    }

    fn stop(&self) {}
}

fn resting_player(bus_name: &str) -> LocalPlayer {
    LocalPlayer {
        bus_name: bus_name.to_owned(),
        identity: "Tidepool".to_owned(),
        state: PlayingState::Rests,
        title: "Harbour Lights".to_owned(),
        artist: String::new(),
        album: String::new(),
        track_id: None,
        art_path: None,
        position_ms: None,
        length_ms: None,
        volume_percent: None,
        can_play: true,
        can_pause: true,
        can_next: false,
        can_previous: false,
        can_seek: false,
        can_control: true,
        observed_at: Instant::now(),
    }
}

#[test]
fn an_order_reaches_no_name_on_the_bus_that_is_not_a_watched_player() {
    const WATCHED: &str = "org.mpris.MediaPlayer2.tidepool";

    let scratch = Scratch::new("order-names");
    let seen = Arc::new(OrdersSeen::default());
    let port: Arc<dyn MediaPort> = Arc::clone(&seen) as Arc<dyn MediaPort>;

    let mut hub = MediaHub::new(port, scratch.0.join("art"), Arc::new(|_| {}));

    hub.on_local_players(
        vec![resting_player(WATCHED)],
        &[],
        false,
        Instant::now(),
        &mut |_, _| {},
    );

    for name in [
        "org.example.Service",
        "org.mpris.MediaPlayer2.gone",
        WATCHED,
    ] {
        hub.handle_player_order_from_phone(PlayerOrder {
            player: Text::new(name).unwrap(),
            command: PlayerCommand::Play,
            value: None,
        });
    }

    assert_eq!(*seen.0.lock(), [WATCHED]);
}
