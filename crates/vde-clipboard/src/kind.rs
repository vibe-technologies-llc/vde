use std::path::PathBuf;

use vde_core::{Picture, Pixels, Rgb, Size, path_of};
use vde_toolkit::{syntax::Language, wayland::Copied, widgets::Icon};
use vde_words::common;

use crate::words;

pub const PLAIN: [&str; 4] = [
    "text/plain;charset=utf-8",
    "UTF8_STRING",
    "text/plain",
    "STRING",
];
pub const FILES: &str = "text/uri-list";
pub const MOST_LETTERS: usize = 20_000;
pub const LARGE_SIDE: u32 = 384;
const LARGE_ENOUGH: u32 = 1024;
pub const SMALL: Size = Size {
    width: 168,
    height: 84,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sort {
    Short,
    Long,
    Link,
    Colour(Rgb),
    Code(Language),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filter {
    Text,
    Links,
    Pictures,
    Files,
    Colours,
    Code,
}

#[derive(Clone, Debug)]
pub struct Written {
    pub whole: String,
    pub sought: String,
    pub line: String,
    pub lines: usize,
    pub sort: Sort,
}

#[derive(Clone, Debug)]
pub struct Seen {
    pub small: Picture,
    pub large: Picture,
}

#[derive(Clone, Debug)]
pub enum What {
    Text(Written),
    Files {
        names: Vec<String>,
        sought: String,
        count: usize,
        seen: Option<Seen>,
    },
    Picture {
        seen: Option<Seen>,
        size: Size,
    },
    Other {
        kind: String,
    },
}

impl Filter {
    pub const ALL: [Self; 6] = [
        Self::Text,
        Self::Links,
        Self::Pictures,
        Self::Files,
        Self::Colours,
        Self::Code,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Text => words::kind_text(),
            Self::Links => words::links(),
            Self::Pictures => words::pictures(),
            Self::Files => common::files(),
            Self::Colours => words::colours(),
            Self::Code => words::kind_code(),
        }
    }

    pub const fn icon(self) -> Icon {
        match self {
            Self::Text => Icon::Letters,
            Self::Links => Icon::Link,
            Self::Pictures => Icon::Image,
            Self::Files => Icon::File,
            Self::Colours => Icon::Palette,
            Self::Code => Icon::Code,
        }
    }

    pub const fn holds(self, what: &What) -> bool {
        match what {
            What::Text(written) => match written.sort {
                Sort::Short | Sort::Long => matches!(self, Self::Text),
                Sort::Link => matches!(self, Self::Links),
                Sort::Colour(_) => matches!(self, Self::Colours),
                Sort::Code(_) => matches!(self, Self::Code),
            },
            What::Files { .. } => matches!(self, Self::Files),
            What::Picture { .. } => matches!(self, Self::Pictures),
            What::Other { .. } => false,
        }
    }
}

impl Written {
    pub fn of(text: &str) -> Self {
        const LONGEST_LINE: usize = 200;
        const LONG: usize = 120;

        let trimmed = text.trim_matches(['\n', '\r']);
        let whole: String = trimmed.chars().take(MOST_LETTERS).collect();
        let lines = whole.lines().count().max(1);
        let first = whole
            .lines()
            .find(|line| !line.trim().is_empty())
            .unwrap_or_default();
        let sort = sort_of(&whole);

        let shown = match sort {
            Sort::Link => bare_of(first.trim()),
            _ => first.trim(),
        };

        Self {
            line: shown_of(shown).chars().take(LONGEST_LINE).collect(),
            sought: whole.to_lowercase(),
            lines,
            sort: match sort {
                Sort::Short if lines > 1 || whole.chars().count() > LONG => Sort::Long,
                sort => sort,
            },
            whole,
        }
    }
}

impl What {
    pub fn of(copied: &Copied) -> Self {
        if let Some(files) = files_of(copied) {
            return files;
        }

        if let Some(text) = text_of(copied) {
            return Self::Text(Written::of(&text));
        }

        if let Some((seen, size)) = seen_in(copied) {
            return Self::Picture {
                seen: Some(seen),
                size,
            };
        }

        Self::Other {
            kind: copied
                .kinds
                .first()
                .map(|(kind, _)| kind.clone())
                .unwrap_or_default(),
        }
    }

    pub fn name(&self) -> String {
        match self {
            Self::Text(written) => written.line.clone(),

            Self::Files { names, count, .. } => {
                let first = names.first().cloned().unwrap_or_default();

                match count.saturating_sub(1) {
                    0 => first,
                    others => words::and_more_files(others, first),
                }
            }

            Self::Picture { size, .. } => words::picture_of_size(size.height, size.width),
            Self::Other { kind } => kind.clone(),
        }
    }

    pub fn kind_in_words(&self) -> &'static str {
        match self {
            Self::Text(written) => match written.sort {
                Sort::Short | Sort::Long => words::kind_text(),
                Sort::Link => words::kind_link(),
                Sort::Colour(_) => words::kind_colour(),
                Sort::Code(_) => words::kind_code(),
            },
            Self::Files { .. } => common::files(),
            Self::Picture { .. } => words::kind_picture(),
            Self::Other { .. } => words::kind_other(),
        }
    }

    pub fn is_called(&self, word: &str) -> bool {
        let (names, shown): (&[&str], &str) = match self {
            Self::Text(written) => match written.sort {
                Sort::Short | Sort::Long => (&["text", "texts"], words::sought_text()),
                Sort::Link => (&["link", "links"], words::sought_link()),
                Sort::Colour(_) => (
                    &["colour", "colours", "color", "colors"],
                    words::sought_colour(),
                ),
                Sort::Code(_) => (&["code"], words::sought_code()),
            },
            Self::Files { .. } => (&["file", "files"], words::sought_files()),
            Self::Picture { .. } => (
                &["picture", "pictures", "image", "images"],
                words::sought_picture(),
            ),
            Self::Other { .. } => (&[], ""),
        };

        names.contains(&word) || shown.split_whitespace().any(|name| name == word)
    }

    pub fn sought(&self) -> &str {
        match self {
            Self::Text(written) => &written.sought,
            Self::Files { sought, .. } => sought,
            Self::Picture { .. } => "",
            Self::Other { kind } => kind,
        }
    }

    pub const fn seen(&self) -> Option<&Seen> {
        match self {
            Self::Files { seen, .. } | Self::Picture { seen, .. } => seen.as_ref(),
            Self::Text(_) | Self::Other { .. } => None,
        }
    }

    pub const fn lacks_a_file_picture(&self) -> bool {
        matches!(self, Self::Files { seen: None, .. })
    }

    pub fn shows(&mut self, picture: Seen) {
        if let Self::Files { seen, .. } = self {
            *seen = Some(picture);
        }
    }

    pub fn link(&self) -> Option<String> {
        let Self::Text(Written {
            whole,
            sort: Sort::Link,
            ..
        }) = self
        else {
            return None;
        };
        let address = whole.trim();

        Some(if address.contains("://") {
            address.to_owned()
        } else {
            format!("https://{address}")
        })
    }
}

