mod faults;

use std::{
    collections::HashMap,
    fmt,
    future::poll_fn,
    sync::{
        Arc,
        mpsc::{Receiver, Sender, channel},
    },
    task::{Poll, Waker},
    thread,
    time::Duration,
};

use parking_lot::Mutex;
use vde_buds::{Buds, Control, SERVICE};
use vde_core::Secret;
use zbus::{
    Connection, DBusError, MatchRule, OwnedObjectPath, Variant, block_on, connection::Builder,
    interface, message::Type,
};

pub use crate::bluetooth::faults::{AdapterFault, PeerFault};
use crate::{
    bluetooth::faults::{Step, is_blocked, is_paired_already},
    buds::{PROFILE_AT, Profile, Wearables},
    patience::Patience,
    radio,
    said::{Said, taken},
    signals::Ears,
    words,
};

const BLUEZ: &str = "org.bluez";
const ADAPTER: &str = "org.bluez.Adapter1";
const DEVICE: &str = "org.bluez.Device1";
const BATTERY: &str = "org.bluez.Battery1";
const AGENTS: &str = "org.bluez.AgentManager1";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
const AGENT_AT: &str = "/vde/agent";

type Objects = HashMap<OwnedObjectPath, HashMap<String, Said>>;
type Names = Arc<Mutex<HashMap<OwnedObjectPath, String>>>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sort {
    Headphones,
    Keyboard,
    Mouse,
    Phone,
    #[default]
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Peer {
    pub name: String,
    pub sort: Sort,
    pub is_known: bool,
    pub is_joined: bool,
    pub battery: Option<u8>,
    pub buds: Option<Buds>,
    tells_of_itself: bool,
    is_of_apple: bool,
    path: OwnedObjectPath,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bluetooth {
    pub is_on: bool,
    pub is_looking: bool,
    pub peers: Vec<Peer>,
    adapter: OwnedObjectPath,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Asking {
    Confirm(String),
    TypeThere(String),
    Pin,
    Passkey,
    Join,
    Service(&'static str),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Yes,
    Text(Secret),
    No,
}

#[derive(Clone, Debug)]
pub struct Question {
    pub device: Option<String>,
    pub asking: Asking,
    holder: Arc<Holder>,
}

#[derive(Clone, Debug)]
pub enum Told {
    State(Option<Bluetooth>),
    Asked(Question),
    AskedNoMore,
    Failed(AdapterFault),
    Ended(Peer, Option<PeerFault>),
}

#[derive(Clone, Debug)]
pub struct Radio {
    asks: Sender<Ask>,
}

#[derive(Clone, Debug)]
enum Ask {
    Turn(bool),
    Look(bool),
    Join(Peer),
    Leave(Peer),
    Forget(Peer),
    Hear(Peer, Control),
    Worn,
    Changed,
    OwnerChanged,
    Lost,
}

#[derive(Clone, Debug)]
enum Outcome {
    Answered(Answer),
    Canceled,
    Rejected,
}

#[derive(Default)]
struct Waiting {
    is_resolved: bool,
    outcome: Option<Outcome>,
    waker: Option<Waker>,
    heard: Option<Sender<Answer>>,
}

struct Holder(Arc<Mutex<Waiting>>);

struct ActiveGuard<'a> {
    open: &'a Mutex<Option<Arc<Mutex<Waiting>>>>,
    waiting: Arc<Mutex<Waiting>>,
}

#[derive(Debug, DBusError)]
#[zbus(prefix = "org.bluez.Error")]
enum Refused {
    #[zbus(error)]
    ZBus(zbus::Error),
    Rejected(String),
    Canceled(String),
}

struct Agent<T: Fn(Told) -> bool> {
    told: Arc<T>,
    names: Names,
    open: Mutex<Option<Arc<Mutex<Waiting>>>>,
}

impl fmt::Debug for Holder {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Holder")
    }
}

impl Drop for Holder {
    fn drop(&mut self) {
        resolve(&self.0, Outcome::Rejected);
    }
}

impl Drop for ActiveGuard<'_> {
    fn drop(&mut self) {
        let mut open = self.open.lock();

        if open
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, &self.waiting))
        {
            *open = None;
        }
    }
}

impl<T: Fn(Told) -> bool> Drop for Agent<T> {
    fn drop(&mut self) {
        if let Some(waiting) = self.open.lock().take() {
            resolve(&waiting, Outcome::Canceled);
            (self.told)(Told::AskedNoMore);
        }
    }
}

impl Asking {
    pub const fn wants_an_answer(&self) -> bool {
        !matches!(self, Self::TypeThere(_))
    }

    pub const fn wants_text(&self) -> bool {
        matches!(self, Self::Pin | Self::Passkey)
    }

    pub fn accepts(&self, text: &str) -> bool {
        match self {
            Self::Pin => (1..=16).contains(&text.chars().count()),
            Self::Passkey => passkey_of(text).is_some(),
            _ => false,
        }
    }
}

impl Question {
    pub fn asked(device: Option<String>, asking: Asking) -> (Self, Receiver<Answer>) {
        let (says, heard) = channel();
        let waiting = Arc::new(Mutex::new(Waiting {
            is_resolved: false,
            outcome: None,
            waker: None,
            heard: Some(says),
        }));

        (
            Self {
                device,
                asking,
                holder: Arc::new(Holder(waiting)),
            },
            heard,
        )
    }

    pub fn answer(&self, answer: Answer) {
        resolve(&self.holder.0, Outcome::Answered(answer));
    }
}

fn resolve(waiting: &Mutex<Waiting>, outcome: Outcome) {
    let (waker, told) = {
        let mut waiting = waiting.lock();

        if waiting.is_resolved {
            return;
        }

        waiting.is_resolved = true;

        if let Some(heard) = waiting.heard.take() {
            let answer = match outcome {
                Outcome::Answered(answer) => answer,
                Outcome::Canceled | Outcome::Rejected => Answer::No,
            };

            (waiting.waker.take(), Some((heard, answer)))
        } else {
            waiting.outcome = Some(outcome);
            (waiting.waker.take(), None)
        }
    };

    if let Some((heard, answer)) = told {
        let _ = heard.send(answer);
    }

    if let Some(waker) = waker {
        waker.wake();
    }
}

async fn awaited(waiting: &Arc<Mutex<Waiting>>) -> Outcome {
    poll_fn(|context| {
        let mut waiting = waiting.lock();

        match waiting.outcome.take() {
            Some(outcome) => Poll::Ready(outcome),

            None => {
                waiting.waker = Some(context.waker().clone());
                Poll::Pending
            }
        }
    })
    .await
}

