use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    sync::Arc,
    thread,
    time::Duration,
};

use parking_lot::Mutex;
use vde_config::{AskedFor, Bindings, GlobalShortcuts as Permitted, Settings};
use vde_core::Chord;
use vde_wayland::{AskedKey, AskedKeys, Listening};
use vde_work::{Asked, ToStrike, WantsKeys};
use zbus::{
    Connection, ObjectPath, ObjectServer, OwnedObjectPath, Variant, block_on, interface,
    message::Header,
};

use crate::{
    asker::is_the_portal,
    files::{self, Options, Results},
    service::{Answered, PLACE, answered, done_in_turn},
    sharing::name_of,
    words,
};

const SHORTCUTS: &str = "org.freedesktop.impl.portal.GlobalShortcuts";

type SentKeys = Vec<(String, HashMap<&'static str, Variant<'static>>)>;
type Known = BTreeMap<String, AskedFor>;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Session {
    program: String,
    ids: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Given {
    keys: Bindings,
    may: Permitted,
}

#[derive(Debug, Default)]
struct Heard {
    sessions: HashMap<String, Session>,
    refused: BTreeSet<String>,
    listening: Option<Listening>,
    is_heard: bool,
}

#[derive(Debug, Default)]
pub struct Keys(Mutex<Heard>);

pub struct GlobalShortcuts(pub Arc<Keys>);

struct Open {
    keys: Arc<Keys>,
}

#[derive(Debug, thiserror::Error)]
enum NotGiven {
    #[error("nobody could be asked")]
    NotAsked(#[from] std::io::Error),
    #[error("what was given is not kept")]
    NotKept(#[from] vde_config::Error),
}

impl From<&Settings> for Given {
    fn from(settings: &Settings) -> Self {
        Self {
            keys: settings.keys.clone(),
            may: settings.global_shortcuts.clone(),
        }
    }
}

impl Given {
    fn to(&self, program: &str) -> Option<&Known> {
        self.keys
            .asked
            .get(program)
            .filter(|_| self.may.programs.get(program) != Some(&false))
    }
}

impl Heard {
    fn settles(&mut self, may: &Permitted) {
        let refused: BTreeSet<String> = may
            .programs
            .iter()
            .filter(|(_, may)| !**may)
            .map(|(program, _)| program.clone())
            .collect();

        if refused == self.refused {
            return;
        }

        if let Some(listening) = &self.listening {
            for program in refused.difference(&self.refused) {
                listening.listens_no_more(program);
            }
        }

        self.refused = refused;
        self.listen();
    }

    fn end(&mut self, session: &str) {
        let Some(ended) = self.sessions.remove(session) else {
            return;
        };

        let is_there_again = self
            .sessions
            .values()
            .any(|session| session.program == ended.program);

        if !is_there_again && let Some(listening) = &self.listening {
            listening.listens_no_more(&ended.program);
        }
    }

    fn listen(&self) {
        let Some(listening) = &self.listening else {
            return;
        };

        let may_hear = self
            .sessions
            .values()
            .filter(|session| !self.refused.contains(&session.program));

        for session in may_hear {
            for id in &session.ids {
                listening.listens(&session.program, id);
            }
        }
    }

    fn that_hear(&self, program: &str, id: &str) -> Vec<String> {
        self.sessions
            .iter()
            .filter(|(_, session)| {
                session.program == program
                    && !self.refused.contains(program)
                    && session.ids.iter().any(|known| known == id)
            })
            .map(|(name, _)| name.clone())
            .collect()
    }
}

impl Keys {
    fn begins(self: &Arc<Self>, session: String, program: String, bus: &Connection) {
        let mut heard = self.0.lock();

        heard.sessions.insert(
            session,
            Session {
                program,
                ids: Vec::new(),
            },
        );

        if !std::mem::replace(&mut heard.is_heard, true) {
            let (keys, bus) = (Arc::clone(self), bus.clone());

            thread::spawn(move || keys.hears_for_ever(&bus));
        }
    }

    fn hears_for_ever(&self, bus: &Connection) {
        const UNTIL_ANOTHER_IS_THERE: Duration = Duration::from_millis(500);

        loop {
            if let Err(error) = self.hears(bus) {
                eprintln!("vde-portal: no keys are heard for programs for now: {error}");
            }

            self.0.lock().listening = None;
            thread::sleep(UNTIL_ANOTHER_IS_THERE);
        }
    }

    fn hears(&self, bus: &Connection) -> vde_wayland::Result<()> {
        let mut keys = AskedKeys::heard()?;

        {
            let mut heard = self.0.lock();

            heard.listening = Some(keys.listening());
            heard.listen();
        }

        loop {
            for key in keys.wait()? {
                self.tells(&key, bus);
            }
        }
    }

    fn tells(&self, key: &AskedKey, bus: &Connection) {
        let signal = if key.is_pressed {
            "Activated"
        } else {
            "Deactivated"
        };
        let told: HashMap<&str, Variant<'_>> = key
            .token
            .iter()
            .map(|token| ("activation_token", Variant::from(token.as_str())))
            .collect();
        let sessions = self.0.lock().that_hear(&key.program, &key.id);

        for session in sessions {
            let Ok(path) = ObjectPath::try_from(session.as_str()) else {
                continue;
            };

            let _ = block_on(bus.emit_signal(
                None::<&str>,
                PLACE,
                SHORTCUTS,
                signal,
                &(path, key.id.as_str(), u64::from(key.time), &told),
            ));
        }
    }

    pub fn changed(&self, before: &Given, after: &Given, bus: &Connection) {
        self.0.lock().settles(&after.may);

        if before.keys.asked == after.keys.asked && before.may == after.may {
            return;
        }

        let sessions = self.0.lock().sessions.clone();
        let nothing = Known::new();

        for (name, session) in sessions {
            let of = |given: &'_ Given| {
                told(given.to(&session.program).unwrap_or(&nothing), &session.ids)
            };
            let after = of(after);

            if session.ids.is_empty() || of(before) == after {
                continue;
            }

            if let Ok(path) = ObjectPath::try_from(name.as_str()) {
                let _ = block_on(bus.emit_signal(
                    None::<&str>,
                    PLACE,
                    SHORTCUTS,
                    "ShortcutsChanged",
                    &(path, after),
                ));
            }
        }
    }

    fn program_of(&self, session: &str) -> Option<String> {
        self.0
            .lock()
            .sessions
            .get(session)
            .map(|session| session.program.clone())
    }

    fn binds(&self, session: &str, ids: Vec<String>) -> bool {
        let mut heard = self.0.lock();

        let Some(session) = heard.sessions.get_mut(session) else {
            return false;
        };

        session.ids = ids;
        heard.listen();
        true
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
            self.keys.0.lock().end(path.as_str());

            let _ = server.remove::<Self, _>(path).await;
        }
    }

    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        1
    }
}