pub fn text_of(copied: &Copied) -> Option<String> {
    PLAIN
        .into_iter()
        .find_map(|kind| copied.of(kind))
        .map(|bytes| String::from_utf8_lossy(bytes).into_owned())
        .filter(|text| !text.trim().is_empty())
}

pub fn written_down(text: &str) -> Copied {
    Copied {
        kinds: PLAIN[..3]
            .iter()
            .map(|kind| ((*kind).to_owned(), text.as_bytes().to_vec()))
            .collect(),
    }
}

pub fn plain_of(copied: &Copied) -> Option<Copied> {
    let paths = paths_of(copied);

    if !paths.is_empty() {
        let listed: Vec<_> = paths.iter().map(|path| path.to_string_lossy()).collect();

        return Some(written_down(&listed.join("\n")));
    }

    text_of(copied).map(|text| written_down(&text))
}

pub fn picture_bytes(copied: &Copied) -> Option<(&str, &[u8])> {
    copied
        .kinds
        .iter()
        .find(|(kind, _)| kind.starts_with("image/"))
        .map(|(kind, bytes)| (kind.as_str(), bytes.as_slice()))
}

fn paths_of(copied: &Copied) -> Vec<PathBuf> {
    let Some(list) = copied.of(FILES) else {
        return Vec::new();
    };

    String::from_utf8_lossy(list)
        .lines()
        .filter_map(|line| path_of(line.trim()))
        .collect()
}

