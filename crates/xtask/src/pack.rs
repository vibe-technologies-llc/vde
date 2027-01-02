use std::{
    fs, io,
    os::unix::fs::{PermissionsExt, symlink},
    path::{Path, PathBuf},
};

use xtask::{Error, Result};

use crate::{icon_theme::lay_the_icons, run::lay_the_pointers};

pub const PROGRAMS: [&str; 40] = [
    "vde-afar",
    "vde-archive",
    "vde-askpass",
    "vde-begin",
    "vde-calculator",
    "vde-weather",
    "vde-camera",
    "vde-cast",
    "vde-clipboard",
    "vde-compositor",
    "vde-consent",
    "vde-disks",
    "vde-dm",
    "vde-editor",
    "vde-fetch",
    "vde-files",
    "vde-film",
    "vde-fonts",
    "vde-greeter",
    "vde-hands",
    "vde-helper",
    "vde-keyring",
    "vde-launcher",
    "vde-lock",
    "vde-notifications",
    "vde-panel",
    "vde-pdf",
    "vde-phones",
    "vde-portal",
    "vde-seats",
    "vde-secrets",
    "vde-session",
    "vde-settings",
    "vde-shot",
    "vde-space",
    "vde-tasks",
    "vde-terminal",
    "vde-view",
    "vde-wallpaper",
    "vde-x11",
];
const PLACES: [(&str, &str); 32] = [
    ("LICENSE", "usr/share/licenses/vde"),
    (
        "crates/vde-widgets/assets/phosphor/LICENSE",
        "usr/share/licenses/vde/phosphor",
    ),
    (
        "crates/vde-emoji/assets/unicode/LICENSE",
        "usr/share/licenses/vde/unicode",
    ),
    (
        "crates/vde-seeing/models/LICENSE",
        "usr/share/licenses/vde/vmaf",
    ),
    ("packaging/vde.desktop", "usr/share/wayland-sessions"),
    ("packaging/vde-archive.desktop", "usr/share/applications"),
    ("packaging/vde-calculator.desktop", "usr/share/applications"),
    ("packaging/vde-weather.desktop", "usr/share/applications"),
    ("packaging/vde-camera.desktop", "usr/share/applications"),
    ("packaging/vde-disks.desktop", "usr/share/applications"),
    ("packaging/vde-editor.desktop", "usr/share/applications"),
    ("packaging/vde-fetch.desktop", "usr/share/applications"),
    ("packaging/vde-files.desktop", "usr/share/applications"),
    ("packaging/vde-fonts.desktop", "usr/share/applications"),
    ("packaging/vde-keyring.desktop", "usr/share/applications"),
    ("packaging/vde-pdf.desktop", "usr/share/applications"),
    ("packaging/vde-settings.desktop", "usr/share/applications"),
    ("packaging/vde-shot.desktop", "usr/share/applications"),
    ("packaging/vde-space.desktop", "usr/share/applications"),
    ("packaging/vde-tasks.desktop", "usr/share/applications"),
    ("packaging/vde-terminal.desktop", "usr/share/applications"),
    ("packaging/vde-view.desktop", "usr/share/applications"),
    ("packaging/vde-mimeapps.list", "usr/share/applications"),
    (
        "packaging/vde.portal",
        "usr/share/xdg-desktop-portal/portals",
    ),
    (
        "packaging/vde-secrets.portal",
        "usr/share/xdg-desktop-portal/portals",
    ),
    ("packaging/vde-portals.conf", "usr/share/xdg-desktop-portal"),
    ("packaging/vde.policy", "usr/share/polkit-1/actions"),
    ("packaging/vde-session.target", "usr/lib/systemd/user"),
    ("packaging/vde-dm.service", "usr/lib/systemd/system"),
    ("packaging/vde-dm-failed.service", "usr/lib/systemd/system"),
    ("packaging/vde-seats.service", "usr/lib/systemd/system"),
    ("packaging/vde-seats.conf", "usr/share/dbus-1/system.d"),
];
const RENAMED: [(&str, &str, &str); 6] = [
    ("packaging/vde-login.pam", "etc/pam.d", "vde-login"),
    ("packaging/vde-greeter.pam", "etc/pam.d", "vde-greeter"),
    ("packaging/vde.sysusers", "usr/lib/sysusers.d", "vde.conf"),
    ("packaging/vde.tmpfiles", "usr/lib/tmpfiles.d", "vde.conf"),
    (
        "packaging/vde-monitors.rules",
        "usr/lib/udev/rules.d",
        "60-vde-monitors.rules",
    ),
    (
        "packaging/vde.modules",
        "usr/lib/modules-load.d",
        "vde.conf",
    ),
];

