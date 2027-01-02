use std::{
    collections::HashMap,
    path::PathBuf,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

use parking_lot::Mutex;
use vde_core::Secret;
use vde_status::{Around, InUse, Link, Lock, Nearby, Network, NotJoined, Pulse, Pulses, Tunnel};
use vde_toolkit::{
    Awaited, Element, Ground, Menus, Password, Post, Quick, Room, Row, RowEnd, SecretTyping,
    Ticked, Title, Tone,
    in_a_card::{self, CardRow},
    widgets::{Entry, Icon},
};
use vde_words::common;

use crate::{
    joining::{Field, Form, Told, can_be_a_password},
    shared::{blank, framed, opened, said, scrolled, small, stays_in_order, under_the_name},
    vpn::Standing,
    words,
};

const PATIENCE_WITH_A_TUNNEL: Duration = Duration::from_secs(60);

#[derive(Clone, Debug)]
pub enum Asked {
    Heard(Option<Around>),
    Felt(HashMap<String, Pulse>),
    Turn(bool),
    Join(Box<Nearby>),
    Leave(Box<Nearby>),
    Disconnect(Box<InUse>),
    Forget(Box<Nearby>),
    Parted(String, u64, Result<(), String>),
    Typed(Secret),
    JoinByItself(bool),
    JoinWithThePassword,
    NotNow,
    Ended(Ending),
    Turned(Box<Tunnel>),
    ShowThePassword,
    JoinHidden,
    Told(Told),
    Submit,
    Choose(Field),
    Chosen(Field, PathBuf),
    FormEnded(u64, Ending),
    NotTurned(u64, String),
    TunnelNotTurned(String, u64),
    TunnelTurned(String, bool),
    LetThePersonSignIn(Box<Tunnel>),
    LookUpTheServerAgain(Box<Tunnel>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ending {
    Joined,
    TurnedAway {
        nearby: Box<Nearby>,
        account: Option<String>,
        why: String,
    },
    Failed(String),
    TunnelFailed {
        name: String,
        attempt: u64,
        why: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Parting {
    Leaves,
    Forgets,
}

#[derive(Debug)]
struct Going {
    parting: Parting,
    attempt: u64,
    is_done: bool,
}

#[derive(Debug, Default)]
struct Feeling {
    tunnels: Option<Vec<Tunnel>>,
    pulses: Pulses,
}

#[derive(Debug, Default)]
pub struct Air {
    around: Option<Around>,
    feeling: Arc<Mutex<Feeling>>,
    felt: HashMap<String, Pulse>,
    is_open: Arc<AtomicBool>,
    was_listed: bool,
    asks: Option<Nearby>,
    password: Secret,
    tried: Secret,
    account: Option<String>,
    shows_the_password: bool,
    joining: Option<Nearby>,
    failed: Option<String>,
    tunnel_failed: Option<String>,
    wifi: Awaited,
    tunnels: HashMap<String, Awaited>,
    partings: HashMap<String, Going>,
    form: Option<Form>,
    attempt: u64,
    attempts: u64,
}

impl Parting {
    fn word(self) -> &'static str {
        match self {
            Self::Leaves => words::disconnecting(),
            Self::Forgets => words::forgetting(),
        }
    }

    fn has_happened(self, name: &str, around: &Around) -> bool {
        let mut nearby = around
            .networks
            .iter()
            .chain(&around.cabled)
            .filter(|nearby| nearby.name == name);

        match self {
            Self::Forgets => !nearby.any(Nearby::is_known),

            Self::Leaves => {
                !nearby.any(|nearby| nearby.is_joined)
                    && !around.in_use.iter().any(|used| used.saved.name == name)
            }
        }
    }
}

impl Air {
    pub fn begin<M: From<Asked> + Send + 'static>(&mut self, post: &Post<M>) {
        self.watch(true, post);
    }

    pub fn watch<M: From<Asked> + Send + 'static>(&mut self, looks: bool, post: &Post<M>) {
        let (is_open, post) = (Arc::new(AtomicBool::new(true)), post.clone());

        self.is_open.store(false, Ordering::Relaxed);
        self.is_open = Arc::clone(&is_open);
        self.was_listed = false;
        self.feel(&is_open, &post);

        let feeling = Arc::clone(&self.feeling);

        Around::watched(Arc::new(AtomicBool::new(looks)), move |around| {
            feeling.lock().tunnels = around.as_ref().map(|around| around.tunnels.clone());
            is_open.load(Ordering::Relaxed) && post.send(M::from(Asked::Heard(around)))
        });
    }

    fn keep_the_order_of(&mut self, around: &mut Around) {
        let before = self.around.as_ref().filter(|_| self.was_listed);

        if let Some(before) = before {
            stays_in_order(&mut around.networks, &before.networks, |nearby| {
                nearby.name.clone()
            });
            stays_in_order(&mut around.tunnels, &before.tunnels, |tunnel| {
                tunnel.name.clone()
            });
        }

        self.was_listed = self.is_open.load(Ordering::Relaxed);
    }

    fn feel<M: From<Asked> + Send + 'static>(&self, is_open: &Arc<AtomicBool>, post: &Post<M>) {
        const LOOKS_EVERY: Duration = Duration::from_secs(1);
        const UNTIL_ANYTHING_IS_KNOWN: Duration = Duration::from_millis(100);

        let (feeling, is_open, post) =
            (Arc::clone(&self.feeling), Arc::clone(is_open), post.clone());

        thread::spawn(move || {
            let mut last = HashMap::new();

            while is_open.load(Ordering::Relaxed) {
                let felt = {
                    let Feeling { tunnels, pulses } = &mut *feeling.lock();

                    tunnels.as_ref().map(|tunnels| pulses.look(tunnels))
                };
                let waits = match felt {
                    Some(_) => LOOKS_EVERY,
                    None => UNTIL_ANYTHING_IS_KNOWN,
                };

                if let Some(felt) = felt.filter(|felt| *felt != last) {
                    last.clone_from(&felt);

                    if !post.send(M::from(Asked::Felt(felt))) {
                        return;
                    }
                }

                thread::sleep(waits);
            }
        });
    }

    pub fn end(&mut self) {
        self.is_open.store(false, Ordering::Relaxed);
        self.leave_the_password();
    }

    pub fn leave_the_password(&mut self) {
        self.ask_for(None);
    }

    pub const fn asks_something(&self) -> bool {
        self.asks.is_some() || self.form.is_some()
    }

    pub const fn form(&self) -> Option<&Form> {
        self.form.as_ref()
    }

    pub fn failed(&self) -> Option<&str> {
        self.failed.as_deref().filter(|_| self.asks.is_none())
    }

    pub fn tunnel_failed(&self) -> Option<&str> {
        self.tunnel_failed.as_deref()
    }

    pub const fn joining(&self) -> Option<&Nearby> {
        self.joining.as_ref()
    }

    pub const fn around(&self) -> Option<&Around> {
        self.around.as_ref()
    }

    pub fn take<M: From<Asked> + Send + 'static>(&mut self, asked: Asked, post: &Post<M>) {
        match asked {
            Asked::Heard(mut around) => {
                if let Some(around) = &mut around {
                    self.keep_the_order_of(around);
                }

                self.heard(around);
            }

            Asked::Felt(felt) => self.felt = felt,
            Asked::Turn(is_on) => self.turn_the_wifi(is_on, post),

            Asked::NotTurned(attempt, why) => {
                self.wifi.fail(attempt, why);
            }

            Asked::TunnelTurned(name, is_open) => {
                let mut tunnels = self
                    .around
                    .iter_mut()
                    .flat_map(|around| &mut around.tunnels);

                if let Some(tunnel) = tunnels.find(|tunnel| tunnel.name == name) {
                    tunnel.is_heard_to_be(is_open);
                }

                if let Some(awaited) = self.tunnels.get_mut(&name) {
                    awaited.hear(is_open);
                }
            }

            Asked::TunnelNotTurned(name, attempt) if self.waits_for_the_person(&name) => {
                let post = post.clone();

                thread::spawn(move || {
                    thread::sleep(PATIENCE_WITH_A_TUNNEL);
                    post.send(M::from(Asked::TunnelNotTurned(name, attempt)));
                });
            }

            Asked::TunnelNotTurned(name, attempt) => {
                let why = words::not_responding(&name);

                if let Some(tunnel) = self.tunnels.get_mut(&name)
                    && tunnel.fail(attempt, why.clone())
                {
                    self.tunnel_failed = Some(why);
                }
            }

            Asked::Leave(nearby) => {
                if let Some(ended) = self.parts(Parting::Leaves, &nearby.name, post) {
                    nearby.leave(ended);
                }
            }

            Asked::Disconnect(used) => {
                if let Some(ended) = self.parts(Parting::Leaves, &used.saved.name, post) {
                    used.leave(ended);
                }
            }

            Asked::Forget(nearby) => {
                if let Some(ended) = self.parts(Parting::Forgets, &nearby.name, post) {
                    nearby.forget(ended);
                }
            }

            Asked::Parted(name, attempt, done) => self.parted(&name, attempt, done),

            Asked::Typed(password) => self.password = password,

            Asked::Turned(tunnel) => self.turn_a_tunnel(*tunnel, post),

            Asked::LetThePersonSignIn(tunnel) => {
                const LONG_ENOUGH: Duration = Duration::from_secs(5 * 60);

                if let Some(ended) = self.begins_with(&tunnel, false, post) {
                    tunnel.let_the_person_sign_in(LONG_ENOUGH, ended);
                }
            }

            Asked::LookUpTheServerAgain(tunnel) => {
                if let Some(ended) = self.begins_with(&tunnel, true, post) {
                    tunnel.look_up_the_server_again(ended);
                }
            }

            Asked::JoinByItself(joins) => {
                if let Some(nearby) = &mut self.asks {
                    nearby.joins_by_itself = joins;
                }
            }

            Asked::NotNow => self.ask_for(None),
            Asked::ShowThePassword => self.shows_the_password = !self.shows_the_password,
            Asked::JoinHidden => self.open(Form::hidden()),

            Asked::Told(told) => {
                if let Some(form) = &mut self.form {
                    form.take(told);
                }
            }

            Asked::Submit => self.submit(post),
            Asked::Choose(_) => {}

            Asked::Chosen(field, path) => {
                if let Some(form) = &mut self.form {
                    form.choose(field, &path);
                }
            }

            Asked::FormEnded(attempt, ending) => self.form_ended(attempt, ending),

            Asked::Join(nearby) if nearby.is_known() || nearby.lock == Lock::Open => {
                self.join(*nearby, None, post);
            }

            Asked::Join(nearby) if matches!(nearby.lock, Lock::Account | Lock::StrongAccount) => {
                self.open(Form::of(*nearby));
            }

            Asked::Join(nearby) => self.ask_for(Some(*nearby)),

            Asked::JoinWithThePassword => {
                let password = std::mem::take(&mut self.password);

                if let Some(nearby) = self.asks.take() {
                    self.join(nearby, Some(password.clone()), post);
                    self.tried = password;
                }
            }

            Asked::Ended(Ending::Joined) => {
                self.tried.clear();
                self.joining = None;
            }

            Asked::Ended(Ending::TurnedAway {
                nearby,
                account,
                why,
            }) => {
                let tried = std::mem::take(&mut self.tried);
                let asks_again = account.is_some()
                    || matches!(nearby.lock, Lock::Password | Lock::NewerPassword);

                self.joining = None;
                self.ask_for(asks_again.then_some(*nearby));

                if asks_again {
                    self.password = tried;
                    self.account = account;
                }

                self.failed = Some(why);
            }

            Asked::Ended(Ending::Failed(why)) => {
                self.password.clear();
                self.tried.clear();
                self.joining = None;
                self.failed = Some(why);
            }

            Asked::Ended(Ending::TunnelFailed { name, attempt, why }) => {
                if let Some(tunnel) = self.tunnels.get_mut(&name)
                    && tunnel.fail(attempt, why.clone())
                {
                    self.tunnel_failed = Some(why);
                }
            }
        }
    }

    pub fn wishing(wifi: bool, tunnel: &str) -> Self {
        let mut air = Self::default();

        air.wifi.begin(wifi, !wifi);
        air.tunnels
            .entry(tunnel.to_owned())
            .or_default()
            .begin(true, false);
        air
    }

    pub const fn wifi(&self) -> &Awaited {
        &self.wifi
    }

    pub fn tunnel(&self, name: &str) -> Awaited {
        let begun_here = self.tunnels.get(name).cloned().unwrap_or_default();
        let is_opening = self.tunnel_around(name).is_some_and(|one| one.is_opening);

        if begun_here.is_working() || !is_opening {
            return begun_here;
        }

        let mut begun_elsewhere = Awaited::default();

        begun_elsewhere.begin(true, false);
        begun_elsewhere
    }

    pub fn standing(&self, tunnel: &Tunnel) -> Option<Standing> {
        let is_trusted_here = self.around.as_ref().is_some_and(|around| around.is_trusted);

        Standing::of(
            tunnel,
            &self.tunnel(&tunnel.name),
            self.pulse(&tunnel.name),
            is_trusted_here,
        )
    }

    pub fn pulse(&self, name: &str) -> Option<&Pulse> {
        self.felt.get(name)
    }

    pub fn waits_for_the_person(&self, name: &str) -> bool {
        self.tunnel_around(name)
            .is_some_and(|tunnel| tunnel.waits_for_the_person)
    }

    pub fn parting(&self, name: &str) -> Option<Parting> {
        self.partings.get(name).map(|going| going.parting)
    }

    pub fn parts<M: From<Asked> + Send + 'static>(
        &mut self,
        parting: Parting,
        name: &str,
        post: &Post<M>,
    ) -> Option<impl FnOnce(Result<(), NotJoined>) + Send + 'static + use<M>> {
        const PATIENCE: Duration = Duration::from_secs(60);

        if self.parting(name).is_some() {
            return None;
        }

        let (says, tells) = (post.clone(), post.clone());
        let (silent, ended) = (name.to_owned(), name.to_owned());

        self.attempts += 1;

        let attempt = self.attempts;

        thread::spawn(move || {
            thread::sleep(PATIENCE);

            let why = words::not_responding(&silent);

            says.send(M::from(Asked::Parted(silent, attempt, Err(why))));
        });
        self.failed = None;
        self.partings.insert(
            name.to_owned(),
            Going {
                parting,
                attempt,
                is_done: false,
            },
        );

        Some(move |done: Result<(), NotJoined>| {
            let done = done.map_err(|why| why.to_string());

            tells.send(M::from(Asked::Parted(ended, attempt, done)));
        })
    }

    fn parted(&mut self, name: &str, attempt: u64, done: Result<(), String>) {
        let Some(going) = self
            .partings
            .get_mut(name)
            .filter(|going| going.attempt == attempt)
        else {
            return;
        };

        match done {
            Ok(()) => going.is_done = true,

            Err(_) if going.is_done => {}

            Err(why) => {
                self.partings.remove(name);
                self.failed = Some(why);
            }
        }
    }

    fn tunnel_around(&self, name: &str) -> Option<&Tunnel> {
        self.around
            .iter()
            .flat_map(|around| &around.tunnels)
            .find(|tunnel| tunnel.name == name)
    }

    pub fn hear_of_the_wifi(&mut self, is_on: Option<bool>) {
        if let Some(is_on) = is_on {
            self.wifi.hear(is_on);
        }
    }

    fn heard(&mut self, around: Option<Around>) {
        if let Some(around) = &around {
            self.wifi.hear(around.is_on);
            self.tunnels.retain(|name, awaited| {
                let Some(tunnel) = around.tunnels.iter().find(|tunnel| tunnel.name == *name) else {
                    return false;
                };

                if !tunnel.is_opening {
                    awaited.hear(if awaited.is_on(tunnel.is_on()) {
                        tunnel.is_open
                    } else {
                        tunnel.is_on()
                    });
                }

                awaited.is_working() || awaited.failed().is_some()
            });
            self.partings
                .retain(|name, going| !going.is_done && !going.parting.has_happened(name, around));
        }

        self.around = around;
    }

    fn turn_the_wifi<M: From<Asked> + Send + 'static>(&mut self, is_on: bool, post: &Post<M>) {
        let (says, tells) = (post.clone(), post.clone());

        let attempt =
            self.wifi
                .begin_and_wait((is_on, !is_on), Awaited::PATIENCE, move |attempt| {
                    let why = words::not_responding("Wi-Fi");

                    says.send(M::from(Asked::NotTurned(attempt, why)));
                });

        Around::turn(is_on, move |done| {
            if let Err(why) = done {
                tells.send(M::from(Asked::NotTurned(attempt, why.to_string())));
            }
        });
    }

    fn turn_a_tunnel<M: From<Asked> + Send + 'static>(&mut self, tunnel: Tunnel, post: &Post<M>) {
        let opens = !tunnel.is_turned_on();

        if let Some(ended) = self.begins_with(&tunnel, opens, post) {
            tunnel.open_or_close(ended);
        }
    }

    fn begins_with<M: From<Asked> + Send + 'static>(
        &mut self,
        tunnel: &Tunnel,
        opens: bool,
        post: &Post<M>,
    ) -> Option<impl FnOnce(Result<(), NotJoined>) + Send + 'static + use<M>> {
        let awaited = self.tunnels.entry(tunnel.name.clone()).or_default();
        let is_called_off = !opens && awaited.is_on(false);

        if awaited.is_working() && !is_called_off {
            return None;
        }

        let (says, tells) = (post.clone(), post.clone());
        let (name, called) = (tunnel.name.clone(), tunnel.name.clone());

        self.tunnel_failed = None;

        let attempt =
            awaited.begin_and_wait((opens, !opens), PATIENCE_WITH_A_TUNNEL, move |attempt| {
                says.send(M::from(Asked::TunnelNotTurned(name, attempt)));
            });

        Some(move |done: Result<(), NotJoined>| {
            let asked = match done {
                Ok(()) => Asked::TunnelTurned(called, opens),

                Err(why) => Asked::Ended(Ending::TunnelFailed {
                    name: called,
                    attempt,
                    why: why.to_string(),
                }),
            };

            tells.send(M::from(asked));
        })
    }

    fn ask_for(&mut self, nearby: Option<Nearby>) {
        self.password.clear();
        self.tried.clear();
        self.account = None;
        self.shows_the_password = false;
        self.failed = None;
        self.asks = nearby;
        self.form = None;
        self.attempt += 1;
    }

    fn open(&mut self, form: Form) {
        self.ask_for(None);
        self.form = Some(form);
    }

    fn submit<M: From<Asked> + Send + 'static>(&mut self, post: &Post<M>) {
        let Some(form) = self.form.as_mut().filter(|form| !form.is_joining) else {
            return;
        };
        let Some(joining) = form.joining() else {
            return;
        };

        form.is_joining = true;
        form.failed = None;

        let (post, attempt) = (post.clone(), self.attempt);

        joining.join(move |done| {
            let ending = match done {
                Ok(()) => Ending::Joined,
                Err(why) => Ending::Failed(why.to_string()),
            };

            post.send(M::from(Asked::FormEnded(attempt, ending)));
        });
    }

    fn form_ended(&mut self, attempt: u64, ending: Ending) {
        let form = self.form.as_mut().filter(|_| self.attempt == attempt);

        match (form, ending) {
            (Some(_), Ending::Joined) => self.ask_for(None),
            (None, Ending::Joined) => {}

            (
                form,
                Ending::TurnedAway { why, .. }
                | Ending::Failed(why)
                | Ending::TunnelFailed { why, .. },
            ) => match form {
                Some(form) => {
                    form.is_joining = false;
                    form.forget_the_secrets();
                    form.failed = Some(why);
                }

                None => self.failed = Some(why),
            },
        }
    }

    fn join<M: From<Asked> + Send + 'static>(
        &mut self,
        nearby: Nearby,
        password: Option<Secret>,
        post: &Post<M>,
    ) {
        let post = post.clone();

        self.ask_for(None);
        self.joining = Some(nearby.clone());
        nearby.clone().join(password, move |done| {
            let ending = match done {
                Ok(()) => Ending::Joined,
                Err(why) => ending_of(&why, nearby),
            };

            post.send(M::from(Asked::Ended(ending)));
        });
    }

    pub fn page<M: Clone + From<Asked> + 'static>(
        &self,
        network: Option<&Network>,
        back: M,
        settings: M,
    ) -> Element<M> {
        const TALLEST_LIST: f32 = 376.0;
        const BELOW_WHAT_IS_IN_USE: f32 = 4.0;

        let around = self.around.as_ref().filter(|around| around.has_an_antenna);
        let wifi = network.and_then(|network| network.radios.wifi);
        let is_on = around
            .map(|around| around.is_on)
            .or(wifi)
            .map(|is_on| self.wifi.is_on(is_on));

        let title = Title {
            name: "Wi-Fi".to_owned(),
            back: Some(back),
            turned: is_on.map(|is_on| (is_on, M::from(Asked::Turn(!is_on)))),
            working: self.wifi.word().map(str::to_owned),
        };
        let mut parts = Vec::new();

        if network.is_none() {
            parts.push(said(words::networkmanager_off(), Tone::Faint));
            return framed(title, parts, words::network_settings(), settings);
        }

        if let Some(why) = self.wifi.failed() {
            parts.push(said(why, Tone::Danger));
        }

        if let Some(why) = self.failed() {
            parts.push(said(why, Tone::Danger));
        }

        let is_listing = is_on != Some(false) && around.is_some() && !self.wifi.is_working();

        match (is_on, around) {
            (Some(false), _) => {
                parts.push(blank(Icon::Cut, words::wifi_off(), words::wifi_off_hint()))
            }

            _ if let Some(form) = &self.form => parts.push(card_of(form)),

            (_, Some(around)) if !around.networks.is_empty() => {
                let add = is_listing.then(|| {
                    let row = Row {
                        means: Some(M::from(Asked::JoinHidden)),
                        ..Row::of(Icon::Plus, words::join_hidden())
                    };

                    Quick::Row(row).into()
                });
                let rows = around
                    .networks
                    .iter()
                    .flat_map(|nearby| {
                        let after = nearby.is_joined.then(|| Element::gap(BELOW_WHAT_IS_IN_USE));

                        std::iter::once(self.row_of(nearby, network)).chain(after)
                    })
                    .chain(add)
                    .collect();

                parts.push(scrolled(TALLEST_LIST, "networks", rows));
            }

            _ => {
                parts.push(said(words::looking_for_networks(), Tone::Faint));

                if is_listing {
                    let row = Row {
                        means: Some(M::from(Asked::JoinHidden)),
                        ..Row::of(Icon::Plus, words::join_hidden())
                    };

                    parts.push(Quick::Row(row).into());
                }
            }
        }

        framed(title, parts, words::network_settings(), settings)
    }

    pub fn tunnel_of_the_tile(&self) -> Option<&Tunnel> {
        let tunnels = &self.around.as_ref()?.tunnels;
        let is_working = |tunnel: &&Tunnel| self.tunnel(&tunnel.name).is_working();
        let used_last = || {
            tunnels
                .iter()
                .filter(|tunnel| tunnel.last_used > 0 || tunnels.len() == 1)
                .max_by_key(|tunnel| tunnel.last_used)
        };

        tunnels
            .iter()
            .find(is_working)
            .or_else(|| tunnels.iter().find(|tunnel| tunnel.is_on()))
            .or_else(used_last)
    }

    pub fn tunnels_page<M: Clone + From<Asked> + 'static>(
        &self,
        network: Option<&Network>,
        is_of_the_cable_too: bool,
        back: M,
        settings: M,
    ) -> Element<M> {
        let (name, leads_to) = if is_of_the_cable_too {
            (common::network(), words::network_settings())
        } else {
            ("VPN", words::vpn_settings())
        };
        let title = Title {
            name: name.to_owned(),
            back: Some(back),
            turned: None,
            working: None,
        };
        let mut parts = Vec::new();
        let tunnels = self.around.iter().flat_map(|around| &around.tunnels);

        if let Some(why) = &self.tunnel_failed {
            parts.push(said(why, Tone::Danger));
        }

        if let Some(why) = self.failed() {
            parts.push(said(why, Tone::Danger));
        }

        let above_the_rows = parts.len();

        parts.extend(tunnels.map(|tunnel| {
            let awaited = self.tunnel(&tunnel.name);
            let is_on = awaited.is_on(tunnel.is_on());
            let icon = if is_on {
                Icon::Shield
            } else {
                Icon::Unshielded
            };
            let (about, about_tone) = match self.standing(tunnel) {
                Some(standing) if standing.tone == Tone::Accent => (standing.told, Tone::Faint),
                Some(standing) => (standing.told, standing.tone),
                None => ("", Tone::Faint),
            };
            let turned = M::from(Asked::Turned(Box::new(tunnel.clone())));

            Quick::Row(Row {
                about: about.to_owned(),
                about_tone,
                is_chosen: is_on,
                end: awaited.end_of_a_row(tunnel.is_on(), turned),
                ..Row::of(icon, &tunnel.name)
            })
            .into()
        }));

        if let Some(network) = network.filter(|network| network.link == Link::Wired) {
            let (about, about_tone) = if network.reaches_the_internet {
                (words::by_cable(), Tone::Faint)
            } else {
                (words::by_cable_without_internet(), Tone::Warning)
            };

            parts.push(
                Quick::Row(Row {
                    about: about.to_owned(),
                    about_tone,
                    end: RowEnd::Icon(Icon::Check),
                    ..Row::of(Icon::Cable, &network.name)
                })
                .into(),
            );
        }

        parts.extend(self.cabled_rows());

        if parts.len() == above_the_rows {
            parts.push(said(words::not_connected(), Tone::Faint));
        }

        framed(title, parts, leads_to, settings)
    }

    pub fn has_a_cable_waiting(&self) -> bool {
        self.cabled().next().is_some()
    }

    fn cabled(&self) -> impl Iterator<Item = &Nearby> {
        let listed = self.around.iter().flat_map(|around| &around.cabled);
        let asked_but_gone = self.asks.as_ref().filter(|asks| {
            asks.is_by_cable()
                && !self
                    .around
                    .iter()
                    .flat_map(|around| &around.cabled)
                    .any(|nearby| is_the_same(nearby, asks))
        });

        listed.chain(asked_but_gone)
    }

    fn cabled_rows<M: Clone + From<Asked> + 'static>(&self) -> Vec<Element<M>> {
        self.cabled()
            .map(|nearby| {
                if self
                    .asks
                    .as_ref()
                    .is_some_and(|asks| is_the_same(asks, nearby))
                {
                    return self.box_for(nearby);
                }

                let working = self.word_of_work(nearby);
                let end = match working {
                    Some(_) => RowEnd::Working,
                    None => RowEnd::Icon(Icon::Lock),
                };
                let can_be_joined = self.joining.is_none() && working.is_none();

                Quick::Row(Row {
                    about: working.unwrap_or_else(words::by_cable).to_owned(),
                    end,
                    means: can_be_joined.then(|| M::from(Asked::Join(Box::new(nearby.clone())))),
                    menu: menu_of(nearby),
                    ..Row::of(Icon::Cable, &nearby.name)
                })
                .into()
            })
            .collect()
    }

    fn row_of<M: Clone + From<Asked> + 'static>(
        &self,
        nearby: &Nearby,
        network: Option<&Network>,
    ) -> Element<M> {
        if self
            .asks
            .as_ref()
            .is_some_and(|asks| is_the_same(asks, nearby))
        {
            return self.box_for(nearby);
        }

        let working = self.word_of_work(nearby);
        let reaches = network.is_some_and(|network| network.reaches_the_internet);

        let about = match (nearby.is_joined, working) {
            (_, Some(working)) => working,
            (false, _) => "",
            (true, _) if reaches => words::connected(),
            (true, _) => words::connected_without_internet(),
        };
        let end = match nearby.lock {
            _ if working.is_some() => RowEnd::Working,
            _ if nearby.is_joined => RowEnd::Icon(Icon::Check),
            Lock::Open => RowEnd::Nothing,

            Lock::Account if !nearby.is_known() => {
                RowEnd::Told(words::needs_an_account().to_owned())
            }

            Lock::StrongAccount if !nearby.is_known() => {
                RowEnd::Told(words::needs_a_certificate().to_owned())
            }

            Lock::Other if !nearby.is_known() => RowEnd::Told(words::not_supported().to_owned()),
            _ => RowEnd::Icon(Icon::Lock),
        };
        let can_be_joined = !nearby.is_joined
            && self.joining.is_none()
            && working.is_none()
            && (nearby.is_known() || nearby.lock != Lock::Other);

        Quick::Row(Row {
            about: about.to_owned(),
            end,
            is_chosen: nearby.is_joined,
            means: can_be_joined.then(|| M::from(Asked::Join(Box::new(nearby.clone())))),
            menu: menu_of(nearby),
            ..Row::of(icon_of(nearby.strength), &nearby.name)
        })
        .into()
    }

    fn word_of_work(&self, nearby: &Nearby) -> Option<&'static str> {
        let is_joining = self
            .joining
            .as_ref()
            .is_some_and(|joining| is_the_same(joining, nearby));
        let parting = self.parting(&nearby.name).map(Parting::word);

        parting.or_else(|| (is_joining || nearby.is_joining).then(words::connecting))
    }

    fn can_be_right(&self) -> bool {
        match self.account {
            Some(_) => !self.password.is_empty(),
            None => can_be_a_password(self.password.reveal()),
        }
    }

    fn box_for<M: Clone + From<Asked> + 'static>(&self, nearby: &Nearby) -> Element<M> {
        let can_be_right = self.can_be_right();
        let join = M::from(Asked::JoinWithThePassword);

        let button = vde_toolkit::Button {
            text: common::connect().to_owned(),
            icon: None,
            is_main: true,
            means: can_be_right.then(|| join.clone()),
        };
        let name = Row {
            about: self.account.clone().unwrap_or_default(),
            end: RowEnd::Icon(Icon::Lock),
            ..Row::of(sign_of(nearby), &nearby.name)
        };
        let typing = SecretTyping {
            key: "password".to_owned(),
            text: self.password.clone(),
            unless_typed: words::password().to_owned(),
            icon: None,
            takes_the_keys: true,
            is_wide: true,
            is_hidden: !self.shows_the_password,
            typed: Rc::new(|password| M::from(Asked::Typed(password))),
            entered: can_be_right.then_some(join),
        };

        let password: Element<M> = Quick::Password(Password {
            typing,
            is_wrong: self.failed.is_some(),
            is_busy: false,
            show: Some(M::from(Asked::ShowThePassword)),
        })
        .into();
        let buttons = Element::answers(vec![
            Element::button(common::not_now(), M::from(Asked::NotNow)),
            Element::Button(button),
        ]);

        opened(
            name,
            under_the_name(self.failed.as_deref(), vec![password, buttons]),
        )
    }

    pub fn view<M: Clone + From<Asked> + 'static>(&self, network: Option<&Network>) -> Element<M> {
        let Some(network) = network else {
            return not_running();
        };
        let wired = (network.link == Link::Wired).then(|| by_cable(network));
        let waiting = self.cabled_in_a_card(false);

        let has_others = wired.is_some() || !waiting.is_empty();
        let known: Vec<Element<M>> = wired.into_iter().chain(waiting).collect();

        let mut parts = Vec::new();

        if has_others {
            parts.push(in_a_card::card("wired networks", known));
        }

        if let Some(switch) = self.switch() {
            let name = Element::label("Wi-Fi");

            parts.push(Element::row(vec![name, Element::Spread, switch]));
        }

        parts.extend(self.list(false));

        if parts.is_empty() {
            parts.push(Element::toned(words::not_connected(), Tone::Faint));
        }

        Element::column(parts)
    }

    pub fn switch<M: Clone + From<Asked> + 'static>(&self) -> Option<Element<M>> {
        const LINE: f32 = 20.0;

        let around = self
            .around
            .as_ref()
            .filter(|around| around.has_an_antenna)?;
        let control = self
            .wifi
            .switch(around.is_on, |is_on| M::from(Asked::Turn(is_on)));
        let switch = Element::setting("", "", control, None).called("Wi-Fi");
        let switch = Element::as_tall_as(LINE, switch);
        let word = self
            .wifi
            .word()
            .map(|word| in_a_card::small(word, Tone::Faint));

        Some(Element::apart(
            8,
            word.into_iter().chain([switch]).collect(),
        ))
    }

    pub fn list<M: Clone + From<Asked> + 'static>(&self, is_narrow: bool) -> Option<Element<M>> {
        let list = self.what_is_in_range(is_narrow)?;
        let failed = self.wifi.failed().into_iter().chain(self.failed());

        let parts = failed
            .flat_map(|why| {
                let why = Element::around(2.0, 0.0, small(why, Tone::Danger));

                [why, Element::gap(6.0)]
            })
            .chain([list])
            .collect();

        Some(Element::stacked(parts))
    }

    fn what_is_in_range<M: Clone + From<Asked> + 'static>(
        &self,
        is_narrow: bool,
    ) -> Option<Element<M>> {
        const TALL: f32 = 150.0;

        let around = self
            .around
            .as_ref()
            .filter(|around| around.has_an_antenna)?;
        let card = (Ground::Card, TALL);

        if !self.wifi.is_on(around.is_on) {
            let sign = in_a_card::sign_of(30.0, Icon::Cut, Tone::Faint);
            let told = (words::wifi_off(), words::wifi_off_hint());

            return Some(in_a_card::hollow("wifi is off", card, sign, told));
        }

        let is_waiting = self.wifi.is_working() || around.networks.is_empty();

        if is_waiting && !self.asks_something() {
            let told = (
                words::looking_for_networks(),
                words::saved_connect_by_themselves(),
            );

            return Some(in_a_card::hollow(
                "looking for networks",
                card,
                in_a_card::working(26.0),
                told,
            ));
        }

        Some(in_a_card::card(
            "networks in range",
            self.rows_in_range(is_narrow, around),
        ))
    }

    fn rows_in_range<M: Clone + From<Asked> + 'static>(
        &self,
        is_narrow: bool,
        around: &Around,
    ) -> Vec<Element<M>> {
        let seen = self.form.as_ref().and_then(|form| form.seen.as_deref());
        let asked = self
            .asks
            .as_ref()
            .or(seen)
            .filter(|asked| !asked.is_by_cable());
        let is_listed = |asked: &&Nearby| around.networks.iter().any(|one| is_the_same(one, asked));
        let gone = asked.filter(|asked| !is_listed(asked));

        let in_range = around
            .networks
            .iter()
            .filter(|nearby| {
                !nearby.is_joined || asked.is_some_and(|asked| is_the_same(asked, nearby))
            })
            .chain(gone)
            .map(|nearby| {
                let is_asked = asked.is_some_and(|asked| is_the_same(asked, nearby));

                match (&self.form, is_asked) {
                    (Some(form), true) => self.opened_form(is_narrow, form),
                    (None, true) => self.opened_password(is_narrow, nearby),
                    (_, false) => self.row_in_range(nearby),
                }
            });

        let hidden = match &self.form {
            Some(form) if form.seen.is_none() => self.opened_form(is_narrow, form),

            _ => CardRow {
                named: Some(words::join_hidden().to_owned()),
                means: Some(M::from(Asked::JoinHidden)),
                ..CardRow::of(
                    "hidden network",
                    vec![
                        in_a_card::sign(Icon::Plus, Tone::Faint),
                        in_a_card::words(words::join_hidden(), ""),
                    ],
                )
            }
            .view(),
        };

        in_range.chain([hidden]).collect()
    }

    fn row_in_range<M: Clone + From<Asked> + 'static>(&self, nearby: &Nearby) -> Element<M> {
        let working = self.word_of_work(nearby);
        let about = match nearby.lock {
            _ if let Some(working) = working => working,
            _ if nearby.is_known() => words::saved(),
            Lock::Open => words::open_network(),
            Lock::Account => words::needs_an_account(),
            Lock::StrongAccount => words::needs_a_certificate(),
            Lock::Other => words::not_supported(),
            Lock::Password | Lock::NewerPassword => "",
        };
        let can_be_joined = self.joining.is_none()
            && working.is_none()
            && (nearby.is_known() || nearby.lock != Lock::Other);
        let sign = match nearby.lock {
            _ if working.is_some() => Some(in_a_card::working(13.0)),
            Lock::Open => None,
            _ => Some(in_a_card::small_sign(Icon::Lock, Tone::Faint)),
        };
        let told = (!about.is_empty()).then(|| in_a_card::small(about, Tone::Faint));

        let parts = [
            in_a_card::sign(icon_of(nearby.strength), Tone::Faint),
            in_a_card::words(&nearby.name, ""),
        ]
        .into_iter()
        .chain(told)
        .chain(sign)
        .collect();
        let named = [nearby.name.as_str(), about].join(" ").trim().to_owned();

        CardRow {
            named: Some(named),
            means: can_be_joined.then(|| M::from(Asked::Join(Box::new(nearby.clone())))),
            menu: menu_of(nearby),
            ..CardRow::of(format!("network {}", nearby.name), parts)
        }
        .view()
    }

    pub fn cabled_in_a_card<M: Clone + From<Asked> + 'static>(
        &self,
        is_narrow: bool,
    ) -> Vec<Element<M>> {
        self.cabled()
            .map(|nearby| {
                let is_it =
                    |one: &Option<Nearby>| one.as_ref().is_some_and(|one| is_the_same(one, nearby));

                if is_it(&self.asks) {
                    return self.opened_password(is_narrow, nearby);
                }

                let working = self.word_of_work(nearby);
                let (told, sign) = match working {
                    Some(working) => (working, in_a_card::working(13.0)),

                    None => (
                        words::needs_an_account(),
                        in_a_card::small_sign(Icon::Lock, Tone::Faint),
                    ),
                };
                let can_be_joined = self.joining.is_none() && working.is_none();

                CardRow {
                    least: CardRow::<M>::TWO_LINES,
                    named: Some(nearby.name.clone()),
                    means: can_be_joined.then(|| M::from(Asked::Join(Box::new(nearby.clone())))),
                    menu: menu_of(nearby),
                    ..CardRow::of(
                        format!("cable {}", nearby.name),
                        vec![
                            in_a_card::sign(Icon::Cable, Tone::Faint),
                            in_a_card::words(&nearby.name, words::by_cable()),
                            in_a_card::small(told, Tone::Faint),
                            sign,
                        ],
                    )
                }
                .view()
            })
            .collect()
    }

    fn opened_password<M: Clone + From<Asked> + 'static>(
        &self,
        is_narrow: bool,
        nearby: &Nearby,
    ) -> Element<M> {
        const FIELD: f32 = 32.0;
        const HEAD: f32 = 44.0;
        const BETWEEN: f32 = 8.0;

        let can_be_right = self.can_be_right();
        let join = M::from(Asked::JoinWithThePassword);
        let account = self.account.clone().unwrap_or_default();

        let head = CardRow {
            least: HEAD,
            ..CardRow::of(
                "head of the asked network",
                vec![
                    in_a_card::sign(sign_of(nearby), Tone::Faint),
                    in_a_card::words(&nearby.name, account),
                    in_a_card::small_sign(Icon::Lock, Tone::Faint),
                ],
            )
        };
        let typing = SecretTyping {
            key: "password".to_owned(),
            text: self.password.clone(),
            unless_typed: words::password().to_owned(),
            icon: None,
            takes_the_keys: true,
            is_wide: true,
            is_hidden: !self.shows_the_password,
            typed: Rc::new(|password| M::from(Asked::Typed(password))),
            entered: can_be_right.then(|| join.clone()),
        };
        let password = Element::from(Quick::Password(Password {
            typing,
            is_wrong: self.failed.is_some(),
            is_busy: false,
            show: Some(M::from(Asked::ShowThePassword)),
        }));

        let told = match (&self.failed, &self.account) {
            (Some(_), None) => Some(small(words::wrong_password(), Tone::Danger)),
            (Some(why), Some(_)) => Some(small(why, Tone::Danger)),
            (None, Some(_)) => None,
            (None, None) => Some(small(words::password_hint(), Tone::Faint)),
        };
        let automatic = ticked(nearby.joins_by_itself);
        let tick = Element::tick(
            words::connect_by_itself(),
            automatic,
            M::from(Asked::JoinByItself(!nearby.joins_by_itself)),
        );
        let connect = Element::Button(vde_toolkit::Button {
            text: common::connect().to_owned(),
            icon: None,
            is_main: true,
            means: can_be_right.then_some(join),
        });

        let tick = at_the_edge_of_its_box(tick);
        let answers = vec![
            Element::Spread,
            Element::button(common::cancel(), M::from(Asked::NotNow)),
            connect,
        ];

        let (tick, answers) = if is_narrow {
            (Some(tick), answers)
        } else {
            (None, [tick].into_iter().chain(answers).collect())
        };

        let mut parts = vec![Element::as_tall_as(FIELD, password)];

        for part in told
            .into_iter()
            .chain(tick)
            .chain([Element::apart(8, answers)])
        {
            parts.extend([Element::gap(BETWEEN), part]);
        }

        in_a_card::opened("asked network", vec![head.view(), hung(parts)])
    }

    fn opened_form<M: Clone + From<Asked> + 'static>(
        &self,
        is_narrow: bool,
        form: &Form,
    ) -> Element<M> {
        const HEAD: f32 = 40.0;

        let seen = form.seen.as_ref();
        let sign = seen.map_or(Icon::Plus, |seen| icon_of(seen.strength));
        let lock = seen.map(|_| in_a_card::small_sign(Icon::Lock, Tone::Faint));

        let head = [
            in_a_card::sign(sign, Tone::Faint),
            in_a_card::words(title_of(form), ""),
        ]
        .into_iter()
        .chain(lock)
        .collect();
        let head = CardRow {
            least: HEAD,
            ..CardRow::of("head of the form", head)
        };

        in_a_card::opened(
            "form of a network",
            vec![head.view(), hung(form.lines(is_narrow))],
        )
    }
}

