use std::{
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
use vde_wayland::{PressAsk, PressFailed, PressFound};
use zbus::{Connection, OwnedObjectPath, block_on, interface};

use super::{
    Limits, Press, PressSink, ROLE_ENTRY, ROLE_FRAME, ROLE_MENU, ROLE_MENU_ITEM, ROLE_PUSH_BUTTON,
    STATE_ACTIVE, STATE_EDITABLE, STATE_FOCUSABLE, STATE_SENSITIVE, STATE_SHOWING,
};
use crate::{
    a11y::{A11Y_AT, A11Y_BUS, A11yHub, REGISTRY, ROOT_AT},
    focus::{Focus, Sink as FocusSink},
    reading::tests::Daemon,
};

const PATIENCE: Duration = Duration::from_secs(5);
const ROLE_LABEL: u32 = 29;
const ROLE_PANEL: u32 = 39;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Event {
    Target {
        request: u32,
        target: u32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    },
    Batch(u32),
    Done(u32, PressFound),
    Pressed(u32),
    Click {
        request: u32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        is_secondary: bool,
    },
    Failed(u32, PressFailed),
}

#[derive(Default)]
struct Recorded {
    events: Mutex<Vec<Event>>,
}

impl Recorded {
    fn wait_until(&self, check: impl Fn(&[Event]) -> bool) -> Vec<Event> {
        let deadline = Instant::now() + PATIENCE;

        while Instant::now() < deadline {
            let current = self.events.lock().clone();

            if check(&current) {
                return current;
            }

            thread::sleep(Duration::from_millis(10));
        }

        self.events.lock().clone()
    }

    fn clear(&self) {
        self.events.lock().clear();
    }
}

impl PressSink for Recorded {
    fn target(&self, request: u32, target: u32, x: i32, y: i32, width: i32, height: i32) {
        self.events.lock().push(Event::Target {
            request,
            target,
            x,
            y,
            width,
            height,
        });
    }

    fn batch(&self, request: u32) {
        self.events.lock().push(Event::Batch(request));
    }

    fn done(&self, request: u32, status: PressFound) {
        self.events.lock().push(Event::Done(request, status));
    }

    fn pressed(&self, request: u32) {
        self.events.lock().push(Event::Pressed(request));
    }

    fn click(&self, request: u32, x: i32, y: i32, width: i32, height: i32, is_secondary: bool) {
        self.events.lock().push(Event::Click {
            request,
            x,
            y,
            width,
            height,
            is_secondary,
        });
    }

    fn failed(&self, request: u32, reason: PressFailed) {
        self.events.lock().push(Event::Failed(request, reason));
    }
}

struct NullFocusSink;

impl FocusSink for NullFocusSink {
    fn focused(&self, _: i32, _: i32, _: i32, _: i32, _: i32) {}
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

struct FakeRoot {
    apps: Arc<Mutex<Vec<(String, OwnedObjectPath)>>>,
}

#[interface(name = "org.a11y.atspi.Accessible")]
impl FakeRoot {
    fn get_children(&self) -> Vec<(String, OwnedObjectPath)> {
        self.apps.lock().clone()
    }
}

struct FakeSocket {
    apps: Arc<Mutex<Vec<(String, OwnedObjectPath)>>>,
}

#[interface(name = "org.a11y.atspi.Socket")]
impl FakeSocket {
    fn embed(&self, plug: (String, OwnedObjectPath)) -> (String, OwnedObjectPath) {
        let mut apps = self.apps.lock();

        if !apps.contains(&plug) {
            apps.push(plug);
        }

        (
            REGISTRY.to_owned(),
            OwnedObjectPath::try_from(ROOT_AT.to_owned()).unwrap(),
        )
    }
}

#[derive(Clone)]
struct FakeNodeState {
    role: u32,
    states: Vec<u32>,
    extents: (i32, i32, i32, i32),
    children: Vec<(String, OwnedObjectPath)>,
    actions: Vec<(String, String, String)>,
    do_action_result: bool,
    grab_focus_result: bool,
    delay: Duration,
    action_delay: Duration,
    did_actions: Arc<Mutex<Vec<i32>>>,
    did_focus: Arc<AtomicUsize>,
}

impl FakeNodeState {
    fn new(role: u32, states: &[u32], extents: (i32, i32, i32, i32)) -> Self {
        Self {
            role,
            states: state_bits(states),
            extents,
            children: Vec::new(),
            actions: Vec::new(),
            do_action_result: true,
            grab_focus_result: true,
            delay: Duration::ZERO,
            action_delay: Duration::ZERO,
            did_actions: Arc::new(Mutex::new(Vec::new())),
            did_focus: Arc::new(AtomicUsize::new(0)),
        }
    }
}

struct FakeAccessible(Arc<Mutex<FakeNodeState>>);
struct FakeComponent(Arc<Mutex<FakeNodeState>>);
struct FakeAction(Arc<Mutex<FakeNodeState>>);

#[interface(name = "org.a11y.atspi.Accessible")]
impl FakeAccessible {
    async fn get_state(&self) -> Vec<u32> {
        let (delay, states) = {
            let state = self.0.lock();

            (state.delay, state.states.clone())
        };

        if !delay.is_zero() {
            Timer::after(delay).await;
        }

        states
    }

    async fn get_role(&self) -> u32 {
        let (delay, role) = {
            let state = self.0.lock();

            (state.delay, state.role)
        };

        if !delay.is_zero() {
            Timer::after(delay).await;
        }

        role
    }

    async fn get_children(&self) -> Vec<(String, OwnedObjectPath)> {
        let (delay, children) = {
            let state = self.0.lock();

            (state.delay, state.children.clone())
        };

        if !delay.is_zero() {
            Timer::after(delay).await;
        }

        children
    }
}

#[interface(name = "org.a11y.atspi.Component")]
impl FakeComponent {
    async fn get_extents(&self, _coord_type: u32) -> (i32, i32, i32, i32) {
        let (delay, extents) = {
            let state = self.0.lock();

            (state.delay, state.extents)
        };

        if !delay.is_zero() {
            Timer::after(delay).await;
        }

        extents
    }

    async fn grab_focus(&self) -> bool {
        let (delay, result, counter) = {
            let state = self.0.lock();

            (
                state.delay.max(state.action_delay),
                state.grab_focus_result,
                Arc::clone(&state.did_focus),
            )
        };

        if !delay.is_zero() {
            Timer::after(delay).await;
        }

        counter.fetch_add(1, Ordering::AcqRel);
        result
    }
}

#[interface(name = "org.a11y.atspi.Action")]
impl FakeAction {
    async fn get_actions(&self) -> Vec<(String, String, String)> {
        let (delay, actions) = {
            let state = self.0.lock();

            (state.delay, state.actions.clone())
        };

        if !delay.is_zero() {
            Timer::after(delay).await;
        }

        actions
    }

    async fn do_action(&self, index: i32) -> bool {
        let (delay, result, log) = {
            let state = self.0.lock();

            (
                state.delay.max(state.action_delay),
                state.do_action_result,
                Arc::clone(&state.did_actions),
            )
        };

        if !delay.is_zero() {
            Timer::after(delay).await;
        }

        log.lock().push(index);
        result
    }
}

fn state_bits(bits: &[u32]) -> Vec<u32> {
    let mut words = vec![0u32; 2];

    for &bit in bits {
        let word = (bit / 32) as usize;

        if word >= words.len() {
            words.resize(word + 1, 0);
        }

        words[word] |= 1u32 << (bit % 32);
    }

    words
}

fn obj(bus: &str, path: &str) -> (String, OwnedObjectPath) {
    (
        bus.to_owned(),
        OwnedObjectPath::try_from(path.to_owned()).unwrap(),
    )
}

struct Stage {
    _session_daemon: Daemon,
    _a11y_daemon: Daemon,
    _status_conn: Connection,
    _registry_conn: Connection,
    a11y_app: Connection,
    apps: Arc<Mutex<Vec<(String, OwnedObjectPath)>>>,
    is_enabled: Arc<AtomicBool>,
    screen_reader_enabled: Arc<AtomicBool>,
    hub: Arc<A11yHub>,
    press: Arc<Press>,
    recorded: Arc<Recorded>,
}

impl Stage {
    fn started(name: &str, initially_enabled: bool, limits: Limits) -> Self {
        let session_daemon = Daemon::started(&format!("press-session-{name}"));
        let a11y_daemon = Daemon::started(&format!("press-a11y-{name}"));

        let is_enabled = Arc::new(AtomicBool::new(initially_enabled));
        let screen_reader_enabled = Arc::new(AtomicBool::new(false));
        let address_asked = Arc::new(AtomicUsize::new(0));
        let apps = Arc::new(Mutex::new(Vec::new()));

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

        let registry_conn = a11y_daemon.joined();

        block_on(async {
            registry_conn
                .object_server()
                .at(
                    ROOT_AT,
                    FakeRoot {
                        apps: Arc::clone(&apps),
                    },
                )
                .await
                .unwrap();
            registry_conn
                .object_server()
                .at(
                    ROOT_AT,
                    FakeSocket {
                        apps: Arc::clone(&apps),
                    },
                )
                .await
                .unwrap();
            registry_conn.request_name(REGISTRY).await.unwrap();
        });

        let a11y_app = a11y_daemon.joined();
        let portal_session = session_daemon.joined();
        let hub = A11yHub::over(&portal_session);
        let press = Press::over_hub_with(Arc::clone(&hub), limits);
        let recorded = Arc::new(Recorded::default());

        press.set_sink(Arc::clone(&recorded) as Arc<dyn PressSink>);

        Self {
            _session_daemon: session_daemon,
            _a11y_daemon: a11y_daemon,
            _status_conn: status_conn,
            _registry_conn: registry_conn,
            a11y_app,
            apps,
            is_enabled,
            screen_reader_enabled,
            hub,
            press,
            recorded,
        }
    }

    fn bus_name(&self) -> String {
        self.a11y_app.unique_name().unwrap().as_str().to_owned()
    }

    fn add_node(&self, path: &str, state: FakeNodeState) -> Arc<Mutex<FakeNodeState>> {
        let shared = Arc::new(Mutex::new(state));
        let has_actions = !shared.lock().actions.is_empty();

        block_on(async {
            self.a11y_app
                .object_server()
                .at(path, FakeAccessible(Arc::clone(&shared)))
                .await
                .unwrap();
            self.a11y_app
                .object_server()
                .at(path, FakeComponent(Arc::clone(&shared)))
                .await
                .unwrap();

            if has_actions {
                self.a11y_app
                    .object_server()
                    .at(path, FakeAction(Arc::clone(&shared)))
                    .await
                    .unwrap();
            }
        });

        shared
    }

    fn register_app(&self, app_path: &str, windows: &[&str]) {
        let bus = self.bus_name();
        let mut app = FakeNodeState::new(75, &[STATE_SHOWING, STATE_SENSITIVE], (0, 0, 800, 600));

        app.children = windows.iter().map(|path| obj(&bus, path)).collect();
        self.add_node(app_path, app);
        self.apps.lock().push(obj(&bus, app_path));
    }
}

#[test]
fn finds_filters_deduplicates_and_includes_open_menus() {
    let stage = Stage::started("filter", true, Limits::default());
    let bus = stage.bus_name();

    let mut btn = FakeNodeState::new(
        ROLE_PUSH_BUTTON,
        &[STATE_SHOWING, STATE_SENSITIVE],
        (20, 20, 80, 30),
    );

    btn.actions
        .push(("press".into(), String::new(), String::new()));

    let mut inner_btn = FakeNodeState::new(
        ROLE_PUSH_BUTTON,
        &[STATE_SHOWING, STATE_SENSITIVE],
        (20, 20, 80, 30),
    );

    inner_btn
        .actions
        .push(("click".into(), String::new(), String::new()));
    btn.children.push(obj(&bus, "/node/btn_inner"));

    let insensitive = FakeNodeState::new(ROLE_PUSH_BUTTON, &[STATE_SHOWING], (20, 60, 80, 30));
    let hidden = FakeNodeState::new(ROLE_PUSH_BUTTON, &[STATE_SENSITIVE], (20, 100, 80, 30));
    let outside = FakeNodeState::new(
        ROLE_PUSH_BUTTON,
        &[STATE_SHOWING, STATE_SENSITIVE],
        (900, 20, 80, 30),
    );
    let tiny = FakeNodeState::new(
        ROLE_PUSH_BUTTON,
        &[STATE_SHOWING, STATE_SENSITIVE],
        (20, 140, 1, 10),
    );
    let label = FakeNodeState::new(
        ROLE_LABEL,
        &[STATE_SHOWING, STATE_SENSITIVE],
        (20, 180, 100, 20),
    );

    let mut clipped_panel = FakeNodeState::new(
        ROLE_PANEL,
        &[STATE_SHOWING, STATE_SENSITIVE],
        (200, 0, 100, 100),
    );
    let scrolled_out = FakeNodeState::new(
        ROLE_PUSH_BUTTON,
        &[STATE_SHOWING, STATE_SENSITIVE],
        (210, 150, 80, 30),
    );

    clipped_panel.children.push(obj(&bus, "/node/scrolled_out"));

    let mut menu_item = FakeNodeState::new(
        ROLE_MENU_ITEM,
        &[STATE_SHOWING, STATE_SENSITIVE],
        (400, 50, 120, 28),
    );

    menu_item
        .actions
        .push(("press".into(), String::new(), String::new()));

    let mut menu = FakeNodeState::new(
        ROLE_MENU,
        &[STATE_SHOWING, STATE_SENSITIVE],
        (390, 40, 140, 60),
    );

    menu.children.push(obj(&bus, "/node/menu_item"));

    let mut win = FakeNodeState::new(
        ROLE_FRAME,
        &[STATE_ACTIVE, STATE_SHOWING, STATE_SENSITIVE],
        (0, 0, 800, 600),
    );

    win.children = vec![
        obj(&bus, "/node/btn"),
        obj(&bus, "/node/insensitive"),
        obj(&bus, "/node/hidden"),
        obj(&bus, "/node/outside"),
        obj(&bus, "/node/tiny"),
        obj(&bus, "/node/label"),
        obj(&bus, "/node/panel"),
    ];

    let outer_ref = stage.add_node("/node/btn", btn);
    let inner_ref = stage.add_node("/node/btn_inner", inner_btn);

    stage.add_node("/node/insensitive", insensitive);
    stage.add_node("/node/hidden", hidden);
    stage.add_node("/node/outside", outside);
    stage.add_node("/node/tiny", tiny);
    stage.add_node("/node/label", label);
    stage.add_node("/node/scrolled_out", scrolled_out);
    stage.add_node("/node/panel", clipped_panel);
    stage.add_node("/node/menu_item", menu_item);
    stage.add_node("/node/menu", menu);
    stage.add_node("/node/win", win);
    stage.register_app("/app", &["/node/win", "/node/menu"]);

    stage.press.handle(PressAsk::Find {
        request: 1,
        process: process::id() as i32,
        width: 800,
        height: 600,
    });

    let events = stage
        .recorded
        .wait_until(|ev| ev.iter().any(|e| matches!(e, Event::Done(1, _))));

    assert!(events.contains(&Event::Done(1, PressFound::Ok)));

    let targets: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            Event::Target {
                target,
                x,
                y,
                width,
                height,
                ..
            } => Some((*target, *x, *y, *width, *height)),
            _ => None,
        })
        .collect();

    assert_eq!(targets.len(), 2, "{targets:?}");
    assert_eq!(targets[0].1, 20);
    assert_eq!(targets[1].1, 400);

    stage.press.handle(PressAsk::Press {
        request: 1,
        target: targets[0].0,
        is_secondary: false,
    });

    let events = stage
        .recorded
        .wait_until(|ev| ev.contains(&Event::Pressed(1)));

    assert!(events.contains(&Event::Pressed(1)));
    assert!(outer_ref.lock().did_actions.lock().is_empty());
    assert_eq!(*inner_ref.lock().did_actions.lock(), [0]);
}

