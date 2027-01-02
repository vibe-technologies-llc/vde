use std::{
    collections::{HashMap, HashSet, VecDeque},
    ffi::{OsStr, OsString},
    os::unix::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use parking_lot::Mutex;
use rustix::{
    io::Errno,
    process::{getegid, geteuid},
};

use crate::{
    line::Pending,
    link::Link,
    names::{Led, is_a_name, led_to},
    nodes::Nodes,
    reading::{Ahead, Piece},
    served::{About, Change, Kind, Moment, Replacing, Served, Take},
    sftp::{self, Answer, Opens, Room, Sftp},
    wire::{Attrs, Named},
    writing::Behind,
};

pub const KEPT: Duration = Duration::from_secs(2);
const NOT_LOOKED_UP: u64 = 0xffff_ffff;

struct Listing {
    entries: Vec<Named>,
    places: HashMap<Vec<u8>, usize>,
    got: Instant,
}

#[derive(Default)]
struct Listings {
    kept: HashMap<PathBuf, Arc<Listing>>,
    changes: u64,
}

struct OpenFile {
    sftp: Arc<Sftp>,
    handle: Vec<u8>,
    number: u64,
    size: u64,
    ahead: Mutex<Ahead<Pending>>,
    behind: Mutex<Behind<Pending>>,
}

struct OpenFolder {
    number: u64,
    path: PathBuf,
    listing: Mutex<Opening>,
}

struct Opening {
    listing: Arc<Listing>,
    is_unread: bool,
}

#[derive(Default)]
struct Opened {
    files: HashMap<u64, Arc<OpenFile>>,
    folders: HashMap<u64, Arc<OpenFolder>>,
}

pub struct Tree {
    link: Link,
    root: PathBuf,
    mounted_at: PathBuf,
    nodes: Mutex<Nodes>,
    listings: Mutex<Listings>,
    rooms: Mutex<HashMap<PathBuf, (Instant, Room)>>,
    opened: Mutex<Opened>,
    last_open: AtomicU64,
}

impl Listing {
    fn of(entries: Vec<Named>) -> Self {
        let places = entries
            .iter()
            .enumerate()
            .map(|(place, entry)| (entry.name.clone(), place))
            .collect();

        Self {
            entries,
            places,
            got: Instant::now(),
        }
    }

    fn is_fresh(&self) -> bool {
        self.got.elapsed() < KEPT
    }
}

impl Listings {
    fn fresh(&self, folder: &Path) -> Option<Arc<Listing>> {
        self.kept
            .get(folder)
            .filter(|listing| listing.is_fresh())
            .cloned()
    }

    fn keep(&mut self, folder: PathBuf, listing: Arc<Listing>, changes_before: u64) {
        const MANY: usize = 64;

        if self.changes != changes_before {
            return;
        }

        if self.kept.len() >= MANY {
            self.kept.retain(|_, listing| listing.is_fresh());
        }

        self.kept.insert(folder, listing);
    }

    fn is_changed_at(&mut self, path: &Path) {
        self.changes += 1;
        self.kept.remove(path);

        if let Some(folder) = path.parent() {
            self.kept.remove(folder);
        }
    }

    fn is_all_changed(&mut self) {
        self.changes += 1;
        self.kept.clear();
    }
}

impl Tree {
    pub fn new(link: Link, root: PathBuf, mounted_at: PathBuf) -> Self {
        Self {
            link,
            root,
            mounted_at,
            nodes: Mutex::default(),
            listings: Mutex::default(),
            rooms: Mutex::default(),
            opened: Mutex::default(),
            last_open: AtomicU64::new(0),
        }
    }

    pub fn hangs_up(&self) {
        self.link.hangs_up();
    }

    fn afar(&self, path: &Path) -> PathBuf {
        if path == Path::new("") {
            self.root.clone()
        } else {
            self.root.join(path)
        }
    }

    fn path_of(&self, number: u64) -> Answer<PathBuf> {
        self.nodes.lock().path_of(number)
    }

    fn below(&self, folder: u64, name: &OsStr) -> Answer<PathBuf> {
        if !is_a_name(name.as_bytes()) {
            return Err(Errno::INVAL);
        }

        Ok(self.path_of(folder)?.join(name))
    }

    fn attrs_at(&self, path: &Path) -> Answer<Attrs> {
        let known = path.parent().and_then(|folder| {
            let listing = self.listings.lock().fresh(folder)?;
            let place = listing.places.get(path.file_name()?.as_bytes());

            Some(place.map(|place| listing.entries[*place].attrs))
        });

        match known {
            Some(attrs) => attrs.ok_or(Errno::NOENT),
            None => self.asked_at(path),
        }
    }

    fn asked_at(&self, path: &Path) -> Answer<Attrs> {
        let sftp = self.link.sftp()?;
        let asked = sftp.lstat(&self.afar(path));

        sftp::attrs(sftp.get(asked)?)
    }

    fn is_there(&self, path: &Path) -> bool {
        self.asked_at(path).is_ok()
    }

    fn found(&self, path: PathBuf, attrs: Attrs) -> About {
        let number = self.nodes.lock().looked_up(path);

        about(number, attrs)
    }

    fn found_at(&self, path: PathBuf) -> Answer<About> {
        let attrs = self.asked_at(&path)?;

        Ok(self.found(path, attrs))
    }

    fn is_changed_at(&self, path: &Path) {
        self.listings.lock().is_changed_at(path);
    }

    fn file(&self, open: u64) -> Answer<Arc<OpenFile>> {
        self.opened
            .lock()
            .files
            .get(&open)
            .cloned()
            .ok_or(Errno::BADF)
    }

    fn files_of(&self, number: u64) -> Vec<Arc<OpenFile>> {
        self.opened
            .lock()
            .files
            .values()
            .filter(|file| file.number == number)
            .cloned()
            .collect()
    }

    fn is_written(&self, number: u64) {
        for file in self.files_of(number) {
            file.ahead.lock().is_changed();
        }

        if let Ok(path) = self.path_of(number) {
            self.is_changed_at(&path);
        }
    }

    fn register(&self, sftp: Arc<Sftp>, handle: Vec<u8>, number: u64, size: u64) -> u64 {
        let open = self.last_open.fetch_add(1, Ordering::Relaxed) + 1;
        let file = OpenFile {
            sftp,
            handle,
            number,
            size,
            ahead: Mutex::new(Ahead::of_a_file(size)),
            behind: Mutex::default(),
        };

        self.opened.lock().files.insert(open, Arc::new(file));
        open
    }

    fn fetched(&self, path: &Path) -> Answer<Arc<Listing>> {
        const AT_ONCE: usize = 4;
        const MOST_ENTRIES: usize = 1 << 20;

        let changes_before = self.listings.lock().changes;
        let sftp = self.link.sftp()?;
        let handle = sftp::handle(sftp.get(sftp.opendir(&self.afar(path)))?)?;

        let mut asked = VecDeque::from([sftp.readdir(&handle)]);
        let mut entries = Vec::new();
        let mut seen = HashSet::new();
        let mut told = 0;
        let mut is_over = false;
        let mut failed = None;

        while let Some(next) = asked.pop_front() {
            match sftp.get(next).and_then(sftp::names) {
                Ok(Some(names)) => {
                    told += names.len();
                    is_over |= names.is_empty();

                    for entry in names {
                        let is_the_folder_itself = matches!(entry.name.as_slice(), b"." | b"..");

                        if is_the_folder_itself {
                            continue;
                        }

                        if !is_a_name(&entry.name) {
                            eprintln!("vde-afar: a name that is none is left out");
                        } else if seen.insert(entry.name.clone()) {
                            entries.push(entry);
                        }
                    }

                    if told > MOST_ENTRIES {
                        failed = Some(Errno::OVERFLOW);
                        is_over = true;
                    }

                    while !is_over && asked.len() < AT_ONCE {
                        asked.push_back(sftp.readdir(&handle));
                    }
                }

                Ok(None) => is_over = true,

                Err(errno) => {
                    failed.get_or_insert(errno);
                    is_over = true;
                }
            }
        }

        sftp.close(&handle);

        if let Some(errno) = failed {
            return Err(errno);
        }

        let listing = Arc::new(Listing::of(entries));

        self.listings
            .lock()
            .keep(path.to_path_buf(), Arc::clone(&listing), changes_before);
        Ok(listing)
    }

    fn settled(&self, file: &OpenFile, piece: &Piece<Pending>) -> Answer<Arc<Vec<u8>>> {
        piece.data(|asked| {
            let length = piece.length as usize;
            let mut data = sftp::data(file.sftp.get(asked)?)?.unwrap_or_default();

            if data.len() > length {
                return Err(Errno::IO);
            }

            while !data.is_empty() && data.len() < length {
                let reached = piece.offset + data.len() as u64;

                if file.size > 0 && reached >= file.size {
                    break;
                }

                let left = (length - data.len()) as u32;
                let asked = file.sftp.read(&file.handle, reached, left);

                match sftp::data(file.sftp.get(asked)?)? {
                    Some(more) if more.len() > left as usize => return Err(Errno::IO),
                    Some(more) if !more.is_empty() => data.extend(more),
                    _ => break,
                }
            }

            Ok(data)
        })
    }

    fn why_not_written(&self, sftp: &Sftp, errno: Errno) -> Errno {
        let is_full = errno == Errno::IO
            && sftp.can.statvfs
            && sftp.room(&self.root).is_ok_and(|room| room.available == 0);

        if is_full { Errno::NOSPC } else { errno }
    }

    fn drained(&self, file: &OpenFile) -> Answer<()> {
        file.behind
            .lock()
            .drains(|sent| file.sftp.get(sent).and_then(sftp::done))
            .map_err(|errno| self.why_not_written(&file.sftp, errno))
    }

    fn why_not_removed(&self, path: &Path, errno: Errno) -> Errno {
        let holds_something = errno == Errno::IO
            && self
                .fetched(path)
                .is_ok_and(|listing| !listing.entries.is_empty());

        if holds_something {
            Errno::NOTEMPTY
        } else {
            errno
        }
    }

    fn why_not_made(&self, path: &Path, errno: Errno) -> Errno {
        if errno == Errno::IO && self.is_there(path) {
            Errno::EXIST
        } else {
            errno
        }
    }

    fn done_at(&self, sftp: &Sftp, asked: Pending) -> Answer<()> {
        sftp.get(asked).and_then(sftp::done)
    }

    fn replaces(&self, sftp: &Sftp, from: &Path, to: &Path) -> Answer<()> {
        let (afar_from, afar_to) = (self.afar(from), self.afar(to));

        if sftp.can.posix_rename {
            return self
                .done_at(sftp, sftp.posix_rename(&afar_from, &afar_to))
                .map_err(|errno| self.why_not_replaced(from, to).unwrap_or(errno));
        }

        let Err(errno) = self.done_at(sftp, sftp.rename(&afar_from, &afar_to)) else {
            return Ok(());
        };

        if !self.is_there(to) {
            return Err(errno);
        }

        if let Some(why) = self.why_not_replaced(from, to) {
            return Err(why);
        }

        self.replaces_by_moving_aside(sftp, &afar_from, &afar_to, self.asked_at(to)?)
    }

    fn replaces_by_moving_aside(
        &self,
        sftp: &Sftp,
        from: &Path,
        to: &Path,
        of_the_old: Attrs,
    ) -> Answer<()> {
        let aside = self.beside(to);

        self.done_at(sftp, sftp.rename(to, &aside))?;

        match self.done_at(sftp, sftp.rename(from, to)) {
            Ok(()) => {
                let gone = if about(0, of_the_old).kind == Kind::Folder {
                    sftp.rmdir(&aside)
                } else {
                    sftp.remove(&aside)
                };

                if self.done_at(sftp, gone).is_err() {
                    eprintln!("vde-afar: what was replaced lies on as {}", aside.display());
                }

                Ok(())
            }

            Err(errno) => {
                if self.done_at(sftp, sftp.rename(&aside, to)).is_err() {
                    eprintln!("vde-afar: {} lies on as {}", to.display(), aside.display());
                }

                Err(errno)
            }
        }
    }

    fn beside(&self, path: &Path) -> PathBuf {
        const KEPT_OF_THE_NAME: usize = 200;

        let number = self.last_open.fetch_add(1, Ordering::Relaxed);
        let since = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        let name = path.file_name().unwrap_or_default().as_bytes();
        let kept = &name[..name.len().min(KEPT_OF_THE_NAME)];
        let mut aside = format!(".aside-{:x}-{number}-", since.as_nanos()).into_bytes();

        aside.extend_from_slice(kept);
        path.with_file_name(OsString::from_vec(aside))
    }

    fn why_not_replaced(&self, from: &Path, to: &Path) -> Option<Errno> {
        let is_a_folder = |path| {
            self.asked_at(path)
                .ok()
                .map(|attrs| about(0, attrs).kind == Kind::Folder)
        };

        match (is_a_folder(from)?, is_a_folder(to)?) {
            (true, false) => Some(Errno::NOTDIR),
            (false, true) => Some(Errno::ISDIR),
            (true, true) => self
                .fetched(to)
                .is_ok_and(|listing| !listing.entries.is_empty())
                .then_some(Errno::NOTEMPTY),
            (false, false) => None,
        }
    }

    fn attrs_to_set(&self, number: u64, open: Option<u64>, change: Change) -> Answer<Attrs> {
        let permissions = change.mode.map(|mode| mode & 0o7777);
        let times = if change.read.is_none() && change.changed.is_none() {
            None
        } else {
            let now = self.tells(number, open)?;
            let meant = |told: Option<Moment>, as_it_is: u32| match told {
                None => as_it_is,
                Some(Moment::At(at)) => at,
                Some(Moment::Now) => SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_or(0, |since| since.as_secs() as u32),
            };

            Some((
                meant(change.read, now.read),
                meant(change.changed, now.changed),
            ))
        };

        Ok(Attrs {
            size: change.size,
            owner: None,
            permissions,
            times,
        })
    }
}

impl Served for Tree {
    fn looks_up(&self, folder: u64, name: &OsStr) -> Answer<About> {
        let path = self.below(folder, name)?;
        let attrs = self.attrs_at(&path)?;

        Ok(self.found(path, attrs))
    }

    fn forgets(&self, number: u64, times: u64) {
        self.nodes.lock().forgets(number, times);
    }

    fn tells(&self, number: u64, open: Option<u64>) -> Answer<About> {
        let file = match open {
            Some(open) => Some(self.file(open)?),
            None => None,
        };
        let file = match (file, self.path_of(number)) {
            (Some(file), _) => file,
            (None, Ok(path)) => return Ok(about(number, self.attrs_at(&path)?)),
            (None, Err(errno)) => self.files_of(number).pop().ok_or(errno)?,
        };
        let asked = file.sftp.fstat(&file.handle);

        Ok(about(number, sftp::attrs(file.sftp.get(asked)?)?))
    }

    fn changes(&self, number: u64, open: Option<u64>, change: Change) -> Answer<About> {
        let is_given_away = change
            .person
            .is_some_and(|person| person != geteuid().as_raw())
            || change
                .group
                .is_some_and(|group| group != getegid().as_raw());

        if is_given_away {
            return Err(Errno::PERM);
        }

        let attrs = self.attrs_to_set(number, open, change)?;

        if attrs == Attrs::default() {
            return self.tells(number, open);
        }

        if let Some(open) = open {
            let file = self.file(open)?;
            let asked = file.sftp.fsetstat(&file.handle, attrs);

            self.done_at(&file.sftp, asked)?;
        } else {
            let path = self.path_of(number)?;
            let sftp = self.link.sftp()?;
            let is_a_link = about(number, self.attrs_at(&path)?).kind == Kind::Link;

            let asked = match (is_a_link, sftp.can.lsetstat) {
                (false, _) => sftp.setstat(&self.afar(&path), attrs),
                (true, true) => sftp.lsetstat(&self.afar(&path), attrs),
                (true, false) => return Err(Errno::OPNOTSUPP),
            };

            self.done_at(&sftp, asked)?;
        }

        self.is_written(number);
        self.tells(number, open)
    }

    fn reads_a_link(&self, number: u64) -> Answer<PathBuf> {
        let path = self.path_of(number)?;
        let depth = path.components().count().saturating_sub(1);
        let sftp = self.link.sftp()?;
        let only_name = |asked| -> Answer<Vec<u8>> {
            let names = sftp.get(asked).and_then(sftp::names)?.ok_or(Errno::IO)?;

            names
                .into_iter()
                .next()
                .map(|named| named.name)
                .ok_or(Errno::IO)
        };

        let target = only_name(sftp.readlink(&self.afar(&path)))?;
        let led = match led_to(&target, depth, &self.root) {
            Led::ThroughOthers => {
                let real = only_name(sftp.realpath(&self.afar(&path)))?;

                led_to(&real, depth, &self.root)
            }

            led => led,
        };

        match led {
            Led::To(target) => Ok(target),
            Led::ThroughOthers | Led::OutOfReach => Err(Errno::ACCESS),
        }
    }

    fn makes_a_folder(&self, folder: u64, name: &OsStr, mode: u32) -> Answer<About> {
        let path = self.below(folder, name)?;
        let sftp = self.link.sftp()?;
        let attrs = Attrs {
            permissions: Some(mode & 0o7777),
            ..Attrs::default()
        };

        let made = sftp.mkdir(&self.afar(&path), attrs);
        let told = sftp.lstat(&self.afar(&path));

        self.done_at(&sftp, made)
            .map_err(|errno| self.why_not_made(&path, errno))?;
        self.is_changed_at(&path);

        let attrs = sftp::attrs(sftp.get(told)?)?;

        Ok(self.found(path, attrs))
    }

    fn makes_a_file(&self, folder: u64, name: &OsStr, mode: u32) -> Answer<About> {
        let opens = Opens {
            is_written: true,
            must_be_new: true,
            ..Opens::default()
        };
        let (about, open) = self.creates(folder, name, mode, opens)?;

        self.closes(open)?;
        Ok(about)
    }

    fn makes_a_link(&self, folder: u64, name: &OsStr, target: &Path) -> Answer<About> {
        let path = self.below(folder, name)?;
        let target = target
            .strip_prefix(&self.mounted_at)
            .map_or_else(|_| target.to_path_buf(), |below| self.afar(below));
        let sftp = self.link.sftp()?;

        let asked = sftp.symlink(target.as_os_str().as_bytes(), &self.afar(&path));

        self.done_at(&sftp, asked)
            .map_err(|errno| self.why_not_made(&path, errno))?;
        self.is_changed_at(&path);
        self.found_at(path)
    }

    fn links(&self, number: u64, folder: u64, name: &OsStr) -> Answer<About> {
        let from = self.path_of(number)?;
        let path = self.below(folder, name)?;
        let sftp = self.link.sftp()?;

        if !sftp.can.hardlink {
            return Err(Errno::PERM);
        }

        let asked = sftp.hardlink(&self.afar(&from), &self.afar(&path));

        self.done_at(&sftp, asked)
            .map_err(|errno| self.why_not_made(&path, errno))?;
        self.is_changed_at(&path);
        self.found_at(path)
    }

    fn removes_a_file(&self, folder: u64, name: &OsStr) -> Answer<()> {
        let path = self.below(folder, name)?;
        let sftp = self.link.sftp()?;

        let removed = self.done_at(&sftp, sftp.remove(&self.afar(&path)));

        self.is_changed_at(&path);
        removed?;
        self.nodes.lock().is_gone(&path);
        Ok(())
    }

    fn removes_a_folder(&self, folder: u64, name: &OsStr) -> Answer<()> {
        let path = self.below(folder, name)?;
        let sftp = self.link.sftp()?;

        let removed = self.done_at(&sftp, sftp.rmdir(&self.afar(&path)));

        self.is_changed_at(&path);
        removed.map_err(|errno| self.why_not_removed(&path, errno))?;
        self.nodes.lock().is_gone(&path);
        Ok(())
    }

    fn renames(&self, from: (u64, &OsStr), to: (u64, &OsStr), replacing: Replacing) -> Answer<()> {
        let from = self.below(from.0, from.1)?;
        let to = self.below(to.0, to.1)?;

        if replacing == Replacing::Swaps {
            return Err(Errno::INVAL);
        }

        if from == to {
            return Ok(());
        }

        let sftp = self.link.sftp()?;
        let renamed = match replacing {
            Replacing::Replaces => self.replaces(&sftp, &from, &to),
            Replacing::KeepsWhatIsThere | Replacing::Swaps => self
                .done_at(&sftp, sftp.rename(&self.afar(&from), &self.afar(&to)))
                .map_err(|errno| self.why_not_made(&to, errno)),
        };

        self.listings.lock().is_all_changed();
        renamed?;
        self.nodes.lock().is_renamed(&from, &to);
        Ok(())
    }

    fn opens(&self, number: u64, opens: Opens) -> Answer<u64> {
        let path = self.path_of(number)?;
        let sftp = self.link.sftp()?;

        let opened = sftp.open(&self.afar(&path), opens, Attrs::default());
        let told = sftp.stat(&self.afar(&path));
        let handle = sftp::handle(sftp.get(opened)?)?;
        let size = sftp
            .get(told)
            .and_then(sftp::attrs)
            .ok()
            .and_then(|attrs| attrs.size)
            .unwrap_or(0);

        if opens.truncates {
            self.is_written(number);
        }

        Ok(self.register(sftp, handle, number, size))
    }

    fn creates(&self, folder: u64, name: &OsStr, mode: u32, opens: Opens) -> Answer<(About, u64)> {
        let path = self.below(folder, name)?;
        let sftp = self.link.sftp()?;
        let attrs = Attrs {
            permissions: Some(mode & 0o7777),
            ..Attrs::default()
        };
        let opens = Opens {
            creates: true,
            ..opens
        };

        let opened = sftp.open(&self.afar(&path), opens, attrs);
        let told = sftp.lstat(&self.afar(&path));
        let handle = sftp.get(opened).and_then(sftp::handle);

        self.is_changed_at(&path);

        let handle = handle.map_err(|errno| {
            if opens.must_be_new {
                self.why_not_made(&path, errno)
            } else {
                errno
            }
        })?;
        let attrs = sftp::attrs(sftp.get(told)?)?;
        let about = self.found(path, attrs);

        let open = self.register(sftp, handle, about.number, about.size);

        Ok((about, open))
    }

    fn reads(&self, open: u64, offset: u64, size: u32) -> Answer<Vec<u8>> {
        let file = self.file(open)?;
        let end = offset.saturating_add(u64::from(size));
        let pieces =
            file.ahead
                .lock()
                .wants(offset, size, file.sftp.can.read_piece, |offset, length| {
                    file.sftp.read(&file.handle, offset, length)
                });
        let mut read = Vec::with_capacity(size as usize);

        for piece in pieces {
            let data = self
                .settled(&file, &piece)
                .inspect_err(|_| file.ahead.lock().forgets())?;
            let from = offset.saturating_sub(piece.offset) as usize;
            let to = (end - piece.offset).min(data.len() as u64) as usize;

            if from < to {
                read.extend_from_slice(&data[from..to]);
            }

            if data.len() < piece.length as usize {
                file.ahead.lock().ends(piece.offset + data.len() as u64);
                break;
            }
        }

        Ok(read)
    }

    fn writes(&self, open: u64, offset: u64, data: &[u8]) -> Answer<u32> {
        let file = self.file(open)?;
        let piece = file.sftp.can.write_piece as usize;

        for other in self.files_of(file.number) {
            other.ahead.lock().is_changed();
        }

        if let Ok(path) = self.path_of(file.number) {
            self.is_changed_at(&path);
        }

        let mut behind = file.behind.lock();

        behind.trouble()?;

        for (place, part) in data.chunks(piece).enumerate() {
            let at = offset + (place * piece) as u64;
            let sent = file.sftp.write(&file.handle, at, part);

            behind.takes(part.len(), sent, Pending::is_answered, |sent| {
                file.sftp.get(sent).and_then(sftp::done)
            });
        }

        behind.trouble()?;
        Ok(data.len() as u32)
    }

    fn flushes(&self, open: u64) -> Answer<()> {
        let file = self.file(open)?;

        self.drained(&file)
    }

    fn syncs(&self, open: u64) -> Answer<()> {
        let file = self.file(open)?;

        self.drained(&file)?;

        if !file.sftp.can.fsync {
            return Ok(());
        }

        let asked = file.sftp.fsync(&file.handle);

        file.sftp.wait_for_work(asked).and_then(sftp::done)
    }

    fn closes(&self, open: u64) -> Answer<()> {
        let file = self.opened.lock().files.remove(&open).ok_or(Errno::BADF)?;
        let drained = self.drained(&file);

        file.sftp.close(&file.handle);
        drained
    }

    fn copies(&self, from: (u64, u64), to: (u64, u64), length: u64) -> Answer<u64> {
        const MOST_AT_ONCE: u64 = 16 << 20;

        let (source, from_offset) = (self.file(from.0)?, from.1);
        let (target, to_offset) = (self.file(to.0)?, to.1);

        if !source.sftp.can.copy_data || !Arc::ptr_eq(&source.sftp, &target.sftp) {
            return Err(Errno::OPNOTSUPP);
        }

        self.drained(&source)?;
        self.drained(&target)?;

        let asked = source.sftp.fstat(&source.handle);
        let size = sftp::attrs(source.sftp.get(asked)?)?.size.unwrap_or(0);
        let length = length
            .min(MOST_AT_ONCE)
            .min(size.saturating_sub(from_offset));

        if length == 0 {
            return Ok(0);
        }

        let asked = source.sftp.copy_data(
            (&source.handle, from_offset),
            length,
            (&target.handle, to_offset),
        );
        let copied = source.sftp.wait_for_work(asked).and_then(sftp::done);

        self.is_written(target.number);
        copied.map_err(|errno| self.why_not_written(&source.sftp, errno))?;
        Ok(length)
    }

    fn opens_a_folder(&self, number: u64) -> Answer<u64> {
        let path = self.path_of(number)?;

        self.link.sftp()?;

        let known = self.listings.lock().fresh(&path);
        let listing = match known {
            Some(listing) => listing,
            None => self.fetched(&path)?,
        };
        let open = self.last_open.fetch_add(1, Ordering::Relaxed) + 1;
        let folder = OpenFolder {
            number,
            path,
            listing: Mutex::new(Opening {
                listing,
                is_unread: true,
            }),
        };

        self.opened.lock().folders.insert(open, Arc::new(folder));
        Ok(open)
    }

    fn lists(&self, open: u64, offset: u64, is_counted: bool, take: Take) -> Answer<()> {
        let folder = self
            .opened
            .lock()
            .folders
            .get(&open)
            .cloned()
            .ok_or(Errno::BADF)?;
        let listing = {
            let mut opening = folder.listing.lock();

            if offset == 0 && !opening.is_unread {
                opening.listing = self.fetched(&folder.path)?;
            }

            opening.is_unread = false;
            Arc::clone(&opening.listing)
        };
        let of_itself = About {
            number: folder.number,
            kind: Kind::Folder,
            size: 0,
            mode: 0o755,
            read: 0,
            changed: 0,
        };
        let dots = [".", ".."];

        for place in offset as usize..listing.entries.len() + dots.len() {
            let next = place as u64 + 1;

            if let Some(dot) = dots.get(place) {
                if take(OsStr::new(dot), next, &of_itself) {
                    break;
                }

                continue;
            }

            let entry = &listing.entries[place - dots.len()];
            let name = OsStr::from_bytes(&entry.name);
            let path = folder.path.join(name);
            let number = if is_counted {
                self.nodes.lock().looked_up(path)
            } else {
                self.nodes.lock().number_of(&path).unwrap_or(NOT_LOOKED_UP)
            };

            if take(name, next, &about(number, entry.attrs)) {
                if is_counted {
                    self.nodes.lock().forgets(number, 1);
                }

                break;
            }
        }

        Ok(())
    }

    fn closes_a_folder(&self, open: u64) {
        self.opened.lock().folders.remove(&open);
    }

    fn measures(&self, number: u64) -> Answer<Room> {
        const MANY_ROOMS: usize = 16;

        let path = self.path_of(number).unwrap_or_default();
        let kept = self.rooms.lock();

        if let Some((got, room)) = kept.get(&path).copied()
            && got.elapsed() < KEPT
        {
            return Ok(room);
        }

        drop(kept);

        let asked = self
            .link
            .sftp()
            .ok()
            .filter(|sftp| sftp.can.statvfs)
            .and_then(|sftp| sftp.room(&self.afar(&path)).ok());

        if let Some(room) = asked {
            let mut kept = self.rooms.lock();

            if kept.len() >= MANY_ROOMS {
                kept.retain(|_, (got, _)| got.elapsed() < KEPT);
            }

            kept.insert(path, (Instant::now(), room));
        }

        Ok(asked.unwrap_or(Room {
            block: 512,
            unit: 512,
            longest_name: 255,
            ..Room::default()
        }))
    }

    fn settles(&self) {
        let files: Vec<Arc<OpenFile>> = self.opened.lock().files.values().cloned().collect();

        for file in files {
            if let Err(errno) = self.drained(&file) {
                eprintln!("vde-afar: not all was written: {errno}");
            }
        }
    }
}

fn about(number: u64, attrs: Attrs) -> About {
    const TYPE: u32 = 0o170_000;
    const FOLDER: u32 = 0o040_000;
    const PLAIN: u32 = 0o100_000;
    const LINK: u32 = 0o120_000;
    const UNTOLD_MODE: u32 = 0o644;

    let permissions = attrs.permissions.unwrap_or(PLAIN | UNTOLD_MODE);
    let kind = match permissions & TYPE {
        FOLDER => Kind::Folder,
        LINK => Kind::Link,
        PLAIN | 0 => Kind::File,
        _ => Kind::Other,
    };
    let (read, changed) = attrs.times.unwrap_or_default();

    About {
        number,
        kind,
        size: attrs.size.unwrap_or(0).min(i64::MAX as u64),
        mode: (permissions & 0o7777) as u16,
        read,
        changed,
    }
}

#[cfg(test)]
mod tests {
    use std::{
        ffi::{OsStr, OsString},
        fs,
        os::unix::fs::{MetadataExt, PermissionsExt, symlink},
        path::{Path, PathBuf},
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
    };

    use rustix::io::Errno;
    use vde_shares::Unreached;

    use super::Tree;
    use crate::{
        link::{Dials, Link},
        served::{About, Change, Kind, Moment, Replacing, Served, TOP},
        sftp::{Opens, Sftp},
        stand_in::{Folder, Says, Server, made_up, tree_of},
    };

    const READS: Opens = Opens {
        is_read: true,
        is_written: false,
        appends: false,
        creates: false,
        truncates: false,
        must_be_new: false,
    };
    const WRITES: Opens = Opens {
        is_read: false,
        is_written: true,
        appends: false,
        creates: false,
        truncates: false,
        must_be_new: false,
    };

    fn name(name: &str) -> &OsStr {
        OsStr::new(name)
    }

    fn a_tree(folder: &Folder) -> (Server, Tree) {
        let (server, sftp) = Server::started();

        (server, tree_of(sftp, folder.path()))
    }

    fn listed(tree: &Tree, number: u64) -> Vec<(String, About)> {
        let open = tree.opens_a_folder(number).unwrap();
        let mut listed = Vec::new();
        let mut offset = 0;

        loop {
            let before = listed.len();

            tree.lists(open, offset, true, &mut |name, next, about| {
                if listed.len() - before == 3 {
                    return true;
                }

                listed.push((name.to_string_lossy().into_owned(), *about));
                offset = next;
                false
            })
            .unwrap();

            if listed.len() == before {
                break;
            }
        }

        tree.closes_a_folder(open);
        listed.retain(|(name, _)| name != "." && name != "..");
        listed.sort_by(|one, other| one.0.cmp(&other.0));
        listed
    }

    fn names(tree: &Tree, number: u64) -> Vec<String> {
        listed(tree, number)
            .into_iter()
            .map(|(name, _)| name)
            .collect()
    }

    fn pattern(length: usize) -> Vec<u8> {
        (0..length)
            .map(|place| (place * 7 + place / 251) as u8)
            .collect()
    }

    #[test]
    fn a_folder_is_listed_with_what_each_thing_in_it_is() {
        let folder = Folder::new("listed");
        let (_server, tree) = a_tree(&folder);

        fs::create_dir(folder.path().join("sub")).unwrap();
        fs::write(folder.path().join("a b"), "hello").unwrap();
        symlink("a b", folder.path().join("link")).unwrap();

        for number in 0..300 {
            fs::write(folder.path().join("sub").join(format!("{number:03}")), "").unwrap();
        }

        let all = listed(&tree, TOP);
        let kinds: Vec<(&str, Kind, u64)> = all
            .iter()
            .map(|(name, about)| (name.as_str(), about.kind, about.size))
            .collect();

        assert_eq!(kinds[0], ("a b", Kind::File, 5));
        assert_eq!(kinds[1].1, Kind::Link);
        assert_eq!(kinds[2].1, Kind::Folder);

        let sub = all[2].1.number;

        assert_eq!(tree.looks_up(TOP, name("sub")).unwrap().number, sub);
        assert_eq!(listed(&tree, sub).len(), 300);
        assert_eq!(tree.looks_up(sub, name("007")).unwrap().size, 0);
        assert_eq!(tree.looks_up(sub, name("x")), Err(Errno::NOENT));
    }

    #[test]
    fn a_folder_that_may_not_be_read_fails_as_it_is_opened_and_is_not_shown_empty() {
        let folder = Folder::new("shut");
        let (_server, tree) = a_tree(&folder);
        let shut = folder.path().join("shut");

        fs::create_dir(&shut).unwrap();
        fs::set_permissions(&shut, fs::Permissions::from_mode(0o000)).unwrap();

        let number = tree.looks_up(TOP, name("shut")).unwrap().number;
        let opened = tree.opens_a_folder(number);

        fs::set_permissions(&shut, fs::Permissions::from_mode(0o700)).unwrap();

        assert_eq!(opened, Err(Errno::ACCESS));
    }

    #[test]
    fn a_folder_that_is_read_again_from_its_start_shows_what_is_in_it_now() {
        let folder = Folder::new("rewound");
        let (_server, tree) = a_tree(&folder);
        let open = tree.opens_a_folder(TOP).unwrap();

        let count = || {
            let mut count = 0;

            tree.lists(open, 0, false, &mut |_, _, _| {
                count += 1;
                false
            })
            .unwrap();
            count
        };

        assert_eq!(count(), 2);

        fs::write(folder.path().join("late"), "").unwrap();

        assert_eq!(count(), 3);
    }

    #[test]
    fn a_large_file_is_written_and_read_back_piece_by_piece_and_from_anywhere() {
        let folder = Folder::new("large");
        let (_server, tree) = a_tree(&folder);
        let data = pattern(9 << 20);
        let (about, open) = tree.creates(TOP, name("big"), 0o640, WRITES).unwrap();

        for (place, part) in data.chunks(128 << 10).enumerate() {
            let at = (place * (128 << 10)) as u64;

            assert_eq!(tree.writes(open, at, part), Ok(part.len() as u32));
        }

        tree.flushes(open).unwrap();
        tree.syncs(open).unwrap();
        tree.closes(open).unwrap();

        let there = folder.path().join("big");

        assert_eq!(fs::read(&there).unwrap(), data);
        assert_eq!(fs::metadata(&there).unwrap().mode() & 0o777, 0o640);
        assert_eq!(
            tree.tells(about.number, None).unwrap().size,
            data.len() as u64
        );

        let open = tree.opens(about.number, READS).unwrap();
        let mut read = Vec::new();

        loop {
            let piece = tree.reads(open, read.len() as u64, 128 << 10).unwrap();

            if piece.is_empty() {
                break;
            }

            read.extend(piece);
        }

        assert_eq!(read, data);

        for (offset, size) in [
            (5 << 20, 4096),
            (17, 1),
            (data.len() - 10, 4096),
            (0, 300_000),
        ] {
            let end = data.len().min(offset + size);

            assert_eq!(
                tree.reads(open, offset as u64, size as u32).unwrap(),
                data[offset..end],
                "{offset}"
            );
        }

        tree.closes(open).unwrap();
    }

    #[test]
    fn a_file_that_grows_on_the_other_computer_is_read_to_its_new_end() {
        let folder = Folder::new("grows");
        let (_server, tree) = a_tree(&folder);
        let there = folder.path().join("log");

        fs::write(&there, "one").unwrap();

        let about = tree.looks_up(TOP, name("log")).unwrap();
        let open = tree.opens(about.number, READS).unwrap();

        assert_eq!(tree.reads(open, 0, 4096).unwrap(), b"one");

        fs::write(&there, "onetwo").unwrap();

        assert_eq!(tree.reads(open, 3, 4096).unwrap(), b"two");
    }

    #[test]
    fn what_was_written_is_read_back_at_once_over_the_same_handle_and_another() {
        let folder = Folder::new("coherent");
        let (_server, tree) = a_tree(&folder);

        fs::write(folder.path().join("a"), "before").unwrap();

        let about = tree.looks_up(TOP, name("a")).unwrap();
        let reader = tree.opens(about.number, READS).unwrap();
        let writer = tree.opens(about.number, WRITES).unwrap();

        assert_eq!(tree.reads(reader, 0, 100).unwrap(), b"before");

        tree.writes(writer, 0, b"after and longer").unwrap();

        assert_eq!(tree.reads(reader, 0, 100).unwrap(), b"after and longer");
        assert_eq!(tree.tells(about.number, None).unwrap().size, 16);
    }

    #[test]
    fn folders_and_files_are_made_moved_and_removed_and_each_refusal_says_why() {
        let folder = Folder::new("changed");
        let (_server, tree) = a_tree(&folder);
        let made = tree.makes_a_folder(TOP, name("d"), 0o750).unwrap();

        assert_eq!((made.kind, made.mode), (Kind::Folder, 0o750));
        assert_eq!(
            tree.makes_a_folder(TOP, name("d"), 0o750),
            Err(Errno::EXIST)
        );

        let file = tree.makes_a_file(made.number, name("f"), 0o600).unwrap();

        assert_eq!(
            tree.makes_a_file(made.number, name("f"), 0o600),
            Err(Errno::EXIST)
        );
        assert_eq!(tree.removes_a_folder(TOP, name("d")), Err(Errno::NOTEMPTY));
        assert_eq!(names(&tree, made.number), ["f"]);

        tree.renames(
            (made.number, name("f")),
            (TOP, name("g")),
            Replacing::Replaces,
        )
        .unwrap();

        assert_eq!(names(&tree, made.number), Vec::<String>::new());
        assert_eq!(names(&tree, TOP), ["d", "g"]);
        assert_eq!(tree.tells(file.number, None).unwrap().kind, Kind::File);

        tree.removes_a_folder(TOP, name("d")).unwrap();
        tree.removes_a_file(TOP, name("g")).unwrap();

        assert_eq!(names(&tree, TOP), Vec::<String>::new());
        assert_eq!(tree.tells(file.number, None), Err(Errno::NOENT));
        assert_eq!(tree.removes_a_file(TOP, name("g")), Err(Errno::NOENT));
    }

    #[test]
    fn a_file_that_was_removed_is_still_read_while_it_is_open() {
        let folder = Folder::new("removed");
        let (_server, tree) = a_tree(&folder);

        fs::write(folder.path().join("a"), "kept").unwrap();

        let about = tree.looks_up(TOP, name("a")).unwrap();
        let open = tree.opens(about.number, READS).unwrap();

        tree.removes_a_file(TOP, name("a")).unwrap();

        assert_eq!(tree.reads(open, 0, 10).unwrap(), b"kept");
        assert_eq!(tree.tells(about.number, None).unwrap().size, 4);
    }

    #[test]
    fn a_name_is_taken_over_with_and_without_the_extension_and_neither_file_is_lost() {
        for has_the_extension in [true, false] {
            let folder = Folder::new(&format!("replaced-{has_the_extension}"));
            let (_server, mut sftp) = Server::started();

            sftp.can.posix_rename = has_the_extension;

            let tree = tree_of(sftp, folder.path());
            let at = |name: &str| folder.path().join(name);
            let renames = |from: &str, to: &str, replacing| {
                tree.renames((TOP, name(from)), (TOP, name(to)), replacing)
            };

            fs::write(at("new"), "new").unwrap();
            fs::write(at("old"), "old").unwrap();
            fs::create_dir(at("full")).unwrap();
            fs::write(at("full/in"), "").unwrap();
            fs::create_dir(at("empty")).unwrap();

            assert_eq!(
                renames("new", "old", Replacing::KeepsWhatIsThere),
                Err(Errno::EXIST)
            );
            assert_eq!(
                renames("new", "full", Replacing::Replaces),
                Err(Errno::ISDIR)
            );
            assert_eq!(
                renames("empty", "old", Replacing::Replaces),
                Err(Errno::NOTDIR)
            );
            assert_eq!(
                renames("empty", "full", Replacing::Replaces),
                Err(Errno::NOTEMPTY)
            );
            assert_eq!(renames("new", "old", Replacing::Swaps), Err(Errno::INVAL));
            assert_eq!(fs::read_to_string(at("old")).unwrap(), "old");
            assert_eq!(fs::read_to_string(at("new")).unwrap(), "new");
            assert!(at("full/in").is_file());

            assert_eq!(renames("new", "new", Replacing::Replaces), Ok(()));
            assert_eq!(renames("new", "old", Replacing::Replaces), Ok(()));
            assert_eq!(fs::read_to_string(at("old")).unwrap(), "new");
            assert_eq!(renames("full", "empty", Replacing::Replaces), Ok(()));
            assert!(at("empty/in").is_file());
            assert_eq!(names(&tree, TOP), ["empty", "old"]);
        }
    }

    #[test]
    fn a_link_leads_to_the_other_computer_or_nowhere() {
        let folder = Folder::new("links");
        let (_server, tree) = a_tree(&folder);
        let at = |name: &str| folder.path().join(name);
        let linked = |within: u64, link: &str| {
            let about = tree.looks_up(within, name(link)).unwrap();

            tree.reads_a_link(about.number)
        };

        fs::create_dir(at("d")).unwrap();
        fs::write(at("d/f"), "").unwrap();
        symlink("d/f", at("near")).unwrap();
        symlink(at("d/f"), at("d/whole")).unwrap();
        symlink("/etc/passwd", at("d/outside")).unwrap();
        symlink("../../etc/passwd", at("d/climbs")).unwrap();
        symlink(".", at("d/here")).unwrap();
        symlink("here/../f", at("d/through")).unwrap();
        symlink("here/../../../../../../etc/passwd", at("d/sly")).unwrap();

        let d = tree.looks_up(TOP, name("d")).unwrap().number;

        assert_eq!(linked(TOP, "near"), Ok(PathBuf::from("d/f")));
        assert_eq!(linked(d, "whole"), Ok(PathBuf::from("../d/f")));
        assert_eq!(linked(d, "outside"), Err(Errno::ACCESS));
        assert_eq!(linked(d, "climbs"), Err(Errno::ACCESS));
        assert_eq!(linked(d, "here"), Ok(PathBuf::from(".")));
        assert_eq!(linked(d, "through"), Ok(PathBuf::from("../f")));
        assert!(matches!(
            linked(d, "sly"),
            Err(Errno::ACCESS | Errno::NOENT | Errno::IO)
        ));
    }

    #[test]
    fn a_link_that_goes_through_others_is_told_as_where_it_truly_ends() {
        let folder = Folder::new("through");
        let (_server, tree) = a_tree(&folder);
        let at = |name: &str| folder.path().join(name);

        fs::create_dir_all(at("deep/er")).unwrap();
        fs::write(at("deep/f"), "").unwrap();
        symlink("deep/er", at("short")).unwrap();
        symlink("short/../f", at("link")).unwrap();

        let about = tree.looks_up(TOP, name("link")).unwrap();

        assert_eq!(tree.reads_a_link(about.number), Ok(PathBuf::from("deep/f")));
    }

    #[test]
    fn a_link_made_here_points_at_the_same_place_over_there() {
        let folder = Folder::new("linked");
        let (_server, tree) = a_tree(&folder);
        let at = |name: &str| folder.path().join(name);

        tree.makes_a_link(TOP, name("near"), Path::new("a/b"))
            .unwrap();
        tree.makes_a_link(TOP, name("whole"), Path::new("/run/mounted/a/b"))
            .unwrap();

        assert_eq!(fs::read_link(at("near")).unwrap(), Path::new("a/b"));
        assert_eq!(fs::read_link(at("whole")).unwrap(), at("a/b"));
        assert_eq!(
            tree.makes_a_link(TOP, name("near"), Path::new("c")),
            Err(Errno::EXIST)
        );

        fs::write(at("f"), "one").unwrap();

        let about = tree.looks_up(TOP, name("f")).unwrap();

        tree.links(about.number, TOP, name("g")).unwrap();

        assert_eq!(
            fs::metadata(at("g")).unwrap().ino(),
            fs::metadata(at("f")).unwrap().ino()
        );
    }

    #[test]
    fn size_rights_and_times_are_changed_over_there() {
        let folder = Folder::new("dressed");
        let (_server, tree) = a_tree(&folder);
        let there = folder.path().join("f");

        fs::write(&there, "123456").unwrap();

        let about = tree.looks_up(TOP, name("f")).unwrap();
        let change = Change {
            mode: Some(0o100_700),
            size: Some(2),
            changed: Some(Moment::At(1_000_000)),
            ..Change::default()
        };

        let changed = tree.changes(about.number, None, change).unwrap();
        let on_disk = fs::metadata(&there).unwrap();

        assert_eq!(
            (changed.size, changed.mode, changed.changed),
            (2, 0o700, 1_000_000)
        );
        assert_eq!(on_disk.permissions().mode() & 0o777, 0o700);
        assert_eq!(on_disk.mtime(), 1_000_000);

        let given = Change {
            person: Some(0),
            ..Change::default()
        };

        assert_eq!(tree.changes(about.number, None, given), Err(Errno::PERM));
    }

    #[test]
    fn a_copy_within_the_other_computer_stays_there() {
        let folder = Folder::new("copied");
        let (_server, tree) = a_tree(&folder);
        let data = pattern(300_000);

        fs::write(folder.path().join("from"), &data).unwrap();

        let about = tree.looks_up(TOP, name("from")).unwrap();
        let from = tree.opens(about.number, READS).unwrap();
        let (_, to) = tree.creates(TOP, name("to"), 0o600, WRITES).unwrap();

        assert_eq!(
            tree.copies((from, 0), (to, 0), 1 << 30),
            Ok(data.len() as u64)
        );
        assert_eq!(tree.copies((from, data.len() as u64), (to, 0), 100), Ok(0));
        assert_eq!(fs::read(folder.path().join("to")).unwrap(), data);
    }

    #[test]
    fn how_much_room_there_is_is_asked_of_the_other_computer() {
        let folder = Folder::new("room");
        let (_server, tree) = a_tree(&folder);
        let room = tree.measures(TOP).unwrap();
        let here = rustix::fs::statvfs(folder.path()).unwrap();

        assert_eq!(room.blocks, here.f_blocks);
        assert_eq!(u64::from(room.unit), here.f_frsize);
    }

    struct Again {
        dialled: Arc<AtomicUsize>,
    }

    impl Dials for Again {
        fn dials(&self) -> Result<Sftp, crate::link::DialFailure> {
            if self.dialled.fetch_add(1, Ordering::SeqCst) == 0 {
                let (server, sftp) = Server::started();

                std::mem::forget(server);
                Ok(sftp)
            } else {
                Err(crate::link::DialFailure::GiveUp(Unreached::Refused {
                    host: "box".to_owned(),
                }))
            }
        }
    }

    #[test]
    fn a_line_that_broke_is_made_again_once_by_itself_and_then_the_folder_says_so() {
        let folder = Folder::new("again");
        let (server, sftp) = Server::started();
        let dialled = Arc::new(AtomicUsize::new(0));
        let again = Again {
            dialled: Arc::clone(&dialled),
        };

        let tree = Tree::new(
            Link::new(sftp, again),
            folder.path().to_path_buf(),
            PathBuf::from("/run/mounted"),
        );

        fs::write(folder.path().join("a"), "a").unwrap();

        let about = tree.looks_up(TOP, name("a")).unwrap();
        let open = tree.opens(about.number, READS).unwrap();

        server.dies();

        let opened = |tree: &Tree| tree.opens(about.number, READS).map(|_| ());

        while opened(&tree) == Err(Errno::NOTCONN) && dialled.load(Ordering::SeqCst) == 0 {}

        assert_eq!(opened(&tree), Ok(()));
        assert_eq!(dialled.load(Ordering::SeqCst), 1);
        assert_eq!(tree.reads(open, 0, 1), Err(Errno::NOTCONN));

        tree.hangs_up();

        assert_eq!(opened(&tree), Err(Errno::NOTCONN));
        assert_eq!(opened(&tree), Err(Errno::NOTCONN));
        assert_eq!(tree.opens_a_folder(TOP), Err(Errno::NOTCONN));
        assert_eq!(tree.measures(TOP).map(|room| room.blocks), Ok(0));
        assert_eq!(dialled.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn names_that_are_ways_are_left_out_of_what_a_hostile_server_lists() {
        let mut listed_already = false;

        let sftp = made_up(move |asked| match asked.kind {
            11 => Says::Handle,

            12 if !listed_already => {
                listed_already = true;
                Says::Names(
                    [
                        "..",
                        ".",
                        "a/b",
                        "/etc",
                        "x\0y",
                        "",
                        "../../.ssh",
                        "fine",
                        "fine",
                    ]
                    .into_iter()
                    .map(|name| (name.as_bytes().to_vec(), 0o100_644, 1))
                    .collect(),
                )
            }

            4 => Says::Status(0),
            _ => Says::Status(1),
        });
        let tree = tree_of(sftp, Path::new("/"));

        assert_eq!(names(&tree, TOP), ["fine"]);
        assert_eq!(
            tree.looks_up(TOP, &OsString::from("a/b")),
            Err(Errno::INVAL)
        );
        assert_eq!(tree.looks_up(TOP, name("..")), Err(Errno::INVAL));
    }

    #[test]
    fn a_hostile_server_that_lists_without_end_is_stopped() {
        for names in [Vec::new(), vec![(b"a".to_vec(), 0o100_644, 1); 4096]] {
            let sftp = made_up(move |asked| match asked.kind {
                11 => Says::Handle,
                12 => Says::Names(names.clone()),
                _ => Says::Status(0),
            });
            let tree = tree_of(sftp, Path::new("/"));
            let opened = tree.opens_a_folder(TOP).map(|_| ());

            assert!(
                matches!(opened, Ok(()) | Err(Errno::OVERFLOW)),
                "{opened:?}"
            );
        }
    }

    #[test]
    fn what_a_hostile_server_says_a_link_points_at_never_leaves_the_mount() {
        for (target, led) in [
            (&b"/etc/shadow"[..], Some("etc/shadow")),
            (b"../../../home", None),
            (b"a/../../../../home", None),
            (b"a\0b", None),
            (b"", None),
        ] {
            let sftp = made_up(move |asked| match asked.kind {
                7 => Says::Attrs(0o120_777, 0),
                19 => Says::Names(vec![(target.to_vec(), 0o120_777, 0)]),
                16 => Says::Names(vec![(b"/x/../../home".to_vec(), 0o040_755, 0)]),
                _ => Says::Status(4),
            });
            let tree = tree_of(sftp, Path::new("/"));
            let about = tree.looks_up(TOP, name("link")).unwrap();

            assert_eq!(
                tree.reads_a_link(about.number).ok(),
                led.map(PathBuf::from),
                "{target:?}"
            );
        }
    }

    #[test]
    fn more_data_than_was_asked_for_and_sizes_beyond_all_are_not_believed() {
        let sftp = made_up(|asked| match asked.kind {
            7 | 17 => Says::Attrs(0o100_644, u64::MAX),
            3 => Says::Handle,
            5 => Says::Data(vec![0; 40_000]),
            _ => Says::Status(0),
        });
        let tree = tree_of(sftp, Path::new("/"));
        let about = tree.looks_up(TOP, name("f")).unwrap();

        assert_eq!(about.size, i64::MAX as u64);

        let open = tree.opens(about.number, READS).unwrap();

        assert_eq!(tree.reads(open, 0, 4096), Err(Errno::IO));
    }

    #[test]
    fn counts_that_are_not_borne_out_cut_the_line_and_hurt_nothing() {
        for rest in [
            u32::MAX.to_be_bytes().to_vec(),
            [1_u32.to_be_bytes(), u32::MAX.to_be_bytes()].concat(),
        ] {
            let sftp = made_up(move |_| Says::Raw(104, rest.clone()));
            let tree = tree_of(sftp, Path::new("/"));

            assert_eq!(tree.opens_a_folder(TOP), Err(Errno::NOTCONN));
        }
    }

    #[test]
    fn a_hostile_folder_with_a_device_or_a_pipe_offers_nothing_to_open() {
        let sftp = made_up(|asked| match asked.kind {
            7 => Says::Attrs(0o010_644, 0),
            _ => Says::Status(4),
        });
        let tree = tree_of(sftp, Path::new("/"));

        assert_eq!(tree.looks_up(TOP, name("pipe")).unwrap().kind, Kind::Other);
    }
}
