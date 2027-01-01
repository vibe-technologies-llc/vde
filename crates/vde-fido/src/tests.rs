use std::{
    os::fd::AsFd,
    thread,
    time::{Duration, Instant},
};

use rustix::{io::write, pipe::pipe};
use vde_core::Secret;
use vde_password::SecurityKey;

use crate::{
    Error, Key, PinIs, Proof, Status, Wait,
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
            Err(Error::NotVerified)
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

    assert!(matches!(told(Lie::CountsNoFurther), Error::OldCount { .. }));
    assert!(matches!(told(Lie::SignsWithAnotherKey), Error::NotSigned));
    assert!(matches!(told(Lie::SawNobody), Error::NobodyThere));
    assert!(matches!(told(Lie::DoesNotKnowWho), Error::NotVerified));
    assert!(matches!(
        told(Lie::AnswersForAnotherPlace),
        Error::OtherPlace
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
