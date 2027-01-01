use std::{collections::HashMap, thread, time::Duration};

use zbus::{Connection, MatchRule, Message, Variant, block_on, connection::Builder, message::Type};

use crate::signals::Ears;

pub(crate) const NOTIFICATIONS: &str = "org.freedesktop.Notifications";
pub(crate) const NOTIFICATIONS_AT: &str = "/org/freedesktop/Notifications";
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
    Pressed {
        token: Option<String>,
    },
    Answered {
        answer: String,
        token: Option<String>,
    },
    PutAway,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Shown {
    pub number: u32,
    pub by: Option<String>,
}

#[derive(Clone, Debug, Default)]
struct Awaited {
    shown: Shown,
    token: Option<String>,
}

impl Tidings {
    pub fn told(self, entry: &'static str, heeded: impl FnOnce(Heeded) + Send + 'static) {
        self.told_with_answers(entry, Vec::new(), heeded);
    }

    pub fn told_with_answers(
        self,
        entry: &'static str,
        answers: Vec<(&'static str, String)>,
        heeded: impl FnOnce(Heeded) + Send + 'static,
    ) {
        thread::spawn(move || {
            heeded(or_put_away(
                block_on(self.told_and_awaited(entry, &answers)),
                entry,
            ));
        });
    }

    pub fn told_once_somebody_shows_it(
        self,
        entry: &'static str,
        heeded: impl FnOnce(Heeded) + Send + 'static,
    ) {
        thread::spawn(move || {
            let answer = block_on(async {
                until_somebody_shows_them(&session().await?).await?;
                self.told_and_awaited(entry, &[]).await
            });

            heeded(or_put_away(answer, entry));
        });
    }

    pub fn left(&self, entry: &str, instead_of: u32) -> zbus::Result<u32> {
        block_on(async { self.left_on(&session().await?, entry, instead_of).await })
    }

    async fn left_on(&self, bus: &Connection, entry: &str, instead_of: u32) -> zbus::Result<u32> {
        until_somebody_shows_them(bus).await?;

        Ok(self.shown_on(bus, entry, (instead_of, &[])).await?.number)
    }

    async fn told_and_awaited(
        &self,
        entry: &str,
        answers: &[(&str, String)],
    ) -> zbus::Result<Heeded> {
        let bus = session().await?;
        let ears = Ears::open(&bus, [heard_from_them()?]).await?;
        let shown = self.shown_on(&bus, entry, (0, answers)).await?;

        let heeded = awaited(ears, shown).await;

        drop(bus);
        Ok(heeded)
    }

    pub(crate) async fn shown_on(
        &self,
        bus: &Connection,
        entry: &str,
        (instead_of, answers): (u32, &[(&str, String)]),
    ) -> zbus::Result<Shown> {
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
        let pressed = Some((DEFAULT, &self.does)).filter(|(_, does)| !does.is_empty());
        let actions: Vec<&str> = pressed
            .into_iter()
            .chain(answers.iter().map(|(answer, does)| (*answer, does)))
            .flat_map(|(answer, does)| [answer, does.as_str()])
            .collect();

        let answer = bus
            .call_method(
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
            .await?;

        Ok(Shown {
            number: answer.body().deserialize()?,
            by: answer.header().sender().map(ToString::to_string),
        })
    }
}

impl Awaited {
    fn hears(&mut self, message: &Message) -> Option<Heeded> {
        let header = message.header();
        let (member, number, said) = said_in(message)?;
        let is_by_who_shows_it =
            header.sender().map(|sender| sender.as_str()) == self.shown.by.as_deref();

        if number != self.shown.number || !is_by_who_shows_it {
            return None;
        }

        match member.as_str() {
            "ActivationToken" => {
                self.token = Some(said);
                None
            }

            "ActionInvoked" if said == DEFAULT => Some(Heeded::Pressed {
                token: self.token.take(),
            }),

            "ActionInvoked" => Some(Heeded::Answered {
                answer: said,
                token: self.token.take(),
            }),

            "NotificationClosed" => Some(Heeded::PutAway),
            _ => None,
        }
    }
}

fn or_put_away(answer: zbus::Result<Heeded>, entry: &str) -> Heeded {
    answer.unwrap_or_else(|error| {
        eprintln!("{entry}: nobody was told: {error}");
        Heeded::PutAway
    })
}

pub(crate) async fn session() -> zbus::Result<Connection> {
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

pub(crate) fn heard_from_them() -> zbus::Result<MatchRule<'static>> {
    MatchRule::builder()
        .msg_type(Type::Signal)
        .interface(NOTIFICATIONS)
        .build()
}

async fn awaited(ears: Ears, shown: Shown) -> Heeded {
    let known = parking_lot::Mutex::new((Awaited { shown, token: None }, None));

    ears.hear(|message| {
        let (awaited, answer) = &mut *known.lock();

        *answer = awaited.hears(message);
        answer.is_none()
    })
    .await;

    known.into_inner().1.unwrap_or(Heeded::PutAway)
}

pub(crate) fn said_in(message: &Message) -> Option<(String, u32, String)> {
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

    use zbus::{Message, OwnedVariant, block_on, interface, message::Builder};

    use super::{Awaited, Heeded, NOTIFICATIONS, NOTIFICATIONS_AT, Shown, Tidings};
    use crate::private_bus::Bus;

    const SHOWS_THEM: &str = ":1.5";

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

    fn signal(from: &'static str, member: &'static str) -> Builder<'static> {
        Message::signal(NOTIFICATIONS_AT, NOTIFICATIONS, member).sender(from)
    }

    fn seven() -> Awaited {
        Awaited {
            shown: Shown {
                number: 7,
                by: Some(SHOWS_THEM.to_owned()),
            },
            token: None,
        }
    }

    #[test]
    fn a_press_comes_with_what_opens_a_window_and_that_of_another_notice_is_let_be() {
        let signal = |member| signal(SHOWS_THEM, member);
        let mut awaited = seven();

        let token = signal("ActivationToken").build(&(7_u32, "abc")).unwrap();
        let other = signal("ActionInvoked").build(&(8_u32, "default")).unwrap();
        let pressed = signal("ActionInvoked").build(&(7_u32, "default")).unwrap();

        assert_eq!(awaited.hears(&token), None);
        assert_eq!(awaited.hears(&other), None);
        assert_eq!(
            awaited.hears(&pressed),
            Some(Heeded::Pressed {
                token: Some("abc".to_owned()),
            })
        );
    }

    #[test]
    fn a_press_on_one_of_the_answers_says_which_it_was() {
        let pressed = signal(SHOWS_THEM, "ActionInvoked")
            .build(&(7_u32, "show"))
            .unwrap();

        assert_eq!(
            seven().hears(&pressed),
            Some(Heeded::Answered {
                answer: "show".to_owned(),
                token: None,
            })
        );
    }

    #[test]
    fn a_notice_that_was_put_away_is_no_longer_waited_for() {
        let closed = signal(SHOWS_THEM, "NotificationClosed")
            .build(&(7_u32, 2_u32))
            .unwrap();

        assert_eq!(seven().hears(&closed), Some(Heeded::PutAway));
    }

    #[test]
    fn what_another_program_says_of_a_notice_is_not_believed() {
        let signal = |member| signal(":1.66", member);
        let mut awaited = seven();

        let token = signal("ActivationToken").build(&(7_u32, "abc")).unwrap();
        let pressed = signal("ActionInvoked").build(&(7_u32, "default")).unwrap();
        let closed = signal("NotificationClosed").build(&(7_u32, 2_u32)).unwrap();

        for made_up in [token, pressed, closed] {
            assert_eq!(awaited.hears(&made_up), None);
        }

        assert_eq!(awaited.token, None);
    }

    #[test]
    fn who_shows_a_notice_is_known_by_the_answer() {
        let bus = Bus::new("shown-by");
        let (ours, theirs) = (bus.joined(), bus.joined());
        let (says, _said) = mpsc::channel();

        block_on(async {
            theirs
                .object_server()
                .at(NOTIFICATIONS_AT, Shows(says))
                .await
                .unwrap();
            theirs.request_name(NOTIFICATIONS).await.unwrap();

            let shown = Tidings::default()
                .shown_on(&ours, "vde-lock", (0, &[]))
                .await
                .unwrap();

            assert_eq!(shown.number, 7);
            assert_eq!(shown.by, theirs.unique_name().map(|name| name.to_string()));
        });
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
