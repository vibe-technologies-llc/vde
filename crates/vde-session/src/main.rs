mod door;
mod error;
mod parts;
mod ssh_agent;
mod x11_door;

use std::{
    env,
    process::{Command, ExitCode, Stdio},
    sync::mpsc::channel,
    thread,
    time::Duration,
};

use vde_config::{Session, SessionPart, Settings};
use vde_greet::{LOOKS_LIKE, look_of};
use vde_supervisor::{Ended, Supervisor};

use crate::{
    door::Door,
    error::{Error, Result},
    ssh_agent::SshAgent,
    x11_door::X11Door,
};

const UNTIL_THE_SETTINGS_ARE_READ: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shows {
    Desktop,
    LoginScreen,
}

impl Shows {
    fn asked_for(mut said: impl Iterator<Item = String>) -> Result<Self> {
        let shows = match said.next().as_deref() {
            None => Self::Desktop,
            Some("--greeter") => Self::LoginScreen,

            Some(word) => {
                return Err(Error::NotUnderstood {
                    word: word.to_owned(),
                });
            }
        };

        match said.next() {
            None => Ok(shows),
            Some(word) => Err(Error::NotUnderstood { word }),
        }
    }
}

fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .init();

    vde_core::outcome("vde-session", done())
}

fn done() -> Result<()> {
    let shows = Shows::asked_for(env::args().skip(1))?;

    let runtime_folder = door::runtime_folder()?;
    let door = Door::opened(&runtime_folder)?;

    if shows == Shows::LoginScreen {
        door.begins_locked()?;
        looks_like_the_last_desktop();

        return outcome_of(Supervisor::new(parts::of_the_login_screen(&door)?)?.run()?);
    }

    let chosen = chosen_by(Settings::load, UNTIL_THE_SETTINGS_ARE_READ);
    let x11 = chosen
        .begins(SessionPart::X11)
        .then(X11Door::opened)
        .and_then(|opened| {
            opened
                .inspect_err(|error| {
                    tracing::warn!(
                        error = error as &dyn std::error::Error,
                        "programs that speak X11 do not open"
                    );
                })
                .ok()
        });

    let of_the_keyring = chosen
        .begins(SessionPart::Keyring)
        .then(|| door::of_the_keyring(&runtime_folder))
        .and_then(|opened| {
            opened
                .inspect_err(|error| {
                    tracing::warn!(
                        error = error as &dyn std::error::Error,
                        "the keyring opens its door itself"
                    );
                })
                .ok()
        });

    let ssh_agent = SshAgent::prepared(&runtime_folder, door.name());
    let parts = parts::all(
        &door,
        x11.as_ref(),
        of_the_keyring,
        ssh_agent.as_ref(),
        &chosen,
    )?;
    let mut told_for_secrets = parts::told_for_secrets()?;

    if ssh_agent.is_some() {
        told_for_secrets.push(ssh_agent::VARIABLE);
    }

    tracing::info!(display = door.name(), "the session begins");

    let ended = Supervisor::new(parts)?.run();
    let is_locked = door.is_locked();

    what_belongs_to_it_ends();
    is_taken_back(&told_for_secrets, |name| env::var(name).ok());

    if is_locked && was_begun_from_a_shell() {
        the_login_ends();
    }

    outcome_of(ended?)
}

fn chosen_by(
    reads: impl FnOnce() -> vde_config::Result<Settings> + Send + 'static,
    patience: Duration,
) -> Session {
    let (tells, told) = channel();

    thread::spawn(move || {
        let _ = tells.send(reads().map(|settings| settings.session));
    });

    match told.recv_timeout(patience) {
        Ok(Ok(session)) => session,

        Ok(Err(error)) => {
            tracing::warn!(
                error = &error as &dyn std::error::Error,
                "every part begins, as the settings cannot be read"
            );
            Session::default()
        }

        Err(_) => {
            tracing::warn!("every part begins, as the settings were not read in time");
            Session::default()
        }
    }
}

fn looks_like_the_last_desktop() {
    let Some(look) = env::var(LOOKS_LIKE).ok().and_then(|last| look_of(&last)) else {
        return;
    };

    if let Err(error) = Settings::wears_the_look_in(&look, true) {
        tracing::info!(
            error = &error as &dyn std::error::Error,
            "the login screen looks as it did"
        );
    }
}

fn outcome_of(ended: Ended) -> Result<()> {
    match ended {
        Ended::Asked | Ended::LoggedOut => Ok(()),
        Ended::GaveUp { part } => Err(Error::GaveUp { part }),
    }
}

fn was_begun_from_a_shell() -> bool {
    env::var("XDG_SESSION_TYPE").is_ok_and(|kind| kind == "tty")
}

