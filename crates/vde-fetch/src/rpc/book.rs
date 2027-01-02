use std::collections::{HashMap, HashSet, VecDeque};

use serde_json::{Map, Value};

use super::served::{Inside, Row};
use crate::fetches::{Number, Stand};

const MOST_REMOVED: usize = 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Active,
    Waiting,
    Paused,
    Error,
    Complete,
    Removed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notice {
    Start,
    Pause,
    Stop,
    Complete,
    Error,
    BtComplete,
}

#[derive(Clone, Debug)]
pub struct Removed {
    pub row: Row,
    pub inside: Option<Inside>,
}

#[derive(Default)]
pub struct Book {
    known: HashMap<Number, Row>,
    stopped: Vec<u64>,
    removed: VecDeque<Removed>,
    options: HashMap<Number, Map<String, Value>>,
    insides: HashMap<Number, Inside>,
    has_looked: bool,
}

impl Status {
    pub const fn of(stand: &Stand) -> Self {
        match stand {
            Stand::Waiting
            | Stand::WaitsForTheHour
            | Stand::TriesAgain
            | Stand::WithProvider { .. } => Self::Waiting,
            Stand::Starting | Stand::Downloading | Stand::Checking | Stand::Sharing => Self::Active,
            Stand::Paused => Self::Paused,
            Stand::NeedsSignIn { .. }
            | Stand::NeedsPlainText { .. }
            | Stand::NameTaken
            | Stand::Failed(_) => Self::Error,
            Stand::Finished { .. } => Self::Complete,
        }
    }

    pub const fn is_stopped(self) -> bool {
        matches!(self, Self::Error | Self::Complete | Self::Removed)
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Waiting => "waiting",
            Self::Paused => "paused",
            Self::Error => "error",
            Self::Complete => "complete",
            Self::Removed => "removed",
        }
    }
}

impl Notice {
    pub const ALL: [Self; 6] = [
        Self::Start,
        Self::Pause,
        Self::Stop,
        Self::Complete,
        Self::Error,
        Self::BtComplete,
    ];

    pub const fn method(self) -> &'static str {
        match self {
            Self::Start => "aria2.onDownloadStart",
            Self::Pause => "aria2.onDownloadPause",
            Self::Stop => "aria2.onDownloadStop",
            Self::Complete => "aria2.onDownloadComplete",
            Self::Error => "aria2.onDownloadError",
            Self::BtComplete => "aria2.onBtDownloadComplete",
        }
    }
}

impl Book {
    pub fn looks(&mut self, rows: &[Row]) -> Vec<(Notice, u64)> {
        let mut notices = Vec::new();
        let there: HashSet<Number> = rows.iter().map(|row| row.number).collect();
        let gone: Vec<Number> = self
            .known
            .keys()
            .copied()
            .filter(|number| !there.contains(number))
            .collect();

        for number in gone {
            if let Some(row) = self.known.remove(&number) {
                let inside = self.insides.remove(&number);

                self.stopped.retain(|key| *key != row.key);

                if !Status::of(&row.stand).is_stopped() {
                    notices.push((Notice::Stop, row.key));
                    self.stopped.push(row.key);
                    self.removed.push_back(Removed { row, inside });
                }
            }
        }

        while self.removed.len() > MOST_REMOVED {
            if let Some(oldest) = self.removed.pop_front() {
                self.stopped.retain(|key| *key != oldest.row.key);
            }
        }

        if !self.has_looked {
            self.first_look(rows);
            return notices;
        }

        for row in rows {
            let before = self.known.insert(row.number, row.clone());
            let now = Status::of(&row.stand);
            let was = before.as_ref().map(|row| Status::of(&row.stand));

            if row.stand == Stand::Sharing
                && before.is_none_or(|before| before.stand != Stand::Sharing)
            {
                if was != Some(Status::Active) {
                    notices.push((Notice::Start, row.key));
                }

                notices.push((Notice::BtComplete, row.key));
                continue;
            }

            if was == Some(now) {
                continue;
            }

            let began_unseen = matches!(was, None | Some(Status::Waiting));

            match now {
                Status::Active => notices.push((Notice::Start, row.key)),
                Status::Paused if was.is_some() => notices.push((Notice::Pause, row.key)),

                Status::Complete | Status::Error => {
                    if began_unseen {
                        notices.push((Notice::Start, row.key));
                    }

                    let ended = if now == Status::Complete {
                        Notice::Complete
                    } else {
                        Notice::Error
                    };

                    notices.push((ended, row.key));
                }

                Status::Paused | Status::Waiting | Status::Removed => {}
            }

            if now.is_stopped() {
                self.stopped.push(row.key);
            } else {
                self.stopped.retain(|key| *key != row.key);
            }
        }

        notices
    }

    fn first_look(&mut self, rows: &[Row]) {
        let mut finished: Vec<&Row> = rows
            .iter()
            .filter(|row| Status::of(&row.stand).is_stopped())
            .collect();

        finished.sort_by_key(|row| match row.stand {
            Stand::Finished { at } => Some(at),
            _ => None,
        });
        self.stopped.extend(finished.iter().map(|row| row.key));
        self.known
            .extend(rows.iter().map(|row| (row.number, row.clone())));
        self.has_looked = true;
    }

    pub fn removed(&self, key: u64) -> Option<&Removed> {
        self.removed.iter().find(|removed| removed.row.key == key)
    }

    pub fn keys(&self) -> impl Iterator<Item = u64> {
        self.known
            .values()
            .map(|row| row.key)
            .chain(self.removed.iter().map(|removed| removed.row.key))
    }

    pub fn stopped(&self) -> &[u64] {
        &self.stopped
    }

    pub fn forgets_removed(&mut self, key: u64) {
        self.removed.retain(|removed| removed.row.key != key);
        self.stopped.retain(|known| *known != key);
    }

    pub fn keeps_inside(&mut self, number: Number, inside: Inside) {
        self.insides.insert(number, inside);
    }

    pub fn options(&self, number: Number) -> Map<String, Value> {
        self.options.get(&number).cloned().unwrap_or_default()
    }

    pub fn sets_options(&mut self, number: Number, options: Map<String, Value>) {
        self.options.entry(number).or_default().extend(options);
    }
}
