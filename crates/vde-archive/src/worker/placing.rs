use std::{
    ffi::{OsStr, OsString},
    fs::{self},
    io,
    os::unix::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    thread,
};

use rustix::{
    fs::{CWD, RenameFlags, renameat_with},
    io::Errno,
};
use vde_toolkit::Post;
use vde_work::{Bin, Done, Going, Work};

use crate::{app::Message, words};

pub fn bin_archive(path: PathBuf, bin: Bin, post: Post<Message>) {
    thread::spawn(move || {
        let work = Work::Bin(vec![path]);
        let outcome = work.done_by(&bin, &Going::new(|_| {}));

        if outcome.failed.is_empty() && !outcome.done.is_empty() {
            post.send(Message::ArchiveBinned(outcome.done));
        } else {
            post.send(Message::Status(words::status_bin_failed().to_owned()));
        }
    });
}

pub fn undo_bin(done: Vec<Done>, reopen: Option<PathBuf>, bin: Bin, post: Post<Message>) {
    thread::spawn(move || {
        let work = Work::Undo(done);
        let outcome = work.done_by(&bin, &Going::new(|_| {}));

        if outcome.failed.is_empty() {
            post.send(Message::UndoFinished(reopen));
        } else {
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
    const MOST_TRIED: u32 = 10_000;

    let is_folder = fs::symlink_metadata(from).is_ok_and(|meta| meta.is_dir());
    let bytes = wanted.as_bytes();

    let ending = bytes
        .iter()
        .rposition(|byte| *byte == b'.')
        .filter(|at| *at > 0 && !is_folder)
        .unwrap_or(bytes.len());

    for number in 1..MOST_TRIED {
        let name = match number {
            1 => wanted.to_os_string(),

            _ => OsString::from_vec(
                [
                    &bytes[..ending],
                    format!(" ({number})").as_bytes(),
                    &bytes[ending..],
                ]
                .concat(),
            ),
        };
        let to = into.join(name);

        match moved_over_nothing(from, &to) {
            Ok(()) => return Ok(to),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }

    Err(io::ErrorKind::AlreadyExists.into())
}
