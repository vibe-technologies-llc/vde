use pure_rust_locales::{Locale, locale_match};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Numbers {
    decimal_mark: &'static str,
    between_groups: &'static str,
    groups: &'static [i64],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Money {
    amounts: Numbers,
    sign: &'static str,
    places: usize,
    is_sign_first: bool,
    is_sign_apart: bool,
}

impl Default for Numbers {
    fn default() -> Self {
        Self::BRITISH
    }
}

impl Numbers {
    pub(crate) const BRITISH: Self = Self {
        decimal_mark: ".",
        between_groups: ",",
        groups: &[3, 3],
    };

    pub fn named(locale: &str) -> Self {
        known(locale).map_or(Self::BRITISH, |locale| Self {
            decimal_mark: locale_match!(locale => LC_NUMERIC::DECIMAL_POINT),
            between_groups: locale_match!(locale => LC_NUMERIC::THOUSANDS_SEP),
            groups: locale_match!(locale => LC_NUMERIC::GROUPING),
        })
    }

    pub const fn decimal_mark(&self) -> &'static str {
        self.decimal_mark
    }

    pub const fn between_groups(&self) -> &'static str {
        self.between_groups
    }

    pub const fn groups(&self) -> &'static [i64] {
        self.groups
    }

    pub fn whole(&self, number: u64) -> String {
        self.grouped(&number.to_string())
    }

    pub fn decimal(&self, number: f64, places: usize) -> String {
        let written = format!("{:.places$}", number.abs());
        let (whole, part) = written.split_once('.').unwrap_or((&written, ""));
        let is_nothing = written.bytes().all(|byte| matches!(byte, b'0' | b'.'));

        let sign = if number < 0.0 && !is_nothing { "-" } else { "" };
        let mark = if part.is_empty() {
            ""
        } else {
            self.decimal_mark
        };

        format!("{sign}{}{mark}{part}", self.grouped(whole))
    }

    pub fn shortest(&self, number: f64, most_places: usize) -> String {
        let places = (0..most_places)
            .find(|places| {
                let step = 10_f64.powi(*places as i32);

                ((number * step).round() / step - number).abs()
                    < 0.5 / 10_f64.powi(most_places as i32)
            })
            .unwrap_or(most_places);

        self.decimal(number, places)
    }

    pub fn read(&self, typed: &str) -> Option<f64> {
        let typed: String = typed
            .chars()
            .filter(|letter| !letter.is_whitespace())
            .collect();
        let is_plain = typed.matches('.').count() == 1 && !typed.contains(self.decimal_mark);

        let is_grouped = is_plain
            && self.between_groups == "."
            && typed.split_once('.').is_some_and(|(whole, group)| {
                group.len() == 3 && !whole.trim_matches('0').is_empty()
            });

        let written = if is_plain && !is_grouped {
            typed
        } else {
            let between = self.between_groups.trim();
            let without_groups = if between.is_empty() {
                typed
            } else {
                typed.replace(between, "")
            };

            without_groups.replace(self.decimal_mark, ".")
        };

        written
            .parse()
            .ok()
            .filter(|number: &f64| number.is_finite())
    }

    fn grouped(&self, digits: &str) -> String {
        let mut sizes = self.groups.iter().copied();

        let mut size = sizes.next().unwrap_or(-1);
        let mut groups = Vec::new();
        let mut left = digits;

        while let Ok(taken @ 1..) = usize::try_from(size)
            && left.len() > taken
        {
            let (before, group) = left.split_at(left.len() - taken);

            groups.push(group);
            left = before;
            size = sizes.next().unwrap_or(size);
        }

        groups.push(left);
        groups.reverse();
        groups.join(self.between_groups)
    }
}

impl Money {
    pub fn named(locale: &str) -> Self {
        let unnamed = Self {
            amounts: Numbers::BRITISH,
            sign: "",
            places: 2,
            is_sign_first: true,
            is_sign_apart: false,
        };

        known(locale).map_or(unnamed, |locale| Self {
            amounts: Numbers {
                decimal_mark: locale_match!(locale => LC_MONETARY::MON_DECIMAL_POINT),
                between_groups: locale_match!(locale => LC_MONETARY::MON_THOUSANDS_SEP),
                groups: locale_match!(locale => LC_MONETARY::MON_GROUPING),
            },
            sign: locale_match!(locale => LC_MONETARY::CURRENCY_SYMBOL),
            places: usize::try_from(locale_match!(locale => LC_MONETARY::FRAC_DIGITS))
                .unwrap_or_default()
                .min(3),
            is_sign_first: locale_match!(locale => LC_MONETARY::P_CS_PRECEDES) != 0,
            is_sign_apart: locale_match!(locale => LC_MONETARY::P_SEP_BY_SPACE) != 0,
        })
    }

