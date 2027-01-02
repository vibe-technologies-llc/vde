use std::{fs, net::IpAddr, rc::Rc, thread, time::Duration};

use vde_config::{MOST_TUNNEL_APPS, Settings, TunnelApps, TunnelAppsMode, normalize_app_id};
use vde_core::Secret;
use vde_programs::Entry as Program;
use vde_status::{
    Address, Domain, KeptPeer, KeptTunnel, PeerChange, Preshared, Tunnel, TunnelChange, Ways,
    WireGuardKey, endpoint, ensure_user_slice,
};
use vde_toolkit::{
    Awaited, Button, Desk, Element, Post, SecretTyping, Setting, Tone, Typing,
    in_a_card::{self, CardRow},
    widgets::{Icon, Size},
};
use vde_words::common;
use vde_work::{
    SLICE_DIRECT, SLICE_TUNNEL, TunnelAppsTrouble, allow_tunnel_apps, clear_tunnel_apps,
    may_steer_tunnel_apps,
};

use super::{Asked as Network, addresses_of, labelled, listed, qr, with_trouble};
use crate::{Message, faces::Faces, sheet::Change, words};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    Name,
    Addresses,
    Dns,
    Port,
    Mtu,
    ServerKey(usize),
    Endpoint(usize),
    Allowed(usize),
    Keepalive(usize),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AppsFault {
    Dismissed,
    NotAllowed,
    NoHelper,
    KernelFailed,
    CgroupFailed,
    ProfileFailed(String),
}

#[derive(Clone, Debug)]
pub enum Asked {
    Read(u64, Box<Result<KeptTunnel, String>>),
    Programs(u64, Vec<Program>),
    Typed(Line, String),
    PrivateKey(Secret),
    MakeAKey,
    ShowTheKey,
    TheKey(u64, Result<Option<Secret>, String>),
    HideTheKey,
    CopyThePublicKey,
    PresharedKey(usize, Secret),
    DropThePresharedKey(usize, bool),
    AddServer,
    RemoveServer(usize),
    Save,
    Saved(u64, Box<Result<KeptTunnel, String>>),
    UseNow,
    Used(u64, Result<(), String>),
    Turn(Ways),
    Turned(u64, Box<Result<KeptTunnel, String>>),
    SetAppsMode(TunnelAppsMode),
    LookApps(String),
    AddApp(String),
    RemoveApp(String),
    AppsApplied(u64, Box<Result<Option<KeptTunnel>, AppsFault>>),
    ShowAsAPicture,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct TypedPeer {
    was: Option<String>,
    public_key: String,
    endpoint: String,
    allowed: String,
    keepalive: String,
    preshared: Secret,
    has_a_preshared_key: bool,
    drops_the_preshared_key: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Typed {
    name: String,
    addresses: String,
    dns: String,
    listen_port: String,
    mtu: String,
    private_key: Secret,
    peers: Vec<TypedPeer>,
}

pub struct Changing {
    tunnel: Tunnel,
    read: Option<Result<KeptTunnel, String>>,
    typed: Typed,
    programs: Vec<Program>,
    apps_sought: String,
    apps_fault: Option<AppsFault>,
    nss_resolve_outside_vpn: bool,
    is_applying_apps: bool,
    own_key: Option<Secret>,
    public_key: Option<WireGuardKey>,
    is_saving: bool,
    is_saved: bool,
    is_using: bool,
    is_read_whole: bool,
    turning: OfTheWays,
    failed: Option<String>,
}

#[derive(Debug, Default)]
struct OfTheWays {
    by_itself: Awaited,
    blocks: Awaited,
    lets_the_house_through: Awaited,
    failed: Option<String>,
}

impl TypedPeer {
    fn of(peer: &KeptPeer) -> Self {
        Self {
            was: Some(peer.public_key.clone()),
            public_key: peer.public_key.clone(),
            endpoint: peer.endpoint.clone(),
            allowed: peer.allowed.join(", "),
            keepalive: typed_number(peer.keepalive),
            preshared: Secret::default(),
            has_a_preshared_key: peer.has_a_preshared_key,
            drops_the_preshared_key: false,
        }
    }

    fn change(&self) -> Option<PeerChange> {
        let typed_endpoint = self.endpoint.trim();
        let endpoint = match typed_endpoint {
            "" => None,
            typed => Some(endpoint(typed)?),
        };
        let allowed = match self.allowed.trim() {
            "" => Vec::new(),
            typed => addresses_of(typed)?,
        };
        let keepalive = number_typed(&self.keepalive)?;
        let preshared = match (self.drops_the_preshared_key, self.preshared.is_empty()) {
            (true, _) => Preshared::Gone,
            (false, true) => Preshared::AsItIs,
            (false, false) => Preshared::Becomes(WireGuardKey::read(self.preshared.reveal())?),
        };

        Some(PeerChange {
            was: self.was.clone(),
            public_key: WireGuardKey::read(&self.public_key)?,
            preshared,
            endpoint,
            allowed,
            keepalive,
        })
    }
}

impl Typed {
    fn of(tunnel: &KeptTunnel) -> Self {
        let addresses: Vec<String> = tunnel.addresses.iter().map(ToString::to_string).collect();
        let names: Vec<String> = tunnel
            .dns
            .iter()
            .map(IpAddr::to_string)
            .chain(tunnel.search.iter().cloned())
            .collect();

        Self {
            name: tunnel.name.clone(),
            addresses: addresses.join(", "),
            dns: names.join(", "),
            listen_port: typed_number(tunnel.listen_port),
            mtu: typed_number(tunnel.mtu),
            private_key: Secret::default(),
            peers: tunnel.peers.iter().map(TypedPeer::of).collect(),
        }
    }

    fn addresses_typed(&self) -> Option<Vec<Address>> {
        match self.addresses.trim() {
            "" => Some(Vec::new()),
            typed => addresses_of(typed),
        }
    }

    fn servers_and_names(&self) -> Option<(Vec<IpAddr>, Vec<String>)> {
        let mut servers = Vec::new();
        let mut names = Vec::new();

        for one in listed(&self.dns) {
            match one.parse() {
                Ok(server) => servers.push(server),

                Err(_) => {
                    Domain::read(one.strip_prefix('~').unwrap_or(&one))?;
                    names.push(one);
                }
            }
        }

        Some((servers, names))
    }

    fn trouble(&self, line: Line) -> Option<&'static str> {
        let has = |typed: &str| !typed.trim().is_empty();
        let peer = |at: usize| self.peers.get(at);

        match line {
            Line::Name => None,

            Line::Addresses => (has(&self.addresses) && addresses_of(&self.addresses).is_none())
                .then(words::vpn_bad_addresses),

            Line::Dns => {
                let Some((servers, _)) = self.servers_and_names() else {
                    return Some(words::vpn_bad_name());
                };
                let addresses = self.addresses_typed()?;
                let lacks = |server: &&IpAddr| {
                    !addresses
                        .iter()
                        .any(|address| address.ip.is_ipv4() == server.is_ipv4())
                };

                servers.iter().find(lacks).map(|server| {
                    if server.is_ipv4() {
                        words::network_v4_is_off()
                    } else {
                        words::network_v6_is_off()
                    }
                })
            }

            Line::ServerKey(at) => {
                let typed = peer(at)?.public_key.trim();
                let is_taken = self.peers[..at]
                    .iter()
                    .any(|earlier| earlier.public_key.trim() == typed);

                if !has(typed) {
                    None
                } else if WireGuardKey::read(typed).is_none() {
                    Some(words::vpn_bad_key())
                } else {
                    is_taken.then(words::vpn_same_server)
                }
            }

            Line::Endpoint(at) => {
                let typed = &peer(at)?.endpoint;

                (has(typed) && endpoint(typed).is_none()).then(words::vpn_bad_endpoint)
            }

            Line::Allowed(at) => {
                let typed = &peer(at)?.allowed;

                (has(typed) && addresses_of(typed).is_none()).then(words::vpn_bad_addresses)
            }

            Line::Port => number_trouble(&self.listen_port),
            Line::Mtu => number_trouble(&self.mtu),
            Line::Keepalive(at) => number_trouble(&peer(at)?.keepalive),
        }
    }

    fn private_key_trouble(&self) -> Option<&'static str> {
        (!self.private_key.is_empty() && WireGuardKey::read(self.private_key.reveal()).is_none())
            .then(words::vpn_bad_key)
    }

