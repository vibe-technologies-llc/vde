use std::{
    collections::HashMap,
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
    thread,
};

use zbus::{Array, Connection, ObjectPath, OwnedObjectPath, OwnedVariant, Variant, block_on};

use crate::{
    address::{Address, Domain},
    around::{KEPT, NotJoined, Settings, awaited, not_joined},
    network::{MANAGER, MANAGER_AT},
    said::{Said, taken},
    served::{NotDone, answered, called},
};

const CONNECTION: &str = "connection";
const PROXY: &str = "proxy";
const IPV4: &str = "ipv4";
const IPV6: &str = "ipv6";
const ADDRESS_DATA: &str = "address-data";
const ADDRESSES: &str = "addresses";
const GATEWAY: &str = "gateway";
const DNS: &str = "dns";
const DNS_DATA: &str = "dns-data";
const DNS_SEARCH: &str = "dns-search";
const IGNORES_DNS: &str = "ignore-auto-dns";

pub(crate) type Addresses = Vec<HashMap<String, OwnedVariant>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Medium {
    Wireless,
    Wired,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    pub name: String,
    pub medium: Medium,
    pub is_active: bool,
    pub uuid: String,
    pub can_be_trusted: bool,
    pub(crate) kept: OwnedObjectPath,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Metered {
    #[default]
    AsTheNetworkSays,
    Yes,
    No,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Proxy {
    #[default]
    None,
    Pac(String),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Method {
    #[default]
    Automatic,
    Fixed,
    Off,
    Other(String),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Family {
    pub method: Method,
    pub address: Option<Address>,
    pub gateway: Option<IpAddr>,
    pub other_addresses: Vec<Address>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Values {
    pub joins_by_itself: bool,
    pub metered: Metered,
    pub proxy: Proxy,
    pub v4: Family,
    pub v6: Family,
    pub dns: Vec<String>,
    pub ignores_the_networks_dns: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    pub saved: Saved,
    pub values: Values,
}

impl Saved {
    pub fn unknown(name: impl Into<String>, medium: Medium, is_active: bool) -> Self {
        Self {
            name: name.into(),
            medium,
            is_active,
            uuid: String::new(),
            can_be_trusted: true,
            kept: OwnedObjectPath::default(),
        }
    }

    pub fn is_the_same(&self, other: &Self) -> bool {
        self.kept == other.kept && self.name == other.name
    }

    pub fn read(self, told: impl FnOnce(Result<Profile, NotDone>) + Send + 'static) {
        thread::spawn(move || {
            told(block_on(async {
                let connection = Connection::system().await?;

                self.read_over(&connection).await
            }));
        });
    }

    pub fn forget(self, told: impl FnOnce(Result<(), NotDone>) + Send + 'static) {
        thread::spawn(move || {
            told(block_on(async {
                let connection = Connection::system().await?;

                called(
                    &connection,
                    (MANAGER, self.kept.as_str(), KEPT),
                    "Delete",
                    &(),
                )
                .await
            }));
        });
    }

    pub fn use_now(self, told: impl FnOnce(Result<(), NotJoined>) + Send + 'static) {
        thread::spawn(move || {
            told(block_on(async {
                let connection = Connection::system().await?;

                self.used_over(&connection).await
            }));
        });
    }

    pub(crate) async fn read_over(&self, connection: &Connection) -> Result<Profile, NotDone> {
        let settings = self.settings_over(connection).await?;

        Ok(Profile {
            saved: self.clone(),
            values: Values::of(&settings),
        })
    }

    async fn settings_over(&self, connection: &Connection) -> Result<Settings, NotDone> {
        answered(
            connection,
            (MANAGER, self.kept.as_str(), KEPT),
            "GetSettings",
            &(),
        )
        .await?
        .ok_or(NotDone::NoService)
    }

    async fn used_over(&self, connection: &Connection) -> Result<(), NotJoined> {
        let nowhere = ObjectPath::try_from("/")?;
        let active = answered::<_, OwnedObjectPath>(
            connection,
            (MANAGER, MANAGER_AT, MANAGER),
            "ActivateConnection",
            &(&self.kept, &nowhere, &nowhere),
        )
        .await
        .map_err(|why| not_joined(why, &self.name))?;
        let Some(active) = active else {
            return Ok(());
        };

        awaited(connection, &active, &self.name).await
    }
}

impl Profile {
    pub fn save(self, values: Values, told: impl FnOnce(Result<Self, NotDone>) + Send + 'static) {
        thread::spawn(move || {
            told(block_on(async {
                let connection = Connection::system().await?;

                self.saved_over(&connection, &values).await
            }));
        });
    }

    pub(crate) async fn saved_over(
        &self,
        connection: &Connection,
        values: &Values,
    ) -> Result<Self, NotDone> {
        const TO_DISK: u32 = 1;

        let mut settings = self.saved.settings_over(connection).await?;

        self.values
            .change(&mut settings, values)
            .map_err(NotDone::from)?;

        let nothing: HashMap<&str, Variant<'_>> = HashMap::new();

        answered::<_, HashMap<String, OwnedVariant>>(
            connection,
            (MANAGER, self.saved.kept.as_str(), KEPT),
            "Update2",
            &(&settings, TO_DISK, nothing),
        )
        .await?;

        self.saved.read_over(connection).await
    }
}

impl Values {
    pub(crate) fn of(settings: &Settings) -> Self {
        let nothing = Said::new();
        let group = |name: &str| settings.get(name).unwrap_or(&nothing);
        let about = group(CONNECTION);
        let proxy = group(PROXY);
        let (v4, v6) = (group(IPV4), group(IPV6));
        let mut dns = servers_of(v4, true);

        dns.extend(servers_of(v6, false));

        Self {
            joins_by_itself: taken(about, "autoconnect").unwrap_or(true),
            metered: match taken::<i32>(about, "metered") {
                Some(1) => Metered::Yes,
                Some(2) => Metered::No,
                _ => Metered::AsTheNetworkSays,
            },
            proxy: match taken::<i32>(proxy, "method") {
                Some(1) => Proxy::Pac(taken(proxy, "pac-url").unwrap_or_default()),
                _ => Proxy::None,
            },
            v4: Family::of(v4, true),
            v6: Family::of(v6, false),
            dns,
            ignores_the_networks_dns: [v4, v6]
                .into_iter()
                .any(|family| taken(family, IGNORES_DNS).unwrap_or(false)),
        }
    }

    pub(crate) fn change(&self, settings: &mut Settings, after: &Self) -> zbus::Result<()> {
        let groups_before: Vec<String> = settings.keys().cloned().collect();

        if self.joins_by_itself != after.joins_by_itself {
            let about = settings.entry(CONNECTION.to_owned()).or_default();

            if after.joins_by_itself {
                about.remove("autoconnect");
            } else {
                put(about, "autoconnect", false)?;
            }
        }

        if self.metered != after.metered {
            let about = settings.entry(CONNECTION.to_owned()).or_default();

            match after.metered {
                Metered::Yes => put(about, "metered", 1_i32)?,
                Metered::No => put(about, "metered", 2_i32)?,

                Metered::AsTheNetworkSays => {
                    about.remove("metered");
                }
            }
        }

        if self.proxy != after.proxy {
            let proxy = settings.entry(PROXY.to_owned()).or_default();

            proxy.remove("pac-script");

            match &after.proxy {
                Proxy::None => {
                    proxy.remove("pac-url");
                    put(proxy, "method", 0_i32)?;
                }

                Proxy::Pac(url) => {
                    put(proxy, "method", 1_i32)?;

                    if url.is_empty() {
                        proxy.remove("pac-url");
                    } else {
                        put(proxy, "pac-url", url.as_str())?;
                    }
                }
            }
        }

        for (name, is_v4, before, family) in [
            (IPV4, true, &self.v4, &after.v4),
            (IPV6, false, &self.v6, &after.v6),
        ] {
            let group = settings.entry(name.to_owned()).or_default();

            before.change(group, family, is_v4)?;

            if family.method == Method::Off {
                continue;
            }

            let of_this = |servers: &[String]| -> Vec<String> {
                servers
                    .iter()
                    .filter(|server| is_a_server(server) == Some(is_v4))
                    .cloned()
                    .collect()
            };
            let servers = of_this(&after.dns);

            if of_this(&self.dns) != servers {
                put_the_servers(group, &servers, is_v4)?;
            }
        }

        if self.ignores_the_networks_dns != after.ignores_the_networks_dns {
            for name in [IPV4, IPV6] {
                let group = settings.entry(name.to_owned()).or_default();

                if after.ignores_the_networks_dns {
                    put(group, IGNORES_DNS, true)?;
                } else {
                    group.remove(IGNORES_DNS);
                }
            }
        }

        settings.retain(|name, group| !group.is_empty() || groups_before.contains(name));

        Ok(())
    }
}

impl Family {
    fn of(group: &Said, is_v4: bool) -> Self {
        let method = match taken::<String>(group, "method").as_deref() {
            None | Some("auto") => Method::Automatic,
            Some("manual") => Method::Fixed,
            Some("disabled") => Method::Off,
            Some(other) => Method::Other(other.to_owned()),
        };
        let mut addresses = addresses_of(group, is_v4).into_iter();

        let first = addresses.next().and_then(|address| address_in(&address));
        let others = addresses
            .filter_map(|address| address_in(&address))
            .collect();
        let gateway = taken::<String>(group, GATEWAY)
            .and_then(|gateway| gateway.parse().ok())
            .or_else(|| old_gateway(group, is_v4));

        Self {
            method,
            address: first,
            gateway,
            other_addresses: others,
        }
    }

    fn change(&self, group: &mut Said, after: &Self, is_v4: bool) -> zbus::Result<()> {
        let is_another_method = self.method != after.method;

        if is_another_method {
            let method = match &after.method {
                Method::Automatic => "auto",
                Method::Fixed => "manual",
                Method::Off => "disabled",
                Method::Other(other) => other,
            };

            put(group, "method", method)?;

            if after.method == Method::Off {
                for key in [ADDRESS_DATA, ADDRESSES, GATEWAY, DNS, DNS_DATA, DNS_SEARCH] {
                    group.remove(key);
                }
            } else if after.method == Method::Automatic && self.method == Method::Fixed {
                for key in [ADDRESS_DATA, ADDRESSES, GATEWAY] {
                    group.remove(key);
                }
            }
        }

        let is_another_place = self.address != after.address
            || self.gateway != after.gateway
            || self.other_addresses != after.other_addresses;

        if after.method != Method::Fixed || !(is_another_method || is_another_place) {
            return Ok(());
        }

        let wanted: Vec<Address> = after
            .address
            .into_iter()
            .chain(after.other_addresses.iter().copied())
            .collect();

        put_the_addresses(group, &wanted, is_v4)?;

        match after.gateway {
            Some(gateway) => put(group, GATEWAY, gateway.to_string())?,

            None => {
                group.remove(GATEWAY);
            }
        }

        Ok(())
    }
}

pub(crate) fn address_in(entry: &HashMap<String, OwnedVariant>) -> Option<Address> {
    let ip = taken::<String>(entry, "address")?.parse().ok()?;
    let prefix = u8::try_from(taken::<u32>(entry, "prefix")?).ok()?;

    Some(Address { ip, prefix })
}

pub(crate) fn put_the_addresses(
    group: &mut Said,
    wanted: &[Address],
    is_v4: bool,
) -> zbus::Result<()> {
    let mut before: Vec<Option<HashMap<String, OwnedVariant>>> =
        addresses_of(group, is_v4).into_iter().map(Some).collect();

    let mut kept: Vec<Option<HashMap<String, OwnedVariant>>> = wanted
        .iter()
        .map(|address| {
            before
                .iter_mut()
                .find(|entry| entry.as_ref().and_then(address_in) == Some(*address))
                .and_then(Option::take)
        })
        .collect();

    for (at, entry) in kept.iter_mut().enumerate() {
        if entry.is_none() {
            *entry = before.get_mut(at).and_then(Option::take);
        }
    }

    let addresses = kept
        .into_iter()
        .zip(wanted)
        .map(|(entry, address)| {
            let mut entry = entry.unwrap_or_default();

            put(&mut entry, "address", address.ip.to_string())?;
            put(&mut entry, "prefix", u32::from(address.prefix))?;

            Ok(entry
                .into_iter()
                .map(|(key, value)| (key, Variant::from(value)))
                .collect())
        })
        .collect::<zbus::Result<Vec<HashMap<String, Variant<'static>>>>>()?;

    group.remove(ADDRESSES);

    if addresses.is_empty() {
        group.remove(ADDRESS_DATA);
        return Ok(());
    }

    put(group, ADDRESS_DATA, addresses)
}

pub fn is_a_server(text: &str) -> Option<bool> {
    let text = text
        .strip_prefix("dns+tls://")
        .or_else(|| text.strip_prefix("dns+udp://"))
        .unwrap_or(text);
    let (address, name) = match text.split_once('#') {
        Some((address, name)) => (address, Some(name)),
        None => (text, None),
    };

    if name.is_some_and(|name| Domain::read(name).is_none()) {
        return None;
    }

    address
        .parse::<IpAddr>()
        .ok()
        .map(|address| address.is_ipv4())
}

pub(crate) fn put<'a>(
    group: &mut HashMap<String, OwnedVariant>,
    key: &str,
    value: impl Into<Variant<'a>>,
) -> zbus::Result<()> {
    group.insert(key.to_owned(), OwnedVariant::try_from(value.into())?);
    Ok(())
}

pub(crate) fn servers_of(group: &Said, is_v4: bool) -> Vec<String> {
    if let Some(servers) = taken::<Vec<String>>(group, DNS_DATA) {
        return servers;
    }

    if is_v4 {
        return taken::<Vec<u32>>(group, DNS)
            .unwrap_or_default()
            .into_iter()
            .map(|server| Ipv4Addr::from(server.to_ne_bytes()).to_string())
            .collect();
    }

    taken::<Vec<Vec<u8>>>(group, DNS)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|server| <[u8; 16]>::try_from(server).ok())
        .map(|server| Ipv6Addr::from(server).to_string())
        .collect()
}

pub(crate) fn put_the_servers(
    group: &mut Said,
    servers: &[String],
    is_v4: bool,
) -> zbus::Result<()> {
    let has_data = group.contains_key(DNS_DATA);
    let are_plain = servers
        .iter()
        .all(|server| server.parse::<IpAddr>().is_ok());

    group.remove(DNS);
    group.remove(DNS_DATA);

    if servers.is_empty() {
        return Ok(());
    }

    if has_data || !are_plain {
        return put(group, DNS_DATA, servers.to_vec());
    }

    if is_v4 {
        let servers: Vec<u32> = servers
            .iter()
            .filter_map(|server| server.parse::<Ipv4Addr>().ok())
            .map(|server| u32::from_ne_bytes(server.octets()))
            .collect();

        return put(group, DNS, servers);
    }

    let servers: Vec<Vec<u8>> = servers
        .iter()
        .filter_map(|server| server.parse::<Ipv6Addr>().ok())
        .map(|server| server.octets().to_vec())
        .collect();

    put(group, DNS, servers)
}

pub(crate) fn addresses_of(group: &Said, is_v4: bool) -> Addresses {
    if let Some(addresses) = taken::<Addresses>(group, ADDRESS_DATA) {
        return addresses;
    }

    let old: Vec<(String, u32)> = if is_v4 {
        taken::<Vec<Vec<u32>>>(group, ADDRESSES)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|row| {
                let (address, prefix) = (*row.first()?, *row.get(1)?);

                Some((Ipv4Addr::from(address.to_ne_bytes()).to_string(), prefix))
            })
            .collect()
    } else {
        old_rows_of_v6(group)
            .into_iter()
            .map(|(address, prefix, _)| (address.to_string(), prefix))
            .collect()
    };

    old.into_iter()
        .filter_map(|(address, prefix)| {
            let mut made = HashMap::new();

            put(&mut made, "address", address).ok()?;
            put(&mut made, "prefix", prefix).ok()?;
            Some(made)
        })
        .collect()
}

fn old_gateway(group: &Said, is_v4: bool) -> Option<IpAddr> {
    if group.contains_key(ADDRESS_DATA) {
        return None;
    }

    if is_v4 {
        let rows = taken::<Vec<Vec<u32>>>(group, ADDRESSES)?;
        let gateway = *rows.first()?.get(2)?;

        return (gateway != 0).then(|| Ipv4Addr::from(gateway.to_ne_bytes()).into());
    }

    let (.., gateway) = old_rows_of_v6(group).into_iter().next()?;

    (!gateway.is_unspecified()).then(|| gateway.into())
}

fn old_rows_of_v6(group: &Said) -> Vec<(Ipv6Addr, u32, Ipv6Addr)> {
    let Some(rows) = group.get(ADDRESSES).and_then(|value| {
        let rows: &Variant<'_> = value;

        <&Array<'_>>::try_from(rows).ok()
    }) else {
        return Vec::new();
    };
    let address = |bytes: &Variant<'_>| {
        let bytes = Vec::<u8>::try_from(bytes.try_clone().ok()?).ok()?;

        <[u8; 16]>::try_from(bytes).ok().map(Ipv6Addr::from)
    };

    rows.iter()
        .filter_map(|row| {
            let Variant::Structure(row) = row else {
                return None;
            };
            let [ip, Variant::U32(prefix), gateway] = row.fields() else {
                return None;
            };

            Some((address(ip)?, *prefix, address(gateway)?))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::{collections::HashMap, net::IpAddr};

    use zbus::{OwnedObjectPath, OwnedVariant, Variant, block_on};

    use super::{Family, Medium, Metered, Method, Profile, Proxy, Saved, Values, is_a_server};
    use crate::{
        address::Address,
        around::tests::{Done, HOME, Settings, WIRED, has_secrets, reached},
        said::taken,
        served::NotDone,
    };

    fn saved(path: &str, medium: Medium) -> Saved {
        Saved {
            name: "x".to_owned(),
            medium,
            is_active: false,
            uuid: String::new(),
            can_be_trusted: false,
            kept: OwnedObjectPath::try_from(path).unwrap(),
        }
    }

    fn address(text: &str) -> Option<Address> {
        Address::read(text)
    }

    fn ip(text: &str) -> Option<IpAddr> {
        text.parse().ok()
    }

    fn value(value: impl Into<Variant<'static>>) -> OwnedVariant {
        value.into().try_into().unwrap()
    }

    #[test]
    fn a_profile_is_read_as_it_is() {
        let (client, _server, ..) = reached(&Done::default());

        let home = block_on(saved(HOME, Medium::Wireless).read_over(&client)).unwrap();

        assert_eq!(
            home.values,
            Values {
                joins_by_itself: true,
                metered: Metered::AsTheNetworkSays,
                proxy: Proxy::Pac("http://proxy.example/wpad.dat".to_owned()),
                v4: Family {
                    method: Method::Fixed,
                    address: address("10.0.0.2/24"),
                    gateway: None,
                    other_addresses: Vec::new(),
                },
                v6: Family {
                    method: Method::Fixed,
                    address: address("fd00::2/64"),
                    gateway: None,
                    other_addresses: Vec::new(),
                },
                dns: vec!["1.1.1.1".to_owned()],
                ignores_the_networks_dns: false,
            }
        );
    }

    #[test]
    fn a_change_of_one_thing_leaves_every_other_setting_as_it_was() {
        let done = Done::default();
        let (client, _server, home_kept, _) = reached(&done);
        let before = home_kept.lock().clone();
        let profile = block_on(saved(HOME, Medium::Wireless).read_over(&client)).unwrap();
        let mut values = profile.values.clone();

        values.metered = Metered::Yes;

        let after = block_on(profile.saved_over(&client, &values)).unwrap();

        assert_eq!(after.values.metered, Metered::Yes);

        let mut expected = before.clone();

        expected
            .get_mut("connection")
            .unwrap()
            .insert("metered".to_owned(), value(1_i32));

        assert_eq!(*home_kept.lock(), expected);
        assert_eq!(done.updated.lock()[0].1, 1);
    }

    #[test]
    fn what_is_not_known_and_what_is_secret_survives_a_change_of_addresses() {
        let done = Done::default();
        let (client, _server, ..) = reached(&done);
        let wired = saved(WIRED, Medium::Wired);

        let profile = block_on(wired.read_over(&client)).unwrap();
        let mut values = profile.values.clone();

        values.joins_by_itself = false;
        values.proxy = Proxy::Pac("https://proxy.example/pac".to_owned());
        values.v4 = Family {
            method: Method::Fixed,
            address: address("192.168.1.20/24"),
            gateway: ip("192.168.1.1"),
            other_addresses: Vec::new(),
        };
        values.dns = vec!["9.9.9.9".to_owned(), "2620:fe::fe".to_owned()];
        values.ignores_the_networks_dns = true;

        let after = block_on(profile.saved_over(&client, &values)).unwrap();

        assert_eq!(after.values, values);

        let updated = done.updated.lock();
        let (sent, _) = &updated[0];

        assert!(!has_secrets(sent));
        assert_eq!(sent["a-group-of-the-future"]["a-key"], value(vec![7_u8, 8]));
        assert_eq!(sent["ipv4"]["unknown-key"], value(9_u64));
        assert_eq!(sent["802-1x"]["identity"], value("desk"));
        assert_eq!(sent["ipv4"]["method"], value("manual"));
        assert_eq!(sent["ipv4"]["gateway"], value("192.168.1.1"));
        assert_eq!(
            sent["ipv4"]["dns"],
            value(vec![u32::from_ne_bytes([9, 9, 9, 9])])
        );
        assert_eq!(sent["connection"]["autoconnect"], value(false));
    }

    #[test]
    fn the_secrets_that_are_kept_stay_with_the_profile() {
        let done = Done::default();
        let (client, _server, ..) = reached(&done);
        let profile = block_on(saved(WIRED, Medium::Wired).read_over(&client)).unwrap();
        let mut values = profile.values.clone();

        values.metered = Metered::No;
        block_on(profile.saved_over(&client, &values)).unwrap();

        let (server_side, _) = done.updated.lock()[0].clone();

        assert!(!has_secrets(&server_side));

        let again = block_on(profile.saved.read_over(&client)).unwrap();

        assert_eq!(again.values.metered, Metered::No);
    }

    #[test]
    fn a_refused_change_is_said_and_changes_nothing() {
        let done = Done::default();
        let (client, _server, home_kept, _) = reached(&done);
        let before = home_kept.lock().clone();
        let profile = block_on(saved(HOME, Medium::Wireless).read_over(&client)).unwrap();
        let mut values = profile.values.clone();

        values.metered = Metered::Yes;
        *done.refuses.lock() = Some("no");

        let outcome = block_on(profile.saved_over(&client, &values));

        assert!(matches!(outcome, Err(NotDone::NotAllowed)));
        assert_eq!(*home_kept.lock(), before);
    }

    fn settings_of(ipv4: Vec<(&str, OwnedVariant)>) -> Settings {
        let ipv4 = ipv4
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value))
            .collect();

        HashMap::from([("ipv4".to_owned(), ipv4)])
    }

    fn changed(settings: &Settings, change: impl FnOnce(&mut Values)) -> Settings {
        let before = Values::of(settings);
        let mut after = before.clone();
        let mut made = settings.clone();

        change(&mut after);
        before.change(&mut made, &after).unwrap();
        made
    }

    #[test]
    fn a_change_adds_no_group_that_it_has_nothing_to_say_in() {
        let settings = settings_of(vec![("method", value("auto"))]);
        let made = changed(&settings, |values| values.metered = Metered::Yes);
        let mut groups: Vec<_> = made.keys().map(String::as_str).collect();

        groups.sort_unstable();

        assert_eq!(groups, ["connection", "ipv4"]);
    }

    #[test]
    fn addresses_of_the_old_form_are_read_and_kept_when_the_first_is_changed() {
        let rows: Vec<Vec<u32>> = vec![
            vec![
                u32::from_ne_bytes([10, 0, 0, 2]),
                24,
                u32::from_ne_bytes([10, 0, 0, 1]),
            ],
            vec![u32::from_ne_bytes([10, 0, 0, 3]), 24, 0],
        ];
        let settings = settings_of(vec![
            ("method", value("manual")),
            ("addresses", value(rows)),
        ]);
        let values = Values::of(&settings);

        assert_eq!(values.v4.address, address("10.0.0.2/24"));
        assert_eq!(values.v4.gateway, ip("10.0.0.1"));
        assert_eq!(values.v4.other_addresses, address("10.0.0.3/24").as_slice());

        let made = changed(&settings, |values| {
            values.v4.address = address("10.0.0.9/16")
        });
        let read = Values::of(&made);

        assert_eq!(read.v4.address, address("10.0.0.9/16"));
        assert_eq!(read.v4.gateway, ip("10.0.0.1"));
        assert_eq!(read.v4.other_addresses, address("10.0.0.3/24").as_slice());
        assert!(!made["ipv4"].contains_key("addresses"));
    }

    #[test]
    fn a_second_address_is_changed_added_and_taken_away_and_keeps_what_was_said_of_it() {
        let entry = |text: &str, label: &str| {
            let address = address(text).unwrap();
            let mut entry = HashMap::from([
                ("address".to_owned(), Variant::from(address.ip.to_string())),
                (
                    "prefix".to_owned(),
                    Variant::from(u32::from(address.prefix)),
                ),
            ]);

            if !label.is_empty() {
                entry.insert("label".to_owned(), Variant::from(label.to_owned()));
            }

            entry
        };
        let settings = settings_of(vec![
            ("method", value("manual")),
            (
                "address-data",
                value(vec![
                    entry("10.0.0.2/24", "first"),
                    entry("10.0.0.3/24", "second"),
                ]),
            ),
        ]);
        let labels = |made: &Settings| -> Vec<(String, Option<String>)> {
            super::addresses_of(&made["ipv4"], true)
                .iter()
                .map(|entry| {
                    (
                        super::address_in(entry).unwrap().to_string(),
                        taken(entry, "label"),
                    )
                })
                .collect()
        };
        let of = |text: &str, label: Option<&str>| (text.to_owned(), label.map(str::to_owned));

        assert_eq!(
            Values::of(&settings).v4.other_addresses,
            address("10.0.0.3/24").as_slice()
        );

        let changed_and_added = changed(&settings, |values| {
            values.v4.other_addresses = ["10.0.0.4/16", "10.0.0.5/32"]
                .into_iter()
                .filter_map(address)
                .collect();
        });

        assert_eq!(
            labels(&changed_and_added),
            [
                of("10.0.0.2/24", Some("first")),
                of("10.0.0.4/16", Some("second")),
                of("10.0.0.5/32", None),
            ]
        );

        let taken_away = changed(&changed_and_added, |values| {
            values.v4.other_addresses.remove(0);
        });

        assert_eq!(
            labels(&taken_away),
            [of("10.0.0.2/24", Some("first")), of("10.0.0.5/32", None),]
        );
    }

    #[test]
    fn a_family_that_is_turned_off_keeps_nothing_it_may_not_have() {
        let settings = settings_of(vec![
            ("method", value("manual")),
            ("gateway", value("10.0.0.1")),
            ("dns", value(vec![0x0101_0101_u32])),
            ("dns-search", value(vec!["example.com"])),
            ("may-fail", value(false)),
        ]);
        let made = changed(&settings, |values| {
            values.v4 = Family {
                method: Method::Off,
                ..Family::default()
            };
        });
        let mut keys: Vec<_> = made["ipv4"].keys().map(String::as_str).collect();

        keys.sort_unstable();

        assert_eq!(keys, ["may-fail", "method"]);
    }

    #[test]
    fn servers_are_written_in_the_form_the_profile_already_has() {
        let settings = settings_of(vec![
            ("method", value("auto")),
            ("dns-data", value(vec!["1.1.1.1#one.one.one.one"])),
        ]);
        let made = changed(&settings, |values| values.dns = vec!["9.9.9.9".to_owned()]);

        assert_eq!(made["ipv4"]["dns-data"], value(vec!["9.9.9.9"]));
        assert!(!made["ipv4"].contains_key("dns"));

        let untouched = changed(&settings, |values| values.metered = Metered::Yes);

        assert_eq!(untouched["ipv4"], settings["ipv4"]);
    }

    #[test]
    fn a_proxy_that_is_taken_away_takes_its_address_with_it() {
        let (client, _server, ..) = reached(&Done::default());
        let profile = block_on(saved(HOME, Medium::Wireless).read_over(&client)).unwrap();
        let mut values = profile.values.clone();

        values.proxy = Proxy::None;

        let after: Profile = block_on(profile.saved_over(&client, &values)).unwrap();

        assert_eq!(after.values.proxy, Proxy::None);
    }

    #[test]
    fn a_server_of_names_is_an_address() {
        assert_eq!(is_a_server("1.1.1.1"), Some(true));
        assert_eq!(is_a_server("2620:fe::fe"), Some(false));
        assert_eq!(is_a_server("1.1.1.1#one.one.one.one"), Some(true));
        assert_eq!(is_a_server("dns+tls://9.9.9.9#dns.quad9.net"), Some(true));
        assert_eq!(is_a_server("example.com"), None);
        assert_eq!(is_a_server("1.1.1.1#"), None);
    }
}
