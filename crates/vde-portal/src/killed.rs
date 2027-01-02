mod guard;
mod kills;

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    thread,
    time::{Duration, Instant},
};

use rustix::process::getuid;
use vde_config::{Settings, Watch};
use vde_load::Belongs;
use vde_programs::{Entry, own_icons};
use zbus::{Connection, MatchRule, Message, Variant, block_on, message::Type};

use self::kills::Kills;
use crate::{
    error::{Error, Result},
    notification::{DEFAULT, SERVICE, SERVICE_AT, hears_signals, listens_to_notices, posted},
    words,
};

const GROUPS: &str = "/sys/fs/cgroup";
const REOPENS: &str = "reopens";
const SHOWS_THE_TASKS: &str = "shows-the-tasks";

enum News {
    Killed(String),
    Said(Message),
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Victim {
    id: Option<String>,
    group: String,
}

struct Notice {
    number: u32,
    service: Option<String>,
    token: Option<String>,
    reopens: Option<Entry>,
}

struct Killed {
    bus: Connection,
    waiting: Vec<(Victim, Instant)>,
    notices: HashMap<Option<String>, Notice>,
}

impl Victim {
    fn of_a_group(group: &str) -> Option<Self> {
        if let Belongs::Program { id, group } = Belongs::of_a_group(group) {
            return Some(Self {
                id: Some(id),
                group,
            });
        }

        let (before, within) = group.split_once("/app.slice/")?;
        let first = within.split('/').next()?;

        let id = first
            .strip_prefix("app-")
            .and_then(|named| named.strip_suffix(".slice"))
            .map(str::to_owned);

        Some(Self {
            id,
            group: format!("{before}/app.slice/{first}"),
        })
    }

    fn is_over(&self, mounted: &Path) -> bool {
        let events = mounted
            .join(self.group.trim_start_matches('/'))
            .join("cgroup.events");

        !fs::read_to_string(events)
            .is_ok_and(|events| events.lines().any(|line| line == "populated 1"))
    }
}

pub fn watches(bus: &Connection) -> Result<()> {
    let (tells, news) = channel();
    let of_notices = tells.clone();

    listens_to_notices(bus, move |message| {
        let _ = of_notices.send(News::Said(message.clone()));
    })?;

    let killed = Killed {
        bus: bus.clone(),
        waiting: Vec::new(),
        notices: HashMap::new(),
    };
    let (of_the_guard, of_the_person) = (tells.clone(), bus.clone());

    thread::spawn(move || keeps_the_guard_as_wanted(&of_the_person));
    thread::spawn(move || {
        if let Err(error) = hears_the_guard(of_the_guard) {
            eprintln!("vde-portal: apps the system closes are not told of: {error}");
        }
    });
    thread::spawn(move || hears_the_kernel(&tells));
    thread::spawn(move || killed.goes_on(&news));
    Ok(())
}

fn keeps_the_guard_as_wanted(bus: &Connection) {
    let Ok(watch) = Watch::new() else {
        return;
    };
    let mut before = None;

    loop {
        if let Ok(settings) = Settings::load() {
            let is_wanted = settings.session.closes_an_app_for_memory;

            if before.replace(is_wanted) != Some(is_wanted)
                && let Err(error) = block_on(guard::settled(bus, is_wanted))
            {
                eprintln!("vde-portal: who closes apps as memory runs out stays as it is: {error}");
            }
        }

        if watch.wait().is_err() {
            return;
        }
    }
}

fn hears_the_guard(tells: Sender<News>) -> Result<()> {
    let bus = block_on(Connection::system()).map_err(|source| Error::NotOffered {
        source: Box::new(source),
    })?;
    let person = of_the_person();

    let rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender("org.freedesktop.oom1")
        .interface("org.freedesktop.oom1.Manager")
        .member("Killed")
        .build();

    hears_signals(&bus, rule, move |message| {
        if let Ok((group, _)) = message.body().deserialize::<(String, String)>()
            && group.starts_with(&person)
        {
            let _ = tells.send(News::Killed(group));
        }
    })
}

fn hears_the_kernel(tells: &Sender<News>) {
    let heard = Kills::within(Path::new(GROUPS), &of_the_person()).and_then(|mut kills| {
        loop {
            for group in kills.wait()? {
                if tells.send(News::Killed(group)).is_err() {
                    return Ok(());
                }
            }
        }
    });

    if let Err(errno) = heard {
        eprintln!("vde-portal: apps the kernel closes are not told of: {errno}");
    }
}

fn of_the_person() -> String {
    let person = getuid().as_raw();

    format!("/user.slice/user-{person}.slice/user@{person}.service")
}

impl Killed {
    fn goes_on(mut self, news: &Receiver<News>) {
        const UNTIL_NOTHING_IS_LEFT: Duration = Duration::from_secs(2);

        loop {
            let next = self.waiting.iter().map(|(_, due)| *due).min();

            let heard = match next {
                Some(due) => news.recv_timeout(due.saturating_duration_since(Instant::now())),
                None => news.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };

            match heard {
                Ok(News::Said(message)) => self.is_answered(&message),

                Ok(News::Killed(group)) => {
                    if let Some(victim) = Victim::of_a_group(&group)
                        && self.waiting.iter().all(|(known, _)| *known != victim)
                    {
                        self.waiting
                            .push((victim, Instant::now() + UNTIL_NOTHING_IS_LEFT));
                    }
                }

                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }

            let now = Instant::now();
            let due: Vec<_> = self
                .waiting
                .extract_if(.., |(_, due)| *due <= now)
                .collect();

            for (victim, _) in due {
                self.tells_of(victim);
            }
        }
    }

