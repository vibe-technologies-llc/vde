use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

use crate::{
    naming::{SHEBANG, folders_of_programs, found, head_of, is_a_shell, without_env},
    wrapper::{HandsOn, Word, handed_on_by},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Behind {
    Program(PathBuf),
    NotFound(String),
}

pub fn what_is_behind(words: &[OsString]) -> Option<Behind> {
    let words: Option<Vec<Word>> = words
        .iter()
        .map(|word| word.to_str().map(Word::said))
        .collect();

    behind(&words?, &folders_of_programs(), 0)
}

fn behind(words: &[Word], folders: &[PathBuf], followed: u8) -> Option<Behind> {
    const MOST_FOLLOWED: u8 = 3;

    let (first, rest) = without_env(words)
        .split_first()
        .filter(|(first, _)| first.is_known && !first.text.is_empty())?;
    let is_a_path = first.text.contains('/');

    let program = match found(&first.text, folders) {
        Some(program) => program,

        None if Path::new(&first.text).is_absolute() && Path::new(&first.text).exists() => {
            return Some(Behind::Program(PathBuf::from(&first.text)));
        }

        None if is_a_path && !first.text.starts_with('/') => return None,
        None => return Some(Behind::NotFound(first.text.clone())),
    };
    let next = (followed < MOST_FOLLOWED)
        .then(|| handed_on_to(&program, rest, folders, followed + 1))
        .flatten();

    Some(next.unwrap_or(Behind::Program(program)))
}

fn handed_on_to(
    script: &Path,
    arguments: &[Word],
    folders: &[PathBuf],
    followed: u8,
) -> Option<Behind> {
    let head = head_of(script)?;
    let told = String::from_utf8_lossy(head.strip_prefix(SHEBANG)?);

    let (shebang, text) = told.split_once('\n')?;
    let is_of_a_shell = shebang
        .split_whitespace()
        .any(|word| is_a_shell(Path::new(word)));

    if !is_of_a_shell {
        return None;
    }

    let ways = match handed_on_by(text, script) {
        HandsOn::Nowhere => return None,
        HandsOn::AtItsEnd(words) => vec![words],
        HandsOn::OnTheWay(ways) => ways,
    };
    let mut ends = ways.iter().map(|words| {
        let words: Vec<Word> = words
            .iter()
            .flat_map(|word| {
                if word.is_all_the_arguments() {
                    arguments.to_vec()
                } else {
                    vec![word.clone()]
                }
            })
            .collect();

        behind(&words, folders, followed)
    });

    let first = ends.next()??;

    ends.all(|end| end.as_ref() == Some(&first))
        .then_some(first)
}

#[cfg(test)]
mod tests {
    use std::{env, ffi::OsString, fs, os::unix::fs::PermissionsExt, path::PathBuf, process};

    use super::{Behind, what_is_behind};

    struct Folder(PathBuf);

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    impl Folder {
        fn made() -> Self {
            let folder = env::temp_dir().join(format!("vde-kin-behind-{}", process::id()));

            fs::create_dir_all(&folder).unwrap();
            Self(fs::canonicalize(folder).unwrap())
        }

        fn file(&self, name: &str, holds: &str) -> PathBuf {
            let path = self.0.join(name);

            fs::write(&path, holds).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
            path
        }
    }

    #[test]
    fn the_program_a_wrapper_hands_on_to_is_found_and_so_is_that_it_is_not_there() {
        let folder = Folder::made();
        let program = folder.file("tool", "\x7fELF");
        let wrapper = |said: &str| {
            let path = folder.file("wrapper", &format!("#!/bin/sh\n{said}\n"));

            what_is_behind(
                &["env", "A=1"]
                    .map(OsString::from)
                    .into_iter()
                    .chain([path.into()])
                    .collect::<Vec<_>>(),
            )
        };
        let gone = folder.0.join("gone").display().to_string();
        let itself = Behind::Program(folder.0.join("wrapper"));

        assert_eq!(
            what_is_behind(&[program.clone().into()]),
            Some(Behind::Program(program.clone()))
        );
        assert_eq!(
            wrapper("cd /tmp\nexec \"$(dirname \"$0\")/tool\" \"$@\""),
            Some(Behind::Program(program))
        );
        assert_eq!(
            wrapper(&format!("exec {gone} \"$@\"")),
            Some(Behind::NotFound(gone))
        );
        assert_eq!(
            wrapper("exec no-such-interpreter app.jar"),
            Some(Behind::NotFound("no-such-interpreter".to_owned()))
        );
        assert_eq!(wrapper("no-such-program\ntrue"), Some(itself));
        assert_eq!(what_is_behind(&["./tool".into()]), None);
    }
}
