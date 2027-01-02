use std::{
    collections::HashMap,
    net::{SocketAddr, ToSocketAddrs},
    sync::mpsc::channel,
    thread,
    time::Duration,
};

use zbus::{Connection, OwnedObjectPath, OwnedVariant, Variant};

use crate::{
    around::Settings,
    blocking::{BEFORE_ALL_OTHERS, MARK},
    kept_tunnel::{
        ENDPOINT, EVERY_NAME, PEERS, PUBLIC_KEY, WIREGUARD, put_the_keys, settings_at, written_over,
    },
    profile::put,
    said::{Said, taken},
};

const IS_HELD: &str = "vde.held";
const YES: &str = "yes";
const NAMED: &str = "vde.endpoint.";
const USER: &str = "user";
const DATA: &str = "data";
const FWMARK: &str = "fwmark";
const DNS_PRIORITY: &str = "dns-priority";
const DNS_SEARCH: &str = "dns-search";

pub(crate) type Pins = HashMap<String, String>;

pub(crate) struct Unknown {
    pub(crate) name: String,
}

pub(crate) fn names(settings: &Settings) -> Pins {
    data(settings)
        .into_iter()
        .filter_map(|(key, name)| Some((key.strip_prefix(NAMED)?.to_owned(), name)))
        .collect()
}

pub(crate) fn released(settings: &mut Settings) -> zbus::Result<Pins> {
    let names = names(settings);
    let mut pinned = Pins::new();
    let mut data = data(settings);

    if data.remove(IS_HELD).is_none() {
        return Ok(pinned);
    }

    data.retain(|key, _| !key.starts_with(NAMED));
    change_the_endpoints(settings, |key, endpoint| {
        let name = names.get(key)?;

        pinned.insert(name.clone(), endpoint.to_owned());
        Some(name.clone())
    })?;

    if let Some(tunnel) = settings.get_mut(WIREGUARD)
        && taken::<u32>(tunnel, FWMARK) == Some(MARK)
    {
        tunnel.remove(FWMARK);
    }

    for family in ["ipv4", "ipv6"] {
        let Some(family) = settings.get_mut(family) else {
            continue;
        };
        let mut search: Vec<String> = taken(family, DNS_SEARCH).unwrap_or_default();

        family.remove(DNS_PRIORITY);

        if search.len() > 1 {
            search.retain(|name| name != EVERY_NAME);
            put(family, DNS_SEARCH, search)?;
        }
    }

    put_the_data(settings, data)?;
    Ok(pinned)
}

pub(crate) fn held(
    settings: &mut Settings,
    before: &Pins,
    look_up: impl Fn(&str) -> Option<String>,
) -> zbus::Result<Result<(), Unknown>> {
    let mut data = data(settings);
    let mut unknown = None;

    change_the_endpoints(settings, |key, endpoint| {
        if endpoint.parse::<SocketAddr>().is_ok() {
            return None;
        }

        let Some(address) = look_up(endpoint).or_else(|| before.get(endpoint).cloned()) else {
            unknown.get_or_insert_with(|| endpoint.to_owned());
            return None;
        };

        data.insert(format!("{NAMED}{key}"), endpoint.to_owned());
        Some(address)
    })?;

    if let Some(name) = unknown {
        return Ok(Err(Unknown { name }));
    }

    data.insert(IS_HELD.to_owned(), YES.to_owned());
    put_the_data(settings, data)?;

    let tunnel = settings.entry(WIREGUARD.to_owned()).or_default();

    if taken::<u32>(tunnel, FWMARK).unwrap_or(0) == 0 {
        put(tunnel, FWMARK, MARK)?;
    }

    for (name, is_v4) in [("ipv4", true), ("ipv6", false)] {
        let Some(family) = settings.get_mut(name) else {
            continue;
        };

        put(family, DNS_PRIORITY, BEFORE_ALL_OTHERS)?;

        if crate::profile::servers_of(family, is_v4).is_empty() {
            continue;
        }

        let mut search: Vec<String> = taken(family, DNS_SEARCH).unwrap_or_default();

        if !search.iter().any(|name| name == EVERY_NAME) {
            search.push(EVERY_NAME.to_owned());
            put(family, DNS_SEARCH, search)?;
        }
    }

    Ok(Ok(()))
}

pub(crate) async fn renewed(connection: &Connection, kept: &OwnedObjectPath) {
    let Ok(mut settings) = settings_at(connection, kept).await else {
        return;
    };
    let before = endpoints(&settings);
    let Ok(pinned) = released(&mut settings) else {
        return;
    };

    let is_found = matches!(held(&mut settings, &pinned, looked_up), Ok(Ok(())));

    if is_found
        && endpoints(&settings) != before
        && put_the_keys(connection, kept, &mut settings).await.is_ok()
        && let Err(why) = written_over(connection, kept, &settings).await
    {
        eprintln!("vde-status: the new address of a server is not kept: {why}");
    }
}

pub(crate) fn looked_up(endpoint: &str) -> Option<String> {
    const PATIENCE: Duration = Duration::from_secs(4);

    let (tells, told) = channel();
    let asked = endpoint.to_owned();

    thread::spawn(move || {
        let first = asked
            .to_socket_addrs()
            .ok()
            .and_then(|mut addresses| addresses.next());

        let _ = tells.send(first);
    });

    told.recv_timeout(PATIENCE)
        .ok()
        .flatten()
        .map(|address| address.to_string())
}

