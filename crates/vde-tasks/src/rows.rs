use std::{
    cmp::Ordering,
    collections::{HashMap, HashSet},
    rc::Rc,
};

use vde_load::{Moment, Process, State, Who};

use crate::{
    naming::{Resource, called, name_of},
    people::is_a_person,
    roster::{Key, Pane, Seen, Task, numbers_of},
};

pub const SYSTEM: u32 = 0;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Band {
    Apps,
    Background,
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub enum Subject {
    Band(Band),
    Task(Key),
    Pane(Key, String),
    Process(Who),
    Person(u32),
    Part(u32, Key),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Band(Band, usize),
    Task(usize),
    Pane(usize, usize),
    Process(usize, usize),
    Person(u32),
    Part(u32, usize),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Row {
    pub what: What,
    pub depth: usize,
    pub parent: Option<usize>,
    pub unfolds: Option<bool>,
    pub numbers: Moment,
    pub many: usize,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Listing {
    ByApp,
    ByPerson,
    EachProcess,
    OfATask,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sort {
    By(Resource),
    Named,
    Number,
    State,
    Person,
    Threads,
    Priority,
}

#[derive(Clone, Copy)]
pub struct Order<'a> {
    pub tasks: &'a [Key],
    pub ranks: &'a HashMap<Who, usize>,
    pub turned: &'a HashSet<Subject>,
    pub sought: &'a str,
}

#[derive(Default)]
pub struct Rows {
    pub seen: Rc<Seen>,
    pub all: Vec<Row>,
}

impl Default for Sort {
    fn default() -> Self {
        Self::By(Resource::Processor)
    }
}

impl Subject {
    const fn is_unfolded_at_first(&self) -> bool {
        matches!(self, Self::Band(_))
    }

    fn is_unfolded(&self, turned: &HashSet<Self>) -> bool {
        self.is_unfolded_at_first() != turned.contains(self)
    }
}

impl Sort {
    pub const fn begins_with_the_most(self) -> bool {
        matches!(self, Self::By(_) | Self::Threads)
    }

    pub fn of_processes(self, one: &Process, other: &Process) -> Ordering {
        let named = |process: &Process| called(process).to_lowercase();

        match self {
            Self::By(resource) => {
                let amount = |process| resource.of(&numbers_of([process]));

                amount(other).total_cmp(&amount(one))
            }

            Self::Named => named(one).cmp(&named(other)),
            Self::Number => one.who.pid.cmp(&other.who.pid),
            Self::State => place_of(one.state).cmp(&place_of(other.state)),
            Self::Person => one.person.cmp(&other.person),
            Self::Threads => other.threads.cmp(&one.threads),
            Self::Priority => one.nice.cmp(&other.nice),
        }
    }

    pub fn of_tasks(self, one: &Task, other: &Task) -> Ordering {
        match self {
            Self::By(resource) => resource
                .of(&other.numbers)
                .total_cmp(&resource.of(&one.numbers)),

            _ => one.name.to_lowercase().cmp(&other.name.to_lowercase()),
        }
    }
}

impl Rows {
    pub fn of(seen: &Rc<Seen>, listing: Listing, shown: Option<&Key>, order: Order<'_>) -> Self {
        let mut rows = Self {
            seen: Rc::clone(seen),
            all: Vec::new(),
        };

        match listing {
            Listing::ByApp => {
                rows.lists_a_band(Band::Apps, order);
                rows.lists_a_band(Band::Background, order);
            }

            Listing::ByPerson => rows.lists_the_people(order),
            Listing::EachProcess => rows.lists_the_processes(None, order),

            Listing::OfATask => {
                if let Some(at) = seen.tasks.iter().position(|task| Some(&task.key) == shown) {
                    rows.lists_the_processes(Some(at), order);
                }
            }
        }

        rows
    }

    pub fn subject(&self, at: usize) -> Option<Subject> {
        let task = |at: usize| &self.seen.tasks[at];

        Some(match self.all.get(at)?.what {
            What::Band(band, _) => Subject::Band(band),
            What::Task(at) => Subject::Task(task(at).key.clone()),

            What::Pane(at, pane) => Subject::Pane(
                task(at).key.clone(),
                task(at).panes[pane].identifier.clone(),
            ),

            What::Process(at, process) => Subject::Process(task(at).processes[process].who),
            What::Person(person) => Subject::Person(person),
            What::Part(person, at) => Subject::Part(person, task(at).key.clone()),
        })
    }

    pub fn place_of(&self, subject: &Subject) -> Option<usize> {
        (0..self.all.len()).find(|at| self.subject(*at).as_ref() == Some(subject))
    }

    pub fn name(&self, at: usize) -> Option<&str> {
        match self.all.get(at)?.what {
            What::Task(at) | What::Part(_, at) => Some(&self.seen.tasks[at].name),
            What::Pane(at, pane) => Some(&self.seen.tasks[at].panes[pane].title),
            What::Process(at, process) => Some(name_of(&self.seen.tasks[at].processes[process])),
            What::Person(person) => self.seen.people.get(&person).map(String::as_str),
            What::Band(..) => None,
        }
    }

    fn tasks_in(&self, order: Order<'_>) -> Vec<usize> {
        let places: HashMap<&Key, usize> = self
            .seen
            .tasks
            .iter()
            .enumerate()
            .map(|(at, task)| (&task.key, at))
            .collect();

        order
            .tasks
            .iter()
            .filter_map(|key| places.get(key).copied())
            .collect()
    }

    fn lists_a_band(&mut self, band: Band, order: Order<'_>) {
        let sought = order.sought.trim().to_lowercase();
        let found: Vec<(usize, bool)> = self
            .tasks_in(order)
            .into_iter()
            .filter(|at| self.seen.tasks[*at].is_in_front() == (band == Band::Apps))
            .filter_map(|at| {
                let task = &self.seen.tasks[at];
                let is_it = sought.is_empty() || task.name.to_lowercase().contains(&sought);
                let holds_it = || {
                    task.processes
                        .iter()
                        .any(|process| is_found_by(process, &sought))
                        || task.panes.iter().any(|pane| is_called(pane, &sought))
                };

                (is_it || holds_it()).then_some((at, is_it))
            })
            .collect();

        if found.is_empty() {
            return;
        }

        let band_at = self.all.len();
        let is_unfolded = Subject::Band(band).is_unfolded(order.turned);

        self.all.push(Row {
            what: What::Band(band, found.len()),
            depth: 0,
            parent: None,
            unfolds: Some(is_unfolded),
            numbers: Moment::default(),
            many: found.len(),
        });

        if !is_unfolded {
            return;
        }

        for (at, is_it) in found {
            let task = &self.seen.tasks[at];
            let (panes, processes) = (task.panes.len(), task.processes.len());

            let can_unfold = panes.max(processes) > 1;

            let is_unfolded =
                can_unfold && (!is_it || Subject::Task(task.key.clone()).is_unfolded(order.turned));
            let task_at = self.all.len();

            self.all.push(Row {
                what: What::Task(at),
                depth: 0,
                parent: Some(band_at),
                unfolds: can_unfold.then_some(is_unfolded),
                numbers: task.numbers,
                many: processes,
            });

            if is_unfolded {
                let only = if is_it { "" } else { &sought };

                self.lists_what_is_in(at, task_at, only, order);
            }
        }
    }

    fn lists_what_is_in(&mut self, at: usize, parent: usize, sought: &str, order: Order<'_>) {
        let seen = Rc::clone(&self.seen);
        let task = &seen.tasks[at];

        let below = |what, numbers| Row {
            what,
            depth: 1,
            parent: Some(parent),
            unfolds: None,
            numbers,
            many: 1,
        };
        let panes = task
            .panes
            .iter()
            .enumerate()
            .filter(|(_, pane)| is_called(pane, sought))
            .map(|(pane, _)| below(What::Pane(at, pane), Moment::default()));

        self.all.extend(panes);

        for process in ranked(&task.processes, sought, order.ranks) {
            let numbers = numbers_of([&task.processes[process]]);

            self.all.push(below(What::Process(at, process), numbers));
        }
    }

    fn lists_the_processes(&mut self, only: Option<usize>, order: Order<'_>) {
        let sought = if only.is_some() {
            String::new()
        } else {
            order.sought.trim().to_lowercase()
        };
        let mut found: Vec<(usize, usize, &Process)> = self
            .seen
            .tasks
            .iter()
            .enumerate()
            .filter(|(at, _)| only.is_none_or(|only| only == *at))
            .flat_map(|(at, task)| {
                task.processes
                    .iter()
                    .enumerate()
                    .map(move |(place, process)| (at, place, process))
            })
            .filter(|(.., process)| is_found_by(process, &sought))
            .collect();

        found.sort_by_key(|(.., process)| rank_of(process, order.ranks));

        let rows = found
            .into_iter()
            .map(|(at, place, process)| Row {
                what: What::Process(at, place),
                depth: 0,
                parent: None,
                unfolds: None,
                numbers: numbers_of([process]),
                many: 1,
            })
            .collect();

        self.all = rows;
    }

    fn lists_the_people(&mut self, order: Order<'_>) {
        let seen = Rc::clone(&self.seen);
        let own = seen.person;
        let sought = order.sought.trim().to_lowercase();
        let tasks = self.tasks_in(order);

        let mut people: Vec<u32> = seen
            .processes()
            .map(whose)
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();

        people.sort_unstable_by_key(|person| (*person != own, *person == SYSTEM, *person));

        for person in people {
            let is_it = sought.is_empty() || seen.called(person).to_lowercase().contains(&sought);
            let parts: Vec<(usize, Vec<&Process>)> = tasks
                .iter()
                .map(|at| {
                    let own = seen.tasks[*at]
                        .processes
                        .iter()
                        .filter(|process| whose(process) == person)
                        .collect();

                    (*at, own)
                })
                .filter(|(at, own): &(usize, Vec<_>)| {
                    !own.is_empty()
                        && (is_it || seen.tasks[*at].name.to_lowercase().contains(&sought))
                })
                .collect();

            if parts.is_empty() {
                continue;
            }

            let person_at = self.all.len();
            let is_unfolded = !is_it || Subject::Person(person).is_unfolded(order.turned);

            self.all.push(Row {
                what: What::Person(person),
                depth: 0,
                parent: None,
                unfolds: Some(is_unfolded),
                numbers: numbers_of(parts.iter().flat_map(|(_, own)| own.iter().copied())),
                many: parts.len(),
            });

            if is_unfolded {
                self.all.extend(parts.iter().map(|(at, own)| Row {
                    what: What::Part(person, *at),
                    depth: 1,
                    parent: Some(person_at),
                    unfolds: None,
                    numbers: numbers_of(own.iter().copied()),
                    many: own.len(),
                }));
            }
        }
    }
}

pub fn whose(process: &Process) -> u32 {
    if is_a_person(process.person) {
        process.person
    } else {
        SYSTEM
    }
}

const fn place_of(state: State) -> u8 {
    match state {
        State::Runs => 0,
        State::WaitsForADisk => 1,
        State::Rests => 2,
        State::IsPaused => 3,
        State::HasEnded => 4,
    }
}

fn rank_of(process: &Process, ranks: &HashMap<Who, usize>) -> (usize, Who) {
    let rank = ranks.get(&process.who).copied().unwrap_or(usize::MAX);

    (rank, process.who)
}

fn ranked(processes: &[Process], sought: &str, ranks: &HashMap<Who, usize>) -> Vec<usize> {
    let mut found: Vec<usize> = (0..processes.len())
        .filter(|at| is_found_by(&processes[*at], sought))
        .collect();

    found.sort_by_key(|at| rank_of(&processes[*at], ranks));
    found
}

fn is_called(pane: &Pane, sought: &str) -> bool {
    sought.is_empty() || pane.title.to_lowercase().contains(sought)
}

fn is_found_by(process: &Process, sought: &str) -> bool {
    sought.is_empty()
        || called(process).to_lowercase().contains(sought)
        || process.who.pid.to_string().starts_with(sought)
        || process
            .command
            .iter()
            .any(|word| word.to_lowercase().contains(sought))
}
