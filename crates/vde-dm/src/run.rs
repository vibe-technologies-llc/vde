use std::{
    env,
    ffi::{OsStr, OsString},
    fs::{self, OpenOptions},
    io::{self, Write},
    ops::RangeInclusive,
    os::{fd::AsFd, unix::fs::OpenOptionsExt},
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    thread,
    time::{Duration, Instant},
};

use rustix::{
    event::{PollFd, PollFlags, poll},
    fs::OFlags,
    process::{Pid, PidfdFlags, pidfd_open},
};
use vde_core::Secret;
use vde_greet::{LOOKS_LIKE, SEAT_ON_THE_BUS, session_on_the_bus};
use vde_password::{CHECKED_AT_LOGIN, Person};

use crate::{
    desktops::Found,
    error::{Error, Result},
};

pub const CONSOLES: RangeInclusive<u32> = 7..=12;
pub const SCREEN: &str = "vde-greeter.service";
const BEGINS: &str = "systemd-run";
const PASSWORD: &str = "vde-password.service";
const HOLDS_NO_KEYS_IN_A_CORE: &str = "LimitCORE=0";
const WITHOUT_THE_POWERS_OF_THE_LOGIN: [&str; 3] =
    ["/usr/bin/setpriv", "--ambient-caps=-all", "--inh-caps=-all"];
const BLANK: &str = "\x1b[?25l\x1b[H\x1b[2J\x1b[3J";
const BLANKS_ITS_CONSOLE: &str = r"printf '\033[?25l\033[H\033[2J\033[3J' 2>/dev/null >&0";

#[derive(Debug)]
pub struct Run {
    waits: Child,
}

#[derive(Debug, PartialEq, Eq)]
struct Asked {
    unit: String,
    console: u32,
    person: String,
    rules: &'static str,
    bounds: &'static [&'static str],
    environment: Vec<(&'static str, String)>,
    command: Vec<OsString>,
}

