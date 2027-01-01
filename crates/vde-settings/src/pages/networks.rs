pub mod openvpn;
pub mod tunnel;

use std::{
    env,
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
    path::Path,
    rc::Rc,
    thread,
};

use vde_connections::network;
use vde_core::Secret;
use vde_status::{
    Address, Domain, Family, Medium, Metered, Method, OpenVpn, Profile, Proxy, Routes, Saved,
    Tunnel, Values, WireGuard, WireGuardKey, WireGuardPeer, endpoint, is_a_server, longest_prefix,
};
use vde_toolkit::{
    Awaited, Button, Desk, Dialog, Drops, Element, End, Menus, Plate, Post, SecretTyping, Setting,
    Tone, Typing,
    widgets::{Entry, Icon, Question},
};
use vde_words::common;
use vde_work::{Choosing, Rule, Sort};

use crate::{Message, SettingsApp, chosen_by, pages::connections::Connection, sheet::Sheet, words};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Of {
    V4,
    V6,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    Address(Of),
    Prefix(Of),
    Gateway(Of),
    Other(Of, usize),
    Dns,
    Pac,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VpnLine {
    Name,
    Username,
    Addresses,
    Dns,
    ServerKey,
    Endpoint,
    Allowed,
    Keepalive,
}

#[derive(Clone, Debug)]
pub enum Asked {
    Open(Box<Saved>),
    Read(u64, Box<Result<Profile, String>>),
    Back,
    JoinByItself(bool),
    Metered(Metered),
    Method(Of, Method),
    Typed(Line, String),
    AddAddress(Of),
    RemoveAddress(Of, usize),
    OwnDnsOnly(bool),
    Proxy(bool),
    Save,
    Saved(u64, Box<Result<Profile, String>>),
    UseNow,
    Used(u64, Result<(), String>),
    AskToForget,
    Forget,
    Forgot(u64, String, Result<(), String>),
    AskToRemove(Box<Tunnel>),
    Remove(Box<Tunnel>),
    Removed(u64, Result<(), String>),
    OpenTunnel(Box<Tunnel>),
    Tunnel(tunnel::Asked),
    OpenVpnTunnel(openvpn::Asked),
    ChooseAVpnFile(bool),
    ReadVpn(Box<Result<VpnFile, String>>),
    VpnPassword(Secret),
    AddByHand,
    TypedVpn(VpnLine, String),
    PrivateKey(Secret),
    PresharedKey(Secret),
    MakeAKey,
    CopyThePublicKey,
    Add,
    Added(u64, Result<String, String>),
    Close,
}

#[derive(Clone, Debug)]
pub enum VpnFile {
    WireGuard(WireGuard),
    OpenVpn(OpenVpn),
}

#[derive(Clone, Debug, Default)]
struct OfOpenVpn {
    read: OpenVpn,
    username: String,
    password: Secret,
}

#[derive(Clone, Debug, Default)]
struct EditedFamily {
    method: Method,
    address: String,
    prefix: String,
    gateway: String,
    others: Vec<String>,
}

#[derive(Clone, Debug, Default)]
struct Edited {
    joins_by_itself: bool,
    metered: Metered,
    has_a_pac: bool,
    pac: String,
    v4: EditedFamily,
    v6: EditedFamily,
    dns: String,
    ignores_the_networks_dns: bool,
}

struct Open {
    saved: Saved,
    profile: Option<Result<Profile, String>>,
    edited: Edited,
    is_saving: bool,
    is_saved: bool,
    is_using: bool,
    failed: Option<String>,
}

#[derive(Clone, Debug, Default)]
struct ByHand {
    name: String,
    private_key: Secret,
    public_key: Option<WireGuardKey>,
    addresses: String,
    dns: String,
    server_key: String,
    preshared_key: Secret,
    endpoint: String,
    allowed: String,
    keepalive: String,
}

enum What {
    OfAFile(Box<WireGuard>),
    OfOpenVpn(Box<OfOpenVpn>),
    ByHand(Box<ByHand>),
}

struct Adding {
    what: What,
    is_adding: bool,
    failed: Option<String>,
}

enum Changed {
    WireGuard(Box<tunnel::Changing>),
    OpenVpn(Box<openvpn::Changing>),
}

#[derive(Default)]
pub struct Networks {
    open: Option<Open>,
    changing: Option<Changed>,
    adding: Option<Adding>,
    failed: Option<String>,
    turn: u64,
}

impl Changed {
    fn view(&self) -> Element<Message> {
        match self {
            Self::WireGuard(changing) => changing.view(),
            Self::OpenVpn(changing) => changing.view(),
        }
    }
}

impl Of {
    const fn family_of(self, edited: &mut Edited) -> &mut EditedFamily {
        match self {
            Self::V4 => &mut edited.v4,
            Self::V6 => &mut edited.v6,
        }
    }

    fn is_of(self, ip: IpAddr) -> bool {
        ip.is_ipv4() == (self == Self::V4)
    }

    fn any(self) -> IpAddr {
        match self {
            Self::V4 => Ipv4Addr::UNSPECIFIED.into(),
            Self::V6 => Ipv6Addr::UNSPECIFIED.into(),
        }
    }

    fn address(self, text: &str) -> Option<IpAddr> {
        text.trim().parse().ok().filter(|ip| self.is_of(*ip))
    }

    fn other_address(self, text: &str) -> Option<Address> {
        Address::read(text).filter(|address| text.contains('/') && self.is_of(address.ip))
    }
}

impl EditedFamily {
    fn of(family: &Family) -> Self {
        Self {
            method: family.method.clone(),
            address: family
                .address
                .map(|address| address.ip.to_string())
                .unwrap_or_default(),
            prefix: family
                .address
                .map(|address| address.prefix.to_string())
                .unwrap_or_default(),
            gateway: family
                .gateway
                .map(|gateway| gateway.to_string())
                .unwrap_or_default(),
            others: family
                .other_addresses
                .iter()
                .map(Address::to_string)
                .collect(),
        }
    }

    fn values(&self, of: Of, before: &Family) -> Option<Family> {
        if self.method != Method::Fixed {
            return Some(Family {
                method: self.method.clone(),
                ..before.clone()
            });
        }

        let ip = of.address(&self.address)?;
        let gateway = match self.gateway.trim() {
            "" => None,
            typed => Some(of.address(typed)?),
        };

        Some(Family {
            method: Method::Fixed,
            address: Some(Address {
                ip,
                prefix: Address::prefix_of(ip, &self.prefix)?,
            }),
            gateway,
            other_addresses: self
                .others
                .iter()
                .filter(|typed| !typed.trim().is_empty())
                .map(|typed| of.other_address(typed))
                .collect::<Option<_>>()?,
        })
    }
}

impl Edited {
    fn of(values: &Values) -> Self {
        let (has_a_pac, pac) = match &values.proxy {
            Proxy::None => (false, String::new()),
            Proxy::Pac(url) => (true, url.clone()),
        };

        Self {
            joins_by_itself: values.joins_by_itself,
            metered: values.metered,
            has_a_pac,
            pac,
            v4: EditedFamily::of(&values.v4),
            v6: EditedFamily::of(&values.v6),
            dns: values.dns.join(", "),
            ignores_the_networks_dns: values.ignores_the_networks_dns,
        }
    }

    fn family(&self, of: Of) -> &EditedFamily {
        match of {
            Of::V4 => &self.v4,
            Of::V6 => &self.v6,
        }
    }

    fn values(&self, before: &Values) -> Option<Values> {
        let lines = [
            Line::Address(Of::V4),
            Line::Prefix(Of::V4),
            Line::Gateway(Of::V4),
            Line::Address(Of::V6),
            Line::Prefix(Of::V6),
            Line::Gateway(Of::V6),
            Line::Dns,
            Line::Pac,
        ];
        let others = [Of::V4, Of::V6]
            .into_iter()
            .flat_map(|of| (0..self.family(of).others.len()).map(move |at| Line::Other(of, at)));

        if lines
            .into_iter()
            .chain(others)
            .any(|line| self.trouble(line).is_some())
        {
            return None;
        }

        Some(Values {
            joins_by_itself: self.joins_by_itself,
            metered: self.metered,
            proxy: if self.has_a_pac {
                Proxy::Pac(self.pac.trim().to_owned())
            } else {
                Proxy::None
            },
            v4: self.v4.values(Of::V4, &before.v4)?,
            v6: self.v6.values(Of::V6, &before.v6)?,
            dns: listed(&self.dns),
            ignores_the_networks_dns: self.ignores_the_networks_dns,
        })
    }

    fn trouble(&self, line: Line) -> Option<String> {
        let is_fixed = |of| self.family(of).method == Method::Fixed;

        match line {
            Line::Address(of) => (is_fixed(of) && of.address(&self.family(of).address).is_none())
                .then(|| match of {
                    Of::V4 => words::network_bad_address().to_owned(),
                    Of::V6 => words::network_bad_address_v6().to_owned(),
                }),

            Line::Prefix(of) => (is_fixed(of)
                && Address::prefix_of(of.any(), &self.family(of).prefix).is_none())
            .then(|| words::network_bad_prefix(longest_prefix(of.any()))),

            Line::Gateway(of) => {
                let typed = self.family(of).gateway.trim();

                (is_fixed(of) && !typed.is_empty() && of.address(typed).is_none())
                    .then(|| words::network_bad_gateway().to_owned())
            }

            Line::Other(of, at) => {
                let typed = self.family(of).others.get(at)?.trim();

                (is_fixed(of) && !typed.is_empty() && of.other_address(typed).is_none()).then(
                    || match of {
                        Of::V4 => words::network_bad_other_address().to_owned(),
                        Of::V6 => words::network_bad_other_address_v6().to_owned(),
                    },
                )
            }

            Line::Dns => listed(&self.dns).iter().find_map(|server| {
                let Some(is_v4) = is_a_server(server) else {
                    return Some(words::network_bad_server(server));
                };
                let of = if is_v4 { Of::V4 } else { Of::V6 };

                (self.family(of).method == Method::Off).then(|| match of {
                    Of::V4 => words::network_v4_is_off().to_owned(),
                    Of::V6 => words::network_v6_is_off().to_owned(),
                })
            }),

            Line::Pac => (self.has_a_pac && !is_a_pac_address(self.pac.trim()))
                .then(|| words::network_bad_url().to_owned()),
        }
    }
}

impl Open {
    fn read_values(&self) -> Option<&Values> {
        match &self.profile {
            Some(Ok(profile)) => Some(&profile.values),
            _ => None,
        }
    }

    fn changed(&self) -> Option<Values> {
        let before = self.read_values()?;

        self.edited
            .values(before)
            .filter(|values| values != before && !self.is_saving)
    }

    fn took(&mut self, profile: Result<Profile, String>) {
        if let Ok(profile) = &profile {
            self.edited = Edited::of(&profile.values);
        }

        self.profile = Some(profile);
    }
}

impl ByHand {
    fn trouble(&self, line: VpnLine) -> Option<&'static str> {
        let has = |typed: &str| !typed.trim().is_empty();

        match line {
            VpnLine::Name | VpnLine::Username => None,

            VpnLine::Addresses => (has(&self.addresses) && addresses_of(&self.addresses).is_none())
                .then(words::vpn_bad_addresses),

            VpnLine::Dns => listed(&self.dns)
                .iter()
                .any(|server| server.parse::<IpAddr>().is_err())
                .then(words::vpn_bad_dns),

            VpnLine::ServerKey => (has(&self.server_key)
                && WireGuardKey::read(&self.server_key).is_none())
            .then(words::vpn_bad_key),

            VpnLine::Endpoint => (has(&self.endpoint) && endpoint(&self.endpoint).is_none())
                .then(words::vpn_bad_endpoint),

            VpnLine::Allowed => (has(&self.allowed) && addresses_of(&self.allowed).is_none())
                .then(words::vpn_bad_addresses),

            VpnLine::Keepalive => (has(&self.keepalive)
                && self.keepalive.trim().parse::<u16>().is_err())
            .then(words::vpn_bad_number),
        }
    }

    fn private_key_trouble(&self) -> Option<&'static str> {
        (!self.private_key.is_empty() && self.public_key.is_none()).then(words::vpn_bad_key)
    }

    fn preshared_key_trouble(&self) -> Option<&'static str> {
        (!self.preshared_key.is_empty()
            && WireGuardKey::read(self.preshared_key.reveal()).is_none())
        .then(words::vpn_bad_key)
    }

    fn made(&self) -> Option<WireGuard> {
        let lines = [
            VpnLine::Addresses,
            VpnLine::Dns,
            VpnLine::ServerKey,
            VpnLine::Endpoint,
            VpnLine::Allowed,
            VpnLine::Keepalive,
        ];
        let name = self.name.trim();

        if name.is_empty()
            || lines.into_iter().any(|line| self.trouble(line).is_some())
            || self.preshared_key_trouble().is_some()
        {
            return None;
        }

        let addresses = addresses_of(&self.addresses)?;
        let allowed = addresses_of(&self.allowed)?;
        let preshared_key = match self.preshared_key.is_empty() {
            true => None,
            false => Some(WireGuardKey::read(self.preshared_key.reveal())?),
        };

        let peer = WireGuardPeer {
            public_key: WireGuardKey::read(&self.server_key)?,
            preshared_key,
            endpoint: Some(endpoint(&self.endpoint)?),
            allowed,
            keepalive: self.keepalive.trim().parse().unwrap_or(0),
        };

        self.public_key.as_ref()?;

        Some(WireGuard {
            name: name.to_owned(),
            private_key: WireGuardKey::read(self.private_key.reveal())?,
            addresses,
            dns: listed(&self.dns)
                .iter()
                .filter_map(|server| server.parse().ok())
                .collect(),
            routes: Routes::OfThePeers,
            peers: vec![peer],
            ..WireGuard::default()
        })
    }

    fn set_the_private_key(&mut self, key: Secret) {
        self.public_key = WireGuardKey::read(key.reveal()).and_then(|key| key.public());
        self.private_key = key;
    }
}

