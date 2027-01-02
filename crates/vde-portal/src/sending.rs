use std::{collections::HashMap, os::unix::net::UnixStream, sync::Arc};

use vde_config::{InputCapture as Kept, Settings};
use vde_core::Rect;
use vde_wayland::{AskedElsewhere, Elsewhere, FromElsewhere, SharedClipboard};
use vde_work::{Asked, Sharing};
use zbus::{
    Connection, ObjectPath, ObjectServer, OwnedObjectPath, OwnedVariant, Variant, block_on, fdo,
    interface, message::Header,
};

use crate::{
    asker::is_the_portal,
    controlling::reached_clipboard,
    files::{self, Options, Results},
    remote::{Ending, Stopped},
    sent::{Sent, Told, Zones},
    service::{Answered, PLACE, answered, done_in_turn},
    sharing::{Session, Sessions, VENDOR, name_of},
    words,
};

const CAPABILITIES: u32 = Sharing::KEYBOARD | Sharing::POINTER;
const INTERFACE: &str = "org.freedesktop.impl.portal.InputCapture";
const VERSION: u32 = 2;

#[derive(Debug, Default)]
pub struct Sending {
    program: String,
    sent: Option<Sent>,
    capabilities: u32,
    is_started: bool,
    is_kept: bool,
    is_connected: bool,
}

struct Granted {
    elsewhere: Elsewhere,
    news: Vec<FromElsewhere>,
    capabilities: u32,
    is_kept: bool,
    clipboard: Option<SharedClipboard>,
}

