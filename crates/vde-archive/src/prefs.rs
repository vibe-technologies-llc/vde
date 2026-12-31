use std::{fs, path::PathBuf, thread};

use serde::{Deserialize, Serialize};
use vde_toolkit::config::state_file;

const STATE_NAME: &str = "vde/archive.toml";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Prefs {
    pub move_to_bin: bool,
    pub open_inside: bool,
}

impl Prefs {
    pub fn load() -> Self {
        let Some(path) = state_path() else {
            return Self::default();
        };

        fs::read_to_string(path)
            .ok()
            .and_then(|text| toml::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn save_in_background(self) {
        let Some(path) = state_path() else {
            return;
        };

        thread::spawn(move || {
            let _ = write_to(&path, self);
        });
    }
}

fn state_path() -> Option<PathBuf> {
    state_file(STATE_NAME)
}

fn write_to(path: &PathBuf, prefs: Prefs) -> Result<(), std::io::Error> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }

    let text = format!(
        "move-to-bin = {}\nopen-inside = {}\n",
        prefs.move_to_bin, prefs.open_inside
    );

    fs::write(path, text)
}