    fn preshared_key_trouble(peer: &TypedPeer) -> Option<&'static str> {
        (!peer.preshared.is_empty() && WireGuardKey::read(peer.preshared.reveal()).is_none())
            .then(words::vpn_bad_key)
    }

    fn change(&self) -> Option<TunnelChange> {
        let has_trouble = [Line::Addresses, Line::Dns]
            .into_iter()
            .chain((0..self.peers.len()).map(Line::ServerKey))
            .any(|line| self.trouble(line).is_some());
        let name = self.name.trim();

        if has_trouble || name.is_empty() {
            return None;
        }

        let addresses = self.addresses_typed()?;
        let private_key = match self.private_key.is_empty() {
            true => None,
            false => Some(WireGuardKey::read(self.private_key.reveal())?),
        };
        let (dns, search) = self.servers_and_names()?;

        Some(TunnelChange {
            name: name.to_owned(),
            private_key,
            addresses,
            dns,
            search,
            listen_port: number_typed(&self.listen_port)?,
            mtu: number_typed(&self.mtu)?,
            peers: self
                .peers
                .iter()
                .map(TypedPeer::change)
                .collect::<Option<_>>()?,
        })
    }
}

impl OfTheWays {
    fn all(&mut self) -> [&mut Awaited; 3] {
        [
            &mut self.by_itself,
            &mut self.blocks,
            &mut self.lets_the_house_through,
        ]
    }

    fn is_working(&self) -> bool {
        self.by_itself.is_working()
            || self.blocks.is_working()
            || self.lets_the_house_through.is_working()
    }

    fn begin(&mut self, now: Ways, wanted: Ways) {
        self.failed = None;
        self.by_itself.begin(wanted.by_itself, now.by_itself);
        self.blocks.begin(wanted.blocks, now.blocks);
        self.lets_the_house_through
            .begin(wanted.lets_the_house_through, now.lets_the_house_through);
    }

    fn end(&mut self, done: Result<(), String>) {
        for awaited in self.all().into_iter().filter(|one| one.is_working()) {
            match &done {
                Ok(()) => awaited.end(),

                Err(why) => {
                    awaited.fail_now(why.clone());
                }
            }
        }

        self.failed = done.err();
    }
}

impl AppsFault {
    fn of_trouble(trouble: TunnelAppsTrouble) -> Self {
        match trouble {
            TunnelAppsTrouble::Dismissed => Self::Dismissed,
            TunnelAppsTrouble::NotAllowed | TunnelAppsTrouble::NotTurnedOn => Self::NotAllowed,
            TunnelAppsTrouble::NoHelper | TunnelAppsTrouble::NobodyAsks => Self::NoHelper,

            TunnelAppsTrouble::BadCgroup
            | TunnelAppsTrouble::CgroupOutsideSlice
            | TunnelAppsTrouble::CgroupHasSymlink
            | TunnelAppsTrouble::CgroupNotCgroup2
            | TunnelAppsTrouble::CgroupGone => Self::CgroupFailed,

            TunnelAppsTrouble::NotKept
            | TunnelAppsTrouble::UnknownVersion(_)
            | TunnelAppsTrouble::BadUuid
            | TunnelAppsTrouble::BadMark(_)
            | TunnelAppsTrouble::BadAddress
            | TunnelAppsTrouble::TooManyServers
            | TunnelAppsTrouble::KernelRefused
            | TunnelAppsTrouble::StateNotWritten => Self::KernelFailed,
        }
    }

    pub fn told(&self, mode: TunnelAppsMode) -> String {
        let is_only = mode == TunnelAppsMode::Only;

        match self {
            Self::Dismissed if is_only => words::vpn_apps_fault_dismissed_only().to_owned(),
            Self::Dismissed => words::vpn_apps_fault_dismissed_except().to_owned(),
            Self::NotAllowed if is_only => words::vpn_apps_fault_not_allowed_only().to_owned(),
            Self::NotAllowed => words::vpn_apps_fault_not_allowed_except().to_owned(),
            Self::NoHelper if is_only => words::vpn_apps_fault_helper_only().to_owned(),
            Self::NoHelper => words::vpn_apps_fault_helper_except().to_owned(),
            Self::KernelFailed if is_only => words::vpn_apps_fault_kernel_only().to_owned(),
            Self::KernelFailed => words::vpn_apps_fault_kernel_except().to_owned(),
            Self::CgroupFailed if is_only => words::vpn_apps_fault_cgroup_only().to_owned(),
            Self::CgroupFailed => words::vpn_apps_fault_cgroup_except().to_owned(),
            Self::ProfileFailed(why) if is_only => words::vpn_apps_fault_profile_only(why),
            Self::ProfileFailed(why) => words::vpn_apps_fault_profile_except(why),
        }
    }
}

impl Changing {
    pub fn of(tunnel: Tunnel) -> Self {
        Self {
            tunnel,
            read: None,
            typed: Typed::default(),
            programs: Vec::new(),
            apps_sought: String::new(),
            apps_fault: None,
            nss_resolve_outside_vpn: lookups_use_nss_resolve(),
            is_applying_apps: false,
            own_key: None,
            public_key: None,
            is_saving: false,
            is_saved: false,
            is_using: false,
            is_read_whole: false,
            turning: OfTheWays::default(),
            failed: None,
        }
    }

    #[cfg(test)]
    pub fn showing(tunnel: Tunnel, read: KeptTunnel) -> Self {
        let mut changing = Self::of(tunnel);

        changing.took(Ok(read));
        changing
    }

    #[cfg(test)]
    pub fn with_programs(mut self, programs: Vec<Program>) -> Self {
        self.programs = programs;
        self
    }

    #[cfg(test)]
    pub fn with_apps_fault(mut self, fault: AppsFault) -> Self {
        self.apps_fault = Some(fault);
        self
    }

    #[cfg(test)]
    pub fn with_nss_resolve(mut self, uses_resolve: bool) -> Self {
        self.nss_resolve_outside_vpn = uses_resolve;
        self
    }

    pub fn fail(&mut self, why: String) {
        self.failed = Some(why);
    }

    pub fn read(&self, turn: u64, post: Post<Message>) {
        let of_programs = post.clone();

        self.tunnel.clone().read(move |read| {
            let read = read.map_err(|why| why.to_string());

            post.send(told(Asked::Read(turn, Box::new(read))));
        });
        thread::spawn(move || {
            let mut programs = vde_programs::all();

            programs.sort_by_cached_key(|entry| entry.name.to_lowercase());
            of_programs.send(told(Asked::Programs(turn, programs)));
        });
    }

