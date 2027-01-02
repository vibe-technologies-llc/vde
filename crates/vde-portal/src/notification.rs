use std::{
    collections::{HashMap, VecDeque},
    fs::File,
    future::poll_fn,
    io::{Read, Seek},
    os::fd::AsFd,
    pin::Pin,
    sync::{Arc, mpsc::channel},
    thread,
};

use futures_core::Stream;
use parking_lot::Mutex;
use zbus::{
    Connection, MatchRule, Message, MessageStream, OwnedVariant, Variant, block_on, interface,
    message::{Header, Type},
    wire::{LE, serialized::Context, serialized_size},
};

use crate::{asker::is_the_portal, error::Result, files::Options};

pub const SERVICE: &str = "org.freedesktop.Notifications";
pub const SERVICE_AT: &str = "/org/freedesktop/Notifications";
const INTERFACE: &str = "org.freedesktop.impl.portal.Notification";
const APPLICATION: &str = "org.freedesktop.Application";
pub const DEFAULT: &str = "default";
const REPLY: &str = "inline-reply";
const PROGRAMS_OWN: &str = "app.";
const LONGEST_ID: usize = 255;
const LARGEST_FILE: u64 = 4 << 20;
const MOST_OF_ONE: usize = 32;
const MOST: usize = 256;
const MOST_WAITING_OF_ONE: usize = 32;
const MOST_APPS: usize = 256;
const MOST_EARLY: usize = 128;

pub struct Notification(pub Arc<Posted>);

pub struct Posted {
    table: Mutex<Table>,
    raises: Box<dyn Fn(&str) + Send + Sync>,
}

#[derive(Default)]
struct Table {
    shown: Vec<Shown>,
    gates: HashMap<String, Gate>,
    in_flight: usize,
    early: VecDeque<Early>,
}

struct Gate {
    lock: Arc<smol::lock::Mutex<()>>,
    waiting: usize,
}

struct WaitingSlot<'a> {
    table: &'a Mutex<Table>,
    app_id: String,
    guard: Option<smol::lock::MutexGuardArc<()>>,
}

struct InFlight<'a> {
    table: &'a Mutex<Table>,
    active: bool,
}

enum EarlyEvent {
    Token(String),
    Action(String),
    Reply(String),
    Closed,
}

struct Early {
    from: Option<String>,
    server: u32,
    event: EarlyEvent,
}

enum Triggered {
    Open {
        app_id: String,
        token: Option<String>,
    },
    Activate {
        app_id: String,
        action: String,
        target: Option<OwnedVariant>,
        response: Option<String>,
        token: Option<String>,
    },
    Signal {
        caller: Option<String>,
        app_id: String,
        id: String,
        action: String,
        target: Option<OwnedVariant>,
        response: Option<String>,
        token: Option<String>,
    },
}

struct Shown {
    app_id: String,
    id: String,
    server: u32,
    service: Option<String>,
    caller: Option<String>,
    presses: HashMap<String, Press>,
    token: Option<String>,
}

#[derive(Debug)]
struct Press {
    action: Option<String>,
    target: Option<OwnedVariant>,
}

#[derive(Debug, Default)]
struct Wanted {
    name: String,
    icon: String,
    summary: String,
    body: String,
    actions: Vec<String>,
    presses: HashMap<String, Press>,
    hints: HashMap<&'static str, OwnedVariant>,
    is_persistent: bool,
    is_shown_as_new: bool,
}

#[derive(Debug, thiserror::Error)]
enum Unsent {
    #[error("the notifications could not be reached")]
    NotReached(#[from] Box<zbus::Error>),
    #[error("too many notifications of this app are already waiting")]
    TooManyPending,
}

impl Drop for WaitingSlot<'_> {
    fn drop(&mut self) {
        drop(self.guard.take());

        let mut table = self.table.lock();

        if let Some(gate) = table.gates.get_mut(&self.app_id) {
            gate.waiting = gate.waiting.saturating_sub(1);

            if gate.waiting == 0 {
                table.gates.remove(&self.app_id);
            }
        }
    }
}

impl<'a> InFlight<'a> {
    fn begin(table: &'a Mutex<Table>) -> Self {
        table.lock().in_flight += 1;
        Self {
            table,
            active: true,
        }
    }

    fn finish(mut self, table: &mut Table) {
        self.active = false;
        table.finish_in_flight();
    }
}

impl Drop for InFlight<'_> {
    fn drop(&mut self) {
        if self.active {
            self.table.lock().finish_in_flight();
        }
    }
}

impl Table {
    fn finish_in_flight(&mut self) {
        self.in_flight = self.in_flight.saturating_sub(1);

        if self.in_flight == 0 {
            self.early.clear();
        }
    }

    fn record_or_buffer(
        &mut self,
        from: Option<String>,
        server: u32,
        event: EarlyEvent,
    ) -> zbus::Result<Option<Triggered>> {
        let Some(at) = self
            .shown
            .iter()
            .position(|shown| shown.server == server && shown.service == from)
        else {
            if self.in_flight > 0 {
                if self.early.len() >= MOST_EARLY {
                    self.early.pop_front();
                }

                self.early.push_back(Early {
                    from,
                    server,
                    event,
                });
            }

            return Ok(None);
        };

        apply_event(&mut self.shown, at, event)
    }

    fn take_early(&mut self, service: Option<&str>, server: u32) -> Vec<Triggered> {
        let mut kept = VecDeque::with_capacity(self.early.len());
        let mut matched = Vec::new();

        for entry in self.early.drain(..) {
            if entry.server == server && entry.from.as_deref() == service {
                matched.push(entry.event);
            } else {
                kept.push_back(entry);
            }
        }

        self.early = kept;

        let mut triggered = Vec::new();

        for event in matched {
            let Some(at) = self
                .shown
                .iter()
                .position(|shown| shown.server == server && shown.service.as_deref() == service)
            else {
                break;
            };

            if let Ok(Some(action)) = apply_event(&mut self.shown, at, event) {
                triggered.push(action);
            }
        }

        triggered
    }

    fn take_matching(&mut self, app_id: &str, id: &str) -> Option<Shown> {
        self.shown
            .iter()
            .position(|shown| shown.app_id == app_id && shown.id == id)
            .map(|at| self.shown.remove(at))
    }

    fn take_over_limit(&mut self, app_id: &str) -> Option<Shown> {
        let of_the_app = self
            .shown
            .iter()
            .filter(|shown| shown.app_id == app_id)
            .count();
        let oldest_of_the_app = (of_the_app > MOST_OF_ONE)
            .then(|| self.shown.iter().position(|shown| shown.app_id == app_id))
            .flatten();
        let over = oldest_of_the_app.or_else(|| (self.shown.len() > MOST).then_some(0));

        over.map(|at| self.shown.remove(at))
    }
}

