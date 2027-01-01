use std::{fs, path::PathBuf, sync::mpsc::sync_channel, thread, time::Duration};

use serde::{Deserialize, Serialize};
use vde_programs::own_folder;
use vde_toolkit::{Post, config::state_file};

use crate::app::Message;

const STATE_NAME: &str = "vde/archive.toml";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Prefs {
    pub move_to_bin: bool,
    pub open_inside: bool,
}

#[derive(Clone, Debug)]
pub struct AtTheStart {
    pub prefs: Prefs,
    pub folder: PathBuf,
}

impl AtTheStart {
    pub fn read_apart(post: Post<Message>) -> Option<Self> {
        const MOST_WAITED: Duration = Duration::from_millis(50);

        let (tells, told) = sync_channel(0);

        thread::spawn(move || {
            let read = Self {
                prefs: Prefs::load(),
                folder: default_folder(),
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
