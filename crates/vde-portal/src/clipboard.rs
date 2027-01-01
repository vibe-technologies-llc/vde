use std::{
    collections::HashMap,
    fs::File,
    io::{self, Read, Write},
    mem,
    os::fd::{AsFd, OwnedFd},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    fs::{OFlags, fcntl_getfl, fcntl_setfl},
    io::Errno,
    pipe::{PipeFlags, pipe_with},
};
use vde_wayland::{FromTheClipboard, SharedClipboard};
use zbus::{
    Connection, ObjectPath, OwnedObjectPath, Variant, block_on, fdo, interface, message::Header,
};

use crate::{
    asker::is_the_portal,
    files::{self, Options},
    remote::Stopped,
    service::PLACE,
    sharing::Sessions,
};

const INTERFACE: &str = "org.freedesktop.impl.portal.Clipboard";
const MOST_FLOWS: usize = 16;
const MOST_WANTED: usize = 32;

#[derive(Debug, Default)]
pub struct Clipping {
    is_asked_for: bool,
    told_to: Option<String>,
    carried: Option<Carried>,
}

#[derive(Debug, PartialEq, Eq)]
enum Told {
    Holds { kinds: Vec<String>, is_ours: bool },
    Wanted { kind: String, serial: u32 },
}

#[derive(Debug)]
enum Said {
    Holds(Vec<String>),
    Reads { kind: String, into: OwnedFd },
}

#[derive(Debug, Default)]
struct Shared {
    said: Vec<Said>,
    kinds: Vec<String>,
    wanted: HashMap<u32, (Instant, OwnedFd)>,
    last_serial: u32,
    is_let_go_of: bool,
}

#[derive(Debug)]
pub struct Carried {
    shared: Arc<Mutex<Shared>>,
    wakes: OwnedFd,
    until: Arc<OwnedFd>,
    _ends_all: OwnedFd,
}

struct Worker<T> {
    clipboard: SharedClipboard,
    shared: Arc<Mutex<Shared>>,
    woken: OwnedFd,
    tells: T,
    tells_from: Option<Instant>,
    held_back: Vec<Told>,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
enum Refused {
    #[error("the clipboard holds nothing of that kind")]
    NotHeld,
    #[error("nothing waits for that")]
    NotWanted,
    #[error("too much is carried at once")]
    TooMuch,
    #[error("nothing could be made to carry it over")]
    NotCarried,
}

pub struct Clipboard(pub Arc<Sessions>);

impl From<Refused> for fdo::Error {
    fn from(refused: Refused) -> Self {
        Self::Failed(refused.to_string())
    }
}

impl Clipping {
    pub const fn is_asked_for(&self) -> bool {
        self.is_asked_for
    }

    pub fn carries(&mut self, carried: Option<Carried>) {
        self.carried = carried;
    }
}

impl Shared {
    fn over() -> Self {
        Self {
            is_let_go_of: true,
            ..Self::default()
        }
    }

    fn forget_what_waited_too_long(&mut self, now: Instant) {
        self.wanted.retain(|_, (until, _)| *until > now);
    }

    fn wants(&mut self, into: OwnedFd, now: Instant) -> Option<u32> {
        const UNTIL_GIVEN_UP: Duration = Duration::from_secs(10);

        self.forget_what_waited_too_long(now);

        if self.wanted.len() >= MOST_WANTED {
            return None;
        }

        self.last_serial = self.last_serial.wrapping_add(1);
        self.wanted
            .insert(self.last_serial, (now + UNTIL_GIVEN_UP, into));
        Some(self.last_serial)
    }
}

impl Carried {
    fn begins(
        clipboard: SharedClipboard,
        tells_after: Duration,
        tells: impl Fn(Told) + Send + 'static,
    ) -> Result<Self, Stopped> {
        let pipe = |flags| pipe_with(flags).map_err(|source| Stopped::NotBegun(source.into()));
        let (woken, wakes) = pipe(PipeFlags::CLOEXEC | PipeFlags::NONBLOCK)?;
        let (until, ends_all) = pipe(PipeFlags::CLOEXEC)?;
        let shared = Arc::<Mutex<Shared>>::default();

        let left_behind = Arc::clone(&shared);

        let worker = Worker {
            clipboard,
            shared: Arc::clone(&shared),
            woken,
            tells,
            tells_from: Some(Instant::now() + tells_after),
            held_back: Vec::new(),
        };

        thread::Builder::new()
            .name("clipboard".to_owned())
            .spawn(move || {
                if let Err(error) = worker.carries() {
                    eprintln!("vde-portal: the clipboard is shared no more: {error}");
                }

                let held = mem::replace(&mut *left_behind.lock(), Shared::over());

                drop(held);
            })
            .map_err(Stopped::NotBegun)?;

        Ok(Self {
            shared,
            wakes,
            until: Arc::new(until),
            _ends_all: ends_all,
        })
    }

