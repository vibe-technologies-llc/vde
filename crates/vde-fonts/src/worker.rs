use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

use vde_faces::{
    ConflictChoice, Error as FacesError, Family, InstallOutcome, InstallPlan, Paths,
    install_for_user, load_library, prepare_install, remove_user_font, set_family_names_disabled,
};
use vde_toolkit::Post;

use crate::{
    app::{InstallReport, Message, WorkerEvent},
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
                post.send(Message::Worker(WorkerEvent::Inspected(Box::new(plan))));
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
    paths: Paths,
    post: Post<Message>,
) {
    thread::spawn(move || {
        let outcomes = install_for_user(&plan, &choices, &paths.user_fonts_dir, &paths.trash_dir);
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
    });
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

pub fn spawn_remove_family(
    paths: Paths,
    family_name: String,
    files: Vec<PathBuf>,
    also_removed: Vec<String>,
    post: Post<Message>,
) {
    thread::spawn(move || {
        let mut failure: Option<String> = None;

        for file in files {
            if let Err(error) = remove_user_font(&file, &paths.user_fonts_dir, &paths.trash_dir) {
                failure = Some(reason_words(&error).to_owned());
                break;
            }
        }

        post.send(Message::Worker(WorkerEvent::Removed {
            family: family_name,
            also_removed,
            outcome: match failure {
                None => Ok(()),
                Some(reason) => Err(reason),
            },
        }));
    });
}
