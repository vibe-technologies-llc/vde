use std::{
    collections::HashMap,
    env, fs,
    future::poll_fn,
    io::{self, BufRead, BufReader, Read, Write},
    net::Shutdown,
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc,
        mpsc::{Receiver, Sender, channel},
    },
    task::{Poll, Waker},
    thread,
};

use parking_lot::Mutex;
use rustix::process::getuid;
use vde_core::Secret;
use zbus::{
    Connection, DBusError, MatchRule, OwnedVariant, Variant, block_on,
    connection::Builder,
    interface,
    message::{Header, Type},
};
use zeroize::Zeroizing;

use crate::{
    patience::Patience,
    signals::{heard, is_owner},
};

const POLKIT: &str = "org.freedesktop.PolicyKit1";
const AUTHORITY_AT: &str = "/org/freedesktop/PolicyKit1/Authority";
const AUTHORITY: &str = "org.freedesktop.PolicyKit1.Authority";
const AGENT_AT: &str = "/vde/consent";

type Subject<'a> = (&'a str, HashMap<&'a str, Variant<'a>>);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Person {
    pub name: String,
    number: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Heard {
    Wants { asked: String, is_secret: bool },
    Says(String),
    Warns(String),
    Wrong,
    Unreachable(String),
    Over,
}

#[derive(Debug)]
pub struct Consent {
    pub about: String,
    pub action: String,
    pub program: Option<String>,
    pub people: Vec<Person>,
    pub heard: Receiver<Heard>,
    pub reply: Reply,
}

#[derive(Clone, Debug)]
pub struct Reply {
    shows: Sender<()>,
    says: Sender<Said>,
    end: End,
}

#[derive(Clone, Debug)]
enum Said {
    Secret(Secret),
    As(Person),
}

#[derive(Clone, Debug, Default)]
struct End(Arc<Mutex<Ending>>);

#[derive(Debug, Default)]
struct Ending {
    is_granted: Option<bool>,
    waker: Option<Waker>,
    line: Option<UnixStream>,
}

#[derive(Debug, DBusError)]
#[zbus(prefix = "org.freedesktop.PolicyKit1.Error")]
enum Refused {
    #[zbus(error)]
    ZBus(zbus::Error),
    Cancelled(String),
    Failed(String),
}

struct Agent<T> {
    asks: T,
    open: Mutex<HashMap<String, (End, Sender<Heard>)>>,
}

struct Helper {
    lines: Box<dyn BufRead + Send>,
    into: Box<dyn Write + Send>,
}

enum Next {
    Granted,
    Again,
    As(Person),
    Nothing,
    Stuck(String),
}

impl Person {
    pub const fn of(name: String, number: u32) -> Self {
        Self { name, number }
    }
}

impl Reply {
    pub fn to_nobody() -> Self {
        Self {
            shows: channel().0,
            says: channel().0,
            end: End::default(),
        }
    }

    pub fn is_shown(&self) {
        let _ = self.shows.send(());
    }

    pub fn secret(&self, secret: Secret) {
        let _ = self.says.send(Said::Secret(secret));
    }

    pub fn answers_as(&self, person: Person) {
        let _ = self.says.send(Said::As(person));

        self.end.hang_up();
    }

    pub fn gives_up(&self) {
        self.end.comes(false);
    }
}

impl End {
    fn comes(&self, is_granted: bool) {
        let waker = {
            let mut ending = self.0.lock();

            ending.is_granted.get_or_insert(is_granted);
            ending.waker.take()
        };

        self.hang_up();

        if let Some(waker) = waker {
            waker.wake();
        }
    }

    fn is_there(&self) -> bool {
        self.0.lock().is_granted.is_some()
    }

    fn hang_up(&self) {
        if let Some(line) = self.0.lock().line.take() {
            let _ = line.shutdown(Shutdown::Both);
        }
    }

    async fn awaited(&self) -> bool {
        poll_fn(|context| {
            let mut ending = self.0.lock();

            match ending.is_granted {
                Some(is_granted) => Poll::Ready(is_granted),

                None => {
                    ending.waker = Some(context.waker().clone());
                    Poll::Pending
                }
            }
        })
        .await
    }
}

#[interface(name = "org.freedesktop.PolicyKit1.AuthenticationAgent")]
impl<T: Fn(Consent) -> bool + Send + Sync + 'static> Agent<T> {
    #[allow(clippy::too_many_arguments)]
    async fn begin_authentication(
        &self,
        action_id: String,
        message: String,
        _icon_name: String,
        details: HashMap<String, String>,
        cookie: String,
        identities: Vec<(String, HashMap<String, OwnedVariant>)>,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] bus: &Connection,
    ) -> Result<(), Refused> {
        if !is_owner(&header, bus, POLKIT).await {
            return Err(Refused::Failed("only polkit asks here".to_owned()));
        }

        let people = people_in(&identities);
        let Some(first) = people.first().cloned() else {
            return Err(Refused::Failed("nobody may allow it".to_owned()));
        };
        let end = End::default();
        let (tells, heard) = channel();
        let (says, said) = channel();
        let (shows, shown) = channel();

        let consent = Consent {
            about: message,
            action: action_id,
            program: program_in(&details),
            people,
            heard,
            reply: Reply {
                shows,
                says,
                end: end.clone(),
            },
        };

        self.open
            .lock()
            .insert(cookie.clone(), (end.clone(), tells.clone()));

        if (self.asks)(consent) {
            let (end, cookie) = (end.clone(), cookie.clone());

            thread::spawn(move || {
                let Some(person) = once_shown(first, &shown, &said) else {
                    return end.comes(false);
                };

                talk(person, &cookie, &tells, &said, &end);
            });
        } else {
            end.comes(false);
        }

        let is_granted = end.awaited().await;

        self.open.lock().remove(&cookie);

        if is_granted {
            Ok(())
        } else {
            Err(Refused::Cancelled("the person did not want it".to_owned()))
        }
    }

    async fn cancel_authentication(
        &self,
        cookie: String,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] bus: &Connection,
    ) {
        if !is_owner(&header, bus, POLKIT).await {
            return;
        }

        if let Some((end, tells)) = self.open.lock().get(&cookie) {
            let _ = tells.send(Heard::Over);

            end.comes(false);
        }
    }
}