fn apply_event(
    shown: &mut Vec<Shown>,
    at: usize,
    event: EarlyEvent,
) -> zbus::Result<Option<Triggered>> {
    match event {
        EarlyEvent::Token(token) => {
            shown[at].token = Some(token);
            Ok(None)
        }

        EarlyEvent::Action(key) => Ok(triggered_for(&mut shown[at], &key, None)?),
        EarlyEvent::Reply(said) => Ok(triggered_for(&mut shown[at], REPLY, Some(said))?),

        EarlyEvent::Closed => {
            shown.remove(at);
            Ok(None)
        }
    }
}

fn triggered_for(
    shown: &mut Shown,
    key: &str,
    response: Option<String>,
) -> zbus::Result<Option<Triggered>> {
    let token = shown.token.take();
    let Some(press) = shown.presses.get(key) else {
        return Ok(None);
    };
    let target = press
        .target
        .as_ref()
        .map(|target| target.try_clone())
        .transpose()?;

    Ok(Some(match &press.action {
        None => Triggered::Open {
            app_id: shown.app_id.clone(),
            token,
        },

        Some(action) => match action.strip_prefix(PROGRAMS_OWN) {
            Some(own) => Triggered::Activate {
                app_id: shown.app_id.clone(),
                action: own.to_owned(),
                target,
                response,
                token,
            },

            None => Triggered::Signal {
                caller: shown.caller.clone(),
                app_id: shown.app_id.clone(),
                id: shown.id.clone(),
                action: action.clone(),
                target,
                response,
                token,
            },
        },
    }))
}

impl Triggered {
    async fn run(self, posted: &Arc<Posted>, bus: &Connection) -> zbus::Result<()> {
        match self {
            Self::Open { app_id, token } => {
                posted.opens(bus, app_id, platform_data(token));
            }

            Self::Activate {
                app_id,
                action,
                target,
                response,
                token,
            } => {
                let parameter: Vec<Variant<'_>> = target
                    .map(Variant::from)
                    .into_iter()
                    .chain(response.map(Variant::from))
                    .collect();

                activates(bus, &app_id, &action, parameter, platform_data(token));
            }

            Self::Signal {
                caller,
                app_id,
                id,
                action,
                target,
                response,
                token,
            } => {
                let parameter: Vec<Variant<'_>> = target
                    .map(Variant::from)
                    .into_iter()
                    .chain([Variant::from(platform_data(token))])
                    .chain(response.map(Variant::from))
                    .collect();

                bus.emit_signal(
                    caller.as_deref(),
                    crate::service::PLACE,
                    INTERFACE,
                    "ActionInvoked",
                    &(&app_id, &id, &action, parameter),
                )
                .await?;
            }
        }

        Ok(())
    }
}

impl Posted {
    pub fn raising_windows() -> Arc<Self> {
        Self::new(brought_up)
    }

    pub fn new(raises: impl Fn(&str) + Send + Sync + 'static) -> Arc<Self> {
        Arc::new(Self {
            table: Mutex::default(),
            raises: Box::new(raises),
        })
    }

    async fn turn(&self, app_id: &str, most_waiting: usize) -> Option<WaitingSlot<'_>> {
        let lock = {
            let mut table = self.table.lock();

            if let Some(gate) = table.gates.get_mut(app_id) {
                if gate.waiting >= most_waiting {
                    return None;
                }

                gate.waiting += 1;
                Arc::clone(&gate.lock)
            } else {
                if table.gates.len() >= MOST_APPS {
                    return None;
                }

                let lock = Arc::new(smol::lock::Mutex::new(()));

                table.gates.insert(
                    app_id.to_owned(),
                    Gate {
                        lock: Arc::clone(&lock),
                        waiting: 1,
                    },
                );
                lock
            }
        };
        let mut slot = WaitingSlot {
            table: &self.table,
            app_id: app_id.to_owned(),
            guard: None,
        };

        slot.guard = Some(lock.lock_arc().await);
        Some(slot)
    }

    async fn post(
        self: &Arc<Self>,
        bus: &Connection,
        (app_id, id): (String, String),
        caller: Option<String>,
        notification: Options,
    ) -> std::result::Result<(), Unsent> {
        let _turn = self
            .turn(&app_id, MOST_WAITING_OF_ONE)
            .await
            .ok_or(Unsent::TooManyPending)?;

        let program = app_id.clone();
        let wanted = smol::unblock(move || Wanted::read(&program, &notification)).await;

        let before = self.table.lock().take_matching(&app_id, &id);
        let replaced = match before {
            Some(before) if wanted.is_shown_as_new => {
                close(bus, &before).await;
                None
            }

            before => before,
        };

        let in_flight = InFlight::begin(&self.table);
        let (server, service) = match &replaced {
            Some(before) => {
                let kept = notify(bus, before.service.as_deref(), before.server, &wanted).await;

                match kept {
                    Ok(made) => made,
                    Err(_) => notify(bus, Some(SERVICE), 0, &wanted).await?,
                }
            }

            None => notify(bus, Some(SERVICE), 0, &wanted).await?,
        };

        let (triggered, over) = {
            let mut table = self.table.lock();

            table.shown.push(Shown {
                app_id: app_id.clone(),
                id,
                server,
                service: service.clone(),
                caller,
                presses: wanted.presses,
                token: None,
            });

            let triggered = table.take_early(service.as_deref(), server);

            in_flight.finish(&mut table);

            let over = table.take_over_limit(&app_id);

            (triggered, over)
        };

        if let Some(over) = over {
            close(bus, &over).await;
        }

        for action in triggered {
            let _ = action.run(self, bus).await;
        }

        Ok(())
    }

    async fn withdraw(&self, bus: &Connection, app_id: &str, id: &str) {
        let Some(_turn) = self.turn(app_id, MOST_WAITING_OF_ONE * 2).await else {
            return;
        };
        let gone = self.table.lock().take_matching(app_id, id);

        if let Some(gone) = gone {
            close(bus, &gone).await;
        }
    }

    async fn hears(self: &Arc<Self>, bus: &Connection, message: &Message) -> zbus::Result<()> {
        let header = message.header();
        let from = header.sender().map(ToString::to_string);
        let member = header.member().map_or("", |member| member.as_str());

        let (server, event) = match member {
            "ActivationToken" => {
                let (server, token) = message.body().deserialize::<(u32, String)>()?;

                (server, EarlyEvent::Token(token))
            }

            "ActionInvoked" => {
                let (server, key) = message.body().deserialize::<(u32, String)>()?;

                (server, EarlyEvent::Action(key))
            }

            "NotificationReplied" => {
                let (server, said) = message.body().deserialize::<(u32, String)>()?;

                (server, EarlyEvent::Reply(said))
            }

            "NotificationClosed" => {
                let (server, _) = message.body().deserialize::<(u32, u32)>()?;

                (server, EarlyEvent::Closed)
            }

            _ => return Ok(()),
        };

        let triggered = self.table.lock().record_or_buffer(from, server, event)?;

        if let Some(triggered) = triggered {
            triggered.run(self, bus).await?;
        }

        Ok(())
    }

    fn opens(
        self: &Arc<Self>,
        bus: &Connection,
        app_id: String,
        data: HashMap<&'static str, Variant<'static>>,
    ) {
        if !vde_programs::is_an_app_id(&app_id) {
            return;
        }

        let (posted, bus) = (Arc::clone(self), bus.clone());

        smol::spawn(async move {
            let opened = bus
                .call_method(
                    Some(app_id.as_str()),
                    place_of(&app_id).as_str(),
                    Some(APPLICATION),
                    "Activate",
                    &(data,),
                )
                .await;

            if opened.is_err() {
                smol::unblock(move || (posted.raises)(&app_id)).await;
            }
        })
        .detach();
    }
}

