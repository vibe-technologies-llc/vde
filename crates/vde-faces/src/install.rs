use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    process,
};

use vde_work::Bin;

use crate::{
    apart::{BrokenReason, InspectedEntry, inspect_path},
    cache::write_atomically,
    error::{Error, Result},
    library::Family,
    read::Face,
};

pub const SYSTEM_FONTS_ROOT: &str = "/usr/local/share/fonts";

#[derive(Clone, Debug, PartialEq)]
pub enum CandidateStatus {
    New {
        faces: Vec<Face>,
    },
    AlreadyInstalledSameVersion {
        faces: Vec<Face>,
        installed_version: String,
        existing_path: PathBuf,
    },
    AlreadyInstalledOtherVersion {
        faces: Vec<Face>,
        installed_version: String,
        incoming_version: String,
        existing_path: PathBuf,
    },
    Broken {
        reason: BrokenReason,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    pub file_name: String,
    pub bytes: Vec<u8>,
    pub status: CandidateStatus,
}

#[derive(Clone, Debug, PartialEq)]
pub struct InstallPlan {
    pub source_name: String,
    pub candidates: Vec<Candidate>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConflictChoice {
    Skip,
    Replace,
    KeepBoth,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkipReason {
    ChosenSkip,
    DuplicateBytes,
    Broken,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReplaceNote {
    OldUserFontTrashed { old_path: PathBuf },
    OldSystemFontStays { system_path: PathBuf },
}

#[derive(Debug)]
pub enum InstallOutcome {
    Installed {
        file_name: String,
        family: String,
        path: PathBuf,
        replaced: Option<ReplaceNote>,
    },
    Skipped {
        file_name: String,
        reason: SkipReason,
    },
    Failed {
        file_name: String,
        error: Error,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SystemInstallFile {
    pub family: String,
    pub target: PathBuf,
    pub bytes: Vec<u8>,
}

#[derive(Debug)]
pub enum SystemPlanOutcome {
    Planned {
        file_name: String,
        family: String,
        target: PathBuf,
    },
    Skipped {
        file_name: String,
        reason: SkipReason,
    },
    Failed {
        file_name: String,
        error: Error,
    },
}

#[derive(Debug)]
pub struct SystemInstallPlan {
    pub files: Vec<SystemInstallFile>,
    pub outcomes: Vec<SystemPlanOutcome>,
}

pub fn prepare_install(
    source_path: &Path,
    installed: &[Family],
    language: &str,
    is_called_off: &dyn Fn() -> bool,
) -> Result<InstallPlan> {
    let entries = inspect_path(source_path, language, is_called_off)?;
    let source_name = source_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("font")
        .to_owned();

    Ok(plan_from_entries(source_name, entries, installed))
}

pub fn plan_from_entries(
    source_name: String,
    entries: Vec<InspectedEntry>,
    installed: &[Family],
) -> InstallPlan {
    let candidates = entries
        .into_iter()
        .map(|entry| match entry {
            InspectedEntry::Broken { file_name, reason } => Candidate {
                file_name,
                bytes: Vec::new(),
                status: CandidateStatus::Broken { reason },
            },

            InspectedEntry::Valid {
                file_name,
                bytes,
                faces,
            } => {
                let status = classify_candidate(&faces, installed);

                Candidate {
                    file_name,
                    bytes,
                    status,
                }
            }
        })
        .collect();

    InstallPlan {
        source_name,
        candidates,
    }
}

fn classify_candidate(faces: &[Face], installed: &[Family]) -> CandidateStatus {
    let Some(first) = faces.first() else {
        return CandidateStatus::Broken {
            reason: BrokenReason::NotAFont,
        };
    };

    for family in installed {
        let same_family = family.name.eq_ignore_ascii_case(&first.family)
            || family.all_names.iter().any(|existing| {
                first
                    .all_family_names
                    .iter()
                    .any(|incoming| existing.eq_ignore_ascii_case(incoming))
            });

        if !same_family {
            continue;
        }

        for style in &family.styles {
            let same_style = (!first.postscript_name.is_empty()
                && style.postscript_name == first.postscript_name)
                || (style.subfamily.eq_ignore_ascii_case(&first.subfamily)
                    && style.weight == first.weight
                    && style.slant == first.slant);

            if !same_style {
                continue;
            }

            let installed_version = style.about.version.clone().unwrap_or_default();
            let incoming_version = first.about.version.clone().unwrap_or_default();

            return if installed_version == incoming_version {
                CandidateStatus::AlreadyInstalledSameVersion {
                    faces: faces.to_vec(),
                    installed_version,
                    existing_path: style.path.clone(),
                }
            } else {
                CandidateStatus::AlreadyInstalledOtherVersion {
                    faces: faces.to_vec(),
                    installed_version,
                    incoming_version,
                    existing_path: style.path.clone(),
                }
            };
        }
    }

    CandidateStatus::New {
        faces: faces.to_vec(),
    }
}

pub fn install_for_user(
    plan: &InstallPlan,
    choices: &[ConflictChoice],
    user_fonts_dir: &Path,
    trash_dir: &Path,
) -> Vec<InstallOutcome> {
    let mut outcomes = Vec::with_capacity(plan.candidates.len());
    let mut seen_bytes: HashSet<&[u8]> = HashSet::new();
    let mut used_targets: HashSet<PathBuf> = HashSet::new();

    for (idx, candidate) in plan.candidates.iter().enumerate() {
        let choice = choices.get(idx).copied().unwrap_or(ConflictChoice::Skip);

        let (faces, existing_path, keep_both) = match &candidate.status {
            CandidateStatus::New { faces } => (faces, None, false),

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
                ConflictChoice::Replace => (faces, Some(existing_path.as_path()), false),
                ConflictChoice::KeepBoth => (faces, None, true),

                ConflictChoice::Skip => {
                    outcomes.push(InstallOutcome::Skipped {
                        file_name: candidate.file_name.clone(),
                        reason: SkipReason::ChosenSkip,
                    });
                    continue;
                }
            },

            CandidateStatus::Broken { .. } => {
                outcomes.push(InstallOutcome::Skipped {
                    file_name: candidate.file_name.clone(),
                    reason: SkipReason::Broken,
                });
                continue;
            }
        };

        if !seen_bytes.insert(candidate.bytes.as_slice()) {
            outcomes.push(InstallOutcome::Skipped {
                file_name: candidate.file_name.clone(),
                reason: SkipReason::DuplicateBytes,
            });
            continue;
        }

        let Some(first) = faces.first() else {
            outcomes.push(InstallOutcome::Skipped {
                file_name: candidate.file_name.clone(),
                reason: SkipReason::Broken,
            });
            continue;
        };

        match install_one_user_file(
            UserInstallTarget {
                face: first,
                raw_file_name: &candidate.file_name,
                bytes: &candidate.bytes,
                existing_path,
                keep_both,
                user_fonts_dir,
                trash_dir,
            },
            &mut used_targets,
        ) {
            Ok((path, replaced)) => outcomes.push(InstallOutcome::Installed {
                file_name: candidate.file_name.clone(),
                family: first.family.clone(),
                path,
                replaced,
            }),
            Err(error) => outcomes.push(InstallOutcome::Failed {
                file_name: candidate.file_name.clone(),
                error,
            }),
        }
    }

    outcomes
}

struct UserInstallTarget<'a> {
    face: &'a Face,
    raw_file_name: &'a str,
    bytes: &'a [u8],
    existing_path: Option<&'a Path>,
    keep_both: bool,
    user_fonts_dir: &'a Path,
    trash_dir: &'a Path,
}

fn install_one_user_file(
    target: UserInstallTarget<'_>,
    used_targets: &mut HashSet<PathBuf>,
) -> Result<(PathBuf, Option<ReplaceNote>)> {
    let UserInstallTarget {
        face,
        raw_file_name,
        bytes,
        existing_path,
        keep_both,
        user_fonts_dir,
        trash_dir,
    } = target;
    let family_dir_name = sanitize_component(&face.family)?;
    let file_name = sanitize_file_name(raw_file_name)?;

    let target_dir = user_fonts_dir.join(&family_dir_name);
    let replace_existing = existing_path.is_some();

    let target = pick_target_path(
        &target_dir,
        &file_name,
        used_targets,
        !replace_existing,
        keep_both,
    );

    if target.exists() {
        if !replace_existing {
            return Err(Error::AlreadyExists { path: target });
        }

        replace_file_trashing_old(&target, bytes, trash_dir)?;
    } else {
        write_atomically(&target, bytes).map_err(|source| Error::Write {
            path: target.clone(),
            source,
        })?;
    }

    used_targets.insert(target.clone());

    let canonical_root = user_fonts_dir
        .canonicalize()
        .unwrap_or_else(|_| user_fonts_dir.to_path_buf());
    let canonical_target = target.canonicalize().unwrap_or_else(|_| target.clone());

    let replaced = if let Some(old_path) = existing_path {
        let canonical_old = old_path
            .canonicalize()
            .unwrap_or_else(|_| old_path.to_path_buf());

        if canonical_old == canonical_target || !canonical_old.exists() {
            Some(ReplaceNote::OldUserFontTrashed {
                old_path: old_path.to_path_buf(),
            })
        } else if canonical_old.starts_with(&canonical_root) {
            trash_file(&canonical_old, trash_dir)?;
            clean_empty_parent(&canonical_old, &canonical_root);
            Some(ReplaceNote::OldUserFontTrashed {
                old_path: old_path.to_path_buf(),
            })
        } else {
            Some(ReplaceNote::OldSystemFontStays {
                system_path: old_path.to_path_buf(),
            })
        }
    } else {
        None
    };

    Ok((target, replaced))
}

fn replace_file_trashing_old(target: &Path, bytes: &[u8], trash_dir: &Path) -> Result<()> {
    let beside = target.with_added_extension(format!("{}.tmp", process::id()));

    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|source| Error::Write {
            path: target.to_path_buf(),
            source,
        })?;
    }

    fs::write(&beside, bytes).map_err(|source| Error::Write {
        path: target.to_path_buf(),
        source,
    })?;

    if let Err(error) = trash_file(target, trash_dir) {
        let _ = fs::remove_file(&beside);

        return Err(error);
    }

    if let Err(source) = fs::rename(&beside, target) {
        let _ = fs::remove_file(&beside);

        return Err(Error::Write {
            path: target.to_path_buf(),
            source,
        });
    }

    Ok(())
}

pub fn plan_for_system(plan: &InstallPlan, choices: &[ConflictChoice]) -> SystemInstallPlan {
    plan_for_system_under(plan, choices, Path::new(SYSTEM_FONTS_ROOT))
}

pub fn plan_for_system_under(
    plan: &InstallPlan,
    choices: &[ConflictChoice],
    system_root: &Path,
) -> SystemInstallPlan {
    let mut files = Vec::new();
    let mut outcomes = Vec::with_capacity(plan.candidates.len());
    let mut seen_bytes: HashSet<&[u8]> = HashSet::new();
    let mut used_targets: HashSet<PathBuf> = HashSet::new();

    for (idx, candidate) in plan.candidates.iter().enumerate() {
        let choice = choices.get(idx).copied().unwrap_or(ConflictChoice::Skip);

        let faces = match &candidate.status {
            CandidateStatus::New { faces } => faces,

            CandidateStatus::AlreadyInstalledSameVersion { faces, .. }
            | CandidateStatus::AlreadyInstalledOtherVersion { faces, .. } => {
                if matches!(choice, ConflictChoice::Replace | ConflictChoice::KeepBoth) {
                    faces
                } else {
                    outcomes.push(SystemPlanOutcome::Skipped {
                        file_name: candidate.file_name.clone(),
                        reason: SkipReason::ChosenSkip,
                    });
                    continue;
                }
            }

            CandidateStatus::Broken { .. } => {
                outcomes.push(SystemPlanOutcome::Skipped {
                    file_name: candidate.file_name.clone(),
                    reason: SkipReason::Broken,
                });
                continue;
            }
        };

        if !seen_bytes.insert(candidate.bytes.as_slice()) {
            outcomes.push(SystemPlanOutcome::Skipped {
                file_name: candidate.file_name.clone(),
                reason: SkipReason::DuplicateBytes,
            });
            continue;
        }

        let Some(first) = faces.first() else {
            outcomes.push(SystemPlanOutcome::Skipped {
                file_name: candidate.file_name.clone(),
                reason: SkipReason::Broken,
            });
            continue;
        };

        let family_dir_name = match sanitize_component(&first.family) {
            Ok(name) => name,

            Err(error) => {
                outcomes.push(SystemPlanOutcome::Failed {
                    file_name: candidate.file_name.clone(),
                    error,
                });
                continue;
            }
        };
        let file_name = match sanitize_file_name(&candidate.file_name) {
            Ok(name) => name,

            Err(error) => {
                outcomes.push(SystemPlanOutcome::Failed {
                    file_name: candidate.file_name.clone(),
                    error,
                });
                continue;
            }
        };
        let target_dir = system_root.join(&family_dir_name);

        let target = pick_target_path(
            &target_dir,
            &file_name,
            &used_targets,
            false,
            choice == ConflictChoice::KeepBoth,
        );

        used_targets.insert(target.clone());
        files.push(SystemInstallFile {
            family: first.family.clone(),
            target: target.clone(),
            bytes: candidate.bytes.clone(),
        });
        outcomes.push(SystemPlanOutcome::Planned {
            file_name: candidate.file_name.clone(),
            family: first.family.clone(),
            target,
        });
    }

    SystemInstallPlan { files, outcomes }
}

fn pick_target_path(
    target_dir: &Path,
    file_name: &str,
    used_targets: &HashSet<PathBuf>,
    check_disk_on_clash: bool,
    avoid_existing: bool,
) -> PathBuf {
    let initial = target_dir.join(file_name);

    if !used_targets.contains(&initial) && (!avoid_existing || !initial.exists()) {
        return initial;
    }

    let (stem, ext) = split_stem_ext(file_name);

    for n in 2_u32..=10_000 {
        let candidate_name = match ext {
            Some(ext) => format!("{stem} {n}.{ext}"),
            None => format!("{stem} {n}"),
        };
        let candidate = target_dir.join(candidate_name);

        if !used_targets.contains(&candidate)
            && (!(check_disk_on_clash || avoid_existing) || !candidate.exists())
        {
            return candidate;
        }
    }

    initial
}

fn split_stem_ext(file_name: &str) -> (&str, Option<&str>) {
    match file_name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && !ext.is_empty() => (stem, Some(ext)),
        _ => (file_name, None),
    }
}

pub fn remove_user_font(path: &Path, user_fonts_dir: &Path, trash_dir: &Path) -> Result<()> {
    let canonical_root = user_fonts_dir
        .canonicalize()
        .map_err(|source| Error::Read {
            path: user_fonts_dir.to_path_buf(),
            source,
        })?;
    let canonical_file = path.canonicalize().map_err(|source| Error::Read {
        path: path.to_path_buf(),
        source,
    })?;

    if !canonical_file.starts_with(&canonical_root) {
        return Err(Error::SystemFontCannotBeRemoved {
            path: path.to_path_buf(),
        });
    }

    trash_file(&canonical_file, trash_dir)?;
    clean_empty_parent(&canonical_file, &canonical_root);
    Ok(())
}

fn trash_file(path: &Path, trash_dir: &Path) -> Result<()> {
    let bin = Bin::at(trash_dir.to_path_buf());

    bin.prepare().map_err(|source| Error::Trash {
        path: path.to_path_buf(),
        source: Box::new(source),
    })?;
    bin.take(path).map_err(|source| Error::Trash {
        path: path.to_path_buf(),
        source: Box::new(source),
    })?;
    Ok(())
}

fn clean_empty_parent(file: &Path, root: &Path) {
    if let Some(parent) = file.parent()
        && parent != root
        && parent.starts_with(root)
    {
        let _ = fs::remove_dir(parent);
    }
}

pub fn sanitize_file_name(raw: &str) -> Result<String> {
    let base = raw.rsplit(['/', '\\']).next().unwrap_or(raw);

    sanitize_component(base)
}

pub fn sanitize_component(raw: &str) -> Result<String> {
    const MAX_LEN: usize = 200;

    let cleaned: String = raw
        .chars()
        .filter(|ch| !ch.is_control() && *ch != '/' && *ch != '\\' && *ch != '\0')
        .collect();
    let trimmed = cleaned.trim().trim_start_matches('.');

    if trimmed.is_empty() || trimmed == "." || trimmed == ".." || trimmed.len() > MAX_LEN {
        return Err(Error::UnsafeFileName {
            name: raw.to_owned(),
        });
    }

    Ok(trimmed.to_owned())
}
