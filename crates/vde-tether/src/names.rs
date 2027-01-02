const MOST_BYTES: usize = 255;
const LONGEST_ENDING: usize = 24;
const WITHOUT_A_NAME: &str = "file";
const IN_PLACE_OF_A_LETTER: char = '_';

pub fn safe_name(named: &str) -> String {
    let plain: String = named
        .chars()
        .take(MOST_BYTES)
        .map(|letter| {
            if is_harmful(letter) {
                IN_PLACE_OF_A_LETTER
            } else {
                letter
            }
        })
        .collect();

    let trimmed = plain
        .trim_matches(char::is_whitespace)
        .trim_end_matches(|letter: char| letter == '.' || letter.is_whitespace());

    if trimmed.is_empty() {
        return WITHOUT_A_NAME.to_owned();
    }

    shortened(trimmed, MOST_BYTES)
}

pub(crate) fn numbered(name: &str, number: u32) -> String {
    let (stem, ending) = parted(name);
    let mark = format!(" ({number})");

    let room = MOST_BYTES - mark.len() - ending.len();

    format!("{}{mark}{ending}", &stem[..stem.floor_char_boundary(room)])
}

fn shortened(name: &str, most: usize) -> String {
    if name.len() <= most {
        return name.to_owned();
    }

    let (stem, ending) = parted(name);

    format!(
        "{}{ending}",
        &stem[..stem.floor_char_boundary(most - ending.len())]
    )
}

fn parted(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(at) if at > 0 && name.len() - at <= LONGEST_ENDING => name.split_at(at),
        _ => (name, ""),
    }
}

const fn is_harmful(letter: char) -> bool {
    letter.is_control()
        || matches!(
            letter,
            '/' | '\\'
                | '\u{2044}'
                | '\u{2215}'
                | '\u{061c}'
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
    use std::path::{Component, Path};

    use super::{numbered, safe_name};

    fn stays_in_its_folder(name: &str) -> bool {
        let mut parts = Path::new(name).components();

        matches!(parts.next(), Some(Component::Normal(only)) if only == name)
            && parts.next().is_none()
    }

    #[test]
    fn an_ordinary_name_stays_as_it_is() {
        for name in [
            "photo.jpg",
            "Übung 12:30.tar.gz",
            "día 1 – notes",
            ".bashrc",
            "a..b",
            "写真.png",
            "👩‍💻.txt",
        ] {
            assert_eq!(safe_name(name), name);
        }
    }

    #[test]
    fn no_name_leads_out_of_the_folder() {
        for name in [
            "",
            ".",
            "..",
            "...",
            "/",
            "//",
            "../../etc/passwd",
            "..\\..\\autoexec",
            "/etc/passwd",
            "a/b",
            "a\0b",
            "\0",
            " .. ",
            ".. .",
            "..\u{2028}",
            "\u{202e}gpj.exe",
            "\u{2215}etc",
            "\t",
            "a\nb",
            "…/..",
            "\u{a0}.\u{a0}",
        ] {
            let safe = safe_name(name);

            assert!(stays_in_its_folder(&safe), "{name:?} became {safe:?}");
            assert!(!safe.chars().any(char::is_control), "{name:?}");
            assert!(!safe.contains('\u{202e}'));
            assert_eq!(safe_name(&safe), safe, "{name:?}");
        }
    }

    #[test]
    fn every_two_and_three_letters_out_of_the_harmful_ones_make_a_safe_name() {
        let letters = [
            '.', '/', '\\', ' ', '\0', '\n', 'a', '\u{202e}', '\u{a0}', '~', '-',
        ];

        for one in letters {
            for two in letters {
                for three in letters {
                    let name = String::from_iter([one, two, three]);
                    let safe = safe_name(&name);

                    assert!(stays_in_its_folder(&safe), "{name:?} became {safe:?}");
                    assert_eq!(safe_name(&safe), safe, "{name:?}");
                }
            }
        }
    }

    #[test]
    fn a_long_name_is_cut_before_its_ending_and_between_letters() {
        let long = format!("{}.jpeg", "ö".repeat(400));
        let safe = safe_name(&long);

        assert!(safe.len() <= 255, "{}", safe.len());
        assert!(safe.ends_with("ö.jpeg") || safe.ends_with('ö'));

        let long = format!("{}.jpeg", "ö".repeat(200));
        let safe = safe_name(&long);

        assert!(safe.len() <= 255 && safe.ends_with("ö.jpeg"), "{safe}");
        assert!(safe_name(&format!("a.{}", "b".repeat(400))).len() <= 255);
    }

    #[test]
    fn a_name_that_is_taken_gets_a_number_before_its_ending() {
        assert_eq!(numbered("photo.jpg", 2), "photo (2).jpg");
        assert_eq!(numbered("notes", 3), "notes (3)");
        assert_eq!(numbered(".bashrc", 2), ".bashrc (2)");

        let long = numbered(&format!("{}.jpg", "ö".repeat(125)), 4_000_000_000);

        assert!(long.len() <= 255 && long.ends_with(".jpg"), "{long}");
    }
}
