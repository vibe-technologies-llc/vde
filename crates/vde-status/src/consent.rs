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
    time::Duration,
};

use parking_lot::Mutex;
use rustix::process::getuid;
use vde_core::Secret;
use vde_password::{Directory, People, is_a_name};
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
const LOOKUP_PATIENCE: Duration = Duration::from_secs(2);
const MOST_LOOKED_UP: usize = 32;

type Subject<'a> = (&'a str, HashMap<&'a str, Variant<'a>>);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Person {
    pub name: String,
    pub called: String,
    number: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Heard {
    People(Vec<Person>),
    Wants { asked: String, is_secret: bool },
    Says(String),
    Warns(String),
    Wrong,
    Unreachable(String),
    AccountNotFound,
    DirectorySilent,
    Over,
}

#[derive(Debug)]
pub struct Consent {
    pub about: String,
    pub action: String,
    pub program: Option<String>,
    pub people: Vec<Person>,
    pub waiting_for: Option<u32>,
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
    pub fn of(name: String, number: u32) -> Self {
        Self {
            called: name.clone(),
            name,
            number,
        }
    }

    pub const fn called(name: String, called: String, number: u32) -> Self {
        Self {
            name,
            called,
            number,
        }
    }

    pub const fn number(&self) -> u32 {
        self.number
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

        let numbers = numbers_in(&identities);

        if numbers.is_empty() {
            return Err(Refused::Failed("nobody may allow it".to_owned()));
        }

        let passwd = fs::read_to_string(PathBuf::from("/etc/passwd")).unwrap_or_default();
        let own = getuid().as_raw();
        let own_name = env::var("USER").ok();

        let resolved = known_among(&numbers, &passwd, own, own_name.as_deref());
        let waiting_for = resolved
            .known
            .is_empty()
            .then(|| resolved.missing.first().copied())
            .flatten();

        let end = End::default();
        let (tells, heard) = channel();
        let (says, said) = channel();
        let (shows, shown) = channel();

        let consent = Consent {
            about: message,
            action: action_id,
            program: program_in(&details),
            people: resolved.known.clone(),
            waiting_for,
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
            begin_with(
                resolved,
                own,
                Directory::found(),
                LOOKUP_PATIENCE,
                (cookie.clone(), end.clone()),
                (tells, shown, said),
            );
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

#[derive(Clone, Debug, PartialEq, Eq)]
struct Resolved {
    known: Vec<Person>,
    missing: Vec<u32>,
}

fn begin_with(
    resolved: Resolved,
    own: u32,
    directory: vde_password::Result<Directory>,
    patience: Duration,
    (cookie, end): (String, End),
    (tells, shown, said): (Sender<Heard>, Receiver<()>, Receiver<Said>),
) {
    if let Some(first) = resolved.known.first().cloned() {
        let (talk_end, talk_tells) = (end.clone(), tells.clone());

        thread::spawn(move || {
            let Some(person) = once_shown(first, &shown, &said) else {
                return talk_end.comes(false);
            };

            talk(person, &cookie, &talk_tells, &said, &talk_end);
        });

        if !resolved.missing.is_empty() {
            thread::spawn(move || {
                let Ok(directory) = directory else {
                    return;
                };
                let Ok(found) = looked_up(&resolved.missing, &directory, patience) else {
                    return;
                };

                if end.is_there() || found.is_empty() {
                    return;
                }

                let all = merged(&resolved.known, found, own);

                if all != resolved.known {
                    let _ = tells.send(Heard::People(all));
                }
            });
        }
    } else {
        thread::spawn(move || {
            let found =
                directory.and_then(|directory| looked_up(&resolved.missing, &directory, patience));

            if end.is_there() {
                return;
            }

            match found {
                Ok(found) if !found.is_empty() => {
                    let all = merged(&[], found, own);
                    let first = all[0].clone();

                    let _ = tells.send(Heard::People(all));

                    let Some(person) = once_shown(first, &shown, &said) else {
                        return end.comes(false);
                    };

                    talk(person, &cookie, &tells, &said, &end);
                }

                Ok(_) => {
                    let _ = tells.send(Heard::AccountNotFound);
                }

                Err(vde_password::Error::DirectorySilent { .. }) => {
                    let _ = tells.send(Heard::DirectorySilent);
                }

                Err(_) => {
                    let _ = tells.send(Heard::AccountNotFound);
                }
            }
        });
    }
}

fn order(number: u32, own: u32) -> (bool, bool, u32) {
    (number != own, number == 0, number)
}

fn numbers_in(identities: &[(String, HashMap<String, OwnedVariant>)]) -> Vec<u32> {
    let mut numbers = Vec::new();

    for (kind, about) in identities {
        if kind != "unix-user" {
            continue;
        }

        if let Some(number) = about
            .get("uid")
            .and_then(|uid| u32::try_from(uid.clone()).ok())
            && !numbers.contains(&number)
        {
            numbers.push(number);
        }
    }

    numbers
}

fn known_among(numbers: &[u32], passwd: &str, own: u32, own_name: Option<&str>) -> Resolved {
    let local = People::read(passwd);
    let mut known = Vec::new();
    let mut missing = Vec::new();

    for &number in numbers {
        if let Some(person) = local.numbered(number) {
            known.push(Person::called(
                person.name.clone(),
                person.called.clone(),
                number,
            ));
        } else {
            missing.push(number);

            if number == own
                && let Some(name) = own_name.filter(|name| is_a_name(name))
            {
                known.push(Person::of(name.to_owned(), own));
            }
        }
    }

    known.sort_by_key(|person| order(person.number, own));
    missing.sort_by_key(|&number| order(number, own));
    Resolved { known, missing }
}

fn looked_up(
    missing: &[u32],
    directory: &Directory,
    patience: Duration,
) -> vde_password::Result<Vec<Person>> {
    let wanted: &[u32] = &missing[..missing.len().min(MOST_LOOKED_UP)];
    let keys: Vec<String> = wanted.iter().map(u32::to_string).collect();
    let key_refs: Vec<&str> = keys.iter().map(String::as_str).collect();
    let found = directory.all_known(&key_refs, patience)?;
    let mut people = Vec::new();

    for person in found.all() {
        if wanted.contains(&person.number)
            && people
                .iter()
                .all(|seen: &Person| seen.number != person.number)
        {
            people.push(Person::called(
                person.name.clone(),
                person.called.clone(),
                person.number,
            ));
        }
    }

    Ok(people)
}

fn merged(known: &[Person], found: Vec<Person>, own: u32) -> Vec<Person> {
    let mut all = found;

    for person in known {
        if all.iter().all(|seen| seen.number != person.number) {
            all.push(person.clone());
        }
    }

    all.sort_by_key(|person| order(person.number, own));
    all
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
        env, fs,
        io::{BufRead, BufReader, Write},
        os::unix::{fs::PermissionsExt, net::UnixStream},
        path::PathBuf,
        process,
        sync::mpsc::channel,
        thread,
        time::{Duration, Instant},
    };

    use vde_core::Secret;
    use vde_password::Directory;
    use zbus::{OwnedVariant, Variant};

    use super::{
        End, Heard, Helper, Next, Person, Said, begin_with, known_among, looked_up, merged,
        numbers_in, once_shown, program_in, talk_with, without_escapes,
    };

    fn fake_directory(name: &str, script: &str) -> (Directory, PathBuf) {
        let folder = env::temp_dir().join(format!("vde-consent-dir-{name}-{}", process::id()));
        let program = folder.join("getent");

        fs::create_dir_all(&folder).unwrap();
        fs::write(&program, script).unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();

        (Directory::with(program), folder)
    }

    fn identity(kind: &str, key: &str, value: u32) -> (String, HashMap<String, OwnedVariant>) {
        (
            kind.to_owned(),
            HashMap::from([(
                key.to_owned(),
                OwnedVariant::try_from(Variant::from(value)).unwrap(),
            )]),
        )
    }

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
        let known =
            "root:x:0:0::/root:/bin/sh\nsomeone:x:1234:1234:Some One:/home/someone:/bin/sh\n";
        let resolved = known_among(&[0, 1234, 77_777], known, 1234, None);

        assert_eq!(
            resolved.known,
            [
                Person::called("someone".to_owned(), "Some One".to_owned(), 1234),
                Person::of("root".to_owned(), 0),
            ]
        );
        assert_eq!(resolved.missing, [77_777]);
    }

    #[test]
    fn homed_and_company_people_are_offered_as_administrators_in_order() {
        let (directory, folder) = fake_directory(
            "homed-company",
            r#"#!/bin/sh
case "$*" in
    "passwd -- 60123") echo 'nora:x:60123:60123:Nora Lind:/home/nora:/bin/bash' ;;
    "passwd -- 1234567890") echo 'carl:*:1234567890:100:Carl Meyer:/home/carl:/bin/sh' ;;
    "passwd -- 99999") echo 'intruder:x:55555:55555:Not Asked:/home/no:/bin/sh' ;;
    *) exit 2 ;;
esac
"#,
        );
        let identities = vec![
            identity("unix-user", "uid", 0),
            identity("unix-user", "uid", 1_234_567_890),
            identity("unix-user", "uid", 60_123),
            identity("unix-user", "uid", 99_999),
            identity("unix-group", "gid", 10),
        ];
        let numbers = numbers_in(&identities);
        let passwd = "root:x:0:0:root:/root:/bin/sh\n";

        let resolved = known_among(&numbers, passwd, 60_123, None);
        let found = looked_up(&resolved.missing, &directory, Duration::from_secs(5)).unwrap();

        let people = merged(&resolved.known, found, 60_123);

        assert_eq!(numbers, [0, 1_234_567_890, 60_123, 99_999]);
        assert_eq!(
            people,
            [
                Person::called("nora".to_owned(), "Nora Lind".to_owned(), 60_123),
                Person::called("carl".to_owned(), "Carl Meyer".to_owned(), 1_234_567_890),
                Person::of("root".to_owned(), 0),
            ]
        );

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_silent_directory_leaves_the_prompt_open_at_once() {
        let (directory, folder) = fake_directory("silent", "#!/bin/sh\nexec sleep 30\n");
        let passwd = "root:x:0:0:root:/root:/bin/sh\n";
        let resolved = known_among(&[60_123, 0], passwd, 1000, None);
        let (tells, heard) = channel();
        let (_shows, shown) = channel();
        let (_says, said) = channel();
        let end = End::default();
        let started = Instant::now();

        begin_with(
            resolved.clone(),
            1000,
            Ok(directory),
            Duration::from_millis(200),
            ("cookie".to_owned(), end.clone()),
            (tells, shown, said),
        );

        assert!(started.elapsed() < Duration::from_millis(100));
        assert_eq!(resolved.known, [Person::of("root".to_owned(), 0)]);

        end.comes(false);

        assert!(heard.try_recv().is_err());

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn an_identity_unknown_everywhere_reports_unreachable_without_hanging() {
        let (directory, folder) = fake_directory("unknown", "#!/bin/sh\nexit 2\n");
        let resolved = known_among(&[99_999], "", 1000, None);
        let (tells, heard) = channel();
        let (_shows, shown) = channel();
        let (_says, said) = channel();
        let end = End::default();

        begin_with(
            resolved,
            1000,
            Ok(directory),
            Duration::from_secs(2),
            ("cookie".to_owned(), end.clone()),
            (tells, shown, said),
        );

        let message = heard.recv_timeout(Duration::from_secs(2)).unwrap();

        assert_eq!(message, Heard::AccountNotFound);

        end.comes(false);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn directory_names_with_control_characters_are_cleaned_or_dropped() {
        let (directory, folder) = fake_directory(
            "controls",
            "#!/bin/sh\n\
case \"$*\" in\n\
    \"passwd -- 70001\") printf 'bad\\033name:x:70001:70001:Bad:/home/bad:/bin/sh\\n' ;;\n\
    \"passwd -- 70002\") printf 'carl:x:70002:70002:Carl\\007\\033 Meyer:/home/carl:/bin/sh\\n' ;;\n\
    *) exit 2 ;;\n\
esac\n",
        );
        let found = looked_up(&[70_001, 70_002], &directory, Duration::from_secs(5)).unwrap();

        assert_eq!(
            found,
            [Person::called(
                "carl".to_owned(),
                "Carl Meyer".to_owned(),
                70_002
            )]
        );

        fs::remove_dir_all(folder).unwrap();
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
        let person = |name: &str, number| Person::of(name.to_owned(), number);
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
