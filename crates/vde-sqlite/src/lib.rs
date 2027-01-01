use std::{
    borrow::Cow,
    cell::{Cell, OnceCell},
    cmp::Ordering,
    collections::HashMap,
    fs::{self, File},
    io,
    os::unix::fs::FileExt,
    path::{Path, PathBuf},
};

const HEADER: usize = 100;
const HEAD_OF_THE_LOG: usize = 32;
const HEAD_OF_A_PAGE_IN_IT: usize = 24;
const DEEPEST: usize = 24;
const LONGEST_IN_A_TABLE_READ_WHOLE: usize = 1 << 20;
const LONGEST_KEY: usize = 1 << 16;

const INDEX_INSIDE: u8 = 0x02;
const TABLE_INSIDE: u8 = 0x05;
const INDEX_LEAF: u8 = 0x0a;
const TABLE_LEAF: u8 = 0x0d;

#[derive(Debug, thiserror::Error)]
pub enum Unreadable {
    #[error("the database could not be opened")]
    Io(#[from] io::Error),
    #[error("the file is no database that can be read")]
    NotADatabase,
    #[error("page {page} of the database is damaged")]
    Page { page: u32 },
    #[error("the database has no table {name}")]
    NoTable { name: String },
    #[error("the database has no index {name}")]
    NoIndex { name: String },
    #[error("a row of {length} bytes is longer than the {most} that are read")]
    TooLong { length: u64, most: usize },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Nothing,
    Number(i64),
    Text(String),
    Blob(Vec<u8>),
    Other,
}

pub struct Database {
    main: Source,
    log: Source,
    page_size: usize,
    usable: usize,
    newer: HashMap<u32, u64>,
    schema: OnceCell<Vec<Vec<Value>>>,
}

enum Held {
    Whole(Vec<u8>),
    File(File),
}

struct Source {
    held: Held,
    long: u64,
    read: Cell<u64>,
}

pub struct Table {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Value>>,
}

impl Value {
    pub fn text(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text),
            _ => None,
        }
    }

    pub const fn is_true(&self) -> bool {
        matches!(self, Self::Number(number) if *number != 0)
    }
}

impl Source {
    fn whole(bytes: Vec<u8>) -> Self {
        Self {
            long: bytes.len() as u64,
            held: Held::Whole(bytes),
            read: Cell::new(0),
        }
    }

    fn file(path: &Path) -> io::Result<Self> {
        let file = File::open(path)?;

        Ok(Self {
            long: file.metadata()?.len(),
            held: Held::File(file),
            read: Cell::new(0),
        })
    }

    fn at(&self, from: u64, long: usize) -> Option<Cow<'_, [u8]>> {
        let bytes = match &self.held {
            Held::Whole(whole) => {
                let from = usize::try_from(from).ok()?;

                Cow::Borrowed(whole.get(from..from.checked_add(long)?)?)
            }

            Held::File(file) => {
                let mut bytes = vec![0; long];

                file.read_exact_at(&mut bytes, from).ok()?;
                Cow::Owned(bytes)
            }
        };

        self.read.set(self.read.get() + long as u64);
        Some(bytes)
    }
}

impl Database {
    pub fn open(path: &Path) -> Result<Self, Unreadable> {
        let whole = fs::read(path)?;
        let log = fs::read(log_of(path)).unwrap_or_default();

        Self::from_bytes(whole, log)
    }

    pub fn open_by_pages(path: &Path) -> Result<Self, Unreadable> {
        let main = Source::file(path)?;
        let log = Source::file(&log_of(path)).unwrap_or_else(|_| Source::whole(Vec::new()));

        Self::of(main, log)
    }

    pub fn from_bytes(whole: Vec<u8>, log: Vec<u8>) -> Result<Self, Unreadable> {
        Self::of(Source::whole(whole), Source::whole(log))
    }

    fn of(main: Source, log: Source) -> Result<Self, Unreadable> {
        const MAGIC: &[u8] = b"SQLite format 3\0";
        const UTF_8: u32 = 1;

        let head = main.at(0, HEADER).ok_or(Unreadable::NotADatabase)?;

        if !head.starts_with(MAGIC) || number(&head, 56, 4) != Some(UTF_8) {
            return Err(Unreadable::NotADatabase);
        }

        let page_size = match number(&head, 16, 2) {
            Some(1) => 65_536,
            Some(size) if size >= 512 && size.is_power_of_two() => size as usize,
            _ => return Err(Unreadable::NotADatabase),
        };
        let usable = page_size - usize::from(head[20]);

        if usable < 480 {
            return Err(Unreadable::NotADatabase);
        }

        drop(head);

        Ok(Self {
            newer: committed(&log, page_size),
            main,
            log,
            page_size,
            usable,
            schema: OnceCell::new(),
        })
    }

