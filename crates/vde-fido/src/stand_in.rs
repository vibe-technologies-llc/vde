use std::{
    os::fd::OwnedFd,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use p256::{
    PublicKey, SecretKey,
    ecdsa::{DerSignature, SigningKey, signature::hazmat::PrehashSigner},
};
use parking_lot::{Condvar, Mutex};
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    fs::{OFlags, fcntl_setfl},
    io::{Errno, read, write},
    net::{AddressFamily, SocketFlags, SocketType, socketpair},
};
use sha2::{Digest, Sha256};
use vde_core::Secret;
use vde_proof::{THE_LOCK, TOUCHED, VERIFIED, WITH_A_CREDENTIAL};

use crate::{
    care::{
        FIRST_PASSKEY, FIRST_SAMPLE, FIRST_SITE, FORGET_PASSKEY, FORGET_PRINT, LIST_PRINTS,
        NAME_PRINT, NEXT_PASSKEY, NEXT_SAMPLE, NEXT_SITE, ROOM, STOP_SAMPLING,
    },
    cbor::Value,
    ctap::{
        AGREEMENT, CHANGE_PIN, CLIENT_PIN, CREDENTIALS, ES256, FINGERS, GET_ASSERTION, GET_INFO,
        KEY_AGREEMENT, MAKE_CREDENTIAL, PIN_TRIES, RESET, SET_PIN, Status, TO_ASSERT,
        TO_CARE_FOR_CREDENTIALS, TO_CARE_FOR_FINGERS, TO_MAKE, TOKEN, TOKEN_FOR,
    },
    hid::{self, CANCEL, CBOR, FAILED, INIT, KEEPALIVE, Message, REPORT},
    pin::{self, Protocol, Shared},
};

const CHANNEL: [u8; 4] = [0, 0, 0, 7];
const BEAT: Duration = Duration::from_millis(10);
const TRIES: u8 = 8;
const IN_A_ROW: u8 = 3;
const SOON: Duration = Duration::from_secs(20);
const SAMPLES: u64 = 3;
const PASSKEYS_AT_MOST: u64 = 25;
const PRINTS_AT_MOST: usize = 5;