fn files_of(copied: &Copied) -> Option<What> {
    const MOST_NAMES: usize = 40;

    let paths = paths_of(copied);

    if paths.is_empty() {
        return None;
    }

    let names: Vec<String> = paths
        .iter()
        .take(MOST_NAMES)
        .map(|path| {
            path.file_name()
                .unwrap_or(path.as_os_str())
                .to_string_lossy()
                .into_owned()
        })
        .collect();

    Some(What::Files {
        sought: names.join("\n").to_lowercase(),
        names,
        count: paths.len(),
        seen: seen_in(copied).map(|(seen, _)| seen),
    })
}

pub fn seen_of_the_file(copied: &Copied) -> Option<Seen> {
    let first = paths_of(copied).into_iter().next()?;
    let small = vde_picture::preview(&first, LARGE_ENOUGH, false).ok()?;

    Some(seen_of(&small))
}

fn seen_in(copied: &Copied) -> Option<(Seen, Size)> {
    let (_, bytes) = picture_bytes(copied)?;
    let small = vde_picture::made_small(bytes, LARGE_ENOUGH).ok()?;

    Some((seen_of(&small.pixels), small.whole))
}

fn seen_of(whole: &Pixels) -> Seen {
    Seen {
        small: thumbnail_of(whole).into(),
        large: fitted(whole, LARGE_SIDE as i32).into(),
    }
}

pub fn fitted(whole: &Pixels, side: i32) -> Pixels {
    let Size { width, height } = whole.size;

    let longest = width.max(height).max(side);
    let of = |length: i32| (length * side / longest).max(1);

    vde_core::scaled(
        whole,
        Size {
            width: of(width),
            height: of(height),
        },
    )
}

pub fn thumbnail_of(whole: &Pixels) -> Pixels {
    const CORNER: f32 = 10.0;

    let Size { width, height } = whole.size;

    let filling =
        (SMALL.width as f32 / width as f32).max(SMALL.height as f32 / height.max(1) as f32);
    let covering = Size {
        width: ((width as f32 * filling).round() as i32).max(SMALL.width),
        height: ((height as f32 * filling).round() as i32).max(SMALL.height),
    };
    let scaled = vde_core::scaled(whole, covering);
    let (left, top) = (
        (covering.width - SMALL.width) / 2,
        (covering.height - SMALL.height) / 2,
    );

    let mut small = Pixels::clear(SMALL);

    for y in 0..SMALL.height {
        for x in 0..SMALL.width {
            let from = ((y + top) * covering.width + x + left) as usize * Pixels::BYTES_OF_ONE;
            let into = (y * SMALL.width + x) as usize * Pixels::BYTES_OF_ONE;

            let aside = |at: i32, length: i32| {
                (CORNER - (at as f32 + 0.5))
                    .max(at as f32 + 0.5 - (length as f32 - CORNER))
                    .max(0.0)
            };
            let away = aside(x, SMALL.width).hypot(aside(y, SMALL.height));
            let covered = (CORNER + 0.5 - away).clamp(0.0, 1.0);

            for part in 0..Pixels::BYTES_OF_ONE {
                small.bytes[into + part] =
                    (f32::from(scaled.bytes[from + part]) * covered).round() as u8;
            }
        }
    }

    small
}

fn shown_of(line: &str) -> String {
    line.chars()
        .map(|letter| if letter == '\t' { ' ' } else { letter })
        .filter(|letter| !letter.is_control())
        .collect()
}

fn bare_of(address: &str) -> &str {
    let bare = address
        .split_once("://")
        .map_or(address, |(_, rest)| rest)
        .trim_end_matches('/');

    if bare.is_empty() { address } else { bare }
}

