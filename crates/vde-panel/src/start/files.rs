use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
    time::SystemTime,
};

use parking_lot::Mutex;
use vde_core::Picture;
use vde_programs::{Dress, Mimes, Shelf};
use vde_search::OwnFile;
use vde_toolkit::{
    config::{Settings, StartPage, StartPart},
    theme::Appearance,
};

#[derive(Clone, Debug)]
pub struct Lately {
    pub file: OwnFile,
    pub when: SystemTime,
    pub picture: Option<Picture>,
}

#[derive(Clone, Debug, Default)]
pub struct FilePictures {
    looker: Arc<Mutex<Known>>,
    found: Arc<Mutex<HashMap<PathBuf, Option<Picture>>>>,
}

#[derive(Debug, Default)]
struct Known {
    dress: Option<Dress>,
    mimes: Option<Mimes>,
    shelf: Shelf,
    of_kinds: HashMap<String, Option<Picture>>,
}

impl FilePictures {
    pub fn look_for(&self, files: &[OwnFile], settings: &Settings) {
        let dress = dress_of_files(settings);
        let mut known = self.looker.lock();

        if known.dress.as_ref() != Some(&dress) {
            *known = Known {
                dress: Some(dress),
                mimes: known.mimes.take(),
                ..Known::default()
            };
        }

        let found = files
            .iter()
            .map(|file| (file.path.clone(), known.picture_of(&file.path, &file.name)))
            .collect();

        *self.found.lock() = found;
    }

    pub fn known_of(&self, path: &Path) -> Option<Picture> {
        self.found.lock().get(path).cloned().flatten()
    }
}

impl Known {
    fn picture_of(&mut self, path: &Path, name: &str) -> Option<Picture> {
        const SIDES: [u32; 4] = [20, 24, 32, 48];
        const A_FOLDER: &str = "inode/directory";

        let dress = self.dress.clone()?;
        let mimes = self.mimes.get_or_insert_with(Mimes::load);
        let kind = if path.is_dir() {
            A_FOLDER
        } else {
            mimes.of_a_name(name).unwrap_or("text/plain")
        }
        .to_owned();

        if let Some(known) = self.of_kinds.get(&kind) {
            return known.clone();
        }

        let icons = if kind == A_FOLDER {
            vec!["folder".to_owned()]
        } else {
            mimes.icons_of(&kind)
        };
        let picture = icons
            .iter()
            .find_map(|icon| self.shelf.icons(&dress).drawn_for(None, icon, &SIDES));

        self.of_kinds.insert(kind, picture.clone());
        picture
    }
}

impl Lately {
    pub fn all(settings: &Settings, pictures: &FilePictures) -> Vec<Self> {
        const MOST: usize = 40;

        let start = &settings.start;
        let is_shown = start.shown_pages().contains(&StartPage::Recent)
            || start.shown_parts().contains(&StartPart::Recent);

        if !is_shown {
            return Vec::new();
        }

        let used = vde_search::used_lately_and_when(MOST);
        let files: Vec<OwnFile> = used.iter().map(|(_, file)| file.clone()).collect();
        let from = Self::apart_from(pictures);

        from.look_for(&files, settings);
        used.into_iter()
            .map(|(when, file)| Self {
                picture: from.known_of(&file.path),
                file,
                when,
            })
            .collect()
    }

    fn apart_from(pictures: &FilePictures) -> FilePictures {
        FilePictures {
            looker: Arc::clone(&pictures.looker),
            found: Arc::default(),
        }
    }
}

fn dress_of_files(settings: &Settings) -> Dress {
    Dress {
        theme: settings.icons.theme.clone(),
        folders: settings.folders(),
        is_on_dark: settings.appearance == Appearance::Dark,
        accent: Some(settings.accent_on_dark()),
    }
}
