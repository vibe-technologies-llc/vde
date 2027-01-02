use std::{
    iter::once,
    sync::mpsc::{Receiver, Sender, channel},
    thread,
};

use zbus::{
    Connection, DBusError as _, MatchRule, Proxy, block_on,
    proxy::MethodFlags,
    zvariant::{DynamicType, Type},
};

use crate::{signals::Ears, words};

#[derive(Clone, Debug, thiserror::Error)]
pub enum NotDone {
    #[error("{}", words::not_done_not_allowed())]
    NotAllowed,
    #[error("{}", words::not_done_no_service())]
    NoService,
    #[error("{}", words::not_done_kept_by_the_network())]
    KeptByTheNetwork,
    #[error("{}", words::not_done_switched_off_outside())]
    SwitchedOffOutside,
    #[error("{}", words::not_done_password_not_set(name))]
    PasswordNotSet {
        name: String,
        #[source]
        source: Box<Self>,
    },
    #[error("{}", words::not_done_by_the_system())]
    Bus {
        #[source]
        source: zbus::Error,
    },
}

#[derive(Clone, Debug)]
pub enum Told<S, D> {
    Now(Option<S>),
    Answered(D, Result<(), NotDone>),
}

#[derive(Debug)]
pub struct Asks<D> {
    turns: Sender<Turn<D>>,
}

#[derive(Debug)]
enum Turn<D> {
    Do(D),
    Look,
}

pub(crate) trait Served: Send + 'static {
    type State;
    type Deed: Clone + Send + 'static;

    fn heeds(&self) -> zbus::Result<Vec<MatchRule<'static>>>;

    fn read(&self, connection: &Connection) -> zbus::Result<Self::State>;

    fn does(&self, connection: &Connection, deed: &Self::Deed) -> Result<(), NotDone>;
}

impl From<zbus::Error> for NotDone {
    fn from(source: zbus::Error) -> Self {
        const REFUSALS: [&str; 6] = [
            "org.freedesktop.DBus.Error.AccessDenied",
            "org.freedesktop.DBus.Error.InteractiveAuthorizationRequired",
            "org.freedesktop.PolicyKit1.Error.NotAuthorized",
            "org.freedesktop.Accounts.Error.PermissionDenied",
            "org.freedesktop.NetworkManager.PermissionDenied",
            "org.freedesktop.NetworkManager.Settings.PermissionDenied",
        ];
        const ABSENCES: [&str; 3] = [
            "org.freedesktop.DBus.Error.ServiceUnknown",
            "org.freedesktop.DBus.Error.NameHasNoOwner",
            "org.freedesktop.DBus.Error.UnknownObject",
        ];
        const BY_THE_NETWORK: &str = "org.freedesktop.timedate1.AutomaticTimeSyncEnabled";

        let name = match &source {
            zbus::Error::MethodError(name, ..) => name.as_str().to_owned(),
            zbus::Error::FDO(error) => error.name().as_str().to_owned(),
            _ => String::new(),
        };

        if REFUSALS.contains(&name.as_str()) {
            Self::NotAllowed
        } else if ABSENCES.contains(&name.as_str()) {
            Self::NoService
        } else if name == BY_THE_NETWORK {
            Self::KeptByTheNetwork
        } else {
            eprintln!("vde-status: a service refused: {source}");

            Self::Bus { source }
        }
    }
}

impl<D> Clone for Asks<D> {
    fn clone(&self) -> Self {
        Self {
            turns: self.turns.clone(),
        }
    }
}

impl<D> Asks<D> {
    pub fn does(&self, deed: D) {
        let _ = self.turns.send(Turn::Do(deed));
    }

    pub fn looks(&self) {
        let _ = self.turns.send(Turn::Look);
    }
}