    pub fn take(&mut self, asked: Asked, turn: u64, desk: &mut Desk<Message>) -> Option<Change> {
        match asked {
            Asked::Read(of, read) if of == turn => self.took(*read),
            Asked::Programs(of, programs) if of == turn => self.programs = programs,

            Asked::Saved(of, saved) if of == turn => {
                self.is_saving = false;

                match *saved {
                    Ok(saved) => {
                        self.took(Ok(saved));
                        self.is_saved = true;
                    }

                    Err(why) => self.failed = Some(why),
                }
            }

            Asked::Used(of, done) if of == turn => {
                self.is_using = false;

                match done {
                    Ok(()) => self.is_saved = false,
                    Err(why) => self.failed = Some(why),
                }
            }

            Asked::TheKey(of, key) if of == turn => match key {
                Ok(Some(key)) => {
                    self.own_key = Some(key);
                    self.derive();
                }

                Ok(None) => self.failed = Some(words::vpn_key_not_kept().to_owned()),
                Err(why) => self.failed = Some(why),
            },

            Asked::Turned(of, turned) if of == turn => {
                self.turning
                    .end(turned.as_ref().as_ref().map(|_| ()).map_err(String::clone));

                if let Ok(turned) = *turned {
                    self.read = Some(Ok(turned));
                }
            }

            Asked::AppsApplied(of, done) if of == turn => {
                self.is_applying_apps = false;

                match *done {
                    Ok(Some(turned)) => {
                        self.apps_fault = None;
                        self.read = Some(Ok(turned));
                    }

                    Ok(None) => self.apps_fault = None,
                    Err(fault) => self.apps_fault = Some(fault),
                }
            }

            Asked::Read(..)
            | Asked::Programs(..)
            | Asked::Saved(..)
            | Asked::Used(..)
            | Asked::TheKey(..)
            | Asked::Turned(..)
            | Asked::AppsApplied(..) => {}

            Asked::SetAppsMode(mode) => return self.set_apps_mode(mode, turn, desk.post()),

            Asked::LookApps(sought) => self.apps_sought = sought,

            Asked::AddApp(id) => {
                self.apps_sought.clear();
                return self.add_app(id);
            }

            Asked::RemoveApp(id) => return self.remove_app(id),

            Asked::Turn(ways) => self.turn(ways, turn, desk.post()),
            Asked::ShowAsAPicture => self.show_as_a_picture(turn, desk.post()),

            Asked::ShowTheKey => self.show_the_key(turn, desk.post()),

            Asked::HideTheKey => {
                self.own_key = None;
                self.derive();
            }

            Asked::CopyThePublicKey => {
                if let Some(key) = &self.public_key {
                    desk.copy(key.reveal().to_owned());
                    desk.say(words::copied());
                }
            }

            Asked::MakeAKey => match WireGuardKey::made() {
                Ok(key) => self.edit(Asked::PrivateKey(Secret::of(key.reveal()))),
                Err(_) => desk.say(words::vpn_key_failed()),
            },

            Asked::Save => self.save(turn, desk.post()),
            Asked::UseNow => self.use_now(turn, desk.post()),
            asked => self.edit(asked),
        }

        None
    }

    fn uuid(&self) -> String {
        if let Some(Ok(read)) = &self.read
            && !read.uuid.is_empty()
        {
            return read.uuid.clone();
        }

        self.tunnel.uuid().to_owned()
    }

    fn tunnel_apps(&self, settings: &Settings) -> TunnelApps {
        let uuid = self.uuid();

        if !uuid.is_empty()
            && let Some(configured) = settings.vpn.tunnels.get(&uuid)
        {
            return configured.clone();
        }

        let mode = match &self.read {
            Some(Ok(read)) => read.ways.apps_mode,
            _ => self.tunnel.apps_mode(),
        };

        TunnelApps {
            mode,
            apps: Vec::new(),
        }
    }

    fn set_apps_mode(
        &mut self,
        mode: TunnelAppsMode,
        turn: u64,
        post: Post<Message>,
    ) -> Option<Change> {
        let uuid = self.uuid();

        self.apps_fault = None;

        if let Some(Ok(read)) = &self.read {
            let read = read.clone();
            let ways = Ways {
                apps_mode: mode,
                ..read.ways
            };

            self.is_applying_apps = true;
            thread::spawn(move || {
                if mode != TunnelAppsMode::All {
                    if !may_steer_tunnel_apps()
                        && let Err(trouble) = allow_tunnel_apps(true)
                    {
                        post.send(told(Asked::AppsApplied(
                            turn,
                            Box::new(Err(AppsFault::of_trouble(trouble))),
                        )));
                        return;
                    }

                    let slice = match mode {
                        TunnelAppsMode::Except => SLICE_DIRECT,
                        TunnelAppsMode::Only => SLICE_TUNNEL,
                        TunnelAppsMode::All => unreachable!(),
                    };

                    if ensure_user_slice(slice).is_err() {
                        post.send(told(Asked::AppsApplied(
                            turn,
                            Box::new(Err(AppsFault::CgroupFailed)),
                        )));
                        return;
                    }
                }

                read.turn(ways, move |turned| {
                    let outcome = match turned {
                        Ok(kept) => {
                            if mode == TunnelAppsMode::All {
                                let _ = clear_tunnel_apps();
                            }

                            Ok(Some(kept))
                        }

                        Err(why) => Err(AppsFault::ProfileFailed(why.to_string())),
                    };

                    post.send(told(Asked::AppsApplied(turn, Box::new(outcome))));
                });
            });
        }

        if uuid.is_empty() {
            return None;
        }

        Some(Change::by(move |settings| {
            let entry = settings.vpn.tunnels.entry(uuid.clone()).or_default();

            entry.mode = mode;

            if entry.is_usual() {
                settings.vpn.tunnels.remove(&uuid);
            }
        }))
    }

    fn add_app(&self, raw_id: String) -> Option<Change> {
        let uuid = self.uuid();
        let app_id = normalize_app_id(&raw_id)?;

        if uuid.is_empty() {
            return None;
        }

        Some(Change::by(move |settings| {
            let entry = settings.vpn.tunnels.entry(uuid.clone()).or_default();

            if !entry.contains_app(&app_id) && entry.apps.len() < MOST_TUNNEL_APPS {
                entry.apps.push(app_id.clone());
            }
        }))
    }

    fn remove_app(&self, raw_id: String) -> Option<Change> {
        let uuid = self.uuid();
        let app_id = normalize_app_id(&raw_id)?;

        if uuid.is_empty() {
            return None;
        }

        Some(Change::by(move |settings| {
            if let Some(entry) = settings.vpn.tunnels.get_mut(&uuid) {
                entry
                    .apps
                    .retain(|existing| normalize_app_id(existing).as_deref() != Some(&app_id));

                if entry.is_usual() {
                    settings.vpn.tunnels.remove(&uuid);
                }
            }
        }))
    }

    fn found_apps<'a>(&'a self, selected: &'a [String]) -> impl Iterator<Item = &'a Program> {
        const MOST: usize = 8;

        let sought = self.apps_sought.trim().to_lowercase();
        let is_sought = !sought.is_empty();

        self.programs
            .iter()
            .filter(move |entry| {
                is_sought
                    && (entry.name.to_lowercase().contains(&sought)
                        || entry.id.to_lowercase().contains(&sought))
            })
            .filter(move |entry| {
                let normalized = normalize_app_id(&entry.id);

                normalized
                    .as_deref()
                    .is_some_and(|id| !selected.iter().any(|chosen| chosen == id))
            })
            .take(MOST)
    }