#[test]
fn presses_by_action_by_focus_by_click_secondary_and_gone_in_between() {
    let stage = Stage::started("press-modes", true, Limits::default());
    let bus = stage.bus_name();

    let mut action_btn = FakeNodeState::new(
        ROLE_PUSH_BUTTON,
        &[STATE_SHOWING, STATE_SENSITIVE],
        (10, 10, 80, 30),
    );

    action_btn
        .actions
        .push(("press".into(), String::new(), String::new()));

    let field = FakeNodeState::new(
        ROLE_ENTRY,
        &[
            STATE_SHOWING,
            STATE_SENSITIVE,
            STATE_EDITABLE,
            STATE_FOCUSABLE,
        ],
        (10, 60, 160, 30),
    );

    let click_only = FakeNodeState::new(
        ROLE_PUSH_BUTTON,
        &[STATE_SHOWING, STATE_SENSITIVE],
        (10, 110, 80, 30),
    );

    let mut win = FakeNodeState::new(
        ROLE_FRAME,
        &[STATE_ACTIVE, STATE_SHOWING, STATE_SENSITIVE],
        (0, 0, 800, 600),
    );

    win.children = vec![
        obj(&bus, "/node/action_btn"),
        obj(&bus, "/node/field"),
        obj(&bus, "/node/click_only"),
    ];

    let action_ref = stage.add_node("/node/action_btn", action_btn);
    let field_ref = stage.add_node("/node/field", field);
    let click_ref = stage.add_node("/node/click_only", click_only);

    stage.add_node("/node/win", win);
    stage.register_app("/app", &["/node/win"]);

    let pid = process::id() as i32;

    let find = |req: u32| -> Vec<(u32, i32)> {
        stage.recorded.clear();
        stage.press.handle(PressAsk::Find {
            request: req,
            process: pid,
            width: 800,
            height: 600,
        });

        let events = stage.recorded.wait_until(|ev| {
            ev.iter()
                .any(|e| matches!(e, Event::Done(r, _) if *r == req))
        });

        events
            .into_iter()
            .filter_map(|e| match e {
                Event::Target { target, y, .. } => Some((target, y)),
                _ => None,
            })
            .collect()
    };

    let targets = find(1);
    let field_id = targets.iter().find(|(_, y)| *y == 60).unwrap().0;

    stage.press.handle(PressAsk::Press {
        request: 1,
        target: field_id,
        is_secondary: false,
    });

    let events = stage
        .recorded
        .wait_until(|ev| ev.contains(&Event::Pressed(1)));

    assert!(events.contains(&Event::Pressed(1)));
    assert_eq!(field_ref.lock().did_focus.load(Ordering::Acquire), 1);

    let targets = find(2);
    let click_id = targets.iter().find(|(_, y)| *y == 110).unwrap().0;

    click_ref.lock().extents = (15, 115, 80, 30);
    stage.press.handle(PressAsk::Press {
        request: 2,
        target: click_id,
        is_secondary: false,
    });

    let events = stage.recorded.wait_until(|ev| {
        ev.iter()
            .any(|e| matches!(e, Event::Click { request: 2, .. }))
    });

    assert!(events.contains(&Event::Click {
        request: 2,
        x: 15,
        y: 115,
        width: 80,
        height: 30,
        is_secondary: false,
    }));

    let targets = find(3);
    let btn_id = targets.iter().find(|(_, y)| *y == 10).unwrap().0;

    stage.press.handle(PressAsk::Press {
        request: 3,
        target: btn_id,
        is_secondary: true,
    });

    let events = stage.recorded.wait_until(|ev| {
        ev.iter()
            .any(|e| matches!(e, Event::Click { request: 3, .. }))
    });

    assert!(events.contains(&Event::Click {
        request: 3,
        x: 10,
        y: 10,
        width: 80,
        height: 30,
        is_secondary: true,
    }));

    let targets = find(4);
    let btn_id = targets.iter().find(|(_, y)| *y == 10).unwrap().0;

    action_ref.lock().states = state_bits(&[STATE_SENSITIVE]);
    stage.press.handle(PressAsk::Press {
        request: 4,
        target: btn_id,
        is_secondary: false,
    });

    let events = stage
        .recorded
        .wait_until(|ev| ev.contains(&Event::Failed(4, PressFailed::Gone)));

    assert!(events.contains(&Event::Failed(4, PressFailed::Gone)));
}

