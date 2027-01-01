use std::{
    sync::mpsc::{Receiver, channel},
    time::Duration,
};

use crate::fingers::{
    Finger, FingerError, Fprint, Scan, Slip, Taken, Touched, Watching, Wink, stand_in::StandIn,
};

const SOON: Duration = Duration::from_secs(20);
const LONG_ENOUGH_TO_HAVE_COME: Duration = Duration::from_millis(500);

fn watched(door: &Fprint) -> (Watching, Receiver<Wink>) {
    let (tells, told) = channel();
    let watching = door.watched(move |wink| {
        let _ = tells.send(wink);
    });

    (watching, told)
}

fn stands(told: &Receiver<Wink>) -> Touched {
    loop {
        match told.recv_timeout(SOON).unwrap() {
            Wink::Stands(touched) => return touched,
            Wink::Woke => {}
        }
    }
}

fn says_nothing(told: &Receiver<Wink>) {
    let heard = told.recv_timeout(LONG_ENOUGH_TO_HAVE_COME);

    assert!(heard.is_err(), "{heard:?}");
}

fn listening(name: &str) -> (StandIn, Watching, Receiver<Wink>) {
    let fprintd = StandIn::new(name);
    let (watching, told) = watched(&fprintd.door());

    assert_eq!(stands(&told), Touched::Listening(Scan::Press));
    (fprintd, watching, told)
}

#[test]
#[ignore = "needs dbus-daemon"]
fn an_enrolled_finger_matches_and_the_reader_is_given_back() {
    let (fprintd, _watching, told) = listening("finger-match");

    fprintd.touches("verify-match");

    assert_eq!(stands(&told), Touched::Matched);
    assert!(!fprintd.is_claimed());
    assert_eq!(
        fprintd.calls(),
        [
            "GetDefaultDevice",
            "ListEnrolledFingers()",
            "Claim()",
            "VerifyStart(any)",
            "VerifyStop",
            "Release",
        ]
    );
}

#[test]
#[ignore = "needs dbus-daemon"]
fn a_reading_that_went_wrong_is_said_and_asked_again_by_the_reader_itself() {
    let fprintd = StandIn::new("finger-retries");

    fprintd.has_a_swipe_reader();

    let (_watching, told) = watched(&fprintd.door());

    assert_eq!(stands(&told), Touched::Listening(Scan::Swipe));

    for (result, slip) in [
        ("verify-retry-scan", Slip::Unread),
        ("verify-swipe-too-short", Slip::TooShort),
        ("verify-finger-not-centered", Slip::NotCentred),
        ("verify-remove-and-retry", Slip::StillThere),
    ] {
        fprintd.touches(result);

        assert_eq!(stands(&told), Touched::Slipped(slip));
    }

    assert!(fprintd.is_claimed());

    fprintd.touches("verify-match");

    assert_eq!(stands(&told), Touched::Matched);
}

#[test]
#[ignore = "needs dbus-daemon"]
fn the_fifth_wrong_finger_ends_it_and_sleep_does_not_start_it_over() {
    let (fprintd, watching, told) = listening("finger-wrong");

    for tried in 1..=4 {
        fprintd.touches("verify-no-match");
        fprintd.waits_for("VerifyStart(any)", tried + 1);
    }

    assert_eq!(stands(&told), Touched::NotThatOne);

    fprintd.touches("verify-no-match");

    assert_eq!(stands(&told), Touched::GivenUp);
    assert!(!fprintd.is_claimed());

    watching.rests(true);
    watching.rests(false);
    fprintd.falls_asleep(true);
    fprintd.falls_asleep(false);

    assert_eq!(told.recv_timeout(SOON).unwrap(), Wink::Woke);

    says_nothing(&told);

    assert!(!fprintd.is_claimed());
}

#[test]
#[ignore = "needs dbus-daemon"]
fn a_match_counts_only_from_who_owns_the_name_of_fprintd() {
    let (fprintd, _watching, told) = listening("finger-stranger");

    fprintd.stranger_says("verify-match");

    says_nothing(&told);

    assert!(fprintd.is_claimed());

    fprintd.touches("verify-match");

    assert_eq!(stands(&told), Touched::Matched);
}