#[interface(name = "org.bluez.Agent1")]
impl<T: Fn(Told) -> bool + Send + Sync + 'static> Agent<T> {
    fn release(&self) {
        self.end_open();
    }

    async fn request_pin_code(
        &self,
        #[zbus(connection)] connection: &Connection,
        device: OwnedObjectPath,
    ) -> Result<String, Refused> {
        match self.ask(connection, device, Asking::Pin).await? {
            Answer::Text(pin) if Asking::Pin.accepts(pin.reveal()) => Ok(pin.reveal().to_owned()),
            _ => Err(Refused::Rejected("not a valid PIN".to_owned())),
        }
    }

    async fn display_pin_code(
        &self,
        #[zbus(connection)] connection: &Connection,
        device: OwnedObjectPath,
        code: String,
    ) {
        self.show(connection, device, code).await;
    }

    async fn request_passkey(
        &self,
        #[zbus(connection)] connection: &Connection,
        device: OwnedObjectPath,
    ) -> Result<u32, Refused> {
        match self.ask(connection, device, Asking::Passkey).await? {
            Answer::Text(text) => passkey_of(text.reveal())
                .ok_or_else(|| Refused::Rejected("not a valid passkey".to_owned())),

            _ => Err(Refused::Rejected("not a valid passkey".to_owned())),
        }
    }

    async fn display_passkey(
        &self,
        #[zbus(connection)] connection: &Connection,
        device: OwnedObjectPath,
        number: u32,
        _typed: u16,
    ) {
        self.show(connection, device, format!("{number:06}")).await;
    }

    async fn request_confirmation(
        &self,
        #[zbus(connection)] connection: &Connection,
        device: OwnedObjectPath,
        number: u32,
    ) -> Result<(), Refused> {
        self.agreed(connection, device, Asking::Confirm(format!("{number:06}")))
            .await
    }

    async fn request_authorization(
        &self,
        #[zbus(connection)] connection: &Connection,
        device: OwnedObjectPath,
    ) -> Result<(), Refused> {
        self.agreed(connection, device, Asking::Join).await
    }

    async fn authorize_service(
        &self,
        #[zbus(connection)] connection: &Connection,
        device: OwnedObjectPath,
        service: String,
    ) -> Result<(), Refused> {
        self.agreed(connection, device, Asking::Service(service_name(&service)))
            .await
    }

    fn cancel(&self) {
        self.end_open();
    }
}

impl<T: Fn(Told) -> bool> Agent<T> {
    fn new(told: Arc<T>, names: Names) -> Self {
        Self {
            told,
            names,
            open: Mutex::default(),
        }
    }

    fn end_open(&self) {
        if let Some(waiting) = self.open.lock().take() {
            resolve(&waiting, Outcome::Canceled);
        }

        (self.told)(Told::AskedNoMore);
    }

    async fn name_of(&self, connection: &Connection, device: &OwnedObjectPath) -> Option<String> {
        if let Some(name) = self.names.lock().get(device).cloned() {
            return Some(name);
        }

        let said: Said = connection
            .call_method(Some(BLUEZ), device, Some(PROPERTIES), "GetAll", &(DEVICE,))
            .await
            .ok()?
            .body()
            .deserialize()
            .ok()?;

        device_name(&said)
    }

    async fn show(&self, connection: &Connection, device: OwnedObjectPath, number: String) {
        if self.open.lock().is_some() {
            return;
        }

        let name = self.name_of(connection, &device).await;

        if self.open.lock().is_some() {
            return;
        }

        let waiting = Arc::new(Mutex::new(Waiting::default()));

        (self.told)(Told::Asked(Question {
            device: name,
            asking: Asking::TypeThere(number),
            holder: Arc::new(Holder(waiting)),
        }));
    }

    async fn agreed(
        &self,
        connection: &Connection,
        device: OwnedObjectPath,
        asking: Asking,
    ) -> Result<(), Refused> {
        match self.ask(connection, device, asking).await? {
            Answer::Yes => Ok(()),
            Answer::Text(_) | Answer::No => Err(Refused::Rejected("not wanted".to_owned())),
        }
    }

    async fn ask(
        &self,
        connection: &Connection,
        device: OwnedObjectPath,
        asking: Asking,
    ) -> Result<Answer, Refused> {
        let waiting = Arc::new(Mutex::new(Waiting::default()));

        {
            let mut open = self.open.lock();

            if open.is_some() {
                return Err(Refused::Rejected(
                    "another question is already open".to_owned(),
                ));
            }

            *open = Some(Arc::clone(&waiting));
        }

        let _guard = ActiveGuard {
            open: &self.open,
            waiting: Arc::clone(&waiting),
        };
        let name = self.name_of(connection, &device).await;

        if waiting.lock().is_resolved {
            return match awaited(&waiting).await {
                Outcome::Canceled => Err(Refused::Canceled("called off".to_owned())),

                Outcome::Rejected | Outcome::Answered(_) => {
                    Err(Refused::Rejected("not wanted".to_owned()))
                }
            };
        }

        let question = Question {
            device: name,
            asking,
            holder: Arc::new(Holder(Arc::clone(&waiting))),
        };

        if !(self.told)(Told::Asked(question)) {
            resolve(&waiting, Outcome::Rejected);
        }

        match awaited(&waiting).await {
            Outcome::Answered(Answer::No) | Outcome::Rejected => {
                Err(Refused::Rejected("not wanted".to_owned()))
            }

            Outcome::Canceled => Err(Refused::Canceled("called off".to_owned())),
            Outcome::Answered(answer) => Ok(answer),
        }
    }
}

impl Sort {
    fn of(icon: &str) -> Self {
        match icon {
            "audio-headphones" | "audio-headset" | "audio-card" => Self::Headphones,
            "input-keyboard" => Self::Keyboard,
            "input-mouse" | "input-tablet" => Self::Mouse,
            "phone" => Self::Phone,
            _ => Self::Other,
        }
    }
}

impl Peer {
    pub fn unknown(name: impl Into<String>, sort: Sort, address: &str) -> Self {
        let path = format!("/org/bluez/hci0/dev_{}", address.replace(':', "_"));

        Self {
            name: name.into(),
            sort,
            is_known: true,
            is_joined: false,
            battery: None,
            buds: None,
            tells_of_itself: false,
            is_of_apple: false,
            path: OwnedObjectPath::try_from(path).unwrap_or_default(),
        }
    }

    pub fn address(&self) -> Option<String> {
        let (_, address) = self.path.as_str().rsplit_once("/dev_")?;

        Some(address.replace('_', ":"))
    }

    pub fn is_the_same(&self, other: &Self) -> bool {
        self.path == other.path
    }

    pub const fn may_speak_as_apple_does(&self) -> bool {
        self.tells_of_itself || self.is_of_apple || self.buds.is_some()
    }
}

impl Radio {
    pub fn watched(told: impl Fn(Told) -> bool + Send + Sync + 'static) -> Self {
        Self::started(told, false)
    }

    pub fn watched_as_default(told: impl Fn(Told) -> bool + Send + Sync + 'static) -> Self {
        Self::started(told, true)
    }

    fn started(told: impl Fn(Told) -> bool + Send + Sync + 'static, is_default: bool) -> Self {
        let (asks, asked) = channel();
        let radio = Self { asks: asks.clone() };

        thread::spawn(move || keep_up(&asks, &asked, &Arc::new(told), is_default));
        radio
    }

    pub fn turn(&self, is_on: bool) {
        let _ = self.asks.send(Ask::Turn(is_on));
    }

    pub fn look(&self, is_looking: bool) {
        let _ = self.asks.send(Ask::Look(is_looking));
    }

    pub fn join(&self, peer: Peer) {
        let _ = self.asks.send(Ask::Join(peer));
    }

    pub fn leave(&self, peer: Peer) {
        let _ = self.asks.send(Ask::Leave(peer));
    }

    pub fn forget(&self, peer: Peer) {
        let _ = self.asks.send(Ask::Forget(peer));
    }

