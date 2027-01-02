use std::{collections::HashMap, env, os::unix::net::UnixStream, path::PathBuf};

use vde_pads::{ENV_SDL_GAMECONTROLLERCONFIG, ENV_SDL_LINUX_DEADZONES, SessionEnvironment};
use zbus::{Connection, OwnedVariant};

const DISPLAY: &str = "WAYLAND_DISPLAY";
const TOLD: [&str; 15] = [
    DISPLAY,
    "DISPLAY",
    "GTK_USE_PORTAL",
    "QT_QPA_PLATFORMTHEME",
    "QT_WAYLAND_RECONNECT",
    "SSH_ASKPASS",
    "SSH_ASKPASS_REQUIRE",
    "SSH_AUTH_SOCK",
    "SUDO_ASKPASS",
    "XCURSOR_PATH",
    "XDG_CONFIG_DIRS",
    "XDG_CURRENT_DESKTOP",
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

    let _ = bus
        .call_method(
            Some(SYSTEMD),
            SYSTEMD_AT,
            Some(MANAGER),
            "TryRestartUnit",
            &(ASKS_US, "replace"),
        )
        .await;

    Ok(())
}

pub async fn update_gamepad_environment(
    bus: &Connection,
    env: &SessionEnvironment,
) -> zbus::Result<()> {
    const BUS: &str = "org.freedesktop.DBus";
    const BUS_AT: &str = "/org/freedesktop/DBus";

    let before = environment(bus).await.unwrap_or_default();

    if let Some(other) = display_of(&before)
        && env::var(DISPLAY)
            .ok()
            .is_some_and(|display| display != other)
        && is_answered(&other)
    {
        return Ok(());
    }

    let has_var = |name: &str| {
        before
            .iter()
            .filter_map(|line| line.split_once('='))
            .any(|(key, value)| key == name && !value.is_empty())
    };
    let had_config = has_var(ENV_SDL_GAMECONTROLLERCONFIG);
    let had_deadzones = has_var(ENV_SDL_LINUX_DEADZONES);

    if env.is_empty() && !had_config && !had_deadzones {
        return Ok(());
    }

    let mut to_set_systemd = Vec::new();
    let mut to_unset_systemd = Vec::new();
    let mut to_set_bus: HashMap<&str, String> = HashMap::new();

    match &env.sdl_gamecontrollerconfig {
        Some(config) => {
            to_set_systemd.push(format!("{ENV_SDL_GAMECONTROLLERCONFIG}={config}"));
            to_set_bus.insert(ENV_SDL_GAMECONTROLLERCONFIG, config.clone());
        }

        None if had_config => {
            to_unset_systemd.push(ENV_SDL_GAMECONTROLLERCONFIG);
            to_set_bus.insert(ENV_SDL_GAMECONTROLLERCONFIG, String::new());
        }

        None => {}
    }

    if env.sdl_linux_deadzones {
        to_set_systemd.push(format!("{ENV_SDL_LINUX_DEADZONES}=1"));
        to_set_bus.insert(ENV_SDL_LINUX_DEADZONES, "1".to_owned());
    } else if had_deadzones {
        to_unset_systemd.push(ENV_SDL_LINUX_DEADZONES);
        to_set_bus.insert(ENV_SDL_LINUX_DEADZONES, String::new());
    }

    if !to_set_systemd.is_empty() {
        let _ = bus
            .call_method(
                Some(SYSTEMD),
                SYSTEMD_AT,
                Some(MANAGER),
                "SetEnvironment",
                &(to_set_systemd,),
            )
            .await;
    }

    if !to_unset_systemd.is_empty() {
        let _ = bus
            .call_method(
                Some(SYSTEMD),
                SYSTEMD_AT,
                Some(MANAGER),
                "UnsetEnvironment",
                &(to_unset_systemd,),
            )
            .await;
    }

    if !to_set_bus.is_empty() {
        bus.call_method(
            Some(BUS),
            BUS_AT,
            Some(BUS),
            "UpdateActivationEnvironment",
            &(to_set_bus,),
        )
        .await?;
    }

    Ok(())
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
    use std::{collections::HashMap, env, os::unix::net::UnixStream, sync::Arc, thread};

    use parking_lot::Mutex;
    use zbus::{Guid, block_on, connection::Builder, interface};

    use super::{
        ASKS_US, DISPLAY, SYSTEMD_AT, display_of, of_git, told_to_what_the_bus_starts,
        update_gamepad_environment,
    };

    struct MockManager {
        environment: Arc<Mutex<Vec<String>>>,
        begun_anew: Arc<Mutex<Vec<String>>>,
        set_env: Arc<Mutex<Vec<String>>>,
        unset_env: Arc<Mutex<Vec<String>>>,
    }

    #[interface(name = "org.freedesktop.systemd1.Manager")]
    impl MockManager {
        #[zbus(property)]
        fn environment(&self) -> Vec<String> {
            self.environment.lock().clone()
        }

        fn set_environment(&self, assignments: Vec<String>) {
            let mut env = self.environment.lock();

            for entry in &assignments {
                if let Some((key, _)) = entry.split_once('=') {
                    env.retain(|existing| existing.split_once('=').is_none_or(|(k, _)| k != key));
                }

                env.push(entry.clone());
            }

            self.set_env.lock().extend(assignments);
        }

        fn unset_environment(&self, names: Vec<String>) {
            let mut env = self.environment.lock();

            for name in &names {
                env.retain(|existing| existing.split_once('=').is_none_or(|(k, _)| k != name));
            }

            self.unset_env.lock().extend(names);
        }

        fn try_restart_unit(&self, unit: String, _mode: &str) {
            self.begun_anew.lock().push(unit);
        }
    }

    struct MockBus {
        updates: Arc<Mutex<Vec<HashMap<String, String>>>>,
    }

    #[interface(name = "org.freedesktop.DBus")]
    impl MockBus {
        fn update_activation_environment(&self, environment: HashMap<String, String>) {
            self.updates.lock().push(environment);
        }
    }

    #[test]
    fn a_portal_that_began_between_two_logins_is_begun_anew() {
        let begun_anew = Arc::new(Mutex::new(Vec::new()));
        let left_by_the_last_login = [DISPLAY, "XDG_CURRENT_DESKTOP"]
            .into_iter()
            .filter_map(|name| Some(format!("{name}={}", env::var(name).ok()?)))
            .collect();

        let mock = MockManager {
            environment: Arc::new(Mutex::new(left_by_the_last_login)),
            begun_anew: Arc::clone(&begun_anew),
            set_env: Arc::default(),
            unset_env: Arc::default(),
        };
        let (ours, theirs) = UnixStream::pair().unwrap();

        let server = thread::spawn(move || {
            let served = Builder::unix_stream(theirs)
                .server(Guid::generate())
                .p2p()
                .serve_at(SYSTEMD_AT, mock)
                .serve_at(
                    "/org/freedesktop/DBus",
                    MockBus {
                        updates: Arc::default(),
                    },
                );

            block_on(served.build()).unwrap()
        });
        let client = block_on(Builder::unix_stream(ours).p2p().build()).unwrap();
        let _server = server.join().unwrap();

        block_on(told_to_what_the_bus_starts(&client)).unwrap();

        assert_eq!(*begun_anew.lock(), [ASKS_US]);
    }

    #[test]
    fn what_git_is_told_goes_on_only_where_it_is_one_whole_setting() {
        assert_eq!(of_git(Some("1")).count(), 3);
        assert_eq!(of_git(Some("2")).count(), 0);
        assert_eq!(of_git(None).count(), 0);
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

    #[test]
    fn clean_start_with_no_gamepad_settings_tells_nothing_to_systemd_or_dbus() {
        let set_env = Arc::new(Mutex::new(Vec::<String>::new()));
        let unset_env = Arc::new(Mutex::new(Vec::<String>::new()));
        let bus_updates = Arc::new(Mutex::new(Vec::<HashMap<String, String>>::new()));

        let mock = MockManager {
            environment: Arc::new(Mutex::new(vec!["LANG=C".to_owned()])),
            begun_anew: Arc::default(),
            set_env: Arc::clone(&set_env),
            unset_env: Arc::clone(&unset_env),
        };
        let bus_mock = MockBus {
            updates: Arc::clone(&bus_updates),
        };
        let (ours, theirs) = UnixStream::pair().unwrap();

        let server = thread::spawn(move || {
            let served = Builder::unix_stream(theirs)
                .server(Guid::generate())
                .p2p()
                .serve_at(SYSTEMD_AT, mock)
                .serve_at("/org/freedesktop/DBus", bus_mock);

            block_on(served.build()).unwrap()
        });
        let client = block_on(Builder::unix_stream(ours).p2p().build()).unwrap();
        let _server = server.join().unwrap();

        block_on(update_gamepad_environment(
            &client,
            &vde_pads::SessionEnvironment::default(),
        ))
        .unwrap();

        assert!(set_env.lock().is_empty());
        assert!(unset_env.lock().is_empty());
        assert!(bus_updates.lock().is_empty());
    }

    #[test]
    fn stale_gamepad_environment_from_an_unclean_session_is_cleared_on_start() {
        let set_env = Arc::new(Mutex::new(Vec::<String>::new()));
        let unset_env = Arc::new(Mutex::new(Vec::<String>::new()));
        let bus_updates = Arc::new(Mutex::new(Vec::<HashMap<String, String>>::new()));

        let mock = MockManager {
            environment: Arc::new(Mutex::new(vec![
                "SDL_GAMECONTROLLERCONFIG=stale".to_owned(),
                "SDL_JOYSTICK_LINUX_DEADZONES=1".to_owned(),
            ])),
            begun_anew: Arc::default(),
            set_env: Arc::clone(&set_env),
            unset_env: Arc::clone(&unset_env),
        };
        let bus_mock = MockBus {
            updates: Arc::clone(&bus_updates),
        };
        let (ours, theirs) = UnixStream::pair().unwrap();

        let server = thread::spawn(move || {
            let served = Builder::unix_stream(theirs)
                .server(Guid::generate())
                .p2p()
                .serve_at(SYSTEMD_AT, mock)
                .serve_at("/org/freedesktop/DBus", bus_mock);

            block_on(served.build()).unwrap()
        });
        let client = block_on(Builder::unix_stream(ours).p2p().build()).unwrap();
        let _server = server.join().unwrap();

        block_on(update_gamepad_environment(
            &client,
            &vde_pads::SessionEnvironment::default(),
        ))
        .unwrap();

        assert!(set_env.lock().is_empty());
        assert!(
            unset_env
                .lock()
                .iter()
                .any(|name| name == "SDL_GAMECONTROLLERCONFIG")
        );
        assert!(
            unset_env
                .lock()
                .iter()
                .any(|name| name == "SDL_JOYSTICK_LINUX_DEADZONES")
        );
        assert_eq!(bus_updates.lock().len(), 1);
    }

    #[test]
    fn gamepad_environment_is_set_and_unset_on_systemd_and_dbus() {
        let set_env = Arc::new(Mutex::new(Vec::<String>::new()));
        let unset_env = Arc::new(Mutex::new(Vec::<String>::new()));
        let bus_updates = Arc::new(Mutex::new(Vec::<HashMap<String, String>>::new()));

        let mock = MockManager {
            environment: Arc::new(Mutex::new(Vec::new())),
            begun_anew: Arc::default(),
            set_env: Arc::clone(&set_env),
            unset_env: Arc::clone(&unset_env),
        };
        let bus_mock = MockBus {
            updates: Arc::clone(&bus_updates),
        };
        let (ours, theirs) = UnixStream::pair().unwrap();

        let server = thread::spawn(move || {
            let served = Builder::unix_stream(theirs)
                .server(Guid::generate())
                .p2p()
                .serve_at(SYSTEMD_AT, mock)
                .serve_at("/org/freedesktop/DBus", bus_mock);

            block_on(served.build()).unwrap()
        });
        let client = block_on(Builder::unix_stream(ours).p2p().build()).unwrap();
        let _server = server.join().unwrap();

        let active = vde_pads::SessionEnvironment {
            sdl_gamecontrollerconfig: Some(
                "030000005e040000120b00000f050000,Xbox,a:b1,platform:Linux,".to_owned(),
            ),
            sdl_linux_deadzones: true,
        };

        block_on(update_gamepad_environment(&client, &active)).unwrap();

        assert!(
            set_env
                .lock()
                .iter()
                .any(|entry| entry.starts_with("SDL_GAMECONTROLLERCONFIG="))
        );
        assert!(
            set_env
                .lock()
                .iter()
                .any(|entry| entry == "SDL_JOYSTICK_LINUX_DEADZONES=1")
        );

        block_on(update_gamepad_environment(
            &client,
            &vde_pads::SessionEnvironment::default(),
        ))
        .unwrap();

        assert!(
            unset_env
                .lock()
                .iter()
                .any(|name| name == "SDL_GAMECONTROLLERCONFIG")
        );
        assert!(
            unset_env
                .lock()
                .iter()
                .any(|name| name == "SDL_JOYSTICK_LINUX_DEADZONES")
        );
        assert_eq!(bus_updates.lock().len(), 2);
    }
}
