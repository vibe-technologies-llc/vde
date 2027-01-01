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
use vde_wayland::{Pass, ScreenHere, ToCast, WindowHere, screens_here, windows_here};
use vde_work::{Asked, Seen, Shared, Sharing, ToShare};
use zbus::{
    Connection, ObjectPath, ObjectServer, OwnedObjectPath, OwnedVariant, Variant, block_on,
    interface, message::Header, object_server::SignalEmitter,
};

use crate::{
    asker::is_the_portal,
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

pub type Restored = (String, u32, OwnedVariant);

#[derive(Debug, Default)]
pub struct Session {
    pub wanted: Wanted,
    pub running: Vec<Child>,
    pub remoting: Option<Remoting>,
    pub sending: Option<Sending>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Wanted {
    pub kinds: u32,
    pub takes_several: bool,
    pub has_the_pointer: bool,
    pub lasts: u32,
    pub restored: Vec<String>,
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

    pub fn all(
        &self,
        screens: Vec<ScreenHere>,
        windows: Vec<WindowHere>,
    ) -> Vec<(ToShare, String)> {
        let screens = screens
            .into_iter()
            .filter(|_| self.kinds & SCREENS != 0)
            .enumerate()
            .map(|(place, screen)| {
                let shown = ToShare {
                    seen: Seen::Screen,
                    id: screen.name.clone(),
                    name: if screen.model.is_empty() {
                        words::screen_numbered(place + 1)
                    } else {
                        screen.model.clone()
                    },
                    about: match screen.current {
                        Some(mode) => {
                            format!("{} · {} × {}", screen.name, mode.width, mode.height)
                        }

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

    pub fn restored_from(&self, all: &[(ToShare, String)]) -> Option<Vec<usize>> {
        if self.restored.is_empty() {
            return None;
        }

        self.restored
            .iter()
            .map(|known| all.iter().position(|(_, known_by)| known_by == known))
            .collect()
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

    pub fn told(self, of: &(ToShare, String)) -> (u32, HashMap<&'static str, Variant<'static>>) {
        let kind = match of.0.seen {
            Seen::Screen => SCREENS,
            Seen::Window => WINDOWS,
        };

        (
            self.id,
            HashMap::from([
                ("size", Variant::from(self.size)),
                ("source_type", Variant::from(kind)),
                ("id", Variant::from(of.0.id.clone())),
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
        #[zbus(object_server)] server: &ObjectServer,
    ) {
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
    let all = wanted.all(screens_here()?, windows_here()?);
    let restored = wanted.restored_from(&all);
    let is_restored = restored.is_some();

    let answer = match restored {
        Some(chosen) => Some(Shared {
            chosen,
            is_remembered: true,
            is_controlled: false,
        }),
        None => Sharing {
            title: asked_by(program),
            program: program.to_owned(),
            all: all.iter().map(|(shown, _)| shown.clone()).collect(),
            takes_several: wanted.takes_several,
            can_be_remembered: wanted.lasts > 0,
            controls: 0,
            sends: 0,
        }
        .put_to_one_who_has(
            pass_for(all.iter().map(|(shown, _)| shown))
                .as_ref()
                .map(Pass::handed_over),
            asked,
        )?,
    };
    let Some(answer) = answer.filter(|answer| !answer.chosen.is_empty()) else {
        return Ok(None);
    };
    let chosen: Vec<&(ToShare, String)> = answer
        .chosen
        .iter()
        .filter_map(|chosen| all.get(*chosen))
        .collect();
    let (running, nodes) = filmed_each(&chosen, wanted.has_the_pointer)?;

    let streams: Vec<_> = nodes
        .into_iter()
        .zip(&chosen)
        .map(|(node, one)| node.told(one))
        .collect();

    let mut results = HashMap::from([("streams", Variant::from(streams))]);

    if answer.is_remembered || is_restored {
        let known: Vec<String> = chosen.iter().map(|(_, known)| known.clone()).collect();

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

pub fn filmed_each(
    chosen: &[&(ToShare, String)],
    has_the_pointer: bool,
) -> Result<(Vec<Child>, Vec<Node>), Unshared> {
    let (mut running, mut nodes) = (Vec::new(), Vec::new());

    for one in chosen {
        match filmed(&one.0, has_the_pointer) {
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

fn filmed(what: &ToShare, has_the_pointer: bool) -> Result<(Child, Node), Unshared> {
    const FILMS: &str = "vde-cast";
    const PATIENCE: Duration = Duration::from_secs(10);

    let kind = match what.seen {
        Seen::Screen => "screen",
        Seen::Window => "window",
    };
    let pass = pass_for([what]);

    let mut child = Command::new(env::current_exe()?.with_file_name(FILMS))
        .args([kind, &what.id])
        .args(has_the_pointer.then_some("--pointer"))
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
        .inspect_err(|error| eprintln!("vde-portal: nothing is let in to what is shared: {error}"))
        .ok()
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
        path::Path,
        process::{Child, Command},
        time::Duration,
    };

    use vde_wayland::{ScreenHere, WindowHere};
    use zbus::{OwnedVariant, Variant};

    use super::{
        EMBEDDED, Node, SCREENS, Session, Sessions, Unshared, VENDOR, VERSION, WINDOWS, Wanted,
        first_line,
    };
    use crate::files::Options;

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
                .all(vec![screen("DP-1")], vec![window("vde-1-1", "Notes")])
                .into_iter()
                .map(|(shown, _)| shown.id)
                .collect::<Vec<_>>()
        };

        assert_eq!(of(SCREENS), ["DP-1"]);
        assert_eq!(of(WINDOWS), ["vde-1-1"]);
        assert_eq!(of(SCREENS | WINDOWS | 4), ["DP-1", "vde-1-1"]);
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
        let all = wanted.all(vec![screen("DP-1")], windows);

        assert_eq!(wanted.restored_from(&all), Some(vec![0, 2]));
        assert_eq!(wanted.restored_from(&all[..2]), None);
        assert_eq!(Wanted::default().restored_from(&all), None);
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
}
