use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsStr,
    fs::{self, DirBuilder, File, OpenOptions, Permissions},
    io::{self, BufWriter, Read, Write},
    os::unix::{
        ffi::OsStrExt,
        fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt},
    },
    path::{Path, PathBuf},
    process,
    sync::{
        Arc, Weak,
        atomic::{AtomicU64, Ordering},
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use parking_lot::Mutex;
use rustix::process::geteuid;
use vde_toolkit::{
    Crew, Seat,
    document::{Encoding, Ending, Format, OneByte, Rope},
    syntax::Language,
};
use vde_work::Stamp;

use crate::{remembered::state_file, words};

pub const MOST_KEPT: usize = 32 << 20;

const HEADING: &str = "vde kept text 1";
const HELD: &str = "held";
const DAMAGED: &str = "damaged";
const ONLY_THE_OWNER: u32 = 0o600;
const ONLY_THE_OWNERS_FOLDER: u32 = 0o700;
const CHECKSUM_START: u64 = 0xcbf2_9ce4_8422_2325;

#[derive(Debug, thiserror::Error)]
pub enum Unkept {
    #[error("{}", words::kept_not_as_administrator())]
    AsRoot,
    #[error("{}", words::folder_not_yours(folder.display()))]
    NotOurs { folder: PathBuf },
    #[error("{}", words::folder_not_made(folder.display(), vde_words::reason(source)))]
    Folder { folder: PathBuf, source: io::Error },
    #[error("{}", words::not_written_to(file.display(), vde_words::reason(source)))]
    Write { file: PathBuf, source: io::Error },
    #[error("{}", words::not_read_from(file.display(), vde_words::reason(source)))]
    Read { file: PathBuf, source: io::Error },
    #[error("{}", words::kept_is_damaged(file.display()))]
    Damaged { file: PathBuf },
}

#[derive(Clone, Debug)]
pub struct KeptText {
    pub path: Option<PathBuf>,
    pub number: u32,
    pub chosen: Option<Language>,
    pub format: Format,
    pub stamp: Option<Stamp>,
    pub text: Rope,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Position {
    pub order: usize,
    pub anchor: usize,
    pub head: usize,
}

#[derive(Clone, Debug)]
pub struct Restored {
    pub id: u64,
    pub kept: KeptText,
    pub position: Position,
}

#[derive(Clone, Debug, Default)]
pub struct TakenBack {
    pub texts: Vec<Restored>,
    pub damaged: usize,
    pub damaged_in: PathBuf,
}

#[derive(Debug)]
pub enum Heard {
    TakenBack(TakenBack),
    NotKept(Unkept),
}

#[derive(Clone, Copy, Debug)]
pub struct Pace {
    pub rest: Duration,
    pub longest: Duration,
}

#[derive(Debug)]
enum Told {
    Text {
        id: u64,
        kept: Box<KeptText>,
        position: Position,
    },
    Position {
        id: u64,
        position: Position,
    },
    Forget(u64),
    TakeBack,
}

#[derive(Debug)]
struct Own {
    folder: PathBuf,
    _held: File,
}

#[derive(Debug)]
struct Drawer {
    at: PathBuf,
    own: Option<Own>,
}

#[derive(Debug, Default)]
struct Waiting {
    kept: Option<Box<KeptText>>,
    position: Option<Position>,
}

#[derive(Debug)]
pub struct KeptWriter {
    told: Option<Sender<Told>>,
    thread: Option<JoinHandle<()>>,
}

#[derive(Default)]
pub struct Safekeeping {
    crew: Crew<Heard>,
    writer: Mutex<Weak<KeptWriter>>,
}

impl KeptText {
    pub fn is_as(&self, other: &Self) -> bool {
        self.text.is_the_same_as(&other.text)
            && self.path == other.path
            && self.number == other.number
            && self.chosen == other.chosen
            && self.format == other.format
            && self.stamp == other.stamp
    }

    fn write_to(&self, into: &mut impl Write) -> io::Result<()> {
        let path = self
            .path
            .as_deref()
            .map_or(&[][..], |path| path.as_os_str().as_bytes());
        let checksum = self
            .text
            .chunks(0..self.text.len())
            .fold(checksum_of(CHECKSUM_START, path), |sum, chunk| {
                checksum_of(sum, chunk.as_bytes())
            });

        writeln!(into, "{HEADING}")?;
        writeln!(into, "{}", self.number)?;
        writeln!(into, "{}", encoding_name(self.format.encoding))?;
        writeln!(into, "{}", ending_name(self.format.ending))?;
        writeln!(into, "{}", self.chosen.map_or("", Language::name))?;
        writeln!(
            into,
            "{}",
            self.stamp.map(Stamp::written).unwrap_or_default()
        )?;
        writeln!(into, "{} {} {checksum}", path.len(), self.text.len())?;
        into.write_all(path)?;

        for chunk in self.text.chunks(0..self.text.len()) {
            into.write_all(chunk.as_bytes())?;
        }

        Ok(())
    }

    fn read_from(bytes: &[u8]) -> Option<Self> {
        let mut rest = bytes;

        let mut line = || {
            let end = rest.iter().position(|byte| *byte == b'\n')?;
            let (line, after) = rest.split_at(end);

            rest = &after[1..];
            str::from_utf8(line).ok()
        };

        if line()? != HEADING {
            return None;
        }

        let number = line()?.parse().ok()?;
        let encoding = encoding_named(line()?)?;
        let ending = ending_named(line()?)?;
        let chosen = match line()? {
            "" => None,
            name => Some(Language::named(name)?),
        };
        let stamp = match line()? {
            "" => None,
            written => Some(Stamp::read(written)?),
        };
        let mut sizes = line()?.split(' ');

        let path_length: usize = sizes.next()?.parse().ok()?;
        let text_length: usize = sizes.next()?.parse().ok()?;
        let checksum: u64 = sizes.next()?.parse().ok()?;

        if path_length.checked_add(text_length) != Some(rest.len())
            || checksum_of(CHECKSUM_START, rest) != checksum
        {
            return None;
        }

        let (path, text) = rest.split_at(path_length);
        let text = str::from_utf8(text)
            .ok()
            .filter(|text| !text.contains('\0'))?;

        Some(Self {
            path: (!path.is_empty()).then(|| PathBuf::from(OsStr::from_bytes(path))),
            number,
            chosen,
            format: Format { encoding, ending },
            stamp,
            text: Rope::from(text),
        })
    }
}

impl Position {
    fn written(self) -> String {
        format!("{} {} {}\n", self.order, self.anchor, self.head)
    }

    fn read_from(written: &str) -> Option<Self> {
        let mut parts = written.strip_suffix('\n')?.split(' ');

        let mut next = || parts.next()?.parse().ok();

        Some(Self {
            order: next()?,
            anchor: next()?,
            head: next()?,
        })
    }
}

impl Pace {
    pub const USUAL: Self = Self {
        rest: Duration::from_secs(1),
        longest: Duration::from_secs(10),
    };
}

impl Drawer {
    fn over(at: PathBuf) -> Self {
        Self { at, own: None }
    }

    fn own(&mut self) -> Result<PathBuf, Unkept> {
        if let Some(own) = &self.own {
            return Ok(own.folder.clone());
        }

        made_private(&self.at)?;

        let since = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        let name = format!("{}-{}-{}", process::id(), since.as_nanos(), new_id());
        let (unready, folder) = (self.at.join(format!(".{name}")), self.at.join(name));
        let failed = |source| Unkept::Folder {
            folder: folder.clone(),
            source,
        };

        DirBuilder::new()
            .mode(ONLY_THE_OWNERS_FOLDER)
            .create(&unready)
            .map_err(failed)?;

        let held = held_open(&unready).map_err(failed)?;

        held.try_lock()
            .map_err(io::Error::from)
            .and_then(|()| fs::rename(&unready, &folder))
            .map_err(failed)?;
        self.own = Some(Own {
            folder: folder.clone(),
            _held: held,
        });

        Ok(folder)
    }

    fn write_text(&mut self, id: u64, kept: &KeptText) -> Result<(), Unkept> {
        let folder = self.own()?;

        written_whole(&folder, &format!("{id}.text"), |into| kept.write_to(into))
    }

    fn write_position(&mut self, id: u64, position: Position) -> Result<(), Unkept> {
        let folder = self.own()?;

        written_whole(&folder, &format!("{id}.position"), |into| {
            into.write_all(position.written().as_bytes())
        })
    }

    fn forget(&self, id: u64) -> Result<(), Unkept> {
        let Some(own) = &self.own else {
            return Ok(());
        };

        for name in [
            format!("{id}.text"),
            format!("{id}.position"),
            format!("{id}.text.new"),
            format!("{id}.position.new"),
        ] {
            let file = own.folder.join(name);

            match fs::remove_file(&file) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(source) => return Err(Unkept::Write { file, source }),
            }
        }

        Ok(())
    }

    fn take_back(&mut self, failed: &mut impl FnMut(Unkept)) -> TakenBack {
        let mut taken = TakenBack {
            damaged_in: self.at.join(DAMAGED),
            ..TakenBack::default()
        };

        if made_private_if_there(&self.at, failed) {
            for folder in folders_left_in(&self.at) {
                if let Err(error) = self.take_over(&folder, &mut taken, failed) {
                    failed(error);
                    break;
                }
            }
        }

        taken
    }

    fn take_over(
        &mut self,
        folder: &Path,
        taken: &mut TakenBack,
        failed: &mut impl FnMut(Unkept),
    ) -> Result<(), Unkept> {
        let Ok(held) = held_open(folder) else {
            return Ok(());
        };
        let is_ours_now =
            held.try_lock().is_ok() && held.metadata().is_ok_and(|held| held.nlink() > 0);

        if !is_ours_now {
            return Ok(());
        }

        let mut found = Vec::new();

        for stem in stems_in(folder) {
            let whole = folder.join(format!("{stem}.text"));
            let part = folder.join(format!("{stem}.text.new"));
            let is_the_newer_one_whole = read_kept(&part).is_ok();

            let file = if is_the_newer_one_whole || !whole.exists() {
                &part
            } else {
                &whole
            };

            if !file.exists() {
                continue;
            }

            let cleared_of_the_other = || {
                for left in [&whole, &part] {
                    let _ = fs::remove_file(left);
                }
            };

            let position = folder.join(format!("{stem}.position"));

            match read_kept(file) {
                Ok(kept) => {
                    let id = new_id();
                    let own = self.own()?;
                    let moved = own.join(format!("{id}.text"));

                    if let Err(source) = fs::rename(file, &moved) {
                        failed(Unkept::Write {
                            file: moved,
                            source,
                        });
                        continue;
                    }

                    cleared_of_the_other();

                    let position_known = fs::read_to_string(&position)
                        .ok()
                        .and_then(|written| Position::read_from(&written))
                        .unwrap_or(Position {
                            order: usize::MAX,
                            ..Position::default()
                        });

                    if let Err(source) = fs::rename(&position, own.join(format!("{id}.position")))
                        && source.kind() != io::ErrorKind::NotFound
                    {
                        failed(Unkept::Write {
                            file: position,
                            source,
                        });
                    }

                    found.push(Restored {
                        id,
                        kept,
                        position: position_known,
                    });
                }

                Err(Unkept::Damaged { .. }) => match self.put_aside(folder, file) {
                    Ok(()) => {
                        cleared_of_the_other();
                        taken.damaged += 1;
                    }

                    Err(error) => failed(error),
                },

                Err(error) => failed(error),
            }
        }

        found.sort_by_key(|restored| restored.position.order);
        taken.texts.extend(found);
        cleared_away(folder);

        Ok(())
    }

    fn put_aside(&self, folder: &Path, file: &Path) -> Result<(), Unkept> {
        let aside = self.at.join(DAMAGED);

        made_private(&aside)?;

        let mut name = folder.file_name().unwrap_or_default().to_os_string();

        name.push("-");
        name.push(file.file_name().unwrap_or_default());

        let put = aside.join(name);

        fs::rename(file, &put).map_err(|source| Unkept::Write { file: put, source })
    }
}

impl Drop for Drawer {
    fn drop(&mut self) {
        if let Some(own) = &self.own {
            cleared_away(&own.folder);
        }
    }
}

impl KeptWriter {
    pub fn started(at: PathBuf, pace: Pace, heard: impl Fn(Heard) + Send + 'static) -> Self {
        let (told, to_do) = channel();
        let thread = thread::spawn(move || keep_as_told(Drawer::over(at), &to_do, pace, heard));

        Self {
            told: Some(told),
            thread: Some(thread),
        }
    }

    pub fn take_back(&self) {
        self.tell(Told::TakeBack);
    }

    pub fn keep(&self, id: u64, kept: KeptText, position: Position) {
        self.tell(Told::Text {
            id,
            kept: Box::new(kept),
            position,
        });
    }

    pub fn keep_the_position(&self, id: u64, position: Position) {
        self.tell(Told::Position { id, position });
    }

    pub fn forget(&self, id: u64) {
        self.tell(Told::Forget(id));
    }

    fn tell(&self, what: Told) {
        if let Some(told) = &self.told {
            let _ = told.send(what);
        }
    }
}

impl Safekeeping {
    pub fn joined(&self, tell: impl Fn(Heard) + Send + 'static) -> Seat<Heard> {
        self.crew.joined(None, tell)
    }

    pub fn writer(&self, folder: PathBuf) -> (Arc<KeptWriter>, bool) {
        let mut held = self.writer.lock();

        if let Some(writer) = held.upgrade() {
            return (writer, false);
        }

        let crew = self.crew.clone();
        let writer = Arc::new(KeptWriter::started(folder, Pace::USUAL, move |news| {
            crew.tell_the_first(news);
        }));

        *held = Arc::downgrade(&writer);
        (writer, true)
    }
}

impl Drop for KeptWriter {
    fn drop(&mut self) {
        self.told = None;

        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

pub fn place() -> Option<PathBuf> {
    state_file("vde/unsaved")
}

pub fn new_id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);

    NEXT.fetch_add(1, Ordering::Relaxed)
}

fn keep_as_told(mut drawer: Drawer, to_do: &Receiver<Told>, pace: Pace, heard: impl Fn(Heard)) {
    let mut waiting = BTreeMap::<u64, Waiting>::new();
    let mut due: Option<(Instant, Instant)> = None;
    let mut has_told_of_a_failure = false;

    loop {
        let told = match due {
            None => to_do.recv().map_err(|_| RecvTimeoutError::Disconnected),

            Some((first, last)) => {
                let until = (last + pace.rest).min(first + pace.longest);

                to_do.recv_timeout(until.saturating_duration_since(Instant::now()))
            }
        };
        let now = Instant::now();
        let is_last = matches!(told, Err(RecvTimeoutError::Disconnected));
        let mut is_to_be_written = told.is_err();

        match told {
            Ok(Told::Text { id, kept, position }) => {
                let entry = waiting.entry(id).or_default();

                entry.kept = Some(kept);
                entry.position = Some(position);
                due = Some((due.map_or(now, |(first, _)| first), now));
            }

            Ok(Told::Position { id, position }) => {
                waiting.entry(id).or_default().position = Some(position);
                due = Some((due.map_or(now, |(first, _)| first), now));
            }

            Ok(Told::Forget(id)) => {
                waiting.remove(&id);

                if let Err(error) = drawer.forget(id) {
                    heard(Heard::NotKept(error));
                }
            }

            Ok(Told::TakeBack) => {
                let taken = drawer.take_back(&mut |error| heard(Heard::NotKept(error)));

                heard(Heard::TakenBack(taken));
            }

            Err(_) => {}
        }

        is_to_be_written |= due.is_some_and(|(first, _)| now >= first + pace.longest);

        if is_to_be_written {
            due = None;

            match written(&mut drawer, &mut waiting) {
                Ok(()) => has_told_of_a_failure = false,

                Err(error) if !has_told_of_a_failure => {
                    has_told_of_a_failure = true;
                    heard(Heard::NotKept(error));
                }

                Err(_) => {}
            }
        }

        if is_last {
            return;
        }
    }
}

fn written(drawer: &mut Drawer, waiting: &mut BTreeMap<u64, Waiting>) -> Result<(), Unkept> {
    let mut failed = Ok(());

    waiting.retain(|id, entry| {
        let done = entry
            .kept
            .as_ref()
            .map_or(Ok(()), |kept| drawer.write_text(*id, kept))
            .map(|()| entry.kept = None)
            .and_then(|()| {
                entry
                    .position
                    .map_or(Ok(()), |position| drawer.write_position(*id, position))
            });
        let is_left = done.is_err();

        if failed.is_ok() {
            failed = done;
        }

        is_left
    });

    failed
}

fn checksum_of(start: u64, bytes: &[u8]) -> u64 {
    const PRIME: u64 = 0x0000_0100_0000_01b3;

    bytes.iter().fold(start, |sum, byte| {
        (sum ^ u64::from(*byte)).wrapping_mul(PRIME)
    })
}

const fn encoding_name(encoding: Encoding) -> &'static str {
    match encoding {
        Encoding::Utf8 { has_a_mark: false } => "utf-8",
        Encoding::Utf8 { has_a_mark: true } => "utf-8-mark",
        Encoding::Utf16 { is_big: false } => "utf-16-le",
        Encoding::Utf16 { is_big: true } => "utf-16-be",
        Encoding::OneByte(encoding) => encoding.name(),
    }
}

