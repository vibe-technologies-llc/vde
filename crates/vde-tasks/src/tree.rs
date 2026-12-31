use std::collections::{HashMap, HashSet};

use vde_load::{Process, Who};

use crate::naming::called;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub who: Who,
    pub depth: usize,
    pub has_children: bool,
    pub is_folded: bool,
}

pub fn listed(processes: &[&Process], ranks: &HashMap<Who, usize>, sought: &str) -> Vec<Row> {
    let sought = sought.trim().to_lowercase();
    let mut found: Vec<&&Process> = processes
        .iter()
        .filter(|process| sought.is_empty() || is_found_by(process, &sought))
        .collect();

    found.sort_by_key(|process| {
        (
            ranks.get(&process.who).copied().unwrap_or(usize::MAX),
            process.who,
        )
    });
    found
        .into_iter()
        .map(|process| Row {
            who: process.who,
            depth: 0,
            has_children: false,
            is_folded: false,
        })
        .collect()
}

pub fn as_a_tree(
    processes: &[&Process],
    ranks: &HashMap<Who, usize>,
    folded: &HashSet<Who>,
) -> Vec<Row> {
    let there: HashSet<u32> = processes.iter().map(|process| process.who.pid).collect();
    let mut below: HashMap<u32, Vec<&Process>> = HashMap::new();
    let mut tops: Vec<&Process> = Vec::new();

    for process in processes {
        if process.parent != process.who.pid && there.contains(&process.parent) {
            below.entry(process.parent).or_default().push(process);
        } else {
            tops.push(process);
        }
    }

    let in_order = |all: &mut Vec<&Process>| {
        all.sort_by_key(|process| {
            (
                ranks.get(&process.who).copied().unwrap_or(usize::MAX),
                process.who,
            )
        });
    };

    in_order(&mut tops);
    below.values_mut().for_each(in_order);

    let mut rows = Vec::with_capacity(processes.len());
    let mut ahead: Vec<(&Process, usize)> =
        tops.into_iter().rev().map(|process| (process, 0)).collect();

    while let Some((process, depth)) = ahead.pop() {
        let children = below.remove(&process.who.pid).unwrap_or_default();
        let is_folded = folded.contains(&process.who);

        rows.push(Row {
            who: process.who,
            depth,
            has_children: !children.is_empty(),
            is_folded,
        });

        if !is_folded {
            ahead.extend(children.into_iter().rev().map(|child| (child, depth + 1)));
        }
    }

    rows
}

fn is_found_by(process: &Process, sought: &str) -> bool {
    called(process).to_lowercase().contains(sought)
        || process.who.pid.to_string().starts_with(sought)
        || process
            .command
            .iter()
            .any(|word| word.to_lowercase().contains(sought))
}
