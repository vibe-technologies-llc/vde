use std::{
    ffi::OsStr,
    fs::{self},
    io,
    path::{Path, PathBuf},
    thread,
};

use rustix::{
    fs::{CWD, RenameFlags, renameat_with},
    io::Errno,
};
use vde_toolkit::Post;
use vde_work::{Bin, Going, Work, names_to_try};

use crate::{
    app::{Binned, Message},
    words,
};

pub fn bin_archive(path: PathBuf, bin: Bin, post: Post<Message>) {
    thread::spawn(move || {
        let work = Work::Bin(vec![path.clone()]);
        let outcome = work.done_by(&bin, &Going::new(|_| {}));

        if outcome.failed.is_empty() && !outcome.done.is_empty() {
            let binned = Binned {
                archive: path.clone(),
                done: outcome.done,
            };

            post.send(Message::ArchiveBinned(path, binned));
        } else {
            post.send(Message::Status(words::status_bin_failed().to_owned()));
        }
    });
}

pub fn undo_bin(binned: Binned, bin: Bin, post: Post<Message>) {
    thread::spawn(move || {
        let work = Work::Undo(binned.done.clone());
        let outcome = work.done_by(&bin, &Going::new(|_| {}));

        if outcome.failed.is_empty() {
            post.send(Message::UndoFinished(binned.archive));
        } else {
            if outcome.done.is_empty() {
                post.send(Message::NotUndone(binned));
            }

            post.send(Message::Status(words::status_undo_failed().to_owned()));
        }
    });
}

pub(super) fn moved_over_nothing(from: &Path, to: &Path) -> io::Result<()> {
    match renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE) {
        Ok(()) => Ok(()),

        Err(Errno::INVAL | Errno::NOSYS | Errno::OPNOTSUPP) => {
            if fs::symlink_metadata(to).is_ok() {
                return Err(io::ErrorKind::AlreadyExists.into());
            }

            fs::rename(from, to)
        }

        Err(errno) => Err(errno.into()),
    }
}

pub fn move_to_free(from: &Path, into: &Path, wanted: &OsStr) -> io::Result<PathBuf> {
    const MOST_TRIED: usize = 10_000;

    let is_folder = fs::symlink_metadata(from).is_ok_and(|meta| meta.is_dir());

    for name in names_to_try(wanted, is_folder).take(MOST_TRIED) {
        let to = into.join(name);

        match moved_over_nothing(from, &to) {
            Ok(()) => return Ok(to),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }

    Err(io::ErrorKind::AlreadyExists.into())
}
