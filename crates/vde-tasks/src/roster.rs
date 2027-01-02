use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::{Duration, Instant},
};

use vde_core::Picture;
use vde_load::{Belongs, Flow, Machine, Moment, Process, Program, Wants, Who};
use vde_programs::{Entry, is_the_window_of, of_a_window};
use vde_toolkit::wayland::OpenWindow;
use vde_work::TrafficTrouble;

#[derive(Clone, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub enum Key {
    Program(String),
    Desktop,
    System,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pane {
    pub identifier: String,
    pub title: String,
    pub app_id: String,
    pub process: Option<u32>,
    pub desk: Option<u32>,
    pub is_hung: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub key: Key,
    pub panes: Vec<Pane>,
    pub processes: Vec<Process>,
}

#[derive(Clone, Debug)]
pub struct Task {
    pub key: Key,
    pub name: String,
    pub picture: Option<Picture>,
    pub panes: Vec<Pane>,
    pub processes: Vec<Process>,
    pub numbers: Moment,
}

#[derive(Clone, Debug)]
pub struct Seen {
    pub at: Instant,
    pub is_measured: bool,
    pub wants: Wants,
    pub machine: Machine,
    pub tasks: Vec<Task>,
    pub on_for: Duration,
    pub person: u32,
    pub people: Arc<HashMap<u32, String>>,
    pub traffic_trouble: Option<TrafficTrouble>,
}

impl Default for Seen {
    fn default() -> Self {
        Self {
            at: Instant::now(),
            is_measured: false,
            wants: Wants::EVERYTHING,
            machine: Machine::default(),
            tasks: Vec::new(),
            on_for: Duration::ZERO,
            person: 0,
            people: Arc::default(),
            traffic_trouble: None,
        }
    }
}

impl Seen {
    pub fn task(&self, key: &Key) -> Option<&Task> {
        self.tasks.iter().find(|task| task.key == *key)
    }

    pub fn called(&self, person: u32) -> String {
        self.people
            .get(&person)
            .cloned()
            .unwrap_or_else(|| person.to_string())
    }

    pub fn processes(&self) -> impl Iterator<Item = &Process> {
        self.tasks.iter().flat_map(|task| &task.processes)
    }

    pub fn knows_the_network_of_apps(&self) -> bool {
        self.processes().any(|process| process.network.is_some())
    }

    pub fn process(&self, who: Who) -> Option<&Process> {
        self.processes().find(|process| process.who == who)
    }

    pub fn numbers(&self) -> Moment {
        Moment {
            processor: self.machine.processor,
            memory: self.machine.memory.used as f32,
            graphics: self
                .machine
                .graphics
                .iter()
                .filter_map(|graphics| graphics.busy)
                .fold(0.0, f32::max),
            disk: self.machine.disk.whole() as f32,
            network: self.machine.network.whole() as f32,
            written: self.machine.disk.outward as f32,
            sent: self.machine.network.outward as f32,
        }
    }
}

impl Task {
    pub fn is_hung(&self) -> bool {
        self.panes.iter().any(|pane| pane.is_hung)
    }

    pub const fn is_in_front(&self) -> bool {
        !self.panes.is_empty()
    }

    pub fn can_be_ended(&self) -> bool {
        matches!(self.key, Key::Program(_)) && !self.processes.is_empty()
    }

    pub fn network(&self) -> Option<Flow> {
        self.processes
            .iter()
            .filter_map(|process| process.network)
            .reduce(Flow::joined)
    }

    pub fn began(&self) -> Option<u64> {
        self.processes.iter().map(|process| process.who.began).min()
    }
}

impl From<&OpenWindow> for Pane {
    fn from(window: &OpenWindow) -> Self {
        Self {
            identifier: window.identifier.clone(),
            title: window.title.clone(),
            app_id: window.app_id.clone(),
            process: window.process,
            desk: window.desk,
            is_hung: window.is_hung,
        }
    }
}

pub fn numbers_of<'a>(processes: impl IntoIterator<Item = &'a Process>) -> Moment {
    let mut sum = Moment::default();

    for process in processes {
        let moved =
            |flow: Option<Flow>| flow.map_or((0.0, 0.0), |flow| (flow.whole(), flow.outward));
        let (disk, written) = moved(process.disk);
        let (network, sent) = moved(process.network);

        sum.processor += process.processor;
        sum.memory += process.memory as f32;
        sum.graphics += process.graphics.map_or(0.0, |graphics| graphics.busy);
        sum.disk += disk as f32;
        sum.network += network as f32;
        sum.written += written as f32;
        sum.sent += sent as f32;
    }

    Moment {
        processor: sum.processor.min(1.0),
        graphics: sum.graphics.min(1.0),
        ..sum
    }
}