#[interface(name = "org.freedesktop.impl.portal.GlobalShortcuts")]
impl GlobalShortcuts {
    #[allow(clippy::too_many_arguments)]
    async fn create_session(
        &self,
        _handle: OwnedObjectPath,
        session_handle: OwnedObjectPath,
        app_id: String,
        _options: Options,
        #[zbus(object_server)] server: &ObjectServer,
        #[zbus(connection)] bus: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) -> (u32, Results) {
        if !is_the_portal(bus, &header).await {
            return (Answered::Failed as u32, Results::new());
        }

        let name = session_handle.to_string();
        let handle: ObjectPath<'_> = session_handle.into();
        let session = Open {
            keys: Arc::clone(&self.0),
        };

        if !matches!(server.at(&handle, session).await, Ok(None)) {
            return (Answered::Failed as u32, Results::new());
        }

        self.0.begins(name, app_id, bus);
        (Answered::Chosen as u32, Results::new())
    }

    #[allow(clippy::too_many_arguments)]
    async fn bind_shortcuts(
        &self,
        handle: OwnedObjectPath,
        session_handle: OwnedObjectPath,
        shortcuts: Vec<(String, Options)>,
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
        let Some(program) = self.0.program_of(&session) else {
            return (Answered::Failed as u32, Results::new());
        };
        let ids: Vec<String> = shortcuts.iter().map(|(id, _)| id.clone()).collect();
        let given = done_in_turn(server, handle, move |asked| {
            given_to(&program, &shortcuts, asked)
        });

        match given.await {
            Ok(Some(known)) => {
                let shortcuts = told(&known, &ids);

                if self.0.binds(&session, ids) {
                    (Answered::Chosen as u32, results_of(shortcuts))
                } else {
                    (Answered::Cancelled as u32, Results::new())
                }
            }

            Ok(None) => (Answered::Cancelled as u32, Results::new()),
            Err(error) => answered(Err(error)),
        }
    }