impl Helper {
    fn reached(person: &Person, cookie: &str, end: &End) -> io::Result<Self> {
        const SOCKET: &str = "/run/polkit/agent-helper.socket";

        let mut helper = match UnixStream::connect(SOCKET) {
            Ok(stream) => {
                let mut helper = Self {
                    lines: Box::new(BufReader::new(stream.try_clone()?)),
                    into: Box::new(stream.try_clone()?),
                };

                end.0.lock().line = Some(stream);
                writeln!(helper.into, "{}", person.name)?;
                helper
            }

            Err(_) => Self::started(person)?,
        };

        writeln!(helper.into, "{cookie}")?;
        helper.into.flush()?;
        Ok(helper)
    }

    fn started(person: &Person) -> io::Result<Self> {
        const PLACES: [&str; 3] = [
            "/usr/lib/polkit-1/polkit-agent-helper-1",
            "/usr/libexec/polkit-agent-helper-1",
            "/usr/lib/policykit-1/polkit-agent-helper-1",
        ];

        let program = PLACES
            .into_iter()
            .find(|place| Path::new(place).is_file())
            .ok_or(io::ErrorKind::NotFound)?;
        let mut child = Command::new(program)
            .arg(&person.name)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;

        let (Some(lines), Some(into)) = (child.stdout.take(), child.stdin.take()) else {
            return Err(io::ErrorKind::BrokenPipe.into());
        };

        thread::spawn(move || child.wait());
        Ok(Self {
            lines: Box::new(BufReader::new(lines)),
            into: Box::new(into),
        })
    }

    fn line(&mut self) -> Option<String> {
        const LONGEST: u64 = 1 << 16;

        let mut line = String::new();

        let read = (&mut self.lines).take(LONGEST).read_line(&mut line);

        read.is_ok_and(|length| length > 0)
            .then(|| without_escapes(line.trim_end_matches('\n')))
    }
}

fn once_shown(first: Person, shown: &Receiver<()>, said: &Receiver<Said>) -> Option<Person> {
    shown.recv().ok()?;

    let chosen = said
        .try_iter()
        .filter_map(|said| match said {
            Said::As(other) => Some(other),
            Said::Secret(_) => None,
        })
        .last();

    Some(chosen.unwrap_or(first))
}

