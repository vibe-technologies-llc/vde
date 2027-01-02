use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc::Receiver,
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use jiff::{Timestamp, ZonedDateTime};
use parking_lot::Mutex;
use rustix::process::Pid;
use vde_core::{Picture, Pixels, Size, path_of};
use vde_kin::{Kin, Session, sandbox_of};
use vde_programs::{Dress, Shelf};
use vde_toolkit::{
    Art,
    config::{Flash, Notifiers, Settings},
    theme::Appearance,
};
use zbus::{
    Connection, OwnedVariant, block_on, connection::Builder, fdo::DBusProxy, interface,
    message::Header, names::BusName,
};

use crate::{
    board::{Board, Said, Why, ends_at},
    chime::{LARGEST_FILE, Speaker, Wanted, is_a_sound_name},
    error::{Error, Result},
    fetching::{Fetching, Files, Looks, Sought},
    notice::{DEFAULT, LONGEST_PROGRAM, Notice, Share, Urgency, shortened},
    picture::{self, BADGE, LARGEST, art_of, face_of},
};

const NAME: &str = "org.freedesktop.Notifications";
const PLACE: &str = "/org/freedesktop/Notifications";
const CENTRE: &str = "vde.Notifications1";

const LONGEST_ICON: usize = 4096;
const WITH_ICONS: u32 = 1;
const NEVER_SHOWN: u32 = 2;

type Hints = HashMap<String, OwnedVariant>;
type Sent = (
    u32,
    String,
    String,
    String,
    u64,
    bool,
    Vec<(String, String)>,
    (i32, i32, Vec<u8>),
    (i32, i32, Vec<u8>),
    u32,
    String,
);

enum SettingsFrom {
    Person,
    #[cfg(test)]
    File(PathBuf),
    #[cfg(test)]
    Fixed(Box<Settings>),
}

enum Callers {
    PartsOf(Box<Mutex<Session>>),
    #[cfg(test)]
    Anybody,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Home {
    Outside,
    Sandbox(String),
    Unknown,
}

struct Sandboxes {
    of_a_process: fn(u32) -> Option<String>,
    of_a_caller: Mutex<HashMap<String, Home>>,
}

struct Service {
    board: Arc<Board>,
    icons: Mutex<Shelf>,
    known: Mutex<Notifiers>,
    notifiers: Option<PathBuf>,
    sandboxes: Sandboxes,
    settings: SettingsFrom,
    callers: Arc<Callers>,
    rings: Box<dyn Fn(Wanted) + Send + Sync>,
    flashes: Box<dyn Fn(&str) + Send + Sync>,
    clock: Box<dyn Fn() -> ZonedDateTime + Send + Sync>,
    fetching: Fetching,
    tickets: AtomicU64,
}

struct Centre {
    board: Arc<Board>,
    callers: Arc<Callers>,
}

struct Desktop {
    token: Box<dyn Fn() -> Option<String> + Send>,
    raises: Box<dyn Fn(&str) -> bool + Send>,
}

impl Callers {
    async fn admit(&self, header: &Header<'_>, bus: &Connection) -> bool {
        match self {
            Self::PartsOf(session) => process_of(header, bus)
                .await
                .and_then(|process| Pid::from_raw(i32::try_from(process).ok()?))
                .is_some_and(|process| session.lock().knows_the_process(process) != Kin::Stranger),

            #[cfg(test)]
            Self::Anybody => true,
        }
    }
}

impl Sandboxes {
    fn told_by(of_a_process: fn(u32) -> Option<String>) -> Self {
        Self {
            of_a_process,
            of_a_caller: Mutex::default(),
        }
    }

    async fn of(&self, header: &Header<'_>, bus: &Connection) -> Home {
        const MOST_REMEMBERED: usize = 256;

        let Some(caller) = caller_of(header) else {
            return Home::Outside;
        };

        if let Some(known) = self.of_a_caller.lock().get(&caller) {
            return known.clone();
        }

        let Some(process) = process_of(header, bus).await else {
            return Home::Unknown;
        };
        let home = (self.of_a_process)(process).map_or(Home::Outside, Home::Sandbox);
        let mut known = self.of_a_caller.lock();

        if known.len() >= MOST_REMEMBERED {
            known.clear();
        }

        known.insert(caller, home.clone());
        home
    }
}

impl Service {
    fn may_change(&self, id: u32, home: &Home) -> bool {
        match home {
            Home::Outside => true,
            Home::Sandbox(own) => self.board.is_of(id, own),
            Home::Unknown => false,
        }
    }

    fn picture_for(&self, hints: &Hints, is_round: bool) -> (Option<PathBuf>, Option<Art>) {
        let drawn = |name| sent(hints, name).map(|pixels| art_of(&pixels, is_round));
        let encoded = || {
            let bytes = said::<Vec<u8>>(hints, "x-vde-image-bytes")
                .filter(|bytes| bytes.len() <= LARGEST_FILE)?;
            let small = vde_picture::made_small(&bytes, LARGEST).ok()?;

            Some(art_of(&small.pixels, is_round))
        };

        let inside = ["image-data", "image_data"]
            .into_iter()
            .find_map(drawn)
            .or_else(encoded);

        if inside.is_some() {
            return (None, inside);
        }

        let name = ["image-path", "image_path"]
            .into_iter()
            .find_map(|name| said::<String>(hints, name))
            .unwrap_or_default();
        let themed = self
            .themed(&name, LARGEST)
            .map(|picture| face_of(&picture.copied(), is_round));

        (file_of(&name), themed.or_else(|| drawn("icon_data")))
    }

    fn badge_for(
        &self,
        app_icon: &str,
        program: &str,
        hints: &Hints,
    ) -> (Option<PathBuf>, Option<Picture>) {
        let entry = said::<String>(hints, "desktop-entry").unwrap_or_default();
        let guessed = program.to_lowercase();
        let guessed = if guessed.contains('/') { "" } else { &guessed };

        let themed = [app_icon, &entry, guessed]
            .into_iter()
            .find_map(|name| self.themed(name, BADGE));

        (file_of(app_icon), themed)
    }

    fn themed(&self, name: &str, side: u32) -> Option<Picture> {
        if name.is_empty() || is_a_file(name) {
            return None;
        }

        let settings = self.settings();
        let dress = Dress {
            theme: settings.icons.theme.clone(),
            folders: settings.folders(),
            is_on_dark: settings.appearance == Appearance::Dark,
            accent: Some(settings.accent_on_dark()),
        };
        let mut icons = self.icons.lock();

        icons.icons(&dress).drawn(name, side)
    }

    fn settings(&self) -> Settings {
        match &self.settings {
            SettingsFrom::Person => Settings::load().unwrap_or_default(),
            #[cfg(test)]
            SettingsFrom::File(path) => Settings::read(path).unwrap_or_default(),
            #[cfg(test)]
            SettingsFrom::Fixed(settings) => (**settings).clone(),
        }
    }

    fn remember(&self, sender: &str) {
        let Some(path) = &self.notifiers else {
            return;
        };

        if let Err(error) = self.known.lock().remember_in(path, sender) {
            eprintln!("vde-notifications: {sender} is not remembered: {error}");
        }
    }
}

impl Centre {
    async fn sees_who_has_left(&self, bus: &Connection) {
        let mut asking: Vec<String> = self
            .board
            .missed()
            .into_iter()
            .filter(|notice| notice.reply.is_some())
            .filter_map(|notice| notice.from)
            .collect();

        asking.sort_unstable();
        asking.dedup();

        let Ok(bus) = DBusProxy::new(bus).await else {
            return;
        };

        for name in asking {
            let is_there = match BusName::try_from(name.as_str()) {
                Ok(name) => bus.name_has_owner(name).await,
                Err(_) => continue,
            };

            if matches!(is_there, Ok(false)) {
                self.board.has_left(&name);
            }
        }
    }

    async fn admits(&self, header: &Header<'_>, bus: &Connection) -> zbus::fdo::Result<()> {
        if self.callers.admit(header, bus).await {
            Ok(())
        } else {
            Err(zbus::fdo::Error::AccessDenied(
                "only the parts of VDE look through the notifications".to_owned(),
            ))
        }
    }
}

#[interface(name = "org.freedesktop.Notifications")]
impl Service {
    fn get_capabilities(&self) -> Vec<&'static str> {
        vec![
            "actions",
            "action-icons",
            "body",
            "icon-static",
            "inline-reply",
            "persistence",
            "sound",
        ]
    }

