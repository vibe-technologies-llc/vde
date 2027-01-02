use std::{
    collections::HashMap,
    net::IpAddr,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{RecvTimeoutError, channel},
    },
    thread,
    time::{Duration, Instant},
};

use vde_config::TunnelAppsMode;
use vde_core::Secret;
use zbus::{Connection, ObjectPath, OwnedObjectPath, OwnedVariant, Variant, block_on};

use crate::{
    address::Address,
    blocking::{self, Aside, Block},
    keeper::trusted_networks,
    network::{MANAGER, MANAGER_AT, is_nothing, listen},
    openvpn::{self, OpenVpn, certificates_folder, forget_the_files},
    pins,
    profile::{Addresses, Medium, Saved, address_in, addresses_of, servers_of},
    pulse::Inside,
    said::{Said, taken},
    served::{NotDone, answered, called},
    words,
};

pub(crate) const SETTINGS_AT: &str = "/org/freedesktop/NetworkManager/Settings";
pub(crate) const SETTINGS: &str = "org.freedesktop.NetworkManager.Settings";
pub(crate) const KEPT: &str = "org.freedesktop.NetworkManager.Settings.Connection";
pub(crate) const DEVICE: &str = "org.freedesktop.NetworkManager.Device";
const WIRELESS: &str = "org.freedesktop.NetworkManager.Device.Wireless";
const POINT: &str = "org.freedesktop.NetworkManager.AccessPoint";
pub(crate) const ACTIVE: &str = "org.freedesktop.NetworkManager.Connection.Active";
const VPN_ACTIVE: &str = "org.freedesktop.NetworkManager.VPN.Connection";
const WIRED: &str = "org.freedesktop.NetworkManager.Device.Wired";
const IP4: &str = "org.freedesktop.NetworkManager.IP4Config";
const IP6: &str = "org.freedesktop.NetworkManager.IP6Config";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
pub(crate) const OF_THE_AIR: &str = "802-11-wireless";
const AUTOCONNECT: &str = "autoconnect";
pub(crate) const SECURITY: &str = "802-11-wireless-security";
pub(crate) const ACCOUNT: &str = "802-1x";
const BY_CABLE: &str = "802-3-ethernet";
const ACTIVATING: u32 = 1;
const ACTIVATED: u32 = 2;
const WIREGUARD: &str = "wireguard";

