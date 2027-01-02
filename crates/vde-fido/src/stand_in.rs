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

use crate::{
    cbor::Value,
    ctap::{
        AGREEMENT, CLIENT_PIN, ES256, GET_ASSERTION, GET_INFO, KEY_AGREEMENT, MAKE_CREDENTIAL,
        PIN_TRIES, Status, THE_LOCK, TOKEN, TOKEN_FOR,
    },
    hid::{self, CANCEL, CBOR, FAILED, INIT, KEEPALIVE, Message, REPORT},
    pin::{self, Protocol, Shared},
    proof::{TOUCHED, VERIFIED, WITH_A_CREDENTIAL},
};

const CHANNEL: [u8; 4] = [0, 0, 0, 7];
const BEAT: Duration = Duration::from_millis(10);
const TRIES: u8 = 8;
const IN_A_ROW: u8 = 3;
const SOON: Duration = Duration::from_secs(20);

#[derive(Clone, Copy, Debug)]
pub struct Make {
    pub pin: Option<&'static str>,
    pub has_finger: bool,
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
    ToStop,
}

struct Credential {
    id: Vec<u8>,
    key: SigningKey,
    count: u32,
}

struct State {
    made: Make,
    credentials: Vec<Credential>,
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
            credentials: Vec::new(),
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
        self.with(|state| state.plugged += 1);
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

        let made = self.key.with(|state| state.made);
        let option = |name: &str, is_on| (Value::text(name), Value::Bool(is_on));

        let mut options = vec![option("up", true), option("clientPin", made.pin.is_some())];

        if made.has_finger {
            options.push(option("uv", true));
        }

        if made.is_newer {
            options.push(option("pinUvAuthToken", true));
        }

        Value::Map(vec![
            (
                Value::Unsigned(1),
                Value::Array(vec![Value::text("FIDO_2_0")]),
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

                if which == TOKEN_FOR && !(is_newer && is_for_the_lock && number(9).is_some()) {
                    return Err(Status::Code(2));
                }

                self.gives_a_token(asked)
            }

            _ => Err(Status::Code(2)),
        }
    }

    fn gives_a_token(&self, asked: &Value) -> Result<Value, Status> {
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
        let sealed = asked.at(6).and_then(Value::bytes).ok_or(Status::Code(2))?;

        self.key.with(|state| {
            let own = state.agreement.take().ok_or(Status::Code(2))?;
            let shared = Shared::of(protocol, own.diffie_hellman(&theirs).raw_secret_bytes());

            if state.tries == 0 {
                return Err(Status::PinBlocked);
            }

            if state.wrong_in_a_row >= IN_A_ROW {
                return Err(Status::PinBlockedUntilReplugged);
            }

            let hashed = shared.opened(sealed).map_err(|_| Status::Code(2))?;
            let wanted = Sha256::digest(state.made.pin.ok_or(Status::PinNotSet)?);

            if hashed[..] != wanted[..16] {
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
            state.token = pin::drawn().expect("chance").to_vec();

            Ok(Value::Map(vec![(
                Value::Unsigned(2),
                Value::Bytes(shared.sealed(&state.token).map_err(|_| Status::Code(2))?),
            )]))
        })
    }

    fn is_proven(&self, asked: &Value, proof_at: i64, challenge: &[u8]) -> Result<bool, Status> {
        let Some(proof) = asked.at(proof_at).and_then(Value::bytes) else {
            return Ok(false);
        };
        let protocol = asked
            .at(proof_at + 1)
            .and_then(Value::unsigned)
            .and_then(Protocol::of)
            .ok_or(Status::Code(2))?;

        let is_right = self
            .key
            .with(|state| protocol.proves(&state.token, challenge) == proof);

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
        let by_the_pin = self.is_proven(asked, 8, challenge)?;
        let needs_a_pin = self.key.with(|state| state.made.pin.is_some());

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

        let by_the_pin = self.is_proven(asked, 6, challenge)?;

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
