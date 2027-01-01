use std::{
    cell::RefCell,
    ffi::{OsStr, OsString},
    fs::File,
    io::{self, Seek},
    ops::ControlFlow,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};
use vde_apart::{Reader, Tells};
use vde_core::Secret;
use vde_packing::{
    Error as PackingError, Kind, Limits, Listed, Reading, Sort, Watching, list_apart, list_each_in,
    parts_of, read_entries_in,
};
use zeroize::Zeroizing;

use super::reading::{FIRST_BATCH, NEXT_BATCH};

pub static ARCHIVES: Reader = Reader {
    asked: "--reads-archives",
    prepares: knows_the_time_zone,
    reads: reads_an_archive,
    patience: Duration::from_secs(600),
    seconds_of_work: 3600,
    most_told: 1 << 30,
};

#[derive(Deserialize, Serialize)]
struct Asked<'a> {
    path: OsString,
    #[serde(borrow)]
    password: Option<&'a str>,
    what: What,
}

#[derive(Deserialize, Serialize)]
pub(super) enum What {
    List,
    Entries {
        names: Vec<OsString>,
        most_per_file: u64,
        most_total: u64,
    },
}

#[derive(Deserialize, Serialize)]
pub(super) enum Told {
    Kind(Kind),
    Listed(Vec<Entry>),
    Held(OsString, Vec<u8>),
    Refused(Refusal),
}

#[derive(Deserialize, Serialize)]
pub(super) struct Entry {
    name: OsString,
    size: u64,
    packed_size: Option<u64>,
    changed: Option<i64>,
    sort: Sort,
    runs: bool,
    is_locked: bool,
}

#[derive(Debug, PartialEq, Eq, Deserialize, Serialize)]
pub(super) enum Refusal {
    LockedNames,
    WrongPassword,
    Damaged,
    UnsafeNames,
    Rar,
    NotAnArchive,
    UnknownMethod,
    TooMany { most: u64 },
    TooMuchMemory,
    Unreadable { errno: i32 },
}

struct Stopping<'a>(&'a AtomicBool);

