use std::path::Path;

use crate::{
    choices::{Choices, Colour, Paper, Quality, Sides, Tray, Worded, choice, each_once, offered},
    client::Printing,
    error::Error,
    ipp::{Attribute, Group, Named, Operation, Value},
    limits,
    own::Own,
};

pub(crate) const IS_A_CLASS: i32 = 0x1;
pub(crate) const COLLECTION: &str = "media-col";
const IS_THE_DEFAULT: i32 = 0x2_0000;

const ASKED: [&str; 31] = [
    "auth-info-required",
    "device-uri",
    "marker-colors",
    "marker-high-levels",
    "marker-levels",
    "marker-low-levels",
    "marker-names",
    "marker-types",
    "media-col-default",
    "media-default",
    "media-ready",
    "media-source-supported",
    "media-supported",
    "print-color-mode-default",
    "print-color-mode-supported",
    "print-quality-default",
    "print-quality-supported",
    "printer-info",
    "printer-is-accepting-jobs",
    "printer-is-shared",
    "printer-is-temporary",
    "printer-location",
    "printer-make-and-model",
    "printer-name",
    "printer-state",
    "printer-state-message",
    "printer-state-reasons",
    "printer-type",
    "queued-job-count",
    "sides-default",
    "sides-supported",
];

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Activity {
    Ready,
    Printing,
    Stopped,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Note,
    Warning,
    Error,
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub enum Cause {
    PaperLow,
    PaperOut,
    PaperJam,
    CoverOpen,
    InkLow,
    InkOut,
    NotReached,
    Paused,
    SignInNeeded,
    Written(String),
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct Trouble {
    pub cause: Cause,
    pub severity: Severity,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Stuff {
    Ink,
    Toner,
    Waste,
    Other,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Level {
    Unknown,
    SomeLeft,
    Percent(u8),
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct Rgb {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Supply {
    pub name: Option<String>,
    pub stuff: Stuff,
    pub colours: Vec<Rgb>,
    pub level: Level,
    pub wants_care: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Printer {
    pub name: String,
    pub called: String,
    pub place: Option<String>,
    pub model: Option<String>,
    pub address: Option<String>,
    pub activity: Activity,
    pub troubles: Vec<Trouble>,
    pub said: Option<String>,
    pub takes_jobs: bool,
    pub is_shared: bool,
    pub is_several: bool,
    pub goes_away_unused: bool,
    pub is_default: bool,
    pub is_default_of_everyone: bool,
    pub jobs_waiting: u32,
    pub supplies: Vec<Supply>,
    pub choices: Choices,
}

pub(crate) struct Kept {
    pub(crate) mine: Own,
    pub(crate) of_everyone: Own,
}

pub(crate) fn is_a_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= limits::PRINTER_NAME
        && !name.chars().any(|letter| {
            letter.is_whitespace()
                || letter.is_control()
                || matches!(letter, '/' | '\\' | '?' | '\'' | '"' | '#')
        })
}

impl Trouble {
    fn read(reason: &str) -> Option<Self> {
        let (word, severity) = [
            ("-report", Severity::Note),
            ("-warning", Severity::Warning),
            ("-error", Severity::Error),
        ]
        .into_iter()
        .find_map(|(ending, severity)| Some((reason.strip_suffix(ending)?, severity)))
        .unwrap_or((reason, Severity::Error));

        let is_of_cups_itself = word.starts_with("cups-waiting-for")
            || word.starts_with("cups-remote")
            || (word.starts_with("cups-") && severity == Severity::Note);

        let cause = match word {
            "" | "none" => return None,
            _ if is_of_cups_itself => return None,
            "media-low" => Cause::PaperLow,
            "media-empty" | "media-needed" | "input-tray-missing" => Cause::PaperOut,
            "media-jam" => Cause::PaperJam,
            "cover-open" | "door-open" | "interlock-open" => Cause::CoverOpen,
            "marker-supply-low" | "toner-low" => Cause::InkLow,
            "marker-supply-empty" | "toner-empty" => Cause::InkOut,
            "offline" | "shutdown" | "timed-out" | "connecting-to-device" => Cause::NotReached,
            "paused" | "moving-to-paused" => Cause::Paused,
            _ => Cause::Written(word.to_owned()),
        };
        let severity = if word == "connecting-to-device" {
            Severity::Note
        } else {
            severity
        };

        Some(Self { cause, severity })
    }

    fn all(printer: &[Attribute]) -> Vec<Self> {
        let needs_signing_in = printer
            .texts("auth-info-required")
            .iter()
            .any(|word| word != "none");

        let mut all: Vec<Self> = Vec::new();
        let told = printer
            .texts("printer-state-reasons")
            .iter()
            .filter_map(|reason| Self::read(reason))
            .chain(needs_signing_in.then_some(Self {
                cause: Cause::SignInNeeded,
                severity: Severity::Note,
            }))
            .collect::<Vec<_>>();

        for trouble in told {
            match all.iter_mut().find(|known| known.cause == trouble.cause) {
                Some(known) => known.severity = known.severity.max(trouble.severity),
                None => all.push(trouble),
            }
        }

        all.sort_by_key(|trouble| std::cmp::Reverse(trouble.severity));
        all
    }
}

impl Rgb {
    fn all(words: &str) -> Vec<Self> {
        words
            .split('#')
            .filter(|digits| digits.len() == 6)
            .filter_map(|digits| u32::from_str_radix(digits, 16).ok())
            .map(|number| {
                let [_, red, green, blue] = number.to_be_bytes();

                Self { red, green, blue }
            })
            .take(limits::COLOURS_OF_ONE)
            .collect()
    }
}

impl Stuff {
    fn read(word: &str) -> Self {
        if word.starts_with("waste") {
            Self::Waste
        } else if word.starts_with("toner") {
            Self::Toner
        } else if word.starts_with("ink") {
            Self::Ink
        } else {
            Self::Other
        }
    }
}

impl Supply {
    fn all(printer: &[Attribute]) -> Vec<Self> {
        let names = printer.values("marker-names");
        let kinds = printer.values("marker-types");
        let colours = printer.values("marker-colors");

        let levels = printer.integers("marker-levels");
        let low = printer.integers("marker-low-levels");
        let high = printer.integers("marker-high-levels");

        let text = |all: &[Value], at: usize| {
            all.get(at)
                .and_then(Value::text)
                .filter(|words| !words.is_empty())
                .map(str::to_owned)
        };
        let number = |all: &[Option<i32>], at: usize| {
            all.get(at)
                .copied()
                .flatten()
                .filter(|number| (1..100).contains(number))
        };

        (0..names.len().max(levels.len()).min(limits::SUPPLIES))
            .map(|at| {
                let stuff = text(kinds, at).map_or(Stuff::Other, |word| Stuff::read(&word));
                let level = match levels.get(at).copied().flatten() {
                    Some(percent @ 0..=100) => Level::Percent(percent as u8),
                    Some(-3) => Level::SomeLeft,
                    _ => Level::Unknown,
                };

                let wants_care = match (level, stuff) {
                    (Level::Percent(level), Stuff::Waste) => {
                        number(&high, at).is_some_and(|high| i32::from(level) >= high)
                            || level == 100
                    }

                    (Level::Percent(level), _) => {
                        number(&low, at).is_some_and(|low| i32::from(level) <= low) || level == 0
                    }

                    _ => false,
                };

                Self {
                    name: text(names, at),
                    stuff,
                    colours: text(colours, at)
                        .map(|words| Rgb::all(&words))
                        .unwrap_or_default(),
                    level,
                    wants_care,
                }
            })
            .collect()
    }
}

pub(crate) fn pieces(own: &Own, printer: &str) -> Vec<String> {
    own.option(printer, Paper::WORD)
        .map(|all| all.split(',').map(|one| one.trim().to_owned()).collect())
        .unwrap_or_default()
}

fn option_of(own: &Own, printer: &str, names: &[&str]) -> Option<String> {
    names.iter().find_map(|name| own.option(printer, name))
}

struct Words {
    paper: Option<String>,
    sides: Option<String>,
    colour: Option<String>,
    quality: Option<String>,
    tray: Option<String>,
}

impl Words {
    fn kept(own: &Own, printer: &str, papers: &[Paper], trays: &[Tray]) -> Self {
        let media = pieces(own, printer);

        let paper = media.iter().find(|word| {
            papers.iter().any(|paper| paper.is_called(word)) || Paper::read(word).is_some()
        });
        let tray = media
            .iter()
            .find(|word| trays.iter().any(|tray| tray.is_called(word)));

        let of_the_collection = own
            .members(printer, COLLECTION)
            .into_iter()
            .find(|(name, _)| name == Tray::WORD)
            .map(|(_, value)| value);

        Self {
            paper: paper
                .cloned()
                .or_else(|| option_of(own, printer, &["PageSize", "PageRegion"])),
            sides: option_of(own, printer, &[Sides::WORD, "Duplex"]),
            colour: option_of(own, printer, &[Colour::WORD, "ColorModel"]),
            quality: option_of(own, printer, &[Quality::WORD, "cupsPrintQuality"]),
            tray: of_the_collection
                .or_else(|| tray.cloned())
                .or_else(|| option_of(own, printer, &["InputSlot"])),
        }
    }

    fn of_the_service(printer: &[Attribute]) -> Self {
        let tray = match printer.values("media-col-default").first() {
            Some(Value::Collection(members)) => members.as_slice().text(Tray::WORD),
            _ => None,
        };

        Self {
            paper: printer.text("media-default"),
            sides: printer.text("sides-default"),
            colour: printer.text("print-color-mode-default"),
            quality: printer
                .integer("print-quality-default")
                .map(|number| number.to_string()),
            tray,
        }
    }

    fn or(self, other: Self) -> Self {
        Self {
            paper: self.paper.or(other.paper),
            sides: self.sides.or(other.sides),
            colour: self.colour.or(other.colour),
            quality: self.quality.or(other.quality),
            tray: self.tray.or(other.tray),
        }
    }
}

impl Choices {
    pub(crate) fn read(printer: &[Attribute], name: &str, kept: &Kept) -> Self {
        let papers: Vec<Paper> = offered(printer, "media-supported");
        let trays: Vec<Tray> = offered(printer, "media-source-supported");
        let qualities = each_once(
            printer
                .integers("print-quality-supported")
                .into_iter()
                .flatten()
                .filter_map(|number| Quality::read(&number.to_string())),
        );

        let mine = Words::kept(&kept.mine, name, &papers, &trays);
        let of_everyone = Words::kept(&kept.of_everyone, name, &papers, &trays)
            .or(Words::of_the_service(printer));

        Self {
            paper: choice(papers, of_everyone.paper.as_deref(), mine.paper.as_deref()),
            paper_loaded: offered(printer, "media-ready"),
            sides: choice(
                offered(printer, "sides-supported"),
                of_everyone.sides.as_deref(),
                mine.sides.as_deref(),
            ),
            colour: choice(
                offered(printer, "print-color-mode-supported"),
                of_everyone.colour.as_deref(),
                mine.colour.as_deref(),
            ),
            quality: choice(
                qualities,
                of_everyone.quality.as_deref(),
                mine.quality.as_deref(),
            ),
            tray: choice(trays, of_everyone.tray.as_deref(), mine.tray.as_deref()),
        }
    }
}

impl Printer {
    fn read(printer: &[Attribute], kept: &Kept) -> Option<Self> {
        let name = printer
            .text("printer-name")
            .filter(|name| is_a_name(name))?;
        let kind = printer.integer("printer-type").unwrap_or_default();

        Some(Self {
            called: printer.text("printer-info").unwrap_or_else(|| name.clone()),
            place: printer.text("printer-location"),
            model: printer.text("printer-make-and-model"),
            address: printer.text("device-uri"),
            activity: match printer.integer("printer-state") {
                Some(4) => Activity::Printing,
                Some(5) => Activity::Stopped,
                _ => Activity::Ready,
            },
            troubles: Trouble::all(printer),
            said: printer.text("printer-state-message"),
            takes_jobs: printer.is_so("printer-is-accepting-jobs").unwrap_or(true),
            is_shared: printer.is_so("printer-is-shared").unwrap_or(false),
            is_several: kind & IS_A_CLASS != 0,
            goes_away_unused: printer.is_so("printer-is-temporary").unwrap_or(false),
            is_default: false,
            is_default_of_everyone: kind & IS_THE_DEFAULT != 0,
            jobs_waiting: printer.count("queued-job-count").unwrap_or_default(),
            supplies: Supply::all(printer),
            choices: Choices::read(printer, &name, kept),
            name,
        })
    }
}

fn mark_the_default(all: &mut [Printer], kept: &Kept) {
    let named = |own: &Own, all: &[Printer]| {
        let name = own.default_printer()?;

        all.iter()
            .position(|printer| printer.name.eq_ignore_ascii_case(&name))
    };

    let of_everyone = named(&kept.of_everyone, all).or_else(|| {
        all.iter()
            .position(|printer| printer.is_default_of_everyone)
    });
    let mine = named(&kept.mine, all).or(of_everyone);

    for (at, printer) in all.iter_mut().enumerate() {
        printer.is_default_of_everyone = of_everyone == Some(at);
        printer.is_default = mine == Some(at);
    }
}

impl Printing {
    pub(crate) fn kept(&self) -> Kept {
        let read = |path: &Path| Own::at(path).unwrap_or_default();

        Kept {
            mine: self
                .place
                .own_options
                .as_deref()
                .map(read)
                .unwrap_or_default(),
            of_everyone: read(&self.place.options_of_everyone),
        }
    }

    pub fn printers(&self) -> Result<Vec<Printer>, Error> {
        match self.every_printer() {
            Err(error) if error.tells_of_an_absent_service() => Ok(Vec::new()),
            told => told,
        }
    }

    pub fn printer(&self, name: &str) -> Result<Printer, Error> {
        self.every_printer()?
            .into_iter()
            .find(|printer| printer.name == name)
            .ok_or_else(|| Error::NoSuchPrinter {
                name: name.to_owned(),
            })
    }

    fn every_printer(&self) -> Result<Vec<Printer>, Error> {
        let kept = self.kept();
        let request = self
            .request(Operation::GetPrinters, None)
            .asking_for(&ASKED);

        let answer = self.ask_for_many(request)?;
        let mut all: Vec<Printer> = answer
            .iter()
            .flat_map(|answer| answer.each(Group::Printer))
            .filter_map(|printer| Printer::read(printer, &kept))
            .collect();

        mark_the_default(&mut all, &kept);

        Ok(all)
    }
}

#[cfg(test)]
mod tests {
    use super::is_a_name;

    #[test]
    fn a_name_of_a_printer_has_neither_gaps_nor_marks_of_an_address() {
        assert!(is_a_name("Study_Printer-2"));
        assert!(is_a_name("Biuro_Łódź"));

        for name in ["", "a b", "a/b", "a#b", "a?b", "a\"b", "a\nb", "a'b"] {
            assert!(!is_a_name(name), "{name:?}");
        }

        assert!(!is_a_name(&"a".repeat(128)));
    }
}
