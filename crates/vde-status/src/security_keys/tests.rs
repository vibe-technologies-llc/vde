use std::{
    sync::mpsc::{Receiver, RecvTimeoutError, channel},
    thread,
    time::Duration,
};

use vde_core::Secret;
use vde_fido::{
    SecurityKey,
    stand_in::{Asked, Lie, Make, SoftKey},
};

use crate::{Enrolling, KeyFault, KeyRack, KeyStands, KeyWink, KeysWatching, Proves};

const SOON: Duration = Duration::from_secs(20);
const A_WHILE: Duration = Duration::from_millis(200);
const TOUCH: Asked = Asked::ToAssert {
    is_to_be_touched: true,
};

struct Watched {
    rack: KeyRack,
    watching: KeysWatching,
    heard: Receiver<KeyWink>,
}

impl Watched {
    fn of(rack: KeyRack, kept: &SecurityKey) -> Self {
        Self::of_many(rack, std::slice::from_ref(kept))
    }

    fn of_many(rack: KeyRack, kept: &[SecurityKey]) -> Self {
        let (tells, heard) = channel();

        let wanted = kept.to_vec();
        let watching = rack
            .keyholes()
            .watched(
                move || wanted,
                move |wink| {
                    let _ = tells.send(wink);
                },
            )
            .unwrap();

        Self {
            rack,
            watching,
            heard,
        }
    }

    fn next(&self) -> KeyWink {
        self.heard.recv_timeout(SOON).unwrap()
    }

    fn sees(&self, stands: KeyStands) {
        assert_eq!(self.next(), KeyWink::Stands(stands));
    }

    fn is_opened_by(&self, kept: &SecurityKey) {
        self.sees(KeyStands::Matched);

        match self.next() {
            KeyWink::Opens {
                credential, count, ..
            } => {
                assert_eq!(credential, kept.credential);
                assert!(count > kept.count);
            }

            other => panic!("{other:?}"),
        }
    }

    fn hears_nothing(&self) {
        assert!(self.heard.recv_timeout(A_WHILE).is_err());
    }

    fn closes_silently(self) {
        drop(self.watching);

        assert_eq!(
            self.heard.recv_timeout(SOON),
            Err(RecvTimeoutError::Disconnected)
        );
    }
}

fn enrols(rack: &KeyRack, kept: Vec<SecurityKey>) -> (crate::KeysEnrolment, Receiver<Enrolling>) {
    let (tells, heard) = channel();

    let enrolment = rack
        .keyholes()
        .enrols("ada".to_owned(), kept, move |enrolling| {
            let _ = tells.send(enrolling);
        })
        .unwrap();

    (enrolment, heard)
}

fn known(make: Make, pin: Option<&str>) -> (SoftKey, SecurityKey) {
    let soft = SoftKey::new(make);
    let rack = KeyRack::default();

    rack.plugs_in("Soft Key", &soft);
    soft.is_touched();

    let (enrolment, heard) = enrols(&rack, Vec::new());

    let kept = loop {
        match heard.recv_timeout(SOON).unwrap() {
            Enrolling::WantsPin { .. } => enrolment.tries_pin(Secret::of(pin.unwrap())),
            Enrolling::Awaits { .. } => {}
            Enrolling::Made { key: kept, .. } => break kept,
            other => panic!("{other:?}"),
        }
    };

    rack.pulls_out("Soft Key");
    (soft, kept)
}

#[test]
fn a_key_that_is_plugged_in_after_the_lock_opens_it_by_a_touch() {
    let (soft, kept) = known(Make::default(), None);
    let watched = Watched::of(KeyRack::default(), &kept);

    watched.hears_nothing();
    watched.rack.plugs_in("Soft Key", &soft);
    watched.sees(KeyStands::Awaits(Proves::Touch));

    soft.is_touched();

    watched.is_opened_by(&kept);
    watched.hears_nothing();
}

