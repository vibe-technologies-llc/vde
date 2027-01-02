const MOST_BYTES: usize = 255;
const LONGEST_ENDING: usize = 24;
const SHORT_COMPONENT: usize = 12;
const WITHOUT_A_NAME: &str = "file";
const IN_PLACE_OF_A_LETTER: char = '_';

pub fn safe_name(named: &str) -> String {
    safe_name_for(named, true)
}

pub(crate) fn safe_name_for(named: &str, windows: bool) -> String {
    let plain: String = named
        .chars()
        .take(MOST_BYTES)
        .map(|letter| {
            if is_harmful(letter, windows) {
                IN_PLACE_OF_A_LETTER
            } else {
                letter
            }
        })
        .collect();

    finished(&plain, MOST_BYTES, windows)
}

pub(crate) fn fit_path(
    parts: &[String],
    is_folder: bool,
    windows: bool,
    budget: usize,
) -> Vec<String> {
    let reserve = if windows { 40 } else { 256 };
    let last = parts.len().saturating_sub(1);
    let mut fitted = Vec::with_capacity(parts.len());
    let mut used = 0;

    for (at, raw) in parts.iter().enumerate() {
        let part = safe_name_for(raw, windows);
        let separator = usize::from(used > 0);
        let is_dir = is_folder || at < last;

        let kept = if is_dir {
            let room = budget
                .saturating_sub(reserve)
                .saturating_sub(used + separator);
            let limit = (room / 2).clamp(SHORT_COMPONENT, MOST_BYTES);

            if part.len() <= limit {
                part
            } else {
                hashed_folder(&part, limit, windows)
            }
        } else {
            let limit = budget
                .saturating_sub(used + separator)
                .clamp(SHORT_COMPONENT, MOST_BYTES);

            if part.len() <= limit {
                part
            } else {
                finished(&part, limit, windows)
            }
        };

        used += separator + kept.len();
        fitted.push(kept);
    }

    fitted
}

pub(crate) fn numbered(name: &str, number: u32) -> String {
    let (stem, ending) = parted(name);
    let mark = format!(" ({number})");

    let room = MOST_BYTES - mark.len() - ending.len();

    format!("{}{mark}{ending}", &stem[..stem.floor_char_boundary(room)])
}

pub(crate) fn folded(name: &str) -> String {
    if name.is_ascii() {
        name.to_ascii_lowercase()
    } else {
        name.to_lowercase()
    }
}

fn finished(plain: &str, most: usize, windows: bool) -> String {
    let trimmed = trim_edges(plain);

    if trimmed.is_empty() {
        return WITHOUT_A_NAME.to_owned();
    }

    let guarded = if windows && is_reserved_on_windows(trimmed) {
        format!("{IN_PLACE_OF_A_LETTER}{trimmed}")
    } else {
        trimmed.to_owned()
    };

    let cut = shortened(&guarded, most);
    let trimmed = trim_edges(&cut);

    if trimmed.is_empty() {
        return WITHOUT_A_NAME.to_owned();
    }

    if windows && is_reserved_on_windows(trimmed) {
        return shortened(&format!("{IN_PLACE_OF_A_LETTER}{trimmed}"), most);
    }

    trimmed.to_owned()
}

fn hashed_folder(name: &str, limit: usize, windows: bool) -> String {
    let digest = blake3::hash(name.as_bytes());
    let bytes = digest.as_bytes();
    let tag = format!(
        "-{:02x}{:02x}{:02x}{:02x}",
        bytes[0], bytes[1], bytes[2], bytes[3]
    );
    let room = limit.saturating_sub(tag.len());
    let prefix = trim_edges(&name[..name.floor_char_boundary(room)]);

    let combined = if prefix.is_empty() {
        format!("d{tag}")
    } else {
        format!("{prefix}{tag}")
    };

    finished(&combined, limit, windows)
}

fn trim_edges(name: &str) -> &str {
    name.trim_matches(char::is_whitespace)
        .trim_end_matches(|letter: char| letter == '.' || letter.is_whitespace())
}

