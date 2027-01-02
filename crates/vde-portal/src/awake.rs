use std::{
    collections::{HashMap, HashSet},
    env,
    future::poll_fn,
    path::PathBuf,
    pin::Pin,
    sync::Arc,
    thread,
    time::Duration,
};

use futures_core::Stream;
use parking_lot::{Condvar, Mutex};
use vde_config::Watch;
use vde_wayland::Awake;
use zbus::{
    Connection, MatchRule, MessageStream, ObjectPath, ObjectServer, OwnedFd, OwnedObjectPath,
    Variant, block_on, fdo, interface,
    message::{Header, Type},
    object_server::SignalEmitter,
};

use crate::{asker::is_the_portal, files::Options, service::PLACE};

pub const SAVER: &str = "org.freedesktop.ScreenSaver";
pub const SAVER_AT: [&str; 2] = ["/org/freedesktop/ScreenSaver", "/ScreenSaver"];
pub const POWER: &str = "org.freedesktop.PowerManagement";
pub const POWER_AT: &str = "/org/freedesktop/PowerManagement/Inhibit";

const RUNS: u32 = 1;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Kept {
    pub screens: bool,
    pub machine: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Wanted {
    keeps: Kept,
    program: String,
}

#[derive(Debug)]
struct Hold {
    who: Option<String>,
    program: String,
    keeps: Kept,
}

#[derive(Debug, Default)]
struct Holds {
    last: u32,
    held: HashMap<u32, Hold>,
}

#[derive(Default)]
pub struct Keeper {
    holds: Mutex<Holds>,
    waited_for: Mutex<HashSet<String>>,
    changed: Condvar,
    told_of_the_lock: Mutex<Vec<OwnedObjectPath>>,
    listeners: Mutex<Vec<Box<dyn Fn() + Send>>>,
}

pub struct ScreenSaver(pub Arc<Keeper>);

pub struct PowerManagement(pub Arc<Keeper>);

pub struct Inhibit(pub Arc<Keeper>);

struct Request {
    keeper: Arc<Keeper>,
    number: u32,
}

struct Session {
    keeper: Arc<Keeper>,
}

impl Holds {
    fn keeps(&self) -> Kept {
        self.held.values().fold(Kept::default(), |all, hold| Kept {
            screens: all.screens || hold.keeps.screens,
            machine: all.machine || hold.keeps.machine,
        })
    }
}

impl Holds {
    fn wanted(&self) -> Wanted {
        let keeps = self.keeps();
        let program = self
            .held
            .values()
            .filter(|hold| hold.keeps.screens)
            .map(|hold| hold.program.as_str())
            .min();

        Wanted {
            keeps,
            program: program.unwrap_or_default().to_owned(),
        }
    }
}

impl Keeper {
    pub fn on_change(&self, notify: impl Fn() + Send + 'static) {
        self.listeners.lock().push(Box::new(notify));
    }

    fn tell_listeners(&self) {
        for notify in self.listeners.lock().iter() {
            notify();
        }
    }

    pub fn hold(&self, who: Option<String>, program: String, keeps: Kept) -> u32 {
        const MOST_OF_A_PROGRAM: usize = 64;
        const NOTHING_IS_HELD: u32 = 0;

        let mut holds = self.holds.lock();

        if who.is_some()
            && holds.held.values().filter(|hold| hold.who == who).count() >= MOST_OF_A_PROGRAM
        {
            return NOTHING_IS_HELD;
        }

        let number = (1..=u32::MAX)
            .map(|step| holds.last.wrapping_add(step))
            .find(|number| *number != 0 && !holds.held.contains_key(number))
            .unwrap_or_default();

        holds.last = number;
        holds.held.insert(
            number,
            Hold {
                who,
                program,
                keeps,
            },
        );
        drop(holds);
        self.changed.notify_all();
        self.tell_listeners();
        number
    }

    pub fn let_go(&self, number: u32) {
        self.holds.lock().held.remove(&number);
        self.changed.notify_all();
        self.tell_listeners();
    }

    pub fn let_go_of(&self, number: u32, who: Option<&str>) {
        let is_theirs = self
            .holds
            .lock()
            .held
            .get(&number)
            .is_some_and(|hold| hold.who.as_deref() == who);

        if is_theirs {
            self.let_go(number);
        }
    }

    fn is_gone(&self, who: &str) {
        self.waited_for.lock().remove(who);
        self.holds
            .lock()
            .held
            .retain(|_, hold| hold.who.as_deref() != Some(who));
        self.changed.notify_all();
        self.tell_listeners();
    }

    pub fn keeps(&self) -> Kept {
        self.holds.lock().keeps()
    }

    pub fn works(self: Arc<Self>) {
        thread::spawn(move || {
            let (mut screens, mut machine) = (None, None);
            let mut now = Wanted::default();

            loop {
                self.does_what_is_wanted(&now, &mut screens, &mut machine);
                now = self.waits_for_other_than(&now);
            }
        });
    }

    fn does_what_is_wanted(
        &self,
        wanted: &Wanted,
        screens: &mut Option<(String, Awake)>,
        machine: &mut Option<OwnedFd>,
    ) {
        let Wanted { keeps, program } = wanted;

        screens.take_if(|(kept_for, awake)| {
            !keeps.screens || kept_for != program || !awake.is_still_kept()
        });
        machine.take_if(|_| !keeps.machine);

        if keeps.screens && screens.is_none() {
            *screens = Awake::kept(program)
                .ok()
                .map(|awake| (program.clone(), awake));
        }

        if keeps.machine && machine.is_none() {
            *machine = block_on(kept_from_sleeping_by_itself()).ok();
        }
    }

    fn waits_for_other_than(&self, before: &Wanted) -> Wanted {
        const LOOKS_AFTER_IT: Duration = Duration::from_secs(10);

        let mut holds = self.holds.lock();

        loop {
            let now = holds.wanted();

            if now != *before {
                return now;
            }

            if now == Wanted::default() {
                self.changed.wait(&mut holds);
            } else if self
                .changed
                .wait_for(&mut holds, LOOKS_AFTER_IT)
                .timed_out()
            {
                return now;
            }
        }
    }
}

#[interface(name = "org.freedesktop.ScreenSaver")]
impl ScreenSaver {
    async fn inhibit(
        &self,
        application_name: String,
        _reason: String,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] bus: &Connection,
    ) -> u32 {
        let keeps = Kept {
            screens: true,
            machine: true,
        };

        held_for_the_caller(&self.0, application_name, keeps, &header, bus).await
    }

    #[zbus(name = "UnInhibit")]
    fn un_inhibit(&self, cookie: u32, #[zbus(header)] header: Header<'_>) {
        let who = header.sender().map(|sender| sender.as_str());

        self.0.let_go_of(cookie, who);
    }

    async fn lock(&self) {
        smol::unblock(|| {
            if let Err(error) = vde_wayland::lock_the_session() {
                eprintln!("vde-portal: the session is not locked: {error}");
            }
        })
        .await;
    }

    fn simulate_user_activity(&self) {}

    fn get_active(&self) -> bool {
        is_locked()
    }

    #[zbus(signal)]
    async fn active_changed(emitter: &SignalEmitter<'_>, is_active: bool) -> zbus::Result<()>;
}

#[interface(name = "org.freedesktop.PowerManagement.Inhibit")]
impl PowerManagement {
    async fn inhibit(
        &self,
        application: String,
        _reason: String,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] bus: &Connection,
    ) -> u32 {
        let keeps = Kept {
            screens: false,
            machine: true,
        };

        held_for_the_caller(&self.0, application, keeps, &header, bus).await
    }

    #[zbus(name = "UnInhibit")]
    fn un_inhibit(&self, cookie: u32, #[zbus(header)] header: Header<'_>) {
        let who = header.sender().map(|sender| sender.as_str());

        self.0.let_go_of(cookie, who);
    }

    fn has_inhibit(&self) -> bool {
        self.0.keeps() != Kept::default()
    }
}