    pub fn bytes_read(&self) -> u64 {
        self.main.read.get() + self.log.read.get()
    }

    pub fn table(&self, name: &str) -> Result<Table, Unreadable> {
        let (root, sql) = self.table_named(name)?;

        Ok(Table {
            columns: columns_in(sql),
            rows: self.rows_from(root)?,
        })
    }

    pub fn row(
        &self,
        table: &str,
        rowid: i64,
        longest: usize,
    ) -> Result<Option<Vec<Value>>, Unreadable> {
        let (mut at, _) = self.table_named(table)?;

        for _ in 0..DEEPEST {
            let damaged = || Unreadable::Page { page: at };
            let page = self.page(at).ok_or_else(damaged)?;

            let (kind, head, count) = head_of(at, &page).ok_or_else(damaged)?;

            match kind {
                TABLE_INSIDE => {
                    let mut below = number(&page, head + 8, 4).ok_or_else(damaged)?;

                    for cell in 0..count {
                        let start = cell_at(&page, head + 12, cell).ok_or_else(damaged)?;
                        let (key, _) = varint(&page, start + 4).ok_or_else(damaged)?;

                        if rowid <= key as i64 {
                            below = number(&page, start, 4).ok_or_else(damaged)?;
                            break;
                        }
                    }

                    at = below;
                }

                TABLE_LEAF => {
                    for cell in 0..count {
                        let start = cell_at(&page, head + 8, cell).ok_or_else(damaged)?;
                        let (long, next) = varint(&page, start).ok_or_else(damaged)?;
                        let (key, next) = varint(&page, next).ok_or_else(damaged)?;

                        if key as i64 == rowid {
                            let record =
                                self.payload((at, &page), next, long, (self.usable - 35, longest))?;

                            return values_in(&record).map(Some).ok_or_else(damaged);
                        }
                    }

                    return Ok(None);
                }

                _ => return Err(damaged()),
            }
        }

        Err(Unreadable::Page { page: at })
    }

    pub fn rowids(&self, index: &str, key: &str, most: usize) -> Result<Vec<i64>, Unreadable> {
        let root = self
            .root_of("index", index)?
            .ok_or_else(|| Unreadable::NoIndex {
                name: index.to_owned(),
            })?
            .0;
        let mut found = Vec::new();
        let mut pages_left = self.pages();

        self.seeks(
            (root, DEEPEST),
            (key.as_bytes(), most),
            &mut pages_left,
            &mut found,
        )?;
        Ok(found)
    }

    fn seeks(
        &self,
        (at, deep): (u32, usize),
        (key, most): (&[u8], usize),
        pages_left: &mut usize,
        found: &mut Vec<i64>,
    ) -> Result<(), Unreadable> {
        let damaged = || Unreadable::Page { page: at };
        let page = self.page(at).ok_or_else(damaged)?;

        let (kind, head, count) = head_of(at, &page).ok_or_else(damaged)?;

        if deep == 0 || *pages_left == 0 || !matches!(kind, INDEX_INSIDE | INDEX_LEAF) {
            return Err(damaged());
        }

        *pages_left -= 1;

        let inside = kind == INDEX_INSIDE;
        let first = head + if inside { 12 } else { 8 };
        let most_here = (self.usable - 12) * 64 / 255 - 23;

        for cell in 0..count {
            if found.len() >= most {
                return Ok(());
            }

            let start = cell_at(&page, first, cell).ok_or_else(damaged)?;
            let told = start + if inside { 4 } else { 0 };
            let (long, next) = varint(&page, told).ok_or_else(damaged)?;

            let record = self.payload((at, &page), next, long, (most_here, LONGEST_KEY))?;
            let (order, rowid) = compared(&record, key).ok_or_else(damaged)?;

            if order == Ordering::Less {
                continue;
            }

            if inside {
                let below = number(&page, start, 4).ok_or_else(damaged)?;

                self.seeks((below, deep - 1), (key, most), pages_left, found)?;
            }

            if order == Ordering::Greater {
                return Ok(());
            }

            if found.len() < most {
                found.push(rowid);
            }
        }

        if inside {
            let last = number(&page, head + 8, 4).ok_or_else(damaged)?;

            self.seeks((last, deep - 1), (key, most), pages_left, found)?;
        }

        Ok(())
    }

