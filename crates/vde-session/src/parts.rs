use std::{
    env,
    ffi::OsString,
    os::fd::OwnedFd,
    path::{Path, PathBuf},
};

use vde_config::{Session, SessionPart};
use vde_supervisor::{Importance, Part};

use crate::{
    door::Door,
    error::{Error, Result},
    ssh_agent::{self, SshAgent},
    x11_door::X11Door,
};

const COMPOSITOR: &str = "vde-compositor";
const TELLS_OF_THE_LOCK: &str = "vde-portal";
const ANSWERS_PHONES: &str = "vde-phones";
const LETS_IN: &str = "vde-greeter";
const SPEAKS_X11: &str = "vde-x11";
const OPEN_WHILE: &str = "VDE_OPEN_WHILE_THERE_IS";
const KEEPS_SECRETS: &str = "vde-secrets";
const SHELL: [(&str, Option<SessionPart>); 9] = [
    ("vde-wallpaper", Some(SessionPart::Wallpaper)),
    ("vde-panel", Some(SessionPart::Panel)),
    ("vde-launcher", Some(SessionPart::Launcher)),
    ("vde-clipboard", Some(SessionPart::Clipboard)),
    ("vde-notifications", Some(SessionPart::Notifications)),
    (ANSWERS_PHONES, Some(SessionPart::Phones)),
    ("vde-consent", None),
    ("vde-lock", None),
    (TELLS_OF_THE_LOCK, None),
];
const WATCHES_THE_DRIVES: (&str, &str) = ("vde-disks", "--watches");

pub fn all(
    door: &Door,
    x11: Option<&X11Door>,
    of_the_keyring: Option<OwnedFd>,
    ssh_agent: Option<&SshAgent>,
    chosen: &Session,
) -> Result<Vec<Part>> {
    let program = own_place()?;
    let beside = |name: &str| program.with_file_name(name);

    let (watcher, watches) = WATCHES_THE_DRIVES;

    let watches_the_drives = chosen.begins(SessionPart::DriveHealth).then(|| Part {
        arguments: vec![watches.into()],
        ..shell_part(watcher, beside(watcher), door, x11, ssh_agent)
    });

    let keeps_secrets = chosen.begins(SessionPart::Keyring).then(|| Part {
        stdin: of_the_keyring,
        ..shell_part(KEEPS_SECRETS, beside(KEEPS_SECRETS), door, x11, ssh_agent)
    });

    let speaks_x11 = match x11 {
        Some(door_of_x11) => Some(Part {
            stdin: Some(door_of_x11.handed_over()?),
            ..shell_part(SPEAKS_X11, beside(SPEAKS_X11), door, x11, ssh_agent)
        }),
        None => None,
    };

    let agent = ssh_agent.map(SshAgent::part);

    Ok(std::iter::once(compositor(&program, door)?)
        .chain(keeps_secrets)
        .chain(agent)
        .chain(shell_of(chosen).map(|name| shell_part(name, beside(name), door, x11, ssh_agent)))
        .chain(watches_the_drives)
        .chain(speaks_x11)
        .collect())
}

pub fn of_the_login_screen(door: &Door) -> Result<Vec<Part>> {
    let program = own_place()?;
    let screen = Part {
        importance: Importance::Vital,
        ..shell_part(LETS_IN, program.with_file_name(LETS_IN), door, None, None)
    };

    Ok(vec![compositor(&program, door)?, screen])
}

fn shell_of(chosen: &Session) -> impl Iterator<Item = &'static str> {
    SHELL
        .into_iter()
        .filter(|(_, part)| part.is_none_or(|part| chosen.begins(part)))
        .map(|(name, _)| name)
}

fn own_place() -> Result<PathBuf> {
    env::current_exe().map_err(|source| Error::Unplaced { source })
}

fn compositor(program: &Path, door: &Door) -> Result<Part> {
    Ok(Part {
        name: COMPOSITOR,
        program: program.with_file_name(COMPOSITOR),
        arguments: vec!["serve".into()],
        environment: [
            (OPEN_WHILE, door.is_open_while_there_is().into()),
            ("VDE_WINDOWS_KEPT_AT", door.keeps_the_windows_at().into()),
        ]
        .into_iter()
        .chain(pointers_beside(program))
        .collect(),
        importance: Importance::Vital,
        stdin: Some(door.handed_over()?),
        own_socket: None,
    })
}

