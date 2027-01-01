use std::{
    io::{self, Read},
    path::{Path, PathBuf},
};

use sevenz_rust2::{ArchiveEntry, ArchiveReader, EntryDecision, Password};

use crate::{
    apart::Teller,
    error::{Error, Result},
    names::{Splits, placed},
    tree::{MOST_MEMORY, PIECE, Why},
    unpacking::{Listed, Reading, Sort},
    watching::Followed,
    whole::Whole,
};

const UNIX_ATTRIBUTES: u32 = 0x8000;
const KIND_OF_MODE: u32 = 0o170_000;
const RUNS: u32 = 0o111;

type Seven<'a> = ArchiveReader<Followed<'a, Whole>>;

struct About {
    sort: Sort,
    changed: Option<i64>,
    runs: bool,
}

impl About {
    fn of(entry: &ArchiveEntry) -> Self {
        const LINK_MODE: u32 = 0o120_000;
        const FOLDER_MODE: u32 = 0o040_000;
        const FILE_MODE: u32 = 0o100_000;
        const SECONDS_BEFORE_UNIX: i64 = 11_644_473_600;
        const TICKS_A_SECOND: u64 = 10_000_000;

        let mode = (entry.has_windows_attributes
            && entry.windows_attributes & UNIX_ATTRIBUTES != 0)
            .then_some(entry.windows_attributes >> 16);
        let sort = match mode.map_or(0, |mode| mode & KIND_OF_MODE) {
            _ if entry.is_directory => Sort::Folder,
            FOLDER_MODE => Sort::Folder,
            LINK_MODE => Sort::Link,
            0 | FILE_MODE => Sort::File,
            _ => Sort::Other,
        };
        let changed = entry
            .has_last_modified_date
            .then(|| u64::from(entry.last_modified_date) / TICKS_A_SECOND)
            .and_then(|seconds| i64::try_from(seconds).ok())
            .map(|seconds| seconds - SECONDS_BEFORE_UNIX);

        Self {
            sort,
            changed,
            runs: mode.is_some_and(|mode| mode & RUNS != 0),
        }
    }
}

pub(crate) fn list_each(
    path: &Path,
    file: Whole,
    reading: &Reading,
    each: &mut dyn FnMut(Listed) -> bool,
) -> Result<()> {
    let seven = opened(path, file, reading)?;
    let archive = seven.archive();

    for (at, entry) in archive.files.iter().enumerate() {
        if reading.watching.is_stopped() {
            return Err(Error::Stopped);
        }

        if entry.is_anti_item {
            continue;
        }

        let about = About::of(entry);

        let keep_going = each(Listed {
            name: PathBuf::from(&entry.name),
            size: entry.size,
            packed_size: None,
            changed: about.changed,
            sort: about.sort,
            runs: about.runs,
            is_locked: archive.is_file_encrypted(at),
        });

        if !keep_going {
            break;
        }
    }

    Ok(())
}

pub(crate) fn unpack(
    tree: &mut Teller,
    path: &Path,
    file: Whole,
    reading: &Reading,
    wanted: Option<&dyn Fn(&Path) -> bool>,
) -> Result<()> {
    let mut seven = opened(path, file, reading)?;

    let archive = seven.archive();
    let is_locked = (0..archive.files.len()).any(|at| archive.is_file_encrypted(at));

    if is_locked && reading.password.is_none() {
        return Err(Error::NeedsPassword {
            path: path.to_path_buf(),
        });
    }

    let whole = archive
        .files
        .iter()
        .filter(|entry| About::of(entry).sort == Sort::File)
        .fold(0_u64, |whole, entry| whole.saturating_add(entry.size));
    let mut failed = None;

    reading.watching.expect(whole);

    seven
        .for_each_entries_with_decision(|entry, data| {
            match unpacked(tree, path, entry, data, (reading, is_locked), wanted) {
                Ok(()) => Ok(EntryDecision::Continue),

                Err(error) => {
                    failed = Some(error);
                    Ok(EntryDecision::Stop)
                }
            }
        })
        .map_err(|source| fault(path, is_locked, source))?;

    failed.map_or(Ok(()), Err)
}