    fn schema(&self) -> Result<&[Vec<Value>], Unreadable> {
        if let Some(schema) = self.schema.get() {
            return Ok(schema);
        }

        let schema = self.rows_from(1)?;

        Ok(self.schema.get_or_init(|| schema))
    }

    fn root_of(&self, wanted: &str, name: &str) -> Result<Option<(u32, &str)>, Unreadable> {
        Ok(self.schema()?.iter().find_map(|row| match row.as_slice() {
            [kind, called, _, Value::Number(root), sql, ..]
                if kind.text() == Some(wanted) && called.text() == Some(name) =>
            {
                Some((u32::try_from(*root).ok()?, sql.text()?))
            }

            _ => None,
        }))
    }

    fn table_named(&self, name: &str) -> Result<(u32, &str), Unreadable> {
        self.root_of("table", name)?
            .ok_or_else(|| Unreadable::NoTable {
                name: name.to_owned(),
            })
    }

    fn pages(&self) -> usize {
        usize::try_from(self.main.long / self.page_size as u64).unwrap_or(usize::MAX)
            + self.newer.len()
    }

    fn rows_from(&self, root: u32) -> Result<Vec<Vec<Value>>, Unreadable> {
        let mut rows = Vec::new();

        let mut pages_left = self.pages();

        self.walks((root, DEEPEST), &mut pages_left, &mut rows)?;
        Ok(rows)
    }

    fn page(&self, page: u32) -> Option<Cow<'_, [u8]>> {
        if let Some(from) = self.newer.get(&page) {
            return self.log.at(*from, self.page_size);
        }

        let from = u64::from(page)
            .checked_sub(1)?
            .checked_mul(self.page_size as u64)?;

        self.main.at(from, self.page_size)
    }

    fn walks(
        &self,
        (at, deep): (u32, usize),
        pages_left: &mut usize,
        rows: &mut Vec<Vec<Value>>,
    ) -> Result<(), Unreadable> {
        let damaged = || Unreadable::Page { page: at };
        let page = self.page(at).ok_or_else(damaged)?;

        let (kind, head, count) = head_of(at, &page).ok_or_else(damaged)?;

        if deep == 0 || *pages_left == 0 || !matches!(kind, TABLE_INSIDE | TABLE_LEAF) {
            return Err(damaged());
        }

        *pages_left -= 1;

        let first = head + if kind == TABLE_INSIDE { 12 } else { 8 };

        for cell in 0..count {
            let start = cell_at(&page, first, cell).ok_or_else(damaged)?;

            if kind == TABLE_INSIDE {
                let below = number(&page, start, 4).ok_or_else(damaged)?;

                self.walks((below, deep - 1), pages_left, rows)?;
            } else {
                let (long, next) = varint(&page, start).ok_or_else(damaged)?;
                let (_, next) = varint(&page, next).ok_or_else(damaged)?;

                let record = self
                    .payload(
                        (at, &page),
                        next,
                        long,
                        (self.usable - 35, LONGEST_IN_A_TABLE_READ_WHOLE),
                    )
                    .map_err(|_| damaged())?;

                rows.push(values_in(&record).ok_or_else(damaged)?);
            }
        }

        if kind == TABLE_INSIDE {
            let last = number(&page, head + 8, 4).ok_or_else(damaged)?;

            self.walks((last, deep - 1), pages_left, rows)?;
        }

        Ok(())
    }

    fn payload(
        &self,
        (number, page): (u32, &[u8]),
        at: usize,
        long: u64,
        (most_here, longest): (usize, usize),
    ) -> Result<Vec<u8>, Unreadable> {
        let within = self.main.long.saturating_add(self.log.long);
        let long = usize::try_from(long)
            .ok()
            .filter(|told| *told <= longest && *told as u64 <= within)
            .ok_or(Unreadable::TooLong {
                length: long,
                most: longest,
            })?;

        self.gathered(page, at, long, most_here)
            .ok_or(Unreadable::Page { page: number })
    }

    fn gathered(&self, page: &[u8], at: usize, long: usize, most_here: usize) -> Option<Vec<u8>> {
        if long <= most_here {
            return page.get(at..at + long).map(<[u8]>::to_vec);
        }

        let least_here = (self.usable - 12) * 32 / 255 - 23;
        let wanted = least_here + (long - least_here) % (self.usable - 4);

        let here = if wanted <= most_here {
            wanted
        } else {
            least_here
        };

        let mut record = page.get(at..at + here)?.to_vec();
        let mut next = number(page, at + here, 4)?;

        while record.len() < long {
            let more = self.page(next)?;
            let taken = (long - record.len()).min(self.usable - 4);

            record.extend_from_slice(more.get(4..4 + taken)?);
            next = number(&more, 0, 4)?;
        }

        Some(record)
    }
}

