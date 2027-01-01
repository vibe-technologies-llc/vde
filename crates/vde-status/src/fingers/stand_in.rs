use std::{sync::Arc, time::Duration};

use parking_lot::{Condvar, Mutex};
use rustix::process::getuid;
use zbus::{
    Connection, DBusError, ObjectPath, OwnedObjectPath, block_on, interface, message::Header,
    names::OwnedUniqueName,
};

use crate::{
    fingers::{DEVICE, FPRINT, Fprint, MANAGER_AT},
    private_bus::Bus,
};

const DEVICE_AT: &str = "/net/reactivated/Fprint/Device/0";
const LOGIND: &str = "org.freedesktop.login1";
const LOGIND_AT: &str = "/org/freedesktop/login1";
const LOGIND_MANAGER: &str = "org.freedesktop.login1.Manager";

#[derive(Debug)]
struct State {
    enrolled: Vec<String>,
    claimed_by: Option<OwnedUniqueName>,
    has_a_reader: bool,
    is_busy: bool,
    scan: &'static str,
    calls: Vec<String>,
}

#[derive(Debug, Default)]
struct Shared {
    state: Mutex<State>,
    called: Condvar,
}

#[derive(Debug, DBusError)]
#[zbus(prefix = "net.reactivated.Fprint.Error")]
enum Refused {
    #[zbus(error)]
    ZBus(zbus::Error),
    AlreadyInUse(String),
    ClaimDevice(String),
    NoSuchDevice(String),
    NoEnrolledPrints(String),
}

struct Manager(Arc<Shared>);

struct Device(Arc<Shared>);

pub struct StandIn {
    shared: Arc<Shared>,
    fprintd: Option<Connection>,
    logind: Connection,
    stranger: Connection,
    bus: Bus,
}

impl Default for State {
    fn default() -> Self {
        Self {
            enrolled: vec!["right-index-finger".to_owned()],
            claimed_by: None,
            has_a_reader: true,
            is_busy: false,
            scan: "press",
            calls: Vec::new(),
        }
    }
}

impl Shared {
    fn was_called(&self, what: String) {
        self.state.lock().calls.push(what);
        self.called.notify_all();
    }

    fn claimed(&self, header: &Header<'_>) -> Result<(), Refused> {
        let sender = header.sender().map(|sender| sender.as_str());
        let claimed_by = self.state.lock().claimed_by.clone();

        if claimed_by.as_ref().map(|name| name.as_str()) == sender {
            Ok(())
        } else {
            Err(Refused::ClaimDevice(
                "the reader was not claimed".to_owned(),
            ))
        }
    }
}

#[interface(name = "net.reactivated.Fprint.Manager")]
impl Manager {
    fn get_default_device(&self) -> Result<OwnedObjectPath, Refused> {
        self.0.was_called("GetDefaultDevice".to_owned());

        if self.0.state.lock().has_a_reader {
            Ok(ObjectPath::from_static_str_unchecked(DEVICE_AT).into())
        } else {
            Err(Refused::NoSuchDevice("no devices available".to_owned()))
        }
    }
}

#[interface(name = "net.reactivated.Fprint.Device")]
impl Device {
    fn list_enrolled_fingers(&self, username: &str) -> Result<Vec<String>, Refused> {
        self.0
            .was_called(format!("ListEnrolledFingers({username})"));

        let enrolled = self.0.state.lock().enrolled.clone();

        if enrolled.is_empty() {
            Err(Refused::NoEnrolledPrints("none".to_owned()))
        } else {
            Ok(enrolled)
        }
    }

    fn claim(&self, username: &str, #[zbus(header)] header: Header<'_>) -> Result<(), Refused> {
        let refused = {
            let mut state = self.0.state.lock();

            if state.is_busy || state.claimed_by.is_some() {
                true
            } else {
                state.claimed_by = header.sender().map(|sender| sender.to_owned().into());
                false
            }
        };

        self.0.was_called(format!("Claim({username})"));

        if refused {
            Err(Refused::AlreadyInUse("claimed".to_owned()))
        } else {
            Ok(())
        }
    }

    fn release(&self, #[zbus(header)] header: Header<'_>) -> Result<(), Refused> {
        self.0.claimed(&header)?;
        self.0.state.lock().claimed_by = None;
        self.0.was_called("Release".to_owned());
        Ok(())
    }

    fn verify_start(
        &self,
        finger: &str,
        #[zbus(header)] header: Header<'_>,
    ) -> Result<(), Refused> {
        self.0.claimed(&header)?;
        self.0.was_called(format!("VerifyStart({finger})"));
        Ok(())
    }

    fn verify_stop(&self, #[zbus(header)] header: Header<'_>) -> Result<(), Refused> {
        self.0.claimed(&header)?;
        self.0.was_called("VerifyStop".to_owned());
        Ok(())
    }

    fn enroll_start(
        &self,
        finger: &str,
        #[zbus(header)] header: Header<'_>,
    ) -> Result<(), Refused> {
        self.0.claimed(&header)?;
        self.0.was_called(format!("EnrollStart({finger})"));
        Ok(())
    }

