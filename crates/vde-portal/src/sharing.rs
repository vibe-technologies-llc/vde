use std::{
    collections::HashMap,
    env,
    io::{self, BufRead, BufReader, Read},
    mem,
    process::{Child, Command, Stdio},
    sync::{Arc, mpsc::channel},
    thread,
    time::Duration,
};

use parking_lot::Mutex;
use vde_core::{Rect, Size, Turn};
use vde_wayland::{Pass, ScreenHere, ScreenRegion, ToCast, WindowHere, screens_here, windows_here};
use vde_work::{Asked, Seen, Shared, SharedRegion, Sharing, ToShare};
use zbus::{
    Connection, ObjectPath, ObjectServer, OwnedObjectPath, OwnedVariant, Variant, block_on,
    interface, message::Header, object_server::SignalEmitter,
};

use crate::{
    asker::is_the_portal,
    clipboard::Clipping,
    controlling::Remoting,
    files::{self, Options, Results},
    sending::Sending,
    service::{Answered, answered, done_in_turn},
    words,
};

pub const SCREENS: u32 = 1;
const WINDOWS: u32 = 2;
const HIDDEN: u32 = 1;
const EMBEDDED: u32 = 2;

pub const VENDOR: &str = "VDE";
const VERSION: u32 = 1;
const REGION: &str = "region";

pub type Restored = (String, u32, OwnedVariant);

