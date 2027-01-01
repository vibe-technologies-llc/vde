use std::{path::PathBuf, thread};

use vde_toolkit::Desk;
use vde_work::{Asked, Choosing, Wanted};

use super::{FetchApp, Message};
use crate::words;

impl FetchApp {
    pub(super) fn chooses_a_folder(
        &self,
        said: impl FnOnce(PathBuf) -> Message + Send + 'static,
        desk: &Desk<Message>,
    ) {
        let folder = self
            .adding
            .as_ref()
            .map_or_else(|| self.prefs.folder(), |adding| adding.folder.clone());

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
