use std::{os::fd::AsFd, sync::Arc, thread, time::Duration};

use vde_core::Secret;
use vde_fido::{Error, Info, Key, PinIs, Proof, SecurityKey, Status};

use crate::security_keys::{
    Proves, called_off_by,
    mail::Mail,
    opened,
    plugged::{Changes, Keyholes},
    waiting,
};

const TO_ANSWER: Duration = Duration::from_secs(2);
const TO_BE_TOUCHED: Duration = Duration::from_secs(35);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KeyStands {
    #[default]
    Silent,
    Awaits(Proves),
    WantsPin,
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
    Opens { credential: Vec<u8>, count: u32 },
}

#[derive(Debug)]
pub struct KeysWatching(Arc<Mail<Order>>);

#[derive(Debug)]
enum Order {
    Rests(bool),
    Sleeps(bool),
    Pin(Secret),
    Stop,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Asks {
    Touch,
    Finger,
    Pin,
}

struct Found {
    key: Key,
    kept: SecurityKey,
    asks: Asks,
}

struct Watcher<T> {
    keyholes: Keyholes,
    kept: Vec<SecurityKey>,
    told: T,
    mail: Arc<Mail<Order>>,
    changes: Option<Box<dyn Changes>>,
    found: Option<Found>,
    stands: KeyStands,
    is_resting: bool,
    is_asleep: bool,
    is_to_look: bool,
    is_over: bool,
    unanswered: u32,
    wrong_fingers: u32,
    faults: u32,
}

impl Keyholes {
    pub fn watched(
        &self,
        kept: impl FnOnce() -> Vec<SecurityKey> + Send + 'static,
        told: impl Fn(KeyWink) + Send + 'static,
    ) -> Option<KeysWatching> {
        let mail = Mail::new()
            .inspect_err(|errno| eprintln!("vde-status: keys are not listened for: {errno}"))
            .ok()?;
        let watcher = Watcher {
            keyholes: self.clone(),
            kept: Vec::new(),
            told,
            mail: Arc::clone(&mail),
            changes: None,
            found: None,
            stands: KeyStands::Silent,
            is_resting: false,
            is_asleep: false,
            is_to_look: true,
            is_over: false,
            unanswered: 0,
            wrong_fingers: 0,
            faults: 0,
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
}

impl Drop for KeysWatching {
    fn drop(&mut self) {
        self.0.send(Order::Stop);
    }
}

impl<T: Fn(KeyWink)> Watcher<T> {
    fn watch(mut self) {
        loop {
            while let Some(order) = self.mail.next() {
                match order {
                    Order::Stop => return,
                    Order::Rests(is_resting) => self.is_resting = is_resting,

                    Order::Sleeps(is_asleep) => {
                        self.is_asleep = is_asleep;
                        self.is_resting &= is_asleep;
                    }

                    Order::Pin(pin) => self.tries(&pin),
                }
            }

            if self.is_over || self.is_resting || self.is_asleep {
                self.lets_go();
            } else if self.is_to_look {
                self.look();
                continue;
            } else if let Some(proof) = self.asks_by_itself() {
                self.ask(proof);
                continue;
            }

            if let Err(errno) = self
                .mail
                .waits(self.changes.as_ref().map(|changes| changes.as_fd()))
            {
                eprintln!("vde-status: keys are listened for no longer: {errno}");
                return;
            }

            if self
                .changes
                .as_ref()
                .is_some_and(|changes| changes.has_heard())
            {
                self.is_to_look = true;
                self.unanswered = 0;
                self.faults = 0;
            }
        }
    }

    fn lets_go(&mut self) {
        self.found = None;
        self.changes = None;
        self.is_to_look = !self.is_over;
        self.unanswered = 0;
        self.faults = 0;

        if !self.is_over {
            self.say(KeyStands::Silent);
        }
    }

    fn look(&mut self) {
        self.is_to_look = false;
        self.found = None;

        if self.changes.is_none() {
            self.changes = self
                .keyholes
                .changes()
                .inspect_err(|error| {
                    eprintln!("vde-status: a key plugged in later is not seen: {error}");
                })
                .ok();
        }

        for port in self.keyholes.plugged() {
            match self.held_by(opened(&self.keyholes, &port)) {
                Ok(Some((key, kept))) => {
                    self.takes(key, kept);
                    return;
                }

                Ok(None) => {}
                Err(error) => eprintln!("vde-status: a security key is passed over: {error}"),
            }
        }

        self.say(KeyStands::Silent);
    }

    fn held_by(&self, key: vde_fido::Result<Key>) -> vde_fido::Result<Option<(Key, SecurityKey)>> {
        let mut key = key?;

        for kept in &self.kept {
            if waiting(TO_ANSWER, |wait| key.holds(&kept.credential, wait))? {
                return Ok(Some((key, kept.clone())));
            }
        }

        Ok(None)
    }

    fn takes(&mut self, key: Key, kept: SecurityKey) {
        let info = key.info();

        let Some(asks) = asked_of(info, kept.asks_who) else {
            self.say(KeyStands::Silent);
            return;
        };

        self.found = Some(Found { key, kept, asks });

        if asks == Asks::Pin {
            self.say(KeyStands::WantsPin);
        }
    }

    fn asks_by_itself(&self) -> Option<Proof<'static>> {
        match self.found.as_ref()?.asks {
            Asks::Touch => Some(Proof::Touch),
            Asks::Finger => Some(Proof::OwnCheck),
            Asks::Pin => None,
        }
    }

    fn tries(&mut self, pin: &Secret) {
        let is_wanted = !self.is_resting
            && !self.is_asleep
            && self
                .found
                .as_ref()
                .is_some_and(|found| found.asks == Asks::Pin);

        if is_wanted {
            self.ask(Proof::Pin(pin));
        }
    }

    fn ask(&mut self, proof: Proof<'_>) {
        const MOST_UNANSWERED: u32 = 8;

        let Some(mut found) = self.found.take() else {
            return;
        };
        let proves = match proof {
            Proof::OwnCheck => Proves::Finger,
            Proof::Touch | Proof::Pin(_) => Proves::Touch,
        };

        if !matches!(self.stands, KeyStands::WrongFinger) {
            self.say(KeyStands::Awaits(proves));
        }

        let answered = called_off_by(
            &self.mail,
            TO_BE_TOUCHED,
            |order| {
                matches!(
                    order,
                    Order::Stop | Order::Rests(true) | Order::Sleeps(true)
                )
            },
            |wait| found.key.unlocks(&found.kept, proof, wait),
        );

        match answered {
            Ok(count) => {
                self.is_over = true;
                self.say(KeyStands::Matched);
                (self.told)(KeyWink::Opens {
                    credential: found.kept.credential,
                    count,
                });
            }

            Err(Error::CalledOff) => self.found = Some(found),

            Err(Error::Said(Status::TimedOut | Status::Denied) | Error::NoAnswerInTime) => {
                self.unanswered += 1;

                if matches!(proof, Proof::Pin(_)) {
                    self.say(KeyStands::WantsPin);
                    self.found = Some(found);
                } else if self.unanswered < MOST_UNANSWERED {
                    self.is_to_look = true;
                } else {
                    self.say(KeyStands::Silent);
                }
            }

            Err(error) => self.is_refused(found, &error),
        }
    }

    fn is_refused(&mut self, mut found: Found, error: &Error) {
        const MOST_WRONG_FINGERS: u32 = 3;
        const MOST_FAULTS: u32 = 3;

        let has_a_pin = found.key.info().pin == PinIs::Set;

        match error {
            Error::Said(Status::PinWrong) => {
                let left = waiting(TO_ANSWER, |wait| found.key.pin_tries(wait));

                self.say(KeyStands::WrongPin {
                    left: left.unwrap_or_default(),
                });
                self.found = Some(found);
            }

            Error::PinOfNoLength { .. } => {
                self.say(KeyStands::WantsPin);
                self.found = Some(found);
            }

            Error::Said(Status::PinBlockedUntilReplugged) => {
                self.say(KeyStands::BlockedUntilReplugged);
            }

            Error::Said(Status::PinBlocked) => self.say(KeyStands::Blocked),

            Error::Said(Status::OwnCheckWrong) => {
                self.wrong_fingers += 1;
                self.say(KeyStands::WrongFinger);

                if self.wrong_fingers < MOST_WRONG_FINGERS {
                    self.found = Some(found);
                } else {
                    self.falls_back_to_the_pin(found, has_a_pin);
                }
            }

            Error::Said(Status::OwnCheckBlocked | Status::PinNeeded) => {
                self.falls_back_to_the_pin(found, has_a_pin);
            }

            Error::OldCount { .. } => {
                eprintln!("vde-status: a security key is not believed: {error}");
                self.say(KeyStands::MayBeACopy);
            }

            Error::Gone | Error::NotSent { .. } | Error::NotHeard { .. } => {
                self.faults += 1;
                self.is_to_look = self.faults <= MOST_FAULTS;
                self.say(KeyStands::Silent);
            }

            error => {
                eprintln!("vde-status: a security key is not believed: {error}");
                self.say(KeyStands::NotBelieved);
            }
        }
    }

    fn falls_back_to_the_pin(&mut self, found: Found, has_a_pin: bool) {
        if has_a_pin {
            self.say(KeyStands::WantsPin);
            self.found = Some(Found {
                asks: Asks::Pin,
                ..found
            });
        } else {
            self.say(KeyStands::Blocked);
        }
    }

    fn say(&mut self, stands: KeyStands) {
        if self.stands != stands {
            self.stands = stands;
            (self.told)(KeyWink::Stands(stands));
        }
    }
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
