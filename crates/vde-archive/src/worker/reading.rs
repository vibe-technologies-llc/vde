use std::{
    fs::{self},
    io,
    path::{Path, PathBuf},
    slice,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

use vde_core::{Picture, Secret};
use vde_packing::{Error as PackingError, Listed};
use vde_programs::{Dress, icon_of};
use vde_toolkit::Post;
use vde_work::name_of;

use super::{
    ArchiveMeta, Icons, PreviewContent, ScanOutcome, SourceProbe,
    apart::{self, Refusal, Told, What},
    free_space,
};
use crate::{
    app::Message,
    error::Failure,
    tree::{Arranging, FileKind, classify_file, is_photo_previewable, is_text_previewable},
};

pub(super) const FIRST_BATCH: usize = 200;

pub(super) const NEXT_BATCH: usize = 2_000;

pub(super) const THUMB_MAX_FILE: u64 = 16 << 20;

pub(super) const THUMB_MAX_TOTAL: u64 = 48 << 20;

pub(super) const PREVIEW_IMAGE_MAX: u64 = 16 << 20;

pub(super) const PREVIEW_TEXT_MAX: u64 = 128 << 10;

pub(super) const THUMB_SIDE: u32 = 96;

pub(super) const PREVIEW_SIDE: u32 = 520;

pub fn scan_archive(
    scan_id: u64,
    path: PathBuf,
    target_folder: PathBuf,
    password: Option<Secret>,
    stop: Arc<AtomicBool>,
    post: Post<Message>,
) {
    thread::spawn(move || {
        let archive_bytes = fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
        let free_bytes = free_space(&target_folder);
        let file = match vde_packing::opened(&path) {
            Ok(file) => file,

            Err(error) => {
                let failure = Failure::from(error);

                post.send(Message::ScanFinished(
                    scan_id,
                    ScanOutcome::Failed(Arc::new(failure)),
                ));
                return;
            }
        };
        let mut photo_candidates: Vec<PathBuf> = Vec::new();
        let mut any_locked = false;
        let mut refused = None;

        let read = apart::asks(
            &file,
            &path,
            password.as_ref(),
            What::List,
            &stop,
            &mut |told| match told {
                Told::Kind(kind) => {
                    post.send(Message::ScanMeta(
                        scan_id,
                        ArchiveMeta {
                            kind,
                            archive_bytes,
                            free_bytes,
                        },
                    ));
                }

                Told::Listed(entries) => {
                    let batch: Vec<Listed> = entries.into_iter().map(Listed::from).collect();

                    for entry in &batch {
                        any_locked |= entry.is_locked;

                        if photo_candidates.len() < 4
                            && entry.sort == vde_packing::Sort::File
                            && !entry.is_locked
                            && is_photo_previewable(&entry.name.to_string_lossy())
                        {
                            photo_candidates.push(entry.name.clone());
                        }
                    }

                    post.send(Message::ScanBatch(scan_id, batch));
                }

                Told::Refused(refusal) => refused = Some(refusal),
                Told::Held(..) => {}
            },
        );

        if stop.load(Ordering::Relaxed) {
            return;
        }

        let outcome = match (refused, read) {
            (Some(refusal), _) => outcome_of(refusal, &path),

            (None, Ok(())) => {
                let thumbs = if !photo_candidates.is_empty() && !any_locked {
                    load_card_thumbs(&path, &photo_candidates, password.as_ref(), &stop)
                } else {
                    Vec::new()
                };

                ScanOutcome::Done { thumbs }
            }

            (None, Err(vde_apart::Error::CalledOff)) => return,

            (
                None,
                Err(
                    vde_apart::Error::Broke { .. }
                    | vde_apart::Error::Silent
                    | vde_apart::Error::TooMuch { .. }
                    | vde_apart::Error::NotRead,
                ),
            ) => ScanOutcome::Damaged,

            (None, Err(error)) => ScanOutcome::Failed(Arc::new(error.into())),
        };

        post.send(Message::ScanFinished(scan_id, outcome));
    });
}

pub fn load_preview(
    preview_id: u64,
    archive: PathBuf,
    entry: PathBuf,
    password: Option<Secret>,
    stop: Arc<AtomicBool>,
    post: Post<Message>,
) {
    thread::spawn(move || {
        let name = entry.to_string_lossy().into_owned();
        let bytes_of = |most| {
            apart::entries(
                &archive,
                slice::from_ref(&entry),
                password.as_ref(),
                &stop,
                most,
                most,
            )
            .pop()
            .map(|(_, bytes)| bytes)
        };

        let content = if is_photo_previewable(&name) {
            bytes_of(PREVIEW_IMAGE_MAX)
                .and_then(|bytes| vde_picture::made_small(&bytes, PREVIEW_SIDE).ok())
                .map(|small| PreviewContent::Image(Picture::from(small.pixels)))
        } else if is_text_previewable(&name) {
            bytes_of(PREVIEW_TEXT_MAX)
                .map(|bytes| PreviewContent::Text(String::from_utf8_lossy(&bytes).into_owned()))
        } else {
            None
        };

        if !stop.load(Ordering::Relaxed) {
            post.send(Message::PreviewLoaded(
                preview_id,
                content.unwrap_or(PreviewContent::Unavailable),
            ));
        }
    });
}

pub fn arrange(id: u64, arranging: Arranging, stop: Arc<AtomicBool>, post: Post<Message>) {
    thread::spawn(move || {
        if let Some(rows) = arranging.rows(&stop) {
            post.send(Message::Arranged(id, rows));
        }
    });
}

pub fn probe_sources(sources: Vec<PathBuf>, post: Post<Message>) {
    thread::spawn(move || {
        let mut files = 0_u64;
        let mut bytes = 0_u64;
        let mut media = 0_u64;
        let mut stack = sources;

        while let Some(path) = stack.pop() {
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };

            if meta.is_dir() {
                if let Ok(entries) = fs::read_dir(&path) {
                    for entry in entries.flatten() {
                        stack.push(entry.path());
                    }
                }
            } else if meta.is_file() {
                files += 1;
                bytes = bytes.saturating_add(meta.len());

                if matches!(
                    classify_file(&name_of(&path)),
                    FileKind::Photo | FileKind::Film | FileKind::Archive
                ) {
                    media += 1;
                }
            }
        }

        let mostly_media = files > 0 && media * 2 >= files;

        post.send(Message::SourcesProbed(SourceProbe {
            files,
            bytes,
            mostly_media,
        }));
    });
}

