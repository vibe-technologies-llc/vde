use std::{
    env,
    ffi::OsString,
    os::fd::OwnedFd,
    path::{Path, PathBuf},
};

use vde_supervisor::{Importance, Part};

use crate::{
    door::Door,
    error::{Error, Result},
    x11_door::X11Door,
};

const COMPOSITOR: &str = "vde-compositor";
const TELLS_OF_THE_LOCK: &str = "vde-portal";
const LETS_IN: &str = "vde-greeter";
const SPEAKS_X11: &str = "vde-x11";
const OPEN_WHILE: &str = "VDE_OPEN_WHILE_THERE_IS";
const KEEPS_SECRETS: &str = "vde-secrets";
const SHELL: [&str; 8] = [
    "vde-wallpaper",
    "vde-panel",
    "vde-launcher",
    "vde-clipboard",
    "vde-notifications",
    "vde-consent",
    "vde-lock",
    TELLS_OF_THE_LOCK,
];
const WATCHES_THE_DRIVES: (&str, &str) = ("vde-disks", "--watches");

pub fn all(
    door: &Door,
    x11: Option<&X11Door>,
    of_the_keyring: Option<OwnedFd>,
) -> Result<Vec<Part>> {
    let program = own_place()?;
    let beside = |name: &str| program.with_file_name(name);

    let (watcher, watches) = WATCHES_THE_DRIVES;

    let watches_the_drives = Part {
        arguments: vec![watches.into()],
        ..shell_part(watcher, beside(watcher), door, x11)
    };

    let keeps_secrets = Part {
        stdin: of_the_keyring,
        ..shell_part(KEEPS_SECRETS, beside(KEEPS_SECRETS), door, x11)
    };

    let speaks_x11 = match x11 {
        Some(door_of_x11) => Some(Part {
            stdin: Some(door_of_x11.handed_over()?),
            ..shell_part(SPEAKS_X11, beside(SPEAKS_X11), door, x11)
        }),
        None => None,
    };

    Ok([compositor(&program, door)?, keeps_secrets]
        .into_iter()
        .chain(
            SHELL
                .into_iter()
                .map(|name| shell_part(name, beside(name), door, x11)),
        )
        .chain([watches_the_drives])
        .chain(speaks_x11)
        .collect())
}

pub fn of_the_login_screen(door: &Door) -> Result<Vec<Part>> {
    let program = own_place()?;
    let screen = Part {
        importance: Importance::Vital,
        ..shell_part(LETS_IN, program.with_file_name(LETS_IN), door, None)
    };

    Ok(vec![compositor(&program, door)?, screen])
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
    })
}

fn shell_part(name: &'static str, program: PathBuf, door: &Door, x11: Option<&X11Door>) -> Part {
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
    let is_told_of_the_lock = name == TELLS_OF_THE_LOCK;
    let open_while =
        is_told_of_the_lock.then(|| (OPEN_WHILE, door.is_open_while_there_is().into()));

    Part {
        name,
        program,
        arguments: Vec::new(),
        environment: environment
            .into_iter()
            .chain(of_x11)
            .chain(pointers)
            .chain(asking)
            .chain(open_while)
            .collect(),
        importance: Importance::Replaceable,
        stdin: None,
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
    use std::{env, ffi::OsString, fs, process};

    use super::asking_beside;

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
