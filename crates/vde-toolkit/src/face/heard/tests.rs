use std::{
    collections::HashMap,
    env, fs,
    future::poll_fn,
    io::{BufRead, BufReader},
    num::NonZeroUsize,
    path::PathBuf,
    pin::Pin,
    process::{self, Child, Command, Stdio},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::channel,
    },
    thread,
    time::{Duration, Instant},
};

use futures_core::Stream;
use parking_lot::Mutex;
use vde_aloud::{Act, Aloud, Node, Program, Role, State, Urgency};
use vde_core::{Key, Modifiers, Secret};
use vde_widgets::{Icon, Measure, Question, Rect};
use zbus::{
    Connection, Message as Sent, MessageStream, OwnedObjectPath, OwnedVariant, Variant, block_on,
    connection::Builder,
    export::serde::{Deserialize, Serialize},
    message::Type,
};

use crate::{
    app::{App, Voiced},
    desk::{Desk, Wish},
    element::{
        Aside, Element, Frame, Item, Leaf, Many, SecretTyping, Spot, Steer, Steered, Tone, Towards,
    },
    face::{
        Face, Over,
        tests::{face, press},
    },
    listening::Listening,
    picking::{Chosen, Pick, Picks},
};

const PATIENCE: Duration = Duration::from_secs(20);
const QUIET: Duration = Duration::from_millis(300);
const ROOT: &str = "/org/a11y/atspi/accessible/root";
const ACCESSIBLE: &str = "org.a11y.atspi.Accessible";
const ACTION: &str = "org.a11y.atspi.Action";
const COMPONENT: &str = "org.a11y.atspi.Component";
const TEXT: &str = "org.a11y.atspi.Text";
const EDITABLE: &str = "org.a11y.atspi.EditableText";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
const CHECKED: u32 = 4;
const FOCUSED: u32 = 12;
const FILES: usize = 100_000;

#[derive(Default)]
struct Account {
    is_only_read: bool,
    name: String,
    secret: Secret,
    is_dark: bool,
    saved: u32,
    chosen: Option<usize>,
}

#[derive(Clone)]
enum Told {
    Named(String),
    Typed(Secret),
    Dark,
    Save,
    Picked(Pick),
}

struct Daemon {
    folder: PathBuf,
    address: String,
    child: Child,
}

struct StandIn {
    connection: Connection,
    is_enabled: Arc<AtomicBool>,
    program: Arc<Mutex<String>>,
}

struct Monitor {
    seen: Arc<Mutex<Vec<Sent>>>,
}

struct Stage {
    face: Face<Account>,
    listening: Listening,
    monitor: Monitor,
    stand_in: StandIn,
    reader: Connection,
    _aloud: Aloud,
    _daemon: Daemon,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Found {
    path: String,
    role: String,
    name: String,
    description: String,
    states: Vec<u32>,
    attributes: Vec<(String, String)>,
    interfaces: Vec<String>,
    text: Option<String>,
}

impl App for Account {
    type Message = Told;

    fn title(&self) -> String {
        "Account".to_owned()
    }

    fn is_worked_by_screen_readers(&self) -> bool {
        !self.is_only_read
    }

    fn view(&self) -> Element<Told> {
        let files = Element::Many(Many {
            count: FILES,
            wide: None,
            tall: 30.0,
            is_a_table: false,
            made: Rc::new(|at| {
                Element::Item(Item {
                    icon: None,
                    picture: None,
                    text: format!("File {at}"),
                    tone: Tone::Plain,
                    about: String::new(),
                    is_chosen: false,
                    means: None,
                    menu: None,
                })
            }),
            picks: Some(Picks {
                chosen: Rc::new(self.chosen.map_or_else(Chosen::default, Chosen::only)),
                has_the_keys: false,
                said: Rc::new(Told::Picked),
                menu: None,
                gives: None,
            }),
            naming: None,
            named: None,
        });

        Element::column(vec![
            Element::heading("Sign in"),
            Element::typing("name", &self.name, Told::Named),
            Element::Secret(SecretTyping {
                key: "password".to_owned(),
                text: self.secret.clone(),
                unless_typed: "Password".to_owned(),
                icon: None,
                takes_the_keys: false,
                is_wide: false,
                is_hidden: true,
                typed: Rc::new(Told::Typed),
                entered: None,
            }),
            Element::switch("Dark", self.is_dark, Told::Dark),
            Element::button("Save", Told::Save),
            Element::scrolled("files", files),
        ])
    }

