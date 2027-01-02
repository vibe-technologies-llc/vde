use std::{
    env,
    ffi::{OsStr, OsString},
    fs::{self, File},
    io::{self, Read, Write},
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::{Component, Path, PathBuf},
};

use jiff::{ZonedDateTime, civil::DateTime, tz::TimeZone};
use parking_lot::Mutex;
use rustix::{
    fs::{
        AtFlags, CWD, FileType, Gid, Mode, OFlags, RenameFlags, ResolveFlags, Uid, chownat,
        mkdirat, openat2, renameat, renameat_with, statat, unlinkat,
    },
    io::Errno,
    process::{geteuid, getuid},
};
use serde::{Deserialize, Serialize};
use vde_core::{address_of, path_of};

use crate::{
    copying::{LONGEST_NAME, fitted_name, numbered_names},
    error::{Error, Result},
    held::{Held, Spot, opened, without_links_above},
    mounts::Mounts,
    said, state,
};

const FILES: &str = "files";
const INFO: &str = "info";
const INFO_ENDING: &str = ".trashinfo";
const IN_THE_BIN: usize = LONGEST_NAME - INFO_ENDING.len();
const ONLY_THEIRS: Mode = Mode::RWXU;
const FILE_MODE: Mode = Mode::RUSR.union(Mode::WUSR);
const DIR_FLAGS: OFlags = OFlags::RDONLY
    .union(OFlags::DIRECTORY)
    .union(OFlags::CLOEXEC);
