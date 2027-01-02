use std::{sync::Arc, thread, time::Duration};

use vde_core::Secret;
use vde_fido::{Care, Error, Info, Key, Offers, Passkey, PinIs, Print, Room, Sample, Status};

use crate::security_keys::{
    called_off_by,
    mail::Mail,
    opened,
    plugged::{Changes, Keyholes, Port},
    waiting,
};

const TO_ANSWER: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CareFault {
    PinTooShort,
    PinNotGoodEnough,
    PinBlocked,
    BlockedUntilReplugged,
    NotTouched,
    AnotherKey,
    FingerKnownAlready,
    NoRoomForFingers,
    ResetTooLate,
    Unplugged,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AboutAKey {
    pub name: String,
    pub has_a_pin: bool,
    pub shortest_pin: u8,
    pub keeps_passkeys: bool,
    pub reads_fingers: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeptOnAKey {
    pub passkeys: Vec<Passkey>,
    pub room: Option<Room>,
    pub prints: Vec<Print>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Caring {
    PlugOneIn,
    OnlyOne,
    TooOld,
    Found(AboutAKey),
    Refused {
        left: Option<u8>,
    },
    Opened(KeptOnAKey),
    PinIsSet,
    AwaitsAFinger {
        sample: Option<Sample>,
        done: u32,
        of: u32,
    },
    PlugItInAgain,
    AwaitsTheLastTouch,
    Emptied {
        held: Vec<Vec<u8>>,
    },
    Failed(CareFault),
}

#[derive(Debug)]
pub enum CareOrder {
    Open(Secret),
    SetPin(Secret),
    ChangePin { former: Secret, pin: Secret },
    Forget(Vec<u8>),
    AddAFinger(String),
    ForgetAFinger(Vec<u8>),
    Empty,
    CallOff,
    Stop,
}

#[derive(Debug)]
pub struct KeyCare(Arc<Mail<CareOrder>>);

struct Carer<T> {
    keyholes: Keyholes,
    kept: Vec<Vec<u8>>,
    told: T,
    mail: Arc<Mail<CareOrder>>,
    changes: Option<Box<dyn Changes>>,
}

struct Held {
    port: Port,
    key: Key,
    care: Option<Care>,
}

enum Next {
    Order(CareOrder),
    Changed,
}

impl Keyholes {
    pub fn cared_for(
        &self,
        kept: Vec<Vec<u8>>,
        told: impl Fn(Caring) + Send + 'static,
    ) -> Option<KeyCare> {
        let mail = Mail::new()
            .inspect_err(|errno| eprintln!("vde-status: no key is cared for: {errno}"))
            .ok()?;
        let carer = Carer {
            keyholes: self.clone(),
            kept,
            told,
            mail: Arc::clone(&mail),
            changes: None,
        };

        thread::spawn(move || {
            carer.cares();
        });
        Some(KeyCare(mail))
    }
}

impl KeyCare {
    pub fn is_to(&self, order: CareOrder) {
        self.0.send(order);
    }
}

impl Drop for KeyCare {
    fn drop(&mut self) {
        self.0.send(CareOrder::Stop);
    }
}

impl<T: Fn(Caring)> Carer<T> {
    fn cares(mut self) -> Option<()> {
        self.changes = self
            .keyholes
            .changes()
            .inspect_err(|error| {
                eprintln!("vde-status: a key plugged in later is not seen: {error}");
            })
            .ok();

        let mut held = self.the_one_plugged_in()?;

        loop {
            match self.next()? {
                Next::Changed => {
                    if !self.keyholes.plugged().contains(&held.port) {
                        held = self.the_one_plugged_in()?;
                    }
                }

                Next::Order(CareOrder::Stop) => return None,
                Next::Order(CareOrder::CallOff) => self.tells_of(&held),

                Next::Order(CareOrder::Empty) => {
                    let emptied = self.empties(held)?;

                    if let Err(error) = &emptied {
                        self.fails(error, None);
                    }

                    held = self.the_one_plugged_in()?;
                }

                Next::Order(order) => {
                    if let Err(error) = self.does(order, &mut held) {
                        self.fails(&error, Some(&mut held));
                    }

                    if self.mail.holds(|order| matches!(order, CareOrder::Stop)) {
                        return None;
                    }
                }
            }
        }
    }

    fn next(&self) -> Option<Next> {
        loop {
            if let Some(order) = self.mail.next() {
                return Some(Next::Order(order));
            }

            self.mail
                .waits(self.changes.as_ref().map(|changes| changes.as_fd()))
                .ok()?;

            if self
                .changes
                .as_ref()
                .is_some_and(|changes| changes.has_heard())
            {
                return Some(Next::Changed);
            }
        }
    }

    fn changed(&self) -> Option<()> {
        loop {
            match self.next()? {
                Next::Changed => return Some(()),
                Next::Order(CareOrder::Stop) => return None,
                Next::Order(_) => {}
            }
        }
    }

    fn the_one_plugged_in(&self) -> Option<Held> {
        loop {
            let mut plugged = self.keyholes.plugged();

            match (plugged.pop(), plugged.is_empty()) {
                (None, _) => (self.told)(Caring::PlugOneIn),
                (Some(_), false) => (self.told)(Caring::OnlyOne),

                (Some(port), true) => match opened(&self.keyholes, &port) {
                    Ok(key) => {
                        let held = Held {
                            port,
                            key,
                            care: None,
                        };

                        self.tells_of(&held);
                        return Some(held);
                    }

                    Err(Error::TooOld) => (self.told)(Caring::TooOld),
                    Err(error) => self.fails(&error, None),
                },
            }

            self.changed()?;
        }
    }

    fn tells_of(&self, held: &Held) {
        (self.told)(Caring::Found(about(&held.port, held.key.info())));
    }

    fn does(&self, order: CareOrder, held: &mut Held) -> vde_fido::Result<()> {
        match order {
            CareOrder::Open(pin) => self.opens(&pin, held),

            CareOrder::SetPin(pin) => {
                waiting(TO_ANSWER, |wait| held.key.is_given_a_pin(&pin, wait))?;
                self.tells_of(held);
                (self.told)(Caring::PinIsSet);
                self.opens(&pin, held)
            }

            CareOrder::ChangePin { former, pin } => {
                waiting(TO_ANSWER, |wait| {
                    held.key.changes_its_pin(&former, &pin, wait)
                })?;
                (self.told)(Caring::PinIsSet);
                self.opens(&pin, held)
            }

            CareOrder::Forget(credential) => {
                self.with_care(held, |key, care| {
                    waiting(TO_ANSWER, |wait| {
                        key.forgets_the_passkey(&credential, care, wait)
                    })
                })?;
                self.lists(held)
            }

            CareOrder::AddAFinger(name) => self.adds_a_finger(&name, held),

            CareOrder::ForgetAFinger(id) => {
                self.with_care(held, |key, care| {
                    waiting(TO_ANSWER, |wait| key.forgets_the_print(&id, care, wait))
                })?;
                self.lists(held)
            }

            CareOrder::Empty | CareOrder::CallOff | CareOrder::Stop => Ok(()),
        }
    }

    fn with_care<D>(
        &self,
        held: &mut Held,
        done: impl FnOnce(&mut Key, &Care) -> vde_fido::Result<D>,
    ) -> vde_fido::Result<D> {
        let care = held.care.as_ref().ok_or(Error::Said(Status::PinNeeded))?;

        done(&mut held.key, care)
    }

    fn opens(&self, pin: &Secret, held: &mut Held) -> vde_fido::Result<()> {
        let info = held.key.info();

        if info.credentials == Offers::NotAtAll && info.fingers == Offers::NotAtAll {
            (self.told)(Caring::Opened(KeptOnAKey::default()));
            return Ok(());
        }

        held.care = Some(waiting(TO_ANSWER, |wait| {
            held.key.is_cared_for_by(pin, wait)
        })?);
        self.lists(held)
    }

    fn lists(&self, held: &mut Held) -> vde_fido::Result<()> {
        const TO_LIST: Duration = Duration::from_secs(60);

        let info = held.key.info();

        let kept = self.with_care(held, |key, care| {
            waiting(TO_LIST, |wait| {
                let (passkeys, room) = if info.credentials == Offers::NotAtAll {
                    (Vec::new(), None)
                } else {
                    (key.passkeys(care, wait)?, Some(key.room(care, wait)?))
                };
                let prints = if info.fingers == Offers::NotAtAll {
                    Vec::new()
                } else {
                    key.prints(care, wait)?
                };

                Ok(KeptOnAKey {
                    passkeys,
                    room,
                    prints,
                })
            })
        })?;

        (self.told)(Caring::Opened(kept));
        Ok(())
    }

    fn adds_a_finger(&self, name: &str, held: &mut Held) -> vde_fido::Result<()> {
        const TO_BE_TOUCHED: Duration = Duration::from_secs(120);

        (self.told)(Caring::AwaitsAFinger {
            sample: None,
            done: 0,
            of: 0,
        });

        let mut of = 0;
        let mut is_known = false;

        let mut told = |sample, left: u64| {
            let left = u32::try_from(left).unwrap_or(u32::MAX);

            if of == 0 {
                of = left.saturating_add(u32::from(sample == Sample::Good));
            }

            is_known |= sample == Sample::KnownAlready;
            (self.told)(Caring::AwaitsAFinger {
                sample: Some(sample),
                done: of.saturating_sub(left),
                of,
            });
        };

        let taken = self.with_care(held, |key, care| {
            called_off_by(
                &self.mail,
                TO_BE_TOUCHED,
                |order| matches!(order, CareOrder::Stop | CareOrder::CallOff),
                |wait| key.takes_a_print(care, &mut told, wait),
            )
        });

        match taken {
            Ok(id) => {
                let named = self.with_care(held, |key, care| {
                    waiting(TO_ANSWER, |wait| key.names_the_print(&id, name, care, wait))
                });

                if let Err(error) = named {
                    eprintln!("vde-status: a finger on a key has no name: {error}");
                }
            }

            Err(Error::CalledOff) => {}

            Err(Error::Said(_)) if is_known => {
                (self.told)(Caring::Failed(CareFault::FingerKnownAlready));
            }

            Err(error) => return Err(error),
        }

        waiting(TO_ANSWER, |wait| held.key.reads_itself(wait))?;
        self.lists(held)
    }

    fn empties(&self, mut held: Held) -> Option<vde_fido::Result<()>> {
        const TO_BE_TOUCHED: Duration = Duration::from_secs(30);

        let lies_on_it: Vec<Vec<u8>> = self
            .kept
            .iter()
            .filter(|credential| {
                waiting(TO_ANSWER, |wait| held.key.holds(credential, wait)).unwrap_or_default()
            })
            .cloned()
            .collect();
        let name = held.port.name.clone();

        drop(held);
        (self.told)(Caring::PlugItInAgain);

        while self.is_plugged_in() {
            if !self.is_still_wanted()? {
                return Some(Ok(()));
            }
        }

        while !self.is_plugged_in() {
            if !self.is_still_wanted()? {
                return Some(Ok(()));
            }
        }

        let plugged = self.keyholes.plugged();

        let [port] = plugged.as_slice() else {
            (self.told)(Caring::Failed(CareFault::AnotherKey));
            return Some(Ok(()));
        };

        if port.name != name {
            (self.told)(Caring::Failed(CareFault::AnotherKey));
            return Some(Ok(()));
        }

        let is_called_off = self
            .mail
            .holds(|order| matches!(order, CareOrder::Stop | CareOrder::CallOff));

        if is_called_off {
            return Some(Ok(()));
        }

        (self.told)(Caring::AwaitsTheLastTouch);

        let emptied = opened(&self.keyholes, port).and_then(|mut key| {
            let is_the_same = lies_on_it.iter().all(|credential| {
                waiting(TO_ANSWER, |wait| key.holds(credential, wait)).unwrap_or_default()
            });

            if !is_the_same {
                return Ok(false);
            }

            called_off_by(
                &self.mail,
                TO_BE_TOUCHED,
                |order| matches!(order, CareOrder::Stop | CareOrder::CallOff),
                |wait| key.is_emptied(wait),
            )
            .map(|()| true)
        });

        match emptied {
            Ok(true) => (self.told)(Caring::Emptied { held: lies_on_it }),
            Ok(false) => (self.told)(Caring::Failed(CareFault::AnotherKey)),
            Err(Error::CalledOff) => {}

            Err(Error::Said(Status::NotAllowed)) => {
                (self.told)(Caring::Failed(CareFault::ResetTooLate));
            }

            Err(error) => return Some(Err(error)),
        }

        Some(Ok(()))
    }

    fn is_plugged_in(&self) -> bool {
        !self.keyholes.plugged().is_empty()
    }

    fn is_still_wanted(&self) -> Option<bool> {
        match self.next()? {
            Next::Changed => Some(true),
            Next::Order(CareOrder::Stop) => None,
            Next::Order(order) => Some(!matches!(order, CareOrder::CallOff)),
        }
    }

    fn fails(&self, error: &Error, held: Option<&mut Held>) {
        let fault = match error {
            Error::CalledOff => return,

            Error::Said(Status::PinWrong | Status::PinNeeded) => {
                let left = held.and_then(|held| {
                    held.care = None;
                    waiting(TO_ANSWER, |wait| held.key.pin_tries(wait)).ok()
                });

                (self.told)(Caring::Refused { left });
                return;
            }

            Error::PinOfNoLength { .. } => CareFault::PinTooShort,
            Error::Said(Status::PinNotGoodEnough) => CareFault::PinNotGoodEnough,
            Error::Said(Status::PinBlocked) => CareFault::PinBlocked,
            Error::Said(Status::PinBlockedUntilReplugged) => CareFault::BlockedUntilReplugged,
            Error::Said(Status::Full) => CareFault::NoRoomForFingers,

            Error::Said(Status::TimedOut | Status::Denied) | Error::NoAnswerInTime => {
                CareFault::NotTouched
            }

            Error::Gone => CareFault::Unplugged,
            _ => CareFault::Failed,
        };

        eprintln!("vde-status: a security key was not changed: {error}");
        (self.told)(Caring::Failed(fault));
    }
}

fn about(port: &Port, info: Info) -> AboutAKey {
    AboutAKey {
        name: port.name.clone(),
        has_a_pin: info.pin == PinIs::Set,
        shortest_pin: info.shortest_pin,
        keeps_passkeys: info.credentials != Offers::NotAtAll,
        reads_fingers: info.fingers != Offers::NotAtAll,
    }
}

#[cfg(test)]
mod tests {
    use std::{
        sync::mpsc::{Receiver, channel},
        time::Duration,
    };

    use vde_core::Secret;
    use vde_fido::stand_in::{Make, SoftKey};

    use super::{CareFault, CareOrder, Caring, KeyCare};
    use crate::{Enrolling, KeyRack};

    const SOON: Duration = Duration::from_secs(20);
    const NAME: &str = "Soft Key";

    struct Cared {
        rack: KeyRack,
        care: KeyCare,
        heard: Receiver<Caring>,
    }

    impl Cared {
        fn of(rack: KeyRack, kept: Vec<Vec<u8>>) -> Self {
            let (tells, heard) = channel();
            let care = rack
                .keyholes()
                .cared_for(kept, move |told| {
                    let _ = tells.send(told);
                })
                .unwrap();

            Self { rack, care, heard }
        }

        fn hears(&self, is_wanted: impl Fn(&Caring) -> bool) -> Caring {
            loop {
                let told = self.heard.recv_timeout(SOON).unwrap();

                if is_wanted(&told) {
                    return told;
                }
            }
        }

        fn is_about_to_be_emptied(&self) {
            self.hears(|told| matches!(told, Caring::Found(_)));
            self.care.is_to(CareOrder::Empty);
            self.hears(|told| *told == Caring::PlugItInAgain);
            self.rack.pulls_out(NAME);
            self.rack.is_looked_at_once_more();
        }
    }

    fn a_key(pin: Option<&'static str>) -> SoftKey {
        let soft = SoftKey::new(Make {
            pin,
            keeps_passkeys: true,
            ..Make::default()
        });

        soft.keeps("example.org", "ada");
        soft
    }

    fn with(soft: &SoftKey) -> KeyRack {
        let rack = KeyRack::default();

        rack.plugs_in(NAME, soft);
        rack
    }

    fn enrolled(soft: &SoftKey) -> Vec<u8> {
        let (tells, heard) = channel();
        let rack = with(soft);

        let _enrolment = rack
            .keyholes()
            .enrols("ada".to_owned(), Vec::new(), move |enrolling| {
                let _ = tells.send(enrolling);
            })
            .unwrap();

        soft.is_touched();

        loop {
            if let Enrolling::Made { key, .. } = heard.recv_timeout(SOON).unwrap() {
                return key.credential;
            }
        }
    }

    #[test]
    fn a_wrong_pin_lists_nothing_and_says_how_many_tries_are_left() {
        let soft = a_key(Some("2468"));
        let cared = Cared::of(with(&soft), Vec::new());

        cared.hears(|told| matches!(told, Caring::Found(about) if about.has_a_pin));
        cared.care.is_to(CareOrder::Open(Secret::of("0000")));

        assert_eq!(
            cared.heard.recv_timeout(SOON).unwrap(),
            Caring::Refused { left: Some(7) }
        );

        cared.care.is_to(CareOrder::Forget(vec![1]));

        assert!(matches!(
            cared.heard.recv_timeout(SOON).unwrap(),
            Caring::Refused { .. }
        ));
        assert_eq!(soft.accounts().len(), 1);
    }

    #[test]
    fn emptying_a_key_says_which_of_ours_lay_on_it() {
        let soft = a_key(None);
        let ours = enrolled(&soft);

        let cared = Cared::of(with(&soft), vec![vec![9; 16], ours.clone()]);

        cared.is_about_to_be_emptied();
        soft.is_touched_whenever_asked();
        cared.rack.plugs_in(NAME, &soft);

        assert_eq!(
            cared.hears(|told| matches!(told, Caring::Emptied { .. })),
            Caring::Emptied { held: vec![ours] }
        );
        assert!(soft.accounts().is_empty());
    }

    #[test]
    fn a_key_that_was_swapped_for_another_is_not_emptied() {
        let (soft, other) = (a_key(None), a_key(None));
        let ours = enrolled(&soft);

        for name in ["Another Key", NAME] {
            let cared = Cared::of(with(&soft), vec![ours.clone()]);

            cared.is_about_to_be_emptied();
            other.is_touched_whenever_asked();
            cared.rack.plugs_in(name, &other);
            cared.hears(|told| *told == Caring::Failed(CareFault::AnotherKey));

            assert_eq!(other.accounts().len(), 1, "{name}");
            assert_eq!(soft.accounts().len(), 1);
        }
    }

    #[test]
    fn a_key_stays_as_it_is_where_emptying_it_was_called_off() {
        let soft = a_key(None);
        let cared = Cared::of(with(&soft), Vec::new());

        cared.is_about_to_be_emptied();
        cared.care.is_to(CareOrder::CallOff);
        soft.is_touched_whenever_asked();
        cared.rack.plugs_in(NAME, &soft);
        cared.hears(|told| matches!(told, Caring::Found(_)));

        assert_eq!(soft.accounts().len(), 1);
    }
}