    pub fn apps(&self, settings: &Settings, faces: &Faces) -> Element<Message> {
        let configured = self.tunnel_apps(settings);
        let mode = configured.mode;
        let selected = configured.chosen_apps();
        let mode_about = match mode {
            TunnelAppsMode::All => words::vpn_apps_all_about(),
            TunnelAppsMode::Except => words::vpn_apps_except_about(),
            TunnelAppsMode::Only => words::vpn_apps_only_about(),
        };
        let options = vec![
            (
                words::vpn_apps_all().to_owned(),
                told(Asked::SetAppsMode(TunnelAppsMode::All)),
            ),
            (
                words::vpn_apps_except().to_owned(),
                told(Asked::SetAppsMode(TunnelAppsMode::Except)),
            ),
            (
                words::vpn_apps_only().to_owned(),
                told(Asked::SetAppsMode(TunnelAppsMode::Only)),
            ),
        ];
        let chosen = TunnelAppsMode::ALL.iter().position(|item| *item == mode);

        let mut rows = vec![in_a_card::setting(Element::setting(
            words::vpn_apps_mode(),
            mode_about,
            Setting::Choice { options, chosen },
            None,
        ))];

        if mode != TunnelAppsMode::All {
            let search = Element::Typing(Typing {
                key: "tunnel apps search".to_owned(),
                text: self.apps_sought.clone(),
                unless_typed: words::vpn_apps_search().to_owned(),
                icon: Some(Icon::Search),
                takes_the_keys: false,
                is_wide: true,
                selects: None,
                typed: Rc::new(|sought| told(Asked::LookApps(sought))),
                entered: None,
            });

            rows.push(Element::around(10.0, 6.0, search));

            for entry in self.found_apps(&selected) {
                let row = Element::setting(
                    &entry.name,
                    &entry.about,
                    Setting::Press {
                        text: words::vpn_apps_add().to_owned(),
                        means: Some(told(Asked::AddApp(entry.id.clone()))),
                    },
                    None,
                );

                rows.push(in_a_card::setting(faces.beside(Some(entry), row)));
            }

            if selected.is_empty() {
                let empty = match mode {
                    TunnelAppsMode::Except => words::vpn_apps_none_except(),
                    TunnelAppsMode::Only => words::vpn_apps_none_only(),
                    TunnelAppsMode::All => "",
                };

                rows.push(Element::around(
                    12.0,
                    8.0,
                    Element::prose(empty, Tone::Faint),
                ));
            } else {
                for app_id in &selected {
                    let entry = self
                        .programs
                        .iter()
                        .find(|entry| normalize_app_id(&entry.id).as_deref() == Some(app_id));
                    let (title, subtitle) = match entry {
                        Some(entry) => (entry.name.as_str(), entry.about.as_str()),
                        None => (app_id.as_str(), words::vpn_apps_not_installed()),
                    };

                    let row = Element::setting(
                        title,
                        subtitle,
                        Setting::Press {
                            text: words::vpn_apps_remove().to_owned(),
                            means: Some(told(Asked::RemoveApp(app_id.clone()))),
                        },
                        None,
                    );

                    rows.push(in_a_card::setting(faces.beside(entry, row)));
                }
            }
        }

        let mut parts = vec![in_a_card::card("apps of the tunnel", rows)];

        if let Some(fault) = &self.apps_fault {
            parts.push(Element::prose(fault.told(mode), Tone::Danger));
        }

        if mode == TunnelAppsMode::Only && self.nss_resolve_outside_vpn {
            parts.push(Element::prose(
                words::vpn_apps_nss_resolve_only(),
                Tone::Warning,
            ));
        } else if mode == TunnelAppsMode::Except && self.nss_resolve_outside_vpn {
            parts.push(Element::prose(
                words::vpn_apps_nss_resolve_except(),
                Tone::Faint,
            ));
        }

        if mode == TunnelAppsMode::Only
            && let Some(Ok(read)) = &self.read
            && read.dns.is_empty()
        {
            parts.push(Element::prose(
                words::vpn_apps_no_dns_warning(),
                Tone::Warning,
            ));
        }

        if mode != TunnelAppsMode::All {
            parts.push(Element::prose(words::vpn_apps_restart_note(), Tone::Faint));
            parts.push(Element::prose(words::vpn_apps_limits_note(), Tone::Faint));
        }

        Element::column(parts)
    }

    fn took(&mut self, read: Result<KeptTunnel, String>) {
        if let Ok(tunnel) = &read {
            self.typed = Typed::of(tunnel);
            self.own_key = None;
            self.public_key = None;
        }

        self.read = Some(read);
    }

    fn edit(&mut self, asked: Asked) {
        let typed = &mut self.typed;

        match asked {
            Asked::Typed(line, text) => {
                let field = match line {
                    Line::Name => Some(&mut typed.name),
                    Line::Addresses => Some(&mut typed.addresses),
                    Line::Dns => Some(&mut typed.dns),
                    Line::Port => Some(&mut typed.listen_port),
                    Line::Mtu => Some(&mut typed.mtu),
                    Line::ServerKey(at) => typed.peers.get_mut(at).map(|peer| &mut peer.public_key),
                    Line::Endpoint(at) => typed.peers.get_mut(at).map(|peer| &mut peer.endpoint),
                    Line::Allowed(at) => typed.peers.get_mut(at).map(|peer| &mut peer.allowed),
                    Line::Keepalive(at) => typed.peers.get_mut(at).map(|peer| &mut peer.keepalive),
                };

                if let Some(field) = field {
                    *field = text;
                }
            }

            Asked::PrivateKey(key) => {
                typed.private_key = key;
                self.derive();
            }

            Asked::PresharedKey(at, key) => {
                if let Some(peer) = typed.peers.get_mut(at) {
                    peer.preshared = key;
                }
            }

            Asked::DropThePresharedKey(at, drops) => {
                if let Some(peer) = typed.peers.get_mut(at) {
                    peer.drops_the_preshared_key = drops;
                    peer.preshared.clear();
                }
            }

            Asked::AddServer => typed.peers.push(TypedPeer::default()),

            Asked::RemoveServer(at) => {
                if at < typed.peers.len() {
                    typed.peers.remove(at);
                }
            }

            _ => return,
        }

        self.failed = None;
        self.is_saved = false;
    }

    fn derive(&mut self) {
        let of = match (&self.typed.private_key, &self.own_key) {
            (typed, _) if !typed.is_empty() => Some(typed),
            (_, own) => own.as_ref(),
        };

        self.public_key = of
            .and_then(|key| WireGuardKey::read(key.reveal()))
            .and_then(|key| key.public());
    }

    fn changed(&self) -> Option<TunnelChange> {
        let Some(Ok(read)) = &self.read else {
            return None;
        };

        self.typed
            .change()
            .filter(|_| self.typed != Typed::of(read) && !self.is_saving)
    }

    fn show_the_key(&mut self, turn: u64, post: Post<Message>) {
        let Some(Ok(read)) = &self.read else {
            return;
        };

        self.failed = None;

        read.clone().private_key(move |key| {
            let key = key
                .map(|key| key.map(|key| Secret::of(key.reveal())))
                .map_err(|why| why.to_string());

            post.send(told(Asked::TheKey(turn, key)));
        });
    }

    fn save(&mut self, turn: u64, post: Post<Message>) {
        let (Some(change), Some(Ok(read))) = (self.changed(), &self.read) else {
            return;
        };
        let read = read.clone();

        self.is_saving = true;
        self.failed = None;

        read.save(change, move |saved| {
            let saved = saved.map_err(|why| why.to_string());

            post.send(told(Asked::Saved(turn, Box::new(saved))));
        });
    }

    fn use_now(&mut self, turn: u64, post: Post<Message>) {
        let Some(Ok(read)) = &self.read else {
            return;
        };

        if self.is_using {
            return;
        }

        self.is_using = true;
        self.failed = None;

        read.clone().use_now(move |done| {
            let done = done.map_err(|why| why.to_string());

            post.send(told(Asked::Used(turn, done)));
        });
    }

