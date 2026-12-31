use std::{
    collections::HashMap,
    fs::File,
    future::poll_fn,
    io::Read,
    os::unix::fs::OpenOptionsExt,
    sync::{
        Arc,
        mpsc::{Receiver, Sender, channel},
    },
    task::{Poll, Waker},
    thread,
};

use parking_lot::Mutex;
use vde_core::Secret;
use zbus::{
    Connection, DBusError, MatchRule, OwnedObjectPath, OwnedVariant, Variant, block_on,
    connection::Builder,
    interface,
    message::{Header, Type},
};
use zeroize::Zeroizing;

use crate::{
    around::Settings,
    network::MANAGER,
    patience::Patience,
    said::{Said, taken},
    signals::{Ears, is_owner},
};

const AGENT_AT: &str = "/org/freedesktop/NetworkManager/SecretAgent";
const AGENTS_AT: &str = "/org/freedesktop/NetworkManager/AgentManager";
const AGENTS: &str = "org.freedesktop.NetworkManager.AgentManager";
const VPN: &str = "vpn";
const SECRETS: &str = "secrets";
const OPENVPN: &str = "org.freedesktop.NetworkManager.openvpn";

type Words = HashMap<String, String>;
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Wanted {
    Password,
    KeyPassword,
    ProxyPassword,
    Code { is_shown: bool },
    Named(String),
}

#[derive(Debug)]
pub struct VpnSignIn {
    pub name: String,
    pub said: Option<String>,
    pub wanted: Vec<Wanted>,
    pub is_again: bool,
    pub reply: VpnReply,
    pub over: Receiver<()>,
}

#[derive(Debug)]
pub struct VpnReply(Pending);

#[derive(Clone, Debug, Default)]
struct Pending(Arc<Mutex<Waiting>>);

#[derive(Debug, Default)]
struct Waiting {
    outcome: Option<Outcome>,
    waker: Option<Waker>,
}

#[derive(Debug)]
enum Outcome {
    Given(Vec<Secret>),
    Closed,
    Withdrawn,
}

#[derive(Debug, DBusError)]
#[zbus(prefix = "org.freedesktop.NetworkManager.SecretAgent")]
enum Refused {
    #[zbus(error)]
    ZBus(zbus::Error),
    PermissionDenied(String),
    NoSecrets(String),
    UserCanceled(String),
    AgentCanceled(String),
}

type Open = Arc<Mutex<HashMap<OwnedObjectPath, (Pending, Sender<()>)>>>;

struct Agent<T> {
    asks: T,
    open: Open,
}

struct Request {
    wanted: Vec<Wanted>,
    known: Words,
    said: Option<String>,
    is_again: bool,
}

impl Wanted {
    const PASSWORD: &str = "password";
    const KEY_PASSWORD: &str = "cert-pass";
    const PROXY_PASSWORD: &str = "http-proxy-password";
    const CODE: &str = "challenge-response";
    const HIDDEN_CODE: &str = "x-dynamic-challenge:";
    const SHOWN_CODE: &str = "x-dynamic-challenge-echo:";

    fn hinted(hint: &str) -> Option<Self> {
        if hint.starts_with(Self::HIDDEN_CODE) {
            return Some(Self::Code { is_shown: false });
        }

        if hint.starts_with(Self::SHOWN_CODE) {
            return Some(Self::Code { is_shown: true });
        }

        if hint.starts_with("x-") || hint.ends_with("username") {
            return None;
        }

        Some(Self::of(hint))
    }

    fn of(key: &str) -> Self {
        match key {
            Self::PASSWORD => Self::Password,
            Self::KEY_PASSWORD => Self::KeyPassword,
            Self::PROXY_PASSWORD => Self::ProxyPassword,
            Self::CODE => Self::Code { is_shown: false },
            other => Self::Named(other.to_owned()),
        }
    }

    fn key(&self) -> &str {
        match self {
            Self::Password => Self::PASSWORD,
            Self::KeyPassword => Self::KEY_PASSWORD,
            Self::ProxyPassword => Self::PROXY_PASSWORD,
            Self::Code { .. } => Self::CODE,
            Self::Named(key) => key,
        }
    }

