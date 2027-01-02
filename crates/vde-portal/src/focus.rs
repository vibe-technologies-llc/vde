use std::{
    collections::HashMap,
    future::poll_fn,
    num::NonZeroUsize,
    pin::Pin,
    sync::Arc,
    task::Poll,
    thread,
    time::{Duration, Instant},
};

use futures_core::Stream;
use parking_lot::Mutex;
use smol::{Timer, channel, future};
use vde_wayland::{Focus as WaylandFocus, FocusReport};
use zbus::{
    Connection, MatchRule, Message, MessageStream, OwnedVariant, Variant, block_on,
    connection::Builder, fdo::DBusProxy, message::Type,
};

const A11Y_BUS: &str = "org.a11y.Bus";
const A11Y_AT: &str = "/org/a11y/bus";
const A11Y_STATUS: &str = "org.a11y.Status";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
const REGISTRY: &str = "org.a11y.atspi.Registry";
const REGISTRY_AT: &str = "/org/a11y/atspi/registry";
const EVENT_OBJECT: &str = "org.a11y.atspi.Event.Object";
const COMPONENT: &str = "org.a11y.atspi.Component";
const COORD_WINDOW: u32 = 1;

const BUS_DEADLINE: Duration = Duration::from_millis(500);
const QUERY_DEADLINE: Duration = Duration::from_millis(200);
const FRAME: Duration = Duration::from_millis(16);
const WAITING_MESSAGES: NonZeroUsize = NonZeroUsize::new(256).unwrap();
const MOST_EXTENT: i32 = 32_768;
const MOST_NAME: usize = 255;
const MOST_PATH: usize = 1024;

pub trait Sink: Send + Sync + 'static {
    fn focused(&self, process: i32, x: i32, y: i32, width: i32, height: i32);
}

impl Sink for FocusReport {
    fn focused(&self, process: i32, x: i32, y: i32, width: i32, height: i32) {
        FocusReport::focused(self, process, x, y, width, height);
    }
}

struct Active {
    stop: channel::Sender<()>,
    done: Option<thread::JoinHandle<()>>,
}

#[derive(Default)]
struct State {
    is_wanted: bool,
    sink: Option<Arc<dyn Sink>>,
    active: Option<Active>,
}

pub struct Focus {
    bus: Connection,
    state: Mutex<State>,
    frame: Duration,
    query_deadline: Duration,
}

impl Focus {
    pub fn over(bus: &Connection) -> Arc<Self> {
        Self::over_with(bus, FRAME, QUERY_DEADLINE)
    }

    pub(crate) fn over_with(
        bus: &Connection,
        frame: Duration,
        query_deadline: Duration,
    ) -> Arc<Self> {
        Arc::new(Self {
            bus: bus.clone(),
            state: Mutex::default(),
            frame,
            query_deadline,
        })
    }

    pub fn hears_the_compositor(self: &Arc<Self>) {
        const UNTIL_ANOTHER_IS_THERE: Duration = Duration::from_millis(500);

        let focus = Arc::clone(self);

        thread::spawn(move || {
            loop {
                if let Err(error) = WaylandFocus::taken().and_then(|wire| focus.hears(wire)) {
                    eprintln!("vde-portal: no focus is heard for the magnifier for now: {error}");
                }

                focus.loses_the_compositor();
                thread::sleep(UNTIL_ANOTHER_IS_THERE);
            }
        });
    }

    fn hears(&self, mut wire: WaylandFocus) -> vde_wayland::Result<()> {
        let report: Arc<dyn Sink> = Arc::new(wire.report());

        {
            let mut state = self.state.lock();

            state.sink = Some(report);
        }

        loop {
            for is_wanted in wire.wait()? {
                self.wants(is_wanted);
            }
        }
    }

    fn loses_the_compositor(&self) {
        let active = {
            let mut state = self.state.lock();

            state.is_wanted = false;
            state.sink = None;
            state.active.take()
        };

        stop_active(active);
    }

    pub(crate) fn wants(&self, is_wanted: bool) {
        let to_stop = {
            let mut state = self.state.lock();

            if state.is_wanted == is_wanted {
                return;
            }

            state.is_wanted = is_wanted;

            if is_wanted {
                let Some(sink) = state.sink.clone() else {
                    return;
                };
                let (stop_tx, stop_rx) = channel::bounded(1);
                let session = self.bus.clone();
                let frame = self.frame;
                let query_deadline = self.query_deadline;

                let handle = thread::Builder::new()
                    .name("lens-focus".to_owned())
                    .spawn(move || {
                        block_on(listen(session, sink, stop_rx, frame, query_deadline));
                    })
                    .ok();

                if let Some(done) = handle {
                    state.active = Some(Active {
                        stop: stop_tx,
                        done: Some(done),
                    });
                }

                None
            } else {
                state.active.take()
            }
        };

        stop_active(to_stop);
    }

    #[cfg(test)]
    pub(crate) fn set_sink(&self, sink: Arc<dyn Sink>) {
        self.state.lock().sink = Some(sink);
    }
}

