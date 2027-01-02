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
use vde_aloud::{Act, Aloud, Landmark, Node, Program, RelationKind, Role, State, Urgency};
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
        Aside, Column, Element, FieldEnd, Frame, Head, Item, Leaf, Line, Many, SecretTyping, Spot,
        Steer, Steered, TableCells, Tone, Towards,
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

#[test]
fn a_dialog_exposes_its_label_and_description_relations() {
    struct Explained;

    impl App for Explained {
        type Message = ();

        fn title(&self) -> String {
            "Explained".to_owned()
        }

        fn dialog(&self) -> Option<crate::Dialog<()>> {
            Some(crate::Dialog {
                icon: Icon::Info,
                title: "Explained".to_owned(),
                view: Element::column(vec![
                    Element::heading("Explained"),
                    Element::prose("A short description of the program.", Tone::Plain),
                    Element::button("OK", ()),
                ]),
                closed: (),
                wide: 360.0,
                tall: 200.0,
            })
        }

        fn view(&self) -> Element<()> {
            Element::button("Open", ())
        }

        fn update(&mut self, (): (), _desk: &mut Desk<()>) {}
    }

    let mut face = face(Explained);
    let now = Instant::now();

    face.is_told_of_the_screen_reader(true);
    face.settle(now);

    let heard = face.heard(true);
    let all = every_node(&heard.window);
    let dialog = all.iter().find(|node| node.role == Role::Dialog).unwrap();

    assert_eq!(dialog.name, "Explained");
    assert!(
        dialog
            .relations
            .iter()
            .any(|rel| rel.kind == RelationKind::LabelledBy)
    );
    assert!(
        dialog
            .relations
            .iter()
            .any(|rel| rel.kind == RelationKind::DescribedBy)
    );
}

#[test]
fn a_link_with_an_address_a_field_with_an_error_and_landmarks_are_all_told() {
    struct Rich;

    impl App for Rich {
        type Message = ();

        fn title(&self) -> String {
            "Rich".to_owned()
        }

        fn view(&self) -> Element<()> {
            Element::framed(Frame {
                aside: Some(Aside {
                    foot: None,
                    is_a_rail: false,
                    view: Element::column(vec![Element::Spot(Spot::of(Icon::Drive, "Home", ()))]),
                    wide: None,
                    resized: Rc::new(|_| ()),
                }),
                head: None,
                body: Element::column(vec![
                    Element::heading("Settings"),
                    Element::Typing(crate::element::Typing {
                        key: "search".to_owned(),
                        text: String::new(),
                        unless_typed: "Search".to_owned(),
                        icon: Some(Icon::Search),
                        takes_the_keys: false,
                        selects: None,
                        is_wide: false,
                        typed: Rc::new(|_| ()),
                        entered: None,
                    }),
                    Element::label("Host"),
                    Element::typing("host", "", |_| ()).ended(FieldEnd::Wrong),
                    Element::prose("Host is required", Tone::Danger),
                    Element::link("Docs", ()).linked_to("https://example.org/docs"),
                ]),
                foot: None,
            })
        }

        fn update(&mut self, (): (), _desk: &mut Desk<()>) {}
    }

    let mut face = face(Rich);

    face.is_told_of_the_screen_reader(true);
    face.settle(Instant::now());

    let heard = face.heard(true);
    let all = every_node(&heard.window);

    assert!(
        all.iter()
            .any(|node| node.landmark == Some(Landmark::Navigation))
    );
    assert!(all.iter().any(|node| node.landmark == Some(Landmark::Main)));
    assert!(
        all.iter()
            .any(|node| node.landmark == Some(Landmark::Search))
    );

    let host = all
        .iter()
        .find(|node| node.role == Role::Entry && node.name == "Host")
        .unwrap();

    assert!(host.states.has(State::InvalidEntry));
    assert!(
        host.relations
            .iter()
            .any(|rel| rel.kind == RelationKind::LabelledBy)
    );
    assert!(
        host.relations
            .iter()
            .any(|rel| rel.kind == RelationKind::ErrorMessage)
    );

    let error = all
        .iter()
        .find(|node| node.name == "Host is required")
        .unwrap();

    assert_eq!(error.speaks, Some(Urgency::Urgent));

    let link = all.iter().find(|node| node.role == Role::Link).unwrap();

    assert_eq!(link.address.as_deref(), Some("https://example.org/docs"));
}

