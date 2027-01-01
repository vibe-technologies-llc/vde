use std::{collections::HashMap, env, os::unix::net::UnixStream, path::PathBuf};

use zbus::{Connection, OwnedVariant};

const DISPLAY: &str = "WAYLAND_DISPLAY";
const DESKTOP: &str = "XDG_CURRENT_DESKTOP";
const TOLD: [&str; 14] = [
    DISPLAY,
    "DISPLAY",
    "GTK_USE_PORTAL",
    "QT_QPA_PLATFORMTHEME",
    "QT_WAYLAND_RECONNECT",
    "SSH_ASKPASS",
    "SSH_ASKPASS_REQUIRE",
    "SUDO_ASKPASS",
    "XCURSOR_PATH",
    "XDG_CONFIG_DIRS",
    DESKTOP,
    "XDG_DATA_DIRS",
    "XDG_SESSION_TYPE",
    "_JAVA_AWT_WM_NONREPARENTING",
];
const TOLD_OF_GIT: [&str; 3] = ["GIT_CONFIG_COUNT", "GIT_CONFIG_KEY_0", "GIT_CONFIG_VALUE_0"];
const SYSTEMD: &str = "org.freedesktop.systemd1";
const SYSTEMD_AT: &str = "/org/freedesktop/systemd1";
const SESSION: &str = "vde-session.target";
const ASKS_US: &str = "xdg-desktop-portal.service";
const MANAGER: &str = "org.freedesktop.systemd1.Manager";

pub async fn told_to_what_the_bus_starts(bus: &Connection) -> zbus::Result<()> {
    const BUS: &str = "org.freedesktop.DBus";
    const BUS_AT: &str = "/org/freedesktop/DBus";

    let ours: HashMap<&str, String> = TOLD
        .into_iter()
        .chain(of_git(env::var(TOLD_OF_GIT[0]).ok().as_deref()))
        .filter_map(|name| Some((name, env::var(name).ok()?)))
        .collect();
    let before = environment(bus).await.unwrap_or_default();

    if let Some(other) = display_of(&before)
        && ours.get(DISPLAY).is_some_and(|display| *display != other)
        && is_answered(&other)
    {
        eprintln!("vde-portal: {other} is another desktop on this bus and keeps what it starts");
        return Ok(());
    }

    let is_known = knows_this_desktop(&before, &ours);
    let lines: Vec<String> = ours
        .iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect();
    let _ = bus
        .call_method(
            Some(SYSTEMD),
            SYSTEMD_AT,
            Some(MANAGER),
            "SetEnvironment",
            &(lines,),
        )
        .await;

    bus.call_method(
        Some(BUS),
        BUS_AT,
        Some(BUS),
        "UpdateActivationEnvironment",
        &(ours,),
    )
    .await?;

    let _ = bus
        .call_method(
            Some(SYSTEMD),
            SYSTEMD_AT,
            Some(MANAGER),
            "StartUnit",
            &(SESSION, "replace"),
        )
        .await;

    if !is_known {
        let _ = bus
            .call_method(
                Some(SYSTEMD),
                SYSTEMD_AT,
                Some(MANAGER),
                "TryRestartUnit",
                &(ASKS_US, "replace"),
            )
            .await;
    }

    Ok(())
}

fn knows_this_desktop(environment: &[String], ours: &HashMap<&str, String>) -> bool {
    [DISPLAY, DESKTOP].into_iter().all(|name| {
        let known = environment
            .iter()
            .filter_map(|line| line.split_once('='))
            .find(|(known, _)| *known == name)
            .map(|(_, value)| value);

        known == ours.get(name).map(String::as_str)
    })
}

fn of_git(count: Option<&str>) -> impl Iterator<Item = &'static str> {
    (count == Some("1"))
        .then_some(TOLD_OF_GIT)
        .into_iter()
        .flatten()
}

async fn environment(bus: &Connection) -> Option<Vec<String>> {
    let answer = bus
        .call_method(
            Some(SYSTEMD),
            SYSTEMD_AT,
            Some("org.freedesktop.DBus.Properties"),
            "Get",
            &(MANAGER, "Environment"),
        )
        .await
        .ok()?;
    let value: OwnedVariant = answer.body().deserialize().ok()?;

    Vec::<String>::try_from(value).ok()
}

fn display_of(environment: &[String]) -> Option<String> {
    environment
        .iter()
        .filter_map(|line| line.split_once('='))
        .find(|(name, _)| *name == DISPLAY)
        .map(|(_, display)| display.to_owned())
        .filter(|display| !display.is_empty())
}

fn is_answered(display: &str) -> bool {
    env::var_os("XDG_RUNTIME_DIR")
        .map(|folder| PathBuf::from(folder).join(display))
        .is_some_and(|place| UnixStream::connect(place).is_ok())
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::{DESKTOP, DISPLAY, display_of, knows_this_desktop, of_git};

    #[test]
    fn what_git_is_told_goes_on_only_where_it_is_one_whole_setting() {
        assert_eq!(of_git(Some("1")).count(), 3);
        assert_eq!(of_git(Some("2")).count(), 0);
        assert_eq!(of_git(None).count(), 0);
    }

    #[test]
    fn what_began_before_this_desktop_was_told_does_not_know_it() {
        let ours = HashMap::from([
            (DISPLAY, "wayland-0".to_owned()),
            (DESKTOP, "VDE".to_owned()),
        ]);
        let knows = |lines: &[&str]| {
            let environment: Vec<String> = lines.iter().map(|line| (*line).to_owned()).collect();

            knows_this_desktop(&environment, &ours)
        };

        assert!(!knows(&[]));
        assert!(!knows(&["WAYLAND_DISPLAY=wayland-0"]));
        assert!(!knows(&[
            "WAYLAND_DISPLAY=wayland-0",
            "XDG_CURRENT_DESKTOP=KDE"
        ]));
        assert!(!knows(&[
            "WAYLAND_DISPLAY=wayland-1",
            "XDG_CURRENT_DESKTOP=VDE"
        ]));
        assert!(knows(&[
            "LANG=C",
            "WAYLAND_DISPLAY=wayland-0",
            "XDG_CURRENT_DESKTOP=VDE"
        ]));
    }

    #[test]
    fn the_display_of_another_desktop_is_found_among_the_rest() {
        let environment = |display: &str| vec!["LANG=C".to_owned(), display.to_owned()];

        assert_eq!(
            display_of(&environment("WAYLAND_DISPLAY=wayland-0")).as_deref(),
            Some("wayland-0")
        );
        assert_eq!(display_of(&environment("WAYLAND_DISPLAY=")), None);
        assert_eq!(display_of(&environment("DISPLAY=:0")), None);
    }
}