fn encoding_named(name: &str) -> Option<Encoding> {
    [
        Encoding::Utf8 { has_a_mark: false },
        Encoding::Utf8 { has_a_mark: true },
        Encoding::Utf16 { is_big: false },
        Encoding::Utf16 { is_big: true },
    ]
    .into_iter()
    .chain(OneByte::ALL.map(Encoding::OneByte))
    .find(|encoding| encoding_name(*encoding) == name)
}

const fn ending_name(ending: Ending) -> &'static str {
    match ending {
        Ending::Lf => "lf",
        Ending::CrLf => "crlf",
        Ending::Cr => "cr",
    }
}

fn ending_named(name: &str) -> Option<Ending> {
    [Ending::Lf, Ending::CrLf, Ending::Cr]
        .into_iter()
        .find(|ending| ending_name(*ending) == name)
}

fn refused_to_root(folder: &Path) -> Result<(), Unkept> {
    if geteuid().is_root() {
        return Err(Unkept::AsRoot);
    }

    let is_ours = folder
        .ancestors()
        .find_map(|folder| fs::metadata(folder).ok())
        .is_some_and(|about| about.uid() == geteuid().as_raw());

    if is_ours {
        Ok(())
    } else {
        Err(Unkept::NotOurs {
            folder: folder.to_path_buf(),
        })
    }
}