    pub fn hear(&self, peer: Peer, control: Control) {
        let _ = self.asks.send(Ask::Hear(peer, control));
    }
}

impl Bluetooth {
    async fn read(connection: &Connection, names: &Names) -> zbus::Result<Option<Self>> {
        let objects: Objects = connection
            .call_method(
                Some(BLUEZ),
                "/",
                Some("org.freedesktop.DBus.ObjectManager"),
                "GetManagedObjects",
                &(),
            )
            .await?
            .body()
            .deserialize()?;

        *names.lock() = objects
            .iter()
            .filter_map(|(path, said)| Some((path.clone(), device_name(said.get(DEVICE)?)?)))
            .collect();

        Ok(Self::of(&objects))
    }

    fn of(objects: &Objects) -> Option<Self> {
        let (adapter, of_the_adapter) = objects
            .iter()
            .filter_map(|(path, said)| Some((path, said.get(ADAPTER)?)))
            .min_by_key(|(path, _)| path.as_str())?;
        let mut peers: Vec<Peer> = objects
            .iter()
            .filter(|(path, _)| path.as_str().starts_with(adapter.as_str()))
            .filter_map(|(path, said)| {
                let about = said.get(DEVICE)?;
                let is_known = taken(about, "Paired").unwrap_or(false);

                let name: Option<String> =
                    taken(about, "Name").or_else(|| is_known.then(|| taken(about, "Alias"))?);

                Some(Peer {
                    name: name?,
                    sort: Sort::of(&taken::<String>(about, "Icon").unwrap_or_default()),
                    is_known,
                    is_joined: taken(about, "Connected").unwrap_or(false),
                    battery: said
                        .get(BATTERY)
                        .and_then(|battery| taken(battery, "Percentage")),
                    buds: None,
                    tells_of_itself: taken::<Vec<String>>(about, "UUIDs")
                        .is_some_and(|all| all.iter().any(|of| of.eq_ignore_ascii_case(SERVICE))),
                    is_of_apple: taken::<String>(about, "Modalias")
                        .is_some_and(|modalias| is_made_by_apple(&modalias)),
                    path: path.clone(),
                })
            })
            .collect();

        peers.sort_by_cached_key(|peer| {
            (
                !peer.is_joined,
                !peer.is_known,
                peer.name.to_lowercase(),
                peer.path.to_string(),
            )
        });

        Some(Self {
            is_on: taken(of_the_adapter, "Powered").unwrap_or(false),
            is_looking: taken(of_the_adapter, "Discovering").unwrap_or(false),
            peers,
            adapter: adapter.clone(),
        })
    }

    fn joined_that_tell_of_themselves(&self) -> Vec<&OwnedObjectPath> {
        self.peers
            .iter()
            .filter(|peer| peer.is_joined && peer.tells_of_itself)
            .map(|peer| &peer.path)
            .collect()
    }

    fn wears(&mut self, wearables: &Wearables) {
        let mut all = wearables.all();

        for peer in self.peers.iter_mut().filter(|peer| peer.is_joined) {
            peer.buds = all.remove(&peer.path);
        }
    }
}

fn tell_the_headphones(
    to_tell: &Receiver<(Peer, Control)>,
    wearables: &Wearables,
    told: &dyn Fn(Told) -> bool,
) {
    while let Ok(first) = to_tell.recv() {
        let waiting = std::iter::once(first).chain(to_tell.try_iter()).collect();

        for (peer, control) in newest(waiting) {
            let is_of_the_mode = matches!(control, Control::Mode(_));

            if let Err(why) = wearables.choose(&peer.path, control) {
                eprintln!("vde-status: the headphones were not set: {why}");

                let name = peer.name.clone();
                let fault = if is_of_the_mode {
                    PeerFault::ListeningModeNotSet { name }
                } else {
                    PeerFault::SettingNotSet { name }
                };

                told(Told::Ended(peer, Some(fault)));
            }
        }
    }
}

fn newest(mut waiting: Vec<(Peer, Control)>) -> Vec<(Peer, Control)> {
    let mut at = 0;

    while at < waiting.len() {
        let (peer, control) = &waiting[at];

        let is_overtaken = waiting[at + 1..]
            .iter()
            .any(|(later, of)| later.is_the_same(peer) && of.identifier() == control.identifier());

        if is_overtaken {
            waiting.remove(at);
        } else {
            at += 1;
        }
    }

    waiting
}

fn is_made_by_apple(modalias: &str) -> bool {
    let modalias = modalias.to_ascii_lowercase();

    ["bluetooth:v004c", "usb:v05ac"]
        .iter()
        .any(|vendor| modalias.starts_with(vendor))
}

fn keep_up<T: Fn(Told) -> bool + Send + Sync + 'static>(
    asks: &Sender<Ask>,
    asked: &Receiver<Ask>,
    told: &Arc<T>,
    is_default: bool,
) {
    let mut patience = Patience::default();
    let changed = {
        let asks = asks.clone();

        move || asks.send(Ask::Worn).is_ok()
    };
    let wearables = if is_default {
        Wearables::held(None, changed)
    } else {
        Wearables::asked(None, changed)
    };

    loop {
        let names = Names::default();
        let agent = Agent::new(Arc::clone(told), Arc::clone(&names));
        let builder = Builder::system().serve_at(AGENT_AT, agent);
        let reached = block_on(match &wearables {
            Wearables::Held(lines) => builder.serve_at(PROFILE_AT, Profile(lines.clone())).build(),
            Wearables::Asked(_) => builder.build(),
        });

        if let Ok(connection) = reached {
            let asks = asks.clone();

            thread::spawn(move || {
                let _ = block_on(listen(&asks));
                let _ = asks.send(Ask::Lost);
            });

            let shared = (&names, &wearables);

            if !follow(&connection, asked, told, shared, is_default, &mut patience) {
                return;
            }
        }

        if !told(Told::State(None)) {
            return;
        }

        thread::sleep(patience.waits());
    }
}

fn follow<T: Fn(Told) -> bool + Send + Sync + 'static>(
    connection: &Connection,
    asked: &Receiver<Ask>,
    told: &Arc<T>,
    (names, wearables): (&Names, &Wearables),
    is_default: bool,
    patience: &mut Patience,
) -> bool {
    const AT_REST: Duration = Duration::from_millis(200);

    let mut known = None;
    let mut is_registered = false;
    let (tells, to_tell) = channel();

    wearables.begin_anew();

    {
        let (wearables, told) = (wearables.clone(), Arc::clone(told));

        thread::spawn(move || tell_the_headphones(&to_tell, &wearables, &*told));
    }

    loop {
        let (is_reached, mut state) = match block_on(Bluetooth::read(connection, names)) {
            Ok(state) => (true, state),
            Err(_) => (false, None),
        };

        if let Some(state) = &mut state {
            *patience = Patience::default();
            wearables.reach(connection, &state.joined_that_tell_of_themselves());
            state.wears(wearables);
        }

        if known.as_ref() != Some(&state) && !told(Told::State(state.clone())) {
            return false;
        }

        known = Some(state.clone());

        if !is_reached {
            is_registered = false;
        } else if !is_registered && block_on(register(connection, is_default)).is_ok() {
            is_registered = true;
        }

        let Ok(first) = asked.recv() else {
            return false;
        };

        if matches!(first, Ask::Changed) {
            thread::sleep(AT_REST);
        }

        for ask in std::iter::once(first).chain(asked.try_iter()) {
            match (ask, &state) {
                (Ask::Lost, _) => return true,

                (Ask::OwnerChanged, _) => {
                    is_registered = false;
                    wearables.begin_anew();
                }

                (Ask::Changed | Ask::Worn, _) | (_, None) => {}

                (Ask::Hear(peer, control), Some(_)) => {
                    let _ = tells.send((peer, control));
                }

                (ask, Some(state)) => {
                    let (connection, told) = (connection.clone(), Arc::clone(told));
                    let adapter = state.adapter.clone();

                    thread::spawn(move || {
                        if let Some(ended) = block_on(ask.done(&connection, &adapter)) {
                            told(ended);
                        }
                    });
                }
            }
        }
    }
}

