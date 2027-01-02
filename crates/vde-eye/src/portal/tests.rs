use std::{
    collections::HashMap,
    env, fs,
    io::{BufRead, BufReader, Read, Write},
    os::{fd::OwnedFd, unix::net::UnixStream},
    path::PathBuf,
    process::{self, Child, Command, Stdio},
    sync::{Arc, mpsc::channel},
    time::Duration,
};

use parking_lot::Mutex;
use zbus::{
    Connection, OwnedObjectPath, OwnedVariant, Variant, block_on, connection::Builder, fdo,
    interface, message::Header,
};

use super::{DESKTOP, DESKTOP_AT, Gate, Portal, Presence};
use crate::error::Error;

struct Bus {
    daemon: Child,
    address: String,
    folder: PathBuf,
}

#[derive(Default)]
struct Said {
    answer: u32,
    is_present: bool,
    refusals: HashMap<String, Vec<String>>,
    forgotten: Vec<String>,
    remotes: Vec<UnixStream>,
}

#[derive(Clone, Default)]
struct Camera(Arc<Mutex<Said>>);

struct Store(Arc<Mutex<Said>>);

struct Desk {
    bus: Bus,
    said: Arc<Mutex<Said>>,
    _service: Connection,
}

impl Bus {
    fn new(name: &str) -> Self {
        let folder = env::temp_dir().join(format!("vde-eye-{name}-{}", process::id()));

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
}

impl Drop for Bus {
    fn drop(&mut self) {
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
        let _ = fs::remove_dir_all(&self.folder);
    }
}

#[interface(name = "org.freedesktop.portal.Camera")]
impl Camera {
    async fn access_camera(
        &self,
        options: HashMap<String, OwnedVariant>,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] bus: &Connection,
    ) -> fdo::Result<OwnedObjectPath> {
        let token = options
            .get("handle_token")
            .and_then(|token| <&str>::try_from(token).ok())
            .ok_or_else(|| fdo::Error::Failed("no token".to_owned()))?;
        let asker = header
            .sender()
            .ok_or_else(|| fdo::Error::Failed("no sender".to_owned()))?;
        let within = asker.as_str().trim_start_matches(':').replace('.', "_");
        let request =
            OwnedObjectPath::try_from(format!("{DESKTOP_AT}/request/{within}/{token}")).unwrap();
        let answer = self.0.lock().answer;

        bus.emit_signal(
            Some(asker),
            request.as_str(),
            "org.freedesktop.portal.Request",
            "Response",
            &(answer, HashMap::<&str, Variant<'_>>::new()),
        )
        .await?;

        Ok(request)
    }

    fn open_pipe_wire_remote(&self, _options: HashMap<String, OwnedVariant>) -> zbus::OwnedFd {
        let (ours, theirs) = UnixStream::pair().unwrap();

        self.0.lock().remotes.push(ours);
        OwnedFd::from(theirs).into()
    }

    #[zbus(property)]
    fn is_camera_present(&self) -> bool {
        self.0.lock().is_present
    }
}

#[interface(name = "org.freedesktop.impl.portal.PermissionStore")]
impl Store {
    fn lookup(&self, table: &str, id: &str) -> (HashMap<String, Vec<String>>, OwnedVariant) {
        assert_eq!((table, id), ("devices", "camera"));

        let nothing = OwnedVariant::try_from(Variant::from(0_u8)).unwrap();

        (self.0.lock().refusals.clone(), nothing)
    }

    fn delete_permission(&self, _table: &str, _id: &str, program: String) {
        self.0.lock().forgotten.push(program);
    }
}

impl Desk {
    fn new(name: &str) -> Self {
        let bus = Bus::new(name);
        let camera = Camera::default();
        let said = Arc::clone(&camera.0);
        let service = bus.joined();

        block_on(async {
            service.object_server().at(DESKTOP_AT, camera).await?;
            service
                .object_server()
                .at(
                    "/org/freedesktop/impl/portal/PermissionStore",
                    Store(Arc::clone(&said)),
                )
                .await?;
            service.request_name(DESKTOP).await?;
            service
                .request_name("org.freedesktop.impl.portal.PermissionStore")
                .await
        })
        .unwrap();

        Self {
            bus,
            said,
            _service: service,
        }
    }

    fn gate(&self) -> Portal {
        Portal::on("vde-camera", self.bus.joined())
    }
}

#[test]
fn an_allowed_program_is_given_a_pipewire_of_its_own() {
    let desk = Desk::new("allowed");
    let mut gate = desk.gate();

    gate.opened().unwrap();

    let mut remote = gate.remote().unwrap();
    let mut heard = [0; 2];

    desk.said.lock().remotes[0].write_all(b"hi").unwrap();
    remote.read_exact(&mut heard).unwrap();

    assert_eq!(&heard, b"hi");
}

#[test]
fn a_program_that_is_turned_down_hears_so_and_can_ask_again() {
    let desk = Desk::new("refused");
    let mut gate = desk.gate();

    desk.said.lock().answer = 1;

    assert!(matches!(gate.opened(), Err(Error::Refused)));

    desk.said.lock().answer = 0;

    gate.opened().unwrap();
}

#[test]
fn a_request_that_ends_without_an_answer_is_not_taken_for_a_refusal() {
    let desk = Desk::new("unanswered");

    desk.said.lock().answer = 2;

    assert!(matches!(desk.gate().opened(), Err(Error::NoAnswer)));
}

#[test]
fn only_our_own_refusal_is_forgotten() {
    let desk = Desk::new("forgotten");

    desk.said.lock().refusals = HashMap::from([
        ("vde-camera".to_owned(), vec!["no".to_owned()]),
        (String::new(), vec!["yes".to_owned()]),
        ("org.example.Other".to_owned(), vec!["no".to_owned()]),
    ]);

    desk.gate().forget_the_refusal().unwrap();

    assert_eq!(desk.said.lock().forgotten, ["vde-camera"]);
}

#[test]
fn camera_presence_is_read_and_heard_live_without_asking_permission() {
    let desk = Desk::new("presence");
    let (sent, heard) = channel();

    let watching = Presence::watched_on(desk.bus.joined(), move |is_present| {
        let _ = sent.send(is_present);
    });

    assert_eq!(heard.recv_timeout(Duration::from_secs(5)), Ok(false));

    desk.said.lock().is_present = true;
    block_on(async {
        let iface = desk
            ._service
            .object_server()
            .interface::<_, Camera>(DESKTOP_AT)
            .await
            .unwrap();

        iface
            .get()
            .await
            .is_camera_present_changed(iface.signal_emitter())
            .await
            .unwrap();
    });

    assert_eq!(heard.recv_timeout(Duration::from_secs(5)), Ok(true));

    drop(watching);
}
