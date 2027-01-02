use std::{
    collections::HashMap,
    os::fd::{AsFd, BorrowedFd},
    process::{Child, ChildStdout, Command, Stdio},
    time::{Duration, Instant},
};

use rustix::{
    event::{PollFd, PollFlags, poll},
    io::{Errno, read},
};
use vde_greet::{FingerNews, Refusal, Reply, WithoutAPassword};
use vde_password::{
    KeptWays, KeyCounts, Person, SecurityKey, SecurityKeys, may_log_in_by_themselves,
};
use vde_proof::{Challenge, Error as Unproven, Purpose, Signed, verified};

const MOST_ASKED: usize = 2;

#[derive(Debug)]
pub struct Machine {
    pub ways: KeptWays,
    pub keys: SecurityKeys,
    pub counts: KeyCounts,
    pub reads_fingers: fn(&str) -> Command,
    pub is_the_screen_in_front: fn() -> bool,
}

#[derive(Clone, Debug)]
struct Asked {
    person: Person,
    challenge: Challenge,
    at: Instant,
}

#[derive(Debug)]
struct Reading {
    person: Person,
    child: Child,
    tells: ChildStdout,
}

#[derive(Debug)]
pub struct OtherWays {
    machine: Machine,
    asked: Vec<Asked>,
    reading: Option<Reading>,
    matched: Option<(Person, Instant)>,
    wrong_fingers: HashMap<String, u32>,
}

impl Drop for Reading {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Machine {
    pub fn offers(&self, person: &Person) -> WithoutAPassword {
        if !may_log_in_by_themselves(person) {
            return WithoutAPassword::default();
        }

        let ways = self
            .ways
            .of(person)
            .inspect_err(|error| {
                tracing::warn!(
                    name = person.name,
                    error = error as &dyn std::error::Error,
                    "only the password lets in"
                );
            })
            .unwrap_or_default();

        WithoutAPassword {
            by_a_key: ways.key_signs_in && !self.keys_of(person).is_empty(),
            by_a_finger: ways.finger_signs_in,
        }
    }

    fn keys_of(&self, person: &Person) -> Vec<SecurityKey> {
        self.keys
            .of(person)
            .inspect_err(|error| {
                tracing::warn!(
                    name = person.name,
                    error = error as &dyn std::error::Error,
                    "no security key lets in"
                );
            })
            .unwrap_or_default()
            .into_iter()
            .filter(|key| key.asks_who)
            .map(|key| SecurityKey {
                count: self.counts.of(&key),
                ..key
            })
            .collect()
    }
}

impl OtherWays {
    pub fn new(machine: Machine) -> Self {
        Self {
            machine,
            asked: Vec::new(),
            reading: None,
            matched: None,
            wrong_fingers: HashMap::new(),
        }
    }

    pub fn challenge(&mut self, person: Option<Person>, now: Instant) -> Reply {
        let Some(person) = person
            .filter(|person| self.machine.offers(person).by_a_key)
            .filter(|_| (self.machine.is_the_screen_in_front)())
        else {
            self.asked.clear();
            return Reply::Refused(Refusal::NotOffered);
        };

        let challenge = match self.challenge_for(&person, now) {
            Ok(challenge) => challenge,

            Err(error) => {
                self.asked.clear();
                tracing::error!(
                    error = &error as &dyn std::error::Error,
                    "no security key can be asked"
                );
                return Reply::Refused(Refusal::CannotBeChecked);
            }
        };
        let keys = self
            .machine
            .keys_of(&person)
            .iter()
            .map(SecurityKey::written)
            .collect();

        Reply::Challenge {
            challenge: challenge.bytes(),
            keys,
        }
    }

    fn challenge_for(&mut self, person: &Person, now: Instant) -> vde_proof::Result<Challenge> {
        const SHARED_FOR: Duration = Duration::from_secs(60);

        self.asked.retain(|asked| asked.person == *person);

        let shared = self
            .asked
            .first()
            .filter(|asked| now.saturating_duration_since(asked.at) < SHARED_FOR);

        if let Some(shared) = shared {
            return Ok(shared.challenge);
        }

        let challenge = Challenge::drawn()?;

        self.asked.insert(
            0,
            Asked {
                person: person.clone(),
                challenge,
                at: now,
            },
        );
        self.asked.truncate(MOST_ASKED);
        Ok(challenge)
    }

