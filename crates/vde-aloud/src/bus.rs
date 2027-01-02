use std::{
    collections::{BTreeMap, HashMap},
    future::poll_fn,
    num::NonZeroUsize,
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc::{Receiver, Sender, channel},
    },
    task::{Context, Poll, Waker},
    thread,
    time::Instant,
};

use futures_core::Stream;
use parking_lot::Mutex;
use zbus::{
    Connection, MatchRule, Message, MessageStream, OwnedVariant, Variant,
    connection::Builder,
    message::{Header, Type},
};

use crate::{
    answer::{Refused, Reply, World, answer},
    error::{Error, Result},
    event::{Any, Event, Kind, ROOT, Target},
    node::{Asked, Node, Urgency},
    tree::{ProgressGate, Shown, WINDOW_ITSELF, changes_at},
};

const STATUS_OWNER: &str = "org.a11y.Bus";
const STATUS_AT: &str = "/org/a11y/bus";
const STATUS: &str = "org.a11y.Status";
const BUS: &str = "org.freedesktop.DBus";
const BUS_AT: &str = "/org/freedesktop/DBus";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
const REGISTRY: &str = "org.a11y.atspi.Registry";
const SOCKET: &str = "org.a11y.atspi.Socket";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Program {
    pub name: String,
    pub toolkit: String,
    pub version: String,
    pub locale: String,
}

struct Caller {
    asked: Sender<Asked>,
    wakes: Box<dyn Fn() + Send>,
}

enum Letter {
    Opened(u32, Caller),
    Shows(u32, Box<Node>),
    Says(u32, String, Urgency),
    Closed(u32),
}

#[derive(Default)]
struct Mailbox {
    letters: Vec<Letter>,
    waker: Option<Waker>,
}

#[derive(Default)]
struct Shared {
    is_heard: AtomicBool,
    windows: AtomicU32,
    mailbox: Mutex<Mailbox>,
}

#[derive(Clone)]
pub struct Aloud {
    shared: Arc<Shared>,
}

pub struct Voice {
    shared: Arc<Shared>,
    window: u32,
    asked: Receiver<Asked>,
}

struct Link {
    bus: Connection,
    calls: MessageStream,
    world: World,
    progress: ProgressGate,
}

struct Heard {
    session: Connection,
    status: MessageStream,
    owners: MessageStream,
    callers: BTreeMap<u32, Caller>,
    link: Option<Link>,
    shared: Arc<Shared>,
    program: Program,
}

enum Next {
    Status,
    Called(Message),
    Letters(Vec<Letter>),
    LinkLost,
    SessionLost,
}

impl Shared {
    fn post(&self, letter: Letter) {
        let waker = {
            let mut mailbox = self.mailbox.lock();

            let older = match &letter {
                Letter::Shows(window, _) => mailbox
                    .letters
                    .iter_mut()
                    .find(|older| matches!(older, Letter::Shows(of, _) if of == window)),
                _ => None,
            };

            match older {
                Some(older) => *older = letter,
                None => mailbox.letters.push(letter),
            }

            mailbox.waker.take()
        };

        if let Some(waker) = waker {
            waker.wake();
        }
    }

    fn opened(&self, context: &Context<'_>) -> Poll<Vec<Letter>> {
        let mut mailbox = self.mailbox.lock();

        if mailbox.letters.is_empty() {
            mailbox.waker = Some(context.waker().clone());
            Poll::Pending
        } else {
            Poll::Ready(std::mem::take(&mut mailbox.letters))
        }
    }
}

impl Aloud {
    pub fn on_the_session_bus(program: Program) -> Result<Self> {
        Self::on(None, program)
    }

    pub fn on_the_bus_at(address: String, program: Program) -> Result<Self> {
        Self::on(Some(address), program)
    }

    fn on(address: Option<String>, program: Program) -> Result<Self> {
        let shared = Arc::new(Shared::default());
        let theirs = Arc::clone(&shared);

        thread::Builder::new()
            .name("aloud".to_owned())
            .spawn(move || {
                if let Err(error) = zbus::block_on(served(address, theirs, program)) {
                    eprintln!("vde-aloud: {error}");
                }
            })
            .map_err(|source| Error::NoThread { source })?;

        Ok(Self { shared })
    }

    pub fn is_heard(&self) -> bool {
        self.shared.is_heard.load(Ordering::Acquire)
    }

