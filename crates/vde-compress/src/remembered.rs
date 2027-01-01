use std::{fs, path::Path, sync::mpsc::sync_channel, thread, time::Duration};

use parking_lot::Mutex;
use serde::Deserialize;
use vde_programs::written_whole;
use vde_toolkit::config::state_file;
use vde_work::{Format, Level};

const STATE_NAME: &str = "vde/compress.toml";

static KNOWN: Mutex<Option<Remembered>> = Mutex::new(None);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Remembered {
    kept: Kept,
    is_read_late: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
struct Kept {
    format: Named,
    level: Grade,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
enum Named {
    #[default]
    #[serde(rename = "zip")]
    Zip,
    #[serde(rename = "7z")]
    SevenZip,
    #[serde(rename = "tar.zst")]
    TarZstd,
    #[serde(rename = "tar.xz")]
    TarXz,
    #[serde(rename = "tar.gz")]
    TarGzip,
    #[serde(rename = "tar")]
    Tar,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Grade {
    Fast,
    #[default]
    Normal,
    Small,
}

impl Remembered {
    pub(crate) fn of(format: Format, level: Level) -> Self {
        let format = match format {
            Format::Zip => Named::Zip,
            Format::SevenZip => Named::SevenZip,
            Format::TarZstd => Named::TarZstd,
            Format::TarXz => Named::TarXz,
            Format::TarGzip => Named::TarGzip,
            Format::Tar => Named::Tar,
        };
        let level = match level {
            Level::Fast => Grade::Fast,
            Level::Normal => Grade::Normal,
            Level::Small => Grade::Small,
        };

        Self {
            kept: Kept { format, level },
            is_read_late: false,
        }
    }

    pub(crate) fn now() -> Self {
        const MOST_WAITED: Duration = Duration::from_millis(50);

        if let Some(known) = *KNOWN.lock() {
            return known;
        }

        let (tells, told) = sync_channel(1);

        thread::spawn(move || {
            let _ = tells.send(Self::read_now());
        });

        told.recv_timeout(MOST_WAITED).unwrap_or_else(|_| Self {
            kept: Kept::default(),
            is_read_late: false,
        })
    }

    pub(crate) fn read_now() -> Self {
        let mut known = KNOWN.lock();

        if let Some(known) = *known {
            return known;
        }

        let kept = state_file(STATE_NAME)
            .map(|path| read_from(&path))
            .unwrap_or_default();
        let read = Self {
            kept,
            is_read_late: false,
        };

        *known = Some(read);

        Self {
            is_read_late: true,
            ..read
        }
    }

    pub(crate) const fn is_read_late(&self) -> bool {
        self.is_read_late
    }

    pub(crate) const fn format(&self) -> Format {
        match self.kept.format {
            Named::Zip => Format::Zip,
            Named::SevenZip => Format::SevenZip,
            Named::TarZstd => Format::TarZstd,
            Named::TarXz => Format::TarXz,
            Named::TarGzip => Format::TarGzip,
            Named::Tar => Format::Tar,
        }
    }

    pub(crate) const fn level(&self) -> Level {
        match self.kept.level {
            Grade::Fast => Level::Fast,
            Grade::Normal => Level::Normal,
            Grade::Small => Level::Small,
        }
    }

    pub(crate) fn keeps(self) {
        *KNOWN.lock() = Some(self);

        thread::spawn(move || {
            if let Some(path) = state_file(STATE_NAME) {
                write_to(&path, self.kept);
            }
        });
    }
}

fn read_from(path: &Path) -> Kept {
    fs::read_to_string(path)
        .ok()
        .and_then(|text| toml::from_str(&text).ok())
        .unwrap_or_default()
}

fn write_to(path: &Path, kept: Kept) {
    let format = match kept.format {
        Named::Zip => "zip",
        Named::SevenZip => "7z",
        Named::TarZstd => "tar.zst",
        Named::TarXz => "tar.xz",
        Named::TarGzip => "tar.gz",
        Named::Tar => "tar",
    };
    let level = match kept.level {
        Grade::Fast => "fast",
        Grade::Normal => "normal",
        Grade::Small => "small",
    };
    let text = format!("format = \"{format}\"\nlevel = \"{level}\"\n");

    let _ = written_whole(path, &text);
}

#[cfg(test)]
mod tests {
    use std::{env, fs, process};

    use vde_work::{Format, Level};

    use super::{Kept, Remembered, read_from, write_to};

    #[test]
    fn the_last_format_and_level_are_read_as_they_were_written() {
        let folder = env::temp_dir().join(format!("vde-compress-{}", process::id()));
        let path = folder.join("compress.toml");

        fs::create_dir_all(&folder).unwrap();

        for format in Format::ALL {
            for level in [Level::Fast, Level::Normal, Level::Small] {
                let kept = Remembered::of(format, level).kept;

                write_to(&path, kept);

                assert_eq!(read_from(&path), kept);
                assert_eq!(Remembered::of(format, level).format(), format);
                assert_eq!(Remembered::of(format, level).level(), level);
            }
        }

        fs::write(&path, "format = \"rar\"").unwrap();

        assert_eq!(read_from(&path), Kept::default());

        fs::remove_dir_all(folder).unwrap();
    }
}
