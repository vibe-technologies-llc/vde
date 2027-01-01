use std::{collections::HashMap, os::unix::net::UnixStream, process::Child, sync::Arc};

use vde_config::{RemoteControl, Settings};
use vde_wayland::{Pass, RemoteInput, screens_here, windows_here};
use vde_work::{Asked, Seen, Shared, Sharing, ToShare};
use zbus::{Connection, ObjectServer, OwnedObjectPath, Variant, fdo, interface, message::Header};

use crate::{
    asker::is_the_portal,
    files::{self, Options, Results},
    remote::{Desk, Ending, Meant, Relay, Stopped},
    service::{Answered, answered, done_in_turn},
    sharing::{
        Restored, Session, Sessions, Unshared, VENDOR, Wanted, filmed_each, name_of, pass_for,
        stopped,
    },
    words,
};

const DEVICES: u32 = Sharing::KEYBOARD | Sharing::POINTER | Sharing::TOUCH;
const VERSION: u32 = 2;

#[derive(Debug, Default)]
pub struct Remoting {
    asking: Asking,
    control: Option<Control>,
    is_started: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Asking {
    devices: u32,
    lasts: u32,
    restored: Option<(u32, Vec<String>)>,
}

#[derive(Debug)]
struct Control {
    relay: Relay,
    devices: u32,
    aims: HashMap<u32, Aim>,
    is_handed_over: bool,
    kept_for: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Aim {
    Screen(String),
    Window {
        identifier: String,
        size: (u32, u32),
    },
}

struct Granted {
    running: Vec<Child>,
    remote: Option<(vde_wayland::Remote, Desk)>,
    devices: u32,
    aims: HashMap<u32, Aim>,
    kept_for: Option<String>,
    results: Results,
}

pub struct RemoteDesktop(pub Arc<Sessions>);

#[derive(Debug, thiserror::Error)]
enum Uncontrolled {
    #[error("the screen cannot be shared")]
    Unshared(#[from] Unshared),
    #[error("the desktop cannot be reached")]
    Unreached(#[from] vde_wayland::Error),
    #[error("the desktop lets nobody else control it")]
    TurnedAway,
    #[error("what is done from afar cannot be relayed")]
    NotRelayed(#[from] Stopped),
}

impl Asking {
    fn of(options: &Options) -> Self {
        let restored = files::said::<Restored>(options, "restore_data")
            .filter(|(vendor, version, _)| vendor == VENDOR && *version == VERSION)
            .and_then(|(.., told)| Variant::from(told).downcast::<(u32, Vec<String>)>().ok());

        Self {
            devices: files::said(options, "types").unwrap_or(u32::MAX) & DEVICES,
            lasts: files::said(options, "persist_mode").unwrap_or_default(),
            restored,
        }
    }

    fn can_be_remembered(&self, program: &str) -> bool {
        const UNTIL_TAKEN_BACK: u32 = 2;

        !program.is_empty() && self.lasts == UNTIL_TAKEN_BACK
    }

    fn restores(
        &self,
        program: &str,
        may: &RemoteControl,
        wanted: &Wanted,
        all: &[(ToShare, String)],
    ) -> Option<Shared> {
        let (devices, sources) = self.restored.clone().filter(|_| !program.is_empty())?;
        let is_controlled = devices != 0;
        let is_still_allowed = may.programs.get(program) == Some(&is_controlled);

        let asks_for_no_more =
            !is_controlled || (self.devices != 0 && self.devices & !devices == 0);

        if !is_still_allowed || !asks_for_no_more {
            return None;
        }

        let chosen = if wanted.kinds == 0 {
            sources.is_empty().then(Vec::new)?
        } else {
            let wanted = Wanted {
                restored: sources,
                ..wanted.clone()
            };

            wanted.restored_from(all)?
        };

        Some(Shared {
            chosen,
            is_remembered: true,
            is_controlled,
        })
    }

    fn is_kept(&self, program: &str, answer: &Shared, may: &mut RemoteControl) {
        if program.is_empty() {
            return;
        }

        if answer.is_remembered && self.devices != 0 {
            may.programs
                .insert(program.to_owned(), answer.is_controlled);
        } else if answer.is_remembered {
            may.programs.entry(program.to_owned()).or_insert(false);
        } else if self.devices != 0 {
            may.programs.remove(program);
        }
    }

    fn title(&self, program: &str, has_something_to_see: bool) -> String {
        let name = name_of(program);
        let name = name.as_str();

        match (self.devices != 0, has_something_to_see, name.is_empty()) {
            (true, true, true) => words::program_wants_screen_and_control().to_owned(),
            (true, true, false) => words::named_wants_screen_and_control(name),
            (true, false, true) => words::program_wants_control().to_owned(),
            (true, false, false) => words::named_wants_control(name),
            (false, _, true) => words::program_wants_the_screen().to_owned(),
            (false, _, false) => words::named_wants_the_screen(name),
        }
    }
}

impl Control {
    fn is_no_longer_allowed(&self, may: &RemoteControl) -> bool {
        self.kept_for
            .as_ref()
            .is_some_and(|program| may.programs.get(program) != Some(&true))
    }
}

impl Sessions {
    pub fn settled_who_may_control(&self, may: &RemoteControl, bus: &Connection) {
        let refused: Vec<String> = self
            .0
            .lock()
            .iter()
            .filter(|(_, session)| {
                session
                    .remoting
                    .as_ref()
                    .and_then(|remoting| remoting.control.as_ref())
                    .is_some_and(|control| control.is_no_longer_allowed(may))
            })
            .map(|(name, _)| name.clone())
            .collect();

        for session in refused {
            self.closes(&session, bus);
        }
    }

    fn selects_devices(&self, session: &str, asking: Asking) -> bool {
        let mut sessions = self.0.lock();

        let remoting = sessions
            .get_mut(session)
            .and_then(|session| session.remoting.as_mut())
            .filter(|remoting| !remoting.is_started);

        match remoting {
            Some(remoting) => {
                remoting.asking = asking;
                true
            }

            None => false,
        }
    }

    fn begins_controlling(&self, session: &str) -> Option<(Wanted, Asking)> {
        let mut sessions = self.0.lock();

        let session = sessions.get_mut(session)?;
        let remoting = session
            .remoting
            .as_mut()
            .filter(|remoting| !remoting.is_started)?;

        remoting.is_started = true;
        Some((session.wanted.clone(), remoting.asking.clone()))
    }

    fn takes_up(
        self: &Arc<Self>,
        session: String,
        bus: Connection,
        granted: Granted,
    ) -> Result<Option<Results>, Uncontrolled> {
        let Granted {
            running,
            remote,
            devices,
            aims,
            kept_for,
            results,
        } = granted;
        let relay = match remote {
            Some((remote, desk)) => {
                let (sessions, session, bus) = (Arc::clone(self), session.clone(), bus.clone());

                let relay = Relay::begins(remote, desk, move |ended| {
                    sessions.heeds_the_end(&session, &bus, ended);
                });

                match relay {
                    Ok(relay) => Some(relay),

                    Err(error) => {
                        stopped(running);
                        return Err(error.into());
                    }
                }
            }

            None => None,
        };

        let control = relay.map(|relay| Control {
            relay,
            devices,
            aims,
            is_handed_over: false,
            kept_for,
        });

        match self
            .0
            .lock()
            .get_mut(&session)
            .and_then(|session| session.remoting.as_mut())
        {
            Some(remoting) => remoting.control = control,

            None => {
                stopped(running);
                return Ok(None);
            }
        }

        let is_filmed = !running.is_empty();

        if !self.runs(&session, running) {
            return Ok(None);
        }

        if is_filmed {
            self.watches_over(session, bus);
        }

        Ok(Some(results))
    }

    fn heeds_the_end(&self, session: &str, bus: &Connection, ended: Result<Ending, Stopped>) {
        match ended {
            Ok(Ending::LetGoOf | Ending::SpokeItsLast) => {}
            Ok(Ending::EndedByTheDesktop) => self.closes(session, bus),

            Err(error) => {
                eprintln!("vde-portal: control from afar ends: {error}");
                self.closes(session, bus);
            }
        }
    }

    fn passes_a_touch(
        &self,
        session: &str,
        meant: impl FnOnce(&HashMap<u32, Aim>) -> Option<Meant>,
    ) -> fdo::Result<()> {
        self.passes(session, Sharing::TOUCH, |aims| {
            meant(aims)
                .into_iter()
                .flat_map(|meant| [meant, Meant::Input(RemoteInput::TouchesTold)])
                .collect()
        })
    }

    fn passes(
        &self,
        session: &str,
        device: u32,
        meant: impl FnOnce(&HashMap<u32, Aim>) -> Vec<Meant>,
    ) -> fdo::Result<()> {
        let sessions = self.0.lock();

        let control = sessions
            .get(session)
            .and_then(|session| session.remoting.as_ref()?.control.as_ref())
            .filter(|control| control.devices & device != 0 && !control.is_handed_over)
            .ok_or_else(not_allowed)?;

        for meant in meant(&control.aims) {
            control.relay.asks(meant);
        }

        Ok(())
    }

    fn hands_over(&self, session: &str) -> fdo::Result<UnixStream> {
        let mut sessions = self.0.lock();

        let control = sessions
            .get_mut(session)
            .and_then(|session| session.remoting.as_mut()?.control.as_mut())
            .filter(|control| !control.is_handed_over)
            .ok_or_else(not_allowed)?;
        let (ours, theirs) =
            UnixStream::pair().map_err(|error| fdo::Error::Failed(error.to_string()))?;

        control.relay.speaks_ei(ours, control.devices);
        control.is_handed_over = true;
        Ok(theirs)
    }
}

#[interface(name = "org.freedesktop.impl.portal.RemoteDesktop")]
impl RemoteDesktop {
    #[allow(clippy::too_many_arguments)]
    async fn create_session(
        &self,
        _handle: OwnedObjectPath,
        session_handle: OwnedObjectPath,
        _app_id: String,
        _options: Options,
        #[zbus(object_server)] server: &ObjectServer,
        #[zbus(connection)] bus: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) -> (u32, Results) {
        if !is_the_portal(bus, &header).await {
            return (Answered::Failed as u32, Results::new());
        }

        let session = Session {
            remoting: Some(Remoting::default()),
            ..Session::default()
        };

        self.0.opens(server, session_handle, session).await
    }

    async fn select_devices(
        &self,
        _handle: OwnedObjectPath,
        session_handle: OwnedObjectPath,
        _app_id: String,
        options: Options,
        #[zbus(connection)] bus: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) -> (u32, Results) {
        let is_taken = is_the_portal(bus, &header).await
            && self
                .0
                .selects_devices(session_handle.as_str(), Asking::of(&options));

        if is_taken {
            (Answered::Chosen as u32, Results::new())
        } else {
            (Answered::Failed as u32, Results::new())
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn start(
        &self,
        handle: OwnedObjectPath,
        session_handle: OwnedObjectPath,
        app_id: String,
        _parent_window: String,
        _options: Options,
        #[zbus(object_server)] server: &ObjectServer,
        #[zbus(connection)] bus: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) -> (u32, Results) {
        if !is_the_portal(bus, &header).await {
            return (Answered::Failed as u32, Results::new());
        }

        let session = session_handle.to_string();
        let Some((wanted, asking)) = self.0.begins_controlling(&session) else {
            return (Answered::Failed as u32, Results::new());
        };

        let done = done_in_turn(server, handle, move |asked| {
            controlled(&app_id, &wanted, &asking, asked)
        });
        let done = match done.await {
            Ok(Some(granted)) => self.0.takes_up(session, bus.clone(), granted),
            Ok(None) => Ok(None),
            Err(error) => Err(error),
        };

        answered(done)
    }

    async fn notify_pointer_motion(
        &self,
        session_handle: OwnedObjectPath,
        _options: Options,
        dx: f64,
        dy: f64,
        #[zbus(connection)] bus: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) -> fdo::Result<()> {
        only_the_portal(bus, &header).await?;

        self.0
            .passes(session_handle.as_str(), Sharing::POINTER, |_| {
                finite(dx, dy)
                    .map(|(dx, dy)| Meant::Input(RemoteInput::MoveBy { dx, dy }))
                    .into_iter()
                    .collect()
            })
    }

    #[allow(clippy::too_many_arguments)]
    async fn notify_pointer_motion_absolute(
        &self,
        session_handle: OwnedObjectPath,
        _options: Options,
        stream: u32,
        x: f64,
        y: f64,
        #[zbus(connection)] bus: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) -> fdo::Result<()> {
        only_the_portal(bus, &header).await?;

        self.0
            .passes(session_handle.as_str(), Sharing::POINTER, |aims| {
                finite(x, y)
                    .zip(aims.get(&stream))
                    .map(|((x, y), aim)| aim.at(x, y))
                    .into_iter()
                    .collect()
            })
    }

    async fn notify_pointer_button(
        &self,
        session_handle: OwnedObjectPath,
        _options: Options,
        button: i32,
        state: u32,
        #[zbus(connection)] bus: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) -> fdo::Result<()> {
        only_the_portal(bus, &header).await?;

        self.0
            .passes(session_handle.as_str(), Sharing::POINTER, |_| {
                vec![Meant::Input(RemoteInput::Button {
                    code: button.cast_unsigned(),
                    is_pressed: state != 0,
                })]
            })
    }

    async fn notify_pointer_axis(
        &self,
        session_handle: OwnedObjectPath,
        options: Options,
        dx: f64,
        dy: f64,
        #[zbus(connection)] bus: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) -> fdo::Result<()> {
        only_the_portal(bus, &header).await?;

        let is_finished = files::said(&options, "finish").unwrap_or_default();

        self.0
            .passes(session_handle.as_str(), Sharing::POINTER, |_| {
                let scrolled =
                    finite(dx, dy).map(|(dx, dy)| Meant::Input(RemoteInput::Scroll { dx, dy }));
                let ends = bool::then(is_finished, || Meant::Input(RemoteInput::ScrollEnds));

                scrolled.into_iter().chain(ends).collect()
            })
    }

    async fn notify_pointer_axis_discrete(
        &self,
        session_handle: OwnedObjectPath,
        _options: Options,
        axis: u32,
        steps: i32,
        #[zbus(connection)] bus: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) -> fdo::Result<()> {
        const DOWN_AND_UP: u32 = 0;
        const OF_A_NOTCH: i32 = 120;

        only_the_portal(bus, &header).await?;

        self.0
            .passes(session_handle.as_str(), Sharing::POINTER, |_| {
                let turned = steps.saturating_mul(OF_A_NOTCH);
                let (x, y) = if axis == DOWN_AND_UP {
                    (0, turned)
                } else {
                    (turned, 0)
                };

                vec![Meant::Input(RemoteInput::Notches { x, y })]
            })
    }

    async fn notify_keyboard_keycode(
        &self,
        session_handle: OwnedObjectPath,
        _options: Options,
        keycode: i32,
        state: u32,
        #[zbus(connection)] bus: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) -> fdo::Result<()> {
        only_the_portal(bus, &header).await?;

        self.0
            .passes(session_handle.as_str(), Sharing::KEYBOARD, |_| {
                vec![Meant::Input(RemoteInput::Key {
                    code: keycode.cast_unsigned(),
                    is_pressed: state != 0,
                })]
            })
    }

    async fn notify_keyboard_keysym(
        &self,
        session_handle: OwnedObjectPath,
        _options: Options,
        keysym: i32,
        state: u32,
        #[zbus(connection)] bus: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) -> fdo::Result<()> {
        only_the_portal(bus, &header).await?;

        self.0
            .passes(session_handle.as_str(), Sharing::KEYBOARD, |_| {
                vec![Meant::Input(RemoteInput::Symbol {
                    keysym: keysym.cast_unsigned(),
                    is_pressed: state != 0,
                })]
            })
    }

    #[allow(clippy::too_many_arguments)]
    async fn notify_touch_down(
        &self,
        session_handle: OwnedObjectPath,
        _options: Options,
        stream: u32,
        slot: u32,
        x: f64,
        y: f64,
        #[zbus(connection)] bus: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) -> fdo::Result<()> {
        only_the_portal(bus, &header).await?;

        self.0.passes_a_touch(session_handle.as_str(), |aims| {
            let (x, y) = finite(x, y)?;

            Some(aims.get(&stream)?.touched(slot, true, x, y))
        })
    }

    #[allow(clippy::too_many_arguments)]
    async fn notify_touch_motion(
        &self,
        session_handle: OwnedObjectPath,
        _options: Options,
        stream: u32,
        slot: u32,
        x: f64,
        y: f64,
        #[zbus(connection)] bus: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) -> fdo::Result<()> {
        only_the_portal(bus, &header).await?;

        self.0.passes_a_touch(session_handle.as_str(), |aims| {
            let (x, y) = finite(x, y)?;

            Some(aims.get(&stream)?.touched(slot, false, x, y))
        })
    }

    async fn notify_touch_up(
        &self,
        session_handle: OwnedObjectPath,
        _options: Options,
        slot: u32,
        #[zbus(connection)] bus: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) -> fdo::Result<()> {
        only_the_portal(bus, &header).await?;

        self.0.passes_a_touch(session_handle.as_str(), |_| {
            Some(Meant::Input(RemoteInput::Lift { finger: slot }))
        })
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

        let theirs = self.0.hands_over(session_handle.as_str())?;

        Ok(std::os::fd::OwnedFd::from(theirs).into())
    }

    #[zbus(property)]
    fn available_device_types(&self) -> u32 {
        DEVICES
    }

    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        VERSION
    }
}

impl Aim {
    fn touched(&self, finger: u32, is_new: bool, x: f64, y: f64) -> Meant {
        match self {
            Self::Screen(screen) => Meant::TouchOnScreen {
                screen: screen.clone(),
                finger,
                is_new,
                x,
                y,
            },

            Self::Window { identifier, size } => Meant::Input(RemoteInput::TouchAtWindow {
                finger,
                is_new,
                window: identifier.clone(),
                x,
                y,
                of: *size,
            }),
        }
    }

    fn at(&self, x: f64, y: f64) -> Meant {
        match self {
            Self::Screen(screen) => Meant::PointOnScreen {
                screen: screen.clone(),
                x,
                y,
            },

            Self::Window { identifier, size } => Meant::Input(RemoteInput::PointAtWindow {
                window: identifier.clone(),
                x,
                y,
                of: *size,
            }),
        }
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

fn finite(x: f64, y: f64) -> Option<(f64, f64)> {
    (x.is_finite() && y.is_finite()).then_some((x, y))
}

fn controlled(
    program: &str,
    wanted: &Wanted,
    asking: &Asking,
    asked: &Asked,
) -> Result<Option<Granted>, Uncontrolled> {
    let all = if wanted.kinds == 0 {
        Vec::new()
    } else {
        wanted.all(
            screens_here().map_err(Unshared::from)?,
            windows_here().map_err(Unshared::from)?,
        )
    };

    if all.is_empty() && asking.devices == 0 {
        return Ok(None);
    }

    let may = Settings::load().unwrap_or_default().remote_control;
    let restored = asking.restores(program, &may, wanted, &all);
    let is_restored = restored.is_some();

    let answer = match restored {
        Some(answer) => Some(answer),

        None => Sharing {
            title: asking.title(program, !all.is_empty()),
            program: program.to_owned(),
            all: all.iter().map(|(shown, _)| shown.clone()).collect(),
            takes_several: wanted.takes_several,
            can_be_remembered: asking.can_be_remembered(program),
            controls: asking.devices,
            sends: 0,
        }
        .put_to_one_who_has(
            pass_for(all.iter().map(|(shown, _)| shown))
                .as_ref()
                .map(Pass::handed_over),
            asked,
        )
        .map_err(Unshared::from)?,
    };
    let Some(answer) = answer else {
        return Ok(None);
    };
    let devices = if answer.is_controlled {
        asking.devices
    } else {
        0
    };
    let chosen: Vec<&(ToShare, String)> = answer
        .chosen
        .iter()
        .filter_map(|chosen| all.get(*chosen))
        .collect();

    let has_nothing = if all.is_empty() {
        devices == 0
    } else {
        chosen.is_empty()
    };

    if has_nothing {
        return Ok(None);
    }

    let remote = if devices == 0 {
        None
    } else {
        let mut remote = vde_wayland::Remote::taken(devices)?;

        let desk = Desk::heard(remote.hears()?).ok_or(Uncontrolled::TurnedAway)?;

        Some((remote, desk))
    };
    let (running, nodes) = filmed_each(&chosen, wanted.has_the_pointer)?;
    let (mut streams, mut aims) = (Vec::new(), HashMap::new());

    for (node, one) in nodes.into_iter().zip(&chosen) {
        let (id, mut told) = node.told(one);

        match one.0.seen {
            Seen::Screen => {
                let screen = remote
                    .iter()
                    .flat_map(|(_, desk)| &desk.screens)
                    .find(|screen| screen.name == one.0.id);

                if let Some(screen) = screen {
                    let (at, size) = (screen.area.origin, screen.area.size);

                    told.insert("position", Variant::from((at.x, at.y)));
                    told.insert("size", Variant::from((size.width, size.height)));
                }

                told.insert("mapping_id", Variant::from(one.0.id.clone()));
                aims.insert(id, Aim::Screen(one.0.id.clone()));
            }

            Seen::Window => {
                let (width, height) = node.size;

                aims.insert(
                    id,
                    Aim::Window {
                        identifier: one.0.id.clone(),
                        size: (width.max(0).cast_unsigned(), height.max(0).cast_unsigned()),
                    },
                );
            }
        }

        streams.push((id, told));
    }

    if !is_restored {
        let kept = Settings::change(|settings| {
            asking.is_kept(program, &answer, &mut settings.remote_control);
        });

        if let Err(error) = kept {
            eprintln!("vde-portal: what {program} may do is not kept: {error}");
        }
    }

    let mut results = HashMap::from([
        ("devices", Variant::from(devices)),
        ("clipboard_enabled", Variant::from(false)),
        ("streams", Variant::from(streams)),
    ]);

    if answer.is_remembered && asking.can_be_remembered(program) {
        let known: Vec<String> = chosen.iter().map(|(_, known)| known.clone()).collect();

        results.insert("persist_mode", Variant::from(asking.lasts));
        results.insert(
            "restore_data",
            Variant::from((VENDOR, VERSION, Variant::new((devices, known)))),
        );
    } else {
        results.insert("persist_mode", Variant::from(0_u32));
    }

    let is_kept = answer.is_controlled && answer.is_remembered && !program.is_empty();
    let kept_for = is_kept.then(|| program.to_owned());

    Ok(Some(Granted {
        running,
        remote,
        devices,
        aims,
        kept_for,
        results,
    }))
}

#[cfg(test)]
mod tests;
