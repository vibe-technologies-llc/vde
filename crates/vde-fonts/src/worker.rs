use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

use vde_faces::{
    CandidateStatus, ConflictChoice, Error as FacesError, Family, InstallOutcome, InstallPlan,
    Paths, install_for_user, load_library, prepare_install, sanitize_component, sanitize_file_name,
    set_family_names_disabled,
};
use vde_toolkit::Post;
use vde_work::{
    Bin, Binned, FontClash, FontFileOutcome, FontFileTrouble, FontToInstall, FontToRemove,
    FontsErrand, FontsTrouble, SYSTEM_FONTS_ROOT,
};

use crate::{
    app::{InstallReport, Message, Removed, SystemFontsRunner, WorkerEvent},
    install::InstallScope,
    preview::Previews,
    words,
};

pub fn reason_words(error: &FacesError) -> &'static str {
    match error {
        FacesError::Read { .. } | FacesError::Archive { .. } => words::reason_unreadable(),
        FacesError::Write { .. } => words::reason_unwritable(),
        FacesError::NotAFont { .. }
        | FacesError::UnsupportedFormat { .. }
        | FacesError::OverlappingTables { .. }
        | FacesError::TooManyFaces { .. }
        | FacesError::NoFamilyName { .. }
        | FacesError::Apart { .. } => words::reason_not_a_font(),
        FacesError::FileTooLarge { .. } => words::install_too_large(),
        FacesError::NoFontsInArchive { .. } => words::reason_no_fonts_in_archive(),
        FacesError::ArchiveTooLarge { .. } => words::reason_archive_too_large(),
        FacesError::TooManyArchiveEntries { .. } => words::reason_too_many_entries(),
        FacesError::AlreadyExists { .. } => words::reason_already_exists(),
        FacesError::Trash { .. } => words::reason_trash_failed(),
        FacesError::ConfigFolderNotRead { .. } => words::reason_config_unread(),
        FacesError::SystemFontCannotBeRemoved { .. } => words::reason_system_font(),
        FacesError::UnsafeFileName { .. } => words::reason_unsafe_name(),
        FacesError::Stopped => words::reason_unreadable(),
    }
}

pub fn font_file_trouble_words(trouble: &FontFileTrouble) -> &'static str {
    match trouble {
        FontFileTrouble::InvalidFamily | FontFileTrouble::InvalidFileName => {
            words::reason_unsafe_name()
        }

        FontFileTrouble::FileTooLarge => words::install_too_large(),
        FontFileTrouble::NotAFont => words::reason_not_a_font(),
        FontFileTrouble::LinkInTheWay => words::reason_link_in_the_way(),
        FontFileTrouble::AlreadyExists => words::reason_already_exists(),
        FontFileTrouble::NotFound => words::reason_not_found(),
        FontFileTrouble::IoFailed => words::reason_unwritable(),
    }
}

pub fn fonts_trouble_words(trouble: &FontsTrouble) -> &'static str {
    match trouble {
        FontsTrouble::Dismissed | FontsTrouble::NotAllowed => words::reason_not_allowed(),
        FontsTrouble::NoHelper => words::reason_no_helper(),
        FontsTrouble::TooManyFiles => words::reason_too_many_files(),
        FontsTrouble::TotalTooLarge => words::reason_total_too_large(),
        FontsTrouble::RootUnavailable => words::reason_unwritable(),
    }
}

pub fn spawn_load(paths: Paths, language: String, stop: Arc<AtomicBool>, post: Post<Message>) {
    thread::spawn(move || {
        let result = load_library(&paths, &language, &stop, |batch| {
            post.send(Message::Worker(WorkerEvent::Batch(batch)));
        });

        if stop.load(Ordering::Relaxed) {
            return;
        }

        match result {
            Ok(library) => {
                post.send(Message::Worker(WorkerEvent::Loaded(Box::new(library))));
            }

            Err(error) => {
                post.send(Message::Worker(WorkerEvent::LoadFailed(
                    reason_words(&error).to_owned(),
                )));
            }
        }
    });
}

pub fn spawn_inspect(
    path: PathBuf,
    installed: Vec<Family>,
    language: String,
    stop: Arc<AtomicBool>,
    post: Post<Message>,
) {
    thread::spawn(move || {
        let stop_ref = Arc::clone(&stop);
        let result = prepare_install(&path, &installed, &language, &move || {
            stop_ref.load(Ordering::Relaxed)
        });

        if stop.load(Ordering::Relaxed) {
            return;
        }

        match result {
            Ok(plan) => {
                post.send(Message::Worker(WorkerEvent::Inspected {
                    previews: Previews::of(&plan),
                    plan: Box::new(plan),
                }));
            }

            Err(error) => {
                post.send(Message::Worker(WorkerEvent::InspectFailed {
                    name: path
                        .file_name()
                        .and_then(|name| name.to_str())
                        .unwrap_or("font")
                        .to_owned(),
                    reason: reason_words(&error).to_owned(),
                }));
            }
        }
    });
}

