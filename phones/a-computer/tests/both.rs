use std::{
    env, fs,
    io::{BufRead as _, BufReader, Write as _},
    path::{Path, PathBuf},
    process::{self, Child, ChildStdin, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use vde_bridge::{
    Attention, ComputerId, HookError, Kind, Phone, PhoneEvent, PhoneListener, PhoneSettings,
    PhoneStore, Power, StoreError,
};

const PATIENCE: Duration = Duration::from_secs(20);

pub(crate) const POWERS: [Power; 12] = [
    Power::SendFiles,
    Power::OpenLinks,
    Power::SetClipboard,
    Power::ShowNotices,
    Power::ActOnNotices,
    Power::ShowPlaying,
    Power::ControlPlaying,
    Power::ShowBattery,
    Power::Ring,
    Power::Steer,
    Power::PauseForCalls,
    Power::BrowseFiles,
];

pub(crate) struct Folder(PathBuf);

pub(crate) struct Desk {
    child: Child,
    orders: ChildStdin,
    said: Receiver<String>,
}

#[derive(Default)]
pub(crate) struct Kept(Mutex<Option<Vec<u8>>>);

struct Tells(Sender<PhoneEvent>);

pub(crate) struct Pocket {
    pub(crate) phone: Arc<Phone>,
    pub(crate) store: Arc<Kept>,
    events: Receiver<PhoneEvent>,
}

pub(crate) struct Both {
    pub(crate) desk: Desk,
    pub(crate) pocket: Pocket,
    pub(crate) computer: ComputerId,
    pub(crate) folder: Folder,
    port: String,
}

impl Folder {
    fn new() -> Self {
        static NUMBER: AtomicU32 = AtomicU32::new(0);

        let number = NUMBER.fetch_add(1, Ordering::Relaxed);
        let folder = env::temp_dir().join(format!("a-computer-suite-{}-{number}", process::id()));

        fs::create_dir_all(&folder).unwrap();
        Self(folder)
    }

    pub(crate) fn at(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Desk {
    fn begin(folder: &Path, port: &str) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_a-computer"))
            .args(["--port", port, "--place", "127.0.0.1", "--name", "Desk"])
            .arg("--keep")
            .arg(folder.join("kept"))
            .arg("--into")
            .arg(folder.join("arrived"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();

        let orders = child.stdin.take().unwrap();
        let out = BufReader::new(child.stdout.take().unwrap());
        let (says, said) = mpsc::channel();

        thread::spawn(move || {
            out.lines()
                .map_while(Result::ok)
                .try_for_each(|line| says.send(line))
        });

        Self {
            child,
            orders,
            said,
        }
    }

    fn is_ready(&self) -> String {
        let ready = self.says("ready ");

        ready.split(' ').next().unwrap().to_owned()
    }

    pub(crate) fn asks(&mut self, order: &str) {
        writeln!(self.orders, "{order}").unwrap();
    }

    pub(crate) fn says(&self, beginning: &str) -> String {
        let until = Instant::now() + PATIENCE;

        loop {
            let left = until.saturating_duration_since(Instant::now());
            let line = self
                .said
                .recv_timeout(left)
                .unwrap_or_else(|_| panic!("the computer never said `{beginning}`"));

            if let Some(rest) = line.strip_prefix(beginning) {
                return rest.trim_start().to_owned();
            }

            assert!(!line.starts_with("failed"), "{line} before `{beginning}`");
        }
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl PhoneStore for Kept {
    fn load(&self) -> Result<Option<Vec<u8>>, StoreError> {
        Ok(self.0.lock().clone())
    }

    fn save(&self, bytes: Vec<u8>) -> Result<(), StoreError> {
        *self.0.lock() = Some(bytes);
        Ok(())
    }
}

impl PhoneListener for Tells {
    fn happened(&self, event: PhoneEvent) -> Result<(), HookError> {
        self.0.send(event).map_err(|_| HookError::Failed)
    }
}

fn settings() -> PhoneSettings {
    PhoneSettings {
        name: "Pocket".to_owned(),
        kind: Kind::Phone,
        system: "A test".to_owned(),
        app_version: "1".to_owned(),
        can: POWERS.to_vec(),
        may_at_first: POWERS.to_vec(),
        searches_by_itself: false,
    }
}

impl Pocket {
    fn begin() -> Self {
        let store = Arc::<Kept>::default();
        let (tells, events) = mpsc::channel();

        let phone =
            Phone::start(settings(), Arc::clone(&store) as _, Arc::new(Tells(tells))).unwrap();

        phone.attend(Attention::Front);

        Self {
            phone,
            store,
            events,
        }
    }

    pub(crate) fn on_an_errand(&self) -> Self {
        let store = Arc::clone(&self.store);
        let (tells, events) = mpsc::channel();

        let phone =
            Phone::on_an_errand(settings(), Arc::clone(&store) as _, Arc::new(Tells(tells)))
                .unwrap();

        Self {
            phone,
            store,
            events,
        }
    }

    pub(crate) fn hears<T>(&self, what: &str, mut is: impl FnMut(PhoneEvent) -> Option<T>) -> T {
        let until = Instant::now() + PATIENCE;

        loop {
            let left = until.saturating_duration_since(Instant::now());
            let event = self
                .events
                .recv_timeout(left)
                .unwrap_or_else(|_| panic!("the phone never heard {what}"));

            if let Some(found) = is(event) {
                return found;
            }
        }
    }
}

impl Both {
    pub(crate) fn paired() -> Self {
        let folder = Folder::new();
        let mut desk = Desk::begin(&folder.0, "0");

        let port = desk.is_ready();
        let pocket = Pocket::begin();

        desk.asks("invite");
        pocket.phone.pair(&desk.says("code ")).unwrap();

        let computer = pocket.hears("that it is paired", |event| match event {
            PhoneEvent::Paired { computer } => Some(computer),
            _ => None,
        });

        pocket.hears("that the computer is near", |event| {
            matches!(event, PhoneEvent::Near { .. }).then_some(())
        });
        desk.says("near ");

        assert_eq!(computer.name, "Desk");

        Self {
            desk,
            port,
            pocket,
            computer: computer.id,
            folder,
        }
    }

    pub(crate) fn the_computer_loses_its_power_and_begins_again(&mut self) {
        self.desk.child.kill().unwrap();
        self.desk.child.wait().unwrap();
        self.desk = Desk::begin(&self.folder.0, &self.port);

        assert_eq!(self.desk.is_ready(), self.port);
    }
}
