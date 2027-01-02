use vde_core::Secret;
use vde_password::{SecurityKey, SecurityKeys, person_named};
use vde_proof::{AskedOfAKey, Purpose, Signed};
use vde_status::{
    BesideThePassword, KeyStands, KeyWink, Keyholes, KeysWatching, Mood, Proves, ToldOfAReader,
};

use crate::words;

type KeptOf = fn(&str) -> Vec<SecurityKey>;

pub struct ByKey {
    keyholes: Keyholes,
    kept_of: KeptOf,
    kept: Vec<SecurityKey>,
    watching: Option<KeysWatching>,
    round: u32,
    stands: KeyStands,
    asks_the_pin: bool,
    answer: Option<Secret>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyCard {
    pub text: &'static str,
    pub below: Option<String>,
    pub has_missed: bool,
}

impl ByKey {
    pub fn of_the_system() -> Self {
        Self::of(Keyholes::of_the_machine(), kept_of)
    }

    pub const fn of(keyholes: Keyholes, kept_of: KeptOf) -> Self {
        Self {
            keyholes,
            kept_of,
            kept: Vec::new(),
            watching: None,
            round: 0,
            stands: KeyStands::Silent,
            asks_the_pin: false,
            answer: None,
        }
    }

    pub fn asks(
        &mut self,
        person: &str,
        asked: AskedOfAKey,
        told: impl Fn(u32, KeyWink) + Send + 'static,
    ) {
        self.asks_of((self.kept_of)(person), person, asked, told);
    }

    fn asks_of(
        &mut self,
        kept: Vec<SecurityKey>,
        person: &str,
        asked: AskedOfAKey,
        told: impl Fn(u32, KeyWink) + Send + 'static,
    ) {
        self.stops();
        self.kept = kept;

        let who_ask: Vec<SecurityKey> = self
            .kept
            .iter()
            .filter(|key| key.asks_who)
            .cloned()
            .collect();
        let to_be_signed = asked.0.to_be_signed(Purpose::Polkit { person });
        let round = self.round;

        self.watching = self.keyholes.watched_for(
            move || who_ask,
            move || Some(to_be_signed),
            move |wink| told(round, wink),
        );
    }

    pub fn stops(&mut self) {
        self.round = self.round.wrapping_add(1);
        self.watching = None;
        self.stands = KeyStands::Silent;
        self.asks_the_pin = false;
        self.answer = None;
    }

    pub fn hears(&mut self, round: u32, wink: KeyWink) {
        if round != self.round {
            return;
        }

        match wink {
            KeyWink::Stands(stands) => {
                self.stands = stands;
                self.asks_the_pin &= stands.is_at_its_pin();
            }

            KeyWink::Opens {
                credential, signed, ..
            } => {
                self.asks_the_pin = false;
                self.answer = self.answered(&credential, &signed);
            }
        }
    }

    #[cfg(test)]
    pub const fn round(&self) -> u32 {
        self.round
    }

    pub const fn takes_its_answer(&mut self) -> Option<Secret> {
        self.answer.take()
    }

    pub const fn has_answered(&self) -> bool {
        self.answer.is_some()
    }

    pub const fn asks_the_pin(&self) -> bool {
        self.asks_the_pin
    }

    pub const fn was_the_pin_wrong(&self) -> bool {
        self.asks_the_pin && matches!(self.stands, KeyStands::WrongPin { .. })
    }

    pub const fn offers_the_pin(&self) -> bool {
        self.stands.takes_a_pin() && !self.asks_the_pin
    }

    pub fn uses_the_pin(&mut self, is_so: bool) {
        self.asks_the_pin = is_so && self.stands.takes_a_pin();
    }

    pub fn may_try(&self, pin: &Secret) -> bool {
        const SHORTEST: usize = 4;

        self.asks_the_pin && self.stands.takes_a_pin() && pin.reveal().chars().count() >= SHORTEST
    }

    pub fn tries(&self, pin: Secret) {
        if let Some(watching) = &self.watching {
            watching.tries_pin(pin);
        }
    }

    pub fn card(&self) -> Option<KeyCard> {
        if self.asks_the_pin && self.stands.takes_a_pin() {
            return None;
        }

        match self.stands {
            KeyStands::Awaits(Proves::Finger) | KeyStands::AwaitsOrWantsPin(Proves::Finger) => {
                Some(KeyCard {
                    text: words::touch_your_security_key(),
                    below: Some(words::fingerprint().to_owned()),
                    has_missed: false,
                })
            }

            KeyStands::Awaits(Proves::Touch)
            | KeyStands::AwaitsOrWantsPin(Proves::Touch)
            | KeyStands::TriesPin => Some(KeyCard {
                text: words::touch_your_security_key(),
                below: None,
                has_missed: false,
            }),

            KeyStands::WrongFinger => Some(KeyCard {
                text: words::touch_your_security_key(),
                below: Some(words::finger_not_read().to_owned()),
                has_missed: true,
            }),

            _ => None,
        }
    }

    pub fn told(&self) -> Option<ToldOfAReader> {
        if self.asks_the_pin {
            return self
                .stands
                .below_its_pin()
                .filter(|told| told.mood == Mood::Fails);
        }

        match self.stands.beside_the_password() {
            BesideThePassword::Says(told) => Some(told),
            BesideThePassword::Nothing | BesideThePassword::OffersThePin { .. } => None,
        }
    }

