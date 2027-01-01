use std::{
    fs, io,
    path::{Path, PathBuf},
    thread,
};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use vde_programs::{own_folder, written_whole};
use vde_toolkit::config::state_file;

use crate::fetches::Limits;

const STATE_NAME: &str = "vde/downloads.toml";

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Prefs {
    pub folder: Option<PathBuf>,
    pub notifies: bool,
    pub begins_at_once: bool,
    pub shows_details: bool,
    pub share: Option<f32>,
    pub limits: Limits,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            folder: None,
            notifies: true,
            begins_at_once: true,
            shows_details: true,
            share: None,
            limits: Limits::default(),
        }
    }
}

impl Prefs {
    pub fn load() -> Self {
        state_file(STATE_NAME)
            .and_then(|path| fs::read_to_string(path).ok())
            .and_then(|text| toml::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn folder(&self) -> PathBuf {
        self.folder
            .clone()
            .or_else(|| own_folder("XDG_DOWNLOAD_DIR", "Downloads"))
            .unwrap_or_else(|| PathBuf::from("/"))
    }

    pub fn save_in_background(&self) {
        static LATEST: Mutex<Option<Prefs>> = Mutex::new(None);
        static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

        if cfg!(test) {
            return;
        }

        let Some(path) = state_file(STATE_NAME) else {
            return;
        };

        *LATEST.lock() = Some(self.clone());

        thread::spawn(move || {
            let _alone = ONE_AT_A_TIME.lock();
            let Some(prefs) = LATEST.lock().take() else {
                return;
            };

            if let Err(error) = written(&path, &prefs) {
                eprintln!("vde-fetch: its settings were not saved: {error}");
            }
        });
    }
}

fn written(path: &Path, prefs: &Prefs) -> io::Result<()> {
    let text = toml::to_string(prefs)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;

    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }

    written_whole(path, &text)
}

#[cfg(test)]
mod tests {
    use super::Prefs;
    use crate::fetches::Hour;

    #[test]
    fn what_was_chosen_is_read_back_as_it_was_written() {
        let mut prefs = Prefs {
            notifies: false,
            share: Some(0.6),
            ..Prefs::default()
        };

        prefs.limits.down = 50;
        prefs.limits.week.paints(((0, 8), (4, 17)), Hour::Limited);

        assert_eq!(
            toml::from_str::<Prefs>(&toml::to_string(&prefs).unwrap()).unwrap(),
            prefs
        );
    }

    #[test]
    fn what_is_not_written_is_as_usual() {
        assert_eq!(toml::from_str::<Prefs>("").unwrap(), Prefs::default());
        assert!(
            toml::from_str::<Prefs>("notifies = false")
                .unwrap()
                .begins_at_once
        );
    }
}