fn endpoints(settings: &Settings) -> Vec<Option<String>> {
    peers(settings)
        .iter()
        .map(|peer| taken(peer, ENDPOINT))
        .collect()
}

fn peers(settings: &Settings) -> Vec<Said> {
    settings
        .get(WIREGUARD)
        .and_then(|tunnel| taken(tunnel, PEERS))
        .unwrap_or_default()
}

fn change_the_endpoints(
    settings: &mut Settings,
    mut another: impl FnMut(&str, &str) -> Option<String>,
) -> zbus::Result<()> {
    let mut peers = peers(settings);
    let mut is_changed = false;

    for peer in &mut peers {
        let key: String = taken(peer, PUBLIC_KEY).unwrap_or_default();
        let endpoint = taken::<String>(peer, ENDPOINT).and_then(|now| another(&key, &now));

        if let Some(endpoint) = endpoint {
            put(peer, ENDPOINT, endpoint)?;
            is_changed = true;
        }
    }

    if is_changed {
        let tunnel = settings.entry(WIREGUARD.to_owned()).or_default();

        put(tunnel, PEERS, written_as_they_are_sent(peers))?;
    }

    Ok(())
}

pub(crate) fn written_as_they_are_sent(peers: Vec<Said>) -> Vec<HashMap<String, Variant<'static>>> {
    peers
        .into_iter()
        .map(|peer| {
            peer.into_iter()
                .map(|(key, value): (String, OwnedVariant)| (key, Variant::from(value)))
                .collect()
        })
        .collect()
}

fn data(settings: &Settings) -> HashMap<String, String> {
    settings
        .get(USER)
        .and_then(|user| taken(user, DATA))
        .unwrap_or_default()
}

fn put_the_data(settings: &mut Settings, data: HashMap<String, String>) -> zbus::Result<()> {
    if data.is_empty() {
        settings.remove(USER);
        return Ok(());
    }

    put(settings.entry(USER.to_owned()).or_default(), DATA, data)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use zbus::{OwnedVariant, Variant};

    use super::{Pins, endpoints, held, names, released};
    use crate::{
        around::Settings,
        said::taken,
        wireguard::{Key, Peer, WireGuard},
    };

    const KEY: &str = "3p7bfXt9wbTTW2HC7OQ1Nz+DQ8hbeGdNrfx+FG+IK08=";

    fn tunnel() -> Settings {
        let made = WireGuard {
            peers: vec![Peer {
                public_key: Key::read(KEY).unwrap(),
                endpoint: Some("vpn.example.com:51820".to_owned()),
                ..Peer::default()
            }],
            addresses: crate::address::Address::read("10.8.0.2/32")
                .into_iter()
                .collect(),
            dns: vec!["10.8.0.1".parse().unwrap()],
            search: crate::address::Domain::read("corp.example")
                .into_iter()
                .collect(),
            ..WireGuard::default()
        };

        made.settings("office")
            .into_iter()
            .map(|(name, group)| {
                let group = group
                    .into_iter()
                    .map(|(key, value): (&str, Variant<'_>)| {
                        (key.to_owned(), OwnedVariant::try_from(value).unwrap())
                    })
                    .collect::<HashMap<_, _>>();

                (name.to_owned(), group)
            })
            .collect()
    }

    fn endpoint(settings: &Settings) -> String {
        endpoints(settings)[0].clone().unwrap()
    }

    #[test]
    fn a_server_by_name_is_kept_by_its_address_and_gets_its_name_back() {
        let mut settings = tunnel();

        let known = held(&mut settings, &Pins::new(), |name| {
            (name == "vpn.example.com:51820").then(|| "203.0.113.5:51820".to_owned())
        });

        assert!(matches!(known, Ok(Ok(()))));
        assert_eq!(endpoint(&settings), "203.0.113.5:51820");
        assert_eq!(names(&settings)[KEY], "vpn.example.com:51820");
        assert_eq!(taken::<u32>(&settings["wireguard"], "fwmark"), Some(0x5644));
        assert_eq!(taken::<i32>(&settings["ipv4"], "dns-priority"), Some(-200));
        assert_eq!(
            taken::<Vec<String>>(&settings["ipv4"], "dns-search").unwrap(),
            ["corp.example", "~"]
        );

        let pinned = released(&mut settings).unwrap();

        assert_eq!(pinned["vpn.example.com:51820"], "203.0.113.5:51820");
        assert_eq!(endpoint(&settings), "vpn.example.com:51820");
        assert!(!settings.contains_key("user"));
        assert!(!settings["wireguard"].contains_key("fwmark"));
        assert!(!settings["ipv4"].contains_key("dns-priority"));
    }

    #[test]
    fn a_name_nobody_knows_keeps_the_address_it_had_or_is_said() {
        let mut settings = tunnel();
        let nobody = |_: &str| None;

        assert!(matches!(
            held(&mut settings, &Pins::new(), nobody),
            Ok(Err(unknown)) if unknown.name == "vpn.example.com:51820"
        ));
        assert_eq!(endpoint(&settings), "vpn.example.com:51820");

        let before = Pins::from([(
            "vpn.example.com:51820".to_owned(),
            "203.0.113.5:51820".to_owned(),
        )]);

        assert!(matches!(held(&mut settings, &before, nobody), Ok(Ok(()))));
        assert_eq!(endpoint(&settings), "203.0.113.5:51820");
    }
}
