use std::{
    sync::mpsc::{Receiver, channel},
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
        let (tells, heard) = channel();

        let wanted = vec![kept.clone()];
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
            KeyWink::Opens { credential, count } => {
                assert_eq!(credential, kept.credential);
                assert!(count > kept.count);
            }

            other => panic!("{other:?}"),
        }
    }

    fn hears_nothing(&self) {
        assert!(self.heard.recv_timeout(A_WHILE).is_err());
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
            Enrolling::Made(kept) => break kept,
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
    watched.sees(KeyStands::Awaits(Proves::Touch));
    watched.sees(KeyStands::WrongPin { left: 7 });

    watched.watching.tries_pin(Secret::of("1234"));
    watched.sees(KeyStands::Awaits(Proves::Touch));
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
        watched.sees(KeyStands::Awaits(Proves::Touch));
        watched.sees(KeyStands::WrongPin { left });
    }

    watched.watching.tries_pin(Secret::of("0000"));
    watched.sees(KeyStands::Awaits(Proves::Touch));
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
        Enrolling::Made(kept) => {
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

    let Enrolling::Made(kept) = next() else {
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