fn shortened(name: &str, most: usize) -> String {
    if name.len() <= most {
        return name.to_owned();
    }

    let (stem, ending) = parted(name);

    if ending.len() + 1 >= most {
        return name[..name.floor_char_boundary(most)].to_owned();
    }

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

fn is_reserved_on_windows(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or(name)
        .trim_end_matches(char::is_whitespace);

    if stem.eq_ignore_ascii_case("CON")
        || stem.eq_ignore_ascii_case("PRN")
        || stem.eq_ignore_ascii_case("AUX")
        || stem.eq_ignore_ascii_case("NUL")
        || stem.eq_ignore_ascii_case("CONIN$")
        || stem.eq_ignore_ascii_case("CONOUT$")
    {
        return true;
    }

    let Some((head, tail)) = stem.split_at_checked(3) else {
        return false;
    };

    if !head.eq_ignore_ascii_case("COM") && !head.eq_ignore_ascii_case("LPT") {
        return false;
    }

    let mut rest = tail.chars();

    matches!(
        (rest.next(), rest.next()),
        (Some('1'..='9' | '\u{00b9}' | '\u{00b2}' | '\u{00b3}'), None)
    )
}

const fn is_harmful(letter: char, windows: bool) -> bool {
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
        || (windows && matches!(letter, '<' | '>' | ':' | '"' | '|' | '?' | '*'))
}

#[cfg(test)]
mod tests {
    use std::path::{Component, Path};

    use super::{fit_path, numbered, safe_name, safe_name_for};

    fn stays_in_its_folder(name: &str) -> bool {
        let mut parts = Path::new(name).components();

        matches!(parts.next(), Some(Component::Normal(only)) if only == name)
            && parts.next().is_none()
    }

    #[test]
    fn an_ordinary_name_stays_as_it_is() {
        for name in [
            "photo.jpg",
            "Übung 12.30.tar.gz",
            "día 1 – notes",
            ".bashrc",
            "a..b",
            "写真.png",
            "👩‍💻.txt",
        ] {
            assert_eq!(safe_name(name), name);
        }

        assert_eq!(
            safe_name_for("Übung 12:30.tar.gz", false),
            "Übung 12:30.tar.gz"
        );
        assert_eq!(safe_name_for("CON.txt", false), "CON.txt");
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
    fn windows_reserved_names_with_endings_spaces_and_superscripts_are_made_safe() {
        for name in [
            "CON",
            "con",
            "Prn",
            "AUX",
            "nul",
            "CON.txt",
            "nul.tar.gz",
            "CON .txt",
            "NUL   .a.b",
            "COM1",
            "com9.log",
            "COM\u{00b9}",
            "com\u{00b2}.txt",
            "COM\u{00b3} .doc",
            "LPT1",
            "lpt9",
            "LPT\u{00b9}",
            "LPT\u{00b9}.txt",
            "lpt\u{00b2} .tar.gz",
            "LPT\u{00b3}.bin",
            "CONIN$",
            "conout$.txt",
        ] {
            let safe = safe_name(name);

            assert_ne!(safe, name, "{name:?} stayed reserved");
            assert!(safe.starts_with('_'), "{name:?} became {safe:?}");
            assert!(stays_in_its_folder(&safe), "{name:?} became {safe:?}");
            assert_eq!(safe_name(&safe), safe, "{name:?} was not idempotent");
        }

        for ordinary in ["COM0", "COM10", "LPT0", "CONSOLE.txt", "mycon.txt", ".con"] {
            assert_eq!(safe_name(ordinary), ordinary, "{ordinary:?}");
        }
    }

    #[test]
    fn windows_forbidden_characters_streams_and_trailing_dots_or_blanks_are_made_safe() {
        assert_eq!(safe_name("a<b>c:d\"e|f?g*h"), "a_b_c_d_e_f_g_h");
        assert_eq!(safe_name("Übung 12:30.tar.gz"), "Übung 12_30.tar.gz");
        assert_eq!(
            safe_name("photo.jpg:Zone.Identifier"),
            "photo.jpg_Zone.Identifier"
        );
        assert_eq!(safe_name("file.txt::$DATA"), "file.txt__$DATA");
        assert_eq!(safe_name("notes.txt..."), "notes.txt");
        assert_eq!(safe_name("notes.txt   "), "notes.txt");
        assert_eq!(safe_name("notes . . "), "notes");
        assert_eq!(safe_name("CON.txt:stream"), "_CON.txt_stream");

        let dot_at_cut = format!("{}.{}", "a".repeat(254), "b".repeat(50));
        let safe = safe_name(&dot_at_cut);

        assert!(!safe.ends_with('.'), "{safe:?}");
        assert!(safe.len() <= 255);
        assert_eq!(safe_name(&safe), safe);
    }

    #[test]
    fn every_two_and_three_letters_out_of_the_harmful_ones_make_a_safe_name() {
        let letters = [
            '.', '/', '\\', ' ', '\0', '\n', 'a', '\u{202e}', '\u{a0}', '~', '-', ':', '<', '?',
        ];

        for one in letters {
            for two in letters {
                for three in letters {
                    let name = String::from_iter([one, two, three]);
                    let safe = safe_name(&name);

                    assert!(stays_in_its_folder(&safe), "{name:?} became {safe:?}");
                    assert!(!safe.ends_with(['.', ' ']), "{name:?} became {safe:?}");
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
    fn a_long_path_is_shortened_consistently_for_folders_and_their_files() {
        let one = "a".repeat(120);
        let two = "b".repeat(120);
        let other_two = format!("{}2", "b".repeat(119));

        let folder_path = fit_path(&[one.clone(), two.clone()], true, true, 180);
        let file_path = fit_path(
            &[one.clone(), two, "photo.jpg".to_owned()],
            false,
            true,
            180,
        );
        let other_path = fit_path(&[one, other_two, "photo.jpg".to_owned()], false, true, 180);

        assert_eq!(&file_path[..2], folder_path.as_slice());
        assert_eq!(file_path[2], "photo.jpg");
        assert_ne!(file_path[1], other_path[1]);
        assert!(file_path.join("/").len() <= 180, "{}", file_path.join("/"));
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
