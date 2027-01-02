use std::{
    collections::{HashMap, HashSet, VecDeque},
    env,
    fs::{self, DirBuilder, OpenOptions},
    future::poll_fn,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Component, Path, PathBuf},
    pin::Pin,
    process,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc::{self, SyncSender, TrySendError},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant, SystemTime},
};

use futures_core::Stream;
use parking_lot::{Condvar, Mutex};
use vde_phones_client::DeviceKey;
use vde_tether::{
    Few, PictureId, Text,
    words::{
        LARGEST_PICTURE, PlayerCommand, PlayerOrder, Playing, PlayingEnded, PlayingState, Word,
    },
};
use zbus::{
    Connection, MatchRule, Message, MessageStream, OwnedObjectPath, OwnedVariant, Variant,
    block_on,
    connection::Builder,
    fdo::DBusProxy,
    interface,
    message::{Flags, Type},
    object_server::SignalEmitter,
};

use crate::clean::clean_text;

pub const PHONE_BUS_PREFIX: &str = "org.mpris.MediaPlayer2.vde_phone_";
pub const MOST_PHONE_PLAYERS_PER_DEVICE: usize = 8;
pub const MOST_LOCAL_PLAYERS: usize = 4;
pub const MEDIA_RATE_WINDOW: Duration = Duration::from_secs(10);
pub const MOST_MEDIA_UPDATES_PER_WINDOW: usize = 40;
pub const LOCAL_SEND_INTERVAL: Duration = Duration::from_secs(1);
pub const MAX_ART_SIDE: u32 = 256;
pub const MOST_CACHED_ART: usize = 32;
pub const MOST_PENDING_ART_DECODES: usize = 8;

const MPRIS_PREFIX: &str = "org.mpris.MediaPlayer2.";
const MPRIS_PATH: &str = "/org/mpris/MediaPlayer2";
const MPRIS_ROOT: &str = "org.mpris.MediaPlayer2";
const MPRIS_PLAYER: &str = "org.mpris.MediaPlayer2.Player";
const DBUS_PROPERTIES: &str = "org.freedesktop.DBus.Properties";
const NO_TRACK: &str = "/org/mpris/MediaPlayer2/TrackList/NoTrack";