fn talk(first: Person, cookie: &str, tells: &Sender<Heard>, said: &Receiver<Said>, end: &End) {
    let mut person = first;

    while !end.is_there() {
        let next = Helper::reached(&person, cookie, end).map_or_else(
            |error| Next::Stuck(error.to_string()),
            |helper| talk_with(helper, tells, said, end),
        );

        match next {
            Next::Granted => {
                let _ = tells.send(Heard::Over);

                end.comes(true);
            }

            Next::Again => {}
            Next::As(other) => person = other,
            Next::Nothing => end.comes(false),

            Next::Stuck(why) => {
                let _ = tells.send(Heard::Unreachable(why));

                match said.recv() {
                    Ok(Said::As(other)) => person = other,
                    Ok(Said::Secret(_)) => {}
                    Err(_) => end.comes(false),
                }
            }
        }
    }
}

fn talk_with(mut helper: Helper, tells: &Sender<Heard>, said: &Receiver<Said>, end: &End) -> Next {
    let mut has_asked = false;
    let mut last_said = String::new();

    while let Some(line) = helper.line() {
        let (kind, about) = line.split_once(' ').unwrap_or((&line, ""));
        let about = about.trim().to_owned();

        match kind {
            "SUCCESS" => return Next::Granted,
            "FAILURE" if !has_asked => return Next::Stuck(last_said),

            "FAILURE" => {
                let _ = tells.send(Heard::Wrong);

                return Next::Again;
            }

            "PAM_ERROR_MSG" | "PAM_TEXT_INFO" => {
                last_said.clone_from(&about);

                let _ = tells.send(if kind == "PAM_ERROR_MSG" {
                    Heard::Warns(about)
                } else {
                    Heard::Says(about)
                });
            }

            "PAM_PROMPT_ECHO_OFF" | "PAM_PROMPT_ECHO_ON" => {
                has_asked = true;

                let _ = tells.send(Heard::Wants {
                    asked: about,
                    is_secret: kind == "PAM_PROMPT_ECHO_OFF",
                });

                match said.recv() {
                    Ok(Said::As(person)) => return Next::As(person),
                    Err(_) => return Next::Nothing,

                    Ok(Said::Secret(secret)) => {
                        let mut line = Zeroizing::new(Vec::with_capacity(secret.len() + 1));

                        line.extend_from_slice(secret.reveal().as_bytes());
                        line.push(b'\n');

                        let written = helper
                            .into
                            .write_all(&line)
                            .and_then(|()| helper.into.flush());

                        drop(line);
                        drop(secret);

                        if written.is_err() {
                            return Next::Again;
                        }
                    }
                }
            }

            _ => return Next::Stuck(line.clone()),
        }
    }

    match said.try_recv() {
        Ok(Said::As(person)) => Next::As(person),
        _ if end.is_there() => Next::Nothing,
        _ if !has_asked => Next::Stuck(last_said),

        _ => {
            let _ = tells.send(Heard::Wrong);

            Next::Again
        }
    }
}

impl Consent {
    pub fn watched(asks: impl Fn(Self) -> bool + Send + Sync + Clone + 'static) {
        thread::spawn(move || {
            let mut patience = Patience::default();

            loop {
                if block_on(serve(asks.clone())).is_ok() {
                    patience = Patience::default();
                }

                thread::sleep(patience.waits());
            }
        });
    }
}

async fn serve(asks: impl Fn(Consent) -> bool + Send + Sync + 'static) -> zbus::Result<()> {
    let agent = Agent {
        asks,
        open: Mutex::default(),
    };
    let connection = Builder::system().serve_at(AGENT_AT, agent).build().await?;
    let session = session().ok_or(zbus::Error::InvalidReply)?;
    let subject: Subject<'_> = (
        "unix-session",
        HashMap::from([("session-id", Variant::from(session))]),
    );
    let language = Some(vde_words::locale_for("LC_MESSAGES"))
        .filter(|locale| !locale.is_empty())
        .unwrap_or_else(|| "C".to_owned());
    let changed = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender("org.freedesktop.DBus")
        .member("NameOwnerChanged")
        .arg(0, POLKIT)
        .build()?;

    register(&connection, &subject, &language).await?;

    let changes = Mutex::new(0_u32);

    heard(&connection, POLKIT, changed, || {
        let mut changes = changes.lock();

        *changes += 1;
        *changes == 1
    })
    .await
}

