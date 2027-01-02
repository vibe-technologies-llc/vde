use snow::{Builder, HandshakeState, params::NoiseParams};
use thiserror::Error;

use crate::{
    Garbled,
    coding::{Message, Reader, Text, picked, said},
    keys::{Identity, NoChance, OneTimeSecret, PublicKey, TransferId, by_chance},
    noise::wiped,
    sealed::{LENGTH, Sealed},
    words::Kind,
};

pub const GENERATION: u8 = 1;
pub const PREFACE: usize = 5;
pub const LONGEST_MESSAGE: usize = 1024;
pub const FEATURE_BROWSE_FILES: u64 = 1 << 0;

const SIGN: [u8; 3] = *b"VDE";
const MEANT_FOR: &[u8] = b"vde-tether";
const KNOWN: u8 = 1;
const PAIRING: u8 = 2;
const WHERE_THE_SECRET_GOES: u8 = 3;

const AMONG_KNOWN: &str = "Noise_XK_25519_ChaChaPoly_BLAKE2s";
const WITH_A_SECRET: &str = "Noise_XKpsk3_25519_ChaChaPoly_BLAKE2s";

#[derive(Debug, Error)]
pub enum Mishap {
    #[error("the other side speaks something else")]
    NotOurs,
    #[error("the other side begins with generation {generation}, which is not known here")]
    OtherGeneration { generation: u8 },
    #[error("the other side could not prove that it is who it has to be")]
    NotProven,
    #[error("what the other side says cannot be read: {0}")]
    Garbled(#[from] Garbled),
    #[error("the other side speaks up to version {theirs}, and {needed} is needed here")]
    TheyAreTooOld { theirs: u16, needed: u16 },
    #[error("the other side needs version {theirs}, and {newest} is the newest here")]
    TheyAreTooNew { theirs: u16, newest: u16 },
    #[error("no key could be made")]
    NoChance(#[from] NoChance),
    #[error("the line could not be sealed")]
    NotSealed(#[source] snow::Error),
}

said! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Speaks {
        1 oldest: u16,
        2 newest: u16,
        3 features: u64,
    }
}

impl Speaks {
    pub const HERE: Self = Self {
        oldest: 1,
        newest: 1,
        features: FEATURE_BROWSE_FILES,
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Agreed {
    pub version: u16,
    pub features: u64,
}

impl Agreed {
    fn between(here: Speaks, there: Speaks) -> Result<Self, Mishap> {
        let version = here.newest.min(there.newest);

        if version < here.oldest {
            return Err(Mishap::TheyAreTooOld {
                theirs: there.newest,
                needed: here.oldest,
            });
        }

        if version < there.oldest {
            return Err(Mishap::TheyAreTooNew {
                theirs: there.oldest,
                newest: here.newest,
            });
        }

        Ok(Self {
            version,
            features: here.features & there.features,
        })
    }
}

picked! {
    pub enum Gate {
        1 Open,
        2 Used,
        3 Over,
    } else Unclear
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Seat {
    Main,
    Errand(u64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    Words(Seat),
    Files(TransferId),
    Browse(u64),
}

said! {
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Introduction {
        1 name: Text<64>,
        2 kind: Kind,
    }
}

said! {
    struct ComputerSays {
        1 speaks: Speaks,
        2 gate: Option<Gate>,
    }
}

said! {
    struct PhoneSays {
        1 speaks: Speaks,
        2 errand: Option<u64>,
        3 files: Option<TransferId>,
        4 introduction: Option<Introduction>,
        5 browse: Option<u64>,
    }
}

pub struct Calling {
    state: HandshakeState,
    speaks: Speaks,
}

pub struct ComputerProven {
    state: HandshakeState,
    speaks: Speaks,
    agreed: Agreed,
    gate: Option<Gate>,
}

pub struct Answering {
    state: HandshakeState,
    speaks: Speaks,
    pairs: bool,
}

#[derive(Debug)]
pub struct Called {
    pub sealed: Sealed,
    pub agreed: Agreed,
}

#[derive(Debug)]
pub struct Caller {
    pub phone: PublicKey,
    pub purpose: Purpose,
    pub introduction: Option<Introduction>,
    pub agreed: Agreed,
    pub sealed: Sealed,
}

impl Calling {
    pub fn begin(
        identity: &Identity,
        computer: &PublicKey,
        secret: Option<&OneTimeSecret>,
        speaks: Speaks,
    ) -> Result<(Self, Vec<u8>), Mishap> {
        let preface = preface(secret.is_some());
        let stretched = secret.map(OneTimeSecret::stretched);
        let prologue = prologue(&preface);

        let mut builder = builder(secret.is_some(), identity, &prologue)?
            .remote_public_key(computer.bytes())
            .map_err(Mishap::NotSealed)?;

        if let Some(stretched) = &stretched {
            builder = builder
                .psk(WHERE_THE_SECRET_GOES, stretched)
                .map_err(Mishap::NotSealed)?;
        }

        let mut state = builder.build_initiator().map_err(Mishap::NotSealed)?;
        let mut knock = preface.to_vec();

        write(&mut state, &[], &mut knock)?;
        Ok((Self { state, speaks }, knock))
    }

    pub fn answered(mut self, message: &[u8]) -> Result<ComputerProven, Mishap> {
        let says = read(&mut self.state, message)?;
        let ComputerSays { speaks, gate } = ComputerSays::read_from(Reader::new(&says))?;

        Ok(ComputerProven {
            agreed: Agreed::between(self.speaks, speaks)?,
            state: self.state,
            speaks: self.speaks,
            gate,
        })
    }
}

impl ComputerProven {
    pub const fn gate(&self) -> Option<Gate> {
        self.gate
    }

    pub fn proceed(
        mut self,
        purpose: Purpose,
        introduction: Option<Introduction>,
    ) -> Result<(Vec<u8>, Called), Mishap> {
        let says = PhoneSays {
            speaks: self.speaks,
            errand: match purpose {
                Purpose::Words(Seat::Errand(errand)) => Some(errand),
                _ => None,
            },
            files: match purpose {
                Purpose::Files(transfer) => Some(transfer),
                Purpose::Words(_) | Purpose::Browse(_) => None,
            },
            introduction,
            browse: match purpose {
                Purpose::Browse(session) => Some(session),
                Purpose::Words(_) | Purpose::Files(_) => None,
            },
        };
        let mut out = Vec::new();

        write(&mut self.state, &says.written(), &mut out)?;

        let sealed = Sealed::new(
            self.state
                .into_transport_mode()
                .map_err(Mishap::NotSealed)?,
        );

        Ok((
            out,
            Called {
                sealed,
                agreed: self.agreed,
            },
        ))
    }
}

impl Answering {
    pub fn knocked(
        identity: &Identity,
        preface: [u8; PREFACE],
        message: &[u8],
        speaks: Speaks,
        gate: impl FnOnce() -> Gate,
    ) -> Result<(Self, Vec<u8>), Mishap> {
        let pairs = pairs(preface)?;
        let prologue = prologue(&preface);

        let mut state = builder(pairs, identity, &prologue)?
            .build_responder()
            .map_err(Mishap::NotSealed)?;

        read(&mut state, message)?;

        let says = ComputerSays {
            speaks,
            gate: pairs.then(gate),
        };
        let mut out = Vec::new();

        write(&mut state, &says.written(), &mut out)?;
        Ok((
            Self {
                state,
                speaks,
                pairs,
            },
            out,
        ))
    }

    pub const fn pairs(&self) -> bool {
        self.pairs
    }

    pub fn proven(
        mut self,
        message: &[u8],
        secret: Option<&OneTimeSecret>,
    ) -> Result<Caller, Mishap> {
        if self.pairs {
            let stretched = match secret {
                Some(secret) => secret.stretched(),
                None => by_chance()?.into(),
            };

            self.state
                .set_psk(usize::from(WHERE_THE_SECRET_GOES), stretched.as_slice())
                .map_err(Mishap::NotSealed)?;
        }

        let says = read(&mut self.state, message)?;
        let phone = self
            .state
            .get_remote_static()
            .and_then(PublicKey::of_slice)
            .ok_or(Mishap::NotProven)?;

        let PhoneSays {
            speaks,
            errand,
            files,
            introduction,
            browse,
        } = PhoneSays::read_from(Reader::new(&says))?;

        Ok(Caller {
            phone,
            purpose: match (files, browse, errand) {
                (Some(transfer), _, _) => Purpose::Files(transfer),
                (None, Some(session), _) => Purpose::Browse(session),
                (None, None, Some(errand)) => Purpose::Words(Seat::Errand(errand)),
                (None, None, None) => Purpose::Words(Seat::Main),
            },
            introduction,
            agreed: Agreed::between(self.speaks, speaks)?,
            sealed: Sealed::new(
                self.state
                    .into_transport_mode()
                    .map_err(Mishap::NotSealed)?,
            ),
        })
    }
}

pub fn is_ours(preface: [u8; PREFACE]) -> Result<(), Mishap> {
    pairs(preface).map(|_| ())
}

const fn preface(pairs: bool) -> [u8; PREFACE] {
    let [one, two, three] = SIGN;

    [
        one,
        two,
        three,
        GENERATION,
        if pairs { PAIRING } else { KNOWN },
    ]
}

fn pairs(preface: [u8; PREFACE]) -> Result<bool, Mishap> {
    let [sign @ .., generation, kind] = preface;

    if sign != SIGN {
        return Err(Mishap::NotOurs);
    }

    if generation != GENERATION {
        return Err(Mishap::OtherGeneration { generation });
    }

    match kind {
        KNOWN => Ok(false),
        PAIRING => Ok(true),
        _ => Err(Mishap::NotOurs),
    }
}

fn prologue(preface: &[u8; PREFACE]) -> Vec<u8> {
    [MEANT_FOR, preface].concat()
}

fn builder<'a>(
    pairs: bool,
    identity: &'a Identity,
    prologue: &'a [u8],
) -> Result<Builder<'a>, Mishap> {
    let named = if pairs { WITH_A_SECRET } else { AMONG_KNOWN };
    let params: NoiseParams = named.parse().map_err(Mishap::NotSealed)?;

    Builder::with_resolver(params, wiped())
        .local_private_key(identity.private())
        .and_then(|builder| builder.prologue(prologue))
        .map_err(Mishap::NotSealed)
}

fn write(state: &mut HandshakeState, says: &[u8], out: &mut Vec<u8>) -> Result<(), Mishap> {
    let mut message = [0; LONGEST_MESSAGE];

    let length = state
        .write_message(says, &mut message)
        .map_err(Mishap::NotSealed)?;

    out.extend_from_slice(&(length as u16).to_be_bytes());
    out.extend_from_slice(&message[..length]);
    Ok(())
}

fn read(state: &mut HandshakeState, message: &[u8]) -> Result<Vec<u8>, Mishap> {
    if message.len() > LONGEST_MESSAGE {
        return Err(Mishap::NotProven);
    }

    let mut says = vec![0; LONGEST_MESSAGE];

    let length = state
        .read_message(message, &mut says)
        .map_err(|_| Mishap::NotProven)?;

    says.truncate(length);
    Ok(says)
}

pub fn without_length(framed: &[u8]) -> &[u8] {
    framed.get(LENGTH..).unwrap_or_default()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::{
        Agreed, Answering, Caller, Calling, Gate, Introduction, Kind, LENGTH, Mishap, PREFACE,
        Purpose, Seat, Speaks, without_length,
    };
    use crate::{
        coding::Text,
        keys::{Identity, OneTimeSecret, TransferId},
        sealed::{LONGEST_RECORD, Sealed},
    };

    struct Pair {
        phone: Identity,
        computer: Identity,
    }

    fn pair() -> Pair {
        Pair {
            phone: Identity::by_chance().unwrap(),
            computer: Identity::by_chance().unwrap(),
        }
    }

    fn split(knock: &[u8]) -> ([u8; PREFACE], &[u8]) {
        let (preface, rest) = knock.split_first_chunk().unwrap();

        (*preface, without_length(rest))
    }

    fn introduction() -> Introduction {
        Introduction {
            name: Text::new("a phone").unwrap(),
            kind: Kind::Phone,
        }
    }

    fn shaken(
        Pair { phone, computer }: &Pair,
        secrets: Option<[&OneTimeSecret; 2]>,
        speaks: [Speaks; 2],
        purpose: Purpose,
    ) -> Result<(Sealed, Agreed, Caller), Mishap> {
        let (calling, knock) = Calling::begin(
            phone,
            &computer.public(),
            secrets.map(|[theirs, _]| theirs),
            speaks[0],
        )?;
        let (preface, first) = split(&knock);

        let (answering, second) =
            Answering::knocked(computer, preface, first, speaks[1], || Gate::Open)?;
        let proven = calling.answered(without_length(&second))?;

        let (third, called) = proven.proceed(purpose, secrets.map(|_| introduction()))?;
        let caller = answering.proven(without_length(&third), secrets.map(|[_, ours]| ours))?;

        Ok((called.sealed, called.agreed, caller))
    }

    pub(crate) fn line() -> (Sealed, Sealed) {
        let (phone, _, caller) =
            shaken(&pair(), None, [Speaks::HERE; 2], Purpose::Words(Seat::Main)).unwrap();

        (phone, caller.sealed)
    }

    #[test]
    fn a_phone_and_a_computer_that_know_each_other_meet_and_say_what_for() {
        let pair = pair();

        for purpose in [
            Purpose::Words(Seat::Main),
            Purpose::Words(Seat::Errand(7)),
            Purpose::Files(TransferId::new([3; 16])),
            Purpose::Browse(42),
        ] {
            let (_, agreed, caller) = shaken(&pair, None, [Speaks::HERE; 2], purpose).unwrap();

            assert_eq!(caller.phone, pair.phone.public());
            assert_eq!(caller.purpose, purpose);
            assert_eq!(caller.introduction, None);
            assert_eq!(caller.agreed, agreed);
        }
    }

    #[test]
    fn a_phone_with_the_secret_of_the_code_is_paired_and_introduces_itself() {
        let secret = OneTimeSecret::by_chance().unwrap();
        let (mut phone, _, mut caller) = shaken(
            &pair(),
            Some([&secret; 2]),
            [Speaks::HERE; 2],
            Purpose::Words(Seat::Main),
        )
        .unwrap();

        assert_eq!(caller.introduction, Some(introduction()));

        let mut record = Vec::new();
        let mut plain = [0; LONGEST_RECORD];

        caller.sealed.seal(b"paired", &mut record).unwrap();

        assert_eq!(
            phone.open(&record[LENGTH..], &mut plain),
            Ok(&b"paired"[..])
        );
    }

    #[test]
    fn a_wrong_secret_and_a_code_that_is_gone_are_refused_at_the_last_message() {
        let secrets = [(); 2].map(|()| OneTimeSecret::by_chance().unwrap());

        assert!(matches!(
            shaken(
                &pair(),
                Some([&secrets[0], &secrets[1]]),
                [Speaks::HERE; 2],
                Purpose::Words(Seat::Main)
            ),
            Err(Mishap::NotProven)
        ));

        let pair = pair();
        let (calling, knock) = Calling::begin(
            &pair.phone,
            &pair.computer.public(),
            Some(&secrets[0]),
            Speaks::HERE,
        )
        .unwrap();
        let (preface, first) = split(&knock);

        let (answering, second) =
            Answering::knocked(&pair.computer, preface, first, Speaks::HERE, || Gate::Over)
                .unwrap();
        let proven = calling.answered(without_length(&second)).unwrap();

        assert_eq!(proven.gate(), Some(Gate::Over));

        let (third, _) = proven.proceed(Purpose::Words(Seat::Main), None).unwrap();

        assert!(matches!(
            answering.proven(without_length(&third), None),
            Err(Mishap::NotProven)
        ));
    }

    #[test]
    fn who_does_not_know_the_computer_s_key_hears_nothing_back() {
        let pair = pair();
        let stranger = Identity::by_chance().unwrap();

        for secret in [None, Some(OneTimeSecret::by_chance().unwrap())] {
            let (_, knock) = Calling::begin(
                &pair.phone,
                &stranger.public(),
                secret.as_ref(),
                Speaks::HERE,
            )
            .unwrap();
            let (preface, first) = split(&knock);

            assert!(matches!(
                Answering::knocked(&pair.computer, preface, first, Speaks::HERE, || Gate::Open),
                Err(Mishap::NotProven)
            ));
        }
    }

    #[test]
    fn a_computer_that_is_not_the_one_of_the_code_is_found_out_before_the_phone_says_who_it_is() {
        let pair = pair();
        let false_one = Identity::by_chance().unwrap();

        let (calling, _) =
            Calling::begin(&pair.phone, &pair.computer.public(), None, Speaks::HERE).unwrap();
        let (_, knock) =
            Calling::begin(&pair.phone, &false_one.public(), None, Speaks::HERE).unwrap();
        let (preface, first) = split(&knock);

        let (_, second) =
            Answering::knocked(&false_one, preface, first, Speaks::HERE, || Gate::Open).unwrap();

        assert!(matches!(
            calling.answered(without_length(&second)),
            Err(Mishap::NotProven)
        ));
    }

    #[test]
    fn nobody_in_between_can_change_a_byte_or_turn_one_kind_into_the_other() {
        let pair = pair();
        let secret = OneTimeSecret::by_chance().unwrap();

        let begun = || {
            Calling::begin(
                &pair.phone,
                &pair.computer.public(),
                Some(&secret),
                Speaks::HERE,
            )
            .unwrap()
        };
        let knocked = |preface, first: &[u8]| {
            Answering::knocked(&pair.computer, preface, first, Speaks::HERE, || Gate::Open)
        };

        let (_, knock) = begun();
        let (mut turned, first) = split(&knock);

        turned[4] = super::KNOWN;

        assert!(matches!(knocked(turned, first), Err(Mishap::NotProven)));

        for at in 0..first.len() {
            let (_, knock) = begun();
            let (preface, first) = split(&knock);
            let mut first = first.to_vec();

            first[at] ^= 1;

            assert!(knocked(preface, &first).is_err(), "first, byte {at}");
        }

        let length = {
            let (preface, first) = split(&knock);
            knocked(preface, first).unwrap().1.len() - LENGTH
        };

        for at in 0..length {
            let (calling, knock) = begun();
            let (preface, first) = split(&knock);

            let (_, second) = knocked(preface, first).unwrap();
            let mut second = without_length(&second).to_vec();

            second[at] ^= 1;

            assert!(calling.answered(&second).is_err(), "second, byte {at}");
        }

        let third = |spoilt: Option<usize>| {
            let (calling, knock) = begun();
            let (preface, first) = split(&knock);

            let (answering, second) = knocked(preface, first).unwrap();
            let (third, _) = calling
                .answered(without_length(&second))
                .unwrap()
                .proceed(Purpose::Words(Seat::Main), Some(introduction()))
                .unwrap();
            let mut third = without_length(&third).to_vec();

            if let Some(at) = spoilt {
                third[at] ^= 1;
            }

            (third.len(), answering.proven(&third, Some(&secret)).is_ok())
        };
        let (length, is_sound) = third(None);

        assert!(is_sound);

        for at in 0..length {
            assert!(!third(Some(at)).1, "third, byte {at}");
        }
    }

    #[test]
    fn messages_cut_off_at_any_length_are_refused() {
        let pair = pair();
        let (calling, knock) =
            Calling::begin(&pair.phone, &pair.computer.public(), None, Speaks::HERE).unwrap();
        let (preface, first) = split(&knock);

        for length in 0..first.len() {
            assert!(
                Answering::knocked(
                    &pair.computer,
                    preface,
                    &first[..length],
                    Speaks::HERE,
                    || Gate::Open
                )
                .is_err()
            );
        }

        drop(calling);

        assert!(matches!(
            Answering::knocked(&pair.computer, *b"GET /", first, Speaks::HERE, || {
                Gate::Open
            }),
            Err(Mishap::NotOurs)
        ));
        assert!(matches!(
            Answering::knocked(&pair.computer, *b"VDE\x09\x01", first, Speaks::HERE, || {
                Gate::Open
            }),
            Err(Mishap::OtherGeneration { generation: 9 })
        ));
    }

    #[test]
    fn an_older_and_a_newer_side_agree_on_what_both_speak() {
        let older = Speaks {
            oldest: 1,
            newest: 2,
            features: 0b011,
        };
        let newer = Speaks {
            oldest: 2,
            newest: 5,
            features: 0b110,
        };
        let agreed = Agreed {
            version: 2,
            features: 0b010,
        };

        for speaks in [[older, newer], [newer, older]] {
            let (_, here, caller) =
                shaken(&pair(), None, speaks, Purpose::Words(Seat::Main)).unwrap();

            assert_eq!([here, caller.agreed], [agreed; 2]);
        }
    }

    #[test]
    fn two_sides_without_a_common_version_say_which_of_them_is_behind() {
        let old = Speaks {
            oldest: 1,
            newest: 1,
            features: 0,
        };
        let new = Speaks {
            oldest: 3,
            newest: 4,
            features: 0,
        };
        let meet = |speaks| shaken(&pair(), None, speaks, Purpose::Words(Seat::Main));

        assert!(matches!(
            meet([old, new]),
            Err(Mishap::TheyAreTooNew {
                theirs: 3,
                newest: 1
            })
        ));
        assert!(matches!(
            meet([new, old]),
            Err(Mishap::TheyAreTooOld {
                theirs: 1,
                needed: 3
            })
        ));
    }

    #[test]
    fn nothing_that_is_said_about_the_phone_can_be_seen_on_the_way() {
        let pair = pair();
        let (calling, knock) =
            Calling::begin(&pair.phone, &pair.computer.public(), None, Speaks::HERE).unwrap();
        let (preface, first) = split(&knock);

        let (_, second) =
            Answering::knocked(&pair.computer, preface, first, Speaks::HERE, || Gate::Open)
                .unwrap();
        let (third, _) = calling
            .answered(without_length(&second))
            .unwrap()
            .proceed(Purpose::Words(Seat::Main), None)
            .unwrap();

        for key in [pair.phone.public(), pair.computer.public()] {
            for message in [&knock, &second, &third] {
                assert!(
                    !message
                        .windows(8)
                        .any(|part| key.bytes().windows(8).any(|of_key| of_key == part))
                );
            }
        }
    }
}