impl Drop for Focus {
    fn drop(&mut self) {
        let active = self.state.lock().active.take();

        stop_active(active);
    }
}

fn stop_active(active: Option<Active>) {
    if let Some(mut active) = active {
        let _ = active.stop.try_send(());

        if let Some(done) = active.done.take() {
            let _ = done.join();
        }
    }
}

async fn with_deadline<T>(
    deadline: Duration,
    work: impl std::future::Future<Output = T>,
) -> Option<T> {
    future::or(async { Some(work.await) }, async {
        Timer::after(deadline).await;
        None
    })
    .await
}

async fn status(session: &Connection, property: &str) -> Option<bool> {
    let reply = with_deadline(
        BUS_DEADLINE,
        session.call_method(
            Some(A11Y_BUS),
            A11Y_AT,
            Some(PROPERTIES),
            "Get",
            &(A11Y_STATUS, property),
        ),
    )
    .await?
    .ok()?;
    let value: OwnedVariant = reply.body().deserialize().ok()?;

    value.downcast_ref::<bool>().ok()
}

async fn write_is_enabled(session: &Connection, enabled: bool) {
    let _ = with_deadline(
        BUS_DEADLINE,
        session.call_method(
            Some(A11Y_BUS),
            A11Y_AT,
            Some(PROPERTIES),
            "Set",
            &(A11Y_STATUS, "IsEnabled", Variant::from(enabled)),
        ),
    )
    .await;
}

async fn a11y_address(session: &Connection) -> Option<String> {
    let reply = with_deadline(
        BUS_DEADLINE,
        session.call_method(Some(A11Y_BUS), A11Y_AT, Some(A11Y_BUS), "GetAddress", &()),
    )
    .await?
    .ok()?;
    let address: String = reply.body().deserialize().ok()?;

    (!address.is_empty() && address.len() <= MOST_PATH).then_some(address)
}

struct StatusGuard<'a> {
    session: &'a Connection,
    restore_to: Option<bool>,
}

impl<'a> StatusGuard<'a> {
    async fn enable(session: &'a Connection) -> Self {
        let before = status(session, "IsEnabled").await;

        if before == Some(false) {
            write_is_enabled(session, true).await;

            Self {
                session,
                restore_to: Some(false),
            }
        } else {
            Self {
                session,
                restore_to: None,
            }
        }
    }

    async fn restore(mut self) {
        let does_a_screen_reader_run =
            status(self.session, "ScreenReaderEnabled").await == Some(true);

        if let Some(before) = self.restore_to.take()
            && !does_a_screen_reader_run
        {
            write_is_enabled(self.session, before).await;
        }
    }
}

enum Step {
    Stop,
    Signal(Option<Message>),
    Due,
}

async fn listen(
    session: Connection,
    sink: Arc<dyn Sink>,
    stop: channel::Receiver<()>,
    frame: Duration,
    query_deadline: Duration,
) {
    let guard = StatusGuard::enable(&session).await;

    if stop.try_recv().is_ok() {
        guard.restore().await;
        return;
    }

    let Some(address) = a11y_address(&session).await else {
        guard.restore().await;
        return;
    };

    let Some(Ok(a11y)) = with_deadline(
        BUS_DEADLINE,
        Builder::address(address.as_str())
            .max_queued(WAITING_MESSAGES)
            .build(),
    )
    .await
    else {
        guard.restore().await;
        return;
    };

    let _ = with_deadline(
        BUS_DEADLINE,
        a11y.call_method(
            Some(REGISTRY),
            REGISTRY_AT,
            Some(REGISTRY),
            "RegisterEvent",
            &"object:state-changed:focused",
        ),
    )
    .await;

    let Ok(rule) = MatchRule::builder()
        .msg_type(Type::Signal)
        .interface(EVENT_OBJECT)
        .member("StateChanged")
        .arg(0, "focused")
        .build()
    else {
        guard.restore().await;
        return;
    };

    let Some(Ok(mut stream)) = with_deadline(
        BUS_DEADLINE,
        MessageStream::for_match_rule(rule, &a11y, None),
    )
    .await
    else {
        guard.restore().await;
        return;
    };

    let mut pending: Option<(String, String)> = None;
    let mut last_sent: Option<Instant> = None;

    loop {
        if stop.try_recv().is_ok() {
            break;
        }

        if pending.is_some() {
            let wait = last_sent
                .and_then(|at| frame.checked_sub(at.elapsed()))
                .unwrap_or(Duration::ZERO);

            if wait.is_zero() {
                let (sender, path) = pending.take().unwrap();

                last_sent = Some(Instant::now());

                if let Some((pid, x, y, width, height)) =
                    query_focus(&a11y, &sender, &path, &stop, query_deadline).await
                {
                    sink.focused(pid, x, y, width, height);
                }

                drain_ready(&mut stream, &mut pending);
                continue;
            }

            let step = next_with_timer(&mut stream, &stop, wait).await;

            match step {
                Step::Stop => break,
                Step::Due => continue,

                Step::Signal(Some(message)) => {
                    if let Some(target) = parse_focus_signal(&message) {
                        pending = Some(target);
                    }

                    drain_ready(&mut stream, &mut pending);
                }

                Step::Signal(None) => break,
            }
        } else {
            let step = next_without_timer(&mut stream, &stop).await;

            match step {
                Step::Stop | Step::Signal(None) => break,
                Step::Due => {}

                Step::Signal(Some(message)) => {
                    if let Some(target) = parse_focus_signal(&message) {
                        pending = Some(target);
                    }

                    drain_ready(&mut stream, &mut pending);
                }
            }
        }
    }

    drop(stream);
    drop(a11y);
    guard.restore().await;
}

