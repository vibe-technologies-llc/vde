use std::{
    fs,
    path::{Path, PathBuf},
};

use vde_greet::Desktop;

const OWN: &str = "vde";
const SPEAKS_X11: &str = "x11/";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub desktop: Desktop,
    pub begins_with: String,
    pub names: String,
}

#[derive(Clone, Debug, Default)]
pub struct Desktops(Vec<Found>);

impl Found {
    fn read(
        text: &str,
        stem: &str,
        speaks_x11: bool,
        is_there: impl Fn(&str) -> bool,
    ) -> Option<Self> {
        let of = |key: &str| {
            text.lines()
                .map(str::trim)
                .skip_while(|line| *line != "[Desktop Entry]")
                .skip(1)
                .take_while(|line| !line.starts_with('['))
                .find_map(|line| {
                    let (known, value) = line.split_once('=')?;

                    (known.trim_end() == key).then(|| value.trim_start())
                })
                .filter(|value| !value.is_empty())
        };
        let is_said = |key| of(key) == Some("true");

        if is_said("Hidden") || is_said("NoDisplay") || !of("TryExec").is_none_or(is_there) {
            return None;
        }

        let name = of("Name")?.trim_end_matches(" (Wayland)");
        let name = if speaks_x11 && !name.contains("X11") {
            format!("{name} (X11)")
        } else {
            name.to_owned()
        };
        let id = if speaks_x11 {
            format!("{SPEAKS_X11}{stem}")
        } else {
            stem.to_owned()
        };
        let names = of("DesktopNames")
            .unwrap_or(stem)
            .split(';')
            .filter(|name| !name.is_empty())
            .collect::<Vec<_>>()
            .join(":");

        Some(Self {
            desktop: Desktop {
                id,
                name,
                speaks_x11,
            },
            begins_with: without_field_codes(of("Exec")?),
            names,
        })
    }

    pub fn has_our_keyring(&self) -> bool {
        self.desktop.id == OWN
    }

    pub fn stem(&self) -> &str {
        self.desktop
            .id
            .strip_prefix(SPEAKS_X11)
            .unwrap_or(&self.desktop.id)
    }
}

impl Desktops {
    pub fn here() -> Self {
        const SHARED: [&str; 2] = ["/usr/local/share", "/usr/share"];

        let folders = |kind: &str| SHARED.map(|shared| Path::new(shared).join(kind)).to_vec();
        let has_x11 = is_a_program("startx") && is_a_program("Xorg");

        let of_x11 = if has_x11 {
            folders("xsessions")
        } else {
            Vec::new()
        };

        Self::among(&folders("wayland-sessions"), &of_x11)
    }

    pub fn among(of_wayland: &[PathBuf], of_x11: &[PathBuf]) -> Self {
        let found = |folders: &[PathBuf], speaks_x11| {
            let mut found: Vec<Found> = Vec::new();

            for entry in folders
                .iter()
                .filter_map(|folder| fs::read_dir(folder).ok())
                .flat_map(|entries| entries.flatten())
            {
                let path = entry.path();
                let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) else {
                    continue;
                };

                let is_an_entry = path.extension().is_some_and(|kind| kind == "desktop");
                let is_known = found.iter().any(|known| known.stem() == stem);

                if is_an_entry && !is_known {
                    found.extend(
                        fs::read_to_string(&path)
                            .ok()
                            .and_then(|text| Found::read(&text, stem, speaks_x11, is_a_program)),
                    );
                }
            }

            found
        };
        let mut all = found(of_wayland, false);

        all.extend(found(of_x11, true));
        all.sort_by_key(|found| {
            (
                found.desktop.id != OWN,
                found.desktop.name.to_lowercase(),
                found.desktop.id.clone(),
            )
        });

        Self(all)
    }

    pub fn named(&self, id: &str) -> Option<&Found> {
        self.0.iter().find(|found| found.desktop.id == id)
    }

    pub fn all(&self) -> impl Iterator<Item = &Desktop> {
        self.0.iter().map(|found| &found.desktop)
    }
}

