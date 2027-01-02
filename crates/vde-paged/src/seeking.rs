use serde::{Deserialize, Serialize};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

pub type Hit = (u32, u32);

const MOST_HITS_OF_A_PAGE: usize = 10_000;

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Needle {
    pub text: String,
    pub minds_case: bool,
    pub is_a_whole_word: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Folded {
    letter: char,
    at: u32,
}

impl Needle {
    pub(crate) fn hits_in(&self, text: impl Iterator<Item = char>) -> Vec<Hit> {
        let needle: Vec<char> = self
            .folded(self.text.trim().chars(), true)
            .into_iter()
            .map(|folded| folded.letter)
            .collect();
        let text = self.folded(text, needle.contains(&'-'));

        let mut hits = Vec::new();
        let mut at = 0;

        if needle.is_empty() {
            return hits;
        }

        while let Some(window) = text.get(at..at + needle.len()) {
            let is_found = window
                .iter()
                .zip(&needle)
                .all(|(folded, letter)| folded.letter == *letter)
                && (!self.is_a_whole_word || stands_alone(&text, at, needle.len()));

            if !is_found {
                at += 1;
                continue;
            }

            hits.push((window[0].at, window[window.len() - 1].at + 1));
            at += needle.len();

            if hits.len() == MOST_HITS_OF_A_PAGE {
                break;
            }
        }

        hits
    }

    fn folded(&self, text: impl Iterator<Item = char>, keeps_hyphens: bool) -> Vec<Folded> {
        const SOFT_HYPHEN: char = '\u{ad}';

        let mut folded: Vec<Folded> = Vec::new();

        for (at, letter) in (0_u32..).zip(text) {
            if letter == SOFT_HYPHEN {
                continue;
            }

            if letter.is_whitespace() {
                let ends_a_split_word = letter == '\n'
                    && !keeps_hyphens
                    && folded.last().is_some_and(|last| last.letter == '-')
                    && folded
                        .iter()
                        .nth_back(1)
                        .is_some_and(|before| before.letter.is_alphabetic());

                if ends_a_split_word {
                    folded.pop();
                } else if folded.last().is_some_and(|last| last.letter != ' ') {
                    folded.push(Folded { letter: ' ', at });
                }

                continue;
            }

            for letter in std::iter::once(letter).nfkd().map(plain) {
                if self.minds_case {
                    folded.push(Folded { letter, at });
                } else if !is_combining_mark(letter) {
                    folded.extend(letter.to_lowercase().map(|letter| Folded { letter, at }));
                }
            }
        }

        folded
    }
}

fn plain(letter: char) -> char {
    match letter {
        '\u{2018}' | '\u{2019}' | '\u{201a}' | '\u{201b}' => '\'',
        '\u{201c}' | '\u{201d}' | '\u{201e}' | '\u{201f}' => '"',
        '\u{2010}'..='\u{2015}' | '\u{2212}' => '-',
        letter => letter,
    }
}

fn stands_alone(text: &[Folded], at: usize, length: usize) -> bool {
    let is_of_a_word = |folded: Option<&Folded>| {
        folded.is_some_and(|folded| folded.letter.is_alphanumeric() || folded.letter == '_')
    };

    !is_of_a_word(at.checked_sub(1).and_then(|before| text.get(before)))
        && !is_of_a_word(text.get(at + length))
}

#[cfg(test)]
mod tests {
    use super::{Hit, Needle};

    fn hits(needle: &str, text: &str) -> Vec<Hit> {
        Needle {
            text: needle.to_owned(),
            ..Needle::default()
        }
        .hits_in(text.chars())
    }

    #[test]
    fn words_are_found_whatever_their_case_their_accents_and_the_signs_they_were_set_in() {
        assert_eq!(hits("harbour", "The Harbour, HARBOUR"), [(4, 11), (13, 20)]);
        assert_eq!(hits("cafe", "a Café"), [(2, 6)]);
        assert_eq!(hits("office", "an o\u{fb03}ce"), [(3, 7)]);
        assert_eq!(hits("it's", "it\u{2019}s"), [(0, 4)]);
        assert_eq!(hits("", "text"), []);
        assert_eq!(hits("longer than the text", "text"), []);
    }

    #[test]
    fn words_go_on_over_the_end_of_a_line_and_over_a_word_that_was_split_there() {
        assert_eq!(hits("north shore", "the north\nshore"), [(4, 15)]);
        assert_eq!(hits("international", "inter-\nnational"), [(0, 15)]);
        assert_eq!(hits("well-known", "well-known"), [(0, 10)]);
    }

    #[test]
    fn the_case_and_whole_words_are_minded_where_that_is_asked_for() {
        let needle = Needle {
            text: "Port".to_owned(),
            minds_case: true,
            is_a_whole_word: true,
        };

        assert_eq!(
            needle.hits_in("port Port Portal (Port)".chars()),
            [(5, 9), (18, 22)]
        );
    }
}