    async fn list_shortcuts(
        &self,
        _handle: OwnedObjectPath,
        session_handle: OwnedObjectPath,
        #[zbus(connection)] bus: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) -> (u32, Results) {
        if !is_the_portal(bus, &header).await {
            return (Answered::Failed as u32, Results::new());
        }

        let session = self
            .0
            .0
            .lock()
            .sessions
            .get(session_handle.as_str())
            .cloned();
        let Some(Session { program, ids }) = session else {
            return (Answered::Failed as u32, Results::new());
        };
        let known = smol::unblock(move || {
            Given::from(&Settings::load().unwrap_or_default())
                .to(&program)
                .cloned()
                .unwrap_or_default()
        })
        .await;

        let ids = if ids.is_empty() {
            known.keys().cloned().collect()
        } else {
            ids
        };

        (Answered::Chosen as u32, results_of(told(&known, &ids)))
    }

    async fn configure_shortcuts(
        &self,
        _session_handle: OwnedObjectPath,
        _parent_window: String,
        options: Options,
        #[zbus(connection)] bus: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) {
        const SETTINGS: &str = "vde-settings";

        if !is_the_portal(bus, &header).await {
            return;
        }

        let token = files::said::<String>(&options, "activation_token")
            .map(|token| ("XDG_ACTIVATION_TOKEN", token));

        if let Some(mut settings) = vde_programs::own(SETTINGS) {
            settings.command = format!("{} --page Shortcuts", settings.command);

            if let Err(error) = vde_programs::begin(&settings, token.as_slice()) {
                eprintln!("vde-portal: the settings of the keys are not shown: {error}");
            }
        }
    }

    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        2
    }
}

fn given_to(
    program: &str,
    shortcuts: &[(String, Options)],
    asked: &Asked,
) -> Result<Option<Known>, NotGiven> {
    let settings = Settings::load()?;
    let may = settings.global_shortcuts.programs.get(program).copied();

    if may == Some(false) {
        return Ok(None);
    }

    let mut known = settings
        .keys
        .asked
        .get(program)
        .cloned()
        .unwrap_or_default();

    let unknown = wished_for(shortcuts, &known, &settings.keys);

    if unknown.is_empty() {
        return Ok(Some(known));
    }

    let keys = if may == Some(true) {
        unknown.iter().map(|(_, wanted)| wanted.keys).collect()
    } else {
        let Some(given) = wanting(program, &unknown).put(asked)? else {
            return Ok(None);
        };

        given.keys
    };
    let given: Known = unknown
        .into_iter()
        .zip(keys)
        .map(|((id, ToStrike { about, .. }), keys)| (id, AskedFor { about, keys }))
        .collect();

    Settings::change(|settings| {
        for (id, asked) in &given {
            settings.keys.ask(program, id, asked.clone());
        }
    })?;
    known.extend(given);
    Ok(Some(known))
}

fn wanting(program: &str, unknown: &[(String, ToStrike)]) -> WantsKeys {
    WantsKeys {
        title: match name_of(program).as_str() {
            "" => words::program_wants_keys().to_owned(),
            name => words::named_wants_keys(name),
        },
        all: unknown.iter().map(|(_, wanted)| wanted.clone()).collect(),
    }
}

