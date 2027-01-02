use std::{
    fs::File,
    io::{self, Read, Write},
    path::{Component, Path},
    process,
    result::Result as Outcome,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use rustix::{
    fs::{Gid, Mode, OFlags, ResolveFlags, Uid, fchmod, fchown, mkdirat, openat2},
    io::Errno,
    process::geteuid,
};
use serde::{Deserialize, Serialize};

use crate::{
    error::Result,
    held::{Spot, opened},
    helper::{asked_once_large, hear_up_to, say},
};

pub const SYSTEM_FONTS_ROOT: &str = "/usr/local/share/fonts";
pub const MAX_FONT_FILES: usize = 512;
pub const MAX_FONT_BYTES: u64 = 64 << 20;
pub const MAX_TOTAL_FONT_BYTES: u64 = 128 << 20;
pub const MAX_FONT_NAME_BYTES: usize = 255;

const MAX_WIRE_BYTES: u64 = MAX_TOTAL_FONT_BYTES + (2 << 20);
const MIN_FONT_BYTES: usize = 12;
const FONT_EXTENSIONS: [&str; 4] = ["ttf", "otf", "ttc", "otc"];
const FOLDER_MODE: u32 = 0o755;
const FILE_MODE: u32 = 0o644;

static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum FontClash {
    Refuse,
    Replace,
    KeepBoth,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct FontToInstall {
    pub family: String,
    pub file_name: String,
    pub bytes: Vec<u8>,
    pub clash: FontClash,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct FontToRemove {
    pub family: String,
    pub file_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum FontsErrand {
    Install(Vec<FontToInstall>),
    Remove(Vec<FontToRemove>),
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, thiserror::Error, Serialize)]
pub enum FontFileTrouble {
    #[error("the font family name cannot be used safely")]
    InvalidFamily,
    #[error("the font file name cannot be used safely")]
    InvalidFileName,
    #[error("the file is too large to install")]
    FileTooLarge,
    #[error("the file is not a supported font")]
    NotAFont,
    #[error("a link stands in the way")]
    LinkInTheWay,
    #[error("a font file with that name is already there")]
    AlreadyExists,
    #[error("the font file is not there")]
    NotFound,
    #[error("the font file could not be written")]
    IoFailed,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum FontFileOutcome {
    Installed {
        file_name: String,
        placed_name: String,
    },
    Removed {
        file_name: String,
    },
    Failed {
        file_name: String,
        trouble: FontFileTrouble,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, thiserror::Error, Serialize)]
pub enum FontsTrouble {
    #[error("the password was not given")]
    Dismissed,
    #[error("this is not allowed")]
    NotAllowed,
    #[error("the helper could not be asked")]
    NoHelper,
    #[error("too many font files at once")]
    TooManyFiles,
    #[error("the font files are too large together")]
    TotalTooLarge,
    #[error("the system font folder cannot be used")]
    RootUnavailable,
}

struct TempFileGuard<'a> {
    spot: &'a Spot,
    armed: bool,
}

impl<'a> TempFileGuard<'a> {
    fn new(spot: &'a Spot) -> Self {
        Self { spot, armed: true }
    }

    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for TempFileGuard<'_> {
    fn drop(&mut self) {
        if self.armed {
            let _ = self.spot.removes_the_file();
        }
    }
}

pub fn is_valid_font_family(name: &str) -> bool {
    is_single_safe_component(name)
}

pub fn is_valid_font_file_name(name: &str) -> bool {
    if !is_single_safe_component(name) {
        return false;
    }

    let Some((stem, ext)) = name.rsplit_once('.') else {
        return false;
    };

    !stem.is_empty()
        && FONT_EXTENSIONS
            .iter()
            .any(|known| ext.eq_ignore_ascii_case(known))
}

pub fn has_font_signature(bytes: &[u8]) -> bool {
    if bytes.len() < MIN_FONT_BYTES {
        return false;
    }

    matches!(
        &bytes[..4],
        [0x00, 0x01, 0x00, 0x00] | b"OTTO" | b"true" | b"typ1" | b"ttcf"
    )
}

fn is_single_safe_component(name: &str) -> bool {
    if name.is_empty()
        || name.len() > MAX_FONT_NAME_BYTES
        || name == "."
        || name == ".."
        || name.starts_with('.')
        || name.trim().is_empty()
    {
        return false;
    }

    if name
        .chars()
        .any(|ch| ch.is_control() || ch == '/' || ch == '\\' || ch == '\0')
    {
        return false;
    }

    let mut parts = Path::new(name).components();

    matches!(parts.next(), Some(Component::Normal(_))) && parts.next().is_none()
}

impl FontsErrand {
    pub fn done_under(&self, root: &Path) -> Outcome<Vec<FontFileOutcome>, FontsTrouble> {
        match self {
            Self::Install(files) => install_under(root, files),
            Self::Remove(files) => remove_under(root, files),
        }
    }
}

fn install_under(
    root: &Path,
    files: &[FontToInstall],
) -> Outcome<Vec<FontFileOutcome>, FontsTrouble> {
    if files.len() > MAX_FONT_FILES {
        return Err(FontsTrouble::TooManyFiles);
    }

    let total = files
        .iter()
        .try_fold(0_u64, |acc, item| acc.checked_add(item.bytes.len() as u64))
        .ok_or(FontsTrouble::TotalTooLarge)?;

    if total > MAX_TOTAL_FONT_BYTES {
        return Err(FontsTrouble::TotalTooLarge);
    }

    if files.is_empty() {
        return Ok(Vec::new());
    }

    let root_fd = open_or_create_root(root).map_err(|_| FontsTrouble::RootUnavailable)?;
    let mut outcomes = Vec::with_capacity(files.len());

    for item in files {
        match install_one(&root_fd, root, item) {
            Ok(placed_name) => outcomes.push(FontFileOutcome::Installed {
                file_name: item.file_name.clone(),
                placed_name,
            }),
            Err(trouble) => outcomes.push(FontFileOutcome::Failed {
                file_name: item.file_name.clone(),
                trouble,
            }),
        }
    }

    Ok(outcomes)
}

fn remove_under(
    root: &Path,
    files: &[FontToRemove],
) -> Outcome<Vec<FontFileOutcome>, FontsTrouble> {
    if files.len() > MAX_FONT_FILES {
        return Err(FontsTrouble::TooManyFiles);
    }

    if files.is_empty() {
        return Ok(Vec::new());
    }

    let root_fd = match opened(root, OFlags::RDONLY | OFlags::DIRECTORY) {
        Ok(file) => Arc::new(file),

        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(files
                .iter()
                .map(|item| FontFileOutcome::Failed {
                    file_name: item.file_name.clone(),
                    trouble: FontFileTrouble::NotFound,
                })
                .collect());
        }

        Err(_) => return Err(FontsTrouble::RootUnavailable),
    };
    let mut outcomes = Vec::with_capacity(files.len());

    for item in files {
        match remove_one(&root_fd, root, item) {
            Ok(()) => outcomes.push(FontFileOutcome::Removed {
                file_name: item.file_name.clone(),
            }),
            Err(trouble) => outcomes.push(FontFileOutcome::Failed {
                file_name: item.file_name.clone(),
                trouble,
            }),
        }
    }

    Ok(outcomes)
}

fn install_one(
    root_fd: &Arc<File>,
    root: &Path,
    item: &FontToInstall,
) -> Outcome<String, FontFileTrouble> {
    if !is_valid_font_family(&item.family) {
        return Err(FontFileTrouble::InvalidFamily);
    }

    if !is_valid_font_file_name(&item.file_name) {
        return Err(FontFileTrouble::InvalidFileName);
    }

    if item.bytes.len() as u64 > MAX_FONT_BYTES {
        return Err(FontFileTrouble::FileTooLarge);
    }

    if !has_font_signature(&item.bytes) {
        return Err(FontFileTrouble::NotAFont);
    }

    let family_path = root.join(&item.family);
    let family_spot = Spot::within(root_fd, family_path.clone());
    let family_fd = open_or_create_family(&family_spot)?;

    let (placed_name, replace) =
        choose_target_name(&family_fd, &family_path, &item.file_name, item.clash)?;
    let target_spot = Spot::within(&family_fd, family_path.join(&placed_name));

    write_beside_and_place(
        &family_fd,
        &family_path,
        &target_spot,
        &item.bytes,
        replace,
        |file, bytes| file.write_all(bytes),
    )?;

    Ok(placed_name)
}

fn remove_one(
    root_fd: &Arc<File>,
    root: &Path,
    item: &FontToRemove,
) -> Outcome<(), FontFileTrouble> {
    if !is_valid_font_family(&item.family) {
        return Err(FontFileTrouble::InvalidFamily);
    }

    if !is_valid_font_file_name(&item.file_name) {
        return Err(FontFileTrouble::InvalidFileName);
    }

    let family_path = root.join(&item.family);
    let family_spot = Spot::within(root_fd, family_path.clone());
    let family_fd = open_existing_family(&family_spot)?;

    let file_spot = Spot::within(&family_fd, family_path.join(&item.file_name));

    let held = match file_spot.held() {
        Ok(held) => held,

        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Err(FontFileTrouble::NotFound);
        }

        Err(_) => return Err(FontFileTrouble::IoFailed),
    };
    let meta = held.about().map_err(|_| FontFileTrouble::IoFailed)?;

    if meta.is_symlink() {
        return Err(FontFileTrouble::LinkInTheWay);
    }

    if !meta.is_file() {
        return Err(FontFileTrouble::IoFailed);
    }

    file_spot
        .removes_the_file()
        .map_err(|_| FontFileTrouble::IoFailed)?;

    let _ = family_spot.removes_the_empty_folder();

    Ok(())
}

fn open_or_create_root(root: &Path) -> io::Result<Arc<File>> {
    if let Ok(dir) = opened(root, OFlags::RDONLY | OFlags::DIRECTORY) {
        return Ok(Arc::new(dir));
    }

    let mut current = opened(Path::new("/"), OFlags::RDONLY | OFlags::DIRECTORY)?;

    for part in root.components() {
        let Component::Normal(name) = part else {
            continue;
        };

        let next = match openat2(
            &current,
            name,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
            ResolveFlags::NO_SYMLINKS | ResolveFlags::BENEATH,
        ) {
            Ok(fd) => File::from(fd),

            Err(Errno::NOENT) => {
                mkdirat(&current, name, Mode::from_raw_mode(FOLDER_MODE))?;

                let fd = openat2(
                    &current,
                    name,
                    OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
                    Mode::empty(),
                    ResolveFlags::NO_SYMLINKS | ResolveFlags::BENEATH,
                )?;
                let dir = File::from(fd);

                set_owner_and_mode(&dir, FOLDER_MODE)?;
                dir
            }

            Err(errno) => return Err(errno.into()),
        };

        current = next;
    }

    Ok(Arc::new(current))
}

fn open_existing_family(family_spot: &Spot) -> Outcome<Arc<File>, FontFileTrouble> {
    match family_spot.opened(OFlags::RDONLY | OFlags::DIRECTORY) {
        Ok(dir) => Ok(Arc::new(dir)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Err(FontFileTrouble::NotFound),
        Err(error) => Err(classify_dir_open_error(&error, family_spot)),
    }
}

fn open_or_create_family(family_spot: &Spot) -> Outcome<Arc<File>, FontFileTrouble> {
    match family_spot.opened(OFlags::RDONLY | OFlags::DIRECTORY) {
        Ok(dir) => Ok(Arc::new(dir)),

        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let dir = family_spot
                .makes_a_folder()
                .map_err(|_| FontFileTrouble::IoFailed)?;

            set_owner_and_mode(&dir, FOLDER_MODE).map_err(|_| FontFileTrouble::IoFailed)?;
            Ok(Arc::new(dir))
        }

        Err(error) => Err(classify_dir_open_error(&error, family_spot)),
    }
}

fn classify_dir_open_error(error: &io::Error, spot: &Spot) -> FontFileTrouble {
    if Errno::from_io_error(error) == Some(Errno::LOOP) {
        return FontFileTrouble::LinkInTheWay;
    }

    if spot
        .held()
        .ok()
        .and_then(|held| held.about().ok())
        .is_some_and(|meta| meta.is_symlink())
    {
        return FontFileTrouble::LinkInTheWay;
    }

    FontFileTrouble::IoFailed
}

fn choose_target_name(
    family_fd: &Arc<File>,
    family_path: &Path,
    file_name: &str,
    clash: FontClash,
) -> Outcome<(String, bool), FontFileTrouble> {
    let initial_spot = Spot::within(family_fd, family_path.join(file_name));

    match initial_spot.held() {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok((file_name.to_owned(), false)),
        Err(_) => Err(FontFileTrouble::IoFailed),

        Ok(held) => {
            let meta = held.about().map_err(|_| FontFileTrouble::IoFailed)?;

            if meta.is_symlink() {
                return Err(FontFileTrouble::LinkInTheWay);
            }

            if !meta.is_file() {
                return Err(FontFileTrouble::AlreadyExists);
            }

            match clash {
                FontClash::Refuse => Err(FontFileTrouble::AlreadyExists),
                FontClash::Replace => Ok((file_name.to_owned(), true)),

                FontClash::KeepBoth => {
                    let chosen = pick_keep_both_name(family_fd, family_path, file_name)?;

                    Ok((chosen, false))
                }
            }
        }
    }
}

fn pick_keep_both_name(
    family_fd: &Arc<File>,
    family_path: &Path,
    file_name: &str,
) -> Outcome<String, FontFileTrouble> {
    let (stem, ext) = file_name
        .rsplit_once('.')
        .ok_or(FontFileTrouble::InvalidFileName)?;

    for number in 2_u32..=10_000 {
        let suffix = format!(" {number}.{ext}");
        let max_stem = MAX_FONT_NAME_BYTES.saturating_sub(suffix.len());
        let trimmed_stem = truncate_utf8(stem, max_stem);

        if trimmed_stem.is_empty() {
            return Err(FontFileTrouble::InvalidFileName);
        }

        let candidate = format!("{trimmed_stem}{suffix}");
        let spot = Spot::within(family_fd, family_path.join(&candidate));

        match spot.held() {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(candidate),
            Ok(_) => continue,
            Err(_) => return Err(FontFileTrouble::IoFailed),
        }
    }

    Err(FontFileTrouble::AlreadyExists)
}

fn truncate_utf8(text: &str, max_bytes: usize) -> &str {
    if text.len() <= max_bytes {
        return text;
    }

    let mut end = max_bytes;

    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }

    &text[..end]
}

