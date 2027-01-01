use vde_sums::Word;

pub const SIZES: [u32; 4] = [64, 32, 16, 8];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Base {
    #[default]
    Hexadecimal,
    Decimal,
    Octal,
    Binary,
}

impl Base {
    pub const ALL: [Self; 4] = [Self::Hexadecimal, Self::Decimal, Self::Octal, Self::Binary];

    pub const fn short(self) -> &'static str {
        match self {
            Self::Hexadecimal => "HEX",
            Self::Decimal => "DEC",
            Self::Octal => "OCT",
            Self::Binary => "BIN",
        }
    }

    pub const fn begins_with(self) -> &'static str {
        match self {
            Self::Hexadecimal => "0x",
            Self::Decimal => "",
            Self::Octal => "0o",
            Self::Binary => "0b",
        }
    }

    pub fn has(self, digit: &str) -> bool {
        let radix = match self {
            Self::Hexadecimal => 16,
            Self::Decimal => 10,
            Self::Octal => 8,
            Self::Binary => 2,
        };

        u32::from_str_radix(digit, radix).is_ok()
    }
}

pub fn is_of_a_number(letter: char) -> bool {
    letter.is_alphanumeric() || letter == '_'
}

pub fn left_of_a_beginning(before: &str, after: &str) -> usize {
    Base::ALL
        .into_iter()
        .map(Base::begins_with)
        .flat_map(|beginning| (0..beginning.len()).map(|passed| beginning.split_at(passed)))
        .find(|(passed, left)| {
            let begins_here = before
                .strip_suffix(passed)
                .is_some_and(|earlier| !earlier.ends_with(is_of_a_number));

            begins_here
                && after
                    .get(..left.len())
                    .is_some_and(|next| next.eq_ignore_ascii_case(left))
        })
        .map_or(0, |(_, left)| left.len())
}

pub fn value_of(pattern: u64, word: Word) -> i128 {
    let value = i128::from(pattern);

    if word.is_signed && pattern >> (word.bits - 1) == 1 {
        value - (1_i128 << word.bits)
    } else {
        value
    }
}

pub fn literal(pattern: u64, base: Base, word: Word) -> String {
    match base {
        Base::Hexadecimal => format!("0x{pattern:X}"),
        Base::Decimal => value_of(pattern, word).to_string(),
        Base::Octal => format!("0o{pattern:o}"),
        Base::Binary => format!("0b{pattern:b}"),
    }
}

pub fn filled(pattern: u64, base: Base, word: Word) -> String {
    let bits = word.bits as usize;

    match base {
        Base::Hexadecimal => format!("{pattern:0width$X}", width = bits / 4),
        Base::Decimal => value_of(pattern, word).to_string(),
        Base::Octal => format!("{pattern:o}"),
        Base::Binary => format!("{pattern:0bits$b}"),
    }
}

pub fn parted(digits: &str, group: usize) -> String {
    let mut written = String::with_capacity(digits.len() + digits.len() / group);

    for (place, digit) in digits.chars().enumerate() {
        if place > 0 && (digits.len() - place).is_multiple_of(group) {
            written.push(' ');
        }

        written.push(digit);
    }

    written
}

#[cfg(test)]
mod tests {
    use vde_sums::Word;

    use super::{Base, filled, literal, parted, value_of};

    const SIXTEEN: Word = Word {
        bits: 16,
        is_signed: false,
    };
    const SIGNED: Word = Word {
        bits: 16,
        is_signed: true,
    };

    #[test]
    fn a_number_is_filled_to_its_word_and_parted_in_groups() {
        assert_eq!(filled(0xA5F, Base::Hexadecimal, SIXTEEN), "0A5F");
        assert_eq!(
            parted(&filled(0xA5F, Base::Binary, SIXTEEN), 4),
            "0000 1010 0101 1111"
        );
        assert_eq!(filled(0xA5F, Base::Octal, SIXTEEN), "5137");
    }

    #[test]
    fn a_signed_word_is_read_below_nothing_only_where_it_is_signed() {
        assert_eq!(value_of(0xFFFF, SIXTEEN), 65_535);
        assert_eq!(value_of(0xFFFF, SIGNED), -1);
        assert_eq!(literal(0xFFFF, Base::Decimal, SIGNED), "-1");
        assert_eq!(literal(0xFFFF, Base::Hexadecimal, SIGNED), "0xFFFF");
    }
}