#[test]
fn a_table_of_100_000_rows_tells_its_headers_and_cells_without_building_offscreen_rows() {
    #[derive(Debug)]
    struct CountingCells {
        reads: Arc<std::sync::atomic::AtomicUsize>,
    }

    impl TableCells for CountingCells {
        fn cell_text(&self, row: usize, column: usize) -> Option<String> {
            self.reads.fetch_add(1, Ordering::Relaxed);

            Some(if column == 0 {
                format!("Item {row}")
            } else {
                format!("{row} B")
            })
        }
    }

    struct BigTable {
        count: usize,
        made: Arc<std::sync::atomic::AtomicUsize>,
        reads: Arc<std::sync::atomic::AtomicUsize>,
    }

    impl App for BigTable {
        type Message = ();

        fn title(&self) -> String {
            "Big".to_owned()
        }

        fn view(&self) -> Element<()> {
            let made = Arc::clone(&self.made);
            let reads = Arc::clone(&self.reads);

            Element::close(vec![
                Element::Heads(vec![
                    Head {
                        text: "Name".to_owned(),
                        wide: None,
                        is_at_the_end: false,
                        inset: 0.0,
                        is_falling: None,
                        total: None,
                        total_tone: Tone::Plain,
                        means: (),
                        resized: None,
                        menu: None,
                    },
                    Head {
                        text: "Size".to_owned(),
                        wide: Some(90.0),
                        is_at_the_end: true,
                        inset: 0.0,
                        is_falling: None,
                        total: None,
                        total_tone: Tone::Plain,
                        means: (),
                        resized: None,
                        menu: None,
                    },
                ]),
                Element::scrolled(
                    "rows",
                    Element::Many(Many {
                        count: self.count,
                        wide: None,
                        tall: 30.0,
                        is_a_table: true,
                        made: Rc::new(move |at| {
                            made.fetch_add(1, Ordering::Relaxed);
                            Element::Line(Line {
                                icon: Icon::File,
                                picture: None,
                                side: 16.0,
                                text: format!("Item {at}"),
                                tone: Tone::Plain,
                                after: None,
                                ends_with: None,
                                columns: vec![Column {
                                    text: format!("{at} B"),
                                    tone: Tone::Faint,
                                    wide: 90.0,
                                    is_at_the_end: true,
                                }],
                                is_chosen: at == 0,
                                means: None,
                                menu: None,
                            })
                        }),
                        picks: Some(Picks {
                            chosen: Rc::new(Chosen::only(0)),
                            has_the_keys: true,
                            said: Rc::new(|_| ()),
                            menu: None,
                            gives: None,
                        }),
                        naming: None,
                        named: None,
                    })
                    .with_cells(Arc::new(CountingCells { reads })),
                ),
            ])
        }

        fn update(&mut self, (): (), _desk: &mut Desk<()>) {}
    }

    let made_small = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let reads_small = Arc::new(std::sync::atomic::AtomicUsize::new(0));

    let mut small = face(BigTable {
        count: 100,
        made: Arc::clone(&made_small),
        reads: Arc::clone(&reads_small),
    });

    small.is_told_of_the_screen_reader(true);
    small.settle(Instant::now());

    let _ = small.heard(true);

    let made_large = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let reads_large = Arc::new(std::sync::atomic::AtomicUsize::new(0));

    let mut large = face(BigTable {
        count: FILES,
        made: Arc::clone(&made_large),
        reads: Arc::clone(&reads_large),
    });

    large.is_told_of_the_screen_reader(true);
    large.settle(Instant::now());

    let heard = large.heard(true);

    assert_eq!(reads_large.load(Ordering::Relaxed), 0);
    assert_eq!(
        made_small.load(Ordering::Relaxed),
        made_large.load(Ordering::Relaxed)
    );

    let all = every_node(&heard.window);
    let table = all.iter().find(|node| node.role == Role::Table).unwrap();
    let info = table.table.as_ref().unwrap();

    assert_eq!(info.rows, FILES);
    assert_eq!(info.columns, 2);
    assert_eq!(info.header_names, ["Name", "Size"]);
    assert_eq!(info.headers.len(), 2);

    let sheet = info.sheet.as_ref().unwrap();

    assert_eq!(sheet.cell_name(50_000, 0).as_deref(), Some("Item 50000"));
    assert_eq!(sheet.cell_name(50_000, 1).as_deref(), Some("50000 B"));
    assert_eq!(reads_large.load(Ordering::Relaxed), 2);
}

