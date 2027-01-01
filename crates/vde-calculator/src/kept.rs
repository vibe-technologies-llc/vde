use std::{
    fmt::Write as _,
    fs::{self, DirBuilder, OpenOptions},
    io::{self, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
    process,
};

use vde_sums::{Angles, Ways, Word};
use vde_toolkit::config;

use crate::{
    error::{Error, Result},
    programmer::{self, Base},
    sheet::{Book, Reading, Sum, Written},
    units::CATEGORIES,
};

const FIRST_LINE: &str = "vde-calculator\t1";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choices {
    pub angles: Angles,
    pub is_scientific: bool,
    pub has_keys: bool,
    pub word: Word,
    pub base: Base,
    pub category: usize,
    pub pairs: [(usize, usize); CATEGORIES.len()],
    pub amount: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Kept {
    pub choices: Choices,
    pub sheet: Book,
    pub program: Book,
}

impl Default for Choices {
    fn default() -> Self {
        Self {
            angles: Angles::Degrees,
            is_scientific: false,
            has_keys: true,
            word: Word {
                bits: 16,
                is_signed: false,
            },
            base: Base::default(),
            category: 0,
            pairs: CATEGORIES.map(|category| category.usual),
            amount: "1".to_owned(),
        }
    }
}

impl Kept {
    pub fn written(&self) -> String {
        let choices = &self.choices;
        let (science, keys) = (
            open_or_shut(choices.is_scientific),
            open_or_shut(choices.has_keys),
        );
        let category = CATEGORIES
            .get(choices.category)
            .map_or("", |found| found.id);

        let mut written = format!(
            "{FIRST_LINE}\nangles\t{}\nscience\t{science}\nkeys\t{keys}\nword\t{}\nbase\t{}\ncategory\t{category}\n\
             amount\t{}\n",
            angles_written(choices.angles),
            word_written(choices.word),
            choices.base.short(),
            on_one_line(&choices.amount),
        );

        for (category, (from, to)) in CATEGORIES.iter().zip(choices.pairs) {
            if let (Some(from), Some(to)) = (category.units.get(from), category.units.get(to)) {
                let _ = writeln!(written, "pair\t{}\t{}\t{}", category.id, from.name, to.name);
            }
        }

        for (name, book) in [("sheet", &self.sheet), ("program", &self.program)] {
            let _ = writeln!(written, "cleared\t{name}\t{}", book.cleared);

            for sum in &book.sums {
                let how = match sum.written {
                    Written::Plain(angles) => angles_written(angles).to_owned(),
                    Written::Word(word) => word_written(word),
                };

                let _ = writeln!(
                    written,
                    "sum\t{name}\t{}\t{how}\t{}",
                    sum.at,
                    on_one_line(&sum.typed)
                );
            }
        }

        written
    }

    pub fn read(text: &str) -> std::result::Result<Self, usize> {
        let mut lines = text.split_inclusive('\n').zip(1_usize..);
        let mut kept = Self::default();

        if lines.next().map(|(line, _)| line.strip_suffix('\n')) != Some(Some(FIRST_LINE)) {
            return Err(1);
        }

        for (line, number) in lines {
            let line = line.strip_suffix('\n').ok_or(number)?;

            kept.take(line).ok_or(number)?;
        }

        for book in [&mut kept.sheet, &mut kept.program] {
            book.cleared = book.cleared.min(book.sums.len());
            book.keep_no_more_than_the_most();
        }

        Ok(kept)
    }

    pub fn reckon(&mut self, ways_of: impl Fn(Written) -> Ways) {
        for sum in self.sheet.sums.iter_mut().chain(&mut self.program.sums) {
            sum.answer = Reading::of(&sum.typed, &ways_of(sum.written))
                .answer()
                .cloned();
        }
    }

    fn take(&mut self, line: &str) -> Option<()> {
        let (name, rest) = line.split_once('\t')?;
        let choices = &mut self.choices;

        match name {
            "angles" => choices.angles = angles_read(rest)?,

            "science" => choices.is_scientific = is_open(rest)?,
            "keys" => choices.has_keys = is_open(rest)?,

            "word" => choices.word = word_read(rest)?,
            "base" => choices.base = Base::ALL.into_iter().find(|base| base.short() == rest)?,

            "category" => {
                choices.category = CATEGORIES.iter().position(|found| found.id == rest)?;
            }

            "amount" => rest.clone_into(&mut choices.amount),

            "pair" => {
                let mut parts = rest.split('\t');

                let id = parts.next()?;
                let place = CATEGORIES.iter().position(|found| found.id == id)?;
                let category = &CATEGORIES[place];

                let from = category.place_of(parts.next()?)?;
                let to = category.place_of(parts.next()?)?;

                choices.pairs[place] = (from, to);
            }

            "cleared" => {
                let (book, cleared) = rest.split_once('\t')?;

                self.book(book)?.cleared = cleared.parse().ok()?;
            }

            "sum" => {
                let mut parts = rest.splitn(4, '\t');

                let book = parts.next()?;
                let at = parts.next()?.parse().ok()?;
                let how = parts.next()?;
                let typed = parts.next()?.to_owned();

                let written = match book {
                    "program" => Written::Word(word_read(how)?),
                    _ => Written::Plain(angles_read(how)?),
                };

                self.book(book)?.sums.push(Sum {
                    typed,
                    at,
                    written,
                    answer: None,
                });
            }

            _ => return None,
        }

        Some(())
    }

    fn book(&mut self, name: &str) -> Option<&mut Book> {
        match name {
            "sheet" => Some(&mut self.sheet),
            "program" => Some(&mut self.program),
            _ => None,
        }
    }
}

pub fn place() -> Option<PathBuf> {
    config::state_file("vde/calculator")
}

pub fn load(path: &Path) -> Result<Kept> {
    let damaged = |line| Error::Damaged {
        path: path.to_path_buf(),
        line,
    };

    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Kept::default()),
        Err(error) if error.kind() == io::ErrorKind::InvalidData => return Err(damaged(1)),

        Err(source) => {
            return Err(Error::Unread {
                path: path.to_path_buf(),
                source,
            });
        }
    };

    Kept::read(&text).map_err(damaged)
}

