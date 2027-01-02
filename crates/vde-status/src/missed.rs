use std::{
    collections::HashMap,
    iter::once,
    sync::mpsc::{Receiver, Sender, channel},
    thread,
};

use zbus::{Connection, MatchRule, Proxy, Variant, block_on, message::Type, proxy::MethodFlags};

use crate::{patience::Patience, signals::Ears, words};

const SERVICE: &str = "org.freedesktop.Notifications";
const AT: &str = "/org/freedesktop/Notifications";
const CENTRE: &str = "vde.Notifications1";
const UNASKED: MethodFlags = MethodFlags::NO_AUTO_START;
const NEVER_SHOWN: u32 = 2;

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

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Image {
    pub width: i32,
    pub height: i32,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Notice {
    pub id: u32,
    pub program: String,
    pub summary: String,
    pub body: String,
    pub came: u64,
    pub is_urgent: bool,
    pub actions: Vec<(String, String)>,
    pub image: Option<Image>,
    pub badge: Option<Image>,
    pub was_never_shown: bool,
    pub reply: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Missed {
    pub count: usize,
    pub notices: Vec<Notice>,
    pub quiet_suppressed_until: i64,
}

#[derive(Clone, Debug)]
pub struct Notices {
    asks: Sender<Ask>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Said {
    pub icon: &'static str,
    pub text: String,
    pub share: f32,
}

#[derive(Clone, Debug)]
enum Ask {
    Say(Said),
    Warn(String),
    Look(bool),
    Clear(Vec<u32>),
    Choose(u32, String),
    Reply(u32, String),
    SuppressQuietUntil(i64),
    Changed,
    Restarted,
    Lost,
}

impl Notices {
    pub fn watched(told: impl Fn(Option<Missed>) -> bool + Send + 'static) -> Self {
        let (asks, asked) = channel();
        let notices = Self { asks: asks.clone() };

        thread::spawn(move || keep_up(&asks, &asked, &told));
        notices
    }

    pub fn look(&self, is_looking: bool) {
        let _ = self.asks.send(Ask::Look(is_looking));
    }

    pub fn clear(&self, ids: Vec<u32>) {
        let _ = self.asks.send(Ask::Clear(ids));
    }

    pub fn say(&self, said: Said) {
        let _ = self.asks.send(Ask::Say(said));
    }

    pub fn warn(&self, of: String) {
        let _ = self.asks.send(Ask::Warn(of));
    }

    pub fn choose(&self, id: u32, action: String) {
        let _ = self.asks.send(Ask::Choose(id, action));
    }

    pub fn reply(&self, id: u32, text: String) {
        let _ = self.asks.send(Ask::Reply(id, text));
    }

    pub fn suppress_quiet_until(&self, until: i64) {
        let _ = self.asks.send(Ask::SuppressQuietUntil(until));
    }
}

impl From<Sent> for Notice {
    fn from(
        (id, program, summary, body, came, is_urgent, actions, image, badge, marks, reply): Sent,
    ) -> Self {
        let drawn = |(width, height, bytes): (i32, i32, Vec<u8>)| {
            (!bytes.is_empty()).then_some(Image {
                width,
                height,
                bytes,
            })
        };

        Self {
            id,
            program,
            summary,
            body,
            came,
            is_urgent,
            actions,
            image: drawn(image),
            badge: drawn(badge),
            was_never_shown: marks & NEVER_SHOWN != 0,
            reply: (!reply.is_empty()).then_some(reply),
        }
    }
}

impl Missed {
    async fn read(connection: &Connection, is_looking: bool) -> zbus::Result<Self> {
        let centre = Proxy::new(connection, SERVICE, AT, CENTRE).await?;
        let quiet_suppressed_until: i64 = centre
            .call_with_flags::<_, _, i64>("QuietSuppressedUntil", UNASKED, &())
            .await
            .ok()
            .flatten()
            .unwrap_or_default();

        if !is_looking {
            let count: Option<u32> = centre.call_with_flags("Count", UNASKED, &()).await?;

            return Ok(Self {
                count: count.unwrap_or_default() as usize,
                notices: Vec::new(),
                quiet_suppressed_until,
            });
        }

        let sent: Option<Vec<Sent>> = centre.call_with_flags("Missed", UNASKED, &()).await?;
        let sent = sent.unwrap_or_default();

        Ok(Self {
            count: sent.len(),
            notices: sent.into_iter().map(Notice::from).collect(),
            quiet_suppressed_until,
        })
    }
}

fn keep_up(asks: &Sender<Ask>, waiting: &Receiver<Ask>, told: &impl Fn(Option<Missed>) -> bool) {
    let mut patience = Patience::default();
    let mut is_looking = false;

    loop {
        if let Ok(connection) = block_on(Connection::session()) {
            let (asks, heard_on) = (asks.clone(), connection.clone());

            thread::spawn(move || {
                let _ = block_on(listen(&heard_on, &asks));
                let _ = asks.send(Ask::Lost);
            });

            if !follow(&connection, waiting, told, &mut is_looking) {
                return;
            }
        }

        if !told(None) {
            return;
        }

        thread::sleep(patience.waits());
    }
}

fn follow(
    connection: &Connection,
    waiting: &Receiver<Ask>,
    told: &impl Fn(Option<Missed>) -> bool,
    is_looking: &mut bool,
) -> bool {
    let mut said_as = 0;
    let mut suppressed_until: Option<i64> = None;

    loop {
        if !told(block_on(Missed::read(connection, *is_looking)).ok()) {
            return false;
        }

        let Ok(first) = waiting.recv() else {
            return false;
        };

        for ask in once(first).chain(waiting.try_iter()) {
            match ask {
                Ask::Lost => return true,
                Ask::Changed => {}

                Ask::Say(said) => {
                    said_as = block_on(say(connection, said, said_as))
                        .ok()
                        .flatten()
                        .unwrap_or_default();
                }

                Ask::Warn(of) => {
                    let _ = block_on(warn(connection, &of));
                }

                Ask::Look(looks) => {
                    let said = if looks { "Gather" } else { "LookAway" };
                    let _ = block_on(tell(connection, said));

                    *is_looking = looks;
                }

                Ask::Restarted => {
                    if *is_looking {
                        let _ = block_on(tell(connection, "Gather"));
                    }

                    if let Some(until) = suppressed_until {
                        let _ = block_on(suppress_quiet_until(connection, until));
                    }
                }

                Ask::Reply(id, text) => {
                    let _ = block_on(reply(connection, id, &text));
                }

                Ask::Clear(ids) => {
                    let _ = block_on(clear(connection, ids));
                }

                Ask::Choose(id, action) => {
                    let _ = block_on(choose(connection, id, &action));
                }

                Ask::SuppressQuietUntil(until) => {
                    suppressed_until = Some(until);

                    let _ = block_on(suppress_quiet_until(connection, until));
                }
            }
        }
    }
}

async fn suppress_quiet_until(connection: &Connection, until: i64) -> zbus::Result<Option<()>> {
    Proxy::new(connection, SERVICE, AT, CENTRE)
        .await?
        .call_with_flags("SuppressQuietUntil", UNASKED, &(until,))
        .await
}

async fn tell(connection: &Connection, said: &str) -> zbus::Result<Option<()>> {
    Proxy::new(connection, SERVICE, AT, CENTRE)
        .await?
        .call_with_flags(said, UNASKED, &())
        .await
}

async fn reply(connection: &Connection, id: u32, text: &str) -> zbus::Result<Option<()>> {
    Proxy::new(connection, SERVICE, AT, CENTRE)
        .await?
        .call_with_flags("Reply", UNASKED, &(id, text))
        .await
}

async fn say(connection: &Connection, said: Said, before: u32) -> zbus::Result<Option<u32>> {
    const LASTS: i32 = 1500;

    let hints: HashMap<&str, Variant<'_>> = HashMap::from([
        ("value", ((said.share * 100.0).round() as i32).into()),
        ("transient", true.into()),
        ("x-canonical-private-synchronous", said.icon.into()),
    ]);
    let actions: [&str; 0] = [];

    let notice = (
        "VDE",
        before,
        said.icon,
        said.text.as_str(),
        "",
        actions.as_slice(),
        hints,
        LASTS,
    );

    Proxy::new(connection, SERVICE, AT, SERVICE)
        .await?
        .call_with_flags("Notify", UNASKED, &notice)
        .await
}

async fn warn(connection: &Connection, of: &str) -> zbus::Result<Option<u32>> {
    const AS_LONG_AS_ALL: i32 = -1;

    let hints: HashMap<&str, Variant<'_>> = HashMap::from([("transient", true.into())]);
    let actions: [&str; 0] = [];

    let notice = (
        "VDE",
        0_u32,
        "dialog-warning",
        words::did_not_work(),
        of,
        actions.as_slice(),
        hints,
        AS_LONG_AS_ALL,
    );

    Proxy::new(connection, SERVICE, AT, SERVICE)
        .await?
        .call_with_flags("Notify", UNASKED, &notice)
        .await
}

async fn clear(connection: &Connection, ids: Vec<u32>) -> zbus::Result<Option<()>> {
    Proxy::new(connection, SERVICE, AT, CENTRE)
        .await?
        .call_with_flags("Clear", UNASKED, &(ids,))
        .await
}

async fn choose(connection: &Connection, id: u32, action: &str) -> zbus::Result<Option<()>> {
    Proxy::new(connection, SERVICE, AT, CENTRE)
        .await?
        .call_with_flags("Choose", UNASKED, &(id, action))
        .await
}

async fn listen(connection: &Connection, asks: &Sender<Ask>) -> zbus::Result<()> {
    let changed = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender(SERVICE)
        .interface(CENTRE)
        .build()?;
    let restarted = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender("org.freedesktop.DBus")
        .member("NameOwnerChanged")
        .arg(0, SERVICE)
        .build()?;

    let ears = Ears::open(connection, [changed, restarted]).await?;

    if asks.send(Ask::Changed).is_err() {
        return Ok(());
    }

    ears.hear(|message| {
        let header = message.header();
        let is_of_the_bus = header
            .member()
            .is_some_and(|member| member.as_str() == "NameOwnerChanged");

        if is_of_the_bus {
            let _ = asks.send(Ask::Restarted);
        }

        asks.send(Ask::Changed).is_ok()
    })
    .await;

    Ok(())
}
