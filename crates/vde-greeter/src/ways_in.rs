use std::{sync::Arc, time::Duration};

use parking_lot::Mutex;
use vde_core::Secret;
use vde_greet::{FingerNews, Guest, WithoutAPassword};
use vde_password::SecurityKey;
use vde_status::{
    Challenge, Guard, Guarded, KeyStands, KeyWink, Keyholes, KeysWatching, Purpose, Scan, Slip,
    Touched,
};
use vde_toolkit::wayland::Idle;

use crate::{
    greeter::{Message, Teller},
    talk::{KeyAnswer, Talk},
};

#[derive(Clone)]
pub struct WaysIn(Arc<Shared>);

struct Shared {
    talk: Talk,
    teller: Teller,
    keyholes: Keyholes,
    current: Mutex<Current>,
}

#[derive(Default)]
struct Current {
    turn: u64,
    person: Option<(String, WithoutAPassword)>,
    watching: Option<KeysWatching>,
    is_reading_fingers: bool,
    idle: Option<Idle>,
    is_behind: bool,
    is_asleep: bool,
    is_resting: bool,
    is_held_back: bool,
    key: KeyStands,
    finger: Touched,
}

impl Current {
    const fn may_listen(&self) -> bool {
        !self.is_behind && !self.is_asleep && !self.is_resting && !self.is_held_back
    }
}

impl WaysIn {
    pub fn new(talk: Talk, teller: Teller, keyholes: Keyholes) -> Self {
        Self(Arc::new(Shared {
            talk,
            teller,
            keyholes,
            current: Mutex::default(),
        }))
    }

    pub fn heeds_who_is_there(&self) {
        let ways = self.clone();

        Guard::watched(move |guarded| {
            match guarded {
                Guarded::IsInFront(is_in_front) => {
                    ways.changes(|current| current.is_behind = !is_in_front);
                }

                Guarded::FallsAsleep(_) => ways.changes(|current| current.is_asleep = true),

                Guarded::Wakes => ways.changes(|current| {
                    current.is_asleep = false;
                    current.is_resting = false;
                }),

                Guarded::IsToLock => {}
            }

            true
        });
    }

    pub fn are_for(&self, person: Option<&Guest>) {
        let wanted = person
            .map(|person| (person.name.clone(), person.without_a_password))
            .filter(|(_, ways)| *ways != WithoutAPassword::default());

        self.changes(|current| {
            if current.person != wanted {
                current.turn += 1;
                current.watching = None;
                current.key = KeyStands::Silent;
                current.finger = Touched::Silent;
                current.person = wanted;
            }
        });
    }

    pub fn are_held_back(&self, are_held_back: bool) {
        self.changes(|current| current.is_held_back = are_held_back);
    }

    pub fn tries_pin(&self, pin: Secret) {
        if let Some(watching) = &self.0.current.lock().watching {
            watching.tries_pin(pin);
        }
    }

    pub fn asks_the_key_again(&self) {
        if let Some(watching) = &self.0.current.lock().watching {
            watching.asks_again();
        }
    }

    pub fn reads_a_finger_again(&self) {
        self.changes(|current| current.is_reading_fingers = false);
    }

    pub fn stand(&self) -> (KeyStands, Touched) {
        let current = self.0.current.lock();

        (current.key, current.finger)
    }

    pub fn hears_of_a_finger(&self, news: FingerNews) {
        let touched = touched_as(news);

        self.0.current.lock().finger = touched;
        self.0.teller.tells_now(&Message::Finger(touched));

        if news == FingerNews::Matched {
            self.0.teller.tells_now(&Message::FingerMatched);
        }
    }

    fn changes(&self, change: impl FnOnce(&mut Current)) {
        let mut current = self.0.current.lock();

        let (was_listening, was_reading) = (current.may_listen(), current.is_reading_fingers);
        let turn = current.turn;

        change(&mut current);

        let listens = current.may_listen();

        if was_listening != listens
            && let Some(watching) = &current.watching
        {
            watching.sleeps(!listens);
        }

        if was_reading && (current.turn != turn || !listens) {
            self.0.talk.leaves_fingers();
            current.is_reading_fingers = false;
        }

        if listens {
            self.listens(&mut current);
        }
    }

    fn listens(&self, current: &mut Current) {
        let Some((name, ways)) = current.person.clone() else {
            return;
        };

        self.rests_with_the_screens(current);

        if ways.by_a_finger && !current.is_reading_fingers {
            current.is_reading_fingers = true;
            self.0.talk.reads_fingers(&name);
        }

        if ways.by_a_key && current.watching.is_none() {
            current.watching = self.watches_keys(name, current.turn);
        }
    }

    fn watches_keys(&self, name: String, turn: u64) -> Option<KeysWatching> {
        let (reads, draws, tells) = (self.0.talk.clone(), self.0.talk.clone(), self.clone());
        let person = name.clone();

        self.0.keyholes.watched_for(
            move || {
                reads.challenge(&name).map_or_else(Vec::new, |(_, keys)| {
                    keys.iter()
                        .filter_map(|line| SecurityKey::read(line))
                        .collect()
                })
            },
            move || {
                let (challenge, _) = draws.challenge(&person)?;

                Some(Challenge::of(challenge).to_be_signed(Purpose::SignIn { person: &person }))
            },
            move |wink| tells.hears_of_a_key(wink, turn),
        )
    }

    fn hears_of_a_key(&self, wink: KeyWink, turn: u64) {
        let message = {
            let mut current = self.0.current.lock();

            if current.turn != turn {
                return;
            }

            match wink {
                KeyWink::Stands(stands) => {
                    current.key = stands;
                    Message::SecurityKey(stands)
                }

                KeyWink::Opens {
                    credential, signed, ..
                } => Message::KeySigned(KeyAnswer { credential, signed }),
            }
        };

        self.0.teller.tells_now(&message);
    }

    fn rests_with_the_screens(&self, current: &mut Current) {
        const AFTER: Duration = Duration::from_secs(60);

        if cfg!(test) || current.idle.is_some() {
            return;
        }

        let ways = self.clone();

        current.idle = Idle::watched(move |is_idle| {
            ways.changes(|current| current.is_resting = is_idle);
            true
        })
        .inspect_err(|error| eprintln!("vde-greeter: the readers do not rest: {error}"))
        .ok();

        if let Some(idle) = &current.idle {
            idle.after(Some(AFTER));
        }
    }
}

const fn touched_as(news: FingerNews) -> Touched {
    match news {
        FingerNews::Silent => Touched::Silent,
        FingerNews::Press => Touched::Listening(Scan::Press),
        FingerNews::Swipe => Touched::Listening(Scan::Swipe),
        FingerNews::Unread => Touched::Slipped(Slip::Unread),
        FingerNews::TooShort => Touched::Slipped(Slip::TooShort),
        FingerNews::NotCentred => Touched::Slipped(Slip::NotCentred),
        FingerNews::StillThere => Touched::Slipped(Slip::StillThere),
        FingerNews::NotThatOne => Touched::NotThatOne,
        FingerNews::GivenUp => Touched::GivenUp,
        FingerNews::Matched => Touched::Matched,
    }
}