impl Adding {
    fn made(&self) -> Option<VpnFile> {
        match &self.what {
            What::OfAFile(read) => {
                (!read.name.trim().is_empty()).then(|| VpnFile::WireGuard((**read).clone()))
            }

            What::OfOpenVpn(of) => {
                let is_named = !of.read.wants_a_name || !of.username.trim().is_empty();

                (!of.read.name.trim().is_empty() && is_named)
                    .then(|| VpnFile::OpenVpn(of.read.clone()))
            }

            What::ByHand(by_hand) => by_hand.made().map(VpnFile::WireGuard),
        }
    }
}

impl Networks {
    #[cfg(test)]
    pub fn showing(profile: Profile, is_saved: bool) -> Self {
        Self {
            open: Some(Open {
                saved: profile.saved.clone(),
                edited: Edited::of(&profile.values),
                profile: Some(Ok(profile)),
                is_saving: false,
                is_saved,
                is_using: false,
                failed: None,
            }),
            ..Self::default()
        }
    }

    #[cfg(test)]
    pub fn changing_open_vpn(changing: openvpn::Changing) -> Self {
        Self {
            changing: Some(Changed::OpenVpn(Box::new(changing))),
            ..Self::default()
        }
    }

    #[cfg(test)]
    pub fn changing(changing: tunnel::Changing) -> Self {
        Self {
            changing: Some(Changed::WireGuard(Box::new(changing))),
            ..Self::default()
        }
    }

    pub fn leave(&mut self) {
        self.open = None;
        self.changing = None;
        self.adding = None;
        self.failed = None;
        self.turn += 1;
    }