#[test]
fn a_key_that_is_not_kept_is_never_asked_to_be_touched() {
    let (_, kept) = known(Make::default(), None);
    let stranger = SoftKey::new(Make::default());
    let rack = KeyRack::default();

    rack.plugs_in("Another Key", &stranger);

    let watched = Watched::of(rack, &kept);

    watched.hears_nothing();

    assert!(!stranger.asked().contains(&TOUCH));
}

#[test]
fn a_key_with_a_pin_waits_for_it_and_wrong_ones_are_counted_down() {
    let make = Make {
        pin: Some("1234"),
        ..Make::default()
    };
    let (soft, kept) = known(make, Some("1234"));
    let rack = KeyRack::default();

    rack.plugs_in("Soft Key", &soft);

    let watched = Watched::of(rack, &kept);

    watched.sees(KeyStands::WantsPin);
    watched.hears_nothing();

    assert!(!soft.asked().contains(&TOUCH));

    watched.watching.tries_pin(Secret::of("0000"));
    watched.sees(KeyStands::TriesPin);
    watched.sees(KeyStands::WrongPin { left: 7 });

    watched.watching.tries_pin(Secret::of("1234"));
    watched.sees(KeyStands::TriesPin);
    soft.is_touched();

    watched.is_opened_by(&kept);
}

#[test]
fn a_blocked_pin_is_told_and_a_key_plugged_in_anew_asks_again() {
    let make = Make {
        pin: Some("1234"),
        ..Make::default()
    };
    let (soft, kept) = known(make, Some("1234"));
    let rack = KeyRack::default();

    rack.plugs_in("Soft Key", &soft);

    let watched = Watched::of(rack, &kept);

    watched.sees(KeyStands::WantsPin);

    for left in [7, 6] {
        watched.watching.tries_pin(Secret::of("0000"));
        watched.sees(KeyStands::TriesPin);
        watched.sees(KeyStands::WrongPin { left });
    }

    watched.watching.tries_pin(Secret::of("0000"));
    watched.sees(KeyStands::TriesPin);
    watched.sees(KeyStands::BlockedUntilReplugged);

    watched.rack.pulls_out("Soft Key");
    watched.sees(KeyStands::Silent);
    watched.rack.plugs_in("Soft Key", &soft);
    watched.sees(KeyStands::WantsPin);
}

#[test]
fn wrong_fingers_on_a_key_end_at_its_pin() {
    let make = Make {
        pin: Some("1234"),
        has_finger: true,
        ..Make::default()
    };
    let (soft, kept) = known(make, Some("1234"));
    let rack = KeyRack::default();

    soft.reads_the_next_fingers_wrong(3);
    rack.plugs_in("Soft Key", &soft);

    let watched = Watched::of(rack, &kept);

    watched.sees(KeyStands::Awaits(Proves::Finger));

    for _ in 0..3 {
        soft.is_touched();
        soft.waits_to_be_asked(TOUCH, 1);
        thread::sleep(A_WHILE);
    }

    watched.sees(KeyStands::WrongFinger);
    watched.sees(KeyStands::WantsPin);
}

#[test]
fn a_screen_that_rests_calls_the_key_off_and_looks_for_none_until_it_wakes() {
    let (soft, kept) = known(Make::default(), None);
    let rack = KeyRack::default();

    rack.plugs_in("Soft Key", &soft);

    let watched = Watched::of(rack, &kept);

    watched.sees(KeyStands::Awaits(Proves::Touch));
    soft.waits_to_be_asked(TOUCH, 1);
    watched.watching.rests(true);
    watched.sees(KeyStands::Silent);
    soft.waits_to_be_asked(Asked::ToStop, 1);

    let looks = watched.rack.looks();

    watched.rack.pulls_out("Soft Key");
    watched.rack.plugs_in("Soft Key", &soft);
    watched.hears_nothing();

    assert_eq!(watched.rack.looks(), looks);

    watched.watching.rests(false);
    watched.sees(KeyStands::Awaits(Proves::Touch));

    watched.watching.sleeps(true);
    watched.sees(KeyStands::Silent);
    watched.watching.sleeps(false);
    watched.sees(KeyStands::Awaits(Proves::Touch));
}