impl Asked {
    fn screen(person: &'static str, session: &Path, last: Option<&str>, console: u32) -> Self {
        const WHAT_THE_COMPOSITOR_AND_THE_LOGIN_HAVE: &str =
            "CapabilityBoundingSet=CAP_SYS_NICE CAP_WAKE_ALARM";
        const WITH_NO_PROGRAMS_BUT_THE_SYSTEMS: &str =
            "export PATH=/usr/local/sbin:/usr/local/bin:/usr/bin";

        let begins = [
            "/bin/sh",
            "-c",
            &format!(r#"{BLANKS_ITS_CONSOLE}; {WITH_NO_PROGRAMS_BUT_THE_SYSTEMS}; exec "$0" "$@""#),
        ]
        .into_iter()
        .chain(WITHOUT_THE_POWERS_OF_THE_LOGIN)
        .map(OsString::from)
        .chain([session.into(), "--greeter".into()])
        .collect();
        let looks_like = last.map(|last| (LOOKS_LIKE, last.to_owned()));
        let mut asked = Self {
            unit: SCREEN.to_owned(),
            console,
            person: person.to_owned(),
            rules: "vde-greeter",
            bounds: &[
                WHAT_THE_COMPOSITOR_AND_THE_LOGIN_HAVE,
                HOLDS_NO_KEYS_IN_A_CORE,
            ],
            environment: vec![
                ("XDG_SESSION_CLASS", "greeter".to_owned()),
                ("XDG_SESSION_TYPE", "wayland".to_owned()),
            ],
            command: begins,
        };

        asked.environment.extend(looks_like);
        asked
    }

    fn session(person: &Person, found: &Found, is_checked: bool, console: u32) -> Self {
        let kind = if found.desktop.speaks_x11 {
            "x11"
        } else {
            "wayland"
        };

        let checked = is_checked.then(|| (CHECKED_AT_LOGIN, person.name.clone()));
        let mut asked = Self {
            unit: unit_of(console),
            console,
            person: person.name.clone(),
            rules: "vde-login",
            bounds: &[],
            environment: vec![
                ("XDG_SESSION_CLASS", "user".to_owned()),
                ("XDG_SESSION_TYPE", kind.to_owned()),
                ("XDG_SESSION_DESKTOP", found.stem().to_owned()),
                ("XDG_CURRENT_DESKTOP", found.names.clone()),
                ("DESKTOP_SESSION", found.stem().to_owned()),
                ("XDG_SEAT_PATH", SEAT_ON_THE_BUS.to_owned()),
                ("XDG_SESSION_PATH", session_on_the_bus(console)),
            ],
            command: begun_by(&person.shell, found, console),
        };

        asked.environment.extend(checked);
        asked
    }

    fn arguments(&self) -> Vec<OsString> {
        let number = self.console;
        let console = format!("/dev/tty{number}");
        let rules = [
            format!("User={}", self.person),
            format!("PAMName={}", self.rules),
            format!("TTYPath={console}"),
            "TTYReset=yes".to_owned(),
            "TTYVHangup=yes".to_owned(),
            "StandardInput=tty-force".to_owned(),
            "StandardOutput=journal".to_owned(),
            "StandardError=journal".to_owned(),
            "WorkingDirectory=~".to_owned(),
            "SendSIGHUP=yes".to_owned(),
            "TimeoutStopSec=10".to_owned(),
            format!("UtmpIdentifier=tty{number}"),
            "UtmpMode=user".to_owned(),
        ];
        let seat = [
            ("XDG_SEAT", "seat0".to_owned()),
            ("XDG_VTNR", number.to_string()),
        ];

        let mut arguments: Vec<OsString> = [
            "--wait",
            "--collect",
            "--quiet",
            "--service-type=exec",
            "--expand-environment=no",
        ]
        .map(OsString::from)
        .to_vec();

        arguments.push(format!("--unit={}", self.unit).into());
        arguments.extend(
            rules
                .iter()
                .map(String::as_str)
                .chain(self.bounds.iter().copied())
                .map(|rule| format!("--property={rule}").into()),
        );
        arguments.extend(
            seat.iter()
                .chain(&self.environment)
                .map(|(name, value)| format!("--setenv={name}={value}").into()),
        );
        arguments.push("--".into());
        arguments.extend(self.command.iter().cloned());
        arguments
    }

    fn begun(&self) -> Result<Run> {
        let waits = Command::new(BEGINS)
            .args(self.arguments())
            .stdin(Stdio::null())
            .spawn()
            .map_err(|source| Error::NotStarted {
                program: BEGINS,
                source,
            })?;

        Ok(Run { waits })
    }
}

impl Run {
    pub fn screen(
        person: &'static str,
        session: &Path,
        last: Option<&str>,
        console: u32,
    ) -> Result<Self> {
        Asked::screen(person, session, last, console).begun()
    }

    pub fn session(person: &Person, found: &Found, is_checked: bool, console: u32) -> Result<Self> {
        Asked::session(person, found, is_checked, console).begun()
    }

