use std::{
    env,
    fs::{self, File, OpenOptions, Permissions},
    io::{self, BufWriter},
    os::unix::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    },
    path::{Path, PathBuf},
    process,
    time::SystemTime,
};

use vde_core::Picture;
use vde_picture::{decoded, write_a_png};

const MOST_COVERS: usize = 64;
const ONLY_THE_OWNER: u32 = 0o600;
const ONLY_THE_OWNER_DIR: u32 = 0o700;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CoverKey {
    pub path: PathBuf,
    pub modified_nsec: i64,
    pub length: u64,
}

impl CoverKey {
    pub fn of_path(path: &Path) -> Option<Self> {
        let known = fs::metadata(path).ok()?;

        if !known.is_file() {
            return None;
        }

        Some(Self {
            path: path.to_path_buf(),
            modified_nsec: known
                .mtime_nsec()
                .wrapping_add(known.mtime().wrapping_mul(1_000_000_000)),
            length: known.len(),
        })
    }

    pub fn file_name(&self) -> String {
        let path = self.path.as_os_str().as_bytes();
        let time = self.modified_nsec.to_le_bytes();
        let length = self.length.to_le_bytes();

        let first = hash(0xcbf2_9ce4_8422_2325, path, &time, &length);
        let second = hash(0x8422_2325_cbf2_9ce4, path, &time, &length);

        format!("{first:016x}{second:016x}.png")
    }
}

pub fn folder() -> Option<PathBuf> {
    let absolute = |variable| {
        env::var_os(variable)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };

    absolute("XDG_CACHE_HOME")
        .or_else(|| absolute("HOME").map(|home| home.join(".cache")))
        .map(|base| base.join("vde/pdf-covers"))
}

pub fn load(folder: &Path, key: &CoverKey) -> Option<Picture> {
    let bytes = fs::read(folder.join(key.file_name())).ok()?;

    decoded(&bytes, 0).ok().map(Picture::from)
}

pub fn save(folder: &Path, key: &CoverKey, picture: &Picture) {
    if write_cover(folder, key, picture).is_ok() {
        prune(folder, MOST_COVERS);
    }
}

pub fn forget(folder: &Path, key: &CoverKey) {
    let _ = fs::remove_file(folder.join(key.file_name()));
}

fn write_cover(folder: &Path, key: &CoverKey, picture: &Picture) -> io::Result<()> {
    fs::create_dir_all(folder)?;

    let _ = fs::set_permissions(folder, Permissions::from_mode(ONLY_THE_OWNER_DIR));

    let target = folder.join(key.file_name());
    let temp = target.with_added_extension(format!("{}.new", process::id()));

    let file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(ONLY_THE_OWNER)
        .open(&temp)?;

    file.set_permissions(Permissions::from_mode(ONLY_THE_OWNER))?;

    let written = write_png(&file, picture);

    if written.is_err() {
        let _ = fs::remove_file(&temp);

        return written;
    }

    fs::rename(&temp, &target)
}

fn write_png(file: &File, picture: &Picture) -> io::Result<()> {
    let mut writer = BufWriter::new(file);

    write_a_png(&**picture, &mut writer).map_err(|error| io::Error::other(error.to_string()))
}

fn prune(folder: &Path, most: usize) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };

    let mut files: Vec<(SystemTime, PathBuf)> = entries
        .filter_map(|entry| {
            let path = entry.ok()?.path();

            if path.extension().and_then(|ext| ext.to_str()) != Some("png") {
                return None;
            }

            let modified = path.metadata().ok()?.modified().ok()?;

            Some((modified, path))
        })
        .collect();

    if files.len() <= most {
        return;
    }

    files.sort_by_key(|(modified, _)| *modified);

    for (_, path) in files.iter().take(files.len() - most) {
        let _ = fs::remove_file(path);
    }
}

fn hash(seed: u64, path: &[u8], time: &[u8], length: &[u8]) -> u64 {
    const PRIME: u64 = 0x0000_0100_0000_01b3;

    let mut state = seed;

    for slice in [path, &[0], time, length] {
        for &byte in slice {
            state ^= u64::from(byte);
            state = state.wrapping_mul(PRIME);
        }
    }

    state
}

#[cfg(test)]
mod tests {
    use std::{env, fs, path::PathBuf, process};

    use vde_core::{Picture, Pixels, Size};

    use super::{CoverKey, MOST_COVERS, forget, load, save};

    fn sample_picture() -> Picture {
        let mut pixels = Pixels::clear(Size {
            width: 8,
            height: 12,
        });

        for pixel in pixels.bytes.as_chunks_mut::<4>().0 {
            pixel.copy_from_slice(&[240, 238, 232, 255]);
        }

        Picture::from(pixels)
    }

    #[test]
    fn covers_are_kept_by_file_time_and_size_and_bounded() {
        let folder = env::temp_dir().join(format!("vde-pdf-covers-{}", process::id()));
        let picture = sample_picture();
        let key = CoverKey {
            path: PathBuf::from("/lake/handbook.pdf"),
            modified_nsec: 123_456,
            length: 4096,
        };
        let newer = CoverKey {
            modified_nsec: 999_999,
            ..key.clone()
        };

        save(&folder, &key, &picture);

        let loaded = load(&folder, &key).unwrap();

        assert_eq!(loaded.size, picture.size);
        assert!(load(&folder, &newer).is_none());

        for index in 0..(MOST_COVERS + 8) {
            let entry = CoverKey {
                path: PathBuf::from(format!("/lake/doc-{index}.pdf")),
                modified_nsec: index as i64,
                length: 100 + index as u64,
            };

            save(&folder, &entry, &picture);
        }

        let count = fs::read_dir(&folder).unwrap().count();

        assert!(count <= MOST_COVERS);

        save(&folder, &key, &picture);
        forget(&folder, &key);

        assert!(load(&folder, &key).is_none());

        let _ = fs::remove_dir_all(&folder);
    }
}