fn poll_stream_once(stream: &mut MessageStream) -> Option<Option<Message>> {
    let waker = std::task::Waker::noop();
    let mut context = std::task::Context::from_waker(waker);

    match Pin::new(stream).poll_next(&mut context) {
        Poll::Ready(Some(Ok(message))) => Some(Some(message)),
        Poll::Ready(Some(Err(_))) => Some(None),
        Poll::Ready(None) => Some(None),
        Poll::Pending => None,
    }
}

fn drain_ready(stream: &mut MessageStream, pending: &mut Option<(String, String)>) {
    const MOST_DRAINED: usize = 512;

    for _ in 0..MOST_DRAINED {
        match poll_stream_once(stream) {
            Some(Some(message)) => {
                if let Some(target) = parse_focus_signal(&message) {
                    *pending = Some(target);
                }
            }

            Some(None) | None => break,
        }
    }
}

async fn next_without_timer(stream: &mut MessageStream, stop: &channel::Receiver<()>) -> Step {
    let recv_stop = async {
        let _ = stop.recv().await;
        Step::Stop
    };
    let recv_signal = async {
        let next = poll_fn(|context| Pin::new(&mut *stream).poll_next(context)).await;

        Step::Signal(next.and_then(Result::ok))
    };

    future::or(recv_stop, recv_signal).await
}

async fn next_with_timer(
    stream: &mut MessageStream,
    stop: &channel::Receiver<()>,
    wait: Duration,
) -> Step {
    let recv_stop = async {
        let _ = stop.recv().await;
        Step::Stop
    };
    let timer = async {
        Timer::after(wait).await;
        Step::Due
    };
    let recv_signal = async {
        let next = poll_fn(|context| Pin::new(&mut *stream).poll_next(context)).await;

        Step::Signal(next.and_then(Result::ok))
    };

    future::or(recv_stop, future::or(timer, recv_signal)).await
}

fn parse_focus_signal(message: &Message) -> Option<(String, String)> {
    let header = message.header();
    let sender = header.sender()?.as_str();
    let path = header.path()?.as_str();

    if sender.is_empty() || sender.len() > MOST_NAME || path.is_empty() || path.len() > MOST_PATH {
        return None;
    }

    let (detail, first, _, _, _): (
        String,
        i32,
        i32,
        OwnedVariant,
        HashMap<String, OwnedVariant>,
    ) = message.body().deserialize().ok()?;

    if detail != "focused" || first != 1 {
        return None;
    }

    Some((sender.to_owned(), path.to_owned()))
}

fn valid_extents((x, y, width, height): (i32, i32, i32, i32)) -> Option<(i32, i32, i32, i32)> {
    let is_valid = width > 0
        && height > 0
        && (-MOST_EXTENT..=MOST_EXTENT).contains(&x)
        && (-MOST_EXTENT..=MOST_EXTENT).contains(&y)
        && width <= MOST_EXTENT
        && height <= MOST_EXTENT
        && x.checked_add(width).is_some()
        && y.checked_add(height).is_some();

    is_valid.then_some((x, y, width, height))
}

async fn query_focus(
    a11y: &Connection,
    sender: &str,
    path: &str,
    stop: &channel::Receiver<()>,
    deadline: Duration,
) -> Option<(i32, i32, i32, i32, i32)> {
    let work = async {
        let daemon = DBusProxy::new(a11y).await.ok()?;
        let pid_u32 = daemon
            .get_connection_unix_process_id(sender.try_into().ok()?)
            .await
            .ok()?;
        let pid = i32::try_from(pid_u32).ok().filter(|pid| *pid > 0)?;

        let reply = a11y
            .call_method(
                Some(sender),
                path,
                Some(COMPONENT),
                "GetExtents",
                &COORD_WINDOW,
            )
            .await
            .ok()?;
        let extents: (i32, i32, i32, i32) = reply.body().deserialize().ok()?;
        let (x, y, width, height) = valid_extents(extents)?;

        Some((pid, x, y, width, height))
    };

    let cancelled = async {
        let _ = stop.recv().await;
        None
    };

    future::or(cancelled, async {
        with_deadline(deadline, work).await.flatten()
    })
    .await
}

#[cfg(test)]
mod tests;