const HAVE_ICONS: [&str; 17] = [
    "vde-archive",
    "vde-calculator",
    "vde-weather",
    "vde-camera",
    "vde-disks",
    "vde-editor",
    "vde-fetch",
    "vde-files",
    "vde-fonts",
    "vde-keyring",
    "vde-pdf",
    "vde-settings",
    "vde-shot",
    "vde-space",
    "vde-tasks",
    "vde-terminal",
    "vde-view",
];
const SIZES_OF_ICONS: [(&str, &str); 4] = [
    ("", "scalable"),
    ("-16", "16x16"),
    ("-24", "24x24"),
    ("-32", "32x32"),
];

pub fn packed(into: Option<&str>) -> Result<()> {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let into = into.map_or_else(|| workspace.join("target/pack"), PathBuf::from);

    all_put(&workspace, &into)?;
    println!("== all of it is in {}", into.display());
    Ok(())
}

fn all_put(workspace: &Path, into: &Path) -> Result<()> {
    const BESIDE_EACH_OTHER: &str = "usr/lib/vde";
    const SESSION: &str = "usr/bin/vde-session";
    const RUNS: u32 = 0o755;
    const IS_READ: u32 = 0o644;

    let built = workspace.join("target/release");

    for program in PROGRAMS {
        put(&built.join(program), &into.join(BESIDE_EACH_OTHER), RUNS)?;
    }

    for (file, place) in PLACES {
        put(&workspace.join(file), &into.join(place), IS_READ)?;
    }

    for (file, place, name) in RENAMED {
        put_as(&workspace.join(file), &into.join(place), name, IS_READ)?;
    }

    for (icon, name, place) in icons() {
        let file = workspace.join(icon);

        put_as(&file, &into.join(place), &name, IS_READ)?;
    }

    lay_the_pointers(&built, &into.join("usr/share/icons"))?;
    lay_the_icons(&into.join("usr/share/icons"))?;

    let session = into.join(SESSION);
    let failed = |source| Error::Write {
        path: session.clone(),
        source,
    };

    fs::create_dir_all(into.join("usr/bin")).map_err(failed)?;

    match fs::remove_file(&session) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(failed(error)),
        _ => {}
    }

    symlink("../lib/vde/vde-session", &session).map_err(failed)
}

fn icons() -> impl Iterator<Item = (String, String, String)> {
    HAVE_ICONS.into_iter().flat_map(|name| {
        SIZES_OF_ICONS.into_iter().map(move |(size, folder)| {
            (
                format!("crates/vde-programs/assets/own/{name}{size}.svg"),
                format!("{name}.svg"),
                format!("usr/share/icons/hicolor/{folder}/apps"),
            )
        })
    })
}

fn put(file: &Path, folder: &Path, mode: u32) -> Result<()> {
    let name = file.file_name().unwrap_or_default().to_string_lossy();

    put_as(file, folder, &name, mode)
}

fn put_as(file: &Path, folder: &Path, name: &str, mode: u32) -> Result<()> {
    let path = folder.join(name);
    let failed = |source| Error::Write {
        path: path.clone(),
        source,
    };
    let bytes = fs::read(file).map_err(|source| Error::Read {
        path: file.to_path_buf(),
        source,
    })?;

    fs::create_dir_all(folder).map_err(failed)?;
    fs::write(&path, bytes).map_err(failed)?;
    fs::set_permissions(&path, fs::Permissions::from_mode(mode)).map_err(failed)
}

#[cfg(test)]
mod tests {
    use std::{collections::BTreeSet, fs, path::Path};

    use super::{PLACES, PROGRAMS, RENAMED, icons};

    #[test]
    fn every_program_that_does_something_is_packed() {
        const STAYS_HERE: [&str; 2] = ["xtask", "vde-pointers"];

        let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let programs: BTreeSet<String> = fs::read_dir(crates)
            .unwrap()
            .flatten()
            .filter(|folder| folder.path().join("src/main.rs").is_file())
            .map(|folder| folder.file_name().to_string_lossy().into_owned())
            .filter(|name| !STAYS_HERE.contains(&name.as_str()))
            .collect();

        assert_eq!(programs, PROGRAMS.map(str::to_owned).into());
    }

    #[test]
    fn everything_that_is_packed_is_there() {
        let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");

        let renamed = RENAMED.map(|(file, ..)| file);

        for file in PLACES.map(|(file, _)| file).into_iter().chain(renamed) {
            assert!(workspace.join(file).is_file(), "{file}");
        }

        for (icon, ..) in icons() {
            assert!(workspace.join(&icon).is_file(), "{icon}");
        }
    }
}
