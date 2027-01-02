use std::{
    fs,
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc::{Receiver, RecvTimeoutError, channel},
    thread,
    time::{Duration, Instant},
};

use crate::{
    error::{Error, Result},
    people::{People, Person, administrator_groups, administrators, is_unsafe_letter},
};

#[derive(Clone, Debug)]
pub struct Directory {
    program: PathBuf,
}

#[derive(Clone, Debug, Default)]
pub struct Listed {
    pub people: People,
    pub is_cut_short: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AdministratorGroups {
    pub names: Vec<String>,
    pub numbers: Vec<u32>,
}

struct Asked {
    program: Child,
    told: Receiver<Vec<u8>>,
}

enum Line {
    Person(Person),
    CutShort,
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

    pub fn listed(&self, most: usize, within: Duration) -> Result<Listed> {
        const LONGEST_LINE: usize = 4096;

        if most == 0 {
            return Ok(Listed::default());
        }

        let until = Instant::now() + within;
        let max_lines = most.saturating_mul(20).max(4096);
        let mut program = Command::new(&self.program)
            .arg("passwd")
            .env_clear()
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|source| Error::NotLookedUp { source })?;
        let (tells, told) = channel();

        if let Some(output) = program.stdout.take() {
            thread::spawn(move || {
                let mut reader = BufReader::new(output);
                let mut raw = Vec::new();
                let mut lines = 0_usize;

                while lines < max_lines {
                    raw.clear();

                    let Ok(read) = (&mut reader)
                        .take(LONGEST_LINE as u64)
                        .read_until(b'\n', &mut raw)
                    else {
                        break;
                    };

                    if read == 0 {
                        return;
                    }

                    lines += 1;

                    if read == LONGEST_LINE && raw.last() != Some(&b'\n') {
                        while raw.last() != Some(&b'\n') {
                            raw.clear();

                            match (&mut reader)
                                .take(LONGEST_LINE as u64)
                                .read_until(b'\n', &mut raw)
                            {
                                Ok(0) | Err(_) => return,
                                Ok(_) => {}
                            }
                        }

                        continue;
                    }

                    let line = String::from_utf8_lossy(&raw);
                    let line = line.trim_end_matches(['\r', '\n']);

                    if let Some(person) = Person::read(line).filter(Person::may_log_in)
                        && tells.send(Line::Person(person)).is_err()
                    {
                        return;
                    }
                }

                let _ = tells.send(Line::CutShort);
            });
        }

        let mut found = Vec::new();
        let mut is_cut_short = false;
        let mut timed_out = false;

        loop {
            match told.recv_timeout(until.saturating_duration_since(Instant::now())) {
                Ok(Line::Person(person)) => {
                    if found.len() < most {
                        found.push(person);
                    } else {
                        is_cut_short = true;
                        break;
                    }
                }

                Ok(Line::CutShort) => {
                    is_cut_short = true;
                    break;
                }

                Err(RecvTimeoutError::Disconnected) => break,

                Err(RecvTimeoutError::Timeout) => {
                    timed_out = true;
                    break;
                }
            }
        }

        drop(told);

        let _ = program.kill();
        let _ = program.wait();

        if timed_out && found.is_empty() {
            return Err(Error::DirectorySilent { waited: within });
        }

        Ok(Listed {
            people: People::of(found),
            is_cut_short: is_cut_short || timed_out,
        })
    }

    pub fn administrators(&self, within: Duration) -> Result<AdministratorGroups> {
        let until = Instant::now() + within;
        let asked = ["wheel", "sudo"]
            .into_iter()
            .map(|group| self.asked(&["group", "--", group]))
            .collect::<Result<Vec<_>>>()?;
        let mut groups = AdministratorGroups::default();
        let mut answered = 0_usize;

        for asked in asked {
            let Some(bytes) = asked.bytes_by(until) else {
                continue;
            };

            answered += 1;

            let text = String::from_utf8_lossy(&bytes);

            for name in administrators(&text) {
                if !groups.names.iter().any(|known| known == name) {
                    groups.names.push(name.to_owned());
                }
            }

            for number in administrator_groups(&text) {
                if !groups.numbers.contains(&number) {
                    groups.numbers.push(number);
                }
            }
        }

        if answered == 0 {
            return Err(Error::DirectorySilent { waited: within });
        }

        Ok(groups)
    }