pub(crate) fn read_entries(
    path: &Path,
    file: Whole,
    wanted: &dyn Fn(&Path) -> bool,
    reading: &Reading,
    most_per_file: u64,
    most_total: u64,
) -> Result<Vec<(PathBuf, Vec<u8>)>> {
    let mut seven = opened(path, file, reading)?;

    let archive = seven.archive();
    let is_locked = (0..archive.files.len()).any(|at| archive.is_file_encrypted(at));

    if is_locked && reading.password.is_none() {
        return Err(Error::NeedsPassword {
            path: path.to_path_buf(),
        });
    }

    let mut left_total = most_total;
    let mut found = Vec::new();
    let mut failed = None;

    seven
        .for_each_entries_with_decision(|entry, data| {
            if reading.watching.is_stopped() {
                failed = Some(Error::Stopped);
                return Ok(EntryDecision::Stop);
            }

            if entry.is_anti_item || About::of(entry).sort != Sort::File {
                return Ok(EntryDecision::Continue);
            }

            let Ok(Some(place)) = placed(entry.name.as_bytes(), Splits::AtBothSlashes) else {
                return Ok(EntryDecision::Continue);
            };

            if !wanted(&place) {
                return Ok(EntryDecision::Continue);
            }

            let cap = most_per_file.min(left_total);

            if cap == 0 {
                return Ok(EntryDecision::Stop);
            }

            let mut bytes = Vec::new();

            if let Err(source) = data.take(cap).read_to_end(&mut bytes) {
                failed = Some(
                    if is_locked && source.kind() != io::ErrorKind::OutOfMemory {
                        Error::WrongPassword {
                            path: path.to_path_buf(),
                        }
                    } else {
                        Error::damaged(path, source)
                    },
                );
                return Ok(EntryDecision::Stop);
            }

            left_total = left_total.saturating_sub(bytes.len() as u64);
            found.push((place, bytes));
            Ok(if left_total == 0 {
                EntryDecision::Stop
            } else {
                EntryDecision::Continue
            })
        })
        .map_err(|source| fault(path, is_locked, source))?;

    if let Some(error) = failed {
        return Err(error);
    }

    Ok(found)
}

pub(crate) fn test(path: &Path, file: Whole, reading: &Reading) -> Result<u64> {
    let mut seven = opened(path, file, reading)?;

    let archive = seven.archive();
    let is_locked = (0..archive.files.len()).any(|at| archive.is_file_encrypted(at));

    if is_locked && reading.password.is_none() {
        return Err(Error::NeedsPassword {
            path: path.to_path_buf(),
        });
    }

    let whole = archive
        .files
        .iter()
        .filter(|entry| About::of(entry).sort == Sort::File)
        .fold(0_u64, |whole, entry| whole.saturating_add(entry.size));

    reading.watching.expect(whole);

    let mut files = 0_u64;
    let mut failed = None;
    let mut scratch = vec![0; PIECE];

    seven
        .for_each_entries_with_decision(|entry, data| {
            if reading.watching.is_stopped() {
                failed = Some(Error::Stopped);
                return Ok(EntryDecision::Stop);
            }

            if entry.is_anti_item {
                return Ok(EntryDecision::Continue);
            }

            let about = About::of(entry);
            let unsafe_name = || Error::UnsafeName {
                path: path.to_path_buf(),
                name: entry.name.clone(),
            };

            match placed(entry.name.as_bytes(), Splits::AtBothSlashes) {
                Ok(None) if about.sort == Sort::Folder => return Ok(EntryDecision::Continue),
                Ok(Some(_)) => {}

                Ok(None) | Err(_) => {
                    failed = Some(unsafe_name());
                    return Ok(EntryDecision::Stop);
                }
            }

            if matches!(about.sort, Sort::File | Sort::Link) {
                let mut source = Followed::counting(data, reading.watching);

                loop {
                    if reading.watching.is_stopped() {
                        failed = Some(Error::Stopped);
                        return Ok(EntryDecision::Stop);
                    }

                    match source.read(&mut scratch) {
                        Ok(0) => break,
                        Ok(_) => {}

                        Err(source) => {
                            failed = Some(
                                if is_locked && source.kind() != io::ErrorKind::OutOfMemory {
                                    Error::WrongPassword {
                                        path: path.to_path_buf(),
                                    }
                                } else {
                                    Error::damaged(path, source)
                                },
                            );
                            return Ok(EntryDecision::Stop);
                        }
                    }
                }

                if about.sort == Sort::File {
                    files += 1;
                }
            }

            Ok(EntryDecision::Continue)
        })
        .map_err(|source| fault(path, is_locked, source))?;

    failed.map_or(Ok(files), Err)
}

