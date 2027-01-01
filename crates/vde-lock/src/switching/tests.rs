use std::{
    env, fs,
    os::unix::net::{UnixListener, UnixStream},
    path::PathBuf,
    process,
    sync::{
        Arc,
        mpsc::{Receiver, channel},
    },
    thread,
    time::{Duration, Instant},
};

use rustix::process::getuid;
use vde_greet::{FromASession, NotShown, ToASession, Wire};
use vde_status::SigningIn;

use super::{Stands, Switching};
use crate::{finger::Finger, security_key::SecurityKeyWay};

const SOON: Duration = Duration::from_secs(20);
const A_WHILE: Duration = Duration::from_millis(300);

pub struct Manager {
    asked: Receiver<(Wire<UnixStream>, FromASession)>,
    path: PathBuf,
}

impl Manager {
    pub fn new(name: &str) -> Self {
        let path = env::temp_dir().join(format!("vde-switching-{name}-{}", process::id()));
        let _ = fs::remove_file(&path);

        let listener = UnixListener::bind(&path).unwrap();
        let (heard, asked) = channel();

        thread::spawn(move || {
            for stream in listener.incoming() {
                let mut wire = Wire::over(stream.unwrap());

                let Ok(asked) = wire.hear::<FromASession>() else {
                    continue;
                };

                if asked == FromASession::AsksWhetherAnotherCanSignIn {
                    wire.say(&ToASession::Offers(true)).unwrap();
                } else if heard.send((wire, asked)).is_err() {
                    return;
                }
            }
        });

        Self { asked, path }
    }

    pub fn switching(&self) -> Switching {
        Switching::new(
            SigningIn::at(&self.path, getuid().as_raw()),
            Arc::new(Finger::new(None)),
            Arc::new(SecurityKeyWay::new(None)),
        )
    }

    pub fn waits_for_the_lock(&self) -> Wire<UnixStream> {
        let (wire, asked) = self.asked.recv_timeout(SOON).unwrap();

        assert_eq!(asked, FromASession::WaitsToBeOpened);
        wire
    }

    pub fn is_asked_for_the_screen(&self) -> Wire<UnixStream> {
        let (wire, asked) = self.asked.recv_timeout(SOON).unwrap();

        assert_eq!(asked, FromASession::AsksForTheLoginScreen);
        wire
    }

    fn is_left_alone(&self) -> bool {
        self.asked.recv_timeout(A_WHILE).is_err()
    }
}

impl Drop for Manager {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

fn shown_on(switching: &Switching) -> Receiver<Stands> {
    let (tells, told) = channel();

    switching.shows_on(move |stands| tells.send(stands).is_ok());
    told
}

fn waits_until(told: &Receiver<Stands>, is_so: impl Fn(Stands) -> bool) -> Stands {
    loop {
        let stands = told.recv_timeout(SOON).unwrap();

        if is_so(stands) {
            return stands;
        }
    }
}

#[test]
fn the_login_screen_is_asked_for_only_once_the_lock_covers_every_screen() {
    let manager = Manager::new("order");
    let switching = manager.switching();
    let now = Instant::now();

    switching.begins(|| {});

    let _waits = manager.waits_for_the_lock();

    switching.another_is_wanted(now);

    assert!(manager.is_left_alone());
    assert!(!switching.is_asking());

    switching.is_covered(now + Duration::from_secs(1));

    assert!(switching.is_asking());
    assert!(switching.keeps_the_readers_away());

    let mut asks = manager.is_asked_for_the_screen();

    switching.another_is_wanted(now);

    assert!(manager.is_left_alone());

    let told = shown_on(&switching);

    asks.say(&ToASession::Shown).unwrap();
    waits_until(&told, |stands| !stands.is_asking && !stands.has_failed);

    assert!(switching.keeps_the_readers_away());

    switching.is_in_front(false);

    assert!(switching.keeps_the_readers_away());

    switching.is_in_front(true);

    assert!(!switching.keeps_the_readers_away());
}

#[test]
fn a_wish_the_lock_did_not_answer_in_time_or_that_it_was_opened_before_is_forgotten() {
    let manager = Manager::new("forgotten");
    let switching = manager.switching();
    let now = Instant::now();

    switching.begins(|| {});

    let _waits = manager.waits_for_the_lock();

    switching.another_is_wanted(now);
    switching.is_covered(now + Duration::from_secs(6));

    assert!(manager.is_left_alone());

    switching.begins(|| {});

    let _waits = manager.waits_for_the_lock();

    switching.another_is_wanted(now);

    assert!(switching.opens());

    switching.is_covered(now);
    switching.another_is_wanted(now);

    assert!(manager.is_left_alone());
}

#[test]
fn a_lock_is_not_opened_here_while_the_login_screen_is_asked_for() {
    let manager = Manager::new("either");
    let switching = manager.switching();
    let now = Instant::now();

    switching.begins(|| {});

    let _waits = manager.waits_for_the_lock();

    switching.is_covered(now);
    switching.another_is_wanted(now);

    let _asks = manager.is_asked_for_the_screen();

    assert!(!switching.opens());

    switching.is_signed_in_anew();

    assert!(switching.opens());
}

#[test]
fn on_a_lock_that_covers_already_it_is_asked_at_once_and_a_refusal_is_told() {
    let manager = Manager::new("refused");
    let switching = manager.switching();
    let now = Instant::now();

    switching.begins(|| {});

    let _waits = manager.waits_for_the_lock();
    let told = shown_on(&switching);

    waits_until(&told, |stands| stands.is_offered);
    switching.is_covered(now);
    switching.another_is_wanted(now);

    manager
        .is_asked_for_the_screen()
        .say(&ToASession::NotShown(NotShown::NoFreeConsole))
        .unwrap();

    waits_until(&told, |stands| stands.has_failed && !stands.is_asking);

    assert!(!switching.keeps_the_readers_away());
}

#[test]
fn a_lock_is_opened_when_the_login_manager_says_so_and_waits_no_longer_once_it_is_over() {
    let manager = Manager::new("opened");
    let switching = manager.switching();
    let (opens, opened) = channel();

    let turn = switching.begins(move || {
        let _ = opens.send(());
    });
    let mut waits = manager.waits_for_the_lock();

    assert!(opened.recv_timeout(A_WHILE).is_err());

    waits.say(&ToASession::Opens).unwrap();
    opened.recv_timeout(SOON).unwrap();

    switching.ends(turn);

    assert!(waits.hear::<FromASession>().is_err());
}

#[test]
fn someone_typing_at_the_lock_brings_the_reader_back() {
    let manager = Manager::new("typing");
    let switching = manager.switching();

    switching.is_in_front(false);

    assert!(switching.keeps_the_readers_away());

    switching.someone_is_here();

    assert!(!switching.keeps_the_readers_away());
}