    pub fn administrators_by_groups(
        &self,
        names: &[&str],
        groups: &[u32],
        within: Duration,
    ) -> Vec<String> {
        const MOST: usize = 16;

        if names.is_empty() || groups.is_empty() {
            return Vec::new();
        }

        let until = Instant::now() + within;
        let asked: Vec<(&str, Asked)> = names
            .iter()
            .copied()
            .filter(|name| is_a_name(name))
            .take(MOST)
            .filter_map(|name| Some((name, self.asked(&["initgroups", "--", name]).ok()?)))
            .collect();
        let mut found = Vec::new();

        for (name, asked) in asked {
            let Some(bytes) = asked.bytes_by(until) else {
                continue;
            };

            let text = String::from_utf8_lossy(&bytes);
            let is_member = text
                .lines()
                .filter_map(|line| line.strip_prefix(name))
                .flat_map(str::split_whitespace)
                .filter_map(|word| word.parse::<u32>().ok())
                .any(|group| groups.contains(&group));

            if is_member {
                found.push(name.to_owned());
            }
        }

        found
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
    fn bytes_by(mut self, until: Instant) -> Option<Vec<u8>> {
        let heard = self
            .told
            .recv_timeout(until.saturating_duration_since(Instant::now()));

        let _ = self.program.kill();
        let _ = self.program.wait();

        heard.ok()
    }

    fn told_by(self, until: Instant) -> Option<People> {
        self.bytes_by(until)
            .map(|heard| People::read(&String::from_utf8_lossy(&heard)))
    }
}

pub fn is_a_name(name: &str) -> bool {
    const LONGEST: usize = 256;

    !name.is_empty()
        && name.len() <= LONGEST
        && name.trim() == name
        && !name.starts_with(['-', '.', '+'])
        && !name.contains(|letter: char| letter == ':' || letter == '/' || is_unsafe_letter(letter))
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

    #[test]
    fn a_huge_directory_is_cut_short_and_system_accounts_are_left_out() {
        let folder = env::temp_dir().join(format!("vde-directory-many-{}", process::id()));
        let program = folder.join("getent");

        fs::create_dir_all(&folder).unwrap();
        fs::write(
            &program,
            r#"#!/bin/sh
if [ "$1" = "passwd" ]; then
    echo 'root:x:0:0:root:/root:/bin/bash'
    echo 'nobody:x:65534:65534:Nobody:/:/bin/sh'
    echo 'dyn:x:61184:61184:Dynamic:/:/bin/sh'
    i=1
    while [ "$i" -le 50000 ]; do
        echo "user$i:*:$((70000 + i)):100:User $i:/home/user$i:/bin/sh"
        i=$((i + 1))
    done
fi
"#,
        )
        .unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();

        let listed = Directory::with(program)
            .listed(25, Duration::from_secs(5))
            .unwrap();

        assert!(listed.is_cut_short);
        assert_eq!(listed.people.all().len(), 25);
        assert_eq!(listed.people.named("root"), None);
        assert_eq!(listed.people.named("nobody"), None);
        assert_eq!(listed.people.named("dyn"), None);
        assert_eq!(listed.people.named("user1").unwrap().number, 70_001);

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn administrators_come_from_the_directory_and_from_their_groups() {
        let folder = env::temp_dir().join(format!("vde-directory-admins-{}", process::id()));
        let program = folder.join("getent");

        fs::create_dir_all(&folder).unwrap();
        fs::write(
            &program,
            r#"#!/bin/sh
case "$*" in
    "group -- wheel") echo 'wheel:x:10:ada,nora' ;;
    "group -- sudo") exit 2 ;;
    "initgroups -- carl") echo 'carl 100 10' ;;
    "initgroups -- dana") echo 'dana 100' ;;
    *) exit 2 ;;
esac
"#,
        )
        .unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();

        let directory = Directory::with(program);
        let patience = Duration::from_secs(5);

        let admins = directory.administrators(patience).unwrap();

        assert_eq!(admins.names, ["ada", "nora"]);
        assert_eq!(admins.numbers, [10]);
        assert_eq!(
            directory.administrators_by_groups(&["carl", "dana"], &admins.numbers, patience),
            ["carl"]
        );

        fs::remove_dir_all(folder).unwrap();
    }
}
