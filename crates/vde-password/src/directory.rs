use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc::{Receiver, channel},
    thread,
    time::{Duration, Instant},
};

use crate::{
    error::{Error, Result},
    people::People,
};

#[derive(Clone, Debug)]
pub struct Directory {
    program: PathBuf,
}

struct Asked {
    program: Child,
    told: Receiver<Vec<u8>>,
}

impl Directory {
    pub const fn with(program: PathBuf) -> Self {
        Self { program }
    }

    pub fn found() -> Result<Self> {
        const PLACES: [&str; 3] = [
            "/usr/bin/getent",
            "/bin/getent",
            "/run/current-system/sw/bin/getent",
        ];

        PLACES
            .iter()
            .map(Path::new)
            .find(|path| path.is_file())
            .map(|path| Self::with(path.to_path_buf()))
            .ok_or(Error::NoDirectory)
    }

    pub fn all_known(&self, keys: &[&str], within: Duration) -> Result<People> {
        let until = Instant::now() + within;
        let asked = keys
            .iter()
            .map(|key| self.asked(&["passwd", "--", key]))
            .collect::<Result<Vec<_>>>()?;
        let mut found = Vec::new();
        let mut is_silent = false;

        for asked in asked {
            match asked.told_by(until) {
                Some(people) => found.extend(people.first().cloned()),
                None => is_silent = true,
            }
        }

        if is_silent && found.is_empty() {
            return Err(Error::DirectorySilent { waited: within });
        }

        Ok(People::of(found))
    }

    pub fn of_the_machine(&self, within: Duration) -> Result<People> {
        self.asked(&["-s", "systemd", "passwd"])?
            .told_by(Instant::now() + within)
            .ok_or(Error::DirectorySilent { waited: within })
    }

    fn asked(&self, arguments: &[&str]) -> Result<Asked> {
        const MOST: u64 = 1024 * 1024;

        let mut program = Command::new(&self.program)
            .args(arguments)
            .env_clear()
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|source| Error::NotLookedUp { source })?;
        let (tells, told) = channel();

        if let Some(output) = program.stdout.take() {
            thread::spawn(move || {
                let mut heard = Vec::new();

                if output.take(MOST).read_to_end(&mut heard).is_ok() {
                    let _ = tells.send(heard);
                }
            });
        }

        Ok(Asked { program, told })
    }
}

impl Asked {
    fn told_by(mut self, until: Instant) -> Option<People> {
        let heard = self
            .told
            .recv_timeout(until.saturating_duration_since(Instant::now()));

        let _ = self.program.kill();
        let _ = self.program.wait();

        heard
            .ok()
            .map(|heard| People::read(&String::from_utf8_lossy(&heard)))
    }
}

pub fn is_a_name(name: &str) -> bool {
    const LONGEST: usize = 256;

    !name.is_empty()
        && name.len() <= LONGEST
        && name.trim() == name
        && !name.starts_with(['-', '.', '+'])
        && !name.contains(|letter: char| letter == ':' || letter == '/' || letter.is_control())
        && !name.chars().all(|letter| letter.is_ascii_digit())
}

pub fn may_hold_others() -> bool {
    fs::read_to_string("/etc/nsswitch.conf").is_ok_and(|said| names_others(&said))
}

fn names_others(said: &str) -> bool {
    const HOLDS_NOBODY_ELSE: [&str; 5] = ["files", "compat", "systemd", "db", "mymachines"];

    said.lines()
        .map(|line| line.split('#').next().unwrap_or_default().trim())
        .filter_map(|line| line.strip_prefix("passwd:"))
        .flat_map(str::split_whitespace)
        .filter(|source| !source.starts_with('[') && !source.ends_with(']'))
        .any(|source| !HOLDS_NOBODY_ELSE.contains(&source))
}

#[cfg(test)]
mod tests {
    use std::{env, fs, os::unix::fs::PermissionsExt, path::PathBuf, process, time::Duration};

    use super::{Directory, is_a_name, names_others};
    use crate::error::Error;

    fn directory(name: &str) -> (Directory, PathBuf) {
        let folder = env::temp_dir().join(format!("vde-directory-{name}-{}", process::id()));
        let program = folder.join("getent");

        fs::create_dir_all(&folder).unwrap();
        fs::write(
            &program,
            r#"#!/bin/sh
homed='nora:x:60123:60123:Nora:/home/nora:/bin/bash'
case "$*" in
    "passwd -- nora") echo "$homed" ;;
    "passwd -- Carl") echo 'carl:*:1234567890:100:Carl:/home/carl:/bin/sh' ;;
    "passwd -- slow") exec sleep 30 ;;
    "-s systemd passwd") echo "$homed" ;;
    *) exit 2 ;;
esac
"#,
        )
        .unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();

        (Directory::with(program), folder)
    }

    #[test]
    fn people_of_a_directory_are_found_by_their_names_and_those_of_the_machine_are_listed() {
        let (directory, folder) = directory("found");
        let patience = Duration::from_secs(5);

        let found = directory
            .all_known(&["nora", "Carl", "eve"], patience)
            .unwrap();

        let nora = found.named("nora").unwrap();
        let carl = found.named("carl").unwrap();

        assert!(nora.may_log_in() && nora.is_checkable);
        assert!(carl.may_log_in() && !carl.is_checkable);
        assert_eq!(found.who_may_log_in().count(), 2);
        assert_eq!(
            directory.of_the_machine(patience).unwrap().named("nora"),
            Some(nora)
        );

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_directory_that_does_not_answer_is_not_waited_for_and_holds_up_no_other_name() {
        let (directory, folder) = directory("slow");
        let soon = Duration::from_millis(500);

        assert!(matches!(
            directory.all_known(&["slow"], soon),
            Err(Error::DirectorySilent { .. })
        ));

        let found = directory.all_known(&["slow", "nora"], soon).unwrap();

        assert!(found.named("nora").is_some());

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn what_could_be_taken_for_a_number_an_option_or_a_path_is_no_name() {
        for name in [
            "ada",
            "ada@example.org",
            "DOMAIN\\ada",
            "Ada Lovelace",
            "élodie",
        ] {
            assert!(is_a_name(name), "{name}");
        }

        let long = "a".repeat(257);

        for name in [
            "", " ada", "ada ", "1000", "-s", "a:b", "../x", "a/b", "a\nb", "+ada", &long,
        ] {
            assert!(!is_a_name(name), "{name}");
        }
    }

    #[test]
    fn only_a_machine_that_asks_elsewhere_may_have_people_who_are_not_listed() {
        assert!(!names_others("passwd: files systemd\nshadow: files sss\n"));
        assert!(!names_others(
            "passwd: compat [NOTFOUND=return] mymachines # sss\n"
        ));
        assert!(names_others("passwd: files sss\n"));
        assert!(names_others("  passwd:\tfiles systemd ldap\n"));
        assert!(!names_others(""));
    }
}