#[test]
fn what_is_let_go_of_calls_the_key_off() {
    let (soft, kept) = known(Make::default(), None);
    let rack = KeyRack::default();

    rack.plugs_in("Soft Key", &soft);

    let watched = Watched::of(rack, &kept);

    watched.sees(KeyStands::Awaits(Proves::Touch));
    soft.waits_to_be_asked(TOUCH, 1);

    drop(watched.watching);

    soft.waits_to_be_asked(Asked::ToStop, 1);
}

#[test]
fn a_key_that_is_not_believed_says_so_and_is_not_asked_again() {
    for (lie, stands) in [
        (Lie::SignsWithAnotherKey, KeyStands::NotBelieved),
        (Lie::SawNobody, KeyStands::NotBelieved),
        (Lie::SaysNoise, KeyStands::NotBelieved),
        (Lie::CountsNoFurther, KeyStands::MayBeACopy),
    ] {
        let (soft, mut kept) = known(Make::default(), None);
        let rack = KeyRack::default();

        kept.count = 1;
        soft.lies(Some(lie));
        soft.is_touched_whenever_asked();
        rack.plugs_in("Soft Key", &soft);

        let watched = Watched::of(rack, &kept);

        watched.sees(KeyStands::Awaits(Proves::Touch));
        watched.sees(stands);
        watched.hears_nothing();

        assert!(soft.asked().iter().filter(|asked| **asked == TOUCH).count() <= 1);
    }
}

#[test]
fn a_key_that_goes_away_each_time_is_given_up_after_a_few_tries() {
    let (soft, kept) = known(Make::default(), None);
    let rack = KeyRack::default();

    soft.lies(Some(Lie::GoesAway));
    rack.plugs_in("Soft Key", &soft);

    let watched = Watched::of(rack, &kept);

    thread::sleep(Duration::from_secs(1));

    let looks = watched.rack.looks();

    thread::sleep(A_WHILE);

    assert_eq!(looks, 4);
    assert_eq!(watched.rack.looks(), looks);
}

#[test]
fn nothing_is_looked_for_where_no_key_is_kept() {
    let rack = KeyRack::default();

    rack.plugs_in("Soft Key", &SoftKey::new(Make::default()));

    let _watching = rack.keyholes().watched(Vec::new, |_| {}).unwrap();

    thread::sleep(A_WHILE);

    assert_eq!(rack.looks(), 0);
}

#[test]
fn a_key_is_taken_in_once_only_one_is_plugged_in() {
    let soft = SoftKey::new(Make::default());
    let rack = KeyRack::default();

    let (_enrolment, heard) = enrols(&rack, Vec::new());

    let next = || heard.recv_timeout(SOON).unwrap();

    assert_eq!(next(), Enrolling::PlugOneIn);

    rack.plugs_in("Soft Key", &soft);

    assert_eq!(
        next(),
        Enrolling::Awaits {
            proves: Proves::Touch,
            asks_who: false
        }
    );

    soft.is_touched();

    match next() {
        Enrolling::Made { key: kept, .. } => {
            assert_eq!(kept.name, "Soft Key");
            assert!(!kept.asks_who);
        }

        other => panic!("{other:?}"),
    }

    let (rack, two) = (KeyRack::default(), SoftKey::new(Make::default()));

    rack.plugs_in("Soft Key", &soft);
    rack.plugs_in("Second Key", &two);

    let (_enrolment, heard) = enrols(&rack, Vec::new());

    assert_eq!(heard.recv_timeout(SOON).unwrap(), Enrolling::OnlyOne);
}

