use std::{
    env, fs,
    path::{Path, PathBuf},
};

use toml::{Table, Value};
use vde_core::Chord;
use vde_toolkit::{
    config::{self, Settings, replaced, state_file},
    sheet::POINTS,
    theme::Appearance,
};

use crate::{
    error::{Error, Result},
    schemes::SCHEMES,
};

const PROGRAM: &str = "vde-terminal";

#[derive(Debug, Default, PartialEq)]
struct Before {
    font: Option<String>,
    zoom: Option<u32>,
    dark: Option<String>,
    light: Option<String>,
    shell: Option<String>,
    keys: Vec<(String, Chord)>,
}

impl Before {
    fn read(text: &str) -> Option<Self> {
        let settings = text.parse::<Table>().ok()?;
        let within = |table: &str, name: &str| settings.get(table)?.get(name);
        let scheme = |said: Option<&Value>| {
            let said = said?.as_str()?;

            SCHEMES
                .iter()
                .find(|scheme| scheme.id == said)
                .map(|scheme| scheme.id.to_owned())
        };
        let theme = settings.get("theme");
        let of_the_desktop = |name| theme.and_then(Value::as_table)?.get(name);
        let size = within("font", "size").and_then(|size| {
            size.as_float()
                .or_else(|| size.as_integer().map(|size| size as f64))
        });
        let keys = settings.get("keys").and_then(Value::as_table);

        Some(Self {
            font: within("font", "family")
                .and_then(Value::as_str)
                .map(str::to_owned),
            zoom: size
                .map(|size| (size / POINTS * f64::from(config::Terminal::USUAL)).round() as u32)
                .map(|zoom| zoom.clamp(config::Terminal::SMALLEST, config::Terminal::LARGEST)),
            dark: scheme(of_the_desktop("dark").or(theme)),
            light: scheme(of_the_desktop("light").or(theme)),
            shell: within("terminal", "shell")
                .and_then(Value::as_str)
                .map(str::to_owned),
            keys: keys
                .into_iter()
                .flatten()
                .filter_map(|(does, chords)| Some((does.clone(), first_chord(chords)?)))
                .collect(),
        })
    }

    fn goes_into(self, settings: &mut Settings) {
        let scheme = match settings.appearance {
            Appearance::Dark => self.dark,
            Appearance::Light => self.light,
        };
        let terminal = &mut settings.terminal;

        terminal.zoom = self.zoom.unwrap_or(terminal.zoom);
        terminal.colours = scheme;
        terminal.shell = self.shell.filter(|shell| Path::new(shell).is_file());
        terminal.keys.extend(self.keys);

        if self.font.is_some() {
            settings
                .programs
                .entry(PROGRAM.to_owned())
                .or_default()
                .fixed_font = self.font;
        }
    }
}

pub fn takes_over_what_was_set_in_vibeterm() {
    let absolute = |variable| {
        env::var_os(variable)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };
    let folder =
        absolute("XDG_CONFIG_HOME").or_else(|| absolute("HOME").map(|home| home.join(".config")));
    let (Some(folder), Some(was_read)) = (folder, state_file("vde/terminal-settings-taken-over"))
    else {
        return;
    };
    let places = (
        folder.join("vibeterm/settings.toml"),
        folder.join("vde/settings.toml"),
    );

    if let Err(error) = takes_over(&places.0, &places.1, &was_read) {
        eprintln!("vde-terminal: the settings of vibeterm were not taken over: {error}");
    }
}

fn takes_over(vibeterm: &Path, ours: &Path, was_read: &Path) -> Result<()> {
    if was_read.exists() || !vibeterm.exists() {
        return Ok(());
    }

    let text = fs::read_to_string(vibeterm).map_err(|source| Error::NotRead {
        path: vibeterm.to_path_buf(),
        source,
    })?;
    let settings = Settings::read(ours)?;

    if is_untouched(&settings)
        && let Some(before) = Before::read(&text)
    {
        Settings::change_at(ours, |settings| {
            if is_untouched(settings) {
                before.goes_into(settings);
            }
        })?;
    }

    replaced(was_read, "").map_err(|source| Error::NotWritten {
        path: was_read.to_path_buf(),
        source,
    })
}

fn is_untouched(settings: &Settings) -> bool {
    settings.terminal == config::Terminal::default() && !settings.programs.contains_key(PROGRAM)
}

fn first_chord(chords: &Value) -> Option<Chord> {
    let read = |chord: &Value| chord.as_str()?.parse().ok();

    match chords {
        Value::Array(several) => several.iter().find_map(read),
        one => read(one),
    }
}

#[cfg(test)]
mod tests {
    use std::{env, fs, path::PathBuf, process};

    use vde_toolkit::config::Settings;

    use super::{PROGRAM, takes_over};

    const VIBETERM: &str = r#"
version = 2
theme = { dark = "nord", light = "gruvbox-light" }

[font]
family = "JetBrains Mono"
size = 13.5

[terminal]
shell = "/bin/sh"
bell = "sound"

[keys]
copy = "ctrl+alt+c"
open-tab = ["ctrl+a c", "ctrl+t"]
search = []
"#;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str, ours: &str, vibeterm: &str) -> Self {
            let folder = env::temp_dir().join(format!("vde-before-{name}-{}", process::id()));

            fs::create_dir_all(&folder).unwrap();
            fs::write(folder.join("ours.toml"), ours).unwrap();
            fs::write(folder.join("vibeterm.toml"), vibeterm).unwrap();
            Self(folder)
        }

        fn taken_over(&self) -> Settings {
            takes_over(
                &self.0.join("vibeterm.toml"),
                &self.0.join("ours.toml"),
                &self.0.join("state/was-read"),
            )
            .unwrap();
            Settings::read(&self.0.join("ours.toml")).unwrap()
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn what_was_set_in_vibeterm_is_read_once_and_nothing_is_written_there() {
        let folder = Folder::new("once", "", VIBETERM);
        let settings = folder.taken_over();
        let terminal = &settings.terminal;
        let keys: Vec<(&str, String)> = terminal
            .keys
            .iter()
            .map(|(does, chord)| (does.as_str(), chord.to_string()))
            .collect();

        assert_eq!(
            settings.programs[PROGRAM].fixed_font.as_deref(),
            Some("JetBrains Mono")
        );
        assert_eq!(terminal.zoom, 135);
        assert_eq!(terminal.colours.as_deref(), Some("nord"));
        assert_eq!(terminal.shell.as_deref(), Some("/bin/sh"));
        assert_eq!(
            keys,
            [
                ("copy", "ctrl+alt+c".to_owned()),
                ("open-tab", "ctrl+t".to_owned())
            ]
        );
        assert_eq!(
            fs::read_to_string(folder.0.join("vibeterm.toml")).unwrap(),
            VIBETERM
        );

        fs::write(folder.0.join("ours.toml"), "").unwrap();

        assert_eq!(folder.taken_over(), Settings::default());
    }

    #[test]
    fn what_is_set_already_stays_as_it_is() {
        let folder = Folder::new("set", "[terminal]\nzoom = 120\n", VIBETERM);
        let settings = folder.taken_over();

        assert_eq!(settings.terminal.zoom, 120);
        assert_eq!(settings.terminal.colours, None);
        assert!(!settings.programs.contains_key(PROGRAM));
    }

    #[test]
    fn a_broken_file_changes_nothing() {
        let folder = Folder::new("broken", "", "theme = ");

        assert_eq!(folder.taken_over(), Settings::default());
    }
}