#[derive(Debug, thiserror::Error)]
enum Untaken {
    #[error("nobody could be asked")]
    NotAsked(#[from] std::io::Error),
    #[error("the desktop cannot be reached")]
    Unreached(#[from] vde_wayland::Error),
    #[error("the desktop lets nobody else take its input")]
    TurnedAway,
    #[error("what is taken cannot be relayed")]
    NotRelayed(#[from] Stopped),
}

pub struct InputCapture(pub Arc<Sessions>);

impl Sending {
    pub const fn is_started(&self) -> bool {
        self.is_started
    }

    #[cfg(test)]
    pub fn started() -> Self {
        Self {
            is_started: true,
            ..Self::default()
        }
    }

    fn is_no_longer_allowed(&self, kept: &Kept) -> bool {
        match kept.programs.get(&self.program) {
            Some(may) => !may,
            None => self.is_kept,
        }
    }
}

impl Sessions {
    pub fn settled_who_may_take_the_input(&self, kept: &Kept, bus: &Connection) {
        let refused: Vec<String> = self
            .0
            .lock()
            .iter()
            .filter(|(_, session)| {
                session
                    .sending
                    .as_ref()
                    .is_some_and(|sending| sending.is_no_longer_allowed(kept))
            })
            .map(|(name, _)| name.clone())
            .collect();

        for session in refused {
            self.ends_the_sending(&session, bus);
        }
    }

    fn ends_the_sending(&self, session: &str, bus: &Connection) {
        tells(bus, session, "Disabled", HashMap::new());
        self.closes(session, bus);
    }

    fn starts_sending(&self, session: &str, program: &str) -> bool {
        let mut sessions = self.0.lock();

        let sending = sessions
            .get_mut(session)
            .and_then(|session| session.sending.as_mut())
            .filter(|sending| !sending.is_started);

        match sending {
            Some(sending) => {
                program.clone_into(&mut sending.program);
                sending.is_started = true;
                true
            }

            None => false,
        }
    }

    fn takes_the_input_up(
        self: &Arc<Self>,
        session: String,
        bus: Connection,
        granted: Granted,
    ) -> Result<Option<Results>, Untaken> {
        let Granted {
            elsewhere,
            news,
            capabilities,
            is_kept,
            clipboard,
        } = granted;
        let carried =
            clipboard.and_then(|clipboard| self.carries_the_clipboard(&session, clipboard, &bus));
        let is_carried = carried.is_some();
        let (tells_over, named) = (bus.clone(), session.clone());
        let (sessions, closes_over, closed) = (Arc::clone(self), bus, session.clone());

        let sent = Sent::begins(
            elsewhere,
            news,
            move |told| tells_of(&tells_over, &named, told),
            move |ended| match ended {
                Ok(Ending::LetGoOf) => {}
                Ok(Ending::SpokeItsLast) => sessions.closes(&closed, &closes_over),

                Ok(Ending::EndedByTheDesktop) => {
                    sessions.ends_the_sending(&closed, &closes_over);
                }

                Err(error) => {
                    eprintln!("vde-portal: capturing the input ends: {error}");
                    sessions.ends_the_sending(&closed, &closes_over);
                }
            },
        )?;

        let mut open = self.0.lock();

        let Some(session) = open.get_mut(&session) else {
            return Ok(None);
        };
        let Some(sending) = session.sending.as_mut() else {
            return Ok(None);
        };

        session.clipboard.carries(carried);
        sending.sent = Some(sent);
        sending.capabilities = capabilities;
        sending.is_kept = is_kept;

        Ok(Some(HashMap::from([
            ("capabilities", Variant::from(capabilities)),
            ("clipboard_enabled", Variant::from(is_carried)),
        ])))
    }

    fn is_connected(&self, session: &str) -> bool {
        self.0.lock().get(session).is_some_and(|session| {
            session
                .sending
                .as_ref()
                .is_some_and(|sending| sending.is_connected)
        })
    }

    fn sends<T>(&self, session: &str, does: impl FnOnce(&Sent) -> T) -> Option<T> {
        let sessions = self.0.lock();

        sessions
            .get(session)
            .and_then(|session| session.sending.as_ref()?.sent.as_ref())
            .map(does)
    }

    fn hands_over_the_input(&self, session: &str) -> fdo::Result<UnixStream> {
        let mut sessions = self.0.lock();

        let sending = sessions
            .get_mut(session)
            .and_then(|session| session.sending.as_mut())
            .filter(|sending| !sending.is_connected)
            .ok_or_else(not_allowed)?;
        let sent = sending.sent.as_ref().ok_or_else(not_allowed)?;
        let (ours, theirs) =
            UnixStream::pair().map_err(|error| fdo::Error::Failed(error.to_string()))?;

        sent.speaks_ei(ours, sending.capabilities);
        sending.is_connected = true;
        Ok(theirs)
    }

    async fn starts_asking(
        self: &Arc<Self>,
        server: &ObjectServer,
        bus: &Connection,
        handle: OwnedObjectPath,
        session: String,
        program: String,
        options: &Options,
    ) -> (u32, Results) {
        let capabilities = files::said(options, "capabilities").unwrap_or(0) & CAPABILITIES;
        let lasts: u32 = files::said(options, "persist_mode").unwrap_or_default();

        if capabilities == 0 || !self.starts_sending(&session, &program) {
            return (Answered::Failed as u32, Results::new());
        }

        let wants_the_clipboard = self.wants_the_clipboard(&session);
        let done = done_in_turn(server, handle, move |asked| {
            taken(&program, (capabilities, wants_the_clipboard), asked)
        });
        let done = match done.await {
            Ok(Some(granted)) => {
                let is_kept = granted.is_kept;

                self.takes_the_input_up(session, bus.clone(), granted)
                    .map(|results| results.map(|results| remembered(results, is_kept, lasts)))
            }

            Ok(None) => Ok(None),
            Err(error) => Err(error),
        };

        answered(done)
    }
}

#[interface(name = "org.freedesktop.impl.portal.InputCapture")]
impl InputCapture {
    #[allow(clippy::too_many_arguments)]
    async fn create_session(
        &self,
        handle: OwnedObjectPath,
        session_handle: OwnedObjectPath,
        app_id: String,
        _parent_window: String,
        options: Options,
        #[zbus(object_server)] server: &ObjectServer,
        #[zbus(connection)] bus: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) -> (u32, Results) {
        if !is_the_portal(bus, &header).await {
            return (Answered::Failed as u32, Results::new());
        }

        let session = session_handle.to_string();
        let (response, _) = self.0.opens(server, session_handle, opened()).await;

        if response != Answered::Chosen as u32 {
            return (response, Results::new());
        }

        let (response, mut results) = self
            .0
            .starts_asking(server, bus, handle, session.clone(), app_id, &options)
            .await;

        if response == Answered::Chosen as u32 {
            results.insert("session_id", Variant::from(session));
        } else {
            self.0.closes(&session, bus);
        }

        (response, results)
    }

    async fn create_session2(
        &self,
        session_handle: OwnedObjectPath,
        _app_id: String,
        _options: Options,
        #[zbus(object_server)] server: &ObjectServer,
        #[zbus(connection)] bus: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) -> fdo::Result<Results> {
        only_the_portal(bus, &header).await?;

        let (response, _) = self.0.opens(server, session_handle, opened()).await;

        if response == Answered::Chosen as u32 {
            Ok(Results::new())
        } else {
            Err(not_allowed())
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn start(
        &self,
        handle: OwnedObjectPath,
        session_handle: OwnedObjectPath,
        app_id: String,
        _parent_window: String,
        options: Options,
        #[zbus(object_server)] server: &ObjectServer,
        #[zbus(connection)] bus: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) -> (u32, Results) {
        if !is_the_portal(bus, &header).await {
            return (Answered::Failed as u32, Results::new());
        }

        self.0
            .starts_asking(
                server,
                bus,
                handle,
                session_handle.to_string(),
                app_id,
                &options,
            )
            .await
    }

    async fn get_zones(
        &self,
        _handle: OwnedObjectPath,
        session_handle: OwnedObjectPath,
        _app_id: String,
        _options: Options,
        #[zbus(connection)] bus: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) -> (u32, Results) {
        let zones = if is_the_portal(bus, &header).await {
            self.0.sends(session_handle.as_str(), Sent::zones)
        } else {
            None
        };
        let Some(zones) = zones else {
            return (Answered::Failed as u32, Results::new());
        };
        let shown: Vec<(u32, u32, i32, i32)> = zones
            .screens
            .iter()
            .map(|screen| {
                (
                    screen.size.width.max(0).cast_unsigned(),
                    screen.size.height.max(0).cast_unsigned(),
                    screen.origin.x,
                    screen.origin.y,
                )
            })
            .collect();

        (
            Answered::Chosen as u32,
            HashMap::from([
                ("zones", Variant::from(shown)),
                ("zone_set", Variant::from(zones.zone_set)),
            ]),
        )
    }

    #[allow(clippy::too_many_arguments)]
    async fn set_pointer_barriers(
        &self,
        _handle: OwnedObjectPath,
        session_handle: OwnedObjectPath,
        _app_id: String,
        _options: Options,
        barriers: Vec<HashMap<String, OwnedVariant>>,
        zone_set: u32,
        #[zbus(connection)] bus: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) -> (u32, Results) {
        let failed = if is_the_portal(bus, &header).await {
            self.0.sends(session_handle.as_str(), |sent| {
                let (kept, failed) = sorted_out(&sent.zones(), zone_set, &barriers);

                sent.asks(AskedElsewhere::Barriers {
                    zone_set,
                    barriers: kept,
                });
                failed
            })
        } else {
            None
        };

        match failed {
            Some(failed) => (
                Answered::Chosen as u32,
                HashMap::from([("failed_barriers", Variant::from(failed))]),
            ),

            None => (Answered::Failed as u32, Results::new()),
        }
    }

    async fn enable(
        &self,
        session_handle: OwnedObjectPath,
        _app_id: String,
        _options: Options,
        #[zbus(connection)] bus: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) -> (u32, Results) {
        if !is_the_portal(bus, &header).await || !self.0.is_connected(session_handle.as_str()) {
            return (Answered::Failed as u32, Results::new());
        }

        self.passes_on(&session_handle, AskedElsewhere::Enable, bus, &header)
            .await
    }

    async fn disable(
        &self,
        session_handle: OwnedObjectPath,
        _app_id: String,
        _options: Options,
        #[zbus(connection)] bus: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) -> (u32, Results) {
        self.passes_on(&session_handle, AskedElsewhere::Disable, bus, &header)
            .await
    }

    async fn release(
        &self,
        session_handle: OwnedObjectPath,
        _app_id: String,
        options: Options,
        #[zbus(connection)] bus: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) -> (u32, Results) {
        let release = AskedElsewhere::Release {
            activation: files::said(&options, "activation_id").unwrap_or_default(),
            place: files::said::<(f64, f64)>(&options, "cursor_position")
                .filter(|(x, y)| x.is_finite() && y.is_finite()),
        };

        self.passes_on(&session_handle, release, bus, &header).await
    }

    #[zbus(name = "ConnectToEIS")]
    async fn connect_to_eis(
        &self,
        session_handle: OwnedObjectPath,
        _app_id: String,
        _options: Options,
        #[zbus(connection)] bus: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) -> fdo::Result<zbus::OwnedFd> {
        only_the_portal(bus, &header).await?;

        let theirs = self.0.hands_over_the_input(session_handle.as_str())?;

        Ok(std::os::fd::OwnedFd::from(theirs).into())
    }

    #[zbus(property)]
    fn supported_capabilities(&self) -> u32 {
        CAPABILITIES
    }

    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        VERSION
    }
}

impl InputCapture {
    async fn passes_on(
        &self,
        session: &OwnedObjectPath,
        asked: AskedElsewhere,
        bus: &Connection,
        header: &Header<'_>,
    ) -> (u32, Results) {
        let is_passed = is_the_portal(bus, header).await
            && self
                .0
                .sends(session.as_str(), |sent| sent.asks(asked))
                .is_some();

        if is_passed {
            (Answered::Chosen as u32, Results::new())
        } else {
            (Answered::Failed as u32, Results::new())
        }
    }
}

fn opened() -> Session {
    Session {
        sending: Some(Sending::default()),
        ..Session::default()
    }
}

fn not_allowed() -> fdo::Error {
    fdo::Error::AccessDenied("this session may not do that".to_owned())
}

async fn only_the_portal(bus: &Connection, header: &Header<'_>) -> fdo::Result<()> {
    if is_the_portal(bus, header).await {
        Ok(())
    } else {
        Err(not_allowed())
    }
}

fn title(program: &str) -> String {
    match name_of(program).as_str() {
        "" => words::program_wants_to_send().to_owned(),
        name => words::named_wants_to_send(name),
    }
}

fn taken(
    program: &str,
    (capabilities, wants_the_clipboard): (u32, bool),
    asked: &Asked,
) -> Result<Option<Granted>, Untaken> {
    let settings = Settings::load().unwrap_or_default();
    let kept = settings.input_capture.programs.get(program).copied();
    let kept = kept.filter(|_| !program.is_empty());

    let said_of_the_clipboard = settings.input_capture.clipboard.get(program).copied();
    let is_said = !wants_the_clipboard || said_of_the_clipboard.is_some();

    let (is_kept, gives_the_clipboard) = match kept {
        Some(false) => return Ok(None),
        Some(true) if is_said => (true, said_of_the_clipboard == Some(true)),

        _ => {
            let answer = Sharing {
                title: title(program),
                program: program.to_owned(),
                can_be_remembered: !program.is_empty(),
                sends: capabilities,
                wants_the_clipboard,
                ..Sharing::default()
            }
            .put(asked)?;

            let Some(answer) = answer.filter(|answer| answer.is_controlled) else {
                return Ok(None);
            };

            (
                answer.is_remembered && !program.is_empty(),
                answer.has_the_clipboard,
            )
        }
    };

    let mut elsewhere = Elsewhere::taken(capabilities)?;

    let news = elsewhere.hears()?;

    if !news
        .iter()
        .any(|news| matches!(news, FromElsewhere::Zones { .. }))
    {
        return Err(Untaken::TurnedAway);
    }

    if is_kept && (kept.is_none() || !is_said) {
        let changed = Settings::change(|settings| {
            let kept = &mut settings.input_capture;

            kept.programs.insert(program.to_owned(), true);
            kept.clipboard.remove(program);

            if wants_the_clipboard {
                kept.clipboard
                    .insert(program.to_owned(), gives_the_clipboard);
            }
        });

        if let Err(error) = changed {
            eprintln!("vde-portal: what {program} may do is not kept: {error}");
        }
    }

    Ok(Some(Granted {
        elsewhere,
        news,
        capabilities,
        is_kept,
        clipboard: (wants_the_clipboard && gives_the_clipboard)
            .then(reached_clipboard)
            .flatten(),
    }))
}

fn remembered(mut results: Results, is_kept: bool, lasts: u32) -> Results {
    if is_kept && lasts != 0 {
        let capabilities = results
            .get("capabilities")
            .and_then(|capabilities| capabilities.downcast_ref::<u32>().ok());

        if let Some(capabilities) = capabilities {
            results.insert("persist_mode", Variant::from(lasts));
            results.insert(
                "restore_data",
                Variant::from((VENDOR, VERSION, Variant::new(capabilities))),
            );
        }
    }

    results
}

fn sorted_out(
    zones: &Zones,
    zone_set: u32,
    barriers: &[HashMap<String, OwnedVariant>],
) -> (Vec<(u32, [i32; 4])>, Vec<u32>) {
    const MOST_KEPT: usize = 64;

    let mut kept = Vec::new();
    let mut failed = Vec::new();

    for barrier in barriers {
        let number: u32 = files::said(barrier, "barrier_id").unwrap_or_default();
        let place = files::said::<(i32, i32, i32, i32)>(barrier, "position")
            .map(|(x1, y1, x2, y2)| [x1, y1, x2, y2]);

        match place {
            Some(place)
                if number != 0
                    && kept.len() < MOST_KEPT
                    && zone_set == zones.zone_set
                    && lies_outside(&zones.screens, place) =>
            {
                kept.push((number, place));
            }

            _ => failed.push(number),
        }
    }

    (kept, failed)
}

fn lies_outside(screens: &[Rect], [x1, y1, x2, y2]: [i32; 4]) -> bool {
    let turned: Vec<Rect> = screens
        .iter()
        .map(|screen| {
            Rect::new(
                screen.origin.y,
                screen.origin.x,
                screen.size.height,
                screen.size.width,
            )
        })
        .collect();
    let is_upright = x1 == x2 && is_an_outer_side(screens, x1, y1.min(y2), y1.max(y2));
    let is_level = y1 == y2 && is_an_outer_side(&turned, y1, x1.min(x2), x1.max(x2));

    is_upright || is_level
}

fn is_an_outer_side(screens: &[Rect], line: i32, first: i32, last: i32) -> bool {
    screens.iter().any(|screen| {
        let is_within = first >= screen.origin.y && last < screen.bottom();
        let beyond = if line == screen.origin.x {
            line.checked_sub(1)
        } else if line == screen.right() {
            Some(line)
        } else {
            None
        };

        is_within
            && beyond.is_some_and(|beyond| {
                !screens.iter().any(|other| {
                    (other.origin.x..other.right()).contains(&beyond)
                        && first < other.bottom()
                        && last >= other.origin.y
                })
            })
    })
}

fn tells(bus: &Connection, session: &str, signal: &str, options: HashMap<&str, Variant<'_>>) {
    let Ok(session) = ObjectPath::try_from(session) else {
        return;
    };

    let told =
        block_on(bus.emit_signal(None::<&str>, PLACE, INTERFACE, signal, &(session, options)));

    if let Err(error) = told {
        eprintln!("vde-portal: {signal} is not told: {error}");
    }
}

fn tells_of(bus: &Connection, session: &str, told: Told) {
    match told {
        Told::Activated {
            activation,
            barrier,
            at,
        } => tells(
            bus,
            session,
            "Activated",
            HashMap::from([
                ("activation_id", Variant::from(activation)),
                ("barrier_id", Variant::from(barrier)),
                ("cursor_position", Variant::from(at)),
            ]),
        ),

        Told::Deactivated { activation, at } => tells(
            bus,
            session,
            "Deactivated",
            HashMap::from([
                ("activation_id", Variant::from(activation)),
                ("cursor_position", Variant::from(at)),
            ]),
        ),

        Told::ZonesChanged { zone_set } => tells(
            bus,
            session,
            "ZonesChanged",
            HashMap::from([("zone_set", Variant::from(zone_set))]),
        ),
    }
}

#[cfg(test)]
mod tests;
