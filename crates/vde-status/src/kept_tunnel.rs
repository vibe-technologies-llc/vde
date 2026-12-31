use std::{collections::HashMap, net::IpAddr, thread};

use zbus::{Connection, OwnedObjectPath, OwnedVariant, Variant, block_on};

use crate::{
    address::Address,
    around::{KEPT, Settings, Tunnel},
    network::MANAGER,
    profile::{address_in, addresses_of, put, put_the_addresses, put_the_servers, servers_of},
    said::{Said, taken},
    served::{NotDone, answered},
    wireguard::Key,
};

const CONNECTION: &str = "connection";
const WIREGUARD: &str = "wireguard";
const PRIVATE_KEY: &str = "private-key";
const PEERS: &str = "peers";
const PUBLIC_KEY: &str = "public-key";
const PRESHARED_KEY: &str = "preshared-key";
const PRESHARED_FLAGS: &str = "preshared-key-flags";
const ENDPOINT: &str = "endpoint";
const ALLOWED: &str = "allowed-ips";
const KEEPALIVE: &str = "persistent-keepalive";
const LISTEN_PORT: &str = "listen-port";
const MTU: &str = "mtu";
const DNS: &str = "dns";
const DNS_DATA: &str = "dns-data";
const DNS_SEARCH: &str = "dns-search";
const EVERY_NAME: &str = "~";

