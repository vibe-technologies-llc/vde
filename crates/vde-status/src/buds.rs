use std::{
    collections::HashMap,
    io,
    os::fd::OwnedFd,
    sync::{
        Arc,
        mpsc::{Receiver, Sender, channel},
    },
    thread,
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    io::{Errno, read},
    net::{SendFlags, Shutdown, send, shutdown},
};
use vde_buds::{Buds, Charge, Control, Controls, LONGEST, Mode, Part, Place, SERVICE, Talk};
use zbus::{
    Connection, MatchRule, OwnedObjectPath, Variant, block_on, connection::Builder, interface,
    message::Type, object_server::SignalEmitter,
};

use crate::{patience::Patience, said::Said, signals::Ears};

pub const PROFILE_AT: &str = "/vde/buds";

const BLUEZ: &str = "org.bluez";
const DEVICE: &str = "org.bluez.Device1";
const PROFILES: &str = "org.bluez.ProfileManager1";
const NAME: &str = "vde.Buds1";
const AT: &str = "/vde/Buds1";
const NOWHERE: u8 = u8::MAX;
const NO_MODE: u8 = 0;

type Changed = Arc<dyn Fn() -> bool + Send + Sync>;
type Worn = HashMap<OwnedObjectPath, Buds>;
type Written = (
    OwnedObjectPath,
    Vec<(u8, u8, bool, u8)>,
    u8,
    Vec<u8>,
    Vec<(u8, u8)>,
    bool,
);