async fn register(
    connection: &Connection,
    subject: &Subject<'_>,
    language: &str,
) -> zbus::Result<()> {
    connection
        .call_method(
            Some(POLKIT),
            AUTHORITY_AT,
            Some(AUTHORITY),
            "RegisterAuthenticationAgent",
            &(subject, language, AGENT_AT),
        )
        .await
        .map(|_| ())
}

fn program_in(details: &HashMap<String, String>) -> Option<String> {
    let number: u32 = ["polkit.subject-pid", "polkit.caller-pid"]
        .into_iter()
        .find_map(|who| details.get(who))?
        .parse()
        .ok()?;
    let process = PathBuf::from(format!("/proc/{number}"));
    let from_its_file = fs::read_link(process.join("exe"))
        .ok()
        .and_then(|file| Some(file.file_name()?.to_string_lossy().into_owned()));

    from_its_file
        .or_else(|| fs::read_to_string(process.join("comm")).ok())
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty())
}

fn session() -> Option<String> {
    env::var("XDG_SESSION_ID")
        .ok()
        .or_else(|| fs::read_to_string("/proc/self/sessionid").ok())
        .map(|session| session.trim().to_owned())
        .filter(|session| !session.is_empty())
}

fn people_in(identities: &[(String, HashMap<String, OwnedVariant>)]) -> Vec<Person> {
    let known = fs::read_to_string(PathBuf::from("/etc/passwd")).unwrap_or_default();
    let own = getuid().as_raw();
    let mut people: Vec<Person> = identities
        .iter()
        .filter(|(kind, _)| kind == "unix-user")
        .filter_map(|(_, about)| u32::try_from(about.get("uid")?.clone()).ok())
        .filter_map(|number| {
            Some(Person {
                name: name_of(number, &known)?,
                number,
            })
        })
        .collect();

    people.sort_by_key(|person| (person.number != own, person.number == 0, person.number));
    people
}

fn name_of(number: u32, known: &str) -> Option<String> {
    let named = known.lines().find_map(|line| {
        let mut parts = line.split(':');

        let name = parts.next()?;

        (parts.nth(1)?.parse() == Ok(number)).then(|| name.to_owned())
    });

    named.or_else(|| {
        (number == getuid().as_raw())
            .then(|| env::var("USER").ok())
            .flatten()
    })
}

fn without_escapes(line: &str) -> String {
    let mut bytes = Vec::with_capacity(line.len());
    let mut left = line.as_bytes();

    while let Some((first, after)) = left.split_first() {
        left = after;

        let (b'\\', Some(second)) = (first, after.first()) else {
            bytes.push(*first);
            continue;
        };
        let digits = after
            .iter()
            .take(3)
            .take_while(|byte| (b'0'..=b'7').contains(byte))
            .count();

        if digits > 0 {
            let number = after[..digits]
                .iter()
                .fold(0_u32, |number, digit| number * 8 + u32::from(digit - b'0'));

            bytes.push(number as u8);
            left = &after[digits..];
        } else {
            bytes.push(match second {
                b'n' => b'\n',
                b't' => b'\t',
                b'r' => b'\r',
                other => *other,
            });
            left = &after[1..];
        }
    }

    String::from_utf8_lossy(&bytes).into_owned()
}

#[cfg(test)]
mod tests {
    use std::{
        collections::HashMap,
        env,
        io::{BufRead, BufReader, Write},
        os::unix::net::UnixStream,
        process,
        sync::mpsc::channel,
        thread,
        time::Duration,
    };

    use vde_core::Secret;

    use super::{
        End, Heard, Helper, Next, Person, Said, name_of, once_shown, program_in, talk_with,
        without_escapes,
    };

    #[test]
    fn debug_of_a_consent_reply_says_nothing_of_the_secret() {
        let said = Said::Secret(Secret::of("hunter2"));
        let shown = format!("{said:?}");

        assert!(!shown.contains("hunter2"));
        assert!(!shown.contains('7'));
    }

    #[test]
    fn a_line_of_the_helper_is_read_as_it_was_meant() {
        assert_eq!(without_escapes("Passwort f\\303\\274r"), "Passwort für");
        assert_eq!(without_escapes("a\\\\b\\n\\\"c\\\""), "a\\b\n\"c\"");
        assert_eq!(without_escapes("end\\"), "end\\");
    }

