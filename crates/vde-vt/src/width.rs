use std::sync::LazyLock;

use unicode_width::UnicodeWidthChar;

const COMMON: usize = 1 << 16;
const WIDTH: u8 = 0b111;
const NO_WIDTH: u8 = WIDTH;
const APART: u8 = 0b1000;

static KINDS: LazyLock<Box<[u8]>> = LazyLock::new(|| {
    (0..COMMON as u32)
        .map(|code| char::from_u32(code).map_or(NO_WIDTH, kind_of))
        .collect()
});

#[derive(Clone, Copy)]
pub struct Widths(&'static [u8]);

impl Widths {
    pub fn known() -> Self {
        Self(&KINDS)
    }

    pub fn of(self, letter: char) -> Option<usize> {
        match self.0.get(letter as usize) {
            Some(kind) => Some(kind & WIDTH)
                .filter(|width| *width != NO_WIDTH)
                .map(usize::from),
            None => letter.width(),
        }
    }
}

pub fn width_of(letter: char) -> Option<usize> {
    match letter {
        ' '..='~' => Some(1),
        _ => Widths::known().of(letter),
    }
}

pub fn is_apart(letter: char) -> bool {
    match KINDS.get(letter as usize) {
        Some(kind) => kind & APART != 0,

        None => matches!(
            letter,
            '\u{1f000}'..='\u{1f1e5}'
                | '\u{1f200}'..='\u{1f3fa}'
                | '\u{1f400}'..='\u{1faff}'
                | '\u{1fb00}'..='\u{1fbff}'
                | '\u{20000}'..='\u{3fffd}'
                | '\u{f0000}'..='\u{10fffd}'
        ),
    }
}

fn kind_of(letter: char) -> u8 {
    let width = letter.width().map_or(NO_WIDTH, |width| width as u8);

    let is_apart = matches!(
        letter,
        ' '..='~'
            | '\u{a1}'..='\u{ac}'
            | '\u{ae}'..='\u{2ff}'
            | '\u{391}'..='\u{3a1}'
            | '\u{3a3}'..='\u{482}'
            | '\u{48a}'..='\u{52f}'
            | '\u{531}'..='\u{556}'
            | '\u{561}'..='\u{587}'
            | '\u{5d0}'..='\u{5ea}'
            | '\u{620}'..='\u{64a}'
            | '\u{671}'..='\u{6d3}'
            | '\u{e01}'..='\u{e30}'
            | '\u{e40}'..='\u{e46}'
            | '\u{10d0}'..='\u{10ff}'
            | '\u{1e00}'..='\u{1eff}'
            | '\u{2010}'..='\u{2027}'
            | '\u{2030}'..='\u{205e}'
            | '\u{20a0}'..='\u{20c0}'
            | '\u{2100}'..='\u{2bff}'
            | '\u{2e80}'..='\u{2ffb}'
            | '\u{3000}'..='\u{3029}'
            | '\u{3030}'..='\u{3096}'
            | '\u{309b}'..='\u{30ff}'
            | '\u{3105}'..='\u{312f}'
            | '\u{3131}'..='\u{3163}'
            | '\u{3165}'..='\u{318e}'
            | '\u{3190}'..='\u{a48c}'
            | '\u{ac00}'..='\u{d7a3}'
            | '\u{e000}'..='\u{faff}'
            | '\u{fe30}'..='\u{fe6f}'
            | '\u{ff01}'..='\u{ff9d}'
    );

    width | if is_apart { APART } else { 0 }
}

pub fn is_half_a_flag(letter: char) -> bool {
    ('\u{1f1e6}'..='\u{1f1ff}').contains(&letter)
}

#[cfg(test)]
mod tests {
    use unicode_segmentation::UnicodeSegmentation;
    use unicode_width::UnicodeWidthChar;

    use super::{is_apart, width_of};

    #[test]
    fn a_width_told_at_once_is_the_one_of_the_tables() {
        for letter in '\0'..=char::MAX {
            assert_eq!(width_of(letter), letter.width(), "{letter:?}");
        }
    }

    #[test]
    fn letters_that_stand_apart_join_none_of_their_kind() {
        let apart: Vec<char> = ('\0'..=char::MAX)
            .filter(|letter| is_apart(*letter))
            .collect();
        let text: String = apart.iter().collect();
        let twice: String = apart.iter().flat_map(|letter| [*letter; 2]).collect();

        assert_eq!(text.graphemes(true).count(), apart.len());
        assert_eq!(twice.graphemes(true).count(), 2 * apart.len());
    }

    #[test]
    fn a_letter_that_stands_apart_joins_none_of_any_other_script() {
        const OTHERS: [char; 8] = ['a', 'é', 'ب', 'ก', '가', '각', '漢', '👩'];

        for letter in ('\0'..=char::MAX).filter(|letter| is_apart(*letter)) {
            assert!(width_of(letter) > Some(0), "{letter:?}");

            for other in OTHERS {
                let text = String::from_iter([other, letter, other]);

                assert_eq!(text.graphemes(true).count(), 3, "{text:?}");
            }
        }
    }
}