    fn turn(&mut self, ways: Ways, turn: u64, post: Post<Message>) {
        let Some(Ok(read)) = &self.read else {
            return;
        };

        if self.turning.is_working() {
            return;
        }

        self.turning.begin(read.ways, ways);

        read.clone().turn(ways, move |turned| {
            let turned = turned.map_err(|why| why.to_string());

            post.send(told(Asked::Turned(turn, Box::new(turned))));
        });
    }

    fn show_as_a_picture(&mut self, turn: u64, post: Post<Message>) {
        let Some(Ok(read)) = &self.read else {
            return;
        };

        if self.is_read_whole {
            return;
        }

        self.is_read_whole = true;
        self.failed = None;

        read.clone().read_whole(move |whole| {
            let picture = match whole {
                Ok(Some(whole)) => Ok(qr::drawn(&whole.written())),
                Ok(None) => Err(words::vpn_key_not_kept().to_owned()),
                Err(why) => Err(why.to_string()),
            };

            post.send(Message::Networks(Network::Shown(turn, picture)));
        });
    }

    pub fn is_pictured(&mut self) {
        self.is_read_whole = false;
    }

    pub const fn tunnel(&self) -> &Tunnel {
        &self.tunnel
    }

    pub fn ways(&self, other_by_itself: Option<&str>) -> Element<Message> {
        let Some(Ok(read)) = &self.read else {
            return Element::stacked(Vec::new());
        };
        let now = read.ways;
        let turned = |ways: Ways| told(Asked::Turn(ways));

        let by_itself_about = match other_by_itself {
            Some(other) if !now.by_itself => words::vpn_by_itself_instead(other),
            _ => words::vpn_by_itself_about().to_owned(),
        };
        let mut rows = vec![Element::setting(
            words::vpn_by_itself(),
            &by_itself_about,
            self.turning
                .by_itself
                .switch(now.by_itself, |by_itself| turned(Ways { by_itself, ..now })),
            None,
        )];

        rows.push(match read.why_it_cannot_block() {
            Some(why) if !now.blocks => Element::setting(
                words::vpn_blocks(),
                why.to_string(),
                Setting::Told(common::off().to_owned()),
                None,
            ),

            _ => Element::setting(
                words::vpn_blocks(),
                words::vpn_blocks_about(),
                self.turning
                    .blocks
                    .switch(now.blocks, |blocks| turned(Ways { blocks, ..now })),
                None,
            ),
        });

        if now.blocks {
            rows.push(Element::setting(
                words::vpn_lets_the_house_through(),
                words::vpn_lets_the_house_through_about(),
                self.turning.lets_the_house_through.switch(
                    now.lets_the_house_through,
                    |lets_the_house_through| {
                        turned(Ways {
                            lets_the_house_through,
                            ..now
                        })
                    },
                ),
                None,
            ));
        }

        let show = (!self.is_read_whole).then(|| told(Asked::ShowAsAPicture));
        let code = CardRow {
            least: CardRow::<Message>::TWO_LINES,
            named: Some(words::vpn_show_code().to_owned()),
            means: show,
            ..CardRow::of(
                "show as a code",
                vec![
                    in_a_card::words(words::vpn_show_code(), words::vpn_show_code_about()),
                    in_a_card::small_sign(Icon::Right, Tone::Faint),
                ],
            )
        };
        let mut rows: Vec<Element<Message>> = rows.into_iter().map(in_a_card::setting).collect();

        rows.push(code.view());

        let card = in_a_card::card("ways of the tunnel", rows);

        match &self.turning.failed {
            Some(why) => Element::column(vec![card, Element::prose(why, Tone::Danger)]),
            None => card,
        }
    }

    pub fn name(&self) -> &str {
        &self.tunnel.name
    }

    pub fn view(&self, is_removed: bool) -> Element<Message> {
        let mut parts = Vec::new();

        match &self.read {
            None => parts.push(Element::toned(words::network_reading(), Tone::Faint)),
            Some(Err(why)) => parts.push(Element::prose(why, Tone::Danger)),
            Some(Ok(_)) => self.fields(&mut parts, is_removed),
        }

        Element::column(parts)
    }

    fn fields(&self, parts: &mut Vec<Element<Message>>, is_removed: bool) {
        let typed = &self.typed;

        parts.push(card(vec![
            self.field(common::name(), Line::Name, &typed.name, ""),
            self.field(
                words::vpn_address(),
                Line::Addresses,
                &typed.addresses,
                "10.0.0.2/32",
            ),
            self.field(
                words::network_dns(),
                Line::Dns,
                &typed.dns,
                words::vpn_optional(),
            ),
            self.field(
                words::vpn_port(),
                Line::Port,
                &typed.listen_port,
                words::vpn_port_hint(),
            ),
            self.field(
                words::vpn_mtu(),
                Line::Mtu,
                &typed.mtu,
                words::vpn_mtu_hint(),
            ),
        ]));
        parts.push(Element::label(words::vpn_your_keys()));
        parts.push(card(self.keys()));

        for (at, peer) in typed.peers.iter().enumerate() {
            let title = match typed.peers.len() {
                1 => words::vpn_server().to_owned(),
                _ => words::vpn_server_number(at + 1),
            };

            parts.push(Element::label(title));
            parts.push(card(self.server(at, peer)));
        }

        parts.push(at_the_start(
            words::vpn_add_server(),
            told(Asked::AddServer),
        ));

        if let Some(why) = &self.failed {
            parts.push(Element::prose(why, Tone::Danger));
        }

        if self.is_saved {
            let use_now = Element::Button(Button {
                text: if self.is_using {
                    words::network_connecting().to_owned()
                } else {
                    words::network_use_now().to_owned()
                },
                icon: None,
                is_main: true,
                means: (!self.is_using).then(|| told(Asked::UseNow)),
            });

            parts.push(Element::prose(words::vpn_saved_line(), Tone::Faint));
            parts.push(Element::answers(vec![use_now]));
        }

        let asks_to_remove = Message::Networks(Network::AskToRemove(Box::new(self.tunnel.clone())));
        let remove = Element::Button(Button {
            text: if is_removed {
                words::vpn_removing().to_owned()
            } else {
                words::vpn_remove().to_owned()
            },
            icon: None,
            is_main: false,
            means: (!is_removed).then_some(asks_to_remove),
        });
        let save = Element::Button(Button {
            text: if self.is_saving {
                words::network_saving().to_owned()
            } else {
                common::save().to_owned()
            },
            icon: None,
            is_main: !self.is_saved,
            means: self.changed().map(|_| told(Asked::Save)),
        });

        parts.push(Element::row(vec![remove, Element::Spread, save]));
    }

    fn keys(&self) -> Vec<Element<Message>> {
        let new_key = Element::close(vec![
            secret(
                "tunnel private key".to_owned(),
                &self.typed.private_key,
                words::vpn_key_kept(),
                |key| told(Asked::PrivateKey(key)),
            ),
            at_the_start(words::vpn_make_a_key(), told(Asked::MakeAKey)),
        ]);
        let new_key = with_trouble(
            labelled(words::vpn_private_key(), new_key),
            self.typed.private_key_trouble(),
        );
        let own_key = match &self.own_key {
            Some(key) => Element::close(vec![
                code(key.reveal()),
                at_the_start(words::vpn_hide_key(), told(Asked::HideTheKey)),
            ]),

            None => at_the_start(words::vpn_show_key(), told(Asked::ShowTheKey)),
        };

        let mut keys = vec![new_key, own_key];

        if let Some(public_key) = &self.public_key {
            keys.push(Element::close(vec![
                Element::label(words::vpn_public_key()),
                code(public_key.reveal()),
                Element::prose(words::vpn_public_key_about(), Tone::Faint),
                at_the_start(common::copy(), told(Asked::CopyThePublicKey)),
            ]));
        }

        keys
    }

