use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        mpsc::{Receiver, SyncSender, sync_channel},
    },
    thread,
};

use parking_lot::Mutex;
use vde_core::Picture;

use crate::{
    board::Board,
    picture::{BADGE, LARGEST, art_of},
};

pub const HANDS: usize = 4;

pub type Looks = Arc<dyn Fn(&Path, u32) -> Option<Picture> + Send + Sync>;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Files {
    pub picture: Option<PathBuf>,
    pub badge: Option<PathBuf>,
}

#[derive(Debug)]
pub struct Sought {
    pub id: u32,
    pub ticket: u64,
    pub files: Files,
    pub is_round: bool,
}

pub struct Fetching {
    sought: SyncSender<Sought>,
}

impl Files {
    pub const fn is_empty(&self) -> bool {
        self.picture.is_none() && self.badge.is_none()
    }
}

impl Fetching {
    pub fn into_the(board: &Arc<Board>, looks: &Looks) -> Self {
        const MOST_WAITING: usize = 32;

        let (sought, taken) = sync_channel(MOST_WAITING);
        let taken = Arc::new(Mutex::new(taken));

        for _ in 0..HANDS {
            let (taken, board, looks) = (Arc::clone(&taken), Arc::clone(board), Arc::clone(looks));

            thread::spawn(move || fetch(&taken, &board, &looks));
        }

        Self { sought }
    }

    pub fn seek(&self, sought: Sought) {
        let _ = self.sought.try_send(sought);
    }
}

fn fetch(taken: &Mutex<Receiver<Sought>>, board: &Board, looks: &Looks) {
    loop {
        let next = taken.lock().recv();
        let Ok(sought) = next else {
            return;
        };

        let picture = sought
            .files
            .picture
            .and_then(|path| looks(&path, LARGEST))
            .map(|picture| art_of(&picture.copied(), sought.is_round));
        let badge = sought.files.badge.and_then(|path| looks(&path, BADGE));

        board.puts_pictures(sought.id, sought.ticket, picture, badge);
    }
}
