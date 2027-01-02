use std::{
    collections::HashSet,
    fs::{self},
    io,
    path::{Path, PathBuf},
    slice,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

use jiff::Timestamp;
use vde_core::{Picture, Secret};
use vde_packing::{Error as PackingError, Kind, Listed};
use vde_programs::{Kinds, Mimes, RecentFiles};
use vde_toolkit::Post;
use vde_work::name_of;

use super::{
    ArchiveMeta, PreviewContent, Recent, ScanOutcome,
    apart::{self, Refusal, Told, What},
};
use crate::{
    app::Message,
    error::Failure,
    tree::{Arranging, Kinded, is_photo_previewable, is_text_previewable},
};

pub(super) const FIRST_BATCH: usize = 200;
pub(super) const NEXT_BATCH: usize = 2_000;
const PREVIEW_IMAGE_MAX: u64 = 16 << 20;
const PREVIEW_TEXT_MAX: u64 = 128 << 10;
const PREVIEW_SIDE: u32 = 520;

#[derive(Default)]
pub(super) struct KnownKinds(HashSet<Arc<str>>);

impl KnownKinds {
    pub(super) fn of(&mut self, listed: Listed, mimes: &Mimes) -> Kinded {
        const ANYTHING: &str = "application/octet-stream";

        let name = listed.name.file_name().unwrap_or_default();
        let kind = mimes.of_a_name(&name.to_string_lossy()).unwrap_or(ANYTHING);

        if let Some(known) = self.0.get(kind) {
            return (listed, Arc::clone(known));
        }

        let kind: Arc<str> = Arc::from(kind);

        self.0.insert(Arc::clone(&kind));
        (listed, kind)
    }
}

pub fn scan_archive(
    scan_id: u64,
    path: PathBuf,
    password: Option<Secret>,
    kinds: Arc<Kinds>,
    stop: Arc<AtomicBool>,
    post: Post<Message>,
) {
    thread::spawn(move || {
        let archive_bytes = fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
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
        let mut known = KnownKinds::default();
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
                        },
                    ));
                }

                Told::Listed(entries) => {
                    let batch = entries
                        .into_iter()
                        .map(|entry| known.of(entry.into(), &kinds))
                        .collect();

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

            (None, Ok(())) => ScanOutcome::Done,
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
    (stop, waits): (Arc<AtomicBool>, Duration),
    post: Post<Message>,
) {
    thread::spawn(move || {
        thread::sleep(waits);

        if stop.load(Ordering::Relaxed) {
            return;
        }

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

pub fn look_at_the_photos(
    id: u64,
    archive: PathBuf,
    photos: Vec<PathBuf>,
    password: Option<Secret>,
    stop: Arc<AtomicBool>,
    post: Post<Message>,
) {
    const AT_ONCE: usize = 8;
    const MOST_AT_ONCE: u64 = 256 << 20;
    const SIDE: u32 = 360;

    thread::spawn(move || {
        for some in photos.chunks(AT_ONCE) {
            let held = apart::entries(
                &archive,
                some,
                password.as_ref(),
                &stop,
                PREVIEW_IMAGE_MAX,
                MOST_AT_ONCE,
            );
            let seen: Vec<(PathBuf, Picture)> = held
                .into_iter()
                .take_while(|_| !stop.load(Ordering::Relaxed))
                .filter_map(|(path, bytes)| {
                    let small = vde_picture::made_small(&bytes, SIDE).ok()?;

                    Some((path, Picture::from(small.pixels)))
                })
                .collect();

            if stop.load(Ordering::Relaxed) || !post.send(Message::PhotosSeen(id, seen)) {
                return;
            }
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

pub fn look_at_sources(
    sources: Vec<PathBuf>,
    says: fn(Vec<PathBuf>, bool) -> Message,
    post: Post<Message>,
) {
    thread::spawn(move || {
        let is_one_file = matches!(sources.as_slice(), [only] if only.is_file());

        post.send(says(sources, is_one_file));
    });
}

pub fn check_password(
    (archive, entry): (PathBuf, (PathBuf, u64)),
    password: Secret,
    post: Post<Message>,
) {
    const MOST_READ: u64 = 32 << 20;

    thread::spawn(move || {
        let (entry, size) = entry;
        let most = size.clamp(1, MOST_READ);

        let held = apart::entries(
            &archive,
            slice::from_ref(&entry),
            Some(&password),
            &AtomicBool::new(false),
            most,
            most,
        );

        post.send(Message::PasswordChecked(
            archive,
            password,
            !held.is_empty(),
        ));
    });
}

pub fn remember(path: PathBuf) {
    if cfg!(test) {
        return;
    }

    thread::spawn(move || {
        if let Some(own) = vde_programs::own("vde-archive") {
            RecentFiles::remember(&[path], &own);
        }
    });
}

pub fn find_recent(kinds: Arc<Kinds>, post: Post<Message>) {
    const MOST: usize = 5;

    if cfg!(test) {
        return;
    }

    thread::spawn(move || {
        let mut opened = RecentFiles::opened();

        opened.sort_by_key(|(when, _)| std::cmp::Reverse(*when));

        let recent = opened
            .into_iter()
            .filter(|(_, path)| Kind::told_by(&name_of(path)).is_some() && path.is_file())
            .take(MOST)
            .map(|(when, path)| Recent {
                kind: kinds.of_a_name(&name_of(&path)).map(Arc::from),
                opened: Timestamp::try_from(when).ok(),
                path,
            })
            .collect();

        post.send(Message::RecentFound(recent));
    });
}

pub fn name_the_kind(kind: Arc<str>, kinds: Arc<Kinds>, post: Post<Message>) {
    thread::spawn(move || {
        let name = kinds.name_of(&kind);

        post.send(Message::KindNamed(kind, name))
    });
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