type Peers = Vec<Said>;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeptPeer {
    pub public_key: String,
    pub endpoint: String,
    pub allowed: Vec<String>,
    pub keepalive: u16,
    pub has_a_preshared_key: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeptTunnel {
    pub name: String,
    pub addresses: Vec<Address>,
    pub dns: Vec<IpAddr>,
    pub search: Vec<String>,
    pub peers: Vec<KeptPeer>,
    pub listen_port: u16,
    pub mtu: u16,
    kept: OwnedObjectPath,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Preshared {
    #[default]
    AsItIs,
    Becomes(Key),
    Gone,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PeerChange {
    pub was: Option<String>,
    pub public_key: Key,
    pub preshared: Preshared,
    pub endpoint: Option<String>,
    pub allowed: Vec<Address>,
    pub keepalive: u16,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TunnelChange {
    pub name: String,
    pub private_key: Option<Key>,
    pub addresses: Vec<Address>,
    pub dns: Vec<IpAddr>,
    pub search: Vec<String>,
    pub peers: Vec<PeerChange>,
    pub listen_port: u16,
    pub mtu: u16,
}

impl KeptTunnel {
    pub fn unknown(
        name: impl Into<String>,
        addresses: Vec<Address>,
        dns: Vec<IpAddr>,
        peers: Vec<KeptPeer>,
    ) -> Self {
        Self {
            name: name.into(),
            addresses,
            dns,
            search: Vec::new(),
            peers,
            listen_port: 0,
            mtu: 0,
            kept: OwnedObjectPath::default(),
        }
    }

    pub fn private_key(self, told: impl FnOnce(Result<Option<Key>, NotDone>) + Send + 'static) {
        thread::spawn(move || {
            told(block_on(async {
                let connection = Connection::system().await?;

                self.private_key_over(&connection).await
            }));
        });
    }

    pub fn save(
        self,
        change: TunnelChange,
        told: impl FnOnce(Result<Self, NotDone>) + Send + 'static,
    ) {
        thread::spawn(move || {
            told(block_on(async {
                let connection = Connection::system().await?;

                self.saved_over(&connection, &change).await
            }));
        });
    }

    pub fn use_now(self, told: impl FnOnce(Result<(), crate::NotJoined>) + Send + 'static) {
        Tunnel::kept_at(self.name, self.kept).open_or_close(told);
    }

    async fn private_key_over(&self, connection: &Connection) -> Result<Option<Key>, NotDone> {
        let secrets = secrets_at(connection, &self.kept).await?;

        Ok(secrets
            .get(WIREGUARD)
            .and_then(|tunnel| taken::<String>(tunnel, PRIVATE_KEY))
            .and_then(|key| Key::read(&key)))
    }

    pub(crate) async fn read_over(
        connection: &Connection,
        kept: &OwnedObjectPath,
    ) -> Result<Self, NotDone> {
        let settings = settings_at(connection, kept).await?;
        let nothing = Said::new();

        let group = |name: &str| settings.get(name).unwrap_or(&nothing);
        let (v4, v6) = (group("ipv4"), group("ipv6"));

        let addresses = [(v4, true), (v6, false)]
            .into_iter()
            .flat_map(|(family, is_v4)| addresses_of(family, is_v4))
            .filter_map(|entry| address_in(&entry))
            .collect();
        let dns = [(v4, true), (v6, false)]
            .into_iter()
            .flat_map(|(family, is_v4)| servers_of(family, is_v4))
            .filter_map(|server| server.parse().ok())
            .collect();
        let mut search = Vec::new();

        for name in [v4, v6]
            .into_iter()
            .flat_map(|family| taken::<Vec<String>>(family, DNS_SEARCH).unwrap_or_default())
        {
            if name != EVERY_NAME && !search.contains(&name) {
                search.push(name);
            }
        }

        Ok(Self {
            name: taken(group(CONNECTION), "id").unwrap_or_default(),
            addresses,
            dns,
            search,
            peers: peers_of(group(WIREGUARD))
                .iter()
                .map(KeptPeer::of)
                .collect(),
            listen_port: number_of(group(WIREGUARD), LISTEN_PORT),
            mtu: number_of(group(WIREGUARD), MTU),
            kept: kept.clone(),
        })
    }

    pub(crate) async fn saved_over(
        &self,
        connection: &Connection,
        change: &TunnelChange,
    ) -> Result<Self, NotDone> {
        const TO_DISK: u32 = 1;

        let mut settings = settings_at(connection, &self.kept).await?;
        let secrets = secrets_at(connection, &self.kept).await?;
        let nothing = Said::new();

        let secrets = secrets.get(WIREGUARD).unwrap_or(&nothing);
        let about = settings.entry(CONNECTION.to_owned()).or_default();

        put(about, "id", change.name.as_str())?;

        let tunnel = settings.entry(WIREGUARD.to_owned()).or_default();
        let private_key = change
            .private_key
            .as_ref()
            .map(|key| key.reveal().to_owned())
            .or_else(|| taken(secrets, PRIVATE_KEY));

        if let Some(key) = private_key {
            put(tunnel, PRIVATE_KEY, key)?;
        }

        let peers = changed_peers(&peers_of(tunnel), &peers_of(secrets), &change.peers)?;

        put(tunnel, PEERS, peers)?;

        for (key, number) in [(LISTEN_PORT, change.listen_port), (MTU, change.mtu)] {
            if number > 0 {
                put(tunnel, key, u32::from(number))?;
            } else {
                tunnel.remove(key);
            }
        }

        self.change_the_families(&mut settings, change)?;

        let nothing: HashMap<&str, Variant<'_>> = HashMap::new();

        answered::<_, HashMap<String, OwnedVariant>>(
            connection,
            (MANAGER, self.kept.as_str(), KEPT),
            "Update2",
            &(&settings, TO_DISK, nothing),
        )
        .await?;
        drop(settings);

        Self::read_over(connection, &self.kept).await
    }

    fn change_the_families(
        &self,
        settings: &mut Settings,
        change: &TunnelChange,
    ) -> zbus::Result<()> {
        let is_another_dns = self.dns != change.dns || self.search != change.search;
        let has_no_server = !change.dns.iter().any(|server| {
            change
                .addresses
                .iter()
                .any(|address| is_of_one(server, address))
        });

        for (name, is_v4) in [("ipv4", true), ("ipv6", false)] {
            let of_this = |all: &[Address]| -> Vec<Address> {
                all.iter()
                    .filter(|address| address.ip.is_ipv4() == is_v4)
                    .copied()
                    .collect()
            };
            let (before, after) = (of_this(&self.addresses), of_this(&change.addresses));

            let is_another_address = before != after;

            if !is_another_address && !is_another_dns {
                continue;
            }

            let family = settings.entry(name.to_owned()).or_default();

            if is_another_address {
                put_the_addresses(family, &after, is_v4)?;

                if after.is_empty() {
                    put(family, "method", "disabled")?;

                    for key in ["gateway", DNS, DNS_DATA, DNS_SEARCH] {
                        family.remove(key);
                    }
                } else if before.is_empty() {
                    put(family, "method", "manual")?;
                }
            }

            if after.is_empty() || !(is_another_dns || before.is_empty()) {
                continue;
            }

            let servers: Vec<String> = change
                .dns
                .iter()
                .filter(|server| server.is_ipv4() == is_v4)
                .map(ToString::to_string)
                .collect();

            put_the_servers(family, &servers, is_v4)?;

            let search = match (servers.is_empty(), change.search.is_empty()) {
                (false, true) => vec![EVERY_NAME.to_owned()],
                (false, false) => change.search.clone(),
                (true, _) if has_no_server => change.search.clone(),
                (true, _) => Vec::new(),
            };

            if search.is_empty() {
                family.remove(DNS_SEARCH);
            } else {
                put(family, DNS_SEARCH, search)?;
            }
        }

        Ok(())
    }
}

impl KeptPeer {
    fn of(peer: &Said) -> Self {
        const NOT_REQUIRED: u32 = 0x4;

        Self {
            public_key: taken(peer, PUBLIC_KEY).unwrap_or_default(),
            endpoint: taken(peer, ENDPOINT).unwrap_or_default(),
            allowed: taken(peer, ALLOWED).unwrap_or_default(),
            keepalive: number_of(peer, KEEPALIVE),
            has_a_preshared_key: taken::<u32>(peer, PRESHARED_FLAGS)
                .is_some_and(|flags| flags & NOT_REQUIRED == 0),
        }
    }
}

impl Tunnel {
    pub fn read(self, told: impl FnOnce(Result<KeptTunnel, NotDone>) + Send + 'static) {
        thread::spawn(move || {
            told(block_on(async {
                let connection = Connection::system().await?;

                KeptTunnel::read_over(&connection, self.kept()).await
            }));
        });
    }
}

async fn settings_at(connection: &Connection, kept: &OwnedObjectPath) -> Result<Settings, NotDone> {
    answered(
        connection,
        (MANAGER, kept.as_str(), KEPT),
        "GetSettings",
        &(),
    )
    .await?
    .ok_or(NotDone::NoService)
}

async fn secrets_at(connection: &Connection, kept: &OwnedObjectPath) -> Result<Settings, NotDone> {
    answered(
        connection,
        (MANAGER, kept.as_str(), KEPT),
        "GetSecrets",
        &(WIREGUARD,),
    )
    .await?
    .ok_or(NotDone::NoService)
}

fn number_of(group: &Said, key: &str) -> u16 {
    taken::<u32>(group, key)
        .and_then(|number| u16::try_from(number).ok())
        .unwrap_or(0)
}

fn peers_of(group: &Said) -> Peers {
    taken(group, PEERS).unwrap_or_default()
}

fn is_of_one(server: &IpAddr, address: &Address) -> bool {
    server.is_ipv4() == address.ip.is_ipv4()
}

fn changed_peers(
    before: &[Said],
    secrets: &[Said],
    changes: &[PeerChange],
) -> zbus::Result<Vec<HashMap<String, Variant<'static>>>> {
    const NO_FLAGS: u32 = 0;

    let of = |peers: &[Said], key: Option<&String>| -> Option<Said> {
        peers
            .iter()
            .find(|peer| taken::<String>(peer, PUBLIC_KEY).as_ref() == key)
            .and_then(|peer| {
                peer.iter()
                    .map(|(key, value)| Some((key.clone(), value.try_clone().ok()?)))
                    .collect()
            })
    };

    changes
        .iter()
        .map(|change| {
            let mut peer = of(before, change.was.as_ref()).unwrap_or_default();

            put(&mut peer, PUBLIC_KEY, change.public_key.reveal())?;
            put(
                &mut peer,
                ALLOWED,
                change
                    .allowed
                    .iter()
                    .map(Address::to_string)
                    .collect::<Vec<String>>(),
            )?;

            match &change.endpoint {
                Some(endpoint) => put(&mut peer, ENDPOINT, endpoint.as_str())?,

                None => {
                    peer.remove(ENDPOINT);
                }
            }

            if change.keepalive > 0 {
                put(&mut peer, KEEPALIVE, u32::from(change.keepalive))?;
            } else {
                peer.remove(KEEPALIVE);
            }

            match &change.preshared {
                Preshared::AsItIs => {
                    let kept = of(secrets, change.was.as_ref())
                        .and_then(|secret| taken::<String>(&secret, PRESHARED_KEY));

                    if let Some(key) = kept {
                        put(&mut peer, PRESHARED_KEY, key)?;
                    }
                }

                Preshared::Becomes(key) => {
                    put(&mut peer, PRESHARED_KEY, key.reveal())?;
                    put(&mut peer, PRESHARED_FLAGS, NO_FLAGS)?;
                }

                Preshared::Gone => {
                    peer.remove(PRESHARED_KEY);
                    peer.remove(PRESHARED_FLAGS);
                }
            }

            Ok(peer
                .into_iter()
                .map(|(key, value)| (key, Variant::from(value)))
                .collect())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::net::IpAddr;

    use zbus::{OwnedObjectPath, block_on};

    use super::{KeptPeer, KeptTunnel, PeerChange, Preshared, TunnelChange};
    use crate::{
        address::Address,
        around::tests::{
            Done, NEW_PRIVATE, OFFICE, OTHER_KEY, PEER_KEY, PRESHARED, PRIVATE, reached,
        },
        served::NotDone,
        wireguard::Key,
    };

    fn path() -> OwnedObjectPath {
        OwnedObjectPath::try_from(OFFICE).unwrap()
    }

    fn addresses(all: &[&str]) -> Vec<Address> {
        all.iter().filter_map(|one| Address::read(one)).collect()
    }

    fn servers(all: &[&str]) -> Vec<IpAddr> {
        all.iter().filter_map(|one| one.parse().ok()).collect()
    }

    fn unchanged(read: &KeptTunnel) -> TunnelChange {
        TunnelChange {
            name: read.name.clone(),
            private_key: None,
            addresses: read.addresses.clone(),
            dns: read.dns.clone(),
            search: read.search.clone(),
            listen_port: read.listen_port,
            mtu: read.mtu,
            peers: read
                .peers
                .iter()
                .map(|peer| PeerChange {
                    was: Some(peer.public_key.clone()),
                    public_key: Key::read(&peer.public_key).unwrap(),
                    preshared: Preshared::AsItIs,
                    endpoint: Some(peer.endpoint.clone()).filter(|endpoint| !endpoint.is_empty()),
                    allowed: peer
                        .allowed
                        .iter()
                        .filter_map(|one| Address::read(one))
                        .collect(),
                    keepalive: peer.keepalive,
                })
                .collect(),
        }
    }

    #[test]
    fn a_tunnel_is_read_without_its_private_key_which_is_told_only_when_asked() {
        let done = Done::default();
        let (client, _server, ..) = reached(&done);

        let read = block_on(KeptTunnel::read_over(&client, &path())).unwrap();

        assert_eq!(read.name, "Office");
        assert_eq!(read.addresses, addresses(&["10.8.0.2/32"]));
        assert_eq!(read.dns, servers(&["10.8.0.1"]));
        assert_eq!(read.search, ["corp.example"]);
        assert_eq!(
            read.peers,
            [KeptPeer {
                public_key: PEER_KEY.to_owned(),
                endpoint: "vpn.example.com:51820".to_owned(),
                allowed: vec!["10.8.0.0/24".to_owned()],
                keepalive: 25,
                has_a_preshared_key: true,
            }]
        );
        assert!(!format!("{read:?}").contains(PRIVATE));
        assert!(done.events.lock().is_empty());

        let key = block_on(read.private_key_over(&client)).unwrap().unwrap();

        assert_eq!(key.reveal(), PRIVATE);
        assert_eq!(*done.events.lock(), ["secrets:office"]);
    }

    #[test]
    fn a_tunnel_that_is_saved_keeps_the_keys_that_were_not_changed() {
        let done = Done::default();
        let (client, _server, ..) = reached(&done);
        let read = block_on(KeptTunnel::read_over(&client, &path())).unwrap();
        let mut change = unchanged(&read);

        change.name = "Studio".to_owned();
        change.peers[0].endpoint = Some("new.example.com:1234".to_owned());

        let after = block_on(read.saved_over(&client, &change)).unwrap();

        assert_eq!(after.name, "Studio");
        assert_eq!(after.peers[0].endpoint, "new.example.com:1234");

        let (sent, flags) = done.updated.lock()[0].clone();
        let tunnel = &sent["wireguard"];
        let peers: Vec<crate::said::Said> = crate::said::taken(tunnel, "peers").unwrap();

        assert_eq!(flags, 1);
        assert_eq!(
            crate::said::taken::<String>(tunnel, "private-key").as_deref(),
            Some(PRIVATE)
        );
        assert_eq!(
            crate::said::taken::<String>(&peers[0], "preshared-key").as_deref(),
            Some(PRESHARED)
        );
        assert_eq!(
            crate::said::taken::<u32>(&peers[0], "a-key-of-the-future"),
            Some(7)
        );
        assert_eq!(
            crate::said::taken::<u32>(tunnel, "listen-port"),
            Some(51820)
        );
    }

    #[test]
    fn the_port_listened_on_and_the_mtu_are_read_changed_and_left_to_networkmanager() {
        let done = Done::default();
        let (client, _server, ..) = reached(&done);
        let read = block_on(KeptTunnel::read_over(&client, &path())).unwrap();

        assert_eq!((read.listen_port, read.mtu), (51820, 0));

        let mut change = unchanged(&read);

        change.listen_port = 1234;
        change.mtu = 1380;

        let after = block_on(read.saved_over(&client, &change)).unwrap();

        assert_eq!((after.listen_port, after.mtu), (1234, 1380));

        change.listen_port = 0;
        change.mtu = 0;

        let after = block_on(after.saved_over(&client, &change)).unwrap();
        let (sent, _) = done.updated.lock()[1].clone();

        assert_eq!((after.listen_port, after.mtu), (0, 0));
        assert!(!sent["wireguard"].contains_key("listen-port"));
        assert!(!sent["wireguard"].contains_key("mtu"));
    }

    #[test]
    fn keys_peers_addresses_and_names_are_changed() {
        let done = Done::default();
        let (client, _server, ..) = reached(&done);
        let read = block_on(KeptTunnel::read_over(&client, &path())).unwrap();
        let mut change = unchanged(&read);

        change.private_key = Key::read(NEW_PRIVATE);
        change.addresses = addresses(&["10.9.0.2/32", "fd00::2/128"]);
        change.dns = servers(&["10.9.0.1", "fd00::1"]);
        change.search = Vec::new();
        change.peers[0].preshared = Preshared::Gone;
        change.peers[0].keepalive = 0;
        change.peers.push(PeerChange {
            public_key: Key::read(OTHER_KEY).unwrap(),
            preshared: Preshared::Becomes(Key::read(PRESHARED).unwrap()),
            allowed: addresses(&["192.168.7.0/24"]),
            ..PeerChange::default()
        });

        let after = block_on(read.saved_over(&client, &change)).unwrap();

        assert_eq!(after.addresses, change.addresses);
        assert_eq!(after.dns, change.dns);
        assert_eq!(after.search, Vec::<String>::new());
        assert_eq!(after.peers.len(), 2);
        assert!(!after.peers[0].has_a_preshared_key);
        assert_eq!(after.peers[0].keepalive, 0);
        assert!(after.peers[1].has_a_preshared_key);
        assert_eq!(after.peers[1].endpoint, "");

        let (sent, _) = done.updated.lock()[0].clone();

        assert_eq!(
            crate::said::taken::<String>(&sent["wireguard"], "private-key").as_deref(),
            Some(NEW_PRIVATE)
        );
        assert_eq!(
            crate::said::taken::<String>(&sent["ipv6"], "method").as_deref(),
            Some("manual")
        );
        assert_eq!(
            crate::said::taken::<Vec<String>>(&sent["ipv4"], "dns-search"),
            Some(vec!["~".to_owned()])
        );
    }

    #[test]
    fn a_family_that_loses_its_address_is_turned_off_with_its_servers() {
        let done = Done::default();
        let (client, _server, ..) = reached(&done);
        let read = block_on(KeptTunnel::read_over(&client, &path())).unwrap();
        let mut change = unchanged(&read);

        change.addresses = addresses(&["fd00::2/128"]);
        change.dns = Vec::new();
        change.search = Vec::new();

        let after = block_on(read.saved_over(&client, &change)).unwrap();
        let (sent, _) = done.updated.lock()[0].clone();

        assert_eq!(after.dns, Vec::<IpAddr>::new());
        assert_eq!(
            crate::said::taken::<String>(&sent["ipv4"], "method").as_deref(),
            Some("disabled")
        );
        assert!(!sent["ipv4"].contains_key("address-data"));
        assert!(!sent["ipv4"].contains_key("dns"));
        assert!(!sent["ipv4"].contains_key("dns-search"));
    }

    #[test]
    fn a_refusal_is_said_and_changes_nothing() {
        let done = Done::default();
        let (client, _server, ..) = reached(&done);
        let read = block_on(KeptTunnel::read_over(&client, &path())).unwrap();
        let mut change = unchanged(&read);

        change.name = "Studio".to_owned();
        *done.refuses.lock() = Some("no");

        assert!(matches!(
            block_on(read.saved_over(&client, &change)),
            Err(NotDone::NotAllowed)
        ));
        assert!(matches!(
            block_on(read.private_key_over(&client)),
            Err(NotDone::NotAllowed)
        ));
        assert!(done.updated.lock().is_empty());
    }
}