    pub const fn is_shown(&self) -> bool {
        matches!(self, Self::Code { is_shown: true })
    }
}

impl VpnReply {
    pub fn to_nobody() -> Self {
        Self(Pending::default())
    }

    pub fn give(&self, secrets: Vec<Secret>) {
        self.0.comes(Outcome::Given(secrets));
    }
}

impl Drop for VpnReply {
    fn drop(&mut self) {
        self.0.comes(Outcome::Closed);
    }
}

impl Pending {
    fn comes(&self, outcome: Outcome) {
        let waker = {
            let mut waiting = self.0.lock();

            waiting.outcome.get_or_insert(outcome);
            waiting.waker.take()
        };

        if let Some(waker) = waker {
            waker.wake();
        }
    }

    async fn awaited(&self) -> Outcome {
        poll_fn(|context| {
            let mut waiting = self.0.lock();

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
}

impl Request {
    fn of(connection: &Settings, hints: &[String], is_again: bool) -> Self {
        const MESSAGE: &str = "x-vpn-message:";

        let nothing = Said::new();
        let vpn = connection.get(VPN).unwrap_or(&nothing);
        let data: Words = taken(vpn, "data").unwrap_or_default();
        let known: Words = taken(vpn, SECRETS).unwrap_or_default();
        let kind: String = taken(vpn, "service-type").unwrap_or_default();

        let wanted = if hints.is_empty() {
            let mut wanted = match kind.as_str() {
                OPENVPN => wanted_by_openvpn(&data),
                _ => wanted_by_flags(&kind, &data),
            };

            if !is_again {
                wanted.retain(|wanted| !known.contains_key(wanted.key()));
            }

            wanted
        } else {
            hints
                .iter()
                .filter_map(|hint| Wanted::hinted(hint))
                .collect()
        };
        let was_refused = !hints.is_empty()
            && wanted.iter().any(|wanted| {
                !matches!(wanted, Wanted::Code { .. }) && known.contains_key(wanted.key())
            });
        let said = hints
            .iter()
            .find_map(|hint| hint.strip_prefix(MESSAGE))
            .filter(|_| {
                wanted
                    .iter()
                    .any(|wanted| matches!(wanted, Wanted::Code { .. }))
            })
            .map(plain);

        Self {
            wanted,
            known,
            said,
            is_again: is_again || was_refused,
        }
    }
}

#[interface(name = "org.freedesktop.NetworkManager.SecretAgent")]
impl<T: Fn(VpnSignIn) -> bool + Send + Sync + 'static> Agent<T> {
    #[allow(clippy::too_many_arguments)]
    async fn get_secrets(
        &self,
        connection: Settings,
        connection_path: OwnedObjectPath,
        setting_name: String,
        hints: Vec<String>,
        flags: u32,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] bus: &Connection,
    ) -> Result<Settings, Refused> {
        const MAY_ASK: u32 = 0x1;
        const ASKED_AGAIN: u32 = 0x2;
        const OF_THE_SYSTEM_ALONE: u32 = 0x8000_0000;

        from_the_manager(&header, bus).await?;

        let no_secrets = || Refused::NoSecrets("nothing to give".to_owned());

        if setting_name != VPN || flags & OF_THE_SYSTEM_ALONE != 0 {
            return Err(no_secrets());
        }

        let request = Request::of(&connection, &hints, flags & ASKED_AGAIN != 0);

        if request.wanted.is_empty() {
            return if request.known.is_empty() || request.is_again {
                Err(no_secrets())
            } else {
                answer(request.known)
            };
        }

        if flags & MAY_ASK == 0 {
            return Err(no_secrets());
        }

        let pending = Pending::default();
        let (ends, over) = channel();
        let about = Said::new();
        let about = connection.get("connection").unwrap_or(&about);

        let sign_in = VpnSignIn {
            name: plain(&taken::<String>(about, "id").unwrap_or_default()),
            said: request.said,
            wanted: request.wanted.clone(),
            is_again: request.is_again,
            reply: VpnReply(pending.clone()),
            over,
        };
        let replaced = self
            .open
            .lock()
            .insert(connection_path.clone(), (pending.clone(), ends));

        if let Some((older, ends)) = replaced {
            withdraw(&older, &ends);
        }

        if !(self.asks)(sign_in) {
            pending.comes(Outcome::Closed);
        }

        let outcome = pending.awaited().await;

        self.open
            .lock()
            .retain(|_, (open, _)| !Arc::ptr_eq(&open.0, &pending.0));

        match outcome {
            Outcome::Given(secrets) => {
                let typed =
                    request.wanted.iter().zip(&secrets).map(|(wanted, secret)| {
                        (wanted.key().to_owned(), secret.reveal().to_owned())
                    });

                answer(request.known.into_iter().chain(typed).collect())
            }

            Outcome::Closed => Err(Refused::UserCanceled("the person closed it".to_owned())),
            Outcome::Withdrawn => Err(Refused::AgentCanceled("it was called off".to_owned())),
        }
    }

    async fn cancel_get_secrets(
        &self,
        connection_path: OwnedObjectPath,
        setting_name: String,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] bus: &Connection,
    ) -> Result<(), Refused> {
        from_the_manager(&header, bus).await?;

        if setting_name == VPN
            && let Some((pending, ends)) = self.open.lock().remove(&connection_path)
        {
            withdraw(&pending, &ends);
        }

        Ok(())
    }

