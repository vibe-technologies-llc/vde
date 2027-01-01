use std::{
    ffi::{OsStr, OsString},
    fs,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::{
    error::{Error, Result},
    watching::Watching,
};

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Skips {
    pub hidden: bool,
    pub named: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Weighed {
    pub files: u64,
    pub bytes: u64,
    pub kept_files: u64,
    pub kept_bytes: u64,
    pub hidden_files: u64,
    pub hidden_name: Option<OsString>,
}

#[derive(Clone, Copy, Default)]
struct Within {
    is_hidden: bool,
    is_skipped: bool,
}

impl Skips {
    pub fn skips(&self, name: &OsStr) -> bool {
        self.hidden && is_hidden(name) || self.is_named(name)
    }

    fn is_named(&self, name: &OsStr) -> bool {
        !self.named.is_empty() && {
            let name: Vec<char> = name.to_string_lossy().to_lowercase().chars().collect();

            self.named.iter().any(|pattern| {
                let pattern: Vec<char> = pattern.to_lowercase().chars().collect();

                fits(&pattern, &name)
            })
        }
    }
}

impl Weighed {
    fn take(
        &mut self,
        path: &Path,
        skips: &Skips,
        above: Within,
        watching: &dyn Watching,
    ) -> Result<()> {
        if watching.is_stopped() {
            return Err(Error::Stopped);
        }

        let name = path.file_name().unwrap_or_default();
        let Ok(about) = fs::symlink_metadata(path) else {
            return Ok(());
        };
        let within = Within {
            is_hidden: above.is_hidden || is_hidden(name),
            is_skipped: above.is_skipped || skips.skips(name),
        };

        if within.is_hidden && !above.is_hidden && self.hidden_name.is_none() {
            self.hidden_name = Some(name.to_os_string());
        }

        if about.is_dir() {
            let mut inside: Vec<PathBuf> = fs::read_dir(path)
                .into_iter()
                .flatten()
                .flatten()
                .map(|entry| entry.path())
                .collect();

            inside.sort();

            return inside
                .iter()
                .try_for_each(|path| self.take(path, skips, within, watching));
        }

        let bytes = if about.is_file() { about.len() } else { 0 };

        self.files += 1;
        self.bytes += bytes;
        self.hidden_files += u64::from(within.is_hidden);

        if !within.is_skipped {
            self.kept_files += 1;
            self.kept_bytes += bytes;
        }

        Ok(())
    }
}

pub fn weighed(sources: &[PathBuf], skips: &Skips, watching: &dyn Watching) -> Result<Weighed> {
    let mut weighed = Weighed::default();

    for source in sources {
        weighed.take(source, skips, Within::default(), watching)?;
    }

    Ok(weighed)
}

fn is_hidden(name: &OsStr) -> bool {
    name.as_bytes().starts_with(b".")
}

fn fits(pattern: &[char], name: &[char]) -> bool {
    let (mut at, mut within) = (0, 0);
    let mut star = None;

    while within < name.len() {
        match pattern.get(at) {
            Some('*') => {
                star = Some((at, within));
                at += 1;
            }

            Some(sign) if *sign == '?' || *sign == name[within] => {
                at += 1;
                within += 1;
            }

            _ => {
                let Some((star_at, from)) = star else {
                    return false;
                };

                star = Some((star_at, from + 1));
                at = star_at + 1;
                within = from + 1;
            }
        }
    }

    pattern[at..].iter().all(|sign| *sign == '*')
}

#[cfg(test)]
mod tests {
    use std::{ffi::OsStr, fs};

    use super::{Skips, Weighed, weighed};
    use crate::{scratch::Scratch, watching::Unwatched};

    fn named(patterns: &[&str]) -> Skips {
        Skips {
            hidden: false,
            named: patterns
                .iter()
                .map(|pattern| (*pattern).to_owned())
                .collect(),
        }
    }

    #[test]
    fn stars_and_question_marks_stand_for_letters_and_large_ones_count_as_small() {
        let skips = |pattern: &str, name: &str| named(&[pattern]).skips(OsStr::new(name));

        assert!(skips("*.tmp", "notes.TMP") && skips("*.tmp", ".tmp"));
        assert!(skips("Thumbs.db", "thumbs.DB") && !skips("Thumbs.db", "Thumbs.db2"));
        assert!(skips("a*b*c", "a-b-b-c") && !skips("a*b*c", "a-b-b-d"));
        assert!(skips("?.txt", "ż.txt") && !skips("?.txt", "ab.txt"));
        assert!(skips("*", "anything") && !skips("", "anything"));
    }

    #[test]
    fn what_is_skipped_is_weighed_apart_with_all_that_lies_in_it() {
        let scratch = Scratch::new("weighed");
        let tree = scratch.at("tree");

        fs::create_dir_all(tree.join(".git/objects")).unwrap();
        fs::write(tree.join("a.txt"), "1234").unwrap();
        fs::write(tree.join("b.tmp"), "12").unwrap();
        fs::write(tree.join(".git/objects/one"), "123").unwrap();
        fs::write(tree.join(".git/two"), "1").unwrap();

        let all = weighed(std::slice::from_ref(&tree), &Skips::default(), &Unwatched).unwrap();

        assert_eq!(
            all,
            Weighed {
                files: 4,
                bytes: 10,
                kept_files: 4,
                kept_bytes: 10,
                hidden_files: 2,
                hidden_name: Some(".git".into()),
            }
        );

        let skips = Skips {
            hidden: true,
            ..named(&["*.tmp"])
        };
        let kept = weighed(&[tree], &skips, &Unwatched).unwrap();

        assert_eq!((kept.kept_files, kept.kept_bytes), (1, 4));
        assert_eq!((kept.files, kept.hidden_files), (4, 2));
    }
}
