use crate::ipp::{Attribute, Named, Value};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paper {
    pub(crate) word: String,
    pub name: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Sides {
    One,
    BothTurnedOverTheLongEdge,
    BothTurnedOverTheShortEdge,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Colour {
    AsTheDocumentIs,
    InColour,
    Monochrome,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Quality {
    Draft,
    Normal,
    Best,
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub enum Tray {
    Automatic,
    Main,
    Manual,
    Top,
    Middle,
    Bottom,
    Side,
    Envelopes,
    Photos,
    LargeCapacity,
    Numbered(u32),
    Written(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice<T> {
    pub offered: Vec<T>,
    pub of_everyone: Option<T>,
    pub mine: Option<T>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Choices {
    pub paper: Choice<Paper>,
    pub paper_loaded: Vec<Paper>,
    pub sides: Choice<Sides>,
    pub colour: Choice<Colour>,
    pub quality: Choice<Quality>,
    pub tray: Choice<Tray>,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Subject {
    Paper,
    Sides,
    Colour,
    Quality,
    Tray,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Chosen {
    Paper(Paper),
    Sides(Sides),
    Colour(Colour),
    Quality(Quality),
    Tray(Tray),
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum For {
    Me,
    Everyone,
}

pub(crate) trait Worded: Sized + PartialEq {
    const WORD: &'static str;

    fn read(word: &str) -> Option<Self>;

    fn is_called(&self, word: &str) -> bool {
        Self::read(word).as_ref() == Some(self)
    }
}

impl<T> Default for Choice<T> {
    fn default() -> Self {
        Self {
            offered: Vec::new(),
            of_everyone: None,
            mine: None,
        }
    }
}

impl<T> Choice<T> {
    pub fn chosen(&self) -> Option<&T> {
        self.mine.as_ref().or(self.of_everyone.as_ref())
    }

    pub fn is_offered(&self) -> bool {
        self.offered.len() > 1
    }
}

pub(crate) fn choice<T: Worded + Clone>(
    offered: Vec<T>,
    of_everyone: Option<&str>,
    mine: Option<&str>,
) -> Choice<T> {
    let among = |word: Option<&str>| {
        word.and_then(|word| {
            offered
                .iter()
                .find(|one| one.is_called(word))
                .cloned()
                .or_else(|| T::read(word))
        })
    };

    Choice {
        of_everyone: among(of_everyone),
        mine: among(mine),
        offered,
    }
}

pub(crate) fn each_once<T: PartialEq>(all: impl IntoIterator<Item = T>) -> Vec<T> {
    let mut once = Vec::new();

    for one in all {
        if !once.contains(&one) {
            once.push(one);
        }
    }

    once
}

pub(crate) fn offered<T: Worded>(printer: &[Attribute], name: &str) -> Vec<T> {
    each_once(
        printer
            .values(name)
            .iter()
            .filter_map(Value::text)
            .filter_map(T::read),
    )
}

pub(crate) fn plain(word: &str) -> String {
    word.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|letter| letter.to_ascii_lowercase())
        .collect()
}

impl Worded for Paper {
    const WORD: &'static str = "media";

    fn read(word: &str) -> Option<Self> {
        if word.starts_with("custom_min_") || word.starts_with("custom_max_") {
            return None;
        }

        let (front, size) = word.rsplit_once('_')?;
        let (class, name) = front.split_once('_')?;

        let (sides, unit) = if let Some(sides) = size.strip_suffix("mm") {
            (sides, 100.0)
        } else {
            (size.strip_suffix("in")?, 2540.0)
        };

        let (width, height) = sides.split_once('x')?;

        Some(Self {
            word: word.to_owned(),
            name: paper_name(class, name),
            width: length(width, unit)?,
            height: length(height, unit)?,
        })
    }

    fn is_called(&self, word: &str) -> bool {
        let of_the_word = self
            .word
            .rsplit_once('_')
            .and_then(|(front, _)| front.split_once('_'))
            .map(|(_, name)| plain(name));

        self.word == word || of_the_word.as_deref() == Some(plain(word).as_str())
    }
}

fn length(digits: &str, unit: f64) -> Option<u32> {
    let length = digits.parse::<f64>().ok()? * unit;

    (digits
        .bytes()
        .all(|byte| byte.is_ascii_digit() || byte == b'.')
        && (1.0..=10_000_000.0).contains(&length))
    .then(|| length.round() as u32)
}

fn paper_name(class: &str, name: &str) -> String {
    let words: Vec<String> = name
        .split(['-', '.'])
        .filter(|word| !word.is_empty())
        .map(|word| {
            let mut letters = word.chars();

            letters.next().map_or_else(String::new, |first| {
                first.to_uppercase().chain(letters).collect()
            })
        })
        .collect();
    let name = words.join(" ");

    match class {
        "jis" => format!("JIS {name}"),
        _ => name,
    }
}

impl Worded for Sides {
    const WORD: &'static str = "sides";

    fn read(word: &str) -> Option<Self> {
        Some(match plain(word).as_str() {
            "onesided" | "none" => Self::One,
            "twosidedlongedge" | "duplexnotumble" => Self::BothTurnedOverTheLongEdge,
            "twosidedshortedge" | "duplextumble" => Self::BothTurnedOverTheShortEdge,
            _ => return None,
        })
    }
}

impl Sides {
    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::One => "one-sided",
            Self::BothTurnedOverTheLongEdge => "two-sided-long-edge",
            Self::BothTurnedOverTheShortEdge => "two-sided-short-edge",
        }
    }
}

impl Worded for Colour {
    const WORD: &'static str = "print-color-mode";

    fn read(word: &str) -> Option<Self> {
        Some(match plain(word).as_str() {
            "auto" => Self::AsTheDocumentIs,
            "color" | "rgb" | "cmyk" | "cmy" => Self::InColour,
            "monochrome" | "gray" | "grayscale" | "black" => Self::Monochrome,
            _ => return None,
        })
    }
}

impl Colour {
    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::AsTheDocumentIs => "auto",
            Self::InColour => "color",
            Self::Monochrome => "monochrome",
        }
    }
}

impl Worded for Quality {
    const WORD: &'static str = "print-quality";

    fn read(word: &str) -> Option<Self> {
        Some(match plain(word).as_str() {
            "3" | "draft" => Self::Draft,
            "4" | "normal" => Self::Normal,
            "5" | "high" => Self::Best,
            _ => return None,
        })
    }
}

impl Quality {
    pub(crate) fn number(self) -> i32 {
        match self {
            Self::Draft => 3,
            Self::Normal => 4,
            Self::Best => 5,
        }
    }
}

impl Worded for Tray {
    const WORD: &'static str = "media-source";

    fn read(word: &str) -> Option<Self> {
        let plain = plain(word);

        if plain.is_empty() {
            return None;
        }

        let numbered = plain
            .strip_prefix("tray")
            .and_then(|number| number.parse().ok())
            .map(Self::Numbered);

        Some(numbered.unwrap_or(match plain.as_str() {
            "auto" => Self::Automatic,
            "main" => Self::Main,
            "manual" => Self::Manual,
            "top" => Self::Top,
            "middle" => Self::Middle,
            "bottom" => Self::Bottom,
            "side" => Self::Side,
            "envelope" => Self::Envelopes,
            "photo" => Self::Photos,
            "largecapacity" => Self::LargeCapacity,
            _ => Self::Written(word.to_owned()),
        }))
    }

    fn is_called(&self, word: &str) -> bool {
        plain(&self.word()) == plain(word)
    }
}

impl Tray {
    pub(crate) fn word(&self) -> String {
        match self {
            Self::Automatic => "auto".to_owned(),
            Self::Main => "main".to_owned(),
            Self::Manual => "manual".to_owned(),
            Self::Top => "top".to_owned(),
            Self::Middle => "middle".to_owned(),
            Self::Bottom => "bottom".to_owned(),
            Self::Side => "side".to_owned(),
            Self::Envelopes => "envelope".to_owned(),
            Self::Photos => "photo".to_owned(),
            Self::LargeCapacity => "large-capacity".to_owned(),
            Self::Numbered(number) => format!("tray-{number}"),
            Self::Written(word) => word.clone(),
        }
    }
}

impl Choices {
    pub fn offer(&self, chosen: &Chosen) -> bool {
        match chosen {
            Chosen::Paper(paper) => self.paper.offered.contains(paper),
            Chosen::Sides(sides) => self.sides.offered.contains(sides),
            Chosen::Colour(colour) => self.colour.offered.contains(colour),
            Chosen::Quality(quality) => self.quality.offered.contains(quality),
            Chosen::Tray(tray) => self.tray.offered.contains(tray),
        }
    }
}

fn is_plain_word(word: &str) -> bool {
    const LONGEST: usize = 255;

    !word.is_empty()
        && word.len() <= LONGEST
        && word
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte))
}

impl Chosen {
    pub fn read(about: Subject, word: &str) -> Option<Self> {
        if !is_plain_word(word) {
            return None;
        }

        match about {
            Subject::Paper => Paper::read(word).map(Self::Paper),
            Subject::Sides => Sides::read(word).map(Self::Sides),
            Subject::Colour => Colour::read(word).map(Self::Colour),
            Subject::Quality => Quality::read(word).map(Self::Quality),
            Subject::Tray => Tray::read(word).map(Self::Tray),
        }
    }

    pub(crate) fn can_be_written(&self) -> bool {
        is_plain_word(&self.word())
    }

    pub(crate) fn is_called(&self, word: &str) -> bool {
        match self {
            Self::Paper(paper) => paper.is_called(word),
            Self::Sides(sides) => sides.is_called(word),
            Self::Colour(colour) => colour.is_called(word),
            Self::Quality(quality) => quality.is_called(word),
            Self::Tray(tray) => tray.is_called(word),
        }
    }

    pub fn subject(&self) -> Subject {
        match self {
            Self::Paper(_) => Subject::Paper,
            Self::Sides(_) => Subject::Sides,
            Self::Colour(_) => Subject::Colour,
            Self::Quality(_) => Subject::Quality,
            Self::Tray(_) => Subject::Tray,
        }
    }

    pub fn word(&self) -> String {
        match self {
            Self::Paper(paper) => paper.word.clone(),
            Self::Sides(sides) => sides.word().to_owned(),
            Self::Colour(colour) => colour.word().to_owned(),
            Self::Quality(quality) => quality.number().to_string(),
            Self::Tray(tray) => tray.word(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Chosen, Colour, Paper, Quality, Sides, Subject, Tray, Worded};

    fn paper(word: &str) -> Option<(String, u32, u32)> {
        Paper::read(word).map(|paper| (paper.name, paper.width, paper.height))
    }

    fn sized(name: &str, width: u32, height: u32) -> Option<(String, u32, u32)> {
        Some((name.to_owned(), width, height))
    }

    #[test]
    fn a_paper_is_known_by_its_name_and_its_size() {
        assert_eq!(paper("iso_a4_210x297mm"), sized("A4", 21_000, 29_700));
        assert_eq!(paper("na_letter_8.5x11in"), sized("Letter", 21_590, 27_940));
        assert_eq!(paper("jis_b5_182x257mm"), sized("JIS B5", 18_200, 25_700));
        assert_eq!(
            paper("na_index-4x6_4x6in"),
            sized("Index 4x6", 10_160, 15_240)
        );
    }

    #[test]
    fn what_is_no_paper_is_passed_over() {
        for word in [
            "",
            "auto",
            "custom_min_76.2x127mm",
            "custom_max_216x356mm",
            "iso_a4_-210x297mm",
            "iso_a4_infxnanmm",
            "iso_a4_0x0mm",
            "iso_a4_1e9x1e9mm",
            "iso_a4_210mm",
        ] {
            assert_eq!(paper(word), None, "{word}");
        }
    }

    #[test]
    fn every_choice_survives_being_written_and_read() {
        for sides in [
            Sides::One,
            Sides::BothTurnedOverTheLongEdge,
            Sides::BothTurnedOverTheShortEdge,
        ] {
            assert_eq!(Sides::read(sides.word()), Some(sides));
        }

        for colour in [
            Colour::AsTheDocumentIs,
            Colour::InColour,
            Colour::Monochrome,
        ] {
            assert_eq!(Colour::read(colour.word()), Some(colour));
        }

        for quality in [Quality::Draft, Quality::Normal, Quality::Best] {
            assert_eq!(Quality::read(&quality.number().to_string()), Some(quality));
        }

        for (about, word) in [
            (Subject::Paper, "iso_a4_210x297mm"),
            (Subject::Sides, "two-sided-long-edge"),
            (Subject::Colour, "monochrome"),
            (Subject::Quality, "5"),
            (Subject::Tray, "roll-1"),
        ] {
            let chosen = Chosen::read(about, word).unwrap();

            assert_eq!((chosen.subject(), chosen.word().as_str()), (about, word));
        }

        for (about, word) in [
            (Subject::Paper, "a4"),
            (Subject::Quality, "6"),
            (Subject::Tray, ""),
            (Subject::Tray, "roll}1"),
            (Subject::Tray, &"roll".repeat(64)),
        ] {
            assert_eq!(Chosen::read(about, word), None, "{word}");
        }

        for tray in [
            Tray::Automatic,
            Tray::Main,
            Tray::Manual,
            Tray::Top,
            Tray::Middle,
            Tray::Bottom,
            Tray::Side,
            Tray::Envelopes,
            Tray::Photos,
            Tray::LargeCapacity,
            Tray::Numbered(3),
            Tray::Written("roll-1".to_owned()),
        ] {
            assert_eq!(Tray::read(&tray.word()), Some(tray));
        }
    }
}
