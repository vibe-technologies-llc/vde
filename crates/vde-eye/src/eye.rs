use std::{
    collections::BTreeMap,
    io,
    mem::MaybeUninit,
    os::fd::{AsFd, BorrowedFd, OwnedFd},
    path::PathBuf,
    sync::{
        Arc,
        mpsc::{Receiver, Sender, SyncSender, channel},
    },
    thread,
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use rustix::{
    event::{EventfdFlags, PollFd, PollFlags, Timespec, eventfd, poll},
    fs::inotify,
    io::Errno,
};
use vde_core::{Maps, Picture, Pixels, Written};
use vde_stream::{
    Came, ENUM_FORMAT, Event, Knob, Mode, PROP_INFO, PROPS, Server, Sink, State, knob_of, modes_of,
    turned, values_of,
};

use crate::{
    develop::developed,
    error::{Error, Result},
    holders::holder_of,
    portal::Gate,
};

#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    pub picture: Picture,
    pub is_mirrored: bool,
    pub taken_at: Instant,
}

pub type Newest = Arc<Mutex<Option<Frame>>>;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lensed {
    pub name: String,
    pub label: String,
    pub modes: Vec<Mode>,
    pub knobs: Vec<(Knob, i32)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sight {
    Asking,
    Refused,
    Unreachable,
    Cameras(Vec<Lensed>),
    Starting,
    Frame,
    Busy(Option<PathBuf>),
    Silent,
}

#[derive(Debug)]
pub enum Order {
    Look(bool),
    Use(Option<(String, Mode)>),
    Turn(u32, i32),
    Mirrored(bool),
    AskAgain,
    Again,
    Films(Option<SyncSender<Frame>>),
    Leave,
}

pub struct Eye {
    orders: Sender<Order>,
    wakes: Arc<OwnedFd>,
    newest: Newest,
}

pub struct Surroundings {
    pub program: &'static str,
    pub maps: &'static dyn Maps,
    pub processes: PathBuf,
    pub devices: PathBuf,
    pub patience: Duration,
}

#[derive(Default)]
struct Found {
    name: String,
    label: String,
    serial: u64,
    device: Option<PathBuf>,
    formats: BTreeMap<u32, Vec<Mode>>,
    dials: BTreeMap<u32, Knob>,
    values: BTreeMap<u32, i32>,
    has_failed: bool,
}

struct Open {
    sink: Sink,
    camera: String,
    mode: Mode,
    since: Instant,
    has_seen: bool,
}

enum Trouble {
    No,
    Busy(Option<OwnedFd>),
    Silent,
}

struct Seeing<F> {
    gate: Box<dyn Gate>,
    around: Surroundings,
    told: F,
    newest: Newest,
    watcher: Option<Server>,
    found: BTreeMap<u32, Found>,
    is_listed: bool,
    is_wanted: bool,
    used: Option<(String, Mode)>,
    open: Option<Open>,
    trouble: Trouble,
    is_mirrored: bool,
    films: Option<SyncSender<Frame>>,
}

impl Eye {
    pub fn opened(
        gate: Box<dyn Gate>,
        around: Surroundings,
        told: impl Fn(Sight) + Send + 'static,
    ) -> Result<Self> {
        let (orders, taken) = channel();
        let wakes = eventfd(0, EventfdFlags::CLOEXEC | EventfdFlags::NONBLOCK).map_err(waiting)?;
        let wakes = Arc::new(wakes);
        let newest = Newest::default();
        let woken = Arc::clone(&wakes);
        let shown = Arc::clone(&newest);

        thread::spawn(move || {
            let seeing = Seeing {
                gate,
                around,
                told,
                newest: shown,
                watcher: None,
                found: BTreeMap::new(),
                is_listed: false,
                is_wanted: true,
                used: None,
                open: None,
                trouble: Trouble::No,
                is_mirrored: true,
                films: None,
            };

            seeing.goes_on(&woken, &taken);
        });

        Ok(Self {
            orders,
            wakes,
            newest,
        })
    }

    pub fn order(&self, order: Order) {
        if self.orders.send(order).is_ok() {
            let _ = rustix::io::write(&*self.wakes, &1_u64.to_ne_bytes());
        }
    }

    pub fn newest(&self) -> Option<Frame> {
        self.newest.lock().take()
    }
}

impl Drop for Eye {
    fn drop(&mut self) {
        self.order(Order::Leave);
    }
}

impl Found {
    fn learns(&mut self, props: &BTreeMap<String, String>) {
        let said = |name: &str| props.get(name).filter(|said| !said.is_empty()).cloned();

        if let Some(name) = said("node.name") {
            self.name = name;
        }

        if let Some(label) = said("node.description").or_else(|| said("node.nick")) {
            self.label = label;
        }

        if let Some(serial) = said("object.serial").and_then(|serial| serial.parse().ok()) {
            self.serial = serial;
        }

        if let Some(device) = said("api.v4l2.path") {
            self.device = Some(device.into());
        }
    }

    fn modes(&self) -> Vec<Mode> {
        let mut modes = Vec::new();

        for mode in self.formats.values().flatten() {
            if !modes.contains(mode) {
                modes.push(*mode);
            }
        }

        modes
    }

    fn lensed(&self) -> Lensed {
        let knobs = self
            .dials
            .values()
            .map(|knob| {
                let value = self.values.get(&knob.id).copied().unwrap_or(knob.usual);

                (knob.clone(), value)
            })
            .collect();
        let label = if self.label.is_empty() {
            &self.name
        } else {
            &self.label
        };

        Lensed {
            name: self.name.clone(),
            label: label.clone(),
            modes: self.modes(),
            knobs,
        }
    }
}

impl<F: Fn(Sight)> Seeing<F> {
    fn goes_on(mut self, wakes: &OwnedFd, orders: &Receiver<Order>) {
        self.asks();

        loop {
            if let Err(error) = self.waits(wakes) {
                eprintln!("{}: {error}", self.around.program);
                return;
            }

            let _ = rustix::io::read(wakes, &mut [0; 8]);

            while let Ok(order) = orders.try_recv() {
                if matches!(order, Order::Leave) {
                    return;
                }

                self.does(order);
            }

            self.hears_the_watcher();
            self.hears_the_camera();
            self.hears_who_let_go();
            self.gives_up_where_nothing_comes();
            self.settles();
        }
    }

    fn waits(&self, wakes: &OwnedFd) -> Result<()> {
        let watcher = self.watcher.as_ref().map(AsFd::as_fd);
        let camera = self.open.iter().flat_map(|open| open.sink.waits_on());
        let held = match &self.trouble {
            Trouble::Busy(Some(watch)) => Some(watch.as_fd()),
            _ => None,
        };

        let fds: Vec<BorrowedFd<'_>> = [wakes.as_fd()]
            .into_iter()
            .chain(watcher)
            .chain(camera)
            .chain(held)
            .collect();
        let mut polled: Vec<PollFd<'_>> = fds
            .iter()
            .map(|fd| PollFd::from_borrowed_fd(*fd, PollFlags::IN))
            .collect();
        let until = self
            .open
            .as_ref()
            .filter(|open| !open.has_seen)
            .map(|open| self.around.patience.saturating_sub(open.since.elapsed()))
            .map(|left| Timespec {
                tv_sec: left.as_secs().cast_signed(),
                tv_nsec: left.subsec_nanos().into(),
            });

        match poll(&mut polled, until.as_ref()) {
            Ok(_) | Err(Errno::INTR) => Ok(()),
            Err(errno) => Err(waiting(errno)),
        }
    }

    fn asks(&mut self) {
        self.watcher = None;
        self.found.clear();
        self.is_listed = false;
        self.closes();
        (self.told)(Sight::Asking);

        let watched = self
            .gate
            .opened()
            .and_then(|()| self.gate.remote())
            .and_then(|socket| Ok(Server::watching_cameras(socket)?));

        match watched {
            Ok(watcher) => self.watcher = Some(watcher),
            Err(Error::Refused) => (self.told)(Sight::Refused),

            Err(error) => {
                report(self.around.program, &error);
                (self.told)(Sight::Unreachable);
            }
        }
    }

    fn does(&mut self, order: Order) {
        match order {
            Order::Look(is_wanted) => {
                if is_wanted && !self.is_wanted {
                    self.trouble = Trouble::No;
                }

                self.is_wanted = is_wanted;
            }

            Order::Use(used) => {
                self.used = used;
                self.trouble = Trouble::No;
            }

            Order::Turn(knob, value) => self.turns(knob, value),
            Order::Mirrored(is_mirrored) => self.is_mirrored = is_mirrored,

            Order::AskAgain => {
                if let Err(error) = self.gate.forget_the_refusal() {
                    report(self.around.program, &error);
                }

                self.asks();
            }

            Order::Again => {
                self.trouble = Trouble::No;

                if self.watcher.is_none() {
                    self.asks();
                }
            }

            Order::Films(films) => self.films = films,
            Order::Leave => {}
        }
    }

    fn turns(&mut self, id: u32, value: i32) {
        let Some((name, _)) = &self.used else {
            return;
        };
        let Some((&node, found)) = self.found.iter_mut().find(|(_, found)| found.name == *name)
        else {
            return;
        };
        let Some(knob) = found.dials.get(&id) else {
            return;
        };
        let said = turned(knob, value);

        found.values.insert(id, value);

        if let Some(watcher) = &mut self.watcher
            && let Err(error) = watcher.set_param(node, PROPS, said)
        {
            report(self.around.program, &error.into());
        }
    }

    fn hears_the_watcher(&mut self) {
        let Some(watcher) = &mut self.watcher else {
            return;
        };
        let events = match watcher.hear() {
            Ok(events) => events,

            Err(error) => {
                report(self.around.program, &error.into());
                self.watcher = None;
                self.found.clear();
                self.closes();
                (self.told)(Sight::Unreachable);
                return;
            }
        };
        let mut is_changed = false;

        for event in events {
            match event {
                Event::Came { id, props, .. } => {
                    self.found.entry(id).or_default().learns(&props);
                    is_changed = true;
                }

                Event::Gone { id } => is_changed |= self.found.remove(&id).is_some(),

                Event::Node {
                    id, state, props, ..
                } => {
                    if let Some(found) = self.found.get_mut(&id) {
                        if let Some(props) = &props {
                            found.learns(props);
                            is_changed = true;
                        }

                        if let Some(state) = state {
                            found.has_failed = state == State::Failed;
                        }
                    }
                }

                Event::Param { id, of, at, param } => {
                    let Some(found) = self.found.get_mut(&id) else {
                        continue;
                    };

                    match of {
                        ENUM_FORMAT => {
                            found.formats.insert(at, modes_of(&param));
                            is_changed = true;
                        }

                        PROP_INFO => {
                            if let Some(knob) = knob_of(&param) {
                                found.dials.insert(knob.id, knob);
                                is_changed = true;
                            }
                        }

                        PROPS => {
                            for (id, value) in values_of(&param) {
                                is_changed |= found.values.insert(id, value) != Some(value);
                            }
                        }

                        _ => {}
                    }
                }

                Event::Ready => {
                    self.is_listed = true;
                    is_changed = true;
                }

                Event::Refused { why } => {
                    eprintln!("{}: PipeWire refuses: {why}", self.around.program);
                }

                Event::Device { .. } | Event::Client { .. } | Event::Property { .. } => {}
            }
        }

        if is_changed && self.is_listed {
            let cameras = self.found.values().map(Found::lensed).collect();

            (self.told)(Sight::Cameras(cameras));
        }
    }

    fn settles(&mut self) {
        let wanted = self
            .used
            .as_ref()
            .filter(|_| self.is_wanted && matches!(self.trouble, Trouble::No))
            .and_then(|(name, mode)| {
                let found = self.found.values().find(|found| found.name == *name)?;

                (!found.has_failed).then_some((found, *mode))
            });
        let Some((found, mode)) = wanted else {
            let has_failed = self.is_wanted
                && matches!(self.trouble, Trouble::No)
                && self.used.as_ref().is_some_and(|(name, _)| {
                    self.found
                        .values()
                        .any(|found| found.name == *name && found.has_failed)
                });

            if has_failed {
                self.is_stuck(true);
            } else if self.open.is_some() {
                self.closes();
            }

            return;
        };

        let is_open = self
            .open
            .as_ref()
            .is_some_and(|open| open.camera == found.name && open.mode == mode);

        if is_open {
            return;
        }

        let (camera, serial) = (found.name.clone(), found.serial);
        let modes: Vec<Mode> = [mode]
            .into_iter()
            .chain(found.modes().into_iter().filter(|other| *other != mode))
            .collect();

        self.closes();
        (self.told)(Sight::Starting);

        let sink = self.gate.remote().and_then(|socket| {
            Ok(Sink::over(
                socket,
                self.around.program,
                serial,
                modes,
                self.around.maps,
            )?)
        });

        match sink {
            Ok(sink) => {
                self.open = Some(Open {
                    sink,
                    camera,
                    mode,
                    since: Instant::now(),
                    has_seen: false,
                });
            }

            Err(error) => {
                report(self.around.program, &error);
                self.trouble = Trouble::Silent;
                (self.told)(Sight::Silent);
            }
        }
    }

    fn closes(&mut self) {
        self.open = None;
        *self.newest.lock() = None;
    }

    fn hears_the_camera(&mut self) {
        let Some(open) = &mut self.open else {
            return;
        };
        let (newest, films, told) = (&self.newest, &self.films, &self.told);
        let is_mirrored = self.is_mirrored;
        let (mut has_seen, mut is_refused) = (false, false);

        let heard = open.sink.look(&mut |came| match came {
            Came::Picture {
                form,
                stride,
                bytes,
            } => {
                let Some(pixels) = developed(form, stride, bytes, is_mirrored) else {
                    return;
                };
                let frame = Frame {
                    picture: Picture::written_in(
                        Pixels {
                            size: pixels.size,
                            bytes: pixels.bytes.into(),
                        },
                        Written::default(),
                    ),
                    is_mirrored,
                    taken_at: Instant::now(),
                };

                has_seen = true;

                if let Some(films) = films {
                    let _ = films.try_send(frame.clone());
                }

                if newest.lock().replace(frame).is_none() {
                    told(Sight::Frame);
                }
            }

            Came::Refused => is_refused = true,
            Came::Named { .. } | Came::Agreed(_) | Came::Runs(_) => {}
        });

        open.has_seen |= has_seen;

        if let Err(error) = heard {
            report(self.around.program, &error.into());
            self.is_stuck(false);
        } else if is_refused {
            self.is_stuck(true);
        }
    }

    fn gives_up_where_nothing_comes(&mut self) {
        let is_over = self
            .open
            .as_ref()
            .is_some_and(|open| !open.has_seen && open.since.elapsed() >= self.around.patience);

        if is_over {
            self.is_stuck(false);
        }
    }

    fn is_stuck(&mut self, is_surely_taken: bool) {
        let device = self.used.as_ref().and_then(|(name, _)| {
            self.found
                .values()
                .find(|found| found.name == *name)?
                .device
                .clone()
        });
        let device = device.map(|device| match device.strip_prefix("/dev") {
            Ok(within) => self.around.devices.join(within),
            Err(_) => device,
        });
        let holder = device
            .as_ref()
            .and_then(|device| holder_of(device, &self.around.processes));

        self.closes();

        if holder.is_some() || is_surely_taken {
            let watch = device.and_then(|device| closing_of(&device));

            self.trouble = Trouble::Busy(watch);
            (self.told)(Sight::Busy(holder));
        } else {
            self.trouble = Trouble::Silent;
            (self.told)(Sight::Silent);
        }
    }

    fn hears_who_let_go(&mut self) {
        let Trouble::Busy(Some(watch)) = &self.trouble else {
            return;
        };
        let mut room = [MaybeUninit::uninit(); 512];

        let mut events = inotify::Reader::new(watch, &mut room);

        if events.next().is_ok() {
            while events.next().is_ok() {}

            self.trouble = Trouble::No;

            for found in self.found.values_mut() {
                found.has_failed = false;
            }
        }
    }
}

fn closing_of(device: &std::path::Path) -> Option<OwnedFd> {
    let watch =
        inotify::init(inotify::CreateFlags::CLOEXEC | inotify::CreateFlags::NONBLOCK).ok()?;

    inotify::add_watch(
        &watch,
        device,
        inotify::WatchFlags::CLOSE_WRITE | inotify::WatchFlags::CLOSE_NOWRITE,
    )
    .ok()?;
    Some(watch)
}

fn waiting(errno: Errno) -> Error {
    Error::Waiting {
        source: io::Error::from(errno),
    }
}

fn report(program: &str, error: &Error) {
    let mut told = error.to_string();
    let mut cause = std::error::Error::source(error);

    while let Some(source) = cause {
        told = format!("{told}: {source}");
        cause = source.source();
    }

    eprintln!("{program}: {told}");
}

pub fn preferred_mode(modes: &[Mode]) -> Option<Mode> {
    const SMOOTH: u32 = 30;
    const MOST_WIDE: i32 = 1920;
    const MOST_TALL: i32 = 1080;

    let mut sizes: Vec<vde_core::Size> = modes.iter().map(|mode| mode.size).collect();

    sizes.sort_by_key(|size| {
        (
            -(i64::from(size.width) * i64::from(size.height)),
            -size.width,
        )
    });
    sizes.dedup();

    let rates_of = |size: vde_core::Size| {
        let mut rates: Vec<u32> = modes
            .iter()
            .filter(|mode| mode.size == size)
            .map(|mode| mode.rate.a_second())
            .collect();

        rates.sort_unstable_by(|one, other| other.cmp(one));
        rates.dedup();
        rates
    };
    let smooth = sizes.iter().find(|size| {
        size.width <= MOST_WIDE
            && size.height <= MOST_TALL
            && rates_of(**size).first().is_some_and(|rate| *rate >= SMOOTH)
    });
    let size = *smooth.or_else(|| sizes.first())?;

    let rates = rates_of(size);
    let rate = rates
        .iter()
        .copied()
        .find(|rate| *rate <= SMOOTH)
        .or_else(|| rates.last().copied())?;

    modes
        .iter()
        .filter(|mode| mode.size == size && mode.rate.a_second() == rate)
        .min_by_key(|mode| match mode.packing {
            vde_stream::Packing::Yuy2 => 0,
            vde_stream::Packing::Nv12 => 1,
            vde_stream::Packing::Mjpeg => 2,
        })
        .copied()
}

#[cfg(test)]
mod tests;