fn not_running<M>() -> Element<M> {
    in_a_card::hollow(
        "no network service",
        (Ground::Clear, 240.0),
        in_a_card::sign_of(32.0, Icon::Network, Tone::Faint),
        (
            words::networkmanager_off(),
            words::networkmanager_off_about(),
        ),
    )
}

const fn ticked(is_on: bool) -> Ticked {
    if is_on { Ticked::Yes } else { Ticked::No }
}

fn at_the_edge_of_its_box<M>(tick: Element<M>) -> Element<M> {
    const ROUND_THE_BOX: f32 = -4.0;

    Element::with_room(
        Room {
            before: ROUND_THE_BOX,
            ..Room::default()
        },
        tick,
    )
}

fn hung<M>(parts: Vec<Element<M>>) -> Element<M> {
    let room = Room {
        before: 42.0,
        after: 12.0,
        above: 0.0,
        below: 12.0,
    };

    Element::with_room(room, Element::stacked(parts))
}

fn ending_of(why: &NotJoined, nearby: Nearby) -> Ending {
    let account = match why {
        NotJoined::TurnedAway { .. } => None,
        NotJoined::AccountTurnedAway { identity, .. } => Some(identity.clone()),
        _ => return Ending::Failed(why.to_string()),
    };

    Ending::TurnedAway {
        nearby: Box::new(nearby),
        account,
        why: why.to_string(),
    }
}