fn unpacked(
    tree: &mut Teller,
    path: &Path,
    entry: &ArchiveEntry,
    data: &mut dyn Read,
    (reading, is_locked): (&Reading, bool),
    wanted: Option<&dyn Fn(&Path) -> bool>,
) -> Result<()> {
    const LONGEST_TARGET: u64 = 4096;

    if entry.is_anti_item {
        return Ok(());
    }

    let about = About::of(entry);
    let unsafe_name = || Error::UnsafeName {
        path: path.to_path_buf(),
        name: entry.name.clone(),
    };
    let Some(place) =
        placed(entry.name.as_bytes(), Splits::AtBothSlashes).map_err(|_| unsafe_name())?
    else {
        if about.sort == Sort::Folder {
            return Ok(());
        }

        return Err(unsafe_name());
    };

    if wanted.is_some_and(|pred| !pred(&place)) {
        return Ok(());
    }

    let read_failed = |source: io::Error| {
        if is_locked && source.kind() != io::ErrorKind::OutOfMemory {
            return Error::WrongPassword {
                path: path.to_path_buf(),
            };
        }

        Error::damaged(path, source)
    };

    match about.sort {
        Sort::Folder => tree.folder(&place, about.changed),
        Sort::Other => tree.leave_out(&place, Why::Device),

        Sort::Link => {
            let mut target = Vec::new();

            data.take(LONGEST_TARGET)
                .read_to_end(&mut target)
                .map_err(read_failed)?;
            tree.link(place, target, about.changed)
        }

        Sort::File => {
            let mut source = Followed::counting(data, reading.watching);

            tree.file(&place, about.changed, about.runs, &mut source, &read_failed)
        }
    }
}

pub(crate) fn hides_its_names(file: &mut Whole) -> io::Result<bool> {
    Ok(matches!(
        ArchiveReader::new(file.again()?, Password::empty()),
        Err(sevenz_rust2::Error::PasswordRequired)
    ))
}

fn opened<'a>(path: &Path, file: Whole, reading: &Reading<'a>) -> Result<Seven<'a>> {
    let password = reading
        .password
        .map_or_else(Password::empty, |password| Password::new(password.reveal()));
    let memory = usize::try_from(MOST_MEMORY / 1024).unwrap_or(usize::MAX);
    let followed = Followed::stoppable(file, reading.watching);

    let seven = ArchiveReader::new_with_memory_limit(followed, password, memory)
        .map_err(|source| fault(path, reading.password.is_some(), source))?;

    if seven.archive().files.len() as u64 > reading.limits.most_entries {
        return Err(Error::TooMany {
            path: path.to_path_buf(),
            most: reading.limits.most_entries,
        });
    }

    Ok(seven)
}

fn fault(path: &Path, has_a_password: bool, source: sevenz_rust2::Error) -> Error {
    use sevenz_rust2::Error as Fault;

    let path = path.to_path_buf();

    match source {
        Fault::PasswordRequired => Error::NeedsPassword { path },

        Fault::MaybeBadPassword(_) | Fault::ChecksumVerificationFailed if has_a_password => {
            Error::WrongPassword { path }
        }

        Fault::UnsupportedCompressionMethod(_) | Fault::Unsupported(_) => {
            Error::UnknownMethod { path }
        }

        Fault::MaxMemLimited { .. } => Error::TooMuchMemory { path },
        source => Error::DamagedSevenZip {
            path,
            source: Box::new(source),
        },
    }
}
