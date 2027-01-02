use vde_words::common;

use crate::{Menu, Palette, Question, Rect, Search, words};

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Kind {
    Button,
    Switch { is_on: bool },
    Item,
    Entry,
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct Aloud {
    pub kind: Kind,
    pub within: String,
    pub name: String,
    pub text: String,
    pub about: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub place: usize,
    pub of: usize,
    pub rect: Rect,
    pub name: String,
    pub about: String,
    pub keys: String,
    pub is_chosen: bool,
    pub is_ticked: Option<bool>,
}

impl Aloud {
    pub fn of(kind: Kind, within: &str, name: impl Into<String>) -> Self {
        Self {
            kind,
            within: within.to_owned(),
            name: name.into(),
            text: String::new(),
            about: String::new(),
        }
    }

    pub fn holding(self, text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            ..self
        }
    }

    pub fn about(self, about: impl Into<String>) -> Self {
        Self {
            about: about.into(),
            ..self
        }
    }
}

impl<T: Clone> Palette<T> {
    pub fn aloud(&self) -> Aloud {
        let what = words::commands();

        self.picked().map_or_else(
            || Aloud::of(Kind::Item, what, words::nothing_found()),
            |entry| {
                let chords = either_of(&entry.chords);
                let about = [entry.about.as_str(), chords.as_str()];
                let about = listed(about.into_iter().filter(|part| !part.is_empty()));

                Aloud::of(Kind::Item, what, entry.text.as_str()).about(about)
            },
        )
    }
}

impl<T: Clone> Menu<T> {
    pub fn aloud(&self) -> Aloud {
        let what = words::menu();

        self.picked().map_or_else(
            || Aloud::of(Kind::Item, what, words::nothing_chosen()),
            |item| Aloud::of(Kind::Item, what, item.text.as_str()).about(either_of(&item.chords)),
        )
    }
}

impl<T> Question<T> {
    pub fn aloud(&self) -> Aloud {
        let about: Vec<&str> = std::iter::once(self.about.as_str())
            .chain(self.lines.iter().map(String::as_str))
            .filter(|part| !part.is_empty())
            .collect();

        Aloud::of(Kind::Button, &self.asked, self.answer_to_be_given()).about(about.join(" "))
    }
}

impl Search {
    pub fn aloud(&self) -> Aloud {
        let status = if self.field.text.is_empty() {
            String::new()
        } else if self.is_invalid {
            words::not_a_pattern().to_owned()
        } else if self.found == 0 {
            words::nothing_found_in_search().to_owned()
        } else {
            words::found_at(self.found as u64, self.shown as u64 + 1)
        };
        let mut parts = Vec::new();

        if !status.is_empty() {
            parts.push(status);
        }

        for (is_on, told) in [
            (self.minds_case, words::match_case_on()),
            (self.whole_words, words::whole_words_on()),
            (self.is_regex, words::regular_expression_on()),
        ] {
            if is_on {
                parts.push(told.to_owned());
            }
        }

        Aloud::of(Kind::Entry, common::search(), self.unless_typed())
            .holding(self.field.text.as_str())
            .about(listed(parts.iter().map(String::as_str)))
    }
}

fn either_of(chords: &[String]) -> String {
    chords
        .iter()
        .cloned()
        .reduce(words::either)
        .unwrap_or_default()
}

fn listed<'a>(parts: impl Iterator<Item = &'a str>) -> String {
    parts
        .map(str::to_owned)
        .reduce(words::listed)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use vde_core::{Key, KeyEvent, Modifiers};

    use super::Kind;
    use crate::{Entry, Icon, Palette, Question};

    #[test]
    fn a_question_tells_what_it_shows_and_its_own_word_for_no() {
        let question = Question::new("Connect?".to_owned(), "To:".to_owned(), "Connect", ())
            .or("Cancel")
            .showing(std::iter::once("evil.org".to_owned()))
            .unless_sure();

        assert_eq!(question.aloud().name, "Cancel");
        assert_eq!(question.aloud().about, "To: evil.org");
    }

    #[test]
    fn a_question_says_which_answer_enter_gives() {
        let mut question = Question::new("Close?".to_owned(), "vim runs".to_owned(), "Close", ());

        assert_eq!(question.aloud().name, "Close");

        question.typed(&KeyEvent::pressed(Key::Tab, Modifiers::NONE));

        let aloud = question.aloud();

        assert_eq!((aloud.kind, aloud.name.as_str()), (Kind::Button, "Cancel"));
        assert_eq!(
            (aloud.within.as_str(), aloud.about.as_str()),
            ("Close?", "vim runs")
        );
    }

    #[test]
    fn the_palette_says_what_is_picked_and_its_keys() {
        let entry = |text: &str| Entry {
            means: (),
            icon: Icon::Look,
            text: text.to_owned(),
            about: "a tab".to_owned(),
            chords: vec!["ctrl+t".to_owned()],
            marked: None,
        };
        let mut palette = Palette::of(vec![entry("one"), entry("two")]);

        palette.typed(&KeyEvent::pressed(Key::Down, Modifiers::NONE));

        let aloud = palette.aloud();

        assert_eq!(
            (aloud.name.as_str(), aloud.about.as_str()),
            ("two", "a tab, ctrl+t")
        );

        palette.insert("nothing of the kind");

        assert_eq!(palette.aloud().name, "No results");
    }

    #[test]
    fn search_aloud_tells_of_switches_and_an_invalid_pattern() {
        let mut search = crate::Search {
            minds_case: true,
            whole_words: true,
            is_regex: true,
            is_invalid: true,
            ..crate::Search::default()
        };

        search.field.insert("[");

        let about = search.aloud().about;

        assert!(about.contains("invalid pattern"), "{about:?}");
        assert!(about.contains("match case"), "{about:?}");
        assert!(about.contains("whole words"), "{about:?}");
        assert!(about.contains("regular expression"), "{about:?}");
    }
}