    fn update(&mut self, message: Told, desk: &mut Desk<Told>) {
        match message {
            Told::Named(name) => self.name = name,
            Told::Typed(secret) => self.secret = secret,
            Told::Dark => self.is_dark = !self.is_dark,
            Told::Picked(Pick::Only(at)) => self.chosen = Some(at),
            Told::Picked(_) => {}

            Told::Save => {
                self.saved += 1;
                desk.say("Saved");
            }
        }
    }
}

impl Daemon {
    fn started(name: &str) -> Self {
        let folder = env::temp_dir().join(format!("vde-heard-{name}-{}", process::id()));

        fs::create_dir_all(&folder).unwrap();

        let socket = folder.join("bus").display().to_string();
        let rules = folder.join("bus.conf");

        fs::write(
            &rules,
            format!(
                "<busconfig><type>session</type><listen>unix:path={socket}</listen>\
                 <auth>EXTERNAL</auth><policy context=\"default\"><allow own=\"*\"/>\
                 <allow send_destination=\"*\" eavesdrop=\"true\"/><allow eavesdrop=\"true\"/>\
                 </policy></busconfig>"
            ),
        )
        .unwrap();

        let mut child = Command::new("dbus-daemon")
            .arg("--nofork")
            .arg("--print-address")
            .arg(format!("--config-file={}", rules.display()))
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut address = String::new();

        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut address)
            .unwrap();

        Self {
            folder,
            address: address.trim().to_owned(),
            child,
        }
    }

    fn connected(&self) -> Connection {
        let many = NonZeroUsize::new(100_000).unwrap();

        block_on(
            Builder::address(self.address.as_str())
                .max_queued(many)
                .build(),
        )
        .unwrap()
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = fs::remove_dir_all(&self.folder);
    }
}

async fn next(messages: &mut MessageStream) -> Option<Sent> {
    poll_fn(|context| Pin::new(&mut *messages).poll_next(context))
        .await
        .and_then(Result::ok)
}

impl StandIn {
    fn serving(daemon: &Daemon, is_enabled: bool) -> Self {
        let connection = daemon.connected();
        let is_enabled = Arc::new(AtomicBool::new(is_enabled));
        let program = Arc::new(Mutex::new(String::new()));
        let (ready, is_ready) = channel();

        let (served, enabled, embedded) = (
            connection.clone(),
            Arc::clone(&is_enabled),
            Arc::clone(&program),
        );
        let address = daemon.address.clone();

        thread::spawn(move || {
            block_on(async move {
                let mut calls = MessageStream::from(&served);

                served.request_name("org.a11y.Bus").await.unwrap();
                served
                    .request_name("org.a11y.atspi.Registry")
                    .await
                    .unwrap();
                ready.send(()).unwrap();

                while let Some(call) = next(&mut calls).await {
                    let header = call.header();

                    if header.message_type() != Type::MethodCall {
                        continue;
                    }

                    match header.member().map(|member| member.as_str()) {
                        Some("GetAddress") => served.reply(&header, &address).await.unwrap(),

                        Some("GetAll") => {
                            let is_on = enabled.load(Ordering::Acquire);
                            let status = HashMap::from([
                                ("IsEnabled", Variant::from(is_on)),
                                ("ScreenReaderEnabled", Variant::from(is_on)),
                            ]);

                            served.reply(&header, &status).await.unwrap();
                        }

                        Some("Embed") => {
                            let ((name, _),): ((String, OwnedObjectPath),) =
                                call.body().deserialize().unwrap();
                            let desktop = (
                                "org.a11y.atspi.Registry",
                                OwnedObjectPath::try_from(ROOT).unwrap(),
                            );

                            *embedded.lock() = name;
                            served.reply(&header, &(desktop,)).await.unwrap();
                        }

                        _ => {}
                    }
                }
            });
        });
        is_ready.recv().unwrap();

        Self {
            connection,
            is_enabled,
            program,
        }
    }

    fn is_switched(&self, is_on: bool) {
        self.is_enabled.store(is_on, Ordering::Release);

        let changed = HashMap::from([("IsEnabled", Variant::from(is_on))]);
        let unsaid: Vec<&str> = Vec::new();

        block_on(self.connection.emit_signal(
            None::<&str>,
            "/org/a11y/bus",
            PROPERTIES,
            "PropertiesChanged",
            &("org.a11y.Status", changed, unsaid),
        ))
        .unwrap();
    }
}