    pub fn window(&self, wakes: impl Fn() + Send + 'static) -> Voice {
        let window = self.shared.windows.fetch_add(1, Ordering::Relaxed);
        let (sender, asked) = channel();

        self.shared.post(Letter::Opened(
            window,
            Caller {
                asked: sender,
                wakes: Box::new(wakes),
            },
        ));

        Voice {
            shared: Arc::clone(&self.shared),
            window,
            asked,
        }
    }
}

impl Voice {
    pub fn is_heard(&self) -> bool {
        self.shared.is_heard.load(Ordering::Acquire)
    }

    pub fn shows(&self, window: Node) {
        if self.is_heard() {
            self.shared
                .post(Letter::Shows(self.window, Box::new(window)));
        }
    }

    pub fn says(&self, words: impl Into<String>, urgency: Urgency) {
        if self.is_heard() {
            self.shared
                .post(Letter::Says(self.window, words.into(), urgency));
        }
    }

    pub fn asked(&self) -> impl Iterator<Item = Asked> {
        self.asked.try_iter()
    }
}

impl Drop for Voice {
    fn drop(&mut self) {
        self.shared.post(Letter::Closed(self.window));
    }
}

impl Link {
    async fn made(session: &Connection, program: &Program) -> Result<Self> {
        const WAITING_CALLS: NonZeroUsize = NonZeroUsize::new(512).unwrap();

        let address: String = session
            .call_method(
                Some(STATUS_OWNER),
                STATUS_AT,
                Some(STATUS_OWNER),
                "GetAddress",
                &(),
            )
            .await
            .and_then(|reply| reply.body().deserialize())
            .map_err(|source| Error::NoAddress { source })?;
        let unreached = |source| Error::NoAccessibilityBus {
            address: address.clone(),
            source,
        };

        let bus = Builder::address(address.as_str())
            .max_queued(WAITING_CALLS)
            .build()
            .await
            .map_err(unreached)?;

        let calls = MessageStream::from(&bus);
        let me = bus
            .unique_name()
            .map(ToString::to_string)
            .unwrap_or_default();
        let mut world = World {
            program: program.clone(),
            me: me.clone(),
            desktop: (String::new(), Default::default()),
            number: 0,
            windows: BTreeMap::new(),
        };

        let root = world.object(Target::Program).1;

        world.desktop = bus
            .call_method(Some(REGISTRY), ROOT, Some(SOCKET), "Embed", &((me, root),))
            .await
            .and_then(|reply| reply.body().deserialize())
            .map_err(|source| Error::NotEmbedded { source })?;

        Ok(Self {
            bus,
            calls,
            world,
            progress: ProgressGate::default(),
        })
    }

    async fn emits(&self, event: Event) -> Result<()> {
        let any = match &event.any {
            Any::Nothing => Variant::from(0_i32),
            Any::Text(text) => Variant::from(text.as_str()),
            Any::Number(number) => Variant::from(*number),

            Any::Object(target) => {
                let (bus, path) = self.world.object(*target);

                Variant::from(zbus::Structure::from((bus, path.into_inner())))
            }
        };
        let properties: HashMap<&str, Variant<'_>> = HashMap::new();

        self.bus
            .emit_signal(
                None::<&str>,
                event.at.path(),
                event.kind.interface(),
                event.kind.member(),
                &(
                    event.detail.as_str(),
                    event.first,
                    event.second,
                    any,
                    properties,
                ),
            )
            .await
            .map_err(|source| Error::NotSent {
                member: event.kind.member(),
                source,
            })
    }

    async fn emits_all(&self, events: Vec<Event>) {
        for event in events {
            if let Err(error) = self.emits(event).await {
                eprintln!("vde-aloud: {error}");
                return;
            }
        }
    }

    fn of_the_window(&self, window: u32, member: &'static str) -> Option<[Event; 2]> {
        let place = self.world.windows.keys().position(|one| *one == window)?;
        let itself = Target::Node(window, WINDOW_ITSELF);
        let held = self.world.windows.get(&window)?.held.get(&WINDOW_ITSELF)?;
        let is_new = member == "Create";

        let child = Event::object(
            Target::Program,
            "ChildrenChanged",
            if is_new { "add" } else { "remove" },
            (i32::try_from(place).unwrap_or(i32::MAX), 0),
            Any::Object(itself),
        );
        let window = Event {
            at: itself,
            kind: Kind::Window(member),
            detail: String::new(),
            first: 0,
            second: 0,
            any: Any::Text(held.node.name.clone()),
        };

        Some(if is_new {
            [child, window]
        } else {
            [window, child]
        })
    }

