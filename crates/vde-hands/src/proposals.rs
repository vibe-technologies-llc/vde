use std::{env, fs, path::Path};

const MOST: usize = 3;

#[derive(Debug, Default)]
pub struct Proposals {
    dictionary: Vec<String>,
    learned: Vec<(String, u32)>,
    begun: String,
}

impl Proposals {
    pub fn of_the_language() -> Self {
        const DICTIONARIES: &str = "/usr/share/hunspell";

        let language = ["LC_ALL", "LC_MESSAGES", "LANG"]
            .iter()
            .find_map(|name| env::var(name).ok().filter(|said| !said.is_empty()))
            .unwrap_or_default();
        let name = language
            .split(['.', '@'])
            .next()
            .filter(|name| name.chars().all(|at| at.is_ascii_alphabetic() || at == '_'))
            .unwrap_or_default();

        Self {
            dictionary: read(&Path::new(DICTIONARIES).join(format!("{name}.dic"))),
            ..Self::default()
        }
    }

    pub fn begins_anew(&mut self) {
        self.begun.clear();
    }

    pub fn is_typed(&mut self, letter: char, is_learned: bool) {
        if letter.is_alphabetic() || letter == '\'' && !self.begun.is_empty() {
            self.begun.push(letter);
        } else if is_learned {
            self.ends_a_word();
        } else {
            self.begins_anew();
        }
    }

    pub fn is_taken_back(&mut self) {
        self.begun.pop();
    }

    fn ends_a_word(&mut self) {
        const SHORTEST: usize = 4;
        const MOST_LEARNED: usize = 2000;

        let word = std::mem::take(&mut self.begun);

        if word.chars().count() < SHORTEST {
            return;
        }

        if let Some((_, times)) = self.learned.iter_mut().find(|(known, _)| *known == word) {
            *times += 1;
        } else if self.learned.len() < MOST_LEARNED {
            self.learned.push((word, 1));
        }

        self.learned
            .sort_by_key(|(_, times)| std::cmp::Reverse(*times));
    }

    pub fn all(&self) -> Vec<String> {
        let mut found: Vec<String> = Vec::new();

        if self.begun.is_empty() {
            return found;
        }

        let whole =
            |word: &str| after(&self.begun, word).map(|left| format!("{}{left}", self.begun));

        let learned = self.learned.iter().filter_map(|(word, _)| whole(word));
        let common = common().filter_map(whole);
        let dictionary = self.dictionary.iter().filter_map(|word| whole(word));

        for word in learned.chain(common).chain(dictionary) {
            if !found
                .iter()
                .any(|known| known.to_lowercase() == word.to_lowercase())
            {
                found.push(word);
            }

            if found.len() == MOST {
                break;
            }
        }

        found
    }

    pub fn takes(&mut self, word: &str) -> Option<String> {
        let left = word.strip_prefix(self.begun.as_str())?;
        let left = format!("{left} ");

        word.clone_into(&mut self.begun);
        self.ends_a_word();
        Some(left)
    }
}

fn common() -> impl Iterator<Item = &'static str> {
    include_str!("common.txt").split_whitespace()
}

fn after<'a>(begun: &str, word: &'a str) -> Option<&'a str> {
    let mut letters = word.chars();

    for wanted in begun.chars() {
        let letter = letters.next()?;

        if !letter.to_lowercase().eq(wanted.to_lowercase()) {
            return None;
        }
    }

    Some(letters.as_str()).filter(|left| !left.is_empty())
}

fn read(dictionary: &Path) -> Vec<String> {
    const LARGEST: u64 = 16 << 20;

    let is_small = fs::metadata(dictionary).is_ok_and(|told| told.len() <= LARGEST);

    if !is_small {
        return Vec::new();
    }

    fs::read_to_string(dictionary).map_or_else(|_| Vec::new(), |text| words_in(&text))
}

fn words_in(text: &str) -> Vec<String> {
    const LENGTHS: std::ops::RangeInclusive<usize> = 3..=20;

    let mut words: Vec<String> = text
        .lines()
        .skip(1)
        .filter_map(|line| line.split(['/', '\t', ' ']).next())
        .filter(|word| word.chars().all(char::is_alphabetic))
        .filter(|word| LENGTHS.contains(&word.chars().count()))
        .map(str::to_owned)
        .collect();

    words.sort_by_cached_key(|word| (word.chars().count(), word.clone()));
    words
}

#[cfg(test)]
mod tests {
    use super::{Proposals, words_in};

    fn typed(proposals: &mut Proposals, text: &str) {
        for letter in text.chars() {
            proposals.is_typed(letter, true);
        }
    }

    #[test]
    fn words_that_begin_as_what_is_typed_are_proposed_as_it_is_written() {
        let mut proposals = Proposals::default();

        typed(&mut proposals, "Tomo");

        assert_eq!(proposals.all(), ["Tomorrow"]);
        assert_eq!(proposals.takes("Tomorrow"), Some("rrow ".to_owned()));
        assert!(proposals.all().is_empty());
    }

    #[test]
    fn what_was_typed_before_comes_first_and_then_what_is_said_most() {
        let mut proposals = Proposals::default();

        typed(&mut proposals, "thermostat ");
        typed(&mut proposals, "the");

        let all = proposals.all();

        assert_eq!(all[0], "thermostat");
        assert_eq!(all.len(), 3);
    }

    #[test]
    fn nothing_is_proposed_after_a_space_or_for_a_word_begun_elsewhere() {
        let mut proposals = Proposals::default();

        typed(&mut proposals, "hel");
        proposals.is_taken_back();

        assert!(!proposals.all().is_empty());

        proposals.begins_anew();

        assert!(proposals.all().is_empty());
        assert!(!proposals.learned.iter().any(|(word, _)| word == "he"));
    }

    #[test]
    fn what_is_typed_where_nothing_says_that_it_is_text_is_not_learned() {
        let mut proposals = Proposals::default();

        for letter in "swordfish ".chars() {
            proposals.is_typed(letter, false);
        }

        assert!(proposals.learned.is_empty());
    }

    #[test]
    fn a_dictionary_is_read_without_its_rules_and_shorter_words_come_first() {
        assert_eq!(
            words_in("4\nwindowsill/SM\nwindow/SM\nA4\nan\n"),
            ["window", "windowsill"]
        );
    }
}
