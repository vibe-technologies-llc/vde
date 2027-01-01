use serde::{Deserialize, Serialize};

use crate::Form;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum Language {
    #[default]
    #[serde(rename = "en")]
    English,
    #[serde(rename = "ar")]
    Arabic,
    #[serde(rename = "de")]
    German,
    #[serde(rename = "pl")]
    Polish,
}

impl Language {
    pub const ALL: [Self; 4] = [Self::English, Self::Arabic, Self::German, Self::Polish];
    pub const OFFERED: [Self; 1] = [Self::English];
    pub const CAN_BE_CHOSEN: bool = Self::OFFERED.len() > 1;

    pub const fn code(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::Arabic => "ar",
            Self::German => "de",
            Self::Polish => "pl",
        }
    }

    pub const fn own_name(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::Arabic => "العربية",
            Self::German => "Deutsch",
            Self::Polish => "Polski",
        }
    }

    pub const fn locale(self) -> &'static str {
        match self {
            Self::English => "en_GB",
            Self::Arabic => "ar_EG",
            Self::German => "de_DE",
            Self::Polish => "pl_PL",
        }
    }

    pub const fn is_leftward(self) -> bool {
        matches!(self, Self::Arabic)
    }

    pub fn is_offered(self) -> bool {
        Self::OFFERED.contains(&self)
    }

    pub fn or_english(self) -> Self {
        if self.is_offered() {
            self
        } else {
            Self::English
        }
    }

    pub fn coded(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|known| known.code() == code)
    }

    pub fn of_a_locale(locale: &str) -> Option<Self> {
        Self::coded(code_in(locale))
    }

    pub(crate) fn wished_by(languages: Option<&str>, locale: &str) -> Self {
        Self::wished_among(&Self::OFFERED, languages, locale)
    }

    fn wished_among(offered: &[Self], languages: Option<&str>, locale: &str) -> Self {
        if matches!(code_in(locale), "" | "C" | "POSIX") {
            return Self::English;
        }

        languages
            .into_iter()
            .flat_map(|listed| listed.split(':'))
            .chain([locale])
            .filter_map(Self::of_a_locale)
            .find(|wished| offered.contains(wished))
            .unwrap_or_default()
    }

    pub const fn form(self, count: u64) -> Form {
        match self {
            Self::English | Self::German => match count {
                1 => Form::One,
                _ => Form::Other,
            },

            Self::Polish => match (count, count % 10, count % 100) {
                (1, ..) => Form::One,
                (_, 2..=4, tens) if tens < 12 || tens > 14 => Form::Few,
                _ => Form::Many,
            },

            Self::Arabic => match (count, count % 100) {
                (0, _) => Form::Zero,
                (1, _) => Form::One,
                (2, _) => Form::Two,
                (_, 3..=10) => Form::Few,
                (_, 11..=99) => Form::Many,
                _ => Form::Other,
            },
        }
    }
}

pub(crate) fn code_in(locale: &str) -> &str {
    locale.split(['_', '.', '@']).next().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::Language;
    use crate::Form;

    #[test]
    fn every_language_is_found_by_its_code_and_its_locale() {
        for language in Language::ALL {
            assert_eq!(Language::coded(language.code()), Some(language));
            assert_eq!(Language::of_a_locale(language.locale()), Some(language));
        }
    }

    #[test]
    fn the_first_language_that_is_known_is_spoken() {
        for (languages, locale, spoken) in [
            (None, "de_AT.UTF-8", Language::German),
            (None, "pl", Language::Polish),
            (None, "fr_FR.UTF-8", Language::English),
            (None, "", Language::English),
            (Some("fr:pl:de"), "de_DE.UTF-8", Language::Polish),
            (Some(""), "de_DE@euro", Language::German),
            (Some("de"), "C.UTF-8", Language::English),
        ] {
            assert_eq!(
                Language::wished_among(&Language::ALL, languages, locale),
                spoken,
                "{locale}"
            );
        }
    }

    #[test]
    fn a_language_that_is_not_offered_gives_way_to_english() {
        for language in Language::ALL {
            let spoken = Language::wished_by(None, language.locale());

            assert!(spoken.is_offered());
            assert_eq!(spoken, language.or_english());
        }

        assert_eq!(Language::German.or_english(), Language::English);
        assert_eq!(
            Language::wished_by(Some("de:pl"), "ar_EG.UTF-8"),
            Language::English
        );
    }

    #[test]
    fn a_count_takes_the_form_of_its_language() {
        for (language, count, form) in [
            (Language::English, 0, Form::Other),
            (Language::English, 1, Form::One),
            (Language::German, 21, Form::Other),
            (Language::Polish, 1, Form::One),
            (Language::Polish, 3, Form::Few),
            (Language::Polish, 13, Form::Many),
            (Language::Polish, 21, Form::Many),
            (Language::Polish, 24, Form::Few),
            (Language::Polish, 112, Form::Many),
            (Language::Polish, 0, Form::Many),
            (Language::Arabic, 0, Form::Zero),
            (Language::Arabic, 2, Form::Two),
            (Language::Arabic, 105, Form::Few),
            (Language::Arabic, 11, Form::Many),
            (Language::Arabic, 101, Form::Other),
        ] {
            assert_eq!(language.form(count), form, "{language:?} {count}");
        }
    }
}