impl Monitor {
    fn watching(daemon: &Daemon) -> Self {
        let connection = daemon.connected();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&seen);
        let mut messages = MessageStream::from(&connection);
        let everything: Vec<&str> = Vec::new();

        block_on(connection.call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus.Monitoring"),
            "BecomeMonitor",
            &(everything, 0_u32),
        ))
        .unwrap();

        thread::spawn(move || {
            block_on(async {
                while let Some(message) = next(&mut messages).await {
                    kept.lock().push(message);
                }
            });
        });

        Self { seen }
    }

    fn signals(&self, program: &str) -> Vec<(String, String, String)> {
        self.seen
            .lock()
            .iter()
            .filter_map(|message| {
                let header = message.header();
                let is_of_the_program = header.message_type() == Type::Signal
                    && header
                        .sender()
                        .is_some_and(|sender| sender.as_str() == program);

                is_of_the_program.then(|| {
                    let detail = message
                        .body()
                        .deserialize::<(
                            String,
                            i32,
                            i32,
                            OwnedVariant,
                            HashMap<String, OwnedVariant>,
                        )>()
                        .map(|body| body.0)
                        .unwrap_or_default();

                    (
                        header.member().unwrap().to_string(),
                        detail,
                        header.path().unwrap().to_string(),
                    )
                })
            })
            .collect()
    }

    fn holds(&self, words: &str) -> bool {
        self.seen.lock().iter().any(|message| {
            message
                .data()
                .windows(words.len())
                .any(|window| window == words.as_bytes())
        })
    }
}

impl Stage {
    fn new(name: &str, is_enabled: bool) -> Self {
        Self::showing(name, is_enabled, Account::default())
    }

    fn showing(name: &str, is_enabled: bool, app: Account) -> Self {
        let daemon = Daemon::started(name);
        let monitor = Monitor::watching(&daemon);
        let stand_in = StandIn::serving(&daemon, is_enabled);
        let reader = daemon.connected();
        let program = Program {
            name: "account".to_owned(),
            toolkit: "vde-toolkit".to_owned(),
            version: "1".to_owned(),
            locale: "en".to_owned(),
        };

        let aloud = Aloud::on_the_bus_at(daemon.address.clone(), program).unwrap();
        let listening = Listening::with(Some(aloud.window(|| {})));

        Self {
            face: face(app),
            listening,
            monitor,
            stand_in,
            reader,
            _aloud: aloud,
            _daemon: daemon,
        }
    }

    fn goes_on(&mut self) {
        let now = Instant::now();

        self.listening.hears(&mut self.face, now);
        self.face.settle(now);
        self.listening.tells(&mut self.face, true, now);
    }

    fn goes_on_for(&mut self, long: Duration) {
        let until = Instant::now() + long;

        while Instant::now() < until {
            self.goes_on();
            thread::sleep(Duration::from_millis(5));
        }
    }

    fn until<T>(&mut self, wanted: &str, mut found: impl FnMut(&mut Self) -> Option<T>) -> T {
        let until = Instant::now() + PATIENCE;

        loop {
            self.goes_on();

            if let Some(found) = found(self) {
                return found;
            }

            assert!(
                Instant::now() < until,
                "never came: {wanted}\n{:#?}\n{:#?}",
                self.monitor.signals(&self.program()),
                self.walked()
            );

            thread::sleep(Duration::from_millis(5));
        }
    }

    fn program(&self) -> String {
        self.stand_in.program.lock().clone()
    }

    fn call<B>(&self, path: &str, interface: &str, member: &str, body: &B) -> zbus::Result<Sent>
    where
        B: Serialize + zbus::DynamicType,
    {
        block_on(self.reader.call_method(
            Some(self.program().as_str()),
            path,
            Some(interface),
            member,
            body,
        ))
    }

    fn property(&self, path: &str, name: &str) -> String {
        self.call(path, PROPERTIES, "Get", &(ACCESSIBLE, name))
            .ok()
            .and_then(|reply| reply.body().deserialize::<OwnedVariant>().ok())
            .and_then(|value| String::try_from(value).ok())
            .unwrap_or_default()
    }

