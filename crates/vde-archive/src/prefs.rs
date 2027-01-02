use std::{
    fs,
    path::{Path, PathBuf},
    sync::mpsc::sync_channel,
    thread,
    time::Duration,
};

use serde::{Deserialize, Serialize};
use vde_programs::own_folder;
use vde_toolkit::{
    Post,
    config::{replaced, state_file},
};

use crate::app::Message;

const STATE_NAME: &str = "vde/archive.toml";

const PLACES: [(&str, &str, &str); 4] = [
    ("XDG_DOWNLOAD_DIR", "Downloads", "folder-download"),
    ("XDG_DOCUMENTS_DIR", "Documents", "folder-documents"),
    ("XDG_PICTURES_DIR", "Pictures", "folder-pictures"),
    ("XDG_DESKTOP_DIR", "Desktop", "user-desktop"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Prefs {
    pub move_to_bin: bool,
    pub new_folder: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub path: PathBuf,
    pub icon: &'static str,
}

#[derive(Clone, Debug)]
pub struct AtTheStart {
    pub prefs: Prefs,
    pub folder: PathBuf,
    pub places: Vec<Place>,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            move_to_bin: false,
            new_folder: true,
        }
    }
}

impl AtTheStart {
    pub fn read_apart(post: Post<Message>) -> Option<Self> {
        const MOST_WAITED: Duration = Duration::from_millis(50);

        let (tells, told) = sync_channel(0);

        thread::spawn(move || {
            let read = Self {
                prefs: Prefs::load(),
                folder: default_folder(),
                places: places(),
            };

            if let Err(unheard) = tells.send(read) {
                post.send(Message::ReadAtTheStart(unheard.0));
            }
        });

        told.recv_timeout(MOST_WAITED).ok()
    }
}

impl Prefs {
    fn load() -> Self {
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

fn default_folder() -> PathBuf {
    own_folder("XDG_DOWNLOAD_DIR", "Downloads")
        .filter(|path| path.is_dir())
        .or_else(std::env::home_dir)
        .unwrap_or_else(|| PathBuf::from("/"))
}

fn places() -> Vec<Place> {
    PLACES
        .into_iter()
        .filter_map(|(key, usual, icon)| {
            let path = own_folder(key, usual).filter(|path| path.is_dir())?;

            Some(Place { path, icon })
        })
        .collect()
}

fn state_path() -> Option<PathBuf> {
    state_file(STATE_NAME)
}

fn write_to(path: &Path, prefs: Prefs) -> Result<(), std::io::Error> {
    let text = format!(
        "move-to-bin = {}\nnew-folder = {}\n",
        prefs.move_to_bin, prefs.new_folder
    );

    replaced(path, &text)
}

#[cfg(test)]
mod tests {
    use std::{env, fs, process};

    use super::{Prefs, write_to};

    #[test]
    fn what_was_chosen_before_stays_whole_where_the_new_cannot_be_written() {
        let folder = env::temp_dir().join(format!("vde-archive-prefs-{}", process::id()));
        let path = folder.join("archive.toml");
        let beside = folder.join(format!("archive.toml.{}.new", process::id()));

        let prefs = |move_to_bin| Prefs {
            move_to_bin,
            new_folder: true,
        };

        write_to(&path, prefs(true)).unwrap();

        let before = fs::read_to_string(&path).unwrap();

        fs::create_dir(&beside).unwrap();

        assert!(write_to(&path, prefs(false)).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), before);

        fs::remove_dir_all(&folder).unwrap();
    }
}
