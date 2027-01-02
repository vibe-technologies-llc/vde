use std::ops::Range;

use vde_emoji::{Book, Group, Item, Lately, Set, Takes};

use crate::words;

pub const COLUMNS: usize = 8;
pub const LATELY: usize = COLUMNS;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Recent,
    Emoji(Group),
    Symbols,
    Letters,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cell {
    pub text: String,
    pub plain: &'static str,
    pub name: &'static str,
    pub capital: Option<&'static str>,
    pub takes: Takes,
    pub is_an_emoji: bool,
    pub column: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    Heading(String),
    Lately(Range<usize>),
    Cells(Range<usize>),
    Letters(Option<char>, Range<usize>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub line: Line,
    pub top: f32,
    pub tall: f32,
}

#[derive(Clone, Debug, Default)]
pub struct Shown {
    pub cells: Vec<Cell>,
    pub lines: Vec<Placed>,
    pub tabs: Vec<(Tab, f32)>,
    pub tall: f32,
}

impl Tab {
    pub const ALL: [Self; 12] = [
        Self::Recent,
        Self::Emoji(Group::Smileys),
        Self::Emoji(Group::People),
        Self::Emoji(Group::Animals),
        Self::Emoji(Group::Food),
        Self::Emoji(Group::Travel),
        Self::Emoji(Group::Activities),
        Self::Emoji(Group::Objects),
        Self::Emoji(Group::Symbols),
        Self::Emoji(Group::Flags),
        Self::Symbols,
        Self::Letters,
    ];

    const fn of(group: Group) -> Self {
        match group.set() {
            Set::Emoji => Self::Emoji(group),
            Set::Symbols => Self::Symbols,
            Set::Letters => Self::Letters,
        }
    }
}

impl Cell {
    fn of(item: &Item, lately: &Lately, column: usize) -> Self {
        let tones = lately.tones_of(item.text());

        Self {
            text: item.toned(tones).into_owned(),
            plain: item.text(),
            name: item.name(),
            capital: item.capital(),
            takes: item.takes(),
            is_an_emoji: item.group().set() == Set::Emoji,
            column,
        }
    }
}

impl Cell {
    pub fn as_a_picture(&self, text: &str) -> String {
        const AS_A_PICTURE: char = '\u{fe0f}';

        let mut letters = text.chars();

        let is_one_letter = letters.next().is_some() && letters.next().is_none();
        let mut shown = text.to_owned();

        if self.is_an_emoji && is_one_letter {
            shown.push(AS_A_PICTURE);
        }

        shown
    }
}

impl Line {
    const fn tall(&self, is_the_first: bool) -> f32 {
        match self {
            Self::Heading(_) if is_the_first => 26.0,
            Self::Heading(_) => 32.0,
            Self::Lately(_) | Self::Cells(_) | Self::Letters(..) => 40.0,
        }
    }

    pub fn cells(&self) -> Range<usize> {
        match self {
            Self::Heading(_) => 0..0,
            Self::Lately(cells) | Self::Cells(cells) | Self::Letters(_, cells) => cells.clone(),
        }
    }
}

impl Shown {
    pub fn all(book: &Book, lately: &Lately) -> Self {
        let mut shown = Self {
            tabs: vec![(Tab::Recent, 0.0)],
            ..Self::default()
        };

        shown.add_those_used(book, lately);

        for group in Group::ALL {
            let tab = Tab::of(group);

            if shown.tabs.last().is_none_or(|(last, _)| *last != tab) {
                shown.tabs.push((tab, shown.tall));
            }

            shown.add_a_line(Line::Heading(book.group_name(group).to_owned()));

            if group == Group::Letters {
                shown.add_the_letters(book, lately);
            } else {
                shown.add_a_grid(book.group(group), lately);
            }
        }

        shown
    }

    pub fn found(book: &Book, lately: &Lately, sought: &str) -> Self {
        let mut shown = Self::default();
        let found = book.find(sought);
        let first = found.first().map(|item| item.group().set());
        let sets = [
            (Set::Emoji, words::found_emoji()),
            (Set::Symbols, words::found_symbols()),
            (Set::Letters, words::found_letters()),
        ];

        let (best, others): (Vec<_>, Vec<_>) =
            sets.into_iter().partition(|(set, _)| Some(*set) == first);

        let is_of_one_kind = found.iter().all(|item| Some(item.group().set()) == first);

        for (set, heading) in best.into_iter().chain(others) {
            let mut of_it = found
                .iter()
                .copied()
                .filter(|item| item.group().set() == set)
                .peekable();

            if of_it.peek().is_some() {
                if !is_of_one_kind {
                    shown.add_a_line(Line::Heading(heading.to_owned()));
                }

                shown.add_a_grid(of_it, lately);
            }
        }

        shown
    }

    fn add_a_line(&mut self, line: Line) {
        let tall = line.tall(self.lines.is_empty());

        self.lines.push(Placed {
            line,
            top: self.tall,
            tall,
        });
        self.tall += tall;
    }

    fn add_those_used(&mut self, book: &Book, lately: &Lately) {
        for known in lately
            .often_then_latest(LATELY)
            .into_iter()
            .filter_map(|used| book.known(used))
        {
            let cell = Cell::of(known.item, lately, self.cells.len());
            let text = known.item.capital().filter(|_| known.is_capital);

            self.cells.push(Cell {
                text: text.map_or(cell.text, str::to_owned),
                plain: text.unwrap_or(cell.plain),
                ..cell
            });
        }

        if !self.cells.is_empty() {
            self.add_a_line(Line::Heading(words::lately().to_owned()));
            self.add_a_line(Line::Lately(0..self.cells.len()));
        }
    }

    fn add_a_grid<'a>(&mut self, items: impl Iterator<Item = &'a Item>, lately: &Lately) {
        let first = self.cells.len();

        self.cells.extend(
            items
                .enumerate()
                .map(|(place, item)| Cell::of(item, lately, place % COLUMNS)),
        );

        for start in (first..self.cells.len()).step_by(COLUMNS) {
            let end = (start + COLUMNS).min(self.cells.len());

            self.add_a_line(Line::Cells(start..end));
        }
    }

    fn add_the_letters(&mut self, book: &Book, lately: &Lately) {
        const AFTER_THE_LETTER: usize = COLUMNS - 1;

        let letters: Vec<&Item> = book.group(Group::Letters).collect();

        for same in letters.chunk_by(|one, next| one.base() == next.base()) {
            let Some(base) = same.first().and_then(|item| item.base()) else {
                continue;
            };

            for (nth, row) in same.chunks(AFTER_THE_LETTER).enumerate() {
                let first = self.cells.len();
                let cells = row
                    .iter()
                    .enumerate()
                    .map(|(place, item)| Cell::of(item, lately, place + 1));

                self.cells.extend(cells);
                self.add_a_line(Line::Letters(
                    (nth == 0).then_some(base),
                    first..self.cells.len(),
                ));
            }
        }
    }

    pub fn tab_at(&self, scrolled: f32) -> Option<usize> {
        const AHEAD: f32 = 20.0;

        self.tabs
            .iter()
            .rposition(|(_, top)| *top <= scrolled + AHEAD)
    }

    pub fn line_of(&self, cell: usize) -> Option<&Placed> {
        self.lines
            .iter()
            .find(|placed| placed.line.cells().contains(&cell))
    }

    pub fn above_or_below(&self, cell: usize, is_down: bool) -> Option<usize> {
        let column = self.cells.get(cell)?.column;
        let here = self
            .lines
            .iter()
            .position(|placed| placed.line.cells().contains(&cell))?;
        let has_cells = |placed: &&Placed| !placed.line.cells().is_empty();

        let next = if is_down {
            self.lines[here + 1..].iter().find(has_cells)
        } else {
            self.lines[..here].iter().rev().find(has_cells)
        };

        next?
            .line
            .cells()
            .min_by_key(|other| self.cells[*other].column.abs_diff(column))
    }
}