#[test]
fn handles_strangers_slow_silent_cycle_flood_and_lying_extents() {
    let limits = Limits {
        node_deadline: Duration::from_millis(60),
        total_deadline: Duration::from_millis(400),
        first_batch_by: Duration::from_millis(40),
        max_nodes: 30,
        max_targets: 20,
        max_depth: 8,
        max_children: 40,
    };
    let stage = Stage::started("strangers", true, limits);
    let bus = stage.bus_name();

    let mut good = FakeNodeState::new(
        ROLE_PUSH_BUTTON,
        &[STATE_SHOWING, STATE_SENSITIVE],
        (20, 20, 80, 30),
    );

    good.actions
        .push(("press".into(), String::new(), String::new()));

    let mut silent = FakeNodeState::new(
        ROLE_PUSH_BUTTON,
        &[STATE_SHOWING, STATE_SENSITIVE],
        (20, 60, 80, 30),
    );

    silent.delay = Duration::from_secs(5);

    let mut lying = FakeNodeState::new(
        ROLE_PUSH_BUTTON,
        &[STATE_SHOWING, STATE_SENSITIVE],
        (100_000, -100_000, 999_999, 30),
    );

    lying
        .actions
        .push(("press".into(), String::new(), String::new()));

    let mut cycle_a = FakeNodeState::new(
        ROLE_PANEL,
        &[STATE_SHOWING, STATE_SENSITIVE],
        (0, 0, 800, 600),
    );

    cycle_a.children.push(obj(&bus, "/node/cycle_b"));

    let mut cycle_b = FakeNodeState::new(
        ROLE_PANEL,
        &[STATE_SHOWING, STATE_SENSITIVE],
        (0, 0, 800, 600),
    );

    cycle_b.children.push(obj(&bus, "/node/cycle_a"));

    let mut flood_children = Vec::new();

    for index in 0..50 {
        let path = format!("/node/flood_{index}");
        let mut child = FakeNodeState::new(
            ROLE_PUSH_BUTTON,
            &[STATE_SHOWING, STATE_SENSITIVE],
            (10 + (index % 10) * 50, 120 + (index / 10) * 40, 40, 30),
        );

        child
            .actions
            .push(("press".into(), String::new(), String::new()));
        stage.add_node(&path, child);
        flood_children.push(obj(&bus, &path));
    }

    let mut win = FakeNodeState::new(
        ROLE_FRAME,
        &[STATE_ACTIVE, STATE_SHOWING, STATE_SENSITIVE],
        (0, 0, 800, 600),
    );

    win.children = vec![
        obj(&bus, "/node/good"),
        obj(&bus, "/node/silent"),
        obj(&bus, "/node/lying"),
        obj(&bus, "/node/cycle_a"),
    ];
    win.children.extend(flood_children);

    stage.add_node("/node/good", good);
    stage.add_node("/node/silent", silent);
    stage.add_node("/node/lying", lying);
    stage.add_node("/node/cycle_a", cycle_a);
    stage.add_node("/node/cycle_b", cycle_b);
    stage.add_node("/node/win", win);
    stage.register_app("/app", &["/node/win"]);

    let started = Instant::now();

    stage.press.handle(PressAsk::Find {
        request: 1,
        process: process::id() as i32,
        width: 800,
        height: 600,
    });

    let events = stage
        .recorded
        .wait_until(|ev| ev.iter().any(|e| matches!(e, Event::Done(1, _))));

    assert!(started.elapsed() < Duration::from_secs(2));
    assert!(events.contains(&Event::Done(1, PressFound::TimedOut)));
    assert!(events.iter().any(|e| matches!(
        e,
        Event::Target {
            x: 20,
            y: 20,
            width: 80,
            height: 30,
            ..
        }
    )));
    assert!(
        events
            .iter()
            .filter(|e| matches!(e, Event::Target { .. }))
            .count()
            <= limits.max_targets
    );
}