async fn register(connection: &Connection, is_default: bool) -> zbus::Result<()> {
    let agent = OwnedObjectPath::try_from(AGENT_AT)?;

    connection
        .call_method(
            Some(BLUEZ),
            "/org/bluez",
            Some(AGENTS),
            "RegisterAgent",
            &(&agent, "KeyboardDisplay"),
        )
        .await
        .map(|_| ())
        .or_else(already)?;

    if is_default {
        connection
            .call_method(
                Some(BLUEZ),
                "/org/bluez",
                Some(AGENTS),
                "RequestDefaultAgent",
                &(&agent,),
            )
            .await?;
    }

    Ok(())
}

impl Ask {
    async fn done(self, connection: &Connection, adapter: &OwnedObjectPath) -> Option<Told> {
        match self {
            Self::Turn(is_on) => {
                let error = turned(connection, adapter, is_on).await.err()?;

                logged("turning", &error);
                AdapterFault::of_turning(&error, is_on).map(Told::Failed)
            }

            Self::Look(true) => {
                let error = on_the_adapter(connection, adapter, "StartDiscovery", &())
                    .await
                    .err()?;

                logged("searching", &error);
                AdapterFault::of_searching(&error).map(Told::Failed)
            }

            Self::Look(false) => {
                let _ = on_the_adapter(connection, adapter, "StopDiscovery", &()).await;

                None
            }

            Self::Join(mut peer) => {
                let (step, error) = joined(connection, &peer).await.err()?;

                logged("connecting", &error);

                let fault = PeerFault::of_joining(&error, step, &peer.name);

                peer.is_joined = match fault {
                    Some(_) => is_joined_after_all(connection, &peer, step).await,
                    None => is_joined(connection, &peer).await,
                };

                let fault = fault.filter(|_| !peer.is_joined);

                Some(Told::Ended(peer, fault))
            }

            Self::Leave(peer) => {
                let error = on_the_peer(connection, &peer, "Disconnect").await.err()?;

                logged("disconnecting", &error);

                let fault = PeerFault::of_leaving(&error, &peer.name);

                Some(Told::Ended(peer, fault))
            }

            Self::Forget(peer) => {
                let error = on_the_adapter(connection, adapter, "RemoveDevice", &(&peer.path,))
                    .await
                    .err()?;

                logged("forgetting", &error);

                let fault = PeerFault::of_forgetting(&error, &peer.name);

                Some(Told::Ended(peer, fault))
            }

            Self::Hear(..) | Self::Worn | Self::Changed | Self::OwnerChanged | Self::Lost => None,
        }
    }
}

fn logged(what: &str, error: &zbus::Error) {
    eprintln!("vde-status: {what} over Bluetooth did not work: {error}");
}

async fn on_the_adapter<B: serde::Serialize + zbus::Type>(
    connection: &Connection,
    adapter: &OwnedObjectPath,
    method: &str,
    body: &B,
) -> zbus::Result<()> {
    connection
        .call_method(Some(BLUEZ), adapter, Some(ADAPTER), method, body)
        .await
        .map(|_| ())
}

async fn on_the_peer(connection: &Connection, peer: &Peer, method: &str) -> zbus::Result<()> {
    connection
        .call_method(Some(BLUEZ), &peer.path, Some(DEVICE), method, &())
        .await
        .map(|_| ())
}

async fn turned(
    connection: &Connection,
    adapter: &OwnedObjectPath,
    is_on: bool,
) -> zbus::Result<()> {
    const UNTIL_IT_WAKES: Duration = Duration::from_millis(100);
    const TRIES: usize = 15;

    let was_let_go = is_on && radio::lets_bluetooth_go();
    let turn = || put(connection, adapter, (ADAPTER, "Powered"), is_on);

    for _ in 1..TRIES {
        match turn().await {
            Err(error) if was_let_go && is_blocked(&error) => thread::sleep(UNTIL_IT_WAKES),
            turned => return turned,
        }
    }

    turn().await
}

async fn joined(connection: &Connection, peer: &Peer) -> Result<(), (Step, zbus::Error)> {
    if !peer.is_known {
        let of_pairing = |error| (Step::Pair, error);

        on_the_peer(connection, peer, "Pair")
            .await
            .or_else(|error| is_paired_already(&error).then_some(()).ok_or(error))
            .map_err(of_pairing)?;
        put(connection, &peer.path, (DEVICE, "Trusted"), true)
            .await
            .map_err(of_pairing)?;
    }

    on_the_peer(connection, peer, "Connect")
        .await
        .map_err(|error| (Step::Connect, error))
}

async fn is_joined(connection: &Connection, peer: &Peer) -> bool {
    let told = connection
        .call_method(
            Some(BLUEZ),
            &peer.path,
            Some(PROPERTIES),
            "Get",
            &(DEVICE, "Connected"),
        )
        .await;

    told.ok()
        .and_then(|told| {
            told.body()
                .deserialize::<Variant<'_>>()
                .ok()?
                .try_into()
                .ok()
        })
        .unwrap_or(false)
}

async fn is_joined_after_all(connection: &Connection, peer: &Peer, step: Step) -> bool {
    const BETWEEN: Duration = Duration::from_millis(200);
    const LOOKS: usize = 15;

    let settles_at = step == Step::Connect;

    for _ in 1..LOOKS {
        if is_joined(connection, peer).await == settles_at {
            return settles_at;
        }

        thread::sleep(BETWEEN);
    }

    is_joined(connection, peer).await
}

fn device_name(about: &Said) -> Option<String> {
    taken::<String>(about, "Name")
        .filter(|name| !name.is_empty())
        .or_else(|| taken::<String>(about, "Alias").filter(|alias| !alias.is_empty()))
}

fn passkey_of(text: &str) -> Option<u32> {
    const HIGHEST: u32 = 999_999;

    if text.is_empty() || text.len() > 6 || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }

    text.parse::<u32>().ok().filter(|number| *number <= HIGHEST)
}

fn service_name(uuid: &str) -> &'static str {
    let Some(short) = bluetooth_uuid(uuid) else {
        return words::service_unknown();
    };

    match short {
        0x1108 | 0x110a..=0x110f | 0x1112 | 0x1131 | 0x184e..=0x1850 | 0x1853 | 0x1855 => {
            words::service_sound()
        }

        0x1124 | 0x1812 => words::service_input(),
        0x1105 | 0x1106 => words::service_files(),
        0x111e | 0x111f | 0x112e..=0x1130 | 0x1132..=0x1134 => words::service_calls(),
        0x1103 | 0x1115..=0x1117 => words::service_network(),
        _ => words::service_unknown(),
    }
}