    fn asked<T>(&self, path: &str, interface: &str, member: &str) -> Option<T>
    where
        T: for<'a> Deserialize<'a> + zbus::Type,
    {
        self.call(path, interface, member, &())
            .ok()
            .and_then(|reply| reply.body().deserialize().ok())
    }

    fn found(&self, path: &str) -> Found {
        let states: Vec<u32> = self.asked(path, ACCESSIBLE, "GetState").unwrap_or_default();
        let states = (0..64)
            .filter(|bit: &u32| {
                states
                    .get((bit / 32) as usize)
                    .is_some_and(|word| word & (1 << (bit % 32)) != 0)
            })
            .collect();
        let mut attributes: Vec<(String, String)> = self
            .asked::<HashMap<String, String>>(path, ACCESSIBLE, "GetAttributes")
            .unwrap_or_default()
            .into_iter()
            .collect();
        let text = self
            .call(path, TEXT, "GetText", &(0_i32, -1_i32))
            .ok()
            .and_then(|reply| reply.body().deserialize().ok());

        attributes.sort();

        Found {
            path: path.to_owned(),
            role: self
                .asked(path, ACCESSIBLE, "GetRoleName")
                .unwrap_or_default(),
            name: self.property(path, "Name"),
            description: self.property(path, "Description"),
            states,
            attributes,
            interfaces: self
                .asked(path, ACCESSIBLE, "GetInterfaces")
                .unwrap_or_default(),
            text,
        }
    }

    fn walked(&self) -> Vec<Found> {
        let mut all = Vec::new();
        let mut left = vec![ROOT.to_owned()];

        while let Some(path) = left.pop() {
            let children: Vec<(String, OwnedObjectPath)> = self
                .asked(&path, ACCESSIBLE, "GetChildren")
                .unwrap_or_default();

            left.extend(
                children
                    .into_iter()
                    .rev()
                    .map(|(_, child)| child.as_str().to_owned()),
            );
            all.push(self.found(&path));
        }

        all
    }

    fn seen(&mut self, role: &str, name: &str) -> Found {
        let wanted = format!("a {role} called {name:?}");

        self.until(&wanted, |stage| {
            if stage.program().is_empty() {
                return None;
            }

            stage
                .walked()
                .into_iter()
                .find(|found| found.role == role && found.name == name)
        })
    }

    fn presses(&mut self, found: &Found) {
        let is_done: bool = self
            .call(&found.path, ACTION, "DoAction", &(0_i32,))
            .unwrap_or_else(|error| panic!("{error}: {found:?}"))
            .body()
            .deserialize()
            .unwrap();

        assert!(is_done, "{found:?} takes no press");
    }

    fn hears(&mut self, member: &str, detail: &str) {
        let wanted = format!("{member}:{detail}");

        self.until(&wanted, |stage| {
            stage
                .monitor
                .signals(&stage.program())
                .iter()
                .any(|(heard, about, _)| heard == member && about == detail)
                .then_some(())
        });
    }
}

#[test]
#[ignore = "needs dbus-daemon"]
fn with_nobody_listening_nothing_is_built_and_nothing_is_sent_to_the_accessibility_bus() {
    let mut stage = Stage::new("nobody", false);

    stage.goes_on_for(QUIET);

    assert!(!stage.face.is_heard);
    assert!(stage.face.page.heard.is_none());
    assert_eq!(stage.program(), "");
    assert!(!stage.monitor.holds("org.a11y.atspi.Socket"));
    assert!(!stage.monitor.holds("org.a11y.atspi.Event"));
    assert!(!stage.monitor.holds("Sign in"));
}

#[test]
#[ignore = "needs dbus-daemon"]
fn a_screen_reader_that_arrives_is_told_of_the_window_and_one_that_leaves_of_nothing() {
    let mut stage = Stage::new("arrives", false);

    stage.goes_on_for(QUIET);
    stage.stand_in.is_switched(true);
    stage.seen("push button", "Save");

    stage.stand_in.is_switched(false);
    stage.until("the screen reader to have left", |stage| {
        (!stage.face.is_heard && stage.face.page.heard.is_none()).then_some(())
    });
}