fn log_of(path: &Path) -> PathBuf {
    let mut log = path.as_os_str().to_owned();

    log.push("-wal");
    log.into()
}

fn head_of(at: u32, page: &[u8]) -> Option<(u8, usize, usize)> {
    let head = if at == 1 { HEADER } else { 0 };

    Some((*page.get(head)?, head, number(page, head + 3, 2)? as usize))
}

fn cell_at(page: &[u8], first: usize, cell: usize) -> Option<usize> {
    Some(number(page, first + cell * 2, 2)? as usize)
}

fn committed(log: &Source, page_size: usize) -> HashMap<u32, u64> {
    let mut newer = HashMap::new();
    let mut waiting: Vec<(u32, u64)> = Vec::new();

    let Some(head) = log.at(0, HEAD_OF_THE_LOG) else {
        return newer;
    };

    if number(&head, 8, 4) != Some(page_size as u32) {
        return newer;
    }

    let step = (HEAD_OF_A_PAGE_IN_IT + page_size) as u64;
    let mut at = HEAD_OF_THE_LOG as u64;

    while at + step <= log.long {
        let Some(frame) = log.at(at, HEAD_OF_A_PAGE_IN_IT) else {
            break;
        };

        if frame[8..16] != head[16..24] {
            break;
        }

        waiting
            .extend(number(&frame, 0, 4).map(|number| (number, at + HEAD_OF_A_PAGE_IN_IT as u64)));

        if number(&frame, 4, 4).is_some_and(|pages| pages > 0) {
            newer.extend(waiting.drain(..));
        }

        at += step;
    }

    newer
}

fn fields(record: &[u8]) -> Option<Vec<(usize, &[u8])>> {
    let (head, mut at) = varint(record, 0)?;
    let head = usize::try_from(head).ok()?;
    let mut body = head;
    let mut fields = Vec::new();

    while at < head {
        let (kind, next) = varint(record, at)?;
        let kind = usize::try_from(kind).ok()?;

        at = next;

        let long = match kind {
            0 | 8 | 9 => 0,
            1..=4 => kind,
            5 => 6,
            6 | 7 => 8,
            10 | 11 => return None,
            _ => (kind - 12) / 2,
        };
        let bytes = record.get(body..body.checked_add(long)?)?;

        body += long;
        fields.push((kind, bytes));
    }

    Some(fields)
}

fn value_of((kind, bytes): (usize, &[u8])) -> Value {
    match kind {
        0 => Value::Nothing,
        1..=6 => Value::Number(signed(bytes)),
        8 => Value::Number(0),
        9 => Value::Number(1),

        kind if kind >= 13 && kind % 2 == 1 => {
            Value::Text(String::from_utf8_lossy(bytes).into_owned())
        }

        kind if kind >= 12 => Value::Blob(bytes.to_vec()),

        _ => Value::Other,
    }
}

fn values_in(record: &[u8]) -> Option<Vec<Value>> {
    Some(fields(record)?.into_iter().map(value_of).collect())
}

fn compared(record: &[u8], key: &[u8]) -> Option<(Ordering, i64)> {
    let fields = fields(record)?;
    let (kind, bytes) = *fields.first()?;
    let order = match kind {
        0..=9 => Ordering::Less,
        kind if kind % 2 == 1 => bytes.cmp(key),
        _ => Ordering::Greater,
    };

    match value_of(*fields.last()?) {
        Value::Number(rowid) => Some((order, rowid)),
        _ => None,
    }
}

