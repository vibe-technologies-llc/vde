use std::{
    fs,
    os::{fd::AsFd, unix::net::UnixStream},
    path::{Path, PathBuf},
    process::{self, Command},
    time::{Duration, Instant},
};

use rustix::process::getuid;
use vde_core::Secret;
use vde_fido::{
    Key, Proof, Wait,
    stand_in::{Lie, Make, SoftKey},
};
use vde_greet::{FingerNews, Refusal, Reply, WithoutAPassword};
use vde_password::{KeptWays, KeyCounts, People, Person, SecurityKey, SecurityKeys, Ways};
use vde_proof::{Challenge, Purpose};

use super::{Machine, OtherWays};

const SOON: Duration = Duration::from_secs(20);
const PIN: &str = "1234";
const ALL: Ways = Ways {
    key_signs_in: true,
    finger_signs_in: true,
    key_answers_polkit: false,
};

pub fn none_in(folder: &Path) -> OtherWays {
    OtherWays::new(machine_in(folder))
}

fn machine_in(folder: &Path) -> Machine {
    let owner = getuid().as_raw();

    Machine {
        ways: KeptWays::kept_in(folder.join("ways"), owner),
        keys: SecurityKeys::kept_in(folder.join("keys"), owner),
        counts: KeyCounts::kept_at(folder.join("counts")),
        reads_fingers: |_| reads("m"),
        is_the_screen_in_front: || true,
    }
}

fn reads(letters: &str) -> Command {
    let mut command = Command::new("/bin/sh");

    command.args(["-c", r#"printf %s "$0"; exec sleep 60"#, letters]);
    command
}

struct Trial {
    folder: PathBuf,
    others: OtherWays,
    ada: Person,
    soft: SoftKey,
    key: Key,
    kept: SecurityKey,
}

impl Trial {
    fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("vde-others-{name}-{}", process::id()));
        let _ = fs::remove_dir_all(&folder);

        fs::create_dir_all(&folder).unwrap();

        let soft = SoftKey::new(Make {
            pin: Some(PIN),
            ..Make::default()
        });

        soft.is_touched_whenever_asked();

        let mut key = waiting(|wait| Key::opened(soft.plugged_in(), wait)).unwrap();

        let kept = waiting(|wait| key.enrolled("ada", Proof::Pin(&Secret::of(PIN)), wait)).unwrap();
        let trial = Self {
            others: none_in(&folder),
            ada: person("ada", 1000),
            folder,
            soft,
            key,
            kept,
        };

        trial
            .others
            .machine
            .keys
            .add(&trial.ada, trial.kept.clone(), None)
            .unwrap();
        trial.others.machine.ways.keep(&trial.ada, ALL).unwrap();
        trial
    }

    fn challenge(&mut self) -> Challenge {
        self.challenge_at(Instant::now())
    }

    fn challenge_at(&mut self, now: Instant) -> Challenge {
        match self.others.challenge(Some(self.ada.clone()), now) {
            Reply::Challenge { challenge, keys } => {
                assert_eq!(keys.len(), 1);
                Challenge::of(challenge)
            }

            other => panic!("{other:?}"),
        }
    }

    fn signs(&mut self, to_be_signed: &[u8]) -> (Vec<u8>, Vec<u8>) {
        let (_, signed) = waiting(|wait| {
            self.key
                .signs(&self.kept, to_be_signed, Proof::Pin(&Secret::of(PIN)), wait)
        })
        .unwrap();

        (signed.data, signed.signature)
    }

    fn signs_in_for(&mut self, challenge: Challenge, person: &str) -> (Vec<u8>, Vec<u8>) {
        self.signs(&challenge.to_be_signed(Purpose::SignIn { person }))
    }
}

