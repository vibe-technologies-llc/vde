use std::{
    env,
    ffi::OsStr,
    fs, io,
    io::Write,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
};

use vde_toolkit::syntax::Language;
use vde_work::{Unsaved, saved};

use crate::words;

const MOST_FILES: usize = 500;

#[derive(Debug, thiserror::Error)]
pub enum Unremembered {
    #[error("{}", words::folder_not_made(folder.display(), vde_words::reason(source)))]
    Folder { folder: PathBuf, source: io::Error },
    #[error("{}", words::file_not_private(file.display(), vde_words::reason(source)))]
    Private { file: PathBuf, source: io::Error },
    #[error(transparent)]
    Written(#[from] Unsaved),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Remembered {
    files: Vec<(PathBuf, Language)>,
}

impl Remembered {
    pub fn place() -> Option<PathBuf> {
        state_file("vde/languages")
    }

    pub fn load_from(place: &Path) -> Self {
        let written = fs::read(place).unwrap_or_default();
        let files = written
            .split(|byte| *byte == b'\n')
            .filter_map(|line| {
                let tab = line.iter().position(|byte| *byte == b'\t')?;
                let language = Language::named(str::from_utf8(&line[..tab]).ok()?)?;
                let path = PathBuf::from(OsStr::from_bytes(&line[tab + 1..]));

                Some((path, language))
            })
            .collect();

        Self { files }
    }

    pub fn of(&self, path: &Path) -> Option<Language> {
        self.files
            .iter()
            .find(|(known, _)| known == path)
            .map(|(_, language)| *language)
    }

    pub fn remember(&mut self, path: &Path, language: Option<Language>) {
        self.files.retain(|(known, _)| known != path);

        let can_be_written = !path.as_os_str().as_bytes().contains(&b'\n');

        if let Some(language) = language.filter(|_| can_be_written) {
            self.files.push((path.to_path_buf(), language));
        }

        let too_many = self.files.len().saturating_sub(MOST_FILES);

        self.files.drain(..too_many);
    }

    pub fn save_to(&self, place: &Path) -> Result<(), Unremembered> {
        if let Some(folder) = place.parent() {
            fs::create_dir_all(folder).map_err(|source| Unremembered::Folder {
                folder: folder.to_path_buf(),
                source,
            })?;
        }

        saved(place, None, |into: &mut dyn Write| {
            for (path, language) in &self.files {
                into.write_all(language.name().as_bytes())?;
                into.write_all(b"\t")?;
                into.write_all(path.as_os_str().as_bytes())?;
                into.write_all(b"\n")?;
            }

            Ok(())
        })?;
        Ok(())
    }
}

pub fn state_file(name: &str) -> Option<PathBuf> {
    let absolute = |name| {
        env::var_os(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };

    absolute("XDG_STATE_HOME")
        .or_else(|| absolute("HOME").map(|home| home.join(".local/state")))
        .map(|folder| folder.join(name))
}

#[cfg(test)]
mod tests {
    use std::{env, fs, path::PathBuf, process};

    use vde_toolkit::syntax::Language;

    use super::{MOST_FILES, Remembered};

    #[test]
    fn a_language_chosen_for_a_file_is_kept_until_it_is_the_oldest_of_too_many() {
        let folder = env::temp_dir().join(format!("vde-editor-languages-{}", process::id()));
        let place = folder.join("vde/languages");
        let odd = PathBuf::from("/tmp/a\ttab and space");
        let mut remembered = Remembered::load_from(&place);

        remembered.remember(&odd, Some(Language::Rust));
        remembered.remember("/a".as_ref(), Some(Language::Plain));
        remembered.remember("/b\n".as_ref(), Some(Language::C));
        remembered.save_to(&place).unwrap();

        let loaded = Remembered::load_from(&place);

        assert_eq!(loaded, remembered);
        assert_eq!(loaded.of(&odd), Some(Language::Rust));
        assert_eq!(loaded.of("/a".as_ref()), Some(Language::Plain));
        assert_eq!(loaded.of("/b\n".as_ref()), None);

        remembered.remember("/a".as_ref(), None);

        assert_eq!(remembered.of("/a".as_ref()), None);

        for number in 0..MOST_FILES {
            remembered.remember(&PathBuf::from(format!("/{number}")), Some(Language::Go));
        }

        assert_eq!(remembered.of(&odd), None);
        assert_eq!(remembered.of("/0".as_ref()), Some(Language::Go));

        remembered.remember("/0".as_ref(), Some(Language::Zig));
        remembered.remember("/new".as_ref(), Some(Language::Zig));

        assert_eq!(remembered.of("/1".as_ref()), None);
        assert_eq!(remembered.of("/0".as_ref()), Some(Language::Zig));

        fs::remove_dir_all(&folder).unwrap();
    }
}