    fn says(&self, said: Said) {
        let mut shared = self.shared.lock();

        if shared.is_let_go_of {
            return;
        }

        shared.said.push(said);
        drop(shared);

        let _ = rustix::io::write(&self.wakes, &[0]);
    }

    fn flows(&self, from: OwnedFd, into: OwnedFd) -> Result<(), Refused> {
        let until = Arc::clone(&self.until);

        if Arc::strong_count(&self.until) > MOST_FLOWS + 1 {
            return Err(Refused::TooMuch);
        }

        thread::Builder::new()
            .name("copied".to_owned())
            .spawn(move || flows_until(from, into, &until))
            .map(|_| ())
            .map_err(|_| Refused::NotCarried)
    }

    fn reads(&self, kind: String) -> Result<OwnedFd, Refused> {
        if !self.shared.lock().kinds.contains(&kind) {
            return Err(Refused::NotHeld);
        }

        let (held, into) = a_pipe()?;
        let (theirs, ours) = a_pipe()?;

        self.flows(held, ours)?;
        self.says(Said::Reads { kind, into });
        Ok(theirs)
    }

    fn writes(&self, serial: u32) -> Result<OwnedFd, Refused> {
        let (_, into) = self
            .shared
            .lock()
            .wanted
            .remove(&serial)
            .ok_or(Refused::NotWanted)?;
        let (ours, theirs) = a_pipe()?;

        self.flows(ours, into)?;
        Ok(theirs)
    }

    fn is_done_writing(&self, serial: u32) {
        self.shared.lock().wanted.remove(&serial);
    }
}

impl Drop for Carried {
    fn drop(&mut self) {
        let wanted = {
            let mut shared = self.shared.lock();

            shared.is_let_go_of = true;
            mem::take(&mut shared.wanted)
        };

        drop(wanted);

        let _ = rustix::io::write(&self.wakes, &[0]);
    }
}

impl<T: Fn(Told)> Worker<T> {
    fn carries(mut self) -> Result<(), Stopped> {
        loop {
            for news in self.clipboard.hears()? {
                match news {
                    FromTheClipboard::Holds { kinds, is_ours } => {
                        self.shared.lock().kinds.clone_from(&kinds);
                        self.tell(Told::Holds { kinds, is_ours });
                    }

                    FromTheClipboard::Wants { kind, into } => {
                        let serial = self.shared.lock().wants(into, Instant::now());

                        if let Some(serial) = serial {
                            self.tell(Told::Wanted { kind, serial });
                        }
                    }

                    FromTheClipboard::Over => return Ok(()),
                }
            }

            let said = {
                let mut shared = self.shared.lock();

                if shared.is_let_go_of {
                    return Ok(());
                }

                shared.forget_what_waited_too_long(Instant::now());
                mem::take(&mut shared.said)
            };

            for said in said {
                match said {
                    Said::Holds(kinds) => self.clipboard.holds(&kinds),

                    Said::Reads { kind, into } => {
                        self.clipboard.reads(&kind, into.as_fd());
                        self.clipboard.flush()?;
                    }
                }
            }

            self.clipboard.flush()?;
            self.tell_what_was_held_back();
            self.waits()?;
        }
    }

    fn tell(&mut self, told: Told) {
        if self.tells_from.is_some() {
            self.held_back.push(told);
        } else {
            (self.tells)(told);
        }
    }

    fn tell_what_was_held_back(&mut self) {
        if self.tells_from.is_some_and(|from| from <= Instant::now()) {
            self.tells_from = None;

            for told in mem::take(&mut self.held_back) {
                (self.tells)(told);
            }
        }
    }