#[test]
#[ignore = "needs dbus-daemon"]
fn the_window_is_read_pressed_and_written_in_and_what_happens_is_heard() {
    let mut stage = Stage::new("worked", true);

    let save = stage.seen("push button", "Save");
    let all = stage.walked();
    let has = |role: &str, name: &str| {
        all.iter()
            .any(|found| found.role == role && found.name == name)
    };

    assert!(has("frame", "Account"), "{all:#?}");
    assert!(
        has("heading", "Sign in") || has("label", "Sign in"),
        "{all:#?}"
    );
    assert!(has("switch", "Dark"), "{all:#?}");
    assert!(has("password text", "Password"), "{all:#?}");

    let rows: Vec<&Found> = all
        .iter()
        .filter(|found| found.role == "list item")
        .collect();
    let list = all.iter().find(|found| found.role == "list").unwrap();

    assert!(!rows.is_empty() && rows.len() < 40, "{} rows", rows.len());
    assert_eq!(rows[0].name, "File 0");
    assert_eq!(
        rows[0].attributes,
        [
            ("posinset".to_owned(), "1".to_owned()),
            ("setsize".to_owned(), FILES.to_string())
        ]
    );
    assert!(list.description.contains("100"), "{list:?}");

    stage.presses(&save);
    stage.until("the press", |stage| {
        (stage.face.app.saved == 1).then_some(())
    });
    stage.hears("Announcement", "");

    let dark = stage.seen("switch", "Dark");

    assert!(!dark.states.contains(&CHECKED));

    stage.presses(&dark);
    stage.until("the switch", |stage| stage.face.app.is_dark.then_some(()));
    stage.hears("StateChanged", "checked");

    assert!(stage.found(&dark.path).states.contains(&CHECKED));

    let row = rows[1].clone();

    stage.presses(&row);
    stage.until("the row", |stage| {
        (stage.face.app.chosen == Some(1)).then_some(())
    });
    stage.hears("StateChanged", "selected");

    let entry = stage
        .walked()
        .into_iter()
        .find(|found| found.role == "entry")
        .unwrap();

    stage
        .call(&entry.path, EDITABLE, "SetTextContents", &("Ada Łukasz",))
        .unwrap();
    stage.until("the text", |stage| {
        (stage.face.app.name == "Ada Łukasz").then_some(())
    });
    stage.hears("TextChanged", "insert");
    stage.hears("TextCaretMoved", "");

    let written = stage.until("the text to be told", |stage| {
        Some(stage.found(&entry.path)).filter(|found| found.text.as_deref() == Some("Ada Łukasz"))
    });

    assert!(written.states.contains(&FOCUSED));

    press(&mut stage.face, Key::Letter('!'), Modifiers::NONE);
    stage.until("what is typed by keys", |stage| {
        (stage.found(&entry.path).text.as_deref() == Some("Ada Łukasz!")).then_some(())
    });
}

#[test]
#[ignore = "needs dbus-daemon"]
fn where_each_letter_of_a_field_lies_is_answered_and_a_place_names_its_letter() {
    const IN_THE_WINDOW: u32 = 1;

    let mut stage = Stage::showing(
        "letters",
        true,
        Account {
            name: "żółw".to_owned(),
            ..Account::default()
        },
    );

    let entry = stage.until("the field with its text", |stage| {
        if stage.program().is_empty() {
            return None;
        }

        stage
            .walked()
            .into_iter()
            .find(|found| found.role == "entry" && found.text.as_deref() == Some("żółw"))
    });
    let lies_at = |stage: &Stage, member: &str, letters: i32| {
        stage
            .call(&entry.path, TEXT, member, &(letters, IN_THE_WINDOW))
            .unwrap()
            .body()
            .deserialize::<(i32, i32, i32, i32)>()
            .unwrap()
    };

    let first = lies_at(&stage, "GetCharacterExtents", 0);
    let third = lies_at(&stage, "GetCharacterExtents", 2);

    assert!(first.2 > 0 && first.3 > 0, "{first:?}");
    assert_eq!(first.1, third.1);
    assert!(third.0 > first.0, "{first:?} {third:?}");

    let named: i32 = stage
        .call(
            &entry.path,
            TEXT,
            "GetOffsetAtPoint",
            &(third.0 + 1, third.1 + 1, IN_THE_WINDOW),
        )
        .unwrap()
        .body()
        .deserialize()
        .unwrap();

    assert_eq!(named, 2);

    let row: (String, i32, i32) = stage
        .call(&entry.path, TEXT, "GetStringAtOffset", &(0_i32, 3_u32))
        .unwrap()
        .body()
        .deserialize()
        .unwrap();

    assert_eq!(row, ("żółw".to_owned(), 0, 4));
}

