use std::{collections::HashMap, sync::Arc};

use crate::{
    belongs::Belongs,
    graphics::Drawn,
    machine::Flow,
    process::{Process, Who},
    reader::Load,
};

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub enum Key {
    Group(String),
    Service(String),
    System(String),
    Under(Who),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Program {
    pub key: Key,
    pub belongs: Arc<Belongs>,
    pub leads: Who,
    pub processes: Vec<Process>,
    pub processor: f32,
    pub memory: u64,
    pub disk: Option<Flow>,
    pub network: Option<Flow>,
    pub graphics: Option<Drawn>,
}

impl Program {
    fn led_by(key: Key, process: &Process) -> Self {
        Self {
            key,
            belongs: Arc::clone(&process.belongs),
            leads: process.who,
            processes: Vec::new(),
            processor: 0.0,
            memory: 0,
            disk: None,
            network: None,
            graphics: None,
        }
    }

    fn gains(&mut self, process: Process) {
        self.processor = (self.processor + process.processor).min(1.0);
        self.memory = self.memory.saturating_add(process.memory);

        for (all, more) in [
            (&mut self.disk, process.disk),
            (&mut self.network, process.network),
        ] {
            if let Some(more) = more {
                let flow = all.get_or_insert_default();

                flow.inward += more.inward;
                flow.outward += more.outward;
            }
        }

        if let Some(more) = process.graphics {
            let drawn = self.graphics.get_or_insert_default();

            drawn.busy = (drawn.busy + more.busy).min(1.0);
            drawn.memory = drawn.memory.saturating_add(more.memory);
        }

        self.processes.push(process);
    }
}

impl Load {
    pub fn into_programs(self) -> Vec<Program> {
        let mut keys: HashMap<u32, Key> = HashMap::with_capacity(self.processes.len());
        let by_number: HashMap<u32, &Process> = self
            .processes
            .iter()
            .map(|process| (process.who.pid, process))
            .collect();

        for process in &self.processes {
            find_the_key(process, &by_number, &mut keys);
        }

        let mut places: HashMap<Key, usize> = HashMap::new();
        let mut programs: Vec<Program> = Vec::new();

        for process in self.processes {
            let Some(key) = keys.remove(&process.who.pid) else {
                continue;
            };
            let place = *places.entry(key).or_insert_with_key(|key| {
                programs.push(Program::led_by(key.clone(), &process));
                programs.len() - 1
            });
            let program = &mut programs[place];

            if let Key::Under(leader) = program.key
                && leader == process.who
            {
                program.leads = leader;
            }

            program.gains(process);
        }

        programs
    }
}

fn find_the_key(
    process: &Process,
    by_number: &HashMap<u32, &Process>,
    keys: &mut HashMap<u32, Key>,
) {
    const FURTHEST: usize = 64;

    let mut on_the_way = Vec::new();
    let mut at = process;

    let key = loop {
        if let Some(known) = keys.get(&at.who.pid) {
            break known.clone();
        }

        on_the_way.push(at.who.pid);

        match &*at.belongs {
            Belongs::Program { group, .. } => break Key::Group(group.clone()),
            Belongs::Service(unit) => break Key::Service(unit.clone()),
            Belongs::System(unit) => break Key::System(unit.clone()),
            Belongs::Loose => {}
        }

        let parent = by_number
            .get(&at.parent)
            .filter(|parent| parent.who.pid != 1 && on_the_way.len() < FURTHEST)
            .filter(|parent| !matches!(*parent.belongs, Belongs::Service(_) | Belongs::System(_)));

        match parent {
            Some(parent) => at = parent,
            None => break Key::Under(at.who),
        }
    };

    for pid in on_the_way {
        keys.insert(pid, key.clone());
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::{Key, Program};
    use crate::{
        belongs::Belongs,
        graphics::Drawn,
        machine::Machine,
        process::{Process, State, Who},
        reader::Load,
    };

    fn process(pid: u32, parent: u32, belongs: Belongs) -> Process {
        Process {
            who: Who { pid, began: 1 },
            parent,
            person: 1_000,
            name: Arc::from("it"),
            command: Arc::from([]),
            belongs: Arc::new(belongs),
            state: State::Rests,
            nice: 0,
            is_real_time: false,
            threads: 1,
            processor: 0.25,
            memory: 10,
            disk: None,
            network: None,
            graphics: None,
        }
    }

    fn in_a_scope(scope: &str) -> Belongs {
        Belongs::Program {
            id: "mail".to_owned(),
            group: scope.to_owned(),
        }
    }

    fn programs(processes: Vec<Process>) -> Vec<(Key, Vec<u32>)> {
        load(processes)
            .into_programs()
            .into_iter()
            .map(|Program { key, processes, .. }| {
                let numbers = processes.iter().map(|process| process.who.pid).collect();

                (key, numbers)
            })
            .collect()
    }

    fn load(processes: Vec<Process>) -> Load {
        Load {
            machine: Machine::default(),
            processes,
        }
    }

    #[test]
    fn two_windows_of_a_program_begun_apart_are_two_and_their_children_are_with_them() {
        assert_eq!(
            programs(vec![
                process(10, 1, in_a_scope("/a")),
                process(11, 10, in_a_scope("/a")),
                process(20, 1, in_a_scope("/b")),
                process(21, 20, Belongs::Loose),
            ]),
            [
                (Key::Group("/a".to_owned()), vec![10, 11]),
                (Key::Group("/b".to_owned()), vec![20, 21]),
            ]
        );
    }

    #[test]
    fn what_is_in_no_scope_goes_with_the_first_of_its_kind_above_it() {
        let service = Belongs::Service("shell.service".to_owned());

        assert_eq!(
            programs(vec![
                process(1, 0, Belongs::Loose),
                process(30, 1, Belongs::Loose),
                process(31, 30, Belongs::Loose),
                process(32, 31, Belongs::Loose),
                process(40, 1, service),
                process(41, 40, Belongs::Loose),
            ]),
            [
                (Key::Under(Who { pid: 1, began: 1 }), vec![1]),
                (Key::Under(Who { pid: 30, began: 1 }), vec![30, 31, 32]),
                (Key::Service("shell.service".to_owned()), vec![40]),
                (Key::Under(Who { pid: 41, began: 1 }), vec![41]),
            ]
        );
    }

    #[test]
    fn parents_that_go_round_in_a_ring_do_not_hold_it_up() {
        let found = programs(vec![
            process(50, 51, Belongs::Loose),
            process(51, 50, Belongs::Loose),
        ]);

        assert_eq!(found.iter().map(|(_, all)| all.len()).sum::<usize>(), 2);
    }

    #[test]
    fn a_program_uses_what_all_its_processes_use_and_never_more_than_all() {
        let drawing = |busy| Process {
            graphics: Some(Drawn { busy, memory: 5 }),
            ..process(10, 1, in_a_scope("/a"))
        };
        let more: Vec<Process> = (20..24)
            .map(|pid| process(pid, 10, in_a_scope("/a")))
            .collect();

        let all = [vec![drawing(0.75)], more].concat();
        let program = load(all).into_programs().remove(0);

        assert_eq!(program.processor, 1.0);
        assert_eq!(program.memory, 50);
        assert_eq!(
            program.graphics,
            Some(Drawn {
                busy: 0.75,
                memory: 5,
            })
        );
        assert_eq!(program.leads.pid, 10);
    }
}