    fn waits(&self) -> Result<(), Stopped> {
        let given_up_at = self
            .shared
            .lock()
            .wanted
            .values()
            .map(|(until, _)| *until)
            .min();
        let until = [self.tells_from, given_up_at]
            .into_iter()
            .flatten()
            .min()
            .map(|at| timespec(at.saturating_duration_since(Instant::now())));
        let mut polled = [
            PollFd::new(&self.woken, PollFlags::IN),
            PollFd::from_borrowed_fd(self.clipboard.as_fd(), PollFlags::IN),
        ];

        match poll(&mut polled, until.as_ref()) {
            Ok(_) | Err(Errno::INTR) => {}
            Err(source) => return Err(Stopped::NotWaited(source)),
        }

        if !polled[0].revents().is_empty() {
            let _ = rustix::io::read(&self.woken, &mut [0; 64]);
        }

        Ok(())
    }
}

impl Sessions {
    fn asks_for_the_clipboard(&self, session: &str, told_to: Option<String>) -> bool {
        let mut sessions = self.0.lock();

        let Some(session) = sessions.get_mut(session) else {
            return false;
        };
        let may_still_ask = session
            .remoting
            .as_ref()
            .map(|remoting| !remoting.is_started())
            .or_else(|| {
                session
                    .sending
                    .as_ref()
                    .map(|sending| !sending.is_started())
            })
            .unwrap_or_default();

        if may_still_ask {
            session.clipboard.is_asked_for = true;
            session.clipboard.told_to = told_to;
        }

        may_still_ask
    }

    pub fn wants_the_clipboard(&self, session: &str) -> bool {
        self.0
            .lock()
            .get(session)
            .is_some_and(|session| session.clipboard.is_asked_for)
    }

    pub fn carries_the_clipboard(
        &self,
        session: &str,
        clipboard: SharedClipboard,
        bus: &Connection,
    ) -> Option<Carried> {
        const UNTIL_IT_KNOWS_IT_STARTED: Duration = Duration::from_millis(250);

        let told_to = self
            .0
            .lock()
            .get(session)
            .and_then(|session| session.clipboard.told_to.clone());
        let (bus, session) = (bus.clone(), session.to_owned());

        Carried::begins(clipboard, UNTIL_IT_KNOWS_IT_STARTED, move |told| {
            tells(&bus, told_to.as_deref(), &session, &told);
        })
        .inspect_err(|error| eprintln!("vde-portal: the clipboard is not shared: {error}"))
        .ok()
    }

    fn with_the_clipboard<T>(
        &self,
        session: &str,
        does: impl FnOnce(&Carried) -> T,
    ) -> fdo::Result<T> {
        self.0
            .lock()
            .get(session)
            .and_then(|session| session.clipboard.carried.as_ref())
            .map(does)
            .ok_or_else(not_allowed)
    }
}

#[interface(name = "org.freedesktop.impl.portal.Clipboard")]
impl Clipboard {
    async fn request_clipboard(
        &self,
        session_handle: OwnedObjectPath,
        _options: Options,
        #[zbus(connection)] bus: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) -> fdo::Result<()> {
        only_the_portal(bus, &header).await?;

        let told_to = header.sender().map(ToString::to_string);

        self.0
            .asks_for_the_clipboard(session_handle.as_str(), told_to)
            .then_some(())
            .ok_or_else(not_allowed)
    }

    async fn set_selection(
        &self,
        session_handle: OwnedObjectPath,
        options: Options,
        #[zbus(connection)] bus: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) -> fdo::Result<()> {
        only_the_portal(bus, &header).await?;

        let kinds: Vec<String> = files::said(&options, "mime_types").unwrap_or_default();

        self.0
            .with_the_clipboard(session_handle.as_str(), |carried| {
                carried.says(Said::Holds(kinds));
            })
    }

    async fn selection_write(
        &self,
        session_handle: OwnedObjectPath,
        serial: u32,
        #[zbus(connection)] bus: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) -> fdo::Result<zbus::OwnedFd> {
        only_the_portal(bus, &header).await?;

        let into = self
            .0
            .with_the_clipboard(session_handle.as_str(), |carried| carried.writes(serial))??;

        Ok(into.into())
    }