#[test]
fn a_wrong_pin_is_asked_again_with_the_tries_left_and_a_known_key_is_not_taken_twice() {
    let soft = SoftKey::new(Make {
        pin: Some("1234"),
        ..Make::default()
    });
    let rack = KeyRack::default();

    rack.plugs_in("Soft Key", &soft);
    soft.is_touched();

    let (enrolment, heard) = enrols(&rack, Vec::new());

    let next = || heard.recv_timeout(SOON).unwrap();

    assert_eq!(next(), Enrolling::WantsPin { left: None });

    enrolment.tries_pin(Secret::of("0000"));

    assert!(matches!(next(), Enrolling::Awaits { .. }));
    assert_eq!(next(), Enrolling::WantsPin { left: Some(7) });

    enrolment.tries_pin(Secret::of("1234"));

    assert!(matches!(next(), Enrolling::Awaits { asks_who: true, .. }));

    let Enrolling::Made { key: kept, .. } = next() else {
        panic!("no key was made");
    };

    let (_enrolment, heard) = enrols(&rack, vec![kept]);

    assert_eq!(
        heard.recv_timeout(SOON).unwrap(),
        Enrolling::Failed(KeyFault::KeptAlready)
    );
}

#[test]
fn leaving_while_a_key_is_taken_in_calls_it_off_and_says_nothing_more() {
    let soft = SoftKey::new(Make::default());
    let rack = KeyRack::default();

    rack.plugs_in("Soft Key", &soft);

    let (enrolment, heard) = enrols(&rack, Vec::new());

    assert!(matches!(
        heard.recv_timeout(SOON).unwrap(),
        Enrolling::Awaits { .. }
    ));

    soft.waits_to_be_asked(Asked::ToMake, 1);
    drop(enrolment);

    soft.waits_to_be_asked(Asked::ToStop, 1);

    assert!(heard.recv_timeout(SOON).is_err());
}

#[test]
fn either_of_two_touch_keys_opens_the_lock_and_calls_the_other_off() {
    for touches_the_second in [false, true] {
        let (first, kept_first) = known(Make::default(), None);
        let (second, kept_second) = known(Make::default(), None);
        let rack = KeyRack::default();

        rack.plugs_in("First Key", &first);
        rack.plugs_in("Second Key", &second);

        let watched = Watched::of_many(rack, &[kept_first.clone(), kept_second.clone()]);

        watched.sees(KeyStands::Awaits(Proves::Touch));
        first.waits_to_be_asked(TOUCH, 1);
        second.waits_to_be_asked(TOUCH, 1);

        let (chosen, kept_chosen, other, kept_other) = if touches_the_second {
            (&second, &kept_second, &first, &kept_first)
        } else {
            (&first, &kept_first, &second, &kept_second)
        };

        chosen.is_touched();
        watched.is_opened_by(kept_chosen);
        other.waits_to_be_asked(Asked::ToStop, 1);
        other.is_touched();
        watched.closes_silently();

        assert_eq!(chosen.count(&kept_chosen.credential), Some(1));
        assert_eq!(other.count(&kept_other.credential), Some(0));
    }
}

#[test]
fn both_touch_keys_touched_at_once_open_the_lock_once() {
    let (first, kept_first) = known(Make::default(), None);
    let (second, kept_second) = known(Make::default(), None);
    let rack = KeyRack::default();

    rack.plugs_in("First Key", &first);
    rack.plugs_in("Second Key", &second);

    let watched = Watched::of_many(rack, &[kept_first.clone(), kept_second.clone()]);

    watched.sees(KeyStands::Awaits(Proves::Touch));
    first.waits_to_be_asked(TOUCH, 1);
    second.waits_to_be_asked(TOUCH, 1);

    first.is_touched();
    second.is_touched();
    watched.sees(KeyStands::Matched);

    match watched.next() {
        KeyWink::Opens {
            credential, count, ..
        } => {
            assert!(credential == kept_first.credential || credential == kept_second.credential);
            assert_eq!(count, 1);
        }

        other => panic!("{other:?}"),
    }

    watched.closes_silently();
}