fn bluetooth_uuid(uuid: &str) -> Option<u16> {
    const BASE_TAIL: &str = "-0000-1000-8000-00805f9b34fb";

    let uuid = uuid.trim();

    if uuid.len() == 4 {
        return u16::from_str_radix(uuid, 16).ok();
    }

    let (head, tail) = uuid.split_at_checked(8)?;

    if !tail.eq_ignore_ascii_case(BASE_TAIL) || !head.starts_with("0000") {
        return None;
    }

    u16::from_str_radix(&head[4..], 16).ok()
}

fn already(error: zbus::Error) -> zbus::Result<()> {
    match error {
        zbus::Error::MethodError(name, ..)
            if matches!(
                name.as_str(),
                "org.bluez.Error.AlreadyExists" | "org.bluez.Error.InProgress"
            ) =>
        {
            Ok(())
        }

        error => Err(error),
    }
}

async fn put(
    connection: &Connection,
    path: &OwnedObjectPath,
    (of, key): (&str, &str),
    is_so: bool,
) -> zbus::Result<()> {
    connection
        .call_method(
            Some(BLUEZ),
            path,
            Some(PROPERTIES),
            "Set",
            &(of, key, Variant::from(is_so)),
        )
        .await
        .map(|_| ())
}

async fn listen(asks: &Sender<Ask>) -> zbus::Result<()> {
    let connection = Connection::system().await?;
    let changed = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender(BLUEZ)
        .build()?;
    let owned = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender("org.freedesktop.DBus")
        .member("NameOwnerChanged")
        .arg(0, BLUEZ)
        .build()?;

    let ears = Ears::open(&connection, [changed, owned]).await?;

    if asks.send(Ask::Changed).is_err() {
        return Ok(());
    }

    ears.hear(|message| {
        let is_owner = message
            .header()
            .member()
            .is_some_and(|member| member.as_str() == "NameOwnerChanged");
        let ask = if is_owner {
            Ask::OwnerChanged
        } else {
            Ask::Changed
        };

        asks.send(ask).is_ok()
    })
    .await;

    Ok(())
}

