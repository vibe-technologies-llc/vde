mod enrolling;
#[cfg(any(test, feature = "stand-in"))]
pub mod stand_in;
#[cfg(test)]
mod tests;
mod watching;

use std::{
    collections::VecDeque,
    future::poll_fn,
    pin::Pin,
    sync::Arc,
    task::{Context, Poll, Waker},
    thread,
    time::Duration,
};

use futures_core::Stream;
use parking_lot::Mutex;
use zbus::{
    Connection, MatchRule, Message, MessageStream, OwnedObjectPath, OwnedVariant,
    connection::Builder, message::Type, names::OwnedUniqueName, zvariant::DynamicType,
};

pub use crate::fingers::{
    enrolling::{Enrolled, Enrolment, Taken},
    watching::{Touched, Watching, Wink},
};
use crate::words;

const FPRINT: &str = "net.reactivated.Fprint";
const MANAGER_AT: &str = "/net/reactivated/Fprint/Manager";
const MANAGER: &str = "net.reactivated.Fprint.Manager";
const DEVICE: &str = "net.reactivated.Fprint.Device";
const DBUS: &str = "org.freedesktop.DBus";
const DBUS_AT: &str = "/org/freedesktop/DBus";

#[derive(Clone, Debug)]
pub struct Fprint {
    address: String,
    owner: u32,
    person: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scan {
    #[default]
    Press,
    Swipe,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slip {
    Unread,
    TooShort,
    NotCentred,
    StillThere,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Finger {
    LeftThumb,
    LeftIndex,
    LeftMiddle,
    LeftRing,
    LeftLittle,
    RightThumb,
    RightIndex,
    RightMiddle,
    RightRing,
    RightLittle,
}

#[derive(Debug, thiserror::Error)]
pub enum FingerError {
    #[error("{}", words::fingers_no_bus())]
    NoBus(#[source] zbus::Error),
    #[error("{}", words::fingers_no_service())]
    NoService(#[source] zbus::Error),
    #[error("who answers as fprintd runs as {user} and is not believed")]
    Stranger { user: u32 },
    #[error("{}", words::fingers_no_reader())]
    NoReader,
    #[error("{}", words::fingers_busy())]
    Busy,
    #[error("{}", words::fingers_not_allowed())]
    NotAllowed,
    #[error("{}", words::fingers_refused())]
    Refused(#[source] zbus::Error),
    #[error("{}", words::fingers_duplicate())]
    Duplicate,
    #[error("{}", words::fingers_full())]
    Full,
    #[error("{}", words::fingers_unplugged())]
    Unplugged,
    #[error("{}", words::fingers_not_taken_in())]
    NotTakenIn,
    #[error("{}", words::fingers_stopped())]
    Stopped,
}

#[derive(Debug)]
struct Orders<O>(Arc<Mutex<Inbox<O>>>);

#[derive(Debug)]
struct Inbox<O> {
    waiting: VecDeque<O>,
    waker: Option<Waker>,
}

#[derive(Debug)]
enum Next<O> {
    Order(O),
    Heard(usize, Message),
    BusGone,
}

#[derive(Debug)]
struct Reader {
    connection: Connection,
    owner: OwnedUniqueName,
    path: OwnedObjectPath,
    person: String,
}

impl Fprint {
    pub fn of_the_system() -> Self {
        const SYSTEM_BUS: &str = "unix:path=/run/dbus/system_bus_socket";
        const ROOT: u32 = 0;

        Self::at(SYSTEM_BUS.to_owned(), ROOT)
    }

    pub const fn at(address: String, owner: u32) -> Self {
        Self {
            address,
            owner,
            person: String::new(),
        }
    }

    pub fn for_the_person(self, person: &str) -> Self {
        Self {
            person: person.to_owned(),
            ..self
        }
    }

    async fn connected(&self) -> Result<Connection, FingerError> {
        Builder::address(self.address.as_str())
            .build()
            .await
            .map_err(FingerError::NoBus)
    }

    async fn reader(&self, connection: &Connection) -> Result<Reader, FingerError> {
        let owner = owner_of_fprintd(connection).await?;
        let user: u32 = connection
            .call_method(
                Some(DBUS),
                DBUS_AT,
                Some(DBUS),
                "GetConnectionUnixUser",
                &owner.as_str(),
            )
            .await
            .and_then(|reply| reply.body().deserialize())
            .map_err(FingerError::NoService)?;

        if user != self.owner {
            return Err(FingerError::Stranger { user });
        }

        let path = connection
            .call_method(
                Some(owner.as_str()),
                MANAGER_AT,
                Some(MANAGER),
                "GetDefaultDevice",
                &(),
            )
            .await
            .and_then(|reply| reply.body().deserialize())
            .map_err(told_by_fprintd)?;

        Ok(Reader {
            connection: connection.clone(),
            owner,
            path,
            person: self.person.clone(),
        })
    }
}

impl<O> Clone for Orders<O> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}

impl<O> Default for Orders<O> {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(Inbox {
            waiting: VecDeque::new(),
            waker: None,
        })))
    }
}

impl<O: Send + 'static> Orders<O> {
    fn send(&self, order: O) {
        let waker = {
            let mut inbox = self.0.lock();

            inbox.waiting.push_back(order);
            inbox.waker.take()
        };

        if let Some(waker) = waker {
            waker.wake();
        }
    }

    fn send_after(&self, wait: Duration, order: O) {
        let orders = self.clone();

        thread::spawn(move || {
            thread::sleep(wait);
            orders.send(order);
        });
    }

    fn poll(&self, context: &Context<'_>) -> Poll<O> {
        let mut inbox = self.0.lock();

        inbox.waiting.pop_front().map_or_else(
            || {
                inbox.waker = Some(context.waker().clone());
                Poll::Pending
            },
            Poll::Ready,
        )
    }

    async fn next<const N: usize>(&self, mut streams: [Option<&mut MessageStream>; N]) -> Next<O> {
        poll_fn(|context| {
            if let Poll::Ready(order) = self.poll(context) {
                return Poll::Ready(Next::Order(order));
            }

            for (which, stream) in streams.iter_mut().enumerate() {
                let Some(stream) = stream else {
                    continue;
                };

                match Pin::new(&mut **stream).poll_next(context) {
                    Poll::Ready(Some(Ok(message))) => {
                        return Poll::Ready(Next::Heard(which, message));
                    }

                    Poll::Ready(Some(Err(_)) | None) => return Poll::Ready(Next::BusGone),
                    Poll::Pending => {}
                }
            }

            Poll::Pending
        })
        .await
    }
}

impl Finger {
    pub const ALL: [Self; 10] = [
        Self::RightIndex,
        Self::LeftIndex,
        Self::RightThumb,
        Self::LeftThumb,
        Self::RightMiddle,
        Self::LeftMiddle,
        Self::RightRing,
        Self::LeftRing,
        Self::RightLittle,
        Self::LeftLittle,
    ];

