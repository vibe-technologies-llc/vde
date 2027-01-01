use std::{
    fs, io,
    path::{Path, PathBuf},
};

use crate::written::{replaced, state_file};

const FILE: &str = "vde/notifiers";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Notifiers {
    programs: Vec<String>,
}

impl Notifiers {
    pub fn place() -> Option<PathBuf> {
        state_file(FILE)
    }

    pub fn load() -> Self {
        Self::place()
            .map(|path| Self::load_from(&path))
            .unwrap_or_default()
    }

    pub fn load_from(path: &Path) -> Self {
        fs::read_to_string(path)
            .map(|text| Self::read(&text))
            .unwrap_or_default()
    }

    pub fn all(&self) -> Vec<String> {
        let mut programs = self.programs.clone();

        programs.sort_by_cached_key(|known| known.to_lowercase());
        programs
    }

    pub fn contains(&self, program: &str) -> bool {
        self.place_of(program).is_some()
    }

    fn place_of(&self, program: &str) -> Option<usize> {
        let program = program.trim();

        self.programs
            .iter()
            .position(|known| known.eq_ignore_ascii_case(program))
    }

    pub fn add(&mut self, program: &str) -> bool {
        const MOST: usize = 200;
        const LONGEST: usize = 200;

        let program = program.trim();
        let is_a_name = !program.is_empty()
            && program.len() <= LONGEST
            && !program.chars().any(char::is_control);

        if !is_a_name {
            return false;
        }

        if let Some(place) = self.place_of(program) {
            self.programs[place..].rotate_left(1);
            return false;
        }

        let too_many = (self.programs.len() + 1).saturating_sub(MOST);

        self.programs.drain(..too_many);
        self.programs.push(program.to_owned());
        true
    }

    pub fn remember_in(&mut self, path: &Path, program: &str) -> io::Result<bool> {
        let mut more = self.clone();

        let is_new = more.add(program);

        if is_new {
            replaced(path, &more.written())?;
        }

        *self = more;
        Ok(is_new)
    }

    fn read(text: &str) -> Self {
        let mut notifiers = Self::default();

        for line in text.lines() {
            notifiers.add(line);
        }

        notifiers
    }

    fn written(&self) -> String {
        if self.programs.is_empty() {
            String::new()
        } else {
            self.programs.join("\n") + "\n"
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{env, fs, process, thread};

    use super::Notifiers;

    #[test]
    fn programs_that_sent_notifications_are_remembered_once_and_kept_in_order() {
        let folder = env::temp_dir().join(format!(
            "vde-notifiers-{}-{:?}",
            process::id(),
            thread::current().id()
        ));
        let path = folder.join("vde/notifiers");

        let mut known = Notifiers::default();

        assert!(known.remember_in(&path, "Mail").unwrap());
        assert!(known.remember_in(&path, "Chat").unwrap());
        assert!(!known.remember_in(&path, "mail").unwrap());
        assert!(!known.remember_in(&path, "bad\tname").unwrap());
        assert!(!known.remember_in(&path, "   ").unwrap());
        assert!(!known.remember_in(&path, &"long".repeat(100)).unwrap());

        let loaded = Notifiers::load_from(&path);

        assert_eq!(loaded.all(), ["Chat", "Mail"]);
        assert!(loaded.contains("CHAT"));
        assert!(!loaded.contains("Notes"));

        fs::remove_dir_all(&folder).unwrap();

        let mut many = Notifiers::default();

        for number in 0..1000 {
            many.add(&number.to_string());
        }

        assert_eq!(many.all().len(), 200);
        assert!(many.contains("999"));
    }

    #[test]
    fn made_up_names_make_way_for_a_later_one_and_who_comes_again_stays() {
        let mut known = Notifiers::default();

        known.add("Mail");
        known.add("Chat");

        for number in 0..150 {
            known.add(&format!("First {number}"));
        }

        known.add("mail");

        for number in 0..150 {
            known.add(&format!("Second {number}"));
        }

        assert!(known.contains("Mail"));
        assert!(!known.contains("Chat"));
        assert!(known.add("Chat"));
        assert_eq!(Notifiers::read(&known.written()), known);
    }
}