const BENEATH: ResolveFlags = ResolveFlags::NO_SYMLINKS.union(ResolveFlags::BENEATH);
const MOST_OF_A_NOTE: u64 = 64 << 10;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Place {
    Own {
        home: PathBuf,
    },
    Theirs {
        home: PathBuf,
        trash: PathBuf,
        group: u32,
    },
    Nobody,
    NotKnown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bin {
    place: Place,
    person: u32,
    remembers: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Binned {
    #[serde(with = "said::path")]
    pub file: PathBuf,
    #[serde(with = "said::path")]
    pub was_at: PathBuf,
}

#[derive(Debug)]
pub(crate) struct Notes(File);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lies {
    pub files: PathBuf,
    pub known_by: (u64, u64),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct About {
    pub was_at: PathBuf,
    pub since: Option<i64>,
}

impl Notes {
    pub fn forget(&self, name: &OsStr) {
        let _ = unlinkat(&self.0, info_name_of(name), AtFlags::empty());
    }
}

impl Bin {
    pub fn of_the_person() -> Self {
        let home = env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| Some(env::home_dir()?.join(".local/share")))
            .unwrap_or_default()
            .join("Trash");

        Self::at(home).remembering(state::place_of("bins"))
    }

    pub(crate) fn remembering(self, remembers: Option<PathBuf>) -> Self {
        Self { remembers, ..self }
    }

    pub fn at(home: PathBuf) -> Self {
        Self {
            place: Place::Own { home },
            person: getuid().as_raw(),
            remembers: None,
        }
    }

    pub fn in_their_home(home: PathBuf, person: u32, group: u32) -> Self {
        let trash = home.join(".local/share/Trash");

        Self {
            place: Place::Theirs { home, trash, group },
            person,
            remembers: None,
        }
    }

    pub fn in_passwd(person: u32, known: &str) -> Self {
        match person_in(person, known) {
            Some((group, home)) => Self::in_their_home(home, person, group),
            None => Self::not_known(person),
        }
    }

    pub fn of_the_asker() -> Self {
        let Some(person) = env::var("PKEXEC_UID")
            .ok()
            .and_then(|person| person.parse().ok())
        else {
            return Self::nobody();
        };
        let known = fs::read_to_string("/etc/passwd").unwrap_or_default();

        Self::in_passwd(person, &known)
    }

    pub fn nobody() -> Self {
        Self {
            place: Place::Nobody,
            person: 0,
            remembers: None,
        }
    }

    fn not_known(person: u32) -> Self {
        Self {
            place: Place::NotKnown,
            person,
            remembers: None,
        }
    }

    pub fn files(&self) -> PathBuf {
        match &self.place {
            Place::Own { home } => home.join(FILES),
            Place::Theirs { trash, .. } => trash.join(FILES),
            Place::Nobody | Place::NotKnown => PathBuf::new(),
        }
    }

    pub fn holds_something(&self) -> bool {
        let holds = |folder: &Path| fs::read_dir(folder).is_ok_and(|mut all| all.next().is_some());

        let holds_on_a_drive = || {
            Mounts::now()
                .that_answer()
                .flat_map(|top| self.on_the_drive(top))
                .any(|lies| holds(&lies.files))
        };

        holds(&self.files()) || self.is_one_with_those_of_drives() && holds_on_a_drive()
    }

    pub(crate) fn is_one_with_those_of_drives(&self) -> bool {
        matches!(self.place, Place::Own { .. })
    }

    pub(crate) fn on_the_drive(&self, top: &Path) -> Vec<Lies> {
        let person = self.person.to_string();

        [
            top.join(".Trash").join(&person),
            top.join(format!(".Trash-{person}")),
        ]
        .into_iter()
        .filter_map(|root| {
            let (files, _) = self.open_existing_mount_bin(top, &root).ok()?;
            let about = files.metadata().ok()?;

            (about.uid() == self.person).then(|| Lies {
                files: root.join(FILES),
                known_by: (about.dev(), about.ino()),
            })
        })
        .collect()
    }

    pub(crate) fn tops_in_mind(&self) -> Vec<PathBuf> {
        self.remembers
            .as_deref()
            .and_then(|known| fs::read_to_string(known).ok())
            .unwrap_or_default()
            .lines()
            .filter_map(path_of)
            .collect()
    }

    pub fn keep_in_mind(&self, binned: &Binned) {
        const MOST: usize = 200;
        static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

        let root = binned.file.parent().and_then(Path::parent);

        let (Some(known), Some(top)) = (
            &self.remembers,
            root.filter(|root| is_of_a_drive(root)).and_then(top_of),
        ) else {
            return;
        };

        if Mounts::now().is_mounted_at(top) {
            return;
        }

        let _alone = ONE_AT_A_TIME.lock();
        let mut tops = self.tops_in_mind();

        if tops.iter().any(|known| known == top) {
            return;
        }

        tops.push(top.to_path_buf());

        let text: String = tops[tops.len().saturating_sub(MOST)..]
            .iter()
            .map(|top| format!("{}\n", address_of(top)))
            .collect();

        let _ = state::keep(known, &text);
    }

    pub fn prepare(&self) -> Result<()> {
        match &self.place {
            Place::Own { home } => self.open_own_bin(home, true).map(|_| ()),
            Place::Theirs { home, .. } => self.open_theirs_home_bin(home, true).map(|_| ()),
            Place::Nobody => Err(Error::NobodyAsks),
            Place::NotKnown => Err(Error::NotKnownPerson {
                person: self.person,
            }),
        }
    }

    pub fn take(&self, path: &Path) -> Result<Binned> {
        let settled = without_links_above(path).map_err(|source| Error::NotBinned {
            path: path.to_path_buf(),
            source,
        })?;

        self.take_from(path, &settled)
    }

    pub(crate) fn take_from(&self, path: &Path, settled: &Path) -> Result<Binned> {
        let refused = |source| Error::NotBinned {
            path: path.to_path_buf(),
            source,
        };
        let source = Spot::at(settled).map_err(refused)?;

        let about = source
            .held()
            .and_then(|held| held.about())
            .map_err(refused)?;
        let (root, below, files_fd, info_fd) = self.root_for(settled, about.dev(), path)?;

        let (target_name, info_name) = self
            .claimed(
                &files_fd,
                &info_fd,
                source.name(),
                about.is_dir(),
                path,
                below,
            )
            .map_err(refused)?;

        if let Err(source) = move_between(source.folder(), source.name(), &files_fd, &target_name) {
            let _ = unlinkat(&info_fd, &info_name, AtFlags::empty());

            return Err(refused(source));
        }

        let binned = Binned {
            file: root.join(FILES).join(target_name),
            was_at: path.to_path_buf(),
        };

        self.keep_in_mind(&binned);
        Ok(binned)
    }

    pub fn about(&self, file: &Path) -> Result<About> {
        let (_, info_fd) = self.existing_root_for(file)?;
        let name = file.file_name().ok_or_else(|| Error::NotKnownWhere {
            path: file.to_path_buf(),
        })?;
        let info_name = info_name_of(name);

        let opened = match openat2(
            &info_fd,
            &info_name,
            OFlags::RDONLY | OFlags::NONBLOCK | OFlags::CLOEXEC,
            Mode::empty(),
            BENEATH,
        ) {
            Ok(fd) => File::from(fd),

            Err(errno) if self.is_theirs() && is_unsafe_errno(errno) => {
                return Err(Error::UnsafeBin {
                    path: info_of(file),
                });
            }

            Err(_) => {
                return Err(Error::NotKnownWhere {
                    path: file.to_path_buf(),
                });
            }
        };
        let text = note_in(opened).ok_or_else(|| Error::NotKnownWhere {
            path: file.to_path_buf(),
        })?;

        parse_about(file, &text).ok_or_else(|| Error::NotKnownWhere {
            path: file.to_path_buf(),
        })
    }

    pub fn put_back(&self, binned: &Binned) -> Result<PathBuf> {
        self.put_back_into(binned, |folder| {
            let refused = |source| Error::written(&binned.was_at, source);

            fs::create_dir_all(folder).map_err(refused)?;
            fs::canonicalize(folder).map_err(refused)
        })
    }

    pub(crate) fn put_back_into(
        &self,
        binned: &Binned,
        settles: impl FnOnce(&Path) -> Result<PathBuf>,
    ) -> Result<PathBuf> {
        let refused = |source| Error::written(&binned.was_at, source);
        let (files_fd, info_fd) = self.existing_root_for(&binned.file)?;
        let binned_name = binned
            .file
            .file_name()
            .ok_or_else(|| refused(io::ErrorKind::InvalidInput.into()))?;
        let orig_name = binned
            .was_at
            .file_name()
            .ok_or_else(|| refused(io::ErrorKind::InvalidInput.into()))?;
        let folder = binned.was_at.parent().unwrap_or(Path::new("/"));
        let drive = binned
            .file
            .parent()
            .and_then(Path::parent)
            .filter(|root| is_of_a_drive(root))
            .and_then(top_of);

        if drive.is_some_and(|top| !stays_on(folder, top)) {
            return Err(refused(io::ErrorKind::PermissionDenied.into()));
        }

        let dest_folder = settles(folder)?;
        let dest_fd = opened(&dest_folder, OFlags::RDONLY | OFlags::DIRECTORY).map_err(refused)?;
        let is_a_folder = statat(&files_fd, binned_name, AtFlags::SYMLINK_NOFOLLOW)
            .is_ok_and(|about| FileType::from_raw_mode(about.st_mode) == FileType::Directory);

        let target_name = if statat(&dest_fd, orig_name, AtFlags::SYMLINK_NOFOLLOW).is_ok() {
            numbered_names(orig_name, is_a_folder, LONGEST_NAME)
                .find(|candidate| statat(&dest_fd, candidate, AtFlags::SYMLINK_NOFOLLOW).is_err())
                .unwrap_or_else(|| orig_name.to_os_string())
        } else {
            orig_name.to_os_string()
        };

        move_between(&files_fd, binned_name, &dest_fd, &target_name).map_err(refused)?;

        let _ = unlinkat(&info_fd, info_name_of(binned_name), AtFlags::empty());

        Ok(folder.join(target_name))
    }

    pub(crate) fn notes_beside(&self, file: &Path) -> Option<Notes> {
        let (_, info_fd) = self.existing_root_for(file).ok()?;

        Some(Notes(info_fd))
    }

    fn is_theirs(&self) -> bool {
        matches!(self.place, Place::Theirs { .. })
    }

    fn group_to_give(&self) -> Option<u32> {
        match self.place {
            Place::Theirs { group, .. } if geteuid().as_raw() != self.person => Some(group),
            _ => None,
        }
    }

    fn claimed(
        &self,
        files_fd: &File,
        info_fd: &File,
        name: &OsStr,
        is_a_folder: bool,
        path: &Path,
        below: Option<&Path>,
    ) -> io::Result<(OsString, OsString)> {
        let said = address_of(below.unwrap_or(path)).split_off("file://".len());
        let when = ZonedDateTime::now().strftime("%Y-%m-%dT%H:%M:%S");
        let text = format!("[Trash Info]\nPath={said}\nDeletionDate={when}\n");

        let first = fitted_name(name, is_a_folder, IN_THE_BIN);

        for candidate in [first]
            .into_iter()
            .chain(numbered_names(name, is_a_folder, IN_THE_BIN))
        {
            if statat(files_fd, &candidate, AtFlags::SYMLINK_NOFOLLOW).is_ok() {
                continue;
            }

            let info_name = info_name_of(&candidate);

            match openat2(
                info_fd,
                &info_name,
                OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::CLOEXEC,
                FILE_MODE,
                BENEATH,
            ) {
                Ok(fd) => {
                    let mut opened = File::from(fd);

                    if let Err(source) = self.finish_info(&mut opened, text.as_bytes()) {
                        let _ = unlinkat(info_fd, &info_name, AtFlags::empty());

                        return Err(source);
                    }

                    return Ok((candidate, info_name));
                }

                Err(Errno::EXIST) => {}
                Err(error) => return Err(error.into()),
            }
        }

        Err(io::ErrorKind::AlreadyExists.into())
    }

    fn finish_info(&self, opened: &mut File, bytes: &[u8]) -> io::Result<()> {
        opened.write_all(bytes)?;

        if let Some(group) = self.group_to_give() {
            chownat(
                opened,
                "",
                Some(Uid::from_raw(self.person)),
                Some(Gid::from_raw(group)),
                AtFlags::EMPTY_PATH,
            )?;
        }

        Ok(())
    }

    fn root_for<'a>(
        &self,
        settled: &'a Path,
        device: u64,
        path: &Path,
    ) -> Result<(PathBuf, Option<&'a Path>, File, File)> {
        let refused = |source| Error::NotBinned {
            path: path.to_path_buf(),
            source,
        };
        let wrap = |error: Error| match error {
            Error::Written { source, .. } => refused(source),
            other => other,
        };

        match &self.place {
            Place::Nobody => Err(Error::NobodyAsks),

            Place::NotKnown => Err(Error::NotKnownPerson {
                person: self.person,
            }),

            Place::Own { home } => {
                let of_home = home
                    .ancestors()
                    .find_map(|folder| fs::metadata(folder).ok())
                    .map(|about| about.dev());

                if of_home == Some(device) {
                    let (files_fd, info_fd) = self.open_own_bin(home, true).map_err(wrap)?;

                    return Ok((home.clone(), None, files_fd, info_fd));
                }

                let (top, below) = mount_of(settled, device).map_err(refused)?;
                let (root, files_fd, info_fd) = self.open_mount_bin(top, true).map_err(wrap)?;

                Ok((root, below, files_fd, info_fd))
            }

            Place::Theirs { home, trash, .. } => {
                let home_fd = self.open_home_dir(home)?;
                let of_home = home_fd
                    .metadata()
                    .map_err(|_| Error::UnsafeBin { path: home.clone() })?
                    .dev();

                if of_home == device {
                    let (files_fd, info_fd) =
                        self.open_theirs_below(&home_fd, home, true).map_err(wrap)?;

                    return Ok((trash.clone(), None, files_fd, info_fd));
                }

                let (top, below) = mount_of(settled, device).map_err(refused)?;
                let (root, files_fd, info_fd) = self.open_mount_bin(top, true).map_err(wrap)?;

                Ok((root, below, files_fd, info_fd))
            }
        }
    }

    fn existing_root_for(&self, file: &Path) -> Result<(File, File)> {
        let bad = || {
            if self.is_theirs() {
                Error::UnsafeBin {
                    path: file.to_path_buf(),
                }
            } else {
                Error::NotKnownWhere {
                    path: file.to_path_buf(),
                }
            }
        };

        let files_dir = file.parent().filter(|parent| parent.ends_with(FILES));
        let root = files_dir.and_then(Path::parent).ok_or_else(bad);

        match &self.place {
            Place::Nobody => Err(Error::NobodyAsks),

            Place::NotKnown => Err(Error::NotKnownPerson {
                person: self.person,
            }),

            Place::Own { home } => {
                let root = root?;

                if root != home
                    && is_a_mount_root_for(root, self.person)
                    && let Some(top) = top_of(root)
                {
                    return self.open_existing_mount_bin(top, root).map_err(|_| bad());
                }

                self.open_own_bin(root, false).map_err(|_| bad())
            }

            Place::Theirs { home, trash, .. } => {
                let root = root?;

                if root == trash {
                    return self.open_theirs_home_bin(home, false);
                }

                if is_a_mount_root_for(root, self.person) {
                    let top = top_of(root).ok_or_else(bad)?;

                    return self.open_existing_mount_bin(top, root);
                }

                Err(Error::UnsafeBin {
                    path: root.to_path_buf(),
                })
            }
        }
    }

    fn open_home_dir(&self, home: &Path) -> Result<File> {
        let unsafe_bin = || Error::UnsafeBin {
            path: home.to_path_buf(),
        };
        let dir = opened(home, OFlags::RDONLY | OFlags::DIRECTORY).map_err(|_| unsafe_bin())?;

        let about = dir.metadata().map_err(|_| unsafe_bin())?;

        if about.uid() != self.person {
            return Err(unsafe_bin());
        }

        Ok(dir)
    }

    fn open_theirs_home_bin(&self, home: &Path, create: bool) -> Result<(File, File)> {
        let home_fd = self.open_home_dir(home)?;

        self.open_theirs_below(&home_fd, home, create)
    }

    fn open_theirs_below(&self, home_fd: &File, home: &Path, create: bool) -> Result<(File, File)> {
        let local = self.step_dir(home_fd, home, OsStr::new(".local"), create)?;
        let local_path = home.join(".local");

        let share = self.step_dir(&local, &local_path, OsStr::new("share"), create)?;
        let share_path = local_path.join("share");

        let trash = self.step_dir(&share, &share_path, OsStr::new("Trash"), create)?;
        let trash_path = share_path.join("Trash");

        let files_fd = self.step_dir(&trash, &trash_path, OsStr::new(FILES), create)?;
        let info_fd = self.step_dir(&trash, &trash_path, OsStr::new(INFO), create)?;

        Ok((files_fd, info_fd))
    }

    fn open_own_bin(&self, root: &Path, create: bool) -> Result<(File, File)> {
        let ancestor = root
            .ancestors()
            .find(|folder| fs::symlink_metadata(folder).is_ok())
            .ok_or_else(|| Error::written(root, io::ErrorKind::NotFound.into()))?;
        let mut dir = fs::canonicalize(ancestor)
            .and_then(|settled| opened(&settled, OFlags::RDONLY | OFlags::DIRECTORY))
            .map_err(|source| Error::written(ancestor, source))?;
        let mut current = ancestor.to_path_buf();

        if let Ok(rest) = root.strip_prefix(ancestor) {
            for part in rest.components() {
                let Component::Normal(name) = part else {
                    return Err(Error::written(root, io::ErrorKind::InvalidInput.into()));
                };

                dir = self.step_dir(&dir, &current, name, create)?;
                current.push(name);
            }
        }

        let files_fd = self.step_dir(&dir, &current, OsStr::new(FILES), create)?;
        let info_fd = self.step_dir(&dir, &current, OsStr::new(INFO), create)?;

        Ok((files_fd, info_fd))
    }

    fn open_mount_bin(&self, top: &Path, create: bool) -> Result<(PathBuf, File, File)> {
        const STICKY: u32 = 0o1000;

        let top_fd = opened(top, OFlags::RDONLY | OFlags::DIRECTORY).map_err(|source| {
            if self.is_theirs() {
                Error::UnsafeBin {
                    path: top.to_path_buf(),
                }
            } else {
                Error::written(top, source)
            }
        })?;
        let shared = openat2(&top_fd, ".Trash", DIR_FLAGS, Mode::empty(), BENEATH)
            .ok()
            .map(File::from)
            .filter(|dir| {
                dir.metadata()
                    .is_ok_and(|about| about.permissions().mode() & STICKY != 0)
            });

        let (own_fd, root) = if let Some(shared_fd) = shared {
            let shared_path = top.join(".Trash");
            let name = self.person.to_string();

            let own_fd = self.step_dir(&shared_fd, &shared_path, OsStr::new(&name), create)?;

            (own_fd, shared_path.join(name))
        } else {
            let name = format!(".Trash-{}", self.person);
            let own_fd = self.step_dir(&top_fd, top, OsStr::new(&name), create)?;

            (own_fd, top.join(name))
        };

        let files_fd = self.step_dir(&own_fd, &root, OsStr::new(FILES), create)?;
        let info_fd = self.step_dir(&own_fd, &root, OsStr::new(INFO), create)?;

        Ok((root, files_fd, info_fd))
    }

    fn open_existing_mount_bin(&self, top: &Path, root: &Path) -> Result<(File, File)> {
        const STICKY: u32 = 0o1000;

        let unsafe_bin = || Error::UnsafeBin {
            path: root.to_path_buf(),
        };
        let top_fd = opened(top, OFlags::RDONLY | OFlags::DIRECTORY).map_err(|_| unsafe_bin())?;

        let own_fd = if root.parent().is_some_and(|above| above.ends_with(".Trash")) {
            let shared_fd = openat2(&top_fd, ".Trash", DIR_FLAGS, Mode::empty(), BENEATH)
                .map(File::from)
                .map_err(|_| unsafe_bin())?;
            let is_sticky = shared_fd
                .metadata()
                .is_ok_and(|about| about.permissions().mode() & STICKY != 0);

            if !is_sticky {
                return Err(unsafe_bin());
            }

            let name = self.person.to_string();

            self.step_dir(&shared_fd, &top.join(".Trash"), OsStr::new(&name), false)?
        } else {
            let name = format!(".Trash-{}", self.person);

            self.step_dir(&top_fd, top, OsStr::new(&name), false)?
        };
        let files_fd = self.step_dir(&own_fd, root, OsStr::new(FILES), false)?;
        let info_fd = self.step_dir(&own_fd, root, OsStr::new(INFO), false)?;

        Ok((files_fd, info_fd))
    }

    fn step_dir(
        &self,
        parent: &File,
        parent_path: &Path,
        name: &OsStr,
        create: bool,
    ) -> Result<File> {
        let path = parent_path.join(name);
        let is_theirs = self.is_theirs();

        let map_open_err = |errno: Errno| {
            if is_theirs && is_unsafe_errno(errno) {
                Error::UnsafeBin { path: path.clone() }
            } else {
                Error::written(&path, errno.into())
            }
        };

        match openat2(parent, name, DIR_FLAGS, Mode::empty(), BENEATH) {
            Ok(fd) => {
                let dir = File::from(fd);

                if is_theirs && !is_owned_by(&dir, self.person) {
                    return Err(Error::UnsafeBin { path });
                }

                Ok(dir)
            }

            Err(Errno::NOENT) if create => {
                let created = match mkdirat(parent, name, ONLY_THEIRS) {
                    Ok(()) => true,
                    Err(Errno::EXIST) => false,
                    Err(errno) => return Err(Error::written(&path, errno.into())),
                };
                let dir = openat2(parent, name, DIR_FLAGS, Mode::empty(), BENEATH)
                    .map(File::from)
                    .map_err(map_open_err)?;

                if created && is_theirs && !is_empty(&dir) {
                    return Err(Error::UnsafeBin { path });
                }

                if created {
                    if let Some(group) = self.group_to_give()
                        && let Err(errno) = chownat(
                            &dir,
                            "",
                            Some(Uid::from_raw(self.person)),
                            Some(Gid::from_raw(group)),
                            AtFlags::EMPTY_PATH,
                        )
                    {
                        let _ = unlinkat(parent, name, AtFlags::REMOVEDIR);

                        return Err(Error::written(&path, errno.into()));
                    }
                } else if is_theirs && !is_owned_by(&dir, self.person) {
                    return Err(Error::UnsafeBin { path });
                }

                Ok(dir)
            }

            Err(errno) => Err(map_open_err(errno)),
        }
    }
}

pub fn holds(folder: &Path) -> bool {
    folder.ends_with(FILES)
        && folder
            .parent()
            .is_some_and(|root| root.join(INFO).is_dir() && is_a_root(root))
}

pub(crate) fn is_named_as_one(folder: &Path) -> bool {
    let is_on_a_drive = folder.ends_with(FILES) && folder.parent().is_some_and(is_of_a_drive);

    is_on_a_drive || folder == Bin::of_the_person().files()
}

pub fn about(file: &Path) -> Option<About> {
    let note = openat2(
        CWD,
        info_of(file),
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
        ResolveFlags::empty(),
    )
    .ok()?;

    parse_about(file, &note_in(File::from(note))?)
}

fn note_in(note: File) -> Option<String> {
    note.metadata()
        .is_ok_and(|about| about.is_file())
        .then_some(())?;

    let mut text = String::new();

    note.take(MOST_OF_A_NOTE).read_to_string(&mut text).ok()?;
    Some(text)
}

fn parse_about(file: &Path, text: &str) -> Option<About> {
    let said = |key: &str| {
        text.lines()
            .find_map(|line| line.strip_prefix(key)?.strip_prefix('='))
    };
    let path = path_of(&format!(
        "file:///{}",
        said("Path")?.trim_start_matches('/')
    ))?;
    let is_whole = said("Path")?.starts_with('/');
    let root = file.parent()?.parent()?;

    let was_at = if is_whole {
        path
    } else {
        top_of(root)?.join(path.strip_prefix("/").ok()?)
    };

    if is_of_a_drive(root) && !(was_at.starts_with(top_of(root)?) && !climbs(&was_at)) {
        return None;
    }

    let since = said("DeletionDate")
        .and_then(|when| when.parse::<DateTime>().ok())
        .and_then(|when| when.to_zoned_datetime(TimeZone::system()).ok())
        .map(|when| when.timestamp().as_second());

    Some(About { was_at, since })
}

fn person_in(person: u32, known: &str) -> Option<(u32, PathBuf)> {
    known.lines().find_map(|line| {
        let mut parts = line.split(':');

        let _name = parts.next()?;
        let _password = parts.next()?;
        let uid: u32 = parts.next()?.parse().ok()?;
        let group: u32 = parts.next()?.parse().ok()?;
        let _gecos = parts.next()?;
        let home = parts.next()?;
        let path = Path::new(home);
        let is_clean = path.is_absolute()
            && !path
                .components()
                .any(|part| matches!(part, Component::ParentDir));

        (uid == person && is_clean).then(|| (group, path.to_path_buf()))
    })
}

fn mount_of(path: &Path, device: u64) -> io::Result<(&Path, Option<&Path>)> {
    let folder = path.parent().unwrap_or(path);
    let top = folder
        .ancestors()
        .take_while(|folder| fs::metadata(folder).is_ok_and(|about| about.dev() == device))
        .last()
        .ok_or(io::ErrorKind::CrossesDevices)?;
    let below = path.strip_prefix(top).ok();

    Ok((top, below))
}

fn move_between(
    from_dir: &File,
    from_name: &OsStr,
    to_dir: &File,
    to_name: &OsStr,
) -> io::Result<()> {
    match renameat_with(from_dir, from_name, to_dir, to_name, RenameFlags::NOREPLACE) {
        Err(Errno::INVAL | Errno::NOSYS | Errno::NOTSUP)
            if statat(to_dir, to_name, AtFlags::SYMLINK_NOFOLLOW).is_err() =>
        {
            renameat(from_dir, from_name, to_dir, to_name).map_err(io::Error::from)
        }

        Err(Errno::INVAL | Errno::NOSYS | Errno::NOTSUP) => {
            Err(io::ErrorKind::AlreadyExists.into())
        }

        moved => moved.map_err(io::Error::from),
    }
}

fn is_unsafe_errno(errno: Errno) -> bool {
    matches!(errno, Errno::LOOP | Errno::NOTDIR | Errno::XDEV)
}

fn is_empty(dir: &File) -> bool {
    Held::from(dir)
        .and_then(|held| held.entries())
        .is_ok_and(|mut entries| entries.next().is_none())
}

fn is_owned_by(dir: &File, person: u32) -> bool {
    dir.metadata().is_ok_and(|about| about.uid() == person)
}

fn is_a_mount_root_for(root: &Path, person: u32) -> bool {
    let has_parent = root
        .components()
        .any(|part| matches!(part, Component::ParentDir));
    let name = root.file_name().unwrap_or_default().to_string_lossy();
    let above = root.parent().and_then(Path::file_name);

    !has_parent
        && (name == format!(".Trash-{person}")
            || (above.is_some_and(|above| above == ".Trash") && name == person.to_string()))
}

fn is_a_root(root: &Path) -> bool {
    root.file_name().is_some_and(|name| name == "Trash") || is_of_a_drive(root)
}

fn is_of_a_drive(root: &Path) -> bool {
    let name = root.file_name().unwrap_or_default().to_string_lossy();
    let above = root.parent().and_then(Path::file_name);

    name.starts_with(".Trash-") || above.is_some_and(|above| above == ".Trash")
}

fn climbs(path: &Path) -> bool {
    path.components()
        .any(|part| matches!(part, Component::ParentDir))
}

fn stays_on(folder: &Path, top: &Path) -> bool {
    let there = folder
        .ancestors()
        .find(|folder| fs::symlink_metadata(folder).is_ok());

    there
        .and_then(|there| fs::canonicalize(there).ok())
        .zip(fs::canonicalize(top).ok())
        .is_some_and(|(there, top)| there.starts_with(top))
}

fn top_of(root: &Path) -> Option<&Path> {
    let above = root.parent()?;

    if above.ends_with(".Trash") {
        above.parent()
    } else {
        Some(above)
    }
}

fn info_name_of(name: &OsStr) -> OsString {
    let mut info = name.to_os_string();

    info.push(INFO_ENDING);
    info
}

fn info_of(file: &Path) -> PathBuf {
    let name = info_name_of(file.file_name().unwrap_or_default());

    file.parent()
        .and_then(Path::parent)
        .unwrap_or(Path::new("/"))
        .join(INFO)
        .join(name)
}

#[cfg(test)]
mod tests {
    use std::{
        ffi::OsString,
        fs,
        os::unix::{
            ffi::{OsStrExt, OsStringExt},
            fs::{PermissionsExt, symlink},
        },
        path::PathBuf,
    };

    use rustix::process::{getgid, getuid};

    use super::{Bin, Binned, about, holds};
    use crate::{error::Error, scratch::Scratch};

    #[test]
    fn non_utf8_names_are_binned_twice_and_put_back_with_their_bytes() {
        let scratch = Scratch::new("bin-non-utf8");
        let bin = Bin::at(scratch.at("Trash"));
        let name = OsString::from_vec(vec![b'a', 0xff, b'b', b'.', b't', b'x', b't']);

        let file = scratch.at(".").join(&name);

        fs::write(&file, "one").unwrap();

        let first = bin.take(&file).unwrap();

        fs::write(&file, "two").unwrap();

        let second = bin.take(&file).unwrap();

        assert_eq!(first.file.file_name().unwrap().as_bytes(), b"a\xffb.txt");
        assert_eq!(
            second.file.file_name().unwrap().as_bytes(),
            b"a\xffb (2).txt"
        );
        assert_eq!(bin.about(&second.file).unwrap().was_at, file);
        assert_eq!(bin.put_back(&first).unwrap(), file);
        assert_eq!(
            bin.put_back(&second)
                .unwrap()
                .file_name()
                .unwrap()
                .as_bytes(),
            b"a\xffb (2).txt"
        );
    }

    #[test]
    fn longest_names_are_shortened_for_the_bin_and_put_back_whole() {
        let scratch = Scratch::new("bin-long");
        let bin = Bin::at(scratch.at("Trash"));
        let cases = [
            OsString::from(format!("{}.txt", "a".repeat(251))),
            OsString::from(format!("{}a.txt", "é".repeat(125))),
            OsString::from(format!("{}ab.txt", "漢".repeat(83))),
        ];

        for name in cases {
            assert_eq!(name.as_bytes().len(), 255);

            let file = scratch.at(".").join(&name);

            fs::write(&file, "one").unwrap();

            let first = bin.take(&file).unwrap();

            fs::write(&file, "two").unwrap();

            let second = bin.take(&file).unwrap();

            for binned in [&first, &second] {
                let in_bin = binned.file.file_name().unwrap();

                assert!(in_bin.as_bytes().len() <= 245);
                assert!(in_bin.to_str().is_some());
                assert_eq!(bin.about(&binned.file).unwrap().was_at, file);
            }

            let restored = bin.put_back(&first).unwrap();

            assert_eq!(restored, file);
            assert_eq!(fs::read_to_string(&file).unwrap(), "one");

            let restored_second = bin.put_back(&second).unwrap();

            assert!(restored_second.file_name().unwrap().as_bytes().len() <= 255);
            assert_eq!(fs::read_to_string(&restored_second).unwrap(), "two");
        }
    }

    #[test]
    fn what_is_put_in_the_bin_says_where_it_was_and_goes_back_there() {
        let scratch = Scratch::new("bin");
        let bin = Bin::at(scratch.at("Trash"));
        let file = scratch.at("a b.txt");

        for said in ["one", "two"] {
            fs::write(&file, said).unwrap();
            bin.take(&file).unwrap();
        }

        assert!(!file.exists());
        assert!(holds(&bin.files()));
        assert!(!holds(&scratch.at("files")));

        let second = bin.files().join("a b (2).txt");
        let known = about(&second).unwrap();

        assert_eq!(known.was_at, file);
        assert!(known.since.is_some());

        let binned = Binned {
            file: second.clone(),
            was_at: known.was_at,
        };

        fs::write(&file, "three").unwrap();

        assert_eq!(bin.put_back(&binned).unwrap(), scratch.at("a b (2).txt"));
        assert_eq!(
            fs::read_to_string(scratch.at("a b (2).txt")).unwrap(),
            "two"
        );
        assert_eq!(about(&second), None);
    }

    #[test]
    fn a_persons_own_bin_may_lie_behind_a_link() {
        let scratch = Scratch::new("own-behind-a-link");
        let file = scratch.at("a.txt");

        fs::create_dir(scratch.at("real")).unwrap();
        symlink(scratch.at("real"), scratch.at("share")).unwrap();
        fs::write(&file, "a").unwrap();

        let bin = Bin::at(scratch.at("share/Trash"));

        for _ in 0..2 {
            let binned = bin.take(&file).unwrap();

            assert!(scratch.at("real/Trash/files/a.txt").is_file());
            assert_eq!(bin.about(&binned.file).unwrap().was_at, file);
            assert_eq!(bin.put_back(&binned).unwrap(), file);
        }
    }

    #[test]
    fn what_another_program_is_about_to_throw_away_keeps_its_note() {
        let scratch = Scratch::new("claimed");
        let bin = Bin::at(scratch.at("Trash"));

        bin.prepare().unwrap();
        fs::write(scratch.at("Trash/info/a.txt.trashinfo"), "of another").unwrap();
        fs::write(scratch.at("a.txt"), "a").unwrap();

        let binned = bin.take(&scratch.at("a.txt")).unwrap();

        assert_eq!(binned.file, scratch.at("Trash/files/a (2).txt"));
        assert_eq!(
            fs::read_to_string(scratch.at("Trash/info/a.txt.trashinfo")).unwrap(),
            "of another"
        );
    }

    #[test]
    fn a_link_in_the_bin_is_not_followed() {
        let scratch = Scratch::new("bin-link");
        let outside = scratch.at("outside");
        let trash = scratch.at("Trash");
        let file = scratch.at("a.txt");

        fs::create_dir(&outside).unwrap();
        fs::create_dir(&trash).unwrap();
        symlink(&outside, trash.join("info")).unwrap();
        fs::write(&file, "a").unwrap();

        let bin = Bin::at(trash);

        assert!(bin.take(&file).is_err());
        assert!(file.exists());
        assert_eq!(fs::read_dir(&outside).unwrap().count(), 0);
    }

    #[test]
    fn a_persons_bin_uses_their_home_and_puts_files_back_with_their_mode() {
        let scratch = Scratch::new("person-bin");
        let home = scratch.at("home");
        let file = scratch.at("secret.txt");
        let (person, group) = (getuid().as_raw(), getgid().as_raw());

        fs::create_dir(&home).unwrap();
        fs::write(&file, "secret").unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();

        let bin = Bin::in_their_home(home.clone(), person, group);
        let binned = bin.take(&file).unwrap();

        assert!(!file.exists());
        assert_eq!(
            binned.file,
            home.join(".local/share/Trash/files/secret.txt")
        );
        assert_eq!(
            fs::metadata(&binned.file).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(bin.about(&binned.file).unwrap().was_at, file);

        let restored = bin.put_back(&binned).unwrap();

        assert_eq!(restored, file);
        assert_eq!(fs::read_to_string(&file).unwrap(), "secret");
        assert!(bin.about(&binned.file).is_err());
    }

    #[test]
    fn the_persons_home_is_found_in_passwd_and_unknown_ones_are_refused() {
        let scratch = Scratch::new("passwd-bin");
        let home = scratch.at("alice");
        let file = scratch.at("note.txt");
        let (person, group) = (getuid().as_raw(), getgid().as_raw());
        let known = format!(
            "root:x:0:0::/root:/bin/sh\n\
             alice:x:{person}:{group}:Alice:/{}:/bin/sh\n\
             relative:x:2000:2000::home/rel:/bin/sh\n\
             empty:x:2001:2001:::/bin/sh\n\
             climbing:x:2002:2002::/home/../root:/bin/sh\n",
            home.to_string_lossy().trim_start_matches('/')
        );

        fs::create_dir(&home).unwrap();
        fs::write(&file, "hi").unwrap();

        let bin = Bin::in_passwd(person, &known);
        let binned = bin.take(&file).unwrap();

        assert_eq!(binned.file, home.join(".local/share/Trash/files/note.txt"));

        fs::write(&file, "still here").unwrap();

        for missing in [9999, 2000, 2001, 2002] {
            let refused = Bin::in_passwd(missing, &known).take(&file);

            assert!(
                matches!(refused, Err(Error::NotKnownPerson { person }) if person == missing),
                "{missing}: {refused:?}"
            );
            assert!(file.exists());
        }

        assert!(matches!(Bin::nobody().take(&file), Err(Error::NobodyAsks)));
        assert!(file.exists());
    }

    #[test]
    fn links_inside_a_persons_home_are_never_followed_and_nothing_behind_them_changes() {
        let (person, group) = (getuid().as_raw(), getgid().as_raw());

        for (case, link_at) in [
            ("home", ""),
            ("local", ".local"),
            ("share", ".local/share"),
            ("trash", ".local/share/Trash"),
            ("files", ".local/share/Trash/files"),
            ("info", ".local/share/Trash/info"),
        ] {
            let scratch = Scratch::new(&format!("link-{case}"));
            let outside = scratch.at("outside");
            let home = scratch.at("home");
            let file = scratch.at("a.txt");

            fs::create_dir(&outside).unwrap();
            fs::write(&file, "a").unwrap();

            let target = if link_at.is_empty() {
                home.clone()
            } else {
                let target = home.join(link_at);

                fs::create_dir_all(target.parent().unwrap()).unwrap();
                target
            };

            symlink(&outside, &target).unwrap();

            let bin = Bin::in_their_home(home, person, group);
            let outcome = bin.take(&file);

            assert!(
                matches!(outcome, Err(Error::UnsafeBin { .. })),
                "{case}: {outcome:?}"
            );
            assert!(file.exists());
            assert_eq!(fs::read_dir(&outside).unwrap().count(), 0);
        }
    }

    #[test]
    fn a_link_standing_in_for_a_trashinfo_is_neither_written_nor_read() {
        let scratch = Scratch::new("link-info-file");
        let home = scratch.at("home");
        let outside = scratch.at("outside.txt");
        let file = scratch.at("a.txt");
        let (person, group) = (getuid().as_raw(), getgid().as_raw());

        let bin = Bin::in_their_home(home.clone(), person, group);

        fs::create_dir(&home).unwrap();
        bin.prepare().unwrap();
        fs::write(&outside, "untouched").unwrap();
        symlink(
            &outside,
            home.join(".local/share/Trash/info/a.txt.trashinfo"),
        )
        .unwrap();
        fs::write(&file, "a").unwrap();

        let binned = bin.take(&file).unwrap();

        assert_eq!(binned.file, home.join(".local/share/Trash/files/a (2).txt"));
        assert_eq!(fs::read_to_string(&outside).unwrap(), "untouched");
        assert!(matches!(
            bin.about(&home.join(".local/share/Trash/files/a.txt")),
            Err(Error::UnsafeBin { .. })
        ));
    }

    #[test]
    fn an_absent_or_foreign_home_is_refused_and_never_uses_another_bin() {
        let scratch = Scratch::new("unsafe-home");
        let missing = scratch.at("absent");
        let home = scratch.at("home");
        let file = scratch.at("a.txt");
        let (person, group) = (getuid().as_raw(), getgid().as_raw());

        fs::create_dir(&home).unwrap();
        fs::write(&file, "a").unwrap();

        let absent = Bin::in_their_home(missing.clone(), person, group).take(&file);

        assert!(matches!(absent, Err(Error::UnsafeBin { path }) if path == missing));
        assert!(!missing.exists());
        assert!(file.exists());

        let foreign = Bin::in_their_home(home.clone(), person.wrapping_add(1), group).take(&file);

        assert!(matches!(foreign, Err(Error::UnsafeBin { path }) if path == home));
        assert!(!home.join(".local").exists());
        assert!(file.exists());

        let stranger = Bin::in_their_home(home, person, group).put_back(&Binned {
            file: PathBuf::from("/tmp/not-theirs/files/a.txt"),
            was_at: file,
        });

        assert!(matches!(stranger, Err(Error::UnsafeBin { .. })));
    }
}
