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
const OF_ADMINISTRATORS: [&str; 2] = ["wheel", "sudo"];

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

pub(crate) fn is_unsafe_letter(letter: char) -> bool {
    letter.is_control()
        || matches!(
            letter,
            '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
        )
}

pub fn clean_called(text: &str) -> String {
    const LONGEST: usize = 128;

    let cleaned: String = text
        .chars()
        .filter(|letter| !is_unsafe_letter(*letter))
        .skip_while(|letter| letter.is_whitespace())
        .take(LONGEST)
        .collect();

    cleaned.trim_end().to_owned()
}

impl Person {
    pub(crate) fn read(line: &str) -> Option<Self> {
        const LONGEST_NAME: usize = 256;

        let mut parts = line.split(':');

        let name = parts.next().filter(|name| {
            !name.is_empty()
                && name.len() <= LONGEST_NAME
                && name.trim() == *name
                && !name.chars().any(is_unsafe_letter)
        })?;
        let kept = parts.next()?;
        let number = parts.next()?.parse().ok()?;
        let called = clean_called(parts.nth(1)?.split(',').next()?);
        let shell = parts.nth(1)?.trim();

        if shell.chars().any(is_unsafe_letter) {
            return None;
        }

        Some(Self {
            name: name.to_owned(),
            called: if called.is_empty() {
                name.to_owned()
            } else {
                called
            },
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
    groups.lines().flat_map(|line| {
        let mut parts = line.split(':');

        let is_of_them = parts
            .next()
            .is_some_and(|group| OF_ADMINISTRATORS.contains(&group));
        let members = parts.nth(2).filter(|_| is_of_them).unwrap_or_default();

        members
            .split(',')
            .map(str::trim)
            .filter(|name| !name.is_empty() && !name.chars().any(is_unsafe_letter))
    })
}

pub fn administrator_groups(groups: &str) -> impl Iterator<Item = u32> + '_ {
    groups.lines().filter_map(|line| {
        let mut parts = line.split(':');

        let is_of_them = parts
            .next()
            .is_some_and(|group| OF_ADMINISTRATORS.contains(&group));

        is_of_them
            .then(|| parts.nth(1)?.trim().parse().ok())
            .flatten()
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

    pub fn own_number() -> u32 {
        rustix::process::getuid().as_raw()
    }

    pub fn who_runs_this() -> Result<Person> {
        let person = Self::own_number();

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

    pub fn all(&self) -> &[Person] {
        &self.0
    }

    pub fn numbered(&self, number: u32) -> Option<&Person> {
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
    use super::{People, administrator_groups, administrators, clean_called, picture_of};

    #[test]
    fn administrators_are_those_of_the_groups_that_may_do_anything() {
        let groups = "root:x:0:\nwheel:x:998:someone, other\nsudo:x:27:third\naudio:x:29:guest\n";

        assert_eq!(
            administrators(groups).collect::<Vec<_>>(),
            ["someone", "other", "third"]
        );
        assert_eq!(administrator_groups(groups).collect::<Vec<_>>(), [998, 27]);
    }

    #[test]
    fn names_and_descriptions_with_control_characters_or_too_long_are_cleaned_or_refused() {
        let long_name = "a".repeat(257);
        let long_called = "N".repeat(200);
        let lines = format!(
            "bad\x1bname:x:60123:60123:Bad:/home/bad:/bin/sh\n\
             {long_name}:x:60124:60124:Too Long:/home/long:/bin/sh\n\
             nora:x:60125:60125:Nora\x07\x1b\u{202e} Lind:/home/nora:/bin/bash\n\
             carl:x:60126:60126:{long_called}:/home/carl:/bin/sh\n\
             only_controls:x:60127:60127:\x07\x1b\u{202e}:/home/only:/bin/sh\n"
        );
        let people = People::read(&lines);

        assert_eq!(people.numbered(60123), None);
        assert_eq!(people.numbered(60124), None);
        assert_eq!(people.numbered(60125).unwrap().called, "Nora Lind");
        assert_eq!(people.numbered(60126).unwrap().called.chars().count(), 128);
        assert_eq!(people.numbered(60127).unwrap().called, "only_controls");
        assert_eq!(clean_called("  \x1b\u{202e}Ada\x07  "), "Ada");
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