#[interface(name = "org.freedesktop.impl.portal.Notification")]
impl Notification {
    async fn add_notification(
        &self,
        app_id: String,
        id: String,
        notification: Options,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] bus: &Connection,
    ) -> zbus::fdo::Result<()> {
        if !is_the_portal(bus, &header).await {
            return Err(zbus::fdo::Error::AccessDenied(
                "only the portal may post notifications".to_owned(),
            ));
        }

        if app_id.len() > LONGEST_ID || id.len() > LONGEST_ID {
            return Err(zbus::fdo::Error::InvalidArgs(
                "the name of a notification is too long".to_owned(),
            ));
        }

        let caller = header.sender().map(ToString::to_string);

        self.0
            .post(bus, (app_id, id), caller, notification)
            .await
            .map_err(|error| match error {
                Unsent::TooManyPending => zbus::fdo::Error::LimitsExceeded(error.to_string()),
                Unsent::NotReached(_) => zbus::fdo::Error::Failed(error.to_string()),
            })
    }

    async fn remove_notification(
        &self,
        app_id: &str,
        id: &str,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] bus: &Connection,
    ) {
        if !is_the_portal(bus, &header).await {
            return;
        }

        self.0.withdraw(bus, app_id, id).await;
    }

    #[zbus(property)]
    fn supported_options(&self) -> HashMap<&'static str, Variant<'static>> {
        HashMap::from([
            ("category", Variant::from(vec!["im.received"])),
            ("button-purpose", Variant::from(vec!["im.reply-with-text"])),
        ])
    }

    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        2
    }
}

impl Wanted {
    fn read(app_id: &str, told: &Options) -> Self {
        const LONGEST_SUMMARY: usize = 1024;
        const LONGEST_BODY: usize = 4096;

        let text = |name: &str, longest| said(told, name).map(|text| cut(text, longest));
        let flags: Vec<String> = value(told, "display-hint")
            .and_then(|value| Vec::<String>::try_from(value).ok())
            .unwrap_or_default();
        let is_flagged = |flag: &str| flags.iter().any(|known| known == flag);

        let entry = (!app_id.is_empty())
            .then(|| {
                let entries = vde_programs::all();

                vde_programs::of_a_window(&entries, app_id).cloned()
            })
            .flatten();
        let mut wanted = Self {
            name: entry
                .as_ref()
                .map_or_else(|| app_id.to_owned(), |entry| entry.name.clone()),
            icon: entry
                .and_then(|entry| entry.icon)
                .unwrap_or_else(|| app_id.to_owned()),
            summary: text("title", LONGEST_SUMMARY).unwrap_or_default(),
            body: text("markup-body", LONGEST_BODY)
                .or_else(|| text("body", LONGEST_BODY).map(|body| escaped(&body)))
                .unwrap_or_default(),
            is_persistent: is_flagged("persistent"),
            is_shown_as_new: is_flagged("show-as-new"),
            ..Self::default()
        };

        wanted.takes_the_actions(told);
        wanted.takes_the_icon(told);
        wanted.takes_the_sound(told);

        let urgency: u8 = match text("priority", LONGEST_ID).as_deref() {
            Some("low") => 0,
            Some("urgent") => 2,
            _ => 1,
        };

        wanted.hint("urgency", Variant::from(urgency));

        if !app_id.is_empty() {
            wanted.hint("desktop-entry", Variant::from(app_id.to_owned()));
        }

        if let Some(category) = text("category", LONGEST_ID) {
            wanted.hint("category", Variant::from(category));
        }

        if is_flagged("transient") {
            wanted.hint("transient", Variant::from(true));
        }

        if is_flagged("tray") {
            wanted.hint("x-vde-tray", Variant::from(true));
        }

        if wanted.is_persistent {
            wanted.hint("resident", Variant::from(true));
        }

        wanted
    }

    fn hint(&mut self, name: &'static str, value: Variant<'_>) {
        if let Ok(value) = OwnedVariant::try_from(value) {
            self.hints.insert(name, value);
        }
    }

    fn takes_the_actions(&mut self, told: &Options) {
        const MOST_BUTTONS: usize = 7;
        const LONGEST_LABEL: usize = 64;

        let default = said(told, "default-action").filter(|action| action.len() <= LONGEST_ID);
        let target = default
            .is_some()
            .then(|| value(told, "default-action-target").and_then(bounded))
            .flatten();

        self.press(
            DEFAULT.to_owned(),
            String::new(),
            Press {
                action: default,
                target,
            },
        );

        let buttons: Vec<Options> = value(told, "buttons")
            .and_then(|value| Vec::<Options>::try_from(value).ok())
            .unwrap_or_default();

        for (at, button) in buttons.iter().take(MOST_BUTTONS).enumerate() {
            let Some(action) = said(button, "action").filter(|action| action.len() <= LONGEST_ID)
            else {
                continue;
            };
            let label = said(button, "label").map(|label| cut(label, LONGEST_LABEL));
            let press = Press {
                action: Some(action),
                target: value(button, "target").and_then(bounded),
            };

            match (said(button, "purpose").as_deref(), label) {
                (Some("im.reply-with-text"), label) => {
                    self.press(REPLY.to_owned(), label.unwrap_or_default(), press);
                }

                (Some("system.custom-alert"), _) | (_, None) => {}
                (_, Some(label)) => self.press(format!("button-{at}"), label, press),
            }
        }
    }

    fn press(&mut self, key: String, label: String, press: Press) {
        self.actions.extend([key.clone(), label]);
        self.presses.insert(key, press);
    }