pub fn put_aside(path: &Path) -> Result<()> {
    fs::rename(path, path.with_added_extension("damaged")).map_err(|source| Error::NotKept {
        path: path.to_path_buf(),
        source,
    })
}

pub fn save(path: &Path, text: &str) -> Result<()> {
    const ONLY_THE_OWNER: u32 = 0o600;
    const ONLY_THEIR_FOLDER: u32 = 0o700;

    let beside = path.with_added_extension(format!("{}.new", process::id()));
    let written = || {
        if let Some(folder) = path.parent() {
            DirBuilder::new()
                .recursive(true)
                .mode(ONLY_THEIR_FOLDER)
                .create(folder)?;
        }

        let mut file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(ONLY_THE_OWNER)
            .open(&beside)?;

        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        fs::rename(&beside, path)
    };

    written().map_err(|source| {
        let _ = fs::remove_file(&beside);

        Error::NotKept {
            path: path.to_path_buf(),
            source,
        }
    })
}

fn on_one_line(text: &str) -> String {
    text.chars()
        .map(|letter| if letter.is_control() { ' ' } else { letter })
        .collect()
}

const fn open_or_shut(is_open: bool) -> &'static str {
    if is_open { "open" } else { "shut" }
}

fn is_open(written: &str) -> Option<bool> {
    match written {
        "open" => Some(true),
        "shut" => Some(false),
        _ => None,
    }
}

const fn angles_written(angles: Angles) -> &'static str {
    match angles {
        Angles::Degrees => "deg",
        Angles::Radians => "rad",
    }
}

fn angles_read(written: &str) -> Option<Angles> {
    [Angles::Degrees, Angles::Radians]
        .into_iter()
        .find(|angles| angles_written(*angles) == written)
}

fn word_written(word: Word) -> String {
    let sign = if word.is_signed { 's' } else { 'u' };

    format!("{}{sign}", word.bits)
}

