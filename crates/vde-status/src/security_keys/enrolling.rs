use std::{os::fd::AsFd, sync::Arc, thread, time::Duration};

use vde_core::Secret;
use vde_fido::{Error, Key, PinIs, Proof, SecurityKey, Status};

use crate::security_keys::{
    Proves, called_off_by,
    mail::Mail,
    opened,
    plugged::{Changes, Keyholes, Port},
    waiting,
};

const TO_ANSWER: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyFault {
    KeptAlready,
    NotTouched,
    PinBlocked,
    BlockedUntilReplugged,
    Unplugged,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Enrolling {
    PlugOneIn,
    OnlyOne,
    TooOld,
    WantsPin {
        left: Option<u8>,
    },
    Awaits {
        proves: Proves,
        asks_who: bool,
    },
    Made {
        key: SecurityKey,
        instead_of: Option<Vec<u8>>,
    },
    Failed(KeyFault),
}

#[derive(Debug)]
pub struct KeysEnrolment(Arc<Mail<Order>>);

#[derive(Debug)]
enum Order {
    Pin(Secret),
    Stop,
}

struct Enroller<T> {
    keyholes: Keyholes,
    person: String,
    kept: Vec<SecurityKey>,
    told: T,
    mail: Arc<Mail<Order>>,
}

impl Keyholes {
    pub fn enrols(
        &self,
        person: String,
        kept: Vec<SecurityKey>,
        told: impl Fn(Enrolling) + Send + 'static,
    ) -> Option<KeysEnrolment> {
        let mail = Mail::new()
            .inspect_err(|errno| eprintln!("vde-status: no key is taken in: {errno}"))
            .ok()?;
        let enroller = Enroller {
            keyholes: self.clone(),
            person,
            kept,
            told,
            mail: Arc::clone(&mail),
        };

        thread::spawn(move || {
            let ended = enroller.enrol();

            if let Some(ended) = ended {
                (enroller.told)(ended);
            }
        });

        Some(KeysEnrolment(mail))
    }
}

impl KeysEnrolment {
    pub fn tries_pin(&self, pin: Secret) {
        self.0.send(Order::Pin(pin));
    }
}

impl Drop for KeysEnrolment {
    fn drop(&mut self) {
        self.0.send(Order::Stop);
    }
}

impl<T: Fn(Enrolling)> Enroller<T> {
    fn enrol(&self) -> Option<Enrolling> {
        let (port, mut key) = self.the_one_plugged_in()?;

        let info = key.info();
        let knows_who = info.has_own_check || info.pin == PinIs::Set;
        let mut instead_of = None;

        for kept in &self.kept {
            match waiting(TO_ANSWER, |wait| key.holds(&kept.credential, wait)) {
                Ok(false) => {}

                Ok(true) if knows_who && !kept.asks_who => {
                    instead_of = Some(kept.credential.clone());
                }

                Ok(true) => return Some(Enrolling::Failed(KeyFault::KeptAlready)),
                Err(error) => return Some(failed(&error)),
            }
        }

        if info.has_own_check {
            match self.makes(&mut key, &port, Proof::OwnCheck) {
                Err(Error::Said(Status::OwnCheckBlocked)) if info.pin == PinIs::Set => {}
                made => return ended(made, instead_of),
            }
        }

        if info.pin != PinIs::Set {
            let made = self.makes(&mut key, &port, Proof::Touch);

            return ended(made, instead_of);
        }

        let mut left = None;

        loop {
            (self.told)(Enrolling::WantsPin { left });

            let pin = self.pin()?;

            match self.makes(&mut key, &port, Proof::Pin(&pin)) {
                Err(Error::Said(Status::PinWrong)) => {
                    left = waiting(TO_ANSWER, |wait| key.pin_tries(wait)).ok();
                }

                Err(Error::PinOfNoLength { .. }) => {}
                made => return ended(made, instead_of),
            }
        }
    }

    fn makes(&self, key: &mut Key, port: &Port, proof: Proof<'_>) -> vde_fido::Result<SecurityKey> {
        const TO_BE_TOUCHED: Duration = Duration::from_secs(35);

        let proves = match proof {
            Proof::OwnCheck => Proves::Finger,
            Proof::Touch | Proof::Pin(_) => Proves::Touch,
        };

        (self.told)(Enrolling::Awaits {
            proves,
            asks_who: !matches!(proof, Proof::Touch),
        });

        let made = called_off_by(
            &self.mail,
            TO_BE_TOUCHED,
            |order| matches!(order, Order::Stop),
            |wait| key.enrolled(&self.person, proof, wait),
        )?;

        Ok(SecurityKey {
            name: SecurityKey::named(&port.name),
            ..made
        })
    }

    fn the_one_plugged_in(&self) -> Option<(Port, Key)> {
        let changes = self
            .keyholes
            .changes()
            .inspect_err(|error| {
                eprintln!("vde-status: a key plugged in later is not seen: {error}");
            })
            .ok();

        loop {
            let mut plugged = self.keyholes.plugged();

            match (plugged.pop(), plugged.is_empty()) {
                (None, _) => (self.told)(Enrolling::PlugOneIn),
                (Some(_), false) => (self.told)(Enrolling::OnlyOne),

                (Some(port), true) => match opened(&self.keyholes, &port) {
                    Ok(key) => return Some((port, key)),
                    Err(Error::TooOld) => (self.told)(Enrolling::TooOld),

                    Err(error) => {
                        (self.told)(failed(&error));
                        return None;
                    }
                },
            }

            self.waits_for_another(changes.as_deref())?;
        }
    }

    fn waits_for_another(&self, changes: Option<&dyn Changes>) -> Option<()> {
        loop {
            self.mail.waits(changes.map(AsFd::as_fd)).ok()?;

            while let Some(order) = self.mail.next() {
                if matches!(order, Order::Stop) {
                    return None;
                }
            }

            if changes.is_some_and(Changes::has_heard) {
                return Some(());
            }
        }
    }

    fn pin(&self) -> Option<Secret> {
        loop {
            match self.mail.next() {
                Some(Order::Pin(pin)) => return Some(pin),
                Some(Order::Stop) => return None,
                None => self.mail.waits(None).ok()?,
            }
        }
    }
}

fn ended(made: vde_fido::Result<SecurityKey>, instead_of: Option<Vec<u8>>) -> Option<Enrolling> {
    match made {
        Ok(key) => Some(Enrolling::Made { key, instead_of }),
        Err(Error::CalledOff) => None,
        Err(error) => Some(failed(&error)),
    }
}

fn failed(error: &Error) -> Enrolling {
    let fault = match error {
        Error::Said(Status::TimedOut | Status::Denied) | Error::NoAnswerInTime => {
            KeyFault::NotTouched
        }

        Error::Said(Status::PinBlocked) => KeyFault::PinBlocked,
        Error::Said(Status::PinBlockedUntilReplugged) => KeyFault::BlockedUntilReplugged,
        Error::Gone => KeyFault::Unplugged,
        _ => KeyFault::Failed,
    };

    eprintln!("vde-status: a security key was not taken in: {error}");

    Enrolling::Failed(fault)
}
