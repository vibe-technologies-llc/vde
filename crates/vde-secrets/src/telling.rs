use std::{collections::HashMap, future::poll_fn, pin::Pin, sync::Arc};

use futures_core::Stream;
use parking_lot::Mutex;
use vde_programs::own_icons::KEYRING;
use vde_vault::{Heed, UNKNOWN_PROGRAM};
use zbus::{
    Connection, MatchRule, MessageStream, Proxy, Variant, fdo::DBusProxy, message::Type,
    proxy::MethodFlags,
};

use crate::{askers::program_behind, safe::Safe, words};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    title: &'static str,
    about: String,
}

pub fn of_the_file(heed: Heed) -> Notice {
    let (title, about) = match heed {
        Heed::AnotherFileWasPutThere => (
            words::another_file_was_put_there(),
            words::what_was_saved_since_may_be_missing(),
        ),

        Heed::FileOfTheDayBeforeWasUsed => (
            words::file_of_the_day_before_was_used(),
            words::file_was_damaged_or_missing(),
        ),
    };

    Notice {
        title,
        about: about.to_owned(),
    }
}

pub fn in_the_background(bus: &Connection, notice: Notice) {
    let bus = bus.clone();

    smol::spawn(async move {
        if let Err(error) = is_shown(&bus, &notice).await {
            eprintln!(
                "vde-secrets: the person is not told “{}”: {error}",
                notice.title
            );
        }
    })
    .detach();
}

pub fn of_who_answers_for(name: &'static str, bus: &Connection, safe: Arc<Mutex<Safe>>) {
    let bus = bus.clone();

    smol::spawn(async move {
        if let Err(error) = until_it_is_ours(name, &bus, &safe).await {
            eprintln!("vde-secrets: who answers for {name} is not known: {error}");
        }
    })
    .detach();
}

async fn until_it_is_ours(name: &str, bus: &Connection, safe: &Mutex<Safe>) -> zbus::Result<()> {
    let mut changes = owners_of(name, bus).await?;
    let mut owner = DBusProxy::new(bus)
        .await?
        .get_name_owner(name.try_into()?)
        .await?
        .to_string();

    loop {
        if bus.unique_name().is_some_and(|ours| ours.as_str() == owner) {
            safe.lock().is_answered_by_another(None);
            return Ok(());
        }

        if !owner.is_empty() {
            let program = program_behind(&owner, bus)
                .await
                .unwrap_or_else(|| UNKNOWN_PROGRAM.to_owned());
            let called = smol::unblock(move || {
                let entries = vde_programs::all();

                vde_programs::kept_by(&entries, &program).1
            })
            .await;

            safe.lock().is_answered_by_another(Some(
                called.unwrap_or_else(|| words::unknown_app().to_owned()),
            ));
        }

        let Some(next) = next_owner(&mut changes).await? else {
            return Ok(());
        };

        owner = next;
    }
}

async fn is_shown(bus: &Connection, notice: &Notice) -> zbus::Result<()> {
    const NOTIFICATIONS: &str = "org.freedesktop.Notifications";
    const NOTIFICATIONS_AT: &str = "/org/freedesktop/Notifications";
    const CRITICAL: u8 = 2;
    const STAYS: i32 = 0;
    const REPLACES_NONE: u32 = 0;

    is_there(NOTIFICATIONS, bus).await?;

    let actions: [&str; 0] = [];
    let hints = HashMap::from([("urgency", Variant::from(CRITICAL))]);

    let told = (
        "VDE",
        REPLACES_NONE,
        KEYRING,
        notice.title,
        notice.about.as_str(),
        actions.as_slice(),
        hints,
        STAYS,
    );
    let _: Option<u32> = Proxy::new(bus, NOTIFICATIONS, NOTIFICATIONS_AT, NOTIFICATIONS)
        .await?
        .call_with_flags("Notify", MethodFlags::NO_AUTO_START, &told)
        .await?;

    Ok(())
}

async fn is_there(name: &str, bus: &Connection) -> zbus::Result<()> {
    let mut changes = owners_of(name, bus).await?;
    let mut is_there = DBusProxy::new(bus)
        .await?
        .name_has_owner(name.try_into()?)
        .await?;

    while !is_there {
        let Some(owner) = next_owner(&mut changes).await? else {
            break;
        };

        is_there = !owner.is_empty();
    }

    Ok(())
}

async fn owners_of(name: &str, bus: &Connection) -> zbus::Result<MessageStream> {
    let changes = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender("org.freedesktop.DBus")
        .member("NameOwnerChanged")
        .arg(0, name)
        .build()?;

    MessageStream::for_match_rule(changes, bus, None).await
}

async fn next_owner(changes: &mut MessageStream) -> zbus::Result<Option<String>> {
    let Some(change) = poll_fn(|context| Pin::new(&mut *changes).poll_next(context)).await else {
        return Ok(None);
    };
    let change = change?;
    let (_, _, owner): (String, String, String) = change.body().deserialize()?;

    Ok(Some(owner))
}
