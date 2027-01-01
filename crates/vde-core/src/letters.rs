use unicode_width::UnicodeWidthChar;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LetterSpan {
    pub start: usize,
    pub end: usize,
    pub left: f32,
    pub right: f32,
    pub is_leftward: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Columns {
    pub width: f32,
    pub tab: usize,
    pub are_kept: bool,
    pub is_leftward: bool,
}

pub fn columns(letter: char) -> usize {
    match letter {
        '\u{1f3fb}'..='\u{1f3ff}' => 0,
        '\u{fe0f}' => 1,
        letter => letter.width().unwrap_or(0),
    }
}

pub fn stands_in_columns(text: &str) -> bool {
    text.is_ascii()
        || text.chars().all(|letter| {
            matches!(
                u32::from(letter),
                0x0000..=0x058F
                    | 0x10A0..=0x10FF
                    | 0x1E00..=0x200B
                    | 0x2010..=0x2027
                    | 0x202F..=0x2065
                    | 0x206A..=0x20E2
                    | 0x20F1..=0x2DFF
                    | 0x2E00..=0xA4CF
                    | 0xAC00..=0xD7A3
                    | 0xF900..=0xFAFF
                    | 0xFE30..=0xFE4F
                    | 0xFF00..=0xFFEF
                    | 0x1F000..=0x1F3FA
                    | 0x1F400..=0x1FAFF
                    | 0x20000..=0x3FFFF
            )
        })
}

pub fn is_read_leftward(text: &str) -> Option<bool> {
    text.chars()
        .find(|letter| letter.is_alphabetic())
        .map(|letter| {
            matches!(
                u32::from(letter),
                0x0590..=0x08FF
                    | 0xFB1D..=0xFDFF
                    | 0xFE70..=0xFEFF
                    | 0x10800..=0x10FFF
                    | 0x1E800..=0x1EFFF
            )
        })
}

#[cfg(test)]
mod tests {
    use super::{columns, is_read_leftward, stands_in_columns};

    #[test]
    fn the_first_letter_says_which_way_a_text_is_read() {
        assert_eq!(is_read_leftward("12 مرحبا abc"), Some(true));
        assert_eq!(is_read_leftward("(abc) مرحبا"), Some(false));
        assert_eq!(is_read_leftward("•• 12"), None);
    }

    #[test]
    fn only_joined_scripts_and_those_from_the_right_and_joined_pictures_need_setting() {
        for plain in [
            "code();",
            "za\u{17c}\u{f3}\u{142}\u{107} e\u{301}",
            "Ω жук",
            "漢字 한글",
            "→ 😀 🇵🇱",
        ] {
            assert!(stands_in_columns(plain), "{plain}");
        }

        for set in [
            "\u{5d0}",
            "\u{633}",
            "फ़े",
            "ไทย",
            "👨\u{200d}👩",
            "✌\u{1f3fd}",
            "❤\u{fe0f}",
            "1\u{20e3}",
            "a\u{202e}b",
            "a\u{2067}b",
        ] {
            assert!(!stands_in_columns(set), "{set}");
        }
    }

    #[test]
    fn an_emoji_takes_two_columns_whatever_it_is_made_of() {
        for emoji in ["😀", "❤\u{fe0f}", "👋\u{1f3fd}", "🇵🇱", "1\u{fe0f}\u{20e3}"] {
            assert_eq!(emoji.chars().map(columns).sum::<usize>(), 2, "{emoji}");
        }
    }
}
