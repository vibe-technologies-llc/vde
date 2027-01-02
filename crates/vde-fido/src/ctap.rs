use std::os::fd::{AsFd, BorrowedFd, OwnedFd};

use vde_core::Secret;
use vde_proof::{Signed, THE_LOCK};
use zeroize::Zeroizing;

use crate::{
    cbor::Value,
    error::{Error, Result},
    hid::{self, Line, Wait},
    pin::{self, Protocol, Shared},
};

pub const ES256: i64 = -7;
pub const AGREEMENT: i64 = -25;

pub const MAKE_CREDENTIAL: u8 = 0x01;
pub const GET_ASSERTION: u8 = 0x02;
pub const GET_INFO: u8 = 0x04;
pub const CLIENT_PIN: u8 = 0x06;
pub const RESET: u8 = 0x07;
pub const FINGERS: u8 = 0x09;
pub const CREDENTIALS: u8 = 0x0a;
pub const FINGERS_BEFORE: u8 = 0x40;
pub const CREDENTIALS_BEFORE: u8 = 0x41;

pub const PIN_TRIES: u64 = 1;
pub const KEY_AGREEMENT: u64 = 2;
pub const SET_PIN: u64 = 3;
pub const CHANGE_PIN: u64 = 4;
pub const TOKEN: u64 = 5;
pub const TOKEN_FOR: u64 = 9;