#[test]
fn restores_is_enabled_respecting_magnifier_and_screen_reader() {
    let stage = Stage::started("enabled", false, Limits::default());

    assert!(!stage.is_enabled.load(Ordering::Acquire));

    stage.press.handle(PressAsk::Find {
        request: 1,
        process: process::id() as i32,
        width: 800,
        height: 600,
    });

    let events = stage
        .recorded
        .wait_until(|ev| ev.iter().any(|e| matches!(e, Event::Done(1, _))));

    assert!(events.contains(&Event::Done(1, PressFound::JustEnabled)));

    let deadline = Instant::now() + PATIENCE;

    while stage.is_enabled.load(Ordering::Acquire) && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(10));
    }

    assert!(!stage.is_enabled.load(Ordering::Acquire));

    let focus = Focus::over_hub(Arc::clone(&stage.hub));

    focus.set_sink(Arc::new(NullFocusSink));
    focus.wants(true);

    let deadline = Instant::now() + PATIENCE;

    while !stage.is_enabled.load(Ordering::Acquire) && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(10));
    }

    assert!(stage.is_enabled.load(Ordering::Acquire));

    stage.recorded.clear();
    stage.press.handle(PressAsk::Find {
        request: 2,
        process: process::id() as i32,
        width: 800,
        height: 600,
    });
    stage
        .recorded
        .wait_until(|ev| ev.iter().any(|e| matches!(e, Event::Done(2, _))));
    stage.press.handle(PressAsk::Cancel { request: 2 });

    assert!(stage.is_enabled.load(Ordering::Acquire));

    focus.wants(false);

    let deadline = Instant::now() + PATIENCE;

    while stage.is_enabled.load(Ordering::Acquire) && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(10));
    }

    assert!(!stage.is_enabled.load(Ordering::Acquire));

    stage.recorded.clear();
    stage.screen_reader_enabled.store(true, Ordering::Release);
    stage.press.handle(PressAsk::Find {
        request: 3,
        process: process::id() as i32,
        width: 800,
        height: 600,
    });
    stage
        .recorded
        .wait_until(|ev| ev.iter().any(|e| matches!(e, Event::Done(3, _))));
    stage.press.handle(PressAsk::Cancel { request: 3 });

    assert!(stage.is_enabled.load(Ordering::Acquire));
}

