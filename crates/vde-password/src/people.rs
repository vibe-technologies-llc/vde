use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

use crate::{
    directory::{Directory, is_a_name},
    error::{Error, Result},
};

const PATIENCE: Duration = Duration::from_secs(10);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Person {
    pub name: String,
    pub called: String,
    pub shell: PathBuf,
    pub number: u32,
    pub is_checkable: bool,
}

#[derive(Clone, Debug, Default)]
pub struct People(Vec<Person>);

impl Person {
    fn read(line: &str) -> Option<Self> {
        let mut parts = line.split(':');

        let name = parts.next().filter(|name| !name.is_empty())?;
        let kept = parts.next()?;
        let number = parts.next()?.parse().ok()?;
        let called = parts.nth(1)?.split(',').next()?.trim();
        let shell = parts.nth(1)?.trim();

        Some(Self {
            name: name.to_owned(),
            called: if called.is_empty() { name } else { called }.to_owned(),
            shell: PathBuf::from(if shell.is_empty() { "/bin/sh" } else { shell }),
            number,
            is_checkable: kept == "x" || kept.starts_with('$'),
        })
    }

    pub fn has_a_home_of_homed(&self) -> bool {
        const OF_HOMED: std::ops::RangeInclusive<u32> = 60_001..=60_513;

        OF_HOMED.contains(&self.number)
    }

    pub fn may_log_in(&self) -> bool {
        const OF_PEOPLE: std::ops::RangeInclusive<u32> = 1000..=60_513;
        const ABOVE_THOSE_OF_THE_SYSTEM: std::ops::Range<u32> = 65_536..u32::MAX;
        const SHELLS_OF_NOBODY: [&str; 4] = ["nologin", "false", "true", "git-shell"];

        let has_a_shell = self
            .shell
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| !SHELLS_OF_NOBODY.contains(&name));

        let is_of_a_person =
            OF_PEOPLE.contains(&self.number) || ABOVE_THOSE_OF_THE_SYSTEM.contains(&self.number);

        is_of_a_person && has_a_shell
    }
}

pub fn person_named(name: &str) -> Result<Option<Person>> {
    if !is_a_name(name) {
        return Ok(None);
    }

    if let Some(known) = People::here()?.named(name) {
        return Ok(Some(known.clone()));
    }

    Ok(Directory::found()?
        .all_known(&[name], PATIENCE)?
        .first()
        .cloned())
}

pub fn person_numbered(number: u32) -> Result<Option<Person>> {
    if let Some(known) = People::here()?.numbered(number) {
        return Ok(Some(known.clone()));
    }

    Ok(Directory::found()?
        .all_known(&[&number.to_string()], PATIENCE)?
        .numbered(number)
        .cloned())
}

pub fn picture_of(name: &str) -> Option<PathBuf> {
    const PICTURES: &str = "/var/lib/AccountsService/icons";

    let is_a_name = !name.is_empty() && !name.contains('/') && !name.starts_with('.');
    let picture = Path::new(PICTURES).join(name);

    (is_a_name && picture.is_file()).then_some(picture)
}

pub fn administrators(groups: &str) -> impl Iterator<Item = &str> {
    const OF_ADMINISTRATORS: [&str; 2] = ["wheel", "sudo"];

    groups.lines().flat_map(|line| {
        let mut parts = line.split(':');

        let is_of_them = parts
            .next()
            .is_some_and(|group| OF_ADMINISTRATORS.contains(&group));
        let members = parts.nth(2).filter(|_| is_of_them).unwrap_or_default();

        members
            .split(',')
            .map(str::trim)
            .filter(|name| !name.is_empty())
    })
}

impl People {
    pub fn here() -> Result<Self> {
        let known = fs::read("/etc/passwd").map_err(|source| Error::NoPeople { source })?;
        let mut people = Self::read(&String::from_utf8_lossy(&known));

        for person in &mut people.0 {
            person.is_checkable = true;
        }

        Ok(people)
    }

    pub(crate) const fn of(people: Vec<Person>) -> Self {
        Self(people)
    }

    pub fn read(known: &str) -> Self {
        Self(known.lines().filter_map(Person::read).collect())
    }

    pub fn who_runs_this() -> Result<Person> {
        let person = rustix::process::getuid().as_raw();

        if let Some(known) = Self::here()?.numbered(person) {
            return Ok(known.clone());
        }

        Directory::found()?
            .all_known(&[&person.to_string()], PATIENCE)?
            .numbered(person)
            .cloned()
            .ok_or(Error::Nobody { person })
    }

    pub fn first(&self) -> Option<&Person> {
        self.0.first()
    }

    fn numbered(&self, number: u32) -> Option<&Person> {
        self.0.iter().find(|person| person.number == number)
    }

    pub fn named(&self, name: &str) -> Option<&Person> {
        self.0.iter().find(|person| person.name == name)
    }

    pub fn who_may_log_in(&self) -> impl Iterator<Item = &Person> {
        self.0.iter().filter(|person| person.may_log_in())
    }
}

#[cfg(test)]
mod tests {
    use super::{People, administrators, picture_of};

    #[test]
    fn administrators_are_those_of_the_groups_that_may_do_anything() {
        let groups = "root:x:0:\nwheel:x:998:someone, other\nsudo:x:27:third\naudio:x:29:guest\n";

        assert_eq!(
            administrators(groups).collect::<Vec<_>>(),
            ["someone", "other", "third"]
        );
    }

    #[test]
    fn a_picture_is_looked_for_by_a_name_and_never_by_a_path() {
        for name in ["", "..", "../../etc/passwd", "a/b"] {
            assert_eq!(picture_of(name), None, "{name}");
        }
    }

    const KNOWN: &str = "root:x:0:0::/root:/bin/sh\n\
                         someone:x:1000:1000:Some One,,,:/home/someone:/bin/fish\n\
                         other:x:1001:1001::/home/other:\n\
                         guest:x:1002:1002::/:/usr/bin/nologin\n\
                         git:x:1003:1003::/srv/git:/usr/bin/git-shell\n\
                         broken:x\n\
                         nobody:x:65534:65534::/:/usr/bin/sh\n";

    #[test]
    fn people_of_homes_and_directories_count_as_people_and_accounts_of_the_system_do_not() {
        let may_log_in = |number: u32| {
            People::read(&format!("a:x:{number}:1::/home/a:/bin/sh"))
                .named("a")
                .unwrap()
                .may_log_in()
        };

        for number in [1000, 60_001, 60_513, 65_536, 1_234_567_890] {
            assert!(may_log_in(number), "{number}");
        }

        for number in [0, 999, 61_184, 65_519, 65_534, 65_535, u32::MAX] {
            assert!(!may_log_in(number), "{number}");
        }
    }

    #[test]
    fn a_person_is_called_by_their_name_or_else_by_that_of_their_account() {
        let people = People::read(KNOWN);
        let known: Vec<(&str, &str)> = people
            .who_may_log_in()
            .map(|person| (person.called.as_str(), person.shell.to_str().unwrap()))
            .collect();

        assert_eq!(known, [("Some One", "/bin/fish"), ("other", "/bin/sh")]);
    }

    #[test]
    fn neither_root_nor_a_service_nor_who_has_no_shell_logs_in() {
        let people = People::read(KNOWN);

        for name in ["root", "guest", "git", "nobody"] {
            assert!(!people.named(name).unwrap().may_log_in(), "{name}");
        }

        assert_eq!(people.named("broken"), None);
    }
}
