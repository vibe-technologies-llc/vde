use std::{
    os::fd::{AsFd, BorrowedFd},
    sync::Arc,
    thread::{self, JoinHandle},
    time::Duration,
};

use rustix::event::PollFlags;
use vde_core::Secret;
use vde_fido::{
    Challenge, Error, Info, Key, PinIs, Proof, Purpose, SecurityKey, Signed, Status, Unproven,
};

use crate::security_keys::{
    Proves, called_off_by,
    mail::Mail,
    plugged::{Changes, Keyholes, Port},
};

const TO_ANSWER: Duration = Duration::from_secs(2);
const TO_BE_TOUCHED: Duration = Duration::from_secs(35);
const MOST_UNANSWERED: u32 = 8;
const MOST_WRONG_FINGERS: u32 = 3;
const MOST_FAULTS: u32 = 3;

pub type ToBeSigned = [u8; 32];

type Draws = Box<dyn Fn() -> Option<ToBeSigned> + Send>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KeyStands {
    #[default]
    Silent,
    Awaits(Proves),
    WantsPin,
    AwaitsOrWantsPin(Proves),
    TriesPin,
    WrongPin {
        left: u8,
    },
    WrongFinger,
    BlockedUntilReplugged,
    Blocked,
    MayBeACopy,
    NotBelieved,
    Matched,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyWink {
    Stands(KeyStands),
    Opens {
        credential: Vec<u8>,
        count: u32,
        signed: Signed,
    },
}

#[derive(Debug)]
pub struct KeysWatching(Arc<Mail<Order>>);

#[derive(Debug)]
enum Order {
    Rests(bool),
    Sleeps(bool),
    Pin(Secret),
    Again,
    Stop,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Asks {
    Touch,
    Finger,
    Pin,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PinState {
    Ready,
    Wrong { left: u8 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ended {
    MayBeACopy,
    BlockedUntilReplugged,
    Blocked,
    NotBelieved,
    GivenUp,
}

enum AskedProof {
    Touch,
    Finger,
    Pin(Secret),
}

enum Probed {
    Found(Key, SecurityKey, Asks),
    NotKept,
    CalledOff,
    Failed,
}

struct Worker {
    stop: Arc<Mail<()>>,
    handle: JoinHandle<()>,
}

enum SlotState {
    Asking {
        kept: SecurityKey,
        proves: Proves,
        was_wrong_finger: bool,
        worker: Worker,
    },
    WantsPin {
        key: Key,
        kept: SecurityKey,
        pin_state: PinState,
        pin_turn: u64,
    },
    CheckingPin {
        kept: SecurityKey,
        pin_turn: u64,
        worker: Worker,
    },
    Retry,
    NotKept,
    Ended(Ended),
}

struct Slot {
    id: u64,
    port: Port,
    state: SlotState,
    unanswered: u32,
    wrong_fingers: u32,
    faults: u32,
}

enum Report {
    Opened {
        id: u64,
        credential: Vec<u8>,
        count: u32,
        signed: Signed,
    },
    CalledOff {
        id: u64,
    },
    Unanswered {
        id: u64,
    },
    PinTimedOut {
        id: u64,
        key: Key,
    },
    PinTimedOutReopen {
        id: u64,
    },
    PinWrong {
        id: u64,
        key: Key,
        left: u8,
    },
    PinRetry {
        id: u64,
        key: Key,
    },
    WrongFinger {
        id: u64,
        key: Key,
    },
    FallBackToPin {
        id: u64,
        key: Key,
    },
    Fault {
        id: u64,
    },
    Ended {
        id: u64,
        reason: Ended,
    },
}

struct Watcher<T> {
    keyholes: Keyholes,
    kept: Vec<SecurityKey>,
    draws: Draws,
    told: T,
    mail: Arc<Mail<Order>>,
    news: Arc<Mail<Report>>,
    changes: Option<Box<dyn Changes>>,
    slots: Vec<Slot>,
    next_id: u64,
    next_pin_turn: u64,
    stands: KeyStands,
    is_resting: bool,
    is_asleep: bool,
    is_to_look: bool,
    is_over: bool,
}

impl SlotState {
    fn into_worker(self) -> Option<Worker> {
        match self {
            Self::Asking { worker, .. } | Self::CheckingPin { worker, .. } => Some(worker),
            Self::WantsPin { .. } | Self::Retry | Self::NotKept | Self::Ended(_) => None,
        }
    }
}

impl Report {
    const fn id(&self) -> u64 {
        match self {
            Self::Opened { id, .. }
            | Self::CalledOff { id }
            | Self::Unanswered { id }
            | Self::PinTimedOut { id, .. }
            | Self::PinTimedOutReopen { id }
            | Self::PinWrong { id, .. }
            | Self::PinRetry { id, .. }
            | Self::WrongFinger { id, .. }
            | Self::FallBackToPin { id, .. }
            | Self::Fault { id }
            | Self::Ended { id, .. } => *id,
        }
    }
}

impl Keyholes {
    pub fn watched(
        &self,
        kept: impl FnOnce() -> Vec<SecurityKey> + Send + 'static,
        told: impl Fn(KeyWink) + Send + 'static,
    ) -> Option<KeysWatching> {
        let draws = || {
            Challenge::drawn()
                .inspect_err(|error| eprintln!("vde-status: no key can be asked: {error}"))
                .ok()
                .map(|challenge| challenge.to_be_signed(Purpose::Lock))
        };

        self.watched_for(kept, draws, told)
    }

    pub fn watched_for(
        &self,
        kept: impl FnOnce() -> Vec<SecurityKey> + Send + 'static,
        draws: impl Fn() -> Option<ToBeSigned> + Send + 'static,
        told: impl Fn(KeyWink) + Send + 'static,
    ) -> Option<KeysWatching> {
        let mail = Mail::new()
            .inspect_err(|errno| eprintln!("vde-status: keys are not listened for: {errno}"))
            .ok()?;
        let news = Mail::new()
            .inspect_err(|errno| eprintln!("vde-status: keys are not listened for: {errno}"))
            .ok()?;

        let watcher = Watcher {
            keyholes: self.clone(),
            kept: Vec::new(),
            draws: Box::new(draws),
            told,
            mail: Arc::clone(&mail),
            news,
            changes: None,
            slots: Vec::new(),
            next_id: 0,
            next_pin_turn: 0,
            stands: KeyStands::Silent,
            is_resting: false,
            is_asleep: false,
            is_to_look: true,
            is_over: false,
        };

        thread::spawn(move || {
            let kept = kept();

            if !kept.is_empty() {
                Watcher { kept, ..watcher }.watch();
            }
        });

        Some(KeysWatching(mail))
    }
}

impl KeysWatching {
    pub fn rests(&self, is_resting: bool) {
        self.0.send(Order::Rests(is_resting));
    }

    pub fn sleeps(&self, is_asleep: bool) {
        self.0.send(Order::Sleeps(is_asleep));
    }

    pub fn tries_pin(&self, pin: Secret) {
        self.0.send(Order::Pin(pin));
    }

    pub fn asks_again(&self) {
        self.0.send(Order::Again);
    }
}

impl Drop for KeysWatching {
    fn drop(&mut self) {
        self.0.send(Order::Stop);
    }
}

impl<T: Fn(KeyWink)> Watcher<T> {
    fn watch(mut self) {
        loop {
            if !self.takes_orders() {
                self.stops_all();
                return;
            }

            if self.is_over || self.is_resting || self.is_asleep {
                self.lets_go();
            } else {
                if self.takes_reports() {
                    continue;
                }

                if self.is_to_look {
                    self.look();
                    continue;
                }
            }

            if !self.waits() {
                self.stops_all();
                return;
            }
        }
    }

    fn takes_orders(&mut self) -> bool {
        let mut pin = None;

        while let Some(order) = self.mail.next() {
            match order {
                Order::Stop => return false,

                Order::Rests(is_resting) => {
                    self.is_resting = is_resting;

                    if is_resting {
                        pin = None;
                        self.lets_go();
                    }
                }

                Order::Sleeps(is_asleep) => {
                    self.is_asleep = is_asleep;
                    self.is_resting &= is_asleep;

                    if is_asleep {
                        pin = None;
                        self.lets_go();
                    }
                }

                Order::Pin(secret) => pin = Some(secret),

                Order::Again => {
                    self.is_to_look |= self.is_over;
                    self.is_over = false;
                }
            }
        }

        if let Some(pin) = pin {
            self.tries(pin);
        }

        true
    }

    fn waits(&mut self) -> bool {
        let mut beside: Vec<(BorrowedFd<'_>, PollFlags)> = vec![(self.news.bell(), PollFlags::IN)];

        if let Some(changes) = &self.changes {
            beside.push((changes.as_fd(), PollFlags::IN));
        }

        for slot in &self.slots {
            if let SlotState::WantsPin { key, .. } = &slot.state {
                beside.push((key.as_fd(), PollFlags::empty()));
            }
        }

        if let Err(errno) = self.mail.waits_with(&beside) {
            eprintln!("vde-status: keys are listened for no longer: {errno}");
            return false;
        }

        self.news.is_silenced();

        let changes_heard = self
            .changes
            .as_ref()
            .is_some_and(|changes| changes.has_heard());
        let idle_gone = self.slots.iter().any(|slot| match &slot.state {
            SlotState::WantsPin { key, .. } => key.is_gone(),
            _ => false,
        });

        if changes_heard || idle_gone {
            self.is_to_look = true;
        }

        true
    }

    fn is_called_off(&self) -> bool {
        self.mail.holds(stops_the_watch)
    }

    fn stops_all(&mut self) {
        let mut workers = Vec::new();

        for slot in self.slots.drain(..) {
            if let Some(worker) = slot.state.into_worker() {
                worker.stop.send(());
                workers.push(worker);
            }
        }

        for worker in workers {
            let _ = worker.handle.join();
        }

        self.news.is_silenced();

        while self.news.next().is_some() {}
    }

    fn lets_go(&mut self) {
        self.stops_all();
        self.changes = None;
        self.is_to_look = !self.is_over;

        if !self.is_over {
            self.say(KeyStands::Silent);
        }
    }

    fn look(&mut self) {
        self.is_to_look = false;

        if self.changes.is_none() {
            self.changes = self
                .keyholes
                .changes()
                .inspect_err(|error| {
                    eprintln!("vde-status: a key plugged in later is not seen: {error}");
                })
                .ok();
        }

        let plugged = self.keyholes.plugged();

        self.removes_unplugged(&plugged);

        for port in plugged {
            if self.is_called_off() {
                return;
            }

            if let Some(index) = self.slots.iter().position(|slot| slot.port.at == port.at) {
                if matches!(self.slots[index].state, SlotState::Retry) {
                    self.reopens(index);
                }

                continue;
            }

            self.opens_new(port);
        }

        self.update_stands();
    }

    fn removes_unplugged(&mut self, plugged: &[Port]) {
        let mut kept = Vec::with_capacity(self.slots.len());
        let mut workers = Vec::new();

        for slot in self.slots.drain(..) {
            let is_present = plugged.iter().any(|port| port.at == slot.port.at);
            let is_gone = matches!(&slot.state, SlotState::WantsPin { key, .. } if key.is_gone());

            if is_present && !is_gone {
                kept.push(slot);
            } else if let Some(worker) = slot.state.into_worker() {
                worker.stop.send(());
                workers.push(worker);
            }
        }

        self.slots = kept;

        for worker in workers {
            let _ = worker.handle.join();
        }
    }

    fn opens_new(&mut self, port: Port) {
        match self.probes(&port) {
            Probed::Found(key, kept, asks) => {
                let id = self.next_slot_id();
                let state = self.begins_asking(id, key, kept, asks, false);

                self.slots.push(Slot {
                    id,
                    port,
                    state,
                    unanswered: 0,
                    wrong_fingers: 0,
                    faults: 0,
                });
            }

            Probed::NotKept => {
                let id = self.next_slot_id();

                self.slots.push(Slot {
                    id,
                    port,
                    state: SlotState::NotKept,
                    unanswered: 0,
                    wrong_fingers: 0,
                    faults: 0,
                });
            }

            Probed::CalledOff | Probed::Failed => {}
        }
    }

    fn reopens(&mut self, index: usize) {
        let port = self.slots[index].port.clone();

        match self.probes(&port) {
            Probed::Found(key, kept, asks) => {
                let id = self.next_slot_id();
                let state = self.begins_asking(id, key, kept, asks, false);

                self.slots[index].id = id;
                self.slots[index].state = state;
            }

            Probed::NotKept => self.slots[index].state = SlotState::NotKept,
            Probed::CalledOff => {}

            Probed::Failed => {
                self.slots[index].faults += 1;

                if self.slots[index].faults <= MOST_FAULTS {
                    self.is_to_look = true;
                } else {
                    self.slots[index].state = SlotState::Ended(Ended::GivenUp);
                }
            }
        }
    }

    fn probes(&self, port: &Port) -> Probed {
        let device = match self.keyholes.opened(port) {
            Ok(device) => device,

            Err(source) => {
                let error = Error::NotHeard { source };

                eprintln!("vde-status: a security key is passed over: {error}");
                return Probed::Failed;
            }
        };

        let mut key = match called_off_by(&self.mail, TO_ANSWER, stops_the_watch, |wait| {
            Key::opened(device, wait)
        }) {
            Ok(key) => key,
            Err(Error::CalledOff) => return Probed::CalledOff,

            Err(error @ Error::TooOld) => {
                eprintln!("vde-status: a security key is passed over: {error}");
                return Probed::NotKept;
            }

            Err(error) => {
                eprintln!("vde-status: a security key is passed over: {error}");
                return Probed::Failed;
            }
        };

        for kept in &self.kept {
            match called_off_by(&self.mail, TO_ANSWER, stops_the_watch, |wait| {
                key.holds(&kept.credential, wait)
            }) {
                Ok(true) => {
                    return match asked_of(key.info(), kept.asks_who) {
                        Some(asks) => Probed::Found(key, kept.clone(), asks),
                        None => Probed::NotKept,
                    };
                }

                Ok(false) => {}
                Err(Error::CalledOff) => return Probed::CalledOff,

                Err(error) => {
                    eprintln!("vde-status: a security key is passed over: {error}");
                    return Probed::Failed;
                }
            }
        }

        Probed::NotKept
    }

    fn begins_asking(
        &mut self,
        id: u64,
        key: Key,
        kept: SecurityKey,
        asks: Asks,
        was_wrong_finger: bool,
    ) -> SlotState {
        match asks {
            Asks::Touch => self.spawns_ask(id, key, kept, Proves::Touch, AskedProof::Touch, false),

            Asks::Finger => self.spawns_ask(
                id,
                key,
                kept,
                Proves::Finger,
                AskedProof::Finger,
                was_wrong_finger,
            ),

            Asks::Pin => {
                let pin_turn = self.next_pin_turn();

                SlotState::WantsPin {
                    key,
                    kept,
                    pin_state: PinState::Ready,
                    pin_turn,
                }
            }
        }
    }

    fn spawns_ask(
        &self,
        id: u64,
        key: Key,
        kept: SecurityKey,
        proves: Proves,
        asked: AskedProof,
        was_wrong_finger: bool,
    ) -> SlotState {
        match self.spawns_worker(id, key, kept.clone(), asked) {
            Some(worker) => SlotState::Asking {
                kept,
                proves,
                was_wrong_finger,
                worker,
            },

            None => SlotState::Ended(Ended::GivenUp),
        }
    }

    fn spawns_worker(
        &self,
        id: u64,
        key: Key,
        kept: SecurityKey,
        asked: AskedProof,
    ) -> Option<Worker> {
        let to_be_signed = (self.draws)()?;
        let stop = Mail::new()
            .inspect_err(|errno| eprintln!("vde-status: keys are not listened for: {errno}"))
            .ok()?;
        let worker_stop = Arc::clone(&stop);
        let news = Arc::clone(&self.news);

        let handle = thread::spawn(move || {
            ask_key(id, key, (kept, to_be_signed), asked, worker_stop, news);
        });

        Some(Worker { stop, handle })
    }

    fn tries(&mut self, pin: Secret) {
        if self.is_over || self.is_resting || self.is_asleep {
            return;
        }

        let is_checking = self
            .slots
            .iter()
            .any(|slot| matches!(slot.state, SlotState::CheckingPin { .. }));

        if is_checking {
            return;
        }

        let Some(index) = self.chosen_pin_index() else {
            return;
        };
        let id = self.next_slot_id();
        let SlotState::WantsPin {
            key,
            kept,
            pin_turn,
            ..
        } = std::mem::replace(&mut self.slots[index].state, SlotState::Retry)
        else {
            return;
        };

        self.slots[index].id = id;
        self.slots[index].state =
            match self.spawns_worker(id, key, kept.clone(), AskedProof::Pin(pin)) {
                Some(worker) => SlotState::CheckingPin {
                    kept,
                    pin_turn,
                    worker,
                },

                None => SlotState::Ended(Ended::GivenUp),
            };
        self.update_stands();
    }

    fn takes_reports(&mut self) -> bool {
        let mut acted = false;

        while let Some(report) = self.news.next() {
            if self.is_called_off() {
                return true;
            }

            if self.handles_report(report) {
                acted = true;
            }

            if self.is_over {
                return true;
            }
        }

        acted
    }

    fn handles_report(&mut self, report: Report) -> bool {
        let id = report.id();

        let Some(index) = self.slots.iter().position(|slot| slot.id == id) else {
            return false;
        };

        match report {
            Report::Opened {
                credential,
                count,
                signed,
                ..
            } => {
                self.stops_all();

                if self.is_called_off() {
                    return true;
                }

                self.is_over = true;
                self.say(KeyStands::Matched);
                (self.told)(KeyWink::Opens {
                    credential,
                    count,
                    signed,
                });
                true
            }

            Report::CalledOff { .. } => {
                let state = std::mem::replace(&mut self.slots[index].state, SlotState::Retry);

                if let Some(worker) = state.into_worker() {
                    let _ = worker.handle.join();
                }

                false
            }

            Report::Unanswered { .. } => {
                let state = std::mem::replace(&mut self.slots[index].state, SlotState::Retry);

                if let Some(worker) = state.into_worker() {
                    let _ = worker.handle.join();
                }

                self.slots[index].unanswered += 1;

                if self.slots[index].unanswered < MOST_UNANSWERED {
                    self.is_to_look = true;
                } else {
                    self.slots[index].state = SlotState::Ended(Ended::GivenUp);
                    self.update_stands();
                }

                true
            }

            Report::PinTimedOut { key, .. } => {
                let state = std::mem::replace(&mut self.slots[index].state, SlotState::Retry);

                if let SlotState::CheckingPin {
                    kept,
                    pin_turn,
                    worker,
                } = state
                {
                    let _ = worker.handle.join();

                    self.slots[index].unanswered += 1;
                    self.slots[index].state = SlotState::WantsPin {
                        key,
                        kept,
                        pin_state: PinState::Ready,
                        pin_turn,
                    };
                    self.update_stands();
                } else if let Some(worker) = state.into_worker() {
                    let _ = worker.handle.join();
                }

                true
            }

            Report::PinTimedOutReopen { .. } => {
                let state = std::mem::replace(&mut self.slots[index].state, SlotState::Retry);

                if let Some(worker) = state.into_worker() {
                    let _ = worker.handle.join();
                }

                self.slots[index].unanswered += 1;
                self.is_to_look = true;
                true
            }

            Report::PinWrong { key, left, .. } => {
                let state = std::mem::replace(&mut self.slots[index].state, SlotState::Retry);

                if let SlotState::CheckingPin {
                    kept,
                    pin_turn,
                    worker,
                } = state
                {
                    let _ = worker.handle.join();

                    self.slots[index].state = SlotState::WantsPin {
                        key,
                        kept,
                        pin_state: PinState::Wrong { left },
                        pin_turn,
                    };
                } else {
                    if let Some(worker) = state.into_worker() {
                        let _ = worker.handle.join();
                    }

                    self.slots[index].state = SlotState::Ended(Ended::NotBelieved);
                }

                self.update_stands();
                true
            }

            Report::PinRetry { key, .. } => {
                let state = std::mem::replace(&mut self.slots[index].state, SlotState::Retry);

                if let SlotState::CheckingPin {
                    kept,
                    pin_turn,
                    worker,
                } = state
                {
                    let _ = worker.handle.join();

                    self.slots[index].state = SlotState::WantsPin {
                        key,
                        kept,
                        pin_state: PinState::Ready,
                        pin_turn,
                    };
                } else {
                    if let Some(worker) = state.into_worker() {
                        let _ = worker.handle.join();
                    }

                    self.slots[index].state = SlotState::Ended(Ended::NotBelieved);
                }

                self.update_stands();
                true
            }

            Report::WrongFinger { key, .. } => {
                let state = std::mem::replace(&mut self.slots[index].state, SlotState::Retry);

                if let SlotState::Asking { kept, worker, .. } = state {
                    let _ = worker.handle.join();

                    self.slots[index].wrong_fingers += 1;

                    if self.slots[index].wrong_fingers < MOST_WRONG_FINGERS {
                        let next_id = self.next_slot_id();
                        let next_state = self.begins_asking(next_id, key, kept, Asks::Finger, true);

                        self.slots[index].id = next_id;
                        self.slots[index].state = next_state;
                    } else {
                        self.falls_back_to_the_pin(index, key, kept);
                    }
                } else if let Some(worker) = state.into_worker() {
                    let _ = worker.handle.join();
                }

                self.update_stands();
                true
            }

            Report::FallBackToPin { key, .. } => {
                let state = std::mem::replace(&mut self.slots[index].state, SlotState::Retry);

                if let SlotState::Asking { kept, worker, .. } = state {
                    let _ = worker.handle.join();

                    self.falls_back_to_the_pin(index, key, kept);
                } else if let Some(worker) = state.into_worker() {
                    let _ = worker.handle.join();
                }

                self.update_stands();
                true
            }

            Report::Fault { .. } => {
                let state = std::mem::replace(&mut self.slots[index].state, SlotState::Retry);

                if let Some(worker) = state.into_worker() {
                    let _ = worker.handle.join();
                }

                self.slots[index].faults += 1;

                if self.slots[index].faults <= MOST_FAULTS {
                    self.is_to_look = true;
                } else {
                    self.slots[index].state = SlotState::Ended(Ended::GivenUp);
                    self.update_stands();
                }

                true
            }

            Report::Ended { reason, .. } => {
                let state =
                    std::mem::replace(&mut self.slots[index].state, SlotState::Ended(reason));

                if let Some(worker) = state.into_worker() {
                    let _ = worker.handle.join();
                }

                self.update_stands();
                true
            }
        }
    }

    fn falls_back_to_the_pin(&mut self, index: usize, key: Key, kept: SecurityKey) {
        if key.info().pin == PinIs::Set {
            let pin_turn = self.next_pin_turn();

            self.slots[index].state = SlotState::WantsPin {
                key,
                kept,
                pin_state: PinState::Ready,
                pin_turn,
            };
        } else {
            self.slots[index].state = SlotState::Ended(Ended::Blocked);
        }
    }

    fn chosen_pin_index(&self) -> Option<usize> {
        self.slots
            .iter()
            .enumerate()
            .filter_map(|(index, slot)| match slot.state {
                SlotState::WantsPin { pin_turn, .. } => Some((index, pin_turn)),
                _ => None,
            })
            .max_by_key(|(_, turn)| *turn)
            .map(|(index, _)| index)
    }

    fn next_slot_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    fn next_pin_turn(&mut self) -> u64 {
        self.next_pin_turn += 1;
        self.next_pin_turn
    }

    fn update_stands(&mut self) {
        self.say(self.compute_stands());
    }

    fn compute_stands(&self) -> KeyStands {
        if self.is_over {
            return KeyStands::Matched;
        }

        if self.is_resting || self.is_asleep {
            return KeyStands::Silent;
        }

        if self
            .slots
            .iter()
            .any(|slot| matches!(slot.state, SlotState::Ended(Ended::MayBeACopy)))
        {
            return KeyStands::MayBeACopy;
        }

        if self
            .slots
            .iter()
            .any(|slot| matches!(slot.state, SlotState::CheckingPin { .. }))
        {
            return KeyStands::TriesPin;
        }

        if let Some(index) = self.chosen_pin_index()
            && let SlotState::WantsPin {
                pin_state: PinState::Wrong { left },
                ..
            } = self.slots[index].state
        {
            return KeyStands::WrongPin { left };
        }

        if self.slots.iter().any(|slot| {
            matches!(
                slot.state,
                SlotState::Asking {
                    was_wrong_finger: true,
                    ..
                }
            )
        }) {
            return KeyStands::WrongFinger;
        }

        let awaits = self.slots.iter().fold(None, |best, slot| match slot.state {
            SlotState::Asking { proves, .. } => match (best, proves) {
                (Some(Proves::Touch), _) | (_, Proves::Touch) => Some(Proves::Touch),
                _ => Some(Proves::Finger),
            },

            _ => best,
        });
        let wants_pin = self.chosen_pin_index().is_some();

        match (awaits, wants_pin) {
            (Some(proves), true) => return KeyStands::AwaitsOrWantsPin(proves),
            (Some(proves), false) => return KeyStands::Awaits(proves),
            (None, true) => return KeyStands::WantsPin,
            (None, false) => {}
        }

        let mut worst = None;

        for slot in &self.slots {
            let SlotState::Ended(reason) = slot.state else {
                continue;
            };

            worst = match (worst, reason) {
                (_, Ended::MayBeACopy) | (Some(Ended::MayBeACopy), _) => Some(Ended::MayBeACopy),

                (_, Ended::BlockedUntilReplugged) | (Some(Ended::BlockedUntilReplugged), _) => {
                    Some(Ended::BlockedUntilReplugged)
                }

                (_, Ended::Blocked) | (Some(Ended::Blocked), _) => Some(Ended::Blocked),
                (_, Ended::NotBelieved) | (Some(Ended::NotBelieved), _) => Some(Ended::NotBelieved),
                (current, Ended::GivenUp) => current,
            };
        }

        match worst {
            Some(Ended::MayBeACopy) => KeyStands::MayBeACopy,
            Some(Ended::BlockedUntilReplugged) => KeyStands::BlockedUntilReplugged,
            Some(Ended::Blocked) => KeyStands::Blocked,
            Some(Ended::NotBelieved) => KeyStands::NotBelieved,
            Some(Ended::GivenUp) | None => KeyStands::Silent,
        }
    }

    fn say(&mut self, stands: KeyStands) {
        if self.stands != stands {
            self.stands = stands;
            (self.told)(KeyWink::Stands(stands));
        }
    }
}

fn ask_key(
    id: u64,
    mut key: Key,
    (kept, to_be_signed): (SecurityKey, ToBeSigned),
    asked: AskedProof,
    stop: Arc<Mail<()>>,
    news: Arc<Mail<Report>>,
) {
    if stop.holds(|()| true) {
        news.send(Report::CalledOff { id });
        return;
    }

    let proof = match &asked {
        AskedProof::Touch => Proof::Touch,
        AskedProof::Finger => Proof::OwnCheck,
        AskedProof::Pin(pin) => Proof::Pin(pin),
    };
    let answered = called_off_by(
        &stop,
        TO_BE_TOUCHED,
        |()| true,
        |wait| key.signs(&kept, &to_be_signed, proof, wait),
    );
    let report = match answered {
        Ok((count, signed)) => Report::Opened {
            id,
            credential: kept.credential,
            count,
            signed,
        },

        Err(Error::CalledOff) => Report::CalledOff { id },

        Err(Error::Said(Status::TimedOut | Status::Denied)) => {
            if matches!(asked, AskedProof::Pin(_)) {
                Report::PinTimedOut { id, key }
            } else {
                Report::Unanswered { id }
            }
        }

        Err(Error::NoAnswerInTime) => {
            if matches!(asked, AskedProof::Pin(_)) {
                Report::PinTimedOutReopen { id }
            } else {
                Report::Unanswered { id }
            }
        }

        Err(Error::Said(Status::PinWrong)) => {
            if stop.holds(|()| true) {
                Report::CalledOff { id }
            } else {
                let left = called_off_by(&stop, TO_ANSWER, |()| true, |wait| key.pin_tries(wait));

                match left {
                    Err(Error::CalledOff) => Report::CalledOff { id },

                    left => Report::PinWrong {
                        id,
                        key,
                        left: left.unwrap_or_default(),
                    },
                }
            }
        }

        Err(Error::PinOfNoLength { .. }) => Report::PinRetry { id, key },

        Err(Error::Said(Status::PinBlockedUntilReplugged)) => Report::Ended {
            id,
            reason: Ended::BlockedUntilReplugged,
        },

        Err(Error::Said(Status::PinBlocked)) => Report::Ended {
            id,
            reason: Ended::Blocked,
        },

        Err(Error::Said(Status::OwnCheckWrong)) => Report::WrongFinger { id, key },

        Err(Error::Said(Status::OwnCheckBlocked | Status::PinNeeded)) => {
            Report::FallBackToPin { id, key }
        }

        Err(error @ Error::NotProven(Unproven::OldCount { .. })) => {
            eprintln!("vde-status: a security key is not believed: {error}");
            Report::Ended {
                id,
                reason: Ended::MayBeACopy,
            }
        }

        Err(Error::Gone | Error::NotSent { .. } | Error::NotHeard { .. }) => Report::Fault { id },

        Err(error) => {
            eprintln!("vde-status: a security key is not believed: {error}");
            Report::Ended {
                id,
                reason: Ended::NotBelieved,
            }
        }
    };

    news.send(report);
}

fn stops_the_watch(order: &Order) -> bool {
    matches!(
        order,
        Order::Stop | Order::Rests(true) | Order::Sleeps(true)
    )
}

fn asked_of(info: Info, asks_who: bool) -> Option<Asks> {
    if !asks_who && !info.always_checks {
        Some(Asks::Touch)
    } else if info.has_own_check {
        Some(Asks::Finger)
    } else if info.pin == PinIs::Set {
        Some(Asks::Pin)
    } else {
        None
    }
}