    fn tells_of(&mut self, victim: Victim) {
        let entry = victim
            .id
            .as_ref()
            .and_then(|id| vde_programs::of_a_window(&vde_programs::all(), id).cloned());
        let is_over = victim.is_over(&PathBuf::from(GROUPS));
        let before = self.notices.get(&victim.id).map_or(0, |known| known.number);

        eprintln!(
            "vde-portal: memory ran out, and {} was killed",
            victim.group
        );

        match block_on(self.posts(&victim, entry.as_ref(), is_over, before)) {
            Ok((number, service)) => {
                self.notices.insert(
                    victim.id,
                    Notice {
                        number,
                        service,
                        token: None,
                        reopens: entry.filter(|_| is_over),
                    },
                );
            }

            Err(error) => eprintln!("vde-portal: nobody was told that an app was closed: {error}"),
        }
    }

    async fn posts(
        &self,
        victim: &Victim,
        entry: Option<&Entry>,
        is_over: bool,
        before: u32,
    ) -> zbus::Result<(u32, Option<String>)> {
        const AS_USUAL: i32 = -1;

        let program = vde_programs::own(own_icons::TASKS).map_or_else(String::new, |own| own.name);
        let icon = entry
            .and_then(|entry| entry.icon.as_deref())
            .unwrap_or(own_icons::TASKS);
        let name = entry.map_or(victim.id.as_deref(), |entry| Some(entry.name.as_str()));

        let hints = HashMap::from([("desktop-entry", Variant::from(own_icons::TASKS))]);
        let notice = (
            program,
            before,
            icon,
            title_of(name, is_over),
            words::memory_ran_out(),
            offered(entry.is_some() && is_over),
            hints,
            AS_USUAL,
        );

        let reply = self
            .bus
            .call_method(Some(SERVICE), SERVICE_AT, Some(SERVICE), "Notify", &notice)
            .await?;

        posted(&reply)
    }

    fn is_answered(&mut self, message: &Message) {
        let header = message.header();
        let from = header.sender().map(|sender| sender.as_str());
        let member = header.member().map_or("", |member| member.as_str());
        let Ok((number, said)) = message.body().deserialize::<(u32, String)>() else {
            return;
        };

        let asked = self
            .notices
            .iter_mut()
            .find(|(_, notice)| notice.number == number && notice.service.as_deref() == from)
            .map(|(id, notice)| (id.clone(), notice));
        let Some((id, notice)) = asked else {
            return;
        };

        match (member, &*said) {
            ("ActivationToken", _) => notice.token = Some(said),

            ("ActionInvoked", REOPENS | SHOWS_THE_TASKS | DEFAULT) => {
                if let Some(notice) = self.notices.remove(&id) {
                    opens(notice, said == REOPENS);
                }
            }

            _ => {}
        }
    }
}

fn title_of(name: Option<&str>, is_over: bool) -> String {
    match (name, is_over) {
        (Some(name), true) => words::app_was_closed(name),
        (Some(name), false) => words::part_of_app_was_closed(name),
        (None, _) => words::an_app_was_closed().to_owned(),
    }
}

fn offered(reopens: bool) -> Vec<&'static str> {
    let shows = words::open_task_manager();
    let mut offered = vec![DEFAULT, shows];