fn wished_for(
    shortcuts: &[(String, Options)],
    known: &Known,
    keys: &Bindings,
) -> Vec<(String, ToStrike)> {
    let mut wished: Vec<(String, ToStrike)> = Vec::new();

    for (id, options) in shortcuts {
        if known.contains_key(id) || wished.iter().any(|(other, _)| other == id) {
            continue;
        }

        let chord = files::said::<String>(options, "preferred_trigger")
            .and_then(|trigger| chord_of(&trigger))
            .filter(|chord| {
                let is_wished = wished.iter().any(|(_, other)| other.keys == Some(*chord));

                !is_wished && !chord.is_needed_to_type() && keys.taken(*chord).is_none()
            });
        let about = files::said::<String>(options, "description")
            .filter(|about| !about.trim().is_empty())
            .unwrap_or_else(|| id.clone());

        wished.push((id.clone(), ToStrike { about, keys: chord }));
    }

    wished
}

fn chord_of(trigger: &str) -> Option<Chord> {
    const CALLED: [(&str, &str); 12] = [
        ("logo", "super"),
        ("return", "enter"),
        ("prior", "page-up"),
        ("next", "page-down"),
        ("page_up", "page-up"),
        ("page_down", "page-down"),
        ("comma", ","),
        ("period", "."),
        ("slash", "/"),
        ("grave", "`"),
        ("semicolon", ";"),
        ("minus", "minus"),
    ];

    let keys: Vec<String> = trigger
        .split('+')
        .map(|key| {
            let key = key.trim().to_lowercase();

            CALLED
                .iter()
                .find(|(name, _)| *name == key)
                .map_or(key, |(_, ours)| (*ours).to_owned())
        })
        .collect();

    keys.join("+").parse().ok()
}

fn told(known: &Known, ids: &[String]) -> SentKeys {
    ids.iter()
        .filter_map(|id| {
            let AskedFor { about, keys } = known.get(id)?;
            let trigger = keys.map_or_else(String::new, Chord::told);

            Some((
                id.clone(),
                HashMap::from([
                    ("description", Variant::from(about.clone())),
                    ("trigger_description", Variant::from(trigger)),
                ]),
            ))
        })
        .collect()
}

fn results_of(shortcuts: SentKeys) -> Results {
    HashMap::from([("shortcuts", Variant::from(shortcuts))])
}

#[cfg(test)]
mod tests {
    use std::{collections::HashMap, os::unix::net::UnixStream, sync::Arc, thread};

    use vde_config::{AskedFor, Bindings, Settings};
    use zbus::{Connection, Guid, OwnedVariant, Variant, block_on, connection::Builder};

    use super::{Given, Heard, Known, Open, Session, chord_of, told, wished_for};
    use crate::{files::Options, strangers};

    fn wish(id: &str, about: &str, trigger: &str) -> (String, Options) {
        let said = |text: &str| OwnedVariant::try_from(Variant::from(text.to_owned())).unwrap();

        (
            id.to_owned(),
            HashMap::from([
                ("description".to_owned(), said(about)),
                ("preferred_trigger".to_owned(), said(trigger)),
            ]),
        )
    }

    #[test]
    fn a_trigger_is_read_as_others_write_it() {
        for (trigger, chord) in [
            ("CTRL+SHIFT+a", "ctrl+shift+a"),
            ("LOGO+Return", "super+enter"),
            ("ALT+Page_Up", "alt+page-up"),
            ("F9", "f9"),
        ] {
            assert_eq!(chord_of(trigger), chord.parse().ok(), "{trigger}");
        }

        assert_eq!(chord_of("NUM+Nothing"), None);
    }