fn made_private(folder: &Path) -> Result<(), Unkept> {
    refused_to_root(folder)?;

    let failed = |source| Unkept::Folder {
        folder: folder.to_path_buf(),
        source,
    };

    DirBuilder::new()
        .recursive(true)
        .mode(ONLY_THE_OWNERS_FOLDER)
        .create(folder)
        .map_err(failed)?;
    fs::set_permissions(folder, Permissions::from_mode(ONLY_THE_OWNERS_FOLDER)).map_err(failed)
}

fn made_private_if_there(folder: &Path, failed: &mut impl FnMut(Unkept)) -> bool {
    if geteuid().is_root() || !folder.exists() {
        return false;
    }

    match made_private(folder) {
        Ok(()) => true,

        Err(error) => {
            failed(error);
            false
        }
    }
}

fn held_open(folder: &Path) -> io::Result<File> {
    OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(ONLY_THE_OWNER)
        .open(folder.join(HELD))
}

fn written_whole(
    folder: &Path,
    name: &str,
    write: impl FnOnce(&mut BufWriter<File>) -> io::Result<()>,
) -> Result<(), Unkept> {
    let file = folder.join(name);
    let part = folder.join(format!("{name}.new"));

    let done = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(ONLY_THE_OWNER)
        .open(&part)
        .and_then(|opened| {
            let mut into = BufWriter::new(opened);

            write(&mut into)?;
            into.into_inner()
                .map_err(io::IntoInnerError::into_error)?
                .sync_data()?;
            fs::rename(&part, &file)?;
            File::open(folder)?.sync_all()
        });

    done.map_err(|source| {
        let _ = fs::remove_file(&part);

        Unkept::Write { file, source }
    })
}