fn word_read(written: &str) -> Option<Word> {
    let (bits, sign) = written.split_at_checked(written.len().checked_sub(1)?)?;
    let bits = bits.parse().ok()?;
    let is_signed = match sign {
        "s" => true,
        "u" => false,
        _ => return None,
    };

    programmer::SIZES
        .contains(&bits)
        .then_some(Word { bits, is_signed })
}

#[cfg(test)]
mod tests {
    use std::{fs, os::unix::fs::PermissionsExt};

    use vde_sums::{Angles, Ways, Word};

    use super::{Choices, Kept, load, save};
    use crate::{
        error::Error,
        programmer::Base,
        sheet::{Book, Sum, Written},
    };

    fn sum(typed: &str, written: Written) -> Sum {
        Sum {
            typed: typed.to_owned(),
            at: 1_700_000_000,
            written,
            answer: None,
        }
    }

    fn kept() -> Kept {
        let word = Word {
            bits: 32,
            is_signed: true,
        };

        Kept {
            choices: Choices {
                angles: Angles::Radians,
                is_scientific: true,
                has_keys: false,
                word,
                base: Base::Binary,
                category: 3,
                amount: "2 * 3".to_owned(),
                ..Choices::default()
            },
            sheet: Book {
                sums: vec![
                    sum("2 + 2", Written::Plain(Angles::Degrees)),
                    sum("sin pi", Written::Plain(Angles::Radians)),
                ],
                cleared: 1,
                ..Book::default()
            },
            program: Book {
                sums: vec![sum("1 << 3", Written::Word(word))],
                ..Book::default()
            },
        }
    }

    #[test]
    fn what_is_kept_is_read_back_as_it_was() {
        assert_eq!(Kept::read(&kept().written()), Ok(kept()));
    }

    #[test]
    fn a_damaged_file_says_at_which_line() {
        assert_eq!(Kept::read("something else\n"), Err(1));
        assert_eq!(Kept::read("vde-calculator\t1\nangles\tgon\n"), Err(2));
        assert_eq!(Kept::read("vde-calculator\t1\nangles\tdeg"), Err(2));
    }

    #[test]
    fn a_line_break_in_a_sum_does_not_damage_the_file() {
        let mut kept = kept();

        kept.sheet.sums[0].typed = "2 +\n2".to_owned();

        let read = Kept::read(&kept.written()).expect("a file that reads");

        assert_eq!(read.sheet.sums[0].typed, "2 + 2");
    }

    #[test]
    fn the_answers_are_reckoned_as_each_sum_was_written() {
        let mut kept = kept();

        kept.reckon(|written| match written {
            Written::Plain(angles) => Ways {
                angles,
                ..Ways::USUAL
            },
            Written::Word(word) => Ways {
                word: Some(word),
                ..Ways::USUAL
            },
        });

        let shown = |sum: &Sum| sum.answer.as_ref().map(|answer| answer.shown.clone());

        assert_eq!(shown(&kept.sheet.sums[0]).as_deref(), Some("4"));
        assert_eq!(shown(&kept.sheet.sums[1]).as_deref(), Some("0"));
        assert_eq!(shown(&kept.program.sums[0]).as_deref(), Some("8"));
    }

    #[test]
    fn the_file_is_written_whole_and_for_its_owner_alone() {
        let folder = std::env::temp_dir().join(format!("vde-calculator-{}", std::process::id()));
        let path = folder.join("deeper/calculator");

        save(&path, &kept().written()).expect("a file that is written");

        let mode = fs::metadata(&path).expect("a file").permissions().mode();

        assert_eq!(mode & 0o777, 0o600);
        assert_eq!(load(&path).expect("a file that is read"), kept());
        assert_eq!(
            fs::read_dir(folder.join("deeper"))
                .expect("a folder")
                .count(),
            1
        );

        fs::write(&path, "nonsense").expect("a file that is damaged");

        assert!(matches!(load(&path), Err(Error::Damaged { line: 1, .. })));

        fs::remove_dir_all(folder).expect("a folder that goes");
    }
}