fn sort_of(text: &str) -> Sort {
    let trimmed = text.trim();

    if let Some(colour) = colour_of(trimmed) {
        Sort::Colour(colour)
    } else if is_a_link(trimmed) {
        Sort::Link
    } else if let Some(language) = language_of(trimmed) {
        Sort::Code(language)
    } else {
        Sort::Short
    }
}

fn is_a_link(text: &str) -> bool {
    const LONGEST: usize = 2048;

    if text.len() > LONGEST || text.contains(char::is_whitespace) {
        return false;
    }

    if let Some(rest) = ["http://", "https://", "ftp://"]
        .into_iter()
        .find_map(|start| text.strip_prefix(start))
    {
        return !rest.is_empty();
    }

    text.strip_prefix("www.")
        .is_some_and(|rest| rest.contains('.'))
}

fn colour_of(text: &str) -> Option<Rgb> {
    if let Some(digits) = text.strip_prefix('#') {
        return of_hex(digits);
    }

    let (name, rest) = text.split_once('(')?;
    let said = rest.strip_suffix(')')?;
    let parts: Vec<&str> = said
        .split([',', ' ', '/'])
        .filter(|part| !part.is_empty())
        .collect();

    if !(3..=4).contains(&parts.len()) {
        return None;
    }

    let number = |part: &str, whole: f32| {
        let (digits, of) = part
            .strip_suffix('%')
            .map_or((part, whole), |digits| (digits, 100.0));

        digits
            .trim_end_matches("deg")
            .parse::<f32>()
            .ok()
            .filter(|number| number.is_finite())
            .map(|number| number / of)
    };

    if let Some(alpha) = parts.get(3) {
        number(alpha, 1.0)?;
    }

    match name {
        "rgb" | "rgba" => {
            let of = |part: &str| {
                number(part, 255.0).map(|share| (share.clamp(0.0, 1.0) * 255.0).round() as u8)
            };

            Some(Rgb::new(of(parts[0])?, of(parts[1])?, of(parts[2])?))
        }

        "hsl" | "hsla" => {
            let turn = number(parts[0], 360.0)?.rem_euclid(1.0);
            let full = number(parts[1], 100.0)?.clamp(0.0, 1.0);
            let light = number(parts[2], 100.0)?.clamp(0.0, 1.0);

            let spread = full * light.min(1.0 - light);
            let of = |at: f32| {
                let step = (at + turn * 12.0) % 12.0;
                let share = light - spread * (step - 3.0).min(9.0 - step).clamp(-1.0, 1.0);

                (share * 255.0).round() as u8
            };

            Some(Rgb::new(of(0.0), of(8.0), of(4.0)))
        }

        _ => None,
    }
}

fn of_hex(digits: &str) -> Option<Rgb> {
    if !digits.bytes().all(|digit| digit.is_ascii_hexdigit()) {
        return None;
    }

    let each = match digits.len() {
        3 | 4 => 1,
        6 | 8 => 2,
        _ => return None,
    };
    let part = |at: usize| {
        let said = &digits[at * each..(at + 1) * each];
        let value = u8::from_str_radix(said, 16).ok()?;

        Some(if each == 1 { value * 17 } else { value })
    };

    Some(Rgb::new(part(0)?, part(1)?, part(2)?))
}

fn language_of(text: &str) -> Option<Language> {
    const MOST_LINES: usize = 40;

    let lines: Vec<&str> = text
        .lines()
        .take(MOST_LINES)
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    let first = lines.first()?;

    if lines.len() == 1 && is_a_command(first) {
        return Some(Language::Shell);
    }

    if first.starts_with("#!") {
        return Some(Language::guessed(None, first));
    }

    let marks: Vec<u32> = lines.iter().map(|line| marks_of(line)).collect();
    let marked = marks.iter().filter(|marks| **marks > 0).count();
    let all: u32 = marks.iter().sum();

    let is_code = all >= 2 && marked * 2 >= lines.len();

    is_code.then(|| written_in(text))
}

