use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    sync::Arc,
};

use vde_core::{Key, KeyEvent, Modifiers, Secret};
use vde_work::{Error as WorkError, Format, How, Level, Skips, Weighed, checked_name, name_of};

use crate::{
    counting::{Counting, Stop},
    remembered::Remembered,
    words,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Part {
    #[default]
    Archive,
    Password,
    Files,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PartSize {
    #[default]
    Whole,
    Email,
    Hundred,
    Cd,
    Fat,
}

#[derive(Clone, Debug)]
pub enum Said {
    Turned(Part),
    Named(String),
    As(Format),
    Squeezed(Level),
    Into(PathBuf),
    ChoosesAnotherFolder,
    Locks,
    Typed(Secret),
    Again(Secret),
    Shows,
    HidesNames,
    SkipsHidden,
    Skips(usize),
    Adds,
    Adding(String),
    Added,
    Splits(PartSize),
    BinsTheOriginals,
    Knows(Arc<Remembered>, Vec<PathBuf>),
    Counted(u64, Arc<Weighed>),
    Starts,
    Closes,
}

#[derive(Debug)]
pub enum Then {
    Stays,
    Closes,
    ChoosesAFolder,
    Counts,
    Starts(Order),
}

#[derive(Debug)]
pub struct Order {
    pub paths: Vec<PathBuf>,
    pub into: PathBuf,
    pub name: OsString,
    pub how: How,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Trouble {
    NoName,
    NameNotAllowed,
    NameTooLong,
    NotRepeated,
    Differs,
    NothingLeft,
    NothingAdded,
    NoPassword,
}

#[derive(Debug)]
pub struct Compress {
    pub(crate) sources: Vec<PathBuf>,
    pub(crate) name: String,
    pub(crate) selects: usize,
    is_named: bool,
    is_placed: bool,
    pub(crate) is_to_be_locked: bool,
    pub(crate) part: Part,
    pub(crate) format: Format,
    level: Level,
    pub(crate) into: PathBuf,
    pub(crate) places: Vec<PathBuf>,
    pub(crate) password: Secret,
    pub(crate) again: Secret,
    pub(crate) is_hidden: bool,
    hides_names: bool,
    pub(crate) skips: Skips,
    pub(crate) adding: Option<String>,
    pub(crate) size: PartSize,
    pub(crate) bins_the_originals: bool,
    pub(crate) counted: Option<Arc<Weighed>>,
    number: u64,
    stop: Option<Stop>,
}

impl Part {
    pub(crate) const ALL: [Self; 3] = [Self::Archive, Self::Password, Self::Files];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Archive => words::part_archive(),
            Self::Password => words::part_password(),
            Self::Files => words::part_files(),
        }
    }

    fn beside(self, by: usize) -> Self {
        let at = Self::ALL
            .iter()
            .position(|part| *part == self)
            .unwrap_or_default();

        Self::ALL[(at + by) % Self::ALL.len()]
    }
}

impl PartSize {
    pub(crate) const ALL: [Self; 5] =
        [Self::Whole, Self::Email, Self::Hundred, Self::Cd, Self::Fat];

    pub const fn bytes(self) -> Option<u64> {
        match self {
            Self::Whole => None,
            Self::Email => Some(25_000_000),
            Self::Hundred => Some(100_000_000),
            Self::Cd => Some(700_000_000),
            Self::Fat => Some(4_000_000_000),
        }
    }
}

impl Compress {
    pub fn of(sources: Vec<PathBuf>, into: PathBuf, name: String) -> Self {
        let remembered = Remembered::now();

        Self {
            sources,
            selects: name.len(),
            name,
            is_named: false,
            is_placed: false,
            is_to_be_locked: false,
            part: Part::default(),
            format: remembered.format(),
            level: remembered.level(),
            places: vec![into.clone()],
            into,
            password: Secret::default(),
            again: Secret::default(),
            is_hidden: true,
            hides_names: true,
            skips: Skips::default(),
            adding: None,
            size: PartSize::default(),
            bins_the_originals: false,
            counted: None,
            number: 0,
            stop: None,
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub const fn format(&self) -> Format {
        self.format
    }

    pub fn folder(&self) -> &Path {
        &self.into
    }

    pub fn whole_name(&self) -> String {
        self.file_name()
    }

    pub fn sources(&self) -> &[PathBuf] {
        &self.sources
    }

    pub fn takes(&mut self, paths: Vec<PathBuf>, is_one_file: bool) {
        let is_first = self.sources.is_empty();

        for path in paths {
            if !self.sources.contains(&path) {
                self.sources.push(path);
            }
        }

        let Some(folder) = self.sources.first().and_then(|path| path.parent()) else {
            return;
        };

        if is_first && !self.is_placed {
            self.into = folder.to_path_buf();

            if !self.places.contains(&self.into) {
                self.places.insert(0, self.into.clone());
            }
        }

        if !self.is_named {
            self.name = name_for(&self.sources, folder, is_first && is_one_file);
            self.selects = self.name.len();
        }
    }

    pub fn leaves(&mut self, paths: &[PathBuf]) {
        self.sources.retain(|source| !paths.contains(source));
    }

    pub fn hears(&mut self, said: Said) -> Then {
        match said {
            Said::Turned(part) => {
                self.part = part;
                self.adding = None;
            }

            Said::Named(name) => {
                self.name = name;
                self.is_named = true;
            }

            Said::As(format) => self.format = format,
            Said::Squeezed(level) => self.level = level,

            Said::Into(into) => {
                if !self.places.contains(&into) {
                    self.places.push(into.clone());
                }

                self.into = into;
                self.is_placed = true;
            }

            Said::ChoosesAnotherFolder => return Then::ChoosesAFolder,

            Said::Locks => {
                self.is_to_be_locked = !self.is_to_be_locked;
                self.password = Secret::default();
                self.again = Secret::default();
            }

            Said::Typed(password) => self.password = password,
            Said::Again(again) => self.again = again,
            Said::Shows => self.is_hidden = !self.is_hidden,
            Said::HidesNames => self.hides_names = !self.hides_names,

            Said::SkipsHidden => {
                self.skips.hidden = !self.skips.hidden;
                return Then::Counts;
            }

            Said::Skips(place) => {
                if place < self.skips.named.len() {
                    self.skips.named.remove(place);
                }

                return Then::Counts;
            }

            Said::Adds => self.adding = Some(String::new()),

            Said::Adding(text) => {
                if let Some(adding) = &mut self.adding {
                    *adding = text;
                }
            }

            Said::Added => return self.adds(),
            Said::Splits(size) => self.size = size,
            Said::BinsTheOriginals => self.bins_the_originals = !self.bins_the_originals,

            Said::Knows(remembered, places) => {
                if remembered.is_read_late() {
                    self.format = remembered.format();
                    self.level = remembered.level();
                }

                for place in places {
                    if !self.places.contains(&place) {
                        self.places.push(place);
                    }
                }
            }

            Said::Counted(number, counted) => {
                if number == self.number {
                    self.counted = Some(counted);
                }
            }

            Said::Starts => return self.starts(),
            Said::Closes => return Then::Closes,
        }

        Then::Stays
    }

    pub fn typed(&self, event: &KeyEvent) -> Option<Said> {
        let held = event.modifiers.without_locks();

        match event.key {
            Key::Escape if held.is_empty() && self.adding.is_some() => {
                Some(Said::Turned(self.part))
            }

            Key::PageDown if held == Modifiers::CONTROL => Some(Said::Turned(self.part.beside(1))),

            Key::PageUp if held == Modifiers::CONTROL => {
                Some(Said::Turned(self.part.beside(Part::ALL.len() - 1)))
            }

            Key::Enter if held == Modifiers::CONTROL => Some(Said::Starts),
            _ => None,
        }
    }

    pub fn typed_in_the_pane(&self, event: &KeyEvent) -> Option<Said> {
        self.typed(event)
            .filter(|said| matches!(said, Said::Starts) || self.adding.is_some())
    }

    pub fn keeps_its_choices(&self) {
        Remembered::of(self.format, self.level().unwrap_or_default()).keeps();
    }

    pub(crate) fn counting(&mut self) -> Counting {
        let stop = Stop::default();

        self.number += 1;

        if let Some(before) = self.stop.replace(stop.clone()) {
            before.stops();
        }

        Counting {
            number: self.number,
            sources: self.sources.clone(),
            skips: self.skips.clone(),
            stop,
        }
    }

    pub(crate) fn level(&self) -> Option<Level> {
        let levels = self.format.levels();

        if levels.contains(&self.level) {
            Some(self.level)
        } else if levels.contains(&Level::Normal) {
            Some(Level::Normal)
        } else {
            levels.first().copied()
        }
    }

    pub(crate) fn is_locked(&self) -> bool {
        self.format.supports_password() && !self.password.is_empty()
    }

    pub(crate) fn hides_names(&self) -> bool {
        self.format.hides_names() && self.hides_names
    }

    pub(crate) fn trouble(&self) -> Option<Trouble> {
        const LONGEST_NUMBER: &str = ".001";

        let file_name = self.file_name();
        let longest = match self.size {
            PartSize::Whole => file_name,
            _ => format!("{file_name}{LONGEST_NUMBER}"),
        };

        if self.sources.is_empty() {
            return Some(Trouble::NothingAdded);
        }

        if self.name.trim().is_empty() {
            return Some(Trouble::NoName);
        }

        for name in [&self.name, &longest] {
            match checked_name(name.as_ref()) {
                Ok(()) => {}
                Err(WorkError::TooLong { .. }) => return Some(Trouble::NameTooLong),
                Err(_) => return Some(Trouble::NameNotAllowed),
            }
        }

        if self.is_to_be_locked && self.format.supports_password() && !self.is_locked() {
            return Some(Trouble::NoPassword);
        }

        if self.is_locked() && self.again.is_empty() {
            return Some(Trouble::NotRepeated);
        }

        if self.is_locked() && self.again.reveal() != self.password.reveal() {
            return Some(Trouble::Differs);
        }

        self.counted
            .as_ref()
            .is_some_and(|counted| counted.files > 0 && counted.kept_files == 0)
            .then_some(Trouble::NothingLeft)
    }

    pub(crate) fn file_name(&self) -> String {
        format!("{}{}", self.name, self.format.ending())
    }

    fn adds(&mut self) -> Then {
        let pattern = self.adding.take().unwrap_or_default().trim().to_owned();

        if pattern.is_empty() || self.skips.named.contains(&pattern) {
            return Then::Stays;
        }

        self.skips.named.push(pattern);
        Then::Counts
    }

    fn starts(&mut self) -> Then {
        let is_added = matches!(self.adds(), Then::Counts);

        if self.trouble().is_some() {
            return if is_added { Then::Counts } else { Then::Stays };
        }

        let password = self.password.clone();
        let level = self.level().unwrap_or_default();

        Then::Starts(Order {
            paths: self.sources.clone(),
            into: self.into.clone(),
            name: self.file_name().into(),
            how: How {
                format: self.format,
                level,
                password: Some(password)
                    .filter(|password| self.format.supports_password() && !password.is_empty()),
                hides_names: self.hides_names(),
                skips: self.skips.clone(),
                largest_part: self.size.bytes(),
                bins_the_originals: self.bins_the_originals,
            },
        })
    }
}

impl Drop for Compress {
    fn drop(&mut self) {
        if let Some(stop) = &self.stop {
            stop.stops();
        }
    }
}

pub fn name_for(sources: &[PathBuf], into: &Path, is_one_file: bool) -> String {
    match sources {
        [path] if is_one_file => {
            let whole = path.file_name().unwrap_or_default();
            let stem = Path::new(whole).file_stem().unwrap_or(whole);

            stem.to_string_lossy().into_owned()
        }

        [path] => name_of(path),

        _ => into.file_name().map_or_else(
            || words::default_name().to_owned(),
            |name| name.to_string_lossy().into_owned(),
        ),
    }
}