fn is_a_program(name: &str) -> bool {
    const PLACES: [&str; 2] = ["/usr/local/bin", "/usr/bin"];

    PLACES
        .iter()
        .any(|place| Path::new(place).join(name).is_file())
}

fn without_field_codes(command: &str) -> String {
    let mut plain = String::with_capacity(command.len());
    let mut letters = command.chars();

    while let Some(letter) = letters.next() {
        match letter {
            '%' => {
                if letters.next() == Some('%') {
                    plain.push('%');
                }
            }

            letter => plain.push(letter),
        }
    }

    plain.trim_end().to_owned()
}

#[cfg(test)]
mod tests {
    use std::{env, fs, process};

    use super::{Desktops, Found};

    const PLASMA: &str = "# KDE\n\
                          [Desktop Entry]\n\
                          Exec=/usr/lib/run-if-needed /usr/bin/startplasma-wayland %U\n\
                          TryExec=startplasma-wayland\n\
                          DesktopNames=KDE;\n\
                          Name=Plasma (Wayland)\n\
                          Name[it]=Plasma it\n\
                          [Desktop Action other]\n\
                          Exec=/usr/bin/other\n";

    #[test]
    fn a_desktop_is_read_with_what_begins_it_and_what_programs_call_it() {
        let found = Found::read(PLASMA, "plasma", false, |_| true).unwrap();

        assert_eq!(found.desktop.id, "plasma");
        assert_eq!(found.desktop.name, "Plasma");
        assert_eq!(found.names, "KDE");
        assert_eq!(
            found.begins_with,
            "/usr/lib/run-if-needed /usr/bin/startplasma-wayland"
        );
    }

    #[test]
    fn the_same_desktop_over_x11_is_told_from_the_other() {
        let found = Found::read(PLASMA, "plasma", true, |_| true).unwrap();

        assert_eq!(found.desktop.id, "x11/plasma");
        assert_eq!(found.desktop.name, "Plasma (X11)");
        assert_eq!(found.stem(), "plasma");
    }

    #[test]
    fn what_is_hidden_or_not_installed_is_not_offered() {
        let hidden = PLASMA.replace("DesktopNames=KDE;\n", "Hidden=true\n");

        assert_eq!(Found::read(PLASMA, "plasma", false, |_| false), None);
        assert_eq!(Found::read(&hidden, "plasma", false, |_| true), None);
        assert_eq!(Found::read("Exec=a\nName=b\n", "a", false, |_| true), None);
    }

    #[test]
    fn vde_comes_first_and_a_file_of_the_administrator_before_one_of_a_package() {
        let folder = env::temp_dir().join(format!("vde-desktops-{}", process::id()));
        let (own, shared) = (folder.join("own"), folder.join("shared"));
        let entry = |name: &str| format!("[Desktop Entry]\nName={name}\nExec=/usr/bin/{name}\n");

        fs::create_dir_all(&own).unwrap();
        fs::create_dir_all(&shared).unwrap();
        fs::write(own.join("sway.desktop"), entry("Our-Sway")).unwrap();
        fs::write(shared.join("sway.desktop"), entry("Sway")).unwrap();
        fs::write(shared.join("vde.desktop"), entry("VDE")).unwrap();
        fs::write(shared.join("gnome.desktop"), entry("GNOME")).unwrap();
        fs::write(shared.join("notes.txt"), entry("Notes")).unwrap();

        let desktops = Desktops::among(&[own, shared], &[]);
        let names: Vec<&str> = desktops
            .all()
            .map(|desktop| desktop.name.as_str())
            .collect();

        assert_eq!(names, ["VDE", "GNOME", "Our-Sway"]);
        assert!(desktops.named("../vde").is_none());

        fs::remove_dir_all(folder).unwrap();
    }
}