pub fn spawn_install(
    plan: InstallPlan,
    choices: Vec<ConflictChoice>,
    scope: InstallScope,
    paths: Paths,
    system_runner: SystemFontsRunner,
    post: Post<Message>,
) {
    thread::spawn(move || match scope {
        InstallScope::OnlyMe => {
            let outcomes =
                install_for_user(&plan, &choices, &paths.user_fonts_dir, &paths.trash_dir);
            let mut installed = 0_u64;
            let mut failed: Vec<(String, String)> = Vec::new();

            for outcome in outcomes {
                match outcome {
                    InstallOutcome::Installed { .. } => installed += 1,
                    InstallOutcome::Skipped { .. } => {}

                    InstallOutcome::Failed { file_name, error } => {
                        failed.push((file_name, reason_words(&error).to_owned()));
                    }
                }
            }

            post.send(Message::Worker(WorkerEvent::Installed(InstallReport {
                installed,
                failed,
            })));
        }

        InstallScope::Everyone => {
            let (items, mut failed) = build_system_install_items(&plan, &choices);

            if items.is_empty() {
                post.send(Message::Worker(WorkerEvent::Installed(InstallReport {
                    installed: 0,
                    failed,
                })));
                return;
            }

            match system_runner(&FontsErrand::Install(items)) {
                Ok(outcomes) => {
                    let mut installed = 0_u64;

                    for outcome in outcomes {
                        match outcome {
                            FontFileOutcome::Installed { .. } => installed += 1,
                            FontFileOutcome::Removed { .. } => {}

                            FontFileOutcome::Failed { file_name, trouble } => {
                                failed.push((
                                    file_name,
                                    font_file_trouble_words(&trouble).to_owned(),
                                ));
                            }
                        }
                    }

                    post.send(Message::Worker(WorkerEvent::Installed(InstallReport {
                        installed,
                        failed,
                    })));
                }

                Err(FontsTrouble::Dismissed) => {
                    post.send(Message::Worker(WorkerEvent::InstallDismissed));
                }

                Err(trouble) => {
                    post.send(Message::Worker(WorkerEvent::InstallSystemFailed(
                        fonts_trouble_words(&trouble).to_owned(),
                    )));
                }
            }
        }
    });
}

fn place_for_everyone(path: &Path) -> Option<(String, String)> {
    let within = path.strip_prefix(SYSTEM_FONTS_ROOT).ok()?;
    let (family, file_name) = within.to_str()?.split_once('/')?;

    (!file_name.contains('/')).then(|| (family.to_owned(), file_name.to_owned()))
}

pub(crate) fn build_system_install_items(
    plan: &InstallPlan,
    choices: &[ConflictChoice],
) -> (Vec<FontToInstall>, Vec<(String, String)>) {
    let mut items = Vec::new();
    let mut failed = Vec::new();
    let mut seen_bytes: HashSet<&[u8]> = HashSet::new();
    let mut named: HashSet<(String, String)> = HashSet::new();

    for (idx, candidate) in plan.candidates.iter().enumerate() {
        let choice = choices.get(idx).copied().unwrap_or(ConflictChoice::Skip);

        let (faces, clash, replaced) = match &candidate.status {
            CandidateStatus::New { faces } => (faces, FontClash::KeepBoth, None),

            CandidateStatus::AlreadyInstalledSameVersion {
                faces,
                existing_path,
                ..
            }
            | CandidateStatus::AlreadyInstalledOtherVersion {
                faces,
                existing_path,
                ..
            } => match choice {
                ConflictChoice::Replace => {
                    (faces, FontClash::Replace, place_for_everyone(existing_path))
                }

                ConflictChoice::KeepBoth => (faces, FontClash::KeepBoth, None),
                ConflictChoice::Skip => continue,
            },

            CandidateStatus::Broken { .. } => continue,
        };

        if !seen_bytes.insert(candidate.bytes.as_slice()) {
            continue;
        }

        let Some(first) = faces.first() else {
            continue;
        };

        let family = match sanitize_component(&first.family) {
            Ok(name) => name,

            Err(error) => {
                failed.push((candidate.file_name.clone(), reason_words(&error).to_owned()));
                continue;
            }
        };
        let file_name = match sanitize_file_name(&candidate.file_name) {
            Ok(name) => name,

            Err(error) => {
                failed.push((candidate.file_name.clone(), reason_words(&error).to_owned()));
                continue;
            }
        };

        let (family, file_name) = replaced.unwrap_or((family, file_name));

        let is_named_anew = named.insert((family.clone(), file_name.clone()));

        items.push(FontToInstall {
            family,
            file_name,
            bytes: candidate.bytes.clone(),
            clash: if is_named_anew {
                clash
            } else {
                FontClash::KeepBoth
            },
        });
    }

    (items, failed)
}