    fn get_server_information(&self) -> (&'static str, &'static str, &'static str, &'static str) {
        ("vde-notifications", "VDE", env!("CARGO_PKG_VERSION"), "1.2")
    }

    #[allow(clippy::too_many_arguments)]
    async fn notify(
        &self,
        app_name: &str,
        replaces_id: u32,
        app_icon: &str,
        summary: &str,
        body: &str,
        actions: Vec<String>,
        hints: Hints,
        expire_timeout: i32,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] bus: &Connection,
    ) -> u32 {
        let home = self.sandboxes.of(&header, bus).await;
        let replaces_id = if self.may_change(replaces_id, &home) {
            replaces_id
        } else {
            0
        };
        let sandbox = match home {
            Home::Sandbox(own) => Some(own),
            Home::Outside | Home::Unknown => None,
        };
        let urgency = Urgency::of(said::<u8>(&hints, "urgency").unwrap_or(1));
        let plain = Notice::new(app_name, summary, body, &actions);
        let sender = sender_of(&plain.program, &hints);
        let reply =
            plain.answered_by(said::<String>(&hints, "x-kde-reply-placeholder-text").as_deref());
        let category = said::<String>(&hints, "category").unwrap_or_default();

        let is_of_a_person = reply.is_some()
            || ["im", "email", "call"]
                .iter()
                .any(|kind| category.starts_with(kind));
        let is_passing = said(&hints, "transient").unwrap_or(false);
        let share = said(&hints, "value").map(Share::of);

        let answers_the_person =
            is_passing && share.is_some() && self.callers.admit(&header, bus).await;
        let window_of = (!plain.has_a_default_action())
            .then(|| said::<String>(&hints, "desktop-entry"))
            .flatten()
            .filter(|program| is_a_program(program))
            .unwrap_or_default();

        let (picture_file, picture) = self.picture_for(&hints, is_of_a_person);
        let (badge_file, badge) = if answers_the_person {
            (None, None)
        } else {
            self.badge_for(app_icon, &sender, &hints)
        };

        let files = Files {
            picture: picture_file,
            badge: badge_file,
        };
        let awaits = (!files.is_empty()).then(|| self.tickets.fetch_add(1, Ordering::Relaxed));

        let notice = Notice {
            urgency,
            picture,
            badge,
            files: files.clone(),
            awaits,
            reply,
            has_action_icons: said(&hints, "action-icons").unwrap_or(false),
            stays_after_an_action: said(&hints, "resident").unwrap_or(false),
            is_passing,
            came: now(),
            share,
            is_a_level: answers_the_person,
            icon: shortened(app_icon, LONGEST_ICON),
            program: sender.clone(),
            from: caller_of(&header),
            sandbox,
            window_of,
            ..plain
        };

        if !answers_the_person && !sender.is_empty() {
            self.remember(&sender);
        }

        let all_settings = self.settings();
        let settings = all_settings.notifications;
        let hearing = all_settings.ease.hearing;
        let now = (self.clock)();

        let is_silenced =
            self.board.is_kept_quiet_by(&settings, &now) || settings.is_silenced(&sender);
        let is_kept_back = is_silenced && urgency != Urgency::Critical && !answers_the_person;

        let sought = |id| {
            if let Some(ticket) = awaits {
                self.fetching.seek(Sought {
                    id,
                    ticket,
                    files,
                    is_round: is_of_a_person,
                });
            }

            id
        };

        if is_kept_back || said(&hints, "x-vde-tray").unwrap_or(false) {
            return sought(self.board.miss(notice, replaces_id));
        }

        let sound = (!is_silenced || urgency == Urgency::Critical)
            .then(|| sound_of(&hints, settings.sound_theme.clone()))
            .flatten();

        if settings.sounds
            && let Some(sound) = sound.clone()
        {
            (self.rings)(sound);
        }

        if hearing.flash != Flash::Off
            && sound.is_some()
            && !self.board.is_locked()
            && !answers_the_person
        {
            let program = said::<String>(&hints, "desktop-entry")
                .filter(|program| is_a_program(program))
                .unwrap_or_default();

            (self.flashes)(&program);
        }

        let ends = if hearing.notices_stay && !answers_the_person {
            None
        } else {
            let usual =
                (settings.seconds > 0).then(|| Duration::from_secs(settings.seconds.into()));

            ends_at(Instant::now(), urgency.lasts(expire_timeout, usual))
        };

        sought(self.board.pin(notice, replaces_id, ends))
    }

    async fn close_notification(
        &self,
        id: u32,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] bus: &Connection,
    ) {
        let home = self.sandboxes.of(&header, bus).await;

        if self.may_change(id, &home) {
            self.board.close(&[id], Why::Withdrawn);
        }
    }
}

#[interface(name = "vde.Notifications1")]
impl Centre {
    fn count(&self) -> u32 {
        self.board.how_many_were_missed() as u32
    }

    async fn gather(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] bus: &Connection,
    ) -> zbus::fdo::Result<()> {
        self.admits(&header, bus).await?;
        self.board.looked_at_by(caller_of(&header));
        Ok(())
    }

    async fn look_away(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] bus: &Connection,
    ) -> zbus::fdo::Result<()> {
        self.admits(&header, bus).await?;
        self.board.looked_away_by(caller_of(&header).as_deref());
        Ok(())
    }

    async fn reply(
        &self,
        id: u32,
        text: &str,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] bus: &Connection,
    ) -> zbus::fdo::Result<()> {
        self.admits(&header, bus).await?;
        self.board.reply(id, text);
        Ok(())
    }

    async fn missed(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] bus: &Connection,
    ) -> zbus::fdo::Result<Vec<Sent>> {
        self.admits(&header, bus).await?;
        self.sees_who_has_left(bus).await;

        Ok(self.board.missed().into_iter().map(Sent::from).collect())
    }

    async fn clear(
        &self,
        ids: Vec<u32>,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] bus: &Connection,
    ) -> zbus::fdo::Result<()> {
        self.admits(&header, bus).await?;
        self.board.close(&ids, Why::Dismissed);
        Ok(())
    }

    async fn choose(
        &self,
        id: u32,
        action: &str,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] bus: &Connection,
    ) -> zbus::fdo::Result<()> {
        self.admits(&header, bus).await?;
        self.board.choose(id, action);
        Ok(())
    }

    async fn suppress_quiet_until(
        &self,
        until: i64,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] bus: &Connection,
    ) -> zbus::fdo::Result<()> {
        self.admits(&header, bus).await?;

        let until = (until > 0)
            .then(|| Timestamp::from_second(until).ok())
            .flatten();

        self.board.suppress_quiet_until(until);
        Ok(())
    }

    async fn quiet_suppressed_until(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] bus: &Connection,
    ) -> zbus::fdo::Result<i64> {
        self.admits(&header, bus).await?;

        Ok(self
            .board
            .quiet_suppressed_until()
            .map_or(0, Timestamp::as_second))
    }
}

impl From<Notice> for Sent {
    fn from(notice: Notice) -> Self {
        let pixels = |picture: Option<&Picture>| {
            picture.map_or_else(Default::default, |picture| {
                (
                    picture.size.width,
                    picture.size.height,
                    picture.bytes.to_vec(),
                )
            })
        };
        let marks = u32::from(notice.has_action_icons) * WITH_ICONS
            + u32::from(notice.was_never_shown) * NEVER_SHOWN;

        let raises = (!notice.window_of.is_empty()).then(|| (DEFAULT.to_owned(), String::new()));
        let actions = notice
            .actions
            .into_iter()
            .map(|action| (action.key, action.name))
            .chain(raises)
            .collect();

        (
            notice.id,
            notice.program,
            notice.summary,
            notice.body,
            notice.came,
            notice.urgency == Urgency::Critical,
            actions,
            pixels(notice.picture.as_ref().map(|art| &art.picture)),
            pixels(notice.badge.as_ref()),
            marks,
            notice.reply.unwrap_or_default(),
        )
    }
}

fn caller_of(header: &Header<'_>) -> Option<String> {
    header.sender().map(ToString::to_string)
}