    #[test]
    fn only_what_is_not_known_is_asked_for_with_the_keys_that_are_free() {
        let known = Known::from([("known".to_owned(), AskedFor::default())]);
        let shortcuts = [
            wish("known", "Known", "F9"),
            wish("talk", "Push to talk", "CTRL+SHIFT+t"),
            wish("mute", "", "CTRL+SHIFT+t"),
            wish("lock", "Lock it", "LOGO+l"),
            wish("letter", "A letter", "k"),
        ];

        let wished = wished_for(&shortcuts, &known, &Bindings::default());
        let keys: Vec<_> = wished
            .iter()
            .map(|(id, wanted)| (id.as_str(), wanted.about.as_str(), wanted.keys))
            .collect();

        assert_eq!(
            keys,
            [
                ("talk", "Push to talk", "ctrl+shift+t".parse().ok()),
                ("mute", "mute", None),
                ("lock", "Lock it", None),
                ("letter", "A letter", None),
            ]
        );
    }

    #[test]
    fn a_key_reaches_every_session_of_the_program_that_wants_it() {
        let session = |program: &str, ids: &[&str]| Session {
            program: program.to_owned(),
            ids: ids.iter().map(|id| (*id).to_owned()).collect(),
        };
        let mut heard = Heard::default();

        heard
            .sessions
            .insert("/one".to_owned(), session("talk", &["mute"]));
        heard
            .sessions
            .insert("/two".to_owned(), session("other", &["mute"]));

        assert_eq!(heard.that_hear("talk", "mute"), ["/one"]);
        assert!(heard.that_hear("talk", "loud").is_empty());

        heard.end("/one");

        assert!(heard.that_hear("talk", "mute").is_empty());
    }

    #[test]
    fn a_program_that_is_blocked_hears_no_keys_and_is_told_of_none_until_it_is_allowed() {
        const TALK: &str = "org.example.Talk";

        let mut settings = Settings::default();
        let mut heard = Heard::default();

        settings.keys.ask(TALK, "mute", AskedFor::default());
        heard.sessions.insert(
            "/one".to_owned(),
            Session {
                program: TALK.to_owned(),
                ids: vec!["mute".to_owned()],
            },
        );

        for (may, hears) in [(Some(false), false), (Some(true), true), (None, true)] {
            settings.global_shortcuts.programs =
                may.map(|may| (TALK.to_owned(), may)).into_iter().collect();
            heard.settles(&settings.global_shortcuts);

            assert_eq!(!heard.that_hear(TALK, "mute").is_empty(), hears, "{may:?}");
            assert_eq!(Given::from(&settings).to(TALK).is_some(), hears, "{may:?}");
        }
    }

    #[test]
    fn programs_are_told_which_keys_they_have() {
        let known = Known::from([(
            "talk".to_owned(),
            AskedFor {
                about: "Push to talk".to_owned(),
                keys: "ctrl+f9".parse().ok(),
            },
        )]);
        let told = told(&known, &["talk".to_owned(), "gone".to_owned()]);

        assert_eq!(told.len(), 1);
        assert_eq!(told[0].1["trigger_description"], Variant::from("Ctrl + F9"));
    }

    #[test]
    fn only_the_portal_closes_a_shortcut_session() {
        const SESSION: &str = "/org/freedesktop/portal/desktop/session/1_1/keys";
        const CLOSE: (&str, &str, &str) = (SESSION, "org.freedesktop.impl.portal.Session", "Close");

        let keys = Arc::<super::Keys>::default();
        let (ours, theirs) = UnixStream::pair().unwrap();
        let served = Arc::clone(&keys);

        let server = thread::spawn(move || {
            let builder = Builder::unix_stream(theirs)
                .server(Guid::generate())
                .p2p()
                .serve_at(SESSION, Open { keys: served });

            block_on(builder.build()).unwrap()
        });
        let client: Connection = block_on(Builder::unix_stream(ours).p2p().build()).unwrap();
        let _server = server.join().unwrap();

        keys.0
            .lock()
            .sessions
            .insert(SESSION.to_owned(), Session::default());

        strangers::asked_by(&client, ":1.66", CLOSE, &());

        assert!(keys.0.lock().sessions.contains_key(SESSION));

        block_on(client.call_method(None::<&str>, CLOSE.0, Some(CLOSE.1), CLOSE.2, &())).unwrap();

        assert!(!keys.0.lock().sessions.contains_key(SESSION));
    }
}