fn marks_of(line: &str) -> u32 {
    const STARTS: [&str; 18] = [
        "fn ",
        "def ",
        "class ",
        "import ",
        "from ",
        "let ",
        "const ",
        "var ",
        "pub ",
        "function ",
        "#include",
        "#[",
        "struct ",
        "impl ",
        "SELECT ",
        "return ",
        "use ",
        "<!",
    ];
    const SIGNS: [&str; 9] = ["->", "=>", "::", "==", "!=", "&&", "||", "</", "/>"];

    let starts = STARTS.iter().any(|start| line.starts_with(start));
    let ends = line.ends_with(['{', ';']) || matches!(line, "}" | "});" | "},");
    let signs = SIGNS.iter().any(|sign| line.contains(sign));
    let is_a_sentence = line.ends_with(['.', '!', '?']);

    if is_a_sentence {
        0
    } else {
        u32::from(starts) + u32::from(ends) + u32::from(signs)
    }
}

fn written_in(text: &str) -> Language {
    let has = |any: &[&str]| any.iter().any(|mark| text.contains(mark));

    if text.starts_with('<') && text.ends_with('>') {
        Language::Html
    } else if text.starts_with('{') && has(&["\":"]) {
        Language::Json
    } else if has(&["#include"]) {
        Language::Cpp
    } else if has(&["SELECT ", "INSERT INTO "]) {
        Language::Sql
    } else if has(&["def ", "elif ", "self."]) {
        Language::Python
    } else if has(&["fn ", "let mut ", "::", "impl ", "pub "]) {
        Language::Rust
    } else {
        Language::JavaScript
    }
}

fn is_a_command(line: &str) -> bool {
    const WITH_A_VERB: [&str; 14] = [
        "apt",
        "cargo",
        "dnf",
        "docker",
        "git",
        "journalctl",
        "kubectl",
        "nix",
        "npm",
        "pacman",
        "pnpm",
        "rustup",
        "systemctl",
        "yarn",
    ];
    const WITH_A_PATH: [&str; 24] = [
        "cat", "cd", "chmod", "chown", "cmake", "cp", "curl", "echo", "find", "grep", "ls", "make",
        "mkdir", "mv", "node", "pip", "python", "python3", "rm", "rsync", "scp", "ssh", "tar",
        "wget",
    ];

    let line = line.strip_prefix("$ ").unwrap_or(line);
    let mut words = line.split_whitespace();

    let Some(first) = words.next() else {
        return false;
    };

    if first == "sudo" {
        return words.next().is_some();
    }

    if line.ends_with(['.', '!', '?']) {
        return false;
    }

    let rest: Vec<&str> = words.collect();
    let is_shaped = |word: &&str| {
        word.len() > 1 && word.starts_with('-')
            || word.contains('/')
            || matches!(*word, "|" | "&&" | ">" | ">>" | "..")
    };
    let is_a_verb = |word: &&str| {
        word.chars()
            .all(|letter| letter.is_ascii_lowercase() || letter == '-')
    };

    if WITH_A_VERB.contains(&first) {
        rest.first().is_some_and(is_a_verb) || rest.iter().any(is_shaped)
    } else {
        WITH_A_PATH.contains(&first) && rest.iter().any(is_shaped)
    }
}

#[cfg(test)]
mod tests {
    use std::{env, fs, process};

    use vde_core::{Pixels, Rgb, Size, address_of};
    use vde_toolkit::{syntax::Language, wayland::Copied};

    use super::{FILES, SMALL, Sort, What, Written, plain_of, thumbnail_of};

    fn copied(kinds: &[(&str, &str)]) -> Copied {
        Copied {
            kinds: kinds
                .iter()
                .map(|(kind, said)| ((*kind).to_owned(), said.as_bytes().to_vec()))
                .collect(),
        }
    }