#[derive(Clone, Copy, Debug)]
pub struct Make {
    pub pin: Option<&'static str>,
    pub has_finger: bool,
    pub has_a_reader: bool,
    pub keeps_passkeys: bool,
    pub is_newer: bool,
    pub protocols: &'static [u64],
    pub counts: bool,
    pub is_too_old: bool,
    pub patience: Duration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lie {
    SignsWithAnotherKey,
    SawNobody,
    DoesNotKnowWho,
    AnswersForAnotherPlace,
    CountsNoFurther,
    SaysNoise,
    AnnouncesTooMuch,
    GoesAway,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asked {
    Info,
    PinTries,
    Agreement,
    Token,
    ToMake,
    ToAssert { is_to_be_touched: bool },
    ToBeEmptied,
    ToSample,
    ToStop,
}

struct Credential {
    id: Vec<u8>,
    key: SigningKey,
    count: u32,
}

struct Stored {
    site: String,
    account: String,
    id: Vec<u8>,
}

struct State {
    made: Make,
    pin: Option<String>,
    credentials: Vec<Credential>,
    passkeys: Vec<Stored>,
    prints: Vec<(Vec<u8>, String)>,
    sampled: Option<(Vec<u8>, u64)>,
    ahead: Vec<Value>,
    allowed: u64,
    powered: Instant,
    agreement: Option<SecretKey>,
    token: Vec<u8>,
    tries: u8,
    wrong_in_a_row: u8,
    touches: u32,
    touches_by_itself: bool,
    wrong_fingers: u32,
    lie: Option<Lie>,
    plugged: u64,
    asked: Vec<Asked>,
}

#[derive(Default)]
struct Shard {
    state: Mutex<Option<State>>,
    changed: Condvar,
}

#[derive(Clone, Default)]
pub struct SoftKey(Arc<Shard>);

struct Served {
    key: SoftKey,
    end: OwnedFd,
    plugged: u64,
}

impl Default for Make {
    fn default() -> Self {
        Self {
            pin: None,
            has_finger: false,
            has_a_reader: false,
            keeps_passkeys: false,
            is_newer: true,
            protocols: &[2, 1],
            counts: true,
            is_too_old: false,
            patience: SOON,
        }
    }
}

impl SoftKey {
    pub fn new(made: Make) -> Self {
        let key = Self::default();

        *key.0.state.lock() = Some(State {
            made,
            pin: made.pin.map(str::to_owned),
            credentials: Vec::new(),
            passkeys: Vec::new(),
            prints: if made.has_finger && made.has_a_reader {
                vec![(vec![1], "First".to_owned())]
            } else {
                Vec::new()
            },
            sampled: None,
            ahead: Vec::new(),
            allowed: 0,
            powered: Instant::now(),
            agreement: None,
            token: Vec::new(),
            tries: TRIES,
            wrong_in_a_row: 0,
            touches: 0,
            touches_by_itself: false,
            wrong_fingers: 0,
            lie: None,
            plugged: 0,
            asked: Vec::new(),
        });
        key
    }

    pub fn plugged_in(&self) -> OwnedFd {
        let (host, end) = socketpair(
            AddressFamily::UNIX,
            SocketType::SEQPACKET,
            SocketFlags::CLOEXEC,
            None,
        )
        .expect("a pair of sockets");

        for side in [&host, &end] {
            fcntl_setfl(side, OFlags::NONBLOCK).expect("a socket that does not wait");
        }

        let plugged = self.with(|state| {
            state.wrong_in_a_row = 0;
            state.token.clear();
            state.plugged
        });
        let served = Served {
            key: self.clone(),
            end,
            plugged,
        };

        thread::spawn(move || served.serve());
        host
    }

    pub fn is_pulled_out(&self) {
        self.with(|state| {
            state.plugged += 1;
            state.powered = Instant::now();
        });
    }

    pub fn has_been_plugged_in_for_long(&self) {
        const LONG_AGO: Duration = Duration::from_secs(60);

        self.with(|state| {
            state.powered = Instant::now()
                .checked_sub(LONG_AGO)
                .expect("a computer that has run for a minute");
        });
    }

    pub fn keeps(&self, site: &str, account: &str) {
        self.with(|state| {
            state.passkeys.push(Stored {
                site: site.to_owned(),
                account: account.to_owned(),
                id: pin::drawn().expect("chance").to_vec(),
            });
        });
    }

    pub fn accounts(&self) -> Vec<(String, String)> {
        self.with(|state| {
            state
                .passkeys
                .iter()
                .map(|kept| (kept.site.clone(), kept.account.clone()))
                .collect()
        })
    }

    pub fn names_of_prints(&self) -> Vec<String> {
        self.with(|state| state.prints.iter().map(|(_, name)| name.clone()).collect())
    }

    pub fn is_given_the_pin(&self, pin: &str) {
        self.with(|state| state.pin = Some(pin.to_owned()));
    }

    pub fn is_opened_by(&self, pin: &str) -> bool {
        self.with(|state| state.pin.as_deref() == Some(pin))
    }

    pub fn is_touched(&self) {
        self.with(|state| state.touches += 1);
    }

    pub fn is_touched_whenever_asked(&self) {
        self.with(|state| state.touches_by_itself = true);
    }

    pub fn reads_the_next_fingers_wrong(&self, how_many: u32) {
        self.with(|state| state.wrong_fingers = how_many);
    }

    pub fn lies(&self, lie: Option<Lie>) {
        self.with(|state| state.lie = lie);
    }

    pub fn tries_left(&self) -> u8 {
        self.with(|state| state.tries)
    }

    pub fn count(&self, credential: &[u8]) -> Option<u32> {
        self.with(|state| {
            state
                .credentials
                .iter()
                .find(|known| known.id == credential)
                .map(|known| known.count)
        })
    }

    pub fn asked(&self) -> Vec<Asked> {
        self.with(|state| state.asked.clone())
    }

    pub fn waits_to_be_asked(&self, wanted: Asked, times: usize) {
        let until = Instant::now() + SOON;
        let mut state = self.0.state.lock();

        loop {
            let so_far = state.as_ref().map_or(0, |state| {
                state.asked.iter().filter(|asked| **asked == wanted).count()
            });

            if so_far >= times {
                return;
            }

            assert!(
                !self.0.changed.wait_until(&mut state, until).timed_out(),
                "never asked {wanted:?} {times} times, only {:?}",
                state.as_ref().map(|state| &state.asked)
            );
        }
    }

    fn with<T>(&self, done: impl FnOnce(&mut State) -> T) -> T {
        let told = done(self.0.state.lock().as_mut().expect("a key that was made"));

        self.0.changed.notify_all();
        told
    }
}

impl Served {
    fn is_here(&self) -> bool {
        self.key.with(|state| state.plugged) == self.plugged
    }

    fn report(&self) -> Option<[u8; REPORT]> {
        while self.is_here() {
            let beat = Timespec::try_from(BEAT).ok();
            let _ = poll(&mut [PollFd::new(&self.end, PollFlags::IN)], beat.as_ref());
            let mut numbered = [0; REPORT + 1];

            match read(&self.end, &mut numbered) {
                Ok(0) => return None,

                Ok(_) => {
                    let mut report = [0; REPORT];

                    report.copy_from_slice(&numbered[1..]);
                    return Some(report);
                }

                Err(Errno::AGAIN | Errno::INTR) => {}
                Err(_) => return None,
            }
        }

        None
    }

    fn says(&self, channel: [u8; 4], command: u8, said: &[u8]) {
        for report in hid::reports(channel, command, said).expect("an answer that fits") {
            let _ = write(&self.end, &report);
        }
    }

    fn serve(self) {
        loop {
            let mut channel = [0; 4];

            let mut reports = std::iter::from_fn(|| {
                let report = self.report()?;

                channel.copy_from_slice(&report[..4]);
                Some(report)
            });

            let Ok(Some(message)) = hid::gathered(&mut reports) else {
                return;
            };

            if !self.answers(channel, message) {
                return;
            }
        }
    }

    fn answers(&self, channel: [u8; 4], message: Message) -> bool {
        match message.command {
            INIT => {
                const VERSION_AND_RELEASE: [u8; 4] = [2, 1, 0, 0];
                const SPEAKS_CBOR: u8 = 0x04;

                let is_too_old = self.key.with(|state| state.made.is_too_old);
                let mut told = message.said;

                told.extend(CHANNEL);
                told.extend(VERSION_AND_RELEASE);
                told.push(if is_too_old { 0 } else { SPEAKS_CBOR });
                self.says(channel, INIT, &told);
            }

            CBOR if channel == CHANNEL => return self.answers_cbor(&message.said),
            CANCEL => {}
            _ => self.says(channel, FAILED, &[1]),
        }

        true
    }

    fn answers_cbor(&self, asked: &[u8]) -> bool {
        let Some((&command, rest)) = asked.split_first() else {
            return true;
        };
        let parameters = Value::decoded(rest).map_or(Value::Null, |(value, _)| value);

        let is_to_be_touched = command == GET_ASSERTION
            && parameters
                .at(5)
                .and_then(|options| options.named("up"))
                .and_then(Value::truth)
                != Some(false);
        let lie = self
            .key
            .with(|state| state.lie)
            .filter(|_| is_to_be_touched);

        match lie {
            Some(Lie::GoesAway) => return false,

            Some(Lie::SaysNoise) => {
                self.says(CHANNEL, CBOR, &[0, 0xbb, 0xff, 0xff, 0x13]);
                return true;
            }

            Some(Lie::AnnouncesTooMuch) => {
                let mut report = [0; REPORT];

                report[..4].copy_from_slice(&CHANNEL);
                report[4] = 0x80 | CBOR;
                report[5..7].copy_from_slice(&u16::MAX.to_be_bytes());

                let _ = write(&self.end, &report);

                return true;
            }

            _ => {}
        }

        let answered = match command {
            GET_INFO => Ok(self.told_of_itself()),
            CLIENT_PIN => self.of_the_pin(&parameters),
            CREDENTIALS => self.of_credentials(&parameters),
            FINGERS => self.of_fingers(&parameters),
            RESET => self.is_emptied(),
            MAKE_CREDENTIAL => self.makes(&parameters),
            GET_ASSERTION => self.asserts(&parameters),
            _ => Err(Status::Code(1)),
        };
        let told = match answered {
            Ok(value) => [vec![0], value.encoded()].concat(),
            Err(status) => vec![status.code()],
        };

        self.says(CHANNEL, CBOR, &told);
        true
    }

    fn notes(&self, asked: Asked) {
        self.key.with(|state| state.asked.push(asked));
    }

    fn told_of_itself(&self) -> Value {
        self.notes(Asked::Info);

        let (made, has_a_pin, has_prints) = self
            .key
            .with(|state| (state.made, state.pin.is_some(), !state.prints.is_empty()));
        let option = |name: &str, is_on| (Value::text(name), Value::Bool(is_on));

        let mut options = vec![option("up", true), option("clientPin", has_a_pin)];

        if made.has_finger || made.has_a_reader {
            options.push(option(
                "uv",
                has_prints || (made.has_finger && !made.has_a_reader),
            ));
        }

        if made.has_a_reader {
            options.push(option("bioEnroll", has_prints));
        }

        if made.keeps_passkeys {
            options.push(option("credMgmt", true));
        }

        if made.is_newer {
            options.push(option("pinUvAuthToken", true));
        }

        Value::Map(vec![
            (
                Value::Unsigned(1),
                Value::Array(
                    std::iter::once("FIDO_2_0")
                        .chain(made.is_newer.then_some("FIDO_2_1"))
                        .map(Value::text)
                        .collect(),
                ),
            ),
            (Value::Unsigned(4), Value::Map(options)),
            (
                Value::Unsigned(6),
                Value::Array(
                    made.protocols
                        .iter()
                        .map(|&protocol| Value::Unsigned(protocol))
                        .collect(),
                ),
            ),
        ])
    }

    fn of_the_pin(&self, asked: &Value) -> Result<Value, Status> {
        let number = |at| asked.at(at).and_then(Value::unsigned);

        match number(2) {
            Some(PIN_TRIES) => {
                self.notes(Asked::PinTries);

                Ok(Value::Map(vec![(
                    Value::Unsigned(3),
                    Value::Unsigned(self.key.with(|state| u64::from(state.tries))),
                )]))
            }

            Some(KEY_AGREEMENT) => {
                self.notes(Asked::Agreement);

                let own = pin::drawn_key().expect("chance");
                let point = pin::point_of_key(&own.public_key()).expect("a point");

                self.key.with(|state| state.agreement = Some(own));
                Ok(Value::Map(vec![(
                    Value::Unsigned(1),
                    pin::offered(&point, AGREEMENT),
                )]))
            }

            Some(which @ (TOKEN | TOKEN_FOR)) => {
                self.notes(Asked::Token);

                let is_newer = self.key.with(|state| state.made.is_newer);
                let is_for_the_lock = asked.at(10) == Some(&Value::text(THE_LOCK));
                let wished = number(9);
                let is_for_itself = wished.is_some_and(|wished| {
                    wished & !(TO_CARE_FOR_CREDENTIALS | TO_CARE_FOR_FINGERS) == 0
                });

                if which == TOKEN_FOR
                    && !(is_newer && (is_for_the_lock || is_for_itself) && wished.is_some())
                {
                    return Err(Status::Code(2));
                }

                self.gives_a_token(asked, wished.unwrap_or(u64::MAX))
            }

            Some(SET_PIN) => self.changes_the_pin(asked, false),
            Some(CHANGE_PIN) => self.changes_the_pin(asked, true),
            _ => Err(Status::Code(2)),
        }
    }

    fn agreed(&self, asked: &Value) -> Result<Shared, Status> {
        let protocol = asked
            .at(1)
            .and_then(Value::unsigned)
            .and_then(Protocol::of)
            .ok_or(Status::Code(2))?;
        let theirs = asked
            .at(3)
            .and_then(pin::point_offered)
            .and_then(|point| PublicKey::from_sec1_bytes(&point).ok())
            .ok_or(Status::Code(2))?;

        self.key.with(|state| {
            let own = state.agreement.take().ok_or(Status::Code(2))?;

            Ok(Shared::of(
                protocol,
                own.diffie_hellman(&theirs).raw_secret_bytes(),
            ))
        })
    }

    fn knows_the_pin(&self, hashed: &[u8]) -> Result<(), Status> {
        self.key.with(|state| {
            if state.tries == 0 {
                return Err(Status::PinBlocked);
            }

            if state.wrong_in_a_row >= IN_A_ROW {
                return Err(Status::PinBlockedUntilReplugged);
            }

            let wanted = Sha256::digest(state.pin.as_ref().ok_or(Status::PinNotSet)?);

            if *hashed != wanted[..16] {
                state.tries -= 1;
                state.wrong_in_a_row += 1;

                return Err(match (state.tries, state.wrong_in_a_row) {
                    (0, _) => Status::PinBlocked,
                    (_, IN_A_ROW) => Status::PinBlockedUntilReplugged,
                    _ => Status::PinWrong,
                });
            }

            state.tries = TRIES;
            state.wrong_in_a_row = 0;
            Ok(())
        })
    }

    fn gives_a_token(&self, asked: &Value, allowed: u64) -> Result<Value, Status> {
        let shared = self.agreed(asked)?;
        let sealed = asked.at(6).and_then(Value::bytes).ok_or(Status::Code(2))?;

        let hashed = shared.opened(sealed).map_err(|_| Status::Code(2))?;

        self.knows_the_pin(&hashed)?;

        self.key.with(|state| {
            state.allowed = allowed;
            state.token = pin::drawn().expect("chance").to_vec();

            Ok(Value::Map(vec![(
                Value::Unsigned(2),
                Value::Bytes(shared.sealed(&state.token).map_err(|_| Status::Code(2))?),
            )]))
        })
    }

    fn changes_the_pin(&self, asked: &Value, has_one: bool) -> Result<Value, Status> {
        let shared = self.agreed(asked)?;
        let bytes = |at| asked.at(at).and_then(Value::bytes).ok_or(Status::Code(2));
        let (proof, sealed) = (bytes(4)?, bytes(5)?);
        let former = if has_one { bytes(6)? } else { &[] };

        if shared.proves(&[sealed, former].concat()) != proof {
            return Err(Status::PinWrong);
        }

        if self.key.with(|state| state.pin.is_some()) != has_one {
            return Err(Status::NotAllowed);
        }

        if has_one {
            let hashed = shared.opened(former).map_err(|_| Status::Code(2))?;

            self.knows_the_pin(&hashed)?;
        }

        let padded = shared.opened(sealed).map_err(|_| Status::Code(2))?;
        let pin = padded.split(|byte| *byte == 0).next().unwrap_or_default();
        let pin = str::from_utf8(pin).map_err(|_| Status::Code(2))?;

        if padded.len() != 64 || Secret::of(pin).reveal().chars().count() < 4 {
            return Err(Status::PinNotGoodEnough);
        }

        self.key.with(|state| {
            state.pin = Some(pin.to_owned());
            state.token.clear();
        });
        Ok(Value::Null)
    }

    fn is_cared_for(
        &self,
        proof: (Option<&Value>, Option<&Value>),
        message: &[u8],
        needs: u64,
    ) -> Result<(), Status> {
        let protocol = proof.0.and_then(Value::unsigned).and_then(Protocol::of);
        let said = proof.1.and_then(Value::bytes);

        let (Some(protocol), Some(said)) = (protocol, said) else {
            return Err(Status::PinNeeded);
        };

        let is_right = self.key.with(|state| {
            !state.token.is_empty()
                && state.allowed & needs != 0
                && protocol.proves(&state.token, message) == said
        });

        if is_right {
            Ok(())
        } else {
            Err(Status::PinWrong)
        }
    }

    fn of_credentials(&self, asked: &Value) -> Result<Value, Status> {
        let which = asked
            .at(1)
            .and_then(Value::unsigned)
            .ok_or(Status::Code(2))?;
        let more = asked.at(2);

        if !self.key.with(|state| state.made.keeps_passkeys) {
            return Err(Status::Code(1));
        }

        if !matches!(which, NEXT_SITE | NEXT_PASSKEY) {
            let message = [
                vec![which as u8],
                more.iter().flat_map(|more| more.encoded()).collect(),
            ]
            .concat();

            self.is_cared_for(
                (asked.at(3), asked.at(4)),
                &message,
                TO_CARE_FOR_CREDENTIALS,
            )?;
        }

        self.key.with(|state| match which {
            ROOM => Ok(Value::Map(vec![
                (
                    Value::Unsigned(1),
                    Value::Unsigned(state.passkeys.len() as u64),
                ),
                (
                    Value::Unsigned(2),
                    Value::Unsigned(PASSKEYS_AT_MOST - state.passkeys.len() as u64),
                ),
            ])),

            FIRST_SITE => {
                let mut sites: Vec<String> = state
                    .passkeys
                    .iter()
                    .map(|kept| kept.site.clone())
                    .collect();

                sites.sort();
                sites.dedup();

                let many = sites.len() as u64;

                state.ahead = sites
                    .into_iter()
                    .rev()
                    .map(|site| {
                        Value::Map(vec![
                            (
                                Value::Unsigned(3),
                                Value::Map(vec![(Value::text("id"), Value::text(&site))]),
                            ),
                            (
                                Value::Unsigned(4),
                                Value::Bytes(Sha256::digest(&site).to_vec()),
                            ),
                            (Value::Unsigned(5), Value::Unsigned(many)),
                        ])
                    })
                    .collect();
                state.ahead.pop().ok_or(Status::NoCredentials)
            }

            FIRST_PASSKEY => {
                let hash = more
                    .and_then(|more| more.at(1))
                    .and_then(Value::bytes)
                    .ok_or(Status::Code(2))?;
                let of_the_site: Vec<&Stored> = state
                    .passkeys
                    .iter()
                    .filter(|kept| Sha256::digest(&kept.site)[..] == *hash)
                    .collect();

                let many = of_the_site.len() as u64;

                state.ahead = of_the_site
                    .into_iter()
                    .rev()
                    .map(|kept| {
                        Value::Map(vec![
                            (
                                Value::Unsigned(6),
                                Value::Map(vec![
                                    (Value::text("id"), Value::Bytes(vec![1])),
                                    (Value::text("name"), Value::text(&kept.account)),
                                ]),
                            ),
                            (
                                Value::Unsigned(7),
                                Value::Map(vec![
                                    (Value::text("id"), Value::Bytes(kept.id.clone())),
                                    (Value::text("type"), Value::text("public-key")),
                                ]),
                            ),
                            (Value::Unsigned(9), Value::Unsigned(many)),
                        ])
                    })
                    .collect();
                state.ahead.pop().ok_or(Status::NoCredentials)
            }

            NEXT_SITE | NEXT_PASSKEY => state.ahead.pop().ok_or(Status::NotAllowed),

            FORGET_PASSKEY => {
                let wanted = more
                    .and_then(|more| more.at(2))
                    .and_then(|credential| credential.named("id"))
                    .and_then(Value::bytes)
                    .ok_or(Status::Code(2))?;
                let before = state.passkeys.len();

                state.passkeys.retain(|kept| kept.id != wanted);

                if state.passkeys.len() == before {
                    return Err(Status::NoCredentials);
                }

                Ok(Value::Null)
            }

            _ => Err(Status::Code(2)),
        })
    }

    fn of_fingers(&self, asked: &Value) -> Result<Value, Status> {
        let which = asked
            .at(2)
            .and_then(Value::unsigned)
            .ok_or(Status::Code(2))?;
        let more = asked.at(3);

        if !self.key.with(|state| state.made.has_a_reader) {
            return Err(Status::Code(1));
        }

        if which == STOP_SAMPLING {
            self.key.with(|state| state.sampled = None);
            return Ok(Value::Null);
        }

        let message = [
            vec![1, which as u8],
            more.iter().flat_map(|more| more.encoded()).collect(),
        ]
        .concat();

        self.is_cared_for((asked.at(4), asked.at(5)), &message, TO_CARE_FOR_FINGERS)?;

        let id = more
            .and_then(|more| more.at(1))
            .and_then(Value::bytes)
            .map(<[u8]>::to_vec);

        match which {
            FIRST_SAMPLE => {
                if self.key.with(|state| state.prints.len()) >= PRINTS_AT_MOST {
                    return Err(Status::Full);
                }

                let id = pin::drawn().expect("chance")[..4].to_vec();

                self.key
                    .with(|state| state.sampled = Some((id.clone(), SAMPLES)));
                self.samples(id)
            }

            NEXT_SAMPLE => self.samples(id.ok_or(Status::Code(2))?),

            LIST_PRINTS => self.key.with(|state| {
                if state.prints.is_empty() {
                    return Err(Status::NoneThere);
                }

                Ok(Value::Map(vec![(
                    Value::Unsigned(7),
                    Value::Array(
                        state
                            .prints
                            .iter()
                            .map(|(id, name)| {
                                Value::Map(vec![
                                    (Value::Unsigned(1), Value::Bytes(id.clone())),
                                    (Value::Unsigned(2), Value::text(name)),
                                ])
                            })
                            .collect(),
                    ),
                )]))
            }),

            NAME_PRINT | FORGET_PRINT => self.key.with(|state| {
                let at = state
                    .prints
                    .iter()
                    .position(|(known, _)| Some(known) == id.as_ref())
                    .ok_or(Status::NoneThere)?;

                if which == FORGET_PRINT {
                    state.prints.remove(at);
                } else {
                    more.and_then(|more| more.at(2))
                        .and_then(Value::words)
                        .ok_or(Status::Code(2))?
                        .clone_into(&mut state.prints[at].1);
                }

                Ok(Value::Null)
            }),

            _ => Err(Status::Code(2)),
        }
    }

    fn samples(&self, id: Vec<u8>) -> Result<Value, Status> {
        const READ: u64 = 0;
        const NOT_READ: u64 = 7;

        self.notes(Asked::ToSample);

        let is_read = match self.is_touched_in_time(true) {
            Err(Status::OwnCheckWrong) => false,
            touched => touched.map(|()| true)?,
        };

        self.key.with(|state| {
            let (known, left) = state.sampled.take().ok_or(Status::NotAllowed)?;

            if known != id {
                return Err(Status::Code(2));
            }

            let left = if is_read { left - 1 } else { left };

            if left == 0 {
                state.prints.push((id.clone(), String::new()));
            } else {
                state.sampled = Some((known, left));
            }

            Ok(Value::Map(vec![
                (Value::Unsigned(4), Value::Bytes(id)),
                (
                    Value::Unsigned(5),
                    Value::Unsigned(if is_read { READ } else { NOT_READ }),
                ),
                (Value::Unsigned(6), Value::Unsigned(left)),
            ]))
        })
    }

    fn is_emptied(&self) -> Result<Value, Status> {
        const ONLY_SO_LONG_AFTER_IT_WAS_PLUGGED_IN: Duration = Duration::from_secs(10);

        self.notes(Asked::ToBeEmptied);

        let is_late = self
            .key
            .with(|state| state.powered.elapsed() > ONLY_SO_LONG_AFTER_IT_WAS_PLUGGED_IN);

        if is_late {
            return Err(Status::NotAllowed);
        }

        self.is_touched_in_time(false)?;
        self.key.with(|state| {
            state.pin = None;
            state.tries = TRIES;
            state.wrong_in_a_row = 0;
            state.token.clear();
            state.credentials.clear();
            state.passkeys.clear();
            state.prints.clear();
        });
        Ok(Value::Null)
    }

    fn is_proven(
        &self,
        asked: &Value,
        (proof_at, needs): (i64, u64),
        challenge: &[u8],
    ) -> Result<bool, Status> {
        let Some(proof) = asked.at(proof_at).and_then(Value::bytes) else {
            return Ok(false);
        };
        let protocol = asked
            .at(proof_at + 1)
            .and_then(Value::unsigned)
            .and_then(Protocol::of)
            .ok_or(Status::Code(2))?;

        let is_right = self.key.with(|state| {
            state.allowed & needs != 0 && protocol.proves(&state.token, challenge) == proof
        });

        if is_right {
            Ok(true)
        } else {
            Err(Status::PinWrong)
        }
    }

    fn is_touched_in_time(&self, by_the_finger: bool) -> Result<(), Status> {
        const STILL_WAITING: u8 = 2;

        let patience = self.key.with(|state| state.made.patience);
        let until = Instant::now() + patience;

        loop {
            let is_touched = self.key.with(|state| {
                let is_touched = state.touches_by_itself || state.touches > 0;

                state.touches = state.touches.saturating_sub(1);
                is_touched
            });

            if is_touched {
                break;
            }

            if Instant::now() > until {
                return Err(Status::TimedOut);
            }

            self.says(CHANNEL, KEEPALIVE, &[STILL_WAITING]);

            let beat = Timespec::try_from(BEAT).ok();
            let _ = poll(&mut [PollFd::new(&self.end, PollFlags::IN)], beat.as_ref());
            let mut numbered = [0; REPORT + 1];

            match read(&self.end, &mut numbered) {
                Ok(0) => return Err(Status::Denied),

                Ok(read) if read > 5 && numbered[5] == 0x80 | CANCEL => {
                    self.notes(Asked::ToStop);
                    return Err(Status::Cancelled);
                }

                _ => {}
            }

            if !self.is_here() {
                return Err(Status::Denied);
            }
        }

        let is_wrong = by_the_finger
            && self.key.with(|state| {
                let is_wrong = state.wrong_fingers > 0;

                state.wrong_fingers = state.wrong_fingers.saturating_sub(1);
                is_wrong
            });

        if is_wrong {
            return Err(Status::OwnCheckWrong);
        }

        Ok(())
    }

    fn makes(&self, asked: &Value) -> Result<Value, Status> {
        self.notes(Asked::ToMake);

        let challenge = asked.at(1).and_then(Value::bytes).ok_or(Status::Code(2))?;
        let by_the_finger = asked
            .at(7)
            .and_then(|options| options.named("uv"))
            .and_then(Value::truth)
            == Some(true);

        let by_the_pin = self.is_proven(asked, (8, TO_MAKE), challenge)?;
        let needs_a_pin = self.key.with(|state| state.pin.is_some());

        if needs_a_pin && !by_the_pin && !by_the_finger {
            return Err(Status::PinNeeded);
        }

        self.is_touched_in_time(by_the_finger)?;

        let secret = pin::drawn_key().expect("chance");
        let point = pin::point_of_key(&secret.public_key()).expect("a point");
        let id = [pin::drawn().expect("chance"), pin::drawn().expect("chance")].concat();

        let mut flags = TOUCHED | WITH_A_CREDENTIAL;

        if by_the_pin || by_the_finger {
            flags |= VERIFIED;
        }

        let mut data = Sha256::digest(THE_LOCK).to_vec();

        data.push(flags);
        data.extend(0_u32.to_be_bytes());
        data.extend([0; 16]);
        data.extend(u16::try_from(id.len()).expect("a short name").to_be_bytes());
        data.extend(&id);
        data.extend(pin::offered(&point, ES256).encoded());

        self.key.with(|state| {
            state.credentials.push(Credential {
                id,
                key: SigningKey::from(secret),
                count: 0,
            });
        });

        Ok(Value::Map(vec![
            (Value::Unsigned(1), Value::text("none")),
            (Value::Unsigned(2), Value::Bytes(data)),
            (Value::Unsigned(3), Value::Map(Vec::new())),
        ]))
    }

    fn asserts(&self, asked: &Value) -> Result<Value, Status> {
        let option = |name| {
            asked
                .at(5)
                .and_then(|options| options.named(name))
                .and_then(Value::truth)
        };
        let is_to_be_touched = option("up") != Some(false);
        let by_the_finger = option("uv") == Some(true);

        self.notes(Asked::ToAssert { is_to_be_touched });

        let challenge = asked.at(2).and_then(Value::bytes).ok_or(Status::Code(2))?;
        let wanted = asked
            .at(3)
            .and_then(|all| all.items().first())
            .and_then(|one| one.named("id"))
            .and_then(Value::bytes)
            .ok_or(Status::Code(2))?;
        let is_of_the_lock = asked.at(1) == Some(&Value::text(THE_LOCK));
        let is_known = self
            .key
            .with(|state| state.credentials.iter().any(|known| known.id == wanted));

        if !is_of_the_lock || !is_known {
            return Err(Status::NoCredentials);
        }

        let by_the_pin = self.is_proven(asked, (6, TO_ASSERT), challenge)?;

        if is_to_be_touched {
            self.is_touched_in_time(by_the_finger)?;
        }

        self.key.with(|state| {
            let lie = state.lie;
            let counts = state.made.counts;
            let credential = state
                .credentials
                .iter_mut()
                .find(|known| known.id == wanted)
                .ok_or(Status::NoCredentials)?;

            if counts && lie != Some(Lie::CountsNoFurther) && is_to_be_touched {
                credential.count += 1;
            }

            let mut flags = 0;

            if is_to_be_touched && lie != Some(Lie::SawNobody) {
                flags |= TOUCHED;
            }

            if (by_the_pin || by_the_finger) && lie != Some(Lie::DoesNotKnowWho) {
                flags |= VERIFIED;
            }

            let place = if lie == Some(Lie::AnswersForAnotherPlace) {
                "another.place"
            } else {
                THE_LOCK
            };
            let mut data = Sha256::digest(place).to_vec();

            data.push(flags);
            data.extend(credential.count.to_be_bytes());

            let signed = Sha256::new()
                .chain_update(&data)
                .chain_update(challenge)
                .finalize();
            let signature: DerSignature = if lie == Some(Lie::SignsWithAnotherKey) {
                SigningKey::from(pin::drawn_key().expect("chance")).sign_prehash(&signed)
            } else {
                credential.key.sign_prehash(&signed)
            }
            .map_err(|_| Status::Code(0x7f))?;

            Ok(Value::Map(vec![
                (
                    Value::Unsigned(1),
                    Value::Map(vec![
                        (Value::text("id"), Value::Bytes(credential.id.clone())),
                        (Value::text("type"), Value::text("public-key")),
                    ]),
                ),
                (Value::Unsigned(2), Value::Bytes(data)),
                (
                    Value::Unsigned(3),
                    Value::Bytes(signature.as_bytes().to_vec()),
                ),
            ]))
        })
    }
}
