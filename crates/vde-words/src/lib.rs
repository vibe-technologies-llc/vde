mod count;
mod language;
mod numbers;
mod reason;
mod spoken;

extern crate self as vde_words;

pub use crate::{
    count::{Count, Form},
    language::Language,
    numbers::{Money, Numbers, own_names},
    reason::reason,
    spoken::{chosen, locale_for, numbers, settle, spoken},
};

pub mod common {
    include!(concat!(env!("OUT_DIR"), "/words.rs"));
}

pub fn sized(bytes: u64) -> String {
    const STEP: f64 = 1000.0;
    const UNITS: [fn() -> &'static str; 6] = [
        common::bytes,
        common::kilobytes,
        common::megabytes,
        common::gigabytes,
        common::terabytes,
        common::petabytes,
    ];

    let mut left = bytes as f64;
    let mut unit = 0;

    while left >= 999.5 && unit + 1 < UNITS.len() {
        left /= STEP;
        unit += 1;
    }

    let places = usize::from(unit > 0 && left < 9.95);

    format!("{} {}", numbers().decimal(left, places), UNITS[unit]())
}

pub fn mid_sentence(name: &str) -> String {
    if spoken() == Language::German {
        name.to_owned()
    } else {
        name.to_lowercase()
    }
}

pub fn as_a_sentence(text: String) -> String {
    let first = text.split_whitespace().next().unwrap_or_default();
    let is_a_word = first
        .trim_end_matches([',', ':', ';', '.'])
        .chars()
        .all(char::is_alphabetic);
    let mut letters = text.chars();

    match letters.next() {
        Some(letter) if is_a_word && letter.is_lowercase() => {
            letter.to_uppercase().chain(letters).collect()
        }

        _ => text,
    }
}

#[macro_export]
macro_rules! catalogue {
    () => {
        include!(concat!(env!("OUT_DIR"), "/words.rs"));
    };
}

#[cfg(test)]
mod tests {
    use crate::{Language, as_a_sentence, mid_sentence, settle, sized};

    #[test]
    fn a_size_is_told_with_two_or_three_digits() {
        for (bytes, told) in [
            (0, "0 B"),
            (999, "999 B"),
            (1000, "1.0 kB"),
            (9_960, "10 kB"),
            (999_600, "1.0 MB"),
            (123_456_789, "123 MB"),
            (4_000_000_000_000, "4.0 TB"),
        ] {
            assert_eq!(sized(bytes), told);
        }
    }

    #[test]
    fn a_size_has_the_decimal_mark_of_the_language() {
        settle(Some(Language::German));

        assert_eq!(sized(1500), "1,5 kB");
    }

    #[test]
    fn a_name_within_a_sentence_keeps_the_large_letters_of_german() {
        assert_eq!(mid_sentence("Night light"), "night light");

        settle(Some(Language::German));

        assert_eq!(mid_sentence("Nachtlicht"), "Nachtlicht");
    }

    #[test]
    fn a_message_begins_as_a_sentence_and_leaves_the_name_of_a_file_as_it_is() {
        let said = |text: &str| as_a_sentence(text.to_owned());

        assert_eq!(said("could not read /tmp/a"), "Could not read /tmp/a");
        assert_eq!(said("öffnen, bitte"), "Öffnen, bitte");
        assert_eq!(said("notes.txt is no file"), "notes.txt is no file");
        assert_eq!(said("/tmp/a is gone"), "/tmp/a is gone");
        assert_eq!(said("لم يعد موجودًا"), "لم يعد موجودًا");
        assert_eq!(said(""), "");
    }
}
