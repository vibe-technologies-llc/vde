use std::{path::PathBuf, thread};

use vde_toolkit::Desk;
use vde_work::{Asked, Choosing, Wanted};

use super::{FetchApp, Message};
use crate::words;

impl FetchApp {
    pub fn shown_folder(&self) -> PathBuf {
        let usual = self.prefs.folder();

        let Some(adding) = &self.adding else {
            return usual;
        };

        match (&adding.chosen, adding.looked.first()) {
            (Some(chosen), _) => chosen.clone(),
            (None, Some(looked)) => self.goes_to_folder(adding, looked, &usual).folder,
            (None, None) => usual,
        }
    }

    pub fn shown_folder_of(&self, at: usize) -> PathBuf {
        let usual = self.prefs.folder();
        let looked = self
            .adding
            .as_ref()
            .and_then(|adding| Some((adding, adding.looked.get(at)?)));

        match looked {
            Some((adding, looked)) => self.goes_to_folder(adding, looked, &usual).folder,
            None => usual,
        }
    }

    pub(super) fn chooses_a_folder(
        &self,
        folder: PathBuf,
        said: impl FnOnce(PathBuf) -> Message + Send + 'static,
        desk: &Desk<Message>,
    ) {
        let choosing = Choosing {
            title: words::save_to().to_owned(),
            wanted: Wanted::Folders { several: false },
            folder: Some(folder),
            parent: desk.post().name_of_the_window(),
            ..Choosing::default()
        };
        let post = desk.post();

        thread::spawn(move || {
            if let Ok(Some(chosen)) = choosing.put(&Asked::default())
                && let Some(folder) = chosen.paths.into_iter().next()
            {
                post.send(said(folder));
            }
        });
    }
}
