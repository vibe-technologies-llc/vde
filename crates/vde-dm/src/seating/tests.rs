use std::{
    cell::RefCell,
    collections::HashSet,
    io::Read,
    os::unix::net::UnixStream,
    rc::Rc,
    sync::{Arc, mpsc::channel},
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use vde_greet::{Desktop, Ending, NotShown, Secret, ToASession, Wire};
use vde_password::{People, Person};

use super::{Elsewhere, Event, Machine, Seating};
use crate::{
    desktops::Found,
    error::Error,
    handing::Held,
    signed_in::SignedIn,
    threshold::{Chosen, Proof},
};

const ADA: u32 = 1000;
const BEN: u32 = 1001;
const LATER: Duration = Duration::from_secs(3);

#[derive(Default)]
struct Seen {
    front: Option<u32>,
    stuck: HashSet<u32>,
    elsewhere: Vec<Elsewhere>,
    done: Vec<String>,
}

#[derive(Clone, Default)]
struct FakeComputer(Rc<RefCell<Seen>>);

struct Trial {
    seating: Seating<FakeComputer>,
    computer: FakeComputer,
    signed_in: SignedIn,
    last: Arc<Mutex<Option<Ending>>>,
    now: Instant,
}

impl FakeComputer {
    fn does(&self, done: String) {
        self.0.borrow_mut().done.push(done);
    }

    fn done(&self) -> Vec<String> {
        std::mem::take(&mut self.0.borrow_mut().done)
    }

    fn goes_to(&self, console: u32) {
        self.0.borrow_mut().front = Some(console);
    }

    fn cannot_show(&self, console: u32) {
        self.0.borrow_mut().stuck.insert(console);
    }
}

impl Machine for FakeComputer {
    fn front_console(&self) -> Option<u32> {
        self.0.borrow().front
    }

    fn shows(&mut self, console: u32) -> bool {
        self.does(format!("shows {console}"));

        let is_stuck = self.0.borrow().stuck.contains(&console);

        if !is_stuck {
            self.goes_to(console);
        }

        !is_stuck
    }

    fn blanks(&mut self, console: u32) {
        self.does(format!("blanks {console}"));
    }

    fn elsewhere(&self) -> Vec<Elsewhere> {
        self.0.borrow().elsewhere.clone()
    }

    fn begins_the_screen(&mut self, console: u32) {
        self.does(format!("login screen on {console}"));
    }

    fn ends_the_screen(&mut self) {
        self.does("ends the login screen".to_owned());
    }

    fn begins_a_session(&mut self, console: u32, chosen: Chosen) {
        self.does(format!("session of {} on {console}", chosen.person.name));
    }

    fn hands_over(&mut self, console: u32, person: &Person, held: Held) {
        self.does(format!(
            "key of {} for {console}, made of {}",
            person.name,
            held.password.reveal()
        ));
    }

    fn forgets_the_key(&mut self, number: u32) {
        self.does(format!("forgets the key of {number}"));
    }

    fn waits_before_another_try(&mut self) {}
}

impl Trial {
    fn new() -> Self {
        let computer = FakeComputer::default();
        let signed_in = SignedIn::default();
        let last: Arc<Mutex<Option<Ending>>> = Arc::default();

        Self {
            seating: Seating::new(computer.clone(), signed_in.clone(), Arc::clone(&last)),
            computer,
            signed_in,
            last,
            now: Instant::now(),
        }
    }

    fn with_ada_in() -> Self {
        let mut trial = Self::new();

        trial.seating.starts(None, trial.now).unwrap();
        trial.chooses("ada", ADA);
        trial.computer.done();
        trial
    }

    fn hears(&mut self, event: Event) -> crate::error::Result<()> {
        self.now += LATER;
        self.seating.hears(event, self.now)
    }

    fn chooses(&mut self, name: &str, number: u32) {
        self.hears(Event::ScreenEnded {
            chosen: Some(chosen(name, number)),
        })
        .unwrap();
    }

    fn asks_from(&mut self, console: u32) -> ToASession {
        let (answers, answered) = channel();

        self.hears(Event::Asks { console, answers }).unwrap();
        answered.try_recv().unwrap()
    }

    fn ends(&mut self, console: u32, name: &str) {
        self.hears(Event::SessionEnded {
            console,
            ending: Ending {
                user: name.to_owned(),
                desktop: "VDE".to_owned(),
                ended_at_once: false,
            },
        })
        .unwrap();
    }

    fn lock_of(&self, console: u32) -> UnixStream {
        let (ours, theirs) = UnixStream::pair().unwrap();

        theirs.set_nonblocking(true).unwrap();
        self.signed_in.lock_waits(console, Wire::over(ours));
        theirs
    }
}

fn chosen(name: &str, number: u32) -> Chosen {
    Chosen {
        person: People::read(&format!("{name}:x:{number}:{number}::/home/{name}:/bin/sh"))
            .named(name)
            .unwrap()
            .clone(),
        found: Found {
            desktop: Desktop {
                id: "vde".to_owned(),
                name: "VDE".to_owned(),
                speaks_x11: false,
            },
            begins_with: "/usr/bin/vde-session".to_owned(),
            names: "VDE".to_owned(),
        },
        proof: Proof::Password {
            typed: Secret::of("right"),
            former: None,
        },
    }
}

fn was_told_to_open(lock: &mut UnixStream) -> bool {
    let mut said = Vec::new();

    let _ = lock.read_to_end(&mut said);

    !said.is_empty()
}

const fn refused(why: NotShown) -> ToASession {
    ToASession::NotShown(why)
}

#[test]
fn the_first_login_screen_is_on_console_seven_and_its_session_begins_where_it_was() {
    let mut trial = Trial::new();

    trial.seating.starts(None, trial.now).unwrap();

    assert_eq!(
        trial.computer.done(),
        ["blanks 7", "shows 7", "login screen on 7"]
    );

    trial.chooses("ada", ADA);

    assert_eq!(
        trial.computer.done(),
        ["blanks 7", "shows 7", "session of ada on 7"]
    );
    assert_eq!(trial.signed_in.console_of(ADA), Some(7));
}

#[test]
fn the_login_screen_comes_beside_a_session_that_asks_for_it_which_stays_open() {
    let mut trial = Trial::with_ada_in();

    assert_eq!(trial.asks_from(7), ToASession::Shown);
    assert_eq!(
        trial.computer.done(),
        ["blanks 8", "shows 8", "login screen on 8"]
    );
    assert_eq!(trial.signed_in.console_of(ADA), Some(7));

    trial.computer.goes_to(7);

    assert_eq!(trial.asks_from(7), ToASession::Shown);
    assert_eq!(trial.computer.done(), ["shows 8"]);
}

#[test]
fn only_the_session_in_front_may_ask_and_not_again_at_once() {
    let mut trial = Trial::with_ada_in();

    trial.computer.goes_to(2);

    assert_eq!(trial.asks_from(7), refused(NotShown::NotInFront));

    trial.computer.goes_to(9);

    assert_eq!(trial.asks_from(9), refused(NotShown::NotInFront));
    assert!(trial.computer.done().is_empty());

    trial.computer.goes_to(7);

    assert_eq!(trial.asks_from(7), ToASession::Shown);

    trial.computer.goes_to(7);
    trial.computer.done();

    let (answers, answered) = channel();

    trial
        .seating
        .hears(
            Event::Asks {
                console: 7,
                answers,
            },
            trial.now + Duration::from_millis(500),
        )
        .unwrap();

    assert_eq!(answered.try_recv().unwrap(), refused(NotShown::TooSoon));
    assert!(trial.computer.done().is_empty());
}

#[test]
fn a_console_that_somebody_else_sits_at_is_left_to_them_and_none_left_is_said() {
    let mut trial = Trial::with_ada_in();
    let sits = |console| Elsewhere {
        number: 1002,
        console,
        is_graphical: false,
    };

    trial.computer.0.borrow_mut().elsewhere = vec![sits(8), sits(9)];

    assert_eq!(trial.asks_from(7), ToASession::Shown);
    assert_eq!(
        trial.computer.done(),
        ["blanks 10", "shows 10", "login screen on 10"]
    );

    let mut trial = Trial::with_ada_in();

    trial.computer.0.borrow_mut().elsewhere = (8..=12).map(sits).collect();

    assert_eq!(trial.asks_from(7), refused(NotShown::NoFreeConsole));
    assert!(trial.computer.done().is_empty());
}

#[test]
fn a_console_that_does_not_come_leaves_who_asked_where_they_are() {
    let mut trial = Trial::with_ada_in();

    trial.computer.cannot_show(8);

    assert_eq!(trial.asks_from(7), refused(NotShown::DidNotCome));
    assert_eq!(trial.computer.done(), ["blanks 8", "shows 8", "shows 7"]);
    assert_eq!(trial.signed_in.console_of(ADA), Some(7));
}

#[test]
fn who_is_signed_in_comes_back_to_their_session_which_is_opened_once_it_is_in_front() {
    let mut trial = Trial::with_ada_in();

    let mut lock = trial.lock_of(7);

    trial.asks_from(7);
    trial.computer.done();

    assert!(!was_told_to_open(&mut lock));

    trial.chooses("ada", ADA);

    assert_eq!(
        trial.computer.done(),
        ["shows 7", "key of ada for 7, made of right"]
    );
    assert!(was_told_to_open(&mut lock));
    assert_eq!(trial.signed_in.console_of(ADA), Some(7));
}

#[test]
fn a_key_or_a_finger_opens_the_lock_of_its_own_person_and_hands_over_no_key_of_the_keyring() {
    for (proof, opens) in [(Proof::WithoutAPassword, true), (Proof::NotAskedFor, false)] {
        let mut trial = Trial::with_ada_in();

        trial.asks_from(7);
        trial.computer.done();

        let mut lock = trial.lock_of(7);

        trial
            .hears(Event::ScreenEnded {
                chosen: Some(Chosen {
                    proof,
                    ..chosen("ada", ADA)
                }),
            })
            .unwrap();

        assert_eq!(was_told_to_open(&mut lock), opens);
        assert!(
            !trial
                .computer
                .done()
                .iter()
                .any(|done| done.starts_with("key of"))
        );
    }
}

#[test]
fn a_session_whose_console_does_not_come_is_not_opened_and_the_login_screen_returns() {
    let mut trial = Trial::with_ada_in();

    let mut lock = trial.lock_of(7);

    trial.asks_from(7);
    trial.computer.done();
    trial.computer.cannot_show(7);
    trial.chooses("ada", ADA);

    assert_eq!(
        trial.computer.done(),
        ["shows 7", "blanks 8", "shows 8", "login screen on 8"]
    );
    assert!(!was_told_to_open(&mut lock));
}

#[test]
fn somebody_else_gets_a_session_of_their_own_and_nobody_elses_lock_is_opened() {
    let mut trial = Trial::with_ada_in();

    let mut lock = trial.lock_of(7);

    trial.asks_from(7);
    trial.computer.done();
    trial.chooses("ben", BEN);

    assert_eq!(
        trial.computer.done(),
        ["blanks 8", "shows 8", "session of ben on 8"]
    );
    assert!(!was_told_to_open(&mut lock));
    assert_eq!(
        (
            trial.signed_in.console_of(ADA),
            trial.signed_in.console_of(BEN)
        ),
        (Some(7), Some(8))
    );

    trial.asks_from(8);
    trial.computer.done();
    trial.chooses("ada", ADA);

    assert_eq!(
        trial.computer.done(),
        ["shows 7", "key of ada for 7, made of right"]
    );
    assert!(was_told_to_open(&mut lock));
}

#[test]
fn who_has_a_desktop_open_elsewhere_is_brought_to_it_and_gets_no_second_one() {
    let mut trial = Trial::with_ada_in();

    trial.computer.0.borrow_mut().elsewhere = vec![Elsewhere {
        number: BEN,
        console: 3,
        is_graphical: true,
    }];
    trial.asks_from(7);
    trial.computer.done();
    trial.chooses("ben", BEN);

    assert_eq!(trial.computer.done(), ["shows 3"]);
    assert_eq!(trial.signed_in.console_of(BEN), None);
}

#[test]
fn a_session_that_ends_in_front_brings_the_login_screen_and_leaves_the_others() {
    let mut trial = Trial::with_ada_in();

    trial.asks_from(7);
    trial.chooses("ben", BEN);
    trial.computer.done();
    trial.ends(8, "ben");

    assert_eq!(
        trial.computer.done(),
        [
            "forgets the key of 1001",
            "blanks 8",
            "shows 8",
            "login screen on 8"
        ]
    );
    assert_eq!(trial.signed_in.console_of(ADA), Some(7));
    assert_eq!(trial.last.lock().as_ref().unwrap().user, "ben");
}

#[test]
fn a_session_that_ends_in_the_background_changes_nothing_on_the_screen() {
    let mut trial = Trial::with_ada_in();

    trial.asks_from(7);
    trial.chooses("ben", BEN);
    trial.computer.done();
    trial.ends(7, "ada");

    assert_eq!(trial.computer.done(), ["forgets the key of 1000"]);
    assert_eq!(trial.signed_in.console_of(BEN), Some(8));
    assert!(trial.last.lock().is_none());
}

#[test]
fn a_login_screen_that_waits_is_begun_anew_when_the_session_in_front_ends() {
    let mut trial = Trial::with_ada_in();

    trial.asks_from(7);
    trial.computer.goes_to(7);
    trial.computer.done();
    trial.ends(7, "ada");

    assert_eq!(
        trial.computer.done(),
        ["forgets the key of 1000", "ends the login screen"]
    );

    trial.hears(Event::ScreenEnded { chosen: None }).unwrap();

    assert_eq!(
        trial.computer.done(),
        ["blanks 7", "shows 7", "login screen on 7"]
    );
}

#[test]
fn a_login_screen_that_fails_again_and_again_ends_no_session_and_shows_one() {
    let mut trial = Trial::with_ada_in();

    trial.asks_from(7);

    for _ in 0..5 {
        trial.computer.done();
        trial
            .seating
            .hears(Event::ScreenEnded { chosen: None }, trial.now)
            .unwrap();
    }

    assert_eq!(trial.computer.done(), ["shows 7"]);
    assert_eq!(trial.signed_in.console_of(ADA), Some(7));

    trial.now += LATER;

    assert_eq!(trial.asks_from(7), ToASession::Shown);
}

#[test]
fn a_failing_login_screen_goes_back_only_to_a_session_that_locked_itself_to_ask_for_it() {
    let fails_five_times = |trial: &mut Trial| {
        let mut told = Ok(());

        for _ in 0..5 {
            trial.computer.done();
            told = trial
                .seating
                .hears(Event::ScreenEnded { chosen: None }, trial.now);
        }

        assert!(told.is_ok());
        trial.computer.done()
    };
    let mut trial = Trial::with_ada_in();

    trial.asks_from(7);
    trial.chooses("ben", BEN);
    trial.ends(8, "ben");

    assert_eq!(fails_five_times(&mut trial), ["shows 7"]);

    let mut trial = Trial::new();

    trial.signed_in.enters(7, "ada", ADA);
    trial.computer.goes_to(8);
    trial.seating.starts(None, trial.now).unwrap();

    assert_eq!(fails_five_times(&mut trial), ["shows 1"]);
    assert_eq!(trial.signed_in.console_of(ADA), Some(7));
}

#[test]
fn with_nobody_in_a_login_screen_that_fails_again_and_again_leaves_the_text_console() {
    let mut trial = Trial::new();

    trial.seating.starts(None, trial.now).unwrap();

    let mut told = Ok(());

    for _ in 0..5 {
        trial.computer.done();
        told = trial
            .seating
            .hears(Event::ScreenEnded { chosen: None }, trial.now);
    }

    assert!(matches!(told, Err(Error::ScreenGaveUp)));
    assert_eq!(trial.computer.done(), ["shows 1"]);
}

#[test]
fn a_login_screen_that_dies_behind_a_session_one_went_back_to_stays_away() {
    let mut trial = Trial::with_ada_in();

    trial.asks_from(7);
    trial.computer.goes_to(7);
    trial.computer.done();
    trial.hears(Event::ScreenEnded { chosen: None }).unwrap();

    assert!(trial.computer.done().is_empty());
}

#[test]
fn started_again_beside_open_sessions_it_leaves_them_alone_and_fills_a_blank_console() {
    for (front, done) in [
        (7, vec![]),
        (1, vec![]),
        (8, vec!["blanks 8", "shows 8", "login screen on 8"]),
    ] {
        let mut trial = Trial::new();

        trial.signed_in.enters(7, "ada", ADA);
        trial.computer.goes_to(front);
        trial.seating.starts(None, trial.now).unwrap();

        assert_eq!(trial.computer.done(), done, "{front}");
    }
}