pub(crate) fn served<S: Served>(
    service: S,
    connect: impl Fn() -> zbus::Result<Connection> + Send + 'static,
    told: impl Fn(Told<S::State, S::Deed>) -> bool + Send + 'static,
) -> Asks<S::Deed> {
    let (turns, waiting) = channel();
    let asks = Asks { turns };
    let of_signals = asks.turns.clone();

    thread::spawn(move || keep_up(&service, &connect, &of_signals, &waiting, &told));
    asks
}

pub(crate) async fn called<B: serde::Serialize + DynamicType>(
    connection: &Connection,
    service: (&str, &str, &str),
    method: &str,
    body: &B,
) -> Result<(), NotDone> {
    let _: Option<()> = answered(connection, service, method, body).await?;

    Ok(())
}

pub(crate) async fn answered<B, R>(
    connection: &Connection,
    (service, path, interface): (&str, &str, &str),
    method: &str,
    body: &B,
) -> Result<Option<R>, NotDone>
where
    B: serde::Serialize + DynamicType,
    R: for<'a> serde::Deserialize<'a> + Type,
{
    let proxy = Proxy::new(connection, service, path, interface).await?;

    Ok(proxy
        .call_with_flags(method, MethodFlags::ALLOW_INTERACTIVE_AUTH, body)
        .await?)
}

fn keep_up<S: Served>(
    service: &S,
    connect: &impl Fn() -> zbus::Result<Connection>,
    turns: &Sender<Turn<S::Deed>>,
    waiting: &Receiver<Turn<S::Deed>>,
    told: &impl Fn(Told<S::State, S::Deed>) -> bool,
) {
    let mut connection = None;

    loop {
        if connection.is_none() {
            connection = connect().ok();

            if let Some(connection) = &connection {
                heed(service, connection, turns.clone());
            }
        }

        let state = connection
            .as_ref()
            .and_then(|connection| service.read(connection).ok());

        if !told(Told::Now(state)) {
            return;
        }

        let Ok(first) = waiting.recv() else {
            return;
        };

        for turn in once(first).chain(waiting.try_iter()) {
            let Turn::Do(deed) = turn else {
                continue;
            };
            let outcome = connection
                .as_ref()
                .map_or(Err(NotDone::NoService), |connection| {
                    service.does(connection, &deed)
                });

            if !told(Told::Answered(deed, outcome)) {
                return;
            }
        }
    }
}

fn heed<S: Served>(service: &S, connection: &Connection, turns: Sender<Turn<S::Deed>>) {
    let Ok(rules) = service.heeds() else {
        return;
    };
    let connection = connection.clone();

    thread::spawn(move || {
        block_on(async {
            if let Ok(ears) = Ears::open(&connection, rules).await {
                ears.hear(|_| turns.send(Turn::Look).is_ok()).await;
            }
        });
    });
}

#[cfg(test)]
pub(crate) mod tests {
    use std::{os::unix::net::UnixStream, thread};

    use zbus::{Connection, Guid, block_on, connection::Builder};

    use super::NotDone;
    use crate::refusal::tests::refused;

    #[test]
    fn what_a_service_says_in_its_own_words_is_not_shown() {
        let busy = refused("org.freedesktop.Accounts.Error.Failed", "exit status: 8");
        let told = NotDone::from(busy).to_string();

        assert_eq!(told, "The system could not do this. Try again.");
    }

    pub(crate) fn connected(
        serves: impl FnOnce(Builder<'_>) -> Builder<'_> + Send + 'static,
    ) -> (Connection, Connection) {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let server = thread::spawn(move || {
            let served = Builder::unix_stream(theirs).server(Guid::generate()).p2p();

            block_on(serves(served).build()).unwrap()
        });
        let client = block_on(Builder::unix_stream(ours).p2p().build()).unwrap();

        (client, server.join().unwrap())
    }

    #[test]
    fn error_stays_small_enough_for_result_large_err() {
        assert!(size_of::<NotDone>() <= 128, "{}", size_of::<NotDone>());
    }
}