    pub fn take(&mut self, asked: Asked, desk: &mut Desk<Message>) {
        match asked {
            Asked::Open(saved) => self.open(*saved, desk.post()),

            Asked::Read(turn, profile) => {
                if let Some(open) = self.open_in(turn) {
                    open.took(*profile);
                }
            }

            Asked::Back => {
                self.open = None;
                self.changing = None;
                self.turn += 1;
            }

            Asked::Save => self.save(desk.post()),

            Asked::Saved(turn, profile) => {
                if let Some(open) = self.open_in(turn) {
                    open.is_saving = false;

                    match *profile {
                        Ok(profile) => {
                            open.took(Ok(profile));
                            open.is_saved = true;
                        }

                        Err(why) => open.failed = Some(why),
                    }
                }
            }

            Asked::UseNow => self.use_now(desk.post()),

            Asked::Used(turn, done) => {
                if let Some(open) = self.open_in(turn) {
                    open.is_using = false;

                    match done {
                        Ok(()) => open.is_saved = false,
                        Err(why) => open.failed = Some(why),
                    }
                }
            }

            Asked::AskToForget => {
                if let Some(open) = &self.open {
                    desk.ask(
                        Question::new(
                            words::network_forget_title(&open.saved.name),
                            words::network_forget_about().to_owned(),
                            common::forget(),
                            Message::Networks(Asked::Forget),
                        )
                        .or(common::cancel())
                        .unless_sure(),
                    );
                }
            }

            Asked::Forget => self.forget(desk.post()),

            Asked::Forgot(turn, name, done) => match done {
                Ok(()) => {
                    if self.turn == turn {
                        self.open = None;
                    }

                    desk.say(words::network_forgotten(&name));
                }

                Err(why) => match self.open_in(turn) {
                    Some(open) => open.failed = Some(why),
                    None => desk.say(why),
                },
            },

            Asked::AskToRemove(tunnel) => {
                self.failed = None;
                desk.ask(removal(*tunnel));
            }

            Asked::Remove(tunnel) => {
                let (turn, post) = (self.turn, desk.post());

                tunnel.remove(move |done| {
                    let done = done.map_err(|why| why.to_string());

                    post.send(Message::Networks(Asked::Removed(turn, done)));
                });
            }

            Asked::Removed(turn, done) => match (done, &mut self.changing) {
                (Ok(()), _) if turn != self.turn => {}
                (Err(why), _) if turn != self.turn => desk.say(why),

                (Ok(()), _) => {
                    self.changing = None;
                    self.failed = None;
                }

                (Err(why), Some(Changed::WireGuard(changing))) => changing.fail(why),
                (Err(why), Some(Changed::OpenVpn(changing))) => changing.fail(why),
                (Err(why), None) => self.failed = Some(why),
            },

            Asked::OpenTunnel(of) => {
                self.turn += 1;
                self.failed = None;

                self.changing = Some(if of.is_openvpn {
                    let changing = openvpn::Changing::of(*of);

                    changing.read(self.turn, desk.post());
                    Changed::OpenVpn(Box::new(changing))
                } else {
                    let changing = tunnel::Changing::of(*of);

                    changing.read(self.turn, desk.post());
                    Changed::WireGuard(Box::new(changing))
                });
            }

            Asked::Tunnel(asked) => {
                if let Some(Changed::WireGuard(changing)) = &mut self.changing {
                    changing.take(asked, self.turn, desk);
                }
            }

            Asked::OpenVpnTunnel(asked) => {
                if let Some(Changed::OpenVpn(changing)) = &mut self.changing {
                    changing.take(asked, self.turn, desk);
                }
            }

            Asked::ChooseAVpnFile(takes_openvpn) => {
                choose_a_vpn_file(takes_openvpn, desk.post());
            }

            Asked::ReadVpn(read) => match *read {
                Ok(VpnFile::WireGuard(read)) => self.begin_to_add(What::OfAFile(Box::new(read))),

                Ok(VpnFile::OpenVpn(read)) => {
                    self.begin_to_add(What::OfOpenVpn(Box::new(OfOpenVpn {
                        read,
                        ..OfOpenVpn::default()
                    })));
                }

                Err(why) => self.failed = Some(why),
            },

            Asked::AddByHand => self.begin_to_add(What::ByHand(Box::new(ByHand {
                allowed: "0.0.0.0/0, ::/0".to_owned(),
                ..ByHand::default()
            }))),

            Asked::MakeAKey => match WireGuardKey::made() {
                Ok(key) => {
                    if let Some(by_hand) = self.by_hand() {
                        by_hand.set_the_private_key(Secret::of(key.reveal()));
                    }
                }

                Err(_) => desk.say(words::vpn_key_failed()),
            },

            Asked::CopyThePublicKey => {
                let key = self
                    .by_hand()
                    .and_then(|by_hand| by_hand.public_key.clone());

                if let Some(key) = key {
                    desk.copy(key.reveal().to_owned());
                    desk.say(words::copied());
                }
            }

            Asked::Add => self.add(desk.post()),

            Asked::Added(turn, done) => match done {
                Ok(name) => {
                    if self.turn == turn {
                        self.adding = None;
                    }

                    desk.say(words::vpn_added(&name));
                }

                Err(why) => match self.adding.as_mut().filter(|_| self.turn == turn) {
                    Some(adding) => {
                        adding.is_adding = false;
                        adding.failed = Some(why);
                    }

                    None => self.failed = Some(why),
                },
            },

            Asked::Close => {
                self.adding = None;
                self.turn += 1;
            }

            asked => self.edit(asked),
        }
    }

    fn edit(&mut self, asked: Asked) {
        if let Some(adding) = &mut self.adding {
            match (asked, &mut adding.what) {
                (Asked::TypedVpn(VpnLine::Name, name), What::OfAFile(read)) => read.name = name,
                (Asked::TypedVpn(VpnLine::Name, name), What::OfOpenVpn(of)) => of.read.name = name,

                (Asked::TypedVpn(VpnLine::Username, name), What::OfOpenVpn(of)) => {
                    of.username = name;
                }

                (Asked::VpnPassword(password), What::OfOpenVpn(of)) => of.password = password,

                (Asked::TypedVpn(line, text), What::ByHand(by_hand)) => {
                    let typed = match line {
                        VpnLine::Name | VpnLine::Username => &mut by_hand.name,
                        VpnLine::Addresses => &mut by_hand.addresses,
                        VpnLine::Dns => &mut by_hand.dns,
                        VpnLine::ServerKey => &mut by_hand.server_key,
                        VpnLine::Endpoint => &mut by_hand.endpoint,
                        VpnLine::Allowed => &mut by_hand.allowed,
                        VpnLine::Keepalive => &mut by_hand.keepalive,
                    };

                    *typed = text;
                }

                (Asked::PrivateKey(key), What::ByHand(by_hand)) => {
                    by_hand.set_the_private_key(key);
                }

                (Asked::PresharedKey(key), What::ByHand(by_hand)) => by_hand.preshared_key = key,
                _ => {}
            }

            adding.failed = None;
            return;
        }

        let Some(open) = &mut self.open else {
            return;
        };
        let edited = &mut open.edited;

        match asked {
            Asked::JoinByItself(joins) => edited.joins_by_itself = joins,
            Asked::Metered(metered) => edited.metered = metered,
            Asked::OwnDnsOnly(ignores) => edited.ignores_the_networks_dns = ignores,
            Asked::Proxy(has_a_pac) => edited.has_a_pac = has_a_pac,

            Asked::Method(of, method) => {
                let family = of.family_of(edited);

                if method == Method::Fixed && family.prefix.is_empty() {
                    family.prefix = match of {
                        Of::V4 => "24".to_owned(),
                        Of::V6 => "64".to_owned(),
                    };
                }

                family.method = method;
            }

            Asked::Typed(line, text) => {
                let typed = match line {
                    Line::Address(of) => &mut of.family_of(edited).address,
                    Line::Prefix(of) => &mut of.family_of(edited).prefix,
                    Line::Gateway(of) => &mut of.family_of(edited).gateway,
                    Line::Other(of, at) => match of.family_of(edited).others.get_mut(at) {
                        Some(other) => other,
                        None => return,
                    },
                    Line::Dns => &mut edited.dns,
                    Line::Pac => &mut edited.pac,
                };

                *typed = text;
            }

            Asked::AddAddress(of) => of.family_of(edited).others.push(String::new()),

            Asked::RemoveAddress(of, at) => {
                let others = &mut of.family_of(edited).others;

                if at < others.len() {
                    others.remove(at);
                }
            }

            _ => return,
        }

        open.failed = None;
        open.is_saved = false;
    }

    fn open_in(&mut self, turn: u64) -> Option<&mut Open> {
        self.open.as_mut().filter(|_| self.turn == turn)
    }

    fn by_hand(&mut self) -> Option<&mut ByHand> {
        match &mut self.adding.as_mut()?.what {
            What::ByHand(by_hand) => Some(by_hand),
            What::OfAFile(_) | What::OfOpenVpn(_) => None,
        }
    }