#[test]
#[ignore = "needs dbus-daemon"]
fn neither_the_letters_nor_the_length_of_a_secret_are_ever_sent() {
    const SECRET: &str = "Zq7-kvXw9";

    let mut stage = Stage::new("secret", true);

    let field = stage.seen("password text", "Password");

    assert!(stage.call(&field.path, COMPONENT, "GrabFocus", &()).is_ok());

    stage.until("the keys in the field", |stage| {
        stage
            .found(&field.path)
            .states
            .contains(&FOCUSED)
            .then_some(())
    });
    stage.goes_on_for(QUIET);

    let before = stage.walked();
    let signals = stage.monitor.signals(&stage.program()).len();

    for letter in SECRET.chars() {
        press(&mut stage.face, Key::Letter(letter), Modifiers::NONE);
        stage.goes_on();
    }

    stage.goes_on_for(QUIET);

    assert_eq!(stage.face.app.secret.reveal(), SECRET);

    let after = stage.walked();

    assert_eq!(before, after);
    assert_eq!(
        stage.monitor.signals(&stage.program())[signals..],
        [],
        "typing a secret told something"
    );
    assert!(!stage.monitor.holds(SECRET));

    for (interface, member) in [(TEXT, "GetText"), (EDITABLE, "SetTextContents")] {
        assert!(stage.call(&field.path, interface, member, &("x",)).is_err());
    }

    assert_eq!(stage.face.app.secret.reveal(), SECRET);
}

#[test]
#[ignore = "needs dbus-daemon"]
fn a_window_that_asks_for_permission_is_read_but_nothing_on_the_bus_can_answer_it() {
    let app = Account {
        is_only_read: true,
        ..Account::default()
    };
    let mut stage = Stage::showing("consent", true, app);

    let save = stage.seen("push button", "Save");

    assert!(!save.interfaces.iter().any(|interface| interface == ACTION));
    assert!(
        stage
            .call(&save.path, ACTION, "DoAction", &(0_i32,))
            .is_err()
    );

    let grabbed: bool = stage
        .call(&save.path, COMPONENT, "GrabFocus", &())
        .unwrap()
        .body()
        .deserialize()
        .unwrap();

    assert!(!grabbed);

    stage.goes_on_for(QUIET);

    assert_eq!(stage.face.app.saved, 0);
    assert!(!stage.found(&save.path).states.contains(&FOCUSED));
}

struct Painted(Vec<usize>);

impl App for Painted {
    type Message = usize;

    fn title(&self) -> String {
        "Painted".to_owned()
    }

    fn view(&self) -> Element<usize> {
        Element::Spread
    }

    fn voiced(&self, _whole: Rect, _measure: &Measure) -> Vec<Voiced<usize>> {
        (0..2)
            .map(|at| Voiced::Item {
                rect: Rect::new(0.0, at as f32 * 20.0, 100.0, 20.0),
                name: format!("Line {at}"),
                about: String::new(),
                place: (at, 2),
                is_chosen: at == 0,
                means: at,
            })
            .collect()
    }

    fn update(&mut self, message: usize, _desk: &mut Desk<usize>) {
        self.0.push(message);
    }
}

struct Hushing;

impl App for Hushing {
    type Message = ();

    fn title(&self) -> String {
        "Hushing".to_owned()
    }

    fn view(&self) -> Element<()> {
        Element::text("Zq7-kvXw9").hushed("Shown, not told")
    }

    fn update(&mut self, (): (), _desk: &mut Desk<()>) {}
}

struct Sided {
    page: &'static str,
    ejected: u32,
}

impl App for Sided {
    type Message = &'static str;

    fn title(&self) -> String {
        "Sided".to_owned()
    }