fn title_of(form: &Form) -> String {
    match &form.seen {
        Some(seen) => seen.name.clone(),
        None => words::hidden_network().to_owned(),
    }
}

fn card_of<M: Clone + From<Asked> + 'static>(form: &Form) -> Element<M> {
    let name = Row {
        end: RowEnd::Icon(Icon::Lock),
        ..Row::of(
            form.seen
                .as_ref()
                .map_or(Icon::Strong, |seen| icon_of(seen.strength)),
            title_of(form),
        )
    };

    opened(name, under_the_name(None, vec![form.view()]))
}

fn is_the_same(one: &Nearby, other: &Nearby) -> bool {
    one.name == other.name && one.is_by_cable() == other.is_by_cable()
}

fn sign_of(nearby: &Nearby) -> Icon {
    if nearby.is_by_cable() {
        Icon::Cable
    } else {
        icon_of(nearby.strength)
    }
}

pub const fn icon_of(strength: u8) -> Icon {
    match strength {
        0..=33 => Icon::Faint,
        34..=66 => Icon::Fair,
        _ => Icon::Strong,
    }
}

fn by_cable<M>(network: &Network) -> Element<M> {
    let about = if network.reaches_the_internet {
        words::connected()
    } else {
        words::connected_without_internet()
    };

    CardRow {
        least: CardRow::<M>::TWO_LINES,
        ..CardRow::of(
            "cable in use",
            vec![
                in_a_card::sign(Icon::Cable, Tone::Accent),
                in_a_card::words(&network.name, about),
                in_a_card::small_sign(Icon::Check, Tone::Accent),
            ],
        )
    }
    .view()
}