impl Drop for Trial {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

fn waiting<T>(done: impl FnOnce(&mut Wait<'_>) -> T) -> T {
    done(&mut Wait {
        until: Instant::now() + SOON,
        woken_by: None,
        is_called_off: &mut || false,
    })
}

fn person(name: &str, number: u32) -> Person {
    People::read(&format!("{name}:x:{number}:{number}::/home/{name}:/bin/sh"))
        .named(name)
        .unwrap()
        .clone()
}

#[test]
fn a_key_signs_in_who_turned_it_on_by_a_fresh_answer_and_by_each_answer_once() {
    let mut trial = Trial::new("fresh");

    let challenge = trial.challenge();
    let signed = trial.signs_in_for(challenge, "ada");
    let now = Instant::now();

    assert_eq!(
        trial
            .others
            .signed(0, signed.clone(), now)
            .map(|person| person.name),
        Ok("ada".to_owned())
    );
    assert_eq!(
        trial.others.signed(0, signed.clone(), now).err(),
        Some(Refusal::NotProven)
    );

    trial.challenge();

    assert_eq!(
        trial.others.signed(0, signed, now).err(),
        Some(Refusal::NotProven)
    );
}

#[test]
fn keys_asked_one_after_another_share_a_challenge_and_the_answer_of_one_ends_it_for_all() {
    let mut trial = Trial::new("shared");

    let begun = Instant::now();
    let later = |seconds| begun + Duration::from_secs(seconds);

    let first = trial.challenge_at(begun);

    assert_eq!(trial.challenge_at(later(40)), first);

    let second = trial.challenge_at(later(70));

    assert_ne!(second, first);

    let of_the_first = trial.signs_in_for(first, "ada");
    let of_the_second = trial.signs_in_for(second, "ada");

    assert!(trial.others.signed(0, of_the_first, later(75)).is_ok());
    assert_eq!(
        trial.others.signed(0, of_the_second, later(75)).err(),
        Some(Refusal::NotProven)
    );
}

#[test]
fn a_challenge_ends_with_two_younger_ones_after_two_minutes_and_once_another_is_asked_for() {
    let mut trial = Trial::new("ends");

    let begun = Instant::now();
    let later = |seconds| begun + Duration::from_secs(seconds);

    for (asked_at, signed_at) in [(&[0, 61, 122][..], 123), (&[300, 361][..], 421)] {
        let challenges: Vec<Challenge> = asked_at
            .iter()
            .map(|at| trial.challenge_at(later(*at)))
            .collect();
        let signed = trial.signs_in_for(challenges[0], "ada");

        assert_eq!(
            trial.others.signed(0, signed, later(signed_at)).err(),
            Some(Refusal::NotProven)
        );
    }

    let challenge = trial.challenge_at(later(600));
    let signed = trial.signs_in_for(challenge, "ada");

    trial
        .others
        .challenge(Some(person("bea", 1001)), later(601));

    assert_eq!(
        trial.others.signed(0, signed, later(602)).err(),
        Some(Refusal::NotProven)
    );
}

#[test]
fn an_answer_for_the_lock_for_polkit_for_another_or_come_too_late_lets_nobody_in() {
    let mut trial = Trial::new("other");
    let now = Instant::now();

    for purpose in [
        Purpose::Lock,
        Purpose::Polkit { person: "ada" },
        Purpose::SignIn { person: "bea" },
    ] {
        let challenge = trial.challenge();
        let signed = trial.signs(&challenge.to_be_signed(purpose));

        assert_eq!(
            trial.others.signed(0, signed, now).err(),
            Some(Refusal::NotProven),
            "{purpose:?}"
        );
    }

    for (which, later) in [(1, Duration::ZERO), (0, Duration::from_secs(600))] {
        let challenge = trial.challenge();
        let signed = trial.signs_in_for(challenge, "ada");

        assert_eq!(
            trial
                .others
                .signed(which, signed, Instant::now() + later)
                .err(),
            Some(Refusal::NotProven)
        );
    }

    let challenge = trial.challenge();
    let signed = trial.signs_in_for(challenge, "ada");

    trial.others.leaves();

    assert_eq!(
        trial.others.signed(0, signed, now).err(),
        Some(Refusal::NotProven)
    );
}

#[test]
fn a_copy_of_a_key_that_counts_less_than_was_seen_lets_nobody_in() {
    let mut trial = Trial::new("copy");

    for _ in 0..2 {
        let challenge = trial.challenge();
        let signed = trial.signs_in_for(challenge, "ada");

        assert!(trial.others.signed(0, signed, Instant::now()).is_ok());
    }

    trial.soft.lies(Some(Lie::CountsNoFurther));

    let challenge = trial.challenge();
    let signed = trial.signs_in_for(challenge, "ada");

    trial.soft.lies(None);
    trial
        .others
        .machine
        .counts
        .remember(&trial.kept, 9)
        .unwrap();

    assert_eq!(
        trial.others.signed(0, signed, Instant::now()).err(),
        Some(Refusal::NotProven)
    );
}

#[test]
fn nobody_is_offered_a_way_they_did_not_turn_on_or_that_proves_only_a_touch() {
    let mut trial = Trial::new("offers");
    let bea = person("bea", 1001);
    let none = WithoutAPassword::default();

    assert!(trial.others.machine.offers(&trial.ada).by_a_key);
    assert_eq!(trial.others.machine.offers(&bea), none);
    assert_eq!(
        trial.others.challenge(Some(bea.clone()), Instant::now()),
        Reply::Refused(Refusal::NotOffered)
    );
    assert_eq!(
        trial.others.reads_fingers(Some(bea.clone())),
        Reply::Refused(Refusal::NotOffered)
    );
    assert_eq!(
        trial.others.challenge(None, Instant::now()),
        Reply::Refused(Refusal::NotOffered)
    );

    trial.others.machine.ways.keep(&bea, ALL).unwrap();
    trial
        .others
        .machine
        .keys
        .add(
            &bea,
            SecurityKey {
                asks_who: false,
                ..trial.kept.clone()
            },
            None,
        )
        .unwrap();

    assert!(!trial.others.machine.offers(&bea).by_a_key);

    for line in [
        "root:x:0:0::/root:/bin/sh",
        "cleo:*:1002:1002::/home/cleo:/bin/sh",
    ] {
        let people = People::read(line);

        for person in people.who_may_log_in() {
            trial.others.machine.ways.keep(person, ALL).unwrap();

            assert_eq!(trial.others.machine.offers(person), none);
        }
    }
}

#[test]
fn what_was_turned_off_or_removed_meanwhile_lets_nobody_in() {
    let mut trial = Trial::new("meanwhile");

    let challenge = trial.challenge();
    let signed = trial.signs_in_for(challenge, "ada");

    trial
        .others
        .machine
        .ways
        .keep(&trial.ada, Ways::default())
        .unwrap();

    assert_eq!(
        trial.others.signed(0, signed, Instant::now()).err(),
        Some(Refusal::NotOffered)
    );

    trial.others.machine.ways.keep(&trial.ada, ALL).unwrap();
    trial.others.machine.is_the_screen_in_front = || false;

    assert_eq!(
        trial
            .others
            .challenge(Some(trial.ada.clone()), Instant::now()),
        Reply::Refused(Refusal::NotOffered)
    );
    assert_eq!(
        trial.others.reads_fingers(Some(trial.ada.clone())),
        Reply::Refused(Refusal::NotOffered)
    );
}

fn news_of(trial: &mut Trial) -> Vec<FingerNews> {
    let (ours, _theirs) = UnixStream::pair().unwrap();

    std::iter::from_fn(|| {
        trial.others.reading.as_ref()?;
        trial.others.news_before(ours.as_fd())
    })
    .collect()
}

#[test]
fn a_finger_signs_in_once_and_only_after_the_reader_of_root_said_so() {
    let mut trial = Trial::new("finger");

    assert_eq!(
        trial.others.was_the_finger(Instant::now()).err(),
        Some(Refusal::NotProven)
    );

    trial.others.machine.reads_fingers = |name| {
        assert_eq!(name, "ada");
        reads("pu?nm")
    };

    assert_eq!(
        trial.others.reads_fingers(Some(trial.ada.clone())),
        Reply::ReadsFingers(FingerNews::Silent)
    );
    assert_eq!(
        trial.others.was_the_finger(Instant::now()).err(),
        Some(Refusal::NotProven)
    );
    assert_eq!(
        news_of(&mut trial),
        [
            FingerNews::Press,
            FingerNews::Unread,
            FingerNews::NotThatOne,
            FingerNews::Matched,
        ]
    );
    assert_eq!(
        trial
            .others
            .was_the_finger(Instant::now())
            .map(|person| person.name),
        Ok("ada".to_owned())
    );
    assert_eq!(
        trial.others.was_the_finger(Instant::now()).err(),
        Some(Refusal::NotProven)
    );
}

#[test]
fn a_finger_that_matched_is_worth_nothing_later_or_once_it_was_left() {
    let mut trial = Trial::new("later");

    for leaves in [true, false] {
        trial.others.reads_fingers(Some(trial.ada.clone()));

        assert_eq!(news_of(&mut trial), [FingerNews::Matched]);

        if leaves {
            trial.others.leaves_fingers();
        }

        let later = Instant::now() + Duration::from_secs(120);

        assert_eq!(
            trial.others.was_the_finger(later).err(),
            Some(Refusal::NotProven)
        );
    }
}

#[test]
fn wrong_fingers_are_counted_across_readings_and_only_the_password_takes_them_back() {
    let mut trial = Trial::new("wrong");

    trial.others.machine.reads_fingers = |_| reads("pnn");

    for given_up in [false, false, true] {
        assert_eq!(
            trial.others.reads_fingers(Some(trial.ada.clone())),
            Reply::ReadsFingers(FingerNews::Silent)
        );

        let (ours, _theirs) = UnixStream::pair().unwrap();
        let heard: Vec<Option<FingerNews>> = (0..3)
            .map(|_| trial.others.news_before(ours.as_fd()))
            .take_while(Option::is_some)
            .collect();

        assert_eq!(
            heard.contains(&Some(FingerNews::GivenUp)),
            given_up,
            "{heard:?}"
        );
    }

    assert_eq!(
        trial.others.reads_fingers(Some(trial.ada.clone())),
        Reply::ReadsFingers(FingerNews::GivenUp)
    );

    trial.others.is_known_by_the_password("ada");

    assert_eq!(
        trial.others.reads_fingers(Some(trial.ada.clone())),
        Reply::ReadsFingers(FingerNews::Silent)
    );
}

#[test]
fn a_reader_that_dies_is_told_as_silent_and_what_the_screen_says_comes_first() {
    let mut trial = Trial::new("dies");

    trial.others.machine.reads_fingers = |_| Command::new("/bin/false");
    trial.others.reads_fingers(Some(trial.ada.clone()));

    assert_eq!(news_of(&mut trial), [FingerNews::Silent]);

    let (ours, theirs) = UnixStream::pair().unwrap();

    trial.others.machine.reads_fingers = |_| reads("");
    trial.others.reads_fingers(Some(trial.ada.clone()));
    drop(theirs);

    assert_eq!(trial.others.news_before(ours.as_fd()), None);
}
