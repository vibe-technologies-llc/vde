use std::{
    env, fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    thread,
};

use vde_core::Secret;
use vde_phones_client::DeviceKey;
use vde_shares::{
    Address, Arrived, CallOff, Computer, Error, Joined, KeyringLine, Knocked, Login, Meant,
    Neighbour, Neighbours, PhoneAddress, Place, Share, ShareKind, Unreached, knocked,
    look_for_windows_computers, nfs_shares_of, shares_of, try_the_door,
};
use vde_toolkit::{Desk, Post};
use vde_work::{Folder, NfsVersion, ToJoin, ToJoinNfs, Trouble, Why, WriteAccess};

use crate::{
    files::{Files, Message, told},
    menus::clean_device_name,
    view, words,
};

#[derive(Clone, Debug)]
pub enum Net {
    Around(Vec<Neighbour>),
    FoundWindows(Vec<Neighbour>, bool),
    Joined(Vec<Joined>),
    Connect,
    Visit(Address),
    Reach(Computer),
    IsReached(u64, Result<Arrived, Unreached>),
    ReachPhone(DeviceKey),
    PhoneReached(u64, String, Result<Arrived, Unreached>),
    Typed(Field, String),
    Password(Secret),
    Remember(bool),
    GoOn,
    Remembered(u64, Login, bool),
    NotKept(String),
    Listed(u64, Result<Vec<Share>, Shut>),
    ListedNfs(u64, Result<(Vec<Share>, Option<u16>), Shut>),
    Open(ShareKind, String),
    IsLetIn(u64, Result<(), Shut>),
    IsJoined(u64, Result<PathBuf, Trouble>),
    LetGo(PathBuf),
    IsLetGo(Result<PathBuf, Trouble>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Address,
    Name,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shut {
    pub told: String,
    pub wants_a_login: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stage {
    Address,
    Asking,
    Login,
    Shares(Vec<Share>),
    Joining,
}

#[derive(Clone, Debug)]
pub struct Visit {
    pub typed: String,
    pub address: Option<Address>,
    pub computer: Option<Computer>,
    pub lost: Option<PathBuf>,
    pub call_off: CallOff,
    pub is_put_aside: bool,
    pub login: Login,
    pub stage: Stage,
    pub trouble: Option<String>,
    pub remembers: bool,
    pub mount_port: Option<u16>,
    has_signed_in: bool,
    kept_was_wrong: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct ReachBy(pub fn(&Computer, &CallOff) -> Result<Arrived, Unreached>);

#[derive(Clone, Copy, Debug)]
pub struct ReachPhoneBy(pub fn(&PhoneAddress, &str, &CallOff) -> Result<Arrived, Unreached>);

#[derive(Clone, Copy, Debug)]
pub struct LookBy(pub fn(CallOff, Post<Message>));

#[derive(Debug, Default)]
pub struct Shares {
    pub around: Vec<Neighbour>,
    pub windows: Vec<Neighbour>,
    pub look: LookBy,
    looking: CallOff,
    pub joined: Vec<Joined>,
    pub visit: Option<Visit>,
    pub keyring: KeyringLine,
    pub reach: ReachBy,
    pub reach_phone: ReachPhoneBy,
    number: u64,
}

impl Default for LookBy {
    fn default() -> Self {
        Self(if cfg!(test) {
            looks_nowhere
        } else {
            looks_over_the_network
        })
    }
}

impl Default for ReachBy {
    fn default() -> Self {
        Self(vde_shares::reach)
    }
}

impl Default for ReachPhoneBy {
    fn default() -> Self {
        Self(vde_shares::reach_phone)
    }
}

impl From<Error> for Shut {
    fn from(error: Error) -> Self {
        Self {
            told: told(&error),
            wants_a_login: matches!(error, Error::WantsALogin { .. }),
        }
    }
}

impl Visit {
    fn new() -> Self {
        Self {
            typed: String::new(),
            address: None,
            computer: None,
            lost: None,
            call_off: CallOff::default(),
            is_put_aside: false,
            login: Login::default(),
            stage: Stage::Address,
            trouble: None,
            remembers: false,
            mount_port: None,
            has_signed_in: false,
            kept_was_wrong: false,
        }
    }

    pub fn host(&self) -> Option<&str> {
        self.address
            .as_ref()
            .map(|address| address.host.as_str())
            .or_else(|| self.computer.as_ref().map(Computer::host))
    }

    pub fn can_go_on(&self) -> bool {
        match self.stage {
            Stage::Address => meant(&self.typed).is_some(),
            Stage::Login => !self.login.name.is_empty(),
            Stage::Asking | Stage::Shares(_) | Stage::Joining => false,
        }
    }

    fn login_to_try(&self) -> Login {
        let is_named = self.has_signed_in
            || !self.login.password.is_empty()
            || self
                .address
                .as_ref()
                .is_some_and(|address| address.person.is_some());

        if is_named {
            self.login.clone()
        } else {
            Login::of_a_guest()
        }
    }
}

impl Shares {
    pub fn watched(desk: &Desk<Message>) -> Self {
        let (around, joined) = (desk.post(), desk.post());

        Neighbours::watched(move |all| around.send(Message::Net(Net::Around(all))));
        Joined::watched(move |all| joined.send(Message::Net(Net::Joined(all))));

        let shares = Self::default();
        let keyring = shares.keyring.clone();

        thread::spawn(move || {
            if let Err(error) = keyring.keyring() {
                eprintln!("vde-files: the keyring is not reached: {error}");
            }
        });
        shares
    }

    pub fn close_the_door(&mut self) {
        if self.is_at_the_door() {
            self.drop_the_visit();
        } else if let Some(visit) = &mut self.visit {
            visit.login.password.clear();
        }
    }

    pub fn put_the_visit_aside(&mut self) {
        match &mut self.visit {
            Some(visit) if visit.computer.is_some() && visit.stage == Stage::Asking => {
                visit.is_put_aside = true;
            }

            _ => self.close_the_door(),
        }
    }

    fn looks_for_windows_computers(&mut self, desk: &Desk<Message>) {
        self.looking = CallOff::default();
        (self.look.0)(self.looking.clone(), desk.post());
    }

    fn has_found(&mut self, found: Vec<Neighbour>, is_all: bool) {
        if is_all {
            self.windows = found;
            return;
        }

        self.windows.extend(found);
        self.windows.sort();
        self.windows.dedup();
    }

    pub fn nearby(&self) -> Vec<Neighbour> {
        let mut all = self.around.clone();

        for found in &self.windows {
            let known = all.iter_mut().find(|known| {
                known.address == found.address || known.name.eq_ignore_ascii_case(&found.name)
            });

            match known {
                Some(known) => known.shares = true,
                None => all.push(found.clone()),
            }
        }

        all
    }

    fn drop_the_visit(&mut self) {
        self.looking.call_off();

        if let Some(visit) = self.visit.take() {
            visit.call_off.call_off();
        }
    }

    fn is_at_the_door(&self) -> bool {
        self.visit
            .as_ref()
            .is_some_and(|visit| visit.stage != Stage::Joining)
    }

    pub fn called<'a>(&'a self, host: &'a str) -> &'a str {
        self.around
            .iter()
            .chain(&self.windows)
            .find(|neighbour| neighbour.address == host)
            .map_or(host, |neighbour| &neighbour.name)
    }

    pub fn short_name_of<'a>(&'a self, joined: &'a Joined) -> &'a str {
        match joined {
            Joined::Share {
                kind: ShareKind::Nfs,
                host,
                share,
                ..
            } => share
                .trim_end_matches('/')
                .rsplit('/')
                .next()
                .filter(|part| !part.is_empty())
                .unwrap_or_else(|| self.called(host)),
            Joined::Share { share, .. } => share,
            Joined::Computer { computer, .. } => self.called(computer.host()),
            Joined::Phone { .. } => words::phone_default_name(),
        }
    }

    pub fn phone_at(&self, key: DeviceKey) -> Option<&Path> {
        self.joined.iter().find_map(|joined| match joined {
            Joined::Phone { phone, at } if phone.0 == key.0 => Some(at.as_path()),
            _ => None,
        })
    }

    pub fn phone_holding(&self, path: &Path) -> Option<(DeviceKey, PathBuf)> {
        self.joined.iter().find_map(|joined| match joined {
            Joined::Phone { phone, at } if path.starts_with(at) => {
                Some((DeviceKey(phone.0), at.clone()))
            }

            _ => None,
        })
    }

    pub fn hold(&self, path: &Path) -> bool {
        self.joined
            .iter()
            .any(|joined| path.starts_with(joined.at()))
    }

    pub fn is_smb(&self, path: &Path) -> bool {
        self.joined.iter().any(|joined| {
            matches!(
                joined,
                Joined::Share {
                    kind: ShareKind::Smb,
                    at,
                    ..
                } if path.starts_with(at)
            )
        })
    }

    pub fn is_nfs(&self, path: &Path) -> bool {
        self.joined.iter().any(|joined| {
            matches!(
                joined,
                Joined::Share {
                    kind: ShareKind::Nfs,
                    at,
                    ..
                } if path.starts_with(at)
            )
        })
    }

    pub fn nfs_read_only_note(&self, folder: &Folder) -> Option<String> {
        if !self.is_nfs(&folder.path) {
            return None;
        }

        let yours = rustix::process::getuid().as_raw();

        match folder.write_access {
            WriteAccess::Allowed => None,
            WriteAccess::ReadOnly => Some(words::nfs_exported_read_only().to_owned()),
            WriteAccess::Denied => Some(match folder.owner {
                Some(owner) if owner != yours => words::nfs_read_only_owner(owner, yours),
                _ => words::nfs_read_only(yours),
            }),
        }
    }

    pub fn nfs_denied_reading(&self, path: &Path) -> Option<String> {
        if !self.is_nfs(path) {
            return None;
        }

        let yours = rustix::process::getuid().as_raw();
        let name = vde_work::name_of(path);
        let owner = fs::metadata(path).ok().map(|about| about.uid());

        Some(match owner {
            Some(owner) if owner != yours => words::nfs_cannot_read_owner(name, owner, yours),
            _ => words::nfs_cannot_read(name, yours),
        })
    }

    pub fn nfs_denied_writing(&self, folder: &Folder) -> Option<String> {
        if !self.is_nfs(&folder.path) {
            return None;
        }

        let yours = rustix::process::getuid().as_raw();

        Some(match folder.owner {
            Some(owner) if owner != yours => words::nfs_cannot_write_owner(owner, yours),
            _ => words::nfs_cannot_write(yours),
        })
    }

    pub fn computer_holding(&self, path: &Path) -> Option<(Computer, PathBuf)> {
        self.joined.iter().find_map(|joined| match joined {
            Joined::Computer { computer, at } if path.starts_with(at) => {
                Some((computer.clone(), at.clone()))
            }

            _ => None,
        })
    }

    fn opened(&self, address: &Address) -> Option<PathBuf> {
        let share = address.share.as_deref()?;

        self.joined.iter().find_map(|joined| match joined {
            Joined::Share {
                kind,
                host,
                share: joined_share,
                at,
            } if *kind == address.kind
                && host.eq_ignore_ascii_case(&address.host)
                && match kind {
                    ShareKind::Smb => joined_share.eq_ignore_ascii_case(share),
                    ShareKind::Nfs => joined_share == share,
                } =>
            {
                Some(at.join(&address.below))
            }

            _ => None,
        })
    }

    fn reached(&self, computer: &Computer) -> Option<PathBuf> {
        self.joined.iter().find_map(|joined| match joined {
            Joined::Computer {
                computer: there,
                at,
            } if there.is_the_same_as(computer) => Some(computer.below.as_ref().map_or_else(
                || at.clone(),
                |below| at.join(below.strip_prefix("/").unwrap_or(below)),
            )),
            _ => None,
        })
    }
}

impl Files {
    pub fn go_about_the_net(&mut self, net: Net, desk: &mut Desk<Message>) {
        match net {
            Net::Around(around) => self.shares.around = around,
            Net::FoundWindows(found, is_all) => self.shares.has_found(found, is_all),

            Net::Joined(joined) => {
                self.shares.joined = joined;
                self.measure_spaces(desk);

                for side in self.sides() {
                    self.name_the_tab_of(side);
                }
            }

            Net::Connect => {
                self.shares.drop_the_visit();
                self.shares.visit = Some(Visit::new());
                self.shares.looks_for_windows_computers(desk);
                desk.raise(view::VISITING);
            }

            Net::Visit(address) => self.visit(address, desk),
            Net::Reach(computer) => self.reach_a_computer(computer, desk),
            Net::ReachPhone(device) => self.reach_a_phone(device, desk),

            Net::PhoneReached(number, name, reached) if number == self.shares.number => {
                match reached {
                    Ok(arrived) => self.go(arrived.shown, desk),
                    Err(Unreached::CalledOff { .. }) => {}

                    Err(Unreached::PhoneNotAllowed { .. }) => {
                        desk.say(words::phone_not_allowed(&name));
                    }

                    Err(Unreached::PhoneAway { .. }) => {
                        desk.say(words::phone_away(&name));
                    }

                    Err(why) => desk.say(why.to_string()),
                }
            }

            Net::IsReached(number, reached) if number == self.shares.number => {
                let Some(visit) = &mut self.shares.visit else {
                    return;
                };
                let was_put_aside = std::mem::take(&mut visit.is_put_aside);

                match reached {
                    Ok(arrived) => self.arrive(arrived.shown, desk),
                    Err(Unreached::CalledOff { .. }) => self.shares.drop_the_visit(),

                    Err(why) => {
                        self.reach(Stage::Address, Some(why.to_string()));

                        if was_put_aside {
                            desk.raise(view::VISITING);
                        }
                    }
                }
            }

            Net::Typed(field, text) => {
                if let Some(visit) = &mut self.shares.visit {
                    match field {
                        Field::Address => visit.typed = text,
                        Field::Name => visit.login.name = text,
                    }
                }
            }

            Net::Password(password) => {
                if let Some(visit) = &mut self.shares.visit {
                    visit.login.password = password;
                }
            }

            Net::Remember(remembers) => {
                if let Some(visit) = &mut self.shares.visit {
                    visit.remembers = remembers;
                }

                desk.give_the_keys_to_a_field(view::SHARE_PASSWORD);
            }

            Net::Remembered(number, login, was_wrong) => {
                if let Some(visit) = &mut self.shares.visit
                    && number == self.shares.number
                {
                    visit.login = login;
                    visit.has_signed_in = true;
                    visit.kept_was_wrong = was_wrong;
                }
            }

            Net::NotKept(why) => desk.say(words::share_not_kept(why)),

            Net::GoOn => {
                let visit = self.shares.visit.as_ref().filter(|visit| visit.can_go_on());

                match visit.map(|visit| (&visit.stage, meant(&visit.typed))) {
                    Some((Stage::Address, Some(Meant::Share(address)))) => {
                        self.visit(address, desk);
                    }

                    Some((Stage::Address, Some(Meant::Computer(computer)))) => {
                        self.reach_a_computer(computer, desk);
                    }

                    Some((Stage::Login, _)) => self.sign_in(desk),
                    _ => {}
                }
            }

            Net::Open(kind, share) => {
                if let Some(address) = self
                    .shares
                    .visit
                    .as_mut()
                    .and_then(|visit| visit.address.as_mut())
                {
                    address.kind = kind;
                    address.share = Some(share);

                    let address = address.clone();

                    match self.shares.opened(&address) {
                        Some(path) => self.arrive(path, desk),
                        None if address.is_nfs() => self.join_nfs(desk),
                        None => self.knock(desk),
                    }
                }
            }

            Net::Listed(number, listed) if number == self.shares.number => match listed {
                Ok(shares) => {
                    self.keep_the_password(desk);
                    self.reach(Stage::Shares(shares), None);
                }

                Err(shut) => self.be_shut_out(shut),
            },

            Net::ListedNfs(number, listed) if number == self.shares.number => match listed {
                Ok((shares, mount_port)) => {
                    if let Some(visit) = &mut self.shares.visit {
                        visit.mount_port = mount_port;
                    }

                    self.reach(Stage::Shares(shares), None);
                }

                Err(shut) => self.be_shut_out(shut),
            },

            Net::IsLetIn(number, let_in) if number == self.shares.number => match let_in {
                Ok(()) => {
                    self.keep_the_password(desk);
                    self.join(desk);
                }

                Err(shut) => self.be_shut_out(shut),
            },

            Net::IsJoined(number, joined) if number == self.shares.number => {
                let below = self
                    .shares
                    .visit
                    .as_ref()
                    .and_then(|visit| visit.address.as_ref())
                    .map(|address| address.below.clone())
                    .unwrap_or_default();

                self.shares.visit = None;

                match joined {
                    Ok(at) => self.go(at.join(below), desk),
                    Err(trouble) => desk.say(trouble.told),
                }
            }

            Net::Listed(..)
            | Net::ListedNfs(..)
            | Net::IsLetIn(..)
            | Net::IsJoined(..)
            | Net::IsReached(..)
            | Net::PhoneReached(..) => {}

            Net::LetGo(at) => {
                let post = desk.post();

                let is_a_fuse = self
                    .shares
                    .computer_holding(&at)
                    .is_some_and(|(_, mounted)| mounted == at)
                    || self
                        .shares
                        .phone_holding(&at)
                        .is_some_and(|(_, mounted)| mounted == at);

                self.leave_what_is_below(&at, desk);
                thread::spawn(move || {
                    let parted = if is_a_fuse {
                        let_go_of_a_computer(at)
                    } else {
                        vde_work::part_with(at)
                    };

                    post.send(Message::Net(Net::IsLetGo(parted)))
                });
            }

            Net::IsLetGo(Ok(at)) => {
                let name = self
                    .shares
                    .joined
                    .iter()
                    .find(|joined| joined.at() == at)
                    .map(|joined| crate::sidebar::name_of_a_joined(self, joined))
                    .unwrap_or_else(|| vde_work::name_of(&at).to_owned());

                desk.say(words::share_let_go(name));
            }

            Net::IsLetGo(Err(trouble)) => desk.say(trouble.told),
        }
    }

    fn visit(&mut self, address: Address, desk: &mut Desk<Message>) {
        if let Some(path) = self.shares.opened(&address) {
            self.arrive(path, desk);
            return;
        }

        if address.is_nfs() {
            let has_path = address.share.is_some();

            if !has_path && !self.shares.is_at_the_door() {
                desk.raise(view::VISITING);
            }

            self.shares.drop_the_visit();
            self.shares.visit = Some(Visit {
                typed: address.to_string(),
                address: Some(address),
                ..Visit::new()
            });

            if has_path {
                self.join_nfs(desk);
            } else {
                self.list_nfs(desk);
            }

            return;
        }

        let name = address
            .person
            .clone()
            .or_else(|| env::var("USER").ok())
            .unwrap_or_default();

        if !self.shares.is_at_the_door() {
            desk.raise(view::VISITING);
        }

        self.shares.drop_the_visit();
        self.shares.visit = Some(Visit {
            typed: address.to_string(),
            address: Some(address),
            login: Login {
                name,
                password: Secret::default(),
            },
            ..Visit::new()
        });
        self.knock(desk);
    }

    fn list_nfs(&mut self, desk: &Desk<Message>) {
        self.shares.number += 1;

        let number = self.shares.number;
        let Some(visit) = &mut self.shares.visit else {
            return;
        };
        let Some(address) = visit.address.clone() else {
            return;
        };
        let post = desk.post();

        visit.stage = Stage::Asking;
        visit.trouble = None;
        thread::spawn(move || {
            let listed = nfs_shares_of(&address.host, address.port)
                .map(|listed| {
                    let shares = listed
                        .exports
                        .into_iter()
                        .map(|export| Share {
                            kind: ShareKind::Nfs,
                            name: export.path,
                            about: export.groups.join(", "),
                        })
                        .collect();

                    (shares, listed.mount_port)
                })
                .map_err(Shut::from);

            post.send(Message::Net(Net::ListedNfs(number, listed)));
        });
    }

    fn join_nfs(&mut self, desk: &mut Desk<Message>) {
        self.shares.number += 1;

        let number = self.shares.number;
        let Some(visit) = &mut self.shares.visit else {
            return;
        };
        let Some(address) = visit.address.clone() else {
            return;
        };
        let Some(export) = address.share else {
            return;
        };

        let to_join = ToJoinNfs {
            host: address.host,
            export,
            port: address.port,
            mount_port: visit.mount_port,
            version: NfsVersion::Auto,
        };
        let post = desk.post();

        visit.stage = Stage::Joining;
        desk.leave_the_leaf();
        thread::spawn(move || {
            post.send(Message::Net(Net::IsJoined(
                number,
                vde_work::join_nfs(to_join),
            )))
        });
    }

    fn reach_a_computer(&mut self, computer: Computer, desk: &mut Desk<Message>) {
        let lost = self
            .shares
            .visit
            .as_ref()
            .filter(|visit| {
                visit
                    .computer
                    .as_ref()
                    .is_some_and(|before| before.is_the_same_as(&computer))
            })
            .and_then(|visit| visit.lost.clone());

        if lost.is_none()
            && let Some(path) = self.shares.reached(&computer)
        {
            self.arrive(path, desk);
            return;
        }

        if !self.shares.is_at_the_door() {
            desk.raise(view::VISITING);
        }

        self.shares.drop_the_visit();
        self.shares.number += 1;

        let visit = Visit {
            typed: computer.to_string(),
            computer: Some(computer.clone()),
            stage: Stage::Asking,
            ..Visit::new()
        };
        let (number, reach, call_off) = (
            self.shares.number,
            self.shares.reach,
            visit.call_off.clone(),
        );
        let post = desk.post();

        self.shares.visit = Some(visit);
        thread::spawn(move || {
            if let Some(at) = lost
                && let Err(error) = vde_shares::let_go(&at)
            {
                eprintln!("vde-files: {error}");
            }

            let reached = (reach.0)(&computer, &call_off);

            post.send(Message::Net(Net::IsReached(number, reached)))
        });
    }

    fn reach_a_phone(&mut self, key: DeviceKey, desk: &mut Desk<Message>) {
        let Some(device) = self.devices.iter().find(|known| known.key == key).cloned() else {
            if let Some(at) = self.shares.phone_at(key).map(Path::to_path_buf) {
                self.go(at, desk);
            }

            return;
        };
        let cleaned = clean_device_name(&device.name);
        let name = if cleaned.is_empty() {
            words::phone_default_name().to_owned()
        } else {
            cleaned
        };

        if let Some(at) = self.shares.phone_at(key).map(Path::to_path_buf) {
            if !device.allows.browse_files {
                desk.say(words::phone_not_allowed(&name));
                return;
            }

            if !device.is_near {
                desk.say(words::phone_away(&name));
                return;
            }

            self.go(at, desk);
            return;
        }

        if !device.allows.browse_files {
            desk.say(words::phone_not_allowed(&name));
            return;
        }

        if !device.is_near {
            desk.say(words::phone_away(&name));
            return;
        }

        self.shares.number += 1;

        let number = self.shares.number;
        let reach_phone = self.shares.reach_phone;
        let post = desk.post();
        let phone = PhoneAddress(key.0);

        desk.say(words::phone_connecting(&name));
        thread::spawn(move || {
            let reached = (reach_phone.0)(&phone, &name, &CallOff::default());

            post.send(Message::Net(Net::PhoneReached(number, name, reached)))
        });
    }

    pub fn offer_to_reach_again(
        &mut self,
        computer: &Computer,
        at: PathBuf,
        path: &Path,
        desk: &mut Desk<Message>,
    ) {
        let below = path
            .strip_prefix(&at)
            .map_or_else(|_| PathBuf::from("/"), |below| Path::new("/").join(below));
        let mut computer = computer.clone();

        computer.below = Some(below);

        self.shares.drop_the_visit();
        self.shares.visit = Some(Visit {
            typed: computer.to_string(),
            trouble: Some(words::computer_lost(self.shares.called(computer.host()))),
            computer: Some(computer),
            lost: Some(at),
            ..Visit::new()
        });
        desk.raise(view::VISITING);
    }

    fn sign_in(&mut self, desk: &Desk<Message>) {
        if let Some(visit) = &mut self.shares.visit {
            visit.has_signed_in = true;
        }

        self.knock(desk);
    }

    fn arrive(&mut self, path: PathBuf, desk: &mut Desk<Message>) {
        self.shares.visit = None;
        desk.leave_the_leaf();
        self.go(path, desk);
    }

    fn knock(&mut self, desk: &Desk<Message>) {
        self.shares.number += 1;

        let number = self.shares.number;
        let keyring = self.shares.keyring.clone();
        let Some(visit) = &mut self.shares.visit else {
            return;
        };
        let Some(address) = visit.address.clone() else {
            return;
        };
        let (login, post) = (visit.login_to_try(), desk.post());
        let is_typed = visit.has_signed_in || !visit.login.password.is_empty();

        visit.stage = Stage::Asking;
        visit.trouble = None;
        visit.kept_was_wrong = false;
        thread::spawn(move || {
            let place = place_of(&address);
            let opens = || keyring.keyring();

            let answer = match &address.share {
                None => {
                    let listed = knocked(&place, &login, is_typed, opens, |login| {
                        shares_of(&address.host, login)
                    });

                    told_of_the_kept(&post, number, listed)
                        .map(|listed| Net::Listed(number, listed))
                }

                Some(share) => {
                    let let_in = knocked(&place, &login, is_typed, opens, |login| {
                        try_the_door(&address.host, share, login)
                    });

                    told_of_the_kept(&post, number, let_in)
                        .map(|let_in| Net::IsLetIn(number, let_in))
                }
            };

            drop(login);

            if let Some(answer) = answer {
                post.send(Message::Net(answer));
            }
        });
    }

    fn keep_the_password(&mut self, desk: &Desk<Message>) {
        let keyring = self.shares.keyring.clone();
        let Some(visit) = &mut self.shares.visit else {
            return;
        };
        let Some(address) = &visit.address else {
            return;
        };

        if !visit.remembers || !visit.has_signed_in || visit.login.password.is_empty() {
            return;
        }

        let (place, login) = (place_of(address), visit.login.clone());
        let post = desk.post();

        visit.remembers = false;
        thread::spawn(move || {
            let kept = keyring
                .keyring()
                .and_then(|keyring| keyring.remember(&place, &login));

            if let Err(error) = kept {
                post.send(Message::Net(Net::NotKept(told(&error))));
            }
        });
    }

    fn join(&mut self, desk: &mut Desk<Message>) {
        let number = self.shares.number;
        let Some(visit) = &mut self.shares.visit else {
            return;
        };
        let Some((host, share)) = visit
            .address
            .clone()
            .and_then(|address| Some((address.host, address.share?)))
        else {
            return;
        };
        let login = visit.login_to_try();

        visit.login.password.clear();

        let (domain, name) = login.domain_and_name();

        let (domain, name) = (domain.to_owned(), name.to_owned());

        let to_join = ToJoin {
            host,
            share,
            domain,
            name,
            password: login.password,
            group: rustix::process::getgid().as_raw(),
        };
        let post = desk.post();

        visit.stage = Stage::Joining;
        desk.leave_the_leaf();
        thread::spawn(move || {
            post.send(Message::Net(Net::IsJoined(number, vde_work::join(to_join))))
        });
    }

    fn reach(&mut self, stage: Stage, trouble: Option<String>) {
        if let Some(visit) = &mut self.shares.visit {
            visit.stage = stage;
            visit.trouble = trouble;
        }
    }

    fn be_shut_out(&mut self, shut: Shut) {
        let (has_tried, kept_was_wrong) =
            self.shares.visit.as_mut().map_or((false, false), |visit| {
                let had = visit.has_signed_in || !visit.login.password.is_empty();

                visit.login.password.clear();
                (had, visit.kept_was_wrong)
            });

        if !shut.wants_a_login {
            self.reach(Stage::Address, Some(shut.told));
        } else if kept_was_wrong {
            self.reach(Stage::Login, Some(words::share_kept_wrong().to_owned()));
        } else if has_tried {
            self.reach(Stage::Login, Some(words::share_wrong_login().to_owned()));
        } else {
            self.reach(Stage::Login, None);
        }
    }
}

fn place_of(address: &Address) -> Place {
    Place {
        host: address.host.clone(),
        share: address.share.clone(),
        person: address.person.clone(),
    }
}

fn told_of_the_kept<T>(
    post: &Post<Message>,
    number: u64,
    knocked: Knocked<T>,
) -> Option<Result<T, Shut>> {
    if let Some(login) = knocked.remembered {
        post.send(Message::Net(Net::Remembered(
            number,
            login,
            knocked.was_wrong,
        )))
        .then_some(())?;
    }

    Some(knocked.answer.map_err(Shut::from))
}

pub fn meant(typed: &str) -> Option<Meant> {
    let typed = typed.trim();

    Meant::read(typed).or_else(|| {
        (!typed.contains("://") && !typed.starts_with(['/', '~', '.']))
            .then(|| Address::read(&format!("smb://{typed}")))
            .flatten()
            .map(Meant::from)
    })
}

pub fn is_let_go_here(joined: &Joined) -> bool {
    match joined {
        Joined::Share { at, .. } => vde_work::is_a_joined_share(at),
        Joined::Computer { .. } | Joined::Phone { .. } => true,
    }
}

fn let_go_of_a_computer(at: PathBuf) -> Result<PathBuf, Trouble> {
    match vde_shares::let_go(&at) {
        Ok(()) => Ok(at),
        Err(error) => Err(Trouble {
            told: error.to_string(),
            why: Why::Other,
            at: None,
        }),
    }
}

fn looks_over_the_network(call_off: CallOff, post: Post<Message>) {
    thread::spawn(move || {
        let told = |found, is_all| post.send(Message::Net(Net::FoundWindows(found, is_all)));

        if let Err(error) = look_for_windows_computers(&call_off, told) {
            eprintln!("vde-files: computers of Windows are not looked for: {error}");
        }
    });
}

fn looks_nowhere(_: CallOff, _: Post<Message>) {}

#[cfg(test)]
mod tests {
    use std::{path::PathBuf, time::Duration};

    use parking_lot::Mutex;
    use vde_core::Secret;
    use vde_shares::{
        Address, Arrived, CallOff, Computer, Joined, Keyring, KeyringError, KeyringLine, Login,
        Meant, Neighbour, Share, ShareKind, Unreached,
    };
    use vde_toolkit::{App, Desk, Keys, Post};
    use vde_work::{Folder, WriteAccess};

    use super::{Field, LookBy, Net, ReachBy, Shares, Shut, Stage, Visit, meant};
    use crate::{
        doing::Deed,
        files::{Files, Message},
        view,
    };

    fn at_the_door(files: &Files) -> &Visit {
        files.shares.visit.as_ref().unwrap()
    }

    fn a_visit(stage: Stage) -> (Files, Desk<Message>) {
        let mut files = Files::new(PathBuf::from("/"));
        let mut desk = Desk::default();

        files.update(Message::Net(Net::Connect), &mut desk);

        let visit = files.shares.visit.as_mut().unwrap();

        visit.address = Some(Address::of_a_host("127.0.0.77"));
        visit.stage = stage;
        (files, desk)
    }

    #[test]
    fn computers_of_windows_are_looked_for_once_somebody_wants_to_connect() {
        static ASKED: Mutex<Vec<CallOff>> = Mutex::new(Vec::new());

        fn answers(call_off: CallOff, post: Post<Message>) {
            ASKED.lock().push(call_off);
            post.send(Message::Net(Net::FoundWindows(
                vec![sharing("TOWER", "10.0.0.7")],
                true,
            )));
        }

        let mut files = Files::new(PathBuf::from("/"));
        let mut desk = Desk::default();

        files.shares.look = LookBy(answers);

        assert!(ASKED.lock().is_empty());

        files.update(Message::Net(Net::Connect), &mut desk);

        let message = desk.next_posted(Duration::from_secs(1)).unwrap();

        files.update(message, &mut desk);

        let leaf = view::visiting(&files).unwrap();

        assert!(format!("{:?}", leaf.view).contains("TOWER"));
        assert_eq!(files.shares.called("10.0.0.7"), "TOWER");
        assert!(!ASKED.lock()[0].is_off());

        files.does(Deed::NotNow, &mut desk);

        assert!(ASKED.lock()[0].is_off());
        assert_eq!(files.shares.nearby(), [sharing("TOWER", "10.0.0.7")]);
    }

    #[test]
    fn a_computer_heard_of_both_ways_is_shown_once() {
        let mut shares = Shares {
            around: vec![
                Neighbour {
                    shares: false,
                    ssh_port: Some(22),
                    ..sharing("nas", "10.0.0.2")
                },
                sharing("box", "10.0.0.3"),
            ],
            ..Shares::default()
        };

        shares.has_found(vec![sharing("NAS", "10.0.0.2")], false);
        shares.has_found(
            vec![sharing("BOX", "10.0.1.3"), sharing("TOWER", "10.0.0.7")],
            false,
        );

        assert_eq!(
            shares.nearby(),
            [
                Neighbour {
                    ssh_port: Some(22),
                    ..sharing("nas", "10.0.0.2")
                },
                sharing("box", "10.0.0.3"),
                sharing("TOWER", "10.0.0.7"),
            ]
        );

        shares.has_found(vec![sharing("TOWER", "10.0.0.8")], true);

        assert_eq!(shares.nearby().len(), 3);
        assert_eq!(shares.called("10.0.0.8"), "TOWER");
        assert_eq!(shares.called("10.0.0.7"), "10.0.0.7");
    }

    fn sharing(name: &str, address: &str) -> Neighbour {
        Neighbour {
            name: name.to_owned(),
            address: address.to_owned(),
            shares: true,
            nfs_port: None,
            ssh_port: None,
        }
    }

    #[test]
    fn a_share_can_be_named_without_saying_how_it_is_reached() {
        let share = Address::read("smb://nas/music").map(Meant::from);

        assert_eq!(meant(" nas/music "), share);
        assert_eq!(meant(r"\\nas\music"), share);
        assert_eq!(
            meant("ssh://ada@nas/srv"),
            Computer::read("ssh://ada@nas/srv").map(Meant::Computer)
        );

        for typed in ["", "/home", "~/a", "http://nas", "./a"] {
            assert_eq!(meant(typed), None, "{typed}");
        }
    }

    #[test]
    fn who_one_is_gets_asked_only_when_a_host_wants_to_know() {
        let (mut files, mut desk) = a_visit(Stage::Asking);
        let shut = |wants_a_login| {
            Message::Net(Net::Listed(
                0,
                Err(Shut {
                    told: "it did not answer".to_owned(),
                    wants_a_login,
                }),
            ))
        };

        files.update(shut(true), &mut desk);

        assert_eq!(at_the_door(&files).stage, Stage::Login);
        assert_eq!(at_the_door(&files).trouble, None);

        files.update(Message::Net(Net::Password(Secret::of("wrong"))), &mut desk);
        files.update(shut(true), &mut desk);

        assert!(at_the_door(&files).trouble.is_some());
        assert!(at_the_door(&files).login.password.is_empty());

        files.update(shut(false), &mut desk);

        assert_eq!(at_the_door(&files).stage, Stage::Address);
        assert_eq!(
            at_the_door(&files).trouble.as_deref(),
            Some("it did not answer")
        );
    }

    #[test]
    fn debug_of_share_messages_and_state_says_nothing_of_the_password() {
        let (mut files, mut desk) = a_visit(Stage::Login);
        let short = Net::Password(Secret::of("a"));
        let long = Net::Password(Secret::of("hunter2-very-long-password"));

        assert_eq!(format!("{short:?}"), format!("{long:?}"));
        assert!(!format!("{long:?}").contains("hunter2"));

        files.update(Message::Net(short), &mut desk);

        let with_short = format!("{:?}", files.shares);

        files.update(Message::Net(long), &mut desk);

        let with_long = format!("{:?}", files.shares);

        assert_eq!(with_short, with_long);
        assert!(!with_long.contains("hunter2"));
    }

    #[test]
    fn a_share_password_is_cleared_on_cancel_closing_the_leaf_and_joining() {
        let (mut files, mut desk) = a_visit(Stage::Login);

        files.update(
            Message::Net(Net::Password(Secret::of("cancelled"))),
            &mut desk,
        );
        files.update(Message::Do(Deed::NotNow), &mut desk);

        assert!(files.shares.visit.is_none());

        let (mut files, mut desk) = a_visit(Stage::Login);

        files.update(Message::Net(Net::Password(Secret::of("closed"))), &mut desk);
        files.leaf_turned(view::VISITING, false, &mut desk);

        assert!(files.shares.visit.is_none());

        let (mut files, mut desk) = a_visit(Stage::Login);

        at_the_door(&files);
        files.shares.visit.as_mut().unwrap().address = Address::read("smb://127.0.0.77/music");
        files.update(Message::Net(Net::Password(Secret::of("right"))), &mut desk);
        files.update(
            Message::Net(Net::IsJoined(0, Ok(PathBuf::from("/usr")))),
            &mut desk,
        );

        assert!(files.shares.visit.is_none());
    }

    #[test]
    fn a_name_said_without_a_password_is_tried_as_it_is_and_not_as_a_guest() {
        let mut files = Files::new(PathBuf::from("/"));
        let mut desk = Desk::default();
        let tried = |files: &Files| at_the_door(files).login_to_try().name;

        files.update(
            Message::Net(Net::Visit(Address::read("smb://127.0.0.77/music").unwrap())),
            &mut desk,
        );

        assert_eq!(tried(&files), "Guest");

        files.update(
            Message::Net(Net::Visit(
                Address::read("smb://media@127.0.0.77/music").unwrap(),
            )),
            &mut desk,
        );

        assert_eq!(tried(&files), "media");

        let (mut files, mut desk) = a_visit(Stage::Login);

        files.update(
            Message::Net(Net::Typed(Field::Name, "media".to_owned())),
            &mut desk,
        );
        files.update(Message::Net(Net::GoOn), &mut desk);

        assert_eq!(tried(&files), "media");
    }

    #[test]
    fn a_name_that_was_refused_without_a_password_is_said_to_be_wrong() {
        let (mut files, mut desk) = a_visit(Stage::Login);

        files.update(
            Message::Net(Net::Typed(Field::Name, "media".to_owned())),
            &mut desk,
        );
        files.update(Message::Net(Net::GoOn), &mut desk);
        files.update(
            Message::Net(Net::Listed(
                1,
                Err(Shut {
                    told: "it wants to know".to_owned(),
                    wants_a_login: true,
                }),
            )),
            &mut desk,
        );

        assert_eq!(at_the_door(&files).stage, Stage::Login);
        assert!(at_the_door(&files).trouble.is_some());
    }

    #[test]
    fn an_answer_to_what_was_asked_before_changes_nothing() {
        let (mut files, mut desk) = a_visit(Stage::Asking);
        let listed = |number| Message::Net(Net::Listed(number, Ok::<Vec<Share>, _>(Vec::new())));

        files.update(listed(7), &mut desk);

        assert_eq!(at_the_door(&files).stage, Stage::Asking);

        files.update(listed(0), &mut desk);

        assert_eq!(at_the_door(&files).stage, Stage::Shares(Vec::new()));
    }

    fn no_keyring() -> Result<Keyring, KeyringError> {
        Err(KeyringError::Dismissed)
    }

    fn let_in(files: &mut Files, desk: &mut Desk<Message>, remembers: bool) {
        files.shares.keyring = KeyringLine::opened_by(no_keyring);
        files.shares.visit.as_mut().unwrap().address = Address::read("smb://127.0.0.77/music");
        files.update(
            Message::Net(Net::Typed(Field::Name, "media".to_owned())),
            desk,
        );
        files.update(Message::Net(Net::Password(Secret::of("right"))), desk);
        files.update(Message::Net(Net::Remember(remembers)), desk);
        files.update(Message::Net(Net::GoOn), desk);
        files.update(Message::Net(Net::IsLetIn(1, Ok(()))), desk);
    }

    #[test]
    fn enter_goes_on_after_it_was_ticked_as_the_password_is_typed_into_again() {
        let (mut files, mut desk) = a_visit(Stage::Login);

        files.update(Message::Net(Net::Remember(true)), &mut desk);

        assert_eq!(
            desk.wanted_keys(),
            Some(&Keys::Field(view::SHARE_PASSWORD.to_owned()))
        );
    }

    fn is_told_it_was_not_kept(desk: &mut Desk<Message>) -> bool {
        std::iter::from_fn(|| desk.next_posted(Duration::from_millis(1500)))
            .any(|message| matches!(message, Message::Net(Net::NotKept(_))))
    }

    #[test]
    fn a_password_is_kept_only_where_that_was_ticked_and_once_it_proved_right() {
        for remembers in [true, false] {
            let (mut files, mut desk) = a_visit(Stage::Login);

            let_in(&mut files, &mut desk, remembers);

            assert_eq!(is_told_it_was_not_kept(&mut desk), remembers);
        }

        let (mut files, mut desk) = a_visit(Stage::Login);

        files.shares.keyring = KeyringLine::opened_by(no_keyring);
        files.update(Message::Net(Net::Remember(true)), &mut desk);
        files.update(
            Message::Net(Net::Listed(
                0,
                Err(Shut {
                    told: "it wants to know".to_owned(),
                    wants_a_login: true,
                }),
            )),
            &mut desk,
        );

        assert!(!is_told_it_was_not_kept(&mut desk));
        assert!(at_the_door(&files).remembers);
    }

    #[test]
    fn a_kept_password_that_no_longer_works_is_said_so_and_leaves_the_name() {
        let (mut files, mut desk) = a_visit(Stage::Asking);
        let kept = Login {
            name: "media".to_owned(),
            password: Secret::of("old"),
        };

        files.update(Message::Net(Net::Remembered(0, kept, true)), &mut desk);
        files.update(
            Message::Net(Net::Listed(
                0,
                Err(Shut {
                    told: "it wants to know".to_owned(),
                    wants_a_login: true,
                }),
            )),
            &mut desk,
        );

        let visit = at_the_door(&files);

        assert_eq!(visit.stage, Stage::Login);
        assert_eq!(visit.login.name, "media");
        assert!(visit.login.password.is_empty());
        assert_eq!(
            visit.trouble.as_deref(),
            Some("The saved password no longer works")
        );
    }

    #[test]
    fn a_share_that_is_open_already_is_gone_to_without_asking() {
        let (mut files, mut desk) = a_visit(Stage::Shares(Vec::new()));

        files.shares.joined = vec![Joined::Share {
            kind: ShareKind::Smb,
            host: "127.0.0.77".to_owned(),
            share: "Music".to_owned(),
            at: PathBuf::from("/usr"),
        }];
        files.update(
            Message::Net(Net::Open(ShareKind::Smb, "music".to_owned())),
            &mut desk,
        );

        assert!(files.shares.visit.is_none());
        assert_eq!(
            files.shown().asked.as_ref().map(|asked| asked.path.clone()),
            Some(PathBuf::from("/usr"))
        );
    }

    fn reaches(computer: &Computer, _: &CallOff) -> Result<Arrived, Unreached> {
        match computer.host() {
            "shut" => Err(Unreached::Refused {
                host: "shut".to_owned(),
            }),
            _ => Ok(Arrived {
                at: PathBuf::from("/usr"),
                shown: PathBuf::from("/usr/share"),
            }),
        }
    }

    fn at_a_computer(typed: &str) -> (Files, Desk<Message>) {
        let mut files = Files::new(PathBuf::from("/"));
        let mut desk = Desk::default();

        files.shares.reach = ReachBy(reaches);
        files.update(Message::Net(Net::Connect), &mut desk);
        files.update(
            Message::Net(Net::Typed(Field::Address, typed.to_owned())),
            &mut desk,
        );
        files.update(Message::Net(Net::GoOn), &mut desk);
        (files, desk)
    }

    fn answer(files: &mut Files, desk: &mut Desk<Message>) {
        let reached = std::iter::from_fn(|| desk.next_posted(Duration::from_secs(10)))
            .find(|message| matches!(message, Message::Net(Net::IsReached(..))))
            .unwrap();

        files.update(reached, desk);
    }

    fn asked_for(files: &Files) -> Option<PathBuf> {
        files.shown().asked.as_ref().map(|asked| asked.path.clone())
    }

    #[test]
    fn another_computer_is_waited_for_and_then_gone_to_where_it_says() {
        let (mut files, mut desk) = at_a_computer("sftp://ada@box");

        assert_eq!(at_the_door(&files).stage, Stage::Asking);
        assert_eq!(at_the_door(&files).host(), Some("box"));
        assert!(!at_the_door(&files).can_go_on());

        answer(&mut files, &mut desk);

        assert!(files.shares.visit.is_none());
        assert_eq!(asked_for(&files), Some(PathBuf::from("/usr/share")));
    }

    #[test]
    fn a_computer_that_stays_shut_says_why_and_the_address_can_be_changed() {
        let (mut files, mut desk) = at_a_computer("ssh://shut");

        answer(&mut files, &mut desk);

        let visit = at_the_door(&files);

        assert_eq!(visit.stage, Stage::Address);
        assert_eq!(visit.trouble.as_deref(), Some("shut rejected the sign-in"));
        assert_eq!(visit.typed, "sftp://shut");
    }

    #[test]
    fn a_computer_that_is_mounted_already_is_gone_to_without_reaching_it_again() {
        let mut files = Files::new(PathBuf::from("/"));
        let mut desk = Desk::default();

        files.shares.joined = vec![Joined::Computer {
            computer: Computer::read("sftp://ada@box").unwrap(),
            at: PathBuf::from("/usr"),
        }];
        files.update(
            Message::Net(Net::Reach(Computer::read("ssh://ada@BOX/share").unwrap())),
            &mut desk,
        );

        assert!(files.shares.visit.is_none());
        assert_eq!(asked_for(&files), Some(PathBuf::from("/usr/share")));
    }

    #[test]
    fn a_computer_whose_line_was_lost_is_offered_again_at_the_same_folder() {
        let mut files = Files::new(PathBuf::from("/"));
        let mut desk = Desk::default();
        let computer = Computer::read("sftp://box").unwrap();

        files.shares.reach = ReachBy(reaches);
        files.shares.joined = vec![Joined::Computer {
            computer: computer.clone(),
            at: PathBuf::from("/nowhere/box"),
        }];
        files.offer_to_reach_again(
            &computer,
            PathBuf::from("/nowhere/box"),
            std::path::Path::new("/nowhere/box/srv"),
            &mut desk,
        );

        let visit = at_the_door(&files);

        assert_eq!(visit.typed, "sftp://box/srv");
        assert!(visit.trouble.is_some() && visit.can_go_on());

        files.update(Message::Net(Net::GoOn), &mut desk);

        assert_eq!(at_the_door(&files).stage, Stage::Asking);

        answer(&mut files, &mut desk);

        assert!(files.shares.visit.is_none());
    }

    #[test]
    fn a_card_another_window_took_the_place_of_goes_on_and_comes_back_only_with_trouble() {
        let (mut files, mut desk) = at_a_computer("sftp://box");

        files.shares.put_the_visit_aside();
        answer(&mut files, &mut desk);

        assert_eq!(asked_for(&files), Some(PathBuf::from("/usr/share")));

        let (mut files, mut desk) = at_a_computer("sftp://shut");

        files.shares.put_the_visit_aside();

        assert!(at_the_door(&files).is_put_aside);

        answer(&mut files, &mut desk);

        assert!(at_the_door(&files).trouble.is_some());
        assert!(!at_the_door(&files).is_put_aside);
    }

    #[test]
    fn nfs_addresses_short_names_and_read_only_notes_explain_what_the_server_means() {
        let nfs = Address::read("nfs://nas/srv/music").map(Meant::from);

        assert_eq!(meant("nfs://nas/srv/music"), nfs);
        assert_eq!(meant("nas:/srv/music"), nfs);

        let shares = Shares {
            joined: vec![
                Joined::Share {
                    kind: ShareKind::Nfs,
                    host: "nas".to_owned(),
                    share: "/srv/music".to_owned(),
                    at: PathBuf::from("/run/vde/shares/7/nfs:nas/music"),
                },
                Joined::Share {
                    kind: ShareKind::Nfs,
                    host: "nas".to_owned(),
                    share: "/".to_owned(),
                    at: PathBuf::from("/run/vde/shares/7/nfs:nas/root"),
                },
            ],
            ..Shares::default()
        };

        assert_eq!(shares.short_name_of(&shares.joined[0]), "music");
        assert_eq!(shares.short_name_of(&shares.joined[1]), "nas");
        assert_eq!(
            shares.opened(&Address::read("nfs://nas/srv/music").unwrap()),
            Some(PathBuf::from("/run/vde/shares/7/nfs:nas/music"))
        );
        assert_eq!(
            shares.opened(&Address::read("nfs://nas/srv/Music").unwrap()),
            None
        );

        let yours = rustix::process::getuid().as_raw();
        let other_owner = yours.wrapping_add(1);
        let folder = |write_access, owner| Folder {
            path: PathBuf::from("/run/vde/shares/7/nfs:nas/music/albums"),
            owner,
            write_access,
            ..Folder::default()
        };

        assert_eq!(
            shares.nfs_read_only_note(&folder(WriteAccess::Allowed, Some(other_owner))),
            None
        );
        assert_eq!(
            shares
                .nfs_read_only_note(&folder(WriteAccess::ReadOnly, Some(other_owner)))
                .as_deref(),
            Some("Read-only: the server shared this folder for reading only.")
        );
        assert_eq!(
            shares
                .nfs_read_only_note(&folder(WriteAccess::Denied, Some(other_owner)))
                .as_deref(),
            Some(
                format!(
                    "Read-only: this folder belongs to user ID {other_owner} on the server, \
                     while yours is {yours}."
                )
                .as_str()
            )
        );
        assert_eq!(
            shares
                .nfs_read_only_note(&folder(WriteAccess::Denied, Some(yours)))
                .as_deref(),
            Some(
                format!(
                    "Read-only: the server does not allow user ID {yours} to change this folder."
                )
                .as_str()
            )
        );
    }

    #[test]
    fn closing_the_card_calls_the_reaching_off() {
        let (mut files, mut desk) = at_a_computer("sftp://box");
        let call_off = at_the_door(&files).call_off.clone();

        files.leaf_turned(view::VISITING, false, &mut desk);

        assert!(files.shares.visit.is_none());
        assert!(matches!(
            vde_shares::reach(&Computer::read("sftp://box").unwrap(), &call_off),
            Err(Unreached::CalledOff { .. })
        ));
    }

    #[test]
    fn paired_phones_appear_in_the_sidebar_and_handle_near_away_not_allowed_mounted_and_unmounted()
    {
        use std::{path::Path, sync::Arc};

        use vde_phones_client::{Device, DeviceKey, DeviceKind, Powers};
        use vde_shares::{Arrived, Joined, PhoneAddress};
        use vde_toolkit::{App, Element, Tone, widgets::Icon};

        use super::{Net, ReachPhoneBy};
        use crate::sidebar;

        fn collect_spots<'a>(
            element: &'a Element<Message>,
            out: &mut Vec<&'a vde_toolkit::Spot<Message>>,
        ) {
            match element {
                Element::Spot(spot) => out.push(spot),

                Element::Several(_, items) => {
                    for item in items {
                        collect_spots(item, out);
                    }
                }

                Element::Scrolled(_, content)
                | Element::AsTallAs(_, content)
                | Element::Told(_, content)
                | Element::Takes(_, content)
                | Element::Keeps(_, content)
                | Element::OpensWhenHeld(_, content)
                | Element::Shuffled(_, _, content) => collect_spots(content, out),
                _ => {}
            }
        }

        let make_phone = |byte: u8, name: &str, is_near: bool, browse: bool| Device {
            last_used_secs: 0,
            key: DeviceKey([byte; 32]),
            name: name.to_owned(),
            remote_name: name.to_owned(),
            kind: DeviceKind::Phone,
            system: "Android 15".to_owned(),
            version: "0.1.0".to_owned(),
            is_near,
            has_introduced: true,
            battery: None,
            may: Powers::DEFAULT_MAY,
            can: Powers::ALL,
            allows: Powers::NONE.with(vde_phones_client::Power::BrowseFiles, browse),
            sends_clipboard: false,
        };

        let mut files = Files::new(PathBuf::from("/usr"));
        let mut desk = Desk::default();

        let mounted_key = DeviceKey([1; 32]);
        let near_key = DeviceKey([2; 32]);
        let away_key = DeviceKey([3; 32]);
        let disallowed_key = DeviceKey([4; 32]);

        files.devices = Arc::new(vec![
            make_phone(1, "Fairphone 5", true, true),
            make_phone(2, "Pixel 9", true, true),
            make_phone(3, "Work Phone", false, true),
            make_phone(4, "Locked Phone", true, false),
        ]);
        files.shares.joined = vec![Joined::Phone {
            phone: PhoneAddress(mounted_key.0),
            at: PathBuf::from("/usr/share"),
        }];
        files.shares.reach_phone = ReachPhoneBy(|_, _, _| {
            Ok(Arrived {
                at: PathBuf::from("/usr/bin"),
                shown: PathBuf::from("/usr/bin"),
            })
        });

        let tree = sidebar::of(&files);
        let mut spots = Vec::new();

        collect_spots(&tree, &mut spots);

        let spot_of = |label: &str| {
            spots
                .iter()
                .find(|spot| spot.text == label)
                .unwrap_or_else(|| panic!("missing sidebar spot {label:?}"))
        };

        let mounted_spot = spot_of("Fairphone 5");
        let near_spot = spot_of("Pixel 9");
        let away_spot = spot_of("Work Phone");
        let disallowed_spot = spot_of("Locked Phone");

        assert_eq!(mounted_spot.icon, Icon::Phone);
        assert_eq!(mounted_spot.tone, Tone::Plain);
        assert!(mounted_spot.end.is_some());

        assert_eq!(near_spot.icon, Icon::Phone);
        assert_eq!(near_spot.tone, Tone::Plain);
        assert!(near_spot.end.is_none());

        assert_eq!(away_spot.icon, Icon::Phone);
        assert_eq!(away_spot.tone, Tone::Faint);
        assert!(away_spot.end.is_none());

        assert_eq!(disallowed_spot.icon, Icon::Phone);
        assert_eq!(disallowed_spot.tone, Tone::Faint);
        assert!(disallowed_spot.end.is_none());

        let mounted_menu = (mounted_spot.menu.as_ref().unwrap())();

        assert!(
            mounted_menu
                .iter()
                .flatten()
                .any(|entry| entry.icon == Icon::Eject)
        );

        files.update(Message::Net(Net::ReachPhone(disallowed_key)), &mut desk);

        assert!(files.shares.visit.is_none());
        assert_eq!(
            desk.said(),
            Some(
                "Turn on “Browse files from your computer” for this computer in the VDE app on Locked Phone."
            )
        );

        files.update(Message::Net(Net::ReachPhone(away_key)), &mut desk);

        assert!(files.shares.visit.is_none());
        assert_eq!(desk.said(), Some("Work Phone is away"));

        files.update(Message::Net(Net::ReachPhone(near_key)), &mut desk);

        assert!(files.shares.visit.is_none());

        let posted = desk
            .next_posted(std::time::Duration::from_secs(2))
            .expect("mount finishes");

        files.update(posted, &mut desk);

        assert_eq!(
            files
                .shown()
                .asked
                .as_ref()
                .map(|asked| asked.path.as_path()),
            Some(Path::new("/usr/bin"))
        );

        files.update(Message::Net(Net::ReachPhone(mounted_key)), &mut desk);

        assert_eq!(
            files
                .shown()
                .asked
                .as_ref()
                .map(|asked| asked.path.as_path()),
            Some(Path::new("/usr/share"))
        );

        let phone_joined = Joined::Phone {
            phone: PhoneAddress(mounted_key.0),
            at: PathBuf::from("/usr/share"),
        };

        assert_eq!(
            sidebar::name_of_a_joined(&files, &phone_joined),
            "Fairphone 5"
        );

        files.update(
            Message::Net(Net::IsLetGo(Ok(PathBuf::from("/usr/share")))),
            &mut desk,
        );
        files.shares.joined.clear();

        let tree_after_unmount = sidebar::of(&files);
        let mut spots_after_unmount = Vec::new();

        collect_spots(&tree_after_unmount, &mut spots_after_unmount);

        let unmounted_spot = spots_after_unmount
            .iter()
            .find(|spot| spot.text == "Fairphone 5")
            .unwrap();

        assert_eq!(unmounted_spot.icon, Icon::Phone);
        assert_eq!(unmounted_spot.tone, Tone::Plain);
        assert!(unmounted_spot.end.is_none());

        let unmounted_menu = (unmounted_spot.menu.as_ref().unwrap())();

        assert!(
            !unmounted_menu
                .iter()
                .flatten()
                .any(|entry| entry.icon == Icon::Eject)
        );
    }
}