#[test]
fn danger_keys_and_table_cells_do_not_announce_while_a_wrong_password_does() {
    struct QuietDanger;

    impl App for QuietDanger {
        type Message = ();

        fn title(&self) -> String {
            "Quiet".to_owned()
        }

        fn view(&self) -> Element<()> {
            Element::column(vec![
                Element::button("C", ()),
                Element::Text(crate::element::Text {
                    text: "C".to_owned(),
                    size: vde_widgets::Size::Large,
                    tone: Tone::Danger,
                    is_bold: false,
                }),
                Element::Many(Many {
                    count: 1,
                    wide: None,
                    tall: 30.0,
                    is_a_table: true,
                    made: Rc::new(|_| {
                        Element::Line(Line {
                            icon: Icon::Drive,
                            picture: None,
                            side: 16.0,
                            text: "sda1".to_owned(),
                            tone: Tone::Danger,
                            after: None,
                            ends_with: None,
                            columns: vec![Column {
                                text: "Failing".to_owned(),
                                tone: Tone::Danger,
                                wide: 90.0,
                                is_at_the_end: true,
                            }],
                            is_chosen: false,
                            means: None,
                            menu: None,
                        })
                    }),
                    picks: None,
                    naming: None,
                    named: None,
                }),
            ])
        }

        fn update(&mut self, (): (), _desk: &mut Desk<()>) {}
    }

    let mut quiet = face(QuietDanger);

    quiet.is_told_of_the_screen_reader(true);
    quiet.settle(Instant::now());

    let heard = quiet.heard(true);
    let spoken: Vec<&Node> = every_node(&heard.window)
        .into_iter()
        .filter(|node| node.speaks.is_some())
        .collect();

    assert!(spoken.is_empty(), "non-error danger text spoke: {spoken:?}");

    struct WrongPassword;

    impl App for WrongPassword {
        type Message = ();

        fn title(&self) -> String {
            "Unlock".to_owned()
        }

        fn view(&self) -> Element<()> {
            Element::column(vec![
                Element::Secret(SecretTyping {
                    key: "pw".to_owned(),
                    text: Secret::of("wrong"),
                    unless_typed: "Password".to_owned(),
                    icon: None,
                    takes_the_keys: false,
                    is_wide: false,
                    is_hidden: true,
                    typed: Rc::new(|_| ()),
                    entered: None,
                }),
                Element::toned("Wrong password", Tone::Danger),
            ])
        }

        fn update(&mut self, (): (), _desk: &mut Desk<()>) {}
    }

    let mut wrong = face(WrongPassword);

    wrong.is_told_of_the_screen_reader(true);
    wrong.settle(Instant::now());

    let heard = wrong.heard(true);
    let all = every_node(&heard.window);
    let secret = all
        .iter()
        .find(|node| node.role == Role::SecretEntry)
        .unwrap();
    let error = all
        .iter()
        .find(|node| node.name == "Wrong password")
        .unwrap();

    assert!(secret.states.has(State::InvalidEntry));
    assert!(
        secret
            .relations
            .iter()
            .any(|rel| rel.kind == RelationKind::ErrorMessage && rel.target == error.id)
    );
    assert_eq!(error.speaks, Some(Urgency::Urgent));
}