#[interface(name = "org.freedesktop.impl.portal.Request")]
impl Request {
    async fn close(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] bus: &Connection,
        #[zbus(object_server)] server: &ObjectServer,
    ) {
        if !is_the_portal(bus, &header).await {
            return;
        }

        self.keeper.let_go(self.number);

        if let Some(path) = header.path() {
            let _ = server.remove::<Self, _>(path).await;
        }
    }
}

#[interface(name = "org.freedesktop.impl.portal.Session")]
impl Session {
    async fn close(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] bus: &Connection,
        #[zbus(object_server)] server: &ObjectServer,
    ) {
        if !is_the_portal(bus, &header).await {
            return;
        }

        if let Some(path) = header.path() {
            self.keeper
                .told_of_the_lock
                .lock()
                .retain(|told| told.as_str() != path.as_str());

            let _ = server.remove::<Self, _>(path).await;
        }
    }

    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        1
    }
}

#[interface(name = "org.freedesktop.impl.portal.Inhibit")]
impl Inhibit {
    #[allow(clippy::too_many_arguments)]
    async fn inhibit(
        &self,
        handle: OwnedObjectPath,
        app_id: String,
        _window: String,
        flags: u32,
        _options: Options,
        #[zbus(object_server)] server: &ObjectServer,
        #[zbus(connection)] bus: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) {
        if !is_the_portal(bus, &header).await {
            return;
        }

        let number = self.0.hold(None, app_id, asked_by(flags));
        let handle: ObjectPath<'_> = handle.into();
        let request = Request {
            keeper: Arc::clone(&self.0),
            number,
        };

        if !matches!(server.at(&handle, request).await, Ok(None)) {
            self.0.let_go(number);
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn create_monitor(
        &self,
        _handle: OwnedObjectPath,
        session_handle: OwnedObjectPath,
        _app_id: String,
        _window: String,
        #[zbus(object_server)] server: &ObjectServer,
        #[zbus(connection)] bus: &Connection,
        #[zbus(header)] header: Header<'_>,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> u32 {
        const DONE: u32 = 0;
        const FAILED: u32 = 2;

        if !is_the_portal(bus, &header).await {
            return FAILED;
        }

        let handle: ObjectPath<'_> = session_handle.clone().into();
        let session = Session {
            keeper: Arc::clone(&self.0),
        };

        if !matches!(server.at(&handle, session).await, Ok(None)) {
            return FAILED;
        }

        self.0.told_of_the_lock.lock().push(session_handle);

        let _ = Self::state_changed(&emitter, handle, state_of_the_session(is_locked())).await;

        DONE
    }

    fn query_end_response(&self, _session_handle: OwnedObjectPath) {}

    #[zbus(signal)]
    async fn state_changed(
        emitter: &SignalEmitter<'_>,
        session_handle: ObjectPath<'_>,
        state: HashMap<&str, Variant<'_>>,
    ) -> zbus::Result<()>;
}

const fn asked_by(flags: u32) -> Kept {
    const SUSPEND: u32 = 4;
    const IDLE: u32 = 8;

    Kept {
        screens: flags & IDLE != 0,
        machine: flags & (SUSPEND | IDLE) != 0,
    }
}

fn state_of_the_session(is_locked: bool) -> HashMap<&'static str, Variant<'static>> {
    HashMap::from([
        ("screensaver-active", Variant::from(is_locked)),
        ("session-state", Variant::from(RUNS)),
    ])
}

fn is_open_while_there_is() -> Option<PathBuf> {
    env::var_os("VDE_OPEN_WHILE_THERE_IS").map(PathBuf::from)
}

fn is_locked() -> bool {
    is_open_while_there_is().is_some_and(|mark| !mark.exists())
}

pub fn tells_of_the_lock(bus: &Connection, keeper: &Arc<Keeper>) {
    let (bus, keeper) = (bus.clone(), Arc::clone(keeper));

    thread::spawn(move || {
        let Some(watch) = is_open_while_there_is().and_then(|mark| Watch::over(mark).ok()) else {
            return;
        };
        let mut was_locked = is_locked();

        while watch.wait().is_ok() {
            let is_locked = is_locked();

            if is_locked != was_locked {
                was_locked = is_locked;

                block_on(all_are_told_of_the_lock(&bus, &keeper, is_locked));
            }
        }
    });
}

async fn all_are_told_of_the_lock(bus: &Connection, keeper: &Keeper, is_locked: bool) {
    for place in SAVER_AT {
        let _ = bus
            .emit_signal(None::<&str>, place, SAVER, "ActiveChanged", &(is_locked,))
            .await;
    }

    let monitors = keeper.told_of_the_lock.lock().clone();

    for monitor in monitors {
        let _ = bus
            .emit_signal(
                None::<&str>,
                PLACE,
                "org.freedesktop.impl.portal.Inhibit",
                "StateChanged",
                &(monitor, state_of_the_session(is_locked)),
            )
            .await;
    }
}

async fn held_for_the_caller(
    keeper: &Arc<Keeper>,
    program: String,
    keeps: Kept,
    header: &Header<'_>,
    bus: &Connection,
) -> u32 {
    let who = header.sender().map(ToString::to_string);

    let number = keeper.hold(who.clone(), program, keeps);

    if let Some(who) = who.filter(|who| keeper.waited_for.lock().insert(who.clone())) {
        let (keeper, bus) = (Arc::clone(keeper), bus.clone());

        smol::spawn(async move {
            let _ = is_gone(&bus, &who).await;

            keeper.is_gone(&who);
        })
        .detach();
    }

    number
}

async fn is_gone(bus: &Connection, who: &str) -> zbus::Result<()> {
    let left = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender("org.freedesktop.DBus")
        .member("NameOwnerChanged")
        .arg(0, who)
        .build()?;
    let mut left = MessageStream::for_match_rule(left, bus, None).await?;
    let is_there = fdo::DBusProxy::new(bus)
        .await?
        .name_has_owner(who.try_into()?)
        .await?;

    if is_there {
        poll_fn(|context| Pin::new(&mut left).poll_next(context)).await;
    }

    Ok(())
}

async fn kept_from_sleeping_by_itself() -> zbus::Result<OwnedFd> {
    const LOGIND: &str = "org.freedesktop.login1";

    Connection::system()
        .await?
        .call_method(
            Some(LOGIND),
            "/org/freedesktop/login1",
            Some("org.freedesktop.login1.Manager"),
            "Inhibit",
            &("idle", "VDE", "A program asked for it", "block"),
        )
        .await?
        .body()
        .deserialize()
}

#[cfg(test)]
mod tests {
    use std::{os::unix::net::UnixStream, sync::Arc, thread};

    use zbus::{Connection, Guid, ObjectPath, block_on, connection::Builder};

    use super::{Inhibit, Keeper, Kept, PowerManagement, ScreenSaver, asked_by};
    use crate::{files::Options, service::PLACE, strangers};

    const SCREENS: Kept = Kept {
        screens: true,
        machine: true,
    };
    const MACHINE: Kept = Kept {
        screens: false,
        machine: true,
    };

    #[test]
    fn what_is_kept_awake_is_so_until_the_last_who_asked_lets_go_or_is_gone() {
        let keeper = Keeper::default();
        let first = keeper.hold(Some(":1.1".to_owned()), "Film".to_owned(), SCREENS);
        let second = keeper.hold(None, String::new(), MACHINE);

        keeper.hold(Some(":1.1".to_owned()), "Film".to_owned(), SCREENS);

        assert_ne!(first, second);

        keeper.let_go(first);

        assert_eq!(keeper.keeps(), SCREENS);
        assert_eq!(keeper.holds.lock().wanted().program, "Film");

        keeper.is_gone(":1.1");

        assert_eq!(keeper.keeps(), MACHINE);

        keeper.let_go(second);

        assert_eq!(keeper.keeps(), Kept::default());
    }

    fn reached(keeper: &Arc<Keeper>) -> (Connection, Connection) {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let keeper = Arc::clone(keeper);

        let server = thread::spawn(move || {
            let builder = Builder::unix_stream(theirs)
                .server(Guid::generate())
                .p2p()
                .serve_at("/ScreenSaver", ScreenSaver(Arc::clone(&keeper)))
                .serve_at("/Power", PowerManagement(Arc::clone(&keeper)))
                .serve_at(PLACE, Inhibit(keeper));

            block_on(builder.build()).unwrap()
        });
        let client = block_on(Builder::unix_stream(ours).p2p().build()).unwrap();

        (client, server.join().unwrap())
    }

    #[test]
    fn what_keeps_the_screen_lit_is_let_go_of_only_by_who_has_it() {
        const SAVER: (&str, &str, &str) =
            ("/ScreenSaver", "org.freedesktop.ScreenSaver", "UnInhibit");
        const POWER: (&str, &str, &str) = (
            "/Power",
            "org.freedesktop.PowerManagement.Inhibit",
            "UnInhibit",
        );

        let keeper = Arc::<Keeper>::default();
        let (client, _server) = reached(&keeper);
        let film = keeper.hold(Some(":1.1".to_owned()), "Film".to_owned(), SCREENS);
        let of_the_portal = keeper.hold(None, "Call".to_owned(), SCREENS);

        for at in [SAVER, POWER] {
            strangers::asked_by(&client, ":1.66", at, &film);
            strangers::asked_by(&client, ":1.66", at, &of_the_portal);
        }

        assert_eq!(keeper.holds.lock().held.len(), 2);

        strangers::asked_by(&client, ":1.1", SAVER, &film);

        assert_eq!(keeper.holds.lock().held.len(), 1);
    }

    #[test]
    fn only_the_portal_keeps_the_screen_lit_for_a_program_and_ends_that() {
        const INHIBIT: (&str, &str, &str) =
            (PLACE, "org.freedesktop.impl.portal.Inhibit", "Inhibit");
        const HANDLE: &str = "/org/freedesktop/portal/desktop/request/1_1/film";
        const CLOSE: (&str, &str, &str) = (HANDLE, "org.freedesktop.impl.portal.Request", "Close");

        let keeper = Arc::<Keeper>::default();
        let (client, server) = reached(&keeper);
        let handle = ObjectPath::try_from(HANDLE).unwrap();
        let said = (handle, "org.example.Film", "", 8_u32, Options::new());

        strangers::asked_by(&client, ":1.66", INHIBIT, &said);

        assert_eq!(keeper.keeps(), Kept::default());

        block_on(client.call_method(None::<&str>, INHIBIT.0, Some(INHIBIT.1), INHIBIT.2, &said))
            .unwrap();

        assert_eq!(keeper.keeps(), SCREENS);

        strangers::asked_by(&client, ":1.66", CLOSE, &());

        assert_eq!(keeper.keeps(), SCREENS);

        block_on(client.call_method(None::<&str>, CLOSE.0, Some(CLOSE.1), CLOSE.2, &())).unwrap();

        assert_eq!(keeper.keeps(), Kept::default());

        drop(server);
    }

    #[test]
    fn a_portal_that_keeps_from_logging_out_keeps_nothing_awake() {
        assert_eq!(asked_by(1 | 2), Kept::default());
        assert_eq!(asked_by(4), MACHINE);
        assert_eq!(asked_by(8), SCREENS);
    }

    #[test]
    fn only_the_portal_monitors_the_session_and_closes_it() {
        const MONITOR: (&str, &str, &str) = (
            PLACE,
            "org.freedesktop.impl.portal.Inhibit",
            "CreateMonitor",
        );
        const REQUEST: &str = "/org/freedesktop/portal/desktop/request/1_1/monitor";
        const SESSION: &str = "/org/freedesktop/portal/desktop/session/1_1/monitor";
        const CLOSE: (&str, &str, &str) = (SESSION, "org.freedesktop.impl.portal.Session", "Close");

        let keeper = Arc::<Keeper>::default();
        let (client, _server) = reached(&keeper);
        let request = ObjectPath::try_from(REQUEST).unwrap();
        let session = ObjectPath::try_from(SESSION).unwrap();

        let said = (request, session, "org.example.Film", "");

        let denied = strangers::asked_by(&client, ":1.66", MONITOR, &said);

        assert_eq!(denied.body().deserialize::<u32>().unwrap(), 2);
        assert!(keeper.told_of_the_lock.lock().is_empty());

        let allowed = block_on(client.call_method(
            None::<&str>,
            MONITOR.0,
            Some(MONITOR.1),
            MONITOR.2,
            &said,
        ))
        .unwrap();

        assert_eq!(allowed.body().deserialize::<u32>().unwrap(), 0);
        assert_eq!(keeper.told_of_the_lock.lock().len(), 1);

        strangers::asked_by(&client, ":1.66", CLOSE, &());

        assert_eq!(keeper.told_of_the_lock.lock().len(), 1);

        block_on(client.call_method(None::<&str>, CLOSE.0, Some(CLOSE.1), CLOSE.2, &())).unwrap();

        assert!(keeper.told_of_the_lock.lock().is_empty());
    }
}