pub fn spawn_set_disabled(
    paths: Paths,
    primary_name: String,
    all_names: Vec<String>,
    disabled: bool,
    post: Post<Message>,
) {
    thread::spawn(move || {
        let refs: Vec<&str> = all_names.iter().map(String::as_str).collect();
        let outcome = set_family_names_disabled(
            &paths.fontconfig_settings,
            &paths.fontconfig_conf_d,
            &primary_name,
            &refs,
            disabled,
        )
        .map(|_| ())
        .map_err(|error| reason_words(&error).to_owned());

        post.send(Message::Worker(WorkerEvent::DisabledSet {
            family: primary_name,
            disabled,
            outcome,
        }));
    });
}

pub fn spawn_trash_user_files(
    paths: Paths,
    family_name: String,
    files: Vec<PathBuf>,
    also_removed: Vec<String>,
    is_one_copy: bool,
    post: Post<Message>,
) {
    thread::spawn(move || {
        let mut binned = Vec::new();
        let mut failure: Option<String> = None;

        match trash_user_files(&files, &paths.user_fonts_dir, &paths.trash_dir) {
            Ok(taken) => binned = taken,
            Err(reason) => failure = Some(reason),
        }

        post.send(Message::Worker(WorkerEvent::Removed(Removed {
            family: family_name,
            also_removed,
            files,
            is_one_copy,
            binned,
            is_system: false,
            outcome: match failure {
                None => Ok(()),
                Some(reason) => Err(reason),
            },
        })));
    });
}

pub fn spawn_restore_trashed(
    paths: Paths,
    family_name: String,
    binned: Vec<Binned>,
    previous_families: Vec<Family>,
    post: Post<Message>,
) {
    thread::spawn(move || {
        let bin = Bin::at(paths.trash_dir);
        let mut failure: Option<String> = None;

        for item in &binned {
            if bin.put_back(item).is_err() {
                failure = Some(words::reason_unwritable().to_owned());
                break;
            }
        }

        post.send(Message::Worker(WorkerEvent::Restored {
            family: family_name,
            families: previous_families,
            outcome: match failure {
                None => Ok(()),
                Some(reason) => Err(reason),
            },
        }));
    });
}

pub fn spawn_remove_system_family(
    system_runner: SystemFontsRunner,
    family_name: String,
    files: Vec<FontToRemove>,
    removed_paths: Vec<PathBuf>,
    also_removed: Vec<String>,
    is_one_copy: bool,
    post: Post<Message>,
) {
    thread::spawn(move || match system_runner(&FontsErrand::Remove(files)) {
        Ok(outcomes) => {
            let failure = outcomes.into_iter().find_map(|outcome| match outcome {
                FontFileOutcome::Failed { trouble, .. } => {
                    Some(font_file_trouble_words(&trouble).to_owned())
                }

                FontFileOutcome::Installed { .. } | FontFileOutcome::Removed { .. } => None,
            });

            post.send(Message::Worker(WorkerEvent::Removed(Removed {
                family: family_name,
                also_removed,
                files: removed_paths,
                is_one_copy,
                binned: Vec::new(),
                is_system: true,
                outcome: match failure {
                    None => Ok(()),
                    Some(reason) => Err(reason),
                },
            })));
        }

        Err(FontsTrouble::Dismissed) => {
            post.send(Message::Worker(WorkerEvent::RemovalDismissed));
        }

        Err(trouble) => {
            post.send(Message::Worker(WorkerEvent::Removed(Removed {
                family: family_name,
                also_removed,
                files: removed_paths,
                is_one_copy,
                binned: Vec::new(),
                is_system: true,
                outcome: Err(fonts_trouble_words(&trouble).to_owned()),
            })));
        }
    });
}

fn trash_user_files(
    files: &[PathBuf],
    user_fonts_dir: &Path,
    trash_dir: &Path,
) -> Result<Vec<Binned>, String> {
    let canonical_root = user_fonts_dir
        .canonicalize()
        .map_err(|_| words::reason_unreadable().to_owned())?;
    let bin = Bin::at(trash_dir.to_path_buf());

    bin.prepare()
        .map_err(|_| words::reason_trash_failed().to_owned())?;

    let mut taken = Vec::with_capacity(files.len());

    for file in files {
        let canonical_file = file
            .canonicalize()
            .map_err(|_| words::reason_unreadable().to_owned())?;

        if !canonical_file.starts_with(&canonical_root) {
            return Err(words::reason_system_font().to_owned());
        }

        let binned = bin
            .take(&canonical_file)
            .map_err(|_| words::reason_trash_failed().to_owned())?;

        if let Some(parent) = canonical_file.parent()
            && parent != canonical_root
            && parent.starts_with(&canonical_root)
        {
            let _ = fs::remove_dir(parent);
        }

        taken.push(binned);
    }

    Ok(taken)
}