fn menu_of<M: Clone + From<Asked> + 'static>(nearby: &Nearby) -> Option<Menus<M>> {
    let nearby = nearby.clone();

    nearby.is_known().then(|| {
        let menu: Menus<M> = Rc::new(move || {
            let entry = |icon, text: &str, asked| Entry {
                means: M::from(asked),
                icon,
                text: text.to_owned(),
                about: String::new(),
                chords: Vec::new(),
                marked: None,
            };
            let leave = nearby.is_joined.then(|| {
                entry(
                    Icon::Close,
                    common::disconnect(),
                    Asked::Leave(Box::new(nearby.clone())),
                )
            });
            let forget = entry(
                Icon::Trash,
                common::forget(),
                Asked::Forget(Box::new(nearby.clone())),
            );

            vec![leave.into_iter().chain([forget]).collect()]
        });

        menu
    })
}

#[cfg(test)]
mod tests {
    use vde_core::Secret;
    use vde_status::{Around, Lock, Nearby, Tunnel};
    use vde_toolkit::{Desk, Element, Quick};

    use super::{Air, Asked, Ending, Parting};
    use crate::joining::{Field, Kind, Told};

    fn told(element: &Element<Asked>, into: &mut Vec<String>) {
        match element {
            Element::Quick(quick) => match &**quick {
                Quick::Opened(inner) => told(inner, into),
                Quick::Password(password) if password.is_wrong => into.push("wrong".to_owned()),
                Quick::Password(_) => into.push("password".to_owned()),
                _ => {}
            },

            Element::Prose(prose) => into.push(prose.text.clone()),

            Element::Several(_, parts) => {
                for part in parts {
                    told(part, into);
                }
            }

            Element::Around(_, inner) => told(inner, into),
            _ => {}
        }
    }