    #[test]
    fn people_are_known_by_their_numbers() {
        let known = "root:x:0:0::/root:/bin/sh\nsomeone:x:1234:1234\n";

        assert_eq!(name_of(1234, known).as_deref(), Some("someone"));
        assert_eq!(name_of(77_777, known), None);
    }

    #[test]
    fn the_program_that_asks_is_known_by_its_process() {
        let told = |who: &str, number: String| HashMap::from([(who.to_owned(), number)]);
        let here = env::current_exe().unwrap();
        let name = here.file_name().unwrap().to_string_lossy().into_owned();
        let number = process::id().to_string();

        assert_eq!(program_in(&told("polkit.subject-pid", number)), Some(name));
        assert_eq!(
            program_in(&told("polkit.subject-pid", "../1".to_owned())),
            None
        );
        assert_eq!(program_in(&HashMap::new()), None);
    }

    #[test]
    fn a_helper_that_fails_before_it_asks_is_not_asked_again_and_again() {
        let (ours, mut theirs) = UnixStream::pair().unwrap();
        let (tells, _heard) = channel();
        let (_says, said) = channel();
        let helper = Helper {
            lines: Box::new(BufReader::new(ours.try_clone().unwrap())),
            into: Box::new(ours),
        };

        writeln!(theirs, "PAM_ERROR_MSG not allowed\nFAILURE").unwrap();

        let next = talk_with(helper, &tells, &said, &End::default());

        assert!(matches!(next, Next::Stuck(why) if why == "not allowed"));
    }

    #[test]
    fn nothing_is_asked_of_pam_until_the_question_is_shown_and_never_if_it_is_not() {
        let person = |name: &str, number| Person {
            name: name.to_owned(),
            number,
        };
        let (shows, shown) = channel();
        let (says, said) = channel();

        says.send(Said::As(person("root", 0))).unwrap();

        let waited = thread::spawn(move || once_shown(person("ada", 1000), &shown, &said));

        thread::sleep(Duration::from_millis(100));

        assert!(!waited.is_finished());

        shows.send(()).unwrap();

        assert_eq!(waited.join().unwrap(), Some(person("root", 0)));

        let (shows, shown) = channel::<()>();
        let (_says, said) = channel();

        drop(shows);

        assert_eq!(once_shown(person("ada", 1000), &shown, &said), None);
    }

    #[test]
    fn what_pam_warns_of_is_told_apart_from_what_it_only_says() {
        let (ours, mut theirs) = UnixStream::pair().unwrap();
        let (tells, heard) = channel();
        let (_says, said) = channel();
        let helper = Helper {
            lines: Box::new(BufReader::new(ours.try_clone().unwrap())),
            into: Box::new(ours),
        };

        writeln!(
            theirs,
            "PAM_TEXT_INFO Place your finger\nPAM_ERROR_MSG Failed to match\nSUCCESS"
        )
        .unwrap();

        let next = talk_with(helper, &tells, &said, &End::default());

        assert!(matches!(next, Next::Granted));
        assert_eq!(
            heard.try_iter().collect::<Vec<_>>(),
            [
                Heard::Says("Place your finger".to_owned()),
                Heard::Warns("Failed to match".to_owned()),
            ]
        );
    }

    #[test]
    fn a_secret_is_given_when_it_is_asked_for_and_the_helper_decides() {
        for (last, is_granted) in [("SUCCESS", true), ("FAILURE", false)] {
            let (ours, theirs) = UnixStream::pair().unwrap();
            let (tells, heard) = channel();
            let (says, said) = channel();
            let helper = Helper {
                lines: Box::new(BufReader::new(ours.try_clone().unwrap())),
                into: Box::new(ours),
            };
            let other = thread::spawn(move || {
                let mut lines = BufReader::new(theirs.try_clone().unwrap());
                let mut into = theirs;
                let mut secret = String::new();

                writeln!(into, "PAM_PROMPT_ECHO_OFF Password: ").unwrap();
                lines.read_line(&mut secret).unwrap();
                writeln!(into, "{last}").unwrap();
                secret
            });

            says.send(Said::Secret(Secret::of("open"))).unwrap();

            let next = talk_with(helper, &tells, &said, &End::default());

            assert_eq!(matches!(next, Next::Granted), is_granted);
            assert_eq!(other.join().unwrap(), "open\n");
            assert_eq!(
                heard.recv().unwrap(),
                Heard::Wants {
                    asked: "Password:".to_owned(),
                    is_secret: true,
                }
            );
        }
    }
}
