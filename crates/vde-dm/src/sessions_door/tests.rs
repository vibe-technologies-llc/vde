use std::{
    env, fs,
    io::{Read, Write},
    os::unix::{fs::PermissionsExt, net::UnixStream},
    path::PathBuf,
    process::{self, Command, Stdio},
    sync::{
        OnceLock,
        mpsc::{Receiver, channel},
    },
    thread,
    time::{Duration, Instant},
};

use rustix::process::{Pid, getppid, getuid};
use vde_greet::{FromASession, ToASession, Wire};

use super::{Served, SessionsDoor};
use crate::{seating::Event, signed_in::SignedIn};

const SOON: Duration = Duration::from_secs(20);

struct Door {
    folder: PathBuf,
    signed_in: SignedIn,
    events: Receiver<Event>,
}

impl Door {
    fn opened(name: &str, number: u32, leader_of: fn(u32) -> Option<Pid>) -> Self {
        let folder = env::temp_dir().join(format!("vde-sessions-{name}-{}", process::id()));
        let signed_in = SignedIn::default();
        let (events, heard) = channel();

        fs::create_dir_all(&folder).unwrap();
        signed_in.enters(9, "ada", number);

        SessionsDoor::opened(
            &folder.join("session"),
            Served {
                signed_in: signed_in.clone(),
                events,
                leader_of,
                may_another_sign_in: || true,
            },
        )
        .unwrap()
        .attended();

        Self {
            folder,
            signed_in,
            events: heard,
        }
    }

    fn knocks(&self) -> UnixStream {
        let stream = UnixStream::connect(self.folder.join("session")).unwrap();

        stream.set_read_timeout(Some(SOON)).unwrap();
        stream
    }

    fn says(&self, asked: FromASession) -> Wire<UnixStream> {
        let mut wire = Wire::over(self.knocks());

        wire.say(&asked).unwrap();
        wire
    }
}

impl Drop for Door {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

fn the_leader_of_this_test(_: u32) -> Option<Pid> {
    getppid()
}

fn another_process(_: u32) -> Option<Pid> {
    static SLEEPS: OnceLock<u32> = OnceLock::new();

    let number = *SLEEPS.get_or_init(|| {
        Command::new("sleep")
            .arg("5")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap()
            .id()
    });

    Pid::from_raw(number.cast_signed())
}

#[test]
fn a_part_of_a_session_is_answered_and_its_wish_for_the_screen_goes_to_who_seats_people() {
    let door = Door::opened("part", getuid().as_raw(), the_leader_of_this_test);
    let mode = fs::metadata(door.folder.join("session"))
        .unwrap()
        .permissions()
        .mode();

    assert_eq!(mode & 0o777, 0o666);
    assert_eq!(
        door.says(FromASession::AsksWhetherAnotherCanSignIn)
            .hear::<ToASession>()
            .unwrap(),
        ToASession::Offers(true)
    );

    let mut wire = door.says(FromASession::AsksForTheLoginScreen);
    let Event::Asks { console, answers } = door.events.recv_timeout(SOON).unwrap() else {
        panic!("something else was asked");
    };

    assert_eq!(console, 9);

    answers.send(ToASession::Shown).unwrap();

    assert_eq!(wire.hear::<ToASession>().unwrap(), ToASession::Shown);
}

#[test]
fn a_lock_that_waits_is_told_to_open() {
    let door = Door::opened("waits", getuid().as_raw(), the_leader_of_this_test);

    let mut wire = door.says(FromASession::WaitsToBeOpened);

    wire.stream()
        .set_read_timeout(Some(Duration::from_millis(100)))
        .unwrap();

    let until = Instant::now() + SOON;

    loop {
        door.signed_in.opens(9);

        if let Ok(told) = wire.hear::<ToASession>() {
            assert_eq!(told, ToASession::Opens);

            break;
        }

        assert!(Instant::now() < until, "the lock was never told");
    }

    assert!(door.events.try_recv().is_err());
}

#[test]
fn who_is_no_part_of_an_open_session_is_turned_away_without_a_word() {
    for (name, number, leader_of) in [
        (
            "stranger",
            getuid().as_raw(),
            another_process as fn(u32) -> Option<Pid>,
        ),
        ("another", getuid().as_raw() + 1, the_leader_of_this_test),
        ("nothing", getuid().as_raw(), |_| None),
    ] {
        let door = Door::opened(name, number, leader_of);
        let mut stream = door.knocks();

        let _ = stream.write_all(&[1, 0, 0, 0, 1]);

        assert!(
            matches!(stream.read(&mut [0; 16]), Ok(0) | Err(_)),
            "{name}"
        );

        thread::sleep(Duration::from_millis(100));

        assert!(door.events.try_recv().is_err(), "{name}");
    }
}

#[test]
fn what_is_no_question_of_ours_is_not_answered_and_the_next_one_still_is() {
    let door = Door::opened("garbage", getuid().as_raw(), the_leader_of_this_test);

    for said in [&[255, 255, 255, 255][..], &[1, 0, 0, 0, 99]] {
        let mut stream = door.knocks();

        stream.write_all(said).unwrap();

        assert!(matches!(stream.read(&mut [0; 16]), Ok(0) | Err(_)));
    }

    assert!(door.events.try_recv().is_err());
    assert_eq!(
        door.says(FromASession::AsksWhetherAnotherCanSignIn)
            .hear::<ToASession>()
            .unwrap(),
        ToASession::Offers(true)
    );
}