fn shell_part(
    name: &'static str,
    program: PathBuf,
    door: &Door,
    x11: Option<&X11Door>,
    ssh_agent: Option<&SshAgent>,
) -> Part {
    const LOOK_UP_SETTINGS_IN: &str = "/etc/xdg";
    const LOOK_UP_DATA_IN: &str = "/usr/local/share:/usr/share";

    let looks = door.keeps_the_looks_at();
    let environment: [(&'static str, OsString); 12] = [
        ("WAYLAND_DISPLAY", door.name().into()),
        ("VDE_BEGAN_AT", door.keeps_what_began_at().into()),
        ("XDG_CURRENT_DESKTOP", "VDE".into()),
        ("QT_WAYLAND_RECONNECT", "1".into()),
        ("XDG_SESSION_TYPE", "wayland".into()),
        (
            "XDG_CONFIG_DIRS",
            before(
                "XDG_CONFIG_DIRS",
                &looks.join("config"),
                LOOK_UP_SETTINGS_IN,
            ),
        ),
        (
            "XDG_DATA_DIRS",
            before("XDG_DATA_DIRS", &looks.join("data"), LOOK_UP_DATA_IN),
        ),
        ("VDE_LOOKS_AT", looks.into()),
        (
            "QT_QPA_PLATFORMTHEME",
            unless_said("QT_QPA_PLATFORMTHEME", "kde"),
        ),
        ("PLASMA_INTEGRATION_USE_PORTAL", "1".into()),
        ("GTK_USE_PORTAL", "1".into()),
        ("_JAVA_AWT_WM_NONREPARENTING", "1".into()),
    ];

    let pointers = pointers_beside(&program);
    let asking = asking_beside(&program, |name| env::var_os(name));
    let of_x11 = x11.map(|x11| ("DISPLAY", x11.name().into()));
    let of_ssh = ssh_agent.map(|agent| (ssh_agent::VARIABLE, agent.socket().into()));
    let is_told_of_the_lock = name == TELLS_OF_THE_LOCK || name == ANSWERS_PHONES;
    let open_while =
        is_told_of_the_lock.then(|| (OPEN_WHILE, door.is_open_while_there_is().into()));

    Part {
        name,
        program,
        arguments: Vec::new(),
        environment: environment
            .into_iter()
            .chain(of_x11)
            .chain(of_ssh)
            .chain(pointers)
            .chain(asking)
            .chain(open_while)
            .collect(),
        importance: Importance::Replaceable,
        stdin: None,
        own_socket: None,
    }
}

fn pointers_beside(program: &Path) -> Option<(&'static str, OsString)> {
    const LOOK_UP: &str = "XCURSOR_PATH";

    let home = env::home_dir().unwrap_or_default().display().to_string();
    let usual =
        format!("{home}/.local/share/icons:{home}/.icons:/usr/share/icons:/usr/share/pixmaps");
    let icons = program.with_file_name("share").join("icons");

    icons
        .is_dir()
        .then(|| (LOOK_UP, before(LOOK_UP, &icons, &usual)))
}

pub fn told_for_secrets() -> Result<Vec<&'static str>> {
    let asking = asking_beside(&own_place()?, |name| env::var_os(name));

    Ok(asking.into_iter().map(|(name, _)| name).collect())
}

fn asking_beside(
    program: &Path,
    said: impl Fn(&str) -> Option<OsString>,
) -> Vec<(&'static str, OsString)> {
    const ASKS: &str = "vde-askpass";

    let askpass = program.with_file_name(ASKS);

    if !askpass.is_file() {
        return Vec::new();
    }

    let is_said = |name: &str| said(name).is_some_and(|value| !value.is_empty());
    let mut told = Vec::new();

    if !is_said("SUDO_ASKPASS") {
        told.push(("SUDO_ASKPASS", askpass.clone().into()));
    }

    if is_said("SSH_ASKPASS") {
        return told;
    }

    told.push(("SSH_ASKPASS", askpass.clone().into()));

    if !is_said("SSH_ASKPASS_REQUIRE") {
        told.push(("SSH_ASKPASS_REQUIRE", "prefer".into()));
    }

    let plain_path = askpass.to_str().filter(|path| !path.contains('\''));

    if !is_said("GIT_CONFIG_COUNT")
        && let Some(path) = plain_path
    {
        told.extend([
            ("GIT_CONFIG_COUNT", "1".into()),
            ("GIT_CONFIG_KEY_0", "credential.helper".into()),
            ("GIT_CONFIG_VALUE_0", format!("!'{path}' credential").into()),
        ]);
    }

    told
}

fn unless_said(name: &str, usual: &str) -> OsString {
    env::var_os(name)
        .filter(|said| !said.is_empty())
        .unwrap_or_else(|| usual.into())
}

fn before(name: &str, first: &Path, usual: &str) -> OsString {
    let mut folders = OsString::from(first);

    folders.push(":");
    folders.push(unless_said(name, usual));
    folders
}

#[cfg(test)]
mod tests {
    use std::{
        env,
        ffi::OsString,
        fs::{self, Permissions},
        os::unix::fs::PermissionsExt,
        process,
    };

    use vde_config::{Session, SessionPart};
    use vde_supervisor::Importance;

    use super::{COMPOSITOR, SHELL, all, asking_beside, of_the_login_screen, shell_of};
    use crate::{
        door::Door,
        ssh_agent::{self, SshAgent},
    };

