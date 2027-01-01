use std::{
    ffi::OsString,
    fs::{self, File},
    io::{self, Read},
    os::unix::{
        ffi::OsStringExt,
        fs::{MetadataExt, PermissionsExt},
    },
    path::{Path, PathBuf},
};

use vde_core::address_of;

use crate::{
    command::run_words,
    error::{Error, Result},
    mimes::Mimes,
    used::{state_of_the_desktop, written_whole},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DoubleClickRuns {
    list: PathBuf,
}

impl DoubleClickRuns {
    pub fn of_the_person() -> Option<Self> {
        state_of_the_desktop().map(|folder| Self::kept_in(folder.join("double-click-runs")))
    }

    pub const fn kept_in(list: PathBuf) -> Self {
        Self { list }
    }

    pub fn holds(&self, file: &Path) -> bool {
        mark_of(file).is_ok_and(|mark| {
            fs::read_to_string(&self.list).is_ok_and(|list| list.lines().any(|line| line == mark))
        })
    }

    pub fn set(&self, file: &Path, is_run: bool) -> Result<()> {
        let not_kept = |source| Error::NotKept {
            path: self.list.clone(),
            source,
        };

        let mark = is_run
            .then(|| mark_of(file))
            .transpose()
            .map_err(not_kept)?;

        let before = match fs::read_to_string(&self.list) {
            Ok(before) => before,
            Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
            Err(error) => return Err(not_kept(error)),
        };

        let address = address_of(file);
        let after: String = before
            .lines()
            .filter(|line| line.split(' ').nth(2) != Some(address.as_str()))
            .chain(mark.as_deref())
            .map(|line| format!("{line}\n"))
            .collect();

        written_whole(&self.list, &after).map_err(not_kept)
    }
}

pub fn is_a_program(mimes: &Mimes, kind: &str) -> bool {
    const PROGRAMS: [&str; 16] = [
        "application/x-executable",
        "application/x-sharedlib",
        "application/x-pie-executable",
        "application/x-shellscript",
        "text/x-shellscript",
        "application/java-archive",
        "application/x-msdownload",
        "application/x-ms-dos-executable",
        "application/x-ms-shortcut",
        "application/x-msi",
        "application/x-bat",
        "application/x-powershell",
        "application/x-php",
        "text/vbscript",
        "text/tcl",
        "text/x-tcl",
    ];

    mimes
        .lineage(kind)
        .iter()
        .any(|kind| PROGRAMS.contains(&kind.as_str()))
}

pub fn holds_text(file: &Path) -> bool {
    start_of(file).is_ok_and(|start| !start.contains(&0))
}

pub fn run_a_file(
    file: &Path,
    kind: &str,
    mimes: &Mimes,
    environment: &[(&str, String)],
) -> Result<()> {
    let words = words_to_run(file, &mimes.lineage(kind))?;

    run_words(name_of(file), words, file.parent(), environment)
}

fn words_to_run(file: &Path, lineage: &[String]) -> Result<Vec<OsString>> {
    const INTERPRETERS: [(&str, &[&str]); 7] = [
        ("application/java-archive", &["java", "-jar"]),
        ("text/x-python", &["python3"]),
        ("application/x-perl", &["perl"]),
        ("application/x-ruby", &["ruby"]),
        ("text/x-lua", &["lua"]),
        ("text/x-shellscript", &["sh"]),
        ("application/x-shellscript", &["sh"]),
    ];

    let not_started = |source| Error::NotStarted {
        name: name_of(file),
        source,
    };

    let about = fs::metadata(file).map_err(not_started)?;
    let start = start_of(file).map_err(not_started)?;

    let can_be_run = about.permissions().mode() & 0o111 != 0;
    let is_native = start.starts_with(b"\x7fELF");
    let said_in_its_first_line: Option<Vec<OsString>> = start.strip_prefix(b"#!").map(|rest| {
        rest.split(|byte| *byte == b'\n')
            .next()
            .unwrap_or_default()
            .split(u8::is_ascii_whitespace)
            .filter(|word| !word.is_empty())
            .map(|word| OsString::from_vec(word.to_vec()))
            .collect()
    });

    if can_be_run && (is_native || said_in_its_first_line.is_some()) {
        return Ok(vec![file.into()]);
    }

    if is_native {
        return Err(Error::NotMarkedAsAProgram {
            name: name_of(file),
        });
    }

    let interpreter = said_in_its_first_line
        .filter(|words| !words.is_empty())
        .or_else(|| {
            let (_, words) = INTERPRETERS
                .iter()
                .find(|(kind, _)| lineage.iter().any(|known| known == kind))?;

            Some(words.iter().map(OsString::from).collect())
        });

    match interpreter {
        Some(mut words) => {
            words.push(file.into());
            Ok(words)
        }

        None => Err(Error::NothingRunsIt {
            name: name_of(file),
        }),
    }
}

fn mark_of(file: &Path) -> io::Result<String> {
    let about = fs::metadata(file)?;

    Ok(format!(
        "{} {} {}",
        about.dev(),
        about.ino(),
        address_of(file)
    ))
}

fn start_of(file: &Path) -> io::Result<Vec<u8>> {
    let mut start = Vec::new();

    File::open(file)?.take(512).read_to_end(&mut start)?;

    Ok(start)
}

fn name_of(file: &Path) -> String {
    file.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

#[cfg(test)]
mod tests {
    use std::{
        env,
        ffi::OsString,
        fs,
        os::unix::fs::PermissionsExt,
        path::{Path, PathBuf},
        process,
    };

    use super::{DoubleClickRuns, holds_text, is_a_program, words_to_run};
    use crate::{error::Error, mimes::Mimes};

    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let folder = env::temp_dir().join(format!("vde-double-click-{name}-{}", process::id()));

            fs::create_dir_all(&folder).unwrap();
            Self(folder)
        }

        fn file(&self, name: &str, holds: &[u8], mode: u32) -> PathBuf {
            let path = self.0.join(name);

            fs::write(&path, holds).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
            path
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn words(file: &Path, kind: &str) -> Vec<OsString> {
        words_to_run(file, &[kind.to_owned()]).unwrap()
    }

    #[test]
    fn only_the_very_file_that_was_allowed_is_run_and_only_until_it_is_taken_back() {
        let folder = Scratch::new("allowed");
        let runs = DoubleClickRuns::kept_in(folder.0.join("state/list"));
        let (one, other) = (
            folder.file("one two.sh", b"#!/bin/sh\n", 0o755),
            folder.file("other.sh", b"#!/bin/sh\n", 0o755),
        );

        assert!(!runs.holds(&one));

        runs.set(&one, true).unwrap();
        runs.set(&other, true).unwrap();
        runs.set(&one, true).unwrap();

        assert!(runs.holds(&one) && runs.holds(&other));
        assert_eq!(
            fs::read_to_string(folder.0.join("state/list"))
                .unwrap()
                .lines()
                .count(),
            2
        );

        runs.set(&one, false).unwrap();

        assert!(!runs.holds(&one) && runs.holds(&other));

        let replacement = folder.file("fetched", b"#!/bin/sh\n", 0o755);

        fs::rename(replacement, &other).unwrap();

        assert!(!runs.holds(&other));
    }

    #[test]
    fn what_another_program_would_run_is_a_program_as_well_and_a_document_is_none() {
        let mimes = Mimes::default();

        for kind in [
            "application/java-archive",
            "application/x-msdownload",
            "application/x-ms-shortcut",
            "application/x-powershell",
            "text/x-shellscript",
            "text/vbscript",
        ] {
            assert!(is_a_program(&mimes, kind), "{kind}");
        }

        for kind in ["text/plain", "application/pdf", "image/png"] {
            assert!(!is_a_program(&mimes, kind), "{kind}");
        }
    }

    #[test]
    fn a_file_is_run_by_itself_or_by_what_its_first_line_or_its_kind_names() {
        let folder = Scratch::new("words");
        let script = folder.file("script", b"#!/usr/bin/env python3\n", 0o755);
        let unmarked = folder.file("unmarked", b"#!/usr/bin/env python3\n", 0o644);
        let plain = folder.file("plain.py", b"print(1)\n", 0o644);
        let jar = folder.file("game.jar", b"PK\x03\x04\0\0", 0o644);
        let native = folder.file("native", b"\x7fELF\x02\x01\x01\0", 0o644);

        assert_eq!(words(&script, "text/x-python"), [script.as_os_str()]);
        assert_eq!(
            words(&unmarked, "text/x-python"),
            [
                OsString::from("/usr/bin/env"),
                "python3".into(),
                unmarked.clone().into()
            ]
        );
        assert_eq!(
            words(&plain, "text/x-python"),
            [OsString::from("python3"), plain.clone().into()]
        );
        assert_eq!(
            words(&jar, "application/java-archive"),
            [OsString::from("java"), "-jar".into(), jar.clone().into()]
        );
        assert!(matches!(
            words_to_run(&native, &["application/x-executable".to_owned()]),
            Err(Error::NotMarkedAsAProgram { .. })
        ));
        assert!(matches!(
            words_to_run(&jar, &["application/x-msi".to_owned()]),
            Err(Error::NothingRunsIt { .. })
        ));
        assert!(holds_text(&plain) && !holds_text(&jar));
    }
}
