use std::{collections::HashMap, thread, time::Duration};

use zbus::{Connection, MatchRule, Message, Variant, block_on, connection::Builder, message::Type};

use crate::signals::Ears;

const NOTIFICATIONS: &str = "org.freedesktop.Notifications";
const NOTIFICATIONS_AT: &str = "/org/freedesktop/Notifications";
const DEFAULT: &str = "default";
const DBUS: &str = "org.freedesktop.DBus";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tidings {
    pub program: String,
    pub icon: String,
    pub title: String,
    pub body: String,
    pub does: String,
    pub is_urgent: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Heeded {
    Pressed { token: Option<String> },
    PutAway,
}

#[derive(Clone, Debug, Default)]
struct Awaited {
    number: u32,
    token: Option<String>,
}

impl Tidings {
    pub fn told(self, entry: &'static str, heeded: impl FnOnce(Heeded) + Send + 'static) {
        thread::spawn(move || {
            let answer = block_on(self.told_and_awaited(entry)).unwrap_or_else(|error| {
                eprintln!("{entry}: nobody was told: {error}");
                Heeded::PutAway
            });

            heeded(answer);
        });
    }

    pub fn left(&self, entry: &str, instead_of: u32) -> zbus::Result<u32> {
        block_on(async { self.left_on(&session().await?, entry, instead_of).await })
    }

    async fn left_on(&self, bus: &Connection, entry: &str, instead_of: u32) -> zbus::Result<u32> {
        until_somebody_shows_them(bus).await?;

        self.shown_on(bus, entry, instead_of).await
    }

    async fn told_and_awaited(&self, entry: &str) -> zbus::Result<Heeded> {
        let bus = session().await?;
        let ears = Ears::open(&bus, [heard_from_them()?]).await?;
        let number = self.shown_on(&bus, entry, 0).await?;

        let heeded = awaited(ears, number).await;

        drop(bus);
        Ok(heeded)
    }

    async fn shown_on(&self, bus: &Connection, entry: &str, instead_of: u32) -> zbus::Result<u32> {
        const URGENT: u8 = 2;
        const USUAL: u8 = 1;
        const AS_USUAL: i32 = -1;

        let hints = HashMap::from([
            ("desktop-entry", Variant::from(entry)),
            (
                "urgency",
                Variant::from(if self.is_urgent { URGENT } else { USUAL }),
            ),
        ]);
        let actions: &[&str] = if self.does.is_empty() {
            &[]
        } else {
            &[DEFAULT, &self.does]
        };

        bus.call_method(
            Some(NOTIFICATIONS),
            NOTIFICATIONS_AT,
            Some(NOTIFICATIONS),
            "Notify",
            &(
                self.program.as_str(),
                instead_of,
                self.icon.as_str(),
                self.title.as_str(),
                self.body.as_str(),
                actions,
                hints,
                AS_USUAL,
            ),
        )
        .await?
        .body()
        .deserialize()
    }
}

impl Awaited {
    fn hears(&mut self, member: &str, number: u32, said: &str) -> Option<Heeded> {
        if number != self.number {
            return None;
        }

        match member {
            "ActivationToken" => {
                self.token = Some(said.to_owned());
                None
            }

            "ActionInvoked" => Some(Heeded::Pressed {
                token: self.token.take(),
            }),

            "NotificationClosed" => Some(Heeded::PutAway),
            _ => None,
        }
    }
}

async fn session() -> zbus::Result<Connection> {
    const LONGEST_ANSWER: Duration = Duration::from_secs(5);

    Builder::session()
        .method_timeout(LONGEST_ANSWER)
        .build()
        .await
}

async fn until_somebody_shows_them(bus: &Connection) -> zbus::Result<()> {
    let comes = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender(DBUS)
        .member("NameOwnerChanged")
        .arg(0, NOTIFICATIONS)
        .build()?;
    let ears = Ears::open(bus, [comes]).await?;
    let is_there: bool = bus
        .call_method(
            Some(DBUS),
            "/org/freedesktop/DBus",
            Some(DBUS),
            "NameHasOwner",
            &NOTIFICATIONS,
        )
        .await?
        .body()
        .deserialize()?;

    if !is_there {
        ears.hear(|message| {
            message
                .body()
                .deserialize::<(String, String, String)>()
                .map_or(true, |(_, _, owner)| owner.is_empty())
        })
        .await;
    }

    Ok(())
}

fn heard_from_them() -> zbus::Result<MatchRule<'static>> {
    MatchRule::builder()
        .msg_type(Type::Signal)
        .interface(NOTIFICATIONS)
        .build()
}