    fn has_a_row(element: &Element<Asked>, name: &str) -> bool {
        match element {
            Element::Quick(quick) => matches!(&**quick, Quick::Row(row) if row.name == name),
            Element::Several(_, parts) => parts.iter().any(|part| has_a_row(part, name)),
            Element::Around(_, inner) => has_a_row(inner, name),
            _ => false,
        }
    }

    fn turned_away(nearby: &Nearby, account: Option<&str>) -> Asked {
        Asked::Ended(Ending::TurnedAway {
            nearby: Box::new(nearby.clone()),
            account: account.map(str::to_owned),
            why: "That password was not taken".to_owned(),
        })
    }

    #[test]
    fn a_wrong_password_is_said_where_it_is_typed_and_asked_for_again() {
        let post = Desk::<Asked>::default().post();
        let cabin = Nearby::unknown("Cabin", 80, Lock::Password);
        let mut air = Air::default();

        air.take(Asked::Join(Box::new(cabin.clone())), &post);

        assert!(air.asks_something());

        air.take(Asked::NotNow, &post);
        air.take(turned_away(&cabin, None), &post);

        let mut shown = Vec::new();

        told(&air.box_for(&cabin), &mut shown);

        assert!(air.asks_something());
        assert_eq!(shown, ["That password was not taken", "wrong"]);
    }

