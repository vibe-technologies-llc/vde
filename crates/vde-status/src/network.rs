use std::{
    ops::ControlFlow,
    sync::mpsc::{Sender, channel},
    thread,
};

use zbus::{
    Connection, MatchRule, ObjectPath, OwnedObjectPath, block_on, message::Type, proxy,
    proxy::CacheProperties,
};

use crate::{patience::Patience, signals::heard};

pub(crate) const MANAGER: &str = "org.freedesktop.NetworkManager";
pub(crate) const MANAGER_AT: &str = "/org/freedesktop/NetworkManager";

const ALL_OF_IT: u32 = 4;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Link {
    #[default]
    Cut,
    Joining,
    Wired,
    Wireless {
        strength: u8,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Radios {
    pub wifi: Option<bool>,
    pub broadband: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Network {
    pub link: Link,
    pub name: String,
    pub reaches_the_internet: bool,
    pub radios: Radios,
}

#[proxy(
    interface = "org.freedesktop.NetworkManager",
    default_service = "org.freedesktop.NetworkManager",
    default_path = "/org/freedesktop/NetworkManager"
)]
trait Manager {
    #[zbus(property)]
    fn state(&self) -> zbus::Result<u32>;

    #[zbus(property)]
    fn connectivity(&self) -> zbus::Result<u32>;

    #[zbus(property)]
    fn primary_connection(&self) -> zbus::Result<OwnedObjectPath>;

    #[zbus(property)]
    fn devices(&self) -> zbus::Result<Vec<OwnedObjectPath>>;

    #[zbus(property)]
    fn wireless_enabled(&self) -> zbus::Result<bool>;

    #[zbus(property)]
    fn wwan_enabled(&self) -> zbus::Result<bool>;
}

#[proxy(
    interface = "org.freedesktop.NetworkManager.Device",
    default_service = "org.freedesktop.NetworkManager"
)]
trait Device {
    #[zbus(property)]
    fn device_type(&self) -> zbus::Result<u32>;

    #[zbus(property)]
    fn ip4_connectivity(&self) -> zbus::Result<u32>;

    #[zbus(property)]
    fn ip6_connectivity(&self) -> zbus::Result<u32>;
}

#[proxy(
    interface = "org.freedesktop.NetworkManager.Connection.Active",
    default_service = "org.freedesktop.NetworkManager"
)]
trait Active {
    #[zbus(property)]
    fn id(&self) -> zbus::Result<String>;

    #[zbus(property, name = "Type")]
    fn kind(&self) -> zbus::Result<String>;

    #[zbus(property)]
    fn specific_object(&self) -> zbus::Result<OwnedObjectPath>;
}

#[proxy(
    interface = "org.freedesktop.NetworkManager.AccessPoint",
    default_service = "org.freedesktop.NetworkManager"
)]
trait AccessPoint {
    #[zbus(property)]
    fn strength(&self) -> zbus::Result<u8>;
}

impl Network {
    pub fn watched(told: impl Fn(Option<Self>) -> bool + Send + 'static) {
        thread::spawn(move || {
            let mut patience = Patience::default();

            loop {
                if follow(&told, &mut patience).is_break() || !told(None) {
                    return;
                }

                thread::sleep(patience.waits());
            }
        });
    }