    fn takes_the_icon(&mut self, told: &Options) {
        let Some(icon) = value(told, "icon") else {
            return;
        };

        let (kind, inside) = match icon {
            Variant::Str(name) => (
                "themed".to_owned(),
                Variant::from(vec![name.as_str().to_owned()]),
            ),
            icon => match pair_of(&icon) {
                Some(pair) => pair,
                None => return,
            },
        };

        match (kind.as_str(), inside) {
            ("themed", names) => {
                let names = Vec::<String>::try_from(names).unwrap_or_default();
                let name = names.into_iter().find(|name| {
                    !name.is_empty() && name.len() <= LONGEST_ID && !name.contains('/')
                });

                if let Some(name) = name {
                    self.hint("image-path", Variant::from(name));
                }
            }

            ("bytes" | "file-descriptor", held) => {
                let bytes = match held {
                    Variant::Fd(fd) => read_from(&fd),
                    held => Vec::<u8>::try_from(held).ok(),
                };

                if let Some(bytes) = bytes.filter(|bytes| bytes.len() as u64 <= LARGEST_FILE) {
                    self.hint("x-vde-image-bytes", Variant::from(bytes));
                }
            }

            _ => {}
        }
    }

    fn takes_the_sound(&mut self, told: &Options) {
        const USUAL: &str = "message";

        let Some(sound) = value(told, "sound") else {
            return;
        };

        match sound {
            Variant::Str(said) if said.as_str() == "default" => {
                self.hint("sound-name", Variant::from(USUAL));
            }

            Variant::Str(said) if said.as_str() == "silent" => {
                self.hint("suppress-sound", Variant::from(true));
            }

            sound => {
                let Some((kind, inside)) = pair_of(&sound) else {
                    return;
                };

                let bytes = match inside {
                    Variant::Fd(fd) if kind == "file-descriptor" => read_from(&fd),
                    _ => None,
                };

                if let Some(bytes) = bytes {
                    self.hint("x-vde-sound-bytes", Variant::from(bytes));
                }
            }
        }
    }
}

fn brought_up(program: &str) {
    let windows = match vde_wayland::open_windows_now() {
        Ok(windows) => windows,

        Err(error) => {
            eprintln!("vde-portal: the windows are not known: {error}");
            return;
        }
    };
    let entries = vde_programs::all();

    let wanted = windows
        .iter()
        .filter(|window| vde_programs::is_the_window_of(&entries, &window.app_id, program))
        .max_by_key(|window| window.asks_to_be_seen);

    if let Some(window) = wanted {
        window.activate_and_wait();
    }
}

pub fn listens(bus: &Connection, posted: &Arc<Posted>) -> Result<()> {
    let (posted, answering) = (Arc::clone(posted), bus.clone());

    listens_to_notices(bus, move |message| {
        if let Err(error) = block_on(posted.hears(&answering, message)) {
            eprintln!("vde-portal: a program was not told of its notification: {error}");
        }
    })
}

pub fn listens_to_notices(
    bus: &Connection,
    hears: impl FnMut(&Message) + Send + 'static,
) -> Result<()> {
    let rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .interface(SERVICE)
        .path(SERVICE_AT)
        .build();

    hears_signals(bus, rule, hears)
}

pub fn hears_signals(
    bus: &Connection,
    rule: zbus::Result<MatchRule>,
    mut hears: impl FnMut(&Message) + Send + 'static,
) -> Result<()> {
    let not_offered = |source| crate::error::Error::NotOffered {
        source: Box::new(source),
    };
    let rule = rule.map_err(not_offered)?;

    let mut heard =
        block_on(MessageStream::for_match_rule(rule, bus, None)).map_err(not_offered)?;
    let (hands_over, handed) = channel();

    thread::spawn(move || {
        block_on(async {
            while let Some(message) =
                poll_fn(|context| Pin::new(&mut heard).poll_next(context)).await
            {
                if let Ok(message) = message
                    && hands_over.send(message).is_err()
                {
                    return;
                }
            }
        });
    });
    thread::spawn(move || {
        for message in handed {
            hears(&message);
        }
    });
    Ok(())
}

async fn notify(
    bus: &Connection,
    service: Option<&str>,
    replaces: u32,
    wanted: &Wanted,
) -> std::result::Result<(u32, Option<String>), Box<zbus::Error>> {
    const AS_USUAL: i32 = -1;

    let lasts = if wanted.is_persistent { 0 } else { AS_USUAL };
    let said = (
        &wanted.name,
        replaces,
        &wanted.icon,
        &wanted.summary,
        &wanted.body,
        &wanted.actions,
        &wanted.hints,
        lasts,
    );
    let reply = bus
        .call_method(service, SERVICE_AT, Some(SERVICE), "Notify", &said)
        .await?;

    Ok(posted(&reply)?)
}

pub fn posted(reply: &Message) -> zbus::Result<(u32, Option<String>)> {
    let service = reply.header().sender().map(ToString::to_string);

    Ok((reply.body().deserialize()?, service))
}

async fn close(bus: &Connection, shown: &Shown) {
    let closed = bus
        .call_method(
            shown.service.as_deref(),
            SERVICE_AT,
            Some(SERVICE),
            "CloseNotification",
            &shown.server,
        )
        .await;

    if let Err(error) = closed {
        eprintln!("vde-portal: a notification was not taken back: {error}");
    }
}

fn activates(
    bus: &Connection,
    app_id: &str,
    action: &str,
    parameter: Vec<Variant<'_>>,
    data: HashMap<&'static str, Variant<'static>>,
) {
    if !vde_programs::is_an_app_id(app_id) {
        return;
    }

    let message = Message::method_call(place_of(app_id).as_str(), "ActivateAction")
        .destination(app_id)
        .interface(APPLICATION)
        .build(&(action, parameter, data));
    let bus = bus.clone();

    smol::spawn(async move {
        let sent = match message {
            Ok(message) => bus.send(&message).await,
            Err(error) => Err(error),
        };

        if let Err(error) = sent {
            eprintln!("vde-portal: a program was not told of its notification: {error}");
        }
    })
    .detach();
}

fn platform_data(token: Option<String>) -> HashMap<&'static str, Variant<'static>> {
    token
        .into_iter()
        .flat_map(|token| {
            [
                ("activation-token", Variant::from(token.clone())),
                ("desktop-startup-id", Variant::from(token)),
            ]
        })
        .collect()
}

fn place_of(app_id: &str) -> String {
    format!("/{}", app_id.replace('.', "/").replace('-', "_"))
}

fn value(options: &Options, name: &str) -> Option<Variant<'static>> {
    options
        .get(name)
        .and_then(|value| value.try_clone().ok())
        .map(Variant::from)
}