async fn awaited(ears: Ears, number: u32) -> Heeded {
    let known = parking_lot::Mutex::new((
        Awaited {
            number,
            token: None,
        },
        None,
    ));

    ears.hear(|message| {
        let (awaited, answer) = &mut *known.lock();

        *answer = said_in(message)
            .and_then(|(member, number, said)| awaited.hears(&member, number, &said));
        answer.is_none()
    })
    .await;

    known.into_inner().1.unwrap_or(Heeded::PutAway)
}

fn said_in(message: &Message) -> Option<(String, u32, String)> {
    let member = message.header().member()?.to_string();
    let body = message.body();

    if let Ok((number, said)) = body.deserialize::<(u32, String)>() {
        return Some((member, number, said));
    }

    let (number, _): (u32, u32) = body.deserialize().ok()?;

    Some((member, number, String::new()))
}

#[cfg(test)]
mod tests {
    use std::{collections::HashMap, sync::mpsc, thread, time::Duration};

    use zbus::{Message, OwnedVariant, block_on, interface};

    use super::{Awaited, Heeded, NOTIFICATIONS, NOTIFICATIONS_AT, Tidings, said_in};
    use crate::private_bus::Bus;

    struct Shows(mpsc::Sender<(u32, String, u8)>);

    #[interface(name = "org.freedesktop.Notifications")]
    impl Shows {
        #[allow(clippy::too_many_arguments)]
        fn notify(
            &self,
            _program: String,
            instead_of: u32,
            _icon: String,
            title: String,
            _body: String,
            _actions: Vec<String>,
            hints: HashMap<String, OwnedVariant>,
            _lasts: i32,
        ) -> u32 {
            let urgency = u8::try_from(&hints["urgency"]).unwrap();

            let _ = self.0.send((instead_of, title, urgency));
            7
        }
    }

    fn heard(awaited: &mut Awaited, message: &Message) -> Option<Heeded> {
        let (member, number, said) = said_in(message).unwrap();

        awaited.hears(&member, number, &said)
    }

    #[test]
    fn a_press_comes_with_what_opens_a_window_and_that_of_another_notice_is_let_be() {
        let signal = |member| Message::signal(NOTIFICATIONS_AT, NOTIFICATIONS, member);
        let mut awaited = Awaited {
            number: 7,
            token: None,
        };

        let token = signal("ActivationToken").build(&(7_u32, "abc")).unwrap();
        let other = signal("ActionInvoked").build(&(8_u32, "default")).unwrap();
        let pressed = signal("ActionInvoked").build(&(7_u32, "default")).unwrap();

        assert_eq!(heard(&mut awaited, &token), None);
        assert_eq!(heard(&mut awaited, &other), None);
        assert_eq!(
            heard(&mut awaited, &pressed),
            Some(Heeded::Pressed {
                token: Some("abc".to_owned()),
            })
        );
    }

    #[test]
    fn a_notice_that_was_put_away_is_no_longer_waited_for() {
        let closed = Message::signal(NOTIFICATIONS_AT, NOTIFICATIONS, "NotificationClosed")
            .build(&(7_u32, 2_u32))
            .unwrap();
        let mut awaited = Awaited {
            number: 7,
            token: None,
        };

        assert_eq!(heard(&mut awaited, &closed), Some(Heeded::PutAway));
    }

    #[test]
    fn what_is_left_for_the_person_waits_for_somebody_who_shows_it() {
        let bus = Bus::new("left");
        let (says, said) = mpsc::channel();
        let (numbers, number) = mpsc::channel();
        let ours = bus.joined();

        thread::spawn(move || {
            let notice = Tidings {
                title: "Look".to_owned(),
                is_urgent: true,
                ..Tidings::default()
            };

            numbers
                .send(block_on(notice.left_on(&ours, "vde-lock", 4)).unwrap())
                .unwrap();
        });

        assert!(number.recv_timeout(Duration::from_millis(300)).is_err());

        let theirs = bus.joined();

        block_on(async {
            theirs
                .object_server()
                .at(NOTIFICATIONS_AT, Shows(says))
                .await
                .unwrap();
            theirs.request_name(NOTIFICATIONS).await.unwrap();
        });

        let patience = Duration::from_secs(5);

        assert_eq!(number.recv_timeout(patience).unwrap(), 7);
        assert_eq!(said.try_recv().unwrap(), (4, "Look".to_owned(), 2));
    }
}