#[test]
fn danger_prose_after_a_switch_does_not_mark_the_switch_invalid() {
    struct SwitchThenError;

    impl App for SwitchThenError {
        type Message = ();

        fn title(&self) -> String {
            "Switches".to_owned()
        }

        fn view(&self) -> Element<()> {
            Element::column(vec![
                Element::switch("Dark", true, ()),
                Element::prose("Could not reach server", Tone::Danger),
            ])
        }

        fn update(&mut self, (): (), _desk: &mut Desk<()>) {}
    }

    let mut face = face(SwitchThenError);

    face.is_told_of_the_screen_reader(true);
    face.settle(Instant::now());

    let heard = face.heard(true);
    let all = every_node(&heard.window);
    let switch = all.iter().find(|node| node.role == Role::Switch).unwrap();
    let prose = all
        .iter()
        .find(|node| node.name == "Could not reach server")
        .unwrap();

    assert!(!switch.states.has(State::InvalidEntry));
    assert!(
        !switch
            .relations
            .iter()
            .any(|rel| rel.kind == RelationKind::ErrorMessage)
    );
    assert_eq!(prose.speaks, Some(Urgency::Urgent));
}

#[test]
fn table_row_selection_adds_and_removes_one_row_without_clearing_others() {
    struct MultiTable {
        chosen: Chosen,
    }

    impl App for MultiTable {
        type Message = Pick;

        fn title(&self) -> String {
            "Multi".to_owned()
        }

        fn view(&self) -> Element<Pick> {
            let chosen = self.chosen.clone();

            Element::Many(Many {
                count: 5,
                wide: None,
                tall: 30.0,
                is_a_table: true,
                made: Rc::new(move |at| {
                    Element::Line(Line {
                        icon: Icon::File,
                        picture: None,
                        side: 16.0,
                        text: format!("Row {at}"),
                        tone: Tone::Plain,
                        after: None,
                        ends_with: None,
                        columns: Vec::new(),
                        is_chosen: chosen.holds(at),
                        means: None,
                        menu: None,
                    })
                }),
                picks: Some(Picks {
                    chosen: Rc::new(self.chosen.clone()),
                    has_the_keys: true,
                    said: Rc::new(|pick| pick),
                    menu: None,
                    gives: None,
                }),
                naming: None,
                named: None,
            })
        }

        fn update(&mut self, message: Pick, _desk: &mut Desk<Pick>) {
            self.chosen.take(&message, 5);
        }
    }

    let mut face = face(MultiTable {
        chosen: Chosen::only(0),
    });
    let now = Instant::now();

    face.is_told_of_the_screen_reader(true);
    face.settle(now);

    let table_does = |face: &Face<MultiTable>| {
        let heard = face.heard(true);
        let table = every_node(&heard.window)
            .into_iter()
            .find(|node| node.role == Role::Table)
            .unwrap();

        heard.does[&table.id]
    };

    let does = table_does(&face);

    face.does(does, Act::AddRowSelection(2), now);
    face.settle(now);

    assert!(face.app.chosen.holds(0) && face.app.chosen.holds(2));

    face.does(does, Act::AddRowSelection(2), now);
    face.settle(now);

    assert!(face.app.chosen.holds(0) && face.app.chosen.holds(2));

    face.does(does, Act::RemoveRowSelection(1), now);
    face.settle(now);

    assert!(face.app.chosen.holds(0) && face.app.chosen.holds(2));

    face.does(does, Act::RemoveRowSelection(0), now);
    face.settle(now);

    assert!(!face.app.chosen.holds(0) && face.app.chosen.holds(2));

    face.does(does, Act::SelectRow(3), now);
    face.settle(now);

    assert!(!face.app.chosen.holds(2) && face.app.chosen.holds(3));
}