    #[test]
    fn the_login_screen_begins_no_ssh_agent_and_names_none() {
        let folder = env::temp_dir().join(format!("vde-login-ssh-{}", process::id()));

        let _ = fs::remove_dir_all(&folder);

        fs::create_dir_all(&folder).unwrap();

        let door = Door::opened(&folder).unwrap();
        let parts = of_the_login_screen(&door).unwrap();

        assert!(parts.iter().all(|part| part.name != "ssh-agent"));
        assert!(parts.iter().all(|part| {
            part.environment
                .iter()
                .all(|(name, _)| *name != ssh_agent::VARIABLE)
        }));

        drop(door);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_ssh_agent_and_its_socket_reach_every_part_of_the_shell_only_when_begun() {
        let folder = env::temp_dir().join(format!("vde-parts-ssh-{}", process::id()));
        let run = folder.join("run");
        let bin = folder.join("bin");
        let fake = bin.join("ssh-agent");

        let _ = fs::remove_dir_all(&folder);

        fs::create_dir_all(&run).unwrap();
        fs::create_dir_all(&bin).unwrap();
        fs::write(&fake, "#!/bin/sh\n").unwrap();
        fs::set_permissions(&fake, Permissions::from_mode(0o700)).unwrap();

        let door = Door::opened(&run).unwrap();
        let agent = SshAgent::prepared_with(&run, door.name(), |name| {
            (name == "PATH").then(|| bin.clone().into())
        })
        .unwrap();

        let with_agent = all(&door, None, None, Some(&agent), &Session::default()).unwrap();
        let without_agent = all(&door, None, None, None, &Session::default()).unwrap();

        let agent_part = with_agent
            .iter()
            .find(|part| part.name == "ssh-agent")
            .expect("an ssh-agent part");

        assert_eq!(agent_part.importance, Importance::Replaceable);
        assert!(
            with_agent
                .iter()
                .filter(|part| part.name != COMPOSITOR && part.name != "ssh-agent")
                .all(|part| {
                    part.environment.iter().any(|(name, value)| {
                        *name == ssh_agent::VARIABLE && value == agent.socket()
                    })
                })
        );
        assert!(without_agent.iter().all(|part| part.name != "ssh-agent"));
        assert!(without_agent.iter().all(|part| {
            part.environment
                .iter()
                .all(|(name, _)| *name != ssh_agent::VARIABLE)
        }));

        drop(agent);
        drop(door);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_lock_the_questions_about_rights_and_the_portal_begin_whatever_is_turned_off() {
        let nothing_optional = Session {
            without: SessionPart::ALL.into(),
            ..Session::default()
        };
        let without_the_clipboard = Session {
            without: vec![SessionPart::Clipboard],
            ..Session::default()
        };

        assert_eq!(shell_of(&Session::default()).count(), SHELL.len());
        assert_eq!(
            shell_of(&nothing_optional).collect::<Vec<_>>(),
            ["vde-launcher", "vde-consent", "vde-lock", "vde-portal"]
        );
        assert!(shell_of(&without_the_clipboard).all(|name| name != "vde-clipboard"));
        assert_eq!(shell_of(&without_the_clipboard).count(), SHELL.len() - 1);
    }

    #[test]
    fn secrets_are_asked_for_by_us_only_where_the_person_has_not_said_otherwise() {
        let folder = env::temp_dir().join(format!("vde-parts-{}", process::id()));
        let program = folder.join("vde-panel");
        let askpass = folder.join("vde-askpass");

        fs::create_dir_all(&folder).unwrap();

        assert_eq!(asking_beside(&program, |_| None), []);

        fs::write(&askpass, "").unwrap();

        let told = |theirs: &[&str]| {
            asking_beside(&program, |name| {
                theirs.contains(&name).then(|| OsString::from("theirs"))
            })
        };
        let names = |theirs: &[&str]| -> Vec<&str> {
            told(theirs).into_iter().map(|(name, _)| name).collect()
        };
        let of_git = ["GIT_CONFIG_COUNT", "GIT_CONFIG_KEY_0", "GIT_CONFIG_VALUE_0"];
        let all: Vec<&str> = ["SUDO_ASKPASS", "SSH_ASKPASS", "SSH_ASKPASS_REQUIRE"]
            .into_iter()
            .chain(of_git)
            .collect();

        assert_eq!(names(&[]), all);
        assert_eq!(
            told(&[]).last().map(|(_, value)| value.clone()),
            Some(format!("!'{}' credential", askpass.display()).into())
        );
        assert_eq!(names(&["SSH_ASKPASS"]), ["SUDO_ASKPASS"]);
        assert_eq!(names(&["SUDO_ASKPASS"]), all[1..]);
        assert!(!names(&["SSH_ASKPASS_REQUIRE"]).contains(&"SSH_ASKPASS_REQUIRE"));
        assert_eq!(names(&["GIT_CONFIG_COUNT"]), all[..3]);
        assert_eq!(
            asking_beside(&program, |_| Some(OsString::new())).len(),
            all.len()
        );

        fs::remove_dir_all(folder).unwrap();
    }
}