#[test]
fn sixteen_control_window_finds_under_150ms_and_presses_button() {
    let stage = Stage::started("latency-16", true, Limits::default());
    let bus = stage.bus_name();
    let mut children = Vec::new();
    let mut first_ref = None;

    for i in 0..16i32 {
        let path = format!("/node/btn_{i}");
        let mut button = FakeNodeState::new(
            ROLE_PUSH_BUTTON,
            &[STATE_SHOWING, STATE_SENSITIVE],
            (20 + (i % 4) * 140, 20 + (i / 4) * 50, 120, 34),
        );

        button
            .actions
            .push(("press".into(), String::new(), String::new()));

        let added = stage.add_node(&path, button);

        if i == 0 {
            first_ref = Some(added);
        }

        children.push(obj(&bus, &path));
    }

    let mut win = FakeNodeState::new(
        ROLE_FRAME,
        &[STATE_ACTIVE, STATE_SHOWING, STATE_SENSITIVE],
        (0, 0, 800, 600),
    );

    win.children = children;
    stage.add_node("/node/win", win);
    stage.register_app("/app", &["/node/win"]);

    let started = Instant::now();

    stage.press.handle(PressAsk::Find {
        request: 1,
        process: process::id() as i32,
        width: 800,
        height: 600,
    });

    let _events = stage.recorded.wait_until(|ev| {
        ev.iter()
            .any(|e| matches!(e, Event::Batch(1) | Event::Done(1, _)))
    });
    let first_batch = started.elapsed();

    assert!(
        first_batch < Duration::from_millis(150),
        "first batch took {first_batch:?}"
    );

    let events = stage
        .recorded
        .wait_until(|ev| ev.iter().any(|e| matches!(e, Event::Done(1, _))));

    assert!(events.contains(&Event::Done(1, PressFound::Ok)));

    let targets: Vec<u32> = events
        .iter()
        .filter_map(|e| match e {
            Event::Target { target, .. } => Some(*target),
            _ => None,
        })
        .collect();

    assert_eq!(targets.len(), 16);

    stage.press.handle(PressAsk::Press {
        request: 1,
        target: targets[0],
        is_secondary: false,
    });

    let events = stage
        .recorded
        .wait_until(|ev| ev.contains(&Event::Pressed(1)));

    assert!(events.contains(&Event::Pressed(1)));
    assert_eq!(*first_ref.unwrap().lock().did_actions.lock(), [0]);
}