    pub fn ended(mut self) -> Result<ExitStatus> {
        self.waits.wait().map_err(|source| Error::NotStarted {
            program: BEGINS,
            source,
        })
    }
}

pub fn unit_of(console: u32) -> String {
    if console == *CONSOLES.start() {
        "vde-login.service".to_owned()
    } else {
        format!("vde-login-{console}.service")
    }
}

pub fn person_of(unit: &str) -> Option<String> {
    let told = Command::new("systemctl")
        .args(["show", "--property=User", "--value", unit])
        .stdin(Stdio::null())
        .output()
        .ok()?;
    let name = String::from_utf8(told.stdout).ok()?;

    Some(name.trim().to_owned()).filter(|name| !name.is_empty())
}

pub fn password_change(name: &str) -> Command {
    stop(PASSWORD);

    let mut command = Command::new(BEGINS);

    command.args(changes_the_password_of(name));
    command
}

pub fn reading_fingers(name: &str) -> Command {
    let mut command = Command::new(beside_this_program("vde-seats"));

    command.args(["fingers", name]).env_clear();
    command
}

pub fn beside_this_program(name: &str) -> PathBuf {
    env::current_exe().map_or_else(
        |_| Path::new("/usr/lib/vde").join(name),
        |own| own.with_file_name(name),
    )
}

pub fn console_in_front() -> Option<u32> {
    front_console(Path::new("/sys/class/tty/tty0/active"))
}

pub fn locks_the_session_on(console: u32) -> bool {
    const LOCKS_WITHIN: Duration = Duration::from_secs(5);
    const LOOKS_EVERY: Duration = Duration::from_millis(50);

    let Some(session) = session_on(console) else {
        return false;
    };
    let is_asked = Command::new("loginctl")
        .args(["lock-session", "--", &session])
        .stdin(Stdio::null())
        .status()
        .is_ok_and(|status| status.success());
    let until = Instant::now() + LOCKS_WITHIN;

    while is_asked && Instant::now() < until {
        let is_locked = told_by_logind(&[
            "show-session",
            "-p",
            "LockedHint",
            "--value",
            "--",
            &session,
        ])
        .is_some_and(|told| told.trim() == "yes");

        if is_locked {
            return true;
        }

        thread::sleep(LOOKS_EVERY);
    }

    false
}

fn session_on(console: u32) -> Option<String> {
    let sessions = told_by_logind(&["show-seat", "seat0", "-p", "Sessions", "--value"])?;

    sessions.split_whitespace().find_map(|session| {
        let told = told_by_logind(&[
            "show-session",
            "-p",
            "VTNr",
            "-p",
            "Class",
            "-p",
            "State",
            "--",
            session,
        ])?;

        is_of_the_console(&told, console).then(|| session.to_owned())
    })
}

fn is_of_the_console(told: &str, console: u32) -> bool {
    let said = |name: &str| {
        told.lines()
            .filter_map(|line| line.split_once('='))
            .find(|(known, _)| *known == name)
            .map(|(_, said)| said)
    };

    said("VTNr").and_then(|number| number.parse().ok()) == Some(console)
        && said("Class").is_some_and(|class| class.starts_with("user"))
        && said("State") != Some("closing")
}

fn told_by_logind(arguments: &[&str]) -> Option<String> {
    Command::new("loginctl")
        .args(arguments)
        .stdin(Stdio::null())
        .output()
        .ok()
        .filter(|told| told.status.success())
        .and_then(|told| String::from_utf8(told.stdout).ok())
}

pub fn is_the_screen_in_front() -> bool {
    let told = Command::new("systemctl")
        .args(["show", "--property=TTYPath", "--value", SCREEN])
        .stdin(Stdio::null())
        .output()
        .ok()
        .and_then(|told| String::from_utf8(told.stdout).ok())
        .unwrap_or_default();

    told.trim()
        .strip_prefix("/dev/tty")
        .and_then(|number| number.parse().ok())
        .is_some_and(|console| console_in_front() == Some(console))
}

pub fn unlock_the_home(person: &Person, password: &Secret) {
    if !person.has_a_home_of_homed() {
        return;
    }

    let is_unlocked = activating(&person.name, password)
        .stdin(Stdio::null())
        .status()
        .is_ok_and(|status| status.success());

    if !is_unlocked {
        tracing::warn!(
            name = person.name,
            "homectl did not unlock the home, which is fine where it was unlocked already"
        );
    }
}

fn activating(name: &str, password: &Secret) -> Command {
    let mut command = Command::new("homectl");

    command
        .args(["activate", "--no-ask-password", "--", name])
        .env("PASSWORD", password.reveal());
    command
}

pub fn stop(unit: &str) {
    is_done_by_systemctl(["stop", unit]);
}

pub fn end_all_of(person: u32) {
    stop(&format!("user-{person}.slice"));
}

pub fn is_open(unit: &str) -> bool {
    is_done_by_systemctl(["is-active", unit])
}

pub fn leader_of(unit: &str) -> Result<Option<Pid>> {
    let told = Command::new("systemctl")
        .args(["show", "--property=MainPID", "--value", unit])
        .stdin(Stdio::null())
        .output()
        .map_err(|source| Error::NotAwaited { source })?;

    Ok(String::from_utf8_lossy(&told.stdout)
        .trim()
        .parse()
        .ok()
        .and_then(Pid::from_raw))
}

pub fn wait_for_the_open(unit: &str) -> Result<()> {
    let not_awaited = |source| Error::NotAwaited { source };
    let process = leader_of(unit)?;

    let Some(process) = process else {
        return Ok(());
    };

    match pidfd_open(process, PidfdFlags::empty()) {
        Ok(process) => poll(&mut [PollFd::new(&process.as_fd(), PollFlags::IN)], None)
            .map(drop)
            .map_err(|errno| not_awaited(errno.into())),
        Err(rustix::io::Errno::SRCH) => Ok(()),
        Err(errno) => Err(not_awaited(errno.into())),
    }
}

pub fn blank_the_console(number: u32) {
    if let Err(error) = blanked(Path::new(&format!("/dev/tty{number}"))) {
        tracing::debug!(
            number,
            error = &error as &dyn std::error::Error,
            "the console is not blanked"
        );
    }
}

pub fn front_console(told_at: &Path) -> Option<u32> {
    fs::read_to_string(told_at)
        .ok()?
        .trim()
        .strip_prefix("tty")?
        .parse()
        .ok()
}

fn blanked(console: &Path) -> io::Result<()> {
    const NEVER_WAITED_FOR: OFlags = OFlags::NOCTTY.union(OFlags::NONBLOCK);

    OpenOptions::new()
        .write(true)
        .custom_flags(NEVER_WAITED_FOR.bits() as i32)
        .open(console)?
        .write_all(BLANK.as_bytes())
}

pub fn show_the_console(number: u32) -> bool {
    let is_shown = Command::new("busctl")
        .args([
            "call",
            "org.freedesktop.login1",
            "/org/freedesktop/login1/seat/seat0",
            "org.freedesktop.login1.Seat",
            "SwitchTo",
            "u",
            &number.to_string(),
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .status()
        .is_ok_and(|status| status.success());

    if !is_shown {
        tracing::warn!(number, "the console could not be shown");
    }

    is_shown
}

fn is_done_by_systemctl<const MANY: usize>(asked: [&str; MANY]) -> bool {
    Command::new("systemctl")
        .arg("--quiet")
        .args(asked)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

fn changes_the_password_of(name: &str) -> Vec<String> {
    const LASTS_AT_MOST: &str = "5min";

    [
        "--pipe",
        "--wait",
        "--collect",
        "--quiet",
        "--expand-environment=no",
    ]
    .map(str::to_owned)
    .into_iter()
    .chain([
        format!("--unit={PASSWORD}"),
        format!("--property=User={name}"),
        "--property=WorkingDirectory=/".to_owned(),
        format!("--property=RuntimeMaxSec={LASTS_AT_MOST}"),
        format!("--property={HOLDS_NO_KEYS_IN_A_CORE}"),
        "--".to_owned(),
        "/usr/bin/passwd".to_owned(),
    ])
    .collect()
}

fn begun_by(shell: &Path, found: &Found, console: u32) -> Vec<OsString> {
    const KNOW_A_LOGIN: [&str; 9] = [
        "ash", "bash", "dash", "fish", "ksh", "mksh", "nu", "sh", "zsh",
    ];
    const WITH_THE_PROGRAMS_OF_THE_SYSTEM: &str = r#"[ -r /etc/profile ] && . /etc/profile; case ":$PATH:" in *:/usr/bin:*) ;; *) export PATH="/usr/local/bin:/usr/bin${PATH:+:$PATH}" ;; esac; exec "$0" "$@""#;

    let knows_a_login = shell
        .file_name()
        .and_then(OsStr::to_str)
        .is_some_and(|name| KNOW_A_LOGIN.contains(&name));
    let as_a_login = knows_a_login.then(|| OsString::from("-l"));
    let as_it_begins = format!("{BLANKS_ITS_CONSOLE}; {WITH_THE_PROGRAMS_OF_THE_SYSTEM}");
    let begins = if found.desktop.speaks_x11 {
        format!(
            "exec startx /usr/bin/env {} -- vt{console} -keeptty -nolisten tcp",
            found.begins_with
        )
    } else {
        format!("exec {}", found.begins_with)
    };

    ["/bin/sh", "-c", as_it_begins.as_str()]
        .into_iter()
        .chain(WITHOUT_THE_POWERS_OF_THE_LOGIN)
        .map(OsString::from)
        .chain([shell.into()])
        .chain(as_a_login)
        .chain(["-c".into(), begins.into()])
        .collect()
}

#[cfg(test)]
mod tests {
    use std::{
        env,
        fs::{self, OpenOptions},
        path::Path,
        process::{self, Command, Stdio},
    };

    use vde_core::Secret;
    use vde_greet::Desktop;
    use vde_password::{People, Person};

    use super::{
        Asked, BLANK, activating, blanked, changes_the_password_of, front_console,
        is_of_the_console, unit_of,
    };
    use crate::desktops::Found;

    fn person(shell: &str) -> Person {
        People::read(&format!("ada:x:1000:1000:Ada:/home/ada:{shell}"))
            .named("ada")
            .unwrap()
            .clone()
    }

    fn plasma(speaks_x11: bool) -> Found {
        Found {
            desktop: Desktop {
                id: if speaks_x11 { "x11/plasma" } else { "plasma" }.to_owned(),
                name: "Plasma".to_owned(),
                speaks_x11,
            },
            begins_with: "/usr/bin/startplasma".to_owned(),
            names: "KDE".to_owned(),
        }
    }

    fn has(asked: &Asked, argument: &str) -> bool {
        asked.arguments().iter().any(|known| known == argument)
    }

    #[test]
    fn a_session_is_begun_as_its_person_after_their_login_shell_was_read() {
        let asked = Asked::session(&person("/usr/bin/fish"), &plasma(false), true, 7);
        let arguments = asked.arguments();

        for argument in [
            "--property=User=ada",
            "--property=PAMName=vde-login",
            "--setenv=XDG_SESSION_CLASS=user",
            "--setenv=XDG_SESSION_TYPE=wayland",
            "--setenv=XDG_CURRENT_DESKTOP=KDE",
            "--setenv=DESKTOP_SESSION=plasma",
            "--setenv=XDG_SEAT_PATH=/org/freedesktop/DisplayManager/Seat0",
            "--setenv=XDG_SESSION_PATH=/org/freedesktop/DisplayManager/Session7",
        ] {
            assert!(has(&asked, argument), "{argument}");
        }

        assert_eq!(
            arguments[arguments.len() - 4..],
            ["/usr/bin/fish", "-l", "-c", "exec /usr/bin/startplasma"]
        );
    }

    #[test]
    fn a_session_is_told_whose_password_was_checked_only_where_one_was() {
        let told = "--setenv=VDE_PASSWORD_CHECKED_OF=ada";

        for is_checked in [true, false] {
            let asked = Asked::session(&person("/bin/sh"), &plasma(false), is_checked, 7);

            assert_eq!(has(&asked, told), is_checked);
        }
    }

    #[test]
    fn a_shell_that_holds_a_person_back_is_begun_and_no_other_in_its_place() {
        for shell in ["/usr/bin/rbash", "/usr/bin/lshell"] {
            let asked = Asked::session(&person(shell), &plasma(false), true, 7);

            assert_eq!(
                asked.command[6..],
                [shell, "-c", "exec /usr/bin/startplasma"]
            );
        }
    }

    #[test]
    fn a_session_finds_the_programs_of_the_system_whatever_the_settings_of_the_machine_say() {
        let asked = Asked::session(&person("/bin/sh"), &plasma(false), true, 7);
        let told = |path: &str| {
            let told = Command::new(&asked.command[0])
                .args(&asked.command[1..3])
                .args(["/bin/sh", "-c", "echo $PATH"])
                .env("PATH", path)
                .output()
                .unwrap();

            String::from_utf8(told.stdout).unwrap().trim().to_owned()
        };

        for path in ["$PATH:/home/ada/bin", "", "/opt/bin:/usr/bin"] {
            let told = told(path);
            let folders: Vec<&str> = told.split(':').collect();

            assert!(folders.contains(&"/usr/bin"), "{told}");
            assert!(
                path.split(':')
                    .all(|own| own.is_empty() || folders.contains(&own)),
                "{told}"
            );
        }
    }

    #[test]
    fn the_login_screen_finds_the_programs_of_the_system_and_no_others() {
        let says_its_path = Path::new("/bin/sh");
        let asked = Asked::screen("vde-greeter", says_its_path, None, 7);

        for path in ["$PATH:/home/ada/bin", "", "/opt/bin:/usr/bin"] {
            let told = Command::new(&asked.command[0])
                .args(&asked.command[1..6])
                .args(["/bin/sh", "-c", "echo $PATH"])
                .env("PATH", path)
                .output()
                .unwrap();
            let told = String::from_utf8(told.stdout).unwrap();

            assert!(
                told.ends_with("/usr/local/sbin:/usr/local/bin:/usr/bin\n"),
                "{told}"
            );
        }
    }

    #[test]
    fn a_session_is_begun_without_the_powers_its_login_was_given() {
        let tells_its_powers = Found {
            begins_with: "grep -e ^CapInh -e ^CapAmb /proc/self/status".to_owned(),
            ..plasma(false)
        };
        let asked = Asked::session(&person("/bin/sh"), &tells_its_powers, true, 7);

        let told = Command::new(&asked.command[0])
            .args(&asked.command[1..])
            .env("HOME", "/nonexistent")
            .output()
            .unwrap();
        let told = String::from_utf8(told.stdout).unwrap();
        let powers: Vec<u64> = told
            .lines()
            .filter(|line| line.starts_with("Cap"))
            .filter_map(|line| line.split_whitespace().last())
            .map(|power| u64::from_str_radix(power, 16).unwrap())
            .collect();

        assert_eq!(powers, [0, 0], "{told}");
    }

    #[test]
    fn a_password_is_changed_by_the_program_of_the_system_run_as_its_person_and_heard_over_pipes() {
        let asked = changes_the_password_of("ada");

        for argument in [
            "--pipe",
            "--wait",
            "--property=User=ada",
            "--property=LimitCORE=0",
        ] {
            assert!(asked.iter().any(|known| known == argument), "{argument}");
        }

        assert_eq!(asked[asked.len() - 2..], ["--", "/usr/bin/passwd"]);
    }

    #[test]
    fn a_home_of_homed_is_unlocked_with_the_password_said_in_the_environment_alone() {
        let command = activating("nora", &Secret::of("it's me"));
        let said: Vec<_> = command.get_args().collect();

        assert_eq!(said, ["activate", "--no-ask-password", "--", "nora"]);
        assert!(command.get_envs().any(|(name, value)| {
            name == "PASSWORD" && value.is_some_and(|value| value == "it's me")
        }));
    }

    #[test]
    fn each_session_blanks_its_console_and_hides_the_cursor_before_anything_else_of_it_runs() {
        let folder = env::temp_dir().join(format!("vde-console-{}", process::id()));

        fs::create_dir_all(&folder).unwrap();

        for (name, asked) in [
            (
                "screen",
                Asked::screen("vde-greeter", Path::new("/bin/true"), None, 7),
            ),
            (
                "session",
                Asked::session(&person("/bin/true"), &plasma(false), true, 7),
            ),
        ] {
            let console = folder.join(name);

            fs::write(&console, "").unwrap();

            let status = Command::new(&asked.command[0])
                .args(&asked.command[1..])
                .stdin(
                    OpenOptions::new()
                        .read(true)
                        .write(true)
                        .open(&console)
                        .unwrap(),
                )
                .stdout(Stdio::null())
                .status()
                .unwrap();

            assert!(status.success(), "{name}");
            assert_eq!(fs::read_to_string(&console).unwrap(), BLANK, "{name}");
        }

        let console = folder.join("own");

        fs::write(&console, "").unwrap();
        blanked(&console).unwrap();

        assert_eq!(fs::read_to_string(&console).unwrap(), BLANK);
        assert!(blanked(&folder.join("none")).is_err());
        assert!(!folder.join("none").exists());

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_desktop_of_x11_gets_its_server_on_the_same_console() {
        let asked = Asked::session(&person("/bin/bash"), &plasma(true), true, 7);
        let command = asked.command[9].to_string_lossy().into_owned();

        assert!(has(&asked, "--setenv=XDG_SESSION_TYPE=x11"));
        assert!(command.starts_with("exec startx /usr/bin/env /usr/bin/startplasma -- vt7 "));
    }

    #[test]
    fn the_login_screen_is_a_session_of_its_own_account_that_logs_nobody_in() {
        let session = Path::new("/usr/lib/vde/vde-session");
        let asked = Asked::screen("vde-greeter", session, Some("nora"), 7);

        assert!(has(&asked, "--property=User=vde-greeter"));
        assert!(has(&asked, "--property=PAMName=vde-greeter"));
        assert!(has(&asked, "--setenv=XDG_SESSION_CLASS=greeter"));
        assert!(has(&asked, "--setenv=VDE_LOOKS_LIKE=nora"));
        assert!(has(&asked, "--greeter"));
    }

    #[test]
    fn the_login_screen_can_gain_no_more_than_its_compositor_needs_and_leaves_no_core() {
        let session = Path::new("/usr/lib/vde/vde-session");
        let screen = Asked::screen("vde-greeter", session, None, 7);
        let desktop = Asked::session(&person("/bin/sh"), &plasma(false), true, 7);

        for bound in [
            "--property=CapabilityBoundingSet=CAP_SYS_NICE CAP_WAKE_ALARM",
            "--property=LimitCORE=0",
        ] {
            assert!(has(&screen, bound), "{bound}");
            assert!(!has(&desktop, bound), "{bound}");
        }

        let tells = Asked::screen("vde-greeter", Path::new("/bin/echo"), None, 7);
        let told = Command::new(&tells.command[0])
            .args(&tells.command[1..])
            .output()
            .unwrap();

        assert_eq!(
            screen.command[3..6],
            ["/usr/bin/setpriv", "--ambient-caps=-all", "--inh-caps=-all"]
        );
        assert!(told.stdout.ends_with(b"--greeter\n"));
    }

    #[test]
    fn each_session_has_a_console_and_a_unit_of_its_own() {
        let first = Asked::session(&person("/bin/sh"), &plasma(false), true, 7);
        let beside = Asked::session(&person("/bin/sh"), &plasma(true), true, 9);

        for (asked, console, unit) in [
            (&first, 7, "vde-login.service"),
            (&beside, 9, "vde-login-9.service"),
        ] {
            assert_eq!(unit_of(console), unit);

            for argument in [
                format!("--unit={unit}"),
                format!("--property=TTYPath=/dev/tty{console}"),
                format!("--setenv=XDG_VTNR={console}"),
            ] {
                assert!(has(asked, &argument), "{argument}");
            }
        }

        assert!(beside.command[9].to_string_lossy().contains(" -- vt9 "));
    }

    #[test]
    fn only_the_open_session_of_a_person_on_that_console_is_the_one_to_be_locked() {
        assert!(is_of_the_console("VTNr=8\nClass=user\nState=active\n", 8));

        for other in [
            "VTNr=7\nClass=user\nState=online\n",
            "VTNr=8\nClass=greeter\nState=active\n",
            "VTNr=8\nClass=user\nState=closing\n",
            "VTNr=\nClass=user\nState=active\n",
            "",
        ] {
            assert!(!is_of_the_console(other, 8), "{other}");
        }
    }

    #[test]
    fn the_console_in_front_is_read_as_the_kernel_tells_it() {
        let told_at = env::temp_dir().join(format!("vde-front-{}", process::id()));

        for (told, console) in [
            ("tty7\n", Some(7)),
            ("tty12\n", Some(12)),
            ("ttyS0\n", None),
            ("", None),
        ] {
            fs::write(&told_at, told).unwrap();

            assert_eq!(front_console(&told_at), console, "{told:?}");
        }

        fs::remove_file(&told_at).unwrap();

        assert_eq!(front_console(&told_at), None);
    }
}
