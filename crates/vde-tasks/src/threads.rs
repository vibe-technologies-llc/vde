use std::{
    collections::HashMap,
    sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    thread,
    time::Duration,
};

use vde_load::{Thread, Threads, Who};
use vde_toolkit::Post;

use crate::app::Message;

#[derive(Debug)]
pub struct Watched {
    pub who: Who,
    pub threads: Vec<Thread>,
    ranks: HashMap<u32, usize>,
    readings: u32,
    _stops: Sender<()>,
}

impl Watched {
    pub fn of(who: Who, post: Post<Message>) -> Self {
        let (stops, stopped) = channel();

        thread::spawn(move || watches(who, &post, &stopped));

        Self {
            who,
            threads: Vec::new(),
            ranks: HashMap::new(),
            readings: 0,
            _stops: stops,
        }
    }

    pub fn hears(&mut self, mut threads: Vec<Thread>) {
        const SORTS_EVERY: u32 = 5;

        let is_measured = threads.iter().any(|thread| thread.processor.is_some());
        let is_due = self.readings.is_multiple_of(SORTS_EVERY);

        if is_measured && is_due {
            let mut busiest: Vec<&Thread> = threads.iter().collect();

            busiest.sort_by(|one, other| {
                let share = |thread: &Thread| thread.processor.unwrap_or_default();

                share(other)
                    .total_cmp(&share(one))
                    .then(one.number.cmp(&other.number))
            });
            self.ranks = busiest
                .iter()
                .enumerate()
                .map(|(rank, thread)| (thread.number, rank))
                .collect();
        }

        self.readings += u32::from(is_measured);

        threads.sort_by_key(|thread| {
            let rank = self.ranks.get(&thread.number).copied();

            (rank.unwrap_or(usize::MAX), thread.number)
        });
        self.threads = threads;
    }
}

fn watches(who: Who, post: &Post<Message>, stopped: &Receiver<()>) {
    const EVERY: Duration = Duration::from_secs(1);
    const UNTIL_THE_FIRST_NUMBERS: Duration = Duration::from_millis(250);

    let mut reader = Threads::of(who);
    let mut waits = UNTIL_THE_FIRST_NUMBERS;

    while let Ok(threads) = reader.read() {
        if !post.send(Message::Threads(who, threads)) {
            return;
        }

        if stopped.recv_timeout(waits) != Err(RecvTimeoutError::Timeout) {
            return;
        }

        waits = EVERY;
    }
}