    #[test]
    fn what_was_typed_stays_while_it_is_wrong_and_goes_once_the_network_is_left() {
        let post = Desk::<Asked>::default().post();
        let cabin = Nearby::unknown("Cabin", 80, Lock::Password);
        let mut air = Air::default();

        air.take(turned_away(&cabin, None), &post);
        air.take(Asked::Typed(Secret::of("not this one")), &post);
        air.take(Asked::JoinWithThePassword, &post);

        assert!(air.password.is_empty() && !air.asks_something());

        air.take(turned_away(&cabin, None), &post);

        assert_eq!(air.password.reveal(), "not this one");
        assert!(air.tried.is_empty());

        air.take(Asked::NotNow, &post);

        assert!(air.password.is_empty() && air.tried.is_empty());

        air.take(turned_away(&cabin, None), &post);

        assert!(air.password.is_empty());
    }

    #[test]
    fn an_account_that_is_turned_away_is_asked_for_its_new_password_where_it_stands() {
        let post = Desk::<Asked>::default().post();
        let work = Nearby::unknown("eduroam", 70, Lock::Account);
        let mut air = Air::default();

        air.take(turned_away(&work, Some("person@example.edu")), &post);

        assert!(air.asks_something() && air.form().is_none());
        assert_eq!(air.account.as_deref(), Some("person@example.edu"));
        assert!(!air.can_be_right());

        air.take(Asked::Typed(Secret::of("short")), &post);

        assert!(air.can_be_right());

        air.take(Asked::NotNow, &post);

        assert!(!air.asks_something() && air.account.is_none());
    }