    async fn selection_write_done(
        &self,
        session_handle: OwnedObjectPath,
        serial: u32,
        _success: bool,
        #[zbus(connection)] bus: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) -> fdo::Result<()> {
        only_the_portal(bus, &header).await?;

        self.0
            .with_the_clipboard(session_handle.as_str(), |carried| {
                carried.is_done_writing(serial);
            })
    }

    async fn selection_read(
        &self,
        session_handle: OwnedObjectPath,
        mime_type: String,
        #[zbus(connection)] bus: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) -> fdo::Result<zbus::OwnedFd> {
        only_the_portal(bus, &header).await?;

        let from = self
            .0
            .with_the_clipboard(session_handle.as_str(), |carried| carried.reads(mime_type))??;

        Ok(from.into())
    }

    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        1
    }
}

fn not_allowed() -> fdo::Error {
    fdo::Error::AccessDenied("this session may not use the clipboard".to_owned())
}

async fn only_the_portal(bus: &Connection, header: &Header<'_>) -> fdo::Result<()> {
    if is_the_portal(bus, header).await {
        Ok(())
    } else {
        Err(not_allowed())
    }
}

fn tells(bus: &Connection, to: Option<&str>, session: &str, told: &Told) {
    let Ok(session) = ObjectPath::try_from(session) else {
        return;
    };

    let done = match told {
        Told::Holds { kinds, is_ours } => {
            let options = HashMap::from([
                ("mime_types", Variant::from(kinds.clone())),
                ("session_is_owner", Variant::from(*is_ours)),
            ]);

            block_on(bus.emit_signal(
                to,
                PLACE,
                INTERFACE,
                "SelectionOwnerChanged",
                &(session, options),
            ))
        }

        Told::Wanted { kind, serial } => block_on(bus.emit_signal(
            to,
            PLACE,
            INTERFACE,
            "SelectionTransfer",
            &(session, kind, serial),
        )),
    };

    if let Err(error) = done {
        eprintln!("vde-portal: what the clipboard holds is not told: {error}");
    }
}

fn a_pipe() -> Result<(OwnedFd, OwnedFd), Refused> {
    pipe_with(PipeFlags::CLOEXEC).map_err(|_| Refused::NotCarried)
}

fn timespec(duration: Duration) -> Timespec {
    Timespec {
        tv_sec: duration.as_secs().cast_signed(),
        tv_nsec: duration.subsec_nanos().into(),
    }
}

fn flows_until(from: OwnedFd, into: OwnedFd, until: &OwnedFd) {
    const PIECE: usize = 1 << 16;

    let (mut from, mut into) = (File::from(from), File::from(into));
    let mut piece = vec![0; PIECE];

    for file in [&from, &into] {
        if let Ok(flags) = fcntl_getfl(file) {
            let _ = fcntl_setfl(file, flags | OFlags::NONBLOCK);
        }
    }

    while is_ready(&from, PollFlags::IN, until) {
        let length = match from.read(&mut piece) {
            Ok(0) => return,
            Ok(length) => length,
            Err(error) if is_worth_another_try(&error) => continue,
            Err(_) => return,
        };
        let mut left = &piece[..length];

        while !left.is_empty() {
            if !is_ready(&into, PollFlags::OUT, until) {
                return;
            }

            match into.write(left) {
                Ok(written) => left = &left[written..],
                Err(error) if is_worth_another_try(&error) => {}
                Err(_) => return,
            }
        }
    }
}

fn is_worth_another_try(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock
    )
}

fn is_ready(file: &File, wanted: PollFlags, until: &OwnedFd) -> bool {
    const LONGEST_SILENCE: Duration = Duration::from_secs(30);

    let mut polled = [PollFd::new(file, wanted), PollFd::new(until, PollFlags::IN)];

    loop {
        match poll(&mut polled, Some(&timespec(LONGEST_SILENCE))) {
            Ok(0) => return false,
            Ok(_) => return polled[1].revents().is_empty(),
            Err(Errno::INTR) => {}
            Err(_) => return false,
        }
    }
}

#[cfg(test)]
mod tests;
