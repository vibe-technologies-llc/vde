use std::{collections::HashMap, future::poll_fn, pin::Pin};

use futures_core::Stream;
use zbus::{Connection, MatchRule, Message, MessageStream, Variant, fdo::DBusProxy, message::Type};

use crate::{askers, words};

const DBUS: &str = "org.freedesktop.DBus";
const NOTIFICATIONS: &str = "org.freedesktop.Notifications";
const NOTIFICATIONS_AT: &str = "/org/freedesktop/Notifications";

pub fn of_another(bus: Connection, service: &'static str) {
    smol::spawn(async move {
        if let Err(error) = tells_of_another(&bus, service).await {
            eprintln!("vde-secrets: nobody was told of another keyring: {error}");
        }
    })
    .detach();
}

async fn tells_of_another(bus: &Connection, service: &str) -> zbus::Result<()> {
    let acquired = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender(DBUS)
        .member("NameAcquired")
        .arg(0, service)
        .build()?;
    let mut acquired = MessageStream::for_match_rule(acquired, bus, None).await?;
    let Some(owner) = other_owner(bus, service).await else {
        return Ok(());
    };
    let name = name_of_owner(&owner, bus).await;

    let is_ready = smol::future::race(
        async {
            until_notifications(bus).await?;
            Ok::<bool, zbus::Error>(true)
        },
        async {
            next_message(&mut acquired).await;
            Ok(false)
        },
    )
    .await?;

    if !is_ready || other_owner(bus, service).await.is_none() {
        return Ok(());
    }

    let id = shows(bus, name.as_deref()).await?;

    if id != 0 && next_message(&mut acquired).await.is_some() {
        let _ = bus
            .call_method(
                Some(NOTIFICATIONS),
                NOTIFICATIONS_AT,
                Some(NOTIFICATIONS),
                "CloseNotification",
                &(id,),
            )
            .await;
    }

    Ok(())
}

async fn other_owner(bus: &Connection, service: &str) -> Option<String> {
    let owner = DBusProxy::new(bus)
        .await
        .ok()?
        .get_name_owner(service.try_into().ok()?)
        .await
        .ok()?;
    let ours = bus.unique_name().map(|name| name.as_str());

    (ours != Some(owner.as_str())).then(|| owner.to_string())
}

async fn name_of_owner(owner: &str, bus: &Connection) -> Option<String> {
    let program = askers::program_behind(owner, bus).await?;

    smol::unblock(move || {
        let entries = vde_programs::all();

        vde_programs::kept_by(&entries, &program).1
    })
    .await
}

async fn until_notifications(bus: &Connection) -> zbus::Result<()> {
    let comes = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender(DBUS)
        .member("NameOwnerChanged")
        .arg(0, NOTIFICATIONS)
        .build()?;
    let mut heard = MessageStream::for_match_rule(comes, bus, None).await?;
    let is_there = DBusProxy::new(bus)
        .await?
        .name_has_owner(NOTIFICATIONS.try_into()?)
        .await?;

    if !is_there {
        while let Some(message) = next_message(&mut heard).await {
            let Ok((_, _, owner)) = message?.body().deserialize::<(String, String, String)>()
            else {
                continue;
            };

            if !owner.is_empty() {
                break;
            }
        }
    }

    Ok(())
}

async fn shows(bus: &Connection, name: Option<&str>) -> zbus::Result<u32> {
    const AS_USUAL: i32 = -1;

    let body = body_for(name);
    let hints = HashMap::from([("desktop-entry", Variant::from("vde-keyring"))]);

    bus.call_method(
        Some(NOTIFICATIONS),
        NOTIFICATIONS_AT,
        Some(NOTIFICATIONS),
        "Notify",
        &(
            words::keyring(),
            0_u32,
            "vde-keyring",
            words::another_keyring_is_running(),
            body.as_str(),
            Vec::<&str>::new(),
            hints,
            AS_USUAL,
        ),
    )
    .await?
    .body()
    .deserialize()
}

fn body_for(name: Option<&str>) -> String {
    name.map_or_else(
        || words::another_keeps_passwords().to_owned(),
        words::named_keeps_passwords,
    )
}

async fn next_message(stream: &mut MessageStream) -> Option<zbus::Result<Message>> {
    poll_fn(|context| Pin::new(&mut *stream).poll_next(context)).await
}

#[cfg(test)]
mod tests {
    use super::body_for;

    #[test]
    fn the_notice_names_the_other_keyring_or_says_so_without_a_name() {
        let named = body_for(Some("GNOME Keyring"));
        let unnamed = body_for(None);

        assert!(named.contains("GNOME Keyring"), "{named}");
        assert!(named.contains("VDE's keyring"), "{named}");
        assert!(!unnamed.contains("GNOME Keyring"), "{unnamed}");
        assert!(unnamed.contains("VDE's keyring"), "{unnamed}");
    }
}