#[derive(Debug, Default)]
pub struct Session {
    pub wanted: Wanted,
    pub running: Vec<Child>,
    pub remoting: Option<Remoting>,
    pub sending: Option<Sending>,
    pub clipboard: Clipping,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Wanted {
    pub kinds: u32,
    pub takes_several: bool,
    pub has_the_pointer: bool,
    pub lasts: u32,
    pub restored: Vec<String>,
}

pub struct Offered {
    pub all: Vec<(ToShare, String)>,
    screens: Vec<ScreenHere>,
    has_regions: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum What {
    Screen(String),
    Window(String),
    Region(ScreenRegion),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chosen {
    pub what: What,
    known_by: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Node {
    pub id: u32,
    serial: u64,
    pub size: (i32, i32),
}

#[derive(Debug, Default)]
pub struct Sessions(pub Mutex<HashMap<String, Session>>);

pub struct ScreenCast(pub Arc<Sessions>);

struct Open {
    sessions: Arc<Sessions>,
}

#[derive(Debug, thiserror::Error)]
pub enum Unshared {
    #[error("what there is to share is not known")]
    NotKnown(#[from] vde_wayland::Error),
    #[error("nobody could be asked, or nothing films it")]
    NotFilmed(#[from] io::Error),
    #[error("what was chosen is gone")]
    Gone,
    #[error("what films it said nothing for {patience:?}")]
    Silent { patience: Duration },
}

impl Sessions {
    pub async fn opens(
        self: &Arc<Self>,
        server: &ObjectServer,
        path: OwnedObjectPath,
        session: Session,
    ) -> (u32, Results) {
        let name = path.to_string();
        let handle: ObjectPath<'_> = path.into();
        let open = Open {
            sessions: Arc::clone(self),
        };

        if !matches!(server.at(&handle, open).await, Ok(None)) {
            return (Answered::Failed as u32, Results::new());
        }

        self.0.lock().insert(name.clone(), session);
        (
            Answered::Chosen as u32,
            HashMap::from([("session_id", Variant::from(name))]),
        )
    }

    pub fn closes(&self, session: &str, bus: &Connection) {
        if !self.0.lock().contains_key(session) {
            return;
        }

        self.end(session);

        let _ = block_on(async {
            let path = ObjectPath::try_from(session)?;
            let emitter = SignalEmitter::new(bus, &path)?;

            Open::closed(&emitter).await?;
            bus.object_server().remove::<Open, _>(&path).await
        });
    }

    pub fn watches_over(self: &Arc<Self>, session: String, bus: Connection) {
        const LOOKS_AFTER: Duration = Duration::from_millis(500);

        let sessions = Arc::clone(self);

        thread::spawn(move || {
            while !sessions.is_over(&session) {
                thread::sleep(LOOKS_AFTER);
            }

            sessions.closes(&session, &bus);
        });
    }

    fn wanted(&self, session: &str) -> Option<Wanted> {
        self.0
            .lock()
            .get(session)
            .filter(|session| session.remoting.is_none() && session.sending.is_none())
            .map(|session| session.wanted.clone())
    }

    pub fn end(&self, session: &str) {
        let ended = self.0.lock().remove(session);

        stopped(ended.into_iter().flat_map(|session| session.running));
    }

    pub fn runs(&self, session: &str, running: Vec<Child>) -> bool {
        let mut sessions = self.0.lock();

        let (before, is_there) = match sessions.get_mut(session) {
            Some(session) => (mem::replace(&mut session.running, running), true),
            None => (running, false),
        };

        drop(sessions);
        stopped(before);
        is_there
    }

    fn is_over(&self, session: &str) -> bool {
        self.0.lock().get_mut(session).is_none_or(|session| {
            session
                .running
                .iter_mut()
                .all(|child| !matches!(child.try_wait(), Ok(None)))
        })
    }
}

impl Wanted {
    fn of(options: &Options) -> Self {
        let restored = files::said::<Restored>(options, "restore_data")
            .filter(|(vendor, version, _)| vendor == VENDOR && *version == VERSION)
            .and_then(|(.., told)| Variant::from(told).downcast::<Vec<String>>().ok());

        Self {
            kinds: files::said(options, "types").unwrap_or(SCREENS),
            takes_several: files::said(options, "multiple").unwrap_or_default(),
            has_the_pointer: files::said::<u32>(options, "cursor_mode")
                .is_some_and(|mode| mode & EMBEDDED != 0),
            lasts: files::said(options, "persist_mode").unwrap_or_default(),
            restored: restored.unwrap_or_default(),
        }
    }

    pub fn offered(&self, screens: Vec<ScreenHere>, windows: Vec<WindowHere>) -> Offered {
        let has_regions = self.kinds & SCREENS != 0;

        Offered {
            all: self.all(&screens, windows),
            screens,
            has_regions,
        }
    }

    fn all(&self, screens: &[ScreenHere], windows: Vec<WindowHere>) -> Vec<(ToShare, String)> {
        let screens = screens
            .iter()
            .filter(|_| self.kinds & SCREENS != 0)
            .enumerate()
            .map(|(place, screen)| {
                let has_a_twin = screens
                    .iter()
                    .filter(|other| other.model == screen.model)
                    .nth(1)
                    .is_some();

                let shown = ToShare {
                    seen: Seen::Screen,
                    id: screen.name.clone(),
                    name: if screen.model.is_empty() {
                        words::screen_numbered(place + 1)
                    } else {
                        screen.model.clone()
                    },
                    about: match screen.current {
                        Some(mode) if has_a_twin => {
                            format!("{} · {} × {}", screen.name, mode.width, mode.height)
                        }

                        Some(mode) => format!("{} × {}", mode.width, mode.height),

                        None => screen.name.clone(),
                    },
                    program: String::new(),
                };

                (shown, format!("screen\n{}", screen.name))
            });
        let windows = windows
            .into_iter()
            .filter(|_| self.kinds & WINDOWS != 0)
            .map(|window| {
                let known_by = format!("window\n{}\n{}", window.app_id, window.title);
                let shown = ToShare {
                    seen: Seen::Window,
                    id: window.identifier,
                    about: String::new(),
                    program: window.app_id.clone(),
                    name: if window.title.trim().is_empty() {
                        window.app_id
                    } else {
                        window.title
                    },
                };

                (shown, known_by)
            });

        screens.chain(windows).collect()
    }

    pub fn restored_from(&self, offered: &Offered) -> Option<Shared> {
        if let [known] = self.restored.as_slice()
            && let Some(region) = offered.region_known_by(known)
        {
            return Some(Shared {
                region: Some(region),
                ..Shared::default()
            });
        }

        if self.restored.is_empty() {
            return None;
        }

        let chosen = self
            .restored
            .iter()
            .map(|known| {
                offered
                    .all
                    .iter()
                    .position(|(_, known_by)| known_by == known)
            })
            .collect::<Option<_>>()?;

        Some(Shared {
            chosen,
            ..Shared::default()
        })
    }
}

impl Offered {
    pub const fn offers_a_region(&self) -> bool {
        self.has_regions
    }

    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }

    pub fn shown(&self) -> Vec<ToShare> {
        self.all.iter().map(|(shown, _)| shown.clone()).collect()
    }

    fn region_known_by(&self, known: &str) -> Option<SharedRegion> {
        let mut said = known.strip_prefix(REGION)?.split('\n').skip(1);

        let (name, model) = (said.next()?, said.next()?);
        let numbers: Vec<i32> = said
            .next()?
            .split(' ')
            .map(|number| number.parse().ok())
            .collect::<Option<_>>()?;
        let [wide, tall, x, y, width, height] = numbers.try_into().ok()?;

        let is_still_there = self.screens.iter().any(|screen| {
            (screen.name.as_str(), screen.model.as_str()) == (name, model)
                && size_of(screen)
                    == Some(Size {
                        width: wide,
                        height: tall,
                    })
        });
        let screen = self
            .all
            .iter()
            .position(|(shown, _)| shown.seen == Seen::Screen && shown.id == name)?;
        let region = SharedRegion {
            screen,
            of: (wide, tall),
            at: (x, y),
            size: (width, height),
        };

        (self.has_regions && is_still_there).then_some(region)
    }

    pub fn chosen(&self, answer: &Shared) -> Vec<Chosen> {
        let whole = answer.chosen.iter().filter_map(|at| {
            let (shown, known_by) = self.all.get(*at)?;

            Some(Chosen {
                what: match shown.seen {
                    Seen::Screen => What::Screen(shown.id.clone()),
                    Seen::Window => What::Window(shown.id.clone()),
                },
                known_by: known_by.clone(),
            })
        });
        let region = answer.region.and_then(|region| self.chosen_region(region));

        whole.chain(region).collect()
    }

    fn chosen_region(&self, region: SharedRegion) -> Option<Chosen> {
        let (shown, _) = self
            .all
            .get(region.screen)
            .filter(|(shown, _)| self.has_regions && shown.seen == Seen::Screen)?;
        let model = self
            .screens
            .iter()
            .find(|screen| screen.name == shown.id)
            .map(|screen| screen.model.replace('\n', " "))?;
        let ((wide, tall), (x, y), (width, height)) = (region.of, region.at, region.size);

        let of = Size {
            width: wide,
            height: tall,
        };
        let whole = Rect {
            size: of,
            ..Rect::default()
        };
        let part = Rect::new(x, y, width, height);
        let known_by = format!(
            "{REGION}\n{}\n{model}\n{wide} {tall} {x} {y} {width} {height}",
            shown.id
        );

        (!part.is_empty() && whole.contains(&part)).then(|| Chosen {
            what: What::Region(ScreenRegion {
                screen: shown.id.clone(),
                of,
                part,
            }),
            known_by,
        })
    }
}

impl What {
    const fn kind(&self) -> u32 {
        match self {
            Self::Screen(_) | Self::Region(_) => SCREENS,
            Self::Window(_) => WINDOWS,
        }
    }

    pub fn id(&self) -> String {
        match self {
            Self::Screen(id) | Self::Window(id) => id.clone(),
            Self::Region(_) => REGION.to_owned(),
        }
    }

    fn is_cast_by(&self) -> Vec<String> {
        match self {
            Self::Screen(id) => vec!["screen".to_owned(), id.clone()],
            Self::Window(id) => vec!["window".to_owned(), id.clone()],

            Self::Region(ScreenRegion { screen, of, part }) => {
                let numbers = [
                    of.width,
                    of.height,
                    part.origin.x,
                    part.origin.y,
                    part.size.width,
                    part.size.height,
                ];

                [REGION.to_owned(), screen.clone()]
                    .into_iter()
                    .chain(numbers.map(|number| number.to_string()))
                    .collect()
            }
        }
    }

    fn pass(&self) -> Option<Pass> {
        let pass = match self {
            Self::Screen(id) => Pass::for_these(&[ToCast::Screen(id.clone())]),
            Self::Window(id) => Pass::for_these(&[ToCast::Window(id.clone())]),
            Self::Region(region) => Pass::for_a_region(region),
        };

        pass.inspect_err(tells_that_nothing_is_let_in).ok()
    }
}

impl Node {
    fn of(line: &str) -> Option<Self> {
        let mut words = line.split_whitespace();

        Some(Self {
            id: words.next()?.parse().ok()?,
            serial: words.next()?.parse().ok()?,
            size: (words.next()?.parse().ok()?, words.next()?.parse().ok()?),
        })
    }

    pub fn told(self, of: &Chosen) -> (u32, HashMap<&'static str, Variant<'static>>) {
        (
            self.id,
            HashMap::from([
                ("size", Variant::from(self.size)),
                ("source_type", Variant::from(of.what.kind())),
                ("id", Variant::from(of.what.id())),
                ("pipewire-serial", Variant::from(self.serial)),
            ]),
        )
    }
}

#[interface(name = "org.freedesktop.impl.portal.Session")]
impl Open {
    async fn close(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] bus: &Connection,
        #[zbus(object_server)] server: &ObjectServer,
    ) {
        if !is_the_portal(bus, &header).await {
            return;
        }

        if let Some(path) = header.path() {
            self.sessions.end(path.as_str());

            let _ = server.remove::<Self, _>(path).await;
        }
    }

    #[zbus(signal)]
    async fn closed(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        1
    }
}

#[interface(name = "org.freedesktop.impl.portal.ScreenCast")]
impl ScreenCast {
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

        self.0
            .opens(server, session_handle, Session::default())
            .await
    }

    async fn select_sources(
        &self,
        _handle: OwnedObjectPath,
        session_handle: OwnedObjectPath,
        _app_id: String,
        options: Options,
        #[zbus(connection)] bus: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) -> (u32, Results) {
        if !is_the_portal(bus, &header).await {
            return (Answered::Failed as u32, Results::new());
        }

        match self.0.0.lock().get_mut(session_handle.as_str()) {
            Some(session) => {
                session.wanted = Wanted::of(&options);
                (Answered::Chosen as u32, Results::new())
            }

            None => (Answered::Failed as u32, Results::new()),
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
        let Some(wanted) = self.0.wanted(&session) else {
            return (Answered::Failed as u32, Results::new());
        };
        let done = done_in_turn(server, handle, move |asked| shared(&app_id, &wanted, asked));

        match done.await {
            Ok(Some((running, results))) => {
                if self.0.runs(&session, running) {
                    self.0.watches_over(session, bus.clone());
                    (Answered::Chosen as u32, results)
                } else {
                    (Answered::Cancelled as u32, Results::new())
                }
            }

            Ok(None) => (Answered::Cancelled as u32, Results::new()),
            Err(error) => answered(Err(error)),
        }
    }

    #[zbus(property)]
    fn available_source_types(&self) -> u32 {
        SCREENS | WINDOWS
    }

    #[zbus(property)]
    fn available_cursor_modes(&self) -> u32 {
        HIDDEN | EMBEDDED
    }

    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        6
    }
}

fn shared(
    program: &str,
    wanted: &Wanted,
    asked: &Asked,
) -> Result<Option<(Vec<Child>, Results)>, Unshared> {
    let offered = wanted.offered(screens_here()?, windows_here()?);
    let restored = wanted.restored_from(&offered);
    let is_restored = restored.is_some();

    let answer = match restored {
        Some(answer) => Some(answer),
        None => Sharing {
            title: asked_by(program),
            program: program.to_owned(),
            all: offered.shown(),
            takes_several: wanted.takes_several,
            can_be_remembered: wanted.lasts > 0,
            offers_a_region: offered.offers_a_region(),
            ..Sharing::default()
        }
        .put_to_one_who_has(
            pass_for(offered.all.iter().map(|(shown, _)| shown))
                .as_ref()
                .map(Pass::handed_over),
            asked,
        )?,
    };
    let Some(answer) = answer else {
        return Ok(None);
    };
    let chosen = offered.chosen(&answer);

    if chosen.is_empty() {
        return Ok(None);
    }

    let (running, nodes) = filmed_each(&chosen, wanted.has_the_pointer, &name_of(program))?;

    let streams: Vec<_> = nodes
        .into_iter()
        .zip(&chosen)
        .map(|(node, one)| node.told(one))
        .collect();

    let mut results = HashMap::from([("streams", Variant::from(streams))]);

    if answer.is_remembered || is_restored {
        let known = known_by(&chosen);

        results.insert("persist_mode", Variant::from(wanted.lasts));
        results.insert(
            "restore_data",
            Variant::from((VENDOR, VERSION, Variant::from(known))),
        );
    } else {
        results.insert("persist_mode", Variant::from(0_u32));
    }

    Ok(Some((running, results)))
}

pub fn known_by(chosen: &[Chosen]) -> Vec<String> {
    chosen.iter().map(|one| one.known_by.clone()).collect()
}

fn size_of(screen: &ScreenHere) -> Option<Size> {
    let mode = screen.current?;

    Some(match screen.turned {
        Turn::Upright | Turn::Half => Size {
            width: mode.width,
            height: mode.height,
        },
        Turn::Quarter | Turn::ThreeQuarters => Size {
            width: mode.height,
            height: mode.width,
        },
    })
}

pub fn filmed_each(
    chosen: &[Chosen],
    has_the_pointer: bool,
    name: &str,
) -> Result<(Vec<Child>, Vec<Node>), Unshared> {
    let (mut running, mut nodes) = (Vec::new(), Vec::new());

    for one in chosen {
        match filmed(&one.what, has_the_pointer, name) {
            Ok((child, node)) => {
                running.push(child);
                nodes.push(node);
            }

            Err(error) => {
                stopped(running);
                return Err(error);
            }
        }
    }

    Ok((running, nodes))
}

pub fn name_of(program: &str) -> String {
    let entries = vde_programs::all();

    vde_programs::of_a_window(&entries, program)
        .map_or_else(|| program.to_owned(), |entry| entry.name.clone())
}

fn asked_by(program: &str) -> String {
    match name_of(program).as_str() {
        "" => words::program_wants_the_screen().to_owned(),
        name => words::named_wants_the_screen(name),
    }
}

fn filmed(what: &What, has_the_pointer: bool, name: &str) -> Result<(Child, Node), Unshared> {
    const FILMS: &str = "vde-cast";
    const PATIENCE: Duration = Duration::from_secs(10);

    let pass = what.pass();

    let mut child = Command::new(env::current_exe()?.with_file_name(FILMS))
        .args(what.is_cast_by())
        .args(has_the_pointer.then_some("--pointer"))
        .args(["--for", name])
        .envs(pass.as_ref().map(Pass::handed_over))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;

    let line = child
        .stdout
        .take()
        .map_or(Err(Unshared::Gone), |stdout| first_line(stdout, PATIENCE));

    match line.and_then(|line| Node::of(&line).ok_or(Unshared::Gone)) {
        Ok(node) => Ok((child, node)),

        Err(error) => {
            stopped([child]);
            Err(error)
        }
    }
}

pub fn pass_for<'a>(all: impl IntoIterator<Item = &'a ToShare>) -> Option<Pass> {
    let all: Vec<_> = all
        .into_iter()
        .map(|one| match one.seen {
            Seen::Screen => ToCast::Screen(one.id.clone()),
            Seen::Window => ToCast::Window(one.id.clone()),
        })
        .collect();

    Pass::for_these(&all)
        .inspect_err(tells_that_nothing_is_let_in)
        .ok()
}

fn tells_that_nothing_is_let_in(error: &vde_wayland::Error) {
    eprintln!("vde-portal: nothing is let in to what is shared: {error}");
}

fn first_line(of: impl Read + Send + 'static, patience: Duration) -> Result<String, Unshared> {
    let (says, said) = channel();

    thread::spawn(move || {
        let mut line = String::new();

        let read = BufReader::new(of).read_line(&mut line);

        says.send(read.map(|_| line))
    });

    match said.recv_timeout(patience) {
        Ok(line) => Ok(line?),
        Err(_) => Err(Unshared::Silent { patience }),
    }
}

pub fn stopped(running: impl IntoIterator<Item = Child>) {
    for mut child in running {
        let _ = child.kill();
        let _ = child.wait();
    }
}

#[cfg(test)]
mod tests {
    use std::{
        collections::HashMap,
        io,
        os::unix::net::UnixStream,
        path::Path,
        process::{Child, Command},
        sync::Arc,
        thread,
        time::Duration,
    };