#[test]
fn a_pin_key_beside_a_touch_key_can_each_open_the_lock() {
    let pin_make = Make {
        pin: Some("1234"),
        ..Make::default()
    };
    let (touch, kept_touch) = known(Make::default(), None);
    let (pin, kept_pin) = known(pin_make, Some("1234"));
    let rack = KeyRack::default();

    rack.plugs_in("Touch Key", &touch);
    rack.plugs_in("Pin Key", &pin);

    let watched = Watched::of_many(rack, &[kept_touch.clone(), kept_pin.clone()]);

    watched.sees(KeyStands::AwaitsOrWantsPin(Proves::Touch));
    touch.waits_to_be_asked(TOUCH, 1);

    assert!(!pin.asked().contains(&TOUCH));

    touch.is_touched();
    watched.is_opened_by(&kept_touch);
    watched.closes_silently();

    assert_eq!(pin.tries_left(), 8);
    assert_eq!(pin.count(&kept_pin.credential), Some(0));

    let (touch, kept_touch) = known(Make::default(), None);
    let (pin, kept_pin) = known(pin_make, Some("1234"));
    let rack = KeyRack::default();

    rack.plugs_in("Touch Key", &touch);
    rack.plugs_in("Pin Key", &pin);

    let watched = Watched::of_many(rack, &[kept_touch.clone(), kept_pin.clone()]);

    watched.sees(KeyStands::AwaitsOrWantsPin(Proves::Touch));
    touch.waits_to_be_asked(TOUCH, 1);

    watched.watching.tries_pin(Secret::of("1234"));
    watched.sees(KeyStands::TriesPin);
    pin.waits_to_be_asked(TOUCH, 1);
    pin.is_touched();
    watched.is_opened_by(&kept_pin);
    touch.waits_to_be_asked(Asked::ToStop, 1);
    watched.closes_silently();

    assert_eq!(touch.count(&kept_touch.credential), Some(0));
    assert_eq!(pin.count(&kept_pin.credential), Some(1));
}

#[test]
fn two_pin_keys_send_a_pin_to_the_last_plugged_in_alone() {
    let (first, kept_first) = known(
        Make {
            pin: Some("1111"),
            ..Make::default()
        },
        Some("1111"),
    );
    let (second, kept_second) = known(
        Make {
            pin: Some("2222"),
            ..Make::default()
        },
        Some("2222"),
    );
    let rack = KeyRack::default();

    rack.plugs_in("First Key", &first);
    rack.plugs_in("Second Key", &second);

    let watched = Watched::of_many(rack, &[kept_first.clone(), kept_second.clone()]);

    watched.sees(KeyStands::WantsPin);

    let first_tokens = first
        .asked()
        .iter()
        .filter(|asked| **asked == Asked::Token)
        .count();

    watched.watching.tries_pin(Secret::of("9999"));
    watched.sees(KeyStands::TriesPin);
    watched.sees(KeyStands::WrongPin { left: 7 });

    assert_eq!(second.tries_left(), 7);
    assert_eq!(first.tries_left(), 8);
    assert_eq!(
        first
            .asked()
            .iter()
            .filter(|asked| **asked == Asked::Token)
            .count(),
        first_tokens
    );

    watched.watching.tries_pin(Secret::of("1111"));
    watched.sees(KeyStands::TriesPin);
    watched.sees(KeyStands::WrongPin { left: 6 });

    assert_eq!(second.tries_left(), 6);
    assert_eq!(first.tries_left(), 8);
    assert_eq!(
        first
            .asked()
            .iter()
            .filter(|asked| **asked == Asked::Token)
            .count(),
        first_tokens
    );

    watched.rack.pulls_out("Second Key");
    watched.sees(KeyStands::WantsPin);

    watched.watching.tries_pin(Secret::of("1111"));
    watched.sees(KeyStands::TriesPin);
    first.waits_to_be_asked(TOUCH, 1);
    first.is_touched();
    watched.is_opened_by(&kept_first);
    watched.closes_silently();
}

#[test]
fn pulling_out_one_key_leaves_the_other_asked() {
    let (first, kept_first) = known(Make::default(), None);
    let (second, kept_second) = known(Make::default(), None);
    let rack = KeyRack::default();

    rack.plugs_in("First Key", &first);
    rack.plugs_in("Second Key", &second);

    let watched = Watched::of_many(rack, &[kept_first, kept_second.clone()]);

    watched.sees(KeyStands::Awaits(Proves::Touch));
    first.waits_to_be_asked(TOUCH, 1);
    second.waits_to_be_asked(TOUCH, 1);

    watched.rack.pulls_out("First Key");
    second.is_touched();
    watched.is_opened_by(&kept_second);
    watched.closes_silently();

    assert!(!second.asked().contains(&Asked::ToStop));
    assert_eq!(
        second
            .asked()
            .iter()
            .filter(|asked| **asked == TOUCH)
            .count(),
        1
    );
}

