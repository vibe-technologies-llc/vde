use std::{
    collections::BTreeSet,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
};

use vde_sqlite::{Database, Value};

const MOST_OF_A_NAME: usize = 4096;
const MOST_OF_A_HEADER: usize = 64 << 20;

const NAME: u32 = 1000;
const VERSION: u32 = 1001;
const RELEASE: u32 = 1002;
const EPOCH: u32 = 1003;
const DIRINDEXES: u32 = 1116;
const BASENAMES: u32 = 1117;
const DIRNAMES: u32 = 1118;

const NUMBERS: u32 = 4;
const TEXT: u32 = 6;
const TEXTS: u32 = 8;

const LONG_OF_AN_ENTRY: usize = 16;

#[derive(Debug, PartialEq, Eq)]
pub struct Owner {
    pub name: String,
    pub version: String,
}

struct Header<'a> {
    entries: &'a [u8],
    data: &'a [u8],
}

pub fn owner(database: &Database, places: &[PathBuf]) -> Option<Owner> {
    let names: BTreeSet<&str> = places
        .iter()
        .filter_map(|place| place.file_name()?.to_str())
        .collect();
    let mut files = BTreeSet::new();

    for name in names {
        let rows = database
            .rowids("Basenames_key_idx", name, MOST_OF_A_NAME)
            .ok()?;

        files.extend(rows.into_iter().filter_map(|row| file_in(database, row)));
    }

    let mut read: Option<(i64, Vec<u8>)> = None;

    files.into_iter().find_map(|(package, file)| {
        if read.as_ref().is_none_or(|(known, _)| *known != package) {
            read = Some((package, header_of(database, package)?));
        }

        let header = Header::new(&read.as_ref()?.1)?;

        places
            .iter()
            .any(|place| header.holds(file, place))
            .then(|| header.owner())?
    })
}

fn file_in(database: &Database, row: i64) -> Option<(i64, usize)> {
    let row = database.row("Basenames", row, MOST_OF_A_NAME).ok()??;

    match row.as_slice() {
        [_, Value::Number(package), Value::Number(file)] => {
            Some((*package, usize::try_from(*file).ok()?))
        }

        _ => None,
    }
}

fn header_of(database: &Database, package: i64) -> Option<Vec<u8>> {
    let row = database.row("Packages", package, MOST_OF_A_HEADER).ok()??;

    match row.into_iter().nth(1)? {
        Value::Blob(header) => Some(header),
        _ => None,
    }
}

impl<'a> Header<'a> {
    fn new(blob: &'a [u8]) -> Option<Self> {
        let entries = usize::try_from(word(blob, 0)?).ok()?;
        let data = usize::try_from(word(blob, 4)?).ok()?;
        let entries = entries.checked_mul(LONG_OF_AN_ENTRY)?;
        let rest = blob.get(8..)?;

        if entries.checked_add(data)? != rest.len() {
            return None;
        }

        let (entries, data) = rest.split_at_checked(entries)?;

        Some(Self { entries, data })
    }

    fn values(&self, tag: u32, kind: u32) -> Option<(&'a [u8], usize)> {
        let entry = self
            .entries
            .as_chunks::<LONG_OF_AN_ENTRY>()
            .0
            .iter()
            .find(|entry| word(*entry, 0) == Some(tag) && word(*entry, 4) == Some(kind))?;
        let from = usize::try_from(word(entry, 8)?).ok()?;
        let count = usize::try_from(word(entry, 12)?).ok()?;

        Some((self.data.get(from..)?, count))
    }

    fn text(&self, tag: u32, kind: u32, at: usize) -> Option<&'a [u8]> {
        let (data, count) = self.values(tag, kind)?;

        if at >= count {
            return None;
        }

        let mut texts = data.split_inclusive(|byte| *byte == 0);

        texts.nth(at)?.strip_suffix(&[0])
    }

    fn number(&self, tag: u32, at: usize) -> Option<u32> {
        let (data, count) = self.values(tag, NUMBERS)?;

        if at >= count {
            return None;
        }

        word(data, at.checked_mul(4)?)
    }

    fn holds(&self, file: usize, path: &Path) -> bool {
        let Some(name) = self.text(BASENAMES, TEXTS, file) else {
            return false;
        };
        let folder = self
            .number(DIRINDEXES, file)
            .and_then(|at| self.text(DIRNAMES, TEXTS, usize::try_from(at).ok()?));

        folder.is_some_and(|folder| {
            path.as_os_str()
                .as_bytes()
                .strip_prefix(folder)
                .is_some_and(|rest| rest == name)
        })
    }

    fn owner(&self) -> Option<Owner> {
        let told = |tag| String::from_utf8(self.text(tag, TEXT, 0)?.to_vec()).ok();
        let version = format!("{}-{}", told(VERSION)?, told(RELEASE)?);

        Some(Owner {
            name: told(NAME)?,
            version: match self.number(EPOCH, 0) {
                Some(epoch) if epoch > 0 => format!("{epoch}:{version}"),
                _ => version,
            },
        })
    }
}