    if reopens {
        offered.extend([REOPENS, words::reopen()]);
    }

    offered.extend([SHOWS_THE_TASKS, shows]);
    offered
}

fn opens(notice: Notice, reopens: bool) {
    let environment: Vec<_> = notice
        .token
        .map(|token| ("XDG_ACTIVATION_TOKEN", token))
        .into_iter()
        .collect();
    let opened = if reopens {
        notice.reopens
    } else {
        vde_programs::own(own_icons::TASKS)
    };

    if let Some(Err(error)) = opened.map(|entry| vde_programs::start(&entry, &environment)) {
        eprintln!("vde-portal: what the notice offers is not opened: {error}");
    }
}

#[cfg(test)]
mod tests {
    use std::{env, fs, process};

    use super::{DEFAULT, REOPENS, SHOWS_THE_TASKS, Victim, offered, title_of};

    const APPS: &str = "/user.slice/user-1000.slice/user@1000.service/app.slice";

    fn victim(group: &str) -> Option<(Option<String>, String)> {
        Victim::of_a_group(&format!("{APPS}{group}")).map(|victim| {
            (
                victim.id,
                victim
                    .group
                    .strip_prefix(APPS)
                    .unwrap_or_default()
                    .to_owned(),
            )
        })
    }

    #[test]
    fn an_app_is_known_by_the_group_that_was_killed_or_the_one_around_it() {
        let known = |id: Option<&str>, group: &str| Some((id.map(str::to_owned), group.to_owned()));

        assert_eq!(
            victim(r"/app-VDE-spotify\x2dlauncher-7db165586b0.scope"),
            known(
                Some("spotify-launcher"),
                r"/app-VDE-spotify\x2dlauncher-7db165586b0.scope"
            )
        );
        assert_eq!(
            victim("/app-chat.slice/app-chat-rooms.slice/room-1.scope"),
            known(Some("chat"), "/app-chat.slice")
        );
        assert_eq!(
            victim("/run-p12-i13.scope"),
            known(None, "/run-p12-i13.scope")
        );
    }

    #[test]
    fn what_is_no_app_is_not_told_of() {
        for group in [
            "/user.slice/user-1000.slice/user@1000.service/session.slice/pipewire.service",
            "/user.slice/user-1000.slice/user@1000.service/vde.slice/run-1.scope",
            "/system.slice/build.service",
        ] {
            assert_eq!(Victim::of_a_group(group), None, "{group}");
        }
    }

    #[test]
    fn an_app_is_over_once_nothing_runs_in_its_group() {
        let folder = env::temp_dir().join(format!("vde-killed-over-{}", process::id()));
        let app = Victim {
            id: Some("chat".to_owned()),
            group: "/chat.scope".to_owned(),
        };
        let events = folder.join("chat.scope/cgroup.events");

        fs::create_dir_all(folder.join("chat.scope")).unwrap();
        fs::write(&events, "populated 1\nfrozen 0\n").unwrap();

        assert!(!app.is_over(&folder));

        fs::write(&events, "populated 0\nfrozen 0\n").unwrap();

        assert!(app.is_over(&folder));

        fs::remove_dir_all(&folder).unwrap();

        assert!(app.is_over(&folder));
    }

    #[test]
    fn only_an_app_that_is_over_can_be_opened_again() {
        assert_eq!(
            offered(true).iter().step_by(2).copied().collect::<Vec<_>>(),
            [DEFAULT, REOPENS, SHOWS_THE_TASKS]
        );
        assert!(!offered(false).contains(&REOPENS));
        assert_ne!(title_of(Some("Chat"), true), title_of(Some("Chat"), false));
        assert!(title_of(Some("Chat"), false).contains("Chat"));
        assert!(!title_of(None, true).is_empty());
    }
}
