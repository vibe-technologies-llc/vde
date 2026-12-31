use std::{fs, io, path::PathBuf};

const MOST: usize = 200;

#[derive(Debug)]
pub struct Memory {
    path: PathBuf,
    last: Vec<(String, String)>,
}

impl Memory {
    pub fn kept_at(path: PathBuf) -> Self {
        let text = fs::read_to_string(&path).unwrap_or_default();
        let last = text
            .lines()
            .filter_map(|line| line.rsplit_once(' '))
            .map(|(person, desktop)| (person.to_owned(), desktop.to_owned()))
            .collect();

        Self { path, last }
    }

    pub fn desktop_of(&self, person: &str) -> Option<&str> {
        self.last
            .iter()
            .find(|(known, _)| known == person)
            .map(|(_, desktop)| desktop.as_str())
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.last.iter().map(|(person, _)| person.as_str())
    }

    pub fn place_of(&self, person: &str) -> usize {
        self.last
            .iter()
            .position(|(known, _)| known == person)
            .unwrap_or(self.last.len())
    }

    pub fn keep(&mut self, person: &str, desktop: &str) -> io::Result<()> {
        self.last.retain(|(known, _)| known != person);
        self.last.insert(0, (person.to_owned(), desktop.to_owned()));
        self.last.truncate(MOST);

        let text: String = self
            .last
            .iter()
            .map(|(person, desktop)| format!("{person} {desktop}\n"))
            .collect();
        let beside = self.path.with_added_extension("new");

        fs::write(&beside, text)?;
        fs::rename(&beside, &self.path)
    }
}

#[cfg(test)]
mod tests {
    use std::{env, fs, process};

    use super::Memory;

    #[test]
    fn each_person_finds_the_desktop_they_had_and_who_was_last_comes_first() {
        let path = env::temp_dir().join(format!("vde-dm-last-{}", process::id()));
        let mut memory = Memory::kept_at(path.clone());

        memory.keep("ada", "vde").unwrap();
        memory.keep("ben", "x11/plasma").unwrap();
        memory.keep("ada", "plasma").unwrap();

        let memory = Memory::kept_at(path.clone());

        assert_eq!(memory.desktop_of("ada"), Some("plasma"));
        assert_eq!(memory.desktop_of("ben"), Some("x11/plasma"));
        assert_eq!(memory.desktop_of("eve"), None);
        assert_eq!(
            ["eve", "ben", "ada"].map(|person| memory.place_of(person)),
            [2, 1, 0]
        );

        fs::remove_file(path).unwrap();
    }

    #[test]
    fn a_name_of_several_words_is_kept_whole() {
        let path = env::temp_dir().join(format!("vde-dm-words-{}", process::id()));

        Memory::kept_at(path.clone())
            .keep("nora lee", "vde")
            .unwrap();

        let memory = Memory::kept_at(path.clone());

        assert_eq!(memory.names().collect::<Vec<_>>(), ["nora lee"]);
        assert_eq!(memory.desktop_of("nora lee"), Some("vde"));

        fs::remove_file(path).unwrap();
    }
}