    async fn read(connection: &Connection) -> zbus::Result<Self> {
        const JOINING: u32 = 40;
        const NOT_LOOKED: u32 = 0;
        const WIRELESS: &str = "802-11-wireless";

        let manager = ManagerProxy::builder(connection)
            .cache_properties(CacheProperties::No)
            .build()
            .await?;
        let primary = manager.primary_connection().await?;
        let radios = Radios::read(connection, &manager).await;

        if is_nothing(&primary) {
            return Ok(Self {
                link: if manager.state().await? == JOINING {
                    Link::Joining
                } else {
                    Link::Cut
                },
                radios,
                ..Self::default()
            });
        }

        let active = ActiveProxy::builder(connection)
            .path(primary)
            .cache_properties(CacheProperties::No)
            .build()
            .await?;
        let point = active.specific_object().await?;

        let link = if active.kind().await? == WIRELESS && !is_nothing(&point) {
            let point = AccessPointProxy::builder(connection)
                .path(point)
                .cache_properties(CacheProperties::No)
                .build()
                .await?;

            Link::Wireless {
                strength: point.strength().await?.min(100),
            }
        } else {
            Link::Wired
        };

        Ok(Self {
            link,
            name: active.id().await?,
            reaches_the_internet: matches!(manager.connectivity().await?, ALL_OF_IT | NOT_LOOKED)
                || a_tunnel_reaches_the_internet(connection, &manager).await,
            radios,
        })
    }
}

impl Radios {
    async fn read(connection: &Connection, manager: &ManagerProxy<'_>) -> Self {
        const OF_THE_AIR: u32 = 2;
        const A_MODEM: u32 = 8;

        let mut kinds = Vec::new();

        for device in manager.devices().await.unwrap_or_default() {
            let builder = DeviceProxy::builder(connection)
                .path(device)
                .cache_properties(CacheProperties::No);
            let Ok(device) = builder.build().await else {
                continue;
            };

            kinds.extend(device.device_type().await.ok());
        }

        Self {
            wifi: match kinds.contains(&OF_THE_AIR) {
                true => manager.wireless_enabled().await.ok(),
                false => None,
            },
            broadband: match kinds.contains(&A_MODEM) {
                true => manager.wwan_enabled().await.ok(),
                false => None,
            },
        }
    }
}

async fn a_tunnel_reaches_the_internet(
    connection: &Connection,
    manager: &ManagerProxy<'_>,
) -> bool {
    const A_WIREGUARD: u32 = 29;

    for device in manager.devices().await.unwrap_or_default() {
        let builder = DeviceProxy::builder(connection)
            .path(device)
            .cache_properties(CacheProperties::No);
        let Ok(device) = builder.build().await else {
            continue;
        };

        if device.device_type().await == Ok(A_WIREGUARD)
            && (device.ip4_connectivity().await == Ok(ALL_OF_IT)
                || device.ip6_connectivity().await == Ok(ALL_OF_IT))
        {
            return true;
        }
    }

    false
}

fn follow(told: &impl Fn(Option<Network>) -> bool, patience: &mut Patience) -> ControlFlow<()> {
    let Ok(connection) = block_on(Connection::system()) else {
        return ControlFlow::Continue(());
    };
    let (says, changes) = channel();

    thread::spawn(move || block_on(listen(&says)));

    loop {
        let network = block_on(Network::read(&connection)).ok();

        if network.is_some() {
            *patience = Patience::default();
        }

        if !told(network) {
            return ControlFlow::Break(());
        }

        if changes.recv().is_err() {
            return ControlFlow::Continue(());
        }

        while changes.try_recv().is_ok() {}
    }
}

pub(crate) async fn listen(says: &Sender<()>) -> zbus::Result<()> {
    let connection = Connection::system().await?;
    let changed = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender(MANAGER)
        .interface("org.freedesktop.DBus.Properties")
        .path_namespace(MANAGER_AT)
        .build()?;

    heard(&connection, MANAGER, changed, || says.send(()).is_ok()).await
}

pub(crate) fn is_nothing(path: &ObjectPath<'_>) -> bool {
    path.as_str() == "/"
}

#[cfg(test)]
mod tests {
    use std::{os::unix::net::UnixStream, thread};

    use zbus::{Connection, Guid, OwnedObjectPath, block_on, connection::Builder, interface};

    use super::{Link, MANAGER_AT, Network, Radios};

    const JOINED_AT: &str = "/org/freedesktop/NetworkManager/ActiveConnection/3";
    const POINT_AT: &str = "/org/freedesktop/NetworkManager/AccessPoint/8";
    const ANTENNA_AT: &str = "/org/freedesktop/NetworkManager/Devices/2";