#[test]
#[ignore = "needs dbus-daemon"]
fn an_owner_of_the_name_who_is_not_root_is_not_believed() {
    let fprintd = StandIn::new("finger-not-root");
    let (_watching, told) = watched(&fprintd.door_for_the_one_of(0));

    says_nothing(&told);

    assert!(fprintd.calls().is_empty(), "{:?}", fprintd.calls());
}

#[test]
#[ignore = "needs dbus-daemon"]
fn a_result_that_is_not_a_match_that_is_done_opens_nothing() {
    let (fprintd, _watching, told) = listening("finger-odd");

    fprintd.says("VerifyStatus", "verify-match", false);
    fprintd.says("VerifyStatus", "match", true);
    fprintd.says("VerifyStatus", "enroll-completed", true);
    fprintd.says("EnrollStatus", "verify-match", true);

    assert_eq!(stands(&told), Touched::Silent);
    assert!(!matches!(
        told.recv_timeout(LONG_ENOUGH_TO_HAVE_COME),
        Ok(Wink::Stands(Touched::Matched))
    ));
}

#[test]
#[ignore = "needs dbus-daemon"]
fn an_unplugged_reader_is_let_go_of_and_not_asked_about_again() {
    let (fprintd, watching, told) = listening("finger-unplugged");

    fprintd.unplugs();

    assert_eq!(stands(&told), Touched::Silent);

    says_nothing(&told);

    watching.rests(true);
    watching.rests(false);
    fprintd.waits_for("GetDefaultDevice", 2);
    says_nothing(&told);

    assert_eq!(
        fprintd
            .calls()
            .iter()
            .filter(|call| *call == "GetDefaultDevice")
            .count(),
        2
    );
}

#[test]
#[ignore = "needs dbus-daemon"]
fn without_a_reader_or_an_enrolled_finger_it_is_asked_once_and_nothing_is_shown() {
    for (name, prepared) in [
        ("finger-no-reader", StandIn::has_no_reader as fn(&StandIn)),
        ("finger-none-enrolled", |fprintd: &StandIn| {
            fprintd.knows(&[])
        }),
    ] {
        let fprintd = StandIn::new(name);

        prepared(&fprintd);

        let (watching, told) = watched(&fprintd.door());

        fprintd.waits_for("GetDefaultDevice", 1);
        watching.rests(true);
        watching.rests(false);

        says_nothing(&told);

        assert_eq!(
            fprintd
                .calls()
                .iter()
                .filter(|call| *call == "GetDefaultDevice")
                .count(),
            1
        );
        assert!(!fprintd.is_claimed());
    }
}

#[test]
#[ignore = "needs dbus-daemon"]
fn a_daemon_that_dies_opens_nothing_and_is_taken_up_again_when_it_is_back() {
    let (mut fprintd, _watching, told) = listening("finger-dies");

    fprintd.dies();

    assert_eq!(stands(&told), Touched::Silent);

    fprintd.comes_back();

    assert_eq!(stands(&told), Touched::Listening(Scan::Press));

    fprintd.touches("verify-match");

    assert_eq!(stands(&told), Touched::Matched);
}

#[test]
#[ignore = "needs dbus-daemon"]
fn the_reader_is_given_back_while_the_screens_rest_and_while_the_computer_sleeps() {
    let (fprintd, watching, told) = listening("finger-rests");

    watching.rests(true);

    assert_eq!(stands(&told), Touched::Silent);
    assert!(!fprintd.is_claimed());

    watching.rests(false);

    assert_eq!(stands(&told), Touched::Listening(Scan::Press));

    fprintd.falls_asleep(true);

    assert_eq!(stands(&told), Touched::Silent);
    assert!(!fprintd.is_claimed());

    fprintd.falls_asleep(false);

    assert_eq!(told.recv_timeout(SOON).unwrap(), Wink::Woke);
    assert_eq!(stands(&told), Touched::Listening(Scan::Press));
    assert!(fprintd.is_claimed());
}