    fn open(&mut self, saved: Saved, post: Post<Message>) {
        self.turn += 1;
        self.failed = None;
        self.open = Some(Open {
            saved: saved.clone(),
            profile: None,
            edited: Edited::default(),
            is_saving: false,
            is_saved: false,
            is_using: false,
            failed: None,
        });

        let turn = self.turn;

        saved.read(move |read| {
            let read = read.map_err(|why| why.to_string());

            post.send(Message::Networks(Asked::Read(turn, Box::new(read))));
        });
    }

    fn save(&mut self, post: Post<Message>) {
        let turn = self.turn;
        let Some(open) = &mut self.open else {
            return;
        };
        let (Some(values), Some(Ok(profile))) = (open.changed(), open.profile.clone()) else {
            return;
        };

        open.is_saving = true;
        open.failed = None;

        profile.save(values, move |saved| {
            let saved = saved.map_err(|why| why.to_string());

            post.send(Message::Networks(Asked::Saved(turn, Box::new(saved))));
        });
    }

    fn use_now(&mut self, post: Post<Message>) {
        let turn = self.turn;
        let Some(open) = self.open.as_mut().filter(|open| !open.is_using) else {
            return;
        };

        open.is_using = true;
        open.failed = None;

        open.saved.clone().use_now(move |done| {
            let done = done.map_err(|why| why.to_string());

            post.send(Message::Networks(Asked::Used(turn, done)));
        });
    }

    fn forget(&mut self, post: Post<Message>) {
        let turn = self.turn;
        let Some(open) = &self.open else {
            return;
        };
        let saved = open.saved.clone();
        let name = saved.name.clone();

        saved.forget(move |done| {
            let done = done.map_err(|why| why.to_string());

            post.send(Message::Networks(Asked::Forgot(turn, name, done)));
        });
    }

    fn begin_to_add(&mut self, what: What) {
        self.turn += 1;
        self.failed = None;
        self.adding = Some(Adding {
            what,
            is_adding: false,
            failed: None,
        });
    }

    fn add(&mut self, post: Post<Message>) {
        let turn = self.turn;
        let Some(adding) = self.adding.as_mut().filter(|adding| !adding.is_adding) else {
            return;
        };
        let Some(made) = adding.made() else {
            return;
        };

        adding.is_adding = true;
        adding.failed = None;

        let added = move |done: Result<String, String>| {
            post.send(Message::Networks(Asked::Added(turn, done)));
        };

        match (made, &adding.what) {
            (VpnFile::OpenVpn(read), What::OfOpenVpn(of)) => read.add(
                of.username.trim().to_owned(),
                of.password.clone(),
                move |done| added(done.map_err(|why| why.to_string())),
            ),

            (VpnFile::WireGuard(made), _) => {
                made.add(move |done| added(done.map_err(|why| why.to_string())));
            }

            (VpnFile::OpenVpn(_), _) => {}
        }
    }

    pub fn dialog(&self) -> Option<Dialog<Message>> {
        const WIDE: f32 = 420.0;
        const TALLEST: f32 = 720.0;

        let adding = self.adding.as_ref()?;
        let mut parts = match &adding.what {
            What::OfAFile(read) => of_a_file(read),
            What::OfOpenVpn(of) => of_openvpn(of),
            What::ByHand(by_hand) => typed_by_hand(by_hand),
        };

        if let Some(why) = &adding.failed {
            parts.push(Element::prose(why, Tone::Danger));
        }

        let add = Element::Button(Button {
            text: words::vpn_add().to_owned(),
            icon: None,
            is_main: true,
            means: (!adding.is_adding && adding.made().is_some())
                .then_some(Message::Networks(Asked::Add)),
        });
        let answers = Element::answers(vec![
            Element::button(common::not_now(), Message::Networks(Asked::Close)),
            add,
        ]);

        parts.push(answers);

        Some(Dialog {
            title: words::vpn_add_title().to_owned(),
            icon: Icon::Shield,
            view: Element::no_taller_than(TALLEST, "vpn", Element::column(parts)),
            wide: WIDE,
            tall: 0.0,
            closed: Message::Networks(Asked::Close),
        })
    }
}

fn removal(tunnel: Tunnel) -> Question<Message> {
    Question::new(
        words::vpn_remove_title(&tunnel.name),
        words::vpn_remove_about().to_owned(),
        words::vpn_remove_yes(),
        Message::Networks(Asked::Remove(Box::new(tunnel))),
    )
    .or(common::cancel())
    .unless_sure()
}

pub fn fill(sheet: &mut Sheet, app: &SettingsApp) {
    if let Some(changing) = &app.networks.changing {
        sheet.free("", changing.view());
        return;
    }

    if let Some(open) = &app.networks.open {
        sheet.free("", details(open));
        return;
    }

    if let Some(view) = app.connections.view(Connection::Network) {
        sheet.free("", view);
    }

    let Some(around) = app.connections.around() else {
        return;
    };

    if !around.saved.is_empty() {
        let rows = around.saved.iter().map(saved_plate).collect();

        sheet.free(words::network_saved(), Element::column(rows));
    }

    let mut rows: Vec<Element<Message>> = around
        .tunnels
        .iter()
        .map(|tunnel| tunnel_row(tunnel, &app.connections.tunnel(&tunnel.name)))
        .collect();

    for why in app
        .connections
        .tunnel_failed()
        .into_iter()
        .chain(app.networks.failed.as_deref())
    {
        rows.push(Element::prose(why, Tone::Danger));
    }

    rows.push(Element::row(vec![
        Element::button(
            words::vpn_from_a_file(),
            Message::Networks(Asked::ChooseAVpnFile(around.takes_openvpn)),
        ),
        Element::button(words::vpn_by_hand(), Message::Networks(Asked::AddByHand)),
        Element::Spread,
    ]));
    sheet.free("VPN", Element::column(rows));
}

fn saved_plate(saved: &Saved) -> Element<Message> {
    let (icon, kind) = match saved.medium {
        Medium::Wireless => (Icon::Strong, "Wi-Fi"),
        Medium::Wired => (Icon::Cable, words::network_cable()),
    };
    let about = if saved.is_active {
        words::network_connected()
    } else {
        kind
    };

    Element::Plate(Plate {
        about: about.to_owned(),
        end: End::Icon(Icon::Right),
        is_chosen: saved.is_active,
        means: Some(Message::Networks(Asked::Open(Box::new(saved.clone())))),
        ..Plate::of(icon, &saved.name)
    })
}

fn tunnel_row(tunnel: &Tunnel, awaited: &Awaited) -> Element<Message> {
    let turned = Message::Network(network::Asked::Turned(Box::new(tunnel.clone())));
    let remove = Message::Networks(Asked::AskToRemove(Box::new(tunnel.clone())));
    let of_the_menu = remove.clone();
    let menu: Menus<Message> = Rc::new(move || {
        vec![vec![Entry {
            means: of_the_menu.clone(),
            icon: Icon::Trash,
            text: words::vpn_remove().to_owned(),
            about: String::new(),
            chords: Vec::new(),
            marked: None,
        }]]
    });
    let sign = if awaited.is_on(tunnel.is_open) {
        Icon::Shield
    } else {
        Icon::Unshielded
    };

    let plate = Element::Plate(Plate {
        about: awaited.word().unwrap_or_default().to_owned(),
        end: awaited.end_of_a_plate(tunnel.is_open, turned),
        menu: Some(menu),
        ..Plate::of(sign, &tunnel.name)
    });
    let change = if tunnel.is_wireguard || tunnel.is_openvpn {
        let open = Message::Networks(Asked::OpenTunnel(Box::new(tunnel.clone())));

        Element::icon(Icon::Pencil, Some(open)).told(words::vpn_change())
    } else {
        Element::icon(Icon::Blank, None)
    };

    Element::row(vec![
        plate,
        change,
        Element::icon(Icon::Trash, Some(remove)).told(words::vpn_remove()),
    ])
}