    use vde_core::Turn;
    use vde_wayland::{ModeHere, ScreenHere, WindowHere};
    use vde_work::{Shared, SharedRegion};
    use zbus::{Connection, Guid, OwnedVariant, Variant, block_on, connection::Builder};

    use super::{
        EMBEDDED, Node, Open, SCREENS, Session, Sessions, Unshared, VENDOR, VERSION, WINDOWS,
        Wanted, first_line, known_by,
    };
    use crate::{files::Options, strangers};

    fn options(told: Vec<(&str, Variant<'static>)>) -> Options {
        told.into_iter()
            .map(|(name, value)| (name.to_owned(), OwnedVariant::try_from(value).unwrap()))
            .collect::<HashMap<_, _>>()
    }

    fn screen(name: &str) -> ScreenHere {
        ScreenHere {
            name: name.to_owned(),
            ..ScreenHere::default()
        }
    }

    fn window(identifier: &str, title: &str) -> WindowHere {
        WindowHere {
            identifier: identifier.to_owned(),
            title: title.to_owned(),
            app_id: "editor".to_owned(),
        }
    }

    #[test]
    fn only_what_a_program_can_take_is_offered() {
        let of = |kinds: u32| {
            Wanted::of(&options(vec![("types", kinds.into())]))
                .offered(vec![screen("DP-1")], vec![window("vde-1-1", "Notes")])
        };
        let named = |kinds| {
            of(kinds)
                .shown()
                .into_iter()
                .map(|shown| shown.id)
                .collect::<Vec<_>>()
        };

        assert_eq!(named(SCREENS), ["DP-1"]);
        assert_eq!(named(WINDOWS), ["vde-1-1"]);
        assert_eq!(named(SCREENS | WINDOWS | 4), ["DP-1", "vde-1-1"]);
        assert!(of(SCREENS).offers_a_region() && !of(WINDOWS).offers_a_region());
    }

    #[test]
    fn what_was_shared_before_is_found_again_or_all_is_asked_anew() {
        let known = vec![
            "screen\nDP-1".to_owned(),
            "window\neditor\nNotes".to_owned(),
        ];
        let restored = (VENDOR, VERSION, Variant::from(known));
        let wanted = Wanted::of(&options(vec![
            ("types", (SCREENS | WINDOWS).into()),
            ("cursor_mode", EMBEDDED.into()),
            ("restore_data", Variant::from(restored)),
        ]));

        assert!(wanted.has_the_pointer);

        let windows = vec![window("vde-9-2", "Other"), window("vde-9-3", "Notes")];
        let without = wanted.offered(vec![screen("DP-1")], windows[..1].to_vec());
        let offered = wanted.offered(vec![screen("DP-1")], windows);
        let found = wanted.restored_from(&offered).unwrap();

        assert_eq!((found.chosen, found.region), (vec![0, 2], None));
        assert_eq!(wanted.restored_from(&without), None);
        assert_eq!(Wanted::default().restored_from(&offered), None);
    }

    fn lit(name: &str, model: &str, (width, height): (i32, i32), turned: Turn) -> ScreenHere {
        ScreenHere {
            model: model.to_owned(),
            current: Some(ModeHere {
                width,
                height,
                millihertz: 60_000,
            }),
            turned,
            ..screen(name)
        }
    }

    const REGION_OF_THE_SECOND: SharedRegion = SharedRegion {
        screen: 1,
        of: (2560, 1440),
        at: (100, 200),
        size: (1280, 720),
    };

    #[test]
    fn a_region_comes_back_only_to_the_same_screen_in_the_same_size() {
        let wanted = |restored| Wanted {
            kinds: SCREENS,
            restored,
            ..Wanted::default()
        };
        let left = || lit("DP-1", "Lumen 27", (1920, 1080), Turn::Upright);
        let right = |model, size, turned| lit("DP-2", model, size, turned);
        let here = |screens| wanted(Vec::new()).offered(screens, Vec::new());

        let chosen = here(vec![
            left(),
            right("Northwind", (2560, 1440), Turn::Upright),
        ])
        .chosen(&Shared {
            region: Some(REGION_OF_THE_SECOND),
            ..Shared::default()
        });
        let known = known_by(&chosen);
        let comes_back = |screens| wanted(known.clone()).restored_from(&here(screens));

        assert_eq!(known.len(), 1);
        assert_eq!(
            comes_back(vec![
                left(),
                right("Northwind", (2560, 1440), Turn::Upright)
            ])
            .unwrap()
            .region,
            Some(REGION_OF_THE_SECOND)
        );
        assert_eq!(
            comes_back(vec![right("Northwind", (1440, 2560), Turn::Quarter)])
                .unwrap()
                .region,
            Some(SharedRegion {
                screen: 0,
                ..REGION_OF_THE_SECOND
            })
        );

        for gone in [
            vec![left()],
            vec![right("Another", (2560, 1440), Turn::Upright)],
            vec![right("Northwind", (1920, 1080), Turn::Upright)],
            vec![right("Northwind", (2560, 1440), Turn::Quarter)],
        ] {
            assert_eq!(comes_back(gone), None);
        }
    }

    #[test]
    fn a_region_that_is_past_its_screen_or_of_a_window_is_no_choice() {
        let wanted = Wanted {
            kinds: SCREENS | WINDOWS,
            ..Wanted::default()
        };
        let offered = wanted.offered(
            vec![screen("DP-1"), screen("DP-2")],
            vec![window("vde-1-1", "Notes")],
        );

        for region in [
            SharedRegion {
                at: (2000, 200),
                ..REGION_OF_THE_SECOND
            },
            SharedRegion {
                size: (0, 10),
                ..REGION_OF_THE_SECOND
            },
            SharedRegion {
                screen: 2,
                ..REGION_OF_THE_SECOND
            },
        ] {
            let answer = Shared {
                region: Some(region),
                ..Shared::default()
            };

            assert_eq!(offered.chosen(&answer), []);
        }
    }

    #[test]
    fn a_program_is_told_nothing_of_where_its_region_lies() {
        let wanted = Wanted {
            kinds: SCREENS,
            ..Wanted::default()
        };
        let chosen = wanted
            .offered(vec![screen("DP-1"), screen("DP-2")], Vec::new())
            .chosen(&Shared {
                region: Some(REGION_OF_THE_SECOND),
                ..Shared::default()
            });
        let node = Node {
            id: 31,
            serial: 33,
            size: (1280, 720),
        };

        let (_, told) = node.told(&chosen[0]);
        let said = format!("{told:?}");

        assert!(!told.contains_key("position"));

        for hidden in ["DP-2", "2560", "1440", "200"] {
            assert!(!said.contains(hidden), "{said}");
        }
    }

    fn film() -> (Child, String) {
        let child = Command::new("sleep").arg("60").spawn().unwrap();
        let runs_at = format!("/proc/{}", child.id());

        (child, runs_at)
    }

    #[test]
    fn nothing_films_for_a_program_that_is_gone_or_asked_anew() {
        let sessions = Sessions::default();
        let (late, late_at) = film();

        assert!(!sessions.runs("one", vec![late]));
        assert!(!Path::new(&late_at).exists());

        sessions
            .0
            .lock()
            .insert("one".to_owned(), Session::default());

        let ((first, first_at), (second, second_at)) = (film(), film());

        assert!(sessions.runs("one", vec![first]));
        assert!(sessions.runs("one", vec![second]));
        assert!(!Path::new(&first_at).exists());
        assert!(Path::new(&second_at).exists());

        sessions.end("one");

        assert!(!Path::new(&second_at).exists());
    }

    #[test]
    fn a_film_that_never_begins_is_given_up_on() {
        let (reads, says) = io::pipe().unwrap();

        assert!(matches!(
            first_line(reads, Duration::from_millis(10)),
            Err(Unshared::Silent { .. })
        ));

        drop(says);

        assert_eq!(
            first_line(&b"31 33\nmore"[..], Duration::from_secs(5)).unwrap(),
            "31 33\n"
        );
    }

    #[test]
    fn a_node_is_read_from_what_films_it() {
        assert_eq!(
            Node::of("31 33 1280 800\n"),
            Some(Node {
                id: 31,
                serial: 33,
                size: (1280, 800),
            })
        );
        assert_eq!(Node::of(""), None);
    }

    #[test]
    fn only_the_portal_closes_a_shared_session() {
        const SESSION: &str = "/org/freedesktop/portal/desktop/session/1_1/cast";
        const CLOSE: (&str, &str, &str) = (SESSION, "org.freedesktop.impl.portal.Session", "Close");

        let sessions = Arc::<Sessions>::default();
        let (ours, theirs) = UnixStream::pair().unwrap();
        let served = Arc::clone(&sessions);

        let server = thread::spawn(move || {
            let builder = Builder::unix_stream(theirs)
                .server(Guid::generate())
                .p2p()
                .serve_at(SESSION, Open { sessions: served });

            block_on(builder.build()).unwrap()
        });
        let client: Connection = block_on(Builder::unix_stream(ours).p2p().build()).unwrap();
        let _server = server.join().unwrap();

        sessions
            .0
            .lock()
            .insert(SESSION.to_owned(), Session::default());

        strangers::asked_by(&client, ":1.66", CLOSE, &());

        assert!(sessions.0.lock().contains_key(SESSION));

        block_on(client.call_method(None::<&str>, CLOSE.0, Some(CLOSE.1), CLOSE.2, &())).unwrap();

        assert!(!sessions.0.lock().contains_key(SESSION));
    }
}