fn word(bytes: &[u8], at: usize) -> Option<u32> {
    let word = bytes.get(at..at.checked_add(4)?)?;

    Some(u32::from_be_bytes(word.try_into().ok()?))
}

#[cfg(test)]
pub mod tests {
    use std::{
        collections::BTreeSet,
        fs,
        os::unix::fs::PermissionsExt,
        path::{Path, PathBuf},
        process::Command,
        time::{Duration, Instant},
    };

    use vde_sqlite::{Database, Unreadable};

    use super::{Header, Owner, header_of, owner};
    use crate::origin::Installed;

    pub const DATABASE: &[u8] = include_bytes!("../assets/rpmdb.sqlite");
    pub const LOG: &[u8] = include_bytes!("../assets/rpmdb.sqlite-wal");

    fn made(log: &[u8]) -> Database {
        Database::from_bytes(DATABASE.to_vec(), log.to_vec()).unwrap()
    }

    fn of(database: &Database, path: &str) -> Option<Owner> {
        owner(database, &[PathBuf::from(path)])
    }

    fn said(name: &str, version: &str) -> Option<Owner> {
        Some(Owner {
            name: name.to_owned(),
            version: version.to_owned(),
        })
    }

    #[test]
    fn a_file_is_of_the_package_that_has_its_whole_path() {
        let database = made(LOG);

        assert_eq!(of(&database, "/usr/bin/draw"), said("draw", "2.1-1.fc44"));
        assert_eq!(
            of(&database, "/opt/ruler/bin/draw"),
            said("ruler", "2:1.0-3.fc44")
        );
        assert_eq!(of(&database, "/usr/bin/sh"), said("shell", "5.3-3.fc44"));
        assert_eq!(of(&database, "/usr/bin/last-of-many"), said("many", "7-1"));

        for nobodys in [
            "/usr/local/bin/draw",
            "/usr/bin/nothing",
            "/usr/bin/dra",
            "/usr/bin",
            "/",
        ] {
            assert_eq!(of(&database, nobodys), None, "{nobodys}");
        }
    }

    #[test]
    fn a_name_that_fills_several_pages_of_the_index_is_found_in_all_of_them() {
        let database = made(&[]);

        let rows = database.rowids("Basenames_key_idx", "run", 4096).unwrap();

        assert_eq!(rows.len(), 60);
        assert_eq!(rows.iter().collect::<BTreeSet<_>>().len(), 60);
        assert_eq!(
            database.rowids("Basenames_key_idx", "run", 7).unwrap(),
            rows[..7]
        );

        for plug in 0..60 {
            assert_eq!(
                of(&database, &format!("/opt/plug-{plug:02}/run")),
                said(&format!("plug-{plug:02}"), &format!("1-{plug}"))
            );
        }
    }

    #[test]
    fn a_package_that_is_only_in_the_log_is_found_and_not_without_it() {
        assert_eq!(of(&made(LOG), "/usr/bin/late"), said("late", "0.9-1.fc44"));
        assert_eq!(of(&made(&[]), "/usr/bin/late"), None);
    }

    #[test]
    fn a_row_longer_than_is_asked_for_is_not_read() {
        let database = made(&[]);

        assert!(matches!(
            database.row("Packages", 1, 10),
            Err(Unreadable::TooLong { most: 10, .. })
        ));
        assert!(database.row("Packages", 1, 1 << 20).unwrap().is_some());
        assert_eq!(database.row("Packages", 9000, 1 << 20).unwrap(), None);
        assert!(matches!(
            database.rowids("Nothing_key_idx", "run", 1),
            Err(Unreadable::NoIndex { .. })
        ));
    }

    #[test]
    fn a_database_read_by_its_pages_tells_the_same_and_reads_less_than_all_of_it() {
        let folder = std::env::temp_dir().join(format!("vde-files-rpm-{}", std::process::id()));
        let path = folder.join("rpmdb.sqlite");

        fs::create_dir_all(&folder).unwrap();
        fs::write(&path, DATABASE).unwrap();
        fs::write(folder.join("rpmdb.sqlite-wal"), LOG).unwrap();

        let database = Database::open_by_pages(&path).unwrap();
        let found = of(&database, "/usr/bin/late");
        let read = database.bytes_read();

        fs::remove_dir_all(folder).unwrap();

        assert_eq!(found, said("late", "0.9-1.fc44"));
        assert!(read < DATABASE.len() as u64 / 2, "{read}");
    }