    async fn shows(&mut self, window: u32, node: Node) {
        let shown = Shown::of(node);
        let before = self.world.windows.remove(&window);

        let changed = changes_at(
            window,
            before.as_ref(),
            &shown,
            Instant::now(),
            &mut self.progress,
        );

        self.world.windows.insert(window, shown);

        if before.is_none()
            && let Some(created) = self.of_the_window(window, "Create")
        {
            self.emits_all(created.into()).await;
        }

        self.emits_all(changed).await;
    }

    async fn closes(&mut self, window: u32) {
        let Some(gone) = self.of_the_window(window, "Destroy") else {
            return;
        };

        self.world.windows.remove(&window);
        self.progress.forgets_window(window);
        self.emits_all(gone.into()).await;
    }

    async fn says(&self, window: u32, words: String, urgency: Urgency) {
        if self.world.windows.contains_key(&window) {
            self.emits_all(vec![Event::announcement(window, words, urgency)])
                .await;
        }
    }

    async fn answers(&mut self, call: &Message) -> Result<Option<(u32, Asked)>> {
        let header = call.header();

        if header.message_type() != Type::MethodCall {
            return Ok(None);
        }

        let answered = answer(&mut self.world, call);
        let sent = match answered.reply {
            Ok(reply) => replied(&self.bus, &header, reply).await,
            Err(why) => refused(&self.bus, &header, why).await,
        };

        sent.map_err(|source| Error::NotAnswered { source })?;
        Ok(answered.asked)
    }
}

async fn replied(bus: &Connection, header: &Header<'_>, reply: Reply) -> zbus::Result<()> {
    match reply {
        Reply::Nothing => bus.reply(header, &()).await,
        Reply::Yes(value) => bus.reply(header, &value).await,
        Reply::Number(value) => bus.reply(header, &value).await,
        Reply::Count(value) => bus.reply(header, &value).await,
        Reply::Short(value) => bus.reply(header, &value).await,
        Reply::Real(value) => bus.reply(header, &value).await,
        Reply::Words(value) => bus.reply(header, &value).await,
        Reply::Object(value) => bus.reply(header, &(value,)).await,
        Reply::Objects(value) => bus.reply(header, &value).await,
        Reply::States(value) => bus.reply(header, &value).await,
        Reply::Numbers(value) => bus.reply(header, &value).await,
        Reply::Names(value) => bus.reply(header, &value).await,
        Reply::Attributes(value) => bus.reply(header, &value).await,
        Reply::Relations(value) => bus.reply(header, &value).await,
        Reply::Ranged(text, from, to) => bus.reply(header, &(text, from, to)).await,
        Reply::Run(attributes, from, to) => bus.reply(header, &(attributes, from, to)).await,
        Reply::Pair(one, two) => bus.reply(header, &(one, two)).await,
        Reply::Four(one, two, three, four) => bus.reply(header, &(one, two, three, four)).await,

        Reply::RowColumnSpan(ok, row, col, row_span, col_span) => {
            bus.reply(header, &(ok, row, col, row_span, col_span)).await
        }

        Reply::TableExtents(ok, row, col, row_span, col_span, is_selected) => {
            bus.reply(header, &(ok, row, col, row_span, col_span, is_selected))
                .await
        }

        Reply::Extents(value) => bus.reply(header, &(value,)).await,
        Reply::Actions(value) => bus.reply(header, &value).await,
        Reply::Property(value) => bus.reply(header, &value).await,
        Reply::Properties(value) => bus.reply(header, &value).await,
    }
}

async fn refused(bus: &Connection, header: &Header<'_>, why: Refused) -> zbus::Result<()> {
    bus.reply_error(header, why.name(), &()).await
}

async fn is_wanted(session: &Connection) -> bool {
    let is_there: bool = session
        .call_method(Some(BUS), BUS_AT, Some(BUS), "NameHasOwner", &STATUS_OWNER)
        .await
        .and_then(|reply| reply.body().deserialize())
        .unwrap_or_default();

    if !is_there {
        return false;
    }

    let said: HashMap<String, OwnedVariant> = session
        .call_method(
            Some(STATUS_OWNER),
            STATUS_AT,
            Some(PROPERTIES),
            "GetAll",
            &STATUS,
        )
        .await
        .and_then(|reply| reply.body().deserialize())
        .unwrap_or_default();

    ["IsEnabled", "ScreenReaderEnabled"]
        .into_iter()
        .filter_map(|name| said.get(name))
        .any(|value| value.downcast_ref::<bool>().unwrap_or_default())
}