fn read_kept(file: &Path) -> Result<KeptText, Unkept> {
    const MOST_BYTES: u64 = MOST_KEPT as u64 + (1 << 16);

    let mut bytes = Vec::new();

    File::open(file)
        .and_then(|opened| opened.take(MOST_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|source| Unkept::Read {
            file: file.to_path_buf(),
            source,
        })?;

    KeptText::read_from(&bytes)
        .filter(|_| bytes.len() as u64 <= MOST_BYTES)
        .ok_or_else(|| Unkept::Damaged {
            file: file.to_path_buf(),
        })
}

fn folders_left_in(at: &Path) -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = fs::read_dir(at)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter(|entry| {
            let name = entry.file_name();

            !name.as_bytes().starts_with(b".") && name != DAMAGED
        })
        .map(|entry| entry.path())
        .collect();

    folders.sort();
    folders
}

fn stems_in(folder: &Path) -> BTreeSet<u64> {
    fs::read_dir(folder)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name();
            let (stem, _) = name.to_str()?.split_once('.')?;

            stem.parse().ok()
        })
        .collect()
}

fn cleared_away(folder: &Path) {
    let is_holding_a_text = stems_in(folder).into_iter().any(|stem| {
        folder.join(format!("{stem}.text")).exists()
            || folder.join(format!("{stem}.text.new")).exists()
    });

    if is_holding_a_text {
        return;
    }

    for entry in fs::read_dir(folder)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
    {
        if entry.file_name() != HELD {
            let _ = fs::remove_file(entry.path());
        }
    }

    let _ = fs::remove_file(folder.join(HELD));
    let _ = fs::remove_dir(folder);
}

#[cfg(test)]
mod tests;
