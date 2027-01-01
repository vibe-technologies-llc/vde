use std::{
    collections::{HashMap, HashSet},
    time::Duration,
};

use crate::machine::{Flow, Moved};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Counted {
    pub group: u64,
    pub socket: u64,
    pub inward: u64,
    pub outward: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Counting {
    pub since: Duration,
    pub sockets: Vec<Counted>,
}

#[derive(Debug, Default)]
pub(crate) struct Network {
    heard: Option<Counting>,
    at: Duration,
    before: HashMap<u64, Moved>,
    holders: HashMap<u64, Holder>,
    flows: Option<HashMap<u32, Flow>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Holder {
    Is(u32),
    WasNotFound { times: u32 },
}

impl Holder {
    const fn is_worth_looking_for(self) -> bool {
        const LOOKS: u32 = 2;

        matches!(self, Self::WasNotFound { times } if times < LOOKS)
    }
}

impl Network {
    pub fn hears(&mut self, counting: Counting) {
        self.heard = Some(counting);
    }

    pub fn of(&self, process: u32) -> Option<Flow> {
        let flows = self.flows.as_ref()?;

        Some(flows.get(&process).copied().unwrap_or_default())
    }

    pub fn is_shared_out(
        &mut self,
        own: &[(u32, Option<u64>)],
        holders_among: impl FnOnce(&[u32]) -> HashMap<u64, u32>,
    ) {
        let Some(Counting { since, sockets }) = self.heard.take() else {
            return;
        };

        if since <= self.at {
            *self = Self::default();
        }

        let gone = since.saturating_sub(self.at);
        let moved = self.moved_by(&sockets);
        let groups = in_groups(own);

        self.at = since;
        self.looks_for_holders(&moved, own, &groups, holders_among);

        let mut shares: HashMap<u32, Moved> = HashMap::new();
        let mut left: HashMap<u64, Moved> = HashMap::new();

        for (socket, moved) in moved {
            let share = match self.holder_of(&socket, &groups) {
                Some(process) => shares.entry(process).or_default(),
                None => left.entry(socket.group).or_default(),
            };

            *share = share.joined(moved);
        }

        for (group, moved) in left {
            if let Some(process) = the_busiest_of(groups.get(&group), &shares) {
                let share = shares.entry(process).or_default();

                *share = share.joined(moved);
            }
        }

        self.flows = Some(
            shares
                .into_iter()
                .map(|(process, moved)| (process, moved.since(Moved::default(), gone)))
                .collect(),
        );
    }

    fn moved_by(&mut self, sockets: &[Counted]) -> Vec<(Counted, Moved)> {
        let now: HashMap<u64, Moved> = sockets
            .iter()
            .map(|counted| {
                let moved = Moved {
                    inward: counted.inward,
                    outward: counted.outward,
                };

                (counted.socket, moved)
            })
            .collect();
        let before = std::mem::replace(&mut self.before, now);

        self.holders
            .retain(|socket, _| self.before.contains_key(socket));

        sockets
            .iter()
            .map(|counted| {
                let before = before.get(&counted.socket).copied().unwrap_or_default();
                let now = self.before[&counted.socket];

                (*counted, now.beyond(before))
            })
            .filter(|(_, moved)| *moved != Moved::default())
            .collect()
    }

    fn looks_for_holders(
        &mut self,
        moved: &[(Counted, Moved)],
        own: &[(u32, Option<u64>)],
        groups: &HashMap<u64, Vec<u32>>,
        holders_among: impl FnOnce(&[u32]) -> HashMap<u64, u32>,
    ) {
        const NOT_LOOKED_FOR: Holder = Holder::WasNotFound { times: 0 };

        let sought: Vec<&Counted> = moved
            .iter()
            .map(|(counted, _)| counted)
            .filter(|counted| groups.get(&counted.group).is_none_or(|all| all.len() > 1))
            .filter(|counted| {
                self.holders
                    .get(&counted.socket)
                    .unwrap_or(&NOT_LOOKED_FOR)
                    .is_worth_looking_for()
            })
            .collect();

        if sought.is_empty() {
            return;
        }

        let among: HashSet<u64> = sought.iter().map(|counted| counted.group).collect();
        let is_everywhere = among.iter().any(|group| !groups.contains_key(group));

        let among: Vec<u32> = own
            .iter()
            .filter(|(_, group)| is_everywhere || group.is_some_and(|group| among.contains(&group)))
            .map(|(process, _)| *process)
            .collect();
        let found = holders_among(&among);

        for counted in sought {
            let holder = self.holders.entry(counted.socket).or_insert(NOT_LOOKED_FOR);

            *holder = match (found.get(&counted.socket), *holder) {
                (Some(process), _) => Holder::Is(*process),
                (None, Holder::WasNotFound { times }) => Holder::WasNotFound { times: times + 1 },
                (None, known) => known,
            };
        }
    }

    fn holder_of(&self, counted: &Counted, groups: &HashMap<u64, Vec<u32>>) -> Option<u32> {
        if let Some([only]) = groups.get(&counted.group).map(Vec::as_slice) {
            return Some(*only);
        }

        match self.holders.get(&counted.socket) {
            Some(Holder::Is(process)) if groups.values().flatten().any(|own| own == process) => {
                Some(*process)
            }

            _ => None,
        }
    }
}

fn in_groups(own: &[(u32, Option<u64>)]) -> HashMap<u64, Vec<u32>> {
    let mut groups: HashMap<u64, Vec<u32>> = HashMap::new();

    for (process, group) in own {
        if let Some(group) = group {
            groups.entry(*group).or_default().push(*process);
        }
    }

    groups
}

fn the_busiest_of(group: Option<&Vec<u32>>, shares: &HashMap<u32, Moved>) -> Option<u32> {
    let moved = |process: &u32| {
        let moved = shares.get(process).copied().unwrap_or_default();

        moved.inward.saturating_add(moved.outward)
    };

    group?
        .iter()
        .rev()
        .max_by_key(|process| moved(process))
        .copied()
}

#[cfg(test)]
mod tests {
    use std::{collections::HashMap, time::Duration};

    use super::{Counted, Counting, Network};
    use crate::machine::Flow;

    const BROWSER: u64 = 70;
    const MAIL: u64 = 80;
    const OWN: [(u32, Option<u64>); 4] = [
        (10, Some(BROWSER)),
        (11, Some(BROWSER)),
        (20, Some(MAIL)),
        (30, None),
    ];

    const fn counted(group: u64, socket: u64, inward: u64, outward: u64) -> Counted {
        Counted {
            group,
            socket,
            inward,
            outward,
        }
    }

    fn counting(seconds: u64, sockets: &[Counted]) -> Counting {
        Counting {
            since: Duration::from_secs(seconds),
            sockets: sockets.to_vec(),
        }
    }

    fn flow(inward: f64, outward: f64) -> Option<Flow> {
        Some(Flow { inward, outward })
    }

    #[test]
    fn what_a_socket_moved_is_told_for_each_second_and_belongs_to_who_holds_it() {
        let mut network = Network::default();

        assert_eq!(network.of(11), None);

        network.hears(counting(1, &[counted(BROWSER, 1, 500, 40)]));
        network.is_shared_out(&OWN, |among| {
            assert_eq!(among, [10, 11]);
            HashMap::from([(1, 11)])
        });

        assert_eq!(network.of(11), flow(500.0, 40.0));
        assert_eq!(network.of(10), flow(0.0, 0.0));

        network.hears(counting(3, &[counted(BROWSER, 1, 900, 40)]));
        network.is_shared_out(&OWN, |_| panic!("it is known who holds it"));

        assert_eq!(network.of(11), flow(200.0, 0.0));
    }

    #[test]
    fn who_is_alone_in_its_group_is_known_without_looking_for_it() {
        let mut network = Network::default();

        network.hears(counting(1, &[counted(MAIL, 5, 10, 20)]));
        network.is_shared_out(&OWN, |_| panic!("there is only one it can be"));

        assert_eq!(network.of(20), flow(10.0, 20.0));
    }

    #[test]
    fn a_connection_that_was_gone_before_it_was_looked_for_stays_with_its_program() {
        let mut network = Network::default();
        let sockets = [
            counted(BROWSER, 1, 500, 0),
            counted(BROWSER, 2, 30, 0),
            counted(999, 3, 7_000, 0),
        ];

        network.hears(counting(1, &sockets));
        network.is_shared_out(&OWN, |_| HashMap::from([(1, 11)]));

        assert_eq!(network.of(11), flow(530.0, 0.0));
        assert_eq!(network.of(10), flow(0.0, 0.0));
        assert_eq!(network.of(20), flow(0.0, 0.0));
    }

    #[test]
    fn what_cannot_be_found_is_looked_for_twice_and_not_for_ever() {
        let mut network = Network::default();
        let mut looks = 0;

        for second in 1..=5 {
            network.hears(counting(second, &[counted(BROWSER, 2, 30 * second, 0)]));
            network.is_shared_out(&OWN, |_| {
                looks += 1;
                HashMap::new()
            });

            assert_eq!(network.of(10), flow(30.0, 0.0));
        }

        assert_eq!(looks, 2);
    }

    #[test]
    fn numbers_stay_until_others_are_heard_and_counting_anew_begins_from_nothing() {
        let mut network = Network::default();

        network.hears(counting(4, &[counted(MAIL, 5, 400, 0)]));
        network.is_shared_out(&OWN, |_| HashMap::new());
        network.is_shared_out(&OWN, |_| HashMap::new());

        assert_eq!(network.of(20), flow(100.0, 0.0));

        network.hears(counting(1, &[counted(MAIL, 5, 50, 0)]));
        network.is_shared_out(&OWN, |_| HashMap::new());

        assert_eq!(network.of(20), flow(50.0, 0.0));
    }
}