#[test]
fn press_during_slow_scan_is_not_lost_and_ends_scan_without_done() {
    let limits = Limits {
        node_deadline: Duration::from_millis(200),
        total_deadline: Duration::from_millis(2000),
        first_batch_by: Duration::from_millis(20),
        max_nodes: 100,
        max_targets: 100,
        max_depth: 8,
        max_children: 50,
    };
    let stage = Stage::started("press-during-scan", true, limits);
    let bus = stage.bus_name();

    let mut fast = FakeNodeState::new(
        ROLE_PUSH_BUTTON,
        &[STATE_SHOWING, STATE_SENSITIVE],
        (20, 20, 80, 30),
    );

    fast.actions
        .push(("press".into(), String::new(), String::new()));

    let fast_ref = stage.add_node("/node/fast", fast);

    let mut children = vec![obj(&bus, "/node/fast")];

    for i in 0..8 {
        let path = format!("/node/slow_{i}");
        let mut slow = FakeNodeState::new(
            ROLE_PUSH_BUTTON,
            &[STATE_SHOWING, STATE_SENSITIVE],
            (20, 60 + i * 40, 80, 30),
        );

        slow.delay = Duration::from_millis(80);
        stage.add_node(&path, slow);
        children.push(obj(&bus, &path));
    }

    let mut win = FakeNodeState::new(
        ROLE_FRAME,
        &[STATE_ACTIVE, STATE_SHOWING, STATE_SENSITIVE],
        (0, 0, 800, 600),
    );

    win.children = children;
    stage.add_node("/node/win", win);
    stage.register_app("/app", &["/node/win"]);

    stage.press.handle(PressAsk::Find {
        request: 1,
        process: process::id() as i32,
        width: 800,
        height: 600,
    });

    let events = stage
        .recorded
        .wait_until(|ev| ev.iter().any(|e| matches!(e, Event::Batch(1))));
    let target_id = events
        .iter()
        .find_map(|e| match e {
            Event::Target { target, .. } => Some(*target),
            _ => None,
        })
        .unwrap();

    stage.press.handle(PressAsk::Press {
        request: 1,
        target: target_id,
        is_secondary: false,
    });

    let events = stage
        .recorded
        .wait_until(|ev| ev.contains(&Event::Pressed(1)));

    assert!(events.contains(&Event::Pressed(1)));
    assert!(!events.iter().any(|e| matches!(e, Event::Done(1, _))));
    assert_eq!(*fast_ref.lock().did_actions.lock(), [0]);
}