    async fn save_secrets(
        &self,
        _connection: Settings,
        _connection_path: OwnedObjectPath,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] bus: &Connection,
    ) -> Result<(), Refused> {
        from_the_manager(&header, bus).await
    }

    async fn delete_secrets(
        &self,
        _connection: Settings,
        _connection_path: OwnedObjectPath,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] bus: &Connection,
    ) -> Result<(), Refused> {
        from_the_manager(&header, bus).await
    }
}

impl VpnSignIn {
    pub fn watched(asks: impl Fn(Self) -> bool + Send + Sync + Clone + 'static) {
        thread::spawn(move || {
            let mut patience = Patience::default();

            loop {
                if let Ok(connection) = block_on(Builder::system().build())
                    && block_on(serve(&connection, asks.clone())).is_ok()
                {
                    patience = Patience::default();
                }

                thread::sleep(patience.waits());
            }
        });
    }
}

async fn serve(
    connection: &Connection,
    asks: impl Fn(VpnSignIn) -> bool + Send + Sync + 'static,
) -> zbus::Result<()> {
    let open = Open::default();
    let agent = Agent {
        asks,
        open: Arc::clone(&open),
    };
    let comes_or_goes = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender("org.freedesktop.DBus")
        .member("NameOwnerChanged")
        .arg(0, MANAGER)
        .build()?;

    connection.object_server().at(AGENT_AT, agent).await?;

    let ears = Ears::open(connection, [comes_or_goes]).await?;
    let _ = register(connection).await;

    ears.hear(|message| {
        let has_left = message
            .body()
            .deserialize::<(String, String, String)>()
            .is_ok_and(|(_, _, owner)| owner.is_empty());

        if has_left {
            for (_, (pending, ends)) in open.lock().drain() {
                withdraw(&pending, &ends);
            }
        }

        has_left
    })
    .await;

    Ok(())
}

async fn register(connection: &Connection) -> zbus::Result<()> {
    const NAME: &str = "vde.consent";
    const TAKES_HINTS: u32 = 0x1;

    connection
        .call_method(
            Some(MANAGER),
            AGENTS_AT,
            Some(AGENTS),
            "RegisterWithCapabilities",
            &(NAME, TAKES_HINTS),
        )
        .await
        .map(|_| ())
}

async fn from_the_manager(header: &Header<'_>, bus: &Connection) -> Result<(), Refused> {
    if is_owner(header, bus, MANAGER).await {
        Ok(())
    } else {
        Err(Refused::PermissionDenied(
            "only NetworkManager asks here".to_owned(),
        ))
    }
}

fn withdraw(pending: &Pending, ends: &Sender<()>) {
    pending.comes(Outcome::Withdrawn);

    let _ = ends.send(());
}