    #[test]
    fn links_colours_code_and_texts_are_told_apart() {
        for (said, sort) in [
            ("https://northtrails.example/lake-arden", Sort::Link),
            ("www.example.com/a", Sort::Link),
            ("#C4A7E7", Sort::Colour(Rgb::new(0xc4, 0xa7, 0xe7))),
            ("rgb(56, 50, 63)", Sort::Colour(Rgb::new(56, 50, 63))),
            ("hsl(0, 100%, 50%)", Sort::Colour(Rgb::new(255, 0, 0))),
            ("fn sunrise(day: Day) -> Time {", Sort::Code(Language::Rust)),
            (
                "def rise(day):\n    return day == 1",
                Sort::Code(Language::Python),
            ),
            ("cargo nextest run --workspace", Sort::Code(Language::Shell)),
            ("git log --oneline -20", Sort::Code(Language::Shell)),
            ("Ferry leaves at 07:30 from the old jetty.", Sort::Short),
            ("NT-4471-QK", Sort::Short),
            ("€ 184.00", Sort::Short),
            ("alex@example.com", Sort::Short),
            ("make the most of it", Sort::Short),
            ("see https://example.com for more", Sort::Short),
            ("#hashtag", Sort::Short),
            ("The first ferry crosses.\nBring a jacket.", Sort::Long),
        ] {
            assert_eq!(Written::of(said).sort, sort, "{said}");
        }
    }

    #[test]
    fn a_line_stands_for_what_is_long_and_a_link_is_shown_without_its_scheme() {
        let long = Written::of("\n\n  The\tfirst line \nand another\n");
        let link = Written::of("https://northtrails.example/lake-arden/");

        assert_eq!((long.line.as_str(), long.lines), ("The first line", 2));
        assert_eq!(link.line, "northtrails.example/lake-arden");
        assert_eq!(
            What::Text(link).link().as_deref(),
            Some("https://northtrails.example/lake-arden/")
        );
    }

    #[test]
    fn files_are_named_by_the_first_and_how_many_more_there_are() {
        let files = What::of(&copied(&[(
            "text/uri-list",
            "file:///a/b%20c.pdf\r\nfile:///d\r\nfile:///e\r\n",
        )]));

        assert_eq!(files.name(), "b c.pdf and 2 more files");
        assert!(files.is_called("file"));
        assert!(!files.is_called("picture"));
    }

    #[test]
    fn plain_text_leaves_the_looks_behind_and_names_files_by_their_paths() {
        let rich = copied(&[("text/html", "<b>bold</b>"), ("text/plain", "bold")]);
        let files = copied(&[("text/uri-list", "file:///a/b\r\nfile:///c\r\n")]);
        let picture = copied(&[("image/png", "not one")]);

        assert_eq!(plain_of(&rich).unwrap().of("text/html"), None);
        assert_eq!(
            plain_of(&rich).unwrap().of("text/plain"),
            Some(b"bold".as_slice())
        );
        assert_eq!(
            plain_of(&files).unwrap().of("text/plain"),
            Some(b"/a/b\n/c".as_slice())
        );
        assert_eq!(plain_of(&picture), None);
    }

    #[test]
    fn a_thumbnail_is_filled_to_its_frame_and_round_at_the_corners() {
        let mut whole = Pixels::clear(Size {
            width: 20,
            height: 40,
        });

        whole.bytes.fill(255);

        let small = thumbnail_of(&whole);
        let alpha_at = |x: i32, y: i32| small.bytes[(y * SMALL.width + x) as usize * 4 + 3];

        assert_eq!(small.size, SMALL);
        assert_eq!(alpha_at(0, 0), 0);
        assert_eq!(alpha_at(SMALL.width - 1, SMALL.height - 1), 0);
        assert_eq!(alpha_at(SMALL.width / 2, 0), 255);
    }

    #[test]
    fn a_copied_file_is_known_before_its_picture_is_made() {
        const SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8">
            <rect width="8" height="8" fill="#00ff00"/></svg>"##;

        let folder = env::temp_dir().join(format!("vde-copied-{}", process::id()));
        let picture = folder.join("green.svg");

        fs::create_dir_all(&folder).unwrap();
        fs::write(&picture, SVG).unwrap();

        let what = What::of(&Copied {
            kinds: vec![(FILES.to_owned(), address_of(&picture).into_bytes())],
        });

        fs::remove_dir_all(&folder).unwrap();

        assert_eq!(what.name(), "green.svg");
        assert!(what.seen().is_none());
    }
}