    pub const fn told_to_fprintd(self) -> &'static str {
        match self {
            Self::LeftThumb => "left-thumb",
            Self::LeftIndex => "left-index-finger",
            Self::LeftMiddle => "left-middle-finger",
            Self::LeftRing => "left-ring-finger",
            Self::LeftLittle => "left-little-finger",
            Self::RightThumb => "right-thumb",
            Self::RightIndex => "right-index-finger",
            Self::RightMiddle => "right-middle-finger",
            Self::RightRing => "right-ring-finger",
            Self::RightLittle => "right-little-finger",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::LeftThumb => words::finger_left_thumb(),
            Self::LeftIndex => words::finger_left_index(),
            Self::LeftMiddle => words::finger_left_middle(),
            Self::LeftRing => words::finger_left_ring(),
            Self::LeftLittle => words::finger_left_little(),
            Self::RightThumb => words::finger_right_thumb(),
            Self::RightIndex => words::finger_right_index(),
            Self::RightMiddle => words::finger_right_middle(),
            Self::RightRing => words::finger_right_ring(),
            Self::RightLittle => words::finger_right_little(),
        }
    }

    fn known_as(said: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|finger| finger.told_to_fprintd() == said)
    }
}

impl Slip {
    fn known_as(said: &str) -> Option<Self> {
        match said {
            "retry-scan" => Some(Self::Unread),
            "swipe-too-short" => Some(Self::TooShort),
            "finger-not-centered" => Some(Self::NotCentred),
            "remove-and-retry" => Some(Self::StillThere),
            _ => None,
        }
    }
}

impl Reader {
    async fn asks<B>(&self, method: &str, body: &B) -> Result<Message, FingerError>
    where
        B: serde::Serialize + DynamicType,
    {
        self.connection
            .call_method(
                Some(self.owner.as_str()),
                &self.path,
                Some(DEVICE),
                method,
                body,
            )
            .await
            .map_err(told_by_fprintd)
    }