    #[test]
    fn a_wired_account_has_a_row_that_is_pressed_and_asks_there_for_the_new_password() {
        let post = Desk::<Asked>::default().post();
        let desk = Nearby::by_cable("Desk");
        let mut air = Air::default();
        let presses = |air: &Air| {
            air.cabled_rows::<Asked>()
                .iter()
                .filter_map(|row| match row {
                    Element::Quick(quick) => match &**quick {
                        Quick::Row(row) => row.means.clone(),
                        _ => None,
                    },
                    _ => None,
                })
                .collect::<Vec<_>>()
        };

        air.take(
            Asked::Heard(Some(Around {
                cabled: vec![desk.clone()],
                ..Around::default()
            })),
            &post,
        );

        assert!(matches!(&presses(&air)[..], [Asked::Join(nearby)] if **nearby == desk));
        assert!(air.has_a_cable_waiting());

        let network = vde_status::Network::default();
        let of_the_air = air.page(Some(&network), Asked::NotNow, Asked::NotNow);
        let of_the_network = air.tunnels_page(Some(&network), true, Asked::NotNow, Asked::NotNow);

        assert!(!has_a_row(&of_the_air, "Desk"));
        assert!(has_a_row(&of_the_network, "Desk"));

        air.take(turned_away(&desk, Some("person")), &post);

        let mut shown = Vec::new();

        for row in air.cabled_rows() {
            told(&row, &mut shown);
        }

        assert_eq!(shown, ["That password was not taken", "wrong"]);

        air.take(Asked::Heard(Some(Around::default())), &post);

        assert_eq!(air.cabled_rows::<Asked>().len(), 1);

        air.take(Asked::NotNow, &post);

        assert!(air.cabled_rows::<Asked>().is_empty());
    }

    #[test]
    fn a_network_that_asks_for_nothing_is_not_asked_about_again() {
        let post = Desk::<Asked>::default().post();
        let mut air = Air::default();

        air.take(
            turned_away(&Nearby::unknown("Cafe", 70, Lock::Open), None),
            &post,
        );

        assert!(!air.asks_something());
        assert!(air.failed.is_some());
    }

    #[test]
    fn debug_of_wireless_state_and_message_says_nothing_of_the_password() {
        let message = Asked::Typed(Secret::of("hunter2"));
        let mut air = Air::default();

        air.take(message.clone(), &Desk::<Asked>::default().post());

        for shown in [format!("{message:?}"), format!("{air:?}")] {
            assert!(!shown.contains("hunter2"));
            assert!(!shown.contains('7'));
        }
    }

    #[test]
    fn what_went_wrong_is_said_until_something_else_is_tried() {
        let post = Desk::<Asked>::default().post();
        let mut air = Air::default();

        air.take(Asked::Ended(Ending::Failed("It broke".to_owned())), &post);

        assert_eq!(air.failed.as_deref(), Some("It broke"));

        air.take(Asked::NotNow, &post);

        assert_eq!(air.failed, None);
    }

    #[test]
    fn a_network_that_needs_an_account_is_asked_about_and_a_hidden_one_too() {
        let post = Desk::<Asked>::default().post();
        let mut air = Air::default();

        air.take(
            Asked::Join(Box::new(Nearby::unknown("eduroam", 70, Lock::Account))),
            &post,
        );

        assert_eq!(air.form().map(|form| form.name()), Some("eduroam"));

        air.take(Asked::NotNow, &post);

        assert!(!air.asks_something());

        air.take(Asked::JoinHidden, &post);

        assert_eq!(air.form().map(|form| form.kind), Some(Kind::Password));

        air.end();

        assert!(!air.asks_something());
    }

    #[test]
    fn a_form_that_failed_keeps_what_was_typed_but_for_the_password() {
        let post = Desk::<Asked>::default().post();
        let mut air = Air::default();
        let typed = |field, text: &str| Asked::Told(Told::Typed(field, text.to_owned()));

        air.take(Asked::JoinHidden, &post);
        air.take(typed(Field::Name, "Cellar"), &post);
        air.take(Asked::Told(Told::Password(Secret::of("hunter2!"))), &post);
        air.form.as_mut().unwrap().is_joining = true;

        let attempt = air.attempt;

        air.take(
            Asked::FormEnded(attempt, Ending::Failed("No".to_owned())),
            &post,
        );

        let form = air.form().unwrap();

        assert_eq!(form.name(), "Cellar");
        assert_eq!(form.failed.as_deref(), Some("No"));
        assert!(!form.is_joining && form.joining().is_none());

        air.take(Asked::FormEnded(attempt, Ending::Joined), &post);

        assert!(air.form().is_none());
    }

    #[test]
    fn what_an_old_form_ends_with_does_not_close_the_one_that_is_open() {
        let post = Desk::<Asked>::default().post();
        let mut air = Air::default();

        air.take(Asked::JoinHidden, &post);

        let old = air.attempt;

        air.take(Asked::NotNow, &post);
        air.take(Asked::JoinHidden, &post);
        air.take(Asked::FormEnded(old, Ending::Joined), &post);

        assert!(air.form().is_some());

        air.take(
            Asked::FormEnded(old, Ending::Failed("No".to_owned())),
            &post,
        );

        assert_eq!(air.failed.as_deref(), Some("No"));
        assert_eq!(air.form().unwrap().failed, None);
    }