fn details(open: &Open) -> Element<Message> {
    let back =
        Element::icon(Icon::Back, Some(Message::Networks(Asked::Back))).told(words::network_back());
    let head = Element::row(vec![
        back,
        Element::heading(open.saved.name.clone()),
        Element::Spread,
    ]);
    let mut parts = vec![head];

    match &open.profile {
        None => {
            parts.push(Element::toned(words::network_reading(), Tone::Faint));
            return Element::column(parts);
        }

        Some(Err(why)) => {
            parts.push(Element::prose(why, Tone::Danger));
            return Element::column(parts);
        }

        Some(Ok(_)) => {}
    }

    let edited = &open.edited;
    let metered = [
        (words::network_as_it_says(), Metered::AsTheNetworkSays),
        (words::network_yes(), Metered::Yes),
        (words::network_no(), Metered::No),
    ];

    parts.push(Element::Rows(vec![
        Element::setting(
            words::network_join_by_itself(),
            words::network_join_by_itself_about(),
            Setting::Switch {
                is_on: edited.joins_by_itself,
                turned: Message::Networks(Asked::JoinByItself(!edited.joins_by_itself)),
            },
            None,
        ),
        Element::setting(
            words::network_metered(),
            words::network_metered_about(),
            drops(&metered, &edited.metered, Asked::Metered),
            None,
        ),
    ]));

    for (of, name) in [(Of::V4, "IPv4"), (Of::V6, "IPv6")] {
        parts.push(Element::label(name));
        parts.push(Element::Rows(family_rows(open, of)));
    }

    parts.push(Element::label("DNS"));
    parts.push(Element::Rows(vec![
        line_row(open, words::network_dns(), "", Line::Dns),
        Element::setting(
            words::network_own_dns_only(),
            "",
            Setting::Switch {
                is_on: edited.ignores_the_networks_dns,
                turned: Message::Networks(Asked::OwnDnsOnly(!edited.ignores_the_networks_dns)),
            },
            None,
        ),
    ]));

    let proxies = [(common::none(), false), (words::network_pac(), true)];
    let mut proxy = vec![Element::setting(
        words::network_proxy(),
        "",
        drops(&proxies, &edited.has_a_pac, Asked::Proxy),
        None,
    )];

    if edited.has_a_pac {
        proxy.push(line_row(open, words::network_pac_address(), "", Line::Pac));
    }

    parts.push(Element::label(words::network_proxy()));
    parts.push(Element::Rows(proxy));

    if let Some(why) = &open.failed {
        parts.push(Element::prose(why, Tone::Danger));
    }

    if open.is_saved {
        let use_now = Element::Button(Button {
            text: words::network_use_now().to_owned(),
            icon: None,
            is_main: true,
            means: (!open.is_using).then_some(Message::Networks(Asked::UseNow)),
        });

        parts.push(Element::prose(words::network_saved_line(), Tone::Faint));
        parts.push(Element::answers(vec![use_now]));
    }

    let save = Element::Button(Button {
        text: common::save().to_owned(),
        icon: None,
        is_main: !open.is_saved,
        means: open.changed().map(|_| Message::Networks(Asked::Save)),
    });

    parts.push(Element::row(vec![
        Element::button(
            words::network_forget(),
            Message::Networks(Asked::AskToForget),
        ),
        Element::Spread,
        save,
    ]));

    Element::column(parts)
}

fn family_rows(open: &Open, of: Of) -> Vec<Element<Message>> {
    let edited = open.edited.family(of);
    let mut methods = vec![
        (words::network_automatic(), Method::Automatic),
        (words::network_fixed(), Method::Fixed),
        (common::off(), Method::Off),
    ];
    let as_it_is = open
        .read_values()
        .map(|values| match of {
            Of::V4 => values.v4.method.clone(),
            Of::V6 => values.v6.method.clone(),
        })
        .filter(|method| matches!(method, Method::Other(_)));

    methods.extend(as_it_is.map(|method| (words::network_other(), method)));

    let mut rows = vec![Element::setting(
        words::network_addresses(),
        "",
        drops(&methods, &edited.method, move |method| {
            Asked::Method(of, method)
        }),
        None,
    )];

    if edited.method == Method::Fixed {
        rows.extend([
            line_row(open, words::network_address(), "", Line::Address(of)),
            line_row(
                open,
                words::network_prefix(),
                match of {
                    Of::V4 => words::network_prefix_about(),
                    Of::V6 => words::network_prefix_about_v6(),
                },
                Line::Prefix(of),
            ),
            line_row(open, words::network_gateway(), "", Line::Gateway(of)),
        ]);

        rows.extend((0..edited.others.len()).map(|at| other_row(open, of, at)));
        rows.push(Element::row(vec![
            Element::Spread,
            Element::button(
                words::network_add_address(),
                Message::Networks(Asked::AddAddress(of)),
            ),
        ]));
    }

    rows
}

fn drops<T: PartialEq + Clone + 'static>(
    options: &[(&str, T)],
    chosen: &T,
    means: impl Fn(T) -> Asked,
) -> Setting<Message> {
    let text = options
        .iter()
        .find(|(_, value)| value == chosen)
        .map(|(name, _)| (*name).to_owned())
        .unwrap_or_default();
    let entries: Vec<Entry<Message>> = options
        .iter()
        .map(|(name, value)| Entry {
            means: Message::Networks(means(value.clone())),
            icon: if value == chosen {
                Icon::Check
            } else {
                Icon::Blank
            },
            text: (*name).to_owned(),
            about: String::new(),
            chords: Vec::new(),
            marked: None,
        })
        .collect();

    Setting::Drops {
        text,
        drops: Drops::Menu(Rc::new(move || vec![entries.clone()])),
    }
}

fn other_row(open: &Open, of: Of, at: usize) -> Element<Message> {
    let remove = Element::icon(
        Icon::Trash,
        Some(Message::Networks(Asked::RemoveAddress(of, at))),
    )
    .told(words::network_remove_address());
    let row = line_row(
        open,
        words::network_other_address(),
        "",
        Line::Other(of, at),
    );

    Element::row(vec![row, remove])
}

fn line_row(open: &Open, name: &str, about: &str, line: Line) -> Element<Message> {
    let edited = &open.edited;
    let other = |of: Of, at: usize| {
        let key = match of {
            Of::V4 => format!("v4 other {at}"),
            Of::V6 => format!("v6 other {at}"),
        };
        let text = edited
            .family(of)
            .others
            .get(at)
            .cloned()
            .unwrap_or_default();

        (key, text)
    };
    let fixed = |key: &str, text: &String| (key.to_owned(), text.clone());

    let (key, text) = match line {
        Line::Other(of, at) => other(of, at),
        Line::Address(Of::V4) => fixed("v4 address", &edited.v4.address),
        Line::Address(Of::V6) => fixed("v6 address", &edited.v6.address),
        Line::Prefix(Of::V4) => fixed("v4 prefix", &edited.v4.prefix),
        Line::Prefix(Of::V6) => fixed("v6 prefix", &edited.v6.prefix),
        Line::Gateway(Of::V4) => fixed("v4 gateway", &edited.v4.gateway),
        Line::Gateway(Of::V6) => fixed("v6 gateway", &edited.v6.gateway),
        Line::Dns => fixed("dns servers", &edited.dns),
        Line::Pac => fixed("pac address", &edited.pac),
    };
    let field = Typing {
        key,
        text,
        unless_typed: match line {
            Line::Dns => "9.9.9.9, 2620:fe::fe".to_owned(),
            Line::Pac => words::network_pac_from_the_network().to_owned(),
            Line::Other(Of::V4, _) => "192.168.1.41/24".to_owned(),
            Line::Other(Of::V6, _) => "fd00::41/64".to_owned(),
            _ => String::new(),
        },
        icon: None,
        takes_the_keys: false,
        is_wide: false,
        selects: None,
        typed: Rc::new(move |text| Message::Networks(Asked::Typed(line, text))),
        entered: open.changed().map(|_| Message::Networks(Asked::Save)),
    };
    let setting = Element::setting(name, about, Setting::Typed(field), None);

    match edited.trouble(line) {
        Some(trouble) => Element::column(vec![setting, Element::prose(trouble, Tone::Danger)]),

        None => setting,
    }
}

