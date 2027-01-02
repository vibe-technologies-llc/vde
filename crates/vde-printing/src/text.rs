use crate::limits;

pub(crate) fn clean_bytes(raw: &[u8]) -> String {
    clean(&String::from_utf8_lossy(
        &raw[..raw.len().min(4 * limits::TEXT)],
    ))
}

pub(crate) fn clean(raw: &str) -> String {
    let mut out = String::new();

    for letter in raw.chars() {
        let letter = if matches!(letter, '\t' | '\n') {
            ' '
        } else {
            letter
        };

        if out.len() + letter.len_utf8() > limits::TEXT {
            break;
        }

        if is_shown(letter) {
            out.push(letter);
        }
    }

    out
}

pub fn is_plain_text(text: &str) -> bool {
    text.chars().all(is_shown)
}

fn is_shown(letter: char) -> bool {
    !letter.is_control()
        && !matches!(
            letter,
            '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
        )
}

pub(crate) fn encoded(raw: &str) -> String {
    let mut out = String::new();

    for byte in raw.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }

    out
}

pub(crate) fn decoded(raw: &str) -> String {
    let mut out = Vec::new();
    let mut left = raw.as_bytes();

    while let Some((first, rest)) = left.split_first() {
        let pair = (*first == b'%')
            .then(|| rest.get(..2))
            .flatten()
            .filter(|pair| pair.iter().all(u8::is_ascii_hexdigit))
            .and_then(|pair| str::from_utf8(pair).ok())
            .and_then(|pair| u8::from_str_radix(pair, 16).ok());

        match pair {
            Some(byte) => {
                out.push(byte);
                left = &rest[2..];
            }

            None => {
                out.push(*first);
                left = rest;
            }
        }
    }

    clean_bytes(&out)
}
