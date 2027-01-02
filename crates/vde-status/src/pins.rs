use std::{
    collections::HashMap,
    net::{IpAddr, SocketAddr, ToSocketAddrs},
    sync::mpsc::channel,
    thread,
    time::Duration,
};

use vde_config::TunnelAppsMode;
use zbus::{Connection, OwnedObjectPath, OwnedVariant, Variant};

use crate::{
    address::Address,
    around::Settings,
    blocking::{APPS_MODE, BEFORE_ALL_OTHERS, Family, MARK, tunnel_routing_rules},
    kept_tunnel::{
        ENDPOINT, EVERY_NAME, PEERS, PUBLIC_KEY, WIREGUARD, put_the_keys, settings_at, written_over,
    },
    profile::{put, put_the_servers, servers_of},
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
const ROUTING_RULES: &str = "routing-rules";
const ROUTE_TABLE: &str = "route-table";
const AUTO_ROUTE_4: &str = "ip4-auto-default-route";
const AUTO_ROUTE_6: &str = "ip6-auto-default-route";

const APPS_FWMARK: &str = "vde.apps-fwmark";
const ONLY_DNS_4: &str = "vde.only-dns4";
const ONLY_DNS_6: &str = "vde.only-dns6";
const ONLY_SEARCH_4: &str = "vde.only-search4";
const ONLY_SEARCH_6: &str = "vde.only-search6";
const ONLY_AUTO_4: &str = "vde.only-auto-route4";
const ONLY_AUTO_6: &str = "vde.only-auto-route6";
const ONLY_TABLE_4: &str = "vde.only-table4";
const ONLY_TABLE_6: &str = "vde.only-table6";
const APPS_RULES_4: &str = "vde.apps-rules4";
const APPS_RULES_6: &str = "vde.apps-rules6";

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

pub(crate) fn apps_mode_of(settings: &Settings) -> TunnelAppsMode {
    match data(settings).get(APPS_MODE).map(String::as_str) {
        Some("except") => TunnelAppsMode::Except,
        Some("only") => TunnelAppsMode::Only,
        _ => TunnelAppsMode::All,
    }
}

pub(crate) fn is_apps_only(settings: &Settings) -> bool {
    apps_mode_of(settings) == TunnelAppsMode::Only
}

pub(crate) fn stashed_dns(settings: &Settings) -> Vec<IpAddr> {
    let data = data(settings);

    [ONLY_DNS_4, ONLY_DNS_6]
        .into_iter()
        .filter_map(|key| data.get(key))
        .flat_map(|raw| raw.split(','))
        .filter_map(|entry| entry.trim().parse().ok())
        .collect()
}

pub(crate) fn stashed_search(settings: &Settings) -> Vec<String> {
    let data = data(settings);
    let mut out = Vec::new();

    for key in [ONLY_SEARCH_4, ONLY_SEARCH_6] {
        let Some(raw) = data.get(key) else {
            continue;
        };

        for item in raw.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            if item != EVERY_NAME && !out.iter().any(|existing| existing == item) {
                out.push(item.to_owned());
            }
        }
    }

    out
}

pub(crate) fn released(settings: &mut Settings) -> zbus::Result<Pins> {
    let names = names(settings);
    let mut pinned = Pins::new();
    let mut data = data(settings);

    let was_held = data.remove(IS_HELD).is_some();
    let had_apps = data.remove(APPS_MODE).is_some();

    if !was_held && !had_apps {
        return Ok(pinned);
    }

    if was_held {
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
    }

    if had_apps {
        if data.remove(APPS_FWMARK).is_some()
            && let Some(tunnel) = settings.get_mut(WIREGUARD)
            && taken::<u32>(tunnel, FWMARK) == Some(MARK)
        {
            tunnel.remove(FWMARK);
        }

        if let Some(tunnel) = settings.get_mut(WIREGUARD) {
            if data.remove(ONLY_AUTO_4).is_some() {
                tunnel.remove(AUTO_ROUTE_4);
            }

            if data.remove(ONLY_AUTO_6).is_some() {
                tunnel.remove(AUTO_ROUTE_6);
            }
        }

        for (family_name, is_v4, dns_key, search_key, table_key, rules_key) in [
            (
                "ipv4",
                true,
                ONLY_DNS_4,
                ONLY_SEARCH_4,
                ONLY_TABLE_4,
                APPS_RULES_4,
            ),
            (
                "ipv6",
                false,
                ONLY_DNS_6,
                ONLY_SEARCH_6,
                ONLY_TABLE_6,
                APPS_RULES_6,
            ),
        ] {
            let stashed_servers = data.remove(dns_key);
            let stashed_search_raw = data.remove(search_key);
            let had_table = data.remove(table_key).is_some();
            let had_rules = data.remove(rules_key).is_some();

            let Some(family) = settings.get_mut(family_name) else {
                continue;
            };

            if had_table {
                family.remove(ROUTE_TABLE);
            }

            if had_rules {
                family.remove(ROUTING_RULES);
            }

            if let Some(raw) = stashed_servers {
                let servers: Vec<String> = raw
                    .split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .collect();

                put_the_servers(family, &servers, is_v4)?;
            }

            if let Some(raw) = stashed_search_raw {
                let search: Vec<String> = raw
                    .split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .collect();

                if !search.is_empty() {
                    put(family, DNS_SEARCH, search)?;
                }
            }
        }
    }

    put_the_data(settings, data)?;
    Ok(pinned)
}