fn write_beside_and_place(
    family_fd: &Arc<File>,
    family_path: &Path,
    target_spot: &Spot,
    bytes: &[u8],
    replace: bool,
    write_payload: impl FnOnce(&mut File, &[u8]) -> io::Result<()>,
) -> Outcome<(), FontFileTrouble> {
    let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let temp_name = format!(".vde-font-{}-{sequence}.tmp", process::id());
    let temp_spot = Spot::within(family_fd, family_path.join(&temp_name));

    let mut temp_file = temp_spot
        .makes_a_file_of_ones_own()
        .map_err(|_| FontFileTrouble::IoFailed)?;
    let mut guard = TempFileGuard::new(&temp_spot);

    write_payload(&mut temp_file, bytes).map_err(|_| FontFileTrouble::IoFailed)?;
    temp_file
        .sync_all()
        .map_err(|_| FontFileTrouble::IoFailed)?;
    set_owner_and_mode(&temp_file, FILE_MODE).map_err(|_| FontFileTrouble::IoFailed)?;
    drop(temp_file);

    if replace {
        if let Ok(held) = target_spot.held()
            && held
                .about()
                .map_err(|_| FontFileTrouble::IoFailed)?
                .is_symlink()
        {
            return Err(FontFileTrouble::LinkInTheWay);
        }

        temp_spot
            .moves_over(target_spot)
            .map_err(|_| FontFileTrouble::IoFailed)?;
    } else {
        match temp_spot.moves_to(target_spot) {
            Ok(()) => {}

            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                return Err(FontFileTrouble::AlreadyExists);
            }

            Err(_) => return Err(FontFileTrouble::IoFailed),
        }
    }

    guard.disarm();
    Ok(())
}