    #[derive(Clone, Copy)]
    struct Told {
        state: u32,
        connectivity: u32,
        kind: Option<&'static str>,
    }

    struct Joined(&'static str);
    struct Point;
    struct Antenna;

    #[interface(name = "org.freedesktop.NetworkManager")]
    impl Told {
        #[zbus(property)]
        fn state(&self) -> u32 {
            self.state
        }

        #[zbus(property)]
        fn connectivity(&self) -> u32 {
            self.connectivity
        }

        #[zbus(property)]
        fn primary_connection(&self) -> OwnedObjectPath {
            path(self.kind.map_or("/", |_| JOINED_AT))
        }

        #[zbus(property)]
        fn devices(&self) -> Vec<OwnedObjectPath> {
            vec![path(ANTENNA_AT)]
        }

        #[zbus(property)]
        fn wireless_enabled(&self) -> bool {
            true
        }

        #[zbus(property)]
        fn wwan_enabled(&self) -> bool {
            true
        }
    }

    #[interface(name = "org.freedesktop.NetworkManager.Device")]
    impl Antenna {
        #[zbus(property)]
        fn device_type(&self) -> u32 {
            2
        }
    }

    #[interface(name = "org.freedesktop.NetworkManager.Connection.Active")]
    impl Joined {
        #[zbus(property)]
        fn id(&self) -> String {
            "Home".to_owned()
        }

        #[zbus(property, name = "Type")]
        fn kind(&self) -> String {
            self.0.to_owned()
        }

        #[zbus(property)]
        fn specific_object(&self) -> OwnedObjectPath {
            path(if self.0 == "802-11-wireless" {
                POINT_AT
            } else {
                "/"
            })
        }
    }

    #[interface(name = "org.freedesktop.NetworkManager.AccessPoint")]
    impl Point {
        #[zbus(property)]
        fn strength(&self) -> u8 {
            63
        }
    }

    fn path(path: &str) -> OwnedObjectPath {
        OwnedObjectPath::try_from(path).unwrap()
    }

    fn read(told: Told) -> Network {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let server = thread::spawn(move || {
            let served = Builder::unix_stream(theirs)
                .server(Guid::generate())
                .p2p()
                .serve_at(MANAGER_AT, told)
                .serve_at(JOINED_AT, Joined(told.kind.unwrap_or_default()))
                .serve_at(POINT_AT, Point)
                .serve_at(ANTENNA_AT, Antenna);

            block_on(served.build()).unwrap()
        });
        let client: Connection = block_on(Builder::unix_stream(ours).p2p().build()).unwrap();
        let _server = server.join().unwrap();

        block_on(Network::read(&client)).unwrap()
    }

    #[test]
    fn a_wireless_network_is_told_with_its_name_and_strength() {
        let network = read(Told {
            state: 70,
            connectivity: 4,
            kind: Some("802-11-wireless"),
        });

        assert_eq!(
            network,
            Network {
                link: Link::Wireless { strength: 63 },
                name: "Home".to_owned(),
                reaches_the_internet: true,
                radios: Radios {
                    wifi: Some(true),
                    broadband: None,
                },
            }
        );
    }

    #[test]
    fn a_cable_that_leads_nowhere_is_told_apart() {
        let network = read(Told {
            state: 60,
            connectivity: 3,
            kind: Some("802-3-ethernet"),
        });

        assert_eq!(network.link, Link::Wired);
        assert!(!network.reaches_the_internet);
    }

    #[test]
    fn a_machine_that_is_joining_is_told_apart_from_one_that_is_cut_off() {
        let without = |state| {
            read(Told {
                state,
                connectivity: 1,
                kind: None,
            })
            .link
        };

        assert_eq!(without(40), Link::Joining);
        assert_eq!(without(20), Link::Cut);
    }
}