    fn view(&self) -> Element<&'static str> {
        let spot = |name: &'static str| Spot {
            is_chosen: self.page == name,
            ..Spot::of(Icon::Drive, name, name)
        };

        Element::framed(Frame {
            aside: Some(Aside {
                foot: None,
                is_a_rail: false,
                view: Element::column(vec![
                    Element::label("Places"),
                    Element::Spot(spot("Home")),
                    Element::Spot(spot("Music")),
                    Element::label("Drives"),
                    Element::Spot(Spot {
                        end: Some((Icon::Close, "eject")),
                        ..spot("Stick")
                    }),
                ]),
                wide: None,
                resized: Rc::new(|_| "widened"),
            }),
            head: None,
            body: Element::column(vec![
                Element::Spot(spot("Found")),
                Element::heading(self.page).spoken(self.page),
            ]),
            foot: None,
        })
    }

    fn update(&mut self, message: &'static str, _desk: &mut Desk<&'static str>) {
        match message {
            "eject" => self.ejected += 1,
            "widened" => {}
            page => self.page = page,
        }
    }
}

#[test]
fn the_rows_of_a_side_bar_are_told_as_lists_named_by_their_headings_with_the_place_of_each() {
    let mut face = face(Sided {
        page: "Home",
        ejected: 0,
    });

    face.is_told_of_the_screen_reader(true);
    face.settle(Instant::now());

    let heard = face.heard(true);
    let lists: Vec<&Node> = every_node(&heard.window)
        .into_iter()
        .filter(|node| node.role == Role::List)
        .collect();
    let told: Vec<String> = lists
        .iter()
        .flat_map(|list| std::iter::once(*list).chain(&list.children))
        .map(|node| {
            format!(
                "{:?} {} {:?} {}",
                node.role,
                node.name,
                node.place,
                node.states.has(State::Selected)
            )
        })
        .collect();

    assert_eq!(
        told,
        [
            "List Places None false",
            "ListItem Home Some((1, 2)) true",
            "ListItem Music Some((2, 2)) false",
            "List Drives None false",
            "ListItem Stick Some((1, 1)) false",
        ]
    );

    let found = every_node(&heard.window)
        .into_iter()
        .find(|node| node.name == "Found")
        .unwrap();

    assert_eq!(found.role, Role::Button);

    let music = lists[0].children[1].clone();
    let eject = lists[1].children[0].children[0].clone();

    assert_eq!(eject.role, Role::Button);

    face.does(heard.does[&music.id], Act::Press, Instant::now());
    face.does(heard.does[&eject.id], Act::Press, Instant::now());
    face.settle(Instant::now());

    assert_eq!((face.app.page, face.app.ejected), ("Music", 1));

    let heard = face.heard(true);
    let all = every_node(&heard.window);
    let opened = all
        .iter()
        .find(|node| node.role == Role::Heading && node.name == "Music")
        .unwrap();

    assert_eq!(opened.speaks, Some(Urgency::Polite));
}

#[derive(Default)]
struct Map {
    steered: Vec<Steer>,
}

impl App for Map {
    type Message = Steer;

    fn title(&self) -> String {
        "Map".to_owned()
    }

    fn view(&self) -> Element<Steer> {
        Element::column(vec![Element::text("Screens").steered(Steered {
            key: "map".to_owned(),
            name: "Arrange".to_owned(),
            told: format!("moved {}", self.steered.len()),
            is_holding: !self.steered.is_empty(),
            said: Rc::new(|steer| steer),
        })])
    }

    fn update(&mut self, message: Steer, _desk: &mut Desk<Steer>) {
        self.steered.push(message);
    }
}

#[test]
fn a_steered_drawing_takes_the_arrows_enter_and_escape_once_it_holds_something() {
    let mut face = face(Map::default());

    face.is_told_of_the_screen_reader(true);
    face.settle(Instant::now());
    press(&mut face, Key::Tab, Modifiers::NONE);
    press(&mut face, Key::Escape, Modifiers::NONE);
    press(&mut face, Key::Tab, Modifiers::NONE);

    assert_eq!(face.app.steered, []);

    for (key, held) in [
        (Key::Left, Modifiers::NONE),
        (Key::Down, Modifiers::SHIFT),
        (Key::Enter, Modifiers::NONE),
        (Key::Escape, Modifiers::NONE),
    ] {
        press(&mut face, key, held);
        face.settle(Instant::now());
    }

    assert_eq!(
        face.app.steered,
        [
            Steer::Moves(Towards::Left),
            Steer::Sizes(Towards::Down),
            Steer::Takes,
            Steer::Back,
        ]
    );

    let heard = face.heard(true);
    let map = every_node(&heard.window)
        .into_iter()
        .find(|node| node.name == "Arrange")
        .unwrap();

    assert_eq!(map.role, Role::Canvas);
    assert_eq!(map.description, "moved 4");
    assert!(map.states.has(State::Focused));
    assert_eq!(map.speaks, Some(Urgency::Polite));
}