fn of_a_file(read: &WireGuard) -> Vec<Element<Message>> {
    const SHOWN: usize = 4;

    let shortened = |all: Vec<String>| {
        let more = all.len() > SHOWN;
        let mut shown = all.into_iter().take(SHOWN).collect::<Vec<_>>().join(", ");

        if more {
            shown.push_str(", …");
        }

        shown
    };
    let allowed: Vec<String> = read
        .peers
        .iter()
        .flat_map(|peer| peer.allowed.iter().map(Address::to_string))
        .collect();
    let takes_all = read
        .peers
        .iter()
        .any(|peer| peer.allowed.iter().any(|address| address.prefix == 0));
    let servers = read
        .peers
        .iter()
        .filter_map(|peer| peer.endpoint.clone())
        .collect();

    let mut facts = vec![
        (words::vpn_server().to_owned(), shortened(servers)),
        (
            words::vpn_address().to_owned(),
            shortened(read.addresses.iter().map(Address::to_string).collect()),
        ),
    ];

    if !read.dns.is_empty() {
        let dns = read.dns.iter().map(IpAddr::to_string);
        let names = read.search.iter().map(Domain::name).map(str::to_owned);

        facts.push((
            words::network_dns().to_owned(),
            shortened(dns.chain(names).collect()),
        ));
    }

    let goes = if takes_all {
        words::vpn_everything().to_owned()
    } else {
        words::vpn_only(shortened(allowed))
    };
    let mut parts = name_parts(&read.name);

    parts.push(Element::Facts(facts));
    parts.push(Element::prose(goes, Tone::Plain));

    if !read.commands.is_empty() {
        let commands = read.commands.join(", ");

        parts.push(Element::prose(
            words::vpn_left_commands(commands),
            Tone::Warning,
        ));
    }

    if read.names_a_table {
        parts.push(Element::prose(words::vpn_left_table(), Tone::Warning));
    }

    if !read.dns_without_an_address().is_empty() {
        parts.push(Element::prose(words::vpn_left_dns(), Tone::Warning));
    }

    parts
}

fn of_openvpn(of: &OfOpenVpn) -> Vec<Element<Message>> {
    const SHOWN: usize = 4;

    let read = &of.read;
    let protocol = if read.server_is_reached_by_tcp() {
        "TCP"
    } else {
        "UDP"
    };
    let server = |address: &str| (words::vpn_server().to_owned(), address.to_owned());

    let mut facts: Vec<(String, String)> = read
        .servers
        .iter()
        .take(SHOWN)
        .map(|address| server(address))
        .collect();

    if read.servers.len() > SHOWN {
        facts.push(server("…"));
    }

    facts.push((words::vpn_protocol().to_owned(), protocol.to_owned()));

    let mut parts = name_parts(&read.name);

    parts.push(Element::Facts(facts));

    if read.wants_a_name {
        let username = Element::Typing(vpn_typing(VpnLine::Username, &of.username, "", false));
        let password = secret("vpn password", &of.password, Asked::VpnPassword);

        parts.push(labelled(words::vpn_username(), username));
        parts.push(Element::close(vec![
            labelled(words::vpn_password(), password),
            Element::prose(words::vpn_password_asked(), Tone::Faint),
        ]));
    }

    if read.key_is_locked() {
        parts.push(Element::prose(words::vpn_key_asked(), Tone::Faint));
    }

    if !read.commands.is_empty() {
        let commands = read.commands.join(", ");

        parts.push(Element::prose(
            words::vpn_left_commands(commands),
            Tone::Warning,
        ));
    }

    if read.names_a_password_file {
        parts.push(Element::prose(
            words::vpn_left_password_file(),
            Tone::Warning,
        ));
    }

    if !read.left_out.is_empty() {
        let names = read.left_out.join(", ");

        parts.push(Element::prose(words::vpn_left_out(names), Tone::Warning));
    }

    parts
}

fn name_parts(name: &str) -> Vec<Element<Message>> {
    let typing = Element::Typing(vpn_typing(VpnLine::Name, name, "", true));

    vec![labelled(common::name(), typing)]
}

fn labelled(name: &str, control: Element<Message>) -> Element<Message> {
    Element::close(vec![Element::label(name), control])
}

fn vpn_typing(
    line: VpnLine,
    text: &str,
    unless_typed: &str,
    takes_the_keys: bool,
) -> Typing<Message> {
    let key = match line {
        VpnLine::Name => "vpn name",
        VpnLine::Username => "vpn username",
        VpnLine::Addresses => "vpn addresses",
        VpnLine::Dns => "vpn dns",
        VpnLine::ServerKey => "vpn server key",
        VpnLine::Endpoint => "vpn endpoint",
        VpnLine::Allowed => "vpn allowed",
        VpnLine::Keepalive => "vpn keepalive",
    };

    Typing {
        key: key.to_owned(),
        text: text.to_owned(),
        unless_typed: unless_typed.to_owned(),
        icon: None,
        takes_the_keys,
        is_wide: true,
        selects: None,
        typed: Rc::new(move |text| Message::Networks(Asked::TypedVpn(line, text))),
        entered: None,
    }
}

fn secret(key: &str, text: &Secret, typed: fn(Secret) -> Asked) -> Element<Message> {
    Element::Secret(SecretTyping {
        key: key.to_owned(),
        text: text.clone(),
        unless_typed: String::new(),
        icon: Some(Icon::Key),
        takes_the_keys: false,
        is_wide: true,
        is_hidden: true,
        typed: Rc::new(move |secret| Message::Networks(typed(secret))),
        entered: None,
    })
}

fn typed_by_hand(by_hand: &ByHand) -> Vec<Element<Message>> {
    let field = |name: &str, line: VpnLine, text: &str, unless_typed: &str| {
        let typing = Element::Typing(vpn_typing(line, text, unless_typed, false));

        with_trouble(labelled(name, typing), by_hand.trouble(line))
    };
    let private_key = Element::row(vec![
        secret("vpn private key", &by_hand.private_key, Asked::PrivateKey),
        Element::button(words::vpn_make_a_key(), Message::Networks(Asked::MakeAKey)),
    ]);
    let mut parts = name_parts(&by_hand.name);

    parts.push(with_trouble(
        labelled(words::vpn_private_key(), private_key),
        by_hand.private_key_trouble(),
    ));

    if let Some(public_key) = &by_hand.public_key {
        let copy = Element::button(common::copy(), Message::Networks(Asked::CopyThePublicKey));

        parts.push(Element::close(vec![
            Element::label(words::vpn_public_key()),
            Element::prose(public_key.reveal(), Tone::Plain),
            Element::prose(words::vpn_public_key_about(), Tone::Faint),
            Element::answers(vec![copy]),
        ]));
    }

    let preshared_key = secret(
        "vpn preshared key",
        &by_hand.preshared_key,
        Asked::PresharedKey,
    );

    parts.extend([
        field(
            words::vpn_address(),
            VpnLine::Addresses,
            &by_hand.addresses,
            "10.0.0.2/32",
        ),
        field(
            words::network_dns(),
            VpnLine::Dns,
            &by_hand.dns,
            words::vpn_optional(),
        ),
        field(
            words::vpn_server_key(),
            VpnLine::ServerKey,
            &by_hand.server_key,
            "",
        ),
        field(
            words::vpn_endpoint(),
            VpnLine::Endpoint,
            &by_hand.endpoint,
            "vpn.example.com:51820",
        ),
        with_trouble(
            labelled(words::vpn_preshared(), preshared_key),
            by_hand.preshared_key_trouble(),
        ),
        field(
            words::vpn_allowed(),
            VpnLine::Allowed,
            &by_hand.allowed,
            "0.0.0.0/0, ::/0",
        ),
        field(
            words::vpn_keepalive(),
            VpnLine::Keepalive,
            &by_hand.keepalive,
            words::vpn_keepalive_hint(),
        ),
    ]);

    parts
}

fn with_trouble(control: Element<Message>, trouble: Option<&'static str>) -> Element<Message> {
    match trouble {
        Some(trouble) => Element::close(vec![control, Element::prose(trouble, Tone::Danger)]),
        None => control,
    }
}

