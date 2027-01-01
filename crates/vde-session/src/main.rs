mod door;
mod error;
mod parts;
mod x11_door;

use std::{
    env,
    process::{Command, ExitCode, Stdio},
    thread,
    time::Duration,
};

use vde_config::Settings;
use vde_greet::{LOOKS_LIKE, look_of};
use vde_supervisor::{Ended, Supervisor};

use crate::{
    door::Door,
    error::{Error, Result},
    x11_door::X11Door,
};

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

    let x11 = X11Door::opened()
        .inspect_err(|error| {
            tracing::warn!(
                error = error as &dyn std::error::Error,
                "programs that speak X11 do not open"
            );
        })
        .ok();

    let of_the_keyring = door::of_the_keyring(&runtime_folder)
        .inspect_err(|error| {
            tracing::warn!(
                error = error as &dyn std::error::Error,
                "the keyring opens its door itself"
            );
        })
        .ok();

    let parts = parts::all(&door, x11.as_ref(), of_the_keyring)?;
    let told_for_secrets = parts::told_for_secrets()?;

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

fn looks_like_the_last_desktop() {
    let Ok(last) = env::var(LOOKS_LIKE) else {
        return;
    };

    if let Err(error) = Settings::wears_the_look_in(&look_of(&last), true) {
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
    const OF_THE_LOOKS: [&str; 4] = [
        "GTK_USE_PORTAL",
        "QT_QPA_PLATFORMTHEME",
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
    use super::{Shows, words_that_take_back};
    use crate::error::Error;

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
            words_that_take_back(&["SUDO_ASKPASS"], said),
            [
                vec![
                    "unset-environment",
                    "GTK_USE_PORTAL",
                    "QT_QPA_PLATFORMTHEME",
                    "XDG_CONFIG_DIRS",
                    "SUDO_ASKPASS"
                ],
                vec!["set-environment", "XDG_DATA_DIRS=/usr/share"],
            ]
        );
    }
}
