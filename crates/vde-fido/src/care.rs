use std::collections::HashSet;

use vde_core::Secret;
use zeroize::Zeroizing;

use crate::{
    cbor::Value,
    ctap::{
        CHANGE_PIN, CLIENT_PIN, CREDENTIALS, CREDENTIALS_BEFORE, FINGERS, FINGERS_BEFORE, Key,
        Offers, RESET, SET_PIN, Status, TO_CARE_FOR_CREDENTIALS, TO_CARE_FOR_FINGERS, descriptor,
    },
    error::{Error, Result},
    hid::Wait,
    pin::{self, Protocol},
};

pub const ROOM: u64 = 1;
pub const FIRST_SITE: u64 = 2;
pub const NEXT_SITE: u64 = 3;
pub const FIRST_PASSKEY: u64 = 4;
pub const NEXT_PASSKEY: u64 = 5;
pub const FORGET_PASSKEY: u64 = 6;

pub const A_FINGERPRINT: u64 = 1;
pub const FIRST_SAMPLE: u64 = 1;
pub const NEXT_SAMPLE: u64 = 2;
pub const STOP_SAMPLING: u64 = 3;
pub const LIST_PRINTS: u64 = 4;
pub const NAME_PRINT: u64 = 5;
pub const FORGET_PRINT: u64 = 6;

const LONGEST_SAID: usize = 120;