pub const TO_MAKE: u64 = 1;
pub const TO_ASSERT: u64 = 2;
pub const TO_CARE_FOR_CREDENTIALS: u64 = 4;
pub const TO_CARE_FOR_FINGERS: u64 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    NoCredentials,
    PinWrong,
    PinBlocked,
    PinBlockedUntilReplugged,
    PinNeeded,
    PinNotSet,
    OwnCheckWrong,
    OwnCheckBlocked,
    TimedOut,
    Denied,
    Cancelled,
    NotAllowed,
    NoneThere,
    Full,
    PinNotGoodEnough,
    Code(u8),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PinIs {
    Set,
    NotSet,
    #[default]
    NotKnownToIt,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Offers {
    Here,
    AsAPreview,
    #[default]
    NotAtAll,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Info {
    pub pin: PinIs,
    pub shortest_pin: u8,
    pub has_own_check: bool,
    pub always_checks: bool,
    pub protocol: Option<Protocol>,
    pub gives_tokens_for: bool,
    pub credentials: Offers,
    pub fingers: Offers,
}

#[derive(Clone, Copy, Debug)]
pub enum Proof<'a> {
    Touch,
    OwnCheck,
    Pin(&'a Secret),
}

#[derive(Debug)]
pub struct Key {
    line: Line,
    info: Info,
}

impl Status {
    const NAMED: [(u8, Self); 18] = [
        (0x2e, Self::NoCredentials),
        (0x31, Self::PinWrong),
        (0x32, Self::PinBlocked),
        (0x34, Self::PinBlockedUntilReplugged),
        (0x36, Self::PinNeeded),
        (0x35, Self::PinNotSet),
        (0x3f, Self::OwnCheckWrong),
        (0x3c, Self::OwnCheckBlocked),
        (0x2f, Self::TimedOut),
        (0x3a, Self::TimedOut),
        (0x27, Self::Denied),
        (0x2d, Self::Cancelled),
        (0x30, Self::NotAllowed),
        (0x2c, Self::NoneThere),
        (0x28, Self::Full),
        (0x17, Self::Full),
        (0x37, Self::PinNotGoodEnough),
        (0x33, Self::PinWrong),
    ];

    pub fn told(code: u8) -> Self {
        Self::NAMED
            .into_iter()
            .find(|(known, _)| *known == code)
            .map_or(Self::Code(code), |(_, status)| status)
    }

    pub fn code(self) -> u8 {
        match self {
            Self::Code(code) => code,
            named => Self::NAMED
                .into_iter()
                .find(|(_, status)| *status == named)
                .map_or(0x7f, |(code, _)| code),
        }
    }
}

impl Info {
    fn read(told: &Value) -> Self {
        const SHORTEST_PIN: u8 = 4;

        let option = |name| {
            told.at(4)
                .and_then(|options| options.named(name))
                .and_then(Value::truth)
        };
        let protocols: Vec<u64> = told
            .at(6)
            .map(|told| told.items().iter().filter_map(Value::unsigned).collect())
            .unwrap_or_else(|| vec![Protocol::One.number()]);
        let offers = |name, before| {
            if option(name).is_some() {
                Offers::Here
            } else if option(before).is_some() {
                Offers::AsAPreview
            } else {
                Offers::NotAtAll
            }
        };

        Self {
            pin: match option("clientPin") {
                Some(true) => PinIs::Set,
                Some(false) => PinIs::NotSet,
                None => PinIs::NotKnownToIt,
            },
            shortest_pin: told
                .at(13)
                .and_then(Value::unsigned)
                .and_then(|length| u8::try_from(length).ok())
                .unwrap_or_default()
                .max(SHORTEST_PIN),
            has_own_check: option("uv") == Some(true),
            always_checks: option("alwaysUv") == Some(true),
            protocol: protocols
                .into_iter()
                .filter_map(Protocol::of)
                .reduce(|best, next| if next == Protocol::Two { next } else { best }),
            gives_tokens_for: option("pinUvAuthToken") == Some(true),
            credentials: match option("credMgmt") {
                Some(false) => Offers::NotAtAll,
                _ => offers("credMgmt", "credentialMgmtPreview"),
            },
            fingers: offers("bioEnroll", "userVerificationMgmtPreview"),
        }
    }
}

impl Key {
    pub fn opened(device: OwnedFd, wait: &mut Wait<'_>) -> Result<Self> {
        let mut key = Self {
            line: Line::opened(device, wait)?,
            info: Info::default(),
        };

        key.reads_itself(wait)?;
        Ok(key)
    }

    pub fn reads_itself(&mut self, wait: &mut Wait<'_>) -> Result<Info> {
        let told = self.asks(GET_INFO, None, wait)?;

        self.info = Info::read(&told);
        Ok(self.info)
    }

    pub const fn info(&self) -> Info {
        self.info
    }

    pub fn is_gone(&self) -> bool {
        self.line.is_gone()
    }

    pub fn pin_tries(&mut self, wait: &mut Wait<'_>) -> Result<u8> {
        let asked = self.of_the_pin(PIN_TRIES, Vec::new())?;
        let told = self.asks(CLIENT_PIN, Some(asked), wait)?;

        told.at(3)
            .and_then(Value::unsigned)
            .and_then(|tries| u8::try_from(tries).ok())
            .ok_or(Error::Missing {
                what: "how many tries are left",
            })
    }

    pub fn asserted(
        &mut self,
        credential: &[u8],
        challenge: &[u8],
        proof: Option<Proof<'_>>,
        wait: &mut Wait<'_>,
    ) -> Result<Signed> {
        let is_touched = proof.is_some();
        let mut options = vec![(Value::text("up"), Value::Bool(is_touched))];
        let mut asked = vec![
            (Value::Unsigned(1), Value::text(THE_LOCK)),
            (Value::Unsigned(2), Value::Bytes(challenge.to_vec())),
            (
                Value::Unsigned(3),
                Value::Array(vec![descriptor(credential)]),
            ),
        ];
        let mut proven = Vec::new();

        match proof {
            Some(Proof::Pin(pin)) => {
                let (protocol, token) = self.token(pin, (TO_ASSERT, Some(THE_LOCK)), wait)?;

                proven.push((
                    Value::Unsigned(6),
                    Value::Bytes(protocol.proves(&token, challenge)),
                ));
                proven.push((Value::Unsigned(7), Value::Unsigned(protocol.number())));
            }

            Some(Proof::OwnCheck) => options.push((Value::text("uv"), Value::Bool(true))),
            Some(Proof::Touch) | None => {}
        }

        asked.push((Value::Unsigned(5), Value::Map(options)));
        asked.append(&mut proven);

        let told = self.asks(GET_ASSERTION, Some(Value::Map(asked)), wait)?;
        let bytes = |at, what| {
            told.at(at)
                .and_then(Value::bytes)
                .map(<[u8]>::to_vec)
                .ok_or(Error::Missing { what })
        };

        Ok(Signed {
            credential: told
                .at(1)
                .and_then(|credential| credential.named("id"))
                .and_then(Value::bytes)
                .map(<[u8]>::to_vec),
            data: bytes(2, "what it saw")?,
            signature: bytes(3, "its signature")?,
        })
    }

    pub fn holds(&mut self, credential: &[u8], wait: &mut Wait<'_>) -> Result<bool> {
        match self.asserted(credential, &[0; pin::LONG], None, wait) {
            Ok(_) | Err(Error::Said(Status::PinNeeded)) => Ok(true),
            Err(Error::Said(Status::NoCredentials)) => Ok(false),
            Err(error) => Err(error),
        }
    }

    pub fn made(
        &mut self,
        person: &str,
        challenge: &[u8],
        proof: Proof<'_>,
        wait: &mut Wait<'_>,
    ) -> Result<Vec<u8>> {
        let text = |name: &str, value: &str| (Value::text(name), Value::text(value));
        let mut options = vec![(Value::text("rk"), Value::Bool(false))];
        let mut asked = vec![
            (Value::Unsigned(1), Value::Bytes(challenge.to_vec())),
            (
                Value::Unsigned(2),
                Value::Map(vec![text("id", THE_LOCK), text("name", "VDE")]),
            ),
            (
                Value::Unsigned(3),
                Value::Map(vec![
                    (Value::text("id"), Value::Bytes(pin::drawn()?.to_vec())),
                    text("name", person),
                    text("displayName", person),
                ]),
            ),
            (
                Value::Unsigned(4),
                Value::Array(vec![Value::Map(vec![
                    (Value::text("alg"), Value::signed(ES256)),
                    text("type", "public-key"),
                ])]),
            ),
        ];
        let mut proven = Vec::new();

        match proof {
            Proof::Pin(pin) => {
                let (protocol, token) = self.token(pin, (TO_MAKE, Some(THE_LOCK)), wait)?;

                proven.push((
                    Value::Unsigned(8),
                    Value::Bytes(protocol.proves(&token, challenge)),
                ));
                proven.push((Value::Unsigned(9), Value::Unsigned(protocol.number())));
            }

            Proof::OwnCheck => options.push((Value::text("uv"), Value::Bool(true))),
            Proof::Touch => {}
        }

        asked.push((Value::Unsigned(7), Value::Map(options)));
        asked.append(&mut proven);

        let told = self.asks(MAKE_CREDENTIAL, Some(Value::Map(asked)), wait)?;

        told.at(2)
            .and_then(Value::bytes)
            .map(<[u8]>::to_vec)
            .ok_or(Error::Missing {
                what: "what it saw",
            })
    }

    pub(crate) fn of_the_pin(&self, asked: u64, more: Vec<(Value, Value)>) -> Result<Value> {
        let protocol = self.info.protocol.ok_or(Error::NoPinProtocol)?;
        let mut parts = vec![
            (Value::Unsigned(1), Value::Unsigned(protocol.number())),
            (Value::Unsigned(2), Value::Unsigned(asked)),
        ];

        parts.extend(more);
        Ok(Value::Map(parts))
    }

    pub(crate) fn agrees(
        &mut self,
        wait: &mut Wait<'_>,
    ) -> Result<(Protocol, Shared, (Value, Value))> {
        let protocol = self.info.protocol.ok_or(Error::NoPinProtocol)?;
        let asked = self.of_the_pin(KEY_AGREEMENT, Vec::new())?;
        let told = self.asks(CLIENT_PIN, Some(asked), wait)?;
        let theirs = told
            .at(1)
            .and_then(pin::point_offered)
            .ok_or(Error::Missing {
                what: "its half of the secret",
            })?;

        let (shared, ours) = Shared::agreed(protocol, &theirs)?;

        Ok((
            protocol,
            shared,
            (Value::Unsigned(3), pin::offered(&ours, AGREEMENT)),
        ))
    }

    pub(crate) fn token(
        &mut self,
        pin: &Secret,
        (to, at): (u64, Option<&str>),
        wait: &mut Wait<'_>,
    ) -> Result<(Protocol, Zeroizing<Vec<u8>>)> {
        let hashed = pin::pin_hashed(pin)?;
        let (protocol, shared, ours) = self.agrees(wait)?;

        let mut more = vec![
            ours,
            (
                Value::Unsigned(6),
                Value::Bytes(shared.sealed(hashed.as_slice())?),
            ),
        ];

        let which = if self.info.gives_tokens_for && to != 0 {
            more.push((Value::Unsigned(9), Value::Unsigned(to)));
            more.extend(at.map(|at| (Value::Unsigned(10), Value::text(at))));
            TOKEN_FOR
        } else {
            TOKEN
        };
        let asked = self.of_the_pin(which, more)?;
        let told = self.asks(CLIENT_PIN, Some(asked), wait)?;
        let sealed = told
            .at(2)
            .and_then(Value::bytes)
            .ok_or(Error::Missing { what: "its token" })?;

        Ok((protocol, shared.opened(sealed)?))
    }

    pub(crate) fn asks(
        &mut self,
        command: u8,
        parameters: Option<Value>,
        wait: &mut Wait<'_>,
    ) -> Result<Value> {
        let mut asked = vec![command];

        asked.extend(parameters.iter().flat_map(Value::encoded));

        let told = self.line.call(hid::CBOR, &asked, wait)?;

        answered(&told)
    }
}

impl AsFd for Key {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.line.as_fd()
    }
}

fn answered(told: &[u8]) -> Result<Value> {
    let (status, rest) = told
        .split_first()
        .ok_or(Error::Missing { what: "its answer" })?;

    if *status != 0 {
        return Err(Error::Said(Status::told(*status)));
    }

    if rest.is_empty() {
        return Ok(Value::Null);
    }

    Ok(Value::decoded(rest)?.0)
}

pub(crate) fn descriptor(credential: &[u8]) -> Value {
    Value::Map(vec![
        (Value::text("id"), Value::Bytes(credential.to_vec())),
        (Value::text("type"), Value::text("public-key")),
    ])
}

#[cfg(test)]
mod tests {
    use super::{Info, Offers, PinIs, Status, answered};
    use crate::{cbor::Value, error::Error, pin::Protocol};

    #[test]
    fn what_a_key_says_of_itself_is_read_and_what_it_leaves_out_is_taken_as_not_there() {
        let option = |name: &str, is_on| (Value::text(name), Value::Bool(is_on));
        let told = Value::Map(vec![
            (
                Value::Unsigned(4),
                Value::Map(vec![
                    option("clientPin", true),
                    option("uv", false),
                    option("pinUvAuthToken", true),
                ]),
            ),
            (
                Value::Unsigned(6),
                Value::Array(vec![Value::Unsigned(1), Value::Unsigned(2)]),
            ),
        ]);

        let info = Info::read(&told);

        assert_eq!(info.pin, PinIs::Set);
        assert_eq!(info.protocol, Some(Protocol::Two));
        assert!(!info.has_own_check && !info.always_checks && info.gives_tokens_for);
        assert_eq!(
            (info.credentials, info.fingers, info.shortest_pin),
            (Offers::NotAtAll, Offers::NotAtAll, 4)
        );

        let bare = Info::read(&Value::Null);

        assert_eq!(bare.pin, PinIs::NotKnownToIt);
        assert_eq!(bare.protocol, Some(Protocol::One));
    }

    #[test]
    fn what_can_be_cared_for_on_a_key_is_told_apart_from_what_only_a_preview_did() {
        let told = |options: &[(&str, bool)]| {
            Info::read(&Value::Map(vec![
                (
                    Value::Unsigned(1),
                    Value::Array(vec![Value::text("FIDO_2_0"), Value::text("FIDO_2_1")]),
                ),
                (
                    Value::Unsigned(4),
                    Value::Map(
                        options
                            .iter()
                            .map(|(name, is_on)| (Value::text(name), Value::Bool(*is_on)))
                            .collect(),
                    ),
                ),
                (Value::Unsigned(13), Value::Unsigned(6)),
            ]))
        };

        let newer = told(&[("credMgmt", true), ("bioEnroll", false)]);
        let older = told(&[
            ("credentialMgmtPreview", true),
            ("userVerificationMgmtPreview", true),
        ]);

        assert_eq!(
            (newer.credentials, newer.fingers),
            (Offers::Here, Offers::Here)
        );
        assert_eq!(newer.shortest_pin, 6);
        assert_eq!(
            (older.credentials, older.fingers),
            (Offers::AsAPreview, Offers::AsAPreview)
        );
    }

    #[test]
    fn a_status_keeps_its_code_and_one_without_a_name_keeps_it_too() {
        for code in 1..=u8::MAX {
            let status = Status::told(code);

            assert_eq!(Status::told(status.code()), status, "{code}");
        }

        assert_eq!(Status::told(0x2e), Status::NoCredentials);
        assert_eq!(Status::told(0x11), Status::Code(0x11));
    }

    #[test]
    fn an_empty_or_refusing_or_broken_answer_is_an_error() {
        assert!(matches!(answered(&[]), Err(Error::Missing { .. })));
        assert!(matches!(
            answered(&[0x31, 0xff]),
            Err(Error::Said(Status::PinWrong))
        ));
        assert!(matches!(answered(&[0, 0xbb]), Err(Error::Broken(_))));
        assert_eq!(answered(&[0]).unwrap(), Value::Null);
    }
}
