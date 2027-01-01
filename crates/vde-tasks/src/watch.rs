use std::{
    collections::HashMap,
    env, fs,
    sync::{
        Arc,
        mpsc::{Receiver, RecvTimeoutError},
    },
    thread,
    time::{Duration, Instant},
};

use vde_load::{Machine, Program, Reader};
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
}

#[derive(Default)]
struct Desk {
    faces: Faces,
    panes: Vec<Pane>,
    is_hidden: bool,
    programs: Vec<Program>,
    machine: Machine,
    readings: u32,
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
        const TELLS_FROM: u32 = 2;

        let groups = grouped(self.programs.clone(), &self.panes, &self.faces.entries);

        Seen {
            at,
            is_measured: self.readings >= TELLS_FROM,
            machine: self.machine.clone(),
            tasks: groups
                .into_iter()
                .map(|group| self.faces.task(group))
                .collect(),
            on_for: on_for(),
            free: free_at_home(),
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
                desk.hears(nudge);

                for nudge in nudges.try_iter() {
                    desk.hears(nudge);
                }
            }

            Err(RecvTimeoutError::Timeout) => {
                told_at = Instant::now();
                desk.tells_of_the_network(&mut reader);

                let load = reader.read(told_at);

                desk.machine = load.machine.clone();
                desk.programs = load.into_programs();
                desk.readings = desk.readings.saturating_add(1);
                reads_at = told_at
                    + if desk.readings == 1 {
                        UNTIL_THE_FIRST_NUMBERS
                    } else {
                        EVERY
                    };
            }

            Err(RecvTimeoutError::Disconnected) => return,
        }

        if !desk.is_hidden && !post.send(Message::Seen(desk.seen(told_at).into())) {
            return;
        }
    }
}

fn on_for() -> Duration {
    fs::read_to_string("/proc/uptime")
        .ok()
        .and_then(|told| told.split_ascii_whitespace().next()?.parse().ok())
        .and_then(|seconds| Duration::try_from_secs_f64(seconds).ok())
        .unwrap_or_default()
}

fn free_at_home() -> Option<u64> {
    let home = env::home_dir()?;
    let told = rustix::fs::statvfs(&home).ok()?;

    Some(told.f_bavail.saturating_mul(told.f_frsize))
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