    async fn fingers(&self) -> Result<Vec<Finger>, FingerError> {
        let listed = self
            .asks("ListEnrolledFingers", &self.person)
            .await
            .and_then(|reply| {
                reply
                    .body()
                    .deserialize::<Vec<String>>()
                    .map_err(FingerError::Refused)
            });

        match listed {
            Ok(names) => Ok(names
                .iter()
                .filter_map(|name| Finger::known_as(name))
                .collect()),

            Err(FingerError::Refused(error)) if is_called(&error, "NoEnrolledPrints") => {
                Ok(Vec::new())
            }

            Err(error) => Err(error),
        }
    }

    async fn property(&self, name: &str) -> Option<OwnedVariant> {
        self.connection
            .call_method(
                Some(self.owner.as_str()),
                &self.path,
                Some("org.freedesktop.DBus.Properties"),
                "Get",
                &(DEVICE, name),
            )
            .await
            .ok()?
            .body()
            .deserialize()
            .ok()
    }

    async fn scan(&self) -> Scan {
        let said = self
            .property("scan-type")
            .await
            .and_then(|value| String::try_from(value).ok());

        if said.as_deref() == Some("swipe") {
            Scan::Swipe
        } else {
            Scan::Press
        }
    }

    async fn hears(&self, signal: &str) -> Result<MessageStream, FingerError> {
        let rule = MatchRule::builder()
            .msg_type(Type::Signal)
            .sender(self.owner.as_str())
            .path(&self.path)
            .interface(DEVICE)
            .member(signal)
            .build()
            .map_err(FingerError::Refused)?;

        MessageStream::for_match_rule(rule, &self.connection, None)
            .await
            .map_err(FingerError::Refused)
    }

    fn status_in(&self, message: &Message, signal: &str) -> Option<(String, bool)> {
        let header = message.header();
        let is_from_the_reader = header.message_type() == Type::Signal
            && header
                .sender()
                .is_some_and(|sender| sender.as_str() == self.owner.as_str())
            && header
                .path()
                .is_some_and(|path| path.as_str() == self.path.as_str())
            && header
                .interface()
                .is_some_and(|interface| interface.as_str() == DEVICE)
            && header
                .member()
                .is_some_and(|member| member.as_str() == signal);

        is_from_the_reader
            .then(|| message.body().deserialize().ok())
            .flatten()
    }
}

async fn hears_fprintd_go(connection: &Connection) -> Result<MessageStream, FingerError> {
    let rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender(DBUS)
        .member("NameOwnerChanged")
        .arg(0, FPRINT)
        .build()
        .map_err(FingerError::NoBus)?;

    MessageStream::for_match_rule(rule, connection, None)
        .await
        .map_err(FingerError::NoBus)
}

fn is_the_end_of(message: &Message, owner: &OwnedUniqueName) -> bool {
    let is_told_by_the_bus = message
        .header()
        .sender()
        .is_some_and(|sender| sender.as_str() == DBUS);

    is_told_by_the_bus
        && message
            .body()
            .deserialize::<(String, String, String)>()
            .is_ok_and(|(name, old, _)| name == FPRINT && old == owner.as_str())
}

async fn owner_of_fprintd(connection: &Connection) -> Result<OwnedUniqueName, FingerError> {
    let asked = async || {
        connection
            .call_method(Some(DBUS), DBUS_AT, Some(DBUS), "GetNameOwner", &FPRINT)
            .await
            .and_then(|reply| reply.body().deserialize::<OwnedUniqueName>())
    };

    if let Ok(owner) = asked().await {
        return Ok(owner);
    }

    connection
        .call_method(
            Some(DBUS),
            DBUS_AT,
            Some(DBUS),
            "StartServiceByName",
            &(FPRINT, 0_u32),
        )
        .await
        .map_err(FingerError::NoService)?;

    asked().await.map_err(FingerError::NoService)
}

fn is_called(error: &zbus::Error, name: &str) -> bool {
    matches!(
        error,
        zbus::Error::MethodError(called, _, _)
            if called.as_str().strip_prefix("net.reactivated.Fprint.Error.") == Some(name)
    )
}

fn told_by_fprintd(error: zbus::Error) -> FingerError {
    if is_called(&error, "NoSuchDevice") {
        FingerError::NoReader
    } else if is_called(&error, "AlreadyInUse") {
        FingerError::Busy
    } else if is_called(&error, "PermissionDenied") {
        FingerError::NotAllowed
    } else {
        FingerError::Refused(error)
    }
}
