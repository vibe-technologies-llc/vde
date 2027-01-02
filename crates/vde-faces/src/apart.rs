use std::{
    fs::File,
    io::{self, Read},
    ops::ControlFlow,
    path::{Path, PathBuf},
    process::ExitCode,
    time::Duration,
};

use serde::{Deserialize, Serialize};
use vde_apart::{Reader, Tells};
use vde_packing::{Limits, Reading, Unwatched, read_entries_in};

use crate::{
    error::{Error, Result, UnsupportedFormat},
    read::{Face, MAX_FONT_BYTES, read_font_bytes},
};

const ASKED: &str = "--reads-fonts";
pub const MAX_ARCHIVE_TOTAL_BYTES: u64 = 128 << 20;
pub const MAX_ARCHIVE_ENTRIES: usize = 512;
pub(crate) const MAX_TOLD_BYTES: u64 = 256 << 20;
const TELL_CHUNK_BYTES: usize = 16 << 20;

static FONT_READER: Reader = Reader {
    asked: ASKED,
    prepares: || {},
    reads: reads_input,
    patience: Duration::from_secs(30),
    seconds_of_work: 30,
    most_told: MAX_TOLD_BYTES,
};

#[derive(Debug, Deserialize, Serialize)]
struct Request {
    name: String,
    language: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum BrokenReason {
    UnsupportedFormat(UnsupportedFormat),
    FileTooLarge { size: u64, max: u64 },
    OverlappingTables,
    TooManyFaces { count: u32, max: u32 },
    NoFamilyName,
    NotAFont,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub enum InspectedEntry {
    Valid {
        file_name: String,
        bytes: Vec<u8>,
        faces: Vec<Face>,
    },
    Broken {
        file_name: String,
        reason: BrokenReason,
    },
}

#[derive(Debug, Deserialize, Serialize)]
enum Response {
    Entries(Vec<InspectedEntry>),
    NoFontsInArchive,
    ArchiveTooLarge { max: u64 },
    TooManyArchiveEntries { count: usize, max: usize },
    ArchiveFailed,
}

pub fn reads_apart() -> Option<ExitCode> {
    vde_apart::serves(&[&FONT_READER])
}

pub fn inspect_path(
    path: &Path,
    language: &str,
    is_called_off: &dyn Fn() -> bool,
) -> Result<Vec<InspectedEntry>> {
    let file = File::open(path).map_err(|source| Error::Read {
        path: path.to_path_buf(),
        source,
    })?;
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("font")
        .to_owned();
    let request = postcard::to_stdvec(&Request {
        name,
        language: language.to_owned(),
    })
    .map_err(|_| Error::NotAFont {
        path: path.to_path_buf(),
    })?;

    let mut payload = Vec::new();

    vde_apart::read(&FONT_READER, &file, &request, is_called_off, &mut |part| {
        payload.extend_from_slice(part);
        ControlFlow::Continue(())
    })
    .map_err(|source| {
        if matches!(source, vde_apart::Error::CalledOff) {
            Error::Stopped
        } else {
            Error::Apart {
                path: path.to_path_buf(),
                source: Box::new(source),
            }
        }
    })?;

    decode_response(&payload, path)
}

pub fn inspect_shut_in(
    bytes: &[u8],
    file_name: &str,
    language: &str,
) -> Result<Vec<InspectedEntry>> {
    let path = PathBuf::from(file_name);
    let file = vde_apart::held(bytes).map_err(|source| Error::Read {
        path: path.clone(),
        source,
    })?;
    let request = postcard::to_stdvec(&Request {
        name: file_name.to_owned(),
        language: language.to_owned(),
    })
    .map_err(|_| Error::NotAFont { path: path.clone() })?;

    let parts =
        vde_apart::read_shut_in(&FONT_READER, file, &request).map_err(|source| Error::Apart {
            path: path.clone(),
            source: Box::new(source),
        })?;
    let payload: Vec<u8> = parts.into_iter().flatten().collect();

    decode_response(&payload, &path)
}

fn decode_response(payload: &[u8], path: &Path) -> Result<Vec<InspectedEntry>> {
    let response: Response = postcard::from_bytes(payload).map_err(|_| Error::NotAFont {
        path: path.to_path_buf(),
    })?;

    match response {
        Response::Entries(entries) => Ok(entries),
        Response::NoFontsInArchive => Err(Error::NoFontsInArchive {
            path: path.to_path_buf(),
        }),
        Response::ArchiveTooLarge { max } => Err(Error::ArchiveTooLarge {
            path: path.to_path_buf(),
            max,
        }),
        Response::TooManyArchiveEntries { count, max } => Err(Error::TooManyArchiveEntries {
            path: path.to_path_buf(),
            count,
            max,
        }),
        Response::ArchiveFailed => Err(Error::NotAFont {
            path: path.to_path_buf(),
        }),
    }
}

fn reads_input(mut file: File, said: &[u8], tells: &mut Tells<'_>) -> io::Result<()> {
    let request: Request = postcard::from_bytes(said).map_err(io::Error::other)?;
    let is_zip = request.name.to_ascii_lowercase().ends_with(".zip");

    let response = if is_zip {
        read_zip_fonts(file, &request.name, &request.language)
    } else {
        let mut bytes = Vec::new();
        let mut limited = file.by_ref().take(MAX_FONT_BYTES + 1);

        limited.read_to_end(&mut bytes)?;

        let entry = inspect_single_bytes(&request.name, bytes, &request.language);

        Response::Entries(vec![entry])
    };

    let encoded = postcard::to_stdvec(&response).map_err(io::Error::other)?;

    if encoded.len() as u64 > MAX_TOLD_BYTES {
        let fallback = postcard::to_stdvec(&Response::ArchiveTooLarge {
            max: MAX_ARCHIVE_TOTAL_BYTES,
        })
        .map_err(io::Error::other)?;

        return tells(&fallback);
    }

    for chunk in encoded.chunks(TELL_CHUNK_BYTES) {
        tells(chunk)?;
    }

    Ok(())
}

fn read_zip_fonts(file: File, archive_name: &str, language: &str) -> Response {
    let reading = Reading {
        owner: None,
        password: None,
        limits: Limits::default(),
        watching: &Unwatched,
    };
    let wanted = |entry_path: &Path| is_candidate_archive_entry(entry_path);

    let entries = match read_entries_in(
        file,
        Path::new(archive_name),
        &wanted,
        &reading,
        MAX_FONT_BYTES,
        MAX_ARCHIVE_TOTAL_BYTES,
    ) {
        Ok(entries) => entries,

        Err(vde_packing::Error::TooMany { .. } | vde_packing::Error::TooMuchMemory { .. }) => {
            return Response::ArchiveTooLarge {
                max: MAX_ARCHIVE_TOTAL_BYTES,
            };
        }

        Err(_) => return Response::ArchiveFailed,
    };

    if entries.is_empty() {
        return Response::NoFontsInArchive;
    }

    if entries.len() > MAX_ARCHIVE_ENTRIES {
        return Response::TooManyArchiveEntries {
            count: entries.len(),
            max: MAX_ARCHIVE_ENTRIES,
        };
    }

    let mut inspected = Vec::with_capacity(entries.len());

    for (entry_path, bytes) in entries {
        let file_name = entry_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("font")
            .to_owned();

        inspected.push(inspect_single_bytes(&file_name, bytes, language));
    }

    Response::Entries(inspected)
}

fn is_candidate_archive_entry(path: &Path) -> bool {
    let path_str = path.to_string_lossy();

    if path_str.contains("__MACOSX") {
        return false;
    }

    let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };

    if file_name.starts_with('.') {
        return false;
    }

    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            ["ttf", "otf", "ttc", "otc", "woff", "woff2"]
                .iter()
                .any(|known| ext.eq_ignore_ascii_case(known))
        })
}

fn inspect_single_bytes(file_name: &str, bytes: Vec<u8>, language: &str) -> InspectedEntry {
    match read_font_bytes(&bytes, Path::new(file_name), language) {
        Ok(faces) => InspectedEntry::Valid {
            file_name: file_name.to_owned(),
            bytes,
            faces,
        },
        Err(error) => InspectedEntry::Broken {
            file_name: file_name.to_owned(),
            reason: broken_reason_from(error),
        },
    }
}

fn broken_reason_from(error: Error) -> BrokenReason {
    match error {
        Error::UnsupportedFormat { format, .. } => BrokenReason::UnsupportedFormat(format),
        Error::FileTooLarge { size, max, .. } => BrokenReason::FileTooLarge { size, max },
        Error::OverlappingTables { .. } => BrokenReason::OverlappingTables,
        Error::TooManyFaces { count, max, .. } => BrokenReason::TooManyFaces { count, max },
        Error::NoFamilyName { .. } => BrokenReason::NoFamilyName,
        _ => BrokenReason::NotAFont,
    }
}