fn columns_in(sql: &str) -> Vec<String> {
    const OF_THE_TABLE: [&str; 5] = ["CONSTRAINT", "PRIMARY", "UNIQUE", "CHECK", "FOREIGN"];

    let inside = sql
        .split_once('(')
        .and_then(|(_, rest)| rest.rsplit_once(')'))
        .map_or("", |(inside, _)| inside);
    let mut deep = 0_usize;

    inside
        .split(|letter| {
            match letter {
                '(' => deep += 1,
                ')' => deep = deep.saturating_sub(1),
                _ => {}
            }

            letter == ',' && deep == 0
        })
        .filter_map(|column| column.split_whitespace().next())
        .map(|name| {
            name.trim_matches(|letter| "\"`[]'".contains(letter))
                .to_owned()
        })
        .filter(|name| !OF_THE_TABLE.contains(&name.to_uppercase().as_str()))
        .collect()
}

fn number(bytes: &[u8], at: usize, long: usize) -> Option<u32> {
    let bytes = bytes.get(at..at.checked_add(long)?)?;

    Some(
        bytes
            .iter()
            .fold(0, |number, byte| number << 8 | u32::from(*byte)),
    )
}

fn signed(bytes: &[u8]) -> i64 {
    let begins = if bytes.first().is_some_and(|byte| byte & 0x80 != 0) {
        -1
    } else {
        0
    };

    bytes
        .iter()
        .fold(begins, |number, byte| number << 8 | i64::from(*byte))
}

fn varint(bytes: &[u8], at: usize) -> Option<(u64, usize)> {
    const LONGEST: usize = 9;

    let mut read = 0_u64;

    for place in 0..LONGEST {
        let byte = *bytes.get(at + place)?;

        if place + 1 == LONGEST {
            return Some((read << 8 | u64::from(byte), at + LONGEST));
        }

        read = read << 7 | u64::from(byte & 0x7f);

        if byte & 0x80 == 0 {
            return Some((read, at + place + 1));
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::{Database, Unreadable, Value, columns_in};

    const COOKIES: &[u8] = include_bytes!("../assets/cookies.sqlite");
    const LOG: &[u8] = include_bytes!("../assets/cookies.sqlite-wal");

    #[test]
    fn a_table_is_read_across_pages_with_long_values_and_what_is_only_in_the_log() {
        let before = Database::from_bytes(COOKIES.to_vec(), Vec::new()).unwrap();
        let after = Database::from_bytes(COOKIES.to_vec(), LOG.to_vec()).unwrap();
        let table = after.table("moz_cookies").unwrap();

        assert_eq!(
            table.columns[..4],
            ["id", "originAttributes", "name", "value"]
        );
        assert_eq!(before.table("moz_cookies").unwrap().rows.len(), 62);
        assert_eq!(table.rows.len(), 63);
        assert!(
            table
                .rows
                .iter()
                .any(|row| row[3].text().is_some_and(|value| value == "x".repeat(3000)))
        );
        assert!(
            table
                .rows
                .iter()
                .any(|row| row[2] == Value::Text("late".to_owned()))
        );
    }

    #[test]
    fn what_is_cut_short_or_scribbled_over_is_refused_and_never_read_past_its_end() {
        for long in (0..COOKIES.len()).step_by(37) {
            if let Ok(database) = Database::from_bytes(COOKIES[..long].to_vec(), LOG.to_vec()) {
                let _ = database.table("moz_cookies");
            }
        }

        for at in (0..COOKIES.len()).step_by(7) {
            let mut scribbled = COOKIES.to_vec();

            scribbled[at] = scribbled[at].wrapping_add(119);

            if let Ok(database) = Database::from_bytes(scribbled, LOG.to_vec()) {
                let _ = database.table("moz_cookies");
            }
        }

        let whole = Database::from_bytes(COOKIES.to_vec(), Vec::new()).unwrap();

        assert!(matches!(
            whole.table("moz_places"),
            Err(Unreadable::NoTable { .. })
        ));
    }

    #[test]
    fn columns_are_named_as_the_table_was_made_without_its_rules() {
        assert_eq!(
            columns_in(
                "CREATE TABLE t (id INTEGER PRIMARY KEY, \"host\" TEXT DEFAULT (a, b), CONSTRAINT one UNIQUE (id, host))"
            ),
            ["id", "host"]
        );
    }
}