fn answer(secrets: Words) -> Result<Settings, Refused> {
    let secrets = OwnedVariant::try_from(Variant::from(secrets))?;

    Ok(HashMap::from([(
        VPN.to_owned(),
        HashMap::from([(SECRETS.to_owned(), secrets)]),
    )]))
}

fn wanted_by_openvpn(data: &Words) -> Vec<Wanted> {
    const NOT_REQUIRED: u32 = 0x4;

    let is_required = |wanted: &Wanted| flags_of(data, wanted.key()) & NOT_REQUIRED == 0;
    let kind = data.get("connection-type").map(String::as_str);
    let mut wanted = Vec::new();

    if matches!(kind, Some("password" | "password-tls")) && is_required(&Wanted::Password) {
        wanted.push(Wanted::Password);
    }

    if matches!(kind, Some("tls" | "password-tls"))
        && data.get("key").is_some_and(|key| is_encrypted(key))
        && is_required(&Wanted::KeyPassword)
    {
        wanted.push(Wanted::KeyPassword);
    }

    if data.contains_key("http-proxy-username") && is_required(&Wanted::ProxyPassword) {
        wanted.push(Wanted::ProxyPassword);
    }

    wanted
}

fn wanted_by_flags(kind: &str, data: &Words) -> Vec<Wanted> {
    const ASKED_OF_AN_AGENT: u32 = 0x1 | 0x2;
    const NOT_REQUIRED: u32 = 0x4;

    let mut flagged: Vec<&str> = data
        .keys()
        .filter_map(|key| key.strip_suffix("-flags"))
        .filter(|secret| {
            let flags = flags_of(data, secret);

            flags & ASKED_OF_AN_AGENT != 0 && flags & NOT_REQUIRED == 0
        })
        .collect();

    flagged.sort_unstable();

    if !flagged.is_empty() {
        return flagged.into_iter().map(Wanted::of).collect();
    }

    match kind.rsplit('.').next() {
        Some("openconnect") => Vec::new(),
        Some("vpnc") => vec![Wanted::of("Xauth password"), Wanted::of("IPSec secret")],
        _ => vec![Wanted::Password],
    }
}

fn flags_of(data: &Words, secret: &str) -> u32 {
    data.get(&format!("{secret}-flags"))
        .and_then(|flags| flags.parse().ok())
        .unwrap_or(0)
}

fn is_encrypted(key: &str) -> bool {
    const LARGEST: u64 = 64 * 1024;
    const MARK: &[u8] = b"ENCRYPTED";
    const BUNDLE: [u8; 2] = [0x30, 0x82];

    let opened = File::options()
        .read(true)
        .custom_flags(rustix::fs::OFlags::NONBLOCK.bits().cast_signed())
        .open(key);
    let Ok(file) = opened else {
        return false;
    };

    if !file.metadata().is_ok_and(|about| about.is_file()) {
        return false;
    }

    let mut bytes = Zeroizing::new(Vec::new());

    file.take(LARGEST).read_to_end(&mut bytes).is_ok()
        && (bytes.starts_with(&BUNDLE) || bytes.windows(MARK.len()).any(|part| part == MARK))
}

fn plain(text: &str) -> String {
    const LONGEST: usize = 300;

    text.chars()
        .map(|letter| if letter.is_control() { ' ' } else { letter })
        .take(LONGEST)
        .collect::<String>()
        .trim()
        .to_owned()
}

#[cfg(test)]
mod tests {
    use std::{
        collections::HashMap,
        sync::mpsc::{Receiver, channel},
        thread,
        time::Duration,
    };

    use vde_core::Secret;
    use zbus::{Connection, OwnedObjectPath, OwnedVariant, Variant, block_on, fdo, interface};

    use super::{AGENT_AT, AGENTS_AT, VPN, VpnSignIn, Wanted, serve};
    use crate::{around::Settings, network::MANAGER, private_bus::Bus, said::Said};

