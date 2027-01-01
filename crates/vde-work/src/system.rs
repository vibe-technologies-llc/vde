use std::{
    fs,
    io::{Read, Write},
    os::unix::{fs::MetadataExt, process::CommandExt},
    path::PathBuf,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use vde_load::{Held, Who};

use crate::{
    error::Result,
    helper::{asked_once, hear_secret, say},
};

pub const MOST_AT_ONCE: usize = 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum Signal {
    End,
    Pause,
    GoOn,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum Verb {
    Start,
    Stop,
    Restart,
    Enable,
    Disable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Target {
    pub pid: u32,
    pub began: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum SystemErrand {
    Signal(Signal, Vec<Target>),
    Prioritise(i32, Vec<Target>),
    Turn(Verb, String),
    TurnOf {
        person: u32,
        verb: Verb,
        unit: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum Reached {
    Done,
    StillThere,
    Gone,
    Guarded,
    Refused,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum SystemDone {
    Reached(Vec<Reached>),
    Turned,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, thiserror::Error, Serialize)]
pub enum SystemTrouble {
    #[error("the password was not given")]
    Dismissed,
    #[error("this is not allowed")]
    NotAllowed,
    #[error("the helper could not be asked")]
    NoHelper,
    #[error("more than {MOST_AT_ONCE} processes at once")]
    TooMany,
    #[error("this is not the name of a service")]
    NotAService,
    #[error("the computer needs this service")]
    IsNeeded,
    #[error("{nice} is not a priority")]
    NotAPriority { nice: i32 },
    #[error("nobody with the number {person} is signed in")]
    NotSignedIn { person: u32 },
    #[error("systemctl could not be started")]
    NoSystemctl,
    #[error("systemd did not do it (exit code {code:?})")]
    NotTurned { code: Option<i32> },
}

struct Machine {
    systemctl: PathBuf,
    people: PathBuf,
}

impl Signal {
    fn sent_to(self, held: &Held) -> vde_load::Result<()> {
        match self {
            Self::End => held.ends_it(),
            Self::Pause => held.pauses_it(),
            Self::GoOn => held.lets_it_go_on(),
        }
    }
}

impl Verb {
    const fn word(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Stop => "stop",
            Self::Restart => "restart",
            Self::Enable => "enable",
            Self::Disable => "disable",
        }
    }
}

impl From<Who> for Target {
    fn from(Who { pid, began }: Who) -> Self {
        Self { pid, began }
    }
}

impl Machine {
    fn serves(&self, mut from: impl Read, mut into: impl Write) -> Result<()> {
        let done = self.does(hear_secret(&mut from)?);

        say(&mut into, &done)
    }

    fn does(&self, errand: SystemErrand) -> std::result::Result<SystemDone, SystemTrouble> {
        match errand {
            SystemErrand::Signal(signal, targets) => {
                signals(signal, &targets).map(SystemDone::Reached)
            }

            SystemErrand::Prioritise(nice, targets) => {
                prioritises(nice, &targets).map(SystemDone::Reached)
            }

            SystemErrand::Turn(verb, unit) => self.turns(verb, &unit, self.command(verb, &unit)),

            SystemErrand::TurnOf { person, verb, unit } => {
                self.turns(verb, &unit, self.command_as(person, verb, &unit)?)
            }
        }
    }

    fn turns(
        &self,
        verb: Verb,
        unit: &str,
        mut command: Command,
    ) -> std::result::Result<SystemDone, SystemTrouble> {
        if !is_a_service(unit) {
            return Err(SystemTrouble::NotAService);
        }

        if verb != Verb::Start && verb != Verb::Enable && is_needed(unit) {
            return Err(SystemTrouble::IsNeeded);
        }

        let ended = command.status().map_err(|_| SystemTrouble::NoSystemctl)?;

        if ended.success() {
            Ok(SystemDone::Turned)
        } else {
            Err(SystemTrouble::NotTurned { code: ended.code() })
        }
    }

    fn command(&self, verb: Verb, unit: &str) -> Command {
        self.command_for("--system", verb, unit)
    }

    fn command_as(
        &self,
        person: u32,
        verb: Verb,
        unit: &str,
    ) -> std::result::Result<Command, SystemTrouble> {
        let folder = self.people.join(person.to_string());
        let theirs = fs::symlink_metadata(&folder)
            .ok()
            .filter(|about| about.is_dir() && about.uid() == person)
            .ok_or(SystemTrouble::NotSignedIn { person })?;
        let mut command = self.command_for("--user", verb, unit);

        command
            .uid(person)
            .gid(theirs.gid())
            .env("XDG_RUNTIME_DIR", &folder);
        Ok(command)
    }

    fn command_for(&self, manager: &str, verb: Verb, unit: &str) -> Command {
        let mut command = Command::new(&self.systemctl);

        command
            .args([manager, "--no-ask-password", verb.word(), "--", unit])
            .env_clear()
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        command
    }
}

pub fn serve_system(from: impl Read, into: impl Write) -> Result<()> {
    let machine = Machine {
        systemctl: PathBuf::from("/usr/bin/systemctl"),
        people: PathBuf::from("/run/user"),
    };

    machine.serves(from, into)
}

pub fn system_does(errand: SystemErrand) -> std::result::Result<SystemDone, SystemTrouble> {
    const DISMISSED: i32 = 126;
    const REFUSED: i32 = 127;

    match asked_once("system", errand) {
        Ok((Ok(done), _)) => done,
        Ok((Err(_), Some(DISMISSED))) => Err(SystemTrouble::Dismissed),
        Ok((Err(_), Some(REFUSED))) => Err(SystemTrouble::NotAllowed),
        _ => Err(SystemTrouble::NoHelper),
    }
}

pub fn is_a_service(unit: &str) -> bool {
    const ENDING: &str = ".service";
    const LONGEST: usize = 255;
    const BESIDE_LETTERS_AND_FIGURES: &str = ":_.-@\\";

    unit.len() <= LONGEST
        && unit.len() > ENDING.len()
        && unit.ends_with(ENDING)
        && !unit.starts_with(['-', '.'])
        && unit.chars().all(|letter| {
            letter.is_ascii_alphanumeric() || BESIDE_LETTERS_AND_FIGURES.contains(letter)
        })
}

pub fn is_needed(unit: &str) -> bool {
    const NEEDED: [&str; 7] = [
        "dbus.service",
        "dbus-broker.service",
        "messagebus.service",
        "polkit.service",
        "systemd-logind.service",
        "display-manager.service",
        "vde-dm.service",
    ];
    const OF_A_PERSONS_SESSION: &str = "user@";

    NEEDED.contains(&unit) || unit.starts_with(OF_A_PERSONS_SESSION)
}

fn held_for(
    targets: &[Target],
    done: impl Fn(&Held) -> vde_load::Result<()>,
) -> std::result::Result<Vec<std::result::Result<Held, Reached>>, SystemTrouble> {
    if targets.len() > MOST_AT_ONCE {
        return Err(SystemTrouble::TooMany);
    }

    let own = std::process::id();

    Ok(targets
        .iter()
        .map(|&Target { pid, began }| {
            if pid <= 1 || pid == own {
                return Err(Reached::Guarded);
            }

            let reached = |error| match error {
                vde_load::Error::Gone { .. } => Reached::Gone,
                _ => Reached::Refused,
            };
            let held = Held::of(Who { pid, began }).map_err(reached)?;

            done(&held).map_err(reached)?;
            Ok(held)
        })
        .collect())
}

fn prioritises(nice: i32, targets: &[Target]) -> std::result::Result<Vec<Reached>, SystemTrouble> {
    if !(-20..=19).contains(&nice) {
        return Err(SystemTrouble::NotAPriority { nice });
    }

    let held = held_for(targets, |held| held.gives_it_the_priority(nice))?;

    Ok(held
        .into_iter()
        .map(|held| held.map_or_else(|reached| reached, |_| Reached::Done))
        .collect())
}

fn signals(signal: Signal, targets: &[Target]) -> std::result::Result<Vec<Reached>, SystemTrouble> {
    const PATIENCE: Duration = Duration::from_secs(3);

    let sent = held_for(targets, |held| signal.sent_to(held))?;
    let until = Instant::now() + PATIENCE;

    Ok(sent
        .into_iter()
        .map(|sent| match sent {
            Ok(held)
                if signal == Signal::End
                    && !held.has_ended_within(until.saturating_duration_since(Instant::now())) =>
            {
                Reached::StillThere
            }

            Ok(_) => Reached::Done,
            Err(reached) => reached,
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use std::{
        env,
        ffi::OsStr,
        fs, io,
        os::unix::fs::MetadataExt,
        path::PathBuf,
        process::{self, Child, Command},
        thread,
        time::Duration,
    };

    use super::{
        MOST_AT_ONCE, Machine, Reached, Signal, SystemDone, SystemErrand, SystemTrouble, Target,
        Verb, is_a_service, is_needed, prioritises, signals,
    };
    use crate::helper::{hear_secret, say_secret};

    struct Sleeper(Child);

    impl Sleeper {
        fn begun() -> Self {
            Self(Command::new("sleep").arg("60").spawn().unwrap())
        }

        fn told(&self) -> Vec<String> {
            let told = fs::read_to_string(format!("/proc/{}/stat", self.0.id())).unwrap();
            let (_, after) = told.rsplit_once(')').unwrap();

            after.split_ascii_whitespace().map(str::to_owned).collect()
        }

        fn target(&self) -> Target {
            Target {
                pid: self.0.id(),
                began: self.told()[19].parse().unwrap(),
            }
        }

        fn comes_to(&self, letter: &str) -> bool {
            (0..500).any(|_| {
                thread::sleep(Duration::from_millis(5));
                self.told()[0] == letter
            })
        }
    }

    impl Drop for Sleeper {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    fn standing_in(systemctl: &str) -> Machine {
        Machine {
            systemctl: PathBuf::from(systemctl),
            people: PathBuf::from("/nowhere"),
        }
    }

    #[test]
    fn processes_that_the_test_began_are_paused_go_on_and_are_ended_as_asked() {
        let sleeper = Sleeper::begun();
        let target = sleeper.target();

        assert_eq!(signals(Signal::Pause, &[target]), Ok(vec![Reached::Done]));
        assert!(sleeper.comes_to("T"));
        assert_eq!(signals(Signal::GoOn, &[target]), Ok(vec![Reached::Done]));
        assert!(sleeper.comes_to("S"));
        assert_eq!(signals(Signal::End, &[target]), Ok(vec![Reached::Done]));
        assert!(sleeper.comes_to("Z"));
        assert_eq!(signals(Signal::End, &[target]), Ok(vec![Reached::Gone]));
    }

    #[test]
    fn a_number_that_another_process_got_and_what_must_not_be_reached_are_left_alone() {
        let sleeper = Sleeper::begun();
        let target = sleeper.target();
        let another = Target {
            began: target.began + 1,
            ..target
        };
        let nobody = |pid| Target { pid, began: 0 };

        assert_eq!(
            signals(
                Signal::End,
                &[another, nobody(0), nobody(1), nobody(process::id())]
            ),
            Ok(vec![
                Reached::Gone,
                Reached::Guarded,
                Reached::Guarded,
                Reached::Guarded,
            ])
        );
        assert!(sleeper.comes_to("S"));
        assert_eq!(
            signals(Signal::End, &vec![another; MOST_AT_ONCE + 1]),
            Err(SystemTrouble::TooMany)
        );
    }

    #[test]
    fn a_process_gets_the_priority_that_was_asked_for_and_nothing_gets_one_there_is_not() {
        let sleeper = Sleeper::begun();
        let target = sleeper.target();
        let nobody = Target { pid: 1, began: 0 };

        assert_eq!(
            prioritises(19, &[target, nobody]),
            Ok(vec![Reached::Done, Reached::Guarded])
        );
        assert_eq!(sleeper.told()[16], "19");

        for nice in [-21, 20] {
            assert_eq!(
                prioritises(nice, &[target]),
                Err(SystemTrouble::NotAPriority { nice })
            );
        }
    }

    #[test]
    fn a_service_of_another_person_is_turned_as_that_person_and_only_while_they_are_signed_in() {
        let people = env::temp_dir().join(format!("vde-people-{}", process::id()));

        fs::create_dir_all(&people).unwrap();

        let person = fs::metadata(&people).unwrap().uid();
        let folder = people.join(person.to_string());
        let machine = Machine {
            people: people.clone(),
            ..standing_in("true")
        };

        let turns = |unit: &str| {
            machine.does(SystemErrand::TurnOf {
                person,
                verb: Verb::Stop,
                unit: unit.to_owned(),
            })
        };

        assert_eq!(
            turns("sync.service"),
            Err(SystemTrouble::NotSignedIn { person })
        );

        fs::create_dir(&folder).unwrap();

        let command = machine
            .command_as(person, Verb::Stop, "sync.service")
            .unwrap();
        let said: Vec<&OsStr> = command.get_args().collect();
        let environment: Vec<_> = command.get_envs().collect();

        assert_eq!(
            said,
            ["--user", "--no-ask-password", "stop", "--", "sync.service"]
        );
        assert_eq!(
            environment,
            [(OsStr::new("XDG_RUNTIME_DIR"), Some(folder.as_os_str()))]
        );
        assert_eq!(turns("sync.service"), Ok(SystemDone::Turned));
        assert_eq!(turns("sync"), Err(SystemTrouble::NotAService));
        assert_eq!(turns("dbus.service"), Err(SystemTrouble::IsNeeded));

        fs::remove_dir_all(people).unwrap();
    }

    #[test]
    fn only_the_name_of_a_service_is_taken_for_one() {
        for name in [
            "cups.service",
            "getty@tty1.service",
            "systemd-fsck@dev-disk-by\\x2duuid.service",
        ] {
            assert!(is_a_service(name), "{name}");
        }

        for name in [
            "",
            ".service",
            "cups",
            "cups.socket",
            "-H.service",
            "--now.service",
            "../cups.service",
            "/etc/cups.service",
            "cups.service --now",
            "cups.service\n",
            "a*.service",
            &format!("{}.service", "a".repeat(300)),
        ] {
            assert!(!is_a_service(name), "{name}");
        }
    }

    #[test]
    fn a_service_is_turned_by_a_fixed_word_and_its_name_and_nothing_else() {
        let command = standing_in("/usr/bin/systemctl").command(Verb::Disable, "cups.service");
        let said: Vec<&OsStr> = command.get_args().collect();

        assert_eq!(
            said,
            [
                "--system",
                "--no-ask-password",
                "disable",
                "--",
                "cups.service"
            ]
        );
    }

    #[test]
    fn what_cannot_be_turned_is_said_each_in_its_own_way() {
        let turns = |systemctl: &str, verb, unit: &str| {
            standing_in(systemctl).does(SystemErrand::Turn(verb, unit.to_owned()))
        };

        assert_eq!(
            turns("true", Verb::Stop, "cups.service"),
            Ok(SystemDone::Turned)
        );
        assert_eq!(
            turns("false", Verb::Stop, "cups.service"),
            Err(SystemTrouble::NotTurned { code: Some(1) })
        );
        assert_eq!(
            turns("/nowhere/systemctl", Verb::Stop, "cups.service"),
            Err(SystemTrouble::NoSystemctl)
        );
        assert_eq!(
            turns("/nowhere/systemctl", Verb::Stop, "rm -rf"),
            Err(SystemTrouble::NotAService)
        );

        for verb in [Verb::Stop, Verb::Restart, Verb::Disable] {
            assert_eq!(
                turns("/nowhere/systemctl", verb, "vde-dm.service"),
                Err(SystemTrouble::IsNeeded)
            );
        }

        assert_eq!(
            turns("true", Verb::Start, "dbus.service"),
            Ok(SystemDone::Turned)
        );
        assert!(is_needed("user@1000.service"));
    }

    #[test]
    fn an_errand_goes_over_the_pipe_to_the_helper_and_its_answer_comes_back() {
        let (requests, mut asks) = io::pipe().unwrap();
        let (mut answers, says) = io::pipe().unwrap();
        let errand = SystemErrand::Turn(Verb::Restart, "cups.service".to_owned());

        say_secret(&mut asks, &errand).unwrap();
        standing_in("true").serves(requests, says).unwrap();

        let answer: Result<SystemDone, SystemTrouble> = hear_secret(&mut answers).unwrap();

        assert_eq!(answer, Ok(SystemDone::Turned));
    }
}
