use std::{
    env, fs,
    io::{BufRead, BufReader},
    path::PathBuf,
    process::{self, Child, Command, Stdio},
    sync::{
        atomic::{AtomicU32, Ordering},
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    thread,
    time::{Duration, Instant},
};

use vde_toolkit::{App, Desk};
use zbus::{Connection, block_on, connection::Builder, fdo, interface, message::Header};

use super::Awake;
use crate::{
    app::{FetchApp, Message},
    fetches::{Event, Stand},
    made_up::{app_with, download, failed, told},
};

const POWER: &str = "org.freedesktop.PowerManagement";
const POWER_AT: &str = "/org/freedesktop/PowerManagement/Inhibit";
const SOON: Duration = Duration::from_secs(20);
const LONGER_THAN_IT_LINGERS: Duration = Duration::from_millis(2600);

struct Bus {
    daemon: Child,
    address: String,
    folder: PathBuf,
}

#[derive(Debug, PartialEq, Eq)]
enum Asked {
    Held {
        cookie: u32,
        by: String,
        program: String,
    },
    LetGo(u32),
}

struct Power {
    says: Sender<Asked>,
    last: AtomicU32,
    answers: bool,
}

struct Keeper {
    connection: Connection,
    asked: Receiver<Asked>,
}

#[interface(name = "org.freedesktop.PowerManagement.Inhibit")]
impl Power {
    async fn inhibit(
        &self,
        program: String,
        _reason: String,
        #[zbus(header)] header: Header<'_>,
    ) -> u32 {
        if !self.answers {
            std::future::pending::<()>().await;
        }

        let cookie = self.last.fetch_add(1, Ordering::Relaxed) + 1;
        let by = header.sender().map(ToString::to_string).unwrap_or_default();

        let _ = self.says.send(Asked::Held {
            cookie,
            by,
            program,
        });
        cookie
    }

    #[zbus(name = "UnInhibit")]
    fn un_inhibit(&self, cookie: u32) {
        let _ = self.says.send(Asked::LetGo(cookie));
    }
}

impl Bus {
    fn new(name: &str) -> Self {
        let folder = env::temp_dir().join(format!("vde-fetch-{name}-{}", process::id()));

        fs::create_dir_all(&folder).unwrap();

        let mut daemon = Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--print-address"])
            .arg(format!("--address=unix:path={}/bus", folder.display()))
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut address = String::new();

        BufReader::new(daemon.stdout.take().unwrap())
            .read_line(&mut address)
            .unwrap();

        Self {
            daemon,
            address: address.trim().to_owned(),
            folder,
        }
    }

    fn joined(&self) -> Connection {
        block_on(Builder::address(self.address.as_str()).build()).unwrap()
    }

    fn keeper(&self, answers: bool) -> Keeper {
        let connection = self.joined();
        let (says, asked) = channel();

        block_on(async {
            let power = Power {
                says,
                last: AtomicU32::new(0),
                answers,
            };

            connection.object_server().at(POWER_AT, power).await?;
            connection.request_name(POWER).await?;
            zbus::Result::Ok(())
        })
        .unwrap();

        Keeper { connection, asked }
    }
}

impl Drop for Bus {
    fn drop(&mut self) {
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
        let _ = fs::remove_dir_all(&self.folder);
    }
}

impl Keeper {
    fn hears(&self) -> Asked {
        self.asked.recv_timeout(SOON).unwrap()
    }

    fn is_held(&self) -> (u32, String) {
        match self.hears() {
            Asked::Held {
                cookie,
                by,
                program,
            } => {
                assert_eq!(program, "vde-fetch");
                (cookie, by)
            }

            other => panic!("{other:?}"),
        }
    }

    fn hears_nothing(&self) {
        assert_eq!(
            self.asked.recv_timeout(LONGER_THAN_IT_LINGERS),
            Err(RecvTimeoutError::Timeout)
        );
    }

    fn is_there(&self, name: &str) -> bool {
        block_on(async {
            fdo::DBusProxy::new(&self.connection)
                .await?
                .name_has_owner(name.try_into()?)
                .await
                .map_err(zbus::Error::from)
        })
        .unwrap()
    }
}

fn watched(bus: &Bus) -> FetchApp {
    let (app, _) = app_with(told(Vec::new()));

    app.behind
        .keeps_awake_by(Awake::at(Some(bus.address.clone())));
    app
}

fn is_told(app: &FetchApp, stands: &[Stand]) {
    let downloads = (1..)
        .zip(stands)
        .map(|(number, stand)| download(number, "film.mkv", 10, stand.clone()))
        .collect();

    app.behind.hears(Event::Told(told(downloads)));
}

#[test]
#[ignore = "needs dbus-daemon"]
fn the_computer_stays_awake_while_something_loads_and_not_for_what_only_waits() {
    let bus = Bus::new("awake");
    let keeper = bus.keeper(true);
    let app = watched(&bus);
    let finished = Stand::Finished {
        at: std::time::SystemTime::now(),
    };

    is_told(
        &app,
        &[
            Stand::Sharing,
            Stand::Paused,
            Stand::WaitsForTheHour,
            Stand::TriesAgain,
            Stand::Waiting,
            Stand::NameTaken,
            failed("File not found", ""),
            finished.clone(),
        ],
    );
    keeper.hears_nothing();

    for loading in [Stand::Starting, Stand::Downloading, Stand::Checking] {
        is_told(&app, &[Stand::Sharing, loading]);

        let (cookie, _) = keeper.is_held();
        let ended = Instant::now();

        is_told(&app, &[Stand::Sharing, finished.clone()]);

        assert_eq!(keeper.hears(), Asked::LetGo(cookie));
        assert!(
            ended.elapsed() < Duration::from_millis(2500),
            "{:?}",
            ended.elapsed()
        );
    }
}

#[test]
#[ignore = "needs dbus-daemon"]
fn between_two_downloads_of_a_queue_the_computer_is_not_let_go_of() {
    let bus = Bus::new("between");
    let keeper = bus.keeper(true);
    let app = watched(&bus);

    is_told(&app, &[Stand::Downloading, Stand::Waiting]);
    keeper.is_held();
    is_told(
        &app,
        &[
            Stand::Finished {
                at: std::time::SystemTime::now(),
            },
            Stand::Waiting,
        ],
    );
    thread::sleep(Duration::from_millis(400));
    is_told(&app, &[Stand::Downloading]);

    keeper.hears_nothing();
}

#[test]
#[ignore = "needs dbus-daemon"]
fn with_the_switch_off_nothing_keeps_the_computer_awake() {
    let bus = Bus::new("switched");
    let keeper = bus.keeper(true);
    let mut app = watched(&bus);
    let mut desk = Desk::default();

    app.update(Message::TogglesStayingAwake, &mut desk);
    is_told(&app, &[Stand::Downloading]);
    keeper.hears_nothing();

    app.update(Message::TogglesStayingAwake, &mut desk);

    let (cookie, _) = keeper.is_held();

    app.update(Message::TogglesStayingAwake, &mut desk);

    assert_eq!(keeper.hears(), Asked::LetGo(cookie));
}

#[test]
#[ignore = "needs dbus-daemon"]
fn a_program_that_ends_is_gone_from_the_bus_with_what_it_held() {
    let bus = Bus::new("gone");
    let keeper = bus.keeper(true);
    let app = watched(&bus);

    is_told(&app, &[Stand::Downloading]);

    let (_, by) = keeper.is_held();

    assert!(keeper.is_there(&by));

    drop(app);

    let begun = Instant::now();

    while keeper.is_there(&by) {
        assert!(begun.elapsed() < SOON);

        thread::sleep(Duration::from_millis(20));
    }
}

#[test]
#[ignore = "needs dbus-daemon"]
fn a_bus_where_nobody_answers_holds_nothing_up_and_is_asked_again_later() {
    let bus = Bus::new("silent");
    let app = watched(&bus);
    let at_once = |stands: &[Stand]| {
        let begun = Instant::now();

        is_told(&app, stands);

        assert!(
            begun.elapsed() < Duration::from_millis(100),
            "{:?}",
            begun.elapsed()
        );
    };

    at_once(&[Stand::Downloading]);
    thread::sleep(Duration::from_millis(300));
    at_once(&[Stand::Paused]);
    thread::sleep(LONGER_THAN_IT_LINGERS);

    {
        let mute = bus.keeper(false);

        at_once(&[Stand::Downloading]);
        thread::sleep(Duration::from_millis(300));
        at_once(&[Stand::Paused]);
        at_once(&[Stand::Downloading]);
        mute.hears_nothing();
    }

    let keeper = bus.keeper(true);

    keeper.is_held();
}

#[test]
#[ignore = "needs dbus-daemon"]
fn a_keeper_that_was_started_anew_is_asked_again() {
    let bus = Bus::new("anew");
    let first = bus.keeper(true);
    let app = watched(&bus);

    is_told(&app, &[Stand::Downloading]);
    first.is_held();

    drop(first);

    let second = bus.keeper(true);

    second.is_held();
}