    const PATIENCE: Duration = Duration::from_secs(10);
    const AGENT: &str = "org.freedesktop.NetworkManager.SecretAgent";
    const KEPT_AT: &str = "/org/freedesktop/NetworkManager/Settings/7";
    const MAY_ASK: u32 = 0x1;
    const ASKED_AGAIN: u32 = 0x2;

    struct Agents(std::sync::mpsc::Sender<(String, u32, String)>);

    #[interface(name = "org.freedesktop.NetworkManager.AgentManager")]
    impl Agents {
        fn register_with_capabilities(
            &self,
            identifier: String,
            capabilities: u32,
            #[zbus(header)] header: zbus::message::Header<'_>,
        ) -> fdo::Result<()> {
            let sender = header.sender().map(ToString::to_string).unwrap_or_default();

            self.0.send((identifier, capabilities, sender)).unwrap();
            Ok(())
        }
    }

    struct Stood {
        bus: Bus,
        manager: Connection,
        agent: String,
        registered: Receiver<(String, u32, String)>,
        asked: Receiver<VpnSignIn>,
    }

    impl Stood {
        fn up(name: &str) -> Self {
            let bus = Bus::new(name);
            let manager = bus.joined();
            let (registers, registered) = channel();
            let (asks, asked) = channel();

            block_on(manager.object_server().at(AGENTS_AT, Agents(registers))).unwrap();
            block_on(manager.request_name(MANAGER)).unwrap();

            let connection = bus.joined();

            thread::spawn(move || {
                let _ = block_on(serve(&connection, move |sign_in| {
                    asks.send(sign_in).is_ok()
                }));
            });

            let (identifier, capabilities, agent) = registered.recv_timeout(PATIENCE).unwrap();

            assert_eq!((identifier.as_str(), capabilities), ("vde.consent", 1));

            Self {
                bus,
                manager,
                agent,
                registered,
                asked,
            }
        }

        fn wants(
            &self,
            connection: Settings,
            setting: &'static str,
            hints: &[&str],
            flags: u32,
        ) -> thread::JoinHandle<Result<Settings, String>> {
            called(
                &self.manager,
                &self.agent,
                (connection, setting),
                hints,
                flags,
            )
        }

        fn calls_off(&self) {
            block_on(self.manager.call_method(
                Some(self.agent.as_str()),
                AGENT_AT,
                Some(AGENT),
                "CancelGetSecrets",
                &(path(), VPN),
            ))
            .unwrap();
        }
    }