#[test]
fn slow_do_action_and_slow_grab_focus_are_not_pressed_twice() {
    let limits = Limits {
        node_deadline: Duration::from_millis(60),
        ..Limits::default()
    };
    let stage = Stage::started("no-double-press", true, limits);
    let bus = stage.bus_name();

    let mut slow_btn = FakeNodeState::new(
        ROLE_PUSH_BUTTON,
        &[STATE_SHOWING, STATE_SENSITIVE],
        (20, 20, 80, 30),
    );

    slow_btn
        .actions
        .push(("press".into(), String::new(), String::new()));

    let slow_field = FakeNodeState::new(
        ROLE_ENTRY,
        &[
            STATE_SHOWING,
            STATE_SENSITIVE,
            STATE_EDITABLE,
            STATE_FOCUSABLE,
        ],
        (20, 80, 160, 30),
    );

    let btn_ref = stage.add_node("/node/slow_btn", slow_btn);
    let field_ref = stage.add_node("/node/slow_field", slow_field);

    let mut win = FakeNodeState::new(
        ROLE_FRAME,
        &[STATE_ACTIVE, STATE_SHOWING, STATE_SENSITIVE],
        (0, 0, 800, 600),
    );

    win.children = vec![obj(&bus, "/node/slow_btn"), obj(&bus, "/node/slow_field")];
    stage.add_node("/node/win", win);
    stage.register_app("/app", &["/node/win"]);

    let pid = process::id() as i32;

    stage.press.handle(PressAsk::Find {
        request: 1,
        process: pid,
        width: 800,
        height: 600,
    });

    let events = stage
        .recorded
        .wait_until(|ev| ev.iter().any(|e| matches!(e, Event::Done(1, _))));
    let btn_id = events
        .iter()
        .find_map(|e| match e {
            Event::Target { target, y: 20, .. } => Some(*target),
            _ => None,
        })
        .unwrap();

    btn_ref.lock().action_delay = Duration::from_millis(250);
    stage.press.handle(PressAsk::Press {
        request: 1,
        target: btn_id,
        is_secondary: false,
    });

    let events = stage
        .recorded
        .wait_until(|ev| ev.contains(&Event::Pressed(1)));

    assert!(events.contains(&Event::Pressed(1)));
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, Event::Click { request: 1, .. }))
    );

    thread::sleep(Duration::from_millis(320));

    assert_eq!(*btn_ref.lock().did_actions.lock(), [0]);

    stage.recorded.clear();
    stage.press.handle(PressAsk::Find {
        request: 2,
        process: pid,
        width: 800,
        height: 600,
    });

    let events = stage
        .recorded
        .wait_until(|ev| ev.iter().any(|e| matches!(e, Event::Done(2, _))));
    let field_id = events
        .iter()
        .find_map(|e| match e {
            Event::Target { target, y: 80, .. } => Some(*target),
            _ => None,
        })
        .unwrap();

    field_ref.lock().action_delay = Duration::from_millis(250);
    stage.press.handle(PressAsk::Press {
        request: 2,
        target: field_id,
        is_secondary: false,
    });

    let events = stage
        .recorded
        .wait_until(|ev| ev.contains(&Event::Pressed(2)));

    assert!(events.contains(&Event::Pressed(2)));
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, Event::Click { request: 2, .. }))
    );

    thread::sleep(Duration::from_millis(320));

    assert_eq!(field_ref.lock().did_focus.load(Ordering::Acquire), 1);
}