    fn server(&self, at: usize, peer: &TypedPeer) -> Vec<Element<Message>> {
        let is_kept = peer.has_a_preshared_key && !peer.drops_the_preshared_key;
        let mut preshared = vec![secret(
            format!("tunnel preshared key {at}"),
            &peer.preshared,
            if is_kept {
                words::vpn_key_kept()
            } else {
                words::vpn_optional()
            },
            move |key| told(Asked::PresharedKey(at, key)),
        )];

        if peer.has_a_preshared_key {
            let (text, drops) = if peer.drops_the_preshared_key {
                (words::vpn_keep_the_key(), false)
            } else {
                (words::vpn_drop_the_key(), true)
            };

            preshared.push(at_the_start(
                text,
                told(Asked::DropThePresharedKey(at, drops)),
            ));
        }

        let preshared = with_trouble(
            labelled(words::vpn_preshared(), Element::close(preshared)),
            Typed::preshared_key_trouble(peer),
        );
        let mut server = vec![
            self.field(
                words::vpn_server_key(),
                Line::ServerKey(at),
                &peer.public_key,
                "",
            ),
            self.field(
                words::vpn_endpoint(),
                Line::Endpoint(at),
                &peer.endpoint,
                "vpn.example.com:51820",
            ),
            self.field(
                words::vpn_allowed(),
                Line::Allowed(at),
                &peer.allowed,
                "0.0.0.0/0, ::/0",
            ),
            preshared,
            self.field(
                words::vpn_keepalive(),
                Line::Keepalive(at),
                &peer.keepalive,
                words::vpn_keepalive_hint(),
            ),
        ];

        if self.typed.peers.len() > 1 {
            server.push(Element::row(vec![
                Element::Spread,
                Element::button(words::vpn_remove_server(), told(Asked::RemoveServer(at))),
            ]));
        }

        server
    }

    fn field(&self, name: &str, line: Line, text: &str, unless_typed: &str) -> Element<Message> {
        let typing = Element::Typing(Typing {
            key: format!("tunnel {line:?}"),
            text: text.to_owned(),
            unless_typed: unless_typed.to_owned(),
            icon: None,
            takes_the_keys: false,
            is_wide: true,
            selects: None,
            typed: Rc::new(move |text| told(Asked::Typed(line, text))),
            entered: self.changed().map(|_| told(Asked::Save)),
        });

        with_trouble(labelled(name, typing), self.typed.trouble(line))
    }
}

pub fn lasting(time: Duration) -> String {
    let minutes = time.as_secs() / 60;
    let (days, hours) = (minutes / 1440, minutes / 60 % 24);

    if days > 0 {
        words::vpn_days_and_hours(days.to_string(), hours.to_string())
    } else if hours > 0 {
        words::vpn_hours_and_minutes(hours.to_string(), (minutes % 60).to_string())
    } else if minutes > 0 {
        words::vpn_only_minutes(minutes.to_string())
    } else {
        words::vpn_less_than_a_minute().to_owned()
    }
}

pub(super) fn typed_number(number: u16) -> String {
    match number {
        0 => String::new(),
        number => number.to_string(),
    }
}

pub(super) fn number_typed(typed: &str) -> Option<u16> {
    match typed.trim() {
        "" => Some(0),
        typed => typed.parse().ok(),
    }
}

pub(super) fn number_trouble(typed: &str) -> Option<&'static str> {
    number_typed(typed).is_none().then(words::vpn_bad_number)
}

fn lookups_use_nss_resolve() -> bool {
    fs::read_to_string("/etc/nsswitch.conf")
        .is_ok_and(|contents| nsswitch_uses_resolve_before_dns(&contents))
}

fn nsswitch_uses_resolve_before_dns(contents: &str) -> bool {
    let mut joined = String::new();

    for raw in contents.lines() {
        let line = raw.split('#').next().unwrap_or("");
        let trimmed = line.trim_end();

        if let Some(continued) = trimmed.strip_suffix('\\') {
            joined.push_str(continued);
            joined.push(' ');
            continue;
        }

        joined.push_str(trimmed);

        if let Some((db, rest)) = joined.split_once(':')
            && db.trim() == "hosts"
        {
            return hosts_has_resolve_before_dns(rest);
        }

        joined.clear();
    }

    false
}

fn hosts_has_resolve_before_dns(spec: &str) -> bool {
    let mut in_bracket = false;

    for token in spec.split_whitespace() {
        if in_bracket {
            if token.ends_with(']') {
                in_bracket = false;
            }

            continue;
        }

        if token.starts_with('[') {
            if !token.ends_with(']') {
                in_bracket = true;
            }

            continue;
        }

        match token {
            "resolve" => return true,
            "dns" => return false,
            _ => {}
        }
    }

    false
}

fn told(asked: Asked) -> Message {
    Message::Networks(Network::Tunnel(asked))
}

pub(super) fn card(parts: Vec<Element<Message>>) -> Element<Message> {
    Element::card(Element::column(parts))
}

pub(super) fn at_the_start(text: &str, means: Message) -> Element<Message> {
    Element::row(vec![Element::button(text, means), Element::Spread])
}

fn code(text: &str) -> Element<Message> {
    Element::Prose(vde_toolkit::Text {
        text: text.to_owned(),
        size: Size::Code,
        ..vde_toolkit::Text::default()
    })
}