pub fn load_icons(dress: Dress, post: Post<Message>) {
    thread::spawn(move || {
        let pick = |names: &[&str], size: u32| -> Option<Picture> {
            names.iter().find_map(|name| icon_of(name, &dress, size))
        };
        let by_kind = [
            (FileKind::Folder, pick(&["folder", "inode-directory"], 20)),
            (
                FileKind::Photo,
                pick(&["image-x-generic", "image-jpeg", "image-png"], 20),
            ),
            (FileKind::Film, pick(&["video-x-generic", "video-mp4"], 20)),
            (
                FileKind::Music,
                pick(&["audio-x-generic", "audio-mpeg"], 20),
            ),
            (
                FileKind::Document,
                pick(
                    &["application-pdf", "x-office-document", "text-x-generic"],
                    20,
                ),
            ),
            (
                FileKind::Code,
                pick(&["text-x-script", "text-x-generic"], 20),
            ),
            (
                FileKind::Archive,
                pick(&["application-zip", "package-x-generic"], 20),
            ),
            (
                FileKind::Program,
                pick(&["application-x-executable", "text-x-script"], 20),
            ),
            (FileKind::Other, pick(&["text-x-generic", "unknown"], 20)),
        ]
        .into_iter()
        .filter_map(|(kind, picture)| Some((kind, picture?)))
        .collect();

        let icons = Icons {
            archive_large: pick(
                &[
                    "application-zip",
                    "package-x-generic",
                    "application-x-archive",
                ],
                48,
            ),
            archive_small: pick(
                &[
                    "application-zip",
                    "package-x-generic",
                    "application-x-archive",
                ],
                32,
            ),
            folder_large: pick(&["folder-download", "folder", "inode-directory"], 24),
            folder_small: pick(&["folder", "inode-directory"], 16),
            by_kind,
        };

        post.send(Message::IconsLoaded(Box::new(icons)));
    });
}

pub(super) fn load_card_thumbs(
    path: &Path,
    candidates: &[PathBuf],
    password: Option<&Secret>,
    stop: &AtomicBool,
) -> Vec<(PathBuf, Picture)> {
    apart::entries(
        path,
        candidates,
        password,
        stop,
        THUMB_MAX_FILE,
        THUMB_MAX_TOTAL,
    )
    .into_iter()
    .filter_map(|(entry_path, bytes)| {
        let small = vde_picture::made_small(&bytes, THUMB_SIDE).ok()?;

        Some((entry_path, Picture::from(small.pixels)))
    })
    .collect()
}

fn outcome_of(refusal: Refusal, path: &Path) -> ScanOutcome {
    let path = path.to_path_buf();
    let failed = |error: PackingError| ScanOutcome::Failed(Arc::new(error.into()));

    match refusal {
        Refusal::LockedNames => ScanOutcome::LockedNamesHidden,
        Refusal::WrongPassword => ScanOutcome::WrongPassword,
        Refusal::Damaged => ScanOutcome::Damaged,
        Refusal::UnsafeNames => ScanOutcome::UnsafeNames,
        Refusal::Rar => ScanOutcome::Rar,
        Refusal::NotAnArchive => ScanOutcome::NotAnArchive,
        Refusal::UnknownMethod => ScanOutcome::UnknownMethod,
        Refusal::TooMany { most } => failed(PackingError::TooMany { path, most }),
        Refusal::TooMuchMemory => failed(PackingError::TooMuchMemory { path }),

        Refusal::Unreadable { errno } => failed(PackingError::Read {
            path,
            source: io::Error::from_raw_os_error(errno),
        }),
    }
}
