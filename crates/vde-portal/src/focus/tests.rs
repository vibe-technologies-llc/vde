use std::{
    collections::HashMap,
    process,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use smol::Timer;
use zbus::{Connection, Variant, block_on, interface};

use super::{A11Y_AT, A11Y_BUS, COORD_WINDOW, EVENT_OBJECT, Focus, Sink};
use crate::reading::tests::Daemon;

const PATIENCE: Duration = Duration::from_secs(5);

type Report = (i32, i32, i32, i32, i32);

#[derive(Default)]
struct Recorded {
    events: Mutex<Vec<Report>>,
}

impl Recorded {
    fn wait_for(&self, count: usize) -> Vec<Report> {
        let deadline = Instant::now() + PATIENCE;

        while Instant::now() < deadline {
            let current = self.events.lock().clone();

            if current.len() >= count {
                return current;
            }

            thread::sleep(Duration::from_millis(10));
        }

        self.events.lock().clone()
    }

    fn all(&self) -> Vec<Report> {
        self.events.lock().clone()
    }
}

impl Sink for Recorded {
    fn focused(&self, process: i32, x: i32, y: i32, width: i32, height: i32) {
        self.events.lock().push((process, x, y, width, height));
    }
}

struct A11yStatus {
    is_enabled: Arc<AtomicBool>,
    screen_reader_enabled: Arc<AtomicBool>,
}

#[interface(name = "org.a11y.Status")]
impl A11yStatus {
    #[zbus(property)]
    fn is_enabled(&self) -> bool {
        self.is_enabled.load(Ordering::Acquire)
    }

    #[zbus(property)]
    fn set_is_enabled(&self, value: bool) {
        self.is_enabled.store(value, Ordering::Release);
    }

    #[zbus(property)]
    fn screen_reader_enabled(&self) -> bool {
        self.screen_reader_enabled.load(Ordering::Acquire)
    }

    #[zbus(property)]
    fn set_screen_reader_enabled(&self, value: bool) {
        self.screen_reader_enabled.store(value, Ordering::Release);
    }
}

struct A11yBusAddress {
    address: String,
    asked: Arc<AtomicUsize>,
}

#[interface(name = "org.a11y.Bus")]
impl A11yBusAddress {
    fn get_address(&self) -> String {
        self.asked.fetch_add(1, Ordering::AcqRel);
        self.address.clone()
    }
}

#[derive(Clone)]
enum Answer {
    Extents(i32, i32, i32, i32),
    Hang,
}

struct PretendedComponent {
    answer: Answer,
    coord_seen: Arc<Mutex<Vec<u32>>>,
}

#[interface(name = "org.a11y.atspi.Component")]
impl PretendedComponent {
    async fn get_extents(&self, coord_type: u32) -> (i32, i32, i32, i32) {
        self.coord_seen.lock().push(coord_type);

        match self.answer {
            Answer::Extents(x, y, width, height) => (x, y, width, height),

            Answer::Hang => {
                Timer::after(Duration::from_secs(10)).await;
                (0, 0, 10, 10)
            }
        }
    }
}

struct Stage {
    _session_daemon: Daemon,
    _a11y_daemon: Daemon,
    _status_conn: Connection,
    a11y_app: Connection,
    is_enabled: Arc<AtomicBool>,
    screen_reader_enabled: Arc<AtomicBool>,
    address_asked: Arc<AtomicUsize>,
    focus: Arc<Focus>,
    recorded: Arc<Recorded>,
}

impl Stage {
    fn started(name: &str, initially_enabled: bool, frame: Duration, deadline: Duration) -> Self {
        let session_daemon = Daemon::started(&format!("focus-session-{name}"));
        let a11y_daemon = Daemon::started(&format!("focus-a11y-{name}"));

        let is_enabled = Arc::new(AtomicBool::new(initially_enabled));
        let screen_reader_enabled = Arc::new(AtomicBool::new(false));
        let address_asked = Arc::new(AtomicUsize::new(0));

        let status_conn = session_daemon.joined();

        block_on(async {
            status_conn
                .object_server()
                .at(
                    A11Y_AT,
                    A11yStatus {
                        is_enabled: Arc::clone(&is_enabled),
                        screen_reader_enabled: Arc::clone(&screen_reader_enabled),
                    },
                )
                .await
                .unwrap();
            status_conn
                .object_server()
                .at(
                    A11Y_AT,
                    A11yBusAddress {
                        address: a11y_daemon.address.clone(),
                        asked: Arc::clone(&address_asked),
                    },
                )
                .await
                .unwrap();
            status_conn.request_name(A11Y_BUS).await.unwrap();
        });

        let portal_bus = session_daemon.joined();
        let a11y_app = a11y_daemon.joined();
        let focus = Focus::over_with(&portal_bus, frame, deadline);
        let recorded = Arc::new(Recorded::default());

        focus.set_sink(Arc::clone(&recorded) as Arc<dyn Sink>);

        Self {
            _session_daemon: session_daemon,
            _a11y_daemon: a11y_daemon,
            _status_conn: status_conn,
            a11y_app,
            is_enabled,
            screen_reader_enabled,
            address_asked,
            focus,
            recorded,
        }
    }

    fn expose(&self, path: &str, answer: Answer) -> Arc<Mutex<Vec<u32>>> {
        let coord_seen = Arc::new(Mutex::new(Vec::new()));

        block_on(self.a11y_app.object_server().at(
            path,
            PretendedComponent {
                answer,
                coord_seen: Arc::clone(&coord_seen),
            },
        ))
        .unwrap();

        coord_seen
    }

    fn emit_focus(&self, path: &str, detail1: i32) {
        let properties: HashMap<&str, Variant<'_>> = HashMap::new();

        block_on(self.a11y_app.emit_signal(
            None::<&str>,
            path,
            EVENT_OBJECT,
            "StateChanged",
            &("focused", detail1, 0_i32, Variant::from(0_i32), properties),
        ))
        .unwrap();
    }

    fn wait_for_listener(&self) {
        let deadline = Instant::now() + PATIENCE;

        while Instant::now() < deadline {
            if self.address_asked.load(Ordering::Acquire) > 0 {
                thread::sleep(Duration::from_millis(80));
                return;
            }

            thread::sleep(Duration::from_millis(10));
        }

        panic!("listener did not ask for the accessibility bus address");
    }
}

#[test]
fn nothing_listens_while_the_magnifier_is_off() {
    let stage = Stage::started(
        "off",
        false,
        Duration::from_millis(16),
        Duration::from_millis(200),
    );

    stage.expose("/obj/a", Answer::Extents(10, 20, 100, 40));
    stage.emit_focus("/obj/a", 1);
    thread::sleep(Duration::from_millis(100));

    assert!(!stage.is_enabled.load(Ordering::Acquire));
    assert!(!stage.screen_reader_enabled.load(Ordering::Acquire));
    assert_eq!(stage.address_asked.load(Ordering::Acquire), 0);
    assert!(stage.recorded.all().is_empty());
}

#[test]
fn accessibility_is_switched_on_and_back_to_what_it_was() {
    let off_before = Stage::started(
        "restore-off",
        false,
        Duration::from_millis(16),
        Duration::from_millis(200),
    );

    off_before.focus.wants(true);
    off_before.wait_for_listener();

    assert!(off_before.is_enabled.load(Ordering::Acquire));
    assert!(!off_before.screen_reader_enabled.load(Ordering::Acquire));

    off_before.focus.wants(false);

    assert!(!off_before.is_enabled.load(Ordering::Acquire));
    assert!(!off_before.screen_reader_enabled.load(Ordering::Acquire));

    let on_before = Stage::started(
        "restore-on",
        true,
        Duration::from_millis(16),
        Duration::from_millis(200),
    );

    on_before.focus.wants(true);
    on_before.wait_for_listener();

    assert!(on_before.is_enabled.load(Ordering::Acquire));
    assert!(!on_before.screen_reader_enabled.load(Ordering::Acquire));

    on_before.focus.wants(false);

    assert!(on_before.is_enabled.load(Ordering::Acquire));
}

#[test]
fn accessibility_stays_on_for_a_screen_reader_that_came_meanwhile() {
    let stage = Stage::started(
        "reader-came",
        false,
        Duration::from_millis(16),
        Duration::from_millis(200),
    );

    stage.focus.wants(true);
    stage.wait_for_listener();
    stage.screen_reader_enabled.store(true, Ordering::Release);
    stage.focus.wants(false);

    assert!(stage.is_enabled.load(Ordering::Acquire));
}

#[test]
fn focus_is_told_with_window_relative_extents() {
    let stage = Stage::started(
        "told",
        false,
        Duration::from_millis(16),
        Duration::from_millis(200),
    );
    let coords = stage.expose("/obj/btn", Answer::Extents(40, 80, 120, 36));

    stage.focus.wants(true);
    stage.wait_for_listener();

    stage.emit_focus("/obj/btn", 0);
    stage.emit_focus("/obj/btn", 1);

    let events = stage.recorded.wait_for(1);

    assert_eq!(events, [(process::id() as i32, 40, 80, 120, 36)]);
    assert_eq!(*coords.lock(), [COORD_WINDOW]);

    stage.focus.wants(false);
}

#[test]
fn extents_that_never_come_time_out_and_do_not_block_the_next_program() {
    let stage = Stage::started(
        "hang",
        false,
        Duration::from_millis(16),
        Duration::from_millis(80),
    );

    stage.expose("/obj/stuck", Answer::Hang);
    stage.expose("/obj/good", Answer::Extents(15, 25, 90, 30));

    stage.focus.wants(true);
    stage.wait_for_listener();

    stage.emit_focus("/obj/stuck", 1);
    thread::sleep(Duration::from_millis(140));
    stage.emit_focus("/obj/good", 1);

    let events = stage.recorded.wait_for(1);

    assert_eq!(events, [(process::id() as i32, 15, 25, 90, 30)]);

    stage.focus.wants(false);
}

#[test]
fn nonsense_extents_are_refused() {
    let stage = Stage::started(
        "nonsense",
        false,
        Duration::from_millis(5),
        Duration::from_millis(200),
    );

    stage.expose("/obj/zero", Answer::Extents(10, 10, 0, 20));
    stage.expose("/obj/neg", Answer::Extents(10, 10, 20, -10));
    stage.expose("/obj/min", Answer::Extents(i32::MIN, i32::MIN, 20, 20));
    stage.expose("/obj/huge", Answer::Extents(100_000, 10, 20, 20));
    stage.expose("/obj/ok", Answer::Extents(5, 6, 70, 28));

    stage.focus.wants(true);
    stage.wait_for_listener();

    for path in ["/obj/zero", "/obj/neg", "/obj/min", "/obj/huge"] {
        stage.emit_focus(path, 1);
        thread::sleep(Duration::from_millis(15));
    }

    stage.emit_focus("/obj/ok", 1);

    let events = stage.recorded.wait_for(1);

    assert_eq!(events, [(process::id() as i32, 5, 6, 70, 28)]);

    stage.focus.wants(false);
}

#[test]
fn a_flood_is_heard_at_most_once_per_frame_with_its_last_word() {
    let stage = Stage::started(
        "flood",
        false,
        Duration::from_millis(50),
        Duration::from_millis(200),
    );

    for index in 0..80_i32 {
        stage.expose(
            &format!("/obj/f{index}"),
            Answer::Extents(index, 10, 40, 20),
        );
    }

    stage.focus.wants(true);
    stage.wait_for_listener();

    for index in 0..80_i32 {
        stage.emit_focus(&format!("/obj/f{index}"), 1);
    }

    let deadline = Instant::now() + PATIENCE;

    while Instant::now() < deadline {
        if stage
            .recorded
            .all()
            .last()
            .is_some_and(|event| event.1 == 79)
        {
            break;
        }

        thread::sleep(Duration::from_millis(10));
    }

    let events = stage.recorded.all();

    assert!(
        events.len() <= 3,
        "expected flood to coalesce, got {events:?}"
    );
    assert_eq!(
        events.last().copied(),
        Some((process::id() as i32, 79, 10, 40, 20))
    );

    stage.focus.wants(false);
}