async fn process_of(header: &Header<'_>, bus: &Connection) -> Option<u32> {
    DBusProxy::new(bus)
        .await
        .ok()?
        .get_connection_unix_process_id(header.sender()?.clone().into())
        .await
        .ok()
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

pub fn offered(board: &Arc<Board>, said: Receiver<Said>) -> Result<()> {
    let folders = vde_programs::of_data();
    let speaker = Speaker::new(folders, |clip| {
        if let Err(error) = vde_status::play(clip) {
            eprintln!("vde-notifications: no sound: {error}");
        }
    });
    let builder = served_with(
        Builder::session().name(NAME).allow_name_replacements(false),
        board,
        SettingsFrom::Person,
        Notifiers::place(),
        move |sound| speaker.ring(sound),
        |program| {
            if let Err(error) = vde_toolkit::wayland::flash_for(program) {
                eprintln!("vde-notifications: no flash: {error}");
            }
        },
        Callers::PartsOf(Box::new(Mutex::new(Session::of_this_process()))),
        sandbox_of,
        read_from_disk(),
        ZonedDateTime::now,
    );
    let bus = block_on(builder.build()).map_err(|source| Error::NotOffered {
        source: Box::new(source),
    })?;
    let desktop = Desktop {
        token: Box::new(vde_toolkit::wayland::token_to_come_to_the_front),
        raises: Box::new(brought_up),
    };
    let watched = Arc::clone(board);
    let (leaving, left_by) = (bus.clone(), Arc::clone(board));

    thread::spawn(move || {
        let heard = vde_status::names_that_leave(&leaving, |name| left_by.has_left(name));

        if let Err(error) = block_on(heard) {
            eprintln!("vde-notifications: programs that end are not heard of: {error}");
        }
    });
    thread::spawn(move || tell_of(&bus, &said, &watched, &desktop));
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn served_with<'a>(
    builder: Builder<'a>,
    board: &Arc<Board>,
    settings: SettingsFrom,
    notifiers: Option<PathBuf>,
    rings: impl Fn(Wanted) + Send + Sync + 'static,
    flashes: impl Fn(&str) + Send + Sync + 'static,
    callers: Callers,
    of_a_process: fn(u32) -> Option<String>,
    looks: Looks,
    clock: impl Fn() -> ZonedDateTime + Send + Sync + 'static,
) -> Builder<'a> {
    let (time_board, callers) = (Arc::clone(board), Arc::new(callers));

    thread::spawn(move || time_board.keep_time());

    let known = notifiers
        .as_deref()
        .map(Notifiers::load_from)
        .unwrap_or_default();
    let service = Service {
        board: Arc::clone(board),
        icons: Mutex::default(),
        known: Mutex::new(known),
        notifiers,
        sandboxes: Sandboxes::told_by(of_a_process),
        settings,
        callers: Arc::clone(&callers),
        rings: Box::new(rings),
        flashes: Box::new(flashes),
        clock: Box::new(clock),
        fetching: Fetching::into_the(board, &looks),
        tickets: AtomicU64::new(0),
    };
    let centre = Centre {
        board: Arc::clone(board),
        callers,
    };

    builder.serve_at(PLACE, service).serve_at(PLACE, centre)
}

fn sender_of(program: &str, hints: &Hints) -> String {
    if !program.is_empty() {
        return program.to_owned();
    }

    said::<String>(hints, "desktop-entry")
        .map(|name| shortened(name.trim(), LONGEST_PROGRAM))
        .unwrap_or_default()
}

fn is_a_program(name: &str) -> bool {
    const LONGEST: usize = 255;

    (1..=LONGEST).contains(&name.len())
        && !name.starts_with('.')
        && name
            .chars()
            .all(|letter| letter.is_alphanumeric() || matches!(letter, '.' | '_' | '-' | ' '))
}

fn sound_of(hints: &Hints, theme: Option<String>) -> Option<Wanted> {
    const LONGEST_PATH: usize = 4096;

    if said(hints, "suppress-sound").unwrap_or(false) {
        return None;
    }

    let data =
        said::<Vec<u8>>(hints, "x-vde-sound-bytes").filter(|bytes| bytes.len() <= LARGEST_FILE);
    let file = said::<String>(hints, "sound-file")
        .filter(|file| file.len() <= LONGEST_PATH && is_a_file(file))
        .and_then(|file| {
            if file.starts_with('/') {
                Some(PathBuf::from(file))
            } else {
                path_of(&file)
            }
        });
    let name = said::<String>(hints, "sound-name").filter(|name| is_a_sound_name(name));

    (data.is_some() || file.is_some() || name.is_some()).then_some(Wanted {
        data,
        file,
        name,
        theme,
    })
}

fn brought_up(program: &str) -> bool {
    let windows = match vde_toolkit::wayland::open_windows_now() {
        Ok(windows) => windows,

        Err(error) => {
            eprintln!("vde-notifications: the windows are not known: {error}");
            return false;
        }
    };
    let entries = vde_programs::all();

    let wanted = windows
        .iter()
        .filter(|window| vde_programs::is_the_window_of(&entries, &window.app_id, program))
        .max_by_key(|window| window.asks_to_be_seen);

    if let Some(window) = wanted {
        window.activate_and_wait();
    }

    wanted.is_some()
}

fn tell_of(bus: &Connection, said: &Receiver<Said>, board: &Board, desktop: &Desktop) {
    for said in said {
        let _ = match said {
            Said::Closed { id, why, to } => block_on(bus.emit_signal(
                to.as_deref(),
                PLACE,
                NAME,
                "NotificationClosed",
                &(id, why as u32),
            )),

            Said::Missed { count } => {
                block_on(bus.emit_signal(None::<&str>, PLACE, CENTRE, "Changed", &(count as u32,)))
            }

            Said::Chosen { id, action, to } => {
                if let Some(token) = (desktop.token)() {
                    let _ = block_on(bus.emit_signal(
                        to.as_deref(),
                        PLACE,
                        NAME,
                        "ActivationToken",
                        &(id, token),
                    ));
                }

                block_on(bus.emit_signal(
                    to.as_deref(),
                    PLACE,
                    NAME,
                    "ActionInvoked",
                    &(id, action),
                ))
            }

            Said::Replied { id, text, to } => block_on(bus.emit_signal(
                to.as_deref(),
                PLACE,
                NAME,
                "NotificationReplied",
                &(id, text),
            )),

            Said::Raise {
                id,
                program,
                closes,
            } => {
                if (desktop.raises)(&program) && closes {
                    board.close(&[id], Why::Dismissed);
                }

                Ok(())
            }
        };
    }
}

fn file_of(name: &str) -> Option<PathBuf> {
    if name.starts_with("file://") {
        path_of(name)
    } else {
        name.starts_with('/').then(|| PathBuf::from(name))
    }
}

fn read_from_disk() -> Looks {
    Arc::new(|path, side| {
        vde_picture::preview(path, side, false)
            .ok()
            .map(Picture::from)
    })
}

fn is_a_file(name: &str) -> bool {
    name.starts_with('/') || name.starts_with("file://")
}

fn sent(hints: &Hints, name: &str) -> Option<Pixels> {
    type Sent = (i32, i32, i32, bool, i32, i32, Vec<u8>);

    let (width, height, stride, has_alpha, bits, letters, bytes) =
        Sent::try_from(hints.get(name)?.try_clone().ok()?).ok()?;

    laid_out((width, height), stride, has_alpha, (bits, letters), &bytes)
}

fn laid_out(
    (width, height): (i32, i32),
    stride: i32,
    has_alpha: bool,
    (bits, letters): (i32, i32),
    bytes: &[u8],
) -> Option<Pixels> {
    const MOST_ACROSS: i32 = 4096;

    let is_known = bits == 8
        && matches!(letters, 3 | 4)
        && (1..=MOST_ACROSS).contains(&width)
        && (1..=MOST_ACROSS).contains(&height)
        && stride >= width * letters;

    if !is_known {
        return None;
    }

    let has_alpha = has_alpha && letters == 4;
    let (stride, letters) = (stride as usize, letters as usize);
    let mut pixels = Pixels::clear(Size { width, height });

    let rows = pixels
        .bytes
        .chunks_exact_mut(width as usize * Pixels::BYTES_OF_ONE);

    for (at, row) in rows.enumerate() {
        let from = bytes.get(at * stride..)?.get(..width as usize * letters)?;

        for (pixel, said) in row
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(from.chunks_exact(letters))
        {
            let alpha = if has_alpha { said[3] } else { u8::MAX };
            let laid = |part: u8| (u16::from(part) * u16::from(alpha) / 255) as u8;

            *pixel = [laid(said[2]), laid(said[1]), laid(said[0]), alpha];
        }
    }

    Some(no_larger(pixels))
}

fn no_larger(pixels: Pixels) -> Pixels {
    let Size { width, height } = pixels.size;

    let largest = i64::from(picture::LARGEST);
    let longest = i64::from(width.max(height));

    if longest <= largest {
        return pixels;
    }

    let narrowed = |length: i32| (i64::from(length) * largest / longest).max(1) as i32;
    let to = Size {
        width: narrowed(width),
        height: narrowed(height),
    };

    vde_core::scaled(&pixels, to)
}