    fn called(
        from: &Connection,
        agent: &str,
        (connection, setting): (Settings, &'static str),
        hints: &[&str],
        flags: u32,
    ) -> thread::JoinHandle<Result<Settings, String>> {
        let (from, agent) = (from.clone(), agent.to_owned());
        let hints: Vec<String> = hints.iter().map(|hint| (*hint).to_owned()).collect();

        thread::spawn(move || {
            let answered = block_on(from.call_method(
                Some(agent.as_str()),
                AGENT_AT,
                Some(AGENT),
                "GetSecrets",
                &(connection, path(), setting, hints, flags),
            ));

            match answered {
                Ok(answer) => Ok(answer.body().deserialize().unwrap()),

                Err(zbus::Error::MethodError(name, ..)) => {
                    Err(name.rsplit('.').next().unwrap().to_owned())
                }

                Err(other) => panic!("{other}"),
            }
        })
    }

    fn path() -> OwnedObjectPath {
        OwnedObjectPath::try_from(KEPT_AT).unwrap()
    }

    fn said(value: impl Into<Variant<'static>>) -> OwnedVariant {
        value.into().try_into().unwrap()
    }

    fn words(entries: &[(&str, &str)]) -> HashMap<String, String> {
        entries
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect()
    }

    fn vpn(kind: &str, data: &[(&str, &str)], secrets: &[(&str, &str)]) -> Settings {
        let mut vpn = Said::from([
            (
                "service-type".to_owned(),
                said(format!("org.freedesktop.NetworkManager.{kind}")),
            ),
            ("data".to_owned(), said(words(data))),
        ]);

        if !secrets.is_empty() {
            vpn.insert("secrets".to_owned(), said(words(secrets)));
        }

        HashMap::from([
            (
                "connection".to_owned(),
                Said::from([("id".to_owned(), said("Office"))]),
            ),
            (VPN.to_owned(), vpn),
        ])
    }

    fn signed(answer: &Settings) -> HashMap<String, String> {
        HashMap::try_from(answer[VPN]["secrets"].clone()).unwrap()
    }

    fn by_password() -> Settings {
        vpn("openvpn", &[("connection-type", "password")], &[])
    }

    #[test]
    fn a_password_is_asked_of_the_person_and_given_to_network_manager() {
        let stood = Stood::up("secret-password");

        let waits = stood.wants(by_password(), VPN, &[], MAY_ASK);
        let sign_in = stood.asked.recv_timeout(PATIENCE).unwrap();

        assert_eq!(sign_in.name, "Office");
        assert_eq!(sign_in.wanted, [Wanted::Password]);
        assert!(!sign_in.is_again && sign_in.said.is_none());

        sign_in.reply.give(vec![Secret::of("opens")]);

        assert_eq!(
            signed(&waits.join().unwrap().unwrap()),
            words(&[("password", "opens")])
        );
    }

    #[test]
    fn a_code_is_asked_with_the_words_of_the_server() {
        let stood = Stood::up("secret-code");
        let hints = [
            "x-dynamic-challenge-echo:challenge-response",
            "x-vpn-message:Type the code\nfrom your phone",
        ];

        let waits = stood.wants(by_password(), VPN, &hints, MAY_ASK);
        let sign_in = stood.asked.recv_timeout(PATIENCE).unwrap();

        assert_eq!(sign_in.wanted, [Wanted::Code { is_shown: true }]);
        assert_eq!(
            sign_in.said.as_deref(),
            Some("Type the code from your phone")
        );

        sign_in.reply.give(vec![Secret::of("123456")]);

        assert_eq!(
            signed(&waits.join().unwrap().unwrap()),
            words(&[("challenge-response", "123456")])
        );
    }

    #[test]
    fn only_network_manager_is_answered() {
        let stood = Stood::up("secret-stranger");
        let stranger = stood.bus.joined();

        let waits = called(&stranger, &stood.agent, (by_password(), VPN), &[], MAY_ASK);

        assert_eq!(waits.join().unwrap(), Err("PermissionDenied".to_owned()));
        assert!(stood.asked.try_recv().is_err());
    }

    #[test]
    fn a_window_that_is_closed_says_that_the_person_did_not_want_it() {
        let stood = Stood::up("secret-closed");

        let waits = stood.wants(by_password(), VPN, &[], MAY_ASK);

        drop(stood.asked.recv_timeout(PATIENCE).unwrap());

        assert_eq!(waits.join().unwrap(), Err("UserCanceled".to_owned()));
    }

    #[test]
    fn what_is_called_off_takes_its_window_with_it() {
        let stood = Stood::up("secret-called-off");

        let waits = stood.wants(by_password(), VPN, &[], MAY_ASK);
        let sign_in = stood.asked.recv_timeout(PATIENCE).unwrap();

        stood.calls_off();

        assert_eq!(waits.join().unwrap(), Err("AgentCanceled".to_owned()));

        sign_in.over.recv_timeout(PATIENCE).unwrap();
    }

    #[test]
    fn nothing_is_asked_where_there_is_nothing_to_ask_or_no_leave_to() {
        let stood = Stood::up("secret-nothing");

        for (connection, setting, flags) in [
            (by_password(), "802-11-wireless-security", MAY_ASK),
            (by_password(), VPN, 0),
            (by_password(), VPN, 0x8000_0000),
            (vpn("openconnect", &[], &[]), VPN, MAY_ASK),
        ] {
            let waits = stood.wants(connection, setting, &[], flags);

            assert_eq!(waits.join().unwrap(), Err("NoSecrets".to_owned()));
        }

        assert!(stood.asked.try_recv().is_err());
    }

    #[test]
    fn what_is_kept_already_is_asked_only_once_it_did_not_work() {
        let stood = Stood::up("secret-kept");
        let kept = || {
            vpn(
                "openvpn",
                &[("connection-type", "password")],
                &[("password", "old")],
            )
        };

        let waits = stood.wants(kept(), VPN, &[], MAY_ASK);

        assert_eq!(
            signed(&waits.join().unwrap().unwrap()),
            words(&[("password", "old")])
        );
        assert!(stood.asked.try_recv().is_err());

        let waits = stood.wants(kept(), VPN, &[], MAY_ASK | ASKED_AGAIN);
        let sign_in = stood.asked.recv_timeout(PATIENCE).unwrap();

        assert!(sign_in.is_again);

        sign_in.reply.give(vec![Secret::of("new")]);

        assert_eq!(
            signed(&waits.join().unwrap().unwrap()),
            words(&[("password", "new")])
        );
    }

    #[test]
    fn a_network_manager_that_comes_back_is_registered_with_anew() {
        let stood = Stood::up("secret-anew");
        let asks = |_| false;
        let connection = stood.bus.joined();

        let serves = thread::spawn(move || block_on(serve(&connection, asks)));

        stood.registered.recv_timeout(PATIENCE).unwrap();
        block_on(stood.manager.release_name(MANAGER)).unwrap();
        block_on(stood.manager.request_name(MANAGER)).unwrap();

        serves.join().unwrap().unwrap();
    }

    #[test]
    fn a_password_the_server_refused_midway_is_said_to_be_wrong() {
        let stood = Stood::up("secret-refused");
        let kept = vpn(
            "openvpn",
            &[("connection-type", "password")],
            &[("password", "old")],
        );
        let hints = ["password", "x-vpn-message:A password is required."];

        let waits = stood.wants(kept, VPN, &hints, MAY_ASK);
        let sign_in = stood.asked.recv_timeout(PATIENCE).unwrap();

        assert!(sign_in.is_again && sign_in.said.is_none());
        assert_eq!(sign_in.wanted, [Wanted::Password]);

        sign_in.reply.give(vec![Secret::of("new")]);

        assert_eq!(
            signed(&waits.join().unwrap().unwrap()),
            words(&[("password", "new")])
        );
    }

    #[test]
    fn what_is_wanted_is_told_by_the_kind_of_tunnel_and_what_it_says_of_its_secrets() {
        let wanted = |connection: Settings| super::Request::of(&connection, &[], false).wanted;
        let key = std::env::temp_dir().join(format!("vde-key-{}", std::process::id()));

        std::fs::write(&key, "-----BEGIN ENCRYPTED PRIVATE KEY-----\n").unwrap();

        let key_path = key.to_str().unwrap();

        assert_eq!(
            wanted(vpn(
                "openvpn",
                &[("connection-type", "password-tls"), ("key", key_path)],
                &[]
            )),
            [Wanted::Password, Wanted::KeyPassword]
        );
        assert_eq!(
            wanted(vpn(
                "openvpn",
                &[("connection-type", "password"), ("password-flags", "4")],
                &[]
            )),
            []
        );
        assert_eq!(
            wanted(vpn(
                "openvpn",
                &[("connection-type", "tls"), ("http-proxy-username", "nora"),],
                &[]
            )),
            [Wanted::ProxyPassword]
        );
        assert_eq!(
            wanted(vpn("vpnc", &[], &[])),
            [
                Wanted::Named("Xauth password".to_owned()),
                Wanted::Named("IPSec secret".to_owned()),
            ]
        );
        assert_eq!(
            wanted(vpn(
                "vpnc",
                &[("Xauth password-flags", "2"), ("IPSec secret-flags", "0")],
                &[]
            )),
            [Wanted::Named("Xauth password".to_owned())]
        );
        assert_eq!(wanted(vpn("l2tp", &[], &[])), [Wanted::Password]);

        std::fs::remove_file(key).unwrap();
    }

    #[test]
    fn nothing_that_is_shown_of_a_question_says_a_secret() {
        let shown = format!("{:?}", super::Outcome::Given(vec![Secret::of("hunter2")]));

        assert!(!shown.contains("hunter2"));
    }
}
