use std::{
    cmp::{Ordering, Reverse},
    collections::{BTreeMap, HashMap, HashSet},
    env,
    ffi::{OsStr, OsString},
    fs::{self, Metadata},
    io,
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
    sync::mpsc::{Sender, channel},
    thread,
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use rustix::{
    fs::{Access, access},
    io::Errno,
};
use serde::{Deserialize, Serialize};
use vde_config::{Files, Sorted};
use vde_programs::{FOLDER, Mimes};

use crate::{
    about::{Names, made_at},
    bin::{self, About, Bin, Lies},
    copying::is_a_part,
    error::{Error, Result},
    mounts::Mounts,
    said,
    sought::Sought,
    words,
};

pub const UNKNOWN: &str = "application/octet-stream";

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Entry {
    pub name: OsString,
    pub shown: String,
    pub kind: String,
    pub size: u64,
    pub changed: i64,
    pub created: Option<i64>,
    pub mode: u32,
    pub owner: u32,
    pub is_folder: bool,
    pub is_hidden: bool,
    pub is_link: bool,
    pub is_broken: bool,
    sorted_as: Vec<Part>,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
enum Part {
    Dot,
    Number(u128, usize),
    Words(String),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum WriteAccess {
    #[default]
    Allowed,
    ReadOnly,
    Denied,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Folder {
    #[serde(with = "said::path")]
    pub path: PathBuf,
    pub entries: Vec<Entry>,
    pub kinds: HashMap<String, String>,
    pub owners: Names,
    pub space: Option<Space>,
    #[serde(with = "said::maybe_path")]
    pub bin: Option<PathBuf>,
    pub is_far_away: bool,
    pub changed: i64,
    pub owner: Option<u32>,
    pub write_access: WriteAccess,
    #[serde(skip)]
    pub gathered_from: Vec<PathBuf>,
}

#[derive(Clone, Copy, Debug)]
struct Patience {
    with_silence: Duration,
    with_all: Duration,
}

struct Thrown {
    name: OsString,
    about: Option<Metadata>,
    is_link: bool,
    note: Option<About>,
}

enum Heard {
    Bin(Lies),
    Holds(PathBuf, Box<Thrown>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Space {
    pub free: u64,
    pub whole: u64,
}

impl Entry {
    pub fn new(name: OsString, about: Option<&Metadata>, is_link: bool, mimes: &Mimes) -> Self {
        const EXECUTABLE: u32 = 0o111;

        let shown = name.to_string_lossy().into_owned();
        let is_folder = about.is_some_and(Metadata::is_dir);
        let can_be_run = about.is_some_and(|about| about.permissions().mode() & EXECUTABLE != 0);

        let kind = if is_folder {
            FOLDER
        } else {
            mimes.of_a_name(&shown).unwrap_or(if can_be_run {
                "application/x-executable"
            } else {
                UNKNOWN
            })
        };

        Self {
            kind: kind.to_owned(),
            size: about.map_or(0, Metadata::len),
            changed: about.map_or(0, Metadata::mtime),
            created: about.and_then(made_at),
            mode: about.map_or(0, |about| about.permissions().mode() & 0o7777),
            owner: about.map_or(0, Metadata::uid),
            is_folder,
            is_hidden: shown.starts_with('.') || shown.ends_with('~'),
            is_link,
            is_broken: about.is_none(),
            sorted_as: parts_of(&shown),
            shown,
            name,
        }
    }

    pub(crate) fn unasked(name: OsString, mimes: &Mimes) -> Self {
        Self {
            kind: FOLDER.to_owned(),
            is_folder: true,
            is_broken: false,
            ..Self::new(name, None, false, mimes)
        }
    }

    fn unasked_link(name: OsString, mimes: &Mimes) -> Self {
        let mut link = Self {
            is_broken: false,
            ..Self::new(name, None, true, mimes)
        };

        if link.kind == UNKNOWN {
            FOLDER.clone_into(&mut link.kind);
            link.is_folder = true;
        }

        link
    }

    pub fn has_no_details(&self) -> bool {
        self.is_folder && self.mode == 0 && self.changed == 0 && self.created.is_none()
    }

    fn is_in_the_bin(&mut self, about: About) {
        self.shown = name_of(&about.was_at);
        self.sorted_as = parts_of(&self.shown);
        self.is_hidden = false;
        self.changed = about.since.unwrap_or(self.changed);
    }

    fn against(&self, other: &Self, by: &Files, ranks: (u32, u32)) -> Ordering {
        let named = || {
            self.sorted_as
                .cmp(&other.sorted_as)
                .then_with(|| self.name.cmp(&other.name))
        };
        let weighs = |entry: &Self| if entry.is_folder { 0 } else { entry.size };

        let order = match by.sorted {
            Sorted::Name => named(),
            Sorted::Size => weighs(self).cmp(&weighs(other)).then_with(named),
            Sorted::Kind | Sorted::Owner => ranks.0.cmp(&ranks.1).then_with(named),
            Sorted::Changed => self.changed.cmp(&other.changed).then_with(named),
            Sorted::Created => self.created.cmp(&other.created).then_with(named),
            Sorted::Permissions => self.mode.cmp(&other.mode).then_with(named),
        };
        let order = if by.is_falling {
            order.reverse()
        } else {
            order
        };

        let order = if by.puts_folders_first {
            Reverse(self.is_folder)
                .cmp(&Reverse(other.is_folder))
                .then(order)
        } else {
            order
        };

        if by.puts_hidden_last {
            self.is_hidden.cmp(&other.is_hidden).then(order)
        } else {
            order
        }
    }
}

impl Thrown {
    fn in_folder(folder: &Path) -> impl Iterator<Item = Self> {
        fs::read_dir(folder)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| !is_a_part(&entry.file_name()))
            .map(|entry| Self {
                note: bin::about(&entry.path()),
                about: entry.metadata().ok(),
                is_link: entry.file_type().is_ok_and(|kind| kind.is_symlink()),
                name: entry.file_name(),
            })
    }

    fn shown_from(self, folder: &Path, mimes: &Mimes) -> Entry {
        let Self {
            name,
            about,
            is_link,
            note,
        } = self;

        let mut entry = if is_link {
            Entry::unasked_link(name, mimes)
        } else {
            Entry::new(name, about.as_ref(), false, mimes)
        };

        entry.changed = about.map_or(0, |about| about.mtime());

        if let Some(note) = note {
            entry.is_in_the_bin(note);
        }

        entry.name = folder.join(&entry.name).into_os_string();
        entry
    }
}

impl Folder {
    pub fn read(path: PathBuf, mimes: &Mimes) -> Result<Self> {
        Self::read_with(path, mimes, &Bin::of_the_person())
    }

    pub(crate) fn read_with(path: PathBuf, mimes: &Mimes, bin: &Bin) -> Result<Self> {
        Self::read_among(path, mimes, bin, Mounts::now)
    }

    fn read_among(
        path: PathBuf,
        mimes: &Mimes,
        bin: &Bin,
        mounts: impl FnOnce() -> Mounts,
    ) -> Result<Self> {
        let is_the_bin = !bin.files().as_os_str().is_empty() && path == bin.files();

        if is_the_bin && !path.exists() {
            bin.prepare()?;
        }

        let (gathered_from, gathered) = if is_the_bin && bin.is_one_with_those_of_drives() {
            gathered_from_drives(bin, &mounts(), mimes)
        } else {
            Default::default()
        };

        let about = fs::metadata(&path).ok();
        let changed = about.as_ref().map_or(0, Metadata::mtime);
        let owner = about.as_ref().map(Metadata::uid);
        let write_access = write_access_of(&path);

        match entries_of(&path, mimes) {
            Ok(mut entries) => {
                if bin::holds(&path) {
                    for entry in &mut entries {
                        if let Some(about) = bin::about(&path.join(&entry.name)) {
                            entry.is_in_the_bin(about);
                        }
                    }
                }

                entries.extend(gathered);

                let mut kinds = HashMap::new();

                let owners = Names::in_the_file("/etc/passwd");

                for entry in &entries {
                    if !kinds.contains_key(&entry.kind) {
                        kinds.insert(entry.kind.clone(), mimes.name_of(&entry.kind));
                    }
                }

                Ok(Self {
                    space: Space::at(&path),
                    bin: path
                        .ancestors()
                        .find(|folder| bin::holds(folder))
                        .map(Path::to_path_buf),
                    is_far_away: is_far_away(&path),
                    changed,
                    owner,
                    write_access,
                    path,
                    entries,
                    kinds,
                    owners,
                    gathered_from,
                })
            }

            Err(source) => Err(Error::Read { path, source }),
        }
    }

    pub fn order(&self, by: &Files, sought: &str) -> Vec<usize> {
        let sought = Sought::of(sought);
        let mut order: Vec<usize> = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| by.shows_hidden || !entry.is_hidden)
            .filter(|(_, entry)| sought.is_in(&entry.shown))
            .map(|(at, _)| at)
            .collect();

        let ranks = self.ranks(by.sorted);
        let rank = |at: usize| ranks.get(at).copied().unwrap_or_default();

        order.sort_unstable_by(|one, other| {
            self.entries[*one].against(&self.entries[*other], by, (rank(*one), rank(*other)))
        });
        order
    }

    pub fn is_a_bin(&self) -> bool {
        self.bin.as_deref() == Some(self.path.as_path())
    }

    pub fn title(&self) -> String {
        self.title_of(&self.path)
    }

    pub fn title_of(&self, path: &Path) -> String {
        if self.bin.as_deref() == Some(path) {
            words::title_bin().to_owned()
        } else {
            title_of(path)
        }
    }

    pub fn kind_of(&self, entry: &Entry) -> &str {
        self.kinds.get(&entry.kind).map_or("", String::as_str)
    }

    fn ranks(&self, sorted: Sorted) -> Vec<u32> {
        let told: Vec<String> = match sorted {
            Sorted::Kind => self
                .entries
                .iter()
                .map(|entry| self.kind_of(entry).to_lowercase())
                .collect(),
            Sorted::Owner => self
                .entries
                .iter()
                .map(|entry| self.owners.of(entry.owner).to_lowercase())
                .collect(),
            _ => return Vec::new(),
        };
        let in_order: BTreeMap<&str, u32> = told
            .iter()
            .map(|told| (told.as_str(), 0))
            .collect::<BTreeMap<_, _>>()
            .into_keys()
            .zip(0..)
            .collect();

        told.iter()
            .map(|told| in_order.get(told.as_str()).copied().unwrap_or_default())
            .collect()
    }
}

pub fn name_of(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

pub fn title_of(path: &Path) -> String {
    if bin::is_named_as_one(path) {
        words::title_bin().to_owned()
    } else if path.parent().is_none() {
        words::title_this_computer().to_owned()
    } else if env::home_dir().is_some_and(|home| home == path) {
        words::title_home().to_owned()
    } else {
        name_of(path)
    }
}

impl Space {
    pub fn at(path: &Path) -> Option<Self> {
        let about = rustix::fs::statvfs(path)
            .ok()
            .filter(|about| about.f_blocks > 0)?;

        Some(Self {
            free: about.f_bavail * about.f_frsize,
            whole: about.f_blocks * about.f_frsize,
        })
    }

    pub fn full(&self) -> f32 {
        let taken = self.whole.saturating_sub(self.free);

        (taken as f64 / self.whole.max(1) as f64) as f32
    }
}

pub fn is_far_away(path: &Path) -> bool {
    const FAR: [i64; 7] = [
        0x6969,
        0xff53_4d42,
        0xfe53_4d42,
        0x517b,
        0x6573_5546,
        0x0102_1997,
        0x00c3_6400,
    ];

    rustix::fs::statfs(path).is_ok_and(|about| FAR.contains(&(about.f_type & 0xffff_ffff)))
}

fn gathered_from_drives(bin: &Bin, mounts: &Mounts, mimes: &Mimes) -> (Vec<PathBuf>, Vec<Entry>) {
    const PATIENCE: Patience = Patience {
        with_silence: Duration::from_millis(1000),
        with_all: Duration::from_secs(4),
    };

    let (near_in_mind, far_in_mind): (Vec<PathBuf>, Vec<PathBuf>) = bin
        .tops_in_mind()
        .into_iter()
        .partition(|top| mounts.can_be_asked(top));
    let near = mounts
        .that_answer()
        .map(Path::to_path_buf)
        .chain(near_in_mind);
    let far: Vec<PathBuf> = mounts
        .that_may_be_silent()
        .map(Path::to_path_buf)
        .chain(far_in_mind)
        .collect();

    let mut met = HashSet::new();
    let mut folders = Vec::new();
    let mut entries = Vec::new();

    for lies in near.flat_map(|top| bin.on_the_drive(&top)) {
        if met.insert(lies.known_by) {
            let held = entries_of(&lies.files, mimes).unwrap_or_default();

            entries.extend(held.into_iter().map(|mut entry| {
                let path = lies.files.join(&entry.name);

                if let Some(about) = bin::about(&path) {
                    entry.is_in_the_bin(about);
                }

                entry.name = path.into_os_string();
                entry
            }));
            folders.push(lies.files);
        }
    }

    let bin = bin.clone();
    let heard = heard_in_time(far, PATIENCE, move |top, tells| {
        for lies in bin.on_the_drive(top) {
            let files = lies.files.clone();

            if tells.send(Heard::Bin(lies)).is_err() {
                return;
            }

            for thrown in Thrown::in_folder(&files) {
                if tells
                    .send(Heard::Holds(files.clone(), Box::new(thrown)))
                    .is_err()
                {
                    return;
                }
            }
        }
    });

    for heard in heard {
        match heard {
            Heard::Bin(lies) if met.insert(lies.known_by) => folders.push(lies.files),

            Heard::Holds(folder, thrown) if folders.contains(&folder) => {
                entries.push(thrown.shown_from(&folder, mimes));
            }

            Heard::Bin(_) | Heard::Holds(..) => {}
        }
    }

    (folders, entries)
}

fn heard_in_time<T: Send + 'static>(
    tops: Vec<PathBuf>,
    patience: Patience,
    asks: impl Fn(&Path, &Sender<T>) + Clone + Send + 'static,
) -> Vec<T> {
    const MOST_UNANSWERED: usize = 4;
    static UNANSWERED: Mutex<BTreeMap<PathBuf, usize>> = Mutex::new(BTreeMap::new());

    let (tells, told) = channel();

    for top in tops.into_iter().collect::<HashSet<PathBuf>>() {
        {
            let mut unanswered = UNANSWERED.lock();

            let asked = unanswered.entry(top.clone()).or_default();

            if *asked >= MOST_UNANSWERED {
                continue;
            }

            *asked += 1;
        }

        let (asks, tells) = (asks.clone(), tells.clone());

        thread::spawn(move || {
            asks(&top, &tells);

            let mut unanswered = UNANSWERED.lock();

            if let Some(asked) = unanswered.get_mut(&top) {
                *asked -= 1;

                if *asked == 0 {
                    unanswered.remove(&top);
                }
            }
        });
    }

    drop(tells);

    let until = Instant::now() + patience.with_all;
    let mut heard = Vec::new();

    while let Ok(one) = told.recv_timeout(
        patience
            .with_silence
            .min(until.saturating_duration_since(Instant::now())),
    ) {
        heard.push(one);
    }

    heard
}

fn write_access_of(path: &Path) -> WriteAccess {
    match access(path, Access::WRITE_OK) {
        Ok(()) => WriteAccess::Allowed,
        Err(Errno::ROFS) => WriteAccess::ReadOnly,
        Err(Errno::ACCESS | Errno::PERM) => WriteAccess::Denied,
        Err(_) => WriteAccess::Allowed,
    }
}

fn entries_of(path: &Path, mimes: &Mimes) -> io::Result<Vec<Entry>> {
    entries_of_with(path, mimes, is_a_part, &Mounts::now())
}

fn entries_of_with(
    path: &Path,
    mimes: &Mimes,
    is_live_part: impl Fn(&OsStr) -> bool,
    mounts: &Mounts,
) -> io::Result<Vec<Entry>> {
    const MOST_LOOKED_INTO: usize = 400;

    let is_made_up = ["/proc", "/sys", "/dev"]
        .iter()
        .any(|root| path.starts_with(root));
    let unasked = mounts.that_may_not_answer_in(path);
    let may_ask = mounts.asked_from(path);
    let mut looked_into = 0;

    let entries = fs::read_dir(path)?
        .flatten()
        .filter(|entry| !is_live_part(&entry.file_name()))
        .map(|entry| {
            if unasked.contains(&entry.file_name()) {
                return Entry::unasked(entry.file_name(), mimes);
            }

            let is_link = entry.file_type().is_ok_and(|kind| kind.is_symlink());

            if is_link && !may_ask(&entry.path()) {
                return Entry {
                    changed: entry.metadata().map_or(0, |about| about.mtime()),
                    ..Entry::unasked_link(entry.file_name(), mimes)
                };
            }

            let about = if is_link {
                fs::metadata(entry.path())
            } else {
                entry.metadata()
            };

            let about = about.ok();
            let changed = about
                .as_ref()
                .or(entry.metadata().ok().as_ref())
                .map(Metadata::mtime);
            let mut found = Entry::new(entry.file_name(), about.as_ref(), is_link, mimes);
            let holds_something = about.is_some_and(|about| about.is_file() && about.len() > 0);

            if found.kind == UNKNOWN
                && holds_something
                && !is_made_up
                && looked_into < MOST_LOOKED_INTO
            {
                looked_into += 1;
                found.kind = mimes.of_a_file(&entry.path());
            }

            found.changed = changed.unwrap_or_default();
            found
        })
        .collect();

    Ok(entries)
}

fn parts_of(name: &str) -> Vec<Part> {
    let mut parts = Vec::new();
    let mut rest = name.trim_start_matches('.');

    while let Some(first) = rest.chars().next() {
        if first == '.' {
            parts.push(Part::Dot);
            rest = &rest[first.len_utf8()..];
            continue;
        }

        let is_a_number = first.is_ascii_digit();
        let end = rest
            .find(|letter: char| letter == '.' || letter.is_ascii_digit() != is_a_number)
            .unwrap_or(rest.len());
        let (part, after) = rest.split_at(end);

        parts.push(match part.parse() {
            Ok(number) if is_a_number => Part::Number(number, part.len()),
            _ => Part::Words(part.to_lowercase()),
        });
        rest = after;
    }

    parts
}

#[cfg(test)]
mod tests {
    use std::{
        collections::HashMap,
        ffi::OsStr,
        fs::{self, File, Permissions},
        os::unix::fs::{PermissionsExt, symlink},
        path::{Path, PathBuf},
        process::{self, Command},
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering as AtomicOrdering},
            mpsc::{Sender, channel},
        },
        time::{Duration, Instant},
    };

    use parking_lot::Mutex;
    use rustix::process::getuid;
    use vde_config::{Files, Sorted};
    use vde_programs::{FOLDER, Mimes};

    use super::{Entry, Folder, Patience, entries_of_with, heard_in_time, title_of};
    use crate::{
        about::Names,
        bin::{Bin, Binned},
        copying::{Clash, Going, is_a_part_of},
        mounts::Mounts,
        scratch::Scratch,
        work::{Outcome, Way, Work},
    };

    #[test]
    fn a_share_mounted_inside_a_folder_is_shown_as_a_folder_without_being_asked() {
        let scratch = Scratch::new("share-inside");
        let dir = scratch.at("dir");
        let link = scratch.at("link");

        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("photos"), "not asked").unwrap();
        symlink(&dir, &link).unwrap();

        let table = format!(
            "22 1 0:20 / / rw - btrfs /dev/a rw\n50 22 0:44 / {} rw - cifs //box/photos rw\n",
            fs::canonicalize(&dir).unwrap().join("photos").display()
        );
        let read = |folder: &PathBuf, table: &str| {
            entries_of_with(folder, &Mimes::default(), |_| false, &Mounts::read(table))
                .unwrap()
                .remove(0)
        };

        let asked = read(&dir, "");

        assert!(!asked.is_folder && !asked.has_no_details());
        assert_eq!(asked.size, 9);

        for folder in [&dir, &link] {
            let share = read(folder, &table);

            assert!(share.is_folder && share.has_no_details());
            assert!(!share.is_broken && !share.is_link);
            assert_eq!((share.size, share.kind.as_str()), (0, FOLDER));
        }
    }

    #[test]
    fn a_link_onto_a_share_is_shown_without_asking_the_share_unless_the_folder_lies_there_too() {
        let scratch = Scratch::new("link-onto-share");
        let (dir, share) = (scratch.at("dir"), scratch.at("share"));

        fs::create_dir_all(&dir).unwrap();
        fs::create_dir_all(share.join("photos.zip")).unwrap();
        fs::write(share.join("inside"), "not asked").unwrap();

        for folder in [&dir, &share] {
            symlink(share.join("inside"), folder.join("a link")).unwrap();
            symlink(share.join("photos.zip"), folder.join("a link.txt")).unwrap();
        }

        let table = format!(
            "22 1 0:20 / / rw - btrfs /dev/a rw\n50 22 0:44 / {} rw - cifs //box/photos rw\n",
            fs::canonicalize(&share).unwrap().display()
        );
        let read = |folder: &PathBuf, table: &str, name: &str| {
            entries_of_with(folder, &Mimes::load(), |_| false, &Mounts::read(table))
                .unwrap()
                .into_iter()
                .find(|entry| entry.name == name)
                .unwrap()
        };

        for (folder, table) in [(&dir, ""), (&share, &*table)] {
            let asked = read(folder, table, "a link");

            assert!(asked.is_link && !asked.is_folder && !asked.is_broken);
            assert_eq!(asked.size, 9);
        }

        let unasked = read(&dir, &table, "a link");

        assert!(unasked.is_link && unasked.is_folder && !unasked.is_broken);
        assert_eq!(unasked.size, 0);
        assert!(!read(&dir, &table, "a link.txt").is_folder);
    }

    #[test]
    fn a_leftover_of_a_dead_process_is_seen_hidden_deletable_and_copied() {
        let scratch = Scratch::new("dead-part");
        let dir = scratch.at("dir");
        let into = scratch.at("into");
        let dead = dir.join(".vde-part-4294967295-0");
        let dead_dir = dir.join(".vde-part-4294967295-1");

        fs::create_dir_all(&dead_dir).unwrap();
        fs::create_dir_all(&into).unwrap();
        fs::write(&dead, "half").unwrap();
        fs::write(dead_dir.join("inside.txt"), "part").unwrap();
        fs::write(dir.join("good.txt"), "ok").unwrap();

        let folder = Folder::read(dir.clone(), &Mimes::default()).unwrap();
        let seen = folder
            .entries
            .iter()
            .find(|entry| entry.name == ".vde-part-4294967295-0");

        assert!(seen.is_some());
        assert!(seen.unwrap().is_hidden);
        assert!(
            folder
                .entries
                .iter()
                .any(|entry| entry.name == ".vde-part-4294967295-1")
        );

        let bin = Bin::at(scratch.at("Trash"));
        let copied = Work::Bring {
            paths: vec![dir],
            into: into.clone(),
            way: Way::Copy,
            clash: Clash::KeepBoth,
        }
        .done_by(&bin, &Going::new(|_| {}));

        assert!(copied.failed.is_empty(), "{:?}", copied.failed);
        assert_eq!(fs::read_to_string(into.join("dir/good.txt")).unwrap(), "ok");
        assert_eq!(
            fs::read_to_string(into.join("dir/.vde-part-4294967295-0")).unwrap(),
            "half"
        );

        let deleted =
            Work::Delete(vec![dead.clone(), dead_dir.clone()]).done_by(&bin, &Going::new(|_| {}));

        assert!(deleted.failed.is_empty(), "{:?}", deleted.failed);
        assert!(!dead.exists());
        assert!(!dead_dir.exists());
    }

    #[test]
    fn what_is_read_says_in_which_bin_it_lies_so_that_nobody_has_to_look_again() {
        let scratch = Scratch::new("in-a-bin");
        let bin = scratch.at("Trash");

        fs::create_dir_all(bin.join("files/kept")).unwrap();
        fs::create_dir_all(bin.join("info")).unwrap();

        let read = |path| Folder::read(path, &Mimes::default()).unwrap();
        let (the_bin, inside) = (read(bin.join("files")), read(bin.join("files/kept")));

        assert!(the_bin.is_a_bin());
        assert_eq!(the_bin.title(), "Trash");
        assert!(!inside.is_a_bin());
        assert_eq!(inside.bin, Some(bin.join("files")));
        assert_eq!(inside.title_of(&bin.join("files")), "Trash");
        assert!(!read(scratch.at(".")).is_a_bin());
        assert_eq!(title_of(&bin.join("files")), "files");
        assert_eq!(
            title_of(&PathBuf::from("/mnt/a/.Trash-1000/files")),
            "Trash"
        );
        assert_eq!(
            title_of(&PathBuf::from("/mnt/a/.Trash/1000/files")),
            "Trash"
        );
    }

    #[test]
    fn a_part_of_a_living_process_is_hidden_while_a_dead_or_other_process_is_seen() {
        let scratch = Scratch::new("live-part");
        let dir = scratch.at("dir");
        let live_pid = process::id();
        let live_name = format!(".vde-part-{live_pid}-0");
        let dead_name = ".vde-part-4294967295-0";

        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(&live_name), "active").unwrap();
        fs::write(dir.join(dead_name), "stale").unwrap();
        fs::write(dir.join("normal.txt"), "ok").unwrap();

        let own_comm = fs::read_to_string(format!("/proc/{live_pid}/comm")).unwrap();
        let is_live = |name: &OsStr| {
            is_a_part_of(name, |pid| {
                fs::read_to_string(format!("/proc/{pid}/comm"))
                    .ok()
                    .is_some_and(|comm| comm == own_comm)
            })
        };
        let entries = entries_of_with(&dir, &Mimes::default(), is_live, &Mounts::read("")).unwrap();
        let names: Vec<String> = entries
            .iter()
            .map(|entry| entry.name.to_string_lossy().into_owned())
            .collect();

        assert!(!names.contains(&live_name));
        assert!(names.contains(&dead_name.to_owned()));
        assert!(names.contains(&"normal.txt".to_owned()));

        let real = Folder::read(dir, &Mimes::default()).unwrap();

        assert!(
            real.entries
                .iter()
                .any(|entry| entry.name == live_name.as_str())
        );
        assert!(real.entries.iter().any(|entry| entry.name == dead_name));
    }

    fn entry(name: &str, size: u64, is_folder: bool) -> Entry {
        Entry {
            size,
            is_folder,
            ..Entry::new(name.into(), None, false, &Mimes::default())
        }
    }

    fn sorted(by: &Files, sought: &str) -> Vec<String> {
        let folder = Folder {
            path: PathBuf::from("/"),
            entries: vec![
                entry("file 10", 1, false),
                entry("File 9", 5, false),
                entry(".hidden", 2, false),
                entry("zoo", 0, true),
                entry("a", 9, false),
            ],
            kinds: HashMap::new(),
            owners: Names::default(),
            space: None,
            bin: None,
            is_far_away: false,
            changed: 0,
            owner: None,
            write_access: super::WriteAccess::Allowed,
            gathered_from: Vec::new(),
        };

        folder
            .order(by, sought)
            .into_iter()
            .map(|at| folder.entries[at].shown.clone())
            .collect()
    }

    fn names_in_order(entries: Vec<Entry>, sorted: Sorted, kinds: &[(&str, &str)]) -> Vec<String> {
        let folder = Folder {
            entries,
            kinds: kinds
                .iter()
                .map(|(kind, name)| ((*kind).to_owned(), (*name).to_owned()))
                .collect(),
            ..Folder::default()
        };
        let by = Files {
            sorted,
            ..Files::default()
        };

        folder
            .order(&by, "")
            .into_iter()
            .map(|at| folder.entries[at].shown.clone())
            .collect()
    }

    #[test]
    fn a_name_comes_before_the_numbered_ones_and_two_before_ten() {
        let names = [
            "file10.txt",
            "file2.txt",
            "file.txt",
            "file (2).txt",
            "File3.txt",
        ];
        let entries = names.map(|name| entry(name, 0, false)).into();

        assert_eq!(
            names_in_order(entries, Sorted::Name, &[]),
            [
                "file.txt",
                "file2.txt",
                "File3.txt",
                "file10.txt",
                "file (2).txt"
            ]
        );
    }

    #[test]
    fn folders_of_any_weight_are_sorted_by_name_when_sorting_by_size() {
        let entries = vec![
            entry("b", 9000, true),
            entry("a", 100, true),
            entry("large", 5, false),
            entry("small", 2, false),
        ];

        assert_eq!(
            names_in_order(entries, Sorted::Size, &[]),
            ["a", "b", "small", "large"]
        );
    }

    #[test]
    fn kinds_are_sorted_by_what_they_are_called() {
        let of_kind = |name: &str, kind: &str| Entry {
            kind: kind.to_owned(),
            ..entry(name, 0, false)
        };
        let entries = vec![of_kind("one", "x/a"), of_kind("two", "x/b")];

        assert_eq!(
            names_in_order(entries, Sorted::Kind, &[("x/a", "Video"), ("x/b", "Audio")]),
            ["two", "one"]
        );
    }

    #[test]
    fn what_was_created_first_comes_first() {
        let created = |name: &str, created| Entry {
            created,
            ..entry(name, 0, false)
        };
        let entries = vec![created("a", Some(20)), created("b", Some(10))];

        assert_eq!(names_in_order(entries, Sorted::Created, &[]), ["b", "a"]);
    }

    #[test]
    fn numbers_in_names_are_sorted_as_numbers_and_folders_come_first() {
        assert_eq!(
            sorted(&Files::default(), ""),
            ["zoo", "a", "File 9", "file 10"]
        );
        assert_eq!(
            sorted(
                &Files {
                    sorted: Sorted::Size,
                    is_falling: true,
                    puts_folders_first: false,
                    shows_hidden: true,
                    ..Files::default()
                },
                ""
            ),
            ["a", "File 9", ".hidden", "file 10", "zoo"]
        );
    }

    #[test]
    fn what_is_sought_is_found_anywhere_in_a_name() {
        assert_eq!(sorted(&Files::default(), "FILE"), ["File 9", "file 10"]);
        assert_eq!(sorted(&Files::default(), "nothing"), Vec::<String>::new());
    }

    struct Drives {
        scratch: Scratch,
        table: String,
    }

    impl Drives {
        fn new(name: &str) -> Self {
            Self {
                scratch: Scratch::new(name),
                table: "22 1 0:20 / / rw - btrfs /dev/a rw\n".to_owned(),
            }
        }

        fn at(&self, name: &str) -> PathBuf {
            fs::canonicalize(self.scratch.at(".")).unwrap().join(name)
        }

        fn mounted(&mut self, name: &str, format: &str) -> PathBuf {
            let top = self.at(name);
            let number = self.table.lines().count();

            fs::create_dir_all(&top).unwrap();
            self.table.push_str(&format!(
                "{number} 22 8:{number} / {} rw - {format} /dev/b rw\n",
                top.display()
            ));
            top
        }

        fn bin(&self) -> Bin {
            Bin::at(self.at("Trash")).remembering(Some(self.at("state/bins")))
        }

        fn shown(&self) -> Folder {
            let bin = self.bin();

            Folder::read_among(bin.files(), &Mimes::default(), &bin, || {
                Mounts::read(&self.table)
            })
            .unwrap()
        }

        fn does(&self, work: Work) -> Outcome {
            work.done_by(&self.bin(), &Going::new(|_| {}))
        }
    }

    fn thrown(root: &Path, name: &str, said: &str) -> PathBuf {
        fs::create_dir_all(root.join("files")).unwrap();
        fs::create_dir_all(root.join("info")).unwrap();
        fs::write(root.join("files").join(name), name).unwrap();
        fs::write(
            root.join("info").join(format!("{name}.trashinfo")),
            format!("[Trash Info]\nPath={said}\nDeletionDate=2026-08-12T19:42:07\n"),
        )
        .unwrap();
        root.join("files").join(name)
    }

    fn own_name() -> String {
        format!(".Trash-{}", getuid().as_raw())
    }

    fn shown_names(folder: &Folder) -> Vec<String> {
        let mut names: Vec<String> = folder
            .entries
            .iter()
            .map(|entry| entry.shown.clone())
            .collect();

        names.sort();
        names
    }

    #[test]
    fn the_bins_of_other_drives_are_shown_in_the_one_bin() {
        let mut drives = Drives::new("one-bin");

        let plain = drives.mounted("plain", "vfat");
        let shared = drives.mounted("shared", "ext4");
        let share = drives.mounted("share", "cifs");
        let below_a_share = drives.mounted("share/disk", "ext4");
        let linked = drives.mounted("linked", "ext4");
        let elsewhere = drives.at("elsewhere");

        drives.mounted("plain", "vfat");
        thrown(&drives.at("Trash"), "home.txt", "/somewhere/home.txt");

        let of_the_plain = thrown(&plain.join(own_name()), "a.txt", "notes/a%20b.txt");

        fs::create_dir(shared.join(".Trash")).unwrap();
        fs::set_permissions(shared.join(".Trash"), Permissions::from_mode(0o1777)).unwrap();
        thrown(
            &shared.join(".Trash").join(getuid().as_raw().to_string()),
            "c.txt",
            "c.txt",
        );
        thrown(&share.join(own_name()), "far.txt", "far.txt");
        thrown(&below_a_share.join(own_name()), "under.txt", "under.txt");
        thrown(&elsewhere, "lured.txt", "lured.txt");
        symlink(&elsewhere, linked.join(own_name())).unwrap();

        let folder = drives.shown();

        assert_eq!(
            shown_names(&folder),
            ["a b.txt", "c.txt", "far.txt", "home.txt", "under.txt"]
        );
        assert_eq!(folder.gathered_from.len(), 4);
        assert!(folder.is_a_bin());

        let entry = folder
            .entries
            .iter()
            .find(|entry| entry.shown == "a b.txt")
            .unwrap();

        assert_eq!(folder.path.join(&entry.name), of_the_plain);
        assert!(entry.changed > 1_700_000_000);

        let sought = folder.order(&Files::default(), "far");

        assert_eq!(sought.len(), 1);
        assert_eq!(
            folder.path.join(&folder.entries[sought[0]].name),
            share.join(own_name()).join("files/far.txt")
        );
    }

    #[test]
    fn a_bin_in_a_subvolume_that_is_not_mounted_is_kept_in_mind_and_shown() {
        let drives = Drives::new("in-mind");
        let root = drives.at("sub volume").join(own_name());
        let file = thrown(&root, "a.txt", "a.txt");

        fs::create_dir_all(drives.at("Trash/files")).unwrap();

        assert!(drives.shown().entries.is_empty());

        let binned = Binned {
            file: file.clone(),
            was_at: drives.at("sub volume/a.txt"),
        };

        for _ in 0..2 {
            drives.bin().keep_in_mind(&binned);
        }

        drives.bin().keep_in_mind(&Binned {
            file: drives.at("Trash/files/b"),
            was_at: drives.at("b"),
        });

        let folder = drives.shown();

        assert_eq!(drives.bin().tops_in_mind(), [drives.at("sub volume")]);
        assert_eq!(shown_names(&folder), ["a.txt"]);
        assert_eq!(folder.path.join(&folder.entries[0].name), file);

        fs::remove_dir_all(drives.at("sub volume")).unwrap();

        assert!(drives.shown().entries.is_empty());
    }

    #[test]
    fn a_share_that_falls_silent_holds_up_neither_the_others_nor_the_bin() {
        let patience = Patience {
            with_silence: Duration::from_millis(300),
            with_all: Duration::from_secs(2),
        };
        let tops = ["/silent", "/quick", "/silent"].map(PathBuf::from).to_vec();
        let begun = Instant::now();
        let asked = Arc::new(AtomicUsize::new(0));
        let counts = Arc::clone(&asked);
        let (_keeps, silence) = channel::<()>();
        let silence = Arc::new(Mutex::new(silence));

        let asks = move |top: &Path, tells: &Sender<PathBuf>| {
            if top == Path::new("/silent") {
                counts.fetch_add(1, AtomicOrdering::Relaxed);

                let _ = silence.lock().recv();
            }

            let _ = tells.send(top.to_path_buf());
        };

        for _ in 0..6 {
            assert_eq!(
                heard_in_time(tops.clone(), patience, asks.clone()),
                [PathBuf::from("/quick")]
            );
        }

        assert!(begun.elapsed() < Duration::from_secs(10));
        assert_eq!(asked.load(AtomicOrdering::Relaxed), 4);
    }

    #[test]
    fn what_is_on_a_drive_goes_back_where_it_was_or_is_deleted_for_good() {
        let mut drives = Drives::new("drive-back");

        let top = drives.mounted("usb", "vfat");
        let root = top.join(own_name());
        let kept = thrown(&root, "a.txt", "notes/a.txt");
        let deleted = thrown(&root, "b.txt", "b.txt");

        let put_back = drives.does(Work::PutBack(vec![kept.clone()]));

        assert!(put_back.failed.is_empty(), "{:?}", put_back.failed);
        assert_eq!(
            fs::read_to_string(top.join("notes/a.txt")).unwrap(),
            "a.txt"
        );
        assert!(!kept.exists());
        assert!(!root.join("info/a.txt.trashinfo").exists());

        let gone = drives.does(Work::Delete(vec![deleted.clone()]));

        assert!(gone.failed.is_empty(), "{:?}", gone.failed);
        assert!(!deleted.exists());
        assert!(!root.join("info/b.txt.trashinfo").exists());
    }

    #[test]
    fn a_note_on_a_drive_leads_nowhere_off_it() {
        let mut drives = Drives::new("drive-escape");

        let top = drives.mounted("usb", "ext4");
        let root = top.join(own_name());
        let outside = drives.at("outside");

        fs::create_dir(&outside).unwrap();
        symlink(&outside, top.join("way-out")).unwrap();

        let absolute = format!("{}/x.txt", outside.display());

        for (name, said) in [
            ("climbing", "../outside/x.txt"),
            ("absolute", absolute.as_str()),
            ("linked", "way-out/x.txt"),
            ("deeper", "way-out/new/x.txt"),
        ] {
            let thrown = thrown(&root, name, said);

            let outcome = drives.does(Work::PutBack(vec![thrown.clone()]));

            assert_eq!(outcome.failed.len(), 1, "{name}");
            assert!(thrown.exists(), "{name}");
        }

        assert_eq!(fs::read_dir(&outside).unwrap().count(), 0);
        assert!(shown_names(&drives.shown()).contains(&"climbing".to_owned()));
    }

    #[test]
    fn a_note_that_is_a_link_a_pipe_or_endless_holds_nothing_up() {
        let mut drives = Drives::new("drive-notes");

        let top = drives.mounted("usb", "ext4");
        let root = top.join(own_name());
        let note = |name: &str| root.join("info").join(format!("{name}.trashinfo"));

        for name in ["linked", "piped", "long"] {
            thrown(&root, name, "elsewhere");
            fs::remove_file(note(name)).unwrap();
        }

        symlink("/dev/zero", note("linked")).unwrap();

        assert!(
            Command::new("mkfifo")
                .arg(note("piped"))
                .status()
                .unwrap()
                .success()
        );

        File::create(note("long"))
            .unwrap()
            .set_len(1 << 40)
            .unwrap();

        assert_eq!(shown_names(&drives.shown()), ["linked", "long", "piped"]);
    }
}