    #[test]
    fn wifi_stands_where_it_is_wished_until_it_comes_and_says_why_it_did_not() {
        let post = Desk::<Asked>::default().post();
        let around = |is_on| {
            Asked::Heard(Some(Around {
                has_an_antenna: true,
                is_on,
                ..Around::default()
            }))
        };
        let mut air = Air::default();

        air.take(around(false), &post);

        let attempt = air.wifi.begin(true, false);

        air.take(around(false), &post);

        assert!(air.wifi().is_working() && air.wifi().is_on(false));

        air.take(around(true), &post);

        assert!(!air.wifi().is_working());

        air.take(Asked::NotTurned(attempt, "Too late".to_owned()), &post);

        assert_eq!(air.wifi().failed(), None);

        let attempt = air.wifi.begin(false, true);

        air.take(Asked::NotTurned(attempt, "Not allowed".to_owned()), &post);

        assert!(air.wifi().is_on(true));
        assert_eq!(air.wifi().failed(), Some("Not allowed"));
    }

    #[test]
    fn a_tunnel_goes_back_once_it_failed() {
        let post = Desk::<Asked>::default().post();
        let mut air = Air::default();

        let attempt = air
            .tunnels
            .entry("Work".to_owned())
            .or_default()
            .begin(true, false);

        assert!(air.tunnel("Work").is_on(false));

        air.take(
            Asked::Ended(Ending::TunnelFailed {
                name: "Work".to_owned(),
                attempt,
                why: "No".to_owned(),
            }),
            &post,
        );

        assert!(!air.tunnel("Work").is_working());
        assert_eq!(air.tunnel_failed(), Some("No"));
    }

    #[test]
    fn a_tunnel_that_did_not_come_up_is_said_with_the_tunnels_and_not_with_wifi() {
        let post = Desk::<Asked>::default().post();
        let mut air = Air::default();

        let attempt = air
            .tunnels
            .entry("Work".to_owned())
            .or_default()
            .begin(true, false);

        air.take(
            Asked::Ended(Ending::TunnelFailed {
                name: "Work".to_owned(),
                attempt,
                why: "No".to_owned(),
            }),
            &post,
        );

        assert_eq!(air.tunnel_failed(), Some("No"));
        assert_eq!(air.failed, None);
    }

    fn hears_of(tunnel: Tunnel) -> Asked {
        Asked::Heard(Some(Around {
            tunnels: vec![tunnel],
            ..Around::default()
        }))
    }

    #[test]
    fn a_tunnel_that_comes_up_works_until_it_is_up_whoever_turned_it_on() {
        let post = Desk::<Asked>::default().post();
        let opening = || {
            let mut tunnel = Tunnel::unknown("Work");

            tunnel.is_opening = true;
            tunnel
        };
        let mut open = Tunnel::unknown("Work");
        let mut air = Air::default();

        open.is_open = true;
        air.take(hears_of(opening()), &post);

        assert!(air.tunnel("Work").is_working() && air.tunnel("Work").is_on(false));

        air.tunnels
            .entry("Work".to_owned())
            .or_default()
            .begin(true, false);
        air.take(hears_of(opening()), &post);

        assert!(air.tunnel("Work").is_working());

        air.take(hears_of(open), &post);

        assert!(!air.tunnel("Work").is_working());
    }

    #[test]
    fn a_tunnel_that_waits_for_the_person_is_not_said_to_be_silent() {
        let post = Desk::<Asked>::default().post();
        let mut waiting = Tunnel::unknown("Work");
        let mut air = Air::default();

        let attempt = air
            .tunnels
            .entry("Work".to_owned())
            .or_default()
            .begin(true, false);

        waiting.is_opening = true;
        waiting.waits_for_the_person = true;
        air.take(hears_of(waiting.clone()), &post);
        air.take(Asked::TunnelNotTurned("Work".to_owned(), attempt), &post);

        assert!(air.tunnel("Work").is_working() && air.tunnel_failed().is_none());

        waiting.waits_for_the_person = false;
        air.take(hears_of(waiting), &post);
        air.take(Asked::TunnelNotTurned("Work".to_owned(), attempt), &post);

        assert!(air.tunnel_failed().is_some());
    }

    #[test]
    fn what_an_attempt_that_was_called_off_ends_with_is_not_said() {
        let post = Desk::<Asked>::default().post();
        let mut air = Air::default();

        let awaited = air.tunnels.entry("Work".to_owned()).or_default();
        let first = awaited.begin(true, false);

        awaited.begin(false, true);
        air.take(
            Asked::Ended(Ending::TunnelFailed {
                name: "Work".to_owned(),
                attempt: first,
                why: "No".to_owned(),
            }),
            &post,
        );

        assert!(air.tunnel("Work").is_working());
        assert_eq!(air.tunnel_failed(), None);
    }

    #[test]
    fn a_network_that_is_left_or_forgotten_says_so_until_it_is_and_says_why_it_was_not() {
        let post = Desk::<Asked>::default().post();
        let home = |is_joined| {
            let mut home = Nearby::known("Home", 80, Lock::Password);

            home.is_joined = is_joined;
            home
        };
        let hears = |nearby: Nearby| {
            Asked::Heard(Some(Around {
                networks: vec![nearby],
                ..Around::default()
            }))
        };

        for (parting, word, before, after) in [
            (Parting::Leaves, "Disconnecting…", home(true), home(false)),
            (
                Parting::Forgets,
                "Forgetting…",
                home(false),
                Nearby::unknown("Home", 80, Lock::Password),
            ),
        ] {
            let mut air = Air::default();

            air.take(hears(before.clone()), &post);

            assert!(air.parts(parting, "Home", &post).is_some());
            assert!(air.parts(parting, "Home", &post).is_none());
            assert_eq!(air.word_of_work(&before), Some(word));

            air.take(hears(before.clone()), &post);

            assert_eq!(air.parting("Home"), Some(parting));

            air.take(hears(after), &post);

            assert_eq!(air.parting("Home"), None);

            let _ = air.parts(parting, "Home", &post);
            let attempt = air.attempts;
            let refused =
                |attempt| Asked::Parted("Home".to_owned(), attempt, Err("Not allowed".to_owned()));

            air.take(refused(attempt - 1), &post);

            assert_eq!(air.failed, None);

            air.take(refused(attempt), &post);

            assert_eq!(air.parting("Home"), None);
            assert_eq!(air.failed.as_deref(), Some("Not allowed"));
        }
    }

    #[test]
    fn a_network_this_computer_joins_by_itself_says_that_it_connects() {
        let mut home = Nearby::known("Home", 80, Lock::Password);

        home.is_joining = true;

        assert_eq!(Air::default().word_of_work(&home), Some("Connecting…"));
    }

    #[test]
    fn a_wireless_password_is_cleared_on_submit_success_failure_cancel_and_close() {
        let post = Desk::<Asked>::default().post();
        let mut air = Air::default();

        air.take(Asked::Typed(Secret::of("cancelled")), &post);
        air.take(Asked::NotNow, &post);

        assert!(air.password.is_empty());

        air.take(Asked::Typed(Secret::of("closed-leaf")), &post);
        air.end();

        assert!(air.password.is_empty());

        air.take(Asked::Typed(Secret::of("submitted")), &post);
        air.take(Asked::JoinWithThePassword, &post);
        air.take(Asked::Ended(Ending::Joined), &post);

        assert!(air.password.is_empty());

        air.take(Asked::Typed(Secret::of("failed")), &post);
        air.take(Asked::Ended(Ending::Failed("No".to_owned())), &post);

        assert!(air.password.is_empty());
    }
}