    fn enroll_stop(&self, #[zbus(header)] header: Header<'_>) -> Result<(), Refused> {
        self.0.claimed(&header)?;
        self.0.was_called("EnrollStop".to_owned());
        Ok(())
    }

    fn delete_enrolled_finger(
        &self,
        finger: &str,
        #[zbus(header)] header: Header<'_>,
    ) -> Result<(), Refused> {
        self.0.claimed(&header)?;
        self.0
            .state
            .lock()
            .enrolled
            .retain(|enrolled| enrolled != finger);
        self.0.was_called(format!("DeleteEnrolledFinger({finger})"));
        Ok(())
    }

    #[zbus(property, name = "scan-type")]
    fn scan_type(&self) -> String {
        self.0.state.lock().scan.to_owned()
    }

    #[zbus(property, name = "num-enroll-stages")]
    fn num_enroll_stages(&self) -> i32 {
        3
    }
}

impl StandIn {
    pub fn new(name: &str) -> Self {
        let bus = Bus::new(name);
        let shared = Arc::new(Shared::default());
        let logind = bus.joined();
        let stranger = bus.joined();

        block_on(logind.request_name(LOGIND)).unwrap();

        let mut stand_in = Self {
            shared,
            fprintd: None,
            logind,
            stranger,
            bus,
        };

        stand_in.comes_back();
        stand_in
    }

    pub fn door(&self) -> Fprint {
        Fprint::at(self.bus.address.clone(), getuid().as_raw())
    }

    pub fn door_for_the_one_of(&self, user: u32) -> Fprint {
        Fprint::at(self.bus.address.clone(), user)
    }

    pub fn comes_back(&mut self) {
        let connection = self.bus.joined();
        let server = connection.object_server();

        block_on(server.at(MANAGER_AT, Manager(Arc::clone(&self.shared)))).unwrap();
        block_on(server.at(DEVICE_AT, Device(Arc::clone(&self.shared)))).unwrap();
        block_on(connection.request_name(FPRINT)).unwrap();

        self.fprintd = Some(connection);
    }

    pub fn dies(&mut self) {
        if let Some(connection) = self.fprintd.take() {
            block_on(connection.close()).unwrap();
        }

        self.shared.state.lock().claimed_by = None;
    }

    pub fn knows(&self, fingers: &[&str]) {
        self.shared.state.lock().enrolled = fingers.iter().map(|&name| name.to_owned()).collect();
    }

    pub fn has_a_swipe_reader(&self) {
        self.shared.state.lock().scan = "swipe";
    }

    pub fn has_no_reader(&self) {
        self.shared.state.lock().has_a_reader = false;
    }

    pub fn is_busy(&self, is_busy: bool) {
        self.shared.state.lock().is_busy = is_busy;
    }

    pub fn is_claimed(&self) -> bool {
        self.shared.state.lock().claimed_by.is_some()
    }

    pub fn calls(&self) -> Vec<String> {
        self.shared.state.lock().calls.clone()
    }

    pub fn waits_for(&self, call: &str, times: usize) {
        const PATIENCE: Duration = Duration::from_secs(20);

        let mut state = self.shared.state.lock();

        while state.calls.iter().filter(|made| *made == call).count() < times {
            assert!(
                !self
                    .shared
                    .called
                    .wait_for(&mut state, PATIENCE)
                    .timed_out(),
                "{call} was not asked for {times} times: {:?}",
                state.calls
            );
        }
    }

    pub fn says(&self, signal: &str, result: &str, is_done: bool) {
        let claimed_by = self.shared.state.lock().claimed_by.clone();

        if let (Some(fprintd), Some(claimed_by)) = (&self.fprintd, claimed_by) {
            block_on(fprintd.emit_signal(
                Some(claimed_by),
                DEVICE_AT,
                DEVICE,
                signal,
                &(result, is_done),
            ))
            .unwrap();
        }
    }

    pub fn touches(&self, result: &str) {
        let is_done = matches!(
            result,
            "verify-match" | "verify-no-match" | "verify-disconnected" | "verify-unknown-error"
        );

        self.says("VerifyStatus", result, is_done);
    }

    pub fn unplugs(&self) {
        self.touches("verify-disconnected");
        self.shared.state.lock().has_a_reader = false;
    }

    pub fn stranger_says(&self, result: &str) {
        let Some(claimed_by) = self.shared.state.lock().claimed_by.clone() else {
            panic!("nobody waits for a finger");
        };

        block_on(self.stranger.emit_signal(
            Some(claimed_by),
            DEVICE_AT,
            DEVICE,
            "VerifyStatus",
            &(result, true),
        ))
        .unwrap();
    }

    pub fn falls_asleep(&self, falls_asleep: bool) {
        block_on(self.logind.emit_signal(
            None::<&str>,
            LOGIND_AT,
            LOGIND_MANAGER,
            "PrepareForSleep",
            &(falls_asleep,),
        ))
        .unwrap();
    }
}