    fn answered(&self, credential: &[u8], signed: &Signed) -> Option<Secret> {
        let which = self
            .kept
            .iter()
            .position(|key| key.credential == credential)?;

        Some(Secret::new(AskedOfAKey::answered(which, signed)))
    }
}

fn kept_of(name: &str) -> Vec<SecurityKey> {
    let kept = person_named(name).and_then(|person| {
        person.map_or_else(
            || Ok(Vec::new()),
            |person| SecurityKeys::of_the_system().of(&person),
        )
    });

    kept.inspect_err(|error| eprintln!("vde-consent: security keys are not asked: {error}"))
        .unwrap_or_default()
}

#[cfg(test)]
pub mod tests {
    use std::{
        sync::mpsc::{Receiver, channel},
        time::Duration,
    };

    use vde_core::Secret;
    use vde_password::SecurityKey;
    use vde_proof::{AskedOfAKey, Challenge, Purpose, verified};
    use vde_status::{Enrolling, KeyRack, KeyStands, KeyWink, Proves, SoftKey, SoftKeyMake};

    use super::ByKey;

    const SOON: Duration = Duration::from_secs(20);
    const ASKED: AskedOfAKey = AskedOfAKey(Challenge::of([6; 32]));

    pub fn made(pin: Option<&'static str>) -> (SoftKey, SecurityKey) {
        let soft = SoftKey::new(SoftKeyMake {
            pin,
            ..SoftKeyMake::default()
        });
        let rack = KeyRack::default();
        let (tells, heard) = channel();

        rack.plugs_in("Soft Key", &soft);
        soft.is_touched();

        let enrolment = rack
            .keyholes()
            .enrols("ada".to_owned(), Vec::new(), move |enrolling| {
                let _ = tells.send(enrolling);
            })
            .unwrap();

        loop {
            match heard.recv_timeout(SOON).unwrap() {
                Enrolling::WantsPin { .. } => enrolment.tries_pin(Secret::of(pin.unwrap())),
                Enrolling::Made { key, .. } => return (soft, key),
                _ => {}
            }
        }
    }

    struct Trial {
        by_key: ByKey,
        heard: Receiver<(u32, KeyWink)>,
    }

    impl Trial {
        fn of(rack: &KeyRack, kept: Vec<SecurityKey>) -> Self {
            let (tells, heard) = channel();
            let mut by_key = ByKey::of(rack.keyholes(), |_| Vec::new());

            by_key.asks_of(kept, "ada", ASKED, move |round, wink| {
                let _ = tells.send((round, wink));
            });

            Self { by_key, heard }
        }

        fn hears(&mut self) -> KeyWink {
            let (round, wink) = self.heard.recv_timeout(SOON).unwrap();

            self.by_key.hears(round, wink.clone());
            wink
        }

        fn sees(&mut self, stands: KeyStands) {
            assert_eq!(self.hears(), KeyWink::Stands(stands));
        }
    }

    #[test]
    fn a_key_with_a_pin_answers_polkit_and_says_which_of_all_kept_keys_it_is() {
        let ((_, touched), (soft, strong)) = (made(None), made(Some("1234")));
        let rack = KeyRack::default();

        rack.plugs_in("Strong", &soft);

        let mut trial = Trial::of(&rack, vec![touched, strong.clone()]);

        trial.sees(KeyStands::WantsPin);

        assert!(trial.by_key.offers_the_pin() && trial.by_key.card().is_none());

        trial.by_key.uses_the_pin(true);

        assert!(!trial.by_key.may_try(&Secret::of("123")));
        assert!(trial.by_key.may_try(&Secret::of("1234")));

        soft.is_touched();
        trial.by_key.tries(Secret::of("1234"));
        trial.sees(KeyStands::TriesPin);

        assert!(trial.by_key.card().is_some());

        trial.sees(KeyStands::Matched);
        trial.hears();

        let said = trial.by_key.takes_its_answer().unwrap();
        let (which, signed) = AskedOfAKey::answer(said.reveal()).unwrap();

        assert_eq!(which, 1);

        verified(
            &signed,
            &strong,
            &ASKED.0.to_be_signed(Purpose::Polkit { person: "ada" }),
        )
        .unwrap();

        assert!(!trial.by_key.has_answered());
    }

    #[test]
    fn a_pin_is_offered_beside_the_touch_of_another_key_and_its_field_goes_with_the_key() {
        let (_, kept) = made(Some("1234"));
        let mut trial = Trial::of(&KeyRack::default(), vec![kept]);

        let round = trial.by_key.round;
        let beside_a_touch = KeyWink::Stands(KeyStands::AwaitsOrWantsPin(Proves::Touch));

        trial.by_key.hears(round, beside_a_touch.clone());

        assert!(trial.by_key.offers_the_pin() && trial.by_key.card().is_some());

        trial.by_key.uses_the_pin(true);
        trial.by_key.hears(round, beside_a_touch);

        assert!(trial.by_key.asks_the_pin() && trial.by_key.card().is_none());
        assert!(trial.by_key.may_try(&Secret::of("1234")));

        trial
            .by_key
            .hears(round, KeyWink::Stands(KeyStands::Awaits(Proves::Touch)));

        assert!(!trial.by_key.asks_the_pin() && trial.by_key.card().is_some());
    }

    #[test]
    fn a_key_that_only_needs_a_touch_is_never_asked_by_polkit() {
        let (soft, touched) = made(None);
        let rack = KeyRack::default();

        rack.plugs_in("Plain", &soft);

        let trial = Trial::of(&rack, vec![touched]);

        assert!(
            trial
                .heard
                .recv_timeout(Duration::from_millis(200))
                .is_err()
        );
    }

    #[test]
    fn what_a_key_said_before_it_was_told_to_stop_counts_no_longer() {
        let (_, kept) = made(Some("1234"));
        let mut trial = Trial::of(&KeyRack::default(), vec![kept]);

        let round = trial.by_key.round;

        trial.by_key.stops();
        trial
            .by_key
            .hears(round, KeyWink::Stands(KeyStands::WantsPin));

        assert!(!trial.by_key.offers_the_pin());
    }
}