pub(crate) fn held(
    settings: &mut Settings,
    before: &Pins,
    apps_mode: TunnelAppsMode,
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

    if apps_mode != TunnelAppsMode::Only {
        for (name, is_v4) in [("ipv4", true), ("ipv6", false)] {
            let Some(family) = settings.get_mut(name) else {
                continue;
            };

            put(family, DNS_PRIORITY, BEFORE_ALL_OTHERS)?;

            if servers_of(family, is_v4).is_empty() {
                continue;
            }

            let mut search: Vec<String> = taken(family, DNS_SEARCH).unwrap_or_default();

            if !search.iter().any(|name| name == EVERY_NAME) {
                search.push(EVERY_NAME.to_owned());
                put(family, DNS_SEARCH, search)?;
            }
        }
    }

    Ok(Ok(()))
}

pub(crate) fn apply_apps_mode(
    settings: &mut Settings,
    mode: TunnelAppsMode,
    blocks: bool,
    inside: &[Address],
    of_other_tunnels: &[Address],
) -> zbus::Result<()> {
    if mode == TunnelAppsMode::All {
        return Ok(());
    }

    let mut data = data(settings);

    data.insert(APPS_MODE.to_owned(), mode.as_str().to_owned());

    let tunnel = settings.entry(WIREGUARD.to_owned()).or_default();
    let wg_mark = match taken::<u32>(tunnel, FWMARK).filter(|mark| *mark > 0) {
        Some(mark) => mark,

        None => {
            if mode == TunnelAppsMode::Only {
                put(tunnel, FWMARK, MARK)?;
                data.insert(APPS_FWMARK.to_owned(), YES.to_owned());
            }

            MARK
        }
    };

    if mode == TunnelAppsMode::Only {
        if !tunnel.contains_key(AUTO_ROUTE_4) {
            put(tunnel, AUTO_ROUTE_4, 0_i32)?;
            data.insert(ONLY_AUTO_4.to_owned(), YES.to_owned());
        }

        if !tunnel.contains_key(AUTO_ROUTE_6) {
            put(tunnel, AUTO_ROUTE_6, 0_i32)?;
            data.insert(ONLY_AUTO_6.to_owned(), YES.to_owned());
        }
    }

    for (family_name, family_kind, is_v4, dns_key, search_key, table_key, rules_key) in [
        (
            "ipv4",
            Family::V4,
            true,
            ONLY_DNS_4,
            ONLY_SEARCH_4,
            ONLY_TABLE_4,
            APPS_RULES_4,
        ),
        (
            "ipv6",
            Family::V6,
            false,
            ONLY_DNS_6,
            ONLY_SEARCH_6,
            ONLY_TABLE_6,
            APPS_RULES_6,
        ),
    ] {
        let Some(family) = settings.get_mut(family_name) else {
            continue;
        };
        let is_disabled =
            taken::<String>(family, "method").is_some_and(|method| method == "disabled");

        if is_disabled {
            continue;
        }

        if mode == TunnelAppsMode::Only {
            if !family.contains_key(ROUTE_TABLE) {
                put(family, ROUTE_TABLE, wg_mark)?;
                data.insert(table_key.to_owned(), YES.to_owned());
            }

            let servers = servers_of(family, is_v4);

            if !servers.is_empty() {
                data.insert(dns_key.to_owned(), servers.join(","));
                family.remove("dns");
                family.remove("dns-data");
            }

            let search: Vec<String> = taken(family, DNS_SEARCH).unwrap_or_default();

            if !search.is_empty() {
                data.insert(search_key.to_owned(), search.join(","));
                family.remove(DNS_SEARCH);
            }
        }

        if !blocks {
            let rules = tunnel_routing_rules(family_kind, wg_mark, mode, inside, of_other_tunnels);

            if !rules.is_empty() {
                put(family, ROUTING_RULES, rules)?;
                data.insert(rules_key.to_owned(), YES.to_owned());
            }
        }
    }

    put_the_data(settings, data)
}