fn polled(stream: &mut MessageStream, context: &mut Context<'_>) -> Poll<Option<Message>> {
    Pin::new(stream)
        .poll_next(context)
        .map(|message| message.and_then(std::result::Result::ok))
}

impl Heard {
    async fn next(&mut self) -> Next {
        poll_fn(|context| {
            if let Poll::Ready(message) = polled(&mut self.status, context) {
                return Poll::Ready(message.map_or(Next::SessionLost, |_| Next::Status));
            }

            if let Poll::Ready(message) = polled(&mut self.owners, context) {
                return Poll::Ready(message.map_or(Next::SessionLost, |_| Next::Status));
            }

            if let Poll::Ready(letters) = self.shared.opened(context) {
                return Poll::Ready(Next::Letters(letters));
            }

            if let Some(link) = &mut self.link
                && let Poll::Ready(message) = polled(&mut link.calls, context)
            {
                return Poll::Ready(message.map_or(Next::LinkLost, Next::Called));
            }

            Poll::Pending
        })
        .await
    }

    fn wakes_all(&self) {
        for caller in self.callers.values() {
            (caller.wakes)();
        }
    }

    fn unlinks(&mut self) {
        if self.link.take().is_some() {
            self.shared.is_heard.store(false, Ordering::Release);
            self.wakes_all();
        }
    }

    async fn links_as_wanted(&mut self) {
        let is_wanted = is_wanted(&self.session).await;

        if !is_wanted {
            self.unlinks();
            return;
        }

        if self.link.is_some() {
            return;
        }

        match Link::made(&self.session, &self.program).await {
            Ok(link) => {
                self.link = Some(link);
                self.shared.is_heard.store(true, Ordering::Release);
                self.wakes_all();
            }

            Err(error) => eprintln!("vde-aloud: {error}"),
        }
    }

    async fn reads(&mut self, letter: Letter) {
        match letter {
            Letter::Opened(window, caller) => {
                if self.link.is_some() {
                    (caller.wakes)();
                }

                self.callers.insert(window, caller);
            }

            Letter::Shows(window, node) => {
                if let Some(link) = &mut self.link
                    && self.callers.contains_key(&window)
                {
                    link.shows(window, *node).await;
                }
            }

            Letter::Says(window, words, urgency) => {
                if let Some(link) = &self.link {
                    link.says(window, words, urgency).await;
                }
            }

            Letter::Closed(window) => {
                self.callers.remove(&window);

                if let Some(link) = &mut self.link {
                    link.closes(window).await;
                }
            }
        }
    }

    async fn answers(&mut self, call: &Message) {
        let Some(link) = &mut self.link else {
            return;
        };

        match link.answers(call).await {
            Ok(Some((window, asked))) => {
                if let Some(caller) = self.callers.get(&window)
                    && caller.asked.send(asked).is_ok()
                {
                    (caller.wakes)();
                }
            }

            Ok(None) => {}
            Err(error) => eprintln!("vde-aloud: {error}"),
        }
    }
}

async fn served(address: Option<String>, shared: Arc<Shared>, program: Program) -> Result<()> {
    let session = match address {
        Some(address) => Builder::address(address.as_str()).build().await,
        None => Connection::session().await,
    }
    .map_err(|source| Error::NoSessionBus { source })?;

    let watched = |source| Error::NotWatched { source };
    let status = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender(STATUS_OWNER)
        .interface(PROPERTIES)
        .path(STATUS_AT)
        .build()
        .map_err(watched)?;
    let owners = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender(BUS)
        .interface(BUS)
        .member("NameOwnerChanged")
        .arg(0, STATUS_OWNER)
        .build()
        .map_err(watched)?;

    let mut heard = Heard {
        status: MessageStream::for_match_rule(status, &session, None)
            .await
            .map_err(watched)?,
        owners: MessageStream::for_match_rule(owners, &session, None)
            .await
            .map_err(watched)?,
        session,
        callers: BTreeMap::new(),
        link: None,
        shared,
        program,
    };

    heard.links_as_wanted().await;

    loop {
        match heard.next().await {
            Next::Status => heard.links_as_wanted().await,
            Next::Called(call) => heard.answers(&call).await,

            Next::Letters(letters) => {
                for letter in letters {
                    heard.reads(letter).await;
                }
            }

            Next::LinkLost => heard.unlinks(),

            Next::SessionLost => {
                heard.unlinks();
                return Ok(());
            }
        }
    }
}
