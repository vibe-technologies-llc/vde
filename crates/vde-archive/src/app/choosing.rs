use std::{
    path::{Path, PathBuf},
    thread,
};

use vde_toolkit::Desk;
use vde_work::{Asked, Choosing, Rule, Sort as FileSort, Wanted};

use super::{ArchiveApp, Message, folder_of};
use crate::words;

const ARCHIVE_MIMES: [&str; 17] = [
    "application/zip",
    "application/x-7z-compressed",
    "application/x-tar",
    "application/x-compressed-tar",
    "application/x-xz-compressed-tar",
    "application/x-zstd-compressed-tar",
    "application/x-bzip-compressed-tar",
    "application/x-bzip2-compressed-tar",
    "application/x-bzip1-compressed-tar",
    "application/gzip",
    "application/x-xz",
    "application/zstd",
    "application/x-zstd",
    "application/x-bzip",
    "application/x-bzip2",
    "application/vnd.rar",
    "application/x-rar",
];

impl ArchiveApp {
    pub(super) fn choose_a_folder(
        &self,
        from: &Path,
        said: impl FnOnce(PathBuf) -> Message + Send + 'static,
        desk: &Desk<Message>,
    ) {
        let choosing = Choosing {
            title: words::choose_folder_title().to_owned(),
            accept: None,
            wanted: Wanted::Folders { several: false },
            folder: Some(from.to_path_buf()),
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

    fn folder_to_choose_in(&self) -> PathBuf {
        self.shown()
            .path
            .as_deref()
            .map_or_else(|| self.downloads.clone(), folder_of)
    }

    pub(super) fn open_archive_file_chooser(&self, desk: &Desk<Message>) {
        let choosing = Choosing {
            title: words::choose_archive_title().to_owned(),
            accept: None,
            wanted: Wanted::Files { several: true },
            folder: Some(self.folder_to_choose_in()),
            sorts: vec![FileSort {
                name: words::filter_archives().to_owned(),
                rules: ARCHIVE_MIMES
                    .into_iter()
                    .map(|mime| Rule::OfAKind(mime.to_owned()))
                    .collect(),
            }],
            parent: desk.post().name_of_the_window(),
            ..Choosing::default()
        };
        let post = desk.post();

        thread::spawn(move || {
            if let Ok(Some(chosen)) = choosing.put(&Asked::default()) {
                for path in chosen.paths {
                    post.send(Message::Open(path));
                }
            }
        });
    }

    pub(super) fn open_files_chooser(
        &self,
        title: String,
        for_new_archive: bool,
        desk: &Desk<Message>,
    ) {
        let choosing = Choosing {
            title,
            accept: None,
            wanted: Wanted::Files { several: true },
            folder: Some(self.folder_to_choose_in()),
            parent: desk.post().name_of_the_window(),
            ..Choosing::default()
        };
        let post = desk.post();
        let (tab, folder) = (self.tabs.focused().id, self.shown().folder.clone());

        thread::spawn(move || {
            if let Ok(Some(chosen)) = choosing.put(&Asked::default())
                && !chosen.paths.is_empty()
            {
                if for_new_archive {
                    let is_one_file = matches!(chosen.paths.as_slice(), [only] if only.is_file());

                    post.send(Message::AddsToTheNew(tab, chosen.paths, is_one_file));
                } else {
                    post.send(Message::Add(tab, chosen.paths, folder));
                }
            }
        });
    }
}
