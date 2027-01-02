use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
    thread,
};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use vde_programs::{own_folder, written_whole};
use vde_toolkit::config::state_file;

use crate::{fetches::Limits, kinds::Sort};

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
    pub folders: BTreeMap<Sort, PathBuf>,
    pub stays_awake: bool,
    pub other_programs: OtherPrograms,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct OtherPrograms {
    pub may_add: bool,
    pub port: u16,
}

impl Default for OtherPrograms {
    fn default() -> Self {
        Self {
            may_add: false,
            port: 6800,
        }
    }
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
            folders: BTreeMap::new(),
            stays_awake: true,
            other_programs: OtherPrograms::default(),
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

    pub fn folder_for(&self, name: &str) -> Option<&Path> {
        self.folders.get(&Sort::of(name)?).map(PathBuf::as_path)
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
    use std::path::{Path, PathBuf};

    use super::{OtherPrograms, Prefs};
    use crate::{fetches::Hour, kinds::Sort};

    #[test]
    fn what_was_chosen_is_read_back_as_it_was_written() {
        let mut prefs = Prefs {
            notifies: false,
            share: Some(0.6),
            ..Prefs::default()
        };

        prefs
            .folders
            .insert(Sort::Music, PathBuf::from("/home/ines/Music"));
        prefs.stays_awake = false;
        prefs.other_programs = OtherPrograms {
            may_add: true,
            port: 7000,
        };
        prefs.limits.down = 50;
        prefs.limits.week.paints(((0, 8), (4, 17)), Hour::Limited);

        assert_eq!(
            toml::from_str::<Prefs>(&toml::to_string(&prefs).unwrap()).unwrap(),
            prefs
        );
    }

    #[test]
    fn settings_written_before_there_were_folders_by_kind_still_load() {
        let written = "folder = \"/home/ines/Downloads\"\nnotifies = false\nbegins-at-once = true\nshows-details = true\n\n[limits]\ndown = 5\nup = 0\nat-once = 3\nby-server = 8\nhas-schedule = false\n";

        let prefs: Prefs = toml::from_str(written).unwrap();

        assert_eq!(
            prefs.folder.as_deref(),
            Some(Path::new("/home/ines/Downloads"))
        );
        assert_eq!(prefs.limits.down, 5);
        assert!(!prefs.notifies && prefs.stays_awake && prefs.folders.is_empty());
        assert_eq!(prefs.folder_for("a.mp3"), None);
        assert_eq!(
            prefs.other_programs,
            OtherPrograms {
                may_add: false,
                port: 6800,
            }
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