fn the_login_ends() {
    const UNTIL_IT_IS_GONE: Duration = Duration::from_secs(5);

    let session = env::var("XDG_SESSION_ID").unwrap_or_default();
    let is_ended = Command::new("loginctl")
        .args(["terminate-session", &session])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success());

    if is_ended {
        thread::sleep(UNTIL_IT_IS_GONE);
    } else {
        tracing::error!("the session was locked and its login does not end, so nobody gets in");

        loop {
            thread::park();
        }
    }
}

fn what_belongs_to_it_ends() {
    systemd_is_told(&["stop", "vde-session.target"]);
}

fn is_taken_back(for_secrets: &[&'static str], said: impl Fn(&str) -> Option<String>) {
    for words in words_that_take_back(for_secrets, said) {
        let words: Vec<&str> = words.iter().map(String::as_str).collect();

        systemd_is_told(&words);
    }
}

fn words_that_take_back(
    for_secrets: &[&'static str],
    said: impl Fn(&str) -> Option<String>,
) -> [Vec<String>; 2] {
    const OF_THE_LOOKS: [&str; 6] = [
        "GTK_USE_PORTAL",
        "QT_QPA_PLATFORMTHEME",
        "SDL_GAMECONTROLLERCONFIG",
        "SDL_JOYSTICK_LINUX_DEADZONES",
        "XDG_CONFIG_DIRS",
        "XDG_DATA_DIRS",
    ];

    let (before, new): (Vec<_>, Vec<_>) = OF_THE_LOOKS
        .into_iter()
        .map(|name| (name, said(name)))
        .partition(|(_, before)| before.is_some());

    let forgotten = new
        .into_iter()
        .map(|(name, _)| name)
        .chain(for_secrets.iter().copied())
        .map(str::to_owned);
    let restored = before
        .into_iter()
        .filter_map(|(name, before)| Some(format!("{name}={}", before?)));

    [
        std::iter::once("unset-environment".to_owned())
            .chain(forgotten)
            .collect(),
        std::iter::once("set-environment".to_owned())
            .chain(restored)
            .collect(),
    ]
}

fn systemd_is_told(words: &[&str]) {
    if words.len() < 2 {
        return;
    }

    let _ = Command::new("systemctl")
        .args(["--user", "--no-block"])
        .args(words)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

#[cfg(test)]
mod tests {
    use std::{env, path::Path, thread, time::Duration};

    use vde_config::{Session, SessionPart, Settings};

    use super::{Shows, chosen_by, words_that_take_back};
    use crate::error::Error;

    #[test]
    fn settings_that_are_broken_or_never_read_leave_every_part_on_and_the_way_in_open() {
        const PATIENCE: Duration = Duration::from_secs(5);
        const SHORT: Duration = Duration::from_millis(20);

        let without_the_panel = Session {
            without: vec![SessionPart::Panel],
            ..Session::default()
        };
        let wanted = without_the_panel.clone();

        assert_eq!(
            chosen_by(
                move || {
                    Ok(Settings {
                        session: wanted,
                        ..Settings::default()
                    })
                },
                PATIENCE
            ),
            without_the_panel
        );
        assert_eq!(
            chosen_by(|| Settings::read(&env::temp_dir()), PATIENCE),
            Session::default()
        );
        assert_eq!(
            chosen_by(|| panic!("the settings are worse than broken"), PATIENCE),
            Session::default()
        );
        assert_eq!(
            chosen_by(
                || {
                    thread::sleep(PATIENCE);
                    Settings::read(Path::new("/nowhere"))
                },
                SHORT
            ),
            Session::default()
        );
    }

    #[test]
    fn a_word_that_means_nothing_starts_no_second_desktop() {
        let asked = |words: &[&str]| Shows::asked_for(words.iter().map(ToString::to_string));
        let is_refused = |words: &[&str]| matches!(asked(words), Err(Error::NotUnderstood { .. }));

        assert_eq!(asked(&[]).unwrap(), Shows::Desktop);
        assert_eq!(asked(&["--greeter"]).unwrap(), Shows::LoginScreen);

        assert!(is_refused(&["--help"]));
        assert!(is_refused(&["--version"]));
        assert!(is_refused(&["--greeter", "--help"]));
    }

    #[test]
    fn what_the_bus_was_told_is_as_it_was_before_once_the_desktop_ends() {
        let said = |name: &str| (name == "XDG_DATA_DIRS").then(|| "/usr/share".to_owned());

        assert_eq!(
            words_that_take_back(&["SUDO_ASKPASS", "SSH_AUTH_SOCK"], said),
            [
                vec![
                    "unset-environment",
                    "GTK_USE_PORTAL",
                    "QT_QPA_PLATFORMTHEME",
                    "SDL_GAMECONTROLLERCONFIG",
                    "SDL_JOYSTICK_LINUX_DEADZONES",
                    "XDG_CONFIG_DIRS",
                    "SUDO_ASKPASS",
                    "SSH_AUTH_SOCK"
                ],
                vec!["set-environment", "XDG_DATA_DIRS=/usr/share"],
            ]
        );
    }
}