#[test]
fn a_table_with_a_leading_head_aligns_column_headers_with_drawn_and_undrawn_cells() {
    #[derive(Debug)]
    struct DiskCells;

    impl TableCells for DiskCells {
        fn cell_text(&self, row: usize, column: usize) -> Option<String> {
            Some(match column {
                0 => format!("part-{row}"),
                1 => format!("{row} GB"),
                _ => return None,
            })
        }
    }

    struct LedTable;

    impl App for LedTable {
        type Message = ();

        fn title(&self) -> String {
            "Disks".to_owned()
        }

        fn view(&self) -> Element<()> {
            Element::close(vec![
                Element::Heads(vec![
                    Head {
                        text: "#".to_owned(),
                        wide: Some(48.0),
                        is_at_the_end: false,
                        inset: 0.0,
                        is_falling: None,
                        total: None,
                        total_tone: Tone::Plain,
                        means: (),
                        resized: None,
                        menu: None,
                    },
                    Head {
                        text: "Name".to_owned(),
                        wide: None,
                        is_at_the_end: false,
                        inset: 0.0,
                        is_falling: None,
                        total: None,
                        total_tone: Tone::Plain,
                        means: (),
                        resized: None,
                        menu: None,
                    },
                    Head {
                        text: "Size".to_owned(),
                        wide: Some(90.0),
                        is_at_the_end: true,
                        inset: 0.0,
                        is_falling: None,
                        total: None,
                        total_tone: Tone::Plain,
                        means: (),
                        resized: None,
                        menu: None,
                    },
                ]),
                Element::scrolled(
                    "parts",
                    Element::Many(Many {
                        count: 100,
                        wide: None,
                        tall: 30.0,
                        is_a_table: true,
                        made: Rc::new(|at| {
                            Element::Line(Line {
                                icon: Icon::Drive,
                                picture: None,
                                side: 16.0,
                                text: format!("part-{at}"),
                                tone: Tone::Plain,
                                after: None,
                                ends_with: None,
                                columns: vec![Column {
                                    text: format!("{at} GB"),
                                    tone: Tone::Faint,
                                    wide: 90.0,
                                    is_at_the_end: true,
                                }],
                                is_chosen: false,
                                means: None,
                                menu: None,
                            })
                        }),
                        picks: None,
                        naming: None,
                        named: None,
                    })
                    .with_cells(Arc::new(DiskCells)),
                ),
            ])
        }

        fn update(&mut self, (): (), _desk: &mut Desk<()>) {}
    }

    let mut face = face(LedTable);

    face.is_told_of_the_screen_reader(true);
    face.settle(Instant::now());

    let heard = face.heard(true);
    let all = every_node(&heard.window);
    let table = all.iter().find(|node| node.role == Role::Table).unwrap();
    let info = table.table.as_ref().unwrap();

    assert_eq!(info.columns, 2);
    assert_eq!(info.header_names, ["Name", "Size"]);
    assert_eq!(info.headers.len(), 2);

    let header0 = all.iter().find(|node| node.id == info.headers[0]).unwrap();
    let header1 = all.iter().find(|node| node.id == info.headers[1]).unwrap();

    assert_eq!(header0.name, "Name");
    assert_eq!(header1.name, "Size");

    let cell00 = all
        .iter()
        .find(|node| node.cell.is_some_and(|c| c.row == 0 && c.column == 0))
        .unwrap();
    let cell01 = all
        .iter()
        .find(|node| node.cell.is_some_and(|c| c.row == 0 && c.column == 1))
        .unwrap();

    assert_eq!(cell00.name, "part-0");
    assert_eq!(cell01.name, "0 GB");

    let sheet = info.sheet.as_ref().unwrap();

    assert_eq!(sheet.cell_name(80, 0).as_deref(), Some("part-80"));
    assert_eq!(sheet.cell_name(80, 1).as_deref(), Some("80 GB"));
}