impl Watching for Stopping<'_> {
    fn expect(&self, _: u64) {}

    fn advance(&self, _: u64) {}

    fn at(&self, _: &OsStr) {}

    fn is_stopped(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

impl From<Listed> for Entry {
    fn from(listed: Listed) -> Self {
        Self {
            name: listed.name.into_os_string(),
            size: listed.size,
            packed_size: listed.packed_size,
            changed: listed.changed,
            sort: listed.sort,
            runs: listed.runs,
            is_locked: listed.is_locked,
        }
    }
}

impl From<Entry> for Listed {
    fn from(entry: Entry) -> Self {
        Self {
            name: PathBuf::from(entry.name),
            size: entry.size,
            packed_size: entry.packed_size,
            changed: entry.changed,
            sort: entry.sort,
            runs: entry.runs,
            is_locked: entry.is_locked,
        }
    }
}

impl Refusal {
    fn of(error: &PackingError) -> Option<Self> {
        Some(match error {
            PackingError::Stopped => return None,
            PackingError::NeedsPassword { .. } => Self::LockedNames,
            PackingError::WrongPassword { .. } => Self::WrongPassword,
            PackingError::Rar { .. } => Self::Rar,

            PackingError::NotAnArchive { .. } | PackingError::HoldsFiles { .. } => {
                Self::NotAnArchive
            }

            PackingError::UnsafeName { .. } => Self::UnsafeNames,
            PackingError::UnknownMethod { .. } => Self::UnknownMethod,
            &PackingError::TooMany { most, .. } => Self::TooMany { most },
            PackingError::TooMuchMemory { .. } => Self::TooMuchMemory,

            PackingError::Read { source, .. } => Self::Unreadable {
                errno: source.raw_os_error().unwrap_or_default(),
            },

            _ => Self::Damaged,
        })
    }
}

pub(super) fn asks(
    file: &File,
    path: &Path,
    password: Option<&Secret>,
    what: What,
    stop: &AtomicBool,
    heard: &mut dyn FnMut(Told),
) -> Result<(), vde_apart::Error> {
    if parts_of(path).len() > 1 {
        if let What::List = what {
            lists_the_parts(path, password, stop, heard);
        }

        return Ok(());
    }

    let asked = Asked {
        path: path.as_os_str().to_owned(),
        password: password.map(Secret::reveal),
        what,
    };
    let unsaid = |source| vde_apart::Error::NotAnswered {
        source: io::Error::other(source),
    };

    let size = postcard::experimental::serialized_size(&asked).map_err(unsaid)?;
    let mut said = Zeroizing::new(vec![0; size]);

    postcard::to_slice(&asked, &mut said).map_err(unsaid)?;

    let mut is_garbled = false;

    vde_apart::read(
        &ARCHIVES,
        file,
        &said,
        &|| stop.load(Ordering::Relaxed),
        &mut |part| match postcard::from_bytes(part) {
            Ok(told) => {
                heard(told);
                ControlFlow::Continue(())
            }

            Err(_) => {
                is_garbled = true;
                ControlFlow::Break(())
            }
        },
    )?;

    if is_garbled {
        Err(vde_apart::Error::NotRead)
    } else {
        Ok(())
    }
}

fn lists_the_parts(
    path: &Path,
    password: Option<&Secret>,
    stop: &AtomicBool,
    heard: &mut dyn FnMut(Told),
) {
    let watching = Stopping(stop);
    let reading = Reading {
        password,
        watching: &watching,
        ..Reading::default()
    };
    let heard = RefCell::new(heard);
    let mut batch = Vec::with_capacity(FIRST_BATCH);

    let listed = list_apart(
        path,
        &reading,
        &mut |kind| heard.borrow_mut()(Told::Kind(kind)),
        &mut |entry| {
            batch.push(Entry::from(entry));

            if batch.len() == NEXT_BATCH {
                heard.borrow_mut()(Told::Listed(std::mem::take(&mut batch)));
            }

            true
        },
    );

    if !batch.is_empty() {
        heard.borrow_mut()(Told::Listed(batch));
    }

    if let Some(refusal) = listed.err().as_ref().and_then(Refusal::of) {
        heard.borrow_mut()(Told::Refused(refusal));
    }
}

pub(super) fn entries(
    path: &Path,
    names: &[PathBuf],
    password: Option<&Secret>,
    stop: &AtomicBool,
    most_per_file: u64,
    most_total: u64,
) -> Vec<(PathBuf, Vec<u8>)> {
    let mut held = Vec::new();
    let Ok(file) = vde_packing::opened(path) else {
        return held;
    };
    let what = What::Entries {
        names: names
            .iter()
            .map(|name| name.as_os_str().to_owned())
            .collect(),
        most_per_file,
        most_total,
    };

    let asked = asks(&file, path, password, what, stop, &mut |told| {
        if let Told::Held(name, bytes) = told {
            held.push((PathBuf::from(name), bytes));
        }
    });

    if let Err(error) = asked {
        eprintln!(
            "vde-archive: what is inside {} is not shown: {error}",
            path.display()
        );
    }

    held
}

fn knows_the_time_zone() {
    TimeZone::system();
}

fn reads_an_archive(mut file: File, said: &[u8], tells: &mut Tells<'_>) -> io::Result<()> {
    let asked: Asked = postcard::from_bytes(said).map_err(io::Error::other)?;
    let path = PathBuf::from(asked.path);
    let password = asked.password.map(Secret::of);
    let reading = Reading {
        password: password.as_ref(),
        limits: Limits::default(),
        ..Reading::default()
    };
    let mut tell = |told: &Told| tells(&postcard::to_stdvec(told).map_err(io::Error::other)?);

    file.rewind()?;

    let refused = match asked.what {
        What::List => listed(file, &path, &reading, &mut tell)?,

        What::Entries {
            names,
            most_per_file,
            most_total,
        } => {
            let wanted = |entry: &Path| names.iter().any(|name| entry == Path::new(name));
            let read = read_entries_in(file, &path, &wanted, &reading, most_per_file, most_total);

            match read {
                Ok(held) => {
                    for (name, bytes) in held {
                        tell(&Told::Held(name.into_os_string(), bytes))?;
                    }

                    None
                }

                Err(error) => Refusal::of(&error),
            }
        }
    };

    match refused {
        Some(refusal) => tell(&Told::Refused(refusal)),
        None => Ok(()),
    }
}

fn listed(
    mut file: File,
    path: &Path,
    reading: &Reading,
    tell: &mut dyn FnMut(&Told) -> io::Result<()>,
) -> io::Result<Option<Refusal>> {
    let Some(kind) = Kind::of_the_file(&mut file)? else {
        return Ok(Some(Refusal::NotAnArchive));
    };

    tell(&Told::Kind(kind))?;

    let mut batch = Vec::with_capacity(FIRST_BATCH);
    let mut most = FIRST_BATCH;
    let mut untold = None;

    let listed = list_each_in(file, path, reading, &mut |entry| {
        batch.push(Entry::from(entry));

        if batch.len() >= most {
            most = NEXT_BATCH;
            untold = tell(&Told::Listed(std::mem::take(&mut batch))).err();
        }

        untold.is_none()
    });

    if let Some(error) = untold {
        return Err(error);
    }

    if !batch.is_empty() {
        tell(&Told::Listed(batch))?;
    }

    Ok(listed.err().as_ref().and_then(Refusal::of))
}

#[cfg(test)]
mod tests {
    use std::{env, fs, fs::File, path::Path, process};

    use vde_core::Secret;
    use vde_packing::{Format, Level, Packing, Unwatched, pack_with};

    use super::{ARCHIVES, Asked, Refusal, Told, What};

    fn packed(goods: &Path, to: &Path, format: Format, password: Option<&str>) {
        let secret = password.map(|password| Secret::new(password.to_owned()));
        let packing = Packing {
            format,
            level: Level::Normal,
            password: secret.as_ref(),
            owner: None,
            watching: &Unwatched,
            ..Packing::default()
        };

        pack_with(&[goods.to_path_buf()], to, &packing).unwrap();
    }

    fn told(file: File, path: &Path, password: Option<&str>, what: What) -> Vec<Told> {
        let asked = Asked {
            path: path.as_os_str().to_owned(),
            password,
            what,
        };

        vde_apart::read_shut_in(&ARCHIVES, file, &postcard::to_stdvec(&asked).unwrap())
            .unwrap()
            .iter()
            .map(|part| postcard::from_bytes(part).unwrap())
            .collect()
    }

    fn inside(told: &[Told]) -> (Vec<String>, Vec<String>, Vec<&Refusal>) {
        let mut listed = Vec::new();
        let mut held = Vec::new();
        let mut refused = Vec::new();

        for one in told {
            match one {
                Told::Listed(entries) => listed.extend(
                    entries
                        .iter()
                        .map(|entry| entry.name.to_string_lossy().into_owned()),
                ),
                Told::Held(_, bytes) => held.push(String::from_utf8_lossy(bytes).into_owned()),
                Told::Refused(refusal) => refused.push(refusal),
                Told::Kind(_) => {}
            }
        }

        listed.sort();
        (listed, held, refused)
    }

    #[test]
    fn every_kind_of_archive_is_listed_and_opened_by_who_may_open_nothing() {
        let folder = env::temp_dir().join(format!("vde-archive-apart-{}", process::id()));
        let goods = folder.join("goods");

        fs::create_dir_all(&goods).unwrap();
        fs::write(goods.join("letter.txt"), "hello").unwrap();

        for (format, password) in [
            (Format::Zip, None),
            (Format::Zip, Some("word")),
            (Format::SevenZip, None),
            (Format::SevenZip, Some("word")),
            (Format::TarGzip, None),
            (Format::TarXz, None),
        ] {
            let path = folder.join(format!("{format:?}-{}", password.unwrap_or("open")));

            packed(&goods, &path, format, password);

            let listed = told(File::open(&path).unwrap(), &path, password, What::List);
            let entries = What::Entries {
                names: vec!["goods/letter.txt".into()],
                most_per_file: 64,
                most_total: 64,
            };
            let held = told(File::open(&path).unwrap(), &path, password, entries);
            let (names, _, refused) = inside(&listed);

            assert!(refused.is_empty(), "{format:?} {password:?}");
            assert!(matches!(listed[0], Told::Kind(_)), "{format:?}");
            assert!(
                names.contains(&"goods/letter.txt".to_owned()),
                "{format:?} {names:?}"
            );
            assert_eq!(inside(&held).1, ["hello"], "{format:?} {password:?}");
        }

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn what_is_no_archive_or_needs_another_password_is_told_as_such() {
        let folder = env::temp_dir().join(format!("vde-archive-refused-{}", process::id()));
        let goods = folder.join("goods");
        let (plain, locked) = (folder.join("plain"), folder.join("locked"));

        fs::create_dir_all(&goods).unwrap();
        fs::write(goods.join("letter.txt"), "hello").unwrap();
        fs::write(&plain, "no archive at all").unwrap();
        packed(&goods, &locked, Format::SevenZip, Some("word"));

        let refused = |path: &Path, password| {
            let told = told(File::open(path).unwrap(), path, password, What::List);

            inside(&told)
                .2
                .into_iter()
                .map(|one| format!("{one:?}"))
                .collect::<Vec<_>>()
        };

        assert_eq!(refused(&plain, None), ["NotAnArchive"]);
        assert_eq!(refused(&locked, None), ["LockedNames"]);
        assert_eq!(refused(&locked, Some("other")), ["WrongPassword"]);

        fs::remove_dir_all(folder).unwrap();
    }
}