#[test]
fn control_scrolled_out_of_viewport_gets_no_letter_and_toggle_button_is_found() {
    const ROLE_VIEWPORT: u32 = 68;
    const ROLE_TOGGLE_BUTTON: u32 = 62;

    let stage = Stage::started("viewport-clip", true, Limits::default());
    let bus = stage.bus_name();

    let toggle = FakeNodeState::new(
        ROLE_TOGGLE_BUTTON,
        &[STATE_SHOWING, STATE_SENSITIVE],
        (20, 20, 80, 30),
    );
    let scrolled_out = FakeNodeState::new(
        ROLE_PUSH_BUTTON,
        &[STATE_SHOWING, STATE_SENSITIVE],
        (20, 300, 80, 30),
    );
    let mut viewport = FakeNodeState::new(
        ROLE_VIEWPORT,
        &[STATE_SHOWING, STATE_SENSITIVE],
        (0, 0, 400, 200),
    );

    viewport.children = vec![obj(&bus, "/node/toggle"), obj(&bus, "/node/scrolled_out")];

    let mut win = FakeNodeState::new(
        ROLE_FRAME,
        &[STATE_ACTIVE, STATE_SHOWING, STATE_SENSITIVE],
        (0, 0, 800, 600),
    );

    win.children = vec![obj(&bus, "/node/viewport")];

    stage.add_node("/node/toggle", toggle);
    stage.add_node("/node/scrolled_out", scrolled_out);
    stage.add_node("/node/viewport", viewport);
    stage.add_node("/node/win", win);
    stage.register_app("/app", &["/node/win"]);

    stage.press.handle(PressAsk::Find {
        request: 1,
        process: process::id() as i32,
        width: 800,
        height: 600,
    });

    let events = stage
        .recorded
        .wait_until(|ev| ev.iter().any(|e| matches!(e, Event::Done(1, _))));
    let targets: Vec<i32> = events
        .iter()
        .filter_map(|e| match e {
            Event::Target { y, .. } => Some(*y),
            _ => None,
        })
        .collect();

    assert_eq!(targets, [20]);
}
