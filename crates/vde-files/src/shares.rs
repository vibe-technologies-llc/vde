use std::{
    env,
    path::{Path, PathBuf},
    thread,
};

use vde_core::Secret;
use vde_shares::{
    Address, Arrived, CallOff, Computer, Error, Joined, KeyringLine, Knocked, Login, Meant,
    Neighbour, Neighbours, Place, Share, Unreached, knocked, look_for_windows_computers, shares_of,
    try_the_door,
};
use vde_toolkit::{Desk, Post};
use vde_work::{ToJoin, Trouble, Why};

use crate::{
    files::{Files, Message, told},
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
    Typed(Field, String),
    Password(Secret),
    Remember(bool),
    GoOn,
    Remembered(u64, Login, bool),
    NotKept(String),
    Listed(u64, Result<Vec<Share>, Shut>),
    Open(String),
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
    has_signed_in: bool,
    kept_was_wrong: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct ReachBy(pub fn(&Computer, &CallOff) -> Result<Arrived, Unreached>);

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
            Joined::Share { share, .. } => share,
            Joined::Computer { computer, .. } => self.called(computer.host()),
        }
    }

    pub fn hold(&self, path: &Path) -> bool {
        self.joined
            .iter()
            .any(|joined| path.starts_with(joined.at()))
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
                host,
                share: joined_share,
                at,
            } if host.eq_ignore_ascii_case(&address.host)
                && joined_share.eq_ignore_ascii_case(share) =>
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
            Net::Joined(joined) => self.shares.joined = joined,

            Net::Connect => {
                self.shares.drop_the_visit();
                self.shares.visit = Some(Visit::new());
                self.shares.looks_for_windows_computers(desk);
                desk.raise(view::VISITING);
            }

            Net::Visit(address) => self.visit(address, desk),
            Net::Reach(computer) => self.reach_a_computer(computer, desk),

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

            Net::Open(share) => {
                if let Some(address) = self
                    .shares
                    .visit
                    .as_mut()
                    .and_then(|visit| visit.address.as_mut())
                {
                    address.share = Some(share);

                    let address = address.clone();

                    match self.shares.opened(&address) {
                        Some(path) => self.arrive(path, desk),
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

            Net::Listed(..) | Net::IsLetIn(..) | Net::IsJoined(..) | Net::IsReached(..) => {}

            Net::LetGo(at) => {
                let post = desk.post();

                let is_a_computer = self
                    .shares
                    .computer_holding(&at)
                    .is_some_and(|(_, mounted)| mounted == at);

                self.leave_what_is_below(&at, desk);
                thread::spawn(move || {
                    let parted = if is_a_computer {
                        let_go_of_a_computer(at)
                    } else {
                        vde_work::part_with(at)
                    };

                    post.send(Message::Net(Net::IsLetGo(parted)))
                });
            }

            Net::IsLetGo(Ok(at)) => desk.say(words::share_let_go(vde_work::name_of(&at))),
            Net::IsLetGo(Err(trouble)) => desk.say(trouble.told),
        }
    }

    fn visit(&mut self, address: Address, desk: &mut Desk<Message>) {
        if let Some(path) = self.shares.opened(&address) {
            self.arrive(path, desk);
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
        Joined::Computer { .. } => true,
    }
}

fn let_go_of_a_computer(at: PathBuf) -> Result<PathBuf, Trouble> {
    match vde_shares::let_go(&at) {
        Ok(()) => Ok(at),
        Err(error) => Err(Trouble {
            told: error.to_string(),
            why: Why::Other,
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
        Meant, Neighbour, Share, Unreached,
    };
    use vde_toolkit::{App, Desk, Keys, Post};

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
            host: "127.0.0.77".to_owned(),
            share: "Music".to_owned(),
            at: PathBuf::from("/usr"),
        }];
        files.update(Message::Net(Net::Open("music".to_owned())), &mut desk);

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
}
