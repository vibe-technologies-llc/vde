use std::{
    ffi::{OsStr, OsString},
    os::unix::ffi::{OsStrExt, OsStringExt},
    path::PathBuf,
};

use crate::whole::without_its_number;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Splits {
    AtSlashes,
    AtBothSlashes,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Unsafe;

impl Splits {
    fn is_one(self, byte: u8) -> bool {
        byte == b'/' || self == Self::AtBothSlashes && byte == b'\\'
    }
}

pub(crate) fn placed(raw: &[u8], splits: Splits) -> Result<Option<PathBuf>, Unsafe> {
    const LONGEST_PATH: usize = 4095;
    const LONGEST_NAME: usize = 255;
    const DEEPEST: usize = 128;

    let starts_at_the_top = raw.first().is_some_and(|byte| splits.is_one(*byte));

    if raw.is_empty() || raw.len() > LONGEST_PATH || raw.contains(&0) || starts_at_the_top {
        return Err(Unsafe);
    }

    let mut place = PathBuf::new();
    let mut depth = 0;

    for part in raw.split(|byte| splits.is_one(*byte)) {
        if part.is_empty() || part == b"." {
            continue;
        }

        let is_a_drive = depth == 0
            && splits == Splits::AtBothSlashes
            && matches!(part, [letter, b':'] if letter.is_ascii_alphabetic());

        if part == b".." || part.len() > LONGEST_NAME || is_a_drive || depth == DEEPEST {
            return Err(Unsafe);
        }

        place.push(OsStr::from_bytes(part));
        depth += 1;
    }

    Ok((depth > 0).then_some(place))
}

pub(crate) fn decoded(raw: &[u8], is_marked_as_utf8: bool) -> String {
    const HIGH: &str = "ÇüéâäàåçêëèïîìÄÅÉæÆôöòûùÿÖÜ¢£¥₧ƒáíóúñÑªº¿⌐¬½¼¡«»░▒▓│┤╡╢╖╕╣║╗╝╜╛┐└┴┬├─┼╞╟╚╔╩╦╠═╬╧╨╤╥╙╘╒╓╫╪┘┌█▄▌▐▀αßΓπΣσµτΦΘΩδ∞φε∩≡±≥≤⌠⌡÷≈°∙·√ⁿ²■\u{a0}";

    match std::str::from_utf8(raw) {
        Ok(text) => text.to_owned(),
        Err(_) if is_marked_as_utf8 => String::from_utf8_lossy(raw).into_owned(),

        Err(_) => {
            let high: Vec<char> = HIGH.chars().collect();

            raw.iter()
                .map(|byte| match byte.checked_sub(0x80) {
                    Some(at) => high[usize::from(at)],
                    None => char::from(*byte),
                })
                .collect()
        }
    }
}

pub fn name_without_ending(name: &OsStr) -> OsString {
    const ENDINGS: [&str; 15] = [
        ".tar.gz", ".tar.xz", ".tar.zst", ".tar.bz2", ".tgz", ".txz", ".tzst", ".tbz2", ".tbz",
        ".tar", ".zip", ".7z", ".gz", ".xz", ".zst",
    ];
    const ALSO: &str = ".bz2";

    let name = without_its_number(name).unwrap_or(name);
    let bytes = name.as_bytes();
    let kept = ENDINGS
        .into_iter()
        .chain([ALSO])
        .filter(|ending| bytes.len() > ending.len())
        .find(|ending| bytes[bytes.len() - ending.len()..].eq_ignore_ascii_case(ending.as_bytes()))
        .map_or(bytes, |ending| &bytes[..bytes.len() - ending.len()]);

    if matches!(kept, b"." | b"..") {
        return name.to_os_string();
    }

    OsString::from_vec(kept.to_vec())
}

#[cfg(test)]
mod tests {
    use std::{ffi::OsStr, path::PathBuf};

    use super::{Splits, Unsafe, decoded, name_without_ending, placed};

    #[test]
    fn names_that_would_leave_the_folder_are_not_taken() {
        for name in ["..", "../a", "a/../../b", "a/..", "/etc/passwd", "", "a\0b"] {
            assert_eq!(
                placed(name.as_bytes(), Splits::AtSlashes),
                Err(Unsafe),
                "{name:?}"
            );
        }

        for name in [
            "..\\a",
            "\\\\host\\share",
            "C:\\Windows",
            "c:/a",
            "a\\..\\..\\b",
        ] {
            assert_eq!(
                placed(name.as_bytes(), Splits::AtBothSlashes),
                Err(Unsafe),
                "{name:?}"
            );
        }

        assert_eq!(placed(&[b'a'; 256], Splits::AtSlashes), Err(Unsafe));
        assert_eq!(
            placed("a/".repeat(129).as_bytes(), Splits::AtSlashes),
            Err(Unsafe)
        );
        assert_eq!(
            placed("a".repeat(5000).as_bytes(), Splits::AtSlashes),
            Err(Unsafe)
        );
    }

    #[test]
    fn dots_and_doubled_slashes_are_passed_over() {
        let at = |name: &str, splits| placed(name.as_bytes(), splits).unwrap();

        assert_eq!(
            at("./a//b/./c/", Splits::AtSlashes),
            Some(PathBuf::from("a/b/c"))
        );
        assert_eq!(
            at("a\\b", Splits::AtBothSlashes),
            Some(PathBuf::from("a/b"))
        );
        assert_eq!(at("a\\b", Splits::AtSlashes), Some(PathBuf::from("a\\b")));
        assert_eq!(at("./", Splits::AtSlashes), None);
        assert_eq!(at("...", Splits::AtSlashes), Some(PathBuf::from("...")));
    }

    #[test]
    fn a_name_is_read_as_utf8_where_it_is_valid_and_as_the_old_dos_letters_otherwise() {
        assert_eq!(decoded("zażółć".as_bytes(), false), "zażółć");
        assert_eq!(decoded(b"\x81ber \x9b \xff", false), "über ¢ \u{a0}");
        assert_eq!(decoded(b"a\xff", true), "a\u{fffd}");
    }

    #[test]
    fn the_ending_of_an_archive_is_cut_off_its_name() {
        let cut = |name: &str| name_without_ending(OsStr::new(name));

        assert_eq!(cut("work.tar.gz"), "work");
        assert_eq!(cut("Photos.ZIP"), "Photos");
        assert_eq!(cut("a.tar.bz2"), "a");
        assert_eq!(cut("notes.txt.bz2"), "notes.txt");
        assert_eq!(cut("work.tar.zst.001"), "work");
        assert_eq!(cut("data"), "data");
        assert_eq!(cut(".zip"), ".zip");
        assert_eq!(cut("...zip"), "...zip");
    }
}
