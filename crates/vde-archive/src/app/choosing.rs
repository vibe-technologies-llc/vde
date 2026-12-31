use std::{path::PathBuf, thread};

use vde_toolkit::Desk;
use vde_work::{Asked, Choosing, Rule, Sort as FileSort, Wanted};

use super::{ArchiveApp, Message};
use crate::{
    words,
    worker::{self},
};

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
    pub(super) fn open_folder_chooser(
        &self,
        current: PathBuf,
        for_new: bool,
        desk: &Desk<Message>,
    ) {
        let choosing = Choosing {
            title: words::choose_folder_title().to_owned(),
            accept: None,
            wanted: Wanted::Folders { several: false },
            folder: Some(current),
            parent: desk.post().name_of_the_window(),
            ..Choosing::default()
        };
        let post = desk.post();

        thread::spawn(move || {
            if let Ok(Some(chosen)) = choosing.put(&Asked::default())
                && let Some(folder) = chosen.paths.into_iter().next()
            {
                if for_new {
                    post.send(Message::NewFolderChosen(folder));
                } else {
                    let free = worker::free_space(&folder);

                    post.send(Message::TargetFolderChosen(folder, free));
                }
            }
        });
    }

    pub(super) fn open_archive_file_chooser(&self, desk: &Desk<Message>) {
        let choosing = Choosing {
            title: words::choose_archive_title().to_owned(),
            accept: None,
            wanted: Wanted::Files { several: false },
            folder: Some(self.target_folder.clone()),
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
            if let Ok(Some(chosen)) = choosing.put(&Asked::default())
                && let Some(path) = chosen.paths.into_iter().next()
            {
                post.send(Message::ArchiveChosen(path));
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
            folder: Some(self.target_folder.clone()),
            parent: desk.post().name_of_the_window(),
            ..Choosing::default()
        };
        let post = desk.post();

        thread::spawn(move || {
            if let Ok(Some(chosen)) = choosing.put(&Asked::default())
                && !chosen.paths.is_empty()
            {
                if for_new_archive {
                    post.send(Message::NewArchiveSourcesChosen(chosen.paths));
                } else {
                    post.send(Message::FilesAdded(chosen.paths));
                }
            }
        });
    }
}