const LONGEST_PLAYER_APP: usize = 64;
const LONGEST_TITLE: usize = 160;
const LONGEST_ARTIST: usize = 160;
const LONGEST_ALBUM: usize = 160;
const POSITION_DRIFT_TOLERANCE_MS: u64 = 2_000;
const METHOD_TIMEOUT: Duration = Duration::from_secs(2);
const WATCH_SETTLE: Duration = Duration::from_millis(50);
const MOST_LOCAL_ART_FILE_BYTES: u64 = 16 << 20;
const FOLDER_MODE: u32 = 0o700;
const FILE_MODE: u32 = 0o600;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MediaEvent {
    PhoneOrder {
        device: DeviceKey,
        player: String,
        command: PlayerCommand,
        value: Option<u64>,
    },
    LocalPlayers(Vec<LocalPlayer>),
    PhoneArtReady {
        id: PictureId,
        path: Option<PathBuf>,
    },
    LocalArtReady {
        source: LocalArtKey,
        bytes: Option<Arc<[u8]>>,
    },
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct LocalArtKey {
    pub path: PathBuf,
    pub len: u64,
    pub modified: Option<SystemTime>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalPlayer {
    pub bus_name: String,
    pub identity: String,
    pub state: PlayingState,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub track_id: Option<String>,
    pub art_path: Option<PathBuf>,
    pub position_ms: Option<u64>,
    pub length_ms: Option<u64>,
    pub volume_percent: Option<u8>,
    pub can_play: bool,
    pub can_pause: bool,
    pub can_next: bool,
    pub can_previous: bool,
    pub can_seek: bool,
    pub can_control: bool,
    pub observed_at: Instant,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportedPlayerSpec {
    pub identity: String,
    pub state: PlayingState,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub art_url: Option<String>,
    pub position_ms: Option<u64>,
    pub position_at: Instant,
    pub length_ms: Option<u64>,
    pub volume_percent: Option<u8>,
    pub can: Vec<PlayerCommand>,
    pub allows_control: bool,
}

#[derive(Clone)]
pub struct MediaConfig {
    pub bus_address: Option<String>,
    pub connect_bus: bool,
    pub art_folder: PathBuf,
    pub shows_what_plays_at_lock: Arc<dyn Fn() -> bool + Send + Sync>,
    pub port: Option<Arc<dyn MediaPort>>,
}

impl MediaConfig {
    pub fn for_session() -> Self {
        Self {
            bus_address: None,
            connect_bus: true,
            art_folder: default_art_folder(),
            shows_what_plays_at_lock: Arc::new(|| {
                vde_config::Settings::load().map_or(true, |settings| settings.rest.shows_what_plays)
            }),
            port: None,
        }
    }

    #[cfg(test)]
    pub fn quiet(art_folder: PathBuf) -> Self {
        Self {
            bus_address: None,
            connect_bus: false,
            art_folder,
            shows_what_plays_at_lock: Arc::new(|| true),
            port: Some(Arc::new(QuietMediaPort)),
        }
    }
}

pub type OnMediaEvent = Arc<dyn Fn(MediaEvent) + Send + Sync>;

pub trait MediaPort: Send + Sync {
    fn set_watching_local(&self, active: bool);

    fn upsert_phone_player(&self, device: DeviceKey, player: String, spec: ExportedPlayerSpec);

    fn remove_phone_player(&self, device: DeviceKey, player: &str);

    fn clear_phone_players(&self, device: DeviceKey);

    fn order_local_player(
        &self,
        bus_name: String,
        command: PlayerCommand,
        value: Option<u64>,
        track_id: Option<String>,
    );

    fn stop(&self);
}

pub struct QuietMediaPort;

impl MediaPort for QuietMediaPort {
    fn set_watching_local(&self, _active: bool) {}

    fn upsert_phone_player(&self, _device: DeviceKey, _player: String, _spec: ExportedPlayerSpec) {}

    fn remove_phone_player(&self, _device: DeviceKey, _player: &str) {}

    fn clear_phone_players(&self, _device: DeviceKey) {}

    fn order_local_player(
        &self,
        _bus_name: String,
        _command: PlayerCommand,
        _value: Option<u64>,
        _track_id: Option<String>,
    ) {
    }

    fn stop(&self) {}
}

enum BusOp {
    WatchLocal(bool),
    UpsertPhone {
        device: DeviceKey,
        player: String,
        spec: ExportedPlayerSpec,
    },
    RemovePhone {
        device: DeviceKey,
        player: String,
    },
    ClearPhone {
        device: DeviceKey,
    },
    OrderLocal {
        bus_name: String,
        command: PlayerCommand,
        value: Option<u64>,
        track_id: Option<String>,
    },
    RefreshLocal,
}

#[derive(Default)]
struct BusQueue {
    watch_local: Option<bool>,
    phone_ops: HashMap<(DeviceKey, String), Option<ExportedPlayerSpec>>,
    clear_devices: HashSet<DeviceKey>,
    local_orders: VecDeque<(String, PlayerCommand, Option<u64>, Option<String>)>,
    refresh_local: bool,
    stopped: bool,
}

pub struct BusMediaPort {
    queue: Arc<(Mutex<BusQueue>, Condvar)>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

impl BusMediaPort {
    pub fn connect(address: Option<String>, on_event: OnMediaEvent) -> Arc<Self> {
        let queue = Arc::new((Mutex::new(BusQueue::default()), Condvar::new()));
        let worker_queue = Arc::clone(&queue);

        let handle = thread::Builder::new()
            .name("vde-phones-media-bus".to_owned())
            .spawn(move || {
                media_bus_worker(address, worker_queue, on_event);
            })
            .ok();

        Arc::new(Self {
            queue,
            worker: Mutex::new(handle),
        })
    }
}

impl MediaPort for BusMediaPort {
    fn set_watching_local(&self, active: bool) {
        let (lock, wake) = &*self.queue;
        let mut queue = lock.lock();

        if queue.stopped {
            return;
        }

        queue.watch_local = Some(active);
        wake.notify_all();
    }

    fn upsert_phone_player(&self, device: DeviceKey, player: String, spec: ExportedPlayerSpec) {
        let (lock, wake) = &*self.queue;
        let mut queue = lock.lock();

        if queue.stopped {
            return;
        }

        queue.phone_ops.insert((device, player), Some(spec));
        wake.notify_all();
    }

    fn remove_phone_player(&self, device: DeviceKey, player: &str) {
        let (lock, wake) = &*self.queue;
        let mut queue = lock.lock();

        if queue.stopped {
            return;
        }

        queue.phone_ops.insert((device, player.to_owned()), None);
        wake.notify_all();
    }

    fn clear_phone_players(&self, device: DeviceKey) {
        let (lock, wake) = &*self.queue;
        let mut queue = lock.lock();

        if queue.stopped {
            return;
        }

        queue.phone_ops.retain(|(dev, _), _| *dev != device);
        queue.clear_devices.insert(device);
        wake.notify_all();
    }

    fn order_local_player(
        &self,
        bus_name: String,
        command: PlayerCommand,
        value: Option<u64>,
        track_id: Option<String>,
    ) {
        if bus_name.starts_with(PHONE_BUS_PREFIX) {
            return;
        }

        let (lock, wake) = &*self.queue;
        let mut queue = lock.lock();

        if queue.stopped {
            return;
        }

        if queue.local_orders.len() >= 64 {
            queue.local_orders.pop_front();
        }

        queue
            .local_orders
            .push_back((bus_name, command, value, track_id));
        wake.notify_all();
    }

    fn stop(&self) {
        {
            let (lock, wake) = &*self.queue;

            lock.lock().stopped = true;
            wake.notify_all();
        }

        if let Some(handle) = self.worker.lock().take() {
            let _ = handle.join();
        }
    }
}

impl Drop for BusMediaPort {
    fn drop(&mut self) {
        self.stop();
    }
}

struct ExportedShared {
    spec: ExportedPlayerSpec,
    track_id: OwnedObjectPath,
    track_seq: u64,
}

impl ExportedShared {
    fn new(spec: ExportedPlayerSpec) -> Self {
        Self {
            spec,
            track_id: OwnedObjectPath::try_from("/org/mpris/MediaPlayer2/vde/track/1")
                .expect("valid track path"),
            track_seq: 1,
        }
    }

    fn update(&mut self, next: ExportedPlayerSpec) -> (bool, bool, bool) {
        let identity_changed = self.spec.identity != next.identity;
        let track_changed = self.spec.title != next.title
            || self.spec.artist != next.artist
            || self.spec.album != next.album;
        let position_jumped = match (self.current_position_us(), next.position_ms) {
            (cur, Some(next_ms)) => {
                let next_us = (next_ms.min(i64::MAX as u64 / 1000) * 1000) as i64;

                (cur - next_us).abs() > (POSITION_DRIFT_TOLERANCE_MS as i64) * 1000
            }

            _ => false,
        };

        if track_changed {
            self.track_seq += 1;

            if let Ok(path) = OwnedObjectPath::try_from(format!(
                "/org/mpris/MediaPlayer2/vde/track/{}",
                self.track_seq
            )) {
                self.track_id = path;
            }
        }

        self.spec = next;
        (identity_changed, true, position_jumped)
    }

    fn current_position_us(&self) -> i64 {
        let Some(base_ms) = self.spec.position_ms else {
            return 0;
        };
        let elapsed_ms = if self.spec.state == PlayingState::Plays {
            self.spec.position_at.elapsed().as_millis() as u64
        } else {
            0
        };

        let total_ms = base_ms.saturating_add(elapsed_ms);
        let clamped_ms = self
            .spec
            .length_ms
            .map_or(total_ms, |length| total_ms.min(length));

        (clamped_ms.min(i64::MAX as u64 / 1000) * 1000) as i64
    }

    fn playback_status(&self) -> &'static str {
        match self.spec.state {
            PlayingState::Plays => "Playing",
            PlayingState::Rests | PlayingState::Loads | PlayingState::Unknown => "Paused",
        }
    }

    fn metadata(&self) -> HashMap<String, OwnedVariant> {
        let mut map = HashMap::new();

        if let Ok(val) = Variant::from(self.track_id.clone()).try_to_owned() {
            map.insert("mpris:trackid".to_owned(), val);
        }

        if !self.spec.title.is_empty()
            && let Ok(val) = Variant::from(self.spec.title.clone()).try_to_owned()
        {
            map.insert("xesam:title".to_owned(), val);
        }

        if !self.spec.artist.is_empty()
            && let Ok(val) = Variant::from(vec![self.spec.artist.clone()]).try_to_owned()
        {
            map.insert("xesam:artist".to_owned(), val);
        }

        if !self.spec.album.is_empty()
            && let Ok(val) = Variant::from(self.spec.album.clone()).try_to_owned()
        {
            map.insert("xesam:album".to_owned(), val);
        }

        if let Some(length_ms) = self.spec.length_ms
            && length_ms > 0
        {
            let length_us = (length_ms.min(i64::MAX as u64 / 1000) * 1000) as i64;

            if let Ok(val) = Variant::from(length_us).try_to_owned() {
                map.insert("mpris:length".to_owned(), val);
            }
        }

        if let Some(art_url) = &self.spec.art_url
            && let Ok(val) = Variant::from(art_url.clone()).try_to_owned()
        {
            map.insert("mpris:artUrl".to_owned(), val);
        }

        map
    }

    fn has_cmd(&self, cmd: PlayerCommand) -> bool {
        self.spec.allows_control && self.spec.can.contains(&cmd)
    }
}

struct MprisRoot {
    shared: Arc<Mutex<ExportedShared>>,
}

#[interface(name = "org.mpris.MediaPlayer2")]
impl MprisRoot {
    fn raise(&self) {}

    fn quit(&self) {}

    #[zbus(property)]
    fn can_quit(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn can_raise(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn has_track_list(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn identity(&self) -> String {
        self.shared.lock().spec.identity.clone()
    }

    #[zbus(property)]
    fn desktop_entry(&self) -> String {
        String::new()
    }

    #[zbus(property)]
    fn supported_uri_schemes(&self) -> Vec<String> {
        Vec::new()
    }

    #[zbus(property)]
    fn supported_mime_types(&self) -> Vec<String> {
        Vec::new()
    }
}

struct MprisPlayer {
    device: DeviceKey,
    player: String,
    shared: Arc<Mutex<ExportedShared>>,
    on_event: OnMediaEvent,
}

impl MprisPlayer {
    fn emit_order(&self, command: PlayerCommand, value: Option<u64>) {
        if !self.shared.lock().spec.allows_control {
            return;
        }

        (self.on_event)(MediaEvent::PhoneOrder {
            device: self.device,
            player: self.player.clone(),
            command,
            value,
        });
    }
}

#[interface(name = "org.mpris.MediaPlayer2.Player")]
impl MprisPlayer {
    fn next(&self) {
        self.emit_order(PlayerCommand::Next, None);
    }

    fn previous(&self) {
        self.emit_order(PlayerCommand::Previous, None);
    }

    fn pause(&self) {
        self.emit_order(PlayerCommand::Pause, None);
    }

    fn play_pause(&self) {
        self.emit_order(PlayerCommand::PlayOrPause, None);
    }

    fn stop(&self) {
        self.emit_order(PlayerCommand::Stop, None);
    }

    fn play(&self) {
        self.emit_order(PlayerCommand::Play, None);
    }

    fn seek(&self, offset: i64) {
        let current = self.shared.lock().current_position_us();
        let target = current.saturating_add(offset).max(0) as u64;

        self.emit_order(PlayerCommand::SeekTo, Some(target / 1000));
    }

    fn set_position(&self, track_id: OwnedObjectPath, position: i64) {
        if position < 0 {
            return;
        }

        let current_track = self.shared.lock().track_id.clone();

        if track_id == current_track {
            self.emit_order(PlayerCommand::SeekTo, Some((position as u64) / 1000));
        }
    }

    fn open_uri(&self, _uri: String) {}

    #[zbus(signal)]
    async fn seeked(emitter: &SignalEmitter<'_>, position: i64) -> zbus::Result<()>;

    #[zbus(property)]
    fn playback_status(&self) -> String {
        self.shared.lock().playback_status().to_owned()
    }

    #[zbus(property)]
    fn rate(&self) -> f64 {
        1.0
    }

    #[zbus(property)]
    fn metadata(&self) -> HashMap<String, OwnedVariant> {
        self.shared.lock().metadata()
    }

    #[zbus(property)]
    fn volume(&self) -> f64 {
        self.shared
            .lock()
            .spec
            .volume_percent
            .map_or(1.0, |percent| f64::from(percent) / 100.0)
    }

    #[zbus(property)]
    fn set_volume(&self, volume: f64) {
        if volume.is_finite() {
            let percent = (volume.clamp(0.0, 1.0) * 100.0).round() as u64;

            self.emit_order(PlayerCommand::SetVolume, Some(percent));
        }
    }

    #[zbus(property)]
    fn position(&self) -> i64 {
        self.shared.lock().current_position_us()
    }

    #[zbus(property)]
    fn minimum_rate(&self) -> f64 {
        1.0
    }

    #[zbus(property)]
    fn maximum_rate(&self) -> f64 {
        1.0
    }

    #[zbus(property)]
    fn can_go_next(&self) -> bool {
        self.shared.lock().has_cmd(PlayerCommand::Next)
    }

    #[zbus(property)]
    fn can_go_previous(&self) -> bool {
        self.shared.lock().has_cmd(PlayerCommand::Previous)
    }

    #[zbus(property)]
    fn can_play(&self) -> bool {
        let shared = self.shared.lock();

        shared.has_cmd(PlayerCommand::Play) || shared.has_cmd(PlayerCommand::PlayOrPause)
    }

    #[zbus(property)]
    fn can_pause(&self) -> bool {
        let shared = self.shared.lock();

        shared.has_cmd(PlayerCommand::Pause) || shared.has_cmd(PlayerCommand::PlayOrPause)
    }

    #[zbus(property)]
    fn can_seek(&self) -> bool {
        self.shared.lock().has_cmd(PlayerCommand::SeekTo)
    }

    #[zbus(property)]
    fn can_control(&self) -> bool {
        self.shared.lock().spec.allows_control
    }
}

struct ExportedHandle {
    connection: Connection,
    shared: Arc<Mutex<ExportedShared>>,
}

fn connect_bus(address: Option<&str>) -> Option<Connection> {
    let builder = address.map_or_else(Builder::session, Builder::address);

    block_on(builder.method_timeout(METHOD_TIMEOUT).build()).ok()
}

fn bus_name_for(device: DeviceKey, slot: u64) -> String {
    let mut prefix = String::with_capacity(8);

    for byte in &device.0[..4] {
        use std::fmt::Write as _;

        let _ = write!(prefix, "{byte:02x}");
    }

    format!("{PHONE_BUS_PREFIX}{prefix}_{slot}")
}

fn media_bus_worker(
    address: Option<String>,
    queue: Arc<(Mutex<BusQueue>, Condvar)>,
    on_event: OnMediaEvent,
) {
    let mut exported: HashMap<(DeviceKey, String), ExportedHandle> = HashMap::new();
    let mut next_slot: u64 = 0;
    let mut watching_local = false;
    let mut local_conn: Option<Connection> = None;
    let mut signal_stop: Option<Arc<Mutex<bool>>> = None;
    let mut refresh_due: Option<Instant> = None;

    loop {
        let ops = {
            let (lock, wake) = &*queue;
            let mut guard = lock.lock();

            loop {
                if guard.stopped {
                    break;
                }

                let has_work = guard.watch_local.is_some()
                    || !guard.phone_ops.is_empty()
                    || !guard.clear_devices.is_empty()
                    || !guard.local_orders.is_empty()
                    || guard.refresh_local;

                if has_work {
                    break;
                }

                if let Some(due) = refresh_due {
                    let now = Instant::now();

                    if now >= due {
                        break;
                    }

                    wake.wait_for(&mut guard, due.saturating_duration_since(now));
                } else {
                    wake.wait(&mut guard);
                }
            }

            if guard.stopped {
                break;
            }

            let mut drained = Vec::new();

            if let Some(active) = guard.watch_local.take() {
                drained.push(BusOp::WatchLocal(active));
            }

            for device in guard.clear_devices.drain() {
                drained.push(BusOp::ClearPhone { device });
            }

            for ((device, player), maybe_spec) in guard.phone_ops.drain() {
                match maybe_spec {
                    Some(spec) => drained.push(BusOp::UpsertPhone {
                        device,
                        player,
                        spec,
                    }),
                    None => drained.push(BusOp::RemovePhone { device, player }),
                }
            }

            while let Some((bus_name, command, value, track_id)) = guard.local_orders.pop_front() {
                drained.push(BusOp::OrderLocal {
                    bus_name,
                    command,
                    value,
                    track_id,
                });
            }

            if guard.refresh_local {
                guard.refresh_local = false;
                drained.push(BusOp::RefreshLocal);
            }

            drained
        };

        for op in ops {
            match op {
                BusOp::WatchLocal(active) => {
                    if active == watching_local {
                        continue;
                    }

                    watching_local = active;

                    if active {
                        if local_conn.is_none() {
                            local_conn = connect_bus(address.as_deref());
                        }

                        if let Some(conn) = local_conn.clone() {
                            let stop_flag = Arc::new(Mutex::new(false));
                            let stop_clone = Arc::clone(&stop_flag);
                            let queue_clone = Arc::clone(&queue);

                            signal_stop = Some(stop_flag);

                            let _ = thread::Builder::new()
                                .name("vde-phones-mpris-watch".to_owned())
                                .spawn(move || {
                                    let _ = block_on(watch_mpris_signals(
                                        &conn,
                                        &stop_clone,
                                        &queue_clone,
                                    ));
                                });

                            refresh_due = Some(Instant::now());
                        }
                    } else {
                        if let Some(flag) = signal_stop.take() {
                            *flag.lock() = true;
                        }

                        if let Some(conn) = local_conn.take() {
                            let _ = block_on(conn.close());
                        }

                        refresh_due = None;
                        (on_event)(MediaEvent::LocalPlayers(Vec::new()));
                    }
                }

                BusOp::ClearPhone { device } => {
                    exported.retain(|(dev, _), _| *dev != device);
                }

                BusOp::RemovePhone { device, player } => {
                    exported.remove(&(device, player));
                }

                BusOp::UpsertPhone {
                    device,
                    player,
                    spec,
                } => {
                    if let Some(existing) = exported.get(&(device, player.clone())) {
                        let (id_changed, player_changed, jumped) =
                            existing.shared.lock().update(spec);
                        let pos = existing.shared.lock().current_position_us();

                        if let Ok(emitter) = SignalEmitter::new(&existing.connection, MPRIS_PATH) {
                            block_on(async {
                                if id_changed
                                    && let Ok(root_ref) = existing
                                        .connection
                                        .object_server()
                                        .interface::<_, MprisRoot>(MPRIS_PATH)
                                        .await
                                {
                                    let _ = root_ref.get().await.identity_changed(&emitter).await;
                                }

                                if player_changed
                                    && let Ok(player_ref) = existing
                                        .connection
                                        .object_server()
                                        .interface::<_, MprisPlayer>(MPRIS_PATH)
                                        .await
                                {
                                    let iface = player_ref.get().await;
                                    let _ = iface.playback_status_changed(&emitter).await;
                                    let _ = iface.metadata_changed(&emitter).await;
                                    let _ = iface.volume_changed(&emitter).await;
                                    let _ = iface.can_play_changed(&emitter).await;
                                    let _ = iface.can_pause_changed(&emitter).await;
                                    let _ = iface.can_go_next_changed(&emitter).await;
                                    let _ = iface.can_go_previous_changed(&emitter).await;
                                    let _ = iface.can_seek_changed(&emitter).await;
                                    let _ = iface.can_control_changed(&emitter).await;

                                    if jumped {
                                        let _ = MprisPlayer::seeked(&emitter, pos).await;
                                    }
                                }
                            });
                        }
                    } else {
                        next_slot += 1;

                        let name = bus_name_for(device, next_slot);
                        let shared = Arc::new(Mutex::new(ExportedShared::new(spec)));
                        let root = MprisRoot {
                            shared: Arc::clone(&shared),
                        };
                        let iface = MprisPlayer {
                            device,
                            player: player.clone(),
                            shared: Arc::clone(&shared),
                            on_event: Arc::clone(&on_event),
                        };
                        let builder = address
                            .as_deref()
                            .map_or_else(Builder::session, Builder::address);

                        if let Ok(connection) = block_on(
                            builder
                                .serve_at(MPRIS_PATH, root)
                                .serve_at(MPRIS_PATH, iface)
                                .name(name.as_str())
                                .method_timeout(METHOD_TIMEOUT)
                                .build(),
                        ) {
                            exported
                                .insert((device, player), ExportedHandle { connection, shared });
                        }
                    }
                }

                BusOp::OrderLocal {
                    bus_name,
                    command,
                    value,
                    track_id,
                } => {
                    if local_conn.is_none() {
                        local_conn = connect_bus(address.as_deref());
                    }

                    if let Some(conn) = &local_conn {
                        let _ = block_on(send_local_order(
                            conn,
                            &bus_name,
                            command,
                            value,
                            track_id.as_deref(),
                        ));
                    }
                }

                BusOp::RefreshLocal => {
                    if watching_local {
                        refresh_due.get_or_insert_with(|| Instant::now() + WATCH_SETTLE);
                    }
                }
            }
        }

        if watching_local
            && let Some(due) = refresh_due
            && Instant::now() >= due
        {
            refresh_due = None;

            if local_conn.is_none() {
                local_conn = connect_bus(address.as_deref());
            }

            if let Some(conn) = &local_conn {
                let players = block_on(query_local_players(conn));

                (on_event)(MediaEvent::LocalPlayers(players));
            }
        }
    }

    if let Some(flag) = signal_stop.take() {
        *flag.lock() = true;
    }

    exported.clear();
}

async fn watch_mpris_signals(
    conn: &Connection,
    stopped: &Arc<Mutex<bool>>,
    queue: &Arc<(Mutex<BusQueue>, Condvar)>,
) -> zbus::Result<()> {
    let proxy = DBusProxy::new(conn).await?;
    let changed = MatchRule::builder()
        .msg_type(Type::Signal)
        .interface(DBUS_PROPERTIES)
        .path(OwnedObjectPath::try_from(MPRIS_PATH)?)
        .build()?;
    let owned = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender("org.freedesktop.DBus")
        .member("NameOwnerChanged")
        .arg0ns(MPRIS_ROOT)
        .build()?;
    let sought = MatchRule::builder()
        .msg_type(Type::Signal)
        .interface(MPRIS_PLAYER)
        .member("Seeked")
        .path(OwnedObjectPath::try_from(MPRIS_PATH)?)
        .build()?;

    let mut stream = MessageStream::from(conn);

    for rule in [changed, owned, sought] {
        proxy.add_match_rule(rule).await?;
    }

    {
        let (lock, wake) = &**queue;
        let mut guard = lock.lock();

        if !guard.stopped {
            guard.refresh_local = true;
            wake.notify_all();
        }
    }

    loop {
        if *stopped.lock() {
            break;
        }

        let next = poll_fn(|cx| Pin::new(&mut stream).poll_next(cx)).await;
        let Some(Ok(message)) = next else {
            break;
        };

        if *stopped.lock() {
            break;
        }

        if is_relevant_mpris_signal(&message) {
            let (lock, wake) = &**queue;
            let mut guard = lock.lock();

            if guard.stopped {
                break;
            }

            guard.refresh_local = true;
            wake.notify_all();
        }
    }

    Ok(())
}

fn is_relevant_mpris_signal(message: &Message) -> bool {
    let header = message.header();

    if header.message_type() != Type::Signal {
        return false;
    }

    let iface = header.interface().map(|name| name.as_str());
    let member = header.member().map(|name| name.as_str());

    match (iface, member) {
        (Some("org.freedesktop.DBus"), Some("NameOwnerChanged")) => {
            if let Ok((name, _, _)) = message.body().deserialize::<(String, String, String)>() {
                name.starts_with(MPRIS_PREFIX) && !name.starts_with(PHONE_BUS_PREFIX)
            } else {
                false
            }
        }

        (Some(DBUS_PROPERTIES), Some("PropertiesChanged"))
        | (Some(MPRIS_PLAYER), Some("Seeked")) => true,
        _ => false,
    }
}

async fn query_local_players(conn: &Connection) -> Vec<LocalPlayer> {
    let Ok(proxy) = DBusProxy::new(conn).await else {
        return Vec::new();
    };
    let Ok(names) = proxy.list_names().await else {
        return Vec::new();
    };

    let mut out = Vec::new();

    for name in names {
        let bus_name = name.as_str();

        if !bus_name.starts_with(MPRIS_PREFIX)
            || bus_name.starts_with(PHONE_BUS_PREFIX)
            || bus_name.ends_with(".playerctld")
        {
            continue;
        }

        if let Some(player) = query_one_local_player(conn, bus_name).await {
            out.push(player);
        }
    }

    out
}

type PropMap = HashMap<String, OwnedVariant>;

async fn get_all_props(conn: &Connection, bus_name: &str, iface: &str) -> zbus::Result<PropMap> {
    conn.call_method(
        Some(bus_name),
        MPRIS_PATH,
        Some(DBUS_PROPERTIES),
        "GetAll",
        &(iface,),
    )
    .await?
    .body()
    .deserialize()
}

fn prop<T: TryFrom<OwnedVariant>>(map: &PropMap, key: &str) -> Option<T> {
    map.get(key)?.try_clone().ok()?.try_into().ok()
}

async fn query_one_local_player(conn: &Connection, bus_name: &str) -> Option<LocalPlayer> {
    let player_props = get_all_props(conn, bus_name, MPRIS_PLAYER).await.ok()?;
    let status: String = prop(&player_props, "PlaybackStatus")?;

    if status == "Stopped" {
        return None;
    }

    let root_props = get_all_props(conn, bus_name, MPRIS_ROOT)
        .await
        .unwrap_or_default();
    let meta: PropMap = prop(&player_props, "Metadata").unwrap_or_default();

    let identity = prop::<String>(&root_props, "Identity")
        .filter(|text| !text.trim().is_empty())
        .unwrap_or_else(|| bus_name.trim_start_matches(MPRIS_PREFIX).to_owned());
    let title = prop::<String>(&meta, "xesam:title")
        .filter(|text| !text.trim().is_empty())
        .unwrap_or_else(|| identity.clone());
    let artist = prop::<Vec<String>>(&meta, "xesam:artist")
        .unwrap_or_default()
        .join(", ");
    let album = prop::<String>(&meta, "xesam:album").unwrap_or_default();
    let track_id = prop::<OwnedObjectPath>(&meta, "mpris:trackid")
        .map(|path| path.as_str().to_owned())
        .or_else(|| prop::<String>(&meta, "mpris:trackid"))
        .filter(|path| path != NO_TRACK);
    let length_ms = prop::<i64>(&meta, "mpris:length")
        .and_then(|us| u64::try_from(us).ok())
        .or_else(|| prop::<u64>(&meta, "mpris:length"))
        .filter(|us| *us > 0)
        .map(|us| us / 1000);
    let position_ms = prop::<i64>(&player_props, "Position")
        .and_then(|us| u64::try_from(us).ok())
        .or_else(|| prop::<u64>(&player_props, "Position"))
        .map(|us| us / 1000);
    let art_path = prop::<String>(&meta, "mpris:artUrl")
        .and_then(|url| url.strip_prefix("file://").map(percent_decode))
        .map(PathBuf::from)
        .filter(|path| local_art_may_be_read(path));
    let volume_percent = prop::<f64>(&player_props, "Volume")
        .filter(|vol| vol.is_finite() && *vol >= 0.0)
        .map(|vol| (vol.clamp(0.0, 1.0) * 100.0).round() as u8);
    let state = match status.as_str() {
        "Playing" => PlayingState::Plays,
        "Paused" => PlayingState::Rests,
        _ => PlayingState::Unknown,
    };

    Some(LocalPlayer {
        bus_name: bus_name.to_owned(),
        identity,
        state,
        title,
        artist,
        album,
        track_id,
        art_path,
        position_ms,
        length_ms,
        volume_percent,
        can_play: prop(&player_props, "CanPlay").unwrap_or(true),
        can_pause: prop(&player_props, "CanPause").unwrap_or(true),
        can_next: prop(&player_props, "CanGoNext").unwrap_or(false),
        can_previous: prop(&player_props, "CanGoPrevious").unwrap_or(false),
        can_seek: prop(&player_props, "CanSeek").unwrap_or(false),
        can_control: prop(&player_props, "CanControl").unwrap_or(true),
        observed_at: Instant::now(),
    })
}

async fn send_local_order(
    conn: &Connection,
    bus_name: &str,
    command: PlayerCommand,
    value: Option<u64>,
    track_id: Option<&str>,
) -> zbus::Result<()> {
    if bus_name.starts_with(PHONE_BUS_PREFIX) {
        return Ok(());
    }

    match command {
        PlayerCommand::PlayOrPause => call_no_reply(conn, bus_name, "PlayPause", &()).await,
        PlayerCommand::Play => call_no_reply(conn, bus_name, "Play", &()).await,
        PlayerCommand::Pause => call_no_reply(conn, bus_name, "Pause", &()).await,
        PlayerCommand::Next => call_no_reply(conn, bus_name, "Next", &()).await,
        PlayerCommand::Previous => call_no_reply(conn, bus_name, "Previous", &()).await,
        PlayerCommand::Stop => call_no_reply(conn, bus_name, "Stop", &()).await,

        PlayerCommand::SeekTo => {
            let Some(position_ms) = value else {
                return Ok(());
            };
            let Some(track) = track_id.and_then(|path| OwnedObjectPath::try_from(path).ok()) else {
                return Ok(());
            };
            let position_us = (position_ms.min(i64::MAX as u64 / 1000) * 1000) as i64;

            call_no_reply(conn, bus_name, "SetPosition", &(track, position_us)).await
        }

        PlayerCommand::SetVolume => {
            let Some(percent) = value else {
                return Ok(());
            };
            let volume = f64::from(percent.min(100) as u8) / 100.0;
            let call = Message::method_call(MPRIS_PATH, "Set")
                .destination(bus_name)
                .interface(DBUS_PROPERTIES)
                .with_flags(Flags::NO_REPLY_EXPECTED)
                .build(&(MPRIS_PLAYER, "Volume", Variant::from(volume)))?;

            conn.send(&call).await
        }

        PlayerCommand::Unknown => Ok(()),
    }
}

async fn call_no_reply(
    conn: &Connection,
    bus_name: &str,
    method: &str,
    body: &(impl serde::Serialize + zbus::DynamicType),
) -> zbus::Result<()> {
    let call = Message::method_call(MPRIS_PATH, method)
        .destination(bus_name)
        .interface(MPRIS_PLAYER)
        .with_flags(Flags::NO_REPLY_EXPECTED)
        .build(body)?;

    conn.send(&call).await
}

fn percent_decode(url: &str) -> String {
    let mut bytes = Vec::with_capacity(url.len());
    let mut rest = url.bytes();

    while let Some(byte) = rest.next() {
        let decoded = (byte == b'%')
            .then(|| url.get(url.len() - rest.len()..url.len() - rest.len() + 2))
            .flatten()
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());

        if let Some(decoded) = decoded {
            bytes.push(decoded);
            rest.next();
            rest.next();
        } else {
            bytes.push(byte);
        }
    }

    String::from_utf8_lossy(&bytes).into_owned()
}

fn local_art_may_be_read(path: &Path) -> bool {
    if !path.is_absolute() || path.components().any(|part| part == Component::ParentDir) {
        return false;
    }

    let Ok(real) = fs::canonicalize(path) else {
        return false;
    };
    let is_small = fs::metadata(&real)
        .is_ok_and(|meta| meta.is_file() && meta.len() <= MOST_LOCAL_ART_FILE_BYTES);

    if !is_small {
        return false;
    }

    let places = ["HOME", "XDG_CACHE_HOME", "XDG_RUNTIME_DIR", "TMPDIR"]
        .into_iter()
        .filter_map(env::var_os)
        .map(PathBuf::from)
        .chain(["/tmp", "/var/tmp", "/dev/shm", "/usr/share"].map(PathBuf::from))
        .filter(|place| place.is_absolute() && place.parent().is_some());

    places
        .filter_map(|place| fs::canonicalize(place).ok())
        .any(|place| real.starts_with(place))
}

pub fn default_art_folder() -> PathBuf {
    static COUNT: AtomicU64 = AtomicU64::new(0);

    let seq = COUNT.fetch_add(1, Ordering::Relaxed);
    let base = env::var_os("XDG_RUNTIME_DIR")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(env::temp_dir);

    base.join(format!("vde-phones-art-{}-{seq}", process::id()))
}

enum ArtDecodeJob {
    Phone {
        id: PictureId,
        bytes: Arc<[u8]>,
        folder: PathBuf,
    },
    Local {
        key: LocalArtKey,
    },
}

enum CachedPhoneArt {
    Decoding,
    Ready(Option<PathBuf>),
}

enum CachedLocalArt {
    Decoding,
    Ready(Option<PictureId>),
}

struct PhonePlayerEntry {
    player: String,
    app: String,
    device_name: String,
    allows_control: bool,
    state: PlayingState,
    title: String,
    artist: String,
    album: String,
    art: Option<PictureId>,
    position_ms: Option<u64>,
    position_at: Instant,
    length_ms: Option<u64>,
    volume_percent: Option<u8>,
    can: Vec<PlayerCommand>,
    dirty: bool,
    published: bool,
    order: u64,
    generation: u64,
}

#[derive(Default)]
struct DevicePhoneMedia {
    entries: HashMap<String, PhonePlayerEntry>,
    rate_stamps: VecDeque<Instant>,
    fresh_since: Option<(Instant, u64)>,
    generation: u64,
}

impl DevicePhoneMedia {
    fn prune_rate(&mut self, now: Instant) {
        while self
            .rate_stamps
            .front()
            .is_some_and(|stamp| now.saturating_duration_since(*stamp) >= MEDIA_RATE_WINDOW)
        {
            self.rate_stamps.pop_front();
        }
    }

    fn take_budget(&mut self, now: Instant) -> bool {
        self.prune_rate(now);

        if self.rate_stamps.len() >= MOST_MEDIA_UPDATES_PER_WINDOW {
            return false;
        }

        self.rate_stamps.push_back(now);
        true
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct LocalSignature {
    identity: String,
    state: PlayingState,
    title: String,
    artist: String,
    album: String,
    art: Option<PictureId>,
    length_ms: Option<u64>,
    volume_percent: Option<u8>,
    can: Vec<PlayerCommand>,
}

struct SentLocalPlayer {
    signature: LocalSignature,
    position_ms: Option<u64>,
    sent_at: Instant,
}

struct PausedByCall {
    track_id: Option<String>,
    title: String,
    confirmed_paused: bool,
}

pub struct LocalDeviceTarget {
    pub device: DeviceKey,
    pub is_near: bool,
    pub allows_show_playing: bool,
}

pub struct MediaHub {
    port: Arc<dyn MediaPort>,
    art_folder: PathBuf,
    phone_devices: HashMap<DeviceKey, DevicePhoneMedia>,
    phone_art: HashMap<PictureId, CachedPhoneArt>,
    phone_art_order: VecDeque<PictureId>,
    local_players: Vec<LocalPlayer>,
    local_play_order: HashMap<String, u64>,
    local_art: HashMap<LocalArtKey, CachedLocalArt>,
    local_art_order: VecDeque<LocalArtKey>,
    sent_to_device: HashMap<DeviceKey, HashMap<String, SentLocalPlayer>>,
    in_call: HashSet<DeviceKey>,
    paused_for_call: HashMap<String, PausedByCall>,
    sequence: u64,
    decode_tx: Option<SyncSender<ArtDecodeJob>>,
    decode_thread: Option<JoinHandle<()>>,
}

impl MediaHub {
    pub fn new(port: Arc<dyn MediaPort>, art_folder: PathBuf, on_event: OnMediaEvent) -> Self {
        let (tx, rx) = mpsc::sync_channel::<ArtDecodeJob>(MOST_PENDING_ART_DECODES);

        let decode_thread = thread::Builder::new()
            .name("vde-phones-media-art".to_owned())
            .spawn(move || {
                while let Ok(job) = rx.recv() {
                    match job {
                        ArtDecodeJob::Phone { id, bytes, folder } => {
                            let path = decode_and_store_phone_art(id, &bytes, &folder);

                            (on_event)(MediaEvent::PhoneArtReady { id, path });
                        }

                        ArtDecodeJob::Local { key } => {
                            let bytes = read_and_shrink_local_art(&key.path);

                            (on_event)(MediaEvent::LocalArtReady { source: key, bytes });
                        }
                    }
                }
            })
            .ok();

        Self {
            port,
            art_folder,
            phone_devices: HashMap::new(),
            phone_art: HashMap::new(),
            phone_art_order: VecDeque::new(),
            local_players: Vec::new(),
            local_play_order: HashMap::new(),
            local_art: HashMap::new(),
            local_art_order: VecDeque::new(),
            sent_to_device: HashMap::new(),
            in_call: HashSet::new(),
            paused_for_call: HashMap::new(),
            sequence: 0,
            decode_tx: decode_thread.is_some().then_some(tx),
            decode_thread,
        }
    }

    pub fn set_watching_local(&self, active: bool) {
        self.port.set_watching_local(active);
    }

    pub fn stop(&mut self) {
        self.decode_tx = None;

        if let Some(thread) = self.decode_thread.take() {
            let _ = thread.join();
        }

        self.port.stop();
        self.cleanup_art_folder();
    }

    fn cleanup_art_folder(&mut self) {
        for cached in self.phone_art.values() {
            if let CachedPhoneArt::Ready(Some(path)) = cached {
                let _ = fs::remove_file(path);
            }
        }

        self.phone_art.clear();
        self.phone_art_order.clear();

        if self.art_folder.exists() {
            let _ = fs::remove_dir_all(&self.art_folder);
        }
    }

    pub fn next_due(&self, fresh_grace: Duration) -> Option<Instant> {
        let mut earliest: Option<Instant> = None;

        for dev in self.phone_devices.values() {
            if let Some((since, _)) = dev.fresh_since {
                let due = since + fresh_grace;

                earliest = Some(earliest.map_or(due, |current| current.min(due)));
            }

            let has_rate_held = dev.entries.values().any(|entry| entry.dirty);

            if has_rate_held
                && dev.rate_stamps.len() >= MOST_MEDIA_UPDATES_PER_WINDOW
                && let Some(oldest) = dev.rate_stamps.front()
            {
                let due = *oldest + MEDIA_RATE_WINDOW;

                earliest = Some(earliest.map_or(due, |current| current.min(due)));
            }
        }

        for sent_map in self.sent_to_device.values() {
            for (bus_name, sent) in sent_map {
                if let Some(player) = self.local_players.iter().find(|p| p.bus_name == *bus_name) {
                    let sig = self.signature_of(player);

                    if sig != sent.signature || position_jumped(sent, player) {
                        let due = sent.sent_at + LOCAL_SEND_INTERVAL;

                        earliest = Some(earliest.map_or(due, |current| current.min(due)));
                    }
                }
            }
        }

        earliest
    }

    pub fn on_phone_playing(
        &mut self,
        device: DeviceKey,
        device_name: String,
        allows_control: bool,
        playing: Playing,
        fetch_picture: &dyn Fn(PictureId) -> Option<Arc<[u8]>>,
        now: Instant,
    ) {
        let key = playing.player.as_str().to_owned();

        if key.is_empty() {
            return;
        }

        let app = clean_text(playing.name.as_str(), LONGEST_PLAYER_APP);
        let title = clean_text(playing.title.as_str(), LONGEST_TITLE);
        let artist = clean_text(playing.artist.as_str(), LONGEST_ARTIST);
        let album = clean_text(playing.album.as_str(), LONGEST_ALBUM);
        let can: Vec<PlayerCommand> = playing.can.iter().copied().collect();
        let art = playing.art;
        let position_at = now
            .checked_sub(Duration::from_millis(u64::from(playing.position_age_ms)))
            .unwrap_or(now);

        self.sequence += 1;

        let order = self.sequence;
        let dev = self.phone_devices.entry(device).or_default();
        let generation = dev.generation;

        if let Some(existing) = dev.entries.get_mut(&key) {
            existing.app = app;
            existing.device_name = device_name;
            existing.allows_control = allows_control;
            existing.state = playing.state;
            existing.title = title;
            existing.artist = artist;
            existing.album = album;
            existing.art = art;
            existing.position_ms = playing.position_ms;
            existing.position_at = position_at;
            existing.length_ms = playing.length_ms;
            existing.volume_percent = playing.volume_percent.map(|p| p.min(100));
            existing.can = can;
            existing.dirty = true;
            existing.order = order;
            existing.generation = generation;
        } else {
            if dev.entries.len() >= MOST_PHONE_PLAYERS_PER_DEVICE
                && let Some(oldest_key) = dev
                    .entries
                    .iter()
                    .min_by_key(|(_, entry)| entry.order)
                    .map(|(old_key, _)| old_key.clone())
                && let Some(evicted) = dev.entries.remove(&oldest_key)
                && evicted.published
            {
                self.port.remove_phone_player(device, &oldest_key);
            }

            dev.entries.insert(
                key.clone(),
                PhonePlayerEntry {
                    player: key,
                    app,
                    device_name,
                    allows_control,
                    state: playing.state,
                    title,
                    artist,
                    album,
                    art,
                    position_ms: playing.position_ms,
                    position_at,
                    length_ms: playing.length_ms,
                    volume_percent: playing.volume_percent.map(|p| p.min(100)),
                    can,
                    dirty: true,
                    published: false,
                    order,
                    generation,
                },
            );
        }

        if let Some(art_id) = art
            && !self.phone_art.contains_key(&art_id)
            && let Some(bytes) = fetch_picture(art_id)
        {
            self.start_phone_art_decode(art_id, bytes);
        }

        self.flush_phone_device(device, now);
    }

    pub fn on_phone_playing_ended(&mut self, device: DeviceKey, player: &str) {
        let Some(dev) = self.phone_devices.get_mut(&device) else {
            return;
        };

        if let Some(removed) = dev.entries.remove(player)
            && removed.published
        {
            self.port.remove_phone_player(device, player);
        }
    }

    pub fn on_picture_arrived(&mut self, device: DeviceKey, picture: PictureId, bytes: Arc<[u8]>) {
        let is_wanted = self
            .phone_devices
            .get(&device)
            .is_some_and(|dev| dev.entries.values().any(|entry| entry.art == Some(picture)));

        if is_wanted && !self.phone_art.contains_key(&picture) {
            self.start_phone_art_decode(picture, bytes);
        }
    }

    pub fn on_phone_art_ready(&mut self, id: PictureId, path: Option<PathBuf>, now: Instant) {
        let has_art = path.is_some();

        self.insert_cached_phone_art(id, CachedPhoneArt::Ready(path));

        if !has_art {
            return;
        }

        let affected: Vec<DeviceKey> = self
            .phone_devices
            .iter_mut()
            .filter_map(|(device, dev)| {
                let mut touched = false;

                for entry in dev.entries.values_mut() {
                    if entry.art == Some(id) {
                        entry.dirty = true;
                        touched = true;
                    }
                }

                touched.then_some(*device)
            })
            .collect();

        for device in affected {
            self.flush_phone_device(device, now);
        }
    }

    pub fn on_local_art_ready(
        &mut self,
        source: LocalArtKey,
        bytes: Option<Arc<[u8]>>,
        keep_picture: &dyn Fn(&[u8]) -> Option<PictureId>,
    ) {
        let id = bytes.as_deref().and_then(keep_picture);

        self.insert_cached_local_art(source, CachedLocalArt::Ready(id));
    }

    pub fn on_fresh_near(&mut self, device: DeviceKey, now: Instant) {
        if let Some(dev) = self.phone_devices.get_mut(&device)
            && !dev.entries.is_empty()
        {
            dev.generation += 1;
            dev.fresh_since = Some((now, dev.generation));
        }

        self.sent_to_device.remove(&device);
    }

    pub fn on_device_away(&mut self, device: DeviceKey) {
        self.clear_phone_device(device);
        self.sent_to_device.remove(&device);
        self.clear_call_for_device(device);
    }

    pub fn clear_phone_device(&mut self, device: DeviceKey) {
        self.phone_devices.remove(&device);
        self.port.clear_phone_players(device);
    }

    pub fn on_device_forgotten(&mut self, device: DeviceKey) {
        self.clear_phone_device(device);
        self.sent_to_device.remove(&device);
        self.clear_call_for_device(device);
    }

    pub fn on_device_meta_changed(
        &mut self,
        device: DeviceKey,
        device_name: &str,
        allows_control: bool,
        now: Instant,
    ) {
        let Some(dev) = self.phone_devices.get_mut(&device) else {
            return;
        };

        let mut changed = false;

        for entry in dev.entries.values_mut() {
            if entry.device_name != device_name || entry.allows_control != allows_control {
                entry.device_name = device_name.to_owned();
                entry.allows_control = allows_control;
                entry.dirty = true;
                changed = true;
            }
        }

        if changed {
            self.flush_phone_device(device, now);
        }
    }

    pub fn on_tick(
        &mut self,
        fresh_grace: Duration,
        targets: &[LocalDeviceTarget],
        is_hidden_by_lock: bool,
        now: Instant,
        tell: &mut dyn FnMut(DeviceKey, Word),
    ) {
        let devices: Vec<DeviceKey> = self.phone_devices.keys().copied().collect();

        for device in devices {
            let expired: Vec<String> = {
                let Some(dev) = self.phone_devices.get_mut(&device) else {
                    continue;
                };

                if let Some((since, target_gen)) = dev.fresh_since
                    && now.saturating_duration_since(since) >= fresh_grace
                {
                    dev.fresh_since = None;
                    dev.entries
                        .iter()
                        .filter(|(_, entry)| entry.generation < target_gen)
                        .map(|(key, _)| key.clone())
                        .collect()
                } else {
                    Vec::new()
                }
            };

            for key in expired {
                self.on_phone_playing_ended(device, &key);
            }

            self.flush_phone_device(device, now);
        }

        self.sync_local_to_devices(targets, is_hidden_by_lock, now, tell);
    }

    pub fn on_local_players(
        &mut self,
        players: Vec<LocalPlayer>,
        targets: &[LocalDeviceTarget],
        is_hidden_by_lock: bool,
        now: Instant,
        tell: &mut dyn FnMut(DeviceKey, Word),
    ) {
        let filtered: Vec<LocalPlayer> = players
            .into_iter()
            .filter(|player| !player.bus_name.starts_with(PHONE_BUS_PREFIX))
            .collect();

        for player in &filtered {
            if player.state == PlayingState::Plays {
                self.sequence += 1;
                self.local_play_order
                    .insert(player.bus_name.clone(), self.sequence);
            } else {
                self.local_play_order
                    .entry(player.bus_name.clone())
                    .or_insert(0);
            }
        }

        let present: HashSet<&str> = filtered.iter().map(|p| p.bus_name.as_str()).collect();

        self.local_play_order
            .retain(|bus_name, _| present.contains(bus_name.as_str()));
        self.reconcile_call_pauses(&filtered);
        self.local_players = filtered;

        for player in self.selected_local_players() {
            if let Some(path) = &player.art_path
                && let Ok(meta) = fs::metadata(path)
            {
                let key = LocalArtKey {
                    path: path.clone(),
                    len: meta.len(),
                    modified: meta.modified().ok(),
                };

                if !self.local_art.contains_key(&key) {
                    self.start_local_art_decode(key);
                }
            }
        }

        self.sync_local_to_devices(targets, is_hidden_by_lock, now, tell);
    }

    pub fn sync_local_to_devices(
        &mut self,
        targets: &[LocalDeviceTarget],
        is_hidden_by_lock: bool,
        now: Instant,
        tell: &mut dyn FnMut(DeviceKey, Word),
    ) {
        let selected: Vec<LocalPlayer> = if is_hidden_by_lock {
            Vec::new()
        } else {
            self.selected_local_players()
        };

        for target in targets {
            if !target.is_near || !target.allows_show_playing {
                self.sent_to_device.remove(&target.device);
                continue;
            }

            let selected_names: HashSet<&str> =
                selected.iter().map(|p| p.bus_name.as_str()).collect();

            if let Some(sent_map) = self.sent_to_device.get_mut(&target.device) {
                let ended: Vec<String> = sent_map
                    .keys()
                    .filter(|bus_name| !selected_names.contains(bus_name.as_str()))
                    .cloned()
                    .collect();

                for bus_name in ended {
                    sent_map.remove(&bus_name);

                    if let Ok(player) = Text::new(bus_name) {
                        tell(target.device, PlayingEnded { player }.into());
                    }
                }
            }

            for player in &selected {
                let sig = self.signature_of(player);
                let sent_map = self.sent_to_device.entry(target.device).or_default();

                let should_send = match sent_map.get(&player.bus_name) {
                    None => true,

                    Some(prev) => {
                        let changed = prev.signature != sig || position_jumped(prev, player);

                        changed
                            && now.saturating_duration_since(prev.sent_at) >= LOCAL_SEND_INTERVAL
                    }
                };

                if !should_send {
                    continue;
                }

                let Ok(bus_text) = Text::new(player.bus_name.clone()) else {
                    continue;
                };
                let age_ms = now
                    .saturating_duration_since(player.observed_at)
                    .as_millis()
                    .min(u128::from(u32::MAX)) as u32;

                let word = Playing {
                    player: bus_text,
                    name: Text::cut(&sig.identity),
                    state: sig.state,
                    title: Text::cut(&sig.title),
                    artist: Text::cut(&sig.artist),
                    album: Text::cut(&sig.album),
                    art: sig.art,
                    position_ms: player.position_ms,
                    position_age_ms: age_ms,
                    length_ms: sig.length_ms,
                    volume_percent: sig.volume_percent,
                    can: Few::first(sig.can.iter().copied()),
                };

                tell(target.device, word.into());
                sent_map.insert(
                    player.bus_name.clone(),
                    SentLocalPlayer {
                        signature: sig,
                        position_ms: player.position_ms,
                        sent_at: now,
                    },
                );
            }
        }
    }

    pub fn handle_player_order_from_phone(&self, order: PlayerOrder) {
        let bus_name = order.player.as_str();

        if bus_name.starts_with(PHONE_BUS_PREFIX) {
            return;
        }

        let Some(player) = self
            .local_players
            .iter()
            .find(|player| player.bus_name == bus_name)
        else {
            return;
        };

        self.port.order_local_player(
            player.bus_name.clone(),
            order.command,
            order.value,
            player.track_id.clone(),
        );
    }

    pub fn on_call(&mut self, device: DeviceKey, is_on: bool, may_pause_for_calls: bool) {
        if is_on {
            if !may_pause_for_calls {
                return;
            }

            let was_empty = self.in_call.is_empty();

            self.in_call.insert(device);

            if was_empty {
                self.paused_for_call.clear();

                for player in &self.local_players {
                    if player.state == PlayingState::Plays
                        && !player.bus_name.starts_with(PHONE_BUS_PREFIX)
                    {
                        self.paused_for_call.insert(
                            player.bus_name.clone(),
                            PausedByCall {
                                track_id: player.track_id.clone(),
                                title: player.title.clone(),
                                confirmed_paused: false,
                            },
                        );
                        self.port.order_local_player(
                            player.bus_name.clone(),
                            PlayerCommand::Pause,
                            None,
                            player.track_id.clone(),
                        );
                    }
                }
            }
        } else {
            if !self.in_call.remove(&device) {
                return;
            }

            if self.in_call.is_empty() {
                let to_resume: Vec<(String, Option<String>)> = self
                    .paused_for_call
                    .drain()
                    .filter_map(|(bus_name, paused)| {
                        let player = self.local_players.iter().find(|p| p.bus_name == bus_name)?;

                        (!paused.confirmed_paused || player.state == PlayingState::Rests)
                            .then(|| (bus_name, player.track_id.clone()))
                    })
                    .collect();

                for (bus_name, track_id) in to_resume {
                    self.port
                        .order_local_player(bus_name, PlayerCommand::Play, None, track_id);
                }
            }
        }
    }

    pub fn clear_call_for_device(&mut self, device: DeviceKey) {
        if self.in_call.remove(&device) && self.in_call.is_empty() {
            self.paused_for_call.clear();
        }
    }

    fn reconcile_call_pauses(&mut self, players: &[LocalPlayer]) {
        if self.paused_for_call.is_empty() {
            return;
        }

        let by_name: HashMap<&str, &LocalPlayer> =
            players.iter().map(|p| (p.bus_name.as_str(), p)).collect();

        self.paused_for_call.retain(|bus_name, paused| {
            let Some(current) = by_name.get(bus_name.as_str()) else {
                return false;
            };

            if current.track_id != paused.track_id || current.title != paused.title {
                return false;
            }

            match current.state {
                PlayingState::Rests => {
                    paused.confirmed_paused = true;
                    true
                }

                PlayingState::Plays => !paused.confirmed_paused,
                PlayingState::Loads | PlayingState::Unknown => false,
            }
        });
    }

    fn selected_local_players(&self) -> Vec<LocalPlayer> {
        let mut ranked: Vec<LocalPlayer> = self.local_players.clone();

        ranked.sort_by(|left, right| {
            let left_plays = left.state == PlayingState::Plays;
            let right_plays = right.state == PlayingState::Plays;
            let left_ord = self
                .local_play_order
                .get(&left.bus_name)
                .copied()
                .unwrap_or(0);
            let right_ord = self
                .local_play_order
                .get(&right.bus_name)
                .copied()
                .unwrap_or(0);

            right_plays
                .cmp(&left_plays)
                .then_with(|| right_ord.cmp(&left_ord))
                .then_with(|| left.bus_name.cmp(&right.bus_name))
        });
        ranked.truncate(MOST_LOCAL_PLAYERS);
        ranked
    }

    fn signature_of(&self, player: &LocalPlayer) -> LocalSignature {
        let art = player.art_path.as_ref().and_then(|path| {
            let meta = fs::metadata(path).ok()?;
            let key = LocalArtKey {
                path: path.clone(),
                len: meta.len(),
                modified: meta.modified().ok(),
            };

            match self.local_art.get(&key) {
                Some(CachedLocalArt::Ready(id)) => *id,
                _ => None,
            }
        });

        let mut can = Vec::new();

        if player.can_control {
            if player.can_play && player.can_pause {
                can.push(PlayerCommand::PlayOrPause);
            }

            if player.can_play {
                can.push(PlayerCommand::Play);
            }

            if player.can_pause {
                can.push(PlayerCommand::Pause);
            }

            if player.can_next {
                can.push(PlayerCommand::Next);
            }

            if player.can_previous {
                can.push(PlayerCommand::Previous);
            }

            if player.can_seek && player.track_id.is_some() {
                can.push(PlayerCommand::SeekTo);
            }

            if player.volume_percent.is_some() {
                can.push(PlayerCommand::SetVolume);
            }
        }

        LocalSignature {
            identity: player.identity.clone(),
            state: player.state,
            title: player.title.clone(),
            artist: player.artist.clone(),
            album: player.album.clone(),
            art,
            length_ms: player.length_ms,
            volume_percent: player.volume_percent,
            can,
        }
    }

    fn flush_phone_device(&mut self, device: DeviceKey, now: Instant) {
        let mut to_publish: Vec<(String, ExportedPlayerSpec)> = Vec::new();

        {
            let Some(dev) = self.phone_devices.get_mut(&device) else {
                return;
            };

            let mut dirty_keys: Vec<(u64, String)> = dev
                .entries
                .values()
                .filter(|entry| entry.dirty)
                .map(|entry| (entry.order, entry.player.clone()))
                .collect();

            dirty_keys.sort_by_key(|(order, _)| *order);

            for (_, key) in dirty_keys {
                if !dev.take_budget(now) {
                    break;
                }

                let Some(entry) = dev.entries.get_mut(&key) else {
                    continue;
                };

                entry.dirty = false;
                entry.published = true;

                let art_url = entry.art.and_then(|id| match self.phone_art.get(&id) {
                    Some(CachedPhoneArt::Ready(Some(path))) => {
                        Some(format!("file://{}", path.to_string_lossy()))
                    }

                    _ => None,
                });
                let identity = if entry.app.is_empty() {
                    entry.device_name.clone()
                } else {
                    format!("{} · {}", entry.app, entry.device_name)
                };

                to_publish.push((
                    key,
                    ExportedPlayerSpec {
                        identity,
                        state: entry.state,
                        title: entry.title.clone(),
                        artist: entry.artist.clone(),
                        album: entry.album.clone(),
                        art_url,
                        position_ms: entry.position_ms,
                        position_at: entry.position_at,
                        length_ms: entry.length_ms,
                        volume_percent: entry.volume_percent,
                        can: entry.can.clone(),
                        allows_control: entry.allows_control,
                    },
                ));
            }
        }

        for (player, spec) in to_publish {
            self.port.upsert_phone_player(device, player, spec);
        }
    }

    fn start_phone_art_decode(&mut self, id: PictureId, bytes: Arc<[u8]>) {
        if bytes.is_empty() || bytes.len() > LARGEST_PICTURE {
            self.insert_cached_phone_art(id, CachedPhoneArt::Ready(None));
            return;
        }

        let Some(tx) = &self.decode_tx else {
            return;
        };

        let job = ArtDecodeJob::Phone {
            id,
            bytes,
            folder: self.art_folder.clone(),
        };

        match tx.try_send(job) {
            Ok(()) => self.insert_cached_phone_art(id, CachedPhoneArt::Decoding),
            Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) => {}
        }
    }

    fn insert_cached_phone_art(&mut self, id: PictureId, value: CachedPhoneArt) {
        if !self.phone_art.contains_key(&id) {
            while self.phone_art.len() >= MOST_CACHED_ART {
                if let Some(evicted) = self.phone_art_order.pop_front()
                    && let Some(CachedPhoneArt::Ready(Some(path))) = self.phone_art.remove(&evicted)
                {
                    let _ = fs::remove_file(path);
                }
            }

            self.phone_art_order.push_back(id);
        }

        self.phone_art.insert(id, value);
    }

    fn start_local_art_decode(&mut self, key: LocalArtKey) {
        let Some(tx) = &self.decode_tx else {
            return;
        };

        match tx.try_send(ArtDecodeJob::Local { key: key.clone() }) {
            Ok(()) => self.insert_cached_local_art(key, CachedLocalArt::Decoding),
            Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) => {}
        }
    }

    fn insert_cached_local_art(&mut self, key: LocalArtKey, value: CachedLocalArt) {
        if !self.local_art.contains_key(&key) {
            while self.local_art.len() >= MOST_CACHED_ART {
                if let Some(evicted) = self.local_art_order.pop_front() {
                    self.local_art.remove(&evicted);
                }
            }

            self.local_art_order.push_back(key.clone());
        }

        self.local_art.insert(key, value);
    }
}

impl Drop for MediaHub {
    fn drop(&mut self) {
        self.stop();
    }
}

fn position_jumped(prev: &SentLocalPlayer, current: &LocalPlayer) -> bool {
    let (Some(prev_ms), Some(cur_ms)) = (prev.position_ms, current.position_ms) else {
        return prev.position_ms.is_some() != current.position_ms.is_some();
    };
    let expected_ms = if prev.signature.state == PlayingState::Plays {
        prev_ms.saturating_add(
            current
                .observed_at
                .saturating_duration_since(prev.sent_at)
                .as_millis() as u64,
        )
    } else {
        prev_ms
    };

    expected_ms.abs_diff(cur_ms) > POSITION_DRIFT_TOLERANCE_MS
}

fn decode_and_store_phone_art(id: PictureId, bytes: &[u8], folder: &Path) -> Option<PathBuf> {
    if bytes.is_empty() || bytes.len() > LARGEST_PICTURE {
        return None;
    }

    let small = vde_picture::made_small(bytes, MAX_ART_SIDE).ok()?;

    DirBuilder::new()
        .recursive(true)
        .mode(FOLDER_MODE)
        .create(folder)
        .ok()?;

    let mut hex = String::with_capacity(32);

    for byte in id.bytes() {
        use std::fmt::Write as _;

        let _ = write!(hex, "{byte:02x}");
    }

    let target = folder.join(format!("{hex}.png"));
    let temp = folder.join(format!(".{hex}.tmp"));
    let file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(FILE_MODE)
        .open(&temp)
        .ok()?;

    if vde_picture::write_a_png(&small.pixels, file).is_err() {
        let _ = fs::remove_file(&temp);

        return None;
    }

    if fs::rename(&temp, &target).is_err() {
        let _ = fs::remove_file(&temp);

        return None;
    }

    Some(target)
}

fn read_and_shrink_local_art(path: &Path) -> Option<Arc<[u8]>> {
    if !local_art_may_be_read(path) {
        return None;
    }

    let bytes = fs::read(path).ok()?;
    let small = vde_picture::made_small(&bytes, MAX_ART_SIDE).ok()?;
    let mut encoded = Vec::new();

    vde_picture::write_a_png(&small.pixels, &mut encoded).ok()?;

    if encoded.is_empty() || encoded.len() > LARGEST_PICTURE {
        return None;
    }

    Some(Arc::from(encoded))
}