    #[test]
    fn a_database_that_is_cut_or_scribbled_over_at_any_place_gives_no_panic() {
        let asked = [
            "/usr/bin/draw",
            "/usr/bin/late",
            "/opt/plug-31/run",
            "/usr/bin/last-of-many",
        ];
        let ask = |whole: Vec<u8>, log: Vec<u8>| {
            if let Ok(database) = Database::from_bytes(whole, log) {
                for path in asked {
                    let _ = of(&database, path);
                }
            }
        };

        for long in 0..DATABASE.len() {
            ask(DATABASE[..long].to_vec(), Vec::new());
        }

        for long in (0..LOG.len()).step_by(7) {
            ask(DATABASE.to_vec(), LOG[..long].to_vec());
        }

        for at in (0..DATABASE.len()).step_by(3) {
            let mut scribbled = DATABASE.to_vec();

            scribbled[at] = scribbled[at].wrapping_add(119);
            ask(scribbled, Vec::new());
        }
    }

    #[test]
    fn a_header_that_is_cut_or_scribbled_over_names_nobody_and_gives_no_panic() {
        let whole = header_of(&made(&[]), 1).unwrap();
        let file = Path::new("/usr/bin/draw");

        assert!(Header::new(&whole).unwrap().holds(0, file));

        for long in 0..whole.len() {
            assert!(Header::new(&whole[..long]).is_none(), "{long}");
        }

        for at in 0..whole.len() {
            for change in [1, 127, 255] {
                let mut scribbled = whole.clone();

                scribbled[at] = scribbled[at].wrapping_add(change);

                if let Some(header) = Header::new(&scribbled) {
                    let _ = header.holds(0, file);
                    let _ = header.holds(usize::MAX, file);
                    let _ = header.owner();
                }
            }
        }

        for word in [0, 4, 8 + 8, 8 + 12] {
            let mut huge = whole.clone();

            huge[word..word + 4].fill(0xff);

            if let Some(header) = Header::new(&huge) {
                let _ = header.owner();
            }
        }
    }

    #[test]
    #[ignore = "asks rpm about the programs of the machine it runs on"]
    fn programs_of_this_machine_are_told_as_rpm_tells_them() {
        const ASKED: usize = 200;
        const FORMAT: &str = "%{NAME} %|EPOCH?{%{EPOCH}}:{0}| %{VERSION}-%{RELEASE}\n";

        let database = Installed::here()
            .rpms
            .into_iter()
            .find(|database| database.is_file())
            .unwrap();

        let mut programs: Vec<PathBuf> = fs::read_dir("/usr/bin")
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| {
                fs::metadata(path)
                    .is_ok_and(|one| one.is_file() && one.permissions().mode() & 0o111 != 0)
            })
            .collect();

        programs.sort();

        let step = (programs.len() / ASKED).max(1);
        let mut asked = 0;
        let mut owned = 0;
        let mut wrong = Vec::new();
        let mut longest = Duration::ZERO;
        let mut all = Duration::ZERO;
        let mut most_read = 0;

        for program in programs.iter().step_by(step).take(ASKED) {
            let rpm = Command::new("rpm")
                .env("LC_ALL", "C")
                .args(["-qf", "--qf", FORMAT])
                .arg(program)
                .output()
                .unwrap();
            let told: Vec<Owner> = String::from_utf8_lossy(&rpm.stdout)
                .lines()
                .filter(|_| rpm.status.success())
                .filter_map(|line| {
                    let mut words = line.split(' ');

                    let (name, epoch, version) = (words.next()?, words.next()?, words.next()?);

                    said(
                        name,
                        &match epoch {
                            "0" => version.to_owned(),
                            _ => format!("{epoch}:{version}"),
                        },
                    )
                })
                .collect();

            let began = Instant::now();
            let opened = Database::open_by_pages(&database).unwrap();
            let places: Vec<PathBuf> = [Some(program.clone()), fs::canonicalize(program).ok()]
                .into_iter()
                .flatten()
                .collect();

            let found = owner(&opened, &places);
            let took = began.elapsed();

            asked += 1;
            owned += usize::from(found.is_some());
            longest = longest.max(took);
            all += took;
            most_read = most_read.max(opened.bytes_read());

            let agrees = match &found {
                Some(found) => told.contains(found),
                None => told.is_empty(),
            };

            if !agrees {
                wrong.push(format!("{}: {found:?}, rpm {told:?}", program.display()));
            }
        }

        let bash = Instant::now();
        let opened = Database::open_by_pages(&database).unwrap();
        let found = owner(&opened, &[PathBuf::from("/usr/bin/bash")]);

        println!(
            "{asked} programs, {owned} owned, {all:?} in all, {longest:?} at most, {most_read} bytes read at most"
        );
        println!(
            "bash: {found:?} in {:?}, {} bytes read",
            bash.elapsed(),
            opened.bytes_read()
        );

        assert_eq!(asked, ASKED);
        assert_eq!(wrong, Vec::<String>::new());
    }
}
