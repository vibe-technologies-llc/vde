use std::{
    collections::{BTreeMap, HashMap, HashSet},
    io,
    net::SocketAddr,
    path::PathBuf,
    sync::{
        Arc,
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use vde_phones_client::{
    Battery, CodeEnd, CodeShown, Device, DeviceKey, DeviceKind, PORT, Powers, Refusal, Reply,
    Request, State, Transfer, TransferDirection, TransferId, TransferStage,
};
use vde_tether::{
    CarryEnded, CodeEnded, Computer, Event, FromPaths, IntoFolder, Item, Known, PictureId,
    Power as TetherPower, Powers as TetherPowers, PublicKey, Refused, Sending, Settings, Text,
    TransferId as TetherTransferId, gathered,
    words::{
        Call, Clip, FileOffer, Kind, LONGEST_CLIP, Link, Offering, PlayerOrder,
        Refusal as TetherRefusal, Ring, StopReason, Word,
    },
};
use vde_words::sized;
use zeroize::Zeroizing;

use crate::{
    clean::{clean_http_address, clean_text},
    clipboard::{ClipboardPort, LockCheck, default_lock_check, text_mime_to_share},
    error::{Error, Result},
    files::{
        BoundedFolder, DISK_RESERVE, RoomCheck, check_room, default_downloads_folder,
        default_room_check, is_executable_or_program, open_received_file, open_received_link,
        show_in_files,
    },
    media::{BusMediaPort, LocalDeviceTarget, MediaConfig, MediaEvent, MediaHub, QuietMediaPort},
    notices::{NoticeEvent, NoticeHandle, NoticeImage, NoticeSink, NoticeSpec},
    phone_notices::{DeliveryContext, FRESH_RECONCILE_GRACE, PhoneNotices},
    steer::{
        FOR_NOW_DISCRETE_MAX_AGE, FOR_NOW_MOTION_MAX_AGE, RemoteOpener, STEER_HANDOFF,
        STEER_SILENCE, SteerHub, default_remote_opener, is_steering_word,
    },
    store::{
        KeptFile, KeptStatus, LocalState, PendingLink, PendingTransfer, WEEK_SECS,
        ensure_private_folder, inspect_kept, load_local_state, now_secs, save_local_state,
    },
    words,
};

const LONGEST_DEVICE_NAME: usize = 64;
const LONGEST_FILE_NAME: usize = 120;
const LONGEST_LINK_SHOWN: usize = 512;
const PROGRESS_NOTICE_INTERVAL: Duration = Duration::from_millis(250);

pub type ActionRunner = Arc<dyn Fn(OpenedAction) + Send + Sync>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OpenedAction {
    ShowFile {
        path: PathBuf,
        token: Option<String>,
    },
    OpenFile {
        path: PathBuf,
        token: Option<String>,
    },
    OpenLink {
        address: String,
        token: Option<String>,
    },
}

pub struct Config {
    pub state_folder: PathBuf,
    pub downloads_folder: PathBuf,
    pub computer_name: String,
    pub port: u16,
    pub places: Option<Vec<SocketAddr>>,
    pub is_on_the_network: bool,
    pub code_lives: Duration,
    pub grace: Duration,
    pub fresh_reconcile_grace: Duration,
    pub disk_reserve: u64,
    pub room: RoomCheck,
    pub notices: Arc<dyn NoticeSink>,
    pub opener: ActionRunner,
    pub clipboard: Arc<dyn ClipboardPort>,
    pub is_locked: LockCheck,
    pub remote_opener: RemoteOpener,
    pub steer_silence: Duration,
    pub steer_handoff: Duration,
    pub for_now_motion_max_age: Duration,
    pub for_now_discrete_max_age: Duration,
    pub media: MediaConfig,
}

impl Config {
    pub fn for_session(
        state_folder: PathBuf,
        notices: Arc<dyn NoticeSink>,
        clipboard: Arc<dyn ClipboardPort>,
    ) -> Self {
        Self {
            state_folder,
            downloads_folder: default_downloads_folder(),
            computer_name: computer_name(),
            port: PORT,
            places: None,
            is_on_the_network: true,
            code_lives: Settings::CODE_LIVES,
            grace: Settings::GRACE,
            fresh_reconcile_grace: FRESH_RECONCILE_GRACE,
            disk_reserve: DISK_RESERVE,
            room: default_room_check(),
            notices,
            opener: default_opener(),
            clipboard,
            is_locked: default_lock_check(),
            remote_opener: default_remote_opener(),
            steer_silence: STEER_SILENCE,
            steer_handoff: STEER_HANDOFF,
            for_now_motion_max_age: FOR_NOW_MOTION_MAX_AGE,
            for_now_discrete_max_age: FOR_NOW_DISCRETE_MAX_AGE,
            media: MediaConfig::for_session(),
        }
    }
}

pub fn default_opener() -> ActionRunner {
    Arc::new(|action| match action {
        OpenedAction::ShowFile { path, token } => show_in_files(path, token),
        OpenedAction::OpenFile { path, token } => open_received_file(path, token),
        OpenedAction::OpenLink { address, token } => open_received_link(address, token),
    })
}

pub fn computer_name() -> String {
    let host = rustix::system::uname();
    let raw = host.nodename().to_string_lossy();
    let cleaned = clean_text(&raw, LONGEST_DEVICE_NAME);

    if cleaned.is_empty() {
        "VDE".to_owned()
    } else {
        cleaned
    }
}

#[derive(Clone)]
pub struct ServiceHandle {
    commands: Sender<Command>,
}

pub struct RunningService {
    handle: ServiceHandle,
    thread: Option<JoinHandle<()>>,
}

type Gathered = io::Result<(Vec<Item>, FromPaths)>;

enum Command {
    Ask {
        request: Request,
        reply: Sender<Reply>,
    },
    Send {
        device: DeviceKey,
        paths: Vec<PathBuf>,
        gathered: Gathered,
        reply: Sender<Reply>,
    },
    SendAgain {
        pending: PendingTransfer,
        gathered: Gathered,
    },
    OpenFiles {
        device: DeviceKey,
        reply: Sender<std::result::Result<vde_tether::PendingBrowse, Refusal>>,
    },
    Watch {
        reply: Sender<(u64, Receiver<State>)>,
    },
    Unwatch {
        id: u64,
    },
    Tether(Box<Event>),
    NoticeEvent(NoticeEvent),
    PictureDecoded {
        id: PictureId,
        image: Option<NoticeImage>,
    },
    ScreenLocked(bool),
    LocalClipboard {
        kinds: Vec<String>,
        text: String,
    },
    SteerEndedByPerson {
        device: DeviceKey,
    },
    Media(MediaEvent),
    #[cfg(test)]
    Port {
        reply: Sender<Option<u16>>,
    },
    #[cfg(test)]
    NextDue {
        reply: Sender<Option<Instant>>,
    },
    #[cfg(test)]
    SteerState {
        reply: Sender<(bool, bool)>,
    },
    Shutdown,
}

struct ActiveCode {
    text: Zeroizing<String>,
    lives: Duration,
    started: Instant,
}

struct TrackedTransfer {
    id: TransferId,
    device: DeviceKey,
    direction: TransferDirection,
    stage: TransferStage,
    names: Vec<String>,
    count: u32,
    bytes: u64,
    carried: u64,
    notice: Option<NoticeHandle>,
    last_notice_at: Option<Instant>,
    last_percent: Option<u8>,
}

enum BoundNotice {
    Offer { transfer: TransferId },
    Transfer { transfer: TransferId },
    Arrived { path: PathBuf, can_open: bool },
    Link { address: String },
    Ring { by: DeviceKey },
}

struct Core {
    config: Config,
    kept_file: Arc<KeptFile>,
    commands_tx: Sender<Command>,
    computer: Option<Computer>,
    local: LocalState,
    store_damaged: bool,
    known_snapshot: Vec<Known>,
    batteries: HashMap<DeviceKey, Battery>,
    transfers: BTreeMap<TransferId, TrackedTransfer>,
    active_code: Option<ActiveCode>,
    last_code_ended: Option<CodeEnd>,
    next_notice: u64,
    bound_notices: HashMap<NoticeHandle, BoundNotice>,
    phone_notices: PhoneNotices,
    is_locked: bool,
    last_from_remote: Option<(DeviceKey, String)>,
    next_watcher: u64,
    watchers: HashMap<u64, Sender<State>>,
    gathering: HashSet<TransferId>,
    steer: Arc<SteerHub>,
    media: MediaHub,
}

impl ServiceHandle {
    pub fn ask(&self, request: Request) -> Reply {
        let (reply_tx, reply_rx) = mpsc::channel();

        let command = match request {
            Request::SendFiles { device, paths } => Command::Send {
                device,
                gathered: gathered(&paths),
                paths,
                reply: reply_tx,
            },

            request => Command::Ask {
                request,
                reply: reply_tx,
            },
        };

        if self.commands.send(command).is_err() {
            return Reply::Refused {
                refusal: Refusal::NotListening,
            };
        }

        reply_rx.recv().unwrap_or(Reply::Refused {
            refusal: Refusal::NotListening,
        })
    }

    pub fn watch(&self) -> Option<(u64, Receiver<State>)> {
        let (reply_tx, reply_rx) = mpsc::channel();

        self.commands
            .send(Command::Watch { reply: reply_tx })
            .ok()?;
        reply_rx.recv().ok()
    }

    pub fn open_files(
        &self,
        device: DeviceKey,
    ) -> std::result::Result<std::os::unix::net::UnixStream, Refusal> {
        const TIMEOUT: Duration = Duration::from_secs(5);

        let (reply_tx, reply_rx) = mpsc::channel();

        if self
            .commands
            .send(Command::OpenFiles {
                device,
                reply: reply_tx,
            })
            .is_err()
        {
            return Err(Refusal::NotListening);
        }

        let pending = reply_rx.recv().unwrap_or(Err(Refusal::NotListening))?;

        pending.wait(TIMEOUT).map_err(map_refused)
    }

    pub fn unwatch(&self, id: u64) {
        let _ = self.commands.send(Command::Unwatch { id });
    }

    pub fn notice_event(&self, event: NoticeEvent) {
        let _ = self.commands.send(Command::NoticeEvent(event));
    }

    pub fn screen_locked(&self, locked: bool) -> bool {
        self.commands.send(Command::ScreenLocked(locked)).is_ok()
    }

    pub fn local_clipboard(&self, kinds: Vec<String>, text: String) {
        let _ = self.commands.send(Command::LocalClipboard { kinds, text });
    }

    #[cfg(test)]
    pub fn listening_port(&self) -> Option<u16> {
        let (reply_tx, reply_rx) = mpsc::channel();

        self.commands.send(Command::Port { reply: reply_tx }).ok()?;
        reply_rx.recv().ok().flatten()
    }

    #[cfg(test)]
    pub fn next_due(&self) -> Option<Instant> {
        let (reply_tx, reply_rx) = mpsc::channel();

        self.commands
            .send(Command::NextDue { reply: reply_tx })
            .ok()?;
        reply_rx.recv().ok().flatten()
    }

    #[cfg(test)]
    pub fn steer_state(&self) -> (bool, bool) {
        let (reply_tx, reply_rx) = mpsc::channel();

        if self
            .commands
            .send(Command::SteerState { reply: reply_tx })
            .is_err()
        {
            return (false, true);
        }

        reply_rx.recv().unwrap_or((false, true))
    }

    pub fn shutdown(&self) {
        let _ = self.commands.send(Command::Shutdown);
    }
}

impl RunningService {
    pub fn start(config: Config) -> Result<Self> {
        ensure_private_folder(&config.state_folder).map_err(|source| Error::StateFolder {
            path: config.state_folder.clone(),
            source,
        })?;

        let (commands_tx, commands_rx) = mpsc::channel();
        let handle = ServiceHandle {
            commands: commands_tx.clone(),
        };
        let mut core = Core::init(config, commands_tx)?;

        let thread = thread::Builder::new()
            .name("vde-phones-core".to_owned())
            .spawn(move || core.run(commands_rx))
            .map_err(|source| Error::Thread { source })?;

        Ok(Self {
            handle,
            thread: Some(thread),
        })
    }

    pub fn handle(&self) -> ServiceHandle {
        self.handle.clone()
    }

    pub fn stop(mut self) {
        self.shutdown_inner();
    }

    fn shutdown_inner(&mut self) {
        self.handle.shutdown();

        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for RunningService {
    fn drop(&mut self) {
        self.shutdown_inner();
    }
}

impl Core {
    fn init(config: Config, commands_tx: Sender<Command>) -> Result<Self> {
        let kept_status =
            inspect_kept(&config.state_folder).map_err(|source| Error::StateFolder {
                path: config.state_folder.clone(),
                source,
            })?;
        let (local, local_damaged) =
            load_local_state(&config.state_folder).map_err(|source| Error::StateFolder {
                path: config.state_folder.clone(),
                source,
            })?;
        let _ = IntoFolder::sweep(&config.downloads_folder, Duration::from_secs(WEEK_SECS));

        let (has_known, kept_damaged) = match kept_status {
            KeptStatus::Empty => (false, false),
            KeptStatus::Ready { has_known } => (has_known, false),
            KeptStatus::Damaged { .. } => (false, true),
        };
        let store_damaged = kept_damaged || local_damaged;
        let kept_file = Arc::new(KeptFile::in_folder(&config.state_folder));
        let pic_tx = commands_tx.clone();
        let phone_notices = PhoneNotices::new(move |id, image| {
            let _ = pic_tx.send(Command::PictureDecoded { id, image });
        });
        let ended_tx = commands_tx.clone();
        let steer = SteerHub::new(
            Arc::clone(&config.remote_opener),
            Arc::new(move |device| {
                let _ = ended_tx.send(Command::SteerEndedByPerson { device });
            }),
            config.steer_silence,
            config.steer_handoff,
            config.for_now_motion_max_age,
            config.for_now_discrete_max_age,
        );

        let media_tx = commands_tx.clone();
        let on_media: crate::media::OnMediaEvent = Arc::new(move |event| {
            let _ = media_tx.send(Command::Media(event));
        });
        let media_port: Arc<dyn crate::media::MediaPort> = match config.media.port.clone() {
            Some(port) => port,

            None if config.media.connect_bus => {
                BusMediaPort::connect(config.media.bus_address.clone(), Arc::clone(&on_media))
            }

            None => Arc::new(QuietMediaPort),
        };

        let media = MediaHub::new(media_port, config.media.art_folder.clone(), on_media);

        let is_locked = (config.is_locked)();
        let mut core = Self {
            config,
            kept_file,
            commands_tx,
            computer: None,
            local,
            store_damaged,
            known_snapshot: Vec::new(),
            batteries: HashMap::new(),
            transfers: BTreeMap::new(),
            active_code: None,
            last_code_ended: None,
            next_notice: 0,
            bound_notices: HashMap::new(),
            phone_notices,
            is_locked,
            last_from_remote: None,
            next_watcher: 0,
            watchers: HashMap::new(),
            gathering: HashSet::new(),
            steer,
            media,
        };

        if store_damaged {
            core.post_store_damaged_notice();
        }

        if has_known {
            if let Err(error) = core.ensure_computer() {
                tracing::warn!(%error, "could not start listening for paired devices");
            } else {
                core.resume_pending_transfers();
                core.sync_clipboard_active();
            }
        }

        Ok(core)
    }

    fn run(&mut self, commands: Receiver<Command>) {
        loop {
            let next_due = [
                self.phone_notices
                    .next_due(self.is_locked, self.config.fresh_reconcile_grace),
                self.media.next_due(self.config.fresh_reconcile_grace),
            ]
            .into_iter()
            .flatten()
            .min();

            let command = match next_due {
                Some(due) => {
                    let wait = due.saturating_duration_since(Instant::now());

                    match commands.recv_timeout(wait) {
                        Ok(command) => command,

                        Err(RecvTimeoutError::Timeout) => {
                            self.tick_phone_notices();
                            self.tick_media();
                            continue;
                        }

                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                }

                None => match commands.recv() {
                    Ok(command) => command,
                    Err(_) => break,
                },
            };

            match command {
                Command::Ask { request, reply } => {
                    let answer = self.handle_request(request);
                    let _ = reply.send(answer);
                }

                Command::Send {
                    device,
                    paths,
                    gathered,
                    reply,
                } => {
                    let answer = match self.send_files(device, paths, None, gathered) {
                        Ok(transfer) => {
                            self.notify_watchers();
                            Reply::Transfer { transfer }
                        }

                        Err(refusal) => Reply::Refused { refusal },
                    };
                    let _ = reply.send(answer);
                }

                Command::SendAgain { pending, gathered } => self.send_again(pending, gathered),

                Command::OpenFiles { device, reply } => {
                    let answer = self.open_files(device);
                    let _ = reply.send(answer);
                }

                Command::Watch { reply } => {
                    self.next_watcher += 1;

                    let id = self.next_watcher;
                    let (tx, rx) = mpsc::channel();
                    let _ = tx.send(self.snapshot());

                    self.watchers.insert(id, tx);

                    let _ = reply.send((id, rx));
                }

                Command::Unwatch { id } => {
                    self.watchers.remove(&id);
                }

                Command::Tether(event) => self.handle_tether(*event),

                Command::NoticeEvent(event) => {
                    self.handle_notice_event(event);
                }

                Command::PictureDecoded { id, image } => {
                    self.handle_picture_decoded(id, image);
                }

                Command::ScreenLocked(locked) => {
                    self.handle_screen_locked(locked);
                }

                Command::LocalClipboard { kinds, text } => {
                    self.handle_local_clipboard(&kinds, text);
                }

                Command::SteerEndedByPerson { device } => {
                    self.revoke_steer(device);
                }

                Command::Media(event) => {
                    self.handle_media_event(event);
                }

                #[cfg(test)]
                Command::Port { reply } => {
                    let port = self.computer.as_ref().map(Computer::port);
                    let _ = reply.send(port);
                }

                #[cfg(test)]
                Command::NextDue { reply } => {
                    let due = self
                        .phone_notices
                        .next_due(self.is_locked, self.config.fresh_reconcile_grace);
                    let _ = reply.send(due);
                }

                #[cfg(test)]
                Command::SteerState { reply } => {
                    let _ = reply.send((self.steer.is_door_open(), self.steer.has_nothing_held()));
                }

                Command::Shutdown => {
                    self.steer.stop_all();
                    self.media.stop();
                    self.config.clipboard.set_active(false);
                    self.phone_notices.stop();
                    self.stop_computer();
                    self.watchers.clear();
                    break;
                }
            }
        }
    }

    fn next_notice_handle(&mut self) -> NoticeHandle {
        self.next_notice += 1;
        NoticeHandle(self.next_notice)
    }

    fn can_act_on_notices(&self, device: DeviceKey) -> bool {
        self.computer.as_ref().is_some_and(|computer| {
            computer
                .known()
                .into_iter()
                .find(|known| *known.key.bytes() == device.0)
                .is_some_and(|known| {
                    known.may.has(TetherPower::ActOnNotices)
                        && known.allows.has(TetherPower::ActOnNotices)
                })
        })
    }

    fn may_show_notices(&self, device: DeviceKey) -> bool {
        self.computer.as_ref().is_some_and(|computer| {
            computer
                .known()
                .into_iter()
                .find(|known| *known.key.bytes() == device.0)
                .is_some_and(|known| known.may.has(TetherPower::ShowNotices))
        })
    }

    fn tell_if_can_act(&self, device: DeviceKey, word: Word) {
        if !self.can_act_on_notices(device) {
            return;
        }

        if let Some(computer) = &self.computer {
            let _ = computer.tell(&PublicKey::new(device.0), word);
        }
    }

    fn with_delivery(&mut self, action: impl FnOnce(&mut PhoneNotices, &mut DeliveryContext<'_>)) {
        let is_locked = self.is_locked;
        let now = Instant::now();
        let known_info = self.device_notice_info_map();
        let mut next = self.next_notice;

        let mut allocate = || {
            next += 1;
            NoticeHandle(next)
        };
        let info = |device: DeviceKey| {
            known_info
                .get(&device)
                .cloned()
                .unwrap_or_else(|| (words::unnamed_device().to_owned(), false))
        };

        let mut ctx = DeliveryContext {
            is_locked,
            now,
            device_info: &info,
            next_handle: &mut allocate,
            notices: &*self.config.notices,
        };

        action(&mut self.phone_notices, &mut ctx);
        self.next_notice = next;
    }

    fn handle_screen_locked(&mut self, locked: bool) {
        if self.is_locked == locked {
            return;
        }

        self.is_locked = locked;
        self.with_delivery(|phone_notices, ctx| phone_notices.on_lock_changed(ctx));
        self.sync_local_media(Instant::now());
    }

    fn tick_phone_notices(&mut self) {
        let grace = self.config.fresh_reconcile_grace;

        self.with_delivery(|phone_notices, ctx| phone_notices.on_tick(grace, ctx));
    }

    fn tick_media(&mut self) {
        let grace = self.config.fresh_reconcile_grace;
        let targets = self.local_media_targets();
        let hidden = self.is_local_media_hidden_by_lock();
        let computer = self.computer.as_ref();

        self.media.on_tick(
            grace,
            &targets,
            hidden,
            Instant::now(),
            &mut |device, word| {
                if let Some(comp) = computer {
                    let _ = comp.tell(&PublicKey::new(device.0), word);
                }
            },
        );
    }

    fn is_local_media_hidden_by_lock(&self) -> bool {
        let locked = self.is_locked || (self.config.is_locked)();

        locked && !(self.config.media.shows_what_plays_at_lock)()
    }

    fn local_media_targets(&self) -> Vec<LocalDeviceTarget> {
        let Some(computer) = &self.computer else {
            return Vec::new();
        };

        computer
            .known()
            .into_iter()
            .map(|known| LocalDeviceTarget {
                device: DeviceKey(*known.key.bytes()),
                is_near: computer.is_near(&known.key),
                allows_show_playing: known.allows.has(TetherPower::ShowPlaying),
            })
            .collect()
    }

    fn sync_local_media(&mut self, now: Instant) {
        let targets = self.local_media_targets();
        let hidden = self.is_local_media_hidden_by_lock();
        let computer = self.computer.as_ref();

        self.media
            .sync_local_to_devices(&targets, hidden, now, &mut |device, word| {
                if let Some(comp) = computer {
                    let _ = comp.tell(&PublicKey::new(device.0), word);
                }
            });
    }

    fn handle_media_event(&mut self, event: MediaEvent) {
        let now = Instant::now();

        match event {
            MediaEvent::PhoneOrder {
                device,
                player,
                command,
                value,
            } => {
                if let Ok(player) = Text::new(player)
                    && let Some(computer) = &self.computer
                {
                    let _ = computer.tell(
                        &PublicKey::new(device.0),
                        PlayerOrder {
                            player,
                            command,
                            value,
                        },
                    );
                }
            }

            MediaEvent::LocalPlayers(players) => {
                let targets = self.local_media_targets();
                let hidden = self.is_local_media_hidden_by_lock();
                let computer = self.computer.as_ref();

                self.media
                    .on_local_players(players, &targets, hidden, now, &mut |device, word| {
                        if let Some(comp) = computer {
                            let _ = comp.tell(&PublicKey::new(device.0), word);
                        }
                    });
            }

            MediaEvent::PhoneArtReady { id, path } => {
                self.media.on_phone_art_ready(id, path, now);
            }

            MediaEvent::LocalArtReady { source, bytes } => {
                let computer = self.computer.as_ref();

                self.media.on_local_art_ready(source, bytes, &|data| {
                    computer.and_then(|comp| comp.keep_picture(data).ok())
                });
                self.sync_local_media(now);
            }
        }
    }

    fn handle_picture_decoded(&mut self, picture: PictureId, image: Option<NoticeImage>) {
        self.with_delivery(|phone_notices, ctx| {
            phone_notices.on_picture_decoded(picture, image, ctx);
        });
    }

    fn device_notice_info_map(&self) -> HashMap<DeviceKey, (String, bool)> {
        self.computer
            .as_ref()
            .map(|computer| {
                computer
                    .known()
                    .into_iter()
                    .map(|known| {
                        let key = DeviceKey(*known.key.bytes());
                        let name = self.device_view(&known).name;
                        let can_act = known.may.has(TetherPower::ActOnNotices)
                            && known.allows.has(TetherPower::ActOnNotices);

                        (key, (name, can_act))
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    fn ensure_computer(&mut self) -> std::result::Result<(), Refusal> {
        if self.computer.is_some() {
            return Ok(());
        }

        let settings = Settings {
            name: Text::cut(&self.config.computer_name),
            kind: Kind::Computer,
            system: Text::cut("VDE"),
            version: Text::cut(env!("CARGO_PKG_VERSION")),
            can: supported_tether_powers(),
            may: to_tether_powers(Powers::DEFAULT_MAY),
            port: self.config.port,
            places: self.config.places.clone(),
            is_on_the_network: self.config.is_on_the_network,
            code_lives: self.config.code_lives,
            grace: self.config.grace,
            ..Settings::new(&self.config.computer_name, Kind::Computer)
        };
        let tx = self.commands_tx.clone();
        let steer = Arc::clone(&self.steer);
        let store = Arc::clone(&self.kept_file);

        let computer = Computer::start(
            settings,
            store,
            Arc::new(move |event| {
                if let Event::Told { by, word } = event {
                    if is_steering_word(&word) {
                        steer.hear(DeviceKey(*by.bytes()), word, Instant::now());
                        return;
                    }

                    let _ = tx.send(Command::Tether(Box::new(Event::Told { by, word })));

                    return;
                }

                let _ = tx.send(Command::Tether(Box::new(event)));
            }),
        )
        .map_err(|error| {
            tracing::warn!(%error, "could not start tether engine");
            Refusal::NotListening
        })?;

        self.known_snapshot = computer.known();

        for known in &self.known_snapshot {
            let device = DeviceKey(*known.key.bytes());
            let mut may = known.may;
            let mut should_allow = false;
            let revoked = self
                .local
                .devices
                .get(&device)
                .is_some_and(|meta| meta.steer_revoked);

            if revoked && may.has(TetherPower::Steer) {
                may = may.without(TetherPower::Steer);
                should_allow = true;
            }

            let needs_media_defaults = !self
                .local
                .devices
                .get(&device)
                .is_some_and(|meta| meta.media_defaults_applied);

            if needs_media_defaults {
                may = may
                    .with(TetherPower::ShowPlaying)
                    .with(TetherPower::ControlPlaying)
                    .with(TetherPower::PauseForCalls);
                should_allow = true;
            }

            if should_allow {
                match computer.allow(&known.key, may) {
                    Ok(()) => {
                        let meta = self.local.devices.entry(device).or_default();

                        if revoked {
                            meta.steer_revoked = false;
                        }

                        meta.media_defaults_applied = true;
                        self.save_local();
                    }

                    Err(error) => {
                        tracing::warn!(%error, "could not persist device power migration");
                    }
                }
            }

            self.steer
                .set_allowed(device, !revoked && may.has(TetherPower::Steer));
        }

        self.known_snapshot = computer.known();
        self.media
            .set_watching_local(!self.known_snapshot.is_empty());
        self.computer = Some(computer);
        Ok(())
    }

    fn stop_computer(&mut self) {
        self.steer.stop_all();
        self.media.set_watching_local(false);

        if let Some(computer) = self.computer.take() {
            computer.stop();
        }

        self.active_code = None;
        self.batteries.clear();
        self.known_snapshot.clear();
        self.last_from_remote = None;
        self.config.clipboard.set_active(false);
    }

    fn sync_clipboard_active(&self) {
        let any_clipboard = self.computer.as_ref().is_some_and(|computer| {
            computer.known().iter().any(|known| {
                let key = DeviceKey(*known.key.bytes());
                let sends = self
                    .local
                    .devices
                    .get(&key)
                    .is_some_and(|meta| meta.sends_clipboard);

                known.may.has(TetherPower::SetClipboard) || sends
            })
        });

        self.config.clipboard.set_active(any_clipboard);
    }

    fn handle_local_clipboard(&mut self, kinds: &[String], text: String) {
        if text_mime_to_share(kinds).is_none()
            || self.is_locked
            || (self.config.is_locked)()
            || text.is_empty()
            || text.len() > LONGEST_CLIP
        {
            return;
        }

        if self
            .last_from_remote
            .as_ref()
            .is_some_and(|(_, last)| last == &text)
        {
            return;
        }

        self.last_from_remote = None;

        let Ok(clip_text) = Text::new(text) else {
            return;
        };
        let Some(computer) = &self.computer else {
            return;
        };

        for known in computer.known() {
            let key = DeviceKey(*known.key.bytes());
            let wants = self
                .local
                .devices
                .get(&key)
                .is_some_and(|meta| meta.sends_clipboard);

            if wants && computer.is_near(&known.key) && known.allows.has(TetherPower::SetClipboard)
            {
                let _ = computer.tell(
                    &known.key,
                    Clip {
                        text: clip_text.clone(),
                    },
                );
            }
        }
    }

    fn maybe_go_idle(&mut self) {
        let has_known = self
            .computer
            .as_ref()
            .is_some_and(|computer| !computer.known().is_empty());

        if !has_known && self.active_code.is_none() {
            self.stop_computer();
        }
    }

    fn save_local(&self) {
        if let Err(error) = save_local_state(&self.config.state_folder, &self.local) {
            tracing::warn!(%error, "could not save phone state");
        }
    }

    fn notify_watchers(&mut self) {
        if self.watchers.is_empty() {
            return;
        }

        let state = self.snapshot();

        self.watchers
            .retain(|_, sender| sender.send(state.clone()).is_ok());
    }

    fn snapshot(&self) -> State {
        let mut devices: Vec<Device> = self
            .computer
            .as_ref()
            .map(|computer| computer.known())
            .unwrap_or_else(|| self.known_snapshot.clone())
            .into_iter()
            .map(|known| self.device_view(&known))
            .collect();

        devices.sort_by(|left, right| {
            right
                .is_near
                .cmp(&left.is_near)
                .then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase()))
                .then_with(|| left.key.cmp(&right.key))
        });

        let transfers: Vec<Transfer> = self
            .transfers
            .values()
            .map(|tracked| Transfer {
                id: tracked.id,
                device: tracked.device,
                direction: tracked.direction,
                stage: tracked.stage,
                names: tracked.names.clone(),
                count: tracked.count,
                bytes: tracked.bytes,
                carried: tracked.carried,
            })
            .collect();

        let code = self.active_code.as_ref().map(|active| {
            let elapsed = active.started.elapsed();
            let remaining = active.lives.saturating_sub(elapsed);

            CodeShown {
                text: (*active.text).clone(),
                lives_secs: active.lives.as_secs(),
                remaining_secs: remaining.as_secs(),
            }
        });

        let port = self
            .computer
            .as_ref()
            .map_or(self.config.port, Computer::port);

        State {
            devices,
            transfers,
            code,
            last_code_ended: self.last_code_ended,
            store_damaged: self.store_damaged,
            port,
        }
    }

    fn device_view(&self, known: &Known) -> Device {
        let key = DeviceKey(*known.key.bytes());
        let meta = self.local.devices.get(&key);
        let remote_name = clean_text(known.name.as_str(), LONGEST_DEVICE_NAME);
        let fallback = if remote_name.is_empty() {
            words::unnamed_device().to_owned()
        } else {
            remote_name.clone()
        };
        let name = meta
            .and_then(|meta| meta.nickname.clone())
            .filter(|nick| !nick.is_empty())
            .unwrap_or(fallback);
        let is_near = self
            .computer
            .as_ref()
            .is_some_and(|computer| computer.is_near(&known.key));
        let has_introduced = known.allows != TetherPowers::NONE
            || known.can != TetherPowers::NONE
            || !known.system.as_str().is_empty()
            || !known.version.as_str().is_empty();
        let mut may = from_tether_powers(known.may);

        if meta.is_some_and(|meta| meta.steer_revoked) {
            may.steer = false;
        }

        let battery = may
            .show_battery
            .then(|| self.batteries.get(&key).copied())
            .flatten();

        Device {
            key,
            name,
            remote_name,
            kind: from_tether_kind(known.kind),
            system: clean_text(known.system.as_str(), 64),
            version: clean_text(known.version.as_str(), 32),
            is_near,
            has_introduced,
            battery,
            may,
            can: from_tether_powers(known.can),
            allows: from_tether_powers(known.allows),
            sends_clipboard: meta.is_some_and(|meta| meta.sends_clipboard),
            last_used_secs: meta.map_or(0, |meta| meta.last_used_secs),
        }
    }

    fn device_name(&self, key: DeviceKey) -> String {
        self.computer
            .as_ref()
            .and_then(|computer| {
                computer
                    .known()
                    .into_iter()
                    .find(|known| *known.key.bytes() == key.0)
            })
            .map(|known| self.device_view(&known).name)
            .unwrap_or_else(|| words::unnamed_device().to_owned())
    }

    fn handle_request(&mut self, request: Request) -> Reply {
        match request {
            Request::State => Reply::State(Box::new(self.snapshot())),
            Request::Watch => Reply::Done,

            Request::ShowCode => match self.show_code() {
                Ok(code) => {
                    self.notify_watchers();
                    Reply::Code(Box::new(code))
                }

                Err(refusal) => Reply::Refused { refusal },
            },

            Request::EndCode => {
                if let Some(computer) = &self.computer {
                    computer.take_invitation_back();
                }

                if self.active_code.take().is_some() {
                    self.last_code_ended = Some(CodeEnd::TakenBack);
                }

                self.maybe_go_idle();
                self.notify_watchers();
                Reply::Done
            }

            Request::Forget { device } => match self.forget_device(device) {
                Ok(()) => {
                    self.notify_watchers();
                    Reply::Done
                }

                Err(refusal) => Reply::Refused { refusal },
            },

            Request::SetPowers {
                device,
                may,
                sends_clipboard,
            } => match self.set_powers(device, may, sends_clipboard) {
                Ok(()) => {
                    self.notify_watchers();
                    Reply::Done
                }

                Err(refusal) => Reply::Refused { refusal },
            },

            Request::Rename { device, name } => match self.rename_device(device, &name) {
                Ok(()) => {
                    self.notify_watchers();
                    Reply::Done
                }

                Err(refusal) => Reply::Refused { refusal },
            },

            Request::Ring { device } => match self.ring_device(device) {
                Ok(()) => Reply::Done,
                Err(refusal) => Reply::Refused { refusal },
            },

            Request::SendFiles { .. } => Reply::Refused {
                refusal: Refusal::NothingToSend,
            },

            Request::SendLink { device, address } => match self.send_link(device, &address) {
                Ok(()) => {
                    self.notify_watchers();
                    Reply::Done
                }

                Err(refusal) => Reply::Refused { refusal },
            },

            Request::Accept { transfer } => match self.accept_transfer(transfer) {
                Ok(()) => {
                    self.notify_watchers();
                    Reply::Done
                }

                Err(refusal) => Reply::Refused { refusal },
            },

            Request::Refuse { transfer } => match self.refuse_transfer(transfer) {
                Ok(()) => {
                    self.notify_watchers();
                    Reply::Done
                }

                Err(refusal) => Reply::Refused { refusal },
            },

            Request::Stop { transfer } => match self.stop_transfer(transfer) {
                Ok(()) => {
                    self.notify_watchers();
                    Reply::Done
                }

                Err(refusal) => Reply::Refused { refusal },
            },

            Request::OpenFiles { .. } => Reply::Malformed,
        }
    }

    fn open_files(
        &self,
        device: DeviceKey,
    ) -> std::result::Result<vde_tether::PendingBrowse, Refusal> {
        let key = PublicKey::new(device.0);

        let computer = self.computer.as_ref().ok_or_else(|| {
            if self.known_snapshot.iter().any(|known| known.key == key) {
                Refusal::Away
            } else {
                Refusal::UnknownDevice
            }
        })?;

        computer
            .start_open_files(&key)
            .map_err(map_refused)
    }

    fn show_code(&mut self) -> std::result::Result<CodeShown, Refusal> {
        self.ensure_computer()?;

        let invitation = self
            .computer
            .as_ref()
            .ok_or(Refusal::NotListening)?
            .invite()
            .map_err(map_refused)?;
        let shown = CodeShown {
            text: (*invitation.text).clone(),
            lives_secs: invitation.lives.as_secs(),
            remaining_secs: invitation.lives.as_secs(),
        };

        self.active_code = Some(ActiveCode {
            text: invitation.text,
            lives: invitation.lives,
            started: Instant::now(),
        });
        self.last_code_ended = None;
        Ok(shown)
    }

    fn forget_device(&mut self, device: DeviceKey) -> std::result::Result<(), Refusal> {
        let key = PublicKey::new(device.0);
        let computer = self.computer.as_ref().ok_or(Refusal::UnknownDevice)?;

        self.steer.forget_device(device);
        computer.forget(&key).map_err(map_refused)?;

        let deadline = Instant::now() + Duration::from_millis(150);

        while computer.is_near(&key) && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }

        let remaining = computer.known();

        self.local.forget_device(device);
        self.save_local();
        self.batteries.remove(&device);
        self.clear_transfers_for(device);
        self.phone_notices
            .clear_device(device, &*self.config.notices);
        self.media.on_device_forgotten(device);
        self.known_snapshot = remaining;
        self.media
            .set_watching_local(!self.known_snapshot.is_empty());
        self.sync_clipboard_active();
        self.maybe_go_idle();
        Ok(())
    }

    fn set_powers(
        &mut self,
        device: DeviceKey,
        may: Powers,
        sends_clipboard: bool,
    ) -> std::result::Result<(), Refusal> {
        let key = PublicKey::new(device.0);
        let computer = self.computer.as_ref().ok_or(Refusal::UnknownDevice)?;

        self.steer.set_allowed(device, may.steer);

        computer
            .allow(&key, to_tether_powers(may))
            .inspect_err(|_| self.steer.set_allowed(device, false))
            .map_err(map_refused)?;

        if !may.show_battery {
            self.batteries.remove(&device);
        }

        if !may.show_notices {
            self.phone_notices
                .clear_device(device, &*self.config.notices);
        }

        if !may.show_playing {
            self.media.clear_phone_device(device);
        }

        if !may.pause_for_calls {
            self.media.clear_call_for_device(device);
        }

        let meta = self.local.devices.entry(device).or_default();

        meta.sends_clipboard = sends_clipboard;
        meta.media_defaults_applied = true;

        if may.steer {
            meta.steer_revoked = false;
        }

        self.save_local();
        self.known_snapshot = computer.known();
        self.sync_clipboard_active();
        Ok(())
    }

    fn revoke_steer(&mut self, device: DeviceKey) {
        self.steer.set_allowed(device, false);

        let meta = self.local.devices.entry(device).or_default();

        meta.steer_revoked = true;
        self.save_local();

        let key = PublicKey::new(device.0);
        let Some(computer) = &self.computer else {
            self.notify_watchers();
            return;
        };

        let Some(known) = computer.known().into_iter().find(|known| known.key == key) else {
            self.notify_watchers();
            return;
        };

        if !known.may.has(TetherPower::Steer) {
            if let Some(meta) = self.local.devices.get_mut(&device) {
                meta.steer_revoked = false;
            }

            self.save_local();
            self.notify_watchers();
            return;
        }

        match computer.allow(&key, known.may.without(TetherPower::Steer)) {
            Ok(()) => {
                if let Some(meta) = self.local.devices.get_mut(&device) {
                    meta.steer_revoked = false;
                }

                self.save_local();
            }

            Err(error) => {
                tracing::warn!(%error, "could not persist steer revocation");
            }
        }

        self.known_snapshot = computer.known();
        self.notify_watchers();
    }

    fn rename_device(&mut self, device: DeviceKey, name: &str) -> std::result::Result<(), Refusal> {
        let key = PublicKey::new(device.0);
        let is_known = self
            .computer
            .as_ref()
            .is_some_and(|computer| computer.known().iter().any(|known| known.key == key));

        if !is_known {
            return Err(Refusal::UnknownDevice);
        }

        let cleaned = clean_text(name, LONGEST_DEVICE_NAME);
        let meta = self.local.devices.entry(device).or_default();

        meta.nickname = (!cleaned.is_empty()).then_some(cleaned);
        self.save_local();

        let shown_name = self.device_name(device);
        let allows_control = self.device_allows_control_playing(device);

        self.media
            .on_device_meta_changed(device, &shown_name, allows_control, Instant::now());
        Ok(())
    }

    fn ring_device(&self, device: DeviceKey) -> std::result::Result<(), Refusal> {
        let key = PublicKey::new(device.0);
        let computer = self.computer.as_ref().ok_or(Refusal::UnknownDevice)?;

        computer
            .tell(&key, Ring { rings: true })
            .map_err(map_refused)
    }

    fn send_files(
        &mut self,
        device: DeviceKey,
        paths: Vec<PathBuf>,
        existing: Option<TransferId>,
        gathered: Gathered,
    ) -> std::result::Result<TransferId, Refusal> {
        if paths.is_empty() {
            return Err(Refusal::NothingToSend);
        }

        let key = PublicKey::new(device.0);
        let computer = self.computer.as_ref().ok_or(Refusal::UnknownDevice)?;

        let known = computer
            .known()
            .into_iter()
            .find(|known| known.key == key)
            .ok_or(Refusal::UnknownDevice)?;

        if known.has_introduced_itself_view() && !known.allows.has(TetherPower::SendFiles) {
            return Err(Refusal::NotAllowed);
        }

        let (items, source) = gathered.map_err(|_| Refusal::FileUnreadable)?;

        if items.is_empty() {
            return Err(Refusal::NothingToSend);
        }

        let transfer = match existing {
            Some(id) => id,
            None => TransferId(
                *TetherTransferId::by_chance()
                    .map_err(|_| Refusal::NotListening)?
                    .bytes(),
            ),
        };
        let bytes: u64 = items.iter().map(Item::size).sum();
        let count = items.len() as u32;
        let names: Vec<String> = items
            .iter()
            .filter(|item| item.path.len() == 1)
            .take(4)
            .map(|item| clean_text(&item.path[0], LONGEST_FILE_NAME))
            .collect();
        let is_near = computer.is_near(&key);

        let sent = computer.send(
            &key,
            Sending {
                transfer: TetherTransferId::new(transfer.0),
                offered_as: FileOffer::Files,
                items,
                source: Box::new(source),
            },
        );

        match sent {
            Ok(()) => {}

            Err(Refused::NotAllowed { .. }) if !known.has_introduced_itself_view() => {
                if existing.is_none() {
                    self.local.pending_transfers.push(PendingTransfer {
                        transfer,
                        device,
                        paths,
                        created_at_secs: now_secs(),
                    });
                    self.save_local();
                }

                self.transfers.insert(
                    transfer,
                    TrackedTransfer {
                        id: transfer,
                        device,
                        direction: TransferDirection::Outgoing,
                        stage: TransferStage::Waiting,
                        names,
                        count,
                        bytes,
                        carried: 0,
                        notice: None,
                        last_notice_at: None,
                        last_percent: None,
                    },
                );
                return Ok(transfer);
            }

            Err(refused) => return Err(map_refused(refused)),
        }

        if existing.is_none() {
            self.local.pending_transfers.push(PendingTransfer {
                transfer,
                device,
                paths,
                created_at_secs: now_secs(),
            });
            self.save_local();
        }

        self.transfers.insert(
            transfer,
            TrackedTransfer {
                id: transfer,
                device,
                direction: TransferDirection::Outgoing,
                stage: if is_near {
                    TransferStage::Offered
                } else {
                    TransferStage::Waiting
                },
                names,
                count,
                bytes,
                carried: 0,
                notice: None,
                last_notice_at: None,
                last_percent: None,
            },
        );

        Ok(transfer)
    }

    fn send_link(&mut self, device: DeviceKey, raw: &str) -> std::result::Result<(), Refusal> {
        let address = clean_http_address(raw).ok_or(Refusal::InvalidLink)?;
        let key = PublicKey::new(device.0);
        let computer = self.computer.as_ref().ok_or(Refusal::UnknownDevice)?;

        let known = computer
            .known()
            .into_iter()
            .find(|known| known.key == key)
            .ok_or(Refusal::UnknownDevice)?;

        if known.has_introduced_itself_view() && !known.allows.has(TetherPower::OpenLinks) {
            return Err(Refusal::NotAllowed);
        }

        let text = Text::new(address.clone()).map_err(|_| Refusal::TooLong)?;

        if computer.is_near(&key) {
            computer
                .tell(&key, Link { address: text })
                .map_err(map_refused)?;
        } else {
            self.local.pending_links.push(PendingLink {
                device,
                address,
                created_at_secs: now_secs(),
            });
            self.save_local();
        }

        Ok(())
    }

    fn resume_pending_transfers(&mut self) {
        let now = now_secs();

        self.local.prune_expired(now);

        for pending in self.local.pending_transfers.clone() {
            self.gathers_again(pending);
        }
    }

    fn gathers_again(&mut self, pending: PendingTransfer) {
        if !self.gathering.insert(pending.transfer) {
            return;
        }

        let commands = self.commands_tx.clone();
        let transfer = pending.transfer;

        let begun = thread::Builder::new()
            .name("vde-phones-gather".to_owned())
            .spawn(move || {
                let gathered = gathered(&pending.paths);
                let _ = commands.send(Command::SendAgain { pending, gathered });
            });

        if begun.is_err() {
            self.gathering.remove(&transfer);
        }
    }

    fn send_again(&mut self, pending: PendingTransfer, gathered: Gathered) {
        let transfer = pending.transfer;
        let is_still_wanted = self
            .local
            .pending_transfers
            .iter()
            .any(|item| item.transfer == transfer);

        self.gathering.remove(&transfer);

        if !is_still_wanted || self.transfers.contains_key(&transfer) {
            return;
        }

        if self
            .send_files(pending.device, pending.paths, Some(transfer), gathered)
            .is_err()
        {
            self.local
                .pending_transfers
                .retain(|item| item.transfer != transfer);
            self.save_local();
        }

        self.notify_watchers();
    }

    fn flush_pending_for(&mut self, device: DeviceKey) {
        let now = now_secs();

        self.local.prune_expired(now);

        let key = PublicKey::new(device.0);
        let mut remaining_links = Vec::new();
        let links = std::mem::take(&mut self.local.pending_links);

        for pending in links {
            if pending.device != device {
                remaining_links.push(pending);
                continue;
            }

            let sent = self.computer.as_ref().and_then(|computer| {
                Text::new(pending.address.clone())
                    .ok()
                    .map(|address| computer.tell(&key, Link { address }))
            });

            if matches!(sent, Some(Err(Refused::Away | Refused::TooMuchWaits))) {
                remaining_links.push(pending);
            }
        }

        self.local.pending_links = remaining_links;

        let pending_transfers: Vec<PendingTransfer> = self
            .local
            .pending_transfers
            .iter()
            .filter(|item| item.device == device && !self.transfers.contains_key(&item.transfer))
            .cloned()
            .collect();

        for item in pending_transfers {
            self.gathers_again(item);
        }

        self.save_local();
    }

    fn accept_transfer(&mut self, transfer: TransferId) -> std::result::Result<(), Refusal> {
        let Some(tracked) = self.transfers.get(&transfer) else {
            return Err(Refusal::NoSuchTransfer);
        };

        if tracked.direction != TransferDirection::Incoming
            || tracked.stage != TransferStage::Offered
        {
            return Err(Refusal::NoSuchTransfer);
        }

        let device = tracked.device;
        let needed = tracked.bytes;
        let old_notice = tracked.notice;
        let tether_id = TetherTransferId::new(transfer.0);
        let folder = BoundedFolder::new(
            self.config.downloads_folder.clone(),
            tether_id,
            self.config.disk_reserve,
            Arc::clone(&self.config.room),
        );

        if !folder.has_begun()
            && let Err((free, needed)) = check_room(
                &self.config.downloads_folder,
                needed,
                self.config.disk_reserve,
                &self.config.room,
            )
        {
            if let Some(computer) = &self.computer {
                let _ = computer.refuse(tether_id, TetherRefusal::NoRoom);
            }

            self.transfers.remove(&transfer);
            self.post_no_room_here(device, old_notice, free, needed);
            return Err(Refusal::NoRoom { free, needed });
        }

        let computer = self.computer.as_ref().ok_or(Refusal::NotListening)?;

        computer
            .accept(tether_id, Box::new(folder))
            .map_err(map_refused)?;

        let meta = self.local.devices.entry(device).or_default();

        meta.accepted_files = true;
        self.save_local();

        if let Some(tracked) = self.transfers.get_mut(&transfer) {
            tracked.stage = TransferStage::Running;
        }

        self.update_progress_notice(transfer, true);
        Ok(())
    }

    fn refuse_transfer(&mut self, transfer: TransferId) -> std::result::Result<(), Refusal> {
        let tether_id = TetherTransferId::new(transfer.0);
        let computer = self.computer.as_ref().ok_or(Refusal::NoSuchTransfer)?;

        computer
            .refuse(tether_id, TetherRefusal::ByThePerson)
            .map_err(map_refused)?;

        if let Some(tracked) = self.transfers.remove(&transfer)
            && let Some(notice) = tracked.notice
        {
            self.bound_notices.remove(&notice);
            self.config.notices.close(notice);
        }

        Ok(())
    }

    fn stop_transfer(&mut self, transfer: TransferId) -> std::result::Result<(), Refusal> {
        let tether_id = TetherTransferId::new(transfer.0);

        self.local
            .pending_transfers
            .retain(|item| item.transfer != transfer);
        self.save_local();

        let removed = self.transfers.remove(&transfer);

        if let Some(tracked) = &removed
            && let Some(notice) = tracked.notice
        {
            self.bound_notices.remove(&notice);
            self.config.notices.close(notice);
        }

        if let Some(computer) = &self.computer {
            match computer.call_off(tether_id) {
                Ok(()) => Ok(()),
                Err(Refused::NoSuchTransfer) if removed.is_some() => Ok(()),
                Err(refused) => Err(map_refused(refused)),
            }
        } else if removed.is_some() {
            Ok(())
        } else {
            Err(Refusal::NoSuchTransfer)
        }
    }

    fn handle_tether(&mut self, event: Event) {
        match event {
            Event::Paired { other } => {
                let key = DeviceKey(*other.key.bytes());

                self.known_snapshot = self
                    .computer
                    .as_ref()
                    .map(|computer| computer.known())
                    .unwrap_or_default();

                let may_steer_by_now = self
                    .known_snapshot
                    .iter()
                    .find(|known| known.key == other.key)
                    .is_some_and(|known| known.may.has(TetherPower::Steer));

                self.steer.set_allowed(key, may_steer_by_now);

                let meta = self.local.devices.entry(key).or_default();

                meta.media_defaults_applied = true;
                meta.last_used_secs = now_secs();
                self.save_local();
                self.media
                    .set_watching_local(!self.known_snapshot.is_empty());
                self.notify_watchers();
            }

            Event::CodeEnded { why } => {
                self.active_code = None;
                self.last_code_ended = Some(map_code_end(why));
                self.maybe_go_idle();
                self.notify_watchers();
            }

            Event::Near { other, is_fresh } => {
                let device = DeviceKey(*other.bytes());
                let now = Instant::now();

                self.local.devices.entry(device).or_default().last_used_secs = now_secs();
                self.save_local();

                if is_fresh {
                    self.phone_notices.on_fresh_near(device, now);
                    self.media.on_fresh_near(device, now);
                }

                self.flush_pending_for(device);
                self.sync_local_media(now);
                self.notify_watchers();
            }

            Event::Away { other } => {
                let device = DeviceKey(*other.bytes());

                self.steer.device_away(device);
                self.media.on_device_away(device);

                for tracked in self.transfers.values_mut() {
                    if tracked.device == device && tracked.direction == TransferDirection::Outgoing
                    {
                        tracked.stage = TransferStage::Waiting;
                    }
                }

                self.notify_watchers();
            }

            Event::Met { other } => {
                let device = DeviceKey(*other.key.bytes());
                let now = Instant::now();

                self.known_snapshot = self
                    .computer
                    .as_ref()
                    .map(|computer| computer.known())
                    .unwrap_or_default();

                let name = self.device_name(device);
                let allows_control = other.allows.has(TetherPower::ControlPlaying);

                self.media
                    .on_device_meta_changed(device, &name, allows_control, now);
                self.sync_local_media(now);
                self.notify_watchers();
            }

            Event::ForgottenBy { other } => {
                let device = DeviceKey(*other.bytes());

                self.steer.forget_device(device);
                self.media.on_device_forgotten(device);
                self.local.forget_device(device);
                self.save_local();
                self.batteries.remove(&device);
                self.clear_transfers_for(device);
                self.phone_notices
                    .clear_device(device, &*self.config.notices);
                self.known_snapshot = self
                    .computer
                    .as_ref()
                    .map(|computer| computer.known())
                    .unwrap_or_default();
                self.media
                    .set_watching_local(!self.known_snapshot.is_empty());
                self.sync_clipboard_active();
                self.maybe_go_idle();
                self.notify_watchers();
            }

            Event::Told { by, word } => self.handle_word(DeviceKey(*by.bytes()), word),
            Event::Offered { by, offer } => self.handle_offer(DeviceKey(*by.bytes()), offer),

            Event::Carried {
                transfer,
                bytes,
                of,
                ..
            } => {
                let id = TransferId(*transfer.bytes());

                if let Some(tracked) = self.transfers.get_mut(&id) {
                    tracked.stage = TransferStage::Running;
                    tracked.carried = bytes;
                    tracked.bytes = of.max(bytes);

                    if tracked.direction == TransferDirection::Incoming {
                        self.update_progress_notice(id, false);
                    }
                }

                self.notify_watchers();
            }

            Event::CarryEnded {
                with,
                transfer,
                how,
            } => {
                self.handle_carry_ended(
                    DeviceKey(*with.bytes()),
                    TransferId(*transfer.bytes()),
                    how,
                );
                self.notify_watchers();
            }

            Event::NotSaved { why } => {
                tracing::warn!(?why, "tether store could not be saved");
            }

            Event::PictureArrived { by, picture } => {
                let device = DeviceKey(*by.bytes());

                if let Some(bytes) = self
                    .computer
                    .as_ref()
                    .and_then(|computer| computer.picture(picture))
                {
                    self.phone_notices
                        .on_picture_arrived(device, picture, Arc::clone(&bytes));
                    self.media.on_picture_arrived(device, picture, bytes);
                }
            }

            Event::NotPaired { .. } | Event::PictureMissed { .. } => {}
        }
    }

    fn handle_word(&mut self, device: DeviceKey, word: Word) {
        match word {
            Word::Battery(battery) => {
                self.batteries.insert(
                    device,
                    Battery {
                        percent: battery.percent.min(100),
                        is_charging: battery.is_charging,
                    },
                );
                self.notify_watchers();
            }

            Word::Clip(clip) => {
                let text = clip.text.as_str();

                if text.is_empty() || text.len() > LONGEST_CLIP {
                    return;
                }

                self.last_from_remote = Some((device, text.to_owned()));
                self.config.clipboard.set_text(text.to_owned());
            }

            Word::Link(link) => {
                let Some(address) = clean_http_address(link.address.as_str()) else {
                    return;
                };
                let name = self.device_name(device);
                let shown = clean_text(&address, LONGEST_LINK_SHOWN);
                let handle = self.next_notice_handle();

                self.bound_notices
                    .insert(handle, BoundNotice::Link { address });
                self.config.notices.post(
                    handle,
                    NoticeSpec {
                        summary: words::link_from(&name),
                        body: shown,
                        actions: vec![("open".to_owned(), words::open().to_owned())],
                        ..NoticeSpec::default()
                    },
                );
            }

            Word::Ring(Ring { rings: true }) => {
                let name = self.device_name(device);
                let handle = self.next_notice_handle();

                self.bound_notices
                    .insert(handle, BoundNotice::Ring { by: device });
                self.config.notices.post(
                    handle,
                    NoticeSpec {
                        icon: "bell".to_owned(),
                        summary: words::ring_title(&name),
                        body: words::ring_body().to_owned(),
                        actions: vec![("dismiss".to_owned(), words::stop().to_owned())],
                        persistent: true,
                        urgent: true,
                        ..NoticeSpec::default()
                    },
                );
            }

            Word::Ring(Ring { rings: false }) => {
                let ringing: Vec<NoticeHandle> = self
                    .bound_notices
                    .iter()
                    .filter(|(_, bound)| matches!(bound, BoundNotice::Ring { by } if *by == device))
                    .map(|(handle, _)| *handle)
                    .collect();

                for handle in ringing {
                    self.bound_notices.remove(&handle);
                    self.config.notices.close(handle);
                }
            }

            Word::Notice(notice) => {
                if !self.may_show_notices(device) {
                    return;
                }

                let is_locked = self.is_locked || (self.config.is_locked)();
                let now = Instant::now();
                let known_info = self.device_notice_info_map();
                let mut next = self.next_notice;

                let mut allocate = || {
                    next += 1;
                    NoticeHandle(next)
                };
                let info = |dev: DeviceKey| {
                    known_info
                        .get(&dev)
                        .cloned()
                        .unwrap_or_else(|| (words::unnamed_device().to_owned(), false))
                };
                let computer = self.computer.as_ref();

                let mut ctx = DeliveryContext {
                    is_locked,
                    now,
                    device_info: &info,
                    next_handle: &mut allocate,
                    notices: &*self.config.notices,
                };

                self.phone_notices.on_notice(
                    device,
                    notice,
                    &|pic_id| computer.and_then(|comp| comp.picture(pic_id)),
                    &mut ctx,
                );
                self.next_notice = next;
            }

            Word::NoticeEnded(ended) => {
                self.phone_notices.on_notice_ended(
                    device,
                    ended.key.as_str(),
                    &*self.config.notices,
                );
            }

            Word::Playing(playing) => {
                if !self.device_may(device, TetherPower::ShowPlaying) {
                    return;
                }

                let device_name = self.device_name(device);
                let allows_control = self.device_allows_control_playing(device);
                let computer = self.computer.as_ref();

                self.media.on_phone_playing(
                    device,
                    device_name,
                    allows_control,
                    playing,
                    &|pic_id| computer.and_then(|comp| comp.picture(pic_id)),
                    Instant::now(),
                );
            }

            Word::PlayingEnded(ended) => {
                self.media
                    .on_phone_playing_ended(device, ended.player.as_str());
            }

            Word::PlayerOrder(order) => {
                if self.device_may(device, TetherPower::ControlPlaying) {
                    self.media.handle_player_order_from_phone(order);
                }
            }

            Word::Call(Call { is_on }) => {
                let may_pause = self.device_may(device, TetherPower::PauseForCalls);

                self.media.on_call(device, is_on, may_pause);
            }

            _ => {}
        }
    }

    fn device_may(&self, device: DeviceKey, power: TetherPower) -> bool {
        let key = PublicKey::new(device.0);

        self.computer.as_ref().is_some_and(|computer| {
            computer
                .known()
                .into_iter()
                .find(|known| known.key == key)
                .is_some_and(|known| known.may.has(power))
        })
    }

    fn device_allows_control_playing(&self, device: DeviceKey) -> bool {
        let key = PublicKey::new(device.0);

        self.computer.as_ref().is_some_and(|computer| {
            computer
                .known()
                .into_iter()
                .find(|known| known.key == key)
                .is_some_and(|known| known.allows.has(TetherPower::ControlPlaying))
        })
    }

    fn handle_offer(&mut self, device: DeviceKey, offer: Offering) {
        let transfer = TransferId(*offer.transfer.bytes());

        if offer.offered_as != FileOffer::Files {
            if let Some(computer) = &self.computer {
                let _ = computer.refuse(offer.transfer, TetherRefusal::NotAllowed);
            }

            return;
        }

        let names: Vec<String> = offer
            .names
            .iter()
            .map(|name| clean_text(name.as_str(), LONGEST_FILE_NAME))
            .filter(|name| !name.is_empty())
            .collect();
        let has_begun = IntoFolder::new(&self.config.downloads_folder, offer.transfer).has_begun();

        if !has_begun
            && let Err((free, needed)) = check_room(
                &self.config.downloads_folder,
                offer.bytes,
                self.config.disk_reserve,
                &self.config.room,
            )
        {
            if let Some(computer) = &self.computer {
                let _ = computer.refuse(offer.transfer, TetherRefusal::NoRoom);
            }

            self.post_no_room_here(device, None, free, needed);
            return;
        }

        let already_accepted = self
            .local
            .devices
            .get(&device)
            .is_some_and(|meta| meta.accepted_files);

        self.transfers.insert(
            transfer,
            TrackedTransfer {
                id: transfer,
                device,
                direction: TransferDirection::Incoming,
                stage: TransferStage::Offered,
                names: names.clone(),
                count: offer.count,
                bytes: offer.bytes,
                carried: 0,
                notice: None,
                last_notice_at: None,
                last_percent: None,
            },
        );

        if already_accepted {
            let _ = self.accept_transfer(transfer);
        } else {
            let device_name = self.device_name(device);
            let summary = if offer.count == 1 && !names.is_empty() {
                words::offer_one(&device_name, &names[0])
            } else {
                words::offer_many(u64::from(offer.count), &device_name)
            };
            let handle = self.next_notice_handle();

            if let Some(tracked) = self.transfers.get_mut(&transfer) {
                tracked.notice = Some(handle);
            }

            self.bound_notices
                .insert(handle, BoundNotice::Offer { transfer });
            self.config.notices.post(
                handle,
                NoticeSpec {
                    summary,
                    body: sized(offer.bytes),
                    actions: vec![
                        ("accept".to_owned(), words::accept().to_owned()),
                        ("refuse".to_owned(), words::refuse().to_owned()),
                    ],
                    persistent: true,
                    ..NoticeSpec::default()
                },
            );
        }

        self.notify_watchers();
    }

    fn handle_carry_ended(&mut self, device: DeviceKey, transfer: TransferId, how: CarryEnded) {
        let tracked = self.transfers.remove(&transfer);
        let old_notice = tracked.as_ref().and_then(|tracked| tracked.notice);

        if let Some(handle) = old_notice {
            self.bound_notices.remove(&handle);
        }

        self.local
            .pending_transfers
            .retain(|item| item.transfer != transfer);
        self.save_local();

        let device_name = self.device_name(device);

        match how {
            CarryEnded::Sent => {
                let body = tracked
                    .as_ref()
                    .map(|tracked| describe_items(&tracked.names, tracked.count))
                    .unwrap_or_default();
                let handle = old_notice.unwrap_or_else(|| self.next_notice_handle());

                self.config.notices.post(
                    handle,
                    NoticeSpec {
                        summary: words::sent_to(&device_name),
                        body,
                        ..NoticeSpec::default()
                    },
                );
            }

            CarryEnded::Arrived { names } => {
                let primary = names
                    .first()
                    .map(|name| self.config.downloads_folder.join(name))
                    .unwrap_or_else(|| self.config.downloads_folder.clone());
                let can_open = names.len() == 1 && !is_executable_or_program(&primary);
                let mut actions = vec![("show".to_owned(), words::show().to_owned())];

                if can_open {
                    actions.push(("open".to_owned(), words::open().to_owned()));
                }

                let (summary, body) = if names.len() == 1 {
                    (
                        words::received_one(&device_name),
                        clean_text(&names[0], LONGEST_FILE_NAME),
                    )
                } else {
                    (
                        words::received_many(names.len() as u64, &device_name),
                        names
                            .iter()
                            .take(3)
                            .map(|name| clean_text(name, LONGEST_FILE_NAME))
                            .collect::<Vec<_>>()
                            .join(", "),
                    )
                };
                let handle = old_notice.unwrap_or_else(|| self.next_notice_handle());

                self.bound_notices.insert(
                    handle,
                    BoundNotice::Arrived {
                        path: primary,
                        can_open,
                    },
                );
                self.config.notices.post(
                    handle,
                    NoticeSpec {
                        summary,
                        body,
                        actions,
                        ..NoticeSpec::default()
                    },
                );
            }

            CarryEnded::RefusedByThem { why } => {
                let body = match why {
                    TetherRefusal::NoRoom => words::transfer_no_room_there(&device_name),
                    TetherRefusal::NotAllowed => words::transfer_not_allowed(&device_name),
                    TetherRefusal::ByThePerson => words::transfer_declined(&device_name),
                    TetherRefusal::TooManyAtOnce => words::transfer_too_many().to_owned(),
                    TetherRefusal::Unknown => words::transfer_broken().to_owned(),
                };
                let handle = old_notice.unwrap_or_else(|| self.next_notice_handle());

                self.config.notices.post(
                    handle,
                    NoticeSpec {
                        summary: words::transfer_refused(&device_name),
                        body,
                        ..NoticeSpec::default()
                    },
                );
            }

            CarryEnded::StoppedByThem { why } => {
                let body = match why {
                    StopReason::CalledOff => words::transfer_cancelled_there(&device_name),
                    StopReason::CannotBeRead => words::transfer_unreadable().to_owned(),
                    StopReason::CannotBeWritten => words::transfer_unwritable().to_owned(),
                    StopReason::Changed => words::transfer_changed().to_owned(),
                    StopReason::Spoilt => words::transfer_spoilt().to_owned(),
                    _ => words::transfer_broken().to_owned(),
                };
                let handle = old_notice.unwrap_or_else(|| self.next_notice_handle());

                self.config.notices.post(
                    handle,
                    NoticeSpec {
                        summary: words::transfer_failed(&device_name),
                        body,
                        ..NoticeSpec::default()
                    },
                );
            }

            CarryEnded::StoppedHere { why } => {
                if why == StopReason::CalledOff {
                    if let Some(handle) = old_notice {
                        self.config.notices.close(handle);
                    }
                } else {
                    let body = match why {
                        StopReason::CannotBeWritten => words::transfer_unwritable().to_owned(),
                        StopReason::CannotBeRead => words::transfer_unreadable().to_owned(),
                        StopReason::Spoilt => words::transfer_spoilt().to_owned(),
                        StopReason::Changed => words::transfer_changed().to_owned(),
                        _ => words::transfer_broken().to_owned(),
                    };
                    let handle = old_notice.unwrap_or_else(|| self.next_notice_handle());

                    self.config.notices.post(
                        handle,
                        NoticeSpec {
                            summary: words::transfer_failed(&device_name),
                            body,
                            ..NoticeSpec::default()
                        },
                    );
                }
            }
        }
    }

    fn update_progress_notice(&mut self, transfer: TransferId, force: bool) {
        let Some(tracked) = self.transfers.get(&transfer) else {
            return;
        };
        let percent = tracked
            .carried
            .saturating_mul(100)
            .checked_div(tracked.bytes)
            .unwrap_or(0)
            .min(100) as u8;
        let now = Instant::now();

        if !force
            && tracked.last_percent == Some(percent)
            && tracked
                .last_notice_at
                .is_some_and(|at| now.saturating_duration_since(at) < PROGRESS_NOTICE_INTERVAL)
        {
            return;
        }

        let device_name = self.device_name(tracked.device);
        let done = sized(tracked.carried);
        let total = sized(tracked.bytes);

        let body = if tracked.count == 1 && !tracked.names.is_empty() {
            words::receiving_progress(&done, &tracked.names[0], &total)
        } else {
            words::receiving_many_progress(u64::from(tracked.count), &done, &total)
        };
        let existing = tracked.notice;
        let handle = existing.unwrap_or_else(|| self.next_notice_handle());

        if let Some(tracked) = self.transfers.get_mut(&transfer) {
            tracked.notice = Some(handle);
            tracked.last_notice_at = Some(now);
            tracked.last_percent = Some(percent);
        }

        self.bound_notices
            .insert(handle, BoundNotice::Transfer { transfer });
        self.config.notices.post(
            handle,
            NoticeSpec {
                summary: words::receiving(&device_name),
                body,
                actions: vec![("stop".to_owned(), words::cancel().to_owned())],
                progress: Some(percent),
                transient: true,
                silent: true,
                ..NoticeSpec::default()
            },
        );
    }

    fn post_no_room_here(
        &mut self,
        device: DeviceKey,
        replaces: Option<NoticeHandle>,
        free: u64,
        needed: u64,
    ) {
        let device_name = self.device_name(device);
        let handle = replaces.unwrap_or_else(|| self.next_notice_handle());

        self.config.notices.post(
            handle,
            NoticeSpec {
                summary: words::transfer_no_room_here(&device_name),
                body: words::transfer_no_room_here_body(sized(free), sized(needed)),
                ..NoticeSpec::default()
            },
        );
    }

    fn post_store_damaged_notice(&mut self) {
        let handle = self.next_notice_handle();

        self.config.notices.post(
            handle,
            NoticeSpec {
                icon: "dialog-warning".to_owned(),
                summary: words::store_damaged_title().to_owned(),
                body: words::store_damaged_body().to_owned(),
                ..NoticeSpec::default()
            },
        );
    }

    fn handle_notice_event(&mut self, event: NoticeEvent) {
        match event {
            NoticeEvent::Action {
                handle,
                action,
                token,
            } => {
                if self.bound_notices.contains_key(&handle) {
                    self.handle_own_notice_action(handle, &action, token);
                } else if let Some((device, word)) = self.phone_notices.on_action(handle, &action) {
                    self.tell_if_can_act(device, word);
                }
            }

            NoticeEvent::Replied { handle, text } => {
                if let Some((device, word)) = self.phone_notices.on_replied(handle, &text) {
                    self.tell_if_can_act(device, word);
                }
            }

            NoticeEvent::Closed { handle, reason } => {
                self.bound_notices.remove(&handle);

                if let Some((device, word)) = self.phone_notices.on_closed(handle, reason) {
                    self.tell_if_can_act(device, word);
                }
            }

            NoticeEvent::ServiceRestarted => {
                self.with_delivery(|phone_notices, ctx| phone_notices.on_service_restarted(ctx));
            }
        }
    }

    fn handle_own_notice_action(
        &mut self,
        handle: NoticeHandle,
        action: &str,
        token: Option<String>,
    ) {
        let Some(bound) = self.bound_notices.get(&handle) else {
            return;
        };

        match (bound, action) {
            (BoundNotice::Offer { transfer }, "accept") => {
                let transfer = *transfer;

                let _ = self.accept_transfer(transfer);

                self.notify_watchers();
            }

            (BoundNotice::Offer { transfer }, "refuse") => {
                let transfer = *transfer;

                let _ = self.refuse_transfer(transfer);

                self.notify_watchers();
            }

            (BoundNotice::Transfer { transfer }, "stop") => {
                let transfer = *transfer;

                let _ = self.stop_transfer(transfer);

                self.notify_watchers();
            }

            (BoundNotice::Arrived { path, .. }, "show" | "default") => {
                (self.config.opener)(OpenedAction::ShowFile {
                    path: path.clone(),
                    token,
                });
            }

            (BoundNotice::Arrived { path, can_open }, "open") if *can_open => {
                (self.config.opener)(OpenedAction::OpenFile {
                    path: path.clone(),
                    token,
                });
            }

            (BoundNotice::Link { address }, "open" | "default") => {
                (self.config.opener)(OpenedAction::OpenLink {
                    address: address.clone(),
                    token,
                });
            }

            (BoundNotice::Ring { .. }, "dismiss") => {
                self.bound_notices.remove(&handle);
                self.config.notices.close(handle);
            }

            _ => {}
        }
    }

    fn clear_transfers_for(&mut self, device: DeviceKey) {
        let gone: Vec<(TransferId, Option<NoticeHandle>)> = self
            .transfers
            .iter()
            .filter(|(_, tracked)| tracked.device == device)
            .map(|(id, tracked)| (*id, tracked.notice))
            .collect();

        for (id, notice) in gone {
            self.transfers.remove(&id);

            if let Some(handle) = notice {
                self.bound_notices.remove(&handle);
                self.config.notices.close(handle);
            }
        }
    }
}

trait KnownExt {
    fn has_introduced_itself_view(&self) -> bool;
}

impl KnownExt for Known {
    fn has_introduced_itself_view(&self) -> bool {
        self.allows != TetherPowers::NONE
            || self.can != TetherPowers::NONE
            || !self.system.as_str().is_empty()
            || !self.version.as_str().is_empty()
    }
}

fn describe_items(names: &[String], count: u32) -> String {
    if count == 1 && !names.is_empty() {
        names[0].clone()
    } else if names.is_empty() {
        String::new()
    } else {
        names.join(", ")
    }
}

fn supported_tether_powers() -> TetherPowers {
    TetherPowers::NONE
        | TetherPower::SendFiles
        | TetherPower::OpenLinks
        | TetherPower::SetClipboard
        | TetherPower::ShowNotices
        | TetherPower::ActOnNotices
        | TetherPower::ShowPlaying
        | TetherPower::ControlPlaying
        | TetherPower::ShowBattery
        | TetherPower::Ring
        | TetherPower::Steer
        | TetherPower::PauseForCalls
        | TetherPower::BrowseFiles
}

fn to_tether_powers(powers: Powers) -> TetherPowers {
    let mut out = TetherPowers::NONE;

    if powers.send_files {
        out = out.with(TetherPower::SendFiles);
    }

    if powers.open_links {
        out = out.with(TetherPower::OpenLinks);
    }

    if powers.set_clipboard {
        out = out.with(TetherPower::SetClipboard);
    }

    if powers.show_notices {
        out = out.with(TetherPower::ShowNotices);
    }

    if powers.act_on_notices {
        out = out.with(TetherPower::ActOnNotices);
    }

    if powers.show_playing {
        out = out.with(TetherPower::ShowPlaying);
    }

    if powers.control_playing {
        out = out.with(TetherPower::ControlPlaying);
    }

    if powers.show_battery {
        out = out.with(TetherPower::ShowBattery);
    }

    if powers.ring {
        out = out.with(TetherPower::Ring);
    }

    if powers.steer {
        out = out.with(TetherPower::Steer);
    }

    if powers.pause_for_calls {
        out = out.with(TetherPower::PauseForCalls);
    }

    if powers.browse_files {
        out = out.with(TetherPower::BrowseFiles);
    }

    out
}

fn from_tether_powers(powers: TetherPowers) -> Powers {
    Powers {
        send_files: powers.has(TetherPower::SendFiles),
        open_links: powers.has(TetherPower::OpenLinks),
        set_clipboard: powers.has(TetherPower::SetClipboard),
        show_notices: powers.has(TetherPower::ShowNotices),
        act_on_notices: powers.has(TetherPower::ActOnNotices),
        show_playing: powers.has(TetherPower::ShowPlaying),
        control_playing: powers.has(TetherPower::ControlPlaying),
        show_battery: powers.has(TetherPower::ShowBattery),
        ring: powers.has(TetherPower::Ring),
        steer: powers.has(TetherPower::Steer),
        pause_for_calls: powers.has(TetherPower::PauseForCalls),
        browse_files: powers.has(TetherPower::BrowseFiles),
    }
}

const fn from_tether_kind(kind: Kind) -> DeviceKind {
    match kind {
        Kind::Phone => DeviceKind::Phone,
        Kind::Tablet => DeviceKind::Tablet,
        Kind::Computer => DeviceKind::Computer,
        Kind::Laptop => DeviceKind::Laptop,
        Kind::Unknown => DeviceKind::Unknown,
    }
}

const fn map_code_end(why: CodeEnded) -> CodeEnd {
    match why {
        CodeEnded::Used => CodeEnd::Used,
        CodeEnded::TooOld => CodeEnd::TooOld,
        CodeEnded::WrongTry => CodeEnd::WrongTry,
        CodeEnded::TakenBack => CodeEnd::TakenBack,
    }
}

const fn map_refused(refused: Refused) -> Refusal {
    match refused {
        Refused::Unknown => Refusal::UnknownDevice,
        Refused::Away => Refusal::Away,
        Refused::NotAllowed { .. } => Refusal::NotAllowed,
        Refused::TooMuchWaits => Refusal::TooMuchWaits,
        Refused::LongerThanAWord | Refused::TooLong(_) => Refusal::TooLong,
        Refused::NoRoom { free, needed } => Refusal::NoRoom { free, needed },
        Refused::TooManyKnown => Refusal::TooManyDevices,
        Refused::Nothing => Refusal::NothingToSend,
        Refused::NoSuchTransfer | Refused::Answered => Refusal::NoSuchTransfer,
        Refused::NoChance | Refused::NotAnAddress | Refused::Stopped => Refusal::NotListening,
    }
}