fn said<T: TryFrom<OwnedVariant>>(hints: &Hints, name: &str) -> Option<T> {
    T::try_from(hints.get(name)?.try_clone().ok()?).ok()
}

#[cfg(test)]
mod tests {
    use std::{
        collections::HashMap,
        env, fs,
        future::poll_fn,
        os::unix::net::UnixStream,
        path::Path,
        pin::Pin,
        process::{self, Command},
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
            mpsc::{Receiver, channel},
        },
        thread,
        time::{Duration, Instant},
    };

    use futures_core::Stream;
    use jiff::{Timestamp, ZonedDateTime};
    use parking_lot::Mutex;
    use rustix::process::Pid;
    use vde_core::{Picture, Pixels, Size, address_of};
    use vde_kin::Session;
    use vde_toolkit::{
        Art,
        config::{Flash, Notifiers, Settings},
    };
    use zbus::{
        Connection, Guid, Message, MessageStream, OwnedVariant, Variant, block_on,
        connection::Builder, export::serde::Serialize, interface, message::Type, wire::DynamicType,
    };

    use super::{
        Board, CENTRE, Callers, Desktop, NAME, PLACE, Sent, SettingsFrom, laid_out, read_from_disk,
        sent, served_with, tell_of,
    };
    use crate::{
        board::{Said, Why},
        chime::Wanted,
        fetching::{HANDS, Looks},
        notice::{Notice, Urgency},
    };

    const PATIENCE: Duration = Duration::from_secs(5);

    struct Bus;

    #[interface(name = "org.freedesktop.DBus")]
    impl Bus {
        #[zbus(name = "GetConnectionUnixProcessID")]
        fn process_of(&self, name: &str) -> zbus::fdo::Result<u32> {
            name.rsplit('.')
                .next()
                .and_then(|number| number.parse().ok())
                .ok_or_else(|| zbus::fdo::Error::UnixProcessIdUnknown(name.to_owned()))
        }

        fn name_has_owner(&self, name: &str) -> bool {
            name != ":1.99"
        }
    }

    fn stand_in_sandbox_of(process: u32) -> Option<String> {
        match process {
            1001 => Some("flatpak:org.example.One".to_owned()),
            1002 => Some("flatpak:org.example.Other".to_owned()),
            _ => None,
        }
    }

    fn asked_from<T: Serialize + DynamicType>(
        client: &Connection,
        caller: &str,
        method: &str,
        said: &T,
    ) -> Message {
        let call = Message::method_call(PLACE, method)
            .interface(NAME)
            .sender(caller)
            .build(said)
            .unwrap();
        let number = call.primary_header().serial_num();
        let mut heard = MessageStream::from(client);

        block_on(async {
            client.send(&call).await.unwrap();

            loop {
                let message = poll_fn(|context| Pin::new(&mut heard).poll_next(context))
                    .await
                    .unwrap()
                    .unwrap();

                if message.header().reply_serial() == Some(number) {
                    return message;
                }
            }
        })
    }

    fn reached(board: &Arc<Board>) -> (Connection, Connection) {
        reached_with(board, SettingsFrom::Fixed(Box::default()), None)
    }

    fn reached_with(
        board: &Arc<Board>,
        settings: SettingsFrom,
        notifiers: Option<std::path::PathBuf>,
    ) -> (Connection, Connection) {
        connected(board, settings, notifiers, |_| {}, Callers::Anybody)
    }

    fn connected(
        board: &Arc<Board>,
        settings: SettingsFrom,
        notifiers: Option<std::path::PathBuf>,
        rings: impl Fn(Wanted) + Send + Sync + 'static,
        callers: Callers,
    ) -> (Connection, Connection) {
        connected_looking(board, settings, notifiers, rings, callers, read_from_disk())
    }

    fn connected_looking(
        board: &Arc<Board>,
        settings: SettingsFrom,
        notifiers: Option<std::path::PathBuf>,
        rings: impl Fn(Wanted) + Send + Sync + 'static,
        callers: Callers,
        looks: Looks,
    ) -> (Connection, Connection) {
        connected_with_flash(board, settings, notifiers, rings, |_| {}, callers, looks)
    }

    fn connected_with_flash(
        board: &Arc<Board>,
        settings: SettingsFrom,
        notifiers: Option<std::path::PathBuf>,
        rings: impl Fn(Wanted) + Send + Sync + 'static,
        flashes: impl Fn(&str) + Send + Sync + 'static,
        callers: Callers,
        looks: Looks,
    ) -> (Connection, Connection) {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let board = Arc::clone(board);

        let server = thread::spawn(move || {
            let builder = Builder::unix_stream(theirs).server(Guid::generate()).p2p();

            let served = served_with(
                builder,
                &board,
                settings,
                notifiers,
                rings,
                flashes,
                callers,
                stand_in_sandbox_of,
                looks,
                ZonedDateTime::now,
            );

            block_on(served.build()).unwrap()
        });
        let client = Builder::unix_stream(ours)
            .p2p()
            .serve_at("/org/freedesktop/DBus", Bus);
        let client = block_on(client.build()).unwrap();

        (client, server.join().unwrap())
    }

    fn notify(
        client: &Connection,
        replaces: u32,
        hints: &HashMap<&str, Variant<'_>>,
        lasts: i32,
    ) -> u32 {
        notify_as(client, "Mail", replaces, hints, lasts)
    }

    fn notify_as(
        client: &Connection,
        program: &str,
        replaces: u32,
        hints: &HashMap<&str, Variant<'_>>,
        lasts: i32,
    ) -> u32 {
        let said = (
            program,
            replaces,
            "",
            "New mail",
            "From <b>A</b>",
            vec!["default", ""],
            hints,
            lasts,
        );

        block_on(client.call_method(None::<&str>, PLACE, Some(NAME), "Notify", &said))
            .unwrap()
            .body()
            .deserialize()
            .unwrap()
    }

    #[test]
    fn a_program_in_a_sandbox_replaces_and_takes_back_only_its_own_notices() {
        const OUTSIDE: &str = ":1.5";
        const ONE: &str = ":1.1001";
        const OTHER: &str = ":1.1002";
        const NOT_KNOWN: &str = ":1.nobody";

        let (says, _said) = channel();
        let board = Arc::new(Board::new(says));
        let (client, _server) = reached(&board);
        let notify = |caller: &str, replaces: u32, summary: &str| -> u32 {
            let said = (
                "Mail",
                replaces,
                "",
                summary,
                "",
                Vec::<&str>::new(),
                HashMap::<&str, Variant<'_>>::new(),
                0,
            );

            asked_from(&client, caller, "Notify", &said)
                .body()
                .deserialize()
                .unwrap()
        };
        let closes = |caller: &str, id: u32| {
            asked_from(&client, caller, "CloseNotification", &id);
        };
        let shown = || {
            let mut shown: Vec<(u32, String)> = board
                .notices()
                .into_iter()
                .map(|notice| (notice.id, notice.summary))
                .collect();

            shown.sort();
            shown
        };

        let theirs = notify(OUTSIDE, 0, "Bank");
        let own = notify(ONE, theirs, "Fake");

        assert_ne!(own, theirs);

        closes(ONE, theirs);
        closes(OTHER, own);

        let squatting = notify(OTHER, own, "Other");

        assert_ne!(squatting, own);
        assert_eq!(
            shown(),
            [
                (theirs, "Bank".to_owned()),
                (own, "Fake".to_owned()),
                (squatting, "Other".to_owned())
            ]
        );
        assert_eq!(notify(ONE, own, "Again"), own);

        closes(ONE, own);

        assert_eq!(notify(":1.6", theirs, "Balance"), theirs);

        closes(NOT_KNOWN, theirs);

        let of_somebody = notify(NOT_KNOWN, theirs, "Somebody");

        assert_ne!(of_somebody, theirs);

        closes(OUTSIDE, of_somebody);

        closes(OUTSIDE, squatting);

        assert_eq!(shown(), [(theirs, "Balance".to_owned())]);
    }

    #[test]
    fn no_more_senders_are_remembered_than_the_list_holds_and_a_later_one_still_is() {
        const MOST: usize = 200;

        let folder = env::temp_dir().join(format!("vde-senders-{}", process::id()));
        let path = folder.join("vde/notifiers");
        let (says, _said) = channel();
        let board = Arc::new(Board::new(says));

        let (client, _server) = reached_with(
            &board,
            SettingsFrom::Fixed(Box::default()),
            Some(path.clone()),
        );
        let sends = |name: &str| notify_as(&client, name, 0, &HashMap::new(), 0);

        for number in 0..MOST {
            sends(&format!("Program {number}"));
        }

        assert_eq!(Notifiers::load_from(&path).all().len(), MOST);

        sends("One more");

        let known = Notifiers::load_from(&path);

        assert_eq!(known.all().len(), MOST);
        assert!(known.contains("One more"));
        assert!(!known.contains("Program 0"));

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_program_pins_a_notice_replaces_it_and_takes_it_back() {
        let (says, _said) = channel();
        let board = Arc::new(Board::new(says));
        let (client, _server) = reached(&board);

        let id = notify(&client, 0, &HashMap::new(), 0);
        let hints = HashMap::from([
            ("urgency", Variant::from(2_u8)),
            ("resident", Variant::from(true)),
        ]);

        assert_eq!(notify(&client, id, &hints, -1), id);

        let notices = board.notices();

        assert_eq!(notices.len(), 1);
        assert_eq!(notices[0].body, "From A");
        assert_eq!(notices[0].urgency, Urgency::Critical);
        assert!(notices[0].stays_after_an_action);

        block_on(client.call_method(None::<&str>, PLACE, Some(NAME), "CloseNotification", &id))
            .unwrap();

        assert!(board.notices().is_empty());
    }

    #[test]
    fn what_was_missed_is_handed_over_and_cleared() {
        let (says, _said) = channel();
        let board = Arc::new(Board::new(says));
        let (client, _server) = reached(&board);
        let asked = |method: &str| {
            block_on(client.call_method(None::<&str>, PLACE, Some(CENTRE), method, &())).unwrap()
        };

        let missed = Notice {
            picture: Some(Art {
                picture: Pixels::clear(Size {
                    width: 2,
                    height: 2,
                })
                .into(),
                is_wide: false,
            }),
            came: 7,
            ..Notice::new("Mail", "New", "", &["reply", "Reply"].map(str::to_owned))
        };
        let id = board.miss(missed, 0);
        let sent: Vec<Sent> = asked("Missed").body().deserialize().unwrap();
        let reply = ("reply".to_owned(), "Reply".to_owned());

        assert_eq!(asked("Count").body().deserialize::<u32>().unwrap(), 1);
        assert_eq!(
            sent,
            [(
                id,
                "Mail".to_owned(),
                "New".to_owned(),
                String::new(),
                7,
                false,
                vec![reply],
                (2, 2, vec![0; 16]),
                (0, 0, Vec::new()),
                2,
                String::new(),
            )]
        );

        block_on(client.call_method(None::<&str>, PLACE, Some(CENTRE), "Clear", &(vec![id],)))
            .unwrap();

        assert_eq!(board.how_many_were_missed(), 0);
    }

    #[test]
    fn the_centre_is_told_where_an_answer_is_asked_for_and_the_program_is_still_there() {
        let (says, said) = channel();
        let board = Arc::new(Board::new(says));
        let (client, _server) = reached(&board);
        let asking = |from: &str| Notice {
            reply: Some("Reply".to_owned()),
            from: Some(from.to_owned()),
            ..Notice::new("Chat", "Mira", "", &[])
        };
        let called = |method: &str| {
            block_on(client.call_method(None::<&str>, PLACE, Some(CENTRE), method, &())).unwrap()
        };

        let here = board.miss(asking(":1.7"), 0);
        let gone = board.miss(asking(":1.99"), 0);
        let sent: Vec<Sent> = called("Missed").body().deserialize().unwrap();
        let answers: Vec<(u32, String)> = sent.into_iter().map(|one| (one.0, one.10)).collect();

        assert_eq!(answers, [(here, "Reply".to_owned()), (gone, String::new())]);

        said.try_iter().count();

        for id in [gone, here] {
            let reply = (id, "Hello");

            block_on(client.call_method(None::<&str>, PLACE, Some(CENTRE), "Reply", &reply))
                .unwrap();
        }

        assert_eq!(
            said.try_iter().next(),
            Some(Said::Replied {
                id: here,
                text: "Hello".to_owned(),
                to: Some(":1.7".to_owned()),
            })
        );
    }

    #[test]
    fn what_comes_while_the_centre_is_open_goes_into_it_until_it_is_closed() {
        let (says, _said) = channel();
        let board = Arc::new(Board::new(says));
        let (client, _server) = reached(&board);
        let called = |method: &str| {
            block_on(client.call_method(None::<&str>, PLACE, Some(CENTRE), method, &())).unwrap();
        };
        let urgent = HashMap::from([("urgency", Variant::from(2_u8))]);

        called("Gather");
        notify(&client, 0, &urgent, -1);

        assert!(board.notices().is_empty());
        assert_eq!(board.how_many_were_missed(), 1);

        called("LookAway");
        notify(&client, 0, &urgent, -1);

        assert_eq!(board.notices().len(), 1);
        assert_eq!(board.how_many_were_missed(), 1);
    }

    #[test]
    fn a_picture_that_is_sent_is_shown_and_one_that_lies_about_its_size_is_not() {
        let red = [255, 0, 0, 0, 0, 0, 9, 9, 255, 0, 0, 0, 0, 0];
        let picture = laid_out((2, 2), 8, false, (8, 3), &red).unwrap();

        assert_eq!(picture.bytes[..8], [0, 0, 255, 255, 0, 0, 0, 255]);
        assert!(laid_out((2, 3), 8, false, (8, 3), &red).is_none());
        assert!(laid_out((3, 2), 8, false, (8, 3), &red).is_none());
        assert!(laid_out((-1, 2), 8, false, (8, 3), &red).is_none());
        assert!(laid_out((2, 2), 8, false, (16, 3), &red).is_none());

        let large = laid_out((1336, 128), 5344, true, (8, 4), &vec![200; 5344 * 128]).unwrap();

        assert_eq!((large.size.width, large.size.height), (668, 64));
    }

    #[test]
    fn a_notice_goes_when_its_time_is_over() {
        let (says, _said) = channel();
        let board = Arc::new(Board::new(says));
        let (client, _server) = reached(&board);
        let until = Instant::now() + PATIENCE;

        notify(&client, 0, &HashMap::new(), 20);

        while !board.notices().is_empty() {
            assert!(Instant::now() < until);

            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_four_channel_picture_without_alpha_is_opaque() {
        let raw = (
            2_i32,
            1_i32,
            8_i32,
            false,
            8_i32,
            4_i32,
            vec![255_u8, 0, 0, 0, 0, 255, 0, 0],
        );
        let value = OwnedVariant::try_from(Variant::from(raw)).unwrap();
        let hints = HashMap::from([("image-data".to_owned(), value)]);
        let picture = sent(&hints, "image-data").unwrap();

        assert_eq!(picture.bytes, [0, 0, 255, 255, 0, 255, 0, 255]);

        let with_alpha = laid_out((1, 1), 4, true, (8, 4), &[200, 0, 0, 0]).unwrap();

        assert_eq!(with_alpha.bytes, [0, 0, 0, 0]);
    }

    #[test]
    fn a_picture_on_a_drive_that_does_not_answer_holds_up_no_notice_and_comes_later() {
        const SOON: Duration = Duration::from_secs(10);
        const A_MOMENT: Duration = Duration::from_millis(100);
        const SENT: usize = 6;

        let (says, _said) = channel();
        let board = Arc::new(Board::new(says));
        let (answers, answered) = channel::<()>();
        let answered = Mutex::new(answered);
        let looking = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&looking);

        let looks: Looks = Arc::new(move |_, _| {
            counted.fetch_add(1, Ordering::SeqCst);

            let _ = answered.lock().recv();

            Some(Picture::from(Pixels::clear(Size {
                width: 16,
                height: 16,
            })))
        });
        let (client, _server) = connected_looking(
            &board,
            SettingsFrom::Fixed(Box::default()),
            None,
            |_| {},
            Callers::Anybody,
            looks,
        );
        let hints = HashMap::from([("image-path", Variant::from("/far/away.png"))]);
        let began = Instant::now();

        for _ in 0..SENT {
            notify(&client, 0, &hints, 0);
        }

        assert!(began.elapsed() < SOON);
        assert_eq!(board.notices().len() + board.how_many_were_missed(), SENT);

        thread::sleep(A_MOMENT);

        assert!(looking.load(Ordering::SeqCst) <= HANDS);

        drop(answers);

        let all_came = || {
            board
                .notices()
                .into_iter()
                .chain(board.missed())
                .all(|notice| notice.picture.is_some())
        };

        while !all_came() {
            assert!(began.elapsed() < PATIENCE, "a picture never came");

            thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn a_file_address_with_spaces_is_decoded_and_a_named_pipe_returns_at_once() {
        const SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1">
            <rect width="1" height="1" fill="#00ff00"/></svg>"##;

        let folder = env::temp_dir().join(format!("vde-notify-icon-{}", process::id()));
        let icon = folder.join("my icon.svg");
        let pipe = folder.join("pipe");

        let _ = fs::remove_dir_all(&folder);

        fs::create_dir_all(&folder).unwrap();
        fs::write(&icon, SVG).unwrap();

        assert!(
            Command::new("mkfifo")
                .arg(&pipe)
                .status()
                .unwrap()
                .success()
        );

        let (says, _said) = channel();
        let board = Arc::new(Board::new(says));
        let (client, _server) = reached(&board);
        let address = address_of(&icon);
        let hints = HashMap::from([("image-path", Variant::from(address.as_str()))]);

        notify(&client, 0, &hints, 0);

        let notices = once_fetched(&board);

        assert_eq!(notices.len(), 1);
        assert!(notices[0].picture.is_some());

        notify(&client, notices[0].id, &hints, 0);

        assert!(board.notices()[0].picture.is_some());

        let (done, waited) = channel();
        let pipe_path = pipe.to_string_lossy().into_owned();

        thread::spawn(move || {
            let hints = HashMap::from([("image-path", Variant::from(pipe_path.as_str()))]);

            let id = notify(&client, 0, &hints, 0);

            let _ = done.send(id);
        });

        let id = waited.recv_timeout(Duration::from_millis(500));
        let _ = fs::remove_dir_all(&folder);

        let id = id.expect("notify hung on a named pipe");
        let pipe_notice = once_fetched(&board)
            .into_iter()
            .find(|notice| notice.id == id)
            .unwrap();

        assert!(pipe_notice.picture.is_none());
    }

    #[test]
    fn a_silenced_program_goes_to_the_centre_unless_urgent_and_senders_are_remembered() {
        let folder = env::temp_dir().join(format!(
            "vde-notify-silenced-{}-{:?}",
            process::id(),
            thread::current().id()
        ));
        let settings_path = folder.join("settings.toml");
        let notifiers_path = folder.join("state/notifiers");

        fs::create_dir_all(&folder).unwrap();
        Settings::change_at(&settings_path, |settings| {
            settings.notifications.silence("Chat", true);
        })
        .unwrap();

        let (says, _said) = channel();
        let board = Arc::new(Board::new(says));
        let (client, _server) = reached_with(
            &board,
            SettingsFrom::File(settings_path),
            Some(notifiers_path.clone()),
        );

        let allowed = notify_as(&client, "Mail", 0, &HashMap::new(), 0);
        let silenced = notify_as(&client, "Chat", 0, &HashMap::new(), 0);
        let urgent = notify_as(
            &client,
            "Chat",
            0,
            &HashMap::from([("urgency", Variant::from(2_u8))]),
            0,
        );
        let osd_hints = HashMap::from([
            ("transient", Variant::from(true)),
            ("value", Variant::from(50_i32)),
        ]);
        let osd = notify_as(&client, "VDE", 0, &osd_hints, 0);

        let shown: Vec<u32> = board.notices().iter().map(|notice| notice.id).collect();
        let missed: Vec<u32> = board.missed().iter().map(|notice| notice.id).collect();

        assert_eq!(shown, [allowed, urgent, osd]);
        assert_eq!(missed, [silenced]);
        assert_eq!(
            Notifiers::load_from(&notifiers_path).all(),
            ["Chat", "Mail"]
        );

        fs::remove_dir_all(&folder).unwrap();
    }

    fn heard_as(settings: Settings) -> (Arc<Board>, Connection, Connection, Receiver<Wanted>) {
        let (says, _said) = channel();
        let board = Arc::new(Board::new(says));
        let (rings, rung) = channel();

        let (client, server) = connected(
            &board,
            SettingsFrom::Fixed(Box::new(settings)),
            None,
            move |sound| {
                let _ = rings.send(sound);
            },
            Callers::Anybody,
        );

        (board, client, server, rung)
    }

    fn named(sound: &str, urgency: u8) -> HashMap<&'static str, Variant<'_>> {
        HashMap::from([
            ("sound-name", Variant::from(sound)),
            ("urgency", Variant::from(urgency)),
        ])
    }

    #[test]
    fn a_notice_sounds_as_its_program_asks() {
        let mut settings = Settings::default();

        settings.notifications.sound_theme = Some("ocean".to_owned());

        let (_board, client, _server, rung) = heard_as(settings);
        let asked = HashMap::from([
            (
                "sound-file",
                Variant::from("file:///usr/share/my%20bell.oga"),
            ),
            ("sound-name", Variant::from("message-new-email")),
        ]);
        let hushed = HashMap::from([
            ("sound-name", Variant::from("bell")),
            ("suppress-sound", Variant::from(true)),
        ]);
        let odd = HashMap::from([
            ("sound-name", Variant::from("../../etc/passwd")),
            ("sound-file", Variant::from("relative.oga")),
        ]);

        notify(&client, 0, &HashMap::new(), 0);
        notify(&client, 0, &hushed, 0);
        notify(&client, 0, &odd, 0);
        notify(&client, 0, &asked, 0);

        assert_eq!(
            rung.try_iter().collect::<Vec<_>>(),
            [Wanted {
                data: None,
                file: Some("/usr/share/my bell.oga".into()),
                name: Some("message-new-email".to_owned()),
                theme: Some("ocean".to_owned()),
            }]
        );

        let capabilities: Vec<String> =
            block_on(client.call_method(None::<&str>, PLACE, Some(NAME), "GetCapabilities", &()))
                .unwrap()
                .body()
                .deserialize()
                .unwrap();

        assert!(capabilities.iter().any(|known| known == "sound"));
    }

    #[test]
    fn nothing_sounds_while_not_to_be_disturbed_but_what_is_urgent() {
        let mut quiet = Settings::default();
        let mut mute = Settings::default();

        quiet.notifications.is_quiet = true;
        mute.notifications.sounds = false;

        let (board, client, _server, rung) = heard_as(quiet);
        let mut osd = named("volume", 1);

        osd.insert("transient", Variant::from(true));
        osd.insert("value", Variant::from(50_i32));

        notify(&client, 0, &named("missed", 1), 0);
        notify(&client, 0, &osd, 0);
        notify(&client, 0, &named("urgent", 2), 0);

        let heard: Vec<Option<String>> = rung.try_iter().map(|wanted| wanted.name).collect();

        assert_eq!(heard, [Some("urgent".to_owned())]);
        assert_eq!(board.how_many_were_missed(), 1);

        let (_board, client, _server, rung) = heard_as(mute);

        notify(&client, 0, &named("urgent", 2), 0);

        assert!(rung.try_recv().is_err());
    }

    #[test]
    fn what_comes_while_the_screen_is_shared_or_filled_waits_unless_that_is_not_wanted() {
        let mut always = Settings::default();

        always.notifications.quiet_while_filmed = false;
        always.notifications.quiet_in_full_screen = false;

        for (settings, shows, missed) in [
            (Settings::default(), (false, false), 0),
            (Settings::default(), (true, false), 1),
            (Settings::default(), (false, true), 1),
            (always, (true, true), 0),
        ] {
            let (board, client, _server, rung) = heard_as(settings);

            board.screen_shows(shows.0, shows.1);
            notify(&client, 0, &named("message", 1), 0);
            notify(&client, 0, &named("urgent", 2), 0);

            assert_eq!(board.how_many_were_missed(), missed, "{shows:?}");
            assert_eq!(rung.try_iter().count(), 2 - missed, "{shows:?}");
        }
    }

    #[test]
    fn what_is_meant_for_the_centre_is_put_there_unheard_and_pictures_and_sounds_come_as_bytes() {
        const SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="4000" height="10">
            <rect width="4000" height="10" fill="#00ff00"/></svg>"##;

        let (board, client, _server, rung) = heard_as(Settings::default());
        let tray = HashMap::from([
            ("x-vde-tray", Variant::from(true)),
            ("sound-name", Variant::from("bell")),
        ]);
        let sent = HashMap::from([
            ("x-vde-image-bytes", Variant::from(SVG.as_bytes().to_vec())),
            ("x-vde-sound-bytes", Variant::from(vec![1_u8, 2, 3])),
        ]);

        notify(&client, 0, &tray, 0);
        notify(&client, 0, &sent, 0);

        assert_eq!(board.how_many_were_missed(), 1);
        assert!(board.notices()[0].picture.is_some());

        let heard: Vec<Option<Vec<u8>>> = rung.try_iter().map(|wanted| wanted.data).collect();

        assert_eq!(heard, [Some(vec![1, 2, 3])]);
    }

    fn once_fetched(board: &Board) -> Vec<Notice> {
        let began = Instant::now();

        loop {
            let notices = board.notices();

            if notices.iter().all(|notice| notice.awaits.is_none()) {
                return notices;
            }

            assert!(began.elapsed() < PATIENCE, "a picture never came");

            thread::sleep(Duration::from_millis(10));
        }
    }

    fn following(stream: &mut MessageStream) -> Option<zbus::Result<Message>> {
        block_on(poll_fn(|context| Pin::new(&mut *stream).poll_next(context)))
    }

    fn signals(client: &Connection) -> Receiver<Message> {
        let (hears, heard) = channel();
        let mut stream = MessageStream::from(client);

        thread::spawn(move || {
            while let Some(Ok(message)) = following(&mut stream) {
                if message.message_type() == Type::Signal && hears.send(message).is_err() {
                    return;
                }
            }
        });

        heard
    }

    fn next(heard: &Receiver<Message>) -> (String, Option<String>, Message) {
        let message = heard.recv_timeout(PATIENCE).unwrap();
        let header = message.header();
        let member = header.member().unwrap().to_string();
        let to = header.destination().map(ToString::to_string);

        (member, to, message)
    }

    fn sent_by(client: &Connection, sender: &str, hints: &HashMap<&str, Variant<'_>>) -> u32 {
        let actions = vec!["open", "Open"];
        let said = ("Mail", 0_u32, "", "New", "", actions, hints, 0);
        let message = Message::method_call(PLACE, "Notify")
            .interface(NAME)
            .sender(sender)
            .build(&said)
            .unwrap();
        let mut stream = MessageStream::from(client);

        block_on(client.send(&message)).unwrap();

        loop {
            let reply = following(&mut stream).unwrap().unwrap();

            if reply.header().reply_serial() == Some(message.primary_header().serial_num()) {
                return reply.body().deserialize().unwrap();
            }
        }
    }

    #[test]
    fn a_click_tells_the_sender_alone_a_token_and_then_the_action() {
        let (says, said) = channel();
        let board = Arc::new(Board::new(says));
        let (client, server) = reached(&board);
        let id = sent_by(&client, ":1.42", &HashMap::new());
        let heard = signals(&client);
        let watched = Arc::clone(&board);
        let desktop = Desktop {
            token: Box::new(|| Some("vde-token".to_owned())),
            raises: Box::new(|_| false),
        };

        thread::spawn(move || tell_of(&server, &said, &watched, &desktop));

        board.choose(id, "open");

        let to = Some(":1.42".to_owned());
        let (member, told, message) = next(&heard);

        assert_eq!((member.as_str(), &told), ("ActivationToken", &to));
        assert_eq!(
            message.body().deserialize::<(u32, String)>().unwrap(),
            (id, "vde-token".to_owned())
        );

        let (member, told, message) = next(&heard);

        assert_eq!((member.as_str(), &told), ("ActionInvoked", &to));
        assert_eq!(
            message.body().deserialize::<(u32, String)>().unwrap(),
            (id, "open".to_owned())
        );

        let (member, told, _) = next(&heard);

        assert_eq!((member.as_str(), &told), ("NotificationClosed", &to));
    }

    #[test]
    fn a_notice_without_an_action_brings_up_the_window_and_stays_if_there_is_none() {
        let (says, said) = channel();
        let board = Arc::new(Board::new(says));
        let (client, server) = reached(&board);
        let of = |program| HashMap::from([("desktop-entry", Variant::from(program))]);

        let notify_without_actions = |program| -> u32 {
            let hints = of(program);
            let said = ("Mail", 0_u32, "", "New", "", Vec::<&str>::new(), &hints, 0);

            block_on(client.call_method(None::<&str>, PLACE, Some(NAME), "Notify", &said))
                .unwrap()
                .body()
                .deserialize()
                .unwrap()
        };
        let there = notify_without_actions("org.example.There");
        let gone = notify_without_actions("org.example.Gone");
        let odd = notify_without_actions("../odd");

        let sent: Vec<bool> = board
            .notices()
            .into_iter()
            .map(|notice| !Sent::from(notice).6.is_empty())
            .collect();

        assert_eq!(sent, [true, true, false]);

        let (raises, raised) = channel();
        let watched = Arc::clone(&board);
        let desktop = Desktop {
            token: Box::new(|| None),
            raises: Box::new(move |program| {
                raises.send(program.to_owned()).unwrap();
                program.ends_with("There")
            }),
        };
        let heard = signals(&client);

        thread::spawn(move || tell_of(&server, &said, &watched, &desktop));

        board.choose(gone, "default");
        board.choose(there, "default");

        assert_eq!(raised.recv_timeout(PATIENCE).unwrap(), "org.example.Gone");
        assert_eq!(raised.recv_timeout(PATIENCE).unwrap(), "org.example.There");

        let (member, _, message) = next(&heard);

        assert_eq!(member, "NotificationClosed");
        assert_eq!(
            message.body().deserialize::<(u32, u32)>().unwrap(),
            (there, 2)
        );

        let left: Vec<u32> = board.notices().iter().map(|notice| notice.id).collect();

        assert_eq!(left, [gone, odd]);
    }

    fn asked_as(client: &Connection, sender: &str) -> Option<String> {
        let message = Message::method_call(PLACE, "Choose")
            .interface(CENTRE)
            .sender(sender)
            .build(&(1_u32, "open"))
            .unwrap();
        let mut stream = MessageStream::from(client);

        block_on(client.send(&message)).unwrap();

        loop {
            let reply = following(&mut stream).unwrap().unwrap();
            let header = reply.header();

            if header.reply_serial() == Some(message.primary_header().serial_num()) {
                return header.error_name().map(ToString::to_string);
            }
        }
    }

    #[test]
    fn only_a_part_of_the_session_shows_a_level_through_do_not_disturb() {
        let (says, _said) = channel();
        let board = Arc::new(Board::new(says));
        let folder = env::current_exe()
            .ok()
            .and_then(|program| program.parent().map(Path::to_path_buf));
        let session = Session::led_by(Pid::from_raw(process::id() as i32), folder);
        let mut settings = Settings::default();

        settings.notifications.is_quiet = true;

        let (client, _server) = connected(
            &board,
            SettingsFrom::Fixed(Box::new(settings)),
            None,
            |_| {},
            Callers::PartsOf(Box::new(Mutex::new(session))),
        );
        let mut part = Command::new("sleep").arg("30").spawn().unwrap();
        let notifies = |caller: &str| -> u32 {
            let said = (
                "Loudness",
                0_u32,
                "audio-volume-high",
                "Loudness",
                "",
                Vec::<&str>::new(),
                HashMap::from([
                    ("transient", Variant::from(true)),
                    ("value", Variant::from(50_i32)),
                ]),
                0_i32,
            );

            asked_from(&client, caller, "Notify", &said)
                .body()
                .deserialize()
                .unwrap()
        };

        notifies(":1.1");
        notifies(":1.nobody");

        assert!(board.notices().is_empty());

        let of_a_part = notifies(&format!(":1.{}", part.id()));
        let shown: Vec<(u32, bool)> = board
            .notices()
            .iter()
            .map(|notice| (notice.id, notice.is_a_level))
            .collect();

        assert_eq!(shown, [(of_a_part, true)]);

        part.kill().unwrap();
        part.wait().unwrap();
    }

    #[test]
    fn only_a_part_of_the_session_chooses_from_the_centre() {
        let (says, said) = channel();
        let board = Arc::new(Board::new(says));
        let folder = env::current_exe()
            .ok()
            .and_then(|program| program.parent().map(Path::to_path_buf));
        let leader = Pid::from_raw(process::id() as i32);

        let session = Session::led_by(leader, folder);
        let callers = Callers::PartsOf(Box::new(Mutex::new(session)));
        let (client, _server) = connected(
            &board,
            SettingsFrom::Fixed(Box::default()),
            None,
            |_| {},
            callers,
        );
        let mut part = Command::new("sleep").arg("30").spawn().unwrap();
        let refused = Some("org.freedesktop.DBus.Error.AccessDenied".to_owned());

        board.pin(Notice::new("Mail", "New", "", &[]), 0, None);

        assert_eq!(asked_as(&client, &format!(":1.{}", process::id())), refused);
        assert_eq!(asked_as(&client, ":1.1"), refused);
        assert!(said.try_recv().is_err());
        assert_eq!(asked_as(&client, &format!(":1.{}", part.id())), None);
        assert!(matches!(said.try_recv(), Ok(Said::Chosen { id: 1, .. })));

        part.kill().unwrap();
        part.wait().unwrap();
    }

    #[test]
    fn notices_that_stay_have_no_timeout_until_put_away_or_closed_by_their_program() {
        let (says, said) = channel();
        let board = Arc::new(Board::new(says));
        let mut settings = Settings::default();

        settings.ease.hearing.notices_stay = true;

        let (client, _server) = reached_with(&board, SettingsFrom::Fixed(Box::new(settings)), None);
        let id: u32 = block_on(client.call_method(
            Some(NAME),
            PLACE,
            Some(NAME),
            "Notify",
            &(
                "Mail",
                0_u32,
                "",
                "New message",
                "Hello",
                Vec::<&str>::new(),
                HashMap::<&str, Variant<'_>>::new(),
                1_000_i32,
            ),
        ))
        .unwrap()
        .body()
        .deserialize()
        .unwrap();

        let shown = board.shown(crate::board::Sort::Notices);

        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].notice.id, id);
        assert_eq!(board.ends_and_rests(id), Some((None, None)));

        block_on(client.call_method(Some(NAME), PLACE, Some(NAME), "CloseNotification", &(id,)))
            .unwrap();

        assert!(board.notices().is_empty());
        assert!(matches!(
            said.recv_timeout(Duration::from_secs(2)),
            Ok(Said::Closed {
                id: closed,
                why: Why::Withdrawn,
                ..
            }) if closed == id
        ));
    }

    #[test]
    fn notices_flash_when_they_would_sound_and_never_when_locked_or_quiet() {
        let run = |settings: Settings,
                   is_locked: bool,
                   hints: HashMap<&str, Variant<'_>>|
         -> Vec<String> {
            let (says, _said) = channel();
            let board = Arc::new(Board::new(says));
            let flashed = Arc::new(Mutex::new(Vec::new()));
            let heard = Arc::clone(&flashed);

            board.screen_is_locked(is_locked);

            let (client, _server) = connected_with_flash(
                &board,
                SettingsFrom::Fixed(Box::new(settings)),
                None,
                |_| {},
                move |program| heard.lock().push(program.to_owned()),
                Callers::Anybody,
                read_from_disk(),
            );

            let _: u32 = block_on(client.call_method(
                Some(NAME),
                PLACE,
                Some(NAME),
                "Notify",
                &(
                    "Mail",
                    0_u32,
                    "",
                    "New message",
                    "",
                    Vec::<&str>::new(),
                    hints,
                    -1_i32,
                ),
            ))
            .unwrap()
            .body()
            .deserialize()
            .unwrap();

            flashed.lock().clone()
        };

        let mut with_flash = Settings::default();

        with_flash.ease.hearing.flash = Flash::Window;

        assert_eq!(
            run(
                with_flash.clone(),
                false,
                HashMap::from([
                    ("sound-name", Variant::from("message-new-instant")),
                    ("desktop-entry", Variant::from("org.example.Mail")),
                ]),
            ),
            ["org.example.Mail"]
        );

        let mut without_sounds = with_flash.clone();

        without_sounds.notifications.sounds = false;

        assert_eq!(
            run(
                without_sounds,
                false,
                HashMap::from([("sound-name", Variant::from("message-new-instant"))]),
            ),
            [""]
        );

        assert_eq!(
            run(
                with_flash.clone(),
                false,
                HashMap::from([
                    ("sound-name", Variant::from("message-new-instant")),
                    ("suppress-sound", Variant::from(true)),
                ]),
            ),
            Vec::<String>::new()
        );

        assert_eq!(
            run(with_flash.clone(), false, HashMap::new()),
            Vec::<String>::new()
        );

        assert_eq!(
            run(
                with_flash.clone(),
                true,
                HashMap::from([("sound-name", Variant::from("message-new-instant"))]),
            ),
            Vec::<String>::new()
        );

        let mut quiet = with_flash;

        quiet.notifications.is_quiet = true;

        assert_eq!(
            run(
                quiet.clone(),
                false,
                HashMap::from([("sound-name", Variant::from("message-new-instant"))]),
            ),
            Vec::<String>::new()
        );

        assert_eq!(
            run(
                quiet,
                false,
                HashMap::from([
                    ("sound-name", Variant::from("message-new-instant")),
                    ("urgency", Variant::from(2_u8)),
                ]),
            ),
            [""]
        );
    }

    #[test]
    fn quiet_hours_keep_normal_notices_quiet_while_urgent_ones_still_come_through() {
        use jiff::tz::TimeZone;
        use vde_toolkit::config::{OfDay, QuietHours, Weekday};

        let at = |written: &str| {
            written
                .parse::<Timestamp>()
                .unwrap()
                .to_zoned_datetime(TimeZone::UTC)
        };
        let clock = Arc::new(Mutex::new(at("2026-05-01T21:59:00Z")));
        let mut settings = Settings::default();

        settings.notifications.quiet_hours = QuietHours {
            is_on: true,
            from: OfDay::at(22, 0),
            until: OfDay::at(7, 0),
            days: vec![Weekday::Friday],
        };

        let (says, _said) = channel();
        let board = Arc::new(Board::new(says));
        let (rings_tx, rung) = channel();
        let (ours, theirs) = UnixStream::pair().unwrap();
        let server_board = Arc::clone(&board);
        let server_clock = Arc::clone(&clock);

        let server = thread::spawn(move || {
            let builder = Builder::unix_stream(theirs).server(Guid::generate()).p2p();
            let served = served_with(
                builder,
                &server_board,
                SettingsFrom::Fixed(Box::new(settings)),
                None,
                move |sound| {
                    let _ = rings_tx.send(sound);
                },
                |_| {},
                Callers::Anybody,
                stand_in_sandbox_of,
                read_from_disk(),
                move || server_clock.lock().clone(),
            );

            block_on(served.build()).unwrap()
        });
        let client = block_on(
            Builder::unix_stream(ours)
                .p2p()
                .serve_at("/org/freedesktop/DBus", Bus)
                .build(),
        )
        .unwrap();
        let _server = server.join().unwrap();

        let send = |summary: &str, urgent: bool| {
            let mut hints: HashMap<&str, Variant<'_>> =
                HashMap::from([("sound-name", Variant::from("message-new-instant"))]);

            if urgent {
                hints.insert("urgency", Variant::from(2_u8));
            }

            let _: u32 = block_on(client.call_method(
                Some(NAME),
                PLACE,
                Some(NAME),
                "Notify",
                &(
                    "Mail",
                    0_u32,
                    "",
                    summary,
                    "body",
                    Vec::<&str>::new(),
                    hints,
                    -1_i32,
                ),
            ))
            .unwrap()
            .body()
            .deserialize()
            .unwrap();
        };

        send("Before quiet", false);

        assert_eq!(board.notices().len(), 1);
        assert!(rung.try_recv().is_ok());

        *clock.lock() = at("2026-05-01T23:00:00Z");
        send("During quiet", false);

        assert_eq!(board.notices().len(), 1);
        assert_eq!(board.missed().len(), 1);
        assert!(rung.try_recv().is_err());

        send("Urgent during quiet", true);

        assert_eq!(board.notices().len(), 2);
        assert!(rung.try_recv().is_ok());

        let end = "2026-05-02T07:00:00Z".parse::<Timestamp>().unwrap();

        block_on(client.call_method(
            Some(NAME),
            PLACE,
            Some(CENTRE),
            "SuppressQuietUntil",
            &(end.as_second(),),
        ))
        .unwrap();

        let remembered: i64 = block_on(client.call_method(
            Some(NAME),
            PLACE,
            Some(CENTRE),
            "QuietSuppressedUntil",
            &(),
        ))
        .unwrap()
        .body()
        .deserialize()
        .unwrap();

        assert_eq!(remembered, end.as_second());

        send("After manual off", false);

        assert_eq!(board.notices().len(), 3);
        assert!(rung.try_recv().is_ok());

        *clock.lock() = at("2026-05-08T23:00:00Z");
        send("Next week quiet again", false);

        assert_eq!(board.notices().len(), 3);
        assert_eq!(board.missed().len(), 2);
        assert!(rung.try_recv().is_err());
    }
}