    pub fn told(&self, amount: f64) -> String {
        const APART: &str = "\u{a0}";

        let amount = self.amounts.decimal(amount, self.places);
        let between = if self.is_sign_apart && !self.sign.is_empty() {
            APART
        } else {
            ""
        };

        if self.is_sign_first {
            format!("{}{between}{amount}", self.sign)
        } else {
            format!("{amount}{between}{}", self.sign)
        }
    }
}

pub fn own_names(locale: &str) -> Option<(&'static str, &'static str)> {
    let known = known(locale)?;
    let language = locale_match!(known => LC_ADDRESS::LANG_NAME)?;
    let country = locale_match!(known => LC_ADDRESS::COUNTRY_NAME).unwrap_or_default();

    Some((language, country))
}

fn known(locale: &str) -> Option<Locale> {
    let place = locale.split(['.', '@']).next().unwrap_or_default();

    Locale::try_from(place)
        .ok()
        .filter(|locale| *locale != Locale::POSIX)
}

#[cfg(test)]
mod tests {
    use super::{Money, Numbers, own_names};

    #[test]
    fn a_region_is_named_in_its_own_words() {
        assert_eq!(own_names("de_DE.UTF-8"), Some(("Deutsch", "Deutschland")));
        assert_eq!(own_names("C.UTF-8"), None);
        assert_eq!(own_names("nowhere"), None);
    }

    #[test]
    fn money_is_told_with_its_sign_where_the_region_puts_it() {
        for (locale, told) in [
            ("en_US.UTF-8", "$1,234.56"),
            ("de_DE.UTF-8", "1.234,56\u{a0}€"),
            ("pl_PL.UTF-8", "1\u{202f}234,56\u{a0}zł"),
            ("ja_JP.UTF-8", "￥1,235"),
            ("C", "1,234.56"),
        ] {
            assert_eq!(Money::named(locale).told(1234.56), told, "{locale}");
        }
    }

    #[test]
    fn a_count_is_told_with_its_groups_apart() {
        for (locale, number, told) in [
            ("en_GB.UTF-8", 7, "7"),
            ("en_GB.UTF-8", 999, "999"),
            ("en_GB.UTF-8", 1284, "1,284"),
            ("de_DE.UTF-8", 12_000_000, "12.000.000"),
            ("pl_PL.UTF-8", 12_000, "12\u{202f}000"),
            ("en_IN.UTF-8", 12_345_678, "1,23,45,678"),
            ("C", 1284, "1,284"),
            ("nowhere", 1284, "1,284"),
        ] {
            assert_eq!(Numbers::named(locale).whole(number), told, "{locale}");
        }
    }

    #[test]
    fn a_part_of_a_number_stands_after_the_mark_of_the_language() {
        let german = Numbers::named("de_DE");

        assert_eq!(german.decimal(1234.56, 1), "1.234,6");
        assert_eq!(german.decimal(-0.04, 1), "0,0");
        assert_eq!(german.decimal(-2.5, 1), "-2,5");
        assert_eq!(german.shortest(2.0, 2), "2");
        assert_eq!(german.shortest(1.25, 2), "1,25");
        assert_eq!(german.shortest(1.5, 2), "1,5");
    }

    #[test]
    fn a_number_is_read_as_it_is_written() {
        let (german, british) = (Numbers::named("de_DE"), Numbers::default());

        for (numbers, typed, read) in [
            (german, "1,5", Some(1.5)),
            (german, "1.5", Some(1.5)),
            (german, "0.125", Some(0.125)),
            (german, "1.234", Some(1234.0)),
            (german, "1.234,5", Some(1234.5)),
            (german, "-3", Some(-3.0)),
            (british, "1,234.5", Some(1234.5)),
            (british, " 12 ", Some(12.0)),
            (british, "twelve", None),
            (british, "", None),
            (british, "inf", None),
        ] {
            assert_eq!(numbers.read(typed), read, "{typed}");
        }
    }
}
