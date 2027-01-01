use std::{
    collections::HashMap,
    env, fs,
    future::poll_fn,
    io::{BufRead, BufReader},
    os::unix::{fs::PermissionsExt, net::UnixStream},
    path::PathBuf,
    pin::Pin,
    process::{self, Child, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicI32, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use futures_core::Stream;
use rustix::{
    event::{PollFd, PollFlags, poll},
    time::Timespec,
};
use vde_protocol::server::{
    vde_reader_v1::{self, VdeReaderV1},
    vde_shell_v1::{self, VdeShellV1},
};
use vde_wayland::{KeyRead, Reader};
use wayland_server::{
    Client, DataInit, Dispatch, Display, DisplayHandle, GlobalDispatch, New,
    backend::{ClientData, ClientId, DisconnectReason},
};
use zbus::{
    Connection, MatchRule, Message, MessageStream, OwnedVariant, block_on, connection::Builder,
};

use super::{AT, Finds, LOCATOR, MONITOR, NAME, Reading, SCREEN_READER, Wanted};

const PATIENCE: Duration = Duration::from_secs(20);
const MARKER: &str = "Marker";

pub struct Daemon {
    folder: PathBuf,
    pub address: String,
    child: Child,
}

struct Stage {
    reading: Arc<Reading>,
    daemon: Daemon,
}

struct Asker {
    bus: Connection,
    signals: MessageStream,
}

#[derive(Default)]
struct Pointing {
    process: AtomicI32,
    asked: AtomicUsize,
    withholds: AtomicBool,
    moves: AtomicBool,
    is_over: AtomicBool,
}

struct Compositor {
    pointing: Arc<Pointing>,
    readers: Vec<VdeReaderV1>,
}

struct Guest;

struct Pointer(Arc<Pointing>);

impl Daemon {
    pub fn started(name: &str) -> Self {
        let folder = env::temp_dir().join(format!("vde-reading-{name}-{}", process::id()));

        fs::create_dir_all(&folder).unwrap();

        let rules = folder.join("bus.conf");

        fs::write(
            &rules,
            format!(
                "<busconfig><type>session</type><listen>unix:path={}/bus</listen>\
                 <auth>EXTERNAL</auth><policy context=\"default\"><allow own=\"*\"/>\
                 <allow send_destination=\"*\"/><allow eavesdrop=\"false\"/></policy></busconfig>",
                folder.display()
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

    pub fn joined(&self) -> Connection {
        block_on(Builder::address(self.address.as_str()).build()).unwrap()
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = fs::remove_dir_all(&self.folder);
    }
}

impl ClientData for Guest {
    fn initialized(&self, _: ClientId) {}

    fn disconnected(&self, _: ClientId, _: DisconnectReason) {}
}

impl GlobalDispatch<VdeShellV1, ()> for Compositor {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        raw: New<VdeShellV1>,
        (): &(),
        data: &mut DataInit<'_, Self>,
    ) {
        data.init(raw, ());
    }
}

impl Dispatch<VdeShellV1, ()> for Compositor {
    fn request(
        compositor: &mut Self,
        _: &Client,
        _: &VdeShellV1,
        request: vde_shell_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        if let vde_shell_v1::Request::GetReader { id } = request {
            compositor.readers.push(data.init(id, ()));
        }
    }
}

impl Dispatch<VdeReaderV1, ()> for Compositor {
    fn request(
        compositor: &mut Self,
        _: &Client,
        raw: &VdeReaderV1,
        request: vde_reader_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let vde_reader_v1::Request::LocatesThePointer = request else {
            return;
        };

        compositor.pointing.asked.fetch_add(1, Ordering::Relaxed);

        if compositor.pointing.withholds.load(Ordering::Relaxed) {
            raw.withheld();
        } else {
            raw.pointed(compositor.pointing.process.load(Ordering::Relaxed), 30, 40);
        }
    }
}

impl Pointer {
    fn heard_by(reading: &Arc<Reading>) -> Self {
        let pointing = Arc::new(Pointing::default());
        let (ours, theirs) = UnixStream::pair().unwrap();

        composes(theirs, Arc::clone(&pointing));

        let reader = Reader::over(ours).unwrap();
        let heard = Arc::clone(reading);

        thread::spawn(move || heard.hears(reader));
        once(|| reading.heard.lock().grabbing.is_some());

        Self(pointing)
    }

    fn is_on(&self, process: i32) {
        self.0.process.store(process, Ordering::Relaxed);
    }

    fn withholds(&self) {
        self.0.withholds.store(true, Ordering::Relaxed);
    }

    fn moves(&self) {
        self.0.moves.store(true, Ordering::Relaxed);
    }

    fn was_asked(&self) -> usize {
        self.0.asked.load(Ordering::Relaxed)
    }
}

impl Drop for Pointer {
    fn drop(&mut self) {
        self.0.is_over.store(true, Ordering::Relaxed);
    }
}

impl Stage {
    fn new(name: &str, finds: Finds) -> Self {
        let daemon = Daemon::started(name);
        let reading = Reading::over(&daemon.joined(), finds).unwrap();

        Self { reading, daemon }
    }

    fn asker(&self) -> Asker {
        let bus = self.daemon.joined();
        let rule = MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .path(AT)
            .build()
            .unwrap();

        let signals = block_on(MessageStream::for_match_rule(rule, &bus, None)).unwrap();

        Asker { bus, signals }
    }

    fn wanted(&self) -> Wanted {
        self.reading.heard.lock().wanted.clone()
    }

    fn marks(&self) {
        block_on(
            self.reading
                .bus
                .emit_signal(None::<&str>, AT, MONITOR, MARKER, &()),
        )
        .unwrap();
    }
}

impl Asker {
    fn takes_the_name(&self) {
        block_on(self.bus.request_name(SCREEN_READER)).unwrap();
    }

    fn lets_go_of_the_name(&self) {
        block_on(self.bus.release_name(SCREEN_READER)).unwrap();
    }

    fn calls<B>(&self, member: &str, body: &B) -> Result<(), String>
    where
        B: zbus::export::serde::Serialize + zbus::DynamicType,
    {
        block_on(
            self.bus
                .call_method(Some(NAME), AT, Some(MONITOR), member, body),
        )
        .map(drop)
        .map_err(|error| error.to_string())
    }

    fn locates(&self) -> Result<(Option<i32>, f64, f64), String> {
        let answer =
            block_on(
                self.bus
                    .call_method(Some(NAME), AT, Some(LOCATOR), "QueryPointer", &()),
            )
            .map_err(|error| error.to_string())?;
        let (program, x, y): (HashMap<String, OwnedVariant>, f64, f64) =
            answer.body().deserialize().unwrap();
        let process = program
            .get("pid")
            .map(|process| i32::try_from(process).unwrap());

        Ok((process, x, y))
    }

    fn next(&mut self) -> Message {
        block_on(poll_fn(|context| {
            Pin::new(&mut self.signals).poll_next(context)
        }))
        .unwrap()
        .unwrap()
    }

    fn next_is_the_marker(&mut self) -> bool {
        self.next()
            .header()
            .member()
            .is_some_and(|member| member.as_str() == MARKER)
    }
}

fn composes(theirs: UnixStream, pointing: Arc<Pointing>) {
    thread::spawn(move || {
        const A_MOMENT: Timespec = Timespec {
            tv_sec: 0,
            tv_nsec: 1_000_000,
        };

        let mut display = Display::<Compositor>::new().unwrap();

        let mut handle = display.handle();
        let mut compositor = Compositor {
            pointing: Arc::clone(&pointing),
            readers: Vec::new(),
        };

        handle.create_global::<Compositor, VdeShellV1, _>(1, ());
        handle.insert_client(theirs, Arc::new(Guest)).unwrap();

        while !pointing.is_over.load(Ordering::Relaxed) {
            let backend = display.backend();
            let mut polled = [PollFd::from_borrowed_fd(backend.poll_fd(), PollFlags::IN)];

            let _ = poll(&mut polled, Some(&A_MOMENT));

            display.dispatch_clients(&mut compositor).unwrap();

            if pointing.moves.swap(false, Ordering::Relaxed) {
                for reader in &compositor.readers {
                    reader.pointer_moved();
                }
            }

            display.flush_clients().unwrap();
        }
    });
}

fn ourselves() -> Finds {
    Finds {
        is_the_screen_reader: |_, asks| asks == process::id(),
        program: || None,
        can_speak: || true,
    }
}

fn nobody() -> Finds {
    Finds {
        is_the_screen_reader: |_, _| false,
        ..ourselves()
    }
}

fn once(holds: impl Fn() -> bool) {
    let began = Instant::now();

    while !holds() {
        assert!(began.elapsed() < PATIENCE);

        thread::sleep(Duration::from_millis(5));
    }
}

fn a_stand_in() -> Option<PathBuf> {
    Some(env::temp_dir().join(format!("vde-reading-stand-in-{}", process::id())))
}

#[test]
fn only_who_holds_the_screen_readers_name_may_ask_for_the_keys() {
    let stage = Stage::new("name", ourselves());

    stage.reading.settled(true);

    let asker = stage.asker();

    for member in [
        "GrabKeyboard",
        "UngrabKeyboard",
        "WatchKeyboard",
        "UnwatchKeyboard",
    ] {
        let refused = asker.calls(member, &()).unwrap_err();

        assert!(refused.contains("AccessDenied"), "{member}: {refused}");
    }

    let strokes: (Vec<u32>, Vec<(u32, u32)>) = (vec![1], Vec::new());

    assert!(asker.calls("SetKeyGrabs", &strokes).is_err());
    assert_eq!(stage.wanted(), Wanted::default());

    asker.takes_the_name();

    assert_eq!(asker.calls("WatchKeyboard", &()), Ok(()));
    assert!(stage.wanted().watches);
}

#[test]
fn holding_the_name_is_not_enough_for_a_program_that_is_no_screen_reader() {
    let stage = Stage::new("program", nobody());

    stage.reading.settled(true);

    let asker = stage.asker();

    asker.takes_the_name();

    let refused = asker.calls("WatchKeyboard", &()).unwrap_err();

    assert!(refused.contains("AccessDenied"), "{refused}");
    assert_eq!(stage.wanted(), Wanted::default());
}

#[test]
fn only_the_screen_reader_vde_began_is_one_whatever_it_calls_itself() {
    const BEGUN: u32 = 4000;

    let is_the_screen_reader = Finds::HERE.is_the_screen_reader;

    assert!(is_the_screen_reader(Some(BEGUN), BEGUN));
    assert!(!is_the_screen_reader(Some(BEGUN), BEGUN + 1));
    assert!(!is_the_screen_reader(None, BEGUN));
}

#[test]
fn a_program_beside_the_screen_reader_that_was_begun_is_refused() {
    let stage = Stage::new(
        "beside",
        Finds {
            program: || Some(PathBuf::from("/usr/bin/true")),
            ..Finds::HERE
        },
    );

    stage.reading.settled(true);

    let asker = stage.asker();

    asker.takes_the_name();

    assert!(asker.calls("GrabKeyboard", &()).is_err());
}

#[test]
fn no_keys_are_offered_while_the_screen_reader_is_off() {
    let stage = Stage::new("off", ourselves());

    let asker = stage.asker();

    asker.takes_the_name();

    assert!(asker.calls("WatchKeyboard", &()).is_err());

    stage.reading.settled(true);

    assert_eq!(asker.calls("GrabKeyboard", &()), Ok(()));
    assert!(stage.wanted().grabs_all);

    stage.reading.settled(false);

    assert_eq!(stage.wanted(), Wanted::default());
    assert!(asker.calls("WatchKeyboard", &()).is_err());
}

#[test]
fn a_key_is_told_to_the_screen_reader_and_to_nobody_else() {
    let stage = Stage::new("told", ourselves());

    stage.reading.settled(true);

    let mut asker = stage.asker();
    let mut onlooker = stage.asker();

    asker.takes_the_name();

    let strokes = (vec![0xff63_u32], vec![(0x61_u32, 4_u32)]);

    assert_eq!(asker.calls("SetKeyGrabs", &strokes), Ok(()));
    assert_eq!(stage.wanted().modifiers, strokes.0);
    assert_eq!(stage.wanted().strokes, strokes.1);

    stage.reading.tells(KeyRead {
        is_pressed: true,
        modifiers: 4,
        keysym: 0x61,
        unichar: u32::from('a'),
        keycode: 38,
    });
    stage.marks();

    let told = asker.next();

    assert_eq!(told.header().member().unwrap().as_str(), "KeyEvent");
    assert_eq!(
        told.body()
            .deserialize::<(bool, u32, u32, u32, u16)>()
            .unwrap(),
        (false, 4, 0x61, u32::from('a'), 38)
    );
    assert!(asker.next_is_the_marker());
    assert!(onlooker.next_is_the_marker());
}

#[test]
fn what_was_asked_for_is_forgotten_once_the_name_is_let_go_of() {
    let stage = Stage::new("forgotten", ourselves());

    stage.reading.settled(true);

    let asker = stage.asker();

    asker.takes_the_name();

    assert_eq!(asker.calls("GrabKeyboard", &()), Ok(()));

    asker.lets_go_of_the_name();

    once(|| stage.wanted() == Wanted::default());

    let another = stage.asker();

    another.takes_the_name();

    assert_eq!(another.calls("WatchKeyboard", &()), Ok(()));
    assert!(!stage.wanted().grabs_all);

    drop(another);

    once(|| stage.wanted() == Wanted::default());
}

#[test]
fn more_keys_than_are_ever_grabbed_are_refused() {
    let stage = Stage::new("many", ourselves());

    stage.reading.settled(true);

    let asker = stage.asker();

    asker.takes_the_name();

    let too_many = (vec![1_u32; 33], Vec::<(u32, u32)>::new());

    assert!(asker.calls("SetKeyGrabs", &too_many).is_err());
    assert_eq!(stage.wanted(), Wanted::default());
}

#[test]
fn the_screen_reader_is_begun_as_it_is_turned_on_and_ended_as_it_is_turned_off() {
    let script = a_stand_in().unwrap();
    let ran = script.with_added_extension("ran");

    fs::write(
        &script,
        "#!/bin/sh\necho \"$@\" > \"$0.ran\"\nexec sleep 100\n",
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();

    let stage = Stage::new(
        "begun",
        Finds {
            program: a_stand_in,
            ..ourselves()
        },
    );

    stage.reading.settled(true);

    once(|| fs::read_to_string(&ran).is_ok_and(|said| said.trim() == "--replace"));

    let process = stage.reading.heard.lock().program.as_ref().unwrap().id();

    stage.reading.settled(false);

    once(|| fs::metadata(format!("/proc/{process}")).is_err());

    fs::remove_file(script).unwrap();
    fs::remove_file(ran).unwrap();
}

#[test]
fn the_screen_reader_is_told_what_the_pointer_is_on_and_alone_that_it_moved() {
    let stage = Stage::new("pointed", ourselves());

    stage.reading.settled(true);

    let compositor = Pointer::heard_by(&stage.reading);
    let mut asker = stage.asker();
    let mut onlooker = stage.asker();

    asker.takes_the_name();
    compositor.is_on(4000);

    assert_eq!(asker.locates(), Ok((Some(4000), 30.0, 40.0)));

    compositor.is_on(0);

    assert_eq!(asker.locates(), Ok((None, 30.0, 40.0)));

    compositor.moves();

    let told = asker.next();
    let header = told.header();

    assert!(
        header
            .interface()
            .is_some_and(|interface| interface.as_str() == LOCATOR)
    );
    assert!(
        header
            .member()
            .is_some_and(|member| member.as_str() == "PointerPositionChanged")
    );

    stage.marks();

    assert!(onlooker.next_is_the_marker());
}

#[test]
fn where_the_pointer_is_is_told_to_no_program_but_the_screen_reader() {
    let stage = Stage::new("unpointed", nobody());

    stage.reading.settled(true);

    let compositor = Pointer::heard_by(&stage.reading);
    let asker = stage.asker();
    let nameless = asker.locates().unwrap_err();

    asker.takes_the_name();

    let named = asker.locates().unwrap_err();

    assert!(nameless.contains("AccessDenied"), "{nameless}");
    assert!(named.contains("AccessDenied"), "{named}");
    assert_eq!(compositor.was_asked(), 0);
}

#[test]
fn the_pointer_is_not_located_while_the_desktop_withholds_it_or_the_screen_reader_is_off() {
    let stage = Stage::new("withheld", ourselves());

    let compositor = Pointer::heard_by(&stage.reading);
    let asker = stage.asker();

    asker.takes_the_name();

    assert!(asker.locates().is_err());

    stage.reading.settled(true);

    assert_eq!(asker.locates(), Ok((None, 30.0, 40.0)));

    compositor.withholds();

    let refused = asker.locates().unwrap_err();

    assert!(refused.contains("AccessDenied"), "{refused}");

    asker.lets_go_of_the_name();
    once(|| stage.reading.heard.lock().follower.is_none());

    assert!(asker.locates().is_err());

    stage.reading.settled(false);

    assert!(asker.locates().is_err());
    assert_eq!(compositor.was_asked(), 2);
}
