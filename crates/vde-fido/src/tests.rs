use std::{
    os::fd::AsFd,
    thread,
    time::{Duration, Instant},
};

use rustix::{io::write, pipe::pipe};
use vde_core::Secret;

use crate::{
    Care, Challenge, Error, Key, PinIs, Proof, Purpose, Room, Sample, SecurityKey, Status,
    Unproven, Wait,
    stand_in::{Asked, Lie, Make, SoftKey},
};

const SOON: Duration = Duration::from_secs(20);

fn waiting<T>(for_at_most: Duration, done: impl FnOnce(&mut Wait<'_>) -> T) -> T {
    let mut nothing_calls_off = || false;

    done(&mut Wait {
        until: Instant::now() + for_at_most,
        woken_by: None,
        is_called_off: &mut nothing_calls_off,
    })
}

fn open(soft: &SoftKey) -> Key {
    waiting(SOON, |wait| Key::opened(soft.plugged_in(), wait)).unwrap()
}

fn enrolled(soft: &SoftKey, proof: Proof<'_>) -> (Key, SecurityKey) {
    soft.is_touched();

    let mut key = open(soft);

    let kept = waiting(SOON, |wait| key.enrolled("ada", proof, wait)).unwrap();

    (key, kept)
}

fn unlocks(key: &mut Key, kept: &SecurityKey, proof: Proof<'_>) -> Result<u32, Error> {
    waiting(SOON, |wait| key.unlocks(kept, proof, wait))
}

#[test]
fn a_key_without_a_pin_is_made_for_the_lock_and_opens_it_by_a_touch() {
    let soft = SoftKey::new(Make::default());

    let (mut key, mut kept) = enrolled(&soft, Proof::Touch);

    assert_eq!(key.info().pin, PinIs::NotSet);
    assert!(!kept.asks_who);
    assert_eq!(kept.credential.len(), 64);

    for round in 1..=3 {
        soft.is_touched();

        kept.count = unlocks(&mut key, &kept, Proof::Touch).unwrap();

        assert_eq!(kept.count, round);
    }
}

#[test]
fn the_pin_is_proven_in_each_way_keys_hear_it() {
    for (protocols, is_newer) in [
        (&[2, 1][..], true),
        (&[1][..], true),
        (&[1][..], false),
        (&[2][..], false),
    ] {
        let soft = SoftKey::new(Make {
            pin: Some("1234 ö"),
            protocols,
            is_newer,
            ..Make::default()
        });
        let pin = Secret::of("1234 ö");

        let (mut key, mut kept) = enrolled(&soft, Proof::Pin(&pin));

        assert!(kept.asks_who);

        soft.is_touched();

        kept.count = unlocks(&mut key, &kept, Proof::Pin(&pin)).unwrap();

        assert_eq!(kept.count, 1);
        assert!(matches!(
            unlocks(&mut key, &kept, Proof::Pin(&Secret::of("4321"))),
            Err(Error::Said(Status::PinWrong))
        ));
        assert_eq!(waiting(SOON, |wait| key.pin_tries(wait)).unwrap(), 7);

        soft.is_touched();

        assert!(matches!(
            unlocks(&mut key, &kept, Proof::Touch),
            Err(Error::NotProven(Unproven::NotVerified))
        ));
    }
}

#[test]
fn three_wrong_pins_block_a_key_until_it_is_plugged_in_again_and_eight_for_good() {
    let soft = SoftKey::new(Make {
        pin: Some("1234"),
        ..Make::default()
    });
    let (right, wrong) = (Secret::of("1234"), Secret::of("0000"));

    let (mut key, kept) = enrolled(&soft, Proof::Pin(&right));

    let mut tried = Vec::new();

    for _ in 0..3 {
        tried.push(unlocks(&mut key, &kept, Proof::Pin(&wrong)));

        for _ in 0..2 {
            tried.push(unlocks(&mut key, &kept, Proof::Pin(&wrong)));
        }

        key = open(&soft);
    }

    assert!(matches!(
        &tried[..3],
        [
            Err(Error::Said(Status::PinWrong)),
            Err(Error::Said(Status::PinWrong)),
            Err(Error::Said(Status::PinBlockedUntilReplugged)),
        ]
    ));
    assert!(matches!(
        tried.last(),
        Some(Err(Error::Said(Status::PinBlocked)))
    ));
    assert_eq!(soft.tries_left(), 0);
    assert!(matches!(
        unlocks(&mut key, &kept, Proof::Pin(&right)),
        Err(Error::Said(Status::PinBlocked))
    ));
}

#[test]
fn a_key_that_reads_a_finger_is_proven_by_it_and_a_wrong_finger_opens_nothing() {
    let soft = SoftKey::new(Make {
        pin: Some("1234"),
        has_finger: true,
        ..Make::default()
    });

    let (mut key, kept) = enrolled(&soft, Proof::OwnCheck);

    assert!(key.info().has_own_check);
    assert!(kept.asks_who);

    soft.reads_the_next_fingers_wrong(1);
    soft.is_touched();

    assert!(matches!(
        unlocks(&mut key, &kept, Proof::OwnCheck),
        Err(Error::Said(Status::OwnCheckWrong))
    ));

    soft.is_touched();

    assert_eq!(unlocks(&mut key, &kept, Proof::OwnCheck).unwrap(), 1);
}

#[test]
fn a_key_is_asked_whether_it_holds_one_without_being_touched() {
    let (own, other) = (SoftKey::new(Make::default()), SoftKey::new(Make::default()));

    let (mut key, kept) = enrolled(&own, Proof::Touch);

    let mut stranger = open(&other);

    assert!(waiting(SOON, |wait| key.holds(&kept.credential, wait)).unwrap());
    assert!(!waiting(SOON, |wait| stranger.holds(&kept.credential, wait)).unwrap());
    assert_eq!(
        own.asked().last(),
        Some(&Asked::ToAssert {
            is_to_be_touched: false
        })
    );
}

#[test]
fn a_key_that_lies_or_babbles_opens_nothing() {
    let soft = SoftKey::new(Make {
        pin: Some("1234"),
        ..Make::default()
    });
    let pin = Secret::of("1234");

    let (mut key, mut kept) = enrolled(&soft, Proof::Pin(&pin));

    soft.is_touched_whenever_asked();

    kept.count = unlocks(&mut key, &kept, Proof::Pin(&pin)).unwrap();

    let told = |lie| {
        soft.lies(Some(lie));

        let told = unlocks(&mut open(&soft), &kept, Proof::Pin(&pin));

        soft.lies(None);
        told.unwrap_err()
    };

    assert!(matches!(
        told(Lie::CountsNoFurther),
        Error::NotProven(Unproven::OldCount { .. })
    ));
    assert!(matches!(
        told(Lie::SignsWithAnotherKey),
        Error::NotProven(Unproven::NotSigned)
    ));
    assert!(matches!(
        told(Lie::SawNobody),
        Error::NotProven(Unproven::NobodyThere)
    ));
    assert!(matches!(
        told(Lie::DoesNotKnowWho),
        Error::NotProven(Unproven::NotVerified)
    ));
    assert!(matches!(
        told(Lie::AnswersForAnotherPlace),
        Error::NotProven(Unproven::OtherPlace)
    ));
    assert!(matches!(told(Lie::SaysNoise), Error::Broken(_)));
    assert!(matches!(
        told(Lie::AnnouncesTooMuch),
        Error::AnswerTooLong { length: 65_535 }
    ));
    assert!(matches!(told(Lie::GoesAway), Error::Gone));
}

#[test]
fn a_key_of_the_first_version_of_the_protocol_is_left_alone() {
    let soft = SoftKey::new(Make {
        is_too_old: true,
        ..Make::default()
    });

    let opened = waiting(SOON, |wait| Key::opened(soft.plugged_in(), wait));

    assert!(matches!(opened, Err(Error::TooOld)));
}

#[test]
fn a_key_that_is_not_touched_is_not_waited_for_without_end_and_is_told_to_stop() {
    let soft = SoftKey::new(Make::default());

    let (mut key, kept) = enrolled(&soft, Proof::Touch);

    let told = waiting(Duration::from_millis(100), |wait| {
        key.unlocks(&kept, Proof::Touch, wait)
    });

    assert!(matches!(told, Err(Error::NoAnswerInTime)));

    let (woken_by, wakes) = pipe().unwrap();

    let caller = thread::spawn({
        let soft = soft.clone();

        move || {
            soft.waits_to_be_asked(
                Asked::ToAssert {
                    is_to_be_touched: true,
                },
                2,
            );
            write(&wakes, b"!").unwrap();
        }
    });
    let mut key = open(&soft);
    let mut is_called_off = || true;

    let told = key.unlocks(
        &kept,
        Proof::Touch,
        &mut Wait {
            until: Instant::now() + SOON,
            woken_by: Some(woken_by.as_fd()),
            is_called_off: &mut is_called_off,
        },
    );

    assert!(matches!(told, Err(Error::CalledOff)));

    soft.waits_to_be_asked(Asked::ToStop, 1);
    caller.join().unwrap();
}

#[test]
fn a_key_that_gives_up_waiting_says_so() {
    let soft = SoftKey::new(Make {
        patience: Duration::from_millis(50),
        ..Make::default()
    });

    let (mut key, kept) = enrolled(&soft, Proof::Touch);

    assert!(matches!(
        unlocks(&mut key, &kept, Proof::Touch),
        Err(Error::Said(Status::TimedOut))
    ));
}

fn cared_for(soft: &SoftKey, pin: &str) -> (Key, Care) {
    let mut key = open(soft);

    let care = waiting(SOON, |wait| key.is_cared_for_by(&Secret::of(pin), wait)).unwrap();

    (key, care)
}

#[test]
fn a_pin_is_set_once_and_changed_only_by_who_knows_the_former_one() {
    for protocols in [&[1][..], &[2, 1][..]] {
        let soft = SoftKey::new(Make {
            protocols,
            ..Make::default()
        });
        let (first, second) = (Secret::of("1234"), Secret::of("längere PIN"));

        let mut key = open(&soft);

        assert_eq!(key.info().pin, PinIs::NotSet);
        assert!(matches!(
            waiting(SOON, |wait| key.is_given_a_pin(&Secret::of("123"), wait)),
            Err(Error::PinOfNoLength { length: 3 })
        ));

        waiting(SOON, |wait| key.is_given_a_pin(&first, wait)).unwrap();

        assert_eq!(key.info().pin, PinIs::Set);
        assert!(soft.is_opened_by("1234"));
        assert!(matches!(
            waiting(SOON, |wait| key.is_given_a_pin(&second, wait)),
            Err(Error::Said(Status::NotAllowed))
        ));
        assert!(matches!(
            waiting(SOON, |wait| key.changes_its_pin(&second, &first, wait)),
            Err(Error::Said(Status::PinWrong))
        ));
        assert_eq!(soft.tries_left(), 7);

        waiting(SOON, |wait| key.changes_its_pin(&first, &second, wait)).unwrap();

        assert!(soft.is_opened_by("längere PIN"));
    }
}

#[test]
fn what_is_kept_on_a_key_is_listed_by_site_and_account_and_taken_away_one_by_one() {
    let soft = SoftKey::new(Make {
        pin: Some("1234"),
        keeps_passkeys: true,
        ..Make::default()
    });

    let (mut key, care) = cared_for(&soft, "1234");

    assert!(
        waiting(SOON, |wait| key.passkeys(&care, wait))
            .unwrap()
            .is_empty()
    );

    for (site, account) in [
        ("mail.example", "ada"),
        ("bank.example", "ada lovelace"),
        ("mail.example", "office"),
    ] {
        soft.keeps(site, account);
    }

    let kept = waiting(SOON, |wait| key.passkeys(&care, wait)).unwrap();
    let named: Vec<(&str, &str)> = kept
        .iter()
        .map(|kept| (kept.site.as_str(), kept.account.as_str()))
        .collect();

    assert_eq!(
        named,
        [
            ("bank.example", "ada lovelace"),
            ("mail.example", "ada"),
            ("mail.example", "office"),
        ]
    );
    assert_eq!(
        waiting(SOON, |wait| key.room(&care, wait)).unwrap(),
        Room { used: 3, left: 22 }
    );

    waiting(SOON, |wait| {
        key.forgets_the_passkey(&kept[1].credential, &care, wait)
    })
    .unwrap();

    assert_eq!(
        soft.accounts(),
        [
            ("bank.example".to_owned(), "ada lovelace".to_owned()),
            ("mail.example".to_owned(), "office".to_owned()),
        ]
    );
}

#[test]
fn nothing_on_a_key_is_cared_for_without_its_pin_or_after_it_was_plugged_in_anew() {
    let soft = SoftKey::new(Make {
        pin: Some("1234"),
        keeps_passkeys: true,
        ..Make::default()
    });

    soft.keeps("mail.example", "ada");

    let mut key = open(&soft);

    assert!(matches!(
        waiting(SOON, |wait| key.is_cared_for_by(&Secret::of("4321"), wait)),
        Err(Error::Said(Status::PinWrong))
    ));

    let (_, care) = cared_for(&soft, "1234");
    let mut again = open(&soft);

    assert!(matches!(
        waiting(SOON, |wait| again.passkeys(&care, wait)),
        Err(Error::Said(Status::PinWrong))
    ));
    assert_eq!(soft.accounts().len(), 1);
}

#[test]
fn a_finger_is_taken_in_by_samples_named_and_removed() {
    let soft = SoftKey::new(Make {
        pin: Some("1234"),
        has_a_reader: true,
        ..Make::default()
    });

    let (mut key, care) = cared_for(&soft, "1234");
    let mut told = Vec::new();

    assert!(!key.info().has_own_check);
    assert!(
        waiting(SOON, |wait| key.prints(&care, wait))
            .unwrap()
            .is_empty()
    );

    soft.reads_the_next_fingers_wrong(1);
    soft.is_touched_whenever_asked();

    let id = waiting(SOON, |wait| {
        key.takes_a_print(&care, &mut |sample, left| told.push((sample, left)), wait)
    })
    .unwrap();

    assert_eq!(
        told,
        [
            (Sample::Unread, 3),
            (Sample::Good, 2),
            (Sample::Good, 1),
            (Sample::Good, 0),
        ]
    );

    waiting(SOON, |wait| {
        key.names_the_print(&id, "Right index finger", &care, wait)
    })
    .unwrap();

    let prints = waiting(SOON, |wait| key.prints(&care, wait)).unwrap();

    assert_eq!(prints.len(), 1);
    assert_eq!(prints[0].name, "Right index finger");

    waiting(SOON, |wait| {
        key.forgets_the_print(&prints[0].id, &care, wait)
    })
    .unwrap();

    assert!(soft.names_of_prints().is_empty());
}

#[test]
fn a_key_is_emptied_only_by_a_touch_soon_after_it_was_plugged_in() {
    let soft = SoftKey::new(Make {
        pin: Some("1234"),
        keeps_passkeys: true,
        ..Make::default()
    });

    soft.keeps("mail.example", "ada");
    soft.has_been_plugged_in_for_long();

    let mut key = open(&soft);

    assert!(matches!(
        waiting(SOON, |wait| key.is_emptied(wait)),
        Err(Error::Said(Status::NotAllowed))
    ));
    assert_eq!(soft.accounts().len(), 1);

    soft.is_pulled_out();
    soft.is_touched();

    let mut key = open(&soft);

    waiting(SOON, |wait| key.is_emptied(wait)).unwrap();

    assert!(soft.accounts().is_empty());
    assert!(!soft.is_opened_by("1234"));
}

#[test]
fn an_answer_for_one_purpose_is_refused_for_another() {
    let soft = SoftKey::new(Make {
        pin: Some("1234"),
        ..Make::default()
    });
    let pin = Secret::of("1234");

    let (mut key, kept) = enrolled(&soft, Proof::Pin(&pin));

    let challenge = Challenge::drawn().unwrap();
    let to_be_signed = challenge.to_be_signed(Purpose::SignIn { person: "ada" });

    soft.is_touched();

    let (count, signed) = waiting(SOON, |wait| {
        key.signs(&kept, &to_be_signed, Proof::Pin(&pin), wait)
    })
    .unwrap();

    assert_eq!(count, 1);
    assert_eq!(vde_proof::verified(&signed, &kept, &to_be_signed), Ok(1));

    for other in [
        Purpose::Lock,
        Purpose::SignIn { person: "bea" },
        Purpose::Polkit { person: "ada" },
    ] {
        assert_eq!(
            vde_proof::verified(&signed, &kept, &challenge.to_be_signed(other)),
            Err(Unproven::NotSigned)
        );
    }
}
