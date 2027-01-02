use std::{collections::BTreeMap, sync::Arc, thread, time::Duration};

use vde_status::Ongoing;
use vde_toolkit::{Post, wayland::Bell};
use zbus::{Connection, OwnedObjectPath, OwnedVariant, Proxy, block_on, proxy::MethodFlags};

use crate::{app::Message, error::Error, words};

const LOGIN: &str = "org.freedesktop.login1";
const LOGIN_AT: &str = "/org/freedesktop/login1";
const MANAGER: &str = "org.freedesktop.login1.Manager";
const SESSION: &str = "org.freedesktop.login1.Session";
pub const FIRST_PERSON: u32 = 1000;
const LAST_PERSON: u32 = 60_000;

pub type People = Arc<[SignedIn]>;
type Session = (String, u32, String, String, OwnedObjectPath);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignedIn {
    pub person: u32,
    pub name: String,
    pub is_locked: bool,
}

pub const fn is_a_person(number: u32) -> bool {
    FIRST_PERSON <= number && number <= LAST_PERSON
}

pub fn are_asked_for(post: Post<Message>) {
    if cfg!(test) {
        return;
    }

    thread::spawn(move || {
        if let Ok(people) = block_on(signed_in()) {
            post.send(Message::SignedIn(people.into()));
        }
    });
}

async fn signed_in() -> zbus::Result<Vec<SignedIn>> {
    let bus = Connection::system().await?;
    let manager = Proxy::new(&bus, LOGIN, LOGIN_AT, MANAGER).await?;
    let sessions: Vec<Session> = manager.call("ListSessions", &()).await?;
    let mut people: BTreeMap<u32, SignedIn> = BTreeMap::new();

    for (_, person, name, _, path) in sessions {
        let session = Proxy::new(&bus, LOGIN, path, SESSION).await?;
        let class: String = told(&session, "Class").await.unwrap_or_default();

        if !is_a_person(person) || class != "user" {
            continue;
        }

        let is_locked = told(&session, "LockedHint").await.unwrap_or_default();

        people
            .entry(person)
            .and_modify(|known| known.is_locked &= is_locked)
            .or_insert(SignedIn {
                person,
                name,
                is_locked,
            });
    }

    Ok(people.into_values().collect())
}

async fn told<T: TryFrom<OwnedVariant>>(session: &Proxy<'_>, name: &str) -> Option<T> {
    session
        .get_property::<OwnedVariant>(name)
        .await
        .ok()
        .and_then(|value| T::try_from(value).ok())
}

pub fn logs_out(person: u32, own: u32, post: Post<Message>) {
    if cfg!(test) {
        post.send(Message::Failed(words::not_logged_out().to_owned()));
        return;
    }

    thread::spawn(move || {
        let done = if person == own {
            leaves()
        } else {
            block_on(ends_the_sessions_of(person)).map_err(Error::from)
        };

        if let Err(error) = done {
            eprintln!("vde-tasks: user {person} was not logged out: {error}");
            post.send(Message::Failed(words::not_logged_out().to_owned()));
        }

        are_asked_for(post);
    });
}

fn leaves() -> Result<(), Error> {
    const PATIENCE: Duration = Duration::from_secs(10);

    if let Some(ongoing) = Ongoing::stop_all_and_wait(PATIENCE).into_iter().next() {
        return Err(Error::DoesNotStop { what: ongoing.what });
    }

    Bell::found()?.leave();
    Ok(())
}

async fn ends_the_sessions_of(person: u32) -> zbus::Result<()> {
    let bus = Connection::system().await?;
    let manager = Proxy::new(&bus, LOGIN, LOGIN_AT, MANAGER).await?;

    manager
        .call_with_flags::<_, _, ()>(
            "TerminateUser",
            MethodFlags::ALLOW_INTERACTIVE_AUTH,
            &(person,),
        )
        .await
        .map(drop)
}

#[cfg(test)]
mod tests {
    use super::is_a_person;

    #[test]
    fn what_belongs_to_the_system_is_nobody() {
        for (number, is_one) in [(0, false), (999, false), (1000, true), (65_534, false)] {
            assert_eq!(is_a_person(number), is_one, "{number}");
        }
    }
}