fn pair_of(value: &Variant<'_>) -> Option<(String, Variant<'static>)> {
    let Variant::Structure(pair) = value else {
        return None;
    };
    let [Variant::Str(kind), inside] = pair.fields() else {
        return None;
    };
    let inside = match inside {
        Variant::Variant(inner) => inner,
        inside => inside,
    };
    let inside = inside.try_clone().ok()?.try_into_owned().ok()?;

    Some((kind.as_str().to_owned(), inside.into()))
}

fn said(options: &Options, name: &str) -> Option<String> {
    crate::files::said::<String>(options, name)
}

fn bounded(target: Variant<'_>) -> Option<OwnedVariant> {
    const LARGEST_TARGET: usize = 16 << 10;

    let size = serialized_size(Context::new(LE, 0), &target).ok()?;

    (size.num_fds() == 0 && *size <= LARGEST_TARGET)
        .then(|| OwnedVariant::try_from(target).ok())
        .flatten()
}

fn cut(mut text: String, longest: usize) -> String {
    if let Some((end, _)) = text.char_indices().nth(longest) {
        text.truncate(end);
    }

    text
}

fn escaped(body: &str) -> String {
    body.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn read_from(fd: &impl AsFd) -> Option<Vec<u8>> {
    let mut file = File::from(fd.as_fd().try_clone_to_owned().ok()?);

    if !file.metadata().ok()?.is_file() {
        return None;
    }

    let mut bytes = Vec::new();

    file.rewind().ok()?;
    file.take(LARGEST_FILE + 1).read_to_end(&mut bytes).ok()?;

    (bytes.len() as u64 <= LARGEST_FILE).then_some(bytes)
}

#[cfg(test)]
mod tests {
    use std::{
        collections::HashMap,
        env, fs,
        future::poll_fn,
        io::{Seek, SeekFrom},
        os::unix::net::UnixStream,
        pin::Pin,
        process,
        sync::{
            Arc,
            atomic::{AtomicU32, Ordering},
            mpsc::{Receiver, Sender, channel},
        },
        thread,
        time::{Duration, Instant},
    };

    use futures_core::Stream;
    use parking_lot::{Condvar, Mutex};
    use zbus::{
        Connection, Fd, Guid, Message, MessageStream, OwnedVariant, Variant, block_on,
        connection::Builder, export::serde::Serialize, interface, message::Type, wire::DynamicType,
    };

    use super::{INTERFACE, Notification, Posted, SERVICE, SERVICE_AT, bounded, listens, place_of};
    use crate::{service::PLACE, strangers};

    const PATIENCE: Duration = Duration::from_secs(5);
    const APP: &str = "org.example.Mail";

    type Told = HashMap<&'static str, Variant<'static>>;
    type Data = HashMap<String, OwnedVariant>;

    #[derive(Debug)]
    struct Shown {
        name: String,
        replaces: u32,
        icon: String,
        summary: String,
        body: String,
        actions: Vec<String>,
        hints: Data,
        lasts: i32,
    }

    #[derive(Debug)]
    enum Asked {
        Notify(Box<Shown>),
        Close(u32),
        Activate(Data),
        ActivateAction(String, Vec<OwnedVariant>, Data),
    }

    struct Service {
        asks: Sender<Asked>,
        last: AtomicU32,
        held: Option<Held>,
    }

    #[derive(Clone)]
    struct Held {
        app: String,
        entered: Arc<(Mutex<bool>, Condvar)>,
        released: Arc<(Mutex<bool>, Condvar)>,
    }

    struct Application(Sender<Asked>);

    struct Desk {
        client: Connection,
        asked: Receiver<Asked>,
        raised: Receiver<String>,
        posted: Arc<Posted>,
        _server: Connection,
    }

    #[interface(name = "org.freedesktop.Notifications")]
    impl Service {
        #[allow(clippy::too_many_arguments)]
        async fn notify(
            &self,
            name: String,
            replaces: u32,
            icon: String,
            summary: String,
            body: String,
            actions: Vec<String>,
            hints: Data,
            lasts: i32,
        ) -> u32 {
            if let Some(held) = self.held.as_ref().filter(|held| held.app == name) {
                let held = held.clone();

                smol::unblock(move || {
                    {
                        let (lock, arrived) = &*held.entered;

                        *lock.lock() = true;
                        arrived.notify_all();
                    }

                    let (lock, released) = &*held.released;
                    let mut open = lock.lock();

                    while !*open {
                        released.wait(&mut open);
                    }
                })
                .await;
            }

            let shown = Shown {
                name,
                replaces,
                icon,
                summary,
                body,
                actions,
                hints,
                lasts,
            };

            self.asks.send(Asked::Notify(Box::new(shown))).unwrap();

            if replaces == 0 {
                self.last.fetch_add(1, Ordering::Relaxed) + 1
            } else {
                replaces
            }
        }

        fn close_notification(&self, id: u32) {
            self.asks.send(Asked::Close(id)).unwrap();
        }
    }

    #[interface(name = "org.freedesktop.Application")]
    impl Application {
        fn activate(&self, data: Data) {
            self.0.send(Asked::Activate(data)).unwrap();
        }

        fn activate_action(&self, action: String, parameter: Vec<OwnedVariant>, data: Data) {
            self.0
                .send(Asked::ActivateAction(action, parameter, data))
                .unwrap();
        }
    }

    impl Desk {
        fn reached() -> Self {
            Self::reached_with(None)
        }

        fn reached_with(held: Option<Held>) -> Self {
            let (ours, theirs) = UnixStream::pair().unwrap();
            let (raises, raised) = channel();
            let (asks, asked) = channel();
            let posted = Posted::new(move |program: &str| {
                raises.send(program.to_owned()).unwrap();
            });
            let served_posted = Arc::clone(&posted);

            let server = thread::spawn(move || {
                let builder = Builder::unix_stream(theirs)
                    .server(Guid::generate())
                    .p2p()
                    .serve_at(PLACE, Notification(Arc::clone(&served_posted)));
                let bus = block_on(builder.build()).unwrap();

                listens(&bus, &served_posted).unwrap();
                bus
            });
            let service = Service {
                asks: asks.clone(),
                last: AtomicU32::new(0),
                held,
            };
            let client = Builder::unix_stream(ours)
                .p2p()
                .serve_at(SERVICE_AT, service)
                .serve_at(place_of(APP), Application(asks));
            let client = block_on(client.build()).unwrap();

            Self {
                client,
                asked,
                raised,
                posted,
                _server: server.join().unwrap(),
            }
        }

        fn call(&self, method: &str, said: &(impl Serialize + DynamicType)) {
            let called =
                self.client
                    .call_method(None::<&str>, PLACE, Some(INTERFACE), method, said);

            block_on(called).unwrap();
        }

        fn add(&self, app_id: &str, id: &str, told: &Told) -> Shown {
            self.call("AddNotification", &(app_id, id, told));

            self.shown()
        }

        fn shown(&self) -> Shown {
            match self.asked.recv_timeout(PATIENCE).unwrap() {
                Asked::Notify(shown) => *shown,
                other => panic!("{other:?}"),
            }
        }

        fn closed(&self) -> u32 {
            match self.asked.recv_timeout(PATIENCE).unwrap() {
                Asked::Close(id) => id,
                other => panic!("{other:?}"),
            }
        }

        fn service_says(&self, member: &str, body: &(impl Serialize + DynamicType)) {
            let said = self
                .client
                .emit_signal(None::<&str>, SERVICE_AT, SERVICE, member, body);

            block_on(said).unwrap();
        }

        fn told(&self) -> Receiver<Message> {
            let (hears, heard) = channel();
            let mut stream = MessageStream::from(&self.client);

            thread::spawn(move || {
                while let Some(Ok(message)) =
                    block_on(poll_fn(|context| Pin::new(&mut stream).poll_next(context)))
                {
                    let header = message.header();
                    let is_ours = message.message_type() == Type::Signal
                        && header.interface().is_some_and(|name| name == INTERFACE);

                    if is_ours && hears.send(message).is_err() {
                        return;
                    }
                }
            });

            heard
        }
    }

    fn button(action: &str, label: &str, more: &[(&'static str, Variant<'static>)]) -> Told {
        let said = [("action", action), ("label", label)]
            .into_iter()
            .filter(|(_, said)| !said.is_empty())
            .map(|(name, said)| (name, Variant::from(said.to_owned())));

        said.chain(
            more.iter()
                .map(|(name, value)| (*name, value.try_clone().unwrap())),
        )
        .collect()
    }

    fn text(value: &OwnedVariant) -> String {
        String::try_from(value.try_clone().unwrap()).unwrap()
    }

    fn buttons() -> Variant<'static> {
        Variant::from(vec![
            button(
                "app.archive",
                "Archive",
                &[("target", Variant::from("inbox"))],
            ),
            button("mark", "Mark read", &[]),
            button(
                "answer",
                "Answer",
                &[("purpose", Variant::from("im.reply-with-text"))],
            ),
            button("unnamed", "", &[]),
            button(
                "alert",
                "",
                &[("purpose", Variant::from("system.custom-alert"))],
            ),
        ])
    }

    #[test]
    fn a_notification_of_a_sandbox_is_shown_by_our_service_replaced_and_taken_back() {
        let desk = Desk::reached();
        let told = Told::from([
            ("title", Variant::from("New mail")),
            ("body", Variant::from("1 < 2 & <b>")),
            ("priority", Variant::from("urgent")),
            ("sound", Variant::from("default")),
            ("category", Variant::from("im.received")),
            (
                "icon",
                Variant::from(("themed", Variant::from(vec!["mail-unread", "mail"]))),
            ),
            ("buttons", buttons()),
        ]);

        let shown = desk.add(APP, "new", &told);
        let hint = |name: &str| shown.hints.get(name).map(text);

        assert_eq!(shown.name, APP);
        assert_eq!(shown.replaces, 0);
        assert_eq!(shown.icon, APP);
        assert_eq!(shown.summary, "New mail");
        assert_eq!(shown.body, "1 &lt; 2 &amp; &lt;b&gt;");
        assert_eq!(shown.lasts, -1);
        assert_eq!(
            shown.actions,
            [
                "default",
                "",
                "button-0",
                "Archive",
                "button-1",
                "Mark read",
                "inline-reply",
                "Answer",
            ]
        );
        assert_eq!(hint("desktop-entry").as_deref(), Some(APP));
        assert_eq!(hint("image-path").as_deref(), Some("mail-unread"));
        assert_eq!(hint("sound-name").as_deref(), Some("message"));
        assert_eq!(hint("category").as_deref(), Some("im.received"));
        assert_eq!(
            u8::try_from(shown.hints["urgency"].try_clone().unwrap()).unwrap(),
            2
        );

        let quiet = Told::from([
            ("markup-body", Variant::from("<b>bold</b>")),
            ("sound", Variant::from("silent")),
            (
                "display-hint",
                Variant::from(vec!["persistent", "transient", "tray"]),
            ),
        ]);
        let again = desk.add(APP, "new", &quiet);

        assert_eq!(again.replaces, 1);
        assert_eq!(again.body, "<b>bold</b>");
        assert_eq!(again.lasts, 0);

        for hint in ["suppress-sound", "resident", "transient", "x-vde-tray"] {
            assert!(again.hints.contains_key(hint), "{hint}");
        }

        desk.call("RemoveNotification", &("org.example.Other", "new"));
        desk.call("RemoveNotification", &(APP, "new"));

        assert_eq!(desk.closed(), 1);

        desk.call("RemoveNotification", &(APP, "new"));

        assert!(desk.asked.try_recv().is_err());
    }

    #[test]
    fn pictures_and_sounds_handed_over_as_files_are_read_up_to_their_bound() {
        let desk = Desk::reached();
        let folder = env::temp_dir().join(format!("vde-portal-files-{}", process::id()));

        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("picture"), "picture").unwrap();
        fs::write(folder.join("sound"), "sound").unwrap();
        fs::write(folder.join("large"), vec![0; (4 << 20) + 1]).unwrap();

        let held = |name: &str| {
            let file = fs::File::open(folder.join(name)).unwrap();
            let fd = Fd::from(std::os::fd::OwnedFd::from(file));

            Variant::from(("file-descriptor", Variant::from(fd)))
        };
        let bytes = |shown: &Shown, hint: &str| {
            shown
                .hints
                .get(hint)
                .map(|value| Vec::<u8>::try_from(value.try_clone().unwrap()).unwrap())
        };
        let shown = desk.add(
            APP,
            "files",
            &Told::from([("icon", held("picture")), ("sound", held("sound"))]),
        );

        assert_eq!(
            bytes(&shown, "x-vde-image-bytes").as_deref(),
            Some(b"picture".as_slice())
        );
        assert_eq!(
            bytes(&shown, "x-vde-sound-bytes").as_deref(),
            Some(b"sound".as_slice())
        );

        let shown = desk.add(
            APP,
            "large",
            &Told::from([("icon", held("large")), ("sound", held("large"))]),
        );

        assert!(!shown.hints.contains_key("x-vde-image-bytes"));
        assert!(!shown.hints.contains_key("x-vde-sound-bytes"));

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn each_app_has_its_own_names_and_only_so_many_at_once() {
        let desk = Desk::reached();

        desk.add(APP, "one", &Told::new());

        let other = desk.add("org.example.Other", "one", &Told::new());

        assert_eq!(other.replaces, 0);

        desk.call("RemoveNotification", &("org.example.Other", "one"));

        assert_eq!(desk.closed(), 2);

        for at in 0..31 {
            desk.add(APP, &at.to_string(), &Told::new());
        }

        assert!(desk.asked.try_recv().is_err());

        desk.add(APP, "over", &Told::new());

        assert_eq!(desk.closed(), 1);
    }

    #[test]
    fn what_is_pressed_reaches_the_app_with_a_token_for_coming_to_the_front() {
        let desk = Desk::reached();
        let signals = desk.told();
        let told = Told::from([
            ("default-action", Variant::from("open")),
            ("default-action-target", Variant::from(7_u32)),
            ("buttons", buttons()),
        ]);
        let invoked = || {
            let message = signals.recv_timeout(PATIENCE).unwrap();

            message
                .body()
                .deserialize::<(String, String, String, Vec<OwnedVariant>)>()
                .unwrap()
        };
        let token_in = |data: &OwnedVariant| {
            let data = Data::try_from(data.try_clone().unwrap()).unwrap();

            data.get("activation-token").map(text)
        };

        desk.add(APP, "mail", &told);
        desk.service_says("ActivationToken", &(1_u32, "vde-token"));
        desk.service_says("ActionInvoked", &(1_u32, "default"));

        let (app_id, id, action, parameter) = invoked();

        assert_eq!(
            (app_id.as_str(), id.as_str(), action.as_str()),
            (APP, "mail", "open")
        );
        assert_eq!(u32::try_from(parameter[0].try_clone().unwrap()).unwrap(), 7);
        assert_eq!(token_in(&parameter[1]).as_deref(), Some("vde-token"));

        desk.service_says("NotificationReplied", &(1_u32, "Yes"));

        let (_, _, action, parameter) = invoked();

        assert_eq!(action, "answer");
        assert_eq!(token_in(&parameter[0]), None);
        assert_eq!(text(&parameter[1]), "Yes");

        desk.service_says("ActivationToken", &(1_u32, "next"));
        desk.service_says("ActionInvoked", &(1_u32, "button-0"));

        let Asked::ActivateAction(action, parameter, data) =
            desk.asked.recv_timeout(PATIENCE).unwrap()
        else {
            panic!("an action of the app's own is activated at it");
        };

        assert_eq!(action, "archive");
        assert_eq!(text(&parameter[0]), "inbox");
        assert_eq!(text(&data["activation-token"]), "next");

        desk.service_says("NotificationClosed", &(1_u32, 2_u32));
        desk.service_says("ActionInvoked", &(1_u32, "default"));
        desk.add(APP, "after", &Told::new());

        assert!(signals.try_recv().is_err());
    }

    #[test]
    fn without_an_action_the_app_is_activated_and_its_window_raised_where_it_cannot_be() {
        let desk = Desk::reached();

        desk.add(APP, "mail", &Told::new());
        desk.service_says("ActivationToken", &(1_u32, "vde-token"));
        desk.service_says("ActionInvoked", &(1_u32, "default"));

        let Asked::Activate(data) = desk.asked.recv_timeout(PATIENCE).unwrap() else {
            panic!("the app is activated");
        };

        assert_eq!(text(&data["desktop-startup-id"]), "vde-token");

        desk.add("org.example.Silent", "mail", &Told::new());
        desk.service_says("ActionInvoked", &(2_u32, "default"));

        assert_eq!(
            desk.raised.recv_timeout(PATIENCE).unwrap(),
            "org.example.Silent"
        );
    }

    #[test]
    fn a_target_that_is_too_large_is_left_out() {
        assert!(bounded(Variant::from("small")).is_some());
        assert!(bounded(Variant::from("a".repeat(20_000))).is_none());
        assert_eq!(place_of("org.example-x.App"), "/org/example_x/App");
    }

    #[test]
    fn only_the_portal_posts_and_withdraws_notifications() {
        let desk = Desk::reached();
        let told = Told::new();

        let answer = strangers::asked_by(
            &desk.client,
            ":1.66",
            (PLACE, INTERFACE, "AddNotification"),
            &(APP, "one", &told),
        );

        assert_eq!(answer.message_type(), Type::Error);
        assert!(desk.asked.try_recv().is_err());

        desk.add(APP, "one", &told);

        strangers::asked_by(
            &desk.client,
            ":1.66",
            (PLACE, INTERFACE, "RemoveNotification"),
            &(APP, "one"),
        );

        assert!(desk.asked.try_recv().is_err());

        desk.call("RemoveNotification", &(APP, "one"));

        assert_eq!(desk.closed(), 1);
    }

    #[test]
    fn a_slow_notice_does_not_hold_up_another_apps() {
        let entered = Arc::new((Mutex::new(false), Condvar::new()));
        let released = Arc::new((Mutex::new(false), Condvar::new()));

        let held = Held {
            app: "org.example.Slow".to_owned(),
            entered: Arc::clone(&entered),
            released: Arc::clone(&released),
        };
        let desk = Desk::reached_with(Some(held));
        let slow_client = desk.client.clone();
        let slow = thread::spawn(move || {
            block_on(slow_client.call_method(
                None::<&str>,
                PLACE,
                Some(INTERFACE),
                "AddNotification",
                &("org.example.Slow", "1", Told::new()),
            ))
            .unwrap();
        });

        {
            let (lock, arrived) = &*entered;
            let mut here = lock.lock();

            while !*here {
                assert!(
                    !arrived.wait_for(&mut here, PATIENCE).timed_out(),
                    "slow notice never reached service"
                );
            }
        }

        let fast_client = desk.client.clone();
        let (done, finished) = channel();

        thread::spawn(move || {
            let result = block_on(fast_client.call_method(
                None::<&str>,
                PLACE,
                Some(INTERFACE),
                "AddNotification",
                &("org.example.Fast", "1", Told::new()),
            ));

            let _ = done.send(result.is_ok());
        });

        let fast_ok = finished.recv_timeout(Duration::from_secs(2));

        {
            let (lock, open) = &*released;

            *lock.lock() = true;
            open.notify_all();
        }

        slow.join().unwrap();

        assert_eq!(fast_ok, Ok(true));
    }

    #[test]
    fn what_came_along_is_read_in_the_turn_of_its_app_so_that_no_withdraw_overtakes_it() {
        const UNREAD: u64 = 3;

        let desk = Desk::reached();
        let folder = env::temp_dir().join(format!("vde-portal-turns-{}", process::id()));

        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("picture"), "picture").unwrap();

        let mut picture = fs::File::open(folder.join("picture")).unwrap();

        picture.seek(SeekFrom::Start(UNREAD)).unwrap();

        let sent = Fd::from(std::os::fd::OwnedFd::from(picture.try_clone().unwrap()));
        let turn = block_on(desk.posted.turn(APP, 1)).unwrap();
        let client = desk.client.clone();

        let posting = thread::spawn(move || {
            let icon = Variant::from(("file-descriptor", Variant::from(sent)));

            block_on(client.call_method(
                None::<&str>,
                PLACE,
                Some(INTERFACE),
                "AddNotification",
                &(APP, "picture", Told::from([("icon", icon)])),
            ))
            .unwrap();
        });
        let until = Instant::now() + PATIENCE;

        while desk.posted.table.lock().gates[APP].waiting < 2 {
            assert!(Instant::now() < until);

            thread::sleep(Duration::from_millis(5));
        }

        assert_eq!(picture.stream_position().unwrap(), UNREAD);

        drop(turn);

        assert!(desk.shown().hints.contains_key("x-vde-image-bytes"));

        posting.join().unwrap();
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_withdraw_does_not_overtake_an_in_flight_post_of_the_same_app() {
        let entered = Arc::new((Mutex::new(false), Condvar::new()));
        let released = Arc::new((Mutex::new(false), Condvar::new()));

        let held = Held {
            app: APP.to_owned(),
            entered: Arc::clone(&entered),
            released: Arc::clone(&released),
        };
        let desk = Desk::reached_with(Some(held));
        let post_client = desk.client.clone();
        let posting = thread::spawn(move || {
            block_on(post_client.call_method(
                None::<&str>,
                PLACE,
                Some(INTERFACE),
                "AddNotification",
                &(APP, "ordered", Told::new()),
            ))
            .unwrap();
        });

        {
            let (lock, arrived) = &*entered;
            let mut here = lock.lock();

            while !*here {
                assert!(!arrived.wait_for(&mut here, PATIENCE).timed_out());
            }
        }

        let withdraw_client = desk.client.clone();
        let withdrawing = thread::spawn(move || {
            block_on(withdraw_client.call_method(
                None::<&str>,
                PLACE,
                Some(INTERFACE),
                "RemoveNotification",
                &(APP, "ordered"),
            ))
            .unwrap();
        });

        let until = Instant::now() + PATIENCE;

        while desk
            .posted
            .table
            .lock()
            .gates
            .get(APP)
            .is_none_or(|gate| gate.waiting < 2)
        {
            assert!(Instant::now() < until);

            thread::sleep(Duration::from_millis(5));
        }

        assert!(desk.asked.try_recv().is_err());

        {
            let (lock, open) = &*released;

            *lock.lock() = true;
            open.notify_all();
        }

        posting.join().unwrap();
        withdrawing.join().unwrap();

        assert!(matches!(
            desk.asked.recv_timeout(PATIENCE),
            Ok(Asked::Notify(_))
        ));
        assert!(matches!(
            desk.asked.recv_timeout(PATIENCE),
            Ok(Asked::Close(1))
        ));
    }

    #[test]
    fn one_app_cannot_pile_up_waiting_posts_without_limit() {
        let entered = Arc::new((Mutex::new(false), Condvar::new()));
        let released = Arc::new((Mutex::new(false), Condvar::new()));

        let held = Held {
            app: APP.to_owned(),
            entered: Arc::clone(&entered),
            released: Arc::clone(&released),
        };
        let desk = Desk::reached_with(Some(held));
        let mut waiting = Vec::new();
        let first_client = desk.client.clone();

        waiting.push(thread::spawn(move || {
            block_on(first_client.call_method(
                None::<&str>,
                PLACE,
                Some(INTERFACE),
                "AddNotification",
                &(APP, "0", Told::new()),
            ))
            .is_ok()
        }));

        {
            let (lock, arrived) = &*entered;
            let mut here = lock.lock();

            while !*here {
                assert!(!arrived.wait_for(&mut here, PATIENCE).timed_out());
            }
        }

        for index in 1..super::MOST_WAITING_OF_ONE {
            let client = desk.client.clone();

            waiting.push(thread::spawn(move || {
                block_on(client.call_method(
                    None::<&str>,
                    PLACE,
                    Some(INTERFACE),
                    "AddNotification",
                    &(APP, index.to_string(), Told::new()),
                ))
                .is_ok()
            }));
        }

        let until = Instant::now() + PATIENCE;

        while desk
            .posted
            .table
            .lock()
            .gates
            .get(APP)
            .is_none_or(|gate| gate.waiting < super::MOST_WAITING_OF_ONE)
        {
            assert!(Instant::now() < until);

            thread::sleep(Duration::from_millis(5));
        }

        let overflow = block_on(desk.client.call_method(
            None::<&str>,
            PLACE,
            Some(INTERFACE),
            "AddNotification",
            &(APP, "overflow", Told::new()),
        ));

        assert!(overflow.is_err());

        {
            let (lock, open) = &*released;

            *lock.lock() = true;
            open.notify_all();
        }

        for handle in waiting {
            assert!(handle.join().unwrap());
        }
    }

    #[test]
    fn a_press_and_a_close_arriving_before_a_post_is_recorded_are_not_lost() {
        let mut table = super::Table {
            in_flight: 1,
            ..super::Table::default()
        };

        assert!(
            table
                .record_or_buffer(
                    Some(":1.5".to_owned()),
                    9,
                    super::EarlyEvent::Token("tok".to_owned()),
                )
                .unwrap()
                .is_none()
        );
        assert!(
            table
                .record_or_buffer(
                    Some(":1.5".to_owned()),
                    9,
                    super::EarlyEvent::Action(super::DEFAULT.to_owned()),
                )
                .unwrap()
                .is_none()
        );
        assert!(
            table
                .record_or_buffer(Some(":1.5".to_owned()), 9, super::EarlyEvent::Closed)
                .unwrap()
                .is_none()
        );

        let mut presses = HashMap::new();

        presses.insert(
            super::DEFAULT.to_owned(),
            super::Press {
                action: Some("open".to_owned()),
                target: None,
            },
        );
        table.shown.push(super::Shown {
            app_id: APP.to_owned(),
            id: "early".to_owned(),
            server: 9,
            service: Some(":1.5".to_owned()),
            caller: Some(":1.2".to_owned()),
            presses,
            token: None,
        });

        let triggered = table.take_early(Some(":1.5"), 9);

        table.finish_in_flight();

        assert!(table.shown.is_empty());
        assert!(table.early.is_empty());
        assert_eq!(triggered.len(), 1);
        assert!(matches!(
            &triggered[0],
            super::Triggered::Signal {
                action,
                token: Some(token),
                ..
            } if action == "open" && token == "tok"
        ));
    }
}
