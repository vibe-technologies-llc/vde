use std::env;

use parking_lot::RwLock;

use crate::{Language, Numbers, language::code_in};

const MESSAGES: &str = "LC_MESSAGES";

#[derive(Clone, Copy, Debug)]
struct Voice {
    spoken: Language,
    chosen: Option<Language>,
    numbers: Numbers,
}

static VOICE: RwLock<Voice> = RwLock::new(Voice {
    spoken: Language::English,
    chosen: None,
    numbers: Numbers::BRITISH,
});

pub fn spoken() -> Language {
    VOICE.read().spoken
}

pub fn chosen() -> Option<Language> {
    VOICE.read().chosen
}

pub fn numbers() -> Numbers {
    VOICE.read().numbers
}

pub fn settle(chosen: Option<Language>) {
    let languages = env::var("LANGUAGE").ok();
    let spoken = chosen
        .unwrap_or_else(|| Language::wished_by(languages.as_deref(), &locale_said_for(MESSAGES)));

    let numbers = Numbers::named(&locale_of(
        apart_from_the_region(chosen),
        locale_said_for("LC_NUMERIC"),
    ));

    *VOICE.write() = Voice {
        spoken,
        chosen,
        numbers,
    };
}

pub fn locale_for(category: &str) -> String {
    let chosen = if category == MESSAGES {
        chosen()
    } else {
        apart_from_the_region(chosen())
    };

    locale_of(chosen, locale_said_for(category))
}

fn apart_from_the_region(chosen: Option<Language>) -> Option<Language> {
    chosen.filter(|language| Language::OFFERED != [*language])
}

fn locale_said_for(category: &str) -> String {
    ["LC_ALL", category, "LANG"]
        .into_iter()
        .filter_map(|name| env::var(name).ok())
        .find(|said| !said.is_empty())
        .unwrap_or_default()
}

fn locale_of(chosen: Option<Language>, said: String) -> String {
    match chosen {
        Some(language) if code_in(&said) != language.code() => language.locale().to_owned(),
        _ => said,
    }
}

#[cfg(test)]
mod tests {
    use super::{apart_from_the_region, chosen, locale_of, numbers, settle, spoken};
    use crate::{Language, common};

    #[test]
    fn a_region_of_the_chosen_language_is_kept_and_another_is_not() {
        let said = || "de_AT.UTF-8".to_owned();

        assert_eq!(locale_of(None, said()), "de_AT.UTF-8");
        assert_eq!(locale_of(Some(Language::German), said()), "de_AT.UTF-8");
        assert_eq!(locale_of(Some(Language::Polish), said()), "pl_PL");
    }

    #[test]
    fn the_only_language_that_is_offered_leaves_the_formats_to_the_region() {
        let said = || "de_DE.UTF-8".to_owned();
        let english = Some(Language::English);

        assert_eq!(
            locale_of(apart_from_the_region(english), said()),
            "de_DE.UTF-8"
        );
        assert_eq!(locale_of(english, said()), "en_GB");
    }

    #[test]
    fn what_is_chosen_is_spoken_from_then_on() {
        assert_eq!(spoken(), Language::English);
        assert_eq!(common::not_now(), "Not now");

        settle(Some(Language::German));

        assert_eq!(chosen(), Some(Language::German));
        assert_eq!(spoken(), Language::German);
        assert_eq!(common::not_now(), "Not now");
        assert_eq!(numbers().decimal(1.5, 1), "1,5");
    }

    #[test]
    fn a_count_is_told_in_the_form_of_the_language() {
        for (count, told) in [(1, "1 item"), (3, "3 items"), (12, "12 items")] {
            assert_eq!(common::items(count), told);
        }
    }
}