pub struct Care {
    protocol: Protocol,
    token: Zeroizing<Vec<u8>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Passkey {
    pub credential: Vec<u8>,
    pub site: String,
    pub account: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Room {
    pub used: u64,
    pub left: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Print {
    pub id: Vec<u8>,
    pub name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sample {
    Good,
    TooFast,
    TooShort,
    NotCentred,
    Unread,
    KnownAlready,
    NobodyThere,
}

impl Sample {
    fn told(code: u64) -> Self {
        match code {
            0x00 => Self::Good,
            0x01..=0x04 | 0x08 => Self::NotCentred,
            0x05 => Self::TooFast,
            0x09 => Self::TooShort,
            0x0b => Self::KnownAlready,
            0x0d | 0x0e => Self::NobodyThere,
            _ => Self::Unread,
        }
    }
}

impl Care {
    fn proves(&self, message: &[u8]) -> [Value; 2] {
        [
            Value::Unsigned(self.protocol.number()),
            Value::Bytes(self.protocol.proves(&self.token, message)),
        ]
    }
}

impl Key {
    pub fn is_given_a_pin(&mut self, pin: &Secret, wait: &mut Wait<'_>) -> Result<()> {
        let padded = pin::new_pin_padded(pin, usize::from(self.info().shortest_pin))?;
        let (_, shared, ours) = self.agrees(wait)?;

        let sealed = shared.sealed(padded.as_slice())?;
        let proof = shared.proves(&sealed);

        let asked = self.of_the_pin(
            SET_PIN,
            vec![
                ours,
                (Value::Unsigned(4), Value::Bytes(proof)),
                (Value::Unsigned(5), Value::Bytes(sealed)),
            ],
        )?;

        self.asks(CLIENT_PIN, Some(asked), wait)?;
        self.reads_itself(wait)?;
        Ok(())
    }

    pub fn changes_its_pin(
        &mut self,
        former: &Secret,
        pin: &Secret,
        wait: &mut Wait<'_>,
    ) -> Result<()> {
        let padded = pin::new_pin_padded(pin, usize::from(self.info().shortest_pin))?;
        let hashed = pin::pin_hashed(former)?;
        let (_, shared, ours) = self.agrees(wait)?;

        let (sealed, sealed_former) = (
            shared.sealed(padded.as_slice())?,
            shared.sealed(hashed.as_slice())?,
        );

        let proof = shared.proves(&[sealed.as_slice(), &sealed_former].concat());

        let asked = self.of_the_pin(
            CHANGE_PIN,
            vec![
                ours,
                (Value::Unsigned(4), Value::Bytes(proof)),
                (Value::Unsigned(5), Value::Bytes(sealed)),
                (Value::Unsigned(6), Value::Bytes(sealed_former)),
            ],
        )?;

        self.asks(CLIENT_PIN, Some(asked), wait)?;
        Ok(())
    }

    pub fn is_cared_for_by(&mut self, pin: &Secret, wait: &mut Wait<'_>) -> Result<Care> {
        let info = self.info();
        let of_credentials = match info.credentials {
            Offers::Here => TO_CARE_FOR_CREDENTIALS,
            Offers::AsAPreview | Offers::NotAtAll => 0,
        };
        let of_fingers = match info.fingers {
            Offers::Here => TO_CARE_FOR_FINGERS,
            Offers::AsAPreview | Offers::NotAtAll => 0,
        };

        let (protocol, token) = self.token(pin, (of_credentials | of_fingers, None), wait)?;

        Ok(Care { protocol, token })
    }

    pub fn room(&mut self, care: &Care, wait: &mut Wait<'_>) -> Result<Room> {
        let told = self.asks_of_credentials(ROOM, None, Some(care), wait)?;
        let many = |at| told.at(at).and_then(Value::unsigned).unwrap_or_default();

        Ok(Room {
            used: many(1),
            left: many(2),
        })
    }

    pub fn passkeys(&mut self, care: &Care, wait: &mut Wait<'_>) -> Result<Vec<Passkey>> {
        let mut passkeys = Vec::new();

        for (site, hash) in self.sites(care, wait)? {
            let which = Value::Map(vec![(Value::Unsigned(1), Value::Bytes(hash))]);

            let found = self.walked((FIRST_PASSKEY, Some(which)), NEXT_PASSKEY, 9, care, wait)?;

            passkeys.extend(found.iter().filter_map(|told| {
                let account = told.at(6)?;
                let named = ["displayName", "name"]
                    .into_iter()
                    .filter_map(|name| account.named(name)?.words())
                    .map(shown)
                    .find(|name| !name.is_empty());

                Some(Passkey {
                    credential: told.at(7)?.named("id")?.bytes()?.to_vec(),
                    site: site.clone(),
                    account: named.unwrap_or_default(),
                })
            }));
        }

        Ok(passkeys)
    }

    pub fn forgets_the_passkey(
        &mut self,
        credential: &[u8],
        care: &Care,
        wait: &mut Wait<'_>,
    ) -> Result<()> {
        let which = Value::Map(vec![(Value::Unsigned(2), descriptor(credential))]);

        self.asks_of_credentials(FORGET_PASSKEY, Some(which), Some(care), wait)?;
        Ok(())
    }

    pub fn prints(&mut self, care: &Care, wait: &mut Wait<'_>) -> Result<Vec<Print>> {
        let told = match self.asks_of_fingers(LIST_PRINTS, None, Some(care), wait) {
            Err(Error::Said(Status::NoneThere)) => return Ok(Vec::new()),
            told => told?,
        };

        Ok(told
            .at(7)
            .map(Value::items)
            .unwrap_or_default()
            .iter()
            .filter_map(|print| {
                Some(Print {
                    id: print.at(1)?.bytes()?.to_vec(),
                    name: print
                        .at(2)
                        .and_then(Value::words)
                        .map(shown)
                        .unwrap_or_default(),
                })
            })
            .collect())
    }

    pub fn takes_a_print(
        &mut self,
        care: &Care,
        told: &mut dyn FnMut(Sample, u64),
        wait: &mut Wait<'_>,
    ) -> Result<Vec<u8>> {
        const MOST_SAMPLES: usize = 60;

        let sampled = |answer: &Value| {
            let code = answer.at(5).and_then(Value::unsigned);
            let left = answer.at(6).and_then(Value::unsigned);

            code.zip(left).ok_or(Error::Missing {
                what: "how the finger was read",
            })
        };
        let first = self.asks_of_fingers(FIRST_SAMPLE, None, Some(care), wait)?;
        let id = first
            .at(4)
            .and_then(Value::bytes)
            .map(<[u8]>::to_vec)
            .ok_or(Error::Missing {
                what: "the name of the finger",
            })?;

        let (code, mut left) = sampled(&first)?;

        told(Sample::told(code), left);

        for _ in 0..MOST_SAMPLES {
            if left == 0 {
                return Ok(id);
            }

            let which = Value::Map(vec![(Value::Unsigned(1), Value::Bytes(id.clone()))]);
            let next = self.asks_of_fingers(NEXT_SAMPLE, Some(which), Some(care), wait);

            let (code, fewer) = match next {
                Ok(next) => sampled(&next)?,

                Err(error) => {
                    self.stops_sampling(wait);
                    return Err(error);
                }
            };

            left = fewer;
            told(Sample::told(code), left);
        }

        self.stops_sampling(wait);
        Err(Error::NoAnswerInTime)
    }

    fn stops_sampling(&mut self, wait: &mut Wait<'_>) {
        let _ = self.asks_of_fingers(STOP_SAMPLING, None, None, wait);
    }

    pub fn names_the_print(
        &mut self,
        id: &[u8],
        name: &str,
        care: &Care,
        wait: &mut Wait<'_>,
    ) -> Result<()> {
        let which = Value::Map(vec![
            (Value::Unsigned(1), Value::Bytes(id.to_vec())),
            (Value::Unsigned(2), Value::text(name)),
        ]);

        self.asks_of_fingers(NAME_PRINT, Some(which), Some(care), wait)?;
        Ok(())
    }

    pub fn forgets_the_print(&mut self, id: &[u8], care: &Care, wait: &mut Wait<'_>) -> Result<()> {
        let which = Value::Map(vec![(Value::Unsigned(1), Value::Bytes(id.to_vec()))]);

        self.asks_of_fingers(FORGET_PRINT, Some(which), Some(care), wait)?;
        Ok(())
    }

    pub fn is_emptied(&mut self, wait: &mut Wait<'_>) -> Result<()> {
        self.asks(RESET, None, wait)?;
        Ok(())
    }

    fn sites(&mut self, care: &Care, wait: &mut Wait<'_>) -> Result<Vec<(String, Vec<u8>)>> {
        let found = self.walked((FIRST_SITE, None), NEXT_SITE, 5, care, wait)?;

        let mut known = HashSet::new();

        Ok(found
            .iter()
            .filter_map(|told| {
                let hash = told.at(4)?.bytes()?.to_vec();
                let site = told.at(3)?.named("id")?.words().map(shown)?;

                known.insert(hash.clone()).then_some((site, hash))
            })
            .collect())
    }

    fn walked(
        &mut self,
        (first, which): (u64, Option<Value>),
        next: u64,
        counted_at: i64,
        care: &Care,
        wait: &mut Wait<'_>,
    ) -> Result<Vec<Value>> {
        const MOST: u64 = 1000;

        let begun = match self.asks_of_credentials(first, which, Some(care), wait) {
            Err(Error::Said(Status::NoCredentials)) => return Ok(Vec::new()),
            begun => begun?,
        };
        let many = begun
            .at(counted_at)
            .and_then(Value::unsigned)
            .unwrap_or(1)
            .min(MOST);

        if many == 0 {
            return Ok(Vec::new());
        }

        let mut found = vec![begun];

        for _ in 1..many {
            found.push(self.asks_of_credentials(next, None, None, wait)?);
        }

        Ok(found)
    }

    fn asks_of_credentials(
        &mut self,
        which: u64,
        more: Option<Value>,
        care: Option<&Care>,
        wait: &mut Wait<'_>,
    ) -> Result<Value> {
        let command = match self.info().credentials {
            Offers::Here => CREDENTIALS,
            Offers::AsAPreview => CREDENTIALS_BEFORE,
            Offers::NotAtAll => return Err(Error::NotOffered),
        };
        let proven = [
            vec![which as u8],
            more.iter().flat_map(Value::encoded).collect(),
        ]
        .concat();

        let asked = [(1, Some(Value::Unsigned(which))), (2, more)]
            .into_iter()
            .chain(proof_at(3, care, &proven))
            .filter_map(|(at, value)| Some((Value::Unsigned(at), value?)))
            .collect();

        self.asks(command, Some(Value::Map(asked)), wait)
    }

    fn asks_of_fingers(
        &mut self,
        which: u64,
        more: Option<Value>,
        care: Option<&Care>,
        wait: &mut Wait<'_>,
    ) -> Result<Value> {
        let command = match self.info().fingers {
            Offers::Here => FINGERS,
            Offers::AsAPreview => FINGERS_BEFORE,
            Offers::NotAtAll => return Err(Error::NotOffered),
        };
        let proven = [
            vec![A_FINGERPRINT as u8, which as u8],
            more.iter().flat_map(Value::encoded).collect(),
        ]
        .concat();

        let asked = [
            (1, Some(Value::Unsigned(A_FINGERPRINT))),
            (2, Some(Value::Unsigned(which))),
            (3, more),
        ]
        .into_iter()
        .chain(proof_at(4, care, &proven))
        .filter_map(|(at, value)| Some((Value::Unsigned(at), value?)))
        .collect();

        self.asks(command, Some(Value::Map(asked)), wait)
    }
}

fn proof_at(first: u64, care: Option<&Care>, message: &[u8]) -> [(u64, Option<Value>); 2] {
    match care.map(|care| care.proves(message)) {
        Some([protocol, proof]) => [(first, Some(protocol)), (first + 1, Some(proof))],
        None => [(first, None), (first + 1, None)],
    }
}

fn shown(said: &str) -> String {
    let is_turning = |letter: char| matches!(letter, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');

    said.chars()
        .filter(|letter| !letter.is_control() && !is_turning(*letter))
        .take(LONGEST_SAID)
        .collect::<String>()
        .trim()
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::{Sample, shown};

    #[test]
    fn what_a_site_calls_itself_cannot_turn_or_break_the_line() {
        assert_eq!(shown(" mail\u{202e}.example\n "), "mail.example");
        assert_eq!(shown(&"a".repeat(500)).len(), 120);
    }

    #[test]
    fn a_sample_that_is_not_known_is_one_that_was_not_read() {
        assert_eq!(Sample::told(0), Sample::Good);
        assert_eq!(Sample::told(0x63), Sample::Unread);
    }
}