pub fn grouped(programs: Vec<Program>, panes: &[Pane], entries: &[Entry]) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    let mut left: Vec<&Pane> = panes.iter().collect();

    for program in programs {
        let numbers: HashSet<u32> = program
            .processes
            .iter()
            .map(|process| process.who.pid)
            .collect();
        let own: Vec<&Pane> = left
            .extract_if(.., |pane| {
                pane.process
                    .is_some_and(|process| numbers.contains(&process))
            })
            .collect();

        for (key, panes, processes) in parted(program, own, entries) {
            joins(&mut groups, key, panes, processes);
        }
    }

    for pane in left {
        let key = groups
            .iter()
            .map(|group| &group.key)
            .find(|key| is_of(key, &pane.app_id, entries))
            .cloned()
            .unwrap_or_else(|| Key::Program(named(entries, &pane.app_id)));

        joins(&mut groups, key, vec![pane.clone()], Vec::new());
    }

    groups
}

fn parted(
    program: Program,
    panes: Vec<&Pane>,
    entries: &[Entry],
) -> Vec<(Key, Vec<Pane>, Vec<Process>)> {
    let key = key_of(&program, &panes, entries);
    let leader = program.leads.pid;

    let apart = |pane: &&Pane| {
        pane.process != Some(leader)
            && !is_of(&key, &pane.app_id, entries)
            && of_a_window(entries, &pane.app_id).is_some()
    };
    let (others, own): (Vec<&Pane>, Vec<&Pane>) = panes.into_iter().partition(apart);

    let mut heads: HashMap<u32, String> = HashMap::new();

    for pane in &others {
        if let Some(process) = pane.process {
            heads.insert(process, named(entries, &pane.app_id));
        }
    }

    let parents: HashMap<u32, u32> = program
        .processes
        .iter()
        .map(|process| (process.who.pid, process.parent))
        .collect();
    let mut found: Vec<(Key, Vec<Pane>, Vec<Process>)> =
        vec![(key, own.into_iter().cloned().collect(), Vec::new())];

    for process in program.processes {
        let key = head_above(process.who.pid, &parents, &heads)
            .map(|id| Key::Program(id.clone()))
            .unwrap_or_else(|| found[0].0.clone());

        match found.iter_mut().find(|(known, ..)| *known == key) {
            Some((.., processes)) => processes.push(process),
            None => found.push((key, Vec::new(), vec![process])),
        }
    }

    for pane in others {
        let key = Key::Program(named(entries, &pane.app_id));

        if let Some((_, panes, _)) = found.iter_mut().find(|(known, ..)| *known == key) {
            panes.push(pane.clone());
        }
    }

    found
}

fn head_above<'a>(
    process: u32,
    parents: &HashMap<u32, u32>,
    heads: &'a HashMap<u32, String>,
) -> Option<&'a String> {
    const FURTHEST: usize = 64;

    let mut at = process;

    for _ in 0..FURTHEST {
        if let Some(head) = heads.get(&at) {
            return Some(head);
        }

        at = *parents.get(&at)?;
    }

    None
}

fn key_of(program: &Program, panes: &[&Pane], entries: &[Entry]) -> Key {
    const OF_THE_DESKTOP: [&str; 2] = ["vde-session", "vde-compositor"];

    if let Belongs::Program { id, .. } = &*program.belongs {
        return Key::Program(named(entries, id));
    }

    let is_the_desktop = program
        .processes
        .iter()
        .any(|process| OF_THE_DESKTOP.contains(&&*process.name));

    if is_the_desktop {
        return Key::Desktop;
    }

    panes.first().map_or(Key::System, |pane| {
        Key::Program(named(entries, &pane.app_id))
    })
}

fn is_of(key: &Key, app_id: &str, entries: &[Entry]) -> bool {
    matches!(key, Key::Program(id) if is_the_window_of(entries, app_id, id))
}

fn named(entries: &[Entry], app_id: &str) -> String {
    of_a_window(entries, app_id).map_or_else(|| app_id.to_owned(), |entry| entry.id.clone())
}

fn joins(groups: &mut Vec<Group>, key: Key, panes: Vec<Pane>, processes: Vec<Process>) {
    match groups.iter_mut().find(|group| group.key == key) {
        Some(group) => {
            group.panes.extend(panes);
            group.processes.extend(processes);
        }

        None => groups.push(Group {
            key,
            panes,
            processes,
        }),
    }
}