    pub fn signed(
        &mut self,
        which: usize,
        (data, signature): (Vec<u8>, Vec<u8>),
        now: Instant,
    ) -> Result<Person, Refusal> {
        const LASTS: Duration = Duration::from_secs(120);

        let mut asked = std::mem::take(&mut self.asked);

        asked.retain(|asked| now.saturating_duration_since(asked.at) < LASTS);

        let person = asked.first().ok_or(Refusal::NotProven)?.person.clone();

        if !self.machine.offers(&person).by_a_key || !(self.machine.is_the_screen_in_front)() {
            return Err(Refusal::NotOffered);
        }

        let keys = self.machine.keys_of(&person);
        let key = keys.get(which).ok_or(Refusal::NotProven)?;
        let signed = Signed {
            credential: None,
            data,
            signature,
        };

        let answers = |asked: &Asked| {
            let to_be_signed = asked.challenge.to_be_signed(Purpose::SignIn {
                person: &person.name,
            });

            verified(&signed, key, &to_be_signed)
        };
        let answered = asked
            .iter()
            .map(answers)
            .reduce(|found, other| match found {
                Ok(_) | Err(Unproven::OldCount { .. }) => found,
                Err(_) => other,
            })
            .ok_or(Refusal::NotProven)?;

        let count = answered.map_err(|error| {
            if matches!(error, Unproven::OldCount { .. }) {
                tracing::error!(name = person.name, %error, "a security key may be a copy");
            } else {
                tracing::warn!(name = person.name, %error, "a security key did not let in");
            }

            Refusal::NotProven
        })?;

        self.machine.counts.remember(key, count).map_err(|error| {
            tracing::error!(
                error = &error as &dyn std::error::Error,
                "how far a security key counted is not kept, so it lets nobody in"
            );
            Refusal::CannotBeChecked
        })?;
        Ok(person)
    }

    pub fn reads_fingers(&mut self, person: Option<Person>) -> Reply {
        self.leaves_fingers();

        let person = person
            .filter(|person| self.machine.offers(person).by_a_finger)
            .filter(|_| (self.machine.is_the_screen_in_front)());

        let Some(person) = person else {
            return Reply::Refused(Refusal::NotOffered);
        };

        if self.has_given_up(&person.name) {
            return Reply::ReadsFingers(FingerNews::GivenUp);
        }

        let begun = (self.machine.reads_fingers)(&person.name)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .inspect_err(|error| {
                tracing::error!(
                    error = error as &dyn std::error::Error,
                    "no finger can be read"
                );
            });

        self.reading = begun.ok().and_then(|mut child| {
            Some(Reading {
                person,
                tells: child.stdout.take()?,
                child,
            })
        });
        Reply::ReadsFingers(FingerNews::Silent)
    }

    pub fn leaves_fingers(&mut self) {
        self.reading = None;
        self.matched = None;
    }

    pub fn leaves(&mut self) {
        self.leaves_fingers();
        self.asked.clear();
    }

    pub fn was_the_finger(&mut self, now: Instant) -> Result<Person, Refusal> {
        const LASTS: Duration = Duration::from_secs(30);

        let (person, at) = self.matched.take().ok_or(Refusal::NotProven)?;

        let is_still_so = now.saturating_duration_since(at) < LASTS
            && self.machine.offers(&person).by_a_finger
            && (self.machine.is_the_screen_in_front)();

        if is_still_so {
            Ok(person)
        } else {
            Err(Refusal::NotProven)
        }
    }

    pub fn is_known_by_the_password(&mut self, name: &str) {
        self.wrong_fingers.remove(name);
    }

    pub fn news_before(&mut self, the_screen_speaks: BorrowedFd<'_>) -> Option<FingerNews> {
        let reading = self.reading.as_mut()?;

        loop {
            let mut ready = [
                PollFd::from_borrowed_fd(the_screen_speaks, PollFlags::IN),
                PollFd::from_borrowed_fd(reading.tells.as_fd(), PollFlags::IN),
            ];

            match poll(&mut ready, None) {
                Ok(_) => {}
                Err(Errno::INTR) => continue,
                Err(_) => return None,
            }

            if !ready[0].revents().is_empty() {
                return None;
            }

            let mut letter = [0];

            let news = match read(reading.tells.as_fd(), &mut letter) {
                Ok(1) => FingerNews::of(letter[0]),
                Err(Errno::INTR) => continue,

                Ok(_) | Err(_) => {
                    self.reading = None;
                    return Some(FingerNews::Silent);
                }
            };

            if let Some(news) = news {
                return Some(self.hears(news));
            }
        }
    }

    fn hears(&mut self, news: FingerNews) -> FingerNews {
        let Some(reading) = &self.reading else {
            return FingerNews::Silent;
        };
        let person = reading.person.clone();

        match news {
            FingerNews::NotThatOne => {
                let wrong = self.wrong_fingers.entry(person.name.clone()).or_default();

                *wrong = wrong.saturating_add(1);

                if self.has_given_up(&person.name) {
                    self.reading = None;
                    return FingerNews::GivenUp;
                }
            }

            FingerNews::GivenUp => {
                self.wrong_fingers.insert(person.name, Self::MOST_WRONG);
                self.reading = None;
            }

            FingerNews::Matched => {
                self.matched = Some((person, Instant::now()));
                self.reading = None;
            }

            _ => {}
        }

        news
    }

    const MOST_WRONG: u32 = 5;

    fn has_given_up(&self, name: &str) -> bool {
        self.wrong_fingers
            .get(name)
            .is_some_and(|wrong| *wrong >= Self::MOST_WRONG)
    }
}

#[cfg(test)]
pub mod tests;
