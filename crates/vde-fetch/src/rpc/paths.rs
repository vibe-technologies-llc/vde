use std::{
    fs, io,
    path::{Component, Path, PathBuf},
};

const LONGEST_NAME: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NotAllowed {
    #[error("the folder must be given from the root")]
    NotFromTheRoot,
    #[error("the folder must not go back up with \"..\"")]
    GoesUp,
    #[error("the folder must lie in the home folder")]
    OutsideTheHome,
    #[error("hidden folders and files may not be written to")]
    Hidden,
    #[error("a part of the folder is no folder")]
    NoFolder,
    #[error("out must be a plain file name")]
    NotAName,
    #[error("a file of this name already exists")]
    Exists,
}

pub fn folder_allowed(
    said: &str,
    home: &Path,
    chosen_by_the_person: &[PathBuf],
) -> Result<PathBuf, NotAllowed> {
    let said = Path::new(said);

    if !said.is_absolute() {
        return Err(NotAllowed::NotFromTheRoot);
    }

    if said
        .components()
        .any(|part| matches!(part, Component::ParentDir))
    {
        return Err(NotAllowed::GoesUp);
    }

    if let Some(chosen) = chosen_by_the_person.iter().find(|chosen| *chosen == said) {
        return Ok(chosen.clone());
    }

    let real_home = fs::canonicalize(home).map_err(|_| NotAllowed::OutsideTheHome)?;
    let below = said
        .strip_prefix(home)
        .or_else(|_| said.strip_prefix(&real_home))
        .map_err(|_| NotAllowed::OutsideTheHome)?;

    if has_a_hidden_part(below) {
        return Err(NotAllowed::Hidden);
    }

    below
        .components()
        .try_fold(real_home.clone(), |at, part| stepped(&real_home, &at, part))
}

fn stepped(real_home: &Path, at: &Path, part: Component<'_>) -> Result<PathBuf, NotAllowed> {
    let next = at.join(part);

    match fs::symlink_metadata(&next) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(next),
        Err(_) => Err(NotAllowed::NoFolder),

        Ok(_) => {
            let real = fs::canonicalize(&next).map_err(|_| NotAllowed::NoFolder)?;
            let below = real
                .strip_prefix(real_home)
                .map_err(|_| NotAllowed::OutsideTheHome)?;

            if has_a_hidden_part(below) {
                return Err(NotAllowed::Hidden);
            }

            if !real.is_dir() {
                return Err(NotAllowed::NoFolder);
            }

            Ok(real)
        }
    }
}

fn has_a_hidden_part(path: &Path) -> bool {
    path.components()
        .any(|part| part.as_os_str().as_encoded_bytes().starts_with(b"."))
}

pub fn name_allowed(said: &str) -> Result<String, NotAllowed> {
    let has_odd_letters = said.chars().any(|letter| {
        letter.is_control()
            || matches!(letter, '/' | '\\')
            || matches!(letter, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
    });

    if said.starts_with('.') {
        return Err(NotAllowed::Hidden);
    }

    let is_plain = !said.is_empty()
        && said.len() <= LONGEST_NAME
        && !has_odd_letters
        && !said.starts_with(['-', '~', ' '])
        && !said.ends_with(['.', ' '])
        && said.split_whitespace().collect::<Vec<_>>().join(" ") == said;

    if is_plain {
        Ok(said.to_owned())
    } else {
        Err(NotAllowed::NotAName)
    }
}

pub fn is_free(folder: &Path, name: &str) -> Result<(), NotAllowed> {
    let wanted = folder.join(name);
    let unfinished = wanted.with_added_extension("part");

    let is_taken = [wanted, unfinished]
        .iter()
        .any(|path| path.symlink_metadata().is_ok());

    if is_taken {
        Err(NotAllowed::Exists)
    } else {
        Ok(())
    }
}