fn every_node(node: &Node) -> Vec<&Node> {
    std::iter::once(node)
        .chain(node.children.iter().flat_map(every_node))
        .collect()
}

#[test]
fn what_a_program_paints_itself_is_told_and_a_press_on_it_means_what_the_program_says() {
    let mut face = face(Painted(Vec::new()));

    face.is_told_of_the_screen_reader(true);
    face.settle(Instant::now());

    let heard = face.heard(true);
    let line = every_node(&heard.window)
        .into_iter()
        .find(|node| node.name == "Line 1")
        .unwrap()
        .clone();

    assert_eq!(line.role, Role::ListItem);
    assert_eq!(line.place, Some((2, 2)));

    face.does(heard.does[&line.id], Act::Press, Instant::now());

    assert_eq!(face.app.0, [1]);
}

struct Opening;

impl App for Opening {
    type Message = ();

    fn title(&self) -> String {
        "Opening".to_owned()
    }

    fn view(&self) -> Element<()> {
        Element::button("Begin", ()).raises("programs")
    }

    fn leaf(&self, _: &str) -> Option<Leaf<()>> {
        Some(Leaf {
            view: Element::button("Files", ()),
            wide: 300.0,
            tallest: 300.0,
        })
    }

    fn update(&mut self, (): (), _desk: &mut Desk<()>) {}
}

#[test]
fn a_popup_is_called_what_the_button_that_opens_it_is_called() {
    let mut face = face(Opening);
    let now = Instant::now();

    face.is_told_of_the_screen_reader(true);
    face.settle(now);

    let heard = face.heard(true);
    let button = every_node(&heard.window)
        .into_iter()
        .find(|node| node.name == "Begin")
        .unwrap();

    face.does(heard.does[&button.id], Act::Press, now);
    face.settle(now);

    let heard = face.heard(true);
    let popup = every_node(&heard.window)
        .into_iter()
        .find(|node| node.role == Role::Dialog)
        .unwrap();

    assert_eq!(popup.name, "Begin");
}

#[test]
fn a_secret_in_the_tree_has_neither_text_nor_a_way_to_write_it() {
    let mut face = face(Account {
        secret: Secret::new("Zq7-kvXw9".to_owned()),
        ..Account::default()
    });

    face.is_told_of_the_screen_reader(true);
    face.settle(Instant::now());

    let heard = face.heard(true);
    let all = every_node(&heard.window);
    let secret = all
        .iter()
        .find(|node| node.role == Role::SecretEntry)
        .unwrap();

    assert_eq!(secret.name, "Password");
    assert!(secret.written.is_none());
    assert!(!secret.acts.write && !secret.acts.mark);
    assert!(!format!("{:?}", heard.window).contains("Zq7"));
}

#[test]
fn what_is_hushed_is_on_the_screen_and_is_said_as_something_else() {
    let mut face = face(Hushing);

    face.is_told_of_the_screen_reader(true);
    face.settle(Instant::now());

    let told = format!("{:?}", face.heard(true).window);

    assert!(told.contains("Shown, not told"), "{told}");
    assert!(!told.contains("Zq7"), "{told}");
}

#[test]
fn the_title_bar_is_out_of_reach_while_a_question_lies_over_the_window() {
    let mut face = face(Account::default());

    face.is_told_of_the_screen_reader(true);
    face.settle(Instant::now());

    let close_of = |face: &Face<Account>| {
        let heard = face.heard(true);
        let bar = every_node(&heard.window)
            .into_iter()
            .find(|node| node.role == Role::ToolBar)
            .unwrap();
        let close = bar.children.last().unwrap();

        (close.acts.press, heard.does.get(&close.id).copied())
    };
    let (can_be_pressed, does) = close_of(&face);
    let does = does.unwrap();

    assert!(can_be_pressed);

    face.over = Some(Over::Question(Question::new(
        "Sure?".to_owned(),
        String::new(),
        "Yes",
        Told::Save,
    )));

    assert_eq!(close_of(&face), (false, None));

    face.does(does, Act::Press, Instant::now());

    assert!(!face.wishes().contains(&Wish::Close));

    face.over = None;
    face.does(does, Act::Press, Instant::now());

    assert!(face.wishes().contains(&Wish::Close));
}
