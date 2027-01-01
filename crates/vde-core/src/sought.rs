pub fn is_found_in(text: &str, word: &str) -> bool {
    text.contains(word) || is_found_without_signs(text, word)
}

pub fn is_found_without_signs(text: &str, word: &str) -> bool {
    let joined = |text: &str| -> String {
        text.chars()
            .filter(|letter| letter.is_alphanumeric())
            .collect()
    };
    let sought = joined(word);

    !sought.is_empty()
        && text
            .split_whitespace()
            .any(|word| joined(word).starts_with(&sought))
}

#[cfg(test)]
mod tests {
    use super::is_found_in;

    #[test]
    fn a_hyphen_makes_no_difference_to_what_is_found() {
        assert!(is_found_in("turn wi-fi on", "wifi"));
        assert!(is_found_in("email", "e-mail"));
        assert!(is_found_in("wi-fi", "-fi"));
        assert!(!is_found_in("window", "wifi"));
        assert!(!is_found_in("window", "--"));
    }
}