pub(super) fn secret(
    key: String,
    text: &Secret,
    unless_typed: &str,
    typed: impl Fn(Secret) -> Message + 'static,
) -> Element<Message> {
    Element::Secret(SecretTyping {
        key,
        text: text.clone(),
        unless_typed: unless_typed.to_owned(),
        icon: Some(Icon::Key),
        takes_the_keys: false,
        is_wide: true,
        is_hidden: true,
        typed: Rc::new(typed),
        entered: None,
    })
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use vde_config::{Settings, TunnelAppsMode};
    use vde_core::Secret;
    use vde_programs::{Entry as Program, Group, Kind};
    use vde_status::{Address, KeptPeer, KeptTunnel, Preshared, Tunnel, Ways};
    use vde_toolkit::Desk;

    use super::{AppsFault, Asked, Changing, Line, lasting};
    use crate::{Message, faces::Faces};

    const PRIVATE: &str = "dwdtCnMYpX08FsFyUbJmRd9ML4frwJkqsXf7pR25LCo=";
    const PUBLIC: &str = "hSDwCYkwp1R0i33ctD73Wg2/Og0mOBr066SpjqqbTmo=";
    const PEER: &str = "3p7bfXt9wbTTW2HC7OQ1Nz+DQ8hbeGdNrfx+FG+IK08=";

    fn kept() -> KeptTunnel {
        KeptTunnel::unknown(
            "Office",
            Address::read("10.8.0.2/32").into_iter().collect(),
            vec!["10.8.0.1".parse().unwrap()],
            vec![KeptPeer {
                public_key: PEER.to_owned(),
                endpoint: "vpn.example.com:51820".to_owned(),
                allowed: vec!["0.0.0.0/0".to_owned()],
                keepalive: 25,
                has_a_preshared_key: true,
            }],
        )
    }

    fn page() -> Changing {
        Changing::showing(Tunnel::unknown("Office"), kept())
    }

    fn typed(page: &mut Changing, line: Line, text: &str) {
        page.edit(Asked::Typed(line, text.to_owned()));
    }

    #[test]
    fn what_was_read_and_not_touched_is_nothing_to_save() {
        let page = page();

        assert_eq!(page.changed(), None);

        let change = page.typed.change().unwrap();

        assert_eq!(change.private_key, None);
        assert_eq!(change.peers[0].preshared, Preshared::AsItIs);
        assert_eq!(change.peers[0].was.as_deref(), Some(PEER));
        assert_eq!(change.dns, kept().dns);
    }

    #[test]
    fn every_field_is_checked_as_it_is_typed_and_nothing_wrong_is_saved() {
        for (line, wrong) in [
            (Line::Name, "  "),
            (Line::Addresses, "house"),
            (Line::Dns, "10.8.0.1, not a domain!"),
            (Line::Dns, "fd00::1"),
            (Line::ServerKey(0), "short"),
            (Line::ServerKey(0), ""),
            (Line::Endpoint(0), "vpn.example.com"),
            (Line::Allowed(0), "house"),
            (Line::Keepalive(0), "often"),
            (Line::Port, "70000"),
            (Line::Mtu, "large"),
        ] {
            let mut page = page();

            typed(&mut page, line, wrong);

            assert_eq!(page.changed(), None, "{line:?} {wrong:?}");
        }

        let mut page = page();

        typed(&mut page, Line::Dns, "10.8.0.1, corp.example, ~lab.example");

        assert_eq!(
            page.changed().unwrap().search,
            ["corp.example", "~lab.example"]
        );
    }

    #[test]
    fn the_port_and_the_mtu_are_shown_and_emptied_to_be_chosen_by_itself() {
        let mut kept = kept();

        kept.listen_port = 51820;
        kept.mtu = 1420;

        let mut page = Changing::showing(Tunnel::unknown("Office"), kept);

        assert_eq!(
            (page.typed.listen_port.as_str(), page.typed.mtu.as_str()),
            ("51820", "1420")
        );
        assert_eq!(page.changed(), None);

        typed(&mut page, Line::Port, "");
        typed(&mut page, Line::Mtu, " 1380 ");

        let change = page.changed().unwrap();

        assert_eq!((change.listen_port, change.mtu), (0, 1380));
    }

    #[test]
    fn a_server_is_added_and_taken_away_and_two_have_not_one_key() {
        let mut page = page();

        page.edit(Asked::AddServer);

        assert_eq!(page.changed(), None);

        typed(&mut page, Line::ServerKey(1), PEER);

        assert!(page.typed.trouble(Line::ServerKey(1)).is_some());
        assert_eq!(page.changed(), None);

        typed(&mut page, Line::ServerKey(1), PUBLIC);

        let change = page.changed().unwrap();

        assert_eq!(change.peers.len(), 2);
        assert_eq!(change.peers[1].was, None);

        page.edit(Asked::RemoveServer(0));

        let change = page.changed().unwrap();

        assert_eq!(change.peers.len(), 1);
        assert_eq!(change.peers[0].public_key.reveal(), PUBLIC);
    }

    #[test]
    fn keys_are_replaced_or_taken_away_only_where_that_is_said() {
        let mut page = page();

        page.edit(Asked::DropThePresharedKey(0, true));

        assert_eq!(page.changed().unwrap().peers[0].preshared, Preshared::Gone);

        page.edit(Asked::DropThePresharedKey(0, false));

        assert_eq!(page.changed(), None);

        page.edit(Asked::PresharedKey(0, Secret::of("nonsense")));

        assert_eq!(page.changed(), None);

        page.edit(Asked::PresharedKey(0, Secret::of("")));
        page.edit(Asked::PrivateKey(Secret::of(PRIVATE)));

        assert_eq!(
            page.changed().unwrap().private_key.unwrap().reveal(),
            PRIVATE
        );
        assert_eq!(page.public_key.as_ref().unwrap().reveal(), PUBLIC);
    }

    #[test]
    fn the_private_key_it_has_is_shown_only_once_it_was_asked_for_and_is_gone_when_hidden() {
        let mut page = page();
        let mut desk = Desk::<Message>::default();

        assert!(page.own_key.is_none() && page.public_key.is_none());
        assert!(!format!("{:?}", page.view(false)).contains(PRIVATE));

        page.take(
            Asked::TheKey(3, Ok(Some(Secret::of(PRIVATE)))),
            4,
            &mut desk,
        );

        assert!(page.own_key.is_none(), "of a page that was left");

        page.take(
            Asked::TheKey(4, Ok(Some(Secret::of(PRIVATE)))),
            4,
            &mut desk,
        );

        assert!(format!("{:?}", page.view(false)).contains(PRIVATE));
        assert_eq!(page.public_key.as_ref().unwrap().reveal(), PUBLIC);
        assert_eq!(page.changed(), None);

        page.take(Asked::HideTheKey, 4, &mut desk);

        assert!(page.own_key.is_none() && page.public_key.is_none());
        assert!(!format!("{:?}", page.view(false)).contains(PRIVATE));

        page.take(Asked::TheKey(4, Ok(None)), 4, &mut desk);

        assert!(page.failed.is_some());
    }
    #[test]
    fn a_switch_works_until_network_manager_answers_and_goes_back_where_it_refuses() {
        let (off, blocking) = (
            Ways::default(),
            Ways {
                blocks: true,
                ..Ways::default()
            },
        );
        let mut page = page();
        let mut kept = kept();

        page.turning.begin(off, blocking);

        assert!(page.turning.is_working());
        assert!(page.turning.blocks.is_on(off.blocks));

        page.take(
            Asked::Turned(1, Box::new(Err("Not allowed".to_owned()))),
            1,
            &mut Desk::default(),
        );

        assert!(!page.turning.is_working());
        assert!(!page.turning.blocks.is_on(off.blocks));
        assert_eq!(page.turning.failed.as_deref(), Some("Not allowed"));

        kept.ways = blocking;
        page.turning.begin(off, blocking);
        page.take(
            Asked::Turned(1, Box::new(Ok(kept))),
            1,
            &mut Desk::default(),
        );

        assert!(!page.turning.is_working());
        assert_eq!(page.turning.failed, None);
        assert!(matches!(&page.read, Some(Ok(read)) if read.ways == blocking));
    }

    #[test]
    fn how_long_a_tunnel_is_on_is_told_in_two_measures_at_most() {
        for (seconds, told) in [
            (59, "Less than a minute"),
            (60, "1 min"),
            (9_240, "2 h 34 min"),
            (200_000, "2 d 7 h"),
        ] {
            assert_eq!(lasting(Duration::from_secs(seconds)), told);
        }
    }

    fn sample_program(id: &str, name: &str, about: &str) -> Program {
        Program {
            id: id.to_owned(),
            name: name.to_owned(),
            about: about.to_owned(),
            icon: None,
            window: None,
            command: "/usr/bin/true".to_owned(),
            folder: None,
            needs: None,
            is_in_a_terminal: false,
            group: Group::Internet,
            kind: Kind::Other,
            opens: Vec::new(),
            actions: Vec::new(),
        }
    }

    fn element_text(element: &vde_toolkit::Element<Message>, out: &mut Vec<String>) {
        use vde_toolkit::{Element, Setting};

        match element {
            Element::Text(text) | Element::Prose(text) | Element::Centred(text) => {
                out.push(text.text.clone());
            }

            Element::Setting {
                name,
                about,
                control,
                ..
            } => {
                out.push(name.clone());
                out.push(about.clone());

                match control {
                    Setting::Choice { options, .. } => {
                        for (label, _) in options {
                            out.push(label.clone());
                        }
                    }

                    Setting::Press { text, .. } | Setting::Told(text) => out.push(text.clone()),
                    _ => {}
                }
            }

            Element::Typing(typing) => {
                out.push(typing.text.clone());
                out.push(typing.unless_typed.clone());
            }

            Element::Rows(items) | Element::Several(_, items) | Element::Snug(items) => {
                for item in items {
                    element_text(item, out);
                }
            }

            Element::Card(inner) | Element::Around(_, inner) => element_text(inner, out),
            Element::Area(area) => element_text(&area.inner, out),
            _ => {}
        }
    }

    fn rendered_text(element: &vde_toolkit::Element<Message>) -> String {
        let mut lines = Vec::new();

        element_text(element, &mut lines);
        lines.join("\n")
    }

    #[test]
    fn tunnel_apps_support_all_three_choices_adding_removing_and_uninstalled_programs() {
        let uuid = "7b0f1c5e-0d0b-4c9e-8a51-3f2f5f0f7a11";
        let mut read = kept();

        read.uuid = uuid.to_owned();

        let programs = vec![
            sample_program("org.mozilla.firefox", "Firefox", "Web browser"),
            sample_program("org.gnome.Geary", "Geary", "Email client"),
        ];
        let mut page = Changing::showing(Tunnel::unknown("Office"), read)
            .with_programs(programs)
            .with_nss_resolve(true);
        let mut settings = Settings::default();
        let mut desk = Desk::<Message>::default();
        let faces = Faces::default();

        let view_all = rendered_text(&page.apps(&settings, &faces));

        assert!(view_all.contains("Every app uses this VPN."), "{view_all}");
        assert!(!view_all.contains("Add an app"));

        let change = page
            .take(Asked::SetAppsMode(TunnelAppsMode::Except), 1, &mut desk)
            .unwrap();

        change.make(&mut settings);

        assert_eq!(settings.vpn.tunnels[uuid].mode, TunnelAppsMode::Except);

        let view_except = rendered_text(&page.apps(&settings, &faces));

        assert!(view_except.contains("No apps excluded yet."));
        assert!(view_except.contains("Changes apply the next time an app starts."));
        assert!(
            view_except.contains(
                "The names of sites these apps visit are still looked up through the VPN."
            )
        );
        assert!(view_except.contains(
            "Flatpak apps, background services, and apps that reuse an open window may not follow this rule."
        ));

        page.take(Asked::LookApps("fire".to_owned()), 1, &mut desk);

        let searching = rendered_text(&page.apps(&settings, &faces));

        assert!(searching.contains("Firefox"));
        assert!(!searching.contains("Geary"));

        let add = page
            .take(
                Asked::AddApp("org.mozilla.firefox".to_owned()),
                1,
                &mut desk,
            )
            .unwrap();

        add.make(&mut settings);

        assert_eq!(settings.vpn.tunnels[uuid].apps, ["org.mozilla.firefox"]);
        assert!(page.apps_sought.is_empty());

        let add_missing = page
            .take(Asked::AddApp("org.gone.OldApp".to_owned()), 1, &mut desk)
            .unwrap();

        add_missing.make(&mut settings);

        let with_apps = rendered_text(&page.apps(&settings, &faces));

        assert!(with_apps.contains("Firefox"));
        assert!(with_apps.contains("org.gone.OldApp"));
        assert!(with_apps.contains("No longer installed"));

        let remove_missing = page
            .take(Asked::RemoveApp("org.gone.OldApp".to_owned()), 1, &mut desk)
            .unwrap();

        remove_missing.make(&mut settings);

        assert_eq!(settings.vpn.tunnels[uuid].apps, ["org.mozilla.firefox"]);

        let to_only = page
            .take(Asked::SetAppsMode(TunnelAppsMode::Only), 1, &mut desk)
            .unwrap();

        to_only.make(&mut settings);

        assert_eq!(settings.vpn.tunnels[uuid].mode, TunnelAppsMode::Only);

        let view_only = rendered_text(&page.apps(&settings, &faces));

        assert!(view_only.contains("Only selected apps use this VPN."));

        let remove_firefox = page
            .take(
                Asked::RemoveApp("org.mozilla.firefox".to_owned()),
                1,
                &mut desk,
            )
            .unwrap();

        remove_firefox.make(&mut settings);

        let to_all = page
            .take(Asked::SetAppsMode(TunnelAppsMode::All), 1, &mut desk)
            .unwrap();

        to_all.make(&mut settings);

        assert!(!settings.vpn.tunnels.contains_key(uuid));
    }

    #[test]
    fn every_tunnel_apps_fault_and_missing_dns_warning_is_told_plainly() {
        let uuid = "7b0f1c5e-0d0b-4c9e-8a51-3f2f5f0f7a11";
        let mut read = kept();

        read.uuid = uuid.to_owned();
        read.dns.clear();

        let faces = Faces::default();
        let faults = [
            AppsFault::Dismissed,
            AppsFault::NotAllowed,
            AppsFault::NoHelper,
            AppsFault::KernelFailed,
            AppsFault::CgroupFailed,
            AppsFault::ProfileFailed("NetworkManager refused".to_owned()),
        ];

        for mode in [TunnelAppsMode::Except, TunnelAppsMode::Only] {
            let mut settings = Settings::default();

            settings.vpn.tunnels.insert(
                uuid.to_owned(),
                vde_config::TunnelApps {
                    mode,
                    apps: vec!["org.mozilla.firefox".to_owned()],
                },
            );

            for fault in &faults {
                let page = Changing::showing(Tunnel::unknown("Office"), read.clone())
                    .with_apps_fault(fault.clone());
                let rendered = format!("{:?}", page.apps(&settings, &faces));

                assert!(rendered.contains(&fault.told(mode)), "{mode:?} {fault:?}");

                if mode == TunnelAppsMode::Except {
                    assert!(rendered.contains("Excluded apps still use the VPN."));
                    assert!(!rendered.contains("Direct queries to local resolvers"));
                } else {
                    assert!(
                        rendered.contains("Selected apps will not start while this VPN is on.")
                    );
                    assert!(rendered.contains("Direct queries to local resolvers"));
                }
            }
        }
    }

    #[test]
    fn nsswitch_resolve_warning_is_shown_only_when_resolve_precedes_dns() {
        assert!(super::nsswitch_uses_resolve_before_dns(
            "hosts: files myhostname mdns4_minimal [NOTFOUND=return] resolve [!UNAVAIL=return] dns\n"
        ));
        assert!(super::nsswitch_uses_resolve_before_dns(
            "# hosts: files dns\nhosts: files resolve\n"
        ));
        assert!(!super::nsswitch_uses_resolve_before_dns(
            "hosts: files dns resolve\n"
        ));
        assert!(!super::nsswitch_uses_resolve_before_dns(
            "hosts: files dns myhostname\n"
        ));

        let uuid = "7b0f1c5e-0d0b-4c9e-8a51-3f2f5f0f7a11";
        let mut read = kept();

        read.uuid = uuid.to_owned();

        let mut settings = Settings::default();

        settings.vpn.tunnels.insert(
            uuid.to_owned(),
            vde_config::TunnelApps {
                mode: TunnelAppsMode::Only,
                apps: vec!["org.mozilla.firefox".to_owned()],
            },
        );

        let faces = Faces::default();
        let with_resolve =
            Changing::showing(Tunnel::unknown("Office"), read.clone()).with_nss_resolve(true);

        let text_with = rendered_text(&with_resolve.apps(&settings, &faces));

        assert!(
            text_with
                .contains("The names of sites these apps visit are looked up outside the VPN.")
        );

        let without_resolve =
            Changing::showing(Tunnel::unknown("Office"), read).with_nss_resolve(false);
        let text_without = rendered_text(&without_resolve.apps(&settings, &faces));

        assert!(
            !text_without
                .contains("The names of sites these apps visit are looked up outside the VPN.")
        );
    }
}