#[cfg(test)]
mod tests {
    use std::{
        collections::HashMap,
        os::{fd::OwnedFd, unix::net::UnixStream},
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
            mpsc::channel,
        },
        thread,
        time::{Duration, Instant},
    };

    use parking_lot::Mutex;
    use vde_buds::{Control, Mode, SERVICE, stand_in::MadeUp};
    use zbus::{
        Connection, Guid, OwnedObjectPath, OwnedVariant, Variant, block_on, connection::Builder,
        interface,
    };

    use super::{
        ADAPTER, AGENT_AT, Agent, Answer, Ask, Asking, BATTERY, BLUEZ, Bluetooth, DEVICE, Names,
        Objects, Patience, Peer, PeerFault, Said, Sort, Told, follow, is_made_by_apple, newest,
        service_name,
    };
    use crate::{
        buds::{Lines, PROFILE_AT, Profile, Wearables, stand_in::Worn},
        said::taken,
    };

    const PHONE: &str = "/org/bluez/hci0/dev_1";
    const OTHER_DEVICE: &str = "/org/bluez/hci0/dev_2";
    const HEADPHONES: &str = "/org/bluez/hci0/dev_AC_12_2F_6B_00_01";
    const SPEAKER: &str = "/org/bluez/hci0/dev_AC_12_2F_6B_00_09";
    const AGENT: &str = "org.bluez.Agent1";

    fn path(path: &str) -> OwnedObjectPath {
        OwnedObjectPath::try_from(path).unwrap()
    }

    fn said(said: &[(&str, Variant<'static>)]) -> Said {
        said.iter()
            .map(|(key, value)| {
                (
                    (*key).to_owned(),
                    OwnedVariant::try_from(value.try_clone().unwrap()).unwrap(),
                )
            })
            .collect()
    }

    fn device(name: &'static str, icon: &'static str, is_known: bool, is_joined: bool) -> Said {
        said(&[
            ("Name", name.into()),
            ("Icon", icon.into()),
            ("Paired", is_known.into()),
            ("Connected", is_joined.into()),
        ])
    }

    fn error_name(result: Result<zbus::Message, zbus::Error>) -> String {
        match result.unwrap_err() {
            zbus::Error::MethodError(name, ..) => name.as_str().to_owned(),
            other => panic!("expected D-Bus MethodError, got {other:?}"),
        }
    }

    fn agent_bus(
        names: Names,
        told: impl Fn(Told) -> bool + Send + Sync + 'static,
    ) -> (Connection, Connection) {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let agent = Agent::new(Arc::new(told), names);

        let server = thread::spawn(move || {
            let served = Builder::unix_stream(theirs)
                .server(Guid::generate())
                .p2p()
                .serve_at(AGENT_AT, agent);

            block_on(served.build()).unwrap()
        });
        let client = block_on(Builder::unix_stream(ours).p2p().build()).unwrap();

        (client, server.join().unwrap())
    }

    fn named_devices() -> Names {
        Arc::new(Mutex::new(HashMap::from([(
            path(PHONE),
            "Pixel".to_owned(),
        )])))
    }

    struct PretendBluez;

    #[interface(name = "org.freedesktop.DBus.ObjectManager")]
    impl PretendBluez {
        fn get_managed_objects(&self) -> Objects {
            HashMap::from([(
                path("/org/bluez/hci0"),
                HashMap::from([(ADAPTER.to_owned(), said(&[("Powered", true.into())]))]),
            )])
        }
    }

    struct PretendManager {
        calls: Arc<Mutex<Vec<String>>>,
    }

    #[interface(name = "org.bluez.AgentManager1")]
    impl PretendManager {
        fn register_agent(&self, agent: OwnedObjectPath, capability: String) {
            self.calls
                .lock()
                .push(format!("register:{agent}:{capability}"));
        }

        fn request_default_agent(&self, agent: OwnedObjectPath) {
            self.calls.lock().push(format!("default:{agent}"));
        }
    }

    #[test]
    fn of_what_waits_to_be_told_only_the_newest_of_each_setting_is() {
        let one = Peer::unknown("AirPods", Sort::Headphones, "AA:BB:CC:00:11:22");
        let other = Peer::unknown("Beats", Sort::Headphones, "AA:BB:CC:00:11:23");
        let strength = Control::AdaptiveStrength;

        let told = vec![
            (one.clone(), strength(10)),
            (one.clone(), Control::OffAllowed(false)),
            (other.clone(), strength(20)),
            (one.clone(), strength(30)),
        ];

        assert_eq!(
            newest(told),
            [
                (one.clone(), Control::OffAllowed(false)),
                (other, strength(20)),
                (one, strength(30)),
            ]
        );
    }

    #[test]
    fn a_device_of_apple_is_known_by_who_made_it() {
        assert!(is_made_by_apple("bluetooth:v004Cp2024dDCBD"));
        assert!(is_made_by_apple("usb:v05ACp2014d0001"));
        assert!(!is_made_by_apple("bluetooth:v00E0p1200d1436"));
        assert!(!is_made_by_apple(""));
    }

    #[test]
    fn a_device_is_known_by_the_address_in_its_place() {
        let headphones = Peer::unknown("Headphones", Sort::Headphones, "AC:12:2F:6B:00:01");

        assert_eq!(headphones.address().as_deref(), Some("AC:12:2F:6B:00:01"));
    }

    #[test]
    fn those_that_are_joined_come_first_and_then_those_that_are_known() {
        let nameless = said(&[("Alias", "00-11-22".into()), ("Paired", false.into())]);
        let objects: Objects = HashMap::from([
            (
                path("/org/bluez/hci0"),
                HashMap::from([(ADAPTER.to_owned(), said(&[("Powered", true.into())]))]),
            ),
            (
                path("/org/bluez/hci0/dev_1"),
                HashMap::from([(
                    DEVICE.to_owned(),
                    device("Mouse", "input-mouse", true, false),
                )]),
            ),
            (
                path("/org/bluez/hci0/dev_2"),
                HashMap::from([(DEVICE.to_owned(), device("A phone", "phone", false, false))]),
            ),
            (
                path("/org/bluez/hci0/dev_3"),
                HashMap::from([
                    (
                        DEVICE.to_owned(),
                        device("Phones", "audio-headset", true, true),
                    ),
                    (BATTERY.to_owned(), said(&[("Percentage", 80_u8.into())])),
                ]),
            ),
            (
                path("/org/bluez/hci0/dev_4"),
                HashMap::from([(DEVICE.to_owned(), nameless)]),
            ),
        ]);
        let bluetooth = Bluetooth::of(&objects).unwrap();
        let told: Vec<_> = bluetooth
            .peers
            .iter()
            .map(|peer| (peer.name.as_str(), peer.sort, peer.battery))
            .collect();

        assert!(bluetooth.is_on && !bluetooth.is_looking);
        assert_eq!(
            told,
            [
                ("Phones", Sort::Headphones, Some(80)),
                ("Mouse", Sort::Mouse, None),
                ("A phone", Sort::Phone, None),
            ]
        );
        assert_eq!(Bluetooth::of(&Objects::new()), None);
    }

    #[test]
    fn a_pin_is_asked_for_given_and_refused() {
        let (says, heard) = channel();
        let (client, _server) = agent_bus(named_devices(), move |told| says.send(told).is_ok());

        let asking_pin = client.clone();
        let given = thread::spawn(move || {
            block_on(asking_pin.call_method(
                Some(BLUEZ),
                AGENT_AT,
                Some(AGENT),
                "RequestPinCode",
                &(path(PHONE),),
            ))
        });

        let Told::Asked(question) = heard.recv_timeout(Duration::from_secs(2)).unwrap() else {
            panic!("nobody was asked");
        };

        assert_eq!(question.device.as_deref(), Some("Pixel"));
        assert_eq!(question.asking, Asking::Pin);
        assert!(!given.is_finished());

        question.answer(Answer::Text(vde_core::Secret::of("4829")));

        let pin: String = given.join().unwrap().unwrap().body().deserialize().unwrap();

        assert_eq!(pin, "4829");

        let refusing = client.clone();
        let refused = thread::spawn(move || {
            block_on(refusing.call_method(
                Some(BLUEZ),
                AGENT_AT,
                Some(AGENT),
                "RequestPinCode",
                &(path(PHONE),),
            ))
        });

        let Told::Asked(question) = heard.recv_timeout(Duration::from_secs(2)).unwrap() else {
            panic!("nobody was asked");
        };

        question.answer(Answer::No);

        assert_eq!(
            error_name(refused.join().unwrap()),
            "org.bluez.Error.Rejected"
        );

        let too_long = client.clone();
        let rejected = thread::spawn(move || {
            block_on(too_long.call_method(
                Some(BLUEZ),
                AGENT_AT,
                Some(AGENT),
                "RequestPinCode",
                &(path(PHONE),),
            ))
        });

        let Told::Asked(question) = heard.recv_timeout(Duration::from_secs(2)).unwrap() else {
            panic!("nobody was asked");
        };

        question.answer(Answer::Text(vde_core::Secret::of("12345678901234567")));

        assert_eq!(
            error_name(rejected.join().unwrap()),
            "org.bluez.Error.Rejected"
        );
    }

    #[test]
    fn a_passkey_is_asked_for_and_parsed_as_a_number() {
        let (says, heard) = channel();
        let (client, _server) = agent_bus(named_devices(), move |told| says.send(told).is_ok());

        let asking = client.clone();
        let given = thread::spawn(move || {
            block_on(asking.call_method(
                Some(BLUEZ),
                AGENT_AT,
                Some(AGENT),
                "RequestPasskey",
                &(path(PHONE),),
            ))
        });

        let Told::Asked(question) = heard.recv_timeout(Duration::from_secs(2)).unwrap() else {
            panic!("nobody was asked");
        };

        assert_eq!(question.device.as_deref(), Some("Pixel"));
        assert_eq!(question.asking, Asking::Passkey);

        question.answer(Answer::Text(vde_core::Secret::of("004215")));

        let passkey: u32 = given.join().unwrap().unwrap().body().deserialize().unwrap();

        assert_eq!(passkey, 4215);

        let too_large = client.clone();
        let refused = thread::spawn(move || {
            block_on(too_large.call_method(
                Some(BLUEZ),
                AGENT_AT,
                Some(AGENT),
                "RequestPasskey",
                &(path(PHONE),),
            ))
        });

        let Told::Asked(question) = heard.recv_timeout(Duration::from_secs(2)).unwrap() else {
            panic!("nobody was asked");
        };

        question.answer(Answer::Text(vde_core::Secret::of("1000000")));

        assert_eq!(
            error_name(refused.join().unwrap()),
            "org.bluez.Error.Rejected"
        );
    }

    #[test]
    fn a_question_called_off_by_the_other_side_ends_while_waiting() {
        for method in ["Cancel", "Release"] {
            let (says, heard) = channel();
            let (client, _server) = agent_bus(named_devices(), move |told| says.send(told).is_ok());
            let asking = client.clone();
            let waiting = thread::spawn(move || {
                block_on(asking.call_method(
                    Some(BLUEZ),
                    AGENT_AT,
                    Some(AGENT),
                    "RequestConfirmation",
                    &(path(PHONE), 12_345_u32),
                ))
            });

            let Told::Asked(question) = heard.recv_timeout(Duration::from_secs(2)).unwrap() else {
                panic!("nobody was asked");
            };

            assert_eq!(question.asking, Asking::Confirm("012345".to_owned()));
            assert!(!waiting.is_finished());

            block_on(client.call_method(Some(BLUEZ), AGENT_AT, Some(AGENT), method, &())).unwrap();

            assert_eq!(
                error_name(waiting.join().unwrap()),
                "org.bluez.Error.Canceled"
            );
            assert!(matches!(
                heard.recv_timeout(Duration::from_secs(2)).unwrap(),
                Told::AskedNoMore
            ));
        }
    }

    #[test]
    fn debug_of_a_bluetooth_answer_says_nothing_of_the_secret() {
        let answer = Answer::Text(vde_core::Secret::of("4829"));
        let outcome = super::Outcome::Answered(answer.clone());

        for shown in [format!("{answer:?}"), format!("{outcome:?}")] {
            assert!(!shown.contains("4829"));
            assert!(!shown.contains('4'));
        }
    }

    #[test]
    fn a_question_whose_view_is_gone_never_waits_for_good() {
        let (says, heard) = channel();
        let (client, _server) = agent_bus(named_devices(), move |told| says.send(told).is_ok());
        let asking = client.clone();
        let waiting = thread::spawn(move || {
            block_on(asking.call_method(
                Some(BLUEZ),
                AGENT_AT,
                Some(AGENT),
                "RequestAuthorization",
                &(path(PHONE),),
            ))
        });

        let Told::Asked(question) = heard.recv_timeout(Duration::from_secs(2)).unwrap() else {
            panic!("nobody was asked");
        };

        assert_eq!(question.asking, Asking::Join);

        drop(question);

        assert_eq!(
            error_name(waiting.join().unwrap()),
            "org.bluez.Error.Rejected"
        );

        drop(heard);

        let unanswered = block_on(client.call_method(
            Some(BLUEZ),
            AGENT_AT,
            Some(AGENT),
            "RequestPinCode",
            &(path(PHONE),),
        ));

        assert_eq!(error_name(unanswered), "org.bluez.Error.Rejected");
    }

    #[test]
    fn a_second_question_is_refused_while_the_first_is_open() {
        let (says, heard) = channel();
        let (client, _server) = agent_bus(named_devices(), move |told| says.send(told).is_ok());
        let first_client = client.clone();
        let first = thread::spawn(move || {
            block_on(first_client.call_method(
                Some(BLUEZ),
                AGENT_AT,
                Some(AGENT),
                "RequestConfirmation",
                &(path(PHONE), 654_321_u32),
            ))
        });

        let Told::Asked(question) = heard.recv_timeout(Duration::from_secs(2)).unwrap() else {
            panic!("nobody was asked");
        };

        let second = block_on(client.call_method(
            Some(BLUEZ),
            AGENT_AT,
            Some(AGENT),
            "RequestAuthorization",
            &(path(OTHER_DEVICE),),
        ));

        assert_eq!(error_name(second), "org.bluez.Error.Rejected");
        assert!(heard.try_recv().is_err());

        question.answer(Answer::Yes);
        first.join().unwrap().unwrap();
    }

    #[test]
    fn a_service_request_names_the_device_and_service_in_plain_words() {
        let (says, heard) = channel();
        let (client, _server) = agent_bus(named_devices(), move |told| says.send(told).is_ok());

        for (uuid, expected, answer) in [
            ("0000110b-0000-1000-8000-00805f9b34fb", "sound", Answer::Yes),
            (
                "12345678-1234-1234-1234-123456789abc",
                "unknown",
                Answer::No,
            ),
        ] {
            let asking = client.clone();
            let call = thread::spawn(move || {
                block_on(asking.call_method(
                    Some(BLUEZ),
                    AGENT_AT,
                    Some(AGENT),
                    "AuthorizeService",
                    &(path(PHONE), uuid),
                ))
            });

            let Told::Asked(question) = heard.recv_timeout(Duration::from_secs(2)).unwrap() else {
                panic!("nobody was asked");
            };

            assert_eq!(question.device.as_deref(), Some("Pixel"));
            assert_eq!(question.asking, Asking::Service(expected));

            let is_yes = answer == Answer::Yes;

            question.answer(answer);

            let result = call.join().unwrap();

            if is_yes {
                result.unwrap();
            } else {
                assert_eq!(error_name(result), "org.bluez.Error.Rejected");
            }
        }

        assert_eq!(
            service_name("00001124-0000-1000-8000-00805f9b34fb"),
            "input"
        );
        assert_eq!(
            service_name("00001105-0000-1000-8000-00805f9b34fb"),
            "files"
        );
        assert_eq!(
            service_name("0000111e-0000-1000-8000-00805f9b34fb"),
            "calls"
        );
        assert_eq!(
            service_name("00001116-0000-1000-8000-00805f9b34fb"),
            "network"
        );
    }

    struct PretendDevice(&'static str);

    #[interface(name = "org.bluez.Device1")]
    impl PretendDevice {
        #[zbus(property)]
        fn name(&self) -> String {
            self.0.to_owned()
        }
    }

    #[test]
    fn an_unknown_device_is_named_from_bluez_when_it_asks() {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let (says, heard) = channel();
        let agent = Agent::new(
            Arc::new(move |told| says.send(told).is_ok()),
            Names::default(),
        );

        let server = thread::spawn(move || {
            let served = Builder::unix_stream(theirs)
                .server(Guid::generate())
                .p2p()
                .serve_at(AGENT_AT, agent);

            block_on(served.build()).unwrap()
        });
        let client = block_on(
            Builder::unix_stream(ours)
                .p2p()
                .serve_at(OTHER_DEVICE, PretendDevice("Keyboard"))
                .build(),
        )
        .unwrap();
        let _server = server.join().unwrap();

        block_on(client.call_method(
            Some(BLUEZ),
            AGENT_AT,
            Some(AGENT),
            "DisplayPasskey",
            &(path(OTHER_DEVICE), 42_u32, 0_u16),
        ))
        .unwrap();

        let Told::Asked(question) = heard.recv_timeout(Duration::from_secs(2)).unwrap() else {
            panic!("nobody was asked");
        };

        assert_eq!(question.device.as_deref(), Some("Keyboard"));
        assert_eq!(question.asking, Asking::TypeThere("000042".to_owned()));
    }

    #[test]
    fn the_agent_is_registered_without_a_search_and_again_when_bluez_restarts() {
        for is_default in [true, false] {
            let calls = Arc::new(Mutex::new(Vec::new()));
            let (ours, theirs) = UnixStream::pair().unwrap();
            let calls_served = Arc::clone(&calls);

            let server = thread::spawn(move || {
                let served = Builder::unix_stream(theirs)
                    .server(Guid::generate())
                    .p2p()
                    .serve_at("/", PretendBluez)
                    .serve_at(
                        "/org/bluez",
                        PretendManager {
                            calls: calls_served,
                        },
                    );

                block_on(served.build()).unwrap()
            });
            let client = block_on(Builder::unix_stream(ours).p2p().build()).unwrap();
            let _server = server.join().unwrap();
            let (asks, asked) = channel();
            let (says, heard) = channel();
            let told = Arc::new(move |told| says.send(told).is_ok());
            let names = Names::default();

            let runner = thread::spawn(move || {
                let mut patience = Patience::default();

                let wearables = Wearables::Held(Lines::new(|| true));
                let shared = (&names, &wearables);

                follow(&client, &asked, &told, shared, is_default, &mut patience)
            });

            let _ = heard.recv_timeout(Duration::from_secs(2)).unwrap();

            for _ in 0..40 {
                let expected = if is_default { 2 } else { 1 };

                if calls.lock().len() >= expected {
                    break;
                }

                thread::sleep(Duration::from_millis(10));
            }

            let once = if is_default {
                vec![
                    format!("register:{AGENT_AT}:KeyboardDisplay"),
                    format!("default:{AGENT_AT}"),
                ]
            } else {
                vec![format!("register:{AGENT_AT}:KeyboardDisplay")]
            };

            assert_eq!(*calls.lock(), once);

            calls.lock().clear();
            asks.send(Ask::OwnerChanged).unwrap();

            for _ in 0..40 {
                if calls.lock().len() >= once.len() {
                    break;
                }

                thread::sleep(Duration::from_millis(10));
            }

            assert_eq!(*calls.lock(), once);

            drop(asks);

            let _ = runner.join().unwrap();
        }
    }

    struct PretendHeadphones {
        line: Mutex<Option<OwnedFd>>,
    }

    #[interface(name = "org.bluez.Device1")]
    impl PretendHeadphones {
        async fn connect_profile(
            &self,
            #[zbus(connection)] bus: &Connection,
            uuid: String,
        ) -> zbus::fdo::Result<()> {
            assert_eq!(uuid, SERVICE);

            let line = self.line.lock().take();
            let line = line.ok_or_else(|| zbus::fdo::Error::Failed("busy".to_owned()))?;

            bus.call_method(
                None::<&str>,
                PROFILE_AT,
                Some("org.bluez.Profile1"),
                "NewConnection",
                &(path(HEADPHONES), zbus::OwnedFd::from(line), Said::new()),
            )
            .await?;
            Ok(())
        }
    }

    struct PretendBluezWithHeadphones;

    #[interface(name = "org.freedesktop.DBus.ObjectManager")]
    impl PretendBluezWithHeadphones {
        fn get_managed_objects(&self) -> Objects {
            let mut headphones = device("AirPods Pro", "audio-headphones", true, true);

            headphones.extend(said(&[("UUIDs", vec![SERVICE.to_uppercase()].into())]));

            HashMap::from([
                (
                    path("/org/bluez/hci0"),
                    HashMap::from([(ADAPTER.to_owned(), said(&[("Powered", true.into())]))]),
                ),
                (
                    path(HEADPHONES),
                    HashMap::from([(DEVICE.to_owned(), headphones)]),
                ),
            ])
        }
    }

    struct PretendProfiles;

    #[interface(name = "org.bluez.ProfileManager1")]
    impl PretendProfiles {
        fn register_profile(&self, at: OwnedObjectPath, uuid: String, about: Said) {
            assert_eq!(at, path(PROFILE_AT));
            assert_eq!(uuid, SERVICE);
            assert_eq!(taken::<String>(&about, "Role").as_deref(), Some("client"));
        }
    }

    #[test]
    fn headphones_that_tell_of_themselves_are_reached_through_bluez_and_set() {
        let (worn, line) = Worn::joined(MadeUp::in_both_ears());
        let (ours, theirs) = UnixStream::pair().unwrap();

        let server = thread::spawn(move || {
            let served = Builder::unix_stream(theirs)
                .server(Guid::generate())
                .p2p()
                .serve_at("/", PretendBluezWithHeadphones)
                .serve_at("/org/bluez", PretendProfiles)
                .serve_at(
                    HEADPHONES,
                    PretendHeadphones {
                        line: Mutex::new(Some(line)),
                    },
                );

            block_on(served.build()).unwrap()
        });
        let (asks, asked) = channel();
        let (says, heard) = channel();
        let changed = asks.clone();
        let lines = Lines::new(move || changed.send(Ask::Worn).is_ok());
        let profile = Profile(lines.clone());

        let client = block_on(
            Builder::unix_stream(ours)
                .p2p()
                .serve_at(PROFILE_AT, profile)
                .build(),
        )
        .unwrap();
        let _server = server.join().unwrap();

        let runner = thread::spawn(move || {
            let told = Arc::new(move |told| says.send(told).is_ok());
            let names = Names::default();
            let wearables = Wearables::Held(lines);

            let shared = (&names, &wearables);

            follow(
                &client,
                &asked,
                &told,
                shared,
                false,
                &mut Patience::default(),
            )
        });
        let until = |mode: Mode| loop {
            let Told::State(Some(state)) = heard.recv_timeout(Duration::from_secs(10)).unwrap()
            else {
                continue;
            };
            let peer = state.peers[0].clone();
            let is_so = peer.buds.as_ref().is_some_and(|buds| {
                buds.mode == Some(mode) && buds.charges.len() == 3 && buds.modes.len() == 4
            });

            if is_so {
                return peer;
            }
        };

        let peer = until(Mode::NoiseCancellation);

        asks.send(Ask::Hear(peer, Control::Mode(Mode::Transparency)))
            .unwrap();
        until(Mode::Transparency);

        let deadline = Instant::now() + Duration::from_secs(5);

        while worn.device.lock().mode != Some(Mode::Transparency) {
            assert!(Instant::now() < deadline);

            thread::sleep(Duration::from_millis(5));
        }

        asks.send(Ask::Lost).unwrap();

        assert!(runner.join().unwrap());
    }

    struct PretendSpeaker {
        connects_at_look: usize,
        looks: AtomicUsize,
    }

    #[derive(Debug, zbus::DBusError)]
    #[zbus(prefix = "org.bluez.Error")]
    enum BluezSays {
        #[zbus(error)]
        ZBus(zbus::Error),
        Failed(String),
        AuthenticationFailed(String),
    }

    #[interface(name = "org.bluez.Device1")]
    impl PretendSpeaker {
        fn pair(&self) -> Result<(), BluezSays> {
            Err(BluezSays::AuthenticationFailed(
                "Authentication Failed".to_owned(),
            ))
        }

        fn connect(&self) -> Result<(), BluezSays> {
            Err(BluezSays::Failed("br-connection-create-socket".to_owned()))
        }

        #[zbus(property)]
        fn connected(&self) -> bool {
            self.looks.fetch_add(1, Ordering::Relaxed) + 1 >= self.connects_at_look
        }
    }

    fn ended(connects_at_look: usize, is_known: bool) -> (Peer, Option<PeerFault>) {
        let (ours, theirs) = UnixStream::pair().unwrap();

        let server = thread::spawn(move || {
            let served = Builder::unix_stream(theirs)
                .server(Guid::generate())
                .p2p()
                .serve_at(
                    SPEAKER,
                    PretendSpeaker {
                        connects_at_look,
                        looks: AtomicUsize::new(0),
                    },
                );

            block_on(served.build()).unwrap()
        });
        let client = block_on(Builder::unix_stream(ours).p2p().build()).unwrap();
        let _server = server.join().unwrap();
        let mut speaker = Peer::unknown("Speaker", Sort::Headphones, "AC:12:2F:6B:00:09");

        speaker.is_known = is_known;

        let ask = Ask::Join(speaker);

        match block_on(ask.done(&client, &path("/org/bluez/hci0"))) {
            Some(Told::Ended(peer, fault)) => (peer, fault),
            other => panic!("nothing was told of the end: {other:?}"),
        }
    }

    #[test]
    fn an_attempt_that_failed_is_not_told_if_the_device_is_connected_a_moment_later() {
        let (peer, fault) = ended(3, true);

        assert!(peer.is_joined);
        assert_eq!(fault, None);
    }

    #[test]
    fn an_attempt_that_failed_is_told_once_the_device_stays_away() {
        let name = || "Speaker".to_owned();
        let (peer, fault) = ended(usize::MAX, true);

        assert!(!peer.is_joined);
        assert_eq!(fault, Some(PeerFault::AdapterFailed { name: name() }));

        let (_, fault) = ended(usize::MAX, false);

        assert_eq!(fault, Some(PeerFault::PairingFailed { name: name() }));
    }
}
