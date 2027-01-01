use std::{
    collections::HashSet,
    env, fs, io,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    process, thread,
};

use cosmic_text::{
    Stretch, Style, Weight,
    fontdb::{Database, FaceInfo, ID, Language, Source},
};
use fontconfig_parser::{Alias, FontConfig};

use crate::{
    faces::covers,
    shelf::{Reader, Writer},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Watched {
    path: PathBuf,
    changed: Option<(i64, i64)>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Installed {
    pub plain: Option<String>,
    pub fixed: Option<String>,
    pub faces: Vec<FaceInfo>,
    watched: Vec<Watched>,
}

#[derive(Default)]
struct Found {
    watched: Vec<Watched>,
    files: Vec<PathBuf>,
    seen: HashSet<PathBuf>,
}

impl Watched {
    fn now(path: PathBuf) -> Self {
        let changed = fs::metadata(&path)
            .ok()
            .map(|about| (about.mtime(), about.mtime_nsec()));

        Self { path, changed }
    }

    fn is_as_it_was(&self) -> bool {
        Self::now(self.path.clone()) == *self
    }
}

impl Found {
    fn look_into(&mut self, folder: &Path) {
        self.watched.push(Watched::now(folder.to_owned()));

        let Ok(folder) = folder.canonicalize() else {
            return;
        };

        if !self.seen.insert(folder.clone()) {
            return;
        }

        let Ok(entries) = fs::read_dir(folder) else {
            return;
        };
        let mut paths: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();

        paths.sort_unstable();

        for path in paths {
            if is_a_font(&path) {
                if let Ok(file) = path.canonicalize()
                    && self.seen.insert(file.clone())
                {
                    self.files.push(file);
                }
            } else if path.is_dir() {
                self.look_into(&path);
            }
        }
    }
}

impl Installed {
    pub fn known() -> Self {
        let settings = settings();
        let kept = kept_in();

        if let Some(kept) = &kept
            && let Some(installed) = fs::read(kept).ok().and_then(|bytes| Self::read(&bytes))
            && installed.is_true_of(&settings)
        {
            return installed;
        }

        let installed = Self::searched(settings);

        if let Some(kept) = &kept {
            let _ = replaced(kept, &installed.written());
        }

        installed
    }

    fn is_true_of(&self, settings: &[PathBuf]) -> bool {
        let first = self.watched.iter().map(|watched| &watched.path);

        first.take(settings.len()).eq(settings) && self.watched.iter().all(Watched::is_as_it_was)
    }

    fn searched(settings: Vec<PathBuf>) -> Self {
        let mut config = FontConfig::default();

        for path in &settings {
            let _ = config.merge_config(path);
        }

        let mut found = Found {
            watched: settings
                .into_iter()
                .chain(config.config_files)
                .map(Watched::now)
                .collect(),
            ..Found::default()
        };
        let folders = if config.dirs.is_empty() {
            vec![PathBuf::from("/usr/share/fonts")]
        } else {
            config.dirs.into_iter().map(|folder| folder.path).collect()
        };

        for folder in folders {
            found.look_into(&folder);
        }

        let faces = faces_in(&found.files);

        Self {
            plain: family_for("sans-serif", &config.aliases, &faces),
            fixed: family_for("monospace", &config.aliases, &faces),
            faces,
            watched: found.watched,
        }
    }

    fn read(bytes: &[u8]) -> Option<Self> {
        let mut reader = Reader::of(bytes)?;
        let family = |reader: &mut Reader| {
            let name = reader.text()?;

            Some((!name.is_empty()).then(|| name.to_owned()))
        };

        let plain = family(&mut reader)?;
        let fixed = family(&mut reader)?;
        let watched = reader.several(|reader| {
            Some(Watched {
                path: reader.path()?,
                changed: match reader.number()? {
                    0 => None,
                    _ => Some((reader.long()?, reader.long()?)),
                },
            })
        })?;
        let faces = reader.several(read_face)?;

        Some(Self {
            plain,
            fixed,
            faces,
            watched,
        })
    }

    fn written(&self) -> Vec<u8> {
        let mut writer = Writer::default();

        writer.text(self.plain.as_deref().unwrap_or_default());
        writer.text(self.fixed.as_deref().unwrap_or_default());
        writer.several(&self.watched, |writer, watched| {
            writer.path(&watched.path);
            writer.number(u32::from(watched.changed.is_some()));

            if let Some((seconds, rest)) = watched.changed {
                writer.long(seconds);
                writer.long(rest);
            }
        });
        writer.several(&self.faces, write_face);
        writer.done()
    }
}

fn read_face(reader: &mut Reader) -> Option<FaceInfo> {
    const WIDTHS: [Stretch; 9] = [
        Stretch::UltraCondensed,
        Stretch::ExtraCondensed,
        Stretch::Condensed,
        Stretch::SemiCondensed,
        Stretch::Normal,
        Stretch::SemiExpanded,
        Stretch::Expanded,
        Stretch::ExtraExpanded,
        Stretch::UltraExpanded,
    ];

    Some(FaceInfo {
        id: ID::dummy(),
        source: Source::File(reader.path()?),
        index: reader.number()?,
        families: reader
            .several(|reader| Some((reader.text()?.to_owned(), Language::English_UnitedStates)))?,
        post_script_name: reader.text()?.to_owned(),
        style: match reader.number()? {
            0 => Style::Normal,
            1 => Style::Italic,
            2 => Style::Oblique,
            _ => return None,
        },
        weight: Weight(u16::try_from(reader.number()?).ok()?),
        stretch: *WIDTHS.get((reader.number()? as usize).checked_sub(1)?)?,
        monospaced: reader.number()? != 0,
    })
}

fn write_face(writer: &mut Writer, face: &FaceInfo) {
    match &face.source {
        Source::File(path) | Source::SharedFile(path, _) => writer.path(path),
        Source::Binary(_) => writer.path(Path::new("")),
    }

    writer.number(face.index);
    writer.several(&face.families, |writer, (name, _)| writer.text(name));
    writer.text(&face.post_script_name);
    writer.number(match face.style {
        Style::Normal => 0,
        Style::Italic => 1,
        Style::Oblique => 2,
    });
    writer.number(u32::from(face.weight.0));
    writer.number(u32::from(face.stretch.to_number()));
    writer.number(u32::from(face.monospaced));
}

fn faces_in(files: &[PathBuf]) -> Vec<FaceInfo> {
    const MOST_READERS: usize = 8;

    let readers = thread::available_parallelism().map_or(1, usize::from);
    let share = files.len().div_ceil(readers.min(MOST_READERS)).max(1);

    thread::scope(|scope| {
        let readers: Vec<_> = files
            .chunks(share)
            .map(|files| {
                scope.spawn(move || {
                    let mut read = Database::new();

                    for file in files {
                        let _ = read.load_font_file(file);
                    }

                    read.faces().cloned().collect::<Vec<FaceInfo>>()
                })
            })
            .collect();

        readers
            .into_iter()
            .filter_map(|reader| reader.join().ok())
            .flatten()
            .collect()
    })
}

fn family_for(kind: &str, aliases: &[Alias], faces: &[FaceInfo]) -> Option<String> {
    let is_installed = |family: &&String| {
        faces
            .iter()
            .any(|face| face.families.iter().any(|(name, _)| name == *family) && is_read(face))
    };

    aliases
        .iter()
        .filter(|alias| alias.alias.eq_ignore_ascii_case(kind))
        .flat_map(|alias| {
            alias
                .prefer
                .iter()
                .chain(&alias.accept)
                .chain(&alias.default)
        })
        .find(is_installed)
        .cloned()
}

fn is_read(face: &FaceInfo) -> bool {
    const ANY_TEXT_HAS: &str = "agMR0";

    covers(face, ANY_TEXT_HAS)
}

fn is_a_font(path: &Path) -> bool {
    path.extension()
        .and_then(|kind| kind.to_str())
        .is_some_and(|kind| {
            ["ttf", "otf", "ttc", "otc"]
                .iter()
                .any(|known| kind.eq_ignore_ascii_case(known))
        })
}

fn settings() -> Vec<PathBuf> {
    const OF_THE_MACHINE: &str = "/etc/fonts";

    if let Some(asked) = env::var_os("FONTCONFIG_FILE") {
        return vec![PathBuf::from(asked)];
    }

    let own = folder_of("XDG_CONFIG_HOME", ".config").map(|folder| folder.join("fontconfig"));

    own.iter()
        .map(PathBuf::as_path)
        .chain([Path::new(OF_THE_MACHINE)])
        .flat_map(|folder| [folder.join("fonts.conf"), folder.join("conf.d")])
        .collect()
}

fn kept_in() -> Option<PathBuf> {
    folder_of("XDG_CACHE_HOME", ".cache").map(|folder| folder.join("vde/fonts"))
}

fn folder_of(variable: &str, under_home: &str) -> Option<PathBuf> {
    let absolute = |name: &str| {
        env::var_os(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };

    absolute(variable).or_else(|| Some(absolute("HOME")?.join(under_home)))
}

fn replaced(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let beside = path.with_added_extension(format!("{}.new", process::id()));

    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }

    let done = fs::write(&beside, bytes).and_then(|()| fs::rename(&beside, path));

    if done.is_err() {
        let _ = fs::remove_file(&beside);
    }

    done
}

#[cfg(test)]
mod tests {
    use std::{
        env, fs,
        path::{Path, PathBuf},
        process,
    };

    use super::Installed;

    struct Folder(PathBuf);

    impl Folder {
        fn named(name: &str) -> Self {
            let folder = env::temp_dir().join(format!("vde-text-{name}-{}", process::id()));

            fs::create_dir_all(folder.join("fonts")).unwrap();
            fs::write(
                folder.join("fonts.conf"),
                format!(
                    "<?xml version=\"1.0\"?><fontconfig><dir>{}</dir></fontconfig>",
                    folder.join("fonts").display()
                ),
            )
            .unwrap();
            Self(folder)
        }

        fn settings(&self) -> Vec<PathBuf> {
            vec![self.0.join("fonts.conf")]
        }

        fn install(&self, font: &Path) {
            fs::copy(font, self.0.join("fonts").join(font.file_name().unwrap())).unwrap();
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn a_font() -> PathBuf {
        Installed::searched(super::settings())
            .faces
            .iter()
            .find_map(|face| match &face.source {
                super::Source::File(path) => Some(path.clone()),
                _ => None,
            })
            .unwrap()
    }

    #[test]
    fn what_is_written_down_is_read_as_it_was() {
        let folder = Folder::named("written");

        folder.install(&a_font());

        let found = Installed::searched(folder.settings());
        let read = Installed::read(&found.written()).unwrap();

        assert!(!found.faces.is_empty());
        assert_eq!(read.written(), found.written());
        assert!(read.is_true_of(&folder.settings()));
    }

    #[test]
    fn a_font_that_comes_is_noticed_and_so_are_other_settings() {
        let folder = Folder::named("noticed");
        let found = Installed::searched(folder.settings());

        assert!(found.faces.is_empty());
        assert!(found.is_true_of(&folder.settings()));
        assert!(!found.is_true_of(&[PathBuf::from("/elsewhere")]));

        folder.install(&a_font());

        assert!(!found.is_true_of(&folder.settings()));
    }

    #[test]
    fn a_font_of_signs_alone_is_never_the_usual_one() {
        let installed = Installed::searched(super::settings());

        for usual in [&installed.plain, &installed.fixed].into_iter().flatten() {
            assert!(installed.faces.iter().any(|face| {
                face.families.iter().any(|(name, _)| name == usual) && super::is_read(face)
            }));
        }
    }

    #[test]
    fn what_is_broken_is_never_read() {
        let whole = Installed::searched(super::settings()).written();

        for length in [0, 5, whole.len() / 2, whole.len() - 1] {
            assert!(Installed::read(&whole[..length]).is_none());
        }

        assert!(Installed::read(&[u8::MAX; 64]).is_none());
    }
}