#[test]
#[ignore = "needs dbus-daemon"]
fn a_reader_that_another_program_has_is_taken_once_it_is_free() {
    let fprintd = StandIn::new("finger-busy");

    fprintd.is_busy(true);

    let (_watching, told) = watched(&fprintd.door());

    fprintd.waits_for("Claim()", 1);
    says_nothing(&told);
    fprintd.is_busy(false);

    assert_eq!(stands(&told), Touched::Listening(Scan::Press));
}

#[test]
#[ignore = "needs dbus-daemon"]
fn the_reader_is_given_back_once_nobody_watches_any_more() {
    let (fprintd, watching, _told) = listening("finger-stopped");

    drop(watching);
    fprintd.waits_for("Release", 1);

    assert!(!fprintd.is_claimed());
}

#[test]
#[ignore = "needs dbus-daemon"]
fn a_finger_is_taken_in_stage_by_stage_listed_and_removed() {
    let fprintd = StandIn::new("finger-enroll");

    fprintd.knows(&[]);

    let door = fprintd.door();
    let (tells, told) = channel();

    assert!(door.enrolled().unwrap().fingers.is_empty());

    let _enrolment = door.enrols(Finger::LeftThumb, move |taken| {
        let _ = tells.send(taken);
    });
    let heard = || told.recv_timeout(SOON).unwrap();

    assert!(matches!(heard(), Ok(Taken::Stage { done: 0, of: 3 })));

    fprintd.says("EnrollStatus", "enroll-stage-passed", false);

    assert!(matches!(heard(), Ok(Taken::Stage { done: 1, of: 3 })));

    fprintd.says("EnrollStatus", "enroll-swipe-too-short", false);

    assert!(matches!(heard(), Ok(Taken::Slipped(Slip::TooShort))));

    fprintd.knows(&["left-thumb"]);
    fprintd.says("EnrollStatus", "enroll-completed", true);

    assert!(matches!(heard(), Ok(Taken::All)));

    assert!(!fprintd.is_claimed());
    assert_eq!(door.enrolled().unwrap().fingers, [Finger::LeftThumb]);

    door.forgets(Finger::LeftThumb).unwrap();

    assert!(door.enrolled().unwrap().fingers.is_empty());
    assert!(!fprintd.is_claimed());
}

#[test]
#[ignore = "needs dbus-daemon"]
fn a_finger_that_cannot_be_taken_in_says_why_and_the_reader_is_given_back() {
    let fprintd = StandIn::new("finger-enroll-fails");
    let door = fprintd.door();

    for (round, (result, is_expected)) in [
        (
            "enroll-duplicate",
            (|error| matches!(error, FingerError::Duplicate)) as fn(&FingerError) -> bool,
        ),
        ("enroll-data-full", |error| {
            matches!(error, FingerError::Full)
        }),
        ("enroll-failed", |error| {
            matches!(error, FingerError::NotTakenIn)
        }),
        ("enroll-disconnected", |error| {
            matches!(error, FingerError::Unplugged)
        }),
    ]
    .into_iter()
    .enumerate()
    {
        let (tells, told) = channel();
        let _enrolment = door.enrols(Finger::RightThumb, move |taken| {
            let _ = tells.send(taken);
        });

        assert!(matches!(
            told.recv_timeout(SOON).unwrap(),
            Ok(Taken::Stage { .. })
        ));

        fprintd.says("EnrollStatus", result, true);

        let Err(error) = told.recv_timeout(SOON).unwrap() else {
            panic!("{result} was taken");
        };

        assert!(is_expected(&error), "{result}: {error:?}");

        fprintd.waits_for("Release", round + 1);
    }
}

#[test]
#[ignore = "needs dbus-daemon"]
fn an_enrolment_that_is_dropped_stops_and_gives_the_reader_back() {
    let fprintd = StandIn::new("finger-enroll-dropped");
    let (tells, told) = channel();

    let enrolment = fprintd.door().enrols(Finger::RightThumb, move |taken| {
        let _ = tells.send(taken);
    });

    told.recv_timeout(SOON).unwrap().unwrap();
    drop(enrolment);
    fprintd.waits_for("EnrollStop", 1);
    fprintd.waits_for("Release", 1);

    assert!(told.recv_timeout(LONG_ENOUGH_TO_HAVE_COME).is_err());
}