#[test]
fn a_blocked_key_beside_a_good_one_leaves_the_good_one_asked() {
    let pin_make = Make {
        pin: Some("1234"),
        ..Make::default()
    };
    let (pin, kept_pin) = known(pin_make, Some("1234"));
    let (good, kept_good) = known(Make::default(), None);
    let rack = KeyRack::default();

    rack.plugs_in("Pin Key", &pin);
    rack.plugs_in("Good Key", &good);

    let watched = Watched::of_many(rack, &[kept_pin, kept_good.clone()]);

    watched.sees(KeyStands::AwaitsOrWantsPin(Proves::Touch));
    good.waits_to_be_asked(TOUCH, 1);

    for left in [7, 6] {
        watched.watching.tries_pin(Secret::of("0000"));
        watched.sees(KeyStands::TriesPin);
        watched.sees(KeyStands::WrongPin { left });
    }

    watched.watching.tries_pin(Secret::of("0000"));
    watched.sees(KeyStands::TriesPin);
    watched.sees(KeyStands::Awaits(Proves::Touch));

    assert!(!good.asked().contains(&Asked::ToStop));

    good.is_touched();
    watched.is_opened_by(&kept_good);
    watched.closes_silently();
}

#[test]
fn a_not_believed_key_or_copy_beside_a_good_one_leaves_the_good_one_asked() {
    let (bad, kept_bad) = known(Make::default(), None);
    let (good, kept_good) = known(Make::default(), None);
    let rack = KeyRack::default();

    bad.lies(Some(Lie::SignsWithAnotherKey));
    rack.plugs_in("Bad Key", &bad);

    let watched = Watched::of_many(rack, &[kept_bad, kept_good.clone()]);

    watched.sees(KeyStands::Awaits(Proves::Touch));
    bad.waits_to_be_asked(TOUCH, 1);
    bad.is_touched();
    watched.sees(KeyStands::NotBelieved);

    watched.rack.plugs_in("Good Key", &good);
    watched.sees(KeyStands::Awaits(Proves::Touch));
    good.waits_to_be_asked(TOUCH, 1);
    good.is_touched();
    watched.is_opened_by(&kept_good);
    watched.closes_silently();

    let (copy, mut kept_copy) = known(Make::default(), None);
    let (good, kept_good) = known(Make::default(), None);
    let rack = KeyRack::default();

    kept_copy.count = 1;
    copy.lies(Some(Lie::CountsNoFurther));
    rack.plugs_in("Copy Key", &copy);
    rack.plugs_in("Good Key", &good);

    let watched = Watched::of_many(rack, &[kept_copy, kept_good.clone()]);

    watched.sees(KeyStands::Awaits(Proves::Touch));
    copy.waits_to_be_asked(TOUCH, 1);
    good.waits_to_be_asked(TOUCH, 1);

    copy.is_touched();
    watched.sees(KeyStands::MayBeACopy);

    assert!(!good.asked().contains(&Asked::ToStop));

    good.is_touched();
    watched.is_opened_by(&kept_good);
    watched.closes_silently();
}

