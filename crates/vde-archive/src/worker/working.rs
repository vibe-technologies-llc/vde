use std::{
    ffi::{OsStr, OsString},
    fs::{self},
    io,
    path::{Path, PathBuf},
    process,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

use vde_core::Secret;
use vde_packing::{
    Change, Error as PackingError, Format, Level, Limits, Packing, Reading, Top, edit,
    name_without_ending, pack_with, test, unpack, unpack_chosen,
};
use vde_toolkit::{Post, Stay};
use vde_work::{Bin, Done, Going, Work, name_of};

use super::{
    WorkOutcome, free_space, next_work_number,
    ongoing::{ONGOING_BUS, ProgressWatcher, notify_behind},
    placing::{move_to_free, moved_over_nothing},
};
use crate::{app::Message, error::Failure, words};

#[allow(clippy::too_many_arguments)]
pub fn start_unpack(
    number: u64,
    archive: PathBuf,
    into: PathBuf,
    (chosen, needed): (Option<Vec<PathBuf>>, u64),
    password: Option<Secret>,
    move_to_bin: Option<Bin>,
    stop: Arc<AtomicBool>,
    behind: Arc<AtomicBool>,
    stay: Option<Arc<Stay>>,
    post: Post<Message>,
) {
    let title = words::unpacking_title(name_of(&archive));

    ONGOING_BUS.register(number, Arc::clone(&stop), title.clone());

    thread::spawn(move || {
        let watcher =
            ProgressWatcher::new(number, Arc::clone(&stop), post.clone(), Arc::clone(&behind));
        let outcome = run_unpack(
            &archive,
            &into,
            (chosen.as_deref(), needed),
            password.as_ref(),
            move_to_bin.as_ref(),
            &watcher,
        );

        ONGOING_BUS.finish(number);

        if behind.load(Ordering::Relaxed) {
            notify_behind(&outcome, &archive);
            drop(stay);
            return;
        }

        post.send(Message::WorkFinished(number, outcome));
        drop(stay);
    });
}

#[allow(clippy::too_many_arguments)]
pub fn start_pack(
    number: u64,
    sources: Vec<PathBuf>,
    into: PathBuf,
    file_name: String,
    format: Format,
    level: Level,
    password: Option<Secret>,
    stop: Arc<AtomicBool>,
    behind: Arc<AtomicBool>,
    stay: Option<Arc<Stay>>,
    post: Post<Message>,
) {
    let title = words::packing_title(&file_name);

    ONGOING_BUS.register(number, Arc::clone(&stop), title.clone());

    thread::spawn(move || {
        let watcher =
            ProgressWatcher::new(number, Arc::clone(&stop), post.clone(), Arc::clone(&behind));
        let outcome = run_pack(
            &sources,
            &into,
            &file_name,
            format,
            level,
            password.as_ref(),
            &watcher,
        );

        ONGOING_BUS.finish(number);

        if behind.load(Ordering::Relaxed) {
            notify_behind(&outcome, Path::new(&file_name));
            drop(stay);
            return;
        }

        post.send(Message::WorkFinished(number, outcome));
        drop(stay);
    });
}

pub fn start_test(
    number: u64,
    archive: PathBuf,
    password: Option<Secret>,
    stop: Arc<AtomicBool>,
    behind: Arc<AtomicBool>,
    stay: Option<Arc<Stay>>,
    post: Post<Message>,
) {
    let title = words::testing_title(name_of(&archive));

    ONGOING_BUS.register(number, Arc::clone(&stop), title.clone());

    thread::spawn(move || {
        let watcher =
            ProgressWatcher::new(number, Arc::clone(&stop), post.clone(), Arc::clone(&behind));
        let reading = Reading {
            owner: None,
            password: password.as_ref(),
            limits: Limits::default(),
            watching: &watcher,
        };
        let outcome = match test(&archive, &reading) {
            Ok(files) => WorkOutcome::Tested { files },
            Err(error) => map_work_error(error),
        };

        ONGOING_BUS.finish(number);

        if behind.load(Ordering::Relaxed) {
            notify_behind(&outcome, &archive);
        } else {
            post.send(Message::WorkFinished(number, outcome));
        }

        drop(stay);
    });
}

#[allow(clippy::too_many_arguments)]
pub fn start_edit(
    number: u64,
    archive: PathBuf,
    changes: Vec<Change>,
    password: Option<Secret>,
    summary: String,
    bin: Bin,
    stop: Arc<AtomicBool>,
    behind: Arc<AtomicBool>,
    stay: Option<Arc<Stay>>,
    post: Post<Message>,
) {
    let title = words::editing_title(name_of(&archive));

    ONGOING_BUS.register(number, Arc::clone(&stop), title.clone());

    thread::spawn(move || {
        let watcher =
            ProgressWatcher::new(number, Arc::clone(&stop), post.clone(), Arc::clone(&behind));
        let outcome = run_edit(
            &archive,
            &changes,
            password.as_ref(),
            summary,
            &bin,
            &watcher,
        );

        ONGOING_BUS.finish(number);

        if behind.load(Ordering::Relaxed) {
            notify_behind(&outcome, &archive);
        } else {
            post.send(Message::WorkFinished(number, outcome));
        }

        drop(stay);
    });
}

pub(super) fn run_unpack(
    archive: &Path,
    into: &Path,
    (chosen, needed): (Option<&[PathBuf]>, u64),
    password: Option<&Secret>,
    move_to_bin: Option<&Bin>,
    watcher: &ProgressWatcher,
) -> WorkOutcome {
    let free = free_space(into);

    if free > 0 && needed > free {
        return WorkOutcome::NoRoom { needed, free };
    }

    let name = archive.file_name().unwrap_or_default();
    let staging = into.join(format!(
        ".vde-archive-part-{}-{}",
        process::id(),
        next_work_number()
    ));
    let reading = Reading {
        owner: None,
        password,
        limits: Limits::default(),
        watching: watcher,
    };

    let result = match chosen {
        Some(chosen) => unpack_chosen(archive, &staging, &reading, chosen),
        None => unpack(archive, &staging, &reading),
    };

    let unpacked = match result {
        Ok(unpacked) => unpacked,
        Err(error) => return map_work_error(error),
    };

    let goods: Vec<(PathBuf, OsString)> = match (chosen, &unpacked.top) {
        (Some(chosen), _) => chosen
            .iter()
            .map(|entry| (staging.join(entry), entry))
            .filter(|(source, _)| fs::symlink_metadata(source).is_ok())
            .filter_map(|(source, entry)| Some((source, entry.file_name()?.to_owned())))
            .collect(),
        (None, Top::One(top)) => vec![(staging.join(top), top.clone())],
        (None, Top::Several) => vec![(staging.clone(), name_without_ending(name))],
    };
    let moved: io::Result<Vec<PathBuf>> = goods
        .iter()
        .map(|(source, wanted)| move_to_free(source, into, wanted))
        .collect();
    let _ = fs::remove_dir_all(&staging);

    let results = match moved {
        Ok(results) => results,
        Err(error) => return WorkOutcome::Failed(Arc::new(Failure::written(into, error))),
    };
    let files = results.iter().map(|path| count_files_below(path)).sum();
    let binned_archive = move_to_bin.and_then(|bin| {
        let outcome = Work::Bin(vec![archive.to_path_buf()]).done_by(bin, &Going::new(|_| {}));

        outcome.failed.is_empty().then_some(outcome.done)
    });

    WorkOutcome::Unpacked {
        results,
        into: into.to_path_buf(),
        files,
        left_out: unpacked.left_out.len() as u64,
        binned_archive,
    }
}

pub(super) fn run_pack(
    sources: &[PathBuf],
    into: &Path,
    file_name: &str,
    format: Format,
    level: Level,
    password: Option<&Secret>,
    watcher: &ProgressWatcher,
) -> WorkOutcome {
    let staging = into.join(format!(
        ".vde-archive-new-{}-{}",
        process::id(),
        next_work_number()
    ));
    let packing = Packing {
        format,
        level,
        password,
        watching: watcher,
        ..Packing::default()
    };

    let left_out = match pack_with(sources, &staging, &packing) {
        Ok(left_out) => left_out.len() as u64,
        Err(error) => return map_work_error(error),
    };

    let final_path = match move_to_free(&staging, into, OsStr::new(file_name)) {
        Ok(path) => path,

        Err(error) => {
            let _ = fs::remove_file(&staging);

            return WorkOutcome::Failed(Arc::new(Failure::written(into, error)));
        }
    };
    let size = fs::metadata(&final_path)
        .map(|meta| meta.len())
        .unwrap_or(0);

    WorkOutcome::Packed {
        archive: final_path,
        into: into.to_path_buf(),
        size,
        left_out,
    }
}

pub(super) fn run_edit(
    asked: &Path,
    changes: &[Change],
    password: Option<&Secret>,
    summary: String,
    bin: &Bin,
    watcher: &ProgressWatcher,
) -> WorkOutcome {
    let failed = |failure| WorkOutcome::Failed(Arc::new(failure));
    let archive = match fs::canonicalize(asked) {
        Ok(archive) => archive,
        Err(error) => return failed(Failure::read(asked, error)),
    };
    let Some(parent) = archive.parent() else {
        return failed(Failure::NoFolderAbove { archive });
    };
    let staging = parent.join(format!(
        ".vde-archive-edit-{}-{}",
        process::id(),
        next_work_number()
    ));
    let reading = Reading {
        owner: None,
        password,
        limits: Limits::default(),
        watching: watcher,
    };

    if let Err(error) = edit(&archive, &staging, changes, &reading, Level::Normal) {
        return map_work_error(error);
    }

    let binned = Work::Bin(vec![archive.clone()]).done_by(bin, &Going::new(|_| {}));

    if let Some(trouble) = binned.failed.into_iter().next() {
        let _ = fs::remove_file(&staging);

        return failed(Failure::Bin(trouble));
    }

    if let Err(error) = moved_over_nothing(&staging, &archive) {
        let _ = Work::Undo(binned.done).done_by(bin, &Going::new(|_| {}));
        let _ = fs::remove_file(&staging);

        return failed(Failure::written(&archive, error));
    }

    let mut undo = binned.done;

    undo.push(Done::Made(archive));

    WorkOutcome::Edited {
        archive: asked.to_path_buf(),
        undo,
        summary,
    }
}

pub(super) fn count_files_below(path: &Path) -> u64 {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return 0;
    };

    if !meta.is_dir() {
        return 1;
    }

    let mut count = 0_u64;
    let mut stack = vec![path.to_path_buf()];

    while let Some(dir) = stack.pop() {
        if let Ok(entries) = fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let child = entry.path();

                if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                    stack.push(child);
                } else {
                    count += 1;
                }
            }
        }
    }

    count
}

pub(super) fn map_work_error(error: PackingError) -> WorkOutcome {
    match error {
        PackingError::WrongPassword { .. } => WorkOutcome::WrongPassword,
        PackingError::NeedsPassword { .. } => WorkOutcome::NeedsPassword,
        PackingError::NoRoom { free, .. } => WorkOutcome::NoRoom { needed: 0, free },
        PackingError::UnsafeName { .. } => WorkOutcome::UnsafeNames,
        PackingError::Stopped => WorkOutcome::Stopped,
        PackingError::NameTaken { name, .. } => WorkOutcome::NameTaken(name_of(&name)),
        PackingError::Damaged { .. }
        | PackingError::DamagedZip { .. }
        | PackingError::DamagedSevenZip { .. } => WorkOutcome::Damaged,
        other => WorkOutcome::Failed(Arc::new(other.into())),
    }
}
