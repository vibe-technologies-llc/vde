use std::{future::poll_fn, pin::Pin, task::Poll};

use futures_core::Stream;
use zbus::{
    Connection, MatchRule, Message, MessageStream,
    fdo::DBusProxy,
    message::{Header, Type},
};

pub struct Ears(Vec<MessageStream>);

impl Ears {
    pub async fn open(
        connection: &Connection,
        rules: impl IntoIterator<Item = MatchRule<'_>>,
    ) -> zbus::Result<Self> {
        let mut streams = Vec::new();

        for rule in rules {
            streams.push(MessageStream::for_match_rule(rule, connection, None).await?);
        }

        Ok(Self(streams))
    }

    pub async fn hear(mut self, says: impl Fn(&Message) -> bool) {
        loop {
            let heard = poll_fn(|context| {
                self.0
                    .iter_mut()
                    .find_map(|stream| match Pin::new(stream).poll_next(context) {
                        Poll::Ready(heard) => Some(Poll::Ready(heard)),
                        Poll::Pending => None,
                    })
                    .unwrap_or(Poll::Pending)
            })
            .await;

            match heard {
                None => return,
                Some(Ok(message)) if !says(&message) => return,
                Some(_) => {}
            }
        }
    }
}

pub async fn is_owner(header: &Header<'_>, bus: &Connection, name: &str) -> bool {
    let owner = async {
        DBusProxy::new(bus)
            .await
            .ok()?
            .get_name_owner(name.try_into().ok()?)
            .await
            .ok()
    };

    owner
        .await
        .is_some_and(|owner| header.sender().is_some_and(|sender| owner == *sender))
}

pub async fn names_that_leave(connection: &Connection, left: impl Fn(&str)) -> zbus::Result<()> {
    let gone = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender("org.freedesktop.DBus")
        .member("NameOwnerChanged")
        .arg(2, "")
        .build()?;

    Ears::open(connection, [gone])
        .await?
        .hear(|message| {
            if let Ok((name, _, _)) = message.body().deserialize::<(String, String, String)>() {
                left(&name);
            }

            true
        })
        .await;

    Ok(())
}

pub async fn heard(
    connection: &Connection,
    service: &str,
    rule: MatchRule<'_>,
    says: impl Fn() -> bool,
) -> zbus::Result<()> {
    let started = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender("org.freedesktop.DBus")
        .member("NameOwnerChanged")
        .arg(0, service)
        .build()?;
    let mut heard = MessageStream::for_match_rule(rule, connection, None).await?;
    let mut owned = MessageStream::for_match_rule(started, connection, None).await?;

    if !says() {
        return Ok(());
    }

    loop {
        let is_over = poll_fn(|context| {
            let heard = Pin::new(&mut heard).poll_next(context);

            if heard.is_ready() {
                heard
            } else {
                Pin::new(&mut owned).poll_next(context)
            }
        })
        .await
        .is_none();

        if is_over || !says() {
            return Ok(());
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{os::unix::net::UnixStream, sync::mpsc::channel, thread, time::Duration};

    use zbus::{Connection, Guid, Message, block_on, connection::Builder};

    use super::names_that_leave;

    fn connected() -> (Connection, Connection) {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let server = thread::spawn(move || {
            let builder = Builder::unix_stream(theirs).server(Guid::generate()).p2p();

            block_on(builder.build()).unwrap()
        });
        let client = block_on(Builder::unix_stream(ours).p2p().build()).unwrap();

        (client, server.join().unwrap())
    }

    fn owner_changed(name: &str, old: &str, new: &str) -> Message {
        Message::signal(
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "NameOwnerChanged",
        )
        .sender("org.freedesktop.DBus")
        .build(&(name, old, new))
        .unwrap()
    }

    #[test]
    fn only_a_name_that_has_nobody_left_is_told_as_gone() {
        let (client, server) = connected();
        let (tells, told) = channel();

        thread::spawn(move || {
            block_on(names_that_leave(&client, |name| {
                let _ = tells.send(name.to_owned());
            }))
        });

        let patience = Duration::from_secs(5);
        let said = || {
            for (name, old, new) in [(":1.4", "", ":1.4"), (":1.7", ":1.7", "")] {
                block_on(server.send(&owner_changed(name, old, new))).unwrap();
            }
        };

        let gone = (0..500)
            .find_map(|_| {
                said();
                told.recv_timeout(patience / 500).ok()
            })
            .unwrap();

        assert_eq!(gone, ":1.7");
    }
}