#[test]
fn a_wrong_finger_beside_a_good_key_says_so_and_leaves_both_asked() {
    let finger_make = Make {
        has_finger: true,
        ..Make::default()
    };
    let (finger, kept_finger) = known(finger_make, None);
    let (good, kept_good) = known(Make::default(), None);
    let rack = KeyRack::default();

    finger.reads_the_next_fingers_wrong(1);
    rack.plugs_in("Finger Key", &finger);
    rack.plugs_in("Good Key", &good);

    let watched = Watched::of_many(rack, &[kept_finger, kept_good.clone()]);

    watched.sees(KeyStands::Awaits(Proves::Touch));
    finger.waits_to_be_asked(TOUCH, 1);
    good.waits_to_be_asked(TOUCH, 1);

    finger.is_touched();
    watched.sees(KeyStands::WrongFinger);
    finger.waits_to_be_asked(TOUCH, 2);

    assert!(!good.asked().contains(&Asked::ToStop));

    good.is_touched();
    watched.is_opened_by(&kept_good);
    finger.waits_to_be_asked(Asked::ToStop, 1);
    watched.closes_silently();
}

#[test]
fn resting_and_waking_with_two_keys_calls_both_off_and_asks_both_again() {
    let (first, kept_first) = known(Make::default(), None);
    let (second, kept_second) = known(Make::default(), None);
    let rack = KeyRack::default();

    rack.plugs_in("First Key", &first);
    rack.plugs_in("Second Key", &second);

    let watched = Watched::of_many(rack, &[kept_first.clone(), kept_second.clone()]);

    watched.sees(KeyStands::Awaits(Proves::Touch));
    first.waits_to_be_asked(TOUCH, 1);
    second.waits_to_be_asked(TOUCH, 1);

    watched.watching.rests(true);
    watched.sees(KeyStands::Silent);
    first.waits_to_be_asked(Asked::ToStop, 1);
    second.waits_to_be_asked(Asked::ToStop, 1);

    watched.watching.rests(false);
    watched.sees(KeyStands::Awaits(Proves::Touch));
    first.waits_to_be_asked(TOUCH, 2);
    second.waits_to_be_asked(TOUCH, 2);

    watched.watching.sleeps(true);
    watched.sees(KeyStands::Silent);
    first.waits_to_be_asked(Asked::ToStop, 2);
    second.waits_to_be_asked(Asked::ToStop, 2);

    watched.watching.sleeps(false);
    watched.sees(KeyStands::Awaits(Proves::Touch));
    first.waits_to_be_asked(TOUCH, 3);
    second.waits_to_be_asked(TOUCH, 3);

    second.is_touched();
    watched.is_opened_by(&kept_second);
    first.waits_to_be_asked(Asked::ToStop, 3);
    watched.closes_silently();

    assert_eq!(first.count(&kept_first.credential), Some(0));
}

#[test]
fn a_third_key_plugged_in_while_two_are_asked_joins_them() {
    let (first, kept_first) = known(Make::default(), None);
    let (second, kept_second) = known(Make::default(), None);
    let (third, kept_third) = known(Make::default(), None);
    let rack = KeyRack::default();

    rack.plugs_in("First Key", &first);
    rack.plugs_in("Second Key", &second);

    let watched = Watched::of_many(
        rack,
        &[kept_first.clone(), kept_second.clone(), kept_third.clone()],
    );

    watched.sees(KeyStands::Awaits(Proves::Touch));
    first.waits_to_be_asked(TOUCH, 1);
    second.waits_to_be_asked(TOUCH, 1);

    watched.rack.plugs_in("Third Key", &third);
    third.waits_to_be_asked(TOUCH, 1);

    assert!(!first.asked().contains(&Asked::ToStop));
    assert!(!second.asked().contains(&Asked::ToStop));

    third.is_touched();
    watched.is_opened_by(&kept_third);
    first.waits_to_be_asked(Asked::ToStop, 1);
    second.waits_to_be_asked(Asked::ToStop, 1);
    watched.closes_silently();

    assert_eq!(first.count(&kept_first.credential), Some(0));
    assert_eq!(second.count(&kept_second.credential), Some(0));
}

