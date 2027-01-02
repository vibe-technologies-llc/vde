const LONGEST_ADDRESS: usize = 8192;

pub fn clean_text(raw: &str, most_chars: usize) -> String {
    let mut cleaned = String::new();
    let mut was_space = true;

    for letter in raw.chars() {
        if is_direction_mark(letter) {
            continue;
        }

        if letter.is_whitespace() {
            if !was_space {
                cleaned.push(' ');
                was_space = true;
            }

            continue;
        }

        if letter.is_control() {
            continue;
        }

        cleaned.push(letter);
        was_space = false;
    }

    let trimmed = cleaned.trim();

    cut_chars(trimmed, most_chars)
}

pub fn cut_chars(text: &str, most_chars: usize) -> String {
    match text.char_indices().nth(most_chars) {
        Some((end, _)) => format!("{}…", text[..end].trim_end()),
        None => text.to_owned(),
    }
}

pub fn clean_http_address(raw: &str) -> Option<String> {
    let trimmed = raw.trim();

    if trimmed.is_empty() || trimmed.len() > LONGEST_ADDRESS {
        return None;
    }

    if trimmed
        .chars()
        .any(|letter| is_direction_mark(letter) || letter.is_control() || letter.is_whitespace())
    {
        return None;
    }

    let rest = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .or_else(|| {
            let (scheme, after) = trimmed.split_once("://")?;

            (scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
                .then_some(after)
        })?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);

    if host.is_empty() || host.starts_with(':') {
        return None;
    }

    Some(trimmed.to_owned())
}

const fn is_direction_mark(letter: char) -> bool {
    matches!(
        letter,
        '\u{061c}'
            | '\u{200b}'
            | '\u{200e}'
            | '\u{200f}'
            | '\u{2028}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}'
            | '\u{feff}'
            | '\u{fff9}'..='\u{fffb}'
    )
}

#[cfg(test)]
mod tests {
    use super::{clean_http_address, clean_text};

    #[test]
    fn foreign_text_loses_controls_and_direction_marks_and_is_cut() {
        let dirty = "  Phone\u{202e}\x07\n\t\u{200f}One\u{2066}  ";

        assert_eq!(clean_text(dirty, 64), "Phone One");
        assert_eq!(clean_text("a\nb\tc", 64), "a b c");
        assert_eq!(clean_text(&"ä".repeat(100), 10).chars().count(), 11);
        assert!(clean_text(&"ä".repeat(100), 10).ends_with('…'));
    }

    #[test]
    fn only_http_and_https_addresses_without_controls_are_accepted() {
        assert_eq!(
            clean_http_address("https://example.org/path?a=1#top").as_deref(),
            Some("https://example.org/path?a=1#top")
        );
        assert_eq!(
            clean_http_address("http://localhost:8080/test").as_deref(),
            Some("http://localhost:8080/test")
        );

        for bad in [
            "",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "ssh://host",
            "ftp://example.org",
            "https://",
            "https:///no-host",
            "https://example.org/a b",
            "https://example.org/\u{202e}spoof",
            "https://example.org/\nHeader",
        ] {
            assert_eq!(clean_http_address(bad), None, "{bad:?}");
        }
    }
}