pub(crate) type Settings = HashMap<String, Said>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lock {
    #[default]
    Open,
    Password,
    NewerPassword,
    Account,
    StrongAccount,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Nearby {
    pub name: String,
    pub strength: u8,
    pub lock: Lock,
    pub is_joined: bool,
    pub is_joining: bool,
    pub joins_by_itself: bool,
    pub(crate) ssid: Vec<u8>,
    pub(crate) device: OwnedObjectPath,
    pub(crate) point: OwnedObjectPath,
    kept: Option<OwnedObjectPath>,
    by_cable: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Band {
    Two,
    Five,
    Six,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Security {
    #[default]
    Open,
    Wep,
    Wpa,
    Wpa2,
    Wpa2AndWpa3,
    Wpa3,
    Enterprise,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Through {
    Air {
        strength: u8,
        security: Security,
        band: Option<Band>,
    },
    Cable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InUse {
    pub saved: Saved,
    pub through: Through,
    pub kilobits_a_second: Option<u64>,
    pub v4: Option<IpAddr>,
    pub v6: Option<IpAddr>,
    pub dns: Vec<IpAddr>,
    pub reaches_the_internet: bool,
    pub goes_first: bool,
    device: OwnedObjectPath,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tunnel {
    pub name: String,
    pub is_open: bool,
    pub is_opening: bool,
    pub waits_for_the_person: bool,
    pub is_wireguard: bool,
    pub is_openvpn: bool,
    pub by_itself: bool,
    pub takes_everything: bool,
    pub block: Option<Block>,
    pub last_used: u64,
    pub(crate) uuid: String,
    pub(crate) interface: String,
    pub(crate) inside: Inside,
    pub(crate) dns: Vec<IpAddr>,
    pub(crate) fwmark: u32,
    pub(crate) apps_mode: TunnelAppsMode,
    kept: OwnedObjectPath,
    active: Option<OwnedObjectPath>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Around {
    pub has_an_antenna: bool,
    pub is_on: bool,
    pub in_use: Vec<InUse>,
    pub networks: Vec<Nearby>,
    pub cabled: Vec<Nearby>,
    pub tunnels: Vec<Tunnel>,
    pub saved: Vec<Saved>,
    pub takes_openvpn: bool,
    pub left_over: Vec<LeftOver>,
    pub is_trusted: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeftOver {
    pub name: String,
    pub is_up: bool,
    kept: OwnedObjectPath,
}

#[derive(Debug, thiserror::Error)]
pub enum NotJoined {
    #[error("{}", words::network_unreached())]
    Refused(#[from] zbus::Error),
    #[error("{}", words::network_turned_away(.name))]
    TurnedAway { name: String },
    #[error("{}", words::network_silent(.name))]
    Silent { name: String },
    #[error("{}", words::network_needs_an_account(.name))]
    NeedsAnAccount { name: String },
    #[error("{}", words::network_account_turned_away(.name))]
    AccountTurnedAway { name: String, identity: String },
    #[error("{}", words::network_no_antenna())]
    NoAntenna,
    #[error("{}", words::not_done_not_allowed())]
    NotAllowed,
    #[error("{}", words::network_not_taken(.name))]
    NotTaken {
        name: String,
        #[source]
        source: zbus::Error,
    },
    #[error("{}", words::network_not_activated(.name))]
    NotActivated {
        name: String,
        #[source]
        source: zbus::Error,
    },
    #[error("{}", words::network_not_turned_on(.name))]
    NotTurnedOn { name: String },
    #[error("{}", words::network_not_left(.name))]
    NotLeft { name: String },
    #[error("{}", words::network_not_forgotten(.name))]
    NotForgotten { name: String },
}

struct Used {
    kept: OwnedObjectPath,
    active: OwnedObjectPath,
    said: Said,
}

pub(crate) struct Kept {
    pub(crate) path: OwnedObjectPath,
    pub(crate) name: String,
    pub(crate) kind: String,
    pub(crate) ssid: Vec<u8>,
    pub(crate) interface: String,
    account: Option<String>,
    pub(crate) uuid: String,
    pub(crate) data: HashMap<String, String>,
    pub(crate) takes_everything: bool,
    inside: Inside,
    dns: Vec<IpAddr>,
    fwmark: u32,
    apps_mode: TunnelAppsMode,
    last_used: u64,
    has_a_password: bool,
    is_openvpn: bool,
    pub(crate) joins_by_itself: bool,
}

impl Lock {
    const fn of(flags: u32, older: u32, newer: u32) -> Self {
        const IS_PRIVATE: u32 = 0x1;
        const PASSWORD: u32 = 0x100;
        const ACCOUNT: u32 = 0x200;
        const NEWER_PASSWORD: u32 = 0x400;
        const ONLY_HIDDEN: u32 = 0x800;
        const STRONG_ACCOUNT: u32 = 0x2000;

        let ways = older | newer;

        if ways & PASSWORD != 0 {
            Self::Password
        } else if ways & NEWER_PASSWORD != 0 {
            Self::NewerPassword
        } else if ways & ACCOUNT != 0 {
            Self::Account
        } else if ways & STRONG_ACCOUNT != 0 {
            Self::StrongAccount
        } else if ways & !ONLY_HIDDEN == 0 && (flags & IS_PRIVATE == 0 || ways != 0) {
            Self::Open
        } else {
            Self::Other
        }
    }

    const fn way(self) -> Option<&'static str> {
        match self {
            Self::Password => Some("wpa-psk"),
            Self::NewerPassword => Some("sae"),
            Self::Open | Self::Account | Self::StrongAccount | Self::Other => None,
        }
    }
}

impl Band {
    const fn of(megahertz: u32) -> Option<Self> {
        match megahertz {
            2_400..=2_500 => Some(Self::Two),
            4_900..=5_924 => Some(Self::Five),
            5_925..=7_125 => Some(Self::Six),
            _ => None,
        }
    }
}

impl InUse {
    pub fn unknown(name: impl Into<String>, through: Through) -> Self {
        let medium = match through {
            Through::Air { .. } => Medium::Wireless,
            Through::Cable => Medium::Wired,
        };

        Self {
            saved: Saved::unknown(name, medium, true),
            through,
            kilobits_a_second: None,
            v4: None,
            v6: None,
            dns: Vec::new(),
            reaches_the_internet: true,
            goes_first: false,
            device: OwnedObjectPath::default(),
        }
    }

    pub fn leave(self, ended: impl FnOnce(Result<(), NotJoined>) + Send + 'static) {
        leave(self.device, self.saved.name, ended);
    }

    async fn read(connection: &Connection, active: &Said, saved: &Saved) -> Option<Self> {
        const IS_JOINED: u32 = 2;

        let flag = |key| taken::<bool>(active, key).unwrap_or(false);
        let is_joined = taken::<u32>(active, "State") == Some(IS_JOINED);
        let device = taken::<Vec<OwnedObjectPath>>(active, "Devices")?
            .into_iter()
            .next()
            .filter(|_| is_joined)?;
        let about = said_of(connection, &device, DEVICE)
            .await
            .unwrap_or_default();

        let (through, kilobits_a_second) = match saved.medium {
            Medium::Wireless => {
                let air = said_of(connection, &device, WIRELESS)
                    .await
                    .unwrap_or_default();
                let point = taken::<OwnedObjectPath>(&air, "ActiveAccessPoint")?;
                let point = said_of(connection, &point, POINT).await.unwrap_or_default();
                let speed = taken::<u32>(&air, "Bitrate").map(u64::from);

                (Through::over_the_air(&point), speed)
            }

            Medium::Wired => {
                const KILOBITS: u64 = 1_000;

                let cable = said_of(connection, &device, WIRED)
                    .await
                    .unwrap_or_default();
                let speed = taken::<u32>(&cable, "Speed");

                (
                    Through::Cable,
                    speed.map(|megabits| u64::from(megabits) * KILOBITS),
                )
            }
        };
        let (v4, mut dns) = addresses_in_use(connection, active, ("Ip4Config", IP4)).await;
        let (v6, more_dns) = addresses_in_use(connection, active, ("Ip6Config", IP6)).await;

        dns.extend(more_dns);

        Some(Self {
            saved: saved.clone(),
            through,
            kilobits_a_second: kilobits_a_second.filter(|speed| *speed > 0),
            v4,
            v6,
            dns,
            reaches_the_internet: reaches_the_internet(&about),
            goes_first: flag("Default") || flag("Default6"),
            device,
        })
    }
}

impl Security {
    const fn of(flags: u32, older: u32, newer: u32) -> Self {
        const SAE: u32 = 0x400;

        match Lock::of(flags, older, newer) {
            Lock::Open => Self::Open,
            Lock::NewerPassword => Self::Wpa3,
            Lock::Password if newer & SAE != 0 => Self::Wpa2AndWpa3,
            Lock::Password if newer != 0 => Self::Wpa2,
            Lock::Password => Self::Wpa,
            Lock::Account | Lock::StrongAccount => Self::Enterprise,
            Lock::Other => Self::Wep,
        }
    }
}

impl Through {
    fn over_the_air(point: &Said) -> Self {
        let number = |key| taken::<u32>(point, key).unwrap_or(0);

        Self::Air {
            strength: taken::<u8>(point, "Strength").unwrap_or(0).min(100),
            security: Security::of(number("Flags"), number("WpaFlags"), number("RsnFlags")),
            band: Band::of(number("Frequency")),
        }
    }
}

impl Nearby {
    pub fn unknown(name: impl Into<String>, strength: u8, lock: Lock) -> Self {
        let name = name.into();

        Self {
            ssid: name.clone().into_bytes(),
            name,
            strength,
            lock,
            is_joined: false,
            is_joining: false,
            joins_by_itself: true,
            device: OwnedObjectPath::default(),
            point: OwnedObjectPath::default(),
            kept: None,
            by_cable: false,
        }
    }

    pub fn known(name: impl Into<String>, strength: u8, lock: Lock) -> Self {
        Self {
            kept: Some(OwnedObjectPath::default()),
            ..Self::unknown(name, strength, lock)
        }
    }

    pub fn by_cable(name: impl Into<String>) -> Self {
        Self::cabled_at(
            name.into(),
            OwnedObjectPath::default(),
            OwnedObjectPath::default(),
        )
    }

    fn cabled_at(name: String, kept: OwnedObjectPath, device: OwnedObjectPath) -> Self {
        Self {
            kept: Some(kept),
            device,
            by_cable: true,
            ..Self::unknown(name, 0, Lock::Account)
        }
    }

    pub const fn is_by_cable(&self) -> bool {
        self.by_cable
    }

    pub const fn is_known(&self) -> bool {
        self.kept.is_some()
    }

    pub const fn needs_a_certificate(&self) -> bool {
        matches!(self.lock, Lock::StrongAccount) && !self.is_known()
    }

    pub fn join(
        self,
        password: Option<Secret>,
        ended: impl FnOnce(Result<(), NotJoined>) + Send + 'static,
    ) {
        thread::spawn(move || {
            ended(block_on(async {
                let connection = Connection::system().await?;

                self.joined_over(&connection, password).await
            }));
        });
    }

    pub fn leave(self, ended: impl FnOnce(Result<(), NotJoined>) + Send + 'static) {
        leave(self.device, self.name, ended);
    }

    pub fn forget(self, ended: impl FnOnce(Result<(), NotJoined>) + Send + 'static) {
        thread::spawn(move || {
            ended(block_on(async {
                let connection = Connection::system().await?;

                self.forgotten_over(&connection).await
            }));
        });
    }

    async fn forgotten_over(&self, connection: &Connection) -> Result<(), NotJoined> {
        let Some(kept) = &self.kept else {
            return Ok(());
        };

        called(connection, (MANAGER, kept.as_str(), KEPT), "Delete", &())
            .await
            .map_err(|why| {
                refused(why, |_| NotJoined::NotForgotten {
                    name: self.name.clone(),
                })
            })
    }

    async fn joined_over(
        &self,
        connection: &Connection,
        password: Option<Secret>,
    ) -> Result<(), NotJoined> {
        let Some(kept) = &self.kept else {
            return self.added_over(connection, password).await;
        };

        if let Some(password) = password {
            self.renewed_over(connection, kept, password).await?;
        }

        let Some(active) = self.activate(connection, kept).await? else {
            return Ok(());
        };

        match awaited(connection, &active, &self.name).await {
            Err(NotJoined::TurnedAway { name }) => {
                let settings = settings_at(connection, kept).await.unwrap_or_default();

                Err(match account_in(&settings) {
                    Some(identity) => NotJoined::AccountTurnedAway { name, identity },
                    None => NotJoined::TurnedAway { name },
                })
            }

            done => done,
        }
    }

    async fn renewed_over(
        &self,
        connection: &Connection,
        kept: &OwnedObjectPath,
        password: Secret,
    ) -> Result<(), NotJoined> {
        let mut settings = settings_at(connection, kept).await?;

        let is_of_an_account = account_in(&settings).is_some();

        if !is_of_an_account
            && (is_enterprise(&settings)
                || matches!(self.lock, Lock::Account | Lock::StrongAccount | Lock::Other))
        {
            return Err(NotJoined::NeedsAnAccount {
                name: self.name.clone(),
            });
        }

        let (group, key) = if is_of_an_account {
            (ACCOUNT, "password")
        } else {
            (SECURITY, "psk")
        };
        let group = settings.entry(group.to_owned()).or_default();

        if !is_of_an_account {
            let keeps_way = taken::<String>(group, "key-mgmt")
                .is_some_and(|way| matches!(way.as_str(), "wpa-psk" | "sae"));

            if !keeps_way && let Some(way) = self.lock.way() {
                group.insert(
                    "key-mgmt".to_owned(),
                    OwnedVariant::try_from(Variant::from(way))?,
                );
            }
        }

        group.insert(
            key.to_owned(),
            OwnedVariant::try_from(Variant::from(password.reveal()))?,
        );
        group.remove(&format!("{key}-flags"));

        if let Some(about) = settings.get_mut("connection") {
            if self.joins_by_itself {
                about.remove(AUTOCONNECT);
            } else {
                about.insert(AUTOCONNECT.to_owned(), OwnedVariant::from(false));
            }
        }

        let updated = called(
            connection,
            (MANAGER, kept.as_str(), KEPT),
            "Update",
            &(&settings,),
        )
        .await;

        drop(settings);
        drop(password);
        updated.map_err(|why| not_joined(why, &self.name))
    }

    async fn added_over(
        &self,
        connection: &Connection,
        password: Option<Secret>,
    ) -> Result<(), NotJoined> {
        let mut settings: HashMap<&str, HashMap<&str, Variant<'_>>> = HashMap::new();

        if let (Some(way), Some(password)) = (self.lock.way(), &password) {
            settings.insert(
                SECURITY,
                HashMap::from([
                    ("key-mgmt", Variant::from(way)),
                    ("psk", Variant::from(password.reveal())),
                ]),
            );
        }

        if !self.joins_by_itself {
            settings.insert(
                "connection",
                HashMap::from([(AUTOCONNECT, Variant::from(false))]),
            );
        }

        let added = joined_anew(
            connection,
            &settings,
            (&self.device, &self.point),
            &self.name,
        )
        .await;

        drop(settings);
        drop(password);
        added
    }

    async fn activate(
        &self,
        connection: &Connection,
        kept: &OwnedObjectPath,
    ) -> Result<Option<OwnedObjectPath>, NotJoined> {
        answered(
            connection,
            (MANAGER, MANAGER_AT, MANAGER),
            "ActivateConnection",
            &(kept, &self.device, &self.point),
        )
        .await
        .map_err(|why| {
            refused(why, |source| NotJoined::NotActivated {
                name: self.name.clone(),
                source,
            })
        })
    }
}

impl Tunnel {
    pub fn unknown(name: impl Into<String>) -> Self {
        Self::kept_at(name.into(), OwnedObjectPath::default())
    }

    pub(crate) fn kept_at(name: String, kept: OwnedObjectPath) -> Self {
        Self {
            name,
            is_open: false,
            is_opening: false,
            waits_for_the_person: false,
            is_wireguard: false,
            is_openvpn: false,
            by_itself: false,
            takes_everything: false,
            block: None,
            last_used: 0,
            uuid: String::new(),
            interface: String::new(),
            inside: Inside::default(),
            dns: Vec::new(),
            fwmark: 0,
            apps_mode: TunnelAppsMode::All,
            kept,
            active: None,
        }
    }

    pub fn uuid(&self) -> &str {
        &self.uuid
    }

    pub const fn apps_mode(&self) -> TunnelAppsMode {
        self.apps_mode
    }

    pub(crate) const fn kept(&self) -> &OwnedObjectPath {
        &self.kept
    }

    pub fn is_the_same(&self, other: &Self) -> bool {
        self.kept == other.kept
            && (self.name == other.name || self.kept != OwnedObjectPath::default())
    }

    pub fn is_turned_on(&self) -> bool {
        self.active.is_some() || self.is_blocking()
    }

    pub fn is_blocking(&self) -> bool {
        self.block.as_ref().is_some_and(|block| block.is_up)
    }

    pub fn stands_aside(&self) -> Option<Aside> {
        self.block.as_ref()?.stands_aside
    }

    pub fn is_heard_to_be(&mut self, is_open: bool) {
        self.is_open = is_open;
        self.is_opening = false;
        self.waits_for_the_person = false;

        if !is_open {
            self.active = None;
        }

        if let Some(block) = &mut self.block {
            block.is_up = is_open;
            block.stands_aside = None;
        }
    }

    pub fn open_or_close(self, ended: impl FnOnce(Result<(), NotJoined>) + Send + 'static) {
        thread::spawn(move || {
            ended(block_on(async {
                let connection = Connection::system().await?;

                self.turned_over(&connection).await
            }));
        });
    }

    pub fn remove(self, told: impl FnOnce(Result<(), NotDone>) + Send + 'static) {
        thread::spawn(move || {
            told(block_on(async {
                let connection = Connection::system().await?;

                self.removed_over(&connection).await
            }));
        });
    }

    pub fn turn_on(self, ended: impl FnOnce(Result<(), NotJoined>) + Send + 'static) {
        thread::spawn(move || {
            ended(block_on(async {
                let connection = Connection::system().await?;

                self.opened_over(&connection).await
            }));
        });
    }

    pub fn look_up_the_server_again(
        self,
        ended: impl FnOnce(Result<(), NotJoined>) + Send + 'static,
    ) {
        thread::spawn(move || {
            ended(block_on(async {
                let connection = Connection::system().await?;

                self.closed_over(&connection).await?;

                let closed = Self {
                    active: None,
                    block: self.block.clone().map(|block| Block {
                        is_up: false,
                        ..block
                    }),
                    ..self
                };

                closed.opened_over(&connection).await
            }));
        });
    }

    pub const fn is_on(&self) -> bool {
        self.is_open || matches!(&self.block, Some(block) if block.is_up)
    }

    async fn turned_over(&self, connection: &Connection) -> Result<(), NotJoined> {
        if self.is_turned_on() {
            self.closed_over(connection).await
        } else {
            self.opened_over(connection).await
        }
    }

    pub(crate) async fn opened_over(&self, connection: &Connection) -> Result<(), NotJoined> {
        if self.takes_everything {
            let others = tunnels(connection).await?;
            let in_the_way = others.iter().filter(|other| {
                other.takes_everything && other.is_turned_on() && other.kept != self.kept
            });

            for other in in_the_way {
                other.closed_over(connection).await?;
            }
        }

        let raised = match self.block.as_ref().filter(|block| !block.is_up) {
            Some(block) => {
                pins::renewed(connection, &self.kept).await;
                Some(self.activated(connection, &block.kept).await?)
            }

            None => None,
        };
        let opened = self.activated(connection, &self.kept).await;

        if let (Err(_), Some(Some(guard))) = (&opened, &raised) {
            let _ = self.deactivated(connection, guard).await;
        }

        opened.map(|_| ())
    }

    pub(crate) async fn closed_over(&self, connection: &Connection) -> Result<(), NotJoined> {
        let guard = self
            .block
            .iter()
            .filter(|block| block.is_up)
            .filter_map(|block| block.active.as_ref());
        let mut closed = Ok(());

        for active in guard.chain(&self.active) {
            closed = closed.and(self.deactivated(connection, active).await);
        }

        closed
    }

    pub(crate) async fn left_alone_over(&self, connection: &Connection) -> Result<(), NotJoined> {
        match &self.active {
            Some(active) => self.deactivated(connection, active).await,
            None => Ok(()),
        }
    }

    #[cfg(test)]
    pub(crate) fn is_turned(&mut self, is_open: bool) {
        self.is_open = is_open;
        self.active = is_open.then(OwnedObjectPath::default);
    }

    async fn deactivated(
        &self,
        connection: &Connection,
        active: &OwnedObjectPath,
    ) -> Result<(), NotJoined> {
        called(
            connection,
            (MANAGER, MANAGER_AT, MANAGER),
            "DeactivateConnection",
            &(active,),
        )
        .await
        .map_err(|why| {
            refused(why, |_| NotJoined::NotLeft {
                name: self.name.clone(),
            })
        })
    }

    async fn activated(
        &self,
        connection: &Connection,
        kept: &OwnedObjectPath,
    ) -> Result<Option<OwnedObjectPath>, NotJoined> {
        let nowhere = ObjectPath::try_from("/")?;
        let turned_on = answered::<_, OwnedObjectPath>(
            connection,
            (MANAGER, MANAGER_AT, MANAGER),
            "ActivateConnection",
            &(kept, &nowhere, &nowhere),
        )
        .await
        .map_err(|why| {
            refused(why, |_| NotJoined::NotTurnedOn {
                name: self.name.clone(),
            })
        })?;
        let Some(active) = turned_on else {
            return Ok(None);
        };

        awaited(connection, &active, &self.name)
            .await
            .map_err(|why| match why {
                NotJoined::TurnedAway { name } | NotJoined::Silent { name } => {
                    NotJoined::NotTurnedOn { name }
                }

                why => why,
            })?;

        Ok(Some(active))
    }

    pub(crate) async fn removed_over(&self, connection: &Connection) -> Result<(), NotDone> {
        self.removed_with(connection, certificates_folder().as_deref())
            .await
    }

    async fn removed_with(
        &self,
        connection: &Connection,
        folder: Option<&Path>,
    ) -> Result<(), NotDone> {
        let named = certificates_named(connection, &self.kept).await;

        if let Some(block) = &self.block {
            called(
                connection,
                (MANAGER, block.kept.as_str(), KEPT),
                "Delete",
                &(),
            )
            .await?;
        }

        called(
            connection,
            (MANAGER, self.kept.as_str(), KEPT),
            "Delete",
            &(),
        )
        .await?;

        if let Some(folder) = folder {
            forget_the_files(folder, named.iter());
        }

        Ok(())
    }
}

impl Around {
    pub fn watched(looks: Arc<AtomicBool>, told: impl Fn(Option<Self>) -> bool + Send + 'static) {
        const LOOKS_EVERY: Duration = Duration::from_secs(12);
        const AT_REST: Duration = Duration::from_millis(250);

        thread::spawn(move || {
            let Ok(connection) = block_on(Connection::system()) else {
                told(None);
                return;
            };
            let (says, changes) = channel();
            let mut looked = None::<Instant>;

            thread::spawn(move || block_on(listen(&says)));

            loop {
                let around = block_on(Self::read(&connection)).ok().map(|around| Self {
                    is_trusted: around.is_where_it_is_trusted(&trusted_networks()),
                    ..around
                });

                if !told(around) {
                    return;
                }

                if looks.load(Ordering::Relaxed)
                    && looked.is_none_or(|at| at.elapsed() >= LOOKS_EVERY)
                {
                    let _ = block_on(look_again(&connection));

                    looked = Some(Instant::now());
                }

                match changes.recv_timeout(LOOKS_EVERY) {
                    Ok(()) => thread::sleep(AT_REST),
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return,
                }

                while changes.try_recv().is_ok() {}
            }
        });
    }

    pub fn turn(is_on: bool, told: impl FnOnce(Result<(), NotDone>) + Send + 'static) {
        set_the_manager(("WirelessEnabled", "WirelessHardwareEnabled"), is_on, told);
    }

    pub fn turn_broadband(is_on: bool, told: impl FnOnce(Result<(), NotDone>) + Send + 'static) {
        set_the_manager(("WwanEnabled", "WwanHardwareEnabled"), is_on, told);
    }

    pub(crate) async fn read(connection: &Connection) -> zbus::Result<Self> {
        const JOINING: u32 = 40;
        const JOINED: u32 = 100;

        let manager = said_of(connection, MANAGER_AT, MANAGER).await?;
        let kept = kept(connection).await?;
        let used = used(connection, &manager).await;

        let tunnels = tunnels_of(connection, &kept, &used).await;
        let is_blocking = tunnels.iter().any(Tunnel::is_blocking);

        let mut saved: Vec<Saved> = kept
            .iter()
            .filter_map(|kept| {
                let medium = match kept.kind.as_str() {
                    OF_THE_AIR => Medium::Wireless,
                    BY_CABLE => Medium::Wired,
                    _ => return None,
                };

                Some(Saved {
                    name: kept.name.clone(),
                    medium,
                    is_active: used
                        .iter()
                        .any(|used| used.kept == kept.path && used.state() == Some(ACTIVATED)),
                    uuid: kept.uuid.clone(),
                    can_be_trusted: kept.kind == BY_CABLE || kept.has_a_password,
                    kept: kept.path.clone(),
                })
            })
            .collect();

        saved.sort_by_cached_key(|saved| (!saved.is_active, saved.name.to_lowercase()));

        let mut in_use = Vec::new();

        for used in &used {
            if let Some(saved) = saved.iter().find(|saved| saved.kept == used.kept) {
                in_use.extend(InUse::read(connection, &used.said, saved).await);
            }
        }

        for used in &mut in_use {
            used.reaches_the_internet |= is_blocking;
        }

        in_use.sort_by_key(|used| !used.goes_first);

        let mut networks: Vec<Nearby> = Vec::new();
        let antennas = antennas(connection, &manager).await;

        for device in &antennas {
            let stands = said_of(connection, device, DEVICE)
                .await
                .ok()
                .and_then(|device| taken::<u32>(&device, "State"));
            let said = said_of(connection, device, WIRELESS).await?;
            let joined = taken::<OwnedObjectPath>(&said, "ActiveAccessPoint")
                .filter(|point| !is_nothing(point));

            for point in paths(&said, "AccessPoints") {
                let Ok(told) = said_of(connection, &point, POINT).await else {
                    continue;
                };
                let is_the_point = joined.as_ref() == Some(&point);

                if let Some(nearby) = nearby(&told, (device, point), &kept) {
                    networks.push(Nearby {
                        is_joined: is_the_point && stands.is_none_or(|stands| stands == JOINED),
                        is_joining: is_the_point
                            && stands.is_some_and(|stands| (JOINING..JOINED).contains(&stands)),
                        ..nearby
                    });
                }
            }
        }

        Ok(Self {
            is_trusted: false,
            has_an_antenna: !antennas.is_empty(),
            is_on: taken(&manager, "WirelessEnabled").unwrap_or(false),
            in_use,
            networks: strongest_of_each(networks),
            cabled: cabled(connection, &manager, &kept).await,
            left_over: guards_without_a_tunnel(&kept, &used),
            tunnels,
            saved,
            takes_openvpn: OpenVpn::is_installed(),
        })
    }

    pub fn is_where_it_is_trusted(&self, trusted: &[String]) -> bool {
        !self.in_use.is_empty()
            && self
                .in_use
                .iter()
                .all(|used| trusted.contains(&used.saved.uuid))
    }
}

impl LeftOver {
    pub fn unknown(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            is_up: true,
            kept: OwnedObjectPath::default(),
        }
    }

    pub fn remove(self, told: impl FnOnce(Result<(), NotDone>) + Send + 'static) {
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
}

impl Used {
    fn state(&self) -> Option<u32> {
        state_of(&self.said)
    }

    fn is_on_its_way_or_there(&self) -> bool {
        matches!(self.state(), Some(ACTIVATING | ACTIVATED))
    }
}

async fn used(connection: &Connection, manager: &Said) -> Vec<Used> {
    let mut used = Vec::new();

    for active in paths(manager, "ActiveConnections") {
        let said = said_of(connection, &active, ACTIVE)
            .await
            .unwrap_or_default();

        if let Some(kept) = taken::<OwnedObjectPath>(&said, "Connection") {
            used.push(Used { kept, active, said });
        }
    }

    used
}

pub(crate) async fn tunnels(connection: &Connection) -> zbus::Result<Vec<Tunnel>> {
    let manager = said_of(connection, MANAGER_AT, MANAGER).await?;
    let kept = kept(connection).await?;
    let used = used(connection, &manager).await;

    Ok(tunnels_of(connection, &kept, &used).await)
}

async fn tunnels_of(connection: &Connection, kept: &[Kept], used: &[Used]) -> Vec<Tunnel> {
    let mut tunnels = Vec::new();

    for of in kept {
        if matches!(of.kind.as_str(), "vpn" | WIREGUARD) {
            let used_now = used.iter().find(|used| used.kept == of.path);
            let tunnel = tunnel(connection, of, used_now).await;

            tunnels.push(Tunnel {
                block: block(&of.uuid, kept, used),
                ..tunnel
            });
        }
    }

    tunnels
}

fn block(tunnel: &str, kept: &[Kept], used: &[Used]) -> Option<Block> {
    let of_it = |key: &str| {
        kept.iter().find(|kept| {
            !tunnel.is_empty() && kept.data.get(key).is_some_and(|uuid| uuid == tunnel)
        })
    };
    let now = |kept: &Kept| {
        used.iter()
            .find(|used| used.kept == kept.path && used.is_on_its_way_or_there())
    };

    let guard = of_it(blocking::BLOCKS_FOR)?;
    let active = now(guard).map(|used| used.active.clone());
    let stands_aside = of_it(blocking::STANDS_ASIDE_FOR)
        .filter(|aside| now(aside).is_some())
        .and_then(|aside| aside.data.get(blocking::WHY))
        .and_then(|why| Aside::named(why));

    Some(Block {
        is_up: active.is_some(),
        lets_the_house_through: blocking::lets_the_house_through(&guard.data),
        stands_aside,
        kept: guard.path.clone(),
        active,
    })
}

fn guards_without_a_tunnel(kept: &[Kept], used: &[Used]) -> Vec<LeftOver> {
    kept.iter()
        .filter(|guard| {
            guard
                .data
                .get(blocking::BLOCKS_FOR)
                .is_some_and(|tunnel| kept.iter().all(|kept| kept.uuid != *tunnel))
        })
        .map(|guard| LeftOver {
            name: guard.name.clone(),
            is_up: used
                .iter()
                .any(|used| used.kept == guard.path && used.is_on_its_way_or_there()),
            kept: guard.path.clone(),
        })
        .collect()
}

fn leave(
    device: OwnedObjectPath,
    name: String,
    ended: impl FnOnce(Result<(), NotJoined>) + Send + 'static,
) {
    thread::spawn(move || {
        ended(block_on(async {
            let connection = Connection::system().await?;

            left_over(&connection, &device, &name).await
        }));
    });
}

async fn left_over(
    connection: &Connection,
    device: &OwnedObjectPath,
    name: &str,
) -> Result<(), NotJoined> {
    called(
        connection,
        (MANAGER, device.as_str(), DEVICE),
        "Disconnect",
        &(),
    )
    .await
    .map_err(|why| {
        refused(why, |_| NotJoined::NotLeft {
            name: name.to_owned(),
        })
    })
}

fn state_of(active: &Said) -> Option<u32> {
    taken(active, "State")
}

async fn tunnel(connection: &Connection, kept: &Kept, used: Option<&Used>) -> Tunnel {
    let state = used.and_then(Used::state);
    let waits_for_the_person = match used {
        Some(used) if state == Some(ACTIVATING) => {
            waits_for_the_person(connection, &used.active, &used.said).await
        }

        _ => false,
    };

    Tunnel {
        name: kept.name.clone(),
        is_open: state == Some(ACTIVATED),
        is_opening: state == Some(ACTIVATING),
        waits_for_the_person,
        is_wireguard: kept.kind == WIREGUARD,
        is_openvpn: kept.is_openvpn,
        by_itself: kept.joins_by_itself,
        takes_everything: kept.takes_everything,
        block: None,
        last_used: kept.last_used,
        uuid: kept.uuid.clone(),
        interface: kept.interface.clone(),
        inside: kept.inside.clone(),
        dns: kept.dns.clone(),
        fwmark: kept.fwmark,
        apps_mode: kept.apps_mode,
        kept: kept.path.clone(),
        active: used
            .filter(|used| used.is_on_its_way_or_there())
            .map(|used| used.active.clone()),
    }
}

fn reaches_the_internet(device: &Said) -> bool {
    const NOT_LOOKED: u32 = 0;
    const ALL_OF_IT: u32 = 4;

    let known: Vec<u32> = ["Ip4Connectivity", "Ip6Connectivity"]
        .into_iter()
        .filter_map(|key| taken::<u32>(device, key))
        .filter(|reached| *reached != NOT_LOOKED)
        .collect();

    known.is_empty() || known.contains(&ALL_OF_IT)
}

async fn addresses_in_use(
    connection: &Connection,
    active: &Said,
    (key, of): (&str, &str),
) -> (Option<IpAddr>, Vec<IpAddr>) {
    let Some(path) = taken::<OwnedObjectPath>(active, key).filter(|path| !is_nothing(path)) else {
        return (None, Vec::new());
    };
    let said = said_of(connection, &path, of).await.unwrap_or_default();

    let all = |key: &str| -> Vec<IpAddr> {
        taken::<Addresses>(&said, key)
            .unwrap_or_default()
            .iter()
            .filter_map(|entry| taken::<String>(entry, "address")?.parse().ok())
            .collect()
    };
    let addresses = all("AddressData");
    let own = addresses
        .iter()
        .find(|address| !is_of_the_link_alone(**address))
        .or(addresses.first())
        .copied();

    let mut servers = all("NameserverData");

    if of == IP6 {
        let written = taken::<Vec<Vec<u8>>>(&said, "Nameservers").unwrap_or_default();

        servers.extend(
            written
                .into_iter()
                .filter_map(|bytes| <[u8; 16]>::try_from(bytes).ok().map(IpAddr::from)),
        );
    }

    (own, servers)
}

const fn is_of_the_link_alone(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => address.is_link_local(),
        IpAddr::V6(address) => address.is_unicast_link_local(),
    }
}

fn set_the_manager(
    of: (&'static str, &'static str),
    is_on: bool,
    told: impl FnOnce(Result<(), NotDone>) + Send + 'static,
) {
    thread::spawn(move || {
        told(block_on(async {
            let connection = Connection::system().await?;

            set_over(&connection, of, is_on).await
        }));
    });
}

async fn set_over(
    connection: &Connection,
    (property, switch): (&str, &str),
    is_on: bool,
) -> Result<(), NotDone> {
    let manager = said_of(connection, MANAGER_AT, MANAGER).await?;

    if is_on && taken::<bool>(&manager, switch) == Some(false) {
        return Err(NotDone::SwitchedOffOutside);
    }

    called(
        connection,
        (MANAGER, MANAGER_AT, PROPERTIES),
        "Set",
        &(MANAGER, property, Variant::from(is_on)),
    )
    .await
}

fn nearby(
    told: &Said,
    (device, point): (&OwnedObjectPath, OwnedObjectPath),
    kept: &[Kept],
) -> Option<Nearby> {
    let ssid: Vec<u8> = taken(told, "Ssid")?;
    let saved = kept
        .iter()
        .find(|kept| kept.kind == OF_THE_AIR && kept.ssid == ssid);
    let number = |key| taken::<u32>(told, key).unwrap_or(0);

    if ssid.iter().all(|byte| *byte == 0) {
        return None;
    }

    Some(Nearby {
        name: String::from_utf8_lossy(&ssid).into_owned(),
        strength: taken::<u8>(told, "Strength").unwrap_or(0).min(100),
        lock: Lock::of(number("Flags"), number("WpaFlags"), number("RsnFlags")),
        is_joined: false,
        is_joining: false,
        joins_by_itself: saved.is_none_or(|saved| saved.joins_by_itself),
        device: device.clone(),
        point,
        kept: saved.map(|saved| saved.path.clone()),
        ssid,
        by_cable: false,
    })
}

async fn cabled(connection: &Connection, manager: &Said, kept: &[Kept]) -> Vec<Nearby> {
    const BY_WIRE: u32 = 1;
    const HAS_A_CABLE: u32 = 30;
    const JOINED: u32 = 100;

    let with_an_account: Vec<&Kept> = kept
        .iter()
        .filter(|kept| kept.kind == BY_CABLE && kept.account.is_some())
        .collect();
    let mut cabled: Vec<Nearby> = Vec::new();

    if with_an_account.is_empty() {
        return cabled;
    }

    for device in paths(manager, "Devices") {
        let said = said_of(connection, &device, DEVICE)
            .await
            .unwrap_or_default();
        let state = taken::<u32>(&said, "State").unwrap_or(0);

        if taken::<u32>(&said, "DeviceType") != Some(BY_WIRE)
            || state < HAS_A_CABLE
            || state == JOINED
        {
            continue;
        }

        let interface = taken::<String>(&said, "Interface").unwrap_or_default();

        for kept in &with_an_account {
            let is_for_here = kept.interface.is_empty() || kept.interface == interface;
            let is_listed = cabled
                .iter()
                .any(|nearby| nearby.kept.as_ref() == Some(&kept.path));

            if is_for_here && !is_listed {
                cabled.push(Nearby::cabled_at(
                    kept.name.clone(),
                    kept.path.clone(),
                    device.clone(),
                ));
            }
        }
    }

    cabled
}

fn strongest_of_each(mut networks: Vec<Nearby>) -> Vec<Nearby> {
    networks.sort_by_key(|nearby| {
        let is_in_use = nearby.is_joined || nearby.is_joining;

        (!is_in_use, u8::MAX - nearby.strength)
    });

    let mut seen: Vec<Vec<u8>> = Vec::new();

    networks.retain(|nearby| {
        let is_new = !seen.contains(&nearby.ssid);

        if is_new {
            seen.push(nearby.ssid.clone());
        }

        is_new
    });
    networks.sort_by_key(|nearby| {
        (
            !nearby.is_joined,
            !nearby.is_known(),
            u8::MAX - nearby.strength,
        )
    });
    networks
}

pub(crate) async fn antennas(connection: &Connection, manager: &Said) -> Vec<OwnedObjectPath> {
    const OF_THE_AIR: u32 = 2;

    let mut antennas = Vec::new();

    for device in paths(manager, "Devices") {
        let said = said_of(connection, &device, DEVICE)
            .await
            .unwrap_or_default();

        if taken::<u32>(&said, "DeviceType") == Some(OF_THE_AIR) {
            antennas.push(device);
        }
    }

    antennas
}

async fn look_again(connection: &Connection) -> zbus::Result<()> {
    let manager = said_of(connection, MANAGER_AT, MANAGER).await?;

    for device in antennas(connection, &manager).await {
        let nothing: HashMap<&str, Variant<'_>> = HashMap::new();

        connection
            .call_method(
                Some(MANAGER),
                &device,
                Some(WIRELESS),
                "RequestScan",
                &(nothing,),
            )
            .await?;
    }

    Ok(())
}

pub(crate) async fn kept(connection: &Connection) -> zbus::Result<Vec<Kept>> {
    let listed: Vec<OwnedObjectPath> = connection
        .call_method(
            Some(MANAGER),
            SETTINGS_AT,
            Some(SETTINGS),
            "ListConnections",
            &(),
        )
        .await?
        .body()
        .deserialize()?;
    let mut all = Vec::new();

    for path in listed {
        let Ok(told) = connection
            .call_method(Some(MANAGER), &path, Some(KEPT), "GetSettings", &())
            .await
        else {
            continue;
        };
        let settings: Settings = told.body().deserialize()?;
        let Some(about) = settings.get("connection") else {
            continue;
        };

        let (own, dns) = own_and_dns(&settings);
        let allowed = allowed_in(&settings);
        let fwmark = settings
            .get(WIREGUARD)
            .and_then(|tunnel| taken::<u32>(tunnel, "fwmark"))
            .unwrap_or(0);
        let apps_mode = pins::apps_mode_of(&settings);

        all.push(Kept {
            path,
            uuid: taken(about, "uuid").unwrap_or_default(),
            last_used: taken(about, "timestamp").unwrap_or(0),
            data: settings
                .get("user")
                .and_then(|user| taken(user, "data"))
                .unwrap_or_default(),
            takes_everything: takes_everything(&settings),
            inside: Inside::of(own, &dns, &allowed),
            dns,
            fwmark,
            apps_mode,
            has_a_password: is_of_a_password(&settings),
            name: taken(about, "id").unwrap_or_default(),
            kind: taken(about, "type").unwrap_or_default(),
            ssid: settings
                .get(OF_THE_AIR)
                .and_then(|air| taken(air, "ssid"))
                .unwrap_or_default(),
            interface: taken(about, "interface-name").unwrap_or_default(),
            account: account_in(&settings),
            joins_by_itself: taken(about, AUTOCONNECT).unwrap_or(true),
            is_openvpn: settings
                .get("vpn")
                .and_then(|vpn| taken::<String>(vpn, "service-type"))
                .is_some_and(|service| service == openvpn::SERVICE),
        });
    }

    Ok(all)
}

fn is_of_a_password(settings: &Settings) -> bool {
    settings
        .get(SECURITY)
        .and_then(|security| taken::<String>(security, "key-mgmt"))
        .is_some_and(|way| {
            matches!(
                way.as_str(),
                "wpa-psk" | "sae" | "wpa-eap" | "wpa-eap-suite-b-192"
            )
        })
}

pub(crate) fn allowed_in(settings: &Settings) -> Vec<Address> {
    settings
        .get(WIREGUARD)
        .and_then(|tunnel| taken::<Vec<Said>>(tunnel, "peers"))
        .unwrap_or_default()
        .iter()
        .flat_map(|peer| taken::<Vec<String>>(peer, "allowed-ips").unwrap_or_default())
        .filter_map(|allowed| Address::read(&allowed))
        .collect()
}

pub(crate) fn own_and_dns(settings: &Settings) -> (Vec<Address>, Vec<IpAddr>) {
    let families = || {
        [("ipv4", true), ("ipv6", false)]
            .into_iter()
            .filter_map(|(name, is_v4)| Some((settings.get(name)?, is_v4)))
    };
    let own = families()
        .flat_map(|(family, is_v4)| addresses_of(family, is_v4))
        .filter_map(|entry| address_in(&entry))
        .collect();
    let mut dns: Vec<IpAddr> = families()
        .flat_map(|(family, is_v4)| servers_of(family, is_v4))
        .filter_map(|server| server.parse().ok())
        .collect();

    for stashed in pins::stashed_dns(settings) {
        if !dns.contains(&stashed) {
            dns.push(stashed);
        }
    }

    (own, dns)
}

pub(crate) fn takes_everything(settings: &Settings) -> bool {
    const LEFT_ALONE: i32 = 0;

    let says =
        |group: &str, key: &str| settings.get(group).is_some_and(|all| all.contains_key(key));
    let Some(tunnel) = settings.get(WIREGUARD) else {
        return false;
    };
    let is_apps_only = pins::is_apps_only(settings);

    let has_ways_of_its_own = taken::<bool>(tunnel, "peer-routes") == Some(false)
        || (!is_apps_only
            && ["ip4-auto-default-route", "ip6-auto-default-route"]
                .into_iter()
                .any(|key| taken::<i32>(tunnel, key) == Some(LEFT_ALONE)))
        || ["ipv4", "ipv6"].into_iter().any(|family| {
            (!is_apps_only && says(family, "route-table")) || says(family, "gateway")
        });

    !has_ways_of_its_own
        && allowed_in(settings)
            .iter()
            .any(|address| address.prefix == 0)
}

pub(crate) async fn said_of(connection: &Connection, path: &str, of: &str) -> zbus::Result<Said> {
    connection
        .call_method(Some(MANAGER), path, Some(PROPERTIES), "GetAll", &(of,))
        .await?
        .body()
        .deserialize()
}

pub(crate) async fn joined_anew(
    connection: &Connection,
    settings: &HashMap<&str, HashMap<&str, Variant<'_>>>,
    (device, point): (&OwnedObjectPath, &OwnedObjectPath),
    name: &str,
) -> Result<(), NotJoined> {
    let added = answered::<_, (OwnedObjectPath, OwnedObjectPath)>(
        connection,
        (MANAGER, MANAGER_AT, MANAGER),
        "AddAndActivateConnection",
        &(settings, device, point),
    )
    .await
    .map_err(|why| not_joined(why, name))?;
    let Some((new, active)) = added else {
        return Ok(());
    };
    let done = awaited(connection, &active, name).await;

    if done.is_err() {
        let _ = called(connection, (MANAGER, new.as_str(), KEPT), "Delete", &()).await;
    }

    done
}

pub(crate) async fn awaited(
    connection: &Connection,
    active: &OwnedObjectPath,
    name: &str,
) -> Result<(), NotJoined> {
    const PATIENCE: Duration = Duration::from_secs(45);
    const LOOKS_EVERY: Duration = Duration::from_millis(250);
    const JOINED: u32 = 2;
    const LEAVING: u32 = 3;

    let mut until = Instant::now() + PATIENCE;

    while Instant::now() < until {
        let said = said_of(connection, active, ACTIVE)
            .await
            .unwrap_or_default();

        match taken::<u32>(&said, "State") {
            Some(JOINED) => return Ok(()),

            None | Some(LEAVING..) => {
                return Err(NotJoined::TurnedAway {
                    name: name.to_owned(),
                });
            }

            Some(_) => {
                if waits_for_the_person(connection, active, &said).await {
                    until = Instant::now() + PATIENCE;
                }

                thread::sleep(LOOKS_EVERY);
            }
        }
    }

    Err(NotJoined::Silent {
        name: name.to_owned(),
    })
}

async fn waits_for_the_person(
    connection: &Connection,
    active: &OwnedObjectPath,
    said: &Said,
) -> bool {
    const NEEDS_SECRETS: u32 = 2;

    if taken::<bool>(said, "Vpn") != Some(true) {
        return false;
    }

    let vpn = said_of(connection, active, VPN_ACTIVE)
        .await
        .unwrap_or_default();

    taken::<u32>(&vpn, "VpnState") == Some(NEEDS_SECRETS)
}

pub(crate) fn not_joined(why: NotDone, name: &str) -> NotJoined {
    refused(why, |source| NotJoined::NotTaken {
        name: name.to_owned(),
        source,
    })
}

fn refused(why: NotDone, otherwise: impl FnOnce(zbus::Error) -> NotJoined) -> NotJoined {
    match why {
        NotDone::NotAllowed => NotJoined::NotAllowed,
        NotDone::Bus { source } => otherwise(source),
        _ => NotJoined::Refused(zbus::Error::InvalidReply),
    }
}

fn paths(said: &Said, key: &str) -> Vec<OwnedObjectPath> {
    taken(said, key).unwrap_or_default()
}

fn account_in(settings: &Settings) -> Option<String> {
    const BY_PASSWORD: [&str; 4] = ["peap", "ttls", "pwd", "fast"];

    let account = settings.get(ACCOUNT)?;
    let ways: Vec<String> = taken(account, "eap")?;

    ways.iter()
        .any(|way| BY_PASSWORD.contains(&way.as_str()))
        .then(|| taken(account, "identity").unwrap_or_default())
}

async fn settings_at(connection: &Connection, kept: &OwnedObjectPath) -> zbus::Result<Settings> {
    connection
        .call_method(Some(MANAGER), kept, Some(KEPT), "GetSettings", &())
        .await?
        .body()
        .deserialize()
}

async fn certificates_named(connection: &Connection, kept: &OwnedObjectPath) -> Vec<String> {
    let settings = settings_at(connection, kept).await.unwrap_or_default();

    settings
        .get("vpn")
        .filter(|vpn| taken::<String>(vpn, "service-type").as_deref() == Some(openvpn::SERVICE))
        .and_then(|vpn| taken::<HashMap<String, String>>(vpn, "data"))
        .map(|data| data.into_values().collect())
        .unwrap_or_default()
}

fn is_enterprise(settings: &Settings) -> bool {
    settings.contains_key(ACCOUNT)
        || settings
            .get(SECURITY)
            .and_then(|security| taken::<String>(security, "key-mgmt"))
            .is_some_and(|way| {
                matches!(
                    way.as_str(),
                    "wpa-eap" | "wpa-eap-suite-b-192" | "ieee8021x"
                )
            })
}

#[cfg(test)]
pub(crate) mod tests {
    use std::{collections::HashMap, os::unix::net::UnixStream, sync::Arc, thread};

    use parking_lot::Mutex;
    use vde_core::Secret;
    use zbus::{
        Array, Connection, Guid, OwnedObjectPath, OwnedVariant, Signature, Structure, Variant,
        block_on, connection::Builder, fdo, interface,
    };

    use super::{
        Around, Band, Lock, MANAGER_AT, NotJoined, SETTINGS_AT, Security, Through, Tunnel,
        left_over, said_of, set_over, waits_for_the_person,
    };
    use crate::{
        profile::Medium,
        served::{NotDone, tests::connected},
    };

    pub(crate) const ANTENNA: &str = "/org/freedesktop/NetworkManager/Devices/3";
    const NEAR: &str = "/org/freedesktop/NetworkManager/AccessPoint/1";
    const FAR: &str = "/org/freedesktop/NetworkManager/AccessPoint/2";
    const OTHER: &str = "/org/freedesktop/NetworkManager/AccessPoint/3";
    const GUEST: &str = "/org/freedesktop/NetworkManager/AccessPoint/4";
    const WORK: &str = "/org/freedesktop/NetworkManager/AccessPoint/5";
    pub(crate) const HOME: &str = "/org/freedesktop/NetworkManager/Settings/1";
    pub(crate) const OFFICE: &str = "/org/freedesktop/NetworkManager/Settings/2";
    pub(crate) const WORK_KEPT: &str = "/org/freedesktop/NetworkManager/Settings/3";
    pub(crate) const WIRED: &str = "/org/freedesktop/NetworkManager/Settings/4";
    const CABLE: &str = "/org/freedesktop/NetworkManager/Devices/2";
    const NEW: &str = "/org/freedesktop/NetworkManager/Settings/9";
    const JOINING: &str = "/org/freedesktop/NetworkManager/ActiveConnection/9";
    const OVER_THE_AIR: &str = "/org/freedesktop/NetworkManager/ActiveConnection/1";
    const BY_THE_CABLE: &str = "/org/freedesktop/NetworkManager/ActiveConnection/2";
    const OPENING: &str = "/org/freedesktop/NetworkManager/ActiveConnection/3";
    const ADDRESSES: &str = "/org/freedesktop/NetworkManager/IP4Config/1";
    const NEW_TUNNEL: &str = "/org/freedesktop/NetworkManager/Settings/12";
    pub(crate) const WORKS: &str = "right password";
    pub(crate) const PRIVATE: &str = "dwdtCnMYpX08FsFyUbJmRd9ML4frwJkqsXf7pR25LCo=";
    pub(crate) const NEW_PRIVATE: &str = "XasIfmJKikt54X+Lg4AO5m87sSkmGLb9HC+LJ/+I4Os=";
    pub(crate) const PEER_KEY: &str = "3p7bfXt9wbTTW2HC7OQ1Nz+DQ8hbeGdNrfx+FG+IK08=";
    pub(crate) const OTHER_KEY: &str = "hSDwCYkwp1R0i33ctD73Wg2/Og0mOBr066SpjqqbTmo=";
    pub(crate) const PRESHARED: &str = "/UwcSPg38hW/D9Y3tcS1FOV0K1wuURMbS0sesJEP5ak=";
    const SECRETS: [(&str, &str); 5] = [
        ("802-11-wireless-security", "psk"),
        ("802-1x", "password"),
        ("802-1x", "private-key-password"),
        ("wireguard", "private-key"),
        ("vpn", "secrets"),
    ];

    pub(crate) type Settings = HashMap<String, HashMap<String, OwnedVariant>>;

    #[derive(Clone, Default)]
    pub(crate) struct Done {
        pub(crate) events: Arc<Mutex<Vec<String>>>,
        password: Arc<Mutex<Option<String>>>,
        pub(crate) added: Arc<Mutex<Vec<Settings>>>,
        pub(crate) updated: Arc<Mutex<Vec<(Settings, u32)>>>,
        pub(crate) refuses: Arc<Mutex<Option<&'static str>>>,
        cable_state: Arc<Mutex<u32>>,
        is_joined: Arc<Mutex<bool>>,
        air_state: Arc<Mutex<Option<u32>>>,
        tunnel_state: Arc<Mutex<Option<u32>>>,
    }

    struct Manager(Done);
    struct Antenna(Done);
    struct Opening(Done);
    struct Cable(Done);
    struct Air(Done);
    struct Used(&'static str, &'static str);
    struct Plug;

    struct Kept {
        name: &'static str,
        settings: Arc<Mutex<Settings>>,
        done: Done,
    }

    struct List(Done);
    struct Active(Done);

    struct Point {
        name: &'static str,
        strength: u8,
        newer: u32,
    }

    fn path(path: &str) -> OwnedObjectPath {
        path.try_into().unwrap()
    }

    fn said(value: impl Into<Variant<'static>>) -> OwnedVariant {
        value.into().try_into().unwrap()
    }

    fn dict_list(items: Vec<HashMap<String, OwnedVariant>>) -> OwnedVariant {
        let dicts: Vec<HashMap<String, Variant<'static>>> = items
            .into_iter()
            .map(|item| {
                item.into_iter()
                    .map(|(key, value)| (key, Variant::from(value)))
                    .collect()
            })
            .collect();

        said(dicts)
    }

    fn structures(signature: &str, items: Vec<Structure<'static>>) -> OwnedVariant {
        let signature = Signature::try_from(signature).unwrap();
        let mut array = Array::new(&signature);

        for item in items {
            array.append(Variant::from(item)).unwrap();
        }

        said(array)
    }

    impl Done {
        fn add(&self, what: impl Into<String>) {
            self.events.lock().push(what.into());
        }

        fn set_password(&self, password: String) {
            *self.password.lock() = Some(password);
        }

        pub(crate) fn clear(&self) {
            self.events.lock().clear();
            *self.password.lock() = None;
        }

        fn allows(&self) -> fdo::Result<()> {
            match *self.refuses.lock() {
                Some(why) => Err(fdo::Error::AccessDenied(why.to_owned())),
                None => Ok(()),
            }
        }
    }

    fn peers_in(tunnel: &HashMap<String, OwnedVariant>) -> Vec<HashMap<String, OwnedVariant>> {
        Vec::<HashMap<String, OwnedVariant>>::try_from(tunnel["peers"].clone()).unwrap()
    }

    fn secret_of(settings: &Settings, group: &str, key: &str) -> Option<String> {
        let value = settings.get(group)?.get(key)?;

        String::try_from(value.clone()).ok()
    }

    pub(crate) fn has_secrets(settings: &Settings) -> bool {
        SECRETS
            .iter()
            .any(|(group, key)| secret_of(settings, group, key).is_some())
    }

    #[interface(name = "org.freedesktop.NetworkManager")]
    impl Manager {
        #[zbus(property)]
        fn devices(&self) -> Vec<OwnedObjectPath> {
            vec![path(ANTENNA), path(CABLE)]
        }

        #[zbus(property)]
        fn active_connections(&self) -> Vec<OwnedObjectPath> {
            let joined: &[&str] = if *self.0.is_joined.lock() {
                &[BY_THE_CABLE, OVER_THE_AIR]
            } else {
                &[]
            };
            let opening = self.0.tunnel_state.lock().map(|_| OPENING);

            joined.iter().copied().chain(opening).map(path).collect()
        }

        #[zbus(property)]
        fn wireless_enabled(&self) -> bool {
            true
        }

        fn activate_connection(
            &self,
            kept: OwnedObjectPath,
            _device: OwnedObjectPath,
            _point: OwnedObjectPath,
        ) -> OwnedObjectPath {
            self.0.add(format!("activate:{kept}"));
            path(JOINING)
        }

        fn add_and_activate_connection(
            &self,
            settings: Settings,
            _device: OwnedObjectPath,
            _point: OwnedObjectPath,
        ) -> fdo::Result<(OwnedObjectPath, OwnedObjectPath)> {
            self.0.allows()?;

            let password = secret_of(&settings, "802-11-wireless-security", "psk")
                .or_else(|| secret_of(&settings, "802-1x", "password"))
                .or_else(|| secret_of(&settings, "802-1x", "private-key-password"))
                .unwrap_or_default();

            self.0.set_password(password.clone());
            self.0.add(format!("add:{password}"));
            self.0.added.lock().push(settings);
            Ok((path(NEW), path(JOINING)))
        }

        fn deactivate_connection(&self, active: OwnedObjectPath) {
            self.0.add(format!("deactivate:{active}"));
        }
    }

    #[interface(name = "org.freedesktop.NetworkManager.Device")]
    impl Antenna {
        #[zbus(property)]
        fn device_type(&self) -> u32 {
            2
        }

        #[zbus(property)]
        fn state(&self) -> u32 {
            self.0.air_state.lock().unwrap_or(100)
        }

        fn disconnect(&self) -> fdo::Result<()> {
            self.0.allows()?;
            self.0.add("disconnect");
            Ok(())
        }
    }

    #[interface(name = "org.freedesktop.NetworkManager.Connection.Active")]
    impl Opening {
        #[zbus(property)]
        fn connection(&self) -> OwnedObjectPath {
            path(OFFICE)
        }

        #[zbus(property)]
        fn state(&self) -> u32 {
            self.0.tunnel_state.lock().unwrap_or_default()
        }

        #[zbus(property)]
        fn vpn(&self) -> bool {
            true
        }
    }

    #[interface(name = "org.freedesktop.NetworkManager.Device")]
    impl Cable {
        #[zbus(property)]
        fn device_type(&self) -> u32 {
            1
        }

        #[zbus(property)]
        fn state(&self) -> u32 {
            *self.0.cable_state.lock()
        }

        #[zbus(property)]
        fn interface(&self) -> &str {
            "enp1s0"
        }

        #[zbus(property, name = "Ip4Connectivity")]
        fn reaches(&self) -> u32 {
            3
        }
    }

    #[interface(name = "org.freedesktop.NetworkManager.Device.Wired")]
    impl Plug {
        #[zbus(property)]
        fn speed(&self) -> u32 {
            1_000
        }
    }

    #[interface(name = "org.freedesktop.NetworkManager.Connection.Active")]
    impl Used {
        #[zbus(property)]
        fn connection(&self) -> OwnedObjectPath {
            path(self.0)
        }

        #[zbus(property)]
        fn devices(&self) -> Vec<OwnedObjectPath> {
            vec![path(self.1)]
        }

        #[zbus(property)]
        fn state(&self) -> u32 {
            2
        }

        #[zbus(property)]
        fn default(&self) -> bool {
            self.0 == HOME
        }

        #[zbus(property, name = "Ip4Config")]
        fn addresses(&self) -> OwnedObjectPath {
            path(ADDRESSES)
        }
    }

    struct Numbers;

    #[interface(name = "org.freedesktop.NetworkManager.IP4Config")]
    impl Numbers {
        #[zbus(property)]
        fn address_data(&self) -> Vec<HashMap<String, OwnedVariant>> {
            ["169.254.3.4", "192.168.1.24"].map(an_address).into()
        }

        #[zbus(property)]
        fn nameserver_data(&self) -> Vec<HashMap<String, OwnedVariant>> {
            vec![an_address("192.168.1.1")]
        }
    }

    fn an_address(address: &'static str) -> HashMap<String, OwnedVariant> {
        HashMap::from([("address".to_owned(), said(address))])
    }

    #[interface(name = "org.freedesktop.NetworkManager.Device.Wireless")]
    impl Air {
        #[zbus(property)]
        fn access_points(&self) -> Vec<OwnedObjectPath> {
            [FAR, OTHER, NEAR, GUEST, WORK].map(path).to_vec()
        }

        #[zbus(property)]
        fn active_access_point(&self) -> OwnedObjectPath {
            path(if *self.0.is_joined.lock() { NEAR } else { "/" })
        }

        #[zbus(property)]
        fn bitrate(&self) -> u32 {
            866_000
        }
    }

    #[interface(name = "org.freedesktop.NetworkManager.AccessPoint")]
    impl Point {
        #[zbus(property)]
        fn ssid(&self) -> Vec<u8> {
            self.name.into()
        }

        #[zbus(property)]
        fn strength(&self) -> u8 {
            self.strength
        }

        #[zbus(property)]
        fn frequency(&self) -> u32 {
            5_180
        }

        #[zbus(property)]
        fn flags(&self) -> u32 {
            u32::from(self.newer != 0)
        }

        #[zbus(property)]
        fn wpa_flags(&self) -> u32 {
            0
        }

        #[zbus(property)]
        fn rsn_flags(&self) -> u32 {
            self.newer
        }
    }

    #[interface(name = "org.freedesktop.NetworkManager.Settings")]
    impl List {
        fn list_connections(&self) -> Vec<OwnedObjectPath> {
            [HOME, OFFICE, WORK_KEPT, WIRED].map(path).to_vec()
        }

        fn add_connection(&self, settings: Settings) -> fdo::Result<OwnedObjectPath> {
            self.0.allows()?;
            self.0.add("add-connection");
            self.0.added.lock().push(settings);
            Ok(path(NEW))
        }
    }

    #[interface(name = "org.freedesktop.NetworkManager.Settings.Connection")]
    impl Kept {
        fn get_settings(&self) -> Settings {
            let mut settings = self.settings.lock().clone();

            for (group, key) in SECRETS {
                if let Some(group) = settings.get_mut(group) {
                    group.remove(key);
                }
            }

            if let Some(tunnel) = settings.get_mut("wireguard")
                && tunnel.contains_key("peers")
            {
                let peers = peers_in(tunnel)
                    .into_iter()
                    .map(|mut peer| {
                        peer.remove("preshared-key");
                        peer
                    })
                    .collect();

                tunnel.insert("peers".to_owned(), dict_list(peers));
            }

            settings
        }

        fn get_secrets(&self, setting: String) -> fdo::Result<Settings> {
            self.done.allows()?;
            self.done.add(format!("secrets:{}", self.name));

            let kept = self.settings.lock();
            let Some(group) = kept.get(&setting) else {
                return Ok(Settings::new());
            };
            let mut secrets = HashMap::new();

            for name in ["private-key", "secrets"] {
                if let Some(secret) = group.get(name) {
                    secrets.insert(name.to_owned(), secret.clone());
                }
            }

            if group.contains_key("peers") {
                let peers = peers_in(group)
                    .into_iter()
                    .map(|mut peer| {
                        peer.retain(|key, _| key == "public-key" || key == "preshared-key");
                        peer
                    })
                    .collect();

                secrets.insert("peers".to_owned(), dict_list(peers));
            }

            Ok(HashMap::from([(setting, secrets)]))
        }

        #[zbus(name = "Update2")]
        fn update2(
            &self,
            mut settings: Settings,
            flags: u32,
            _args: HashMap<String, OwnedVariant>,
        ) -> fdo::Result<HashMap<String, OwnedVariant>> {
            self.done.allows()?;
            self.done.add(format!("update2:{}", self.name));
            self.done.updated.lock().push((settings.clone(), flags));

            let mut kept = self.settings.lock();

            if !has_secrets(&settings) {
                for (group, key) in SECRETS {
                    if let Some(value) = kept.get(group).and_then(|group| group.get(key)) {
                        settings
                            .entry(group.to_owned())
                            .or_default()
                            .insert(key.to_owned(), value.clone());
                    }
                }
            }

            *kept = settings;
            Ok(HashMap::new())
        }

        fn update(&self, settings: Settings) {
            if let Some(password) = secret_of(&settings, "802-11-wireless-security", "psk")
                .or_else(|| secret_of(&settings, "802-1x", "password"))
            {
                self.done.set_password(password.clone());
                self.done.add(format!("update:{}:{password}", self.name));
            } else {
                self.done.add(format!("update:{}", self.name));
            }

            *self.settings.lock() = settings;
        }

        fn delete(&self) -> fdo::Result<()> {
            self.done.allows()?;
            self.done.add(format!("deleted:{}", self.name));
            Ok(())
        }
    }

    #[interface(name = "org.freedesktop.NetworkManager.Connection.Active")]
    impl Active {
        #[zbus(property)]
        fn state(&self) -> u32 {
            if self
                .0
                .password
                .lock()
                .as_deref()
                .is_some_and(|last| last == WORKS)
            {
                2
            } else {
                4
            }
        }
    }

    fn kept(name: &'static str, kind: &'static str) -> Settings {
        let about = HashMap::from([
            ("id".to_owned(), said(name)),
            ("type".to_owned(), said(kind)),
        ]);
        let air = HashMap::from([("ssid".to_owned(), said(name.as_bytes().to_vec()))]);

        HashMap::from([
            ("connection".to_owned(), about),
            ("802-11-wireless".to_owned(), air),
        ])
    }

    pub(crate) fn openvpn_tunnel(server: &Connection, done: &Done) -> OwnedObjectPath {
        let words = |pairs: &[(&str, &str)]| {
            let words: HashMap<String, String> = pairs
                .iter()
                .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
                .collect();

            said(words)
        };
        let data = words(&[
            ("remote", "one.example.com, two.example.com"),
            ("port", "443"),
            ("proto-tcp", "yes"),
            ("connection-type", "password"),
            ("username", "nora"),
            ("password-flags", "0"),
            ("ca", "/a/ca.pem"),
        ]);

        let vpn = HashMap::from([
            (
                "service-type".to_owned(),
                said("org.freedesktop.NetworkManager.openvpn"),
            ),
            ("data".to_owned(), data),
            ("secrets".to_owned(), words(&[("password", "kept secret")])),
        ]);
        let about = HashMap::from([("id".to_owned(), said("Work"))]);

        let kept = Kept {
            name: "openvpn",
            settings: Arc::new(Mutex::new(HashMap::from([
                ("connection".to_owned(), about),
                ("vpn".to_owned(), vpn),
            ]))),
            done: done.clone(),
        };

        block_on(server.object_server().at(NEW_TUNNEL, kept)).unwrap();
        path(NEW_TUNNEL)
    }

    fn home_settings() -> Settings {
        let mut settings = kept("Home", "802-11-wireless");
        let ipv4_address_data = dict_list(vec![HashMap::from([
            ("address".to_owned(), said("10.0.0.2")),
            ("prefix".to_owned(), said(24_u32)),
        ])]);
        let ipv4_route_data = dict_list(vec![HashMap::from([
            ("dest".to_owned(), said("192.168.1.0")),
            ("prefix".to_owned(), said(24_u32)),
            ("next-hop".to_owned(), said("10.0.0.1")),
        ])]);
        let ipv4_addresses: Vec<Vec<u32>> = vec![vec![0x0200_000a, 24, 0x0100_000a]];
        let ipv4_routes: Vec<Vec<u32>> = vec![vec![0x0001_a8c0, 24, 0x0100_000a, 100]];
        let ipv6_address_data = dict_list(vec![HashMap::from([
            ("address".to_owned(), said("fd00::2")),
            ("prefix".to_owned(), said(64_u32)),
        ])]);
        let ipv6_route_data = dict_list(vec![HashMap::from([
            ("dest".to_owned(), said("fd01::")),
            ("prefix".to_owned(), said(64_u32)),
            ("next-hop".to_owned(), said("fd00::1")),
        ])]);
        let ipv6_addresses = structures(
            "(ayuay)",
            vec![
                Structure::builder()
                    .add_field(vec![0xfd_u8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2])
                    .add_field(64_u32)
                    .add_field(vec![0xfd_u8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1])
                    .build()
                    .unwrap(),
            ],
        );
        let ipv6_routes = structures(
            "(ayuayu)",
            vec![
                Structure::builder()
                    .add_field(vec![0xfd_u8, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0])
                    .add_field(64_u32)
                    .add_field(vec![0xfd_u8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1])
                    .add_field(100_u32)
                    .build()
                    .unwrap(),
            ],
        );

        settings.insert(
            "802-11-wireless-security".to_owned(),
            HashMap::from([
                ("key-mgmt".to_owned(), said("sae")),
                ("pmf".to_owned(), said(3_i32)),
                ("psk-flags".to_owned(), said(1_u32)),
            ]),
        );
        settings.insert(
            "ipv4".to_owned(),
            HashMap::from([
                ("method".to_owned(), said("manual")),
                ("dns".to_owned(), said(vec![0x0101_0101_u32])),
                ("address-data".to_owned(), ipv4_address_data),
                ("addresses".to_owned(), said(ipv4_addresses)),
                ("route-data".to_owned(), ipv4_route_data),
                ("routes".to_owned(), said(ipv4_routes)),
            ]),
        );
        settings.insert(
            "ipv6".to_owned(),
            HashMap::from([
                ("method".to_owned(), said("manual")),
                ("address-data".to_owned(), ipv6_address_data),
                ("addresses".to_owned(), ipv6_addresses),
                ("route-data".to_owned(), ipv6_route_data),
                ("routes".to_owned(), ipv6_routes),
            ]),
        );
        settings.insert(
            "proxy".to_owned(),
            HashMap::from([
                ("method".to_owned(), said(1_i32)),
                ("pac-url".to_owned(), said("http://proxy.example/wpad.dat")),
            ]),
        );
        settings
    }

    fn office_settings() -> Settings {
        let mut settings = kept("Office", "wireguard");
        let peer = HashMap::from([
            ("public-key".to_owned(), said(PEER_KEY)),
            ("preshared-key".to_owned(), said(PRESHARED)),
            ("preshared-key-flags".to_owned(), said(0_u32)),
            ("endpoint".to_owned(), said("vpn.example.com:51820")),
            ("allowed-ips".to_owned(), said(vec!["10.8.0.0/24"])),
            ("persistent-keepalive".to_owned(), said(25_u32)),
            ("a-key-of-the-future".to_owned(), said(7_u32)),
        ]);
        let address = HashMap::from([
            ("address".to_owned(), said("10.8.0.2")),
            ("prefix".to_owned(), said(32_u32)),
        ]);

        settings.remove("802-11-wireless");
        settings.insert(
            "wireguard".to_owned(),
            HashMap::from([
                ("private-key".to_owned(), said(PRIVATE)),
                ("listen-port".to_owned(), said(51820_u32)),
                ("peers".to_owned(), dict_list(vec![peer])),
            ]),
        );
        settings.insert(
            "ipv4".to_owned(),
            HashMap::from([
                ("method".to_owned(), said("manual")),
                ("address-data".to_owned(), dict_list(vec![address])),
                (
                    "dns".to_owned(),
                    said(vec![u32::from_ne_bytes([10, 8, 0, 1])]),
                ),
                ("dns-search".to_owned(), said(vec!["corp.example"])),
            ]),
        );
        settings.insert(
            "ipv6".to_owned(),
            HashMap::from([("method".to_owned(), said("disabled"))]),
        );
        settings
    }

    fn work_settings() -> Settings {
        let mut settings = kept("Work", "802-11-wireless");

        settings.insert(
            "802-11-wireless-security".to_owned(),
            HashMap::from([("key-mgmt".to_owned(), said("wpa-eap"))]),
        );
        settings.insert(
            "802-1x".to_owned(),
            HashMap::from([("identity".to_owned(), said("person@example"))]),
        );
        settings
    }

    fn wired_settings() -> Settings {
        let mut settings = kept("Desk", "802-3-ethernet");

        settings.remove("802-11-wireless");
        settings.insert(
            "802-1x".to_owned(),
            HashMap::from([
                ("eap".to_owned(), said(vec!["peap"])),
                ("identity".to_owned(), said("desk")),
                ("password".to_owned(), said("kept secret")),
            ]),
        );
        settings.insert(
            "a-group-of-the-future".to_owned(),
            HashMap::from([("a-key".to_owned(), said(vec![7_u8, 8]))]),
        );
        settings.insert(
            "ipv4".to_owned(),
            HashMap::from([
                ("method".to_owned(), said("auto")),
                ("unknown-key".to_owned(), said(9_u64)),
            ]),
        );
        settings.insert(
            "ipv6".to_owned(),
            HashMap::from([("method".to_owned(), said("auto"))]),
        );
        settings
    }

    pub(crate) fn reached(
        done: &Done,
    ) -> (
        Connection,
        Connection,
        Arc<Mutex<Settings>>,
        Arc<Mutex<Settings>>,
    ) {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let home = Arc::new(Mutex::new(home_settings()));
        let work = Arc::new(Mutex::new(work_settings()));

        let (home_served, work_served, done) = (Arc::clone(&home), Arc::clone(&work), done.clone());

        let server = thread::spawn(move || {
            let point = |name, strength, newer| Point {
                name,
                strength,
                newer,
            };
            let served = Builder::unix_stream(theirs)
                .server(Guid::generate())
                .p2p()
                .serve_at(MANAGER_AT, Manager(done.clone()))
                .serve_at(SETTINGS_AT, List(done.clone()))
                .serve_at(ANTENNA, Antenna(done.clone()))
                .serve_at(OPENING, Opening(done.clone()))
                .serve_at(OPENING, Tunnelled(2))
                .serve_at(ANTENNA, Air(done.clone()))
                .serve_at(CABLE, Cable(done.clone()))
                .serve_at(CABLE, Plug)
                .serve_at(OVER_THE_AIR, Used(HOME, ANTENNA))
                .serve_at(BY_THE_CABLE, Used(WIRED, CABLE))
                .serve_at(ADDRESSES, Numbers)
                .serve_at(NEAR, point("Home", 80, 0x100))
                .serve_at(FAR, point("Home", 20, 0x100))
                .serve_at(OTHER, point("Cafe", 90, 0))
                .serve_at(GUEST, point("Guest", 50, 0x100))
                .serve_at(WORK, point("Work", 70, 0x200))
                .serve_at(
                    HOME,
                    Kept {
                        name: "home",
                        settings: home_served,
                        done: done.clone(),
                    },
                )
                .serve_at(
                    OFFICE,
                    Kept {
                        name: "office",
                        settings: Arc::new(Mutex::new(office_settings())),
                        done: done.clone(),
                    },
                )
                .serve_at(
                    WORK_KEPT,
                    Kept {
                        name: "work",
                        settings: work_served,
                        done: done.clone(),
                    },
                )
                .serve_at(
                    WIRED,
                    Kept {
                        name: "desk",
                        settings: Arc::new(Mutex::new(wired_settings())),
                        done: done.clone(),
                    },
                )
                .serve_at(
                    NEW,
                    Kept {
                        name: "new",
                        settings: Arc::new(Mutex::new(Settings::new())),
                        done: done.clone(),
                    },
                )
                .serve_at(JOINING, Active(done));

            block_on(served.build()).unwrap()
        });
        let client = block_on(Builder::unix_stream(ours).p2p().build()).unwrap();

        (client, server.join().unwrap(), home, work)
    }

    #[test]
    fn a_network_is_told_once_and_those_that_are_known_first() {
        let (client, _server, ..) = reached(&Done::default());
        let around = block_on(Around::read(&client)).unwrap();
        let told: Vec<_> = around
            .networks
            .iter()
            .map(|nearby| {
                (
                    nearby.name.as_str(),
                    nearby.strength,
                    nearby.lock,
                    nearby.is_known(),
                )
            })
            .collect();

        assert!(around.has_an_antenna && around.is_on);
        assert_eq!(
            told,
            [
                ("Home", 80, Lock::Password, true),
                ("Work", 70, Lock::Account, true),
                ("Cafe", 90, Lock::Open, false),
                ("Guest", 50, Lock::Password, false),
            ]
        );
        assert_eq!(around.tunnels.len(), 1);
        assert_eq!(around.tunnels[0].name, "Office");
    }

    #[test]
    fn what_is_in_use_is_told_with_its_speed_signal_and_address_and_the_way_out_first() {
        let done = Done::default();
        let (client, _server, ..) = reached(&done);

        assert!(block_on(Around::read(&client)).unwrap().in_use.is_empty());

        *done.is_joined.lock() = true;

        let around = block_on(Around::read(&client)).unwrap();
        let [air, cable] = &around.in_use[..] else {
            panic!("{:?}", around.in_use);
        };

        assert_eq!(
            (air.saved.name.as_str(), air.kilobits_a_second),
            ("Home", Some(866_000))
        );
        assert_eq!(
            air.through,
            Through::Air {
                strength: 80,
                security: Security::Wpa2,
                band: Some(Band::Five),
            }
        );
        assert_eq!(air.v4, "192.168.1.24".parse().ok());
        assert_eq!(
            air.dns,
            ["192.168.1.1".parse::<std::net::IpAddr>().unwrap()]
        );
        assert!(air.reaches_the_internet && air.goes_first);

        assert_eq!(cable.saved.name, "Desk");
        assert_eq!(cable.through, Through::Cable);
        assert_eq!(cable.kilobits_a_second, Some(1_000_000));
        assert!(!cable.reaches_the_internet && !cable.goes_first);
    }

    #[test]
    fn the_security_of_a_network_is_told_by_the_name_people_know() {
        for (flags, older, newer, security) in [
            (0, 0, 0, Security::Open),
            (1, 0, 0, Security::Wep),
            (1, 0x100, 0, Security::Wpa),
            (1, 0x100, 0x100, Security::Wpa2),
            (1, 0, 0x500, Security::Wpa2AndWpa3),
            (1, 0, 0x400, Security::Wpa3),
            (1, 0, 0x200, Security::Enterprise),
        ] {
            assert_eq!(
                Security::of(flags, older, newer),
                security,
                "{flags} {newer}"
            );
        }
    }

    #[test]
    fn a_network_joined_once_only_is_kept_as_one_that_does_not_connect_automatically() {
        let done = Done::default();
        let (client, _server, home, _work) = reached(&done);
        let mut near = block_on(Around::read(&client)).unwrap().networks.remove(0);

        assert!(near.joins_by_itself);

        for joins_by_itself in [false, true] {
            near.joins_by_itself = joins_by_itself;
            block_on(near.joined_over(&client, Some(Secret::of(WORKS)))).unwrap();

            let kept = home.lock()["connection"].get("autoconnect").cloned();

            assert_eq!(
                kept.map(|kept| bool::try_from(kept).unwrap()),
                (!joins_by_itself).then_some(false)
            );
        }
    }

    #[test]
    fn a_wired_account_is_offered_while_a_cable_is_in_and_given_its_new_password() {
        let done = Done::default();
        let (client, _server, ..) = reached(&done);
        let read = || block_on(Around::read(&client)).unwrap().cabled;

        for (state, is_offered) in [
            (20, false),
            (30, true),
            (60, true),
            (100, false),
            (120, true),
        ] {
            *done.cable_state.lock() = state;

            assert_eq!(read().len(), usize::from(is_offered), "{state}");
        }

        let desk = read().remove(0);

        assert_eq!(
            (desk.name.as_str(), desk.lock, desk.is_joined),
            ("Desk", Lock::Account, false)
        );
        assert!(desk.is_known() && desk.is_by_cable());

        assert!(matches!(
            block_on(desk.joined_over(&client, None)),
            Err(NotJoined::AccountTurnedAway { identity, .. }) if identity == "desk"
        ));

        done.clear();
        block_on(desk.joined_over(&client, Some(Secret::of(WORKS)))).unwrap();

        assert_eq!(
            *done.events.lock(),
            [format!("update:desk:{WORKS}"), format!("activate:{WIRED}")]
        );
    }

    #[test]
    fn a_new_network_that_turns_this_computer_away_is_not_kept() {
        let done = Done::default();
        let (client, _server, ..) = reached(&done);
        let around = block_on(Around::read(&client)).unwrap();
        let guest = around
            .networks
            .iter()
            .find(|nearby| nearby.name == "Guest")
            .unwrap();

        let wrong = block_on(guest.joined_over(&client, Some(Secret::of("wrong"))));

        assert!(matches!(wrong, Err(NotJoined::TurnedAway { name }) if name == "Guest"));
        assert_eq!(*done.events.lock(), ["add:wrong", "deleted:new"]);

        done.clear();
        block_on(guest.joined_over(&client, Some(Secret::of(WORKS)))).unwrap();

        assert_eq!(*done.events.lock(), [format!("add:{WORKS}")]);
    }

    #[test]
    fn a_known_network_with_a_new_password_keeps_its_settings_and_is_not_deleted() {
        let done = Done::default();
        let (client, _server, home_kept, _) = reached(&done);
        let before = home_kept.lock().clone();
        let around = block_on(Around::read(&client)).unwrap();
        let home = around
            .networks
            .iter()
            .find(|nearby| nearby.name == "Home")
            .unwrap();

        let wrong = block_on(home.joined_over(&client, Some(Secret::of("wrong"))));

        assert!(matches!(wrong, Err(NotJoined::TurnedAway { name }) if name == "Home"));
        assert_eq!(
            *done.events.lock(),
            ["update:home:wrong", &format!("activate:{HOME}")]
        );

        let after_wrong = home_kept.lock().clone();

        assert_eq!(after_wrong.get("ipv4"), before.get("ipv4"));
        assert_eq!(after_wrong.get("ipv6"), before.get("ipv6"));
        assert_eq!(after_wrong.get("proxy"), before.get("proxy"));
        assert_eq!(
            after_wrong["802-11-wireless-security"].get("key-mgmt"),
            before["802-11-wireless-security"].get("key-mgmt")
        );
        assert_eq!(
            after_wrong["802-11-wireless-security"].get("pmf"),
            before["802-11-wireless-security"].get("pmf")
        );
        assert_eq!(
            after_wrong["802-11-wireless-security"].get("psk-flags"),
            None
        );

        done.clear();
        block_on(home.joined_over(&client, Some(Secret::of(WORKS)))).unwrap();

        assert_eq!(
            *done.events.lock(),
            [format!("update:home:{WORKS}"), format!("activate:{HOME}")]
        );

        let after_right = home_kept.lock().clone();

        assert_eq!(after_right.get("ipv4"), before.get("ipv4"));
        assert_eq!(after_right.get("ipv6"), before.get("ipv6"));
        assert_eq!(after_right.get("proxy"), before.get("proxy"));
        assert_eq!(
            String::try_from(after_right["802-11-wireless-security"]["psk"].clone()).unwrap(),
            WORKS
        );
    }

    #[test]
    fn an_enterprise_profile_is_not_turned_into_one_with_a_password() {
        let done = Done::default();
        let (client, _server, _, work_kept) = reached(&done);
        let before = work_kept.lock().clone();
        let around = block_on(Around::read(&client)).unwrap();
        let work = around
            .networks
            .iter()
            .find(|nearby| nearby.name == "Work")
            .unwrap();

        let refused = block_on(work.joined_over(&client, Some(Secret::of("secret"))));

        assert!(matches!(refused, Err(NotJoined::NeedsAnAccount { name }) if name == "Work"));
        assert!(done.events.lock().is_empty());
        assert_eq!(*work_kept.lock(), before);
    }

    #[test]
    fn an_account_whose_password_changed_is_told_apart_and_given_the_new_one_in_place() {
        let done = Done::default();
        let (client, _server, _, work_kept) = reached(&done);

        work_kept.lock().get_mut("802-1x").unwrap().extend([
            ("eap".to_owned(), said(vec!["peap"])),
            ("password-flags".to_owned(), said(2_u32)),
        ]);

        let around = block_on(Around::read(&client)).unwrap();
        let work = around
            .networks
            .iter()
            .find(|nearby| nearby.name == "Work")
            .unwrap();
        let is_of_the_account = |outcome| {
            matches!(
                outcome,
                Err(NotJoined::AccountTurnedAway { name, identity })
                    if name == "Work" && identity == "person@example"
            )
        };

        assert!(is_of_the_account(block_on(work.joined_over(&client, None))));

        done.clear();

        assert!(is_of_the_account(block_on(
            work.joined_over(&client, Some(Secret::of("wrong")))
        )));
        assert_eq!(
            *done.events.lock(),
            ["update:work:wrong", &format!("activate:{WORK_KEPT}")]
        );

        done.clear();
        block_on(work.joined_over(&client, Some(Secret::of(WORKS)))).unwrap();

        let kept = work_kept.lock().clone();

        assert_eq!(
            secret_of(&kept, "802-1x", "password").as_deref(),
            Some(WORKS)
        );
        assert!(!kept["802-1x"].contains_key("password-flags"));
        assert!(!kept["802-11-wireless-security"].contains_key("psk"));
    }

    #[test]
    fn an_account_that_is_proved_by_a_certificate_is_asked_for_no_password() {
        let done = Done::default();
        let (client, _server, _, work_kept) = reached(&done);

        work_kept
            .lock()
            .get_mut("802-1x")
            .unwrap()
            .insert("eap".to_owned(), said(vec!["tls"]));

        let before = work_kept.lock().clone();
        let around = block_on(Around::read(&client)).unwrap();
        let work = around
            .networks
            .iter()
            .find(|nearby| nearby.name == "Work")
            .unwrap();

        let turned_away = block_on(work.joined_over(&client, None));
        let refused = block_on(work.joined_over(&client, Some(Secret::of("secret"))));

        assert!(matches!(turned_away, Err(NotJoined::TurnedAway { .. })));
        assert!(matches!(refused, Err(NotJoined::NeedsAnAccount { .. })));
        assert_eq!(*work_kept.lock(), before);
    }

    #[test]
    fn what_is_saved_is_told_apart_from_the_tunnels() {
        let (client, _server, ..) = reached(&Done::default());
        let around = block_on(Around::read(&client)).unwrap();
        let saved: Vec<_> = around
            .saved
            .iter()
            .map(|saved| (saved.name.as_str(), saved.medium))
            .collect();

        assert_eq!(
            saved,
            [
                ("Desk", Medium::Wired),
                ("Home", Medium::Wireless),
                ("Work", Medium::Wireless),
            ]
        );
    }

    #[test]
    fn a_tunnel_is_removed_only_when_that_is_asked_and_a_refusal_is_said() {
        let done = Done::default();
        let (client, _server, ..) = reached(&done);
        let around = block_on(Around::read(&client)).unwrap();
        let office = &around.tunnels[0];

        *done.refuses.lock() = Some("no");

        assert!(matches!(
            block_on(office.removed_over(&client)),
            Err(NotDone::NotAllowed)
        ));
        assert!(done.events.lock().is_empty());

        *done.refuses.lock() = None;
        block_on(office.removed_over(&client)).unwrap();

        assert_eq!(*done.events.lock(), ["deleted:office"]);
    }

    #[test]
    fn a_tunnel_of_openvpn_that_is_removed_takes_its_certificates_along() {
        let done = Done::default();
        let (client, server, ..) = reached(&done);
        let folder = std::env::temp_dir().join(format!("vde-removed-{}", std::process::id()));

        std::fs::create_dir_all(&folder).unwrap();

        let ours = folder.join("vde-Office-key.pem");

        std::fs::write(&ours, "key").unwrap();

        let data = HashMap::from([("key".to_owned(), ours.display().to_string())]);
        let vpn = HashMap::from([
            (
                "service-type".to_owned(),
                said("org.freedesktop.NetworkManager.openvpn"),
            ),
            ("data".to_owned(), said(data)),
        ]);
        let kept = Kept {
            name: "openvpn",
            settings: Arc::new(Mutex::new(HashMap::from([("vpn".to_owned(), vpn)]))),
            done: done.clone(),
        };

        block_on(server.object_server().at(NEW_TUNNEL, kept)).unwrap();

        let tunnel = Tunnel::kept_at("Office".to_owned(), path(NEW_TUNNEL));

        *done.refuses.lock() = Some("no");

        assert!(block_on(tunnel.removed_with(&client, Some(&folder))).is_err());
        assert!(ours.exists());

        *done.refuses.lock() = None;
        block_on(tunnel.removed_with(&client, Some(&folder))).unwrap();

        assert!(!ours.exists());

        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_tunnel_that_does_not_come_up_is_said() {
        let done = Done::default();
        let (client, _server, ..) = reached(&done);
        let around = block_on(Around::read(&client)).unwrap();

        let outcome = block_on(around.tunnels[0].turned_over(&client));

        assert!(matches!(outcome, Err(NotJoined::NotTurnedOn { name }) if name == "Office"));
        assert_eq!(*done.events.lock(), [format!("activate:{OFFICE}")]);
    }

    struct Activating {
        is_vpn: bool,
    }

    struct Tunnelled(u32);

    #[interface(name = "org.freedesktop.NetworkManager.Connection.Active")]
    impl Activating {
        #[zbus(property)]
        fn vpn(&self) -> bool {
            self.is_vpn
        }
    }

    #[interface(name = "org.freedesktop.NetworkManager.VPN.Connection")]
    impl Tunnelled {
        #[zbus(property)]
        fn vpn_state(&self) -> u32 {
            self.0
        }
    }

    #[test]
    fn a_tunnel_that_waits_for_the_person_is_not_given_up_on() {
        for (is_vpn, state, waits) in [(true, 2, true), (true, 3, false), (false, 2, false)] {
            let (client, _server) = connected(move |served| {
                served
                    .serve_at(JOINING, Activating { is_vpn })
                    .serve_at(JOINING, Tunnelled(state))
            });
            let active = path(JOINING);

            let said = block_on(said_of(&client, &active, super::ACTIVE)).unwrap();

            assert_eq!(
                block_on(waits_for_the_person(&client, &active, &said)),
                waits
            );
        }
    }

    #[test]
    fn a_network_is_joined_only_once_the_antenna_is_and_connects_until_then() {
        let done = Done::default();
        let (client, _server, ..) = reached(&done);

        *done.is_joined.lock() = true;

        for (state, is_joined, is_joining) in [
            (40, false, true),
            (60, false, true),
            (70, false, true),
            (100, true, false),
            (110, false, false),
        ] {
            *done.air_state.lock() = Some(state);

            let around = block_on(Around::read(&client)).unwrap();
            let home = around
                .networks
                .iter()
                .find(|nearby| nearby.name == "Home")
                .unwrap();

            assert_eq!(home.strength, 80, "{state}");
            assert_eq!(
                (home.is_joined, home.is_joining),
                (is_joined, is_joining),
                "{state}"
            );
        }
    }

    #[test]
    fn a_tunnel_is_open_only_once_it_is_up_and_says_that_it_waits_for_the_person() {
        let done = Done::default();
        let (client, _server, ..) = reached(&done);

        for (state, is_open, is_opening, is_turned_on) in [
            (None, false, false, false),
            (Some(1), false, true, true),
            (Some(2), true, false, true),
            (Some(3), false, false, false),
        ] {
            *done.tunnel_state.lock() = state;

            let office = block_on(Around::read(&client)).unwrap().tunnels.remove(0);

            assert_eq!(
                (office.is_open, office.is_opening, office.is_turned_on()),
                (is_open, is_opening, is_turned_on),
                "{state:?}"
            );
            assert_eq!(office.waits_for_the_person, is_opening, "{state:?}");
        }

        *done.tunnel_state.lock() = Some(1);

        let office = block_on(Around::read(&client)).unwrap().tunnels.remove(0);

        block_on(office.turned_over(&client)).unwrap();

        assert_eq!(*done.events.lock(), [format!("deactivate:{OPENING}")]);
    }

    #[test]
    fn a_network_that_cannot_be_left_or_forgotten_is_said_by_its_name() {
        let done = Done::default();
        let (client, _server, ..) = reached(&done);
        let home = block_on(Around::read(&client)).unwrap().networks.remove(0);

        let left = || block_on(left_over(&client, &home.device, &home.name));

        *done.refuses.lock() = Some("no");

        assert!(matches!(left(), Err(NotJoined::NotAllowed)));
        assert!(matches!(
            block_on(home.forgotten_over(&client)),
            Err(NotJoined::NotAllowed)
        ));

        *done.refuses.lock() = None;
        left().unwrap();
        block_on(home.forgotten_over(&client)).unwrap();

        assert_eq!(*done.events.lock(), ["disconnect", "deleted:home"]);

        let elsewhere = path(CABLE);

        assert!(matches!(
            block_on(left_over(&client, &elsewhere, "Desk")),
            Err(NotJoined::NotLeft { name }) if name == "Desk"
        ));
    }

    struct Switches {
        is_on: bool,
        is_let: bool,
    }

    #[interface(name = "org.freedesktop.NetworkManager")]
    impl Switches {
        #[zbus(property)]
        fn wireless_enabled(&self) -> bool {
            self.is_on
        }

        #[zbus(property)]
        fn set_wireless_enabled(&mut self, is_on: bool) {
            self.is_on = is_on;
        }

        #[zbus(property)]
        fn wireless_hardware_enabled(&self) -> bool {
            self.is_let
        }
    }

    #[test]
    fn wifi_that_a_switch_of_the_computer_holds_off_is_said_at_once() {
        for is_let in [true, false] {
            let (client, _server) = connected(move |served| {
                served.serve_at(
                    MANAGER_AT,
                    Switches {
                        is_on: false,
                        is_let,
                    },
                )
            });
            let of = ("WirelessEnabled", "WirelessHardwareEnabled");

            let turned = block_on(set_over(&client, of, true));
            let manager = block_on(said_of(&client, MANAGER_AT, super::MANAGER)).unwrap();

            assert_eq!(
                super::taken::<bool>(&manager, "WirelessEnabled"),
                Some(is_let)
            );
            assert_eq!(matches!(turned, Err(NotDone::SwitchedOffOutside)), !is_let);
        }
    }

    #[test]
    fn what_a_network_asks_for_is_told_by_its_flags() {
        assert_eq!(Lock::of(0, 0, 0), Lock::Open);
        assert_eq!(Lock::of(1, 0, 0), Lock::Other);
        assert_eq!(Lock::of(1, 0x100, 0x100), Lock::Password);
        assert_eq!(Lock::of(1, 0, 0x400), Lock::NewerPassword);
        assert_eq!(Lock::of(1, 0, 0x500), Lock::Password);
        assert_eq!(Lock::of(1, 0, 0x200), Lock::Account);
        assert_eq!(Lock::of(1, 0, 0x2000), Lock::StrongAccount);
        assert_eq!(Lock::of(1, 0, 0x2200), Lock::Account);
        assert_eq!(Lock::of(1, 0, 0x4000), Lock::Other);
        assert_eq!(Lock::of(0, 0, 0x800), Lock::Open);
    }
}