pub(crate) async fn renewed(connection: &Connection, kept: &OwnedObjectPath) {
    let Ok(mut settings) = settings_at(connection, kept).await else {
        return;
    };
    let before = endpoints(&settings);
    let mode = apps_mode_of(&settings);
    let Ok(pinned) = released(&mut settings) else {
        return;
    };

    let is_found = matches!(held(&mut settings, &pinned, mode, looked_up), Ok(Ok(())));

    if is_found && mode != TunnelAppsMode::All {
        let _ = apply_apps_mode(&mut settings, mode, true, &[], &[]);
    }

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

    use vde_config::TunnelAppsMode;
    use zbus::{OwnedVariant, Variant};

    use super::{
        Pins, apply_apps_mode, apps_mode_of, endpoints, held, names, released, stashed_dns,
        stashed_search,
    };
    use crate::{
        address::Address,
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
            addresses: Address::read("10.8.0.2/32").into_iter().collect(),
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

        let known = held(&mut settings, &Pins::new(), TunnelAppsMode::All, |name| {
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
            held(&mut settings, &Pins::new(), TunnelAppsMode::All, nobody),
            Ok(Err(unknown)) if unknown.name == "vpn.example.com:51820"
        ));
        assert_eq!(endpoint(&settings), "vpn.example.com:51820");

        let before = Pins::from([(
            "vpn.example.com:51820".to_owned(),
            "203.0.113.5:51820".to_owned(),
        )]);

        assert!(matches!(
            held(&mut settings, &before, TunnelAppsMode::All, nobody),
            Ok(Ok(()))
        ));
        assert_eq!(endpoint(&settings), "203.0.113.5:51820");
    }

    #[test]
    fn only_mode_stashes_dns_sets_route_table_and_restores_the_exact_profile_when_undone() {
        let before = tunnel();
        let mut settings = before.clone();
        let inside: Vec<Address> = Address::read("10.8.0.1/32").into_iter().collect();

        apply_apps_mode(&mut settings, TunnelAppsMode::Only, false, &inside, &[]).unwrap();

        assert_eq!(apps_mode_of(&settings), TunnelAppsMode::Only);
        assert_eq!(taken::<u32>(&settings["wireguard"], "fwmark"), Some(0x5644));
        assert_eq!(
            taken::<i32>(&settings["wireguard"], "ip4-auto-default-route"),
            Some(0)
        );
        assert_eq!(taken::<u32>(&settings["ipv4"], "route-table"), Some(0x5644));
        assert!(!settings["ipv4"].contains_key("dns"));
        assert!(!settings["ipv4"].contains_key("dns-search"));
        assert!(settings["ipv4"].contains_key("routing-rules"));
        assert_eq!(
            stashed_dns(&settings),
            vec!["10.8.0.1".parse::<std::net::IpAddr>().unwrap()]
        );
        assert_eq!(stashed_search(&settings), ["corp.example"]);

        released(&mut settings).unwrap();

        assert_eq!(apps_mode_of(&settings), TunnelAppsMode::All);
        assert!(!settings.contains_key("user"));
        assert!(!settings["wireguard"].contains_key("fwmark"));
        assert!(!settings["wireguard"].contains_key("ip4-auto-default-route"));
        assert!(!settings["ipv4"].contains_key("route-table"));
        assert!(!settings["ipv4"].contains_key("routing-rules"));
        assert_eq!(
            crate::profile::servers_of(&settings["ipv4"], true),
            ["10.8.0.1"]
        );
        assert_eq!(
            taken::<Vec<String>>(&settings["ipv4"], "dns-search").unwrap(),
            ["corp.example"]
        );
    }
}