#[derive(Debug, thiserror::Error)]
pub enum NotChosen {
    #[error("the headphones are not connected")]
    NotHere,
    #[error(transparent)]
    Refused(#[from] vde_buds::Error),
    #[error("the headphones could not be told")]
    NotSent {
        #[source]
        source: io::Error,
    },
    #[error("the headphones could not be told by what holds their line")]
    Bus(#[from] zbus::Error),
}

#[derive(Clone)]
pub enum Wearables {
    Held(Lines),
    Asked(Asker),
}

#[derive(Clone)]
pub struct Lines(Arc<Held>);

#[derive(Clone)]
pub struct Asker {
    bus: Arc<Mutex<Option<Connection>>>,
    worn: Arc<Mutex<Worn>>,
}

pub struct Profile(pub Lines);

struct Held {
    stands: Mutex<HashMap<OwnedObjectPath, Stand>>,
    is_registered: Mutex<bool>,
    changed: Changed,
}

#[derive(Default)]
struct Stand {
    tries: u32,
    is_trying: bool,
    line: Option<Line>,
}

#[derive(Clone)]
struct Line {
    socket: Arc<OwnedFd>,
    talk: Arc<Mutex<Talk>>,
    since: Instant,
}

struct Served(Lines);

#[interface(name = "org.bluez.Profile1")]
impl Profile {
    fn release(&self) {
        *self.0.0.is_registered.lock() = false;
    }

    fn new_connection(&self, device: OwnedObjectPath, line: zbus::OwnedFd, _about: Said) {
        self.0.opens(device, line.into());
    }

    fn request_disconnection(&self, device: OwnedObjectPath) {
        if let Some(line) = self.0.line_of(&device) {
            line.hangs_up();
        }
    }
}

#[interface(name = "vde.Buds1")]
impl Served {
    fn all(&self) -> Vec<Written> {
        self.0.all().into_iter().map(written).collect()
    }

    fn choose(&self, device: OwnedObjectPath, mode: u8) -> zbus::fdo::Result<()> {
        let mode = Mode::of(mode)
            .ok_or_else(|| zbus::fdo::Error::InvalidArgs(format!("{mode} is no mode")))?;

        self.0
            .choose(&device, Control::Mode(mode))
            .map_err(|error| zbus::fdo::Error::Failed(error.to_string()))
    }

    fn set(&self, device: OwnedObjectPath, identifier: u8, value: u8) -> zbus::fdo::Result<()> {
        let control = Control::read(identifier, value).ok_or_else(|| {
            zbus::fdo::Error::InvalidArgs(format!("{identifier} cannot be set to {value}"))
        })?;

        self.0
            .choose(&device, control)
            .map_err(|error| zbus::fdo::Error::Failed(error.to_string()))
    }

    #[zbus(signal)]
    async fn changed(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
}

impl Wearables {
    pub fn held(
        address: Option<String>,
        changed: impl Fn() -> bool + Send + Sync + 'static,
    ) -> Self {
        let (says, heard) = channel();

        let lines = Lines::new(move || {
            let _ = says.send(());

            changed()
        });
        let served = Served(lines.clone());

        thread::spawn(move || serve(address.as_deref(), served, &heard));
        Self::Held(lines)
    }

    pub fn asked(
        address: Option<String>,
        changed: impl Fn() -> bool + Send + Sync + 'static,
    ) -> Self {
        let asker = Asker {
            bus: Arc::default(),
            worn: Arc::default(),
        };
        let listening = asker.clone();

        thread::spawn(move || listening.keeps_up(address.as_deref(), &changed));
        Self::Asked(asker)
    }

    pub fn all(&self) -> Worn {
        match self {
            Self::Held(lines) => lines.all(),
            Self::Asked(asker) => asker.worn.lock().clone(),
        }
    }

    pub fn choose(&self, device: &OwnedObjectPath, control: Control) -> Result<(), NotChosen> {
        match self {
            Self::Held(lines) => lines.choose(device, control),
            Self::Asked(asker) => asker.choose(device, control),
        }
    }

    pub fn begin_anew(&self) {
        if let Self::Held(lines) = self {
            *lines.0.is_registered.lock() = false;
        }
    }

    pub fn reach(&self, bus: &Connection, joined: &[&OwnedObjectPath]) {
        if let Self::Held(lines) = self {
            lines.reach(bus, joined);
        }
    }
}

impl Lines {
    pub fn new(changed: impl Fn() -> bool + Send + Sync + 'static) -> Self {
        Self(Arc::new(Held {
            stands: Mutex::default(),
            is_registered: Mutex::new(false),
            changed: Arc::new(changed),
        }))
    }

    fn all(&self) -> Worn {
        self.0
            .stands
            .lock()
            .iter()
            .filter_map(|(device, stand)| {
                let buds = stand.line.as_ref()?.talk.lock().buds();

                (buds != Buds::default()).then(|| (device.clone(), buds))
            })
            .collect()
    }

    fn line_of(&self, device: &OwnedObjectPath) -> Option<Line> {
        self.0.stands.lock().get(device)?.line.clone()
    }

    fn reach(&self, bus: &Connection, joined: &[&OwnedObjectPath]) {
        const MOST_TRIES: u32 = 5;

        let mut stands = self.0.stands.lock();

        stands.retain(|device, stand| {
            let is_here = joined.contains(&device);

            if let Some(line) = stand.line.as_ref().filter(|_| !is_here) {
                line.hangs_up();
            }

            is_here
        });

        for device in joined {
            let stand = stands.entry((*device).clone()).or_default();

            if stand.is_trying || stand.line.is_some() || stand.tries == MOST_TRIES {
                continue;
            }

            let waits = Duration::from_secs(if stand.tries == 0 {
                0
            } else {
                1 << stand.tries
            });
            let (lines, bus, device) = (self.clone(), bus.clone(), (*device).clone());

            stand.tries += 1;
            stand.is_trying = true;

            thread::spawn(move || {
                thread::sleep(waits);

                let _ = block_on(lines.connect(&bus, &device));

                if let Some(stand) = lines.0.stands.lock().get_mut(&device) {
                    stand.is_trying = false;
                }

                (lines.0.changed)();
            });
        }
    }

    async fn connect(&self, bus: &Connection, device: &OwnedObjectPath) -> zbus::Result<()> {
        let is_registered = *self.0.is_registered.lock();

        if !is_registered {
            let about = HashMap::from([
                ("Role", Variant::from("client")),
                ("AutoConnect", Variant::from(false)),
            ]);

            bus.call_method(
                Some(BLUEZ),
                "/org/bluez",
                Some(PROFILES),
                "RegisterProfile",
                &(OwnedObjectPath::try_from(PROFILE_AT)?, SERVICE, about),
            )
            .await?;
            *self.0.is_registered.lock() = true;
        }

        bus.call_method(
            Some(BLUEZ),
            device,
            Some(DEVICE),
            "ConnectProfile",
            &(SERVICE,),
        )
        .await
        .map(drop)
    }

    fn opens(&self, device: OwnedObjectPath, socket: OwnedFd) {
        let line = Line {
            socket: Arc::new(socket),
            talk: Arc::default(),
            since: Instant::now(),
        };
        let before = self
            .0
            .stands
            .lock()
            .entry(device.clone())
            .or_default()
            .line
            .replace(line.clone());

        if let Some(before) = before {
            before.hangs_up();
        }

        let lines = self.clone();

        thread::spawn(move || {
            let _ = line.talks(&lines.0.changed);

            line.hangs_up();
            lines.forgets(&device, &line);
            (lines.0.changed)();
        });
    }

    fn forgets(&self, device: &OwnedObjectPath, line: &Line) {
        const HELD_WELL: Duration = Duration::from_secs(60);

        let mut stands = self.0.stands.lock();

        let Some(stand) = stands.get_mut(device) else {
            return;
        };

        if stand
            .line
            .as_ref()
            .is_some_and(|open| Arc::ptr_eq(&open.socket, &line.socket))
        {
            stand.line = None;

            if line.since.elapsed() > HELD_WELL {
                stand.tries = 0;
            }
        }
    }

    fn choose(&self, device: &OwnedObjectPath, control: Control) -> Result<(), NotChosen> {
        const UNTIL_IT_ANSWERS: Duration = Duration::from_secs(3);

        let line = self.line_of(device).ok_or(NotChosen::NotHere)?;
        let wish = line.talk.lock().wish(control)?;

        if let Err(source) = line.says(&wish.packet) {
            line.talk.lock().give_up(wish.number);

            return Err(NotChosen::NotSent { source });
        }

        (self.0.changed)();

        let changed = Arc::clone(&self.0.changed);

        thread::spawn(move || {
            thread::sleep(UNTIL_IT_ANSWERS);

            if line.changes(|talk| talk.give_up(wish.number)) {
                changed();
            }
        });

        Ok(())
    }
}

impl Line {
    fn talks(&self, changed: &Changed) -> io::Result<()> {
        const UNTIL_IT_ANSWERS: Timespec = Timespec {
            tv_sec: 1,
            tv_nsec: 0,
        };

        let mut packet = [0; LONGEST + 1];

        self.says(Talk::GREETING)?;

        loop {
            let waits = (!self.talk.lock().is_answered()).then_some(UNTIL_IT_ANSWERS);
            let mut ready = [PollFd::new(&*self.socket, PollFlags::IN)];

            match poll(&mut ready, waits.as_ref()) {
                Ok(0) => {
                    let next = self.talk.lock().hear_nothing();

                    self.says_all(next)?;
                    continue;
                }

                Ok(_) => {}
                Err(Errno::INTR) => continue,
                Err(errno) => return Err(errno.into()),
            }

            let length = match read(&*self.socket, &mut packet) {
                Ok(0) => return Ok(()),
                Ok(length) => length,
                Err(Errno::INTR | Errno::AGAIN) => continue,
                Err(errno) => return Err(errno.into()),
            };

            let mut next: &[&[u8]] = &[];

            let has_changed = self.changes(|talk| {
                next = talk.hear(&packet[..length]).unwrap_or_default();
            });

            self.says_all(next)?;

            if has_changed && !changed() {
                return Ok(());
            }
        }
    }

    fn changes(&self, done: impl FnOnce(&mut Talk)) -> bool {
        let mut talk = self.talk.lock();

        let before = talk.buds();

        done(&mut talk);
        talk.buds() != before
    }

    fn says_all(&self, packets: &[&[u8]]) -> io::Result<()> {
        packets.iter().try_for_each(|packet| self.says(packet))
    }

    fn says(&self, packet: &[u8]) -> io::Result<()> {
        send(&*self.socket, packet, SendFlags::NOSIGNAL)?;
        Ok(())
    }

    fn hangs_up(&self) {
        let _ = shutdown(&*self.socket, Shutdown::Both);
    }
}

impl Asker {
    fn choose(&self, device: &OwnedObjectPath, control: Control) -> Result<(), NotChosen> {
        let bus = self.bus.lock().clone().ok_or(NotChosen::NotHere)?;

        match control {
            Control::Mode(mode) => block_on(bus.call_method(
                Some(NAME),
                AT,
                Some(NAME),
                "Choose",
                &(device, mode.byte()),
            ))?,
            control => block_on(bus.call_method(
                Some(NAME),
                AT,
                Some(NAME),
                "Set",
                &(device, control.identifier(), control.value()),
            ))?,
        };
        Ok(())
    }

    fn keeps_up(&self, address: Option<&str>, changed: &dyn Fn() -> bool) {
        let mut patience = Patience::default();

        loop {
            if let Ok(bus) = block_on(on_the_session(address).build()) {
                let (says, heard) = channel();
                let listening = bus.clone();

                thread::spawn(move || {
                    let _ = block_on(listen(&listening, &says));
                });
                *self.bus.lock() = Some(bus.clone());

                while heard.recv().is_ok() {
                    let _more_at_once = heard.try_iter().count();
                    let all = block_on(all_on(&bus)).unwrap_or_default();

                    *self.worn.lock() = all;
                    patience = Patience::default();

                    if !changed() {
                        return;
                    }
                }
            }

            *self.bus.lock() = None;
            self.worn.lock().clear();

            if !changed() {
                return;
            }

            thread::sleep(patience.waits());
        }
    }
}

async fn listen(bus: &Connection, says: &Sender<()>) -> zbus::Result<()> {
    let said = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender(NAME)
        .interface(NAME)
        .member("Changed")
        .build()?;
    let owned = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender("org.freedesktop.DBus")
        .member("NameOwnerChanged")
        .arg(0, NAME)
        .build()?;

    let ears = Ears::open(bus, [said, owned]).await?;

    if says.send(()).is_ok() {
        ears.hear(|_| says.send(()).is_ok()).await;
    }

    Ok(())
}

fn serve(address: Option<&str>, served: Served, changed: &Receiver<()>) {
    let mut patience = Patience::default();
    let lines = served.0;

    let bus = loop {
        let built = block_on(async {
            on_the_session(address)
                .serve_at(AT, Served(lines.clone()))
                .name(NAME)
                .build()
                .await
        });

        match built {
            Ok(bus) => break bus,
            Err(_) => thread::sleep(patience.waits()),
        }
    };

    while changed.recv().is_ok() {
        let _more_at_once = changed.try_iter().count();

        let _ = block_on(async {
            let served = bus.object_server().interface::<_, Served>(AT).await?;

            Served::changed(served.signal_emitter()).await
        });
    }
}

fn on_the_session(address: Option<&str>) -> Builder<'_> {
    const LONGEST_ANSWER: Duration = Duration::from_secs(2);

    let builder = match address {
        Some(address) => Builder::address(address),
        None => Builder::session(),
    };

    builder.method_timeout(LONGEST_ANSWER)
}

async fn all_on(bus: &Connection) -> zbus::Result<Worn> {
    let all: Vec<Written> = bus
        .call_method(Some(NAME), AT, Some(NAME), "All", &())
        .await?
        .body()
        .deserialize()?;

    Ok(all.into_iter().map(unwritten).collect())
}

fn written((device, buds): (OwnedObjectPath, Buds)) -> Written {
    let charges = buds
        .charges
        .iter()
        .map(|charge| {
            (
                charge.part.byte(),
                charge.share,
                charge.is_charging,
                charge.place.map_or(NOWHERE, Place::byte),
            )
        })
        .collect();

    (
        device,
        charges,
        buds.mode.map_or(NO_MODE, Mode::byte),
        buds.modes.into_iter().map(Mode::byte).collect(),
        buds.controls
            .all()
            .iter()
            .map(|control| (control.identifier(), control.value()))
            .collect(),
        buds.is_speaking,
    )
}

fn unwritten((device, charges, mode, modes, set, is_speaking): Written) -> (OwnedObjectPath, Buds) {
    const FULL: u8 = 100;

    let charges = Part::ALL
        .into_iter()
        .filter_map(|part| {
            let (_, share, is_charging, place) =
                *charges.iter().find(|(of, ..)| *of == part.byte())?;

            (share <= FULL).then_some(Charge {
                part,
                share,
                is_charging,
                place: Place::of(place),
            })
        })
        .collect();
    let modes = Mode::ALL
        .into_iter()
        .filter(|mode| modes.contains(&mode.byte()))
        .collect();

    let mut controls = Controls::default();

    for (identifier, value) in set {
        if let Some(control) = Control::read(identifier, value) {
            controls.take(control);
        }
    }

    let buds = Buds {
        charges,
        mode: Mode::of(mode),
        modes,
        controls,
        is_speaking,
    };

    (device, buds)
}

#[cfg(test)]
pub mod stand_in {
    use std::{os::fd::OwnedFd, sync::Arc, thread};

    use parking_lot::Mutex;
    use rustix::{
        io::{read, write},
        net::{AddressFamily, SocketFlags, SocketType, socketpair},
    };
    use vde_buds::{LONGEST, stand_in::MadeUp};

    #[derive(Clone)]
    pub struct Worn {
        pub device: Arc<Mutex<MadeUp>>,
        end: Arc<OwnedFd>,
    }

    impl Worn {
        pub fn joined(device: MadeUp) -> (Self, OwnedFd) {
            let (host, end) = socketpair(
                AddressFamily::UNIX,
                SocketType::SEQPACKET,
                SocketFlags::CLOEXEC,
                None,
            )
            .unwrap();
            let worn = Self {
                device: Arc::new(Mutex::new(device)),
                end: Arc::new(end),
            };
            let answering = worn.clone();

            thread::spawn(move || {
                let mut packet = [0; LONGEST];

                while let Ok(length @ 1..) = read(&*answering.end, &mut packet) {
                    let answers = answering.device.lock().hears(&packet[..length]);

                    for answer in answers {
                        answering.sends(&answer);
                    }
                }
            });

            (worn, host)
        }

        pub fn sends(&self, packet: &[u8]) {
            let _ = write(&*self.end, packet);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        sync::mpsc::{Receiver, channel},
        time::{Duration, Instant},
    };

    use vde_buds::{Buds, Control, LONGEST, Mode, Part, Place, stand_in::MadeUp};
    use zbus::OwnedObjectPath;

    use super::{Lines, Wearables, stand_in::Worn, unwritten, written};
    use crate::private_bus::Bus;

    const PATIENCE: Duration = Duration::from_secs(10);

    fn headphones() -> OwnedObjectPath {
        OwnedObjectPath::try_from("/org/bluez/hci0/dev_AC_12_2F_6B_00_01").unwrap()
    }

    fn lines() -> (Lines, Receiver<()>) {
        let (says, heard) = channel();

        (Lines::new(move || says.send(()).is_ok()), heard)
    }

    fn until(
        heard: &Receiver<()>,
        buds: impl Fn() -> Option<Buds>,
        is_so: impl Fn(Option<&Buds>) -> bool,
    ) -> Option<Buds> {
        let ends = Instant::now() + PATIENCE;

        loop {
            let now = buds();

            if is_so(now.as_ref()) {
                return now;
            }

            let left = ends.saturating_duration_since(Instant::now());

            assert!(heard.recv_timeout(left).is_ok(), "it stayed {now:?}");
        }
    }

    fn of_the_headphones(lines: &Lines) -> Option<Buds> {
        lines.all().remove(&headphones())
    }

    fn is_whole(buds: Option<&Buds>) -> bool {
        buds.is_some_and(|buds| buds.charges.len() == 3 && buds.modes.len() == 4)
    }

    #[test]
    fn a_line_tells_what_the_headphones_say_and_is_forgotten_once_it_is_cut() {
        let (lines, heard) = lines();
        let (worn, socket) = Worn::joined(MadeUp::in_both_ears());

        lines.opens(headphones(), socket);

        let met = until(&heard, || of_the_headphones(&lines), is_whole).unwrap();

        assert_eq!(met.mode, Some(Mode::NoiseCancellation));

        worn.sends(&[4, 0, 4, 0, 4, 0, 200, 1]);
        worn.sends(&[7; LONGEST + 300]);
        worn.device.lock().charges[0].place = Some(Place::OutOfEar);

        let ears = worn.device.lock().tells_the_ears();

        worn.sends(&ears);

        let taken_out = until(
            &heard,
            || of_the_headphones(&lines),
            |buds| buds.is_some_and(|buds| buds.charges[1].place == Some(Place::OutOfEar)),
        )
        .unwrap();

        assert_eq!(taken_out.charges[1].part, Part::Right);
        assert_eq!(taken_out.charges[0].place, Some(Place::InEar));

        lines.line_of(&headphones()).unwrap().hangs_up();
        until(&heard, || of_the_headphones(&lines), |buds| buds.is_none());
    }

    #[test]
    fn a_mode_nobody_answers_for_goes_back_by_itself() {
        let (lines, heard) = lines();
        let (worn, socket) = Worn::joined(MadeUp::in_both_ears());

        lines.opens(headphones(), socket);
        until(&heard, || of_the_headphones(&lines), is_whole);

        let silent = MadeUp {
            mode: None,
            ..MadeUp::in_both_ears()
        };

        *worn.device.lock() = silent;
        lines
            .choose(&headphones(), Control::Mode(Mode::Transparency))
            .unwrap();

        assert_eq!(
            of_the_headphones(&lines).and_then(|buds| buds.mode),
            Some(Mode::Transparency)
        );

        until(
            &heard,
            || of_the_headphones(&lines),
            |buds| buds.is_some_and(|buds| buds.mode == Some(Mode::NoiseCancellation)),
        );
    }

    #[test]
    fn a_setting_nobody_answers_for_goes_back_by_itself() {
        let (lines, heard) = lines();
        let (worn, socket) = Worn::joined(MadeUp::in_both_ears());

        lines.opens(headphones(), socket);
        until(&heard, || of_the_headphones(&lines), is_whole);
        worn.device.lock().ignores_settings = true;
        lines
            .choose(&headphones(), Control::ConversationAwareness(true))
            .unwrap();

        let aware =
            || of_the_headphones(&lines).and_then(|buds| buds.controls.conversation_awareness);

        assert_eq!(aware(), Some(true));

        until(
            &heard,
            || of_the_headphones(&lines),
            |buds| buds.is_some_and(|buds| buds.controls.conversation_awareness == Some(false)),
        );
    }

    #[test]
    fn what_is_written_for_another_program_is_read_back_the_same() {
        let (lines, heard) = lines();
        let (_worn, socket) = Worn::joined(MadeUp::in_both_ears());

        lines.opens(headphones(), socket);

        let buds = until(&heard, || of_the_headphones(&lines), is_whole).unwrap();
        let told = (headphones(), buds);

        assert_eq!(unwritten(written(told.clone())), told);

        let nonsense = (
            headphones(),
            vec![(4, 250, false, 9), (4, 1, true, 0), (77, 5, true, 0)],
            99,
            vec![0, 99],
            vec![(0x2e, 200), (0x28, 7), (0x77, 1)],
            false,
        );

        assert_eq!(unwritten(nonsense).1, Buds::default());
    }

    #[test]
    #[ignore = "needs dbus-daemon"]
    fn another_program_sees_the_headphones_and_chooses_their_mode() {
        let bus = Bus::new("buds-seen");
        let held = Wearables::held(Some(bus.address.clone()), || true);
        let (says, heard) = channel();

        let asked = Wearables::asked(Some(bus.address.clone()), move || says.send(()).is_ok());
        let (worn, socket) = Worn::joined(MadeUp::in_both_ears());
        let of_the_other = || asked.all().remove(&headphones());

        let Wearables::Held(lines) = &held else {
            panic!("nobody holds the line");
        };

        lines.opens(headphones(), socket);
        until(&heard, of_the_other, is_whole);
        asked
            .choose(&headphones(), Control::Mode(Mode::Adaptive))
            .unwrap();

        until(&heard, of_the_other, |buds| {
            buds.is_some_and(|buds| buds.mode == Some(Mode::Adaptive))
        });

        assert_eq!(worn.device.lock().mode, Some(Mode::Adaptive));

        asked
            .choose(&headphones(), Control::AdaptiveStrength(80))
            .unwrap();
        until(&heard, of_the_other, |buds| {
            buds.is_some_and(|buds| buds.controls.adaptive_strength == Some(80))
        });

        assert_eq!(worn.device.lock().controls.adaptive_strength, Some(80));

        lines.line_of(&headphones()).unwrap().hangs_up();
        until(&heard, of_the_other, |buds| buds.is_none());
    }
}