fn choose_a_vpn_file(takes_openvpn: bool, post: Post<Message>) {
    thread::spawn(move || {
        let (title, name, patterns) = if takes_openvpn {
            (
                words::vpn_choose_any(),
                words::vpn_files_any(),
                vec!["*.conf", "*.ovpn"],
            )
        } else {
            (words::vpn_choose(), words::vpn_files(), vec!["*.conf"])
        };

        let chosen = chosen_by(&Choosing {
            title: title.to_owned(),
            accept: Some(words::use_it().to_owned()),
            folder: env::home_dir(),
            sorts: vec![Sort {
                name: name.to_owned(),
                rules: patterns
                    .into_iter()
                    .map(|pattern| Rule::Named(pattern.to_owned()))
                    .collect(),
            }],
            ..Choosing::default()
        });

        match chosen {
            Ok(Some(path)) => {
                let read = read_a_vpn_file(&path, takes_openvpn);

                post.send(Message::Networks(Asked::ReadVpn(Box::new(read))));
            }

            Ok(None) => {}

            Err(error) => {
                post.send(Message::Failed(words::no_file_chosen(error)));
            }
        }
    });
}

fn read_a_vpn_file(path: &Path, takes_openvpn: bool) -> Result<VpnFile, String> {
    let is_of_openvpn = path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("ovpn"));

    if is_of_openvpn {
        if !takes_openvpn {
            return Err(words::vpn_no_openvpn().to_owned());
        }

        return OpenVpn::read(path)
            .map(VpnFile::OpenVpn)
            .map_err(|why| why.to_string());
    }

    WireGuard::read(path)
        .map(VpnFile::WireGuard)
        .or_else(|why| {
            let as_openvpn = takes_openvpn.then(|| OpenVpn::read(path).ok()).flatten();

            as_openvpn
                .map(VpnFile::OpenVpn)
                .ok_or_else(|| why.to_string())
        })
}

fn listed(text: &str) -> Vec<String> {
    text.split([',', ';', ' '])
        .map(str::trim)
        .filter(|one| !one.is_empty())
        .map(str::to_owned)
        .collect()
}

fn addresses_of(text: &str) -> Option<Vec<Address>> {
    let all: Vec<Address> = listed(text)
        .iter()
        .map(|one| Address::read(one))
        .collect::<Option<_>>()?;

    (!all.is_empty()).then_some(all)
}

fn is_a_pac_address(url: &str) -> bool {
    if url.is_empty() {
        return true;
    }

    let rest = url
        .strip_prefix("http://")
        .or_else(|| url.strip_prefix("https://"))
        .map(|rest| rest.split('/').next().unwrap_or_default());
    let is_of_the_web = rest.is_some_and(|host| !host.is_empty());
    let is_a_file = url
        .strip_prefix("file:///")
        .is_some_and(|path| !path.is_empty());

    (is_of_the_web || is_a_file) && !url.chars().any(char::is_whitespace)
}

#[cfg(test)]
mod tests {
    use vde_core::Secret;
    use vde_status::{Family, Medium, Metered, Method, Profile, Proxy, Saved, Values, WireGuard};
    use vde_toolkit::Desk;

    use super::{
        Asked, Edited, Line, Networks, Of, Open, VpnFile, VpnLine, What, is_a_pac_address,
        read_a_vpn_file,
    };
    use crate::Message;

    const PRIVATE: &str = "dwdtCnMYpX08FsFyUbJmRd9ML4frwJkqsXf7pR25LCo=";
    const PUBLIC: &str = "hSDwCYkwp1R0i33ctD73Wg2/Og0mOBr066SpjqqbTmo=";
    const PEER: &str = "3p7bfXt9wbTTW2HC7OQ1Nz+DQ8hbeGdNrfx+FG+IK08=";

    fn values() -> Values {
        Values {
            joins_by_itself: true,
            proxy: Proxy::Pac("http://proxy.example/wpad.dat".to_owned()),
            v4: Family {
                method: Method::Fixed,
                address: vde_status::Address::read("10.0.0.2/24"),
                gateway: "10.0.0.1".parse().ok(),
                other_addresses: ["10.0.0.3/24", "10.0.0.4/24"]
                    .into_iter()
                    .filter_map(vde_status::Address::read)
                    .collect(),
            },
            v6: Family {
                method: Method::Other("ignore".to_owned()),
                ..Family::default()
            },
            dns: vec!["1.1.1.1#one.one.one.one".to_owned()],
            ..Values::default()
        }
    }

    fn opened(values: Values) -> Networks {
        let saved = Saved::unknown("Home", Medium::Wireless, true);
        let profile = Profile {
            saved: saved.clone(),
            values,
        };

        Networks {
            open: Some(Open {
                saved,
                edited: Edited::of(&profile.values),
                profile: Some(Ok(profile)),
                is_saving: false,
                is_saved: false,
                is_using: false,
                failed: None,
            }),
            ..Networks::default()
        }
    }

    fn open(page: &Networks) -> &Open {
        page.open.as_ref().unwrap()
    }

    fn typed(page: &mut Networks, line: Line, text: &str) {
        page.edit(Asked::Typed(line, text.to_owned()));
    }

    fn trouble(page: &Networks, line: Line) -> Option<String> {
        open(page).edited.trouble(line)
    }

    #[test]
    fn what_was_read_and_not_touched_is_nothing_to_save() {
        for values in [values(), Values::default()] {
            let page = opened(values.clone());

            assert_eq!(open(&page).edited.values(&values), Some(values));
            assert_eq!(open(&page).changed(), None);
        }
    }

    #[test]
    fn every_field_of_an_address_is_checked_as_it_is_typed() {
        let mut page = opened(Values::default());

        page.edit(Asked::Method(Of::V4, Method::Fixed));

        assert_eq!(open(&page).edited.v4.prefix, "24");
        assert!(trouble(&page, Line::Address(Of::V4)).is_some());
        assert_eq!(open(&page).changed(), None);

        typed(&mut page, Line::Address(Of::V4), "fd00::1");

        assert!(trouble(&page, Line::Address(Of::V4)).is_some());

        typed(&mut page, Line::Address(Of::V4), "192.168.1.5");

        assert!(trouble(&page, Line::Address(Of::V4)).is_none());

        typed(&mut page, Line::Prefix(Of::V4), "33");

        assert!(trouble(&page, Line::Prefix(Of::V4)).is_some());
        assert_eq!(open(&page).changed(), None);

        typed(&mut page, Line::Prefix(Of::V4), "16");
        typed(&mut page, Line::Gateway(Of::V4), "router");

        assert!(trouble(&page, Line::Gateway(Of::V4)).is_some());

        typed(&mut page, Line::Gateway(Of::V4), "");

        let changed = open(&page).changed().unwrap();

        assert_eq!(
            changed.v4.address,
            vde_status::Address::read("192.168.1.5/16")
        );
        assert_eq!(changed.v4.gateway, None);
    }

    #[test]
    fn a_further_address_is_added_changed_and_taken_away_and_one_without_a_length_is_told() {
        let mut page = opened(values());
        let others = |page: &Networks| -> Vec<String> {
            open(page)
                .changed()
                .unwrap()
                .v4
                .other_addresses
                .iter()
                .map(ToString::to_string)
                .collect()
        };

        page.edit(Asked::RemoveAddress(Of::V4, 0));

        assert_eq!(others(&page), ["10.0.0.4/24"]);

        page.edit(Asked::AddAddress(Of::V4));

        assert_eq!(others(&page), ["10.0.0.4/24"]);

        for wrong in ["10.0.0.9", "fd00::9/64", "10.0.0.9/40"] {
            typed(&mut page, Line::Other(Of::V4, 1), wrong);

            assert!(trouble(&page, Line::Other(Of::V4, 1)).is_some(), "{wrong}");
            assert_eq!(open(&page).changed(), None);
        }

        typed(&mut page, Line::Other(Of::V4, 1), "10.0.0.9/16");

        assert!(trouble(&page, Line::Other(Of::V4, 1)).is_none());
        assert_eq!(others(&page), ["10.0.0.4/24", "10.0.0.9/16"]);
    }

    #[test]
    fn a_server_of_a_family_that_is_off_is_told_at_its_field() {
        let mut page = opened(Values::default());

        typed(&mut page, Line::Dns, "1.1.1.1, nonsense");

        assert!(trouble(&page, Line::Dns).unwrap().contains("nonsense"));

        typed(&mut page, Line::Dns, "1.1.1.1 2620:fe::fe");

        assert!(trouble(&page, Line::Dns).is_none());

        page.edit(Asked::Method(Of::V6, Method::Off));

        assert!(trouble(&page, Line::Dns).unwrap().contains("IPv6"));

        typed(&mut page, Line::Dns, "1.1.1.1");

        assert_eq!(open(&page).changed().unwrap().dns, ["1.1.1.1"]);
    }

