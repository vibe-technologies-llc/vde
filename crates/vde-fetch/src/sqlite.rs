use std::{collections::HashMap, fs, io, path::Path};

const HEADER: usize = 100;
const DEEPEST: usize = 24;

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
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Nothing,
    Number(i64),
    Text(String),
    Other,
}

pub struct Database {
    whole: Vec<u8>,
    page_size: usize,
    usable: usize,
    newer: HashMap<u32, Vec<u8>>,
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

impl Database {
    pub fn open(path: &Path) -> Result<Self, Unreadable> {
        let whole = fs::read(path)?;
        let mut log = path.as_os_str().to_owned();

        log.push("-wal");
        Self::of(whole, &fs::read(log).unwrap_or_default())
    }

    fn of(whole: Vec<u8>, log: &[u8]) -> Result<Self, Unreadable> {
        const MAGIC: &[u8] = b"SQLite format 3\0";
        const UTF_8: u32 = 1;

        let has_a_head = whole.len() >= HEADER && whole.starts_with(MAGIC);

        if !has_a_head || number(&whole, 56, 4) != Some(UTF_8) {
            return Err(Unreadable::NotADatabase);
        }

        let page_size = match number(&whole, 16, 2) {
            Some(1) => 65_536,
            Some(size) if size >= 512 && size.is_power_of_two() => size as usize,
            _ => return Err(Unreadable::NotADatabase),
        };
        let usable = page_size - usize::from(whole[20]);

        if usable < 480 {
            return Err(Unreadable::NotADatabase);
        }

        Ok(Self {
            newer: committed(log, page_size),
            whole,
            page_size,
            usable,
        })
    }

    pub fn table(&self, name: &str) -> Result<Table, Unreadable> {
        let schema = self.rows_from(1)?;
        let found = schema.iter().find_map(|row| match row.as_slice() {
            [kind, called, _, Value::Number(root), sql, ..]
                if kind.text() == Some("table") && called.text() == Some(name) =>
            {
                Some((u32::try_from(*root).ok()?, sql.text()?))
            }

            _ => None,
        });
        let Some((root, sql)) = found else {
            return Err(Unreadable::NoTable {
                name: name.to_owned(),
            });
        };

        Ok(Table {
            columns: columns_in(sql),
            rows: self.rows_from(root)?,
        })
    }

    fn rows_from(&self, root: u32) -> Result<Vec<Vec<Value>>, Unreadable> {
        let mut rows = Vec::new();

        let mut pages_left = self.whole.len() / self.page_size + self.newer.len();

        self.walks((root, DEEPEST), &mut pages_left, &mut rows)?;
        Ok(rows)
    }

    fn page(&self, page: u32) -> Option<&[u8]> {
        if let Some(newer) = self.newer.get(&page) {
            return Some(newer);
        }

        let from = (page as usize)
            .checked_sub(1)?
            .checked_mul(self.page_size)?;

        self.whole.get(from..from + self.page_size)
    }

    fn walks(
        &self,
        (at, deep): (u32, usize),
        pages_left: &mut usize,
        rows: &mut Vec<Vec<Value>>,
    ) -> Result<(), Unreadable> {
        const INSIDE: u8 = 0x05;
        const LEAF: u8 = 0x0d;

        let damaged = || Unreadable::Page { page: at };
        let page = self.page(at).ok_or_else(damaged)?;
        let head = if at == 1 { HEADER } else { 0 };

        let kind = page[head];
        let count = number(page, head + 3, 2).ok_or_else(damaged)? as usize;

        if deep == 0 || *pages_left == 0 || !matches!(kind, INSIDE | LEAF) {
            return Err(damaged());
        }

        *pages_left -= 1;

        let first = head + if kind == INSIDE { 12 } else { 8 };

        for cell in 0..count {
            let start = number(page, first + cell * 2, 2).ok_or_else(damaged)? as usize;

            if kind == INSIDE {
                let below = number(page, start, 4).ok_or_else(damaged)?;

                self.walks((below, deep - 1), pages_left, rows)?;
            } else {
                let record = self.record_at(page, start).ok_or_else(damaged)?;

                rows.push(values_in(&record).ok_or_else(damaged)?);
            }
        }

        if kind == INSIDE {
            let last = number(page, head + 8, 4).ok_or_else(damaged)?;

            self.walks((last, deep - 1), pages_left, rows)?;
        }

        Ok(())
    }

    fn record_at(&self, page: &[u8], start: usize) -> Option<Vec<u8>> {
        const MOST: usize = 1 << 20;

        let (long, at) = varint(page, start)?;
        let (_, at) = varint(page, at)?;
        let long = usize::try_from(long).ok().filter(|long| *long <= MOST)?;
        let most_here = self.usable - 35;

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
            next = number(more, 0, 4)?;
        }

        Some(record)
    }
}

fn committed(log: &[u8], page_size: usize) -> HashMap<u32, Vec<u8>> {
    const HEAD: usize = 32;
    const HEAD_OF_A_PAGE: usize = 24;

    let mut newer = HashMap::new();
    let mut waiting: Vec<(u32, &[u8])> = Vec::new();

    if log.len() < HEAD || number(log, 8, 4) != Some(page_size as u32) {
        return newer;
    }

    for frame in log[HEAD..].chunks_exact(HEAD_OF_A_PAGE + page_size) {
        let (head, page) = frame.split_at(HEAD_OF_A_PAGE);

        if head[8..16] != log[16..24] {
            break;
        }

        waiting.extend(number(head, 0, 4).map(|number| (number, page)));

        if number(head, 4, 4).is_some_and(|pages| pages > 0) {
            newer.extend(waiting.drain(..).map(|(at, page)| (at, page.to_vec())));
        }
    }

    newer
}

fn values_in(record: &[u8]) -> Option<Vec<Value>> {
    let (head, mut at) = varint(record, 0)?;
    let head = usize::try_from(head).ok()?;
    let mut body = head;
    let mut values = Vec::new();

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
        values.push(match kind {
            0 => Value::Nothing,
            1..=6 => Value::Number(signed(bytes)),
            8 => Value::Number(0),
            9 => Value::Number(1),

            kind if kind >= 13 && kind % 2 == 1 => {
                Value::Text(String::from_utf8_lossy(bytes).into_owned())
            }

            _ => Value::Other,
        });
    }

    Some(values)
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
pub mod tests {
    use super::{Database, Unreadable, Value, columns_in};

    pub const COOKIES: &[u8] = include_bytes!("../assets/cookies.sqlite");
    pub const LOG: &[u8] = include_bytes!("../assets/cookies.sqlite-wal");

    #[test]
    fn a_table_is_read_across_pages_with_long_values_and_what_is_only_in_the_log() {
        let before = Database::of(COOKIES.to_vec(), &[]).unwrap();
        let after = Database::of(COOKIES.to_vec(), LOG).unwrap();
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
            if let Ok(database) = Database::of(COOKIES[..long].to_vec(), LOG) {
                let _ = database.table("moz_cookies");
            }
        }

        for at in (0..COOKIES.len()).step_by(7) {
            let mut scribbled = COOKIES.to_vec();

            scribbled[at] = scribbled[at].wrapping_add(119);

            if let Ok(database) = Database::of(scribbled, LOG) {
                let _ = database.table("moz_cookies");
            }
        }

        let whole = Database::of(COOKIES.to_vec(), &[]).unwrap();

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
