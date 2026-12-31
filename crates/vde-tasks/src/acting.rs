use std::{
    thread,
    time::{Duration, Instant},
};

use vde_load::{Error, Held, Who};
use vde_toolkit::Post;

use crate::app::Message;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Victim {
    pub name: String,
    pub processes: Vec<Who>,
    pub memory: u64,
    pub is_of_others: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deed {
    AsksToEnd,
    Pauses,
    GoesOn,
    Gives(i32),
}

#[derive(Clone, Debug)]
pub enum Ended {
    Wholly { name: String, memory: u64 },
    NotAllowed { name: String },
    NotYet { name: String },
}

pub fn ends(victim: Victim, post: Post<Message>) {
    const PATIENCE: Duration = Duration::from_secs(3);

    thread::spawn(move || {
        let Victim {
            name,
            processes,
            memory,
            ..
        } = victim;

        let mut held = Vec::with_capacity(processes.len());
        let mut is_refused = false;

        for who in processes {
            match Held::of(who).and_then(|process| process.ends_it().map(|()| process)) {
                Ok(process) => held.push(process),
                Err(Error::Gone { .. }) => {}
                Err(_) => is_refused = true,
            }
        }

        let until = Instant::now() + PATIENCE;
        let are_gone = held.iter().all(|process| {
            process.has_ended_within(until.saturating_duration_since(Instant::now()))
        });

        post.send(Message::Ended(if is_refused {
            Ended::NotAllowed { name }
        } else if are_gone {
            Ended::Wholly { name, memory }
        } else {
            Ended::NotYet { name }
        }));
    });
}

pub fn does(who: Who, deed: Deed) -> Result<(), Error> {
    let held = Held::of(who)?;

    match deed {
        Deed::AsksToEnd => held.asks_it_to_end(),
        Deed::Pauses => held.pauses_it(),
        Deed::GoesOn => held.lets_it_go_on(),
        Deed::Gives(nice) => held.gives_it_the_priority(nice),
    }
}
