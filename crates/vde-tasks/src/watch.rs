use std::{
    collections::HashMap,
    fs,
    sync::{
        Arc,
        mpsc::{Receiver, RecvTimeoutError},
    },
    thread,
    time::{Duration, Instant},
};

use vde_load::{Machine, Program, Reader, Wants};
use vde_programs::Dress;
use vde_toolkit::Post;
use vde_work::{Traffic, TrafficTrouble};

use crate::{
    app::Message,
    faces::Faces,
    roster::{Pane, Seen, grouped},
};

#[derive(Clone, Debug)]
pub enum Nudge {
    Windows { panes: Vec<Pane>, is_hidden: bool },
    Dressed(Dress),
    CountsTheNetwork(bool),
    Wants(Wants),
}

#[derive(Default)]
struct Desk {
    faces: Faces,
    panes: Vec<Pane>,
    is_hidden: bool,
    wants: Wants,
    programs: Vec<Program>,
    machine: Machine,
    is_measured: bool,
    people: Arc<HashMap<u32, String>>,
    traffic: Option<Traffic>,
    traffic_trouble: Option<TrafficTrouble>,
}

impl Desk {
    fn hears(&mut self, nudge: Nudge) {
        match nudge {
            Nudge::Windows { panes, is_hidden } => {
                self.panes = panes;
                self.is_hidden = is_hidden;
            }

            Nudge::Dressed(dress) => self.faces.are_dressed(dress),
            Nudge::Wants(wants) => self.wants = wants,
            Nudge::CountsTheNetwork(true) => self.counts_the_network(),
            Nudge::CountsTheNetwork(false) => self.traffic = None,
        }
    }

    fn counts_the_network(&mut self) {
        self.traffic_trouble = None;

        match Traffic::is_counted() {
            Ok(traffic) => self.traffic = Some(traffic),
            Err(trouble) => self.traffic_trouble = Some(trouble),
        }
    }

    fn tells_of_the_network(&mut self, reader: &mut Reader) {
        if let Some(trouble) = self.traffic.as_ref().and_then(Traffic::trouble) {
            self.traffic_trouble = Some(trouble);
            self.traffic = None;
        }

        match &self.traffic {
            None => reader.forgets_the_network(),

            Some(traffic) => {
                if let Some(counting) = traffic.newest() {
                    reader.hears_of_the_network(counting);
                }
            }
        }
    }

    fn seen(&mut self, at: Instant) -> Seen {
        let groups = grouped(self.programs.clone(), &self.panes, &self.faces.entries);

        Seen {
            at,
            is_measured: self.is_measured,
            wants: self.wants,
            machine: self.machine.clone(),
            tasks: groups
                .into_iter()
                .map(|group| self.faces.task(group))
                .collect(),
            on_for: on_for(),
            person: rustix::process::getuid().as_raw(),
            people: Arc::clone(&self.people),
            traffic_trouble: self.traffic_trouble,
        }
    }
}

pub fn begins(post: Post<Message>, nudges: Receiver<Nudge>) {
    thread::spawn(move || watches(&post, &nudges));
}

fn watches(post: &Post<Message>, nudges: &Receiver<Nudge>) {
    const EVERY: Duration = Duration::from_secs(1);
    const UNTIL_THE_FIRST_NUMBERS: Duration = Duration::from_millis(250);

    let mut desk = Desk::default();
    let mut reader = Reader::of_this_machine();
    let mut reads_at = Instant::now();
    let mut told_at = Instant::now();

    desk.faces.learn_the_programs();
    desk.people = Arc::new(people_in(
        &fs::read_to_string("/etc/passwd").unwrap_or_default(),
    ));

    loop {
        let nudge = if desk.is_hidden {
            nudges.recv().map_err(|_| RecvTimeoutError::Disconnected)
        } else {
            nudges.recv_timeout(reads_at.saturating_duration_since(Instant::now()))
        };

        match nudge {
            Ok(nudge) => {
                let wanted = desk.wants;

                desk.hears(nudge);

                for nudge in nudges.try_iter() {
                    desk.hears(nudge);
                }

                if desk.wants != wanted {
                    if desk.wants.asks_for_more_than(wanted) {
                        reads_at = Instant::now();
                    }

                    continue;
                }
            }

            Err(RecvTimeoutError::Timeout) => {
                told_at = Instant::now();
                desk.tells_of_the_network(&mut reader);

                let is_the_first = !desk.is_measured;
                let load = reader.read(told_at, desk.wants);
                let is_measured = load.is_measured;

                reads_at = told_at
                    + if is_measured {
                        EVERY
                    } else {
                        UNTIL_THE_FIRST_NUMBERS
                    };

                if !is_measured && !is_the_first {
                    continue;
                }

                desk.machine = load.machine.clone();
                desk.programs = load.into_programs();
                desk.is_measured = is_measured;
            }

            Err(RecvTimeoutError::Disconnected) => return,
        }

        if !desk.is_hidden && !post.send(Message::Seen(desk.seen(told_at).into())) {
            return;
        }
    }
}

fn on_for() -> Duration {
    let time = rustix::time::clock_gettime(rustix::time::ClockId::Boottime);

    Duration::new(
        time.tv_sec.try_into().unwrap_or_default(),
        time.tv_nsec.try_into().unwrap_or_default(),
    )
}

fn people_in(passwd: &str) -> HashMap<u32, String> {
    passwd
        .lines()
        .filter_map(|line| {
            let mut fields = line.split(':');

            let name = fields.next()?;
            let number = fields.nth(1)?.parse().ok()?;

            Some((number, name.to_owned()))
        })
        .collect()
}
