use vde_core::is_found_without_signs;

pub fn words_of(sought: &str) -> Vec<String> {
    sought
        .to_lowercase()
        .split_whitespace()
        .map(str::to_owned)
        .collect()
}

pub fn away_from((name, about, id): (&str, &str, &str), words: &[String]) -> Option<u32> {
    let name = name.to_lowercase();
    let about = about.to_lowercase();
    let id = id.to_lowercase();

    words
        .iter()
        .map(|word| {
            if name.starts_with(word) {
                Some(0)
            } else if begins_a_word(&name, word) {
                Some(1)
            } else if name.contains(word) {
                Some(2)
            } else if about.contains(word) || id.contains(word) {
                Some(4)
            } else if is_found_without_signs(&name, word) {
                Some(1)
            } else if is_found_without_signs(&about, word) {
                Some(4)
            } else {
                None
            }
        })
        .sum()
}

pub fn begins_a_word(text: &str, sought: &str) -> bool {
    text.split(|letter: char| !letter.is_alphanumeric())
        .any(|part| part.starts_with(sought))
}

#[cfg(test)]
mod tests {
    use super::{away_from, words_of};

    #[test]
    fn a_name_with_a_hyphen_is_found_without_it_and_the_other_way_round() {
        let away = |name: &str, typed: &str| away_from((name, "", ""), &words_of(typed));

        assert_eq!(away("Wi-Fi", "wifi"), Some(1));
        assert_eq!(away("Turn Wi-Fi on", "wifi on"), Some(2));
        assert_eq!(away("Email", "e-mail"), Some(1));
        assert_eq!(away("Wi-Fi", "wi-fi"), Some(0));
        assert_eq!(away("Wi-Fi", "--"), None);
        assert_eq!(away("Window", "wifi"), None);
    }
}
