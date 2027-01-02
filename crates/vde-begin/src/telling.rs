use std::{collections::HashMap, sync::mpsc::channel, thread, time::Duration};

use zbus::{Connection, Variant, block_on};

use crate::words;

pub fn tells(name: &str, icon: &str, why: &str) -> zbus::Result<()> {
    const PATIENCE: Duration = Duration::from_secs(10);

    let title = words::could_not_start(name);
    let [name, icon, why] = [name, icon, why].map(str::to_owned);
    let (says, told) = channel();

    thread::spawn(move || says.send(block_on(posted(&name, &icon, &title, &why))));
    told.recv_timeout(PATIENCE).unwrap_or(Ok(()))
}

async fn posted(name: &str, icon: &str, title: &str, why: &str) -> zbus::Result<()> {
    const NOTIFICATIONS: &str = "org.freedesktop.Notifications";
    const NOTIFICATIONS_AT: &str = "/org/freedesktop/Notifications";
    const OF_ANY_PROGRAM: &str = "application-x-executable";
    const REPLACES_NONE: u32 = 0;
    const AS_USUAL: i32 = -1;

    let icon = if icon.is_empty() {
        OF_ANY_PROGRAM
    } else {
        icon
    };
    let actions: [&str; 0] = [];
    let hints: HashMap<&str, Variant<'_>> = HashMap::new();

    let notice = (
        name,
        REPLACES_NONE,
        icon,
        title,
        why,
        actions.as_slice(),
        hints,
        AS_USUAL,
    );

    Connection::session()
        .await?
        .call_method(
            Some(NOTIFICATIONS),
            NOTIFICATIONS_AT,
            Some(NOTIFICATIONS),
            "Notify",
            &notice,
        )
        .await?;
    Ok(())
}