#[test]
fn dropping_a_watcher_with_two_keys_calls_both_off() {
    let (first, kept_first) = known(Make::default(), None);
    let (second, kept_second) = known(Make::default(), None);
    let rack = KeyRack::default();

    rack.plugs_in("First Key", &first);
    rack.plugs_in("Second Key", &second);

    let watched = Watched::of_many(rack, &[kept_first.clone(), kept_second.clone()]);

    watched.sees(KeyStands::Awaits(Proves::Touch));
    first.waits_to_be_asked(TOUCH, 1);
    second.waits_to_be_asked(TOUCH, 1);

    watched.closes_silently();
    first.waits_to_be_asked(Asked::ToStop, 1);
    second.waits_to_be_asked(Asked::ToStop, 1);

    assert_eq!(first.count(&kept_first.credential), Some(0));
    assert_eq!(second.count(&kept_second.credential), Some(0));
}

#[test]
fn unanswered_limits_are_kept_per_key() {
    let impatient_make = Make {
        patience: Duration::from_millis(1),
        ..Make::default()
    };
    let (impatient, kept_impatient) = known(impatient_make, None);
    let (good, kept_good) = known(Make::default(), None);
    let rack = KeyRack::default();

    rack.plugs_in("Impatient Key", &impatient);
    rack.plugs_in("Good Key", &good);

    let watched = Watched::of_many(rack, &[kept_impatient, kept_good]);

    watched.sees(KeyStands::Awaits(Proves::Touch));
    good.waits_to_be_asked(TOUCH, 1);
    impatient.waits_to_be_asked(TOUCH, 8);

    watched.rack.pulls_out("Good Key");
    watched.sees(KeyStands::Silent);
    watched.closes_silently();

    assert_eq!(
        impatient
            .asked()
            .iter()
            .filter(|asked| **asked == TOUCH)
            .count(),
        8
    );
    assert_eq!(
        good.asked().iter().filter(|asked| **asked == TOUCH).count(),
        1
    );
}

#[test]
fn a_key_signs_the_challenge_of_who_decides_and_is_asked_again_where_that_was_refused() {
    let (soft, kept) = known(Make::default(), None);
    let rack = KeyRack::default();
    let (tells, heard) = channel();
    let wanted = vec![kept.clone()];

    rack.plugs_in("Soft Key", &soft);

    let watching = rack
        .keyholes()
        .watched_for(
            move || wanted,
            || Some([5; 32]),
            move |wink| {
                let _ = tells.send(wink);
            },
        )
        .unwrap();
    let signed = || {
        loop {
            if let KeyWink::Opens { signed, count, .. } = heard.recv_timeout(SOON).unwrap() {
                return (signed, count);
            }
        }
    };

    soft.is_touched();

    let (first, count) = signed();

    assert_eq!(vde_fido::verified(&first, &kept, &[5; 32]), Ok(count));
    assert!(vde_fido::verified(&first, &kept, &[6; 32]).is_err());

    watching.asks_again();
    soft.is_touched();

    assert!(signed().1 > count);
}

#[test]
fn where_nobody_sets_a_challenge_no_key_is_asked() {
    let (soft, kept) = known(Make::default(), None);
    let rack = KeyRack::default();

    rack.plugs_in("Soft Key", &soft);

    let _watching = rack
        .keyholes()
        .watched_for(move || vec![kept], || None, |_| {})
        .unwrap();

    thread::sleep(A_WHILE);

    assert!(!soft.asked().contains(&TOUCH));
}

#[test]
fn a_key_that_has_got_a_pin_since_is_added_again_in_place_of_what_a_touch_alone_opened() {
    let (soft, kept) = known(Make::default(), None);
    let rack = KeyRack::default();

    soft.is_given_the_pin("1234");
    rack.plugs_in("Soft Key", &soft);
    soft.is_touched();

    let (enrolment, heard) = enrols(&rack, vec![kept.clone()]);

    assert_eq!(
        heard.recv_timeout(SOON).unwrap(),
        Enrolling::WantsPin { left: None }
    );

    enrolment.tries_pin(Secret::of("1234"));

    let made = loop {
        match heard.recv_timeout(SOON).unwrap() {
            Enrolling::Made { key, instead_of } => break (key, instead_of),
            Enrolling::Awaits { .. } => {}
            other => panic!("{other:?}"),
        }
    };

    assert!(made.0.asks_who);
    assert_eq!(made.1, Some(kept.credential));
}