fn set_owner_and_mode(file: &File, mode: u32) -> io::Result<()> {
    if geteuid().is_root() {
        fchown(file, Some(Uid::ROOT), Some(Gid::ROOT))?;
    }

    fchmod(file, Mode::from_raw_mode(mode))?;
    Ok(())
}

pub fn serve_fonts(from: impl Read, into: impl Write) -> Result<()> {
    serves_at(Path::new(SYSTEM_FONTS_ROOT), from, into)
}

pub(crate) fn serves_at(root: &Path, mut from: impl Read, mut into: impl Write) -> Result<()> {
    let errand: FontsErrand = hear_up_to(&mut from, MAX_WIRE_BYTES)?;

    say(&mut into, &errand.done_under(root))
}

pub fn fonts_does(errand: &FontsErrand) -> Outcome<Vec<FontFileOutcome>, FontsTrouble> {
    const DISMISSED: i32 = 126;
    const REFUSED: i32 = 127;

    match asked_once_large("fonts", errand) {
        Ok((Ok(done), _)) => done,
        Ok((Err(_), Some(DISMISSED))) => Err(FontsTrouble::Dismissed),
        Ok((Err(_), Some(REFUSED))) => Err(FontsTrouble::NotAllowed),
        _ => Err(FontsTrouble::NoHelper),
    }
}

#[cfg(test)]
mod tests;
