use std::{
    process,
    sync::{
        Arc,
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    thread,
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use zbus::{
    Connection, MatchRule, OwnedFd, OwnedObjectPath, block_on, connection::Builder, fdo::DBusProxy,
    interface, message::Type, object_server::SignalEmitter,
};

use crate::{patience::Patience, signals::Ears};

const NAMES: &str = "vde.Ongoing1";
const AT: &str = "/vde/Ongoing1";
const LONGEST_ANSWER: Duration = Duration::from_secs(2);

type Written = (u64, String, String, String, f64, bool);
type Heeds = dyn Fn(AskedOfOngoing) + Send + Sync;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ongoing {
    pub told_by: String,
    pub number: u64,
    pub program: String,
    pub what: String,
    pub about: String,
    pub share: Option<f32>,
    pub can_be_stopped: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AskedOfOngoing {
    Stop(u64),
    StopAll,
    Show,
}

#[derive(Clone, Debug)]
pub struct TellsOngoing {
    tells: Sender<Vec<Ongoing>>,
}

#[derive(Clone, Debug)]
pub struct AllOngoing {
    asks: Sender<Ask>,
}

#[derive(Clone, Debug)]
enum Ask {
    Of(String, AskedOfOngoing),
    Changed,
    Lost,
}

struct Served {
    all: Arc<Mutex<Vec<Written>>>,
    heeds: Arc<Heeds>,
}

struct Announced {
    _stays_on: Option<OwnedFd>,
    bus: Connection,
    all: Arc<Mutex<Vec<Written>>>,
}

#[interface(name = "vde.Ongoing1")]
impl Served {
    fn all(&self) -> Vec<Written> {
        self.all.lock().clone()
    }

    fn stop(&self, number: u64) {
        (self.heeds)(AskedOfOngoing::Stop(number));
    }

    fn stop_all(&self) {
        (self.heeds)(AskedOfOngoing::StopAll);
    }

    fn show(&self) {
        (self.heeds)(AskedOfOngoing::Show);
    }

    #[zbus(signal)]
    async fn changed(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
}

impl Ongoing {
    pub fn all_now() -> Vec<Self> {
        block_on(async {
            let bus = joined(None).await?;

            all_on(&bus).await
        })
        .unwrap_or_default()
    }

    pub fn stop_all_and_wait(patience: Duration) -> Vec<Self> {
        block_on(joined(None)).map_or_else(|_| Vec::new(), |bus| stopped_on(&bus, patience))
    }

    fn written(&self) -> Written {
        const UNKNOWN: f64 = -1.0;

        (
            self.number,
            self.program.clone(),
            self.what.clone(),
            self.about.clone(),
            self.share.map_or(UNKNOWN, f64::from),
            self.can_be_stopped,
        )
    }

    fn read(told_by: &str, (number, program, what, about, share, can_be_stopped): Written) -> Self {
        Self {
            told_by: told_by.to_owned(),
            number,
            program: shortened(program),
            what: shortened(what),
            about: shortened(about),
            share: (0.0..=1.0).contains(&share).then_some(share as f32),
            can_be_stopped,
        }
    }
}

impl AskedOfOngoing {
    const fn method(self) -> &'static str {
        match self {
            Self::Stop(_) => "Stop",
            Self::StopAll => "StopAll",
            Self::Show => "Show",
        }
    }
}

impl TellsOngoing {
    pub fn heeding(heeds: impl Fn(AskedOfOngoing) + Send + Sync + 'static) -> Self {
        Self::on(None, true, Arc::new(heeds))
    }

    fn on(address: Option<String>, stays_on: bool, heeds: Arc<Heeds>) -> Self {
        let (tells, told) = channel();

        thread::spawn(move || {
            while let Some(all) = once_worth_telling(&told) {
                match block_on(announced(address.as_deref(), stays_on, &all, &heeds)) {
                    Ok(announced) => announced.tells_until_done(&told),
                    Err(error) => eprintln!("what goes on is told to nobody: {error}"),
                }
            }
        });

        Self { tells }
    }

    pub fn goes_on(&self, all: Vec<Ongoing>) {
        let _ = self.tells.send(all);
    }
}

impl Announced {
    fn tells_until_done(self, told: &Receiver<Vec<Ongoing>>) {
        const BETWEEN: Duration = Duration::from_millis(250);

        let mut said_at = Instant::now();

        while let Ok(mut all) = told.recv() {
            let rests_until = said_at + BETWEEN;

            while !all.is_empty() {
                match told.recv_timeout(rests_until.saturating_duration_since(Instant::now())) {
                    Ok(later) => all = later,
                    Err(RecvTimeoutError::Timeout) => break,
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }

            if all.is_empty() {
                return;
            }

            *self.all.lock() = all.iter().map(Ongoing::written).collect();
            said_at = Instant::now();

            let _ = block_on(async {
                let served = self.bus.object_server().interface::<_, Served>(AT).await?;

                Served::changed(served.signal_emitter()).await
            });
        }
    }
}

impl AllOngoing {
    pub fn watched(told: impl Fn(Vec<Ongoing>) -> bool + Send + 'static) -> Self {
        Self::on(None, told)
    }

    fn on(address: Option<String>, told: impl Fn(Vec<Ongoing>) -> bool + Send + 'static) -> Self {
        let (asks, asked) = channel();
        let all = Self { asks: asks.clone() };

        thread::spawn(move || keep_up(address.as_deref(), &asks, &asked, &told));
        all
    }

    pub fn stop(&self, ongoing: &Ongoing) {
        self.asks_of(ongoing, AskedOfOngoing::Stop(ongoing.number));
    }

    pub fn show(&self, ongoing: &Ongoing) {
        self.asks_of(ongoing, AskedOfOngoing::Show);
    }

    fn asks_of(&self, ongoing: &Ongoing, asked: AskedOfOngoing) {
        let _ = self.asks.send(Ask::Of(ongoing.told_by.clone(), asked));
    }
}

fn once_worth_telling(told: &Receiver<Vec<Ongoing>>) -> Option<Vec<Ongoing>> {
    const WORTH_TELLING: Duration = Duration::from_millis(400);

    loop {
        let mut all = told.recv().ok()?;

        if all.is_empty() {
            continue;
        }

        let until = Instant::now() + WORTH_TELLING;

        while !all.is_empty() {
            match told.recv_timeout(until.saturating_duration_since(Instant::now())) {
                Ok(later) => all = later,
                Err(RecvTimeoutError::Timeout) => return Some(all),
                Err(RecvTimeoutError::Disconnected) => return None,
            }
        }
    }
}

async fn joined(address: Option<&str>) -> zbus::Result<Connection> {
    let builder = match address {
        Some(address) => Builder::address(address),
        None => Builder::session(),
    };

    builder.method_timeout(LONGEST_ANSWER).build().await
}

async fn announced(
    address: Option<&str>,
    stays_on: bool,
    ongoing: &[Ongoing],
    heeds: &Arc<Heeds>,
) -> zbus::Result<Announced> {
    let all = Arc::new(Mutex::new(ongoing.iter().map(Ongoing::written).collect()));
    let served = Served {
        all: Arc::clone(&all),
        heeds: Arc::clone(heeds),
    };
    let bus = joined(address).await?;

    bus.object_server().at(AT, served).await?;
    bus.request_name(format!("{NAMES}.p{}", process::id()))
        .await?;

    let stays_on = if stays_on {
        kept_on(ongoing).await.ok()
    } else {
        None
    };

    Ok(Announced {
        _stays_on: stays_on,
        bus,
        all,
    })
}

async fn kept_on(ongoing: &[Ongoing]) -> zbus::Result<OwnedFd> {
    const LOGIND: &str = "org.freedesktop.login1";
    const AGAINST: &str = "idle:shutdown";

    let (who, why) = ongoing
        .first()
        .map_or(("VDE", ""), |first| (&*first.program, &*first.what));

    Connection::system()
        .await?
        .call_method(
            Some(LOGIND),
            "/org/freedesktop/login1",
            Some("org.freedesktop.login1.Manager"),
            "Inhibit",
            &(AGAINST, who, why, "block"),
        )
        .await?
        .body()
        .deserialize()
}

fn stopped_on(bus: &Connection, patience: Duration) -> Vec<Ongoing> {
    const BETWEEN: Duration = Duration::from_millis(60);

    let until = Instant::now() + patience;
    let mut all = block_on(all_on(bus)).unwrap_or_default();

    if all.is_empty() || all.iter().any(|ongoing| !ongoing.can_be_stopped) {
        return all;
    }

    for ongoing in &all {
        let _ = block_on(asked_of(bus, &ongoing.told_by, AskedOfOngoing::StopAll));
    }

    while !all.is_empty() && Instant::now() < until {
        thread::sleep(BETWEEN);
        all = block_on(all_on(bus)).unwrap_or_default();
    }

    thread::sleep(BETWEEN);
    all
}

fn keep_up(
    address: Option<&str>,
    asks: &Sender<Ask>,
    asked: &Receiver<Ask>,
    told: &impl Fn(Vec<Ongoing>) -> bool,
) {
    let mut patience = Patience::default();

    loop {
        if let Ok(bus) = block_on(joined(address)) {
            let (asks, heard_on) = (asks.clone(), bus.clone());

            thread::spawn(move || {
                let _ = block_on(listen(&heard_on, &asks));
                let _ = asks.send(Ask::Lost);
            });

            if !follow(&bus, asked, told) {
                return;
            }
        }

        if !told(Vec::new()) {
            return;
        }

        thread::sleep(patience.waits());
    }
}

fn follow(bus: &Connection, asked: &Receiver<Ask>, told: &impl Fn(Vec<Ongoing>) -> bool) -> bool {
    let mut known = Vec::new();

    loop {
        let all = block_on(all_on(bus)).unwrap_or_default();

        if all != known && !told(all.clone()) {
            return false;
        }

        known = all;

        let Ok(first) = asked.recv() else {
            return false;
        };

        for ask in std::iter::once(first).chain(asked.try_iter()) {
            match ask {
                Ask::Lost => return true,
                Ask::Changed => {}

                Ask::Of(name, asked) => {
                    let _ = block_on(asked_of(bus, &name, asked));
                }
            }
        }
    }
}

async fn asked_of(bus: &Connection, name: &str, asked: AskedOfOngoing) -> zbus::Result<()> {
    let method = asked.method();

    match asked {
        AskedOfOngoing::Stop(number) => {
            bus.call_method(Some(name), AT, Some(NAMES), method, &(number,))
                .await
        }

        AskedOfOngoing::StopAll | AskedOfOngoing::Show => {
            bus.call_method(Some(name), AT, Some(NAMES), method, &())
                .await
        }
    }
    .map(drop)
}

async fn all_on(bus: &Connection) -> zbus::Result<Vec<Ongoing>> {
    const MOST: usize = 32;

    let names = DBusProxy::new(bus).await?.list_names().await?;
    let mut all = Vec::new();

    for name in names {
        let is_one = name
            .as_str()
            .strip_prefix(NAMES)
            .is_some_and(|rest| rest.starts_with('.'));

        if !is_one {
            continue;
        }

        let answer = bus
            .call_method(Some(name.as_str()), AT, Some(NAMES), "All", &())
            .await
            .and_then(|answer| answer.body().deserialize::<Vec<Written>>());

        if let Ok(written) = answer {
            all.extend(
                written
                    .into_iter()
                    .map(|written| Ongoing::read(name.as_str(), written)),
            );
        }
    }

    all.truncate(MOST);
    Ok(all)
}

async fn listen(bus: &Connection, asks: &Sender<Ask>) -> zbus::Result<()> {
    let changed = MatchRule::builder()
        .msg_type(Type::Signal)
        .interface(NAMES)
        .member("Changed")
        .path(OwnedObjectPath::try_from(AT)?)
        .build()?;
    let owned = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender("org.freedesktop.DBus")
        .member("NameOwnerChanged")
        .arg0ns(NAMES)
        .build()?;

    let ears = Ears::open(bus, [changed, owned]).await?;

    if asks.send(Ask::Changed).is_ok() {
        ears.hear(|_| asks.send(Ask::Changed).is_ok()).await;
    }

    Ok(())
}

fn shortened(text: String) -> String {
    const LONGEST: usize = 300;

    match text.char_indices().nth(LONGEST) {
        Some((end, _)) => text[..end].to_owned(),
        None => text,
    }
}

#[cfg(test)]
mod tests {
    use std::{
        sync::{
            Arc,
            mpsc::{Receiver, channel},
        },
        time::Duration,
    };

    use zbus::block_on;

    use super::{AllOngoing, AskedOfOngoing, Ongoing, TellsOngoing, joined, stopped_on};
    use crate::private_bus::Bus;

    const PATIENCE: Duration = Duration::from_secs(5);

    fn watched(bus: &Bus) -> (AllOngoing, Receiver<Vec<Ongoing>>) {
        let (told, heard) = channel();
        let all = AllOngoing::on(Some(bus.address.clone()), move |all| told.send(all).is_ok());

        (all, heard)
    }

    fn copying(share: f32) -> Ongoing {
        Ongoing {
            number: 3,
            program: "Files".to_owned(),
            what: "Copying a film".to_owned(),
            about: "To Backup".to_owned(),
            share: Some(share),
            can_be_stopped: true,
            ..Ongoing::default()
        }
    }

    fn until(heard: &Receiver<Vec<Ongoing>>, is_so: impl Fn(&[Ongoing]) -> bool) -> Vec<Ongoing> {
        loop {
            let all = heard.recv_timeout(PATIENCE).unwrap();

            if is_so(&all) {
                return all;
            }
        }
    }

    #[test]
    #[ignore = "needs dbus-daemon"]
    fn what_goes_on_is_seen_by_others_is_stopped_from_there_and_is_gone_once_it_is_done() {
        let bus = Bus::new("ongoing-seen");
        let (all, heard) = watched(&bus);
        let (asked, was_asked) = channel();

        let tells = TellsOngoing::on(
            Some(bus.address.clone()),
            false,
            Arc::new(move |of| {
                let _ = asked.send(of);
            }),
        );

        tells.goes_on(vec![copying(0.25)]);

        let seen = until(&heard, |all| !all.is_empty()).remove(0);

        assert_eq!(
            Ongoing {
                told_by: String::new(),
                ..seen.clone()
            },
            copying(0.25)
        );

        tells.goes_on(vec![copying(0.5)]);
        until(&heard, |all| all[0].share == Some(0.5));
        all.stop(&seen);

        assert_eq!(
            was_asked.recv_timeout(PATIENCE),
            Ok(AskedOfOngoing::Stop(3))
        );

        tells.goes_on(Vec::new());

        assert!(until(&heard, <[_]>::is_empty).is_empty());
    }

    #[test]
    #[ignore = "needs dbus-daemon"]
    fn all_is_stopped_and_waited_for_and_what_does_not_stop_is_told() {
        let bus = Bus::new("ongoing-stopped");
        let (_all, heard) = watched(&bus);
        let (stops, told_to_stop) = channel();

        let tells = TellsOngoing::on(
            Some(bus.address.clone()),
            false,
            Arc::new(move |_| {
                let _ = stops.send(());
            }),
        );

        tells.goes_on(vec![copying(0.0)]);
        until(&heard, |all| !all.is_empty());

        let connection = block_on(joined(Some(&bus.address))).unwrap();
        let still = stopped_on(&connection, Duration::from_millis(200));

        assert_eq!(still.len(), 1);

        told_to_stop.recv_timeout(PATIENCE).unwrap();

        let ends = std::thread::spawn(move || {
            told_to_stop.recv_timeout(PATIENCE).unwrap();
            tells.goes_on(Vec::new());
        });

        assert!(stopped_on(&connection, PATIENCE).is_empty());

        ends.join().unwrap();
    }

    #[test]
    #[ignore = "needs dbus-daemon"]
    fn what_is_over_in_a_moment_is_never_told() {
        let bus = Bus::new("ongoing-short");
        let (_all, heard) = watched(&bus);
        let tells = TellsOngoing::on(Some(bus.address.clone()), false, Arc::new(|_| {}));

        tells.goes_on(vec![copying(0.0)]);
        tells.goes_on(Vec::new());

        assert!(heard.recv_timeout(Duration::from_millis(900)).is_err());
    }

    #[test]
    fn a_share_that_is_none_is_unknown_and_what_is_told_without_end_is_cut() {
        let endless = "x".repeat(4_096);
        let written = |share| {
            (
                1,
                endless.clone(),
                String::new(),
                String::new(),
                share,
                true,
            )
        };

        for share in [-1.0, 1.5, f64::NAN] {
            assert_eq!(Ongoing::read("a", written(share)).share, None);
        }

        let read = Ongoing::read("a", written(0.5));

        assert_eq!(read.share, Some(0.5));
        assert_eq!(read.program.len(), 300);
        assert_eq!(Ongoing::default().written().4, -1.0);
    }
}