    #[test]
    fn the_address_of_a_pac_file_is_of_the_web_or_a_file() {
        for right in [
            "",
            "http://proxy/wpad.dat",
            "https://proxy.example",
            "file:///etc/pac",
        ] {
            assert!(is_a_pac_address(right), "{right}");
        }

        for wrong in ["proxy", "http://", "ftp://proxy", "http://a b", "file://"] {
            assert!(!is_a_pac_address(wrong), "{wrong}");
        }
    }

    #[test]
    fn a_change_is_saved_once_and_the_page_that_was_left_hears_nothing_of_it() {
        let mut page = opened(Values::default());
        let mut desk = Desk::<Message>::default();

        page.edit(Asked::Metered(Metered::Yes));

        assert!(open(&page).changed().is_some());

        page.open.as_mut().unwrap().is_saving = true;

        assert_eq!(open(&page).changed(), None);

        let turn = page.turn;

        page.leave();
        page.take(
            Asked::Saved(turn, Box::new(Err("no".to_owned()))),
            &mut desk,
        );

        assert!(page.open.is_none() && page.failed.is_none());
    }

    #[test]
    fn a_saved_change_offers_to_be_used_now_and_a_new_edit_takes_that_back() {
        let mut page = opened(Values::default());
        let mut desk = Desk::<Message>::default();
        let profile = match &open(&page).profile {
            Some(Ok(profile)) => profile.clone(),
            _ => unreachable!(),
        };

        page.take(Asked::Saved(page.turn, Box::new(Ok(profile))), &mut desk);

        assert!(open(&page).is_saved);

        page.edit(Asked::JoinByItself(false));

        assert!(!open(&page).is_saved);
    }

    fn by_hand() -> Networks {
        let mut page = Networks::default();

        page.take(Asked::AddByHand, &mut Desk::<Message>::default());
        page
    }

    fn fill(page: &mut Networks, line: VpnLine, text: &str) {
        page.edit(Asked::TypedVpn(line, text.to_owned()));
    }

    #[test]
    fn a_tunnel_typed_by_hand_is_added_once_everything_it_needs_is_there() {
        let mut page = by_hand();
        let made = |page: &Networks| page.adding.as_ref().unwrap().made();

        fill(&mut page, VpnLine::Name, "Office");
        fill(&mut page, VpnLine::Addresses, "10.0.0.2/32");
        fill(&mut page, VpnLine::ServerKey, PEER);
        fill(&mut page, VpnLine::Endpoint, "vpn.example.com:51820");

        assert!(made(&page).is_none(), "no key of one's own");

        page.edit(Asked::PrivateKey(Secret::of(PRIVATE)));

        let public = |page: &mut Networks| {
            page.by_hand()
                .unwrap()
                .public_key
                .as_ref()
                .map(|key| key.reveal().to_owned())
        };

        assert_eq!(public(&mut page).as_deref(), Some(PUBLIC));

        let Some(VpnFile::WireGuard(tunnel)) = made(&page) else {
            panic!("a tunnel of WireGuard");
        };

        assert_eq!(tunnel.peers[0].allowed.len(), 2);
        assert_eq!(tunnel.private_key.reveal(), PRIVATE);

        for (line, wrong) in [
            (VpnLine::Addresses, "house"),
            (VpnLine::Endpoint, "vpn.example.com"),
            (VpnLine::ServerKey, "short"),
            (VpnLine::Allowed, ""),
            (VpnLine::Keepalive, "often"),
            (VpnLine::Dns, "example.com"),
        ] {
            let mut page = by_hand();

            fill(&mut page, VpnLine::Name, "Office");
            fill(&mut page, VpnLine::Addresses, "10.0.0.2/32");
            fill(&mut page, VpnLine::ServerKey, PEER);
            fill(&mut page, VpnLine::Endpoint, "vpn.example.com:51820");
            page.edit(Asked::PrivateKey(Secret::of(PRIVATE)));
            fill(&mut page, line, wrong);

            assert!(made(&page).is_none(), "{line:?} {wrong}");
        }

        page.edit(Asked::PresharedKey(Secret::of("nonsense")));

        assert!(made(&page).is_none());
    }

    #[test]
    fn a_new_key_is_made_here_and_nothing_shown_says_a_secret() {
        let mut page = by_hand();

        page.take(Asked::MakeAKey, &mut Desk::<Message>::default());

        let by_hand = page.by_hand().unwrap();
        let private = by_hand.private_key.reveal().to_owned();

        assert_eq!(private.len(), 44);
        assert!(by_hand.public_key.is_some());
        assert!(!format!("{by_hand:?}").contains(&private));
        assert!(!format!("{:?}", Asked::PrivateKey(Secret::of(&private))).contains(&private));
    }

    #[test]
    fn what_a_file_leaves_out_is_said_before_it_is_added() {
        let text = format!(
            "[Interface]\nPrivateKey = {PRIVATE}\nAddress = 10.0.0.2/32\nPostUp = rm -rf /\n\
             [Peer]\nPublicKey = {PEER}\nAllowedIPs = 10.0.0.0/8\n"
        );
        let read = WireGuard::parsed("Office", &text).unwrap();
        let mut page = Networks::default();

        page.take(
            Asked::ReadVpn(Box::new(Ok(VpnFile::WireGuard(read)))),
            &mut Desk::<Message>::default(),
        );

        assert!(page.dialog().is_some());

        let What::OfAFile(read) = &page.adding.as_ref().unwrap().what else {
            panic!("of a file");
        };
        let shown = format!("{:?}", super::of_a_file(read));

        assert!(shown.contains("PostUp") && !shown.contains("rm -rf"));
        assert!(shown.contains("10.0.0.0/8"));

        fill(&mut page, VpnLine::Name, "  ");

        assert!(page.adding.as_ref().unwrap().made().is_none());
    }

    const OVPN: &str = "client\nremote vpn.example.com 1194\nauth-user-pass\nup /tmp/x.sh\n\
                        sndbuf 1\n<ca>\nA\n</ca>\n";

    fn read_of_openvpn() -> vde_status::OpenVpn {
        vde_status::OpenVpn::parsed("Office", OVPN, std::path::Path::new("/nowhere")).unwrap()
    }

    #[test]
    fn a_file_of_openvpn_is_added_once_the_name_it_asks_for_is_typed() {
        let mut page = Networks::default();

        page.take(
            Asked::ReadVpn(Box::new(Ok(VpnFile::OpenVpn(read_of_openvpn())))),
            &mut Desk::<Message>::default(),
        );

        let can_be_added = |page: &Networks| page.adding.as_ref().unwrap().made().is_some();

        assert!(!can_be_added(&page));

        fill(&mut page, VpnLine::Username, "nora");

        assert!(can_be_added(&page));

        page.edit(Asked::VpnPassword(Secret::of("hunter2")));

        let shown = format!("{:?}", page.dialog().unwrap().view);

        assert!(shown.contains("vpn.example.com:1194"));
        assert!(shown.contains("up") && shown.contains("sndbuf"));
        assert!(!shown.contains("hunter2") && !shown.contains("/tmp/x.sh"));

        fill(&mut page, VpnLine::Name, "  ");

        assert!(!can_be_added(&page));
    }

    #[test]
    fn a_file_of_openvpn_is_read_only_where_its_plugin_is() {
        let folder = std::env::temp_dir().join(format!("vde-ovpn-page-{}", std::process::id()));

        std::fs::create_dir_all(&folder).unwrap();

        for name in ["office.ovpn", "office.conf"] {
            let path = folder.join(name);

            std::fs::write(&path, OVPN).unwrap();

            assert!(matches!(
                read_a_vpn_file(&path, true),
                Ok(VpnFile::OpenVpn(_))
            ));
            assert!(read_a_vpn_file(&path, false).is_err());
        }

        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn removing_a_tunnel_is_asked_about_first() {
        let tunnels = vde_status::Tunnel::unknown("Office");
        let question = super::removal(tunnels);

        assert!(question.asked.contains("Office"));
        assert!(matches!(
            question.means,
            Message::Networks(Asked::Remove(_))
        ));
    }
}
